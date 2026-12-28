/**
 * ChoiceSelection - questions asked by skills, units and sites.
 *
 * A question asked by a card being played is shown beside that card instead,
 * by UnifiedCardMenu.
 */

import { useCallback, useEffect, useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useCardInteraction } from "../CardInteraction";
import { CARD_INTERACTION_STATE_IDLE } from "../CardInteraction/types";
import { extractChoiceOptions, hasAction } from "../../rust/legalActionUtils";
import { ACTION_UNDO } from "../../rust/types";
import { ChoicePlates, getAutoResolvableSingleChoice, getChoiceQuestion } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const DEFAULT_QUESTION = "Choose one";

export function ChoiceSelection() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { state: cardInteractionState } = useCardInteraction();

  const choiceOptions = useMemo(() => extractChoiceOptions(legalActions), [legalActions]);
  const canUndo = hasAction(legalActions, ACTION_UNDO);
  const isAsking =
    choiceOptions.length > 0 &&
    cardInteractionState.type === CARD_INTERACTION_STATE_IDLE &&
    player?.pending?.pvpTargetPicker == null;

  const pendingOptions = player?.pending?.options;
  const answers = useMemo(
    () =>
      choiceOptions.map((option) => ({
        ...option,
        id: String(option.choiceIndex),
        text: pendingOptions?.[option.choiceIndex] ?? `Option ${option.choiceIndex + 1}`,
      })),
    [choiceOptions, pendingOptions],
  );

  // Skip 1-option non-payment prompts (and single payments without Undo) instead of showing a 1-button modal.
  const onlyOption = isAsking ? getAutoResolvableSingleChoice(answers, canUndo) : null;
  const isShown = isAsking && !onlyOption;

  useEffect(() => {
    if (onlyOption) sendAction(onlyOption.action, epoch);
  }, [onlyOption, sendAction, epoch]);

  const handleSelect = useCallback(
    (id: string) => {
      const option = choiceOptions.find((entry) => String(entry.choiceIndex) === id);
      if (option) sendAction(option.action, epoch);
    },
    [choiceOptions, sendAction, epoch]
  );

  if (!isShown) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question={getChoiceQuestion(player?.pending?.label ?? DEFAULT_QUESTION, answers)}
        plates={answers}
        onSelect={handleSelect}
        onUndo={canUndo ? () => sendAction(ACTION_UNDO, epoch) : undefined}
      />
    </TableQuestion>
  );
}
