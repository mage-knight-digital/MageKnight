import { afterEach, describe, expect, it, spyOn } from "bun:test";
import { Assets, Graphics, Sprite, Texture, type Ticker } from "pixi.js";
import { TERRAIN_PLAINS, type HexCoord } from "@mage-knight/shared";
import { BackgroundAtmosphere } from "../src/components/GameBoard/pixi/background";
import {
  renderBoardShape,
  renderGhostHexes,
  renderHexOverlays,
  renderPathPreview,
  renderReachabilityBoundary,
  updateHexOverlayHover,
  type MoveHighlight,
} from "../src/components/GameBoard/pixi/rendering";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import type { WorldLayers } from "../src/components/GameBoard/pixi/types";
import type { ClientHexState, ClientTileSlot } from "../src/rust";
import { isAtlasLoaded, loadAtlas, resetAtlasCache, subscribeAtlasLoaded } from "../src/utils/cardAtlas";
import { disposeAllTextures, loadWarmedSheetSource } from "../src/utils/pixiTextureLoader";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

function createTestLayers(): WorldLayers {
  return createWorldLayers().layers;
}

function makeHex(coord: HexCoord): ClientHexState {
  return {
    coord,
    terrain: TERRAIN_PLAINS,
    tileId: "starting_a",
    enemies: [],
    rampagingEnemies: [],
    shieldTokens: [],
    site: null,
    ruinsToken: null,
    isCityOpen: false,
  } as unknown as ClientHexState;
}

describe("Wave 5 performance & leak regression tests", () => {
  afterEach(() => {
    setSoftwareWebGLRendererForTests(null);
    disposeAllTextures();
    resetAtlasCache();
  });

  it("updates hex hover in place without re-attaching listeners and destroys replaced hover badges", () => {
    const layers = createTestLayers();
    const h0: HexCoord = { q: 0, r: 0 };
    const h1: HexCoord = { q: 1, r: 0 };
    const hexes: Record<string, ClientHexState> = { "0,0": makeHex(h0), "1,0": makeHex(h1) };
    const getHighlight = (coord: HexCoord): MoveHighlight =>
      coord.q === 1 ? { type: "adjacent", cost: 2 } : { type: "adjacent", cost: 3 };

    renderHexOverlays(layers, hexes, getHighlight, h0, () => {}, () => {});

    const g0 = layers.hexOverlays.getChildByLabel("hex-0,0") as Graphics;
    const g1 = layers.hexOverlays.getChildByLabel("hex-1,0") as Graphics;
    const clear0 = spyOn(g0, "clear");
    const clear1 = spyOn(g1, "clear");
    const removeListeners0 = spyOn(g0, "removeAllListeners");
    const initialBadges = layers.hexOverlays.children.filter((c) => c.label === "hex-hover-badge");
    expect(initialBadges.length).toBeGreaterThan(0);

    updateHexOverlayHover(layers, h0, h1);

    expect(clear0).toHaveBeenCalledTimes(1);
    expect(clear1).toHaveBeenCalledTimes(1);
    expect(removeListeners0).toHaveBeenCalledTimes(0);
    expect(initialBadges.every((node) => node.destroyed)).toBe(true);
    const nextBadges = layers.hexOverlays.children.filter((c) => c.label === "hex-hover-badge");
    expect(nextBadges.length).toBeGreaterThan(0);
    expect(nextBadges.every((node) => !node.destroyed)).toBe(true);

    // No-op when hovered hex is unchanged
    updateHexOverlayHover(layers, h1, h1);
    expect(clear1).toHaveBeenCalledTimes(1);
  });

  it("destroys removed nodes in ghostHexes, boardShape, boundaryOutline, and pathPreview", () => {
    const layers = createTestLayers();

    renderGhostHexes(layers, [{ coord: { q: 2, r: 0 } }], () => {});
    const oldGhost = layers.ghostHexes.children.find((c) => c.label === "ghost-2,0")!;
    const hoverEffect = layers.ghostHexes.children.find((c) => c.label === "explore-hover-effect")!;
    expect(oldGhost).toBeDefined();
    expect(hoverEffect).toBeDefined();

    renderGhostHexes(layers, [{ coord: { q: 2, r: 0 } }], () => {});
    expect(oldGhost.destroyed).toBe(true);
    expect(hoverEffect.destroyed).toBe(false);

    const slots: Record<string, ClientTileSlot> = {
      "2,0": { coord: { q: 2, r: 0 }, filled: false } as ClientTileSlot,
    };
    renderBoardShape(layers, slots);
    const oldShape = layers.boardShape.children[0]!;
    renderBoardShape(layers, {});
    expect(oldShape.destroyed).toBe(true);

    renderReachabilityBoundary(layers, [], [{ hex: { q: 1, r: 0 }, cost: 2 }], { q: 0, r: 0 });
    const oldBoundary = layers.hexOverlays.children.filter((c) => c.label === "reachability-boundary");
    expect(oldBoundary.length).toBeGreaterThan(0);
    renderReachabilityBoundary(layers, [], [], null);
    expect(oldBoundary.every((n) => n.destroyed)).toBe(true);

    renderPathPreview(layers, [{ q: 0, r: 0 }, { q: 1, r: 0 }], false);
    const oldPath = layers.pathPreview.children[0]!;
    renderPathPreview(layers, [], false);
    expect(oldPath.destroyed).toBe(true);
  });

  it("pre-composites Day/Night backdrops into single sprites, skips same-size resize rebuilds, and pauses dust churn on software WebGL", async () => {
    const harness = createPixiDomHarness();
    let tickerFn: ((t: Ticker) => void) | null = null;
    const invokeTick = (t: Ticker) => {
      tickerFn?.(t);
    };
    const fakeTicker = {
      add: (fn: (t: Ticker) => void) => {
        tickerFn = fn;
      },
      remove: () => {
        tickerFn = null;
      },
    } as unknown as Ticker;

    try {
      setSoftwareWebGLRendererForTests(true);
      const atmosphere = new BackgroundAtmosphere({ dustCount: 8 });
      atmosphere.initialize(800, 600);
      atmosphere.attach(fakeTicker);

      const surfaceLayer = atmosphere.getContainer().getChildByLabel("table-surface-layers")!;
      expect(surfaceLayer.children).toHaveLength(2);
      const daySprite = surfaceLayer.getChildByLabel("gradient") as Sprite;
      const nightSprite = surfaceLayer.getChildByLabel("gradient-night") as Sprite;
      expect(daySprite).toBeInstanceOf(Sprite);
      expect(nightSprite).toBeInstanceOf(Sprite);
      expect(daySprite.visible).toBe(true);
      expect(nightSprite.visible).toBe(false);

      // Same-size resize is a no-op and preserves backdrop textures.
      const dayTexBefore = daySprite.texture;
      atmosphere.resize(800, 600);
      expect(surfaceLayer.getChildByLabel("gradient")).toBe(daySprite);
      expect((surfaceLayer.getChildByLabel("gradient") as Sprite).texture).toBe(dayTexBefore);

      // Dust motes stay stationary on software WebGL during steady ticks.
      const dustLayer = atmosphere.getContainer().getChildByLabel("dust-motes")!;
      const sprites = dustLayer.children as Sprite[];
      const beforePos = sprites.map((s) => ({ x: s.x, y: s.y }));
      invokeTick({ deltaMS: 120, elapsedMS: 120 } as Ticker);
      expect(sprites.map((s) => ({ x: s.x, y: s.y }))).toEqual(beforePos);

      // Day -> Night cross-fade still updates tints & swaps visibility.
      const initialTint = sprites[0]!.tint;
      atmosphere.setNight(true);
      invokeTick({ deltaMS: 1000, elapsedMS: 1000 } as Ticker);
      expect(sprites[0]!.tint).not.toBe(initialTint);
      expect(nightSprite.visible).toBe(true);

      atmosphere.detach(fakeTicker);
      atmosphere.destroy();
      expect(dayTexBefore.destroyed).toBe(true);
    } finally {
      await harness.cleanup();
    }
  });

  it("deduplicates concurrent loadAtlas and loadWarmedSheetSource calls", async () => {
    resetAtlasCache();
    let fetchCalls = 0;
    const fetchSpy = spyOn(globalThis, "fetch").mockImplementation(
      Object.assign(
        async () => {
          fetchCalls += 1;
          await new Promise((r) => setTimeout(r, 10));
          return new Response(
            JSON.stringify({
              sheets: {},
              cards: { basic_actions: {}, advanced_actions: {}, spells: {}, artifacts: {}, wound: {}, tactics: {} },
              units: { elite: {}, regular: {} },
              icons: { crystals: {} },
            }),
            { status: 200 },
          );
        },
        { preconnect: () => {} },
      ) as unknown as typeof fetch,
    );

    let notified = 0;
    const unsub = subscribeAtlasLoaded(() => {
      notified += 1;
    });
    const loadSpy = spyOn(Assets, "load").mockImplementation((async () => {
      await new Promise((r) => setTimeout(r, 10));
      return Texture.WHITE;
    }) as typeof Assets.load);

    try {
      expect(isAtlasLoaded()).toBe(false);
      await Promise.all([loadAtlas(), loadAtlas()]);
      expect(fetchCalls).toBe(1);
      expect(isAtlasLoaded()).toBe(true);
      expect(notified).toBe(1);

      await Promise.all([
        loadWarmedSheetSource("/assets/atlas/units/units_regular.jpg"),
        loadWarmedSheetSource("/assets/atlas/units/units_regular.jpg"),
      ]);
      expect(loadSpy).toHaveBeenCalledTimes(1);
    } finally {
      unsub();
      fetchSpy.mockRestore();
      loadSpy.mockRestore();
    }
  });
});
