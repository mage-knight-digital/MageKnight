import type { LegalAction } from "../../rust/types";
import { CARD_INTERACTION_STATE_ACTION_SELECT, type CardInteractionState } from "./types";
import { CARD_ACTION_BASIC, CARD_ACTION_POWERED, type CardPlayOption } from "./cardPlayOptions";

/** Resolve a play only against the snapshot that picked the card up. */
export function selectCardPlay(
  state: CardInteractionState,
  option: CardPlayOption,
  currentEpoch: number,
): { action: LegalAction; epoch: number } | null {
  if (state.type !== CARD_INTERACTION_STATE_ACTION_SELECT || state.snapshotEpoch !== currentEpoch) return null;
  const { cardActions } = state;
  let action: LegalAction | undefined;
  if (option.actionType === CARD_ACTION_BASIC) {
    action = cardActions.basic;
  } else if (option.actionType === CARD_ACTION_POWERED) {
    action = cardActions.powered.find((variant) => variant.manaColor === option.manaColor)?.action;
  } else {
    action = cardActions.sideways.find((variant) => variant.sidewaysAs === option.sidewaysAs)?.action;
  }
  return action ? { action, epoch: state.snapshotEpoch } : null;
}
