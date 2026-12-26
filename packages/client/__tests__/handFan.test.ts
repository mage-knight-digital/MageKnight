import { describe, expect, it } from "bun:test";
import {
  findClickedCardIndex,
  getHandPlacement,
  getHandWidth,
  getRaisedPose,
  getRestPoses,
} from "../src/components/Hand/handFan";
import { calculateZIndex, CARD_FAN_BASE_SCALE } from "../src/utils/cardFanLayout";
import { CARD_ASPECT, getCardStageAsideLayout, getCardStageRect } from "../src/components/CardInteraction/cardStageGeometry";

const VIEWPORT = { width: 1440, height: 900 };
const CARD = { width: 161, height: 225 };

function placeHand(count: number, viewMode: "ready" | "focus") {
  return getHandPlacement(viewMode, VIEWPORT, getHandWidth(count, CARD.width, viewMode), CARD.height);
}

describe("hand fan", () => {
  it("lays a studied hand out so no card covers another", () => {
    for (const count of [2, 5, 9]) {
      const poses = getRestPoses(count, CARD.width, "focus");
      for (let i = 1; i < poses.length; i++) {
        expect(poses[i]!.x - poses[i - 1]!.x).toBeGreaterThanOrEqual(CARD.width);
      }
      const { scale } = placeHand(count, "focus");
      expect(getHandWidth(count, CARD.width, "focus") * scale).toBeLessThanOrEqual(VIEWPORT.width);
    }
  });

  it("raises a hovered card to a readable height without leaving the screen", () => {
    for (const count of [1, 5, 12]) {
      const placement = placeHand(count, "ready");
      for (const rest of getRestPoses(count, CARD.width, "ready")) {
        const raised = getRaisedPose(rest, placement, VIEWPORT, CARD);
        expect(CARD.height * raised.scale * placement.scale).toBeCloseTo(VIEWPORT.height / 2, 5);
        const screenBottom = placement.y + raised.y * placement.scale;
        const screenTop = screenBottom - CARD.height * raised.scale * placement.scale;
        expect(screenBottom).toBeLessThanOrEqual(VIEWPORT.height);
        expect(screenTop).toBeGreaterThanOrEqual(0);
        const screenX = placement.x + raised.x * placement.scale;
        const halfWidth = (CARD.width * raised.scale * placement.scale) / 2;
        expect(screenX - halfWidth).toBeGreaterThanOrEqual(0);
        expect(screenX + halfWidth).toBeLessThanOrEqual(VIEWPORT.width);
      }
    }
  });

  it("caps raised-card bounds inside all four edges of a narrow 320x900 viewport", () => {
    const narrow = { width: 320, height: 900 };
    const placement = getHandPlacement("ready", narrow, getHandWidth(5, CARD.width, "ready"), CARD.height);
    for (const rest of getRestPoses(5, CARD.width, "ready")) {
      const raised = getRaisedPose(rest, placement, narrow, CARD);
      const halfWidth = (CARD.width * raised.scale * placement.scale) / 2;
      const raisedHeight = CARD.height * raised.scale * placement.scale;
      const screenX = placement.x + raised.x * placement.scale;
      const screenBottom = placement.y + raised.y * placement.scale;
      expect(screenX - halfWidth).toBeGreaterThanOrEqual(0);
      expect(screenX + halfWidth).toBeLessThanOrEqual(narrow.width);
      expect(screenBottom - raisedHeight).toBeGreaterThanOrEqual(0);
      expect(screenBottom).toBeLessThanOrEqual(narrow.height);
    }
  });

  it("clicks the raised hovered card under the pointer rather than a covered neighbor", () => {
    const viewport = { width: 650, height: 720 };
    const cardHeight = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
    const card = { width: Math.round(cardHeight * CARD_ASPECT), height: cardHeight };
    const restPoses = getRestPoses(5, card.width, "ready");
    const placement = getHandPlacement("ready", viewport, getHandWidth(5, card.width, "ready"), card.height);
    const raisedPoses = restPoses.map((pose) => getRaisedPose(pose, placement, viewport, card));
    const hoveredIndex = 2;
    const zOrder = restPoses.map((_, index) => calculateZIndex(index, restPoses.length, hoveredIndex));

    // Point (425, 684) falls on raised card 2's lower visible face where it overlaps neighbor 3
    const localPoint = { x: (425 - placement.x) / placement.scale, y: (684 - placement.y) / placement.scale };
    expect(findClickedCardIndex(localPoint, restPoses, raisedPoses, hoveredIndex, zOrder, card)).toBe(2);
  });
});

describe("card stage", () => {
  it("holds the card on screen at any window size", () => {
    for (const viewport of [VIEWPORT, { width: 1024, height: 640 }, { width: 2560, height: 1440 }]) {
      const stage = getCardStageRect(viewport);
      expect(stage.top).toBeGreaterThan(0);
      expect(stage.top + stage.height).toBeLessThanOrEqual(viewport.height);
      expect(Math.abs(stage.left + stage.width / 2 - viewport.width / 2)).toBeLessThanOrEqual(1);
    }
  });

  it("places secondary stage controls beside on desktop and stacks them on narrow screens without overflow", () => {
    for (const viewport of [
      { width: 320, height: 800 },
      { width: 500, height: 800 },
      { width: 768, height: 720 },
    ]) {
      const stage = getCardStageRect(viewport);
      const aside = getCardStageAsideLayout(viewport, stage);
      expect(aside.placement).toBe("above");
      expect(aside.left).toBeGreaterThanOrEqual(0);
      expect(aside.left + aside.maxWidth).toBeLessThanOrEqual(viewport.width);
      expect(aside.top).toBeGreaterThanOrEqual(0);
      expect(aside.top + aside.maxHeight).toBeLessThanOrEqual(stage.top);
    }

    for (const viewport of [
      { width: 1024, height: 768 },
      { width: 1280, height: 720 },
      VIEWPORT,
    ]) {
      const stage = getCardStageRect(viewport);
      const aside = getCardStageAsideLayout(viewport, stage);
      expect(aside.placement).toBe("beside");
      expect(aside.left).toBeGreaterThanOrEqual(stage.left + stage.width);
      expect(aside.left + aside.maxWidth).toBeLessThanOrEqual(viewport.width);
      expect(aside.top + aside.maxHeight).toBeLessThanOrEqual(viewport.height);
    }

    // In a very short viewport (480x240), the above-card slot switches to full-height compact scrolling
    // so choice plates are never collapsed to zero height above the card.
    const shortViewport = { width: 480, height: 240 };
    const shortStage = getCardStageRect(shortViewport);
    const shortAside = getCardStageAsideLayout(shortViewport, shortStage);
    expect(shortAside.placement).toBe("above");
    expect(shortAside.isShort).toBe(true);
    expect(shortAside.maxHeight).toBeGreaterThanOrEqual(200);
    expect(shortAside.top + shortAside.maxHeight).toBeLessThanOrEqual(shortViewport.height);
  });

  it("keeps >=24px bottom viewport margin across standard desktop and compact viewports", () => {
    for (const viewport of [
      { width: 1920, height: 1080 },
      { width: 1440, height: 900 },
      { width: 1280, height: 720 },
      { width: 1024, height: 768 },
      { width: 960, height: 640 },
      { width: 1280, height: 600 },
    ]) {
      const stage = getCardStageRect(viewport);
      const bottomMargin = viewport.height - (stage.top + stage.height);
      expect(bottomMargin).toBeGreaterThanOrEqual(24);
    }
  });
});

describe("Wave 3 hand fan clamping and Focus clearance", () => {
  it("clamps ready fan inside getTableMiddle across compact viewports for 5, 7, and 10 cards", () => {
    for (const viewport of [
      { width: 1440, height: 900 },
      { width: 1024, height: 768 },
      { width: 960, height: 640 },
      { width: 1280, height: 600 },
    ]) {
      const cardHeight = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
      const cardWidth = Math.round(cardHeight * CARD_ASPECT);
      const plateWidth = Math.min(Math.max(Math.min(viewport.width * 0.01111, viewport.height * 0.01778), 11), 20) * 25;
      const middleLeft = plateWidth;
      const middleRight = viewport.width - plateWidth;
      for (const count of [5, 7, 10]) {
        const handWidth = getHandWidth(count, cardWidth, "ready", viewport, cardHeight);
        const placement = getHandPlacement("ready", viewport, handWidth, cardHeight);
        const halfRendered = (handWidth * placement.scale) / 2;
        expect(placement.x - halfRendered).toBeGreaterThanOrEqual(middleLeft - 1);
        expect(placement.x + halfRendered).toBeLessThanOrEqual(middleRight + 1);
      }
    }
  });

  it("raises Focus Hand baseline above corner plate + ActivityFeed clearance", () => {
    const viewport = { width: 1280, height: 720 };
    const cardHeight = Math.round(viewport.height * CARD_FAN_BASE_SCALE);
    const cardWidth = Math.round(cardHeight * CARD_ASPECT);
    const clearance = 240;
    const handWidth = getHandWidth(7, cardWidth, "focus", viewport, cardHeight);
    const placement = getHandPlacement("focus", viewport, handWidth, cardHeight, clearance);
    expect(placement.y).toBeLessThanOrEqual(viewport.height - clearance);
    expect(placement.y - cardHeight * placement.scale).toBeGreaterThanOrEqual(0);
  });
});
