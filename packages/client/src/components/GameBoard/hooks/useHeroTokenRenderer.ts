/**
 * Hero token rendering hook separated from map layer rendering so hero movement
 * does not rebuild tiles, overlays, enemies, ruins, or board shape layers.
 *
 * Ownership invariant: borrows shared hero textures from `pixiTextureLoader` /
 * `Assets.cache`; container cleanup delegates to `cleanupStaleHeroContainers`
 * and never destroys cached textures.
 */

import { useEffect, type MutableRefObject, type RefObject } from "react";
import type { Container } from "pixi.js";
import { HERO_NAMES, hexKey, type HexCoord } from "@mage-knight/shared";
import type { ClientPlayer } from "../../../rust";
import { Easing, HERO_MOVE_DURATION_MS, type AnimationManager } from "../pixi/animations";
import { hexToPixel } from "../pixi/hexMath";
import {
  cleanupStaleHeroContainers,
  getOrCreateHeroContainer,
  renderHeroIntoContainer,
} from "../pixi/rendering";
import type { WorldLayers } from "../pixi/types";
import { computeHeroVisualKey, getPositionedPlayerIds } from "./boardRenderState";

/**
 * Group player IDs by their hex position for same-hex offset calculation.
 */
export function buildHerosByHex(players: readonly ClientPlayer[]): Map<string, string[]> {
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

export interface UseHeroTokenRendererParams {
  isInitialized: boolean;
  heroRenderSignature: string;
  postIntroHeroCounter: number;
  layersRef: RefObject<WorldLayers | null>;
  animationManagerRef: RefObject<AnimationManager | null>;
  heroContainersRef: MutableRefObject<Map<string, Container>>;
  latestPlayersRef: RefObject<readonly ClientPlayer[] | null>;
  latestMyPlayerIdRef: RefObject<string | null>;
  hasHeroRightClickRef: RefObject<boolean>;
  introInProgressRef: RefObject<boolean>;
  hasDeferredHeroUpdateDuringIntroRef: MutableRefObject<boolean>;
  prevHeroPositionsRef: MutableRefObject<Map<string, HexCoord>>;
  prevHeroVisualKeysRef: MutableRefObject<Map<string, string>>;
  onHeroRightClickStable: () => void;
}

export function useHeroTokenRenderer({
  isInitialized,
  heroRenderSignature,
  postIntroHeroCounter,
  layersRef,
  animationManagerRef,
  heroContainersRef,
  latestPlayersRef,
  latestMyPlayerIdRef,
  hasHeroRightClickRef,
  introInProgressRef,
  hasDeferredHeroUpdateDuringIntroRef,
  prevHeroPositionsRef,
  prevHeroVisualKeysRef,
  onHeroRightClickStable,
}: UseHeroTokenRendererParams): void {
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
          canRightClick ? onHeroRightClickStable : undefined
        );
      }

      prevHeroPositionsRef.current.set(p.id, p.position);
    }
  }, [
    isInitialized,
    heroRenderSignature,
    postIntroHeroCounter,
    onHeroRightClickStable,
    layersRef,
    animationManagerRef,
    heroContainersRef,
    latestPlayersRef,
    latestMyPlayerIdRef,
    hasHeroRightClickRef,
    introInProgressRef,
    hasDeferredHeroUpdateDuringIntroRef,
    prevHeroPositionsRef,
    prevHeroVisualKeysRef,
  ]);
}
