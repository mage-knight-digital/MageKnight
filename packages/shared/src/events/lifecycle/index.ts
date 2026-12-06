/**
 * Game Lifecycle Events
 *
 * Events that mark major game state transitions: game start/end, rounds, turns,
 * and time of day changes. These events structure the game flow and determine
 * when players can take actions.
 *
 * @module events/lifecycle
 *
 * @example Event Flow
 * ```
 * GAME_STARTED
 *   |-> ROUND_STARTED (round 1, isDay: true)
 *         |-> TURN_STARTED (player 0)
 *         |     |-> ... player actions ...
 *         |     |-> TURN_ENDED
 *         |-> TURN_STARTED (player 1)
 *         |     |-> ... player actions ...
 *         |     |-> END_OF_ROUND_ANNOUNCED (optional)
 *         |     |-> TURN_ENDED
 *         |-> ROUND_ENDED
 *               |-> TIME_OF_DAY_CHANGED (if applicable)
 *               |-> MANA_SOURCE_RESET
 *   |-> ROUND_STARTED (round 2, isDay: false)
 *         |-> ... more turns ...
 *   |-> SCENARIO_END_TRIGGERED
 *   |-> GAME_ENDED
 * ```
 */

// Re-export all lifecycle event modules
export * from "./game.js";
export * from "./round.js";
export * from "./turn.js";
export * from "./time.js";
