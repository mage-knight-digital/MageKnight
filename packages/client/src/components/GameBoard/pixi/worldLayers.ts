import { Container } from "pixi.js";
import type { WorldLayers } from "./types";

/**
 * Create the world container hierarchy with labeled layers.
 */
export function createWorldLayers(): { world: Container; layers: WorldLayers } {
  const world = new Container();
  world.label = "world";

  const layers: WorldLayers = {
    boardShape: new Container(),
    shadows: new Container(),
    tiles: new Container(),
    cityMarkers: new Container(),
    overlayTiles: new Container(),
    walls: new Container(),
    particles: new Container(),
    hexOverlays: new Container(),
    pathPreview: new Container(),
    enemies: new Container(),
    shields: new Container(),
    hero: new Container(),
    ghostHexes: new Container(),
    ui: new Container(),
  };

  // Label layers for debugging
  layers.boardShape.label = "boardShape";
  layers.shadows.label = "shadows";
  layers.tiles.label = "tiles";
  layers.cityMarkers.label = "cityMarkers";
  layers.cityMarkers.eventMode = "none";
  layers.cityMarkers.interactiveChildren = false;
  layers.overlayTiles.label = "overlayTiles";
  layers.overlayTiles.eventMode = "none";
  layers.overlayTiles.interactiveChildren = false;
  layers.walls.label = "walls";
  layers.walls.eventMode = "none";
  layers.walls.interactiveChildren = false;
  layers.particles.label = "particles";
  layers.hexOverlays.label = "hexOverlays";
  layers.pathPreview.label = "pathPreview";
  layers.enemies.label = "enemies";
  layers.shields.label = "shields";
  layers.shields.eventMode = "none";
  layers.shields.interactiveChildren = false;
  layers.hero.label = "hero";
  layers.ghostHexes.label = "ghostHexes";
  layers.ui.label = "ui";

  // Add in z-order (bottom to top)
  world.addChild(layers.boardShape);
  world.addChild(layers.shadows);
  world.addChild(layers.tiles);
  world.addChild(layers.cityMarkers);
  world.addChild(layers.overlayTiles);
  world.addChild(layers.walls);
  world.addChild(layers.particles);
  world.addChild(layers.hexOverlays);
  world.addChild(layers.pathPreview);
  world.addChild(layers.enemies);
  world.addChild(layers.hero);
  // Placed above heroes (non-interactive) so city shield stacks and leader crowns stay visible
  // when conquering heroes remain on the city hex.
  world.addChild(layers.shields);
  world.addChild(layers.ghostHexes);
  world.addChild(layers.ui);

  return { world, layers };
}
