/**
 * The art of the pieces you can pick: deed cards, units and skill tokens.
 */

import type { CSSProperties } from "react";
import type { CardId, UnitId } from "../../rust/types";
import {
  getCardSpriteData,
  getCardSpriteStyle,
  getUnitSpriteData,
  getUnitSpriteStyle,
  type SpriteData,
} from "../../utils/cardAtlas";
import { skillImagePath } from "../../utils/skillImagePath";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";

export const PIECE_CARD = "card" as const;
export const PIECE_UNIT = "unit" as const;
export const PIECE_SKILL = "skill" as const;

export type PieceKind = typeof PIECE_CARD | typeof PIECE_UNIT | typeof PIECE_SKILL;

/** Width over height. */
const SKILL_ASPECT = 1.5;

export function getPieceAspect(kind: PieceKind): number {
  return kind === PIECE_SKILL ? SKILL_ASPECT : CARD_ASPECT;
}

/** Skill art is a picture of its own; cards and units are cut from a sheet. */
export function getSkillArt(kind: PieceKind, id: string): string | null {
  return kind === PIECE_SKILL ? skillImagePath(id) : null;
}

export function getPieceSpriteData(kind: PieceKind, id: string): SpriteData | null {
  if (kind === PIECE_SKILL) return null;
  return kind === PIECE_UNIT
    ? getUnitSpriteData(id as UnitId)
    : getCardSpriteData(id as CardId);
}

export function getPieceStyle(kind: PieceKind, id: string, height: number): CSSProperties {
  const size = { width: Math.round(height * getPieceAspect(kind)), height };
  if (kind === PIECE_SKILL) return size;
  const sprite =
    kind === PIECE_UNIT ? getUnitSpriteStyle(id as UnitId, height) : getCardSpriteStyle(id as CardId, height);
  return sprite ?? size;
}
