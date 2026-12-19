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
});
