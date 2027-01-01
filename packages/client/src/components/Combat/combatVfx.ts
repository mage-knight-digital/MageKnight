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
const SHAPE_KIND_FLAME_CROWN = 4;
const SHAPE_KIND_REDUCED_PULSE = 5;
const SHAPE_KIND_FROST_SHATTER = 6;
const SHAPE_KIND_COLDFIRE_VORTEX = 7;

const PARTICLE_KIND_CIRCLE = 0;
const PARTICLE_KIND_DIAMOND = 1;
const PARTICLE_KIND_CHIP = 2;
const PARTICLE_KIND_EMBER = 3;
const PARTICLE_KIND_FLAME_WISP = 4;

const MAX_SHAPE_BURSTS = 32;

const FIRE_PALETTE = [0xfff4b8, 0xffa028, 0xf05218, 0xc9220e] as const;
const ICE_PALETTE = [0xffffff, 0xc8f4ff, 0x5cc9ff, 0x268cd6] as const;
const SIEGE_PALETTE = [0xd4b98a, 0x8c7b64, 0xefc337] as const;
const SHATTER_PALETTE = [0xc6a04e, 0x8c7b64, 0xefc337] as const;
const VICTORY_PALETTE = [0xfff0a6, 0xefc337, 0xd9a83c] as const;

/** Fixed deterministic angles & length multipliers for Flame Crown (zero per-frame allocations). */
const FLAME_CROWN_ANGLES = [
  -Math.PI * 0.5,
  -Math.PI * 0.78,
  -Math.PI * 0.22,
  -Math.PI * 0.96,
  -Math.PI * 0.04,
  Math.PI * 0.76,
  Math.PI * 0.24,
  Math.PI * 0.5,
] as const;
const FLAME_CROWN_REACH = [1.56, 1.38, 1.42, 1.18, 1.2, 0.96, 0.98, 0.86] as const;

/** Fixed deterministic angles & lengths for Glacial Ice Spikes & Frost Fracture veins. */
const ICE_SPIKE_ANGLES = [
  -Math.PI * 0.5,
  -Math.PI * 0.17,
  Math.PI * 0.15,
  Math.PI * 0.48,
  Math.PI * 0.82,
  -Math.PI * 0.84,
  -Math.PI * 0.34,
  Math.PI * 0.66,
] as const;
const ICE_SPIKE_REACH = [1.54, 1.34, 1.46, 1.3, 1.48, 1.36, 1.12, 1.16] as const;
const FROST_CRACK_ANGLES = [0.22, 1.28, 2.34, 3.38, 4.46, 5.42] as const;

function drawFlameTongue(
  g: Graphics,
  cx: number,
  cy: number,
  angle: number,
  innerR: number,
  tipLen: number,
  halfSpread: number,
  flicker: number,
  color: number,
  alpha: number,
): void {
  const cosA = Math.cos(angle);
  const sinA = Math.sin(angle);
  const perpX = -sinA;
  const perpY = cosA;

  const baseX = cx + cosA * innerR;
  const baseY = cy + sinA * innerR;
  const leftX = baseX + perpX * halfSpread;
  const leftY = baseY + perpY * halfSpread;
  const rightX = baseX - perpX * halfSpread;
  const rightY = baseY - perpY * halfSpread;

  // Natural upward buoyancy curl + subtle organic flame lick flicker
  const liftY = -tipLen * 0.24;
  const tipX = baseX + cosA * tipLen + perpX * flicker;
  const tipY = baseY + sinA * tipLen + liftY + perpY * flicker;

  const midDist = tipLen * 0.52;
  const bulge = halfSpread * 0.88;
  const ctrlLX = baseX + cosA * midDist + perpX * bulge;
  const ctrlLY = baseY + sinA * midDist + liftY * 0.35 + perpY * bulge;
  const ctrlRX = baseX + cosA * midDist - perpX * bulge;
  const ctrlRY = baseY + sinA * midDist + liftY * 0.35 - perpY * bulge;

  g.moveTo(leftX, leftY);
  g.quadraticCurveTo(ctrlLX, ctrlLY, tipX, tipY);
  g.quadraticCurveTo(ctrlRX, ctrlRY, rightX, rightY);
  g.closePath();
  g.fill({ color, alpha });
}

function drawFacetedIceSpike(
  g: Graphics,
  cx: number,
  cy: number,
  angle: number,
  innerR: number,
  tipLen: number,
  halfWidth: number,
  lightColor: number,
  darkColor: number,
  alpha: number,
): void {
  const cosA = Math.cos(angle);
  const sinA = Math.sin(angle);
  const perpX = -sinA;
  const perpY = cosA;

  const baseX = cx + cosA * innerR;
  const baseY = cy + sinA * innerR;
  const shoulderDist = tipLen * 0.24;
  const shoulderX = baseX + cosA * shoulderDist;
  const shoulderY = baseY + sinA * shoulderDist;
  const tipX = baseX + cosA * tipLen;
  const tipY = baseY + sinA * tipLen;

  const leftX = shoulderX + perpX * halfWidth;
  const leftY = shoulderY + perpY * halfWidth;
  const rightX = shoulderX - perpX * halfWidth;
  const rightY = shoulderY - perpY * halfWidth;

  // Bright sunlit glacier facet
  g.moveTo(baseX, baseY);
  g.lineTo(leftX, leftY);
  g.lineTo(tipX, tipY);
  g.closePath();
  g.fill({ color: lightColor, alpha });

  // Deep crystal shadow facet
  g.moveTo(baseX, baseY);
  g.lineTo(tipX, tipY);
  g.lineTo(rightX, rightY);
  g.closePath();
  g.fill({ color: darkColor, alpha: alpha * 0.94 });

  // Crisp specular ridge spine
  g.moveTo(baseX, baseY);
  g.lineTo(tipX, tipY);
  g.stroke({ color: 0xffffff, width: 1.4, alpha: alpha * 0.85 });
}

function drawVortexArm(
  g: Graphics,
  cx: number,
  cy: number,
  startAngle: number,
  arcSweep: number,
  baseRadius: number,
  maxHalfW: number,
  color: number,
  alpha: number,
): void {
  const steps = 8;
  // Forward outer edge of crescent spiral arm
  for (let i = 0; i <= steps; i++) {
    const u = i / steps;
    const a = startAngle + arcSweep * u;
    const r = baseRadius * (0.62 + u * 0.56);
    const w = maxHalfW * Math.sin(u * Math.PI);
    const px = cx + Math.cos(a) * (r + w);
    const py = cy + Math.sin(a) * (r + w);
    if (i === 0) g.moveTo(px, py);
    else g.lineTo(px, py);
  }
  // Return inner edge
  for (let i = steps; i >= 0; i--) {
    const u = i / steps;
    const a = startAngle + arcSweep * u;
    const r = baseRadius * (0.62 + u * 0.56);
    const w = maxHalfW * Math.sin(u * Math.PI);
    const px = cx + Math.cos(a) * Math.max(2, r - w);
    const py = cy + Math.sin(a) * Math.max(2, r - w);
    g.lineTo(px, py);
  }
  g.closePath();
  g.fill({ color, alpha });
}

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
        // Layered roaring flame crown erupting upward & outward from the token
        const crown = this.allocShape();
        crown.kind = SHAPE_KIND_FLAME_CROWN;
        crown.x = x;
        crown.y = y;
        crown.radius = radius;
        crown.startScale = 0.55;
        crown.endScale = 1.18;
        crown.startWidth = 0;
        crown.endWidth = 0;
        crown.color = 0xf05218;
        crown.secondaryColor = 0xfff4b8;
        crown.startAlpha = 0.94;
        crown.delayMs = 0;
        crown.ageMs = 0;
        crown.lifeMs = 390;

        // Scorched crimson-amber heat shockwave ring
        const ring = this.allocShape();
        ring.kind = SHAPE_KIND_RING;
        ring.x = x;
        ring.y = y;
        ring.radius = radius;
        ring.startScale = 0.88;
        ring.endScale = 1.44;
        ring.startWidth = 5;
        ring.endWidth = 1;
        ring.color = 0xff6e1a;
        ring.secondaryColor = 0xfff4b8;
        ring.startAlpha = 0.88;
        ring.delayMs = 0;
        ring.ageMs = 0;
        ring.lifeMs = 360;

        const count = scaleParticleCount(22, 4);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const angle = -Math.PI * 0.5 + (Math.random() - 0.5) * Math.PI * 1.45;
          const dist = Math.random() * radius * 0.72;
          p.x = x + Math.cos(angle) * dist;
          p.y = y + Math.sin(angle) * dist * 0.75;
          p.vx = Math.cos(angle) * (35 + Math.random() * 80);
          p.vy = -85 - Math.random() * 125;
          p.gravity = -65;
          p.size = 2.6 + Math.random() * 3.0;
          p.color = FIRE_PALETTE[i % FIRE_PALETTE.length]!;
          p.alpha = 0.98;
          p.ageMs = 0;
          p.lifeMs = 300 + Math.random() * 130;
          p.rotation = 0;
          p.spin = 0;
          p.wobblePhase = Math.random() * Math.PI * 2;
          p.wobbleAmp = 24 + Math.random() * 20;
          p.kind = i % 3 === 0 ? PARTICLE_KIND_EMBER : PARTICLE_KIND_FLAME_WISP;
        }
        break;
      }

      case ELEMENT_ICE: {
        // Faceted glacial ice spike burst + instant frost-fracture crack web
        const shatter = this.allocShape();
        shatter.kind = SHAPE_KIND_FROST_SHATTER;
        shatter.x = x;
        shatter.y = y;
        shatter.radius = radius;
        shatter.startScale = 0.35;
        shatter.endScale = 1.12;
        shatter.startWidth = 2.6;
        shatter.endWidth = 0.8;
        shatter.color = 0xe8f9ff;
        shatter.secondaryColor = 0x2f98de;
        shatter.startAlpha = 0.96;
        shatter.delayMs = 0;
        shatter.ageMs = 0;
        shatter.lifeMs = 400;

        // Crisp crystalline frost ring expanding behind the spikes
        const hex = this.allocShape();
        hex.kind = SHAPE_KIND_HEX_RING;
        hex.x = x;
        hex.y = y;
        hex.radius = radius;
        hex.startScale = 0.82;
        hex.endScale = 1.42;
        hex.startWidth = 4.2;
        hex.endWidth = 1;
        hex.color = 0x9be8ff;
        hex.secondaryColor = 0xffffff;
        hex.startAlpha = 0.92;
        hex.delayMs = 20;
        hex.ageMs = 0;
        hex.lifeMs = 360;

        const count = scaleParticleCount(18, 4);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.32;
          const speed = 95 + Math.random() * 135;
          p.x = x + Math.cos(angle) * radius * 0.32;
          p.y = y + Math.sin(angle) * radius * 0.32;
          p.vx = Math.cos(angle) * speed;
          p.vy = Math.sin(angle) * speed;
          p.gravity = 45;
          p.size = 3.8 + Math.random() * 3.0;
          p.color = ICE_PALETTE[i % ICE_PALETTE.length]!;
          p.alpha = 0.98;
          p.ageMs = 0;
          p.lifeMs = 290 + Math.random() * 115;
          p.rotation = angle;
          p.spin = (Math.random() > 0.5 ? 1 : -1) * (4.5 + Math.random() * 5.5);
          p.wobblePhase = 0;
          p.wobbleAmp = 0;
          p.kind = PARTICLE_KIND_DIAMOND;
        }
        break;
      }

      case ELEMENT_COLD_FIRE: {
        // Intertwining twin-vortex flame & frost arcs + alternating flame tongues & faceted ice spikes
        const vortex = this.allocShape();
        vortex.kind = SHAPE_KIND_COLDFIRE_VORTEX;
        vortex.x = x;
        vortex.y = y;
        vortex.radius = radius;
        vortex.startScale = 0.48;
        vortex.endScale = 1.18;
        vortex.startWidth = 0;
        vortex.endWidth = 0;
        vortex.color = 0xff6e1a;
        vortex.secondaryColor = 0x3ac8ff;
        vortex.startAlpha = 0.96;
        vortex.delayMs = 0;
        vortex.ageMs = 0;
        vortex.lifeMs = 430;

        const fireRing = this.allocShape();
        fireRing.kind = SHAPE_KIND_RING;
        fireRing.x = x;
        fireRing.y = y;
        fireRing.radius = radius;
        fireRing.startScale = 0.88;
        fireRing.endScale = 1.44;
        fireRing.startWidth = 4;
        fireRing.endWidth = 1;
        fireRing.color = 0xff7b29;
        fireRing.secondaryColor = 0xfff4b8;
        fireRing.startAlpha = 0.86;
        fireRing.delayMs = 0;
        fireRing.ageMs = 0;
        fireRing.lifeMs = 380;

        const iceRing = this.allocShape();
        iceRing.kind = SHAPE_KIND_HEX_RING;
        iceRing.x = x;
        iceRing.y = y;
        iceRing.radius = radius;
        iceRing.startScale = 0.86;
        iceRing.endScale = 1.48;
        iceRing.startWidth = 3.8;
        iceRing.endWidth = 1;
        iceRing.color = 0x7ae2ff;
        iceRing.secondaryColor = 0xffffff;
        iceRing.startAlpha = 0.9;
        iceRing.delayMs = 40;
        iceRing.ageMs = 0;
        iceRing.lifeMs = 390;

        const count = scaleParticleCount(24, 4);
        for (let i = 0; i < count; i++) {
          const p = this.allocParticle();
          const isFire = i % 2 === 0;
          const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.25;
          const speed = 85 + Math.random() * 125;
          p.x = x + Math.cos(angle) * radius * 0.3;
          p.y = y + Math.sin(angle) * radius * 0.3;
          p.vx = Math.cos(angle) * speed;
          p.vy = isFire ? Math.sin(angle) * speed - 65 : Math.sin(angle) * speed;
          p.gravity = isFire ? -55 : 48;
          p.size = isFire ? 2.8 + Math.random() * 2.6 : 3.8 + Math.random() * 2.8;
          p.color = isFire
            ? FIRE_PALETTE[i % FIRE_PALETTE.length]!
            : ICE_PALETTE[i % ICE_PALETTE.length]!;
          p.alpha = 0.98;
          p.ageMs = 0;
          p.lifeMs = 320 + Math.random() * 120;
          p.rotation = angle;
          p.spin = isFire ? 0 : (Math.random() > 0.5 ? 1 : -1) * 5.5;
          p.wobblePhase = Math.random() * Math.PI * 2;
          p.wobbleAmp = isFire ? 22 : 0;
          p.kind = isFire ? PARTICLE_KIND_FLAME_WISP : PARTICLE_KIND_DIAMOND;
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

  /** Heavy oak-table dust & brass-spark impact shockwave when an enemy token slams in (`320ms`). */
  spawnLandingImpact(x: number, y: number, radius: number): void {
    if (prefersReducedMotion()) return;

    const ring = this.allocShape();
    ring.kind = SHAPE_KIND_RING;
    ring.x = x;
    ring.y = y;
    ring.radius = radius;
    ring.startScale = 0.88;
    ring.endScale = 1.48;
    ring.startWidth = 5;
    ring.endWidth = 1;
    ring.color = 0xefc337;
    ring.secondaryColor = 0xfff2c6;
    ring.startAlpha = 0.78;
    ring.delayMs = 0;
    ring.ageMs = 0;
    ring.lifeMs = 300;

    const dustCount = scaleParticleCount(12, 4);
    for (let i = 0; i < dustCount; i++) {
      const p = this.allocParticle();
      const angle = (i / Math.max(1, dustCount)) * Math.PI * 2 + (Math.random() - 0.5) * 0.35;
      const speed = 70 + Math.random() * 95;
      p.x = x + Math.cos(angle) * radius * 0.75;
      p.y = y + Math.sin(angle) * radius * 0.75;
      p.vx = Math.cos(angle) * speed;
      p.vy = Math.sin(angle) * speed;
      p.gravity = 55;
      p.size = 2.4 + Math.random() * 2.2;
      p.color = i % 3 === 0 ? 0xffdf78 : i % 2 === 0 ? 0xb8a378 : 0x7c7060;
      p.alpha = 0.85;
      p.ageMs = 0;
      p.lifeMs = 240 + Math.random() * 140;
      p.rotation = angle;
      p.spin = 0;
      p.wobblePhase = 0;
      p.wobbleAmp = 0;
      p.kind = PARTICLE_KIND_CIRCLE;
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
      } else if (s.kind === SHAPE_KIND_FLAME_CROWN) {
        // 3-layer organic roaring flame tongues (scarlet outer -> solar gold mid -> white-hot core)
        const rise = Math.sin(Math.min(1, t * 1.15) * Math.PI * 0.5);
        const tongueCount = useGlow ? FLAME_CROWN_ANGLES.length : 5;
        const innerR = s.radius * (0.28 + eased * 0.25);
        for (let i = 0; i < tongueCount; i++) {
          const angle = FLAME_CROWN_ANGLES[i]!;
          const reach = FLAME_CROWN_REACH[i]!;
          const tipLen = s.radius * reach * (0.35 + rise * 0.72) * (1 - t * 0.25);
          const halfSpread = s.radius * (0.24 - t * 0.08);
          const flicker = Math.sin(t * 26 + i * 1.9) * (s.radius * 0.11);
          drawFlameTongue(g, s.x, s.y, angle, innerR, tipLen, halfSpread, flicker, 0xe03212, alpha * 0.78);
          drawFlameTongue(
            g,
            s.x,
            s.y,
            angle,
            innerR * 0.92,
            tipLen * 0.76,
            halfSpread * 0.68,
            flicker * 0.7,
            0xff9c24,
            alpha * 0.9,
          );
          if (t < 0.62) {
            drawFlameTongue(
              g,
              s.x,
              s.y,
              angle,
              innerR * 0.85,
              tipLen * 0.48,
              halfSpread * 0.4,
              flicker * 0.4,
              0xfff7c2,
              alpha * (1 - t / 0.62) * 0.95,
            );
          }
        }
        // Blazing incandescent heart during initial flash
        if (t < 0.45) {
          const coreAlpha = (1 - t / 0.45) * 0.65;
          g.circle(s.x, s.y, s.radius * (0.58 + eased * 0.22));
          g.fill({ color: 0xffe484, alpha: coreAlpha });
        }
      } else if (s.kind === SHAPE_KIND_FROST_SHATTER) {
        // 1. Instant jagged crystalline frost-fracture crack web across the token face
        if (t < 0.72) {
          const crackProgress = Math.min(1, t / 0.22);
          const crackAlpha = (1 - t / 0.72) * 0.92;
          const crackReach = s.radius * 0.92 * easeOutQuad(crackProgress);
          for (let i = 0; i < FROST_CRACK_ANGLES.length; i++) {
            const a = FROST_CRACK_ANGLES[i]!;
            const zig = (i % 2 === 0 ? 1 : -1) * 0.22;
            const midR = crackReach * 0.54;
            const mx = s.x + Math.cos(a + zig) * midR;
            const my = s.y + Math.sin(a + zig) * midR;
            const ex = s.x + Math.cos(a) * crackReach;
            const ey = s.y + Math.sin(a) * crackReach;
            if (useGlow) {
              g.moveTo(s.x, s.y).lineTo(mx, my).lineTo(ex, ey);
              g.stroke({ color: 0x5cc9ff, width: 4.5 * crackAlpha, alpha: crackAlpha * 0.42 });
            }
            g.moveTo(s.x, s.y).lineTo(mx, my).lineTo(ex, ey);
            g.stroke({ color: 0xffffff, width: Math.max(1, 2.2 * crackAlpha), alpha: crackAlpha });
            // Side crystalline branch
            const branchA = a - zig * 2.1;
            const bx = mx + Math.cos(branchA) * crackReach * 0.34;
            const by = my + Math.sin(branchA) * crackReach * 0.34;
            g.moveTo(mx, my).lineTo(bx, by);
            g.stroke({ color: 0xc8f4ff, width: Math.max(0.8, 1.4 * crackAlpha), alpha: crackAlpha * 0.85 });
          }
        }
        // 2. Faceted 2-tone glacial ice spikes shooting outward from the token rim
        const spikeCount = useGlow ? ICE_SPIKE_ANGLES.length : 6;
        const innerR = s.radius * (0.22 + eased * 0.42);
        for (let i = 0; i < spikeCount; i++) {
          const angle = ICE_SPIKE_ANGLES[i]!;
          const reach = ICE_SPIKE_REACH[i]!;
          const tipLen = s.radius * reach * (0.3 + eased * 0.68) * (1 - t * 0.2);
          const halfW = s.radius * (0.14 - t * 0.045);
          drawFacetedIceSpike(
            g,
            s.x,
            s.y,
            angle,
            innerR,
            tipLen,
            halfW,
            0xe8f9ff,
            0x2a94de,
            alpha,
          );
        }
      } else if (s.kind === SHAPE_KIND_COLDFIRE_VORTEX) {
        // Counter-swirling twin elemental vortex ribbons (blazing flame CW + glacial frost CCW)
        const spin = eased * 1.45;
        const baseR = s.radius * (0.72 + eased * 0.34);
        const armW = s.radius * (0.22 - t * 0.11);
        // Blazing Fire vortex arm (clockwise)
        drawVortexArm(g, s.x, s.y, -Math.PI * 0.85 + spin, Math.PI * 0.95, baseR, armW, 0xe63b14, alpha * 0.78);
        drawVortexArm(g, s.x, s.y, -Math.PI * 0.75 + spin, Math.PI * 0.78, baseR * 0.98, armW * 0.62, 0xffa629, alpha * 0.92);
        drawVortexArm(g, s.x, s.y, -Math.PI * 0.55 + spin, Math.PI * 0.48, baseR * 0.97, armW * 0.28, 0xfff7c2, alpha * 0.95);
        // Piercing Ice vortex arm (counter-clockwise, opposing side)
        drawVortexArm(g, s.x, s.y, Math.PI * 0.15 - spin, Math.PI * 0.95, baseR, armW, 0x268cd6, alpha * 0.78);
        drawVortexArm(g, s.x, s.y, Math.PI * 0.25 - spin, Math.PI * 0.78, baseR * 1.02, armW * 0.62, 0x7ae2ff, alpha * 0.92);
        drawVortexArm(g, s.x, s.y, Math.PI * 0.42 - spin, Math.PI * 0.48, baseR * 1.03, armW * 0.28, 0xffffff, alpha * 0.96);

        // Alternating Flame Tongues (even slots) & Faceted Ice Spikes (odd slots) erupting around rim
        const innerR = s.radius * (0.34 + eased * 0.34);
        const slotCount = useGlow ? 8 : 6;
        for (let i = 0; i < slotCount; i++) {
          const a = (i / slotCount) * Math.PI * 2 - Math.PI * 0.5;
          const tipLen = s.radius * (0.55 + eased * 0.55) * (1 - t * 0.22);
          if (i % 2 === 0) {
            const flicker = Math.sin(t * 24 + i * 2.1) * (s.radius * 0.09);
            drawFlameTongue(g, s.x, s.y, a, innerR, tipLen * 1.08, s.radius * 0.18, flicker, 0xf05218, alpha * 0.84);
            drawFlameTongue(g, s.x, s.y, a, innerR, tipLen * 0.68, s.radius * 0.1, flicker * 0.6, 0xffe484, alpha * 0.92);
          } else {
            drawFacetedIceSpike(g, s.x, s.y, a, innerR, tipLen * 1.15, s.radius * 0.12, 0xe8f9ff, 0x2a94de, alpha * 0.94);
          }
        }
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
        // Elongated razor-sharp crystal icicle shard with white specular ridge
        const c = Math.cos(p.rotation);
        const s = Math.sin(p.rotation);
        const rx = sz * 2.25;
        const ry = sz * 0.62;
        const tipX = p.x + c * rx;
        const tipY = p.y + s * rx;
        const tailX = p.x - c * rx * 0.85;
        const tailY = p.y - s * rx * 0.85;
        g.moveTo(tipX, tipY);
        g.lineTo(p.x - s * ry, p.y + c * ry);
        g.lineTo(tailX, tailY);
        g.lineTo(p.x + s * ry, p.y - c * ry);
        g.closePath();
        g.fill({ color: p.color, alpha });
        g.moveTo(tailX, tailY);
        g.lineTo(tipX, tipY);
        g.stroke({ color: 0xffffff, width: 1.0, alpha: alpha * 0.78 });
      } else if (p.kind === PARTICLE_KIND_FLAME_WISP) {
        // Upward-stretching tapered teardrop flame wisp aligned with velocity
        const vLen = Math.hypot(p.vx, p.vy) || 1;
        const dx = p.vx / vLen;
        const dy = p.vy / vLen;
        const nx = -dy;
        const ny = dx;
        const tip = sz * 2.4;
        const tail = sz * 1.4;
        const hw = sz * 0.82;
        if (useGlow) {
          g.circle(p.x, p.y, sz * 1.6);
          g.fill({ color: p.color, alpha: alpha * 0.24 });
        }
        g.moveTo(p.x + dx * tip, p.y + dy * tip);
        g.lineTo(p.x + nx * hw, p.y + ny * hw);
        g.lineTo(p.x - dx * tail, p.y - dy * tail);
        g.lineTo(p.x - nx * hw, p.y - ny * hw);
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
