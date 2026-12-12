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

/** Leaves an enemy's token and name in view above the card. */
const STAGE_HEIGHT_SHARE = 0.525;
const STAGE_MAX_HEIGHT = 720;
/** Gap under the card, as a share of the viewport height. */
const STAGE_BOTTOM_SHARE = 0.03;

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

/** The card is held low and central, so the board or the enemy stays in view. */
export function getCardStageRect(viewport: Viewport): CardStageRect {
  const height = Math.round(Math.min(viewport.height * STAGE_HEIGHT_SHARE, STAGE_MAX_HEIGHT));
  const width = Math.round(height * CARD_ASPECT);
  return {
    left: Math.round((viewport.width - width) / 2),
    top: Math.round(viewport.height * (1 - STAGE_BOTTOM_SHARE) - height),
    width,
    height,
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
