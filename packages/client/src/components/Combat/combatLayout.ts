import type { Viewport } from "../CardInteraction/cardStageGeometry";

const TOKEN_GAP = 32;
const TOKEN_MIN = 72;
const TOKEN_MAX = 260;
const TOKEN_WIDTH_SHARE = 0.16;
const TOKEN_HEIGHT_SHARE = 0.25;
/** Leaves the top of the window to the phase track, and the sides to the table's edge. */
const TOP_SHARE = 0.14;
const ROW_WIDTH_SHARE = 0.94;

const PLATE_MAX_WIDTH = 210;
const PLATE_GAP = 8;

export interface EnemyRow {
  readonly tokenRadius: number;
  /** Width of the name plate and buttons under each token. */
  readonly plateWidth: number;
  /** Centre of each token, left to right. */
  readonly centers: readonly { readonly x: number; readonly y: number }[];
}

/** Where the enemies stand: one centred row under the phase track, smaller when there are many. */
export function getEnemyRow(viewport: Viewport, count: number): EnemyRow {
  const preferred = Math.min(viewport.width * TOKEN_WIDTH_SHARE, viewport.height * TOKEN_HEIGHT_SHARE, TOKEN_MAX);
  const gaps = TOKEN_GAP * Math.max(count - 1, 0);
  const widest = (viewport.width * ROW_WIDTH_SHARE - gaps) / Math.max(count, 1);
  const size = Math.max(Math.min(preferred, widest), TOKEN_MIN);
  const left = (viewport.width - (size * count + gaps)) / 2;
  const y = viewport.height * TOP_SHARE + size / 2;

  return {
    tokenRadius: size / 2,
    plateWidth: Math.min(PLATE_MAX_WIDTH, size + TOKEN_GAP - PLATE_GAP),
    centers: Array.from({ length: count }, (_, index) => ({ x: left + index * (size + TOKEN_GAP) + size / 2, y })),
  };
}
