/**
 * Words for the questions the engine asks without wording the answers itself.
 */

import { formatEntityName } from "@mage-knight/shared";
import { DISCARD_FOR_BONUS_EFFECTS } from "../../rust/generated/discardForBonusEffects";
import { formatUnitDisplayName } from "../../rust/legalActionUtils";
import {
  ACTION_RESOLVE_CARD_END_TURN,
  PENDING_KIND_CARD_END_TURN,
  PENDING_KIND_DISCARD_FOR_BONUS,
  PENDING_KIND_SOURCE_OPENING_REROLL,
  actionData,
  actionType,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";

const END_TURN_DECISION_ACCEPT = "accept";
const ACTION_UNIT_MAINTENANCE = "ResolveUnitMaintenance";

export interface SpokenAnswer {
  readonly text: string;
  readonly detail?: string;
  readonly action: LegalAction;
}

export interface SpokenQuestion {
  readonly question: string;
  readonly note?: string;
  readonly answers: readonly SpokenAnswer[];
}

type AnswerData = Readonly<Record<string, unknown>>;

interface QuestionWords {
  readonly question: string;
  readonly note?: string;
  readonly describe: (data: AnswerData, player: ClientPlayer) => Omit<SpokenAnswer, "action">;
}

function describeDiscardBonus(data: AnswerData, player: ClientPlayer): Omit<SpokenAnswer, "action"> {
  const index = data["choice_index"] as number;
  const discards = data["discard_count"] as number;
  const pendingOption =
    player.pending?.kind === PENDING_KIND_DISCARD_FOR_BONUS
      ? player.pending.options?.[index]
      : undefined;
  const text = pendingOption || DISCARD_FOR_BONUS_EFFECTS[index] || `Effect ${index + 1}`;
  if (discards === 0) return { text };
  return { text, detail: `Made stronger by discarding ${discards} ${discards === 1 ? "card" : "cards"}` };
}

function describeMaintenance(data: AnswerData, player: ClientPlayer): Omit<SpokenAnswer, "action"> {
  const unit = player.units.find(({ instanceId }) => instanceId === data["unit_instance_id"]);
  const name = unit ? formatUnitDisplayName(unit.unitId) : "the Unit";
  if (data["keep_unit"] !== true) return { text: `Disband ${name}` };
  return {
    text: `Keep ${name}`,
    detail: `Pay a ${String(data["crystal_color"])} crystal and place ${String(data["new_mana_token_color"])} mana on them`,
  };
}

function buildSourceOpeningWords(player: ClientPlayer): QuestionWords {
  const dieNote =
    player.pending?.kind === PENDING_KIND_SOURCE_OPENING_REROLL
      ? player.pending.options?.[0]
      : undefined;
  return {
    question: "Return the extra die to the Source",
    note: dieNote || undefined,
    describe: (data) => (data["reroll"] === true ? { text: "Reroll it" } : { text: "Leave it as it is" }),
  };
}

/** Steady Tempo: the card may go back into your deck at the end of the turn. */
function buildDeckPlacementWords(player: ClientPlayer): QuestionWords {
  const cardId = player.pending?.cardIds?.[0];
  const cardName = cardId ? formatEntityName(cardId) : undefined;
  const acceptLabel = player.pending?.options?.[0] || "Put it back into the deck";
  const skipLabel = player.pending?.options?.[1] || "Discard it as usual";
  return {
    question: cardName
      ? `Put ${cardName} back into your Deed deck?`
      : "Put the card back into your Deed deck?",
    describe: (data) =>
      (data["decision"] as { readonly type?: string } | undefined)?.type === END_TURN_DECISION_ACCEPT
        ? { text: acceptLabel }
        : { text: skipLabel },
  };
}

const QUESTIONS: Readonly<Record<string, QuestionWords>> = {
  ResolveDiscardForBonus: {
    question: "What do you gain?",
    describe: describeDiscardBonus,
  },
  [ACTION_UNIT_MAINTENANCE]: {
    question: "Will your Units stay for another round?",
    describe: describeMaintenance,
  },
};

function findWords(type: string, player: ClientPlayer): QuestionWords | undefined {
  if (type === ACTION_RESOLVE_CARD_END_TURN) {
    return player.pending?.kind === PENDING_KIND_CARD_END_TURN ? buildDeckPlacementWords(player) : undefined;
  }
  if (type === "ResolveSourceOpeningReroll") {
    return buildSourceOpeningWords(player);
  }
  return QUESTIONS[type];
}

export function getSpokenQuestion(legalActions: readonly LegalAction[], player: ClientPlayer): SpokenQuestion | null {
  for (const first of legalActions) {
    const type = actionType(first);
    const words = findWords(type, player);
    if (!words) continue;
    let matching = legalActions.filter((action) => actionType(action) === type);
    if (type === ACTION_UNIT_MAINTENANCE) {
      // Resolve one pending unit at a time so crystal/token choices never mix across units.
      const firstUnitInstanceId = actionData(first)?.["unit_instance_id"];
      if (firstUnitInstanceId != null) {
        matching = matching.filter(
          (action) => actionData(action)?.["unit_instance_id"] === firstUnitInstanceId
        );
      }
    }
    return {
      question: words.question,
      note: words.note,
      answers: matching.map((action) => ({ ...words.describe(actionData(action) ?? {}, player), action })),
    };
  }
  return null;
}
