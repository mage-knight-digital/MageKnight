/**
 * PixiJS-based hex grid renderer
 *
 * Main component that orchestrates rendering modules:
 * - Camera: Pan/zoom controls with smooth interpolation
 * - Tiles: Background tile images with intro animations
 * - Enemies: Enemy tokens with drop animations
 * - Hero: Player token with portal emergence
 * - Overlays: Movement highlights and cost badges
 * - Path Preview: Movement path visualization
 * - Ghost Hexes: Exploration target indicators
 *
 * Phase 1: Basic static rendering ✓
 * Phase 2: Interactivity (click, hover, path preview) ✓
 * Phase 3: Camera controls (pan/zoom) ✓
 * Phase 4: Animations (hero movement, intro, tile reveal) ✓
 * Phase 5: Particle effects and polish ✓
 */

import { memo, useEffect, useRef, useState, useCallback, useMemo, useSyncExternalStore, type MutableRefObject } from "react";
import { Application, Container } from "pixi.js";
import type { HexCoord, MoveTarget } from "@mage-knight/shared";
import { hexKey, isConquerAndHoldScenario, TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useIsMyTurn } from "../../hooks/useIsMyTurn";
import { useGameIntro } from "../../contexts/GameIntroContext";
import { useAnimationDispatcher } from "../../contexts/AnimationDispatcherContext";
import { useCinematic } from "../../contexts/CinematicContext";
import { useIsOverlayActive, useOptionalBoardHoverSuppression } from "../../contexts/OverlayContext";
import { useDebugDisplay } from "../../contexts/DebugDisplayContext";
import { usePixiApp } from "../../contexts/PixiAppContext";
import { useHexHover } from "../../hooks/useHexHover";
import { HexTooltip } from "../HexTooltip";
import { classifyMoveRisk } from "./moveRiskPreview";
import {
  classifyBoardPointerTarget,
  shouldBlockBoardHover,
  shouldDismissHexTooltipOnBlock,
  type BoardPointerSurface,
} from "./hexHoverGuard";
import { SitePanel } from "../SitePanel";
import { resolveMegapolisAnchorHex } from "../SitePanel/sitePresentation";
import {
  OFFER_PANE_ADVANCED_ACTIONS,
  OFFER_PANE_SPELLS,
  OFFER_PANE_UNITS,
  type OfferPane,
} from "../OfferView";
import { SiteActionList, type SiteAction } from "../SiteActionList";
import {
  extractSiteActions,
  getBlockedSiteInteractionReason,
  getCurrentSite,
  getSitePanelBlockedReason,
} from "../../rust/legalActionUtils";

import { useCameraControl } from "./hooks/useCameraControl";
import { hexToPixel } from "./pixi/hexMath";
import { HEX_SIZE } from "./pixi/types";
import { useHexInteraction } from "./hooks/useHexInteraction";
import { computeHexPathPreview, useGameBoardSelectors } from "./hooks/useGameBoardSelectors";
import { usePixiAppLifecycle } from "./hooks/usePixiAppLifecycle";
import { usePixiDomInput } from "./hooks/usePixiDomInput";
import { useGameBoardRenderer } from "./hooks/useGameBoardRenderer";
import { adjustCameraForBottomClearance, syncCameraOnResize } from "./hooks/boardCameraFraming";
import { clampCameraCenter, applyCamera } from "./pixi/camera";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import { CAMERA_MAX_ZOOM } from "./pixi/types";
import { getPlayedCardTrayTopY } from "../Hand/playedCards";
import {
  COMBAT_BOARD_HIDE_DELAY_MS,
  didArriveViaUndo,
  resolveCombatFocusHex,
} from "../Combat/combatTransitions";
import type { WorldLayers } from "./pixi/types";
import { AnimationManager } from "./pixi/animations";
import { ParticleManager } from "./pixi/particles";
import { BackgroundAtmosphere } from "./pixi/background";
import { canvasPointToViewportPoint } from "../../utils/pixiCoordinates";
import { getPlaceholderFallbackCount } from "../../utils/pixiTextureLoader";
import {
  IS_E2E_BRIDGE_ENABLED,
  registerE2EBoardProvider,
  registerE2EIntroProvider,
  registerE2ERendererProvider,
} from "../../e2e/bridge";

// Rendering modules
import {
  renderHexOverlays,
  updateHexOverlayHover,
  renderPathPreview,
  renderGhostHexes,
  renderReachabilityBoundary,
  hasWallBetween,
  type HexHoverEvent,
} from "./pixi/rendering";

export interface PixiHexGridProps {
  /** Lays an offer out over the map */
  onOpenOffer?: (pane: OfferPane) => void;
  /** Callback when user wants to open the healing allocation overlay */
  onOpenHealing?: () => void;
  /** Fires once after Pixi initializes and the initial map finishes loading. */
  onBoardReady?: () => void;
  /** Hide the internal loading label while an opaque launch curtain covers the viewport. */
  suppressLoadingOverlay?: boolean;
}

const TIME_OF_DAY_ATTR = "data-time-of-day";

function subscribeDomTimeOfDay(onStoreChange: () => void): () => void {
  if (typeof document === "undefined" || typeof MutationObserver === "undefined") {
    return () => {};
  }
  const observer = new MutationObserver(onStoreChange);
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: [TIME_OF_DAY_ATTR],
  });
  return () => observer.disconnect();
}

function getDomTimeOfDaySnapshot(): string | null {
  return typeof document !== "undefined"
    ? document.documentElement.getAttribute(TIME_OF_DAY_ATTR)
    : null;
}

function getDomTimeOfDayServerSnapshot(): string | null {
  return null;
}

interface HexTooltipBridge {
  enter: (coord: HexCoord, screenPos: { x: number; y: number }, screenHexRadius: number) => void;
  leave: () => void;
  dismiss: () => void;
}

interface HexTooltipControllerProps {
  readonly bridgeRef: MutableRefObject<HexTooltipBridge | null>;
  readonly enabled: boolean;
  readonly playerPosition: HexCoord | null;
  readonly localPlayerId: string | null;
  readonly validMoveTargets: readonly MoveTarget[];
}

const TOOLTIP_DEFAULT_DELAY_MS = 550;
const TOOLTIP_RISK_DELAY_MS = 220;

/**
 * Isolated leaf component owning delayed hex tooltip state so showing/updating a
 * hex tooltip never re-renders PixiHexGrid, SitePanel, or any Pixi effects.
 */
const HexTooltipController = memo(function HexTooltipController({
  bridgeRef,
  enabled,
  playerPosition,
  localPlayerId,
  validMoveTargets,
}: HexTooltipControllerProps) {
  const { state } = useGame();
  const legalMoveByKey = useMemo(() => {
    const map = new Map<string, MoveTarget>();
    for (const target of validMoveTargets) {
      map.set(hexKey(target.hex), target);
    }
    return map;
  }, [validMoveTargets]);

  const getHoverDelay = useCallback(
    (coord: HexCoord): number => {
      const target = legalMoveByKey.get(hexKey(coord));
      return target?.isTerminal ? TOOLTIP_RISK_DELAY_MS : TOOLTIP_DEFAULT_DELAY_MS;
    },
    [legalMoveByKey],
  );

  const {
    hoveredHex: tooltipHoveredHex,
    tooltipPosition,
    screenHexRadius,
    isTooltipVisible,
    handleHexMouseEnter,
    handleHexMouseLeave,
    handleTooltipMouseEnter,
    handleTooltipMouseLeave,
    dismissTooltip,
  } = useHexHover({ delay: TOOLTIP_DEFAULT_DELAY_MS, getDelay: getHoverDelay });

  useEffect(() => {
    bridgeRef.current = {
      enter: handleHexMouseEnter,
      leave: handleHexMouseLeave,
      dismiss: dismissTooltip,
    };
    return () => {
      bridgeRef.current = null;
    };
  }, [bridgeRef, handleHexMouseEnter, handleHexMouseLeave, dismissTooltip]);

  const rawTooltipHex =
    tooltipHoveredHex && state ? state.map.hexes[hexKey(tooltipHoveredHex)] ?? null : null;
  const tooltipHex =
    rawTooltipHex && state
      ? resolveMegapolisAnchorHex(rawTooltipHex, state.map.hexes)
      : rawTooltipHex;
  const legalMoveTarget = tooltipHoveredHex ? legalMoveByKey.get(hexKey(tooltipHoveredHex)) : undefined;
  const moveRisk =
    tooltipHoveredHex && state && playerPosition && legalMoveTarget
      ? classifyMoveRisk(state, playerPosition, tooltipHoveredHex, localPlayerId)
      : null;

  return (
    <HexTooltip
      hex={tooltipHex}
      coord={tooltipHoveredHex}
      position={tooltipPosition}
      hexRadius={screenHexRadius}
      isVisible={isTooltipVisible && enabled}
      timeOfDay={state?.timeOfDay}
      players={state?.players}
      isConquerAndHold={isConquerAndHoldScenario(state?.scenarioId)}
      portalClosed={state?.portalClosed}
      ambushVariant={state?.ambushVariant}
      isSeparatedByWall={hasWallBetween(state?.map.walls, playerPosition, tooltipHoveredHex)}
      legalMoveCost={legalMoveTarget?.cost ?? null}
      moveRisk={moveRisk}
      pursuedByPlayerId={
        tooltipHoveredHex
          ? state?.volkareCamp?.pursuedHexes[hexKey(tooltipHoveredHex)] ?? null
          : null
      }
      onMouseEnter={handleTooltipMouseEnter}
      onMouseLeave={handleTooltipMouseLeave}
    />
  );
});

/**
 * PixiJS Hex Grid Component
 */
export const PixiHexGrid = memo(function PixiHexGrid({
  onOpenOffer,
  onOpenHealing,
  onBoardReady,
  suppressLoadingOverlay = false,
}: PixiHexGridProps = {}) {
  // Refs for PixiJS objects
  const containerRef = useRef<HTMLDivElement>(null);
  const appRef = useRef<Application | null>(null);
  const layersRef = useRef<WorldLayers | null>(null);
  const worldRef = useRef<Container | null>(null);
  const backgroundRef = useRef<BackgroundAtmosphere | null>(null);
  const animationManagerRef = useRef<AnimationManager | null>(null);
  const particleManagerRef = useRef<ParticleManager | null>(null);
  const heroContainersRef = useRef<Map<string, Container>>(new Map());
  const tooltipBridgeRef = useRef<HexTooltipBridge | null>(null);

  // Camera control hook
  const {
    cameraRef,
    isDraggingRef,
    hasCenteredOnHeroRef,
    cameraReadyRef,
    handlePointerDown,
    handlePointerMove,
    handlePointerUp,
    handleWheel,
    handleKeyDown,
    handleKeyUp,
    centerAndApplyCamera,
    updateCameraTick,
  } = useCameraControl({ appRef, worldRef });

  const resetRendererRef = useRef<() => void>(() => {});
  const handlePixiDestroyed = useCallback(() => {
    resetRendererRef.current();
    heroContainersRef.current = new Map();
  }, []);

  // Game state hooks
  const { state, sendAction, myPlayerId, legalActions, epoch, events, lastEvents } = useGame();
  const player = useMyPlayer();
  const isMyTurn = useIsMyTurn();
  const { startIntro, isIntroComplete, phase: introPhase } = useGameIntro();
  const { emit: emitAnimationEvent } = useAnimationDispatcher();
  const { playCinematic, isInCinematic } = useCinematic();
  const isOverlayActive = useIsOverlayActive();
  const boardHoverSuppression = useOptionalBoardHoverSuppression();
  const { settings: debugDisplaySettings } = useDebugDisplay();
  const { setApp, setOverlayLayer } = usePixiApp();

  const bottomClearanceStateRef = useRef<{
    inCombat: boolean;
    isIntroComplete: boolean;
    hasPlayedCards: boolean;
    heroPosition: HexCoord | null;
  }>({
    inCombat: false,
    isIntroComplete: false,
    hasPlayedCards: false,
    heroPosition: null,
  });

  const preCombatCameraRef = useRef<{
    readonly centerX: number;
    readonly centerY: number;
    readonly zoom: number;
  } | null>(null);
  const prevInCombatRef = useRef(false);

  const handlePixiResize = useCallback(
    (width: number, height: number) => {
      preCombatCameraRef.current = null;
      syncCameraOnResize(cameraRef.current, width, height);
      const app = appRef.current;
      const world = worldRef.current;
      if (app && world && cameraReadyRef.current) {
        applyCamera(app, world, cameraRef.current);
        const clearance = bottomClearanceStateRef.current;
        if (
          clearance.isIntroComplete &&
          !clearance.inCombat &&
          clearance.hasPlayedCards &&
          clearance.heroPosition
        ) {
          const bottomTrayTopY = getPlayedCardTrayTopY({ width, height }, "ready");
          adjustCameraForBottomClearance({
            app,
            world,
            camera: cameraRef.current,
            heroPosition: clearance.heroPosition,
            bottomTrayTopY,
            instant: true,
          });
        }
      }
    },
    [cameraRef, cameraReadyRef]
  );

  const handleHexTooltipLeave = useCallback(() => {
    tooltipBridgeRef.current?.leave();
  }, []);

  const handlePointerDownWithTooltipDismiss = useCallback(
    (event: Parameters<typeof handlePointerDown>[0]) => {
      if (!bottomClearanceStateRef.current.inCombat && (event.button === 1 || event.button === 2)) {
        preCombatCameraRef.current = null;
      }
      handlePointerDown(event);
      if (event.button === 1 || event.button === 2) {
        tooltipBridgeRef.current?.dismiss();
      }
    },
    [handlePointerDown]
  );

  const handleWheelCancelRestore = useCallback(
    (event: WheelEvent) => {
      if (!bottomClearanceStateRef.current.inCombat) {
        preCombatCameraRef.current = null;
      }
      handleWheel(event);
    },
    [handleWheel]
  );

  const isInitialized = usePixiAppLifecycle({
    containerRef,
    appRef,
    layersRef,
    worldRef,
    backgroundRef,
    animationManagerRef,
    particleManagerRef,
    handlePointerDown: handlePointerDownWithTooltipDismiss,
    handlePointerMove,
    handlePointerUp,
    updateCameraTick,
    setApp,
    setOverlayLayer,
    hasCenteredOnHeroRef,
    cameraReadyRef,
    onResize: handlePixiResize,
    onDestroyed: handlePixiDestroyed,
  });


  const combat = state?.combat;
  const hexes = state?.map.hexes;
  const inCombat = combat !== null;
  const playerPosition = player?.position;

  // Keep Pixi cartographic overlays synchronized with both game state timeOfDay and direct
  // DOM data-time-of-day="night" / "day" overrides.
  const domTimeOfDay = useSyncExternalStore(
    subscribeDomTimeOfDay,
    getDomTimeOfDaySnapshot,
    getDomTimeOfDayServerSnapshot
  );
  const isNight =
    domTimeOfDay !== null
      ? domTimeOfDay === TIME_OF_DAY_NIGHT
      : state?.timeOfDay === TIME_OF_DAY_NIGHT;

  // Site Panel state (detailed info panel)
  const [isSitePanelOpen, setIsSitePanelOpen] = useState(false);
  const [sitePanelHex, setSitePanelHex] = useState<HexCoord | null>(null);

  // Site Action List state (compact action menu on Space key)
  const [showSiteActionList, setShowSiteActionList] = useState(false);
  const [actionListPosition, setActionListPosition] = useState<{ x: number; y: number } | null>(null);

  // Close site action list when player moves or enters combat
  const siteActionContextKey = `${playerPosition?.q ?? ""}:${playerPosition?.r ?? ""}:${inCombat ? 1 : 0}`;
  const [prevSiteActionContextKey, setPrevSiteActionContextKey] = useState(siteActionContextKey);
  if (prevSiteActionContextKey !== siteActionContextKey) {
    setPrevSiteActionContextKey(siteActionContextKey);
    if (showSiteActionList) {
      setShowSiteActionList(false);
      setActionListPosition(null);
    }
  }

  // Handler to open the site panel (from right-click on hex)
  const handleOpenSitePanel = useCallback((coord: HexCoord) => {
    if (isOverlayActive || combat !== null) return;

    // Only open if the hex has a site
    const hex = hexes?.[hexKey(coord)];
    if (!hex?.site) return;

    setSitePanelHex(coord);
    setIsSitePanelOpen(true);
    handleHexTooltipLeave();
  }, [handleHexTooltipLeave, isOverlayActive, combat, hexes]);

  // Handler for right-click on hero token (opens site panel for hero's current location)
  const handleHeroRightClick = useCallback(() => {
    if (!playerPosition) return;
    handleOpenSitePanel(playerPosition);
  }, [playerPosition, handleOpenSitePanel]);

  // Handler to close the site panel
  const handleCloseSitePanel = useCallback(() => {
    setIsSitePanelOpen(false);
  }, []);

  // Handler to close the site action list
  const handleCloseSiteActionList = useCallback(() => {
    setShowSiteActionList(false);
    setActionListPosition(null);
  }, []);

  const handleOpenUnitOffer = useCallback(() => onOpenOffer?.(OFFER_PANE_UNITS), [onOpenOffer]);

  // Handler for site action list actions
  const handleSiteAction = useCallback((action: SiteAction) => {
    // Block interaction if not player's turn
    if (!isMyTurn) return;

    switch (action.kind) {
      case "legalAction":
        sendAction(action.action);
        break;
      case "openDetails":
        if (playerPosition) {
          handleOpenSitePanel(playerPosition);
        }
        break;
      case "openHealing":
        onOpenHealing?.();
        break;
      case "openUnitOffer":
        onOpenOffer?.(OFFER_PANE_UNITS);
        break;
      case "openSpellOffer":
        onOpenOffer?.(OFFER_PANE_SPELLS);
        break;
      case "openAAOffer":
        onOpenOffer?.(OFFER_PANE_ADVANCED_ACTIONS);
        break;
    }
    handleCloseSiteActionList();
  }, [isMyTurn, sendAction, playerPosition, handleOpenSitePanel, handleCloseSiteActionList, onOpenOffer, onOpenHealing]);

  // Calculate screen position for hero (for action list)
  const getHeroScreenPosition = useCallback((): { x: number; y: number } | null => {
    if (!playerPosition || !worldRef.current || !appRef.current) return null;

    // Get world position of hero
    const worldPos = hexToPixel(playerPosition);

    // Convert to screen position using the world container's transform
    const world = worldRef.current;
    const globalPos = world.toGlobal({ x: worldPos.x, y: worldPos.y });

    // Calculate the screen-space hex radius
    const hexEdgeWorld = { x: worldPos.x + HEX_SIZE * Math.sqrt(3) / 2, y: worldPos.y };
    const hexEdgeScreen = world.toGlobal(hexEdgeWorld);
    const screenHexRadius = hexEdgeScreen.x - globalPos.x;

    // Position action list to the right of the hero
    return {
      x: globalPos.x + screenHexRadius + 10,
      y: globalPos.y,
    };
  }, [playerPosition]);

  // Derive site action info from legal actions
  const siteInfo = useMemo(
    () => extractSiteActions(legalActions),
    [legalActions]
  );
  const currentSite = getCurrentSite(state, player);
  const blockedSiteReason = isMyTurn
    ? getBlockedSiteInteractionReason(player, currentSite)
    : null;
  const canOpenSiteActionList = siteInfo.hasSiteActions || Boolean(blockedSiteReason);

  // Enhanced keyboard handler that intercepts Space for site actions
  const handleGameKeyDown = useCallback((event: KeyboardEvent) => {
    // Don't handle if overlays are active or site panel is open
    if (isOverlayActive || isSitePanelOpen) {
      return;
    }

    // Space - toggle site action list (only if focus isn't on a native button/control that owns Space)
    if (event.code === "Space" && isMyTurn && canOpenSiteActionList) {
      const target = event.target as { closest?: (selector: string) => unknown } | null;
      if (
        typeof target?.closest === "function" &&
        target.closest('button, [role="button"], a[href], input, select, textarea') !== null
      ) {
        return;
      }
      event.preventDefault();
      if (showSiteActionList) {
        handleCloseSiteActionList();
      } else {
        const pos = getHeroScreenPosition();
        if (pos) {
          setActionListPosition(pos);
          setShowSiteActionList(true);
          handleHexTooltipLeave(); // Hide tooltip when showing action list
        }
      }
      return;
    }

    // Pass other keys to camera control
    handleKeyDown(event);
  }, [
    isMyTurn,
    canOpenSiteActionList,
    showSiteActionList,
    isOverlayActive,
    isSitePanelOpen,
    handleKeyDown,
    getHeroScreenPosition,
    handleCloseSiteActionList,
    handleHexTooltipLeave,
  ]);

  // Attach DOM event handlers (moved here after handleGameKeyDown is defined)
  usePixiDomInput({
    isInitialized,
    containerRef,
    handleWheel: handleWheelCancelRestore,
    handleKeyDown: handleGameKeyDown,
    handleKeyUp,
  });

  // Memoized game board selectors (hoveredHex is handled imperatively below to avoid React re-renders on hover)
  const {
    validMoveTargets,
    reachableHexes,
    challengeTargetHexes,
    hexCostReductionTargets,
    pursuitMoveTargets,
    undergroundTravelTargets,
    secretSiteHexTargets,
    pvpRetreatTargets,
    exploreTargets,
    rustMoveActions,
    rustExploreActions,
    rustChallengeActions,
    rustHexCostReductionActions,
    rustPursuitMoveActions,
    rustUndergroundTravelActions,
    rustSecretSiteHexActions,
    rustPvpRetreatActions,
  } = useGameBoardSelectors({
    state,
    hoveredHex: null,
    playerPosition: player?.position ?? null,
    legalActions,
  });

  const {
    isLoading,
    revealingHexKeysRef,
    revealingUpdateCounter,
    resetRenderer,
  } = useGameBoardRenderer({
    isInitialized,
    map: state?.map ?? null,
    players: state?.players ?? null,
    pursuingEnemies: state?.pursuingEnemies ?? [],
    timeOfDay: state?.timeOfDay ?? null,
    myPlayerId,
    exploreTargets,
    appRef,
    layersRef,
    worldRef,
    animationManagerRef,
    particleManagerRef,
    backgroundRef,
    heroContainersRef,
    cameraRef,
    hasCenteredOnHeroRef,
    cameraReadyRef,
    centerAndApplyCamera,
    emitAnimationEvent,
    startIntro,
    isInCinematic,
    playCinematic,
    onHeroRightClick: handleHeroRightClick,
  });

  useEffect(() => {
    resetRendererRef.current = resetRenderer;
  }, [resetRenderer]);

  // Gently lift the map when played cards populate the bottom tray so the hero hex stays uncovered.
  const hasPlayedCards = (player?.playArea.length ?? 0) > 0;
  useEffect(() => {
    bottomClearanceStateRef.current = {
      inCombat,
      isIntroComplete,
      hasPlayedCards,
      heroPosition: playerPosition ?? null,
    };
  }, [inCombat, isIntroComplete, hasPlayedCards, playerPosition]);

  useEffect(() => {
    const app = appRef.current;
    const world = worldRef.current;
    if (!isInitialized || !isIntroComplete || inCombat || !hasPlayedCards || !playerPosition || !app || !world || !cameraReadyRef.current) {
      return;
    }
    const bottomTrayTopY = getPlayedCardTrayTopY(
      { width: app.screen.width, height: app.screen.height },
      "ready",
    );
    adjustCameraForBottomClearance({
      app,
      world,
      camera: cameraRef.current,
      heroPosition: playerPosition,
      bottomTrayTopY,
    });
  }, [isInitialized, isIntroComplete, inCombat, hasPlayedCards, playerPosition, cameraRef, cameraReadyRef]);

  // Hex interaction handlers
  const { getMoveHighlight, handleHexClick, handleExploreClick } = useHexInteraction({
    validMoveTargets,
    reachableHexes,
    challengeTargetHexes,
    hexCostReductionTargets,
    pursuitMoveTargets,
    undergroundTravelTargets,
    secretSiteHexTargets,
    pvpRetreatTargets,
    playerPosition: player?.position ?? null,
    sendAction,
    epoch,
    isMyTurn,
    rustMoveActions,
    rustExploreActions,
    rustChallengeActions,
    rustHexCostReductionActions,
    rustPursuitMoveActions,
    rustUndergroundTravelActions,
    rustSecretSiteHexActions,
    rustPvpRetreatActions,
    isInteractionBlocked: isOverlayActive || inCombat,
  });

  // Board <-> Combat gentle camera push onto the engaged hex (clash burst) & restore.
  const hideBoardTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const isUndoTransition = didArriveViaUndo(lastEvents ?? events);
  const combatFocusHex = inCombat
    ? (resolveCombatFocusHex(state?.map, playerPosition, combat) ?? playerPosition ?? null)
    : null;

  useEffect(() => {
    const wasInCombat = prevInCombatRef.current;
    prevInCombatRef.current = inCombat;
    if (!isInitialized || !cameraReadyRef.current || wasInCombat === inCombat) return;
    if (hideBoardTimerRef.current !== null) {
      clearTimeout(hideBoardTimerRef.current);
      hideBoardTimerRef.current = null;
    }
    const camera = cameraRef.current;
    if (!inCombat) {
      if (preCombatCameraRef.current) {
        const saved = preCombatCameraRef.current;
        preCombatCameraRef.current = null;
        camera.targetZoom = saved.zoom;
        camera.targetCenter.x = saved.centerX;
        camera.targetCenter.y = saved.centerY;
        if (isUndoTransition || prefersReducedMotion() || isSoftwareWebGLRenderer()) {
          camera.zoom = saved.zoom;
          camera.center.x = saved.centerX;
          camera.center.y = saved.centerY;
        }
        clampCameraCenter(camera);
      }
      return;
    }

    const skipPlunge =
      prefersReducedMotion() ||
      isSoftwareWebGLRenderer() ||
      isUndoTransition;
    if (skipPlunge) {
      preCombatCameraRef.current = null;
      return;
    }

    preCombatCameraRef.current = {
      centerX: camera.center.x,
      centerY: camera.center.y,
      zoom: camera.zoom,
    };
    const targetZoom = Math.min(CAMERA_MAX_ZOOM, Math.max(camera.zoom * 1.35, 1.32));
    camera.targetZoom = targetZoom;
    if (combatFocusHex) {
      const focusPx = hexToPixel(combatFocusHex);
      camera.targetCenter.x = focusPx.x;
      camera.targetCenter.y = focusPx.y;
      const particleManager = particleManagerRef.current;
      const layers = layersRef.current;
      if (particleManager && layers) {
        particleManager.conquestBurst(layers.particles, focusPx);
        particleManager.magicSparkles(layers.particles, focusPx);
      }
    }
    clampCameraCenter(camera);
  }, [isInitialized, inCombat, combatFocusHex, isUndoTransition, cameraRef, cameraReadyRef]);

  useEffect(() => {
    if (!isInitialized) return;
    const world = worldRef.current;
    const background = backgroundRef.current;
    if (hideBoardTimerRef.current !== null) {
      clearTimeout(hideBoardTimerRef.current);
      hideBoardTimerRef.current = null;
    }

    if (!inCombat) {
      if (world && isIntroComplete) {
        world.visible = true;
      }
      if (background) {
        background.getContainer().visible = true;
      }
      return;
    }

    // Keep the live map visible during the gentle plunge until the battleground vignette covers it.
    if (
      prefersReducedMotion() ||
      isSoftwareWebGLRenderer() ||
      !isIntroComplete ||
      isUndoTransition
    ) {
      if (world && isIntroComplete) world.visible = false;
      if (background) background.getContainer().visible = false;
      return;
    }

    hideBoardTimerRef.current = setTimeout(() => {
      hideBoardTimerRef.current = null;
      if (worldRef.current) worldRef.current.visible = false;
      if (backgroundRef.current) backgroundRef.current.getContainer().visible = false;
    }, COMBAT_BOARD_HIDE_DELAY_MS);

    return () => {
      if (hideBoardTimerRef.current !== null) {
        clearTimeout(hideBoardTimerRef.current);
        hideBoardTimerRef.current = null;
      }
    };
  }, [isInitialized, inCombat, isIntroComplete, isUndoTransition]);

  /**
   * Handle tooltip hover events from hex overlays.
   * Disabled when an overlay is active, while drag-panning the map,
   * while a hand card is hovered, or when a DOM UI surface sits above the canvas.
   */
  const isOverlayActiveRef = useRef(isOverlayActive);
  const pointerSurfaceRef = useRef<BoardPointerSurface>("canvas");
  const rawHoveredHexEventRef = useRef<HexHoverEvent | null>(null);

  // Interactive layer updates
  const mapHexes = state?.map.hexes ?? null;
  const renderedEpochRef = useRef<number | null>(null);
  const introStatusRef = useRef({ phase: introPhase, isIntroComplete, isBoardLoading: isLoading });
  const boardSnapshotRef = useRef<{
    mapHexes: typeof mapHexes;
    playerPosition: HexCoord | null;
    getMoveHighlight: typeof getMoveHighlight;
  }>({ mapHexes, playerPosition: playerPosition ?? null, getMoveHighlight });
  const hoverRenderStateRef = useRef({
    isInitialized,
    isIntroComplete,
    playerPosition: playerPosition ?? null,
    validMoveTargets,
    reachableHexes,
    isNight,
  });

  const boardReadyFiredRef = useRef(false);
  useEffect(() => {
    if (!isInitialized || isLoading || boardReadyFiredRef.current) return;
    boardReadyFiredRef.current = true;
    onBoardReady?.();
  }, [isInitialized, isLoading, onBoardReady]);

  useEffect(() => {
    introStatusRef.current = { phase: introPhase, isIntroComplete, isBoardLoading: isLoading };
  }, [introPhase, isIntroComplete, isLoading]);

  useEffect(() => {
    boardSnapshotRef.current = { mapHexes, playerPosition: playerPosition ?? null, getMoveHighlight };
  }, [mapHexes, playerPosition, getMoveHighlight]);

  useEffect(() => {
    hoverRenderStateRef.current = {
      isInitialized,
      isIntroComplete,
      playerPosition: playerPosition ?? null,
      validMoveTargets,
      reachableHexes,
      isNight,
    };
  }, [isInitialized, isIntroComplete, playerPosition, validMoveTargets, reachableHexes, isNight]);

  const hoveredHexRef = useRef<HexCoord | null>(null);
  const prevHoveredHexRef = useRef<HexCoord | null>(null);

  const getBoardHoverBlockState = useCallback(
    () => ({
      isOverlayActive: isOverlayActiveRef.current,
      isDragging: isDraggingRef.current,
      pointerSurface: pointerSurfaceRef.current,
      isExternalSuppressed: Boolean(boardHoverSuppression?.isSuppressed()),
    }),
    [isDraggingRef, boardHoverSuppression],
  );

  const applyHexHoverVisual = useCallback((nextHex: HexCoord | null) => {
    const prevHex = hoveredHexRef.current;
    const prevKey = prevHex ? hexKey(prevHex) : null;
    const nextKey = nextHex ? hexKey(nextHex) : null;
    if (prevKey === nextKey) return;

    hoveredHexRef.current = nextHex;
    const {
      isInitialized: ready,
      isIntroComplete: introDone,
      playerPosition: heroPos,
      validMoveTargets: moves,
      reachableHexes: reachable,
      isNight: night,
    } = hoverRenderStateRef.current;
    const layers = layersRef.current;
    if (!ready || !introDone || !layers) return;

    updateHexOverlayHover(layers, prevHoveredHexRef.current, nextHex);
    prevHoveredHexRef.current = nextHex;
    const { path, isTerminal } = computeHexPathPreview(nextHex, heroPos, moves, reachable);
    renderPathPreview(layers, path, isTerminal, night);
  }, []);

  const syncBlockedHoverState = useCallback(() => {
    const blockState = getBoardHoverBlockState();
    if (shouldBlockBoardHover(blockState)) {
      applyHexHoverVisual(null);
      if (shouldDismissHexTooltipOnBlock(blockState)) {
        tooltipBridgeRef.current?.dismiss();
      }
      return;
    }

    const pending = rawHoveredHexEventRef.current;
    if (!pending) return;
    if (!boardSnapshotRef.current.mapHexes?.[hexKey(pending.coord)]) return;

    let { screenPos, screenHexRadius } = pending;
    const world = worldRef.current;
    if (world && !world.destroyed) {
      const hexWorldPos = hexToPixel(pending.coord);
      const globalPos = world.toGlobal(hexWorldPos);
      const globalEdgePos = world.toGlobal({
        x: hexWorldPos.x + (HEX_SIZE * Math.sqrt(3)) / 2,
        y: hexWorldPos.y,
      });
      screenPos = { x: globalPos.x, y: globalPos.y };
      screenHexRadius = globalEdgePos.x - globalPos.x;
    }

    applyHexHoverVisual(pending.coord);
    tooltipBridgeRef.current?.enter(pending.coord, screenPos, screenHexRadius);
  }, [getBoardHoverBlockState, applyHexHoverVisual]);

  useEffect(() => {
    isOverlayActiveRef.current = isOverlayActive;
    syncBlockedHoverState();
  }, [isOverlayActive, syncBlockedHoverState]);

  useEffect(() => {
    if (!boardHoverSuppression) return;
    return boardHoverSuppression.subscribe(() => {
      syncBlockedHoverState();
    });
  }, [boardHoverSuppression, syncBlockedHoverState]);

  useEffect(() => {
    if (!isInitialized) return;
    const handleDocumentPointerMove = (event: PointerEvent) => {
      const nextSurface = classifyBoardPointerTarget(event.target, appRef.current?.canvas);
      if (nextSurface === pointerSurfaceRef.current) return;
      pointerSurfaceRef.current = nextSurface;
      syncBlockedHoverState();
    };
    document.addEventListener("pointermove", handleDocumentPointerMove, { passive: true });
    return () => {
      document.removeEventListener("pointermove", handleDocumentPointerMove);
    };
  }, [isInitialized, syncBlockedHoverState]);

  const handleHexHoverWithPos = useCallback(
    (event: HexHoverEvent | null) => {
      if (!event) {
        rawHoveredHexEventRef.current = null;
        tooltipBridgeRef.current?.leave();
        return;
      }

      if (event.nativeTarget !== undefined) {
        pointerSurfaceRef.current = classifyBoardPointerTarget(
          event.nativeTarget,
          appRef.current?.canvas,
        );
      }
      rawHoveredHexEventRef.current = event;

      const blockState = getBoardHoverBlockState();
      if (shouldBlockBoardHover(blockState)) {
        if (shouldDismissHexTooltipOnBlock(blockState)) {
          tooltipBridgeRef.current?.dismiss();
        }
        return;
      }

      tooltipBridgeRef.current?.enter(event.coord, event.screenPos, event.screenHexRadius);
    },
    [getBoardHoverBlockState],
  );

  /**
   * Imperative Pixi hex hover + path preview handler: updates hover highlight and
   * route preview directly on the canvas with ZERO React state updates or re-renders.
   */
  const handleHexHoverImperative = useCallback(
    (nextHex: HexCoord | null, nativeTarget?: EventTarget | null) => {
      if (nextHex !== null && nativeTarget !== undefined) {
        pointerSurfaceRef.current = classifyBoardPointerTarget(
          nativeTarget,
          appRef.current?.canvas,
        );
      }
      if (nextHex !== null && shouldBlockBoardHover(getBoardHoverBlockState())) {
        applyHexHoverVisual(null);
        return;
      }
      applyHexHoverVisual(nextHex);
    },
    [getBoardHoverBlockState, applyHexHoverVisual],
  );

  // Heavy topology/legal-action layer rebuild (does NOT rerun on hex hover or tooltip changes)
  useEffect(() => {
    if (!isInitialized || !mapHexes || !layersRef.current) return;

    const layers = layersRef.current;

    if (!isIntroComplete) {
      for (const child of layers.hexOverlays.removeChildren()) {
        child.destroy({ children: true });
      }
      prevHoveredHexRef.current = null;
      return;
    }

    // Use ref for the actual hex keys (updated synchronously)
    const excludeHexes = revealingHexKeysRef.current.size > 0
      ? revealingHexKeysRef.current
      : undefined;

    renderHexOverlays(
      layers,
      mapHexes,
      getMoveHighlight,
      hoveredHexRef.current,
      handleHexClick,
      handleHexHoverImperative,
      handleHexHoverWithPos,
      debugDisplaySettings.showCoordinates,
      excludeHexes,
      handleOpenSitePanel,
      debugDisplaySettings.showTileNames,
      isNight
    );
    prevHoveredHexRef.current = hoveredHexRef.current;

    renderGhostHexes(layers, exploreTargets, handleExploreClick, isNight);
    renderReachabilityBoundary(
      layers,
      reachableHexes,
      validMoveTargets,
      player?.position ?? null,
      debugDisplaySettings.showBoundaryEdges,
      isNight
    );
    renderedEpochRef.current = epoch;
  }, [
    isInitialized,
    isIntroComplete,
    mapHexes,
    epoch,
    getMoveHighlight,
    handleHexClick,
    handleHexHoverImperative,
    handleExploreClick,
    exploreTargets,
    reachableHexes,
    validMoveTargets,
    player?.position,
    handleHexHoverWithPos,
    debugDisplaySettings.showCoordinates,
    debugDisplaySettings.showBoundaryEdges,
    debugDisplaySettings.showTileNames,
    revealingHexKeysRef, // Ref is stable, added for exhaustive-deps compliance
    revealingUpdateCounter, // Force re-run when revealing state changes
    handleOpenSitePanel,
    isNight,
  ]);

  // Keep path preview synchronized if legal movement targets or Day/Night change while hovered
  useEffect(() => {
    if (!isInitialized || !isIntroComplete || !layersRef.current) return;

    const layers = layersRef.current;
    const { path, isTerminal } = computeHexPathPreview(
      hoveredHexRef.current,
      playerPosition ?? null,
      validMoveTargets,
      reachableHexes,
    );
    renderPathPreview(layers, path, isTerminal, isNight);
  }, [isInitialized, isIntroComplete, playerPosition, validMoveTargets, reachableHexes, isNight]);

  useEffect(() => {
    if (!IS_E2E_BRIDGE_ENABLED) return;
    const unsubIntro = registerE2EIntroProvider(() => ({ ...introStatusRef.current }));
    const unsubBoard = registerE2EBoardProvider(() => {
      const app = appRef.current;
      const world = worldRef.current;
      const rect = app?.canvas?.getBoundingClientRect();
      const screen = app?.screen;
      const snapshot = boardSnapshotRef.current;
      const toViewport = (coord: HexCoord) => {
        if (!world || !rect || !screen) return null;
        const globalPos = world.toGlobal(hexToPixel(coord));
        return canvasPointToViewportPoint(rect, screen, globalPos.x, globalPos.y);
      };
      const heroViewportPoint = snapshot.playerPosition ? toViewport(snapshot.playerPosition) : null;
      const hexTargets = snapshot.mapHexes
        ? Object.keys(snapshot.mapHexes)
            .sort()
            .flatMap((key) => {
              const hex = snapshot.mapHexes?.[key];
              if (!hex) return [];
              const viewportPoint = toViewport(hex.coord);
              if (!viewportPoint) return [];
              const highlight = snapshot.getMoveHighlight(hex.coord);
              return [{
                key,
                q: hex.coord.q,
                r: hex.coord.r,
                isReachable: highlight.type !== "none",
                isAdjacent: highlight.type === "adjacent",
                viewportPoint,
              }];
            })
        : [];
      return {
        renderedEpoch: renderedEpochRef.current,
        isSettling:
          (animationManagerRef.current?.activeCount ?? 0) > 0 ||
          revealingHexKeysRef.current.size > 0,
        heroCoord: snapshot.playerPosition
          ? { q: snapshot.playerPosition.q, r: snapshot.playerPosition.r }
          : null,
        heroViewportPoint,
        hexTargets,
      };
    });
    let latchedGlError: number | null = null;
    const unsubRenderer = registerE2ERendererProvider(() => {
      const app = appRef.current;
      const renderer = app?.renderer as
        | { type?: number; gl?: WebGLRenderingContext }
        | undefined;
      const gl = renderer?.gl ?? null;
      if (gl && (latchedGlError === null || latchedGlError === 0)) {
        const currentError = gl.getError();
        if (currentError !== 0 || latchedGlError === null) {
          latchedGlError = currentError;
        }
      }
      return {
        rendererType: typeof renderer?.type === "number" ? renderer.type : null,
        maxTextureSize: gl ? (gl.getParameter(gl.MAX_TEXTURE_SIZE) as number) : null,
        glError: latchedGlError,
        placeholderTexturesDetected: getPlaceholderFallbackCount(),
      };
    });
    return () => {
      unsubIntro();
      unsubBoard();
      unsubRenderer();
    };
  }, [revealingHexKeysRef]);

  return (
    <>
      <div
        ref={containerRef}
        className="hex-grid"
        style={{
          width: "100%",
          height: "100%",
          overflow: "hidden",
        }}
        tabIndex={0}
        data-testid="pixi-hex-grid"
      />

      {/* Loading overlay - shown while assets are loading (suppressed under LaunchCurtain) */}
      {isLoading && !suppressLoadingOverlay && (
        <div
          data-testid="pixi-loading-overlay"
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: "var(--table-deep)",
            zIndex: 100,
            pointerEvents: "none",
          }}
        >
          <div
            style={{
              color: "var(--text-primary)",
              fontSize: "max(1.4rem, 3vw)",
              fontFamily: "var(--font-title)",
              animation: "pulse-opacity 2.5s ease-in-out infinite",
            }}
          >
            Setting up the map
          </div>
          <style>{`
            @keyframes pulse-opacity {
              0%, 100% { opacity: 0.6; }
              50% { opacity: 1; }
            }
          `}</style>
        </div>
      )}

      <HexTooltipController
        bridgeRef={tooltipBridgeRef}
        enabled={isIntroComplete && !isOverlayActive && !isSitePanelOpen}
        playerPosition={playerPosition ?? null}
        localPlayerId={myPlayerId}
        validMoveTargets={validMoveTargets}
      />

      {/* Site Panel - detailed site information panel (scouting or on-site inspection) */}
      <SitePanel
        isOpen={isSitePanelOpen}
        siteOptions={null}
        hex={sitePanelHex ? state?.map.hexes[hexKey(sitePanelHex)] ?? null : null}
        onClose={handleCloseSitePanel}
        isArrivalMode={false}
        isPlayerHere={
          sitePanelHex != null &&
          player?.position != null &&
          hexKey(sitePanelHex) === hexKey(player.position)
        }
        isInteractingHere={
          sitePanelHex != null &&
          player?.position != null &&
          hexKey(sitePanelHex) === hexKey(player.position) &&
          Boolean(player.isInteracting)
        }
        timeOfDay={state?.timeOfDay}
        onNavigateToUnitOffer={handleOpenUnitOffer}
        canHealNow={
          isMyTurn &&
          siteInfo.canHealAtSite &&
          sitePanelHex != null &&
          player?.position != null &&
          hexKey(sitePanelHex) === hexKey(player.position)
        }
        onOpenHealing={onOpenHealing}
        blockedInteractionReason={getSitePanelBlockedReason(
          sitePanelHex,
          player?.position,
          blockedSiteReason,
        )}
      />

      {/* Site Action List - compact action menu on Space key */}
      {showSiteActionList && actionListPosition && canOpenSiteActionList && (
        <SiteActionList
          siteInfo={siteInfo}
          blockedReason={blockedSiteReason}
          hasSiteDetails={currentSite !== null}
          position={actionListPosition}
          onAction={handleSiteAction}
          onClose={handleCloseSiteActionList}
        />
      )}
    </>
  );
});
