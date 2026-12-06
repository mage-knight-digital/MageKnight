/**
 * Combat Events
 *
 * Events covering the complete combat lifecycle: initiation, phases,
 * attacks, blocks, damage, and resolution.
 *
 * Combat has 4 phases: Ranged/Siege -> Block -> Assign Damage -> Attack
 *
 * @module events/combat
 *
 * @example Combat Flow
 * ```
 * COMBAT_TRIGGERED (rampaging enemy or site assault)
 *   |-> COMBAT_STARTED (enemies listed)
 *         |-> COMBAT_PHASE_CHANGED (to RANGED_SIEGE)
 *               |-> Player plays ranged/siege attack cards
 *               |-> ENEMY_DEFEATED (if killed in ranged phase)
 *         |-> COMBAT_PHASE_CHANGED (to BLOCK)
 *               |-> Player plays block cards
 *               |-> ENEMY_BLOCKED (if fully blocked)
 *               |-> BLOCK_FAILED (if insufficient)
 *         |-> COMBAT_PHASE_CHANGED (to ASSIGN_DAMAGE)
 *               |-> DAMAGE_ASSIGNED (for unblocked enemies)
 *               |-> WOUND_RECEIVED (damage taken)
 *               |-> PLAYER_KNOCKED_OUT (if too many wounds)
 *         |-> COMBAT_PHASE_CHANGED (to ATTACK)
 *               |-> Player plays attack cards
 *               |-> ENEMY_DEFEATED (if killed)
 *               |-> ATTACK_FAILED (if insufficient damage)
 *         |-> COMBAT_ENDED (victory or defeat)
 *
 * Alternative outcomes:
 *   |-> PLAYER_WITHDREW (player fled during combat)
 *   |-> COMBAT_EXITED (combat ended via undo, withdrawal, or flee)
 * ```
 */

// Re-export all combat event modules
export * from "./initiation.js";
export * from "./phases.js";
export * from "./blocking.js";
export * from "./attacks.js";
export * from "./resolution.js";
