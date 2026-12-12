/** The cards lying in front of the player this turn, and how each was played. */

import type { BasicManaColor, RustEvent } from "@mage-knight/shared";
import type { CardId } from "../../rust/types";
import type { GameEvent } from "../../rust/generated/GameEvent";
import { CARD_ASPECT, type Viewport } from "../CardInteraction/cardStageGeometry";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { getTableMiddle } from "../../utils/tableLayout";

const EVENT_CARD_PLAYED = "cardPlayed" as const;
const EVENT_TURN_STARTED = "turnStarted" as const;
const MODE_POWERED = "powered" as const;

const PLAYED_CARD_HEIGHT_SHARE = 0.13;
/** Gaps and margins, as shares of a played card's height. */
const CARD_GAP_SHARE = 0.09;
const ROW_MARGIN_SHARE = 0.2;

export interface PlayedCard {
  /** Tells copies of the same card apart, and survives other cards joining the row. */
  readonly key: string;
  readonly cardId: CardId;
  readonly isSideways: boolean;
  readonly isPowered: boolean;
  /** Mana spent on it. Missing for a free powered play. */
  readonly manaColor?: BasicManaColor;
}

type CardPlayedEvent = Extract<GameEvent, { readonly type: typeof EVENT_CARD_PLAYED }>;

function isCardPlayedEvent(event: RustEvent): event is CardPlayedEvent {
  return event.type === EVENT_CARD_PLAYED;
}

/** How many turns the player has started, going by the events seen so far. */
export function countOwnTurns(events: readonly RustEvent[], playerId: string | undefined): number {
  return events.filter((event) => event.type === EVENT_TURN_STARTED && event["player_id"] === playerId).length;
}

/**
 * Pair every card in the play area with the latest event that played it. Undone
 * plays stay in the event list, so older events for the same card are skipped.
 */
export function getPlayedCards(
  playArea: readonly CardId[],
  events: readonly RustEvent[],
  playerId: string,
): PlayedCard[] {
  const playsByCard = new Map<string, CardPlayedEvent[]>();
  for (const event of events) {
    if (!isCardPlayedEvent(event) || event.player_id !== playerId) continue;
    const plays = playsByCard.get(event.card_id) ?? [];
    plays.push(event);
    playsByCard.set(event.card_id, plays);
  }

  const copies = new Map<string, number>();
  for (const cardId of playArea) copies.set(cardId, (copies.get(cardId) ?? 0) + 1);

  const seen = new Map<string, number>();
  return playArea.map((cardId) => {
    const copy = seen.get(cardId) ?? 0;
    seen.set(cardId, copy + 1);
    const plays = playsByCard.get(cardId)?.slice(-(copies.get(cardId) ?? 0)) ?? [];
    const play = plays[copy];
    return {
      key: `${cardId}-${copy}`,
      cardId,
      isSideways: typeof play?.mode === "object",
      isPowered: play?.mode === MODE_POWERED,
      manaColor: play?.mana_color,
    };
  });
}

/** Leave out the card that is still held up on the stage, answering a question. */
export function withoutHeldCard(cards: readonly PlayedCard[], heldCardId: CardId | null): readonly PlayedCard[] {
  const heldIndex = cards.map((card) => card.cardId as string | null).lastIndexOf(heldCardId);
  return heldIndex === -1 ? cards : cards.filter((_, index) => index !== heldIndex);
}

export interface PlayedCardSlot {
  /** Centre of the card. */
  readonly x: number;
  readonly y: number;
  readonly rotation: number;
}

export function getPlayedCardHeight(viewport: Viewport): number {
  return Math.round(viewport.height * PLAYED_CARD_HEIGHT_SHARE);
}

/** One row between the corner plates: just above the hand, or at the table's edge when the hand is away. */
export function getPlayedCardSlots(
  cards: readonly PlayedCard[],
  viewport: Viewport,
  viewMode: CardFanViewMode,
): PlayedCardSlot[] {
  const height = getPlayedCardHeight(viewport);
  const width = height * CARD_ASPECT;
  const gap = height * CARD_GAP_SHARE;
  const margin = height * ROW_MARGIN_SHARE;
  const middle = getTableMiddle(viewport);

  const widths = cards.map((card) => (card.isSideways ? height : width));
  const natural = widths.reduce((sum, cardWidth) => sum + cardWidth, 0) + gap * Math.max(cards.length - 1, 0);
  // A long turn overlaps its cards rather than running under the plates.
  const available = middle.width - margin * 2;
  const lastWidth = widths.at(-1) ?? 0;
  const squeeze = natural > available ? Math.max(available - lastWidth, 0) / (natural - lastWidth) : 1;
  const total = squeeze < 1 ? available : natural;

  const handHeight = viewMode === "ready" ? viewport.height * CARD_FAN_BASE_SCALE : 0;
  const y = viewport.height - handHeight - margin - height / 2;

  let left = middle.left + (middle.width - total) / 2;
  return cards.map((card, index) => {
    const cardWidth = widths[index] ?? width;
    const slot = { x: left + cardWidth / 2, y, rotation: card.isSideways ? Math.PI / 2 : 0 };
    left += (cardWidth + gap) * squeeze;
    return slot;
  });
}
