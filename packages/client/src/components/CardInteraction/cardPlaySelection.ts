import type { LegalAction } from "../../rust/types";
import { CARD_INTERACTION_STATE_ACTION_SELECT, type CardInteractionState } from "./types";
import { CARD_ACTION_BASIC, CARD_ACTION_POWERED, type ActionSelectWedge } from "./wedgeConfigs/actionSelectConfig";

/** Resolve a menu selection only against the snapshot that opened it. */
export function selectCardPlay(
  state: CardInteractionState,
  wedge: ActionSelectWedge,
  currentEpoch: number,
): { action: LegalAction; epoch: number } | null {
  if (state.type !== CARD_INTERACTION_STATE_ACTION_SELECT || state.snapshotEpoch !== currentEpoch) return null;
  const { cardActions } = state;
  let action: LegalAction | undefined;
  if (wedge.actionType === CARD_ACTION_BASIC) {
    action = cardActions.basic;
  } else if (wedge.actionType === CARD_ACTION_POWERED) {
    action = (wedge.manaColor !== undefined
      ? cardActions.powered.find((variant) => variant.manaColor === wedge.manaColor)
      : cardActions.powered[0])?.action;
  } else {
    action = cardActions.sideways.find((variant) => variant.sidewaysAs === wedge.sidewaysAs)?.action;
  }
  return action ? { action, epoch: state.snapshotEpoch } : null;
}
