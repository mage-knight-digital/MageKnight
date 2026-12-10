import { describe, expect, it, mock, spyOn } from "bun:test";
import { Window } from "happy-dom";
import { Application, Assets, Container, Graphics, Rectangle, Sprite, Text, Texture } from "pixi.js";
import { act, useEffect, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_MARCH,
  CARD_WOUND,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMY_ORC,
  GAME_PHASE_ROUND,
  HERO_KRANG,
  ROUND_PHASE_PLAYER_TURNS,
  ROUND_PHASE_TACTICS_SELECTION,
  TACTIC_EARLY_BIRD,
  TACTIC_PLANNING,
  TACTIC_RETHINK,
  TACTIC_THE_RIGHT_MOMENT,
  TIME_OF_DAY_DAY,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_UTEM_SWORDSMEN,
  type CardId,
  type ClientCombatState,
  type ClientGameState,
  type ClientHexEnemy,
  type ClientHexState,
  type ClientPlayer,
  type ClientSite,
} from "@mage-knight/shared";
import { CardMenuPositionProvider } from "../src/context/CardMenuPositionContext";
import { GameContext, type GameContextValue } from "../src/context/GameContext";
import {
  AnimationDispatcherProvider,
  useAnimationDispatcher,
} from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider, usePixiApp } from "../src/contexts/PixiAppContext";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { PieMenuRenderer } from "../src/components/CardInteraction/PieMenuRenderer";
import { PixiPieMenu } from "../src/components/CardActionMenu/PixiPieMenu";
import { PixiHexGrid } from "../src/components/GameBoard/PixiHexGrid";
import { PixiTacticCarousel } from "../src/components/Hand/PixiTacticCarousel";
import { PlayerHand } from "../src/components/Hand/PlayerHand";
import {
  EnemyTooltipContent,
  HexTooltip,
  SiteTooltipContent,
} from "../src/components/HexTooltip";
import { PixiCardSelectionOverlay } from "../src/components/Overlays/PixiCardSelectionOverlay";
import type { LegalAction } from "../src/rust/types";
import { loadAtlas } from "../src/utils/cardAtlas";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";

const noop = () => {};
const SITE_DUNGEON = "dungeon" as const;
const SITE_VILLAGE = "village" as const;

function stubAtlasFetch() {
  const impl = Object.assign(
    async () => new Response(JSON.stringify(MINIMAL_ATLAS), { status: 200 }),
    { preconnect: noop }
  ) as unknown as typeof fetch;
  return spyOn(globalThis, "fetch").mockImplementation(impl);
}

const MINIMAL_ATLAS = {
  sheets: {
    basic_actions: {
      file: "sheets/basic_actions.webp",
      width: 200,
      height: 300,
      cols: 1,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    spells: {
      file: "sheets/spells.webp",
      width: 200,
      height: 300,
      cols: 1,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    wound: {
      file: "sheets/wound.webp",
      width: 200,
      height: 300,
      cols: 1,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    tactics: {
      file: "sheets/tactics.webp",
      width: 400,
      height: 600,
      cols: 2,
      rows: 2,
      cardWidth: 200,
      cardHeight: 300,
    },
    units_regular: {
      file: "sheets/units_regular.webp",
      width: 400,
      height: 300,
      cols: 2,
      rows: 1,
      cardWidth: 200,
      cardHeight: 300,
    },
    crystals: {
      file: "sheets/crystals.webp",
      width: 64,
      height: 64,
      cols: 1,
      rows: 1,
      iconWidth: 64,
      iconHeight: 64,
    },
  },
  cards: {
    basic_actions: {
      [CARD_MARCH]: { col: 0, row: 0, color: "green" },
    },
    advanced_actions: {},
    spells: {},
    artifacts: {},
    wound: {
      [CARD_WOUND]: { col: 0, row: 0, color: "gray" },
    },
    tactics: {
      [TACTIC_EARLY_BIRD]: { col: 0, row: 0, color: "day" },
      [TACTIC_RETHINK]: { col: 1, row: 0, color: "day" },
      [TACTIC_THE_RIGHT_MOMENT]: { col: 0, row: 1, color: "day" },
      [TACTIC_PLANNING]: { col: 1, row: 1, color: "day" },
    },
  },
  units: {
    elite: {},
    regular: {
      [UNIT_PEASANTS]: { sheet: "units_regular", col: 0, row: 0 },
      [UNIT_UTEM_SWORDSMEN]: { sheet: "units_regular", col: 1, row: 0 },
    },
  },
  icons: {
    crystals: {
      red: { col: 0, row: 0 },
    },
  },
};

interface DomHarness {
  readonly dom: Window;
  readonly host: HTMLDivElement;
  readonly root: ReturnType<typeof createRoot>;
  cleanup(): Promise<void>;
}

function createDomHarness(): DomHarness {
  const dom = new Window({ innerWidth: 1280, innerHeight: 800 });
  const globals: Record<string, unknown> = {
    window: dom,
    document: dom.document,
    navigator: dom.navigator,
    HTMLElement: dom.HTMLElement,
    HTMLInputElement: dom.HTMLInputElement,
    HTMLTextAreaElement: dom.HTMLTextAreaElement,
    HTMLSelectElement: dom.HTMLSelectElement,
    HTMLCanvasElement: dom.HTMLCanvasElement,
    CanvasRenderingContext2D: class {},
    Audio: class {
      preload = "";
      volume = 0;
      currentTime = 0;
      play() {
        return Promise.resolve();
      }
    },
    Node: dom.Node,
    Event: dom.Event,
    MouseEvent: dom.MouseEvent,
    KeyboardEvent: dom.KeyboardEvent,
    DOMRect: dom.DOMRect,
    requestAnimationFrame: (cb: FrameRequestCallback) =>
      dom.setTimeout(() => cb(performance.now()), 0) as unknown as number,
    cancelAnimationFrame: (id: number) => dom.clearTimeout(id as unknown as ReturnType<typeof setTimeout>),
    addEventListener: dom.addEventListener.bind(dom),
    removeEventListener: dom.removeEventListener.bind(dom),
    IS_REACT_ACT_ENVIRONMENT: true,
  };
  const previousGlobals = Object.fromEntries(
    Object.keys(globals).map((key) => [key, Reflect.get(globalThis, key)])
  );
  Object.assign(globalThis, globals);

  // Provide minimal 2D context metrics so Pixi Text can measure labels in happy-dom.
  const canvasProto = dom.HTMLCanvasElement.prototype as unknown as {
    getContext: (type: string) => unknown;
  };
  canvasProto.getContext = (type: string) => {
    if (type !== "2d") return null;
    return {
      font: "",
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      save: noop,
      restore: noop,
      scale: noop,
      translate: noop,
      clearRect: noop,
      fillRect: noop,
      strokeRect: noop,
      fillText: noop,
      strokeText: noop,
      drawImage: noop,
      beginPath: noop,
      arc: noop,
      fill: noop,
      stroke: noop,
      createRadialGradient: () => ({ addColorStop: noop }),
      createLinearGradient: () => ({ addColorStop: noop }),
      measureText: (text: string) => ({
        width: text.length * 8,
        actualBoundingBoxAscent: 12,
        actualBoundingBoxDescent: 4,
        fontBoundingBoxAscent: 14,
        fontBoundingBoxDescent: 4,
      }),
      getImageData: (_x: number, _y: number, w: number, h: number) => ({
        data: new Uint8ClampedArray(Math.max(1, w * h * 4)),
      }),
    };
  };

  const host = dom.document.createElement("div") as unknown as HTMLDivElement;
  dom.document.body.appendChild(host as unknown as Parameters<typeof dom.document.body.appendChild>[0]);
  const root = createRoot(host);

  return {
    dom,
    host,
    root,
    async cleanup() {
      await act(async () => {
        root.unmount();
      });
      Object.assign(globalThis, previousGlobals);
      await dom.close();
    },
  };
}

function createMockPixiApp(): { app: Application; overlayLayer: Container } {
  const app = new Application();
  const canvas = document.createElement("canvas");
  app.renderer = {
    canvas,
    screen: new Rectangle(0, 0, 1280, 800),
    on: noop,
    render: noop,
    destroy() {
      canvas.remove();
    },
  } as unknown as Application["renderer"];
  for (const plugin of Application._plugins) {
    plugin.init.call(app, { autoStart: false });
  }
  const overlayLayer = new Container();
  overlayLayer.sortableChildren = true;
  app.stage.addChild(overlayLayer);
  return { app, overlayLayer };
}

function advanceTicker(app: Application, deltaMs = 1500): void {
  const now = performance.now();
  app.ticker.update(now);
  app.ticker.update(now + deltaMs);
}

function PixiTestBinder({
  app,
  overlayLayer,
  children,
}: {
  app: Application;
  overlayLayer: Container;
  children: ReactNode;
}) {
  const { setApp, setOverlayLayer } = usePixiApp();
  useEffect(() => {
    setApp(app);
    setOverlayLayer(overlayLayer);
    return () => {
      setApp(null);
      setOverlayLayer(null);
    };
  }, [app, overlayLayer, setApp, setOverlayLayer]);
  return <>{children}</>;
}

function createMinimalPlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return {
    id: "player_0",
    hero: HERO_KRANG,
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 2,
    hand: [CARD_MARCH],
    handCount: 1,
    deckCount: 10,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    selectedTactic: null,
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    pending: null,
    ...overrides,
  } as ClientPlayer;
}

function createMinimalState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return {
    phase: GAME_PHASE_ROUND,
    roundPhase: ROUND_PHASE_PLAYER_TURNS,
    timeOfDay: TIME_OF_DAY_DAY,
    round: 1,
    turnOrder: ["player_0"],
    currentPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [createMinimalPlayer()],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: { dice: [] },
    offers: {
      units: [UNIT_PEASANTS],
      advancedActions: [],
      spells: [],
      commonSkills: [],
      monasteryAdvancedActions: [],
    },
    deckCounts: { spells: 10, advancedActions: 10, artifacts: 10, units: 10 },
    combat: null,
    woundPileCount: 16,
    scenarioEndTriggered: false,
    gameEnded: false,
    totalRounds: 6,
    dummyPlayer: null,
    ...overrides,
  } as unknown as ClientGameState;
}

function createGameContextValue(
  state: ClientGameState,
  legalActions: LegalAction[],
  sendAction: (action: LegalAction) => void = noop
): GameContextValue {
  return {
    state,
    events: [],
    myPlayerId: "player_0",
    legalActions,
    epoch: 1,
    actionLog: [],
    clearActionLog: noop,
    isActionLogEnabled: false,
    setActionLogEnabled: noop,
    sendAction,
  };
}

function collectDescendants<T>(
  root: Container,
  predicate: (node: unknown) => node is T
): T[] {
  const found: T[] = [];
  const visit = (node: Container) => {
    if (predicate(node)) {
      found.push(node);
    }
    for (const child of node.children) {
      if (child instanceof Container) {
        visit(child);
      } else if (predicate(child)) {
        found.push(child);
      }
    }
  };
  visit(root);
  return found;
}

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createTestTexture(): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 400;
  canvas.height = 600;
  return Texture.from(canvas);
}

function extractAnimationDelays(html: string): string[] {
  const matches = [...html.matchAll(/animation-delay:([^;"]+)/g)];
  return matches.map((m) => m[1]!.trim());
}

describe("tooltip animation stagger indices", () => {
  it("SiteTooltipContent assigns sequential delays across optional sections and 0s when not animating", () => {
    const dungeon: ClientSite = {
      siteType: SITE_DUNGEON,
      owner: null,
      isConquered: false,
      isBurned: false,
    };

    const animatedHtml = renderToStaticMarkup(
      <SiteTooltipContent
        site={dungeon}
        isAnimating={true}
        startIndex={1}
        timeOfDay={TIME_OF_DAY_DAY}
      />
    );
    // Header(1), Divider(2), Fight(3), Reward(4), Special lines(5, 6)
    expect(extractAnimationDelays(animatedHtml)).toEqual([
      "0.08s",
      "0.16s",
      "0.24s",
      "0.32s",
      "0.4s",
      "0.48s",
    ]);

    const staticHtml = renderToStaticMarkup(
      <SiteTooltipContent
        site={dungeon}
        isAnimating={false}
        startIndex={1}
        timeOfDay={TIME_OF_DAY_DAY}
      />
    );
    expect(extractAnimationDelays(staticHtml)).toEqual(["0s", "0s", "0s", "0s", "0s", "0s"]);
  });

  it("EnemyTooltipContent assigns sequential delays for header, revealed enemies, and unrevealed footer", () => {
    const enemies: ClientHexEnemy[] = [
      { tokenId: `${ENEMY_ORC}_1`, color: "green", isRevealed: true },
      { tokenId: "unknown_beast_1", color: "brown", isRevealed: true },
      { color: "gray", isRevealed: false },
    ];

    const animatedHtml = renderToStaticMarkup(
      <EnemyTooltipContent
        enemies={enemies}
        isAnimating={true}
        showHeader={true}
        startIndex={2}
      />
    );
    // Header(2), Enemy0(3), Enemy1(4), Unrevealed(5)
    expect(extractAnimationDelays(animatedHtml)).toEqual(["0.16s", "0.24s", "0.32s", "0.4s"]);

    const staticHtml = renderToStaticMarkup(
      <EnemyTooltipContent
        enemies={enemies}
        isAnimating={false}
        showHeader={true}
        startIndex={2}
      />
    );
    expect(extractAnimationDelays(staticHtml)).toEqual(["0s", "0s", "0s", "0s"]);
  });

  it("HexTooltip computes hint delay via shared tooltip animation helper", () => {
    const hex: ClientHexState = {
      coord: { q: 0, r: 0 },
      terrain: "plains",
      tileId: "tile_a",
      site: {
        siteType: SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
      },
      enemies: [],
      rampagingEnemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const html = renderToStaticMarkup(
      <HexTooltip
        hex={hex}
        coord={{ q: 0, r: 0 }}
        position={{ x: 100, y: 100 }}
        hexRadius={40}
        isVisible={true}
        timeOfDay={TIME_OF_DAY_DAY}
      />
    );
    // Village has 4 lines (header, divider, interaction, special) => hint index 4 => 0.32s
    expect(html).toContain("hex-tooltip__hint");
    expect(extractAnimationDelays(html).at(-1)).toBe("0.32s");
  });
});

describe("PieMenuRenderer lifecycle", () => {
  it("ignores stale out-of-order card texture resolutions, clears when centerCardId unsets, and uses latest callbacks", async () => {
    const harness = createDomHarness();
    const fetchSpy = stubAtlasFetch();

    const marchDeferred = createDeferred<Texture>();
    const woundDeferred = createDeferred<Texture>();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async (src: unknown) => {
      const url = String(src);
      if (url.includes("basic_actions")) return marchDeferred.promise;
      if (url.includes("wound")) return woundDeferred.promise;
      return createTestTexture();
    });

    const { app, overlayLayer } = createMockPixiApp();
    const cancel1 = mock(() => {});
    const cancel2 = mock(() => {});
    const select1 = mock((_id: string) => {});
    const select2 = mock((_id: string) => {});
    const wedges = [
      { id: "basic", label: "Basic", color: 0x336699, hoverColor: 0x4477aa },
    ];

    try {
      await loadAtlas();

      const renderMenu = (
        centerCardId: CardId | undefined,
        onCancel: () => void,
        onSelect: (id: string) => void
      ) => (
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PieMenuRenderer
              wedges={wedges}
              centerCardId={centerCardId}
              cardWidth={120}
              cardHeight={180}
              onCancel={onCancel}
              onSelect={onSelect}
            />
          </PixiTestBinder>
        </PixiAppProvider>
      );

      // Start loading CARD_MARCH, then switch to CARD_WOUND before CARD_MARCH finishes.
      await act(async () => {
        harness.root.render(renderMenu(CARD_MARCH, cancel1, select1));
      });
      await act(async () => {
        harness.root.render(renderMenu(CARD_WOUND, cancel2, select2));
      });

      const woundBase = createTestTexture();
      const marchBase = createTestTexture();

      // Resolve CARD_WOUND first.
      await act(async () => {
        woundDeferred.resolve(woundBase);
        await Promise.resolve();
        await Promise.resolve();
      });

      const spritesAfterWound = collectDescendants(
        overlayLayer,
        (node): node is Sprite => node instanceof Sprite
      );
      expect(spritesAfterWound).toHaveLength(1);
      expect(spritesAfterWound[0]!.texture.source).toBe(woundBase.source);

      // Now resolve the stale CARD_MARCH request — must NOT overwrite CARD_WOUND.
      await act(async () => {
        marchDeferred.resolve(marchBase);
        await Promise.resolve();
        await Promise.resolve();
      });

      const spritesAfterStaleMarch = collectDescendants(
        overlayLayer,
        (node): node is Sprite => node instanceof Sprite
      );
      expect(spritesAfterStaleMarch).toHaveLength(1);
      expect(spritesAfterStaleMarch[0]!.texture.source).toBe(woundBase.source);

      // Verify updated onCancel and onSelect callbacks fire instead of stale initial ones.
      const interactiveGraphics = collectDescendants(
        overlayLayer,
        (node): node is Graphics => node instanceof Graphics && node.eventMode === "static"
      );
      expect(interactiveGraphics.length).toBeGreaterThanOrEqual(2);
      interactiveGraphics[0]!.emit("pointerdown", {} as never);
      expect(cancel2).toHaveBeenCalledTimes(1);
      expect(cancel1).toHaveBeenCalledTimes(0);

      interactiveGraphics[1]!.emit("pointerdown", {} as never);
      advanceTicker(app);
      expect(select2).toHaveBeenCalledWith("basic");
      expect(select1).toHaveBeenCalledTimes(0);

      // Clearing centerCardId immediately removes the center card sprite.
      await act(async () => {
        harness.root.render(renderMenu(undefined, cancel2, select2));
      });
      const spritesAfterClear = collectDescendants(
        overlayLayer,
        (node): node is Sprite => node instanceof Sprite
      );
      expect(spritesAfterClear).toHaveLength(0);
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });
});

describe("PixiPieMenu callback ref freshness", () => {
  it("invokes the latest onCancel and onSelect callbacks after prop updates", async () => {
    const harness = createDomHarness();
    const { app, overlayLayer } = createMockPixiApp();
    const cancel1 = mock(() => {});
    const cancel2 = mock(() => {});
    const select1 = mock((_id: string) => {});
    const select2 = mock((_id: string) => {});
    const items = [
      { id: "option_a", label: "Option A", color: 0x336699, hoverColor: 0x4477aa },
    ];

    try {
      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiPieMenu items={items} onCancel={cancel1} onSelect={select1} />
            </PixiTestBinder>
          </PixiAppProvider>
        );
      });

      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiPieMenu items={items} onCancel={cancel2} onSelect={select2} />
            </PixiTestBinder>
          </PixiAppProvider>
        );
      });

      const interactiveGraphics = collectDescendants(
        overlayLayer,
        (node): node is Graphics => node instanceof Graphics && node.eventMode === "static"
      );
      expect(interactiveGraphics.length).toBeGreaterThanOrEqual(2);

      interactiveGraphics[0]!.emit("pointerdown", {} as never);
      expect(cancel2).toHaveBeenCalledTimes(1);
      expect(cancel1).toHaveBeenCalledTimes(0);

      interactiveGraphics[1]!.emit("pointerdown", {} as never);
      advanceTicker(app);
      expect(select2).toHaveBeenCalledWith("option_a");
      expect(select1).toHaveBeenCalledTimes(0);
    } finally {
      app.destroy(true);
      await harness.cleanup();
    }
  });
});

describe("PixiCardSelectionOverlay ref and filter updates", () => {
  it("updates selectableIndices and invokes latest onSelect, onSkip, and onUndo callbacks", async () => {
    const harness = createDomHarness();
    const fetchSpy = stubAtlasFetch();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());

    const { app, overlayLayer } = createMockPixiApp();
    const select1 = mock((_cards: readonly CardId[]) => {});
    const select2 = mock((_cards: readonly CardId[]) => {});
    const skip1 = mock(() => {});
    const skip2 = mock(() => {});
    const undo1 = mock(() => {});
    const undo2 = mock(() => {});
    const cards: CardId[] = [CARD_MARCH, CARD_WOUND];

    try {
      const renderOverlay = (
        cardFilter: (cardId: CardId) => boolean,
        onSelect: (selected: readonly CardId[]) => void,
        onSkip: () => void,
        onUndo: () => void
      ) => (
        <PixiAppProvider>
          <PixiTestBinder app={app} overlayLayer={overlayLayer}>
            <PixiCardSelectionOverlay
              instruction="Discard a card"
              cards={cards}
              minSelect={1}
              maxSelect={1}
              cardFilter={cardFilter}
              onSelect={onSelect}
              canSkip={true}
              onSkip={onSkip}
              onUndo={onUndo}
            />
          </PixiTestBinder>
        </PixiAppProvider>
      );

      // Initially only CARD_MARCH is selectable.
      await act(async () => {
        harness.root.render(
          renderOverlay((id) => id === CARD_MARCH, select1, skip1, undo1)
        );
      });

      // Update filter so only CARD_WOUND is selectable, and replace all callbacks.
      await act(async () => {
        harness.root.render(
          renderOverlay((id) => id === CARD_WOUND, select2, skip2, undo2)
        );
      });

      const interactiveContainers = collectDescendants(
        overlayLayer,
        (node): node is Container =>
          node instanceof Container &&
          !(node instanceof Graphics) &&
          !(node instanceof Sprite) &&
          node.eventMode === "static"
      );
      const cardContainers = interactiveContainers.filter((container) =>
        container.children.some((child) => child instanceof Sprite)
      );
      const findButtonByLabel = (label: string) =>
        interactiveContainers.find((container) =>
          container.children.some((child) => child instanceof Text && child.text === label)
        );
      expect(cardContainers).toHaveLength(2);
      const [card0, card1] = cardContainers;
      const undoBtn = findButtonByLabel("Cancel");
      const skipBtn = findButtonByLabel("Skip");
      const confirmBtn = findButtonByLabel("Confirm");
      expect(undoBtn).toBeDefined();
      expect(skipBtn).toBeDefined();
      expect(confirmBtn).toBeDefined();

      // Clicking card0 (CARD_MARCH) must be rejected by the updated cardFilter.
      card0!.emit("pointerdown", {} as never);
      confirmBtn!.emit("pointerdown", {} as never);
      expect(select2).toHaveBeenCalledTimes(0);

      // Clicking card1 (CARD_WOUND) must succeed and pass through updated onSelect.
      card1!.emit("pointerdown", {} as never);
      confirmBtn!.emit("pointerdown", {} as never);
      expect(select2).toHaveBeenCalledWith([CARD_WOUND]);
      expect(select1).toHaveBeenCalledTimes(0);

      skipBtn!.emit("pointerdown", {} as never);
      expect(skip2).toHaveBeenCalledTimes(1);
      expect(skip1).toHaveBeenCalledTimes(0);

      undoBtn!.emit("pointerdown", {} as never);
      expect(undo2).toHaveBeenCalledTimes(1);
      expect(undo1).toHaveBeenCalledTimes(0);
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });
});

describe("PixiTacticCarousel new-round selection reset", () => {
  it("blocks duplicate clicks in the same round and allows selection again when availableTactics changes", async () => {
    const harness = createDomHarness();
    const fetchSpy = stubAtlasFetch();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());

    const { app, overlayLayer } = createMockPixiApp();
    const sendAction = mock((_action: LegalAction) => {});

    let emitManaComplete: (() => void) | null = null;
    function AnimationEmitterBridge() {
      const { emit } = useAnimationDispatcher();
      emitManaComplete = () => emit("mana-source-complete");
      return null;
    }

    const round1Actions: LegalAction[] = [
      { SelectTactic: { tactic_id: TACTIC_EARLY_BIRD } },
      { SelectTactic: { tactic_id: TACTIC_RETHINK } },
    ];
    const round2Actions: LegalAction[] = [
      { SelectTactic: { tactic_id: TACTIC_THE_RIGHT_MOMENT } },
      { SelectTactic: { tactic_id: TACTIC_PLANNING } },
    ];

    const state = createMinimalState({
      roundPhase: ROUND_PHASE_TACTICS_SELECTION,
    });

    try {
      const renderCarousel = (legalActions: LegalAction[]) => (
        <GameContext.Provider value={createGameContextValue(state, legalActions, sendAction)}>
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <AnimationEmitterBridge />
                  <PixiTacticCarousel viewMode="ready" isActive={true} />
                </PixiTestBinder>
              </PixiAppProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );

      await act(async () => {
        harness.root.render(renderCarousel(round1Actions));
        await Promise.resolve();
      });

      await act(async () => {
        emitManaComplete?.();
        await Promise.resolve();
        await Promise.resolve();
      });

      const tacticContainer = overlayLayer.children.find(
        (child) => child.label === "tactic-carousel"
      ) as Container | undefined;
      expect(tacticContainer).toBeDefined();
      expect(tacticContainer!.children.length).toBeGreaterThanOrEqual(2);

      const getFirstCardClickPoint = () => {
        advanceTicker(app);
        const firstCard = tacticContainer!.children[0]!;
        return tacticContainer!.toGlobal({
          x: firstCard.position.x,
          y: firstCard.position.y - 40,
        });
      };

      // Click twice in round 1: only the first click should trigger selection.
      const pt1 = getFirstCardClickPoint();
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("click", { clientX: pt1.x, clientY: pt1.y, bubbles: true })
        );
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("click", { clientX: pt1.x, clientY: pt1.y, bubbles: true })
        );
      });

      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 1150));
      });
      expect(sendAction).toHaveBeenCalledTimes(1);
      expect(sendAction).toHaveBeenLastCalledWith(round1Actions[0]);

      // Advance to round 2 with a new availableTactics list; derived selectedTactic must clear.
      await act(async () => {
        harness.root.render(renderCarousel(round2Actions));
        await Promise.resolve();
        await Promise.resolve();
      });

      const pt2 = getFirstCardClickPoint();
      await act(async () => {
        harness.dom.document.dispatchEvent(
          new harness.dom.MouseEvent("click", { clientX: pt2.x, clientY: pt2.y, bubbles: true })
        );
      });

      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 850));
      });
      expect(sendAction).toHaveBeenCalledTimes(2);
      expect(sendAction).toHaveBeenLastCalledWith(round2Actions[0]);
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });
});

describe("PixiHexGrid site action list lifecycle", () => {
  it("closes the site action list when player moves or enters combat and does not reopen on return", async () => {
    const harness = createDomHarness();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
    const initSpy = spyOn(Application.prototype, "init").mockImplementation(async function (
      this: Application
    ) {
      const canvas = document.createElement("canvas");
      this.renderer = {
        canvas,
        screen: new Rectangle(0, 0, 1280, 800),
        on: noop,
        render: noop,
        destroy() {
          canvas.remove();
        },
      } as unknown as Application["renderer"];
      for (const plugin of Application._plugins) {
        plugin.init.call(this, { autoStart: false });
      }
    });

    const villageHex: ClientHexState = {
      coord: { q: 0, r: 0 },
      terrain: "plains",
      tileId: "tile_a",
      site: {
        siteType: SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
      },
      enemies: [],
      rampagingEnemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const siteLegalActions: LegalAction[] = ["BeginInteraction"];

    const renderGrid = (position: { q: number; r: number }, combat: ClientCombatState | null) => {
      const state = createMinimalState({
        players: [createMinimalPlayer({ position })],
        map: {
          hexes: { "0,0": villageHex },
          tiles: [],
          tileSlots: {},
        },
        combat,
      });

      return (
        <GameContext.Provider value={createGameContextValue(state, siteLegalActions)}>
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <CinematicProvider>
                <OverlayProvider>
                  <DebugDisplayProvider>
                    <PixiAppProvider>
                      <PixiHexGrid />
                    </PixiAppProvider>
                  </DebugDisplayProvider>
                </OverlayProvider>
              </CinematicProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
    };

    try {
      await act(async () => {
        harness.root.render(renderGrid({ q: 0, r: 0 }, null));
        await Promise.resolve();
      });

      const pressSpace = async () => {
        await act(async () => {
          harness.dom.window.dispatchEvent(
            new harness.dom.KeyboardEvent("keydown", { code: "Space", key: " ", bubbles: true })
          );
        });
      };

      expect(harness.host.querySelector(".site-action-list")).toBeNull();

      // Open site action list with Space at (0, 0).
      await pressSpace();
      expect(harness.host.querySelector(".site-action-list")).not.toBeNull();

      // Moving player to (1, 0) closes the site action list immediately.
      await act(async () => {
        harness.root.render(renderGrid({ q: 1, r: 0 }, null));
      });
      expect(harness.host.querySelector(".site-action-list")).toBeNull();

      // Returning to (0, 0) must NOT reopen the stale site action list.
      await act(async () => {
        harness.root.render(renderGrid({ q: 0, r: 0 }, null));
      });
      expect(harness.host.querySelector(".site-action-list")).toBeNull();

      // Reopen at (0, 0), then entering combat must close it immediately.
      await pressSpace();
      expect(harness.host.querySelector(".site-action-list")).not.toBeNull();

      const combatState = {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        enemies: [],
      } as unknown as ClientCombatState;
      await act(async () => {
        harness.root.render(renderGrid({ q: 0, r: 0 }, combatState));
      });
      expect(harness.host.querySelector(".site-action-list")).toBeNull();
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      initSpy.mockRestore();
      await harness.cleanup();
    }
  });
});

describe("PlayerHand unit click with updated playerUnits", () => {
  it("opens UnitAbilityMenu for the latest player.units entry when clicked", async () => {
    const harness = createDomHarness();
    const fetchSpy = stubAtlasFetch();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());

    const { app, overlayLayer } = createMockPixiApp();

    const makeState = (unitId: typeof UNIT_PEASANTS | typeof UNIT_UTEM_SWORDSMEN) =>
      createMinimalState({
        players: [
          createMinimalPlayer({
            units: [
              {
                instanceId: "unit_0",
                unitId,
                state: UNIT_STATE_READY,
                wounded: false,
              },
            ],
          }),
        ],
      });

    const unitActions: LegalAction[] = [
      { ActivateUnit: { unit_instance_id: "unit_0", ability_index: 0 } },
    ];

    const renderHand = (unitId: typeof UNIT_PEASANTS | typeof UNIT_UTEM_SWORDSMEN) => (
      <GameContext.Provider value={createGameContextValue(makeState(unitId), unitActions)}>
        <AnimationDispatcherProvider>
          <GameIntroProvider>
            <OverlayProvider>
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <CardMenuPositionProvider>
                    <CardInteractionProvider>
                      <PlayerHand />
                    </CardInteractionProvider>
                  </CardMenuPositionProvider>
                </PixiTestBinder>
              </PixiAppProvider>
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );

    try {
      await act(async () => {
        harness.root.render(renderHand(UNIT_PEASANTS));
        await Promise.resolve();
      });

      // Switch carousel pane to units with E (cards -> units).
      await act(async () => {
        harness.dom.window.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "e", code: "KeyE", bubbles: true })
        );
        await Promise.resolve();
        await Promise.resolve();
      });

      // Update player.units to a different unitId at index 0.
      await act(async () => {
        harness.root.render(renderHand(UNIT_UTEM_SWORDSMEN));
        await new Promise((resolve) => setTimeout(resolve, 10));
      });

      const unitCarousel = overlayLayer.children.find(
        (child) => child.label === "unit-carousel"
      ) as Container | undefined;
      expect(unitCarousel).toBeDefined();
      expect(unitCarousel!.visible).toBe(true);
      expect(unitCarousel!.children.length).toBeGreaterThanOrEqual(1);

      advanceTicker(app);
      const firstUnit = unitCarousel!.children.find(
        (child): child is Container =>
          child instanceof Container && child.children.some((grandchild) => grandchild instanceof Sprite)
      );
      expect(firstUnit).toBeDefined();
      const clickPoint = unitCarousel!.toGlobal({
        x: firstUnit!.position.x,
        y: firstUnit!.position.y - 40,
      });

      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.MouseEvent("click", {
            clientX: clickPoint.x,
            clientY: clickPoint.y,
            bubbles: true,
          })
        );
      });

      // UnitAbilityMenu should render for Utem Swordsmen (the updated unit), not Peasants.
      expect(harness.host.textContent).toContain("Utem Swordsmen");
      expect(harness.host.textContent).not.toContain("Peasants");
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });
});
