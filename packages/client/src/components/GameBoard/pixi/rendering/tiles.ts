/**
 * Tile rendering for PixiJS hex grid
 *
 * Handles static tile rendering and theatrical intro animations:
 * - Drop shadow appearance
 * - Tile rising and falling with perspective
 * - Squash/stretch landing animation
 * - Dust burst particles on impact
 * - Screen shake effects
 */

import { Container, Sprite, Assets, Texture, Graphics } from "pixi.js";
import type { HexCoord } from "@mage-knight/shared";
import type { ClientGameState, TileId } from "../../../../rust";
import { getTileImageUrl } from "../../../../assets/assetPaths";
import { playSound } from "../../../../utils/audioManager";
import { prefersReducedMotion } from "../../../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../../../utils/webglCapabilities";
import { hexToPixel, MAP_ROTATION, rotatePoint } from "../hexMath";
import type { WorldLayers, PixelPosition } from "../types";
import { TILE_WIDTH, TILE_HEIGHT, HEX_SIZE } from "../types";
import type { AnimationManager } from "../animations";
import { Easing } from "../animations";
import type { ParticleManager } from "../particles";
import {
  DropShadow,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
  SCREEN_SHAKE_DURATION_MS,
  SCREEN_SHAKE_INTENSITY,
} from "../particles";
import { get7HexClusterVertices } from "../particles/outlineTracers";
import { applyTileEffects } from "./tileEffects";

/**
 * Data for a tile that needs intro animation
 */
interface TileAnimData {
  sprite: Sprite;
  targetScaleX: number;
  targetScaleY: number;
  position: PixelPosition;
  tileId: string;
}

export const MAX_SCREEN_SHAKE_DURATION_MS = 220;
const TILE_BOUNCE_DURATION_MS = 200;

interface ActiveScreenShake {
  rafId: number;
  originalX: number;
  originalY: number;
}

const activeScreenShakes = new WeakMap<Container, ActiveScreenShake>();

/** Cancel any active screen shake on `world` and restore its exact pre-shake origin. */
export function cancelScreenShake(world: Container): void {
  const existing = activeScreenShakes.get(world);
  if (!existing) return;
  activeScreenShakes.delete(world);
  if (typeof cancelAnimationFrame === "function") {
    cancelAnimationFrame(existing.rafId);
  }
  if (!world.destroyed) {
    world.position.set(existing.originalX, existing.originalY);
  }
}

/**
 * Apply screen shake effect to world container.
 * - Immediately returns under `prefers-reduced-motion: reduce`.
 * - Scales intensity 0.5x on software WebGL (SwiftShader) and caps duration <= 220ms.
 * - Cancels any in-flight shake and restores exact origin before starting so `world.position` never drifts.
 */
export function applyScreenShake(
  world: Container,
  intensity: number,
  duration: number
): void {
  cancelScreenShake(world);
  if (world.destroyed || prefersReducedMotion()) return;
  if (typeof requestAnimationFrame !== "function") return;

  const effectiveIntensity = isSoftwareWebGLRenderer() ? intensity * 0.5 : intensity;
  const effectiveDuration = Math.min(Math.max(0, duration), MAX_SCREEN_SHAKE_DURATION_MS);
  if (effectiveIntensity <= 0 || effectiveDuration <= 0) return;

  const originalX = world.position.x;
  const originalY = world.position.y;
  const startTime = performance.now();
  const state: ActiveScreenShake = { rafId: 0, originalX, originalY };
  activeScreenShakes.set(world, state);

  const shake = () => {
    if (activeScreenShakes.get(world) !== state) return;
    if (world.destroyed) {
      activeScreenShakes.delete(world);
      return;
    }
    const elapsed = performance.now() - startTime;
    if (elapsed >= effectiveDuration) {
      activeScreenShakes.delete(world);
      world.position.set(originalX, originalY);
      return;
    }

    const progress = elapsed / effectiveDuration;
    const currentIntensity = effectiveIntensity * (1 - progress); // Decay over time
    const offsetX = (Math.random() - 0.5) * 2 * currentIntensity;
    const offsetY = (Math.random() - 0.5) * 2 * currentIntensity;

    world.position.set(originalX + offsetX, originalY + offsetY);
    state.rafId = requestAnimationFrame(shake);
  };

  state.rafId = requestAnimationFrame(shake);
}

/**
 * Render static tile outlines for tiles that will be animated in.
 * These outlines fade in with the board before the tracer animation starts.
 * Returns a container with all the outlines that can be removed later.
 */
export function renderStaticTileOutlines(
  container: Container,
  tiles: ClientGameState["map"]["tiles"],
  alpha: number = 0.3,
  color: number = 0x88ccff
): Container {
  const outlinesContainer = new Container();
  outlinesContainer.label = "static-tile-outlines";

  // Get the cluster vertices (same as TileOutlineTracer uses)
  const rawVertices = get7HexClusterVertices(HEX_SIZE);
  const vertices = rawVertices.map(v => rotatePoint(v.x, v.y));

  if (vertices.length === 0) {
    container.addChild(outlinesContainer);
    return outlinesContainer;
  }

  for (const tile of tiles) {
    const position = hexToPixel(tile.centerCoord);
    const graphics = new Graphics();

    // Draw the complete outline
    const firstVertex = vertices[0];
    if (!firstVertex) continue;

    graphics.moveTo(
      position.x + firstVertex.x,
      position.y + firstVertex.y
    );
    for (let i = 1; i < vertices.length; i++) {
      const vertex = vertices[i];
      if (!vertex) continue;
      graphics.lineTo(
        position.x + vertex.x,
        position.y + vertex.y
      );
    }
    graphics.closePath();
    graphics.stroke({ width: 2, color, alpha });

    outlinesContainer.addChild(graphics);
  }

  container.addChild(outlinesContainer);
  return outlinesContainer;
}

/**
 * Animate a single tile's intro sequence
 */
function animateTileIntro(
  data: TileAnimData,
  index: number,
  isLast: boolean,
  layers: WorldLayers,
  world: Container,
  animManager: AnimationManager,
  particleManager: ParticleManager,
  onIntroComplete?: () => void,
  isDropCancelled?: () => boolean
): void {
  const { sprite, targetScaleX, targetScaleY, position, tileId } = data;
  const TILE_STAGGER = 200;
  const delay = index * TILE_STAGGER;
  let introSettled = false;
  const notifyLastIntroComplete = () => {
    if (!isLast || !onIntroComplete || introSettled) return;
    introSettled = true;
    if (!isDropCancelled?.()) {
      onIntroComplete();
    }
  };

  setTimeout(() => {
    if (isDropCancelled?.() || layers.particles.destroyed || layers.shadows.destroyed) {
      return;
    }
    if (sprite.destroyed || !sprite.parent) {
      notifyLastIntroComplete();
      return;
    }

    // Tile drops from above
    const shadow = new DropShadow(layers.particles, position, HEX_SIZE);
    shadow.alpha = 0;
    shadow.scale = 1.5;

    // Start high above and larger (perspective effect)
    const startY = position.y - 150;
    const startScale = 1.5;
    sprite.position.y = startY;
    sprite.scale.set(targetScaleX * startScale, targetScaleY * startScale);
    sprite.alpha = 0;

    // Single continuous drop with easeInQuad (accelerating fall)
    const totalDropTime = TILE_RISE_DURATION_MS + TILE_SLAM_DURATION_MS;

    animManager.animate(`tile-drop-${tileId}`, sprite, {
      endY: position.y,
      endAlpha: 1,
      duration: totalDropTime,
      easing: Easing.easeInQuad,
      onUpdate: (progress) => {
        // Scale down as tile falls (perspective)
        const currentScale = startScale - (startScale - 1) * progress;
        sprite.scale.x = targetScaleX * currentScale;
        sprite.scale.y = targetScaleY * currentScale;

        // Shadow shrinks from big to exactly tile size
        shadow.scale = 1.5 - 0.5 * progress;
        shadow.alpha = 0.3;

        // Squash in the final 10% of the drop
        if (progress > 0.9) {
          const squashProgress = (progress - 0.9) / 0.1;
          sprite.scale.x = targetScaleX * (1 + 0.12 * squashProgress);
          sprite.scale.y = targetScaleY * (1 - 0.08 * squashProgress);
        }
      },
      onCancel: () => {
        shadow.destroy();
        notifyLastIntroComplete();
      },
      onComplete: () => {
        // Tile has landed - destroy shadow, start bounce
        shadow.destroy();
        if (isDropCancelled?.()) return;
        if (sprite.destroyed || !sprite.parent) {
          notifyLastIntroComplete();
          return;
        }
        sprite.scale.x = targetScaleX * 1.12;
        sprite.scale.y = targetScaleY * 0.92;

        // Apply tile effects now that tile is visible
        if (!layers.shadows.destroyed) {
          applyTileEffects(sprite, layers.shadows, position, HEX_SIZE, {
            enableShadow: true,
            enableBorder: true,
            enableWarmTint: true,
            shadowAlpha: 0.1,
            borderAlpha: 0.45,
            tintIntensity: 0.06,
          });

          // Dust puff on impact (skipped under reduced motion)
          if (!prefersReducedMotion()) {
            particleManager.dustBurst(layers.shadows, position);
          }
        }

        playSound("tileReveal");

        // Screen shake (only for first few tiles)
        if (index < 3 && !world.destroyed) {
          applyScreenShake(world, SCREEN_SHAKE_INTENSITY, SCREEN_SHAKE_DURATION_MS);
        }

        // Bounce-back animation via AnimationManager so slow frames stay on
        // wall-clock schedule and intro completion notifies right after the
        // bounce settles (or on removal/cancellation).
        const bounceId = `tile-bounce-${tileId}`;
        animManager.animate(bounceId, sprite, {
          duration: TILE_BOUNCE_DURATION_MS,
          easing: Easing.easeOutCubic,
          onUpdate: (ease) => {
            if (!sprite.parent) {
              animManager.cancel(bounceId);
              return;
            }
            sprite.scale.x = targetScaleX * (1.12 - 0.12 * ease);
            sprite.scale.y = targetScaleY * (0.92 + 0.08 * ease);
          },
          onCancel: () => {
            notifyLastIntroComplete();
          },
          onComplete: () => {
            if (!sprite.destroyed) {
              sprite.scale.set(targetScaleX, targetScaleY);
              sprite.position.set(position.x, position.y);
            }
            notifyLastIntroComplete();
          },
        });
      },
    });
  }, delay);
}

/**
 * Animate tile reveal during exploration
 *
 * Similar to intro animation with callback for sequencing enemies after tile lands.
 */
function animateTileReveal(
  data: TileAnimData,
  index: number,
  layers: WorldLayers,
  world: Container,
  animManager: AnimationManager,
  particleManager: ParticleManager,
  onTileRevealed?: () => void
): void {
  const { sprite, targetScaleX, targetScaleY, position, tileId } = data;
  let revealSettled = false;
  const notifyRevealed = () => {
    if (revealSettled) return;
    revealSettled = true;
    onTileRevealed?.();
  };

  // Reduced-motion path: place tile immediately with effects & audio, zero drop/shake/dust.
  if (prefersReducedMotion()) {
    if (!sprite.destroyed && sprite.parent) {
      sprite.position.set(position.x, position.y);
      sprite.scale.set(targetScaleX, targetScaleY);
      sprite.alpha = 1;
      if (!layers.shadows.destroyed) {
        applyTileEffects(sprite, layers.shadows, position, HEX_SIZE, {
          enableShadow: true,
          enableBorder: true,
          enableWarmTint: true,
          shadowAlpha: 0.1,
          borderAlpha: 0.45,
          tintIntensity: 0.06,
        });
      }
      playSound("tileReveal");
    }
    notifyRevealed();
    return;
  }

  const TILE_STAGGER = 200;
  const delay = index * TILE_STAGGER;

  setTimeout(() => {
    if (layers.particles.destroyed || layers.shadows.destroyed || sprite.destroyed || !sprite.parent) {
      notifyRevealed();
      return;
    }

    // Tile drops from above
    const shadow = new DropShadow(layers.particles, position, HEX_SIZE);
    shadow.alpha = 0;
    shadow.scale = 1.5;

    const startY = position.y - 150;
    const startScale = 1.5;
    sprite.position.y = startY;
    sprite.scale.set(targetScaleX * startScale, targetScaleY * startScale);
    sprite.alpha = 0;

    const totalDropTime = TILE_RISE_DURATION_MS + TILE_SLAM_DURATION_MS;

    animManager.animate(`tile-reveal-${tileId}`, sprite, {
      endY: position.y,
      endAlpha: 1,
      duration: totalDropTime,
      easing: Easing.easeInQuad,
      onUpdate: (progress) => {
        const currentScale = startScale - (startScale - 1) * progress;
        sprite.scale.x = targetScaleX * currentScale;
        sprite.scale.y = targetScaleY * currentScale;

        shadow.scale = 1.5 - 0.5 * progress;
        shadow.alpha = 0.3;

        if (progress > 0.9) {
          const squashProgress = (progress - 0.9) / 0.1;
          sprite.scale.x = targetScaleX * (1 + 0.12 * squashProgress);
          sprite.scale.y = targetScaleY * (1 - 0.08 * squashProgress);
        }
      },
      onCancel: () => {
        shadow.destroy();
        if (!sprite.destroyed) {
          sprite.scale.set(targetScaleX, targetScaleY);
          sprite.position.set(position.x, position.y);
          sprite.alpha = 1;
        }
        notifyRevealed();
      },
      onComplete: () => {
        shadow.destroy();
        if (sprite.destroyed || !sprite.parent) {
          notifyRevealed();
          return;
        }
        sprite.scale.x = targetScaleX * 1.12;
        sprite.scale.y = targetScaleY * 0.92;

        // Apply tile effects now that tile is visible
        if (!layers.shadows.destroyed) {
          applyTileEffects(sprite, layers.shadows, position, HEX_SIZE, {
            enableShadow: true,
            enableBorder: true,
            enableWarmTint: true,
            shadowAlpha: 0.1,
            borderAlpha: 0.45,
            tintIntensity: 0.06,
          });

          if (!prefersReducedMotion()) {
            particleManager.dustBurst(layers.shadows, position);
          }
        }

        playSound("tileReveal");

        // Wall-clock bounce-back via AnimationManager (zero frame-rate drift).
        const bounceId = `tile-bounce-${tileId}`;
        animManager.animate(bounceId, sprite, {
          duration: TILE_BOUNCE_DURATION_MS,
          easing: Easing.easeOutCubic,
          onUpdate: (ease) => {
            if (!sprite.parent) {
              animManager.cancel(bounceId);
              return;
            }
            sprite.scale.x = targetScaleX * (1.12 - 0.12 * ease);
            sprite.scale.y = targetScaleY * (0.92 + 0.08 * ease);
          },
          onCancel: () => {
            if (!sprite.destroyed) {
              sprite.scale.set(targetScaleX, targetScaleY);
              sprite.position.set(position.x, position.y);
            }
            notifyRevealed();
          },
          onComplete: () => {
            if (!sprite.destroyed) {
              sprite.scale.set(targetScaleX, targetScaleY);
              sprite.position.set(position.x, position.y);
            }
            notifyRevealed();
          },
        });

        if (!world.destroyed) {
          applyScreenShake(world, SCREEN_SHAKE_INTENSITY, SCREEN_SHAKE_DURATION_MS);
        }
      },
    });
  }, delay);
}

/**
 * Result from renderTiles indicating which tiles are being revealed
 */
export interface RenderTilesResult {
  /** Tile IDs that are being revealed with animation */
  revealingTileIds: string[];
  /** Center coords of tiles being revealed */
  revealingTileCoords: HexCoord[];
}

/**
 * Render all tiles with optional theatrical intro sequence
 *
 * @param layers - World layer containers
 * @param tiles - Tile data from game state
 * @param animManager - Animation manager (null to skip animations)
 * @param particleManager - Particle manager (null to skip particles)
 * @param world - World container for screen shake
 * @param playIntro - Whether to play intro animation
 * @param knownTileIds - Set of already-known tile IDs (mutated to track new tiles)
 * @param onIntroComplete - Callback when intro animation finishes
 * @param onRevealComplete - Callback when exploration reveal animation finishes (tiles landed)
 */
export async function renderTiles(
  layers: WorldLayers,
  tiles: ClientGameState["map"]["tiles"],
  animManager: AnimationManager | null,
  particleManager: ParticleManager | null,
  world: Container | null,
  playIntro: boolean,
  knownTileIds: Set<string>,
  onIntroComplete?: () => void,
  onRevealComplete?: () => void,
  isDropCancelled?: () => boolean
): Promise<RenderTilesResult> {
  layers.tiles.removeChildren();
  layers.shadows.removeChildren();

  // Only render tiles that are revealed (have a tileId)
  // Unrevealed tiles don't send tileId to prevent map hacking
  const revealedTiles = tiles.filter((tile): tile is typeof tile & { tileId: TileId } =>
    tile.tileId != null
  );

  // Preload all tile textures in parallel to avoid sequential loading blocking frames
  const textureUrls = revealedTiles.map(tile => getTileImageUrl(tile.tileId));
  await Assets.load(textureUrls);

  const introTiles: TileAnimData[] = [];
  const revealTiles: TileAnimData[] = [];
  const revealingTileIds: string[] = [];
  const revealingTileCoords: HexCoord[] = [];

  for (const tile of revealedTiles) {
    const position = hexToPixel(tile.centerCoord);
    const imageUrl = getTileImageUrl(tile.tileId);
    const isNewTile = !knownTileIds.has(tile.tileId);

    try {
      // Texture is already cached from parallel preload above
      const texture = Assets.get<Texture>(imageUrl);
      const sprite = new Sprite(texture);

      const rotSteps = tile.rotation % 6;

      sprite.anchor.set(0.5, 0.5);
      sprite.position.set(position.x, position.y);
      // Set width/height before rotation so targetScaleX/Y capture unrotated axis scales.
      sprite.width = TILE_WIDTH;
      sprite.height = TILE_HEIGHT;
      sprite.rotation = MAP_ROTATION + rotSteps * (Math.PI / 3); // Rotate to match map orientation
      sprite.label = `tile-${tile.tileId}`;

      const targetScaleX = sprite.scale.x;
      const targetScaleY = sprite.scale.y;

      if (playIntro && animManager && particleManager) {
        // During intro, DON'T apply tile effects yet - they would be visible
        // before the tile drops. Effects will be applied when tile lands.
        sprite.alpha = 0;
        sprite.scale.set(targetScaleX * 0.8, targetScaleY * 0.8);
        introTiles.push({ sprite, targetScaleX, targetScaleY, position, tileId: tile.tileId });
      } else if (isNewTile && animManager && particleManager && !playIntro) {
        // Exploration reveal - don't apply effects yet, apply when tile lands
        sprite.alpha = 0;
        sprite.scale.set(targetScaleX * 0.8, targetScaleY * 0.8);
        revealTiles.push({ sprite, targetScaleX, targetScaleY, position, tileId: tile.tileId });
        revealingTileIds.push(tile.tileId);
        revealingTileCoords.push(tile.centerCoord);
      } else {
        // Not intro/reveal - apply effects immediately (tile already visible)
        applyTileEffects(sprite, layers.shadows, position, HEX_SIZE, {
          enableShadow: true,
          enableBorder: true,
          enableWarmTint: true,
          shadowAlpha: 0.1,
          borderAlpha: 0.45,
          tintIntensity: 0.06,
        });
      }

      knownTileIds.add(tile.tileId);
      layers.tiles.addChild(sprite);
    } catch (error) {
      console.error(`Failed to load tile texture: ${imageUrl}`, error);
    }
  }

  // Play intro animations
  if (playIntro && animManager && particleManager && world && introTiles.length > 0) {
    introTiles.forEach((data, index) => {
      const isLast = index === introTiles.length - 1;
      animateTileIntro(
        data,
        index,
        isLast,
        layers,
        world,
        animManager,
        particleManager,
        onIntroComplete,
        isDropCancelled
      );
    });
  } else if (playIntro && introTiles.length === 0 && onIntroComplete) {
    if (!isDropCancelled?.()) {
      onIntroComplete();
    }
  }

  // Play exploration reveal animations
  if (!playIntro && animManager && particleManager && world && revealTiles.length > 0) {
    let completedCount = 0;
    revealTiles.forEach((data, index) => {
      animateTileReveal(data, index, layers, world, animManager, particleManager, () => {
        completedCount++;
        // Call onRevealComplete when all tiles have landed
        if (completedCount === revealTiles.length && onRevealComplete) {
          onRevealComplete();
        }
      });
    });
    console.log("[renderTiles] Animating", revealTiles.length, "new tile(s) with reveal effect");
  }

  return { revealingTileIds, revealingTileCoords };
}
