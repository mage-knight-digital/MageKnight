import { expect, it, spyOn } from "bun:test";
import { Window } from "happy-dom";
import { Application, Rectangle, Sprite } from "pixi.js";
import { act, useRef } from "react";
import { createRoot } from "react-dom/client";
import { usePixiAppLifecycle } from "../src/components/GameBoard/hooks/usePixiAppLifecycle";
import { disposeAllTextures, getPlaceholderTexture } from "../src/utils/pixiTextureLoader";

const noop = () => {};

function Board({ onApp }: { onApp: (app: Application | null) => void }) {
  const containerRef = useRef<HTMLDivElement>(null);
  usePixiAppLifecycle({
    containerRef,
    appRef: useRef(null),
    layersRef: useRef(null),
    worldRef: useRef(null),
    backgroundRef: useRef(null),
    animationManagerRef: useRef(null),
    particleManagerRef: useRef(null),
    handlePointerDown: noop,
    handlePointerMove: noop,
    handlePointerUp: noop,
    updateCameraTick: noop,
    setApp: onApp,
    setOverlayLayer: noop,
    hasCenteredOnHeroRef: useRef(false),
    cameraReadyRef: useRef(false),
  });
  return <div ref={containerRef} />;
}

it("preserves a cached texture across board teardown and remount", async () => {
  const dom = new Window();
  const globals = {
    window: dom,
    document: dom.document,
    HTMLCanvasElement: dom.HTMLCanvasElement,
    removeEventListener: dom.removeEventListener.bind(dom),
    IS_REACT_ACT_ENVIRONMENT: true,
  };
  const previousGlobals = Object.fromEntries(
    Object.keys(globals).map((key) => [key, Reflect.get(globalThis, key)]),
  );
  Object.assign(globalThis, globals);

  // Replace the GPU renderer while keeping the real Pixi stage and destruction path.
  const init = spyOn(Application.prototype, "init").mockImplementation(async function (this: Application) {
    const canvas = document.createElement("canvas");
    this.renderer = {
      canvas,
      screen: new Rectangle(0, 0, 800, 600),
      on: noop,
      destroy() {
        canvas.remove();
      },
    } as unknown as Application["renderer"];
    for (const plugin of Application._plugins) {
      plugin.init.call(this, { autoStart: false });
    }
  });

  const host = document.createElement("div");
  document.body.appendChild(host);
  const root = createRoot(host);

  try {
    const texture = getPlaceholderTexture();
    const source = texture.source;
    const otherView = new Sprite(texture);
    const scenes: { shared: Sprite; gradient: Sprite }[] = [];
    const onApp = (app: Application | null) => {
      if (app) {
        const shared = app.stage.addChild(new Sprite(getPlaceholderTexture()));
        const gradient = app.stage.getChildByLabel("gradient", true);
        if (!(gradient instanceof Sprite)) throw new Error("The board did not create a background gradient");
        scenes.push({ shared, gradient });
      }
    };

    await act(async () => root.render(<Board onApp={onApp} />));
    const firstScene = scenes[0]!;
    const gradientTexture = firstScene.gradient.texture;
    const gradientSource = gradientTexture.source;
    await act(async () => root.render(null));

    expect(firstScene.shared.destroyed).toBe(true);
    expect(otherView.texture.destroyed).toBe(false);
    expect(source.destroyed).toBe(false);
    expect(gradientTexture.destroyed).toBe(true);
    expect(gradientSource.destroyed).toBe(true);

    await act(async () => root.render(<Board onApp={onApp} />));

    expect(scenes).toHaveLength(2);
    expect(scenes[1]?.shared.texture).toBe(texture);
    expect(scenes[1]?.shared.texture.source).toBe(source);
    expect(scenes[1]?.gradient.texture.destroyed).toBe(false);
    otherView.destroy();
  } finally {
    await act(async () => root.unmount());
    disposeAllTextures();
    init.mockRestore();
    Object.assign(globalThis, previousGlobals);
    await dom.close();
  }
});
