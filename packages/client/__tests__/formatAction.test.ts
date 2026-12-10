import { describe, expect, it } from "bun:test";
import { describeDebugLegalAction } from "../src/utils/formatAction";

describe("describeDebugLegalAction", () => {
  it("formats card play variants using typed fields", () => {
    expect(
      describeDebugLegalAction({ PlayCardBasic: { hand_index: 0, card_id: "march" } }).label
    ).toBe("Play March (basic)");
    expect(
      describeDebugLegalAction({
        PlayCardPowered: { hand_index: 1, card_id: "swiftness", mana_color: "white" },
      }).label
    ).toBe("Play Swiftness (white powered)");
    expect(
      describeDebugLegalAction({
        PlayCardPowered: { hand_index: 0, card_id: "ruby_ring", mana_color: null },
      }).label
    ).toBe("Play Ruby Ring (free powered)");
    expect(
      describeDebugLegalAction({
        PlayCardSideways: { hand_index: 2, card_id: "rage", sideways_as: "move" },
      }).label
    ).toBe("Rage sideways → Move");
  });

  it("formats BuySpell and LearnAdvancedAction using card_id", () => {
    expect(
      describeDebugLegalAction({
        BuySpell: { card_id: "fireball", offer_index: 0, mana_color: "red" },
      }).label
    ).toBe("Buy spell: Fireball");
    expect(
      describeDebugLegalAction({ LearnAdvancedAction: { card_id: "ice_bolt", offer_index: 1 } }).label
    ).toBe("Learn AA: Ice Bolt");
  });

  it("formats movement, level-up, unit variants, and fallback variants", () => {
    expect(describeDebugLegalAction({ Move: { target: { q: 2, r: -1 }, cost: 2 } }).label).toBe(
      "Move to (2,-1)"
    );
    expect(
      describeDebugLegalAction({ ChooseLevelUpSkill: { skill_index: 0, from_common_pool: true } })
        .label
    ).toBe("Level skill #0 (common)");
    expect(describeDebugLegalAction("EndTurn").label).toBe("End Turn");
    expect(describeDebugLegalAction("BurnMonastery").label).toBe("Burn Monastery");
    expect(describeDebugLegalAction({ SelectArtifact: { card_id: "banner_of_glory" } }).label).toBe(
      "Select Artifact: Banner Of Glory"
    );
  });

  it("handles incomplete struct payloads safely without fabricating placeholders or throwing", () => {
    expect(describeDebugLegalAction({ PlayCardBasic: {} })).toEqual({
      isWire: false,
      variant: "PlayCardBasic",
      label: '{"PlayCardBasic":{}}',
    });
    expect(describeDebugLegalAction({ PlayCardBasic: { card_id: "march" } })).toEqual({
      isWire: false,
      variant: "PlayCardBasic",
      label: '{"PlayCardBasic":{"card_id":"march"}}',
    });
    expect(describeDebugLegalAction({ Move: {} })).toEqual({
      isWire: false,
      variant: "Move",
      label: '{"Move":{}}',
    });
  });
});
