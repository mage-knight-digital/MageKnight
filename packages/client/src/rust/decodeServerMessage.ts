import { LOBBY_STATUS_LOBBY, LOBBY_STATUS_STARTED } from "./onlineRoomApi";
import {
  SERVER_MSG_ERROR,
  SERVER_MSG_GAME_STARTED,
  SERVER_MSG_LOBBY_UPDATE,
  SERVER_MSG_LOCAL_SESSION_CREATED,
  SERVER_MSG_PONG,
  SERVER_MSG_SESSION_JOINED,
  SERVER_MSG_STATE_UPDATE,
  isNonNegativeInt,
  isPlainRecord,
  isWireActionEnvelope,
  type ServerMessage,
} from "./types";

function isId(value: unknown): value is string {
  return typeof value === "string" && value.length > 0;
}

function isLobby(value: unknown): boolean {
  return isPlainRecord(value) &&
    isId(value["gameId"]) &&
    isId(value["scenarioId"]) &&
    (value["status"] === LOBBY_STATUS_LOBBY || value["status"] === LOBBY_STATUS_STARTED) &&
    Array.isArray(value["slots"]) &&
    value["playerCount"] === value["slots"].length &&
    value["slots"].every((slot: unknown) =>
      isPlainRecord(slot) &&
      (slot["playerId"] === null || isId(slot["playerId"])) &&
      (slot["heroId"] === null || isId(slot["heroId"])) &&
      typeof slot["ready"] === "boolean"
    );
}

// Validate the snapshot containers the client needs to consume an update.
// The contents of the Rust game snapshot may grow independently of the envelope.
function isSnapshot(value: unknown): boolean {
  if (!isPlainRecord(value)) return false;
  const {
    phase, roundPhase, timeOfDay, round, currentPlayerId, viewerPlayerId,
    turnOrder, players, map, source, offers, deckCounts, combat,
  } = value;
  return isId(phase) &&
    isId(roundPhase) &&
    isId(timeOfDay) &&
    isNonNegativeInt(round) &&
    typeof currentPlayerId === "string" &&
    (viewerPlayerId === undefined || isId(viewerPlayerId)) &&
    Array.isArray(turnOrder) && turnOrder.every(isId) &&
    Array.isArray(players) &&
    players.every((player: unknown) => isPlainRecord(player) && isId(player["id"])) &&
    isPlainRecord(map) && isPlainRecord(map["hexes"]) && Array.isArray(map["tiles"]) &&
    isPlainRecord(source) && Array.isArray(source["dice"]) &&
    isPlainRecord(offers) &&
    isPlainRecord(deckCounts) &&
    (combat === null || isPlainRecord(combat));
}

function isServerMessage(value: unknown): value is ServerMessage {
  if (!isPlainRecord(value)) return false;
  switch (value["type"]) {
    case SERVER_MSG_STATE_UPDATE:
      return isSnapshot(value["state"]) &&
        isNonNegativeInt(value["epoch"]) &&
        Array.isArray(value["legal_actions"]) &&
        value["legal_actions"].every((token) => isWireActionEnvelope(token)) &&
        Array.isArray(value["events"]) &&
        value["events"].every((event: unknown) => isPlainRecord(event) && isId(event["type"]));
    case SERVER_MSG_LOCAL_SESSION_CREATED:
      return isId(value["sessionId"]) && isId(value["sessionToken"]);
    case SERVER_MSG_SESSION_JOINED:
      return isId(value["gameId"]) && isId(value["playerId"]) && isId(value["sessionToken"]) &&
        isLobby(value["lobby"]);
    case SERVER_MSG_LOBBY_UPDATE:
      return isLobby(value["lobby"]);
    case SERVER_MSG_GAME_STARTED:
      return isId(value["gameId"]);
    case SERVER_MSG_ERROR:
      return typeof value["message"] === "string" &&
        (value["errorCode"] === undefined || isId(value["errorCode"]));
    case SERVER_MSG_PONG:
      return true;
    default:
      return false;
  }
}

export function decodeServerMessage(frame: unknown): ServerMessage | null {
  if (typeof frame !== "string") return null;
  let value: unknown;
  try {
    value = JSON.parse(frame);
  } catch {
    return null;
  }
  return isServerMessage(value) ? value : null;
}
