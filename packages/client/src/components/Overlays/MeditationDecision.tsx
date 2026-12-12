/**
 * MeditationDecision - the Meditation spell puts discarded cards back into your
 * Deed deck: first pick them, then say where they go.
 */

import type { CardId } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { findAction } from "../../rust/legalActionUtils";
import { actionData, isAction, type LegalAction } from "../../rust/types";
import { formatCardName } from "../../utils/formatCardName";
import { ChoicePlates } from "../ChoicePlates";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";

const PENDING_KIND_MEDITATION = "meditation";
const ACTION_RESOLVE_MEDITATION = "ResolveMeditation";
const ACTION_DONE_SELECTING = "MeditationDoneSelecting";

interface MeditationStep {
  readonly action: LegalAction;
  readonly index: number;
  /** Null while picking cards; then whether they go on top of the deck. */
  readonly onTop: boolean | null;
}

function getSteps(legalActions: readonly LegalAction[]): MeditationStep[] {
  return legalActions.flatMap((action) => {
    if (!isAction(action, ACTION_RESOLVE_MEDITATION)) return [];
    const data = actionData(action);
    return [{
      action,
      index: data?.["selection_index"] as number,
      onTop: (data?.["place_on_top"] as boolean | null | undefined) ?? null,
    }];
  });
}

function describePlacement({ index, onTop }: MeditationStep, cards: readonly CardId[]): string {
  const place = onTop ? "On top" : "At the bottom";
  const first = cards[index];
  const second = cards[1 - index];
  if (cards.length !== 2 || !first || !second || first === second) return place;
  return `${place}: ${formatCardName(first)}, then ${formatCardName(second)}`;
}

export function MeditationDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_MEDITATION) return null;

  // The discard pile while picking, the picked cards once they are placed.
  const cards: readonly CardId[] = player.pending.cardIds ?? [];
  const steps = getSteps(legalActions);
  const placements = steps.filter(({ onTop }) => onTop !== null);

  if (placements.length > 0) {
    return (
      <TableQuestion>
        <ChoicePlates
          question="Where in your Deed deck?"
          plates={placements.map((step, index) => ({ id: String(index), text: describePlacement(step, cards) }))}
          onSelect={(id) => {
            const step = placements[Number(id)];
            if (step) sendAction(step.action);
          }}
        />
      </TableQuestion>
    );
  }

  const doneAction = findAction(legalActions, ACTION_DONE_SELECTING);
  const pieces = steps.flatMap(({ action, index }) => {
    const cardId = cards[index];
    if (!cardId) return [];
    return [{
      id: String(index),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatCardName(cardId),
      onPick: () => sendAction(action),
    }];
  });
  if (pieces.length === 0 && !doneAction) return null;

  return (
    <PiecePicker
      question="Pick a card to put back into your deck"
      note="These are the cards in your discard pile."
      groups={[{ id: PENDING_KIND_MEDITATION, pieces }]}
      confirm={doneAction && { label: "Done", onClick: () => sendAction(doneAction) }}
    />
  );
}
