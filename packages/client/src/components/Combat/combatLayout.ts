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
const MIN_TOKEN_GAP = 4;

export interface EnemyRow {
  readonly tokenRadius: number;
  /** Width of the name plate and buttons under each token. */
  readonly plateWidth: number;
  /** Centre of each token, left to right. */
  readonly centers: readonly { readonly x: number; readonly y: number }[];
}

/** Where the enemies stand: one centred row under the phase track, smaller when there are many. */
export function getEnemyRow(viewport: Viewport, count: number): EnemyRow {
  if (count <= 0) {
    return { tokenRadius: 0, plateWidth: 0, centers: [] };
  }
  const availableWidth = viewport.width * ROW_WIDTH_SHARE;
  const preferred = Math.min(viewport.width * TOKEN_WIDTH_SHARE, viewport.height * TOKEN_HEIGHT_SHARE, TOKEN_MAX);
  const preferredGaps = TOKEN_GAP * (count - 1);
  const widest = (availableWidth - preferredGaps) / count;

  let gap = TOKEN_GAP;
  let size: number;
  if (widest >= TOKEN_MIN) {
    size = Math.min(preferred, widest);
  } else if (count > 1) {
    const fittedGap = (availableWidth - TOKEN_MIN * count) / (count - 1);
    if (fittedGap >= PLATE_GAP) {
      size = TOKEN_MIN;
      gap = fittedGap;
    } else {
      gap = Math.min(PLATE_GAP, Math.max(MIN_TOKEN_GAP, availableWidth / (count * 6)));
      size = Math.max(1, (availableWidth - gap * (count - 1)) / count);
    }
  } else {
    size = Math.max(1, Math.min(preferred, availableWidth));
  }

  const rowWidth = size * count + gap * (count - 1);
  const left = (viewport.width - rowWidth) / 2;
  const y = viewport.height * TOP_SHARE + size / 2;
  const step = size + gap;
  const plateGap = Math.min(PLATE_GAP, Math.max(2, gap * 0.5));
  const maxOuterPlate = Math.max(1, (left + size / 2) * 2);
  const maxBetweenPlates = count > 1 ? Math.max(1, step - plateGap) : size + TOKEN_GAP - PLATE_GAP;

  return {
    tokenRadius: size / 2,
    plateWidth: Math.min(PLATE_MAX_WIDTH, maxBetweenPlates, maxOuterPlate),
    centers: Array.from({ length: count }, (_, index) => ({ x: left + index * step + size / 2, y })),
  };
}
