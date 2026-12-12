/**
 * GladeWoundDecision - a Magical Glade lets you throw away one Wound as your turn ends.
 */

import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { actionData, isAction } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const PENDING_KIND_GLADE_WOUND = "glade_wound_choice";
const ACTION_RESOLVE_GLADE_WOUND = "ResolveGladeWound";

const ANSWERS = [
  { id: "hand", text: "One from your hand" },
  { id: "discard", text: "One from your discard pile" },
  { id: "skip", text: "Keep them all" },
] as const;

export function GladeWoundDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_GLADE_WOUND) return null;

  const findChoice = (choice: string) =>
    legalActions.find(
      (action) => isAction(action, ACTION_RESOLVE_GLADE_WOUND) && actionData(action)?.["choice"] === choice
    );

  return (
    <TableQuestion>
      <ChoicePlates
        question="Throw away a Wound?"
        note="You ended your turn on a Magical Glade."
        plates={ANSWERS.filter(({ id }) => findChoice(id) !== undefined)}
        onSelect={(id) => {
          const action = findChoice(id);
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
}
