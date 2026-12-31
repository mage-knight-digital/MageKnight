import { CARD_WOUND } from "@mage-knight/shared";
import { PENDING_KIND_DISCARD_CARDS_FOR_ATTACK } from "../../rust/types";
import { HandSubsetPicker } from "./HandSubsetPicker";

function isNonWoundCard(cardId: string): boolean {
  return cardId !== CARD_WOUND;
}

function describeDiscard(count: number): string {
  if (count === 0) return "Discard no cards";
  return `Discard ${count} ${count === 1 ? "card" : "cards"}`;
}

/** Sword of Justice / Bow of Starsdawn basic: discard any number of non-Wound cards for attack. */
export function DiscardCardsForAttackDecision() {
  return (
    <HandSubsetPicker
      pendingKind={PENDING_KIND_DISCARD_CARDS_FOR_ATTACK}
      question="Discard cards for Attack"
      note="Choose any number of non-Wound cards to discard for Attack."
      emptyNote="You have no non-Wound cards left to discard."
      filterCard={isNonWoundCard}
      describeConfirm={describeDiscard}
    />
  );
}
