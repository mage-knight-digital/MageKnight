import { describe, expect, it } from "bun:test";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_NECROPOLIS,
  getSitePanelInfo,
  getSiteTooltipInfo,
} from "../src/index.js";

describe("overlay tile site metadata", () => {
  it("provides readable names and move-cost notes for overlay sites", () => {
    const cases = [
      { siteType: SITE_HIDDEN_VALLEY, name: "Hidden Valley", costText: "2" },
      { siteType: SITE_NECROPOLIS, name: "Necropolis", costText: "2" },
      { siteType: SITE_GRAVEYARD, name: "Graveyard", costText: "Underlying terrain" },
    ] as const;

    for (const { siteType, name, costText } of cases) {
      const tooltip = getSiteTooltipInfo({ siteType, isConquered: false });
      expect(tooltip).not.toBeNull();
      expect(tooltip?.name).toBe(name);
      expect(tooltip?.special?.some((line) => line.includes(costText))).toBe(true);

      const panel = getSitePanelInfo({ siteType, isConquered: false });
      expect(panel).not.toBeNull();
      expect(panel?.isFortified).toBe(false);
      expect(panel?.special?.some((line) => line.includes(costText))).toBe(true);
    }

    const graveyardTooltip = getSiteTooltipInfo({ siteType: SITE_GRAVEYARD, isConquered: false });
    expect(graveyardTooltip?.interaction).toBe("Day: Night rules apply here");
    expect(graveyardTooltip?.special).toEqual([
      "Night turn start: +1 Black mana token",
      "Move cost: Underlying terrain",
    ]);

    const graveyardPanel = getSitePanelInfo({ siteType: SITE_GRAVEYARD, isConquered: false });
    expect(graveyardPanel?.sections?.map((section) => section.title)).toEqual([
      "Imbued With Dark Magic",
      "Movement",
    ]);
  });

  it("describes Necropolis Imbued With Dark Magic rules and move cost 2", () => {
    const tooltip = getSiteTooltipInfo({ siteType: SITE_NECROPOLIS, isConquered: false });
    expect(tooltip?.name).toBe("Necropolis");
    expect(tooltip?.interaction).toBe("Night rules by day; Black mana by night");
    expect(tooltip?.special).toEqual(["Move cost: 2"]);

    const panel = getSitePanelInfo({ siteType: SITE_NECROPOLIS, isConquered: false });
    expect(panel?.services).toEqual([
      "Day: Night rules apply while here",
      "Night: Start turn here to gain 1 Black mana token",
    ]);
    expect(panel?.sections?.some((s) => s.title === "Imbued With Dark Magic")).toBe(true);
    expect(
      panel?.sections?.some(
        (s) => s.title === "Movement" && s.body.includes("The move cost of the Necropolis space is 2.")
      )
    ).toBe(true);
  });

  it("exposes Magical Glade mechanics and fixed move cost for Hidden Valley", () => {
    const tooltip = getSiteTooltipInfo({ siteType: SITE_HIDDEN_VALLEY, isConquered: false });
    expect(tooltip?.name).toBe("Hidden Valley");
    expect(tooltip?.interaction).toBe("Start: Gold/black mana. End: Discard wound");
    expect(tooltip?.special).toEqual(["Move cost: 2"]);

    const panel = getSitePanelInfo({ siteType: SITE_HIDDEN_VALLEY, isConquered: false });
    expect(panel?.services).toEqual([
      "Start of turn: Gain gold mana (day) or black mana (night)",
      "End of turn: Discard 1 Wound from hand or discard pile",
    ]);
    expect(panel?.special).toEqual(["Move cost: 2 (fixed, ignores underlying terrain)"]);
    expect(panel?.sections?.map((section) => section.title)).toEqual([
      "Imbued With Magic",
      "Healing Essence",
      "Movement",
    ]);
  });
});
