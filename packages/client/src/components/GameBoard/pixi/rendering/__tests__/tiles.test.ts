import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Sprite, Texture } from "pixi.js";
import type { ClientTilePlacement } from "../../../../../rust";
import { MAP_ROTATION } from "../../hexMath";
import { TILE_HEIGHT, TILE_WIDTH } from "../../types";
import { createWorldLayers } from "../../worldLayers";
import { renderTiles } from "../tiles";

describe("renderTiles rotation", () => {
  it("applies clockwise 60-degree sprite rotation without distorting unrotated scale", async () => {
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load
    );
    const getSpy = spyOn(Assets, "get").mockImplementation(
      (() => Texture.WHITE) as typeof Assets.get
    );

    try {
      const { layers } = createWorldLayers();
      const tiles: ClientTilePlacement[] = [
        { centerCoord: { q: 0, r: 0 }, revealed: true, tileId: "starting_a", rotation: 0 },
        { centerCoord: { q: 1, r: -3 }, revealed: true, tileId: "countryside_1", rotation: 1 },
        { centerCoord: { q: 3, r: -2 }, revealed: true, tileId: "countryside_2", rotation: 2 },
        { centerCoord: { q: 4, r: -5 }, revealed: true, tileId: "countryside_3", rotation: 3 },
        { centerCoord: { q: 2, r: -6 }, revealed: true, tileId: "countryside_4", rotation: 4 },
        { centerCoord: { q: 6, r: -4 }, revealed: true, tileId: "countryside_5", rotation: 5 },
      ];

      await renderTiles(layers, tiles, null, null, null, false, new Set());

      expect(layers.tiles.children).toHaveLength(6);
      const expectedScaleX = TILE_WIDTH / Texture.WHITE.width;
      const expectedScaleY = TILE_HEIGHT / Texture.WHITE.height;

      for (let r = 0; r < 6; r++) {
        const sprite = layers.tiles.children[r] as Sprite;
        expect(sprite.rotation).toBeCloseTo(MAP_ROTATION + r * (Math.PI / 3), 6);
        expect(sprite.scale.x).toBeCloseTo(expectedScaleX, 6);
        expect(sprite.scale.y).toBeCloseTo(expectedScaleY, 6);
      }

      // Legacy pre-#88 payload omitting rotation defaults to 0 and unrevealed tiles are skipped.
      const legacyTile = JSON.parse(
        JSON.stringify({
          centerCoord: { q: 0, r: 0 },
          revealed: true,
          tileId: "starting_a",
        })
      ) as ClientTilePlacement;
      const hiddenTile: ClientTilePlacement = {
        centerCoord: { q: 1, r: -3 },
        revealed: false,
        tileId: null,
        rotation: 4,
      };
      await renderTiles(
        layers,
        [legacyTile, hiddenTile],
        null,
        null,
        null,
        false,
        new Set()
      );
      expect(layers.tiles.children).toHaveLength(1);
      const legacySprite = layers.tiles.children[0] as Sprite;
      expect(legacySprite.rotation).toBeCloseTo(MAP_ROTATION, 6);
    } finally {
      getSpy.mockRestore();
      loadSpy.mockRestore();
    }
  });
});
