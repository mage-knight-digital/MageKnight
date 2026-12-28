/**
 * The two corner plates (hero mat, turn controls) are sized in one unit that
 * follows the window. Must match --table-unit in styles/index.css.
 */

import type { Viewport } from "../components/CardInteraction/cardStageGeometry";

const TABLE_UNIT_MIN = 11;
const TABLE_UNIT_MAX = 20;
const TABLE_UNIT_WIDTH_SHARE = 0.01111;
const TABLE_UNIT_HEIGHT_SHARE = 0.01778;

/** Width of a corner plate, in table units. Matches .hero-mat and .turn-plate. */
const CORNER_PLATE_UNITS = 25;
/**
 * Cap the corner plate unit on large/ultrawide displays so HeroMat and TurnPlate
 * never exceed 390px each (15.6px * 25), freeing +180px for the center hand fan at 1920x1080.
 * Must stay in exact lockstep with `font-size: min(var(--table-unit), 15.6px)` in HeroMat.css & TurnActions.css.
 */
export const CORNER_PLATE_MAX_UNIT = 15.6;
export const CORNER_PLATE_MAX_WIDTH = CORNER_PLATE_MAX_UNIT * CORNER_PLATE_UNITS;

export function getTableUnit(viewport: Viewport): number {
  const preferred = Math.min(viewport.width * TABLE_UNIT_WIDTH_SHARE, viewport.height * TABLE_UNIT_HEIGHT_SHARE);
  return Math.min(Math.max(preferred, TABLE_UNIT_MIN), TABLE_UNIT_MAX);
}

/** Font-size unit used inside HeroMat and TurnPlate (capped on ultrawide displays). */
export function getCornerPlateUnit(viewport: Viewport): number {
  return Math.min(getTableUnit(viewport), CORNER_PLATE_MAX_UNIT);
}

/** Rendered pixel width of each corner plate (HeroMat / TurnPlate). */
export function getCornerPlateWidth(viewport: Viewport): number {
  return getCornerPlateUnit(viewport) * CORNER_PLATE_UNITS;
}

/** The stretch of table between the corner plates, where the hand and the played cards lie. */
export function getTableMiddle(viewport: Viewport): { readonly left: number; readonly width: number } {
  const plate = getCornerPlateWidth(viewport);
  return { left: plate, width: Math.max(viewport.width - plate * 2, 0) };
}
