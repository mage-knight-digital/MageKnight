import { describe, expect, it } from "bun:test";
import {
  canvasPointToViewportPoint,
  viewportPointToCanvasPoint,
} from "../src/utils/pixiCoordinates";

describe("pixiCoordinates", () => {
  it("maps viewport coordinates identically when canvas sits at origin with 1:1 scale", () => {
    const rect = { left: 0, top: 0, width: 1280, height: 800 };
    const screen = { width: 1280, height: 800 };

    expect(viewportPointToCanvasPoint(rect, screen, 420, 610)).toEqual({ x: 420, y: 610 });
    expect(canvasPointToViewportPoint(rect, screen, 420, 610)).toEqual({ x: 420, y: 610 });
  });

  it("accounts for nonzero canvas left/top offsets and fractional CSS scaling", () => {
    const rect = { left: 24, top: 36, width: 640, height: 400 };
    const screen = { width: 1280, height: 800 };

    const canvasPt = viewportPointToCanvasPoint(rect, screen, 344, 236);
    expect(canvasPt).toEqual({ x: 640, y: 400 });

    const roundTrip = canvasPointToViewportPoint(rect, screen, canvasPt.x, canvasPt.y);
    expect(roundTrip).toEqual({ x: 344, y: 236 });
  });

  it("handles fractional scale factors accurately in both directions", () => {
    const rect = { left: 10.5, top: 18.25, width: 1000, height: 625 };
    const screen = { width: 1250, height: 750 };

    const canvasPt = viewportPointToCanvasPoint(rect, screen, 510.5, 330.75);
    expect(canvasPt.x).toBeCloseTo(625, 6);
    expect(canvasPt.y).toBeCloseTo(375, 6);

    const viewportPt = canvasPointToViewportPoint(rect, screen, canvasPt.x, canvasPt.y);
    expect(viewportPt.x).toBeCloseTo(510.5, 6);
    expect(viewportPt.y).toBeCloseTo(330.75, 6);
  });

  it("falls back to unscaled offset subtraction if canvas rect has zero dimension", () => {
    const rect = { left: 12, top: 20, width: 0, height: 0 };
    const screen = { width: 1280, height: 800 };

    expect(viewportPointToCanvasPoint(rect, screen, 112, 220)).toEqual({ x: 100, y: 200 });
    expect(canvasPointToViewportPoint(rect, screen, 100, 200)).toEqual({ x: 112, y: 220 });
  });
});
