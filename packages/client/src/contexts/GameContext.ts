import { createContext } from "react";
import type { RustEvent } from "@mage-knight/shared";
import {
  RUST_EVENT_GAME_STARTED,
  type ClientGameState,
  type ConnectionStatus,
  type DevFixtureRequest,
  type LegalAction,
  type SessionMode,
} from "../rust";

export const ACTION_LOG_MAX_ENTRIES = 200;
export const ACTION_LOG_TYPE_ACTION = "action" as const;
export const ACTION_LOG_TYPE_EVENTS = "events" as const;

/** Action type accepted by sendAction — strictly narrowed to Rust LegalAction. */
export type GameAction = LegalAction;

/** A single log entry for debugging actions and events */
export interface ActionLogEntry {
  id: number;
  timestamp: Date;
  type: typeof ACTION_LOG_TYPE_ACTION | typeof ACTION_LOG_TYPE_EVENTS;
  data: LegalAction | readonly RustEvent[];
}

export interface ActionErrorInfo {
  readonly id: number;
  readonly message: string;
  readonly errorCode?: string;
}

export interface GameContextValue {
  state: ClientGameState | null;
  events: readonly RustEvent[];
  /** Events emitted only by the most recent server state update (not cumulative history). */
  readonly lastEvents?: readonly RustEvent[];
  sendAction: (action: LegalAction, actionEpoch?: number) => boolean | void;
  /** Out-of-band early concession for two-sided competitive matches (optional for replay/mocks). */
  readonly concedeGame?: () => boolean | void;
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
  sessionMode: SessionMode;
  /** Current WebSocket status, or null in replay mode. */
  connectionStatus: ConnectionStatus | null;
  /** Scenario identifier when available. */
  scenarioId?: string;
  /** Launch mode when available (solo, hotseat, online). */
  launchMode?: string;
  /** Game seed when known, or null when redacted/unavailable. */
  seed: number | null;
  /** Dev-local playtest fixture launcher (undefined outside dev local sessions). */
  launchDevFixture?: (params: DevFixtureRequest) => boolean;
  /** Latest inline error from a rejected dev fixture launch. */
  devFixtureError?: string | null;
  /** Latest server action error, cleared on state update or new action dispatch. */
  readonly lastActionError?: ActionErrorInfo | null;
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
