import type { LegalAction } from "../types";

export interface CardActionGroup {
  handIndex: number;
  cardId: string;
  basic?: LegalAction;
  powered: { manaColor: string | null; action: LegalAction }[];
  sideways: { sidewaysAs: string; action: LegalAction }[];
}

/**
 * Group card plays by their concrete index in the hand snapshot.
 */
export function groupCardActions(actions: LegalAction[]): Map<number, CardActionGroup> {
  const map = new Map<number, CardActionGroup>();

  for (const action of actions) {
    if (typeof action === "string") continue;

    if ("PlayCardBasic" in action) {
      const { card_id, hand_index } = action.PlayCardBasic;
      const group = getOrCreate(map, card_id, hand_index);
      group.basic = action;
    } else if ("PlayCardPowered" in action) {
      const { card_id, hand_index, mana_color } = action.PlayCardPowered;
      const group = getOrCreate(map, card_id, hand_index);
      group.powered.push({ manaColor: mana_color, action });
    } else if ("PlayCardSideways" in action) {
      const { card_id, hand_index, sideways_as } = action.PlayCardSideways;
      const group = getOrCreate(map, card_id, hand_index);
      group.sideways.push({ sidewaysAs: sideways_as, action });
    }
  }

  return map;
}

function getOrCreate(
  map: Map<number, CardActionGroup>,
  cardId: string,
  handIndex: number,
): CardActionGroup {
  let group = map.get(handIndex);
  if (!group) {
    group = { handIndex, cardId, powered: [], sideways: [] };
    map.set(handIndex, group);
  }
  return group;
}
