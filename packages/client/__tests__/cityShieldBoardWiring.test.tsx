import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Container, Sprite, Text, Texture, type Application } from "pixi.js";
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
  ClientRuinsToken,
} from "../src/rust";
import {
  getEnemyImageUrl,
  getEnemyTokenBackUrl,
  getRuinsTokenFaceUrl,
} from "../src/assets/assetPaths";
import { preloadIntroAssets } from "../src/components/GameBoard/pixi/preloadIntroAssets";
import { GameContext } from "../src/contexts/GameContext";
import {
  AnimationDispatcherProvider,
  useAnimationDispatcher,
  type AnimationEvent,
} from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider, type CinematicSequence } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider, useGameIntro, type IntroPhase } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { PixiHexGrid } from "../src/components/GameBoard/PixiHexGrid";
import { useGameBoardRenderer } from "../src/components/GameBoard/hooks/useGameBoardRenderer";
import {
  AnimationManager,
  ENEMY_FLIP_DURATION_MS,
  INTRO_PHASE_GAP_MS,
  animateFlip,
} from "../src/components/GameBoard/pixi/animations";
import {
  CircleShadow,
  HEX_OUTLINE_DURATION_MS,
  ParticleManager,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
} from "../src/components/GameBoard/pixi/particles";
import { hexToPixel } from "../src/components/GameBoard/pixi/hexMath";
import {
  TOKEN_BOUNCE_DURATION,
  TOKEN_DROP_DURATION,
  renderEnemies,
  renderRuinsTokens,
} from "../src/components/GameBoard/pixi/rendering";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import { createInitialCameraState } from "../src/components/GameBoard/pixi/camera";
import { ENEMY_TOKEN_SIZE, type WorldLayers } from "../src/components/GameBoard/pixi/types";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0 as PLAYER_0,
  TEST_PLAYER_1 as PLAYER_1,
  TEST_RUINS_TOKEN_ALTAR_BLUE,
  TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN,
} from "./helpers/clientStateFixtures";
import {
  PixiAppCapture,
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
    ruinsToken?: ClientRuinsToken | null;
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
        ruinsToken: options.ruinsToken,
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
  readonly isInCinematic?: boolean;
  readonly playCinematic?: (sequence: CinematicSequence) => void;
  readonly onEmitAnimationEvent?: (event: AnimationEvent) => void;
  readonly onStartIntro?: (tileCount: number, enemyCount: number) => void;
  readonly onRevealingRef?: (ref: { current: Set<string> }) => void;
  readonly onResetRenderer?: (reset: () => void) => void;
}

function RendererHarness({
  map,
  players,
  app,
  world,
  layers,
  animationManager,
  particleManager,
  isInCinematic = false,
  playCinematic = noop,
  onEmitAnimationEvent = noop,
  onStartIntro = noop,
  onRevealingRef,
  onResetRenderer,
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

  const { revealingHexKeysRef, resetRenderer } = useGameBoardRenderer({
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
    emitAnimationEvent: onEmitAnimationEvent,
    startIntro: onStartIntro,
    isInCinematic,
    playCinematic,
  });

  useEffect(() => {
    onRevealingRef?.(revealingHexKeysRef);
  }, [onRevealingRef, revealingHexKeysRef]);

  useEffect(() => {
    onResetRenderer?.(resetRenderer);
  }, [onResetRenderer, resetRenderer]);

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
      let completeTileDrop: (() => void) | null = null;
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-bounce-") ||
            id.startsWith("ruins-drop-") ||
            id.startsWith("ruins-bounce-")
          ) {
            opts.onComplete?.();
          } else if (id.startsWith("tile-drop-")) {
            completeTileDrop = () => opts.onComplete?.();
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
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-reveal-") ||
            id.startsWith("tile-bounce-")
          ) {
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
        ruinsToken: null,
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

function createUrlKeyedTextureSpy() {
  const texturesByUrl = new Map<string, Texture>();
  const getTexture = (url: string): Texture => {
    let tex = texturesByUrl.get(url);
    if (!tex) {
      tex = new Texture();
      texturesByUrl.set(url, tex);
    }
    return tex;
  };
  const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
    return typeof url === "string" ? getTexture(url) : Texture.WHITE;
  }) as typeof Assets.load);
  return { loadSpy, getTexture };
}

function getTokenSpriteTexture(layers: WorldLayers, label: string): Texture | null {
  const container = layers.enemies.children.find((child) => child.label === label) as
    | Container
    | undefined;
  const sprite = container?.children[1] as Sprite | undefined;
  return sprite?.texture ?? null;
}

describe("useGameBoardRenderer Ancient Ruins token behavior", () => {
  it("preloads ruins back and revealed face textures only when ruins tokens are present", async () => {
    const loadedUrls: string[] = [];
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      if (typeof url === "string") {
        loadedUrls.push(url);
      }
      return Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      await preloadIntroAssets(createCityMap([]), players);
      expect(loadedUrls).not.toContain(getEnemyTokenBackUrl("yellow"));

      loadedUrls.length = 0;
      const ruinsMap: ClientMapState = {
        ...createCityMap([], { ruinsToken: { isRevealed: false, tokenId: null } }),
        hexes: {
          [ORIGIN_HEX_KEY]: createCityHexState({
            coord: { q: 0, r: 0 },
            tileId: TILE_STARTING_A,
            ruinsToken: { isRevealed: false, tokenId: null },
          }),
          "1,0": createCityHexState({
            coord: { q: 1, r: 0 },
            tileId: TILE_STARTING_A,
            ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
          }),
        },
      };
      await preloadIntroAssets(ruinsMap, players);
      expect(loadedUrls).toContain(getEnemyTokenBackUrl("yellow"));
      expect(loadedUrls).toContain(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE));
    } finally {
      loadSpy.mockRestore();
    }
  });

  it("renders face-down night ruins, preserves ruins across enemy-only redraws, coordinates simultaneous enemy+ruins flips, and removes token on conquest", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const pendingFlips = new Map<string, () => void>();
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (id === "board-fade-in" || id.startsWith("tile-bounce-")) {
            opts.onComplete?.();
            return;
          }
          if (id.includes("-flip-")) {
            pendingFlips.set(id, () => opts.onComplete?.());
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      const makeRuinsMap = (
        ruinsToken: ClientRuinsToken | null,
        enemies: readonly ClientHexEnemy[]
      ): ClientMapState => ({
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
            ruinsToken,
          }),
          "1,0": createCityHexState({
            coord: { q: 1, r: 0 },
            tileId: TILE_STARTING_A,
            enemies,
          }),
        },
        tileSlots: {},
      });

      // Frame 1: Night placement with unrevealed ruins token (intro completes).
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={makeRuinsMap({ isRevealed: false, tokenId: null }, [])}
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

      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );

      // Frame 2: Enemy-only change on another hex only replaces enemy-* children,
      // leaving the ruins-* token intact without needing to redraw ruins.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={makeRuinsMap(
              { isRevealed: false, tokenId: null },
              [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }]
            )}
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

      expect(getTokenSpriteTexture(layers, "enemy-1,0-0")).toBe(
        getTexture(getEnemyTokenBackUrl("grey"))
      );
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );

      // Frame 3: Dawn reveals BOTH the enemy and the ruins token simultaneously.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={makeRuinsMap(
              { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
              [{ color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN }]
            )}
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

      // Before the flip timer fires, both tokens stay face-down so the flip swaps textures at midpoint.
      expect(getTokenSpriteTexture(layers, "enemy-1,0-0")).toBe(
        getTexture(getEnemyTokenBackUrl("grey"))
      );
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );

      // Wait past FLIP_DELAY_AFTER_MOVE (HERO_MOVE_DURATION_MS + 100) + flip jitter.
      await flushAsyncRender(500);
      expect(pendingFlips.has("enemy-flip-0-out")).toBe(true);
      expect(pendingFlips.has("ruins-flip-0-out")).toBe(true);

      // Frame 4 (conquest removes ruins) arrives MID-FLIP and must be deferred until BOTH groups finish.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={makeRuinsMap(
              null,
              [{ color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN }]
            )}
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

      // Finish enemy flip first: ruins flip is still active, so conquest must NOT wipe ruins yet.
      await act(async () => {
        pendingFlips.get("enemy-flip-0-out")?.();
        pendingFlips.get("enemy-flip-0-in")?.();
      });
      await flushAsyncRender();
      expect(getTokenSpriteTexture(layers, "enemy-1,0-0")).toBe(
        getTexture(getEnemyImageUrl("guardsmen"))
      );
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );

      // Midpoint of ruins flip swaps the sprite texture to the revealed altar face.
      await act(async () => {
        pendingFlips.get("ruins-flip-0-out")?.();
      });
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );

      // Completing the ruins flip releases the unified latch and flushes deferred Frame 4 (conquest).
      await act(async () => {
        pendingFlips.get("ruins-flip-0-in")?.();
      });
      await flushAsyncRender();

      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBeNull();
      expect(getTokenSpriteTexture(layers, "enemy-1,0-0")).toBe(
        getTexture(getEnemyImageUrl("guardsmen"))
      );

      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("drop-animates only newly explored ruins tokens via onlyAnimateHexKeys while leaving existing ruins static", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const animatedTargets: Array<{ id: string; label: string }> = [];
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, target, opts) => {
          animatedTargets.push({ id, label: (target as Container).label ?? "" });
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-reveal-") ||
            id.startsWith("tile-bounce-")
          ) {
            opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      // Frame 1: Initial map already has a revealed ruins token at ORIGIN_HEX_KEY.
      const frame1Map = createCityMap([], {
        ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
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
      animatedTargets.length = 0;

      // Frame 2: Explore countryside_1 with a new ruins token at EXPLORED_HEX_KEY.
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
          [EXPLORED_HEX_KEY]: createCityHexState({
            coord: { q: 1, r: -3 },
            tileId: TILE_COUNTRYSIDE_1,
            ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
          }),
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
          />
        );
      });
      await flushAsyncRender(250);

      const existingRuins = layers.enemies.children.find(
        (child) => child.label === `ruins-${ORIGIN_HEX_KEY}`
      ) as Container | undefined;
      const exploredRuins = layers.enemies.children.find(
        (child) => child.label === `ruins-${EXPLORED_HEX_KEY}`
      ) as Container | undefined;

      expect(existingRuins).toBeDefined();
      expect(exploredRuins).toBeDefined();
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
      expect(getTokenSpriteTexture(layers, `ruins-${EXPLORED_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN))
      );

      // Existing ruins stayed static (never hidden or drop-animated); only the newly explored ruins dropped.
      expect(existingRuins!.alpha).toBe(1);
      expect(existingRuins!.scale.x).toBe(1);
      expect(
        animatedTargets.some(
          (entry) => entry.id.startsWith("ruins-drop-") && entry.label === `ruins-${ORIGIN_HEX_KEY}`
        )
      ).toBe(false);
      expect(
        animatedTargets.some(
          (entry) =>
            entry.id.startsWith("ruins-drop-") && entry.label === `ruins-${EXPLORED_HEX_KEY}`
        )
      ).toBe(true);

      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("prevents a cancelled intro ruins texture load from appending duplicate ruins sprites and resets flip tracking on resetRenderer", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    let resolveStaleRuinsFace: ((texture: Texture) => void) | null = null;
    let faceLoadCount = 0;
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)) {
        faceLoadCount += 1;
        // Call 1 is preloadIntroAssets; Call 2 is renderRuinsTokens inside the intro callback.
        if (faceLoadCount === 2) {
          return await new Promise<Texture>((resolve) => {
            resolveStaleRuinsFace = resolve;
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
      const startedAnimations: string[] = [];
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          startedAnimations.push(id);
          if (id === "board-fade-in") {
            opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      let resetRendererFn: (() => void) | null = null;
      let latestIntroState: { phase: IntroPhase; shouldRevealUI: boolean } = {
        phase: "idle",
        shouldRevealUI: false,
      };
      let dispatchAnimationEvent: ((event: AnimationEvent) => void) | null = null;

      function IntroWiredHarness({ map }: { readonly map: ClientMapState }) {
        const { phase, shouldRevealUI, startIntro } = useGameIntro();
        const { emit } = useAnimationDispatcher();
        latestIntroState = { phase, shouldRevealUI };
        dispatchAnimationEvent = emit;
        return (
          <RendererHarness
            map={map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
            onEmitAnimationEvent={emit}
            onStartIntro={startIntro}
            onResetRenderer={(reset) => {
              resetRendererFn = reset;
            }}
          />
        );
      }

      const revealedRuins: ClientRuinsToken = {
        isRevealed: true,
        tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN,
      };

      // Frame 1: intro suspends inside renderRuinsTokens after empty renderEnemies schedules its timer.
      await act(async () => {
        harness.root.render(
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <IntroWiredHarness map={createCityMap([PLAYER_0], { ruinsToken: revealedRuins })} />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      });
      await flushAsyncRender(550);

      expect(resolveStaleRuinsFace).not.toBeNull();
      expect(
        layers.enemies.children.filter((child) => child.label === `ruins-${ORIGIN_HEX_KEY}`)
      ).toHaveLength(0);

      // Frame 2: shield-only update interrupts intro while ruins load stays pending, advances real
      // GameIntroProvider past hero to mana-source, and completes steady-state ruins draw.
      await act(async () => {
        harness.root.render(
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <IntroWiredHarness
                map={createCityMap([PLAYER_0, PLAYER_1], { ruinsToken: revealedRuins })}
              />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      });
      await flushAsyncRender();

      expect(latestIntroState.phase).toBe("mana-source");
      await act(async () => {
        dispatchAnimationEvent?.("mana-source-complete");
      });
      expect(latestIntroState.phase).toBe("tactics");
      expect(latestIntroState.shouldRevealUI).toBe(true);

      // Advance past the cancelled intro's tile and empty-enemy timers while stale ruins load is still pending:
      // stale timers must NOT emit tiles-complete/enemies-complete and regress phase back to hero/enemies.
      const waitPastCancelledIntroTimersMs =
        HEX_OUTLINE_DURATION_MS +
        TILE_RISE_DURATION_MS +
        TILE_SLAM_DURATION_MS +
        200 +
        INTRO_PHASE_GAP_MS +
        150;
      await flushAsyncRender(waitPastCancelledIntroTimersMs);
      expect(latestIntroState.phase).toBe("tactics");
      expect(latestIntroState.shouldRevealUI).toBe(true);

      expect(
        layers.enemies.children.filter((child) => child.label === `ruins-${ORIGIN_HEX_KEY}`)
      ).toHaveLength(1);

      // Resolving the stale cancelled intro texture load must not append a second ruins sprite.
      await act(async () => {
        resolveStaleRuinsFace?.(Texture.WHITE);
        await new Promise((resolve) => setTimeout(resolve, 30));
      });
      expect(
        layers.enemies.children.filter((child) => child.label === `ruins-${ORIGIN_HEX_KEY}`)
      ).toHaveLength(1);
      expect(latestIntroState.phase).toBe("tactics");
      expect(latestIntroState.shouldRevealUI).toBe(true);

      // Calling resetRenderer() clears revealedRuinsHexKeysRef so re-rendering the SAME revealed
      // ruins token directly (without any intermediate unrevealed frame) triggers a flip again.
      expect(resetRendererFn).not.toBeNull();
      await act(async () => {
        resetRendererFn!();
      });
      startedAnimations.length = 0;

      await act(async () => {
        harness.root.render(
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <IntroWiredHarness map={createCityMap([PLAYER_0], { ruinsToken: revealedRuins })} />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        );
      });
      await flushAsyncRender(500);

      expect(startedAnimations).toContain("ruins-flip-0-out");
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("continues rendering board layers when ruins face preload fails", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const warnSpy = spyOn(console, "warn").mockImplementation(noop);
    const errorSpy = spyOn(console, "error").mockImplementation(noop);
    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ALTAR_BLUE)) {
        throw new Error("simulated ruins face 404");
      }
      return Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      const map = createCityMap([PLAYER_0], {
        ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
        enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
      });

      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();

      // Failing ruins face preload must NOT abort tiles, enemies, or shields.
      expect(layers.tiles.children.length).toBeGreaterThan(0);
      expect(layers.enemies.children.some((c) => c.label === `enemy-${ORIGIN_HEX_KEY}-0`)).toBe(
        true
      );
      expect(layers.shields.children).toHaveLength(1);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        warnSpy.mockRestore();
        errorSpy.mockRestore();
      }
    }
  });

  it("keeps scheduled intro enemy drops alive when a ruins-only update arrives before drops fire", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const loadSpy = spyAssetsLoad();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const startedAnimations: string[] = [];
      let completeTileDrop: (() => void) | null = null;
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, target, opts) => {
          startedAnimations.push(id);
          if (id === "board-fade-in" || id.startsWith("tile-bounce-")) {
            opts.onComplete?.();
            return;
          }
          if (id.startsWith("tile-drop-")) {
            completeTileDrop = () => opts.onComplete?.();
            return;
          }
          if (id.startsWith("enemy-drop-")) {
            target.alpha = opts.endAlpha ?? 1;
            target.scale.set(1);
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      const makeMap = (ruinsToken: ClientRuinsToken | null): ClientMapState => ({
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
            enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
          }),
          "1,0": createCityHexState({
            coord: { q: 1, r: 0 },
            tileId: TILE_STARTING_A,
            ruinsToken,
          }),
        },
        tileSlots: {},
      });

      // Frame 1: intro finishes committing enemy containers (at alpha=0) and schedules delayed drops.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={makeMap({ isRevealed: false, tokenId: null })}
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

      const enemyContainer = layers.enemies.children.find(
        (c) => c.label === `enemy-${ORIGIN_HEX_KEY}-0`
      ) as Container | undefined;
      expect(enemyContainer).toBeDefined();
      expect(startedAnimations).not.toContain("enemy-drop-0");

      // Frame 2: ruins-only update arrives BEFORE enemy drop timer fires, triggering effect cleanup.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={makeMap(null)}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });

      // Complete the tile drop AFTER the ruins-only update triggered effect cleanup:
      // the causally chained intro enemy drop must STILL fire.
      expect(completeTileDrop).not.toBeNull();
      await act(async () => {
        completeTileDrop?.();
      });
      await flushAsyncRender(320);
      expect(startedAnimations).toContain("enemy-drop-0");
      expect(enemyContainer!.alpha).toBe(1);
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("prunes cancelled reveal flip targets on undo so an unrevealed ruins token never flips face-up", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let suspendRuinsFace = false;
    let resolveSuspendedFace: ((tex: Texture) => void) | null = null;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (
        suspendRuinsFace &&
        typeof url === "string" &&
        url.includes(TEST_RUINS_TOKEN_ALTAR_BLUE)
      ) {
        suspendRuinsFace = false;
        return await new Promise<Texture>((resolve) => {
          resolveSuspendedFace = resolve;
        });
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const startedAnimations: string[] = [];
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          startedAnimations.push(id);
          if (id === "board-fade-in") {
            opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      // Frame 1: intro completes with unrevealed ruins at ORIGIN_HEX_KEY.
      const unrevealedMap = createCityMap([PLAYER_0], {
        ruinsToken: { isRevealed: false, tokenId: null },
      });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={unrevealedMap}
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
      startedAnimations.length = 0;

      // Frame 2: ruins reveals, suspending inside preloadIntroAssets before startPendingFlips runs.
      suspendRuinsFace = true;
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
            })}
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
      expect(resolveSuspendedFace).not.toBeNull();

      // Frame 3: Undo reverts ruins back to unrevealed before Frame 2 finishes.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={unrevealedMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      resolveSuspendedFace!(getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE)));
      await flushAsyncRender();

      // Frame 4: unrelated enemy update triggers a render pass while ruins is still unrevealed.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              ruinsToken: { isRevealed: false, tokenId: null },
              enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
            })}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender(500);

      // No stale ruins flip may fire on the unrevealed ruins token.
      expect(startedAnimations.some((id) => id.startsWith("ruins-flip-"))).toBe(false);
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("cleans up CircleShadow and completes animateFlip when a token container is destroyed mid-tween", async () => {
    const loadSpy = spyAssetsLoad();

    try {
      const { layers } = createWorldLayers();
      const animationManager = new AnimationManager();
      const particleManager = new ParticleManager();
      const tick = (deltaMs: number) =>
        (animationManager as unknown as { update: (ms: number) => void }).update(deltaMs);

      const hexes: Record<string, ClientHexState> = {
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord: { q: 0, r: 0 },
          tileId: TILE_STARTING_A,
          ruinsToken: { isRevealed: false, tokenId: null },
        }),
      };

      // 1. Start a ruins drop tween, then destroy the container mid-drop: CircleShadow must be cleaned up.
      await renderRuinsTokens(layers, hexes, animationManager, particleManager, true, 0);
      await new Promise((resolve) => setTimeout(resolve, 100));
      expect(layers.particles.children.length).toBeGreaterThan(0);

      const droppingContainer = layers.enemies.children.find(
        (c) => c.label === `ruins-${ORIGIN_HEX_KEY}`
      ) as Container;
      expect(droppingContainer).toBeDefined();
      droppingContainer.destroy({ children: true });
      tick(16);
      expect(layers.particles.children).toHaveLength(0);

      // 2. Start animateFlip, then destroy the container mid-flip: onComplete must still fire once.
      const flipContainer = new Container();
      layers.enemies.addChild(flipContainer);
      let flipCompletions = 0;
      animateFlip(animationManager, "ruins-flip-destroy-test", flipContainer, {
        duration: 200,
        onComplete: () => {
          flipCompletions += 1;
        },
      });
      flipContainer.destroy({ children: true });
      tick(16);
      expect(flipCompletions).toBe(1);
    } finally {
      loadSpy.mockRestore();
    }
  });

  it("destroys only owned children per renderer, makes CircleShadow.destroy idempotent, and invokes AnimationManager onCancel on replacement and cancelAll", async () => {
    const loadSpy = spyAssetsLoad();

    try {
      const { layers } = createWorldLayers();
      const populatedHexes: Record<string, ClientHexState> = {
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord: { q: 0, r: 0 },
          tileId: TILE_STARTING_A,
          enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
          ruinsToken: { isRevealed: false, tokenId: null },
        }),
      };

      await renderEnemies(layers, populatedHexes, null, null, false);
      await renderRuinsTokens(layers, populatedHexes, null, null, false);

      const oldEnemy = layers.enemies.children.find(
        (c) => c.label === `enemy-${ORIGIN_HEX_KEY}-0`
      ) as Container | undefined;
      const oldRuins = layers.enemies.children.find(
        (c) => c.label === `ruins-${ORIGIN_HEX_KEY}`
      ) as Container | undefined;
      expect(oldEnemy).toBeDefined();
      expect(oldRuins).toBeDefined();
      const oldEnemySprite = oldEnemy!.children[1] as Sprite | undefined;
      const oldRuinsSprite = oldRuins!.children[1] as Sprite | undefined;
      expect(oldEnemySprite).toBeDefined();
      expect(oldRuinsSprite).toBeDefined();

      // Re-rendering enemies destroys only enemy-* children and leaves ruins-* untouched.
      await renderEnemies(layers, {}, null, null, false);
      expect(oldEnemy!.destroyed).toBe(true);
      expect(oldEnemySprite!.destroyed).toBe(true);
      expect(oldRuins!.destroyed).toBe(false);
      expect(layers.enemies.children).toEqual([oldRuins!]);

      // Re-rendering ruins destroys ruins-* children and their nested sprites.
      await renderRuinsTokens(layers, {}, null, null, false);
      expect(oldRuins!.destroyed).toBe(true);
      expect(oldRuinsSprite!.destroyed).toBe(true);
      expect(layers.enemies.children).toHaveLength(0);

      // CircleShadow.destroy() must safely tolerate duplicate calls (e.g. onCancel + onComplete).
      const shadow = new CircleShadow(layers.particles, { x: 0, y: 0 }, 24);
      expect(layers.particles.children).toHaveLength(1);
      shadow.destroy();
      expect(() => shadow.destroy()).not.toThrow();
      expect(layers.particles.children).toHaveLength(0);

      // AnimationManager must invoke onCancel on same-id replacement and cancelAll.
      const animManager = new AnimationManager();
      const target = new Container();
      let replacedCancels = 0;
      let cancelAllCancels = 0;
      animManager.animate("slot-a", target, {
        endAlpha: 0,
        duration: 200,
        onCancel: () => {
          replacedCancels += 1;
        },
      });
      animManager.animate("slot-a", target, {
        endAlpha: 1,
        duration: 200,
        onCancel: () => {
          cancelAllCancels += 1;
        },
      });
      expect(replacedCancels).toBe(1);
      expect(cancelAllCancels).toBe(0);
      animManager.cancelAll();
      expect(cancelAllCancels).toBe(1);
    } finally {
      loadSpy.mockRestore();
    }
  });

  it("preserves the previous frame's ruins token when renderRuinsTokens is cancelled mid-load on scrub-back", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let greenBrownRequests = 0;
    let resolveGreenBrown: ((tex: Texture) => void) | null = null;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)) {
        greenBrownRequests += 1;
        // Call 1 is preloadIntroAssets (let it settle); Call 2 is renderRuinsTokens (suspend it).
        if (greenBrownRequests === 2) {
          return await new Promise<Texture>((resolve) => {
            resolveGreenBrown = resolve;
          });
        }
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      const frameAMap = createCityMap([PLAYER_0], {
        ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
      });
      const frameBMap = createCityMap([PLAYER_0], {
        ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
      });

      // Frame A commits altar_blue ruins token.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameAMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();

      const frameARuins = layers.enemies.children.find(
        (c) => c.label === `ruins-${ORIGIN_HEX_KEY}`
      ) as Container | undefined;
      expect(frameARuins).toBeDefined();
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );

      // Frame B settles preloadIntroAssets (call 1) and suspends inside renderRuinsTokens (call 2).
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameBMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();
      expect(greenBrownRequests).toBe(2);
      expect(resolveGreenBrown).not.toBeNull();

      // Scrub back to Frame A (matching prevMapSignaturesRef) BEFORE renderRuinsTokens resolves.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameAMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      resolveGreenBrown!(getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)));
      await flushAsyncRender();

      // Frame A's ruins token must remain intact and unblanked on layers.enemies.
      expect(frameARuins!.destroyed).toBe(false);
      expect(layers.enemies.children).toContain(frameARuins!);
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("preserves queued exploration enemy flips across a mid-cinematic ruins-only update until cinematic completion", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const startedAnimations: string[] = [];
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          startedAnimations.push(id);
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-reveal-") ||
            id.startsWith("tile-bounce-")
          ) {
            opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      let capturedCinematic: CinematicSequence | null = null;

      const baseHexes = (
        enemy: ClientHexEnemy,
        ruinsToken: ClientRuinsToken | null
      ): Record<string, ClientHexState> => ({
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord: { q: 0, r: 0 },
          tileId: TILE_STARTING_A,
          enemies: [enemy],
        }),
        "1,0": createCityHexState({
          coord: { q: 1, r: 0 },
          tileId: TILE_STARTING_A,
          ruinsToken,
        }),
      });

      // Frame 1: Initial board with unrevealed enemy at 0,0 and unrevealed ruins at 1,0.
      const frame1Map: ClientMapState = {
        tiles: [
          {
            centerCoord: { q: 0, r: 0 },
            revealed: true,
            tileId: TILE_STARTING_A,
            rotation: 0,
          },
        ],
        hexes: baseHexes(
          { color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null },
          { isRevealed: false, tokenId: null }
        ),
        tileSlots: {},
      };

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
            isInCinematic={false}
            playCinematic={(seq) => {
              capturedCinematic = seq;
            }}
          />
        );
      });
      await flushAsyncRender(550);
      startedAnimations.length = 0;

      // Frame 2: Explore countryside_1 while the adjacent enemy at 0,0 becomes revealed.
      const exploredTiles: ClientMapState["tiles"] = [
        ...frame1Map.tiles,
        {
          centerCoord: { q: 1, r: -3 },
          revealed: true,
          tileId: TILE_COUNTRYSIDE_1,
          rotation: 0,
        },
      ];
      const frame2Map: ClientMapState = {
        tiles: exploredTiles,
        hexes: {
          ...baseHexes(
            { color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN },
            { isRevealed: false, tokenId: null }
          ),
          [EXPLORED_HEX_KEY]: createCityHexState({
            coord: { q: 1, r: -3 },
            tileId: TILE_COUNTRYSIDE_1,
          }),
        },
        tileSlots: {},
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
            isInCinematic={false}
            playCinematic={(seq) => {
              capturedCinematic = seq;
            }}
          />
        );
      });
      await flushAsyncRender(250);
      expect(capturedCinematic).not.toBeNull();

      // Frame 3: Mid-cinematic ruins-only update arrives BEFORE explorationCinematic.onComplete.
      const frame3Map: ClientMapState = {
        ...frame2Map,
        hexes: {
          ...frame2Map.hexes,
          "1,0": createCityHexState({
            coord: { q: 1, r: 0 },
            tileId: TILE_STARTING_A,
            ruinsToken: null,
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
            isInCinematic={true}
            playCinematic={(seq) => {
              capturedCinematic = seq;
            }}
          />
        );
      });
      await flushAsyncRender(500);

      // The enemy flip must NOT start early during the active cinematic.
      expect(startedAnimations).not.toContain("enemy-flip-0-out");

      // Completing the exploration cinematic must still play the preserved queued enemy flip.
      await act(async () => {
        capturedCinematic!.onComplete?.();
      });
      await flushAsyncRender(350);

      expect(startedAnimations).toContain("enemy-flip-0-out");
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("opens the delayed intro portal at the updated hero position when the player moves before heroRevealTime", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const loadSpy = spyAssetsLoad();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      let completeTileDrop: (() => void) | null = null;
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-bounce-") ||
            id.startsWith("ruins-drop-") ||
            id.startsWith("ruins-bounce-")
          ) {
            opts.onComplete?.();
          } else if (id.startsWith("tile-drop-")) {
            completeTileDrop = () => opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const originalCreatePortal = particleManager.createPortal.bind(particleManager);
      const portalCalls: Array<{ x: number; y: number }> = [];
      const portalSpy = spyOn(particleManager, "createPortal").mockImplementation(
        (layer, position, options) => {
          portalCalls.push({ x: position.x, y: position.y });
          return originalCreatePortal(layer, position, options);
        }
      );

      const map = createCityMap([PLAYER_0], {
        ruinsToken: { isRevealed: false, tokenId: null },
      });
      const initialPlayers = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: { q: 0, r: 0 } }),
      ];

      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={map}
            players={initialPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender(550);
      expect(portalCalls).toHaveLength(0);

      // Update local hero position BEFORE heroRevealTime fires.
      const movedCoord = { q: 1, r: 0 };
      const movedPlayers = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: movedCoord }),
      ];
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={map}
            players={movedPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });

      expect(completeTileDrop).not.toBeNull();
      await act(async () => {
        completeTileDrop?.();
      });
      await flushAsyncRender(360);

      expect(portalCalls).toHaveLength(1);
      expect(portalCalls[0]).toEqual(hexToPixel(movedCoord));

      portalSpy.mockRestore();
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("restores both enemies and ruins cleanly when scrubbing back mid-ruins-load after an enemy swap", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let greenBrownRequests = 0;
    let resolveGreenBrown: ((tex: Texture) => void) | null = null;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)) {
        greenBrownRequests += 1;
        if (greenBrownRequests === 2) {
          return await new Promise<Texture>((resolve) => {
            resolveGreenBrown = resolve;
          });
        }
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      const makeFrame = (
        enemy: ClientHexEnemy,
        ruinsToken: ClientRuinsToken
      ): ClientMapState => ({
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
            ruinsToken,
          }),
          "1,0": createCityHexState({
            coord: { q: 1, r: 0 },
            tileId: TILE_STARTING_A,
            enemies: [enemy],
          }),
        },
        tileSlots: {},
      });

      const frameA = makeFrame(
        { color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null },
        { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE }
      );
      const frameB = makeFrame(
        { color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN },
        { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN }
      );

      // Frame A settles with unrevealed grey enemy + altar_blue ruins.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameA}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();

      // Frame B swaps enemy to revealed guardsmen, then suspends inside renderRuinsTokens.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameB}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();
      expect(greenBrownRequests).toBe(2);
      expect(resolveGreenBrown).not.toBeNull();
      expect(getTokenSpriteTexture(layers, "enemy-1,0-0")).toBe(
        getTexture(getEnemyImageUrl("guardsmen"))
      );
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );

      // Scrub back to Frame A BEFORE Frame B's ruins load resolves.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameA}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      resolveGreenBrown!(getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)));
      await flushAsyncRender();

      // Both Frame A's unrevealed grey enemy and Frame A's altar_blue ruins must be displayed.
      expect(getTokenSpriteTexture(layers, "enemy-1,0-0")).toBe(
        getTexture(getEnemyTokenBackUrl("grey"))
      );
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("retains a yellow-back placeholder on failed ruins face load and retries on a later update", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const warnSpy = spyOn(console, "warn").mockImplementation(noop);
    const errorSpy = spyOn(console, "error").mockImplementation(noop);
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let failAltarFace = true;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (failAltarFace && typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ALTAR_BLUE)) {
        throw new Error("simulated transient ruins face failure");
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      const revealedRuins: ClientRuinsToken = {
        isRevealed: true,
        tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE,
      };

      // Frame 1: face texture fails -> yellow-back placeholder is rendered (never absent) and signature stays incomplete.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], { ruinsToken: revealedRuins })}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );

      // Frame 2: transient error clears and an unrelated shield update triggers a map render pass ->
      // incomplete ruins signature forces a retry and installs the revealed face.
      failAltarFace = false;
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0, PLAYER_1], { ruinsToken: revealedRuins })}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        warnSpy.mockRestore();
        errorSpy.mockRestore();
      }
    }
  });

  it("offsets and shrinks an active ruins token above enemies on a shared hex, keeps enemy-before-ruins stacking on enemy-only redraws, and restores centered full size once cleared", async () => {
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();

    try {
      const { layers } = createWorldLayers();
      const coord = { q: 0, r: 0 };
      const hexCenter = hexToPixel(coord);
      const initialSharedHexes: Record<string, ClientHexState> = {
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord,
          tileId: TILE_STARTING_A,
          enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
        }),
      };

      await renderEnemies(layers, initialSharedHexes, null, null, false);
      await renderRuinsTokens(layers, initialSharedHexes, null, null, false);

      const enemyContainer = layers.enemies.children.find(
        (c) => c.label === `enemy-${ORIGIN_HEX_KEY}-0`
      ) as Container | undefined;
      const sharedRuins = layers.enemies.children.find(
        (c) => c.label === `ruins-${ORIGIN_HEX_KEY}`
      ) as Container | undefined;
      expect(enemyContainer).toBeDefined();
      expect(sharedRuins).toBeDefined();
      expect(getTokenSpriteTexture(layers, `enemy-${ORIGIN_HEX_KEY}-0`)).toBe(
        getTexture(getEnemyTokenBackUrl("grey"))
      );

      // Shared ruins badge sits upper-right of hex center and smaller than a full enemy token.
      const sharedSprite = sharedRuins!.children[1] as Sprite;
      expect(sharedRuins!.position.x).toBeGreaterThan(hexCenter.x);
      expect(sharedRuins!.position.y).toBeLessThan(hexCenter.y);
      expect(sharedSprite.width).toBeGreaterThan(0);
      expect(sharedSprite.width).toBeLessThan(ENEMY_TOKEN_SIZE);
      expect(layers.enemies.children.indexOf(enemyContainer!)).toBeLessThan(
        layers.enemies.children.indexOf(sharedRuins!)
      );

      // An enemy-only redraw changing artwork while the shared-hex ruins badge survives must
      // replace the enemy with the new texture and keep it strictly below the same ruins badge.
      const updatedSharedHexes: Record<string, ClientHexState> = {
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord,
          tileId: TILE_STARTING_A,
          enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN }],
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
        }),
      };
      await renderEnemies(layers, updatedSharedHexes, null, null, false);
      const enemyChildren = layers.enemies.children.filter((c) => c.label?.startsWith("enemy-"));
      expect(enemyChildren).toHaveLength(1);
      const replacedEnemy = enemyChildren[0] as Container;
      expect(replacedEnemy).not.toBe(enemyContainer);
      expect(enemyContainer!.destroyed).toBe(true);
      expect(getTokenSpriteTexture(layers, `enemy-${ORIGIN_HEX_KEY}-0`)).toBe(
        getTexture(getEnemyImageUrl("guardsmen"))
      );
      expect(sharedRuins!.destroyed).toBe(false);
      expect(layers.enemies.children.indexOf(replacedEnemy)).toBeLessThan(
        layers.enemies.children.indexOf(sharedRuins!)
      );

      // Once the surviving enemy is gone, ruins returns to centered full ENEMY_TOKEN_SIZE.
      const emptyEnemyHexes: Record<string, ClientHexState> = {
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord,
          tileId: TILE_STARTING_A,
          enemies: [],
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
        }),
      };
      await renderRuinsTokens(layers, emptyEnemyHexes, null, null, false);
      const centeredRuins = layers.enemies.children.find(
        (c) => c.label === `ruins-${ORIGIN_HEX_KEY}`
      ) as Container | undefined;
      const centeredSprite = centeredRuins!.children[1] as Sprite;
      expect(centeredRuins!.position.x).toBe(hexCenter.x);
      expect(centeredRuins!.position.y).toBe(hexCenter.y);
      expect(centeredSprite.width).toBeCloseTo(ENEMY_TOKEN_SIZE, 3);
    } finally {
      loadSpy.mockRestore();
    }
  });

  it("reconciles revealed ruins on catch-up after a replay seek skips a queued ruins flip while an enemy flip is still running", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const pendingFlips = new Map<string, () => void>();
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (id === "board-fade-in" || id.startsWith("tile-bounce-")) {
            opts.onComplete?.();
            return;
          }
          if (id.includes("-flip-")) {
            pendingFlips.set(id, () => opts.onComplete?.());
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      const makeMap = (revealed: boolean): ClientMapState => ({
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
            ruinsToken: revealed
              ? { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE }
              : { isRevealed: false, tokenId: null },
          }),
          "1,0": createCityHexState({
            coord: { q: 1, r: 0 },
            tileId: TILE_STARTING_A,
            enemies: [
              revealed
                ? { color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN }
                : { color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null },
            ],
          }),
        },
        tileSlots: {},
      });

      const frameA = makeMap(false);
      const frameB = makeMap(true);

      // Step 1: Frame A settles (both unrevealed).
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameA}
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

      // Step 2: Seek to Frame B (queues both enemy and ruins flips, draws backs, commits B signatures).
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameB}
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

      // Step 3: Seek back to Frame A BEFORE the flip timer fires -> timer drops ruins target, enemy flip still starts.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameA}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsyncRender(500);
      expect(pendingFlips.has("enemy-flip-0-out")).toBe(true);
      expect(pendingFlips.has("ruins-flip-0-out")).toBe(false);

      // Step 4: Seek forward to Frame B BEFORE the enemy flip finishes.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={frameB}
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

      // Step 5: Complete the enemy flip -> catch-up pass must invalidate stale ruins signature and draw B's face.
      await act(async () => {
        pendingFlips.get("enemy-flip-0-out")?.();
        pendingFlips.get("enemy-flip-0-in")?.();
      });
      await flushAsyncRender();

      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("requests a single automatic catch-up render when a ruins flip face load fails transiently without any follow-up map update", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const warnSpy = spyOn(console, "warn").mockImplementation(noop);
    const errorSpy = spyOn(console, "error").mockImplementation(noop);
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let altarFaceRequests = 0;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ALTAR_BLUE)) {
        altarFaceRequests += 1;
        // Fail both preloadIntroAssets (call 1) and animateRuinsFlips (call 2), then succeed on catch-up render (call 3).
        if (altarFaceRequests <= 2) {
          throw new Error("simulated transient flip face failure");
        }
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      let completeTileDrop: (() => void) | null = null;
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-bounce-") ||
            id.startsWith("ruins-drop-") ||
            id.startsWith("ruins-bounce-")
          ) {
            opts.onComplete?.();
          } else if (id.startsWith("tile-drop-")) {
            completeTileDrop = () => opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      // Frame 1: intro completes with unrevealed ruins at ORIGIN_HEX_KEY.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              ruinsToken: { isRevealed: false, tokenId: null },
            })}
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

      // Frame 2: ruins reveals, queues flip; flip fails transiently on face load (no Frame 3 arrives).
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
            })}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      // First flush lets the flip timer fire and enqueue the catch-up render; second flush lets
      // the catch-up effect's async preload + renderRuinsTokens settle.
      await flushAsyncRender(550);
      await flushAsyncRender(50);

      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
      expect(altarFaceRequests).toBe(4);
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        warnSpy.mockRestore();
        errorSpy.mockRestore();
      }
    }
  });

  it("retains an enemy back placeholder on failed enemy face load and retries on a later update", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const errorSpy = spyOn(console, "error").mockImplementation(noop);
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let failGuardsmenFace = true;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (failGuardsmenFace && typeof url === "string" && url.includes("guardsmen")) {
        throw new Error("simulated transient enemy face failure");
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];
      const revealedEnemies: readonly ClientHexEnemy[] = [
        { color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN },
      ];

      // Frame 1: enemy face fails -> falls back to grey back and marks enemy signature incomplete.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], { enemies: revealedEnemies })}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();
      expect(getTokenSpriteTexture(layers, `enemy-${ORIGIN_HEX_KEY}-0`)).toBe(
        getTexture(getEnemyTokenBackUrl("grey"))
      );

      // Frame 2: transient failure clears and an unrelated shield update triggers retry.
      failGuardsmenFace = false;
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0, PLAYER_1], { enemies: revealedEnemies })}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
          />
        );
      });
      await flushAsyncRender();
      expect(getTokenSpriteTexture(layers, `enemy-${ORIGIN_HEX_KEY}-0`)).toBe(
        getTexture(getEnemyImageUrl("guardsmen"))
      );
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        errorSpy.mockRestore();
      }
    }
  });

  it("requests a single automatic catch-up render when an enemy flip face load fails transiently without any follow-up map update", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const errorSpy = spyOn(console, "error").mockImplementation(noop);
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();
    let guardsmenRequests = 0;
    loadSpy.mockImplementation((async (url: unknown) => {
      if (typeof url === "string" && url.includes("guardsmen")) {
        guardsmenRequests += 1;
        // Call 1 is animateEnemyFlips (fail); Call 2 is the automatic catch-up renderEnemies (succeed).
        if (guardsmenRequests === 1) {
          throw new Error("simulated transient enemy flip face failure");
        }
      }
      return typeof url === "string" ? getTexture(url) : Texture.WHITE;
    }) as typeof Assets.load);

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      let completeTileDrop: (() => void) | null = null;
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-bounce-") ||
            id.startsWith("ruins-drop-") ||
            id.startsWith("ruins-bounce-")
          ) {
            opts.onComplete?.();
          } else if (id.startsWith("tile-drop-")) {
            completeTileDrop = () => opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      // Frame 1: intro completes with unrevealed grey enemy.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: false, tokenId: null }],
            })}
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

      // Frame 2: enemy reveals, queues flip; flip fails transiently (no Frame 3 arrives).
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              enemies: [{ color: ENEMY_COLOR_GRAY, isRevealed: true, tokenId: TOKEN_GUARDSMEN }],
            })}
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
      await flushAsyncRender(50);

      expect(getTokenSpriteTexture(layers, `enemy-${ORIGIN_HEX_KEY}-0`)).toBe(
        getTexture(getEnemyImageUrl("guardsmen"))
      );
      expect(guardsmenRequests).toBe(2);
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        errorSpy.mockRestore();
      }
    }
  });

  it("reconciles revealed ruins on post-midpoint container replacement and re-checks live pending state before batch commit", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      const originalAnimate = animationManager.animate.bind(animationManager);
      const tick = (deltaMs: number) =>
        (animationManager as unknown as { update: (ms: number) => void }).update(deltaMs);
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, target, opts) => {
          if (id === "board-fade-in" || id.startsWith("tile-bounce-")) {
            opts.onComplete?.();
            return;
          }
          originalAnimate(id, target, opts);
        }
      );
      const particleManager = new ParticleManager();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      // Part 1: Post-midpoint container replacement must report flip failure and trigger catch-up.
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={createCityMap([PLAYER_0], {
              ruinsToken: { isRevealed: false, tokenId: null },
            })}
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

      const revealedMap = createCityMap([PLAYER_0], {
        ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
      });
      await act(async () => {
        harness.root.render(
          <RendererHarness
            map={revealedMap}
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

      // Advance real AnimationManager across midpoint in two steps so flip-out finishes (swapping
      // texture to altar_blue) while flip-in remains actively in flight.
      const halfFlipMs = ENEMY_FLIP_DURATION_MS / 2;
      await act(async () => {
        tick(halfFlipMs - 50);
        tick(60);
      });
      expect(animationManager.activeCount).toBeGreaterThan(0);
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );

      // Replace the flipping container with a face-down yellow-back container AFTER midpoint.
      await renderRuinsTokens(
        layers,
        revealedMap.hexes,
        null,
        null,
        false,
        0,
        undefined,
        () => true
      );
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getEnemyTokenBackUrl("yellow"))
      );

      // Next real AnimationManager tick detects the destroyed flipping container, runs onCancel ->
      // markComplete(false), and triggers automatic catch-up restoring altar_blue without another map update.
      await act(async () => {
        tick(16);
      });
      await flushAsyncRender(50);
      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );

      // Part 2: Batch re-checks live pending-flip state right before commit when another token awaits.
      let hex0Pending = true;
      let resolveHex1Face: ((tex: Texture) => void) | null = null;
      loadSpy.mockImplementation((async (url: unknown) => {
        if (typeof url === "string" && url.includes(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)) {
          return await new Promise<Texture>((resolve) => {
            resolveHex1Face = resolve;
          });
        }
        return typeof url === "string" ? getTexture(url) : Texture.WHITE;
      }) as typeof Assets.load);

      const twoRuinsHexes: Record<string, ClientHexState> = {
        [ORIGIN_HEX_KEY]: createCityHexState({
          coord: { q: 0, r: 0 },
          tileId: TILE_STARTING_A,
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
        }),
        "1,0": createCityHexState({
          coord: { q: 1, r: 0 },
          tileId: TILE_STARTING_A,
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN },
        }),
      };

      const renderPromise = renderRuinsTokens(
        layers,
        twoRuinsHexes,
        null,
        null,
        false,
        0,
        undefined,
        (key) => key === ORIGIN_HEX_KEY && hex0Pending
      );
      await new Promise((resolve) => setTimeout(resolve, 10));
      expect(resolveHex1Face).not.toBeNull();

      // Flip for hex 0 completes BEFORE hex 1's texture resolves.
      hex0Pending = false;
      resolveHex1Face!(getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN)));
      await renderPromise;

      expect(getTokenSpriteTexture(layers, `ruins-${ORIGIN_HEX_KEY}`)).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ALTAR_BLUE))
      );
      expect(getTokenSpriteTexture(layers, "ruins-1,0")).toBe(
        getTexture(getRuinsTokenFaceUrl(TEST_RUINS_TOKEN_ENEMY_GREEN_BROWN))
      );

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
