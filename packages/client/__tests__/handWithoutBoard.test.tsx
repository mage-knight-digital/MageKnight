import { expect, it, mock, spyOn } from "bun:test";
import { Assets, Container, Sprite, Texture } from "pixi.js";
import { act } from "react";
import { CARD_MARCH, CARD_RAGE, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT, type CardId, type PlayableCard } from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { PixiCombatOverlay } from "../src/components/Combat/PixiCombatOverlay";
import { PixiFloatingHand, type HandViewMode } from "../src/components/Hand/PixiFloatingHand";
import { CARD_ASPECT, getCardStageRect } from "../src/components/CardInteraction/cardStageGeometry";
import { PixiPlayArea } from "../src/components/Hand/PixiPlayArea";
import { PlayerHand } from "../src/components/Hand/PlayerHand";
import { getPlayedCardHeight } from "../src/components/Hand/playedCards";
import { CARD_FAN_BASE_SCALE } from "../src/utils/cardFanLayout";
import { getTableMiddle } from "../src/utils/tableLayout";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import type { LegalAction } from "../src/rust/types";
import { createMinimalPlayer, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { createMockPixiApp, createPixiDomHarness, PixiTestBinder, stubAtlasFetch } from "./helpers/pixiDomHarness";

const HAND = [CARD_MARCH];
const PLAYABLE_CARDS = new Map();
const noop = () => {};

it("does not crash when the board tears down its canvas before a view change", async () => {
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

it("resizes retained played cards in PixiPlayArea when viewport height changes", async () => {
  const harness = createPixiDomHarness({ width: 1280, height: 900 });
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(1280, 900);
  const cards = [{ key: `${CARD_MARCH}-0`, cardId: CARD_MARCH, isSideways: false, isPowered: false }];

  const getSpriteHeight = () => {
    const row = overlayLayer.children.find(({ label }) => label === "play-area") as Container | undefined;
    const cardContainer = row?.children[0] as Container | undefined;
    const sprite = cardContainer?.children.find((child) => child instanceof Sprite) as Sprite | undefined;
    return sprite?.height;
  };

  try {
    await act(async () => {
      harness.root.render(
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PixiPlayArea cards={cards} viewMode="ready" isVisible />
          </PixiTestBinder>
        </PixiAppProvider>
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(getSpriteHeight()).toBe(getPlayedCardHeight({ width: 1280, height: 900 }));

    await act(async () => {
      Object.defineProperty(harness.dom, "innerHeight", { value: 600, configurable: true });
      harness.dom.dispatchEvent(new harness.dom.Event("resize"));
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(getSpriteHeight()).toBe(getPlayedCardHeight({ width: 1280, height: 600 }));
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("draws played cards small enough for a narrow table, both when first laid out and after they move", async () => {
  const viewport = { width: 600, height: 1000 };
  const harness = createPixiDomHarness(viewport);
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(viewport.width, viewport.height);
  const sideways = (copy: number) => ({
    key: `${CARD_MARCH}-${copy}`,
    cardId: CARD_MARCH,
    isSideways: true,
    isPowered: false,
  });
  const { left, width } = getTableMiddle(viewport);

  const renderCards = (cards: ReturnType<typeof sideways>[]) =>
    act(async () => {
      harness.root.render(
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PixiPlayArea cards={cards} viewMode="ready" isVisible />
          </PixiTestBinder>
        </PixiAppProvider>
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
  const expectCardsBetweenPlates = (count: number) => {
    const row = overlayLayer.children.find(({ label }) => label === "play-area") as Container;
    expect(row.children.length).toBe(count);
    for (const card of row.children) {
      const face = card.children.find((child) => child instanceof Sprite) as Sprite;
      const bounds = face.getBounds();
      expect(bounds.width).toBeGreaterThan(0);
      expect(bounds.x).toBeGreaterThanOrEqual(left - 0.01);
      expect(bounds.x + bounds.width).toBeLessThanOrEqual(left + width + 0.01);
    }
  };

  try {
    await renderCards([sideways(0)]);
    expectCardsBetweenPlates(1);

    await renderCards([sideways(0), sideways(1)]);
    // The second card starts where it was held up, at full size, and is laid down from there.
    expect(() => expectCardsBetweenPlates(2)).toThrow();
    const start = performance.now();
    for (let step = 1; step <= 10; step++) app.ticker.update(start + step * 80);
    expectCardsBetweenPlates(2);
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("rebuilds PixiFloatingHand after returning a staged card when viewport geometry changed while staged", async () => {
  const harness = createPixiDomHarness({ width: 1280, height: 900 });
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(1280, 900);
  const context = createMockGameContext(createMinimalState(), []);
  const playable = new Map<number, PlayableCard>([
    [
      0,
      {
        cardId: CARD_MARCH,
        name: "March",
        canPlayBasic: true,
        canPlayPowered: false,
        basicEffectDescription: "",
        poweredEffectDescription: "",
        isSpell: false,
        canPlaySideways: false,
        sidewaysOptions: [],
      },
    ],
  ]);

  const getCardSpriteHeight = () => {
    const handContainer = overlayLayer.children.find(({ label }) => label === "floating-hand") as Container | undefined;
    const cardContainer = handContainer?.children[0] as Container | undefined;
    const sprite = cardContainer?.children.find((child) => child instanceof Sprite) as Sprite | undefined;
    return sprite?.height;
  };

  const renderHand = (selectedIndex: number | null) =>
    act(async () => {
      harness.root.render(
        <GameContext.Provider value={context}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>
                <PixiAppProvider>
                  <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                    <CardInteractionProvider>
                      <PixiFloatingHand
                        hand={HAND}
                        playableCards={playable}
                        selectedIndex={selectedIndex}
                        onCardClick={noop}
                        viewMode="ready"
                      />
                    </CardInteractionProvider>
                  </PixiTestBinder>
                </PixiAppProvider>
              </OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });

  try {
    await renderHand(null);
    expect(getCardSpriteHeight()).toBe(Math.round(900 * CARD_FAN_BASE_SCALE));

    // Stage card 0 via its accessible pickup button
    const pickupBtn = harness.host.querySelector<HTMLButtonElement>('[data-card-id="march"]');
    expect(pickupBtn).not.toBeNull();
    await act(async () => {
      pickupBtn?.click();
    });
    await renderHand(0);

    // Resize viewport while card 0 is staged — draw is skipped while staged
    await act(async () => {
      Object.defineProperty(harness.dom, "innerHeight", { value: 600, configurable: true });
      harness.dom.dispatchEvent(new harness.dom.Event("resize"));
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(getCardSpriteHeight()).toBe(Math.round(900 * CARD_FAN_BASE_SCALE));

    // Cancel staging — card must retain its old height while returning, and rebuild only after return finishes
    await renderHand(null);
    expect(getCardSpriteHeight()).toBe(Math.round(900 * CARD_FAN_BASE_SCALE));

    const start = performance.now();
    await act(async () => {
      // Mid-animation (~100ms of 300ms return): still returning, must NOT have rebuilt yet
      app.ticker.update(start + 100);
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(getCardSpriteHeight()).toBe(Math.round(900 * CARD_FAN_BASE_SCALE));

    await act(async () => {
      for (let step = 2; step <= 6; step++) {
        app.ticker.update(start + step * 80);
      }
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(getCardSpriteHeight()).toBe(Math.round(600 * CARD_FAN_BASE_SCALE));
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("flies a card up to the stage instead of jumping there when its menu opens", async () => {
  const harness = createPixiDomHarness({ width: 1280, height: 900 });
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(1280, 900);
  const playCard: LegalAction = { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } };
  const context = createMockGameContext(
    createMinimalState({ turnOrder: ["player_0"], players: [createMinimalPlayer({ hand: [CARD_MARCH] })] }),
    [playCard]
  );
  const findCard = () => {
    const hand = overlayLayer.children.find(({ label }) => label === "floating-hand") as Container;
    return hand.children[0] as Container;
  };

  try {
    await act(async () => {
      harness.root.render(
        <GameContext.Provider value={context}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <OverlayProvider>
                <PixiAppProvider>
                  <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                    <CardInteractionProvider>
                      <PlayerHand />
                    </CardInteractionProvider>
                  </PixiTestBinder>
                </PixiAppProvider>
              </OverlayProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });

    const inHand = { y: findCard().y, scale: findCard().scale.x };
    await act(async () => harness.host.querySelector<HTMLButtonElement>('[data-card-id="march"]')?.click());
    // Not a frame has passed yet, so the card is still where the hand held it.
    expect(findCard().y).toBeCloseTo(inHand.y);
    expect(findCard().scale.x).toBeCloseTo(inHand.scale);

    const start = performance.now();
    for (let step = 1; step <= 10; step++) app.ticker.update(start + step * 80);
    const stage = getCardStageRect({ width: 1280, height: 900 });
    expect(findCard().getBounds().height).toBeGreaterThanOrEqual(stage.height);
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("redraws a shrunken played card at the size it had when the window changes", async () => {
  const harness = createPixiDomHarness({ width: 600, height: 1000 });
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(600, 1000);
  const cards = [{ key: `${CARD_MARCH}-0`, cardId: CARD_MARCH, isSideways: true, isPowered: false }];
  const getShownHeight = () => {
    const row = overlayLayer.children.find(({ label }) => label === "play-area") as Container;
    const card = row.children[0] as Container;
    const face = card.children.find((child) => child instanceof Sprite) as Sprite;
    return face.height * card.scale.y;
  };

  try {
    await act(async () => {
      harness.root.render(
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PixiPlayArea cards={cards} viewMode="ready" isVisible />
          </PixiTestBinder>
        </PixiAppProvider>
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    const before = getShownHeight();
    expect(before).toBeLessThan(getPlayedCardHeight({ width: 600, height: 1000 }));

    await act(async () => {
      Object.defineProperty(harness.dom, "innerHeight", { value: 800, configurable: true });
      harness.dom.dispatchEvent(new harness.dom.Event("resize"));
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(getShownHeight()).toBeCloseTo(before);
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("does not pick up a card whose picture still belongs to the hand before", async () => {
  const harness = createPixiDomHarness({ width: 1280, height: 900 });
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(1280, 900);
  const context = createMockGameContext(createMinimalState(), []);
  const onCardClick = mock(() => {});
  const playable = new Map<number, PlayableCard>([[0, {
    cardId: CARD_RAGE,
    name: "Rage",
    canPlayBasic: true,
    canPlayPowered: false,
    basicEffectDescription: "",
    poweredEffectDescription: "",
    isSpell: false,
    canPlaySideways: false,
    sidewaysOptions: [],
  }]]);
  const renderHand = (hand: readonly CardId[]) =>
    harness.root.render(
      <GameContext.Provider value={context}>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <OverlayProvider>
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <CardInteractionProvider>
                    <PixiFloatingHand
                      hand={hand}
                      playableCards={playable}
                      selectedIndex={null}
                      onCardClick={onCardClick}
                      viewMode="ready"
                    />
                  </CardInteractionProvider>
                </PixiTestBinder>
              </PixiAppProvider>
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );
  const pickUpRage = () => harness.host.querySelector<HTMLButtonElement>('[data-card-id="rage"]')?.click();
  const settle = () => new Promise((resolve) => setTimeout(resolve, 20));

  try {
    await act(async () => {
      renderHand([CARD_MARCH]);
      await settle();
    });
    // Rage is in the hand, but March is still drawn in its place.
    act(() => renderHand([CARD_RAGE]));
    act(pickUpRage);
    expect(onCardClick).toHaveBeenCalledTimes(0);

    await act(settle);
    act(pickUpRage);
    expect(onCardClick).toHaveBeenCalledTimes(1);
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("applies slot.scale in PixiPlayArea on both initial placement and animated updates at 600x1000", async () => {
  const viewport = { width: 600, height: 1000 };
  const harness = createPixiDomHarness(viewport);
  const fetchSpy = stubAtlasFetch();
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
  const { app, overlayLayer } = createMockPixiApp(viewport.width, viewport.height);
  const firstCard = { key: `${CARD_MARCH}-0`, cardId: CARD_MARCH, isSideways: false, isPowered: false };
  const secondCard = { key: `${CARD_MARCH}-1`, cardId: CARD_MARCH, isSideways: false, isPowered: false };
  const middle = getTableMiddle(viewport);
  const baseWidth = getPlayedCardHeight(viewport) * CARD_ASPECT;

  const assertCardsWithinMiddle = (expectedCount: number) => {
    const row = overlayLayer.children.find(({ label }) => label === "play-area") as Container | undefined;
    expect(row?.children).toHaveLength(expectedCount);
    for (const child of row?.children ?? []) {
      const container = child as Container;
      expect(container.scale.x).toBeLessThan(1);
      expect(container.scale.x).toBeGreaterThan(0);
      const halfWidth = (baseWidth * container.scale.x) / 2;
      expect(container.x - halfWidth).toBeGreaterThanOrEqual(middle.left - 0.5);
      expect(container.x + halfWidth).toBeLessThanOrEqual(middle.left + middle.width + 0.5);
    }
  };

  try {
    // Initial draw (skipsMotion = true)
    await act(async () => {
      harness.root.render(
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PixiPlayArea cards={[firstCard]} viewMode="board" isVisible />
          </PixiTestBinder>
        </PixiAppProvider>,
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    assertCardsWithinMiddle(1);

    // Animated update adding a second card (skipsMotion = false)
    await act(async () => {
      harness.root.render(
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PixiPlayArea cards={[firstCard, secondCard]} viewMode="board" isVisible />
          </PixiTestBinder>
        </PixiAppProvider>,
      );
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    await act(async () => {
      const start = performance.now();
      for (let step = 0; step <= 8; step++) {
        app.ticker.update(start + step * 80);
      }
    });
    assertCardsWithinMiddle(2);
  } finally {
    disposeAllTextures();
    fetchSpy.mockRestore();
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});

it("keeps a fallback backdrop in PixiCombatOverlay on art failure and preserves the shared board TextureSource", async () => {
  const harness = createPixiDomHarness({ width: 1280, height: 800 });
  const { app, overlayLayer } = createMockPixiApp(1280, 800);
  const sharedBoardTexture = new Texture({ source: Texture.WHITE.source });
  let failLoad = false;
  const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => {
    if (failLoad) throw new Error("Simulated board texture failure");
    return sharedBoardTexture;
  });

  const renderOverlay = (timeOfDay: typeof TIME_OF_DAY_DAY | typeof TIME_OF_DAY_NIGHT) =>
    act(async () => {
      harness.root.render(
        <GameContext.Provider value={createMockGameContext(createMinimalState({ timeOfDay }), [])}>
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiCombatOverlay />
            </PixiTestBinder>
          </PixiAppProvider>
        </GameContext.Provider>,
      );
      await new Promise((resolve) => setTimeout(resolve, 25));
    });

  const getBattleground = () =>
    overlayLayer.children.find(({ label }) => label === "battleground") as Container | undefined;

  try {
    await renderOverlay(TIME_OF_DAY_DAY);
    const dayBattleground = getBattleground();
    expect(dayBattleground !== undefined).toBe(true);
    const boardSprites = dayBattleground?.children.filter((child) => child instanceof Sprite) ?? [];
    expect(boardSprites.length).toBeGreaterThanOrEqual(2);

    // Switching timeOfDay destroys old cropped texture without destroying shared source
    await renderOverlay(TIME_OF_DAY_NIGHT);
    expect(sharedBoardTexture.source.destroyed).toBe(false);

    // Load failure still renders a drawable solid fallback backdrop covering the viewport and fades to visible
    failLoad = true;
    const warnSpy = spyOn(console, "warn").mockImplementation(() => {});
    try {
      await renderOverlay(TIME_OF_DAY_DAY);
      const fallbackBattleground = getBattleground();
      expect(fallbackBattleground !== undefined).toBe(true);
      const fallbackSprites = fallbackBattleground?.children.filter((child) => child instanceof Sprite) ?? [];
      expect(fallbackSprites).toHaveLength(1);
      const fallbackSprite = fallbackSprites[0] as Sprite;
      expect(fallbackSprite.texture).not.toBe(Texture.EMPTY);
      expect(fallbackSprite.width).toBe(1280);
      expect(fallbackSprite.height).toBe(800);

      const fadeStart = performance.now();
      for (let step = 0; step <= 8; step++) {
        app.ticker.update(fadeStart + step * 80);
      }
      expect(fallbackBattleground?.visible).toBe(true);
      expect(fallbackBattleground?.alpha).toBe(1);
    } finally {
      warnSpy.mockRestore();
    }
  } finally {
    assetsSpy.mockRestore();
    app.destroy(true);
    await harness.cleanup();
  }
});
