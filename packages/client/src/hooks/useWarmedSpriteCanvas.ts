import { useCallback, useState } from "react";
import { getInsetSpriteSourceRect, type SpriteData } from "../utils/cardAtlas";
import { getWarmedSheetSource } from "../utils/pixiTextureLoader";
import { drawWarmedSprite } from "../utils/warmedSpriteCanvas";

interface FailedCanvasDraw {
  readonly key: string;
  readonly source: CanvasImageSource;
}

export interface WarmedSpriteCanvasState {
  readonly useWarmedCanvas: boolean;
  readonly spriteSrc: string | undefined;
  readonly displayWidth: number;
  readonly canvasRef: (canvas: HTMLCanvasElement | null) => void;
}

/**
 * Shared warmed-canvas state machine for DOM sprite components (`Piece`,
 * `TacticRow`, `UnifiedCardMenu`). Draws from an already-warmed PixiJS atlas
 * sheet when available and transparently falls back to CSS background-image
 * artwork if canvas context creation or `drawImage` fails.
 */
export function useWarmedSpriteCanvas(
  spriteData: SpriteData | null,
  keyPrefix: string,
  height: number,
  fallbackAspect: number,
  roundWidth: boolean = true,
): WarmedSpriteCanvasState {
  const warmedSource = spriteData ? getWarmedSheetSource(spriteData.src) : null;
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

  const sx = insetRect?.sx ?? 0;
  const sy = insetRect?.sy ?? 0;
  const sw = insetRect?.sw ?? 0;
  const sh = insetRect?.sh ?? 0;
  const rawWidth = height * (insetRect?.aspectRatio ?? fallbackAspect);
  const displayWidth = roundWidth ? Math.round(rawWidth) : rawWidth;

  const canvasRef = useCallback(
    (canvas: HTMLCanvasElement | null) => {
      if (!canvas || !useWarmedCanvas || !warmedSource || !drawKey) return;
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
    spriteSrc: useWarmedCanvas && spriteData ? spriteData.src : undefined,
    displayWidth,
    canvasRef,
  };
}
