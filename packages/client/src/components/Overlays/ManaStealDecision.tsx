/**
 * ManaStealDecision - the Mana Steal tactic takes a die out of the Source.
 */

import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractManaStealOptions } from "../../rust/legalActionUtils";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { PENDING_KIND_TACTIC_DECISION } from "./tacticDecision";

function capitalize(word: string): string {
  return word.charAt(0).toUpperCase() + word.slice(1);
}

export function ManaStealDecision() {
  const { state, legalActions, sendAction } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_TACTIC_DECISION) return null;

  const options = extractManaStealOptions(legalActions);
  if (options.length === 0) return null;

  const dice = state?.source.dice ?? [];
  return (
    <TableQuestion>
      <ChoicePlates
        question="Which die do you steal from the Source?"
        note="You can use its mana on any one turn this round."
        plates={options.map(({ dieIndex }) => {
          const die = dice[dieIndex];
          return {
            id: String(dieIndex),
            text: die ? `${capitalize(die.color)} die` : `Die ${dieIndex + 1}`,
            detail: die?.takenByPlayerId != null ? "Another player holds it now." : undefined,
          };
        })}
        onSelect={(id) => {
          const option = options.find(({ dieIndex }) => String(dieIndex) === id);
          if (option) sendAction(option.action);
        }}
      />
    </TableQuestion>
  );
}
