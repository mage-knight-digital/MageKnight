/**
 * Cooperative Assault types for Mage Knight
 *
 * Cooperative assaults allow multiple players to jointly attack a city.
 * This module defines the proposal and agreement system.
 */

// Import CityColor for local use and re-export for backwards compatibility
// (canonical definition is in mapConstants)
import type { CityColor } from "./mapConstants.js";
export type { CityColor } from "./mapConstants.js";

/**
 * Enemy distribution assignment for a cooperative assault.
 * Each participating player must receive at least 1 enemy.
 */
export interface EnemyDistribution {
  readonly playerId: string;
  readonly enemyCount: number;
}

/**
 * Cooperative assault proposal state.
 *
 * Lifecycle:
 * 1. Initiator creates proposal with target city, invitees, enemy distribution
 * 2. All invitees must accept or proposal is rejected
 * 3. If all accept: combat begins, initiator's action consumed, invitees' tokens flipped
 * 4. If any reject: proposal cleared, initiator can propose again or take other action
 */
export interface CooperativeAssaultProposal {
  /** Player who initiated the proposal */
  readonly initiatorId: string;

  /** City being targeted */
  readonly targetCity: CityColor;

  /** Players invited to join (subset of eligible heroes) */
  readonly invitedPlayerIds: readonly string[];

  /** How enemies will be distributed among participants */
  readonly distribution: readonly EnemyDistribution[];

  /** Invitees who have accepted (subset of invitedPlayerIds) */
  readonly acceptedPlayerIds: readonly string[];
}
