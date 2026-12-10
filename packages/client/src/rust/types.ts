import type { ClientPendingInfo as LegacyClientPendingInfo } from "@mage-knight/shared";
import type {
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

export type { ClientGameState, ClientPlayer };

export type {
  ClientMessage,
  CreateGameRequest,
  GameEvent,
  Hero,
  HttpErrorResponse,
  JoinGameRequest,
  LegalAction,
  LobbySlot,
  LobbyState,
  ManaSourceInfo,
  RoomBootstrapResponse,
  RoomStateResponse,
  ServerMessage,
  SkillId,
} from "./generated";

// =============================================================================
// Legacy ClientPlayer extensions derived from generated wire types (until #1326)
// =============================================================================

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

const WIRE_ACTION_VARIANT_PATTERN = /^[A-Z][A-Za-z0-9]*$/;

/** Check whether a value is a plain non-array JSON record. */
export function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Check whether a value is a non-negative safe integer (wire index/counter). */
export function isNonNegativeInt(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

/** Check whether a value matches a Rust serde externally-tagged action token envelope. */
export function isWireActionEnvelope(value: unknown, requirePascalCase = false): boolean {
  if (typeof value === "string") {
    return requirePascalCase ? WIRE_ACTION_VARIANT_PATTERN.test(value) : value.length > 0;
  }
  if (!isPlainRecord(value)) return false;
  const keys = Object.keys(value);
  if (keys.length !== 1) return false;
  const variant = keys[0]!;
  const validVariant = requirePascalCase
    ? WIRE_ACTION_VARIANT_PATTERN.test(variant)
    : variant.length > 0;
  return validVariant && isPlainRecord(value[variant]);
}

/**
 * Distinguish wire-shaped `LegalAction` payloads from `#1345` `mk-cli` Debug-formatted strings.
 * Validates outer serde envelope shape (PascalCase unit variant or single-key struct object).
 */
export function isWireLegalAction(entry: unknown): boolean {
  return isWireActionEnvelope(entry, true);
}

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
