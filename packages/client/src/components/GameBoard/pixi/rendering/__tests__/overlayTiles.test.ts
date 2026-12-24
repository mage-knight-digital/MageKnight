import { describe, expect, it } from "bun:test";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_NECROPOLIS,
  TERRAIN_PLAINS,
} from "@mage-knight/shared";
import type { ClientHexState } from "../../../../../rust";
import { getOverlayTileImageUrl } from "../../../../../assets/assetPaths";
import { createWorldLayers } from "../../worldLayers";
import { OVERLAY_TILE_LABEL_PREFIX, renderOverlayTiles } from "../overlayTiles";

function makeHex(
  q: number,
  r: number,
  overlayTile?: ClientHexState["overlayTile"]
): ClientHexState {
  return {
    coord: { q, r },
    terrain: TERRAIN_PLAINS,
    tileId: "starting_a",
    site: null,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
    ...(overlayTile ? { overlayTile } : {}),
  };
}

describe("overlayTiles", () => {
  it("places overlayTiles layer above tiles and cityMarkers and directly below walls/particles, non-interactive", () => {
    const { world, layers } = createWorldLayers();
    const tilesIdx = world.getChildIndex(layers.tiles);
    const cityMarkersIdx = world.getChildIndex(layers.cityMarkers);
    const overlayIdx = world.getChildIndex(layers.overlayTiles);
    const wallsIdx = world.getChildIndex(layers.walls);
    const particlesIdx = world.getChildIndex(layers.particles);

    expect(cityMarkersIdx).toBe(tilesIdx + 1);
    expect(overlayIdx).toBe(cityMarkersIdx + 1);
    expect(wallsIdx).toBe(overlayIdx + 1);
    expect(particlesIdx).toBe(wallsIdx + 1);
    expect(layers.overlayTiles.eventMode).toBe("none");
    expect(layers.overlayTiles.interactiveChildren).toBe(false);
    expect(layers.walls.eventMode).toBe("none");
    expect(layers.walls.interactiveChildren).toBe(false);
  });

  it("maps overlay sprite URLs and returns null for hidden_valley fallback", () => {
    expect(getOverlayTileImageUrl(SITE_NECROPOLIS)).toBe("/assets/sites/necropolis.png");
    expect(getOverlayTileImageUrl(SITE_GRAVEYARD)).toBe("/assets/sites/graveyard.png");
    expect(getOverlayTileImageUrl(SITE_HIDDEN_VALLEY)).toBeNull();
  });

  it("renders programmatic fallback for hidden_valley and clears removed overlays", async () => {
    const { layers } = createWorldLayers();
    const result = await renderOverlayTiles(layers, {
      "0,0": makeHex(0, 0),
      "1,0": makeHex(1, 0, SITE_HIDDEN_VALLEY),
    });

    expect(result.complete).toBe(true);
    expect(layers.overlayTiles.children).toHaveLength(1);
    expect(layers.overlayTiles.children[0]?.label).toBe(`${OVERLAY_TILE_LABEL_PREFIX}1,0`);

    const cleared = await renderOverlayTiles(layers, {
      "0,0": makeHex(0, 0),
    });
    expect(cleared.complete).toBe(true);
    expect(layers.overlayTiles.children).toHaveLength(0);
  });

  it("skips layer mutation when cancelled", async () => {
    const { layers } = createWorldLayers();
    const result = await renderOverlayTiles(
      layers,
      { "1,0": makeHex(1, 0, SITE_HIDDEN_VALLEY) },
      () => true
    );
    expect(result.complete).toBe(false);
    expect(layers.overlayTiles.children).toHaveLength(0);
  });
});
