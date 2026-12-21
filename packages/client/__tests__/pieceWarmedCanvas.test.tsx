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
    const prevHtmlImageElement = Reflect.get(globalThis, "HTMLImageElement");
    const prevOffscreenCanvas = Reflect.get(globalThis, "OffscreenCanvas");
    Reflect.set(globalThis, "HTMLImageElement", harness.dom.HTMLImageElement);

    class MockOffscreenCanvas {
      width: number;
      height: number;
      constructor(width: number, height: number) {
        this.width = width;
        this.height = height;
      }
    }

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
      const destroyedSource = createWarmedTexture(harness.dom.document, 200, 200);
      destroyedSource.texture.source.destroy();
      Assets.cache.set(url, destroyedSource.texture);
      expect(getWarmedSheetSource(url)).toBeNull();
      Assets.cache.remove(url);

      // Destroyed Texture (with intact source)
      const destroyedTexture = createWarmedTexture(harness.dom.document, 200, 200);
      destroyedTexture.texture.destroy(false);
      Assets.cache.set(url, destroyedTexture.texture);
      expect(getWarmedSheetSource(url)).toBeNull();
      Assets.cache.remove(url);

      // HTMLImageElement states: incomplete, complete with naturalWidth === 0, valid
      const img = harness.dom.document.createElement("img");
      Object.defineProperty(img, "complete", { value: false, configurable: true });
      Object.defineProperty(img, "naturalWidth", { value: 400, configurable: true });
      Object.defineProperty(img, "naturalHeight", { value: 600, configurable: true });
      const imgSource = new TextureSource({ width: 400, height: 600 });
      Object.defineProperty(imgSource, "resource", { value: img, configurable: true });
      Assets.cache.set(url, new Texture({ source: imgSource }));
      expect(getWarmedSheetSource(url)).toBeNull();

      Object.defineProperty(img, "complete", { value: true, configurable: true });
      Object.defineProperty(img, "naturalWidth", { value: 0, configurable: true });
      expect(getWarmedSheetSource(url)).toBeNull();

      Object.defineProperty(img, "naturalWidth", { value: 400, configurable: true });
      expect(getWarmedSheetSource(url)).toBe(img as unknown as CanvasImageSource);
      Assets.cache.remove(url);

      // OffscreenCanvas states: zero-size rejected, positive-size accepted
      Reflect.set(globalThis, "OffscreenCanvas", MockOffscreenCanvas);
      const offscreenZero = new MockOffscreenCanvas(0, 100);
      const offscreenSource = new TextureSource({ width: 100, height: 100 });
      Object.defineProperty(offscreenSource, "resource", { value: offscreenZero, configurable: true });
      Assets.cache.set(url, new Texture({ source: offscreenSource }));
      expect(getWarmedSheetSource(url)).toBeNull();

      const offscreenValid = new MockOffscreenCanvas(800, 1200);
      Object.defineProperty(offscreenSource, "resource", { value: offscreenValid, configurable: true });
      expect(getWarmedSheetSource(url)).toBe(offscreenValid as unknown as CanvasImageSource);
      Assets.cache.remove(url);
    } finally {
      if (prevHtmlImageElement === undefined) {
        Reflect.deleteProperty(globalThis, "HTMLImageElement");
      } else {
        Reflect.set(globalThis, "HTMLImageElement", prevHtmlImageElement);
      }
      if (prevOffscreenCanvas === undefined) {
        Reflect.deleteProperty(globalThis, "OffscreenCanvas");
      } else {
        Reflect.set(globalThis, "OffscreenCanvas", prevOffscreenCanvas);
      }
      await harness.cleanup();
    }
  });

  it("clamps canvas DPR at 2, caps backing pixels at source rect dimensions, redraws on height change, and recovers when warmedSource changes", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const prevDpr = Reflect.get(harness.dom, "devicePixelRatio");
    const drawCalls: DrawImageCall[] = [];
    const canvasProto = harness.dom.HTMLCanvasElement.prototype as unknown as {
      getContext: (type: string) => unknown;
    };

    try {
      await loadAtlas();
      const spriteData = getCardSpriteData(CARD_MAXIMAL_EFFECT)!;
      const rect = getInsetSpriteSourceRect(spriteData);
      const warmedA = createWarmedTexture(harness.dom.document, 8000, 4200);
      Assets.cache.set(spriteData.src, warmedA.texture);

      canvasProto.getContext = () => ({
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
          drawCalls.push({ source, sx, sy, sw, sh, dx, dy, dw, dh });
        },
      });

      // 1. DPR > 2 clamps to 2
      Object.defineProperty(harness.dom, "devicePixelRatio", { value: 3, configurable: true });
      await act(async () => {
        harness.root.render(
          <Piece
            kind={PIECE_CARD}
            artId={CARD_MAXIMAL_EFFECT}
            name="Maximal Effect"
            height={180}
          />,
        );
      });

      const firstCanvas = harness.host.querySelector("canvas.piece__canvas") as HTMLCanvasElement;
      expect(firstCanvas.width).toBe(Math.round(180 * rect.aspectRatio * 2));
      expect(firstCanvas.height).toBe(360);
      expect(drawCalls).toHaveLength(1);

      // 2. Height change redraws the same <canvas> element
      await act(async () => {
        harness.root.render(
          <Piece
            kind={PIECE_CARD}
            artId={CARD_MAXIMAL_EFFECT}
            name="Maximal Effect"
            height={240}
          />,
        );
      });

      const resizedCanvas = harness.host.querySelector("canvas.piece__canvas") as HTMLCanvasElement;
      expect(resizedCanvas).toBe(firstCanvas);
      expect(resizedCanvas.width).toBe(Math.round(240 * rect.aspectRatio * 2));
      expect(resizedCanvas.height).toBe(480);
      expect(drawCalls).toHaveLength(2);

      // 3. Large height caps backing dimensions at source rect sw/sh
      await act(async () => {
        harness.root.render(
          <Piece
            kind={PIECE_CARD}
            artId={CARD_MAXIMAL_EFFECT}
            name="Maximal Effect"
            height={2000}
          />,
        );
      });

      const cappedCanvas = harness.host.querySelector("canvas.piece__canvas") as HTMLCanvasElement;
      expect(cappedCanvas.width).toBe(Math.round(rect.sw));
      expect(cappedCanvas.height).toBe(Math.round(rect.sh));
      expect(drawCalls).toHaveLength(3);

      // 4. failedDraw recovers cleanly when warmedSource changes for the same drawKey
      drawCalls.length = 0;
      canvasProto.getContext = () => ({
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
          if (source === warmedA.resource) {
            throw new Error("closed bitmap");
          }
          drawCalls.push({ source, sx, sy, sw, sh, dx, dy, dw, dh });
        },
      });

      // Unmount and remount so the failing draw runs against warmedA
      await act(async () => {
        harness.root.render(null);
      });
      await act(async () => {
        harness.root.render(
          <Piece
            kind={PIECE_CARD}
            artId={CARD_MAXIMAL_EFFECT}
            name="Maximal Effect"
            height={180}
          />,
        );
      });

      let face = harness.host.querySelector(".piece__face") as HTMLElement;
      expect(face.querySelector("canvas")).toBeNull();
      expect(face.getAttribute("data-sprite-src")).toBeNull();

      // Swap warmed source under the same URL key; Piece retries and recovers
      const warmedB = createWarmedTexture(harness.dom.document, 8000, 4200);
      Assets.cache.remove(spriteData.src);
      Assets.cache.set(spriteData.src, warmedB.texture);

      await act(async () => {
        harness.root.render(
          <Piece
            kind={PIECE_CARD}
            artId={CARD_MAXIMAL_EFFECT}
            name="Maximal Effect"
            height={180}
          />,
        );
      });

      face = harness.host.querySelector(".piece__face") as HTMLElement;
      expect(face.querySelector("canvas.piece__canvas")).not.toBeNull();
      expect(face.getAttribute("data-sprite-src")).toBe(spriteData.src);
      expect(drawCalls).toHaveLength(1);
      expect(drawCalls[0]!.source).toBe(warmedB.resource);
    } finally {
      Object.defineProperty(harness.dom, "devicePixelRatio", { value: prevDpr, configurable: true });
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });
});
