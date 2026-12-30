import type { Viewport } from "../CardInteraction/cardStageGeometry";
import { getTableUnit } from "../../utils/tableLayout";

const TOKEN_GAP = 32;
const TOKEN_MIN = 72;
/** Allows compact tokens when CardStage or dense late-game combat shares a short viewport (e.g. 1280x600). */
const TOKEN_VERTICAL_MIN = 44;
const TOKEN_MAX = 240;
const TOKEN_WIDTH_SHARE = 0.16;
const TOKEN_HEIGHT_SHARE = 0.24;
const ROW_WIDTH_SHARE = 0.94;

/** Minimum gap between CombatPhaseTrack bottom and the top rim of enemy tokens. */
export const PHASE_TRACK_TO_TOKEN_GAP = 24;
/** Minimum gap between RoundBoard bottom and tokens when a wide 5-6 enemy row extends under RoundBoard. */
export const ROUND_BOARD_TO_TOKEN_GAP = 12;
/** Horizontal clearance beyond RoundBoard.right before tokens must drop below RoundBoard.bottom. */
export const ROUND_BOARD_SIDE_GAP = 8;
/** Extra radius accounted for by the active/targeted stroke around enemy tokens. */
export const ENEMY_TOKEN_RIM_OFFSET = 6;
/** Default gap kept clear between bottom of enemy controls and CardStage/hand top. */
export const ENEMY_CONTROLS_BOTTOM_GAP = 20;

const PLATE_MAX_WIDTH = 216;
const PLATE_GAP = 8;
const MIN_TOKEN_GAP = 4;

/** Deterministic 3-Band vertical skeleton metrics shared by PixiEnemyCard and combatLayout. */
export const ENEMY_PLATE_GAP = 10;
export const ENEMY_PLATE_GAP_COMPACT = 6;
export const ENEMY_PLATE_BAND1_HEIGHT = 28;
export const ENEMY_PLATE_BAND1_HEIGHT_COMPACT = 22;
export const ENEMY_PLATE_BAND2_HEIGHT = 24;
export const ENEMY_PLATE_BAND2_HEIGHT_COMPACT = 20;
export const ENEMY_PLATE_BAND3_HEIGHT = 34;
export const ENEMY_PLATE_BAND3_HEIGHT_COMPACT = 28;
export const ENEMY_PLATE_BAND4_HEIGHT = 30;
export const ENEMY_PLATE_BAND4_HEIGHT_COMPACT = 26;
export const ENEMY_PLATE_ROW_GAP = 6;
export const ENEMY_PLATE_ROW_GAP_COMPACT = 4;

/** Inner 3-Band stack heights (Band 1 + Band 2 + Band 3 + inter-band gaps). */
export const ENEMY_PLATE_3BAND_INNER_HEIGHT =
  ENEMY_PLATE_BAND1_HEIGHT +
  ENEMY_PLATE_ROW_GAP +
  ENEMY_PLATE_BAND2_HEIGHT +
  ENEMY_PLATE_ROW_GAP +
  ENEMY_PLATE_BAND3_HEIGHT; // 98px

export const ENEMY_PLATE_3BAND_INNER_HEIGHT_COMPACT =
  ENEMY_PLATE_BAND1_HEIGHT_COMPACT +
  ENEMY_PLATE_ROW_GAP_COMPACT +
  ENEMY_PLATE_BAND2_HEIGHT_COMPACT +
  ENEMY_PLATE_ROW_GAP_COMPACT +
  ENEMY_PLATE_BAND3_HEIGHT_COMPACT; // 78px

/** Total reserve height below token bottom rim for standard 3-Band plates (plateGap + 3 bands). */
const DEFAULT_PLATE_RESERVE = ENEMY_PLATE_GAP + ENEMY_PLATE_3BAND_INNER_HEIGHT; // 108px

/** Deterministic height below the token rim for the uniform 3-Band enemy plate (+ optional Band 4 secondary actions). */
export function computeThreeBandPlateHeight(isCompact = false, secondaryMoveCount = 0): number {
  const plateGap = isCompact ? ENEMY_PLATE_GAP_COMPACT : ENEMY_PLATE_GAP;
  const inner = isCompact ? ENEMY_PLATE_3BAND_INNER_HEIGHT_COMPACT : ENEMY_PLATE_3BAND_INNER_HEIGHT;
  const rowGap = isCompact ? ENEMY_PLATE_ROW_GAP_COMPACT : ENEMY_PLATE_ROW_GAP;
  const band4H = isCompact ? ENEMY_PLATE_BAND4_HEIGHT_COMPACT : ENEMY_PLATE_BAND4_HEIGHT;
  return plateGap + inner + Math.max(0, secondaryMoveCount) * (rowGap + band4H);
}

export interface EnemyRow {
  readonly tokenRadius: number;
  /** Width of the name plate and buttons under each token. */
  readonly plateWidth: number;
  /** True when constrained vertical space asks enemy plates to tighten row heights. */
  readonly isCompact: boolean;
  /** Centre of each token, left to right. */
  readonly centers: readonly { readonly x: number; readonly y: number }[];
}

export interface EnemyRowOptions {
  /** Measured bottom Y of CombatPhaseTrack in viewport px. Falls back to a safe estimate. */
  readonly phaseTrackBottom?: number;
  /** Measured bottom Y of RoundBoard in viewport px (used when wide rows extend beneath RoundBoard). */
  readonly roundBoardBottom?: number;
  /** Measured right X of RoundBoard in viewport px. */
  readonly roundBoardRight?: number;
  /** Maximum Y allowed for the bottom edge of enemy plates/buttons (e.g. CardStage top - gap). */
  readonly bottomLimit?: number;
  /** Pixels reserved below each token center+radius for nameplate, traits, badges, and buttons. */
  readonly plateReserveHeight?: number;
}

/** Conservative phase-track bottom Y estimate used before DOM measurement or in unit tests. */
export function estimatePhaseTrackBottom(viewport: Viewport): number {
  const unit = getTableUnit(viewport);
  return Math.max(96, Math.round(unit * 7.2));
}

/** Where the enemies stand: one centred row dynamically fitted between the phase track and lower controls. */
export function getEnemyRow(
  viewport: Viewport,
  count: number,
  options: EnemyRowOptions = {},
): EnemyRow {
  if (count <= 0) {
    return { tokenRadius: 0, plateWidth: 0, isCompact: false, centers: [] };
  }
  const availableWidth = viewport.width * ROW_WIDTH_SHARE;
  const preferred = Math.min(viewport.width * TOKEN_WIDTH_SHARE, viewport.height * TOKEN_HEIGHT_SHARE, TOKEN_MAX);
  const preferredGaps = TOKEN_GAP * (count - 1);
  const widest = (availableWidth - preferredGaps) / count;

  let baseGap = TOKEN_GAP;
  let baseSize: number;
  if (widest >= TOKEN_MIN) {
    baseSize = Math.min(preferred, widest);
  } else if (count > 1) {
    const fittedGap = (availableWidth - TOKEN_MIN * count) / (count - 1);
    if (fittedGap >= PLATE_GAP) {
      baseSize = TOKEN_MIN;
      baseGap = fittedGap;
    } else {
      baseGap = Math.min(PLATE_GAP, Math.max(MIN_TOKEN_GAP, availableWidth / (count * 6)));
      baseSize = Math.max(1, (availableWidth - baseGap * (count - 1)) / count);
    }
  } else {
    baseSize = Math.max(1, Math.min(preferred, availableWidth));
  }

  const phaseBottom = options.phaseTrackBottom ?? estimatePhaseTrackBottom(viewport);
  const plateReserve = options.plateReserveHeight ?? DEFAULT_PLATE_RESERVE;
  const desiredPlateWidth =
    count > 1
      ? Math.min(PLATE_MAX_WIDTH, Math.floor((availableWidth - PLATE_GAP * (count - 1)) / count))
      : PLATE_MAX_WIDTH;

  const fitRowForCeiling = (ceiling: number) => {
    let size = baseSize;
    let gap = baseGap;
    let isCompact = false;

    if (options.bottomLimit !== undefined) {
      const availableForToken = options.bottomLimit - ceiling - plateReserve;
      if (availableForToken < size) {
        isCompact = true;
        size = Math.min(size, Math.max(TOKEN_VERTICAL_MIN, availableForToken));
      }
    }

    // Decouple plate width from vertical token shrinking: when spare horizontal
    // space exists, widen the gap between enemies so names/pills/buttons stay legible.
    if (count > 1 && size + gap - PLATE_GAP < desiredPlateWidth) {
      const maxGap = Math.max(gap, (availableWidth - size * count) / (count - 1));
      gap = Math.min(maxGap, desiredPlateWidth + PLATE_GAP - size);
    }

    const rowWidth = size * count + gap * (count - 1);
    const left = (viewport.width - rowWidth) / 2;
    return { size, gap, isCompact, left };
  };

  let minTokenTop = phaseBottom + PHASE_TRACK_TO_TOKEN_GAP + ENEMY_TOKEN_RIM_OFFSET;
  let fitted = fitRowForCeiling(minTokenTop);

  // For wide rows (e.g., 5-6 enemies in City Assault + Summoner) whose leftmost token reaches
  // into RoundBoard's horizontal column, push tokens safely below RoundBoard.bottom.
  if (
    options.roundBoardBottom !== undefined &&
    options.roundBoardRight !== undefined &&
    fitted.left - ENEMY_TOKEN_RIM_OFFSET < options.roundBoardRight + ROUND_BOARD_SIDE_GAP
  ) {
    const roundBoardCeiling = options.roundBoardBottom + ROUND_BOARD_TO_TOKEN_GAP + ENEMY_TOKEN_RIM_OFFSET;
    if (roundBoardCeiling > minTokenTop) {
      minTokenTop = roundBoardCeiling;
      fitted = fitRowForCeiling(minTokenTop);
    }
  }

  const { size, gap, isCompact, left } = fitted;

  // Vertically center in the free band between phase track and bottomLimit when room allows,
  // while NEVER rising closer than PHASE_TRACK_TO_TOKEN_GAP below the phase track.
  let tokenTop = minTokenTop;
  if (options.bottomLimit !== undefined) {
    const bandHeight = options.bottomLimit - minTokenTop;
    const totalNeeded = size + plateReserve;
    const spare = bandHeight - totalNeeded;
    if (spare > 0) {
      // Gentle vertical poise (sits slightly above pure center so cards/hand below feel open).
      tokenTop = minTokenTop + Math.round(spare * 0.28);
    }
  }

  const y = tokenTop + size / 2;
  const step = size + gap;
  const plateGap = Math.min(PLATE_GAP, Math.max(2, gap * 0.5));
  const maxOuterPlate = Math.max(1, (left + size / 2) * 2);
  const maxBetweenPlates = count > 1 ? Math.max(1, step - plateGap) : availableWidth;

  return {
    tokenRadius: size / 2,
    plateWidth: Math.min(PLATE_MAX_WIDTH, maxBetweenPlates, maxOuterPlate),
    isCompact,
    centers: Array.from({ length: count }, (_, index) => ({ x: left + index * step + size / 2, y })),
  };
}
