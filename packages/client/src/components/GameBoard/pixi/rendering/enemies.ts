/**
 * Enemy token rendering for PixiJS hex grid
 */

import type { Container } from "pixi.js";
import { hexKey } from "@mage-knight/shared";
import type { ClientHexState } from "../../../../rust";
import {
  getEnemyImageUrl,
  getEnemyTokenBackUrl,
  tokenIdToEnemyId,
  type EnemyTokenColor,
} from "../../../../assets/assetPaths";
import { hexToPixel, getEnemyOffset } from "../hexMath";
import type { WorldLayers, PixelPosition } from "../types";
import { ENEMY_TOKEN_SIZE } from "../types";
import type { AnimationManager } from "../animations";
import type { ParticleManager } from "../particles";
import {
  animateTokenDrop,
  animateTokenFlips,
  createCircularTokenContainer,
  loadCachedTexture,
} from "./circularToken";

interface EnemyAnimData {
  container: Container;
  position: PixelPosition;
}

/**
 * Render enemy tokens on hexes with optional theatrical intro.
 */
export async function renderEnemies(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  animManager: AnimationManager | null,
  particleManager: ParticleManager | null,
  playIntro: boolean,
  initialDelayMs: number = 0,
  onIntroComplete?: () => void,
  onlyAnimateHexKeys?: Set<string>,
  pendingFlipTokenIds?: Set<string>,
  isCancelled?: () => boolean,
  isDropCancelled?: () => boolean
): Promise<void> {
  if (isCancelled?.()) return;
  for (const child of layers.enemies.removeChildren()) {
    child.destroy({ children: true });
  }

  const shouldAnimateIntro = Boolean(playIntro && animManager && particleManager);
  const enemyData: EnemyAnimData[] = [];

  for (const hex of Object.values(hexes)) {
    if (hex.enemies.length === 0) continue;

    const hexCenter = hexToPixel(hex.coord);
    const thisHexKey = hexKey(hex.coord);
    const shouldAnimateThisHex = !onlyAnimateHexKeys || onlyAnimateHexKeys.has(thisHexKey);

    for (let i = 0; i < hex.enemies.length; i++) {
      const enemy = hex.enemies[i];
      if (!enemy) continue;

      const offset = getEnemyOffset(i, hex.enemies.length, ENEMY_TOKEN_SIZE);
      const enemyPos = { x: hexCenter.x + offset.x, y: hexCenter.y + offset.y };

      const isPendingFlip = pendingFlipTokenIds?.has(enemy.tokenId ?? "");
      const shouldShowRevealed = enemy.isRevealed && enemy.tokenId && !isPendingFlip;

      let imageUrl: string;
      if (shouldShowRevealed && enemy.tokenId) {
        const enemyId = tokenIdToEnemyId(enemy.tokenId);
        imageUrl = getEnemyImageUrl(enemyId);
      } else {
        const tokenColor = (enemy.color === "gray" ? "grey" : enemy.color) as EnemyTokenColor;
        imageUrl = getEnemyTokenBackUrl(tokenColor);
      }

      try {
        const texture = await loadCachedTexture(imageUrl);
        if (isCancelled?.()) return;

        const enemyContainer = createCircularTokenContainer(
          texture,
          `enemy-${thisHexKey}-${i}`,
          enemyPos,
          ENEMY_TOKEN_SIZE
        );

        if (shouldAnimateIntro && shouldAnimateThisHex) {
          enemyContainer.alpha = 0;
          enemyContainer.scale.set(0);
          enemyData.push({ container: enemyContainer, position: enemyPos });
        }

        layers.enemies.addChild(enemyContainer);
      } catch (error) {
        console.error(`Failed to load enemy texture: ${imageUrl}`, error);
      }
    }
  }

  if (isCancelled?.()) return;

  if (shouldAnimateIntro && animManager && particleManager && enemyData.length > 0) {
    enemyData.forEach(({ container, position }, index) => {
      animateTokenDrop({
        idPrefix: "enemy",
        container,
        position,
        index,
        isLast: index === enemyData.length - 1,
        tokenSize: ENEMY_TOKEN_SIZE,
        layers,
        animManager,
        particleManager,
        initialDelayMs,
        onIntroComplete,
        isCancelled: isDropCancelled,
      });
    });
  } else if (playIntro && enemyData.length === 0 && onIntroComplete) {
    setTimeout(() => {
      if (!isDropCancelled?.()) {
        onIntroComplete();
      }
    }, initialDelayMs);
  }
}

/**
 * Data needed to flip an enemy token from unrevealed to revealed.
 */
export interface EnemyFlipTarget {
  tokenId: string;
  hexCoord: { q: number; r: number };
  color: string;
  indexInHex: number;
  totalInHex: number;
}

/**
 * Animate enemy tokens flipping from unrevealed (back) to revealed (front).
 */
export async function animateEnemyFlips(
  layers: WorldLayers,
  targets: EnemyFlipTarget[],
  animManager: AnimationManager,
  particleManager: ParticleManager,
  initialDelayMs: number = 0,
  onComplete?: () => void,
  isCancelled?: () => boolean
): Promise<void> {
  return animateTokenFlips({
    idPrefix: "enemy",
    logPrefix: "animateEnemyFlips",
    tokenSize: ENEMY_TOKEN_SIZE,
    layers,
    targets: targets.map((target) => {
      const hexCenter = hexToPixel(target.hexCoord);
      const offset = getEnemyOffset(target.indexInHex, target.totalInHex, ENEMY_TOKEN_SIZE);
      return {
        containerLabel: `enemy-${hexKey(target.hexCoord)}-${target.indexInHex}`,
        revealedUrl: getEnemyImageUrl(tokenIdToEnemyId(target.tokenId)),
        position: { x: hexCenter.x + offset.x, y: hexCenter.y + offset.y },
      };
    }),
    animManager,
    particleManager,
    initialDelayMs,
    onComplete,
    isCancelled,
  });
}
