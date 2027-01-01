/**
 * Hex overlay rendering for PixiJS hex grid
 *
 * Handles interactive hex overlays with movement highlights:
 * - Movement type highlighting (adjacent, reachable, terminal)
 * - Hover effects
 * - Cost badges
 * - Click/hover event handling
 */

import { Container, Graphics, Polygon, Text, TextStyle } from "pixi.js";
import type { HexCoord } from "@mage-knight/shared";
import { hexKey } from "@mage-knight/shared";
import type { ClientHexState } from "../../../../rust";
import { PIXI_FONT_UI } from "../../../../utils/pixiFonts";
import { hexToPixel, getHexVertices, rotatePoint } from "../hexMath";
import type { WorldLayers, PixelPosition } from "../types";
import { HEX_SIZE } from "../types";
import { getCartographicPalette, type CartographicPalette } from "./cartographicPalette";

/**
 * Movement highlight types
 */
export type MoveHighlightType =
  | "none"
  | "adjacent"
  | "reachable"
  | "terminal"
  | "challenge"
  | "cost_reduction"
  | "pursuit_move"
  | "underground_travel"
  | "secret_site"
  | "pvp_retreat";

/**
 * Movement highlight data for a hex
 */
export interface MoveHighlight {
  type: MoveHighlightType;
  cost?: number;
}

function getHighlightColor(type: MoveHighlightType, palette: CartographicPalette): number {
  switch (type) {
    case "adjacent":
    case "reachable":
      return palette.reachableFill;
    case "terminal":
      return palette.terminal;
    case "challenge":
      return palette.challenge;
    case "cost_reduction":
      return palette.costReduction;
    case "pursuit_move":
      return palette.pursuitMove;
    case "underground_travel":
      return palette.undergroundTravel;
    case "secret_site":
      return palette.secretSite;
    case "pvp_retreat":
      return palette.pvpRetreat;
    case "none":
      return 0x000000;
  }
}

function getBadgeRimColor(type: MoveHighlightType, palette: CartographicPalette): number {
  if (type === "adjacent" || type === "reachable") {
    return palette.costBadgeRim;
  }
  return getHighlightColor(type, palette);
}

const HOVER_BADGE_LABEL = "hex-hover-badge";
const REACHABILITY_BOUNDARY_LABEL = "reachability-boundary";
const COST_BADGE_RADIUS = 14;

interface CachedHexOverlay {
  readonly graphics: Graphics;
  readonly points: readonly PixelPosition[];
  readonly center: PixelPosition;
  readonly highlight: MoveHighlight;
}

interface LayerOverlayCache {
  readonly entries: Map<string, CachedHexOverlay>;
  readonly isNight: boolean;
}

const overlayCacheByLayer = new WeakMap<Container, LayerOverlayCache>();

function getHexPolygonPoints(center: PixelPosition, size: number): PixelPosition[] {
  return getHexVertices(size).map((v) => {
    const r = rotatePoint(v.x, v.y);
    return { x: center.x + r.x, y: center.y + r.y };
  });
}

/**
 * Draw a hex polygon on a Graphics object
 */
function drawHexPolygon(
  graphics: Graphics,
  points: readonly PixelPosition[],
  fillColor: number,
  fillAlpha: number,
  strokeColor: number,
  strokeWidth: number,
  strokeAlpha: number = 1
): void {
  graphics
    .poly([...points])
    .fill({ color: fillColor, alpha: fillAlpha })
    .stroke({ color: strokeColor, width: strokeWidth, alpha: strokeAlpha });
}

function drawHexOverlayVisual(
  graphics: Graphics,
  points: readonly PixelPosition[],
  highlight: MoveHighlight,
  isHovered: boolean,
  isNight: boolean
): void {
  const palette = getCartographicPalette(isNight);
  let fillColor = 0x000000;
  let fillAlpha = 0.01;
  let strokeColor = 0x5c6678;
  let strokeWidth = 1;
  let strokeAlpha = 0.24;

  if (
    highlight.type === "cost_reduction" ||
    highlight.type === "pursuit_move" ||
    highlight.type === "underground_travel" ||
    highlight.type === "secret_site" ||
    highlight.type === "pvp_retreat"
  ) {
    // Per-hex fill and border so individually selectable targets stand out
    // without merging around excluded interior hexes (e.g. player hex, lakes).
    const color = getHighlightColor(highlight.type, palette);
    fillColor = color;
    fillAlpha = isHovered ? 0.32 : 0.18;
    strokeColor = color;
    strokeWidth = isHovered ? 3 : 2;
    strokeAlpha = isHovered ? 0.95 : 0.75;
  } else if (highlight.type === "challenge") {
    fillColor = palette.challenge;
    fillAlpha = isHovered ? 0.28 : 0.15;
    strokeColor = palette.challenge;
    strokeWidth = isHovered ? 3 : 2;
    strokeAlpha = isHovered ? 0.95 : 0.78;
  } else if (highlight.type === "terminal") {
    fillColor = palette.terminal;
    fillAlpha = isHovered ? 0.24 : 0.13;
    strokeColor = palette.terminal;
    strokeWidth = isHovered ? 2.5 : 0;
    strokeAlpha = isHovered ? 0.85 : 0;
  } else if (highlight.type !== "none") {
    fillColor = palette.reachableFill;
    fillAlpha = isHovered ? palette.reachableHoverFillAlpha : palette.reachableFillAlpha;
    strokeColor = isHovered ? palette.reachableBoundary : 0x000000;
    strokeWidth = isHovered ? 2 : 0;
    strokeAlpha = isHovered ? 0.82 : 0;
  } else if (isHovered) {
    fillColor = palette.hoverStroke;
    fillAlpha = 0.08;
    strokeColor = palette.hoverStroke;
    strokeWidth = 1.5;
    strokeAlpha = 0.45;
  }

  graphics.clear();
  drawHexPolygon(graphics, points, fillColor, fillAlpha, strokeColor, strokeWidth, strokeAlpha);
}

function clearHoverBadges(layer: Container): void {
  for (const child of [...layer.children]) {
    if (child.label === HOVER_BADGE_LABEL) {
      layer.removeChild(child);
      child.destroy({ children: true });
    }
  }
}

function createCostBadgeElements(
  center: PixelPosition,
  highlight: MoveHighlight,
  isNight: boolean,
  label?: string
): [Graphics, Text] {
  const palette = getCartographicPalette(isNight);
  const rimColor = getBadgeRimColor(highlight.type, palette);
  const badgeX = center.x;
  const badgeY = center.y + HEX_SIZE * 0.48;

  const badge = new Graphics();
  if (label !== undefined) badge.label = label;
  badge.eventMode = "none";

  // Grounded ink contact halo
  badge.circle(badgeX, badgeY + 1, COST_BADGE_RADIUS + 2);
  badge.fill({ color: palette.inkHalo, alpha: 0.72 });

  // Slate cartographic medallion with burnished brass/semantic rim
  badge.circle(badgeX, badgeY, COST_BADGE_RADIUS);
  badge.fill({ color: palette.costBadgeFill, alpha: 0.96 });
  badge.stroke({ color: rimColor, width: 2.2, alpha: 0.96 });

  const style = new TextStyle({
    fontFamily: PIXI_FONT_UI,
    fontSize: 14,
    fontWeight: "bold",
    fill: palette.costBadgeText,
  });
  const costText = new Text({ text: String(highlight.cost), style });
  if (label !== undefined) costText.label = label;
  costText.eventMode = "none";
  costText.anchor.set(0.5, 0.52);
  costText.position.set(badgeX, badgeY);

  return [badge, costText];
}

function appendHoverBadge(
  layer: Container,
  center: PixelPosition,
  highlight: MoveHighlight,
  isNight: boolean
): void {
  // pvp_retreat renders a persistent badge during renderHexOverlays; skip duplicate hover badge.
  if (highlight.type === "pvp_retreat" || highlight.cost === undefined || highlight.cost <= 0) return;

  for (const child of createCostBadgeElements(center, highlight, isNight, HOVER_BADGE_LABEL)) {
    layer.addChild(child);
  }
}

/**
 * Hover event with screen position for tooltip positioning
 */
export interface HexHoverEvent {
  coord: HexCoord;
  screenPos: { x: number; y: number };
  /** Hex radius in screen pixels (accounts for zoom) */
  screenHexRadius: number;
  /** Native DOM target from the underlying pointer event (used to suppress hover beneath DOM UI) */
  readonly nativeTarget?: EventTarget | null;
}

/**
 * Lightweight hover update: redraws only the previously and newly hovered hex
 * polygons plus the single hovered cost badge without rebuilding listeners,
 * hitAreas, or unaffected hexes.
 */
export function updateHexOverlayHover(
  layers: WorldLayers,
  prevHoveredHex: HexCoord | null,
  nextHoveredHex: HexCoord | null
): void {
  const prevKey = prevHoveredHex ? hexKey(prevHoveredHex) : null;
  const nextKey = nextHoveredHex ? hexKey(nextHoveredHex) : null;
  if (prevKey === nextKey) return;

  const cache = overlayCacheByLayer.get(layers.hexOverlays);
  if (!cache) return;

  if (prevKey) {
    const prev = cache.entries.get(prevKey);
    if (prev && !prev.graphics.destroyed) {
      drawHexOverlayVisual(prev.graphics, prev.points, prev.highlight, false, cache.isNight);
    }
  }

  clearHoverBadges(layers.hexOverlays);

  if (nextKey) {
    const next = cache.entries.get(nextKey);
    if (next && !next.graphics.destroyed) {
      drawHexOverlayVisual(next.graphics, next.points, next.highlight, true, cache.isNight);
      appendHoverBadge(layers.hexOverlays, next.center, next.highlight, cache.isNight);
    }
  }
}

/**
 * Render interactive hex overlays with movement highlights
 *
 * @param layers - World layer containers
 * @param hexes - Hex data from game state
 * @param getHighlight - Function to get highlight data for a hex
 * @param hoveredHex - Currently hovered hex (null if none)
 * @param onHexClick - Callback when hex is clicked
 * @param onHexHover - Callback when hex hover state changes
 * @param onHexHoverWithPos - Optional callback with screen position for tooltips
 * @param showCoordinates - Whether to show hex coordinates (debug feature)
 * @param excludeHexKeys - Set of hex keys to exclude from rendering (e.g., during reveal animation)
 * @param onHexRightClick - Optional callback when hex is right-clicked (for opening site panel)
 * @param showTileNames - Whether to show tile names (debug feature)
 */
export function renderHexOverlays(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  getHighlight: (coord: HexCoord) => MoveHighlight,
  hoveredHex: HexCoord | null,
  onHexClick: (coord: HexCoord) => void,
  onHexHover: (coord: HexCoord | null, nativeTarget?: EventTarget | null) => void,
  onHexHoverWithPos?: (event: HexHoverEvent | null) => void,
  showCoordinates?: boolean,
  excludeHexKeys?: Set<string>,
  onHexRightClick?: (coord: HexCoord) => void,
  showTileNames?: boolean,
  isNight: boolean = false
): void {
  // Reuse existing hex overlay Graphics in place so hover/state re-renders keep
  // valid Pixi v8 relativeGroupTransform/worldTransform values for EventBoundary hit-testing.
  const activeHexLabels = new Set<string>();
  for (const hex of Object.values(hexes)) {
    if (!excludeHexKeys || !excludeHexKeys.has(hexKey(hex.coord))) {
      activeHexLabels.add(`hex-${hexKey(hex.coord)}`);
    }
  }

  const existingHexGraphics = new Map<string, Graphics>();
  for (const child of [...layers.hexOverlays.children]) {
    if (child instanceof Graphics && activeHexLabels.has(child.label)) {
      existingHexGraphics.set(child.label, child);
    } else if (child.label === REACHABILITY_BOUNDARY_LABEL) {
      // Owned and disposed by renderReachabilityBoundary.
      continue;
    } else {
      layers.hexOverlays.removeChild(child);
      child.destroy({ children: true });
    }
  }

  const decorations: Array<Graphics | Text> = [];
  const nextCache = new Map<string, CachedHexOverlay>();
  let hoveredEntry: CachedHexOverlay | null = null;

  for (const hex of Object.values(hexes)) {
    const key = hexKey(hex.coord);
    // Skip hexes that are being revealed (animation in progress)
    if (excludeHexKeys && excludeHexKeys.has(key)) {
      continue;
    }
    const { x, y } = hexToPixel(hex.coord);
    const highlight = getHighlight(hex.coord);
    const isHovered = Boolean(hoveredHex && hoveredHex.q === hex.coord.q && hoveredHex.r === hex.coord.r);

    const label = `hex-${key}`;
    const existing = existingHexGraphics.get(label);
    const graphics = existing ?? new Graphics();
    if (existing) {
      graphics.removeAllListeners("pointerdown");
      graphics.removeAllListeners("rightclick");
      graphics.removeAllListeners("pointerenter");
      graphics.removeAllListeners("pointerleave");
    } else {
      graphics.label = label;
    }

    const hexPoints = getHexPolygonPoints({ x, y }, HEX_SIZE);
    drawHexOverlayVisual(graphics, hexPoints, highlight, isHovered, isNight);

    // Constrain hit-testing strictly to the hex fill boundary so thicker strokes
    // (e.g. cost_reduction) cannot bleed across shared edges into adjacent hexes.
    graphics.hitArea = new Polygon(hexPoints);

    // Make interactive
    graphics.eventMode = "static";
    graphics.cursor = highlight.type !== "none" ? "pointer" : "default";

    // Store coord and world position for event handlers
    const coord = hex.coord;
    const hexWorldPos = { x, y };
    // Point at hex edge (right side) to calculate screen-space hex width
    const hexEdgePos = { x: x + HEX_SIZE * Math.sqrt(3) / 2, y };
    graphics.on("pointerdown", (e) => {
      // Only handle left mouse button (button 0)
      if (e.button === 0) {
        onHexClick(coord);
      }
    });
    graphics.on("rightclick", (e) => {
      e.preventDefault?.();
      if (onHexRightClick) {
        onHexRightClick(coord);
      }
    });
    graphics.on("pointerenter", (e) => {
      const nativeTarget = e?.nativeEvent?.target ?? undefined;
      onHexHover(coord, nativeTarget);
      if (onHexHoverWithPos) {
        // Convert hex center from world coords to screen coords
        // This gives a consistent tooltip position regardless of where in the hex the cursor entered
        const globalPos = graphics.toGlobal(hexWorldPos);
        const globalEdgePos = graphics.toGlobal(hexEdgePos);
        const screenPos = { x: globalPos.x, y: globalPos.y };
        // Calculate screen-space hex radius (distance from center to edge)
        const screenHexRadius = globalEdgePos.x - globalPos.x;
        onHexHoverWithPos({ coord, screenPos, screenHexRadius, nativeTarget });
      }
    });
    graphics.on("pointerleave", () => {
      onHexHover(null);
      if (onHexHoverWithPos) {
        onHexHoverWithPos(null);
      }
    });

    if (!existing) {
      layers.hexOverlays.addChild(graphics);
      // Sync transform immediately so brand-new hex overlays are hit-testable
      // before the next Pixi render pass computes relativeGroupTransform.
      if (!layers.hexOverlays.renderGroup) {
        graphics.relativeGroupTransform.copyFrom(layers.hexOverlays.relativeGroupTransform);
      }
    }

    const entry: CachedHexOverlay = {
      graphics,
      points: hexPoints,
      center: hexWorldPos,
      highlight,
    };
    nextCache.set(key, entry);
    if (isHovered) {
      hoveredEntry = entry;
    }

    // Persistent cost badge for PvP forced retreat targets (no HOVER_BADGE_LABEL so clearHoverBadges leaves it intact).
    if (highlight.type === "pvp_retreat" && highlight.cost !== undefined && highlight.cost > 0) {
      decorations.push(...createCostBadgeElements(hexWorldPos, highlight, isNight));
    }

    // Add coordinate label if debug option is enabled
    if (showCoordinates) {
      const coordStyle = new TextStyle({
        fontSize: 12,
        fontWeight: "bold",
        fill: 0xffffff,
        stroke: { color: 0x000000, width: 3 },
      });
      const coordText = new Text({
        text: `${hex.coord.q},${hex.coord.r}`,
        style: coordStyle,
      });
      coordText.anchor.set(0.5, 0.5);
      // Offset up if tile names are also shown
      const coordY = showTileNames ? y - 12 : y;
      coordText.position.set(x, coordY);
      decorations.push(coordText);
    }

    // Add tile name label if debug option is enabled
    if (showTileNames && hex.tileId) {
      const tileStyle = new TextStyle({
        fontSize: 12,
        fontWeight: "bold",
        fill: 0xffff88,
        stroke: { color: 0x000000, width: 3 },
      });
      const tileText = new Text({
        text: hex.tileId,
        style: tileStyle,
      });
      tileText.anchor.set(0.5, 0.5);
      // Offset down if coordinates are also shown
      const tileY = showCoordinates ? y + 12 : y;
      tileText.position.set(x, tileY);
      decorations.push(tileText);
    }
  }

  overlayCacheByLayer.set(layers.hexOverlays, { entries: nextCache, isNight });

  for (const decoration of decorations) {
    layers.hexOverlays.addChild(decoration);
  }
  if (hoveredEntry) {
    appendHoverBadge(layers.hexOverlays, hoveredEntry.center, hoveredEntry.highlight, isNight);
  }
}
