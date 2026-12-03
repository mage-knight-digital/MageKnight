/**
 * WebSocket client for the Rust mk-server.
 *
 * Protocol:
 *   Client -> Server: new_game | create_room | join_game | select_hero | action | ping | undo
 *   Server -> Client: state_update | session_joined | lobby_update | game_started | error | pong
 */

import {
  GAME_LAUNCH_MODE_HOTSEAT,
  type GameConfig,
} from "@mage-knight/shared";
import {
  WS_CLOSE_POLICY_VIOLATION,
  WS_CLOSE_SESSION_SUPERSEDED,
} from "./onlineRoomApi";
import type { ClientMessage, LegalAction, LobbyState, ServerMessage } from "./types";

export type ConnectionStatus = "connecting" | "connected" | "reconnecting" | "disconnected" | "error";

export interface RustGameConnectionOptions {
  serverUrl: string;
  onGameUpdate: (state: Record<string, unknown>, legalActions: LegalAction[], epoch: number, events: unknown[]) => void;
  onError: (message: string, errorCode?: string) => void;
  onStatusChange: (status: ConnectionStatus) => void;
  onSessionJoined?: (gameId: string, playerId: string, sessionToken: string, lobby: LobbyState) => void;
  onLobbyUpdate?: (lobby: LobbyState) => void;
  onGameStarted?: (gameId: string) => void;
  onTerminalClose?: (code: number, reason: string) => void;
}

const MAX_RECONNECT_ATTEMPTS = 5;
const RECONNECT_BASE_DELAY_MS = 500;
const HEARTBEAT_INTERVAL_MS = 25_000;

const CLIENT_MSG_NEW_GAME = "new_game" as const;
const CLIENT_MSG_SELECT_HERO = "select_hero" as const;
const CLIENT_MSG_ACTION = "action" as const;
const CLIENT_MSG_PING = "ping" as const;
const CLIENT_MSG_UNDO = "undo" as const;

const SERVER_MSG_STATE_UPDATE = "state_update" as const;
const SERVER_MSG_SESSION_JOINED = "session_joined" as const;
const SERVER_MSG_LOBBY_UPDATE = "lobby_update" as const;
const SERVER_MSG_GAME_STARTED = "game_started" as const;
const SERVER_MSG_ERROR = "error" as const;

type NewGameMessage = Extract<ClientMessage, { type: "new_game" }>;

export class RustGameConnection {
  private ws: WebSocket | null = null;
  private options: RustGameConnectionOptions;
  private reconnectAttempts = 0;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private pendingNewGame: NewGameMessage | null = null;
  private pendingHeroSelection: string | null = null;

  constructor(options: RustGameConnectionOptions) {
    this.options = options;
  }

  connect(): void {
    this.options.onStatusChange("connecting");
    this.ws = new WebSocket(this.options.serverUrl);

    this.ws.onopen = () => {
      this.reconnectAttempts = 0;
      this.options.onStatusChange("connected");
      this.startHeartbeat();
      // Send pending new_game if we have one (solo / hotseat flows)
      if (this.pendingNewGame) {
        this.sendRaw(this.pendingNewGame);
      }
      // Send queued hero selection if set before socket opened (online join flow)
      if (this.pendingHeroSelection) {
        this.sendRaw({ type: CLIENT_MSG_SELECT_HERO, heroId: this.pendingHeroSelection });
        this.pendingHeroSelection = null;
      }
    };

    this.ws.onmessage = (event) => {
      let msg: ServerMessage;
      try {
        msg = JSON.parse(event.data as string) as ServerMessage;
      } catch {
        this.options.onError("Received malformed message from server.");
        return;
      }
      switch (msg.type) {
        case SERVER_MSG_STATE_UPDATE:
          this.options.onGameUpdate(msg.state, msg.legal_actions, msg.epoch, msg.events);
          break;
        case SERVER_MSG_SESSION_JOINED:
          this.options.onSessionJoined?.(msg.gameId, msg.playerId, msg.sessionToken, msg.lobby);
          break;
        case SERVER_MSG_LOBBY_UPDATE:
          this.options.onLobbyUpdate?.(msg.lobby);
          break;
        case SERVER_MSG_GAME_STARTED:
          this.options.onGameStarted?.(msg.gameId);
          break;
        case SERVER_MSG_ERROR:
          this.options.onError(msg.message, msg.errorCode);
          break;
        default:
          break;
      }
    };

    this.ws.onclose = (event) => {
      this.stopHeartbeat();
      this.ws = null;
      if (
        event.code === WS_CLOSE_POLICY_VIOLATION ||
        event.code === WS_CLOSE_SESSION_SUPERSEDED
      ) {
        this.options.onStatusChange("error");
        this.options.onTerminalClose?.(event.code, event.reason);
        return;
      }
      this.tryReconnect();
    };

    this.ws.onerror = () => {
      // onclose will fire after onerror
    };
  }

  disconnect(): void {
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.stopHeartbeat();
    if (this.ws) {
      this.ws.onclose = null; // prevent reconnect
      this.ws.close();
      this.ws = null;
    }
    this.options.onStatusChange("disconnected");
  }

  sendNewGame(config: GameConfig, seed?: number): void {
    const message = buildNewGameMessage(config, seed);
    this.pendingNewGame = message;
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.sendRaw(message);
    }
  }

  sendSelectHero(heroId: string): void {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.pendingHeroSelection = null;
      this.sendRaw({ type: CLIENT_MSG_SELECT_HERO, heroId });
      return;
    }
    this.pendingHeroSelection = heroId;
  }

  sendAction(action: LegalAction, epoch: number): boolean {
    return this.sendRaw({ type: CLIENT_MSG_ACTION, action, epoch });
  }

  sendUndo(): void {
    this.sendRaw({ type: CLIENT_MSG_UNDO });
  }

  private sendRaw(msg: unknown): boolean {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg));
      return true;
    }
    return false;
  }

  private startHeartbeat(): void {
    this.stopHeartbeat();
    this.heartbeatTimer = setInterval(() => {
      this.sendRaw({ type: CLIENT_MSG_PING });
    }, HEARTBEAT_INTERVAL_MS);
  }

  private stopHeartbeat(): void {
    if (this.heartbeatTimer) {
      clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
  }

  private tryReconnect(): void {
    if (this.reconnectAttempts >= MAX_RECONNECT_ATTEMPTS) {
      this.options.onStatusChange("error");
      return;
    }

    this.reconnectAttempts++;
    this.options.onStatusChange("reconnecting");

    const delay = RECONNECT_BASE_DELAY_MS * Math.pow(2, this.reconnectAttempts - 1);
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, delay);
  }
}

function buildNewGameMessage(config: GameConfig, seed?: number): NewGameMessage {
  const enabledExpansions =
    config.enabledExpansions && config.enabledExpansions.length > 0
      ? config.enabledExpansions
      : undefined;

  if (config.launchMode === GAME_LAUNCH_MODE_HOTSEAT) {
    return {
      type: CLIENT_MSG_NEW_GAME,
      seed,
      launchMode: config.launchMode,
      scenarioId: config.scenarioId,
      players: config.seats.map((seat) => ({
        playerId: seat.playerId,
        hero: seat.heroId,
      })),
      ...(enabledExpansions ? { enabledExpansions } : {}),
    };
  }

  return {
    type: CLIENT_MSG_NEW_GAME,
    hero: config.heroIds[0],
    seed,
    scenario: config.serverScenario,
    scenarioId: config.scenarioId,
    ...(enabledExpansions ? { enabledExpansions } : {}),
  };
}
