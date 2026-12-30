/** The engine's example map for a scenario, drawn from the real map tiles with cartographic framing. */

import { memo, useMemo, type ReactNode } from "react";
import {
  MAP_SHAPE_OPEN,
  MAP_SHAPE_OPEN3,
  MAP_SHAPE_OPEN4,
  MAP_SHAPE_OPEN5,
  MAP_SHAPE_PREDEFINED,
  MAP_SHAPE_WEDGE,
  type MapShapeId,
} from "@mage-knight/shared";
import { getTileImageUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import type { MapShape } from "../../rust/generated/MapShape";
import type { ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import { hexToPixel } from "../GameBoard/pixi/hexMath";
import { get7HexClusterVertices } from "../GameBoard/pixi/particles/outlineTracers";
import { HEX_SIZE, TILE_HEIGHT, TILE_WIDTH } from "../GameBoard/pixi/types";
import {
  TILE_STARTING_A,
  WEDGE_UPRIGHT_ROTATION_DEG,
  WEDGE_UPRIGHT_ROTATION_RAD,
  getPreviewBoundaryRays,
  getPreviewGhostSlots,
  isCityTileId,
  isCountrysideTileId,
  isStartingTileId,
  normalizeMapShapeId,
} from "./customMapPreview";

/** Small maps stay small: the frame never zooms in past a full solo map. */
const MIN_FRAME_WIDTH = TILE_WIDTH * 3.1;
const MIN_FRAME_HEIGHT = TILE_HEIGHT * 4.6;
const FRAME_PADDING = TILE_WIDTH * 0.28;
const BOUNDARY_RAY_OFFSET = TILE_WIDTH * 0.56;
const BOUNDARY_RAY_LEAD_IN = TILE_WIDTH * 0.34;
const BOUNDARY_RAY_OVERSHOOT = TILE_WIDTH * 0.42;

const CLUSTER_VERTICES = get7HexClusterVertices(HEX_SIZE);
const CARTOGRAPHY_CORNERS = ["tl", "tr", "bl", "br"] as const;

export interface MapPreviewViewBox {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly centerX: number;
  readonly centerY: number;
  readonly rotationDeg: number;
  readonly value: string;
}

export interface MapPreviewCaption {
  readonly shapeLabel: string;
  readonly tileCount: number;
  readonly breakdown: string;
}

function rotateXY(x: number, y: number, rad: number): { readonly x: number; readonly y: number } {
  if (rad === 0) return { x, y };
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);
  return {
    x: x * cos - y * sin,
    y: x * sin + y * cos,
  };
}

function inferMapShape(tiles: readonly ScenarioMapTile[], explicitShape?: MapShape): MapShape | undefined {
  if (explicitShape) return explicitShape;
  const firstTileId = tiles[0]?.tileId;
  if (firstTileId === TILE_STARTING_A) return MAP_SHAPE_WEDGE;
  return undefined;
}

function formatMapShapeLabel(shape?: MapShape): string {
  switch (shape) {
    case MAP_SHAPE_WEDGE:
      return "Wedge";
    case MAP_SHAPE_OPEN3:
      return "Open 3";
    case MAP_SHAPE_OPEN4:
      return "Open 4";
    case MAP_SHAPE_OPEN5:
    case MAP_SHAPE_OPEN:
      return "Open 5";
    case MAP_SHAPE_PREDEFINED:
      return "Predefined";
    default:
      return "Map";
  }
}

export function buildMapPreviewCaption(
  tiles: readonly ScenarioMapTile[],
  mapShape?: MapShape
): MapPreviewCaption {
  let countryside = 0;
  let core = 0;
  let cities = 0;
  for (const tile of tiles) {
    if (isStartingTileId(tile.tileId)) continue;
    if (isCountrysideTileId(tile.tileId)) {
      countryside += 1;
    } else if (isCityTileId(tile.tileId)) {
      cities += 1;
    } else {
      core += 1;
    }
  }
  const parts: string[] = [];
  if (countryside > 0) parts.push(`${countryside} Countryside`);
  if (core > 0) parts.push(`${core} Core`);
  if (cities > 0) parts.push(`${cities} ${cities === 1 ? "City" : "Cities"}`);

  return {
    shapeLabel: formatMapShapeLabel(inferMapShape(tiles, mapShape)),
    tileCount: tiles.length,
    breakdown: parts.join(" · "),
  };
}

/**
 * Compute symmetrically centered SVG viewBox bounds after applying upright Wedge
 * rotation (`-19.1066°`) for Wedge maps and `0°` for Open / Predefined maps.
 */
export function computeMapPreviewViewBox(
  tiles: readonly ScenarioMapTile[],
  mapShape?: MapShape
): MapPreviewViewBox {
  const effectiveShape = inferMapShape(tiles, mapShape);
  const isWedge = effectiveShape === MAP_SHAPE_WEDGE;
  const rotationRad = isWedge ? WEDGE_UPRIGHT_ROTATION_RAD : 0;
  const rotationDeg = isWedge ? WEDGE_UPRIGHT_ROTATION_DEG : 0;

  if (tiles.length === 0) {
    return {
      x: -MIN_FRAME_WIDTH / 2,
      y: -MIN_FRAME_HEIGHT / 2,
      width: MIN_FRAME_WIDTH,
      height: MIN_FRAME_HEIGHT,
      centerX: 0,
      centerY: 0,
      rotationDeg,
      value: `${-MIN_FRAME_WIDTH / 2} ${-MIN_FRAME_HEIGHT / 2} ${MIN_FRAME_WIDTH} ${MIN_FRAME_HEIGHT}`,
    };
  }

  let minX = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;

  const halfW = TILE_WIDTH / 2;
  const halfH = TILE_HEIGHT / 2;

  for (const tile of tiles) {
    const center = hexToPixel(tile.center);
    const corners = [
      { x: center.x - halfW, y: center.y - halfH },
      { x: center.x + halfW, y: center.y - halfH },
      { x: center.x + halfW, y: center.y + halfH },
      { x: center.x - halfW, y: center.y + halfH },
    ];
    for (const corner of corners) {
      const rotated = rotateXY(corner.x, corner.y, rotationRad);
      if (rotated.x < minX) minX = rotated.x;
      if (rotated.x > maxX) maxX = rotated.x;
      if (rotated.y < minY) minY = rotated.y;
      if (rotated.y > maxY) maxY = rotated.y;
    }
  }

  const rawMinX = minX - FRAME_PADDING;
  const rawMaxX = maxX + FRAME_PADDING;
  const rawMinY = minY - FRAME_PADDING;
  const rawMaxY = maxY + FRAME_PADDING;
  const width = Math.max(rawMaxX - rawMinX, MIN_FRAME_WIDTH);
  const height = Math.max(rawMaxY - rawMinY, MIN_FRAME_HEIGHT);
  const centerX = (rawMinX + rawMaxX) / 2;
  const centerY = (rawMinY + rawMaxY) / 2;
  const x = centerX - width / 2;
  const y = centerY - height / 2;

  return {
    x,
    y,
    width,
    height,
    centerX,
    centerY,
    rotationDeg,
    value: `${x} ${y} ${width} ${height}`,
  };
}

function buildClusterPolygonPoints(cx: number, cy: number): string {
  return CLUSTER_VERTICES.map((v) => `${(cx + v.x).toFixed(1)},${(cy + v.y).toFixed(1)}`).join(" ");
}

interface ScenarioMapCanvasProps {
  readonly tiles: readonly ScenarioMapTile[];
  readonly effectiveShape?: MapShape;
}

/**
 * Memoized SVG cartography layer decoupled from overlay `children` (such as
 * `VariantDetailCard`) so variant hovers, pins, and non-map toggles never
 * recompute rotated map geometry or re-render the SVG tile DOM.
 */
const ScenarioMapCanvas = memo(function ScenarioMapCanvas({
  tiles,
  effectiveShape,
}: ScenarioMapCanvasProps) {
  const normalizedShape: MapShapeId | null = effectiveShape
    ? normalizeMapShapeId(effectiveShape)
    : null;

  const placed = useMemo(
    () => tiles.map(({ tileId, center }) => ({ tileId, center, ...hexToPixel(center) })),
    [tiles]
  );

  const viewBox = useMemo(
    () => computeMapPreviewViewBox(tiles, effectiveShape),
    [tiles, effectiveShape]
  );

  const caption = useMemo(
    () => buildMapPreviewCaption(tiles, effectiveShape),
    [tiles, effectiveShape]
  );

  const ghostPolygons = useMemo(() => {
    if (!normalizedShape) return [];
    return getPreviewGhostSlots(normalizedShape, tiles).map((coord) => {
      const pos = hexToPixel(coord);
      return {
        key: `${coord.q},${coord.r}`,
        points: buildClusterPolygonPoints(pos.x, pos.y),
      };
    });
  }, [normalizedShape, tiles]);

  const boundaryLines = useMemo(() => {
    if (!normalizedShape) return [];
    return getPreviewBoundaryRays(normalizedShape, tiles).map((ray) => {
      const p0 = hexToPixel(ray.from);
      const p1 = hexToPixel(ray.to);
      const dx = p1.x - p0.x;
      const dy = p1.y - p0.y;
      const len = Math.hypot(dx, dy) || 1;
      const ux = dx / len;
      const uy = dy / len;
      // Outward normal: in screen coords (Y down), left of upward vector is (uy, -ux),
      // right of upward vector is (-uy, ux).
      const nx = ray.side === "left" ? uy : -uy;
      const ny = ray.side === "left" ? -ux : ux;
      const ox = nx * BOUNDARY_RAY_OFFSET;
      const oy = ny * BOUNDARY_RAY_OFFSET;
      return {
        side: ray.side,
        x1: p0.x - ux * BOUNDARY_RAY_LEAD_IN + ox,
        y1: p0.y - uy * BOUNDARY_RAY_LEAD_IN + oy,
        x2: p1.x + ux * BOUNDARY_RAY_OVERSHOOT + ox,
        y2: p1.y + uy * BOUNDARY_RAY_OVERSHOOT + oy,
      };
    });
  }, [normalizedShape, tiles]);

  const { portalTile, cityTiles } = useMemo(
    () => ({
      portalTile: placed.find((tile) => tile.center.q === 0 && tile.center.r === 0),
      cityTiles: placed.filter((tile) => isCityTileId(tile.tileId)),
    }),
    [placed]
  );

  return (
    <>
      {CARTOGRAPHY_CORNERS.map((corner) => (
        <img
          key={corner}
          className={`setup-map-corner setup-map-corner--${corner}`}
          data-testid={`map-cartography-corner-${corner}`}
          src={UI_ART.mapCartographyCorner}
          alt=""
          aria-hidden="true"
        />
      ))}

      <div
        className="setup-map-caption"
        data-testid="map-cartography-caption"
        aria-hidden="true"
      >
        <span className="setup-map-caption__primary">
          {`${caption.shapeLabel} · ${caption.tileCount} ${caption.tileCount === 1 ? "tile" : "tiles"}`}
        </span>
        {caption.breakdown && (
          <span className="setup-map-caption__breakdown">{caption.breakdown}</span>
        )}
      </div>

      <img
        className="setup-adventure__compass"
        src={UI_ART.brassCompassRose}
        alt=""
        aria-hidden="true"
      />
      <svg
        className="setup-adventure__map"
        viewBox={viewBox.value}
        preserveAspectRatio="xMidYMid meet"
        data-rotation-deg={viewBox.rotationDeg.toFixed(4)}
        aria-hidden="true"
      >
        <g
          data-testid="map-preview-root"
          transform={viewBox.rotationDeg !== 0 ? `rotate(${viewBox.rotationDeg})` : undefined}
        >
          {(boundaryLines.length > 0 || ghostPolygons.length > 0) && (
            <g className="setup-map__cartography-under">
              {boundaryLines.map((line) => (
                <line
                  key={line.side}
                  className="setup-map__boundary-ray"
                  data-testid={`map-boundary-ray-${line.side}`}
                  x1={line.x1}
                  y1={line.y1}
                  x2={line.x2}
                  y2={line.y2}
                />
              ))}
              {ghostPolygons.map((ghost) => (
                <polygon
                  key={ghost.key}
                  className="setup-map__ghost-slot"
                  data-testid="map-ghost-slot"
                  points={ghost.points}
                />
              ))}
            </g>
          )}

          {placed.map((tile) => (
            <image
              key={tile.tileId}
              href={getTileImageUrl(tile.tileId)}
              x={tile.x - TILE_WIDTH / 2}
              y={tile.y - TILE_HEIGHT / 2}
              width={TILE_WIDTH}
              height={TILE_HEIGHT}
            />
          ))}

          <g className="setup-map__cartography-over">
            {portalTile && (
              <g data-testid="map-portal-ring">
                <circle
                  className="setup-map__portal-ring-casing"
                  cx={portalTile.x}
                  cy={portalTile.y}
                  r={HEX_SIZE * 0.68}
                />
                <circle
                  className="setup-map__portal-ring"
                  cx={portalTile.x}
                  cy={portalTile.y}
                  r={HEX_SIZE * 0.68}
                />
              </g>
            )}
            {cityTiles.map((city) => (
              <g key={`city-ring-${city.tileId}`} data-testid="map-city-ring">
                <circle
                  className="setup-map__city-ring-casing"
                  cx={city.x}
                  cy={city.y}
                  r={HEX_SIZE * 0.86}
                />
                <circle
                  className="setup-map__city-ring"
                  cx={city.x}
                  cy={city.y}
                  r={HEX_SIZE * 0.86}
                />
              </g>
            ))}
          </g>
        </g>
      </svg>
    </>
  );
});

export const ScenarioMapPreview = memo(function ScenarioMapPreview({
  tiles,
  mapShape,
  children,
}: {
  readonly tiles: readonly ScenarioMapTile[];
  readonly mapShape?: MapShape;
  readonly children?: ReactNode;
}) {
  const effectiveShape = inferMapShape(tiles, mapShape);

  return (
    <div
      className="setup-adventure__map-frame"
      data-map-shape={effectiveShape ?? "unknown"}
    >
      <ScenarioMapCanvas tiles={tiles} effectiveShape={effectiveShape} />
      {children}
    </div>
  );
});
