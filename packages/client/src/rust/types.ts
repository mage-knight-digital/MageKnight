import type {
  ClientGameState as LegacyClientGameState,
  ClientPlayer as LegacyClientPlayer,
} from "@mage-knight/shared";
import type {
  ClientGameState as RustClientGameState,
  ClientPlayer as RustClientPlayer,
  LegalAction,
} from "./generated";

/**
 * Wire protocol types for the Rust `mk-server` WebSocket and HTTP APIs.
 *
 * Declarations in `./generated` are emitted from Rust serde definitions by
 * `mk-ts-gen` (`cargo run --locked -p mk-server --features ts-export --bin mk-ts-gen`).
 *
 * LegalAction uses serde's default externally-tagged enum encoding:
 *   - Struct variants: { "VariantName": { field1: ..., field2: ... } }
 *   - Unit variants: "VariantName"
 */

// =============================================================================
// Generated wire protocol types
// =============================================================================

export type { RustClientGameState, RustClientPlayer };

export type {
  CardEndTurnDecision,
  ClientMessage,
  ClientPlayerUnit as RustClientPlayerUnit,
  CreateGameRequest,
  GameEvent,
  Hero,
  HttpErrorResponse,
  JoinGameRequest,
  LaunchMode,
  LegalAction,
  LobbySlot,
  LobbyState,
  LobbyStatus,
  ManaSourceInfo,
  NewGamePlayer,
  RoomBootstrapResponse,
  RoomStateResponse,
  ServerMessage,
  SkillId as RustSkillId,
  TacticDecisionData,
} from "./generated";

// =============================================================================
// Legacy-to-generated transition unions (removed in #1326)
// =============================================================================

/**
 * Accepts either the generated Rust wire player or the legacy `@mage-knight/shared`
 * player type until #1326 migrates all UI consumers off legacy `ClientPlayer`.
 */
export type ClientPlayerView = RustClientPlayer | LegacyClientPlayer;

/**
 * Accepts either the generated Rust wire game state or the legacy `@mage-knight/shared`
 * game state until #1326 migrates all UI consumers off legacy `ClientGameState`.
 */
export type ClientGameStateView = RustClientGameState | LegacyClientGameState;

// =============================================================================
// Runtime protocol constants (erased from TypeScript types)
// =============================================================================

export const TACTIC_DECISION_DATA_LONG_NIGHT_ACTIVATE = "long_night_activate" as const;
export const TACTIC_DECISION_DATA_LONG_NIGHT_SKIP = "long_night_skip" as const;

export const PENDING_KIND_BANNER_PROTECTION = "banner_protection" as const;
export const PENDING_KIND_TRAINING = "training" as const;
export const PENDING_KIND_BOOK_OF_WISDOM = "book_of_wisdom" as const;
export const PENDING_KIND_TOME_OF_ALL_SPELLS = "tome_of_all_spells" as const;
export const PENDING_KIND_CIRCLET_OF_PROFICIENCY = "circlet_of_proficiency" as const;
export const PENDING_KIND_MANA_SEARCH = "mana_search" as const;

export const PENDING_PHASE_SELECT_CARD = "select_card" as const;
export const PENDING_PHASE_SELECT_SPELL = "select_spell" as const;

export const SERVER_MSG_STATE_UPDATE = "state_update" as const;
export const SERVER_MSG_LOCAL_SESSION_CREATED = "local_session_created" as const;
export const SERVER_MSG_SESSION_JOINED = "session_joined" as const;
export const SERVER_MSG_LOBBY_UPDATE = "lobby_update" as const;
export const SERVER_MSG_GAME_STARTED = "game_started" as const;
export const SERVER_MSG_ERROR = "error" as const;
export const SERVER_MSG_PONG = "pong" as const;

// =============================================================================
// Helper functions
// =============================================================================

/** Get the variant name from a LegalAction. */
export function actionType(action: LegalAction): string {
  if (typeof action === "string") return action;
  return Object.keys(action)[0]!;
}

/** Get the data payload from a struct-variant LegalAction. */
export function actionData(action: LegalAction): Record<string, unknown> | undefined {
  if (typeof action === "string") return undefined;
  return Object.values(action)[0] as Record<string, unknown>;
}

/** Check if a LegalAction matches a given variant name. */
export function isAction(action: LegalAction, type: string): boolean {
  return actionType(action) === type;
}
