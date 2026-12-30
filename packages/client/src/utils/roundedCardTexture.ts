/**
 * Pre-clipped anti-aliased rounded PixiJS card textures.
 *
 * Mirrors `circularTokenTexture.ts`: instead of attaching a PixiJS `Graphics`
 * rounded-rect `mask` to every hand and play-area card (which forces WebGL
 * stencil push/pop per card and breaks sprite batching), we pre-clip each inset
 * card face ONCE onto a compact offscreen canvas with smooth transparent corners
 * and cache the resulting Pixi `Texture` per cache key.
 *
 * Returns `null` when Canvas 2D or a real decoded browser image resource is
 * unavailable (e.g. happy-dom unit tests with mock `Texture.WHITE` sources),
 * allowing callers to fall back cleanly to the inset sub-texture.
 */

import { Texture } from "pixi.js";
import { SPRITE_INSET_FRACTION, type InsetSpriteSourceRect } from "./cardAtlas";
import { getDrawableImageSize } from "./warmedSpriteCanvas";

/** Corner radius as a share of rendered card width (matches DOM `.card-stage__face` rounding). */
export const CARD_CORNER_RADIUS_FRACTION = 0.046;
/** Cap cached offscreen card height so staged cards stay sharp at 1080p while keeping VRAM lean. */
const MAX_ROUNDED_CARD_HEIGHT = 560;

const roundedCardCache = new Map<string, Texture>();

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

  const existing = roundedCardCache.get(cacheKey);
  if (existing && !existing.destroyed && !existing.source?.destroyed) {
    return existing;
  }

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

  const scale = sh > MAX_ROUNDED_CARD_HEIGHT ? MAX_ROUNDED_CARD_HEIGHT / sh : 1;
  const outW = Math.max(2, Math.round(sw * scale));
  const outH = Math.max(2, Math.round(sh * scale));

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
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(dims.drawable, sx, sy, sw, sh, 0, 0, outW, outH);
  ctx.restore();

  const roundedTex = Texture.from(canvas, true);
  roundedCardCache.set(cacheKey, roundedTex);
  return roundedTex;
}

/** Check whether a Pixi texture is owned by the rounded card cache. */
export function isOwnedRoundedCardTexture(texture: Texture): boolean {
  for (const cached of roundedCardCache.values()) {
    if (cached === texture) return true;
  }
  return false;
}

/** Dispose a single cached rounded card texture by key if present. */
export function disposeRoundedCardTexture(cacheKey: string): void {
  const texture = roundedCardCache.get(cacheKey);
  if (texture) {
    if (!texture.destroyed) {
      texture.destroy(true);
    }
    roundedCardCache.delete(cacheKey);
  }
}

/** Current number of cached rounded card textures (for diagnostics & tests). */
export function getRoundedCardTextureCacheSize(): number {
  return roundedCardCache.size;
}

/** Destroy all cached rounded card textures (called from `disposeAllTextures`). */
export function disposeRoundedCardTextures(): void {
  for (const texture of roundedCardCache.values()) {
    if (!texture.destroyed) {
      texture.destroy(true);
    }
  }
  roundedCardCache.clear();
}
