/**
 * Enemy token rendering for PixiJS hex grid
 */

import { hexKey } from "@mage-knight/shared";
import type { ClientHexState, ClientPlayer, ClientPursuingEnemy } from "../../../../rust";
import { Assets, Container, Graphics, Sprite, Text } from "pixi.js";
import { getShieldAppearance } from "../../../../utils/cityShields";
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
  isDropCancelled?: () => boolean,
  startIntroAfter?: Promise<void>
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
        unrevealedGlyph: shouldShowRevealed ? undefined : "?",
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
    startIntroAfter,
    onIntroComplete,
    isCancelled,
    isDropCancelled,
  });
}

export const PURSUER_LABEL_PREFIX = "pursuer-";

/**
 * Render active pursuing enemy tokens on hexes with a target Hero shield badge
 * and face-down/dimmed styling when stunned (`isFlipped === true`).
 *
 * Preloads all textures before mutating `layers.enemies` and returns `{ complete }`
 * so failed texture loads trigger retries without wiping existing sprites.
 */
export async function renderPursuingEnemies(
  layers: WorldLayers,
  pursuingEnemies: readonly ClientPursuingEnemy[],
  players: readonly ClientPlayer[],
  isCancelled?: () => boolean,
): Promise<{ complete: boolean }> {
  const clearExisting = () => {
    const existing = layers.enemies.children.filter((c) => c.label.startsWith(PURSUER_LABEL_PREFIX));
    for (const child of existing) {
      layers.enemies.removeChild(child);
      child.destroy({ children: true });
    }
  };

  if (pursuingEnemies.length === 0) {
    if (!isCancelled?.()) clearExisting();
    return { complete: true };
  }

  const byHex = new Map<string, ClientPursuingEnemy[]>();
  for (const pursuer of pursuingEnemies) {
    const k = hexKey(pursuer.coord);
    const list = byHex.get(k);
    if (list) list.push(pursuer);
    else byHex.set(k, [pursuer]);
  }

  interface StagedPursuer {
    readonly pursuer: ClientPursuingEnemy;
    readonly position: { x: number; y: number };
    readonly texture: Awaited<ReturnType<typeof Assets.load>>;
  }

  const staged: StagedPursuer[] = [];
  let complete = true;

  for (const [, list] of byHex) {
    for (let i = 0; i < list.length; i++) {
      const pursuer = list[i];
      if (!pursuer) continue;
      if (isCancelled?.()) return { complete: false };

      const hexCenter = hexToPixel(pursuer.coord);
      const offset = getEnemyOffset(i, list.length, ENEMY_TOKEN_SIZE);
      const tokenColor = (pursuer.color === "gray" ? "grey" : pursuer.color) as EnemyTokenColor;
      const backUrl = getEnemyTokenBackUrl(tokenColor);
      const imageUrl = pursuer.isFlipped
        ? backUrl
        : getEnemyImageUrl(tokenIdToEnemyId(pursuer.tokenId));

      let texture: Awaited<ReturnType<typeof Assets.load>> | null = null;
      try {
        texture = await Assets.load(imageUrl);
      } catch {
        try {
          texture = await Assets.load(backUrl);
        } catch {
          complete = false;
        }
      }
      if (isCancelled?.()) return { complete: false };
      if (!texture) continue;

      staged.push({
        pursuer,
        position: { x: hexCenter.x + offset.x, y: hexCenter.y + offset.y },
        texture,
      });
    }
  }

  if (isCancelled?.()) return { complete: false };
  clearExisting();

  for (const { pursuer, position, texture } of staged) {
    const container = new Container();
    container.label = `${PURSUER_LABEL_PREFIX}${pursuer.id}`;
    container.position.set(position.x, position.y);
    container.alpha = pursuer.isFlipped ? 0.6 : 1;

    const sprite = new Sprite(texture);
    sprite.anchor.set(0.5);
    sprite.width = ENEMY_TOKEN_SIZE;
    sprite.height = ENEMY_TOKEN_SIZE;

    const mask = new Graphics();
    mask.circle(0, 0, ENEMY_TOKEN_SIZE / 2);
    mask.fill(0xffffff);
    sprite.mask = mask;

    container.addChild(mask);
    container.addChild(sprite);

    const appearance = getShieldAppearance(pursuer.targetPlayerId, players as ClientPlayer[]);
    const badge = new Graphics();
    badge.circle(ENEMY_TOKEN_SIZE * 0.32, -ENEMY_TOKEN_SIZE * 0.32, 9);
    badge.fill(appearance.fillColor);
    badge.stroke({ width: 1.5, color: 0xffffff });
    container.addChild(badge);

    const initial = new Text({
      text: appearance.initial,
      style: { fontSize: 10, fill: 0xffffff, fontWeight: "bold" },
    });
    initial.anchor.set(0.5);
    initial.position.set(ENEMY_TOKEN_SIZE * 0.32, -ENEMY_TOKEN_SIZE * 0.32);
    container.addChild(initial);

    layers.enemies.addChild(container);
  }

  return { complete };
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
