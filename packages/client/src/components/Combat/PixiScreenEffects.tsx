/**
 * PixiScreenEffects - edge-only combat feedback & true combat stage micro-shake:
 * - Crimson radial edge-vignette pulse on wounds (center 0–52% stays transparent so enemy art stays vivid).
 * - True combat stage micro-shake targeting strictly combat stage containers (battleground, enemy tokens, enemy cards)
 *   — never HAND or PLAY_AREA — and strictly zeroed to (0, 0) on complete/cancel/unmount.
 * - Subtle edge accent pulses for Block (cold-steel blue) and Combat Victory (warm antique gold).
 */

import { memo, useCallback, useEffect, useId, useRef } from "react";
import { Container, Graphics, Sprite, Texture } from "pixi.js";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { Easing } from "../GameBoard/pixi/animations";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { IMPACT_ELEMENT_SIEGE, type CombatImpactElement } from "./combatVfx";

export const EFFECT_DAMAGE = "damage" as const;
export const EFFECT_BLOCK = "block" as const;
export const EFFECT_ATTACK = "attack" as const;
export type CombatEffect = typeof EFFECT_DAMAGE | typeof EFFECT_BLOCK | typeof EFFECT_ATTACK;

const VIGNETTE_TEX_SIZE = 256;
const WOUND_VIGNETTE_DURATION_MS = 320;
const WOUND_VIGNETTE_ATTACK_MS = 45;
const WOUND_VIGNETTE_REDUCED_DURATION_MS = 220;
const BLOCK_PULSE_DURATION_MS = 180;
const VICTORY_PULSE_DURATION_MS = 460;

const BLOCK_RIM_COLOR = 0x8fc4ea;
const VICTORY_RIM_COLOR = 0xefc337;
const WOUND_FALLBACK_RIM_COLOR = 0x941c24;

let cachedCrimsonVignetteTexture: Texture | null = null;

/**
 * Lazily pre-bake ONE cached 256x256 radial crimson edge-vignette texture:
 * transparent center (0%–52%), soft crimson (76%), deep blood edge (100%).
 */
function getCrimsonVignetteTexture(): Texture | null {
  if (cachedCrimsonVignetteTexture && !cachedCrimsonVignetteTexture.destroyed) {
    return cachedCrimsonVignetteTexture;
  }
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = VIGNETTE_TEX_SIZE;
  canvas.height = VIGNETTE_TEX_SIZE;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  const half = VIGNETTE_TEX_SIZE / 2;
  const outer = Math.hypot(half, half);
  const grad = ctx.createRadialGradient(half, half, 0, half, half, outer);
  grad.addColorStop(0, "rgba(148, 28, 36, 0)");
  grad.addColorStop(0.52, "rgba(148, 28, 36, 0)");
  grad.addColorStop(0.76, "rgba(148, 28, 36, 0.35)");
  grad.addColorStop(1, "rgba(110, 14, 22, 0.72)");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, VIGNETTE_TEX_SIZE, VIGNETTE_TEX_SIZE);

  cachedCrimsonVignetteTexture = Texture.from(canvas, true);
  return cachedCrimsonVignetteTexture;
}

/** Dispose module-cached vignette texture (for tests & full teardown). */
export function disposeScreenEffectsTextures(): void {
  if (cachedCrimsonVignetteTexture && !cachedCrimsonVignetteTexture.destroyed) {
    cachedCrimsonVignetteTexture.destroy(true);
  }
  cachedCrimsonVignetteTexture = null;
}

function isCombatStageContainer(child: Container): boolean {
  const z = child.zIndex;
  return (
    z === PIXI_Z_INDEX.COMBAT_BACKGROUND ||
    z === PIXI_Z_INDEX.ENEMY_TOKENS ||
    z === PIXI_Z_INDEX.ENEMY_CARDS
  );
}

interface ShakeSpec {
  readonly amplitude: number;
  readonly durationMs: number;
  readonly horizontalOnly: boolean;
}

export function resolveCombatShakeSpec(params: {
  readonly activeEffect: CombatEffect | null;
  readonly impactElement?: CombatImpactElement;
  readonly defeatedCount?: number;
}): ShakeSpec | null {
  const { activeEffect, impactElement, defeatedCount = 0 } = params;
  if (activeEffect === EFFECT_DAMAGE) {
    return { amplitude: 6.0, durationMs: 240, horizontalOnly: false };
  }
  if (activeEffect === EFFECT_ATTACK) {
    if (impactElement === IMPACT_ELEMENT_SIEGE || defeatedCount > 1) {
      return { amplitude: 5.5, durationMs: 220, horizontalOnly: false };
    }
    return { amplitude: 4.5, durationMs: 190, horizontalOnly: false };
  }
  if (activeEffect === EFFECT_BLOCK) {
    return { amplitude: 2.5, durationMs: 140, horizontalOnly: true };
  }
  return null;
}

interface PixiScreenEffectsProps {
  /** Current active effect, or null if none */
  activeEffect: CombatEffect | null;
  /** Key to force re-trigger of the same effect type */
  effectKey: number;
  /** Dominant element of the resolving strike (drives Siege shake amplitude) */
  impactElement?: CombatImpactElement;
  /** Number of enemies defeated in this impact (multi-kill boosts shake tier) */
  defeatedCount?: number;
  /** True on the exact transition into combat victory (triggers antique-gold edge radiance) */
  justWonCombat?: boolean;
}

export const PixiScreenEffects = memo(function PixiScreenEffects({
  activeEffect,
  effectKey,
  impactElement,
  defeatedCount = 0,
  justWonCombat = false,
}: PixiScreenEffectsProps) {
  const uniqueId = useId();
  const shakeTargetsRef = useRef<Container[]>([]);

  const zeroStageShake = useCallback(() => {
    for (const target of shakeTargetsRef.current) {
      if (!target.destroyed) {
        target.position.set(0, 0);
      }
    }
    shakeTargetsRef.current = [];
  }, []);

  const { app, overlayLayer, rootContainerRef, animManagerRef, isDestroyedRef } = usePixiOverlay({
    label: `screen-effects-${uniqueId}`,
    zIndex: PIXI_Z_INDEX.SCREEN_EFFECTS,
    interactive: false,
    onTeardown: zeroStageShake,
  });

  useEffect(() => {
    if (
      (!activeEffect && !justWonCombat) ||
      !app ||
      !rootContainerRef.current ||
      !animManagerRef.current
    ) {
      return;
    }
    if (isDestroyedRef.current) return;

    const rootContainer = rootContainerRef.current;
    const animManager = animManagerRef.current;
    const reduced = prefersReducedMotion();
    const w = app.screen.width;
    const h = app.screen.height;

    // 1. Crimson radial edge-vignette pulse on Wound damage (never flat solid full-screen fill)
    if (activeEffect === EFFECT_DAMAGE) {
      const vignetteTex = getCrimsonVignetteTexture();
      let vignetteNode: Sprite | Graphics;
      if (vignetteTex) {
        const sprite = new Sprite(vignetteTex);
        sprite.width = w;
        sprite.height = h;
        sprite.label = "wound-edge-vignette";
        vignetteNode = sprite;
      } else {
        // Headless fallback: edge-only stroke (center stays 100% transparent)
        const rim = new Graphics();
        const edgeBand = Math.max(20, Math.round(Math.min(w, h) * 0.08));
        rim.rect(0, 0, w, h);
        rim.stroke({ color: WOUND_FALLBACK_RIM_COLOR, width: edgeBand, alpha: 0.72, alignment: 1 });
        rim.label = "wound-edge-vignette";
        vignetteNode = rim;
      }
      vignetteNode.alpha = 0;
      rootContainer.addChild(vignetteNode);

      const duration = reduced ? WOUND_VIGNETTE_REDUCED_DURATION_MS : WOUND_VIGNETTE_DURATION_MS;
      const peakAlpha = reduced ? 0.55 : 0.85;
      const attackFraction = reduced ? 0.2 : WOUND_VIGNETTE_ATTACK_MS / WOUND_VIGNETTE_DURATION_MS;
      const cleanupVignette = () => {
        if (!vignetteNode.destroyed) {
          vignetteNode.parent?.removeChild(vignetteNode);
          vignetteNode.destroy({ texture: false, textureSource: false });
        }
      };

      animManager.animate(`wound-vignette-${effectKey}`, vignetteNode, {
        duration,
        easing: Easing.linear,
        onUpdate: (progress) => {
          if (vignetteNode.destroyed) return;
          if (progress <= attackFraction) {
            vignetteNode.alpha = peakAlpha * (progress / Math.max(0.001, attackFraction));
          } else {
            const releaseT = (progress - attackFraction) / Math.max(0.001, 1 - attackFraction);
            vignetteNode.alpha = peakAlpha * Math.pow(1 - releaseT, 2.2);
          }
        },
        onComplete: cleanupVignette,
        onCancel: cleanupVignette,
      });
    }

    // 2. Subtle cold-steel blue edge rim whisper on Block (`180ms`, `12px` inset stroke)
    if (activeEffect === EFFECT_BLOCK) {
      const blockRim = new Graphics();
      blockRim.label = "block-edge-rim";
      blockRim.rect(0, 0, w, h);
      blockRim.stroke({ color: BLOCK_RIM_COLOR, width: 12, alpha: 1, alignment: 1 });
      blockRim.alpha = 0.24;
      rootContainer.addChild(blockRim);

      const cleanupBlockRim = () => {
        if (!blockRim.destroyed) {
          blockRim.parent?.removeChild(blockRim);
          blockRim.destroy();
        }
      };
      animManager.animate(`block-rim-${effectKey}`, blockRim, {
        endAlpha: 0,
        duration: BLOCK_PULSE_DURATION_MS,
        easing: Easing.easeOutQuad,
        onComplete: cleanupBlockRim,
        onCancel: cleanupBlockRim,
      });
    }

    // 3. Warm antique-gold edge radiance on Combat Victory (`460ms`, `16px` inset stroke)
    if (justWonCombat) {
      const victoryRim = new Graphics();
      victoryRim.label = "victory-edge-radiance";
      victoryRim.rect(0, 0, w, h);
      victoryRim.stroke({ color: VICTORY_RIM_COLOR, width: 16, alpha: 1, alignment: 1 });
      victoryRim.alpha = 0.32;
      rootContainer.addChild(victoryRim);

      const cleanupVictoryRim = () => {
        if (!victoryRim.destroyed) {
          victoryRim.parent?.removeChild(victoryRim);
          victoryRim.destroy();
        }
      };
      animManager.animate(`victory-rim-${effectKey}`, victoryRim, {
        endAlpha: 0,
        duration: VICTORY_PULSE_DURATION_MS,
        easing: Easing.easeOutQuad,
        onComplete: cleanupVictoryRim,
        onCancel: cleanupVictoryRim,
      });
    }

    // 4. True combat stage micro-shake (battleground + enemy tokens + enemy cards only; never HAND/PLAY_AREA)
    const shakeSpec = reduced
      ? null
      : resolveCombatShakeSpec({ activeEffect, impactElement, defeatedCount });
    if (shakeSpec && overlayLayer && !overlayLayer.destroyed) {
      animManager.cancel("combat-stage-shake");
      zeroStageShake();

      const targets = overlayLayer.children.filter(
        (child): child is Container => !child.destroyed && isCombatStageContainer(child),
      );
      if (targets.length > 0) {
        shakeTargetsRef.current = targets;
        const shakeDriver = new Container();
        shakeDriver.label = "combat-stage-shake-driver";
        shakeDriver.alpha = 0;
        rootContainer.addChild(shakeDriver);

        const cleanupShake = () => {
          zeroStageShake();
          if (!shakeDriver.destroyed) {
            shakeDriver.parent?.removeChild(shakeDriver);
            shakeDriver.destroy();
          }
        };

        animManager.animate("combat-stage-shake", shakeDriver, {
          duration: shakeSpec.durationMs,
          easing: Easing.linear,
          onUpdate: (t) => {
            const decay = Math.max(0, 1 - t);
            const offsetX =
              decay <= 0 ? 0 : shakeSpec.amplitude * Math.sin(t * 5.5 * Math.PI) * decay;
            const offsetY =
              shakeSpec.horizontalOnly || decay <= 0
                ? 0
                : shakeSpec.amplitude * 0.45 * Math.cos(t * 4.5 * Math.PI) * decay;
            for (const target of targets) {
              if (!target.destroyed) {
                target.position.set(offsetX, offsetY);
              }
            }
          },
          onComplete: cleanupShake,
          onCancel: cleanupShake,
        });
      }
    }
  }, [
    activeEffect,
    effectKey,
    impactElement,
    defeatedCount,
    justWonCombat,
    app,
    overlayLayer,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    zeroStageShake,
  ]);

  return null;
});
