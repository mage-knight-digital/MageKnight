/**
 * Procedural Background Atmosphere System
 *
 * Uses canvas gradient (smooth, no banding) converted to PixiJS sprite.
 * Also manages floating dust particles for atmosphere.
 */

import { Container, Ticker, Sprite, Texture } from "pixi.js";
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
  center: 0x3b4555,    // Warm-weathered slate under subtle northwest candlelight
  edge: 0x1d2431,      // Deepened war-table rim matching --table-ground / --table-deep
  dust: [0xf6f1db, 0xdcdbd0, 0xb8c1cf, 0x9a8150, 0xf0dfb0],
};

const NIGHT_PALETTE: ColorPalette = {
  center: 0x232c4b,    // Night --table-lit moonlit silver-indigo
  edge: 0x0e1222,      // Night --table-deep
  dust: [0x9eb0d8, 0x6e7fa8, 0xcfd6e6, 0x5c6b96, 0xdfe6f5],
};

/** Configuration for the atmosphere */
export interface AtmosphereConfig {
  dustCount: number;
}

const DEFAULT_CONFIG: AtmosphereConfig = {
  dustCount: 100,
};

/**
 * Create a canvas with a smooth radial gradient
 */
function createGradientCanvas(
  width: number,
  height: number,
  centerColor: number,
  edgeColor: number
): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;

  const ctx = canvas.getContext('2d');
  if (!ctx) return canvas;

  const cx = width / 2;
  const cy = height / 2;
  const radius = Math.sqrt(cx * cx + cy * cy);

  // Create radial gradient - this is smooth, no banding
  const gradient = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius);

  const centerHex = '#' + centerColor.toString(16).padStart(6, '0');
  const edgeHex = '#' + edgeColor.toString(16).padStart(6, '0');

  gradient.addColorStop(0, centerHex);
  gradient.addColorStop(1, edgeHex);

  ctx.fillStyle = gradient;
  ctx.fillRect(0, 0, width, height);

  return canvas;
}

/**
 * Create a reusable soft-glow circular texture so all dust motes render as a
 * single batched sprite draw call instead of re-tessellating 200 Graphics circles/frame.
 */
const DUST_TEXTURE_SIZE = 32;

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
  private gradientSprite: Sprite | null = null;
  private dustContainer: Container;
  private dustTexture: Texture | null = null;
  private dustMotes: DustMote[] = [];
  private config: AtmosphereConfig;
  private width: number = 0;
  private height: number = 0;
  private tickerCallback: ((ticker: Ticker) => void) | null = null;

  // Day/night blending (0 = full day, 1 = full night)
  private nightBlend: number = 0;
  private targetNightBlend: number = 0;

  constructor(config: Partial<AtmosphereConfig> = {}) {
    this.config = { ...DEFAULT_CONFIG, ...config };

    this.container = new Container();
    this.container.label = "background-atmosphere";

    // Batched dust sprite layer (non-interactive)
    this.dustContainer = new Container();
    this.dustContainer.label = "dust-motes";
    this.dustContainer.eventMode = "none";
    this.dustContainer.interactiveChildren = false;
    this.container.addChild(this.dustContainer);
  }

  /** Get the container to add to stage */
  getContainer(): Container {
    return this.container;
  }

  /** Initialize with screen dimensions */
  initialize(width: number, height: number): void {
    this.width = width;
    this.height = height;

    this.createGradientSprite();
    this.spawnDustMotes();
  }

  /** Handle resize */
  resize(width: number, height: number): void {
    this.width = width;
    this.height = height;

    this.createGradientSprite();

    // Respawn dust to fill new area
    this.clearDustSprites();
    this.spawnDustMotes();
  }

  /** Set day/night state (transitions smoothly) */
  setNight(isNight: boolean): void {
    this.targetNightBlend = isNight ? 1 : 0;
  }

  /** Get current blended palette */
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

  /** Create gradient sprite from canvas */
  private createGradientSprite(): void {
    // Remove old sprite
    if (this.gradientSprite) {
      this.gradientSprite.destroy({ texture: true, textureSource: true });
    }

    const palette = this.getCurrentPalette();
    const canvas = createGradientCanvas(this.width, this.height, palette.center, palette.edge);
    const texture = Texture.from(canvas, true);

    this.gradientSprite = new Sprite(texture);
    this.gradientSprite.label = "gradient";

    // Add at bottom of container
    this.container.addChildAt(this.gradientSprite, 0);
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

  /** Spawn ambient dust motes */
  private spawnDustMotes(): void {
    const palette = this.getCurrentPalette();
    if (!this.dustTexture) {
      this.dustTexture = createDustMoteTexture();
    }

    for (let i = 0; i < this.config.dustCount; i++) {
      const x = Math.random() * this.width;
      const y = Math.random() * this.height;
      const size = 1 + Math.random() * 3;
      const maxAlpha = 0.1 + Math.random() * 0.3;
      const colorIndex = i % palette.dust.length;
      const color = palette.dust[colorIndex] ?? palette.dust[0] ?? 0xffffff;
      const alpha = maxAlpha * Math.random();

      const sprite = new Sprite(this.dustTexture);
      sprite.anchor.set(0.5);
      sprite.position.set(x, y);
      // Outer glow radius is 2 * size, diameter is 4 * size.
      const diameter = size * 4;
      sprite.width = diameter;
      sprite.height = diameter;
      sprite.tint = color;
      sprite.alpha = alpha;
      this.dustContainer.addChild(sprite);

      const mote: DustMote = {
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
      };

      this.dustMotes.push(mote);
    }
  }

  /** Attach to ticker for animation */
  attach(ticker: Ticker): void {
    this.tickerCallback = (t: Ticker) => this.update(t.deltaMS);
    ticker.add(this.tickerCallback);
  }

  /** Detach from ticker */
  detach(ticker: Ticker): void {
    if (this.tickerCallback) {
      try {
        // Guard against corrupted ticker state during HMR
        ticker.remove(this.tickerCallback);
      } catch {
        // Ticker may be in an invalid state during HMR - ignore cleanup errors
      }
      this.tickerCallback = null;
    }
  }

  /** Update animation */
  private update(deltaMs: number): void {
    // Smoothly transition day/night
    const blendSpeed = 0.002;
    let paletteChanged = false;
    if (Math.abs(this.nightBlend - this.targetNightBlend) > 0.001) {
      this.nightBlend += (this.targetNightBlend - this.nightBlend) * blendSpeed * deltaMs;
      // Recreate gradient when blending
      this.createGradientSprite();
      paletteChanged = true;
    }

    if (prefersReducedMotion()) {
      if (paletteChanged) {
        const palette = this.getCurrentPalette();
        for (const mote of this.dustMotes) {
          mote.sprite.tint = palette.dust[mote.colorIndex] ?? palette.dust[0] ?? 0xffffff;
        }
      }
      return;
    }

    const palette = paletteChanged ? this.getCurrentPalette() : null;

    for (const mote of this.dustMotes) {
      // Update phase for organic movement
      mote.phase += mote.phaseSpeed * deltaMs;
      mote.twinklePhase += mote.twinkleSpeed * deltaMs;

      // Organic wobble
      const wobbleX = Math.sin(mote.phase) * 0.4;
      const wobbleY = Math.cos(mote.phase * 0.7) * 0.25;

      // Move
      mote.x += (mote.vx + wobbleX) * deltaMs * 0.016;
      mote.y += (mote.vy + wobbleY) * deltaMs * 0.016;

      // Soft boundary - drift back toward base position
      const dx = mote.x - mote.baseX;
      const dy = mote.y - mote.baseY;
      const dist = Math.sqrt(dx * dx + dy * dy);

      if (dist > mote.driftRadius) {
        const pullStrength = 0.00008 * deltaMs;
        mote.vx -= dx * pullStrength;
        mote.vy -= dy * pullStrength;
      }

      // Wrap around screen edges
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

      // Twinkle alpha
      const twinkle = 0.6 + 0.4 * Math.sin(mote.twinklePhase);
      mote.alpha = mote.maxAlpha * twinkle;

      mote.sprite.position.set(mote.x, mote.y);
      mote.sprite.alpha = mote.alpha;
      if (palette) {
        mote.sprite.tint = palette.dust[mote.colorIndex] ?? palette.dust[0] ?? 0xffffff;
      }
    }
  }

  /** Linear interpolate between two colors */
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

  /** Clean up */
  destroy(): void {
    this.clearDustSprites();
    if (this.dustTexture) {
      this.dustTexture.destroy(true);
      this.dustTexture = null;
    }
    if (this.gradientSprite) {
      this.gradientSprite.destroy({ texture: true, textureSource: true });
      this.gradientSprite = null;
    }
    this.container.destroy({ children: true });
  }
}
