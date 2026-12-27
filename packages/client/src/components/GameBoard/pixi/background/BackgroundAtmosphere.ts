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

import { Assets, Container, Sprite, Texture, Ticker } from "pixi.js";
import { TIME_OF_DAY_NIGHT } from "@mage-knight/shared";
import { UI_ART } from "../../../../assets/ui";
import { prefersReducedMotion } from "../../../../utils/reducedMotion";
import { isSoftwareWebGLRenderer } from "../../../../utils/webglCapabilities";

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
const DAY_VIGNETTE_ALPHA = 0.72;
const NIGHT_VIGNETTE_ALPHA = 1.0;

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

const VIGNETTE_TEXTURE_SIZE = 256;

function createVignetteCanvas(): HTMLCanvasElement {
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
  return canvas;
}

function getDrawableDimensions(source: unknown): { width: number; height: number } | null {
  if (!source || typeof source !== "object") return null;
  if (typeof ImageBitmap !== "undefined" && source instanceof ImageBitmap) {
    return source.width > 0 && source.height > 0
      ? { width: source.width, height: source.height }
      : null;
  }
  if (typeof HTMLImageElement !== "undefined" && source instanceof HTMLImageElement) {
    return source.complete && source.naturalWidth > 0 && source.naturalHeight > 0
      ? { width: source.naturalWidth, height: source.naturalHeight }
      : null;
  }
  if (typeof HTMLCanvasElement !== "undefined" && source instanceof HTMLCanvasElement) {
    return source.width > 0 && source.height > 0
      ? { width: source.width, height: source.height }
      : null;
  }
  if (typeof OffscreenCanvas !== "undefined" && source instanceof OffscreenCanvas) {
    return source.width > 0 && source.height > 0
      ? { width: source.width, height: source.height }
      : null;
  }
  return null;
}

function createCompositedBackdropCanvas(
  width: number,
  height: number,
  tileTexture: Texture | null,
  palette: ColorPalette,
  vignetteCanvas: HTMLCanvasElement,
  vignetteAlpha: number
): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));

  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;

  const resource = tileTexture?.source?.resource;
  const dims = getDrawableDimensions(resource);
  if (resource && dims) {
    const tileW = Math.max(1, dims.width * TABLE_TILE_SCALE);
    const tileH = Math.max(1, dims.height * TABLE_TILE_SCALE);
    const drawable = resource as CanvasImageSource;
    for (let y = 0; y < canvas.height; y += tileH) {
      for (let x = 0; x < canvas.width; x += tileW) {
        ctx.drawImage(drawable, x, y, tileW, tileH);
      }
    }
  } else {
    const cx = canvas.width / 2;
    const cy = canvas.height / 2;
    const radius = Math.sqrt(cx * cx + cy * cy);
    const gradient = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius);
    gradient.addColorStop(0, "#" + palette.center.toString(16).padStart(6, "0"));
    gradient.addColorStop(1, "#" + palette.edge.toString(16).padStart(6, "0"));
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, canvas.width, canvas.height);
  }

  ctx.save();
  ctx.globalAlpha = vignetteAlpha;
  ctx.drawImage(vignetteCanvas, 0, 0, canvas.width, canvas.height);
  ctx.restore();

  return canvas;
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
  private dayBackdropSprite: Sprite | null = null;
  private nightBackdropSprite: Sprite | null = null;
  // Borrowed from Pixi Assets cache — never destroyed by this class.
  private dayTileTexture: Texture | null = null;
  private nightTileTexture: Texture | null = null;
  private vignetteCanvas: HTMLCanvasElement | null = null;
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

    this.rebuildCompositedBackdrops();
    this.syncSurfaceAlphas();
    this.spawnDustMotes();
    this.observeDomTimeOfDay();
    void this.loadTableTextures();
  }

  resize(width: number, height: number): void {
    if (
      width === this.width &&
      height === this.height &&
      this.dayBackdropSprite &&
      this.nightBackdropSprite
    ) {
      return;
    }
    this.width = width;
    this.height = height;

    this.rebuildCompositedBackdrops();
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

      this.dayTileTexture = dayTex;
      this.nightTileTexture = nightTex;
      this.rebuildCompositedBackdrops();
      this.syncSurfaceAlphas();
    } catch {
      // Keep the pre-composited Day/Night radial gradient backdrops.
    }
  }

  private destroyBackdropSprites(): void {
    if (this.dayBackdropSprite) {
      this.dayBackdropSprite.destroy({ texture: true, textureSource: true });
      this.dayBackdropSprite = null;
    }
    if (this.nightBackdropSprite) {
      this.nightBackdropSprite.destroy({ texture: true, textureSource: true });
      this.nightBackdropSprite = null;
    }
  }

  private rebuildCompositedBackdrops(): void {
    if (!this.vignetteCanvas) {
      this.vignetteCanvas = createVignetteCanvas();
    }
    this.destroyBackdropSprites();

    const dayTex = Texture.from(
      createCompositedBackdropCanvas(
        this.width,
        this.height,
        this.dayTileTexture,
        DAY_PALETTE,
        this.vignetteCanvas,
        DAY_VIGNETTE_ALPHA
      ),
      true
    );
    const nightTex = Texture.from(
      createCompositedBackdropCanvas(
        this.width,
        this.height,
        this.nightTileTexture,
        NIGHT_PALETTE,
        this.vignetteCanvas,
        NIGHT_VIGNETTE_ALPHA
      ),
      true
    );

    // Keep "gradient" label for backdrop texture-ownership checks.
    this.dayBackdropSprite = new Sprite(dayTex);
    this.dayBackdropSprite.label = "gradient";
    this.nightBackdropSprite = new Sprite(nightTex);
    this.nightBackdropSprite.label = "gradient-night";

    this.surfaceContainer.addChild(this.dayBackdropSprite);
    this.surfaceContainer.addChild(this.nightBackdropSprite);
  }

  private syncSurfaceAlphas(): void {
    const t = Math.max(0, Math.min(1, this.nightBlend));
    if (this.dayBackdropSprite && !this.dayBackdropSprite.destroyed) {
      const showDay = t < 1;
      this.dayBackdropSprite.alpha = showDay ? 1 : 0;
      this.dayBackdropSprite.visible = showDay;
    }
    if (this.nightBackdropSprite && !this.nightBackdropSprite.destroyed) {
      const showNight = t > 0;
      this.nightBackdropSprite.alpha = t;
      this.nightBackdropSprite.visible = showNight;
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

    if (prefersReducedMotion() || isSoftwareWebGLRenderer()) {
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
    this.destroyBackdropSprites();
    if (this.vignetteCanvas) {
      this.vignetteCanvas.width = 0;
      this.vignetteCanvas.height = 0;
      this.vignetteCanvas = null;
    }
    this.dayTileTexture = null;
    this.nightTileTexture = null;
    this.container.destroy({ children: true });
  }
}
