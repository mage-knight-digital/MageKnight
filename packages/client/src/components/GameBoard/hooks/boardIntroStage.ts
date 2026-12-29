/**
 * First-load theatrical board intro stage (board fade, tiles, overlays, enemies,
 * ruins, shields, and portal hero emergence).
 *
 * Ownership invariant: schedules timers exclusively via `scheduleTimer`/`cancelTimer`,
 * borrows shared textures without destroying them, and restores `world.alpha = 1`
 * on cancellation or failure. `finalizeIntroState` runs only while `sessionIdRef`
 * matches the starting session so unmounts never invoke `startIntro` on dead sessions.
 */

import type { MutableRefObject, RefObject } from "react";
import type { Container } from "pixi.js";
import { HERO_NAMES, hexKey, type HexCoord } from "@mage-knight/shared";
import type { ClientMapState, ClientPlayer } from "../../../rust";
import type { AnimationEvent } from "../../../contexts/AnimationDispatcherContext";
import {
  Easing,
  type AnimationManager,
} from "../pixi/animations";
import { hexToPixel } from "../pixi/hexMath";
import {
  PORTAL_HERO_EMERGE_DURATION_MS,
  type ParticleManager,
} from "../pixi/particles";
import {
  getBoardShapePalette,
  getOrCreateHeroContainer,
  renderBoardShape,
  renderCityMarkers,
  renderEnemies,
  renderHeroIntoContainer,
  renderOverlayTiles,
  renderWalls,
  renderRuinsTokens,
  renderStaticTileOutlines,
  renderTiles,
} from "../pixi/rendering";
import type { WorldLayers } from "../pixi/types";
import {
  INCOMPLETE_LAYER_SIGNATURE,
  computeHeroVisualKey,
  type MapRenderSignatures,
} from "./boardRenderState";
import { buildHerosByHex } from "./useHeroTokenRenderer";

const BOARD_FADE_DURATION_MS = 800;
const PAUSE_BEFORE_INTRO_MS = 450;

export interface RunBoardIntroStageParams {
  layers: WorldLayers;
  world: Container;
  currentMap: ClientMapState;
  currentSignatures: MapRenderSignatures;
  isNight: boolean;
  animManager: AnimationManager;
  particleManager: ParticleManager;
  sessionId: number;
  sessionIdRef: RefObject<number>;
  knownTileIdsRef: MutableRefObject<Set<string>>;
  prevMapSignaturesRef: MutableRefObject<MapRenderSignatures | null>;
  latestPlayersRef: RefObject<readonly ClientPlayer[] | null>;
  latestMyPlayerIdRef: RefObject<string | null>;
  latestShieldRenderKeyRef: RefObject<string>;
  hasHeroRightClickRef: RefObject<boolean>;
  heroContainersRef: MutableRefObject<Map<string, Container>>;
  prevHeroPositionsRef: MutableRefObject<Map<string, HexCoord>>;
  prevHeroVisualKeysRef: MutableRefObject<Map<string, string>>;
  scheduleTimer: (fn: () => void, delayMs: number) => ReturnType<typeof setTimeout>;
  cancelTimer: (timerId: ReturnType<typeof setTimeout>) => void;
  isCancelledOrReset: () => boolean;
  isSessionEnded: () => boolean;
  renderAndCommitShields: (
    playersForShields: readonly ClientPlayer[],
    targetShieldKey: string,
    planRenderShields: boolean
  ) => void;
  onHeroRightClickStable: () => void;
  emitAnimationEvent: (event: AnimationEvent) => void;
}

export interface BoardIntroStageHandle {
  cancel: () => void;
  handleError: () => void;
}

/**
 * Create the intro settlement controller before `preloadIntroAssets()` awaits so
 * cancellations/errors during preload still settle cleanly when the session is active.
 */
export function createIntroSettler(params: {
  world: Container;
  sessionId: number;
  sessionIdRef: RefObject<number>;
  introPlayedRef: MutableRefObject<boolean>;
  introInProgressRef: MutableRefObject<boolean>;
  hasDeferredHeroUpdateDuringIntroRef: MutableRefObject<boolean>;
  hasDeferredBoardShapeUpdateDuringIntroRef?: MutableRefObject<boolean>;
  startIntro: (tileCount: number, enemyCount: number) => void;
  emitAnimationEvent: (event: AnimationEvent) => void;
  onFlushDeferredHeroUpdate: () => void;
  onFlushDeferredBoardShapeUpdate?: () => void;
}): {
  isSettled: () => boolean;
  isFallbackEmitted: () => boolean;
  markPortalScheduled: () => void;
  finalize: (tileCount: number, enemyCount: number) => void;
  settleFallbackIfActive: () => void;
} {
  let introSettled = false;
  let introPortalScheduled = false;
  let introFallbackEmitted = false;

  const finalize = (tileCount: number, enemyCount: number) => {
    if (introSettled) return;
    introSettled = true;
    params.introPlayedRef.current = true;
    params.introInProgressRef.current = false;
    params.startIntro(tileCount, enemyCount);
    if (!introPortalScheduled) {
      introFallbackEmitted = true;
      params.emitAnimationEvent("hero-complete");
    }
    if (params.hasDeferredHeroUpdateDuringIntroRef.current) {
      params.hasDeferredHeroUpdateDuringIntroRef.current = false;
      params.onFlushDeferredHeroUpdate();
    }
    if (params.hasDeferredBoardShapeUpdateDuringIntroRef?.current) {
      params.hasDeferredBoardShapeUpdateDuringIntroRef.current = false;
      params.onFlushDeferredBoardShapeUpdate?.();
    }
  };

  const settleFallbackIfActive = () => {
    if (introSettled || params.sessionIdRef.current !== params.sessionId) return;
    if (!params.world.destroyed) {
      params.world.alpha = 1;
    }
    finalize(0, 0);
  };

  return {
    isSettled: () => introSettled,
    isFallbackEmitted: () => introFallbackEmitted,
    markPortalScheduled: () => {
      introPortalScheduled = true;
    },
    finalize,
    settleFallbackIfActive,
  };
}

export function runBoardIntroStage(
  params: RunBoardIntroStageParams,
  settler: ReturnType<typeof createIntroSettler>
): BoardIntroStageHandle {
  const {
    layers,
    world,
    currentMap,
    currentSignatures,
    isNight,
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
    onHeroRightClickStable,
    emitAnimationEvent,
  } = params;

  let introTimerId: ReturnType<typeof setTimeout> | null = null;
  const tileSlots = currentMap.tileSlots;

  if (tileSlots) {
    renderBoardShape(layers, tileSlots, isNight);
  } else {
    layers.boardShape.removeChildren();
  }

  renderStaticTileOutlines(
    layers.boardShape,
    currentMap.tiles,
    0.6,
    getBoardShapePalette(isNight).stroke
  );

  animManager.animate("board-fade-in", world, {
    endAlpha: 1,
    duration: BOARD_FADE_DURATION_MS,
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
          // Chain intro phases causally (tiles -> enemies/ruins -> hero portal)
          // instead of independent wall-clock timers that can fire out of order
          // when frame times stretch on slow GPUs or software renderers.
          let resolveTilesDone!: () => void;
          let tilesDoneResolved = false;
          const tilesDonePromise = new Promise<void>((resolve) => {
            resolveTilesDone = () => {
              if (tilesDoneResolved) return;
              tilesDoneResolved = true;
              resolve();
            };
          });

          await renderTiles(
            layers,
            currentMap.tiles,
            animManager,
            particleManager,
            world,
            true,
            knownTileIdsRef.current,
            () => {
              if (!settler.isFallbackEmitted()) {
                emitAnimationEvent("tiles-complete");
              }
              resolveTilesDone();
            },
            undefined,
            isSessionEnded
          );
          if (isCancelledOrReset()) return;

          const introTileCenters = new Set(
            currentMap.tiles.map((t) => hexKey(t.centerCoord))
          );
          const introCityMarkersResult = await renderCityMarkers(
            layers,
            currentMap.hexes,
            undefined,
            isCancelledOrReset,
            introTileCenters
          );
          if (isCancelledOrReset()) return;

          const introOverlaysResult = await renderOverlayTiles(
            layers,
            currentMap.hexes,
            isCancelledOrReset
          );
          if (isCancelledOrReset()) return;

          void tilesDonePromise.then(() => {
            if (isCancelledOrReset() || layers.walls.destroyed) return;
            renderWalls(layers, currentMap.walls);
          });

          let resolveEnemiesDone!: () => void;
          let enemiesDoneResolved = false;
          const enemiesDonePromise = new Promise<void>((resolve) => {
            resolveEnemiesDone = () => {
              if (enemiesDoneResolved) return;
              enemiesDoneResolved = true;
              resolve();
            };
          });

          let resolveRuinsDone!: () => void;
          let ruinsDoneResolved = false;
          const ruinsDonePromise = new Promise<void>((resolve) => {
            resolveRuinsDone = () => {
              if (ruinsDoneResolved) return;
              ruinsDoneResolved = true;
              resolve();
            };
          });

          const introEnemiesResult = await renderEnemies(
            layers,
            currentMap.hexes,
            animManager,
            particleManager,
            true,
            0,
            () => {
              if (!settler.isFallbackEmitted()) {
                emitAnimationEvent("enemies-complete");
              }
              resolveEnemiesDone();
            },
            undefined,
            undefined,
            isCancelledOrReset,
            isSessionEnded,
            tilesDonePromise
          );
          if (isCancelledOrReset()) return;

          const introRuinsResult = await renderRuinsTokens(
            layers,
            currentMap.hexes,
            animManager,
            particleManager,
            true,
            0,
            () => {
              resolveRuinsDone();
            },
            undefined,
            undefined,
            isCancelledOrReset,
            isSessionEnded,
            tilesDonePromise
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
            cityMarkers: introCityMarkersResult.complete
              ? currentSignatures.cityMarkers
              : INCOMPLETE_LAYER_SIGNATURE,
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
              canRightClick ? onHeroRightClickStable : undefined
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

          // Play portal animation at local hero position once enemies and ruins finish dropping
          if (introHeroPosition) {
            const fallbackTargetPixel = hexToPixel(introHeroPosition);
            const fallbackHeroId = introLocalPlayer?.hero ?? null;
            settler.markPortalScheduled();

            void Promise.all([enemiesDonePromise, ruinsDonePromise]).then(() => {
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
              let heroCompleteEmitted = false;
              const emitHeroCompleteOnce = () => {
                if (heroCompleteEmitted || settler.isFallbackEmitted()) return;
                heroCompleteEmitted = true;
                emitAnimationEvent("hero-complete");
              };

              particleManager.createPortal(layers.particles, portalPixel, {
                heroId: portalHeroId ?? undefined,
                onHeroEmerge: () => {
                  if (isSessionEnded()) return;
                  const activeEntries = liveHeroEntries.filter(
                    (entry) => !entry.container.destroyed
                  );
                  if (activeEntries.length === 0) {
                    emitHeroCompleteOnce();
                    return;
                  }
                  const markHeroSettled = () => {
                    if (isSessionEnded()) return;
                    heroesEmerged++;
                    if (heroesEmerged >= activeEntries.length) {
                      emitHeroCompleteOnce();
                    }
                  };
                  for (const entry of activeEntries) {
                    animManager.animate(
                      `hero-emerge-${entry.playerId}`,
                      entry.container,
                      {
                        endAlpha: 1,
                        endScale: 1,
                        duration: PORTAL_HERO_EMERGE_DURATION_MS,
                        easing: Easing.easeOutCubic,
                        onComplete: markHeroSettled,
                        onCancel: markHeroSettled,
                      }
                    );
                  }
                },
                onComplete: () => {
                  if (totalHeroes === 0) {
                    emitHeroCompleteOnce();
                  }
                },
              });
            });
          }
        } catch (error) {
          console.error("[boardIntroStage] Intro render failed:", error);
        } finally {
          if (sessionIdRef.current === sessionId) {
            settler.finalize(currentMap.tiles.length, enemyCount);
          }
        }
      }, PAUSE_BEFORE_INTRO_MS);
    },
  });

  return {
    cancel: () => {
      if (introTimerId !== null) {
        cancelTimer(introTimerId);
        introTimerId = null;
      }
      settler.settleFallbackIfActive();
    },
    handleError: () => {
      settler.settleFallbackIfActive();
    },
  };
}
