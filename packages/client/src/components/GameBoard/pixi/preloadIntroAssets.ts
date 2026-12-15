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
  getRuinsTokenBackUrl,
  getRuinsTokenFaceUrl,
  type EnemyTokenColor,
} from "../../../assets/assetPaths";

/**
 * Preload and decode an image off the main thread, then add to PixiJS cache.
 * Uses createImageBitmap() for reliable off-main-thread decoding.
 * Returns immediately if already cached.
 *
 * @see https://developer.mozilla.org/en-US/docs/Web/API/Window/createImageBitmap
 */

/**
 * Preload all assets needed for the intro animation.
 * Call this BEFORE starting the intro sequence.
 *
 * @param map - Current map state with tiles and hexes
 * @param players - Current players for hero token lookup
 * @returns Promise that resolves when all assets are preloaded
 */
export async function preloadIntroAssets(
  map: ClientMapState,
  players: readonly ClientPlayer[]
): Promise<void> {
  const urlsToPreload: string[] = [];

  // Collect tile image URLs (only for revealed tiles that have tileId)
  for (const tile of map.tiles) {
    if (tile.tileId) {
      urlsToPreload.push(getTileImageUrl(tile.tileId));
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
    urlsToPreload.push(getEnemyTokenBackUrl(color));
  }

  // Optional ruins artwork URLs: failures must not abort unrelated board layer updates.
  const optionalRuinsUrls: string[] = [];
  if (hasRuinsTokens) {
    optionalRuinsUrls.push(getRuinsTokenBackUrl());
  }
  for (const tokenId of revealedRuinsTokenIds) {
    optionalRuinsUrls.push(getRuinsTokenFaceUrl(tokenId));
  }

  // Collect hero token URLs for all players
  for (const player of players) {
    urlsToPreload.push(getHeroTokenUrl(player.hero));
  }

  // GPU texture upload is unavoidably blocking in JavaScript.
  // To minimize perceived jank, we load textures ONE AT A TIME with yields
  // between each upload, allowing animations (dust particles) to run.
  // See: https://pixijs.com/8.x/guides/components/textures
  for (const url of urlsToPreload) {
    if (!Assets.cache.has(url)) {
      await Assets.load(url);
      // Yield to event loop after each texture upload so animations can run
      await new Promise(resolve => setTimeout(resolve, 0));
    }
  }

  for (const url of optionalRuinsUrls) {
    if (!Assets.cache.has(url)) {
      try {
        await Assets.load(url);
      } catch (error) {
        console.warn(`[preloadIntroAssets] Failed to preload ruins texture: ${url}`, error);
      }
      await new Promise(resolve => setTimeout(resolve, 0));
    }
  }
}
