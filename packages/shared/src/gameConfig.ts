/**
 * Game configuration types
 *
 * GameConfig is passed from the setup screen to the game server
 * to initialize a game with specific player and hero selections.
 */

import type { HeroId } from "./hero.js";
import type { ExpansionId, ScenarioId } from "./scenarios.js";
import {
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  type TimeOfDay,
} from "./stateConstants.js";

export const GAME_LAUNCH_MODE_SOLO = "solo" as const;
export const GAME_LAUNCH_MODE_HOTSEAT = "hotseat" as const;
export const GAME_LAUNCH_MODE_ONLINE = "online" as const;

export type GameLaunchMode =
  | typeof GAME_LAUNCH_MODE_SOLO
  | typeof GAME_LAUNCH_MODE_HOTSEAT
  | typeof GAME_LAUNCH_MODE_ONLINE;

export const GAME_SEAT_CONTROLLER_LOCAL = "local" as const;

export type GameSeatController = typeof GAME_SEAT_CONTROLLER_LOCAL;

export const DAY_NIGHT_MODE_STANDARD = "standard" as const;
export const DAY_NIGHT_MODE_ALL_DAY = "all_day" as const;
export const DAY_NIGHT_MODE_ALL_NIGHT = "all_night" as const;
export const DAY_NIGHT_MODE_CUSTOM = "custom" as const;
export const MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN = 16 as const;

export type DayNightMode =
  | typeof DAY_NIGHT_MODE_STANDARD
  | typeof DAY_NIGHT_MODE_ALL_DAY
  | typeof DAY_NIGHT_MODE_ALL_NIGHT
  | typeof DAY_NIGHT_MODE_CUSTOM;

export type DayNightSequenceConfig =
  | { readonly mode: typeof DAY_NIGHT_MODE_STANDARD }
  | { readonly mode: typeof DAY_NIGHT_MODE_ALL_DAY }
  | { readonly mode: typeof DAY_NIGHT_MODE_ALL_NIGHT }
  | { readonly mode: typeof DAY_NIGHT_MODE_CUSTOM; readonly pattern: readonly TimeOfDay[] };

export function resolveDayNightSequenceForRounds(
  totalRounds: number,
  sequence?: DayNightSequenceConfig
): readonly TimeOfDay[] {
  if (!Number.isFinite(totalRounds) || totalRounds <= 0) {
    return [];
  }
  const roundCount = Math.floor(totalRounds);
  const resolved: TimeOfDay[] = [];
  for (let round = 1; round <= roundCount; round++) {
    if (!sequence || sequence.mode === DAY_NIGHT_MODE_STANDARD) {
      resolved.push(round % 2 === 1 ? TIME_OF_DAY_DAY : TIME_OF_DAY_NIGHT);
    } else if (sequence.mode === DAY_NIGHT_MODE_ALL_DAY) {
      resolved.push(TIME_OF_DAY_DAY);
    } else if (sequence.mode === DAY_NIGHT_MODE_ALL_NIGHT) {
      resolved.push(TIME_OF_DAY_NIGHT);
    } else if (sequence.pattern.length === 0) {
      resolved.push(TIME_OF_DAY_DAY);
    } else {
      resolved.push(sequence.pattern[(round - 1) % sequence.pattern.length]!);
    }
  }
  return resolved;
}

export function formatDayNightSequenceSummary(sequence?: DayNightSequenceConfig): string {
  if (!sequence || sequence.mode === DAY_NIGHT_MODE_STANDARD) {
    return "Standard (Day / Night)";
  }
  switch (sequence.mode) {
    case DAY_NIGHT_MODE_ALL_DAY:
      return "All Day";
    case DAY_NIGHT_MODE_ALL_NIGHT:
      return "All Night";
    case DAY_NIGHT_MODE_CUSTOM: {
      if (sequence.pattern.length === 0) {
        return "Custom";
      }
      const labels = sequence.pattern.map((time) =>
        time === TIME_OF_DAY_DAY ? "Day" : "Night"
      );
      return `Custom (${labels.join(", ")})`;
    }
  }
}

export interface GameSeatConfig {
  readonly playerId: string;
  readonly heroId: HeroId;
  readonly controller: GameSeatController;
}

/**
 * Configuration for initializing a game.
 * Created by the setup screen and passed to GameServer.initializeGame().
 */
export interface GameConfig {
  /** Launch flow for this game. */
  readonly launchMode: GameLaunchMode;

  /** Player IDs (e.g., ["player1", "player2"]) */
  readonly playerIds: readonly string[];

  /** Hero IDs corresponding to each player (same length as playerIds) */
  readonly heroIds: readonly HeroId[];

  /** Explicit player seats. Kept shape-compatible with future lobby joins. */
  readonly seats: readonly GameSeatConfig[];

  /** Scenario to play */
  readonly scenarioId: ScenarioId;

  /** Optional Rust server scenario preset. Omitted for the default full game. */
  readonly serverScenario?: string;

  /** Optional city level override (1-11). Defaults to scenario's defaultCityLevel. */
  readonly cityLevel?: number;

  /** Enabled expansions for this game (defaults to base game only). */
  readonly enabledExpansions?: readonly ExpansionId[];

  /** Optional Day/Night sequence override (defaults to standard alternating Day/Night). */
  readonly dayNightSequence?: DayNightSequenceConfig;
}
