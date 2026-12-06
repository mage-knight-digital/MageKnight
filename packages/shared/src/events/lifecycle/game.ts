/**
 * Game Lifecycle Events
 *
 * Events for game start, end, and scenario completion.
 *
 * @module events/lifecycle/game
 */

import type { FinalScoreResult } from "../../scoring/index.js";

// ============================================================================
// GAME_STARTED
// ============================================================================

/**
 * Event type constant for game initialization.
 * @see GameStartedEvent
 */
export const GAME_STARTED = "GAME_STARTED" as const;

/**
 * Emitted when a new game is initialized.
 *
 * This is always the first event in any game session. It provides the initial
 * game configuration that clients need to set up their UI.
 *
 * @remarks
 * - Emitted exactly once per game
 * - Precedes all other game events
 * - Triggers: Game initialization via server
 *
 * @example Handling game start
 * ```typescript
 * if (event.type === GAME_STARTED) {
 *   initializeGameUI(event.playerCount, event.scenario);
 * }
 * ```
 */
export interface GameStartedEvent {
  readonly type: typeof GAME_STARTED;
  /** Number of players in this game (1-4) */
  readonly playerCount: number;
  /** Scenario identifier (e.g., "first_reconnaissance", "solo_conquest") */
  readonly scenario: string;
}

// ============================================================================
// GAME_ENDED
// ============================================================================

/**
 * Event type constant for game end.
 * @see GameEndedEvent
 */
export const GAME_ENDED = "GAME_ENDED" as const;

/**
 * Emitted when the game concludes.
 *
 * Includes final scoring information for all players.
 *
 * @remarks
 * - This is always the last event in a game
 * - winningPlayerId may be null in case of a tie
 * - Triggers: SCENARIO_END_TRIGGERED conditions met, or all rounds completed
 *
 * @example Showing final scores
 * ```typescript
 * if (event.type === GAME_ENDED) {
 *   showFinalScoreboard(event.finalScores);
 *   highlightWinner(event.winningPlayerId);
 * }
 * ```
 */
export interface GameEndedEvent {
  readonly type: typeof GAME_ENDED;
  /** ID of the winning player, or null for a tie */
  readonly winningPlayerId: string | null;
  /** Final scores for all players, sorted by score descending */
  readonly finalScores: readonly {
    readonly playerId: string;
    readonly score: number;
  }[];
  /** Full scoring breakdown for detailed display (optional for backwards compatibility) */
  readonly fullScoreResult?: FinalScoreResult;
}

// ============================================================================
// SCENARIO_END_TRIGGERED
// ============================================================================

/**
 * Event type constant for scenario end trigger.
 * @see ScenarioEndTriggeredEvent
 */
export const SCENARIO_END_TRIGGERED = "SCENARIO_END_TRIGGERED" as const;

/**
 * Emitted when a scenario victory/end condition is triggered.
 *
 * Different scenarios have different end conditions (e.g., conquering cities,
 * defeating bosses, etc.).
 *
 * @remarks
 * - The game may continue for remaining players after this
 * - Multiple players may trigger end conditions
 * - Precedes GAME_ENDED
 *
 * @example
 * ```typescript
 * if (event.type === SCENARIO_END_TRIGGERED) {
 *   showVictoryAnimation(event.playerId, event.trigger);
 * }
 * ```
 */
export interface ScenarioEndTriggeredEvent {
  readonly type: typeof SCENARIO_END_TRIGGERED;
  /** ID of the player who triggered the end condition */
  readonly playerId: string;
  /** Description of what triggered the end (e.g., "conquered_city") */
  readonly trigger: string;
}
