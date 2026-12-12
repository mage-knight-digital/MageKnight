/**
 * Words for the questions the engine asks without wording the answers itself.
 */

import type { ClientPlayer } from "@mage-knight/shared";
import { formatUnitDisplayName } from "../../rust/legalActionUtils";
import { actionData, actionType, type LegalAction } from "../../rust/types";

const PENDING_KIND_CARD_END_TURN = "card_end_turn_effect";
const END_TURN_DECISION_ACCEPT = "accept";

/** Stout Resolve is the only card that asks this. Its effects, in the order printed on it. */
const DISCARD_FOR_BONUS_EFFECTS = ["Move", "Influence", "Attack", "Block"];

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

function describeDiscardBonus(data: AnswerData): Omit<SpokenAnswer, "action"> {
  const index = data["choice_index"] as number;
  const discards = data["discard_count"] as number;
  const text = DISCARD_FOR_BONUS_EFFECTS[index] ?? `Effect ${index + 1}`;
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

const QUESTIONS: Readonly<Record<string, QuestionWords>> = {
  ResolveDiscardForBonus: {
    question: "What do you gain?",
    describe: describeDiscardBonus,
  },
  ResolveSourceOpeningReroll: {
    question: "Return the extra die to the Source",
    describe: (data) => (data["reroll"] === true ? { text: "Reroll it" } : { text: "Leave it as it is" }),
  },
  ResolveUnitMaintenance: {
    question: "Will your Units stay for another round?",
    describe: describeMaintenance,
  },
};

/** Steady Tempo: the card may go back into your deck at the end of the turn. */
const DECK_PLACEMENT: QuestionWords = {
  question: "Put the card back into your Deed deck?",
  describe: (data) =>
    (data["decision"] as { readonly type?: string } | undefined)?.type === END_TURN_DECISION_ACCEPT
      ? { text: "Put it back into the deck" }
      : { text: "Discard it as usual" },
};
const ACTION_RESOLVE_CARD_END_TURN = "ResolveCardEndTurnEffect";

function findWords(type: string, player: ClientPlayer): QuestionWords | undefined {
  if (type === ACTION_RESOLVE_CARD_END_TURN) {
    return player.pending?.kind === PENDING_KIND_CARD_END_TURN ? DECK_PLACEMENT : undefined;
  }
  return QUESTIONS[type];
}

export function getSpokenQuestion(legalActions: readonly LegalAction[], player: ClientPlayer): SpokenQuestion | null {
  for (const first of legalActions) {
    const type = actionType(first);
    const words = findWords(type, player);
    if (!words) continue;
    return {
      question: words.question,
      note: words.note,
      answers: legalActions
        .filter((action) => actionType(action) === type)
        .map((action) => ({ ...words.describe(actionData(action) ?? {}, player), action })),
    };
  }
  return null;
}
