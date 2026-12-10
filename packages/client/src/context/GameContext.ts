import { createContext } from "react";
import type {
  ClientGameState,
  RustEvent,
} from "@mage-knight/shared";
import {
  RUST_EVENT_GAME_STARTED,
  SESSION_MODE_LOCAL,
  SESSION_MODE_ONLINE,
  type ConnectionStatus,
  type LegalAction,
} from "../rust";

export const ACTION_LOG_MAX_ENTRIES = 200;
export const ACTION_LOG_TYPE_ACTION = "action" as const;
export const ACTION_LOG_TYPE_EVENTS = "events" as const;
export const SESSION_MODE_REPLAY = "replay" as const;

export type GameSessionMode =
  | typeof SESSION_MODE_LOCAL
  | typeof SESSION_MODE_ONLINE
  | typeof SESSION_MODE_REPLAY;

/** Action type accepted by sendAction — strictly narrowed to Rust LegalAction. */
export type GameAction = LegalAction;

/** A single log entry for debugging actions and events */
export interface ActionLogEntry {
  id: number;
  timestamp: Date;
  type: typeof ACTION_LOG_TYPE_ACTION | typeof ACTION_LOG_TYPE_EVENTS;
  data: LegalAction | readonly RustEvent[];
}

export interface GameContextValue {
  state: ClientGameState | null;
  events: readonly RustEvent[];
  sendAction: (action: LegalAction, actionEpoch?: number) => void;
  myPlayerId: string;
  /** Debug action/event log */
  actionLog: ActionLogEntry[];
  clearActionLog: () => void;
  isActionLogEnabled: boolean;
  setActionLogEnabled: (enabled: boolean) => void;
  /** Legal actions from the Rust engine. */
  legalActions: LegalAction[];
  /** Epoch counter for stale-action detection. */
  epoch: number;
  /** Session mode for read-only diagnostics. */
  sessionMode: GameSessionMode;
  /** Current WebSocket status, or null in replay mode. */
  connectionStatus: ConnectionStatus | null;
  /** Scenario identifier when available. */
  scenarioId?: string;
  /** Launch mode when available (solo, hotseat, online). */
  launchMode?: string;
  /** Game seed when known, or null when redacted/unavailable. */
  seed: number | null;
}

/** Keep at most the most recent `maxEntries` action log items. */
export function capActionLogEntries(
  entries: readonly ActionLogEntry[],
  maxEntries: number = ACTION_LOG_MAX_ENTRIES
): ActionLogEntry[] {
  if (maxEntries <= 0) return [];
  if (entries.length <= maxEntries) return [...entries];
  return entries.slice(entries.length - maxEntries);
}

/** Extract the game seed from accumulated Rust events, returning null for redacted online seeds (`0`). */
export function deriveSeedFromEvents(
  events: readonly RustEvent[],
  isOnline: boolean
): number | null {
  for (const event of events) {
    if (event.type === RUST_EVENT_GAME_STARTED && typeof event["seed"] === "number") {
      const rawSeed = event["seed"];
      if (!Number.isFinite(rawSeed)) {
        return null;
      }
      if (isOnline && rawSeed === 0) {
        return null;
      }
      return rawSeed;
    }
  }
  return null;
}

export const GameContext = createContext<GameContextValue | null>(null);
