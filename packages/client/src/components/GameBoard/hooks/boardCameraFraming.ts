/**
 * Initial camera framing and exploration bounds expansion for the PixiJS board.
 *
 * Ownership invariant: mutates only the passed `camera` state and `world`
 * visibility/alpha/transform without touching Pixi texture caches or React state.
 */

import type { Application, Container } from "pixi.js";
import type { HexCoord } from "@mage-knight/shared";
import type { ClientMapState } from "../../../rust";
import { applyCamera, clampCameraCenter } from "../pixi/camera";
import { calculateBounds, hexToPixel } from "../pixi/hexMath";
import type { ExploreTarget } from "../pixi/rendering";
import { CAMERA_MAX_ZOOM, HEX_SIZE, type CameraState } from "../pixi/types";
import { getTableUnit } from "../../../utils/tableLayout";

const GRID_PADDING = 400;
const TILE_PADDING = 450;

export interface InitializeBoardCameraParams {
  app: Application;
  world: Container;
  camera: CameraState;
  map: ClientMapState;
  exploreTargets: readonly ExploreTarget[];
  heroPosition: HexCoord | null;
  hideWorldForIntro: boolean;
}

/**
 * Compute initial camera zoom/bounds across all map hexes and explore targets,
 * center on the local hero (or bounds center if unplaced), and render the first frame.
 */
export function initializeBoardCamera({
  app,
  world,
  camera,
  map,
  exploreTargets,
  heroPosition,
  hideWorldForIntro,
}: InitializeBoardCameraParams): void {
  const hexes = Object.values(map.hexes);
  const hexPositions = hexes.map((h) => hexToPixel(h.coord));
  for (const target of exploreTargets) {
    hexPositions.push(hexToPixel(target.coord));
  }
  const currentBounds = calculateBounds(hexPositions);

  const paddedBounds = {
    minX: currentBounds.minX - GRID_PADDING,
    maxX: currentBounds.maxX + GRID_PADDING,
    minY: currentBounds.minY - GRID_PADDING,
    maxY: currentBounds.maxY + GRID_PADDING,
    width: currentBounds.width + GRID_PADDING * 2,
    height: currentBounds.height + GRID_PADDING * 2,
  };

  // Account for hex silhouettes around centers and keep northern enemy hexes clear of top/bottom HUD plates.
  const unit = getTableUnit({ width: app.screen.width, height: app.screen.height });
  const topSafeInset = Math.round(Math.max(48, unit * 4.5));
  const bottomSafeInset = Math.round(Math.max(128, app.screen.height * 0.22));
  const usableWidth = Math.max(200, app.screen.width - 32);
  const usableHeight = Math.max(200, app.screen.height - topSafeInset - bottomSafeInset);
  const visualBoundsWidth = currentBounds.width + HEX_SIZE * Math.sqrt(3);
  const visualBoundsHeight = currentBounds.height + HEX_SIZE * 2;

  const minZoomX = app.screen.width / paddedBounds.width;
  const minZoomY = app.screen.height / paddedBounds.height;
  const dynamicMinZoom = Math.max(minZoomX, minZoomY) * 0.6;
  const scaleX = usableWidth / visualBoundsWidth;
  const scaleY = usableHeight / visualBoundsHeight;
  const fitZoom = Math.min(scaleX, scaleY) * 0.92;
  const initialZoom = Math.max(
    dynamicMinZoom,
    Math.min(fitZoom, CAMERA_MAX_ZOOM)
  );

  camera.minZoom = dynamicMinZoom;
  camera.targetZoom = initialZoom;
  camera.zoom = initialZoom;
  camera.bounds = {
    minX: paddedBounds.minX,
    maxX: paddedBounds.maxX,
    minY: paddedBounds.minY,
    maxY: paddedBounds.maxY,
  };
  camera.screenWidth = app.screen.width;
  camera.screenHeight = app.screen.height;

  const initialPos = heroPosition
    ? hexToPixel(heroPosition)
    : {
        x: currentBounds.minX + currentBounds.width / 2,
        y: currentBounds.minY + currentBounds.height / 2,
      };
  camera.targetCenter = { ...initialPos };

  clampCameraCenter(camera);

  camera.center = { ...camera.targetCenter };

  applyCamera(app, world, camera);
  world.visible = true;

  if (hideWorldForIntro) {
    world.alpha = 0;
  }

  app.renderer.render(app.stage);
}

/**
 * Expand `camera.bounds` around newly explored tile centers so the player can
 * immediately pan to revealed areas.
 */
export function expandCameraBoundsForTiles(
  camera: CameraState,
  tiles: readonly ClientMapState["tiles"][number][]
): void {
  for (const tile of tiles) {
    const tileCenter = hexToPixel(tile.centerCoord);
    camera.bounds.minX = Math.min(camera.bounds.minX, tileCenter.x - TILE_PADDING);
    camera.bounds.maxX = Math.max(camera.bounds.maxX, tileCenter.x + TILE_PADDING);
    camera.bounds.minY = Math.min(camera.bounds.minY, tileCenter.y - TILE_PADDING);
    camera.bounds.maxY = Math.max(camera.bounds.maxY, tileCenter.y + TILE_PADDING);
  }
}
