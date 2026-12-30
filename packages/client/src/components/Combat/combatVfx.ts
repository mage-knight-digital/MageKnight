/**
 * Zero-allocation pooled combat VFX renderer hosted on PixiEnemyTokens' persistent `fxLayer`.
 *
 * Invariants:
 * - Pre-allocates a fixed particle pool (`MAX_COMBAT_PARTICLES_GPU = 120` slots) and
 *   fixed shape-burst pool once on construction; ZERO per-frame heap allocations during bursts.
 * - Renders onto ONE persistent `Graphics` instance (`combat-vfx-pool`).
 * - Enforces runtime cap via `getMaxCombatParticles()` (`120` GPU / `48` SwiftShader),
 *   recycling the oldest active slot when saturated.
 * - Early-returns on line 1 of `update()` when idle (`0` GPU draw calls/s at rest).
 * - Scales burst counts via `scaleParticleCount()` (`0.4x` SwiftShader, `0` reduced-motion)
 *   and respects `shouldUseGlowHalos()`.
 */

import { Container, Graphics, type Ticker } from "pixi.js";
import {
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
} from "@mage-knight/shared";
import {
  getMaxCombatParticles,
  MAX_COMBAT_PARTICLES_GPU,
  scaleParticleCount,
  shouldUseGlowHalos,
} from "../../utils/juiceCapabilities";
import { prefersReducedMotion } from "../../utils/reducedMotion";

export const IMPACT_ELEMENT_SIEGE = "siege" as const;

export type CombatImpactElement =
  | typeof ELEMENT_PHYSICAL
  | typeof ELEMENT_FIRE
  | typeof ELEMENT_ICE
  | typeof ELEMENT_COLD_FIRE
  | typeof IMPACT_ELEMENT_SIEGE;

const SHAPE_KIND_RING = 0;
const SHAPE_KIND_FLASH = 1;
const SHAPE_KIND_SLASH = 2;
const SHAPE_KIND_HEX_RING = 3;
const SHAPE_KIND_SPLIT_FLASH = 4;
const SHAPE_KIND_REDUCED_PULSE = 5;

const PARTICLE_KIND_CIRCLE = 0;
const PARTICLE_KIND_DIAMOND = 1;
const PARTICLE_KIND_CHIP = 2;
const PARTICLE_KIND_EMBER = 3;

const MAX_SHAPE_BURSTS = 32;

const FIRE_PALETTE = [0xfff0a6, 0xff8c2b, 0xd9381e] as const;
const ICE_PALETTE = [0xffffff, 0x9be2ff, 0x4ba3d9] as const;
const SIEGE_PALETTE = [0xd4b98a, 0x8c7b64, 0xefc337] as const;
const SHATTER_PALETTE = [0xc6a04e, 0x8c7b64, 0xefc337] as const;
const VICTORY_PALETTE = [0xfff0a6, 0xefc337, 0xd9a83c] as const;

const ELEMENT_PULSE_COLORS: Readonly<Record<CombatImpactElement, number>> = {
  [ELEMENT_PHYSICAL]: 0xf6f8ff,
  [ELEMENT_FIRE]: 0xff8c2b,
  [ELEMENT_ICE]: 0x9be2ff,
  [ELEMENT_COLD_FIRE]: 0x68cfff,
  [IMPACT_ELEMENT_SIEGE]: 0xf5d27a,
};

interface CombatParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  gravity: number;
  size: number;
  color: number;
  alpha: number;
  ageMs: number;
  lifeMs: number;
  rotation: number;
  spin: number;
  wobblePhase: number;
  wobbleAmp: number;
  kind: number;
}

interface CombatShapeBurst {
  kind: number;
  x: number;
  y: number;
  radius: number;
  startScale: number;
  endScale: number;
  startWidth: number;
  endWidth: number;
  color: number;
  secondaryColor: number;
  startAlpha: number;
  delayMs: number;
  ageMs: number;
  lifeMs: number;
}

function createEmptyParticle(): CombatParticle {
  return {
    x: 0,
    y: 0,
    vx: 0,
    vy: 0,
    gravity: 0,
    size: 2,
    color: 0xffffff,
    alpha: 1,
    ageMs: 0,
    lifeMs: 1,
    rotation: 0,
    spin: 0,
    wobblePhase: 0,
    wobbleAmp: 0,
    kind: PARTICLE_KIND_CIRCLE,
  };
}

function createEmptyShape(): CombatShapeBurst {
  return {
    kind: SHAPE_KIND_RING,
    x: 0,
    y: 0,
    radius: 20,
    startScale: 1,
    endScale: 1.3,
    startWidth: 3,
    endWidth: 1,
    color: 0xffffff,
    secondaryColor: 0xffffff,
    startAlpha: 0.85,
    delayMs: 0,
    ageMs: 0,
    lifeMs: 1,
  };
}

function easeOutQuad(t: number): number {
  return t * (2 - t);
}

function easeOutCubic(t: number): number {
  return 1 - Math.pow(1 - t, 3);
}

export class CombatVfxPool {
  readonly graphics: Graphics;
  private readonly particles: CombatParticle[];
  private readonly shapes: CombatShapeBurst[];
  private particleCount = 0;
  private shapeCount = 0;
  private dirty = false;
  private ticker: Ticker | null = null;
  private tickerCallback: ((ticker: Ticker) => void) | null = null;

  constructor(parent?: Container) {
    this.graphics = new Graphics();
    this.graphics.label = "combat-vfx-pool";
    this.graphics.eventMode = "none";
    this.particles = Array.from({ length: MAX_COMBAT_PARTICLES_GPU }, createEmptyParticle);
    this.shapes = Array.from({ length: MAX_SHAPE_BURSTS }, createEmptyShape);
    if (parent && !parent.destroyed) {
      parent.addChild(this.graphics);
    }
  }

  get activeParticleCount(): number {
    return this.particleCount;
  }

  get activeShapeCount(): number {
    return this.shapeCount;
  }

  get isIdle(): boolean {
    return this.particleCount === 0 && this.shapeCount === 0;
  }

  attach(ticker: Ticker): void {
    if (this.ticker) this.detach();
    this.ticker = ticker;
    this.tickerCallback = (t: Ticker) => {
      // Clamp extreme tab-switch spikes while honoring real elapsed wall-clock ms.
      this.update(Math.min(100, Math.max(0, t.elapsedMS)));
    };
    ticker.add(this.tickerCallback);
  }

  detach(): void {
    if (this.ticker && this.tickerCallback) {
      try {
        this.ticker.remove(this.tickerCallback);
      } catch {
        // Ignore teardown race when Application already destroyed ticker
      }
    }
    this.ticker = null;
    this.tickerCallback = null;
  }

  clear(): void {
    this.particleCount = 0;
    this.shapeCount = 0;
    if (!this.graphics.destroyed) {
      this.graphics.clear();
    }
    this.dirty = false;
  }

  destroy(): void {
    this.detach();
    this.particleCount = 0;
    this.shapeCount = 0;
    if (!this.graphics.destroyed) {
      this.graphics.parent?.removeChild(this.graphics);
      this.graphics.destroy();
    }
  }

  private allocParticle(): CombatParticle {
    const cap = Math.min(MAX_COMBAT_PARTICLES_GPU, getMaxCombatParticles());
    if (this.particleCount < cap) {
      const slot = this.particles[this.particleCount]!;
      this.particleCount += 1;
      return slot;
    }
    // Pool saturated: recycle the oldest active slot (index 0) by rotating it into place
    const oldest = this.particles[0]!;
    if (cap > 1) {
      this.particles[0] = this.particles[cap - 1]!;
      this.particles[cap - 1] = oldest;
    }
    return oldest;
  }

  private allocShape(): CombatShapeBurst {
    if (this.shapeCount < MAX_SHAPE_BURSTS) {
      const slot = this.shapes[this.shapeCount]!;
      this.shapeCount += 1;
      return slot;
    }
    const oldest = this.shapes[0]!;
    this.shapes[0] = this.shapes[MAX_SHAPE_BURSTS - 1]!;
    this.shapes[MAX_SHAPE_BURSTS - 1] = oldest;
    return oldest;
  }

  private spawnReducedRimPulse(x: number, y: number, radius: number, color: number): void {
    const s = this.allocShape();
    s.kind = SHAPE_KIND_REDUCED_PULSE;
    s.x = x;
    s.y = y;
    s.radius = radius;
    s.startScale = 1.02;
    s.endScale = 1.02;
    s.startWidth = 4;
    s.endWidth = 4;
    s.color = color;
    s.secondaryColor = color;
    s.startAlpha = 0.72;
    s.delayMs = 0;
    s.ageMs = 0;
    s.lifeMs = 140;
    this.dirty = true;
  }

  /** Spawn one of the 5 elemental combat impact bursts centered on an enemy token. */
  spawnElementalBurst(
    element: CombatImpactElement,
    x: number,
    y: number,
    radius: number,
  ): void {
    if (prefersReducedMotion()) {
      this.spawnReducedRimPulse(x, y, radius, ELEMENT_PULSE_COLORS[element]);
      return;
    }

    switch (element) {
      case ELEMENT_PHYSICAL: {
        // Diagonal silver-white crescent slash arc (-38 deg) wiping tip-to-tail
        const slash = this.allocShape();
        slash.kind = SHAPE_KIND_SLASH;
        slash.x = x;
        slash.y = y;
        slash.radius = radius;
        slash.startScale = 1;
        slash.endScale = 1;
        slash.startWidth = 5;
        slash.endWidth = 1.5;
        slash.color = 0xf6f8ff;
        slash.secondaryColor = 0xb8c7e0;
        slash.startAlpha = 0.96;
        slash.delayMs = 0;
        slash.ageMs = 0;
        slash.lifeMs = 320;

        const count = scaleParticleCount(10, 3);
        const slashAngle = (-38 * Math.PI) / 180;
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const t = count > 1 ? i / (count - 1) - 0.5 : 0;
          const along = t * radius * 1.4;
          const spread = (Math.random() - 0.5) * 0.55;
          const speed = 95 + Math.random() * 140;
          p.x = x + Math.cos(slashAngle) * along;
          p.y = y + Math.sin(slashAngle) * along;
          p.vx = Math.cos(slashAngle + spread) * speed;
          p.vy = Math.sin(slashAngle + spread) * speed;
          p.gravity = 120;
          p.size = 2.0 + Math.random() * 2.0;
          p.color = i % 2 === 0 ? 0xf6f8ff : 0xb8c7e0;
          p.alpha = 0.95;
          p.ageMs = 0;
          p.lifeMs = 240 + Math.random() * 100;
          p.rotation = slashAngle;
          p.spin = 0;
          p.wobblePhase = 0;
          p.wobbleAmp = 0;
          p.kind = PARTICLE_KIND_CIRCLE;
        }
        break;
      }

      case ELEMENT_FIRE: {
        const core = this.allocShape();
        core.kind = SHAPE_KIND_FLASH;
        core.x = x;
        core.y = y;
        core.radius = radius * 0.95;
        core.startScale = 0.72;
        core.endScale = 1.15;
        core.startWidth = 0;
        core.endWidth = 0;
        core.color = 0xffa23a;
        core.secondaryColor = 0xfff0a6;
        core.startAlpha = 0.65;
        core.delayMs = 0;
        core.ageMs = 0;
        core.lifeMs = 180;

        const ring = this.allocShape();
        ring.kind = SHAPE_KIND_RING;
        ring.x = x;
        ring.y = y;
        ring.radius = radius;
        ring.startScale = 1.0;
        ring.endScale = 1.38;
        ring.startWidth = 4.5;
        ring.endWidth = 1;
        ring.color = 0xff7b29;
        ring.secondaryColor = 0xfff0a6;
        ring.startAlpha = 0.9;
        ring.delayMs = 0;
        ring.ageMs = 0;
        ring.lifeMs = 380;

        const count = scaleParticleCount(18, 3);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const angle = Math.random() * Math.PI * 2;
          const dist = Math.random() * radius * 0.65;
          p.x = x + Math.cos(angle) * dist;
          p.y = y + Math.sin(angle) * dist;
          p.vx = Math.cos(angle) * (40 + Math.random() * 85);
          p.vy = -65 - Math.random() * 95;
          p.gravity = -45;
          p.size = 2.2 + Math.random() * 2.6;
          p.color = FIRE_PALETTE[i % FIRE_PALETTE.length]!;
          p.alpha = 0.96;
          p.ageMs = 0;
          p.lifeMs = 300 + Math.random() * 110;
          p.rotation = 0;
          p.spin = 0;
          p.wobblePhase = Math.random() * Math.PI * 2;
          p.wobbleAmp = 18 + Math.random() * 16;
          p.kind = PARTICLE_KIND_EMBER;
        }
        break;
      }

      case ELEMENT_ICE: {
        const core = this.allocShape();
        core.kind = SHAPE_KIND_FLASH;
        core.x = x;
        core.y = y;
        core.radius = radius * 0.92;
        core.startScale = 0.8;
        core.endScale = 1.1;
        core.startWidth = 0;
        core.endWidth = 0;
        core.color = 0xd8f3ff;
        core.secondaryColor = 0xffffff;
        core.startAlpha = 0.65;
        core.delayMs = 0;
        core.ageMs = 0;
        core.lifeMs = 160;

        const hex = this.allocShape();
        hex.kind = SHAPE_KIND_HEX_RING;
        hex.x = x;
        hex.y = y;
        hex.radius = radius;
        hex.startScale = 0.9;
        hex.endScale = 1.36;
        hex.startWidth = 4;
        hex.endWidth = 1;
        hex.color = 0x9be2ff;
        hex.secondaryColor = 0xffffff;
        hex.startAlpha = 0.92;
        hex.delayMs = 0;
        hex.ageMs = 0;
        hex.lifeMs = 360;

        const count = scaleParticleCount(14, 3);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.35;
          const speed = 80 + Math.random() * 115;
          p.x = x + Math.cos(angle) * radius * 0.28;
          p.y = y + Math.sin(angle) * radius * 0.28;
          p.vx = Math.cos(angle) * speed;
          p.vy = Math.sin(angle) * speed;
          p.gravity = 55;
          p.size = 3.2 + Math.random() * 2.8;
          p.color = ICE_PALETTE[i % ICE_PALETTE.length]!;
          p.alpha = 0.95;
          p.ageMs = 0;
          p.lifeMs = 280 + Math.random() * 100;
          p.rotation = angle;
          p.spin = (Math.random() > 0.5 ? 1 : -1) * (4 + Math.random() * 5);
          p.wobblePhase = 0;
          p.wobbleAmp = 0;
          p.kind = PARTICLE_KIND_DIAMOND;
        }
        break;
      }

      case ELEMENT_COLD_FIRE: {
        const split = this.allocShape();
        split.kind = SHAPE_KIND_SPLIT_FLASH;
        split.x = x;
        split.y = y;
        split.radius = radius * 0.95;
        split.startScale = 0.78;
        split.endScale = 1.14;
        split.startWidth = 0;
        split.endWidth = 0;
        split.color = 0xff7b29;
        split.secondaryColor = 0x68cfff;
        split.startAlpha = 0.65;
        split.delayMs = 0;
        split.ageMs = 0;
        split.lifeMs = 180;

        const fireRing = this.allocShape();
        fireRing.kind = SHAPE_KIND_RING;
        fireRing.x = x;
        fireRing.y = y;
        fireRing.radius = radius;
        fireRing.startScale = 0.92;
        fireRing.endScale = 1.38;
        fireRing.startWidth = 4;
        fireRing.endWidth = 1;
        fireRing.color = 0xff8c2b;
        fireRing.secondaryColor = 0xff8c2b;
        fireRing.startAlpha = 0.88;
        fireRing.delayMs = 0;
        fireRing.ageMs = 0;
        fireRing.lifeMs = 380;

        const iceRing = this.allocShape();
        iceRing.kind = SHAPE_KIND_HEX_RING;
        iceRing.x = x;
        iceRing.y = y;
        iceRing.radius = radius;
        iceRing.startScale = 0.9;
        iceRing.endScale = 1.42;
        iceRing.startWidth = 3.5;
        iceRing.endWidth = 1;
        iceRing.color = 0x68cfff;
        iceRing.secondaryColor = 0xffffff;
        iceRing.startAlpha = 0.88;
        iceRing.delayMs = 45;
        iceRing.ageMs = 0;
        iceRing.lifeMs = 380;

        const count = scaleParticleCount(20, 3);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const isFire = i % 2 === 0;
          const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.28;
          const speed = 75 + Math.random() * 115;
          p.x = x + Math.cos(angle) * radius * 0.25;
          p.y = y + Math.sin(angle) * radius * 0.25;
          p.vx = Math.cos(angle) * speed;
          p.vy = isFire ? Math.sin(angle) * speed - 45 : Math.sin(angle) * speed;
          p.gravity = isFire ? -40 : 50;
          p.size = isFire ? 2.4 + Math.random() * 2.2 : 3.2 + Math.random() * 2.4;
          p.color = isFire
            ? FIRE_PALETTE[i % FIRE_PALETTE.length]!
            : ICE_PALETTE[i % ICE_PALETTE.length]!;
          p.alpha = 0.95;
          p.ageMs = 0;
          p.lifeMs = 310 + Math.random() * 110;
          p.rotation = angle;
          p.spin = isFire ? 0 : (Math.random() > 0.5 ? 1 : -1) * 5;
          p.wobblePhase = Math.random() * Math.PI * 2;
          p.wobbleAmp = isFire ? 16 : 0;
          p.kind = isFire ? PARTICLE_KIND_EMBER : PARTICLE_KIND_DIAMOND;
        }
        break;
      }

      case IMPACT_ELEMENT_SIEGE: {
        const core = this.allocShape();
        core.kind = SHAPE_KIND_FLASH;
        core.x = x;
        core.y = y;
        core.radius = radius * 0.96;
        core.startScale = 0.72;
        core.endScale = 1.22;
        core.startWidth = 0;
        core.endWidth = 0;
        core.color = 0xf5d27a;
        core.secondaryColor = 0xffffff;
        core.startAlpha = 0.7;
        core.delayMs = 0;
        core.ageMs = 0;
        core.lifeMs = 180;

        for (let r = 0; r < 2; r++) {
          const shock = this.allocShape();
          shock.kind = SHAPE_KIND_RING;
          shock.x = x;
          shock.y = y;
          shock.radius = radius;
          shock.startScale = 0.8;
          shock.endScale = 1.55;
          shock.startWidth = 6;
          shock.endWidth = 1;
          shock.color = r === 0 ? 0xf5d27a : 0xd4b98a;
          shock.secondaryColor = 0xefc337;
          shock.startAlpha = r === 0 ? 0.92 : 0.78;
          shock.delayMs = r * 65;
          shock.ageMs = 0;
          shock.lifeMs = 375;
        }

        const count = scaleParticleCount(16, 3);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.32;
          const speed = 90 + Math.random() * 130;
          p.x = x + Math.cos(angle) * radius * 0.35;
          p.y = y + Math.sin(angle) * radius * 0.35;
          p.vx = Math.cos(angle) * speed;
          p.vy = Math.sin(angle) * speed - 35;
          p.gravity = 180;
          p.size = 3.0 + Math.random() * 2.8;
          p.color = SIEGE_PALETTE[i % SIEGE_PALETTE.length]!;
          p.alpha = 0.96;
          p.ageMs = 0;
          p.lifeMs = 320 + Math.random() * 120;
          p.rotation = Math.random() * Math.PI * 2;
          p.spin = (Math.random() > 0.5 ? 1 : -1) * (4 + Math.random() * 6);
          p.wobblePhase = 0;
          p.wobbleAmp = 0;
          p.kind = PARTICLE_KIND_CHIP;
        }
        break;
      }
    }

    this.dirty = true;
  }

  /** Concentric steel-blue shield-clang ripple + metallic deflect sparks (`340ms`). */
  spawnShieldClang(x: number, y: number, radius: number): void {
    if (prefersReducedMotion()) {
      this.spawnReducedRimPulse(x, y, radius, 0x8fc4ea);
      return;
    }

    for (let r = 0; r < 2; r++) {
      const ring = this.allocShape();
      ring.kind = SHAPE_KIND_RING;
      ring.x = x;
      ring.y = y;
      ring.radius = radius;
      ring.startScale = 0.95;
      ring.endScale = 1.3;
      ring.startWidth = r === 0 ? 4.5 : 3;
      ring.endWidth = 1;
      ring.color = r === 0 ? 0x8fc4ea : 0xd8f0ff;
      ring.secondaryColor = 0xd8f0ff;
      ring.startAlpha = r === 0 ? 0.92 : 0.78;
      ring.delayMs = r * 55;
      ring.ageMs = 0;
      ring.lifeMs = 285;
    }

    const count = scaleParticleCount(8, 3);
    const rimAngleBase = (-135 * Math.PI) / 180;
    const originX = x + Math.cos(rimAngleBase) * radius * 0.72;
    const originY = y + Math.sin(rimAngleBase) * radius * 0.72;
    for (let i = 0; i < count; i++) {
      const p = this.allocParticle();
      const angle = rimAngleBase + (Math.random() - 0.5) * 1.3;
      const speed = 75 + Math.random() * 110;
      p.x = originX;
      p.y = originY;
      p.vx = Math.cos(angle) * speed;
      p.vy = Math.sin(angle) * speed;
      p.gravity = 110;
      p.size = 2.0 + Math.random() * 1.8;
      p.color = i % 2 === 0 ? 0xd8f0ff : 0x8fc4ea;
      p.alpha = 0.95;
      p.ageMs = 0;
      p.lifeMs = 220 + Math.random() * 100;
      p.rotation = angle;
      p.spin = 0;
      p.wobblePhase = 0;
      p.wobbleAmp = 0;
      p.kind = PARTICLE_KIND_CIRCLE;
    }
    this.dirty = true;
  }

  /** Stone-and-brass token-rim shatter fragments bursting radially on defeat (`380ms`). */
  spawnDefeatShatter(x: number, y: number, radius: number): void {
    const count = scaleParticleCount(10, 3);
    if (count === 0) return;

    for (let i = 0; i < count; i++) {
      const p = this.allocParticle();
      const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.35;
      const speed = 85 + Math.random() * 105;
      p.x = x + Math.cos(angle) * radius * 0.85;
      p.y = y + Math.sin(angle) * radius * 0.85;
      p.vx = Math.cos(angle) * speed;
      p.vy = Math.sin(angle) * speed - 30;
      p.gravity = 140;
      p.size = 2.8 + Math.random() * 2.4;
      p.color = SHATTER_PALETTE[i % SHATTER_PALETTE.length]!;
      p.alpha = 0.95;
      p.ageMs = 0;
      p.lifeMs = 280 + Math.random() * 100;
      p.rotation = Math.random() * Math.PI * 2;
      p.spin = (Math.random() > 0.5 ? 1 : -1) * (5 + Math.random() * 5);
      p.wobblePhase = 0;
      p.wobbleAmp = 0;
      p.kind = PARTICLE_KIND_CHIP;
    }
    this.dirty = true;
  }

  /** Rising golden victory embers across the upper-middle combat band (`520ms`). */
  spawnVictoryEmbers(viewportWidth: number, viewportHeight: number): void {
    const count = scaleParticleCount(24, 3);
    if (count === 0) return;

    const minX = viewportWidth * 0.18;
    const spanX = viewportWidth * 0.64;
    const minY = viewportHeight * 0.22;
    const spanY = viewportHeight * 0.24;
    for (let i = 0; i < count; i++) {
      const p = this.allocParticle();
      p.x = minX + Math.random() * spanX;
      p.y = minY + Math.random() * spanY;
      p.vx = (Math.random() - 0.5) * 36;
      p.vy = -55 - Math.random() * 85;
      p.gravity = -30;
      p.size = 2.2 + Math.random() * 2.4;
      p.color = VICTORY_PALETTE[i % VICTORY_PALETTE.length]!;
      p.alpha = 0.95;
      p.ageMs = 0;
      p.lifeMs = 360 + Math.random() * 160;
      p.rotation = 0;
      p.spin = 0;
      p.wobblePhase = Math.random() * Math.PI * 2;
      p.wobbleAmp = 14 + Math.random() * 14;
      p.kind = PARTICLE_KIND_EMBER;
    }
    this.dirty = true;
  }

  /** Step active shapes & particles and redraw onto the single pooled Graphics instance. */
  update(deltaMs: number): void {
    if (this.particleCount === 0 && this.shapeCount === 0) {
      if (this.dirty && !this.graphics.destroyed) {
        this.graphics.clear();
        this.dirty = false;
      }
      return;
    }
    if (this.graphics.destroyed) {
      this.particleCount = 0;
      this.shapeCount = 0;
      return;
    }

    const dtSec = deltaMs / 1000;
    const g = this.graphics;
    const useGlow = shouldUseGlowHalos();
    g.clear();
    this.dirty = true;

    // 1. Update & render shape bursts (swap-with-last removal)
    let si = 0;
    while (si < this.shapeCount) {
      const s = this.shapes[si]!;
      if (s.delayMs > 0) {
        s.delayMs -= deltaMs;
        si += 1;
        continue;
      }
      s.ageMs += deltaMs;
      if (s.ageMs >= s.lifeMs) {
        this.shapeCount -= 1;
        if (si < this.shapeCount) {
          const last = this.shapes[this.shapeCount]!;
          this.shapes[this.shapeCount] = s;
          this.shapes[si] = last;
        }
        continue;
      }

      const t = s.ageMs / s.lifeMs;
      const eased = easeOutCubic(t);
      const scale = s.startScale + (s.endScale - s.startScale) * eased;
      const r = s.radius * scale;
      const alpha = s.startAlpha * (1 - easeOutQuad(t));
      const strokeW = Math.max(0.8, s.startWidth + (s.endWidth - s.startWidth) * eased);

      if (s.kind === SHAPE_KIND_RING) {
        if (useGlow) {
          g.circle(s.x, s.y, r);
          g.stroke({ color: s.color, width: strokeW + 3, alpha: alpha * 0.28 });
        }
        g.circle(s.x, s.y, r);
        g.stroke({ color: s.color, width: strokeW, alpha });
      } else if (s.kind === SHAPE_KIND_FLASH) {
        g.circle(s.x, s.y, r);
        g.fill({ color: s.color, alpha });
      } else if (s.kind === SHAPE_KIND_HEX_RING) {
        for (let side = 0; side < 6; side++) {
          const a = (side / 6) * Math.PI * 2 - Math.PI / 6;
          const vx = s.x + Math.cos(a) * r;
          const vy = s.y + Math.sin(a) * r;
          if (side === 0) g.moveTo(vx, vy);
          else g.lineTo(vx, vy);
        }
        g.closePath();
        g.stroke({ color: s.color, width: strokeW, alpha });
      } else if (s.kind === SHAPE_KIND_SPLIT_FLASH) {
        // Left hemisphere Fire / Right hemisphere Ice
        g.arc(s.x, s.y, r, Math.PI / 2, (Math.PI * 3) / 2);
        g.closePath();
        g.fill({ color: s.color, alpha });
        g.arc(s.x, s.y, r, -Math.PI / 2, Math.PI / 2);
        g.closePath();
        g.fill({ color: s.secondaryColor, alpha });
      } else if (s.kind === SHAPE_KIND_SLASH) {
        // Diagonal crescent slash wiping tip-to-tail over first 140ms (t < 0.44), fading over rest
        const wipe = Math.min(1, t / 0.44);
        const fade = t < 0.44 ? 1 : 1 - (t - 0.44) / 0.56;
        const angle = (-38 * Math.PI) / 180;
        const cosA = Math.cos(angle);
        const sinA = Math.sin(angle);
        const perpX = -sinA;
        const perpY = cosA;
        const halfLen = s.radius * 1.15;
        const startOff = -halfLen;
        const endOff = startOff + halfLen * 2 * easeOutQuad(wipe);
        const midOff = (startOff + endOff) * 0.5;
        const bow = s.radius * 0.16;

        const x0 = s.x + cosA * startOff;
        const y0 = s.y + sinA * startOff;
        const cx = s.x + cosA * midOff + perpX * bow;
        const cy = s.y + sinA * midOff + perpY * bow;
        const x1 = s.x + cosA * endOff;
        const y1 = s.y + sinA * endOff;

        g.moveTo(x0, y0);
        g.quadraticCurveTo(cx, cy, x1, y1);
        g.stroke({ color: s.secondaryColor, width: 7 * fade + 1, alpha: 0.45 * fade });
        g.moveTo(x0, y0);
        g.quadraticCurveTo(cx, cy, x1, y1);
        g.stroke({ color: s.color, width: 3.5 * fade + 0.8, alpha: 0.96 * fade });
      } else if (s.kind === SHAPE_KIND_REDUCED_PULSE) {
        g.circle(s.x, s.y, s.radius);
        g.stroke({ color: s.color, width: s.startWidth, alpha });
      }

      si += 1;
    }

    // 2. Update & render particles (swap-with-last removal)
    let pi = 0;
    while (pi < this.particleCount) {
      const p = this.particles[pi]!;
      p.ageMs += deltaMs;
      if (p.ageMs >= p.lifeMs) {
        this.particleCount -= 1;
        if (pi < this.particleCount) {
          const last = this.particles[this.particleCount]!;
          this.particles[this.particleCount] = p;
          this.particles[pi] = last;
        }
        continue;
      }

      p.vy += p.gravity * dtSec;
      const wobble =
        p.wobbleAmp > 0 ? Math.sin(p.wobblePhase + (p.ageMs / 1000) * 14) * p.wobbleAmp * dtSec : 0;
      p.x += p.vx * dtSec + wobble;
      p.y += p.vy * dtSec;
      p.rotation += p.spin * dtSec;

      const t = p.ageMs / p.lifeMs;
      const alpha = p.alpha * (1 - t);
      const sz = Math.max(0.8, p.size * (1 - t * 0.45));

      if (p.kind === PARTICLE_KIND_DIAMOND) {
        const c = Math.cos(p.rotation);
        const s = Math.sin(p.rotation);
        const rx = sz * 1.4;
        const ry = sz * 0.72;
        g.moveTo(p.x + c * rx, p.y + s * rx);
        g.lineTo(p.x - s * ry, p.y + c * ry);
        g.lineTo(p.x - c * rx, p.y - s * rx);
        g.lineTo(p.x + s * ry, p.y - c * ry);
        g.closePath();
        g.fill({ color: p.color, alpha });
      } else if (p.kind === PARTICLE_KIND_CHIP) {
        const c = Math.cos(p.rotation);
        const s = Math.sin(p.rotation);
        const hw = sz * 1.05;
        const hh = sz * 0.75;
        g.moveTo(p.x + c * hw - s * hh, p.y + s * hw + c * hh);
        g.lineTo(p.x - c * hw - s * hh, p.y - s * hw + c * hh);
        g.lineTo(p.x - c * hw + s * hh, p.y - s * hw - c * hh);
        g.lineTo(p.x + c * hw + s * hh, p.y + s * hw - c * hh);
        g.closePath();
        g.fill({ color: p.color, alpha });
      } else {
        if (useGlow && p.kind === PARTICLE_KIND_EMBER) {
          g.circle(p.x, p.y, sz * 1.9);
          g.fill({ color: p.color, alpha: alpha * 0.28 });
        }
        g.circle(p.x, p.y, sz);
        g.fill({ color: p.color, alpha });
      }

      pi += 1;
    }

    if (this.particleCount === 0 && this.shapeCount === 0) {
      g.clear();
      this.dirty = false;
    }
  }
}
