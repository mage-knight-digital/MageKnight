/**
 * Rendering modules for PixiJS hex grid
 *
 * Re-exports all rendering functions for convenient imports.
 */

export {
  renderTiles,
  renderStaticTileOutlines,
  applyScreenShake,
  cancelScreenShake,
  MAX_SCREEN_SHAKE_DURATION_MS,
  type RenderTilesResult,
} from "./tiles";
export {
  renderCityMarkers,
  shouldRenderCityMarker,
  CITY_MARKER_LABEL_PREFIX,
  DEFAULT_TILE_CITY_COLOR,
  type RenderCityMarkersResult,
} from "./cityMarkers";
export {
  renderOverlayTiles,
  OVERLAY_TILE_LABEL_PREFIX,
  type RenderOverlayTilesResult,
} from "./overlayTiles";
export { renderEnemies, renderPursuingEnemies, animateEnemyFlips, type EnemyFlipTarget } from "./enemies";
export { renderRuinsTokens, animateRuinsFlips, type RuinsFlipTarget } from "./ruinsTokens";
export { TOKEN_DROP_DURATION, TOKEN_BOUNCE_DURATION } from "./circularToken";
export {
  renderShieldTokens,
  collectNewlyStampedShieldKeys,
  previewConquestShieldStamp,
  type RenderShieldTokensOptions,
} from "./shieldTokens";
export {
  renderSiteMarkers,
  clearSiteMarkers,
  collectSiteMarkerDescriptors,
  computeSiteMarkersSignature,
  SITE_MARKER_LABEL_PREFIX,
  type SiteMarkerDescriptor,
  type SiteMarkerKind,
} from "./siteMarkers";
export {
  NON_LOCAL_HERO_LABEL_FONT_SIZE,
  renderHeroIntoContainer,
  getOrCreateHeroContainer,
  cleanupStaleHeroContainers,
  type HeroRenderOptions,
} from "./hero";
export {
  CARTOGRAPHIC_PALETTE_DAY,
  CARTOGRAPHIC_PALETTE_NIGHT,
  getCartographicPalette,
  type CartographicPalette,
} from "./cartographicPalette";
export { renderHexOverlays, updateHexOverlayHover, type MoveHighlight, type MoveHighlightType, type HexHoverEvent } from "./overlays";
export { renderPathPreview } from "./pathPreview";
export { renderReachabilityBoundary, DIRECTION_TO_EDGE_VERTICES } from "./boundaryOutline";
export {
  renderWalls,
  computeWallEdgeSegments,
  hasWallBetween,
  WALL_GRAPHICS_LABEL,
  type WallEdgeSegment,
} from "./walls";
export {
  getBoardShapePalette,
  getExploreGhostPalette,
  renderGhostHexes,
  renderBoardShape,
  setGhostHexTicker,
  cleanupGhostHexEffects,
  type BoardShapePalette,
  type ExploreGhostPalette,
  type ExploreTarget,
} from "./ghostHexes";
