/**
 * Lost Legion wall edge rendering and wall-adjacency queries for the PixiJS hex grid.
 *
 * Lost Legion tile PNGs already depict the stone wall artwork, so this layer draws a
 * subtle aligned edge accent along each canonical `HexEdge` in `map.walls` using
 * `DIRECTION_TO_EDGE_VERTICES`, `getHexVertices`, and `rotatePoint` so walls stay
 * crisp at all zoom levels and in sprite-less views without obscuring tile art.
 */

import { Graphics } from "pixi.js";
import {
  HEX_DIRECTIONS,
  getNeighbor,
  hexKey,
  type HexCoord,
} from "@mage-knight/shared";
import type { HexEdge } from "../../../../rust";
import { getHexVertices, hexToPixel, rotatePoint } from "../hexMath";
import { HEX_SIZE, type PixelPosition, type WorldLayers } from "../types";
import { DIRECTION_TO_EDGE_VERTICES } from "./boundaryOutline";

export const WALL_GRAPHICS_LABEL = "map-walls";

const WALL_SHADOW_COLOR = 0x1b1510;
const WALL_ACCENT_COLOR = 0xd6b57c;
const WALL_HIGHLIGHT_COLOR = 0xf4e2bd;

export interface WallEdgeSegment {
  readonly start: PixelPosition;
  readonly end: PixelPosition;
  readonly edge: HexEdge;
}

function coordsEqual(a: HexCoord, b: HexCoord): boolean {
  return a.q === b.q && a.r === b.r;
}

function findNeighborDirectionIndex(from: HexCoord, to: HexCoord): number {
  for (let i = 0; i < HEX_DIRECTIONS.length; i++) {
    const dir = HEX_DIRECTIONS[i];
    if (!dir) continue;
    const neighbor = getNeighbor(from, dir);
    if (coordsEqual(neighbor, to)) {
      return i;
    }
  }
  return -1;
}

/**
 * Check whether an undirected wall edge separates two adjacent hexes.
 */
export function hasWallBetween(
  walls: readonly HexEdge[] | null | undefined,
  a: HexCoord | null | undefined,
  b: HexCoord | null | undefined
): boolean {
  if (!walls || walls.length === 0 || !a || !b) return false;
  if (findNeighborDirectionIndex(a, b) === -1) return false;

  return walls.some(
    (edge) =>
      (coordsEqual(edge.a, a) && coordsEqual(edge.b, b)) ||
      (coordsEqual(edge.a, b) && coordsEqual(edge.b, a))
  );
}

/**
 * Compute world-space pixel segments for all valid adjacent wall edges.
 * Skips any edge whose endpoints are both currently excluded (e.g. mid-reveal tile).
 */
export function computeWallEdgeSegments(
  walls: readonly HexEdge[] | null | undefined,
  excludeHexKeys?: ReadonlySet<string>
): WallEdgeSegment[] {
  if (!walls || walls.length === 0) return [];

  const hexVertices = getHexVertices(HEX_SIZE);
  const segments: WallEdgeSegment[] = [];

  for (const edge of walls) {
    if (
      excludeHexKeys &&
      (excludeHexKeys.has(hexKey(edge.a)) || excludeHexKeys.has(hexKey(edge.b)))
    ) {
      continue;
    }

    const dirIndex = findNeighborDirectionIndex(edge.a, edge.b);
    if (dirIndex === -1) continue;

    const vertexIndices = DIRECTION_TO_EDGE_VERTICES[dirIndex];
    if (!vertexIndices) continue;

    const [v1Idx, v2Idx] = vertexIndices;
    const v1 = hexVertices[v1Idx];
    const v2 = hexVertices[v2Idx];
    if (!v1 || !v2) continue;

    const center = hexToPixel(edge.a);
    const r1 = rotatePoint(v1.x, v1.y);
    const r2 = rotatePoint(v2.x, v2.y);

    segments.push({
      start: { x: center.x + r1.x, y: center.y + r1.y },
      end: { x: center.x + r2.x, y: center.y + r2.y },
      edge,
    });
  }

  return segments;
}

/**
 * Render aligned edge accents for all wall edges on `layers.walls`.
 */
export function renderWalls(
  layers: WorldLayers,
  walls: readonly HexEdge[] | null | undefined,
  excludeHexKeys?: ReadonlySet<string>
): void {
  const removed = layers.walls.removeChildren();
  for (const child of removed) {
    child.destroy({ children: true });
  }

  const segments = computeWallEdgeSegments(walls, excludeHexKeys);
  if (segments.length === 0) return;

  const graphics = new Graphics();
  graphics.label = WALL_GRAPHICS_LABEL;
  graphics.eventMode = "none";

  // Subtle dark stone backing so the wall edge stays legible over bright terrain.
  for (const seg of segments) {
    graphics.moveTo(seg.start.x, seg.start.y);
    graphics.lineTo(seg.end.x, seg.end.y);
  }
  graphics.stroke({ color: WALL_SHADOW_COLOR, width: 7, alpha: 0.45, cap: "round" });

  // Warm parchment-stone edge accent.
  for (const seg of segments) {
    graphics.moveTo(seg.start.x, seg.start.y);
    graphics.lineTo(seg.end.x, seg.end.y);
  }
  graphics.stroke({ color: WALL_ACCENT_COLOR, width: 3.5, alpha: 0.72, cap: "round" });

  // Crisp inner highlight line + small turret caps at each corner vertex.
  for (const seg of segments) {
    graphics.moveTo(seg.start.x, seg.start.y);
    graphics.lineTo(seg.end.x, seg.end.y);
  }
  graphics.stroke({ color: WALL_HIGHLIGHT_COLOR, width: 1.25, alpha: 0.65, cap: "round" });

  for (const seg of segments) {
    graphics.circle(seg.start.x, seg.start.y, 3.5);
    graphics.circle(seg.end.x, seg.end.y, 3.5);
  }
  graphics.fill({ color: WALL_ACCENT_COLOR, alpha: 0.78 });
  graphics.stroke({ color: WALL_SHADOW_COLOR, width: 1, alpha: 0.55 });

  layers.walls.addChild(graphics);
}
