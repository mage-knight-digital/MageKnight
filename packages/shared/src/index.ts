/**
 * @mage-knight/shared
 * Shared types and utilities for client and server
 */

// Branded IDs
export type { CardId, SkillId, BasicManaColor, SpecialManaColor, ManaColor } from "./ids.js";
export {
  // Mana color constants
  MANA_RED,
  MANA_BLUE,
  MANA_GREEN,
  MANA_WHITE,
  MANA_GOLD,
  MANA_BLACK,
  // Mana color arrays
  ALL_MANA_COLORS,
  BASIC_MANA_COLORS,
  // Back-compat aliases
  BASIC_MANA_RED,
  BASIC_MANA_BLUE,
  BASIC_MANA_GREEN,
  BASIC_MANA_WHITE,
} from "./ids.js";

// Card IDs
export * from "./cardIds.js";

// Hex coordinates
export type { HexCoord, HexDirection } from "./hex.js";
export {
  HEX_DIRECTIONS,
  hexKey,
  getNeighbor,
  getAllNeighbors,
  TILE_HEX_OFFSETS,
} from "./hex.js";

// Terrain
export type { Terrain } from "./terrain.js";
export {
  TERRAIN_PLAINS,
  TERRAIN_HILLS,
  TERRAIN_FOREST,
  TERRAIN_WASTELAND,
  TERRAIN_DESERT,
  TERRAIN_SWAMP,
  TERRAIN_LAKE,
  TERRAIN_MOUNTAIN,
  TERRAIN_OCEAN,
} from "./terrain.js";

// Levels
export type { LevelUpType } from "./levels.js";
export {
  LEVEL_THRESHOLDS,
  LEVEL_UP_TYPE_ODD,
  LEVEL_UP_TYPE_EVEN,
} from "./levels.js";

// Shared state constants/types
export * from "./stateConstants.js";
export * from "./siteInfo.js";

// Unit state
export * from "./unitState.js";

// Rust event narration and categories
export { EVENT_CATEGORY, type EventCategory } from "./events/categories.js";
export {
  narrateRustEvent,
  isRustEvent,
  formatCombatPhase,
  type RustEvent,
  type ActivityMessage,
  type NarrationPlayer,
} from "./events/narrateRustEvent.js";
export { formatEntityName } from "./events/entityName.js";

// Client state types
export type {
  ClientCrystals,
  ClientPlayerUnit,
  ClientManaToken,
  ClientElementalValues,
  ClientAccumulatedAttack,
  ClientCombatAccumulator,
  ClientPlayer,
  ClientSourceDie,
  ClientManaSource,
  ClientSite,
  ClientHexEnemy,
  ClientRuinsToken,
  ClientHexState,
  ClientTileSlot,
  ClientMapState,
  ClientGameOffers,
  ClientGameState,
  ClientCombatState,
  ClientCombatEnemy,
  ClientPendingInfo,
  ClientPendingChoice,
  ClientPendingDiscard,
  ClientPendingLevelUpReward,
  ClientDummyPlayer,
} from "./types/clientState.js";

// Focused UI-facing types
export type {
  ManaSourceInfo,
  MoveTarget,
  ReachableHex,
  PlayableCard,
  SidewaysAs,
  SidewaysOption,
  AvailableDie,
  SiteOptions,
  SiteEnterRestrictions,
  InteractOptions,
} from "./types/uiTypes.js";

// Shared value constants (sub-unions)
export * from "./valueConstants.js";

// Elements & combat types
export * from "./elements.js";
export * from "./combatTypes.js";
export * from "./combatPhases.js";

// Enemy definitions - Modular enemy system organized by faction/color
export * from "./enemies/index.js";

// Unit definitions - Modular unit system organized by type and level
export * from "./units/index.js";

// Scenario definitions
export * from "./scenarios.js";

// Tactics
export * from "./tactics.js";

// Ruins tokens (Ancient Ruins yellow tokens)
export * from "./ruinsTokens.js";

// Hero types
export * from "./hero.js";

// Game configuration
export * from "./gameConfig.js";

// Map constants (city colors, mine colors, discard filters, reveal types)
export * from "./mapConstants.js";

// Scoring constants (wire types live in generated client/src/rust/generated)
export * from "./scoring/constants.js";
