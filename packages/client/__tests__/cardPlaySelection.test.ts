import { describe, expect, it } from "bun:test";
import type { CardId, PlayableCard } from "@mage-knight/shared";
import { groupCardActions } from "../src/rust/legalActionUtils";
import type { LegalAction } from "../src/rust/types";
import type { CardInteractionState } from "../src/components/CardInteraction/types";
import { selectCardPlay } from "../src/components/CardInteraction/cardPlaySelection";
import { buildActionSelectConfig } from "../src/components/CardInteraction/wedgeConfigs/actionSelectConfig";

const MARCH = "march";
const playability: PlayableCard = {
  cardId: MARCH as CardId,
  name: "March",
  canPlayBasic: true,
  canPlayPowered: true,
  basicEffectDescription: "",
  poweredEffectDescription: "",
  isSpell: false,
  canPlaySideways: true,
  sidewaysOptions: [{ as: "move", value: 1 }],
};

function openMenu(index: number, actions: LegalAction[]): CardInteractionState {
  const cardActions = groupCardActions(actions).get(index);
  if (!cardActions) throw new Error("Missing hand slot");
  return {
    type: "action-select", cardId: MARCH as CardId, cardIndex: index,
    snapshotEpoch: 12, playability, cardActions, sourceRect: {} as DOMRect,
  };
}

describe("card play selection", () => {
  it("preserves each clicked slot and powered payment variant", () => {
    const actions: LegalAction[] = [];
    for (const hand_index of [0, 1]) {
      actions.push(
        { PlayCardBasic: { hand_index, card_id: MARCH } },
        { PlayCardSideways: { hand_index, card_id: MARCH, sideways_as: "move" } },
        { PlayCardPowered: { hand_index, card_id: MARCH, mana_color: "red" } },
        { PlayCardPowered: { hand_index, card_id: MARCH, mana_color: "blue" } },
        { PlayCardPowered: { hand_index, card_id: MARCH, mana_color: null } },
      );
    }
    for (const index of [0, 1]) {
      const state = openMenu(index, actions);
      if (state.type !== "action-select") throw new Error("Expected action menu");
      const wedges = buildActionSelectConfig(playability, false, state.cardActions.powered).wedges;
      for (const [id, offset] of [["basic", 0], ["sideways-move", 1], ["powered-red", 2], ["powered-blue", 3], ["powered-free", 4]] as const) {
        const wedge = wedges.find((entry) => entry.id === id);
        if (!wedge) throw new Error(`Missing wedge ${id}`);
        expect(selectCardPlay(state, wedge, 12)).toEqual({ action: actions[index * 5 + offset]!, epoch: 12 });
        expect(selectCardPlay(state, wedge, 13)).toBeNull();
      }
    }
  });
});
