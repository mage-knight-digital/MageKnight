import { afterEach, describe, expect, it, mock } from "bun:test";
import { act, useEffect, useState } from "react";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { Sprite, Texture, type Ticker } from "pixi.js";
import {
  CARD_MARCH,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_UTEM_GUARDSMEN,
} from "@mage-knight/shared";
import {
  BackgroundAtmosphere,
  IDLE_DUST_SLEEP_MS,
} from "../src/components/GameBoard/pixi/background/BackgroundAtmosphere";
import {
  OverlayProvider,
  useOptionalOverlayCountsRef,
  useRegisterOverlay,
} from "../src/contexts/OverlayContext";
import { GameContext } from "../src/contexts/GameContext";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import { LazyDebugPanel } from "../src/components/DebugPanel/LazyDebugPanel";
import { UnitRow } from "../src/components/Hand/UnitRow";
import { useTopHudGap } from "../src/hooks/useTopHudGap";
import {
  clearCroppedSpriteCache,
  drawWarmedSprite,
  getCachedCroppedSprite,
  requestCroppedSprite,
  shouldUseOffThreadSpriteCrop,
} from "../src/utils/warmedSpriteCanvas";
import {
  disposeCircularTokenTextures,
  getCircularTokenTexture,
} from "../src/utils/circularTokenTexture";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { installHappyDomGlobals, mountInDom } from "./helpers/domTestHarness";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

describe("Pass 3 Wave 5 performance & snappiness regressions", () => {
  afterEach(() => {
    setSoftwareWebGLRendererForTests(null);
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

  it("warmedSpriteCanvas off-thread crops large sheets, deduplicates in-flight requests, serves cached blits, and closes bitmaps on clear", async () => {
    const session = installHappyDomGlobals();
    const prevCreateImageBitmap = globalThis.createImageBitmap;
    const prevImageBitmap = globalThis.ImageBitmap;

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
            drawnImageArg = img;
          },
        }),
      } as unknown as HTMLCanvasElement;
      expect(drawWarmedSprite(fakeCanvas, largeSheet, 0, 0, 1000, 1400, 150, 210)).toBe(true);
      expect(drawnImageArg).toBe(bmpA);

      // clearCroppedSpriteCache closes tracked bitmaps and invalidates cached entries.
      clearCroppedSpriteCache();
      expect(createdBitmaps[0]?.closed).toBe(true);
      expect(getCachedCroppedSprite(largeSheet, 0, 0, 1000, 1400, 150, 210)).toBeNull();
    } finally {
      Reflect.set(globalThis, "createImageBitmap", prevCreateImageBitmap);
      Reflect.set(globalThis, "ImageBitmap", prevImageBitmap);
      session.restore();
    }
  });

  it("getCircularTokenTexture gracefully returns null for non-drawable mock textures and disposes cleanly", () => {
    expect(getCircularTokenTexture(null)).toBeNull();
    expect(getCircularTokenTexture(Texture.EMPTY)).toBeNull();
    const mockTex = new Texture({ source: Texture.WHITE.source });
    expect(getCircularTokenTexture(mockTex)).toBeNull();
    disposeCircularTokenTextures();
    mockTex.destroy(false);
  });

  it("UnitRow raises hovered units purely via CSS with 0 React re-renders on pointer enter/leave", () => {
    let parentRenders = 0;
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

    function Host() {
      parentRenders += 1;
      return (
        <UnitRow
          units={units}
          commandTokens={2}
          viewMode="ready"
          activations={activations}
          openUnitId={null}
          onOpenChange={onOpenChange}
        />
      );
    }

    const dom = mountInDom(<Host />);
    try {
      expect(parentRenders).toBe(1);
      const unitButtons = dom.queryAll(".unit-row__unit");
      expect(unitButtons).toHaveLength(2);

      // Dispatching pointerenter/pointerleave across unit buttons must trigger 0 state updates.
      act(() => {
        for (const btn of unitButtons) {
          btn.dispatchEvent(new Event("pointerenter", { bubbles: true }));
          btn.dispatchEvent(new Event("pointerleave", { bubbles: true }));
        }
      });
      expect(parentRenders).toBe(1);

      // Verify UnitRow.css handles hover/focus-within z-index elevation declaratively.
      const unitRowCss = readFileSync(
        resolve(import.meta.dir, "../src/components/Hand/UnitRow.css"),
        "utf8",
      );
      expect(unitRowCss).toContain(".unit-row > li:hover");
      expect(unitRowCss).toContain(".unit-row > li:focus-within");
    } finally {
      dom.unmount();
    }
  });

  it("useOptionalOverlayCountsRef tracks modal counts live with 0 consumer re-renders when sibling modals toggle over combat", () => {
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

    try {
      expect(refHolder.countsRef?.current.overlayCount).toBe(1);
      const rendersBefore = refReaderRenders;

      act(() => toggleModal?.(true));
      expect(refHolder.countsRef?.current.overlayCount).toBe(2);
      act(() => toggleModal?.(false));
      expect(refHolder.countsRef?.current.overlayCount).toBe(1);

      expect(refReaderRenders).toBe(rendersBefore);
    } finally {
      dom.unmount();
    }
  });

  it("useTopHudGap(false) skips DOM querySelector/getBoundingClientRect layout reads on mount", () => {
    let querySelectorCalls = 0;
    function DisabledGapConsumer() {
      const hud = useTopHudGap(false);
      return <span data-testid="gap-w">{hud.gap.width}</span>;
    }

    const session = installHappyDomGlobals();
    const origQuerySelector = document.querySelector.bind(document);
    document.querySelector = ((selector: string) => {
      querySelectorCalls += 1;
      return origQuerySelector(selector);
    }) as typeof document.querySelector;

    let dom: ReturnType<typeof mountInDom> | null = null;
    try {
      dom = mountInDom(<DisabledGapConsumer />);
      expect(querySelectorCalls).toBe(0);
      expect(Number(dom.query('[data-testid="gap-w"]')?.textContent)).toBeGreaterThan(0);
    } finally {
      document.querySelector = origQuerySelector;
      dom?.unmount();
      session.restore();
    }
  });

  it("LazyDebugPanel renders only the eager Debug toggle button until opened", () => {
    const state = createMinimalState({
      players: [createMinimalPlayer()],
    });
    const dom = mountInDom(
      <GameContext.Provider value={createMockGameContext(state, [])}>
        <LazyDebugPanel />
      </GameContext.Provider>,
    );
    try {
      const toggle = dom.query('button[title="Open Debug Panel"]');
      expect(toggle).not.toBeNull();
      expect(toggle?.textContent).toBe("Debug");
      expect(dom.query('[data-testid="debug-panel"]')).toBeNull();
    } finally {
      dom.unmount();
    }
  });
});
