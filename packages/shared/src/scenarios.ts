/**
 * Scenario types and constants for Mage Knight
 *
 * Scenarios define the rules, map shape, and win conditions for a game.
 */

import type { HexDirection } from "./hex.js";
import type { ScenarioScoringConfig } from "./scoring/index.js";

// === Tactic Removal Modes ===
// Defines what happens to tactics at end of each day/night
export const TACTIC_REMOVAL_NONE = "none" as const; // Tactics collected and re-displayed each round
export const TACTIC_REMOVAL_ALL_USED = "all_used" as const; // All tactics used this round removed from game
export const TACTIC_REMOVAL_VOTE_ONE = "vote_one" as const; // Players agree to remove ONE used tactic (co-op)

export type TacticRemovalMode =
  | typeof TACTIC_REMOVAL_NONE
  | typeof TACTIC_REMOVAL_ALL_USED
  | typeof TACTIC_REMOVAL_VOTE_ONE;

// === Dummy Player Tactic Order ===
// Defines when dummy player selects their tactic
export const DUMMY_TACTIC_NONE = "none" as const; // No dummy player
export const DUMMY_TACTIC_AFTER_HUMANS = "after_humans" as const; // Human picks first, dummy gets random
export const DUMMY_TACTIC_BEFORE_HUMANS = "before_humans" as const; // Dummy gets random first, then humans

export type DummyTacticOrder =
  | typeof DUMMY_TACTIC_NONE
  | typeof DUMMY_TACTIC_AFTER_HUMANS
  | typeof DUMMY_TACTIC_BEFORE_HUMANS;

// === Scenario IDs ===
export const SCENARIO_FIRST_RECONNAISSANCE = "first_reconnaissance" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_2P = "first_reconnaissance_2p" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_3P = "first_reconnaissance_3p" as const;
export const SCENARIO_FIRST_RECONNAISSANCE_4P = "first_reconnaissance_4p" as const;
export const SCENARIO_SOLO_CONQUEST = "solo_conquest" as const;
export const SCENARIO_FULL_CONQUEST = "full_conquest" as const;
export const SCENARIO_FULL_CONQUEST_2P = "full_conquest_2p" as const;
export const SCENARIO_FULL_CONQUEST_3P = "full_conquest_3p" as const;
export const SCENARIO_FULL_CONQUEST_4P = "full_conquest_4p" as const;
export const SCENARIO_BLITZ_CONQUEST = "blitz_conquest" as const;
export const SCENARIO_BLITZ_CONQUEST_2P = "blitz_conquest_2p" as const;
export const SCENARIO_BLITZ_CONQUEST_3P = "blitz_conquest_3p" as const;
export const SCENARIO_BLITZ_CONQUEST_4P = "blitz_conquest_4p" as const;

export type ScenarioId =
  | typeof SCENARIO_FIRST_RECONNAISSANCE
  | typeof SCENARIO_FIRST_RECONNAISSANCE_2P
  | typeof SCENARIO_FIRST_RECONNAISSANCE_3P
  | typeof SCENARIO_FIRST_RECONNAISSANCE_4P
  | typeof SCENARIO_SOLO_CONQUEST
  | typeof SCENARIO_FULL_CONQUEST
  | typeof SCENARIO_FULL_CONQUEST_2P
  | typeof SCENARIO_FULL_CONQUEST_3P
  | typeof SCENARIO_FULL_CONQUEST_4P
  | typeof SCENARIO_BLITZ_CONQUEST
  | typeof SCENARIO_BLITZ_CONQUEST_2P
  | typeof SCENARIO_BLITZ_CONQUEST_3P
  | typeof SCENARIO_BLITZ_CONQUEST_4P;

/** Human-readable scenario titles for UI copy */
export const SCENARIO_DISPLAY_NAMES: Record<ScenarioId, string> = {
  [SCENARIO_FIRST_RECONNAISSANCE]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_2P]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_3P]: "First Reconnaissance",
  [SCENARIO_FIRST_RECONNAISSANCE_4P]: "First Reconnaissance",
  [SCENARIO_SOLO_CONQUEST]: "Solo Conquest",
  [SCENARIO_FULL_CONQUEST]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_2P]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_3P]: "Full Conquest",
  [SCENARIO_FULL_CONQUEST_4P]: "Full Conquest",
  [SCENARIO_BLITZ_CONQUEST]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_2P]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_3P]: "Blitz Conquest",
  [SCENARIO_BLITZ_CONQUEST_4P]: "Blitz Conquest",
};

// === Map Shape Types ===
export const MAP_SHAPE_WEDGE = "wedge" as const;
export const MAP_SHAPE_OPEN = "open" as const;
export const MAP_SHAPE_OPEN_3 = "open_3" as const;
export const MAP_SHAPE_OPEN_4 = "open_4" as const;
export const MAP_SHAPE_OPEN_5 = "open_5" as const;

export type MapShape =
  | typeof MAP_SHAPE_WEDGE
  | typeof MAP_SHAPE_OPEN
  | typeof MAP_SHAPE_OPEN_3
  | typeof MAP_SHAPE_OPEN_4
  | typeof MAP_SHAPE_OPEN_5;

// === Map Shape Configuration ===
/**
 * Configuration for map shape initialization and expansion.
 * Defines starting tile, initial tile placement positions, and valid expansion directions.
 */
export interface MapShapeConfig {
  /** The starting tile to place at origin (0,0) */
  readonly startingTile: "starting_a" | "starting_b";

  /** Positions where initial countryside tiles are placed adjacent to starting tile */
  readonly initialTilePositions: readonly HexDirection[];

  /** Valid directions for tile exploration/expansion */
  readonly expansionDirections: readonly HexDirection[];
}

export const MAP_SHAPE_CONFIGS: Record<MapShape, MapShapeConfig> = {
  [MAP_SHAPE_WEDGE]: {
    startingTile: "starting_a",
    initialTilePositions: ["NE", "E"],
    expansionDirections: ["NE", "E"],
  },
  [MAP_SHAPE_OPEN]: {
    startingTile: "starting_a",
    initialTilePositions: ["NE", "E"],
    expansionDirections: ["NE", "E", "SE", "SW", "W", "NW"],
  },
  [MAP_SHAPE_OPEN_3]: {
    startingTile: "starting_b",
    initialTilePositions: ["NE", "E", "SE"],
    expansionDirections: ["NE", "E", "SE", "SW", "W", "NW"],
  },
  [MAP_SHAPE_OPEN_4]: {
    startingTile: "starting_b",
    initialTilePositions: ["NE", "E", "SE", "SW"],
    expansionDirections: ["NE", "E", "SE", "SW", "W", "NW"],
  },
  [MAP_SHAPE_OPEN_5]: {
    startingTile: "starting_b",
    initialTilePositions: ["NE", "E", "SE", "SW", "W"],
    expansionDirections: ["NE", "E", "SE", "SW", "W", "NW"],
  },
};

// === Expansion IDs ===
export const EXPANSION_LOST_LEGION = "lost_legion" as const;
export const EXPANSION_KRANG = "krang" as const;
export const EXPANSION_SHADES_OF_TEZLA = "shades_of_tezla" as const;

export type ExpansionId =
  | typeof EXPANSION_LOST_LEGION
  | typeof EXPANSION_KRANG
  | typeof EXPANSION_SHADES_OF_TEZLA;

export const ALL_EXPANSIONS: readonly ExpansionId[] = [
  EXPANSION_LOST_LEGION,
  EXPANSION_KRANG,
  EXPANSION_SHADES_OF_TEZLA,
] as const;

export const EXPANSION_DISPLAY_NAMES: Record<ExpansionId, string> = {
  [EXPANSION_LOST_LEGION]: "The Lost Legion",
  [EXPANSION_KRANG]: "Krang",
  [EXPANSION_SHADES_OF_TEZLA]: "Shades of Tezla",
};

// === End Trigger Types ===
export const END_TRIGGER_CITY_REVEALED = "city_revealed" as const;
export const END_TRIGGER_CITY_CONQUERED = "city_conquered" as const;
export const END_TRIGGER_ROUND_LIMIT = "round_limit" as const;

export type ScenarioEndTriggerType =
  | typeof END_TRIGGER_CITY_REVEALED
  | typeof END_TRIGGER_CITY_CONQUERED
  | typeof END_TRIGGER_ROUND_LIMIT;

export interface ScenarioEndTrigger {
  readonly type: ScenarioEndTriggerType;
}

// === Scoring Rule Types ===
export const SCORING_CATEGORY_EXPLORATION = "exploration" as const;
export const SCORING_CATEGORY_COMBAT = "combat" as const;
export const SCORING_CATEGORY_CONQUEST = "conquest" as const;
export const SCORING_CATEGORY_ACHIEVEMENTS = "achievements" as const;

export type ScoringCategory =
  | typeof SCORING_CATEGORY_EXPLORATION
  | typeof SCORING_CATEGORY_COMBAT
  | typeof SCORING_CATEGORY_CONQUEST
  | typeof SCORING_CATEGORY_ACHIEVEMENTS;

export interface ScoringRule {
  readonly id: string;
  readonly description: string;
  readonly points: number | "per_item";
  readonly category: ScoringCategory;
}

// === Fame Source Reasons (for tracking) ===
export const FAME_SOURCE_TILE_EXPLORED = "tile_explored" as const;
export const FAME_SOURCE_ENEMY_DEFEATED = "enemy_defeated" as const;
export const FAME_SOURCE_SITE_CONQUERED = "site_conquered" as const;

export type FameSource =
  | typeof FAME_SOURCE_TILE_EXPLORED
  | typeof FAME_SOURCE_ENEMY_DEFEATED
  | typeof FAME_SOURCE_SITE_CONQUERED;

// === Scenario Configuration ===
export interface ScenarioConfig {
  readonly id: ScenarioId;
  readonly name: string;
  readonly description: string;

  // Map setup
  readonly countrysideTileCount: number;
  readonly coreTileCount: number;
  readonly cityTileCount: number;
  readonly mapShape: MapShape;

  // Round limits
  readonly dayRounds: number;
  readonly nightRounds: number;
  readonly totalRounds: number;

  // Player setup
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly startingFame: number;
  readonly startingReputation: number;

  // Special rules
  readonly skillsEnabled: boolean;
  readonly eliteUnitsEnabled: boolean;
  readonly pvpEnabled: boolean;
  readonly spellsAvailable: boolean;
  readonly advancedActionsAvailable: boolean;
  readonly enabledExpansions: readonly ExpansionId[]; // which expansions are active
  readonly famePerTileExplored: number; // 0 for scenarios that don't give fame for exploration
  readonly citiesCanBeEntered: boolean; // false for First Reconnaissance
  readonly defaultCityLevel: number; // garrison level for cities (1-11)

  // Tactic handling
  readonly tacticRemovalMode: TacticRemovalMode;
  readonly dummyTacticOrder: DummyTacticOrder;

  // End condition
  readonly endTrigger: ScenarioEndTrigger;

  // Scoring
  readonly scoringRules: readonly ScoringRule[];

  /** Optional scoring configuration. If not provided, uses basic fame only. */
  readonly scoringConfig?: ScenarioScoringConfig;
}
