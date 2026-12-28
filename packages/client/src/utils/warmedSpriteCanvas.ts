/**
 * Shared Canvas 2D sprite blit helper for reusing PixiJS-warmed atlas sheets
 * (ImageBitmap / HTMLImageElement) in DOM UI without triggering a second HTTP
 * fetch or main-thread PNG/JPEG decode.
 */

const MAX_CANVAS_DPR = 2;

interface DrawnSpriteRecord {
  readonly source: CanvasImageSource;
  readonly key: string;
}

const lastDrawnByCanvas = new WeakMap<HTMLCanvasElement, DrawnSpriteRecord>();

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
  const dpr = Math.min(window.devicePixelRatio || 1, MAX_CANVAS_DPR);
  const maxWidth = Math.max(1, Math.round(sw));
  const maxHeight = Math.max(1, Math.round(sh));
  const targetWidth = Math.max(1, Math.min(maxWidth, Math.round(displayWidth * dpr)));
  const targetHeight = Math.max(1, Math.min(maxHeight, Math.round(displayHeight * dpr)));

  const drawKey = `${sx}|${sy}|${sw}|${sh}|${targetWidth}|${targetHeight}`;
  const prev = lastDrawnByCanvas.get(canvas);
  if (prev && prev.source === source && prev.key === drawKey && canvas.width === targetWidth && canvas.height === targetHeight) {
    return true;
  }

  if (canvas.width !== targetWidth) canvas.width = targetWidth;
  if (canvas.height !== targetHeight) canvas.height = targetHeight;

  try {
    const ctx = canvas.getContext("2d");
    if (!ctx) return false;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.clearRect(0, 0, targetWidth, targetHeight);
    ctx.drawImage(source, sx, sy, sw, sh, 0, 0, targetWidth, targetHeight);
    lastDrawnByCanvas.set(canvas, { source, key: drawKey });
    return true;
  } catch {
    lastDrawnByCanvas.delete(canvas);
    return false;
  }
}
