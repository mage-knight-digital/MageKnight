/**
 * SpokenQuestionOverlay - the rarer questions that are answered in words, such
 * as what to do with a die or whether a Unit stays.
 */

import { memo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { findAction } from "../../rust/legalActionUtils";
import { ACTION_UNDO } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { getSpokenQuestion } from "./spokenAnswers";

export const SpokenQuestionOverlay = memo(function SpokenQuestionOverlay() {
  const { legalActions, sendAction } = useGame();
  const player = useMyPlayer();
  const asked = player && getSpokenQuestion(legalActions, player);
  if (!asked) return null;

  const undoAction = findAction(legalActions, ACTION_UNDO);
  return (
    <TableQuestion>
      <ChoicePlates
        question={asked.question}
        note={asked.note}
        plates={asked.answers.map(({ text, detail }, index) => ({ id: String(index), text, detail }))}
        onSelect={(id) => {
          const answer = asked.answers[Number(id)];
          if (answer) sendAction(answer.action);
        }}
        onUndo={undoAction ? () => sendAction(undoAction) : undefined}
      />
    </TableQuestion>
  );
});
