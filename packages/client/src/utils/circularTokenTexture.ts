/**
 * Pre-clipped circular PixiJS token textures.
 *
 * Attaching a PixiJS `Graphics` circular `mask` to every hero, enemy, and ruins
 * token triggers a WebGL stencil buffer push + mask draw + sprite draw + stencil
 * pop (3+ draw calls per token) and breaks PixiJS v8 multi-texture sprite batching.
 *
 * Pre-clipping each decoded token image ONCE onto a small circular offscreen canvas
 * and caching the resulting Pixi `Texture` per source resource eliminates ALL
 * runtime stencil masks so tokens batch cleanly on both Hardware GPU and SwiftShader.
 *
 * Returns `null` when Canvas 2D or a real decoded browser image resource is unavailable
 * (e.g. happy-dom unit tests with mock `Texture.WHITE` sources), allowing callers to
 * fall back cleanly to the standard `Graphics` circular mask.
 */

import { Texture } from "pixi.js";

const MAX_CIRCULAR_TOKEN_PX = 256;

let circularBySource = new WeakMap<object, Texture>();
const ownedCircularTextures = new Set<Texture>();

function getDrawableImageDimensions(
  resource: unknown,
): { readonly width: number; readonly height: number } | null {
  if (!resource || typeof resource !== "object") return null;
  if (typeof ImageBitmap !== "undefined" && resource instanceof ImageBitmap) {
    return resource.width > 0 && resource.height > 0
      ? { width: resource.width, height: resource.height }
      : null;
  }
  if (typeof HTMLImageElement !== "undefined" && resource instanceof HTMLImageElement) {
    return resource.complete && resource.naturalWidth > 0 && resource.naturalHeight > 0
      ? { width: resource.naturalWidth, height: resource.naturalHeight }
      : null;
  }
  if (typeof HTMLCanvasElement !== "undefined" && resource instanceof HTMLCanvasElement) {
    return resource.width > 0 && resource.height > 0
      ? { width: resource.width, height: resource.height }
      : null;
  }
  if (typeof OffscreenCanvas !== "undefined" && resource instanceof OffscreenCanvas) {
    return resource.width > 0 && resource.height > 0
      ? { width: resource.width, height: resource.height }
      : null;
  }
  return null;
}

/**
 * Return a cached circularly-clipped `Texture` derived from `sourceTexture`, or
 * `null` if `sourceTexture` is not backed by a real browser image resource.
 *
 * Note: The returned texture is owned by this cache — callers must NEVER pass
 * `{ texture: true }` when destroying sprites that borrow it.
 */
export function getCircularTokenTexture(sourceTexture: Texture | null | undefined): Texture | null {
  if (!sourceTexture || sourceTexture === Texture.EMPTY || sourceTexture.destroyed) {
    return null;
  }
  const sourceObj = sourceTexture.source;
  if (!sourceObj || sourceObj.destroyed) return null;

  const existing = circularBySource.get(sourceObj);
  if (existing && !existing.destroyed && !existing.source?.destroyed) {
    return existing;
  }

  const resource = sourceObj.resource as unknown;
  const dims = getDrawableImageDimensions(resource);
  if (!dims || typeof document === "undefined") {
    return null;
  }

  const diameter = Math.max(2, Math.min(MAX_CIRCULAR_TOKEN_PX, Math.max(dims.width, dims.height)));
  const canvas = document.createElement("canvas");
  canvas.width = diameter;
  canvas.height = diameter;
  const ctx = canvas.getContext("2d");
  if (!ctx || typeof ctx.arc !== "function" || typeof ctx.clip !== "function") {
    canvas.width = 0;
    canvas.height = 0;
    return null;
  }

  const radius = diameter / 2;
  ctx.save();
  ctx.beginPath();
  // Inset by 0.5px so bilinear filtering at the edge has clean transparent alpha.
  ctx.arc(radius, radius, Math.max(1, radius - 0.5), 0, Math.PI * 2);
  ctx.closePath();
  ctx.clip();
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(resource as CanvasImageSource, 0, 0, dims.width, dims.height, 0, 0, diameter, diameter);
  ctx.restore();

  const circularTex = Texture.from(canvas, true);
  circularBySource.set(sourceObj, circularTex);
  ownedCircularTextures.add(circularTex);
  return circularTex;
}

/**
 * Destroy all cached circular token textures (called from `disposeAllTextures`).
 */
export function disposeCircularTokenTextures(): void {
  for (const texture of ownedCircularTextures) {
    if (!texture.destroyed) {
      texture.destroy(true);
    }
  }
  ownedCircularTextures.clear();
  circularBySource = new WeakMap();
}
