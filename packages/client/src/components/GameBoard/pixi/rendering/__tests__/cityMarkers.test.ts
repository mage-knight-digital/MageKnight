import { describe, expect, it } from "bun:test";
import {
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  TERRAIN_PLAINS,
  type BasicManaColor,
} from "@mage-knight/shared";
import type { ClientHexState, TileId } from "../../../../../rust";
import { createWorldLayers } from "../../worldLayers";
import {
  CITY_MARKER_LABEL_PREFIX,
  renderCityMarkers,
  shouldRenderCityMarker,
} from "../cityMarkers";

function makeCityHex(
  q: number,
  r: number,
  tileId: TileId,
  cityColor: BasicManaColor | null
): ClientHexState {
  return {
    coord: { q, r },
    terrain: TERRAIN_PLAINS,
    tileId,
    site: {
      siteType: "city",
      owner: null,
      isConquered: false,
      isBurned: false,
      cityColor,
      mineColor: null,
    },
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
  };
}

function makePlainHex(q: number, r: number, tileId: TileId = "starting_a"): ClientHexState {
  return {
    coord: { q, r },
    terrain: TERRAIN_PLAINS,
    tileId,
    site: null,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
  };
}

describe("cityMarkers", () => {
  it("places cityMarkers layer directly above tiles and below overlayTiles, non-interactive", () => {
    const { world, layers } = createWorldLayers();
    const tilesIdx = world.getChildIndex(layers.tiles);
    const cityMarkersIdx = world.getChildIndex(layers.cityMarkers);
    const overlayIdx = world.getChildIndex(layers.overlayTiles);

    expect(cityMarkersIdx).toBe(tilesIdx + 1);
    expect(overlayIdx).toBe(cityMarkersIdx + 1);
    expect(layers.cityMarkers.eventMode).toBe("none");
    expect(layers.cityMarkers.interactiveChildren).toBe(false);
  });

  it("matches only cities whose active cityColor differs from the tile printed color", () => {
    // Matching standard city tiles never need an override badge.
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_5_green_city", MANA_GREEN))).toBe(false);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_6_blue_city", MANA_BLUE))).toBe(false);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_7_white_city", MANA_WHITE))).toBe(false);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_8_red_city", MANA_RED))).toBe(false);

    // Mismatched cities (Random Cities variant) require an override badge.
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_5_green_city", MANA_RED))).toBe(true);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_6_blue_city", MANA_WHITE))).toBe(true);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_7_white_city", MANA_GREEN))).toBe(true);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_8_red_city", MANA_BLUE))).toBe(true);

    // Non-city or null color hexes never render a badge.
    expect(shouldRenderCityMarker(makePlainHex(0, 0))).toBe(false);
    expect(shouldRenderCityMarker(makeCityHex(0, 0, "core_5_green_city", null))).toBe(false);

    // Megapolis extension hex (non-center) always renders a marker even if its color matches tile art.
    const extHex: ClientHexState = {
      ...makeCityHex(1, 0, "core_5_green_city", MANA_GREEN),
      site: {
        siteType: "city",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: MANA_GREEN,
        partnerCityColor: MANA_RED,
        partnerCoord: { q: 0, r: 0 },
        mineColor: null,
      },
    };
    expect(shouldRenderCityMarker(extHex, new Set(["0,0"]))).toBe(true);
    // Anchor hex matching tile art still leaves baked tile art untouched.
    const anchorHex: ClientHexState = {
      ...makeCityHex(0, 0, "core_5_green_city", MANA_GREEN),
      site: {
        siteType: "city",
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: MANA_GREEN,
        partnerCityColor: MANA_RED,
        partnerCoord: { q: 1, r: 0 },
        mineColor: null,
      },
    };
    expect(shouldRenderCityMarker(anchorHex, new Set(["0,0"]))).toBe(false);
  });

  it("leaves cityMarkers empty for standard cities and excludes revealing hex keys", async () => {
    const { layers } = createWorldLayers();

    // Standard matching city draws nothing.
    const standardResult = await renderCityMarkers(layers, {
      "0,0": makeCityHex(0, 0, "core_5_green_city", MANA_GREEN),
    });
    expect(standardResult.complete).toBe(true);
    expect(layers.cityMarkers.children).toHaveLength(0);

    // Mismatched city excluded during exploration reveal draws nothing until reveal finishes.
    const excludedResult = await renderCityMarkers(
      layers,
      {
        "2,0": makeCityHex(2, 0, "core_5_green_city", MANA_RED),
      },
      new Set(["2,0"])
    );
    expect(excludedResult.complete).toBe(true);
    expect(layers.cityMarkers.children).toHaveLength(0);

    // Once unexcluded, marker renders (even without texture in headless bun test, fallback backing disc renders).
    const unexcludedResult = await renderCityMarkers(layers, {
      "2,0": makeCityHex(2, 0, "core_5_green_city", MANA_RED),
    });
    expect(unexcludedResult.complete).toBe(false);
    expect(layers.cityMarkers.children).toHaveLength(1);
    expect(layers.cityMarkers.children[0]?.label).toBe(`${CITY_MARKER_LABEL_PREFIX}2,0`);

    // Returning to matching/cleared map cleans up the marker layer.
    const cleared = await renderCityMarkers(layers, {
      "0,0": makePlainHex(0, 0),
    });
    expect(cleared.complete).toBe(true);
    expect(layers.cityMarkers.children).toHaveLength(0);
  });

  it("skips layer mutation when cancelled", async () => {
    const { layers } = createWorldLayers();
    const result = await renderCityMarkers(
      layers,
      { "2,0": makeCityHex(2, 0, "core_5_green_city", MANA_RED) },
      undefined,
      () => true
    );
    expect(result.complete).toBe(false);
    expect(layers.cityMarkers.children).toHaveLength(0);
  });
});
