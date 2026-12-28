/**
 * Where each card of the hand rests, and where the card under the pointer
 * rises to. Coordinates are local to the hand container, whose origin is the
 * bottom centre of the fan.
 */

import { CARD_WOUND } from "@mage-knight/shared";
import type { CardId } from "../../rust/types";
import type { CardFanViewMode } from "../../utils/cardFanLayout";
import { STANDARD_VIEW_MODE_OFFSETS } from "../../utils/carouselViewModes";
import { getTableMiddle, getTableUnit } from "../../utils/tableLayout";
import type { Viewport } from "../CardInteraction/cardStageGeometry";

/** Compact trailing unplayable Wound cards into a single badged stack once a hand holds this many. */
export const WOUND_COMPACT_THRESHOLD = 4;
const WOUND_STACK_STEP_X = 4;
const WOUND_STACK_STEP_Y = 2;
const WOUND_STACK_VISIBLE_LAYERS = 4;

/** How tall a hovered card stands, as a share of the viewport: enough to read its rules text. */
const HOVER_HEIGHT_SHARE = 0.5;
/** Pixels kept clear between a raised card and the edge of the screen. */
const SCREEN_MARGIN = 12;
const FOCUS_CARD_GAP = 1.05;
const FOCUS_MARGIN_X = 40;
const FOCUS_MARGIN_Y = 60;
const FOCUS_BOTTOM_GAP = 14;
/** Breathing margin inside each side of the gap between HeroMat and TurnPlate. */
const FAN_MIDDLE_MARGIN = 10;
/** Minimum horizontal spread fraction when clamping very large hands into narrow gaps. */
const MIN_SPREAD_RATIO = 0.2;
/** Show a subtle "Expand hand (1)" pill once a hand reaches this size and compresses tightly. */
export const EXPAND_HAND_MIN_CARDS = 8;
export const EXPAND_HAND_SPREAD_RATIO = 0.35;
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

function getFanSpacing(
  totalCards: number,
  cardWidth: number,
  viewMode: CardFanViewMode,
  viewport?: Viewport,
  cardHeight?: number,
): FanSpacing {
  // Studying the hand lays the cards side by side, so every one can be read.
  if (viewMode === "focus") return { spread: cardWidth * FOCUS_CARD_GAP, rotation: 0, arc: 0 };

  const unit = cardWidth / FAN_REFERENCE_WIDTH;
  let spacing: FanSpacing;
  if (totalCards <= 5) spacing = { spread: 78 * unit, rotation: 1.8, arc: 4 * unit };
  else if (totalCards <= 8) spacing = { spread: 60 * unit, rotation: 1.35, arc: 3 * unit };
  else spacing = { spread: 42 * unit, rotation: 0.9, arc: 2 * unit };

  // Clamp fanned width cleanly between HeroMat and TurnPlate whenever the middle gap can hold a card.
  if (viewMode === "ready" && viewport && totalCards > 1) {
    const middle = getTableMiddle(viewport);
    const maxFanWidth =
      middle.width >= cardWidth * 1.25
        ? Math.max(cardWidth, middle.width - FAN_MIDDLE_MARGIN * 2)
        : Math.max(cardWidth, viewport.width - SCREEN_MARGIN * 2);
    const maxDeg = ((totalCards - 1) / 2) * spacing.rotation;
    const tiltPad = cardHeight ? Math.sin((maxDeg * Math.PI) / 180) * cardHeight * 0.55 : cardWidth * 0.04;
    const allowedCenters = Math.max(0, maxFanWidth - cardWidth - tiltPad * 2);
    const maxSpread = allowedCenters / (totalCards - 1);
    if (spacing.spread > maxSpread) {
      const clampedSpread = Math.max(cardWidth * MIN_SPREAD_RATIO, maxSpread);
      const shrink = spacing.spread > 0 ? clampedSpread / spacing.spread : 1;
      spacing = {
        spread: clampedSpread,
        rotation: spacing.rotation * shrink,
        arc: spacing.arc * shrink,
      };
    }
  }

  return spacing;
}

export function getHandWidth(
  totalCards: number,
  cardWidth: number,
  viewMode: CardFanViewMode,
  viewport?: Viewport,
  cardHeight?: number,
): number {
  if (totalCards === 0) return cardWidth;
  return (totalCards - 1) * getFanSpacing(totalCards, cardWidth, viewMode, viewport, cardHeight).spread + cardWidth;
}

/**
 * True when a ready-mode hand has enough cards and narrow enough spread that
 * offering a direct "Expand hand (1)" pill noticeably improves readability.
 */
export function shouldShowExpandHandHint(
  handLength: number,
  spreadCardCount: number,
  cardWidth: number,
  viewMode: CardFanViewMode,
  viewport?: Viewport,
  cardHeight?: number,
): boolean {
  if (viewMode !== "ready" || handLength < EXPAND_HAND_MIN_CARDS || spreadCardCount <= 1 || cardWidth <= 0) {
    return false;
  }
  const { spread } = getFanSpacing(spreadCardCount, cardWidth, "ready", viewport, cardHeight);
  return spread < cardWidth * EXPAND_HAND_SPREAD_RATIO;
}

export function getRestPoses(
  totalCards: number,
  cardWidth: number,
  viewMode: CardFanViewMode,
  viewport?: Viewport,
  cardHeight?: number,
): CardPose[] {
  const { spread, rotation, arc } = getFanSpacing(totalCards, cardWidth, viewMode, viewport, cardHeight);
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

/** Conservative height occupied by the corner plates + ActivityFeed toggle when Focus Hand is open. */
export function estimateFocusBottomClearance(viewport: Viewport): number {
  return Math.ceil(getTableUnit(viewport) * 18.5 + FOCUS_BOTTOM_GAP);
}

export function getHandPlacement(
  viewMode: CardFanViewMode,
  viewport: Viewport,
  handWidth: number,
  cardHeight: number,
  focusBottomClearance?: number,
): HandPlacement {
  const config = STANDARD_VIEW_MODE_OFFSETS[viewMode];
  const baseY = viewport.height * (1 + config.yOffset);
  const focusY =
    viewMode === "focus"
      ? Math.min(baseY, viewport.height - (focusBottomClearance ?? estimateFocusBottomClearance(viewport)))
      : baseY;

  let scale = config.scale;
  if (viewMode === "focus") {
    scale = Math.min(
      config.scale,
      (viewport.width - FOCUS_MARGIN_X) / Math.max(1, handWidth),
      Math.max(0.4, (focusY - FOCUS_MARGIN_Y) / Math.max(1, cardHeight)),
    );
  } else if (viewMode === "ready") {
    const middle = getTableMiddle(viewport);
    if (middle.width >= viewport.width * 0.28 && handWidth > middle.width - FAN_MIDDLE_MARGIN * 2) {
      scale = Math.min(config.scale, (middle.width - FAN_MIDDLE_MARGIN * 2) / Math.max(1, handWidth));
    }
  }

  return {
    x: viewport.width / 2,
    y: focusY,
    scale,
    visible: config.visible,
  };
}

export interface HandCompaction {
  /** True when >= WOUND_COMPACT_THRESHOLD unplayable Wound cards are compacted into a single stack. */
  readonly isCompacted: boolean;
  /** Number of unplayable Wound cards in the hand. */
  readonly woundCount: number;
  /** Hand index of the top-most unplayable Wound card (carries the "Wounds ×N" badge). */
  readonly anchorIndex: number | null;
  /** Hand indices of trailing unplayable Wounds stacked behind the anchor card. */
  readonly stackedIndices: ReadonlySet<number>;
  /** Ordered hand indices participating in the primary fan spread. */
  readonly primaryIndices: readonly number[];
}

/**
 * Determine whether unplayable Wound cards should compact into a single badged stack so
 * playable cards keep generous spacing after a Knockout or heavy combat.
 */
export function computeHandCompaction(
  hand: readonly CardId[],
  playableIndices: ReadonlySet<number>,
  viewMode: CardFanViewMode = "ready",
): HandCompaction {
  const unplayableWounds: number[] = [];
  hand.forEach((cardId, index) => {
    if (cardId === CARD_WOUND && !playableIndices.has(index)) {
      unplayableWounds.push(index);
    }
  });

  if (viewMode !== "ready" || unplayableWounds.length < WOUND_COMPACT_THRESHOLD) {
    return {
      isCompacted: false,
      woundCount: unplayableWounds.length,
      anchorIndex: null,
      stackedIndices: new Set<number>(),
      primaryIndices: hand.map((_, index) => index),
    };
  }

  const anchorIndex = unplayableWounds[0]!;
  const stackedIndices = new Set(unplayableWounds.slice(1));
  const primaryIndices: number[] = [];
  hand.forEach((_, index) => {
    if (!stackedIndices.has(index)) primaryIndices.push(index);
  });

  return {
    isCompacted: true,
    woundCount: unplayableWounds.length,
    anchorIndex,
    stackedIndices,
    primaryIndices,
  };
}

/**
 * Compute resting poses for every card in `hand`, giving full fan spacing to primary cards
 * while stacking compacted trailing Wounds tightly behind the anchor Wound card.
 */
export function getCompactedRestPoses(
  hand: readonly CardId[],
  compaction: HandCompaction,
  cardWidth: number,
  viewMode: CardFanViewMode,
  viewport?: Viewport,
  cardHeight?: number,
): CardPose[] {
  if (!compaction.isCompacted || compaction.anchorIndex === null) {
    return getRestPoses(hand.length, cardWidth, viewMode, viewport, cardHeight);
  }

  const primaryPoses = getRestPoses(
    compaction.primaryIndices.length,
    cardWidth,
    viewMode,
    viewport,
    cardHeight,
  );
  const poses: CardPose[] = new Array(hand.length);
  compaction.primaryIndices.forEach((handIndex, slotIndex) => {
    poses[handIndex] = primaryPoses[slotIndex]!;
  });

  const anchorPose = poses[compaction.anchorIndex] ?? { x: 0, y: 0, rotation: 0, scale: 1 };
  let depth = 0;
  for (let handIndex = 0; handIndex < hand.length; handIndex++) {
    if (!compaction.stackedIndices.has(handIndex)) continue;
    depth += 1;
    const layer = Math.min(depth, WOUND_STACK_VISIBLE_LAYERS);
    poses[handIndex] = {
      x: anchorPose.x + layer * WOUND_STACK_STEP_X,
      y: anchorPose.y + layer * WOUND_STACK_STEP_Y,
      rotation: anchorPose.rotation + layer * 0.014,
      scale: anchorPose.scale,
    };
  }
  return poses;
}

export interface RaisedPoseOptions {
  /** Minimum top Y allowed in viewport px (e.g. combat enemyControlsBottomY + 6). */
  readonly minTopY?: number;
}

/** The hovered card stands up straight, tall enough to read, and stays on screen. */
export function getRaisedPose(
  rest: CardPose,
  placement: HandPlacement,
  viewport: Viewport,
  card: { readonly width: number; readonly height: number },
  options: RaisedPoseOptions = {},
): CardPose {
  const effectiveMinTop = Math.max(SCREEN_MARGIN, options.minTopY ?? SCREEN_MARGIN);
  const availableVerticalSpace = Math.max(1, viewport.height - SCREEN_MARGIN - effectiveMinTop);
  const desiredScale = Math.max(1, (viewport.height * HOVER_HEIGHT_SHARE) / (card.height * placement.scale));
  const maxWidthScale = Math.max(0.1, (viewport.width - SCREEN_MARGIN * 2) / (card.width * placement.scale));
  const maxHeightScale = Math.max(0.1, availableVerticalSpace / (card.height * placement.scale));
  const scale = Math.min(desiredScale, maxWidthScale, maxHeightScale);

  const halfWidth = (card.width * scale * placement.scale) / 2;
  const raisedHeight = card.height * scale * placement.scale;
  const minX = halfWidth + SCREEN_MARGIN;
  const maxX = viewport.width - halfWidth - SCREEN_MARGIN;
  const restScreenX = placement.x + rest.x * placement.scale;
  const screenX = minX > maxX ? viewport.width / 2 : Math.min(Math.max(restScreenX, minX), maxX);

  const minY = raisedHeight + effectiveMinTop;
  const maxY = viewport.height - SCREEN_MARGIN;
  const restScreenY = placement.y + rest.y * placement.scale;
  const screenY = minY > maxY ? maxY : Math.min(Math.max(restScreenY, minY), maxY);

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

/**
 * Hit-test cards for pointer hover. Keeps the raised card active across its
 * upper raised area (including its center, even where outer arch cards sit
 * higher) and over empty space outside resting cards, while allowing horizontal
 * scrubbing across resting cards inside the lower fan.
 */
export function findHoveredCardIndex(
  point: { readonly x: number; readonly y: number },
  restPoses: readonly CardPose[],
  raisedPoses: readonly CardPose[],
  hoveredIndex: number | null,
  zOrder: readonly number[],
  card: { readonly width: number; readonly height: number },
): number | null {
  if (restPoses.length === 0) return null;

  const currentRest = hoveredIndex === null ? undefined : restPoses[hoveredIndex];
  const raised = hoveredIndex === null ? undefined : raisedPoses[hoveredIndex];
  if (hoveredIndex !== null && currentRest && raised && isPointOnCard(point, raised, card)) {
    // Above the hovered card's own resting top edge (or at/above its raised midpoint
    // when narrow viewports cap raised scale below 2x), the raised card keeps focus.
    const raisedMidY = raised.y - (card.height * raised.scale) / 2;
    const keepRaisedAboveY = Math.max(currentRest.y - card.height, raisedMidY) + 1;
    if (point.y <= keepRaisedAboveY) {
      return hoveredIndex;
    }
  }

  // Inside the resting fan, pick the topmost resting card so horizontal scrubbing works.
  let bestIndex: number | null = null;
  let bestZ = -Infinity;
  for (let i = 0; i < restPoses.length; i++) {
    const pose = restPoses[i];
    const z = zOrder[i] ?? i;
    if (pose && z > bestZ && isPointOnCard(point, pose, card)) {
      bestZ = z;
      bestIndex = i;
    }
  }
  if (bestIndex !== null) return bestIndex;

  // Outside every resting card (e.g. the raised card's wider side wings), keep hover on the raised card.
  if (hoveredIndex !== null && raised && isPointOnCard(point, raised, card)) {
    return hoveredIndex;
  }

  return null;
}

/**
 * Hit-test cards for a click in visual depth order using each card's rendered
 * pose (the raised pose for the hovered card, rest pose for the rest).
 */
export function findClickedCardIndex(
  point: { readonly x: number; readonly y: number },
  restPoses: readonly CardPose[],
  raisedPoses: readonly CardPose[],
  hoveredIndex: number | null,
  zOrder: readonly number[],
  card: { readonly width: number; readonly height: number },
): number | null {
  const entries = restPoses.map((restPose, index) => ({
    index,
    pose: index === hoveredIndex ? (raisedPoses[index] ?? restPose) : restPose,
    zIndex: zOrder[index] ?? index,
  }));
  entries.sort((a, b) => b.zIndex - a.zIndex);
  return entries.find(({ pose }) => isPointOnCard(point, pose, card))?.index ?? null;
}
