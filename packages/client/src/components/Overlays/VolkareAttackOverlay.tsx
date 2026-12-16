import { useGame } from "../../hooks/useGame";
import {
  ACTION_RESOLVE_VOLKARE_ATTACK,
  VOLKARE_ATTACK_FLEE,
  VOLKARE_ATTACK_FULL_TURN,
  VOLKARE_ATTACK_LIMITED,
  type VolkareAttackDecision,
} from "../../rust/types";
import { formatAction } from "../../utils/formatAction";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const DETAILS: Record<VolkareAttackDecision, string> = {
  [VOLKARE_ATTACK_LIMITED]: "Fight without your usual Source die or once-per-turn skills. You won’t refill your hand.",
  [VOLKARE_ATTACK_FULL_TURN]: "Take your next turn now. You can heal and refill your hand after combat.",
  [VOLKARE_ATTACK_FLEE]: "Avoid combat. Any penalty for fleeing still applies.",
};

export function VolkareAttackOverlay() {
  const { legalActions, sendAction, epoch } = useGame();
  const plates = legalActions.flatMap((action) => {
    if (typeof action === "string" || !(ACTION_RESOLVE_VOLKARE_ATTACK in action)) return [];
    const { decision } = action.ResolveVolkareAttack;
    return [{ id: decision, text: formatAction(action), detail: DETAILS[decision], action }];
  });
  if (plates.length === 0) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question="Volkare attacks. How do you respond?"
        plates={plates}
        onSelect={(id) => {
          const answer = plates.find((plate) => plate.id === id);
          if (answer) sendAction(answer.action, epoch);
        }}
      />
    </TableQuestion>
  );
}
