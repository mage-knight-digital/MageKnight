/**
 * Shared Canvas 2D sprite blit helper for reusing PixiJS-warmed atlas sheets
 * (ImageBitmap / HTMLImageElement) in DOM UI without triggering a second HTTP
 * fetch or main-thread PNG/JPEG decode.
 *
 * For multi-megapixel sprite sheets (e.g. 7000×5600 basic_actions.jpg = 157 MB RGBA),
 * calling `ctx.drawImage(sheet, sx, sy, sw, sh, ...)` with `imageSmoothingQuality = "high"`
 * forces Chromium/Skia to upload & mipmap the entire 157 MB atlas synchronously on the
 * main/paint thread (60–760 ms stall). Pre-cropping the single card/unit tile off the main
 * thread via `createImageBitmap(source, sx, sy, sw, sh, { resizeWidth, resizeHeight, resizeQuality: "high" })`
 * and caching the tiny (~200×280) ImageBitmap cuts blit+paint time by 5×–120× with identical
 * high-quality downsampling.
 */

import { isSoftwareWebGLRenderer } from "./webglCapabilities";

const MAX_CANVAS_DPR = 2;
/** Atlas sheets at or above this edge size benefit from off-main-thread pre-cropping. */
const LARGE_SHEET_THRESHOLD_PX = 1024;
/** Cap cached tiny cropped thumbnails to bound memory across long sessions. */
const MAX_CACHED_CROPS_PER_SHEET = 64;

interface DrawnSpriteRecord {
  readonly source: CanvasImageSource;
  readonly key: string;
}

const lastDrawnByCanvas = new WeakMap<HTMLCanvasElement, DrawnSpriteRecord>();
let croppedBitmapsBySource = new WeakMap<object, Map<string, ImageBitmap>>();
let inFlightCropsBySource = new WeakMap<object, Map<string, Promise<ImageBitmap | null>>>();
const trackedCroppedBitmaps = new Set<ImageBitmap>();
const deferredCloseBitmaps = new Set<ImageBitmap>();
let cacheGeneration = 0;
let activeInFlightCrops = 0;
let deferredCloseTimer: ReturnType<typeof globalThis.setTimeout> | null = null;

function closeBitmapQuietly(bitmap: ImageBitmap): void {
  try {
    bitmap.close();
  } catch {
    // ignore already-closed bitmap
  }
}

function flushDeferredBitmapCloses(): void {
  deferredCloseTimer = null;
  if (activeInFlightCrops > 0) return;
  for (const bitmap of deferredCloseBitmaps) {
    closeBitmapQuietly(bitmap);
  }
  deferredCloseBitmaps.clear();
}

function scheduleDeferredBitmapCloseFlush(): void {
  if (activeInFlightCrops > 0 || deferredCloseBitmaps.size === 0 || deferredCloseTimer !== null) {
    return;
  }
  deferredCloseTimer = globalThis.setTimeout(flushDeferredBitmapCloses, 0);
}

export interface DrawableImageSize {
  readonly drawable: CanvasImageSource;
  readonly width: number;
  readonly height: number;
}

/**
 * Shared validator/dimension reader for decoded browser image resources
 * (`ImageBitmap`, `HTMLImageElement`, `HTMLCanvasElement`, `OffscreenCanvas`).
 */
export function getDrawableImageSize(resource: unknown): DrawableImageSize | null {
  if (!resource || typeof resource !== "object") return null;
  if (typeof ImageBitmap !== "undefined" && resource instanceof ImageBitmap) {
    return resource.width > 0 && resource.height > 0
      ? { drawable: resource, width: resource.width, height: resource.height }
      : null;
  }
  if (typeof HTMLImageElement !== "undefined" && resource instanceof HTMLImageElement) {
    return resource.complete && resource.naturalWidth > 0 && resource.naturalHeight > 0
      ? { drawable: resource, width: resource.naturalWidth, height: resource.naturalHeight }
      : null;
  }
  if (typeof HTMLCanvasElement !== "undefined" && resource instanceof HTMLCanvasElement) {
    return resource.width > 0 && resource.height > 0
      ? { drawable: resource, width: resource.width, height: resource.height }
      : null;
  }
  if (typeof OffscreenCanvas !== "undefined" && resource instanceof OffscreenCanvas) {
    return resource.width > 0 && resource.height > 0
      ? { drawable: resource, width: resource.width, height: resource.height }
      : null;
  }
  return null;
}

export function computeSpriteTargetSize(
  sw: number,
  sh: number,
  displayWidth: number,
  displayHeight: number,
): { readonly targetWidth: number; readonly targetHeight: number } {
  const dpr = Math.min(typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1, MAX_CANVAS_DPR);
  const maxWidth = Math.max(1, Math.round(sw));
  const maxHeight = Math.max(1, Math.round(sh));
  const targetWidth = Math.max(1, Math.min(maxWidth, Math.round(displayWidth * dpr)));
  const targetHeight = Math.max(1, Math.min(maxHeight, Math.round(displayHeight * dpr)));
  return { targetWidth, targetHeight };
}

function makeCropKey(
  sx: number,
  sy: number,
  sw: number,
  sh: number,
  targetWidth: number,
  targetHeight: number,
): string {
  return `${Math.round(sx)}|${Math.round(sy)}|${Math.round(sw)}|${Math.round(sh)}|${targetWidth}|${targetHeight}`;
}

/**
 * Returns true when `source` is a large sprite sheet that should be cropped & resized
 * off the main thread via `createImageBitmap` instead of synchronous full-atlas `drawImage`.
 */
export function shouldUseOffThreadSpriteCrop(source: CanvasImageSource | null | undefined): boolean {
  if (!source || typeof createImageBitmap !== "function") return false;
  const dims = getDrawableImageSize(source);
  if (!dims) return false;
  return dims.width >= LARGE_SHEET_THRESHOLD_PX || dims.height >= LARGE_SHEET_THRESHOLD_PX;
}

/**
 * Synchronous lookup for a pre-cropped thumbnail `ImageBitmap` produced for `source`.
 */
export function getCachedCroppedSprite(
  source: CanvasImageSource,
  sx: number,
  sy: number,
  sw: number,
  sh: number,
  displayWidth: number,
  displayHeight: number,
): ImageBitmap | null {
  if (!source || typeof source !== "object") return null;
  const cache = croppedBitmapsBySource.get(source);
  if (!cache) return null;
  const { targetWidth, targetHeight } = computeSpriteTargetSize(sw, sh, displayWidth, displayHeight);
  const key = makeCropKey(sx, sy, sw, sh, targetWidth, targetHeight);
  const bmp = cache.get(key);
  if (!bmp) return null;
  // Refresh LRU order
  cache.delete(key);
  cache.set(key, bmp);
  return bmp;
}

/**
 * Crop and high-quality resize a single sprite rectangle off the main thread,
 * caching the resulting tiny `ImageBitmap` for instant synchronous future blits.
 */
export function requestCroppedSprite(
  source: CanvasImageSource,
  sx: number,
  sy: number,
  sw: number,
  sh: number,
  displayWidth: number,
  displayHeight: number,
): Promise<ImageBitmap | null> {
  if (!shouldUseOffThreadSpriteCrop(source)) return Promise.resolve(null);
  const existing = getCachedCroppedSprite(source, sx, sy, sw, sh, displayWidth, displayHeight);
  if (existing) return Promise.resolve(existing);

  const { targetWidth, targetHeight } = computeSpriteTargetSize(sw, sh, displayWidth, displayHeight);
  const key = makeCropKey(sx, sy, sw, sh, targetWidth, targetHeight);
  const sourceObj = source as object;

  let inFlight = inFlightCropsBySource.get(sourceObj);
  if (!inFlight) {
    inFlight = new Map();
    inFlightCropsBySource.set(sourceObj, inFlight);
  }
  const pending = inFlight.get(key);
  if (pending) return pending;

  const cropX = Math.max(0, Math.round(sx));
  const cropY = Math.max(0, Math.round(sy));
  const cropW = Math.max(1, Math.round(sw));
  const cropH = Math.max(1, Math.round(sh));
  const generation = cacheGeneration;
  activeInFlightCrops += 1;

  const promise = createImageBitmap(source as ImageBitmapSource, cropX, cropY, cropW, cropH, {
    resizeWidth: targetWidth,
    resizeHeight: targetHeight,
    resizeQuality: "high",
  })
    .then((bitmap) => {
      if (generation !== cacheGeneration) {
        closeBitmapQuietly(bitmap);
        return null;
      }
      let cache = croppedBitmapsBySource.get(sourceObj);
      if (!cache) {
        cache = new Map();
        croppedBitmapsBySource.set(sourceObj, cache);
      }
      if (cache.size >= MAX_CACHED_CROPS_PER_SHEET) {
        const oldestKey = cache.keys().next().value;
        if (oldestKey !== undefined) {
          const oldest = cache.get(oldestKey);
          cache.delete(oldestKey);
          if (oldest) {
            trackedCroppedBitmaps.delete(oldest);
            // Keep evicted bitmaps alive until awaiting microtask consumers finish drawing.
            deferredCloseBitmaps.add(oldest);
          }
        }
      }
      cache.set(key, bitmap);
      trackedCroppedBitmaps.add(bitmap);
      return bitmap;
    })
    .catch(() => null)
    .finally(() => {
      inFlight?.delete(key);
      activeInFlightCrops = Math.max(0, activeInFlightCrops - 1);
      scheduleDeferredBitmapCloseFlush();
    });

  inFlight.set(key, promise);
  return promise;
}

/**
 * Release all cached cropped sprite bitmaps (called from `disposeAllTextures`).
 */
export function clearCroppedSpriteCache(): void {
  cacheGeneration += 1;
  if (deferredCloseTimer !== null) {
    globalThis.clearTimeout(deferredCloseTimer);
    deferredCloseTimer = null;
  }
  for (const bitmap of trackedCroppedBitmaps) {
    closeBitmapQuietly(bitmap);
  }
  trackedCroppedBitmaps.clear();
  for (const bitmap of deferredCloseBitmaps) {
    closeBitmapQuietly(bitmap);
  }
  deferredCloseBitmaps.clear();
  croppedBitmapsBySource = new WeakMap();
  inFlightCropsBySource = new WeakMap();
}

export function drawWarmedSprite(
  canvas: HTMLCanvasElement,
  source: CanvasImageSource,
  sx: number,
  sy: number,
  sw: number,
  sh: number,
  displayWidth: number,
  displayHeight: number,
): boolean {
  const { targetWidth, targetHeight } = computeSpriteTargetSize(sw, sh, displayWidth, displayHeight);

  const drawKey = `${sx}|${sy}|${sw}|${sh}|${targetWidth}|${targetHeight}`;
  const prev = lastDrawnByCanvas.get(canvas);
  if (
    prev &&
    prev.source === source &&
    prev.key === drawKey &&
    canvas.width === targetWidth &&
    canvas.height === targetHeight
  ) {
    return true;
  }

  if (canvas.width !== targetWidth) canvas.width = targetWidth;
  if (canvas.height !== targetHeight) canvas.height = targetHeight;

  try {
    const ctx = canvas.getContext("2d");
    if (!ctx) return false;
    ctx.clearRect(0, 0, targetWidth, targetHeight);
    const cachedCrop = getCachedCroppedSprite(source, sx, sy, sw, sh, displayWidth, displayHeight);
    if (cachedCrop) {
      ctx.drawImage(cachedCrop, 0, 0, targetWidth, targetHeight);
    } else {
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = isSoftwareWebGLRenderer() ? "medium" : "high";
      ctx.drawImage(source, sx, sy, sw, sh, 0, 0, targetWidth, targetHeight);
    }
    lastDrawnByCanvas.set(canvas, { source, key: drawKey });
    return true;
  } catch {
    lastDrawnByCanvas.delete(canvas);
    return false;
  }
}

/**
 * Blit an already-cropped `ImageBitmap` directly onto `canvas` and record it in the
 * deduplication cache under the logical parent sheet + source rect.
 */
export function drawCroppedSpriteBitmap(
  canvas: HTMLCanvasElement,
  parentSource: CanvasImageSource,
  bitmap: ImageBitmap,
  sx: number,
  sy: number,
  sw: number,
  sh: number,
  displayWidth: number,
  displayHeight: number,
): boolean {
  const { targetWidth, targetHeight } = computeSpriteTargetSize(sw, sh, displayWidth, displayHeight);
  const drawKey = `${sx}|${sy}|${sw}|${sh}|${targetWidth}|${targetHeight}`;
  const prev = lastDrawnByCanvas.get(canvas);
  if (
    prev &&
    prev.source === parentSource &&
    prev.key === drawKey &&
    canvas.width === targetWidth &&
    canvas.height === targetHeight
  ) {
    return true;
  }

  if (canvas.width !== targetWidth) canvas.width = targetWidth;
  if (canvas.height !== targetHeight) canvas.height = targetHeight;

  try {
    const ctx = canvas.getContext("2d");
    if (!ctx) return false;
    ctx.clearRect(0, 0, targetWidth, targetHeight);
    ctx.drawImage(bitmap, 0, 0, targetWidth, targetHeight);
    lastDrawnByCanvas.set(canvas, { source: parentSource, key: drawKey });
    return true;
  } catch {
    lastDrawnByCanvas.delete(canvas);
    return false;
  }
}
