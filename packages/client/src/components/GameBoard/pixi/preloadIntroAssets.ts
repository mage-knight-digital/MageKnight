/**
 * Preload intro assets for smooth animation
 *
 * Preloads tile images, enemy tokens, and hero token BEFORE the intro
 * animation starts. Uses Image.decode() for off-main-thread decoding,
 * then loads into PixiJS Assets cache so they're ready instantly.
 *
 * This prevents jank during tile drop animation where textures were
 * previously loaded on-demand, blocking the main thread.
 */

import { Assets } from "pixi.js";
import type { ClientMapState, ClientPlayer } from "../../../rust";
import {
  getTileImageUrl,
  getEnemyTokenBackUrl,
  getHeroTokenUrl,
  getRuinsTokenFaceUrl,
  type EnemyTokenColor,
} from "../../../assets/assetPaths";
import { UI_ART } from "../../../assets/ui";

/**
 * Preload all assets needed for the intro animation in parallel.
 * Call this BEFORE starting the intro sequence.
 *
 * Includes revealed tiles, enemy token backs, hero tokens, and optional ruins
 * artwork. Revealed enemy faces remain owned by `renderEnemies`/`animateEnemyFlips`
 * so per-token fallback and retry semantics stay intact.
 *
 * @param map - Current map state with tiles and hexes
 * @param players - Current players for hero token lookup
 * @returns Promise that resolves when all assets are preloaded
 */
export async function preloadIntroAssets(
  map: ClientMapState,
  players: readonly ClientPlayer[]
): Promise<void> {
  const requiredUrls = new Set<string>();

  // Collect tile image URLs (only for revealed tiles that have tileId)
  for (const tile of map.tiles) {
    if (tile.tileId) {
      requiredUrls.add(getTileImageUrl(tile.tileId));
    }
  }

  // Collect enemy token back URLs and ruins token back/face URLs
  const enemyColors = new Set<EnemyTokenColor>();
  let hasRuinsTokens = false;
  const revealedRuinsTokenIds = new Set<string>();
  for (const hex of Object.values(map.hexes)) {
    for (const enemy of hex.enemies) {
      const color = (enemy.color === "gray" ? "grey" : enemy.color) as EnemyTokenColor;
      enemyColors.add(color);
    }
    if (hex.ruinsToken) {
      hasRuinsTokens = true;
      if (hex.ruinsToken.isRevealed && hex.ruinsToken.tokenId) {
        revealedRuinsTokenIds.add(hex.ruinsToken.tokenId);
      }
    }
  }
  for (const color of enemyColors) {
    requiredUrls.add(getEnemyTokenBackUrl(color));
  }

  // Optional ruins artwork URLs: failures must not abort unrelated board layer updates.
  const optionalRuinsUrls = new Set<string>();
  if (hasRuinsTokens) {
    optionalRuinsUrls.add(getEnemyTokenBackUrl("yellow"));
  }
  for (const tokenId of revealedRuinsTokenIds) {
    optionalRuinsUrls.add(getRuinsTokenFaceUrl(tokenId));
  }

  // Collect hero token URLs for all players
  for (const player of players) {
    requiredUrls.add(getHeroTokenUrl(player.hero));
  }
  if (players.length > 0) {
    optionalRuinsUrls.add(UI_ART.heroMapRing);
  }

  const uncachedRequired = [...requiredUrls].filter((url) => !Assets.cache.has(url));
  const uncachedOptional = [...optionalRuinsUrls].filter(
    (url) => !requiredUrls.has(url) && !Assets.cache.has(url)
  );

  // Load all intro assets concurrently: intro textures are small (~60-500KB each)
  // and loading them in parallel avoids multi-second sequential queue stalls.
  const requiredPromise =
    uncachedRequired.length > 0
      ? Promise.all(uncachedRequired.map((url) => Assets.load(url)))
      : Promise.resolve();

  const optionalPromise =
    uncachedOptional.length > 0
      ? Promise.allSettled(
          uncachedOptional.map(async (url) => {
            try {
              await Assets.load(url);
            } catch (error) {
              console.warn(`[preloadIntroAssets] Failed to preload ruins texture: ${url}`, error);
            }
          })
        )
      : Promise.resolve();

  await Promise.all([requiredPromise, optionalPromise]);
}
