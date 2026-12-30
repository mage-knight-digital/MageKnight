/**
 * Pre-clipped anti-aliased rounded PixiJS card textures.
 *
 * Mirrors `circularTokenTexture.ts`: instead of attaching a PixiJS `Graphics`
 * rounded-rect `mask` to every hand and play-area card (which forces WebGL
 * stencil push/pop per card and breaks sprite batching), we pre-clip each inset
 * card face ONCE onto a compact offscreen canvas with smooth transparent corners
 * and cache the resulting Pixi `Texture` per cache key.
 *
 * Async callers (`getRoundedCardTextureAsync`) pre-crop & resize large multi-MB
 * atlas sheets (>= 1024px) off the main thread via `createImageBitmap`, avoiding
 * Chromium/Skia's synchronous 157MB full-atlas upload & mipmap stall (169ms GPU /
 * 1,395ms SwiftShader) on first hand render and combat entry.
 *
 * Returns `null` when Canvas 2D or a real decoded browser image resource is
 * unavailable (e.g. happy-dom unit tests with mock `Texture.WHITE` sources),
 * allowing callers to fall back cleanly to the inset sub-texture.
 */

import { Texture } from "pixi.js";
import { SPRITE_INSET_FRACTION, type InsetSpriteSourceRect } from "./cardAtlas";
import { getDrawableImageSize, shouldUseOffThreadSpriteCrop } from "./warmedSpriteCanvas";
import { isSoftwareWebGLRenderer } from "./webglCapabilities";

/** Corner radius as a share of rendered card width (matches DOM `.card-stage__face` rounding). */
export const CARD_CORNER_RADIUS_FRACTION = 0.046;
/** Cap cached offscreen card height so staged cards stay sharp at 1080p while keeping VRAM lean. */
export const MAX_ROUNDED_CARD_HEIGHT = 560;
/** Leaner cap on software WebGL (SwiftShader) — >2x hand card height while cutting pixel upload 2.4x. */
export const MAX_ROUNDED_CARD_HEIGHT_SOFTWARE = 360;

interface CachedRoundedCardEntry {
  readonly texture: Texture;
  readonly canvas: HTMLCanvasElement;
}

const roundedCardCache = new Map<string, CachedRoundedCardEntry>();
const ownedRoundedTextures = new WeakSet<Texture>();
const inFlightRoundedCards = new Map<string, Promise<Texture | null>>();
let roundedCacheGeneration = 0;

function closeBitmapQuietly(bitmap: ImageBitmap): void {
  try {
    bitmap.close();
  } catch {
    // ignore already-closed bitmap
  }
}

function getEffectiveMaxRoundedCardHeight(): number {
  return isSoftwareWebGLRenderer() ? MAX_ROUNDED_CARD_HEIGHT_SOFTWARE : MAX_ROUNDED_CARD_HEIGHT;
}

function traceRoundedRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const radius = Math.max(0, Math.min(r, w / 2, h / 2));
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.lineTo(x + w - radius, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + radius);
  ctx.lineTo(x + w, y + h - radius);
  ctx.quadraticCurveTo(x + w, y + h, x + w - radius, y + h);
  ctx.lineTo(x + radius, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - radius);
  ctx.lineTo(x, y + radius);
  ctx.quadraticCurveTo(x, y, x + radius, y);
  ctx.closePath();
}

function resolveCropGeometry(
  sourceTexture: Texture,
  insetRect?: Pick<InsetSpriteSourceRect, "sx" | "sy" | "sw" | "sh">,
): {
  readonly drawable: CanvasImageSource;
  readonly sx: number;
  readonly sy: number;
  readonly sw: number;
  readonly sh: number;
  readonly outW: number;
  readonly outH: number;
} | null {
  const sourceObj = sourceTexture.source;
  if (!sourceObj || sourceObj.destroyed) return null;

  const dims = getDrawableImageSize(sourceObj.resource);
  if (!dims || typeof document === "undefined") {
    return null;
  }

  const sx = insetRect ? insetRect.sx : dims.width * SPRITE_INSET_FRACTION;
  const sy = insetRect ? insetRect.sy : dims.height * SPRITE_INSET_FRACTION;
  const sw = insetRect ? insetRect.sw : dims.width * (1 - SPRITE_INSET_FRACTION * 2);
  const sh = insetRect ? insetRect.sh : dims.height * (1 - SPRITE_INSET_FRACTION * 2);
  if (sw <= 1 || sh <= 1) return null;

  const maxH = getEffectiveMaxRoundedCardHeight();
  const scale = sh > maxH ? maxH / sh : 1;
  const outW = Math.max(2, Math.round(sw * scale));
  const outH = Math.max(2, Math.round(sh * scale));
  return { drawable: dims.drawable, sx, sy, sw, sh, outW, outH };
}

function clipAndStoreRoundedTexture(
  cacheKey: string,
  drawable: CanvasImageSource,
  outW: number,
  outH: number,
  sourceCrop?: { readonly sx: number; readonly sy: number; readonly sw: number; readonly sh: number },
): Texture | null {
  const canvas = document.createElement("canvas");
  canvas.width = outW;
  canvas.height = outH;
  const ctx = canvas.getContext("2d");
  if (!ctx || typeof ctx.clip !== "function" || typeof ctx.quadraticCurveTo !== "function") {
    canvas.width = 0;
    canvas.height = 0;
    return null;
  }

  const cornerRadius = outW * CARD_CORNER_RADIUS_FRACTION;
  ctx.save();
  // Inset by 0.5px so bilinear filtering at outer edges samples clean transparent alpha.
  traceRoundedRectPath(ctx, 0.5, 0.5, Math.max(1, outW - 1), Math.max(1, outH - 1), cornerRadius);
  ctx.clip();
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = isSoftwareWebGLRenderer() ? "medium" : "high";
  if (sourceCrop) {
    ctx.drawImage(
      drawable,
      sourceCrop.sx,
      sourceCrop.sy,
      sourceCrop.sw,
      sourceCrop.sh,
      0,
      0,
      outW,
      outH,
    );
  } else {
    ctx.drawImage(drawable, 0, 0, outW, outH);
  }
  ctx.restore();

  const roundedTex = Texture.from(canvas, true);
  roundedCardCache.set(cacheKey, { texture: roundedTex, canvas });
  ownedRoundedTextures.add(roundedTex);
  return roundedTex;
}

function getValidCachedRoundedTexture(cacheKey: string): Texture | null {
  const existing = roundedCardCache.get(cacheKey);
  if (!existing) return null;
  if (!existing.texture.destroyed && !existing.texture.source?.destroyed) {
    return existing.texture;
  }
  existing.canvas.width = 0;
  existing.canvas.height = 0;
  roundedCardCache.delete(cacheKey);
  return null;
}

/**
 * Return a cached rounded-corner Pixi `Texture` cropped from `sourceTexture`
 * using `insetRect` (or an automatic `SPRITE_INSET_FRACTION` inset when omitted).
 *
 * Owned by this cache — callers must NEVER call `.destroy(true)` on it directly;
 * disposal happens via `disposeRoundedCardTextures()` inside `disposeAllTextures()`.
 */
export function getRoundedCardTexture(
  cacheKey: string,
  sourceTexture: Texture | null | undefined,
  insetRect?: Pick<InsetSpriteSourceRect, "sx" | "sy" | "sw" | "sh">,
): Texture | null {
  if (!sourceTexture || sourceTexture === Texture.EMPTY || sourceTexture.destroyed) {
    return null;
  }

  const existing = getValidCachedRoundedTexture(cacheKey);
  if (existing) return existing;

  const geom = resolveCropGeometry(sourceTexture, insetRect);
  if (!geom) return null;

  return clipAndStoreRoundedTexture(cacheKey, geom.drawable, geom.outW, geom.outH, {
    sx: geom.sx,
    sy: geom.sy,
    sw: geom.sw,
    sh: geom.sh,
  });
}

/**
 * Off-main-thread rounded card builder for async callers (`getCardTexture`,
 * `getCardBackTexture`). Pre-crops and resizes large sprite sheets (>= 1024px)
 * via `createImageBitmap` on browser worker threads before clipping onto the
 * compact rounded canvas, avoiding synchronous 157MB full-atlas Skia stalls.
 */
export async function getRoundedCardTextureAsync(
  cacheKey: string,
  sourceTexture: Texture | null | undefined,
  insetRect?: Pick<InsetSpriteSourceRect, "sx" | "sy" | "sw" | "sh">,
): Promise<Texture | null> {
  if (!sourceTexture || sourceTexture === Texture.EMPTY || sourceTexture.destroyed) {
    return null;
  }

  const existing = getValidCachedRoundedTexture(cacheKey);
  if (existing) return existing;

  const pending = inFlightRoundedCards.get(cacheKey);
  if (pending) return pending;

  const geom = resolveCropGeometry(sourceTexture, insetRect);
  if (!geom) return null;

  if (!shouldUseOffThreadSpriteCrop(geom.drawable)) {
    return getRoundedCardTexture(cacheKey, sourceTexture, insetRect);
  }

  const generation = roundedCacheGeneration;
  const cropX = Math.max(0, Math.round(geom.sx));
  const cropY = Math.max(0, Math.round(geom.sy));
  const cropW = Math.max(1, Math.round(geom.sw));
  const cropH = Math.max(1, Math.round(geom.sh));
  const resizeQuality = isSoftwareWebGLRenderer() ? "medium" : "high";

  const promise = createImageBitmap(
    geom.drawable as ImageBitmapSource,
    cropX,
    cropY,
    cropW,
    cropH,
    {
      resizeWidth: geom.outW,
      resizeHeight: geom.outH,
      resizeQuality,
    },
  )
    .then((bitmap) => {
      try {
        if (generation !== roundedCacheGeneration || sourceTexture.destroyed) {
          return null;
        }
        const alreadyCached = getValidCachedRoundedTexture(cacheKey);
        if (alreadyCached) return alreadyCached;
        return clipAndStoreRoundedTexture(cacheKey, bitmap, geom.outW, geom.outH);
      } finally {
        closeBitmapQuietly(bitmap);
      }
    })
    .catch(() => {
      if (generation !== roundedCacheGeneration || sourceTexture.destroyed) {
        return null;
      }
      return getRoundedCardTexture(cacheKey, sourceTexture, insetRect);
    })
    .finally(() => {
      if (inFlightRoundedCards.get(cacheKey) === promise) {
        inFlightRoundedCards.delete(cacheKey);
      }
    });

  inFlightRoundedCards.set(cacheKey, promise);
  return promise;
}

/** Check whether a Pixi texture is owned by the rounded card cache (O(1)). */
export function isOwnedRoundedCardTexture(texture: Texture): boolean {
  return ownedRoundedTextures.has(texture);
}

/** Dispose a single cached rounded card texture and release its backing canvas memory. */
export function disposeRoundedCardTexture(cacheKey: string): void {
  const entry = roundedCardCache.get(cacheKey);
  if (entry) {
    if (!entry.texture.destroyed) {
      entry.texture.destroy(true);
    }
    entry.canvas.width = 0;
    entry.canvas.height = 0;
    roundedCardCache.delete(cacheKey);
  }
}

/** Current number of cached rounded card textures (for diagnostics & tests). */
export function getRoundedCardTextureCacheSize(): number {
  return roundedCardCache.size;
}

/** Destroy all cached rounded card textures and zero their backing canvases (called from `disposeAllTextures`). */
export function disposeRoundedCardTextures(): void {
  roundedCacheGeneration += 1;
  inFlightRoundedCards.clear();
  for (const entry of roundedCardCache.values()) {
    if (!entry.texture.destroyed) {
      entry.texture.destroy(true);
    }
    entry.canvas.width = 0;
    entry.canvas.height = 0;
  }
  roundedCardCache.clear();
}
