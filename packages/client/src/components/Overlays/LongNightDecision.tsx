/**
 * LongNightDecision - your Deed deck ran out while drawing, and the Long Night
 * tactic can put some discarded cards back into it.
 */

import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE,
  TACTIC_DECISION_DATA_LONG_NIGHT_SKIP,
  type LegalAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { findTacticDecision, PENDING_KIND_TACTIC_DECISION } from "./tacticDecision";

const LONG_NIGHT_DECK_REFILL_COUNT = 3;

function countCards(count: number): string {
  return `${count} ${count === 1 ? "card" : "cards"}`;
}

export function LongNightDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (!player || player.pending?.kind !== PENDING_KIND_TACTIC_DECISION) return null;

  const activateAction = findTacticDecision(legalActions, TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE);
  const skipAction = findTacticDecision(legalActions, TACTIC_DECISION_DATA_LONG_NIGHT_SKIP);
  if (!activateAction && !skipAction) return null;

  const handCount = typeof player.hand === "number" ? player.hand : player.hand.length;
  const drawLimit = parseInt(player.pending.options[0] ?? "", 10) || player.handLimit;
  const refillCount = Math.min(LONG_NIGHT_DECK_REFILL_COUNT, player.discardCount);

  const answers: readonly { id: string; text: string; detail: string; action: LegalAction | undefined }[] = [
    {
      id: "activate",
      text: "Use Long Night",
      detail: `Put ${countCards(refillCount)} from your discard pile into your deck at random and draw on.`,
      action: activateAction,
    },
    { id: "skip", text: "Stop drawing", detail: "You keep Long Night for later this round.", action: skipAction },
  ];

  return (
    <TableQuestion>
      <ChoicePlates
        question="Your Deed deck ran out"
        note={`You hold ${countCards(handCount)} and may draw up to ${drawLimit}.`}
        plates={answers.filter(({ action }) => action !== undefined)}
        onSelect={(id) => {
          const action = answers.find((answer) => answer.id === id)?.action;
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
}
