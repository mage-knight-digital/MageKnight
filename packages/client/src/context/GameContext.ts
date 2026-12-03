import { createContext } from "react";
import type {
  ClientGameState,
  GameEvent,
} from "@mage-knight/shared";
import type { LegalAction } from "../rust/types";

/** Action type accepted by sendAction — strictly narrowed to Rust LegalAction. */
export type GameAction = LegalAction;

/** A single log entry for debugging actions and events */
export interface ActionLogEntry {
  id: number;
  timestamp: Date;
  type: "action" | "events";
  data: LegalAction | readonly GameEvent[];
}

export interface GameContextValue {
  state: ClientGameState | null;
  events: readonly GameEvent[];
  sendAction: (action: LegalAction, actionEpoch?: number) => void;
  myPlayerId: string;
  saveGame: () => string | null;
  loadGame: (json: string) => void;
  /** Debug action/event log */
  actionLog: ActionLogEntry[];
  clearActionLog: () => void;
  isActionLogEnabled: boolean;
  setActionLogEnabled: (enabled: boolean) => void;
  /** Legal actions from the Rust engine. */
  legalActions: LegalAction[];
  /** Epoch counter for stale-action detection. */
  epoch: number;
}

export const GameContext = createContext<GameContextValue | null>(null);
