/**
 * Procedural Web Audio API tabletop foley synthesizer & decoded WAV buffer bus.
 *
 * Architecture:
 * - Single lazy `AudioContext` singleton with automatic first-gesture unlock.
 * - Routing: `voice -> voiceGain -> masterGain -> DynamicsCompressorNode -> destination`.
 * - Single pre-baked 1.0s mono white-noise `AudioBuffer` reused across all noise bursts
 *   (zero per-trigger buffer allocations, zero new files in `packages/client/public/`).
 * - ±4% organic pitch jitter on every triggered voice & decoded WAV playback.
 * - Gracefully no-ops in SSR / happy-dom environments without `AudioContext`.
 */

import {
  MANA_BLACK,
  MANA_BLUE,
  MANA_GOLD,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  type ManaColor,
} from "@mage-knight/shared";

export type SynthSoundEvent =
  | "cardStage"
  | "cardCancel"
  | "manaInfuse"
  | "manaDiceRoll"
  | "tallyTick"
  | "uiClick"
  | "uiUndo"
  | "turnSeal"
  | "combatHitPhysical"
  | "combatHitFire"
  | "combatHitIce"
  | "combatHitColdFire"
  | "combatHitSiege"
  | "combatBlock"
  | "combatWound"
  | "combatDefeat"
  | "combatVictory"
  | "heroStep"
  | "tileReveal"
  | "conquestStamp"
  | "dayNightShift"
  | "levelUp"
  | "offerAcquire"
  | "marchLaunch"
  | "pageTurn"
  | "combatEnter"
  | "combatPhaseShift"
  | "enemySlam"
  | "drawerOpen"
  | "drawerClose"
  | "roundAdvance";

export interface PlaySoundOptions {
  /** Optional mana color pitch offset for `manaInfuse`. */
  readonly manaColor?: ManaColor;
  /** Optional time-of-day direction for `dayNightShift` (`true` = Day->Night dusk chord). */
  readonly isNight?: boolean;
}

const PITCH_JITTER_RANGE = 0.04;
const NOISE_BUFFER_DURATION_SEC = 1.0;
const MIN_EXP_VALUE = 0.0001;

const MANA_PITCH_MULTIPLIERS: Readonly<Record<ManaColor, number>> = {
  [MANA_RED]: 0.9,
  [MANA_BLUE]: 1.0,
  [MANA_GREEN]: 0.95,
  [MANA_WHITE]: 1.12,
  [MANA_GOLD]: 1.18,
  [MANA_BLACK]: 0.78,
};

let audioCtx: AudioContext | null = null;
let masterGainNode: GainNode | null = null;
let compressorNode: DynamicsCompressorNode | null = null;
let sharedNoiseBuffer: AudioBuffer | null = null;
let currentMasterGain = 1.0;
let unlockListenersInstalled = false;
let unlockHandler: (() => void) | null = null;

const decodedBufferCache = new Map<string, AudioBuffer>();
const pendingDecodes = new Map<string, Promise<AudioBuffer | null>>();

function getAudioContextConstructor(): (new () => AudioContext) | null {
  if (typeof globalThis === "undefined") return null;
  const g = globalThis as typeof globalThis & { webkitAudioContext?: new () => AudioContext };
  if (typeof g.AudioContext === "function") return g.AudioContext;
  if (typeof g.webkitAudioContext === "function") return g.webkitAudioContext;
  return null;
}

/** Whether Web Audio API is available in the current runtime. */
export function isWebAudioAvailable(): boolean {
  return getAudioContextConstructor() !== null;
}

function installGestureUnlock(ctx: AudioContext): void {
  if (unlockListenersInstalled || typeof window === "undefined") return;
  unlockListenersInstalled = true;
  unlockHandler = () => {
    if (ctx.state === "suspended") {
      void ctx.resume().catch(() => {});
    }
    if (unlockHandler) {
      window.removeEventListener("pointerdown", unlockHandler, true);
      window.removeEventListener("keydown", unlockHandler, true);
      unlockHandler = null;
    }
  };
  window.addEventListener("pointerdown", unlockHandler, { once: true, capture: true });
  window.addEventListener("keydown", unlockHandler, { once: true, capture: true });
}

function createPrebakedNoiseBuffer(ctx: AudioContext): AudioBuffer {
  const sampleRate = ctx.sampleRate || 44100;
  const length = Math.max(1, Math.round(sampleRate * NOISE_BUFFER_DURATION_SEC));
  const buffer = ctx.createBuffer(1, length, sampleRate);
  const channel = buffer.getChannelData(0);
  for (let i = 0; i < length; i++) {
    channel[i] = Math.random() * 2 - 1;
  }
  return buffer;
}

interface AudioGraph {
  readonly ctx: AudioContext;
  readonly masterGain: GainNode;
  readonly noiseBuffer: AudioBuffer;
}

function ensureAudioGraph(): AudioGraph | null {
  if (audioCtx && masterGainNode && sharedNoiseBuffer) {
    return { ctx: audioCtx, masterGain: masterGainNode, noiseBuffer: sharedNoiseBuffer };
  }
  const Ctor = getAudioContextConstructor();
  if (!Ctor) return null;

  try {
    const ctx = new Ctor();
    const masterGain = ctx.createGain();
    masterGain.gain.value = currentMasterGain;

    if (typeof ctx.createDynamicsCompressor === "function") {
      const compressor = ctx.createDynamicsCompressor();
      if (compressor.threshold) compressor.threshold.value = -6;
      if (compressor.ratio) compressor.ratio.value = 4;
      if (compressor.knee) compressor.knee.value = 12;
      if (compressor.attack) compressor.attack.value = 0.003;
      if (compressor.release) compressor.release.value = 0.12;
      masterGain.connect(compressor);
      compressor.connect(ctx.destination);
      compressorNode = compressor;
    } else {
      masterGain.connect(ctx.destination);
      compressorNode = null;
    }

    const noiseBuffer = createPrebakedNoiseBuffer(ctx);
    audioCtx = ctx;
    masterGainNode = masterGain;
    sharedNoiseBuffer = noiseBuffer;
    installGestureUnlock(ctx);
    return { ctx, masterGain, noiseBuffer };
  } catch {
    return null;
  }
}

/** Sync master gain bus with `audioManager` volume & mute controls. */
export function syncMasterOutputGain(volume: number, muted: boolean): void {
  const clamped = Math.max(0, Math.min(1, volume));
  currentMasterGain = muted ? 0 : clamped;
  if (masterGainNode) {
    masterGainNode.gain.value = currentMasterGain;
  }
}

/** Compute an organic ±4% pitch multiplier. */
export function randomPitchJitter(range = PITCH_JITTER_RANGE): number {
  return 1 + (Math.random() * 2 - 1) * range;
}

/** Synchronously retrieve a previously decoded WAV `AudioBuffer`, if ready. */
export function getCachedDecodedBuffer(src: string): AudioBuffer | null {
  return decodedBufferCache.get(src) ?? null;
}

/**
 * Decode a WAV URL into an `AudioBuffer` once and cache it for overlapping
 * Web Audio playback with pitch jitter. Safe no-op if Web Audio or `fetch` is absent.
 */
export function decodeAudioBuffer(src: string): Promise<AudioBuffer | null> {
  const existing = decodedBufferCache.get(src);
  if (existing) return Promise.resolve(existing);

  const pending = pendingDecodes.get(src);
  if (pending) return pending;

  if (typeof fetch !== "function") return Promise.resolve(null);
  const graph = ensureAudioGraph();
  if (!graph || typeof graph.ctx.decodeAudioData !== "function") {
    return Promise.resolve(null);
  }

  const promise = fetch(src)
    .then((response) => {
      if (!response.ok) return null;
      return response.arrayBuffer();
    })
    .then((arrayBuffer) => {
      if (!arrayBuffer || !audioCtx) return null;
      return audioCtx.decodeAudioData(arrayBuffer.slice(0));
    })
    .then((decoded) => {
      if (decoded) {
        decodedBufferCache.set(src, decoded);
      }
      pendingDecodes.delete(src);
      return decoded;
    })
    .catch(() => {
      pendingDecodes.delete(src);
      return null;
    });

  pendingDecodes.set(src, promise);
  return promise;
}

/**
 * Play a decoded WAV `AudioBuffer` through the master bus with ±4% playbackRate
 * pitch jitter and full polyphony (never clips via `currentTime = 0`).
 */
export function playDecodedBuffer(buffer: AudioBuffer, voiceVolume: number): boolean {
  if (currentMasterGain <= 0 || voiceVolume <= 0) return false;
  const graph = ensureAudioGraph();
  if (!graph) return false;
  const { ctx, masterGain } = graph;
  if (ctx.state === "suspended") {
    void ctx.resume().catch(() => {});
  }

  const source = ctx.createBufferSource();
  source.buffer = buffer;
  source.playbackRate.value = randomPitchJitter();

  const gainNode = ctx.createGain();
  gainNode.gain.value = Math.max(0, Math.min(1.5, voiceVolume));

  source.connect(gainNode);
  gainNode.connect(masterGain);
  source.onended = () => {
    try {
      source.disconnect();
      gainNode.disconnect();
    } catch {
      // Ignore already-disconnected nodes on teardown
    }
  };
  source.start(ctx.currentTime);
  return true;
}

interface OscSpec {
  readonly type: OscillatorType;
  readonly startFreq: number;
  readonly endFreq?: number;
  readonly delaySec?: number;
  readonly attackSec?: number;
  readonly decaySec: number;
  readonly gain: number;
  readonly filterType?: BiquadFilterType;
  readonly filterFreq?: number;
  readonly filterQ?: number;
}

interface NoiseSpec {
  readonly delaySec?: number;
  readonly attackSec?: number;
  readonly decaySec: number;
  readonly gain: number;
  readonly filterType: BiquadFilterType;
  readonly startFreq: number;
  readonly midFreq?: number;
  readonly endFreq?: number;
  readonly q?: number;
}

interface VoiceGainHandle {
  readonly node: GainNode;
  activeChildren: number;
}

function attachVoiceGainCleanup(handle: VoiceGainHandle): () => void {
  handle.activeChildren += 1;
  return () => {
    handle.activeChildren -= 1;
    if (handle.activeChildren <= 0) {
      try {
        handle.node.disconnect();
      } catch {
        // Ignore cleanup errors on closed context
      }
    }
  };
}

function scheduleOsc(
  graph: AudioGraph,
  voice: VoiceGainHandle,
  baseTime: number,
  jitter: number,
  spec: OscSpec,
): void {
  const { ctx } = graph;
  const startTime = baseTime + (spec.delaySec ?? 0);
  const attack = Math.max(0.001, spec.attackSec ?? 0.004);
  const endTime = startTime + attack + Math.max(0.005, spec.decaySec);

  const osc = ctx.createOscillator();
  osc.type = spec.type;
  const f0 = Math.max(20, spec.startFreq * jitter);
  osc.frequency.setValueAtTime(f0, startTime);
  if (spec.endFreq !== undefined) {
    const f1 = Math.max(20, spec.endFreq * jitter);
    osc.frequency.exponentialRampToValueAtTime(f1, endTime);
  }

  const env = ctx.createGain();
  env.gain.setValueAtTime(MIN_EXP_VALUE, startTime);
  env.gain.linearRampToValueAtTime(Math.max(MIN_EXP_VALUE, spec.gain), startTime + attack);
  env.gain.exponentialRampToValueAtTime(MIN_EXP_VALUE, endTime);

  let filter: BiquadFilterNode | null = null;
  if (spec.filterType && spec.filterFreq !== undefined) {
    filter = ctx.createBiquadFilter();
    filter.type = spec.filterType;
    filter.frequency.setValueAtTime(spec.filterFreq, startTime);
    if (spec.filterQ !== undefined) {
      filter.Q.setValueAtTime(spec.filterQ, startTime);
    }
    osc.connect(filter);
    filter.connect(env);
  } else {
    osc.connect(env);
  }
  env.connect(voice.node);

  const releaseVoice = attachVoiceGainCleanup(voice);
  osc.onended = () => {
    try {
      osc.disconnect();
      filter?.disconnect();
      env.disconnect();
    } catch {
      // Ignore cleanup errors on closed context
    }
    releaseVoice();
  };

  osc.start(startTime);
  osc.stop(endTime + 0.01);
}

function scheduleNoise(
  graph: AudioGraph,
  voice: VoiceGainHandle,
  baseTime: number,
  jitter: number,
  spec: NoiseSpec,
): void {
  const { ctx, noiseBuffer } = graph;
  const startTime = baseTime + (spec.delaySec ?? 0);
  const attack = Math.max(0.001, spec.attackSec ?? 0.004);
  const totalDur = attack + Math.max(0.005, spec.decaySec);
  const endTime = startTime + totalDur;

  const source = ctx.createBufferSource();
  source.buffer = noiseBuffer;

  const filter = ctx.createBiquadFilter();
  filter.type = spec.filterType;
  const f0 = Math.max(40, spec.startFreq * jitter);
  filter.frequency.setValueAtTime(f0, startTime);
  if (spec.q !== undefined) {
    filter.Q.setValueAtTime(spec.q, startTime);
  }
  if (spec.midFreq !== undefined && spec.endFreq !== undefined) {
    const midTime = startTime + totalDur * 0.35;
    filter.frequency.exponentialRampToValueAtTime(Math.max(40, spec.midFreq * jitter), midTime);
    filter.frequency.exponentialRampToValueAtTime(Math.max(40, spec.endFreq * jitter), endTime);
  } else if (spec.endFreq !== undefined) {
    filter.frequency.exponentialRampToValueAtTime(Math.max(40, spec.endFreq * jitter), endTime);
  }

  const env = ctx.createGain();
  env.gain.setValueAtTime(MIN_EXP_VALUE, startTime);
  env.gain.linearRampToValueAtTime(Math.max(MIN_EXP_VALUE, spec.gain), startTime + attack);
  env.gain.exponentialRampToValueAtTime(MIN_EXP_VALUE, endTime);

  source.connect(filter);
  filter.connect(env);
  env.connect(voice.node);

  const releaseVoice = attachVoiceGainCleanup(voice);
  source.onended = () => {
    try {
      source.disconnect();
      filter.disconnect();
      env.disconnect();
    } catch {
      // Ignore cleanup errors on closed context
    }
    releaseVoice();
  };

  // Start at a random offset within the pre-baked 1.0s buffer so bursts vary organically.
  const maxOffset = Math.max(0, NOISE_BUFFER_DURATION_SEC - totalDur - 0.05);
  const offset = maxOffset > 0 ? Math.random() * maxOffset : 0;
  source.start(startTime, offset, totalDur + 0.02);
  source.stop(endTime + 0.01);
}

/**
 * Trigger a procedural tabletop foley cue.
 * Returns `true` if Web Audio scheduled the voice, `false` if muted, zero-volume,
 * or Web Audio is unavailable.
 */
export function triggerSynthSound(
  event: SynthSoundEvent,
  eventVolume = 1.0,
  options?: PlaySoundOptions,
): boolean {
  if (currentMasterGain <= 0 || eventVolume <= 0) return false;
  const graph = ensureAudioGraph();
  if (!graph) return false;

  const { ctx, masterGain } = graph;
  if (ctx.state === "suspended") {
    void ctx.resume().catch(() => {});
  }

  const t0 = ctx.currentTime;
  const jitter = randomPitchJitter();
  const voiceGainNode = ctx.createGain();
  voiceGainNode.gain.value = Math.max(0, Math.min(1.5, eventVolume));
  voiceGainNode.connect(masterGain);
  const voiceGain: VoiceGainHandle = { node: voiceGainNode, activeChildren: 0 };

  switch (event) {
    case "cardStage":
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 1400,
        q: 1.4,
        attackSec: 0.004,
        decaySec: 0.065,
        gain: 0.12,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 220,
        endFreq: 140,
        attackSec: 0.003,
        decaySec: 0.045,
        gain: 0.1,
      });
      break;

    case "cardCancel":
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 950,
        q: 1.2,
        attackSec: 0.008,
        decaySec: 0.07,
        gain: 0.09,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 190,
        endFreq: 130,
        attackSec: 0.005,
        decaySec: 0.05,
        gain: 0.08,
      });
      break;

    case "manaInfuse": {
      const colorOffset = options?.manaColor ? MANA_PITCH_MULTIPLIERS[options.manaColor] : 1.0;
      const pitch = jitter * colorOffset;
      scheduleOsc(graph, voiceGain, t0, pitch, {
        type: "sine",
        startFreq: 880,
        attackSec: 0.005,
        decaySec: 0.28,
        gain: 0.12,
        filterType: "highpass",
        filterFreq: 600,
      });
      scheduleOsc(graph, voiceGain, t0, pitch, {
        type: "sine",
        startFreq: 1320,
        attackSec: 0.005,
        decaySec: 0.26,
        gain: 0.07,
        filterType: "highpass",
        filterFreq: 600,
      });
      scheduleOsc(graph, voiceGain, t0, pitch, {
        type: "triangle",
        startFreq: 1760,
        attackSec: 0.008,
        decaySec: 0.24,
        gain: 0.05,
        filterType: "highpass",
        filterFreq: 600,
      });
      break;
    }

    case "manaDiceRoll": {
      const delays = [0, 0.055, 0.125];
      const freqs = [420, 390, 450];
      for (let i = 0; i < delays.length; i++) {
        const delaySec = delays[i]!;
        const startFreq = freqs[i]!;
        scheduleNoise(graph, voiceGain, t0, jitter, {
          delaySec,
          filterType: "bandpass",
          startFreq: 1900,
          q: 3.5,
          attackSec: 0.002,
          decaySec: 0.018,
          gain: 0.14,
        });
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec,
          type: "triangle",
          startFreq,
          endFreq: 260,
          attackSec: 0.002,
          decaySec: 0.024,
          gain: 0.11,
        });
      }
      break;
    }

    case "tallyTick":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 1120,
        endFreq: 820,
        attackSec: 0.002,
        decaySec: 0.028,
        gain: 0.065,
      });
      break;

    case "uiClick":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 520,
        endFreq: 280,
        attackSec: 0.002,
        decaySec: 0.022,
        gain: 0.11,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 2400,
        q: 2.0,
        attackSec: 0.001,
        decaySec: 0.012,
        gain: 0.06,
      });
      break;

    case "uiUndo":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 440,
        attackSec: 0.003,
        decaySec: 0.035,
        gain: 0.14,
        filterType: "lowpass",
        filterFreq: 1800,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.04,
        type: "sine",
        startFreq: 330,
        attackSec: 0.003,
        decaySec: 0.055,
        gain: 0.14,
        filterType: "lowpass",
        filterFreq: 1800,
      });
      break;

    case "turnSeal":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 130,
        endFreq: 65,
        attackSec: 0.004,
        decaySec: 0.12,
        gain: 0.28,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 640,
        attackSec: 0.003,
        decaySec: 0.16,
        gain: 0.075,
        filterType: "bandpass",
        filterFreq: 900,
        filterQ: 4.0,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 960,
        attackSec: 0.003,
        decaySec: 0.15,
        gain: 0.06,
        filterType: "bandpass",
        filterFreq: 900,
        filterQ: 4.0,
      });
      break;

    case "combatHitPhysical":
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 3200,
        endFreq: 900,
        q: 2.2,
        attackSec: 0.003,
        decaySec: 0.11,
        gain: 0.22,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 155,
        endFreq: 58,
        attackSec: 0.003,
        decaySec: 0.13,
        gain: 0.3,
      });
      break;

    case "combatHitFire":
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 650,
        midFreq: 1800,
        endFreq: 400,
        q: 1.1,
        attackSec: 0.01,
        decaySec: 0.24,
        gain: 0.26,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sawtooth",
        startFreq: 110,
        endFreq: 65,
        attackSec: 0.006,
        decaySec: 0.18,
        gain: 0.18,
        filterType: "lowpass",
        filterFreq: 380,
      });
      break;

    case "combatHitIce":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 1480,
        attackSec: 0.003,
        decaySec: 0.22,
        gain: 0.09,
        filterType: "highpass",
        filterFreq: 1200,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 2217,
        attackSec: 0.003,
        decaySec: 0.2,
        gain: 0.06,
        filterType: "highpass",
        filterFreq: 1200,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 2960,
        attackSec: 0.003,
        decaySec: 0.18,
        gain: 0.045,
        filterType: "highpass",
        filterFreq: 1200,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 4200,
        q: 3.0,
        attackSec: 0.002,
        decaySec: 0.045,
        gain: 0.16,
      });
      break;

    case "combatHitColdFire":
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 700,
        endFreq: 1400,
        q: 1.2,
        attackSec: 0.008,
        decaySec: 0.22,
        gain: 0.18,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.02,
        type: "sine",
        startFreq: 1568,
        attackSec: 0.004,
        decaySec: 0.24,
        gain: 0.1,
        filterType: "highpass",
        filterFreq: 1100,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.02,
        type: "sine",
        startFreq: 2349,
        attackSec: 0.004,
        decaySec: 0.22,
        gain: 0.075,
        filterType: "highpass",
        filterFreq: 1100,
      });
      break;

    case "combatHitSiege":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 95,
        endFreq: 38,
        attackSec: 0.005,
        decaySec: 0.26,
        gain: 0.36,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "lowpass",
        startFreq: 750,
        attackSec: 0.006,
        decaySec: 0.21,
        gain: 0.24,
      });
      break;

    case "combatBlock":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 520,
        attackSec: 0.002,
        decaySec: 0.24,
        gain: 0.09,
        filterType: "bandpass",
        filterFreq: 1100,
        filterQ: 3.5,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 795,
        attackSec: 0.002,
        decaySec: 0.22,
        gain: 0.08,
        filterType: "bandpass",
        filterFreq: 1100,
        filterQ: 3.5,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 1180,
        attackSec: 0.002,
        decaySec: 0.2,
        gain: 0.065,
        filterType: "bandpass",
        filterFreq: 1100,
        filterQ: 3.5,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 170,
        endFreq: 90,
        attackSec: 0.003,
        decaySec: 0.08,
        gain: 0.18,
      });
      break;

    case "combatWound":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 105,
        endFreq: 42,
        attackSec: 0.004,
        decaySec: 0.18,
        gain: 0.34,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sawtooth",
        startFreq: 92,
        attackSec: 0.004,
        decaySec: 0.14,
        gain: 0.16,
        filterType: "lowpass",
        filterFreq: 260,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "lowpass",
        startFreq: 500,
        attackSec: 0.003,
        decaySec: 0.09,
        gain: 0.15,
      });
      break;

    case "combatDefeat":
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 2200,
        q: 1.8,
        attackSec: 0.003,
        decaySec: 0.085,
        gain: 0.18,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.045,
        type: "sine",
        startFreq: 587,
        attackSec: 0.005,
        decaySec: 0.3,
        gain: 0.12,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.045,
        type: "sine",
        startFreq: 880,
        attackSec: 0.005,
        decaySec: 0.3,
        gain: 0.09,
      });
      break;

    case "combatVictory": {
      const notes = [
        { freq: 293.7, delaySec: 0 },
        { freq: 370.0, delaySec: 0.085 },
        { freq: 440.0, delaySec: 0.17 },
        { freq: 587.3, delaySec: 0.17 },
      ];
      for (const note of notes) {
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec: note.delaySec,
          type: "triangle",
          startFreq: note.freq,
          attackSec: 0.014,
          decaySec: 0.34,
          gain: 0.11,
          filterType: "lowpass",
          filterFreq: 1400,
        });
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec: note.delaySec,
          type: "sawtooth",
          startFreq: note.freq,
          attackSec: 0.014,
          decaySec: 0.32,
          gain: 0.05,
          filterType: "lowpass",
          filterFreq: 1400,
        });
      }
      break;
    }

    case "heroStep":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 125,
        endFreq: 68,
        attackSec: 0.003,
        decaySec: 0.065,
        gain: 0.18,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 850,
        q: 1.5,
        attackSec: 0.003,
        decaySec: 0.055,
        gain: 0.11,
      });
      break;

    case "tileReveal":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 98,
        endFreq: 44,
        attackSec: 0.004,
        decaySec: 0.17,
        gain: 0.3,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "lowpass",
        startFreq: 900,
        attackSec: 0.006,
        decaySec: 0.14,
        gain: 0.14,
      });
      break;

    case "conquestStamp":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 110,
        endFreq: 50,
        attackSec: 0.004,
        decaySec: 0.16,
        gain: 0.28,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.04,
        type: "triangle",
        startFreq: 440,
        attackSec: 0.006,
        decaySec: 0.32,
        gain: 0.12,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.12,
        type: "triangle",
        startFreq: 659,
        attackSec: 0.006,
        decaySec: 0.32,
        gain: 0.12,
      });
      break;

    case "dayNightShift":
      if (options?.isNight) {
        // Day -> Night: descending dusk chord (E4 -> B3)
        scheduleOsc(graph, voiceGain, t0, jitter, {
          type: "sine",
          startFreq: 329.63,
          attackSec: 0.015,
          decaySec: 0.42,
          gain: 0.11,
          filterType: "lowpass",
          filterFreq: 900,
        });
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec: 0.09,
          type: "triangle",
          startFreq: 246.94,
          attackSec: 0.018,
          decaySec: 0.36,
          gain: 0.1,
          filterType: "lowpass",
          filterFreq: 900,
        });
      } else {
        // Night -> Day: ascending dawn shimmer (A4 -> C#5 -> E5)
        scheduleOsc(graph, voiceGain, t0, jitter, {
          type: "sine",
          startFreq: 440,
          attackSec: 0.012,
          decaySec: 0.42,
          gain: 0.09,
        });
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec: 0.065,
          type: "sine",
          startFreq: 554.37,
          attackSec: 0.012,
          decaySec: 0.38,
          gain: 0.08,
        });
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec: 0.13,
          type: "sine",
          startFreq: 659.25,
          attackSec: 0.012,
          decaySec: 0.34,
          gain: 0.075,
        });
      }
      break;

    case "levelUp": {
      const fanfare = [293.66, 369.99, 440.0, 587.33];
      for (let i = 0; i < fanfare.length; i++) {
        const freq = fanfare[i]!;
        const delaySec = i * 0.07;
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec,
          type: "triangle",
          startFreq: freq,
          attackSec: 0.01,
          decaySec: 0.36,
          gain: 0.11,
          filterType: "lowpass",
          filterFreq: 2200,
        });
        scheduleOsc(graph, voiceGain, t0, jitter, {
          delaySec,
          type: "sine",
          startFreq: freq * 2,
          attackSec: 0.01,
          decaySec: 0.32,
          gain: 0.045,
          filterType: "lowpass",
          filterFreq: 2200,
        });
      }
      break;
    }

    case "offerAcquire":
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 1046,
        attackSec: 0.003,
        decaySec: 0.19,
        gain: 0.1,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.065,
        type: "sine",
        startFreq: 1318,
        attackSec: 0.003,
        decaySec: 0.19,
        gain: 0.1,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 1800,
        q: 1.5,
        attackSec: 0.003,
        decaySec: 0.05,
        gain: 0.1,
      });
      break;

    case "marchLaunch":
      // Deep resonant brass horn fifth (D3 + A3 + D4 shimmer) paired with a crisp map unfurl (~480ms).
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 146.83,
        attackSec: 0.03,
        decaySec: 0.45,
        gain: 0.24,
        filterType: "lowpass",
        filterFreq: 1150,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.025,
        type: "sawtooth",
        startFreq: 220.0,
        attackSec: 0.035,
        decaySec: 0.42,
        gain: 0.12,
        filterType: "lowpass",
        filterFreq: 1150,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.05,
        type: "triangle",
        startFreq: 293.66,
        attackSec: 0.04,
        decaySec: 0.38,
        gain: 0.08,
        filterType: "lowpass",
        filterFreq: 1500,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 680,
        endFreq: 1750,
        q: 1.0,
        attackSec: 0.015,
        decaySec: 0.28,
        gain: 0.16,
      });
      break;

    case "pageTurn":
      // Soft bandpass parchment page-turn sweep (850 -> 1850Hz, ~90ms).
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 850,
        endFreq: 1850,
        q: 1.2,
        attackSec: 0.008,
        decaySec: 0.082,
        gain: 0.11,
      });
      break;

    case "combatEnter":
      // Layered metallic sword-clash ring + deep war-horn fifth + heavy sub war-drum thud (~420ms).
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 3400,
        endFreq: 1200,
        q: 2.8,
        attackSec: 0.004,
        decaySec: 0.22,
        gain: 0.25,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.008,
        type: "sine",
        startFreq: 2180,
        endFreq: 1740,
        attackSec: 0.002,
        decaySec: 0.26,
        gain: 0.06,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 118,
        endFreq: 42,
        attackSec: 0.004,
        decaySec: 0.36,
        gain: 0.38,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.02,
        type: "sawtooth",
        startFreq: 146.83,
        endFreq: 142,
        attackSec: 0.02,
        decaySec: 0.38,
        gain: 0.11,
        filterType: "lowpass",
        filterFreq: 720,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.035,
        type: "triangle",
        startFreq: 220,
        endFreq: 212,
        attackSec: 0.025,
        decaySec: 0.36,
        gain: 0.1,
        filterType: "lowpass",
        filterFreq: 860,
      });
      break;

    case "enemySlam":
      // Heavy muted oak-and-iron war-piece slam thud (~115ms).
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 140,
        endFreq: 52,
        attackSec: 0.002,
        decaySec: 0.11,
        gain: 0.22,
      });
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 680,
        q: 1.6,
        attackSec: 0.002,
        decaySec: 0.045,
        gain: 0.09,
      });
      break;

    case "combatPhaseShift":
      // Crisp muted brass tick signaling phase advance (~90ms).
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "triangle",
        startFreq: 740,
        endFreq: 520,
        attackSec: 0.003,
        decaySec: 0.087,
        gain: 0.085,
        filterType: "bandpass",
        filterFreq: 1200,
        filterQ: 2.2,
      });
      break;

    case "drawerOpen":
      // Filtered vellum rustle sweeping upward (~95ms).
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 1100,
        endFreq: 1600,
        q: 1.3,
        attackSec: 0.006,
        decaySec: 0.089,
        gain: 0.095,
      });
      break;

    case "drawerClose":
      // Lower vellum settle sweeping downward (~75ms).
      scheduleNoise(graph, voiceGain, t0, jitter, {
        filterType: "bandpass",
        startFreq: 1200,
        endFreq: 750,
        q: 1.3,
        attackSec: 0.005,
        decaySec: 0.07,
        gain: 0.085,
      });
      break;

    case "roundAdvance":
      // Soft antique bell chime fifth (C5 + G5) for same-sky round increments (~340ms).
      scheduleOsc(graph, voiceGain, t0, jitter, {
        type: "sine",
        startFreq: 523.25,
        attackSec: 0.006,
        decaySec: 0.334,
        gain: 0.1,
      });
      scheduleOsc(graph, voiceGain, t0, jitter, {
        delaySec: 0.035,
        type: "sine",
        startFreq: 783.99,
        attackSec: 0.006,
        decaySec: 0.305,
        gain: 0.07,
      });
      break;
  }

  if (voiceGain.activeChildren === 0) {
    try {
      voiceGain.node.disconnect();
    } catch {
      // Ignore cleanup errors on closed context
    }
  }
  return true;
}

/** Diagnostic/test helper: inspect current Web Audio singleton state without mutating it. */
export function getAudioSynthDebugState(): {
  readonly hasContext: boolean;
  readonly hasNoiseBuffer: boolean;
  readonly hasCompressor: boolean;
  readonly masterGainValue: number;
  readonly decodedBufferCount: number;
} {
  return {
    hasContext: audioCtx !== null,
    hasNoiseBuffer: sharedNoiseBuffer !== null,
    hasCompressor: compressorNode !== null,
    masterGainValue: masterGainNode ? masterGainNode.gain.value : currentMasterGain,
    decodedBufferCount: decodedBufferCache.size,
  };
}

/** Test-only reset for Web Audio singleton and decoded buffer cache. */
export function resetAudioSynthForTests(): void {
  if (unlockHandler && typeof window !== "undefined") {
    window.removeEventListener("pointerdown", unlockHandler, true);
    window.removeEventListener("keydown", unlockHandler, true);
  }
  unlockHandler = null;
  unlockListenersInstalled = false;
  if (audioCtx && typeof audioCtx.close === "function") {
    try {
      void audioCtx.close();
    } catch {
      // Ignore close errors in mock contexts
    }
  }
  audioCtx = null;
  masterGainNode = null;
  compressorNode = null;
  sharedNoiseBuffer = null;
  currentMasterGain = 1.0;
  decodedBufferCache.clear();
  pendingDecodes.clear();
}
