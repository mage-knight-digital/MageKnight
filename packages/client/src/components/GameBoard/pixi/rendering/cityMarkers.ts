/**
 * City marker overlay rendering for PixiJS hex grid.
 *
 * When the Random Cities variant places a city color that differs from the
 * tile PNG's baked-in printed city color (e.g. a Red city on `core_5_green_city`),
 * renders the matching `assets/sites/city_<color>.png` token badge centered on
 * the city hex so the board matches gameplay, tooltips, and site panels.
 */

import { Assets, Container, Graphics, Sprite, Texture } from "pixi.js";
import {
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  hexKey,
  type BasicManaColor,
} from "@mage-knight/shared";
import type { ClientHexState, TileId } from "../../../../rust";
import { assetUrl } from "../../../../assets/assetPaths";
import { hexToPixel } from "../hexMath";
import { HEX_SIZE, type WorldLayers } from "../types";

export const CITY_MARKER_LABEL_PREFIX = "city-marker-";

const CITY_MARKER_SIZE = HEX_SIZE * 1.15;
const CITY_MARKER_BACKING_RADIUS = HEX_SIZE * 0.56;
const CITY_MARKER_BACKING_FILL = 0x11151d;
const CITY_MARKER_BACKING_ALPHA = 0.9;
const CITY_MARKER_RING_WIDTH = 3;

const CITY_COLOR_ACCENT: Record<BasicManaColor, number> = {
  [MANA_BLUE]: 0x3b82f6,
  [MANA_GREEN]: 0x22c55e,
  [MANA_RED]: 0xef4444,
  [MANA_WHITE]: 0xf3f4f6,
};

/**
 * Printed city color baked into each city core tile PNG.
 */
export const DEFAULT_TILE_CITY_COLOR: Partial<Record<TileId, BasicManaColor>> = {
  core_5_green_city: MANA_GREEN,
  core_6_blue_city: MANA_BLUE,
  core_7_white_city: MANA_WHITE,
  core_8_red_city: MANA_RED,
};

export interface RenderCityMarkersResult {
  readonly complete: boolean;
}

export type CityOverrideHex = ClientHexState & {
  site: NonNullable<ClientHexState["site"]> & { cityColor: BasicManaColor };
};

/**
 * Returns `true` when `hex` holds a city whose active `cityColor` differs from
 * the printed city color of `hex.tileId`, or when `hex` is the extension (`E`)
 * hex of a Megapolis (not a tile center). Standard matching cities return `false`
 * so existing tile art remains untouched.
 */
export function shouldRenderCityMarker(
  hex: ClientHexState,
  tileCenters?: ReadonlySet<string>
): hex is CityOverrideHex {
  if (hex.site?.siteType !== "city") {
    return false;
  }
  const cityColor = hex.site.cityColor;
  if (!cityColor) {
    return false;
  }
  if (hex.site.partnerCoord && tileCenters && !tileCenters.has(hexKey(hex.coord))) {
    return true;
  }
  return cityColor !== DEFAULT_TILE_CITY_COLOR[hex.tileId];
}

function getCityMarkerImageUrl(cityColor: BasicManaColor): string {
  return assetUrl(`sites/city_${cityColor}.png`);
}

function buildBackingDisc(cityColor: BasicManaColor): Graphics {
  const backing = new Graphics();
  backing.label = "city-marker-backing";
  backing
    .circle(0, 0, CITY_MARKER_BACKING_RADIUS)
    .fill({ color: CITY_MARKER_BACKING_FILL, alpha: CITY_MARKER_BACKING_ALPHA })
    .stroke({ color: CITY_COLOR_ACCENT[cityColor], width: CITY_MARKER_RING_WIDTH, alpha: 0.9 });
  return backing;
}

function buildMarkerNode(cityColor: BasicManaColor, texture: Texture | null): Container {
  const container = new Container();
  container.addChild(buildBackingDisc(cityColor));
  if (texture) {
    const sprite = new Sprite(texture);
    sprite.anchor.set(0.5);
    sprite.width = CITY_MARKER_SIZE;
    sprite.height = CITY_MARKER_SIZE;
    container.addChild(sprite);
  }
  return container;
}

function clearCityMarkersLayer(container: Container): void {
  const removed = container.removeChildren();
  for (const child of removed) {
    child.destroy({ children: true });
  }
}

/**
 * Render city color override badges on `layers.cityMarkers` for every city hex
 * whose active `site.cityColor` differs from its tile's printed city color.
 */
export async function renderCityMarkers(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  excludeHexKeys?: ReadonlySet<string>,
  isCancelled?: () => boolean,
  tileCenters?: ReadonlySet<string>
): Promise<RenderCityMarkersResult> {
  const entries = Object.keys(hexes)
    .sort()
    .map((key) => {
      const hex = hexes[key];
      if (!hex || !shouldRenderCityMarker(hex, tileCenters)) return null;
      const canonicalKey = hexKey(hex.coord);
      if (excludeHexKeys?.has(canonicalKey)) return null;
      return {
        key: canonicalKey,
        coord: hex.coord,
        cityColor: hex.site.cityColor,
      };
    })
    .filter((entry): entry is NonNullable<typeof entry> => entry !== null);

  if (isCancelled?.() || layers.cityMarkers.destroyed) {
    return { complete: false };
  }

  if (entries.length === 0) {
    clearCityMarkersLayer(layers.cityMarkers);
    return { complete: true };
  }

  let complete = true;
  const loaded = await Promise.all(
    entries.map(async (entry) => {
      try {
        const texture = await Assets.load<Texture>(getCityMarkerImageUrl(entry.cityColor));
        return { entry, texture };
      } catch (err) {
        console.warn(`[cityMarkers] Failed to load sprite for ${entry.cityColor} city:`, err);
        complete = false;
        return { entry, texture: null as Texture | null };
      }
    })
  );

  if (isCancelled?.() || layers.cityMarkers.destroyed) {
    return { complete: false };
  }

  clearCityMarkersLayer(layers.cityMarkers);

  for (const { entry, texture } of loaded) {
    const marker = buildMarkerNode(entry.cityColor, texture);
    marker.label = `${CITY_MARKER_LABEL_PREFIX}${entry.key}`;
    const pos = hexToPixel(entry.coord);
    marker.position.set(pos.x, pos.y);
    layers.cityMarkers.addChild(marker);
  }

  return { complete };
}
