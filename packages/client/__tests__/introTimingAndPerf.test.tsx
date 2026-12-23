import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { Assets, Container, Sprite, Texture, TextureSource, type Ticker } from "pixi.js";
import { act, useEffect } from "react";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  ROUND_PHASE_TACTICS_SELECTION,
  TERRAIN_PLAINS,
} from "@mage-knight/shared";
import type { ClientMapState, LegalAction } from "../src/rust";
import { AnimationDispatcherProvider, useAnimationDispatcher } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider, useGameIntro, type IntroPhase } from "../src/contexts/GameIntroContext";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import { BackgroundAtmosphere } from "../src/components/GameBoard/pixi/background";
import {
  PORTAL_HERO_EMERGE_DURATION_MS,
  PORTAL_HOLD_DURATION_MS,
  PORTAL_OPEN_DURATION_MS,
  ParticleManager,
  PortalEffect,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
} from "../src/components/GameBoard/pixi/particles";
import { preloadIntroAssets } from "../src/components/GameBoard/pixi/preloadIntroAssets";
import { applyTileEffects, computeWarmTintColor } from "../src/components/GameBoard/pixi/rendering/tileEffects";
import { renderTiles } from "../src/components/GameBoard/pixi/rendering/tiles";
import type { WorldLayers } from "../src/components/GameBoard/pixi/types";
import { TacticRow } from "../src/components/Hand/TacticRow";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import * as pixiTextureLoader from "../src/utils/pixiTextureLoader";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

const TACTICS_SHEET = "atlas/tactics/tactics_spritesheet.png";

const TACTICS_ATLAS_FIXTURE = {
  sheets: {
    tactics: {
      file: TACTICS_SHEET,
      width: 6000,
      height: 2800,
      cols: 6,
      rows: 2,
      cardWidth: 1000,
      cardHeight: 1400,
    },
  },
  cards: {
    basic_actions: {},
    advanced_actions: {},
    spells: {},
    artifacts: {},
    wound: {},
    tactics: {
      early_bird: { col: 0, row: 0, color: "day" },
      rethink: { col: 1, row: 0, color: "day" },
    },
  },
  units: { elite: {}, regular: {} },
  icons: { crystals: {} },
};

describe("GameIntroContext monotonic phase progression", () => {
  it("never regresses phase backwards when animation events arrive out of order", async () => {
    const harness = createPixiDomHarness();
    const observedPhases: IntroPhase[] = [];
    let emitEvent: ReturnType<typeof useAnimationDispatcher>["emit"] | null = null;
    let triggerStartIntro: ((tiles: number, enemies: number) => void) | null = null;
    let latestShouldRevealUI = false;

    function Probe() {
      const { emit } = useAnimationDispatcher();
      const { phase, shouldRevealUI, startIntro } = useGameIntro();
      useEffect(() => {
        emitEvent = emit;
        triggerStartIntro = startIntro;
      }, [emit, startIntro]);
      useEffect(() => {
        observedPhases.push(phase);
        latestShouldRevealUI = shouldRevealUI;
      }, [phase, shouldRevealUI]);
      return null;
    }

    try {
      await act(async () => {
        harness.root.render(
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <Probe />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      });

      // Normal start -> tiles
      await act(async () => triggerStartIntro?.(3, 2));
      expect(observedPhases.at(-1)).toBe("tiles");

      // Out-of-order: enemies-complete fires before tiles-complete
      await act(async () => emitEvent?.("enemies-complete"));
      expect(observedPhases.at(-1)).toBe("hero");

      // Late tiles-complete must NOT regress hero -> enemies
      await act(async () => emitEvent?.("tiles-complete"));
      expect(observedPhases.at(-1)).toBe("hero");

      // Advance to tactics
      await act(async () => emitEvent?.("hero-complete"));
      await act(async () => emitEvent?.("mana-source-complete"));
      expect(observedPhases.at(-1)).toBe("tactics");
      expect(latestShouldRevealUI).toBe(true);

      // Late tiles-complete or enemies-complete must NOT hide tactics UI
      await act(async () => emitEvent?.("tiles-complete"));
      await act(async () => emitEvent?.("enemies-complete"));
      expect(observedPhases.at(-1)).toBe("tactics");
      expect(latestShouldRevealUI).toBe(true);
    } finally {
      await harness.cleanup();
    }
  });

  it("keeps a single warming suspension active across all non-complete intro phases", async () => {
    const harness = createPixiDomHarness();
    let emitEvent: ReturnType<typeof useAnimationDispatcher>["emit"] | null = null;
    let triggerStartIntro: ((tiles: number, enemies: number) => void) | null = null;
    let suspendCalls = 0;
    let releaseCalls = 0;
    const suspendSpy = spyOn(pixiTextureLoader, "suspendBackgroundSpriteWarming").mockImplementation(
      () => {
        suspendCalls += 1;
        return () => {
          releaseCalls += 1;
        };
      }
    );

    function Probe() {
      const { emit } = useAnimationDispatcher();
      const { startIntro } = useGameIntro();
      useEffect(() => {
        emitEvent = emit;
        triggerStartIntro = startIntro;
      }, [emit, startIntro]);
      return null;
    }

    try {
      await act(async () => {
        harness.root.render(
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <Probe />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      });

      expect(suspendCalls).toBe(1);
      expect(releaseCalls).toBe(0);

      await act(async () => triggerStartIntro?.(3, 2));
      await act(async () => emitEvent?.("tiles-complete"));
      await act(async () => emitEvent?.("enemies-complete"));
      await act(async () => emitEvent?.("hero-complete"));
      await act(async () => emitEvent?.("mana-source-complete"));

      // Must NOT have released and re-acquired suspension across non-complete phases.
      expect(suspendCalls).toBe(1);
      expect(releaseCalls).toBe(0);
    } finally {
      suspendSpy.mockRestore();
      await harness.cleanup();
    }
  });
});

describe("renderTiles intro completion waits for landing bounce", () => {
  it("reports onIntroComplete only after the tile bounce finishes, and settles on cancel", async () => {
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

    const loadSpy = spyOn(Assets, "load").mockImplementation((async () =>
      Texture.WHITE) as typeof Assets.load);
    const getSpy = spyOn(Assets, "get").mockImplementation((() =>
      Texture.WHITE) as typeof Assets.get);
    let fakeNow = 1_000;
    const perfSpy = spyOn(performance, "now").mockImplementation(() => fakeNow);

    const makeLayers = (): WorldLayers => ({
      boardShape: new Container(),
      tiles: new Container(),
      cityMarkers: new Container(),
      overlayTiles: new Container(),
      shadows: new Container(),
      particles: new Container(),
      hexOverlays: new Container(),
      pathPreview: new Container(),
      enemies: new Container(),
      shields: new Container(),
      hero: new Container(),
      ghostHexes: new Container(),
      ui: new Container(),
    });

    try {
      // 1) Normal bounce completion: waits for both drop and bounce before firing onIntroComplete.
      const animManager = new AnimationManager();
      animManager.attach(fakeTicker);
      const particleManager = new ParticleManager();
      const world = new Container();
      const layers = makeLayers();
      let introCompletedCount = 0;

      await renderTiles(
        layers,
        [{ centerCoord: { q: 0, r: 0 }, revealed: true, tileId: "starting_a", rotation: 0 }],
        animManager,
        particleManager,
        world,
        true,
        new Set(),
        () => {
          introCompletedCount += 1;
        }
      );

      // Index 0 delay is 0ms; flush the setTimeout(0).
      await new Promise((r) => setTimeout(r, 10));

      // Complete the drop tween (starts bounce tween inside onComplete).
      const dropDuration = TILE_RISE_DURATION_MS + TILE_SLAM_DURATION_MS;
      fakeNow += dropDuration + 10;
      invokeTick({ elapsedMS: dropDuration + 10, deltaMS: 100 } as Ticker);
      expect(introCompletedCount).toBe(0);
      expect(animManager.isAnimating("tile-bounce-starting_a")).toBe(true);

      // Halfway through bounce (100ms): still not complete.
      fakeNow += 100;
      invokeTick({ elapsedMS: 100, deltaMS: 100 } as Ticker);
      expect(introCompletedCount).toBe(0);

      // Finish bounce (+150ms): completes exactly once.
      fakeNow += 150;
      invokeTick({ elapsedMS: 150, deltaMS: 100 } as Ticker);
      expect(introCompletedCount).toBe(1);
      expect(animManager.isAnimating("tile-bounce-starting_a")).toBe(false);
      animManager.detach();

      // 2) Cancellation mid-bounce still settles onIntroComplete once.
      const animManagerCancel = new AnimationManager();
      animManagerCancel.attach(fakeTicker);
      const layersCancel = makeLayers();
      let cancelCompletedCount = 0;

      await renderTiles(
        layersCancel,
        [{ centerCoord: { q: 0, r: 0 }, revealed: true, tileId: "starting_b", rotation: 0 }],
        animManagerCancel,
        particleManager,
        world,
        true,
        new Set(),
        () => {
          cancelCompletedCount += 1;
        }
      );

      await new Promise((r) => setTimeout(r, 10));
      fakeNow += dropDuration + 10;
      invokeTick({ elapsedMS: dropDuration + 10, deltaMS: 100 } as Ticker);
      expect(cancelCompletedCount).toBe(0);

      animManagerCancel.cancelAll();
      expect(cancelCompletedCount).toBe(1);
      animManagerCancel.detach();
    } finally {
      perfSpy.mockRestore();
      getSpy.mockRestore();
      loadSpy.mockRestore();
      await harness.cleanup();
    }
  });
});

describe("AnimationManager wall-clock elapsedMS progression", () => {
  it("advances tweens by unclamped ticker.elapsedMS while bounding a newly created tween's first tick", () => {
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

    const animManager = new AnimationManager();
    animManager.attach(fakeTicker);

    let fakeNow = 1_000;
    const perfSpy = spyOn(performance, "now").mockImplementation(() => fakeNow);

    try {
      const target = new Container();
      target.alpha = 0;
      let completed = false;

      // Tween starts at t=1000ms for duration=500ms.
      animManager.animate("fade", target, {
        endAlpha: 1,
        duration: 500,
        onComplete: () => {
          completed = true;
        },
      });

      // First tick arrives only 20ms after tween creation, even though ticker.elapsedMS
      // reports a stale 1000ms gap from before the tween existed -> must advance by 20ms, not 1000ms.
      fakeNow = 1_020;
      invokeTick({ elapsedMS: 1_000, deltaMS: 100 } as Ticker);
      expect(completed).toBe(false);
      expect(target.alpha).toBeGreaterThan(0);
      expect(target.alpha).toBeLessThan(0.5);

      // Next slow software-WebGL frame takes 500ms wall-clock (deltaMS clamped to 100ms):
      // tween must finish in this single frame instead of stretching 5x.
      fakeNow = 1_520;
      invokeTick({ elapsedMS: 500, deltaMS: 100 } as Ticker);
      expect(completed).toBe(true);
      expect(target.alpha).toBe(1);
    } finally {
      perfSpy.mockRestore();
      animManager.detach();
    }
  });
});

describe("PortalEffect phase overshoot carryover", () => {
  it("advances cleanly across opening -> hold -> emerging on slow frames without extra-frame stretching", () => {
    const container = new Container();
    let emergedCount = 0;
    let completedCount = 0;

    const portal = new PortalEffect(
      container,
      { x: 100, y: 100 },
      {
        heroId: HERO_ARYTHEA,
        onHeroEmerge: () => {
          emergedCount += 1;
        },
        onComplete: () => {
          completedCount += 1;
        },
      }
    );

    // A single slow frame covering opening + hold (+ 50ms into emerging) must
    // fire onHeroEmerge immediately rather than stalling one phase per frame.
    const openingPlusHold = PORTAL_OPEN_DURATION_MS + PORTAL_HOLD_DURATION_MS;
    portal.update(openingPlusHold + 50);
    expect(emergedCount).toBe(1);
    expect(completedCount).toBe(0);
    expect(portal.isInEmergingPhase()).toBe(true);

    // Remaining emerging time finishes emergence and fires onComplete once.
    portal.update(PORTAL_HERO_EMERGE_DURATION_MS - 50);
    expect(emergedCount).toBe(1);
    expect(completedCount).toBe(1);

    portal.destroy();
  });
});

describe("tileEffects and BackgroundAtmosphere GPU efficiency", () => {
  it("applies warm parchment tint via batched sprite.tint without per-tile filters", () => {
    const sprite = new Sprite(Texture.WHITE);
    const shadows = new Container();

    const result = applyTileEffects(sprite, shadows, { x: 0, y: 0 }, 80, {
      enableShadow: true,
      enableBorder: true,
      enableWarmTint: true,
      tintIntensity: 0.06,
    });

    expect(result.tint).toBe(computeWarmTintColor(0.06));
    expect(sprite.tint).toBe(computeWarmTintColor(0.06));
    expect(sprite.filters ?? []).toHaveLength(0);
    expect(shadows.children).toHaveLength(2);
  });

  it("renders BackgroundAtmosphere dust motes as batched sprites sharing one texture", async () => {
    const harness = createPixiDomHarness();
    try {
      const atmosphere = new BackgroundAtmosphere({ dustCount: 12 });
      atmosphere.initialize(800, 600);

      const dustLayer = atmosphere
        .getContainer()
        .children.find((child) => child.label === "dust-motes");
      expect(dustLayer).toBeDefined();
      expect(dustLayer?.children).toHaveLength(12);

      const sprites = dustLayer!.children as Sprite[];
      const sharedTexture = sprites[0]!.texture;
      expect(sprites.every((s) => s instanceof Sprite && s.texture === sharedTexture)).toBe(true);

      atmosphere.destroy();
      expect(sharedTexture.destroyed).toBe(true);
    } finally {
      await harness.cleanup();
    }
  });
});

describe("preloadIntroAssets parallel loading", () => {
  it("dispatches all uncached intro asset loads concurrently instead of sequentially", async () => {
    const inFlightResolvers: Array<() => void> = [];
    const requestedUrls: string[] = [];
    const cacheHasSpy = spyOn(Assets.cache, "has").mockReturnValue(false);
    const loadSpy = spyOn(Assets, "load").mockImplementation(((url: unknown) => {
      requestedUrls.push(String(url));
      return new Promise<Texture>((resolve) => {
        inFlightResolvers.push(() => resolve(Texture.WHITE));
      });
    }) as typeof Assets.load);

    try {
      const map: ClientMapState = {
        tiles: [
          { centerCoord: { q: 0, r: 0 }, revealed: true, tileId: "starting_a", rotation: 0 },
          { centerCoord: { q: 1, r: -3 }, revealed: true, tileId: "countryside_1", rotation: 0 },
        ],
        hexes: {
          "0,0": {
            coord: { q: 0, r: 0 },
            terrain: TERRAIN_PLAINS,
            tileId: "starting_a",
            site: null,
            rampagingEnemies: [],
            enemies: [{ color: "green", isRevealed: false, tokenId: null }],
            ruinsToken: null,
            shieldTokens: [],
          },
        },
        tileSlots: {},
      };
      const players = [
        createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: "player_1", hero: HERO_TOVAK }),
      ];

      const pending = preloadIntroAssets(map, players);

      // Before ANY single load resolves, all 5 unique URLs must already be dispatched concurrently.
      expect(requestedUrls).toEqual([
        "/assets/tiles/starting_a.png",
        "/assets/tiles/countryside_1.png",
        "/assets/enemies/backs/green.png",
        "/assets/heroes/arythea_card.png",
        "/assets/heroes/tovak_card.png",
      ]);

      for (const resolve of inFlightResolvers) resolve();
      await pending;
    } finally {
      loadSpy.mockRestore();
      cacheHasSpy.mockRestore();
    }
  });
});

describe("TacticRow warmed canvas reuse", () => {
  beforeEach(() => {
    disposeAllTextures();
    resetAtlasCache();
  });

  afterEach(() => {
    disposeAllTextures();
    resetAtlasCache();
  });

  it("renders tactics from warmed Pixi sheet canvas when available and falls back to CSS otherwise", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = spyOn(globalThis, "fetch").mockImplementation(
      Object.assign(
        async () => new Response(JSON.stringify(TACTICS_ATLAS_FIXTURE), { status: 200 }),
        { preconnect: () => {} },
      ) as unknown as typeof fetch,
    );
    const sheetUrl = `/assets/${TACTICS_SHEET}`;
    const state = createMinimalState({
      roundPhase: ROUND_PHASE_TACTICS_SELECTION,
      turnOrder: ["player_0"],
      players: [createMinimalPlayer()],
    });
    const actions: LegalAction[] = [
      { SelectTactic: { tactic_id: "early_bird" } },
      { SelectTactic: { tactic_id: "rethink" } },
    ];

    const renderTactics = () => (
      <GameContext.Provider value={createMockGameContext(state, actions, () => {})}>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <TacticRow viewMode="ready" isActive />
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );

    const cacheHasSpy = spyOn(Assets.cache, "has");
    const cacheGetSpy = spyOn(Assets.cache, "get");

    try {
      await loadAtlas();

      // 1) Unwarmed: uses CSS background-image fallback without canvas.
      cacheHasSpy.mockReturnValue(false);
      await act(async () => harness.root.render(renderTactics()));
      const fallbackBtn = document.querySelector<HTMLButtonElement>('[data-testid="tactic-early_bird"]');
      expect(fallbackBtn).not.toBeNull();
      expect(fallbackBtn?.querySelector("canvas")).toBeNull();
      expect(fallbackBtn?.style.backgroundImage).toContain(TACTICS_SHEET);

      // 2) Warmed: draws from cached TextureSource resource onto canvas with zero CSS backgroundImage.
      const sheetCanvas = document.createElement("canvas");
      sheetCanvas.width = 6000;
      sheetCanvas.height = 2800;
      const source = new TextureSource({ width: 6000, height: 2800 });
      Object.defineProperty(source, "resource", {
        value: sheetCanvas,
        configurable: true,
        writable: true,
      });
      const warmedTex = new Texture({ source });

      const drawCalls: unknown[][] = [];
      const origGetContext = HTMLCanvasElement.prototype.getContext as (
        this: HTMLCanvasElement,
        contextId: string,
      ) => unknown;
      const ctxSpy = spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
        function (this: HTMLCanvasElement, type: string) {
          if (type === "2d") {
            return {
              imageSmoothingEnabled: false,
              imageSmoothingQuality: "low",
              clearRect: () => {},
              drawImage: (...args: unknown[]) => drawCalls.push(args),
            } as unknown as CanvasRenderingContext2D;
          }
          return origGetContext.call(this, type);
        } as unknown as typeof HTMLCanvasElement.prototype.getContext
      );

      try {
        cacheHasSpy.mockImplementation((key: string) => key === sheetUrl);
        cacheGetSpy.mockImplementation(((key: string) =>
          key === sheetUrl ? warmedTex : undefined
        ) as typeof Assets.cache.get);

        await act(async () => harness.root.render(null));
        await act(async () => harness.root.render(renderTactics()));

        const warmedBtn = document.querySelector<HTMLButtonElement>('[data-testid="tactic-early_bird"]');
        expect(warmedBtn).not.toBeNull();
        expect(warmedBtn?.dataset["spriteSrc"]).toBe(sheetUrl);
        expect(warmedBtn?.querySelector("canvas.tactic-row__canvas")).not.toBeNull();
        expect(warmedBtn?.style.backgroundImage).toBe("");
        expect(drawCalls.length).toBe(2);
        expect(drawCalls[0]?.[0]).toBe(sheetCanvas);
      } finally {
        ctxSpy.mockRestore();
        warmedTex.destroy(true);
      }
    } finally {
      cacheGetSpy.mockRestore();
      cacheHasSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });
});
