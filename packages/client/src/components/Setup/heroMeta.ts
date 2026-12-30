/**
 * Shared hero presentation metadata and scenario display helpers for Setup,
 * JoinGame, and LobbyScreen components.
 */

import type { BasicManaColor, HeroId } from "@mage-knight/shared";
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
import type { CardId } from "../../rust/types";

/** Canonical hero signature Basic Action card IDs (matches mk-data/src/cards.rs & heroes.rs). */
export const CARD_ARYTHEA_BATTLE_VERSATILITY: CardId = "arythea_battle_versatility";
export const CARD_ARYTHEA_MANA_PULL: CardId = "arythea_mana_pull";
export const CARD_TOVAK_COLD_TOUGHNESS: CardId = "tovak_cold_toughness";
export const CARD_TOVAK_INSTINCT: CardId = "tovak_instinct";
export const CARD_GOLDYX_WILL_FOCUS: CardId = "goldyx_will_focus";
export const CARD_GOLDYX_CRYSTAL_JOY: CardId = "goldyx_crystal_joy";
export const CARD_NOROWAS_NOBLE_MANNERS: CardId = "norowas_noble_manners";
export const CARD_NOROWAS_REJUVENATE: CardId = "norowas_rejuvenate";
export const CARD_WOLFHAWK_SWIFT_REFLEXES: CardId = "wolfhawk_swift_reflexes";
export const CARD_WOLFHAWK_TIRELESSNESS: CardId = "wolfhawk_tirelessness";
export const CARD_AXE_THROW: CardId = "axe_throw";
export const CARD_KRANG_SAVAGE_HARVESTING: CardId = "krang_savage_harvesting";
export const CARD_KRANG_RUTHLESS_COERCION: CardId = "krang_ruthless_coercion";
export const CARD_KRANG_BATTLE_RAGE: CardId = "krang_battle_rage";
export const CARD_BRAEVALAR_ONE_WITH_THE_LAND: CardId = "braevalar_one_with_the_land";
export const CARD_BRAEVALAR_DRUIDIC_PATHS: CardId = "braevalar_druidic_paths";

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
  readonly cardId: CardId;
  readonly name: string;
  readonly manaColor: BasicManaColor;
  readonly replacesLabel: string;
  readonly basicSummary: string;
  readonly poweredSummary: string;
  readonly expansionNote?: string;
}

export interface HeroProfile {
  readonly baseArmor: number;
  readonly handLimit: number;
  readonly startingDeckSize: number;
  readonly signatureCards: readonly HeroSignatureCard[];
  readonly playstyle: string;
}

/** Canonical Level 1 starting profile & signature cards (matches mk-data/src/heroes.rs & cards.rs). */
export const HERO_BASE_ARMOR = 2 as const;
export const HERO_BASE_HAND_LIMIT = 5 as const;
export const HERO_STARTING_DECK_SIZE = 16 as const;

export const HERO_PROFILE: Record<HeroId, HeroProfile> = {
  [HERO_ARYTHEA]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_ARYTHEA_BATTLE_VERSATILITY,
        name: "Battle Versatility",
        manaColor: MANA_RED,
        replacesLabel: "Replaces Rage",
        basicSummary: "Attack 2, Block 2, or Ranged 1",
        poweredSummary: "Attack 4, Block 4, Fire Atk/Blk 3, Ranged 3, or Siege 2",
      },
      {
        cardId: CARD_ARYTHEA_MANA_PULL,
        name: "Mana Pull",
        manaColor: MANA_WHITE,
        replacesLabel: "Replaces Mana Draw",
        basicSummary: "+1 Source die; Black counts as any color",
        poweredSummary: "Set 2 dice (incl. Black) to any color, gain 1 token each",
        expansionNote: "Lost Legion",
      },
    ],
    playstyle: "Versatile battle-mage who channels dark mana and wounds into raw power.",
  },
  [HERO_TOVAK]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_TOVAK_COLD_TOUGHNESS,
        name: "Cold Toughness",
        manaColor: MANA_BLUE,
        replacesLabel: "Replaces Determination",
        basicSummary: "Ice Attack 2 or Ice Block 3",
        poweredSummary: "Ice Block 5 (+1 per enemy icon/ability)",
      },
      {
        cardId: CARD_TOVAK_INSTINCT,
        name: "Instinct",
        manaColor: MANA_RED,
        replacesLabel: "Replaces Improvisation",
        basicSummary: "Move 2, Influence 2, Attack 2, or Block 2",
        poweredSummary: "Move 4, Influence 4, Attack 4, or Block 4",
        expansionNote: "Lost Legion",
      },
    ],
    playstyle: "Stalwart defender with strong elemental blocks and dependable combat turns.",
  },
  [HERO_GOLDYX]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_GOLDYX_WILL_FOCUS,
        name: "Will Focus",
        manaColor: MANA_GREEN,
        replacesLabel: "Replaces Concentration",
        basicSummary: "Blue, White, or Red mana, or Green crystal",
        poweredSummary: "Boost another Action card by +3",
      },
      {
        cardId: CARD_GOLDYX_CRYSTAL_JOY,
        name: "Crystal Joy",
        manaColor: MANA_BLUE,
        replacesLabel: "Replaces Crystallize",
        basicSummary: "Convert mana to crystal; reclaim 1 discard",
        poweredSummary: "Gain any basic crystal; reclaim 1 discard (incl. Wound)",
        expansionNote: "Lost Legion",
      },
    ],
    playstyle: "Crystal-forging draconum who amplifies cards and builds deep mana reserves.",
  },
  [HERO_NOROWAS]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_NOROWAS_NOBLE_MANNERS,
        name: "Noble Manners",
        manaColor: MANA_WHITE,
        replacesLabel: "Replaces Promise",
        basicSummary: "Influence 2",
        poweredSummary: "Influence 4 and +1 Reputation",
      },
      {
        cardId: CARD_NOROWAS_REJUVENATE,
        name: "Rejuvenate",
        manaColor: MANA_GREEN,
        replacesLabel: "Replaces Tranquility",
        basicSummary: "Heal 1, Draw 1, Green mana, or Ready Lv I–II Unit",
        poweredSummary: "Heal 2, Draw 2, Green crystal, or Ready Lv I–III Unit",
        expansionNote: "Lost Legion",
      },
    ],
    playstyle: "Elven commander who excels at Influence, healing, and rallying strong units.",
  },
  [HERO_WOLFHAWK]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_WOLFHAWK_SWIFT_REFLEXES,
        name: "Swift Reflexes",
        manaColor: MANA_WHITE,
        replacesLabel: "Replaces Swiftness",
        basicSummary: "Move 2",
        poweredSummary: "Ranged Attack 3 or Block 3",
      },
      {
        cardId: CARD_WOLFHAWK_TIRELESSNESS,
        name: "Tirelessness",
        manaColor: MANA_BLUE,
        replacesLabel: "Replaces Stamina",
        basicSummary: "Move 2",
        poweredSummary: "Move 4 and Draw 1 card",
      },
      {
        cardId: CARD_AXE_THROW,
        name: "Axe Throw",
        manaColor: MANA_WHITE,
        replacesLabel: "Replaces Concentration",
        basicSummary: "Move 2 or Ranged Attack 1",
        poweredSummary: "Ranged Attack 3 (+1 Fame per enemy defeated)",
      },
    ],
    playstyle: "Agile lone blade specializing in swift movement, ranged strikes, and solo tempo.",
  },
  [HERO_KRANG]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_KRANG_SAVAGE_HARVESTING,
        name: "Savage Harvesting",
        manaColor: MANA_GREEN,
        replacesLabel: "Replaces March",
        basicSummary: "Move 2",
        poweredSummary: "Move 4 and -1 Reputation",
      },
      {
        cardId: CARD_KRANG_RUTHLESS_COERCION,
        name: "Ruthless Coercion",
        manaColor: MANA_RED,
        replacesLabel: "Replaces Threaten",
        basicSummary: "Influence 2",
        poweredSummary: "Influence 7 and -2 Reputation",
      },
      {
        cardId: CARD_KRANG_BATTLE_RAGE,
        name: "Battle Rage",
        manaColor: MANA_RED,
        replacesLabel: "Replaces Rage",
        basicSummary: "Attack 2 or Block 2",
        poweredSummary: "Attack 5 and take 1 Wound",
      },
    ],
    playstyle: "Fierce orc shaman trading reputation and rough terrain for explosive aggression.",
  },
  [HERO_BRAEVALAR]: {
    baseArmor: HERO_BASE_ARMOR,
    handLimit: HERO_BASE_HAND_LIMIT,
    startingDeckSize: HERO_STARTING_DECK_SIZE,
    signatureCards: [
      {
        cardId: CARD_BRAEVALAR_ONE_WITH_THE_LAND,
        name: "One with the Land",
        manaColor: MANA_GREEN,
        replacesLabel: "Replaces March",
        basicSummary: "Move 2, Heal 1, or Block 2",
        poweredSummary: "Move 4, Heal 2, or Terrain-scaled Block",
      },
      {
        cardId: CARD_BRAEVALAR_DRUIDIC_PATHS,
        name: "Druidic Paths",
        manaColor: MANA_BLUE,
        replacesLabel: "Replaces Stamina",
        basicSummary: "Move 2 (-1 move cost on 1 hex, min 2)",
        poweredSummary: "Move 4 (-1 move cost on 1 terrain type, min 2)",
      },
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
  readonly signatureCards: readonly HeroSignatureCard[];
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
