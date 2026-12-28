/**
 * Persistent cartographic site/mine/city legibility markers for PixiJS hex grid.
 *
 * Keeps critical tabletop cues legible at full-map zoom:
 * - Mana Mines & Deep Mines: high-contrast ink-cased gem pip (single color or 4-quadrant split)
 * - Revealed Cities: compact ink-cased `Lv N` badge tinted with city color along upper hex rim
 * - Burned Monasteries: crisp crossed-ember marker
 * - Conquered non-city sites: subtle brass crest pip
 *
 * Hosted on `layers.shields` using `SITE_MARKER_LABEL_PREFIX` so markers stay visible
 * above tiles/enemies/heroes without intercepting clicks or colliding with lower-rim shield stacks.
 */

import { Container, Graphics, Text, TextStyle } from "pixi.js";
import {
  hexKey,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  RECRUIT_SITE_CITY,
  type BasicManaColor,
} from "@mage-knight/shared";
import type { ClientHexState, ClientMapState } from "../../../../rust";
import { PIXI_FONT_UI } from "../../../../utils/pixiFonts";
import { hexToPixel } from "../hexMath";
import { HEX_SIZE, type WorldLayers } from "../types";

export const SITE_MARKER_LABEL_PREFIX = "site-marker-";

const SITE_MINE = "mine" as const;
const SITE_DEEP_MINE = "deep_mine" as const;
const SITE_MONASTERY = "monastery" as const;

const MANA_PIP_HEX: Readonly<Record<BasicManaColor, number>> = {
  [MANA_RED]: 0xd9463b,
  [MANA_BLUE]: 0x3b8ce0,
  [MANA_GREEN]: 0x33ad67,
  [MANA_WHITE]: 0xeaf0f8,
};

const INK_HALO_DAY = 0x151923;
const INK_HALO_NIGHT = 0x0c101b;
const BRASS_RING = 0xd4a84b;
const EMBER_RED = 0xd94b3d;

const MINE_PIP_RADIUS = 9;
const MINE_OFFSET_X = -HEX_SIZE * 0.42;
const MINE_OFFSET_Y = HEX_SIZE * 0.34;
const CITY_LEVEL_OFFSET_Y = -HEX_SIZE * 0.62;
const CONQUERED_OFFSET_X = HEX_SIZE * 0.44;
const CONQUERED_OFFSET_Y = -HEX_SIZE * 0.44;

export type SiteMarkerKind = "mine" | "deep_mine" | "city_level" | "burned_monastery" | "conquered_site";

export interface SiteMarkerDescriptor {
  readonly key: string;
  readonly kind: SiteMarkerKind;
  readonly label: string;
  readonly coord: { readonly q: number; readonly r: number };
  readonly mineColor?: BasicManaColor;
  readonly cityColor?: BasicManaColor;
  readonly cityLevel?: number;
}

/**
 * Pure descriptor builder for site markers (exported for unit tests and deterministic signatures).
 */
export function collectSiteMarkerDescriptors(
  hexes: Record<string, ClientHexState>,
  excludeHexKeys?: ReadonlySet<string>,
): SiteMarkerDescriptor[] {
  const descriptors: SiteMarkerDescriptor[] = [];
  const sortedKeys = Object.keys(hexes).sort();
  const seenMegapolisPairs = new Set<string>();

  for (const key of sortedKeys) {
    const hex = hexes[key];
    const site = hex?.site;
    if (!hex || !site) continue;
    const canonicalKey = hexKey(hex.coord);
    if (excludeHexKeys?.has(canonicalKey)) continue;

    if (site.siteType === SITE_MINE && site.mineColor) {
      descriptors.push({
        key: `${canonicalKey}:mine`,
        kind: "mine",
        label: `${SITE_MARKER_LABEL_PREFIX}mine-${canonicalKey}`,
        coord: hex.coord,
        mineColor: site.mineColor as BasicManaColor,
      });
    } else if (site.siteType === SITE_DEEP_MINE) {
      descriptors.push({
        key: `${canonicalKey}:deep_mine`,
        kind: "deep_mine",
        label: `${SITE_MARKER_LABEL_PREFIX}deep-mine-${canonicalKey}`,
        coord: hex.coord,
      });
    } else if (site.siteType === RECRUIT_SITE_CITY && typeof site.cityLevel === "number") {
      // Avoid duplicate `Lv N` badges on 2-hex Megapolis cities: anchor on the lower-sorted key.
      if (site.partnerCoord) {
        const partnerKey = hexKey(site.partnerCoord);
        const pairId = canonicalKey < partnerKey ? `${canonicalKey}|${partnerKey}` : `${partnerKey}|${canonicalKey}`;
        if (seenMegapolisPairs.has(pairId)) continue;
        seenMegapolisPairs.add(pairId);
      }
      descriptors.push({
        key: `${canonicalKey}:city_level`,
        kind: "city_level",
        label: `${SITE_MARKER_LABEL_PREFIX}city-level-${canonicalKey}`,
        coord: hex.coord,
        cityColor: (site.cityColor as BasicManaColor | undefined) ?? undefined,
        cityLevel: site.cityLevel,
      });
    }

    if (site.siteType === SITE_MONASTERY && site.isBurned) {
      descriptors.push({
        key: `${canonicalKey}:burned`,
        kind: "burned_monastery",
        label: `${SITE_MARKER_LABEL_PREFIX}burned-${canonicalKey}`,
        coord: hex.coord,
      });
    } else if (site.isConquered && site.siteType !== RECRUIT_SITE_CITY && !site.isDestroyed) {
      descriptors.push({
        key: `${canonicalKey}:conquered`,
        kind: "conquered_site",
        label: `${SITE_MARKER_LABEL_PREFIX}conquered-${canonicalKey}`,
        coord: hex.coord,
      });
    }
  }

  return descriptors;
}

/** Deterministic string signature so `useGameBoardRenderer` redraws site markers only on relevant map changes. */
export function computeSiteMarkersSignature(
  map: ClientMapState | null | undefined,
  isNight: boolean,
): string {
  if (!map) return "";
  const items = collectSiteMarkerDescriptors(map.hexes)
    .map((d) => `${d.key}:${d.mineColor ?? ""}:${d.cityColor ?? ""}:${d.cityLevel ?? ""}`)
    .join("|");
  return `${isNight ? "N" : "D"}#${items}`;
}

function drawMinePip(color: BasicManaColor, haloColor: number): Container {
  const container = new Container();
  const pip = new Graphics();
  // Dark ink outer halo
  pip
    .circle(0, 0, MINE_PIP_RADIUS + 2.5)
    .fill({ color: haloColor, alpha: 0.94 })
    .stroke({ color: BRASS_RING, width: 1.5, alpha: 0.95 });
  // Colored mana core
  const fill = MANA_PIP_HEX[color] ?? BRASS_RING;
  pip
    .circle(0, 0, MINE_PIP_RADIUS - 1.5)
    .fill({ color: fill, alpha: 1 });
  // Subtle facet highlight for tabletop gem legibility
  pip
    .circle(-2.5, -2.5, 2.3)
    .fill({ color: 0xffffff, alpha: color === MANA_WHITE ? 0.55 : 0.42 });
  container.addChild(pip);
  return container;
}

function drawDeepMinePip(haloColor: number): Container {
  const container = new Container();
  const pip = new Graphics();
  const r = MINE_PIP_RADIUS - 1;
  pip
    .circle(0, 0, MINE_PIP_RADIUS + 2.5)
    .fill({ color: haloColor, alpha: 0.94 })
    .stroke({ color: BRASS_RING, width: 1.5, alpha: 0.95 });

  // Four crystal quadrants (Red, Blue, Green, White)
  const quadrants: readonly { readonly start: number; readonly end: number; readonly color: number }[] = [
    { start: -Math.PI, end: -Math.PI / 2, color: MANA_PIP_HEX[MANA_RED] },
    { start: -Math.PI / 2, end: 0, color: MANA_PIP_HEX[MANA_BLUE] },
    { start: 0, end: Math.PI / 2, color: MANA_PIP_HEX[MANA_GREEN] },
    { start: Math.PI / 2, end: Math.PI, color: MANA_PIP_HEX[MANA_WHITE] },
  ];
  for (const q of quadrants) {
    pip
      .moveTo(0, 0)
      .arc(0, 0, r, q.start, q.end)
      .lineTo(0, 0)
      .fill({ color: q.color, alpha: 1 });
  }
  // Crisp divider lines between quadrants
  pip
    .moveTo(-r, 0)
    .lineTo(r, 0)
    .moveTo(0, -r)
    .lineTo(0, r)
    .stroke({ color: haloColor, width: 1.2, alpha: 0.9 });
  container.addChild(pip);
  return container;
}

function drawCityLevelBadge(
  cityLevel: number,
  cityColor: BasicManaColor | undefined,
  haloColor: number,
): Container {
  const container = new Container();
  const ringColor = cityColor ? MANA_PIP_HEX[cityColor] : BRASS_RING;
  const pillW = 46;
  const pillH = 20;

  const bg = new Graphics();
  bg.roundRect(-pillW / 2, -pillH / 2, pillW, pillH, 10)
    .fill({ color: haloColor, alpha: 0.92 })
    .stroke({ color: ringColor, width: 2, alpha: 0.95 });
  container.addChild(bg);

  const label = new Text({
    text: `Lv ${cityLevel}`,
    style: new TextStyle({
      fontFamily: PIXI_FONT_UI,
      fontSize: 12,
      fontWeight: "700",
      fill: 0xf5ecd8,
    }),
  });
  label.anchor.set(0.5, 0.5);
  container.addChild(label);
  return container;
}

function drawBurnedMonasteryMarker(haloColor: number): Container {
  const container = new Container();
  const mark = new Graphics();
  mark
    .circle(0, 0, 12)
    .fill({ color: haloColor, alpha: 0.88 })
    .stroke({ color: EMBER_RED, width: 2, alpha: 0.95 });
  mark
    .moveTo(-5.5, -5.5)
    .lineTo(5.5, 5.5)
    .moveTo(5.5, -5.5)
    .lineTo(-5.5, 5.5)
    .stroke({ color: EMBER_RED, width: 2.4, cap: "round", alpha: 1 });
  container.addChild(mark);
  return container;
}

function drawConqueredCrestPip(haloColor: number): Container {
  const container = new Container();
  const crest = new Graphics();
  crest
    .circle(0, 0, 8.5)
    .fill({ color: haloColor, alpha: 0.9 })
    .stroke({ color: BRASS_RING, width: 1.6, alpha: 0.95 });
  // Crisp checkmark inside brass crest
  crest
    .moveTo(-3.6, 0.2)
    .lineTo(-1, 3)
    .lineTo(4, -2.8)
    .stroke({ color: BRASS_RING, width: 2, cap: "round", join: "round", alpha: 1 });
  container.addChild(crest);
  return container;
}

/** Remove all existing site-marker children from `layers.shields` without disturbing shield tokens. */
export function clearSiteMarkers(layers: WorldLayers): void {
  const existing = layers.shields.children.filter((child) =>
    child.label?.startsWith(SITE_MARKER_LABEL_PREFIX),
  );
  for (const child of existing) {
    layers.shields.removeChild(child);
    child.destroy({ children: true });
  }
}

/**
 * Render cartographic site legibility markers onto `layers.shields`.
 * Destroys stale markers cleanly so repeated updates leak zero Pixi resources.
 */
export function renderSiteMarkers(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  isNight: boolean,
  excludeHexKeys?: ReadonlySet<string>,
): void {
  if (layers.shields.destroyed) return;
  clearSiteMarkers(layers);

  const haloColor = isNight ? INK_HALO_NIGHT : INK_HALO_DAY;
  const descriptors = collectSiteMarkerDescriptors(hexes, excludeHexKeys);

  for (const desc of descriptors) {
    const center = hexToPixel(desc.coord);
    let node: Container;

    if (desc.kind === "mine" && desc.mineColor) {
      node = drawMinePip(desc.mineColor, haloColor);
      node.position.set(center.x + MINE_OFFSET_X, center.y + MINE_OFFSET_Y);
    } else if (desc.kind === "deep_mine") {
      node = drawDeepMinePip(haloColor);
      node.position.set(center.x + MINE_OFFSET_X, center.y + MINE_OFFSET_Y);
    } else if (desc.kind === "city_level" && typeof desc.cityLevel === "number") {
      node = drawCityLevelBadge(desc.cityLevel, desc.cityColor, haloColor);
      node.position.set(center.x, center.y + CITY_LEVEL_OFFSET_Y);
    } else if (desc.kind === "burned_monastery") {
      node = drawBurnedMonasteryMarker(haloColor);
      node.position.set(center.x + MINE_OFFSET_X, center.y + MINE_OFFSET_Y);
    } else {
      node = drawConqueredCrestPip(haloColor);
      node.position.set(center.x + CONQUERED_OFFSET_X, center.y + CONQUERED_OFFSET_Y);
    }

    node.label = desc.label;
    node.eventMode = "none";
    layers.shields.addChild(node);
  }
}
