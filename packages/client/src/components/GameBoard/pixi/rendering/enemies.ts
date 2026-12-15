/**
 * Enemy token rendering for PixiJS hex grid
 */

import { hexKey } from "@mage-knight/shared";
import type { ClientHexState } from "../../../../rust";
import {
  getEnemyImageUrl,
  getEnemyTokenBackUrl,
  tokenIdToEnemyId,
  type EnemyTokenColor,
} from "../../../../assets/assetPaths";
import { hexToPixel, getEnemyOffset } from "../hexMath";
import type { WorldLayers } from "../types";
import { ENEMY_TOKEN_SIZE } from "../types";
import type { AnimationManager } from "../animations";
import type { ParticleManager } from "../particles";
import {
  ENEMY_LABEL_PREFIX,
  RUINS_LABEL_PREFIX,
  animateTokenFlips,
  renderCircularTokenBatch,
  type CircularTokenSpec,
  type RenderCircularTokenBatchResult,
} from "./circularToken";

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
): Promise<RenderCircularTokenBatchResult> {
  const specs: CircularTokenSpec[] = [];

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
      const tokenColor = (enemy.color === "gray" ? "grey" : enemy.color) as EnemyTokenColor;
      const backUrl = getEnemyTokenBackUrl(tokenColor);

      const isPendingFlip = pendingFlipTokenIds?.has(enemy.tokenId ?? "");
      const shouldShowRevealed = enemy.isRevealed && Boolean(enemy.tokenId) && !isPendingFlip;
      const imageUrl =
        shouldShowRevealed && enemy.tokenId
          ? getEnemyImageUrl(tokenIdToEnemyId(enemy.tokenId))
          : backUrl;

      specs.push({
        label: `${ENEMY_LABEL_PREFIX}${thisHexKey}-${i}`,
        imageUrl,
        fallbackImageUrl: backUrl,
        position: enemyPos,
        tokenSize: ENEMY_TOKEN_SIZE,
        shouldAnimate: shouldAnimateThisHex,
      });
    }
  }

  return renderCircularTokenBatch({
    layers,
    labelPrefix: ENEMY_LABEL_PREFIX,
    insertBeforePrefix: RUINS_LABEL_PREFIX,
    idPrefix: "enemy",
    logLabel: "enemy",
    specs,
    playIntro,
    animManager,
    particleManager,
    initialDelayMs,
    onIntroComplete,
    isCancelled,
    isDropCancelled,
  });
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
  onComplete?: (allSucceeded: boolean) => void,
  isCancelled?: () => boolean
): Promise<void> {
  return animateTokenFlips({
    idPrefix: "enemy",
    logPrefix: "animateEnemyFlips",
    layers,
    targets: targets.map((target) => {
      const hexCenter = hexToPixel(target.hexCoord);
      const offset = getEnemyOffset(target.indexInHex, target.totalInHex, ENEMY_TOKEN_SIZE);
      return {
        containerLabel: `${ENEMY_LABEL_PREFIX}${hexKey(target.hexCoord)}-${target.indexInHex}`,
        revealedUrl: getEnemyImageUrl(tokenIdToEnemyId(target.tokenId)),
        position: { x: hexCenter.x + offset.x, y: hexCenter.y + offset.y },
        tokenSize: ENEMY_TOKEN_SIZE,
      };
    }),
    animManager,
    particleManager,
    initialDelayMs,
    onComplete,
    isCancelled,
  });
}
