/**
 * GhostlyAttackOverlay — respond to a queued Ghostly Attack before your turn.
 */

import { useGame } from "../../hooks/useGame";
import {
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
  type GhostlyAttackDecision,
} from "../../rust/types";
import { formatAction } from "../../utils/formatAction";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const DETAILS: Record<GhostlyAttackDecision, string> = {
  [GHOSTLY_ATTACK_FULL_TURN]:
    "Take your upcoming turn now. Fight the ghostly enemies (no Attack phase, zero rewards), then finish your turn.",
  [GHOSTLY_ATTACK_LIMITED]:
    "Fight without your usual Source die or once-per-turn skills. You won't refill your hand before your regular turn.",
};

export function GhostlyAttackOverlay() {
  const { legalActions, sendAction, epoch } = useGame();
  const plates = legalActions.flatMap((action) => {
    if (typeof action === "string" || !(ACTION_RESOLVE_GHOSTLY_ATTACK in action)) return [];
    const { decision } = action.ResolveGhostlyAttack;
    return [{ id: decision, text: formatAction(action), detail: DETAILS[decision], action }];
  });
  if (plates.length === 0) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question="A Ghostly Attack intercepts you. How do you respond?"
        note="Ranged/Siege, Block, and Damage only — no Attack phase and no Fame or rewards."
        plates={plates}
        onSelect={(id) => {
          const answer = plates.find((plate) => plate.id === id);
          if (answer) sendAction(answer.action, epoch);
        }}
      />
    </TableQuestion>
  );
}
