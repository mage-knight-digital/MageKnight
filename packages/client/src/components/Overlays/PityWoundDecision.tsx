/**
 * PityWoundDecision - Lost Legion Envy & Pity lets the least-famous hero(es) remove 1 Wound before drawing.
 */

import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  ACTION_RESOLVE_PITY_WOUND,
  PENDING_KIND_PITY_WOUND,
  actionData,
  isAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const ANSWERS = [
  { id: "remove", removeWound: true, text: "Remove 1 Wound from deck" },
  { id: "keep", removeWound: false, text: "Keep Wounds" },
] as const;

export function PityWoundDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_PITY_WOUND) return null;

  const findChoice = (removeWound: boolean) =>
    legalActions.find(
      (action) =>
        isAction(action, ACTION_RESOLVE_PITY_WOUND) &&
        actionData(action)?.["remove_wound"] === removeWound
    );

  return (
    <TableQuestion>
      <ChoicePlates
        question="Pity: remove a Wound?"
        note="You have the least Fame. You may remove 1 Wound from your deck before drawing your hand."
        plates={ANSWERS.filter(({ removeWound }) => findChoice(removeWound) !== undefined)}
        onSelect={(id) => {
          const entry = ANSWERS.find((answer) => answer.id === id);
          if (!entry) return;
          const action = findChoice(entry.removeWound);
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
}
