import { afterEach, describe, expect, it, mock, spyOn } from "bun:test";
import { act, lazy, Profiler, Suspense, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { Assets, Container, Graphics, Sprite, Texture, TextureSource, type Ticker } from "pixi.js";
import {
  CARD_MARCH,
  HERO_ARYTHEA,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_UTEM_GUARDSMEN,
  type PlayableCard,
} from "@mage-knight/shared";
import { UI_ART } from "../src/assets/ui";
import { getHeroTokenUrl } from "../src/assets/assetPaths";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { ChunkErrorBoundary } from "../src/components/ChunkErrorBoundary";
import {
  debugPanelLoader,
  LazyDebugPanel,
} from "../src/components/DebugPanel/LazyDebugPanel";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import {
  BackgroundAtmosphere,
  IDLE_DUST_SLEEP_MS,
} from "../src/components/GameBoard/pixi/background/BackgroundAtmosphere";
import { renderHeroIntoContainer } from "../src/components/GameBoard/pixi/rendering/hero";
import { PixiFloatingHand } from "../src/components/Hand/PixiFloatingHand";
import { UnitRow } from "../src/components/Hand/UnitRow";
import { GameContext } from "../src/contexts/GameContext";
import {
  OverlayProvider,
  useOptionalOverlayCountsRef,
  useRegisterOverlay,
} from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { useTopHudGap } from "../src/hooks/useTopHudGap";
import { useWarmedSpriteCanvas } from "../src/hooks/useWarmedSpriteCanvas";
import { loadAtlas, resetAtlasCache, type SpriteData } from "../src/utils/cardAtlas";
import {
  disposeCircularTokenTextures,
  getCircularTokenTexture,
} from "../src/utils/circularTokenTexture";
import { canvasPointToViewportPoint } from "../src/utils/pixiCoordinates";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import {
  clearCroppedSpriteCache,
  drawCroppedSpriteBitmap,
  drawWarmedSprite,
  getCachedCroppedSprite,
  requestCroppedSprite,
  shouldUseOffThreadSpriteCrop,
} from "../src/utils/warmedSpriteCanvas";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import {
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { installHappyDomGlobals, mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

class FakeImageBitmap {
  readonly width: number;
  readonly height: number;
  closed = false;
  constructor(width: number, height: number) {
    this.width = width;
    this.height = height;
  }
  close() {
    this.closed = true;
  }
}

describe("Pass 3 Wave 5 performance & snappiness regressions", () => {
  afterEach(() => {
    setSoftwareWebGLRendererForTests(null);
    Assets.cache.reset();
    disposeAllTextures();
    resetAtlasCache();
    clearCroppedSpriteCache();
    disposeCircularTokenTextures();
  });

  it("BackgroundAtmosphere enters demand-driven idle dust sleep on hardware GPU and wakes immediately on activity or Night shift", async () => {
    const harness = createPixiDomHarness();
    let bgTick: ((t: Ticker) => void) | null = null;
    const bgTicker = {
      add: (fn: (t: Ticker) => void) => {
        bgTick = fn;
      },
      remove: () => {
        bgTick = null;
      },
    } as unknown as Ticker;

    try {
      setSoftwareWebGLRendererForTests(false);
      const bg = new BackgroundAtmosphere({ dustCount: 6 });
      bg.initialize(1280, 720);
      bg.attach(bgTicker);

      const surfaceLayer = bg.getContainer().getChildByLabel("table-surface-layers")!;
      const daySprite = surfaceLayer.getChildByLabel("gradient") as Sprite;
      const nightSprite = surfaceLayer.getChildByLabel("gradient-night") as Sprite;
      // Lazy opposite backdrop: Day texture is materialized immediately, Night stays Texture.EMPTY until needed.
      expect(daySprite.texture).not.toBe(Texture.EMPTY);
      expect(nightSprite.texture).toBe(Texture.EMPTY);

      const dustLayer = bg.getContainer().getChildByLabel("dust-motes")!;
      const firstMote = dustLayer.children[0]!;

      // Active window (< IDLE_DUST_SLEEP_MS): dust drifts cleanly.
      const xStart = firstMote.x;
      const yStart = firstMote.y;
      bgTick!({ deltaMS: 32 } as Ticker);
      expect(firstMote.x !== xStart || firstMote.y !== yStart).toBe(true);

      // Exceed IDLE_DUST_SLEEP_MS: dust pauses in place so idle GPU draw calls drop to 0/sec.
      bgTick!({ deltaMS: IDLE_DUST_SLEEP_MS } as Ticker);
      const xSleeping = firstMote.x;
      const ySleeping = firstMote.y;
      for (let i = 0; i < 10; i++) {
        bgTick!({ deltaMS: 32 } as Ticker);
      }
      expect(firstMote.x).toBe(xSleeping);
      expect(firstMote.y).toBe(ySleeping);

      // Explicit activity wakes dust immediately on the next step.
      bg.markActive();
      bgTick!({ deltaMS: 32 } as Ticker);
      expect(firstMote.x !== xSleeping || firstMote.y !== ySleeping).toBe(true);

      // Switching to Night lazily materializes the Night backdrop texture.
      bg.setNight(true, { immediate: true });
      expect(nightSprite.texture).not.toBe(Texture.EMPTY);
      expect(nightSprite.visible).toBe(true);

      bg.detach(bgTicker);
      bg.destroy();
    } finally {
      await harness.cleanup();
    }
  });

  it("warmedSpriteCanvas deduplicates crops, protects 64/65 pending consumers until drawn, and invalidates in-flight crops on clear", async () => {
    const session = installHappyDomGlobals();
    const prevCreateImageBitmap = globalThis.createImageBitmap;
    const prevImageBitmap = globalThis.ImageBitmap;

    const createdBitmaps: FakeImageBitmap[] = [];
    let cropCalls = 0;

    try {
      Reflect.set(globalThis, "ImageBitmap", FakeImageBitmap);
      Reflect.set(
        globalThis,
        "createImageBitmap",
        async (
          _src: unknown,
          _sx: number,
          _sy: number,
          _sw: number,
          _sh: number,
          opts?: { resizeWidth?: number; resizeHeight?: number },
        ) => {
          cropCalls += 1;
          const bmp = new FakeImageBitmap(opts?.resizeWidth ?? 150, opts?.resizeHeight ?? 210);
          createdBitmaps.push(bmp);
          return bmp;
        },
      );

      const smallSource = new FakeImageBitmap(512, 512) as unknown as CanvasImageSource;
      const largeSheet = new FakeImageBitmap(7000, 5600) as unknown as CanvasImageSource;

      expect(shouldUseOffThreadSpriteCrop(smallSource)).toBe(false);
      expect(shouldUseOffThreadSpriteCrop(largeSheet)).toBe(true);

      // Deduplicates concurrent off-thread crop calls for the same card rectangle.
      const [bmpA, bmpB] = await Promise.all([
        requestCroppedSprite(largeSheet, 0, 0, 1000, 1400, 150, 210),
        requestCroppedSprite(largeSheet, 0, 0, 1000, 1400, 150, 210),
      ]);
      expect(cropCalls).toBe(1);
      expect(bmpA).toBe(bmpB);
      expect(getCachedCroppedSprite(largeSheet, 0, 0, 1000, 1400, 150, 210)).toBe(bmpA);

      // drawWarmedSprite blits the cached tiny ImageBitmap instead of the 7000x5600 sheet.
      let drawnImageArg: unknown = null;
      const fakeCanvas = {
        width: 0,
        height: 0,
        getContext: () => ({
          clearRect: () => {},
          drawImage: (img: unknown) => {
            if ((img as FakeImageBitmap).closed) {
              throw new Error("Attempted to draw closed ImageBitmap");
            }
            drawnImageArg = img;
          },
        }),
      } as unknown as HTMLCanvasElement;
      expect(drawWarmedSprite(fakeCanvas, largeSheet, 0, 0, 1000, 1400, 150, 210)).toBe(true);
      expect(drawnImageArg).toBe(bmpA);

      // 64/65 eviction boundary: all 65 concurrent crops remain open for awaiting consumers to draw,
      // and the evicted bitmap closes cleanly once the macrotask flushes.
      clearCroppedSpriteCache();
      const batchResults = await Promise.all(
        Array.from({ length: 65 }, (_, index) =>
          requestCroppedSprite(largeSheet, index * 100, 0, 100, 140, 100, 140),
        ),
      );
      const firstBatchBmp = batchResults[0] as unknown as FakeImageBitmap | null;
      expect(firstBatchBmp).not.toBeNull();
      expect(firstBatchBmp?.closed).toBe(false);
      expect(
        drawCroppedSpriteBitmap(
          fakeCanvas,
          largeSheet,
          firstBatchBmp as unknown as ImageBitmap,
          0,
          0,
          100,
          140,
          100,
          140,
        ),
      ).toBe(true);

      // Allow deferred macrotask close flush to reclaim the evicted bitmap.
      await new Promise((r) => setTimeout(r, 10));
      expect(firstBatchBmp?.closed).toBe(true);

      // Cache clear before an in-flight crop resolves invalidates & closes the late bitmap.
      let resolveLate!: (bmp: FakeImageBitmap) => void;
      Reflect.set(
        globalThis,
        "createImageBitmap",
        () =>
          new Promise<FakeImageBitmap>((resolve) => {
            resolveLate = resolve;
          }),
      );
      const latePromise = requestCroppedSprite(largeSheet, 9900, 0, 100, 140, 100, 140);
      clearCroppedSpriteCache();
      const lateBmp = new FakeImageBitmap(100, 140);
      resolveLate(lateBmp);
      expect(await latePromise).toBeNull();
      expect(lateBmp.closed).toBe(true);
      expect(getCachedCroppedSprite(largeSheet, 9900, 0, 100, 140, 100, 140)).toBeNull();
    } finally {
      Reflect.set(globalThis, "createImageBitmap", prevCreateImageBitmap);
      Reflect.set(globalThis, "ImageBitmap", prevImageBitmap);
      session.restore();
    }
  });

  it("useWarmedSpriteCanvas draws onto a replacement canvas after off-thread crop rejection", async () => {
    const harness = createPixiDomHarness();
    const prevCreateImageBitmap = globalThis.createImageBitmap;
    const prevImageBitmap = globalThis.ImageBitmap;
    const sheetSrc = "/assets/test-large-sheet.jpg";

    const largeSheet = new FakeImageBitmap(4000, 2800);
    const texSource = new TextureSource({ width: 4000, height: 2800 });
    Object.defineProperty(texSource, "resource", {
      value: largeSheet,
      configurable: true,
      writable: true,
    });
    const sheetTex = new Texture({ source: texSource });
    Assets.cache.set(sheetSrc, sheetTex);

    const drawnCanvases: HTMLCanvasElement[] = [];
    const canvasProto = harness.dom.HTMLCanvasElement.prototype as unknown as {
      getContext: (type: string) => unknown;
    };
    canvasProto.getContext = function getContext(this: HTMLCanvasElement, type: string) {
      if (type !== "2d") return null;
      return {
        imageSmoothingEnabled: true,
        imageSmoothingQuality: "high",
        clearRect: () => {},
        drawImage: () => {
          drawnCanvases.push(this);
        },
      };
    };

    const spriteData: SpriteData = {
      src: sheetSrc,
      col: 0,
      row: 0,
      sheetWidth: 4000,
      sheetHeight: 2800,
      spriteWidth: 1000,
      spriteHeight: 1400,
      rowHeight: 1400,
    };

    function SwapRootPiece({ clickable }: { readonly clickable: boolean }) {
      const warmed = useWarmedSpriteCanvas(spriteData, "card:march", 160, 0.71);
      const canvas = warmed.useWarmedCanvas ? (
        <canvas ref={warmed.canvasRef} data-testid="warmed-canvas" />
      ) : null;
      return clickable ? <button type="button">{canvas}</button> : <div>{canvas}</div>;
    }

    try {
      Reflect.set(globalThis, "ImageBitmap", FakeImageBitmap);
      Reflect.set(globalThis, "createImageBitmap", () =>
        Promise.reject(new Error("crop unsupported")),
      );

      await act(async () => {
        harness.root.render(<SwapRootPiece clickable={false} />);
      });
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });

      const firstCanvas = harness.host.querySelector('[data-testid="warmed-canvas"]') as HTMLCanvasElement;
      expect(firstCanvas).not.toBeNull();
      expect(drawnCanvases).toContain(firstCanvas);

      // Swap wrapper <div> -> <button>, replacing the <canvas> node with unchanged hook inputs.
      await act(async () => {
        harness.root.render(<SwapRootPiece clickable />);
      });
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });

      const replacementCanvas = harness.host.querySelector('[data-testid="warmed-canvas"]') as HTMLCanvasElement;
      expect(replacementCanvas).not.toBeNull();
      expect(replacementCanvas).not.toBe(firstCanvas);
      expect(drawnCanvases).toContain(replacementCanvas);
    } finally {
      Reflect.set(globalThis, "createImageBitmap", prevCreateImageBitmap);
      Reflect.set(globalThis, "ImageBitmap", prevImageBitmap);
      sheetTex.destroy(true);
      await harness.cleanup();
    }
  });

  it("getCircularTokenTexture clips and caches drawable textures, omits Graphics mask on heroes, and destroys prior hero children on clear", async () => {
    const harness = createPixiDomHarness();
    let clipCalls = 0;
    let arcCalls = 0;
    let drawImageCalls = 0;
    const canvasProto = harness.dom.HTMLCanvasElement.prototype as unknown as {
      getContext: (type: string) => unknown;
    };
    canvasProto.getContext = (type: string) => {
      if (type !== "2d") return null;
      return {
        imageSmoothingEnabled: true,
        imageSmoothingQuality: "high",
        save: () => {},
        restore: () => {},
        beginPath: () => {},
        closePath: () => {},
        arc: () => {
          arcCalls += 1;
        },
        clip: () => {
          clipCalls += 1;
        },
        drawImage: () => {
          drawImageCalls += 1;
        },
      };
    };

    try {
      // Null / mock non-drawable textures fall back to null.
      expect(getCircularTokenTexture(null)).toBeNull();
      expect(getCircularTokenTexture(Texture.EMPTY)).toBeNull();
      const nonDrawableTex = new Texture({ source: Texture.WHITE.source });
      expect(getCircularTokenTexture(nonDrawableTex)).toBeNull();

      // Drawable canvas-backed texture produces a cached circular texture.
      const srcCanvas = harness.dom.document.createElement("canvas");
      srcCanvas.width = 128;
      srcCanvas.height = 128;
      const drawableSource = new TextureSource({ width: 128, height: 128 });
      Object.defineProperty(drawableSource, "resource", {
        value: srcCanvas,
        configurable: true,
        writable: true,
      });
      const drawableTex = new Texture({ source: drawableSource });

      const circularFirst = getCircularTokenTexture(drawableTex);
      expect(circularFirst).not.toBeNull();
      expect(circularFirst).not.toBe(drawableTex);
      expect(arcCalls).toBe(1);
      expect(clipCalls).toBe(1);
      expect(drawImageCalls).toBe(1);

      // Second call hits the cache and returns the exact same instance without redrawing.
      const circularSecond = getCircularTokenTexture(drawableTex);
      expect(circularSecond).toBe(circularFirst);
      expect(drawImageCalls).toBe(1);

      // renderHeroIntoContainer uses pre-clipped texture with NO Graphics mask when available.
      const heroUrl = getHeroTokenUrl(HERO_ARYTHEA);
      Assets.cache.set(heroUrl, drawableTex);
      Assets.cache.set(UI_ART.heroMapRing, nonDrawableTex);

      const heroContainer = new Container();
      await renderHeroIntoContainer(heroContainer, { q: 0, r: 0 }, HERO_ARYTHEA, {
        isLocal: true,
        indexInHex: 0,
        totalInHex: 1,
      });
      const heroSprite = heroContainer.getChildByLabel("hero-token") as Sprite;
      expect(heroSprite).not.toBeNull();
      expect(heroSprite.texture).toBe(circularFirst!);
      expect(heroSprite.mask).toBeFalsy();
      expect(
        heroContainer.children.some(
          (child) => child instanceof Graphics && child.label !== "hero-contact-shadow",
        ),
      ).toBe(false);

      // Clearing position/heroId destroys all prior children (not merely detaches them).
      const priorChildren = [...heroContainer.children];
      expect(priorChildren.length).toBeGreaterThan(0);
      await renderHeroIntoContainer(heroContainer, null, null, {
        isLocal: true,
        indexInHex: 0,
        totalInHex: 1,
      });
      expect(heroContainer.children).toHaveLength(0);
      for (const child of priorChildren) {
        expect(child.destroyed).toBe(true);
      }

      // Non-drawable token texture falls back to attaching a Graphics mask.
      Assets.cache.set(heroUrl, nonDrawableTex);
      await renderHeroIntoContainer(heroContainer, { q: 0, r: 0 }, HERO_ARYTHEA, {
        isLocal: true,
        indexInHex: 0,
        totalInHex: 1,
      });
      const fallbackSprite = heroContainer.getChildByLabel("hero-token") as Sprite;
      expect(fallbackSprite.mask).toBeInstanceOf(Graphics);
      heroContainer.destroy({ children: true });

      // disposeCircularTokenTextures destroys derived texture without destroying source.
      disposeCircularTokenTextures();
      expect(circularFirst!.destroyed).toBe(true);
      expect(drawableTex.destroyed).toBe(false);

      drawableTex.destroy(true);
      nonDrawableTex.destroy(false);
    } finally {
      await harness.cleanup();
    }
  });

  it("UnitRow raises hovered/focused units via CSS with 0 UnitRow commits on pointer and focus transitions", () => {
    let unitRowCommits = 0;
    const units = [
      {
        instanceId: "u1",
        unitId: UNIT_PEASANTS,
        level: 1,
        state: UNIT_STATE_READY,
        wounded: false,
        woundCount: 0,
      },
      {
        instanceId: "u2",
        unitId: UNIT_UTEM_GUARDSMEN,
        level: 2,
        state: UNIT_STATE_READY,
        wounded: false,
        woundCount: 0,
      },
    ];
    const activations = new Map();
    const onOpenChange = mock(() => {});

    const dom = mountInDom(
      <Profiler
        id="UnitRow"
        onRender={() => {
          unitRowCommits += 1;
        }}
      >
        <UnitRow
          units={units}
          commandTokens={2}
          viewMode="ready"
          activations={activations}
          openUnitId={null}
          onOpenChange={onOpenChange}
        />
      </Profiler>,
    );
    try {
      expect(unitRowCommits).toBe(1);
      const unitButtons = dom.queryAll(".unit-row__unit");
      const listItems = dom.queryAll(".unit-row > li");
      expect(unitButtons).toHaveLength(2);

      // Dispatch React-delegated pointerover/pointerout + focusin/focusout events.
      act(() => {
        for (const btn of unitButtons) {
          btn.dispatchEvent(new dom.happyWindow.Event("pointerover", { bubbles: true }) as unknown as Event);
          btn.dispatchEvent(new dom.happyWindow.Event("pointerenter", { bubbles: false }) as unknown as Event);
          btn.dispatchEvent(new dom.happyWindow.Event("focusin", { bubbles: true }) as unknown as Event);
        }
      });
      for (const li of listItems) {
        expect(li.className).not.toContain("raised");
      }
      act(() => {
        for (const btn of unitButtons) {
          btn.dispatchEvent(new dom.happyWindow.Event("focusout", { bubbles: true }) as unknown as Event);
          btn.dispatchEvent(new dom.happyWindow.Event("pointerout", { bubbles: true }) as unknown as Event);
          btn.dispatchEvent(new dom.happyWindow.Event("pointerleave", { bubbles: false }) as unknown as Event);
        }
      });

      expect(unitRowCommits).toBe(1);
    } finally {
      dom.unmount();
    }
  });

  it("useOptionalOverlayCountsRef tracks modal counts with 0 re-renders and gates ActivityFeed L hotkey in combat", () => {
    let refReaderRenders = 0;
    const refHolder: {
      countsRef: { readonly current: { overlayCount: number; hasDismissiblePanel: boolean } } | null;
    } = { countsRef: null };
    let toggleModal: ((open: boolean) => void) | null = null;

    function CombatBaseline() {
      useRegisterOverlay(true);
      return null;
    }

    function RefConsumer() {
      refReaderRenders += 1;
      refHolder.countsRef = useOptionalOverlayCountsRef();
      return null;
    }

    function ModalToggle() {
      const [open, setOpen] = useState(false);
      useEffect(() => {
        toggleModal = setOpen;
      }, [setOpen]);
      useRegisterOverlay(open);
      return null;
    }

    const state = createMinimalState({
      players: [createMinimalPlayer({ hand: [CARD_MARCH] })],
      combat: createCombatState(),
    });

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, [])}>
          <CombatBaseline />
          <RefConsumer />
          <ActivityFeed />
          <ModalToggle />
        </GameContext.Provider>
      </OverlayProvider>,
    );

    const pressL = () => {
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", {
            key: "l",
            bubbles: true,
            cancelable: true,
          }),
        );
      });
    };

    try {
      const toggleBtn = dom.query("button.activity-feed__toggle") as HTMLButtonElement;
      expect(refHolder.countsRef?.current.overlayCount).toBe(1);
      const rendersBefore = refReaderRenders;

      // Baseline combat overlay count (1): L opens and closes the chronicle cleanly.
      expect(toggleBtn.getAttribute("aria-expanded")).toBe("false");
      pressL();
      expect(toggleBtn.getAttribute("aria-expanded")).toBe("true");
      pressL();
      expect(toggleBtn.getAttribute("aria-expanded")).toBe("false");

      // Opening a sibling registered modal (count 2) blocks L with 0 RefConsumer re-renders.
      act(() => toggleModal?.(true));
      expect(refHolder.countsRef?.current.overlayCount).toBe(2);
      pressL();
      expect(toggleBtn.getAttribute("aria-expanded")).toBe("false");

      // Closing the sibling modal restores L hotkey immediately.
      act(() => toggleModal?.(false));
      expect(refHolder.countsRef?.current.overlayCount).toBe(1);
      pressL();
      expect(toggleBtn.getAttribute("aria-expanded")).toBe("true");

      expect(refReaderRenders).toBe(rendersBefore);
    } finally {
      dom.unmount();
    }
  });

  it("useTopHudGap skips DOM layout reads when disabled and measures synchronously in layout effect on enablement", () => {
    const session = installHappyDomGlobals({ innerWidth: 1280, innerHeight: 800 });
    const { happyWindow } = session;
    // Queue rAF callbacks without running them immediately so we verify pre-paint layout measurement.
    const queuedRafs: FrameRequestCallback[] = [];
    const queueRaf = (cb: FrameRequestCallback) => {
      queuedRafs.push(cb);
      return queuedRafs.length;
    };
    Reflect.set(happyWindow, "requestAnimationFrame", queueRaf);
    Reflect.set(globalThis, "requestAnimationFrame", queueRaf);

    let querySelectorCalls = 0;
    let rectCalls = 0;

    // Add a mock top HUD plate so getBoundingClientRect is exercised when enabled.
    const roundBoardPlate = happyWindow.document.createElement("div");
    roundBoardPlate.className = "round-board__plate";
    happyWindow.document.body.appendChild(roundBoardPlate);

    const origQuerySelector = happyWindow.document.querySelector.bind(happyWindow.document);
    happyWindow.document.querySelector = ((selector: string) => {
      querySelectorCalls += 1;
      return origQuerySelector(selector);
    }) as typeof happyWindow.document.querySelector;

    const origGetRect = happyWindow.Element.prototype.getBoundingClientRect;
    happyWindow.Element.prototype.getBoundingClientRect = function getRect(
      this: InstanceType<typeof happyWindow.Element>,
    ) {
      rectCalls += 1;
      if (this.className === "round-board__plate") {
        return new happyWindow.DOMRect(16, 12, 244, 80);
      }
      return origGetRect.call(this);
    };

    function GapConsumer({ enabled }: { readonly enabled: boolean }) {
      const hud = useTopHudGap(enabled);
      return (
        <span data-testid="gap-metrics">
          {`${hud.gap.left}:${hud.plateBottom}`}
        </span>
      );
    }

    const host = happyWindow.document.createElement("div");
    happyWindow.document.body.appendChild(host);
    const root = createRoot(host as unknown as Element);

    try {
      act(() => {
        root.render(<GapConsumer enabled={false} />);
      });
      // Zero DOM queries or bounding-rect reads while disabled.
      expect(querySelectorCalls).toBe(0);
      expect(rectCalls).toBe(0);

      // Enabling measures synchronously in useLayoutEffect before rAF paints.
      act(() => {
        root.render(<GapConsumer enabled />);
      });
      expect(querySelectorCalls).toBeGreaterThan(0);
      expect(rectCalls).toBeGreaterThan(0);
      expect(host.querySelector('[data-testid="gap-metrics"]')?.textContent).toBe("268:92");
    } finally {
      act(() => {
        root.unmount();
      });
      happyWindow.Element.prototype.getBoundingClientRect = origGetRect;
      session.restore();
    }
  });

  it("LazyDebugPanel defers loading until preload/open, preserves selected tab across close/reopen, and handles Escape", async () => {
    const loadSpy = spyOn(debugPanelLoader, "load");
    const state = createMinimalState({
      players: [createMinimalPlayer()],
    });
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, [])}>
          <LazyDebugPanel />
        </GameContext.Provider>
      </OverlayProvider>,
    );

    try {
      const toggle = dom.query('button[title="Open Debug Panel"]') as HTMLButtonElement | null;
      expect(toggle).not.toBeNull();
      expect(toggle?.textContent).toBe("Debug");
      expect(dom.query('[data-testid="debug-panel"]')).toBeNull();
      expect(loadSpy).toHaveBeenCalledTimes(0);

      // Hover triggers preload without opening the panel.
      act(() => {
        toggle?.dispatchEvent(
          new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event,
        );
      });
      expect(loadSpy).toHaveBeenCalledTimes(1);
      expect(dom.query('[data-testid="debug-panel"]')).toBeNull();

      // Clicking opens the lazy DebugPanel asynchronously; await the actual loader promise(s).
      await act(async () => {
        toggle?.click();
        await Promise.all(
          loadSpy.mock.results
            .filter((r) => r.type === "return")
            .map((r) => Promise.resolve(r.value)),
        );
        await Promise.resolve();
      });
      expect(dom.query('[data-testid="debug-panel"]')).not.toBeNull();

      // Switch to Audio tab, close via button, reopen, and assert Audio tab is preserved.
      const audioTab = dom.query("#debug-tab-audio") as HTMLButtonElement;
      expect(audioTab).not.toBeNull();
      act(() => audioTab.click());
      expect(audioTab.getAttribute("aria-selected")).toBe("true");

      const closeBtn = dom.query('button[aria-label="Close Debug Panel"]') as HTMLButtonElement;
      act(() => closeBtn.click());
      expect(dom.query('[data-testid="debug-panel"]')).toBeNull();

      const reopenToggle = dom.query('button[title="Open Debug Panel"]') as HTMLButtonElement;
      expect(reopenToggle).not.toBeNull();
      await act(async () => {
        reopenToggle.click();
        await Promise.resolve();
      });
      expect(dom.query("#debug-tab-audio")?.getAttribute("aria-selected")).toBe("true");

      // Escape closes the reopened panel and restores the toggle button.
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", {
            key: "Escape",
            bubbles: true,
            cancelable: true,
          }),
        );
      });
      expect(dom.query('[data-testid="debug-panel"]')).toBeNull();
      expect(dom.query('button[title="Open Debug Panel"]')).not.toBeNull();
    } finally {
      loadSpy.mockRestore();
      dom.unmount();
    }
  });

  it("ChunkErrorBoundary catches rejected lazy chunk imports and presents reload/menu recovery UI", async () => {
    const consoleErrorSpy = spyOn(console, "error").mockImplementation(() => {});
    const onMenu = mock(() => {});
    const onReload = mock(() => {});
    const BrokenLazyChunk = lazy(() => Promise.reject(new Error("Simulated chunk 404")));

    const dom = mountInDom(
      <ChunkErrorBoundary
        surfaceLabel="combat stage"
        onReturnToMenu={onMenu}
        onReload={onReload}
      >
        <Suspense fallback={<div data-testid="loading-chunk">Loading...</div>}>
          <BrokenLazyChunk />
        </Suspense>
      </ChunkErrorBoundary>,
    );

    try {
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });

      const recovery = dom.query('[data-testid="chunk-error-boundary"]');
      expect(recovery).not.toBeNull();
      expect(recovery?.textContent).toContain("Failed to load combat stage");

      dom.clickButton("chunk-error-reload");
      expect(onReload).toHaveBeenCalledTimes(1);

      dom.clickButton("chunk-error-menu");
      expect(onMenu).toHaveBeenCalledTimes(1);
    } finally {
      consoleErrorSpy.mockRestore();
      dom.unmount();
    }
  });

  it("PixiFloatingHand uses 1ms hover animation duration on software WebGL and smooth duration on hardware WebGL", async () => {
    const harness = createPixiDomHarness({ width: 1280, height: 800 });
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(async () => Texture.WHITE);
    const animateSpy = spyOn(AnimationManager.prototype, "animate");
    const { app, overlayLayer } = createMockPixiApp(1280, 800);
    const canvasRect = { left: 0, top: 0, width: 1280, height: 800 };
    app.canvas.getBoundingClientRect = () =>
      ({
        ...canvasRect,
        right: canvasRect.width,
        bottom: canvasRect.height,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      }) as DOMRect;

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
    const prevElement = Reflect.get(globalThis, "Element");
    Reflect.set(globalThis, "Element", harness.dom.Element);

    try {
      await loadAtlas();
      setSoftwareWebGLRendererForTests(true);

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
                    onCardClick={() => {}}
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
      const slot1 = handContainer?.children[1];
      expect(slot1).toBeDefined();
      const sprite1 = slot1!.children[1]!;
      const canvasCenter = slot1!.toGlobal({ x: sprite1.width / 2, y: sprite1.height / 2 });
      const hoverPt = canvasPointToViewportPoint(canvasRect, app.screen, canvasCenter.x, canvasCenter.y);

      animateSpy.mockClear();
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("mousemove", {
            bubbles: true,
            clientX: hoverPt.x,
            clientY: hoverPt.y,
          }),
        );
      });

      const swHoverCall = animateSpy.mock.calls.find(
        ([id]) => typeof id === "string" && id.startsWith("hand-card-"),
      );
      expect(swHoverCall).toBeDefined();
      expect(swHoverCall?.[2]?.duration).toBe(1);

      // Clear hover and switch to hardware WebGL: hover animation uses smooth duration (> 1ms).
      setSoftwareWebGLRendererForTests(false);
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("mousemove", {
            bubbles: true,
            clientX: 0,
            clientY: 0,
          }),
        );
      });
      animateSpy.mockClear();
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("mousemove", {
            bubbles: true,
            clientX: hoverPt.x,
            clientY: hoverPt.y,
          }),
        );
      });

      const hwHoverCall = animateSpy.mock.calls.find(
        ([id]) => typeof id === "string" && id.startsWith("hand-card-"),
      );
      expect(hwHoverCall).toBeDefined();
      expect(hwHoverCall?.[2]?.duration).toBeGreaterThan(1);
    } finally {
      Reflect.set(globalThis, "Element", prevElement);
      animateSpy.mockRestore();
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });
});
