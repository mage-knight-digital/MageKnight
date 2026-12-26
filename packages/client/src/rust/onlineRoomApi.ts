/**
 * HTTP room bootstrap API, URL/code parsing, and per-tab session persistence
 * for online multiplayer games on `mk-server`.
 */

import { getRustServerHttpUrl } from "../runtime/rustServerUrl";
import {
  PROTOCOL_VERSION,
  type CreateGameRequest,
  type Hero,
  type HttpErrorResponse,
  type JoinGameRequest,
  type LobbyState,
  type RoomBootstrapResponse,
  type RoomStateResponse,
} from "./types";

// =============================================================================
// Protocol Constants (No Magic Strings)
// =============================================================================

export const LOBBY_STATUS_LOBBY = "lobby" as const;
export const LOBBY_STATUS_STARTED = "started" as const;

export const WS_CLOSE_POLICY_VIOLATION = 1008;
export const WS_CLOSE_SESSION_SUPERSEDED = 4001;

export const ERR_INVALID_PLAYER_COUNT = "invalid_player_count" as const;
export const ERR_INVALID_SCENARIO = "invalid_scenario" as const;
export const ERR_INVALID_MAP_CONFIG = "invalid_map_config" as const;
export const ERR_GAME_NOT_FOUND = "game_not_found" as const;
export const ERR_GAME_ALREADY_STARTED = "game_already_started" as const;
export const ERR_GAME_NOT_STARTED = "game_not_started" as const;
export const ERR_GAME_FULL = "game_full" as const;
export const ERR_INVALID_SESSION = "invalid_session" as const;
export const ERR_LOCAL_SESSION_NOT_FOUND = "local_session_not_found" as const;
export const ERR_SESSION_SUPERSEDED = "session_superseded" as const;
export const ERR_HERO_ALREADY_TAKEN = "hero_already_taken" as const;
export const ERR_HERO_NOT_AVAILABLE = "hero_not_available" as const;
export const ERR_TEAMS_NOT_SUPPORTED = "teams_not_supported" as const;
export const ERR_TEAM_NOT_BALANCED = "team_not_balanced" as const;
export const ERR_NOT_IN_LOBBY = "not_in_lobby" as const;
export const ERR_CONCEDE_NOT_ALLOWED = "concede_not_allowed" as const;
export const ERR_INVALID_PAYLOAD = "invalid_payload" as const;
export const ERR_DEBUG_UNAVAILABLE = "debug_unavailable" as const;
export const ERR_SERVER_AT_CAPACITY = "server_at_capacity" as const;
export const ERR_PROTOCOL_MISMATCH = "protocol_mismatch" as const;
export const ERR_NETWORK = "network_error" as const;

export const PROTOCOL_VERSION_HEADER = "X-MK-Protocol-Version" as const;
export const PROTOCOL_VERSION_QUERY_PARAM = "protocolVersion" as const;
export const PROTOCOL_MISMATCH_MESSAGE =
  "Client version mismatch. Please refresh the page." as const;

const SESSION_STORAGE_KEY_PREFIX = "mk_online_session:" as const;
const GAME_ROUTE_PATH_REGEX = /^\/game\/([A-Za-z0-9_-]+)\/?$/;
const GAME_CODE_TOKEN_REGEX = /^[A-Za-z0-9_-]{3,32}$/;
const SERVER_URL_PARAM = "serverUrl" as const;

export interface StoredOnlineSession {
  readonly gameId: string;
  readonly playerId: string;
  readonly sessionToken: string;
}

export interface OnlineSessionParams {
  readonly gameId: string;
  readonly playerId: string;
  readonly sessionToken: string;
  readonly initialLobby?: LobbyState;
  readonly initialHeroSelection?: Hero;
}

export class OnlineRoomApiError extends Error {
  readonly code: string;
  readonly status?: number;

  constructor(code: string, message: string, status?: number) {
    super(message);
    this.name = "OnlineRoomApiError";
    this.code = code;
    this.status = status;
  }
}

export function formatOnlineError(code: string | undefined, fallbackMessage?: string): string {
  switch (code) {
    case ERR_GAME_NOT_FOUND:
      return "Game room not found. Check the room code or ask the creator for a fresh link.";
    case ERR_GAME_ALREADY_STARTED:
      return "This game has already started and can no longer be joined.";
    case ERR_GAME_FULL:
      return "This game room is already full.";
    case ERR_HERO_ALREADY_TAKEN:
      return "That hero was just claimed by another player. Choose another hero.";
    case ERR_HERO_NOT_AVAILABLE:
      return "That hero belongs to an expansion not enabled for this room.";
    case ERR_TEAMS_NOT_SUPPORTED:
      return "Team selection is only available for team scenarios.";
    case ERR_TEAM_NOT_BALANCED:
      return fallbackMessage?.trim() || "Teams must have 2 players on Team A and 2 players on Team B.";
    case ERR_INVALID_SESSION:
      return "Your session expired or is invalid. Try rejoining the room.";
    case ERR_SESSION_SUPERSEDED:
      return "This session was opened in another tab or window.";
    case ERR_INVALID_PLAYER_COUNT:
      return "Online games require between 2 and 5 players.";
    case ERR_INVALID_SCENARIO:
      return "Selected scenario is not valid for that player count.";
    case ERR_INVALID_MAP_CONFIG:
      return fallbackMessage?.trim() || "Selected map shape or tile counts are invalid for this scenario.";
    case ERR_NOT_IN_LOBBY:
      return "This room is no longer in the pre-game lobby.";
    case ERR_CONCEDE_NOT_ALLOWED:
      return "Conceding is not allowed right now.";
    case ERR_SERVER_AT_CAPACITY:
      return "The game server is currently at room capacity. Please try again in a moment.";
    case ERR_PROTOCOL_MISMATCH:
      return PROTOCOL_MISMATCH_MESSAGE;
    case ERR_NETWORK:
      return "Could not reach the game server. Verify `mk-server` is running and try again.";
    default:
      return fallbackMessage?.trim() || "Something went wrong communicating with the game server.";
  }
}

// =============================================================================
// HTTP Room Bootstrap Client
// =============================================================================

async function parseErrorResponse(response: Response): Promise<OnlineRoomApiError> {
  try {
    const body = (await response.json()) as Partial<HttpErrorResponse>;
    const code = typeof body.error === "string" && body.error ? body.error : `http_${response.status}`;
    const message = formatOnlineError(code, typeof body.message === "string" ? body.message : undefined);
    return new OnlineRoomApiError(code, message, response.status);
  } catch {
    return new OnlineRoomApiError(
      `http_${response.status}`,
      formatOnlineError(undefined, `Server returned status ${response.status}.`),
      response.status
    );
  }
}

async function requestJson<T>(
  url: string,
  init: RequestInit,
  fetchImpl: typeof fetch
): Promise<T> {
  let response: Response;
  try {
    response = await fetchImpl(url, init);
  } catch {
    throw new OnlineRoomApiError(ERR_NETWORK, formatOnlineError(ERR_NETWORK));
  }

  if (!response.ok) {
    throw await parseErrorResponse(response);
  }

  return (await response.json()) as T;
}

function validateBootstrapResponse(resp: RoomBootstrapResponse): RoomBootstrapResponse {
  if (resp.protocolVersion !== PROTOCOL_VERSION) {
    throw new OnlineRoomApiError(
      ERR_PROTOCOL_MISMATCH,
      formatOnlineError(ERR_PROTOCOL_MISMATCH)
    );
  }
  return resp;
}

export async function createOnlineRoom(
  wsServerUrl: string,
  req: CreateGameRequest,
  fetchImpl: typeof fetch = fetch
): Promise<RoomBootstrapResponse> {
  const baseUrl = getRustServerHttpUrl(wsServerUrl);
  const resp = await requestJson<RoomBootstrapResponse>(
    `${baseUrl}/games`,
    {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        [PROTOCOL_VERSION_HEADER]: String(PROTOCOL_VERSION),
      },
      body: JSON.stringify(req),
    },
    fetchImpl
  );
  return validateBootstrapResponse(resp);
}

export async function fetchOnlineRoomLobby(
  wsServerUrl: string,
  gameId: string,
  fetchImpl: typeof fetch = fetch,
  signal?: AbortSignal
): Promise<LobbyState> {
  const baseUrl = getRustServerHttpUrl(wsServerUrl);
  const normalized = encodeURIComponent(gameId.trim().toUpperCase());
  const resp = await requestJson<RoomStateResponse>(
    `${baseUrl}/games/${normalized}`,
    { method: "GET", signal },
    fetchImpl
  );
  return resp.lobby;
}

export async function joinOnlineRoom(
  wsServerUrl: string,
  gameId: string,
  req: JoinGameRequest = {},
  fetchImpl: typeof fetch = fetch
): Promise<RoomBootstrapResponse> {
  const baseUrl = getRustServerHttpUrl(wsServerUrl);
  const normalized = encodeURIComponent(gameId.trim().toUpperCase());
  const hasToken = Boolean(req.sessionToken);
  const headers: Record<string, string> = {
    [PROTOCOL_VERSION_HEADER]: String(PROTOCOL_VERSION),
  };
  if (hasToken) {
    headers["Content-Type"] = "application/json";
  }
  const resp = await requestJson<RoomBootstrapResponse>(
    `${baseUrl}/games/${normalized}/join`,
    {
      method: "POST",
      headers,
      body: hasToken ? JSON.stringify(req) : undefined,
    },
    fetchImpl
  );
  return validateBootstrapResponse(resp);
}

// =============================================================================
// URL & Game Code Helpers
// =============================================================================

export function extractGameIdFromPath(pathname: string): string | null {
  const match = GAME_ROUTE_PATH_REGEX.exec(pathname.trim());
  if (!match?.[1]) return null;
  return match[1].toUpperCase();
}

export function parseGameCodeInput(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  if (trimmed.includes("://") || trimmed.includes("/game/")) {
    try {
      const candidateUrl = trimmed.includes("://")
        ? new URL(trimmed)
        : new URL(trimmed.startsWith("/") ? trimmed : `/${trimmed}`, "https://placeholder.invalid");
      return extractGameIdFromPath(candidateUrl.pathname);
    } catch {
      return null;
    }
  }

  const normalized = trimmed.toUpperCase();
  return GAME_CODE_TOKEN_REGEX.test(normalized) ? normalized : null;
}

export function buildGamePath(gameId: string, currentSearch?: string): string {
  const normalized = encodeURIComponent(gameId.trim().toUpperCase());
  const params = new URLSearchParams(currentSearch ?? "");
  const serverUrl = params.get(SERVER_URL_PARAM);
  if (serverUrl) {
    const next = new URLSearchParams();
    next.set(SERVER_URL_PARAM, serverUrl);
    return `/game/${normalized}?${next.toString()}`;
  }
  return `/game/${normalized}`;
}

export function buildRootPath(currentSearch?: string): string {
  const params = new URLSearchParams(currentSearch ?? "");
  const serverUrl = params.get(SERVER_URL_PARAM);
  if (serverUrl) {
    const next = new URLSearchParams();
    next.set(SERVER_URL_PARAM, serverUrl);
    return `/?${next.toString()}`;
  }
  return "/";
}

export function buildShareableGameUrl(
  gameId: string,
  origin: string = window.location.origin,
  currentSearch?: string
): string {
  return `${origin.replace(/\/+$/, "")}${buildGamePath(gameId, currentSearch)}`;
}

// =============================================================================
// Per-Tab Session Persistence (`sessionStorage`)
// =============================================================================

function sessionKey(gameId: string): string {
  return `${SESSION_STORAGE_KEY_PREFIX}${gameId.trim().toUpperCase()}`;
}

function getDefaultSessionStorage(): Storage | null {
  try {
    return typeof window !== "undefined" ? window.sessionStorage : null;
  } catch {
    return null;
  }
}

export function saveOnlineSession(
  session: StoredOnlineSession,
  storage: Storage | null = getDefaultSessionStorage()
): void {
  if (!storage) return;
  try {
    const normalized: StoredOnlineSession = {
      gameId: session.gameId.trim().toUpperCase(),
      playerId: session.playerId,
      sessionToken: session.sessionToken,
    };
    storage.setItem(sessionKey(normalized.gameId), JSON.stringify(normalized));
  } catch {
    // Ignore storage quota or private-browsing failures.
  }
}

export function loadOnlineSession(
  gameId: string,
  storage: Storage | null = getDefaultSessionStorage()
): StoredOnlineSession | null {
  if (!storage) return null;
  try {
    const raw = storage.getItem(sessionKey(gameId));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<StoredOnlineSession>;
    if (
      typeof parsed.gameId === "string" &&
      typeof parsed.playerId === "string" &&
      typeof parsed.sessionToken === "string" &&
      parsed.sessionToken.length > 0
    ) {
      return {
        gameId: parsed.gameId.toUpperCase(),
        playerId: parsed.playerId,
        sessionToken: parsed.sessionToken,
      };
    }
    return null;
  } catch {
    return null;
  }
}

export function clearOnlineSession(
  gameId: string,
  storage: Storage | null = getDefaultSessionStorage()
): void {
  if (!storage) return;
  try {
    storage.removeItem(sessionKey(gameId));
  } catch {
    // Ignore storage errors.
  }
}
