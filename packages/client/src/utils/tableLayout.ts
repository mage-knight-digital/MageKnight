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

export function getTableUnit(viewport: Viewport): number {
  const preferred = Math.min(viewport.width * TABLE_UNIT_WIDTH_SHARE, viewport.height * TABLE_UNIT_HEIGHT_SHARE);
  return Math.min(Math.max(preferred, TABLE_UNIT_MIN), TABLE_UNIT_MAX);
}

/** The stretch of table between the corner plates, where the hand and the played cards lie. */
export function getTableMiddle(viewport: Viewport): { readonly left: number; readonly width: number } {
  const plate = getTableUnit(viewport) * CORNER_PLATE_UNITS;
  return { left: plate, width: Math.max(viewport.width - plate * 2, 0) };
}
