/**
 * Shared hero presentation metadata and scenario display helpers for Setup,
 * JoinGame, and LobbyScreen components.
 */

import type { HeroId } from "@mage-knight/shared";
import {
  HERO_ARYTHEA,
  HERO_BRAEVALAR,
  HERO_GOLDYX,
  HERO_KRANG,
  HERO_LORE,
  HERO_NAMES,
  HERO_NOROWAS,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  SCENARIO_DISPLAY_NAMES,
  type ScenarioId,
} from "@mage-knight/shared";

export type ManaAffinity =
  | typeof MANA_RED
  | typeof MANA_BLUE
  | typeof MANA_GREEN
  | typeof MANA_WHITE;

/**
 * Short title + mana affinity aren't tracked in @mage-knight/shared today
 * (HERO_LORE.title is a full display line, e.g. "Arythea, the Blood Cultist").
 */
export const HERO_SHORT_TITLE: Record<HeroId, string> = {
  [HERO_ARYTHEA]: "the Blood Cultist",
  [HERO_TOVAK]: "Head of the Ninth Circle",
  [HERO_GOLDYX]: "Mightiest of the Draconum",
  [HERO_NOROWAS]: "Greatest of the Elf-Lords",
  [HERO_WOLFHAWK]: "the Silent Blade",
  [HERO_KRANG]: "the Reforged Shaman",
  [HERO_BRAEVALAR]: "the Storm Druid",
};

export const HERO_MANA: Record<HeroId, ManaAffinity> = {
  [HERO_ARYTHEA]: MANA_RED,
  [HERO_TOVAK]: MANA_BLUE,
  [HERO_GOLDYX]: MANA_GREEN,
  [HERO_NOROWAS]: MANA_WHITE,
  [HERO_WOLFHAWK]: MANA_RED,
  [HERO_KRANG]: MANA_GREEN,
  [HERO_BRAEVALAR]: MANA_BLUE,
};

export const MANA_LABEL: Record<ManaAffinity, string> = {
  [MANA_RED]: "Red affinity",
  [MANA_BLUE]: "Blue affinity",
  [MANA_GREEN]: "Green affinity",
  [MANA_WHITE]: "White affinity",
};

export interface HeroPortalColors {
  readonly primary: number;
  readonly secondary: number;
  readonly glow: number;
  readonly energy: number;
}

export interface HeroColorPalette {
  readonly shieldFill: number;
  readonly shieldHex: string;
  readonly portal: HeroPortalColors;
}

/**
 * Single canonical per-hero color palette shared across shield tokens,
 * shield UI swatches, and hero portal emergence effects.
 */
export const HERO_COLOR_PALETTE: Record<HeroId, HeroColorPalette> = {
  [HERO_ARYTHEA]: {
    shieldFill: 0xb52b2b,
    shieldHex: "#c93b3b",
    portal: {
      primary: 0x8b1a1a,
      secondary: 0xcc3333,
      glow: 0x4a0a0a,
      energy: 0xff6666,
    },
  },
  [HERO_TOVAK]: {
    shieldFill: 0x3b6fa8,
    shieldHex: "#4d86c4",
    portal: {
      primary: 0x6b6b2a,
      secondary: 0x9a9a3a,
      glow: 0x3a3a15,
      energy: 0xcccc66,
    },
  },
  [HERO_GOLDYX]: {
    shieldFill: 0x2f8a5b,
    shieldHex: "#3ca670",
    portal: {
      primary: 0x4a6a7a,
      secondary: 0x7a9aaa,
      glow: 0x2a3a4a,
      energy: 0x99ccdd,
    },
  },
  [HERO_NOROWAS]: {
    shieldFill: 0xb89a3d,
    shieldHex: "#d1b34f",
    portal: {
      primary: 0x3a5a5a,
      secondary: 0x5a8a8a,
      glow: 0x1a2a2a,
      energy: 0x88bbbb,
    },
  },
  [HERO_WOLFHAWK]: {
    shieldFill: 0x8e59b5,
    shieldHex: "#a56fd1",
    portal: {
      primary: 0x8a6a5a,
      secondary: 0xaa8a7a,
      glow: 0x4a3a2a,
      energy: 0xddaa99,
    },
  },
  [HERO_KRANG]: {
    shieldFill: 0xc26a2b,
    shieldHex: "#d97e3b",
    portal: {
      primary: 0x8a4a1a,
      secondary: 0xc26a2b,
      glow: 0x4a240a,
      energy: 0xf09a4a,
    },
  },
  [HERO_BRAEVALAR]: {
    shieldFill: 0x2c8a8a,
    shieldHex: "#3aa6a6",
    portal: {
      primary: 0x2a5a4a,
      secondary: 0x4a8a7a,
      glow: 0x1a3a2a,
      energy: 0x77aa99,
    },
  },
};

export interface HeroSignatureCard {
  readonly name: string;
  readonly expansionNote?: string;
}

export interface HeroProfile {
  readonly baseArmor: number;
  readonly handLimit: number;
  readonly startingDeckSize: number;
  readonly signatureCards: readonly [HeroSignatureCard, HeroSignatureCard];
  readonly playstyle: string;
}

/** Canonical Level 1 starting profile & signature cards (matches mk-data/src/heroes.rs). */
export const HERO_BASE_ARMOR = 2 as const;
export const HERO_BASE_HAND_LIMIT = 5 as const;
export const HERO_STARTING_DECK_SIZE = 16 as const;

export const HERO_PROFILE: Record<HeroId, HeroProfile> = {
  [HERO_ARYTHEA]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "Battle Versatility" },
      { name: "Mana Pull", expansionNote: "Lost Legion" },
    ],
    playstyle: "Versatile battle-mage who channels dark mana and wounds into raw power.",
  },
  [HERO_TOVAK]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "Cold Toughness" },
      { name: "Instinct", expansionNote: "Lost Legion" },
    ],
    playstyle: "Stalwart defender with strong elemental blocks and dependable combat turns.",
  },
  [HERO_GOLDYX]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "Will Focus" },
      { name: "Crystal Joy", expansionNote: "Lost Legion" },
    ],
    playstyle: "Crystal-forging draconum who amplifies cards and builds deep mana reserves.",
  },
  [HERO_NOROWAS]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "Noble Manners" },
      { name: "Rejuvenate", expansionNote: "Lost Legion" },
    ],
    playstyle: "Elven commander who excels at Influence, healing, and rallying strong units.",
  },
  [HERO_WOLFHAWK]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "Swift Reflexes" },
      { name: "Tirelessness" },
    ],
    playstyle: "Agile lone blade specializing in swift movement, ranged strikes, and solo tempo.",
  },
  [HERO_KRANG]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "Savage Harvesting" },
      { name: "Ruthless Coercion" },
    ],
    playstyle: "Fierce orc shaman trading reputation and rough terrain for explosive aggression.",
  },
  [HERO_BRAEVALAR]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      { name: "One with the Land" },
      { name: "Druidic Paths" },
    ],
    playstyle: "Storm druid who bends difficult terrain and nature magic to outmaneuver foes.",
  },
};

export interface HeroMeta {
  readonly name: string;
  readonly title: string;
  readonly mana: ManaAffinity;
  readonly flavor: string;
  readonly baseArmor: number;
  readonly handLimit: number;
  readonly startingDeckSize: number;
  readonly signatureCards: readonly [HeroSignatureCard, HeroSignatureCard];
  readonly playstyle: string;
}

export function metaFor(heroId: HeroId): HeroMeta {
  const profile = HERO_PROFILE[heroId];
  return {
    name: HERO_NAMES[heroId],
    title: HERO_SHORT_TITLE[heroId],
    mana: HERO_MANA[heroId],
    flavor: HERO_LORE[heroId].flavorText,
    baseArmor: profile.baseArmor,
    handLimit: profile.handLimit,
    startingDeckSize: profile.startingDeckSize,
    signatureCards: profile.signatureCards,
    playstyle: profile.playstyle,
  };
}

/** The start of a longer text, cut only where a sentence ends. */
export function openingSentences(text: string, maxLength: number): string {
  const sentences = text.split(/(?<=[.?!])\s+/);
  let opening = sentences[0] ?? "";
  for (const sentence of sentences.slice(1)) {
    if (opening.length + 1 + sentence.length > maxLength) break;
    opening += ` ${sentence}`;
  }
  return opening;
}

export function getHeroDisplayName(heroId: string): string {
  if (heroId in HERO_NAMES) {
    return HERO_NAMES[heroId as HeroId];
  }
  return heroId;
}

export function getScenarioDisplayTitle(scenarioId: string): string {
  if (scenarioId in SCENARIO_DISPLAY_NAMES) {
    return SCENARIO_DISPLAY_NAMES[scenarioId as ScenarioId];
  }
  return scenarioId
    .split("_")
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}
