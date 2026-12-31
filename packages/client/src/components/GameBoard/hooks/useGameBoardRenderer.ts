/**
 * Coordinator hook for PixiJS game board rendering.
 *
 * Delegates stage responsibilities to focused modules in this directory:
 * - `useBoardTimers`: session-scoped timers and cancellation
 * - `boardCameraFraming`: initial framing and exploration bounds expansion
 * - `boardFlipPlanning`: tile/flip planning and coordinated enemy/ruins flip barriers
 * - `boardExplorationCinematic`: 3-step exploration camera sequence factory
 * - `boardIntroStage`: first-load theatrical intro and safe cancellation/fallback
 * - `useHeroTokenRenderer`: hero container rendering separated from map rebuilds
 * - `boardRenderState`: deterministic render signatures and layer diffing
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { MutableRefObject, RefObject } from "react";
import type { Application, Container } from "pixi.js";
import type {
  HexCoord,
  TimeOfDay,
} from "@mage-knight/shared";
import { SITE_PORTAL, TIME_OF_DAY_NIGHT, hexKey } from "@mage-knight/shared";
import type {
  ClientMapState,
  ClientPlayer,
  ClientPursuingEnemy,
} from "../../../rust";
import type { CinematicSequence } from "../../../contexts/CinematicContext";
import type { AnimationEvent } from "../../../contexts/AnimationDispatcherContext";
import type { PixelPosition, CameraState } from "../pixi/types";
import { HEX_SIZE } from "../pixi/types";
import {
  AnimationManager,
  Easing,
  HERO_MOVE_DURATION_MS,
} from "../pixi/animations";
import { ParticleManager } from "../pixi/particles";
import { BackgroundAtmosphere } from "../pixi/background";
import { hexToPixel } from "../pixi/hexMath";
import type { WorldLayers } from "../pixi/types";
import { playSound } from "../../../utils/audioManager";
import {
  DEV_WORLD_VFX_CONQUEST_STAMP,
  DEV_WORLD_VFX_DAY_TO_NIGHT,
  DEV_WORLD_VFX_HERO_STEP,
  DEV_WORLD_VFX_LEVEL_UP,
  DEV_WORLD_VFX_NIGHT_TO_DAY,
  DEV_WORLD_VFX_TILE_REVEAL,
  subscribeDevWorldVfxPreview,
} from "../../../utils/devWorldVfxPreview";
import { prefersReducedMotion } from "../../../utils/reducedMotion";
import {
  applyScreenShake,
  renderTiles,
  renderCityMarkers,
  renderOverlayTiles,
  renderWalls,
  renderEnemies,
  renderPursuingEnemies,
  renderRuinsTokens,
  renderShieldTokens,
  collectNewlyStampedShieldKeys,
  previewConquestShieldStamp,
  renderSiteMarkers,
  computeSiteMarkersSignature,
  renderBoardShape,
  type ExploreTarget,
  type EnemyFlipTarget,
  type RuinsFlipTarget,
} from "../pixi/rendering";
import { preloadIntroAssets } from "../pixi/preloadIntroAssets";
import {
  INCOMPLETE_LAYER_SIGNATURE,
  computeHeroRenderSignature,
  computeMapRenderSignatures,
  computeShieldRenderKey,
  planBoardLayerUpdates,
  resolvePostRenderMapSignatures,
  resolvePostRenderShieldKey,
  shouldDeferEnemiesToTileReveal,
  shouldRenderShieldLayer,
  type MapRenderSignatures,
} from "./boardRenderState";
import { useBoardTimers } from "./useBoardTimers";
import {
  expandCameraBoundsForTiles,
  initializeBoardCamera,
} from "./boardCameraFraming";
import {
  buildRenderPlan,
  collectAdjacentFlipTargets,
  collectRevealedEnemies,
  collectRevealedRuins,
  collectTileHexKeys,
  reconcilePendingFlips,
  schedulePendingFlipSequences,
} from "./boardFlipPlanning";
import {
  EXPLORATION_FLIP_DELAY_MS,
  createExplorationCinematic,
} from "./boardExplorationCinematic";
import {
  createIntroSettler,
  runBoardIntroStage,
  type BoardIntroStageHandle,
} from "./boardIntroStage";
import { useHeroTokenRenderer } from "./useHeroTokenRenderer";

interface UseGameBoardRendererParams {
  isInitialized: boolean;
  map: ClientMapState | null;
  players: readonly ClientPlayer[] | null;
  pursuingEnemies?: readonly ClientPursuingEnemy[];
  timeOfDay: TimeOfDay | null;
  myPlayerId: string | null;
  exploreTargets: ExploreTarget[];
  appRef: RefObject<Application | null>;
  layersRef: RefObject<WorldLayers | null>;
  worldRef: RefObject<Container | null>;
  animationManagerRef: RefObject<AnimationManager | null>;
  particleManagerRef: RefObject<ParticleManager | null>;
  backgroundRef: RefObject<BackgroundAtmosphere | null>;
  heroContainersRef: MutableRefObject<Map<string, Container>>;
  cameraRef: MutableRefObject<CameraState>;
  hasCenteredOnHeroRef: MutableRefObject<boolean>;
  cameraReadyRef: MutableRefObject<boolean>;
  centerAndApplyCamera: (worldPos: PixelPosition, instant?: boolean) => void;
  emitAnimationEvent: (event: AnimationEvent) => void;
  startIntro: (tileCount: number, enemyCount: number) => void;
  isInCinematic: boolean;
  playCinematic: (sequence: CinematicSequence) => void;
  onHeroRightClick?: () => void;
}

interface UseGameBoardRendererReturn {
  isLoading: boolean;
  revealingHexKeysRef: RefObject<Set<string>>;
  revealingUpdateCounter: number;
  resetRenderer: () => void;
}

export function useGameBoardRenderer({
  isInitialized,
  map,
  players,
  pursuingEnemies = [],
  timeOfDay,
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
  onHeroRightClick,
}: UseGameBoardRendererParams): UseGameBoardRendererReturn {
  const [isLoading, setIsLoading] = useState(true);

  const prevHeroPositionsRef = useRef<Map<string, HexCoord>>(new Map());
  const prevHeroVisualKeysRef = useRef<Map<string, string>>(new Map());
  const prevMapSignaturesRef = useRef<MapRenderSignatures | null>(null);
  const lastRenderedShieldKeyRef = useRef<string | null>(null);
  const prevShieldCountsRef = useRef<Map<string, number> | null>(null);
  const introPlayedRef = useRef(false);
  const introInProgressRef = useRef(false);
  const prevTileCountRef = useRef(0);
  const knownTileIdsRef = useRef<Set<string>>(new Set());
  const revealedEnemyTokenIdsRef = useRef<Map<string, string>>(new Map());
  const pendingFlipTokenIdsRef = useRef<Set<string>>(new Set());
  const pendingFlipTargetsRef = useRef<EnemyFlipTarget[]>([]);
  const revealedRuinsHexKeysRef = useRef<Map<string, string>>(new Map());
  const pendingRuinsFlipHexKeysRef = useRef<Set<string>>(new Set());
  const pendingRuinsFlipTargetsRef = useRef<RuinsFlipTarget[]>([]);
  const flipAnimationInProgressRef = useRef(false);
  const hasDeferredUpdateDuringFlipRef = useRef(false);
  const hasDeferredHeroUpdateDuringIntroRef = useRef(false);
  const hasDeferredBoardShapeUpdateDuringIntroRef = useRef(false);
  const hasSyncedTimeOfDayRef = useRef(false);
  const { sessionIdRef, scheduleTimer, cancelTimer, bumpSession } = useBoardTimers();

  const revealingHexKeysRef = useRef<Set<string>>(new Set());
  const [revealingUpdateCounter, setRevealingUpdateCounter] = useState(0);
  const [postFlipUpdateCounter, setPostFlipUpdateCounter] = useState(0);
  const [postIntroHeroCounter, setPostIntroHeroCounter] = useState(0);
  const [postIntroBoardShapeCounter, setPostIntroBoardShapeCounter] = useState(0);

  const isNight = timeOfDay === TIME_OF_DAY_NIGHT;
  const mapSignatures = useMemo(
    () => computeMapRenderSignatures(map, pursuingEnemies),
    [map, pursuingEnemies]
  );
  const mapRenderSignature = mapSignatures.combined;
  const siteMarkersSignature = useMemo(
    () => computeSiteMarkersSignature(map, isNight),
    [map, isNight]
  );
  const shieldRenderKey = useMemo(
    () => computeShieldRenderKey(mapSignatures.shields, players),
    [mapSignatures.shields, players]
  );
  const hasHeroRightClick = Boolean(onHeroRightClick);
  const heroRenderSignature = useMemo(
    () => computeHeroRenderSignature(players, myPlayerId, hasHeroRightClick),
    [players, myPlayerId, hasHeroRightClick]
  );

  // Store latest non-triggering values in refs so map/hero effects only run when their visual signatures change
  const latestMapRef = useRef(map);
  const latestIsNightRef = useRef(isNight);
  const latestMapSignaturesRef = useRef(mapSignatures);
  const latestShieldRenderKeyRef = useRef(shieldRenderKey);
  const latestPlayersRef = useRef(players);
  const latestPursuingEnemiesRef = useRef(pursuingEnemies);
  const latestMyPlayerIdRef = useRef(myPlayerId);
  const exploreTargetsRef = useRef(exploreTargets);
  const isInCinematicRef = useRef(isInCinematic);
  const playCinematicRef = useRef(playCinematic);
  const onHeroRightClickRef = useRef(onHeroRightClick);
  const hasHeroRightClickRef = useRef(hasHeroRightClick);

  // Sync refs in an effect declared before the map/hero effects so they see fresh values on commit
  useEffect(() => {
    latestMapRef.current = map;
    latestIsNightRef.current = isNight;
    latestMapSignaturesRef.current = mapSignatures;
    latestShieldRenderKeyRef.current = shieldRenderKey;
    latestPlayersRef.current = players;
    latestPursuingEnemiesRef.current = pursuingEnemies;
    latestMyPlayerIdRef.current = myPlayerId;
    exploreTargetsRef.current = exploreTargets;
    isInCinematicRef.current = isInCinematic;
    playCinematicRef.current = playCinematic;
    onHeroRightClickRef.current = onHeroRightClick;
    hasHeroRightClickRef.current = hasHeroRightClick;
  }, [
    map,
    isNight,
    mapSignatures,
    shieldRenderKey,
    players,
    pursuingEnemies,
    myPlayerId,
    exploreTargets,
    isInCinematic,
    playCinematic,
    onHeroRightClick,
    hasHeroRightClick,
  ]);

  const handleHeroRightClickStable = useCallback(() => {
    onHeroRightClickRef.current?.();
  }, []);

  const resetRenderer = useCallback(() => {
    bumpSession();
    revealingHexKeysRef.current = new Set();
    prevMapSignaturesRef.current = null;
    lastRenderedShieldKeyRef.current = null;
    prevShieldCountsRef.current = null;
    prevHeroPositionsRef.current = new Map();
    prevHeroVisualKeysRef.current = new Map();
    introInProgressRef.current = false;
    flipAnimationInProgressRef.current = false;
    hasDeferredUpdateDuringFlipRef.current = false;
    hasDeferredHeroUpdateDuringIntroRef.current = false;
    hasDeferredBoardShapeUpdateDuringIntroRef.current = false;
    hasSyncedTimeOfDayRef.current = false;
    pendingFlipTokenIdsRef.current = new Set();
    pendingFlipTargetsRef.current = [];
    revealedRuinsHexKeysRef.current = new Map();
    pendingRuinsFlipHexKeysRef.current = new Set();
    pendingRuinsFlipTargetsRef.current = [];
    if (!introPlayedRef.current) {
      prevTileCountRef.current = 0;
      knownTileIdsRef.current = new Set();
    }
    setRevealingUpdateCounter((c) => c + 1);
  }, [bumpSession]);

  useEffect(() => {
    if (!isInitialized || !timeOfDay || !backgroundRef.current) return;
    const isInitialSync = !hasSyncedTimeOfDayRef.current;
    hasSyncedTimeOfDayRef.current = true;
    backgroundRef.current.setNight(timeOfDay === TIME_OF_DAY_NIGHT, {
      immediate: isInitialSync,
    });
  }, [isInitialized, timeOfDay, backgroundRef]);

  // Dev-only World & Milestone VFX preview listener (idle unless PlaytestTab dispatches).
  useEffect(() => {
    if (!isInitialized) return;
    return subscribeDevWorldVfxPreview((kind) => {
      if (kind === DEV_WORLD_VFX_DAY_TO_NIGHT || kind === DEV_WORLD_VFX_NIGHT_TO_DAY) {
        backgroundRef.current?.setNight(kind === DEV_WORLD_VFX_DAY_TO_NIGHT, { immediate: false });
        return;
      }

      const layers = layersRef.current;
      const world = worldRef.current;
      const animManager = animationManagerRef.current;
      const particleManager = particleManagerRef.current;
      const currentPlayers = latestPlayersRef.current ?? [];
      const activePlayer =
        currentPlayers.find((p) => p.id === latestMyPlayerIdRef.current) ?? currentPlayers[0];
      const heroCoord = activePlayer?.position ?? { q: 0, r: 0 };
      const heroPixel = hexToPixel(heroCoord);

      if (kind === DEV_WORLD_VFX_CONQUEST_STAMP && layers) {
        const hexes = latestMapRef.current?.hexes ?? {};
        // Prefer an on-map site hex close to the hero so the stamp is centered in view, else hero hex.
        let targetPixel = heroPixel;
        let bestDist = Infinity;
        for (const hex of Object.values(hexes)) {
          if (!hex.site || hex.site.siteType === SITE_PORTAL) continue;
          const p = hexToPixel(hex.coord);
          const d = Math.hypot(p.x - heroPixel.x, p.y - heroPixel.y);
          if (d < bestDist && d <= 260) {
            bestDist = d;
            targetPixel = p;
          }
        }
        playSound("conquestStamp");
        previewConquestShieldStamp(
          layers,
          targetPixel,
          activePlayer?.id ?? "player_0",
          currentPlayers,
          animManager,
          particleManager,
        );
      } else if (kind === DEV_WORLD_VFX_HERO_STEP && layers) {
        playSound("heroStep");
        const heroContainer = activePlayer
          ? heroContainersRef.current.get(activePlayer.id)
          : undefined;
        if (heroContainer && !heroContainer.destroyed && animManager && !prefersReducedMotion()) {
          const restoreScale = () => {
            if (!heroContainer.destroyed) heroContainer.scale.set(1, 1);
          };
          animManager.animate(`dev-preview-hero-hop-${activePlayer?.id ?? "hero"}`, heroContainer, {
            duration: HERO_MOVE_DURATION_MS,
            easing: Easing.easeOutQuad,
            onUpdate: (p) => {
              if (!heroContainer.destroyed) {
                const hop = Math.sin(p * Math.PI);
                heroContainer.scale.set(1 + hop * 0.075);
              }
            },
            onCancel: restoreScale,
            onComplete: () => {
              restoreScale();
              if (particleManager && !layers.particles.destroyed) {
                particleManager.miniDustBurst(
                  layers.particles,
                  heroPixel,
                  Math.round(HEX_SIZE * 0.72),
                  undefined,
                  {
                    warmOchre: true,
                    maxLifeMs: 400,
                    baseCount: 10,
                  },
                );
              }
            },
          });
        } else if (particleManager && !layers.particles.destroyed) {
          particleManager.miniDustBurst(
            layers.particles,
            heroPixel,
            Math.round(HEX_SIZE * 0.72),
            undefined,
            {
              warmOchre: true,
              maxLifeMs: 400,
              baseCount: 10,
            },
          );
        }
      } else if (kind === DEV_WORLD_VFX_TILE_REVEAL && layers && world) {
        playSound("tileReveal");
        if (particleManager && !layers.particles.destroyed) {
          particleManager.dustBurst(layers.particles, heroPixel);
        }
        applyScreenShake(world, 6, 200);
      } else if (kind === DEV_WORLD_VFX_LEVEL_UP && layers) {
        if (particleManager && !layers.ui.destroyed) {
          particleManager.levelUpBurst(layers.ui, heroPixel);
        }
      }
    });
  }, [
    isInitialized,
    backgroundRef,
    layersRef,
    worldRef,
    animationManagerRef,
    particleManagerRef,
    heroContainersRef,
  ]);

  // Trigger Diablo 3-style golden Level Up pillar + shockwave on the hero token when the local player levels up.
  const prevHeroLevelRef = useRef<{ readonly playerId: string; readonly level: number } | null>(null);
  useEffect(() => {
    if (!isInitialized) return;
    const activePlayer =
      (players ?? []).find((p) => p.id === myPlayerId) ?? (players ?? [])[0] ?? null;
    if (!activePlayer) {
      prevHeroLevelRef.current = null;
      return;
    }
    const prev = prevHeroLevelRef.current;
    prevHeroLevelRef.current = { playerId: activePlayer.id, level: activePlayer.level };
    if (!prev || prev.playerId !== activePlayer.id || activePlayer.level <= prev.level) {
      return;
    }
    const layers = layersRef.current;
    const particleManager = particleManagerRef.current;
    if (layers && !layers.ui.destroyed && particleManager && activePlayer.position) {
      particleManager.levelUpBurst(layers.ui, hexToPixel(activePlayer.position));
    }
  }, [isInitialized, players, myPlayerId, layersRef, particleManagerRef]);

  // Map render effect: only re-runs when map structure, tiles, slots, enemies, or shields actually change
  useEffect(() => {
    const currentMap = latestMapRef.current;
    if (!isInitialized || !currentMap || !layersRef.current || !worldRef.current) return;

    let cancelled = false;
    const sessionId = sessionIdRef.current;
    let introStage: BoardIntroStageHandle | null = null;

    const layers = layersRef.current;
    const world = worldRef.current;
    const animManager = animationManagerRef.current;
    const particleManager = particleManagerRef.current;
    const currentSignatures = latestMapSignaturesRef.current;
    const currentShieldRenderKey = latestShieldRenderKeyRef.current;
    const currentPlayers = latestPlayersRef.current ?? [];
    const currentMyPlayerId = latestMyPlayerIdRef.current;
    const localPlayer = currentPlayers.find((p) => p.id === currentMyPlayerId) ?? null;
    const heroPosition = localPlayer?.position ?? null;

    const wasFlipInProgress = flipAnimationInProgressRef.current;
    if (wasFlipInProgress) {
      hasDeferredUpdateDuringFlipRef.current = true;
    }

    const plan = buildRenderPlan(currentMap.tiles, prevTileCountRef, knownTileIdsRef);
    const { isFirstLoad, shouldPlayTileIntro, isExploration, newTiles } = plan;

    const willPlayIntro =
      shouldPlayTileIntro &&
      Boolean(animManager) &&
      Boolean(particleManager) &&
      !introPlayedRef.current;

    if (willPlayIntro) {
      // Prevent hero effect in the same commit from rendering heroes prematurely at alpha=1
      introInProgressRef.current = true;
      // Pre-register starting tiles so updates arriving during the 1.25s intro fade/pause don't trigger bogus exploration
      for (const tile of currentMap.tiles) {
        if (tile.tileId) {
          knownTileIdsRef.current.add(tile.tileId);
        }
      }
    }

    const isSessionEnded = () => sessionIdRef.current !== sessionId || !layersRef.current;

    const startPendingFlips = (
      targetLayers: WorldLayers,
      targetAnimManager: AnimationManager,
      targetParticleManager: ParticleManager,
      delayMs: number
    ) => {
      schedulePendingFlipSequences({
        layersRef,
        layers: targetLayers,
        animManager: targetAnimManager,
        particleManager: targetParticleManager,
        delayMs,
        sessionId,
        sessionIdRef,
        latestMapRef,
        scheduleTimer,
        pendingFlipTokenIdsRef,
        pendingFlipTargetsRef,
        pendingRuinsFlipHexKeysRef,
        pendingRuinsFlipTargetsRef,
        flipAnimationInProgressRef,
        hasDeferredUpdateDuringFlipRef,
        prevMapSignaturesRef,
        onDeferredCatchUp: () => setPostFlipUpdateCounter((c) => c + 1),
      });
    };

    if (isExploration && !isInCinematicRef.current) {
      const newTile = newTiles[0];
      const newTilePosition = newTile ? hexToPixel(newTile.centerCoord) : null;
      const heroPixelPosition = heroPosition ? hexToPixel(heroPosition) : null;

      const newHexKeysImmediate = collectTileHexKeys(newTiles);
      revealingHexKeysRef.current = newHexKeysImmediate;
      setRevealingUpdateCounter((c) => c + 1);

      if (!wasFlipInProgress) {
        const adjacentFlipTargets = collectAdjacentFlipTargets(
          currentMap.hexes,
          newHexKeysImmediate,
          revealedEnemyTokenIdsRef.current
        );

        if (adjacentFlipTargets.length > 0) {
          pendingFlipTokenIdsRef.current = new Set(
            adjacentFlipTargets.map((t) => t.tokenId)
          );
          pendingFlipTargetsRef.current = adjacentFlipTargets;
        }
      }

      expandCameraBoundsForTiles(cameraRef.current, newTiles);

      const capturedLayers = layersRef.current;
      const capturedAnimManager = animManager;
      const capturedParticleManager = particleManager;

      const explorationCinematic = createExplorationCinematic({
        tileId: newTile?.tileId,
        newTilePosition,
        heroPixelPosition,
        centerAndApplyCamera,
        onComplete: () => {
          if (sessionIdRef.current !== sessionId) return;
          if (capturedLayers && capturedAnimManager && capturedParticleManager) {
            startPendingFlips(
              capturedLayers,
              capturedAnimManager,
              capturedParticleManager,
              EXPLORATION_FLIP_DELAY_MS
            );
          }
        },
      });

      playCinematicRef.current(explorationCinematic);
    }

    if (!wasFlipInProgress) {
      const canPlayFlips =
        !isFirstLoad &&
        Boolean(animManager) &&
        Boolean(particleManager);
      const shouldAppendNewFlips = canPlayFlips && !isExploration && !isInCinematicRef.current;

      const enemyReconciled = reconcilePendingFlips({
        currentByKey: collectRevealedEnemies(currentMap.hexes),
        previousSignatureByKey: revealedEnemyTokenIdsRef.current,
        existingTargets: pendingFlipTargetsRef.current,
        keyOf: (target) => target.tokenId,
        signatureOf: (target) => target.tokenId,
        canPlayFlips,
        shouldAppendNewFlips,
      });
      revealedEnemyTokenIdsRef.current = enemyReconciled.nextSignatureByKey;
      pendingFlipTokenIdsRef.current = enemyReconciled.pendingKeys;
      pendingFlipTargetsRef.current = enemyReconciled.pendingTargets;

      const ruinsReconciled = reconcilePendingFlips({
        currentByKey: collectRevealedRuins(currentMap.hexes),
        previousSignatureByKey: revealedRuinsHexKeysRef.current,
        existingTargets: pendingRuinsFlipTargetsRef.current,
        keyOf: (target) => hexKey(target.hexCoord),
        signatureOf: (target) => target.tokenId,
        canPlayFlips,
        shouldAppendNewFlips,
      });
      revealedRuinsHexKeysRef.current = ruinsReconciled.nextSignatureByKey;
      pendingRuinsFlipHexKeysRef.current = ruinsReconciled.pendingKeys;
      pendingRuinsFlipTargetsRef.current = ruinsReconciled.pendingTargets;
    }

    const prevSigs = prevMapSignaturesRef.current;
    const layerPlan = planBoardLayerUpdates(prevSigs, currentSignatures);

    const isCancelledOrReset = () =>
      cancelled ||
      sessionIdRef.current !== sessionId ||
      !layersRef.current ||
      !worldRef.current;

    const renderAndCommitShields = (
      playersForShields: readonly ClientPlayer[],
      targetShieldKey: string,
      planRenderShields: boolean
    ) => {
      const didRenderShields = shouldRenderShieldLayer(
        lastRenderedShieldKeyRef.current,
        targetShieldKey,
        planRenderShields
      );
      if (didRenderShields) {
        const { nextCounts, newlyStampedKeys } = collectNewlyStampedShieldKeys(
          prevShieldCountsRef.current,
          currentMap.hexes
        );
        prevShieldCountsRef.current = nextCounts;
        if (newlyStampedKeys.size > 0) {
          playSound("conquestStamp");
        }
        renderShieldTokens(layers, currentMap.hexes, playersForShields, {
          animManager,
          particleManager,
          newlyStampedKeys,
        });
      }
      renderSiteMarkers(layers, currentMap.hexes, latestIsNightRef.current, revealingHexKeysRef.current);
      lastRenderedShieldKeyRef.current = resolvePostRenderShieldKey(
        lastRenderedShieldKeyRef.current,
        targetShieldKey,
        didRenderShields
      );
    };

    const introSettler = willPlayIntro
      ? createIntroSettler({
          world,
          sessionId,
          sessionIdRef,
          introPlayedRef,
          introInProgressRef,
          hasDeferredHeroUpdateDuringIntroRef,
          hasDeferredBoardShapeUpdateDuringIntroRef,
          startIntro,
          emitAnimationEvent,
          onFlushDeferredHeroUpdate: () => setPostIntroHeroCounter((c) => c + 1),
          onFlushDeferredBoardShapeUpdate: () => setPostIntroBoardShapeCounter((c) => c + 1),
        })
      : null;

    const renderAsync = async () => {
      try {
        await preloadIntroAssets(currentMap, currentPlayers);
        if (isCancelledOrReset()) return;

        if (!hasCenteredOnHeroRef.current && appRef.current) {
          initializeBoardCamera({
            app: appRef.current,
            world,
            camera: cameraRef.current,
            map: currentMap,
            exploreTargets: exploreTargetsRef.current,
            heroPosition,
            hideWorldForIntro: willPlayIntro,
          });
          hasCenteredOnHeroRef.current = true;
          cameraReadyRef.current = true;
        }

        const tileSlots = currentMap.tileSlots;

        if (willPlayIntro && introSettler && animManager && particleManager) {
          introStage = runBoardIntroStage(
            {
              layers,
              world,
              currentMap,
              currentSignatures,
              isNight: latestIsNightRef.current,
              animManager,
              particleManager,
              sessionId,
              sessionIdRef,
              knownTileIdsRef,
              prevMapSignaturesRef,
              latestPlayersRef,
              latestMyPlayerIdRef,
              latestShieldRenderKeyRef,
              hasHeroRightClickRef,
              heroContainersRef,
              prevHeroPositionsRef,
              prevHeroVisualKeysRef,
              scheduleTimer,
              cancelTimer,
              isCancelledOrReset,
              isSessionEnded,
              renderAndCommitShields,
              onHeroRightClickStable: handleHeroRightClickStable,
              emitAnimationEvent,
            },
            introSettler
          );
          return;
        }

        if (layerPlan.renderBoardShape) {
          if (tileSlots) {
            renderBoardShape(layers, tileSlots, latestIsNightRef.current);
          } else {
            layers.boardShape.removeChildren();
          }
        }

        const hexKeysToReveal = new Set(revealingHexKeysRef.current);
        let revealingTileCount = 0;
        let tileRevealWallsDrawn = false;

        if (layerPlan.renderTiles) {
          const { revealingTileCoords } = await renderTiles(
            layers,
            currentMap.tiles,
            animManager,
            particleManager,
            world,
            false,
            knownTileIdsRef.current,
            () => {
              emitAnimationEvent("tiles-complete");
            },
            async () => {
              if (sessionIdRef.current !== sessionId || !layersRef.current) return;
              if (cancelled) {
                revealingHexKeysRef.current = new Set();
                setRevealingUpdateCounter((c) => c + 1);
                return;
              }
              if (wasFlipInProgress || flipAnimationInProgressRef.current) {
                hasDeferredUpdateDuringFlipRef.current = true;
                revealingHexKeysRef.current = new Set();
                setRevealingUpdateCounter((c) => c + 1);
                return;
              }
              if (
                isExploration &&
                animManager &&
                particleManager &&
                hexKeysToReveal.size > 0
              ) {
                const tileCenters = new Set(currentMap.tiles.map((t) => hexKey(t.centerCoord)));
                const revealCityMarkersResult = await renderCityMarkers(
                  layers,
                  currentMap.hexes,
                  undefined,
                  isCancelledOrReset,
                  tileCenters
                );
                if (isCancelledOrReset()) return;

                renderWalls(layers, currentMap.walls);
                tileRevealWallsDrawn = true;

                if (prevMapSignaturesRef.current) {
                  prevMapSignaturesRef.current = {
                    ...prevMapSignaturesRef.current,
                    cityMarkers: revealCityMarkersResult.complete
                      ? currentSignatures.cityMarkers
                      : INCOMPLETE_LAYER_SIGNATURE,
                    walls: currentSignatures.walls,
                  };
                }

                const revealEnemiesResult = await renderEnemies(
                  layers,
                  currentMap.hexes,
                  animManager,
                  particleManager,
                  true,
                  100,
                  () => {
                    if (sessionIdRef.current !== sessionId) return;
                    revealingHexKeysRef.current = new Set();
                    setRevealingUpdateCounter((c) => c + 1);
                  },
                  hexKeysToReveal,
                  pendingFlipTokenIdsRef.current,
                  isCancelledOrReset,
                  isSessionEnded
                );
                if (isCancelledOrReset()) return;

                if (prevMapSignaturesRef.current) {
                  prevMapSignaturesRef.current = {
                    ...prevMapSignaturesRef.current,
                    enemies: revealEnemiesResult.complete
                      ? currentSignatures.enemies
                      : INCOMPLETE_LAYER_SIGNATURE,
                  };
                }

                const revealRuinsResult = await renderRuinsTokens(
                  layers,
                  currentMap.hexes,
                  animManager,
                  particleManager,
                  true,
                  100,
                  undefined,
                  (key) => pendingRuinsFlipHexKeysRef.current.has(key),
                  hexKeysToReveal,
                  isCancelledOrReset,
                  isSessionEnded
                );
                if (isCancelledOrReset()) return;

                if (prevMapSignaturesRef.current) {
                  prevMapSignaturesRef.current = {
                    ...prevMapSignaturesRef.current,
                    ruins: revealRuinsResult.complete
                      ? currentSignatures.ruins
                      : INCOMPLETE_LAYER_SIGNATURE,
                  };
                }
              } else {
                revealingHexKeysRef.current = new Set();
                setRevealingUpdateCounter((c) => c + 1);
              }
            }
          );
          if (isCancelledOrReset()) return;

          revealingTileCount = revealingTileCoords.length;
        }

        const deferredEnemiesToReveal = shouldDeferEnemiesToTileReveal({
          isExploration,
          hasAnimManager: Boolean(animManager),
          hasParticleManager: Boolean(particleManager),
          revealingTileCount,
          revealingHexCount: hexKeysToReveal.size,
        });

        if (!deferredEnemiesToReveal && revealingHexKeysRef.current.size > 0) {
          revealingHexKeysRef.current = new Set();
          setRevealingUpdateCounter((c) => c + 1);
        }

        let cityMarkersRenderIncomplete = false;
        let overlayRenderIncomplete = false;
        let enemyRenderIncomplete = false;
        let ruinsRenderIncomplete = false;

        if (layerPlan.renderCityMarkers) {
          const tileCenters = new Set(currentMap.tiles.map((t) => hexKey(t.centerCoord)));
          const cityMarkersResult = await renderCityMarkers(
            layers,
            currentMap.hexes,
            revealingHexKeysRef.current,
            isCancelledOrReset,
            tileCenters
          );
          if (isCancelledOrReset()) return;
          cityMarkersRenderIncomplete = !cityMarkersResult.complete;
          if (!deferredEnemiesToReveal && prevMapSignaturesRef.current) {
            prevMapSignaturesRef.current = {
              ...prevMapSignaturesRef.current,
              cityMarkers: cityMarkersResult.complete
                ? currentSignatures.cityMarkers
                : INCOMPLETE_LAYER_SIGNATURE,
            };
          }
        }

        if (layerPlan.renderOverlays) {
          const overlayResult = await renderOverlayTiles(
            layers,
            currentMap.hexes,
            isCancelledOrReset
          );
          if (isCancelledOrReset()) return;
          overlayRenderIncomplete = !overlayResult.complete;
          // Record overlay swap before awaiting enemies/ruins so a cancelled later load during
          // scrub-back still tells the next frame to restore the overlay layer cleanly.
          if (prevMapSignaturesRef.current) {
            prevMapSignaturesRef.current = {
              ...prevMapSignaturesRef.current,
              overlays: overlayResult.complete
                ? currentSignatures.overlays
                : INCOMPLETE_LAYER_SIGNATURE,
            };
          }
        }

        if (layerPlan.renderWalls) {
          const wallExcludeKeys = tileRevealWallsDrawn
            ? undefined
            : revealingHexKeysRef.current;
          renderWalls(layers, currentMap.walls, wallExcludeKeys);
          if ((!deferredEnemiesToReveal || tileRevealWallsDrawn) && prevMapSignaturesRef.current) {
            prevMapSignaturesRef.current = {
              ...prevMapSignaturesRef.current,
              walls: currentSignatures.walls,
            };
          }
        }

        if (!deferredEnemiesToReveal && !wasFlipInProgress) {
          if (layerPlan.renderEnemies) {
            const enemyResult = await renderEnemies(
              layers,
              currentMap.hexes,
              animManager,
              particleManager,
              false,
              0,
              () => {
                emitAnimationEvent("enemies-complete");
              },
              undefined,
              pendingFlipTokenIdsRef.current,
              isCancelledOrReset
            );
            if (isCancelledOrReset()) return;
            const pursuerResult = await renderPursuingEnemies(
              layers,
              latestPursuingEnemiesRef.current,
              latestPlayersRef.current ?? [],
              isCancelledOrReset
            );
            if (isCancelledOrReset()) return;
            enemyRenderIncomplete = !enemyResult.complete || !pursuerResult.complete;
            // Record enemy swap before awaiting ruins so a cancelled ruins load during scrub-back
            // still tells the next frame to restore the enemy layer cleanly.
            if (prevMapSignaturesRef.current) {
              prevMapSignaturesRef.current = {
                ...prevMapSignaturesRef.current,
                enemies: enemyResult.complete
                  ? currentSignatures.enemies
                  : INCOMPLETE_LAYER_SIGNATURE,
              };
            }
          }

          if (layerPlan.renderRuins) {
            const ruinsResult = await renderRuinsTokens(
              layers,
              currentMap.hexes,
              animManager,
              particleManager,
              false,
              0,
              undefined,
              (key) => pendingRuinsFlipHexKeysRef.current.has(key),
              undefined,
              isCancelledOrReset
            );
            if (isCancelledOrReset()) return;
            ruinsRenderIncomplete = !ruinsResult.complete;
          }

          if (
            !isExploration &&
            !isInCinematicRef.current &&
            (layerPlan.renderEnemies || layerPlan.renderRuins) &&
            animManager &&
            particleManager
          ) {
            startPendingFlips(layers, animManager, particleManager, HERO_MOVE_DURATION_MS + 100);
          }
        }

        renderAndCommitShields(
          currentPlayers,
          currentShieldRenderKey,
          layerPlan.renderShields
        );

        prevMapSignaturesRef.current = resolvePostRenderMapSignatures(
          prevSigs,
          currentSignatures,
          layerPlan,
          {
            deferEnemyCommit: wasFlipInProgress || deferredEnemiesToReveal,
            deferWallCommit: deferredEnemiesToReveal && !tileRevealWallsDrawn,
            cityMarkersRenderIncomplete,
            overlayRenderIncomplete,
            enemyRenderIncomplete,
            ruinsRenderIncomplete,
          }
        );
      } catch (error) {
        console.error("[useGameBoardRenderer] Map render failed:", error);
        if (introStage) {
          introStage.handleError();
        } else {
          introSettler?.settleFallbackIfActive();
        }
      } finally {
        if (!cancelled && sessionIdRef.current === sessionId) {
          setIsLoading(false);
        }
      }
    };

    renderAsync();

    return () => {
      cancelled = true;
      if (introStage) {
        introStage.cancel();
      } else {
        introSettler?.settleFallbackIfActive();
      }
    };
  }, [
    isInitialized,
    mapRenderSignature,
    shieldRenderKey,
    postFlipUpdateCounter,
    centerAndApplyCamera,
    emitAnimationEvent,
    startIntro,
    handleHeroRightClickStable,
    scheduleTimer,
    cancelTimer,
    sessionIdRef,
    appRef,
    layersRef,
    worldRef,
    animationManagerRef,
    particleManagerRef,
    cameraRef,
    hasCenteredOnHeroRef,
    cameraReadyRef,
    heroContainersRef,
  ]);

  useEffect(() => {
    const layers = layersRef.current;
    const currentMap = latestMapRef.current;
    if (!isInitialized || !layers || !currentMap || !introPlayedRef.current) return;
    renderSiteMarkers(
      layers,
      currentMap.hexes,
      latestIsNightRef.current,
      revealingHexKeysRef.current,
    );
  }, [isInitialized, siteMarkersSignature, revealingUpdateCounter, layersRef]);

  useEffect(() => {
    const layers = layersRef.current;
    const currentMap = latestMapRef.current;
    if (!isInitialized || !layers || !currentMap) return;
    if (introInProgressRef.current) {
      hasDeferredBoardShapeUpdateDuringIntroRef.current = true;
      return;
    }
    hasDeferredBoardShapeUpdateDuringIntroRef.current = false;
    if (currentMap.tileSlots) {
      renderBoardShape(layers, currentMap.tileSlots, latestIsNightRef.current);
    }
  }, [isInitialized, isNight, postIntroBoardShapeCounter, layersRef]);

  useHeroTokenRenderer({
    isInitialized,
    heroRenderSignature,
    postIntroHeroCounter,
    layersRef,
    animationManagerRef,
    particleManagerRef,
    heroContainersRef,
    latestPlayersRef,
    latestMyPlayerIdRef,
    hasHeroRightClickRef,
    introInProgressRef,
    hasDeferredHeroUpdateDuringIntroRef,
    prevHeroPositionsRef,
    prevHeroVisualKeysRef,
    onHeroRightClickStable: handleHeroRightClickStable,
  });

  return {
    isLoading,
    revealingHexKeysRef,
    revealingUpdateCounter,
    resetRenderer,
  };
}
