/** The cards lying in front of the player this turn, and how each was played. */

import {
  humanizeEffectDescription,
  parseManaPaymentText,
  type BasicManaColor,
  type RustEvent,
} from "@mage-knight/shared";
import { RUST_EVENT_ROUND_ENDED, RUST_EVENT_TURN_STARTED, type CardId } from "../../rust/types";
import type { GameEvent } from "../../rust/generated/GameEvent";
import { CARD_ASPECT, type Viewport } from "../CardInteraction/cardStageGeometry";
import { CARD_FAN_BASE_SCALE, type CardFanViewMode } from "../../utils/cardFanLayout";
import { STANDARD_VIEW_MODE_OFFSETS } from "../../utils/carouselViewModes";
import { getTableMiddle, getTableUnit } from "../../utils/tableLayout";

const EVENT_CARD_PLAYED = "cardPlayed" as const;
const EVENT_CHOICE_RESOLVED = "choiceResolved" as const;
const EVENT_UNDONE = "undone" as const;
const MODE_POWERED = "powered" as const;

const SIDEWAYS_BADGE_LABELS: Readonly<Record<string, string>> = {
  move: "+1 Move",
  influence: "+1 Infl",
  attack: "+1 Attack",
  block: "+1 Block",
};

/** Standalone reversible non-card actions that push their own undo frame. */
const OTHER_REVERSIBLE_EVENTS: ReadonlySet<string> = new Set([
  "playerMoved",
  "unitActivated",
  "skillUsed",
  "blockDeclared",
  "attackResolved",
  "damageAssigned",
  "combatPhaseEnded",
  "unitRecruited",
  "siteInteractionStarted",
  "siteInteractionCompleted",
  "rested",
  "restCompleted",
  "subsetSelectionStarted",
  "subsetSelectionConfirmed",
  EVENT_CHOICE_RESOLVED,
  "actionTaken",
]);

const PLAYED_CARD_HEIGHT_SHARE = 0.13;
/** Gaps and margins, as shares of a played card's height. */
const CARD_GAP_SHARE = 0.09;
const ROW_MARGIN_SHARE = 0.2;
/** Vertical padding around played cards inside the leather tray mat. */
export const PLAYED_CARD_TRAY_PAD_Y = 10;
/** Minimum rendered height of the leather play-area tray mat (matches PixiPlayArea TRAY_MAT_MIN_H). */
export const PLAYED_CARD_TRAY_MIN_HEIGHT = 88;
/** Visual margin accounting for effect-badge/border envelope on compact screens. */
export const PLAYED_CARD_EFFECT_BADGE_ALLOWANCE = 10;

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
type ChoiceResolvedEvent = Extract<GameEvent, { readonly type: typeof EVENT_CHOICE_RESOLVED }>;

function isCardPlayedEvent(event: RustEvent): event is CardPlayedEvent {
  return event.type === EVENT_CARD_PLAYED;
}

function isChoiceResolvedEvent(event: RustEvent): event is ChoiceResolvedEvent {
  return event.type === EVENT_CHOICE_RESOLVED;
}

/** How many turns the player has started, going by the events seen so far. */
export function countOwnTurns(events: readonly RustEvent[], playerId: string | undefined): number {
  return events.filter((event) => event.type === RUST_EVENT_TURN_STARTED && event["player_id"] === playerId).length;
}

interface IndexedCardPlay {
  readonly seq: number;
  readonly event: CardPlayedEvent;
  readonly resolvedDescription?: string;
}

type UndoStackEntry =
  | { readonly kind: "card"; readonly play: IndexedCardPlay }
  | { readonly kind: "choice"; readonly event: ChoiceResolvedEvent }
  | { readonly kind: "other" };

interface MatchedCardPlay {
  readonly key: string;
  readonly cardId: CardId;
  readonly play: CardPlayedEvent | undefined;
  readonly resolvedDescription?: string;
}

function matchSurvivingCardPlays(
  playArea: readonly CardId[],
  events: readonly RustEvent[],
  playerId: string,
): MatchedCardPlay[] {
  const stack: UndoStackEntry[] = [];
  const undoneByCard = new Map<string, IndexedCardPlay[]>();

  events.forEach((event, seq) => {
    // Keep play metadata across turnEnded while end-of-turn decisions (e.g. Crystal Joy
    // reclaim) still leave cards in playArea; reset on the next turn or round boundary.
    if (
      event.type === RUST_EVENT_ROUND_ENDED ||
      (event.type === RUST_EVENT_TURN_STARTED && event["player_id"] === playerId)
    ) {
      stack.length = 0;
      undoneByCard.clear();
      return;
    }
    if (event["player_id"] !== playerId) return;

    if (isCardPlayedEvent(event)) {
      stack.push({ kind: "card", play: { seq, event } });
    } else if (isChoiceResolvedEvent(event)) {
      stack.push({ kind: "choice", event });
    } else if (OTHER_REVERSIBLE_EVENTS.has(event.type)) {
      stack.push({ kind: "other" });
    } else if (event.type === EVENT_UNDONE) {
      const popped = stack.pop();
      if (popped?.kind === "card") {
        const list = undoneByCard.get(popped.play.event.card_id) ?? [];
        list.push(popped.play);
        undoneByCard.set(popped.play.event.card_id, list);
      }
    }
  });

  // Pair surviving effect choiceResolved descriptions with the preceding surviving play of that card,
  // ignoring mana payment choices (e.g. "Spend White Crystal") so the yielded effect badge stays intact.
  const resolvedByCardSeq = new Map<number, string>();
  const lastCardSeqById = new Map<string, number>();
  let lastCardEntry: IndexedCardPlay | null = null;
  for (const entry of stack) {
    if (entry.kind === "card") {
      lastCardSeqById.set(entry.play.event.card_id, entry.play.seq);
      lastCardEntry = entry.play;
    } else if (entry.kind === "choice") {
      const cardId = entry.event.card_id;
      const chosen = entry.event.chosen_description?.trim();
      if (!chosen || parseManaPaymentText(chosen) !== null) continue;
      if (cardId) {
        const targetSeq = lastCardSeqById.get(cardId);
        if (targetSeq !== undefined) {
          resolvedByCardSeq.set(targetSeq, chosen);
        }
      } else if (
        !entry.event.skill_id &&
        lastCardEntry &&
        /\bOR\b/i.test(lastCardEntry.event.effect_description ?? "")
      ) {
        resolvedByCardSeq.set(lastCardEntry.seq, chosen);
      }
    }
  }

  const playsByCard = new Map<string, IndexedCardPlay[]>();
  for (const entry of stack) {
    if (entry.kind !== "card") continue;
    const cardId = entry.play.event.card_id;
    const plays = playsByCard.get(cardId) ?? [];
    const resolvedDescription = resolvedByCardSeq.get(entry.play.seq);
    plays.push(resolvedDescription ? { ...entry.play, resolvedDescription } : entry.play);
    playsByCard.set(cardId, plays);
  }

  const copies = new Map<string, number>();
  for (const cardId of playArea) copies.set(cardId, (copies.get(cardId) ?? 0) + 1);

  const matchedByCard = new Map<string, IndexedCardPlay[]>();
  for (const [cardId, needed] of copies) {
    const surviving = [...(playsByCard.get(cardId) ?? [])];
    const restorable = undoneByCard.get(cardId);
    // If an interactive choice absorbed an undo, restore the most recently popped surviving play(s).
    while (surviving.length < needed && restorable && restorable.length > 0) {
      surviving.push(restorable.pop()!);
    }
    surviving.sort((a, b) => a.seq - b.seq);
    matchedByCard.set(cardId, surviving.slice(-needed));
  }

  const seen = new Map<string, number>();
  return playArea.map((cardId) => {
    const copy = seen.get(cardId) ?? 0;
    seen.set(cardId, copy + 1);
    const matched = matchedByCard.get(cardId)?.[copy];
    return {
      key: `${cardId}-${copy}`,
      cardId,
      play: matched?.event,
      resolvedDescription: matched?.resolvedDescription,
    };
  });
}

/** Format a concise yielded-effect badge (e.g. "+2 Move", "+4 Fire Atk", "+1 Block") for a played card. */
export function formatPlayedCardEffect(
  effectDescription: string | undefined,
  mode?: CardPlayedEvent["mode"],
): string | null {
  const trimmed = effectDescription?.trim();
  const raw = trimmed ? humanizeEffectDescription(trimmed) : undefined;
  if (raw) {
    const rangedOrSiege = raw.match(/^(Ranged|Siege)\s+Attack\s+(\d+)(?:\s+(Fire|Ice|Cold\s*Fire))?$/i);
    if (rangedOrSiege) {
      const kind = rangedOrSiege[1]!;
      const amount = rangedOrSiege[2]!;
      const elem = rangedOrSiege[3] ? ` ${rangedOrSiege[3]}` : "";
      return `+${amount}${elem} ${kind}`;
    }

    const attack = raw.match(/^Attack\s+(\d+)(?:\s+(Fire|Ice|Cold\s*Fire))?$/i);
    if (attack) {
      const amount = attack[1]!;
      const elem = attack[2];
      return elem ? `+${amount} ${elem} Atk` : `+${amount} Attack`;
    }

    const simpleStat = raw.match(/^(Move|Block|Influence|Healing|Heal)\s+(\d+)$/i);
    if (simpleStat) {
      const stat = simpleStat[1]!.toLowerCase();
      const amount = simpleStat[2]!;
      if (stat === "influence") return `+${amount} Infl`;
      if (stat === "healing" || stat === "heal") return `+${amount} Heal`;
      return `+${amount} ${stat.charAt(0).toUpperCase()}${stat.slice(1)}`;
    }

    const gain = raw.match(/^Gain\s+(\d+\s+)?(.+)$/i);
    if (gain) {
      const rest = `${gain[1] ?? ""}${gain[2] ?? ""}`.trim();
      if (rest.length <= 14) return `+${rest}`;
    }

    if (raw.length <= 18) return raw;
    return `${raw.slice(0, 17).trimEnd()}…`;
  }

  if (mode && typeof mode === "object" && "sideways" in mode) {
    return SIDEWAYS_BADGE_LABELS[mode.sideways] ?? "+1 Sideways";
  }

  return null;
}

/**
 * Pair every card in the play area with its surviving play event. Turn
 * boundaries reset the history and undone plays are popped before matching so
 * taking back a second copy cannot overwrite an earlier copy's metadata.
 */
export function getPlayedCards(
  playArea: readonly CardId[],
  events: readonly RustEvent[],
  playerId: string,
): PlayedCard[] {
  return matchSurvivingCardPlays(playArea, events, playerId).map(({ key, cardId, play }) => ({
    key,
    cardId,
    isSideways: typeof play?.mode === "object",
    isPowered: play?.mode === MODE_POWERED,
    manaColor: play?.mana_color,
  }));
}

/** Derive compact yielded-effect badge text per played card key from surviving play events. */
export function getPlayedCardEffectBadges(
  playArea: readonly CardId[],
  events: readonly RustEvent[],
  playerId: string,
): ReadonlyMap<string, string> {
  const badges = new Map<string, string>();
  for (const { key, play, resolvedDescription } of matchSurvivingCardPlays(playArea, events, playerId)) {
    const label = formatPlayedCardEffect(resolvedDescription ?? play?.effect_description, play?.mode);
    if (label) badges.set(key, label);
  }
  return badges;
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
  /** Scale factor applied when a single card is wider than the available middle row. */
  readonly scale: number;
}

export function getPlayedCardHeight(viewport: Viewport): number {
  return Math.round(viewport.height * PLAYED_CARD_HEIGHT_SHARE);
}

/** Top Y (viewport px) of the played-cards tray when populated, including its vertical padding. */
export function getPlayedCardTrayTopY(
  viewport: Viewport,
  viewMode: CardFanViewMode,
): number {
  const baseHeight = getPlayedCardHeight(viewport);
  const baseWidth = baseHeight * CARD_ASPECT;
  const middle = getTableMiddle(viewport);
  const readyLift = Math.max(0, -STANDARD_VIEW_MODE_OFFSETS.ready.yOffset) * viewport.height;
  const handHeight = viewMode === "ready" ? viewport.height * CARD_FAN_BASE_SCALE + readyLift + 10 : 0;
  const liftsAbovePlates = middle.width < baseWidth * 0.5;
  const rowWidth = liftsAbovePlates ? viewport.width : middle.width;
  const margin = Math.min(baseHeight * ROW_MARGIN_SHARE, rowWidth * 0.1);
  const bottomClearance = liftsAbovePlates
    ? Math.max(handHeight, getTableUnit(viewport) * 14)
    : handHeight;
  const centerY = Math.max(margin + baseHeight / 2, viewport.height - bottomClearance - margin - baseHeight / 2);
  const trayHalfHeight =
    Math.max(PLAYED_CARD_TRAY_MIN_HEIGHT / 2, baseHeight / 2 + PLAYED_CARD_TRAY_PAD_Y) +
    PLAYED_CARD_EFFECT_BADGE_ALLOWANCE;
  return Math.max(0, Math.round(centerY - trayHalfHeight));
}

/** One row between the corner plates: just above the hand, or at the table's edge when the hand is away. */
export function getPlayedCardSlots(
  cards: readonly PlayedCard[],
  viewport: Viewport,
  viewMode: CardFanViewMode,
): PlayedCardSlot[] {
  const baseHeight = getPlayedCardHeight(viewport);
  const baseWidth = baseHeight * CARD_ASPECT;
  const middle = getTableMiddle(viewport);
  const readyLift = Math.max(0, -STANDARD_VIEW_MODE_OFFSETS.ready.yOffset) * viewport.height;
  const handHeight = viewMode === "ready" ? viewport.height * CARD_FAN_BASE_SCALE + readyLift + 10 : 0;

  // When the corner plates meet (leaving no usable middle width), lift the row
  // into a visible band above the corner plates across the viewport width.
  const liftsAbovePlates = middle.width < baseWidth * 0.5;
  const rowLeft = liftsAbovePlates ? 0 : middle.left;
  const rowWidth = liftsAbovePlates ? viewport.width : middle.width;
  const margin = Math.min(baseHeight * ROW_MARGIN_SHARE, rowWidth * 0.1);
  const available = Math.max(rowWidth - margin * 2, 1);

  const maxCardWidth = cards.reduce((max, card) => Math.max(max, card.isSideways ? baseHeight : baseWidth), 0);
  const scale = maxCardWidth > 0 && maxCardWidth > available ? available / maxCardWidth : 1;
  const height = baseHeight * scale;
  const width = baseWidth * scale;
  const gap = height * CARD_GAP_SHARE;

  const widths = cards.map((card) => (card.isSideways ? height : width));
  const natural = widths.reduce((sum, cardWidth) => sum + cardWidth, 0) + gap * Math.max(cards.length - 1, 0);
  // A long turn overlaps its cards rather than running under the plates.
  // Every card has to fit, not just the last: a sideways one reaches further than the upright one over it.
  let offset = 0;
  let squeeze = 1;
  for (const cardWidth of widths) {
    if (offset + cardWidth > available && offset > 0) {
      squeeze = Math.min(squeeze, Math.max(available - cardWidth, 0) / offset);
    }
    offset += cardWidth + gap;
  }
  const total = squeeze < 1 ? available : natural;

  const bottomClearance = liftsAbovePlates
    ? Math.max(handHeight, getTableUnit(viewport) * 14)
    : handHeight;
  const y = Math.max(margin + height / 2, viewport.height - bottomClearance - margin - height / 2);

  let left = rowLeft + (rowWidth - total) / 2;
  return cards.map((card, index) => {
    const cardWidth = widths[index] ?? width;
    const slot = { x: left + cardWidth / 2, y, rotation: card.isSideways ? Math.PI / 2 : 0, scale };
    left += (cardWidth + gap) * squeeze;
    return slot;
  });
}
