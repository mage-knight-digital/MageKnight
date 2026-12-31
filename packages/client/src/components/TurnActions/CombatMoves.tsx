import { useCombatActions } from "../../hooks/useCombatActions";
import { useGame } from "../../hooks/useGame";
import type { LegalAction } from "../../rust/types";
import { playSound } from "../../utils/audioManager";

const ATTACK_WORDS: Record<string, string> = {
  ranged: "ranged attack",
  siege: "siege attack",
};

const ELEMENT_WORDS: Record<string, string> = {
  physical: "physical block",
  fire: "fire block",
  ice: "ice block",
  cold_fire: "cold fire block",
};

interface CombatMove {
  readonly id: string;
  readonly label: string;
  readonly action: LegalAction;
  readonly testId?: string;
}

interface CombatMovesProps {
  /** The way on to the next phase, when the gold button is busy with an attack. */
  readonly phaseMove?: { readonly label: string; readonly action: LegalAction };
}

/** Moves in a fight that belong to no single enemy: trading points and paying for help. */
export function CombatMoves({ phaseMove }: CombatMovesProps) {
  const { sendAction, epoch } = useGame();
  const actions = useCombatActions();

  const moves: readonly CombatMove[] = [
    ...(actions.isSelectingTargets ? [] : actions.convertMoveToAttack).map(({ movePoints, attackType, action }) => ({
      id: `move-${movePoints}-${attackType}`,
      label: `Turn ${movePoints} Move into ${ATTACK_WORDS[attackType] ?? "attack"}`,
      action,
    })),
    ...actions.convertInfluenceToBlock.map(({ influencePoints, element, action }) => ({
      id: `influence-${influencePoints}-${element ?? "physical"}`,
      label: `Turn ${influencePoints} Influence into ${(element && ELEMENT_WORDS[element]) ?? "block"}`,
      action,
    })),
    ...actions.blockBoosts.map(({ element, action }) => ({
      id: `boost-${element}`,
      label: `Add your bonus to ${ELEMENT_WORDS[element] ?? "block"}`,
      action,
    })),
    ...(actions.payHeroesAssaultAction
      ? [{ id: "heroes", label: "Pay 2 Influence so Heroes join in", action: actions.payHeroesAssaultAction }]
      : []),
    ...actions.thugsDamagePayment.map(({ unitInstanceId, action }) => ({
      id: `thugs-${unitInstanceId}`,
      label: "Pay 2 Influence so Thugs can take damage",
      action,
      testId: `dock-pay-thugs-${unitInstanceId}`,
    })),
    ...(phaseMove ? [{ id: "phase", ...phaseMove }] : []),
  ];

  if (moves.length === 0) return null;
  return (
    <div className="turn-plate__moves">
      {moves.map(({ id, label, action, testId }) => (
        <button
          key={id}
          className="turn-plate__btn"
          type="button"
          data-testid={testId}
          onClick={() => {
            playSound("uiClick");
            sendAction(action, epoch);
          }}
        >
          {label}
        </button>
      ))}
    </div>
  );
}
