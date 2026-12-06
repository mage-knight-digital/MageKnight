/**
 * Ancient Ruins "Yellow" Token definitions for Mage Knight
 */

import type { BasicManaColor } from "./ids.js";
import type { EnemyColor } from "./enemies/index.js";

// =============================================================================
// CONSTANTS
// =============================================================================

export const RUINS_TOKEN_TYPE_ALTAR = "altar" as const;
export const RUINS_TOKEN_TYPE_ENEMY = "enemy" as const;

// =============================================================================
// TYPES
// =============================================================================

/** The type of a ruins token */
export type RuinsTokenType =
  | typeof RUINS_TOKEN_TYPE_ALTAR
  | typeof RUINS_TOKEN_TYPE_ENEMY;

/** Branded string for ruins token IDs */
export type RuinsTokenId = string & { readonly __brand: "RuinsTokenId" };

/** Special altar cost that requires one of each basic mana color */
export const ALTAR_MANA_ALL_BASIC = "all_basic" as const;
export type AltarManaColor = BasicManaColor | typeof ALTAR_MANA_ALL_BASIC;

/** Reward types from enemy ruins tokens */
export const RUINS_REWARD_ARTIFACT = "artifact" as const;
export const RUINS_REWARD_SPELL = "spell" as const;
export const RUINS_REWARD_UNIT = "unit" as const;
export const RUINS_REWARD_ADVANCED_ACTION = "advanced_action" as const;
export const RUINS_REWARD_CRYSTALS_4 = "4_crystals" as const;

export type RuinsRewardType =
  | typeof RUINS_REWARD_ARTIFACT
  | typeof RUINS_REWARD_SPELL
  | typeof RUINS_REWARD_UNIT
  | typeof RUINS_REWARD_ADVANCED_ACTION
  | typeof RUINS_REWARD_CRYSTALS_4;

// =============================================================================
// TOKEN DEFINITIONS
// =============================================================================

/** Base definition shared by all ruins tokens */
interface RuinsTokenBase {
  readonly id: RuinsTokenId;
  readonly type: RuinsTokenType;
}

/** Altar token - pay mana to gain fame */
export interface RuinsAltarToken extends RuinsTokenBase {
  readonly type: typeof RUINS_TOKEN_TYPE_ALTAR;
  readonly manaColor: AltarManaColor;
  readonly manaCost: number;
  readonly fameReward: number;
}

/** Enemy token - fight enemies to gain rewards */
export interface RuinsEnemyToken extends RuinsTokenBase {
  readonly type: typeof RUINS_TOKEN_TYPE_ENEMY;
  readonly enemies: readonly EnemyColor[];
  readonly rewards: readonly RuinsRewardType[];
}

/** Discriminated union of all ruins token types */
export type RuinsTokenDefinition = RuinsAltarToken | RuinsEnemyToken;
