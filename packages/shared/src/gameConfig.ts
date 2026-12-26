/**
 * Game configuration types
 *
 * GameConfig is passed from the setup screen to the game server
 * to initialize a game with specific player and hero selections.
 */

import { formatTimeOfDay } from "./events/narrateRustEvent.js";
import type { HeroId } from "./hero.js";
import type { ExpansionId, ScenarioId, TeamId } from "./scenarios.js";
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
export const VARIANT_LABEL_VOLKARE_CAMP = "Volkare's Camp" as const;
export const VOLKARE_CAMP_MODE_EXCLUDED = "excluded" as const;
export const VOLKARE_CAMP_MODE_REQUIRED_IN_CORE_DECK = "required_in_core_deck" as const;
export const VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED = "city_replacement_guaranteed" as const;
export const VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE =
  "city_replacement_final_challenge" as const;
export const VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM = "city_replacement_random" as const;

export type VolkareCampTileModeConfig =
  | typeof VOLKARE_CAMP_MODE_EXCLUDED
  | typeof VOLKARE_CAMP_MODE_REQUIRED_IN_CORE_DECK
  | typeof VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED
  | typeof VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE
  | typeof VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM;

export const VOLKARE_CAMP_VARIANT_MODES: readonly VolkareCampTileModeConfig[] = [
  VOLKARE_CAMP_MODE_EXCLUDED,
  VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED,
  VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE,
  VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM,
];

export const VOLKARE_CAMP_MODE_LABELS: Record<VolkareCampTileModeConfig, string> = {
  [VOLKARE_CAMP_MODE_EXCLUDED]: "Off",
  [VOLKARE_CAMP_MODE_REQUIRED_IN_CORE_DECK]: "In Core Deck",
  [VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED]: "Guaranteed",
  [VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE]: "Final Challenge",
  [VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM]: "Random",
};

export function isValidVolkareCampTileMode(value: unknown): value is VolkareCampTileModeConfig {
  return (
    value === VOLKARE_CAMP_MODE_EXCLUDED ||
    value === VOLKARE_CAMP_MODE_REQUIRED_IN_CORE_DECK ||
    value === VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED ||
    value === VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE ||
    value === VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM
  );
}

/** True for Volkare's Camp modes that replace a city tile and require Lost Legion. */
export function isVolkareCampCityReplacementMode(
  mode: VolkareCampTileModeConfig | undefined
): boolean {
  return (
    mode === VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED ||
    mode === VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE ||
    mode === VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM
  );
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
/** Minimum valid standard city level (Megapolis 2-24 is out of scope). */
export const MIN_CITY_LEVEL = 1 as const;
/** Maximum valid standard city level (Megapolis 2-24 is out of scope). */
export const MAX_CITY_LEVEL = 11 as const;

export function isValidCityLevel(level: number): boolean {
  return Number.isInteger(level) && level >= MIN_CITY_LEVEL && level <= MAX_CITY_LEVEL;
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
  /** Optional Lost Legion solo variant: allow removing the middle card of Spell/AA offers at round end. */
  readonly controlOverOffers?: boolean;
  /** Optional Shades of Tezla "Starting at a Higher Level" pre-game draft variant. */
  readonly higherLevelStart?: {
    readonly startingLevel: number;
    readonly influencePerLevel?: number;
  };
  /** Optional Lost Legion "Volkare's Camp in Place of a City" variant mode. */
  readonly volkareCampTile?: VolkareCampTileModeConfig;
}
