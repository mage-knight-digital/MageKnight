/**
 * Cooperative assault events
 *
 * Events for the proposal and agreement system of cooperative city assaults.
 */

import type { CityColor, EnemyDistribution } from "../cooperativeAssault.js";

// Event type constants
export const COOPERATIVE_ASSAULT_PROPOSED = "COOPERATIVE_ASSAULT_PROPOSED" as const;
export const COOPERATIVE_ASSAULT_RESPONSE = "COOPERATIVE_ASSAULT_RESPONSE" as const;
export const COOPERATIVE_ASSAULT_AGREED = "COOPERATIVE_ASSAULT_AGREED" as const;
export const COOPERATIVE_ASSAULT_REJECTED = "COOPERATIVE_ASSAULT_REJECTED" as const;
export const COOPERATIVE_ASSAULT_CANCELLED = "COOPERATIVE_ASSAULT_CANCELLED" as const;

/**
 * Event when a player proposes a cooperative assault.
 */
export interface CooperativeAssaultProposedEvent {
  readonly type: typeof COOPERATIVE_ASSAULT_PROPOSED;
  readonly initiatorId: string;
  readonly targetCity: CityColor;
  readonly invitedPlayerIds: readonly string[];
  readonly distribution: readonly EnemyDistribution[];
}

/**
 * Event when an invited player responds to a proposal.
 */
export interface CooperativeAssaultResponseEvent {
  readonly type: typeof COOPERATIVE_ASSAULT_RESPONSE;
  readonly playerId: string;
  readonly accepted: boolean;
}

/**
 * Event when all invitees accept and the assault is agreed upon.
 */
export interface CooperativeAssaultAgreedEvent {
  readonly type: typeof COOPERATIVE_ASSAULT_AGREED;
  readonly initiatorId: string;
  readonly participantIds: readonly string[];
  readonly targetCity: CityColor;
}

/**
 * Event when an invitee declines and the proposal is rejected.
 */
export interface CooperativeAssaultRejectedEvent {
  readonly type: typeof COOPERATIVE_ASSAULT_REJECTED;
  readonly initiatorId: string;
  readonly rejectingPlayerId: string;
}

/**
 * Event when the initiator cancels the proposal.
 */
export interface CooperativeAssaultCancelledEvent {
  readonly type: typeof COOPERATIVE_ASSAULT_CANCELLED;
  readonly initiatorId: string;
}

// Factory functions

// Type guards
