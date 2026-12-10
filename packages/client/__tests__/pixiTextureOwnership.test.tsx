import { expect, it } from "bun:test";
import { type Application, Sprite } from "pixi.js";
import { act, useRef } from "react";
import { usePixiAppLifecycle } from "../src/components/GameBoard/hooks/usePixiAppLifecycle";
import { disposeAllTextures, getPlaceholderTexture } from "../src/utils/pixiTextureLoader";
import { createPixiDomHarness, spyMockPixiApplicationInit } from "./helpers/pixiDomHarness";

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
  const harness = createPixiDomHarness({ width: 800, height: 600 });
  const init = spyMockPixiApplicationInit(800, 600);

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

    await act(async () => harness.root.render(<Board onApp={onApp} />));
    const firstScene = scenes[0]!;
    const gradientTexture = firstScene.gradient.texture;
    const gradientSource = gradientTexture.source;
    await act(async () => harness.root.render(null));

    expect(firstScene.shared.destroyed).toBe(true);
    expect(otherView.texture.destroyed).toBe(false);
    expect(source.destroyed).toBe(false);
    expect(gradientTexture.destroyed).toBe(true);
    expect(gradientSource.destroyed).toBe(true);

    await act(async () => harness.root.render(<Board onApp={onApp} />));

    expect(scenes).toHaveLength(2);
    expect(scenes[1]?.shared.texture).toBe(texture);
    expect(scenes[1]?.shared.texture.source).toBe(source);
    expect(scenes[1]?.gradient.texture.destroyed).toBe(false);
    otherView.destroy();
  } finally {
    try {
      await harness.cleanup();
    } finally {
      disposeAllTextures();
      init.mockRestore();
    }
  }
});
