import { describe, expect, it } from "bun:test";
import { Container } from "pixi.js";
import {
  MANA_BLUE,
  MANA_GREEN,
  TERRAIN_PLAINS,
} from "@mage-knight/shared";
import { createMinimalState } from "../../../../../../__tests__/helpers/clientStateFixtures";
import type { ClientHexState } from "../../../../../rust/types";
import type { WorldLayers } from "../../types";
import { renderShieldTokens } from "../shieldTokens";
import {
  clearSiteMarkers,
  collectSiteMarkerDescriptors,
  computeSiteMarkersSignature,
  renderSiteMarkers,
  SITE_MARKER_LABEL_PREFIX,
} from "../siteMarkers";

function createMockLayers(): WorldLayers {
  return {
    boardShape: new Container(),
    shadows: new Container(),
    tiles: new Container(),
    cityMarkers: new Container(),
    overlayTiles: new Container(),
    walls: new Container(),
    particles: new Container(),
    hexOverlays: new Container(),
    pathPreview: new Container(),
    enemies: new Container(),
    shields: new Container(),
    hero: new Container(),
    ghostHexes: new Container(),
    ui: new Container(),
  };
}

function makeHex(q: number, r: number, site: ClientHexState["site"], shieldTokens: string[] = []): ClientHexState {
  return {
    coord: { q, r },
    tileId: "countryside_1",
    terrain: TERRAIN_PLAINS,
    site,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens,
  };
}

describe("Wave 3 Rank #5: siteMarkers cartographic legibility", () => {
  it("collects mine pips, deep mines, deduplicated Megapolis Lv badges, burned monasteries, and conquered sites", () => {
    const hexes: Record<string, ClientHexState> = {
      "1,0": makeHex(1, 0, {
        siteType: "mine",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: MANA_GREEN,
      }),
      "2,0": makeHex(2, 0, {
        siteType: "deep_mine",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      }),
      "3,0": makeHex(3, 0, {
        siteType: "city",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: MANA_BLUE,
        mineColor: null,
        cityLevel: 5,
        partnerCoord: { q: 4, r: 0 },
      }),
      "4,0": makeHex(4, 0, {
        siteType: "city",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: MANA_BLUE,
        mineColor: null,
        cityLevel: 5,
        partnerCoord: { q: 3, r: 0 },
      }),
      "0,1": makeHex(0, 1, {
        siteType: "monastery",
        owner: null,
        isConquered: false,
        isBurned: true,
        cityColor: null,
        mineColor: null,
      }),
      "-1,1": makeHex(-1, 1, {
        siteType: "keep",
        owner: "player_0",
        isConquered: true,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      }),
    };

    const descriptors = collectSiteMarkerDescriptors(hexes);
    expect(descriptors.map((d) => d.kind)).toEqual([
      "conquered_site",
      "burned_monastery",
      "mine",
      "deep_mine",
      "city_level",
    ]);
    // Megapolis pair (3,0)+(4,0) produces exactly 1 city_level badge
    expect(descriptors.filter((d) => d.kind === "city_level")).toHaveLength(1);
    expect(descriptors.find((d) => d.kind === "city_level")?.cityLevel).toBe(5);
    expect(descriptors.find((d) => d.kind === "mine")?.mineColor).toBe(MANA_GREEN);

    // Excluded hexes are omitted cleanly
    const filtered = collectSiteMarkerDescriptors(hexes, new Set(["1,0", "0,1"]));
    expect(filtered.some((d) => d.kind === "mine")).toBe(false);
    expect(filtered.some((d) => d.kind === "burned_monastery")).toBe(false);
  });

  it("coexists cleanly with shieldTokens on layers.shields and updates signature on Night or Monastery burn", () => {
    const layers = createMockLayers();
    const hexes: Record<string, ClientHexState> = {
      "1,0": makeHex(
        1,
        0,
        {
          siteType: "keep",
          owner: "player_0",
          isConquered: true,
          isBurned: false,
          cityColor: null,
          mineColor: null,
        },
        ["player_0"],
      ),
      "2,0": makeHex(2, 0, {
        siteType: "mine",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: MANA_BLUE,
      }),
    };

    renderShieldTokens(layers, hexes);
    const initialShieldCount = layers.shields.children.length;
    expect(initialShieldCount).toBeGreaterThan(0);

    renderSiteMarkers(layers, hexes, false);
    const siteMarkerNodes = layers.shields.children.filter((c) =>
      c.label.startsWith(SITE_MARKER_LABEL_PREFIX),
    );
    expect(siteMarkerNodes).toHaveLength(2);
    expect(layers.shields.children.length).toBe(initialShieldCount + 2);

    // Re-rendering shield tokens preserves site markers!
    renderShieldTokens(layers, hexes);
    expect(
      layers.shields.children.filter((c) => c.label.startsWith(SITE_MARKER_LABEL_PREFIX)),
    ).toHaveLength(2);

    // Clearing site markers preserves shield tokens!
    clearSiteMarkers(layers);
    expect(layers.shields.children.length).toBe(initialShieldCount);

    const mapDay = createMinimalState().map;
    const mapWithHexes = { ...mapDay, hexes };
    expect(computeSiteMarkersSignature(mapWithHexes, false)).not.toBe(
      computeSiteMarkersSignature(mapWithHexes, true),
    );
  });
});
