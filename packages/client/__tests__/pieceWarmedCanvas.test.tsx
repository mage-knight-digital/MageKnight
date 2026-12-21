import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture, TextureSource } from "pixi.js";
import { act } from "react";
import { Piece, PIECE_CARD, PIECE_SKILL, PIECE_UNIT } from "../src/components/PiecePicker";
import { getPieceStyle } from "../src/components/PiecePicker/pieceFace";
import {
  getCardSpriteData,
  getInsetSpriteSourceRect,
  getUnitSpriteData,
  loadAtlas,
  resetAtlasCache,
} from "../src/utils/cardAtlas";
import type { CardId, UnitId } from "../src/rust/types";
import { disposeAllTextures, getWarmedSheetSource } from "../src/utils/pixiTextureLoader";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

const SHEET_AA_PART_1 = "atlas/cards/advanced_actions_1.jpg";
const SHEET_AA_PART_2 = "atlas/cards/advanced_actions_2.jpg";
const SHEET_UNITS_REGULAR = "atlas/units/units_regular.jpg";
const SHEET_UNITS_ELITE = "atlas/units/units_elite.jpg";

const CARD_AMBUSH = "ambush" as CardId;
const CARD_MAXIMAL_EFFECT = "maximal_effect" as CardId;
const UNIT_PEASANTS = "peasants" as UnitId;
const UNIT_HEROES = "heroes" as UnitId;

const PIECE_HEIGHT = 180;

const ATLAS_FIXTURE = {
  sheets: {
    advanced_actions: {
      file: "atlas/cards/advanced_actions.jpg",
      width: 8000,
      height: 8400,
      cols: 8,
      rows: 6,
      cardWidth: 1000,
      cardHeight: 1400,
      parts: [
        { file: SHEET_AA_PART_1, width: 8000, height: 4200, cols: 8, rows: 3, rowStart: 0 },
        { file: SHEET_AA_PART_2, width: 8000, height: 4200, cols: 8, rows: 3, rowStart: 3 },
      ],
    },
    units_regular: {
      file: SHEET_UNITS_REGULAR,
      width: 4000,
      height: 5600,
      cols: 4,
      rows: 8,
      cardWidth: 1000,
      cardHeight: 700,
      hasEvenOddLayout: true,
    },
    units_elite: {
      file: SHEET_UNITS_ELITE,
      width: 4000,
      height: 5600,
      cols: 4,
      rows: 8,
      cardWidth: 1000,
      cardHeight: 700,
      hasEvenOddLayout: true,
    },
  },
  cards: {
    basic_actions: {},
    advanced_actions: {
      [CARD_AMBUSH]: { col: 7, row: 2, color: "green" },
      [CARD_MAXIMAL_EFFECT]: { col: 0, row: 3, color: "red" },
    },
    spells: {},
    artifacts: {},
    wound: {},
    tactics: {},
  },
  units: {
    regular: {
      [UNIT_PEASANTS]: { sheet: "units_regular", col: 2, row: 3 },
    },
    elite: {
      heroes_1: { sheet: "units_elite", col: 1, row: 2 },
    },
  },
  icons: { crystals: {} },
};

function stubAtlasFetch() {
  const impl = Object.assign(
    async () => new Response(JSON.stringify(ATLAS_FIXTURE), { status: 200 }),
    { preconnect: () => {} },
  ) as unknown as typeof fetch;
  return spyOn(globalThis, "fetch").mockImplementation(impl);
}

function createWarmedTexture(
  doc: { createElement(tag: "canvas"): { width: number; height: number } },
  width: number,
  height: number,
) {
  const canvas = doc.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const source = new TextureSource({ width, height });
  // Assign directly to avoid ImageSource DOM checks in happy-dom tests.
  Object.defineProperty(source, "resource", {
    value: canvas,
    configurable: true,
    writable: true,
  });
  return { texture: new Texture({ source }), resource: canvas };
}

interface DrawImageCall {
  source: unknown;
  sx: number;
  sy: number;
  sw: number;
  sh: number;
  dx: number;
  dy: number;
  dw: number;
  dh: number;
}

function parsePxPair(value: string): [number, number] {
  const parts = value.trim().split(/\s+/).map((token) => Number.parseFloat(token));
  return [parts[0] ?? Number.NaN, parts[1] ?? Number.NaN];
}

function normalizeCssUrl(value: string): string {
  return value.replace(/^url\("(.*)"\)$/, "url($1)");
}

describe("Piece warmed Pixi canvas rendering", () => {
  beforeEach(() => {
    Assets.cache.reset();
    disposeAllTextures();
    resetAtlasCache();
  });

  afterEach(() => {
    Assets.cache.reset();
    disposeAllTextures();
    resetAtlasCache();
  });

  it("draws warmed AA split-sheet cards and even/odd units (including heroes fallback) onto canvas without CSS backgroundImage", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const drawCalls: DrawImageCall[] = [];
    const smoothingSettings: Array<{ enabled: boolean; quality: string }> = [];

    const canvasProto = harness.dom.HTMLCanvasElement.prototype as unknown as {
      getContext: (type: string) => unknown;
    };
    canvasProto.getContext = (type: string) => {
      if (type !== "2d") return null;
      const ctx = {
        imageSmoothingEnabled: false,
        imageSmoothingQuality: "low",
        clearRect: () => {},
        drawImage: (
          source: unknown,
          sx: number,
          sy: number,
          sw: number,
          sh: number,
          dx: number,
          dy: number,
          dw: number,
          dh: number,
        ) => {
          smoothingSettings.push({
            enabled: ctx.imageSmoothingEnabled,
            quality: ctx.imageSmoothingQuality,
          });
          drawCalls.push({ source, sx, sy, sw, sh, dx, dy, dw, dh });
        },
      };
      return ctx;
    };

    try {
      await loadAtlas();

      const cases = [
        {
          kind: PIECE_CARD,
          artId: CARD_AMBUSH,
          name: "Ambush",
          spriteData: getCardSpriteData(CARD_AMBUSH)!,
          sheetWidth: 8000,
          sheetHeight: 4200,
        },
        {
          kind: PIECE_CARD,
          artId: CARD_MAXIMAL_EFFECT,
          name: "Maximal Effect",
          spriteData: getCardSpriteData(CARD_MAXIMAL_EFFECT)!,
          sheetWidth: 8000,
          sheetHeight: 4200,
        },
        {
          kind: PIECE_UNIT,
          artId: UNIT_PEASANTS,
          name: "Peasants",
          spriteData: getUnitSpriteData(UNIT_PEASANTS)!,
          sheetWidth: 4000,
          sheetHeight: 5600,
        },
        {
          kind: PIECE_UNIT,
          artId: UNIT_HEROES,
          name: "Heroes",
          spriteData: getUnitSpriteData(UNIT_HEROES)!,
          sheetWidth: 4000,
          sheetHeight: 5600,
        },
      ];

      for (const testCase of cases) {
        drawCalls.length = 0;
        smoothingSettings.length = 0;

        const warmed = createWarmedTexture(
          harness.dom.document,
          testCase.sheetWidth,
          testCase.sheetHeight,
        );
        Assets.cache.set(testCase.spriteData.src, warmed.texture);

        await act(async () => {
          harness.root.render(
            <Piece
              kind={testCase.kind}
              artId={testCase.artId}
              name={testCase.name}
              height={PIECE_HEIGHT}
            />,
          );
        });

        const face = harness.host.querySelector(".piece__face") as HTMLElement | null;
        expect(face).not.toBeNull();
        expect(face!.getAttribute("data-sprite-src")).toBe(testCase.spriteData.src);
        expect(face!.style.backgroundImage).toBe("");

        const canvas = face!.querySelector("canvas.piece__canvas") as HTMLCanvasElement | null;
        expect(canvas).not.toBeNull();

        const rect = getInsetSpriteSourceRect(testCase.spriteData);
        const expectedWidth = Math.round(PIECE_HEIGHT * rect.aspectRatio * (window.devicePixelRatio || 1));
        const expectedHeight = Math.round(PIECE_HEIGHT * (window.devicePixelRatio || 1));
        expect(canvas!.width).toBe(expectedWidth);
        expect(canvas!.height).toBe(expectedHeight);

        expect(drawCalls).toHaveLength(1);
        expect(drawCalls[0]).toEqual({
          source: warmed.resource,
          sx: rect.sx,
          sy: rect.sy,
          sw: rect.sw,
          sh: rect.sh,
          dx: 0,
          dy: 0,
          dw: expectedWidth,
          dh: expectedHeight,
        });
        expect(smoothingSettings[0]).toEqual({ enabled: true, quality: "high" });
      }
    } finally {
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("falls back cleanly to CSS getPieceStyle when a sheet is not warmed", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();

    try {
      await loadAtlas();

      await act(async () => {
        harness.root.render(
          <Piece kind={PIECE_CARD} artId={CARD_AMBUSH} name="Ambush" height={PIECE_HEIGHT} />,
        );
      });

      const face = harness.host.querySelector(".piece__face") as HTMLElement | null;
      expect(face).not.toBeNull();
      expect(face!.querySelector("canvas")).toBeNull();
      expect(face!.getAttribute("data-sprite-src")).toBeNull();

      const expectedStyle = getPieceStyle(PIECE_CARD, CARD_AMBUSH, PIECE_HEIGHT);
      expect(normalizeCssUrl(face!.style.backgroundImage)).toBe(String(expectedStyle.backgroundImage ?? ""));
      const [actualPosX, actualPosY] = parsePxPair(face!.style.backgroundPosition);
      const [expectedPosX, expectedPosY] = parsePxPair(String(expectedStyle.backgroundPosition ?? ""));
      expect(actualPosX).toBeCloseTo(expectedPosX, 4);
      expect(actualPosY).toBeCloseTo(expectedPosY, 4);
      const [actualSizeW, actualSizeH] = parsePxPair(face!.style.backgroundSize);
      const [expectedSizeW, expectedSizeH] = parsePxPair(String(expectedStyle.backgroundSize ?? ""));
      expect(actualSizeW).toBeCloseTo(expectedSizeW, 4);
      expect(actualSizeH).toBeCloseTo(expectedSizeH, 4);
    } finally {
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("falls back cleanly to CSS getPieceStyle when drawImage throws or 2D context is null", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const canvasProto = harness.dom.HTMLCanvasElement.prototype as unknown as {
      getContext: (type: string) => unknown;
    };

    try {
      await loadAtlas();
      const spriteData = getCardSpriteData(CARD_MAXIMAL_EFFECT)!;
      const warmed = createWarmedTexture(harness.dom.document, 8000, 4200);
      Assets.cache.set(spriteData.src, warmed.texture);
      const expectedStyle = getPieceStyle(PIECE_CARD, CARD_MAXIMAL_EFFECT, PIECE_HEIGHT);

      // Case 1: drawImage throws (e.g. closed ImageBitmap)
      canvasProto.getContext = () => ({
        imageSmoothingEnabled: false,
        imageSmoothingQuality: "low",
        clearRect: () => {},
        drawImage: () => {
          throw new Error("The source image could not be decoded");
        },
      });

      await act(async () => {
        harness.root.render(
          <Piece
            kind={PIECE_CARD}
            artId={CARD_MAXIMAL_EFFECT}
            name="Maximal Effect"
            height={PIECE_HEIGHT}
          />,
        );
      });

      let face = harness.host.querySelector(".piece__face") as HTMLElement | null;
      expect(face).not.toBeNull();
      expect(face!.querySelector("canvas")).toBeNull();
      expect(face!.getAttribute("data-sprite-src")).toBeNull();
      expect(normalizeCssUrl(face!.style.backgroundImage)).toBe(String(expectedStyle.backgroundImage ?? ""));

      // Case 2: getContext("2d") returns null (use a different sheet/card key)
      const ambushData = getCardSpriteData(CARD_AMBUSH)!;
      const ambushWarmed = createWarmedTexture(harness.dom.document, 8000, 4200);
      Assets.cache.set(ambushData.src, ambushWarmed.texture);
      const ambushStyle = getPieceStyle(PIECE_CARD, CARD_AMBUSH, PIECE_HEIGHT);
      canvasProto.getContext = () => null;

      await act(async () => {
        harness.root.render(
          <Piece kind={PIECE_CARD} artId={CARD_AMBUSH} name="Ambush" height={PIECE_HEIGHT} />,
        );
      });

      face = harness.host.querySelector(".piece__face") as HTMLElement | null;
      expect(face).not.toBeNull();
      expect(face!.querySelector("canvas")).toBeNull();
      expect(face!.getAttribute("data-sprite-src")).toBeNull();
      expect(normalizeCssUrl(face!.style.backgroundImage)).toBe(String(ambushStyle.backgroundImage ?? ""));
    } finally {
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("still renders img for PIECE_SKILL", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();

    try {
      await loadAtlas();

      await act(async () => {
        harness.root.render(
          <Piece kind={PIECE_SKILL} artId="glittering_fortune" name="Glittering Fortune" height={120} />,
        );
      });

      const face = harness.host.querySelector(".piece__face") as HTMLElement | null;
      expect(face).not.toBeNull();
      expect(face!.querySelector("canvas")).toBeNull();
      expect(face!.querySelector("img")).not.toBeNull();
      expect(face!.getAttribute("data-sprite-src")).toBeNull();
    } finally {
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("guards getWarmedSheetSource against uncached, destroyed, zero-size, and non-drawable resources", async () => {
    const harness = createPixiDomHarness();
    const url = `/assets/${SHEET_AA_PART_1}`;

    try {
      expect(getWarmedSheetSource(url)).toBeNull();

      // Non-drawable plain object with positive dimensions
      const plainSource = new TextureSource({ width: 100, height: 100 });
      Object.defineProperty(plainSource, "resource", {
        value: { width: 100, height: 100 },
        configurable: true,
      });
      Assets.cache.set(url, new Texture({ source: plainSource }));
      expect(getWarmedSheetSource(url)).toBeNull();
      Assets.cache.remove(url);

      // Zero-size canvas (simulates closed ImageBitmap dimensions)
      const zeroCanvas = createWarmedTexture(harness.dom.document, 0, 0);
      Assets.cache.set(url, zeroCanvas.texture);
      expect(getWarmedSheetSource(url)).toBeNull();
      Assets.cache.remove(url);

      // Destroyed TextureSource
      const destroyed = createWarmedTexture(harness.dom.document, 200, 200);
      destroyed.texture.source.destroy();
      Assets.cache.set(url, destroyed.texture);
      expect(getWarmedSheetSource(url)).toBeNull();
    } finally {
      await harness.cleanup();
    }
  });
});
