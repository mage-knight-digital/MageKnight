import type { Container } from "pixi.js";

/**
 * Centralized z-index constants for PixiJS overlay layer.
 *
 * Z-INDEX HIERARCHY (lower = behind, higher = in front):
 * ─────────────────────────────────────────────────────
 * -100  COMBAT_BACKGROUND    Landscape the fight stands in front of
 *    5  ENEMY_TOKENS         Enemy token circles
 *    6  ENEMY_CARDS          Interactive UI below enemy tokens
 *   50  SCREEN_EFFECTS       Flash/shake effects
 *   80  PLAY_AREA            Cards played this turn
 *  100  HAND                 Player's card hand
 * 1100  HAND_ACTIVE          Card on its way to the card stage
 * ─────────────────────────────────────────────────────
 *
 * RULES:
 * - Always import from here, never use magic numbers
 * - Leave gaps (10, 50, 100) for future layers
 * - Menus/modals use 1000+
 */
export const PIXI_Z_INDEX = {
  // Background layers
  COMBAT_BACKGROUND: -100,

  // Combat UI (10-99)
  ENEMY_TOKENS: 5,
  ENEMY_CARDS: 6,
  SCREEN_EFFECTS: 50,
  PLAY_AREA: 80,

  // Interactive layers (100-499)
  HAND: 100,

  // Modal overlays (1000+)
  HAND_ACTIVE: 1100,
} as const;

export type PixiZIndex = (typeof PIXI_Z_INDEX)[keyof typeof PIXI_Z_INDEX];

/**
 * Register a container on the overlay layer with proper z-index.
 * Handles sortChildren() call automatically.
 */
export function addToOverlayLayer(
  overlayLayer: Container,
  container: Container,
  zIndex: PixiZIndex
): void {
  container.zIndex = zIndex;
  overlayLayer.addChild(container);
  overlayLayer.sortChildren();
}

/**
 * Update a container's z-index and re-sort the overlay layer.
 * Use for dynamic state changes (selection, hover, etc.)
 */
export function setOverlayZIndex(
  overlayLayer: Container,
  container: Container,
  zIndex: PixiZIndex
): void {
  container.zIndex = zIndex;
  overlayLayer.sortChildren();
}
