import { useCallback, useEffect, useRef, useState } from "react";
import { getInsetSpriteSourceRect, type SpriteData } from "../utils/cardAtlas";
import { getWarmedSheetSource, loadWarmedSheetSource } from "../utils/pixiTextureLoader";
import {
  drawCroppedSpriteBitmap,
  drawWarmedSprite,
  getCachedCroppedSprite,
  requestCroppedSprite,
  shouldUseOffThreadSpriteCrop,
} from "../utils/warmedSpriteCanvas";

interface FailedCanvasDraw {
  readonly key: string;
  readonly source: CanvasImageSource;
}

export interface WarmedSpriteCanvasState {
  readonly useWarmedCanvas: boolean;
  /** True while an on-demand sheet decode is in flight so callers skip CSS backgroundImage. */
  readonly isAwaitingSheet: boolean;
  readonly spriteSrc: string | undefined;
  readonly displayWidth: number;
  readonly canvasRef: (canvas: HTMLCanvasElement | null) => void;
}

/**
 * Shared warmed-canvas state machine for DOM sprite components (`Piece`,
 * `TacticRow`, `HeroMat`, `UnifiedCardMenu`, `UnitRow`). Draws from an
 * already-warmed PixiJS atlas sheet when available and falls back to CSS
 * background-image artwork if canvas context creation or `drawImage` fails.
 *
 * For large atlas sheets (>= 1024px), crops & resizes the target card/unit
 * tile off the main thread via `requestCroppedSprite` (0.5–2ms) instead of
 * calling synchronous full-atlas `drawImage(..., "high")` (60–760ms Skia stall).
 */
export function useWarmedSpriteCanvas(
  spriteData: SpriteData | null,
  keyPrefix: string,
  height: number,
  fallbackAspect: number,
  roundWidth: boolean = true,
  preferCanvasBlit: boolean = false,
): WarmedSpriteCanvasState {
  const sheetSrc = spriteData?.src ?? null;
  const cachedSource = sheetSrc ? getWarmedSheetSource(sheetSrc) : null;
  const [loadedSheet, setLoadedSheet] = useState<{ src: string; source: CanvasImageSource } | null>(null);
  const [failedSheetSrc, setFailedSheetSrc] = useState<string | null>(null);
  const warmedSource =
    cachedSource ?? (loadedSheet && loadedSheet.src === sheetSrc ? loadedSheet.source : null);
  const isSheetFailed = sheetSrc !== null && failedSheetSrc === sheetSrc;
  const mountedCanvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    if (!preferCanvasBlit || !sheetSrc || cachedSource || isSheetFailed) return;
    let cancelled = false;
    void loadWarmedSheetSource(sheetSrc).then((source) => {
      if (cancelled) return;
      if (source) {
        setLoadedSheet({ src: sheetSrc, source });
      } else {
        setFailedSheetSrc(sheetSrc);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [preferCanvasBlit, sheetSrc, cachedSource, isSheetFailed]);

  const insetRect = spriteData ? getInsetSpriteSourceRect(spriteData) : null;
  const drawKey = spriteData ? `${keyPrefix}:${spriteData.src}` : null;
  const [failedDraw, setFailedDraw] = useState<FailedCanvasDraw | null>(null);

  const hasDrawFailure =
    drawKey !== null &&
    warmedSource !== null &&
    failedDraw?.key === drawKey &&
    failedDraw.source === warmedSource;
  const useWarmedCanvas =
    spriteData !== null && warmedSource !== null && insetRect !== null && !hasDrawFailure;
  const isAwaitingSheet =
    preferCanvasBlit && sheetSrc !== null && warmedSource === null && !isSheetFailed;

  const sx = insetRect?.sx ?? 0;
  const sy = insetRect?.sy ?? 0;
  const sw = insetRect?.sw ?? 0;
  const sh = insetRect?.sh ?? 0;
  const rawWidth = height * (insetRect?.aspectRatio ?? fallbackAspect);
  const displayWidth = roundWidth ? Math.round(rawWidth) : rawWidth;

  // Off-main-thread crop for large multi-MB sprite sheets: draws straight into the
  // mounted canvas element as soon as the tiny (~200x280) ImageBitmap resolves with
  // zero extra React commits and zero Skia main-thread mipmap stalls.
  useEffect(() => {
    if (!useWarmedCanvas || !warmedSource || !drawKey) return;
    if (!shouldUseOffThreadSpriteCrop(warmedSource)) return;
    const cached = getCachedCroppedSprite(warmedSource, sx, sy, sw, sh, displayWidth, height);
    if (cached) {
      const canvas = mountedCanvasRef.current;
      if (canvas) {
        const drawn = drawCroppedSpriteBitmap(
          canvas,
          warmedSource,
          cached,
          sx,
          sy,
          sw,
          sh,
          displayWidth,
          height,
        );
        if (!drawn) {
          setFailedDraw({ key: drawKey, source: warmedSource });
        }
      }
      return;
    }

    let cancelled = false;
    void requestCroppedSprite(warmedSource, sx, sy, sw, sh, displayWidth, height).then((bitmap) => {
      if (cancelled) return;
      const canvas = mountedCanvasRef.current;
      if (!canvas) return;
      const drawn = bitmap
        ? drawCroppedSpriteBitmap(
            canvas,
            warmedSource,
            bitmap,
            sx,
            sy,
            sw,
            sh,
            displayWidth,
            height,
          )
        : drawWarmedSprite(canvas, warmedSource, sx, sy, sw, sh, displayWidth, height);
      if (!drawn) {
        setFailedDraw({ key: drawKey, source: warmedSource });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [useWarmedCanvas, warmedSource, drawKey, sx, sy, sw, sh, displayWidth, height]);

  const canvasRef = useCallback(
    (canvas: HTMLCanvasElement | null) => {
      mountedCanvasRef.current = canvas;
      if (!canvas || !useWarmedCanvas || !warmedSource || !drawKey) return;
      if (shouldUseOffThreadSpriteCrop(warmedSource)) {
        const cached = getCachedCroppedSprite(warmedSource, sx, sy, sw, sh, displayWidth, height);
        if (!cached) {
          // Off-thread crop effect will populate this canvas in ~0.5–2ms without blocking rAF.
          return;
        }
        const drawn = drawCroppedSpriteBitmap(
          canvas,
          warmedSource,
          cached,
          sx,
          sy,
          sw,
          sh,
          displayWidth,
          height,
        );
        if (!drawn) {
          setFailedDraw({ key: drawKey, source: warmedSource });
        }
        return;
      }
      const drawn = drawWarmedSprite(
        canvas,
        warmedSource,
        sx,
        sy,
        sw,
        sh,
        displayWidth,
        height,
      );
      if (!drawn) {
        setFailedDraw({ key: drawKey, source: warmedSource });
      }
    },
    [useWarmedCanvas, warmedSource, drawKey, sx, sy, sw, sh, displayWidth, height],
  );

  return {
    useWarmedCanvas,
    isAwaitingSheet,
    spriteSrc: useWarmedCanvas && spriteData ? spriteData.src : undefined,
    displayWidth,
    canvasRef,
  };
}
