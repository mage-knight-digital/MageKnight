/**
 * Card ID constants for Mage Knight
 *
 * Each constant is a branded CardId compatible value.
 */

import type { CardId } from "./ids.js";

function cardId(id: string): CardId {
  return id as CardId;
}

export const CARD_RAGE = cardId("rage");
export const CARD_MARCH = cardId("march");
export const CARD_WOUND = cardId("wound");
