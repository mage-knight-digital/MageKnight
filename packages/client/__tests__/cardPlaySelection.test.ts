import { describe, expect, it } from "bun:test";
import { CARD_MARCH, MANA_RED, MANA_BLUE, PLAY_SIDEWAYS_AS_MOVE, type PlayableCard } from "@mage-knight/shared";
import { groupCardActions } from "../src/rust/legalActionUtils";
import type { LegalAction } from "../src/rust/types";
import { CARD_INTERACTION_STATE_ACTION_SELECT, type CardInteractionState } from "../src/components/CardInteraction/types";
import { selectCardPlay } from "../src/components/CardInteraction/cardPlaySelection";
import { buildCardPlayOptions, CARD_ACTION_POWERED } from "../src/components/CardInteraction/cardPlayOptions";

const playability: PlayableCard = {
  cardId: CARD_MARCH,
  name: "March",
  canPlayBasic: true,
  canPlayPowered: true,
  basicEffectDescription: "",
  poweredEffectDescription: "",
  isSpell: false,
  canPlaySideways: true,
  sidewaysOptions: [{ as: PLAY_SIDEWAYS_AS_MOVE, value: 1 }],
};

function openMenu(index: number, actions: LegalAction[]): CardInteractionState {
  const cardActions = groupCardActions(actions).get(index);
  if (!cardActions) throw new Error("Missing hand slot");
  return {
    type: CARD_INTERACTION_STATE_ACTION_SELECT, cardId: CARD_MARCH, cardIndex: index,
    snapshotEpoch: 12, playability, cardActions,
  };
}

describe("card play selection", () => {
  it("preserves each clicked slot and powered payment variant", () => {
    const actions: LegalAction[] = [];
    for (const hand_index of [0, 1]) {
      actions.push(
        { PlayCardBasic: { hand_index, card_id: CARD_MARCH } },
        { PlayCardSideways: { hand_index, card_id: CARD_MARCH, sideways_as: PLAY_SIDEWAYS_AS_MOVE } },
        { PlayCardPowered: { hand_index, card_id: CARD_MARCH, mana_color: MANA_RED } },
        { PlayCardPowered: { hand_index, card_id: CARD_MARCH, mana_color: MANA_BLUE } },
        { PlayCardPowered: { hand_index, card_id: CARD_MARCH, mana_color: null } },
      );
    }
    for (const index of [0, 1]) {
      const state = openMenu(index, actions);
      if (state.type !== CARD_INTERACTION_STATE_ACTION_SELECT) throw new Error("Expected action menu");
      const { basic, powered, sideways } = buildCardPlayOptions(state.cardActions);
      const options = [basic, ...powered, ...sideways];
      for (const [id, offset] of [["basic", 0], ["sideways-move", 1], ["powered-red", 2], ["powered-blue", 3], ["powered-free", 4]] as const) {
        const option = options.find((entry) => entry.id === id);
        if (!option) throw new Error(`Missing option ${id}`);
        expect(selectCardPlay(state, option, 12)).toEqual({ action: actions[index * 5 + offset]!, epoch: 12 });
        expect(selectCardPlay(state, option, 13)).toBeNull();
      }
    }
  });

  it("refuses a powered option whose manaColor is missing or does not match any legal powered variant", () => {
    const actions: LegalAction[] = [
      { PlayCardPowered: { hand_index: 0, card_id: CARD_MARCH, mana_color: MANA_RED } },
    ];
    const state = openMenu(0, actions);

    // Omitting manaColor must not fall back to the first legal powered variant.
    expect(
      selectCardPlay(state, { id: "powered-missing", actionType: CARD_ACTION_POWERED, isLegal: true }, 12)
    ).toBeNull();
    // A mismatched color must not fall back to red either.
    expect(
      selectCardPlay(state, { id: "powered-blue", actionType: CARD_ACTION_POWERED, manaColor: MANA_BLUE, isLegal: true }, 12)
    ).toBeNull();
    // Free powered (manaColor: null) must not fall back to paid red.
    expect(
      selectCardPlay(state, { id: "powered-free", actionType: CARD_ACTION_POWERED, manaColor: null, isLegal: true }, 12)
    ).toBeNull();
  });
});
