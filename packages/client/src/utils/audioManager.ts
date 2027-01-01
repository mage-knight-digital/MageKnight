/**
 * Audio manager for game sound effects.
 *
 * - Existing 14 WAV assets (`cardHover`, `cardDeal`, `cardPlay`) are upgraded to
 *   Web Audio `AudioBuffer` decoding with ±4% pitch jitter and polyphonic playback
 *   (no clipping via `currentTime = 0`), falling back gracefully to `HTMLAudioElement`
 *   when `AudioContext` is absent.
 * - Procedural tabletop foley cues synthesize cleanly via Web Audio API in `audioSynth.ts`
 *   with zero new files in `packages/client/public/`.
 * - Master volume and mute apply uniformly to both WAVs and procedural voices.
 */

import { assetUrl } from "../assets/assetPaths";
import {
  decodeAudioBuffer,
  getCachedDecodedBuffer,
  isWebAudioAvailable,
  playDecodedBuffer,
  syncMasterOutputGain,
  triggerSynthSound,
  type PlaySoundOptions,
  type SynthSoundEvent,
} from "./audioSynth";

export type WavSoundEvent = "cardHover" | "cardDeal" | "cardPlay";
export type SoundEvent = WavSoundEvent | SynthSoundEvent;
export type { PlaySoundOptions, SynthSoundEvent };

function soundSrc(file: string): string {
  return assetUrl(`audio/sounds/${file}`);
}

// All available sound files (for debug panel)
export const AVAILABLE_SOUNDS = [
  { id: "card_hover", label: "Card Slide 1", src: soundSrc("card_hover.wav") },
  { id: "card_slide_2", label: "Card Slide 2", src: soundSrc("card_slide_2.wav") },
  { id: "card_playing_0", label: "Card Playing 0", src: soundSrc("card_playing_0.wav") },
  { id: "card_playing_1", label: "Card Playing 1", src: soundSrc("card_playing_1.wav") },
  { id: "card_playing_2", label: "Card Playing 2", src: soundSrc("card_playing_2.wav") },
  { id: "card_playing_3", label: "Card Playing 3", src: soundSrc("card_playing_3.wav") },
  { id: "card_playing_4", label: "Card Playing 4", src: soundSrc("card_playing_4.wav") },
  { id: "card_deal_1", label: "Card Deal 1", src: soundSrc("card_deal_1.wav") },
  { id: "card_deal_2", label: "Card Deal 2", src: soundSrc("card_deal_2.wav") },
  { id: "card_deal_3", label: "Card Deal 3", src: soundSrc("card_deal_3.wav") },
  { id: "card_deal_4", label: "Card Deal 4", src: soundSrc("card_deal_4.wav") },
  { id: "card_deal_5", label: "Card Deal 5", src: soundSrc("card_deal_5.wav") },
  { id: "card_play", label: "Card Slap 1", src: soundSrc("card_play.wav") },
  { id: "card_slap_2", label: "Card Slap 2", src: soundSrc("card_slap_2.wav") },
] as const;

export type SoundId = (typeof AVAILABLE_SOUNDS)[number]["id"];

export interface SoundAssignment {
  soundIds: SoundId[]; // Array for random variation (empty = procedural synth for synth events)
  volume: number;
}

const WAV_EVENT_SET: ReadonlySet<SoundEvent> = new Set<WavSoundEvent>([
  "cardHover",
  "cardDeal",
  "cardPlay",
]);

export function isWavSoundEvent(event: SoundEvent): event is WavSoundEvent {
  return WAV_EVENT_SET.has(event);
}

export function isSynthSoundEvent(event: SoundEvent): event is SynthSoundEvent {
  return !WAV_EVENT_SET.has(event);
}

// Default sound assignments (can be changed via debug panel)
const defaultAssignments: Record<SoundEvent, SoundAssignment> = {
  cardHover: {
    soundIds: ["card_hover", "card_slide_2"],
    volume: 0.14,
  },
  cardDeal: {
    soundIds: ["card_deal_1", "card_deal_2", "card_deal_3"],
    volume: 0.36,
  },
  cardPlay: {
    soundIds: ["card_play"],
    volume: 0.48,
  },
  cardStage: { soundIds: [], volume: 1.0 },
  cardCancel: { soundIds: [], volume: 1.0 },
  manaInfuse: { soundIds: [], volume: 1.0 },
  manaDiceRoll: { soundIds: [], volume: 1.0 },
  tallyTick: { soundIds: [], volume: 1.0 },
  uiClick: { soundIds: [], volume: 1.0 },
  uiUndo: { soundIds: [], volume: 1.0 },
  turnSeal: { soundIds: [], volume: 1.0 },
  combatHitPhysical: { soundIds: [], volume: 1.0 },
  combatHitFire: { soundIds: [], volume: 1.0 },
  combatHitIce: { soundIds: [], volume: 1.0 },
  combatHitColdFire: { soundIds: [], volume: 1.0 },
  combatHitSiege: { soundIds: [], volume: 1.0 },
  combatBlock: { soundIds: [], volume: 1.0 },
  combatWound: { soundIds: [], volume: 1.0 },
  combatDefeat: { soundIds: [], volume: 1.0 },
  combatVictory: { soundIds: [], volume: 1.0 },
  heroStep: { soundIds: [], volume: 1.0 },
  tileReveal: { soundIds: [], volume: 1.0 },
  conquestStamp: { soundIds: [], volume: 1.0 },
  dayNightShift: { soundIds: [], volume: 1.0 },
  levelUp: { soundIds: [], volume: 1.0 },
  offerAcquire: { soundIds: [], volume: 1.0 },
  marchLaunch: { soundIds: [], volume: 1.0 },
  pageTurn: { soundIds: [], volume: 1.0 },
  combatEnter: { soundIds: [], volume: 1.0 },
  combatPhaseShift: { soundIds: [], volume: 1.0 },
  enemySlam: { soundIds: [], volume: 1.0 },
  drawerOpen: { soundIds: [], volume: 1.0 },
  drawerClose: { soundIds: [], volume: 1.0 },
  roundAdvance: { soundIds: [], volume: 1.0 },
};

function cloneAssignments(): Record<SoundEvent, SoundAssignment> {
  const copy = {} as Record<SoundEvent, SoundAssignment>;
  for (const event of Object.keys(defaultAssignments) as SoundEvent[]) {
    const def = defaultAssignments[event];
    copy[event] = { soundIds: [...def.soundIds], volume: def.volume };
  }
  return copy;
}

// Current assignments (mutable, changed via setSoundAssignment)
const currentAssignments: Record<SoundEvent, SoundAssignment> = cloneAssignments();

// Fallback cache for loaded HTMLAudioElements when Web Audio is unavailable or still decoding
const audioCache = new Map<string, HTMLAudioElement>();

// Master volume (0-1)
let masterVolume = 1.0;

// Mute state
let isMuted = false;

// Deduplicate simultaneous manaInfuse triggers (e.g., Source die/crystal spend + powered card play on same frame)
const MANA_INFUSE_DEDUP_MS = 80;
let lastManaInfuseAt = -Infinity;

// Deduplicate simultaneous levelUp triggers (e.g., HeroMat level increment + LevelUpRewardSelection mount)
const LEVEL_UP_DEDUP_MS = 400;
let lastLevelUpAt = -Infinity;

/** Reset manaInfuse dedup clock (for deterministic unit tests). */
export function resetManaInfuseDedupForTests(): void {
  lastManaInfuseAt = -Infinity;
}

/** Reset levelUp dedup clock (for deterministic unit tests). */
export function resetLevelUpDedupForTests(): void {
  lastLevelUpAt = -Infinity;
}

function getSoundSrc(soundId: SoundId): string | undefined {
  return AVAILABLE_SOUNDS.find((s) => s.id === soundId)?.src;
}

function getAudio(src: string): HTMLAudioElement {
  let audio = audioCache.get(src);
  if (!audio) {
    audio = new Audio(src);
    audio.preload = "auto";
    audioCache.set(src, audio);
  }
  return audio;
}

function playWavViaFallback(src: string, volume: number): void {
  if (typeof Audio === "undefined") return;
  const baseAudio = getAudio(src);
  // Clone when already playing so rapid overlapping triggers don't clip mid-sound
  const player =
    !baseAudio.paused && baseAudio.currentTime > 0 && typeof baseAudio.cloneNode === "function"
      ? (baseAudio.cloneNode(true) as HTMLAudioElement)
      : baseAudio;
  player.volume = Math.max(0, Math.min(1, volume));
  player.currentTime = 0;
  player.play().catch(() => {
    // Ignore play errors (e.g., user hasn't interacted with page yet)
  });
}

function playWavSource(src: string, eventVolume: number): void {
  if (isWebAudioAvailable()) {
    const decoded = getCachedDecodedBuffer(src);
    if (decoded) {
      playDecodedBuffer(decoded, eventVolume);
      return;
    }
    // Kick off Web Audio buffer decode for subsequent overlapping plays
    void decodeAudioBuffer(src);
  }
  playWavViaFallback(src, eventVolume * masterVolume);
}

/**
 * Play a sound effect by event name.
 * Optional `options` carry context like `manaColor` (for `manaInfuse`) or `isNight` (for `dayNightShift`).
 */
export function playSound(event: SoundEvent, options?: PlaySoundOptions): void {
  if (isMuted || masterVolume <= 0) return;

  if (event === "manaInfuse") {
    const now = performance.now();
    if (now - lastManaInfuseAt < MANA_INFUSE_DEDUP_MS) return;
    lastManaInfuseAt = now;
  } else if (event === "levelUp") {
    const now = performance.now();
    if (now - lastLevelUpAt < LEVEL_UP_DEDUP_MS) return;
    lastLevelUpAt = now;
  }

  const assignment = currentAssignments[event];
  if (!assignment || assignment.volume <= 0) return;

  if (isSynthSoundEvent(event) && assignment.soundIds.length === 0) {
    triggerSynthSound(event, assignment.volume, options);
    return;
  }

  if (assignment.soundIds.length === 0) return;

  const randomIndex = Math.floor(Math.random() * assignment.soundIds.length);
  const soundId = assignment.soundIds[randomIndex];
  if (!soundId) return;

  const src = getSoundSrc(soundId);
  if (!src) return;

  playWavSource(src, assignment.volume);
}

/**
 * Play a specific WAV sound by ID (for preview in debug panel).
 */
export function playSoundById(soundId: SoundId, volume = 0.5): void {
  if (isMuted || masterVolume <= 0 || volume <= 0) return;

  const src = getSoundSrc(soundId);
  if (!src) return;

  playWavSource(src, volume);
}

/**
 * Get current sound assignment for an event.
 */
export function getSoundAssignment(event: SoundEvent): SoundAssignment {
  const current = currentAssignments[event];
  return { soundIds: [...current.soundIds], volume: current.volume };
}

/**
 * Set sound assignment for an event.
 */
export function setSoundAssignment(event: SoundEvent, soundIds: SoundId[], volume?: number): void {
  currentAssignments[event] = {
    soundIds: [...soundIds],
    volume: volume ?? currentAssignments[event].volume,
  };
}

/**
 * Set volume for an event.
 */
export function setSoundVolume(event: SoundEvent, volume: number): void {
  currentAssignments[event].volume = Math.max(0, Math.min(1, volume));
}

/**
 * Reset an event to default sounds.
 */
export function resetSoundAssignment(event: SoundEvent): void {
  const def = defaultAssignments[event];
  currentAssignments[event] = { soundIds: [...def.soundIds], volume: def.volume };
}

/**
 * Reset all events to defaults.
 */
export function resetAllSoundAssignments(): void {
  for (const event of Object.keys(defaultAssignments) as SoundEvent[]) {
    resetSoundAssignment(event);
  }
}

/**
 * Set master volume (0-1) for both WAVs and procedural synth voices.
 */
export function setMasterVolume(volume: number): void {
  masterVolume = Math.max(0, Math.min(1, volume));
  syncMasterOutputGain(masterVolume, isMuted);
}

/**
 * Get current master volume.
 */
export function getMasterVolume(): number {
  return masterVolume;
}

/**
 * Toggle mute state for both WAVs and procedural synth voices.
 */
export function toggleMute(): boolean {
  isMuted = !isMuted;
  syncMasterOutputGain(masterVolume, isMuted);
  return isMuted;
}

/**
 * Set mute state directly for both WAVs and procedural synth voices.
 */
export function setMuted(muted: boolean): void {
  isMuted = muted;
  syncMasterOutputGain(masterVolume, isMuted);
}

/**
 * Check if audio is muted.
 */
export function getIsMuted(): boolean {
  return isMuted;
}

/**
 * Preload all WAV sounds (decodes into Web Audio buffers when available).
 */
export function preloadSounds(): void {
  for (const sound of AVAILABLE_SOUNDS) {
    if (isWebAudioAvailable()) {
      void decodeAudioBuffer(sound.src);
    } else if (typeof Audio !== "undefined") {
      getAudio(sound.src);
    }
  }
}

/**
 * Get all sound events (for debug panel).
 */
export function getSoundEvents(): SoundEvent[] {
  return Object.keys(defaultAssignments) as SoundEvent[];
}

/** Get WAV-backed sound events. */
export function getWavSoundEvents(): WavSoundEvent[] {
  return (Object.keys(defaultAssignments) as SoundEvent[]).filter(isWavSoundEvent);
}

/** Get procedural foley synth sound events. */
export function getSynthSoundEvents(): SynthSoundEvent[] {
  return (Object.keys(defaultAssignments) as SoundEvent[]).filter(isSynthSoundEvent);
}
