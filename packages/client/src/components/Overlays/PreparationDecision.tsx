/**
 * PreparationDecision - the Preparation tactic: look through your Deed deck
 * and take one card from it.
 */

import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { PIECE_CARD, PiecePicker, type PickerButton } from "../PiecePicker";
import { DECISION_PREPARATION, getTacticDecisionData, PENDING_KIND_TACTIC_DECISION } from "./tacticDecision";

export function PreparationDecision({ returnAction }: { readonly returnAction?: PickerButton } = {}) {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_TACTIC_DECISION) return null;

  const deck = player.pending.cardIds ?? [];
  const pieces = legalActions.flatMap((action) => {
    const data = getTacticDecisionData(action);
    if (data?.["type"] !== DECISION_PREPARATION) return [];
    const deckIndex = data["deck_card_index"] as number;
    const cardId = deck[deckIndex];
    if (!cardId) return [];
    return [{
      id: String(deckIndex),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatEntityName(cardId),
      onPick: () => sendAction(action),
    }];
  });
  if (pieces.length === 0) return null;

  return (
    <PiecePicker
      question="Take any card from your Deed deck"
      note="It goes into your hand, and the rest of the deck is shuffled."
      groups={[{ id: DECISION_PREPARATION, pieces }]}
      extraAction={returnAction}
    />
  );
}
