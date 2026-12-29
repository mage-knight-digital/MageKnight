/**
 * Centralized PixiJS texture loading and caching utility
 *
 * This module provides:
 * - Unified texture cache across all components
 * - Proper texture disposal to prevent VRAM leaks
 * - Single placeholder texture shared across the app
 * - Sprite-sheet preloading driven by `cardAtlas.ts`
 *
 * Usage:
 *   import { getCardTexture } from './pixiTextureLoader';
 *
 *   // Load a texture (cached automatically)
 *   const texture = await getCardTexture(cardId);
 *   // Destroy the sprite on unmount. The cache owns its texture.
 */

import { Texture, Rectangle, Assets } from "pixi.js";
import type { CardId } from "../rust/types";
import { assetUrl } from "../assets/assetPaths";
import {
  getBackgroundWarmSheetFiles,
  getCardSpriteData,
  loadAtlas,
  type SpriteData,
} from "./cardAtlas";
import { shouldSkipSpeculativeAssetWarming } from "./webglCapabilities";
import { clearCroppedSpriteCache } from "./warmedSpriteCanvas";
import { disposeCircularTokenTextures } from "./circularTokenTexture";

// ============================================================================
// Types
// ============================================================================

export type TextureType = "card" | "unit" | "spell" | "aa";

// ============================================================================
// Module State
// ============================================================================

// Unified texture cache - shared across all components
const textureCache = new Map<string, Texture>();

// Track in-flight loading promises to avoid duplicate loads
const loadingTextures = new Map<string, Promise<Texture>>();

// Placeholder texture (created lazily, shared across all components)
let placeholderTexture: Texture | null = null;
let placeholderCanvas: HTMLCanvasElement | null = null;
let placeholderFallbackCount = 0;

/** sRGB aligned with `index.css` `--surface-ground` for shared placeholder tiles. */
const SURFACE_GROUND_PLACEHOLDER_HEX = "#1b1a17";
const BACKGROUND_WARM_IDLE_TIMEOUT_MS = 2500;
const BACKGROUND_WARM_FALLBACK_DELAY_MS = 500;
const DEFAULT_BACKGROUND_WARM_INITIAL_DELAY_MS = 2000;
const DEFAULT_BACKGROUND_WARM_INTER_SHEET_DELAY_MS = 500;

export interface BackgroundWarmingOptions {
  readonly initialDelayMs?: number;
  readonly interSheetDelayMs?: number;
}

// Background sprite-sheet warming state: armed by main.tsx after first paint,
// started only once a live game finishes its board intro, and suspended during
// any subsequent game's intro so 185MB of atlas decodes never starve startup.
let backgroundWarmingArmed = false;
let backgroundWarmingStarted = false;
let backgroundWarmingGeneration = 0;
let backgroundWarmingSuspendCount = 0;
let backgroundWarmingResumeWaiters: Array<() => void> = [];
let backgroundWarmInitialDelayMs = DEFAULT_BACKGROUND_WARM_INITIAL_DELAY_MS;
let backgroundWarmInterSheetDelayMs = DEFAULT_BACKGROUND_WARM_INTER_SHEET_DELAY_MS;

// ============================================================================
// Placeholder Texture
// ============================================================================

/**
 * Get or create the shared placeholder texture.
 * This texture is used when a card/unit texture fails to load.
 */
export function getPlaceholderTexture(): Texture {
  if (!placeholderTexture) {
    placeholderCanvas = document.createElement("canvas");
    placeholderCanvas.width = 200;
    placeholderCanvas.height = 300;
    const ctx = placeholderCanvas.getContext("2d");
    if (ctx) {
      // Dark background
      ctx.fillStyle = SURFACE_GROUND_PLACEHOLDER_HEX;
      ctx.fillRect(0, 0, 200, 300);
      // Border
      ctx.strokeStyle = "#333";
      ctx.lineWidth = 2;
      ctx.strokeRect(4, 4, 192, 292);
      // Loading text
      ctx.fillStyle = "#444";
      ctx.font = "14px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText("Loading...", 100, 150);
    }
    placeholderTexture = Texture.from(placeholderCanvas);
  }
  return placeholderTexture;
}

// ============================================================================
// Texture Loading - SpriteData Based (PixiFloatingHand/PixiPlayArea style)
// ============================================================================

/**
 * Create a texture from SpriteData (cardAtlas.ts format).
 * Shared helper used by card and unit texture loading.
 */
async function createTextureFromSpriteData(
  cacheKey: string,
  spriteData: SpriteData
): Promise<Texture> {
  // Check cache first
  const cached = textureCache.get(cacheKey);
  if (cached) return cached;

  // Check if already loading
  const existingPromise = loadingTextures.get(cacheKey);
  if (existingPromise) return existingPromise;

  const loadPromise = (async () => {
    try {
      const baseTexture = await Assets.load(spriteData.src);
      const x = spriteData.col * spriteData.spriteWidth;
      // Use rowHeight for Y position (important for even/odd layout sheets where row is physical)
      const y = spriteData.row * spriteData.rowHeight;
      const frame = new Rectangle(x, y, spriteData.spriteWidth, spriteData.spriteHeight);
      const subTexture = new Texture({
        source: baseTexture.source,
        frame,
      });
      textureCache.set(cacheKey, subTexture);
      loadingTextures.delete(cacheKey);
      return subTexture;
    } catch (error) {
      console.warn(`[pixiTextureLoader] Failed to load texture for ${cacheKey}:`, error);
      loadingTextures.delete(cacheKey);
      placeholderFallbackCount += 1;
      return getPlaceholderTexture();
    }
  })();

  loadingTextures.set(cacheKey, loadPromise);
  return loadPromise;
}

/**
 * Get a PixiJS texture for a card (spell, AA, basic/advanced action).
 * Uses cardAtlas.ts for sprite data lookup.
 */
export async function getCardTexture(cardId: CardId): Promise<Texture> {
  const cacheKey = `card:${cardId}`;

  // Check cache first
  const cached = textureCache.get(cacheKey);
  if (cached) return cached;

  const spriteData = getCardSpriteData(cardId);

  if (!spriteData) {
    console.warn(`[pixiTextureLoader] No sprite data for card: ${cardId}`);
    placeholderFallbackCount += 1;
    return getPlaceholderTexture();
  }

  return createTextureFromSpriteData(cacheKey, spriteData);
}

// ============================================================================
// Preloading
// ============================================================================

async function waitForBackgroundWarmingResume(generation: number): Promise<boolean> {
  while (generation === backgroundWarmingGeneration && backgroundWarmingSuspendCount > 0) {
    await new Promise<void>((resolve) => {
      backgroundWarmingResumeWaiters.push(resolve);
    });
  }
  return generation === backgroundWarmingGeneration;
}

function waitForDelay(ms: number): Promise<void> {
  if (ms <= 0) return Promise.resolve();
  return new Promise<void>((resolve) => {
    globalThis.setTimeout(resolve, ms);
  });
}

function waitForIdleSlot(): Promise<void> {
  return new Promise<void>((resolve) => {
    if (typeof window !== "undefined" && typeof window.requestIdleCallback === "function") {
      window.requestIdleCallback(() => resolve(), { timeout: BACKGROUND_WARM_IDLE_TIMEOUT_MS });
      return;
    }
    globalThis.setTimeout(resolve, BACKGROUND_WARM_FALLBACK_DELAY_MS);
  });
}

/**
 * Arm post-intro background sprite-sheet warming for this browser session.
 * Does NOT download sheets on the landing/setup/lobby screens; warming begins
 * politely (paced one sheet per idle slot) once the board intro finishes, and
 * is skipped entirely on software WebGL renderers or Save-Data connections.
 */
export function armBackgroundSpriteWarming(options?: BackgroundWarmingOptions): void {
  backgroundWarmingArmed = true;
  backgroundWarmInitialDelayMs =
    options?.initialDelayMs ?? DEFAULT_BACKGROUND_WARM_INITIAL_DELAY_MS;
  backgroundWarmInterSheetDelayMs =
    options?.interSheetDelayMs ?? DEFAULT_BACKGROUND_WARM_INTER_SHEET_DELAY_MS;
}

/**
 * Pause background sprite-sheet warming while high-priority work (such as a
 * board intro sequence) is running. Returns an idempotent disposer that resumes.
 */
export function suspendBackgroundSpriteWarming(): () => void {
  backgroundWarmingSuspendCount += 1;
  let released = false;
  return () => {
    if (released) return;
    released = true;
    backgroundWarmingSuspendCount = Math.max(0, backgroundWarmingSuspendCount - 1);
    if (backgroundWarmingSuspendCount === 0 && backgroundWarmingResumeWaiters.length > 0) {
      const waiters = backgroundWarmingResumeWaiters;
      backgroundWarmingResumeWaiters = [];
      for (const wake of waiters) {
        wake();
      }
    }
  };
}

/**
 * Signal that a live game's intro has completed and idle background warming
 * may run if armed by `main.tsx`.
 */
export function notifyIntroCompleteForSpriteWarming(): void {
  if (!backgroundWarmingArmed || backgroundWarmingStarted) return;
  if (shouldSkipSpeculativeAssetWarming()) return;
  backgroundWarmingStarted = true;
  const generation = backgroundWarmingGeneration;
  void warmSpriteSheetsPolitely(generation).catch((error) => {
    console.warn("Failed to warm sprite sheets:", error);
  });
}

async function warmSpriteSheetsPolitely(generation: number): Promise<void> {
  await loadAtlas();
  if (generation !== backgroundWarmingGeneration) return;

  if (!(await waitForBackgroundWarmingResume(generation))) return;
  await waitForDelay(backgroundWarmInitialDelayMs);
  if (generation !== backgroundWarmingGeneration) return;

  const sheetUrls = getBackgroundWarmSheetFiles().map(assetUrl);
  let loadedAny = false;
  for (const url of sheetUrls) {
    if (generation !== backgroundWarmingGeneration) return;
    if (Assets.cache.has(url)) continue;

    if (loadedAny) {
      await waitForDelay(backgroundWarmInterSheetDelayMs);
      if (generation !== backgroundWarmingGeneration) return;
    }

    if (!(await waitForBackgroundWarmingResume(generation))) return;
    await waitForIdleSlot();
    if (generation !== backgroundWarmingGeneration) return;
    if (backgroundWarmingSuspendCount > 0) {
      if (!(await waitForBackgroundWarmingResume(generation))) return;
    }
    if (Assets.cache.has(url)) continue;

    await Assets.load(url);
    loadedAny = true;
  }
}

// ============================================================================
// Cleanup / Disposal
// ============================================================================

/**
 * Reset the shared texture cache after all consumers have stopped using it.
 * PixiJS Assets retains ownership of the base textures for sprite sheets.
 */
export function disposeAllTextures(): void {
  // Dispose all cached sub-textures
  for (const texture of textureCache.values()) {
    // Don't destroy the texture source (base texture) as it's shared
    // Just destroy the sub-texture frame reference
    texture.destroy(false);
  }
  textureCache.clear();

  // Clear loading promises
  loadingTextures.clear();
  inFlightSheetLoads.clear();
  failedSheetLoads.clear();
  clearCroppedSpriteCache();
  disposeCircularTokenTextures();

  // Dispose placeholder texture and canvas
  if (placeholderTexture) {
    placeholderTexture.destroy(true); // true = destroy source too
    placeholderTexture = null;
  }
  if (placeholderCanvas) {
    // Remove canvas from memory
    placeholderCanvas.width = 0;
    placeholderCanvas.height = 0;
    placeholderCanvas = null;
  }
  placeholderFallbackCount = 0;
  backgroundWarmingArmed = false;
  backgroundWarmingStarted = false;
  backgroundWarmingGeneration += 1;
  backgroundWarmingSuspendCount = 0;
  backgroundWarmInitialDelayMs = DEFAULT_BACKGROUND_WARM_INITIAL_DELAY_MS;
  backgroundWarmInterSheetDelayMs = DEFAULT_BACKGROUND_WARM_INTER_SHEET_DELAY_MS;
  const waiters = backgroundWarmingResumeWaiters;
  backgroundWarmingResumeWaiters = [];
  for (const wake of waiters) {
    wake();
  }
}

/**
 * Count how many card/sprite loads fell back to the placeholder texture.
 */
export function getPlaceholderFallbackCount(): number {
  return placeholderFallbackCount;
}

/**
 * Dispose a specific texture by cache key.
 * Useful for selective cleanup without clearing the entire cache.
 */
export function disposeTexture(cacheKey: string): void {
  const texture = textureCache.get(cacheKey);
  if (texture) {
    texture.destroy(false);
    textureCache.delete(cacheKey);
  }
}

/**
 * Get the current cache size (for debugging/monitoring).
 */
export function getTextureCacheSize(): number {
  return textureCache.size;
}

/**
 * Return a warmed PixiJS sprite sheet's decoded drawable resource (ImageBitmap,
 * HTMLImageElement, HTMLCanvasElement, or OffscreenCanvas) without triggering a fetch or decode.
 */
export function getWarmedSheetSource(sheetUrl: string): CanvasImageSource | null {
  if (!Assets.cache.has(sheetUrl)) return null;
  const texture = Assets.cache.get<Texture>(sheetUrl);
  if (texture?.destroyed || texture?.source?.destroyed) return null;
  const resource = texture?.source?.resource as unknown;
  if (!resource || typeof resource !== "object") return null;

  if (typeof ImageBitmap !== "undefined" && resource instanceof ImageBitmap) {
    return resource.width > 0 && resource.height > 0 ? resource : null;
  }
  if (typeof HTMLImageElement !== "undefined" && resource instanceof HTMLImageElement) {
    return resource.complete && resource.naturalWidth > 0 && resource.naturalHeight > 0
      ? resource
      : null;
  }
  if (typeof HTMLCanvasElement !== "undefined" && resource instanceof HTMLCanvasElement) {
    return resource.width > 0 && resource.height > 0 ? resource : null;
  }
  if (typeof OffscreenCanvas !== "undefined" && resource instanceof OffscreenCanvas) {
    return resource.width > 0 && resource.height > 0 ? resource : null;
  }
  return null;
}

const inFlightSheetLoads = new Map<string, Promise<CanvasImageSource | null>>();
const failedSheetLoads = new Set<string>();

/**
 * Load and decode a sprite sheet on demand via PixiJS Assets so DOM components
 * (OfferView, HeroMat) can blit cropped canvases instead of forcing CSS
 * backgroundImage to decode multi-MB sheets on the main thread.
 */
export function loadWarmedSheetSource(sheetUrl: string): Promise<CanvasImageSource | null> {
  const existing = getWarmedSheetSource(sheetUrl);
  if (existing) return Promise.resolve(existing);
  if (failedSheetLoads.has(sheetUrl)) return Promise.resolve(null);

  const pending = inFlightSheetLoads.get(sheetUrl);
  if (pending) return pending;

  const promise = Assets.load(sheetUrl)
    .then(() => getWarmedSheetSource(sheetUrl))
    .catch(() => {
      failedSheetLoads.add(sheetUrl);
      return null;
    })
    .finally(() => {
      inFlightSheetLoads.delete(sheetUrl);
    });
  inFlightSheetLoads.set(sheetUrl, promise);
  return promise;
}

/**
 * Check if a texture is cached.
 */
export function isTextureCached(cacheKey: string): boolean {
  return textureCache.has(cacheKey);
}

// ============================================================================
// HMR Support
// ============================================================================

// Accept self-updates to prevent full page reloads
if (import.meta.hot) {
  import.meta.hot.accept();

  // Debug log for HMR acceptance
  console.log("[HMR] pixiTextureLoader module accepted update");
}
