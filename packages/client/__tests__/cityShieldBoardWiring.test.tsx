import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Container, Text, Texture, type Application } from "pixi.js";
import { act, useEffect, useRef } from "react";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  TERRAIN_PLAINS,
  TIME_OF_DAY_DAY,
} from "@mage-knight/shared";
import type {
  ClientHexEnemy,
  ClientHexState,
  ClientMapState,
  ClientPlayer,
} from "../src/rust";
import { GameContext } from "../src/context/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider, usePixiApp } from "../src/contexts/PixiAppContext";
import { PixiHexGrid } from "../src/components/GameBoard/PixiHexGrid";
import { useGameBoardRenderer } from "../src/components/GameBoard/hooks/useGameBoardRenderer";
import { AnimationManager } from "../src/components/GameBoard/pixi/animations";
import { ParticleManager } from "../src/components/GameBoard/pixi/particles";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import { createInitialCameraState } from "../src/components/GameBoard/pixi/camera";
import type { WorldLayers } from "../src/components/GameBoard/pixi/types";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0 as PLAYER_0,
  TEST_PLAYER_1 as PLAYER_1,
} from "./helpers/clientStateFixtures";
import {
  createMockPixiApp,
  createPixiDomHarness,
  spyMockPixiApplicationInit,
} from "./helpers/pixiDomHarness";

const TILE_STARTING_A = "starting_a";
const TILE_COUNTRYSIDE_1 = "countryside_1";
const ORIGIN_HEX_KEY = "0,0";
const EXPLORED_HEX_KEY = "1,-3";
const TOKEN_GUARDSMEN = "guardsmen_1";
const ENEMY_COLOR_GRAY: ClientHexEnemy["color"] = "gray";
const noop = () => {};

function createCityMap(
  shieldTokens: readonly string[],
  options: {
    isConquered?: boolean;
    owner?: string | null;
    enemies?: readonly ClientHexEnemy[];
  } = {}
): ClientMapState {
  return {
    tiles: [
      {
        centerCoord: { q: 0, r: 0 },
        revealed: true,
        tileId: TILE_STARTING_A,
        rotation: 0,
      },
    ],
    hexes: {
      [ORIGIN_HEX_KEY]: createCityHexState({
        coord: { q: 0, r: 0 },
        tileId: TILE_STARTING_A,
        isConquered: options.isConquered,
        owner: options.owner,
        enemies: options.enemies,
        shieldTokens,
      }),
    },
    tileSlots: {},
  };
}

function readShieldInitials(layers: WorldLayers): string[] {
  const stack = layers.shields.children[0] as Container | undefined;
  if (!stack) return [];
  return stack.children.map((token) => {
    const label = (token as Container).getChildByLabel("shield-initial");
    return label instanceof Text ? label.text : "";
  });
}

async function flushAsyncRender(ms = 30): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });
}

interface RendererHarnessProps {
  readonly map: ClientMapState;
  readonly players: readonly ClientPlayer[];
  readonly app: Application;
  readonly world: Container;
  readonly layers: WorldLayers;
  readonly animationManager: AnimationManager | null;
  readonly particleManager: ParticleManager | null;
  readonly renderTick?: number;
  readonly onRevealingRef?: (ref: { current: Set<string> }) => void;
}

function RendererHarness({
  map,
  players,
  app,
  world,
  layers,
  animationManager,
  particleManager,
  onRevealingRef,
}: RendererHarnessProps) {
  const appRef = useRef<Application | null>(app);
  const worldRef = useRef<Container | null>(world);
  const layersRef = useRef<WorldLayers | null>(layers);
  const animationManagerRef = useRef<AnimationManager | null>(animationManager);
  const particleManagerRef = useRef<ParticleManager | null>(particleManager);
  const backgroundRef = useRef(null);
  const heroContainersRef = useRef<Map<string, Container>>(new Map());
  const cameraRef = useRef(createInitialCameraState());
  const hasCenteredOnHeroRef = useRef(false);
  const cameraReadyRef = useRef(false);
  const exploreTargetsRef = useRef([]);

  const { revealingHexKeysRef } = useGameBoardRenderer({
    isInitialized: true,
    map,
    players,
    timeOfDay: TIME_OF_DAY_DAY,
    myPlayerId: PLAYER_0,
    exploreTargets: exploreTargetsRef.current,
    appRef,
    layersRef,
    worldRef,
    animationManagerRef,
    particleManagerRef,
    backgroundRef,
    heroContainersRef,
    cameraRef,
    hasCenteredOnHeroRef,
    cameraReadyRef,
    centerAndApplyCamera: noop,
    emitAnimationEvent: noop,
    startIntro: noop,
    isInCinematic: false,
    playCinematic: noop,
  });

  useEffect(() => {
    onRevealingRef?.(revealingHexKeysRef);
  }, [onRevealingRef, revealingHexKeysRef]);

  return null;
}

function PixiAppCapture({ onApp }: { onApp: (app: Application | null) => void }) {
  const { app } = usePixiApp();
  useEffect(() => {
    onApp(app);
  }, [app, onApp]);
  return null;
}

const spyAssetsLoad = () =>
  spyOn(Assets, "load").mockImplementation((async () => Texture.WHITE) as typeof Assets.load);

describe("useGameBoardRenderer shield layer behavior", () => {
  it("re-renders shield tokens when player hero bindings change on an unchanged map and skips redundant redraws", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const loadSpy = spyAssetsLoad();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const cityMap = createCityMap([PLAYER_0, PLAYER_1, PLAYER_1], {
        isConquered: true,
        owner: PLAYER_1,
      });
      const initialPlayers = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
      ];

      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={cityMap}
            players={initialPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
            renderTick={0}
          />
        );
      });
      await flushAsyncRender();

      expect(layers.shields.children).toHaveLength(1);
      expect(readShieldInitials(layers)).toEqual(["A", "T", "T"]);
      const initialStack = layers.shields.children[0]!;
      expect(
        (initialStack.children[1] as Container).children.some(
          (c) => c.label === "shield-leader-marker"
        )
      ).toBe(true);

      // Re-rendering with the exact same map and players must keep the committed shield stack.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={cityMap}
            players={initialPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
            renderTick={1}
          />
        );
      });
      await flushAsyncRender();
      expect(layers.shields.children[0]).toBe(initialStack);

      // Swapping player hero bindings while keeping the EXACT same map object must redraw shields.
      const swappedPlayers = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_TOVAK }),
        createMinimalPlayer({ id: PLAYER_1, hero: HERO_ARYTHEA }),
      ];
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={cityMap}
            players={swappedPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
            renderTick={2}
          />
        );
      });
      await flushAsyncRender();

      expect(layers.shields.children).toHaveLength(1);
      expect(layers.shields.children[0]).not.toBe(initialStack);
      expect(readShieldInitials(layers)).toEqual(["T", "A", "A"]);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("draws both tiles and updated shields when an intro fade is cancelled by a shield-only frame update", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const loadSpy = spyAssetsLoad();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const particleManager = new ParticleManager();
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
      ];

      // Frame 1 starts the intro fade (board-fade-in) before tiles or shields are drawn.
      const frame1Map = createCityMap([PLAYER_0], { isConquered: false, owner: null });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame1Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender();

      // Intro fade has not completed yet, so neither tiles nor shields have rendered.
      expect(layers.tiles.children).toHaveLength(0);
      expect(layers.shields.children).toHaveLength(0);

      // Frame 2 arrives during the fade with identical tiles and an updated shield stack.
      const frame2Map = createCityMap([PLAYER_0, PLAYER_1], {
        isConquered: true,
        owner: PLAYER_0,
      });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame2Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender();

      // Cancelled intro must NOT have committed tile or shield signatures prematurely:
      // the follow-up pass must draw BOTH the tile layer AND the new shield stack.
      expect(layers.tiles.children.length).toBeGreaterThan(0);
      expect(layers.shields.children).toHaveLength(1);
      const stack = layers.shields.children[0] as Container;
      expect(stack.children.map((c) => c.label)).toEqual([
        `shield-token-0-${PLAYER_0}`,
        `shield-token-1-${PLAYER_1}`,
      ]);
      expect(readShieldInitials(layers)).toEqual(["A", "T"]);

      // A subsequent render with unchanged map & players reuses the committed shield stack.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame2Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
            renderTick={3}
          />
        );
      });
      await flushAsyncRender();
      expect(layers.shields.children[0]).toBe(stack);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("prevents a cancelled intro enemy texture load from appending duplicate enemy sprites", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    let resolveStaleEnemyFace: ((texture: Texture) => void) | null = null;
    let faceLoadCount = 0;
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes("guardsmen")) {
        faceLoadCount += 1;
        if (faceLoadCount === 1) {
          return await new Promise<Texture>((resolve) => {
            resolveStaleEnemyFace = resolve;
          });
        }
      }
      return Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (id === "board-fade-in") {
            opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
      ];
      const revealedEnemy: ClientHexEnemy = {
        tokenId: TOKEN_GUARDSMEN,
        color: ENEMY_COLOR_GRAY,
        isRevealed: true,
      };

      // Frame 1 starts intro; board-fade-in completes immediately and PAUSE_BEFORE_INTRO (450ms)
      // advances intro into renderEnemies, where the revealed face load stays pending.
      const frame1Map = createCityMap([PLAYER_0], {
        isConquered: false,
        owner: null,
        enemies: [revealedEnemy],
      });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame1Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender(550);

      expect(faceLoadCount).toBe(1);
      expect(resolveStaleEnemyFace).not.toBeNull();
      expect(layers.enemies.children).toHaveLength(0);

      // Interrupt the intro with a shield-only frame while the intro enemy face load is still pending.
      const frame2Map = createCityMap([PLAYER_0, PLAYER_1], {
        isConquered: false,
        owner: null,
        enemies: [revealedEnemy],
      });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame2Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender();

      // Steady-state pass drew the enemy once and updated shields.
      expect(faceLoadCount).toBe(2);
      expect(layers.enemies.children).toHaveLength(1);
      expect(layers.shields.children).toHaveLength(1);

      // Now resolve the stale cancelled intro's pending texture load.
      await act(async () => {
        resolveStaleEnemyFace?.(Texture.WHITE);
        await new Promise((resolve) => setTimeout(resolve, 30));
      });

      // The cancelled intro renderEnemies call must bail out and not append a second enemy sprite.
      expect(layers.enemies.children).toHaveLength(1);
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("retries deferred exploration enemies and releases revealing-hex exclusions when interrupted by a shield-only update", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    let resolveStaleEnemyFace: ((texture: Texture) => void) | null = null;
    let faceLoadCount = 0;
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes("guardsmen")) {
        faceLoadCount += 1;
        if (faceLoadCount === 1) {
          return await new Promise<Texture>((resolve) => {
            resolveStaleEnemyFace = resolve;
          });
        }
      }
      return Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (id === "board-fade-in" || id.startsWith("tile-reveal-")) {
            opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
      ];

      const revealingHolder: { ref: { current: Set<string> } | null } = { ref: null };

      // Frame 1 completes initial intro so Frame 2 triggers exploration reveal.
      const frame1Map = createCityMap([PLAYER_0], { isConquered: false, owner: null });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame1Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
            onRevealingRef={(ref) => {
              revealingHolder.ref = ref;
            }}
          />
        );
      });
      await flushAsyncRender(550);
      expect(layers.tiles.children.length).toBeGreaterThan(0);

      // Frame 2 explores a new tile with a revealed enemy; onRevealComplete starts deferred
      // renderEnemies, which suspends on the first guardsmen face texture load.
      const exploredHex: ClientHexState = {
        coord: { q: 1, r: -3 },
        terrain: TERRAIN_PLAINS,
        tileId: TILE_COUNTRYSIDE_1,
        site: null,
        rampagingEnemies: [],
        enemies: [
          {
            tokenId: TOKEN_GUARDSMEN,
            color: ENEMY_COLOR_GRAY,
            isRevealed: true,
          },
        ],
        shieldTokens: [],
      };
      const frame2Map: ClientMapState = {
        ...frame1Map,
        tiles: [
          ...frame1Map.tiles,
          {
            centerCoord: { q: 1, r: -3 },
            revealed: true,
            tileId: TILE_COUNTRYSIDE_1,
            rotation: 0,
          },
        ],
        hexes: {
          ...frame1Map.hexes,
          [EXPLORED_HEX_KEY]: exploredHex,
        },
      };

      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame2Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
            onRevealingRef={(ref) => {
              revealingHolder.ref = ref;
            }}
          />
        );
      });
      await flushAsyncRender(150);

      expect(faceLoadCount).toBe(1);
      expect(resolveStaleEnemyFace).not.toBeNull();
      expect(layers.enemies.children).toHaveLength(0);
      expect(revealingHolder.ref?.current.has(EXPLORED_HEX_KEY)).toBe(true);

      // Frame 3 changes ONLY shieldTokens while deferred exploration renderEnemies is pending.
      const frame3Map: ClientMapState = {
        ...frame2Map,
        hexes: {
          ...frame2Map.hexes,
          [ORIGIN_HEX_KEY]: createCityHexState({
            coord: { q: 0, r: 0 },
            tileId: TILE_STARTING_A,
            isConquered: false,
            owner: null,
            shieldTokens: [PLAYER_0, PLAYER_1],
          }),
        },
      };

      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frame3Map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
            onRevealingRef={(ref) => {
              revealingHolder.ref = ref;
            }}
          />
        );
      });
      await flushAsyncRender();

      // Replacement pass must retry deferred enemy draw, release revealing-hex exclusions, and update shields.
      expect(faceLoadCount).toBe(2);
      expect(layers.enemies.children).toHaveLength(1);
      expect(revealingHolder.ref?.current.size).toBe(0);
      expect(readShieldInitials(layers)).toEqual(["A", "T"]);

      // Resolving the stale cancelled exploration face load must not append a second enemy sprite.
      await act(async () => {
        resolveStaleEnemyFace?.(Texture.WHITE);
        await new Promise((resolve) => setTimeout(resolve, 30));
      });
      expect(layers.enemies.children).toHaveLength(1);

      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });
});

describe("PixiHexGrid HexTooltip player prop wiring", () => {
  it("passes state.players to HexTooltip so hovered conquered cities resolve hero names", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const initSpy = spyMockPixiApplicationInit(800, 600);
    const loadSpy = spyAssetsLoad();

    try {
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: PLAYER_1, hero: HERO_TOVAK }),
      ];
      const map = createCityMap([PLAYER_0, PLAYER_1, PLAYER_1], {
        isConquered: true,
        owner: PLAYER_1,
      });
      const state = createMinimalState({ players, map });
      const ctx = createMockGameContext(state, []);

      let capturedApp: Application | null = null;
      await act(async () => {
        harness.root.render(
          <GameContext.Provider value={ctx}>
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <CinematicProvider>
                  <OverlayProvider>
                    <DebugDisplayProvider>
                      <PixiAppProvider>
                        <PixiAppCapture onApp={(app) => { capturedApp = app; }} />
                        <PixiHexGrid />
                      </PixiAppProvider>
                    </DebugDisplayProvider>
                  </OverlayProvider>
                </CinematicProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>
        );
      });
      await flushAsyncRender(50);

      expect(capturedApp).not.toBeNull();
      const hexOverlays = capturedApp!.stage.getChildByLabel("hexOverlays", true);
      expect(hexOverlays).not.toBeNull();
      expect(hexOverlays!.children.length).toBeGreaterThan(0);

      // Hover the city hex overlay and wait for HexTooltip's hover delay (650ms).
      await act(async () => {
        hexOverlays!.children[0]!.emit("pointerenter", {} as never);
      });
      await flushAsyncRender(720);

      const shieldsSection = harness.dom.document.querySelector(
        '[data-testid="site-tooltip-shields"]'
      );
      expect(shieldsSection).not.toBeNull();

      const leaderRow = shieldsSection!.querySelector(`[data-player-id="${PLAYER_1}"]`);
      expect(leaderRow).not.toBeNull();
      expect(leaderRow!.textContent).toContain("Tovak");
      expect(leaderRow!.textContent).not.toContain(PLAYER_1);
      expect(leaderRow!.querySelector('[data-role="leader"]')?.textContent).toBe("Leader");

      const participantRow = shieldsSection!.querySelector(`[data-player-id="${PLAYER_0}"]`);
      expect(participantRow).not.toBeNull();
      expect(participantRow!.textContent).toContain("Arythea");
      expect(participantRow!.textContent).not.toContain(PLAYER_0);
      expect(participantRow!.querySelector('[data-role="participant"]')?.textContent).toBe(
        "Participant"
      );
    } finally {
      try {
        await harness.cleanup();
      } finally {
        initSpy.mockRestore();
        loadSpy.mockRestore();
      }
    }
  });
});
