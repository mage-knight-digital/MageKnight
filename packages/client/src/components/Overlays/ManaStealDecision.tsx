/**
 * ManaStealDecision - the Mana Steal tactic takes a die out of the Source.
 */

import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { ChoicePlates } from "../ChoicePlates";
import type { PickerButton } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";
import { DECISION_MANA_STEAL, getTacticDecisionData, PENDING_KIND_TACTIC_DECISION } from "./tacticDecision";

export function ManaStealDecision({ returnAction }: { readonly returnAction?: PickerButton } = {}) {
  const { state, legalActions, sendAction } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_TACTIC_DECISION) return null;

  const options = legalActions.flatMap((action) => {
    const data = getTacticDecisionData(action);
    return data?.["type"] === DECISION_MANA_STEAL ? [{ dieIndex: data["die_index"] as number, action }] : [];
  });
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
            text: die ? `${formatEntityName(die.color)} die` : `Die ${dieIndex + 1}`,
            detail: die?.takenByPlayerId != null ? "Another player holds it now." : undefined,
          };
        })}
        onSelect={(id) => {
          const option = options.find(({ dieIndex }) => String(dieIndex) === id);
          if (option) sendAction(option.action);
        }}
        onCancel={returnAction?.onClick}
        cancelLabel={returnAction?.label}
        cancelTestId={returnAction?.testId}
      />
    </TableQuestion>
  );
}
