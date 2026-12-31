/**
 * PixiCombatOverlay - the ground a fight happens on.
 *
 * Covers the map with the painterly twilight battlefield vignette while the
 * enemies, the hand and the played cards stay crisp and un-tinted above it.
 */

import { memo, useEffect, useRef, useState } from "react";
import { Assets, Sprite, Texture } from "pixi.js";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT, type TimeOfDay } from "@mage-knight/shared";
import { UI_ART } from "../../assets/ui";
import { useGame } from "../../hooks/useGame";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { useViewport } from "../../hooks/useViewport";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { getDrawableImageSize } from "../../utils/warmedSpriteCanvas";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import type { Viewport } from "../CardInteraction/cardStageGeometry";
import { Easing } from "../GameBoard/pixi/animations";
import { COMBAT_BG_FADE_DELAY_MS, COMBAT_BG_FADE_MS } from "./combatTransitions";

const TIME_OF_DAY_ATTR = "data-time-of-day";

function readDomIsNight(): boolean {
  if (typeof document === "undefined") return false;
  return document.documentElement.getAttribute(TIME_OF_DAY_ATTR) === TIME_OF_DAY_NIGHT;
}

/** The table colour the battleground fades into, as "r g b". */
const BATTLEGROUND_SHADES: Record<TimeOfDay, string> = {
  [TIME_OF_DAY_DAY]: "22 28 40",
  [TIME_OF_DAY_NIGHT]: "12 16 32",
};

const BATTLEGROUND_TINTS: Record<TimeOfDay, number> = {
  [TIME_OF_DAY_DAY]: 0xffffff,
  [TIME_OF_DAY_NIGHT]: 0x99a9d4,
};

/** Light where the enemies stand, deep under the phase track and behind the hand. */
const SHADE_STOPS: readonly (readonly [at: number, alpha: number])[] = [
  [0, 0.42],
  [0.28, 0.16],
  [0.54, 0.34],
  [0.8, 0.78],
  [1, 0.92],
];

const FADE_IN_MS = COMBAT_BG_FADE_MS;
const FADE_IN_DELAY_MS = COMBAT_BG_FADE_DELAY_MS;
const FADE_IN_SW_MS = 200;
const UNFURL_INITIAL_SCALE = 1.14;

function createSolidBackdrop(viewport: Viewport, shade: string): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = Math.max(Math.round(viewport.height), 1);
  const context = canvas.getContext("2d");
  if (!context) return Texture.EMPTY;
  context.fillStyle = `rgb(${shade})`;
  context.fillRect(0, 0, canvas.width, canvas.height);
  return Texture.from(canvas, true);
}

function createShade(viewport: Viewport, shade: string): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 1;
  canvas.height = Math.max(Math.round(viewport.height), 1);
  const context = canvas.getContext("2d");
  if (!context) return Texture.EMPTY;
  const gradient = context.createLinearGradient(0, 0, 0, canvas.height);
  for (const [at, alpha] of SHADE_STOPS) gradient.addColorStop(at, `rgb(${shade} / ${alpha})`);
  context.fillStyle = gradient;
  context.fillRect(0, 0, canvas.width, canvas.height);
  return Texture.from(canvas, true);
}

/**
 * Pre-composite the 16:9 battlefield vignette, Day/Night tint, and vertical shade
 * gradient into ONE opaque full-screen texture so combat frames draw 1 backdrop
 * quad instead of 2 full-screen alpha-blended passes (halving SwiftShader fill cost).
 */
function createCompositedBattleground(
  vignette: Texture,
  viewport: Viewport,
  timeOfDay: TimeOfDay,
  shade: string,
  rendererResolution: number,
): Texture | null {
  const info = getDrawableImageSize(vignette.source?.resource);
  if (!info || typeof document === "undefined") return null;
  const width = Math.max(1, Math.round(viewport.width));
  const height = Math.max(1, Math.round(viewport.height));
  const dpr = isSoftwareWebGLRenderer() ? 1 : Math.max(1, Math.min(rendererResolution || 1, 2));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width * dpr));
  canvas.height = Math.max(1, Math.round(height * dpr));
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    canvas.width = 0;
    canvas.height = 0;
    return null;
  }
  ctx.scale(dpr, dpr);

  const scale = Math.max(width / info.width, height / info.height);
  const drawW = info.width * scale;
  const drawH = info.height * scale;
  const drawX = (width - drawW) * 0.5;
  const drawY = (height - drawH) * 0.55;

  ctx.fillStyle = `rgb(${shade})`;
  ctx.fillRect(0, 0, width, height);
  ctx.drawImage(info.drawable, drawX, drawY, drawW, drawH);

  if (timeOfDay === TIME_OF_DAY_NIGHT) {
    ctx.save();
    ctx.globalCompositeOperation = "multiply";
    ctx.fillStyle = "rgb(153 169 212)";
    ctx.fillRect(0, 0, width, height);
    ctx.restore();
  }

  const gradient = ctx.createLinearGradient(0, 0, 0, height);
  for (const [at, alpha] of SHADE_STOPS) gradient.addColorStop(at, `rgb(${shade} / ${alpha})`);
  ctx.fillStyle = gradient;
  ctx.fillRect(0, 0, width, height);

  return Texture.from(canvas, true);
}

/** Scale and center the 16:9 vignette to cover the viewport without distortion. */
function fitCover(sprite: Sprite, texture: Texture, viewport: Viewport): void {
  const texW = Math.max(1, texture.width);
  const texH = Math.max(1, texture.height);
  const scale = Math.max(viewport.width / texW, viewport.height / texH);
  sprite.width = texW * scale;
  sprite.height = texH * scale;
  sprite.position.set(
    (viewport.width - sprite.width) * 0.5,
    (viewport.height - sprite.height) * 0.55
  );
}

export interface PixiCombatOverlayProps {
  readonly skipEntryDelay?: boolean;
}

export const PixiCombatOverlay = memo(function PixiCombatOverlay({
  skipEntryDelay = false,
}: PixiCombatOverlayProps = {}) {
  const { app, overlayLayer, isReady, rootContainerRef, animManagerRef, isDestroyedRef } = usePixiOverlay({
    label: "battleground",
    zIndex: PIXI_Z_INDEX.COMBAT_BACKGROUND,
    interactive: false,
  });
  const { state } = useGame();
  const viewport = useViewport();
  const [domIsNight, setDomIsNight] = useState<boolean>(readDomIsNight);
  const hasRevealedRef = useRef(false);
  const revealDelayTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastBuiltKeyRef = useRef<string | null>(null);
  const activeTexturesRef = useRef<Texture[]>([]);

  useEffect(() => {
    const root = rootContainerRef.current;
    const animationManager = animManagerRef.current;
    return () => {
      if (revealDelayTimerRef.current !== null) {
        clearTimeout(revealDelayTimerRef.current);
        revealDelayTimerRef.current = null;
      }
      lastBuiltKeyRef.current = null;
      animationManager?.cancel("battleground-fade-in");
      if (root && !root.destroyed) {
        for (const child of root.removeChildren()) {
          child.destroy({ children: true });
        }
        root.alpha = 1;
        root.scale.set(1);
        root.position.set(0, 0);
      }
      for (const texture of activeTexturesRef.current) {
        if (texture !== Texture.EMPTY) texture.destroy(true);
      }
      activeTexturesRef.current = [];
    };
  }, [rootContainerRef, animManagerRef]);

  useEffect(() => {
    if (typeof MutationObserver === "undefined" || typeof document === "undefined") return;
    const sync = () => setDomIsNight(readDomIsNight());
    const observer = new MutationObserver(sync);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: [TIME_OF_DAY_ATTR],
    });
    return () => observer.disconnect();
  }, []);

  const timeOfDay: TimeOfDay =
    state?.timeOfDay === TIME_OF_DAY_NIGHT || domIsNight ? TIME_OF_DAY_NIGHT : TIME_OF_DAY_DAY;

  useEffect(() => {
    const root = rootContainerRef.current;
    const animationManager = animManagerRef.current;
    if (!isReady || !root || !animationManager) return;

    const buildKey = `${viewport.width}x${viewport.height}:${timeOfDay}`;
    if (lastBuiltKeyRef.current === buildKey && activeTexturesRef.current.length > 0) {
      return;
    }

    let isActive = true;
    const shade = BATTLEGROUND_SHADES[timeOfDay];

    const replaceContents = (buildNext: (nextTextures: Texture[]) => void) => {
      // Cancel any in-flight fade/unfurl before resetting root transform on resize rebuild.
      if (hasRevealedRef.current) {
        animationManager.cancel("battleground-fade-in");
      }
      const nextTextures: Texture[] = [];
      const prevTextures = activeTexturesRef.current;
      if (!root.destroyed) {
        for (const child of root.removeChildren()) {
          child.destroy({ children: true });
        }
        root.alpha = 1;
        root.scale.set(1);
        root.position.set(0, 0);
      }
      buildNext(nextTextures);
      activeTexturesRef.current = nextTextures;
      lastBuiltKeyRef.current = buildKey;
      for (const texture of prevTextures) {
        if (texture !== Texture.EMPTY) texture.destroy(true);
      }
    };

    const appendShade = (nextTextures: Texture[], texture: Texture) => {
      const sprite = new Sprite(texture);
      sprite.width = viewport.width;
      sprite.height = viewport.height;
      root.addChild(sprite);
      nextTextures.push(texture);
    };

    const reveal = () => {
      // Only animate initial combat entry — never replay fade/unfurl on viewport resize.
      if (hasRevealedRef.current) return;
      hasRevealedRef.current = true;
      if (prefersReducedMotion()) return;
      if (isSoftwareWebGLRenderer() || skipEntryDelay) {
        root.alpha = 0;
        animationManager.animate("battleground-fade-in", root, {
          endAlpha: 1,
          duration: skipEntryDelay ? 160 : FADE_IN_SW_MS,
          easing: Easing.easeOutQuad,
        });
        return;
      }
      root.alpha = 0;
      root.scale.set(UNFURL_INITIAL_SCALE);
      root.position.set(
        -(viewport.width * (UNFURL_INITIAL_SCALE - 1)) * 0.5,
        -(viewport.height * (UNFURL_INITIAL_SCALE - 1)) * 0.5,
      );
      // Wait briefly so the live hex-map plunge + clash flare register before battleground sweeps in.
      revealDelayTimerRef.current = setTimeout(() => {
        revealDelayTimerRef.current = null;
        if (isDestroyedRef.current || root.destroyed) return;
        animationManager.animate("battleground-fade-in", root, {
          endAlpha: 1,
          endScale: 1,
          endX: 0,
          endY: 0,
          duration: FADE_IN_MS,
          easing: Easing.easeOutCubic,
        });
      }, FADE_IN_DELAY_MS);
    };

    const draw = async () => {
      try {
        const vignette = await Assets.load<Texture>(UI_ART.combatVignette);
        if (!isActive || isDestroyedRef.current || root.destroyed) return;
        const rendererResolution =
          app?.renderer?.resolution ??
          (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1);
        const composited = createCompositedBattleground(
          vignette,
          viewport,
          timeOfDay,
          shade,
          rendererResolution,
        );
        replaceContents((nextTextures) => {
          if (composited) {
            appendShade(nextTextures, composited);
          } else {
            const backdrop = new Sprite(vignette);
            backdrop.tint = BATTLEGROUND_TINTS[timeOfDay];
            fitCover(backdrop, vignette, viewport);
            root.addChild(backdrop);
            appendShade(nextTextures, createShade(viewport, shade));
          }
        });
      } catch (error: unknown) {
        console.warn("The battleground art could not be loaded", error);
        if (!isActive || isDestroyedRef.current || root.destroyed) return;
        replaceContents((nextTextures) => {
          appendShade(nextTextures, createSolidBackdrop(viewport, shade));
        });
      }
      reveal();
    };
    void draw();

    return () => {
      isActive = false;
    };
  }, [app, overlayLayer, isReady, rootContainerRef, animManagerRef, isDestroyedRef, timeOfDay, viewport, skipEntryDelay]);

  return null;
});
