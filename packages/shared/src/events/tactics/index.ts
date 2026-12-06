/**
 * Tactics Events
 *
 * Events related to the tactics selection phase at the start of each round,
 * as well as tactic activation effects during gameplay.
 *
 * @module events/tactics
 *
 * @example Tactics Phase Flow
 * ```
 * ROUND_STARTED
 *   |-> (each player selects a tactic)
 *         |-> TACTIC_SELECTED (player 0)
 *         |-> TACTIC_SELECTED (player 1)
 *         |-> DUMMY_TACTIC_SELECTED (solo game only)
 *   |-> TACTICS_PHASE_ENDED (final turn order determined)
 *   |-> TURN_STARTED (first player from turn order)
 *         |-> TACTIC_ACTIVATED (if tactic has start-of-turn effect)
 *         |-> TACTIC_DECISION_RESOLVED (if tactic required choice)
 * ```
 */

// Re-export all tactics event modules
export * from "./selection.js";
export * from "./activation.js";
export * from "./rest.js";
