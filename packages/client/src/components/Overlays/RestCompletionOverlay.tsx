/**
 * RestCompletionOverlay - what you discard when you rest.
 *
 * - Standard Rest: one card other than a Wound, then any number of Wounds.
 * - Slow Recovery: one Wound, when you hold nothing else.
 * - If you healed your last card away while resting, there is nothing to discard.
 */

import { CARD_WOUND } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractSubsetSelectOptions, findAction } from "../../rust/legalActionUtils";
import { actionData, isAction } from "../../rust/types";
import { formatCardName } from "../../utils/formatCardName";
import { ChoicePlates } from "../ChoicePlates";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";

const PENDING_KIND_REST_WOUND_DISCARD = "rest_wound_discard";
const ACTION_COMPLETE_REST = "CompleteRest";
const ACTION_CONFIRM = "SubsetConfirm";
const ACTION_UNDO = "Undo";
const FINISH_RESTING = "Finish resting";

function describeWoundDiscard(count: number): string {
  if (count === 0) return "Keep the Wounds";
  return count === 1 ? "Discard one Wound" : `Discard ${count} Wounds`;
}

export function RestCompletionOverlay() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();
  if (!player) return null;

  const hand = Array.isArray(player.hand) ? player.hand : [];
  const undoAction = findAction(legalActions, ACTION_UNDO);
  const undo = undoAction && { label: "Undo", onClick: () => sendAction(undoAction) };

  if (player.pending?.kind === PENDING_KIND_REST_WOUND_DISCARD) {
    // The engine counts the Wounds alone, not their place in the hand.
    const wounds = hand.filter((cardId) => cardId === CARD_WOUND);
    const picked = new Set(player.pending.selected ?? []);
    const options = new Map(extractSubsetSelectOptions(legalActions).map(({ index, action }) => [index, action]));
    const confirmAction = findAction(legalActions, ACTION_CONFIRM);
    return (
      <PiecePicker
        question="Discard any Wounds as well?"
        note="They go to your discard pile, so they will come back when you shuffle."
        groups={[{
          id: PENDING_KIND_REST_WOUND_DISCARD,
          pieces: wounds.map((cardId, index) => {
            const action = options.get(index);
            return {
              id: String(index),
              kind: PIECE_CARD,
              artId: cardId,
              name: formatCardName(cardId),
              isPicked: picked.has(index),
              onPick: action ? () => sendAction(action) : undefined,
            };
          }),
        }]}
        confirm={confirmAction && { label: describeWoundDiscard(picked.size), onClick: () => sendAction(confirmAction) }}
        undo={undo}
      />
    );
  }

  const restActions = player.isResting ? legalActions.filter((action) => isAction(action, ACTION_COMPLETE_REST)) : [];
  const [firstAction] = restActions;
  if (!firstAction) return null;

  const pieces = restActions.flatMap((action) => {
    const handIndex = actionData(action)?.["discard_hand_index"] as number | null | undefined;
    const cardId = handIndex == null ? undefined : hand[handIndex];
    if (!cardId) return [];
    return [{
      id: String(handIndex),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatCardName(cardId),
      onPick: () => sendAction(action),
    }];
  });

  if (pieces.length === 0) {
    return (
      <TableQuestion>
        <ChoicePlates
          question="Your hand is empty"
          note="There is nothing left to discard."
          plates={[{ id: ACTION_COMPLETE_REST, text: FINISH_RESTING }]}
          onSelect={() => sendAction(firstAction)}
          onUndo={undo?.onClick}
        />
      </TableQuestion>
    );
  }

  const isSlowRecovery = hand.every((cardId) => cardId === CARD_WOUND);
  return (
    <PiecePicker
      question={isSlowRecovery ? "Rest: discard one Wound" : "Rest: discard one card"}
      note={
        isSlowRecovery
          ? "You hold nothing but Wounds, so you recover slowly."
          : hand.includes(CARD_WOUND)
            ? "After that you can discard any of your Wounds too."
            : undefined
      }
      groups={[{ id: ACTION_COMPLETE_REST, pieces }]}
      undo={undo}
    />
  );
}
