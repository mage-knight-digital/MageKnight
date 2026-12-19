import { beforeAll, describe, expect, it, mock, spyOn } from "bun:test";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, Sprite, Texture } from "pixi.js";
import { act, useEffect, useLayoutEffect } from "react";
import {
  CARD_MARCH,
  ENEMY_DIGGERS,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { PixiCombatOverlay } from "../src/components/Combat/PixiCombatOverlay";
import { PixiEnemyCard } from "../src/components/Combat/PixiEnemyCard";
import { PixiEnemyTokens } from "../src/components/Combat/PixiEnemyTokens";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import { PixiFloatingHand } from "../src/components/Hand/PixiFloatingHand";
import { usePixiOverlay, type PixiOverlayResizeContext } from "../src/hooks/usePixiOverlay";
import type { ClientCombatEnemy } from "../src/rust/types";
import { PIXI_Z_INDEX } from "../src/utils/pixiLayers";
import { loadAtlas } from "../src/utils/cardAtlas";
import { disposeAllTextures, getPlaceholderTexture } from "../src/utils/pixiTextureLoader";
import {
  createCombatEnemy,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeEnemy(instanceId: string): ClientCombatEnemy {
  return createCombatEnemy({ instanceId, enemyId: ENEMY_DIGGERS, name: "Diggers" });
}

describe("usePixiOverlay lifecycle", () => {
  it("registers container at zIndex, invokes latest onResize without rebuild, clears timeouts, and preserves shared textures", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const events: string[] = [];
    const resizeCalls: string[] = [];
    const sharedTexture = getPlaceholderTexture();
    const sharedSource = sharedTexture.source;

    function ProbeOverlay({
      resizeTag,
      scheduleOnMount,
    }: {
      resizeTag: string;
      scheduleOnMount?: () => void;
    }) {
      const { isReady, rootContainerRef, scheduleTimeout } = usePixiOverlay({
        label: "probe-overlay",
        zIndex: PIXI_Z_INDEX.PLAY_AREA,
        sortableChildren: true,
        interactive: false,
        initialVisible: false,
        onResize: (ctx: PixiOverlayResizeContext) => {
          resizeCalls.push(`${resizeTag}:${ctx.rootContainer.label}`);
        },
        onTeardown: () => {
          events.push("teardown");
        },
      });

      useEffect(() => {
        if (!isReady || !rootContainerRef.current) return;
        const sprite = new Sprite(sharedTexture);
        rootContainerRef.current.addChild(sprite);
        scheduleTimeout(() => {
          events.push("stale-timeout-fired");
        }, 25);
        scheduleOnMount?.();
      }, [isReady, rootContainerRef, scheduleTimeout, scheduleOnMount]);

      return null;
    }

    const renderProbe = (resizeTag: string) =>
      act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <ProbeOverlay resizeTag={resizeTag} />
            </PixiTestBinder>
          </PixiAppProvider>
        );
      });

    try {
      await renderProbe("first");
      const firstContainer = overlayLayer.children.find(
        ({ label }) => label === "probe-overlay"
      ) as Container | undefined;
      expect(firstContainer).toBeInstanceOf(Container);
      expect(firstContainer?.zIndex).toBe(PIXI_Z_INDEX.PLAY_AREA);
      expect(firstContainer?.sortableChildren).toBe(true);
      expect(firstContainer?.eventMode).toBe("none");
      expect(firstContainer?.interactiveChildren).toBe(false);
      expect(firstContainer?.visible).toBe(false);

      // Updating onResize callback must NOT tear down or recreate the container.
      await renderProbe("second");
      const sameContainer = overlayLayer.children.find(
        ({ label }) => label === "probe-overlay"
      ) as Container | undefined;
      expect(sameContainer).toBe(firstContainer);

      harness.dom.dispatchEvent(new harness.dom.Event("resize"));
      expect(resizeCalls).toEqual(["second:probe-overlay"]);

      // Unmounting immediately must run onTeardown, cancel the pending timeout,
      // destroy the container/sprite, and leave the shared texture source intact.
      await act(async () => {
        harness.root.render(null);
      });
      await new Promise((resolve) => setTimeout(resolve, 60));

      expect(events).toEqual(["teardown"]);
      expect(firstContainer?.destroyed).toBe(true);
      expect(sharedTexture.destroyed).toBe(false);
      expect(sharedSource.destroyed).toBe(false);

      // Resize listener must be detached after unmount.
      harness.dom.dispatchEvent(new harness.dom.Event("resize"));
      expect(resizeCalls).toEqual(["second:probe-overlay"]);
    } finally {
      disposeAllTextures();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("populates rootContainerRef and animManagerRef before consumer useLayoutEffect runs", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const observations: Array<{ isReady: boolean; hasRoot: boolean; hasAnim: boolean }> = [];

    function LayoutProbe() {
      const { isReady, rootContainerRef, animManagerRef } = usePixiOverlay({
        label: "layout-probe",
        zIndex: PIXI_Z_INDEX.PLAY_AREA,
      });

      useLayoutEffect(() => {
        observations.push({
          isReady,
          hasRoot: rootContainerRef.current !== null,
          hasAnim: animManagerRef.current !== null,
        });
      }, [isReady, rootContainerRef, animManagerRef]);

      return null;
    }

    try {
      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <LayoutProbe />
            </PixiTestBinder>
          </PixiAppProvider>
        );
      });

      for (const obs of observations) {
        if (obs.isReady) {
          expect(obs.hasRoot).toBe(true);
          expect(obs.hasAnim).toBe(true);
        }
      }
      expect(observations.some((obs) => obs.isReady)).toBe(true);
    } finally {
      app.destroy(true);
      await harness.cleanup();
    }
  });
});

describe("overlay timer and stale async texture guards", () => {
  beforeAll(async () => {
    if (!getYoga()) {
      await new LayoutSystem().init({
        layout: {
          autoUpdate: false,
          enableDebug: false,
          debugModificationCount: 50,
          throttle: 100,
        },
      });
    }
  });

  it("cancels PixiEnemyTokens entry animation timeout on immediate unmount", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
    const assetsGetSpy = spyOn(Assets, "get").mockImplementation(() => Texture.WHITE);
    const animateSpy = spyOn(AnimationManager.prototype, "animate");

    try {
      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiEnemyTokens enemies={[{ enemy: makeEnemy("enemy_0") }]} />
            </PixiTestBinder>
          </PixiAppProvider>
        );
        await new Promise((resolve) => setTimeout(resolve, 10));
      });

      await act(async () => {
        harness.root.render(null);
      });
      animateSpy.mockClear();

      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(animateSpy).not.toHaveBeenCalled();
    } finally {
      animateSpy.mockRestore();
      assetsGetSpy.mockRestore();
      assetsSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("cancels PixiEnemyCard entry fade timeout on immediate unmount", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const animateSpy = spyOn(AnimationManager.prototype, "animate");

    try {
      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiEnemyCard
                enemies={[
                  {
                    enemy: makeEnemy("enemy_0"),
                    position: { x: 400, y: 200 },
                    tokenRadius: 48,
                    width: 140,
                    isTargeted: false,
                    moves: [],
                  },
                ]}
              />
            </PixiTestBinder>
          </PixiAppProvider>
        );
      });

      await act(async () => {
        harness.root.render(null);
      });
      animateSpy.mockClear();

      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(animateSpy).not.toHaveBeenCalled();
    } finally {
      animateSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("ignores stale deferred board texture in PixiCombatOverlay after timeOfDay switch or unmount", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const firstLoad = createDeferred<Texture>();
    const secondLoad = createDeferred<Texture>();
    const sharedBoard = new Texture({ source: Texture.WHITE.source });
    const sharedFrameBefore = sharedBoard.frame.clone();
    let loadCount = 0;

    const assetsSpy = spyOn(Assets, "load").mockImplementation(() => {
      loadCount += 1;
      return loadCount === 1 ? firstLoad.promise : secondLoad.promise;
    });

    const renderOverlay = (timeOfDay: typeof TIME_OF_DAY_DAY | typeof TIME_OF_DAY_NIGHT) =>
      act(async () => {
        harness.root.render(
          <GameContext.Provider
            value={createMockGameContext(createMinimalState({ timeOfDay }), [])}
          >
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiCombatOverlay />
              </PixiTestBinder>
            </PixiAppProvider>
          </GameContext.Provider>
        );
      });

    try {
      await renderOverlay(TIME_OF_DAY_DAY);
      await renderOverlay(TIME_OF_DAY_NIGHT);

      // Resolving the stale day load after switching to night must not add sprites.
      await act(async () => {
        firstLoad.resolve(sharedBoard);
        await firstLoad.promise;
      });
      const battleground = overlayLayer.children.find(
        ({ label }) => label === "battleground"
      ) as Container | undefined;
      expect(battleground?.children).toHaveLength(0);

      // Unmount before the night load finishes; resolving it must not touch the destroyed root
      // or mutate the shared texture's frame/source.
      await act(async () => {
        harness.root.render(null);
      });
      await act(async () => {
        secondLoad.resolve(sharedBoard);
        await secondLoad.promise;
      });

      expect(battleground?.destroyed).toBe(true);
      expect(sharedBoard.source.destroyed).toBe(false);
      expect(sharedBoard.frame.x).toBe(sharedFrameBefore.x);
      expect(sharedBoard.frame.y).toBe(sharedFrameBefore.y);
      expect(sharedBoard.frame.width).toBe(sharedFrameBefore.width);
      expect(sharedBoard.frame.height).toBe(sharedFrameBefore.height);
    } finally {
      assetsSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("ignores stale deferred card texture in PixiFloatingHand after unmount", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const fetchSpy = stubAtlasFetch();
    const deferredTexture = createDeferred<Texture>();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(() => deferredTexture.promise);
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const context = createMockGameContext(createMinimalState(), []);
    const noop = mock(() => {});

    try {
      await loadAtlas();
      await act(async () => {
        harness.root.render(
          <GameContext.Provider value={context}>
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <OverlayProvider>
                  <PixiAppProvider>
                    <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                      <CardInteractionProvider>
                        <PixiFloatingHand
                          hand={[CARD_MARCH]}
                          playableCards={new Map()}
                          selectedIndex={null}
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
      });

      const handContainer = overlayLayer.children.find(
        ({ label }) => label === "floating-hand"
      ) as Container | undefined;
      expect(handContainer).toBeInstanceOf(Container);
      expect(assetsSpy).toHaveBeenCalled();

      await act(async () => {
        harness.root.render(null);
      });
      expect(handContainer?.destroyed).toBe(true);

      // Resolving after unmount must not throw or append sprites to the destroyed container.
      await act(async () => {
        deferredTexture.resolve(Texture.WHITE);
        await deferredTexture.promise;
        await new Promise((resolve) => setTimeout(resolve, 10));
      });
      expect(handContainer?.destroyed).toBe(true);
    } finally {
      disposeAllTextures();
      fetchSpy.mockRestore();
      assetsSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("repopulates PixiCombatOverlay when app and overlayLayer are replaced directly without null", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const first = createMockPixiApp(1280, 800);
    const second = createMockPixiApp(1280, 800);
    const sharedBoard = new Texture({ source: Texture.WHITE.source });
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => sharedBoard);
    const context = createMockGameContext(createMinimalState({ timeOfDay: TIME_OF_DAY_DAY }), []);

    const renderWith = (target: typeof first) =>
      act(async () => {
        harness.root.render(
          <GameContext.Provider value={context}>
            <PixiAppProvider>
              <PixiTestBinder app={target.app} overlayLayer={target.overlayLayer}>
                <PixiCombatOverlay />
              </PixiTestBinder>
            </PixiAppProvider>
          </GameContext.Provider>
        );
        await new Promise((resolve) => setTimeout(resolve, 15));
      });

    try {
      await renderWith(first);
      const firstRoot = first.overlayLayer.children.find(
        ({ label }) => label === "battleground"
      ) as Container | undefined;
      expect(firstRoot?.children.filter((child) => child instanceof Sprite).length).toBeGreaterThanOrEqual(2);

      // Direct replacement without passing through null must destroy the old root and populate the new one.
      await renderWith(second);
      expect(firstRoot?.destroyed).toBe(true);
      const secondRoot = second.overlayLayer.children.find(
        ({ label }) => label === "battleground"
      ) as Container | undefined;
      expect(secondRoot).toBeInstanceOf(Container);
      expect(secondRoot?.destroyed).toBe(false);
      expect(secondRoot?.children.filter((child) => child instanceof Sprite).length).toBeGreaterThanOrEqual(2);
      expect(sharedBoard.source.destroyed).toBe(false);
    } finally {
      assetsSpy.mockRestore();
      first.app.destroy(true);
      second.app.destroy(true);
      await harness.cleanup();
    }
  });
});
