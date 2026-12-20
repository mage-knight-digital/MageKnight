/**
 * Tile render planning and enemy/ruins reveal-flip coordination.
 *
 * Ownership invariant: pure planning helpers never mutate Pixi objects or shared
 * textures; `schedulePendingFlipSequences` tracks the active flip barrier via
 * caller-owned refs and aborts any callback once `sessionIdRef` advances.
 */

import type { MutableRefObject, RefObject } from "react";
import { TILE_HEX_OFFSETS, hexKey } from "@mage-knight/shared";
import type { ClientHexState, ClientMapState } from "../../../rust";
import type { AnimationManager } from "../pixi/animations";
import type { ParticleManager } from "../pixi/particles";
import {
  animateEnemyFlips,
  animateRuinsFlips,
  type EnemyFlipTarget,
  type RuinsFlipTarget,
} from "../pixi/rendering";
import type { WorldLayers } from "../pixi/types";
import {
  INCOMPLETE_LAYER_SIGNATURE,
  pruneKnownTileIds,
  type MapRenderSignatures,
} from "./boardRenderState";

type TileState = ClientMapState["tiles"][number];

export interface BoardRenderPlan {
  readonly isFirstLoad: boolean;
  readonly shouldPlayTileIntro: boolean;
  readonly isExploration: boolean;
  readonly newTiles: TileState[];
}

export function buildRenderPlan(
  tiles: readonly TileState[],
  prevTileCountRef: MutableRefObject<number>,
  knownTileIdsRef: MutableRefObject<Set<string>>
): BoardRenderPlan {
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

export function collectTileHexKeys(tiles: readonly TileState[]): Set<string> {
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

export function collectAdjacentFlipTargets(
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

export function reconcilePendingFlips<K, T>(params: {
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

export function collectRevealedEnemies(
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

export function collectRevealedRuins(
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

export interface SchedulePendingFlipSequencesParams {
  layersRef: RefObject<WorldLayers | null>;
  layers: WorldLayers;
  animManager: AnimationManager;
  particleManager: ParticleManager;
  delayMs: number;
  sessionId: number;
  sessionIdRef: RefObject<number>;
  latestMapRef: RefObject<ClientMapState | null>;
  scheduleTimer: (fn: () => void, delayMs: number) => ReturnType<typeof setTimeout>;
  pendingFlipTokenIdsRef: MutableRefObject<Set<string>>;
  pendingFlipTargetsRef: MutableRefObject<EnemyFlipTarget[]>;
  pendingRuinsFlipHexKeysRef: MutableRefObject<Set<string>>;
  pendingRuinsFlipTargetsRef: MutableRefObject<RuinsFlipTarget[]>;
  flipAnimationInProgressRef: MutableRefObject<boolean>;
  hasDeferredUpdateDuringFlipRef: MutableRefObject<boolean>;
  prevMapSignaturesRef: MutableRefObject<MapRenderSignatures | null>;
  onDeferredCatchUp: () => void;
}

/**
 * Schedule queued enemy and ruins token flips under a single in-flight barrier.
 * Defers follow-up map updates until all active flip groups settle and marks any
 * failed group `INCOMPLETE_LAYER_SIGNATURE` so a catch-up render retries it.
 */
export function schedulePendingFlipSequences({
  layersRef,
  layers,
  animManager,
  particleManager,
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
  onDeferredCatchUp,
}: SchedulePendingFlipSequencesParams): void {
  const enemyTargets = pendingFlipTargetsRef.current;
  const ruinsTargets = pendingRuinsFlipTargetsRef.current;
  const activeGroups =
    (enemyTargets.length > 0 ? 1 : 0) + (ruinsTargets.length > 0 ? 1 : 0);
  if (activeGroups === 0) return;

  pendingFlipTargetsRef.current = [];
  pendingRuinsFlipTargetsRef.current = [];
  flipAnimationInProgressRef.current = true;

  const isSessionEnded = () => sessionIdRef.current !== sessionId || !layersRef.current;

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
      onDeferredCatchUp();
    }
  };

  scheduleTimer(() => {
    if (isSessionEnded()) return;
    if (enemyTargets.length > 0) {
      animateEnemyFlips(
        layers,
        enemyTargets,
        animManager,
        particleManager,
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
          layers,
          liveRuinsTargets,
          animManager,
          particleManager,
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
}
