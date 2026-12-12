/**
 * PixiCombatOverlay - the ground a fight happens on.
 *
 * Covers the map with the landscape from the printed day or night board while
 * the enemies, the hand and the played cards stay on the layers above it.
 */

import { useEffect } from "react";
import { Assets, Container, Rectangle, Sprite, Texture } from "pixi.js";
import { TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import { assetUrl } from "../../assets/assetPaths";
import { usePixiApp } from "../../contexts/PixiAppContext";
import { useGame } from "../../hooks/useGame";
import { useViewport } from "../../hooks/useViewport";
import { PIXI_Z_INDEX } from "../../utils/pixiLayers";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import type { Viewport } from "../CardInteraction/cardStageGeometry";
import { AnimationManager, Easing } from "../GameBoard/pixi/animations";

interface Battleground {
  readonly boardPath: string;
  /** The table colour the landscape fades into, as "r g b". */
  readonly shade: string;
}

const DAY_BATTLEGROUND: Battleground = { boardPath: "heroes/day_board.png", shade: "27 36 56" };
const NIGHT_BATTLEGROUND: Battleground = { boardPath: "heroes/night_board.png", shade: "19 26 54" };

/** The castle side of the board, clear of the printed terrain costs. */
const LANDSCAPE_LEFT_SHARE = 0.46;
/** Keeps the horizon behind the enemies when the window crops the picture. */
const LANDSCAPE_FOCUS_Y = 0.45;

/** Light where the enemies stand, deep under the phase track and behind the hand. */
const SHADE_STOPS: readonly (readonly [at: number, alpha: number])[] = [
  [0, 0.5],
  [0.25, 0.28],
  [0.5, 0.42],
  [0.78, 0.86],
  [1, 0.95],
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

/** Cut the landscape out of the board scan so that it fills the window. */
function createLandscape(board: Texture, viewport: Viewport): Texture {
  const left = board.width * LANDSCAPE_LEFT_SHARE;
  const width = board.width - left;
  const aspect = viewport.width / viewport.height;
  const frameWidth = Math.min(width, board.height * aspect);
  const frameHeight = frameWidth / aspect;
  return new Texture({
    source: board.source,
    frame: new Rectangle(
      left + (width - frameWidth) / 2,
      (board.height - frameHeight) * LANDSCAPE_FOCUS_Y,
      frameWidth,
      frameHeight,
    ),
  });
}

export function PixiCombatOverlay() {
  const { app, overlayLayer } = usePixiApp();
  const { state } = useGame();
  const viewport = useViewport();
  const battleground = state?.timeOfDay === TIME_OF_DAY_NIGHT ? NIGHT_BATTLEGROUND : DAY_BATTLEGROUND;

  useEffect(() => {
    if (!app || !overlayLayer) return;
    let isActive = true;

    const root = new Container();
    root.label = "battleground";
    root.zIndex = PIXI_Z_INDEX.COMBAT_BACKGROUND;
    root.eventMode = "none";
    overlayLayer.addChild(root);
    overlayLayer.sortChildren();

    const animationManager = new AnimationManager();
    animationManager.attach(app.ticker);
    const canvasTextures: Texture[] = [];
    const croppedTextures: Texture[] = [];

    const fill = (texture: Texture, kind: "canvas" | "cropped") => {
      const sprite = new Sprite(texture);
      sprite.width = viewport.width;
      sprite.height = viewport.height;
      root.addChild(sprite);
      if (kind === "canvas") canvasTextures.push(texture);
      else croppedTextures.push(texture);
    };

    const reveal = () => {
      if (prefersReducedMotion()) return;
      root.alpha = 0;
      animationManager.animate("battleground-fade-in", root, {
        endAlpha: 1,
        duration: FADE_IN_MS,
        easing: Easing.easeOutQuad,
      });
    };

    const draw = async () => {
      try {
        const board = await Assets.load<Texture>(assetUrl(battleground.boardPath));
        if (!isActive) return;
        fill(createLandscape(board, viewport), "cropped");
        fill(createShade(viewport, battleground.shade), "canvas");
      } catch (error: unknown) {
        console.warn("The battleground art could not be loaded", error);
        if (!isActive) return;
        fill(createSolidBackdrop(viewport, battleground.shade), "canvas");
      }
      reveal();
    };
    void draw();

    return () => {
      isActive = false;
      animationManager.cancelAll();
      animationManager.detach();
      root.parent?.removeChild(root);
      root.destroy({ children: true });
      for (const texture of croppedTextures) if (texture !== Texture.EMPTY) texture.destroy(false);
      for (const texture of canvasTextures) if (texture !== Texture.EMPTY) texture.destroy(true);
    };
  }, [app, overlayLayer, battleground, viewport]);

  return null;
}
