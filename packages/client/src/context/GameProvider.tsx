import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  GAME_LAUNCH_MODE_HOTSEAT,
  ROUND_PHASE_PLAYER_TURNS,
  type ClientGameState,
  type GameConfig,
  type GameEvent,
  type HeroId,
} from "@mage-knight/shared";
import { GameContext, type ActionLogEntry, type GameAction, type GameContextValue } from "./GameContext";
import {
  ERR_GAME_NOT_FOUND,
  ERR_INVALID_SESSION,
  ERR_SESSION_SUPERSEDED,
  LOBBY_STATUS_LOBBY,
  RustGameConnection,
  WS_CLOSE_SESSION_SUPERSEDED,
  clearOnlineSession,
  formatOnlineError,
  type ConnectionStatus,
  type LegalAction,
  type LobbyState,
  type OnlineSessionParams,
  type RustClientGameStateFields,
} from "../rust";
import { buildOnlineWsUrl } from "../runtime/rustServerUrl";
import { HotseatPassScreen } from "../components/HotseatPassScreen";
import { LobbyScreen } from "../components/Setup";

export type { OnlineSessionParams };

interface GameProviderProps {
  children: ReactNode;
  serverUrl: string;
  gameConfig?: GameConfig;
  onlineSession?: OnlineSessionParams;
  seed?: number;
  playerId?: string;
  onExitOnline?: () => void;
  onInvalidOnlineSession?: (gameId: string) => void;
}

interface GameUpdatePayload {
  readonly state: ClientGameState;
  readonly legalActions: LegalAction[];
  readonly epoch: number;
  readonly events: readonly GameEvent[];
}

let nextLogId = 1;
const DEFAULT_PLAYER_ID = "player_0" as const;

function hasUnredactedPending(player: ClientGameState["players"][number]): boolean {
  const pending = player.pending;
  if (!pending) return false;
  return (
    pending.options.length > 0 ||
    (pending.cardIds?.length ?? 0) > 0 ||
    (pending.selected?.length ?? 0) > 0 ||
    pending.levelUpData != null
  );
}

/**
 * Determine which player owns the hotseat view for a server snapshot.
 * Prefers the authoritative `viewerPlayerId` sent by `mk-server` (which covers
 * turns, tactic selection, out-of-turn pending choices, and empty-hand
 * cooperative assault responders). Falls back to unredacted state inspection
 * and `currentPlayerId` when `viewerPlayerId` is absent.
 */
export function resolveHotseatViewerPlayerId(
  state: ClientGameState & RustClientGameStateFields
): string {
  if (state.viewerPlayerId && state.viewerPlayerId.length > 0) {
    return state.viewerPlayerId;
  }

  if (state.roundPhase === ROUND_PHASE_PLAYER_TURNS) {
    const revealedOtherPlayer = state.players.find(
      (player) =>
        player.id !== state.currentPlayerId &&
        (hasUnredactedPending(player) ||
          (Array.isArray(player.hand) && player.hand.length > 0))
    );
    if (revealedOtherPlayer) {
      return revealedOtherPlayer.id;
    }
  }

  return state.currentPlayerId || state.players[0]?.id || DEFAULT_PLAYER_ID;
}

export interface ActionDispatchCheck {
  readonly actionEpoch?: number;
  readonly currentEpoch: number;
  readonly inFlightEpoch: number | null;
  readonly hasPendingHotseatHandoff: boolean;
}

export interface ActionDispatchDecision {
  readonly allowed: boolean;
  readonly targetEpoch: number;
}

/**
 * Validate whether a UI action dispatch belongs to the live authoritative
 * snapshot and is not stale, duplicate-in-flight, or blocked by a hotseat
 * privacy pass screen.
 */
export function evaluateActionDispatch({
  actionEpoch,
  currentEpoch,
  inFlightEpoch,
  hasPendingHotseatHandoff,
}: ActionDispatchCheck): ActionDispatchDecision {
  const targetEpoch = actionEpoch ?? currentEpoch;
  if (hasPendingHotseatHandoff) {
    return { allowed: false, targetEpoch };
  }
  if (targetEpoch !== currentEpoch) {
    return { allowed: false, targetEpoch };
  }
  if (inFlightEpoch !== null && inFlightEpoch === targetEpoch) {
    return { allowed: false, targetEpoch };
  }
  return { allowed: true, targetEpoch };
}

export function GameProvider(props: GameProviderProps) {
  const {
    children,
    serverUrl,
    gameConfig,
    onlineSession,
    seed,
    playerId,
    onExitOnline,
    onInvalidOnlineSession,
  } = props;

  const isOnline = Boolean(onlineSession);
  const isHotseat = !isOnline && gameConfig?.launchMode === GAME_LAUNCH_MODE_HOTSEAT;

  const [state, setState] = useState<ClientGameState | null>(null);
  const [events, setEvents] = useState<readonly GameEvent[]>([]);
  const [actionLog, setActionLog] = useState<ActionLogEntry[]>([]);
  const [isActionLogEnabled, setActionLogEnabled] = useState(true);
  const [legalActions, setLegalActions] = useState<LegalAction[]>([]);
  const [epoch, setEpoch] = useState(0);
  const [visiblePlayerId, setVisiblePlayerId] = useState(playerId ?? DEFAULT_PLAYER_ID);
  const [pendingHotseatUpdate, setPendingHotseatUpdate] =
    useState<GameUpdatePayload | null>(null);
  const [rustConnectionStatus, setRustConnectionStatus] = useState<ConnectionStatus | null>(null);

  // Online lobby + error state
  const [lobbyState, setLobbyState] = useState<LobbyState | null>(
    () => onlineSession?.initialLobby ?? null
  );
  const [onlinePlayerId, setOnlinePlayerId] = useState<string>(
    () => onlineSession?.playerId ?? playerId ?? DEFAULT_PLAYER_ID
  );
  const [onlineError, setOnlineError] = useState<string | null>(null);
  const [terminalError, setTerminalError] = useState<string | null>(null);

  const rustConnectionRef = useRef<RustGameConnection | null>(null);
  const isActionLogEnabledRef = useRef(isActionLogEnabled);
  const epochRef = useRef(0);
  const inFlightEpochRef = useRef<number | null>(null);
  const pendingHotseatUpdateRef = useRef<GameUpdatePayload | null>(null);
  const stateRef = useRef<ClientGameState | null>(null);
  const visiblePlayerIdRef = useRef(visiblePlayerId);
  const lastErrorCodeRef = useRef<string | undefined>(undefined);
  const initialHeroSentRef = useRef(false);
  const onInvalidOnlineSessionRef = useRef(onInvalidOnlineSession);

  const myPlayerId = isOnline
    ? onlinePlayerId
    : isHotseat
      ? visiblePlayerId
      : playerId ?? DEFAULT_PLAYER_ID;

  // Keep refs in sync with state/props for use in callbacks
  useEffect(() => {
    isActionLogEnabledRef.current = isActionLogEnabled;
  }, [isActionLogEnabled]);

  useEffect(() => {
    visiblePlayerIdRef.current = visiblePlayerId;
  }, [visiblePlayerId]);

  useEffect(() => {
    onInvalidOnlineSessionRef.current = onInvalidOnlineSession;
  }, [onInvalidOnlineSession]);

  const applyGameUpdate = useCallback(
    (update: GameUpdatePayload) => {
      stateRef.current = update.state;
      inFlightEpochRef.current = null;
      setState(update.state);
      setLegalActions([...update.legalActions]);
      setEpoch(update.epoch);
      epochRef.current = update.epoch;

      if (!isOnline) {
        const nextPlayerId = isHotseat
          ? resolveHotseatViewerPlayerId(update.state)
          : update.state.currentPlayerId || update.state.players[0]?.id || DEFAULT_PLAYER_ID;
        visiblePlayerIdRef.current = nextPlayerId;
        setVisiblePlayerId(nextPlayerId);
      }

      if (update.events.length > 0) {
        setEvents((prev) => [...prev, ...update.events]);
      }

      if (import.meta.env.DEV) {
        (window as unknown as { __MAGE_KNIGHT_STATE__: ClientGameState }).
          __MAGE_KNIGHT_STATE__ = update.state;
      }
    },
    [isHotseat, isOnline]
  );

  const handleHotseatContinue = useCallback(() => {
    const nextUpdate = pendingHotseatUpdateRef.current ?? pendingHotseatUpdate;
    if (!nextUpdate) return;
    pendingHotseatUpdateRef.current = null;
    setPendingHotseatUpdate(null);
    applyGameUpdate(nextUpdate);
  }, [applyGameUpdate, pendingHotseatUpdate]);

  // Connect via WebSocket to mk-server (local or online room session)
  useEffect(() => {
    if (!onlineSession && !gameConfig) {
      return;
    }

    initialHeroSentRef.current = false;
    lastErrorCodeRef.current = undefined;

    const targetUrl = onlineSession
      ? buildOnlineWsUrl(serverUrl, onlineSession.gameId, onlineSession.sessionToken)
      : serverUrl;

    const connection = new RustGameConnection({
      serverUrl: targetUrl,
      onGameUpdate: (rawState, actions, newEpoch, rawEvents) => {
        const gameState = rawState as unknown as ClientGameState;
        const update: GameUpdatePayload = {
          state: gameState,
          legalActions: actions,
          epoch: newEpoch,
          events: rawEvents as GameEvent[],
        };
        const incomingPlayerId = isHotseat
          ? resolveHotseatViewerPlayerId(gameState)
          : gameState.currentPlayerId || gameState.players[0]?.id || DEFAULT_PLAYER_ID;

        if (
          isHotseat &&
          stateRef.current != null &&
          incomingPlayerId !== visiblePlayerIdRef.current
        ) {
          inFlightEpochRef.current = null;
          pendingHotseatUpdateRef.current = update;
          setPendingHotseatUpdate(update);
          return;
        }

        pendingHotseatUpdateRef.current = null;
        setPendingHotseatUpdate(null);
        applyGameUpdate(update);

        if (import.meta.env.DEV) {
          const player = gameState.players?.[0];
          console.log(
            `[Rust Update] epoch=${newEpoch} phase=${gameState.phase} roundPhase=${gameState.roundPhase}`,
            `currentPlayer=${gameState.currentPlayerId}`,
            `pending=${player?.pending?.kind ?? "none"}`,
            `hand=${Array.isArray(player?.hand) ? player.hand.length : player?.hand} cards`,
            `actions=${actions.length}`,
          );
          console.log("[Rust State]", gameState);
          console.log("[Rust LegalActions]", actions);
        }
      },
      onSessionJoined: (_gameId, joinedPlayerId, _token, lobby) => {
        setOnlinePlayerId(joinedPlayerId);
        setLobbyState(lobby);
        setOnlineError(null);

        const initialHero = onlineSession?.initialHeroSelection;
        if (initialHero && !initialHeroSentRef.current) {
          const mySlot = lobby.slots.find((slot) => slot.playerId === joinedPlayerId);
          if (mySlot && mySlot.heroId === null) {
            initialHeroSentRef.current = true;
            connection.sendSelectHero(initialHero);
          }
        }
      },
      onLobbyUpdate: (lobby) => {
        setLobbyState(lobby);
        setOnlineError(null);
      },
      onError: (message, errorCode) => {
        console.error("[mk-server]", message, errorCode ?? "");
        inFlightEpochRef.current = null;
        lastErrorCodeRef.current = errorCode;
        if (onlineSession) {
          setOnlineError(formatOnlineError(errorCode, message));
        }
      },
      onStatusChange: (status) => {
        setRustConnectionStatus(status);
        if (status !== "connected") {
          inFlightEpochRef.current = null;
        }
        if (status === "connected") {
          setTerminalError(null);
        }
      },
      onTerminalClose: (code, reason) => {
        if (!onlineSession) return;
        const lastCode = lastErrorCodeRef.current;

        if (code === WS_CLOSE_SESSION_SUPERSEDED || lastCode === ERR_SESSION_SUPERSEDED) {
          setTerminalError(formatOnlineError(ERR_SESSION_SUPERSEDED));
          return;
        }

        if (lastCode === ERR_INVALID_SESSION) {
          clearOnlineSession(onlineSession.gameId);
          if (onInvalidOnlineSessionRef.current) {
            onInvalidOnlineSessionRef.current(onlineSession.gameId);
            return;
          }
          setTerminalError(formatOnlineError(ERR_INVALID_SESSION));
          return;
        }

        if (lastCode === ERR_GAME_NOT_FOUND) {
          clearOnlineSession(onlineSession.gameId);
          setTerminalError("This game room no longer exists or has expired.");
          return;
        }

        setTerminalError(formatOnlineError(lastCode, reason));
      },
    });

    rustConnectionRef.current = connection;
    connection.connect();
    if (!onlineSession && gameConfig) {
      connection.sendNewGame(gameConfig, seed);
    }

    return () => {
      connection.disconnect();
      rustConnectionRef.current = null;
    };
  }, [serverUrl, gameConfig, onlineSession, seed, isHotseat, applyGameUpdate]);

  const handleSelectLobbyHero = useCallback((heroId: HeroId) => {
    setOnlineError(null);
    rustConnectionRef.current?.sendSelectHero(heroId);
  }, []);

  const sendAction = useCallback((action: GameAction, actionEpoch?: number) => {
    const decision = evaluateActionDispatch({
      actionEpoch,
      currentEpoch: epochRef.current,
      inFlightEpoch: inFlightEpochRef.current,
      hasPendingHotseatHandoff: pendingHotseatUpdateRef.current != null,
    });
    if (!decision.allowed) {
      return;
    }

    if (isActionLogEnabledRef.current) {
      setActionLog((prev) => [
        ...prev,
        {
          id: nextLogId++,
          timestamp: new Date(),
          type: "action",
          data: action,
        },
      ]);
    }

    if (rustConnectionRef.current) {
      inFlightEpochRef.current = decision.targetEpoch;
      if (!rustConnectionRef.current.sendAction(action, decision.targetEpoch)) {
        inFlightEpochRef.current = null;
      }
    }
  }, []);

  const saveGame = useCallback((): string | null => {
    return null;
  }, []);

  const loadGame = useCallback((_json: string): void => {
    // Save/load not supported in rust mode
  }, []);

  const clearActionLog = useCallback(() => {
    setActionLog([]);
  }, []);

  const value: GameContextValue = {
    state,
    events,
    sendAction,
    myPlayerId,
    saveGame,
    loadGame,
    actionLog,
    clearActionLog,
    isActionLogEnabled,
    setActionLogEnabled,
    legalActions,
    epoch,
  };

  const pendingHotseatPlayerId = pendingHotseatUpdate
    ? resolveHotseatViewerPlayerId(pendingHotseatUpdate.state)
    : null;
  const pendingPlayer = pendingHotseatPlayerId
    ? pendingHotseatUpdate?.state.players.find(
        (candidate) => candidate.id === pendingHotseatPlayerId
      )
    : undefined;

  // Terminal online session errors (superseded, expired, or missing room)
  if (isOnline && terminalError) {
    return (
      <div className="loading-screen error">
        <p>Session Unavailable</p>
        <p className="error-message">{terminalError}</p>
        {onExitOnline && (
          <button
            type="button"
            className="setup-button setup-button--primary"
            onClick={onExitOnline}
          >
            Return to Main Menu
          </button>
        )}
      </div>
    );
  }

  // Online pre-game lobby waiting screen (before GameState arrives)
  if (isOnline && !state && lobbyState && lobbyState.status === LOBBY_STATUS_LOBBY) {
    const lobbyErrorMessage =
      onlineError ??
      (rustConnectionStatus === "error"
        ? "Lost connection to the game server. Leave the lobby and try rejoining."
        : null);
    return (
      <LobbyScreen
        lobby={lobbyState}
        myPlayerId={onlinePlayerId}
        connectionStatus={rustConnectionStatus}
        errorMessage={lobbyErrorMessage}
        onSelectHero={handleSelectLobbyHero}
        onLeave={onExitOnline ?? (() => {})}
      />
    );
  }

  // Show loading/connection status when no state is loaded yet
  if (!state && (rustConnectionStatus === "connecting" || rustConnectionStatus === null)) {
    return (
      <div className="loading-screen">
        <p>{isOnline ? "Joining game room..." : "Connecting to Rust server..."}</p>
      </div>
    );
  }

  if (!state && rustConnectionStatus === "reconnecting") {
    return (
      <div className="loading-screen">
        <p>Reconnecting to Rust server...</p>
      </div>
    );
  }

  if (!state && rustConnectionStatus === "error") {
    return (
      <div className="loading-screen error">
        <p>Connection Error</p>
        <p className="error-message">
          {onlineError ?? "Failed to connect to Rust server"}
        </p>
        <p className="error-hint">
          Make sure mk-server is running: <code>cargo run --release -p mk-server</code>
        </p>
        {isOnline && onExitOnline && (
          <button
            type="button"
            className="setup-button setup-button--ghost"
            onClick={onExitOnline}
          >
            Return to Main Menu
          </button>
        )}
      </div>
    );
  }

  // Show loading state until game is initialized
  if (!state) {
    return (
      <div className="loading-screen">
        <p>{isOnline ? "Starting game..." : "Initializing game..."}</p>
      </div>
    );
  }

  return (
    <GameContext.Provider value={value}>
      {children}
      {isOnline && rustConnectionStatus === "reconnecting" && (
        <div className="online-reconnect-overlay" role="status" aria-live="polite">
          <div className="online-reconnect-overlay__card">
            <p>Reconnecting to game server...</p>
          </div>
        </div>
      )}
      {isOnline && rustConnectionStatus === "error" && (
        <div className="online-reconnect-overlay" role="alert">
          <div className="online-reconnect-overlay__card">
            <p>Connection Lost</p>
            <p className="error-message">
              {onlineError ?? "Unable to reconnect to the game server."}
            </p>
            {onExitOnline && (
              <button
                type="button"
                className="setup-button setup-button--primary"
                onClick={onExitOnline}
              >
                Return to Main Menu
              </button>
            )}
          </div>
        </div>
      )}
      {pendingHotseatUpdate && pendingHotseatPlayerId && (
        <HotseatPassScreen
          playerId={pendingHotseatPlayerId}
          hero={pendingPlayer?.hero}
          onContinue={handleHotseatContinue}
        />
      )}
    </GameContext.Provider>
  );
}
