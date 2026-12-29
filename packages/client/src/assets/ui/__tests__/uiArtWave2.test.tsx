import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { UI_ART, UI_CSS_ASSET_VARS } from "../index";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { GameContext } from "../../../contexts/GameContext";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import {
  computeEnemyTokenRingGeometry,
  ENEMY_RING_INNER_HOLE_RATIO,
} from "../../../components/Combat/PixiEnemyTokens";
import { ENEMY_TOKEN_RIM_OFFSET } from "../../../components/Combat/combatLayout";
import {
  computeHeroMapRingGeometry,
  HERO_RING_INNER_HOLE_RATIO,
} from "../../../components/GameBoard/pixi/rendering/hero";
import { HEX_SIZE } from "../../../components/GameBoard/pixi/types";
import { LevelUpRewardSelection } from "../../../components/Overlays/LevelUpRewardSelection";
import { PiecePicker } from "../../../components/PiecePicker/PiecePicker";

describe("Wave 2 bespoke UI assets, geometry, and emblem integration", () => {
  it("exports all 8 new Wave 2 assets in UI_ART and registers the 4 CSS custom properties", () => {
    const wave2Keys = [
      "combatEnemyRing",
      "combatDefeatedSeal",
      "heroMapRing",
      "overlayBannerPlaque",
      "ctaBrassPlate",
      "offerCardSocket",
      "victoryCrestEmblem",
      "replayChronicleHeader",
    ] as const;

    for (const key of wave2Keys) {
      const value = UI_ART[key];
      expect(typeof value).toBe("string");
      expect(value.length).toBeGreaterThan(0);
      expect(value.startsWith("data:")).toBe(false);
    }

    const cssVarNames = new Set(UI_CSS_ASSET_VARS.map(([name]) => name));
    expect(cssVarNames.has("--ui-overlay-banner")).toBe(true);
    expect(cssVarNames.has("--ui-cta-brass")).toBe(true);
    expect(cssVarNames.has("--ui-offer-socket")).toBe(true);
    expect(cssVarNames.has("--ui-replay-header")).toBe(true);
  });

  it("fits combat enemy ring inside combatLayout rim budget while seating art flush against its hollow inner lip", () => {
    for (const tokenRadius of [48, 76, 108]) {
      const { ringDiameter, artRadius, outerRadius } = computeEnemyTokenRingGeometry(tokenRadius);
      expect(outerRadius).toBeLessThanOrEqual(tokenRadius + ENEMY_TOKEN_RIM_OFFSET);
      const innerHoleRadius = (ringDiameter * ENEMY_RING_INNER_HOLE_RATIO) / 2;
      expect(artRadius).toBeCloseTo(innerHoleRadius + 1.5, 4);
    }
  });

  it("fits hero map ring compass lugs inside the hex apothem while honoring the hollow inner lip ratio", () => {
    const localMaskRadius = (HEX_SIZE * 1.4) / 2 * 0.95;
    const { artRadius, ringDiameter, outerRadius } = computeHeroMapRingGeometry(localMaskRadius);
    const hexApothem = (HEX_SIZE * Math.sqrt(3)) / 2;

    expect(outerRadius).toBeLessThan(hexApothem);
    expect(ringDiameter).toBeCloseTo((artRadius * 2) / HERO_RING_INNER_HOLE_RATIO, 4);
  });

  it("renders optional emblemSrc in PiecePicker and wires victoryCrestEmblem in LevelUpRewardSelection", () => {
    const withoutEmblem = renderToStaticMarkup(
      <OverlayProvider>
        <PiecePicker question="Choose a card" groups={[]} />
      </OverlayProvider>,
    );
    expect(withoutEmblem).not.toContain('data-testid="piece-picker-emblem"');

    const withEmblem = renderToStaticMarkup(
      <OverlayProvider>
        <PiecePicker
          emblemSrc={UI_ART.victoryCrestEmblem}
          question="Level 2: choose a Skill"
          groups={[]}
        />
      </OverlayProvider>,
    );
    expect(withEmblem).toContain('data-testid="piece-picker-emblem"');
    expect(withEmblem).toContain(UI_ART.victoryCrestEmblem);

    const player = createMinimalPlayer({
      pending: {
        kind: "level_up_reward",
        label: "Level Up",
        options: [],
        levelUpData: {
          level: 2,
          drawnSkills: ["arythea_dark_paths", "arythea_burning_power"],
          commonPoolSkills: [],
        },
      },
    });
    const state = createMinimalState({ players: [player] });
    const ctx = createMockGameContext(state, []);
    const levelUpHtml = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <LevelUpRewardSelection />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    expect(levelUpHtml).toContain('data-testid="piece-picker-emblem"');
    expect(levelUpHtml).toContain(UI_ART.victoryCrestEmblem);
  });
});
