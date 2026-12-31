import { describe, expect, it, spyOn } from "bun:test";
import { Application, Assets, Container, Sprite, Texture } from "pixi.js";
import { act, useCallback, useEffect, useRef } from "react";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  SITE_NECROPOLIS,
  TERRAIN_PLAINS,
  TIME_OF_DAY_DAY,
  hexKey,
  type HexCoord,
} from "@mage-knight/shared";
import type {
  ClientHexEnemy,
  ClientHexState,
  ClientMapState,
  ClientPlayer,
  TileId,
} from "../src/rust";
import {
  getEnemyImageUrl,
  getEnemyTokenBackUrl,
  getOverlayTileImageUrl,
} from "../src/assets/assetPaths";
import type { AnimationEvent } from "../src/contexts/AnimationDispatcherContext";
import type { CinematicSequence } from "../src/contexts/CinematicContext";
import { useGameBoardRenderer } from "../src/components/GameBoard/hooks/useGameBoardRenderer";
import { usePixiAppLifecycle } from "../src/components/GameBoard/hooks/usePixiAppLifecycle";
import {
  AnimationManager,
  HERO_MOVE_DURATION_MS,
  INTRO_PHASE_GAP_MS,
} from "../src/components/GameBoard/pixi/animations";
import {
  clampCameraCenter,
  createInitialCameraState,
} from "../src/components/GameBoard/pixi/camera";
import {
  calculateBounds,
  hexToPixel,
} from "../src/components/GameBoard/pixi/hexMath";
import {
  HEX_OUTLINE_DURATION_MS,
  ParticleManager,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
} from "../src/components/GameBoard/pixi/particles";
import {
  OVERLAY_TILE_LABEL_PREFIX,
  TOKEN_BOUNCE_DURATION,
  TOKEN_DROP_DURATION,
  type ExploreTarget,
} from "../src/components/GameBoard/pixi/rendering";
import * as enemiesRendering from "../src/components/GameBoard/pixi/rendering/enemies";
import * as heroRendering from "../src/components/GameBoard/pixi/rendering/hero";
import * as overlayTilesRendering from "../src/components/GameBoard/pixi/rendering/overlayTiles";
import * as ruinsRendering from "../src/components/GameBoard/pixi/rendering/ruinsTokens";
import * as shieldRendering from "../src/components/GameBoard/pixi/rendering/shieldTokens";
import * as tilesRendering from "../src/components/GameBoard/pixi/rendering/tiles";
import {
  CAMERA_MAX_ZOOM,
  HEX_SIZE,
  type CameraState,
  type WorldLayers,
} from "../src/components/GameBoard/pixi/types";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import {
  disposeAllTextures,
  getPlaceholderTexture,
} from "../src/utils/pixiTextureLoader";
import {
  TEST_PLAYER_0 as PLAYER_0,
  TEST_PLAYER_1 as PLAYER_1,
  createCityHexState,
  createMinimalPlayer,
} from "./helpers/clientStateFixtures";
import {
  createMockPixiApp,
  createPixiDomHarness,
  spyMockPixiApplicationInit,
} from "./helpers/pixiDomHarness";

const TILE_STARTING_A = "starting_a";
const TILE_COUNTRYSIDE_1 = "countryside_1";
const TILE_COUNTRYSIDE_2 = "countryside_2";
const ORIGIN_HEX_KEY = "0,0";
const FAR_HEX_KEY = "6,0";
const EXPLORED_TILE_CENTER: HexCoord = { q: 6, r: -3 };
const EXPLORED_HEX_KEY = hexKey(EXPLORED_TILE_CENTER);
const TOKEN_DIGGERS = "diggers_1";
const TOKEN_PROWLERS = "prowlers_1";
const ENEMY_COLOR_GREEN: ClientHexEnemy["color"] = "green";
const ENEMY_COLOR_GRAY: ClientHexEnemy["color"] = "gray";
const GRID_PADDING = 400;
const TILE_PADDING = 450;
const noop = () => {};

function createDeferred<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushAsync(ms = 40): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });
}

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

function createPlainHex(
  coord: HexCoord,
  tileId: TileId,
  overrides: Partial<ClientHexState> = {}
): ClientHexState {
  return {
    coord,
    terrain: TERRAIN_PLAINS,
    tileId,
    site: null,
    rampagingEnemies: [],
    enemies: overrides.enemies ? [...overrides.enemies] : [],
    ruinsToken: overrides.ruinsToken ?? null,
    shieldTokens: overrides.shieldTokens ? [...overrides.shieldTokens] : [],
    ...(overrides.overlayTile !== undefined ? { overlayTile: overrides.overlayTile } : {}),
  };
}

function createBaseMap(options: {
  enemies?: readonly ClientHexEnemy[];
  shieldTokens?: readonly string[];
  overlayTile?: ClientHexState["overlayTile"];
} = {}): ClientMapState {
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
        isConquered: false,
        owner: null,
        ...(options.enemies ? { enemies: [...options.enemies] } : {}),
        shieldTokens: options.shieldTokens ?? [PLAYER_0],
      }),
      ...(options.overlayTile
        ? {
            ["1,0"]: createPlainHex({ q: 1, r: 0 }, TILE_STARTING_A, {
              overlayTile: options.overlayTile,
            }),
          }
        : {}),
    },
    tileSlots: {},
  };
}

function createWideMap(options: {
  heroCoord?: HexCoord;
  enemies?: readonly ClientHexEnemy[];
} = {}): ClientMapState {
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
      ["-6,0"]: createPlainHex({ q: -6, r: 0 }, TILE_STARTING_A),
      [ORIGIN_HEX_KEY]: createPlainHex({ q: 0, r: 0 }, TILE_STARTING_A, {
        ...(options.enemies ? { enemies: [...options.enemies] } : {}),
      }),
      [FAR_HEX_KEY]: createPlainHex({ q: 6, r: 0 }, TILE_STARTING_A),
      ...(options.heroCoord
        ? {
            [hexKey(options.heroCoord)]: createPlainHex(
              options.heroCoord,
              TILE_STARTING_A
            ),
          }
        : {}),
    },
    tileSlots: {},
  };
}

function getEnemySpriteTexture(
  layers: WorldLayers,
  hexCoordKey: string,
  indexInHex = 0
): Texture | null {
  const container = layers.enemies.children.find(
    (child) => child.label === `enemy-${hexCoordKey}-${indexInHex}`
  ) as Container | undefined;
  const sprite = container?.children[1] as Sprite | undefined;
  return sprite?.texture ?? null;
}

function hasOverlaySprite(layers: WorldLayers, key: string): boolean {
  const container = layers.overlayTiles.children.find(
    (child) => child.label === `${OVERLAY_TILE_LABEL_PREFIX}${key}`
  ) as Container | undefined;
  const visualNode = container?.children[0] as Container | undefined;
  return Boolean(visualNode?.children.some((child) => child instanceof Sprite));
}

interface LifecycleHandles {
  appRef: { current: Application | null };
  layersRef: { current: WorldLayers | null };
  worldRef: { current: Container | null };
  cameraRef: { current: CameraState };
  hasCenteredOnHeroRef: { current: boolean };
  cameraReadyRef: { current: boolean };
  heroContainersRef: { current: Map<string, Container> };
  revealingHexKeysRef: { current: Set<string> } | null;
  resetRendererCount: number;
}

interface LifecycleBoardProps {
  readonly map: ClientMapState;
  readonly players: readonly ClientPlayer[];
  readonly exploreTargets?: ExploreTarget[];
  readonly onHandles?: (handles: LifecycleHandles) => void;
  readonly onReset?: () => void;
  readonly onStartIntro?: (tileCount: number, enemyCount: number) => void;
  readonly onEmitAnimationEvent?: (event: AnimationEvent) => void;
  readonly onPlayCinematic?: (sequence: CinematicSequence) => void;
  readonly isInCinematic?: boolean;
}

function LifecycleBoard({
  map,
  players,
  exploreTargets = [],
  onHandles,
  onReset,
  onStartIntro = noop,
  onEmitAnimationEvent = noop,
  onPlayCinematic = noop,
  isInCinematic = false,
}: LifecycleBoardProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const appRef = useRef<Application | null>(null);
  const layersRef = useRef<WorldLayers | null>(null);
  const worldRef = useRef<Container | null>(null);
  const backgroundRef = useRef(null);
  const animationManagerRef = useRef<AnimationManager | null>(null);
  const particleManagerRef = useRef<ParticleManager | null>(null);
  const heroContainersRef = useRef<Map<string, Container>>(new Map());
  const cameraRef = useRef<CameraState>(createInitialCameraState());
  const hasCenteredOnHeroRef = useRef(false);
  const cameraReadyRef = useRef(false);
  const resetRendererRef = useRef<() => void>(noop);
  const resetCountRef = useRef(0);
  const onResetRef = useRef(onReset);
  useEffect(() => {
    onResetRef.current = onReset;
  }, [onReset]);

  const handleDestroyed = useCallback(() => {
    resetCountRef.current += 1;
    resetRendererRef.current();
    heroContainersRef.current = new Map();
    onResetRef.current?.();
  }, []);

  const isInitialized = usePixiAppLifecycle({
    containerRef,
    appRef,
    layersRef,
    worldRef,
    backgroundRef,
    animationManagerRef,
    particleManagerRef,
    handlePointerDown: noop,
    handlePointerMove: noop,
    handlePointerUp: noop,
    updateCameraTick: noop,
    setApp: noop,
    setOverlayLayer: noop,
    hasCenteredOnHeroRef,
    cameraReadyRef,
    onDestroyed: handleDestroyed,
  });

  const { revealingHexKeysRef, resetRenderer } = useGameBoardRenderer({
    isInitialized,
    map,
    players,
    timeOfDay: TIME_OF_DAY_DAY,
    myPlayerId: PLAYER_0,
    exploreTargets,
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
    playCinematic: onPlayCinematic,
  });

  useEffect(() => {
    resetRendererRef.current = resetRenderer;
  }, [resetRenderer]);

  useEffect(() => {
    onHandles?.({
      appRef,
      layersRef,
      worldRef,
      cameraRef,
      hasCenteredOnHeroRef,
      cameraReadyRef,
      heroContainersRef,
      revealingHexKeysRef,
      resetRendererCount: resetCountRef.current,
    });
  });

  return <div ref={containerRef} />;
}

interface ControlledRendererHarnessProps {
  readonly map: ClientMapState;
  readonly players: readonly ClientPlayer[];
  readonly app: Application;
  readonly world: Container;
  readonly layers: WorldLayers;
  readonly animationManager: AnimationManager | null;
  readonly particleManager: ParticleManager | null;
  readonly exploreTargets?: ExploreTarget[];
  readonly isInCinematic?: boolean;
  readonly playCinematic?: (sequence: CinematicSequence) => void;
  readonly onEmitAnimationEvent?: (event: AnimationEvent) => void;
  readonly onStartIntro?: (tileCount: number, enemyCount: number) => void;
  readonly onRefs?: (refs: {
    cameraRef: { current: CameraState };
    hasCenteredOnHeroRef: { current: boolean };
    cameraReadyRef: { current: boolean };
    revealingHexKeysRef: { current: Set<string> };
    heroContainersRef: { current: Map<string, Container> };
  }) => void;
  readonly onHeroRightClick?: () => void;
  readonly renderTick?: number;
}

function ControlledRendererHarness({
  map,
  players,
  app,
  world,
  layers,
  animationManager,
  particleManager,
  exploreTargets = [],
  isInCinematic = false,
  playCinematic = noop,
  onEmitAnimationEvent = noop,
  onStartIntro = noop,
  onRefs,
  onHeroRightClick,
}: ControlledRendererHarnessProps) {
  const appRef = useRef<Application | null>(app);
  const worldRef = useRef<Container | null>(world);
  const layersRef = useRef<WorldLayers | null>(layers);
  const animationManagerRef = useRef<AnimationManager | null>(animationManager);
  const particleManagerRef = useRef<ParticleManager | null>(particleManager);
  const backgroundRef = useRef(null);
  const heroContainersRef = useRef<Map<string, Container>>(new Map());
  const cameraRef = useRef<CameraState>(createInitialCameraState());
  const hasCenteredOnHeroRef = useRef(false);
  const cameraReadyRef = useRef(false);

  const { revealingHexKeysRef } = useGameBoardRenderer({
    isInitialized: true,
    map,
    players,
    timeOfDay: TIME_OF_DAY_DAY,
    myPlayerId: PLAYER_0,
    exploreTargets,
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
    onHeroRightClick,
  });

  useEffect(() => {
    onRefs?.({
      cameraRef,
      hasCenteredOnHeroRef,
      cameraReadyRef,
      revealingHexKeysRef,
      heroContainersRef,
    });
  }, [onRefs, revealingHexKeysRef]);

  return null;
}

describe("board renderer lifecycle integration", () => {
  it("destroys cleanly on unmount, preserves shared textures, and remounts without duplicate sprites", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const initSpy = spyMockPixiApplicationInit(800, 600);
    const { loadSpy } = createUrlKeyedTextureSpy();
    const animateSpy = spyOn(AnimationManager.prototype, "animate").mockImplementation(
      (id, _target, opts) => {
        if (id === "board-fade-in" || id.startsWith("hero-emerge-")) {
          opts.onComplete?.();
        }
      }
    );

    try {
      const sharedTexture = getPlaceholderTexture();
      const sharedSource = sharedTexture.source;

      const map = createBaseMap({
        enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: true }],
        shieldTokens: [PLAYER_0],
        overlayTile: SITE_NECROPOLIS,
      });
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: { q: 0, r: 0 } }),
      ];

      let latestHandles: LifecycleHandles | null = null;
      let totalResets = 0;
      const setHandles = (handles: LifecycleHandles) => {
        latestHandles = handles;
      };
      const recordReset = () => {
        totalResets += 1;
      };

      await act(async () => {
        harness.root.render(
          <LifecycleBoard
            key="mount-1"
            map={map}
            players={players}
            onHandles={setHandles}
            onReset={recordReset}
          />
        );
      });
      await flushAsync(560);

      const firstApp = latestHandles!.appRef.current;
      const firstLayers = latestHandles!.layersRef.current;
      expect(firstApp).not.toBeNull();
      expect(firstLayers).not.toBeNull();
      expect(firstLayers!.tiles.children.length).toBeGreaterThan(0);
      expect(firstLayers!.overlayTiles.children).toHaveLength(1);
      expect(firstLayers!.enemies.children).toHaveLength(1);
      expect(firstLayers!.shields.children).toHaveLength(1);
      expect(firstLayers!.hero.children).toHaveLength(1);
      expect(latestHandles!.worldRef.current?.visible).toBe(true);
      expect(latestHandles!.cameraReadyRef.current).toBe(true);

      const destroySpy = spyOn(firstApp!, "destroy");
      const rendererOffSpy = spyOn(firstApp!.renderer, "off");

      await act(async () => {
        harness.root.render(null);
      });

      expect(rendererOffSpy).toHaveBeenCalledWith("resize", expect.any(Function));
      expect(destroySpy).toHaveBeenCalledTimes(1);
      expect(latestHandles!.appRef.current).toBeNull();
      expect(latestHandles!.layersRef.current).toBeNull();
      expect(latestHandles!.hasCenteredOnHeroRef.current).toBe(false);
      expect(latestHandles!.cameraReadyRef.current).toBe(false);
      expect(latestHandles!.heroContainersRef.current.size).toBe(0);
      expect(totalResets).toBe(1);
      expect(sharedTexture.destroyed).toBe(false);
      expect(sharedSource.destroyed).toBe(false);
      rendererOffSpy.mockRestore();
      destroySpy.mockRestore();

      // Remount fresh board instance and verify clean layer counts without duplicates
      await act(async () => {
        harness.root.render(
          <LifecycleBoard key="mount-2" map={map} players={players} onHandles={setHandles} />
        );
      });
      await flushAsync(560);

      const secondApp = latestHandles!.appRef.current;
      const secondLayers = latestHandles!.layersRef.current;
      expect(secondApp).not.toBeNull();
      expect(secondApp).not.toBe(firstApp);
      expect(secondLayers!.tiles.children.length).toBeGreaterThan(0);
      expect(secondLayers!.overlayTiles.children).toHaveLength(1);
      expect(secondLayers!.enemies.children).toHaveLength(1);
      expect(secondLayers!.shields.children).toHaveLength(1);
      expect(secondLayers!.hero.children).toHaveLength(1);
      expect(sharedTexture.destroyed).toBe(false);
      expect(sharedSource.destroyed).toBe(false);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        animateSpy.mockRestore();
        loadSpy.mockRestore();
        initSpy.mockRestore();
        disposeAllTextures();
      }
    }
  });

  it("aborts cleanly when unmounted while app.init() is still pending", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const deferredInit = createDeferred<void>();
    const destroySpy = spyOn(Application.prototype, "destroy").mockImplementation(() => {});
    const initSpy = spyOn(Application.prototype, "init").mockImplementation(
      () => deferredInit.promise
    );
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load
    );

    try {
      const startIntroCalls: Array<[number, number]> = [];
      const map = createBaseMap();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      await act(async () => {
        harness.root.render(
          <LifecycleBoard
            map={map}
            players={players}
            onStartIntro={(t, e) => startIntroCalls.push([t, e])}
          />
        );
      });

      // Unmount BEFORE app.init() resolves
      await act(async () => {
        harness.root.render(null);
      });

      expect(destroySpy).not.toHaveBeenCalled();

      deferredInit.resolve();
      await flushAsync(40);

      expect(destroySpy).toHaveBeenCalledTimes(1);
      expect(destroySpy).toHaveBeenCalledWith(true);
      expect(startIntroCalls).toHaveLength(0);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        initSpy.mockRestore();
        destroySpy.mockRestore();
      }
    }
  });

  it("aborts cleanly when unmounted while preloadIntroAssets() is still pending", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const initSpy = spyMockPixiApplicationInit(800, 600);
    const deferredLoad = createDeferred<Texture>();
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (() => deferredLoad.promise) as typeof Assets.load
    );

    try {
      const startIntroCalls: Array<[number, number]> = [];
      let handles: LifecycleHandles | null = null;
      const map = createBaseMap();
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      await act(async () => {
        harness.root.render(
          <LifecycleBoard
            map={map}
            players={players}
            onHandles={(h) => {
              handles = h;
            }}
            onStartIntro={(t, e) => startIntroCalls.push([t, e])}
          />
        );
      });
      await flushAsync(20);

      const layersBeforeUnmount = handles!.layersRef.current;
      expect(layersBeforeUnmount).not.toBeNull();
      expect(layersBeforeUnmount!.tiles.children).toHaveLength(0);

      await act(async () => {
        harness.root.render(null);
      });

      deferredLoad.resolve(Texture.WHITE);
      await flushAsync(50);

      expect(startIntroCalls).toHaveLength(0);
      expect(handles!.appRef.current).toBeNull();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        initSpy.mockRestore();
      }
    }
  });

  it("retries failed overlay tile loads during intro and steady-state, and drops stale cancelled overlay loads", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const overlayUrl = getOverlayTileImageUrl(SITE_NECROPOLIS)!;
    let overlayAttempt = 0;
    const deferredOverlayLoad = createDeferred<Texture>();
    const warnSpy = spyOn(console, "warn").mockImplementation(noop);

    const loadSpy = spyOn(Assets, "load").mockImplementation((async (url: unknown) => {
      if (url === overlayUrl) {
        overlayAttempt += 1;
        if (overlayAttempt === 1) {
          throw new Error("Transient intro overlay load failure");
        }
        if (overlayAttempt === 3) {
          throw new Error("Transient steady-state overlay load failure");
        }
        if (overlayAttempt === 5) {
          return deferredOverlayLoad.promise;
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
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      // 1) Intro overlay load fails -> fallback node rendered & marked incomplete
      const mapWithOverlay = createBaseMap({
        overlayTile: SITE_NECROPOLIS,
        shieldTokens: [PLAYER_0],
      });
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={mapWithOverlay}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsync(560);

      expect(overlayAttempt).toBe(1);
      expect(layers.overlayTiles.children).toHaveLength(1);
      expect(hasOverlaySprite(layers, "1,0")).toBe(false);

      // 2) Unrelated shield update retries the incomplete intro overlay -> upgrades to sprite
      const shieldUpdatedMap = createBaseMap({
        overlayTile: SITE_NECROPOLIS,
        shieldTokens: [PLAYER_0, PLAYER_1],
      });
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={shieldUpdatedMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsync(50);

      expect(overlayAttempt).toBe(2);
      expect(hasOverlaySprite(layers, "1,0")).toBe(true);

      // 3) Steady-state overlay move fails on attempt 3 -> fallback rendered
      const movedOverlayMap: ClientMapState = {
        ...shieldUpdatedMap,
        hexes: {
          ...shieldUpdatedMap.hexes,
          ["1,0"]: createPlainHex({ q: 1, r: 0 }, TILE_STARTING_A),
          ["2,0"]: createPlainHex({ q: 2, r: 0 }, TILE_STARTING_A, {
            overlayTile: SITE_NECROPOLIS,
          }),
        },
      };
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={movedOverlayMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsync(50);

      expect(overlayAttempt).toBe(3);
      expect(layers.overlayTiles.children).toHaveLength(1);
      expect(hasOverlaySprite(layers, "2,0")).toBe(false);

      // 4) Unrelated shield update retries steady-state overlay -> attempt 4 succeeds with sprite
      const retrySteadyMap: ClientMapState = {
        ...movedOverlayMap,
        hexes: {
          ...movedOverlayMap.hexes,
          [ORIGIN_HEX_KEY]: createCityHexState({
            coord: { q: 0, r: 0 },
            tileId: TILE_STARTING_A,
            shieldTokens: [PLAYER_0],
          }),
        },
      };
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={retrySteadyMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsync(50);

      expect(overlayAttempt).toBe(4);
      expect(hasOverlaySprite(layers, "2,0")).toBe(true);

      // 5) Pending overlay load is cancelled on unmount -> resolving stale load leaves layer untouched
      const cancelledOverlayMap: ClientMapState = {
        ...retrySteadyMap,
        hexes: {
          ...retrySteadyMap.hexes,
          ["2,0"]: createPlainHex({ q: 2, r: 0 }, TILE_STARTING_A),
          ["3,0"]: createPlainHex({ q: 3, r: 0 }, TILE_STARTING_A, {
            overlayTile: SITE_NECROPOLIS,
          }),
        },
      };
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={cancelledOverlayMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsync(30);
      expect(overlayAttempt).toBe(5);
      expect(
        layers.overlayTiles.children.some(
          (c) => c.label === `${OVERLAY_TILE_LABEL_PREFIX}3,0`
        )
      ).toBe(false);

      await act(async () => {
        harness.root.render(null);
      });
      deferredOverlayLoad.resolve(Texture.WHITE);
      await flushAsync(40);

      expect(
        layers.overlayTiles.children.some(
          (c) => c.label === `${OVERLAY_TILE_LABEL_PREFIX}3,0`
        )
      ).toBe(false);
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        warnSpy.mockRestore();
        loadSpy.mockRestore();
      }
    }
  });

  it("frames camera on local hero, falls back to bounds center when null, skips recentering, and expands bounds on exploration", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load
    );

    try {
      // Case A: Hero present at off-center hex inside wide map
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const heroCoord: HexCoord = { q: 2, r: 0 };
      const map = createWideMap({ heroCoord });
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: heroCoord }),
      ];

      let refs: Parameters<NonNullable<ControlledRendererHarnessProps["onRefs"]>>[0] | null =
        null;

      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={map}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
            onRefs={(r) => {
              refs = r;
            }}
          />
        );
      });
      await flushAsync(50);

      const expectedBounds = calculateBounds(
        Object.values(map.hexes).map((h) => hexToPixel(h.coord))
      );
      const paddedWidth = expectedBounds.width + GRID_PADDING * 2;
      const paddedHeight = expectedBounds.height + GRID_PADDING * 2;
      const expectedMinZoom =
        Math.min(app.screen.width / paddedWidth, app.screen.height / paddedHeight) * 0.85;
      // Wave 3: boardCameraFraming reserves top/bottom HUD clearance and hex silhouette padding
      // so northern enemy hexes are not clipped at 1024x768, 960x640, or 1280x600.
      const tableUnit = Math.min(Math.max(Math.min(app.screen.width * 0.01111, app.screen.height * 0.01778), 11), 20);
      const topSafeInset = Math.round(Math.max(48, tableUnit * 4.5));
      const bottomSafeInset = Math.round(Math.max(128, app.screen.height * 0.22));
      const usableWidth = Math.max(200, app.screen.width - 32);
      const usableHeight = Math.max(200, app.screen.height - topSafeInset - bottomSafeInset);
      const expectedFitZoom =
        Math.min(
          usableWidth / (expectedBounds.width + HEX_SIZE * Math.sqrt(3)),
          usableHeight / (expectedBounds.height + HEX_SIZE * 2)
        ) * 0.92;
      const expectedZoom = Math.max(
        expectedMinZoom,
        Math.min(expectedFitZoom, CAMERA_MAX_ZOOM)
      );
      const expectedCamera = createInitialCameraState();
      expectedCamera.minZoom = expectedMinZoom;
      expectedCamera.zoom = expectedZoom;
      expectedCamera.targetZoom = expectedZoom;
      expectedCamera.screenWidth = app.screen.width;
      expectedCamera.screenHeight = app.screen.height;
      const boundsCenter = {
        x: expectedBounds.minX + expectedBounds.width / 2,
        y: expectedBounds.minY + expectedBounds.height / 2,
      };
      const heroPos = hexToPixel(heroCoord);
      const focalX = heroPos.x + (boundsCenter.x - heroPos.x) * 0.25;
      const focalY = heroPos.y + (boundsCenter.y - heroPos.y) * 0.35;
      const usableCenterY = topSafeInset + usableHeight / 2;
      const verticalShiftWorld = (app.screen.height / 2 - usableCenterY) / expectedZoom;
      const desiredCenterY = focalY + verticalShiftWorld;
      const halfVisibleH = app.screen.height / (2 * expectedZoom);

      expectedCamera.bounds = {
        minX: expectedBounds.minX - GRID_PADDING,
        maxX: expectedBounds.maxX + GRID_PADDING,
        minY: Math.min(expectedBounds.minY - GRID_PADDING, desiredCenterY - halfVisibleH - 16),
        maxY: Math.max(expectedBounds.maxY + GRID_PADDING, desiredCenterY + halfVisibleH + 16),
      };
      expectedCamera.targetCenter = { x: focalX, y: desiredCenterY };
      clampCameraCenter(expectedCamera);

      expect(refs!.hasCenteredOnHeroRef.current).toBe(true);
      expect(refs!.cameraReadyRef.current).toBe(true);
      expect(world.visible).toBe(true);
      expect(refs!.cameraRef.current.minZoom).toBeCloseTo(expectedMinZoom, 6);
      expect(refs!.cameraRef.current.zoom).toBeCloseTo(expectedZoom, 6);
      expect(refs!.cameraRef.current.targetCenter.x).toBeCloseTo(
        expectedCamera.targetCenter.x,
        4
      );
      expect(refs!.cameraRef.current.targetCenter.y).toBeCloseTo(
        expectedCamera.targetCenter.y,
        4
      );
      expect(refs!.cameraRef.current.center).toEqual(refs!.cameraRef.current.targetCenter);

      // Move camera and hero -> subsequent update must NOT recenter
      const customCenter = { x: 123, y: -45 };
      refs!.cameraRef.current.targetCenter = { ...customCenter };
      const movedPlayers = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: { q: 6, r: 0 } }),
      ];
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={map}
            players={movedPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
            onRefs={(r) => {
              refs = r;
            }}
          />
        );
      });
      await flushAsync(40);
      expect(refs!.cameraRef.current.targetCenter).toEqual(customCenter);

      // Explore a far tile -> bounds expand by TILE_PADDING around hexToPixel(tile.centerCoord)
      const farTileCenter: HexCoord = { q: 12, r: -10 };
      const farPixel = hexToPixel(farTileCenter);
      const prevBounds = { ...refs!.cameraRef.current.bounds };
      const exploredMap: ClientMapState = {
        ...map,
        tiles: [
          ...map.tiles,
          {
            centerCoord: farTileCenter,
            revealed: true,
            tileId: TILE_COUNTRYSIDE_1,
            rotation: 0,
          },
        ],
        hexes: {
          ...map.hexes,
          [hexKey(farTileCenter)]: createPlainHex(farTileCenter, TILE_COUNTRYSIDE_1),
        },
      };
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={exploredMap}
            players={movedPlayers}
            app={app}
            world={world}
            layers={layers}
            animationManager={null}
            particleManager={null}
            onRefs={(r) => {
              refs = r;
            }}
          />
        );
      });
      await flushAsync(40);

      expect(refs!.cameraRef.current.bounds.maxX).toBe(
        Math.max(prevBounds.maxX, farPixel.x + TILE_PADDING)
      );
      expect(refs!.cameraRef.current.bounds.minY).toBe(
        Math.min(prevBounds.minY, farPixel.y - TILE_PADDING)
      );
      expect(refs!.cameraRef.current.bounds.maxX).toBeGreaterThan(prevBounds.maxX);
      expect(refs!.cameraRef.current.bounds.minY).toBeLessThan(prevBounds.minY);

      // Case B: Local hero position is null -> centers on map bounds center
      const harnessNull = createPixiDomHarness({ width: 800, height: 600 });
      try {
        const { app: appB } = createMockPixiApp(800, 600);
        const { world: worldB, layers: layersB } = createWorldLayers();
        appB.stage.addChild(worldB);
        let refsB: Parameters<NonNullable<ControlledRendererHarnessProps["onRefs"]>>[0] | null =
          null;
        await act(async () => {
          harnessNull.root.render(
            <ControlledRendererHarness
              map={map}
              players={[createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: null })]}
              app={appB}
              world={worldB}
              layers={layersB}
              animationManager={null}
              particleManager={null}
              onRefs={(r) => {
                refsB = r;
              }}
            />
          );
        });
        await flushAsync(40);

        const boundsCenterB = {
          x: expectedBounds.minX + expectedBounds.width / 2,
          y: expectedBounds.minY + expectedBounds.height / 2,
        };
        const expectedNullCenterY = boundsCenterB.y + verticalShiftWorld;
        expect(refsB!.cameraRef.current.targetCenter.x).toBeCloseTo(boundsCenterB.x, 4);
        expect(refsB!.cameraRef.current.targetCenter.y).toBeCloseTo(expectedNullCenterY, 4);
      } finally {
        await harnessNull.cleanup();
      }
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("sequences non-exploration enemy flips after move delay, defers intervening updates, and catches up post-flip", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy, getTexture } = createUrlKeyedTextureSpy();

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
      const players = [createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA })];

      const backTex = getTexture(getEnemyTokenBackUrl("green"));
      const faceTex = getTexture(getEnemyImageUrl("diggers"));
      const prowlersBackTex = getTexture(getEnemyTokenBackUrl("grey"));

      const unrevealedMap = createBaseMap({
        enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: false }],
      });

      let completeActiveFlip: ((allSucceeded: boolean) => void) | null = null;
      const flipSpy = spyOn(enemiesRendering, "animateEnemyFlips").mockImplementation(
        async (_layers, targets, _anim, _particles, _delay, onAllComplete) => {
          // Immediately swap to face texture when flip runs so we can observe the transition
          for (const target of targets) {
            const label = `enemy-${hexKey(target.hexCoord)}-${target.indexInHex}`;
            const c = layers.enemies.children.find(
              (child) => child.label === label
            ) as Container | undefined;
            const sprite = c?.children[1] as Sprite | undefined;
            if (sprite) sprite.texture = faceTex;
          }
          completeActiveFlip = (ok) => onAllComplete?.(ok);
        }
      );

      // Frame 1: intro renders unrevealed back
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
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
      await flushAsync(560);
      expect(getEnemySpriteTexture(layers, ORIGIN_HEX_KEY, 0)).toBe(backTex);

      // Frame 2: non-exploration reveal (isRevealed: false -> true)
      const revealedMap = createBaseMap({
        enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: true }],
      });
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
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
      await flushAsync(40);

      // Renders back first while waiting HERO_MOVE_DURATION_MS + 100
      expect(getEnemySpriteTexture(layers, ORIGIN_HEX_KEY, 0)).toBe(backTex);
      expect(flipSpy).not.toHaveBeenCalled();

      // Wait for flip delay to fire
      await flushAsync(HERO_MOVE_DURATION_MS + 140);
      expect(flipSpy).toHaveBeenCalledTimes(1);
      expect(getEnemySpriteTexture(layers, ORIGIN_HEX_KEY, 0)).toBe(faceTex);
      expect(completeActiveFlip).not.toBeNull();

      // Frame 3 arrives MID-FLIP with a new unrevealed enemy -> must defer until flip finishes
      const midFlipMap = createBaseMap({
        enemies: [
          { tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: true },
          { tokenId: TOKEN_PROWLERS, color: ENEMY_COLOR_GRAY, isRevealed: false },
        ],
      });
      await act(async () => {
        harness.root.render(
          <ControlledRendererHarness
            map={midFlipMap}
            players={players}
            app={app}
            world={world}
            layers={layers}
            animationManager={animationManager}
            particleManager={particleManager}
          />
        );
      });
      await flushAsync(40);
      expect(layers.enemies.children).toHaveLength(1);

      // Completing the flip triggers automatic catch-up render via postFlipUpdateCounter
      await act(async () => {
        completeActiveFlip?.(true);
      });
      await flushAsync(50);

      expect(layers.enemies.children).toHaveLength(2);
      expect(getEnemySpriteTexture(layers, ORIGIN_HEX_KEY, 1)).toBe(prowlersBackTex);

      flipSpy.mockRestore();
      animateSpy.mockRestore();
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("skips redrawing Pixi layers on unchanged JSON-cloned snapshots", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: { q: 0, r: 0 } }),
      ];
      const map = createBaseMap({
        enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: true }],
        shieldTokens: [PLAYER_0],
        overlayTile: SITE_NECROPOLIS,
      });

      const tilesSpy = spyOn(tilesRendering, "renderTiles");
      const overlaySpy = spyOn(overlayTilesRendering, "renderOverlayTiles");
      const enemiesSpy = spyOn(enemiesRendering, "renderEnemies");
      const ruinsSpy = spyOn(ruinsRendering, "renderRuinsTokens");
      const shieldsSpy = spyOn(shieldRendering, "renderShieldTokens");
      const heroSpy = spyOn(heroRendering, "renderHeroIntoContainer");

      try {
        await act(async () => {
          harness.root.render(
            <ControlledRendererHarness
              map={map}
              players={players}
              app={app}
              world={world}
              layers={layers}
              animationManager={null}
              particleManager={null}
              renderTick={0}
            />
          );
        });
        await flushAsync(50);

        const firstTileChild = layers.tiles.children[0];
        const firstOverlayChild = layers.overlayTiles.children[0];
        const firstEnemyChild = layers.enemies.children[0];
        const firstShieldChild = layers.shields.children[0];
        const firstHeroChild = layers.hero.children[0];
        expect(firstTileChild).toBeDefined();
        expect(firstOverlayChild).toBeDefined();
        expect(firstEnemyChild).toBeDefined();
        expect(firstShieldChild).toBeDefined();
        expect(firstHeroChild).toBeDefined();

        tilesSpy.mockClear();
        overlaySpy.mockClear();
        enemiesSpy.mockClear();
        ruinsSpy.mockClear();
        shieldsSpy.mockClear();
        heroSpy.mockClear();

        // Pass deep JSON clones with zero visual change
        const clonedMap = JSON.parse(JSON.stringify(map)) as ClientMapState;
        const clonedPlayers = JSON.parse(JSON.stringify(players)) as ClientPlayer[];

        await act(async () => {
          harness.root.render(
            <ControlledRendererHarness
              map={clonedMap}
              players={clonedPlayers}
              app={app}
              world={world}
              layers={layers}
              animationManager={null}
              particleManager={null}
              renderTick={1}
            />
          );
        });
        await flushAsync(50);

        expect(tilesSpy).not.toHaveBeenCalled();
        expect(overlaySpy).not.toHaveBeenCalled();
        expect(enemiesSpy).not.toHaveBeenCalled();
        expect(ruinsSpy).not.toHaveBeenCalled();
        expect(shieldsSpy).not.toHaveBeenCalled();
        expect(heroSpy).not.toHaveBeenCalled();
        expect(layers.tiles.children[0]).toBe(firstTileChild);
        expect(layers.overlayTiles.children[0]).toBe(firstOverlayChild);
        expect(layers.enemies.children[0]).toBe(firstEnemyChild);
        expect(layers.shields.children[0]).toBe(firstShieldChild);
        expect(layers.hero.children[0]).toBe(firstHeroChild);
      } finally {
        tilesSpy.mockRestore();
        overlaySpy.mockRestore();
        enemiesSpy.mockRestore();
        ruinsSpy.mockRestore();
        shieldsSpy.mockRestore();
        heroSpy.mockRestore();
      }
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("emits intro events in order, calls startIntro once, and defers mid-intro hero updates until finalizeIntroState", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const events: AnimationEvent[] = [];
      const startIntroCalls: Array<[number, number]> = [];
      const handleEmitEvent = (e: AnimationEvent) => events.push(e);
      const handleStartIntro = (t: number, e: number) => startIntroCalls.push([t, e]);
      const animationManager = new AnimationManager();
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, target, opts) => {
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-drop-") ||
            id.startsWith("tile-bounce-") ||
            id.startsWith("tile-reveal-") ||
            id.startsWith("enemy-drop-") ||
            id.startsWith("enemy-bounce-") ||
            id.startsWith("hero-emerge-")
          ) {
            if (opts.endAlpha !== undefined) target.alpha = opts.endAlpha;
            opts.onComplete?.();
          }
        }
      );
      const moveToSpy = spyOn(animationManager, "moveTo").mockImplementation(
        (_id, target, dest) => {
          target.position.set(dest.x, dest.y);
        }
      );
      const particleManager = new ParticleManager();
      const portalSpy = spyOn(particleManager, "createPortal").mockImplementation(
        (_container, _pos, options) => {
          options?.onHeroEmerge?.();
          options?.onComplete?.();
          return {} as ReturnType<ParticleManager["createPortal"]>;
        }
      );

      const initialPlayers = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: { q: 0, r: 0 } }),
      ];
      const map = createBaseMap({
        enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: true }],
      });

      const heroRenderSpy = spyOn(heroRendering, "renderHeroIntoContainer");

      try {
        await act(async () => {
          harness.root.render(
            <ControlledRendererHarness
              map={map}
              players={initialPlayers}
              app={app}
              world={world}
              layers={layers}
              animationManager={animationManager}
              particleManager={particleManager}
              onEmitAnimationEvent={handleEmitEvent}
              onStartIntro={handleStartIntro}
            />
          );
        });

        // While intro is still in PAUSE_BEFORE_INTRO (450ms), move the player to a new hex.
        // Because shieldRenderKey is unchanged, intro keeps running while the hero render effect
        // must defer on introInProgressRef and flush once finalizeIntroState bumps postIntroHeroCounter.
        await flushAsync(40);
        expect(heroRenderSpy).not.toHaveBeenCalled();

        const movedCoord: HexCoord = { q: 1, r: 0 };
        const midIntroPlayers = [
          createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: movedCoord }),
        ];
        await act(async () => {
          harness.root.render(
            <ControlledRendererHarness
              map={map}
              players={midIntroPlayers}
              app={app}
              world={world}
              layers={layers}
              animationManager={animationManager}
              particleManager={particleManager}
              onEmitAnimationEvent={handleEmitEvent}
              onStartIntro={handleStartIntro}
            />
          );
        });

        // Wait for PAUSE_BEFORE_INTRO (450ms) + tileAnimationTime + enemy/portal timers
        const introBudgetMs =
          450 +
          HEX_OUTLINE_DURATION_MS +
          TILE_RISE_DURATION_MS +
          TILE_SLAM_DURATION_MS +
          200 +
          INTRO_PHASE_GAP_MS +
          TOKEN_DROP_DURATION +
          TOKEN_BOUNCE_DURATION +
          600;
        const deadline = Date.now() + introBudgetMs;
        while (events.length < 3 && Date.now() < deadline) {
          await flushAsync(50);
        }

        expect(startIntroCalls).toEqual([[1, 1]]);
        expect(events).toEqual(["tiles-complete", "enemies-complete", "hero-complete"]);
        expect(heroRenderSpy).toHaveBeenCalled();
        expect(moveToSpy).not.toHaveBeenCalled();
        const heroContainer = layers.hero.children[0] as Container | undefined;
        const expectedPos = hexToPixel(movedCoord);
        expect(heroContainer?.position.x).toBeCloseTo(expectedPos.x, 4);
        expect(heroContainer?.position.y).toBeCloseTo(expectedPos.y, 4);
      } finally {
        heroRenderSpy.mockRestore();
        portalSpy.mockRestore();
        moveToSpy.mockRestore();
        animateSpy.mockRestore();
      }
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });

  it("orders exploration cinematic steps, revealingHexKeys, deferred enemy reveal, and adjacent flips on completion", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const { loadSpy } = createUrlKeyedTextureSpy();

    try {
      const { app } = createMockPixiApp(800, 600);
      const { world, layers } = createWorldLayers();
      app.stage.addChild(world);

      const animationManager = new AnimationManager();
      let completeTileReveal: (() => void) | null = null;
      const animateSpy = spyOn(animationManager, "animate").mockImplementation(
        (id, _target, opts) => {
          if (
            id === "board-fade-in" ||
            id.startsWith("tile-bounce-") ||
            id.startsWith("enemy-drop-") ||
            id.startsWith("enemy-bounce-")
          ) {
            opts.onComplete?.();
          } else if (id.startsWith("tile-reveal-")) {
            completeTileReveal = () => opts.onComplete?.();
          }
        }
      );
      const particleManager = new ParticleManager();
      const players = [
        createMinimalPlayer({ id: PLAYER_0, hero: HERO_ARYTHEA, position: { q: 0, r: 0 } }),
      ];

      const capturedCinematics: CinematicSequence[] = [];
      let refs: Parameters<NonNullable<ControlledRendererHarnessProps["onRefs"]>>[0] | null =
        null;

      const frame1Map = createBaseMap({
        enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: false }],
      });

      const enemiesSpy = spyOn(enemiesRendering, "renderEnemies");
      const flipSpy = spyOn(enemiesRendering, "animateEnemyFlips").mockImplementation(
        async () => {}
      );

      try {
        await act(async () => {
          harness.root.render(
            <ControlledRendererHarness
              map={frame1Map}
              players={players}
              app={app}
              world={world}
              layers={layers}
              animationManager={animationManager}
              particleManager={particleManager}
              playCinematic={(seq) => capturedCinematics.push(seq)}
              onRefs={(r) => {
                refs = r;
              }}
            />
          );
        });
        await flushAsync(560);
        enemiesSpy.mockClear();
        flipSpy.mockClear();

        // Explore a new tile while an ADJACENT enemy on origin hex reveals simultaneously
        const exploredMap: ClientMapState = {
          tiles: [
            ...frame1Map.tiles,
            {
              centerCoord: EXPLORED_TILE_CENTER,
              revealed: true,
              tileId: TILE_COUNTRYSIDE_2,
              rotation: 0,
            },
          ],
          hexes: {
            ...frame1Map.hexes,
            [ORIGIN_HEX_KEY]: createCityHexState({
              coord: { q: 0, r: 0 },
              tileId: TILE_STARTING_A,
              enemies: [{ tokenId: TOKEN_DIGGERS, color: ENEMY_COLOR_GREEN, isRevealed: true }],
              shieldTokens: [PLAYER_0],
            }),
            [EXPLORED_HEX_KEY]: createPlainHex(EXPLORED_TILE_CENTER, TILE_COUNTRYSIDE_2, {
              enemies: [{ tokenId: TOKEN_PROWLERS, color: ENEMY_COLOR_GRAY, isRevealed: true }],
            }),
          },
          tileSlots: {},
        };

        await act(async () => {
          harness.root.render(
            <ControlledRendererHarness
              map={exploredMap}
              players={players}
              app={app}
              world={world}
              layers={layers}
              animationManager={animationManager}
              particleManager={particleManager}
              playCinematic={(seq) => capturedCinematics.push(seq)}
              onRefs={(r) => {
                refs = r;
              }}
            />
          );
        });
        await flushAsync(60);

        expect(capturedCinematics).toHaveLength(1);
        const seq = capturedCinematics[0]!;
        expect(seq.id).toBe("exploration");
        expect(seq.steps.map((s) => s.id)).toEqual([
          "pan-to-tile",
          "tile-animation",
          "pan-to-hero",
        ]);
        expect(refs!.revealingHexKeysRef.current.has(EXPLORED_HEX_KEY)).toBe(true);
        // Enemies deferred until tile reveal completes
        expect(enemiesSpy).not.toHaveBeenCalled();
        expect(flipSpy).not.toHaveBeenCalled();
        expect(completeTileReveal).not.toBeNull();

        // Completing the tile reveal runs renderEnemies scoped to onlyAnimateHexKeys and clears revealingHexKeysRef
        await act(async () => {
          completeTileReveal?.();
        });
        await flushAsync(180);

        expect(enemiesSpy).toHaveBeenCalledTimes(1);
        const onlyAnimateHexKeys = enemiesSpy.mock.calls[0]?.[7] as Set<string> | undefined;
        const pendingFlipIds = enemiesSpy.mock.calls[0]?.[8] as Set<string> | undefined;
        expect(onlyAnimateHexKeys?.has(EXPLORED_HEX_KEY)).toBe(true);
        expect(onlyAnimateHexKeys?.has(ORIGIN_HEX_KEY)).toBe(false);
        expect(pendingFlipIds?.has(TOKEN_DIGGERS)).toBe(true);
        expect(refs!.revealingHexKeysRef.current.size).toBe(0);
        // Adjacent flip has NOT fired yet until cinematic.onComplete()
        expect(flipSpy).not.toHaveBeenCalled();

        await act(async () => {
          seq.onComplete?.();
        });
        await flushAsync(260);

        expect(flipSpy).toHaveBeenCalledTimes(1);
        const flipTargets = flipSpy.mock.calls[0]?.[1];
        expect(flipTargets?.map((t) => t.tokenId)).toEqual([TOKEN_DIGGERS]);
      } finally {
        enemiesSpy.mockRestore();
        flipSpy.mockRestore();
        animateSpy.mockRestore();
      }
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
      }
    }
  });
});
