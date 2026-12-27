import {
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
  CARD_INTERACTION_STATE_COMPLETING,
  CARD_INTERACTION_STATE_EFFECT_CHOICE,
  type CardInteractionAction,
  type CardInteractionState,
  type RustPendingInfo,
} from "./types";
import type { CardId } from "../../rust/types";

/**
 * The card still held up on the stage though the engine already counts it as
 * played. A play that was only just sent leaves its card in the hand until a
 * newer snapshot arrives.
 */
export function getHeldPlayedCardId(state: CardInteractionState, epoch: number): CardId | null {
  if (state.type === CARD_INTERACTION_STATE_EFFECT_CHOICE) return state.cardId;
  if (state.type !== CARD_INTERACTION_STATE_COMPLETING) return null;
  return state.isAnswer || state.snapshotEpoch !== epoch ? state.cardId : null;
}

interface AnswerSnapshot {
  readonly epoch: number;
  readonly hasChoices: boolean;
  readonly pending: RustPendingInfo | null;
}

/**
 * What the snapshot on hand means for a play that was sent. Until a snapshot
 * newer than the one it was played from arrives, it means nothing yet.
 */
export function resolvePlayAnswer(
  state: CardInteractionState,
  snapshot: AnswerSnapshot,
): CardInteractionAction | null {
  if (state.type !== CARD_INTERACTION_STATE_COMPLETING || state.snapshotEpoch === snapshot.epoch) return null;
  if (snapshot.pending?.pvpTargetPicker != null) {
    return { type: CARD_INTERACTION_ACTION_COMPLETED };
  }
  return snapshot.hasChoices && snapshot.pending
    ? { type: CARD_INTERACTION_ENGINE_CHOICE_REQUIRED, pendingChoice: snapshot.pending }
    // Anything else still pending has a screen of its own.
    : { type: CARD_INTERACTION_ACTION_COMPLETED };
}
