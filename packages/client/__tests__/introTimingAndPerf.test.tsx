import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { Application, Assets, Container, Sprite, Texture, TextureSource, type Ticker } from "pixi.js";
import { act, useEffect, useRef } from "react";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  ROUND_PHASE_TACTICS_SELECTION,
  TERRAIN_PLAINS,
} from "@mage-knight/shared";
import type { ClientMapState, LegalAction } from "../src/rust";
import { UI_ART } from "../src/assets/ui";
import { AnimationDispatcherProvider, useAnimationDispatcher } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider, useGameIntro, type IntroPhase } from "../src/contexts/GameIntroContext";
import { GameContext } from "../src/contexts/GameContext";
import { usePixiAppLifecycle } from "../src/components/GameBoard/hooks/usePixiAppLifecycle";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import { BackgroundAtmosphere } from "../src/components/GameBoard/pixi/background";
import {
  MiniDustBurstEffect,
  PORTAL_HERO_EMERGE_DURATION_MS,
  PORTAL_HOLD_DURATION_MS,
  PORTAL_OPEN_DURATION_MS,
  ParticleManager,
  PortalEffect,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
} from "../src/components/GameBoard/pixi/particles";
import { preloadIntroAssets } from "../src/components/GameBoard/pixi/preloadIntroAssets";
import { applyTileEffects } from "../src/components/GameBoard/pixi/rendering/tileEffects";
import { renderTiles } from "../src/components/GameBoard/pixi/rendering/tiles";
import type { WorldLayers } from "../src/components/GameBoard/pixi/types";
import { TacticRow } from "../src/components/Hand/TacticRow";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import {
  armBackgroundSpriteWarming,
  disposeAllTextures,
  notifyIntroCompleteForSpriteWarming,
} from "../src/utils/pixiTextureLoader";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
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

  it("keeps warming paused across non-complete intro transitions and replaces pending settle timers on repeated tactics-complete", async () => {
    disposeAllTextures();
    resetAtlasCache();
    const harness = createPixiDomHarness();
    const fetchSpy = spyOn(globalThis, "fetch").mockImplementation(
      Object.assign(
        async () =>
          new Response(
            JSON.stringify({
              ...TACTICS_ATLAS_FIXTURE,
              sheets: {
                ...TACTICS_ATLAS_FIXTURE.sheets,
                basic_actions: {
                  file: "atlas/cards/basic_actions.jpg",
                  width: 1000,
                  height: 1400,
                  cols: 1,
                  rows: 1,
                  cardWidth: 1000,
                  cardHeight: 1400,
                },
              },
            }),
            { status: 200 },
          ),
        { preconnect: () => {} },
      ) as unknown as typeof fetch,
    );
    const loaded: string[] = [];
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      loaded.push(String(url));
      return Texture.WHITE;
    }) as typeof Assets.load);
    const win = window as unknown as {
      requestIdleCallback?: (cb: () => void) => number;
    };
    const prevIdle = win.requestIdleCallback;
    win.requestIdleCallback = (cb: () => void) => {
      globalThis.setTimeout(cb, 0);
      return 1;
    };

    let emitEvent: ReturnType<typeof useAnimationDispatcher>["emit"] | null = null;
    let triggerStartIntro: ((tiles: number, enemies: number) => void) | null = null;
    const phaseRef: { current: IntroPhase } = { current: "idle" };

    function Probe() {
      const { emit } = useAnimationDispatcher();
      const { phase, startIntro } = useGameIntro();
      useEffect(() => {
        emitEvent = emit;
        triggerStartIntro = startIntro;
      }, [emit, startIntro]);
      useEffect(() => {
        phaseRef.current = phase;
      }, [phase]);
      return null;
    }

    try {
      setSoftwareWebGLRendererForTests(false);
      await loadAtlas();

      // Mount a second-game intro while background warming is already armed and notified.
      await act(async () => {
        harness.root.render(
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <Probe />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      });
      armBackgroundSpriteWarming({ initialDelayMs: 0, interSheetDelayMs: 0 });
      notifyIntroCompleteForSpriteWarming();

      // Step through every non-complete phase: warming must stay paused throughout.
      await act(async () => triggerStartIntro?.(3, 2));
      await new Promise((r) => setTimeout(r, 20));
      await act(async () => emitEvent?.("tiles-complete"));
      await new Promise((r) => setTimeout(r, 20));
      await act(async () => emitEvent?.("enemies-complete"));
      await new Promise((r) => setTimeout(r, 20));
      await act(async () => emitEvent?.("hero-complete"));
      await new Promise((r) => setTimeout(r, 20));
      await act(async () => emitEvent?.("mana-source-complete"));
      await new Promise((r) => setTimeout(r, 20));
      expect(loaded).toEqual([]);

      // Repeated tactics-complete events replace the settle timeout instead of scheduling duplicates.
      const scheduledTimers: Array<{ id: number; cb: () => void; cleared: boolean }> = [];
      let nextTimerId = 9000;
      const origSetTimeout = globalThis.setTimeout;
      const origClearTimeout = globalThis.clearTimeout;
      globalThis.setTimeout = ((cb: () => void, ms?: number) => {
        if (ms && ms >= 500) {
          const entry = { id: ++nextTimerId, cb, cleared: false };
          scheduledTimers.push(entry);
          return entry.id as unknown as ReturnType<typeof setTimeout>;
        }
        return origSetTimeout(cb, ms);
      }) as typeof setTimeout;
      globalThis.clearTimeout = ((id?: ReturnType<typeof setTimeout>) => {
        const entry = scheduledTimers.find((t) => t.id === (id as unknown as number));
        if (entry) {
          entry.cleared = true;
          return;
        }
        origClearTimeout(id);
      }) as typeof clearTimeout;

      try {
        await act(async () => emitEvent?.("tactics-complete"));
        await act(async () => emitEvent?.("tactics-complete"));
        expect(scheduledTimers).toHaveLength(2);
        expect(scheduledTimers[0]!.cleared).toBe(true);
        expect(scheduledTimers[1]!.cleared).toBe(false);
        expect(phaseRef.current).toBe("ui-settle");

        // Firing the active replacement timer completes the intro and releases warming.
        await act(async () => scheduledTimers[1]!.cb());
        expect(phaseRef.current).toBe("complete");
      } finally {
        globalThis.setTimeout = origSetTimeout;
        globalThis.clearTimeout = origClearTimeout;
      }

      const deadline = Date.now() + 1_500;
      while (loaded.length < 1 && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 15));
      }
      expect(loaded).toEqual(["/assets/atlas/cards/basic_actions.jpg"]);
    } finally {
      setSoftwareWebGLRendererForTests(null);
      if (prevIdle === undefined) delete win.requestIdleCallback;
      else win.requestIdleCallback = prevIdle;
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      disposeAllTextures();
      resetAtlasCache();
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
      walls: new Container(),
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
      // reports a stale 1000ms gap from before the tween existed -> must advance by 20ms
      // (easeOutQuad(20/500) = 0.0784), NOT 100ms (0.36) or 1000ms (1.0).
      fakeNow = 1_020;
      invokeTick({ elapsedMS: 1_000, deltaMS: 100 } as Ticker);
      expect(completed).toBe(false);
      expect(target.alpha).toBeCloseTo(0.0784, 4);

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

  it("forwards nowMs through ParticleManager so newly created portals and mini dust effects bound their first slow tick and clamp physics", () => {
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

    let fakeNow = 2_000;
    const perfSpy = spyOn(performance, "now").mockImplementation(() => fakeNow);

    try {
      const pm = new ParticleManager();
      pm.attach(fakeTicker);
      const container = new Container();

      // Create portal and mini dust burst at t=2000ms.
      let portalEmerged = 0;
      pm.createPortal(container, { x: 100, y: 100 }, {
        heroId: HERO_ARYTHEA,
        onHeroEmerge: () => {
          portalEmerged += 1;
        },
      });
      let dustDone = 0;
      pm.miniDustBurst(container, { x: 50, y: 50 }, 20, () => {
        dustDone += 1;
      });

      // Same-frame tick arrives 10ms after creation while ticker.elapsedMS is a huge 1000ms
      // frame from prior work -> ParticleManager forwards nowMs, bounding first step to 10ms.
      // Neither portal emergence nor the <=600ms mini dust burst may finish on this tick.
      fakeNow = 2_010;
      invokeTick({ elapsedMS: 1_000, deltaMS: 100 } as Ticker);
      expect(portalEmerged).toBe(0);
      expect(dustDone).toBe(0);

      // Next real 650ms wall-clock frame expires the <=600ms mini dust burst in one step.
      fakeNow = 2_660;
      invokeTick({ elapsedMS: 650, deltaMS: 100 } as Ticker);
      expect(dustDone).toBe(1);

      // Direct MiniDustBurstEffect check: physics integration dt is clamped to 100ms while
      // lifetime decrements by the full stepMs.
      const randomSpy = spyOn(Math, "random").mockReturnValue(0.5);
      try {
        const dustA = new MiniDustBurstEffect(new Container(), { x: 0, y: 0 }, 20);
        const dustB = new MiniDustBurstEffect(new Container(), { x: 0, y: 0 }, 20);
        // 100ms step vs 300ms step: both clamp physics dt to 0.1s, so remaining particles
        // land at the exact same position, while the 300ms step consumes 3x the lifetime.
        expect(dustA.update(100)).toBe(true);
        expect(dustB.update(300)).toBe(true);
        const pA = (dustA as unknown as { particles: Array<{ x: number; y: number; life: number }> }).particles[0]!;
        const pB = (dustB as unknown as { particles: Array<{ x: number; y: number; life: number }> }).particles[0]!;
        expect(pB.x).toBeCloseTo(pA.x, 6);
        expect(pB.y).toBeCloseTo(pA.y, 6);
        expect(pA.life - pB.life).toBeCloseTo(200, 6);
      } finally {
        randomSpy.mockRestore();
      }

      pm.clear();
      pm.detach();
    } finally {
      perfSpy.mockRestore();
    }
  });
});

describe("tileEffects, BackgroundAtmosphere, and Pixi MSAA adaptation", () => {
  it("applies warm parchment tint via batched sprite.tint without per-tile filters", () => {
    const sprite = new Sprite(Texture.WHITE);
    const shadows = new Container();

    const result = applyTileEffects(sprite, shadows, { x: 0, y: 0 }, 80, {
      enableShadow: true,
      enableBorder: true,
      enableWarmTint: true,
      tintIntensity: 0.06,
    });

    // Independent RGB check for intensity 0.06:
    // r=0xff (255), g=round(255*(1-0.06*0.08))=254 (0xfe), b=round(255*(1-0.06*0.2))=252 (0xfc).
    expect(result.tint).toBe(0xfffefc);
    expect(sprite.tint).toBe(0xfffefc);
    expect(sprite.filters ?? []).toHaveLength(0);
    expect(shadows.children).toHaveLength(2);
  });

  it("renders BackgroundAtmosphere dust motes as batched sprites sharing one texture and respects prefers-reduced-motion", async () => {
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
    const origMatchMedia = window.matchMedia;

    try {
      window.matchMedia = ((query: string) => ({
        matches: query.includes("prefers-reduced-motion"),
        media: query,
        onchange: null,
        addListener: () => {},
        removeListener: () => {},
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatchEvent: () => false,
      })) as typeof window.matchMedia;

      const atmosphere = new BackgroundAtmosphere({ dustCount: 12 });
      atmosphere.initialize(800, 600);
      atmosphere.attach(fakeTicker);

      const dustLayer = atmosphere
        .getContainer()
        .children.find((child) => child.label === "dust-motes");
      expect(dustLayer).toBeDefined();
      expect(dustLayer?.children).toHaveLength(12);

      const sprites = dustLayer!.children as Sprite[];
      const sharedTexture = sprites[0]!.texture;
      expect(sprites.every((s) => s instanceof Sprite && s.texture === sharedTexture)).toBe(true);

      // Under prefers-reduced-motion: dust sprites stay motionless on ticks.
      const beforePositions = sprites.map((s) => ({ x: s.x, y: s.y }));
      invokeTick({ deltaMS: 100, elapsedMS: 100 } as Ticker);
      expect(sprites.map((s) => ({ x: s.x, y: s.y }))).toEqual(beforePositions);

      // Day/night transition still updates sprite tints even under reduced motion.
      const initialTint = sprites[0]!.tint;
      atmosphere.setNight(true);
      invokeTick({ deltaMS: 500, elapsedMS: 500 } as Ticker);
      expect(sprites[0]!.tint).not.toBe(initialTint);

      atmosphere.detach(fakeTicker);
      atmosphere.destroy();
      expect(sharedTexture.destroyed).toBe(true);
    } finally {
      window.matchMedia = origMatchMedia;
      await harness.cleanup();
    }
  });

  it("disables PixiJS antialias on software WebGL renderers and keeps it enabled on hardware GPUs", async () => {
    const harness = createPixiDomHarness();
    const initOptions: Array<Record<string, unknown>> = [];
    const initSpy = spyOn(Application.prototype, "init").mockImplementation(async function (
      this: Application,
      opts?: Record<string, unknown>,
    ) {
      initOptions.push(opts ?? {});
      // Never resolve beyond the unmount guard — we only verify the init options passed.
      return await new Promise<void>(() => {});
    });
    const destroySpy = spyOn(Application.prototype, "destroy").mockImplementation(() => {});

    function LifecycleProbe() {
      const containerRef = useRef<HTMLDivElement | null>(null);
      const appRef = useRef<Application | null>(null);
      const layersRef = useRef<WorldLayers | null>(null);
      const worldRef = useRef<Container | null>(null);
      const backgroundRef = useRef<BackgroundAtmosphere | null>(null);
      const animationManagerRef = useRef<AnimationManager | null>(null);
      const particleManagerRef = useRef<ParticleManager | null>(null);
      const hasCenteredOnHeroRef = useRef(false);
      const cameraReadyRef = useRef(false);
      usePixiAppLifecycle({
        containerRef,
        appRef,
        layersRef,
        worldRef,
        backgroundRef,
        animationManagerRef,
        particleManagerRef,
        handlePointerDown: () => {},
        handlePointerMove: () => {},
        handlePointerUp: () => {},
        updateCameraTick: () => {},
        setApp: () => {},
        setOverlayLayer: () => {},
        hasCenteredOnHeroRef,
        cameraReadyRef,
      });
      return <div ref={containerRef} />;
    }

    try {
      setSoftwareWebGLRendererForTests(true);
      await act(async () => harness.root.render(<LifecycleProbe />));
      expect(initOptions.at(-1)?.["antialias"]).toBe(false);

      await act(async () => harness.root.render(null));

      setSoftwareWebGLRendererForTests(false);
      await act(async () => harness.root.render(<LifecycleProbe />));
      expect(initOptions.at(-1)?.["antialias"]).toBe(true);
    } finally {
      setSoftwareWebGLRendererForTests(null);
      initSpy.mockRestore();
      destroySpy.mockRestore();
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

      // Before ANY single load resolves, all 6 unique URLs (including heroMapRing) must already be dispatched concurrently.
      expect(requestedUrls).toEqual([
        "/assets/tiles/starting_a.png",
        "/assets/tiles/countryside_1.png",
        "/assets/enemies/backs/green.png",
        "/assets/heroes/arythea_card.png",
        "/assets/heroes/tovak_card.png",
        UI_ART.heroMapRing,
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
      let ctxMode: "ok" | "throw" | "null" = "ok";
      const origGetContext = HTMLCanvasElement.prototype.getContext as (
        this: HTMLCanvasElement,
        contextId: string,
      ) => unknown;
      const ctxSpy = spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
        function (this: HTMLCanvasElement, type: string) {
          if (type === "2d") {
            if (ctxMode === "null") return null;
            return {
              imageSmoothingEnabled: false,
              imageSmoothingQuality: "low",
              clearRect: () => {},
              drawImage: (...args: unknown[]) => {
                if (ctxMode === "throw") {
                  throw new Error("simulated drawImage failure");
                }
                drawCalls.push(args);
              },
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
        // Verify distinct fixture source rects (1000x1400 cards with 1.5% inset: insetX=15, insetY=21).
        expect(drawCalls[0]?.slice(0, 5)).toEqual([sheetCanvas, 15, 21, 970, 1358]);
        expect(drawCalls[1]?.slice(0, 5)).toEqual([sheetCanvas, 1015, 21, 970, 1358]);

        // 3) drawImage throwing falls back cleanly to CSS background-image and removes canvas.
        ctxMode = "throw";
        await act(async () => harness.root.render(null));
        await act(async () => harness.root.render(renderTactics()));
        const throwFallbackBtn = document.querySelector<HTMLButtonElement>('[data-testid="tactic-early_bird"]');
        expect(throwFallbackBtn?.querySelector("canvas")).toBeNull();
        expect(throwFallbackBtn?.style.backgroundImage).toContain(TACTICS_SHEET);

        // 4) getContext("2d") returning null falls back cleanly to CSS background-image.
        ctxMode = "null";
        await act(async () => harness.root.render(null));
        await act(async () => harness.root.render(renderTactics()));
        const nullCtxBtn = document.querySelector<HTMLButtonElement>('[data-testid="tactic-early_bird"]');
        expect(nullCtxBtn?.querySelector("canvas")).toBeNull();
        expect(nullCtxBtn?.style.backgroundImage).toContain(TACTICS_SHEET);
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
