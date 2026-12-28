/**
 * Where a picked-up card is held, and where its effects are printed.
 *
 * The Pixi hand flies the card here and the DOM lays buttons over it, so both
 * read their numbers from this file.
 */

import {
  CARD_CATEGORY_SPELLS,
  type CardCategory,
} from "../../utils/cardAtlas";

/** Width over height of the card scans. */
export const CARD_ASPECT = 1000 / 1400;

/** Leaves an enemy's token, traits, and action buttons clearly in view above the card. */
const STAGE_HEIGHT_SHARE = 0.49;
/** On short combat viewports, trade a little card height so fortified enemy plates never clip. */
const STAGE_HEIGHT_SHARE_COMBAT_SHORT = 0.45;
const STAGE_HEIGHT_SHARE_COMBAT_TINY = 0.41;
const STAGE_MAX_HEIGHT = 680;
/** Gap under the card, as a share of the viewport height (floored at 24px on real screens). */
const STAGE_BOTTOM_SHARE = 0.032;
const STAGE_MIN_BOTTOM_MARGIN = 24;
const STAGE_EDGE_MARGIN = 12;
/** Matches .card-stage__beside padding-left (1.5rem at 16px). */
const ASIDE_GAP = 24;
/** Minimum space to the right of the card before secondary controls stack above it. */
const ASIDE_BESIDE_MIN_WIDTH = 280;
/** Width needed for two-column ChoicePlates (26.4rem + 2.2rem padding at 16px). */
const ASIDE_TWO_COL_MIN_WIDTH = 460;
/** Default minimum height preferred for ChoicePlates beside the card before lifting aside.top. */
const ASIDE_DEFAULT_MIN_HEIGHT = 260;
/** Minimum height needed above a card for heading + Undo + at least one scrollable choice row. */
const ASIDE_ABOVE_MIN_HEIGHT = 180;
/** Floor when clamping beside panel below combat enemy controls so choices remain scrollable. */
const ASIDE_CLAMPED_MIN_HEIGHT = 120;
/** Minimum free vertical room before modal ChoicePlates extends over TurnPlate down to 24px above viewport bottom. */
export const CHOICE_ASIDE_MIN_UNCLIPPED_HEIGHT = 280;
const CHOICE_MODAL_BOTTOM_CLEARANCE = 24;

/**
 * Resolve bottom clearance for modal ChoicePlates (z-index 400 over TurnPlate z-index 160).
 * In combat, or whenever resting above TurnPlate leaves < 280px (e.g. 1280x720, 1024x768,
 * 960x640, 1280x600), extend down to 24px from viewport bottom so options + Undo never clip.
 */
export function resolveChoiceAsideBottomClearance(params: {
  readonly viewportHeight: number;
  readonly stageTop: number;
  readonly bottomClearance: number;
  readonly minAsideTop?: number;
  readonly inCombat: boolean;
}): number {
  const { viewportHeight, stageTop, bottomClearance, minAsideTop, inCombat } = params;
  const effectiveTop = Math.max(STAGE_EDGE_MARGIN, minAsideTop ?? stageTop);
  const defaultRoom = viewportHeight - bottomClearance - effectiveTop;
  if (inCombat || defaultRoom < CHOICE_ASIDE_MIN_UNCLIPPED_HEIGHT) {
    return CHOICE_MODAL_BOTTOM_CLEARANCE;
  }
  return bottomClearance;
}

export interface Viewport {
  readonly width: number;
  readonly height: number;
}

export interface CardStageRect {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

export interface CardStageRectOptions {
  readonly inCombat?: boolean;
}

export interface CardStageAsideOptions {
  /** Preferred height for the aside panel (smaller for sideways card tray than ChoicePlates). */
  readonly minHeight?: number;
  /** Minimum top Y allowed (e.g. enemyControlsBottomY + 8 in combat). */
  readonly minTop?: number;
}

export interface CardStageAsideLayout {
  readonly placement: "beside" | "above";
  readonly left: number;
  readonly top: number;
  readonly maxWidth: number;
  readonly maxHeight: number;
  /** True when the available inner width cannot fit two-column ChoicePlates. */
  readonly isNarrow: boolean;
  /** True when the slot is too short for an inner scrolling list, so the whole panel scrolls. */
  readonly isShort: boolean;
}

/** The card is held low and central, so the board or the enemy stays in view with >=24px bottom margin. */
export function getCardStageRect(
  viewport: Viewport,
  options: CardStageRectOptions = {},
): CardStageRect {
  const bottomMargin = Math.min(
    Math.max(STAGE_MIN_BOTTOM_MARGIN, Math.round(viewport.height * STAGE_BOTTOM_SHARE)),
    Math.max(STAGE_EDGE_MARGIN, Math.floor(viewport.height * 0.12)),
  );
  const heightShare =
    options.inCombat && viewport.height <= 640
      ? STAGE_HEIGHT_SHARE_COMBAT_TINY
      : options.inCombat && viewport.height <= 680
        ? STAGE_HEIGHT_SHARE_COMBAT_SHORT
        : STAGE_HEIGHT_SHARE;
  const maxHeightForWidth = Math.max(1, (viewport.width - STAGE_EDGE_MARGIN * 2) / CARD_ASPECT);
  const height = Math.round(Math.min(viewport.height * heightShare, STAGE_MAX_HEIGHT, maxHeightForWidth));
  const width = Math.round(height * CARD_ASPECT);
  return {
    left: Math.round((viewport.width - width) / 2),
    top: Math.max(STAGE_EDGE_MARGIN, Math.round(viewport.height - bottomMargin - height)),
    width,
    height,
  };
}

/**
 * Where the stage's secondary controls (sideways plays or effect choices) sit.
 * Uses the space beside the card when wide enough, and stacks above the card on
 * narrow screens so every control remains on screen.
 */
export function getCardStageAsideLayout(
  viewport: Viewport,
  stage: CardStageRect,
  bottomClearance = STAGE_EDGE_MARGIN,
  options: CardStageAsideOptions = {},
): CardStageAsideLayout {
  const rightEdge = stage.left + stage.width;
  const rightSpace = viewport.width - rightEdge;
  if (rightSpace >= ASIDE_BESIDE_MIN_WIDTH) {
    const maxWidth = Math.max(0, rightSpace - STAGE_EDGE_MARGIN);
    const reservedBottom = Math.max(STAGE_EDGE_MARGIN, bottomClearance);
    const availableBottom = Math.max(STAGE_EDGE_MARGIN, viewport.height - reservedBottom);
    const requestedMinTop = options.minTop ?? STAGE_EDGE_MARGIN;
    const minTop = Math.min(
      Math.max(STAGE_EDGE_MARGIN, requestedMinTop),
      Math.max(STAGE_EDGE_MARGIN, availableBottom - ASIDE_CLAMPED_MIN_HEIGHT),
    );
    const preferredHeight = options.minHeight ?? ASIDE_DEFAULT_MIN_HEIGHT;
    const minNeededHeight = Math.min(preferredHeight, Math.max(0, availableBottom - minTop));
    const top = Math.max(
      minTop,
      Math.min(stage.top, availableBottom - minNeededHeight),
    );
    const maxHeight = Math.max(0, availableBottom - top);
    return {
      placement: "beside",
      left: rightEdge,
      top,
      maxWidth,
      maxHeight,
      isNarrow: maxWidth - ASIDE_GAP < ASIDE_TWO_COL_MIN_WIDTH,
      isShort: maxHeight < ASIDE_ABOVE_MIN_HEIGHT,
    };
  }

  const maxWidth = Math.max(0, viewport.width - STAGE_EDGE_MARGIN * 2);
  const aboveHeight = Math.max(0, stage.top - STAGE_EDGE_MARGIN * 2);
  const isShort = aboveHeight < ASIDE_ABOVE_MIN_HEIGHT;
  // On very short viewports, let the question scroll across the full viewport height
  // rather than collapsing the choice list to zero height above the card.
  const maxHeight = isShort ? Math.max(0, viewport.height - STAGE_EDGE_MARGIN * 2) : aboveHeight;
  return {
    placement: "above",
    left: STAGE_EDGE_MARGIN,
    top: STAGE_EDGE_MARGIN,
    maxWidth,
    maxHeight,
    isNarrow: maxWidth < ASIDE_TWO_COL_MIN_WIDTH,
    isShort,
  };
}

/** A printed effect box, in percent of the card. */
export interface CardPanel {
  readonly top: number;
  readonly left: number;
  readonly width: number;
  readonly height: number;
}

export interface CardPanels {
  readonly basic: CardPanel;
  readonly powered: CardPanel;
}

const DEED_PANELS: CardPanels = {
  basic: { top: 57.2, left: 7, width: 86, height: 17 },
  powered: { top: 78.2, left: 7, width: 86, height: 18.6 },
};

const SPELL_PANELS: CardPanels = {
  basic: { top: 8.5, left: 15, width: 80, height: 39 },
  powered: { top: 58, left: 15, width: 80, height: 38.5 },
};

/** Actions and artifacts print both effects under the picture; spells split the card in half. */
export function getCardPanels(category: CardCategory | null): CardPanels {
  return category === CARD_CATEGORY_SPELLS ? SPELL_PANELS : DEED_PANELS;
}
