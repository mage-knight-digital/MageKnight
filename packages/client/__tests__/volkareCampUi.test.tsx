import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { SITE_VOLKARES_CAMP } from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { HexTooltip } from "../src/components/HexTooltip/HexTooltip";
import { SitePanel } from "../src/components/SitePanel/SitePanel";
import { createCityHexState, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";

describe("Volkare's Camp UI", () => {
  for (const conquered of [false, true]) {
    it(`renders camp details and chains enemy animation when conquered=${conquered}`, () => {
      const hex = {
        ...createCityHexState({ shieldTokens: [] }),
        site: { siteType: SITE_VOLKARES_CAMP, isConquered: conquered, owner: null, isBurned: false, cityColor: null, mineColor: null },
        enemies: [{ color: "brown" as const, isRevealed: false, tokenId: null }],
      };
      const tooltip = renderToStaticMarkup(<HexTooltip hex={hex} coord={hex.coord} position={{ x: 1, y: 1 }} isVisible />);
      const detail = conquered ? "Recruit Keep/Village units" : "Volkare&#x27;s base camp";
      expect(tooltip).toContain("Volkare&#x27;s Camp");
      expect(tooltip).toContain(detail);
      expect(tooltip).toContain("animation-delay:0.32s");
      const ctx = createMockGameContext(createMinimalState(), []);
      const panel = renderToStaticMarkup(<OverlayProvider><GameContext.Provider value={ctx}><SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} /></GameContext.Provider></OverlayProvider>);
      expect(panel).toContain("Volkare&#x27;s Camp");
      expect(panel).toContain(detail);
      expect(panel).toContain("refugee_camp.png");
    });
  }
});
