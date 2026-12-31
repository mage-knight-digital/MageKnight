import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture, TextureSource } from "pixi.js";
import type { CardId, UnitId } from "../src/rust/types";
import {
  getAtlasSheetFiles,
  getBackgroundWarmSheetFiles,
  getCardManaColor,
  getCardManaColors,
  getCardSpriteData,
  getCardSpriteStyle,
  getInsetSpriteSourceRect,
  getUnitSpriteData,
  getUnitSpriteStyle,
  loadAtlas,
  resetAtlasCache,
  SPRITE_INSET_FRACTION,
} from "../src/utils/cardAtlas";
import {
  armBackgroundSpriteWarming,
  disposeAllTextures,
  getCardTexture,
  notifyIntroCompleteForSpriteWarming,
} from "../src/utils/pixiTextureLoader";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

const CARD_FIRE_BOLT = "fire_bolt" as CardId;
const CARD_AMBUSH = "ambush" as CardId;
const CARD_MAXIMAL_EFFECT = "maximal_effect" as CardId;
const CARD_CHILLING_STARE = "chilling_stare" as CardId;
const CARD_OUT_OF_RANGE_HIGH = "out_of_range_high" as CardId;
const CARD_OUT_OF_RANGE_LOW = "out_of_range_low" as CardId;
const CARD_OUT_OF_RANGE_COL = "out_of_range_col" as CardId;
const CARD_ARTIFACT_SPLIT_OK = "artifact_split_ok" as CardId;
const CARD_ARTIFACT_STRADDLE = "artifact_straddle" as CardId;
const UNIT_PEASANTS_ID = "peasants" as UnitId;
const UNIT_DUPLICATE_ID = "duplicate_unit" as UnitId;
const UNIT_HEROES_ID = "heroes" as UnitId;
const UNIT_HEROES_1_ID = "heroes_1" as UnitId;
const UNIT_MISSING_ID = "missing_unit" as UnitId;

const SHEET_AA_FULL = "atlas/cards/advanced_actions.jpg";
const SHEET_AA_PART_1 = "atlas/cards/advanced_actions_1.jpg";
const SHEET_AA_PART_2 = "atlas/cards/advanced_actions_2.jpg";
const SHEET_ARTIFACTS_FULL = "atlas/cards/artifacts.jpg";
const SHEET_ARTIFACTS_PART_1 = "atlas/cards/artifacts_1.jpg";
const SHEET_ARTIFACTS_PART_2 = "atlas/cards/artifacts_2.jpg";

const CARD_WIDTH = 1000;
const CARD_HEIGHT = 1400;
const FULL_SHEET_WIDTH = 8000;
const FULL_SHEET_HEIGHT = 8400;
const PART_SHEET_WIDTH = 8000;
const PART_SHEET_HEIGHT = 4200;
const WEBGL_MAX_TEXTURE_SIZE = 8192;
const DISPLAY_HEIGHT = 180;

interface FixturePart {
  file: string;
  width: number;
  height: number;
  cols: number;
  rows: number;
  rowStart: number;
}

interface FixtureSheet {
  file: string;
  width: number;
  height: number;
  cols: number;
  rows: number;
  cardWidth?: number;
  cardHeight?: number;
  iconWidth?: number;
  iconHeight?: number;
  hasEvenOddLayout?: boolean;
  parts?: FixturePart[];
}

const AA_SPLIT_PARTS: FixturePart[] = [
  {
    file: SHEET_AA_PART_1,
    width: PART_SHEET_WIDTH,
    height: PART_SHEET_HEIGHT,
    cols: 8,
    rows: 3,
    rowStart: 0,
  },
  {
    file: SHEET_AA_PART_2,
    width: PART_SHEET_WIDTH,
    height: PART_SHEET_HEIGHT,
    cols: 8,
    rows: 3,
    rowStart: 3,
  },
];

function createBaseSheets(): Record<string, FixtureSheet> {
  return {
    crystals: {
      file: "icons/basic_crystals.png",
      width: 1536,
      height: 1024,
      cols: 4,
      rows: 1,
      iconWidth: 384,
      iconHeight: 1024,
    },
    basic_actions: {
      file: "atlas/cards/basic_actions.jpg",
      width: 7000,
      height: 5600,
      cols: 7,
      rows: 4,
      cardWidth: 1000,
      cardHeight: 1400,
    },
    advanced_actions: {
      file: SHEET_AA_FULL,
      width: FULL_SHEET_WIDTH,
      height: FULL_SHEET_HEIGHT,
      cols: 8,
      rows: 6,
      cardWidth: CARD_WIDTH,
      cardHeight: CARD_HEIGHT,
    },
    spells: {
      file: "atlas/cards/spells.jpg",
      width: 6000,
      height: 5600,
      cols: 6,
      rows: 4,
      cardWidth: 1000,
      cardHeight: 1400,
    },
    artifacts: {
      file: SHEET_ARTIFACTS_FULL,
      width: 5000,
      height: 7000,
      cols: 5,
      rows: 10,
      cardWidth: 1000,
      cardHeight: 700,
      hasEvenOddLayout: true,
    },
    heroes: {
      file: "atlas/cards/heroes.jpg",
      width: 4000,
      height: 2800,
      cols: 4,
      rows: 2,
      cardWidth: 1000,
      cardHeight: 1400,
    },
    units_elite: {
      file: "atlas/units/units_elite.jpg",
      width: 4000,
      height: 5600,
      cols: 4,
      rows: 8,
      cardWidth: 1000,
      cardHeight: 700,
      hasEvenOddLayout: true,
    },
    units_regular: {
      file: "atlas/units/units_regular.jpg",
      width: 4000,
      height: 5600,
      cols: 4,
      rows: 8,
      cardWidth: 1000,
      cardHeight: 700,
      hasEvenOddLayout: true,
    },
    wound: {
      file: "atlas/cards/wound.jpg",
      width: 1000,
      height: 1400,
      cols: 1,
      rows: 1,
      cardWidth: 1000,
      cardHeight: 1400,
    },
    tactics: {
      file: "atlas/tactics/tactics_spritesheet.png",
      width: 6000,
      height: 2800,
      cols: 6,
      rows: 2,
      cardWidth: 1000,
      cardHeight: 1400,
    },
  };
}

function createAtlasFixture(aaParts?: FixturePart[]) {
  const sheets = createBaseSheets();
  if (aaParts !== undefined) {
    sheets["advanced_actions"]!.parts = aaParts;
  }

  return {
    sheets,
    cards: {
      basic_actions: {},
      advanced_actions: {
        _description: "Advanced action cards (purple) - 8x6 grid, 1000x1400px per card",
        [CARD_FIRE_BOLT]: { col: 0, row: 0, color: "red" },
        [CARD_AMBUSH]: { col: 7, row: 2, color: "green" },
        [CARD_MAXIMAL_EFFECT]: { col: 0, row: 3, color: "red" },
        [CARD_CHILLING_STARE]: { col: 3, row: 5, color: "blue" },
      },
      spells: {},
      artifacts: {},
      wound: {},
      tactics: {},
    },
    units: { elite: {}, regular: {} },
    icons: { crystals: {} },
  };
}

function expectedCssStyle(
  sheetFile: string,
  sheetWidth: number,
  sheetHeight: number,
  col: number,
  physicalRow: number,
  cardWidth = CARD_WIDTH,
  rowHeight = CARD_HEIGHT,
  hasEvenOddLayout = false
) {
  const fullCardHeight = hasEvenOddLayout ? rowHeight * 2 : rowHeight;
  const insetX = cardWidth * SPRITE_INSET_FRACTION;
  const insetY = fullCardHeight * SPRITE_INSET_FRACTION;
  const visibleWidth = cardWidth - 2 * insetX;
  const visibleHeight = fullCardHeight - 2 * insetY;
  const scale = DISPLAY_HEIGHT / visibleHeight;
  const displayWidth = DISPLAY_HEIGHT * (visibleWidth / visibleHeight);
  const bgX = (col * cardWidth + insetX) * scale;
  const bgY = (physicalRow * rowHeight + insetY) * scale;

  return {
    backgroundImage: `url(/assets/${sheetFile})`,
    backgroundPosition: `-${bgX}px -${bgY}px`,
    backgroundSize: `${sheetWidth * scale}px ${sheetHeight * scale}px`,
    width: `${displayWidth}px`,
    height: `${DISPLAY_HEIGHT}px`,
  };
}

function stubAtlas(atlas: unknown) {
  const impl = Object.assign(
    async () => new Response(JSON.stringify(atlas), { status: 200 }),
    { preconnect: () => {} }
  ) as unknown as typeof fetch;
  return spyOn(globalThis, "fetch").mockImplementation(impl);
}

function mockAssetsLoad(sheetDimensions: Map<string, { width: number; height: number }>) {
  return spyOn(Assets, "load").mockImplementation(async (url) => {
    const key = String(url);
    const dims = sheetDimensions.get(key);
    if (!dims) {
      throw new Error(`Unexpected asset URL in mockAssetsLoad: ${key}`);
    }
    const source = new TextureSource({ width: dims.width, height: dims.height });
    return new Texture({ source });
  });
}

function sheetDimensionMap(sheets: Record<string, FixtureSheet>) {
  const dims = new Map<string, { width: number; height: number }>();
  for (const sheet of Object.values(sheets)) {
    dims.set(sheet.file, { width: sheet.width, height: sheet.height });
    for (const part of sheet.parts ?? []) {
      dims.set(part.file, { width: part.width, height: part.height });
    }
  }
  return dims;
}

describe("advanced actions split sprite sheet", () => {
  beforeEach(() => {
    disposeAllTextures();
    resetAtlasCache();
  });

  afterEach(() => {
    disposeAllTextures();
    resetAtlasCache();
  });

  it("resolves boundary cards in both CSS and Pixi paths when parts are configured", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    const fetchSpy = stubAtlas(atlas);
    const dims = sheetDimensionMap(atlas.sheets);
    const assetsSpy = mockAssetsLoad(
      new Map([...dims.entries()].map(([file, size]) => [`/assets/${file}`, size]))
    );

    try {
      await loadAtlas();

      const cases = [
        { cardId: CARD_FIRE_BOLT, sheetFile: SHEET_AA_PART_1, col: 0, localRow: 0 },
        { cardId: CARD_AMBUSH, sheetFile: SHEET_AA_PART_1, col: 7, localRow: 2 },
        { cardId: CARD_MAXIMAL_EFFECT, sheetFile: SHEET_AA_PART_2, col: 0, localRow: 0 },
        { cardId: CARD_CHILLING_STARE, sheetFile: SHEET_AA_PART_2, col: 3, localRow: 2 },
      ];

      for (const testCase of cases) {
        expect(getCardSpriteStyle(testCase.cardId, DISPLAY_HEIGHT)).toEqual(
          expectedCssStyle(
            testCase.sheetFile,
            PART_SHEET_WIDTH,
            PART_SHEET_HEIGHT,
            testCase.col,
            testCase.localRow
          )
        );

        expect(getCardSpriteData(testCase.cardId)).toEqual({
          src: `/assets/${testCase.sheetFile}`,
          spriteWidth: CARD_WIDTH,
          spriteHeight: CARD_HEIGHT,
          col: testCase.col,
          row: testCase.localRow,
          rowHeight: CARD_HEIGHT,
          sheetWidth: PART_SHEET_WIDTH,
          sheetHeight: PART_SHEET_HEIGHT,
        });

        const texture = await getCardTexture(testCase.cardId);
        const insetX = Math.round(CARD_WIDTH * SPRITE_INSET_FRACTION);
        const insetY = Math.round(CARD_HEIGHT * SPRITE_INSET_FRACTION);
        expect(texture.frame.x).toBe(testCase.col * CARD_WIDTH + insetX);
        expect(texture.frame.y).toBe(testCase.localRow * CARD_HEIGHT + insetY);
        expect(texture.frame.width).toBe(CARD_WIDTH - insetX * 2);
        expect(texture.frame.height).toBe(CARD_HEIGHT - insetY * 2);
      }

      const loadedUrls = assetsSpy.mock.calls.map((call) => String(call[0]));
      expect(loadedUrls).toEqual([
        `/assets/${SHEET_AA_PART_1}`,
        `/assets/${SHEET_AA_PART_1}`,
        `/assets/${SHEET_AA_PART_2}`,
        `/assets/${SHEET_AA_PART_2}`,
      ]);
      expect(loadedUrls).not.toContain(`/assets/${SHEET_AA_FULL}`);
    } finally {
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
    }
  });

  it("warms split sheets under 8192px via background warming and excludes the oversized parent sheet", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    const fetchSpy = stubAtlas(atlas);
    const dims = sheetDimensionMap(atlas.sheets);
    const assetsSpy = mockAssetsLoad(
      new Map([...dims.entries()].map(([file, size]) => [`/assets/${file}`, size]))
    );
    const harness = createPixiDomHarness();
    const win = window as unknown as {
      requestIdleCallback?: (cb: () => void) => number;
    };
    const prevIdle = win.requestIdleCallback;
    win.requestIdleCallback = (cb: () => void) => {
      globalThis.setTimeout(cb, 0);
      return 1;
    };

    try {
      setSoftwareWebGLRendererForTests(false);
      await loadAtlas();
      const sheetFiles = getAtlasSheetFiles();
      const warmFiles = getBackgroundWarmSheetFiles();
      expect(sheetFiles).toHaveLength(11);
      expect(warmFiles).toHaveLength(10);
      expect(sheetFiles).toContain(SHEET_AA_PART_1);
      expect(sheetFiles).toContain(SHEET_AA_PART_2);
      expect(sheetFiles).not.toContain(SHEET_AA_FULL);

      for (const file of sheetFiles) {
        const size = dims.get(file);
        expect(size).toBeDefined();
        expect(size!.width).toBeLessThanOrEqual(WEBGL_MAX_TEXTURE_SIZE);
        expect(size!.height).toBeLessThanOrEqual(WEBGL_MAX_TEXTURE_SIZE);
      }

      armBackgroundSpriteWarming({ initialDelayMs: 0, interSheetDelayMs: 0 });
      notifyIntroCompleteForSpriteWarming();
      const deadline = Date.now() + 2_000;
      while (assetsSpy.mock.calls.length < warmFiles.length && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 15));
      }

      const loadedUrls = assetsSpy.mock.calls.map((call) => String(call[0]));
      expect(loadedUrls).toEqual(warmFiles.map((file) => `/assets/${file}`));
      expect(loadedUrls).not.toContain(`/assets/${SHEET_AA_FULL}`);
    } finally {
      setSoftwareWebGLRendererForTests(null);
      if (prevIdle === undefined) delete win.requestIdleCallback;
      else win.requestIdleCallback = prevIdle;
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("falls back to the parent sheet when parts are absent or empty", async () => {
    for (const parts of [undefined, []]) {
      disposeAllTextures();
      resetAtlasCache();

      const atlas = createAtlasFixture(parts);
      const fetchSpy = stubAtlas(atlas);
      const dims = sheetDimensionMap(atlas.sheets);
      const assetsSpy = mockAssetsLoad(
        new Map([...dims.entries()].map(([file, size]) => [`/assets/${file}`, size]))
      );
      const harness = createPixiDomHarness();
      const win = window as unknown as {
        requestIdleCallback?: (cb: () => void) => number;
      };
      const prevIdle = win.requestIdleCallback;
      win.requestIdleCallback = (cb: () => void) => {
        globalThis.setTimeout(cb, 0);
        return 1;
      };

      try {
        setSoftwareWebGLRendererForTests(false);
        await loadAtlas();
        const sheetFiles = getAtlasSheetFiles();
        const warmFiles = getBackgroundWarmSheetFiles();
        expect(sheetFiles).toHaveLength(10);
        expect(sheetFiles).toContain(SHEET_AA_FULL);
        expect(sheetFiles).not.toContain(SHEET_AA_PART_1);
        expect(sheetFiles).not.toContain(SHEET_AA_PART_2);

        armBackgroundSpriteWarming({ initialDelayMs: 0, interSheetDelayMs: 0 });
        notifyIntroCompleteForSpriteWarming();
        const deadline = Date.now() + 2_000;
        while (assetsSpy.mock.calls.length < warmFiles.length && Date.now() < deadline) {
          await new Promise((r) => setTimeout(r, 15));
        }

        const loadedUrls = assetsSpy.mock.calls.map((call) => String(call[0]));
        expect(loadedUrls).toContain(`/assets/${SHEET_AA_FULL}`);

        expect(getCardSpriteStyle(CARD_MAXIMAL_EFFECT, DISPLAY_HEIGHT)).toEqual(
          expectedCssStyle(SHEET_AA_FULL, FULL_SHEET_WIDTH, FULL_SHEET_HEIGHT, 0, 3)
        );
        expect(getCardSpriteData(CARD_CHILLING_STARE)).toEqual({
          src: `/assets/${SHEET_AA_FULL}`,
          spriteWidth: CARD_WIDTH,
          spriteHeight: CARD_HEIGHT,
          col: 3,
          row: 5,
          rowHeight: CARD_HEIGHT,
          sheetWidth: FULL_SHEET_WIDTH,
          sheetHeight: FULL_SHEET_HEIGHT,
        });

        const texture = await getCardTexture(CARD_CHILLING_STARE);
        const insetX = Math.round(CARD_WIDTH * SPRITE_INSET_FRACTION);
        const insetY = Math.round(CARD_HEIGHT * SPRITE_INSET_FRACTION);
        expect(texture.frame.x).toBe(3000 + insetX);
        expect(texture.frame.y).toBe(7000 + insetY);
      } finally {
        setSoftwareWebGLRendererForTests(null);
        if (prevIdle === undefined) delete win.requestIdleCallback;
        else win.requestIdleCallback = prevIdle;
        assetsSpy.mockRestore();
        fetchSpy.mockRestore();
        await harness.cleanup();
      }
    }
  });

  it("returns null for out-of-range rows and handles even/odd split parts", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    const artifactsSheet = atlas.sheets["artifacts"]!;
    artifactsSheet.parts = [
      { file: SHEET_ARTIFACTS_PART_1, width: 5000, height: 3500, cols: 5, rows: 5, rowStart: 0 },
      { file: SHEET_ARTIFACTS_PART_2, width: 5000, height: 3500, cols: 5, rows: 5, rowStart: 5 },
    ];
    Object.assign(atlas.cards.advanced_actions, {
      [CARD_OUT_OF_RANGE_LOW]: { col: 0, row: -1, color: "red" },
      [CARD_OUT_OF_RANGE_HIGH]: { col: 0, row: 6, color: "red" },
      [CARD_OUT_OF_RANGE_COL]: { col: 8, row: 0, color: "red" },
    });
    Object.assign(atlas.cards.artifacts, {
      [CARD_ARTIFACT_STRADDLE]: { col: 0, row: 2, color: "gold" },
      [CARD_ARTIFACT_SPLIT_OK]: { col: 2, row: 3, color: "gold" },
    });

    const fetchSpy = stubAtlas(atlas);
    try {
      await loadAtlas();

      expect(getCardSpriteStyle(CARD_OUT_OF_RANGE_LOW)).toBeNull();
      expect(getCardSpriteData(CARD_OUT_OF_RANGE_LOW)).toBeNull();
      expect(getCardSpriteStyle(CARD_OUT_OF_RANGE_HIGH)).toBeNull();
      expect(getCardSpriteData(CARD_OUT_OF_RANGE_HIGH)).toBeNull();
      expect(getCardSpriteStyle(CARD_OUT_OF_RANGE_COL)).toBeNull();
      expect(getCardSpriteData(CARD_OUT_OF_RANGE_COL)).toBeNull();

      // Logical row 2 spans physical rows [4, 6), which straddles the 5-row boundary.
      expect(getCardSpriteStyle(CARD_ARTIFACT_STRADDLE)).toBeNull();
      expect(getCardSpriteData(CARD_ARTIFACT_STRADDLE)).toBeNull();

      // Logical row 3 spans physical rows [6, 8), which lands at local row 1 of part 2.
      expect(getCardSpriteStyle(CARD_ARTIFACT_SPLIT_OK, DISPLAY_HEIGHT)).toEqual(
        expectedCssStyle(SHEET_ARTIFACTS_PART_2, 5000, 3500, 2, 1, 1000, 700, true)
      );
      expect(getCardSpriteData(CARD_ARTIFACT_SPLIT_OK)).toEqual({
        src: `/assets/${SHEET_ARTIFACTS_PART_2}`,
        spriteWidth: 1000,
        spriteHeight: 1400,
        col: 2,
        row: 1,
        rowHeight: 700,
        sheetWidth: 5000,
        sheetHeight: 3500,
      });
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("deduplicates repeated part file paths when listing warmup sheets", async () => {
    const duplicateParts: FixturePart[] = [
      { ...AA_SPLIT_PARTS[0]! },
      { ...AA_SPLIT_PARTS[0]!, rowStart: 3 },
    ];
    const atlas = createAtlasFixture(duplicateParts);
    const fetchSpy = stubAtlas(atlas);

    try {
      await loadAtlas();
      const sheetFiles = getAtlasSheetFiles();
      expect(sheetFiles.filter((file) => file === SHEET_AA_PART_1)).toHaveLength(1);
      expect(sheetFiles).toHaveLength(10);
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("returns null for out-of-range rows and columns on unsplit sheets", async () => {
    const atlas = createAtlasFixture();
    Object.assign(atlas.cards.advanced_actions, {
      [CARD_OUT_OF_RANGE_LOW]: { col: 0, row: -1, color: "red" },
      [CARD_OUT_OF_RANGE_HIGH]: { col: 0, row: 6, color: "red" },
      [CARD_OUT_OF_RANGE_COL]: { col: 8, row: 0, color: "red" },
    });
    const fetchSpy = stubAtlas(atlas);

    try {
      await loadAtlas();

      expect(getCardSpriteStyle(CARD_OUT_OF_RANGE_LOW)).toBeNull();
      expect(getCardSpriteData(CARD_OUT_OF_RANGE_LOW)).toBeNull();
      expect(getCardSpriteStyle(CARD_OUT_OF_RANGE_HIGH)).toBeNull();
      expect(getCardSpriteData(CARD_OUT_OF_RANGE_HIGH)).toBeNull();
      expect(getCardSpriteStyle(CARD_OUT_OF_RANGE_COL)).toBeNull();
      expect(getCardSpriteData(CARD_OUT_OF_RANGE_COL)).toBeNull();
      expect(getCardSpriteStyle(CARD_FIRE_BOLT)).not.toBeNull();
      expect(getCardSpriteData(CARD_FIRE_BOLT)).not.toBeNull();
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("rejects malformed parts entries instead of resolving or warming them", async () => {
    const malformedCases: FixturePart[][] = [
      [{ ...AA_SPLIT_PARTS[0]!, file: "   " }],
      [{ ...AA_SPLIT_PARTS[0]!, rows: 0 }],
      [{ ...AA_SPLIT_PARTS[0]!, rowStart: -1 }],
      [{ ...AA_SPLIT_PARTS[0]!, cols: 0 }],
      [
        { ...AA_SPLIT_PARTS[0]!, rows: 4, rowStart: 0 },
        { ...AA_SPLIT_PARTS[1]!, rows: 3, rowStart: 3 },
      ],
    ];

    for (const parts of malformedCases) {
      resetAtlasCache();
      const atlas = createAtlasFixture(parts);
      const fetchSpy = stubAtlas(atlas);

      try {
        await loadAtlas();
        expect(getCardSpriteStyle(CARD_FIRE_BOLT)).toBeNull();
        expect(getCardSpriteData(CARD_FIRE_BOLT)).toBeNull();
        const sheetFiles = getAtlasSheetFiles();
        expect(sheetFiles).toHaveLength(9);
        expect(sheetFiles).not.toContain(SHEET_AA_FULL);
        expect(sheetFiles).not.toContain(SHEET_AA_PART_1);
        expect(sheetFiles).not.toContain(SHEET_AA_PART_2);
      } finally {
        fetchSpy.mockRestore();
      }
    }
  });

  it("ignores an in-flight loadAtlas response after resetAtlasCache is called", async () => {
    let resolveStale!: (response: Response) => void;
    const staleAtlas = createAtlasFixture();
    const freshAtlas = createAtlasFixture(AA_SPLIT_PARTS);
    let callCount = 0;

    const fetchSpy = spyOn(globalThis, "fetch").mockImplementation(
      Object.assign(
        async () => {
          callCount += 1;
          if (callCount === 1) {
            return new Promise<Response>((resolve) => {
              resolveStale = resolve;
            });
          }
          return new Response(JSON.stringify(freshAtlas), { status: 200 });
        },
        { preconnect: () => {} }
      ) as unknown as typeof fetch
    );

    try {
      const firstLoad = loadAtlas();
      resetAtlasCache();
      resolveStale(new Response(JSON.stringify(staleAtlas), { status: 200 }));
      await firstLoad;

      expect(getAtlasSheetFiles()).toEqual([]);
      expect(getCardSpriteStyle(CARD_FIRE_BOLT)).toBeNull();
      expect(getCardSpriteData(CARD_FIRE_BOLT)).toBeNull();

      await loadAtlas();
      expect(getAtlasSheetFiles()).toHaveLength(11);
      expect(getCardSpriteData(CARD_MAXIMAL_EFFECT)?.src).toBe(`/assets/${SHEET_AA_PART_2}`);
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("resolves unit sprite data with even/odd layout and heroes -> heroes_1 fallback", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    Object.assign(atlas.units.regular, {
      _description: "Regular units",
      [UNIT_PEASANTS_ID]: { sheet: "units_regular", col: 2, row: 3 },
    });
    Object.assign(atlas.units.elite, {
      _description: "Elite units",
      [UNIT_HEROES_1_ID]: { sheet: "units_elite", col: 1, row: 2 },
    });
    const fetchSpy = stubAtlas(atlas);

    try {
      await loadAtlas();

      expect(getUnitSpriteData(UNIT_PEASANTS_ID)).toEqual({
        src: "/assets/atlas/units/units_regular.jpg",
        spriteWidth: 1000,
        spriteHeight: 1400,
        col: 2,
        row: 6,
        rowHeight: 700,
        sheetWidth: 4000,
        sheetHeight: 5600,
      });

      const heroes1Data = getUnitSpriteData(UNIT_HEROES_1_ID);
      const heroesFallbackData = getUnitSpriteData(UNIT_HEROES_ID);
      expect(heroesFallbackData).toEqual(heroes1Data);
      expect(heroes1Data).toEqual({
        src: "/assets/atlas/units/units_elite.jpg",
        spriteWidth: 1000,
        spriteHeight: 1400,
        col: 1,
        row: 4,
        rowHeight: 700,
        sheetWidth: 4000,
        sheetHeight: 5600,
      });

      expect(getUnitSpriteData(UNIT_MISSING_ID)).toBeNull();
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("keeps getInsetSpriteSourceRect in parity with getCardSpriteStyle and getUnitSpriteStyle", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    Object.assign(atlas.units.regular, {
      [UNIT_PEASANTS_ID]: { sheet: "units_regular", col: 2, row: 3 },
    });
    const fetchSpy = stubAtlas(atlas);

    try {
      await loadAtlas();

      const cases = [
        {
          data: getCardSpriteData(CARD_MAXIMAL_EFFECT),
          style: getCardSpriteStyle(CARD_MAXIMAL_EFFECT, DISPLAY_HEIGHT),
          displayHeight: DISPLAY_HEIGHT,
          expectedRect: {
            sx: 20,
            sy: 28,
            sw: 960,
            sh: 1344,
            aspectRatio: 960 / 1344,
          },
        },
        {
          data: getUnitSpriteData(UNIT_PEASANTS_ID),
          style: getUnitSpriteStyle(UNIT_PEASANTS_ID, 140),
          displayHeight: 140,
          expectedRect: {
            sx: 2020,
            sy: 4228,
            sw: 960,
            sh: 1344,
            aspectRatio: 960 / 1344,
          },
        },
      ];

      for (const entry of cases) {
        expect(entry.data).not.toBeNull();
        expect(entry.style).not.toBeNull();
        const rect = getInsetSpriteSourceRect(entry.data!);
        expect(rect).toEqual(entry.expectedRect);
        const scale = entry.displayHeight / rect.sh;

        expect(entry.style!.backgroundImage).toBe(`url(${entry.data!.src})`);
        expect(entry.style!.backgroundPosition).toBe(`-${rect.sx * scale}px -${rect.sy * scale}px`);
        expect(entry.style!.backgroundSize).toBe(
          `${entry.data!.sheetWidth * scale}px ${entry.data!.sheetHeight * scale}px`
        );
        expect(entry.style!.width).toBe(`${entry.displayHeight * rect.aspectRatio}px`);
        expect(entry.style!.height).toBe(`${entry.displayHeight}px`);
      }
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("matches precomputeUnitStyles precedence when a unit ID exists in both elite and regular", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    Object.assign(atlas.units.elite, {
      [UNIT_DUPLICATE_ID]: { sheet: "units_elite", col: 0, row: 1 },
    });
    Object.assign(atlas.units.regular, {
      [UNIT_DUPLICATE_ID]: { sheet: "units_regular", col: 3, row: 2 },
    });
    const fetchSpy = stubAtlas(atlas);

    try {
      await loadAtlas();

      const data = getUnitSpriteData(UNIT_DUPLICATE_ID);
      const style = getUnitSpriteStyle(UNIT_DUPLICATE_ID, DISPLAY_HEIGHT);
      expect(data).toEqual({
        src: "/assets/atlas/units/units_regular.jpg",
        spriteWidth: 1000,
        spriteHeight: 1400,
        col: 3,
        row: 4,
        rowHeight: 700,
        sheetWidth: 4000,
        sheetHeight: 5600,
      });
      const expected = expectedCssStyle(
        "atlas/units/units_regular.jpg",
        4000,
        5600,
        3,
        4,
        1000,
        700,
        true
      );
      expect(style!.backgroundImage).toBe(expected.backgroundImage);
      expect(style!.height).toBe(expected.height);
      const parsePair = (value: string) =>
        value.split(" ").map((token) => Number.parseFloat(token));
      const [actualPosX, actualPosY] = parsePair(style!.backgroundPosition);
      const [expectedPosX, expectedPosY] = parsePair(expected.backgroundPosition);
      expect(actualPosX).toBeCloseTo(expectedPosX!, 8);
      expect(actualPosY).toBeCloseTo(expectedPosY!, 8);
      const [actualSizeW, actualSizeH] = parsePair(style!.backgroundSize);
      const [expectedSizeW, expectedSizeH] = parsePair(expected.backgroundSize);
      expect(actualSizeW).toBeCloseTo(expectedSizeW!, 8);
      expect(actualSizeH).toBeCloseTo(expectedSizeH!, 8);
      expect(Number.parseFloat(style!.width)).toBeCloseTo(Number.parseFloat(expected.width), 8);
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it("returns both colors for dual-color UE cards from legacy single-color atlas and optional colors array", async () => {
    const atlas = createAtlasFixture(AA_SPLIT_PARTS);
    Object.assign(atlas.cards.advanced_actions, {
      [CARD_CHILLING_STARE]: { col: 3, row: 5, color: "blue" },
      explosive_bolt: { col: 1, row: 5, color: "red", colors: ["red", "white"] },
    });
    const fetchSpy = stubAtlas(atlas);
    try {
      await loadAtlas();
      expect(getCardManaColors(CARD_CHILLING_STARE)).toEqual(["blue", "white"]);
      expect(getCardManaColor(CARD_CHILLING_STARE)).toBeNull();
      expect(getCardManaColors("explosive_bolt" as CardId)).toEqual(["red", "white"]);
      expect(getCardManaColors(CARD_FIRE_BOLT)).toEqual(["red"]);
      expect(getCardManaColor(CARD_FIRE_BOLT)).toBe("red");
    } finally {
      fetchSpy.mockRestore();
    }
  });
});
