/**
 * Ancient Ruins token rendering for PixiJS hex grid.
 *
 * Renders yellow ruins tokens centered on Ancient Ruins hexes (yellow back while
 * unrevealed or awaiting a reveal flip, token artwork once revealed).
 */

import type { Container } from "pixi.js";
import { hexKey } from "@mage-knight/shared";
import type { ClientHexState } from "../../../../rust";
import { getRuinsTokenBackUrl, getRuinsTokenFaceUrl } from "../../../../assets/assetPaths";
import { hexToPixel } from "../hexMath";
import type { WorldLayers } from "../types";
import { ENEMY_TOKEN_SIZE } from "../types";
import type { AnimationManager } from "../animations";
import type { ParticleManager } from "../particles";
import {
  animateTokenFlips,
  createCircularTokenContainer,
  loadCachedTexture,
  playTokenDropIntro,
  type StagedCircularToken,
  type TokenAnimData,
} from "./circularToken";

const RUINS_LABEL_PREFIX = "ruins-";

/**
 * Render Ancient Ruins tokens on hexes with optional drop-intro animation.
 * Stages replacement textures before clearing existing `ruins-*` children so a cancelled
 * async load never blanks the previously committed ruins layer.
 */
export async function renderRuinsTokens(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  animManager: AnimationManager | null = null,
  particleManager: ParticleManager | null = null,
  playIntro: boolean = false,
  initialDelayMs: number = 0,
  onIntroComplete?: () => void,
  pendingFlipHexKeys?: Set<string>,
  onlyAnimateHexKeys?: Set<string>,
  isCancelled?: () => boolean,
  isDropCancelled?: () => boolean
): Promise<void> {
  if (isCancelled?.()) return;

  const shouldAnimateIntro = Boolean(playIntro && animManager && particleManager);
  const staged: StagedCircularToken[] = [];

  for (const hex of Object.values(hexes)) {
    if (!hex.ruinsToken) continue;

    const key = hexKey(hex.coord);
    const tokenPos = hexToPixel(hex.coord);
    const shouldAnimateThisHex = !onlyAnimateHexKeys || onlyAnimateHexKeys.has(key);

    const isPendingFlip = pendingFlipHexKeys?.has(key) ?? false;
    const shouldShowRevealed =
      hex.ruinsToken.isRevealed && Boolean(hex.ruinsToken.tokenId) && !isPendingFlip;

    const imageUrl =
      shouldShowRevealed && hex.ruinsToken.tokenId
        ? getRuinsTokenFaceUrl(hex.ruinsToken.tokenId)
        : getRuinsTokenBackUrl();

    try {
      const texture = await loadCachedTexture(imageUrl);
      if (isCancelled?.()) return;
      staged.push({
        label: `${RUINS_LABEL_PREFIX}${key}`,
        texture,
        position: tokenPos,
        shouldAnimate: shouldAnimateIntro && shouldAnimateThisHex,
      });
    } catch (error) {
      console.error(`Failed to load ruins token texture: ${imageUrl}`, error);
    }
  }

  if (isCancelled?.()) return;

  // Atomically swap ruins containers after all async texture loads complete.
  const toRemove: Container[] = [];
  for (const child of layers.enemies.children) {
    if (child.label?.startsWith(RUINS_LABEL_PREFIX)) {
      toRemove.push(child as Container);
    }
  }
  for (const token of toRemove) {
    layers.enemies.removeChild(token);
    token.destroy({ children: true });
  }

  const ruinsData: TokenAnimData[] = [];
  for (const entry of staged) {
    const tokenContainer = createCircularTokenContainer(
      entry.texture,
      entry.label,
      entry.position,
      ENEMY_TOKEN_SIZE
    );

    if (entry.shouldAnimate) {
      tokenContainer.alpha = 0;
      tokenContainer.scale.set(0);
      ruinsData.push({ container: tokenContainer, position: entry.position });
    }

    layers.enemies.addChild(tokenContainer);
  }

  playTokenDropIntro({
    idPrefix: "ruins",
    tokens: ruinsData,
    playIntro,
    animManager,
    particleManager,
    tokenSize: ENEMY_TOKEN_SIZE,
    layers,
    initialDelayMs,
    onIntroComplete,
    isDropCancelled,
  });
}

/**
 * Data needed to flip an Ancient Ruins token from unrevealed back to revealed artwork.
 */
export interface RuinsFlipTarget {
  tokenId: string;
  hexCoord: { q: number; r: number };
}

/**
 * Animate Ancient Ruins tokens flipping from unrevealed (yellow back) to revealed (front).
 */
export async function animateRuinsFlips(
  layers: WorldLayers,
  targets: RuinsFlipTarget[],
  animManager: AnimationManager,
  particleManager: ParticleManager,
  initialDelayMs: number = 0,
  onComplete?: () => void,
  isCancelled?: () => boolean
): Promise<void> {
  return animateTokenFlips({
    idPrefix: "ruins",
    logPrefix: "animateRuinsFlips",
    tokenSize: ENEMY_TOKEN_SIZE,
    layers,
    targets: targets.map((target) => ({
      containerLabel: `${RUINS_LABEL_PREFIX}${hexKey(target.hexCoord)}`,
      revealedUrl: getRuinsTokenFaceUrl(target.tokenId),
      position: hexToPixel(target.hexCoord),
    })),
    animManager,
    particleManager,
    initialDelayMs,
    onComplete,
    isCancelled,
  });
}
