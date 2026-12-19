import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { MutableRefObject, RefObject } from "react";
import type { Application, Container } from "pixi.js";
import type {
  HexCoord,
  TimeOfDay,
} from "@mage-knight/shared";
import { TIME_OF_DAY_NIGHT, hexKey, TILE_HEX_OFFSETS, HERO_NAMES } from "@mage-knight/shared";
import type {
  ClientHexState,
  ClientMapState,
  ClientPlayer,
} from "../../../rust";
import type { CinematicSequence } from "../../../contexts/CinematicContext";
import type { AnimationEvent } from "../../../contexts/AnimationDispatcherContext";
import type { PixelPosition, CameraState } from "../pixi/types";
import { CAMERA_MAX_ZOOM } from "../pixi/types";
import {
  AnimationManager,
  Easing,
  HERO_MOVE_DURATION_MS,
  ENEMY_FLIP_STAGGER_MS,
  INTRO_PHASE_GAP_MS,
} from "../pixi/animations";
import {
  ParticleManager,
  HEX_OUTLINE_DURATION_MS,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
  PORTAL_HERO_EMERGE_DURATION_MS,
} from "../pixi/particles";
import { BackgroundAtmosphere } from "../pixi/background";
import { applyCamera, clampCameraCenter } from "../pixi/camera";
import { hexToPixel, calculateBounds } from "../pixi/hexMath";
import type { WorldLayers } from "../pixi/types";
import {
  renderTiles,
  renderOverlayTiles,
  renderStaticTileOutlines,
  renderEnemies,
  animateEnemyFlips,
  renderRuinsTokens,
  animateRuinsFlips,
  TOKEN_DROP_DURATION,
  TOKEN_BOUNCE_DURATION,
  renderShieldTokens,
  renderHeroIntoContainer,
  getOrCreateHeroContainer,
  cleanupStaleHeroContainers,
  renderBoardShape,
  type ExploreTarget,
  type EnemyFlipTarget,
  type RuinsFlipTarget,
} from "../pixi/rendering";
import { preloadIntroAssets } from "../pixi/preloadIntroAssets";
import {
  INCOMPLETE_LAYER_SIGNATURE,
  computeHeroRenderSignature,
  computeHeroVisualKey,
  computeMapRenderSignatures,
  computeShieldRenderKey,
  getPositionedPlayerIds,
  planBoardLayerUpdates,
  pruneKnownTileIds,
  resolvePostRenderMapSignatures,
  resolvePostRenderShieldKey,
  shouldDeferEnemiesToTileReveal,
  shouldRenderShieldLayer,
  type MapRenderSignatures,
} from "./boardRenderState";

interface UseGameBoardRendererParams {
  isInitialized: boolean;
  map: ClientMapState | null;
  players: readonly ClientPlayer[] | null;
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

type TileState = ClientMapState["tiles"][number];

export function useGameBoardRenderer({
  isInitialized,
  map,
  players,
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
  const sessionIdRef = useRef(0);
  const activeTimersRef = useRef<Set<ReturnType<typeof setTimeout>>>(new Set());

  const revealingHexKeysRef = useRef<Set<string>>(new Set());
  const [revealingUpdateCounter, setRevealingUpdateCounter] = useState(0);
  const [postFlipUpdateCounter, setPostFlipUpdateCounter] = useState(0);
  const [postIntroHeroCounter, setPostIntroHeroCounter] = useState(0);

  const mapSignatures = useMemo(() => computeMapRenderSignatures(map), [map]);
  const mapRenderSignature = mapSignatures.combined;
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
  const latestMapSignaturesRef = useRef(mapSignatures);
  const latestShieldRenderKeyRef = useRef(shieldRenderKey);
  const latestPlayersRef = useRef(players);
  const latestMyPlayerIdRef = useRef(myPlayerId);
  const exploreTargetsRef = useRef(exploreTargets);
  const isInCinematicRef = useRef(isInCinematic);
  const playCinematicRef = useRef(playCinematic);
  const onHeroRightClickRef = useRef(onHeroRightClick);
  const hasHeroRightClickRef = useRef(hasHeroRightClick);

  // Sync refs in an effect declared before the map/hero effects so they see fresh values on commit
  useEffect(() => {
    latestMapRef.current = map;
    latestMapSignaturesRef.current = mapSignatures;
    latestShieldRenderKeyRef.current = shieldRenderKey;
    latestPlayersRef.current = players;
    latestMyPlayerIdRef.current = myPlayerId;
    exploreTargetsRef.current = exploreTargets;
    isInCinematicRef.current = isInCinematic;
    playCinematicRef.current = playCinematic;
    onHeroRightClickRef.current = onHeroRightClick;
    hasHeroRightClickRef.current = hasHeroRightClick;
  }, [
    map,
    mapSignatures,
    shieldRenderKey,
    players,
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

  const clearAllTimers = useCallback(() => {
    for (const timerId of activeTimersRef.current) {
      clearTimeout(timerId);
    }
    activeTimersRef.current.clear();
  }, []);

  const scheduleTimer = useCallback((fn: () => void, delayMs: number) => {
    const timerId = setTimeout(() => {
      activeTimersRef.current.delete(timerId);
      fn();
    }, delayMs);
    activeTimersRef.current.add(timerId);
    return timerId;
  }, []);

  useEffect(() => {
    return () => {
      sessionIdRef.current += 1;
      clearAllTimers();
    };
  }, [clearAllTimers]);

  const resetRenderer = useCallback(() => {
    sessionIdRef.current += 1;
    clearAllTimers();
    revealingHexKeysRef.current = new Set();
    prevMapSignaturesRef.current = null;
    lastRenderedShieldKeyRef.current = null;
    prevHeroPositionsRef.current = new Map();
    prevHeroVisualKeysRef.current = new Map();
    introInProgressRef.current = false;
    flipAnimationInProgressRef.current = false;
    hasDeferredUpdateDuringFlipRef.current = false;
    hasDeferredHeroUpdateDuringIntroRef.current = false;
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
  }, [clearAllTimers]);

  useEffect(() => {
    if (!isInitialized || !timeOfDay || !backgroundRef.current) return;
    backgroundRef.current.setNight(timeOfDay === TIME_OF_DAY_NIGHT);
  }, [isInitialized, timeOfDay, backgroundRef]);

  // Map render effect: only re-runs when map structure, tiles, slots, enemies, or shields actually change
  useEffect(() => {
    const currentMap = latestMapRef.current;
    if (!isInitialized || !currentMap || !layersRef.current || !worldRef.current) return;

    let cancelled = false;
    const sessionId = sessionIdRef.current;
    let introTimerId: ReturnType<typeof setTimeout> | null = null;
    let introSettled = false;
    let introPortalScheduled = false;
    let introFallbackEmitted = false;

    const layers = layersRef.current;
    const world = worldRef.current;
    const activeTimers = activeTimersRef.current;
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
      const enemyTargets = pendingFlipTargetsRef.current;
      const ruinsTargets = pendingRuinsFlipTargetsRef.current;
      const activeGroups =
        (enemyTargets.length > 0 ? 1 : 0) + (ruinsTargets.length > 0 ? 1 : 0);
      if (activeGroups === 0) return;

      pendingFlipTargetsRef.current = [];
      pendingRuinsFlipTargetsRef.current = [];
      flipAnimationInProgressRef.current = true;

      let remainingGroups = activeGroups;
      let enemiesFlipIncomplete = false;
      let ruinsFlipIncomplete = false;
      const handleGroupComplete = () => {
        if (sessionIdRef.current !== sessionId) return;
        remainingGroups -= 1;
        if (remainingGroups > 0) return;
        pendingFlipTokenIdsRef.current = new Set();
        pendingRuinsFlipHexKeysRef.current = new Set();
        flipAnimationInProgressRef.current = false;
        if ((enemiesFlipIncomplete || ruinsFlipIncomplete) && prevMapSignaturesRef.current) {
          prevMapSignaturesRef.current = {
            ...prevMapSignaturesRef.current,
            enemies: enemiesFlipIncomplete
              ? INCOMPLETE_LAYER_SIGNATURE
              : prevMapSignaturesRef.current.enemies,
            ruins: ruinsFlipIncomplete
              ? INCOMPLETE_LAYER_SIGNATURE
              : prevMapSignaturesRef.current.ruins,
          };
        }
        if (hasDeferredUpdateDuringFlipRef.current || enemiesFlipIncomplete || ruinsFlipIncomplete) {
          hasDeferredUpdateDuringFlipRef.current = false;
          setPostFlipUpdateCounter((c) => c + 1);
        }
      };

      scheduleTimer(() => {
        if (isSessionEnded()) return;
        if (enemyTargets.length > 0) {
          animateEnemyFlips(
            targetLayers,
            enemyTargets,
            targetAnimManager,
            targetParticleManager,
            0,
            (allSucceeded) => {
              if (!allSucceeded) {
                enemiesFlipIncomplete = true;
              }
              handleGroupComplete();
            },
            isSessionEnded
          );
        }
        if (ruinsTargets.length > 0) {
          const latestHexes = latestMapRef.current?.hexes;
          const liveRuinsTargets = latestHexes
            ? ruinsTargets.filter((target) => {
                const token = latestHexes[hexKey(target.hexCoord)]?.ruinsToken;
                return Boolean(token?.isRevealed && token.tokenId === target.tokenId);
              })
            : ruinsTargets;
          if (liveRuinsTargets.length < ruinsTargets.length) {
            ruinsFlipIncomplete = true;
          }
          if (liveRuinsTargets.length === 0) {
            handleGroupComplete();
          } else {
            animateRuinsFlips(
              targetLayers,
              liveRuinsTargets,
              targetAnimManager,
              targetParticleManager,
              0,
              (allSucceeded) => {
                if (!allSucceeded) {
                  ruinsFlipIncomplete = true;
                }
                handleGroupComplete();
              },
              isSessionEnded
            );
          }
        }
      }, delayMs);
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

      const camera = cameraRef.current;
      for (const tile of newTiles) {
        const tileCenter = hexToPixel(tile.centerCoord);
        const TILE_PADDING = 450;
        camera.bounds.minX = Math.min(camera.bounds.minX, tileCenter.x - TILE_PADDING);
        camera.bounds.maxX = Math.max(camera.bounds.maxX, tileCenter.x + TILE_PADDING);
        camera.bounds.minY = Math.min(camera.bounds.minY, tileCenter.y - TILE_PADDING);
        camera.bounds.maxY = Math.max(camera.bounds.maxY, tileCenter.y + TILE_PADDING);
      }

      const TRACER_DURATION = HEX_OUTLINE_DURATION_MS + 240 + 100;
      const TILE_DROP_DURATION = TILE_RISE_DURATION_MS + TILE_SLAM_DURATION_MS + 200;
      const ENEMY_DROP_ESTIMATE = 400;
      const EXPLORATION_TOTAL_DURATION =
        TRACER_DURATION + TILE_DROP_DURATION + ENEMY_DROP_ESTIMATE;
      const CAMERA_PAN_DURATION = 600;

      const capturedLayers = layersRef.current;
      const capturedAnimManager = animManager;
      const capturedParticleManager = particleManager;

      const explorationCinematic: CinematicSequence = {
        id: "exploration",
        name: `Explore tile ${newTiles[0]?.tileId}`,
        steps: [
          {
            id: "pan-to-tile",
            description: "Pan camera to new tile",
            duration: newTilePosition ? CAMERA_PAN_DURATION : 0,
            execute: () => {
              if (newTilePosition) {
                centerAndApplyCamera(newTilePosition, false);
              }
            },
          },
          {
            id: "tile-animation",
            description: "Tile reveal animation (tracer + drop + enemies)",
            duration: EXPLORATION_TOTAL_DURATION,
            execute: () => {},
          },
          {
            id: "pan-to-hero",
            description: "Pan camera back to hero",
            duration: heroPixelPosition ? CAMERA_PAN_DURATION : 0,
            execute: () => {
              if (heroPixelPosition) {
                centerAndApplyCamera(heroPixelPosition, false);
              }
            },
          },
        ],
        onComplete: () => {
          if (sessionIdRef.current !== sessionId) return;
          if (capturedLayers && capturedAnimManager && capturedParticleManager) {
            startPendingFlips(capturedLayers, capturedAnimManager, capturedParticleManager, 200);
          }
        },
      };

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
        renderShieldTokens(layers, currentMap.hexes, playersForShields);
      }
      lastRenderedShieldKeyRef.current = resolvePostRenderShieldKey(
        lastRenderedShieldKeyRef.current,
        targetShieldKey,
        didRenderShields
      );
    };

    const finalizeIntroState = (tileCount: number, enemyCount: number) => {
      if (introSettled) return;
      introSettled = true;
      introPlayedRef.current = true;
      introInProgressRef.current = false;
      startIntro(tileCount, enemyCount);
      if (!introPortalScheduled) {
        introFallbackEmitted = true;
        emitAnimationEvent("hero-complete");
      }
      if (hasDeferredHeroUpdateDuringIntroRef.current) {
        hasDeferredHeroUpdateDuringIntroRef.current = false;
        setPostIntroHeroCounter((c) => c + 1);
      }
    };

    const renderAsync = async () => {
      try {
        await preloadIntroAssets(currentMap, currentPlayers);
        if (isCancelledOrReset()) return;

        if (!hasCenteredOnHeroRef.current && appRef.current) {
          const app = appRef.current;

          const hexes = Object.values(currentMap.hexes);
          const hexPositions = hexes.map((h) => hexToPixel(h.coord));
          for (const target of exploreTargetsRef.current) {
            hexPositions.push(hexToPixel(target.coord));
          }
          const currentBounds = calculateBounds(hexPositions);

          const GRID_PADDING = 400;
          const paddedBounds = {
            minX: currentBounds.minX - GRID_PADDING,
            maxX: currentBounds.maxX + GRID_PADDING,
            minY: currentBounds.minY - GRID_PADDING,
            maxY: currentBounds.maxY + GRID_PADDING,
            width: currentBounds.width + GRID_PADDING * 2,
            height: currentBounds.height + GRID_PADDING * 2,
          };

          const minZoomX = app.screen.width / paddedBounds.width;
          const minZoomY = app.screen.height / paddedBounds.height;
          const dynamicMinZoom = Math.max(minZoomX, minZoomY) * 0.6;
          const scaleX = app.screen.width / currentBounds.width;
          const scaleY = app.screen.height / currentBounds.height;
          const fitZoom = Math.min(scaleX, scaleY) * 0.85;
          const initialZoom = Math.max(
            dynamicMinZoom,
            Math.min(fitZoom, CAMERA_MAX_ZOOM)
          );

          const camera = cameraRef.current;
          camera.minZoom = dynamicMinZoom;
          camera.targetZoom = initialZoom;
          camera.zoom = initialZoom;
          camera.bounds = {
            minX: paddedBounds.minX,
            maxX: paddedBounds.maxX,
            minY: paddedBounds.minY,
            maxY: paddedBounds.maxY,
          };
          camera.screenWidth = app.screen.width;
          camera.screenHeight = app.screen.height;

          const initialPos = heroPosition
            ? hexToPixel(heroPosition)
            : {
                x: currentBounds.minX + currentBounds.width / 2,
                y: currentBounds.minY + currentBounds.height / 2,
              };
          camera.targetCenter = { ...initialPos };

          clampCameraCenter(camera);

          camera.center = { ...camera.targetCenter };

          applyCamera(app, world, camera);
          world.visible = true;

          if (willPlayIntro) {
            world.alpha = 0;
          }

          hasCenteredOnHeroRef.current = true;
          cameraReadyRef.current = true;

          app.renderer.render(app.stage);
        }

        const tileSlots = currentMap.tileSlots;

        if (willPlayIntro && animManager && particleManager) {
          if (tileSlots) {
            renderBoardShape(layers, tileSlots);
          } else {
            layers.boardShape.removeChildren();
          }

          const BOARD_FADE_DURATION = 800;
          const PAUSE_BEFORE_INTRO = 450;

          const BOARD_SHAPE_STROKE_COLOR = 0x8b7355;
          renderStaticTileOutlines(
            layers.boardShape,
            currentMap.tiles,
            0.6,
            BOARD_SHAPE_STROKE_COLOR
          );

          animManager.animate("board-fade-in", world, {
            endAlpha: 1,
            duration: BOARD_FADE_DURATION,
            easing: Easing.easeOutCubic,
            onComplete: () => {
              if (isCancelledOrReset()) return;

              introTimerId = scheduleTimer(async () => {
                introTimerId = null;
                if (isCancelledOrReset()) return;

                const enemyCount = Object.values(currentMap.hexes).reduce(
                  (count, hex) => count + (hex.enemies?.length ?? 0),
                  0
                );

                try {
                  await renderTiles(
                    layers,
                    currentMap.tiles,
                    animManager,
                    particleManager,
                    world,
                    true,
                    knownTileIdsRef.current,
                    () => {
                      if (!introFallbackEmitted) {
                        emitAnimationEvent("tiles-complete");
                      }
                    }
                  );
                  if (isCancelledOrReset()) return;

                  const introOverlaysResult = await renderOverlayTiles(
                    layers,
                    currentMap.hexes,
                    isCancelledOrReset
                  );
                  if (isCancelledOrReset()) return;

                  const PHASE5_TILE_STAGGER = 200;
                  const PHASE5_SINGLE_TILE_TIME =
                    HEX_OUTLINE_DURATION_MS +
                    TILE_RISE_DURATION_MS +
                    TILE_SLAM_DURATION_MS +
                    200;
                  const tileAnimationTime =
                    (currentMap.tiles.length - 1) * PHASE5_TILE_STAGGER +
                    PHASE5_SINGLE_TILE_TIME +
                    INTRO_PHASE_GAP_MS;

                  const ruinsCount = Object.values(currentMap.hexes).reduce(
                    (count, hex) => count + (hex.ruinsToken ? 1 : 0),
                    0
                  );
                  const maxTokenDropCount = Math.max(enemyCount, ruinsCount);
                  const estimatedEnemyDuration =
                    maxTokenDropCount > 0
                      ? (maxTokenDropCount - 1) * ENEMY_FLIP_STAGGER_MS +
                        TOKEN_DROP_DURATION +
                        TOKEN_BOUNCE_DURATION +
                        200
                      : 0;
                  const heroRevealTime = tileAnimationTime + estimatedEnemyDuration;

                  const introEnemiesResult = await renderEnemies(
                    layers,
                    currentMap.hexes,
                    animManager,
                    particleManager,
                    true,
                    tileAnimationTime,
                    () => {
                      if (!introFallbackEmitted) {
                        emitAnimationEvent("enemies-complete");
                      }
                    },
                    undefined,
                    undefined,
                    isCancelledOrReset,
                    isSessionEnded
                  );
                  if (isCancelledOrReset()) return;

                  const introRuinsResult = await renderRuinsTokens(
                    layers,
                    currentMap.hexes,
                    animManager,
                    particleManager,
                    true,
                    tileAnimationTime,
                    undefined,
                    undefined,
                    undefined,
                    isCancelledOrReset,
                    isSessionEnded
                  );
                  if (isCancelledOrReset()) return;

                  // Render placed shield tokens on sites/cities and commit signatures only after layers render
                  renderAndCommitShields(
                    latestPlayersRef.current ?? [],
                    latestShieldRenderKeyRef.current,
                    true
                  );
                  prevMapSignaturesRef.current = {
                    ...currentSignatures,
                    overlays: introOverlaysResult.complete
                      ? currentSignatures.overlays
                      : INCOMPLETE_LAYER_SIGNATURE,
                    enemies: introEnemiesResult.complete
                      ? currentSignatures.enemies
                      : INCOMPLETE_LAYER_SIGNATURE,
                    ruins: introRuinsResult.complete
                      ? currentSignatures.ruins
                      : INCOMPLETE_LAYER_SIGNATURE,
                  };

                  // Render all heroes with intro animation using latest player state
                  const introPlayers = latestPlayersRef.current ?? [];
                  const introMyPlayerId = latestMyPlayerIdRef.current;
                  const introHasRightClick = hasHeroRightClickRef.current;
                  const introLocalPlayer =
                    introPlayers.find((p) => p.id === introMyPlayerId) ?? null;
                  const introHeroPosition = introLocalPlayer?.position ?? null;
                  const introHerosByHex = buildHerosByHex(introPlayers);

                  for (const p of introPlayers) {
                    if (!p.position) continue;

                    const isLocal = p.id === introMyPlayerId;
                    const heroContainer = getOrCreateHeroContainer(
                      layers,
                      heroContainersRef,
                      p.id
                    );
                    const targetPixel = hexToPixel(p.position);

                    const hKey = hexKey(p.position);
                    const heroesOnHex = introHerosByHex.get(hKey) ?? [];
                    const indexInHex = Math.max(0, heroesOnHex.indexOf(p.id));
                    const totalInHex = heroesOnHex.length;
                    const canRightClick = isLocal && introHasRightClick;

                    heroContainer.alpha = 0;
                    heroContainer.scale.set(0.8);
                    heroContainer.position.set(targetPixel.x, targetPixel.y);
                    renderHeroIntoContainer(
                      heroContainer,
                      p.position,
                      p.hero,
                      {
                        isLocal,
                        heroName: HERO_NAMES[p.hero],
                        indexInHex,
                        totalInHex,
                      },
                      canRightClick ? handleHeroRightClickStable : undefined
                    );

                    prevHeroPositionsRef.current.set(p.id, p.position);
                    prevHeroVisualKeysRef.current.set(
                      p.id,
                      computeHeroVisualKey(
                        p.hero,
                        isLocal,
                        indexInHex,
                        totalInHex,
                        canRightClick
                      )
                    );
                  }

                  // Play portal animation at local hero position, emerge all heroes
                  if (introHeroPosition) {
                    const fallbackTargetPixel = hexToPixel(introHeroPosition);
                    const fallbackHeroId = introLocalPlayer?.hero ?? null;
                    introPortalScheduled = true;

                    scheduleTimer(() => {
                      if (isSessionEnded() || layers.particles.destroyed) return;
                      const livePlayers = latestPlayersRef.current ?? [];
                      const liveMyPlayerId = latestMyPlayerIdRef.current;
                      const liveLocalPlayer =
                        livePlayers.find((p) => p.id === liveMyPlayerId) ?? null;
                      const portalPixel = liveLocalPlayer?.position
                        ? hexToPixel(liveLocalPlayer.position)
                        : fallbackTargetPixel;
                      const portalHeroId = liveLocalPlayer?.hero ?? fallbackHeroId;
                      const liveHeroEntries = Array.from(heroContainersRef.current.entries())
                        .filter(([, container]) => !container.destroyed)
                        .map(([playerId, container]) => ({ playerId, container }));
                      const totalHeroes = liveHeroEntries.length;
                      let heroesEmerged = 0;

                      particleManager.createPortal(layers.particles, portalPixel, {
                        heroId: portalHeroId ?? undefined,
                        onHeroEmerge: () => {
                          const activeEntries = liveHeroEntries.filter(
                            (entry) => !entry.container.destroyed
                          );
                          if (activeEntries.length === 0) {
                            emitAnimationEvent("hero-complete");
                            return;
                          }
                          for (const entry of activeEntries) {
                            animManager.animate(
                              `hero-emerge-${entry.playerId}`,
                              entry.container,
                              {
                                endAlpha: 1,
                                endScale: 1,
                                duration: PORTAL_HERO_EMERGE_DURATION_MS,
                                easing: Easing.easeOutCubic,
                                onComplete: () => {
                                  heroesEmerged++;
                                  if (heroesEmerged >= activeEntries.length) {
                                    emitAnimationEvent("hero-complete");
                                  }
                                },
                              }
                            );
                          }
                        },
                        onComplete: () => {
                          if (totalHeroes === 0) {
                            emitAnimationEvent("hero-complete");
                          }
                        },
                      });
                    }, heroRevealTime);
                  }
                } catch (error) {
                  console.error("[useGameBoardRenderer] Intro render failed:", error);
                } finally {
                  if (sessionIdRef.current === sessionId) {
                    finalizeIntroState(currentMap.tiles.length, enemyCount);
                  }
                }
              }, PAUSE_BEFORE_INTRO);
            },
          });

          return;
        }

        if (layerPlan.renderBoardShape) {
          if (tileSlots) {
            renderBoardShape(layers, tileSlots);
          } else {
            layers.boardShape.removeChildren();
          }
        }

        const hexKeysToReveal = new Set(revealingHexKeysRef.current);
        let revealingTileCount = 0;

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

        let overlayRenderIncomplete = false;
        let enemyRenderIncomplete = false;
        let ruinsRenderIncomplete = false;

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
            enemyRenderIncomplete = !enemyResult.complete;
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
            overlayRenderIncomplete,
            enemyRenderIncomplete,
            ruinsRenderIncomplete,
          }
        );
      } catch (error) {
        console.error("[useGameBoardRenderer] Map render failed:", error);
        if (willPlayIntro && !introSettled && sessionIdRef.current === sessionId) {
          if (worldRef.current && !worldRef.current.destroyed) {
            worldRef.current.alpha = 1;
          }
          finalizeIntroState(0, 0);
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
      if (introTimerId !== null) {
        clearTimeout(introTimerId);
        activeTimers.delete(introTimerId);
        introTimerId = null;
      }
      if (willPlayIntro && !introSettled) {
        if (!world.destroyed) {
          world.alpha = 1;
        }
        finalizeIntroState(0, 0);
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

  // Hero render effect: separated from map rendering so hero movement does not rebuild tiles/enemies/boardShape
  useEffect(() => {
    const currentPlayers = latestPlayersRef.current;
    if (!isInitialized || !layersRef.current || !currentPlayers) {
      return;
    }

    if (introInProgressRef.current) {
      hasDeferredHeroUpdateDuringIntroRef.current = true;
      return;
    }

    const layers = layersRef.current;
    const animManager = animationManagerRef.current;
    const currentMyPlayerId = latestMyPlayerIdRef.current;
    const hasRightClick = hasHeroRightClickRef.current;

    const herosByHex = buildHerosByHex(currentPlayers);
    const activePositionedPlayerIds = getPositionedPlayerIds(currentPlayers);
    cleanupStaleHeroContainers(heroContainersRef, activePositionedPlayerIds);
    for (const playerId of prevHeroPositionsRef.current.keys()) {
      if (!activePositionedPlayerIds.has(playerId)) {
        prevHeroPositionsRef.current.delete(playerId);
      }
    }
    for (const playerId of prevHeroVisualKeysRef.current.keys()) {
      if (!activePositionedPlayerIds.has(playerId)) {
        prevHeroVisualKeysRef.current.delete(playerId);
      }
    }

    for (const p of currentPlayers) {
      if (!p.position) continue;

      const isLocal = p.id === currentMyPlayerId;
      const heroContainer = getOrCreateHeroContainer(layers, heroContainersRef, p.id);
      const prevPos = prevHeroPositionsRef.current.get(p.id) ?? null;
      const targetPixel = hexToPixel(p.position);

      const heroMoved =
        prevPos && (prevPos.q !== p.position.q || prevPos.r !== p.position.r);

      if (heroMoved && animManager) {
        animManager.moveTo(
          `hero-move-${p.id}`,
          heroContainer,
          targetPixel,
          HERO_MOVE_DURATION_MS,
          Easing.easeOutQuad
        );
      } else {
        heroContainer.position.set(targetPixel.x, targetPixel.y);
      }

      const hKey = hexKey(p.position);
      const heroesOnHex = herosByHex.get(hKey) ?? [];
      const indexInHex = Math.max(0, heroesOnHex.indexOf(p.id));
      const totalInHex = heroesOnHex.length;
      const canRightClick = isLocal && hasRightClick;
      const visualKey = computeHeroVisualKey(
        p.hero,
        isLocal,
        indexInHex,
        totalInHex,
        canRightClick
      );

      if (prevHeroVisualKeysRef.current.get(p.id) !== visualKey) {
        prevHeroVisualKeysRef.current.set(p.id, visualKey);
        renderHeroIntoContainer(
          heroContainer,
          p.position,
          p.hero,
          {
            isLocal,
            heroName: HERO_NAMES[p.hero],
            indexInHex,
            totalInHex,
          },
          canRightClick ? handleHeroRightClickStable : undefined
        );
      }

      prevHeroPositionsRef.current.set(p.id, p.position);
    }
  }, [
    isInitialized,
    heroRenderSignature,
    postIntroHeroCounter,
    handleHeroRightClickStable,
    layersRef,
    animationManagerRef,
    heroContainersRef,
  ]);

  return {
    isLoading,
    revealingHexKeysRef,
    revealingUpdateCounter,
    resetRenderer,
  };
}

function buildRenderPlan(
  tiles: readonly TileState[],
  prevTileCountRef: MutableRefObject<number>,
  knownTileIdsRef: MutableRefObject<Set<string>>
) {
  const currentTileCount = tiles.length;
  const isFirstLoad = prevTileCountRef.current === 0 && currentTileCount > 0;
  const shouldPlayTileIntro = isFirstLoad;
  prevTileCountRef.current = currentTileCount;

  pruneKnownTileIds(knownTileIdsRef.current, tiles);

  const newTiles = tiles.filter(
    (tile) => tile.tileId && !knownTileIdsRef.current.has(tile.tileId)
  );
  const isExploration = !isFirstLoad && newTiles.length > 0;

  return {
    isFirstLoad,
    shouldPlayTileIntro,
    isExploration,
    newTiles,
  };
}

function collectTileHexKeys(tiles: readonly TileState[]): Set<string> {
  const hexKeys = new Set<string>();
  for (const tile of tiles) {
    hexKeys.add(hexKey(tile.centerCoord));
    for (const offset of TILE_HEX_OFFSETS) {
      hexKeys.add(
        hexKey({ q: tile.centerCoord.q + offset.q, r: tile.centerCoord.r + offset.r })
      );
    }
  }
  return hexKeys;
}

function collectAdjacentFlipTargets(
  hexes: Record<string, ClientHexState>,
  excludedHexKeys: Set<string>,
  revealedEnemyTokenIds: ReadonlyMap<string, string>
): EnemyFlipTarget[] {
  const adjacentFlipTargets: EnemyFlipTarget[] = [];
  for (const hex of Object.values(hexes)) {
    const hKey = hexKey(hex.coord);
    if (excludedHexKeys.has(hKey)) continue;

    for (let i = 0; i < hex.enemies.length; i++) {
      const enemy = hex.enemies[i];
      if (enemy?.isRevealed && enemy.tokenId) {
        if (!revealedEnemyTokenIds.has(enemy.tokenId)) {
          adjacentFlipTargets.push({
            tokenId: enemy.tokenId,
            hexCoord: hex.coord,
            color: enemy.color,
            indexInHex: i,
            totalInHex: hex.enemies.length,
          });
        }
      }
    }
  }
  return adjacentFlipTargets;
}

function reconcilePendingFlips<K, T>(params: {
  currentByKey: ReadonlyMap<K, T>;
  previousSignatureByKey: ReadonlyMap<K, string>;
  existingTargets: readonly T[];
  keyOf: (target: T) => K;
  signatureOf: (target: T) => string;
  canPlayFlips: boolean;
  shouldAppendNewFlips: boolean;
}): {
  nextSignatureByKey: Map<K, string>;
  pendingKeys: Set<K>;
  pendingTargets: T[];
} {
  const nextSignatureByKey = new Map<K, string>();
  const newlyRevealed: T[] = [];
  for (const [key, target] of params.currentByKey) {
    const sig = params.signatureOf(target);
    nextSignatureByKey.set(key, sig);
    if (params.previousSignatureByKey.get(key) !== sig) {
      newlyRevealed.push(target);
    }
  }

  if (!params.canPlayFlips) {
    return { nextSignatureByKey, pendingKeys: new Set(), pendingTargets: [] };
  }

  // Reconcile unstarted flips from cancelled passes (or exploration cinematics) against
  // current state so undone/conquered tokens never leak stale targets, while preserving
  // valid queued targets across mid-cinematic unrelated updates.
  const pendingKeys = new Set<K>();
  const pendingTargets: T[] = [];
  const appendIfCurrent = (key: K, expectedSig: string) => {
    if (pendingKeys.has(key)) return;
    const live = params.currentByKey.get(key);
    if (!live || params.signatureOf(live) !== expectedSig) return;
    pendingKeys.add(key);
    pendingTargets.push(live);
  };

  for (const existing of params.existingTargets) {
    appendIfCurrent(params.keyOf(existing), params.signatureOf(existing));
  }
  if (params.shouldAppendNewFlips) {
    for (const target of newlyRevealed) {
      appendIfCurrent(params.keyOf(target), params.signatureOf(target));
    }
  }

  return { nextSignatureByKey, pendingKeys, pendingTargets };
}

function collectRevealedEnemies(
  hexes: Record<string, ClientHexState>
): Map<string, EnemyFlipTarget> {
  const enemiesByTokenId = new Map<string, EnemyFlipTarget>();

  for (const hex of Object.values(hexes)) {
    for (let i = 0; i < hex.enemies.length; i++) {
      const enemy = hex.enemies[i];
      if (enemy?.isRevealed && enemy.tokenId) {
        enemiesByTokenId.set(enemy.tokenId, {
          tokenId: enemy.tokenId,
          hexCoord: hex.coord,
          color: enemy.color,
          indexInHex: i,
          totalInHex: hex.enemies.length,
        });
      }
    }
  }

  return enemiesByTokenId;
}

function collectRevealedRuins(
  hexes: Record<string, ClientHexState>
): Map<string, RuinsFlipTarget> {
  const ruinsByHexKey = new Map<string, RuinsFlipTarget>();

  for (const hex of Object.values(hexes)) {
    if (hex.ruinsToken?.isRevealed && hex.ruinsToken.tokenId) {
      ruinsByHexKey.set(hexKey(hex.coord), {
        tokenId: hex.ruinsToken.tokenId,
        hexCoord: hex.coord,
        hasEnemies: hex.enemies.length > 0,
      });
    }
  }

  return ruinsByHexKey;
}

/**
 * Group player IDs by their hex position for same-hex offset calculation.
 */
function buildHerosByHex(players: readonly ClientPlayer[]): Map<string, string[]> {
  const herosByHex = new Map<string, string[]>();
  for (const p of players) {
    if (!p.position) continue;
    const hKey = hexKey(p.position);
    const list = herosByHex.get(hKey) ?? [];
    list.push(p.id);
    herosByHex.set(hKey, list);
  }
  return herosByHex;
}
