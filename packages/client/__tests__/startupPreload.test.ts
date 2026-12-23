import { afterEach, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import {
  armBackgroundSpriteWarming,
  disposeAllTextures,
  notifyIntroCompleteForSpriteWarming,
  suspendBackgroundSpriteWarming,
} from "../src/utils/pixiTextureLoader";
import {
  isSoftwareWebGLRenderer,
  setSoftwareWebGLRendererForTests,
  shouldSkipSpeculativeAssetWarming,
} from "../src/utils/webglCapabilities";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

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
    tactics: {
      file: "atlas/tactics/tactics_spritesheet.png",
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
    setSoftwareWebGLRendererForTests(null);
  });

  afterEach(() => {
    disposeAllTextures();
    resetAtlasCache();
    setSoftwareWebGLRendererForTests(null);
  });

  it("renders the app before arming post-intro sprite warming and avoids eager startup preloads", async () => {
    const source = await Bun.file(new URL("../src/main.tsx", import.meta.url)).text();

    const renderIndex = source.indexOf("createRoot(rootElement).render");
    const armIndex = source.indexOf("armBackgroundSpriteWarming()");

    expect(renderIndex).toBeGreaterThan(-1);
    expect(armIndex).toBeGreaterThan(renderIndex);
    expect(source).not.toContain("preloadAllSpriteSheets(");
  });

  it("defers background warming until intro completes, excludes DOM-only tactics sheet, and honors suspend/resume gates", async () => {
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
      await loadAtlas();

      // Calling notify before arming does nothing (keeps unit tests isolated).
      notifyIntroCompleteForSpriteWarming();
      await new Promise((r) => setTimeout(r, 25));
      expect(loaded).toEqual([]);

      // Arming alone does not eagerly fetch sheets on lobby/setup screens.
      armBackgroundSpriteWarming({ initialDelayMs: 0, interSheetDelayMs: 0 });
      await new Promise((r) => setTimeout(r, 25));
      expect(loaded).toEqual([]);

      // Suspending during an active intro holds warming until released.
      const release = suspendBackgroundSpriteWarming();
      notifyIntroCompleteForSpriteWarming();
      await new Promise((r) => setTimeout(r, 25));
      expect(loaded).toEqual([]);

      release();
      const deadline = Date.now() + 1_500;
      while (loaded.length < 2 && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 20));
      }
      // Give any accidental extra sheet load a moment to surface.
      await new Promise((r) => setTimeout(r, 30));
      expect(loaded).toEqual([
        "/assets/atlas/cards/basic_actions.jpg",
        "/assets/atlas/cards/spells.jpg",
      ]);
    } finally {
      if (prevIdle === undefined) delete win.requestIdleCallback;
      else win.requestIdleCallback = prevIdle;
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("keeps warming suspended across back-to-back release and re-suspend before resumption", async () => {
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
      await loadAtlas();
      armBackgroundSpriteWarming({ initialDelayMs: 0, interSheetDelayMs: 0 });
      const releaseFirst = suspendBackgroundSpriteWarming();
      notifyIntroCompleteForSpriteWarming();
      await new Promise((r) => setTimeout(r, 20));
      expect(loaded).toEqual([]);

      // Simulate a transient release immediately followed by a new suspension
      // before microtasks flush; the warmer must re-check suspendCount and stay paused.
      releaseFirst();
      const releaseSecond = suspendBackgroundSpriteWarming();
      await new Promise((r) => setTimeout(r, 30));
      expect(loaded).toEqual([]);

      releaseSecond();
      const deadline = Date.now() + 1_500;
      while (loaded.length < 2 && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 20));
      }
      expect(loaded).toEqual([
        "/assets/atlas/cards/basic_actions.jpg",
        "/assets/atlas/cards/spells.jpg",
      ]);
    } finally {
      if (prevIdle === undefined) delete win.requestIdleCallback;
      else win.requestIdleCallback = prevIdle;
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("skips speculative background warming on software WebGL renderers", async () => {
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
    const harness = createPixiDomHarness();
    let idleCallbacks = 0;
    const win = window as unknown as {
      requestIdleCallback?: (cb: () => void) => number;
    };
    const prevIdle = win.requestIdleCallback;
    win.requestIdleCallback = (cb: () => void) => {
      idleCallbacks += 1;
      globalThis.setTimeout(cb, 0);
      return idleCallbacks;
    };

    try {
      await loadAtlas();
      setSoftwareWebGLRendererForTests(true);
      expect(isSoftwareWebGLRenderer()).toBe(true);

      armBackgroundSpriteWarming({ initialDelayMs: 0, interSheetDelayMs: 0 });
      notifyIntroCompleteForSpriteWarming();
      // With requestIdleCallback stubbed to 0ms, an unguarded warmer loads within
      // a few milliseconds; waiting 40ms makes this assertion genuinely falsifiable.
      await new Promise((r) => setTimeout(r, 40));

      expect(idleCallbacks).toBe(0);
      expect(loaded).toEqual([]);

      // Control check: disabling the software-WebGL flag in the same setup warms immediately.
      setSoftwareWebGLRendererForTests(false);
      notifyIntroCompleteForSpriteWarming();
      const deadline = Date.now() + 1_500;
      while (loaded.length < 2 && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 20));
      }
      expect(idleCallbacks).toBeGreaterThan(0);
      expect(loaded).toEqual([
        "/assets/atlas/cards/basic_actions.jpg",
        "/assets/atlas/cards/spells.jpg",
      ]);
    } finally {
      if (prevIdle === undefined) delete win.requestIdleCallback;
      else win.requestIdleCallback = prevIdle;
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("detects software WebGL renderers via renderer string or failIfMajorPerformanceCaveat without calling loseContext", async () => {
    const harness = createPixiDomHarness();
    const loseContextCalls: number[] = [];
    const origGetContext = HTMLCanvasElement.prototype.getContext;
    const mockGetContext = (
      mode: "swiftshader" | "hardware" | "caveat-only" | "none",
    ) => {
      return spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
        function (
          this: HTMLCanvasElement,
          type: string,
          attrs?: WebGLContextAttributes,
        ) {
          if (type !== "webgl2" && type !== "webgl") return null;
          if (mode === "none") return null;
          if (mode === "caveat-only" && attrs?.failIfMajorPerformanceCaveat) return null;
          return {
            RENDERER: 0x1f01,
            getExtension: (name: string) => {
              if (name === "WEBGL_debug_renderer_info") {
                return { UNMASKED_RENDERER_WEBGL: 0x9246 };
              }
              if (name === "WEBGL_lose_context") {
                return { loseContext: () => loseContextCalls.push(1) };
              }
              return null;
            },
            getParameter: () =>
              mode === "swiftshader"
                ? "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device), SwiftShader driver)"
                : "ANGLE (Apple, Apple M3 Pro, OpenGL 4.1)",
          } as unknown as WebGL2RenderingContext;
        } as unknown as typeof origGetContext,
      );
    };

    try {
      let spy = mockGetContext("swiftshader");
      try {
        setSoftwareWebGLRendererForTests(null);
        expect(isSoftwareWebGLRenderer()).toBe(true);
      } finally {
        spy.mockRestore();
      }

      spy = mockGetContext("hardware");
      try {
        setSoftwareWebGLRendererForTests(null);
        expect(isSoftwareWebGLRenderer()).toBe(false);
      } finally {
        spy.mockRestore();
      }

      spy = mockGetContext("caveat-only");
      try {
        setSoftwareWebGLRendererForTests(null);
        expect(isSoftwareWebGLRenderer()).toBe(true);
      } finally {
        spy.mockRestore();
      }

      spy = mockGetContext("none");
      try {
        setSoftwareWebGLRendererForTests(null);
        expect(isSoftwareWebGLRenderer()).toBe(false);
      } finally {
        spy.mockRestore();
      }

      expect(loseContextCalls).toEqual([]);
    } finally {
      await harness.cleanup();
    }
  });

  it("skips speculative warming when navigator.connection.saveData is enabled", async () => {
    const harness = createPixiDomHarness();
    const nav = navigator as Navigator & { connection?: { saveData?: boolean } };
    const origConnectionDescriptor = Object.getOwnPropertyDescriptor(nav, "connection");

    try {
      setSoftwareWebGLRendererForTests(false);
      Object.defineProperty(nav, "connection", {
        value: { saveData: false },
        configurable: true,
        writable: true,
      });
      expect(shouldSkipSpeculativeAssetWarming()).toBe(false);

      Object.defineProperty(nav, "connection", {
        value: { saveData: true },
        configurable: true,
        writable: true,
      });
      expect(shouldSkipSpeculativeAssetWarming()).toBe(true);
    } finally {
      if (origConnectionDescriptor) {
        Object.defineProperty(nav, "connection", origConnectionDescriptor);
      } else {
        delete nav.connection;
      }
      await harness.cleanup();
    }
  });
});
