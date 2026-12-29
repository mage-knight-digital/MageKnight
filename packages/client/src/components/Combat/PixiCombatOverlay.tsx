/**
 * PixiCombatOverlay - the ground a fight happens on.
 *
 * Covers the map with the painterly twilight battlefield vignette while the
 * enemies, the hand and the played cards stay crisp and un-tinted above it.
 */

import { memo, useEffect, useState } from "react";
import { Assets, Sprite, Texture } from "pixi.js";
import { TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT, type TimeOfDay } from "@mage-knight/shared";
import { UI_ART } from "../../assets/ui";
import { useGame } from "../../hooks/useGame";
import { usePixiOverlay } from "../../hooks/usePixiOverlay";
import { useViewport } from "../../hooks/useViewport";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../utils/webglCapabilities";
import type { Viewport } from "../CardInteraction/cardStageGeometry";
import { Easing } from "../GameBoard/pixi/animations";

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

const FADE_IN_MS = 400;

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

function getDrawableResource(
  texture: Texture,
): { readonly drawable: CanvasImageSource; readonly width: number; readonly height: number } | null {
  const resource = texture.source?.resource as unknown;
  if (!resource || typeof resource !== "object") return null;
  if (typeof ImageBitmap !== "undefined" && resource instanceof ImageBitmap) {
    return resource.width > 0 && resource.height > 0
      ? { drawable: resource, width: resource.width, height: resource.height }
      : null;
  }
  if (typeof HTMLImageElement !== "undefined" && resource instanceof HTMLImageElement) {
    return resource.complete && resource.naturalWidth > 0 && resource.naturalHeight > 0
      ? { drawable: resource, width: resource.naturalWidth, height: resource.naturalHeight }
      : null;
  }
  if (typeof HTMLCanvasElement !== "undefined" && resource instanceof HTMLCanvasElement) {
    return resource.width > 0 && resource.height > 0
      ? { drawable: resource, width: resource.width, height: resource.height }
      : null;
  }
  if (typeof OffscreenCanvas !== "undefined" && resource instanceof OffscreenCanvas) {
    return resource.width > 0 && resource.height > 0
      ? { drawable: resource, width: resource.width, height: resource.height }
      : null;
  }
  return null;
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
): Texture | null {
  const info = getDrawableResource(vignette);
  if (!info || typeof document === "undefined") return null;
  const width = Math.max(1, Math.round(viewport.width));
  const height = Math.max(1, Math.round(viewport.height));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    canvas.width = 0;
    canvas.height = 0;
    return null;
  }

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

export const PixiCombatOverlay = memo(function PixiCombatOverlay() {
  const { app, overlayLayer, isReady, rootContainerRef, animManagerRef, isDestroyedRef } = usePixiOverlay({
    label: "battleground",
    zIndex: PIXI_Z_INDEX.COMBAT_BACKGROUND,
    interactive: false,
  });
  const { state } = useGame();
  const viewport = useViewport();
  const [domIsNight, setDomIsNight] = useState<boolean>(readDomIsNight);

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

    let isActive = true;
    const shade = BATTLEGROUND_SHADES[timeOfDay];
    const canvasTextures: Texture[] = [];

    const clearRoot = () => {
      animationManager.cancel("battleground-fade-in");
      if (!root.destroyed) {
        for (const child of root.removeChildren()) {
          child.destroy({ children: true });
        }
        root.alpha = 1;
      }
      for (const texture of canvasTextures) {
        if (texture !== Texture.EMPTY) texture.destroy(true);
      }
      canvasTextures.length = 0;
    };

    const fillShade = (texture: Texture) => {
      const sprite = new Sprite(texture);
      sprite.width = viewport.width;
      sprite.height = viewport.height;
      root.addChild(sprite);
      canvasTextures.push(texture);
    };

    const reveal = () => {
      if (prefersReducedMotion() || isSoftwareWebGLRenderer()) return;
      root.alpha = 0;
      animationManager.animate("battleground-fade-in", root, {
        endAlpha: 1,
        duration: FADE_IN_MS,
        easing: Easing.easeOutQuad,
      });
    };

    const draw = async () => {
      try {
        const vignette = await Assets.load<Texture>(UI_ART.combatVignette);
        if (!isActive || isDestroyedRef.current || root.destroyed) return;
        clearRoot();
        const composited = createCompositedBattleground(vignette, viewport, timeOfDay, shade);
        if (composited) {
          fillShade(composited);
        } else {
          const backdrop = new Sprite(vignette);
          backdrop.tint = BATTLEGROUND_TINTS[timeOfDay];
          fitCover(backdrop, vignette, viewport);
          root.addChild(backdrop);
          fillShade(createShade(viewport, shade));
        }
      } catch (error: unknown) {
        console.warn("The battleground art could not be loaded", error);
        if (!isActive || isDestroyedRef.current || root.destroyed) return;
        clearRoot();
        fillShade(createSolidBackdrop(viewport, shade));
      }
      reveal();
    };
    void draw();

    return () => {
      isActive = false;
      clearRoot();
    };
  }, [app, overlayLayer, isReady, rootContainerRef, animManagerRef, isDestroyedRef, timeOfDay, viewport]);

  return null;
});
