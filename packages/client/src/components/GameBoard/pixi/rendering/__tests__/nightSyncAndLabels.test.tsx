import { beforeAll, describe, expect, it, spyOn } from "bun:test";
import { act, useRef } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, Graphics, Text, Texture, type Application } from "pixi.js";
import {
  ABILITY_FORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_PHYSICAL,
  ENEMY_DIGGERS,
  HERO_TOVAK,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  type TimeOfDay,
} from "@mage-knight/shared";
import { mountInDom } from "../../../../../../__tests__/helpers/domTestHarness";
import { createMinimalState } from "../../../../../../__tests__/helpers/clientStateFixtures";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "../../../../../../__tests__/helpers/pixiDomHarness";
import { OverlayProvider } from "../../../../../contexts/OverlayContext";
import { PixiAppProvider } from "../../../../../contexts/PixiAppContext";
import { PIXI_FONT_UI } from "../../../../../utils/pixiFonts";
import {
  PixiEnemyCard,
  getEnemyCardTheme,
  getEnemyTraitTags,
  type EnemyCardData,
} from "../../../../Combat/PixiEnemyCard";
import { PiecePicker } from "../../../../PiecePicker/PiecePicker";
import { SetupScreen } from "../../../../Setup/SetupScreen";
import type { CameraState, WorldLayers } from "../../types";
import { createIntroSettler } from "../../../hooks/boardIntroStage";
import { useGameBoardRenderer } from "../../../hooks/useGameBoardRenderer";
import {
  getBoardShapePalette,
  getExploreGhostPalette,
  renderBoardShape,
  renderGhostHexes,
} from "../ghostHexes";
import { renderHeroIntoContainer } from "../hero";

function createTestWorldLayers(): WorldLayers {
  return {
    boardShape: new Container(),
    tiles: new Container(),
    cityMarkers: new Container(),
    overlayTiles: new Container(),
    walls: new Container(),
    shadows: new Container(),
    particles: new Container(),
    hexOverlays: new Container(),
    pathPreview: new Container(),
    enemies: new Container(),
    shields: new Container(),
    hero: new Container(),
    ghostHexes: new Container(),
    ui: new Container(),
  };
}

function createTestCamera(): CameraState {
  return {
    center: { x: 0, y: 0 },
    zoom: 1,
    targetCenter: { x: 0, y: 0 },
    targetZoom: 1,
    isPanning: false,
    minZoom: 0.25,
    bounds: { minX: -1000, maxX: 1000, minY: -1000, maxY: 1000 },
    screenWidth: 1440,
    screenHeight: 900,
  };
}

function collectGraphicsColors(root: Container): number[] {
  const colors: number[] = [];
  const visit = (node: Container) => {
    if (node instanceof Graphics) {
      for (const instruction of node.context.instructions) {
        const data = instruction.data as
          | { readonly style?: { readonly color?: number } }
          | undefined;
        if (typeof data?.style?.color === "number") {
          colors.push(data.style.color);
        }
      }
    }
    for (const child of node.children) {
      if (child instanceof Container) {
        visit(child);
      }
    }
  };
  visit(root);
  return colors;
}

function collectTexts(root: Container): Text[] {
  const texts: Text[] = [];
  const visit = (node: Container) => {
    if (node instanceof Text) {
      texts.push(node);
    }
    for (const child of node.children) {
      if (child instanceof Container) {
        visit(child);
      }
    }
  };
  visit(root);
  return texts;
}

describe("Wave 1 Night Pixi sync, hero label floor, and PiecePicker header grounding", () => {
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

  it("renders board-shape unfilled tile outlines with Day parchment vs Night silver-slate colors", () => {
    const layers = createTestWorldLayers();
    const tileSlots = {
      "1,0": { coord: { q: 1, r: 0 }, row: 0, column: 1, filled: false },
    };
    const day = getBoardShapePalette(false);
    const night = getBoardShapePalette(true);

    renderBoardShape(layers, tileSlots, false);
    const dayColors = collectGraphicsColors(layers.boardShape);
    expect(dayColors).toContain(day.fill);
    expect(dayColors).toContain(day.stroke);
    expect(dayColors).not.toContain(night.fill);

    renderBoardShape(layers, tileSlots, true);
    const nightColors = collectGraphicsColors(layers.boardShape);
    expect(nightColors).toContain(night.fill);
    expect(nightColors).toContain(night.stroke);
    expect(nightColors).not.toContain(day.fill);
  });

  it("renders explore ghost outlines and cost pill text using PIXI_FONT_UI and Day/Night palettes", () => {
    const layers = createTestWorldLayers();
    const target = {
      coord: { q: 1, r: -1 },
      cost: 2,
      direction: "NE" as const,
    };
    const day = getExploreGhostPalette(false);
    const night = getExploreGhostPalette(true);

    renderGhostHexes(layers, [target], () => {}, false);
    const dayColors = collectGraphicsColors(layers.ghostHexes);
    const dayTexts = collectTexts(layers.ghostHexes);
    expect(dayColors).toContain(day.stroke);
    expect(dayColors).toContain(day.pillBg);
    expect(dayTexts.length).toBeGreaterThanOrEqual(2);
    for (const textNode of dayTexts) {
      expect(textNode.style.fontFamily).toBe(PIXI_FONT_UI);
    }

    renderGhostHexes(layers, [target], () => {}, true);
    const nightColors = collectGraphicsColors(layers.ghostHexes);
    const nightTexts = collectTexts(layers.ghostHexes);
    expect(nightColors).toContain(night.stroke);
    expect(nightColors).toContain(night.pillBg);
    expect(nightColors).not.toContain(day.pillBg);
    for (const textNode of nightTexts) {
      expect(textNode.style.fontFamily).toBe(PIXI_FONT_UI);
    }
  });

  it("switches a mounted PixiEnemyCard instance cleanly from Day antique brass to Night tarnished silver", async () => {
    const enemy = {
      instanceId: "diggers_0",
      enemyId: ENEMY_DIGGERS,
      name: "Diggers",
      color: "gray" as const,
      attack: 3,
      attackElement: ELEMENT_PHYSICAL,
      armor: 3,
      effectiveArmor: 3,
      fame: 2,
      resistances: [],
      effectiveResistances: [],
      abilities: [ABILITY_FORTIFIED],
      attacks: null,
      isBlocked: false,
      isDefeated: false,
      isVolkare: false,
      isFactionLeader: false,
    };

    const cardData: EnemyCardData = {
      enemy,
      position: { x: 240, y: 180 },
      tokenRadius: 48,
      width: 180,
      isTargeted: false,
      moves: [],
      phase: COMBAT_PHASE_RANGED_SIEGE,
    };

    const dayTheme = getEnemyCardTheme(false);
    const nightTheme = getEnemyCardTheme(true);
    expect(getEnemyTraitTags(cardData, false).find((t) => t.icon === "fortified")?.textColor).toBe(
      dayTheme.fortifiedText,
    );
    expect(getEnemyTraitTags(cardData, true).find((t) => t.icon === "fortified")?.textColor).toBe(
      nightTheme.fortifiedText,
    );

    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();

    const renderTree = (isNight: boolean) => (
      <PixiAppProvider>
        <PixiTestBinder app={app} overlayLayer={overlayLayer}>
          <PixiEnemyCard enemies={[cardData]} isNight={isNight} />
        </PixiTestBinder>
      </PixiAppProvider>
    );

    try {
      await act(async () => {
        harness.root.render(renderTree(false));
      });
      const dayColors = collectGraphicsColors(overlayLayer);
      expect(dayColors).toContain(dayTheme.plate);
      expect(dayColors).toContain(dayTheme.plateEdge);
      expect(dayColors).not.toContain(nightTheme.plateEdge);

      await act(async () => {
        harness.root.render(renderTree(true));
      });
      const nightColors = collectGraphicsColors(overlayLayer);
      expect(nightColors).toContain(nightTheme.plate);
      expect(nightColors).toContain(nightTheme.plateEdge);
      expect(nightColors).not.toContain(dayTheme.plateEdge);
    } finally {
      await harness.cleanup();
      overlayLayer.destroy({ children: true });
    }
  });

  it("renders a named non-local hero label Text node with fontSize >= 12 and PIXI_FONT_UI", async () => {
    const loadSpy = spyOn(Assets, "load").mockImplementation((async () =>
      Texture.WHITE) as typeof Assets.load);
    const container = new Container();
    try {
      await renderHeroIntoContainer(
        container,
        { q: 0, r: 0 },
        HERO_TOVAK,
        {
          isLocal: false,
          heroName: "Tovak",
          indexInHex: 0,
          totalInHex: 1,
        },
      );

      const labels = collectTexts(container);
      const heroLabel = labels.find((node) => node.text === "Tovak");
      expect(heroLabel).toBeDefined();
      expect(heroLabel?.style.fontFamily).toBe(PIXI_FONT_UI);
      expect(Number(heroLabel?.style.fontSize)).toBeGreaterThanOrEqual(12);
    } finally {
      loadSpy.mockRestore();
      container.destroy({ children: true });
    }
  });

  it("updates mounted useGameBoardRenderer boardShape on Day->Night and flushes deferred redraws on intro settle", async () => {
    const layers = createTestWorldLayers();
    const world = new Container();
    const introPlayedRef = { current: false };
    const introInProgressRef = { current: true };
    const hasDeferredHeroUpdateDuringIntroRef = { current: false };
    const hasDeferredBoardShapeUpdateDuringIntroRef = { current: false };
    const sessionIdRef = { current: 1 };
    let flushedBoardShape = 0;

    const settler = createIntroSettler({
      world,
      sessionId: 1,
      sessionIdRef,
      introPlayedRef,
      introInProgressRef,
      hasDeferredHeroUpdateDuringIntroRef,
      hasDeferredBoardShapeUpdateDuringIntroRef,
      startIntro: () => {},
      emitAnimationEvent: () => {},
      onFlushDeferredHeroUpdate: () => {},
      onFlushDeferredBoardShapeUpdate: () => {
        flushedBoardShape += 1;
      },
    });

    hasDeferredBoardShapeUpdateDuringIntroRef.current = true;
    settler.finalize(1, 0);
    expect(introPlayedRef.current).toBe(true);
    expect(hasDeferredBoardShapeUpdateDuringIntroRef.current).toBe(false);
    expect(flushedBoardShape).toBe(1);

    const baseMap = createMinimalState().map;
    const map = {
      ...baseMap,
      tileSlots: {
        "1,0": { coord: { q: 1, r: 0 }, row: 0, column: 1, filled: false },
      },
    };
    let startIntroCount = 0;

    function HookHarness({ timeOfDay }: { readonly timeOfDay: TimeOfDay }) {
      const appRef = useRef<Application | null>(null);
      const layersRef = useRef<WorldLayers | null>(layers);
      const worldRef = useRef<Container | null>(world);
      const backgroundRef = useRef(null);
      const animationManagerRef = useRef(null);
      const particleManagerRef = useRef(null);
      const cameraRef = useRef<CameraState>(createTestCamera());
      const hasCenteredOnHeroRef = useRef(true);
      const cameraReadyRef = useRef(true);
      const heroContainersRef = useRef(new Map<string, Container>());

      useGameBoardRenderer({
        isInitialized: true,
        map,
        players: [],
        myPlayerId: null,
        exploreTargets: [],
        timeOfDay,
        appRef,
        layersRef,
        worldRef,
        backgroundRef,
        animationManagerRef,
        particleManagerRef,
        cameraRef,
        hasCenteredOnHeroRef,
        cameraReadyRef,
        heroContainersRef,
        centerAndApplyCamera: () => {},
        emitAnimationEvent: () => {},
        startIntro: () => {
          startIntroCount += 1;
        },
        isInCinematic: false,
        playCinematic: () => {},
      });
      return null;
    }

    const mounted = mountInDom(<HookHarness timeOfDay={TIME_OF_DAY_DAY} />);
    try {
      await act(async () => {
        await Promise.resolve();
      });
      const day = getBoardShapePalette(false);
      expect(collectGraphicsColors(layers.boardShape)).toContain(day.fill);

      mounted.render(<HookHarness timeOfDay={TIME_OF_DAY_NIGHT} />);
      const night = getBoardShapePalette(true);
      const renderedColors = collectGraphicsColors(layers.boardShape);
      expect(renderedColors).toContain(night.fill);
      expect(renderedColors).toContain(night.stroke);
      expect(renderedColors).not.toContain(day.fill);
      expect(startIntroCount).toBe(0);
    } finally {
      mounted.unmount();
      world.destroy({ children: true });
    }
  });

  it("shows and clears the More scenarios scroll cue on SetupScreen AdventureStep when the scenario rail overflows", () => {
    const mounted = mountInDom(
      <SetupScreen onComplete={() => {}} onBackToMenu={() => {}} />,
    );
    try {
      const list = mounted.query(".setup-adventure__list");
      const wrap = mounted.query(".setup-adventure__list-wrap");
      expect(list).not.toBeNull();
      expect(wrap).not.toBeNull();
      if (!list || !wrap) return;

      let scrollTopValue = 0;
      Object.defineProperty(list, "scrollHeight", { configurable: true, get: () => 800 });
      Object.defineProperty(list, "clientHeight", { configurable: true, get: () => 400 });
      Object.defineProperty(list, "scrollTop", {
        configurable: true,
        get: () => scrollTopValue,
        set: (v: number) => {
          scrollTopValue = v;
        },
      });

      act(() => {
        list.dispatchEvent(new mounted.happyWindow.Event("scroll") as unknown as Event);
      });
      expect(wrap.getAttribute("data-can-scroll-down")).toBe("true");
      expect(mounted.query(".setup-adventure__list-cue")?.textContent).toContain("More scenarios");

      scrollTopValue = 400;
      act(() => {
        list.dispatchEvent(new mounted.happyWindow.Event("scroll") as unknown as Event);
      });
      expect(wrap.getAttribute("data-can-scroll-down")).toBeNull();
      expect(mounted.query(".setup-adventure__list-cue")).toBeNull();
    } finally {
      mounted.unmount();
    }
  });

  it("wraps PiecePicker question and note inside a structural .piece-picker__header container", () => {
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PiecePicker
          question="Rethink — discard up to 3 cards"
          note="Choose cards to replace before your turn begins."
          groups={[]}
          confirm={{ label: "Confirm", onClick: () => {} }}
        />
      </OverlayProvider>,
    );

    expect(html).toContain('<header class="piece-picker__header">');
    expect(html).toContain("Rethink — discard up to 3 cards");
    expect(html).toContain("Choose cards to replace before your turn begins.");
    expect(html).toContain("piece-picker__button--confirm");
  });
});
