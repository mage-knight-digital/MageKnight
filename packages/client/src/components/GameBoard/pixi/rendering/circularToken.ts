/**
 * Shared circular board token primitives used by enemy and Ancient Ruins renderers.
 */

import { Assets, Container, Graphics, Sprite, Text, TextStyle, Texture } from "pixi.js";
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
import { getCircularTokenTexture } from "../../../../utils/circularTokenTexture";

export const TOKEN_DROP_DURATION = 250;
const TOKEN_DROP_HEIGHT = 120;
export const TOKEN_BOUNCE_DURATION = 100;
export const ENEMY_LABEL_PREFIX = "enemy-";
export const RUINS_LABEL_PREFIX = "ruins-";
const UNREVEALED_GLYPH_LABEL = "token-unrevealed-glyph";

interface TokenAnimData {
  readonly container: Container;
  readonly position: PixelPosition;
  readonly tokenSize: number;
}

export interface CircularTokenSpec {
  readonly label: string;
  readonly imageUrl: string;
  /** Optional live URL getter re-checked right before commit (e.g. if a pending flip settled mid-batch). */
  readonly resolveLiveImageUrl?: () => string;
  /** Optional fallback image (e.g. token back) used when `imageUrl` fails to load. */
  readonly fallbackImageUrl?: string;
  readonly position: PixelPosition;
  readonly tokenSize: number;
  readonly shouldAnimate: boolean;
  /** Optional centered glyph overlaid on unrevealed token backs (e.g. `?`), removed on flip midpoint. */
  readonly unrevealedGlyph?: string;
}

interface StagedCircularToken {
  readonly spec: CircularTokenSpec;
  readonly loadedUrl: string;
  texture: Texture;
  readonly shouldAnimate: boolean;
}

interface RenderCircularTokenBatchOptions {
  readonly layers: WorldLayers;
  readonly labelPrefix: string;
  /** Keep this group stacked beneath children starting with this prefix (e.g. enemies below ruins). */
  readonly insertBeforePrefix?: string;
  readonly idPrefix: string;
  readonly logLabel: string;
  readonly specs: readonly CircularTokenSpec[];
  readonly playIntro: boolean;
  readonly animManager: AnimationManager | null;
  readonly particleManager: ParticleManager | null;
  readonly initialDelayMs: number;
  /** Optional causal gate: wait for this signal before scheduling drop intro delays. */
  readonly startIntroAfter?: Promise<void>;
  readonly onIntroComplete?: () => void;
  readonly isCancelled?: () => boolean;
  readonly isDropCancelled?: () => boolean;
}

export interface RenderCircularTokenBatchResult {
  /** False when cancelled or one or more primary textures failed to load. */
  readonly complete: boolean;
}

async function loadCachedTexture(url: string): Promise<Texture> {
  if (Assets.cache.has(url)) {
    return Assets.get(url);
  }
  return Assets.load(url);
}

/**
 * Create a circular token container with child order `[maskOrSlot, sprite, border]`.
 * Both drop and flip animations (and renderer lifecycle tests) rely on `children[1]`
 * being the token Sprite.
 *
 * When Canvas 2D circular pre-clipping is available (real browsers), uses a cached
 * pre-clipped circular texture and an invisible placeholder at `children[0]` so zero
 * WebGL stencil push/pop cycles run during map pan/hover.
 */
function createCircularTokenContainer(
  texture: Texture,
  label: string,
  position: PixelPosition,
  tokenSize: number,
  unrevealedGlyph?: string,
): Container {
  const circularTexture = getCircularTokenTexture(texture);
  const sprite = new Sprite(circularTexture ?? texture);
  sprite.anchor.set(0.5, 0.5);
  sprite.position.set(0, 0);
  sprite.width = tokenSize;
  sprite.height = tokenSize;

  const container = new Container();
  container.label = label;
  container.eventMode = "none";
  container.position.set(position.x, position.y);

  if (circularTexture) {
    const slot = new Container();
    slot.visible = false;
    slot.renderable = false;
    container.addChild(slot);
  } else {
    const mask = new Graphics();
    mask.circle(0, 0, tokenSize / 2);
    mask.fill({ color: 0xffffff });
    sprite.mask = mask;
    container.addChild(mask);
  }

  container.addChild(sprite);

  const border = new Graphics();
  border.circle(0, 0, tokenSize / 2);
  border.stroke({ color: 0x000000, width: 1, alpha: 0.5 });
  container.addChild(border);

  if (unrevealedGlyph) {
    const glyph = new Text({
      text: unrevealedGlyph,
      style: new TextStyle({
        fontSize: Math.max(24, Math.round(tokenSize * 0.4)),
        fontWeight: "bold",
        fill: 0xf5ecd8,
        stroke: { color: 0x0d111a, width: 4 },
      }),
    });
    glyph.label = UNREVEALED_GLYPH_LABEL;
    glyph.anchor.set(0.5, 0.5);
    glyph.position.set(0, 0);
    container.addChild(glyph);
  }

  return container;
}

interface TokenDropOptions {
  readonly idPrefix: string;
  readonly container: Container;
  readonly position: PixelPosition;
  readonly index: number;
  readonly tokenSize: number;
  readonly layers: WorldLayers;
  readonly animManager: AnimationManager;
  readonly particleManager: ParticleManager;
  readonly initialDelayMs: number;
  readonly onTokenDone?: () => void;
  readonly isCancelled?: () => boolean;
}

function animateTokenDrop({
  idPrefix,
  container,
  position,
  index,
  tokenSize,
  layers,
  animManager,
  particleManager,
  initialDelayMs,
  onTokenDone,
  isCancelled,
}: TokenDropOptions): void {
  const tokenRadius = tokenSize / 2;
  const jitter = (Math.random() - 0.5) * 80;
  const delay = Math.max(0, initialDelayMs + index * ENEMY_FLIP_STAGGER_MS + jitter);
  let settled = false;
  const finishOnce = () => {
    if (settled) return;
    settled = true;
    if (!isCancelled?.()) {
      onTokenDone?.();
    }
  };

  setTimeout(() => {
    if (isCancelled?.() || layers.particles.destroyed) {
      return;
    }
    if (container.destroyed || !container.parent) {
      // Individual token was removed/replaced by a mid-intro layer update while the
      // session is still live: settle its slot so downstream intro phases never hang.
      finishOnce();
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
        finishOnce();
      },
      onComplete: () => {
        shadow.destroy();
        if (container.destroyed || !container.parent) {
          finishOnce();
          return;
        }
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
          onCancel: finishOnce,
          onComplete: finishOnce,
        });
      },
    });
  }, delay);
}

interface TokenDropIntroOptions {
  readonly idPrefix: string;
  readonly tokens: readonly TokenAnimData[];
  readonly playIntro: boolean;
  readonly animManager: AnimationManager | null;
  readonly particleManager: ParticleManager | null;
  readonly layers: WorldLayers;
  readonly initialDelayMs: number;
  readonly startIntroAfter?: Promise<void>;
  readonly onIntroComplete?: () => void;
  readonly isDropCancelled?: () => boolean;
}

function playTokenDropIntro({
  idPrefix,
  tokens,
  playIntro,
  animManager,
  particleManager,
  layers,
  initialDelayMs,
  startIntroAfter,
  onIntroComplete,
  isDropCancelled,
}: TokenDropIntroOptions): void {
  const runDrops = () => {
    if (isDropCancelled?.()) return;
    if (playIntro && animManager && particleManager && tokens.length > 0) {
      let completedCount = 0;
      const onTokenDone = onIntroComplete
        ? () => {
            completedCount += 1;
            if (completedCount >= tokens.length) {
              onIntroComplete();
            }
          }
        : undefined;
      tokens.forEach(({ container, position, tokenSize }, index) => {
        animateTokenDrop({
          idPrefix,
          container,
          position,
          index,
          tokenSize,
          layers,
          animManager,
          particleManager,
          initialDelayMs,
          onTokenDone,
          isCancelled: isDropCancelled,
        });
      });
    } else if (playIntro && tokens.length === 0 && onIntroComplete) {
      if (initialDelayMs > 0) {
        setTimeout(() => {
          if (!isDropCancelled?.()) {
            onIntroComplete();
          }
        }, initialDelayMs);
      } else {
        onIntroComplete();
      }
    }
  };

  if (startIntroAfter) {
    void startIntroAfter.then(runDrops);
  } else {
    runDrops();
  }
}

/**
 * Shared staged renderer for circular board token groups (`enemy-*`, `ruins-*`) hosted on `layers.enemies`.
 * Stages all async texture loads (with optional fallback placeholders) before atomically replacing only
 * children matching `labelPrefix`, then plays optional drop-intro animations.
 */
export async function renderCircularTokenBatch({
  layers,
  labelPrefix,
  insertBeforePrefix,
  idPrefix,
  logLabel,
  specs,
  playIntro,
  animManager,
  particleManager,
  initialDelayMs,
  startIntroAfter,
  onIntroComplete,
  isCancelled,
  isDropCancelled,
}: RenderCircularTokenBatchOptions): Promise<RenderCircularTokenBatchResult> {
  if (isCancelled?.()) return { complete: false };

  const shouldAnimateIntro = Boolean(playIntro && animManager && particleManager);
  let complete = true;

  // Stage all token textures concurrently instead of sequentially.
  const loadedEntries = await Promise.all(
    specs.map(async (spec): Promise<StagedCircularToken | null> => {
      try {
        const texture = await loadCachedTexture(spec.imageUrl);
        return {
          spec,
          loadedUrl: spec.imageUrl,
          texture,
          shouldAnimate: shouldAnimateIntro && spec.shouldAnimate,
        };
      } catch (error) {
        complete = false;
        console.error(`Failed to load ${logLabel} texture: ${spec.imageUrl}`, error);
        if (spec.fallbackImageUrl && spec.fallbackImageUrl !== spec.imageUrl) {
          try {
            const fallbackTexture = await loadCachedTexture(spec.fallbackImageUrl);
            return {
              spec,
              loadedUrl: spec.fallbackImageUrl,
              texture: fallbackTexture,
              shouldAnimate: shouldAnimateIntro && spec.shouldAnimate,
            };
          } catch (fallbackError) {
            console.error(
              `Failed to load fallback ${logLabel} texture: ${spec.fallbackImageUrl}`,
              fallbackError
            );
          }
        }
        return null;
      }
    })
  );
  if (isCancelled?.()) return { complete: false };

  const staged = loadedEntries.filter((entry): entry is StagedCircularToken => entry !== null);

  // Re-check live image URLs right before swapping containers so a pending flip that
  // completed while another token in this batch was loading is not overwritten by a stale back.
  for (const entry of staged) {
    const liveUrl = entry.spec.resolveLiveImageUrl?.();
    if (!liveUrl || liveUrl === entry.loadedUrl) continue;
    try {
      const liveTexture = await loadCachedTexture(liveUrl);
      if (isCancelled?.()) return { complete: false };
      entry.texture = liveTexture;
    } catch (error) {
      complete = false;
      console.error(`Failed to load live ${logLabel} texture: ${liveUrl}`, error);
    }
  }

  if (isCancelled?.()) return { complete: false };

  // Atomically replace only children owned by this token group (`labelPrefix`).
  const toRemove: Container[] = [];
  for (const child of layers.enemies.children) {
    if (child.label?.startsWith(labelPrefix)) {
      toRemove.push(child as Container);
    }
  }
  for (const child of toRemove) {
    layers.enemies.removeChild(child);
    child.destroy({ children: true });
  }

  const firstFollowingIdx = insertBeforePrefix
    ? layers.enemies.children.findIndex((child) => child.label?.startsWith(insertBeforePrefix))
    : -1;
  let insertIndex = firstFollowingIdx >= 0 ? firstFollowingIdx : layers.enemies.children.length;

  const animatedTokens: TokenAnimData[] = [];
  for (const entry of staged) {
    const tokenContainer = createCircularTokenContainer(
      entry.texture,
      entry.spec.label,
      entry.spec.position,
      entry.spec.tokenSize,
      entry.spec.unrevealedGlyph,
    );

    if (entry.shouldAnimate) {
      tokenContainer.alpha = 0;
      tokenContainer.scale.set(0);
      animatedTokens.push({
        container: tokenContainer,
        position: entry.spec.position,
        tokenSize: entry.spec.tokenSize,
      });
    }

    layers.enemies.addChildAt(tokenContainer, insertIndex);
    insertIndex += 1;
  }

  playTokenDropIntro({
    idPrefix,
    tokens: animatedTokens,
    playIntro,
    animManager,
    particleManager,
    layers,
    initialDelayMs,
    startIntroAfter,
    onIntroComplete,
    isDropCancelled,
  });

  return { complete };
}

interface CircularTokenFlipTarget {
  readonly containerLabel: string;
  readonly revealedUrl: string;
  readonly position: PixelPosition;
  readonly tokenSize: number;
}

interface TokenFlipsOptions {
  readonly idPrefix: string;
  readonly logPrefix: string;
  readonly layers: WorldLayers;
  readonly targets: readonly CircularTokenFlipTarget[];
  readonly animManager: AnimationManager;
  readonly particleManager: ParticleManager;
  readonly initialDelayMs: number;
  readonly onComplete?: (allSucceeded: boolean) => void;
  readonly isCancelled?: () => boolean;
}

export async function animateTokenFlips({
  idPrefix,
  logPrefix,
  layers,
  targets,
  animManager,
  particleManager,
  initialDelayMs,
  onComplete,
  isCancelled,
}: TokenFlipsOptions): Promise<void> {
  if (targets.length === 0) {
    onComplete?.(true);
    return;
  }

  let completedCount = 0;
  let hadFailure = false;
  const totalToAnimate = targets.length;
  const markComplete = (succeeded: boolean) => {
    if (!succeeded) {
      hadFailure = true;
    }
    completedCount += 1;
    if (completedCount === totalToAnimate) {
      onComplete?.(!hadFailure);
    }
  };

  for (let i = 0; i < targets.length; i++) {
    const target = targets[i];
    if (!target) {
      markComplete(false);
      continue;
    }

    const container = layers.enemies.children.find(
      (child) => child.label === target.containerLabel
    ) as Container | undefined;

    if (!container) {
      console.warn(`[${logPrefix}] Could not find container: ${target.containerLabel}`);
      markComplete(false);
      continue;
    }

    const sprite = container.children[1] as Sprite | undefined;
    if (!sprite) {
      console.warn(`[${logPrefix}] No sprite in container: ${target.containerLabel}`);
      markComplete(false);
      continue;
    }

    const jitter = (Math.random() - 0.5) * 50;
    const delay = Math.max(0, initialDelayMs + i * ENEMY_FLIP_STAGGER_MS + jitter);

    setTimeout(async () => {
      if (isCancelled?.()) return;
      if (container.destroyed || sprite.destroyed) {
        markComplete(false);
        return;
      }

      try {
        const revealedTexture = await loadCachedTexture(target.revealedUrl);
        if (isCancelled?.()) return;
        if (container.destroyed || sprite.destroyed) {
          markComplete(false);
          return;
        }

        const mask = container.children[0] as Graphics | undefined;
        const border = container.children[2] as Graphics | undefined;

        const additionalScaleTargets: { scale: { x: number } }[] = [];
        if (mask) additionalScaleTargets.push(mask);
        if (border) additionalScaleTargets.push(border);

        let didSwapTexture = false;
        animateFlip(animManager, `${idPrefix}-flip-${i}`, container, {
          duration: ENEMY_FLIP_DURATION_MS,
          additionalScaleTargets,
          onMidpoint: () => {
            if (isCancelled?.() || container.destroyed || sprite.destroyed) return;
            const circularRevealed = sprite.mask ? null : getCircularTokenTexture(revealedTexture);
            sprite.texture = circularRevealed ?? revealedTexture;
            sprite.width = target.tokenSize;
            sprite.height = target.tokenSize;
            const unrevealedOverlay = container.children.find(
              (child) => child.label === UNREVEALED_GLYPH_LABEL,
            );
            if (unrevealedOverlay) {
              container.removeChild(unrevealedOverlay);
              unrevealedOverlay.destroy();
            }
            didSwapTexture = true;
          },
          onComplete: () => {
            if (isCancelled?.()) return;
            if (!container.destroyed && container.parent && !layers.particles.destroyed) {
              particleManager.miniDustBurst(layers.particles, target.position, target.tokenSize / 2);
            }
            markComplete(didSwapTexture && !container.destroyed);
          },
        });
      } catch (error) {
        console.error(`[${logPrefix}] Failed to load texture: ${target.revealedUrl}`, error);
        if (!isCancelled?.()) {
          markComplete(false);
        }
      }
    }, delay);
  }
}
