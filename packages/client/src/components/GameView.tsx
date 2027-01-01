import { lazy, memo, Suspense, useState, useCallback, useEffect, useMemo, useRef, useSyncExternalStore, type ReactNode, type Ref } from "react";
import { Assets } from "pixi.js";
import { GAME_PHASE_SETUP } from "@mage-knight/shared";
import { UI_ART } from "../assets/ui";
import {
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  ACTION_RESOLVE_VOLKARE_ATTACK,
  SESSION_MODE_REPLAY,
} from "../rust/types";
import { isAtlasLoaded, subscribeAtlasLoaded } from "../utils/cardAtlas";
import { useGame } from "../hooks/useGame";
import { useIsMyTurn } from "../hooks/useIsMyTurn";
import { useMyPlayer } from "../hooks/useMyPlayer";
import { useCinematic } from "../contexts/CinematicContext";
import { useIsOverlayActive, useRegisterOverlay } from "../contexts/OverlayContext";
import { ChunkErrorBoundary } from "./ChunkErrorBoundary";
import { UnifiedCardMenu } from "./CardInteraction";
import {
  resolveSpectatorContext,
  SPECTATOR_VIEW_MY_HAND,
  SPECTATOR_VIEW_WATCHING,
  WaitingOverlay,
  type SpectatorViewMode,
} from "./WaitingOverlay";
import { PixiHexGrid } from "./GameBoard/PixiHexGrid";
import { ManaSourceOverlay } from "./GameBoard/ManaSourceOverlay";
import { RoundBoard } from "./RoundBoard";
import { TurnActions } from "./TurnActions";
import { PlayerHand } from "./Hand/PlayerHand";
import { ChoiceSelection } from "./Overlays/ChoiceSelection";
import { RewardSelection } from "./Overlays/RewardSelection";
import { ManaStealDecision } from "./Overlays/ManaStealDecision";
import { RethinkDecision } from "./Overlays/RethinkDecision";
import { MidnightMeditationDecision } from "./Overlays/MidnightMeditationDecision";
import { PreparationDecision } from "./Overlays/PreparationDecision";
import { SparingPowerDecision } from "./Overlays/SparingPowerDecision";
import { LongNightDecision } from "./Overlays/LongNightDecision";
import { ManaSearchReroll } from "./Overlays/ManaSearchReroll";
import { GladeWoundDecision } from "./Overlays/GladeWoundDecision";
import { PityWoundDecision } from "./Overlays/PityWoundDecision";
import { BannerProtectionDecision } from "./Overlays/BannerProtectionDecision";
import { ControlOverOffersDecision } from "./Overlays/ControlOverOffersDecision";
import { TrainingDecision } from "./Overlays/TrainingDecision";
import { BookOfWisdomDecision } from "./Overlays/BookOfWisdomDecision";
import { TomeOfAllSpellsDecision } from "./Overlays/TomeOfAllSpellsDecision";
import { CircletOfProficiencyDecision } from "./Overlays/CircletOfProficiencyDecision";
import { CrystalJoyReclaimDecision } from "./Overlays/CrystalJoyReclaimDecision";
import { MeditationDecision } from "./Overlays/MeditationDecision";
import { RestCompletionOverlay } from "./Overlays/RestCompletionOverlay";
import { DiscardCardsForAttackDecision } from "./Overlays/DiscardCardsForAttackDecision";
import { FreeExploreOverlay } from "./Overlays/FreeExploreOverlay";
import { HexCostReductionOverlay } from "./Overlays/HexCostReductionOverlay";
import { PursuitMoveChoiceOverlay } from "./Overlays/PursuitMoveChoiceOverlay";
import { RampagingChallengeOverlay } from "./Overlays/RampagingChallengeOverlay";
import { MazePathOverlay } from "./Overlays/MazePathOverlay";
import { TerrainCostReductionOverlay } from "./Overlays/TerrainCostReductionOverlay";
import { PlunderDecisionOverlay } from "./Overlays/PlunderDecisionOverlay";
import { GhostlyAttackOverlay } from "./Overlays/GhostlyAttackOverlay";
import { VolkareAttackOverlay } from "./Overlays/VolkareAttackOverlay";
import { VolkareCoopOverlay } from "./Overlays/VolkareCoopOverlay";
import { HandCardQuestion } from "./Overlays/HandCardQuestion";
import { SpokenQuestionOverlay } from "./Overlays/SpokenQuestionOverlay";
import { LevelUpRewardSelection } from "./Overlays/LevelUpRewardSelection";
import { DraftAtStartOverlay } from "./Overlays/DraftAtStartOverlay";
import { HigherLevelDraftOverlay } from "./Overlays/HigherLevelDraftOverlay";
import { ActionUpgradesOverlay } from "./Overlays/ActionUpgradesOverlay";
import { HealingAllocationOverlay } from "./Overlays/HealingAllocationOverlay";
import { CooperativeAssaultOverlay } from "./Overlays/CooperativeAssaultOverlay";
import { PvpInitiationPrompt } from "./Pvp/PvpInitiationPrompt";
import { extractPvpAttendanceActions } from "../rust/legalActionUtils";
import {
  DECISION_MANA_STEAL,
  DECISION_PREPARATION,
  findTacticDecision,
  PENDING_KIND_RETHINK,
  PENDING_KIND_TACTIC_DECISION,
} from "./Overlays/tacticDecision";
import { PENDING_KIND_PLUNDER, PVP_PHASE_DEFENDER_ATTENDANCE } from "../rust/types";
import { isUnitRewardActive, OFFER_PANE_UNITS, OfferView, type OfferPane } from "./OfferView";
import { buildSiteParleyModel, SiteParleyBar, SiteParleyTray } from "./SiteParley";
import { ActivityFeed } from "./ActivityFeed/ActivityFeed";
import {
  COMBAT_EXIT_MODE_DISSOLVE,
  COMBAT_EXIT_MODE_VICTORY,
  CombatExitOverlay,
  type CombatExitMode,
} from "./Combat/CombatExitOverlay";
import {
  DEV_COMBAT_TRANSITION_VICTORY_EXIT,
  didArriveViaUndo,
  subscribeDevCombatTransitionPreview,
} from "./Combat/combatTransitions";
import { playSound } from "../utils/audioManager";

const loadCombatStage = () => import("./Combat/CombatStage");
const LazyCombatStage = lazy(loadCombatStage);
const LazyGameOverOverlay = lazy(() =>
  import("./Overlays/GameOverOverlay").then((m) => ({ default: m.GameOverOverlay })),
);
const LazyHeroAuctionView = lazy(() =>
  import("./Setup/HeroAuctionView").then((m) => ({ default: m.HeroAuctionView })),
);
const loadPvpCombatOverlays = () => import("./Pvp/PvpCombatOverlays");
const LazyPvpCombatOverlays = lazy(loadPvpCombatOverlays);
const LazyReplayHudOverlays = lazy(() => import("./Replay/ReplayHudOverlays"));

/** Read by the night palette in styles/index.css. */
const TIME_OF_DAY_ATTRIBUTE = "data-time-of-day";

export interface GameViewProps {
  readonly onReturnToMenu?: () => void;
  readonly onReady?: () => void;
  readonly suppressLoadingOverlay?: boolean;
  readonly debugToggleRef?: Ref<HTMLDivElement>;
}

/**
 * Isolated surface shell owning `useIsOverlayActive()` so opening/closing modal overlays
 * (`CardStage`, `OfferView`, `EnemyDetailPanel`, `SitePanel`) toggles `.app--overlay-active`
 * without re-rendering `GameView` and its 30+ child components.
 */
const AppSurfaceShell = memo(function AppSurfaceShell({
  isCombat,
  isInCinematic,
  children,
}: {
  readonly isCombat: boolean;
  readonly isInCinematic: boolean;
  readonly children: ReactNode;
}) {
  const isOverlayActive = useIsOverlayActive();
  const className = [
    "app",
    isCombat && "app--combat",
    isInCinematic && "app--cinematic",
    isOverlayActive && "app--overlay-active",
  ]
    .filter(Boolean)
    .join(" ");
  return <div className={className}>{children}</div>;
});

export function GameView({
  onReturnToMenu,
  onReady,
  suppressLoadingOverlay = false,
  debugToggleRef,
}: GameViewProps = {}) {
  // Re-render once when atlas.json finishes loading in parallel with Menu mount.
  useSyncExternalStore(subscribeAtlasLoaded, isAtlasLoaded, isAtlasLoaded);
  const { state, legalActions, sendAction, epoch, sessionMode, events, lastEvents } = useGame();
  const recentEvents = lastEvents ?? events;
  const hasSignaledReadyRef = useRef(false);
  const signalReadyOnce = useCallback(() => {
    if (hasSignaledReadyRef.current) return;
    hasSignaledReadyRef.current = true;
    onReady?.();
  }, [onReady]);
  const isHeroAuctionActive = state?.phase === GAME_PHASE_SETUP && Boolean(state.heroAuction);
  useEffect(() => {
    if (!isHeroAuctionActive) return;
    signalReadyOnce();
  }, [isHeroAuctionActive, signalReadyOnce]);
  const myPlayer = useMyPlayer();
  const isMyTurn = useIsMyTurn();
  const { isInCinematic } = useCinematic();

  // Politely prefetch CombatStage (and compact combat WebP UI plates like the 1.7KB
  // War-Chit NineSlice plate & enemy ring) after initial tabletop paint so entering
  // combat builds all enemy cards in ONE pass with zero double-build or chunk-load stall.
  const isMultiplayer = (state?.players.length ?? 0) > 1;
  useEffect(() => {
    if (typeof window === "undefined") return;
    const prefetch = () => {
      void loadCombatStage().catch(() => {});
      void Assets.load(UI_ART.combatTraitChitPlate).catch(() => {});
      void Assets.load(UI_ART.combatEnemyRing).catch(() => {});
      void Assets.load(UI_ART.combatDefeatedSeal).catch(() => {});
      void Assets.load(UI_ART.combatClashCrest).catch(() => {});
      void Assets.load(UI_ART.combatVignette).catch(() => {});
      if (isMultiplayer) {
        void loadPvpCombatOverlays().catch(() => {});
      }
    };
    if (typeof window.requestIdleCallback === "function") {
      const id = window.requestIdleCallback(prefetch, { timeout: 2500 });
      return () => window.cancelIdleCallback(id);
    }
    const timer = window.setTimeout(prefetch, 1500);
    return () => window.clearTimeout(timer);
  }, [isMultiplayer]);
  const [isOfferViewVisible, setIsOfferViewVisible] = useState(false);
  const [offerViewInitialTab, setOfferViewInitialTab] = useState<OfferPane>(OFFER_PANE_UNITS);
  const [isHealingOverlayOpen, setIsHealingOverlayOpen] = useState(false);
  const [isParleyTrayCollapsed, setIsParleyTrayCollapsed] = useState(false);
  const [wasParleying, setWasParleying] = useState(false);
  const [assaultLauncherHost, setAssaultLauncherHost] = useState<HTMLElement | null>(null);
  const [preAttendanceTacticSessionKey, setPreAttendanceTacticSessionKey] = useState<string | null>(null);
  const [spectatorViewMode, setSpectatorViewMode] = useState<SpectatorViewMode>(SPECTATOR_VIEW_WATCHING);
  const [prevSpectateSessionKey, setPrevSpectateSessionKey] = useState<string | null>(null);
  const [opponentPlayTrack, setOpponentPlayTrack] = useState({
    key: "",
    count: 0,
    version: 0,
    seenVersion: 0,
  });

  const spectatorContext = useMemo(
    () => resolveSpectatorContext(state, myPlayer, isMyTurn, legalActions),
    [state, myPlayer, isMyTurn, legalActions],
  );
  const spectateSessionKey = spectatorContext.canSpectateOpponent
    ? `${spectatorContext.activePlayer?.id ?? ""}:${state?.round ?? 0}`
    : null;
  const opponentPlayArea = spectatorContext.activePlayer?.playArea;
  const opponentPlayCount = opponentPlayArea?.length ?? 0;
  const opponentPlayKey = opponentPlayArea ? opponentPlayArea.join(",") : "";

  // Reset to "Watching <Hero>" automatically whenever a new opponent's turn begins,
  // and detect new plays even if the opponent undoes a card and plays another.
  if (spectateSessionKey !== prevSpectateSessionKey) {
    setPrevSpectateSessionKey(spectateSessionKey);
    setSpectatorViewMode(SPECTATOR_VIEW_WATCHING);
    setOpponentPlayTrack({
      key: opponentPlayKey,
      count: opponentPlayCount,
      version: 0,
      seenVersion: 0,
    });
  } else if (opponentPlayKey !== opponentPlayTrack.key) {
    const isNewPlay = opponentPlayCount >= opponentPlayTrack.count && opponentPlayCount > 0;
    const nextVersion = isNewPlay ? opponentPlayTrack.version + 1 : opponentPlayTrack.version;
    setOpponentPlayTrack({
      key: opponentPlayKey,
      count: opponentPlayCount,
      version: nextVersion,
      seenVersion:
        spectatorViewMode === SPECTATOR_VIEW_WATCHING
          ? nextVersion
          : opponentPlayTrack.seenVersion,
    });
  } else if (
    spectatorViewMode === SPECTATOR_VIEW_WATCHING &&
    opponentPlayTrack.seenVersion !== opponentPlayTrack.version
  ) {
    setOpponentPlayTrack((prev) => ({ ...prev, seenVersion: prev.version }));
  }

  const handleSpectatorViewModeChange = useCallback(
    (nextMode: SpectatorViewMode) => {
      setSpectatorViewMode(nextMode);
      if (nextMode === SPECTATOR_VIEW_WATCHING) {
        setOpponentPlayTrack((prev) => ({ ...prev, seenVersion: prev.version }));
      }
    },
    [],
  );

  const spectatedPlayer =
    spectatorContext.canSpectateOpponent && spectatorViewMode === SPECTATOR_VIEW_WATCHING
      ? spectatorContext.activePlayer
      : null;
  const hasNewOpponentPlay =
    spectatorContext.canSpectateOpponent &&
    spectatorViewMode === SPECTATOR_VIEW_MY_HAND &&
    opponentPlayTrack.version > opponentPlayTrack.seenVersion;

  const chronicleNode = useMemo(() => <ActivityFeed />, []);
  const actionOverlayFlags = useMemo(() => {
    let hasVolkareAttack = false;
    let hasGhostlyAttack = false;
    for (const action of legalActions) {
      if (typeof action === "string") continue;
      if (ACTION_RESOLVE_VOLKARE_ATTACK in action) hasVolkareAttack = true;
      else if (ACTION_RESOLVE_GHOSTLY_ATTACK in action) hasGhostlyAttack = true;
      if (hasVolkareAttack && hasGhostlyAttack) break;
    }
    return { hasVolkareAttack, hasGhostlyAttack };
  }, [legalActions]);

  const isUnitRewardPending = isUnitRewardActive(myPlayer, legalActions);
  const effectiveOfferViewVisible = isOfferViewVisible || isUnitRewardPending;

  const isAwaitingPvpAttendance =
    state?.pvpCombat?.phase === PVP_PHASE_DEFENDER_ATTENDANCE &&
    state.pvpCombat.defenderAttendance == null &&
    myPlayer?.pending?.kind !== PENDING_KIND_PLUNDER &&
    extractPvpAttendanceActions(legalActions).length > 0;

  const pendingKind = myPlayer?.pending?.kind;
  const isTacticPending = pendingKind === PENDING_KIND_TACTIC_DECISION;
  const preAttendanceTacticLabel =
    isAwaitingPvpAttendance && isTacticPending && findTacticDecision(legalActions, DECISION_MANA_STEAL)
      ? "Mana Steal"
      : isAwaitingPvpAttendance && isTacticPending && findTacticDecision(legalActions, DECISION_PREPARATION)
        ? "Preparation"
        : isAwaitingPvpAttendance && pendingKind === PENDING_KIND_RETHINK
          ? "Rethink"
          : undefined;
  const hasOtherPreAttendanceTactic = preAttendanceTacticLabel !== undefined;
  const preAttendanceSessionKey =
    isAwaitingPvpAttendance && hasOtherPreAttendanceTactic && myPlayer
      ? `${myPlayer.id}:${state?.pvpCombat?.aggressorId ?? ""}:${state?.pvpCombat?.defenderId ?? ""}:${preAttendanceTacticLabel}`
      : null;
  const isShowingPreAttendanceTactic =
    preAttendanceSessionKey !== null &&
    preAttendanceTacticSessionKey === preAttendanceSessionKey;

  if (
    preAttendanceTacticSessionKey !== null &&
    preAttendanceTacticSessionKey !== preAttendanceSessionKey
  ) {
    setPreAttendanceTacticSessionKey(null);
  }

  const preAttendanceReturnAction = isShowingPreAttendanceTactic
    ? {
        label: "Back to Defender Attendance",
        onClick: () => setPreAttendanceTacticSessionKey(null),
        testId: "pvp-back-to-attendance-btn",
      }
    : undefined;

  // Clear manual offer-view visibility whenever mandatory unit-reward mode takes over
  // so OfferView closes cleanly once the reward resolves (or transitions to a Spell/AA reward).
  if (isUnitRewardPending && isOfferViewVisible) {
    setIsOfferViewVisible(false);
  }

  // Show combat overlay whenever state.combat is active, including during pending choice
  // resolution when combat actions may be temporarily paused while the player chooses.
  const activeCombat = state?.combat ?? null;

  // Non-blocking Combat Exit Dissolve + Victory Crest when activeCombat transitions non-null -> null.
  const [prevActiveCombat, setPrevActiveCombat] = useState(activeCombat);
  const [exitOverlay, setExitOverlay] = useState<{
    readonly id: number;
    readonly mode: CombatExitMode;
  } | null>(null);
  const exitSeqRef = useRef(0);

  if (prevActiveCombat !== activeCombat) {
    setPrevActiveCombat(activeCombat);
    if (prevActiveCombat && !activeCombat) {
      const isUndo = didArriveViaUndo(recentEvents);
      const isReplay = sessionMode === SESSION_MODE_REPLAY;
      const mode: CombatExitMode =
        prevActiveCombat.isCombatWon && !isUndo && !isReplay
          ? COMBAT_EXIT_MODE_VICTORY
          : COMBAT_EXIT_MODE_DISSOLVE;
      setExitOverlay({ id: (exitOverlay?.id ?? 0) + 1, mode });
    } else if (!prevActiveCombat && activeCombat && exitOverlay) {
      // Rapid re-entry (e.g., Undo back into combat): cancel any lingering exit dissolve immediately.
      setExitOverlay(null);
    }
  }

  // Dev-only PlaytestTab preview trigger for Victory Exit crest dissolve.
  useEffect(() => {
    return subscribeDevCombatTransitionPreview((kind) => {
      if (kind !== DEV_COMBAT_TRANSITION_VICTORY_EXIT) return;
      exitSeqRef.current += 1;
      setExitOverlay((prev) => ({
        id: Math.max((prev?.id ?? 0) + 1, exitSeqRef.current),
        mode: COMBAT_EXIT_MODE_VICTORY,
      }));
    });
  }, []);

  const handleDismissExitOverlay = useCallback(() => {
    setExitOverlay(null);
  }, []);

  const isParleyActive = Boolean(
    state &&
      myPlayer &&
      isMyTurn &&
      myPlayer.isInteracting &&
      activeCombat === null &&
      state.pvpCombat == null &&
      !effectiveOfferViewVisible,
  );
  if (wasParleying !== isParleyActive) {
    setWasParleying(isParleyActive);
    if (isParleyActive) {
      setIsParleyTrayCollapsed(false);
    }
  }
  const parleyModel = useMemo(
    () => (isParleyActive && state && myPlayer ? buildSiteParleyModel(state, myPlayer, legalActions) : null),
    [isParleyActive, state, myPlayer, legalActions],
  );
  const isParleyTrayVisible = isParleyActive && !isParleyTrayCollapsed && !isHealingOverlayOpen;
  const [parleyTrayPhase, setParleyTrayPhase] = useState<"closed" | "open" | "exiting">(() =>
    isParleyTrayVisible ? "open" : "closed",
  );
  const [prevParleyVisible, setPrevParleyVisible] = useState(isParleyTrayVisible);
  if (prevParleyVisible !== isParleyTrayVisible) {
    setPrevParleyVisible(isParleyTrayVisible);
    if (isParleyTrayVisible) {
      setParleyTrayPhase("open");
    } else if (parleyTrayPhase === "open") {
      setParleyTrayPhase("exiting");
    }
  }
  useEffect(() => {
    if (parleyTrayPhase !== "exiting") return;
    const timer = window.setTimeout(() => setParleyTrayPhase("closed"), 160);
    return () => window.clearTimeout(timer);
  }, [parleyTrayPhase]);
  const handleToggleParleyTray = useCallback(() => {
    const nextCollapsed = !isParleyTrayCollapsed;
    playSound(nextCollapsed ? "drawerClose" : "drawerOpen");
    setIsParleyTrayCollapsed(nextCollapsed);
  }, [isParleyTrayCollapsed]);

  // The whole table changes colour with the sky
  const timeOfDay = state?.timeOfDay;
  useEffect(() => {
    const root = document.documentElement;
    if (timeOfDay) root.setAttribute(TIME_OF_DAY_ATTRIBUTE, timeOfDay);
    return () => root.removeAttribute(TIME_OF_DAY_ATTRIBUTE);
  }, [timeOfDay]);

  // Register combat as an overlay to disable hex tooltips during combat
  useRegisterOverlay(activeCombat !== null);

  // Handle offer view state from PlayerHand (blocked while a mandatory unit reward is active)
  const handleOfferViewChange = useCallback((isVisible: boolean) => {
    if (isUnitRewardPending) return;
    setIsOfferViewVisible(isVisible);
  }, [isUnitRewardPending]);

  // Handle closing offer view (from overlay click or Escape in OfferView)
  const handleOfferViewClose = useCallback(() => {
    if (isUnitRewardPending) return;
    setIsOfferViewVisible(false);
  }, [isUnitRewardPending]);

  // Lays one of the offers out over the map, from the site panel or a site's moves
  const handleOpenOffer = useCallback((pane: OfferPane) => {
    if (isUnitRewardPending) return;
    setOfferViewInitialTab(pane);
    setIsOfferViewVisible(true);
  }, [isUnitRewardPending]);

  // Handle opening / closing healing allocation overlay
  const handleOpenHealing = useCallback(() => {
    setIsHealingOverlayOpen(true);
  }, []);

  const handleCloseHealing = useCallback(() => {
    setIsHealingOverlayOpen(false);
  }, []);

  if (!state) {
    return <div className="loading">Loading game state...</div>;
  }

  if (state.phase === GAME_PHASE_SETUP && state.heroAuction) {
    return (
      <ChunkErrorBoundary surfaceLabel="hero auction" onReturnToMenu={onReturnToMenu}>
        <Suspense fallback={<div className="loading">Loading hero auction...</div>}>
          <LazyHeroAuctionView state={state} auction={state.heroAuction} />
        </Suspense>
      </ChunkErrorBoundary>
    );
  }

  const hasPending = myPlayer?.pending != null;

  return (
    <AppSurfaceShell isCombat={activeCombat !== null} isInCinematic={isInCinematic}>
      {/* Non-blocking Turn Spectator Dock - shown when another player acts */}
      <WaitingOverlay
        spectatorViewMode={spectatorViewMode}
        onSpectatorViewModeChange={handleSpectatorViewModeChange}
        hasNewOpponentPlay={hasNewOpponentPlay}
        isOfferViewVisible={effectiveOfferViewVisible}
      />

      {/* Always-eligible / core overlays */}
      <UnifiedCardMenu />
      <ChoiceSelection />
      <RestCompletionOverlay
        onOpenHealing={handleOpenHealing}
        isHealingOpen={isHealingOverlayOpen}
      />
      <RampagingChallengeOverlay />
      <PlunderDecisionOverlay />
      <HandCardQuestion />
      <SpokenQuestionOverlay />
      <CooperativeAssaultOverlay launcherHost={assaultLauncherHost} />
      {activeCombat === null && <VolkareCoopOverlay launcherHost={assaultLauncherHost} />}
      {/* Pending-gated decision overlays (skipped entirely during normal play) */}
      {hasPending && (
        <>
          <RewardSelection />
          <LevelUpRewardSelection />
          <HigherLevelDraftOverlay />
          <DraftAtStartOverlay />
          {(!isAwaitingPvpAttendance || isShowingPreAttendanceTactic) && (
            <>
              <ManaStealDecision returnAction={preAttendanceReturnAction} />
              <RethinkDecision returnAction={preAttendanceReturnAction} />
              <PreparationDecision returnAction={preAttendanceReturnAction} />
            </>
          )}
          <MidnightMeditationDecision />
          {!isAwaitingPvpAttendance && <SparingPowerDecision />}
          <LongNightDecision />
          <ManaSearchReroll />
          <BannerProtectionDecision />
          <DiscardCardsForAttackDecision />
          <ControlOverOffersDecision />
          <TrainingDecision />
          <BookOfWisdomDecision />
          <TomeOfAllSpellsDecision />
          <CircletOfProficiencyDecision />
          <GladeWoundDecision />
          <PityWoundDecision />
          <CrystalJoyReclaimDecision />
          <MeditationDecision />
          <FreeExploreOverlay />
          <HexCostReductionOverlay />
          <PursuitMoveChoiceOverlay />
          <TerrainCostReductionOverlay />
          {state.actionUpgrades && <ActionUpgradesOverlay />}
        </>
      )}

      {/* State- and action-gated overlays */}
      {myPlayer?.mazeEntry != null && <MazePathOverlay />}
      {actionOverlayFlags.hasVolkareAttack && <VolkareAttackOverlay />}
      {actionOverlayFlags.hasGhostlyAttack && <GhostlyAttackOverlay />}
      {isHealingOverlayOpen && (
        <HealingAllocationOverlay
          isOpen={isHealingOverlayOpen}
          onClose={handleCloseHealing}
        />
      )}
      {state.players.length > 1 && <PvpInitiationPrompt />}
      {state.pvpCombat != null && (
        <ChunkErrorBoundary surfaceLabel="PvP combat overlay" onReturnToMenu={onReturnToMenu}>
          <Suspense fallback={null}>
            <LazyPvpCombatOverlays
              isSuspended={isShowingPreAttendanceTactic}
              hasOtherPreAttendanceTactic={hasOtherPreAttendanceTactic}
              preAttendanceTacticLabel={preAttendanceTacticLabel}
              onOpenPreAttendanceTactic={() => setPreAttendanceTacticSessionKey(preAttendanceSessionKey)}
            />
          </Suspense>
        </ChunkErrorBoundary>
      )}
      {state.gameEnded && (
        <ChunkErrorBoundary surfaceLabel="game over summary" onReturnToMenu={onReturnToMenu}>
          <Suspense fallback={null}>
            <LazyGameOverOverlay onReturnToMenu={onReturnToMenu} />
          </Suspense>
        </ChunkErrorBoundary>
      )}
      {activeCombat && (
        <ChunkErrorBoundary surfaceLabel="combat stage" onReturnToMenu={onReturnToMenu}>
          <Suspense fallback={null}>
            <LazyCombatStage
              combat={activeCombat}
              isOfferViewVisible={effectiveOfferViewVisible}
              skipEntryDelay={didArriveViaUndo(recentEvents) || sessionMode === SESSION_MODE_REPLAY}
            />
          </Suspense>
        </ChunkErrorBoundary>
      )}
      {exitOverlay && (
        <CombatExitOverlay
          key={`combat-exit-${exitOverlay.id}`}
          mode={exitOverlay.mode}
          onDone={handleDismissExitOverlay}
        />
      )}

      <RoundBoard debugToggleRef={debugToggleRef} />
      <ManaSourceOverlay />

      {parleyModel && (
        <SiteParleyBar
          model={parleyModel}
          isTrayCollapsed={isParleyTrayCollapsed}
          onToggleTray={handleToggleParleyTray}
          onOpenOffer={handleOpenOffer}
        />
      )}
      {parleyModel && parleyTrayPhase !== "closed" && (
        <SiteParleyTray
          model={parleyModel}
          epoch={epoch}
          isYielding={hasPending}
          isExiting={parleyTrayPhase === "exiting"}
          onDispatch={sendAction}
          onOpenHealing={handleOpenHealing}
        />
      )}

      {/* Offer View - the three offers, laid out over the map (auto-opened for unit rewards) */}
      <OfferView
        isVisible={effectiveOfferViewVisible}
        isRewardMode={isUnitRewardPending}
        onClose={handleOfferViewClose}
        initialTab={isUnitRewardPending ? OFFER_PANE_UNITS : offerViewInitialTab}
      />

      <main className="app__main">
        <div className="app__board">
          <PixiHexGrid
            onOpenOffer={handleOpenOffer}
            onOpenHealing={handleOpenHealing}
            onBoardReady={signalReadyOnce}
            suppressLoadingOverlay={suppressLoadingOverlay}
          />
        </div>
      </main>

      <PlayerHand
        isOfferViewVisible={effectiveOfferViewVisible}
        onOfferViewChange={handleOfferViewChange}
        spectatedPlayer={spectatedPlayer}
      />
      <TurnActions
        onOpenHealing={handleOpenHealing}
        onOpenOffer={handleOpenOffer}
        areOffersOpen={effectiveOfferViewVisible}
        isParleyTrayVisible={isParleyTrayVisible}
        chronicle={chronicleNode}
        assaultLauncherRef={setAssaultLauncherHost}
        spectatedPlayer={spectatedPlayer}
      />
      {sessionMode === SESSION_MODE_REPLAY && (
        <ChunkErrorBoundary surfaceLabel="replay controls" onReturnToMenu={onReturnToMenu}>
          <Suspense fallback={null}>
            <LazyReplayHudOverlays />
          </Suspense>
        </ChunkErrorBoundary>
      )}
    </AppSurfaceShell>
  );
}
