import { describe, expect, it } from "bun:test";
import type { CardId, PlayableCard } from "@mage-knight/shared";
import { buildActionSelectConfig } from "../src/components/CardInteraction/wedgeConfigs/actionSelectConfig";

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
