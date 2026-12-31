/**
 * Shield token stack rendering for PixiJS hex grid.
 *
 * Renders player shield tokens on conquered sites and partially assaulted cities
 * in exact `hex.shieldTokens` chronological placement order, highlighting the
 * resolved City Leader on conquered cities.
 */

import { Container, Graphics, Text, TextStyle } from "pixi.js";
import { hexKey } from "@mage-knight/shared";
import type { ClientHexState, ClientPlayer } from "../../../../rust";
import { getConqueredCityLeaderId, getShieldAppearance } from "../../../../utils/cityShields";
import { prefersReducedMotion } from "../../../../utils/reducedMotion";
import { Easing, type AnimationManager } from "../animations";
import type { ParticleManager } from "../particles";
import { SITE_MARKER_LABEL_PREFIX } from "./siteMarkers";
import { hexToPixel } from "../hexMath";
import type { WorldLayers } from "../types";
import { HEX_SIZE } from "../types";
import { PIXI_FONT_UI } from "../../../../utils/pixiFonts";

const SHIELD_STAMP_DURATION_MS = 360;
const SHIELD_STAMP_START_SCALE = 1.55;
const SHIELD_STAMP_START_Y = -14;
const SHIELD_STAMP_START_ALPHA = 0.2;

export interface RenderShieldTokensOptions {
  readonly animManager?: AnimationManager | null;
  readonly particleManager?: ParticleManager | null;
  readonly newlyStampedKeys?: ReadonlySet<string> | null;
}

/**
 * Diff `hex.shieldTokens.length` against the previous snapshot to find newly
 * stamped conquest shield tokens (`${hexKey}:${tokenIndex}`).
 * When `prevCounts` is `null` (first render / reconnect / reset), records the
 * baseline without marking any pre-existing shields as newly stamped.
 */
export function collectNewlyStampedShieldKeys(
  prevCounts: ReadonlyMap<string, number> | null,
  hexes: Record<string, ClientHexState>
): { nextCounts: Map<string, number>; newlyStampedKeys: Set<string> } {
  const nextCounts = new Map<string, number>();
  const newlyStampedKeys = new Set<string>();

  for (const hex of Object.values(hexes)) {
    const count = hex.shieldTokens?.length ?? 0;
    if (count <= 0) continue;
    const hKey = hexKey(hex.coord);
    nextCounts.set(hKey, count);
    if (prevCounts !== null) {
      const prevCount = prevCounts.get(hKey) ?? 0;
      for (let i = prevCount; i < count; i++) {
        newlyStampedKeys.add(`${hKey}:${i}`);
      }
    }
  }

  return { nextCounts, newlyStampedKeys };
}

const SHIELD_HALF_WIDTH = 9;
const SHIELD_HALF_HEIGHT = 11;
const SHIELD_MAX_ROW_SPAN = HEX_SIZE * 1.1;
const SHIELD_MAX_SPACING = 20;
// Anchored along the lower hex rim on `layers.shields` (above non-blocking hero layer)
// so shields and leader crowns stay legible even when a hero occupies the city hex.
const SHIELD_Y_OFFSET = HEX_SIZE * 0.64;
const LEADER_STROKE_COLOR = 0xffd700;
const DEFAULT_STROKE_COLOR = 0xf0e6d2;

/**
 * Draw a compact heraldic shield polygon centered at `(0, 0)`.
 */
function drawShieldShape(
  graphics: Graphics,
  fillColor: number,
  isLeader: boolean
): void {
  const w = SHIELD_HALF_WIDTH;
  const h = SHIELD_HALF_HEIGHT;
  graphics
    .poly([
      { x: -w, y: -h * 0.8 },
      { x: w, y: -h * 0.8 },
      { x: w, y: h * 0.15 },
      { x: 0, y: h },
      { x: -w, y: h * 0.15 },
    ])
    .fill({ color: fillColor, alpha: 0.95 })
    .stroke({
      color: isLeader ? LEADER_STROKE_COLOR : DEFAULT_STROKE_COLOR,
      width: isLeader ? 2.5 : 1.5,
      alpha: 1,
    });
}

/**
 * Draw a small gold crown chevron above the City Leader's first shield token.
 */
function createLeaderMarker(): Graphics {
  const marker = new Graphics();
  marker.label = "shield-leader-marker";
  marker
    .poly([
      { x: -6, y: -SHIELD_HALF_HEIGHT - 3 },
      { x: -4, y: -SHIELD_HALF_HEIGHT - 9 },
      { x: 0, y: -SHIELD_HALF_HEIGHT - 6 },
      { x: 4, y: -SHIELD_HALF_HEIGHT - 9 },
      { x: 6, y: -SHIELD_HALF_HEIGHT - 3 },
    ])
    .fill({ color: LEADER_STROKE_COLOR, alpha: 1 })
    .stroke({ color: 0x3a2800, width: 1, alpha: 0.9 });
  return marker;
}

/**
 * Render shield token stacks on all hexes with placed shields.
 *
 * Tokens are laid out left-to-right in exact `hex.shieldTokens` placement order
 * so chronological tie-break order and partial-assault shields are visible on the map.
 */
export function renderShieldTokens(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  players?: readonly Pick<ClientPlayer, "id" | "hero">[],
  options?: RenderShieldTokensOptions
): void {
  const previous = layers.shields.children.filter(
    (child) => !child.label?.startsWith(SITE_MARKER_LABEL_PREFIX),
  );
  for (const child of previous) {
    layers.shields.removeChild(child);
    child.destroy({ children: true });
  }

  const animManager = options?.animManager ?? null;
  const particleManager = options?.particleManager ?? null;
  const newlyStampedKeys = options?.newlyStampedKeys ?? null;
  const reducedMotion = prefersReducedMotion();
  const burstHexes = new Set<string>();

  const sortedKeys = Object.keys(hexes).sort();

  for (const key of sortedKeys) {
    const hex = hexes[key];
    const shieldTokens = hex?.shieldTokens;
    if (!hex || !shieldTokens || shieldTokens.length === 0) {
      continue;
    }

    const leaderId = getConqueredCityLeaderId(hex.site);

    const hKey = hexKey(hex.coord);
    const hexCenter = hexToPixel(hex.coord);
    const stackContainer = new Container();
    stackContainer.label = `shield-stack-${hKey}`;
    stackContainer.eventMode = "none";
    stackContainer.interactiveChildren = false;
    stackContainer.position.set(hexCenter.x, hexCenter.y + SHIELD_Y_OFFSET);

    const spacing =
      shieldTokens.length <= 1
        ? 0
        : Math.min(SHIELD_MAX_SPACING, SHIELD_MAX_ROW_SPAN / (shieldTokens.length - 1));
    const startX = -((shieldTokens.length - 1) * spacing) / 2;

    let leaderMarkerPlaced = false;

    for (let i = 0; i < shieldTokens.length; i++) {
      const playerId = shieldTokens[i];
      if (!playerId) continue;

      const appearance = getShieldAppearance(playerId, players);
      const isLeaderToken = leaderId !== null && playerId === leaderId;
      const finalX = startX + i * spacing;

      const tokenContainer = new Container();
      tokenContainer.label = `shield-token-${i}-${playerId}`;
      tokenContainer.position.set(finalX, 0);

      const shieldGraphics = new Graphics();
      shieldGraphics.label = "shield-shape";
      drawShieldShape(shieldGraphics, appearance.fillColor, isLeaderToken);
      tokenContainer.addChild(shieldGraphics);

      const initialText = new Text({
        text: appearance.initial,
        style: new TextStyle({
          fontFamily: PIXI_FONT_UI,
          fontSize: 10,
          fontWeight: "bold",
          fill: 0xffffff,
          stroke: { color: 0x000000, width: 2.5 },
          align: "center",
        }),
      });
      initialText.label = "shield-initial";
      initialText.anchor.set(0.5, 0.5);
      initialText.position.set(0, -1);
      tokenContainer.addChild(initialText);

      if (isLeaderToken && !leaderMarkerPlaced) {
        tokenContainer.addChild(createLeaderMarker());
        leaderMarkerPlaced = true;
      }

      const isNewlyStamped = Boolean(newlyStampedKeys?.has(`${hKey}:${i}`));
      if (isNewlyStamped) {
        if (particleManager && !layers.particles.destroyed && !burstHexes.has(hKey)) {
          burstHexes.add(hKey);
          particleManager.conquestBurst(layers.particles, {
            x: hexCenter.x + finalX,
            y: hexCenter.y + SHIELD_Y_OFFSET,
          });
        }
        if (!reducedMotion && animManager) {
          tokenContainer.scale.set(SHIELD_STAMP_START_SCALE);
          tokenContainer.position.set(finalX, SHIELD_STAMP_START_Y);
          tokenContainer.alpha = SHIELD_STAMP_START_ALPHA;
          animManager.animate(`shield-stamp-${hKey}-${i}`, tokenContainer, {
            endX: finalX,
            endY: 0,
            endScale: 1,
            endAlpha: 1,
            duration: SHIELD_STAMP_DURATION_MS,
            easing: Easing.easeOutBack,
            onUpdate: () => {
              if (!tokenContainer.destroyed) {
                tokenContainer.alpha = Math.min(1, Math.max(0, tokenContainer.alpha));
              }
            },
            onCancel: () => {
              if (!tokenContainer.destroyed) {
                tokenContainer.position.set(finalX, 0);
                tokenContainer.scale.set(1, 1);
                tokenContainer.alpha = 1;
              }
            },
            onComplete: () => {
              if (!tokenContainer.destroyed) {
                tokenContainer.position.set(finalX, 0);
                tokenContainer.scale.set(1, 1);
                tokenContainer.alpha = 1;
              }
            },
          });
        }
      }

      stackContainer.addChild(tokenContainer);
    }

    layers.shields.addChild(stackContainer);
  }
}

const PREVIEW_SHIELD_HOLD_MS = 1200;
const PREVIEW_SHIELD_FADE_MS = 260;

/**
 * Dev-only preview helper: drops a temporary crowned conquest shield token onto
 * `hexCenter` with the exact golden stamp overshoot + radial conquest burst, holds
 * briefly for inspection, then fades out cleanly without touching real board state.
 */
export function previewConquestShieldStamp(
  layers: WorldLayers,
  hexCenter: { readonly x: number; readonly y: number },
  playerId: string,
  players: readonly Pick<ClientPlayer, "id" | "hero">[] | undefined,
  animManager: AnimationManager | null,
  particleManager: ParticleManager | null,
): void {
  if (layers.shields.destroyed) return;
  const previewLabel = "dev-preview-conquest-shield";
  const existing = layers.shields.getChildByLabel(previewLabel);
  if (existing && !existing.destroyed) {
    animManager?.cancel("dev-preview-shield-stamp");
    animManager?.cancel("dev-preview-shield-fade");
    layers.shields.removeChild(existing);
    existing.destroy({ children: true });
  }

  const appearance = getShieldAppearance(playerId, players);
  const reducedMotion = prefersReducedMotion();
  const container = new Container();
  container.label = previewLabel;
  container.eventMode = "none";
  container.interactiveChildren = false;
  container.position.set(hexCenter.x, hexCenter.y + SHIELD_Y_OFFSET);

  const shieldGraphics = new Graphics();
  drawShieldShape(shieldGraphics, appearance.fillColor, true);
  container.addChild(shieldGraphics);

  const initialText = new Text({
    text: appearance.initial,
    style: new TextStyle({
      fontFamily: PIXI_FONT_UI,
      fontSize: 10,
      fontWeight: "bold",
      fill: 0xffffff,
      stroke: { color: 0x000000, width: 2.5 },
      align: "center",
    }),
  });
  initialText.anchor.set(0.5, 0.5);
  initialText.position.set(0, -1);
  container.addChild(initialText);
  container.addChild(createLeaderMarker());
  layers.shields.addChild(container);

  const stampCenter = { x: hexCenter.x, y: hexCenter.y + SHIELD_Y_OFFSET };
  if (particleManager && !layers.particles.destroyed) {
    particleManager.conquestBurst(layers.particles, stampCenter);
  }

  const scheduleFadeOut = () => {
    setTimeout(() => {
      if (container.destroyed || !container.parent) return;
      if (reducedMotion || !animManager) {
        container.parent.removeChild(container);
        container.destroy({ children: true });
        return;
      }
      animManager.animate("dev-preview-shield-fade", container, {
        endAlpha: 0,
        duration: PREVIEW_SHIELD_FADE_MS,
        easing: Easing.easeOutQuad,
        onComplete: () => {
          if (!container.destroyed) {
            container.parent?.removeChild(container);
            container.destroy({ children: true });
          }
        },
      });
    }, PREVIEW_SHIELD_HOLD_MS);
  };

  if (!reducedMotion && animManager) {
    container.scale.set(SHIELD_STAMP_START_SCALE);
    container.position.set(hexCenter.x, hexCenter.y + SHIELD_Y_OFFSET + SHIELD_STAMP_START_Y);
    container.alpha = SHIELD_STAMP_START_ALPHA;
    animManager.animate("dev-preview-shield-stamp", container, {
      endX: hexCenter.x,
      endY: hexCenter.y + SHIELD_Y_OFFSET,
      endScale: 1,
      endAlpha: 1,
      duration: SHIELD_STAMP_DURATION_MS,
      easing: Easing.easeOutBack,
      onComplete: scheduleFadeOut,
    });
  } else {
    scheduleFadeOut();
  }
}
