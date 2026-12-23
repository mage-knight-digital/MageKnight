import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import {
  armBackgroundSpriteWarming,
  disposeAllTextures,
  notifyIntroCompleteForSpriteWarming,
  suspendBackgroundSpriteWarming,
} from "../src/utils/pixiTextureLoader";

const TEST_ATLAS = {
  sheets: {
    basic_actions: {
      file: "atlas/cards/basic_actions.jpg",
      width: 1000,
      height: 1400,
      cols: 1,
      rows: 1,
      cardWidth: 1000,
      cardHeight: 1400,
    },
    spells: {
      file: "atlas/cards/spells.jpg",
      width: 1000,
      height: 1400,
      cols: 1,
      rows: 1,
      cardWidth: 1000,
      cardHeight: 1400,
    },
  },
  cards: {
    basic_actions: {},
    advanced_actions: {},
    spells: {},
    artifacts: {},
    wound: {},
    tactics: {},
  },
  units: { elite: {}, regular: {} },
  icons: { crystals: {} },
};

describe("client startup preloading", () => {
  beforeEach(() => {
    disposeAllTextures();
    resetAtlasCache();
  });

  afterEach(() => {
    disposeAllTextures();
    resetAtlasCache();
  });

  it("renders the app before arming post-intro sprite warming and avoids eager startup preloads", async () => {
    const source = await Bun.file(new URL("../src/main.tsx", import.meta.url)).text();

    const renderIndex = source.indexOf("createRoot(rootElement).render");
    const armIndex = source.indexOf("armBackgroundSpriteWarming()");

    expect(renderIndex).toBeGreaterThan(-1);
    expect(armIndex).toBeGreaterThan(renderIndex);
    expect(source).not.toContain("preloadAllSpriteSheets(");
  });

  it("defers background warming until intro completes and honors suspend/resume gates", async () => {
    const fetchSpy = spyOn(globalThis, "fetch").mockImplementation(
      Object.assign(
        async () => new Response(JSON.stringify(TEST_ATLAS), { status: 200 }),
        { preconnect: () => {} },
      ) as unknown as typeof fetch,
    );
    const loaded: string[] = [];
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      loaded.push(String(url));
      return Texture.WHITE;
    }) as typeof Assets.load);
    const win = (globalThis as unknown as {
      window?: { requestIdleCallback?: (cb: () => void) => number };
    }).window;
    const prevIdle = win?.requestIdleCallback;
    if (win) {
      win.requestIdleCallback = (cb: () => void) => {
        globalThis.setTimeout(cb, 0);
        return 1;
      };
    }

    try {
      await loadAtlas();

      // Calling notify before arming does nothing (keeps unit tests isolated).
      notifyIntroCompleteForSpriteWarming();
      await new Promise((r) => setTimeout(r, 20));
      expect(loaded).toEqual([]);

      // Arming alone does not eagerly fetch sheets on lobby/setup screens.
      armBackgroundSpriteWarming();
      await new Promise((r) => setTimeout(r, 20));
      expect(loaded).toEqual([]);

      // Suspending during an active intro holds warming until released.
      const release = suspendBackgroundSpriteWarming();
      notifyIntroCompleteForSpriteWarming();
      await new Promise((r) => setTimeout(r, 20));
      expect(loaded).toEqual([]);

      release();
      const deadline = Date.now() + 1_500;
      while (loaded.length < 2 && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 20));
      }
      expect(loaded).toEqual([
        "/assets/atlas/cards/basic_actions.jpg",
        "/assets/atlas/cards/spells.jpg",
      ]);
    } finally {
      if (win) {
        if (prevIdle === undefined) delete win.requestIdleCallback;
        else win.requestIdleCallback = prevIdle;
      }
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
    }
  });
});
