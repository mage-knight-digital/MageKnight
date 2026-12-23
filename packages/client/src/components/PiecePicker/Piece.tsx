/**
 * Piece - a card, unit or skill token on the table, with its terms under it.
 */

import { useCallback, useState, type CSSProperties } from "react";
import { getInsetSpriteSourceRect } from "../../utils/cardAtlas";
import { getWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { drawWarmedSprite } from "../../utils/warmedSpriteCanvas";
import { getPieceSpriteData, getPieceStyle, getSkillArt, type PieceKind } from "./pieceFace";
import "./Piece.css";

interface FailedCanvasDraw {
  readonly key: string;
  readonly source: CanvasImageSource;
}

export interface PieceProps {
  readonly kind: PieceKind;
  /** The id of the card, unit or skill whose art it shows. */
  readonly artId: string;
  readonly name: string;
  readonly height: number;
  /** What picking it does or costs, or a note on why it can't be picked. */
  readonly caption?: string;
  /** What it does, for pieces that only carry a picture. */
  readonly detail?: string;
  readonly isPicked?: boolean;
  readonly onPick?: () => void;
  /** Gold is for the pieces that cost something or stand out from the rest of the row. */
  readonly hasGoldCaption?: boolean;
  readonly testId?: string;
  readonly ariaLabel?: string;
  readonly handIndex?: number;
}

export function Piece({ kind, artId, name, height, caption, detail, isPicked, onPick, hasGoldCaption, testId, ariaLabel, handIndex }: PieceProps) {
  const art = getSkillArt(kind, artId);
  const spriteData = getPieceSpriteData(kind, artId);
  const warmedSource = spriteData ? getWarmedSheetSource(spriteData.src) : null;
  const insetRect = spriteData ? getInsetSpriteSourceRect(spriteData) : null;
  const drawKey = spriteData ? `${kind}:${artId}:${spriteData.src}` : null;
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
  const aspectRatio = insetRect?.aspectRatio ?? 0;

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
        height * aspectRatio,
        height,
      );
      if (!drawn) {
        setFailedDraw({ key: drawKey, source: warmedSource });
      }
    },
    [useWarmedCanvas, warmedSource, drawKey, height, aspectRatio, sx, sy, sw, sh],
  );

  const faceStyle: CSSProperties = useWarmedCanvas
    ? { width: `${height * aspectRatio}px`, height: `${height}px` }
    : getPieceStyle(kind, artId, height);

  const face = (
    <span
      className={`piece__face piece__face--${kind}`}
      style={faceStyle}
      role="img"
      aria-label={name}
      data-sprite-src={useWarmedCanvas && spriteData ? spriteData.src : undefined}
    >
      {useWarmedCanvas && <canvas ref={canvasRef} className="piece__canvas" />}
      {!useWarmedCanvas && art && <img src={art} alt="" />}
    </span>
  );
  const terms = caption && (
    <span className={`piece__caption ${hasGoldCaption ? "piece__caption--gold" : ""}`}>{caption}</span>
  );
  const explanation = detail && <span className="piece__detail">{detail}</span>;

  // isPicked is only given for pieces that can be picked and put back.
  if (!onPick && isPicked === undefined) return <div className="piece">{face}{terms}{explanation}</div>;
  return (
    <button
      type="button"
      className="piece piece--pickable"
      onClick={onPick}
      disabled={!onPick}
      aria-label={ariaLabel}
      aria-pressed={isPicked}
      data-testid={testId}
      data-hand-index={handIndex}
      data-card-id={art ? undefined : artId}
      data-skill-id={art ? artId : undefined}
    >
      {face}
      {terms}
      {explanation}
    </button>
  );
}
