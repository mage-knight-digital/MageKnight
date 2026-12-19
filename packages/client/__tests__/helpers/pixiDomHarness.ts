import { spyOn } from "bun:test";
import { Application, Container, Rectangle } from "pixi.js";
import { act, Fragment, createElement, useEffect, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import type { Window } from "happy-dom";
import {
  CARD_MARCH,
  CARD_WOUND,
  TACTIC_EARLY_BIRD,
  TACTIC_PLANNING,
  TACTIC_RETHINK,
  TACTIC_THE_RIGHT_MOMENT,
  UNIT_PEASANTS,
  UNIT_UTEM_SWORDSMEN,
} from "@mage-knight/shared";
import { usePixiApp } from "../../src/contexts/PixiAppContext";
import { installHappyDomGlobals } from "./domTestHarness";

const noop = () => {};

export interface PixiDomHarness {
  readonly dom: Window;
  readonly host: HTMLDivElement;
  readonly root: ReturnType<typeof createRoot>;
  cleanup(): Promise<void>;
}

export function createPixiDomHarness(
  options: { width?: number; height?: number } = {}
): PixiDomHarness {
  const { width = 1280, height = 800 } = options;
  let sessionRef: ReturnType<typeof installHappyDomGlobals> | null = null;

  // Install core DOM globals first, then overlay Pixi-specific browser globals using the same window.
  const base = installHappyDomGlobals({ innerWidth: width, innerHeight: height });
  sessionRef = base;
  const dom = base.happyWindow;
  const pixiExtra: Record<string, unknown> = {
    HTMLSelectElement: dom.HTMLSelectElement,
    HTMLCanvasElement: dom.HTMLCanvasElement,
    CanvasRenderingContext2D: class {},
    Audio: class {
      preload = "";
      volume = 0;
      currentTime = 0;
      play() {
        return Promise.resolve();
      }
    },
    MouseEvent: dom.MouseEvent,
    DOMRect: dom.DOMRect,
    requestAnimationFrame: (cb: FrameRequestCallback) =>
      dom.setTimeout(() => cb(performance.now()), 0) as unknown as number,
    cancelAnimationFrame: (id: number) =>
      dom.clearTimeout(id as unknown as ReturnType<typeof setTimeout>),
    addEventListener: dom.addEventListener.bind(dom),
    removeEventListener: dom.removeEventListener.bind(dom),
  };
  const prevPixiExtra = Object.fromEntries(
    Object.keys(pixiExtra).map((key) => [key, Reflect.get(globalThis, key)])
  );
  Object.assign(globalThis, pixiExtra);

  // Provide minimal 2D context metrics so Pixi Text can measure labels in happy-dom.
  const canvasProto = dom.HTMLCanvasElement.prototype as unknown as {
    getContext: (type: string) => unknown;
  };
  canvasProto.getContext = (type: string) => {
    if (type !== "2d") return null;
    return {
      font: "",
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      save: noop,
      restore: noop,
      scale: noop,
      translate: noop,
      clearRect: noop,
      fillRect: noop,
      strokeRect: noop,
      fillText: noop,
      strokeText: noop,
      drawImage: noop,
      beginPath: noop,
      arc: noop,
      fill: noop,
      stroke: noop,
      createRadialGradient: () => ({ addColorStop: noop }),
      createLinearGradient: () => ({ addColorStop: noop }),
      measureText: (text: string) => ({
        width: text.length * 8,
        actualBoundingBoxAscent: 12,
        actualBoundingBoxDescent: 4,
        fontBoundingBoxAscent: 14,
        fontBoundingBoxDescent: 4,
      }),
      getImageData: (_x: number, _y: number, w: number, h: number) => ({
        data: new Uint8ClampedArray(Math.max(1, w * h * 4)),
      }),
    };
  };

  const host = dom.document.createElement("div") as unknown as HTMLDivElement;
  dom.document.body.appendChild(
    host as unknown as Parameters<typeof dom.document.body.appendChild>[0]
  );
  const root = createRoot(host);

  return {
    dom,
    host,
    root,
    async cleanup() {
      await act(async () => {
        root.unmount();
      });
      Object.assign(globalThis, prevPixiExtra);
      sessionRef?.restore();
    },
  };
}

function attachMockPixiRenderer(app: Application, width: number, height: number): void {
  const canvas = document.createElement("canvas");
  app.renderer = {
    canvas,
    screen: new Rectangle(0, 0, width, height),
    on: noop,
    off: noop,
    render: noop,
    destroy() {
      canvas.remove();
    },
  } as unknown as Application["renderer"];
  for (const plugin of Application._plugins) {
    plugin.init.call(app, { autoStart: false });
  }
}

/** Replace the GPU renderer on `Application.prototype.init` while keeping real Pixi plugins. */
export function spyMockPixiApplicationInit(width = 1280, height = 800) {
  return spyOn(Application.prototype, "init").mockImplementation(async function (
    this: Application
  ) {
    attachMockPixiRenderer(this, width, height);
  });
}

/** Create an initialized headless Pixi Application with an overlay layer attached. */
export function createMockPixiApp(
  width = 1280,
  height = 800
): { app: Application; overlayLayer: Container } {
  const app = new Application();
  attachMockPixiRenderer(app, width, height);
  const overlayLayer = new Container();
  overlayLayer.sortableChildren = true;
  app.stage.addChild(overlayLayer);
  return { app, overlayLayer };
}

const MINIMAL_ATLAS = {
  sheets: {
    basic_actions: {
      file: "sheets/basic_actions.webp",
      width: 200,
      height: 300,
      cols: 1,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    spells: {
      file: "sheets/spells.webp",
      width: 200,
      height: 300,
      cols: 1,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    wound: {
      file: "sheets/wound.webp",
      width: 200,
      height: 300,
      cols: 1,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    tactics: {
      file: "sheets/tactics.webp",
      width: 400,
      height: 600,
      cols: 2,
      rows: 2,
      cardWidth: 200,
      cardHeight: 300,
    },
    units_regular: {
      file: "sheets/units_regular.webp",
      width: 400,
      height: 300,
      cols: 2,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    crystals: {
      file: "sheets/crystals.webp",
      width: 64,
      height: 64,
      cols: 1,
      rows: 1,
      iconWidth: 64,
      iconHeight: 64,
    },
  },
  cards: {
    basic_actions: {
      [CARD_MARCH]: { col: 0, row: 0, color: "green" },
    },
    advanced_actions: {},
    spells: {},
    artifacts: {},
    wound: {
      [CARD_WOUND]: { col: 0, row: 0, color: "gray" },
    },
    tactics: {
      [TACTIC_EARLY_BIRD]: { col: 0, row: 0, color: "day" },
      [TACTIC_RETHINK]: { col: 1, row: 0, color: "day" },
      [TACTIC_THE_RIGHT_MOMENT]: { col: 0, row: 1, color: "day" },
      [TACTIC_PLANNING]: { col: 1, row: 1, color: "day" },
    },
  },
  units: {
    elite: {},
    regular: {
      [UNIT_PEASANTS]: { sheet: "units_regular", col: 0, row: 0 },
      [UNIT_UTEM_SWORDSMEN]: { sheet: "units_regular", col: 1, row: 0 },
    },
  },
  icons: {
    crystals: {
      red: { col: 0, row: 0 },
    },
  },
};

/** Serve a minimal `atlas.json`, so components that call `loadAtlas()` can mount outside a browser. */
export function stubAtlasFetch() {
  const impl = Object.assign(
    async () => new Response(JSON.stringify(MINIMAL_ATLAS), { status: 200 }),
    { preconnect: noop }
  ) as unknown as typeof fetch;
  return spyOn(globalThis, "fetch").mockImplementation(impl);
}

/** Binds a headless mock Pixi app and overlay layer into `PixiAppProvider` for tests. */
export function PixiTestBinder({
  app,
  overlayLayer,
  children,
}: {
  app: Application;
  overlayLayer: Container;
  children: ReactNode;
}) {
  const { setApp, setOverlayLayer } = usePixiApp();
  useEffect(() => {
    setApp(app);
    setOverlayLayer(overlayLayer);
    return () => {
      setApp(null);
      setOverlayLayer(null);
    };
  }, [app, overlayLayer, setApp, setOverlayLayer]);
  return createElement(Fragment, null, children);
}

/** Captures the active Pixi `Application` from `PixiAppProvider` for headless board tests. */
export function PixiAppCapture({ onApp }: { readonly onApp: (app: Application | null) => void }) {
  const { app } = usePixiApp();
  useEffect(() => {
    onApp(app);
  }, [app, onApp]);
  return null;
}
