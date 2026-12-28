/**
 * ChoiceSelection - questions asked by skills, units and sites.
 *
 * A question asked by a card being played is shown beside that card instead,
 * by UnifiedCardMenu.
 */

import { memo, useCallback, useEffect, useMemo, useRef } from "react";
import type { RustEvent } from "@mage-knight/shared";
import { ACTION_LOG_TYPE_ACTION, type ActionLogEntry } from "../../contexts/GameContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useCardInteraction } from "../CardInteraction";
import { CARD_INTERACTION_STATE_IDLE } from "../CardInteraction/types";
import { extractChoiceOptions, hasAction } from "../../rust/legalActionUtils";
import { ACTION_UNDO } from "../../rust/types";
import { ChoicePlates, getAutoResolvableSingleChoice, getChoiceQuestion } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

const DEFAULT_QUESTION = "Choose one";
const EVENT_UNDONE = "undone" as const;

/**
 * True when the current snapshot arrived immediately from an Undo action.
 * Used so auto-resolved 1-option choices unwind through Undo instead of re-resolving forever.
 */
export function didArriveViaUndo(
  events: readonly RustEvent[],
  actionLog: readonly ActionLogEntry[],
  playerId: string | undefined,
): boolean {
  const lastEvent = events.at(-1);
  if (lastEvent?.type === EVENT_UNDONE) {
    if (!playerId || lastEvent["player_id"] === playerId) return true;
  }
  const lastLog = actionLog.at(-1);
  return lastLog?.type === ACTION_LOG_TYPE_ACTION && lastLog.data === ACTION_UNDO;
}

export const ChoiceSelection = memo(function ChoiceSelection() {
  const { sendAction, legalActions, epoch, events, actionLog } = useGame();
  const player = useMyPlayer();
  const { state: cardInteractionState } = useCardInteraction();
  const lastAutoEpochRef = useRef<number | null>(null);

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
  const arrivedViaUndo = didArriveViaUndo(events, actionLog, player?.id);
  const autoAction = onlyOption
    ? arrivedViaUndo && canUndo
      ? ACTION_UNDO
      : onlyOption.action
    : null;
  const isShown = isAsking && !autoAction;

  useEffect(() => {
    if (!autoAction) {
      lastAutoEpochRef.current = null;
      return;
    }
    if (lastAutoEpochRef.current === epoch) return;
    if (sendAction(autoAction, epoch) !== false) {
      lastAutoEpochRef.current = epoch;
    }
  }, [autoAction, sendAction, epoch]);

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
});
