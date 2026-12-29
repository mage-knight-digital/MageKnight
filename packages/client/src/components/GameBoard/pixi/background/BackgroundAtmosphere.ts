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
  center: 0x2c374b,
  edge: 0x18202e,
  dust: [0xf5df9f, 0xe8cc7d, 0xf6f1db, 0xcda75d, 0xf2e2b6],
};

const NIGHT_PALETTE: ColorPalette = {
  center: 0x161f3a,
  edge: 0x090d1b,
  dust: [0xc8e0ff, 0x9bb8e8, 0xe8f2ff, 0x80b2de, 0xd8ebff],
};

const TIME_OF_DAY_ATTR = "data-time-of-day";
const TABLE_TILE_SCALE = 1;
const DUST_TEXTURE_SIZE = 32;
const TRANSITION_DURATION_MS = 240;
/** Ambient dust drifts ~3px/s; updating at 30fps halves active GPU redraws with zero visual loss. */
const AMBIENT_DUST_STEP_MS = 32;
/** Pause ambient dust after brief tabletop inactivity so idle WebGL draw calls drop to 0/sec. */
export const IDLE_DUST_SLEEP_MS = 350;

export interface SetNightOptions {
  readonly immediate?: boolean;
}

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

function createAtmosphereLightingCanvas(isNight: boolean): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = VIGNETTE_TEXTURE_SIZE;
  canvas.height = VIGNETTE_TEXTURE_SIZE;
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;

  const size = VIGNETTE_TEXTURE_SIZE;
  if (isNight) {
    // Deep nocturnal indigo glaze so Night shifts the entire Pixi canvas cleanly into moonlight.
    ctx.fillStyle = "rgba(13, 19, 38, 0.44)";
    ctx.fillRect(0, 0, size, size);

    // Cool top-left moonlight key matching Art Bible Section 3 (rgb(142 174 238 / 0.16)).
    const moonKey = ctx.createRadialGradient(
      size * 0.14,
      size * 0.14,
      0,
      size * 0.14,
      size * 0.14,
      size * 0.85
    );
    moonKey.addColorStop(0, "rgba(142, 174, 238, 0.2)");
    moonKey.addColorStop(0.55, "rgba(86, 118, 190, 0.06)");
    moonKey.addColorStop(1, "rgba(6, 10, 24, 0)");
    ctx.fillStyle = moonKey;
    ctx.fillRect(0, 0, size, size);

    // Deep obsidian moonlit edge vignette.
    const vignette = ctx.createRadialGradient(
      size * 0.46,
      size * 0.44,
      size * 0.22,
      size * 0.48,
      size * 0.48,
      Math.SQRT2 * size * 0.66
    );
    vignette.addColorStop(0, "rgba(0, 0, 0, 0)");
    vignette.addColorStop(0.58, "rgba(6, 10, 24, 0.22)");
    vignette.addColorStop(1, "rgba(3, 5, 14, 0.74)");
    ctx.fillStyle = vignette;
    ctx.fillRect(0, 0, size, size);
  } else {
    // Warm top-left candlelit key light matching Art Bible Section 3 (rgb(212 170 96 / 0.14)).
    const candleKey = ctx.createRadialGradient(
      size * 0.14,
      size * 0.14,
      0,
      size * 0.14,
      size * 0.14,
      size * 0.82
    );
    candleKey.addColorStop(0, "rgba(212, 170, 96, 0.15)");
    candleKey.addColorStop(0.55, "rgba(154, 129, 80, 0.04)");
    candleKey.addColorStop(1, "rgba(0, 0, 0, 0)");
    ctx.fillStyle = candleKey;
    ctx.fillRect(0, 0, size, size);

    // Subtle cool-charcoal lower-right falloff.
    const vignette = ctx.createRadialGradient(
      size * 0.44,
      size * 0.42,
      size * 0.24,
      size * 0.46,
      size * 0.46,
      Math.SQRT2 * size * 0.68
    );
    vignette.addColorStop(0, "rgba(255, 244, 214, 0.03)");
    vignette.addColorStop(0.6, "rgba(10, 14, 24, 0.12)");
    vignette.addColorStop(1, "rgba(5, 8, 16, 0.54)");
    ctx.fillStyle = vignette;
    ctx.fillRect(0, 0, size, size);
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
  lightingCanvas: HTMLCanvasElement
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

  ctx.drawImage(lightingCanvas, 0, 0, canvas.width, canvas.height);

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
  private dayLightingCanvas: HTMLCanvasElement | null = null;
  private nightLightingCanvas: HTMLCanvasElement | null = null;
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
  private dustAccumMs: number = 0;
  private idleElapsedMs: number = 0;
  private activityHandler: (() => void) | null = null;
  private dayBackdropBuilt = false;
  private nightBackdropBuilt = false;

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
    this.attachActivityListeners();
    this.markActive();
    void this.loadTableTextures();
  }

  /** Wake ambient dust drift after user interaction or camera/state activity. */
  markActive(): void {
    this.idleElapsedMs = 0;
  }

  private attachActivityListeners(): void {
    if (this.activityHandler || typeof window === "undefined") return;
    const wake = () => {
      this.idleElapsedMs = 0;
    };
    this.activityHandler = wake;
    window.addEventListener("pointermove", wake, { passive: true });
    window.addEventListener("pointerdown", wake, { passive: true });
    window.addEventListener("wheel", wake, { passive: true });
    window.addEventListener("keydown", wake, { passive: true });
  }

  private detachActivityListeners(): void {
    if (!this.activityHandler || typeof window === "undefined") return;
    const wake = this.activityHandler;
    window.removeEventListener("pointermove", wake);
    window.removeEventListener("pointerdown", wake);
    window.removeEventListener("wheel", wake);
    window.removeEventListener("keydown", wake);
    this.activityHandler = null;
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
    this.markActive();

    this.rebuildCompositedBackdrops();
    this.syncSurfaceAlphas();

    this.clearDustSprites();
    this.spawnDustMotes();
  }

  getNightBlend(): number {
    return this.nightBlend;
  }

  getTargetNightBlend(): number {
    return this.targetNightBlend;
  }

  /** Set day/night state (cross-fades smoothly, or snaps immediately in reduced motion / software WebGL / initial sync). */
  setNight(isNight: boolean, options?: SetNightOptions): void {
    this.targetNightBlend = isNight ? 1 : 0;
    this.markActive();
    if (options?.immediate || prefersReducedMotion() || isSoftwareWebGLRenderer()) {
      this.nightBlend = this.targetNightBlend;
      this.syncSurfaceAlphas();
      this.updateDustTints();
    } else if (this.targetNightBlend > 0 && !this.nightBackdropBuilt) {
      this.ensureNightBackdropTexture();
    } else if (this.targetNightBlend < 1 && !this.dayBackdropBuilt) {
      this.ensureDayBackdropTexture();
    }
  }

  private observeDomTimeOfDay(): void {
    if (this.domObserver || typeof MutationObserver === "undefined" || typeof document === "undefined") {
      return;
    }
    this.domObserver = new MutationObserver(() => {
      if (!this.isDestroyed) {
        const nextIsNight = readDomIsNight();
        // Snap immediately when DOM attribute is toggled directly while no ticker step has run yet
        // or when reduced-motion / software WebGL is active.
        this.setNight(nextIsNight, { immediate: !this.tickerCallback });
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
      const destroyTex = this.dayBackdropBuilt;
      this.dayBackdropSprite.destroy(destroyTex ? { texture: true, textureSource: true } : undefined);
      this.dayBackdropSprite = null;
    }
    if (this.nightBackdropSprite) {
      const destroyTex = this.nightBackdropBuilt;
      this.nightBackdropSprite.destroy(destroyTex ? { texture: true, textureSource: true } : undefined);
      this.nightBackdropSprite = null;
    }
    this.dayBackdropBuilt = false;
    this.nightBackdropBuilt = false;
  }

  private ensureDayBackdropTexture(): void {
    if (this.dayBackdropBuilt || !this.dayBackdropSprite || this.dayBackdropSprite.destroyed) return;
    if (!this.dayLightingCanvas) {
      this.dayLightingCanvas = createAtmosphereLightingCanvas(false);
    }
    this.dayBackdropSprite.texture = Texture.from(
      createCompositedBackdropCanvas(
        this.width,
        this.height,
        this.dayTileTexture,
        DAY_PALETTE,
        this.dayLightingCanvas
      ),
      true
    );
    this.dayBackdropBuilt = true;
  }

  private ensureNightBackdropTexture(): void {
    if (this.nightBackdropBuilt || !this.nightBackdropSprite || this.nightBackdropSprite.destroyed) return;
    if (!this.nightLightingCanvas) {
      this.nightLightingCanvas = createAtmosphereLightingCanvas(true);
    }
    this.nightBackdropSprite.texture = Texture.from(
      createCompositedBackdropCanvas(
        this.width,
        this.height,
        this.nightTileTexture,
        NIGHT_PALETTE,
        this.nightLightingCanvas
      ),
      true
    );
    this.nightBackdropBuilt = true;
  }

  private rebuildCompositedBackdrops(): void {
    this.destroyBackdropSprites();

    // Keep both sprite children present ("gradient" and "gradient-night") while
    // compositing only the active time-of-day canvas eagerly; the opposite backdrop
    // is built lazily on first Day↔Night shift (halving startup & resize upload work).
    this.dayBackdropSprite = new Sprite(Texture.EMPTY);
    this.dayBackdropSprite.label = "gradient";
    this.nightBackdropSprite = new Sprite(Texture.EMPTY);
    this.nightBackdropSprite.label = "gradient-night";

    if (this.nightBlend < 1 || this.targetNightBlend < 1) {
      this.ensureDayBackdropTexture();
    }
    if (this.nightBlend > 0 || this.targetNightBlend > 0) {
      this.ensureNightBackdropTexture();
    }

    this.surfaceContainer.addChild(this.dayBackdropSprite);
    this.surfaceContainer.addChild(this.nightBackdropSprite);
  }

  private syncSurfaceAlphas(): void {
    const t = Math.max(0, Math.min(1, this.nightBlend));
    if (this.dayBackdropSprite && !this.dayBackdropSprite.destroyed) {
      const showDay = t < 1;
      if (showDay && !this.dayBackdropBuilt) {
        this.ensureDayBackdropTexture();
      }
      this.dayBackdropSprite.alpha = showDay ? 1 : 0;
      this.dayBackdropSprite.visible = showDay;
    }
    if (this.nightBackdropSprite && !this.nightBackdropSprite.destroyed) {
      const showNight = t > 0;
      if (showNight && !this.nightBackdropBuilt) {
        this.ensureNightBackdropTexture();
      }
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
    if (this.nightBlend !== this.targetNightBlend) {
      const maxDelta = Math.max(0, deltaMs) / TRANSITION_DURATION_MS;
      const diff = this.targetNightBlend - this.nightBlend;
      if (Math.abs(diff) <= maxDelta || prefersReducedMotion() || isSoftwareWebGLRenderer()) {
        this.nightBlend = this.targetNightBlend;
      } else {
        this.nightBlend += Math.sign(diff) * maxDelta;
      }
      this.syncSurfaceAlphas();
      paletteChanged = true;
    }

    if (prefersReducedMotion() || isSoftwareWebGLRenderer()) {
      if (paletteChanged) this.updateDustTints();
      return;
    }

    // Skip ambient dust math completely while the backdrop is hidden (e.g. during combat).
    if (!this.container.visible) {
      if (paletteChanged) this.updateDustTints();
      return;
    }

    // Demand-driven idle sleep: pause ambient dust drift after sustained inactivity
    // so idle tabletop WebGL draw calls drop to 0/sec even on Hardware GPUs.
    if (!paletteChanged) {
      this.idleElapsedMs += Math.max(0, deltaMs);
      if (this.idleElapsedMs >= IDLE_DUST_SLEEP_MS) {
        this.dustAccumMs = 0;
        return;
      }
    }

    this.dustAccumMs += deltaMs;
    if (!paletteChanged && this.dustAccumMs < AMBIENT_DUST_STEP_MS) {
      return;
    }
    const stepMs = this.dustAccumMs;
    this.dustAccumMs = 0;

    const palette = paletteChanged ? this.getCurrentPalette() : null;

    for (const mote of this.dustMotes) {
      mote.phase += mote.phaseSpeed * stepMs;
      mote.twinklePhase += mote.twinkleSpeed * stepMs;

      const wobbleX = Math.sin(mote.phase) * 0.4;
      const wobbleY = Math.cos(mote.phase * 0.7) * 0.25;

      mote.x += (mote.vx + wobbleX) * stepMs * 0.016;
      mote.y += (mote.vy + wobbleY) * stepMs * 0.016;

      const dx = mote.x - mote.baseX;
      const dy = mote.y - mote.baseY;
      const dist = Math.sqrt(dx * dx + dy * dy);

      if (dist > mote.driftRadius) {
        const pullStrength = 0.00008 * stepMs;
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
    this.detachActivityListeners();
    this.domObserver?.disconnect();
    this.domObserver = null;
    this.clearDustSprites();
    if (this.dustTexture) {
      this.dustTexture.destroy(true);
      this.dustTexture = null;
    }
    this.destroyBackdropSprites();
    if (this.dayLightingCanvas) {
      this.dayLightingCanvas.width = 0;
      this.dayLightingCanvas.height = 0;
      this.dayLightingCanvas = null;
    }
    if (this.nightLightingCanvas) {
      this.nightLightingCanvas.width = 0;
      this.nightLightingCanvas.height = 0;
      this.nightLightingCanvas = null;
    }
    this.dayTileTexture = null;
    this.nightTileTexture = null;
    this.container.destroy({ children: true });
  }
}
