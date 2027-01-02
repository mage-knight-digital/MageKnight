/**
 * Pre-game setup — "The Muster".
 *
 * Supports local flows (Solo / Hotseat: I. Adventure → II. Party → III. March)
 * and Online Room Creation (I. Adventure & player count → II. Your Hero → Lobby).
 *
 * IMPORTANT (do not change without updating tests):
 *   The exported pure helpers `createGameConfigForSetup` and
 *   `getSetupScenarioLaunchConfig`, the `SetupScenarioKey` union, and every
 *   entry in `SETUP_SCENARIOS` (keys, categories, min/max players,
 *   launchConfig / launchVariants → engine scenario ids) are load-bearing.
 *   `__tests__/hotseatSetup.test.tsx` imports them.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  CompetitiveVariantsConfig,
  CustomMapConfig,
  DayNightSequenceConfig,
  EnvyAndPityVariant,
  ExpansionId,
  FriendlyGameVariantKey,
  FriendlyGameVariants,
  GameConfig,
  HeroId,
  MagicalSealsVariant,
  MegapolisConfig,
  RampageVariant,
  ScenarioId,
  TeamId,
  TimeOfDay,
  VolkareCampVariantMode,
} from "@mage-knight/shared";
import {
  ALL_EXPANSIONS,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_STANDARD,
  DEFAULT_CUSTOM_DAY_NIGHT_PATTERN,
  DEFAULT_FRIENDLY_VARIANTS,
  EXPANSION_LOST_LEGION,
  EXPANSION_SHADES_OF_TEZLA,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  MAP_SHAPE_OPEN4,
  MAP_SHAPE_WEDGE,
  RAMPAGE_VARIANT_NONE,
  SCENARIO_BLITZ_CONQUEST_2P,
  SCENARIO_BLITZ_CONQUEST_3P,
  SCENARIO_BLITZ_CONQUEST_4P,
  SCENARIO_BLITZ_CONQUEST_5P,
  SCENARIO_CONQUER_AND_HOLD_2P,
  SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
  SCENARIO_CONQUER_AND_HOLD_3P,
  SCENARIO_CONQUER_AND_HOLD_3P_REVEALED,
  SCENARIO_CONQUER_AND_HOLD_4P,
  SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
  SCENARIO_DISPLAY_NAMES,
  SCENARIO_DRUID_NIGHTS_2P,
  SCENARIO_DRUID_NIGHTS_3P,
  SCENARIO_DRUID_NIGHTS_4P,
  SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P,
  SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P,
  SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P,
  SCENARIO_DRUID_NIGHTS_EPIC_2P,
  SCENARIO_DRUID_NIGHTS_EPIC_3P,
  SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P,
  SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P,
  SCENARIO_DUNGEON_LORDS_2P,
  SCENARIO_DUNGEON_LORDS_3P,
  SCENARIO_DUNGEON_LORDS_4P,
  SCENARIO_FIRST_RECONNAISSANCE,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_CONQUEST_3P,
  SCENARIO_FULL_CONQUEST_4P,
  SCENARIO_FULL_CONQUEST_5P,
  SCENARIO_FULL_CONQUEST_4P_TEAMS,
  VOLKARE_CAMP_TILE_EXCLUDED,
  supportsVolkareCampVariant,
  SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES,
  SCENARIO_FULL_COOPERATION_2P,
  SCENARIO_FULL_COOPERATION_3P,
  SCENARIO_FULL_COOPERATION_4P,
  SCENARIO_LOST_RELIC_COMPETITIVE,
  SCENARIO_LOST_RELIC_COMPETITIVE_2P,
  SCENARIO_LOST_RELIC_COMPETITIVE_3P,
  SCENARIO_LOST_RELIC_COMPETITIVE_4P,
  SCENARIO_LOST_RELIC_COOP,
  SCENARIO_LOST_RELIC_COOP_2P,
  SCENARIO_LOST_RELIC_COOP_3P,
  SCENARIO_LOST_RELIC_COOP_4P,
  SCENARIO_LOST_RELIC_SOLO,
  SCENARIO_VOLKARES_RETURN,
  SCENARIO_VOLKARES_RETURN_1P,
  SCENARIO_VOLKARES_RETURN_2P,
  SCENARIO_VOLKARES_RETURN_3P,
  SCENARIO_VOLKARES_RETURN_4P,
  SCENARIO_VOLKARES_RETURN_BLITZ,
  SCENARIO_VOLKARES_RETURN_BLITZ_1P,
  SCENARIO_VOLKARES_RETURN_BLITZ_2P,
  SCENARIO_VOLKARES_RETURN_BLITZ_3P,
  SCENARIO_VOLKARES_RETURN_BLITZ_4P,
  SCENARIO_VOLKARES_QUEST,
  SCENARIO_VOLKARES_QUEST_1P,
  SCENARIO_VOLKARES_QUEST_2P,
  SCENARIO_VOLKARES_QUEST_3P,
  SCENARIO_VOLKARES_QUEST_4P,
  isVolkareQuestScenario,
  isVolkareScenario,
  normalizeCompetitiveVariants,
  type VolkareCombatLevel,
  type VolkareRaceLevel,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P,
  SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P,
  SCENARIO_LIFE_AND_DEATH_COOP,
  SCENARIO_LIFE_AND_DEATH_COOP_2P,
  SCENARIO_LIFE_AND_DEATH_COOP_3P,
  SCENARIO_LIFE_AND_DEATH_COOP_4P,
  SCENARIO_LIFE_AND_DEATH_SOLO,
  SCENARIO_REALM_OF_THE_DEAD_COMP,
  SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
  SCENARIO_REALM_OF_THE_DEAD_COMP_3P,
  SCENARIO_REALM_OF_THE_DEAD_COMP_4P,
  SCENARIO_REALM_OF_THE_DEAD_COOP,
  SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
  SCENARIO_REALM_OF_THE_DEAD_COOP_3P,
  SCENARIO_REALM_OF_THE_DEAD_COOP_4P,
  SCENARIO_REALM_OF_THE_DEAD_SOLO,
  SCENARIO_HIDDEN_VALLEY_COMP,
  SCENARIO_HIDDEN_VALLEY_COMP_2P,
  SCENARIO_HIDDEN_VALLEY_COMP_3P,
  SCENARIO_HIDDEN_VALLEY_COMP_4P,
  SCENARIO_HIDDEN_VALLEY_COOP,
  SCENARIO_HIDDEN_VALLEY_COOP_2P,
  SCENARIO_HIDDEN_VALLEY_COOP_3P,
  SCENARIO_HIDDEN_VALLEY_COOP_4P,
  SCENARIO_HIDDEN_VALLEY_SOLO,
  SCENARIO_MINE_LIBERATION_2P,
  SCENARIO_MINE_LIBERATION_3P,
  SCENARIO_MINE_LIBERATION_4P,
  SCENARIO_ONE_TO_RETURN_2P,
  SCENARIO_ONE_TO_RETURN_3P,
  SCENARIO_ONE_TO_RETURN_4P,
  SCENARIO_ONE_TO_RETURN_EPIC_2P,
  SCENARIO_ONE_TO_RETURN_EPIC_3P,
  SCENARIO_ONE_TO_RETURN_EPIC_4P,
  SCENARIO_SOLO_CONQUEST,
  TEAM_A,
  TEAM_B,
  getAvailableHeroes,
  getNonStandardDayNightSequence,
  getScenarioExpansions,
  hasAnyFriendlyVariant,
  hasCustomMapOverride,
  isHeroAvailable,
  isHiddenValleyScenario,
  isLifeAndDeathScenario,
  isLostRelicScenario,
  isRealmOfTheDeadScenario,
  isTeamScenario,
  DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
  DEFAULT_MEGAPOLIS_LEVEL,
  getMegapolisCityCount,
  isValidCityLevel,
  isValidHigherLevel,
  isValidHigherLevelInfluencePerLevel,
  isValidMegapolisConfig,
  supportsBalancedDevelopment,
  supportsDayNightSequence,
} from "@mage-knight/shared";
import {
  SETUP_STEP_ADVENTURE,
  SETUP_STEP_MARCH,
  SETUP_STEP_PARTY,
  SetupSpine,
  type SetupSpineStep,
  type SetupStepKey,
} from "./SetupSpine";
import { AdventureStep } from "./AdventureStep";
import { MusterStep } from "./MusterStep";
import { MarchReview } from "./MarchReview";
import { MEGAPOLIS_BLOCKED_BY_VOLKARE_CAMP_REASON } from "./variantCatalog";
import {
  OPEN4_LIFE_AND_DEATH_FORBIDDEN_CITY_COLUMNS,
  TILE_STARTING_A,
  buildCanonicalScenarioPreview,
  buildCustomMapPreview,
  defaultSettingsFromScenario,
  diffCustomMapConfig,
  normalizeMapShapeId,
  validateCustomMapConfig,
  type MapPreviewConstraints,
  type ResolvedMapSettings,
} from "./customMapPreview";
import type { MapShape } from "../../rust/generated/MapShape";
import {
  SCENARIO_MAPS,
  SCENARIO_MAP_DEFAULTS,
  type ScenarioMapDefaults,
  type ScenarioMapTile,
} from "../../rust/generated/scenarioMaps";
import { playSound } from "../../utils/audioManager";
import type { SetupViewDir } from "./MenuScene";
import {
  SETUP_FILTER_ALL,
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SETUP_MODE_CREATE_ONLINE,
  SETUP_MODE_LOCAL,
  type SetupMode,
  type SetupScenarioFilter,
} from "./setupModes";
import "./SetupScreen.css";

export type SetupStepDir = "forward" | "back";

/** Compute directional transition class value when moving between setup wizard steps. */
export function computeStepDirection(prevIndex: number, nextIndex: number): SetupStepDir | null {
  if (nextIndex > prevIndex) return "forward";
  if (nextIndex < prevIndex) return "back";
  return null;
}

export {
  SETUP_FILTER_ALL,
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SETUP_MODE_CREATE_ONLINE,
  SETUP_MODE_LOCAL,
};
export type { SetupMode, SetupScenarioFilter };

const SETUP_MAX_PLAYERS = 5;
const SETUP_PLAYER_ID_PREFIX = "player_" as const;
const SETUP_SCENARIO_STANDARD = "standard" as const;
const SETUP_SCENARIO_SOLO_CONQUEST = "solo_conquest" as const;
const SETUP_SCENARIO_FULL_CONQUEST = "full_conquest" as const;
const SETUP_SCENARIO_FULL_CONQUEST_TEAMS = "full_conquest_teams" as const;
const SETUP_SCENARIO_FULL_CONQUEST_TEAMS_2CITIES = "full_conquest_teams_2cities" as const;
const SETUP_SCENARIO_FULL_COOPERATION = "full_cooperation" as const;
const SETUP_SCENARIO_BLITZ_CONQUEST = "blitz_conquest" as const;
const SETUP_SCENARIO_LOST_RELIC_COOP = SCENARIO_LOST_RELIC_COOP;
const SETUP_SCENARIO_LOST_RELIC_SOLO = SCENARIO_LOST_RELIC_SOLO;
const SETUP_SCENARIO_VOLKARES_RETURN = SCENARIO_VOLKARES_RETURN;
const SETUP_SCENARIO_VOLKARES_RETURN_BLITZ = SCENARIO_VOLKARES_RETURN_BLITZ;
const SETUP_SCENARIO_VOLKARES_QUEST = SCENARIO_VOLKARES_QUEST;
const SETUP_SCENARIO_MINE_LIBERATION = "mine_liberation" as const;
const SETUP_SCENARIO_CONQUER_AND_HOLD = "conquer_and_hold" as const;
const SETUP_SCENARIO_DRUID_NIGHTS = "druid_nights" as const;
const SETUP_SCENARIO_ONE_TO_RETURN = "one_to_return" as const;
const SETUP_SCENARIO_ONE_TO_RETURN_EPIC = "one_to_return_epic" as const;
const SETUP_SCENARIO_DUNGEON_LORDS = "dungeon_lords" as const;
const SETUP_SCENARIO_RECON_EXPLORE = "recon_explore" as const;
const SETUP_SCENARIO_EXPLORATION = "exploration" as const;
const SETUP_SCENARIO_EXPLORATION_TINY = "exploration_tiny" as const;
const SETUP_CATEGORY_LEARNING = "learning" as const;
const SETUP_CATEGORY_CONQUEST = "conquest" as const;
const SETUP_CATEGORY_DRILLS = "drills" as const;

export type SetupScenarioKey =
  | typeof SETUP_SCENARIO_STANDARD
  | typeof SETUP_SCENARIO_SOLO_CONQUEST
  | typeof SETUP_SCENARIO_FULL_CONQUEST
  | typeof SETUP_SCENARIO_FULL_CONQUEST_TEAMS
  | typeof SETUP_SCENARIO_FULL_CONQUEST_TEAMS_2CITIES
  | typeof SETUP_SCENARIO_FULL_COOPERATION
  | typeof SETUP_SCENARIO_BLITZ_CONQUEST
  | typeof SCENARIO_LOST_RELIC_COMPETITIVE
  | typeof SETUP_SCENARIO_LOST_RELIC_COOP
  | typeof SETUP_SCENARIO_LOST_RELIC_SOLO
  | typeof SETUP_SCENARIO_VOLKARES_RETURN
  | typeof SETUP_SCENARIO_VOLKARES_RETURN_BLITZ
  | typeof SETUP_SCENARIO_VOLKARES_QUEST
  | typeof SCENARIO_LIFE_AND_DEATH_COMPETITIVE
  | typeof SCENARIO_LIFE_AND_DEATH_COOP
  | typeof SCENARIO_LIFE_AND_DEATH_SOLO
  | typeof SCENARIO_REALM_OF_THE_DEAD_COMP
  | typeof SCENARIO_REALM_OF_THE_DEAD_COOP
  | typeof SCENARIO_REALM_OF_THE_DEAD_SOLO
  | typeof SCENARIO_HIDDEN_VALLEY_COMP
  | typeof SCENARIO_HIDDEN_VALLEY_COOP
  | typeof SCENARIO_HIDDEN_VALLEY_SOLO
  | typeof SETUP_SCENARIO_MINE_LIBERATION
  | typeof SETUP_SCENARIO_CONQUER_AND_HOLD
  | typeof SETUP_SCENARIO_DRUID_NIGHTS
  | typeof SETUP_SCENARIO_ONE_TO_RETURN
  | typeof SETUP_SCENARIO_ONE_TO_RETURN_EPIC
  | typeof SETUP_SCENARIO_DUNGEON_LORDS
  | typeof SETUP_SCENARIO_RECON_EXPLORE
  | typeof SETUP_SCENARIO_EXPLORATION
  | typeof SETUP_SCENARIO_EXPLORATION_TINY;

type SetupScenarioCategory =
  | typeof SETUP_CATEGORY_LEARNING
  | typeof SETUP_CATEGORY_CONQUEST
  | typeof SETUP_CATEGORY_DRILLS;

type SetupPlayerCount = 1 | 2 | 3 | 4 | 5;

/** Scenarios and drills the engine can set up. */
type EngineScenarioId = keyof typeof SCENARIO_MAPS;

export interface SetupScenarioLaunchConfig {
  readonly scenarioId: GameConfig["scenarioId"] & EngineScenarioId;
  /** A drill the server sets up in place of the scenario's own rules. */
  readonly serverScenario?: EngineScenarioId;
}

/** Player-facing grouping label for each category, shown in the adventure rail. */
export const SETUP_CATEGORY_LABELS: Record<SetupScenarioCategory, string> = {
  [SETUP_CATEGORY_LEARNING]: "Learning the Land",
  [SETUP_CATEGORY_CONQUEST]: "Conquest",
  [SETUP_CATEGORY_DRILLS]: "Training Grounds",
};

export interface SetupCityLevelInfo {
  readonly defaultLevel: number;
  readonly defaultLabel: string;
}

export interface SetupScenarioOption {
  readonly key: SetupScenarioKey;
  readonly category: SetupScenarioCategory;
  readonly title: string;
  /** One-line objective + length, shown in the rail list. */
  readonly tagline: string;
  /** Player-facing premise paragraph, shown in the featured panel. */
  readonly premise: string;
  readonly launchConfig?: SetupScenarioLaunchConfig;
  readonly launchVariants?: Partial<Record<SetupPlayerCount, SetupScenarioLaunchConfig>>;
  readonly launchVariantsRevealed?: Partial<Record<SetupPlayerCount, SetupScenarioLaunchConfig>>;
  readonly launchVariantsCompetitive?: Partial<Record<SetupPlayerCount, SetupScenarioLaunchConfig>>;
  readonly launchVariantsEpic?: Partial<Record<SetupPlayerCount, SetupScenarioLaunchConfig>>;
  readonly launchVariantsEpicCompetitive?: Partial<Record<SetupPlayerCount, SetupScenarioLaunchConfig>>;
  /** Present on scenarios where cities can be assaulted (excludes friendly/closed cities). */
  readonly cityLevelInfo?: SetupCityLevelInfo;
  readonly cityLevelVariants?: Partial<Record<SetupPlayerCount, SetupCityLevelInfo>>;
  readonly minPlayers: number;
  readonly maxPlayers: number;
  /** Numeric round count for timed scenarios, or descriptive length label for drills. */
  readonly rounds: number | string;
  readonly tableLength: string;
  readonly objective: string;
}

/**
 * Scenario catalog. Keys, categories, player bounds, and launch mappings are
 * the engine contract — copy (title/tagline/premise/length) is free to edit.
 */
export const SETUP_SCENARIOS: readonly SetupScenarioOption[] = [
  {
    key: SETUP_SCENARIO_STANDARD,
    category: SETUP_CATEGORY_LEARNING,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_FIRST_RECONNAISSANCE],
    tagline: "Reveal a city in 4 rounds",
    premise:
      "A lone scout slips into the wild fringe of the realm. Learn the rhythm of day and night, master your deck, and uncover the first great city before the rounds run out.",
    launchConfig: { scenarioId: SCENARIO_FIRST_RECONNAISSANCE },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: 4,
    tableLength: "About 45 minutes",
    objective: "Reveal a city",
  },
  {
    key: SETUP_SCENARIO_SOLO_CONQUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_SOLO_CONQUEST],
    tagline: "Conquer two cities in 6 rounds",
    premise:
      "You ride alone, but the Council still needs its cities taken. Race the Dummy player's clock across three days and nights, then storm a level 5 and a level 8 city. Finish early for a hefty bonus.",
    launchConfig: { scenarioId: SCENARIO_SOLO_CONQUEST },
    cityLevelInfo: { defaultLevel: 5, defaultLabel: "5 / 8" },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: 6,
    tableLength: "About 2 hours",
    objective: "Conquer every city",
  },
  {
    key: SETUP_SCENARIO_FULL_CONQUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Full Conquest",
    tagline: "Conquer every city in 6 rounds",
    premise:
      "The Council's full campaign. Two to five Mage Knights race across a sprawling map, building strength to storm and hold every city on the board before their rivals do. At 5 players, Volkare's Camp joins as a fifth city.",
    launchVariants: {
      2: { scenarioId: SCENARIO_FULL_CONQUEST_2P },
      3: { scenarioId: SCENARIO_FULL_CONQUEST_3P },
      4: { scenarioId: SCENARIO_FULL_CONQUEST_4P },
      5: { scenarioId: SCENARIO_FULL_CONQUEST_5P },
    },
    cityLevelInfo: { defaultLevel: 4, defaultLabel: "4" },
    minPlayers: 2,
    maxPlayers: 5,
    rounds: 6,
    tableLength: "2 to 3 hours",
    objective: "Conquer every city",
  },
  {
    key: SETUP_SCENARIO_FULL_CONQUEST_TEAMS,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_FULL_CONQUEST_4P_TEAMS],
    tagline: "2v2 teams conquer 4 cities in 6 rounds",
    premise:
      "Four Mage Knights divide into two teams of two. Coordinate around allied Keeps and cooperative city assaults while opposing teams contest every site — each team scores its lower Fame and best Achievements.",
    launchConfig: { scenarioId: SCENARIO_FULL_CONQUEST_4P_TEAMS },
    cityLevelInfo: { defaultLevel: 4, defaultLabel: "4" },
    minPlayers: 4,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "2 to 3 hours",
    objective: "Conquer every city (2v2)",
  },
  {
    key: SETUP_SCENARIO_FULL_CONQUEST_TEAMS_2CITIES,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES],
    tagline: "2v2 teams conquer 2 level-10 cities",
    premise:
      "A fierce 2v2 Full Conquest variant with two mighty level-10 cities. Build fast with your partner, defend key Keeps, and score the lower Fame and best Achievements of your team.",
    launchConfig: { scenarioId: SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES },
    cityLevelInfo: { defaultLevel: 10, defaultLabel: "10" },
    minPlayers: 4,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "2 to 3 hours",
    objective: "Conquer both cities (2v2)",
  },
  {
    key: SETUP_SCENARIO_FULL_COOPERATION,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Full Cooperation",
    tagline: "Conquer every city together in 6 rounds",
    premise:
      "Two to four Mage Knights unite as a single team against the realm. Coordinate around the Dummy player's clock and storm every city together to claim a shared score. At 4 players, all 6 Tactics stay in play and Volkare's Camp joins as a fifth city.",
    launchVariants: {
      2: { scenarioId: SCENARIO_FULL_COOPERATION_2P },
      3: { scenarioId: SCENARIO_FULL_COOPERATION_3P },
      4: { scenarioId: SCENARIO_FULL_COOPERATION_4P },
    },
    cityLevelVariants: {
      2: { defaultLevel: 5, defaultLabel: "5 / 5 / 8" },
      3: { defaultLevel: 5, defaultLabel: "5 / 5 / 5 / 11" },
      4: { defaultLevel: 5, defaultLabel: "5 / 5 / 5 / 5 / 14" },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "2 to 3 hours",
    objective: "Conquer every city together",
  },
  {
    key: SETUP_SCENARIO_BLITZ_CONQUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Blitz Conquest",
    tagline: "Race for the cities in 4 rounds",
    premise:
      "A shorter, hotter war. Fame and the source of mana run faster here — strike early, strike hard, and seize the cities before anyone else can muster their strength.",
    launchVariants: {
      2: { scenarioId: SCENARIO_BLITZ_CONQUEST_2P },
      3: { scenarioId: SCENARIO_BLITZ_CONQUEST_3P },
      4: { scenarioId: SCENARIO_BLITZ_CONQUEST_4P },
      5: { scenarioId: SCENARIO_BLITZ_CONQUEST_5P },
    },
    cityLevelInfo: { defaultLevel: 3, defaultLabel: "3" },
    minPlayers: 2,
    maxPlayers: 5,
    rounds: 4,
    tableLength: "60 to 90 minutes",
    objective: "First to conquer",
  },
  {
    key: SCENARIO_LOST_RELIC_COMPETITIVE,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_LOST_RELIC_COMPETITIVE],
    tagline: "Hunt for relic pieces in 2 rounds",
    premise:
      "Each ruined city hides a piece of the relic under a dragon’s guard. Start at Level 3 with a skill and an Advanced Action, then race your rivals for the highest score. Each piece earns 4 Fame.",
    launchVariants: {
      2: { scenarioId: SCENARIO_LOST_RELIC_COMPETITIVE_2P },
      3: { scenarioId: SCENARIO_LOST_RELIC_COMPETITIVE_3P },
      4: { scenarioId: SCENARIO_LOST_RELIC_COMPETITIVE_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 2,
    tableLength: "Short game",
    objective: "Recover all relic pieces",
  },
  {
    key: SETUP_SCENARIO_LOST_RELIC_COOP,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_LOST_RELIC_COOP],
    tagline: "Cooperate to recover every relic piece",
    premise:
      "Work together over one Day and one Night with a Dummy Player (even at 4 players) to recover every relic piece from the ruined cities. In 4-player games, Volkare's Camp joins as a fifth ruined city.",
    launchVariants: {
      2: { scenarioId: SCENARIO_LOST_RELIC_COOP_2P },
      3: { scenarioId: SCENARIO_LOST_RELIC_COOP_3P },
      4: { scenarioId: SCENARIO_LOST_RELIC_COOP_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 2,
    tableLength: "Short game",
    objective: "Recover all relic pieces together",
  },
  {
    key: SETUP_SCENARIO_VOLKARES_RETURN,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_VOLKARES_RETURN],
    tagline: "Race General Volkare for the City",
    premise:
      "General Volkare marches through the Open 4-column realm toward the single City. Conquer the City and destroy or fend off Volkare's army before Round 6 ends or the City falls.",
    launchVariants: {
      1: { scenarioId: SCENARIO_VOLKARES_RETURN_1P },
      2: { scenarioId: SCENARIO_VOLKARES_RETURN_2P },
      3: { scenarioId: SCENARIO_VOLKARES_RETURN_3P },
      4: { scenarioId: SCENARIO_VOLKARES_RETURN_4P },
    },
    minPlayers: 1,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "Epic game",
    objective: "Defeat General Volkare's army",
  },
  {
    key: SETUP_SCENARIO_VOLKARES_RETURN_BLITZ,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_VOLKARES_RETURN_BLITZ],
    tagline: "Blitz race against Volkare in 4 rounds",
    premise:
      "A faster, higher-tempo Volkare's Return over two Days and two Nights. Start with Blitz bonuses (1 Fame, +2 Reputation, +1 Fame per level-up, extra Source die and Unit offer slot) and stop General Volkare before Round 4 ends.",
    launchVariants: {
      1: { scenarioId: SCENARIO_VOLKARES_RETURN_BLITZ_1P },
      2: { scenarioId: SCENARIO_VOLKARES_RETURN_BLITZ_2P },
      3: { scenarioId: SCENARIO_VOLKARES_RETURN_BLITZ_3P },
      4: { scenarioId: SCENARIO_VOLKARES_RETURN_BLITZ_4P },
    },
    minPlayers: 1,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "Blitz game",
    objective: "Defeat General Volkare's army",
  },
  {
    key: SETUP_SCENARIO_VOLKARES_QUEST,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_VOLKARES_QUEST],
    tagline: "Intercept Volkare before he reaches the Portal",
    premise:
      "General Volkare marches from his Camp across a predefined face-down realm toward the Portal. Slow him down, survive the Council closing the Portal, and destroy his army before he steps through.",
    launchVariants: {
      1: { scenarioId: SCENARIO_VOLKARES_QUEST_1P },
      2: { scenarioId: SCENARIO_VOLKARES_QUEST_2P },
      3: { scenarioId: SCENARIO_VOLKARES_QUEST_3P },
      4: { scenarioId: SCENARIO_VOLKARES_QUEST_4P },
    },
    minPlayers: 1,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "Epic game",
    objective: "Defeat General Volkare's army",
  },
  {
    key: SETUP_SCENARIO_LOST_RELIC_SOLO,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_LOST_RELIC_SOLO],
    tagline: "Solo relic hunt in 2 rounds",
    premise:
      "Brave the ruined cities alone over one Day and one Night with a Dummy Player. Start at Level 3 with a skill and an Advanced Action, and recover both relic pieces before Round 2 ends.",
    launchConfig: {
      scenarioId: SCENARIO_LOST_RELIC_SOLO,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: 2,
    tableLength: "Short game",
    objective: "Recover both relic pieces",
  },
  {
    key: SCENARIO_LIFE_AND_DEATH_COMPETITIVE,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_LIFE_AND_DEATH_COMPETITIVE],
    tagline: "Defeat both Avatars of Tezla in 6 rounds",
    premise:
      "The Elementalists and Dark Crusaders wage war across a divided realm. Battle into Hidden Valley and the Necropolis to defeat both Avatars of Tezla and claim the title of Greatest Enemy.",
    launchVariants: {
      2: { scenarioId: SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P },
      3: { scenarioId: SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P },
      4: { scenarioId: SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "About 2–3 hours",
    objective: "Defeat both Faction Leaders",
  },
  {
    key: SCENARIO_LIFE_AND_DEATH_COOP,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_LIFE_AND_DEATH_COOP],
    tagline: "Unite to defeat both Avatars of Tezla",
    premise:
      "Join forces across a fully open realm with a Dummy Player to liberate Magical Glades and Graveyards, then topple both the Elementalist and Dark Crusader Faction Leaders before Round 6 ends.",
    launchVariants: {
      2: { scenarioId: SCENARIO_LIFE_AND_DEATH_COOP_2P },
      3: { scenarioId: SCENARIO_LIFE_AND_DEATH_COOP_3P },
      4: { scenarioId: SCENARIO_LIFE_AND_DEATH_COOP_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "About 2–3 hours",
    objective: "Defeat both Faction Leaders together",
  },
  {
    key: SCENARIO_LIFE_AND_DEATH_SOLO,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_LIFE_AND_DEATH_SOLO],
    tagline: "Solo battle against both Avatars of Tezla",
    premise:
      "Venture alone against the warring factions of Shades of Tezla. Race the Dummy Player across six rounds to defeat both level 6 Faction Leaders in Hidden Valley and the Necropolis.",
    launchConfig: {
      scenarioId: SCENARIO_LIFE_AND_DEATH_SOLO,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: 6,
    tableLength: "About 2 hours",
    objective: "Defeat both Faction Leaders",
  },
  {
    key: SCENARIO_REALM_OF_THE_DEAD_COMP,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_REALM_OF_THE_DEAD_COMP],
    tagline: "Seal the Graveyards and defeat the Necromancer in 4 rounds",
    premise:
      "Dark Crusaders corrupt the countryside with Graveyards and pursue explorers relentlessly. Liberate and seal every Graveyard, storm the Blue City Necropolis, and claim the title of Greatest Enemy.",
    launchVariants: {
      2: { scenarioId: SCENARIO_REALM_OF_THE_DEAD_COMP_2P },
      3: { scenarioId: SCENARIO_REALM_OF_THE_DEAD_COMP_3P },
      4: { scenarioId: SCENARIO_REALM_OF_THE_DEAD_COMP_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "About 2 hours",
    objective: "Seal Graveyards & defeat Necromancer",
  },
  {
    key: SCENARIO_REALM_OF_THE_DEAD_COOP,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_REALM_OF_THE_DEAD_COOP],
    tagline: "Unite to seal the Graveyards and stop the Necromancer",
    premise:
      "Work together with a Dummy Player across an open 5-column realm in a fast 4-round blitz. Seal every countryside Graveyard and defeat the Dark Crusaders leader in the Necropolis.",
    launchVariants: {
      2: { scenarioId: SCENARIO_REALM_OF_THE_DEAD_COOP_2P },
      3: { scenarioId: SCENARIO_REALM_OF_THE_DEAD_COOP_3P },
      4: { scenarioId: SCENARIO_REALM_OF_THE_DEAD_COOP_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "About 2 hours",
    objective: "Seal Graveyards & defeat Necromancer together",
  },
  {
    key: SCENARIO_REALM_OF_THE_DEAD_SOLO,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_REALM_OF_THE_DEAD_SOLO],
    tagline: "Solo blitz to seal Graveyards and defeat the Necromancer",
    premise:
      "Brave the Realm of the Dead alone against the Dummy Player clock. Seal both Graveyards and defeat the level 4 Necromancer in four fast rounds.",
    launchConfig: {
      scenarioId: SCENARIO_REALM_OF_THE_DEAD_SOLO,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: 4,
    tableLength: "About 90 minutes",
    objective: "Seal Graveyards & defeat Necromancer",
  },
  {
    key: SCENARIO_HIDDEN_VALLEY_COMP,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_HIDDEN_VALLEY_COMP],
    tagline: "Brave the triple-cost frontier and defeat the High Priestess",
    premise:
      "Elementalist rampagers ambush explorers across a treacherous frontier while the friendly Green City aids your party. Defeat Elementalists for free explores, storm the White City Keep and Hidden Valley stronghold, and claim Greatest Enemy.",
    launchVariants: {
      2: { scenarioId: SCENARIO_HIDDEN_VALLEY_COMP_2P },
      3: { scenarioId: SCENARIO_HIDDEN_VALLEY_COMP_3P },
      4: { scenarioId: SCENARIO_HIDDEN_VALLEY_COMP_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "About 2 hours",
    objective: "Defeat the High Priestess",
  },
  {
    key: SCENARIO_HIDDEN_VALLEY_COOP,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_HIDDEN_VALLEY_COOP],
    tagline: "Unite against the Elementalists and defeat the High Priestess",
    premise:
      "Cooperate across an open 5-column frontier against a Dummy Player clock in 4 Blitz-paced rounds. Use Influence to push back the wilderness, defeat rampaging Elementalists for free explores, and topple the High Priestess together.",
    launchVariants: {
      2: { scenarioId: SCENARIO_HIDDEN_VALLEY_COOP_2P },
      3: { scenarioId: SCENARIO_HIDDEN_VALLEY_COOP_3P },
      4: { scenarioId: SCENARIO_HIDDEN_VALLEY_COOP_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "About 2 hours",
    objective: "Defeat the High Priestess together",
  },
  {
    key: SCENARIO_HIDDEN_VALLEY_SOLO,
    category: SETUP_CATEGORY_CONQUEST,
    title: SCENARIO_DISPLAY_NAMES[SCENARIO_HIDDEN_VALLEY_SOLO],
    tagline: "Solo blitz to defeat the High Priestess in 4 rounds",
    premise:
      "Face the Hidden Valley alone against the Dummy Player clock. Defeat rampaging Elementalists for free explores, spend Influence to explore new tiles, and topple the level 4 High Priestess in four fast rounds.",
    launchConfig: {
      scenarioId: SCENARIO_HIDDEN_VALLEY_SOLO,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: 4,
    tableLength: "About 90 minutes",
    objective: "Defeat the High Priestess",
  },
  {
    key: SETUP_SCENARIO_MINE_LIBERATION,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Mine Liberation",
    tagline: "Liberate every mine in 4 rounds",
    premise:
      "Mines across this friendly kingdom have fallen to monsters. Use the Red City as a safe haven, fight through the dark tunnels to liberate every mine, and claim the title of Greatest Liberator.",
    launchVariants: {
      2: { scenarioId: SCENARIO_MINE_LIBERATION_2P },
      3: { scenarioId: SCENARIO_MINE_LIBERATION_3P },
      4: { scenarioId: SCENARIO_MINE_LIBERATION_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "60 to 90 minutes",
    objective: "Liberate every mine",
  },
  {
    key: SETUP_SCENARIO_CONQUER_AND_HOLD,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Conquer and Hold",
    tagline: "Control Keeps & Mage Towers for VP",
    premise:
      "Seize and hold fortified Keeps (3 VP) and ownable Mage Towers (2 VP) across a fixed 10-tile map around a closed White City. Cross-recruit Village units at Keeps and Monastery units at Mage Towers — most Victory Points wins (4 players play in 2v2 teams).",
    launchVariants: {
      2: { scenarioId: SCENARIO_CONQUER_AND_HOLD_2P },
      3: { scenarioId: SCENARIO_CONQUER_AND_HOLD_3P },
      4: { scenarioId: SCENARIO_CONQUER_AND_HOLD_4P },
    },
    launchVariantsRevealed: {
      2: { scenarioId: SCENARIO_CONQUER_AND_HOLD_2P_REVEALED },
      3: { scenarioId: SCENARIO_CONQUER_AND_HOLD_3P_REVEALED },
      4: { scenarioId: SCENARIO_CONQUER_AND_HOLD_4P_REVEALED },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: "4 to 6",
    tableLength: "90 to 150 minutes",
    objective: "Most Victory Points",
  },
  {
    key: SETUP_SCENARIO_DRUID_NIGHTS,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Druid Nights",
    tagline: "Mark glades & summon night foes",
    premise:
      "Use the friendly Green City as a safe haven, mark Magical Glades with your Shield, and perform Night Incantations for double Fame and random crystals.",
    launchVariants: {
      2: { scenarioId: SCENARIO_DRUID_NIGHTS_2P },
      3: { scenarioId: SCENARIO_DRUID_NIGHTS_3P },
      4: { scenarioId: SCENARIO_DRUID_NIGHTS_4P },
    },
    launchVariantsCompetitive: {
      2: { scenarioId: SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P },
      3: { scenarioId: SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P },
      4: { scenarioId: SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P },
    },
    launchVariantsEpic: {
      2: { scenarioId: SCENARIO_DRUID_NIGHTS_EPIC_2P },
      3: { scenarioId: SCENARIO_DRUID_NIGHTS_EPIC_3P },
    },
    launchVariantsEpicCompetitive: {
      2: { scenarioId: SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P },
      3: { scenarioId: SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: "4 to 6",
    tableLength: "60 to 120 minutes",
    objective: "Most Fame",
  },
  {
    key: SETUP_SCENARIO_ONE_TO_RETURN,
    category: SETUP_CATEGORY_CONQUEST,
    title: "One to Return",
    tagline: "Stand on the closed Portal after Round 4",
    premise:
      "A cutthroat race back to the starting gate. When Round 1 ends (Day 1 in Standard schedule), the Portal slams shut and eliminates anyone still standing on it. Fight, maneuver, and be the lone hero occupying the Portal when the final round ends — Fame does not count.",
    launchVariants: {
      2: { scenarioId: SCENARIO_ONE_TO_RETURN_2P },
      3: { scenarioId: SCENARIO_ONE_TO_RETURN_3P },
      4: { scenarioId: SCENARIO_ONE_TO_RETURN_4P },
    },
    cityLevelInfo: { defaultLevel: 3, defaultLabel: "3" },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 4,
    tableLength: "60 to 90 minutes",
    objective: "Hold the Portal at end",
  },
  {
    key: SETUP_SCENARIO_ONE_TO_RETURN_EPIC,
    category: SETUP_CATEGORY_CONQUEST,
    title: "One to Return (Epic)",
    tagline: "Stand on the closed Portal after Round 6",
    premise:
      "The full-length battle for the gate. Six rounds across a larger Wedge map with level 4 cities — the Portal still seals at the end of Round 1 (Day 1 in Standard schedule), and only the hero standing on it when the final round ends wins.",
    launchVariants: {
      2: { scenarioId: SCENARIO_ONE_TO_RETURN_EPIC_2P },
      3: { scenarioId: SCENARIO_ONE_TO_RETURN_EPIC_3P },
      4: { scenarioId: SCENARIO_ONE_TO_RETURN_EPIC_4P },
    },
    cityLevelInfo: { defaultLevel: 4, defaultLabel: "4" },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 6,
    tableLength: "2 to 3 hours",
    objective: "Hold the Portal at end",
  },
  {
    key: SETUP_SCENARIO_DUNGEON_LORDS,
    category: SETUP_CATEGORY_CONQUEST,
    title: "Dungeon Lords",
    tagline: "Conquer every Dungeon & Tomb in 5 rounds",
    premise:
      "Hidden dungeons and tombs open beside every village and monastery across the realm. Use the friendly Blue City as a safe haven, travel conquered passages underground, and claim the title of Greatest Dungeon Crawler.",
    launchVariants: {
      2: { scenarioId: SCENARIO_DUNGEON_LORDS_2P },
      3: { scenarioId: SCENARIO_DUNGEON_LORDS_3P },
      4: { scenarioId: SCENARIO_DUNGEON_LORDS_4P },
    },
    minPlayers: 2,
    maxPlayers: 4,
    rounds: 5,
    tableLength: "90 to 150 minutes",
    objective: "Reveal map & conquer all dungeons",
  },
  {
    key: SETUP_SCENARIO_RECON_EXPLORE,
    category: SETUP_CATEGORY_DRILLS,
    title: "Wedge of Exploration",
    tagline: "Chart the wilds, no enemies",
    premise:
      "No enemies, no clock pressure — just you, the map, and your movement deck. A calm trial for learning how tiles reveal and how to read the terrain.",
    launchConfig: {
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: SETUP_SCENARIO_RECON_EXPLORE,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "Open drill",
    tableLength: "About 20 minutes",
    objective: "Reach the city",
  },
  {
    key: SETUP_SCENARIO_EXPLORATION,
    category: SETUP_CATEGORY_DRILLS,
    title: "Countryside Drill",
    tagline: "Reveal a city by a short route",
    premise:
      "A compact countryside route for fast map and movement checks — a short, enemy-free drill that still exercises every reveal decision.",
    launchConfig: {
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: SETUP_SCENARIO_EXPLORATION,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "Short drill",
    tableLength: "About 12 minutes",
    objective: "Reveal a city",
  },
  {
    key: SETUP_SCENARIO_EXPLORATION_TINY,
    category: SETUP_CATEGORY_DRILLS,
    title: "Tiny Exploration",
    tagline: "The smallest map",
    premise:
      "The smallest supported setup — the fastest way from the muster to live board interaction. Handy for a quick smoke test.",
    launchConfig: {
      scenarioId: SCENARIO_FIRST_RECONNAISSANCE,
      serverScenario: SETUP_SCENARIO_EXPLORATION_TINY,
    },
    minPlayers: 1,
    maxPlayers: 1,
    rounds: "Tiny drill",
    tableLength: "About 5 minutes",
    objective: "Reveal a city",
  },
] as const;

function getSetupScenario(key: SetupScenarioKey): SetupScenarioOption {
  return SETUP_SCENARIOS.find((scenario) => scenario.key === key) ?? SETUP_SCENARIOS[0]!;
}

function clampPlayerCount(count: number, scenario: SetupScenarioOption): number {
  return Math.min(Math.max(count, scenario.minPlayers), scenario.maxPlayers);
}

function toSetupPlayerCount(count: number): SetupPlayerCount {
  return Math.min(Math.max(count, 1), SETUP_MAX_PLAYERS) as SetupPlayerCount;
}

export function getSetupScenarioLaunchConfig(
  scenarioKey: SetupScenarioKey,
  playerCount: number,
  revealedMap = false,
  competitiveGlades = false,
  epicDruidNights = false
): SetupScenarioLaunchConfig | undefined {
  return getLaunchConfig(
    getSetupScenario(scenarioKey),
    playerCount,
    revealedMap,
    competitiveGlades,
    epicDruidNights
  );
}

function getLaunchConfig(
  scenario: SetupScenarioOption,
  playerCount: number,
  revealedMap = false,
  competitiveGlades = false,
  epicDruidNights = false
): SetupScenarioLaunchConfig | undefined {
  const count = toSetupPlayerCount(playerCount);
  if (revealedMap && scenario.launchVariantsRevealed?.[count]) {
    return scenario.launchVariantsRevealed[count];
  }
  if (epicDruidNights && competitiveGlades && scenario.launchVariantsEpicCompetitive?.[count]) {
    return scenario.launchVariantsEpicCompetitive[count];
  }
  if (epicDruidNights && scenario.launchVariantsEpic?.[count]) {
    return scenario.launchVariantsEpic[count];
  }
  if (competitiveGlades && scenario.launchVariantsCompetitive?.[count]) {
    return scenario.launchVariantsCompetitive[count];
  }
  return scenario.launchVariants?.[count] ?? scenario.launchConfig;
}

/** An example of the map this scenario is played on. */
export function getSetupScenarioMap(
  scenarioKey: SetupScenarioKey,
  playerCount: number,
  revealedMap = false,
  competitiveGlades = false,
  epicDruidNights = false
): readonly ScenarioMapTile[] | undefined {
  const launchConfig = getSetupScenarioLaunchConfig(
    scenarioKey,
    playerCount,
    revealedMap,
    competitiveGlades,
    epicDruidNights
  );
  return launchConfig && SCENARIO_MAPS[launchConfig.serverScenario ?? launchConfig.scenarioId];
}

function getScenarioMapDefaults(
  launchConfig: SetupScenarioLaunchConfig | undefined
): ScenarioMapDefaults | undefined {
  if (!launchConfig || launchConfig.serverScenario) {
    return undefined;
  }
  const id = launchConfig.scenarioId;
  return Object.hasOwn(SCENARIO_MAP_DEFAULTS, id)
    ? SCENARIO_MAP_DEFAULTS[id as keyof typeof SCENARIO_MAP_DEFAULTS]
    : undefined;
}

export function getSetupScenarioCityLevelInfo(
  scenario: SetupScenarioOption,
  playerCount: number
): SetupCityLevelInfo | undefined {
  const count = toSetupPlayerCount(playerCount);
  return scenario.cityLevelVariants?.[count] ?? scenario.cityLevelInfo;
}

const DEFAULT_2V2_TEAMS: readonly TeamId[] = [TEAM_A, TEAM_B, TEAM_A, TEAM_B];

function isBalanced2v2(teams: readonly TeamId[]): boolean {
  if (teams.length !== 4) return false;
  const teamA = teams.filter((t) => t === TEAM_A).length;
  const teamB = teams.filter((t) => t === TEAM_B).length;
  return teamA === 2 && teamB === 2;
}

function supportsMagicalSealsForScenario(scenarioId: ScenarioId | undefined): boolean {
  return Boolean(
    scenarioId &&
      !supportsBalancedDevelopment(scenarioId) &&
      !isLostRelicScenario(scenarioId) &&
      !isVolkareScenario(scenarioId)
  );
}

function supportsEnvyAndPityForScenario(scenarioId: ScenarioId | undefined): boolean {
  return Boolean(
    scenarioId &&
      !supportsBalancedDevelopment(scenarioId) &&
      !isVolkareScenario(scenarioId)
  );
}

/**
 * Build a local `GameConfig` from setup state, returning `null` if any option
 * (hero availability, team balance, city level, Higher-Level Start, or
 * `customMap` override) violates scenario rules.
 */
export function createGameConfigForSetup(
  playerCount: number,
  selectedHeroes: readonly (HeroId | null)[],
  launchConfig: SetupScenarioLaunchConfig,
  selectedExpansions: readonly ExpansionId[] = [],
  dayNightSequence?: DayNightSequenceConfig,
  balancedDevelopment = false,
  justFameVariant = false,
  cityLevel?: number,
  randomCities = false,
  randomTileOrientation = false,
  ambushVariant = false,
  pursuitVariant = false,
  controlOverOffers = false,
  selectedTeams?: readonly TeamId[],
  higherLevelStart?: {
    readonly startingLevel: number;
    readonly influencePerLevel?: number;
  },
  volkareCombatLevel?: VolkareCombatLevel,
  volkareRaceLevel?: VolkareRaceLevel,
  volkareCampTile: VolkareCampVariantMode = VOLKARE_CAMP_TILE_EXCLUDED,
  magicalSeals?: MagicalSealsVariant,
  ghostlyAttacks = false,
  envyAndPity?: EnvyAndPityVariant,
  rampageVariant: RampageVariant = RAMPAGE_VARIANT_NONE,
  customMap?: CustomMapConfig,
  friendlyVariants?: FriendlyGameVariants,
  megapolis?: MegapolisConfig,
  interactiveCombatEnabled = false,
  auctionHeroes = false,
  draftAtStart = false,
  actionUpgrades = false
): GameConfig | null {
  const enabledExpansions = getScenarioExpansions(launchConfig.scenarioId, selectedExpansions);
  if (cityLevel !== undefined && !isValidCityLevel(cityLevel)) {
    return null;
  }
  if (actionUpgrades && launchConfig.serverScenario) {
    return null;
  }
  if (megapolis) {
    const cityCount = getMegapolisCityCount(launchConfig.scenarioId);
    if (
      cityCount === null ||
      volkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED ||
      !isValidMegapolisConfig(megapolis) ||
      (megapolis.count === 2 && cityCount !== 2)
    ) {
      return null;
    }
  }
  if (rampageVariant !== RAMPAGE_VARIANT_NONE && launchConfig.serverScenario) {
    return null;
  }
  if (draftAtStart && launchConfig.serverScenario) {
    return null;
  }
  const hasCustomMap = hasCustomMapOverride(customMap);
  if (hasCustomMap) {
    if (launchConfig.serverScenario) {
      return null;
    }
    const defaults = getScenarioMapDefaults(launchConfig);
    if (!defaults) {
      return null;
    }
    const resolved: ResolvedMapSettings = {
      mapShape: customMap.mapShape ?? normalizeMapShapeId(defaults.mapShape) ?? MAP_SHAPE_WEDGE,
      countrysideTileCount: customMap.countrysideTileCount ?? defaults.countrysideTileCount,
      coreTileCount: customMap.coreTileCount ?? defaults.coreTileCount,
      cityTileCount: customMap.cityTileCount ?? defaults.cityTileCount,
    };
    if (validateCustomMapConfig(resolved, defaults) !== null) {
      return null;
    }
  }
  if (higherLevelStart) {
    if (
      launchConfig.serverScenario ||
      !isValidHigherLevel(higherLevelStart.startingLevel) ||
      (higherLevelStart.influencePerLevel !== undefined &&
        !isValidHigherLevelInfluencePerLevel(higherLevelStart.influencePerLevel))
    ) {
      return null;
    }
  }
  const teamScenario = isTeamScenario(launchConfig.scenarioId);
  const resolvedTeams = teamScenario ? (selectedTeams ?? DEFAULT_2V2_TEAMS) : undefined;
  if (teamScenario && (!resolvedTeams || !isBalanced2v2(resolvedTeams))) {
    return null;
  }
  const effectiveAuctionHeroes = playerCount > 1 && auctionHeroes;
  const availableForAuction = getAvailableHeroes(enabledExpansions);
  if (effectiveAuctionHeroes && availableForAuction.length < playerCount) {
    return null;
  }
  const heroIds = effectiveAuctionHeroes
    ? availableForAuction.slice(0, playerCount)
    : selectedHeroes.slice(0, playerCount);
  if (
    heroIds.length !== playerCount ||
    heroIds.some((hero) => hero == null || !isHeroAvailable(hero, enabledExpansions))
  ) {
    return null;
  }

  const playerIds = Array.from(
    { length: playerCount },
    (_, i) => `${SETUP_PLAYER_ID_PREFIX}${i}`
  );
  const seats = heroIds.map((heroId, index) => ({
    playerId: playerIds[index]!,
    heroId: heroId!,
    controller: GAME_SEAT_CONTROLLER_LOCAL,
    ...(resolvedTeams ? { team: resolvedTeams[index]! } : {}),
  }));
  const nonStandardDayNight = supportsDayNightSequence(launchConfig)
    ? getNonStandardDayNightSequence(dayNightSequence)
    : undefined;
  const effectiveBalanced =
    balancedDevelopment && supportsBalancedDevelopment(launchConfig.scenarioId);
  const effectiveJustFame =
    justFameVariant && enabledExpansions.includes(EXPANSION_SHADES_OF_TEZLA);
  const effectiveControlOverOffers = playerCount === 1 && controlOverOffers;
  const effectiveMagicalSeals =
    playerCount >= 2 &&
    supportsMagicalSealsForScenario(launchConfig.scenarioId) &&
    !higherLevelStart
      ? magicalSeals
      : undefined;
  const effectiveGhostlyAttacks =
    playerCount >= 2 &&
    supportsMagicalSealsForScenario(launchConfig.scenarioId) &&
    !effectiveMagicalSeals &&
    ghostlyAttacks;
  const effectiveEnvyAndPity =
    playerCount >= 2 &&
    supportsEnvyAndPityForScenario(launchConfig.scenarioId) &&
    !effectiveMagicalSeals &&
    !effectiveGhostlyAttacks
      ? envyAndPity
      : undefined;
  const variants = normalizeCompetitiveVariants({
    magicalSeals: effectiveMagicalSeals,
    ghostlyAttacks: effectiveGhostlyAttacks,
    envyAndPity: effectiveEnvyAndPity,
  });
  const normalizedFriendlyVariants: FriendlyGameVariants | undefined = friendlyVariants
    ? {
        noInteractiveSpells: playerCount > 1 && friendlyVariants.noInteractiveSpells,
        noInteractiveSkills: playerCount > 1 && friendlyVariants.noInteractiveSkills,
        noPvpCombat: playerCount > 1 && friendlyVariants.noPvpCombat,
        friendlyMana: friendlyVariants.friendlyMana,
      }
    : undefined;
  const effectiveFriendlyVariants = hasAnyFriendlyVariant(normalizedFriendlyVariants)
    ? normalizedFriendlyVariants
    : undefined;
  const effectiveRandomCities =
    randomCities &&
    !isLifeAndDeathScenario(launchConfig.scenarioId) &&
    !isRealmOfTheDeadScenario(launchConfig.scenarioId) &&
    !isHiddenValleyScenario(launchConfig.scenarioId);

  return {
    launchMode: playerCount > 1 ? GAME_LAUNCH_MODE_HOTSEAT : GAME_LAUNCH_MODE_SOLO,
    playerIds,
    heroIds: heroIds as HeroId[],
    seats,
    scenarioId: launchConfig.scenarioId,
    ...(launchConfig.serverScenario ? { serverScenario: launchConfig.serverScenario } : {}),
    ...(enabledExpansions.length > 0 ? { enabledExpansions } : {}),
    ...(nonStandardDayNight ? { dayNightSequence: nonStandardDayNight } : {}),
    ...(effectiveBalanced ? { balancedDevelopment: true } : {}),
    ...(effectiveJustFame ? { justFameVariant: true } : {}),
    ...(effectiveRandomCities ? { randomCities: true } : {}),
    ...(randomTileOrientation ? { randomTileOrientation: true } : {}),
    ...(ambushVariant ? { ambushVariant: true } : {}),
    ...(pursuitVariant ? { pursuitVariant: true } : {}),
    ...(actionUpgrades ? { actionUpgrades: true } : {}),
    ...(playerCount >= 2 && interactiveCombatEnabled ? { interactiveCombatEnabled: true } : {}),
    ...(volkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED &&
    supportsVolkareCampVariant(launchConfig.scenarioId)
      ? { volkareCampTile }
      : {}),
    ...(rampageVariant !== RAMPAGE_VARIANT_NONE ? { rampageVariant } : {}),
    ...(effectiveControlOverOffers ? { controlOverOffers: true } : {}),
    ...(cityLevel !== undefined ? { cityLevel } : {}),
    ...(higherLevelStart ? { higherLevelStart } : {}),
    ...(draftAtStart ? { draftAtStart: true } : {}),
    ...(isVolkareScenario(launchConfig.scenarioId) && volkareCombatLevel
      ? { volkareCombatLevel }
      : {}),
    ...(isVolkareScenario(launchConfig.scenarioId) && volkareRaceLevel
      ? { volkareRaceLevel }
      : {}),
    ...(variants ? { variants } : {}),
    ...(effectiveFriendlyVariants ? { friendlyVariants: effectiveFriendlyVariants } : {}),
    ...(megapolis ? { megapolis } : {}),
    ...(effectiveAuctionHeroes ? { auctionHeroes: true } : {}),
    ...(hasCustomMap ? { customMap } : {}),
  };
}

export interface CreateOnlineRoomParams {
  readonly playerCount: number;
  readonly scenarioId: GameConfig["scenarioId"];
  readonly heroId?: HeroId;
  readonly auctionHeroes?: boolean;
  readonly dayNightSequence?: DayNightSequenceConfig;
  readonly balancedDevelopment?: boolean;
  readonly randomCities?: boolean;
  readonly randomTileOrientation?: boolean;
  readonly ambushVariant?: boolean;
  readonly pursuitVariant?: boolean;
  readonly actionUpgrades?: boolean;
  readonly interactiveCombatEnabled?: boolean;
  readonly rampageVariant?: RampageVariant;
  readonly volkareCampTile?: VolkareCampVariantMode;
  readonly randomizeTeams?: boolean;
  readonly cityLevel?: number;
  readonly startingLevel?: number;
  readonly higherLevelInfluencePerLevel?: number;
  readonly volkareCombatLevel?: VolkareCombatLevel;
  readonly volkareRaceLevel?: VolkareRaceLevel;
  readonly variants?: CompetitiveVariantsConfig;
  readonly friendlyVariants?: FriendlyGameVariants;
  readonly megapolis?: MegapolisConfig;
  readonly customMap?: CustomMapConfig;
  readonly draftAtStart?: boolean;
}

interface SetupScreenProps {
  /** Callback when local setup is complete and game should start. */
  readonly onComplete?: (config: GameConfig) => void;
  /** Local (solo/hotseat) or online room creation flow. */
  readonly mode?: SetupMode;
  /** Filter available scenarios for Solo vs Hotseat flows. */
  readonly scenarioFilter?: SetupScenarioFilter;
  /** Optional callback to return to Main Menu. */
  readonly onBackToMenu?: () => void;
  /** Optional directional shell transition when entering from the main menu. */
  readonly viewDir?: SetupViewDir;
  /** Callback when online room creation is confirmed. */
  readonly onCreateOnlineRoom?: (params: CreateOnlineRoomParams) => void | Promise<void>;
  /** Whether an online room creation request is currently in flight. */
  readonly isCreatingRoom?: boolean;
  /** Inline error from online room creation. */
  readonly createError?: string | null;
}

const STEP_ORDER: readonly SetupStepKey[] = [
  SETUP_STEP_ADVENTURE,
  SETUP_STEP_PARTY,
  SETUP_STEP_MARCH,
];

const CREATE_ONLINE_STEPS: readonly SetupSpineStep[] = [
  { key: SETUP_STEP_ADVENTURE, numeral: "I", label: "Adventure" },
  { key: SETUP_STEP_PARTY, numeral: "II", label: "Your Hero" },
];

export function filterScenariosForSetup(
  mode: SetupMode,
  scenarioFilter: SetupScenarioFilter
): readonly SetupScenarioOption[] {
  if (mode === SETUP_MODE_CREATE_ONLINE || scenarioFilter === SETUP_FILTER_HOTSEAT) {
    return SETUP_SCENARIOS.filter((scenario) => scenario.maxPlayers > 1);
  }
  if (scenarioFilter === SETUP_FILTER_SOLO) {
    return SETUP_SCENARIOS.filter((scenario) => scenario.minPlayers === 1);
  }
  return SETUP_SCENARIOS;
}

export function SetupScreen({
  onComplete,
  mode = SETUP_MODE_LOCAL,
  scenarioFilter = SETUP_FILTER_ALL,
  onBackToMenu,
  viewDir,
  onCreateOnlineRoom,
  isCreatingRoom = false,
  createError = null,
}: SetupScreenProps) {
  const isOnlineCreate = mode === SETUP_MODE_CREATE_ONLINE;
  const availableScenarios = useMemo(
    () => filterScenariosForSetup(mode, scenarioFilter),
    [mode, scenarioFilter]
  );
  const initialScenario = availableScenarios[0] ?? SETUP_SCENARIOS[0]!;
  const initialCount = initialScenario.minPlayers;
  const initialSeatCount = isOnlineCreate ? 1 : initialCount;

  const [step, setStep] = useState<SetupStepKey>(SETUP_STEP_ADVENTURE);
  /** Highest step the player has unlocked — gates spine navigation. */
  const [maxStep, setMaxStep] = useState(0);
  const [selectedScenarioKey, setSelectedScenarioKey] = useState<SetupScenarioKey>(
    initialScenario.key
  );
  const [playerCount, setPlayerCount] = useState(initialCount);
  const [selectedHeroes, setSelectedHeroes] = useState<(HeroId | null)[]>(() =>
    Array.from({ length: initialSeatCount }, () => null)
  );
  const [enabledExpansions, setEnabledExpansions] = useState<ExpansionId[]>([]);
  const [dayNightSequence, setDayNightSequence] = useState<DayNightSequenceConfig>({
    mode: DAY_NIGHT_MODE_STANDARD,
  });
  const [savedCustomPattern, setSavedCustomPattern] = useState<readonly TimeOfDay[]>(
    DEFAULT_CUSTOM_DAY_NIGHT_PATTERN
  );
  const [balancedDevelopment, setBalancedDevelopment] = useState(false);
  const [revealedMap, setRevealedMap] = useState(false);
  const [competitiveGlades, setCompetitiveGlades] = useState(false);
  const [epicDruidNights, setEpicDruidNights] = useState(false);
  const [justFameVariant, setJustFameVariant] = useState(false);
  const [randomCitiesRequested, setRandomCities] = useState(false);
  const [randomTileOrientation, setRandomTileOrientation] = useState(false);
  const [ambushVariant, setAmbushVariant] = useState(false);
  const [pursuitVariant, setPursuitVariant] = useState(false);
  const [actionUpgrades, setActionUpgrades] = useState(false);
  const [interactiveCombatEnabled, setInteractiveCombatEnabled] = useState(false);
  const [rampageVariant, setRampageVariant] = useState<RampageVariant>(RAMPAGE_VARIANT_NONE);
  const [volkareCampTile, setVolkareCampTile] = useState<VolkareCampVariantMode>(
    VOLKARE_CAMP_TILE_EXCLUDED
  );
  const [controlOverOffers, setControlOverOffers] = useState(false);
  const [draftAtStart, setDraftAtStart] = useState(false);
  const [higherLevelStartEnabled, setHigherLevelStartEnabled] = useState(false);
  const [higherLevelStartingLevel, setHigherLevelStartingLevel] = useState(3);
  const [higherLevelInfluencePerLevel, setHigherLevelInfluencePerLevel] = useState<number>(
    DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL
  );
  const [volkareCombatLevel, setVolkareCombatLevel] = useState<VolkareCombatLevel>("heroic");
  const [volkareRaceLevel, setVolkareRaceLevel] = useState<VolkareRaceLevel>("fair");
  const [magicalSeals, setMagicalSeals] = useState<MagicalSealsVariant | undefined>(undefined);
  const [ghostlyAttacks, setGhostlyAttacks] = useState(false);
  const [envyAndPity, setEnvyAndPity] = useState<EnvyAndPityVariant | undefined>(undefined);
  const [auctionHeroes, setAuctionHeroes] = useState(false);
  const [friendlyVariants, setFriendlyVariants] = useState<FriendlyGameVariants>(
    DEFAULT_FRIENDLY_VARIANTS
  );
  const [selectedTeams, setSelectedTeams] = useState<TeamId[]>(() => [...DEFAULT_2V2_TEAMS]);
  const [randomizeTeams, setRandomizeTeams] = useState(false);
  const [cityLevelOverride, setCityLevelOverride] = useState<number | undefined>(undefined);
  const [megapolisMode, setMegapolisMode] = useState<0 | 1 | 2>(0);
  const [megapolisLevel, setMegapolisLevel] = useState<number>(DEFAULT_MEGAPOLIS_LEVEL);
  const [customMapDraft, setCustomMapDraft] = useState<ResolvedMapSettings | null>(null);
  const [variantConflictNotice, setVariantConflictNotice] = useState<string | null>(null);
  /** Which seat the next hero picked goes to. */
  const [activeSeatIndex, setActiveSeatIndex] = useState(0);

  const scenario = getSetupScenario(selectedScenarioKey);
  const supportsRevealedMap = Boolean(scenario.launchVariantsRevealed);
  const supportsCompetitiveGlades = Boolean(scenario.launchVariantsCompetitive);
  const supportsEpicDruidNights = Boolean(
    scenario.launchVariantsEpic?.[toSetupPlayerCount(playerCount)]
  );
  const launchConfig = getLaunchConfig(
    scenario,
    playerCount,
    supportsRevealedMap && revealedMap,
    supportsCompetitiveGlades && competitiveGlades,
    supportsEpicDruidNights && epicDruidNights
  );
  const scenarioId = launchConfig?.scenarioId;
  const isCurrentTeamScenario = isTeamScenario(scenarioId);
  const teamsBalanced = !isCurrentTeamScenario || isBalanced2v2(selectedTeams);
  const supportsRandomCities =
    !isLostRelicScenario(selectedScenarioKey) &&
    !isLifeAndDeathScenario(selectedScenarioKey) &&
    !isRealmOfTheDeadScenario(selectedScenarioKey) &&
    !isHiddenValleyScenario(selectedScenarioKey);
  const supportsVolkareCamp = supportsVolkareCampVariant(scenarioId);
  const effectiveVolkareCampTile = supportsVolkareCamp
    ? volkareCampTile
    : VOLKARE_CAMP_TILE_EXCLUDED;
  const supportsMagicalSeals =
    playerCount >= 2 && supportsMagicalSealsForScenario(launchConfig?.scenarioId);
  const supportsEnvyAndPity =
    playerCount >= 2 && supportsEnvyAndPityForScenario(launchConfig?.scenarioId);
  const supportsHigherLevelStart = Boolean(launchConfig && !launchConfig.serverScenario);
  const effectiveMagicalSeals = supportsMagicalSeals ? magicalSeals : undefined;
  const effectiveGhostlyAttacks =
    supportsMagicalSeals && !effectiveMagicalSeals && ghostlyAttacks;
  const effectiveEnvyAndPity =
    supportsEnvyAndPity && !effectiveMagicalSeals && !effectiveGhostlyAttacks
      ? envyAndPity
      : undefined;
  const supportsRampageVariant = supportsHigherLevelStart;
  const effectiveActionUpgrades = supportsHigherLevelStart && actionUpgrades;
  const effectiveRampageVariant = supportsRampageVariant ? rampageVariant : RAMPAGE_VARIANT_NONE;
  const supportsDraftAtStart = supportsHigherLevelStart;
  const effectiveDraftAtStart = supportsDraftAtStart && draftAtStart;
  const effectiveHigherLevelStart = useMemo(
    () =>
      supportsHigherLevelStart && higherLevelStartEnabled && !effectiveMagicalSeals
        ? {
            startingLevel: higherLevelStartingLevel,
            influencePerLevel: higherLevelInfluencePerLevel,
          }
        : undefined,
    [
      supportsHigherLevelStart,
      higherLevelStartEnabled,
      effectiveMagicalSeals,
      higherLevelStartingLevel,
      higherLevelInfluencePerLevel,
    ]
  );
  const randomCities = supportsRandomCities && randomCitiesRequested;
  const effectiveExpansions = getScenarioExpansions(scenarioId, isOnlineCreate ? [] : enabledExpansions);
  const availableHeroes = getAvailableHeroes(effectiveExpansions);

  const requiredSeatCount = isOnlineCreate ? 1 : playerCount;
  const stepOrder = isOnlineCreate ? CREATE_ONLINE_STEPS : undefined;
  const stepIndex = STEP_ORDER.indexOf(step);
  const [stepTrack, setStepTrack] = useState<{
    readonly index: number;
    readonly dir: SetupStepDir | null;
  }>({ index: stepIndex, dir: null });
  if (stepIndex !== stepTrack.index) {
    setStepTrack({
      index: stepIndex,
      dir: computeStepDirection(stepTrack.index, stepIndex),
    });
  }
  const stepDir = stepTrack.dir;
  const prevAudioStepRef = useRef(stepIndex);
  useEffect(() => {
    if (prevAudioStepRef.current !== stepIndex) {
      prevAudioStepRef.current = stepIndex;
      playSound("pageTurn");
    }
  }, [stepIndex]);

  const supportsAuctionHeroes =
    playerCount > 1 && availableHeroes.length >= playerCount;
  const effectiveAuctionHeroes = supportsAuctionHeroes && auctionHeroes;
  const allSelected = useMemo(
    () =>
      effectiveAuctionHeroes ||
      (selectedHeroes.length === requiredSeatCount &&
        selectedHeroes.every((h) => h !== null)),
    [effectiveAuctionHeroes, selectedHeroes, requiredSeatCount]
  );
  const scenarioMapDefaults = getScenarioMapDefaults(launchConfig);
  const supportsCustomMap = Boolean(scenarioMapDefaults && scenarioMapDefaults.allowsCustomMap);
  const effectiveCustomMapSettings =
    supportsCustomMap && scenarioMapDefaults
      ? (customMapDraft ?? defaultSettingsFromScenario(scenarioMapDefaults))
      : undefined;
  const customMapError =
    supportsCustomMap && scenarioMapDefaults && effectiveCustomMapSettings
      ? validateCustomMapConfig(effectiveCustomMapSettings, scenarioMapDefaults)
      : null;
  const effectiveCustomMapOverride =
    supportsCustomMap &&
    scenarioMapDefaults &&
    effectiveCustomMapSettings &&
    customMapError === null
      ? diffCustomMapConfig(effectiveCustomMapSettings, scenarioMapDefaults)
      : undefined;
  const isLaunchable = Boolean(launchConfig) && customMapError === null;
  /** An invalid custom map blocks advancing past Adventure; an incomplete or imbalanced party blocks March. */
  const reachableStep = !isLaunchable
    ? 0
    : allSelected && (isOnlineCreate || teamsBalanced)
      ? maxStep
      : Math.min(maxStep, 1);
  const allowsDayNightSequence = Boolean(launchConfig && supportsDayNightSequence(launchConfig));
  const effectiveDayNightSequence = allowsDayNightSequence
    ? getNonStandardDayNightSequence(dayNightSequence)
    : undefined;
  const supportsBalanced = Boolean(
    launchConfig && supportsBalancedDevelopment(launchConfig.scenarioId)
  );
  const effectiveBalanced = supportsBalanced && balancedDevelopment;
  const supportsControlOverOffers = !isOnlineCreate && playerCount === 1;
  const effectiveControlOverOffers = supportsControlOverOffers && controlOverOffers;
  const effectiveJustFame =
    !isOnlineCreate &&
    effectiveExpansions.includes(EXPANSION_SHADES_OF_TEZLA) &&
    justFameVariant;
  const effectiveFriendlyVariants = useMemo<FriendlyGameVariants | undefined>(() => {
    const candidate: FriendlyGameVariants = {
      noInteractiveSpells: playerCount > 1 && friendlyVariants.noInteractiveSpells,
      noInteractiveSkills: playerCount > 1 && friendlyVariants.noInteractiveSkills,
      noPvpCombat: playerCount > 1 && friendlyVariants.noPvpCombat,
      friendlyMana: friendlyVariants.friendlyMana,
    };
    return hasAnyFriendlyVariant(candidate) ? candidate : undefined;
  }, [friendlyVariants, playerCount]);
  const cityLevelInfo = getSetupScenarioCityLevelInfo(scenario, playerCount);
  const effectiveCityLevel = cityLevelInfo ? cityLevelOverride : undefined;
  const scenarioMegapolisCityCount = getMegapolisCityCount(scenarioId);
  const isMegapolisBlockedByVolkareCamp =
    scenarioMegapolisCityCount !== null &&
    effectiveVolkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED;
  const megapolisCityCount = isMegapolisBlockedByVolkareCamp
    ? null
    : scenarioMegapolisCityCount;
  const effectiveMegapolis = useMemo<MegapolisConfig | undefined>(() => {
    if (megapolisCityCount === null || megapolisMode === 0) return undefined;
    const count = megapolisMode === 2 && megapolisCityCount === 2 ? 2 : 1;
    return { count, level: megapolisLevel };
  }, [megapolisCityCount, megapolisMode, megapolisLevel]);
  const defaultMapTiles = getSetupScenarioMap(
    selectedScenarioKey,
    playerCount,
    supportsRevealedMap && revealedMap,
    supportsCompetitiveGlades && competitiveGlades,
    supportsEpicDruidNights && epicDruidNights
  );
  const effectiveMapShape: MapShape | undefined =
    effectiveCustomMapOverride && effectiveCustomMapSettings && customMapError === null
      ? effectiveCustomMapSettings.mapShape
      : scenarioMapDefaults
        ? scenarioMapDefaults.mapShape
        : defaultMapTiles?.[0]?.tileId === TILE_STARTING_A
          ? MAP_SHAPE_WEDGE
          : undefined;
  const mapTiles = useMemo(() => {
    const isLifeAndDeath = isLifeAndDeathScenario(selectedScenarioKey);
    const constraintsForShape = (shapeId: MapShape): MapPreviewConstraints | undefined =>
      isLifeAndDeath && shapeId === MAP_SHAPE_OPEN4
        ? { forbiddenCityColumns: OPEN4_LIFE_AND_DEATH_FORBIDDEN_CITY_COLUMNS }
        : undefined;

    if (effectiveCustomMapOverride && effectiveCustomMapSettings && customMapError === null) {
      return buildCustomMapPreview(
        effectiveCustomMapSettings.mapShape,
        effectiveCustomMapSettings.countrysideTileCount,
        effectiveCustomMapSettings.coreTileCount,
        effectiveCustomMapSettings.cityTileCount,
        constraintsForShape(effectiveCustomMapSettings.mapShape)
      );
    }
    if (!defaultMapTiles) return undefined;
    if (scenarioMapDefaults) {
      if (!scenarioMapDefaults.allowsCustomMap) {
        return defaultMapTiles;
      }
      const shapeId = normalizeMapShapeId(scenarioMapDefaults.mapShape);
      return shapeId
        ? buildCanonicalScenarioPreview(shapeId, defaultMapTiles, constraintsForShape(shapeId))
        : defaultMapTiles;
    }
    // Training drills (Wedge): apply canonical balanced Wedge ordering too.
    if (defaultMapTiles[0]?.tileId === TILE_STARTING_A) {
      return buildCanonicalScenarioPreview(MAP_SHAPE_WEDGE, defaultMapTiles);
    }
    return defaultMapTiles;
  }, [
    effectiveCustomMapOverride,
    effectiveCustomMapSettings,
    customMapError,
    defaultMapTiles,
    selectedScenarioKey,
    scenarioMapDefaults,
  ]);

  const resizeSeats = useCallback(
    (count: number, expansions = effectiveExpansions) => {
      const targetLength = isOnlineCreate ? 1 : count;
      setSelectedHeroes((prev) =>
        Array.from({ length: targetLength }, (_, index) => {
          const hero = prev[index];
          return hero && isHeroAvailable(hero, expansions) ? hero : null;
        })
      );
    },
    [isOnlineCreate, effectiveExpansions]
  );

  const handleScenarioChange = useCallback(
    (key: SetupScenarioKey) => {
      const next = getSetupScenario(key);
      const nextCount = clampPlayerCount(playerCount, next);
      const nextLaunch = getLaunchConfig(next, nextCount);
      setSelectedScenarioKey(key);
      setPlayerCount(nextCount);
      const nextExpansions = getScenarioExpansions(nextLaunch?.scenarioId, isOnlineCreate ? [] : enabledExpansions);
      resizeSeats(nextCount, nextExpansions);
      if (!nextExpansions.includes(EXPANSION_SHADES_OF_TEZLA)) setJustFameVariant(false);
      if (!nextLaunch || !supportsBalancedDevelopment(nextLaunch.scenarioId)) {
        setBalancedDevelopment(false);
      }
      if (!next.launchVariantsRevealed) {
        setRevealedMap(false);
      }
      if (isVolkareScenario(key)) {
        setVolkareCombatLevel("heroic");
        setVolkareRaceLevel(isVolkareQuestScenario(key) ? "tight" : "fair");
      }
      if (!next.launchVariantsCompetitive) {
        setCompetitiveGlades(false);
      }
      if (!next.launchVariantsEpic?.[toSetupPlayerCount(nextCount)]) {
        setEpicDruidNights(false);
      }
      if (!nextLaunch || !isTeamScenario(nextLaunch.scenarioId)) {
        setSelectedTeams([...DEFAULT_2V2_TEAMS]);
        setRandomizeTeams(false);
      }
      if (!nextLaunch || nextLaunch.serverScenario) {
        setHigherLevelStartEnabled(false);
        setRampageVariant(RAMPAGE_VARIANT_NONE);
      }
      if (nextCount < 2 || !supportsMagicalSealsForScenario(nextLaunch?.scenarioId)) {
        setMagicalSeals(undefined);
        setGhostlyAttacks(false);
      }
      if (nextCount < 2 || !supportsEnvyAndPityForScenario(nextLaunch?.scenarioId)) {
        setEnvyAndPity(undefined);
      }
      const nextMegapolisCities = getMegapolisCityCount(nextLaunch?.scenarioId);
      if (nextMegapolisCities === null) {
        setMegapolisMode(0);
      } else if (nextMegapolisCities !== 2 && megapolisMode === 2) {
        setMegapolisMode(1);
      }
      if (nextCount < 2) {
        setAuctionHeroes(false);
        setFriendlyVariants((prev) => ({
          ...DEFAULT_FRIENDLY_VARIANTS,
          friendlyMana: prev.friendlyMana,
        }));
      }
      setCityLevelOverride(undefined);
      setCustomMapDraft(null);
      setVariantConflictNotice(null);
    },
    [playerCount, resizeSeats, isOnlineCreate, enabledExpansions, megapolisMode]
  );

  const handleToggleBalancedDevelopment = useCallback(() => {
    setBalancedDevelopment((prev) => !prev);
  }, []);

  const handleToggleRevealedMap = useCallback(() => {
    setRevealedMap((prev) => !prev);
    setCustomMapDraft(null);
  }, []);

  const handleToggleCompetitiveGlades = useCallback(() => {
    setCompetitiveGlades((prev) => !prev);
    setCustomMapDraft(null);
  }, []);

  const handleToggleEpicDruidNights = useCallback(() => {
    setEpicDruidNights((prev) => !prev);
    setCustomMapDraft(null);
  }, []);

  const handleToggleJustFameVariant = useCallback(() => {
    setJustFameVariant((prev) => !prev);
  }, []);

  const handleToggleRandomCities = useCallback(() => {
    setRandomCities((prev) => !prev);
  }, []);

  const handleToggleRandomTileOrientation = useCallback(() => {
    setRandomTileOrientation((prev) => !prev);
  }, []);

  const handleToggleAmbushVariant = useCallback(() => {
    setAmbushVariant((prev) => !prev);
  }, []);

  const handleTogglePursuitVariant = useCallback(() => {
    setPursuitVariant((prev) => !prev);
  }, []);

  const handleToggleActionUpgrades = useCallback(() => {
    setActionUpgrades((prev) => !prev);
  }, []);

  const handleToggleInteractiveCombat = useCallback(() => {
    setInteractiveCombatEnabled((prev) => !prev);
  }, []);

  const handleToggleControlOverOffers = useCallback(() => {
    setControlOverOffers((prev) => !prev);
  }, []);

  const handleToggleAuctionHeroes = useCallback(() => {
    setAuctionHeroes((prev) => !prev);
  }, []);

  const handleToggleHigherLevelStart = useCallback(() => {
    const next = !higherLevelStartEnabled;
    setHigherLevelStartEnabled(next);
    if (next && effectiveMagicalSeals !== undefined) {
      setMagicalSeals(undefined);
      setVariantConflictNotice(
        "Magical Seals turned off because Higher-Level Start is active."
      );
    } else {
      setVariantConflictNotice(null);
    }
  }, [higherLevelStartEnabled, effectiveMagicalSeals]);

  const handleMagicalSealsChange = useCallback(
    (variant: MagicalSealsVariant | undefined) => {
      setMagicalSeals(variant);
      if (variant !== undefined) {
        if (higherLevelStartEnabled) {
          setHigherLevelStartEnabled(false);
          setVariantConflictNotice(
            "Higher-Level Start turned off because Magical Seals is active."
          );
        } else {
          setVariantConflictNotice(null);
        }
        setGhostlyAttacks(false);
        setEnvyAndPity(undefined);
      } else {
        setVariantConflictNotice(null);
      }
    },
    [higherLevelStartEnabled]
  );

  const handleGhostlyAttacksChange = useCallback((enabled: boolean) => {
    setGhostlyAttacks(enabled);
    setVariantConflictNotice(null);
    if (enabled) {
      setMagicalSeals(undefined);
      setEnvyAndPity(undefined);
    }
  }, []);

  const handleEnvyAndPityChange = useCallback((variant: EnvyAndPityVariant | undefined) => {
    setEnvyAndPity(variant);
    setVariantConflictNotice(null);
    if (variant !== undefined) {
      setMagicalSeals(undefined);
      setGhostlyAttacks(false);
    }
  }, []);

  const handleVolkareCampTileChange = useCallback(
    (mode: VolkareCampVariantMode) => {
      setVolkareCampTile(mode);
      if (mode !== VOLKARE_CAMP_TILE_EXCLUDED && megapolisMode > 0) {
        setMegapolisMode(0);
        setVariantConflictNotice(
          "Megapolis turned off because Volkare's Camp replaces a city."
        );
      } else {
        setVariantConflictNotice(null);
      }
    },
    [megapolisMode]
  );

  const handleResetVariants = useCallback(() => {
    setRampageVariant(RAMPAGE_VARIANT_NONE);
    setAmbushVariant(false);
    setPursuitVariant(false);
    setInteractiveCombatEnabled(false);
    setMagicalSeals(undefined);
    setGhostlyAttacks(false);
    setEnvyAndPity(undefined);
    setHigherLevelStartEnabled(false);
    setDraftAtStart(false);
    setActionUpgrades(false);
    setAuctionHeroes(false);
    setControlOverOffers(false);
    setCityLevelOverride(undefined);
    setMegapolisMode(0);
    setVolkareCampTile(VOLKARE_CAMP_TILE_EXCLUDED);
    setRandomCities(false);
    setRandomTileOrientation(false);
    setCustomMapDraft(null);
    setDayNightSequence({ mode: DAY_NIGHT_MODE_STANDARD });
    setFriendlyVariants(DEFAULT_FRIENDLY_VARIANTS);
    setVariantConflictNotice(null);
  }, []);

  const handleToggleFriendlyVariant = useCallback((key: FriendlyGameVariantKey) => {
    setFriendlyVariants((prev) => ({ ...prev, [key]: !prev[key] }));
  }, []);

  const handlePlayerCountChange = useCallback(
    (count: number) => {
      const nextCount = clampPlayerCount(count, scenario);
      const nextLaunch = getLaunchConfig(
        scenario,
        nextCount,
        supportsRevealedMap && revealedMap,
        supportsCompetitiveGlades && competitiveGlades,
        supportsEpicDruidNights && epicDruidNights
      );
      const nextExpansions = getScenarioExpansions(
        nextLaunch?.scenarioId,
        isOnlineCreate ? [] : enabledExpansions
      );
      setPlayerCount(nextCount);
      if (nextCount < 2 || !supportsMagicalSealsForScenario(nextLaunch?.scenarioId)) {
        setMagicalSeals(undefined);
        setGhostlyAttacks(false);
      }
      if (nextCount < 2 || !supportsEnvyAndPityForScenario(nextLaunch?.scenarioId)) {
        setEnvyAndPity(undefined);
      }
      if (!nextLaunch || !isTeamScenario(nextLaunch.scenarioId)) {
        setSelectedTeams([...DEFAULT_2V2_TEAMS]);
        setRandomizeTeams(false);
      }
      resizeSeats(nextCount, nextExpansions);
      const nextMegapolisCities = getMegapolisCityCount(nextLaunch?.scenarioId);
      if (nextMegapolisCities === null) {
        setMegapolisMode(0);
      } else if (nextMegapolisCities !== 2 && megapolisMode === 2) {
        setMegapolisMode(1);
      }
      setCustomMapDraft(null);
      setVariantConflictNotice(null);
    },
    [
      megapolisMode,
      scenario,
      resizeSeats,
      isOnlineCreate,
      enabledExpansions,
      supportsRevealedMap,
      revealedMap,
      supportsCompetitiveGlades,
      competitiveGlades,
      supportsEpicDruidNights,
      epicDruidNights,
    ]
  );

  const createOnlineRoomWithOptions = useCallback(
    (seatSelection: { readonly auctionHeroes: true } | { readonly heroId: HeroId }) => {
      if (isCreatingRoom || !launchConfig || !onCreateOnlineRoom) return;
      const competitiveVariants = normalizeCompetitiveVariants({
        magicalSeals: effectiveMagicalSeals,
        ghostlyAttacks: effectiveGhostlyAttacks,
        envyAndPity: effectiveEnvyAndPity,
      });
      void onCreateOnlineRoom({
        playerCount,
        scenarioId: launchConfig.scenarioId,
        ...seatSelection,
        ...(effectiveDayNightSequence ? { dayNightSequence: effectiveDayNightSequence } : {}),
        ...(effectiveBalanced ? { balancedDevelopment: true } : {}),
        ...(randomCities ? { randomCities: true } : {}),
        ...(randomTileOrientation ? { randomTileOrientation: true } : {}),
        ...(ambushVariant ? { ambushVariant: true } : {}),
        ...(pursuitVariant ? { pursuitVariant: true } : {}),
        ...(effectiveActionUpgrades ? { actionUpgrades: true } : {}),
        ...(playerCount >= 2 && interactiveCombatEnabled ? { interactiveCombatEnabled: true } : {}),
        ...(effectiveVolkareCampTile !== VOLKARE_CAMP_TILE_EXCLUDED
          ? { volkareCampTile: effectiveVolkareCampTile }
          : {}),
        ...(effectiveRampageVariant !== RAMPAGE_VARIANT_NONE
          ? { rampageVariant: effectiveRampageVariant }
          : {}),
        ...(effectiveDraftAtStart ? { draftAtStart: true } : {}),
        ...(isCurrentTeamScenario && randomizeTeams ? { randomizeTeams: true } : {}),
        ...(effectiveCityLevel !== undefined ? { cityLevel: effectiveCityLevel } : {}),
        ...(effectiveHigherLevelStart
          ? {
              startingLevel: effectiveHigherLevelStart.startingLevel,
              higherLevelInfluencePerLevel: effectiveHigherLevelStart.influencePerLevel,
            }
          : {}),
        ...(isVolkareScenario(launchConfig.scenarioId)
          ? { volkareCombatLevel, volkareRaceLevel }
          : {}),
        ...(competitiveVariants ? { variants: competitiveVariants } : {}),
        ...(effectiveFriendlyVariants ? { friendlyVariants: effectiveFriendlyVariants } : {}),
        ...(effectiveMegapolis ? { megapolis: effectiveMegapolis } : {}),
        ...(effectiveCustomMapOverride ? { customMap: effectiveCustomMapOverride } : {}),
      });
    },
    [
      ambushVariant,
      effectiveActionUpgrades,
      effectiveBalanced,
      effectiveCityLevel,
      effectiveCustomMapOverride,
      effectiveDayNightSequence,
      effectiveDraftAtStart,
      effectiveEnvyAndPity,
      effectiveFriendlyVariants,
      effectiveGhostlyAttacks,
      effectiveHigherLevelStart,
      effectiveMagicalSeals,
      effectiveMegapolis,
      effectiveRampageVariant,
      effectiveVolkareCampTile,
      interactiveCombatEnabled,
      isCreatingRoom,
      isCurrentTeamScenario,
      launchConfig,
      onCreateOnlineRoom,
      playerCount,
      pursuitVariant,
      randomCities,
      randomTileOrientation,
      randomizeTeams,
      volkareCombatLevel,
      volkareRaceLevel,
    ]
  );

  /** Advance from Adventure → Party / Your Hero, or skip hero selection when Auctioning the Heroes is enabled. */
  const enterParty = useCallback(() => {
    if (!isLaunchable) return;
    if (effectiveAuctionHeroes) {
      if (isOnlineCreate) {
        createOnlineRoomWithOptions({ auctionHeroes: true });
        return;
      }
      if (isCurrentTeamScenario && !teamsBalanced) {
        setSelectedTeams([...DEFAULT_2V2_TEAMS]);
      }
      setStep(SETUP_STEP_MARCH);
      setMaxStep((m) => Math.max(m, 2));
      return;
    }
    resizeSeats(playerCount);
    setActiveSeatIndex(
      Math.max(
        selectedHeroes.findIndex((hero) => hero === null),
        0
      )
    );
    setStep(SETUP_STEP_PARTY);
    setMaxStep((m) => Math.max(m, 1));
  }, [
    createOnlineRoomWithOptions,
    effectiveAuctionHeroes,
    isCurrentTeamScenario,
    isLaunchable,
    isOnlineCreate,
    playerCount,
    resizeSeats,
    selectedHeroes,
    teamsBalanced,
  ]);

  const assignHero = useCallback(
    (hero: HeroId) => {
      const next = selectedHeroes.map((seated, index) =>
        index === activeSeatIndex ? hero : seated
      );
      const firstFree = next.findIndex((seated) => seated === null);
      setSelectedHeroes(next);
      // Once the party is full, the last seat stays active so it can be changed.
      if (firstFree >= 0) setActiveSeatIndex(firstFree);
    },
    [activeSeatIndex, selectedHeroes]
  );

  const clearSeat = useCallback((index: number) => {
    setSelectedHeroes((prev) => {
      const next = [...prev];
      next[index] = null;
      return next;
    });
    setActiveSeatIndex(index);
  }, []);

  const handleSelectTeam = useCallback((seatIndex: number, team: TeamId) => {
    setSelectedTeams((prev) => prev.map((existing, idx) => (idx === seatIndex ? team : existing)));
  }, []);

  const handleRandomizeTeams = useCallback(() => {
    const next: TeamId[] = [...DEFAULT_2V2_TEAMS];
    for (let i = next.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      const tmp = next[i]!;
      next[i] = next[j]!;
      next[j] = tmp;
    }
    setSelectedTeams(next);
  }, []);

  const handleToggleRandomizeTeams = useCallback(() => {
    setRandomizeTeams((prev) => !prev);
  }, []);

  const enterMarchOrCreate = useCallback(() => {
    if (!isLaunchable) return;
    if (isOnlineCreate) {
      const heroId = selectedHeroes[0];
      if (!heroId) return;
      createOnlineRoomWithOptions({ heroId });
      return;
    }

    if (!teamsBalanced) return;
    setStep(SETUP_STEP_MARCH);
    setMaxStep((m) => Math.max(m, 2));
  }, [createOnlineRoomWithOptions, isLaunchable, isOnlineCreate, selectedHeroes, teamsBalanced]);

  const goToStep = useCallback(
    (index: number) => {
      if (index === stepIndex || index > reachableStep) return;
      const target = STEP_ORDER[index]!;
      if (target === SETUP_STEP_PARTY) enterParty();
      else setStep(target);
    },
    [enterParty, reachableStep, stepIndex]
  );

  const toggleExpansion = useCallback(
    (expansionId: ExpansionId) => {
      const nextSet = new Set(enabledExpansions);
      if (nextSet.has(expansionId)) {
        nextSet.delete(expansionId);
      } else {
        nextSet.add(expansionId);
      }
      const nextExpansions = ALL_EXPANSIONS.filter((exp) => nextSet.has(exp));
      const effective = getScenarioExpansions(scenarioId, nextExpansions);
      setEnabledExpansions(nextExpansions);
      if (!effective.includes(EXPANSION_SHADES_OF_TEZLA)) {
        setJustFameVariant(false);
      }
      resizeSeats(playerCount, effective);
    },
    [enabledExpansions, scenarioId, playerCount, resizeSeats]
  );

  const handleDayNightSequenceChange = useCallback((next: DayNightSequenceConfig) => {
    setDayNightSequence(next);
    if (next.mode === DAY_NIGHT_MODE_CUSTOM && next.pattern.length > 0) {
      setSavedCustomPattern(next.pattern);
    }
  }, []);

  const handleLaunch = useCallback(() => {
    if (!allSelected || !launchConfig || !onComplete) return;
    const config = createGameConfigForSetup(
      playerCount,
      selectedHeroes,
      launchConfig,
      enabledExpansions,
      dayNightSequence,
      effectiveBalanced,
      effectiveJustFame,
      effectiveCityLevel,
      randomCities,
      randomTileOrientation,
      ambushVariant,
      pursuitVariant,
      effectiveControlOverOffers,
      isCurrentTeamScenario ? selectedTeams : undefined,
      effectiveHigherLevelStart,
      volkareCombatLevel,
      volkareRaceLevel,
      effectiveVolkareCampTile,
      effectiveMagicalSeals,
      effectiveGhostlyAttacks,
      effectiveEnvyAndPity,
      effectiveRampageVariant,
      effectiveCustomMapOverride,
      effectiveFriendlyVariants,
      effectiveMegapolis,
      playerCount >= 2 && interactiveCombatEnabled,
      effectiveAuctionHeroes,
      effectiveDraftAtStart,
      effectiveActionUpgrades
    );
    if (config) onComplete(config);
  }, [
    allSelected,
    effectiveAuctionHeroes,
    dayNightSequence,
    effectiveBalanced,
    effectiveCityLevel,
    effectiveControlOverOffers,
    effectiveFriendlyVariants,
    effectiveGhostlyAttacks,
    effectiveCustomMapOverride,
    effectiveHigherLevelStart,
    effectiveMegapolis,
    effectiveJustFame,
    effectiveVolkareCampTile,
    effectiveMagicalSeals,
    effectiveEnvyAndPity,
    effectiveRampageVariant,
    effectiveDraftAtStart,
    enabledExpansions,
    isCurrentTeamScenario,
    launchConfig,
    playerCount,
    randomCities,
    randomTileOrientation,
    ambushVariant,
    pursuitVariant,
    effectiveActionUpgrades,
    interactiveCombatEnabled,
    selectedHeroes,
    selectedTeams,
    volkareCombatLevel,
    volkareRaceLevel,
    onComplete,
  ]);

  return (
    <div className="setup-screen" data-view-dir={viewDir}>
      <SetupSpine
        stepIndex={stepIndex}
        maxStep={reachableStep}
        scenarioTitle={scenario.title}
        steps={stepOrder}
        subtitle={isOnlineCreate ? "Create Online Game" : "The Muster"}
        isLocked={isCreatingRoom}
        onGoToStep={goToStep}
        onBackToMenu={onBackToMenu}
      />

      {step === SETUP_STEP_ADVENTURE && (
        <AdventureStep
          scenarios={availableScenarios}
          categoryLabels={SETUP_CATEGORY_LABELS}
          selectedScenarioKey={selectedScenarioKey}
          scenario={scenario}
          playerCount={playerCount}
          allowMultiplePlayers={scenarioFilter !== SETUP_FILTER_SOLO}
          mapTiles={mapTiles}
          mapShape={effectiveMapShape}
          isLaunchable={isLaunchable}
          nextLabel={
            effectiveAuctionHeroes
              ? isOnlineCreate
                ? "Create room"
                : "Review setup"
              : isOnlineCreate
                ? "Choose your hero"
                : undefined
          }
          enabledExpansions={!isOnlineCreate ? effectiveExpansions : undefined}
          requiredExpansions={getScenarioExpansions(scenarioId)}
          onToggleExpansion={!isOnlineCreate ? toggleExpansion : undefined}
          dayNightSequence={allowsDayNightSequence ? dayNightSequence : undefined}
          savedCustomPattern={savedCustomPattern}
          onDayNightSequenceChange={
            allowsDayNightSequence ? handleDayNightSequenceChange : undefined
          }
          balancedDevelopment={supportsBalanced ? balancedDevelopment : undefined}
          onToggleBalancedDevelopment={
            supportsBalanced ? handleToggleBalancedDevelopment : undefined
          }
          revealedMap={supportsRevealedMap ? revealedMap : undefined}
          onToggleRevealedMap={supportsRevealedMap ? handleToggleRevealedMap : undefined}
          competitiveGlades={supportsCompetitiveGlades ? competitiveGlades : undefined}
          onToggleCompetitiveGlades={
            supportsCompetitiveGlades ? handleToggleCompetitiveGlades : undefined
          }
          epicDruidNights={supportsEpicDruidNights ? epicDruidNights : undefined}
          onToggleEpicDruidNights={
            supportsEpicDruidNights ? handleToggleEpicDruidNights : undefined
          }
          justFameVariant={!isOnlineCreate ? justFameVariant : undefined}
          onToggleJustFameVariant={!isOnlineCreate ? handleToggleJustFameVariant : undefined}
          randomCities={supportsRandomCities ? randomCities : undefined}
          onToggleRandomCities={handleToggleRandomCities}
          randomTileOrientation={randomTileOrientation}
          onToggleRandomTileOrientation={handleToggleRandomTileOrientation}
          ambushVariant={ambushVariant}
          onToggleAmbushVariant={handleToggleAmbushVariant}
          pursuitVariant={pursuitVariant}
          onTogglePursuitVariant={handleTogglePursuitVariant}
          actionUpgrades={supportsHigherLevelStart ? actionUpgrades : undefined}
          onToggleActionUpgrades={
            supportsHigherLevelStart ? handleToggleActionUpgrades : undefined
          }
          interactiveCombatEnabled={playerCount >= 2 ? interactiveCombatEnabled : undefined}
          onToggleInteractiveCombat={
            playerCount >= 2 ? handleToggleInteractiveCombat : undefined
          }
          volkareCampTile={supportsVolkareCamp ? volkareCampTile : undefined}
          onVolkareCampTileChange={supportsVolkareCamp ? handleVolkareCampTileChange : undefined}
          rampageVariant={supportsRampageVariant ? rampageVariant : undefined}
          onRampageVariantChange={supportsRampageVariant ? setRampageVariant : undefined}
          draftAtStart={supportsDraftAtStart ? draftAtStart : undefined}
          onToggleDraftAtStart={
            supportsDraftAtStart ? () => setDraftAtStart((prev) => !prev) : undefined
          }
          controlOverOffers={supportsControlOverOffers ? controlOverOffers : undefined}
          onToggleControlOverOffers={
            supportsControlOverOffers ? handleToggleControlOverOffers : undefined
          }
          higherLevelStartEnabled={supportsHigherLevelStart ? higherLevelStartEnabled : undefined}
          higherLevelStartingLevel={supportsHigherLevelStart ? higherLevelStartingLevel : undefined}
          higherLevelInfluencePerLevel={
            supportsHigherLevelStart ? higherLevelInfluencePerLevel : undefined
          }
          onToggleHigherLevelStart={
            supportsHigherLevelStart ? handleToggleHigherLevelStart : undefined
          }
          onHigherLevelStartingLevelChange={
            supportsHigherLevelStart ? setHigherLevelStartingLevel : undefined
          }
          onHigherLevelInfluencePerLevelChange={
            supportsHigherLevelStart ? setHigherLevelInfluencePerLevel : undefined
          }
          volkareCombatLevel={
            isVolkareScenario(selectedScenarioKey) ? volkareCombatLevel : undefined
          }
          volkareRaceLevel={
            isVolkareScenario(selectedScenarioKey) ? volkareRaceLevel : undefined
          }
          onVolkareCombatLevelChange={
            isVolkareScenario(selectedScenarioKey) ? setVolkareCombatLevel : undefined
          }
          onVolkareRaceLevelChange={
            isVolkareScenario(selectedScenarioKey) ? setVolkareRaceLevel : undefined
          }
          magicalSeals={effectiveMagicalSeals}
          onMagicalSealsChange={supportsMagicalSeals ? handleMagicalSealsChange : undefined}
          ghostlyAttacks={effectiveGhostlyAttacks}
          onGhostlyAttacksChange={supportsMagicalSeals ? handleGhostlyAttacksChange : undefined}
          envyAndPity={effectiveEnvyAndPity}
          onEnvyAndPityChange={supportsEnvyAndPity ? handleEnvyAndPityChange : undefined}
          auctionHeroes={supportsAuctionHeroes ? auctionHeroes : undefined}
          onToggleAuctionHeroes={supportsAuctionHeroes ? handleToggleAuctionHeroes : undefined}
          friendlyVariants={friendlyVariants}
          onToggleFriendlyVariant={handleToggleFriendlyVariant}
          megapolisCityCount={scenarioMegapolisCityCount ?? undefined}
          megapolisBlockedReason={
            isMegapolisBlockedByVolkareCamp ? MEGAPOLIS_BLOCKED_BY_VOLKARE_CAMP_REASON : undefined
          }
          megapolisMode={scenarioMegapolisCityCount !== null ? megapolisMode : undefined}
          megapolisLevel={scenarioMegapolisCityCount !== null ? megapolisLevel : undefined}
          onMegapolisModeChange={scenarioMegapolisCityCount !== null ? setMegapolisMode : undefined}
          onMegapolisLevelChange={
            scenarioMegapolisCityCount !== null ? setMegapolisLevel : undefined
          }
          cityLevelInfo={cityLevelInfo}
          cityLevel={effectiveCityLevel}
          onCityLevelChange={cityLevelInfo ? setCityLevelOverride : undefined}
          customMapDefaults={supportsCustomMap ? scenarioMapDefaults : undefined}
          customMapSettings={effectiveCustomMapSettings}
          customMapModified={effectiveCustomMapOverride !== undefined}
          customMapError={customMapError}
          onCustomMapChange={supportsCustomMap ? setCustomMapDraft : undefined}
          onResetCustomMap={supportsCustomMap ? () => setCustomMapDraft(null) : undefined}
          variantConflictNotice={variantConflictNotice}
          onResetVariants={handleResetVariants}
          onSelectScenario={handleScenarioChange}
          onPlayerCountChange={handlePlayerCountChange}
          isSubmitting={isOnlineCreate && effectiveAuctionHeroes ? isCreatingRoom : false}
          errorMessage={isOnlineCreate && effectiveAuctionHeroes ? createError : null}
          stepDir={stepDir}
          onNext={enterParty}
        />
      )}

      {step === SETUP_STEP_PARTY && (
        <MusterStep
          availableHeroes={availableHeroes}
          seats={selectedHeroes}
          activeSeatIndex={activeSeatIndex}
          allSelected={allSelected}
          onlineRoomSize={isOnlineCreate ? playerCount : undefined}
          teams={isCurrentTeamScenario && !isOnlineCreate ? selectedTeams : undefined}
          teamsBalanced={teamsBalanced}
          randomizeTeams={isCurrentTeamScenario && isOnlineCreate ? randomizeTeams : undefined}
          isLostLegionEnabled={effectiveExpansions.includes(EXPANSION_LOST_LEGION)}
          isSubmitting={isCreatingRoom}
          errorMessage={createError}
          stepDir={stepDir}
          onSelectSeat={setActiveSeatIndex}
          onAssignHero={assignHero}
          onClearSeat={clearSeat}
          onSelectTeam={isCurrentTeamScenario && !isOnlineCreate ? handleSelectTeam : undefined}
          onRandomizeTeams={isCurrentTeamScenario && !isOnlineCreate ? handleRandomizeTeams : undefined}
          onToggleRandomizeTeams={
            isCurrentTeamScenario && isOnlineCreate ? handleToggleRandomizeTeams : undefined
          }
          onBack={() => setStep(SETUP_STEP_ADVENTURE)}
          onNext={enterMarchOrCreate}
        />
      )}

      {step === SETUP_STEP_MARCH && !isOnlineCreate && (
        <MarchReview
          scenario={scenario}
          seats={selectedHeroes}
          teams={isCurrentTeamScenario ? selectedTeams : undefined}
          mapTiles={mapTiles}
          mapShape={effectiveMapShape}
          enabledExpansions={effectiveExpansions}
          dayNightSequence={effectiveDayNightSequence}
          balancedDevelopment={effectiveBalanced}
          revealedMap={supportsRevealedMap && revealedMap}
          competitiveGlades={supportsCompetitiveGlades && competitiveGlades}
          epicDruidNights={supportsEpicDruidNights && epicDruidNights}
          justFameVariant={effectiveJustFame}
          randomCities={randomCities}
          randomTileOrientation={randomTileOrientation}
          ambushVariant={ambushVariant}
          pursuitVariant={pursuitVariant}
          actionUpgrades={effectiveActionUpgrades}
          interactiveCombatEnabled={playerCount >= 2 && interactiveCombatEnabled}
          rampageVariant={effectiveRampageVariant}
          volkareCampTile={effectiveVolkareCampTile}
          volkareCombatLevel={isVolkareScenario(scenarioId) ? volkareCombatLevel : undefined}
          volkareRaceLevel={isVolkareScenario(scenarioId) ? volkareRaceLevel : undefined}
          draftAtStart={effectiveDraftAtStart}
          controlOverOffers={effectiveControlOverOffers}
          higherLevelStart={effectiveHigherLevelStart}
          magicalSeals={effectiveMagicalSeals}
          ghostlyAttacks={effectiveGhostlyAttacks}
          envyAndPity={effectiveEnvyAndPity}
          auctionHeroes={effectiveAuctionHeroes}
          friendlyVariants={effectiveFriendlyVariants}
          megapolis={effectiveMegapolis}
          cityLevel={effectiveCityLevel}
          customMap={effectiveCustomMapOverride}
          isLaunchable={isLaunchable}
          stepDir={stepDir}
          onBack={
            effectiveAuctionHeroes
              ? () => setStep(SETUP_STEP_ADVENTURE)
              : enterParty
          }
          onLaunch={handleLaunch}
        />
      )}
    </div>
  );
}
