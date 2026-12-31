import { afterEach, beforeEach, describe, expect, it, mock } from "bun:test";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import {
  installHappyDomGlobals,
  mountInDom,
} from "../../__tests__/helpers/domTestHarness";
import { LaunchCurtain } from "../components/Setup/LaunchCurtain";
import { CombatClashHerald } from "../components/Combat/CombatClashHerald";
import {
  COMBAT_EXIT_MODE_DISSOLVE,
  COMBAT_EXIT_MODE_VICTORY,
  CombatExitOverlay,
} from "../components/Combat/CombatExitOverlay";
import {
  DEV_COMBAT_TRANSITION_CLASH,
  dispatchDevCombatTransitionPreview,
  subscribeDevCombatTransitionPreview,
} from "../components/Combat/combatTransitions";
import { RoundHerald } from "../components/RoundBoard/RoundHerald";
import {
  DEV_WORLD_VFX_ROUND_HERALD,
  dispatchDevWorldVfxPreview,
  subscribeDevWorldVfxPreview,
} from "../utils/devWorldVfxPreview";
import {
  resetAudioSynthForTests,
  triggerSynthSound,
  type SynthSoundEvent,
} from "../utils/audioSynth";
import { setMuted } from "../utils/audioManager";

const PASS7_AUDIO_CUES: readonly SynthSoundEvent[] = [
  "marchLaunch",
  "pageTurn",
  "combatEnter",
  "combatPhaseShift",
  "enemySlam",
  "drawerOpen",
  "drawerClose",
  "roundAdvance",
];

const WAVE1_TO_4_STYLESHEETS = [
  "styles/animations/transitions.css",
  "components/Setup/LaunchCurtain.css",
  "components/Setup/SetupScreen.css",
  "components/Combat/CombatClashHerald.css",
  "components/Combat/CombatExitOverlay.css",
  "components/Combat/CombatPhaseTrack.css",
  "components/Combat/InteractiveCombatBanner.css",
  "components/OfferView/OfferView.css",
  "components/SiteParley/SiteParleyTray.css",
  "components/RoundBoard/RoundBoard.css",
  "components/RoundBoard/RoundHerald.css",
] as const;

function stripComments(css: string): string {
  return css.replace(/\/\*[\s\S]*?\*\//g, "");
}

function sleep(ms: number): Promise<void> {
  return new Promise((res) => setTimeout(res, ms));
}

function createTrackingAudioContext() {
  const nodes: Array<{
    readonly kind: string;
    connected: number;
    disconnected: number;
    onended: (() => void) | null;
  }> = [];

  const makeParam = () => ({
    value: 0,
    setValueAtTime: () => {},
    linearRampToValueAtTime: () => {},
    exponentialRampToValueAtTime: () => {},
  });

  const makeNode = (kind: string) => {
    const record = {
      kind,
      connected: 0,
      disconnected: 0,
      onended: null as (() => void) | null,
    };
    nodes.push(record);
    return {
      record,
      connect: () => {
        record.connected += 1;
      },
      disconnect: () => {
        record.disconnected += 1;
      },
      start: () => {},
      stop: () => {},
      gain: makeParam(),
      frequency: makeParam(),
      Q: makeParam(),
      threshold: makeParam(),
      ratio: makeParam(),
      knee: makeParam(),
      attack: makeParam(),
      release: makeParam(),
      playbackRate: makeParam(),
      type: "sine",
      buffer: null as unknown,
      get onended() {
        return record.onended;
      },
      set onended(fn: (() => void) | null) {
        record.onended = fn;
      },
    };
  };

  class MockAudioContext {
    readonly sampleRate = 44100;
    readonly currentTime = 0;
    readonly state = "running";
    readonly destination = {};
    createGain() {
      return makeNode("gain");
    }
    createOscillator() {
      return makeNode("osc");
    }
    createBufferSource() {
      return makeNode("source");
    }
    createBiquadFilter() {
      return makeNode("filter");
    }
    createDynamicsCompressor() {
      return makeNode("compressor");
    }
    createBuffer(_channels: number, length: number) {
      return { getChannelData: () => new Float32Array(length) };
    }
    resume() {
      return Promise.resolve();
    }
  }

  return { MockAudioContext, nodes };
}

describe("Pass 7 Wave 4 — Perf, Timer/Audio Hygiene & Scaling Hardening", () => {
  beforeEach(() => {
    setMuted(false);
    resetAudioSynthForTests();
  });

  afterEach(() => {
    resetAudioSynthForTests();
  });

  it("cancels all timers cleanly when heralds, curtain, and exit overlays unmount early", async () => {
    const onCurtainDone = mock(() => {});
    const onClashDone = mock(() => {});
    const onExitDone = mock(() => {});
    const onRoundDone = mock(() => {});

    const dom = mountInDom(
      <>
        <LaunchCurtain
          mode="launch"
          isReady={false}
          minHoldMs={25}
          softCapMs={30}
          maxWaitMs={60}
          exitDurationMs={25}
          onExited={onCurtainDone}
        />
        <CombatClashHerald
          headline="TO ARMS"
          enterMs={20}
          holdMs={20}
          exitMs={20}
          onDone={onClashDone}
        />
        <CombatExitOverlay
          mode={COMBAT_EXIT_MODE_VICTORY}
          durationMs={25}
          onDone={onExitDone}
        />
        <CombatExitOverlay
          mode={COMBAT_EXIT_MODE_DISSOLVE}
          durationMs={25}
          onDone={onExitDone}
        />
        <RoundHerald
          payload={{ round: 2, timeOfDay: TIME_OF_DAY_NIGHT, skyChanged: true }}
          anchorTopPx={140}
          enterMs={20}
          holdMs={20}
          exitMs={20}
          onDone={onRoundDone}
        />
      </>,
    );

    let unmounted = false;
    try {
      dom.unmount();
      unmounted = true;

      // Wait well past every timer deadline; zero callbacks may fire after unmount.
      await sleep(160);
      expect(onCurtainDone).not.toHaveBeenCalled();
      expect(onClashDone).not.toHaveBeenCalled();
      expect(onExitDone).not.toHaveBeenCalled();
      expect(onRoundDone).not.toHaveBeenCalled();
    } finally {
      if (!unmounted) dom.unmount();
    }
  });

  it("unsubscribes cleanly from both combat and world VFX dev preview buses", () => {
    const combatSpy = mock(() => {});
    const worldSpy = mock(() => {});
    const unsubCombat = subscribeDevCombatTransitionPreview(combatSpy);
    const unsubWorld = subscribeDevWorldVfxPreview(worldSpy);

    dispatchDevCombatTransitionPreview(DEV_COMBAT_TRANSITION_CLASH);
    dispatchDevWorldVfxPreview(DEV_WORLD_VFX_ROUND_HERALD);
    expect(combatSpy).toHaveBeenCalledTimes(1);
    expect(worldSpy).toHaveBeenCalledTimes(1);

    unsubCombat();
    unsubWorld();
    dispatchDevCombatTransitionPreview(DEV_COMBAT_TRANSITION_CLASH);
    dispatchDevWorldVfxPreview(DEV_WORLD_VFX_ROUND_HERALD);
    expect(combatSpy).toHaveBeenCalledTimes(1);
    expect(worldSpy).toHaveBeenCalledTimes(1);
  });

  it("disconnects 100% of oscillators, sources, filters, env gains, and voice gains on all 8 Pass 7 audio cues", () => {
    const g = globalThis as unknown as { AudioContext?: unknown };
    const prevAudioContext = g.AudioContext;
    const { MockAudioContext, nodes } = createTrackingAudioContext();
    g.AudioContext = MockAudioContext;

    try {
      for (const cue of PASS7_AUDIO_CUES) {
        const beforeCount = nodes.length;
        expect(triggerSynthSound(cue, 0.8)).toBe(true);
        const created = nodes.slice(beforeCount);
        const voices = created.filter((n) => n.kind === "osc" || n.kind === "source");
        expect(voices.length).toBeGreaterThan(0);

        for (const voice of voices) {
          expect(typeof voice.onended).toBe("function");
          voice.onended?.();
        }

        // Every per-trigger node (excluding persistent master gain + compressor) must disconnect.
        const perTrigger = created.filter((n) => n.kind !== "compressor");
        const masterCreated = beforeCount === 0 ? 1 : 0;
        const disconnectedCount = perTrigger.filter((n) => n.disconnected > 0).length;
        expect(disconnectedCount).toBe(perTrigger.length - masterCreated);
      }
    } finally {
      resetAudioSynthForTests();
      g.AudioContext = prevAudioContext;
    }
  });

  it("measures RoundHerald safe top anchor once per mount across phase flips", async () => {
    const session = installHappyDomGlobals();
    const plate = document.createElement("div");
    plate.className = "round-board__plate";
    let rectCalls = 0;
    plate.getBoundingClientRect = () => {
      rectCalls += 1;
      return {
        top: 12,
        bottom: 120,
        left: 12,
        right: 220,
        width: 208,
        height: 108,
        x: 12,
        y: 12,
        toJSON: () => ({}),
      } as DOMRect;
    };
    document.body.appendChild(plate);

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);
    try {
      await act(async () => {
        root.render(
          <RoundHerald
            payload={{ round: 3, timeOfDay: TIME_OF_DAY_DAY, skyChanged: false }}
            enterMs={15}
            holdMs={20}
            exitMs={20}
            onDone={() => {}}
          />,
        );
      });

      const callsAtMount = rectCalls;
      expect(callsAtMount).toBe(1);

      await act(async () => {
        await sleep(50);
      });

      // Entering -> holding -> exiting phase updates must not trigger repeated layout reads.
      expect(rectCalls).toBe(callsAtMount);
    } finally {
      await act(async () => {
        root.unmount();
      });
      container.remove();
      plate.remove();
      session.restore();
    }
  });

  it("enforces GPU-only CSS invariants, zero backdrop-filter/transition:all, reduced-motion, and SW fallbacks across Waves 1-4", () => {
    const srcDir = resolve(import.meta.dir, "..");
    for (const rel of WAVE1_TO_4_STYLESHEETS) {
      const css = stripComments(readFileSync(resolve(srcDir, rel), "utf8"));
      expect(css, `${rel} must not use backdrop-filter`).not.toMatch(/backdrop-filter/i);
      expect(css, `${rel} must not use transition: all`).not.toMatch(/transition\s*:\s*all\b/i);
      if (/\b(animation|transition)\s*:/.test(css)) {
        expect(css, `${rel} must include prefers-reduced-motion`).toContain("prefers-reduced-motion: reduce");
      }
    }

    for (const swRel of [
      "components/Setup/LaunchCurtain.css",
      "components/Combat/CombatClashHerald.css",
      "components/Combat/CombatExitOverlay.css",
      "components/SiteParley/SiteParleyTray.css",
      "components/RoundBoard/RoundHerald.css",
    ]) {
      const css = stripComments(readFileSync(resolve(srcDir, swRel), "utf8"));
      expect(css, `${swRel} must include data-software-webgl fallback`).toContain(
        'data-software-webgl="true"',
      );
    }

    // Confirm keyframes in dedicated Wave 1-3 transition sheets animate GPU-only properties.
    for (const animRel of [
      "styles/animations/transitions.css",
      "components/Setup/LaunchCurtain.css",
      "components/Combat/CombatClashHerald.css",
      "components/Combat/CombatExitOverlay.css",
      "components/RoundBoard/RoundHerald.css",
    ]) {
      const css = stripComments(readFileSync(resolve(srcDir, animRel), "utf8"));
      const keyframeBlocks = [...css.matchAll(/@keyframes\s+[^{]+\{([\s\S]*?\})\s*\}/g)];
      for (const block of keyframeBlocks) {
        expect(block[1], `${animRel} keyframe must not animate layout props`).not.toMatch(
          /\b(width|height|top|left|right|bottom|margin|padding)\s*:/i,
        );
      }
    }
  });
});
