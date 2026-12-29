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
import { measureTopHudMetrics } from "../../../utils/topGapLayout";

const GRID_PADDING = 400;
const TILE_PADDING = 450;
const CAMERA_MIN_ZOOM_MARGIN = 0.85;
const TOP_HUD_CLEARANCE_PX = 12;

/**
 * Compute dynamic minimum zoom allowing the player to zoom out enough to frame the
 * entire explored map bounds cleanly on any aspect ratio (including 1280x600 & 960x640).
 */
export function computeCameraMinZoom(
  screenWidth: number,
  screenHeight: number,
  bounds: CameraState["bounds"],
): number {
  const boundsW = Math.max(1, bounds.maxX - bounds.minX);
  const boundsH = Math.max(1, bounds.maxY - bounds.minY);
  const safeW = Math.max(1, screenWidth);
  const safeH = Math.max(1, screenHeight);
  return Math.min(safeW / boundsW, safeH / boundsH) * CAMERA_MIN_ZOOM_MARGIN;
}

/**
 * Synchronize camera viewport dimensions, dynamic minZoom, and clamped center when
 * the Pixi canvas resizes so wheel zoom-out always fits the explored map.
 */
export function syncCameraOnResize(
  camera: CameraState,
  screenWidth: number,
  screenHeight: number,
): void {
  if (screenWidth <= 0 || screenHeight <= 0) return;
  camera.screenWidth = screenWidth;
  camera.screenHeight = screenHeight;
  camera.minZoom = computeCameraMinZoom(screenWidth, screenHeight, camera.bounds);
  camera.targetZoom = Math.max(camera.minZoom, Math.min(CAMERA_MAX_ZOOM, camera.targetZoom));
  camera.zoom = Math.max(camera.minZoom, Math.min(CAMERA_MAX_ZOOM, camera.zoom));
  clampCameraCenter(camera);
}

export interface InitializeBoardCameraParams {
  app: Application;
  world: Container;
  camera: CameraState;
  map: ClientMapState;
  exploreTargets: readonly ExploreTarget[];
  heroPosition: HexCoord | null;
  hideWorldForIntro: boolean;
  /** Optional extra bottom inset (px) reserved for overlays such as the played-cards tray. */
  bottomClearancePx?: number;
}

/**
 * Compute initial camera zoom/bounds across all map hexes and explore targets,
 * center within the usable viewport band between top HUD and bottom plates/tray,
 * and render the first frame.
 */
export function initializeBoardCamera({
  app,
  world,
  camera,
  map,
  exploreTargets,
  heroPosition,
  hideWorldForIntro,
  bottomClearancePx = 0,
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

  // Account for hex silhouettes around centers and keep northern enemy hexes clear of actual top HUD plates.
  const unit = getTableUnit({ width: app.screen.width, height: app.screen.height });
  const measuredTopHud =
    typeof document !== "undefined"
      ? measureTopHudMetrics(app.screen.width, app.screen.height)
      : null;
  const measuredTopBottom = measuredTopHud
    ? Math.max(measuredTopHud.plateBottom, measuredTopHud.utilsBottom, measuredTopHud.sourceBottom)
    : 0;
  const topSafeInset = Math.max(
    Math.round(Math.max(48, unit * 4.5)),
    measuredTopBottom > 0 ? measuredTopBottom + TOP_HUD_CLEARANCE_PX : 0,
  );
  const baseBottomInset = Math.round(Math.max(128, app.screen.height * 0.22));
  const bottomSafeInset = Math.max(baseBottomInset, bottomClearancePx);
  const usableWidth = Math.max(200, app.screen.width - 32);
  const usableHeight = Math.max(200, app.screen.height - topSafeInset - bottomSafeInset);
  const visualBoundsWidth = currentBounds.width + HEX_SIZE * Math.sqrt(3);
  const visualBoundsHeight = currentBounds.height + HEX_SIZE * 2;

  const dynamicMinZoom = computeCameraMinZoom(app.screen.width, app.screen.height, paddedBounds);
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

  const boundsCenter = {
    x: currentBounds.minX + currentBounds.width / 2,
    y: currentBounds.minY + currentBounds.height / 2,
  };
  const heroPos = heroPosition ? hexToPixel(heroPosition) : boundsCenter;
  const focalX = heroPos.x + (boundsCenter.x - heroPos.x) * 0.25;
  const focalY = heroPos.y + (boundsCenter.y - heroPos.y) * 0.35;
  const usableCenterY = topSafeInset + usableHeight / 2;
  const verticalShiftWorld = (app.screen.height / 2 - usableCenterY) / initialZoom;
  const desiredCenterY = focalY + verticalShiftWorld;
  const halfVisibleH = app.screen.height / (2 * initialZoom);

  camera.bounds.minY = Math.min(camera.bounds.minY, desiredCenterY - halfVisibleH - 16);
  camera.bounds.maxY = Math.max(camera.bounds.maxY, desiredCenterY + halfVisibleH + 16);

  camera.targetCenter = {
    x: focalX,
    y: desiredCenterY,
  };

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
 * Gently nudge camera target upward on screen when a bottom overlay (e.g. the
 * played-cards tray) would otherwise park directly over the local hero's hex.
 */
export function adjustCameraForBottomClearance({
  app,
  world,
  camera,
  heroPosition,
  bottomTrayTopY,
  paddingPx = 16,
  instant = false,
}: {
  app: Application;
  world: Container;
  camera: CameraState;
  heroPosition: HexCoord;
  bottomTrayTopY: number;
  paddingPx?: number;
  instant?: boolean;
}): boolean {
  if (camera.isPanning) return false;
  const safeZoom = Math.max(camera.zoom, 0.1);
  camera.screenWidth = app.screen.width;
  camera.screenHeight = app.screen.height;
  const heroWorld = hexToPixel(heroPosition);
  const currentHeroBottomY = world.toGlobal({ x: heroWorld.x, y: heroWorld.y + HEX_SIZE }).y;
  const targetHeroBottomY =
    camera.screenHeight / 2 + (heroWorld.y + HEX_SIZE - camera.targetCenter.y) * safeZoom;
  const heroBottomScreenY = Math.max(currentHeroBottomY, targetHeroBottomY);
  const maxAllowedBottomY = bottomTrayTopY - paddingPx;
  const overlapPx = heroBottomScreenY - maxAllowedBottomY;
  if (overlapPx <= 1) return false;

  const desiredCenterY = camera.targetCenter.y + overlapPx / safeZoom;
  const halfVisibleH = camera.screenHeight / (2 * safeZoom);
  // Expand vertical pan headroom when the hero stands on the southern rim so clampCameraCenter preserves the lift.
  camera.bounds.minY = Math.min(camera.bounds.minY, desiredCenterY - halfVisibleH - 16);
  camera.bounds.maxY = Math.max(camera.bounds.maxY, desiredCenterY + halfVisibleH + 16);
  camera.targetCenter.y = desiredCenterY;
  clampCameraCenter(camera);
  if (instant) {
    camera.center.y = camera.targetCenter.y;
    applyCamera(app, world, camera);
  }
  return true;
}

/**
 * Expand `camera.bounds` around newly explored tile centers, recompute `camera.minZoom`,
 * and re-clamp the camera center so the player can immediately pan and zoom out across the full map.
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
  camera.minZoom = computeCameraMinZoom(camera.screenWidth, camera.screenHeight, camera.bounds);
  clampCameraCenter(camera);
}
