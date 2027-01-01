import { afterEach, beforeAll, beforeEach, describe, expect, it, spyOn } from "bun:test";
import { act, Profiler } from "react";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, Graphics, Rectangle, Sprite, Texture, TextureSource } from "pixi.js";
import {
  ABILITY_FORTIFIED,
  CARD_MARCH,
  CARD_RAGE,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMY_GUARDSMEN,
  MAP_SHAPE_WEDGE,
  RESIST_FIRE,
  SCENARIO_SOLO_CONQUEST,
  type PlayableCard,
} from "@mage-knight/shared";
import {
  createCachedPixiLabelSprite,
  disposeCachedPixiTextTextures,
  getCachedPixiTextTextureCount,
} from "../src/utils/cachedPixiTextTexture";
import { loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import { disposeCircularTokenTextures, getCircularTokenTexture } from "../src/utils/circularTokenTexture";
import {
  disposeAllTextures,
  getCachedCardTexture,
  getReadyCardTexture,
} from "../src/utils/pixiTextureLoader";
import {
  disposeRoundedCardTexture,
  disposeRoundedCardTextures,
  getRoundedCardTexture,
  getRoundedCardTextureAsync,
  getRoundedCardTextureCacheSize,
  isOwnedRoundedCardTexture,
  MAX_ROUNDED_CARD_HEIGHT,
  MAX_ROUNDED_CARD_HEIGHT_SOFTWARE,
} from "../src/utils/roundedCardTexture";
import { clearCroppedSpriteCache } from "../src/utils/warmedSpriteCanvas";
import {
  installSoftwareWebGLAttribute,
  setSoftwareWebGLRendererForTests,
} from "../src/utils/webglCapabilities";
import {
  disposeHandFrameContexts,
  getHandFrameContextCacheSize,
  PixiFloatingHand,
} from "../src/components/Hand/PixiFloatingHand";
import {
  estimateEnemyPlateHeight,
  getEnemyTraitTags,
  PixiEnemyCard,
  type EnemyCardData,
} from "../src/components/Combat/PixiEnemyCard";
import { defaultSettingsFromScenario } from "../src/components/Setup/customMapPreview";
import { ScenarioMapPreview } from "../src/components/Setup/ScenarioMapPreview";
import { SCENARIO_MAPS, SCENARIO_MAP_DEFAULTS } from "../src/rust/generated/scenarioMaps";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { mountInDom } from "./helpers/domTestHarness";
import { createMockPixiApp, createPixiDomHarness, PixiTestBinder } from "./helpers/pixiDomHarness";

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

describe("Pass 4 Wave 5: Browser performance caches, memoization, and disposal guarantees", () => {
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

  const resetPerfCaches = () => {
    setSoftwareWebGLRendererForTests(null);
    Assets.cache.reset();
    disposeAllTextures();
    disposeHandFrameContexts();
    resetAtlasCache();
    clearCroppedSpriteCache();
    disposeCircularTokenTextures();
    disposeCachedPixiTextTextures();
  };

  beforeEach(resetPerfCaches);
  afterEach(resetPerfCaches);

  it("getRoundedCardTextureAsync pre-crops large sheets off-main-thread, caps SwiftShader height, deduplicates in-flight crops, and zeros backing canvases on dispose", async () => {
    const harness = createPixiDomHarness();
    const prevCreateImageBitmap = globalThis.createImageBitmap;
    const prevImageBitmap = globalThis.ImageBitmap;
    const createdCanvases: HTMLCanvasElement[] = [];
    const createdBitmaps: FakeImageBitmap[] = [];
    let cropCalls = 0;

    const origCreateElement = document.createElement.bind(document);
    const createSpy = spyOn(document, "createElement").mockImplementation(((tag: string) => {
      const el = origCreateElement(tag);
      if (tag === "canvas") {
        const canvas = el as HTMLCanvasElement;
        createdCanvases.push(canvas);
        canvas.getContext = (() => ({
          save: () => {},
          restore: () => {},
          beginPath: () => {},
          moveTo: () => {},
          lineTo: () => {},
          quadraticCurveTo: () => {},
          closePath: () => {},
          clip: () => {},
          drawImage: () => {},
          imageSmoothingEnabled: true,
          imageSmoothingQuality: "high",
        })) as unknown as HTMLCanvasElement["getContext"];
      }
      return el;
    }) as typeof document.createElement);

    const largeSheet = new FakeImageBitmap(7000, 5600);
    const source = new TextureSource({ width: 7000, height: 5600 });
    Object.defineProperty(source, "resource", {
      value: largeSheet,
      configurable: true,
      writable: true,
    });
    const sheetTex = new Texture({ source });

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
          const bmp = new FakeImageBitmap(opts?.resizeWidth ?? 392, opts?.resizeHeight ?? 560);
          createdBitmaps.push(bmp);
          return bmp;
        },
      );

      // Hardware GPU: caps height at MAX_ROUNDED_CARD_HEIGHT (560) and deduplicates concurrent calls.
      setSoftwareWebGLRendererForTests(false);
      const inset = { sx: 20, sy: 28, sw: 960, sh: 1344 };
      const [texA, texB] = await Promise.all([
        getRoundedCardTextureAsync("card:march", sheetTex, inset),
        getRoundedCardTextureAsync("card:march", sheetTex, inset),
      ]);
      expect(cropCalls).toBe(1);
      expect(texA).not.toBeNull();
      expect(texB).toBe(texA);
      expect(isOwnedRoundedCardTexture(texA!)).toBe(true);
      expect(getRoundedCardTextureCacheSize()).toBe(1);
      // Temporary cropped ImageBitmap is closed immediately after canvas clip blit.
      expect(createdBitmaps[0]?.closed).toBe(true);
      expect(createdCanvases[0]?.height).toBe(MAX_ROUNDED_CARD_HEIGHT);

      // Subsequent synchronous lookup returns the exact cached rounded texture in O(1).
      expect(getRoundedCardTexture("card:march", sheetTex, inset)).toBe(texA);

      // Single-key disposal destroys texture and zeros backing canvas pixel buffer.
      disposeRoundedCardTexture("card:march");
      expect(texA!.destroyed).toBe(true);
      expect(createdCanvases[0]?.width).toBe(0);
      expect(createdCanvases[0]?.height).toBe(0);
      expect(getRoundedCardTextureCacheSize()).toBe(0);

      // Software WebGL (SwiftShader): caps height at MAX_ROUNDED_CARD_HEIGHT_SOFTWARE (360) and sets DOM attr.
      setSoftwareWebGLRendererForTests(true);
      expect(installSoftwareWebGLAttribute()).toBe(true);
      expect(document.documentElement.getAttribute("data-software-webgl")).toBe("true");
      const swTex = await getRoundedCardTextureAsync("card:rage", sheetTex, inset);
      expect(swTex).not.toBeNull();
      expect(createdCanvases[1]?.height).toBe(MAX_ROUNDED_CARD_HEIGHT_SOFTWARE);

      // Disposing mid-flight invalidates & closes late ImageBitmap without leaking into cache.
      let resolveLate!: (bmp: FakeImageBitmap) => void;
      Reflect.set(
        globalThis,
        "createImageBitmap",
        () =>
          new Promise<FakeImageBitmap>((resolve) => {
            resolveLate = resolve;
          }),
      );
      const latePromise = getRoundedCardTextureAsync("card:late", sheetTex, inset);
      disposeRoundedCardTextures();
      expect(createdCanvases[1]?.width).toBe(0);
      expect(createdCanvases[1]?.height).toBe(0);
      const lateBmp = new FakeImageBitmap(257, 360);
      resolveLate(lateBmp);
      expect(await latePromise).toBeNull();
      expect(lateBmp.closed).toBe(true);
      expect(getRoundedCardTextureCacheSize()).toBe(0);
    } finally {
      Reflect.set(globalThis, "createImageBitmap", prevCreateImageBitmap);
      Reflect.set(globalThis, "ImageBitmap", prevImageBitmap);
      createSpy.mockRestore();
      sheetTex.destroy(true);
      await harness.cleanup();
    }
  });

  it("getReadyCardTexture returns null on uncached sheet without blocking, while getCachedCardTexture still supports sync fallback", async () => {
    const sheetFile = "atlas/cards/basic_actions.jpg";
    const sheetUrl = `/assets/${sheetFile}`;
    const origFetch = globalThis.fetch;
    globalThis.fetch = (async () =>
      ({
        json: async () => ({
          sheets: {
            basic_actions: {
              file: sheetFile,
              width: 4000,
              height: 2800,
              cols: 4,
              rows: 2,
              cardWidth: 1000,
              cardHeight: 1400,
            },
          },
          cards: {
            basic_actions: { [CARD_MARCH]: { row: 0, col: 0 } },
            advanced_actions: {},
            spells: {},
            artifacts: {},
            wound: {},
          },
          units: { regular: {}, elite: {} },
          tactics: {},
          crystals: {},
        }),
      }) as unknown as Response) as unknown as typeof fetch;

    const sheetTex = new Texture({
      source: Texture.WHITE.source,
      frame: new Rectangle(0, 0, 4000, 2800),
    });
    Assets.cache.set(sheetUrl, sheetTex);

    try {
      await loadAtlas();
      // Sheet is in Assets.cache, but card texture is not yet materialized in textureCache -> null.
      expect(getReadyCardTexture(CARD_MARCH)).toBeNull();
      // Sync fast-path builds & populates textureCache.
      const built = getCachedCardTexture(CARD_MARCH);
      expect(built).not.toBeNull();
      // Now getReadyCardTexture returns the materialized texture in O(1).
      expect(getReadyCardTexture(CARD_MARCH)).toBe(built);
    } finally {
      globalThis.fetch = origFetch;
      Assets.cache.remove(sheetUrl);
      sheetTex.destroy(false);
    }
  });

  it("createCachedPixiLabelSprite deduplicates shared War-Chit label textures across enemies and zeros backing canvases on disposeAllTextures", async () => {
    const harness = createPixiDomHarness();
    const createdCanvases: HTMLCanvasElement[] = [];
    const origCreateElement = document.createElement.bind(document);
    const createSpy = spyOn(document, "createElement").mockImplementation(((tag: string) => {
      const el = origCreateElement(tag);
      if (tag === "canvas") {
        const canvas = el as HTMLCanvasElement;
        createdCanvases.push(canvas);
        canvas.getContext = (() => ({
          font: "",
          fillStyle: "",
          textAlign: "left",
          textBaseline: "middle",
          scale: () => {},
          measureText: (text: string) => ({ width: text.length * 7 }),
          fillText: () => {},
        })) as unknown as HTMLCanvasElement["getContext"];
      }
      return el;
    }) as typeof document.createElement);

    try {
      const a = createCachedPixiLabelSprite({
        text: "Fortified",
        fontFamily: "Spectral",
        fontSize: 12,
        fontWeight: "600",
        fill: 0xf6e6be,
        resolution: 2,
      });
      const b = createCachedPixiLabelSprite({
        text: "Fortified",
        fontFamily: "Spectral",
        fontSize: 12,
        fontWeight: "600",
        fill: 0xf6e6be,
        resolution: 2,
      });
      const c = createCachedPixiLabelSprite({
        text: "Fire Res",
        fontFamily: "Spectral",
        fontSize: 12,
        fontWeight: "600",
        fill: 0xf4c2b2,
        resolution: 2,
      });

      expect(a).not.toBeNull();
      expect(b).not.toBeNull();
      expect(c).not.toBeNull();
      // Identical War-Chit labels share ONE Texture instance (zero redundant GPU uploads).
      expect(a!.sprite.texture).toBe(b!.sprite.texture);
      expect(a!.sprite.texture).not.toBe(c!.sprite.texture);
      expect(getCachedPixiTextTextureCount()).toBe(2);

      // Destroying individual Sprites does not destroy the shared cached texture.
      a!.sprite.destroy();
      expect(b!.sprite.texture.destroyed).toBe(false);
      b!.sprite.destroy();
      c!.sprite.destroy();

      // disposeAllTextures destroys shared text textures and zeros backing canvases.
      disposeAllTextures();
      expect(getCachedPixiTextTextureCount()).toBe(0);
      for (const canvas of createdCanvases) {
        expect(canvas.width).toBe(0);
        expect(canvas.height).toBe(0);
      }
    } finally {
      createSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("PixiEnemyCard reuses precomputedTraitTags and shared War-Chit label textures across multiple enemies", async () => {
    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();
    const origCreateElement = document.createElement.bind(document);
    const createSpy = spyOn(document, "createElement").mockImplementation(((tag: string) => {
      const el = origCreateElement(tag);
      if (tag === "canvas") {
        const canvas = el as HTMLCanvasElement;
        canvas.getContext = (() => ({
          font: "",
          fillStyle: "",
          textAlign: "left",
          textBaseline: "middle",
          scale: () => {},
          measureText: (text: string) => ({ width: text.length * 6.5 }),
          fillText: () => {},
        })) as unknown as HTMLCanvasElement["getContext"];
      }
      return el;
    }) as typeof document.createElement);

    const makeCard = (instanceId: string, x: number): EnemyCardData => ({
      enemy: {
        instanceId,
        enemyId: ENEMY_GUARDSMEN,
        name: "Guardsmen",
        color: "gray",
        attack: 3,
        attackElement: "physical",
        armor: 7,
        effectiveArmor: 7,
        fame: 3,
        resistances: [RESIST_FIRE],
        effectiveResistances: [],
        abilities: [ABILITY_FORTIFIED],
        attacks: null,
        isBlocked: false,
        isDefeated: false,
        isVolkare: false,
        isFactionLeader: false,
      },
      position: { x, y: 180 },
      tokenRadius: 44,
      width: 216,
      isTargeted: false,
      isAtFortifiedSite: true,
      moves: [],
      phase: COMBAT_PHASE_RANGED_SIEGE,
    });

    try {
      const card1 = makeCard("enemy_0", 200);
      const card2 = makeCard("enemy_1", 440);
      const precomputed = getEnemyTraitTags(card1);
      expect(
        estimateEnemyPlateHeight({
          ...card1,
          plateWidth: 216,
          precomputedTraitTags: precomputed,
        }),
      ).toBe(estimateEnemyPlateHeight({ ...card1, plateWidth: 216 }));

      await act(async () => {
        harness.root.render(
          <PixiAppProvider>
            <PixiTestBinder app={app} overlayLayer={overlayLayer}>
              <PixiEnemyCard enemies={[card1, card2]} isNight={false} />
            </PixiTestBinder>
          </PixiAppProvider>,
        );
      });

      // Both enemies share Band 2 ("Fortified ×2", "No Fire Res") + Band 3 ("No Ranged/Siege") -> 3 unique cached textures across 6 sprites!
      expect(getCachedPixiTextTextureCount()).toBe(3);
      const traitSprites: Sprite[] = [];
      const visit = (node: Container) => {
        if (node.label === "trait-badges") {
          for (const child of node.children) {
            if (child instanceof Sprite) traitSprites.push(child);
          }
        }
        for (const child of node.children) {
          if (child instanceof Container) visit(child);
        }
      };
      visit(overlayLayer);
      expect(traitSprites).toHaveLength(4);
      expect(traitSprites[0]!.texture).toBe(traitSprites[2]!.texture);
    } finally {
      createSpy.mockRestore();
      await harness.cleanup();
      overlayLayer.destroy({ children: true });
    }
  });

  it("PixiFloatingHand shares pre-tessellated GraphicsContexts across cards and skips teardown on identical playability", async () => {
    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();
    const stableHand = [CARD_MARCH, CARD_RAGE] as const;
    const stableOnCardClick = () => {};
    const playable = new Map<number, PlayableCard>([
      [
        0,
        {
          cardId: CARD_MARCH,
          name: "March",
          canPlayBasic: true,
          canPlayPowered: false,
          basicEffectDescription: "",
          poweredEffectDescription: "",
          isSpell: false,
          canPlaySideways: true,
          sidewaysOptions: [{ as: "move", value: 1 }],
        },
      ],
      [
        1,
        {
          cardId: CARD_RAGE,
          name: "Rage",
          canPlayBasic: true,
          canPlayPowered: false,
          basicEffectDescription: "",
          poweredEffectDescription: "",
          isSpell: false,
          canPlaySideways: true,
          sidewaysOptions: [{ as: "attack", value: 1 }],
        },
      ],
    ]);

    try {
      disposeHandFrameContexts();
      expect(getHandFrameContextCacheSize()).toBe(0);

      await act(async () => {
        harness.root.render(
          <OverlayProvider>
            <CardInteractionProvider>
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <PixiFloatingHand
                    hand={stableHand}
                    playableCards={playable}
                    selectedIndex={null}
                    onCardClick={stableOnCardClick}
                    viewMode="ready"
                  />
                </PixiTestBinder>
              </PixiAppProvider>
            </CardInteractionProvider>
          </OverlayProvider>,
        );
      });
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });

      // 2 playable cards share the exact same 3 cached GraphicsContexts (rest, hover, staged) — NOT 6!
      expect(getHandFrameContextCacheSize()).toBe(3);

      const handRoot = overlayLayer.children.find((c) => c.label === "floating-hand") as
        | Container
        | undefined;
      expect(handRoot).toBeDefined();
      expect(handRoot!.children).toHaveLength(2);
      const card0Rest = handRoot!.children[0]?.getChildByLabel("card-frame-rest") as Graphics;
      const card1Rest = handRoot!.children[1]?.getChildByLabel("card-frame-rest") as Graphics;
      expect(card0Rest.context).toBe(card1Rest.context);

      // Re-rendering with a brand-new Map having identical playable indices preserves existing card containers.
      const card0ContainerBefore = handRoot!.children[0];
      const clonedPlayable = new Map(playable);
      await act(async () => {
        harness.root.render(
          <OverlayProvider>
            <CardInteractionProvider>
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <PixiFloatingHand
                    hand={stableHand}
                    playableCards={clonedPlayable}
                    selectedIndex={null}
                    onCardClick={stableOnCardClick}
                    viewMode="ready"
                  />
                </PixiTestBinder>
              </PixiAppProvider>
            </CardInteractionProvider>
          </OverlayProvider>,
        );
      });
      expect(handRoot!.children[0]).toBe(card0ContainerBefore);

      disposeHandFrameContexts();
      expect(getHandFrameContextCacheSize()).toBe(0);
    } finally {
      await harness.cleanup();
      overlayLayer.destroy({ children: true });
    }
  });

  it("defaultSettingsFromScenario returns referentially stable objects and ScenarioMapPreview keeps SVG DOM untouched across children/overlay changes", () => {
    const soloDefaults = SCENARIO_MAP_DEFAULTS[SCENARIO_SOLO_CONQUEST];
    expect(soloDefaults).toBeDefined();
    const first = defaultSettingsFromScenario(soloDefaults!);
    const second = defaultSettingsFromScenario(soloDefaults!);
    expect(first).toBe(second);

    const tiles = SCENARIO_MAPS[SCENARIO_SOLO_CONQUEST];
    let renders = 0;
    const dom = mountInDom(
      <Profiler
        id="ScenarioMapPreview"
        onRender={() => {
          renders += 1;
        }}
      >
        <ScenarioMapPreview tiles={tiles} mapShape={MAP_SHAPE_WEDGE}>
          <div data-testid="overlay-a">Overlay A</div>
        </ScenarioMapPreview>
      </Profiler>,
    );

    try {
      const svgBefore = dom.query("svg.setup-adventure__map");
      const firstImageBefore = dom.query("svg.setup-adventure__map image");
      expect(svgBefore).not.toBeNull();
      expect(firstImageBefore).not.toBeNull();
      expect(renders).toBe(1);

      // Re-rendering with unchanged props skips ScenarioMapPreview entirely via React.memo.
      dom.render(
        <Profiler
          id="ScenarioMapPreview"
          onRender={() => {
            renders += 1;
          }}
        >
          <ScenarioMapPreview tiles={tiles} mapShape={MAP_SHAPE_WEDGE}>
            <div data-testid="overlay-b">Overlay B</div>
          </ScenarioMapPreview>
        </Profiler>,
      );

      // Overlay swaps while the memoized inner SVG canvas node & tile images stay identical.
      expect(dom.query('[data-testid="overlay-b"]')).not.toBeNull();
      expect(dom.query("svg.setup-adventure__map")).toBe(svgBefore);
      expect(dom.query("svg.setup-adventure__map image")).toBe(firstImageBefore);
    } finally {
      dom.unmount();
    }
  });

  it("getCircularTokenTexture zeros backing canvas on disposeCircularTokenTextures and uses leaner SwiftShader cap", async () => {
    const harness = createPixiDomHarness();
    const createdCanvases: HTMLCanvasElement[] = [];
    const origCreateElement = document.createElement.bind(document);
    const createSpy = spyOn(document, "createElement").mockImplementation(((tag: string) => {
      const el = origCreateElement(tag);
      if (tag === "canvas") {
        const canvas = el as HTMLCanvasElement;
        createdCanvases.push(canvas);
        canvas.getContext = (() => ({
          save: () => {},
          restore: () => {},
          beginPath: () => {},
          closePath: () => {},
          arc: () => {},
          clip: () => {},
          drawImage: () => {},
          imageSmoothingEnabled: true,
          imageSmoothingQuality: "high",
        })) as unknown as HTMLCanvasElement["getContext"];
      }
      return el;
    }) as typeof document.createElement);

    const srcCanvas = origCreateElement("canvas") as HTMLCanvasElement;
    srcCanvas.width = 512;
    srcCanvas.height = 512;
    const src = new TextureSource({ width: 512, height: 512 });
    Object.defineProperty(src, "resource", { value: srcCanvas, configurable: true, writable: true });
    const srcTex = new Texture({ source: src });

    try {
      setSoftwareWebGLRendererForTests(true);
      const tex = getCircularTokenTexture(srcTex);
      expect(tex).not.toBeNull();
      expect(createdCanvases[0]?.width).toBe(160);
      expect(createdCanvases[0]?.height).toBe(160);

      disposeCircularTokenTextures();
      expect(tex!.destroyed).toBe(true);
      expect(createdCanvases[0]?.width).toBe(0);
      expect(createdCanvases[0]?.height).toBe(0);
    } finally {
      createSpy.mockRestore();
      srcTex.destroy(true);
      await harness.cleanup();
    }
  });
});
