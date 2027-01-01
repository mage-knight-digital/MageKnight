/**
 * CrystalJoyReclaimDecision - as your turn ends, Crystal Joy lets you discard
 * a card from your hand to return Crystal Joy from your play area to your hand.
 */

import { formatEntityName } from "@mage-knight/shared";
import { ACTION_RESOLVE_CARD_END_TURN, actionData, isAction, type CardId, type LegalAction } from "../../rust/types";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { PIECE_CARD, PiecePicker } from "../PiecePicker";

const PENDING_KIND_CRYSTAL_JOY_RECLAIM = "crystal_joy_reclaim";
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

  const hand: readonly CardId[] = player.pending.cardIds ?? [];
  const pieces = legalActions.flatMap((action) => {
    const decision = getDecision(action);
    if (decision?.type !== DECISION_SELECT_DISCARD || decision.discard_index == null) return [];
    const cardId = hand[decision.discard_index];
    if (!cardId) return [];
    return [{
      id: String(decision.discard_index),
      kind: PIECE_CARD,
      artId: cardId,
      name: formatEntityName(cardId),
      onPick: () => sendAction(action),
    }];
  });
  const skipAction = legalActions.find((action) => getDecision(action)?.type === DECISION_SKIP);
  if (pieces.length === 0 && !skipAction) return null;

  return (
    <PiecePicker
      question="Crystal Joy: discard a card from your hand to reclaim it"
      note="The chosen card goes to your discard pile and Crystal Joy returns to your hand."
      groups={[{ id: PENDING_KIND_CRYSTAL_JOY_RECLAIM, pieces }]}
      decline={skipAction && { label: "Skip reclaim", onClick: () => sendAction(skipAction) }}
    />
  );
}
