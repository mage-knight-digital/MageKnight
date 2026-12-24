import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { Container } from "pixi.js";
import type { ClientHexState } from "../src/rust";
import {
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { HexTooltip } from "../src/components/HexTooltip/HexTooltip";
import { SiteTooltipContent } from "../src/components/HexTooltip/SiteTooltipContent";
import { SitePanel } from "../src/components/SitePanel/SitePanel";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import { renderShieldTokens } from "../src/components/GameBoard/pixi/rendering/shieldTokens";
import { getConqueredCityLeaderId, summarizeCityShields } from "../src/utils/cityShields";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0 as PLAYER_0,
  TEST_PLAYER_1 as PLAYER_1,
  TEST_PLAYER_2 as PLAYER_2,
  TEST_SITE_TYPE_CITY as SITE_TYPE_CITY,
} from "./helpers/clientStateFixtures";

const SITE_TYPE_KEEP = "keep" as const;
const CITY_HEX_KEY = "5,5";

const PLAYERS = [
  createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
  createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
  createMinimalPlayer({ id: PLAYER_2, hero: HERO_GOLDYX }),
];

/**
 * Extract the exact `<li>` row markup for `playerId` so badge assertions are
 * scoped strictly to that player's row and cannot match benefit-note prose.
 */
function extractPlayerRowHtml(html: string, playerId: string): string {
  const escapedId = playerId.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = html.match(
    new RegExp(`<li[^>]*data-player-id="${escapedId}"[^>]*>[\\s\\S]*?<\\/li>`)
  );
  expect(match).not.toBeNull();
  return match![0];
}

describe("cityShields helpers", () => {
  it("exposes an authoritative leader only for conquered cities", () => {
    expect(
      getConqueredCityLeaderId({ siteType: SITE_TYPE_CITY, isConquered: true, owner: PLAYER_1 })
    ).toBe(PLAYER_1);
    expect(
      getConqueredCityLeaderId({ siteType: SITE_TYPE_CITY, isConquered: false, owner: PLAYER_1 })
    ).toBeNull();
    expect(
      getConqueredCityLeaderId({ siteType: SITE_TYPE_KEEP, isConquered: true, owner: PLAYER_0 })
    ).toBeNull();
    expect(getConqueredCityLeaderId(null)).toBeNull();
  });

  it("returns an empty summary for non-city sites or empty shieldTokens", () => {
    const conqueredCity = { siteType: SITE_TYPE_CITY, isConquered: true, owner: PLAYER_0 };
    const conqueredKeep = { siteType: SITE_TYPE_KEEP, isConquered: true, owner: PLAYER_0 };
    expect(summarizeCityShields(conqueredCity, undefined, PLAYERS)).toEqual([]);
    expect(summarizeCityShields(conqueredCity, [], PLAYERS)).toEqual([]);
    expect(summarizeCityShields(conqueredKeep, [PLAYER_0], PLAYERS)).toEqual([]);
    expect(summarizeCityShields(null, [PLAYER_0], PLAYERS)).toEqual([]);
  });

  it("orders authoritative leader first with resolved hero display names", () => {
    const entries = summarizeCityShields(
      { siteType: SITE_TYPE_CITY, isConquered: true, owner: PLAYER_1 },
      [PLAYER_0, PLAYER_1, PLAYER_1],
      PLAYERS
    );
    expect(entries.map((e) => [e.playerId, e.displayName, e.count, e.isLeader])).toEqual([
      [PLAYER_1, "Tovak", 2, true],
      [PLAYER_0, "Arythea", 1, false],
    ]);

    // Authoritative engine owner wins ordering even on tied counts.
    const tiedEntries = summarizeCityShields(
      { siteType: SITE_TYPE_CITY, isConquered: true, owner: PLAYER_1 },
      [PLAYER_1, PLAYER_0, PLAYER_0, PLAYER_1],
      PLAYERS
    );
    expect(tiedEntries.map((e) => [e.playerId, e.count, e.isLeader])).toEqual([
      [PLAYER_1, 2, true],
      [PLAYER_0, 2, false],
    ]);

    // Unconquered cities expose no leader; ordered by count then earliest placement.
    const partialEntries = summarizeCityShields(
      { siteType: SITE_TYPE_CITY, isConquered: false, owner: null },
      [PLAYER_2, PLAYER_0, PLAYER_0],
      PLAYERS
    );
    expect(partialEntries.map((e) => [e.playerId, e.count, e.isLeader])).toEqual([
      [PLAYER_0, 2, false],
      [PLAYER_2, 1, false],
    ]);
  });
});

describe("SiteTooltipContent & HexTooltip shield stack display", () => {
  it("renders City Leader and Participant badges scoped to each player row on a conquered city", () => {
    const hex = createCityHexState({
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
    expect(html).toContain(
      "Leader: +2 hand limit • Participant: +1 hand limit • +1 Influence per own shield"
    );

    const leaderRow = extractPlayerRowHtml(html, PLAYER_1);
    expect(leaderRow).toContain("Tovak");
    expect(leaderRow).toContain('data-role="leader"');
    expect(leaderRow).toContain(">Leader<");
    expect(leaderRow).toContain("2 shields");
    expect(leaderRow).not.toContain('data-role="participant"');
    expect(leaderRow).not.toContain(">Participant<");

    const participantRow = extractPlayerRowHtml(html, PLAYER_0);
    expect(participantRow).toContain("Arythea");
    expect(participantRow).toContain('data-role="participant"');
    expect(participantRow).toContain(">Participant<");
    expect(participantRow).toContain("1 shield");
    expect(participantRow).not.toContain('data-role="leader"');
    expect(participantRow).not.toContain(">Leader<");

    // Leader row appears before participant row.
    expect(html.indexOf(`data-player-id="${PLAYER_1}"`)).toBeLessThan(
      html.indexOf(`data-player-id="${PLAYER_0}"`)
    );
  });

  it("renders partial-assault shields on an unconquered city without role badges", () => {
    const hex = createCityHexState({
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
    expect(html).toContain("City unconquered — shields persist across assault waves");

    const row = extractPlayerRowHtml(html, PLAYER_0);
    expect(row).toContain("Arythea");
    expect(row).toContain("1 shield");
    expect(row).not.toContain('data-role="leader"');
    expect(row).not.toContain('data-role="participant"');
  });

  it("omits shield stack section when shieldTokens is empty or hex is absent", () => {
    const hex = createCityHexState({ isConquered: false, shieldTokens: [] });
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
  it("renders authoritative City Leader and Participant badges inside each player row", () => {
    const hex = createCityHexState({
      isConquered: true,
      owner: PLAYER_1,
      shieldTokens: [PLAYER_1, PLAYER_0, PLAYER_0, PLAYER_1],
    });
    const state = createMinimalState({ players: PLAYERS });
    const ctx = createMockGameContext(state, []);

    const html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>
    );

    expect(html).toContain('data-testid="site-panel-shields"');
    expect(html).toContain("City Shields");
    expect(html).toContain(
      "Leader: +2 hand limit • Participant: +1 hand limit • +1 Influence per own shield"
    );

    const leaderRow = extractPlayerRowHtml(html, PLAYER_1);
    expect(leaderRow).toContain("Tovak");
    expect(leaderRow).toContain('data-role="leader"');
    expect(leaderRow).toContain(">Leader<");
    expect(leaderRow).toContain("2 shields");
    expect(leaderRow).not.toContain('data-role="participant"');

    const participantRow = extractPlayerRowHtml(html, PLAYER_0);
    expect(participantRow).toContain("Arythea");
    expect(participantRow).toContain('data-role="participant"');
    expect(participantRow).toContain(">Participant<");
    expect(participantRow).toContain("2 shields");
    expect(participantRow).not.toContain('data-role="leader"');

    expect(html.indexOf(`data-player-id="${PLAYER_1}"`)).toBeLessThan(
      html.indexOf(`data-player-id="${PLAYER_0}"`)
    );
  });

  it("renders partial-assault shields on an unconquered city in SitePanel without role badges", () => {
    const hex = createCityHexState({
      isConquered: false,
      owner: null,
      shieldTokens: [PLAYER_0],
    });
    const state = createMinimalState({ players: PLAYERS });
    const ctx = createMockGameContext(state, []);

    const html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>
    );

    expect(html).toContain('data-testid="site-panel-shields"');
    expect(html).toContain("Partial Assault Shields");
    expect(html).toContain("City unconquered — shields persist across assault waves");

    const row = extractPlayerRowHtml(html, PLAYER_0);
    expect(row).toContain("Arythea");
    expect(row).toContain("1 shield");
    expect(row).not.toContain('data-role="leader"');
    expect(row).not.toContain('data-role="participant"');
  });
});

describe("Pixi renderShieldTokens", () => {
  it("marks the relic collector's shield without awarding a city leader crown", () => {
    const { layers } = createWorldLayers();
    const hex = createCityHexState({ isConquered: true, owner: PLAYER_0, shieldTokens: [PLAYER_0] });
    hex.site = { ...hex.site!, isDestroyed: true, cityColor: null };
    renderShieldTokens(layers, { [CITY_HEX_KEY]: hex }, PLAYERS);
    const shield = layers.shields.children[0]!.children[0]!;
    expect(shield.label).toBe(`shield-token-0-${PLAYER_0}`);
    expect(shield.children.some((c) => c.label === "shield-leader-marker")).toBe(false);
  });

  it("renders shields above heroes (non-interactive) in chronological order and marks authoritative site.owner", () => {
    const { world, layers } = createWorldLayers();
    expect(world.getChildIndex(layers.shields)).toBeGreaterThan(
      world.getChildIndex(layers.hero)
    );
    expect(layers.shields.eventMode).toBe("none");
    expect(layers.shields.interactiveChildren).toBe(false);

    const hex = createCityHexState({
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

    // Leader crown marker placed only on authoritative site.owner's first shield (index 1, PLAYER_1).
    const token0 = stack.children[0] as Container;
    const token1 = stack.children[1] as Container;
    const token2 = stack.children[2] as Container;
    expect(token0.children.some((c) => c.label === "shield-leader-marker")).toBe(false);
    expect(token1.children.some((c) => c.label === "shield-leader-marker")).toBe(true);
    expect(token2.children.some((c) => c.label === "shield-leader-marker")).toBe(false);
  });

  it("renders partial-assault shields without leader marker and clears cleanly on scrub", () => {
    const { layers } = createWorldLayers();
    const partialHex = createCityHexState({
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
    renderShieldTokens(layers, { [CITY_HEX_KEY]: createCityHexState({ shieldTokens: [] }) }, PLAYERS);
    expect(layers.shields.children.length).toBe(0);
  });
});

describe("Mine Liberation occupied and liberated site display", () => {
  it("shows liberation prompt on occupied unconquered mines and production after liberation", () => {
    const occupiedMineHex: ClientHexState = {
      ...createCityHexState({ isConquered: false, shieldTokens: [] }),
      site: {
        siteType: "mine",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: "red",
      },
      enemies: [
        { color: "red", isRevealed: true, tokenId: "fire_dragon_1" },
        { color: "brown", isRevealed: false, tokenId: null },
      ],
    };
    const liberatedMineHex: ClientHexState = {
      ...occupiedMineHex,
      site: {
        ...occupiedMineHex.site!,
        owner: PLAYER_0,
        isConquered: true,
      },
      enemies: [],
      shieldTokens: [PLAYER_0],
    };

    const occupiedTooltip = renderToStaticMarkup(
      <SiteTooltipContent
        site={occupiedMineHex.site!}
        isAnimating={false}
        enemies={occupiedMineHex.enemies}
      />
    );
    expect(occupiedTooltip).toContain("Red Mine");
    expect(occupiedTooltip).toContain("Enter to liberate (Night rules, Units allowed)");

    const state = createMinimalState({ players: PLAYERS });
    const ctx = createMockGameContext(state, []);
    const occupiedPanel = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <SitePanel isOpen siteOptions={null} hex={occupiedMineHex} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>
    );
    expect(occupiedPanel).toContain("Enter to liberate (Night rules, Units allowed)");
    expect(occupiedPanel).toContain("Occupied Mine");

    const liberatedPanel = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <SitePanel isOpen siteOptions={null} hex={liberatedMineHex} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>
    );
    expect(liberatedPanel).toContain("Liberated Mine");
    expect(liberatedPanel).toContain("End turn here to gain a red crystal");
  });
});
