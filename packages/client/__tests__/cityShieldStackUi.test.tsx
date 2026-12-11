import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { Container } from "pixi.js";
import {
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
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

const PLAYERS = [
  createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA }),
  createMinimalPlayer({ id: "player_1", hero: HERO_TOVAK }),
  createMinimalPlayer({ id: "player_2", hero: HERO_GOLDYX }),
];

function createCityHex(
  overrides: {
    isConquered?: boolean;
    owner?: string | null;
    shieldTokens?: readonly string[];
  } = {}
): ClientHexState {
  const site: ClientSite = {
    siteType: "city",
    owner: overrides.owner ?? null,
    isConquered: overrides.isConquered ?? false,
    isBurned: false,
    cityColor: "blue",
  };
  return {
    coord: { q: 5, r: 5 },
    terrain: TERRAIN_PLAINS,
    tileId: "core_city_blue",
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
    expect(resolveCityLeader(["player_0"])).toBe("player_0");
    expect(resolveCityLeader(["player_0", "player_1", "player_1"])).toBe("player_1");
    // Interleaved 2-2 tie: player_0 reaches 2 before player_1 does, but player_1 placed index 0.
    expect(resolveCityLeader(["player_1", "player_0", "player_0", "player_1"])).toBe("player_1");
    // 3-way 1-1-1 tie picks earliest placement.
    expect(resolveCityLeader(["player_2", "player_0", "player_1"])).toBe("player_2");
  });

  it("summarizes shield entries leader-first with resolved hero display names", () => {
    const summary = summarizeCityShields(
      ["player_0", "player_1", "player_1"],
      PLAYERS
    );
    expect(summary).not.toBeNull();
    expect(summary!.leaderId).toBe("player_1");
    expect(summary!.total).toBe(3);
    expect(summary!.entries.map((e) => [e.playerId, e.displayName, e.count, e.isLeader])).toEqual([
      ["player_1", "Tovak", 2, true],
      ["player_0", "Arythea", 1, false],
    ]);
  });
});

describe("SiteTooltipContent & HexTooltip shield stack display", () => {
  it("renders City Leader and Participant badges on a conquered city", () => {
    const hex = createCityHex({
      isConquered: true,
      owner: "player_1",
      shieldTokens: ["player_0", "player_1", "player_1"],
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
    expect(html.indexOf('data-player-id="player_1"')).toBeLessThan(
      html.indexOf('data-player-id="player_0"')
    );
  });

  it("renders partial-assault shields on an unconquered city without a Leader badge", () => {
    const hex = createCityHex({
      isConquered: false,
      owner: null,
      shieldTokens: ["player_0"],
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
      owner: "player_1",
      shieldTokens: ["player_1", "player_0", "player_0", "player_1"],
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
    expect(html.indexOf('data-player-id="player_1"')).toBeLessThan(
      html.indexOf('data-player-id="player_0"')
    );
  });

  it("renders partial-assault shields on an unconquered city in SitePanel", () => {
    const hex = createCityHex({
      isConquered: false,
      owner: null,
      shieldTokens: ["player_0"],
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
  it("renders shields in chronological placement order and marks conquered City Leader", () => {
    const { layers } = createWorldLayers();
    const hex = createCityHex({
      isConquered: true,
      owner: "player_1",
      shieldTokens: ["player_0", "player_1", "player_1"],
    });

    renderShieldTokens(layers, { "5,5": hex }, PLAYERS);

    expect(layers.shields.children.length).toBe(1);
    const stack = layers.shields.children[0] as Container;
    expect(stack.label).toBe("shield-stack-5,5");
    expect(stack.children.map((c) => c.label)).toEqual([
      "shield-token-0-player_0",
      "shield-token-1-player_1",
      "shield-token-2-player_1",
    ]);

    // Strictly left-to-right chronological placement order.
    const xs = stack.children.map((c) => c.position.x);
    expect(xs[0]!).toBeLessThan(xs[1]!);
    expect(xs[1]!).toBeLessThan(xs[2]!);

    // Leader crown marker placed only on leader's first shield (index 1, player_1).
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
      shieldTokens: ["player_0"],
    });

    renderShieldTokens(layers, { "5,5": partialHex }, PLAYERS);

    expect(layers.shields.children.length).toBe(1);
    const stack = layers.shields.children[0] as Container;
    expect(stack.children.map((c) => c.label)).toEqual(["shield-token-0-player_0"]);
    const token0 = stack.children[0] as Container;
    expect(token0.children.some((c) => c.label === "shield-leader-marker")).toBe(false);

    // Scrubbing backward to no shields removes all previous shield containers.
    renderShieldTokens(layers, { "5,5": createCityHex({ shieldTokens: [] }) }, PLAYERS);
    expect(layers.shields.children.length).toBe(0);
  });
});
