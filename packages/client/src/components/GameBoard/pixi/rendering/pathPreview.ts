/**
 * Cartographic path preview rendering for PixiJS hex grid
 *
 * Renders an ink-cased burnished cartographer's route with:
 * - Dark ink casing + burnished gold-cream (Day) / pale moon-gold (Night) / ember terracotta (combat) stroke
 * - Gentle quadratic corner smoothing for multi-step routes
 * - Waypoint pips at intermediate hexes and an origin anchor
 * - Ink-cased compass arrowhead at the destination hex
 */

import { Graphics } from "pixi.js";
import type { HexCoord } from "@mage-knight/shared";
import { hexToPixel } from "../hexMath";
import type { PixelPosition, WorldLayers } from "../types";
import { getCartographicPalette } from "./cartographicPalette";

const ARROW_LENGTH = 15;
const ARROW_HALF_WIDTH = 7.5;
const ARROW_BACK_NOTCH = 4;

/** Trace a smooth cartographic path through hex centers (straight for 2 points, quadratic corner easing for 3+). */
function traceCartographicRoute(graphics: Graphics, points: readonly PixelPosition[]): void {
  const first = points[0];
  if (!first) return;

  graphics.moveTo(first.x, first.y);
  if (points.length === 2) {
    const second = points[1];
    if (second) graphics.lineTo(second.x, second.y);
    return;
  }

  for (let i = 1; i < points.length - 1; i++) {
    const curr = points[i];
    const next = points[i + 1];
    if (!curr || !next) continue;
    const midX = (curr.x + next.x) / 2;
    const midY = (curr.y + next.y) / 2;
    graphics.quadraticCurveTo(curr.x, curr.y, midX, midY);
  }

  const last = points[points.length - 1];
  if (last) graphics.lineTo(last.x, last.y);
}

/**
 * Render cartographic path preview line with waypoint pips and compass arrowhead.
 *
 * @param layers - World layer containers
 * @param path - Array of hex coordinates forming the path
 * @param isTerminal - Whether the path ends at a terminal (combat) hex
 * @param isNight - Whether Night palette is active
 */
export function renderPathPreview(
  layers: WorldLayers,
  path: HexCoord[],
  isTerminal: boolean,
  isNight: boolean = false
): void {
  if (path.length < 2) {
    for (const child of layers.pathPreview.removeChildren()) {
      child.destroy({ children: true });
    }
    return;
  }

  // Reuse existing path-line Graphics in place on hex-to-hex hover transitions so
  // sweeping across reachable hexes avoids Graphics object & GPU buffer churn.
  let graphics: Graphics | null = null;
  for (const child of [...layers.pathPreview.children]) {
    if (!graphics && child instanceof Graphics && child.label === "path-line" && !child.destroyed) {
      graphics = child;
    } else {
      layers.pathPreview.removeChild(child);
      child.destroy({ children: true });
    }
  }
  const isNew = graphics === null;
  if (!graphics) {
    graphics = new Graphics();
    graphics.label = "path-line";
    graphics.eventMode = "none";
  } else {
    graphics.clear();
  }

  const palette = getCartographicPalette(isNight);
  const lineColor = isTerminal ? palette.terminal : palette.pathLine;

  const points = path.map((coord) => hexToPixel(coord));
  const firstPoint = points[0];
  const lastPoint = points[points.length - 1];
  const prevPoint = points[points.length - 2];
  if (!firstPoint || !lastPoint || !prevPoint) {
    if (isNew) graphics.destroy();
    return;
  }

  // Pull route line slightly back from arrowhead tip so ink casing stays crisp behind the dart.
  const angle = Math.atan2(lastPoint.y - prevPoint.y, lastPoint.x - prevPoint.x);
  const lineEnd: PixelPosition = {
    x: lastPoint.x - (ARROW_LENGTH - ARROW_BACK_NOTCH) * Math.cos(angle),
    y: lastPoint.y - (ARROW_LENGTH - ARROW_BACK_NOTCH) * Math.sin(angle),
  };
  const routePoints: PixelPosition[] = [...points.slice(0, -1), lineEnd];

  // Outer dark map-ink casing
  traceCartographicRoute(graphics, routePoints);
  graphics.stroke({ color: palette.inkHalo, width: 8, alpha: 0.72, cap: "round", join: "round" });

  // Inner burnished gold-cream / moon-gold / ember path stroke
  traceCartographicRoute(graphics, routePoints);
  graphics.stroke({ color: lineColor, width: 3.8, alpha: 0.98, cap: "round", join: "round" });

  // Origin anchor pip
  graphics.circle(firstPoint.x, firstPoint.y, 5);
  graphics.fill({ color: palette.inkHalo, alpha: 0.85 });
  graphics.circle(firstPoint.x, firstPoint.y, 3);
  graphics.fill({ color: lineColor, alpha: 0.96 });

  // Intermediate waypoint pips at each hex along multi-hop routes
  for (let i = 1; i < points.length - 1; i++) {
    const pt = points[i];
    if (!pt) continue;
    graphics.circle(pt.x, pt.y, 5.5);
    graphics.fill({ color: palette.inkHalo, alpha: 0.85 });
    graphics.circle(pt.x, pt.y, 3.3);
    graphics.fill({ color: palette.pathWaypointFill, alpha: 0.98 });
  }

  // Ink-cased filled compass arrowhead at destination
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  const tipX = lastPoint.x;
  const tipY = lastPoint.y;
  const baseX = tipX - ARROW_LENGTH * cos;
  const baseY = tipY - ARROW_LENGTH * sin;
  const notchX = tipX - (ARROW_LENGTH - ARROW_BACK_NOTCH) * cos;
  const notchY = tipY - (ARROW_LENGTH - ARROW_BACK_NOTCH) * sin;
  const leftX = baseX - ARROW_HALF_WIDTH * sin;
  const leftY = baseY + ARROW_HALF_WIDTH * cos;
  const rightX = baseX + ARROW_HALF_WIDTH * sin;
  const rightY = baseY - ARROW_HALF_WIDTH * cos;

  graphics
    .poly([tipX, tipY, leftX, leftY, notchX, notchY, rightX, rightY])
    .fill({ color: lineColor, alpha: 0.98 })
    .stroke({ color: palette.inkHalo, width: 2.4, alpha: 0.88, join: "round" });

  if (isNew) {
    layers.pathPreview.addChild(graphics);
  }
}
