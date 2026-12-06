import { describe, expect, it } from "bun:test";
import { MANA_RED, type CardId, type PlayableCard } from "@mage-knight/shared";
import { CARD_ACTION_POWERED, buildActionSelectConfig } from "../src/components/CardInteraction/wedgeConfigs/actionSelectConfig";

function makePlayableCard(overrides: Partial<PlayableCard> = {}): PlayableCard {
  return {
    cardId: "crystal_joy" as CardId,
    name: "Crystal Joy",
    canPlayBasic: true,
    canPlayPowered: true,
    basicEffectDescription: "",
    poweredEffectDescription: "",
    isSpell: false,
    canPlaySideways: true,
    sidewaysOptions: [{ as: "move", value: 1 }],
    ...overrides,
  };
}

describe("buildActionSelectConfig", () => {
  it("keeps free powered play distinct from mana-paid variants", () => {
    const config = buildActionSelectConfig(makePlayableCard(), false, [
      { manaColor: null },
      { manaColor: MANA_RED },
    ]);
    const powered = config.wedges.filter((w) => w.actionType === CARD_ACTION_POWERED);
    expect(powered.map((w) => [w.manaColor, w.sublabel])).toEqual([
      [null, "Free"],
      [MANA_RED, "Red Mana"],
    ]);
  });

  it("creates one powered wedge per affordable mana color for AnyBasic cards", () => {
    const config = buildActionSelectConfig(makePlayableCard(), false, [
      { manaColor: "red" },
      { manaColor: "blue" },
      { manaColor: "green" },
    ]);

    const poweredWedges = config.wedges.filter((w) => w.actionType === "powered");
    expect(poweredWedges.map((w) => ({ id: w.id, manaColor: w.manaColor, sublabel: w.sublabel }))).toEqual([
      { id: "powered-red", manaColor: "red", sublabel: "Red Mana" },
      { id: "powered-blue", manaColor: "blue", sublabel: "Blue Mana" },
      { id: "powered-green", manaColor: "green", sublabel: "Green Mana" },
    ]);
  });

  it("creates a single powered wedge when only one powered variant is available", () => {
    const config = buildActionSelectConfig(makePlayableCard(), false, [{ manaColor: "blue" }]);

    const poweredWedges = config.wedges.filter((w) => w.actionType === "powered");
    expect(poweredWedges).toHaveLength(1);
    expect(poweredWedges[0]?.id).toBe("powered");
    expect(poweredWedges[0]?.manaColor).toBe("blue");
    expect(poweredWedges[0]?.disabled).toBe(false);
  });

  it("deduplicates same-color powered variants when holding multiple copies of a card", () => {
    const marchConfig = buildActionSelectConfig(
      makePlayableCard({ cardId: "march" as CardId, name: "March" }),
      false,
      [{ manaColor: "green" }, { manaColor: "green" }]
    );

    const marchPowered = marchConfig.wedges.filter((w) => w.actionType === "powered");
    expect(marchPowered).toHaveLength(1);
    expect(marchPowered[0]?.id).toBe("powered");
    expect(marchPowered[0]?.manaColor).toBe("green");

    const crystalJoyConfig = buildActionSelectConfig(makePlayableCard(), false, [
      { manaColor: "red" },
      { manaColor: "blue" },
      { manaColor: "red" },
      { manaColor: "blue" },
    ]);

    const crystalJoyPowered = crystalJoyConfig.wedges.filter((w) => w.actionType === "powered");
    expect(crystalJoyPowered.map((w) => ({ id: w.id, weight: w.weight }))).toEqual([
      { id: "powered-red", weight: 1 },
      { id: "powered-blue", weight: 1 },
    ]);
  });

  it("creates a single disabled powered wedge when powered play is unavailable", () => {
    const config = buildActionSelectConfig(
      makePlayableCard({ canPlayPowered: false }),
      false,
      []
    );

    const poweredWedges = config.wedges.filter((w) => w.actionType === "powered");
    expect(poweredWedges).toHaveLength(1);
    expect(poweredWedges[0]?.disabled).toBe(true);
  });
});
