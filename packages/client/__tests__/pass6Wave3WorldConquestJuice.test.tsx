import { afterEach, describe, expect, it, mock, spyOn } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, useRef } from "react";
import { Assets, Container, Sprite, Texture, type Ticker } from "pixi.js";
import {
  CARD_MARCH,
  HERO_ARYTHEA,
  HERO_TOVAK,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  UNIT_PEASANTS,
  UNIT_FORESTERS,
  type HexCoord,
} from "@mage-knight/shared";
import { SKILL_DESCRIPTIONS } from "../src/rust/generated/skillDescriptions";
import { BackgroundAtmosphere } from "../src/components/GameBoard/pixi/background/BackgroundAtmosphere";
import {
  AnimationManager,
  HERO_MOVE_DURATION_MS,
} from "../src/components/GameBoard/pixi/animations";
import {
  ConquestStampEffect,
  DustBurstEffect,
  MiniDustBurstEffect,
  ParticleManager,
} from "../src/components/GameBoard/pixi/particles";
import {
  applyScreenShake,
  cancelScreenShake,
  collectNewlyStampedShieldKeys,
  MAX_SCREEN_SHAKE_DURATION_MS,
  previewConquestShieldStamp,
  renderShieldTokens,
  renderTiles,
} from "../src/components/GameBoard/pixi/rendering";
import { PlaytestTab } from "../src/components/DebugPanel/PlaytestTab";
import {
  DEV_WORLD_VFX_DAY_TO_NIGHT,
  DEV_WORLD_VFX_LEVEL_UP,
  DEV_WORLD_VFX_NIGHT_TO_DAY,
} from "../src/utils/devWorldVfxPreview";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import {
  HERO_STEP_AUDIO_THROTTLE_MS,
  resetHeroStepAudioThrottleForTests,
  useHeroTokenRenderer,
} from "../src/components/GameBoard/hooks/useHeroTokenRenderer";
import { HeroMat } from "../src/components/HeroMat/HeroMat";
import {
  OFFER_HOVER_AUDIO_THROTTLE_MS,
  OfferView,
  resetOfferHoverAudioThrottleForTests,
} from "../src/components/OfferView/OfferView";
import { LevelUpRewardSelection } from "../src/components/Overlays/LevelUpRewardSelection";
import { RoundBoard } from "../src/components/RoundBoard/RoundBoard";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import type { ClientPlayer, LegalAction } from "../src/rust/types";
import * as audioManager from "../src/utils/audioManager";
import * as audioSynth from "../src/utils/audioSynth";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0,
  TEST_PLAYER_1,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../src");

function withReducedMotion(enabled: boolean, fn: () => void): void {
  const prevMatchMedia = globalThis.matchMedia;
  const prevWindowMatchMedia =
    typeof window !== "undefined" ? window.matchMedia : undefined;
  const stub = ((query: string) => ({
    matches: enabled && query.includes("prefers-reduced-motion"),
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia;
  globalThis.matchMedia = stub;
  if (typeof window !== "undefined") {
    window.matchMedia = stub;
  }
  try {
    fn();
  } finally {
    globalThis.matchMedia = prevMatchMedia;
    if (typeof window !== "undefined" && prevWindowMatchMedia) {
      window.matchMedia = prevWindowMatchMedia;
    }
  }
}

async function withReducedMotionAsync(
  enabled: boolean,
  fn: () => Promise<void>
): Promise<void> {
  const prevMatchMedia = globalThis.matchMedia;
  const prevWindowMatchMedia =
    typeof window !== "undefined" ? window.matchMedia : undefined;
  const stub = ((query: string) => ({
    matches: enabled && query.includes("prefers-reduced-motion"),
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia;
  globalThis.matchMedia = stub;
  if (typeof window !== "undefined") {
    window.matchMedia = stub;
  }
  try {
    await fn();
  } finally {
    globalThis.matchMedia = prevMatchMedia;
    if (typeof window !== "undefined" && prevWindowMatchMedia) {
      window.matchMedia = prevWindowMatchMedia;
    }
  }
}

function advanceManager(animManager: AnimationManager, deltaMs: number): void {
  (animManager as unknown as { update: (dt: number) => void }).update(deltaMs);
}

function advanceParticles(particleManager: ParticleManager, deltaMs: number): void {
  (particleManager as unknown as { update: (dt: number) => void }).update(deltaMs);
}

describe("Pass 6 Wave 3 — World Exploration, Conquests, Milestones & Offer Pickup", () => {
  afterEach(() => {
    setSoftwareWebGLRendererForTests(null);
    resetHeroStepAudioThrottleForTests();
    resetOfferHoverAudioThrottleForTests();
    audioManager.resetLevelUpDedupForTests();
    audioManager.setMuted(false);
    audioManager.setMasterVolume(1.0);
  });

  describe("5A. Hero-step hop, landing dust puffs & footstep audio", () => {
    it("scales MiniDustBurstEffect warm-ochre puffs for GPU (6), SwiftShader (3), and reduced-motion (0) within 380ms", () => {
      const container = new Container();

      // Hardware GPU: 6 puffs, settles <= 380ms
      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const dust = new MiniDustBurstEffect(container, { x: 100, y: 100 }, 18, undefined, {
          warmOchre: true,
          maxLifeMs: 380,
          baseCount: 6,
        });
        expect(dust.isAlive()).toBe(true);
        expect(dust.getParticleCount()).toBe(6);
        expect(dust.update(381)).toBe(false);
        expect(dust.isAlive()).toBe(false);
      });

      // Software WebGL (SwiftShader): 3 puffs
      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const dustSw = new MiniDustBurstEffect(container, { x: 100, y: 100 }, 18, undefined, {
          warmOchre: true,
          maxLifeMs: 380,
          baseCount: 6,
        });
        expect(dustSw.isAlive()).toBe(true);
        expect(dustSw.getParticleCount()).toBe(3);
        dustSw.destroy();
      });

      // Reduced motion: 0 puffs, completes immediately without lingering child
      setSoftwareWebGLRendererForTests(false);
      let completed = false;
      withReducedMotion(true, () => {
        const dustRm = new MiniDustBurstEffect(
          container,
          { x: 100, y: 100 },
          18,
          () => {
            completed = true;
          },
          { warmOchre: true, maxLifeMs: 380, baseCount: 6 }
        );
        expect(dustRm.getParticleCount()).toBe(0);
        expect(dustRm.isAlive()).toBe(false);
        expect(completed).toBe(true);
      });

      container.destroy({ children: true });
    });

    it("animates parabolic hero hop, spawns landing dust, fires throttled heroStep audio, and snaps under reduced-motion", () => {
      const { layers } = createWorldLayers();
      const animManager = new AnimationManager();
      const particleManager = new ParticleManager();
      const playSpy = spyOn(audioManager, "playSound");
      const miniDustSpy = spyOn(particleManager, "miniDustBurst");
      const loadSpy = spyOn(Assets, "load").mockImplementation(
        (async () => Texture.WHITE) as typeof Assets.load
      );

      const heroContainers = new Map<string, Container>();
      const prevPositions = new Map<string, HexCoord>();
      const prevVisualKeys = new Map<string, string>();

      function HeroHarness({
        players,
        sig,
      }: {
        players: ClientPlayer[];
        sig: string;
      }) {
        const layersRef = useRef(layers);
        const animRef = useRef(animManager);
        const particleRef = useRef(particleManager);
        const heroContainersRef = useRef(heroContainers);
        const latestPlayersRef = useRef<readonly ClientPlayer[] | null>(players);
        latestPlayersRef.current = players;
        const latestMyPlayerIdRef = useRef<string | null>(TEST_PLAYER_0);
        const hasHeroRightClickRef = useRef(false);
        const introInProgressRef = useRef(false);
        const hasDeferredRef = useRef(false);
        const prevPosRef = useRef(prevPositions);
        const prevVisRef = useRef(prevVisualKeys);

        useHeroTokenRenderer({
          isInitialized: true,
          heroRenderSignature: sig,
          postIntroHeroCounter: 0,
          layersRef,
          animationManagerRef: animRef,
          particleManagerRef: particleRef,
          heroContainersRef,
          latestPlayersRef,
          latestMyPlayerIdRef,
          hasHeroRightClickRef,
          introInProgressRef,
          hasDeferredHeroUpdateDuringIntroRef: hasDeferredRef,
          prevHeroPositionsRef: prevPosRef,
          prevHeroVisualKeysRef: prevVisRef,
          onHeroRightClickStable: () => {},
        });
        return null;
      }

      const startPlayer = createMinimalPlayer({
        id: TEST_PLAYER_0,
        hero: HERO_ARYTHEA,
        position: { q: 0, r: 0 },
      });
      const step1Player = createMinimalPlayer({
        id: TEST_PLAYER_0,
        hero: HERO_ARYTHEA,
        position: { q: 1, r: 0 },
      });
      const step2Player = createMinimalPlayer({
        id: TEST_PLAYER_0,
        hero: HERO_ARYTHEA,
        position: { q: 2, r: 0 },
      });

      const dom = mountInDom(<HeroHarness players={[startPlayer]} sig="step-0" />);
      try {
        // Initial placement should NOT play heroStep or spawn dust
        expect(playSpy).toHaveBeenCalledTimes(0);
        expect(miniDustSpy).toHaveBeenCalledTimes(0);

        withReducedMotion(false, () => {
          dom.render(<HeroHarness players={[step1Player]} sig="step-1" />);
          expect(playSpy).toHaveBeenCalledWith("heroStep");

          const heroContainer = heroContainers.get(TEST_PLAYER_0)!;
          expect(heroContainer).toBeDefined();

          // Mid-step parabolic hop elevates scale > 1
          advanceManager(animManager, HERO_MOVE_DURATION_MS * 0.35);
          expect(heroContainer.scale.x).toBeGreaterThan(1.03);

          // Completion restores exact scale 1 and spawns warm-ochre landing dust
          advanceManager(animManager, HERO_MOVE_DURATION_MS);
          expect(heroContainer.scale.x).toBe(1);
          expect(heroContainer.scale.y).toBe(1);
          expect(miniDustSpy).toHaveBeenCalledTimes(1);
        });

        // Rapid step within HERO_STEP_AUDIO_THROTTLE_MS is throttled for audio
        const prevCalls = playSpy.mock.calls.length;
        withReducedMotion(true, () => {
          dom.render(<HeroHarness players={[step2Player]} sig="step-2" />);
          // Audio throttled within 80ms window
          expect(HERO_STEP_AUDIO_THROTTLE_MS).toBe(80);
          expect(playSpy.mock.calls.length).toBe(prevCalls);

          // Reduced motion snaps directly with scale === 1 and spawns zero dust
          const heroContainer = heroContainers.get(TEST_PLAYER_0)!;
          expect(heroContainer.scale.x).toBe(1);
          expect(miniDustSpy).toHaveBeenCalledTimes(1);
        });

        // After throttle reset, reduced-motion move STILL fires heroStep audio while snapping visually
        resetHeroStepAudioThrottleForTests();
        withReducedMotion(true, () => {
          dom.render(<HeroHarness players={[step1Player]} sig="step-3" />);
          expect(playSpy.mock.calls.filter((c) => c[0] === "heroStep").length).toBe(2);
          expect(miniDustSpy).toHaveBeenCalledTimes(1);
        });
      } finally {
        loadSpy.mockRestore();
        playSpy.mockRestore();
        miniDustSpy.mockRestore();
        dom.unmount();
      }
    });
  });

  describe("5B. Tile-reveal settle dust, wall-clock bounce, shake guard & audio", () => {
    it("scales DustBurstEffect particle counts (32 GPU -> 13 SwiftShader -> 0 reduced-motion) and settles <= 580ms", () => {
      const container = new Container();

      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const dustGpu = new DustBurstEffect(container, { x: 0, y: 0 });
        expect(dustGpu.getParticleCount()).toBe(32);
        expect(dustGpu.update(581)).toBe(false);
        expect(dustGpu.isAlive()).toBe(false);
      });

      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const dustSw = new DustBurstEffect(container, { x: 0, y: 0 });
        expect(dustSw.getParticleCount()).toBe(13);
        dustSw.destroy();
      });

      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(true, () => {
        const dustRm = new DustBurstEffect(container, { x: 0, y: 0 });
        expect(dustRm.getParticleCount()).toBe(0);
        expect(dustRm.isAlive()).toBe(false);
      });

      container.destroy({ children: true });
    });

    it("guards applyScreenShake on reduced-motion, caps duration <= 220ms, scales 0.5x on SwiftShader, and prevents drift on overlap", () => {
      const world = new Container();
      world.position.set(120, 85);

      const rafQueue: FrameRequestCallback[] = [];
      let nextRafId = 1;
      const cancelledIds = new Set<number>();
      let fakeNow = 1000;

      const prevRaf = globalThis.requestAnimationFrame;
      const prevCancelRaf = globalThis.cancelAnimationFrame;
      const nowSpy = spyOn(performance, "now").mockImplementation(() => fakeNow);

      globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
        const id = nextRafId++;
        rafQueue.push(cb);
        return id;
      }) as typeof requestAnimationFrame;
      globalThis.cancelAnimationFrame = ((id: number) => {
        cancelledIds.add(id);
      }) as typeof cancelAnimationFrame;

      try {
        // Reduced motion: immediate no-op
        withReducedMotion(true, () => {
          applyScreenShake(world, 10, 200);
          expect(rafQueue.length).toBe(0);
          expect(world.position.x).toBe(120);
          expect(world.position.y).toBe(85);
        });

        // SwiftShader: intensity halved & duration capped at MAX_SCREEN_SHAKE_DURATION_MS (220ms)
        setSoftwareWebGLRendererForTests(true);
        withReducedMotion(false, () => {
          applyScreenShake(world, 10, 500);
          expect(rafQueue.length).toBe(1);

          // Step mid-shake: offset must be <= 5px (half of 10)
          fakeNow += 10;
          rafQueue.shift()!(fakeNow);
          expect(Math.abs(world.position.x - 120)).toBeLessThanOrEqual(5);
          expect(Math.abs(world.position.y - 85)).toBeLessThanOrEqual(5);

          // Starting a second shake cancels the first and restores exact origin (120, 85) -> zero drift!
          applyScreenShake(world, 8, 500);
          expect(cancelledIds.size).toBeGreaterThan(0);

          // Advance past MAX_SCREEN_SHAKE_DURATION_MS (220ms): finishes and restores exact origin
          fakeNow += MAX_SCREEN_SHAKE_DURATION_MS + 1;
          while (rafQueue.length > 0) {
            rafQueue.shift()!(fakeNow);
          }
          expect(world.position.x).toBe(120);
          expect(world.position.y).toBe(85);
        });
      } finally {
        cancelScreenShake(world);
        nowSpy.mockRestore();
        globalThis.requestAnimationFrame = prevRaf;
        globalThis.cancelAnimationFrame = prevCancelRaf;
        world.destroy();
      }
    });

    it("drives exploration tile reveal bounce via wall-clock AnimationManager and fires tileReveal audio (plus instant reduced-motion settle)", async () => {
      const { world, layers } = createWorldLayers();
      const animManager = new AnimationManager();
      const particleManager = new ParticleManager();
      const loadSpy = spyOn(Assets, "load").mockImplementation(
        (async () => ({})) as typeof Assets.load
      );
      const getSpy = spyOn(Assets, "get").mockImplementation(
        (() => Texture.WHITE) as typeof Assets.get
      );
      const playSpy = spyOn(audioManager, "playSound");

      try {
        // Reduced motion: settles immediately, fires tileReveal audio, invokes onRevealComplete, zero dust
        let rmRevealed = false;
        const dustSpy = spyOn(particleManager, "dustBurst");
        await withReducedMotionAsync(true, async () => {
          const known = new Set<string>();
          await renderTiles(
            layers,
            [{ tileId: "starting_a", centerCoord: { q: 0, r: 0 }, rotation: 0, revealed: true }],
            animManager,
            particleManager,
            world,
            false,
            known,
            undefined,
            () => {
              rmRevealed = true;
            }
          );
          expect(rmRevealed).toBe(true);
          expect(playSpy).toHaveBeenCalledWith("tileReveal");
          expect(dustSpy).toHaveBeenCalledTimes(0);
          expect(layers.tiles.children[0]?.alpha).toBe(1);
        });

        // Normal motion: drop tween -> tileReveal audio + dust + AnimationManager wall-clock tile-bounce-* tween
        playSpy.mockClear();
        let normalRevealed = false;
        const animateSpy = spyOn(animManager, "animate");
        await withReducedMotionAsync(false, async () => {
          const known = new Set<string>();
          await renderTiles(
            layers,
            [{ tileId: "countryside_1", centerCoord: { q: 1, r: 0 }, rotation: 0, revealed: true }],
            animManager,
            particleManager,
            world,
            false,
            known,
            undefined,
            () => {
              normalRevealed = true;
            }
          );
          // Wait for index=0 setTimeout(..., 0) to enqueue tile-reveal-* tween
          await new Promise((r) => setTimeout(r, 15));
          expect(animateSpy.mock.calls.some((c) => c[0] === "tile-reveal-countryside_1")).toBe(true);

          // Advance in small frames until drop tween finishes and enqueues wall-clock tile-bounce-*
          for (let step = 0; step < 20; step++) {
            advanceManager(animManager, 50);
            if (animateSpy.mock.calls.some((c) => c[0] === "tile-bounce-countryside_1")) {
              break;
            }
          }
          expect(playSpy).toHaveBeenCalledWith("tileReveal");
          expect(dustSpy).toHaveBeenCalledTimes(1);
          expect(animateSpy.mock.calls.some((c) => c[0] === "tile-bounce-countryside_1")).toBe(true);
          expect(normalRevealed).toBe(false);

          // Complete wall-clock bounce tween (200ms) -> calls onRevealComplete
          advanceManager(animManager, 210);
          expect(normalRevealed).toBe(true);
        });

        animateSpy.mockRestore();
        dustSpy.mockRestore();
      } finally {
        cancelScreenShake(world);
        loadSpy.mockRestore();
        getSpy.mockRestore();
        playSpy.mockRestore();
        particleManager.clear();
        world.destroy({ children: true });
      }
    });
  });

  describe("5C. Golden shield-stamp conquest impact", () => {
    it("diffs shield counts without false-triggering on initial load or scrub-back", () => {
      const hex0 = createCityHexState({ isConquered: true, owner: TEST_PLAYER_0, shieldTokens: [TEST_PLAYER_0] });
      const hex1 = createCityHexState({
        isConquered: true,
        owner: TEST_PLAYER_0,
        shieldTokens: [TEST_PLAYER_0, TEST_PLAYER_1],
      });

      // First render (prevCounts === null): records baseline, zero newly stamped
      const initial = collectNewlyStampedShieldKeys(null, { "5,5": hex0 });
      expect(initial.newlyStampedKeys.size).toBe(0);
      expect(initial.nextCounts.get("5,5")).toBe(1);

      // Appending a second shield stamps index 1 only
      const stamped = collectNewlyStampedShieldKeys(initial.nextCounts, { "5,5": hex1 });
      expect([...stamped.newlyStampedKeys]).toEqual(["5,5:1"]);

      // Scrubbing back to fewer shields triggers zero stamps
      const scrubbed = collectNewlyStampedShieldKeys(stamped.nextCounts, { "5,5": hex0 });
      expect(scrubbed.newlyStampedKeys.size).toBe(0);
    });

    it("stamps newly placed shields via AnimationManager + ConquestStampEffect (12 GPU / 5 SW / 0 RM sparks)", () => {
      const { layers } = createWorldLayers();
      const animManager = new AnimationManager();
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA })];
      const hex = createCityHexState({
        isConquered: true,
        owner: TEST_PLAYER_0,
        shieldTokens: [TEST_PLAYER_0],
      });

      // GPU conquest burst + shield stamp tween
      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(false, () => {
        const conquestSpy = spyOn(particleManager, "conquestBurst");
        renderShieldTokens(layers, { "5,5": hex }, players, {
          animManager,
          particleManager,
          newlyStampedKeys: new Set(["5,5:0"]),
        });

        expect(conquestSpy).toHaveBeenCalledTimes(1);
        const burst = conquestSpy.mock.results[0]?.value as ConquestStampEffect;
        expect(burst.getSparkCount()).toBe(12);

        const token = layers.shields.children[0]?.children[0] as Container;
        expect(token.scale.x).toBeCloseTo(1.55, 2);
        expect(token.position.y).toBe(-14);
        expect(token.alpha).toBeCloseTo(0.2, 2);

        // Advance past 360ms stamp duration -> settles cleanly to exact final pose
        advanceManager(animManager, 400);
        expect(token.scale.x).toBe(1);
        expect(token.position.y).toBe(0);
        expect(token.alpha).toBe(1);

        // Advance past 420ms ring/sparks -> particles clean up cleanly
        advanceParticles(particleManager, 500);
        expect(burst.isAlive()).toBe(false);
        conquestSpy.mockRestore();
      });

      // SwiftShader: 5 golden sparks
      setSoftwareWebGLRendererForTests(true);
      withReducedMotion(false, () => {
        const fx = new ConquestStampEffect(layers.particles, { x: 0, y: 0 });
        expect(fx.getSparkCount()).toBe(5);
        fx.destroy();
      });

      // Reduced motion: token renders immediately at final pose; ConquestStampEffect uses 160ms static fade with 0 sparks
      setSoftwareWebGLRendererForTests(false);
      withReducedMotion(true, () => {
        const conquestSpy = spyOn(particleManager, "conquestBurst");
        renderShieldTokens(layers, { "5,5": hex }, players, {
          animManager,
          particleManager,
          newlyStampedKeys: new Set(["5,5:0"]),
        });

        const token = layers.shields.children[0]?.children[0] as Container;
        expect(token.scale.x).toBe(1);
        expect(token.position.y).toBe(0);
        expect(token.alpha).toBe(1);

        const burst = conquestSpy.mock.results[0]?.value as ConquestStampEffect;
        expect(burst.getSparkCount()).toBe(0);
        expect(burst.update(170)).toBe(false);
        conquestSpy.mockRestore();
      });

      particleManager.clear();
    });
  });

  describe("5D. Day↔Night & Level Up atmospheric shimmer", () => {
    it("RoundBoard does not fire on initial mount, then plays dayNightShift and toggles shimmer/crest pulse on transitions", () => {
      const playSpy = spyOn(audioManager, "playSound");
      const dayCtx = createMockGameContext(
        createMinimalState({ round: 1, totalRounds: 6, timeOfDay: TIME_OF_DAY_DAY }),
        []
      );
      const nightCtx = createMockGameContext(
        createMinimalState({ round: 2, totalRounds: 6, timeOfDay: TIME_OF_DAY_NIGHT }),
        []
      );

      const renderTree = (ctx: typeof dayCtx) => (
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <OverlayProvider>
              <GameContext.Provider value={ctx}>
                <RoundBoard />
              </GameContext.Provider>
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      );

      const dom = mountInDom(renderTree(dayCtx));
      try {
        expect(playSpy).toHaveBeenCalledTimes(0);
        expect(dom.query(".round-board__sky--shifting")).toBeNull();
        expect(dom.query(".round-board__crest--pulse")).toBeNull();

        // Day -> Night transition
        dom.render(renderTree(nightCtx));
        expect(playSpy).toHaveBeenCalledWith("dayNightShift", { isNight: true });
        expect(dom.query(".round-board__sky--shifting")).not.toBeNull();
        expect(dom.query(".round-board__crest--pulse")).not.toBeNull();

        // Night -> Day transition
        dom.render(renderTree(dayCtx));
        expect(playSpy).toHaveBeenCalledWith("dayNightShift", { isNight: false });
      } finally {
        playSpy.mockRestore();
        dom.unmount();
      }
    });

    it("BackgroundAtmosphere crossfades over 320ms on GPU and keeps ambient dust awake through the shift", async () => {
      const harness = createPixiDomHarness();
      let tickerFn: ((t: Ticker) => void) | null = null;
      const fakeTicker = {
        add: (fn: (t: Ticker) => void) => {
          tickerFn = fn;
        },
        remove: () => {
          tickerFn = null;
        },
      } as unknown as Ticker;

      try {
        setSoftwareWebGLRendererForTests(false);
        await withReducedMotionAsync(false, async () => {
          const atmosphere = new BackgroundAtmosphere({ dustCount: 6 });
          atmosphere.initialize(800, 600);
          atmosphere.attach(fakeTicker);

          // Push past idle sleep first
          tickerFn?.({ deltaMS: 400, elapsedMS: 400 } as Ticker);
          const dustLayer = atmosphere.getContainer().getChildByLabel("dust-motes")!;
          const firstSprite = dustLayer.children[0] as Sprite;
          const tintBefore = firstSprite.tint;

          // Trigger Day -> Night crossfade (320ms on GPU)
          atmosphere.setNight(true);
          tickerFn?.({ deltaMS: 160, elapsedMS: 160 } as Ticker);
          expect(atmosphere.getNightBlend()).toBeCloseTo(0.5, 2);
          expect(firstSprite.tint).not.toBe(tintBefore);

          tickerFn?.({ deltaMS: 160, elapsedMS: 160 } as Ticker);
          expect(atmosphere.getNightBlend()).toBe(1);

          atmosphere.detach(fakeTicker);
          atmosphere.destroy();
        });
      } finally {
        await harness.cleanup();
      }
    });

    it("HeroMat celebrates same-player level up with aura, fame shimmer & audio while ignoring spectator switches", () => {
      const playSpy = spyOn(audioManager, "playSound");
      const p0Lv1 = createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, level: 1, fame: 2 });
      const p0Lv2 = createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, level: 2, fame: 5 });
      const p1Lv3 = createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, level: 3, fame: 10 });

      const renderMat = (player: ClientPlayer, isSpectating = false) => {
        const state = createMinimalState({ players: [player] });
        const ctx = createMockGameContext(state, []);
        return (
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>
                <GameContext.Provider value={ctx}>
                  <HeroMat playerOverride={player} isSpectating={isSpectating} />
                </GameContext.Provider>
              </OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      };

      const dom = mountInDom(renderMat(p0Lv1));
      try {
        expect(playSpy).toHaveBeenCalledTimes(0);
        expect(dom.query(".hero-mat__portrait--levelup")).toBeNull();
        expect(dom.query(".hero-mat__fame-bar--celebrate")).toBeNull();

        // Switching displayed player to higher-level opponent MUST NOT false-trigger levelUp
        dom.render(renderMat(p1Lv3, true));
        expect(playSpy).toHaveBeenCalledTimes(0);
        expect(dom.query(".hero-mat__portrait--levelup")).toBeNull();

        // Back to p0 Lv1 then increment to Lv2 -> triggers levelUp celebration
        dom.render(renderMat(p0Lv1));
        dom.render(renderMat(p0Lv2));
        expect(playSpy).toHaveBeenCalledWith("levelUp");
        expect(dom.query(".hero-mat__portrait--levelup")).not.toBeNull();
        expect(dom.query(".hero-mat__fame-bar--celebrate")).not.toBeNull();
      } finally {
        playSpy.mockRestore();
        dom.unmount();
      }
    });

    it("LevelUpRewardSelection plays levelUp with crest shimmer and deduplicates simultaneous triggers via audioManager", () => {
      const synthSpy = spyOn(audioSynth, "triggerSynthSound");

      // Direct dedup test on audioManager: two back-to-back levelUp calls within 400ms fire synth once
      audioManager.resetLevelUpDedupForTests();
      audioManager.playSound("levelUp");
      audioManager.playSound("levelUp");
      expect(synthSpy.mock.calls.filter((c) => c[0] === "levelUp").length).toBe(1);

      // Mount LevelUpRewardSelection -> celebrates victory crest emblem & invokes playSound("levelUp")
      audioManager.resetLevelUpDedupForTests();
      const playSpy = spyOn(audioManager, "playSound");
      const player = createMinimalPlayer({
        id: TEST_PLAYER_0,
        hero: HERO_ARYTHEA,
        level: 2,
        pending: {
          kind: "level_up_reward",
          label: "Level Up",
          options: [],
          levelUpData: {
            level: 2,
            drawnSkills: Object.keys(SKILL_DESCRIPTIONS).slice(0, 2),
            commonPoolSkills: [],
          },
        },
      });
      const state = createMinimalState({ players: [player] });
      const ctx = createMockGameContext(state, []);

      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={ctx}>
            <LevelUpRewardSelection />
          </GameContext.Provider>
        </OverlayProvider>
      );
      try {
        expect(playSpy).toHaveBeenCalledWith("levelUp");
        const emblem = dom.query('[data-testid="piece-picker-emblem"]');
        expect(emblem).not.toBeNull();
        expect(emblem?.classList.contains("piece-picker__emblem--celebrate")).toBe(true);
      } finally {
        playSpy.mockRestore();
        synthSpy.mockRestore();
        dom.unmount();
      }
    });
  });

  describe("5E. OfferView hover, tab crossfade & acquisition feel", () => {
    it("fires throttled cardHover on slot enter and offerAcquire when acquiring a unit", () => {
      const playSpy = spyOn(audioManager, "playSound");
      const sendAction = mock(() => {});
      const onClose = mock(() => {});

      const recruitAction: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_PEASANTS,
          offer_index: 0,
          influence_cost: 4,
        },
      };
      const state = createMinimalState({
        offers: {
          units: [UNIT_PEASANTS, UNIT_FORESTERS],
          advancedActions: [CARD_MARCH],
          spells: [],
          monasteryAdvancedActions: [],
        },
      });
      const ctx = {
        ...createMockGameContext(state, [recruitAction]),
        sendAction,
      };

      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={ctx}>
            <OfferView isVisible onClose={onClose} />
          </GameContext.Provider>
        </OverlayProvider>
      );
      try {
        const slots = dom.queryAll(".offer-view__slot");
        expect(slots.length).toBe(2);

        // Hover first slot -> fires cardHover
        act(() => {
          slots[0]!.dispatchEvent(
            new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event
          );
        });
        expect(playSpy.mock.calls.filter((c) => c[0] === "cardHover").length).toBe(1);

        // Immediate hover on second slot within 55ms -> throttled
        expect(OFFER_HOVER_AUDIO_THROTTLE_MS).toBe(55);
        act(() => {
          slots[1]!.dispatchEvent(
            new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event
          );
        });
        expect(playSpy.mock.calls.filter((c) => c[0] === "cardHover").length).toBe(1);

        // After throttle reset, hovering second slot fires cardHover again
        resetOfferHoverAudioThrottleForTests();
        act(() => {
          slots[1]!.dispatchEvent(
            new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event
          );
        });
        expect(playSpy.mock.calls.filter((c) => c[0] === "cardHover").length).toBe(2);

        // Click acquirable unit button -> fires offerAcquire and dispatches action
        const pickButton = slots[0]!.querySelector("button");
        expect(pickButton).not.toBeNull();
        act(() => {
          pickButton!.click();
        });
        expect(playSpy).toHaveBeenCalledWith("offerAcquire");
        expect(sendAction).toHaveBeenCalledTimes(1);
        expect(onClose).toHaveBeenCalledTimes(1);
      } finally {
        playSpy.mockRestore();
        dom.unmount();
      }
    });

    it("enforces zero backdrop-filter, zero transform on .offer-view__slot, opacity-only row crossfade, and reduced-motion / SwiftShader guards", () => {
      const cssFiles = [
        resolve(CLIENT_SRC, "components/OfferView/OfferView.css"),
        resolve(CLIENT_SRC, "components/RoundBoard/RoundBoard.css"),
        resolve(CLIENT_SRC, "components/HeroMat/HeroMat.css"),
        resolve(CLIENT_SRC, "components/PiecePicker/PiecePicker.css"),
      ];

      for (const filePath of cssFiles) {
        const css = readFileSync(filePath, "utf8");
        expect(css).not.toContain("backdrop-filter");
        expect(css).toContain("@media (prefers-reduced-motion: reduce)");
      }

      const offerCss = readFileSync(resolve(CLIENT_SRC, "components/OfferView/OfferView.css"), "utf8");
      // .offer-view__slot itself must NEVER receive a transform rule (0.00px geometry lock)
      const slotBlocks = offerCss.match(/\.offer-view__slot(?![^{]*\.piece__face)[^{]*\{[^}]*\}/g) ?? [];
      expect(slotBlocks.length).toBeGreaterThan(0);
      for (const block of slotBlocks) {
        expect(block).not.toMatch(/\btransform\s*:/);
      }
      expect(offerCss).toContain("animation: offer-row-fade 160ms ease-out");
      expect(offerCss).toContain("offer-card-sheen");
      expect(offerCss).toContain(':root[data-software-webgl="true"] .offer-view__slot .piece__face::after');
    });

    it("renders dev-only World & Milestone VFX Preview buttons in PlaytestTab and drives RoundBoard, HeroMat & Conquest stamp previews", async () => {
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      audioManager.resetLevelUpDedupForTests();
      const player = createMinimalPlayer({ id: "player_0", level: 1, fame: 0 });
      const state = createMinimalState({ players: [player], timeOfDay: TIME_OF_DAY_DAY });
      const ctx = {
        ...createMockGameContext(state, []),
        launchDevFixture: () => true,
      };

      const dom = mountInDom(
        <GameContext.Provider value={ctx}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <RoundBoard />
              <HeroMat />
              <PlaytestTab />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>,
      );

      try {
        expect(dom.query('[data-testid="playtest-world-vfx-section"]')).not.toBeNull();
        const nightBtn = dom.query(
          `[data-testid="playtest-world-vfx-${DEV_WORLD_VFX_DAY_TO_NIGHT}"]`,
        ) as HTMLButtonElement | null;
        const dayBtn = dom.query(
          `[data-testid="playtest-world-vfx-${DEV_WORLD_VFX_NIGHT_TO_DAY}"]`,
        ) as HTMLButtonElement | null;
        const levelUpBtn = dom.query(
          `[data-testid="playtest-world-vfx-${DEV_WORLD_VFX_LEVEL_UP}"]`,
        ) as HTMLButtonElement | null;

        expect(nightBtn?.disabled).toBe(false);
        await act(async () => {
          nightBtn?.click();
        });
        expect(dom.query(".round-board__sky--shifting")).not.toBeNull();
        expect(dom.query(".round-board__crest--pulse")).not.toBeNull();
        expect(playSpy).toHaveBeenCalledWith("dayNightShift", { isNight: true });

        playSpy.mockClear();
        await act(async () => {
          dayBtn?.click();
        });
        expect(playSpy).toHaveBeenCalledWith("dayNightShift", { isNight: false });

        playSpy.mockClear();
        await act(async () => {
          levelUpBtn?.click();
        });
        expect(dom.query(".hero-mat__portrait--levelup")).not.toBeNull();
        expect(playSpy).toHaveBeenCalledWith("levelUp");

        // Verify temporary Conquest Shield stamp preview adds & stamps cleanly on layers.shields + particles
        const { layers } = createWorldLayers();
        const animManager = new AnimationManager();
        const particleManager = new ParticleManager();
        previewConquestShieldStamp(
          layers,
          { x: 100, y: 120 },
          "player_0",
          [player],
          animManager,
          particleManager,
        );
        expect(layers.shields.getChildByLabel("dev-preview-conquest-shield")).not.toBeNull();
        expect(particleManager.getActiveEffectCount()).toBeGreaterThan(0);
      } finally {
        playSpy.mockRestore();
        dom.unmount();
      }
    });
  });
});
