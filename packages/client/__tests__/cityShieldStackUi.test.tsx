import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { Container } from "pixi.js";
import {
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
  MANA_BLUE,
  TERRAIN_PLAINS,
  type ClientHexState,
  type ClientSite,
} from "@mage-knight/shared";
import { GameContext } from "../src/context/GameContext";
import { HexTooltip } from "../src/components/HexTooltip/HexTooltip";
import { SiteTooltipContent } from "../src/components/HexTooltip/SiteTooltipContent";
import { SitePanel } from "../src/components/SitePanel/SitePanel";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import { renderShieldTokens } from "../src/components/GameBoard/pixi/rendering/shieldTokens";
import { resolveCityLeader, summarizeCityShields } from "../src/utils/cityShields";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";

const PLAYER_0 = "player_0";
const PLAYER_1 = "player_1";
const PLAYER_2 = "player_2";
const SITE_TYPE_CITY = "city";
const TILE_CORE_CITY_BLUE = "core_city_blue";
const CITY_HEX_KEY = "5,5";

const PLAYERS = [
  createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
  createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
  createMinimalPlayer({ id: PLAYER_2, hero: HERO_GOLDYX }),
];

function createCityHex(
  overrides: {
    isConquered?: boolean;
    owner?: string | null;
    shieldTokens?: readonly string[];
  } = {}
): ClientHexState {
  const site: ClientSite = {
    siteType: SITE_TYPE_CITY,
    owner: overrides.owner ?? null,
    isConquered: overrides.isConquered ?? false,
    isBurned: false,
    cityColor: MANA_BLUE,
  };
  return {
    coord: { q: 5, r: 5 },
    terrain: TERRAIN_PLAINS,
    tileId: TILE_CORE_CITY_BLUE,
    site,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: overrides.shieldTokens ?? [],
  };
}

describe("cityShields helpers", () => {
  it("resolves City Leader by highest count and earliest shield tie-break", () => {
    expect(resolveCityLeader(undefined)).toBeNull();
    expect(resolveCityLeader([])).toBeNull();
    expect(resolveCityLeader([PLAYER_0])).toBe(PLAYER_0);
    expect(resolveCityLeader([PLAYER_0, PLAYER_1, PLAYER_1])).toBe(PLAYER_1);
    // Interleaved 2-2 tie: PLAYER_0 reaches 2 before PLAYER_1 does, but PLAYER_1 placed index 0.
    expect(resolveCityLeader([PLAYER_1, PLAYER_0, PLAYER_0, PLAYER_1])).toBe(PLAYER_1);
    // 3-way 1-1-1 tie picks earliest placement.
    expect(resolveCityLeader([PLAYER_2, PLAYER_0, PLAYER_1])).toBe(PLAYER_2);
  });

  it("summarizes shield entries leader-first with resolved hero display names", () => {
    const summary = summarizeCityShields(
      [PLAYER_0, PLAYER_1, PLAYER_1],
      PLAYERS
    );
    expect(summary).not.toBeNull();
    expect(summary!.leaderId).toBe(PLAYER_1);
    expect(summary!.total).toBe(3);
    expect(summary!.entries.map((e) => [e.playerId, e.displayName, e.count, e.isLeader])).toEqual([
      [PLAYER_1, "Tovak", 2, true],
      [PLAYER_0, "Arythea", 1, false],
    ]);
  });
});

describe("SiteTooltipContent & HexTooltip shield stack display", () => {
  it("renders City Leader and Participant badges on a conquered city", () => {
    const hex = createCityHex({
      isConquered: true,
      owner: PLAYER_1,
      shieldTokens: [PLAYER_0, PLAYER_1, PLAYER_1],
    });
    const html = renderToStaticMarkup(
      <HexTooltip
        hex={hex}
        coord={hex.coord}
        position={{ x: 100, y: 100 }}
        isVisible
        players={PLAYERS}
      />
    );

    expect(html).toContain('data-testid="site-tooltip-shields"');
    expect(html).toContain("City Shields");
    expect(html).toContain("Tovak");
    expect(html).toContain("Leader");
    expect(html).toContain("2 shields");
    expect(html).toContain("Arythea");
    expect(html).toContain("Participant");
    expect(html).toContain("1 shield");
    expect(html).toContain("Leader +2 / Participant +1 hand limit");
    // Leader row appears before participant row.
    expect(html.indexOf(`data-player-id="${PLAYER_1}"`)).toBeLessThan(
      html.indexOf(`data-player-id="${PLAYER_0}"`)
    );
  });

  it("renders partial-assault shields on an unconquered city without a Leader badge", () => {
    const hex = createCityHex({
      isConquered: false,
      owner: null,
      shieldTokens: [PLAYER_0],
    });
    const html = renderToStaticMarkup(
      <SiteTooltipContent
        site={hex.site!}
        isAnimating={false}
        shieldTokens={hex.shieldTokens}
        players={PLAYERS}
      />
    );

    expect(html).toContain('data-testid="site-tooltip-shields"');
    expect(html).toContain("Partial Assault Shields");
    expect(html).toContain("Arythea");
    expect(html).toContain("1 shield");
    expect(html).toContain("Unconquered — shields persist across assault waves");
    expect(html).not.toContain(">Leader<");
  });

  it("omits shield stack section when shieldTokens is empty or absent (historical replay)", () => {
    const hex = createCityHex({ isConquered: false, shieldTokens: [] });
    const htmlEmpty = renderToStaticMarkup(
      <SiteTooltipContent
        site={hex.site!}
        isAnimating={false}
        shieldTokens={hex.shieldTokens}
        players={PLAYERS}
      />
    );
    const htmlMissing = renderToStaticMarkup(
      <SiteTooltipContent
        site={hex.site!}
        isAnimating={false}
        shieldTokens={undefined}
        players={PLAYERS}
      />
    );

    expect(htmlEmpty).not.toContain('data-testid="site-tooltip-shields"');
    expect(htmlMissing).not.toContain('data-testid="site-tooltip-shields"');
  });
});

describe("SitePanel city shield stack display", () => {
  it("renders tied City Leader vs Participant badges using earliest-shield tie-break", () => {
    const hex = createCityHex({
      isConquered: true,
      owner: PLAYER_1,
      shieldTokens: [PLAYER_1, PLAYER_0, PLAYER_0, PLAYER_1],
    });
    const state = createMinimalState({ players: PLAYERS });
    const ctx = createMockGameContext(state, []);

    const html = renderToStaticMarkup(
      <GameContext.Provider value={ctx}>
        <SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} />
      </GameContext.Provider>
    );

    expect(html).toContain('data-testid="site-panel-shields"');
    expect(html).toContain("City Shields");
    expect(html).toContain("Tovak");
    expect(html).toContain("Leader");
    expect(html).toContain("Arythea");
    expect(html).toContain("Participant");
    expect(html).toContain("Leader: +2 hand limit");
    expect(html.indexOf(`data-player-id="${PLAYER_1}"`)).toBeLessThan(
      html.indexOf(`data-player-id="${PLAYER_0}"`)
    );
  });

  it("renders partial-assault shields on an unconquered city in SitePanel", () => {
    const hex = createCityHex({
      isConquered: false,
      owner: null,
      shieldTokens: [PLAYER_0],
    });
    const state = createMinimalState({ players: PLAYERS });
    const ctx = createMockGameContext(state, []);

    const html = renderToStaticMarkup(
      <GameContext.Provider value={ctx}>
        <SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} />
      </GameContext.Provider>
    );

    expect(html).toContain('data-testid="site-panel-shields"');
    expect(html).toContain("Partial Assault Shields");
    expect(html).toContain("Arythea");
    expect(html).toContain("1 shield");
    expect(html).toContain("City unconquered — shields remain in placement order");
    expect(html).not.toContain("site-panel__shield-role--leader");
  });
});

describe("Pixi renderShieldTokens", () => {
  it("renders shields above heroes (non-interactive) in chronological order and marks conquered City Leader", () => {
    const { world, layers } = createWorldLayers();
    expect(world.getChildIndex(layers.shields)).toBeGreaterThan(
      world.getChildIndex(layers.hero)
    );
    expect(layers.shields.eventMode).toBe("none");
    expect(layers.shields.interactiveChildren).toBe(false);

    const hex = createCityHex({
      isConquered: true,
      owner: PLAYER_1,
      shieldTokens: [PLAYER_0, PLAYER_1, PLAYER_1],
    });

    renderShieldTokens(layers, { [CITY_HEX_KEY]: hex }, PLAYERS);

    expect(layers.shields.children.length).toBe(1);
    const stack = layers.shields.children[0] as Container;
    expect(stack.label).toBe(`shield-stack-${CITY_HEX_KEY}`);
    expect(stack.children.map((c) => c.label)).toEqual([
      `shield-token-0-${PLAYER_0}`,
      `shield-token-1-${PLAYER_1}`,
      `shield-token-2-${PLAYER_1}`,
    ]);

    // Strictly left-to-right chronological placement order.
    const xs = stack.children.map((c) => c.position.x);
    expect(xs[0]!).toBeLessThan(xs[1]!);
    expect(xs[1]!).toBeLessThan(xs[2]!);

    // Leader crown marker placed only on leader's first shield (index 1, PLAYER_1).
    const token0 = stack.children[0] as Container;
    const token1 = stack.children[1] as Container;
    const token2 = stack.children[2] as Container;
    expect(token0.children.some((c) => c.label === "shield-leader-marker")).toBe(false);
    expect(token1.children.some((c) => c.label === "shield-leader-marker")).toBe(true);
    expect(token2.children.some((c) => c.label === "shield-leader-marker")).toBe(false);
  });

  it("renders partial-assault shields without leader marker and clears cleanly on scrub", () => {
    const { layers } = createWorldLayers();
    const partialHex = createCityHex({
      isConquered: false,
      owner: null,
      shieldTokens: [PLAYER_0],
    });

    renderShieldTokens(layers, { [CITY_HEX_KEY]: partialHex }, PLAYERS);

    expect(layers.shields.children.length).toBe(1);
    const stack = layers.shields.children[0] as Container;
    expect(stack.children.map((c) => c.label)).toEqual([`shield-token-0-${PLAYER_0}`]);
    const token0 = stack.children[0] as Container;
    expect(token0.children.some((c) => c.label === "shield-leader-marker")).toBe(false);

    // Scrubbing backward to no shields removes all previous shield containers.
    renderShieldTokens(layers, { [CITY_HEX_KEY]: createCityHex({ shieldTokens: [] }) }, PLAYERS);
    expect(layers.shields.children.length).toBe(0);
  });
});
