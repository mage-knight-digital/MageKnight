import { describe, expect, it, spyOn } from "bun:test";
import { act } from "react";
import { Assets, Texture } from "pixi.js";
import { CARD_MARCH, type PlayableCard } from "@mage-knight/shared";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { PixiFloatingHand } from "../src/components/Hand/PixiFloatingHand";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { loadAtlas } from "../src/utils/cardAtlas";
import { canvasPointToViewportPoint } from "../src/utils/pixiCoordinates";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import { createMockPixiApp, createPixiDomHarness, PixiTestBinder, stubAtlasFetch } from "./helpers/pixiDomHarness";

describe("PixiFloatingHand viewport-to-canvas coordinate mapping", () => {
  it("clicks the card under a viewport point when canvas is offset and CSS-scaled", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const canvasRect = { left: 40, top: 60, width: 640, height: 400 };
    app.canvas.getBoundingClientRect = () =>
      ({
        ...canvasRect,
        right: canvasRect.left + canvasRect.width,
        bottom: canvasRect.top + canvasRect.height,
        x: canvasRect.left,
        y: canvasRect.top,
        toJSON: () => ({}),
      }) as DOMRect;

    const hand = [CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_MARCH];
    const playable = new Map<number, PlayableCard>(
      hand.map((cardId, index) => [
        index,
        {
          cardId,
          name: cardId,
          canPlayBasic: true,
          canPlayPowered: false,
          basicEffectDescription: "",
          poweredEffectDescription: "",
          isSpell: false,
          canPlaySideways: false,
          sidewaysOptions: [],
        },
      ]),
    );
    const clicked: number[] = [];

    const prevElement = Reflect.get(globalThis, "Element");
    Reflect.set(globalThis, "Element", harness.dom.Element);

    try {
      await loadAtlas();
      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <OverlayProvider>
                <CardInteractionProvider>
                  <PixiFloatingHand
                    hand={hand}
                    playableCards={playable}
                    selectedIndex={null}
                    onCardClick={(info) => clicked.push(info.index)}
                    viewMode="ready"
                    isActive
                    epoch={1}
                  />
                </CardInteractionProvider>
              </OverlayProvider>
            </PixiTestBinder>
          </PixiAppProvider>,
        );
      });
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });

      const handContainer = overlayLayer.getChildByLabel("floating-hand");
      const slot3 = handContainer?.children[3];
      expect(slot3).toBeDefined();
      const sprite3 = slot3!.children[1]!;
      const canvasCenter = slot3!.toGlobal({ x: sprite3.width / 2, y: sprite3.height / 2 });
      const viewportClick = canvasPointToViewportPoint(canvasRect, app.screen, canvasCenter.x, canvasCenter.y);

      // Raw canvas coordinates miss the card under the offset/scaled canvas rect.
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("click", {
            bubbles: true,
            cancelable: true,
            clientX: canvasCenter.x,
            clientY: canvasCenter.y,
          }),
        );
      });
      expect(clicked).toEqual([]);

      // Properly transformed viewport coordinates hit slot 3 (would fail if toCanvasPoint were reverted).
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("click", {
            bubbles: true,
            cancelable: true,
            clientX: viewportClick.x,
            clientY: viewportClick.y,
          }),
        );
      });

      expect(clicked).toEqual([3]);
    } finally {
      Reflect.set(globalThis, "Element", prevElement);
      try {
        await harness.cleanup();
      } finally {
        disposeAllTextures();
        loadSpy.mockRestore();
        fetchSpy.mockRestore();
        app.destroy(true);
      }
    }
  });
});
