/**
 * Tile Visual Effects
 *
 * Applies visual polish to tile sprites to help them blend
 * with the parchment background:
 * - Subtle drop shadow for depth
 * - Dark border/outline around tile edges
 * - Warm sepia tint to match parchment tones
 */

import { Graphics, Container, Sprite } from "pixi.js";
import type { PixelPosition } from "../types";
import { get7HexClusterVertices } from "../particles/outlineTracers";
import { rotatePoint } from "../hexMath";

/**
 * Create a static drop shadow for a tile
 * This shadow stays permanently beneath the tile
 */
export function createTileShadow(
  container: Container,
  center: PixelPosition,
  hexSize: number,
  options: {
    offsetX?: number;
    offsetY?: number;
    alpha?: number;
  } = {}
): Graphics {
  const {
    offsetX = 3,
    offsetY = 4,
    alpha = 0.12, // Very subtle
  } = options;

  const graphics = new Graphics();
  graphics.label = "tile-shadow";

  // Get hex cluster shape for shadow
  const vertices = get7HexClusterVertices(hexSize);

  // Rotate and draw shadow offset from center
  const shadowPoints = vertices.map((v) => {
    const r = rotatePoint(v.x, v.y);
    return { x: center.x + r.x + offsetX, y: center.y + r.y + offsetY };
  });

  graphics.poly(shadowPoints);
  graphics.fill({ color: 0x0a0804, alpha });

  container.addChild(graphics);
  return graphics;
}

/**
 * Create a 3D-style border around the tile with dark outer edge and subtle highlight
 * Gives tiles a raised/beveled look against the parchment
 */
export function createTileBorder(
  container: Container,
  center: PixelPosition,
  hexSize: number,
  options: {
    color?: number;
    alpha?: number;
    lineWidth?: number;
  } = {}
): Graphics {
  const {
    color = 0x1a1208,
    alpha = 0.7,
    lineWidth = 3,
  } = options;

  const graphics = new Graphics();
  graphics.label = "tile-border";

  // Get hex cluster shape for border
  const vertices = get7HexClusterVertices(hexSize);

  // Rotate and draw border at tile position
  const borderPoints = vertices.map((v) => {
    const r = rotatePoint(v.x, v.y);
    return { x: center.x + r.x, y: center.y + r.y };
  });

  // Outer dark edge (shadow side)
  graphics.poly(borderPoints);
  graphics.stroke({ color, alpha, width: lineWidth });

  // Inner highlight edge (light side) - slightly inset
  const highlightPoints = vertices.map((v) => {
    const r = rotatePoint(v.x * 0.98, v.y * 0.98);
    return { x: center.x + r.x, y: center.y + r.y };
  });
  graphics.poly(highlightPoints);
  graphics.stroke({ color: 0xd4c4a8, alpha: 0.25, width: 1.5 });

  container.addChild(graphics);
  return graphics;
}

/**
 * Compute a subtle warm multiplicative tint to help tiles blend with parchment.
 * Uses `sprite.tint` instead of a per-sprite `ColorMatrixFilter` so tiles stay
 * in PixiJS's standard sprite batch without allocating per-tile offscreen FBOs.
 */
export function computeWarmTintColor(intensity: number = 0.15): number {
  const clamped = Math.max(0, Math.min(1, intensity));
  const r = 0xff;
  const g = Math.round(0xff * (1 - clamped * 0.08));
  const b = Math.round(0xff * (1 - clamped * 0.2));
  return (r << 16) | (g << 8) | b;
}

/**
 * Apply all visual effects to a tile sprite
 */
export function applyTileEffects(
  sprite: Sprite,
  shadowContainer: Container,
  center: PixelPosition,
  hexSize: number,
  options: {
    enableShadow?: boolean;
    enableBorder?: boolean;
    enableWarmTint?: boolean;
    shadowAlpha?: number;
    borderAlpha?: number;
    tintIntensity?: number;
  } = {}
): { shadow?: Graphics; border?: Graphics; tint?: number } {
  const {
    enableShadow = true,
    enableBorder = true,
    enableWarmTint = true,
    shadowAlpha = 0.12,
    borderAlpha = 0.5,
    tintIntensity = 0.08,
  } = options;

  const result: { shadow?: Graphics; border?: Graphics; tint?: number } = {};

  // Add subtle drop shadow (rendered first, behind border)
  if (enableShadow) {
    result.shadow = createTileShadow(shadowContainer, center, hexSize, {
      alpha: shadowAlpha,
      offsetX: 3,
      offsetY: 5,
    });
  }

  // Add dark border around tile edge
  if (enableBorder) {
    result.border = createTileBorder(shadowContainer, center, hexSize, {
      alpha: borderAlpha,
      lineWidth: 1.5,
      color: 0x1a1208,
    });
  }

  // Apply warm parchment tint via batched sprite tint (no offscreen FBO pass)
  if (enableWarmTint) {
    result.tint = computeWarmTintColor(tintIntensity);
    sprite.tint = result.tint;
  }

  return result;
}
