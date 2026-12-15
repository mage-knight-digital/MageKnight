/**
 * Shared circular board token primitives used by enemy and Ancient Ruins renderers.
 */

import { Assets, Container, Graphics, Sprite, Texture } from "pixi.js";
import type { PixelPosition, WorldLayers } from "../types";
import type { AnimationManager } from "../animations";
import {
  animateFlip,
  Easing,
  ENEMY_FLIP_DURATION_MS,
  ENEMY_FLIP_STAGGER_MS,
} from "../animations";
import type { ParticleManager } from "../particles";
import { CircleShadow } from "../particles";

export const TOKEN_DROP_DURATION = 250;
const TOKEN_DROP_HEIGHT = 120;
export const TOKEN_BOUNCE_DURATION = 100;

export interface TokenAnimData {
  readonly container: Container;
  readonly position: PixelPosition;
}

export interface StagedCircularToken {
  readonly label: string;
  readonly texture: Texture;
  readonly position: PixelPosition;
  readonly shouldAnimate: boolean;
}

export async function loadCachedTexture(url: string): Promise<Texture> {
  if (Assets.cache.has(url)) {
    return Assets.get(url);
  }
  return Assets.load(url);
}

/**
 * Create a circular masked token container with child order `[mask, sprite, border]`.
 * Both drop and flip animations rely on this layout.
 */
export function createCircularTokenContainer(
  texture: Texture,
  label: string,
  position: PixelPosition,
  tokenSize: number
): Container {
  const sprite = new Sprite(texture);
  sprite.anchor.set(0.5, 0.5);
  sprite.position.set(0, 0);
  sprite.width = tokenSize;
  sprite.height = tokenSize;

  const mask = new Graphics();
  mask.circle(0, 0, tokenSize / 2);
  mask.fill({ color: 0xffffff });
  sprite.mask = mask;

  const container = new Container();
  container.label = label;
  container.eventMode = "none";
  container.position.set(position.x, position.y);
  container.addChild(mask);
  container.addChild(sprite);

  const border = new Graphics();
  border.circle(0, 0, tokenSize / 2);
  border.stroke({ color: 0x000000, width: 1, alpha: 0.5 });
  container.addChild(border);

  return container;
}

export interface TokenDropOptions {
  readonly idPrefix: string;
  readonly container: Container;
  readonly position: PixelPosition;
  readonly index: number;
  readonly isLast: boolean;
  readonly tokenSize: number;
  readonly layers: WorldLayers;
  readonly animManager: AnimationManager;
  readonly particleManager: ParticleManager;
  readonly initialDelayMs: number;
  readonly onIntroComplete?: () => void;
  readonly isCancelled?: () => boolean;
}

export function animateTokenDrop({
  idPrefix,
  container,
  position,
  index,
  isLast,
  tokenSize,
  layers,
  animManager,
  particleManager,
  initialDelayMs,
  onIntroComplete,
  isCancelled,
}: TokenDropOptions): void {
  const tokenRadius = tokenSize / 2;
  const jitter = (Math.random() - 0.5) * 80;
  const delay = Math.max(0, initialDelayMs + index * ENEMY_FLIP_STAGGER_MS + jitter);

  setTimeout(() => {
    if (isCancelled?.() || container.destroyed || !container.parent || layers.particles.destroyed) {
      return;
    }

    const shadow = new CircleShadow(layers.particles, position, tokenRadius);
    shadow.alpha = 0.08;
    shadow.scale = 2.5;

    const startY = position.y - TOKEN_DROP_HEIGHT;
    const startScale = 1.5;
    container.position.y = startY;
    container.scale.set(startScale);
    container.alpha = 0;

    animManager.animate(`${idPrefix}-drop-${index}`, container, {
      endY: position.y,
      endAlpha: 1,
      duration: TOKEN_DROP_DURATION,
      easing: Easing.easeInQuad,
      onUpdate: (progress) => {
        const currentScale = startScale - (startScale - 1) * progress;
        container.scale.set(currentScale);

        shadow.scale = 2.5 - 1.5 * progress;
        shadow.alpha = 0.08 + 0.27 * progress;
      },
      onCancel: () => {
        shadow.destroy();
      },
      onComplete: () => {
        shadow.destroy();
        if (container.destroyed || !container.parent) return;
        container.scale.set(1);

        if (!layers.particles.destroyed) {
          particleManager.miniDustBurst(layers.particles, position, tokenRadius);
        }

        animManager.animate(`${idPrefix}-bounce-${index}`, container, {
          endScale: 1,
          duration: TOKEN_BOUNCE_DURATION,
          easing: Easing.easeOutQuad,
          onUpdate: (p) => {
            const squash = p < 0.5 ? 1 + 0.08 * (p * 2) : 1 + 0.08 * (2 - p * 2);
            const stretch = p < 0.5 ? 1 - 0.06 * (p * 2) : 1 - 0.06 * (2 - p * 2);
            container.scale.set(squash, stretch);
          },
          onComplete: isLast
            ? () => {
                if (!isCancelled?.()) {
                  onIntroComplete?.();
                }
              }
            : undefined,
        });
      },
    });
  }, delay);
}

export interface TokenDropIntroOptions {
  readonly idPrefix: string;
  readonly tokens: readonly TokenAnimData[];
  readonly playIntro: boolean;
  readonly animManager: AnimationManager | null;
  readonly particleManager: ParticleManager | null;
  readonly tokenSize: number;
  readonly layers: WorldLayers;
  readonly initialDelayMs: number;
  readonly onIntroComplete?: () => void;
  readonly isDropCancelled?: () => boolean;
}

export function playTokenDropIntro({
  idPrefix,
  tokens,
  playIntro,
  animManager,
  particleManager,
  tokenSize,
  layers,
  initialDelayMs,
  onIntroComplete,
  isDropCancelled,
}: TokenDropIntroOptions): void {
  if (playIntro && animManager && particleManager && tokens.length > 0) {
    tokens.forEach(({ container, position }, index) => {
      animateTokenDrop({
        idPrefix,
        container,
        position,
        index,
        isLast: index === tokens.length - 1,
        tokenSize,
        layers,
        animManager,
        particleManager,
        initialDelayMs,
        onIntroComplete,
        isCancelled: isDropCancelled,
      });
    });
  } else if (playIntro && tokens.length === 0 && onIntroComplete) {
    setTimeout(() => {
      if (!isDropCancelled?.()) {
        onIntroComplete();
      }
    }, initialDelayMs);
  }
}

export interface CircularTokenFlipTarget {
  readonly containerLabel: string;
  readonly revealedUrl: string;
  readonly position: PixelPosition;
}

export interface TokenFlipsOptions {
  readonly idPrefix: string;
  readonly logPrefix: string;
  readonly tokenSize: number;
  readonly layers: WorldLayers;
  readonly targets: readonly CircularTokenFlipTarget[];
  readonly animManager: AnimationManager;
  readonly particleManager: ParticleManager;
  readonly initialDelayMs: number;
  readonly onComplete?: () => void;
  readonly isCancelled?: () => boolean;
}

export async function animateTokenFlips({
  idPrefix,
  logPrefix,
  tokenSize,
  layers,
  targets,
  animManager,
  particleManager,
  initialDelayMs,
  onComplete,
  isCancelled,
}: TokenFlipsOptions): Promise<void> {
  if (targets.length === 0) {
    onComplete?.();
    return;
  }

  let completedCount = 0;
  const totalToAnimate = targets.length;
  const markComplete = () => {
    completedCount += 1;
    if (completedCount === totalToAnimate) {
      onComplete?.();
    }
  };

  for (let i = 0; i < targets.length; i++) {
    const target = targets[i];
    if (!target) {
      markComplete();
      continue;
    }

    const container = layers.enemies.children.find(
      (child) => child.label === target.containerLabel
    ) as Container | undefined;

    if (!container) {
      console.warn(`[${logPrefix}] Could not find container: ${target.containerLabel}`);
      markComplete();
      continue;
    }

    const sprite = container.children[1] as Sprite | undefined;
    if (!sprite) {
      console.warn(`[${logPrefix}] No sprite in container: ${target.containerLabel}`);
      markComplete();
      continue;
    }

    const jitter = (Math.random() - 0.5) * 50;
    const delay = Math.max(0, initialDelayMs + i * ENEMY_FLIP_STAGGER_MS + jitter);

    setTimeout(async () => {
      if (isCancelled?.()) return;
      if (container.destroyed || sprite.destroyed) {
        markComplete();
        return;
      }

      try {
        const revealedTexture = await loadCachedTexture(target.revealedUrl);
        if (isCancelled?.()) return;
        if (container.destroyed || sprite.destroyed) {
          markComplete();
          return;
        }

        const mask = container.children[0] as Graphics | undefined;
        const border = container.children[2] as Graphics | undefined;

        const additionalScaleTargets: { scale: { x: number } }[] = [];
        if (mask) additionalScaleTargets.push(mask);
        if (border) additionalScaleTargets.push(border);

        animateFlip(animManager, `${idPrefix}-flip-${i}`, container, {
          duration: ENEMY_FLIP_DURATION_MS,
          additionalScaleTargets,
          onMidpoint: () => {
            if (isCancelled?.() || container.destroyed || sprite.destroyed) return;
            sprite.texture = revealedTexture;
            sprite.width = tokenSize;
            sprite.height = tokenSize;
          },
          onComplete: () => {
            if (isCancelled?.()) return;
            if (!container.destroyed && container.parent && !layers.particles.destroyed) {
              particleManager.miniDustBurst(layers.particles, target.position, tokenSize / 2);
            }
            markComplete();
          },
        });
      } catch (error) {
        console.error(`[${logPrefix}] Failed to load texture: ${target.revealedUrl}`, error);
        if (!isCancelled?.()) {
          markComplete();
        }
      }
    }, delay);
  }
}
