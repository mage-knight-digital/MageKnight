import { spyOn } from "bun:test";
import { Window } from "happy-dom";
import { Application, Container, Rectangle } from "pixi.js";
import { act } from "react";
import { createRoot } from "react-dom/client";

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
  const dom = new Window({ innerWidth: width, innerHeight: height });
  const globals: Record<string, unknown> = {
    window: dom,
    document: dom.document,
    navigator: dom.navigator,
    HTMLElement: dom.HTMLElement,
    HTMLInputElement: dom.HTMLInputElement,
    HTMLTextAreaElement: dom.HTMLTextAreaElement,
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
    Node: dom.Node,
    Event: dom.Event,
    MouseEvent: dom.MouseEvent,
    KeyboardEvent: dom.KeyboardEvent,
    DOMRect: dom.DOMRect,
    requestAnimationFrame: (cb: FrameRequestCallback) =>
      dom.setTimeout(() => cb(performance.now()), 0) as unknown as number,
    cancelAnimationFrame: (id: number) =>
      dom.clearTimeout(id as unknown as ReturnType<typeof setTimeout>),
    addEventListener: dom.addEventListener.bind(dom),
    removeEventListener: dom.removeEventListener.bind(dom),
    IS_REACT_ACT_ENVIRONMENT: true,
  };
  const previousGlobals = Object.fromEntries(
    Object.keys(globals).map((key) => [key, Reflect.get(globalThis, key)])
  );
  Object.assign(globalThis, globals);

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
      Object.assign(globalThis, previousGlobals);
      await dom.close();
    },
  };
}

function attachMockPixiRenderer(app: Application, width: number, height: number): void {
  const canvas = document.createElement("canvas");
  app.renderer = {
    canvas,
    screen: new Rectangle(0, 0, width, height),
    on: noop,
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
