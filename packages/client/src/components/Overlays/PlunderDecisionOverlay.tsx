/**
 * PlunderDecisionOverlay - you start your turn in a village and may plunder it.
 */

import { memo } from "react";
import { useGame } from "../../hooks/useGame";
import { findAction } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const ACTION_PLUNDER = "PlunderSite";
const ACTION_DECLINE = "DeclinePlunder";

export const PlunderDecisionOverlay = memo(function PlunderDecisionOverlay() {
  const { legalActions, sendAction } = useGame();

  const answers: readonly { id: string; text: string; detail?: string; action: LegalAction | undefined }[] = [
    {
      id: ACTION_PLUNDER,
      text: "Plunder it",
      detail: "Draw two cards and lose 1 reputation.",
      action: findAction(legalActions, ACTION_PLUNDER),
    },
    { id: ACTION_DECLINE, text: "Leave it in peace", action: findAction(legalActions, ACTION_DECLINE) },
  ];
  const plates = answers.filter(({ action }) => action !== undefined);
  if (plates.length === 0) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question="Plunder this village?"
        note="You can still recruit and heal here afterwards."
        plates={plates}
        onSelect={(id) => {
          const action = answers.find((answer) => answer.id === id)?.action;
          if (action) sendAction(action);
        }}
      />
    </TableQuestion>
  );
});
