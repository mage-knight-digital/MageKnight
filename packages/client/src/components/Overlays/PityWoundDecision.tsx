/**
 * PityWoundDecision — Lost Legion "Envy and Pity" catch-up prompt before next-round draw.
 */

import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  ACTION_RESOLVE_PITY_WOUND,
  PENDING_KIND_PITY_WOUND,
  actionData,
  isAction,
  type LegalAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const ANSWER_REMOVE = "remove" as const;
const ANSWER_KEEP = "keep" as const;

const ANSWERS = [
  { id: ANSWER_REMOVE, removeWound: true, text: "Remove 1 Wound" },
  { id: ANSWER_KEEP, removeWound: false, text: "Keep Wounds" },
] as const;

export interface PityWoundDecisionPanelProps {
  readonly legalActions: readonly LegalAction[];
  readonly onSelect: (action: LegalAction) => void;
}

export function PityWoundDecisionPanel({
  legalActions,
  onSelect,
}: PityWoundDecisionPanelProps) {
  const findChoice = (removeWound: boolean) =>
    legalActions.find(
      (action) =>
        isAction(action, ACTION_RESOLVE_PITY_WOUND) &&
        actionData(action)?.["remove_wound"] === removeWound
    );

  const availablePlates = ANSWERS.filter(({ removeWound }) => findChoice(removeWound) !== undefined);
  if (availablePlates.length === 0) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question="Mercy for the Least Famous"
        note="Envy & Pity: You may remove 1 Wound from your Deed deck before drawing your opening hand."
        plates={availablePlates}
        onSelect={(id) => {
          const entry = ANSWERS.find((answer) => answer.id === id);
          if (!entry) return;
          const action = findChoice(entry.removeWound);
          if (action) onSelect(action);
        }}
      />
    </TableQuestion>
  );
}

export function PityWoundDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_PITY_WOUND) return null;

  return <PityWoundDecisionPanel legalActions={legalActions} onSelect={sendAction} />;
}
