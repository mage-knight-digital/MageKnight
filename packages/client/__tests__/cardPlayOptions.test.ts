import { describe, expect, it } from "bun:test";
import {
  CARD_MARCH,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  PLAY_SIDEWAYS_AS_INFLUENCE,
  PLAY_SIDEWAYS_AS_MOVE,
  type BasicManaColor,
} from "@mage-knight/shared";
import { buildCardPlayOptions } from "../src/components/CardInteraction/cardPlayOptions";
import { groupCardActions, type CardActionGroup } from "../src/rust/legalActionUtils";
import type { LegalAction } from "../src/rust/types";

function powered(mana_color: BasicManaColor | null): LegalAction {
  return { PlayCardPowered: { hand_index: 0, card_id: CARD_MARCH, mana_color } };
}

function groupOf(...actions: LegalAction[]): CardActionGroup {
  const group = groupCardActions(actions).get(0);
  if (!group) throw new Error("No plays for the card");
  return group;
}

const BASIC: LegalAction = { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } };

describe("buildCardPlayOptions", () => {
  it("offers one powered play per mana color it can be paid with", () => {
    const options = buildCardPlayOptions(groupOf(powered(MANA_RED), powered(MANA_BLUE), powered(MANA_GREEN)));
    expect(options.powered.map((option) => option.manaColor)).toEqual([MANA_RED, MANA_BLUE, MANA_GREEN]);
  });

  it("keeps a free powered play apart from a paid one", () => {
    const options = buildCardPlayOptions(groupOf(powered(null), powered(MANA_RED)));
    expect(options.powered.map((option) => option.manaColor)).toEqual([null, MANA_RED]);
    expect(new Set(options.powered.map((option) => option.id)).size).toBe(2);
  });

  it("lists a payment once when two copies of the card offer it", () => {
    const options = buildCardPlayOptions(groupOf(powered(MANA_GREEN), powered(MANA_GREEN)));
    expect(options.powered).toHaveLength(1);
  });

  it("still lists an effect the card prints but cannot use", () => {
    expect(buildCardPlayOptions(groupOf(BASIC))).toMatchObject({
      basic: { isLegal: true },
      powered: [{ isLegal: false }],
    });
    expect(buildCardPlayOptions(groupOf(powered(MANA_RED)))).toMatchObject({
      basic: { isLegal: false },
      powered: [{ isLegal: true }],
    });
  });

  it("lists only the sideways plays the rules allow now", () => {
    const sideways = (sideways_as: typeof PLAY_SIDEWAYS_AS_MOVE | typeof PLAY_SIDEWAYS_AS_INFLUENCE): LegalAction => ({
      PlayCardSideways: { hand_index: 0, card_id: CARD_MARCH, sideways_as },
    });
    expect(buildCardPlayOptions(groupOf(BASIC)).sideways).toEqual([]);
    expect(
      buildCardPlayOptions(groupOf(sideways(PLAY_SIDEWAYS_AS_MOVE), sideways(PLAY_SIDEWAYS_AS_INFLUENCE))).sideways.map(
        (option) => option.sidewaysAs,
      ),
    ).toEqual([PLAY_SIDEWAYS_AS_MOVE, PLAY_SIDEWAYS_AS_INFLUENCE]);
  });
});
