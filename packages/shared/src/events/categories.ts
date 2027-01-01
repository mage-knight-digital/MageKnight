/**
 * Event Categories
 *
 * Category constants and types for grouping and color-coding narrated events.
 *
 * @module events/categories
 */

/**
 * Event categories for grouping and filtering events.
 * Use these constants when filtering event streams or building event handlers.
 */
export const EVENT_CATEGORY = {
  /** Game lifecycle: start, rounds, turns, end */
  LIFECYCLE: "lifecycle",
  /** Tactics selection and activation */
  TACTICS: "tactics",
  /** Player movement and map exploration */
  MOVEMENT: "movement",
  /** Combat phases, attacks, blocks, damage */
  COMBAT: "combat",
  /** Card play, draw, discard, gain, reveal */
  CARDS: "cards",
  /** Mana dice, crystals, tokens */
  MANA: "mana",
  /** Wounds and healing */
  HEALTH: "health",
  /** Fame, reputation, levels, skills */
  PROGRESSION: "progression",
  /** Unit recruitment, activation, wounds */
  UNITS: "units",
  /** Offer (market) interactions */
  OFFERS: "offers",
  /** Undo operations */
  UNDO: "undo",
  /** Effect choices requiring player input */
  CHOICE: "choice",
  /** Site interactions and rewards */
  SITES: "sites",
  /** Invalid action notifications */
  VALIDATION: "validation",
} as const;

export type EventCategory = (typeof EVENT_CATEGORY)[keyof typeof EVENT_CATEGORY];
