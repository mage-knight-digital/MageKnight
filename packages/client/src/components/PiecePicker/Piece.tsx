/**
 * Piece - a card, unit or skill token on the table, with its terms under it.
 */

import type { CSSProperties } from "react";
import { useWarmedSpriteCanvas } from "../../hooks/useWarmedSpriteCanvas";
import { getPieceSpriteData, getPieceStyle, getSkillArt, type PieceKind } from "./pieceFace";
import "./Piece.css";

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
  const { useWarmedCanvas, spriteSrc, displayWidth, canvasRef } = useWarmedSpriteCanvas(
    spriteData,
    `${kind}:${artId}`,
    height,
    0,
    false,
  );

  const faceStyle: CSSProperties = useWarmedCanvas
    ? { width: `${displayWidth}px`, height: `${height}px` }
    : getPieceStyle(kind, artId, height);

  const face = (
    <span
      className={`piece__face piece__face--${kind}`}
      style={faceStyle}
      role="img"
      aria-label={name}
      data-sprite-src={spriteSrc}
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
