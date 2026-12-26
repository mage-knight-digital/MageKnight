/**
 * Scoring system constants for Mage Knight
 *
 * Runtime string-literal wire constants for base score modes, achievement modes,
 * achievement categories, and scoring module types. Canonical wire types live in
 * Rust `mk-types/src/scoring.rs` (exported via `ts-rs`).
 */

// =============================================================================
// BASE SCORE MODE CONSTANTS
// =============================================================================

/**
 * Individual Fame - Each player's own Fame (competitive modes)
 */
export const BASE_SCORE_INDIVIDUAL_FAME = "individual_fame" as const;

/**
 * Lowest Fame - Use the lowest Fame of all players (co-op modes)
 */
export const BASE_SCORE_LOWEST_FAME = "lowest_fame" as const;

/**
 * Victory Points - Alternative scoring system (some team scenarios)
 */
export const BASE_SCORE_VICTORY_POINTS = "victory_points" as const;

/**
 * None - No scoring, position/condition-based victory only
 */
export const BASE_SCORE_NONE = "none" as const;

// =============================================================================
// ACHIEVEMENT MODE CONSTANTS
// =============================================================================

/**
 * Competitive - Compare players, award titles to winners
 */
export const ACHIEVEMENT_MODE_COMPETITIVE = "competitive" as const;

/**
 * Solo - No titles (no comparison), just calculate per-category scores
 */
export const ACHIEVEMENT_MODE_SOLO = "solo" as const;

/**
 * Co-op Best Only - No titles, score only best player per category
 */
export const ACHIEVEMENT_MODE_COOP_BEST_ONLY = "coop_best_only" as const;

/**
 * Co-op Lowest Only - No titles, score only lowest player per category (Balanced Development)
 */
export const ACHIEVEMENT_MODE_COOP_LOWEST_ONLY = "coop_lowest_only" as const;

// =============================================================================
// ACHIEVEMENT CATEGORY CONSTANTS
// =============================================================================

/**
 * Greatest Knowledge - Spells and Advanced Actions
 * +2 per Spell, +1 per Advanced Action
 * Title: +3 (+1 if tied)
 */
export const ACHIEVEMENT_GREATEST_KNOWLEDGE = "greatest_knowledge" as const;

/**
 * Greatest Loot - Artifacts and Crystals
 * +2 per Artifact, +1 per 2 crystals
 * Title: +3 (+1 if tied)
 */
export const ACHIEVEMENT_GREATEST_LOOT = "greatest_loot" as const;

/**
 * Greatest Leader - Unit levels
 * +1 per unit level (wounded units count as half)
 * Title: +3 (+1 if tied)
 */
export const ACHIEVEMENT_GREATEST_LEADER = "greatest_leader" as const;

/**
 * Greatest Conqueror - Shields on fortified sites
 * +2 per shield on keep/tower/monastery
 * Title: +3 (+1 if tied)
 */
export const ACHIEVEMENT_GREATEST_CONQUEROR = "greatest_conqueror" as const;

/**
 * Greatest Adventurer - Shields on adventure sites
 * +2 per shield on adventure site
 * Title: +3 (+1 if tied)
 */
export const ACHIEVEMENT_GREATEST_ADVENTURER = "greatest_adventurer" as const;

/**
 * Greatest Beating - Wounds in deck (negative)
 * -2 per wound in deck
 * Penalty: -3 for most wounds (-1 if tied)
 */
export const ACHIEVEMENT_GREATEST_BEATING = "greatest_beating" as const;

/**
 * All achievement categories in standard order
 */
export const ALL_ACHIEVEMENT_CATEGORIES = [
  ACHIEVEMENT_GREATEST_KNOWLEDGE,
  ACHIEVEMENT_GREATEST_LOOT,
  ACHIEVEMENT_GREATEST_LEADER,
  ACHIEVEMENT_GREATEST_CONQUEROR,
  ACHIEVEMENT_GREATEST_ADVENTURER,
  ACHIEVEMENT_GREATEST_BEATING,
] as const;

// =============================================================================
// SCORING MODULE TYPE CONSTANTS
// =============================================================================

/**
 * City Conquest - Points for conquering cities
 */
export const SCORING_MODULE_CITY_CONQUEST = "city_conquest" as const;

/**
 * Time Efficiency - Points for early completion (solo/co-op)
 */
export const SCORING_MODULE_TIME_EFFICIENCY = "time_efficiency" as const;

/**
 * Objective Completion - Points for completing scenario objectives
 */
export const SCORING_MODULE_OBJECTIVE_COMPLETION =
  "objective_completion" as const;

/**
 * Mine Liberation - Points for liberating mines
 */
export const SCORING_MODULE_MINE = "mine" as const;

/**
 * Relic Hunting - Points for finding relic pieces
 */
export const SCORING_MODULE_RELIC = "relic" as const;

/**
 * Faction Enemies - Points for faction-specific achievements
 */
export const SCORING_MODULE_FACTION = "faction" as const;

/**
 * Volkare - Points for defeating Volkare (Lost Legion)
 */
export const SCORING_MODULE_VOLKARE = "volkare" as const;

/**
 * Victory Points - Controlled Keeps and Mage Towers (Conquer and Hold)
 */
export const SCORING_MODULE_VICTORY_POINTS = "victory_points" as const;

/**
 * All scoring module types
 */
export const ALL_SCORING_MODULE_TYPES = [
  SCORING_MODULE_CITY_CONQUEST,
  SCORING_MODULE_TIME_EFFICIENCY,
  SCORING_MODULE_OBJECTIVE_COMPLETION,
  SCORING_MODULE_MINE,
  SCORING_MODULE_RELIC,
  SCORING_MODULE_FACTION,
  SCORING_MODULE_VOLKARE,
  SCORING_MODULE_VICTORY_POINTS,
] as const;

// =============================================================================
// OBJECTIVE ID CONSTANTS
// =============================================================================

export const OBJECTIVE_CITIES_CONQUERED = "cities_conquered" as const;
export const OBJECTIVE_FACTION_LEADERS_DEFEATED = "faction_leaders_defeated" as const;
export const OBJECTIVE_GRAVEYARDS_SEALED = "graveyards_sealed" as const;

// =============================================================================
// FACTION SCORING ID CONSTANTS
// =============================================================================

export const FACTION_ELEMENTALIST_SCORING_ID = "elementalist" as const;
export const FACTION_DARK_CRUSADERS_SCORING_ID = "dark_crusaders" as const;
