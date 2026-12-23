/**
 * Ancient Ruins token rendering for PixiJS hex grid.
 *
 * Renders yellow ruins tokens centered on empty Ancient Ruins hexes (or tucked into an
 * upper-right badge when surviving enemies share the hex), showing the yellow back while
 * unrevealed or awaiting a reveal flip and token artwork once revealed.
 */

import { hexKey, type HexCoord } from "@mage-knight/shared";
import type { ClientHexState } from "../../../../rust";
import { getEnemyTokenBackUrl, getRuinsTokenFaceUrl } from "../../../../assets/assetPaths";
import { hexToPixel } from "../hexMath";
import type { PixelPosition, WorldLayers } from "../types";
import { ENEMY_TOKEN_SIZE, HEX_SIZE } from "../types";
import type { AnimationManager } from "../animations";
import type { ParticleManager } from "../particles";
import {
  RUINS_LABEL_PREFIX,
  animateTokenFlips,
  renderCircularTokenBatch,
  type CircularTokenSpec,
  type RenderCircularTokenBatchResult,
} from "./circularToken";

const SHARED_HEX_RUINS_SCALE = 0.45;
const SHARED_HEX_RUINS_OFFSET = HEX_SIZE * 0.48;

interface RuinsTokenLayout {
  readonly position: PixelPosition;
  readonly tokenSize: number;
}

/**
 * Resolve ruins token position and diameter for a hex.
 * Centered full-size on empty hexes; shifted to a compact upper-right badge when surviving
 * enemies share the hex (e.g., after retreating from a partially defeated ruins encounter).
 */
function getRuinsTokenLayout(hexCoord: HexCoord, hasEnemies: boolean): RuinsTokenLayout {
  const center = hexToPixel(hexCoord);
  if (!hasEnemies) {
    return { position: center, tokenSize: ENEMY_TOKEN_SIZE };
  }
  return {
    position: {
      x: center.x + SHARED_HEX_RUINS_OFFSET,
      y: center.y - SHARED_HEX_RUINS_OFFSET,
    },
    tokenSize: ENEMY_TOKEN_SIZE * SHARED_HEX_RUINS_SCALE,
  };
}

/**
 * Render Ancient Ruins tokens on hexes with optional drop-intro animation.
 */
export async function renderRuinsTokens(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  animManager: AnimationManager | null = null,
  particleManager: ParticleManager | null = null,
  playIntro: boolean = false,
  initialDelayMs: number = 0,
  onIntroComplete?: () => void,
  isPendingFlip?: (hexKey: string) => boolean,
  onlyAnimateHexKeys?: Set<string>,
  isCancelled?: () => boolean,
  isDropCancelled?: () => boolean,
  startIntroAfter?: Promise<void>
): Promise<RenderCircularTokenBatchResult> {
  const backUrl = getEnemyTokenBackUrl("yellow");
  const specs: CircularTokenSpec[] = [];

  for (const hex of Object.values(hexes)) {
    if (!hex.ruinsToken) continue;

    const key = hexKey(hex.coord);
    const layout = getRuinsTokenLayout(hex.coord, hex.enemies.length > 0);
    const shouldAnimateThisHex = !onlyAnimateHexKeys || onlyAnimateHexKeys.has(key);
    const revealedFaceUrl =
      hex.ruinsToken.isRevealed && hex.ruinsToken.tokenId
        ? getRuinsTokenFaceUrl(hex.ruinsToken.tokenId)
        : null;
    const resolveImageUrl = () =>
      revealedFaceUrl && !(isPendingFlip?.(key) ?? false) ? revealedFaceUrl : backUrl;

    specs.push({
      label: `${RUINS_LABEL_PREFIX}${key}`,
      imageUrl: resolveImageUrl(),
      resolveLiveImageUrl: revealedFaceUrl && isPendingFlip ? resolveImageUrl : undefined,
      fallbackImageUrl: backUrl,
      position: layout.position,
      tokenSize: layout.tokenSize,
      shouldAnimate: shouldAnimateThisHex,
    });
  }

  return renderCircularTokenBatch({
    layers,
    labelPrefix: RUINS_LABEL_PREFIX,
    idPrefix: "ruins",
    logLabel: "ruins token",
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

/**
 * Data needed to flip an Ancient Ruins token from unrevealed back to revealed artwork.
 */
export interface RuinsFlipTarget {
  tokenId: string;
  hexCoord: { q: number; r: number };
  hasEnemies: boolean;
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
  onComplete?: (allSucceeded: boolean) => void,
  isCancelled?: () => boolean
): Promise<void> {
  return animateTokenFlips({
    idPrefix: "ruins",
    logPrefix: "animateRuinsFlips",
    layers,
    targets: targets.map((target) => {
      const layout = getRuinsTokenLayout(target.hexCoord, target.hasEnemies);
      return {
        containerLabel: `${RUINS_LABEL_PREFIX}${hexKey(target.hexCoord)}`,
        revealedUrl: getRuinsTokenFaceUrl(target.tokenId),
        position: layout.position,
        tokenSize: layout.tokenSize,
      };
    }),
    animManager,
    particleManager,
    initialDelayMs,
    onComplete,
    isCancelled,
  });
}
