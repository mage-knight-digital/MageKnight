import { describe, expect, it } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ENEMY_COLOR_GRAY,
  ENEMY_COLOR_GREEN,
  MANA_BLUE,
  TERRAIN_DESERT,
  TERRAIN_FOREST,
  TERRAIN_HILLS,
  TERRAIN_LAKE,
  TERRAIN_MOUNTAIN,
  TERRAIN_OCEAN,
  TERRAIN_PLAINS,
  TERRAIN_SWAMP,
  TERRAIN_WASTELAND,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
} from "@mage-knight/shared";
import { createMinimalState } from "../../../../__tests__/helpers/clientStateFixtures";
import type { ClientGameState, ClientHexState } from "../../../rust/types";
import { HexTooltip } from "../../HexTooltip";
import {
  classifyMoveRisk,
  getBaseTerrainCosts,
  TERRAIN_COST_TABLE,
} from "../moveRiskPreview";

function makeHex(
  q: number,
  r: number,
  overrides: Partial<ClientHexState> = {},
): ClientHexState {
  return {
    coord: { q, r },
    tileId: "countryside_1",
    terrain: TERRAIN_PLAINS,
    site: null,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
    ...overrides,
  };
}

describe("Wave 3 Rank #3: moveRiskPreview, Terrain Inspection, and HexTooltip risk alerts", () => {
  it("exposes exact canonical Day/Night costs for all terrain types", () => {
    expect(getBaseTerrainCosts(TERRAIN_PLAINS)).toMatchObject({ dayCost: 2, nightCost: 2, isImpassable: false });
    expect(getBaseTerrainCosts(TERRAIN_HILLS)).toMatchObject({ dayCost: 3, nightCost: 3, isImpassable: false });
    expect(getBaseTerrainCosts(TERRAIN_FOREST)).toMatchObject({ dayCost: 3, nightCost: 5, differsByTimeOfDay: true });
    expect(getBaseTerrainCosts(TERRAIN_WASTELAND)).toMatchObject({ dayCost: 4, nightCost: 4, isImpassable: false });
    expect(getBaseTerrainCosts(TERRAIN_DESERT)).toMatchObject({ dayCost: 5, nightCost: 3, differsByTimeOfDay: true });
    expect(getBaseTerrainCosts(TERRAIN_SWAMP)).toMatchObject({ dayCost: 5, nightCost: 5, isImpassable: false });
    expect(getBaseTerrainCosts(TERRAIN_LAKE)).toMatchObject({ dayCost: null, nightCost: null, isImpassable: true });
    expect(getBaseTerrainCosts(TERRAIN_MOUNTAIN)).toMatchObject({ dayCost: null, nightCost: null, isImpassable: true });
    expect(getBaseTerrainCosts(TERRAIN_OCEAN)).toMatchObject({ dayCost: null, nightCost: null, isImpassable: true });
    expect(TERRAIN_COST_TABLE).toHaveLength(8);
  });

  it("detects Rampaging Provocation only when moving between two hexes both adjacent to an occupied rampaging hex", () => {
    const base = createMinimalState({ timeOfDay: TIME_OF_DAY_DAY });
    const state: ClientGameState = {
      ...base,
      map: {
        ...base.map,
        hexes: {
          "0,0": makeHex(0, 0),
          "1,0": makeHex(1, 0),
          "1,-1": makeHex(1, -1, {
            rampagingEnemies: ["orc_marauder"],
            enemies: [{ color: ENEMY_COLOR_GREEN, isRevealed: true, tokenId: "prowlers_1" }],
          }),
          "-1,0": makeHex(-1, 0),
          "0,1": makeHex(0, 1, {
            rampagingEnemies: ["orc_marauder"],
            enemies: [], // already defeated
          }),
        },
      },
    };

    // Moving (0,0) -> (1,0): both adjacent to (1,-1) -> provokes Prowlers
    const provoked = classifyMoveRisk(state, { q: 0, r: 0 }, { q: 1, r: 0 });
    expect(provoked.isTerminal).toBe(true);
    expect(provoked.provokedEnemies).toHaveLength(1);
    expect(provoked.headline).toContain("Provokes Prowlers into combat");

    // Moving (0,0) -> (-1,0): (-1,0) is NOT adjacent to (1,-1) -> safe
    const movingAway = classifyMoveRisk(state, { q: 0, r: 0 }, { q: -1, r: 0 });
    expect(movingAway.isTerminal).toBe(false);
    expect(movingAway.provokedEnemies).toHaveLength(0);
  });

  it("detects Fortified Site Assault (Keep, Mage Tower, City, Megapolis, opponent Keep) with Night reveal & Wall details", () => {
    const base = createMinimalState({ timeOfDay: TIME_OF_DAY_NIGHT });
    const state: ClientGameState = {
      ...base,
      map: {
        ...base.map,
        walls: [{ a: { q: 0, r: 0 }, b: { q: 1, r: 0 } }],
        hexes: {
          "0,0": makeHex(0, 0),
          "1,0": makeHex(1, 0, {
            site: {
              siteType: "keep",
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            },
            enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
          }),
          "0,1": makeHex(0, 1, {
            site: {
              siteType: "keep",
              owner: "player_0",
              isConquered: true,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            },
          }),
          "-1,1": makeHex(-1, 1, {
            site: {
              siteType: "city",
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: MANA_BLUE,
              mineColor: null,
              partnerCoord: { q: -1, r: 0 },
            },
          }),
          "-1,0": makeHex(-1, 0, {
            site: {
              siteType: "city",
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: MANA_BLUE,
              mineColor: null,
              partnerCoord: { q: -1, r: 1 },
            },
            enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
          }),
        },
      },
    };

    const keepAssault = classifyMoveRisk(state, { q: 0, r: 0 }, { q: 1, r: 0 }, "player_0");
    expect(keepAssault.isTerminal).toBe(true);
    expect(keepAssault.isFortifiedAssault).toBe(true);
    expect(keepAssault.reputationLoss).toBe(1);
    expect(keepAssault.revealsAtNight).toBe(true);
    expect(keepAssault.crossesWall).toBe(true);
    expect(keepAssault.headline).toContain("Assault Keep: costs 1 Reputation and starts fortified combat");
    expect(keepAssault.detail).toContain("Unrevealed garrison reveals when you enter at Night.");
    expect(keepAssault.detail).toContain("Crossing this wall fortifies defending enemies.");

    // Own conquered keep is safe; opponent conquered keep is hostile
    expect(classifyMoveRisk(state, { q: 0, r: 0 }, { q: 0, r: 1 }, "player_0").isTerminal).toBe(false);
    expect(classifyMoveRisk(state, { q: 0, r: 0 }, { q: 0, r: 1 }, "player_1").isFortifiedAssault).toBe(true);

    // Megapolis secondary hex resolves anchor city assault + Night reveal
    const megapolisAssault = classifyMoveRisk(state, { q: 0, r: 0 }, { q: -1, r: 1 }, "player_0");
    expect(megapolisAssault.isFortifiedAssault).toBe(true);
    expect(megapolisAssault.revealsAtNight).toBe(true);
  });

  it("renders Terrain & Move Cost on empty hexes and high-contrast Risk Warning banners in HexTooltip", () => {
    const forestHex = makeHex(1, 0, { terrain: TERRAIN_FOREST });
    const dayForestHtml = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: forestHex,
        coord: forestHex.coord,
        position: { x: 200, y: 200 },
        isVisible: true,
        timeOfDay: TIME_OF_DAY_DAY,
      }),
    );
    expect(dayForestHtml).toContain('data-testid="hex-tooltip-terrain"');
    expect(dayForestHtml).toContain("Forest");
    expect(dayForestHtml).toContain("3 Move");
    expect(dayForestHtml).toContain("(5 Night)");

    const nightForestLegalHtml = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: forestHex,
        coord: forestHex.coord,
        position: { x: 200, y: 200 },
        isVisible: true,
        timeOfDay: TIME_OF_DAY_NIGHT,
        legalMoveCost: 5,
        moveRisk: {
          isTerminal: true,
          provokedEnemies: [{ hex: { q: 1, r: -1 }, enemyNames: ["Prowlers"], hasUnrevealed: false }],
          isFortifiedAssault: false,
          assaultSiteLabel: null,
          reputationLoss: 0,
          revealsAtNight: false,
          crossesWall: false,
          headline: "Provokes Prowlers into combat",
          detail: null,
        },
      }),
    );
    expect(nightForestLegalHtml).toContain('data-testid="hex-tooltip-risk-warning"');
    expect(nightForestLegalHtml).toContain("Provokes Prowlers into combat");
    expect(nightForestLegalHtml).toContain('data-testid="hex-tooltip-legal-move-cost"');
    expect(nightForestLegalHtml).toContain("Move cost: 5");
  });
});
