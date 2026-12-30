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
import { getDrawableImageSize } from "./warmedSpriteCanvas";
import { isSoftwareWebGLRenderer } from "./webglCapabilities";

const MAX_CIRCULAR_TOKEN_PX = 256;
const MAX_CIRCULAR_TOKEN_PX_SOFTWARE = 160;

interface CachedCircularTokenEntry {
  readonly texture: Texture;
  readonly canvas: HTMLCanvasElement;
}

let circularBySource = new WeakMap<object, Texture>();
const ownedCircularTextures = new Set<CachedCircularTokenEntry>();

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

  const dims = getDrawableImageSize(sourceObj.resource);
  if (!dims || typeof document === "undefined") {
    return null;
  }

  const maxPx = isSoftwareWebGLRenderer() ? MAX_CIRCULAR_TOKEN_PX_SOFTWARE : MAX_CIRCULAR_TOKEN_PX;
  const diameter = Math.max(2, Math.min(maxPx, Math.max(dims.width, dims.height)));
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
  ctx.imageSmoothingQuality = isSoftwareWebGLRenderer() ? "medium" : "high";
  ctx.drawImage(dims.drawable, 0, 0, dims.width, dims.height, 0, 0, diameter, diameter);
  ctx.restore();

  const circularTex = Texture.from(canvas, true);
  circularBySource.set(sourceObj, circularTex);
  ownedCircularTextures.add({ texture: circularTex, canvas });
  return circularTex;
}

/**
 * Destroy all cached circular token textures and release backing canvas memory
 * (called from `disposeAllTextures`).
 */
export function disposeCircularTokenTextures(): void {
  for (const entry of ownedCircularTextures) {
    if (!entry.texture.destroyed) {
      entry.texture.destroy(true);
    }
    entry.canvas.width = 0;
    entry.canvas.height = 0;
  }
  ownedCircularTextures.clear();
  circularBySource = new WeakMap();
}
