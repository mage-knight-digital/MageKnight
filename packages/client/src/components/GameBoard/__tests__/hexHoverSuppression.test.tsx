import { describe, expect, it, spyOn } from "bun:test";
import { act, useRef } from "react";
import { Assets, Texture, type Application } from "pixi.js";
import { CARD_MARCH, HERO_ARYTHEA, type PlayableCard } from "@mage-knight/shared";
import { AnimationDispatcherProvider } from "../../../contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../../../contexts/CinematicContext";
import { DebugDisplayProvider } from "../../../contexts/DebugDisplayContext";
import { GameContext } from "../../../contexts/GameContext";
import { GameIntroProvider } from "../../../contexts/GameIntroContext";
import {
  createBoardHoverSuppressionStore,
  OverlayProvider,
  useIsOverlayActive,
  useOptionalBoardHoverSuppression,
} from "../../../contexts/OverlayContext";
import { PixiAppProvider } from "../../../contexts/PixiAppContext";
import { useHexHover, type HexHoverState } from "../../../hooks/useHexHover";
import { loadAtlas } from "../../../utils/cardAtlas";
import { canvasPointToViewportPoint } from "../../../utils/pixiCoordinates";
import { disposeAllTextures } from "../../../utils/pixiTextureLoader";
import { CardInteractionProvider } from "../../CardInteraction";
import { PixiFloatingHand } from "../../Hand/PixiFloatingHand";
import {
  classifyBoardPointerTarget,
  shouldBlockBoardHover,
  shouldDismissHexTooltipOnBlock,
} from "../hexHoverGuard";
import { PixiHexGrid } from "../PixiHexGrid";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { installHappyDomGlobals, mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import {
  createPixiDomHarness,
  PixiAppCapture,
  spyMockPixiApplicationInit,
  stubAtlasFetch,
} from "../../../../__tests__/helpers/pixiDomHarness";

describe("hexHoverGuard", () => {
  it("classifies canvas, tooltip descendants, and DOM UI overlays accurately", () => {
    const session = installHappyDomGlobals();
    const prevElement = Reflect.get(globalThis, "Element");
    Reflect.set(globalThis, "Element", session.happyWindow.Element);

    try {
      const doc = session.happyWindow.document;
      const canvas = doc.createElement("canvas") as unknown as HTMLCanvasElement;
      const tooltip = doc.createElement("div");
      tooltip.className = "hex-tooltip";
      const tooltipChild = doc.createElement("span");
      tooltip.appendChild(tooltipChild);

      const unitCard = doc.createElement("button");
      unitCard.className = "unit-row__unit";
      const tacticCard = doc.createElement("button");
      tacticCard.className = "tactic-row__card";
      const heroMat = doc.createElement("div");
      heroMat.className = "hero-mat";

      expect(classifyBoardPointerTarget(canvas, canvas)).toBe("canvas");
      expect(classifyBoardPointerTarget(null, null)).toBe("canvas");
      expect(classifyBoardPointerTarget(null, canvas)).toBe("canvas");
      expect(classifyBoardPointerTarget(undefined, canvas)).toBe("canvas");

      expect(classifyBoardPointerTarget(tooltip as unknown as EventTarget, canvas)).toBe("tooltip");
      expect(classifyBoardPointerTarget(tooltipChild as unknown as EventTarget, canvas)).toBe("tooltip");

      expect(classifyBoardPointerTarget(unitCard as unknown as EventTarget, canvas)).toBe("dom-ui");
      expect(classifyBoardPointerTarget(tacticCard as unknown as EventTarget, canvas)).toBe("dom-ui");
      expect(classifyBoardPointerTarget(heroMat as unknown as EventTarget, canvas)).toBe("dom-ui");
    } finally {
      Reflect.set(globalThis, "Element", prevElement);
      session.restore();
    }
  });

  it("blocks board hover over DOM UI and external suppression while keeping an open tooltip alive on hover", () => {
    expect(
      shouldBlockBoardHover({
        isOverlayActive: false,
        isDragging: false,
        pointerSurface: "canvas",
        isExternalSuppressed: false,
      }),
    ).toBe(false);
    expect(
      shouldDismissHexTooltipOnBlock({
        isOverlayActive: false,
        isDragging: false,
        pointerSurface: "canvas",
        isExternalSuppressed: false,
      }),
    ).toBe(false);

    // Hovering enlarged DOM cards/UI blocks new hover AND dismisses open tooltip
    const domUiState = {
      isOverlayActive: false,
      isDragging: false,
      pointerSurface: "dom-ui" as const,
      isExternalSuppressed: false,
    };
    expect(shouldBlockBoardHover(domUiState)).toBe(true);
    expect(shouldDismissHexTooltipOnBlock(domUiState)).toBe(true);

    // Moving onto an already-open .hex-tooltip blocks underlying hex changes without closing it
    const tooltipHoverState = {
      isOverlayActive: false,
      isDragging: false,
      pointerSurface: "tooltip" as const,
      isExternalSuppressed: false,
    };
    expect(shouldBlockBoardHover(tooltipHoverState)).toBe(true);
    expect(shouldDismissHexTooltipOnBlock(tooltipHoverState)).toBe(false);

    // External suppression (e.g. hovered Pixi hand card) blocks AND dismisses even on canvas or tooltip
    for (const pointerSurface of ["canvas", "tooltip", "dom-ui"] as const) {
      const cardHoverState = {
        isOverlayActive: false,
        isDragging: false,
        pointerSurface,
        isExternalSuppressed: true,
      };
      expect(shouldBlockBoardHover(cardHoverState)).toBe(true);
      expect(shouldDismissHexTooltipOnBlock(cardHoverState)).toBe(true);
    }

    // Modal overlay or drag-pan blocks AND dismisses
    expect(
      shouldDismissHexTooltipOnBlock({
        isOverlayActive: true,
        isDragging: false,
        pointerSurface: "tooltip",
        isExternalSuppressed: false,
      }),
    ).toBe(true);
    expect(
      shouldDismissHexTooltipOnBlock({
        isOverlayActive: false,
        isDragging: true,
        pointerSurface: "tooltip",
        isExternalSuppressed: false,
      }),
    ).toBe(true);
  });
});

describe("BoardHoverSuppressionStore", () => {
  it("tracks multiple sources idempotently and notifies only on boolean transitions", () => {
    const store = createBoardHoverSuppressionStore();
    const events: boolean[] = [];
    const unsubscribe = store.subscribe((suppressed) => {
      events.push(suppressed);
    });

    expect(store.isSuppressed()).toBe(false);

    // Idempotent false -> no event
    store.setSuppressed("hand-card-hover", false);
    expect(events).toEqual([]);

    // First active source: false -> true
    store.setSuppressed("hand-card-hover", true);
    expect(store.isSuppressed()).toBe(true);
    expect(events).toEqual([true]);

    // Redundant true and second source -> no extra event
    store.setSuppressed("hand-card-hover", true);
    store.setSuppressed("other-source", true);
    expect(events).toEqual([true]);

    // Clearing one source while another remains -> still suppressed, no event
    store.setSuppressed("hand-card-hover", false);
    expect(store.isSuppressed()).toBe(true);
    expect(events).toEqual([true]);

    // Clearing last source -> true -> false
    store.setSuppressed("other-source", false);
    expect(store.isSuppressed()).toBe(false);
    expect(events).toEqual([true, false]);

    unsubscribe();
    store.setSuppressed("hand-card-hover", true);
    expect(events).toEqual([true, false]);
  });

  it("causes zero React re-renders of OverlayProvider consumers when suppression toggles", () => {
    let consumerRenders = 0;
    let storeRef: ReturnType<typeof useOptionalBoardHoverSuppression> = null;
    const seen: boolean[] = [];

    function Consumer() {
      consumerRenders += 1;
      const isOverlayActive = useIsOverlayActive();
      storeRef = useOptionalBoardHoverSuppression();
      return <div data-testid="overlay-flag">{String(isOverlayActive)}</div>;
    }

    const dom = mountInDom(
      <OverlayProvider>
        <Consumer />
      </OverlayProvider>,
    );

    try {
      expect(consumerRenders).toBe(1);
      expect(storeRef).not.toBeNull();
      const unsub = storeRef!.subscribe((suppressed) => seen.push(suppressed));

      act(() => {
        storeRef!.setSuppressed("hand-card-hover", true);
        storeRef!.setSuppressed("hand-card-hover", false);
      });

      unsub();
      expect(consumerRenders).toBe(1);
      expect(seen).toEqual([true, false]);
    } finally {
      dom.unmount();
    }
  });
});

describe("useHexHover dismissTooltip", () => {
  const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  function createHoverHarness(delay: number) {
    let latestState: HexHoverState | null = null;
    let onHoverChangeCalls: Array<{ q: number; r: number } | null> = [];

    function Harness() {
      const ref = useRef<HexHoverState | null>(null);
      const hover = useHexHover({
        delay,
        onHoverChange: (coord) => {
          onHoverChangeCalls.push(coord);
        },
      });
      ref.current = hover;
      latestState = hover;
      return null;
    }

    const dom = mountInDom(<Harness />);
    return {
      dom,
      getState: () => {
        if (!latestState) throw new Error("Harness not mounted");
        return latestState;
      },
      getHoverChanges: () => onHoverChangeCalls,
      clearHoverChanges: () => {
        onHoverChangeCalls = [];
      },
    };
  }

  it("cancels a pending delayed hover so the tooltip never pops up after dismissal", async () => {
    const harness = createHoverHarness(40);
    try {
      act(() => {
        harness.getState().handleHexMouseEnter({ q: 1, r: 0 }, { x: 100, y: 100 }, 50);
      });
      expect(harness.getState().isTooltipVisible).toBe(false);

      // Dismiss mid-delay (e.g. pointer moved onto an enlarged hand/unit card)
      act(() => {
        harness.getState().dismissTooltip();
      });

      await act(async () => {
        await sleep(70);
      });

      expect(harness.getState().isTooltipVisible).toBe(false);
      expect(harness.getState().hoveredHex).toBeNull();
      expect(harness.getHoverChanges()).toEqual([{ q: 1, r: 0 }, null]);
    } finally {
      harness.dom.unmount();
    }
  });

  it("immediately closes an already-visible tooltip without waiting for the leave grace timer and resets tooltip-over state", async () => {
    const harness = createHoverHarness(0);
    try {
      act(() => {
        harness.getState().handleHexMouseEnter({ q: 2, r: -1 }, { x: 200, y: 150 }, 50);
      });
      expect(harness.getState().isTooltipVisible).toBe(true);
      expect(harness.getState().hoveredHex).toEqual({ q: 2, r: -1 });

      // Simulate pointer entering the tooltip before dismissal
      act(() => {
        harness.getState().handleTooltipMouseEnter();
      });

      // Dismiss must close synchronously even while pointer was marked over tooltip
      act(() => {
        harness.getState().dismissTooltip();
      });
      expect(harness.getState().isTooltipVisible).toBe(false);
      expect(harness.getState().hoveredHex).toBeNull();

      // Subsequent hex hover must NOT be stuck ignored due to stale isOverTooltipRef
      act(() => {
        harness.getState().handleHexMouseEnter({ q: 3, r: -1 }, { x: 300, y: 150 }, 50);
      });
      expect(harness.getState().isTooltipVisible).toBe(true);
      expect(harness.getState().hoveredHex).toEqual({ q: 3, r: -1 });
    } finally {
      harness.dom.unmount();
    }
  });

  it("preserves moving the pointer from a hex onto its open tooltip", async () => {
    const harness = createHoverHarness(0);
    try {
      act(() => {
        harness.getState().handleHexMouseEnter({ q: 0, r: 1 }, { x: 120, y: 120 }, 50);
      });
      expect(harness.getState().isTooltipVisible).toBe(true);

      act(() => {
        harness.getState().handleHexMouseLeave();
        harness.getState().handleTooltipMouseEnter();
      });

      await act(async () => {
        await sleep(140);
      });

      expect(harness.getState().isTooltipVisible).toBe(true);
      expect(harness.getState().hoveredHex).toEqual({ q: 0, r: 1 });

      act(() => {
        harness.getState().handleTooltipMouseLeave();
      });
      expect(harness.getState().isTooltipVisible).toBe(false);
      expect(harness.getState().hoveredHex).toBeNull();
    } finally {
      harness.dom.unmount();
    }
  });
});

describe("PixiFloatingHand + PixiHexGrid hover suppression integration", () => {
  const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  const flush = async (ms: number) => {
    await act(async () => {
      await sleep(ms);
    });
  };
  const hand = [CARD_MARCH, CARD_MARCH, CARD_MARCH];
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

  async function mountBoardAndHand() {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const initSpy = spyMockPixiApplicationInit(1280, 800);
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
    const prevElement = Reflect.get(globalThis, "Element");
    Reflect.set(globalThis, "Element", harness.dom.Element);

    const state = createMinimalState({
      players: [createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA })],
      map: {
        tiles: [{ centerCoord: { q: 0, r: 0 }, revealed: true, tileId: "starting_a", rotation: 0 }],
        hexes: {
          "0,0": createCityHexState({
            coord: { q: 0, r: 0 },
            tileId: "starting_a",
            isConquered: true,
            owner: TEST_PLAYER_0,
            shieldTokens: [TEST_PLAYER_0],
          }),
        },
        tileSlots: {},
      },
    });
    const ctx = createMockGameContext(state, []);
    let capturedApp: Application | null = null;

    const renderTree = (handProps: { mounted: boolean; isActive?: boolean }) => (
      <GameContext.Provider value={ctx}>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <CinematicProvider>
              <OverlayProvider>
                <DebugDisplayProvider>
                  <PixiAppProvider>
                    <CardInteractionProvider>
                      <PixiAppCapture onApp={(app) => { capturedApp = app; }} />
                      <PixiHexGrid />
                      {handProps.mounted && (
                        <PixiFloatingHand
                          hand={hand}
                          playableCards={playable}
                          selectedIndex={null}
                          onCardClick={() => {}}
                          viewMode="ready"
                          isActive={handProps.isActive ?? true}
                          epoch={1}
                        />
                      )}
                    </CardInteractionProvider>
                  </PixiAppProvider>
                </DebugDisplayProvider>
              </OverlayProvider>
            </CinematicProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );

    await loadAtlas();
    await act(async () => {
      harness.root.render(renderTree({ mounted: true, isActive: true }));
    });
    await flush(50);

    if (!capturedApp) {
      throw new Error("Expected Pixi Application to initialize");
    }
    const app: Application = capturedApp;
    const canvasRect = { left: 0, top: 0, width: 1280, height: 800 };
    app.canvas.getBoundingClientRect = () =>
      ({
        ...canvasRect,
        right: 1280,
        bottom: 800,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      }) as DOMRect;

    const getHexOverlay = () => {
      const hexOverlays = app.stage.getChildByLabel("hexOverlays", true);
      if (!hexOverlays?.children[0]) {
        throw new Error("Expected rendered hex overlay");
      }
      return hexOverlays.children[0];
    };

    const getCardCenter = () => {
      const handContainer = app.stage.getChildByLabel("floating-hand", true);
      const slot = handContainer?.children[1];
      const sprite = slot?.children[1];
      if (!slot || !sprite) {
        throw new Error("Expected rendered hand card slot");
      }
      const globalPt = slot.toGlobal({ x: sprite.width / 2, y: sprite.height / 2 });
      return canvasPointToViewportPoint(canvasRect, app.screen, globalPt.x, globalPt.y);
    };

    const dispatchMouseMove = async (clientX: number, clientY: number) => {
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("mousemove", {
            bubbles: true,
            cancelable: true,
            clientX,
            clientY,
          }),
        );
      });
    };

    const cleanup = async () => {
      Reflect.set(globalThis, "Element", prevElement);
      try {
        await harness.cleanup();
      } finally {
        disposeAllTextures();
        fetchSpy.mockRestore();
        loadSpy.mockRestore();
        initSpy.mockRestore();
      }
    };

    return { harness, app, renderTree, getHexOverlay, getCardCenter, dispatchMouseMove, cleanup };
  }

  it("closes hex tooltip while hovering a hand card, blocks re-opening, and resumes after leave", async () => {
    const t = await mountBoardAndHand();
    try {
      const hexOverlay = t.getHexOverlay();
      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).not.toBeNull();

      // Hovering a Pixi hand card suppresses board hover immediately and prevents re-opening.
      const cardCenter = t.getCardCenter();
      await t.dispatchMouseMove(cardCenter.x, cardCenter.y);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).toBeNull();

      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).toBeNull();

      // Leaving the hand card restores pending board hover after the tooltip delay.
      await t.dispatchMouseMove(10, 10);
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).not.toBeNull();
    } finally {
      await t.cleanup();
    }
  }, 15_000);

  it("releases hand hover suppression when pointer input is disabled (isActive=false)", async () => {
    const t = await mountBoardAndHand();
    try {
      const cardCenter = t.getCardCenter();
      await t.dispatchMouseMove(cardCenter.x, cardCenter.y);

      const hexOverlay = t.getHexOverlay();
      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).toBeNull();

      await act(async () => {
        t.harness.root.render(t.renderTree({ mounted: true, isActive: false }));
      });
      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).not.toBeNull();
    } finally {
      await t.cleanup();
    }
  }, 15_000);

  it("releases hand hover suppression when PixiFloatingHand unmounts while hovered", async () => {
    const t = await mountBoardAndHand();
    try {
      const cardCenter = t.getCardCenter();
      await t.dispatchMouseMove(cardCenter.x, cardCenter.y);

      const hexOverlay = t.getHexOverlay();
      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).toBeNull();

      await act(async () => {
        t.harness.root.render(t.renderTree({ mounted: false }));
      });
      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).not.toBeNull();
    } finally {
      await t.cleanup();
    }
  }, 15_000);

  it("resets stale DOM UI surface to canvas on a targetless hex pointerenter", async () => {
    const t = await mountBoardAndHand();
    const domButton = t.harness.dom.document.createElement("button");
    domButton.className = "unit-row__unit";
    t.harness.dom.document.body.appendChild(domButton);
    try {
      const hexOverlay = t.getHexOverlay();
      await act(async () => {
        hexOverlay.emit("pointerenter", { nativeEvent: { target: t.app.canvas } } as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).not.toBeNull();

      // Pointer moves onto DOM UI overlay -> sets pointerSurfaceRef = "dom-ui" and dismisses tooltip.
      await act(async () => {
        domButton.dispatchEvent(new t.harness.dom.Event("pointermove", { bubbles: true }));
      });
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).toBeNull();

      // Targetless hex pointerenter (nativeEvent.target missing) must default back to "canvas".
      await act(async () => {
        hexOverlay.emit("pointerenter", {} as never);
      });
      await flush(650);
      expect(t.harness.dom.document.querySelector(".hex-tooltip")).not.toBeNull();
    } finally {
      domButton.remove();
      await t.cleanup();
    }
  }, 15_000);
});
