/**
 * Shield token stack rendering for PixiJS hex grid.
 *
 * Renders player shield tokens on conquered sites and partially assaulted cities
 * in exact `hex.shieldTokens` chronological placement order, highlighting the
 * resolved City Leader on conquered cities.
 */

import { Container, Graphics, Text, TextStyle } from "pixi.js";
import { hexKey } from "@mage-knight/shared";
import type { ClientHexState, ClientPlayer } from "../../../../rust";
import { getConqueredCityLeaderId, getShieldAppearance } from "../../../../utils/cityShields";
import { SITE_MARKER_LABEL_PREFIX } from "./siteMarkers";
import { hexToPixel } from "../hexMath";
import type { WorldLayers } from "../types";
import { HEX_SIZE } from "../types";
import { PIXI_FONT_UI } from "../../../../utils/pixiFonts";

const SHIELD_HALF_WIDTH = 9;
const SHIELD_HALF_HEIGHT = 11;
const SHIELD_MAX_ROW_SPAN = HEX_SIZE * 1.1;
const SHIELD_MAX_SPACING = 20;
// Anchored along the lower hex rim on `layers.shields` (above non-blocking hero layer)
// so shields and leader crowns stay legible even when a hero occupies the city hex.
const SHIELD_Y_OFFSET = HEX_SIZE * 0.64;
const LEADER_STROKE_COLOR = 0xffd700;
const DEFAULT_STROKE_COLOR = 0xf0e6d2;

/**
 * Draw a compact heraldic shield polygon centered at `(0, 0)`.
 */
function drawShieldShape(
  graphics: Graphics,
  fillColor: number,
  isLeader: boolean
): void {
  const w = SHIELD_HALF_WIDTH;
  const h = SHIELD_HALF_HEIGHT;
  graphics
    .poly([
      { x: -w, y: -h * 0.8 },
      { x: w, y: -h * 0.8 },
      { x: w, y: h * 0.15 },
      { x: 0, y: h },
      { x: -w, y: h * 0.15 },
    ])
    .fill({ color: fillColor, alpha: 0.95 })
    .stroke({
      color: isLeader ? LEADER_STROKE_COLOR : DEFAULT_STROKE_COLOR,
      width: isLeader ? 2.5 : 1.5,
      alpha: 1,
    });
}

/**
 * Draw a small gold crown chevron above the City Leader's first shield token.
 */
function createLeaderMarker(): Graphics {
  const marker = new Graphics();
  marker.label = "shield-leader-marker";
  marker
    .poly([
      { x: -6, y: -SHIELD_HALF_HEIGHT - 3 },
      { x: -4, y: -SHIELD_HALF_HEIGHT - 9 },
      { x: 0, y: -SHIELD_HALF_HEIGHT - 6 },
      { x: 4, y: -SHIELD_HALF_HEIGHT - 9 },
      { x: 6, y: -SHIELD_HALF_HEIGHT - 3 },
    ])
    .fill({ color: LEADER_STROKE_COLOR, alpha: 1 })
    .stroke({ color: 0x3a2800, width: 1, alpha: 0.9 });
  return marker;
}

/**
 * Render shield token stacks on all hexes with placed shields.
 *
 * Tokens are laid out left-to-right in exact `hex.shieldTokens` placement order
 * so chronological tie-break order and partial-assault shields are visible on the map.
 */
export function renderShieldTokens(
  layers: WorldLayers,
  hexes: Record<string, ClientHexState>,
  players?: readonly Pick<ClientPlayer, "id" | "hero">[]
): void {
  const previous = layers.shields.children.filter(
    (child) => !child.label?.startsWith(SITE_MARKER_LABEL_PREFIX),
  );
  for (const child of previous) {
    layers.shields.removeChild(child);
    child.destroy({ children: true });
  }

  const sortedKeys = Object.keys(hexes).sort();

  for (const key of sortedKeys) {
    const hex = hexes[key];
    const shieldTokens = hex?.shieldTokens;
    if (!hex || !shieldTokens || shieldTokens.length === 0) {
      continue;
    }

    const leaderId = getConqueredCityLeaderId(hex.site);

    const hexCenter = hexToPixel(hex.coord);
    const stackContainer = new Container();
    stackContainer.label = `shield-stack-${hexKey(hex.coord)}`;
    stackContainer.eventMode = "none";
    stackContainer.interactiveChildren = false;
    stackContainer.position.set(hexCenter.x, hexCenter.y + SHIELD_Y_OFFSET);

    const spacing =
      shieldTokens.length <= 1
        ? 0
        : Math.min(SHIELD_MAX_SPACING, SHIELD_MAX_ROW_SPAN / (shieldTokens.length - 1));
    const startX = -((shieldTokens.length - 1) * spacing) / 2;

    let leaderMarkerPlaced = false;

    for (let i = 0; i < shieldTokens.length; i++) {
      const playerId = shieldTokens[i];
      if (!playerId) continue;

      const appearance = getShieldAppearance(playerId, players);
      const isLeaderToken = leaderId !== null && playerId === leaderId;

      const tokenContainer = new Container();
      tokenContainer.label = `shield-token-${i}-${playerId}`;
      tokenContainer.position.set(startX + i * spacing, 0);

      const shieldGraphics = new Graphics();
      shieldGraphics.label = "shield-shape";
      drawShieldShape(shieldGraphics, appearance.fillColor, isLeaderToken);
      tokenContainer.addChild(shieldGraphics);

      const initialText = new Text({
        text: appearance.initial,
        style: new TextStyle({
          fontFamily: PIXI_FONT_UI,
          fontSize: 10,
          fontWeight: "bold",
          fill: 0xffffff,
          stroke: { color: 0x000000, width: 2.5 },
          align: "center",
        }),
      });
      initialText.label = "shield-initial";
      initialText.anchor.set(0.5, 0.5);
      initialText.position.set(0, -1);
      tokenContainer.addChild(initialText);

      if (isLeaderToken && !leaderMarkerPlaced) {
        tokenContainer.addChild(createLeaderMarker());
        leaderMarkerPlaced = true;
      }

      stackContainer.addChild(tokenContainer);
    }

    layers.shields.addChild(stackContainer);
  }
}
