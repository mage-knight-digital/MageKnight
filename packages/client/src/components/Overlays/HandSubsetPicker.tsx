/**
 * HandSubsetPicker - pick cards from your hand, up to a limit, to swap for
 * others. The engine keeps track of what has been picked.
 */

import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractSubsetSelectOptions, findAction } from "../../rust/legalActionUtils";
import { ACTION_SUBSET_CONFIRM } from "../../rust/types";
import { PIECE_CARD, PiecePicker, type PickerButton } from "../PiecePicker";

interface HandSubsetPickerProps {
  readonly pendingKind: string;
  readonly question: string;
  readonly note: string;
  readonly extraAction?: PickerButton;
}

function describeSwap(count: number): string {
  if (count === 0) return "Keep this hand";
  return `Swap ${count} ${count === 1 ? "card" : "cards"}`;
}

export function HandSubsetPicker({ pendingKind, question, note, extraAction }: HandSubsetPickerProps) {
  const { legalActions, sendAction } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== pendingKind || legalActions.length === 0) return null;

  const hand = Array.isArray(player.hand) ? player.hand : [];
  const picked = new Set(player.pending.selected ?? []);
  const options = new Map(extractSubsetSelectOptions(legalActions).map((option) => [option.index, option.action]));
  const confirmAction = findAction(legalActions, ACTION_SUBSET_CONFIRM);

  return (
    <PiecePicker
      testId={`${pendingKind}-overlay`}
      question={question}
      note={hand.length > 0 ? note : "Your hand is empty."}
      groups={[{
        id: pendingKind,
        pieces: hand.map((cardId, index) => {
          const action = options.get(index);
          const name = formatEntityName(cardId);
          return {
            id: `${cardId}-${index}`,
            kind: PIECE_CARD,
            artId: cardId,
            name,
            caption: name,
            ariaLabel: `${name} (Card ${index + 1})`,
            handIndex: index,
            testId: `${pendingKind}-card-${index}`,
            isPicked: picked.has(index),
            onPick: action ? () => sendAction(action) : undefined,
          };
        }),
      }]}
      extraAction={extraAction}
      confirm={confirmAction && { label: describeSwap(picked.size), onClick: () => sendAction(confirmAction) }}
    />
  );
}
