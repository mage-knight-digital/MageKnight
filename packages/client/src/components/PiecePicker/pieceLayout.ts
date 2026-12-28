/**
 * How large the pieces of a spread can be so that all of them fit on screen.
 */

import type { Viewport } from "../CardInteraction/cardStageGeometry";
import { getPieceAspect, PIECE_SKILL, type PieceKind } from "./pieceFace";

export const PIECE_GAP = 20;

const SPREAD_WIDTH_SHARE = 0.92;
/** Left for the question above the spread and the buttons under it. */
const SPREAD_HEIGHT_SHARE = 0.7;
const MAX_HEIGHT_SHARE = 0.46;
const MAX_SKILL_HEIGHT_SHARE = 0.2;
/** A row's caption, and the heading a group may have. */
const CAPTION_HEIGHT = 56;
const GROUP_HEADING_HEIGHT = 64;
const MIN_HEIGHT = 90;
const HEIGHT_STEP = 4;

export interface PieceCount {
  readonly kind: PieceKind;
  readonly count: number;
  readonly hasHeading: boolean;
}

export function getRowCount(count: number, pieceWidth: number, spreadWidth: number): number {
  const perRow = Math.max(1, Math.floor((spreadWidth + PIECE_GAP) / (pieceWidth + PIECE_GAP)));
  return Math.ceil(count / perRow);
}

function getSpreadHeight(
  groups: readonly PieceCount[],
  height: number,
  spreadWidth: number,
  captionHeight: number,
): number {
  return groups.reduce((total, { kind, count, hasHeading }) => {
    const rows = getRowCount(count, height * getPieceAspect(kind), spreadWidth);
    return total + rows * (height + captionHeight) + (hasHeading ? GROUP_HEADING_HEIGHT : 0);
  }, 0);
}

export interface PieceHeightOptions {
  readonly maxSpreadWidth?: number;
  readonly maxSpreadHeight?: number;
  /** Override per-row caption allowance when caller knows actual caption density (default 56px). */
  readonly captionHeight?: number;
}

/** One height for every piece on show, so cards of two groups can be compared. */
export function getPieceHeight(
  viewport: Viewport,
  groups: readonly PieceCount[],
  options: PieceHeightOptions = {},
): number {
  const isSkillsOnly = groups.length > 0 && groups.every(({ kind }) => kind === PIECE_SKILL);
  const captionHeight = options.captionHeight ?? CAPTION_HEIGHT;
  const baseTallest = viewport.height * (isSkillsOnly ? MAX_SKILL_HEIGHT_SHARE : MAX_HEIGHT_SHARE);
  const spreadWidth = Math.max(1, options.maxSpreadWidth ?? viewport.width * SPREAD_WIDTH_SHARE);
  const spreadHeight = Math.max(MIN_HEIGHT, options.maxSpreadHeight ?? viewport.height * SPREAD_HEIGHT_SHARE);
  // When caller passes an explicit measured band (e.g. OfferView on 1280x600), allow cards to
  // use up to 62% of viewport height so short screens don't leave dead void above corner plates.
  const tallest =
    !isSkillsOnly && options.maxSpreadHeight !== undefined
      ? Math.max(baseTallest, Math.min(viewport.height * 0.62, spreadHeight - captionHeight))
      : baseTallest;

  let height = Math.round(tallest);
  while (height > MIN_HEIGHT && getSpreadHeight(groups, height, spreadWidth, captionHeight) > spreadHeight) {
    height -= HEIGHT_STEP;
  }
  return Math.max(height, MIN_HEIGHT);
}
