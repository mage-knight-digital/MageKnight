import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_ONLINE,
  GAME_PHASE_SETUP,
  ROUND_PHASE_PLAYER_TURNS,
  type GameConfig,
  type HeroId,
  type RustEvent,
} from "@mage-knight/shared";
import {
  ACTION_LOG_TYPE_ACTION,
  ACTION_LOG_TYPE_EVENTS,
  GameContext,
  capActionLogEntries,
  deriveSeedFromEvents,
  type ActionErrorInfo,
  type ActionLogEntry,
  type GameAction,
  type GameContextValue,
} from "./GameContext";
import {
  ERR_GAME_NOT_FOUND,
  ERR_INVALID_SESSION,
  ERR_LOCAL_SESSION_NOT_FOUND,
  ERR_PROTOCOL_MISMATCH,
  ERR_SERVER_AT_CAPACITY,
  ERR_SESSION_SUPERSEDED,
  LOBBY_STATUS_LOBBY,
  RustGameConnection,
  SESSION_MODE_LOCAL,
  SESSION_MODE_ONLINE,
  WS_CLOSE_SESSION_SUPERSEDED,
  clearOnlineSession,
  formatOnlineError,
  type ClientGameState,
  type ClientPlayer,
  type ConnectionStatus,
  type DevFixtureRequest,
  type LegalAction,
  type LobbyState,
  type OnlineSessionParams,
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
  reconnectBaseDelayMs?: number;
  onExitOnline?: () => void;
  onExitLocal?: () => void;
  onInvalidOnlineSession?: (gameId: string) => void;
  /** Fired whenever a non-table screen (lobby or startup error) is displayed instead of GameView. */
  onNonTableView?: () => void;
  devEnabled?: boolean;
}

interface GameUpdatePayload {
  readonly state: ClientGameState;
  readonly legalActions: LegalAction[];
  readonly epoch: number;
  readonly events: readonly RustEvent[];
}

let nextLogId = 1;
const DEFAULT_PLAYER_ID = "player_0" as const;
const EMPTY_LEGAL_ACTIONS: LegalAction[] = [];

function hasUnredactedPending(player: ClientPlayer): boolean {
  const pending = player.pending;
  if (!pending) return false;
  return (
    pending.options.length > 0 ||
    (pending.cardIds?.length ?? 0) > 0 ||
    (pending.skillIds?.length ?? 0) > 0 ||
    (pending.selected?.length ?? 0) > 0 ||
    pending.levelUpData != null ||
    pending.higherLevelDraftData != null ||
    pending.pvpTargetPicker != null ||
    pending.phase != null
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
  state: ClientGameState
): string {
  if (state.viewerPlayerId && state.viewerPlayerId.length > 0) {
    return state.viewerPlayerId;
  }

  if (state.roundPhase === ROUND_PHASE_PLAYER_TURNS) {
    const revealedOtherPlayer = state.players.find(
      (player) =>
        player.id !== state.currentPlayerId &&
        (hasUnredactedPending(player) || player.hand.length > 0)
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
  readonly isSessionReady?: boolean;
}

export interface ActionDispatchDecision {
  readonly allowed: boolean;
  readonly targetEpoch: number;
}

function formatLocalSessionError(errorCode: string | undefined, fallbackMessage?: string): string {
  switch (errorCode) {
    case ERR_SESSION_SUPERSEDED:
      return "This local game session was resumed in another tab or window.";
    case ERR_LOCAL_SESSION_NOT_FOUND:
      return "Your previous local game session expired or is no longer available on the server.";
    case ERR_SERVER_AT_CAPACITY:
      return "The game server is currently at local session capacity. Please try again in a moment.";
    case ERR_PROTOCOL_MISMATCH:
      return formatOnlineError(errorCode);
    default:
      return fallbackMessage?.trim() || "The connection to your local game was lost.";
  }
}

function computeSessionReady(
  status: ConnectionStatus | null,
  awaitingSnapshot: boolean,
  localLostMessage: string | null,
  onlineTerminalError: string | null
): boolean {
  return (
    status === "connected" &&
    !awaitingSnapshot &&
    localLostMessage === null &&
    onlineTerminalError === null
  );
}

/**
 * Validate whether a UI action dispatch belongs to the live authoritative
 * snapshot and is not stale, duplicate-in-flight, blocked by a hotseat
 * privacy pass screen, or dispatched while the session is disconnected/recovering.
 */
export function evaluateActionDispatch({
  actionEpoch,
  currentEpoch,
  inFlightEpoch,
  hasPendingHotseatHandoff,
  isSessionReady = true,
}: ActionDispatchCheck): ActionDispatchDecision {
  const targetEpoch = actionEpoch ?? currentEpoch;
  if (!isSessionReady) {
    return { allowed: false, targetEpoch };
  }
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
    reconnectBaseDelayMs,
    onExitOnline,
    onExitLocal,
    onInvalidOnlineSession,
    onNonTableView,
    devEnabled = Boolean(import.meta.env.DEV),
  } = props;

  const isOnline = Boolean(onlineSession);
  const isHotseat = !isOnline && gameConfig?.launchMode === GAME_LAUNCH_MODE_HOTSEAT;

  const [state, setState] = useState<ClientGameState | null>(null);
  const [events, setEvents] = useState<readonly RustEvent[]>([]);
  const [lastEvents, setLastEvents] = useState<readonly RustEvent[]>([]);
  const [actionLog, setActionLog] = useState<ActionLogEntry[]>([]);
  const [isActionLogEnabled, setActionLogEnabled] = useState(true);
  const [legalActions, setLegalActions] = useState<LegalAction[]>([]);
  const [epoch, setEpoch] = useState(0);
  const [visiblePlayerId, setVisiblePlayerId] = useState(playerId ?? DEFAULT_PLAYER_ID);
  const [pendingHotseatUpdate, setPendingHotseatUpdate] =
    useState<GameUpdatePayload | null>(null);
  const [rustConnectionStatus, setRustConnectionStatus] = useState<ConnectionStatus | null>(null);
  const [awaitingAuthoritativeSnapshot, setAwaitingAuthoritativeSnapshot] = useState(true);
  const [localSessionLostMessage, setLocalSessionLostMessage] = useState<string | null>(null);
  const [localProtocolMismatch, setLocalProtocolMismatch] = useState(false);
  const [canRetryLocalReconnect, setCanRetryLocalReconnect] = useState(false);
  const [devFixtureError, setDevFixtureError] = useState<string | null>(null);

  // Online lobby + error state
  const [lobbyState, setLobbyState] = useState<LobbyState | null>(
    () => onlineSession?.initialLobby ?? null
  );
  const [onlinePlayerId, setOnlinePlayerId] = useState<string>(
    () => onlineSession?.playerId ?? playerId ?? DEFAULT_PLAYER_ID
  );
  const [onlineError, setOnlineError] = useState<string | null>(null);
  const [terminalError, setTerminalError] = useState<string | null>(null);
  const [lastActionError, setLastActionError] = useState<ActionErrorInfo | null>(null);

  const rustConnectionRef = useRef<RustGameConnection | null>(null);
  const actionErrorSeqRef = useRef(0);
  const isActionLogEnabledRef = useRef(isActionLogEnabled);
  const epochRef = useRef(0);
  const inFlightEpochRef = useRef<number | null>(null);
  const pendingHotseatUpdateRef = useRef<GameUpdatePayload | null>(null);
  const stateRef = useRef<ClientGameState | null>(null);
  const visiblePlayerIdRef = useRef(visiblePlayerId);
  const rustConnectionStatusRef = useRef<ConnectionStatus | null>(null);
  const awaitingAuthoritativeSnapshotRef = useRef(true);
  const localSessionLostRef = useRef<string | null>(null);
  const terminalErrorRef = useRef<string | null>(null);
  const isSessionReadyRef = useRef(false);
  const lastErrorCodeRef = useRef<string | undefined>(undefined);
  const devFixtureInFlightRef = useRef(false);
  const initialHeroSentRef = useRef(false);
  const onInvalidOnlineSessionRef = useRef(onInvalidOnlineSession);
  const defaultLocalPlayerIdRef = useRef(playerId ?? DEFAULT_PLAYER_ID);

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

  useEffect(() => {
    defaultLocalPlayerIdRef.current = playerId ?? DEFAULT_PLAYER_ID;
  }, [playerId]);

  const applyGameUpdate = useCallback(
    (update: GameUpdatePayload, replaceEvents = false) => {
      stateRef.current = update.state;
      inFlightEpochRef.current = null;
      setLastActionError(null);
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

      setLastEvents([...update.events]);
      if (replaceEvents) {
        setEvents([...update.events]);
      } else if (update.events.length > 0) {
        setEvents((prev) => [...prev, ...update.events]);
      }

      if (isActionLogEnabledRef.current && update.events.length > 0) {
        const eventEntry: ActionLogEntry = {
          id: nextLogId++,
          timestamp: new Date(),
          type: ACTION_LOG_TYPE_EVENTS,
          data: update.events,
        };
        setActionLog((prev) =>
          replaceEvents ? [eventEntry] : capActionLogEntries([...prev, eventEntry])
        );
      } else if (replaceEvents) {
        setActionLog([]);
      }

      if (import.meta.env.DEV) {
        (window as unknown as { __MAGE_KNIGHT_STATE__: ClientGameState }).
          __MAGE_KNIGHT_STATE__ = update.state;
      }
    },
    [isHotseat, isOnline]
  );

  const handleHotseatContinue = useCallback(() => {
    if (!isSessionReadyRef.current || devFixtureInFlightRef.current) return;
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
    devFixtureInFlightRef.current = false;
    rustConnectionStatusRef.current = null;
    awaitingAuthoritativeSnapshotRef.current = true;
    localSessionLostRef.current = null;
    terminalErrorRef.current = null;
    isSessionReadyRef.current = false;

    const targetUrl = onlineSession
      ? buildOnlineWsUrl(serverUrl, onlineSession.gameId, onlineSession.sessionToken)
      : serverUrl;

    const syncSessionReadiness = () => {
      isSessionReadyRef.current = computeSessionReady(
        rustConnectionStatusRef.current,
        awaitingAuthoritativeSnapshotRef.current,
        localSessionLostRef.current,
        terminalErrorRef.current
      );
    };

    const connection = new RustGameConnection({
      serverUrl: targetUrl,
      sessionMode: onlineSession ? SESSION_MODE_ONLINE : SESSION_MODE_LOCAL,
      reconnectBaseDelayMs,
      onGameUpdate: (rawState, actions, newEpoch, rawEvents, isFreshLocalGame) => {
        awaitingAuthoritativeSnapshotRef.current = false;
        localSessionLostRef.current = null;
        setAwaitingAuthoritativeSnapshot(false);
        setLocalSessionLostMessage(null);
        setCanRetryLocalReconnect(false);
        syncSessionReadiness();

        const update: GameUpdatePayload = {
          state: rawState,
          legalActions: actions,
          epoch: newEpoch,
          events: rawEvents as RustEvent[],
        };
        if (isFreshLocalGame) {
          inFlightEpochRef.current = null;
          devFixtureInFlightRef.current = false;
          setDevFixtureError(null);
          stateRef.current = null;
          pendingHotseatUpdateRef.current = null;
          setPendingHotseatUpdate(null);
          setActionLog([]);
          visiblePlayerIdRef.current = defaultLocalPlayerIdRef.current;
          setVisiblePlayerId(defaultLocalPlayerIdRef.current);
        }
        const incomingPlayerId = isHotseat
          ? resolveHotseatViewerPlayerId(rawState)
          : rawState.currentPlayerId || rawState.players[0]?.id || DEFAULT_PLAYER_ID;

        const transitioningFromSetup =
          stateRef.current?.phase === GAME_PHASE_SETUP && rawState.phase !== GAME_PHASE_SETUP;

        if (
          isHotseat &&
          !rawState.gameEnded &&
          rawState.phase !== GAME_PHASE_SETUP &&
          stateRef.current != null &&
          (transitioningFromSetup || incomingPlayerId !== visiblePlayerIdRef.current)
        ) {
          inFlightEpochRef.current = null;
          const previousPending = pendingHotseatUpdateRef.current;
          const mergedEvents =
            previousPending == null
              ? update.events
              : previousPending.epoch === update.epoch
                ? update.events.length > 0
                  ? update.events
                  : previousPending.events
                : [...previousPending.events, ...update.events];
          const nextPendingUpdate: GameUpdatePayload = {
            ...update,
            events: mergedEvents,
          };
          pendingHotseatUpdateRef.current = nextPendingUpdate;
          setPendingHotseatUpdate(nextPendingUpdate);
          return;
        }

        const carriedEvents = isFreshLocalGame
          ? []
          : (pendingHotseatUpdateRef.current?.events ?? []);
        pendingHotseatUpdateRef.current = null;
        setPendingHotseatUpdate(null);
        applyGameUpdate(
          {
            ...update,
            events:
              carriedEvents.length > 0 ? [...carriedEvents, ...update.events] : update.events,
          },
          Boolean(isFreshLocalGame)
        );

        if (import.meta.env.DEV) {
          const player = rawState.players[0];
          console.log(
            `[Rust Update] epoch=${newEpoch} phase=${rawState.phase} roundPhase=${rawState.roundPhase}`,
            `currentPlayer=${rawState.currentPlayerId}`,
            `pending=${player?.pending?.kind ?? "none"}`,
            `hand=${player?.hand.length ?? 0} cards`,
            `actions=${actions.length}`,
          );
          console.log("[Rust State]", rawState);
          console.log("[Rust LegalActions]", actions);
        }
      },
      onLocalSessionLost: (message, errorCode) => {
        inFlightEpochRef.current = null;
        devFixtureInFlightRef.current = false;
        awaitingAuthoritativeSnapshotRef.current = true;
        setAwaitingAuthoritativeSnapshot(true);
        const formatted = formatLocalSessionError(errorCode, message);
        localSessionLostRef.current = formatted;
        setLocalProtocolMismatch(errorCode === ERR_PROTOCOL_MISMATCH);
        setLocalSessionLostMessage(formatted);
        setCanRetryLocalReconnect(false);
        syncSessionReadiness();
      },
      onSessionJoined: (_gameId, joinedPlayerId, _token, lobby) => {
        setOnlinePlayerId(joinedPlayerId);
        setLobbyState(lobby);
        setOnlineError(null);

        const initialHero = onlineSession?.initialHeroSelection;
        if (initialHero && !initialHeroSentRef.current && !lobby.auctionHeroes) {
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
        actionErrorSeqRef.current += 1;
        setLastActionError({
          id: actionErrorSeqRef.current,
          message,
          errorCode,
        });
        if (onlineSession) {
          setOnlineError(formatOnlineError(errorCode, message));
        } else if (devFixtureInFlightRef.current && errorCode !== ERR_SESSION_SUPERSEDED) {
          devFixtureInFlightRef.current = false;
          setDevFixtureError(message);
        } else if (!stateRef.current || awaitingAuthoritativeSnapshotRef.current) {
          const formatted = formatLocalSessionError(errorCode, message);
          localSessionLostRef.current = formatted;
          setLocalSessionLostMessage(formatted);
          setCanRetryLocalReconnect(connection.hasResumableLocalSession());
          syncSessionReadiness();
        }
      },
      onStatusChange: (status) => {
        rustConnectionStatusRef.current = status;
        setRustConnectionStatus(status);
        if (status === "connecting") {
          localSessionLostRef.current = null;
          terminalErrorRef.current = null;
          setLocalSessionLostMessage(null);
          setLocalProtocolMismatch(false);
          setTerminalError(null);
          setCanRetryLocalReconnect(false);
          setDevFixtureError(null);
        }
        if (status !== "connected") {
          inFlightEpochRef.current = null;
          devFixtureInFlightRef.current = false;
          awaitingAuthoritativeSnapshotRef.current = true;
          setAwaitingAuthoritativeSnapshot(true);
          setCanRetryLocalReconnect(
            !onlineSession && status === "error" && connection.hasResumableLocalSession()
          );
        }
        if (status === "connected") {
          terminalErrorRef.current = null;
          setTerminalError(null);
          setCanRetryLocalReconnect(false);
          setDevFixtureError(null);
        }
        syncSessionReadiness();
      },
      onTerminalClose: (code, reason) => {
        if (!onlineSession) return;
        const lastCode = lastErrorCodeRef.current;

        if (code === WS_CLOSE_SESSION_SUPERSEDED || lastCode === ERR_SESSION_SUPERSEDED) {
          const msg = formatOnlineError(ERR_SESSION_SUPERSEDED);
          terminalErrorRef.current = msg;
          setTerminalError(msg);
          syncSessionReadiness();
          return;
        }

        if (lastCode === ERR_INVALID_SESSION) {
          clearOnlineSession(onlineSession.gameId);
          if (onInvalidOnlineSessionRef.current) {
            onInvalidOnlineSessionRef.current(onlineSession.gameId);
            return;
          }
          const msg = formatOnlineError(ERR_INVALID_SESSION);
          terminalErrorRef.current = msg;
          setTerminalError(msg);
          syncSessionReadiness();
          return;
        }

        if (lastCode === ERR_GAME_NOT_FOUND) {
          clearOnlineSession(onlineSession.gameId);
          const msg = "This game room no longer exists or has expired.";
          terminalErrorRef.current = msg;
          setTerminalError(msg);
          syncSessionReadiness();
          return;
        }

        const msg = formatOnlineError(lastCode, reason);
        terminalErrorRef.current = msg;
        setTerminalError(msg);
        syncSessionReadiness();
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
  }, [serverUrl, gameConfig, onlineSession, seed, isHotseat, reconnectBaseDelayMs, applyGameUpdate]);

  const handleRestartLocalGame = useCallback(() => {
    if (isOnline || localProtocolMismatch || !gameConfig || !rustConnectionRef.current) {
      return;
    }

    inFlightEpochRef.current = null;
    localSessionLostRef.current = null;
    awaitingAuthoritativeSnapshotRef.current = true;
    isSessionReadyRef.current = false;

    setLocalSessionLostMessage(null);
    setCanRetryLocalReconnect(false);
    setAwaitingAuthoritativeSnapshot(true);

    rustConnectionRef.current.sendNewGame(gameConfig, seed);
  }, [gameConfig, isOnline, localProtocolMismatch, seed]);

  const handleRetryLocalReconnect = useCallback(() => {
    if (isOnline || !rustConnectionRef.current) {
      return;
    }
    localSessionLostRef.current = null;
    awaitingAuthoritativeSnapshotRef.current = true;
    isSessionReadyRef.current = false;
    setLocalSessionLostMessage(null);
    setAwaitingAuthoritativeSnapshot(true);
    setCanRetryLocalReconnect(false);
    rustConnectionRef.current.retryReconnect();
  }, [isOnline]);

  const launchDevFixture = useCallback(
    (params: DevFixtureRequest): boolean => {
      if (
        !devEnabled ||
        isOnline ||
        localProtocolMismatch ||
        !gameConfig ||
        !rustConnectionRef.current
      ) {
        return false;
      }
      if (!isSessionReadyRef.current) {
        setDevFixtureError("Session is not ready to launch a fixture.");
        return false;
      }
      if (inFlightEpochRef.current !== null || devFixtureInFlightRef.current) {
        setDevFixtureError("Wait for the current action or fixture launch to finish.");
        return false;
      }
      setDevFixtureError(null);
      devFixtureInFlightRef.current = true;
      let sent = false;
      try {
        sent = rustConnectionRef.current.sendDevFixture(gameConfig, params);
      } catch {
        sent = false;
      }
      if (!sent) {
        devFixtureInFlightRef.current = false;
        setDevFixtureError("Not connected to an active local game session.");
        return false;
      }
      return true;
    },
    [devEnabled, gameConfig, isOnline, localProtocolMismatch]
  );

  const handleSelectLobbyHero = useCallback((heroId: HeroId) => {
    setOnlineError(null);
    rustConnectionRef.current?.sendSelectHero(heroId);
  }, []);

  const handleSelectLobbyTeam = useCallback((team: import("../rust").Team) => {
    setOnlineError(null);
    rustConnectionRef.current?.sendSelectTeam(team);
  }, []);

  const sendAction = useCallback((action: GameAction, actionEpoch?: number): boolean => {
    if (devFixtureInFlightRef.current) {
      return false;
    }
    const decision = evaluateActionDispatch({
      actionEpoch,
      currentEpoch: epochRef.current,
      inFlightEpoch: inFlightEpochRef.current,
      hasPendingHotseatHandoff: pendingHotseatUpdateRef.current != null,
      isSessionReady: isSessionReadyRef.current,
    });
    if (!decision.allowed) {
      return false;
    }

    if (isActionLogEnabledRef.current) {
      const actionEntry: ActionLogEntry = {
        id: nextLogId++,
        timestamp: new Date(),
        type: ACTION_LOG_TYPE_ACTION,
        data: action,
      };
      setActionLog((prev) => capActionLogEntries([...prev, actionEntry]));
    }

    if (rustConnectionRef.current) {
      inFlightEpochRef.current = decision.targetEpoch;
      if (!rustConnectionRef.current.sendAction(action, decision.targetEpoch)) {
        inFlightEpochRef.current = null;
        return false;
      }
    }
    setLastActionError(null);
    return true;
  }, []);

  const clearActionLog = useCallback(() => {
    setActionLog([]);
  }, []);

  const concedeGame = useCallback((): boolean => {
    if (
      !isSessionReadyRef.current ||
      !rustConnectionRef.current ||
      !stateRef.current?.concedeAllowed ||
      stateRef.current.gameEnded
    ) {
      return false;
    }
    // In hotseat mode, server-side view_player_idx() tracks the current interactive seat.
    // Block concede while an action or hotseat handoff is pending so the loss cannot be
    // attributed to the next player after turn/viewer transitions on the server.
    if (
      isHotseat &&
      (inFlightEpochRef.current !== null ||
        pendingHotseatUpdateRef.current !== null ||
        devFixtureInFlightRef.current)
    ) {
      return false;
    }
    return rustConnectionRef.current.sendConcede();
  }, [isHotseat]);

  const isSessionReady = computeSessionReady(
    rustConnectionStatus,
    awaitingAuthoritativeSnapshot,
    localSessionLostMessage,
    terminalError
  );

  const resolvedSeed = useMemo(
    () => deriveSeedFromEvents(events, isOnline) ?? (isOnline ? null : seed ?? null),
    [events, isOnline, seed]
  );

  const scenarioId =
    lobbyState?.scenarioId ?? onlineSession?.initialLobby?.scenarioId ?? gameConfig?.scenarioId;
  const launchMode = isOnline ? GAME_LAUNCH_MODE_ONLINE : gameConfig?.launchMode;
  const sessionMode = isOnline ? SESSION_MODE_ONLINE : SESSION_MODE_LOCAL;
  const activeLegalActions = isSessionReady ? legalActions : EMPTY_LEGAL_ACTIONS;
  const includeDevFixture = devEnabled && !isOnline;

  const value = useMemo<GameContextValue>(
    () => ({
      state,
      events,
      lastEvents,
      sendAction,
      concedeGame,
      myPlayerId,
      actionLog,
      clearActionLog,
      isActionLogEnabled,
      setActionLogEnabled,
      legalActions: activeLegalActions,
      epoch,
      sessionMode,
      connectionStatus: rustConnectionStatus,
      scenarioId,
      launchMode,
      seed: resolvedSeed,
      ...(includeDevFixture ? { launchDevFixture, devFixtureError } : {}),
      lastActionError,
    }),
    [
      state,
      events,
      lastEvents,
      sendAction,
      concedeGame,
      myPlayerId,
      actionLog,
      clearActionLog,
      isActionLogEnabled,
      setActionLogEnabled,
      activeLegalActions,
      epoch,
      sessionMode,
      rustConnectionStatus,
      scenarioId,
      launchMode,
      resolvedSeed,
      includeDevFixture,
      launchDevFixture,
      devFixtureError,
      lastActionError,
    ]
  );

  const pendingHotseatPlayerId = pendingHotseatUpdate
    ? resolveHotseatViewerPlayerId(pendingHotseatUpdate.state)
    : null;
  const pendingPlayer = pendingHotseatPlayerId
    ? pendingHotseatUpdate?.state.players.find(
        (candidate) => candidate.id === pendingHotseatPlayerId
      )
    : undefined;

  const isShowingNonTableScreen =
    (isOnline && Boolean(terminalError)) ||
    (!state && !isOnline && Boolean(localSessionLostMessage)) ||
    (isOnline && !state && lobbyState?.status === LOBBY_STATUS_LOBBY) ||
    (!state && rustConnectionStatus === "error");

  useEffect(() => {
    if (isShowingNonTableScreen) {
      onNonTableView?.();
    }
  }, [isShowingNonTableScreen, onNonTableView]);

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

  // Local session lost (or rejected before first snapshot)
  if (!state && !isOnline && localSessionLostMessage) {
    return (
      <div className="loading-screen error" data-testid="session-lost-overlay">
        <p>Session Lost</p>
        <p className="error-message">{localSessionLostMessage}</p>
        <div className="online-reconnect-overlay__actions">
          {canRetryLocalReconnect && (
            <button
              type="button"
              className="setup-button setup-button--primary"
              data-testid="retry-local-reconnect-button"
              onClick={handleRetryLocalReconnect}
            >
              Retry Connection
            </button>
          )}
          {!localProtocolMismatch && gameConfig && (
            <button
              type="button"
              className={
                canRetryLocalReconnect
                  ? "setup-button setup-button--ghost"
                  : "setup-button setup-button--primary"
              }
              data-testid="restart-local-game-button"
              onClick={handleRestartLocalGame}
            >
              Start New Game
            </button>
          )}
          {onExitLocal && (
            <button
              type="button"
              className="setup-button setup-button--ghost"
              data-testid="return-to-menu-button"
              onClick={onExitLocal}
            >
              Return to Main Menu
            </button>
          )}
        </div>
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
        onSelectTeam={handleSelectLobbyTeam}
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
        <div className="online-reconnect-overlay__actions">
          {!isOnline && canRetryLocalReconnect && (
            <button
              type="button"
              className="setup-button setup-button--primary"
              data-testid="retry-local-reconnect-button"
              onClick={handleRetryLocalReconnect}
            >
              Retry Connection
            </button>
          )}
          {!localProtocolMismatch && !isOnline && gameConfig && (
            <button
              type="button"
              className={
                canRetryLocalReconnect
                  ? "setup-button setup-button--ghost"
                  : "setup-button setup-button--primary"
              }
              data-testid="restart-local-game-button"
              onClick={handleRestartLocalGame}
            >
              Start New Game
            </button>
          )}
          {isOnline && onExitOnline && (
            <button
              type="button"
              className="setup-button setup-button--ghost"
              onClick={onExitOnline}
            >
              Return to Main Menu
            </button>
          )}
          {!isOnline && onExitLocal && (
            <button
              type="button"
              className="setup-button setup-button--ghost"
              data-testid="return-to-menu-button"
              onClick={onExitLocal}
            >
              Return to Main Menu
            </button>
          )}
        </div>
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

  const showReconnectingOverlay =
    (isOnline &&
      (rustConnectionStatus === "reconnecting" ||
        (rustConnectionStatus === "connected" && awaitingAuthoritativeSnapshot))) ||
    (!isOnline &&
      localSessionLostMessage === null &&
      (rustConnectionStatus === "reconnecting" ||
        rustConnectionStatus === "connecting" ||
        (rustConnectionStatus === "connected" && awaitingAuthoritativeSnapshot)));

  return (
    <GameContext.Provider value={value}>
      {children}
      {pendingHotseatUpdate && pendingHotseatPlayerId && (
        <HotseatPassScreen
          hero={pendingPlayer?.hero}
          onContinue={handleHotseatContinue}
        />
      )}
      {showReconnectingOverlay && (
        <div
          className="online-reconnect-overlay"
          data-testid="session-reconnecting-overlay"
          role="status"
          aria-live="polite"
        >
          <div className="online-reconnect-overlay__card">
            <p>
              {rustConnectionStatus === "connected"
                ? isOnline
                  ? "Syncing game state..."
                  : "Restoring game session..."
                : "Reconnecting to game server..."}
            </p>
          </div>
        </div>
      )}
      {!isOnline && localSessionLostMessage !== null && (
        <div
          className="online-reconnect-overlay"
          data-testid="session-lost-overlay"
          role="alert"
        >
          <div className="online-reconnect-overlay__card">
            <p>{canRetryLocalReconnect ? "Could Not Start New Game" : "Session Lost"}</p>
            <p className="error-message">{localSessionLostMessage}</p>
            <div className="online-reconnect-overlay__actions">
              {canRetryLocalReconnect && (
                <button
                  type="button"
                  className="setup-button setup-button--primary"
                  data-testid="retry-local-reconnect-button"
                  onClick={handleRetryLocalReconnect}
                >
                  Retry Connection
                </button>
              )}
              {!localProtocolMismatch && gameConfig && (
                <button
                  type="button"
                  className={
                    canRetryLocalReconnect
                      ? "setup-button setup-button--ghost"
                      : "setup-button setup-button--primary"
                  }
                  data-testid="restart-local-game-button"
                  onClick={handleRestartLocalGame}
                >
                  Start New Game
                </button>
              )}
              {onExitLocal && (
                <button
                  type="button"
                  className="setup-button setup-button--ghost"
                  data-testid="return-to-menu-button"
                  onClick={onExitLocal}
                >
                  Return to Main Menu
                </button>
              )}
            </div>
          </div>
        </div>
      )}
      {!isOnline && localSessionLostMessage === null && rustConnectionStatus === "error" && (
        <div
          className="online-reconnect-overlay"
          data-testid="session-lost-overlay"
          role="alert"
        >
          <div className="online-reconnect-overlay__card">
            <p>Connection Lost</p>
            <p className="error-message">Unable to reconnect to the game server.</p>
            <div className="online-reconnect-overlay__actions">
              {canRetryLocalReconnect && (
                <button
                  type="button"
                  className="setup-button setup-button--primary"
                  data-testid="retry-local-reconnect-button"
                  onClick={handleRetryLocalReconnect}
                >
                  Retry Connection
                </button>
              )}
              {!localProtocolMismatch && gameConfig && (
                <button
                  type="button"
                  className={
                    canRetryLocalReconnect
                      ? "setup-button setup-button--ghost"
                      : "setup-button setup-button--primary"
                  }
                  data-testid="restart-local-game-button"
                  onClick={handleRestartLocalGame}
                >
                  Start New Game
                </button>
              )}
              {onExitLocal && (
                <button
                  type="button"
                  className="setup-button setup-button--ghost"
                  data-testid="return-to-menu-button"
                  onClick={onExitLocal}
                >
                  Return to Main Menu
                </button>
              )}
            </div>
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
    </GameContext.Provider>
  );
}
