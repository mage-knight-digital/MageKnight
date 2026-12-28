/**
 * Cartographic Ink Palette for PixiJS Map Overlays & Path Preview
 *
 * Uses Art Bible Section 3 cartographic tabletop inks synchronized to
 * Day (Candlelit Watchtower) and Night (Moonlit Citadel) atmospheres.
 */

export interface CartographicPalette {
  /** Subtle reachable hex tint fill */
  readonly reachableFill: number;
  readonly reachableFillAlpha: number;
  readonly reachableHoverFillAlpha: number;
  /** Continuous outer perimeter stroke around safe reachable hexes */
  readonly reachableBoundary: number;
  readonly reachableBoundaryGlow: number;
  /** Dark ink casing behind boundary outlines and path lines */
  readonly inkHalo: number;
  /** Movement path line & destination arrow */
  readonly pathLine: number;
  readonly pathWaypointFill: number;
  /** Terminal (combat-triggering) hex / path accent */
  readonly terminal: number;
  /** Challenge rampaging enemies accent */
  readonly challenge: number;
  /** Terrain cost medallion colors */
  readonly costBadgeFill: number;
  readonly costBadgeRim: number;
  readonly costBadgeText: number;
  /** Non-reachable hover hex outline */
  readonly hoverStroke: number;
  /** Special tactical selection accents */
  readonly costReduction: number;
  readonly pursuitMove: number;
  readonly undergroundTravel: number;
  readonly secretSite: number;
  readonly pvpRetreat: number;
}

export const CARTOGRAPHIC_PALETTE_DAY: CartographicPalette = {
  reachableFill: 0xb6d67a,
  reachableFillAlpha: 0.12,
  reachableHoverFillAlpha: 0.22,
  reachableBoundary: 0xd9c177,
  reachableBoundaryGlow: 0xb6d67a,
  inkHalo: 0x131926,
  pathLine: 0xf2d16b,
  pathWaypointFill: 0xf6f1db,
  terminal: 0xe07b42,
  challenge: 0xc94848,
  costBadgeFill: 0x1c2434,
  costBadgeRim: 0xd9c177,
  costBadgeText: 0xf6f1db,
  hoverStroke: 0xf6f1db,
  costReduction: 0x9966ff,
  pursuitMove: 0xe29848,
  undergroundTravel: 0x58b6c2,
  secretSite: 0xc77fd0,
  pvpRetreat: 0xd64d68,
};

export const CARTOGRAPHIC_PALETTE_NIGHT: CartographicPalette = {
  reachableFill: 0x8fc4c8,
  reachableFillAlpha: 0.14,
  reachableHoverFillAlpha: 0.24,
  reachableBoundary: 0xa9c7e8,
  reachableBoundaryGlow: 0x8fc4c8,
  inkHalo: 0x090d1a,
  pathLine: 0xebd588,
  pathWaypointFill: 0xeef2fb,
  terminal: 0xe6884c,
  challenge: 0xd45252,
  costBadgeFill: 0x11172a,
  costBadgeRim: 0xa9c7e8,
  costBadgeText: 0xeef2fb,
  hoverStroke: 0xeef2fb,
  costReduction: 0x9966ff,
  pursuitMove: 0xe5a255,
  undergroundTravel: 0x6ec6d2,
  secretSite: 0xd190da,
  pvpRetreat: 0xdf5b75,
};

export function getCartographicPalette(isNight: boolean): CartographicPalette {
  return isNight ? CARTOGRAPHIC_PALETTE_NIGHT : CARTOGRAPHIC_PALETTE_DAY;
}
