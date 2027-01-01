import { lazy, Suspense, useState, useCallback, useEffect, useRef } from "react";
import { ChunkErrorBoundary } from "./components/ChunkErrorBoundary";
import { GameProvider, type OnlineSessionParams } from "./contexts/GameProvider";
import { MainMenu } from "./components/Setup/MainMenu";
import { MenuScene, type SetupViewDir } from "./components/Setup/MenuScene";
import {
  CURTAIN_MODE_LAUNCH,
  CURTAIN_MODE_RETURN,
  LaunchCurtain,
  type LaunchCurtainMode,
} from "./components/Setup/LaunchCurtain";
import {
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SETUP_MODE_CREATE_ONLINE,
  SETUP_MODE_LOCAL,
} from "./components/Setup/setupModes";
import type { CreateOnlineRoomParams } from "./components/Setup/SetupScreen";
import { playSound } from "./utils/audioManager";
import {
  LOBBY_STATUS_LOBBY,
  OnlineRoomApiError,
  buildGamePath,
  buildRootPath,
  clearOnlineSession,
  createOnlineRoom,
  extractGameIdFromPath,
  formatOnlineError,
  loadOnlineSession,
  saveOnlineSession,
  toWireDayNightSequence,
} from "./rust";
import { getRuntimeRustServerUrl } from "./runtime/rustServerUrl";
import {
  hasAnyFriendlyVariant,
  normalizeCompetitiveVariants,
  RAMPAGE_VARIANT_NONE,
  type GameConfig,
} from "@mage-knight/shared";

const MODE_PARAM = "mode" as const;
const PLAYER_ID_PARAM = "playerId" as const;
const MODE_REPLAY = "replay" as const;
const HERO_PARAM = "hero" as const;
const SEED_PARAM = "seed" as const;

interface RuntimeRustConfig {
  serverUrl: string;
  hero: string;
  seed?: number;
  playerId?: string;
}

type AppView =
  | { readonly kind: "menu" }
  | { readonly kind: "solo" }
  | { readonly kind: "hotseat" }
  | { readonly kind: "create" }
  | { readonly kind: "join"; readonly initialGameId?: string; readonly initialError?: string | null }
  | { readonly kind: "local_game"; readonly config: GameConfig }
  | { readonly kind: "online_game"; readonly session: OnlineSessionParams };

function isReplayModeRequested(): boolean {
  const urlParams = new URLSearchParams(window.location.search);
  return urlParams.get(MODE_PARAM) === MODE_REPLAY;
}

function getRuntimeRustConfig(): RuntimeRustConfig {
  const urlParams = new URLSearchParams(window.location.search);

  const hero = urlParams.get(HERO_PARAM) ?? "arythea";
  const serverUrl = getRuntimeRustServerUrl(urlParams);
  const playerId = urlParams.get(PLAYER_ID_PARAM) ?? undefined;
  const seedParam = urlParams.get(SEED_PARAM);
  const seed = seedParam ? parseInt(seedParam, 10) : undefined;

  return {
    serverUrl,
    hero,
    seed: seed && !isNaN(seed) ? seed : undefined,
    playerId,
  };
}

import {
  MENU_HISTORY_STATE_KEY,
  pushMenuViewHistory,
  resolveViewKindFromHistoryState,
} from "./components/Setup/menuHistory";

function resolveViewFromLocation(): AppView {
  const routeGameId = extractGameIdFromPath(window.location.pathname);
  if (routeGameId) {
    const saved = loadOnlineSession(routeGameId);
    if (saved) {
      return {
        kind: "online_game",
        session: {
          gameId: saved.gameId,
          playerId: saved.playerId,
          sessionToken: saved.sessionToken,
        },
      };
    }
    return { kind: "join", initialGameId: routeGameId };
  }
  const historyView = resolveViewKindFromHistoryState(window.history.state);
  if (historyView !== "menu") {
    return { kind: historyView };
  }
  return { kind: "menu" };
}

const RUNTIME_RUST_CONFIG = getRuntimeRustConfig();

const loadSetupScreen = () =>
  import("./components/Setup/SetupScreen").then((m) => ({ default: m.SetupScreen }));
const LazySetupScreen = lazy(loadSetupScreen);
const loadJoinGame = () =>
  import("./components/Setup/JoinGame").then((m) => ({ default: m.JoinGame }));
const LazyJoinGame = lazy(loadJoinGame);
const loadGameShell = () => import("./components/GameShell");
const LazyGameShell = lazy(loadGameShell);
const LazyReplayModeShell = lazy(() => import("./components/Replay/ReplayModeShell"));

const prefetchSetupScreen = () => {
  void loadSetupScreen().catch(() => {});
};

const prefetchJoinGame = () => {
  void loadJoinGame().catch(() => {});
};

export function App() {
  const [view, setView] = useState<AppView>(() => resolveViewFromLocation());
  const [isCreatingRoom, setIsCreatingRoom] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [viewDir, setViewDir] = useState<SetupViewDir | undefined>(undefined);
  const [hasSwitchedMenuPanel, setHasSwitchedMenuPanel] = useState(false);
  const [joinMenuTitle, setJoinMenuTitle] = useState("Join Game");
  const [isJoinFullScreen, setIsJoinFullScreen] = useState(false);
  const [curtain, setCurtain] = useState<{
    readonly id: number;
    readonly mode: LaunchCurtainMode;
    readonly isReady: boolean;
  } | null>(null);
  const curtainSeqRef = useRef(0);
  const onlineOpEpochRef = useRef(0);

  // Replay mode state
  const [isReplayMode, setIsReplayMode] = useState<boolean>(() => isReplayModeRequested());

  const openLaunchCurtain = useCallback(() => {
    curtainSeqRef.current += 1;
    setCurtain({ id: curtainSeqRef.current, mode: CURTAIN_MODE_LAUNCH, isReady: false });
  }, []);

  const openReturnCurtain = useCallback(() => {
    curtainSeqRef.current += 1;
    setCurtain({ id: curtainSeqRef.current, mode: CURTAIN_MODE_RETURN, isReady: true });
  }, []);

  const handleTableReady = useCallback(() => {
    setCurtain((prev) =>
      prev && prev.mode === CURTAIN_MODE_LAUNCH && !prev.isReady
        ? { ...prev, isReady: true }
        : prev,
    );
  }, []);

  const handleCurtainExited = useCallback(() => {
    setCurtain(null);
  }, []);

  // Prefetch the PixiJS tabletop GameShell chunk as soon as the user enters Setup/Join
  // so clicking "March out" transitions immediately with zero chunk-load delay or flicker.
  // On the landing Menu, politely prefetch SetupScreen during idle time so clicking Solo/Hotseat
  // is instant while keeping the initial entry bundle lean.
  useEffect(() => {
    if (isReplayMode) return;
    if (view.kind !== "menu") {
      void loadGameShell().catch(() => {});
      return;
    }
    if (typeof window === "undefined") return;
    if (typeof window.requestIdleCallback === "function") {
      const id = window.requestIdleCallback(prefetchSetupScreen, { timeout: 1500 });
      return () => window.cancelIdleCallback(id);
    }
    const timer = window.setTimeout(prefetchSetupScreen, 800);
    return () => window.clearTimeout(timer);
  }, [view.kind, isReplayMode]);

  useEffect(() => {
    const handlePopState = () => {
      onlineOpEpochRef.current += 1;
      setIsCreatingRoom(false);
      setCreateError(null);
      setCurtain(null);
      setIsJoinFullScreen(false);
      setJoinMenuTitle("Join Game");
      setViewDir(undefined);
      setIsReplayMode(isReplayModeRequested());
      setView(resolveViewFromLocation());
    };
    window.addEventListener("popstate", handlePopState);
    return () => window.removeEventListener("popstate", handlePopState);
  }, []);

  const handleExitReplay = useCallback(() => {
    playSound("uiClick");
    window.history.pushState(null, "", buildRootPath(window.location.search));
    setIsReplayMode(false);
    setViewDir(undefined);
    setView({ kind: "menu" });
  }, []);

  const navigateToMenu = useCallback(() => {
    playSound("uiClick");
    onlineOpEpochRef.current += 1;
    setIsCreatingRoom(false);
    setCreateError(null);
    if (extractGameIdFromPath(window.location.pathname)) {
      window.history.pushState(
        { [MENU_HISTORY_STATE_KEY]: "menu" },
        "",
        buildRootPath(window.location.search),
      );
    } else {
      pushMenuViewHistory("menu");
    }
    const isLeavingGame = view.kind === "local_game" || view.kind === "online_game";
    const isLeavingSetup =
      view.kind === "solo" || view.kind === "hotseat" || view.kind === "create";
    if (view.kind === "join") {
      setHasSwitchedMenuPanel(true);
      setViewDir(undefined);
    } else if (isLeavingSetup) {
      setHasSwitchedMenuPanel(false);
      setViewDir("out");
    } else {
      setHasSwitchedMenuPanel(false);
      setViewDir(undefined);
    }
    setIsJoinFullScreen(false);
    setJoinMenuTitle("Join Game");
    if (isLeavingGame) {
      openReturnCurtain();
    } else {
      setCurtain(null);
    }
    setView({ kind: "menu" });
  }, [openReturnCurtain, view.kind]);

  const handleLocalSetupComplete = useCallback(
    (config: GameConfig) => {
      playSound("marchLaunch");
      openLaunchCurtain();
      setView({ kind: "local_game", config });
    },
    [openLaunchCurtain],
  );

  const dismissLaunchCurtain = useCallback(() => {
    setCurtain((prev) => (prev?.mode === CURTAIN_MODE_LAUNCH ? null : prev));
  }, []);

  const handleCreateOnlineRoom = useCallback(async (params: CreateOnlineRoomParams) => {
    const opEpoch = ++onlineOpEpochRef.current;
    setIsCreatingRoom(true);
    setCreateError(null);
    try {
      const dayNightSequence = toWireDayNightSequence(params.dayNightSequence);
      const resp = await createOnlineRoom(RUNTIME_RUST_CONFIG.serverUrl, {
        playerCount: params.playerCount,
        scenarioId: params.scenarioId,
        seed: RUNTIME_RUST_CONFIG.seed,
        ...(params.heroId ? { heroId: params.heroId } : {}),
        ...(params.auctionHeroes ? { auctionHeroes: true } : {}),
        ...(dayNightSequence ? { dayNightSequence } : {}),
        ...(params.balancedDevelopment ? { balancedDevelopment: true } : {}),
        ...(params.randomCities ? { randomCities: true } : {}),
        ...(params.randomTileOrientation ? { randomTileOrientation: true } : {}),
        ...(params.ambushVariant ? { ambushVariant: true } : {}),
        ...(params.pursuitVariant ? { pursuitVariant: true } : {}),
        ...(params.actionUpgrades ? { actionUpgrades: true } : {}),
        ...(params.interactiveCombatEnabled ? { interactiveCombatEnabled: true } : {}),
        ...(params.rampageVariant && params.rampageVariant !== RAMPAGE_VARIANT_NONE
          ? { rampageVariant: params.rampageVariant }
          : {}),
        ...(params.draftAtStart ? { draftAtStart: true } : {}),
        ...(params.volkareCampTile && params.volkareCampTile !== "excluded"
          ? { volkareCampTile: params.volkareCampTile }
          : {}),
        ...(params.randomizeTeams ? { randomizeTeams: true } : {}),
        ...(params.cityLevel !== undefined ? { cityLevel: params.cityLevel } : {}),
        ...(params.startingLevel !== undefined ? { startingLevel: params.startingLevel } : {}),
        ...(params.startingLevel !== undefined && params.higherLevelInfluencePerLevel !== undefined
          ? { higherLevelInfluencePerLevel: params.higherLevelInfluencePerLevel }
          : {}),
        ...(params.volkareCombatLevel !== undefined
          ? { volkareCombatLevel: params.volkareCombatLevel }
          : {}),
        ...(params.volkareRaceLevel !== undefined
          ? { volkareRaceLevel: params.volkareRaceLevel }
          : {}),
        ...(normalizeCompetitiveVariants(params.variants)
          ? { variants: normalizeCompetitiveVariants(params.variants) }
          : {}),
        ...(hasAnyFriendlyVariant(params.friendlyVariants)
          ? { friendlyVariants: params.friendlyVariants }
          : {}),
        ...(params.megapolis ? { megapolis: params.megapolis } : {}),
        ...(params.customMap ? { customMap: params.customMap } : {}),
      });
      if (opEpoch !== onlineOpEpochRef.current) return;
      saveOnlineSession({
        gameId: resp.gameId,
        playerId: resp.playerId,
        sessionToken: resp.sessionToken,
      });
      window.history.pushState(null, "", buildGamePath(resp.gameId, window.location.search));
      if (resp.lobby.status !== LOBBY_STATUS_LOBBY) {
        playSound("marchLaunch");
        openLaunchCurtain();
      } else {
        playSound("pageTurn");
      }
      setView({
        kind: "online_game",
        session: {
          gameId: resp.gameId,
          playerId: resp.playerId,
          sessionToken: resp.sessionToken,
          initialLobby: resp.lobby,
        },
      });
    } catch (err) {
      if (opEpoch !== onlineOpEpochRef.current) return;
      if (err instanceof OnlineRoomApiError) {
        setCreateError(err.message);
      } else {
        setCreateError(formatOnlineError(undefined));
      }
    } finally {
      if (opEpoch === onlineOpEpochRef.current) {
        setIsCreatingRoom(false);
      }
    }
  }, [openLaunchCurtain]);

  const handleJoinedOnline = useCallback((session: OnlineSessionParams) => {
    saveOnlineSession({
      gameId: session.gameId,
      playerId: session.playerId,
      sessionToken: session.sessionToken,
    });
    const currentRouteId = extractGameIdFromPath(window.location.pathname);
    if (currentRouteId !== session.gameId.toUpperCase()) {
      window.history.pushState(null, "", buildGamePath(session.gameId, window.location.search));
    }
    setIsJoinFullScreen(false);
    if (session.initialLobby?.status !== LOBBY_STATUS_LOBBY) {
      playSound("marchLaunch");
      openLaunchCurtain();
    } else {
      playSound("pageTurn");
    }
    setView({ kind: "online_game", session });
  }, [openLaunchCurtain]);

  const handleExitOnline = useCallback(() => {
    playSound("uiClick");
    if (view.kind === "online_game") {
      clearOnlineSession(view.session.gameId);
    }
    window.history.pushState(null, "", buildRootPath(window.location.search));
    setIsJoinFullScreen(false);
    setHasSwitchedMenuPanel(false);
    setViewDir(undefined);
    openReturnCurtain();
    setView({ kind: "menu" });
  }, [openReturnCurtain, view]);

  const handleInvalidOnlineSession = useCallback((gameId: string) => {
    clearOnlineSession(gameId);
    setCurtain(null);
    setIsJoinFullScreen(false);
    setJoinMenuTitle("Join Game");
    setHasSwitchedMenuPanel(false);
    setViewDir(undefined);
    setView({
      kind: "join",
      initialGameId: gameId,
      initialError:
        "Your previous session expired. Pick an open seat to rejoin if the lobby is still open.",
    });
  }, []);

  const curtainNode = curtain ? (
    <LaunchCurtain
      key={curtain.id}
      mode={curtain.mode}
      isReady={curtain.isReady}
      onExited={handleCurtainExited}
    />
  ) : null;

  // Replay mode: lazy-load artifact picker and playback shell on demand
  if (isReplayMode) {
    return (
      <>
        <ChunkErrorBoundary surfaceLabel="replay viewer" onReturnToMenu={handleExitReplay}>
          <Suspense fallback={<div className="loading">Loading replay viewer...</div>}>
            <LazyReplayModeShell onExitReplay={handleExitReplay} />
          </Suspense>
        </ChunkErrorBoundary>
        {curtainNode}
      </>
    );
  }

  // Keep a single MenuScene mounted across menu ↔ join so the citadel vista stays anchored.
  if (view.kind === "menu" || view.kind === "join") {
    const isJoin = view.kind === "join";
    return (
      <>
        <div className="app">
          <MenuScene
            title={isJoin ? joinMenuTitle : "Mage Knight"}
            panelKey={view.kind}
            viewDir={viewDir}
            isFullScreen={isJoin && isJoinFullScreen}
            animatePanelSwap={hasSwitchedMenuPanel}
          >
            {isJoin ? (
              <ChunkErrorBoundary surfaceLabel="join game" onReturnToMenu={navigateToMenu}>
                <Suspense fallback={<div className="loading">Loading room lookup...</div>}>
                  <LazyJoinGame
                    key={view.initialGameId ?? "manual"}
                    embedded
                    serverUrl={RUNTIME_RUST_CONFIG.serverUrl}
                    initialGameId={view.initialGameId}
                    initialError={view.initialError}
                    onJoined={handleJoinedOnline}
                    onBackToMenu={navigateToMenu}
                    onMenuTitleChange={setJoinMenuTitle}
                    onSceneFullScreenChange={setIsJoinFullScreen}
                  />
                </Suspense>
              </ChunkErrorBoundary>
            ) : (
              <MainMenu
                embedded
                onSelectSolo={() => {
                  pushMenuViewHistory("solo");
                  setViewDir("in");
                  setView({ kind: "solo" });
                }}
                onSelectCreate={() => {
                  setCreateError(null);
                  pushMenuViewHistory("create");
                  setViewDir("in");
                  setView({ kind: "create" });
                }}
                onSelectJoin={() => {
                  pushMenuViewHistory("join");
                  setHasSwitchedMenuPanel(true);
                  setViewDir(undefined);
                  setJoinMenuTitle("Join Game");
                  setIsJoinFullScreen(false);
                  setView({ kind: "join" });
                }}
                onSelectHotseat={() => {
                  pushMenuViewHistory("hotseat");
                  setViewDir("in");
                  setView({ kind: "hotseat" });
                }}
                onPrefetchSetup={prefetchSetupScreen}
                onPrefetchJoin={prefetchJoinGame}
              />
            )}
          </MenuScene>
        </div>
        {curtainNode}
      </>
    );
  }

  if (view.kind === "solo") {
    return (
      <>
        <div className="app">
          <ChunkErrorBoundary surfaceLabel="game setup" onReturnToMenu={navigateToMenu}>
            <Suspense fallback={<div className="loading">Preparing adventure...</div>}>
              <LazySetupScreen
                mode={SETUP_MODE_LOCAL}
                scenarioFilter={SETUP_FILTER_SOLO}
                viewDir={viewDir}
                onBackToMenu={navigateToMenu}
                onComplete={handleLocalSetupComplete}
              />
            </Suspense>
          </ChunkErrorBoundary>
        </div>
        {curtainNode}
      </>
    );
  }

  if (view.kind === "hotseat") {
    return (
      <>
        <div className="app">
          <ChunkErrorBoundary surfaceLabel="game setup" onReturnToMenu={navigateToMenu}>
            <Suspense fallback={<div className="loading">Preparing adventure...</div>}>
              <LazySetupScreen
                mode={SETUP_MODE_LOCAL}
                scenarioFilter={SETUP_FILTER_HOTSEAT}
                viewDir={viewDir}
                onBackToMenu={navigateToMenu}
                onComplete={handleLocalSetupComplete}
              />
            </Suspense>
          </ChunkErrorBoundary>
        </div>
        {curtainNode}
      </>
    );
  }

  if (view.kind === "create") {
    return (
      <>
        <div className="app">
          <ChunkErrorBoundary surfaceLabel="online room setup" onReturnToMenu={navigateToMenu}>
            <Suspense fallback={<div className="loading">Preparing room setup...</div>}>
              <LazySetupScreen
                mode={SETUP_MODE_CREATE_ONLINE}
                viewDir={viewDir}
                onBackToMenu={navigateToMenu}
                onCreateOnlineRoom={handleCreateOnlineRoom}
                isCreatingRoom={isCreatingRoom}
                createError={createError}
              />
            </Suspense>
          </ChunkErrorBoundary>
        </div>
        {curtainNode}
      </>
    );
  }

  if (view.kind === "online_game") {
    return (
      <>
        <GameProvider
          key={`${view.session.gameId}:${view.session.sessionToken}`}
          serverUrl={RUNTIME_RUST_CONFIG.serverUrl}
          onlineSession={view.session}
          onExitOnline={handleExitOnline}
          onInvalidOnlineSession={handleInvalidOnlineSession}
          onNonTableView={dismissLaunchCurtain}
        >
          <ChunkErrorBoundary surfaceLabel="game table" onReturnToMenu={handleExitOnline} onError={dismissLaunchCurtain}>
            <Suspense fallback={<div className="loading">Loading game table...</div>}>
              <LazyGameShell
                onReturnToMenu={handleExitOnline}
                onReady={handleTableReady}
                suppressLoadingOverlay={curtain?.mode === CURTAIN_MODE_LAUNCH}
              />
            </Suspense>
          </ChunkErrorBoundary>
        </GameProvider>
        {curtainNode}
      </>
    );
  }

  // Local Solo / Hotseat: connect to Rust mk-server
  return (
    <>
      <GameProvider
        serverUrl={RUNTIME_RUST_CONFIG.serverUrl}
        gameConfig={view.config}
        seed={RUNTIME_RUST_CONFIG.seed}
        playerId={RUNTIME_RUST_CONFIG.playerId}
        onExitLocal={navigateToMenu}
        onNonTableView={dismissLaunchCurtain}
      >
        <ChunkErrorBoundary surfaceLabel="game table" onReturnToMenu={navigateToMenu} onError={dismissLaunchCurtain}>
          <Suspense fallback={<div className="loading">Loading game table...</div>}>
            <LazyGameShell
              onReturnToMenu={navigateToMenu}
              onReady={handleTableReady}
              suppressLoadingOverlay={curtain?.mode === CURTAIN_MODE_LAUNCH}
            />
          </Suspense>
        </ChunkErrorBoundary>
      </GameProvider>
      {curtainNode}
    </>
  );
}
