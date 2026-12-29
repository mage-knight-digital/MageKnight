/**
 * SparingPowerDecision - before each turn, put a card under the Sparing Power
 * tactic or take all the cards that lie there.
 */

import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import type { LegalAction } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { findTacticDecision, PENDING_KIND_TACTIC_DECISION } from "./tacticDecision";

const DECISION_STASH = "sparing_power_stash";
const DECISION_TAKE = "sparing_power_take";

export function SparingPowerDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_TACTIC_DECISION) return null;

  const stashAction = findTacticDecision(legalActions, DECISION_STASH);
  const takeAction = findTacticDecision(legalActions, DECISION_TAKE);
  if (!stashAction && !takeAction) return null;

  const storedCount = parseInt(player.pending.options[0] ?? "", 10) || 0;
  const actions: Record<string, LegalAction | undefined> = {
    [DECISION_STASH]: stashAction,
    [DECISION_TAKE]: takeAction,
  };

  return (
    <TableQuestion>
      <ChoicePlates
        question="Sparing Power"
        note={storedCount === 1 ? "One card lies under this tactic." : `${storedCount} cards lie under this tactic.`}
        plates={[
          {
            id: DECISION_STASH,
            text: "Put one more under it",
            detail: stashAction ? "The top card of your Deed deck, unseen." : "Your Deed deck is empty.",
            isDisabled: !stashAction,
          },
          {
            id: DECISION_TAKE,
            text: storedCount > 0 ? "Take them into your hand" : "Give up Sparing Power",
            detail:
              storedCount > 0
                ? "Sparing Power is then used up for this round."
                : "Take 0 cards and spend Sparing Power for the rest of this Night.",
            isDisabled: !takeAction,
          },
        ]}
        onSelect={(id) => {
          const action = actions[id];
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
}
