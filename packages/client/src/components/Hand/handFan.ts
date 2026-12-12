/**
 * Where each card of the hand rests, and where the card under the pointer
 * rises to. Coordinates are local to the hand container, whose origin is the
 * bottom centre of the fan.
 */

import type { CardFanViewMode } from "../../utils/cardFanLayout";
import { STANDARD_VIEW_MODE_OFFSETS } from "../../utils/carouselViewModes";
import type { Viewport } from "../CardInteraction/cardStageGeometry";

/** How tall a hovered card stands, as a share of the viewport: enough to read its rules text. */
const HOVER_HEIGHT_SHARE = 0.5;
/** Pixels kept clear between a raised card and the edge of the screen. */
const SCREEN_MARGIN = 12;
const FOCUS_CARD_GAP = 1.05;
const FOCUS_MARGIN_X = 40;
const FOCUS_MARGIN_Y = 60;
/** Reference width the fan spacing below was tuned for. */
const FAN_REFERENCE_WIDTH = 120;

export interface CardPose {
  readonly x: number;
  readonly y: number;
  readonly rotation: number;
  readonly scale: number;
}

export interface HandPlacement {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
  readonly visible: boolean;
}

interface FanSpacing {
  readonly spread: number;
  readonly rotation: number;
  readonly arc: number;
}

function getFanSpacing(totalCards: number, cardWidth: number, viewMode: CardFanViewMode): FanSpacing {
  // Studying the hand lays the cards side by side, so every one can be read.
  if (viewMode === "focus") return { spread: cardWidth * FOCUS_CARD_GAP, rotation: 0, arc: 0 };

  const unit = cardWidth / FAN_REFERENCE_WIDTH;
  if (totalCards <= 5) return { spread: 76 * unit, rotation: 2, arc: 4 * unit };
  if (totalCards <= 8) return { spread: 54 * unit, rotation: 1.5, arc: 3 * unit };
  return { spread: 38 * unit, rotation: 1, arc: 2 * unit };
}

export function getHandWidth(totalCards: number, cardWidth: number, viewMode: CardFanViewMode): number {
  if (totalCards === 0) return cardWidth;
  return (totalCards - 1) * getFanSpacing(totalCards, cardWidth, viewMode).spread + cardWidth;
}

export function getRestPoses(totalCards: number, cardWidth: number, viewMode: CardFanViewMode): CardPose[] {
  const { spread, rotation, arc } = getFanSpacing(totalCards, cardWidth, viewMode);
  const centerIndex = (totalCards - 1) / 2;
  return Array.from({ length: totalCards }, (_, index) => {
    const fromCenter = index - centerIndex;
    return {
      x: fromCenter * spread,
      y: -Math.abs(fromCenter) * arc,
      rotation: fromCenter * rotation * (Math.PI / 180),
      scale: 1,
    };
  });
}

export function getHandPlacement(
  viewMode: CardFanViewMode,
  viewport: Viewport,
  handWidth: number,
  cardHeight: number,
): HandPlacement {
  const config = STANDARD_VIEW_MODE_OFFSETS[viewMode];
  const scale =
    viewMode === "focus"
      ? Math.min(
          config.scale,
          (viewport.width - FOCUS_MARGIN_X) / handWidth,
          (viewport.height * (1 + config.yOffset) - FOCUS_MARGIN_Y) / cardHeight,
        )
      : config.scale;
  return {
    x: viewport.width / 2,
    y: viewport.height * (1 + config.yOffset),
    scale,
    visible: config.visible,
  };
}

/** The hovered card stands up straight, tall enough to read, and stays on screen. */
export function getRaisedPose(
  rest: CardPose,
  placement: HandPlacement,
  viewport: Viewport,
  card: { readonly width: number; readonly height: number },
): CardPose {
  const scale = Math.max(1, (viewport.height * HOVER_HEIGHT_SHARE) / (card.height * placement.scale));
  const halfWidth = (card.width * scale * placement.scale) / 2;
  const restScreenX = placement.x + rest.x * placement.scale;
  const screenX = Math.min(
    Math.max(restScreenX, halfWidth + SCREEN_MARGIN),
    viewport.width - halfWidth - SCREEN_MARGIN,
  );
  const restScreenY = placement.y + rest.y * placement.scale;
  const screenY = Math.min(restScreenY, viewport.height - SCREEN_MARGIN);
  return {
    x: (screenX - placement.x) / placement.scale,
    y: (screenY - placement.y) / placement.scale,
    rotation: 0,
    scale,
  };
}

/** Whether a point lies on a card that stands on its pose's bottom centre. Ignores the fan's slight tilt. */
export function isPointOnCard(
  point: { readonly x: number; readonly y: number },
  pose: CardPose,
  card: { readonly width: number; readonly height: number },
): boolean {
  const halfWidth = (card.width * pose.scale) / 2;
  return (
    Math.abs(point.x - pose.x) <= halfWidth &&
    point.y <= pose.y &&
    point.y >= pose.y - card.height * pose.scale
  );
}
