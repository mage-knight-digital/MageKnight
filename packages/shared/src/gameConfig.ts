/**
 * Game configuration types
 *
 * GameConfig is passed from the setup screen to the game server
 * to initialize a game with specific player and hero selections.
 */

import { formatTimeOfDay } from "./events/narrateRustEvent.js";
import type { HeroId } from "./hero.js";
import type { ExpansionId, RampageVariant, ScenarioId, TeamId } from "./scenarios.js";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT, type TimeOfDay } from "./stateConstants.js";

export const GAME_LAUNCH_MODE_SOLO = "solo" as const;
export const GAME_LAUNCH_MODE_HOTSEAT = "hotseat" as const;
export const GAME_LAUNCH_MODE_ONLINE = "online" as const;

export type GameLaunchMode =
  | typeof GAME_LAUNCH_MODE_SOLO
  | typeof GAME_LAUNCH_MODE_HOTSEAT
  | typeof GAME_LAUNCH_MODE_ONLINE;

export const GAME_SEAT_CONTROLLER_LOCAL = "local" as const;

export type GameSeatController = typeof GAME_SEAT_CONTROLLER_LOCAL;

export const VARIANT_LABEL_RANDOM_CITIES = "Random Cities" as const;
export const VARIANT_LABEL_RANDOM_TILE_ORIENTATION = "Random Tile Orientation" as const;
export const VARIANT_LABEL_AMBUSH = "Ambush" as const;
export const VARIANT_LABEL_AMBUSH_FULL = "Ambush Variant" as const;
export const VARIANT_LABEL_CONTROL_OVER_OFFERS = "Control Over the Offers" as const;
export const VARIANT_LABEL_HIGHER_LEVEL_START = "Higher-Level Start" as const;
export const VARIANT_LABEL_ACTION_UPGRADES = "Action Upgrades" as const;
export const VARIANT_ACTION_UPGRADES_HINT =
  "Heroes strengthen faster with Action Upgrades — consider raising city levels for a tougher challenge." as const;
export const VARIANT_LABEL_DRAFT_AT_START = "Drafting at the Start" as const;
export const VARIANT_LABEL_MAGICAL_SEALS = "Magical Seals" as const;
export const VARIANT_LABEL_GHOSTLY_ATTACKS = "Ghostly Attacks" as const;
export const MAGICAL_SEALS_MILD = "mild" as const;
export const MAGICAL_SEALS_HEAVY = "heavy" as const;
export const VARIANT_LABEL_ENVY_AND_PITY = "Envy & Pity" as const;
export const ENVY_AND_PITY_NORMAL = "normal" as const;
export const ENVY_AND_PITY_INTENSE = "intense" as const;
export const VARIANT_LABEL_AUCTION_HEROES = "Auctioning the Heroes" as const;

export type MagicalSealsVariant = typeof MAGICAL_SEALS_MILD | typeof MAGICAL_SEALS_HEAVY;
export type EnvyAndPityVariant = typeof ENVY_AND_PITY_NORMAL | typeof ENVY_AND_PITY_INTENSE;

/** Shared configuration for competitive catch-up variants (#503, #504, #505). */
export interface CompetitiveVariantsConfig {
  readonly magicalSeals?: MagicalSealsVariant | null;
  readonly ghostlyAttacks?: boolean;
  readonly envyAndPity?: EnvyAndPityVariant | null;
}

export function isMagicalSealsVariant(value: unknown): value is MagicalSealsVariant {
  return value === MAGICAL_SEALS_MILD || value === MAGICAL_SEALS_HEAVY;
}

export function formatMagicalSealsLabel(variant: MagicalSealsVariant): string {
  return variant === MAGICAL_SEALS_HEAVY ? "Heavy" : "Mild";
}

export function isEnvyAndPityVariant(value: unknown): value is EnvyAndPityVariant {
  return value === ENVY_AND_PITY_NORMAL || value === ENVY_AND_PITY_INTENSE;
}

export function formatEnvyAndPityLabel(variant: EnvyAndPityVariant): string {
  return variant === ENVY_AND_PITY_INTENSE ? "Intense" : "Normal";
}

export function normalizeCompetitiveVariants(
  variants?: CompetitiveVariantsConfig | null
): CompetitiveVariantsConfig | undefined {
  if (!variants) return undefined;
  const out: {
    magicalSeals?: MagicalSealsVariant;
    ghostlyAttacks?: boolean;
    envyAndPity?: EnvyAndPityVariant;
  } = {};
  if (variants.magicalSeals) out.magicalSeals = variants.magicalSeals;
  if (variants.ghostlyAttacks) out.ghostlyAttacks = true;
  if (variants.envyAndPity) out.envyAndPity = variants.envyAndPity;
  return Object.keys(out).length > 0 ? out : undefined;
}

export const VARIANT_LABEL_NO_INTERACTIVE_SPELLS = "No Interactive Spells" as const;
export const VARIANT_LABEL_NO_INTERACTIVE_SKILLS = "No Interactive Skills" as const;
export const VARIANT_LABEL_NO_PVP_COMBAT = "No PvP Combat" as const;
export const VARIANT_LABEL_FRIENDLY_MANA = "Friendly Mana" as const;

export interface FriendlyGameVariants {
  readonly noInteractiveSpells: boolean;
  readonly noInteractiveSkills: boolean;
  readonly noPvpCombat: boolean;
  readonly friendlyMana: boolean;
}

export type FriendlyGameVariantKey = keyof FriendlyGameVariants;

export const DEFAULT_FRIENDLY_VARIANTS: FriendlyGameVariants = {
  noInteractiveSpells: false,
  noInteractiveSkills: false,
  noPvpCombat: false,
  friendlyMana: false,
};

export function hasAnyFriendlyVariant(variants?: FriendlyGameVariants): boolean {
  if (!variants) return false;
  return (
    variants.noInteractiveSpells ||
    variants.noInteractiveSkills ||
    variants.noPvpCombat ||
    variants.friendlyMana
  );
}

export function formatFriendlyVariantLabels(variants?: FriendlyGameVariants): string[] {
  if (!variants) return [];
  const labels: string[] = [];
  if (variants.noInteractiveSpells) labels.push(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
  if (variants.noInteractiveSkills) labels.push(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);
  if (variants.noPvpCombat) labels.push(VARIANT_LABEL_NO_PVP_COMBAT);
  if (variants.friendlyMana) labels.push(VARIANT_LABEL_FRIENDLY_MANA);
  return labels;
}

export const MAP_SHAPE_WEDGE = "wedge" as const;
export const MAP_SHAPE_OPEN3 = "open3" as const;
export const MAP_SHAPE_OPEN4 = "open4" as const;
export const MAP_SHAPE_OPEN5 = "open5" as const;
export const MAP_SHAPE_OPEN = "open" as const;
export const MAP_SHAPE_PREDEFINED = "predefined" as const;

export const CUSTOM_MAP_SHAPES = [
  MAP_SHAPE_WEDGE,
  MAP_SHAPE_OPEN3,
  MAP_SHAPE_OPEN4,
  MAP_SHAPE_OPEN5,
] as const;

export type MapShapeId = (typeof CUSTOM_MAP_SHAPES)[number];

export const MAP_SHAPE_LABELS: Readonly<Record<MapShapeId, string>> = {
  [MAP_SHAPE_WEDGE]: "Wedge",
  [MAP_SHAPE_OPEN3]: "Open (3 cols)",
  [MAP_SHAPE_OPEN4]: "Open (4 cols)",
  [MAP_SHAPE_OPEN5]: "Open (5 cols)",
};

/** Optional overrides for a scenario's map shape and per-type tile counts. */
export interface CustomMapConfig {
  readonly mapShape?: MapShapeId;
  readonly countrysideTileCount?: number;
  readonly coreTileCount?: number;
  readonly cityTileCount?: number;
}

export function hasCustomMapOverride(customMap?: CustomMapConfig): customMap is CustomMapConfig {
  return Boolean(
    customMap &&
      (customMap.mapShape !== undefined ||
        customMap.countrysideTileCount !== undefined ||
        customMap.coreTileCount !== undefined ||
        customMap.cityTileCount !== undefined)
  );
}

/** Concise human-readable summary of a custom map override for review and lobby UIs. */
export function formatCustomMapSummary(customMap: {
  readonly mapShape?: string | null;
  readonly countrysideTileCount?: number | null;
  readonly coreTileCount?: number | null;
  readonly cityTileCount?: number | null;
}): string {
  const parts: string[] = [];
  if (customMap.mapShape) {
    const normalized =
      customMap.mapShape === MAP_SHAPE_OPEN ? MAP_SHAPE_OPEN5 : customMap.mapShape;
    parts.push(MAP_SHAPE_LABELS[normalized as MapShapeId] ?? customMap.mapShape);
  }
  if (customMap.countrysideTileCount != null) {
    parts.push(`${customMap.countrysideTileCount} CS`);
  }
  if (customMap.coreTileCount != null) {
    parts.push(`${customMap.coreTileCount} Core`);
  }
  if (customMap.cityTileCount != null) {
    parts.push(`${customMap.cityTileCount} ${customMap.cityTileCount === 1 ? "City" : "Cities"}`);
  }
  return parts.join(" · ");
}
/** Minimum valid starting level for the Higher-Level Start variant. */
export const MIN_HIGHER_LEVEL = 2 as const;
/** Maximum valid starting level for the Higher-Level Start variant. */
export const MAX_HIGHER_LEVEL = 10 as const;
/** Default Influence per starting level for the Higher-Level Start variant. */
export const DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL = 6 as const;
/** Maximum Influence per starting level for the Higher-Level Start variant. */
export const MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL = 20 as const;

export function isValidHigherLevel(level: number): boolean {
  return Number.isInteger(level) && level >= MIN_HIGHER_LEVEL && level <= MAX_HIGHER_LEVEL;
}

export function isValidHigherLevelInfluencePerLevel(value: number): boolean {
  return (
    Number.isInteger(value) &&
    value >= 0 &&
    value <= MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL
  );
}
/** Minimum valid standard city level (`Megapolis` uses `MIN_MEGAPOLIS_LEVEL..=MAX_MEGAPOLIS_LEVEL`). */
export const MIN_CITY_LEVEL = 1 as const;
/** Maximum valid standard city level (`Megapolis` uses `MIN_MEGAPOLIS_LEVEL..=MAX_MEGAPOLIS_LEVEL`). */
export const MAX_CITY_LEVEL = 11 as const;

export const VARIANT_LABEL_MEGAPOLIS = "Megapolis" as const;
export const MIN_MEGAPOLIS_LEVEL = 2 as const;
export const MAX_MEGAPOLIS_LEVEL = 24 as const;
export const DEFAULT_MEGAPOLIS_LEVEL = 12 as const;

export interface MegapolisConfig {
  readonly count: number;
  readonly level: number;
  readonly secondLevel?: number;
}

export function isValidCityLevel(level: number): boolean {
  return Number.isInteger(level) && level >= MIN_CITY_LEVEL && level <= MAX_CITY_LEVEL;
}

export function isValidMegapolisLevel(level: number): boolean {
  return Number.isInteger(level) && level >= MIN_MEGAPOLIS_LEVEL && level <= MAX_MEGAPOLIS_LEVEL;
}

export function isValidMegapolisConfig(megapolis: MegapolisConfig): boolean {
  if (megapolis.count !== 1 && megapolis.count !== 2) return false;
  if (!isValidMegapolisLevel(megapolis.level)) return false;
  if (megapolis.secondLevel !== undefined) {
    if (megapolis.count !== 2 || !isValidMegapolisLevel(megapolis.secondLevel)) {
      return false;
    }
  }
  return true;
}

export const DAY_NIGHT_MODE_STANDARD = "standard" as const;
export const DAY_NIGHT_MODE_ALL_DAY = "all_day" as const;
export const DAY_NIGHT_MODE_ALL_NIGHT = "all_night" as const;
export const DAY_NIGHT_MODE_NIGHT_ARRIVAL = "night_arrival" as const;
export const DAY_NIGHT_MODE_DARKNESS_IS_COMING = "darkness_is_coming" as const;
export const DAY_NIGHT_MODE_CUSTOM = "custom" as const;

export const DEFAULT_CUSTOM_DAY_NIGHT_PATTERN: readonly TimeOfDay[] = [
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
];

const NIGHT_ARRIVAL_DAY_NIGHT_PATTERN: readonly TimeOfDay[] = [
  TIME_OF_DAY_NIGHT,
  TIME_OF_DAY_DAY,
];

export type DayNightMode =
  | typeof DAY_NIGHT_MODE_STANDARD
  | typeof DAY_NIGHT_MODE_ALL_DAY
  | typeof DAY_NIGHT_MODE_ALL_NIGHT
  | typeof DAY_NIGHT_MODE_NIGHT_ARRIVAL
  | typeof DAY_NIGHT_MODE_DARKNESS_IS_COMING
  | typeof DAY_NIGHT_MODE_CUSTOM;

export type DayNightSequenceConfig =
  | { readonly mode: typeof DAY_NIGHT_MODE_STANDARD }
  | { readonly mode: typeof DAY_NIGHT_MODE_ALL_DAY }
  | { readonly mode: typeof DAY_NIGHT_MODE_ALL_NIGHT }
  | { readonly mode: typeof DAY_NIGHT_MODE_NIGHT_ARRIVAL; readonly rerollInitialMana: boolean }
  | { readonly mode: typeof DAY_NIGHT_MODE_DARKNESS_IS_COMING }
  | { readonly mode: typeof DAY_NIGHT_MODE_CUSTOM; readonly pattern: readonly TimeOfDay[] };

export type NonStandardDayNightSequenceConfig = Exclude<
  DayNightSequenceConfig,
  { readonly mode: typeof DAY_NIGHT_MODE_STANDARD }
>;

export function getNonStandardDayNightSequence(
  sequence?: DayNightSequenceConfig
): NonStandardDayNightSequenceConfig | undefined {
  return sequence && sequence.mode !== DAY_NIGHT_MODE_STANDARD ? sequence : undefined;
}

/** Training drills (`serverScenario`) do not support custom Day/Night sequences. */
export function supportsDayNightSequence(config: {
  readonly serverScenario?: string | undefined;
}): boolean {
  return !config.serverScenario;
}

/** Display label for a scenario's length fact (e.g. `6` → `"6 rounds"`). */
export function formatScenarioRounds(rounds: number | string): string {
  return typeof rounds === "number" ? `${rounds} ${rounds === 1 ? "round" : "rounds"}` : rounds;
}

/**
 * Expand a repeating Day/Night pattern across `roundCount` rounds
 * (empty pattern falls back to Day, matching Rust).
 */
function expandRepeatingDayNightPattern(
  pattern: readonly TimeOfDay[],
  roundCount: number
): TimeOfDay[] {
  if (!Number.isFinite(roundCount) || roundCount <= 0) {
    return [];
  }
  const count = Math.floor(roundCount);
  if (pattern.length === 0) {
    return Array.from({ length: count }, () => TIME_OF_DAY_DAY);
  }
  return Array.from({ length: count }, (_, index) => pattern[index % pattern.length]!);
}

/**
 * Expand a Day/Night sequence's Setup UI round preview across `roundCount` rounds
 * for variants that display a round preview (`Night Arrival` and `Custom`).
 */
export function expandDayNightSequencePreview(
  sequence: DayNightSequenceConfig,
  roundCount: number
): TimeOfDay[] {
  switch (sequence.mode) {
    case DAY_NIGHT_MODE_NIGHT_ARRIVAL:
      return expandRepeatingDayNightPattern(NIGHT_ARRIVAL_DAY_NIGHT_PATTERN, roundCount);
    case DAY_NIGHT_MODE_CUSTOM:
      return expandRepeatingDayNightPattern(sequence.pattern, roundCount);
    case DAY_NIGHT_MODE_STANDARD:
    case DAY_NIGHT_MODE_ALL_DAY:
    case DAY_NIGHT_MODE_ALL_NIGHT:
    case DAY_NIGHT_MODE_DARKNESS_IS_COMING:
      return [];
  }
}

export function formatDayNightSequenceSummary(sequence?: DayNightSequenceConfig): string {
  const nonStandard = getNonStandardDayNightSequence(sequence);
  if (!nonStandard) {
    return "Standard (Day / Night)";
  }
  switch (nonStandard.mode) {
    case DAY_NIGHT_MODE_ALL_DAY:
      return "All Day";
    case DAY_NIGHT_MODE_ALL_NIGHT:
      return "All Night";
    case DAY_NIGHT_MODE_NIGHT_ARRIVAL:
      return nonStandard.rerollInitialMana
        ? "Night Arrival (reroll Gold/Black)"
        : "Night Arrival (standard mana)";
    case DAY_NIGHT_MODE_DARKNESS_IS_COMING:
      return "Darkness is Coming";
    case DAY_NIGHT_MODE_CUSTOM: {
      if (nonStandard.pattern.length === 0) {
        return "Custom";
      }
      const labels = nonStandard.pattern.map(formatTimeOfDay);
      return `Custom (${labels.join(", ")})`;
    }
  }
}

export interface GameSeatConfig {
  readonly playerId: string;
  readonly heroId: HeroId;
  readonly controller: GameSeatController;
  readonly team?: TeamId;
}

/**
 * Configuration for initializing a game.
 * Created by the setup screen and passed to GameServer.initializeGame().
 */
export interface GameConfig {
  /** Launch flow for this game. */
  readonly launchMode: GameLaunchMode;

  /** Player IDs (e.g., ["player1", "player2"]) */
  readonly playerIds: readonly string[];

  /** Hero IDs corresponding to each player (same length as playerIds) */
  readonly heroIds: readonly HeroId[];

  /** Explicit player seats. Kept shape-compatible with future lobby joins. */
  readonly seats: readonly GameSeatConfig[];

  /** Scenario to play */
  readonly scenarioId: ScenarioId;

  /** Optional Rust server scenario preset. Omitted for the default full game. */
  readonly serverScenario?: string;

  /** Optional city level override (1-11). Defaults to scenario's defaultCityLevel. */
  readonly cityLevel?: number;

  /** Enabled expansions for this game (defaults to base game only). */
  readonly enabledExpansions?: readonly ExpansionId[];

  /** Optional Day/Night sequence override (defaults to standard alternating Day/Night). */
  readonly dayNightSequence?: DayNightSequenceConfig;

  /** Optional Full Cooperation Balanced Development scoring variant (`coop_lowest_only`). */
  readonly balancedDevelopment?: boolean;

  /** Optional Shades of Tezla "Just Fame" variant (no faction tokens, +1 Fame per faction enemy). */
  readonly justFameVariant?: boolean;

  /** Optional Random Cities variant (draw city color randomly from a shuffled pool on reveal). */
  readonly randomCities?: boolean;

  /** Optional Random Tile Orientation variant (roll uniform 0..=5 rotation on reveal). */
  readonly randomTileOrientation?: boolean;

  /** Optional Shades of Tezla Ambush Variant (all non-starting-tile rampaging enemies gain Ambush). */
  readonly ambushVariant?: boolean;
  /** Optional Shades of Tezla Pursuit Variant (rampaging enemies on newly revealed tiles pursue the revealing player). */
  readonly pursuitVariant?: boolean;
  /** Optional More Deckbuilding variant: end-of-Night Action Upgrades (#492). */
  readonly actionUpgrades?: boolean;
  /** Optional Interactive Combat multiplayer variant (#488). */
  readonly interactiveCombatEnabled?: boolean;
  /** Optional Lost Legion variant: replace a city tile with Volkare's Camp. */
  readonly volkareCampTile?:
    | "excluded"
    | "city_replacement_guaranteed"
    | "city_replacement_final_challenge"
    | "city_replacement_random";
  /** Optional Rampage! / More Rampage! side-quest variant. */
  readonly rampageVariant?: RampageVariant;
  /** Optional Lost Legion solo variant: allow removing the middle card of Spell/AA offers at round end. */
  readonly controlOverOffers?: boolean;
  /** Optional Shades of Tezla "Starting at a Higher Level" pre-game draft variant. */
  readonly higherLevelStart?: {
    readonly startingLevel: number;
    readonly influencePerLevel?: number;
  };
  /** Optional "Drafting at the Start" (Deck Building) pre-game AA pick-and-pass variant. */
  readonly draftAtStart?: boolean;
  /** Optional Volkare's Return / Blitz independent combat difficulty level. */
  readonly volkareCombatLevel?: import("./scenarios").VolkareCombatLevel;
  /** Optional Volkare's Return / Blitz independent race difficulty level. */
  readonly volkareRaceLevel?: import("./scenarios").VolkareRaceLevel;
  /** Optional competitive catch-up variant settings (e.g. Magical Seals #503). */
  readonly variants?: CompetitiveVariantsConfig;
  /** Optional Auctioning the Heroes setup variant (#475). */
  readonly auctionHeroes?: boolean;
  /** Optional Friendly Game variant toggles (rulebook p. 14). */
  readonly friendlyVariants?: FriendlyGameVariants;
  /** Optional Megapolis (Double City) or Two Megapolis variant configuration. */
  readonly megapolis?: MegapolisConfig;
  /** Optional custom map shape and tile count overrides (ignored on training drills). */
  readonly customMap?: CustomMapConfig;
}
