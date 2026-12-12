import type {
  ClientGameState as LegacyClientGameState,
  ClientPendingInfo as LegacyClientPendingInfo,
} from "@mage-knight/shared";
import type {
  ClientCooperativeAssaultProposal,
  ClientCooperativeDistributionEntry,
  ClientGameState,
  ClientPendingInfo,
  ClientPlayer,
  ClientPlayerUnit,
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

export type {
  ClientCooperativeAssaultProposal,
  ClientCooperativeDistributionEntry,
  ClientGameState,
  ClientPlayer,
};

export type {
  AchievementCategory,
  ClientMessage,
  CreateGameRequest,
  FinalScoreResult,
  GameEvent,
  Hero,
  HttpErrorResponse,
  JoinGameRequest,
  LegalAction,
  LobbySlot,
  LobbyState,
  ManaSourceInfo,
  PlayerScoreResult,
  RoomBootstrapResponse,
  RoomStateResponse,
  ScoringModuleType,
  ServerMessage,
  SkillId,
} from "./generated";

// =============================================================================
// Legacy shared-type extensions derived from generated wire types (until #1326)
// =============================================================================

export type RustClientGameState = LegacyClientGameState &
  Partial<
    Pick<
      ClientGameState,
      | "viewerPlayerId"
      | "pendingCooperativeAssault"
      | "gameEnded"
      | "winningPlayerId"
      | "finalScoreResult"
    >
  >;

export type RustClientUnitFields = Partial<
  Pick<ClientPlayerUnit, "level" | "woundCount">
>;

export type RustClientPlayerFields = Partial<
  Pick<ClientPlayer, "handCount" | "isInteracting" | "reputationBonusAppliedThisTurn">
>;

export type RustClientPendingInfo = LegacyClientPendingInfo &
  Partial<Pick<ClientPendingInfo, "skillIds" | "phase">>;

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

export const ACTION_PROPOSE_COOPERATIVE_ASSAULT = "ProposeCooperativeAssault" as const;
export const ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL = "RespondToCooperativeProposal" as const;
export const ACTION_CANCEL_COOPERATIVE_PROPOSAL = "CancelCooperativeProposal" as const;

export const SERVER_MSG_STATE_UPDATE = "state_update" as const;
export const SERVER_MSG_LOCAL_SESSION_CREATED = "local_session_created" as const;
export const SERVER_MSG_SESSION_JOINED = "session_joined" as const;
export const SERVER_MSG_LOBBY_UPDATE = "lobby_update" as const;
export const SERVER_MSG_GAME_STARTED = "game_started" as const;
export const SERVER_MSG_ERROR = "error" as const;
export const SERVER_MSG_PONG = "pong" as const;

export const SESSION_MODE_LOCAL = "local" as const;
export const SESSION_MODE_ONLINE = "online" as const;
export const SESSION_MODE_REPLAY = "replay" as const;
export type SessionMode =
  | typeof SESSION_MODE_LOCAL
  | typeof SESSION_MODE_ONLINE
  | typeof SESSION_MODE_REPLAY;
export type LiveSessionMode = Exclude<SessionMode, typeof SESSION_MODE_REPLAY>;

export const RUST_EVENT_GAME_STARTED = "gameStarted" as const;
export const RUST_EVENT_TURN_STARTED = "turnStarted" as const;
export const RUST_EVENT_TURN_ENDED = "turnEnded" as const;
export const RUST_EVENT_ROUND_ENDED = "roundEnded" as const;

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
