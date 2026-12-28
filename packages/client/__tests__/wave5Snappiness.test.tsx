import { afterEach, describe, expect, it, mock } from "bun:test";
import { act, useEffect, useState } from "react";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Application, Container, Ticker } from "pixi.js";
import {
  CARD_MARCH,
  CARD_WOUND,
  COMBAT_PHASE_BLOCK,
  PLAY_SIDEWAYS_AS_BLOCK,
  type HexCoord,
} from "@mage-knight/shared";
import { BackgroundAtmosphere } from "../src/components/GameBoard/pixi/background";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import {
  attachDemandDrivenRender,
  isPixiStageDirty,
} from "../src/components/GameBoard/pixi/renderScheduler";
import {
  OverlayProvider,
  useIsOverlayActive,
  useOverlayFlags,
  useRegisterOverlay,
} from "../src/contexts/OverlayContext";
import { GameContext } from "../src/contexts/GameContext";
import {
  CardInteractionProvider,
  UnifiedCardMenu,
  useCardInteraction,
  type CardInteractionAction,
  type CardInteractionState,
} from "../src/components/CardInteraction";
import { CARD_INTERACTION_OPEN_MENU } from "../src/components/CardInteraction/types";
import { useHexHover } from "../src/hooks/useHexHover";
import { groupCardActions } from "../src/rust/legalActionUtils";
import type { ClientCombatState, LegalAction } from "../src/rust/types";
import { publishCombatEnemyControlsBottom } from "../src/utils/combatLayoutSync";
import { drawWarmedSprite } from "../src/utils/warmedSpriteCanvas";
import { setSoftwareWebGLRendererForTests } from "../src/utils/webglCapabilities";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { installHappyDomGlobals, mountInDom } from "./helpers/domTestHarness";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

function collectCssFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const stat = statSync(full);
    if (stat.isDirectory()) {
      out.push(...collectCssFiles(full));
    } else if (entry.endsWith(".css")) {
      out.push(full);
    }
  }
  return out;
}

describe("Wave 5 snappiness & frame-pacing regression tests", () => {
  afterEach(() => {
    setSoftwareWebGLRendererForTests(null);
    publishCombatEnemyControlsBottom(null);
  });

  it("demand-driven Pixi scheduler skips idle renders even when root stage.didChange stays true, and renders immediately on scene mutations", () => {
    const renderGroup = {
      structureDidChange: false,
      childrenRenderablesToUpdate: { index: 0 },
      childrenToUpdate: { "1": { index: 0 } },
      _onRenderContainers: [] as unknown[],
      isCachedAsTexture: false,
      textureNeedsUpdate: false,
      root: { didChange: true },
      renderGroupChildren: [] as unknown[],
    };

    const stage = {
      destroyed: false,
      visible: true,
      alpha: 1,
      didChange: true,
      renderGroup,
    } as unknown as Container;

    // PixiJS v8 never clears root stage.didChange; clean queues must report not dirty.
    expect(isPixiStageDirty(stage)).toBe(false);

    let tickFn: (() => void) | null = null;
    let removedDefaultRender = false;
    let renderCalls = 0;

    const fakeApp = {
      stage,
      canvas: {
        addEventListener: () => {},
        removeEventListener: () => {},
      },
      render() {
        renderCalls += 1;
        renderGroup.structureDidChange = false;
        renderGroup.childrenRenderablesToUpdate.index = 0;
        renderGroup.childrenToUpdate["1"]!.index = 0;
      },
      ticker: {
        remove(fn: unknown, ctx?: unknown) {
          if (fn === fakeApp.render && ctx === fakeApp) {
            removedDefaultRender = true;
          }
          if (fn === tickFn) {
            tickFn = null;
          }
        },
        add(fn: () => void) {
          tickFn = fn;
        },
      },
    } as unknown as Application;

    const controller = attachDemandDrivenRender(fakeApp);
    expect(removedDefaultRender).toBe(true);
    expect(tickFn).not.toBeNull();

    // Flush the 3 initial warm-up frames
    for (let i = 0; i < 3; i++) tickFn!();
    expect(renderCalls).toBe(3);

    // 60 completely idle ticks -> 0 WebGL render calls!
    for (let i = 0; i < 60; i++) tickFn!();
    expect(renderCalls).toBe(3);

    // Transform update triggers 1 immediate render
    renderGroup.childrenToUpdate["1"]!.index = 1;
    expect(isPixiStageDirty(stage)).toBe(true);
    tickFn!();
    expect(renderCalls).toBe(4);
    // Trailing settle frame skips render when scene stayed clean
    tickFn!();
    expect(renderCalls).toBe(4);

    // View update (Graphics/Sprite/Text) triggers 1 render
    renderGroup.childrenRenderablesToUpdate.index = 1;
    tickFn!();
    expect(renderCalls).toBe(5);

    // Structural change triggers 1 render
    renderGroup.structureDidChange = true;
    tickFn!();
    expect(renderCalls).toBe(6);

    // Stage visibility change triggers 1 render
    (stage as unknown as { visible: boolean }).visible = false;
    tickFn!();
    expect(renderCalls).toBe(7);

    // Explicit requestRender(2) guarantees 2 frames even when stage is clean
    controller.requestRender(2);
    tickFn!();
    tickFn!();
    tickFn!();
    expect(renderCalls).toBe(9);

    controller.detach();
    expect(tickFn).toBeNull();
  });

  it("AnimationManager early-returns with zero work when idle, and BackgroundAtmosphere pauses dust while hidden (combat)", async () => {
    const manager = new AnimationManager();
    let animTick: ((t: Ticker) => void) | null = null;
    manager.attach({
      add: (fn: (t: Ticker) => void) => {
        animTick = fn;
      },
      remove: () => {
        animTick = null;
      },
    } as unknown as Ticker);

    expect(manager.isAnimating("idle-check")).toBe(false);
    // Should execute cleanly without allocating/throwing across idle ticks
    for (let i = 0; i < 10; i++) {
      animTick!({ deltaMS: 16.67 } as Ticker);
    }
    expect(manager.isAnimating("idle-check")).toBe(false);
    manager.detach();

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
      const bg = new BackgroundAtmosphere();
      bg.initialize(1280, 720);
      bg.attach(bgTicker);

      const dustLayer = bg.getContainer().getChildByLabel("dust-motes");
      expect(dustLayer).not.toBeNull();
      const firstMote = dustLayer!.children[0]!;

      // Hide atmosphere (combat mode): dust must not advance or dirty the stage
      bg.getContainer().visible = false;
      const xHidden = firstMote.x;
      const yHidden = firstMote.y;
      for (let i = 0; i < 10; i++) {
        bgTick!({ deltaMS: 32 } as Ticker);
      }
      expect(firstMote.x).toBe(xHidden);
      expect(firstMote.y).toBe(yHidden);

      // Show atmosphere again: 16ms tick accumulates (<32ms throttle), second 16ms tick advances
      bg.getContainer().visible = true;
      bgTick!({ deltaMS: 16 } as Ticker);
      expect(firstMote.x).toBe(xHidden);
      bgTick!({ deltaMS: 16 } as Ticker);
      expect(firstMote.x !== xHidden || firstMote.y !== yHidden).toBe(true);

      bg.destroy();
    } finally {
      await harness.cleanup();
    }
  });

  it("drawWarmedSprite deduplicates identical draws on the same canvas and redraws when source or size changes", () => {
    const session = installHappyDomGlobals();
    try {
      let drawCalls = 0;
      const fakeCtx = {
        imageSmoothingEnabled: false,
        imageSmoothingQuality: "low" as ImageSmoothingQuality,
        clearRect: () => {},
        drawImage: () => {
          drawCalls += 1;
        },
      };
      const fakeCanvas = {
        width: 0,
        height: 0,
        getContext: (type: string) => (type === "2d" ? fakeCtx : null),
      } as unknown as HTMLCanvasElement;

      const sourceA = { width: 1000, height: 1000 } as unknown as CanvasImageSource;
      const sourceB = { width: 1000, height: 1000 } as unknown as CanvasImageSource;

      expect(drawWarmedSprite(fakeCanvas, sourceA, 10, 20, 300, 420, 150, 210)).toBe(true);
      expect(drawCalls).toBe(1);

      // Exact same canvas, source, rect, and dimensions -> skipped
      expect(drawWarmedSprite(fakeCanvas, sourceA, 10, 20, 300, 420, 150, 210)).toBe(true);
      expect(drawCalls).toBe(1);

      // Dimensions changed -> redraws
      expect(drawWarmedSprite(fakeCanvas, sourceA, 10, 20, 300, 420, 180, 252)).toBe(true);
      expect(drawCalls).toBe(2);

      // Source changed -> redraws
      expect(drawWarmedSprite(fakeCanvas, sourceB, 10, 20, 300, 420, 180, 252)).toBe(true);
      expect(drawCalls).toBe(3);
    } finally {
      session.restore();
    }
  });

  it("OverlayContext triggers 0 consumer re-renders when a sibling registers/unregisters an overlay while overlayCount stays > 0", () => {
    let registerRenders = 0;
    let activeRenders = 0;
    let flagsRenders = 0;
    let toggleModal: ((open: boolean) => void) | null = null;

    function BaseCombatOverlay() {
      registerRenders += 1;
      useRegisterOverlay(true);
      return null;
    }

    function ActiveConsumer() {
      activeRenders += 1;
      const active = useIsOverlayActive();
      return <span data-testid="active-val">{String(active)}</span>;
    }

    function FlagsConsumer() {
      flagsRenders += 1;
      const { isOverlayActive, hasDismissiblePanel } = useOverlayFlags();
      return (
        <span data-testid="flags-val">
          {String(isOverlayActive)}:{String(hasDismissiblePanel)}
        </span>
      );
    }

    function ModalController() {
      const [open, setOpen] = useState(false);
      useEffect(() => {
        toggleModal = setOpen;
      }, [setOpen]);
      useRegisterOverlay(open);
      return null;
    }

    const dom = mountInDom(
      <OverlayProvider>
        <BaseCombatOverlay />
        <ActiveConsumer />
        <FlagsConsumer />
        <ModalController />
      </OverlayProvider>,
    );

    try {
      expect(dom.query('[data-testid="active-val"]')?.textContent).toBe("true");
      expect(dom.query('[data-testid="flags-val"]')?.textContent).toBe("true:false");
      const regBefore = registerRenders;
      const activeBefore = activeRenders;
      const flagsBefore = flagsRenders;

      act(() => toggleModal?.(true));
      act(() => toggleModal?.(false));
      act(() => toggleModal?.(true));
      act(() => toggleModal?.(false));

      expect(registerRenders).toBe(regBefore);
      expect(activeRenders).toBe(activeBefore);
      expect(flagsRenders).toBe(flagsBefore);
    } finally {
      dom.unmount();
    }
  });

  it("useHexHover triggers 0 React renders during rapid hex sweeps before delay elapses and keeps handleHexMouseEnter stable", () => {
    let hostRenders = 0;
    const hoverCallbacks: Array<HexCoord | null> = [];
    const enterFnHistory: Array<ReturnType<typeof useHexHover>["handleHexMouseEnter"]> = [];
    let latestHook: ReturnType<typeof useHexHover> | null = null;

    function HoverHost() {
      hostRenders += 1;
      const hook = useHexHover({
        delay: 500,
        onHoverChange: (coord) => hoverCallbacks.push(coord),
      });
      latestHook = hook;
      enterFnHistory.push(hook.handleHexMouseEnter);
      return (
        <span data-testid="hover-state">
          {hook.isTooltipVisible ? `${hook.hoveredHex?.q},${hook.hoveredHex?.r}` : "hidden"}
        </span>
      );
    }

    const dom = mountInDom(<HoverHost />);
    try {
      expect(hostRenders).toBe(1);
      const initialEnterFn = enterFnHistory[0]!;

      // Rapid sweep across 10 hexes without waiting 500ms -> 0 React re-renders!
      act(() => {
        for (let q = 0; q < 10; q++) {
          latestHook!.handleHexMouseEnter({ q, r: 0 }, { x: 100 + q * 40, y: 200 }, 36);
        }
        latestHook!.handleHexMouseLeave();
      });

      expect(hostRenders).toBe(1);
      expect(hoverCallbacks).toHaveLength(11);
      expect(hoverCallbacks[10]).toBeNull();
      expect(dom.query('[data-testid="hover-state"]')?.textContent).toBe("hidden");
      expect(latestHook!.handleHexMouseEnter).toBe(initialEnterFn);
    } finally {
      dom.unmount();
    }
  });

  it("UnifiedCardMenu live-updates beside top clearance immediately when data-enemy-controls-bottom mutates while open in combat (Wave 4 P2 follow-up)", async () => {
    const playBasic: LegalAction = {
      PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH },
    };
    const playSideways: LegalAction = {
      PlayCardSideways: {
        hand_index: 0,
        card_id: CARD_MARCH,
        sideways_as: PLAY_SIDEWAYS_AS_BLOCK,
      },
    };
    const legalActions: LegalAction[] = [playBasic, playSideways];
    const combat: ClientCombatState = {
      phase: COMBAT_PHASE_BLOCK,
      enemies: [],
      woundsThisCombat: 0,
      woundsAssignedToHero: 0,
      fameGained: 0,
      isAtFortifiedSite: false,
      isWallFortified: false,
      attacksThisPhase: 0,
      perEnemyAttack: {},
      blockAssigned: {},
      accumulatedAttack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      declaredAttackTargets: null,
      declaredAttackType: null,
      declaredBlockTarget: null,
      declaredBlockAttackIndex: null,
      pendingDamage: {},
      damageAssignments: {},
      assaultHex: null,
      rangedSiegeAllowed: true,
    } as unknown as ClientCombatState;

    const handle: {
      state: CardInteractionState;
      dispatch: (action: CardInteractionAction) => void;
    } = {
      state: { type: "idle" },
      dispatch: () => {},
    };

    function Probe() {
      const ctx = useCardInteraction();
      useEffect(() => {
        handle.state = ctx.state;
        handle.dispatch = ctx.dispatch;
      });
      return null;
    }

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({
              combat,
              players: [createMinimalPlayer({ hand: [CARD_MARCH, CARD_WOUND] })],
            }),
            legalActions,
            mock(() => true),
            { epoch: 1 },
          )}
        >
          <div data-testid="combat-overlay" data-enemy-controls-bottom="390" />
          <CardInteractionProvider>
            <Probe />
            <UnifiedCardMenu />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>,
    );

    try {
      const cardActions = groupCardActions(legalActions).get(0)!;
      act(() => {
        handle.dispatch({
          type: CARD_INTERACTION_OPEN_MENU,
          cardId: CARD_MARCH,
          cardIndex: 0,
          snapshotEpoch: 1,
          cardActions,
        });
      });

      const besideBefore = dom.query(".card-stage__beside") as HTMLElement | null;
      expect(besideBefore).not.toBeNull();
      const topAt390 = Number.parseFloat(besideBefore!.style.top);
      expect(topAt390).toBe(398);

      // Mutate data-enemy-controls-bottom directly on the live DOM node (e.g. window resize)
      const combatEl = dom.query('[data-testid="combat-overlay"]')!;
      await act(async () => {
        combatEl.setAttribute("data-enemy-controls-bottom", "440");
        await new Promise((resolveTick) => setTimeout(resolveTick, 0));
      });

      const besideAfterDomAttr = dom.query(".card-stage__beside") as HTMLElement | null;
      const topAt440 = Number.parseFloat(besideAfterDomAttr!.style.top);
      expect(topAt440).toBe(448);

      // Also verify direct pub/sub updates work immediately
      act(() => {
        combatEl.removeAttribute("data-enemy-controls-bottom");
        publishCombatEnemyControlsBottom(480);
      });
      const besideAfterPublish = dom.query(".card-stage__beside") as HTMLElement | null;
      const topAt480 = Number.parseFloat(besideAfterPublish!.style.top);
      expect(topAt480).toBe(488);
    } finally {
      dom.unmount();
    }
  });

  it("enforces zero backdrop-filter over WebGL and zero transition: all across client CSS", () => {
    const srcDir = resolve(import.meta.dir, "../src");
    const cssFiles = collectCssFiles(srcDir);
    expect(cssFiles.length).toBeGreaterThan(20);

    const backdropViolations: string[] = [];
    const transitionAllViolations: string[] = [];

    for (const file of cssFiles) {
      const raw = readFileSync(file, "utf8");
      // Strip block comments before checking active CSS declarations
      const stripped = raw.replace(/\/\*[\s\S]*?\*\//g, "");
      if (/\bbackdrop-filter\s*:/i.test(stripped)) {
        backdropViolations.push(file);
      }
      if (/\btransition\s*:\s*all\b/i.test(stripped)) {
        transitionAllViolations.push(file);
      }
    }

    expect(backdropViolations).toEqual([]);
    expect(transitionAllViolations).toEqual([]);
  });
});
