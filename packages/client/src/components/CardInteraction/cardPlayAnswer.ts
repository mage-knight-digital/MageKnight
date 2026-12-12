import {
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_ENGINE_CHOICE_REQUIRED,
  type CardInteractionAction,
  type CardInteractionState,
  type RustPendingInfo,
} from "./types";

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
  if (state.type !== "completing" || state.snapshotEpoch === snapshot.epoch) return null;
  return snapshot.hasChoices && snapshot.pending
    ? { type: CARD_INTERACTION_ENGINE_CHOICE_REQUIRED, pendingChoice: snapshot.pending }
    // Anything else still pending has a screen of its own.
    : { type: CARD_INTERACTION_ACTION_COMPLETED };
}
