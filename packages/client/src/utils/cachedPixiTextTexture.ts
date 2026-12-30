/**
 * Shared pre-rasterized PixiJS label texture cache for repeated War-Chit trait
 * tags ("Fortified", "Fire Res", "Ice Res", "Swift", "Brutal", "Needs Siege", etc.).
 *
 * Instead of creating 20+ separate Pixi `Text` canvases and GPU textures across
 * 4–5 enemies on combat entry and every combat phase change, identical
 * `(text, fontFamily, fontSize, fontWeight, color, resolution)` labels share ONE
 * cached Canvas-backed `Texture` so Sprites batch cleanly and repeat renders do
 * zero `texImage2D` uploads.
 *
 * Returns `null` when Canvas 2D text rendering is unavailable (e.g. happy-dom),
 * allowing callers to fall back transparently to `new Text(...)`.
 */

import { Sprite, Texture } from "pixi.js";

const MAX_CACHED_TEXT_TEXTURES = 160;
const HORIZONTAL_PAD_PX = 2;
const VERTICAL_PAD_PX = 3;

interface CachedTextTextureEntry {
  readonly texture: Texture;
  readonly canvas: HTMLCanvasElement;
  readonly logicalWidth: number;
  readonly logicalHeight: number;
}

const textTextureCache = new Map<string, CachedTextTextureEntry>();

function colorNumberToCss(color: number): string {
  return `#${(color & 0xffffff).toString(16).padStart(6, "0")}`;
}

export interface CachedPixiLabelSpec {
  readonly text: string;
  readonly fontFamily: string;
  readonly fontSize: number;
  readonly fontWeight: string;
  readonly fill: number;
  readonly resolution: number;
}

/**
 * Create a lightweight `Sprite` backed by a shared cached label `Texture`, or
 * `null` when Canvas 2D text measurement/rasterization is unavailable.
 *
 * Callers must NEVER pass `{ texture: true }` when destroying the returned
 * `Sprite`; texture ownership stays in this cache until `disposeCachedPixiTextTextures()`.
 */
export function createCachedPixiLabelSprite(spec: CachedPixiLabelSpec): {
  readonly sprite: Sprite;
  readonly logicalWidth: number;
  readonly logicalHeight: number;
} | null {
  if (typeof document === "undefined") return null;

  const res = Math.max(1, Math.min(2, Math.round(spec.resolution * 100) / 100));
  const key = `${spec.text}|${spec.fontFamily}|${spec.fontSize}|${spec.fontWeight}|${spec.fill}|${res}`;
  let entry = textTextureCache.get(key);

  if (entry && (entry.texture.destroyed || entry.texture.source?.destroyed)) {
    entry.canvas.width = 0;
    entry.canvas.height = 0;
    textTextureCache.delete(key);
    entry = undefined;
  }

  if (!entry) {
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    if (
      !ctx ||
      typeof ctx.measureText !== "function" ||
      typeof ctx.fillText !== "function"
    ) {
      canvas.width = 0;
      canvas.height = 0;
      return null;
    }

    const font = `${spec.fontWeight} ${spec.fontSize}px ${spec.fontFamily}`;
    ctx.font = font;
    const metrics = ctx.measureText(spec.text);
    const measuredW = metrics.width;
    if (!Number.isFinite(measuredW) || measuredW <= 0) {
      canvas.width = 0;
      canvas.height = 0;
      return null;
    }

    const logicalWidth = Math.ceil(measuredW + HORIZONTAL_PAD_PX * 2);
    const logicalHeight = Math.ceil(spec.fontSize * 1.25 + VERTICAL_PAD_PX * 2);
    canvas.width = Math.max(1, Math.ceil(logicalWidth * res));
    canvas.height = Math.max(1, Math.ceil(logicalHeight * res));

    // Re-apply font & styles after resizing canvas (resizing resets 2D context state).
    ctx.scale(res, res);
    ctx.font = font;
    ctx.fillStyle = colorNumberToCss(spec.fill);
    ctx.textAlign = "left";
    ctx.textBaseline = "middle";
    ctx.fillText(spec.text, HORIZONTAL_PAD_PX, logicalHeight / 2);

    if (textTextureCache.size >= MAX_CACHED_TEXT_TEXTURES) {
      const oldestKey = textTextureCache.keys().next().value;
      if (oldestKey !== undefined) {
        const oldest = textTextureCache.get(oldestKey);
        textTextureCache.delete(oldestKey);
        if (oldest) {
          if (!oldest.texture.destroyed) oldest.texture.destroy(true);
          oldest.canvas.width = 0;
          oldest.canvas.height = 0;
        }
      }
    }

    const texture = Texture.from(canvas, true);
    entry = { texture, canvas, logicalWidth, logicalHeight };
    textTextureCache.set(key, entry);
  } else {
    // Refresh LRU order
    textTextureCache.delete(key);
    textTextureCache.set(key, entry);
  }

  const sprite = new Sprite(entry.texture);
  sprite.width = entry.logicalWidth;
  sprite.height = entry.logicalHeight;
  return {
    sprite,
    logicalWidth: entry.logicalWidth,
    logicalHeight: entry.logicalHeight,
  };
}

/** Current cached label texture count (for diagnostics & tests). */
export function getCachedPixiTextTextureCount(): number {
  return textTextureCache.size;
}

/** Destroy all cached label textures and zero backing canvases (called from `disposeAllTextures`). */
export function disposeCachedPixiTextTextures(): void {
  for (const entry of textTextureCache.values()) {
    if (!entry.texture.destroyed) {
      entry.texture.destroy(true);
    }
    entry.canvas.width = 0;
    entry.canvas.height = 0;
  }
  textTextureCache.clear();
}
