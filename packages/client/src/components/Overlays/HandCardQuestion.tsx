/**
 * HandCardQuestion - cards that ask you to throw away another card from your
 * hand: Decompose and Maximal Effect.
 */

import { memo } from "react";
import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { findAction } from "../../rust/legalActionUtils";
import { ACTION_UNDO, actionData, isAction } from "../../rust/types";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";

const QUESTIONS = [
  {
    actionType: "ResolveDecompose",
    question: "Decompose: throw away a card",
    note: "It leaves the game, and its color decides which crystals you gain.",
  },
  {
    actionType: "ResolveMaximalEffect",
    question: "Maximal Effect: throw away a card",
    note: "It leaves the game, and you use its effect several times over.",
  },
] as const;

export const HandCardQuestion = memo(function HandCardQuestion() {
  const { legalActions, sendAction } = useGame();
  const player = useMyPlayer();

  const asked = QUESTIONS.find(({ actionType }) => legalActions.some((action) => isAction(action, actionType)));
  if (!asked || !player) return null;

  const hand = Array.isArray(player.hand) ? player.hand : [];
  const undoAction = findAction(legalActions, ACTION_UNDO);
  const pieces = legalActions.flatMap((action) => {
    if (!isAction(action, asked.actionType)) return [];
    const handIndex = actionData(action)?.["hand_index"] as number;
    const cardId = hand[handIndex];
    if (!cardId) return [];
    return [{
      id: String(handIndex),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatEntityName(cardId),
      onPick: () => sendAction(action),
    }];
  });

  return (
    <PiecePicker
      question={asked.question}
      note={asked.note}
      groups={[{ id: asked.actionType, pieces }]}
      undo={undoAction && { label: "Undo", onClick: () => sendAction(undoAction) }}
    />
  );
});
