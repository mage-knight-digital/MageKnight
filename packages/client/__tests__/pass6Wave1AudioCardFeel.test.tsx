import { describe, expect, it, spyOn } from "bun:test";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { act } from "react";
import { Assets, Container, Rectangle, Texture } from "pixi.js";
import {
  CARD_MARCH,
  CARD_RAGE,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MANA_BLACK,
  MANA_BLUE,
  MANA_GOLD,
  MANA_RED,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  type PlayableCard,
} from "@mage-knight/shared";
import { AudioTab } from "../src/components/DebugPanel/AudioTab";
import { SOUND_EVENT_LABELS } from "../src/components/DebugPanel/debugPanelData";
import { ChoicePlates } from "../src/components/ChoicePlates/ChoicePlates";
import { ManaSourceOverlay } from "../src/components/GameBoard/ManaSourceOverlay";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import {
  disposeHandFrameContexts,
  PixiFloatingHand,
} from "../src/components/Hand/PixiFloatingHand";
import {
  LAY_DOWN_DURATION_MS,
  LAY_DOWN_SETTLE_DURATION_MS,
  LAY_DOWN_SETTLE_OVERSHOOT,
  PixiPlayArea,
} from "../src/components/Hand/PixiPlayArea";
import { UnitRow } from "../src/components/Hand/UnitRow";
import { HeroMat } from "../src/components/HeroMat/HeroMat";
import { OfferView } from "../src/components/OfferView/OfferView";
import { TurnActions, TurnSealButton } from "../src/components/TurnActions/TurnActions";
import { resetTallyTickThrottleForTests, TurnTally } from "../src/components/TurnActions/TurnTally";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { useRollingNumber, type RollingNumberState } from "../src/hooks/useRollingNumber";
import type { LegalAction } from "../src/rust/types";
import * as audioManager from "../src/utils/audioManager";
import {
  getAudioSynthDebugState,
  resetAudioSynthForTests,
} from "../src/utils/audioSynth";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import {
  getMaxCombatParticles,
  getMaxWorldParticles,
  getParticleDensityScale,
  MAX_COMBAT_PARTICLES_GPU,
  MAX_COMBAT_PARTICLES_SW,
  MAX_WORLD_PARTICLES_GPU,
  MAX_WORLD_PARTICLES_SW,
  scaleParticleCount,
  shouldUseGlowHalos,
  shouldUseHoverTilt,
} from "../src/utils/juiceCapabilities";
import { canvasPointToViewportPoint } from "../src/utils/pixiCoordinates";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "./helpers/pixiDomHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../src");

interface FakeOscRecord {
  type: OscillatorType;
  startFreq: number | null;
  startedAt: number | null;
  stoppedAt: number | null;
}

interface FakeBufferSourceRecord {
  buffer: AudioBuffer | null;
  playbackRate: number;
  startedAt: number | null;
}

function createFakeAudioContextClass() {
  let instanceCount = 0;
  let createBufferCount = 0;
  let compressorCount = 0;
  const oscillators: FakeOscRecord[] = [];
  const bufferSources: FakeBufferSourceRecord[] = [];
  const gainNodes: Array<{ gain: { value: number } }> = [];

  function makeParam(initial = 0) {
    const param = {
      value: initial,
      setValueAtTime(v: number) {
        param.value = v;
        return param;
      },
      linearRampToValueAtTime() {
        return param;
      },
      exponentialRampToValueAtTime() {
        return param;
      },
    };
    return param;
  }

  class FakeAudioContext {
    sampleRate = 44100;
    currentTime = 1.0;
    state: AudioContextState = "running";
    destination = {};

    constructor() {
      instanceCount += 1;
    }

    resume() {
      this.state = "running";
      return Promise.resolve();
    }

    close() {
      this.state = "closed";
      return Promise.resolve();
    }

    createGain() {
      const node = {
        gain: makeParam(1),
        connect() {
          return node;
        },
        disconnect() {},
      };
      gainNodes.push(node);
      return node;
    }

    createDynamicsCompressor() {
      compressorCount += 1;
      const node = {
        threshold: makeParam(-24),
        ratio: makeParam(12),
        knee: makeParam(30),
        attack: makeParam(0.003),
        release: makeParam(0.25),
        connect() {
          return node;
        },
        disconnect() {},
      };
      return node;
    }

    createBuffer(channels: number, length: number, sampleRate: number) {
      createBufferCount += 1;
      const data = new Float32Array(length);
      return {
        numberOfChannels: channels,
        length,
        sampleRate,
        duration: length / sampleRate,
        getChannelData: () => data,
      } as unknown as AudioBuffer;
    }

    createBiquadFilter() {
      const node = {
        type: "lowpass" as BiquadFilterType,
        frequency: makeParam(350),
        Q: makeParam(1),
        connect() {
          return node;
        },
        disconnect() {},
      };
      return node;
    }

    createOscillator() {
      const record: FakeOscRecord = {
        type: "sine",
        startFreq: null,
        startedAt: null,
        stoppedAt: null,
      };
      oscillators.push(record);
      const freqParam = {
        value: 440,
        setValueAtTime(v: number) {
          freqParam.value = v;
          if (record.startFreq === null) record.startFreq = v;
          return freqParam;
        },
        exponentialRampToValueAtTime() {
          return freqParam;
        },
      };
      const node = {
        get type() {
          return record.type;
        },
        set type(t: OscillatorType) {
          record.type = t;
        },
        frequency: freqParam,
        onended: null as (() => void) | null,
        connect() {
          return node;
        },
        disconnect() {},
        start(when = 0) {
          record.startedAt = when;
        },
        stop(when = 0) {
          record.stoppedAt = when;
        },
      };
      return node;
    }

    createBufferSource() {
      const record: FakeBufferSourceRecord = {
        buffer: null,
        playbackRate: 1,
        startedAt: null,
      };
      bufferSources.push(record);
      const rateParam = {
        get value() {
          return record.playbackRate;
        },
        set value(v: number) {
          record.playbackRate = v;
        },
      };
      const node = {
        get buffer() {
          return record.buffer;
        },
        set buffer(b: AudioBuffer | null) {
          record.buffer = b;
        },
        playbackRate: rateParam,
        onended: null as (() => void) | null,
        connect() {
          return node;
        },
        disconnect() {},
        start(when = 0) {
          record.startedAt = when;
        },
        stop() {},
      };
      return node;
    }

    decodeAudioData() {
      const fakeDecoded = {
        numberOfChannels: 1,
        length: 4410,
        sampleRate: 44100,
        duration: 0.1,
        getChannelData: () => new Float32Array(4410),
      } as unknown as AudioBuffer;
      return Promise.resolve(fakeDecoded);
    }
  }

  return {
    FakeAudioContext,
    getStats: () => ({
      instanceCount,
      createBufferCount,
      compressorCount,
      oscillators,
      bufferSources,
      gainNodes,
    }),
  };
}

function withReducedMotion(enabled: boolean, fn: () => void): void {
  const prevWindow = globalThis.window;
  const targetWindow = (prevWindow ?? {}) as Window & { matchMedia?: typeof window.matchMedia };
  const prevMatchMedia = targetWindow.matchMedia;
  targetWindow.matchMedia = ((query: string) =>
    ({
      matches: enabled && query.includes("prefers-reduced-motion"),
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList);
  if (!prevWindow) {
    Object.defineProperty(globalThis, "window", { value: targetWindow, configurable: true });
  }
  try {
    fn();
  } finally {
    if (!prevWindow) {
      Reflect.deleteProperty(globalThis, "window");
    } else {
      targetWindow.matchMedia = prevMatchMedia;
    }
  }
}

function collectCssFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const stat = statSync(full);
    if (stat.isDirectory()) {
      out.push(...collectCssFiles(full));
    } else if (entry.endsWith(".css")) {
      out.push(full);
    }
  }
  return out;
}

describe("Pass 6 Wave 1: Procedural Tabletop Audio, Card Feel, Rolling Tallies & CTA Micro-Feedback", () => {
  describe("1. Shared juiceCapabilities helper", () => {
    it("scales particle density, glow halos, hover tilt, and caps across GPU, SwiftShader, and reduced-motion", () => {
      try {
        setSoftwareWebGLRendererForTests(false);
        withReducedMotion(false, () => {
          expect(getParticleDensityScale()).toBe(1.0);
          expect(scaleParticleCount(10)).toBe(10);
          expect(shouldUseGlowHalos()).toBe(true);
          expect(shouldUseHoverTilt()).toBe(true);
          expect(getMaxWorldParticles()).toBe(MAX_WORLD_PARTICLES_GPU);
          expect(getMaxCombatParticles()).toBe(MAX_COMBAT_PARTICLES_GPU);
          expect(MAX_WORLD_PARTICLES_GPU).toBe(180);
          expect(MAX_WORLD_PARTICLES_SW).toBe(64);
          expect(MAX_COMBAT_PARTICLES_GPU).toBe(120);
          expect(MAX_COMBAT_PARTICLES_SW).toBe(48);
        });

        setSoftwareWebGLRendererForTests(true);
        withReducedMotion(false, () => {
          expect(getParticleDensityScale()).toBe(0.4);
          expect(scaleParticleCount(10)).toBe(4);
          expect(scaleParticleCount(4)).toBe(3);
          expect(shouldUseGlowHalos()).toBe(false);
          expect(shouldUseHoverTilt()).toBe(false);
          expect(getMaxWorldParticles()).toBe(MAX_WORLD_PARTICLES_SW);
          expect(getMaxCombatParticles()).toBe(MAX_COMBAT_PARTICLES_SW);
        });

        setSoftwareWebGLRendererForTests(false);
        withReducedMotion(true, () => {
          expect(getParticleDensityScale()).toBe(0);
          expect(scaleParticleCount(20)).toBe(0);
          expect(shouldUseGlowHalos()).toBe(false);
          expect(shouldUseHoverTilt()).toBe(false);
        });
      } finally {
        setSoftwareWebGLRendererForTests(null);
      }
    });
  });

  describe("2. Procedural Web Audio foley synth, WAV polyphony, mute/volume & AudioTab", () => {
    it("synthesizes all 23 procedural cues via one lazy AudioContext + one pre-baked noise buffer and honors mute/volume", async () => {
      const prevAudioContext = Reflect.get(globalThis, "AudioContext");
      const prevFetch = globalThis.fetch;
      const { FakeAudioContext, getStats } = createFakeAudioContextClass();

      resetAudioSynthForTests();
      audioManager.resetAllSoundAssignments();
      audioManager.setMuted(false);
      audioManager.setMasterVolume(1.0);
      Reflect.set(globalThis, "AudioContext", FakeAudioContext);

      try {
        // Trigger every procedural synth event once
        const synthEvents = audioManager.getSynthSoundEvents();
        expect(synthEvents).toHaveLength(30);
        for (const event of synthEvents) {
          audioManager.playSound(event);
        }

        const statsAfterAll = getStats();
        expect(statsAfterAll.instanceCount).toBe(1);
        expect(statsAfterAll.compressorCount).toBe(1);
        // Single pre-baked 1.0s white-noise buffer reused across ALL noise bursts!
        expect(statsAfterAll.createBufferCount).toBe(1);
        expect(statsAfterAll.oscillators.length).toBeGreaterThanOrEqual(35);
        expect(statsAfterAll.bufferSources.length).toBeGreaterThanOrEqual(10);

        const debugState = getAudioSynthDebugState();
        expect(debugState.hasContext).toBe(true);
        expect(debugState.hasNoiseBuffer).toBe(true);
        expect(debugState.hasCompressor).toBe(true);
        expect(debugState.masterGainValue).toBe(1.0);

        // Mana color pitch offsets: Gold (+18%) is audibly higher than Black (-22%)
        audioManager.resetManaInfuseDedupForTests();
        const oscBeforeMana = statsAfterAll.oscillators.length;
        audioManager.playSound("manaInfuse", { manaColor: MANA_GOLD });
        const goldFreq = statsAfterAll.oscillators[oscBeforeMana]!.startFreq!;
        audioManager.resetManaInfuseDedupForTests();
        const oscBeforeBlack = statsAfterAll.oscillators.length;
        audioManager.playSound("manaInfuse", { manaColor: MANA_BLACK });
        const blackFreq = statsAfterAll.oscillators[oscBeforeBlack]!.startFreq!;
        expect(goldFreq).toBeGreaterThan(blackFreq * 1.25);

        // Day->Night (dusk: 2 oscs) vs Night->Day (dawn: 3 oscs)
        const beforeDusk = statsAfterAll.oscillators.length;
        audioManager.playSound("dayNightShift", { isNight: true });
        expect(statsAfterAll.oscillators.length - beforeDusk).toBe(2);
        const beforeDawn = statsAfterAll.oscillators.length;
        audioManager.playSound("dayNightShift", { isNight: false });
        expect(statsAfterAll.oscillators.length - beforeDawn).toBe(3);

        // Upgraded WAV decoding -> overlapping AudioBufferSourceNodes with ±4% pitch jitter
        globalThis.fetch = (async () =>
          ({
            ok: true,
            arrayBuffer: async () => new ArrayBuffer(32),
          }) as unknown as Response) as unknown as typeof fetch;

        audioManager.preloadSounds();
        await new Promise((resolve) => setTimeout(resolve, 0));

        const beforeWavSources = statsAfterAll.bufferSources.length;
        audioManager.playSound("cardPlay");
        audioManager.playSound("cardPlay");
        expect(statsAfterAll.bufferSources.length - beforeWavSources).toBe(2);
        for (let i = beforeWavSources; i < statsAfterAll.bufferSources.length; i++) {
          const rate = statsAfterAll.bufferSources[i]!.playbackRate;
          expect(rate).toBeGreaterThanOrEqual(0.96);
          expect(rate).toBeLessThanOrEqual(1.04);
        }

        // Mute silences both WAV and synth voices
        const oscBeforeMute = statsAfterAll.oscillators.length;
        const srcBeforeMute = statsAfterAll.bufferSources.length;
        audioManager.setMuted(true);
        expect(getAudioSynthDebugState().masterGainValue).toBe(0);
        audioManager.playSound("turnSeal");
        audioManager.playSound("cardPlay");
        expect(statsAfterAll.oscillators.length).toBe(oscBeforeMute);
        expect(statsAfterAll.bufferSources.length).toBe(srcBeforeMute);

        // Master volume 0 silences both WAV and synth voices even when unmuted
        audioManager.setMuted(false);
        audioManager.setMasterVolume(0);
        expect(getAudioSynthDebugState().masterGainValue).toBe(0);
        audioManager.playSound("combatHitFire");
        audioManager.playSound("cardHover");
        expect(statsAfterAll.oscillators.length).toBe(oscBeforeMute);
        expect(statsAfterAll.bufferSources.length).toBe(srcBeforeMute);

        // Reduced motion must NOT silence audio
        audioManager.setMasterVolume(0.75);
        expect(getAudioSynthDebugState().masterGainValue).toBe(0.75);
        withReducedMotion(true, () => {
          const oscBeforeRm = statsAfterAll.oscillators.length;
          audioManager.playSound("turnSeal");
          expect(statsAfterAll.oscillators.length).toBeGreaterThan(oscBeforeRm);
        });
      } finally {
        globalThis.fetch = prevFetch;
        Reflect.set(globalThis, "AudioContext", prevAudioContext);
        resetAudioSynthForTests();
        audioManager.setMuted(false);
        audioManager.setMasterVolume(1.0);
      }
    });

    it("only assigns WAV files listed in e2e/assets-manifest.json to default sound events", () => {
      audioManager.resetAllSoundAssignments();
      const manifestPath = resolve(import.meta.dir, "../../../e2e/assets-manifest.json");
      const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as {
        files: Array<{ path: string }>;
      };
      const manifestedPaths = new Set(manifest.files.map((entry) => entry.path));
      const soundSrcById = new Map(
        audioManager.AVAILABLE_SOUNDS.map((sound) => [sound.id, sound.src])
      );

      for (const event of audioManager.getSoundEvents()) {
        const assignment = audioManager.getSoundAssignment(event);
        for (const soundId of assignment.soundIds) {
          const src = soundSrcById.get(soundId);
          expect(src).toBeDefined();
          const relativeAssetPath = src!.replace(/^\/?assets\//, "");
          expect(manifestedPaths.has(relativeAssetPath)).toBe(true);
        }
      }
    });

    it("gracefully no-ops without AudioContext and exposes every SoundEvent in AudioTab with readable labels", () => {
      const prevAudioContext = Reflect.get(globalThis, "AudioContext");
      const prevWebkit = Reflect.get(globalThis, "webkitAudioContext");
      resetAudioSynthForTests();
      Reflect.set(globalThis, "AudioContext", undefined);
      Reflect.set(globalThis, "webkitAudioContext", undefined);

      try {
        const allEvents = audioManager.getSoundEvents();
        expect(allEvents).toHaveLength(33);
        for (const event of allEvents) {
          expect(SOUND_EVENT_LABELS[event]).toBeTruthy();
          expect(() => audioManager.playSound(event)).not.toThrow();
        }

        const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
        const dom = mountInDom(<AudioTab />);
        try {
          for (const event of allEvents) {
            const btn = dom.query(`[data-testid="audio-test-${event}"]`) as HTMLButtonElement | null;
            expect(btn).not.toBeNull();
          }
          act(() => {
            (dom.query('[data-testid="audio-test-manaInfuse"]') as HTMLButtonElement | null)?.click();
            (dom.query('[data-testid="audio-test-turnSeal"]') as HTMLButtonElement | null)?.click();
          });
          expect(playSpy.mock.calls.map(([ev]) => ev)).toEqual(["manaInfuse", "turnSeal"]);
        } finally {
          playSpy.mockRestore();
          dom.unmount();
        }
      } finally {
        Reflect.set(globalThis, "AudioContext", prevAudioContext);
        Reflect.set(globalThis, "webkitAudioContext", prevWebkit);
        resetAudioSynthForTests();
      }
    });
  });

  describe("3. useRollingNumber, TurnTally, HeroMat & ManaSourceOverlay", () => {
    it("interpolates multi-step values via rAF without redundant renders, and snaps instantaneously under reduced-motion or resetKey", () => {
      let latest: RollingNumberState = { value: 0, direction: "idle", pulseKey: 0 };
      let renderCount = 0;
      const ticks: Array<"up" | "down"> = [];

      function Probe({
        target,
        resetKey,
      }: {
        readonly target: number;
        readonly resetKey?: string;
      }) {
        renderCount += 1;
        latest = useRollingNumber(target, {
          durationMs: 200,
          resetKey,
          onTick: (dir) => ticks.push(dir),
        });
        return <span data-testid="rolled">{latest.value}</span>;
      }

      const dom = mountInDom(<Probe target={0} resetKey="p0" />);
      const rafCallbacks: FrameRequestCallback[] = [];
      const prevRaf = dom.happyWindow.requestAnimationFrame;
      const prevCancel = dom.happyWindow.cancelAnimationFrame;
      const origGlobalRaf = globalThis.window?.requestAnimationFrame;
      const origGlobalCancel = globalThis.window?.cancelAnimationFrame;

      const stubRaf = (cb: FrameRequestCallback) => {
        rafCallbacks.push(cb);
        return rafCallbacks.length;
      };
      const stubCancel = () => {};

      dom.happyWindow.requestAnimationFrame =
        stubRaf as unknown as typeof dom.happyWindow.requestAnimationFrame;
      dom.happyWindow.cancelAnimationFrame =
        stubCancel as unknown as typeof dom.happyWindow.cancelAnimationFrame;
      if (globalThis.window) {
        globalThis.window.requestAnimationFrame = stubRaf;
        globalThis.window.cancelAnimationFrame = stubCancel;
      }

      try {
        expect(latest).toEqual({ value: 0, direction: "idle", pulseKey: 0 });
        renderCount = 0;

        // Multi-step roll: 0 -> 5
        dom.render(<Probe target={5} resetKey="p0" />);
        expect(latest.direction).toBe("up");
        expect(latest.pulseKey).toBe(1);
        expect(rafCallbacks.length).toBe(1);

        // Step frames: redundant frames that round to the same integer do NOT trigger re-renders
        const rendersBeforeFrames = renderCount;
        act(() => {
          rafCallbacks.shift()?.(0); // progress 0 -> value 0 (no state change!)
          rafCallbacks.shift()?.(1); // still rounds to 0 (no state change!)
        });
        expect(renderCount).toBe(rendersBeforeFrames);

        act(() => {
          rafCallbacks.shift()?.(50); // progress 0.25 -> eased ~0.578 -> rounds to 3
        });
        expect(latest.value).toBe(3);

        act(() => {
          rafCallbacks.shift()?.(200); // complete -> 5
        });
        expect(latest.value).toBe(5);
        expect(ticks.length).toBeGreaterThanOrEqual(2);
        expect(ticks.every((d) => d === "up")).toBe(true);

        // Reset key swap (spectator switch) snaps cleanly with idle direction and zero ticks
        const ticksBeforeReset = ticks.length;
        dom.render(<Probe target={18} resetKey="p1" />);
        expect(latest).toEqual({ value: 18, direction: "idle", pulseKey: 0 });
        expect(ticks.length).toBe(ticksBeforeReset);

        // Reduced motion snaps instantaneously with ZERO rAF callbacks scheduled
        rafCallbacks.length = 0;
        withReducedMotion(true, () => {
          dom.render(<Probe target={30} resetKey="p1" />);
        });
        expect(latest.value).toBe(30);
        expect(latest.direction).toBe("up");
        expect(rafCallbacks.length).toBe(0);
      } finally {
        dom.happyWindow.requestAnimationFrame = prevRaf;
        dom.happyWindow.cancelAnimationFrame = prevCancel;
        if (globalThis.window && origGlobalRaf) {
          globalThis.window.requestAnimationFrame = origGlobalRaf;
        }
        if (globalThis.window && origGlobalCancel) {
          globalThis.window.cancelAnimationFrame = origGlobalCancel;
        }
        dom.unmount();
      }
    });

    it("wires TurnTally up/down pulse classes + tallyTick audio, HeroMat Fame/Rep rolls + crystal manaInfuse, and ManaSourceOverlay dice audio", () => {
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      resetTallyTickThrottleForTests();

      // 1. TurnTally up/down pulses + tallyTick
      const basePlayer = createMinimalPlayer({ movePoints: 0, influencePoints: 0 });
      const tallyDom = mountInDom(<TurnTally player={basePlayer} combat={null} />);
      try {
        withReducedMotion(true, () => {
          tallyDom.render(<TurnTally player={{ ...basePlayer, movePoints: 4 }} combat={null} />);
        });
        const pointsUp = tallyDom.query(".turn-tally__points--up");
        expect(pointsUp).not.toBeNull();
        expect(pointsUp?.textContent).toBe("4");
        expect(playSpy.mock.calls.some(([ev]) => ev === "tallyTick")).toBe(true);

        playSpy.mockClear();
        withReducedMotion(true, () => {
          tallyDom.render(<TurnTally player={{ ...basePlayer, movePoints: 2 }} combat={null} />);
        });
        expect(tallyDom.query(".turn-tally__points--down")?.textContent).toBe("2");
        expect(playSpy.mock.calls.some(([ev]) => ev === "tallyTick")).toBe(false);
      } finally {
        tallyDom.unmount();
      }

      // 2. HeroMat Fame/Rep roll classes, spectator switch guard, and crystal spend manaInfuse
      playSpy.mockClear();
      const renderMat = (player: ReturnType<typeof createMinimalPlayer>) => (
        <GameContext.Provider value={createMockGameContext(createMinimalState({ players: [player] }), [])}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <HeroMat />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      const heroPlayer = createMinimalPlayer({
        id: "player_0",
        hero: HERO_ARYTHEA,
        fame: 2,
        reputation: 0,
        crystals: { red: 1, blue: 0, green: 0, white: 0 },
      });
      const matDom = mountInDom(renderMat(heroPlayer));
      try {
        withReducedMotion(true, () => {
          matDom.render(
            renderMat({
              ...heroPlayer,
              fame: 7,
              reputation: 2,
              crystals: { red: 0, blue: 0, green: 0, white: 0 },
            }),
          );
        });
        expect(matDom.query(".hero-mat__fame-value--up")?.textContent).toBe("7");
        expect(matDom.query(".hero-mat__rep-value--up")?.textContent).toBe("+2");
        expect(
          playSpy.mock.calls.some(
            ([ev, opts]) => ev === "manaInfuse" && opts?.manaColor === MANA_RED,
          ),
        ).toBe(true);

        // Switching to a different player resets without flashing
        playSpy.mockClear();
        matDom.render(
          renderMat(
            createMinimalPlayer({
              id: "player_1",
              hero: HERO_TOVAK,
              fame: 15,
              reputation: -3,
              crystals: { red: 0, blue: 0, green: 0, white: 0 },
            }),
          ),
        );
        expect(matDom.query(".hero-mat__fame-value--up")).toBeNull();
        expect(matDom.query(".hero-mat__rep-value--down")).toBeNull();
        expect(playSpy.mock.calls.some(([ev]) => ev === "manaInfuse")).toBe(false);
      } finally {
        matDom.unmount();
      }

      // 3. ManaSourceOverlay reroll & take audio
      playSpy.mockClear();
      const initialSourceState = createMinimalState({
        source: {
          dice: [
            { id: "d0", color: MANA_RED, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d1", color: MANA_BLUE, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const renderSource = (st: typeof initialSourceState) => (
        <GameContext.Provider value={createMockGameContext(st, [])}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <ManaSourceOverlay />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      const sourceDom = mountInDom(renderSource(initialSourceState));
      try {
        sourceDom.render(
          renderSource({
            ...initialSourceState,
            source: {
              dice: [
                { id: "d0", color: MANA_GOLD, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
                { id: "d1", color: MANA_BLUE, isDepleted: false, takenByPlayerId: "player_0", isStolenByTactic: false },
              ],
            },
          }),
        );
        expect(playSpy.mock.calls.some(([ev]) => ev === "manaDiceRoll")).toBe(true);
        expect(
          playSpy.mock.calls.some(
            ([ev, opts]) => ev === "manaInfuse" && opts?.manaColor === MANA_BLUE,
          ),
        ).toBe(true);
      } finally {
        sourceDom.unmount();
        playSpy.mockRestore();
      }
    });
  });

  describe("4. PixiFloatingHand scrub audio, stage/cancel audio, micro-tilt & sheen; PixiPlayArea settle & mana infusion", () => {
    it("fires cardHover on horizontal fan scrub (throttled >= 45ms), applies GPU hover sheen + micro-tilt, and fires cardStage/cardCancel", async () => {
      const harness = createPixiDomHarness({ width: 1280, height: 800 });
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      const loadSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
      const { app, overlayLayer } = createMockPixiApp(1280, 800);
      const canvasRect = { left: 0, top: 0, width: 1280, height: 800 };
      app.canvas.getBoundingClientRect = () =>
        ({
          ...canvasRect,
          right: canvasRect.width,
          bottom: canvasRect.height,
          x: 0,
          y: 0,
          toJSON: () => ({}),
        }) as DOMRect;

      const origFetch = globalThis.fetch;
      globalThis.fetch = (async () =>
        ({
          json: async () => ({
            sheets: {
              basic_actions: {
                file: "atlas/cards/basic_actions.jpg",
                width: 4000,
                height: 2800,
                cols: 4,
                rows: 2,
                cardWidth: 1000,
                cardHeight: 1400,
              },
            },
            cards: {
              basic_actions: {
                [CARD_MARCH]: { row: 0, col: 0 },
                [CARD_RAGE]: { row: 0, col: 1 },
              },
              advanced_actions: {},
              spells: {},
              artifacts: {},
              wound: {},
            },
            units: { regular: {}, elite: {} },
            tactics: {},
            crystals: {},
          }),
        }) as unknown as Response) as unknown as typeof fetch;

      const prevElement = Reflect.get(globalThis, "Element");
      Reflect.set(globalThis, "Element", harness.dom.Element);
      const origNow = performance.now.bind(performance);
      let fakeNow = 1000;
      performance.now = () => fakeNow;

      const hand = [CARD_MARCH, CARD_RAGE, CARD_MARCH];
      const playable = new Map<number, PlayableCard>(
        hand.map((cardId, idx) => [
          idx,
          {
            cardId,
            name: cardId,
            canPlayBasic: true,
            canPlayPowered: false,
            basicEffectDescription: "",
            poweredEffectDescription: "",
            isSpell: false,
            canPlaySideways: false,
            sidewaysOptions: [],
          },
        ]),
      );

      const renderHand = (selectedIndex: number | null) =>
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <OverlayProvider>
                <CardInteractionProvider>
                  <PixiFloatingHand
                    hand={hand}
                    playableCards={playable}
                    selectedIndex={selectedIndex}
                    onCardClick={() => {}}
                    viewMode="ready"
                    isActive
                    epoch={1}
                  />
                </CardInteractionProvider>
              </OverlayProvider>
            </PixiTestBinder>
          </PixiAppProvider>,
        );

      try {
        resetAtlasCache();
        disposeAllTextures();
        disposeHandFrameContexts();
        setSoftwareWebGLRendererForTests(false);
        await loadAtlas();

        await act(async () => {
          renderHand(null);
        });
        await act(async () => {
          await Promise.resolve();
          await Promise.resolve();
        });

        const handContainer = overlayLayer.getChildByLabel("floating-hand") as Container;
        expect(handContainer.children).toHaveLength(3);
        // Capture container references before hover z-sorting reorders handContainer.children
        const cardSlots = [...handContainer.children] as Container[];

        const cardPoint = (idx: number, offsetXRatio = 0.5) => {
          const slot = cardSlots[idx]!;
          const sprite = slot.children[1]!;
          const pt = slot.toGlobal({ x: sprite.width * offsetXRatio, y: sprite.height * 0.5 });
          return canvasPointToViewportPoint(canvasRect, app.screen, pt.x, pt.y);
        };

        playSpy.mockClear();
        const pt0 = cardPoint(0);
        await act(async () => {
          harness.dom.document.dispatchEvent(
            new harness.dom.MouseEvent("mousemove", { bubbles: true, clientX: pt0.x, clientY: pt0.y }),
          );
        });
        // Hover card 0 -> fires cardHover and attaches cached specular sheen on GPU
        expect(playSpy.mock.calls.filter(([ev]) => ev === "cardHover")).toHaveLength(1);
        expect(cardSlots[0]!.getChildByLabel("card-hover-sheen")).not.toBeNull();

        // Scrub immediately to card 1 within 10ms -> throttled (no duplicate hover sound)
        fakeNow += 10;
        const pt1 = cardPoint(1);
        await act(async () => {
          harness.dom.document.dispatchEvent(
            new harness.dom.MouseEvent("mousemove", { bubbles: true, clientX: pt1.x, clientY: pt1.y }),
          );
        });
        expect(playSpy.mock.calls.filter(([ev]) => ev === "cardHover")).toHaveLength(1);

        // Scrub to card 2 after 50ms -> fires cardHover even though hoveredIndex was non-null!
        fakeNow += 50;
        const pt2 = cardPoint(2);
        await act(async () => {
          harness.dom.document.dispatchEvent(
            new harness.dom.MouseEvent("mousemove", { bubbles: true, clientX: pt2.x, clientY: pt2.y }),
          );
        });
        expect(playSpy.mock.calls.filter(([ev]) => ev === "cardHover")).toHaveLength(2);

        // Advance ticker so card 2 finishes hover-in tween, then move pointer across its face:
        // hovered cards stay rock-steady upright (0 rad) for crisp text readability (no 2D hover wobble).
        for (let step = 1; step <= 6; step++) {
          fakeNow += 40;
          app.ticker.update(fakeNow);
        }
        const settledHoverRotation = cardSlots[2]!.rotation;
        const pt2Right = cardPoint(2, 0.9);
        await act(async () => {
          harness.dom.document.dispatchEvent(
            new harness.dom.MouseEvent("mousemove", {
              bubbles: true,
              clientX: pt2Right.x,
              clientY: pt2Right.y,
            }),
          );
        });
        expect(cardSlots[2]!.rotation).toBe(settledHoverRotation);

        // Click to stage card 0 -> fires cardStage with subtle momentum lean mid-flight, landing upright at 0 rad
        playSpy.mockClear();
        await act(async () => {
          harness.host.querySelector<HTMLButtonElement>('[data-card-index="0"]')?.click();
        });
        expect(playSpy.mock.calls.filter(([ev]) => ev === "cardStage")).toHaveLength(1);
        // Advance ~80ms into the 300ms lift flight -> leans subtly into horizontal travel
        fakeNow += 16;
        app.ticker.update(fakeNow);
        fakeNow += 64;
        app.ticker.update(fakeNow);
        const midFlightLean = Math.abs(cardSlots[0]!.rotation);
        expect(midFlightLean).toBeGreaterThan(0);
        expect(midFlightLean).toBeLessThanOrEqual(0.08);
        // Finish flight -> lands cleanly upright at 0 rad
        for (let step = 1; step <= 10; step++) {
          fakeNow += 40;
          app.ticker.update(fakeNow);
        }
        expect(cardSlots[0]!.rotation).toBe(0);

        await act(async () => {
          renderHand(0);
        });
        playSpy.mockClear();
        await act(async () => {
          renderHand(null);
        });
        expect(playSpy.mock.calls.filter(([ev]) => ev === "cardCancel")).toHaveLength(1);
      } finally {
        performance.now = origNow;
        Reflect.set(globalThis, "Element", prevElement);
        globalThis.fetch = origFetch;
        playSpy.mockRestore();
        loadSpy.mockRestore();
        setSoftwareWebGLRendererForTests(null);
        disposeHandFrameContexts();
        disposeAllTextures();
        resetAtlasCache();
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });

    it("runs PixiPlayArea two-stage settle overshoot and powered mana-spark Bezier arc + infusion burst on sibling fxLayer", async () => {
      expect(LAY_DOWN_DURATION_MS).toBe(320);
      expect(LAY_DOWN_SETTLE_DURATION_MS).toBe(110);
      expect(LAY_DOWN_SETTLE_OVERSHOOT).toBe(1.045);

      const harness = createPixiDomHarness({ width: 1280, height: 800 });
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      const animateSpy = spyOn(AnimationManager.prototype, "animate");
      const { app, overlayLayer } = createMockPixiApp(1280, 800);

      const sheetFile = "atlas/cards/basic_actions.jpg";
      const sheetUrl = `/assets/${sheetFile}`;
      const origFetch = globalThis.fetch;
      globalThis.fetch = (async () =>
        ({
          json: async () => ({
            sheets: {
              basic_actions: {
                file: sheetFile,
                width: 4000,
                height: 2800,
                cols: 4,
                rows: 2,
                cardWidth: 1000,
                cardHeight: 1400,
              },
            },
            cards: {
              basic_actions: { [CARD_MARCH]: { row: 0, col: 0 } },
              advanced_actions: {},
              spells: {},
              artifacts: {},
              wound: {},
            },
            units: { regular: {}, elite: {} },
            tactics: {},
            crystals: {},
          }),
        }) as unknown as Response) as unknown as typeof fetch;

      const sheetTexture = new Texture({
        source: Texture.WHITE.source,
        frame: new Rectangle(0, 0, 4000, 2800),
      });
      Assets.cache.set(sheetUrl, sheetTexture);

      try {
        resetAtlasCache();
        disposeAllTextures();
        setSoftwareWebGLRendererForTests(false);
        await loadAtlas();

        // Initial empty mount
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiPlayArea cards={[]} viewMode="ready" isVisible />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        animateSpy.mockClear();
        playSpy.mockClear();

        // Play a powered card -> fires manaInfuse + spawns Bezier arc on sibling play-area-fx layer
        const cardKey = `${CARD_MARCH}-0`;
        act(() => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiPlayArea
                  cards={[
                    {
                      key: cardKey,
                      cardId: CARD_MARCH,
                      isSideways: false,
                      isPowered: true,
                      manaColor: MANA_RED,
                    },
                  ]}
                  viewMode="ready"
                  isVisible
                />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        expect(
          playSpy.mock.calls.some(
            ([ev, opts]) => ev === "manaInfuse" && opts?.manaColor === MANA_RED,
          ),
        ).toBe(true);

        const playAreaRoot = overlayLayer.getChildByLabel("play-area") as Container;
        const fxRoot = overlayLayer.getChildByLabel("play-area-fx") as Container;
        expect(playAreaRoot.children).toHaveLength(1);
        expect(fxRoot.children.some((c) => c.label === `mana-spark-arc-${cardKey}`)).toBe(true);

        // Advance ticker past 320ms flight + 260ms arc + 110ms settle + 280ms burst
        const start = performance.now();
        for (let step = 1; step <= 12; step++) {
          app.ticker.update(start + step * 70);
        }

        const tweenIds = animateSpy.mock.calls.map(([id]) => id);
        expect(tweenIds).toContain(`played-${cardKey}`);
        expect(tweenIds).toContain(`played-settle-${cardKey}`);
        expect(tweenIds).toContain(`mana-arc-${cardKey}`);
        expect(tweenIds).toContain(`mana-burst-${cardKey}`);

        // After all VFX complete, sibling fxLayer is 100% clean (zero leaked Graphics nodes)
        expect(fxRoot.children).toHaveLength(0);
      } finally {
        globalThis.fetch = origFetch;
        Assets.cache.remove(sheetUrl);
        sheetTexture.destroy(false);
        playSpy.mockRestore();
        animateSpy.mockRestore();
        setSoftwareWebGLRendererForTests(null);
        disposeAllTextures();
        resetAtlasCache();
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });
  });

  describe("5. CTA audio wiring & CSS GPU/reduced-motion/OfferView geometry invariants", () => {
    it("wires turnSeal, uiUndo (button + Ctrl+Z), and uiClick across TurnActions, ChoicePlates, UnitRow, and OfferView", () => {
      const playSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      try {
        // TurnSealButton -> turnSeal
        const dispatched: LegalAction[] = [];
        const sealDom = mountInDom(
          <TurnSealButton
            sealState={{ label: "End Turn", title: "End your turn", disabled: false, action: "EndTurn" }}
            epoch={1}
            onDispatch={(a) => dispatched.push(a)}
          />,
        );
        try {
          act(() => (sealDom.query('[data-testid="end-turn-btn"]') as HTMLButtonElement)?.click());
          expect(playSpy.mock.calls.map(([ev]) => ev)).toEqual(["turnSeal"]);
          expect(dispatched).toEqual(["EndTurn"]);
        } finally {
          sealDom.unmount();
        }

        // TurnActions Undo button + Ctrl+Z -> uiUndo, DeclareRest -> uiClick
        playSpy.mockClear();
        const player = createMinimalPlayer({ selectedTactic: "early_bird" });
        const state = createMinimalState({ players: [player] });
        const turnDom = mountInDom(
          <GameContext.Provider
            value={createMockGameContext(state, ["Undo", "DeclareRest", "EndTurn"])}
          >
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <TurnActions />
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>,
        );
        try {
          act(() => (turnDom.query('[data-testid="undo-btn"]') as HTMLButtonElement)?.click());
          act(() => (turnDom.query('[data-testid="declare-rest-btn"]') as HTMLButtonElement)?.click());
          act(() => {
            turnDom.happyWindow.dispatchEvent(
              new turnDom.happyWindow.KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true }),
            );
          });
          expect(playSpy.mock.calls.map(([ev]) => ev)).toEqual(["uiUndo", "uiClick", "uiUndo"]);
        } finally {
          turnDom.unmount();
        }

        // ChoicePlates -> uiClick / uiUndo
        playSpy.mockClear();
        const choiceDom = mountInDom(
          <ChoicePlates
            question="Pick one"
            plates={[{ id: "0", text: "Gain 2 Move" }]}
            onSelect={() => {}}
            onUndo={() => {}}
          />,
        );
        try {
          act(() => (choiceDom.query(".choice-plates__plate") as HTMLButtonElement)?.click());
          act(() => (choiceDom.query(".choice-plates__undo") as HTMLButtonElement)?.click());
          expect(playSpy.mock.calls.map(([ev]) => ev)).toEqual(["uiClick", "uiUndo"]);
        } finally {
          choiceDom.unmount();
        }

        // UnitRow toggle -> uiClick
        playSpy.mockClear();
        const unitActivations = new Map([
          [
            "u0",
            [
              {
                unitInstanceId: "u0",
                abilityIndex: 0,
                action: { ActivateUnit: { unit_instance_id: "u0", ability_index: 0 } } as LegalAction,
                label: "Move 2",
              },
            ],
          ],
        ]);
        const unitDom = mountInDom(
          <UnitRow
            units={[
              {
                instanceId: "u0",
                unitId: UNIT_PEASANTS,
                level: 1,
                state: UNIT_STATE_READY,
                wounded: false,
                woundCount: 0,
              },
            ]}
            commandTokens={1}
            viewMode="ready"
            activations={unitActivations}
            openUnitId={null}
            onOpenChange={() => {}}
          />,
        );
        try {
          act(() => (unitDom.query(".unit-row__unit--ready") as HTMLButtonElement)?.click());
          expect(playSpy.mock.calls.map(([ev]) => ev)).toEqual(["uiClick"]);
        } finally {
          unitDom.unmount();
        }

        // OfferView tab + close -> uiClick
        playSpy.mockClear();
        const offerDom = mountInDom(
          <OverlayProvider>
            <GameContext.Provider value={createMockGameContext(state, [])}>
              <OfferView isVisible onClose={() => {}} />
            </GameContext.Provider>
          </OverlayProvider>,
        );
        try {
          act(() => (offerDom.query('[data-offer-pane="spells"]') as HTMLButtonElement)?.click());
          act(() => (offerDom.query('[data-testid="offer-view-close"]') as HTMLButtonElement)?.click());
          expect(playSpy.mock.calls.map(([ev]) => ev)).toEqual([
            "drawerOpen",
            "uiClick",
            "uiClick",
          ]);
        } finally {
          offerDom.unmount();
        }
      } finally {
        playSpy.mockRestore();
      }
    });

    it("enforces zero backdrop-filter repo-wide, zero transform on .offer-view__slot, and reduced-motion press-detent guards", () => {
      const cssFiles = collectCssFiles(CLIENT_SRC);
      expect(cssFiles.length).toBeGreaterThan(10);
      for (const file of cssFiles) {
        const css = readFileSync(file, "utf8");
        expect(css).not.toMatch(/backdrop-filter\s*:/i);
      }

      const offerCss = readFileSync(resolve(CLIENT_SRC, "components/OfferView/OfferView.css"), "utf8");
      const slotRules = offerCss.match(/\.offer-view__slot[^{]*\{[^}]*\}/g) ?? [];
      expect(slotRules.length).toBeGreaterThan(0);
      for (const rule of slotRules) {
        expect(rule).not.toMatch(/\btransform\s*:/);
      }

      const detentFiles = [
        "components/CardInteraction/UnifiedCardMenu.css",
        "components/TurnActions/TurnActions.css",
        "components/ChoicePlates/ChoicePlates.css",
        "components/Hand/UnitRow.css",
        "components/OfferView/OfferView.css",
      ];
      for (const rel of detentFiles) {
        const css = readFileSync(resolve(CLIENT_SRC, rel), "utf8");
        expect(css).toContain(":active");
        expect(css).toContain("prefers-reduced-motion: reduce");
      }
    });
  });
});
