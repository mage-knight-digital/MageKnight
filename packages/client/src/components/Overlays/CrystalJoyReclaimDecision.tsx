/**
 * CrystalJoyReclaimDecision - as your turn ends, Crystal Joy lets you take a
 * card from your discard pile back into your hand.
 */

import type { CardId } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { actionData, isAction, type LegalAction } from "../../rust/types";
import { formatCardName } from "../../utils/formatCardName";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";

const PENDING_KIND_CRYSTAL_JOY_RECLAIM = "crystal_joy_reclaim";
const ACTION_RESOLVE_CARD_END_TURN = "ResolveCardEndTurnEffect";
const DECISION_SELECT_DISCARD = "select_discard";
const DECISION_SKIP = "skip";

interface ReclaimDecision {
  readonly type: string;
  readonly discard_index?: number | null;
}

function getDecision(action: LegalAction): ReclaimDecision | undefined {
  if (!isAction(action, ACTION_RESOLVE_CARD_END_TURN)) return undefined;
  return actionData(action)?.["decision"] as ReclaimDecision | undefined;
}

export function CrystalJoyReclaimDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  if (player?.pending?.kind !== PENDING_KIND_CRYSTAL_JOY_RECLAIM) return null;

  const discard: readonly CardId[] = player.pending.cardIds ?? [];
  const pieces = legalActions.flatMap((action) => {
    const decision = getDecision(action);
    if (decision?.type !== DECISION_SELECT_DISCARD || decision.discard_index == null) return [];
    const cardId = discard[decision.discard_index];
    if (!cardId) return [];
    return [{
      id: String(decision.discard_index),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatCardName(cardId),
      onPick: () => sendAction(action),
    }];
  });
  const skipAction = legalActions.find((action) => getDecision(action)?.type === DECISION_SKIP);
  if (pieces.length === 0 && !skipAction) return null;

  return (
    <PiecePicker
      question="Crystal Joy: take a card back into your hand"
      note="These are the cards in your discard pile."
      groups={[{ id: PENDING_KIND_CRYSTAL_JOY_RECLAIM, pieces }]}
      decline={skipAction && { label: "Take nothing", onClick: () => sendAction(skipAction) }}
    />
  );
}
