/**
 * Tabletop Background Atmosphere System
 *
 * Prebuilds painterly Day & Night seamless war-table TilingSprites (with a
 * smooth radial gradient fallback before textures decode) and cross-fades
 * sprite alpha instead of recreating full-screen canvas textures each frame.
 * Stays synchronized with both `setNight(isNight)` and the document's
 * `data-time-of-day` attribute so Day↔Night previews and organic night shifts
 * update the Pixi backdrop immediately.
 */

import { Assets, Container, Sprite, Texture, Ticker, TilingSprite } from "pixi.js";
import { TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import { UI_ART } from "../../../../assets/ui";
import { prefersReducedMotion } from "../../../../utils/reducedMotion";

/** Individual dust mote particle */
interface DustMote {
  sprite: Sprite;
  x: number;
  y: number;
  baseX: number;
  baseY: number;
  vx: number;
  vy: number;
  size: number;
  alpha: number;
  maxAlpha: number;
  phase: number;
  phaseSpeed: number;
  driftRadius: number;
  twinklePhase: number;
  twinkleSpeed: number;
  colorIndex: number;
}

/** Day/night color palettes */
interface ColorPalette {
  center: number;
  edge: number;
  dust: number[];
}

const DAY_PALETTE: ColorPalette = {
  center: 0x3b4555,
  edge: 0x1d2431,
  dust: [0xf6f1db, 0xdcdbd0, 0xb8c1cf, 0x9a8150, 0xf0dfb0],
};

const NIGHT_PALETTE: ColorPalette = {
  center: 0x232c4b,
  edge: 0x0e1222,
  dust: [0x9eb0d8, 0x6e7fa8, 0xcfd6e6, 0x5c6b96, 0xdfe6f5],
};

const TIME_OF_DAY_ATTR = "data-time-of-day";
const TABLE_TILE_SCALE = 0.68;
const DUST_TEXTURE_SIZE = 32;
const BLEND_SPEED = 0.0055;

/** Configuration for the atmosphere */
export interface AtmosphereConfig {
  dustCount: number;
}

const DEFAULT_CONFIG: AtmosphereConfig = {
  dustCount: 100,
};

function readDomIsNight(): boolean {
  if (typeof document === "undefined") return false;
  return document.documentElement.getAttribute(TIME_OF_DAY_ATTR) === TIME_OF_DAY_NIGHT;
}

function createGradientCanvas(
  width: number,
  height: number,
  centerColor: number,
  edgeColor: number
): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, width);
  canvas.height = Math.max(1, height);

  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;

  const cx = canvas.width / 2;
  const cy = canvas.height / 2;
  const radius = Math.sqrt(cx * cx + cy * cy);

  const gradient = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius);
  const centerHex = "#" + centerColor.toString(16).padStart(6, "0");
  const edgeHex = "#" + edgeColor.toString(16).padStart(6, "0");

  gradient.addColorStop(0, centerHex);
  gradient.addColorStop(1, edgeHex);

  ctx.fillStyle = gradient;
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  return canvas;
}

const VIGNETTE_TEXTURE_SIZE = 256;

function createVignetteTexture(): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = VIGNETTE_TEXTURE_SIZE;
  canvas.height = VIGNETTE_TEXTURE_SIZE;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const cx = VIGNETTE_TEXTURE_SIZE * 0.44;
    const cy = VIGNETTE_TEXTURE_SIZE * 0.42;
    const radius = Math.SQRT2 * VIGNETTE_TEXTURE_SIZE * 0.72;
    const gradient = ctx.createRadialGradient(cx, cy, radius * 0.18, cx, cy, radius);
    gradient.addColorStop(0, "rgba(255, 240, 206, 0.05)");
    gradient.addColorStop(0.55, "rgba(10, 14, 24, 0.10)");
    gradient.addColorStop(1, "rgba(4, 6, 14, 0.56)");
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, VIGNETTE_TEXTURE_SIZE, VIGNETTE_TEXTURE_SIZE);
  }
  return Texture.from(canvas, true);
}

function createDustMoteTexture(): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = DUST_TEXTURE_SIZE;
  canvas.height = DUST_TEXTURE_SIZE;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const half = DUST_TEXTURE_SIZE / 2;
    const gradient = ctx.createRadialGradient(half, half, 0, half, half, half);
    gradient.addColorStop(0, "rgba(255, 255, 255, 1)");
    gradient.addColorStop(0.45, "rgba(255, 255, 255, 0.95)");
    gradient.addColorStop(0.55, "rgba(255, 255, 255, 0.3)");
    gradient.addColorStop(1, "rgba(255, 255, 255, 0)");
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, DUST_TEXTURE_SIZE, DUST_TEXTURE_SIZE);
  }
  return Texture.from(canvas, true);
}

export class BackgroundAtmosphere {
  private container: Container;
  private surfaceContainer: Container;
  private dayGradientSprite: Sprite | null = null;
  private nightGradientSprite: Sprite | null = null;
  private dayTileSprite: TilingSprite | null = null;
  private nightTileSprite: TilingSprite | null = null;
  private vignetteSprite: Sprite | null = null;
  private dustContainer: Container;
  private dustTexture: Texture | null = null;
  private dustMotes: DustMote[] = [];
  private config: AtmosphereConfig;
  private width: number = 0;
  private height: number = 0;
  private tickerCallback: ((ticker: Ticker) => void) | null = null;
  private domObserver: MutationObserver | null = null;
  private isDestroyed = false;

  // Day/night blending (0 = full day, 1 = full night)
  private nightBlend: number = 0;
  private targetNightBlend: number = 0;

  constructor(config: Partial<AtmosphereConfig> = {}) {
    this.config = { ...DEFAULT_CONFIG, ...config };

    this.container = new Container();
    this.container.label = "background-atmosphere";

    this.surfaceContainer = new Container();
    this.surfaceContainer.label = "table-surface-layers";
    this.surfaceContainer.eventMode = "none";
    this.surfaceContainer.interactiveChildren = false;
    this.container.addChild(this.surfaceContainer);

    this.dustContainer = new Container();
    this.dustContainer.label = "dust-motes";
    this.dustContainer.eventMode = "none";
    this.dustContainer.interactiveChildren = false;
    this.container.addChild(this.dustContainer);
  }

  getContainer(): Container {
    return this.container;
  }

  initialize(width: number, height: number): void {
    this.width = width;
    this.height = height;

    const initialNight = readDomIsNight();
    this.targetNightBlend = initialNight ? 1 : 0;
    this.nightBlend = this.targetNightBlend;

    this.rebuildSurfaceFallbacks();
    this.syncSurfaceAlphas();
    this.spawnDustMotes();
    this.observeDomTimeOfDay();
    void this.loadTableTextures();
  }

  resize(width: number, height: number): void {
    this.width = width;
    this.height = height;

    this.rebuildSurfaceFallbacks();
    if (this.dayTileSprite) {
      this.dayTileSprite.width = width;
      this.dayTileSprite.height = height;
    }
    if (this.nightTileSprite) {
      this.nightTileSprite.width = width;
      this.nightTileSprite.height = height;
    }
    this.syncSurfaceAlphas();

    this.clearDustSprites();
    this.spawnDustMotes();
  }

  /** Set day/night state (transitions smoothly via alpha cross-fade) */
  setNight(isNight: boolean): void {
    this.targetNightBlend = isNight ? 1 : 0;
    if (prefersReducedMotion()) {
      this.nightBlend = this.targetNightBlend;
      this.syncSurfaceAlphas();
      this.updateDustTints();
    }
  }

  private observeDomTimeOfDay(): void {
    if (this.domObserver || typeof MutationObserver === "undefined" || typeof document === "undefined") {
      return;
    }
    this.domObserver = new MutationObserver(() => {
      if (!this.isDestroyed) {
        this.setNight(readDomIsNight());
      }
    });
    this.domObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: [TIME_OF_DAY_ATTR],
    });
  }

  private async loadTableTextures(): Promise<void> {
    try {
      const [dayTex, nightTex] = await Promise.all([
        Assets.load<Texture>(UI_ART.tableSurfaceDay),
        Assets.load<Texture>(UI_ART.tableSurfaceNight),
      ]);
      if (this.isDestroyed || this.surfaceContainer.destroyed) return;

      if (!this.dayTileSprite) {
        const dayTile = new TilingSprite({
          texture: dayTex,
          width: this.width,
          height: this.height,
        });
        dayTile.label = "table-surface-day";
        dayTile.tileScale.set(TABLE_TILE_SCALE);
        this.dayTileSprite = dayTile;
        this.surfaceContainer.addChild(dayTile);
      }
      if (!this.nightTileSprite) {
        const nightTile = new TilingSprite({
          texture: nightTex,
          width: this.width,
          height: this.height,
        });
        nightTile.label = "table-surface-night";
        nightTile.tileScale.set(TABLE_TILE_SCALE);
        this.nightTileSprite = nightTile;
        this.surfaceContainer.addChild(nightTile);
      }
      if (this.vignetteSprite && !this.vignetteSprite.destroyed) {
        this.surfaceContainer.setChildIndex(
          this.vignetteSprite,
          this.surfaceContainer.children.length - 1
        );
      }
      this.destroyFallbackGradients();
      this.syncSurfaceAlphas();
    } catch {
      // Fall back cleanly to the prebuilt Day/Night radial gradients.
    }
  }

  private destroyFallbackGradients(): void {
    if (this.dayGradientSprite) {
      this.dayGradientSprite.destroy({ texture: true, textureSource: true });
      this.dayGradientSprite = null;
    }
    if (this.nightGradientSprite) {
      this.nightGradientSprite.destroy({ texture: true, textureSource: true });
      this.nightGradientSprite = null;
    }
  }

  private rebuildSurfaceFallbacks(): void {
    const hasBothTiles = Boolean(this.dayTileSprite && this.nightTileSprite);
    if (!hasBothTiles) {
      this.destroyFallbackGradients();
      const dayTex = Texture.from(
        createGradientCanvas(this.width, this.height, DAY_PALETTE.center, DAY_PALETTE.edge),
        true
      );
      const nightTex = Texture.from(
        createGradientCanvas(this.width, this.height, NIGHT_PALETTE.center, NIGHT_PALETTE.edge),
        true
      );

      this.dayGradientSprite = new Sprite(dayTex);
      this.dayGradientSprite.label = "gradient";
      this.nightGradientSprite = new Sprite(nightTex);
      this.nightGradientSprite.label = "gradient-night";

      this.surfaceContainer.addChildAt(this.nightGradientSprite, 0);
      this.surfaceContainer.addChildAt(this.dayGradientSprite, 0);
    }

    if (!this.vignetteSprite || this.vignetteSprite.destroyed) {
      this.vignetteSprite = new Sprite(createVignetteTexture());
      this.vignetteSprite.label = "table-vignette";
      this.surfaceContainer.addChild(this.vignetteSprite);
    }
    this.vignetteSprite.width = Math.max(1, this.width);
    this.vignetteSprite.height = Math.max(1, this.height);
  }

  private syncSurfaceAlphas(): void {
    const t = Math.max(0, Math.min(1, this.nightBlend));
    const hasBothTiles = Boolean(this.dayTileSprite && this.nightTileSprite);
    if (this.dayGradientSprite && !this.dayGradientSprite.destroyed) {
      const alpha = this.dayTileSprite ? 0 : 1 - (t === 1 && this.nightGradientSprite ? 1 : 0);
      this.dayGradientSprite.alpha = alpha;
      this.dayGradientSprite.visible = alpha > 0;
    }
    if (this.nightGradientSprite && !this.nightGradientSprite.destroyed) {
      const alpha = this.nightTileSprite ? 0 : t;
      this.nightGradientSprite.alpha = alpha;
      this.nightGradientSprite.visible = alpha > 0;
    }
    if (this.dayTileSprite && !this.dayTileSprite.destroyed) {
      const alpha = hasBothTiles && t >= 1 ? 0 : 1;
      this.dayTileSprite.alpha = alpha;
      this.dayTileSprite.visible = alpha > 0;
    }
    if (this.nightTileSprite && !this.nightTileSprite.destroyed) {
      this.nightTileSprite.alpha = t;
      this.nightTileSprite.visible = t > 0;
    }
    if (this.vignetteSprite && !this.vignetteSprite.destroyed) {
      const alpha = 0.72 + t * 0.28;
      this.vignetteSprite.alpha = alpha;
      this.vignetteSprite.visible = alpha > 0;
    }
  }

  private getCurrentPalette(): ColorPalette {
    const t = this.nightBlend;
    return {
      center: this.lerpColor(DAY_PALETTE.center, NIGHT_PALETTE.center, t),
      edge: this.lerpColor(DAY_PALETTE.edge, NIGHT_PALETTE.edge, t),
      dust: DAY_PALETTE.dust.map((dayColor, i) =>
        this.lerpColor(dayColor, NIGHT_PALETTE.dust[i] ?? dayColor, t)
      ),
    };
  }

  private updateDustTints(): void {
    const palette = this.getCurrentPalette();
    for (const mote of this.dustMotes) {
      mote.sprite.tint = palette.dust[mote.colorIndex] ?? palette.dust[0] ?? 0xffffff;
    }
  }

  private clearDustSprites(): void {
    for (const mote of this.dustMotes) {
      if (!mote.sprite.destroyed) {
        mote.sprite.destroy();
      }
    }
    this.dustContainer.removeChildren();
    this.dustMotes = [];
  }

  private spawnDustMotes(): void {
    const palette = this.getCurrentPalette();
    if (!this.dustTexture) {
      this.dustTexture = createDustMoteTexture();
    }

    for (let i = 0; i < this.config.dustCount; i++) {
      const x = Math.random() * this.width;
      const y = Math.random() * this.height;
      const size = 1 + Math.random() * 3;
      const maxAlpha = 0.1 + Math.random() * 0.28;
      const colorIndex = i % palette.dust.length;
      const color = palette.dust[colorIndex] ?? palette.dust[0] ?? 0xffffff;
      const alpha = maxAlpha * Math.random();

      const sprite = new Sprite(this.dustTexture);
      sprite.anchor.set(0.5);
      sprite.position.set(x, y);
      const diameter = size * 4;
      sprite.width = diameter;
      sprite.height = diameter;
      sprite.tint = color;
      sprite.alpha = alpha;
      this.dustContainer.addChild(sprite);

      this.dustMotes.push({
        sprite,
        x,
        y,
        baseX: x,
        baseY: y,
        vx: (Math.random() - 0.5) * 0.1,
        vy: (Math.random() - 0.5) * 0.06 - 0.02,
        size,
        alpha,
        maxAlpha,
        phase: Math.random() * Math.PI * 2,
        phaseSpeed: 0.0003 + Math.random() * 0.0008,
        driftRadius: 40 + Math.random() * 60,
        twinklePhase: Math.random() * Math.PI * 2,
        twinkleSpeed: 0.001 + Math.random() * 0.002,
        colorIndex,
      });
    }
  }

  attach(ticker: Ticker): void {
    this.tickerCallback = (t: Ticker) => this.update(t.deltaMS);
    ticker.add(this.tickerCallback);
  }

  detach(ticker: Ticker): void {
    if (this.tickerCallback) {
      try {
        ticker.remove(this.tickerCallback);
      } catch {
        // Ticker may be in an invalid state during HMR - ignore cleanup errors
      }
      this.tickerCallback = null;
    }
  }

  private update(deltaMs: number): void {
    let paletteChanged = false;
    if (Math.abs(this.nightBlend - this.targetNightBlend) > 0.002) {
      const step = Math.min(1, BLEND_SPEED * deltaMs);
      this.nightBlend += (this.targetNightBlend - this.nightBlend) * step;
      if (Math.abs(this.nightBlend - this.targetNightBlend) <= 0.002) {
        this.nightBlend = this.targetNightBlend;
      }
      this.syncSurfaceAlphas();
      paletteChanged = true;
    }

    if (prefersReducedMotion()) {
      if (paletteChanged) this.updateDustTints();
      return;
    }

    const palette = paletteChanged ? this.getCurrentPalette() : null;

    for (const mote of this.dustMotes) {
      mote.phase += mote.phaseSpeed * deltaMs;
      mote.twinklePhase += mote.twinkleSpeed * deltaMs;

      const wobbleX = Math.sin(mote.phase) * 0.4;
      const wobbleY = Math.cos(mote.phase * 0.7) * 0.25;

      mote.x += (mote.vx + wobbleX) * deltaMs * 0.016;
      mote.y += (mote.vy + wobbleY) * deltaMs * 0.016;

      const dx = mote.x - mote.baseX;
      const dy = mote.y - mote.baseY;
      const dist = Math.sqrt(dx * dx + dy * dy);

      if (dist > mote.driftRadius) {
        const pullStrength = 0.00008 * deltaMs;
        mote.vx -= dx * pullStrength;
        mote.vy -= dy * pullStrength;
      }

      if (mote.x < -10) {
        mote.x = this.width + 10;
        mote.baseX = mote.x;
      }
      if (mote.x > this.width + 10) {
        mote.x = -10;
        mote.baseX = mote.x;
      }
      if (mote.y < -10) {
        mote.y = this.height + 10;
        mote.baseY = mote.y;
      }
      if (mote.y > this.height + 10) {
        mote.y = -10;
        mote.baseY = mote.y;
      }

      const twinkle = 0.6 + 0.4 * Math.sin(mote.twinklePhase);
      mote.alpha = mote.maxAlpha * twinkle;

      mote.sprite.position.set(mote.x, mote.y);
      mote.sprite.alpha = mote.alpha;
      if (palette) {
        mote.sprite.tint = palette.dust[mote.colorIndex] ?? palette.dust[0] ?? 0xffffff;
      }
    }
  }

  private lerpColor(color1: number, color2: number, t: number): number {
    const r1 = (color1 >> 16) & 0xff;
    const g1 = (color1 >> 8) & 0xff;
    const b1 = color1 & 0xff;

    const r2 = (color2 >> 16) & 0xff;
    const g2 = (color2 >> 8) & 0xff;
    const b2 = color2 & 0xff;

    const r = Math.round(r1 + (r2 - r1) * t);
    const g = Math.round(g1 + (g2 - g1) * t);
    const b = Math.round(b1 + (b2 - b1) * t);

    return (r << 16) | (g << 8) | b;
  }

  destroy(): void {
    this.isDestroyed = true;
    this.domObserver?.disconnect();
    this.domObserver = null;
    this.clearDustSprites();
    if (this.dustTexture) {
      this.dustTexture.destroy(true);
      this.dustTexture = null;
    }
    if (this.dayGradientSprite) {
      this.dayGradientSprite.destroy({ texture: true, textureSource: true });
      this.dayGradientSprite = null;
    }
    if (this.nightGradientSprite) {
      this.nightGradientSprite.destroy({ texture: true, textureSource: true });
      this.nightGradientSprite = null;
    }
    if (this.vignetteSprite) {
      this.vignetteSprite.destroy({ texture: true, textureSource: true });
      this.vignetteSprite = null;
    }
    if (this.dayTileSprite) {
      this.dayTileSprite.destroy({ texture: false });
      this.dayTileSprite = null;
    }
    if (this.nightTileSprite) {
      this.nightTileSprite.destroy({ texture: false });
      this.nightTileSprite = null;
    }
    this.container.destroy({ children: true });
  }
}
