import { expect, it, spyOn } from "bun:test";
import { Assets, Container, Texture } from "pixi.js";
import { act } from "react";
import { CARD_MARCH } from "@mage-knight/shared";
import { GameContext } from "../src/context/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { PixiFloatingHand, type HandViewMode } from "../src/components/Hand/PixiFloatingHand";
import { createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { createMockPixiApp, createPixiDomHarness, PixiTestBinder } from "./helpers/pixiDomHarness";

const HAND = [CARD_MARCH];
const PLAYABLE_CARDS = new Map();
const noop = () => {};

it("keeps the hand on screen when the board has torn down its canvas", async () => {
  const harness = createPixiDomHarness();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp();
  const context = createMockGameContext(createMinimalState(), []);

  const renderHand = (viewMode: HandViewMode) =>
    act(async () => {
      harness.root.render(
        <GameContext.Provider value={context}>
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <OverlayProvider>
                <PixiAppProvider>
                  <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                    <CardInteractionProvider>
                      <PixiFloatingHand
                        hand={HAND}
                        playableCards={PLAYABLE_CARDS}
                        selectedIndex={null}
                        onCardClick={noop}
                        viewMode={viewMode}
                      />
                    </CardInteractionProvider>
                  </PixiTestBinder>
                </PixiAppProvider>
              </OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      await new Promise((resolve) => setTimeout(resolve, 10));
    });

  try {
    await renderHand("ready");
    const handContainer = overlayLayer.children.find(({ label }) => label === "floating-hand");
    expect(handContainer).toBeInstanceOf(Container);
    handContainer?.destroy({ children: true });

    await renderHand("board");
    await renderHand("ready");

    expect(harness.host.querySelector('[aria-label="Your hand"]')).not.toBeNull();
  } finally {
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});
