/**
 * WebSocket client for the Rust mk-server.
 *
 * Protocol:
 *   Client -> Server: new_game | dev_launch_fixture | resume_local_game | create_room | join_game | select_hero | action | ping
 *   Server -> Client: state_update | local_session_created | session_joined | lobby_update | game_started | error | pong
 */

import {
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  hasCustomMapOverride,
  normalizeCompetitiveVariants,
  hasAnyFriendlyVariant,
  RAMPAGE_VARIANT_NONE,
  supportsBalancedDevelopment,
  supportsDayNightSequence,
  type GameConfig,
} from "@mage-knight/shared";
import { appendWsQueryParams } from "../runtime/rustServerUrl";
import { decodeServerMessage } from "./decodeServerMessage";
import {
  ERR_INVALID_PAYLOAD,
  ERR_INVALID_SESSION,
  ERR_LOCAL_SESSION_NOT_FOUND,
  ERR_PROTOCOL_MISMATCH,
  ERR_SESSION_SUPERSEDED,
  PROTOCOL_MISMATCH_MESSAGE,
  PROTOCOL_VERSION_QUERY_PARAM,
  WS_CLOSE_POLICY_VIOLATION,
  WS_CLOSE_SESSION_SUPERSEDED,
} from "./onlineRoomApi";
import {
  CLIENT_MSG_SELECT_TEAM,
  PROTOCOL_VERSION,
  SERVER_MSG_ERROR,
  SERVER_MSG_GAME_STARTED,
  SERVER_MSG_HELLO,
  SERVER_MSG_LOBBY_UPDATE,
  SERVER_MSG_LOCAL_SESSION_CREATED,
  SERVER_MSG_PONG,
  SERVER_MSG_SESSION_JOINED,
  SERVER_MSG_STATE_UPDATE,
  SESSION_MODE_LOCAL,
  SESSION_MODE_ONLINE,
  toWireDayNightSequence,
  type ClientGameState,
  type ClientMessage,
  type GameEvent,
  type Hero,
  type LegalAction,
  type LiveSessionMode,
  type LobbyState,
  type Team,
} from "./types";

export type ConnectionStatus = "connecting" | "connected" | "reconnecting" | "disconnected" | "error";

export interface RustGameConnectionOptions {
  serverUrl: string;
  sessionMode?: LiveSessionMode;
  reconnectBaseDelayMs?: number;
  maxReconnectAttempts?: number;
  protocolHandshakeTimeoutMs?: number;
  onGameUpdate: (
    state: ClientGameState,
    legalActions: LegalAction[],
    epoch: number,
    events: GameEvent[],
    isFreshLocalGame?: boolean
  ) => void;
  onError: (message: string, errorCode?: string) => void;
  onStatusChange: (status: ConnectionStatus) => void;
  onLocalSessionCreated?: (sessionId: string, sessionToken: string) => void;
  onLocalSessionLost?: (message: string, errorCode?: string) => void;
  onSessionJoined?: (gameId: string, playerId: string, sessionToken: string, lobby: LobbyState) => void;
  onLobbyUpdate?: (lobby: LobbyState) => void;
  onGameStarted?: (gameId: string) => void;
  onTerminalClose?: (code: number, reason: string) => void;
}

const MAX_RECONNECT_ATTEMPTS = 5;
const RECONNECT_BASE_DELAY_MS = 500;
const HEARTBEAT_INTERVAL_MS = 25_000;
const DEFAULT_PROTOCOL_HANDSHAKE_TIMEOUT_MS = 5_000;

const CLIENT_MSG_NEW_GAME = "new_game" as const;
const CLIENT_MSG_DEV_LAUNCH_FIXTURE = "dev_launch_fixture" as const;
const CLIENT_MSG_RESUME_LOCAL_GAME = "resume_local_game" as const;
const CLIENT_MSG_SELECT_HERO = "select_hero" as const;
const CLIENT_MSG_ACTION = "action" as const;
const CLIENT_MSG_CONCEDE = "concede" as const;
const CLIENT_MSG_PING = "ping" as const;

type NewGameMessage = Extract<ClientMessage, { type: "new_game" }>;
type DevLaunchFixtureMessage = Extract<ClientMessage, { type: "dev_launch_fixture" }>;

export interface DevFixtureRequest {
  readonly seed?: number;
  readonly scenario?: string;
}

interface LocalSessionCredentials {
  readonly sessionId: string;
  readonly sessionToken: string;
}

function isLocalResumeTerminalError(errorCode: string | undefined): boolean {
  return (
    errorCode === undefined ||
    errorCode === ERR_LOCAL_SESSION_NOT_FOUND ||
    errorCode === ERR_INVALID_SESSION ||
    errorCode === ERR_INVALID_PAYLOAD ||
    errorCode === ERR_SESSION_SUPERSEDED
  );
}

export class RustGameConnection {
  private ws: WebSocket | null = null;
  private options: RustGameConnectionOptions;
  private readonly sessionMode: LiveSessionMode;
  private readonly reconnectBaseDelayMs: number;
  private readonly maxReconnectAttempts: number;
  private readonly protocolHandshakeTimeoutMs: number;
  private reconnectAttempts = 0;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private protocolHandshakeTimer: ReturnType<typeof setTimeout> | null = null;
  private protocolVerified = false;
  private protocolMismatch = false;
  private pendingNewGame: NewGameMessage | null = null;
  private pendingHeroSelection: Hero | null = null;
  private pendingTeamSelection: Team | null = null;
  private localSession: LocalSessionCredentials | null = null;
  private lastLocalEpoch: number | null = null;
  private previousLocalSession: LocalSessionCredentials | null = null;
  private previousLocalEpoch: number | null = null;
  private awaitingNewGameStart = false;
  private replacementPendingReset = false;
  private hasEstablishedLocalGame = false;
  private awaitingLocalResume = false;
  private localSessionLost = false;

  constructor(options: RustGameConnectionOptions) {
    this.options = options;
    this.sessionMode = options.sessionMode ?? SESSION_MODE_LOCAL;
    this.reconnectBaseDelayMs = options.reconnectBaseDelayMs ?? RECONNECT_BASE_DELAY_MS;
    this.maxReconnectAttempts = options.maxReconnectAttempts ?? MAX_RECONNECT_ATTEMPTS;
    this.protocolHandshakeTimeoutMs =
      options.protocolHandshakeTimeoutMs ?? DEFAULT_PROTOCOL_HANDSHAKE_TIMEOUT_MS;
  }

  hasResumableLocalSession(): boolean {
    return this.localSession !== null && !this.localSessionLost;
  }

  private restorePreviousLocalSession(): boolean {
    if (!this.previousLocalSession) {
      return false;
    }
    this.localSession = this.previousLocalSession;
    this.lastLocalEpoch = this.previousLocalEpoch;
    this.hasEstablishedLocalGame = true;
    this.previousLocalSession = null;
    this.previousLocalEpoch = null;
    return true;
  }

  retryReconnect(): void {
    if (this.protocolMismatch || this.localSessionLost) {
      return;
    }
    this.awaitingNewGameStart = false;
    if (this.ws?.readyState === WebSocket.OPEN) {
      if (this.protocolVerified && this.sessionMode === SESSION_MODE_LOCAL && this.localSession) {
        this.awaitingLocalResume = true;
        this.sendResumeLocalGame(this.localSession);
      }
      return;
    }
    if (this.ws) {
      return;
    }
    if (this.sessionMode === SESSION_MODE_LOCAL && !this.localSession && !this.pendingNewGame) {
      return;
    }
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.reconnectAttempts = 0;
    this.connect();
  }

  private sendResumeLocalGame(credentials: LocalSessionCredentials): void {
    this.sendRaw({
      type: CLIENT_MSG_RESUME_LOCAL_GAME,
      sessionId: credentials.sessionId,
      sessionToken: credentials.sessionToken,
      ...(this.lastLocalEpoch !== null ? { lastEpoch: this.lastLocalEpoch } : {}),
    });
  }

  connect(): void {
    if (this.protocolMismatch) {
      return;
    }
    this.stopProtocolHandshakeTimer();
    this.protocolVerified = false;
    if (this.ws) {
      const oldSocket = this.ws;
      oldSocket.onopen = null;
      oldSocket.onmessage = null;
      oldSocket.onclose = null;
      oldSocket.onerror = null;
      oldSocket.close();
      this.ws = null;
    }

    this.options.onStatusChange("connecting");
    const socket = new WebSocket(
      appendWsQueryParams(this.options.serverUrl, {
        [PROTOCOL_VERSION_QUERY_PARAM]: String(PROTOCOL_VERSION),
      })
    );
    this.ws = socket;

    socket.onopen = () => {
      if (this.ws !== socket) return;
      this.startProtocolHandshakeTimer(socket);
    };

    socket.onmessage = (event) => {
      if (this.ws !== socket) return;
      const msg = decodeServerMessage(event.data);
      if (!msg) {
        this.options.onError("Received malformed message from server.");
        return;
      }

      if (msg.type === SERVER_MSG_ERROR && msg.errorCode === ERR_PROTOCOL_MISMATCH) {
        this.failProtocolMismatch(msg.message || PROTOCOL_MISMATCH_MESSAGE);
        return;
      }

      if (!this.protocolVerified) {
        if (msg.type === SERVER_MSG_HELLO) {
          if (msg.protocolVersion !== PROTOCOL_VERSION) {
            this.failProtocolMismatch(PROTOCOL_MISMATCH_MESSAGE);
            return;
          }
          this.completeProtocolHandshake();
          return;
        }
        if (msg.type === SERVER_MSG_ERROR) {
          this.options.onError(msg.message, msg.errorCode);
          return;
        }
        // Any non-hello, non-error frame (e.g. an unversioned server sending session_joined) fails closed.
        this.failProtocolMismatch(PROTOCOL_MISMATCH_MESSAGE);
        return;
      }

      switch (msg.type) {
        case SERVER_MSG_HELLO:
          if (msg.protocolVersion !== PROTOCOL_VERSION) {
            this.failProtocolMismatch(PROTOCOL_MISMATCH_MESSAGE);
          }
          break;
        case SERVER_MSG_LOCAL_SESSION_CREATED:
          this.localSession = { sessionId: msg.sessionId, sessionToken: msg.sessionToken };
          this.previousLocalSession = null;
          this.previousLocalEpoch = null;
          if (this.awaitingNewGameStart) {
            this.replacementPendingReset = true;
            this.awaitingNewGameStart = false;
          }
          this.hasEstablishedLocalGame = true;
          this.options.onLocalSessionCreated?.(msg.sessionId, msg.sessionToken);
          break;
        case SERVER_MSG_STATE_UPDATE: {
          let isFreshLocalGame = false;
          if (this.sessionMode === SESSION_MODE_LOCAL) {
            isFreshLocalGame = this.replacementPendingReset || this.awaitingNewGameStart;
            this.replacementPendingReset = false;
            this.hasEstablishedLocalGame = true;
            this.awaitingLocalResume = false;
            this.awaitingNewGameStart = false;
            this.previousLocalSession = null;
            this.previousLocalEpoch = null;
            this.lastLocalEpoch = msg.epoch;
            this.reconnectAttempts = 0;
          }
          this.options.onGameUpdate(
            msg.state,
            msg.legal_actions,
            msg.epoch,
            msg.events,
            isFreshLocalGame
          );
          break;
        }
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
          if (this.sessionMode === SESSION_MODE_LOCAL && this.awaitingNewGameStart) {
            this.awaitingNewGameStart = false;
            this.replacementPendingReset = false;
            this.restorePreviousLocalSession();
          }
          if (
            this.sessionMode === SESSION_MODE_LOCAL &&
            this.awaitingLocalResume &&
            isLocalResumeTerminalError(msg.errorCode)
          ) {
            this.awaitingLocalResume = false;
            this.localSession = null;
            this.lastLocalEpoch = null;
            this.localSessionLost = true;
            this.options.onLocalSessionLost?.(msg.message, msg.errorCode);
            return;
          }
          this.options.onError(msg.message, msg.errorCode);
          break;
        case SERVER_MSG_PONG:
          break;
      }
    };

    socket.onclose = (event) => {
      if (this.ws !== socket) return;
      this.stopProtocolHandshakeTimer();
      this.protocolVerified = false;
      this.stopHeartbeat();
      this.awaitingLocalResume = false;
      this.ws = null;
      if (
        event.code === WS_CLOSE_POLICY_VIOLATION &&
        event.reason === ERR_PROTOCOL_MISMATCH
      ) {
        this.failProtocolMismatch(PROTOCOL_MISMATCH_MESSAGE);
        return;
      }
      if (
        event.code === WS_CLOSE_POLICY_VIOLATION ||
        event.code === WS_CLOSE_SESSION_SUPERSEDED
      ) {
        if (this.sessionMode === SESSION_MODE_LOCAL) {
          this.awaitingLocalResume = false;
          this.localSession = null;
          this.localSessionLost = true;
          this.options.onStatusChange("error");
          this.options.onLocalSessionLost?.(
            event.reason || "Your local session was closed by the server.",
            event.code === WS_CLOSE_SESSION_SUPERSEDED ? ERR_SESSION_SUPERSEDED : undefined
          );
          return;
        }
        this.options.onStatusChange("error");
        this.options.onTerminalClose?.(event.code, event.reason);
        return;
      }

      if (this.sessionMode === SESSION_MODE_LOCAL) {
        if (this.localSessionLost) {
          this.options.onStatusChange("disconnected");
          return;
        }
        if (this.hasEstablishedLocalGame && !this.localSession) {
          this.localSessionLost = true;
          this.options.onStatusChange("disconnected");
          this.options.onLocalSessionLost?.(
            "This server does not support resuming disconnected local games. Start a new game to continue."
          );
          return;
        }
        if (!this.hasEstablishedLocalGame && !this.pendingNewGame) {
          this.awaitingNewGameStart = false;
          this.replacementPendingReset = false;
          if (this.restorePreviousLocalSession()) {
            this.localSessionLost = false;
            this.options.onError(
              "Connection closed before new game response arrived. Retry Connection to resume your previous game, or Start New Game again."
            );
            this.options.onStatusChange("error");
            return;
          }
          this.localSessionLost = true;
          this.options.onStatusChange("error");
          this.options.onLocalSessionLost?.(
            "Connection closed before the game started. Start a new game to try again."
          );
          return;
        }
      }

      this.tryReconnect();
    };

    socket.onerror = () => {
      // onclose will fire after onerror
    };
  }

  disconnect(): void {
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.stopProtocolHandshakeTimer();
    this.protocolVerified = false;
    this.stopHeartbeat();
    this.pendingNewGame = null;
    this.pendingHeroSelection = null;
    this.pendingTeamSelection = null;
    this.awaitingLocalResume = false;
    this.awaitingNewGameStart = false;
    if (this.ws) {
      this.ws.onopen = null;
      this.ws.onmessage = null;
      this.ws.onclose = null; // prevent reconnect
      this.ws.onerror = null;
      this.ws.close();
      this.ws = null;
    }
    this.options.onStatusChange("disconnected");
  }

  sendNewGame(config: GameConfig, seed?: number): void {
    if (this.protocolMismatch) {
      return;
    }
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    const abandonCredentials =
      this.localSession && !this.localSessionLost ? this.localSession : null;
    this.previousLocalSession = abandonCredentials;
    this.previousLocalEpoch = abandonCredentials ? this.lastLocalEpoch : null;
    this.localSession = null;
    this.lastLocalEpoch = null;
    this.hasEstablishedLocalGame = false;
    this.awaitingLocalResume = false;
    this.localSessionLost = false;
    this.awaitingNewGameStart = true;
    this.replacementPendingReset = false;
    this.reconnectAttempts = 0;

    const message = buildNewGameMessage(config, seed, abandonCredentials ?? undefined);
    if (this.ws?.readyState === WebSocket.OPEN && this.protocolVerified) {
      this.pendingNewGame = null;
      this.sendRaw(message);
      return;
    }
    this.pendingNewGame = message;
    if (!this.ws && !this.protocolMismatch) {
      this.connect();
    }
  }

  sendDevFixture(config: GameConfig, options?: DevFixtureRequest): boolean {
    if (
      this.protocolMismatch ||
      !this.protocolVerified ||
      this.sessionMode !== SESSION_MODE_LOCAL ||
      !this.localSession ||
      this.localSessionLost ||
      this.awaitingNewGameStart ||
      this.replacementPendingReset ||
      this.awaitingLocalResume ||
      this.ws?.readyState !== WebSocket.OPEN
    ) {
      return false;
    }
    const abandonCredentials = this.localSession;
    const message = buildDevLaunchFixtureMessage(
      config,
      options?.seed,
      options?.scenario,
      abandonCredentials
    );
    const savedLocalSession = this.localSession;
    const savedLastLocalEpoch = this.lastLocalEpoch;
    const savedPreviousLocalSession = this.previousLocalSession;
    const savedPreviousLocalEpoch = this.previousLocalEpoch;
    const savedHasEstablishedLocalGame = this.hasEstablishedLocalGame;
    const savedAwaitingLocalResume = this.awaitingLocalResume;
    const savedAwaitingNewGameStart = this.awaitingNewGameStart;
    const savedReplacementPendingReset = this.replacementPendingReset;
    const savedReconnectAttempts = this.reconnectAttempts;

    this.previousLocalSession = abandonCredentials;
    this.previousLocalEpoch = this.lastLocalEpoch;
    this.localSession = null;
    this.lastLocalEpoch = null;
    this.hasEstablishedLocalGame = false;
    this.awaitingLocalResume = false;
    this.awaitingNewGameStart = true;
    this.replacementPendingReset = false;
    this.reconnectAttempts = 0;

    let sent = false;
    try {
      sent = this.sendRaw(message);
    } catch {
      sent = false;
    }
    if (!sent) {
      this.localSession = savedLocalSession;
      this.lastLocalEpoch = savedLastLocalEpoch;
      this.previousLocalSession = savedPreviousLocalSession;
      this.previousLocalEpoch = savedPreviousLocalEpoch;
      this.hasEstablishedLocalGame = savedHasEstablishedLocalGame;
      this.awaitingLocalResume = savedAwaitingLocalResume;
      this.awaitingNewGameStart = savedAwaitingNewGameStart;
      this.replacementPendingReset = savedReplacementPendingReset;
      this.reconnectAttempts = savedReconnectAttempts;
      return false;
    }
    return true;
  }

  sendSelectHero(heroId: Hero): void {
    if (this.ws?.readyState === WebSocket.OPEN && this.protocolVerified) {
      this.pendingHeroSelection = null;
      this.sendRaw({ type: CLIENT_MSG_SELECT_HERO, heroId });
      return;
    }
    this.pendingHeroSelection = heroId;
  }

  sendSelectTeam(team: Team): void {
    if (this.ws?.readyState === WebSocket.OPEN && this.protocolVerified) {
      this.pendingTeamSelection = null;
      this.sendRaw({ type: CLIENT_MSG_SELECT_TEAM, team });
      return;
    }
    this.pendingTeamSelection = team;
  }

  sendAction(action: LegalAction, epoch: number): boolean {
    if (!this.protocolVerified) {
      return false;
    }
    return this.sendRaw({ type: CLIENT_MSG_ACTION, action, epoch });
  }

  sendConcede(): boolean {
    if (!this.protocolVerified) {
      return false;
    }
    return this.sendRaw({ type: CLIENT_MSG_CONCEDE });
  }

  private sendRaw(msg: ClientMessage): boolean {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg));
      return true;
    }
    return false;
  }

  private completeProtocolHandshake(): void {
    this.protocolVerified = true;
    this.stopProtocolHandshakeTimer();
    if (this.sessionMode === SESSION_MODE_ONLINE) {
      this.reconnectAttempts = 0;
    }
    this.options.onStatusChange("connected");
    this.startHeartbeat();
    // Send pending new_game once (never replay it on future reconnects)
    if (this.pendingNewGame) {
      const message = this.pendingNewGame;
      this.pendingNewGame = null;
      this.sendRaw(message);
    } else if (this.sessionMode === SESSION_MODE_LOCAL && this.localSession) {
      this.awaitingLocalResume = true;
      this.sendResumeLocalGame(this.localSession);
    }
    // Send queued team selection before hero selection so select_hero cannot auto-start on default teams.
    if (this.pendingTeamSelection) {
      this.sendRaw({ type: CLIENT_MSG_SELECT_TEAM, team: this.pendingTeamSelection });
      this.pendingTeamSelection = null;
    }
    if (this.pendingHeroSelection) {
      this.sendRaw({ type: CLIENT_MSG_SELECT_HERO, heroId: this.pendingHeroSelection });
      this.pendingHeroSelection = null;
    }
  }

  private startProtocolHandshakeTimer(socket: WebSocket): void {
    this.stopProtocolHandshakeTimer();
    this.protocolHandshakeTimer = setTimeout(() => {
      this.protocolHandshakeTimer = null;
      if (this.ws !== socket || this.protocolVerified) return;
      this.failProtocolMismatch(PROTOCOL_MISMATCH_MESSAGE);
    }, this.protocolHandshakeTimeoutMs);
  }

  private stopProtocolHandshakeTimer(): void {
    if (this.protocolHandshakeTimer) {
      clearTimeout(this.protocolHandshakeTimer);
      this.protocolHandshakeTimer = null;
    }
  }

  private failProtocolMismatch(message: string): void {
    if (this.protocolMismatch) return;
    this.protocolMismatch = true;
    this.protocolVerified = false;
    this.stopProtocolHandshakeTimer();
    this.stopHeartbeat();
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    this.pendingNewGame = null;
    this.pendingHeroSelection = null;
    this.pendingTeamSelection = null;
    this.awaitingLocalResume = false;
    this.awaitingNewGameStart = false;
    if (this.ws) {
      const socket = this.ws;
      this.ws = null;
      socket.onopen = null;
      socket.onmessage = null;
      socket.onclose = null;
      socket.onerror = null;
      socket.close();
    }
    if (this.sessionMode === SESSION_MODE_LOCAL) {
      this.localSession = null;
      this.lastLocalEpoch = null;
      this.localSessionLost = true;
      this.options.onStatusChange("error");
      this.options.onLocalSessionLost?.(message, ERR_PROTOCOL_MISMATCH);
      return;
    }
    this.options.onStatusChange("error");
    this.options.onError(message, ERR_PROTOCOL_MISMATCH);
    this.options.onTerminalClose?.(WS_CLOSE_POLICY_VIOLATION, message);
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
    if (this.protocolMismatch) {
      this.options.onStatusChange("error");
      return;
    }
    if (this.reconnectAttempts >= this.maxReconnectAttempts) {
      if (this.sessionMode === SESSION_MODE_LOCAL && this.awaitingNewGameStart) {
        this.awaitingNewGameStart = false;
        this.replacementPendingReset = false;
        this.pendingNewGame = null;
        this.restorePreviousLocalSession();
      }
      this.options.onStatusChange("error");
      return;
    }

    this.reconnectAttempts++;
    this.options.onStatusChange("reconnecting");

    const delay = this.reconnectBaseDelayMs * Math.pow(2, this.reconnectAttempts - 1);
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, delay);
  }
}

function extractSharedLaunchFields(
  config: GameConfig,
  abandonCredentials?: LocalSessionCredentials
) {
  const enabledExpansions =
    config.enabledExpansions && config.enabledExpansions.length > 0
      ? [...config.enabledExpansions]
      : undefined;
  const dayNightSequence = supportsDayNightSequence(config)
    ? toWireDayNightSequence(config.dayNightSequence)
    : undefined;
  const balancedDevelopment =
    config.balancedDevelopment === true && supportsBalancedDevelopment(config.scenarioId);
  const justFameVariant = config.justFameVariant === true;
  const randomCities = config.randomCities === true;
  const randomTileOrientation = config.randomTileOrientation === true;
  const ambushVariant = config.ambushVariant === true;
  const pursuitVariant = config.pursuitVariant === true;
  const actionUpgrades = !config.serverScenario && config.actionUpgrades === true;
  const interactiveCombatEnabled =
    config.launchMode === GAME_LAUNCH_MODE_HOTSEAT && config.interactiveCombatEnabled === true;
  const volkareCampTile =
    config.volkareCampTile && config.volkareCampTile !== "excluded"
      ? config.volkareCampTile
      : undefined;
  const rampageVariant =
    config.rampageVariant && config.rampageVariant !== RAMPAGE_VARIANT_NONE
      ? config.rampageVariant
      : undefined;
  const draftAtStart = !config.serverScenario && config.draftAtStart === true;
  const controlOverOffers =
    config.launchMode === GAME_LAUNCH_MODE_SOLO && config.controlOverOffers === true;
  const cityLevel = config.cityLevel;
  const startingLevel = config.higherLevelStart?.startingLevel;
  const higherLevelInfluencePerLevel =
    startingLevel !== undefined ? config.higherLevelStart?.influencePerLevel : undefined;
  const volkareCombatLevel = config.volkareCombatLevel;
  const volkareRaceLevel = config.volkareRaceLevel;
  const variants =
    config.launchMode === GAME_LAUNCH_MODE_HOTSEAT
      ? normalizeCompetitiveVariants(config.variants)
      : undefined;
  const auctionHeroes =
    config.launchMode === GAME_LAUNCH_MODE_HOTSEAT && config.auctionHeroes === true;
  const friendlyVariants = hasAnyFriendlyVariant(config.friendlyVariants)
    ? config.friendlyVariants
    : undefined;
  const megapolis = config.megapolis;
  const customMap =
    !config.serverScenario && hasCustomMapOverride(config.customMap)
      ? config.customMap
      : undefined;
  const abandonFields = abandonCredentials
    ? {
        abandonSessionId: abandonCredentials.sessionId,
        abandonSessionToken: abandonCredentials.sessionToken,
      }
    : {};
  return {
    enabledExpansions,
    dayNightSequence,
    balancedDevelopment,
    justFameVariant,
    randomCities,
    randomTileOrientation,
    ambushVariant,
    pursuitVariant,
    actionUpgrades,
    interactiveCombatEnabled,
    rampageVariant,
    draftAtStart,
    volkareCampTile,
    controlOverOffers,
    cityLevel,
    startingLevel,
    higherLevelInfluencePerLevel,
    volkareCombatLevel,
    volkareRaceLevel,
    variants,
    auctionHeroes,
    friendlyVariants,
    megapolis,
    customMap,
    abandonFields,
  };
}

function buildDevLaunchFixtureMessage(
  config: GameConfig,
  seed: number | undefined,
  scenario: string | undefined,
  abandonCredentials: LocalSessionCredentials
): DevLaunchFixtureMessage {
  const { enabledExpansions, dayNightSequence, balancedDevelopment, abandonFields } =
    extractSharedLaunchFields(config, abandonCredentials);
  if (scenario !== undefined) {
    return {
      type: CLIENT_MSG_DEV_LAUNCH_FIXTURE,
      hero: config.heroIds[0],
      seed,
      scenario,
      ...(enabledExpansions ? { enabledExpansions } : {}),
      ...abandonFields,
    };
  }
  if (config.launchMode === GAME_LAUNCH_MODE_HOTSEAT) {
    return {
      type: CLIENT_MSG_DEV_LAUNCH_FIXTURE,
      seed,
      launchMode: config.launchMode,
      scenarioId: config.scenarioId,
      players: config.seats.map((seat) => ({
        playerId: seat.playerId,
        hero: seat.heroId,
        ...(seat.team ? { team: seat.team } : {}),
      })),
      ...(enabledExpansions ? { enabledExpansions } : {}),
      ...(dayNightSequence ? { dayNightSequence } : {}),
      ...(balancedDevelopment ? { balancedDevelopment: true } : {}),
      ...abandonFields,
    };
  }
  return {
    type: CLIENT_MSG_DEV_LAUNCH_FIXTURE,
    hero: config.heroIds[0],
    seed,
    scenario: config.serverScenario,
    scenarioId: config.scenarioId,
    ...(enabledExpansions ? { enabledExpansions } : {}),
    ...(dayNightSequence ? { dayNightSequence } : {}),
    ...abandonFields,
  };
}

function buildNewGameMessage(
  config: GameConfig,
  seed?: number,
  abandonCredentials?: LocalSessionCredentials
): NewGameMessage {
  const {
    enabledExpansions,
    dayNightSequence,
    balancedDevelopment,
    justFameVariant,
    randomCities,
    randomTileOrientation,
    ambushVariant,
    pursuitVariant,
    actionUpgrades,
    interactiveCombatEnabled,
    rampageVariant,
    draftAtStart,
    volkareCampTile,
    controlOverOffers,
    cityLevel,
    startingLevel,
    higherLevelInfluencePerLevel,
    volkareCombatLevel,
    volkareRaceLevel,
    variants,
    auctionHeroes,
    friendlyVariants,
    megapolis,
    customMap,
    abandonFields,
  } = extractSharedLaunchFields(config, abandonCredentials);

  if (config.launchMode === GAME_LAUNCH_MODE_HOTSEAT) {
    const hasTeams = config.seats.some((seat) => seat.team !== undefined);
    return {
      type: CLIENT_MSG_NEW_GAME,
      seed,
      launchMode: config.launchMode,
      scenarioId: config.scenarioId,
      ...(auctionHeroes
        ? {
            auctionHeroes: true,
            playerCount: config.seats.length,
            ...(hasTeams
              ? {
                  players: config.seats.map((seat) => ({
                    playerId: seat.playerId,
                    hero: seat.heroId,
                    ...(seat.team ? { team: seat.team } : {}),
                  })),
                }
              : {}),
          }
        : {
            players: config.seats.map((seat) => ({
              playerId: seat.playerId,
              hero: seat.heroId,
              ...(seat.team ? { team: seat.team } : {}),
            })),
          }),
      ...(enabledExpansions ? { enabledExpansions } : {}),
      ...(dayNightSequence ? { dayNightSequence } : {}),
      ...(balancedDevelopment ? { balancedDevelopment: true } : {}),
      ...(justFameVariant ? { justFameVariant: true } : {}),
      ...(randomCities ? { randomCities: true } : {}),
      ...(randomTileOrientation ? { randomTileOrientation: true } : {}),
      ...(ambushVariant ? { ambushVariant: true } : {}),
      ...(pursuitVariant ? { pursuitVariant: true } : {}),
      ...(actionUpgrades ? { actionUpgrades: true } : {}),
      ...(interactiveCombatEnabled ? { interactiveCombatEnabled: true } : {}),
      ...(rampageVariant ? { rampageVariant } : {}),
      ...(draftAtStart ? { draftAtStart: true } : {}),
      ...(volkareCampTile ? { volkareCampTile } : {}),
      ...(cityLevel !== undefined ? { cityLevel } : {}),
      ...(startingLevel !== undefined ? { startingLevel } : {}),
      ...(higherLevelInfluencePerLevel !== undefined ? { higherLevelInfluencePerLevel } : {}),
      ...(volkareCombatLevel !== undefined ? { volkareCombatLevel } : {}),
      ...(volkareRaceLevel !== undefined ? { volkareRaceLevel } : {}),
      ...(variants ? { variants } : {}),
      ...(friendlyVariants ? { friendlyVariants } : {}),
      ...(megapolis ? { megapolis } : {}),
      ...(customMap ? { customMap } : {}),
      ...abandonFields,
    };
  }

  return {
    type: CLIENT_MSG_NEW_GAME,
    hero: config.heroIds[0],
    seed,
    scenario: config.serverScenario,
    scenarioId: config.scenarioId,
    ...(enabledExpansions ? { enabledExpansions } : {}),
    ...(dayNightSequence ? { dayNightSequence } : {}),
    ...(justFameVariant ? { justFameVariant: true } : {}),
    ...(randomCities ? { randomCities: true } : {}),
    ...(randomTileOrientation ? { randomTileOrientation: true } : {}),
    ...(ambushVariant ? { ambushVariant: true } : {}),
    ...(pursuitVariant ? { pursuitVariant: true } : {}),
    ...(actionUpgrades ? { actionUpgrades: true } : {}),
    ...(rampageVariant ? { rampageVariant } : {}),
    ...(draftAtStart ? { draftAtStart: true } : {}),
    ...(volkareCampTile ? { volkareCampTile } : {}),
    ...(controlOverOffers ? { controlOverOffers: true } : {}),
    ...(cityLevel !== undefined ? { cityLevel } : {}),
    ...(startingLevel !== undefined ? { startingLevel } : {}),
    ...(higherLevelInfluencePerLevel !== undefined ? { higherLevelInfluencePerLevel } : {}),
    ...(volkareCombatLevel !== undefined ? { volkareCombatLevel } : {}),
    ...(volkareRaceLevel !== undefined ? { volkareRaceLevel } : {}),
    ...(friendlyVariants ? { friendlyVariants } : {}),
    ...(megapolis ? { megapolis } : {}),
    ...(customMap ? { customMap } : {}),
    ...abandonFields,
  };
}
