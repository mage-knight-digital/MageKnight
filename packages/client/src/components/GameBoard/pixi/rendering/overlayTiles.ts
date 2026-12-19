/**
 * Single-hex location overlay tile rendering for the PixiJS hex grid.
 *
 * Renders overlay tiles (Hidden Valley, Necropolis, Graveyard) on `layers.overlayTiles`,
 * above base 7-hex tile PNGs and below particles, hitboxes, tokens, and heroes.
 */

import { Assets, Container, Graphics, Sprite, Text, Texture } from "pixi.js";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_NECROPOLIS,
  getSiteTooltipInfo,
} from "@mage-knight/shared";
import type { ClientHexState, OverlayTileType } from "../../../../rust";
import { getOverlayTileImageUrl } from "../../../../assets/assetPaths";
import { getHexVertices, hexToPixel, rotatePoint } from "../hexMath";
import { HEX_SIZE, type WorldLayers } from "../types";

export const OVERLAY_TILE_LABEL_PREFIX = "overlay-tile-";

interface FallbackStyle {
  readonly fill: number;
  readonly stroke: number;
  readonly textColor: number;
}

const OVERLAY_FALLBACK_STYLES: Record<OverlayTileType, FallbackStyle> = {
  [SITE_HIDDEN_VALLEY]: {
    fill: 0x2d5a43,
    stroke: 0x8fd1a8,
    textColor: 0xf4fbf6,
  },
  [SITE_NECROPOLIS]: {
    fill: 0x3b2f4a,
    stroke: 0xa58cc4,
    textColor: 0xf3eef8,
  },
  [SITE_GRAVEYARD]: {
    fill: 0x3e443d,
    stroke: 0x9aa697,
    textColor: 0xf0f2ef,
  },
};

export interface RenderOverlayTilesResult {
  readonly complete: boolean;
}

function drawHexPolygon(graphics: Graphics, radius: number): void {
  const vertices = getHexVertices(radius).map((v) => rotatePoint(v.x, v.y));
  const first = vertices[0];
  if (!first) return;
  graphics.moveTo(first.x, first.y);
  for (let i = 1; i < vertices.length; i++) {
    const v = vertices[i];
    if (v) graphics.lineTo(v.x, v.y);
  }
  graphics.closePath();
}

function buildFallbackNode(overlayType: OverlayTileType): Container {
  const style = OVERLAY_FALLBACK_STYLES[overlayType];
  const node = new Container();

  const hex = new Graphics();
  drawHexPolygon(hex, HEX_SIZE - 2);
  hex.fill({ color: style.fill, alpha: 0.94 });
  hex.stroke({ width: 2.5, color: style.stroke, alpha: 0.95 });
  node.addChild(hex);

  const labelText =
    getSiteTooltipInfo({ siteType: overlayType, isConquered: false })?.name ?? overlayType;
  const label = new Text({
    text: labelText,
    style: {
      fontSize: 15,
      fontWeight: "600",
      fill: style.textColor,
      align: "center",
      wordWrap: true,
      wordWrapWidth: HEX_SIZE * 1.4,
    },
  });
  label.anchor.set(0.5);
  node.addChild(label);

  return node;
}

function buildSpriteNode(texture: Texture): Container {
  const node = new Container();

  const mask = new Graphics();
  drawHexPolygon(mask, HEX_SIZE - 1);
  mask.fill({ color: 0xffffff });
  node.addChild(mask);

  const sprite = new Sprite(texture);
  sprite.anchor.set(0.5);
  const targetWidth = Math.sqrt(3) * HEX_SIZE;
  const targetHeight = 2 * HEX_SIZE;
  const scale = Math.max(
    targetWidth / Math.max(1, texture.width),
    targetHeight / Math.max(1, texture.height)
  );
  sprite.scale.set(scale);
  sprite.mask = mask;
  node.addChild(sprite);

  const border = new Graphics();
  drawHexPolygon(border, HEX_SIZE - 1.5);
  border.stroke({ width: 2, color: 0x241d16, alpha: 0.65 });
  node.addChild(border);

  return node;
}

function clearOverlayLayer(container: Container): void {
  const removed = container.removeChildren();
  for (const child of removed) {
    child.destroy({ children: true });
  }
}

/**
 * Render all single-hex location overlay tiles present in `hexes`.
 * Falls back cleanly to a styled hex polygon + label when an overlay has no
 * sprite asset yet (`hidden_valley`) or when texture loading fails.
 */
export async function renderOverlayTiles(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  isCancelled?: () => boolean
): Promise<RenderOverlayTilesResult> {
  const overlayEntries = Object.keys(hexes)
    .sort()
    .map((key) => {
      const hex = hexes[key];
      if (!hex?.overlayTile) return null;
      return { key, coord: hex.coord, overlayType: hex.overlayTile };
    })
    .filter((entry): entry is NonNullable<typeof entry> => entry !== null);

  if (isCancelled?.() || layers.overlayTiles.destroyed) {
    return { complete: false };
  }

  if (overlayEntries.length === 0) {
    clearOverlayLayer(layers.overlayTiles);
    return { complete: true };
  }

  let complete = true;
  const loaded = await Promise.all(
    overlayEntries.map(async (entry) => {
      const imageUrl = getOverlayTileImageUrl(entry.overlayType);
      if (!imageUrl) {
        return { entry, texture: null as Texture | null };
      }
      try {
        const texture = await Assets.load<Texture>(imageUrl);
        return { entry, texture };
      } catch (err) {
        console.warn(`[overlayTiles] Failed to load sprite for ${entry.overlayType}:`, err);
        complete = false;
        return { entry, texture: null as Texture | null };
      }
    })
  );

  if (isCancelled?.() || layers.overlayTiles.destroyed) {
    return { complete: false };
  }

  clearOverlayLayer(layers.overlayTiles);

  for (const { entry, texture } of loaded) {
    const container = new Container();
    container.label = `${OVERLAY_TILE_LABEL_PREFIX}${entry.key}`;
    const pos = hexToPixel(entry.coord);
    container.position.set(pos.x, pos.y);
    container.addChild(
      texture ? buildSpriteNode(texture) : buildFallbackNode(entry.overlayType)
    );
    layers.overlayTiles.addChild(container);
  }

  return { complete };
}
