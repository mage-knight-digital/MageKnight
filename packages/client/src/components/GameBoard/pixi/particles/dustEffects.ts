/**
 * Dust & Conquest Impact Effects
 *
 * Naturalistic dust burst effects for tile landings, hero steps, and conquest stamps.
 * Scales particle density automatically for SwiftShader (0.4x) and reduced-motion (0).
 */

import { Container, Graphics } from "pixi.js";
import { scaleParticleCount, shouldUseGlowHalos } from "../../../../utils/juiceCapabilities";
import { prefersReducedMotion } from "../../../../utils/reducedMotion";
import type { PixelPosition } from "../types";
import { HEX_SIZE } from "../types";
import type { DustParticle } from "./types";

const MINI_DUST_LAYER1_COLORS = [0x9a9a9a, 0x8b8b8b, 0xa0a0a0] as const;
const MINI_DUST_LAYER2_COLORS = [0xa8a8a8, 0xb0b0b0] as const;
const WARM_OCHRE_LAYER1_COLORS = [0xc8bca4, 0xb0a38b, 0xc0b39a] as const;
const WARM_OCHRE_LAYER2_COLORS = [0xd1c6b0, 0xb8aa90] as const;
const DUST_LAYER1_COLORS = [0x9a9a9a, 0x8b8b8b, 0xa0a0a0] as const;
const DUST_LAYER2_COLORS = [0xa8a8a8, 0xb0b0b0, 0x989898] as const;
const CONQUEST_SPARK_COLORS = [0xffefad, 0xefc337, 0xd4a428] as const;

const CONQUEST_GOLD_COLOR = 0xefc337;
const CONQUEST_RING_DURATION_MS = 420;
const CONQUEST_REDUCED_MOTION_DURATION_MS = 160;
const MAX_TILE_DUST_LIFE_MS = 580;

export interface MiniDustBurstOptions {
  /** Use warm parchment-ochre tabletop dust (hero steps & conquests). */
  readonly warmOchre?: boolean;
  /** Maximum lifetime cap in ms (e.g. 380ms for crisp hero-step puffs). */
  readonly maxLifeMs?: number;
  /** Optional total GPU puff count (scaled via juiceCapabilities on SwiftShader/reduced-motion). */
  readonly baseCount?: number;
}

/**
 * Mini dust burst for smaller objects (hero steps, enemies, tokens)
 * Scaled down version of the main dust burst
 */
export class MiniDustBurstEffect {
  private particles: DustParticle[] = [];
  private graphics: Graphics;
  private isActive = true;
  private readonly createdAt = performance.now();
  private hasTicked = false;
  private onComplete?: () => void;
  private options?: MiniDustBurstOptions;

  constructor(
    private container: Container,
    private center: PixelPosition,
    private radius: number = 20,
    onComplete?: () => void,
    options?: MiniDustBurstOptions
  ) {
    this.graphics = new Graphics();
    this.container.addChild(this.graphics);
    this.onComplete = onComplete;
    this.options = options;
    this.spawn();
    if (this.particles.length === 0) {
      this.destroy();
    }
  }

  getParticleCount(): number {
    return this.particles.length;
  }

  isAlive(): boolean {
    return this.isActive;
  }

  private spawn(): void {
    if (prefersReducedMotion()) {
      return;
    }

    const warmOchre = Boolean(this.options?.warmOchre);
    const layer1Palette = warmOchre ? WARM_OCHRE_LAYER1_COLORS : MINI_DUST_LAYER1_COLORS;
    const layer2Palette = warmOchre ? WARM_OCHRE_LAYER2_COLORS : MINI_DUST_LAYER2_COLORS;

    let layer1Count: number;
    let layer2Count: number;
    if (this.options?.baseCount !== undefined) {
      const scaledTotal = scaleParticleCount(this.options.baseCount, Math.min(3, this.options.baseCount));
      layer1Count = Math.ceil(scaledTotal * 0.65);
      layer2Count = Math.max(0, scaledTotal - layer1Count);
    } else {
      layer1Count = scaleParticleCount(6, 2);
      layer2Count = scaleParticleCount(4, 1);
    }

    const maxLife1 = this.options?.maxLifeMs ?? 600;
    const minLife1 = Math.min(maxLife1, Math.round(maxLife1 * 0.58));
    const maxLife2 = this.options?.maxLifeMs ? Math.round(this.options.maxLifeMs * 0.85) : 450;
    const minLife2 = Math.min(maxLife2, Math.round(maxLife2 * 0.55));

    // Layer 1: Mid-ground dust puffs kicking cleanly outward around token rim
    const baseOutward1 = warmOchre ? 56 : 8;
    const randOutward1 = warmOchre ? 58 : 15;
    const vyFactor1 = warmOchre ? 0.85 : 0.25;
    const startSz1 = warmOchre ? 9 : 3;
    const endSz1 = warmOchre ? 22 : 8;
    const startAlpha1 = warmOchre ? 0.8 : 0.35;

    for (let i = 0; i < layer1Count; i++) {
      const angle = (i / Math.max(1, layer1Count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.55;
      const startX = this.center.x + Math.cos(angle) * this.radius;
      const startY = this.center.y + Math.sin(angle) * this.radius;
      const outwardSpeed = baseOutward1 + Math.random() * randOutward1;
      const life = minLife1 + Math.random() * Math.max(0, maxLife1 - minLife1);

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * vyFactor1,
        life,
        maxLife: maxLife1,
        size: startSz1 + Math.random() * 3,
        startSize: startSz1,
        endSize: endSz1,
        color: layer1Palette[Math.floor(Math.random() * layer1Palette.length)] ?? layer1Palette[0],
        alpha: startAlpha1,
        startAlpha: startAlpha1,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 0.6,
        gravity: 5,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 3 + Math.random() * 2,
        turbulenceAmp: 3 + Math.random() * 2,
        layer: 1,
      });
    }

    // Layer 2: Brighter foreground rim puffs
    const baseOutward2 = warmOchre ? 68 : 12;
    const randOutward2 = warmOchre ? 64 : 18;
    const vyFactor2 = warmOchre ? 0.88 : 0.3;
    const startSz2 = warmOchre ? 7 : 2;
    const endSz2 = warmOchre ? 17 : 5;
    const startAlpha2 = warmOchre ? 0.72 : 0.45;

    for (let i = 0; i < layer2Count; i++) {
      const angle = (i / Math.max(1, layer2Count)) * Math.PI * 2 + 0.45 + (Math.random() - 0.5) * 0.5;
      const startX = this.center.x + Math.cos(angle) * (this.radius * 1.08);
      const startY = this.center.y + Math.sin(angle) * (this.radius * 1.08);
      const outwardSpeed = baseOutward2 + Math.random() * randOutward2;
      const life = minLife2 + Math.random() * Math.max(0, maxLife2 - minLife2);

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * vyFactor2,
        life,
        maxLife: maxLife2,
        size: startSz2 + Math.random() * 2,
        startSize: startSz2,
        endSize: endSz2,
        color: layer2Palette[Math.floor(Math.random() * layer2Palette.length)] ?? layer2Palette[0],
        alpha: startAlpha2,
        startAlpha: startAlpha2,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 0.8,
        gravity: 8,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 4 + Math.random() * 2,
        turbulenceAmp: 2 + Math.random() * 2,
        layer: 2,
      });
    }
  }

  update(deltaMs: number, nowMs?: number): boolean {
    if (!this.isActive) return false;

    let stepMs: number;
    if (nowMs !== undefined) {
      if (!this.hasTicked) {
        this.hasTicked = true;
        stepMs = Math.max(0, Math.min(deltaMs, nowMs - this.createdAt));
      } else {
        stepMs = Math.max(0, deltaMs);
      }
    } else {
      stepMs = deltaMs;
    }

    const dt = Math.min(stepMs, 100) / 1000;

    for (let i = this.particles.length - 1; i >= 0; i--) {
      const p = this.particles[i];
      if (!p) continue;
      p.life -= stepMs;

      if (p.life <= 0) {
        const last = this.particles.length - 1;
        if (i !== last) {
          this.particles[i] = this.particles[last]!;
        }
        this.particles.pop();
        continue;
      }

      // Physics with drag
      const drag = 0.96;
      p.vx *= drag;
      p.vy *= drag;
      p.vy += p.gravity * dt * 6;

      // Turbulence
      p.turbulencePhase += p.turbulenceSpeed * dt;
      const wobbleX = Math.sin(p.turbulencePhase) * p.turbulenceAmp * dt;
      const wobbleY =
        Math.cos(p.turbulencePhase * 0.7) * p.turbulenceAmp * 0.5 * dt;

      p.x += p.vx * dt + wobbleX;
      p.y += p.vy * dt + wobbleY;
      p.rotation += p.rotationSpeed * dt;

      const progress = 1 - p.life / p.maxLife;
      const sizeProgress = 1 - Math.pow(1 - progress, 2);
      p.size = p.startSize + (p.endSize - p.startSize) * sizeProgress;
      const fadeProgress = progress * progress;
      p.alpha = p.startAlpha * (1 - fadeProgress);
    }

    this.render();

    if (this.particles.length === 0) {
      this.destroy();
      return false;
    }

    return true;
  }

  private render(): void {
    this.graphics.clear();

    // Render in fixed layer order (1 -> 2) with zero array copy or sort allocations.
    for (let layer = 1; layer <= 2; layer++) {
      for (let i = 0; i < this.particles.length; i++) {
        const p = this.particles[i];
        if (!p || p.layer !== layer) continue;
        this.graphics
          .circle(p.x, p.y, p.size)
          .fill({ color: p.color, alpha: p.alpha });
      }
    }
  }

  destroy(): void {
    if (!this.isActive) return;
    this.isActive = false;
    if (!this.container.destroyed && !this.graphics.destroyed) {
      this.container.removeChild(this.graphics);
    }
    if (!this.graphics.destroyed) {
      this.graphics.destroy();
    }
    if (this.onComplete) {
      this.onComplete();
    }
  }
}

/**
 * Dust puff effect - spreads outward along the ground from tile edges
 * More naturalistic: layered particles with turbulence and varied sizes
 * Inspired by real dust physics - heavier particles settle, lighter ones drift
 */
export class DustBurstEffect {
  private particles: DustParticle[] = [];
  private graphics: Graphics;
  private isActive = true;
  private readonly createdAt = performance.now();
  private hasTicked = false;
  private onComplete?: () => void;

  constructor(
    private container: Container,
    private center: PixelPosition,
    onComplete?: () => void
  ) {
    this.graphics = new Graphics();
    this.container.addChild(this.graphics);
    this.onComplete = onComplete;
    this.spawn();
    if (this.particles.length === 0) {
      this.destroy();
    }
  }

  getParticleCount(): number {
    return this.particles.length;
  }

  isAlive(): boolean {
    return this.isActive;
  }

  private spawn(): void {
    if (prefersReducedMotion()) {
      return;
    }

    const tileRadius = HEX_SIZE * 2.2;
    const totalCount = scaleParticleCount(32, 13);
    const layer0Count = Math.round(totalCount * 0.25);
    const layer1Count = Math.round(totalCount * 0.4375);
    const layer2Count = Math.max(0, totalCount - layer0Count - layer1Count);

    // Layer 0: Background wisps - large, faint, slow (max life <= 580ms)
    for (let i = 0; i < layer0Count; i++) {
      const angle = Math.random() * Math.PI * 2;
      const startX = this.center.x + Math.cos(angle) * (tileRadius * 0.9);
      const startY = this.center.y + Math.sin(angle) * (tileRadius * 0.9);
      const outwardSpeed = 8 + Math.random() * 12;

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * 0.2,
        life: 360 + Math.random() * (MAX_TILE_DUST_LIFE_MS - 360),
        maxLife: MAX_TILE_DUST_LIFE_MS,
        size: 18 + Math.random() * 12,
        startSize: 15,
        endSize: 30,
        color: 0x8a8a8a,
        alpha: 0.12,
        startAlpha: 0.15,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 0.3,
        gravity: 3,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 2 + Math.random() * 2,
        turbulenceAmp: 8 + Math.random() * 6,
        layer: 0,
      });
    }

    // Layer 1: Mid-ground dust - medium size, moderate opacity
    for (let i = 0; i < layer1Count; i++) {
      const angle = Math.random() * Math.PI * 2;
      const startX = this.center.x + Math.cos(angle) * tileRadius;
      const startY = this.center.y + Math.sin(angle) * tileRadius;
      const outwardSpeed = 12 + Math.random() * 20;

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * 0.25,
        life: 300 + Math.random() * 220,
        maxLife: 520,
        size: 8 + Math.random() * 6,
        startSize: 6,
        endSize: 16,
        color: DUST_LAYER1_COLORS[Math.floor(Math.random() * DUST_LAYER1_COLORS.length)] ?? 0x9a9a9a,
        alpha: 0.25,
        startAlpha: 0.28,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 0.6,
        gravity: 6,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 3 + Math.random() * 3,
        turbulenceAmp: 4 + Math.random() * 4,
        layer: 1,
      });
    }

    // Layer 2: Foreground puffs - smaller, more opaque, faster settling
    for (let i = 0; i < layer2Count; i++) {
      const angle = Math.random() * Math.PI * 2;
      const startX = this.center.x + Math.cos(angle) * (tileRadius * 1.05);
      const startY = this.center.y + Math.sin(angle) * (tileRadius * 1.05);
      const outwardSpeed = 18 + Math.random() * 25;

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * 0.3,
        life: 240 + Math.random() * 190,
        maxLife: 430,
        size: 4 + Math.random() * 4,
        startSize: 4,
        endSize: 10,
        color: DUST_LAYER2_COLORS[Math.floor(Math.random() * DUST_LAYER2_COLORS.length)] ?? 0xa8a8a8,
        alpha: 0.35,
        startAlpha: 0.4,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 0.8,
        gravity: 12,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 4 + Math.random() * 3,
        turbulenceAmp: 2 + Math.random() * 3,
        layer: 2,
      });
    }
  }

  update(deltaMs: number, nowMs?: number): boolean {
    if (!this.isActive) return false;

    let stepMs: number;
    if (nowMs !== undefined) {
      if (!this.hasTicked) {
        this.hasTicked = true;
        stepMs = Math.max(0, Math.min(deltaMs, nowMs - this.createdAt));
      } else {
        stepMs = Math.max(0, deltaMs);
      }
    } else {
      stepMs = deltaMs;
    }

    const dt = Math.min(stepMs, 100) / 1000;

    for (let i = this.particles.length - 1; i >= 0; i--) {
      const p = this.particles[i];
      if (!p) continue;
      p.life -= stepMs;

      if (p.life <= 0) {
        const last = this.particles.length - 1;
        if (i !== last) {
          this.particles[i] = this.particles[last]!;
        }
        this.particles.pop();
        continue;
      }

      // Physics with drag
      const drag = 0.97 + p.layer * 0.005; // Heavier particles (layer 2) have less drag
      p.vx *= drag;
      p.vy *= drag;
      p.vy += p.gravity * dt * 8;

      // Turbulence - organic wobble
      p.turbulencePhase += p.turbulenceSpeed * dt;
      const wobbleX = Math.sin(p.turbulencePhase) * p.turbulenceAmp * dt;
      const wobbleY =
        Math.cos(p.turbulencePhase * 0.7) * p.turbulenceAmp * 0.5 * dt;

      p.x += p.vx * dt + wobbleX;
      p.y += p.vy * dt + wobbleY;
      p.rotation += p.rotationSpeed * dt;

      // Interpolate properties with smooth easing
      const progress = 1 - p.life / p.maxLife;
      // Ease out cubic for more natural growth
      const sizeProgress = 1 - Math.pow(1 - progress, 2);
      p.size = p.startSize + (p.endSize - p.startSize) * sizeProgress;
      // Fade with ease-in for lingering effect
      const fadeProgress = progress * progress;
      p.alpha = p.startAlpha * (1 - fadeProgress);
    }

    this.render();

    if (this.particles.length === 0) {
      this.destroy();
      return false;
    }

    return true;
  }

  private render(): void {
    this.graphics.clear();
    const drawHalos = shouldUseGlowHalos();

    // Fixed 3-layer render pass (0 -> 1 -> 2) with zero array copy or sort allocations.
    for (let layer = 0; layer <= 2; layer++) {
      for (let i = 0; i < this.particles.length; i++) {
        const p = this.particles[i];
        if (!p || p.layer !== layer) continue;

        // Outer soft glow for organic edge (skipped on software WebGL)
        if (drawHalos && p.layer < 2) {
          this.graphics
            .circle(p.x, p.y, p.size * 1.4)
            .fill({ color: p.color, alpha: p.alpha * 0.3 });
        }

        // Main dust body
        this.graphics
          .circle(p.x, p.y, p.size)
          .fill({ color: p.color, alpha: p.alpha });

        // Slightly brighter core for depth (skipped on software WebGL)
        if (drawHalos && p.size > 6) {
          this.graphics
            .circle(p.x, p.y, p.size * 0.5)
            .fill({ color: p.color, alpha: p.alpha * 0.4 });
        }
      }
    }
  }

  destroy(): void {
    if (!this.isActive) return;
    this.isActive = false;
    if (!this.container.destroyed && !this.graphics.destroyed) {
      this.container.removeChild(this.graphics);
    }
    if (!this.graphics.destroyed) {
      this.graphics.destroy();
    }
    if (this.onComplete) {
      this.onComplete();
    }
  }
}

interface ConquestSpark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  size: number;
  color: number;
}

/**
 * Golden radial conquest impact when a hero stamps a shield onto a Keep, Mage Tower,
 * Monastery, or City.
 * - Normal motion: 420ms expanding antique-gold ring (10 -> 44px) + 12 GPU / 5 SwiftShader golden sparks.
 * - Reduced motion: 160ms static antique-gold glow fade only (zero sparks, zero expansion motion).
 */
export class ConquestStampEffect {
  private graphics: Graphics;
  private sparks: ConquestSpark[] = [];
  private elapsedMs = 0;
  private readonly durationMs: number;
  private readonly reducedMotion: boolean;
  private isActive = true;
  private readonly createdAt = performance.now();
  private hasTicked = false;
  private onComplete?: () => void;

  constructor(
    private container: Container,
    private center: PixelPosition,
    onComplete?: () => void
  ) {
    this.graphics = new Graphics();
    this.graphics.label = "conquest-stamp-fx";
    this.container.addChild(this.graphics);
    this.onComplete = onComplete;
    this.reducedMotion = prefersReducedMotion();
    this.durationMs = this.reducedMotion
      ? CONQUEST_REDUCED_MOTION_DURATION_MS
      : CONQUEST_RING_DURATION_MS;

    if (!this.reducedMotion) {
      this.spawnSparks();
    }
    this.render();
  }

  getSparkCount(): number {
    return this.sparks.length;
  }

  getParticleCount(): number {
    return this.sparks.length;
  }

  isAlive(): boolean {
    return this.isActive;
  }

  private spawnSparks(): void {
    const sparkCount = scaleParticleCount(12, 5);
    for (let i = 0; i < sparkCount; i++) {
      const baseAngle = (Math.PI * 2 * i) / Math.max(1, sparkCount);
      const angle = baseAngle + (Math.random() - 0.5) * 0.4;
      const speed = 58 + Math.random() * 68;
      const maxLife = 260 + Math.random() * 140;
      this.sparks.push({
        x: this.center.x + Math.cos(angle) * 8,
        y: this.center.y + Math.sin(angle) * 8,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed - 12,
        life: maxLife,
        maxLife,
        size: 1.8 + Math.random() * 1.6,
        color: CONQUEST_SPARK_COLORS[i % CONQUEST_SPARK_COLORS.length] ?? CONQUEST_GOLD_COLOR,
      });
    }
  }

  update(deltaMs: number, nowMs?: number): boolean {
    if (!this.isActive) return false;

    let stepMs: number;
    if (nowMs !== undefined) {
      if (!this.hasTicked) {
        this.hasTicked = true;
        stepMs = Math.max(0, Math.min(deltaMs, nowMs - this.createdAt));
      } else {
        stepMs = Math.max(0, deltaMs);
      }
    } else {
      stepMs = deltaMs;
    }

    this.elapsedMs += Math.max(0, stepMs);
    const dt = Math.min(Math.max(0, stepMs), 100) / 1000;

    for (let i = this.sparks.length - 1; i >= 0; i--) {
      const s = this.sparks[i];
      if (!s) continue;
      s.life -= stepMs;
      if (s.life <= 0) {
        const last = this.sparks.length - 1;
        if (i !== last) {
          this.sparks[i] = this.sparks[last]!;
        }
        this.sparks.pop();
        continue;
      }
      s.vx *= 0.94;
      s.vy = s.vy * 0.94 + 45 * dt;
      s.x += s.vx * dt;
      s.y += s.vy * dt;
    }

    if (this.elapsedMs >= this.durationMs && this.sparks.length === 0) {
      this.destroy();
      return false;
    }

    this.render();
    return true;
  }

  private render(): void {
    this.graphics.clear();

    const progress = Math.min(1, this.elapsedMs / this.durationMs);
    if (this.reducedMotion) {
      const alpha = 0.48 * (1 - progress);
      if (alpha > 0.01) {
        this.graphics
          .circle(this.center.x, this.center.y, 26)
          .fill({ color: CONQUEST_GOLD_COLOR, alpha });
      }
      return;
    }

    if (progress < 1) {
      const eased = 1 - Math.pow(1 - progress, 3);
      const radius = 10 + (44 - 10) * eased;
      const ringAlpha = 0.9 * (1 - progress);
      const strokeWidth = Math.max(1.2, 3.6 * (1 - progress * 0.65));

      this.graphics
        .circle(this.center.x, this.center.y, radius)
        .stroke({ color: CONQUEST_GOLD_COLOR, width: strokeWidth, alpha: ringAlpha });

      if (shouldUseGlowHalos() && progress < 0.5) {
        const glowAlpha = 0.28 * (1 - progress * 2);
        this.graphics
          .circle(this.center.x, this.center.y, radius * 0.72)
          .fill({ color: CONQUEST_GOLD_COLOR, alpha: glowAlpha });
      }
    }

    for (let i = 0; i < this.sparks.length; i++) {
      const s = this.sparks[i];
      if (!s) continue;
      const alpha = Math.max(0, s.life / s.maxLife);
      this.graphics
        .circle(s.x, s.y, s.size)
        .fill({ color: s.color, alpha });
    }
  }

  destroy(): void {
    if (!this.isActive) return;
    this.isActive = false;
    if (!this.container.destroyed && !this.graphics.destroyed) {
      this.container.removeChild(this.graphics);
    }
    if (!this.graphics.destroyed) {
      this.graphics.destroy();
    }
    if (this.onComplete) {
      this.onComplete();
    }
  }
}

interface LevelUpMote {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  color: number;
  life: number;
  maxLife: number;
  isDiamond: boolean;
}

const LEVEL_UP_SWEEP_MS = 240;
const LEVEL_UP_SHOCKWAVE_MS = 500;
const LEVEL_UP_TOTAL_MS = 780;
const LEVEL_UP_REDUCED_MS = 220;
const LEVEL_UP_MOTE_COLORS = [0xfffbe0, 0xffe680, 0xffcf40, 0xe8a825] as const;

/**
 * Diablo 3-inspired Level Up celebration rendered above the hero token (`layers.ui`):
 * 1. Golden pillar of light slams down onto the hero.
 * 2. Radiant elliptical halo ring sweeps top-to-bottom across the hero token (`0-240ms`).
 * 3. On foot impact (`240ms`), dual golden shockwave rings explode outward across the hexes
 *    with rising golden light motes and diamond sparks (`240-780ms`).
 */
export class LevelUpEffect {
  private graphics: Graphics;
  private isActive = true;
  private readonly createdAt = performance.now();
  private hasTicked = false;
  private elapsedMs = 0;
  private readonly reducedMotion: boolean;
  private readonly durationMs: number;
  private shockwaveSpawned = false;
  private motes: LevelUpMote[] = [];
  private onComplete?: () => void;

  constructor(
    private container: Container,
    private center: PixelPosition,
    onComplete?: () => void,
  ) {
    this.reducedMotion = prefersReducedMotion();
    this.durationMs = this.reducedMotion ? LEVEL_UP_REDUCED_MS : LEVEL_UP_TOTAL_MS;
    this.graphics = new Graphics();
    this.graphics.label = "level-up-effect";
    this.graphics.eventMode = "none";
    this.container.addChild(this.graphics);
    this.onComplete = onComplete;
    this.render();
  }

  getParticleCount(): number {
    return this.motes.length;
  }

  isAlive(): boolean {
    return this.isActive;
  }

  private spawnShockwaveMotes(): void {
    const count = scaleParticleCount(24, 6);
    for (let i = 0; i < count; i++) {
      const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.25;
      const startR = 54 + Math.random() * 14;
      const radialSpeed = 120 + Math.random() * 150;
      const maxLife = 360 + Math.random() * 180;
      this.motes.push({
        x: this.center.x + Math.cos(angle) * startR,
        y: this.center.y + Math.sin(angle) * startR * 0.85,
        vx: Math.cos(angle) * radialSpeed,
        vy: Math.sin(angle) * radialSpeed * 0.78 - 35 - Math.random() * 45,
        size: 3.0 + Math.random() * 3.0,
        color: LEVEL_UP_MOTE_COLORS[i % LEVEL_UP_MOTE_COLORS.length]!,
        life: maxLife,
        maxLife,
        isDiamond: i % 2 === 0,
      });
    }
  }

  update(deltaMs: number, nowMs?: number): boolean {
    if (!this.isActive) return false;

    let stepMs: number;
    if (nowMs !== undefined) {
      if (!this.hasTicked) {
        this.hasTicked = true;
        stepMs = Math.max(0, Math.min(deltaMs, nowMs - this.createdAt));
      } else {
        stepMs = Math.max(0, deltaMs);
      }
    } else {
      stepMs = deltaMs;
    }

    this.elapsedMs += Math.max(0, stepMs);
    const dt = Math.min(Math.max(0, stepMs), 100) / 1000;

    if (!this.reducedMotion && !this.shockwaveSpawned && this.elapsedMs >= LEVEL_UP_SWEEP_MS) {
      this.shockwaveSpawned = true;
      this.spawnShockwaveMotes();
    }

    for (let i = this.motes.length - 1; i >= 0; i--) {
      const m = this.motes[i];
      if (!m) continue;
      m.life -= stepMs;
      if (m.life <= 0) {
        const last = this.motes.length - 1;
        if (i !== last) {
          this.motes[i] = this.motes[last]!;
        }
        this.motes.pop();
        continue;
      }
      m.vx *= 0.93;
      m.vy = m.vy * 0.94 - 55 * dt;
      m.x += m.vx * dt;
      m.y += m.vy * dt;
    }

    if (this.elapsedMs >= this.durationMs && this.motes.length === 0) {
      this.destroy();
      return false;
    }

    this.render();
    return true;
  }

  private render(): void {
    const g = this.graphics;
    g.clear();
    const { x, y } = this.center;
    const totalProgress = Math.min(1, this.elapsedMs / this.durationMs);

    if (this.reducedMotion) {
      const alpha = 0.72 * (1 - totalProgress);
      if (alpha > 0.01) {
        g.circle(x, y, 66).stroke({ color: 0xffd966, width: 5, alpha });
        g.circle(x, y, 60).fill({ color: 0xfff6c2, alpha: alpha * 0.28 });
      }
      return;
    }

    const useGlow = shouldUseGlowHalos();

    // 1. Vertical Golden Pillar of Light slamming down & dissolving skyward
    const pillarAlpha =
      totalProgress < 0.16
        ? totalProgress / 0.16
        : totalProgress < 0.45
          ? 1
          : Math.max(0, 1 - (totalProgress - 0.45) / 0.55);
    if (pillarAlpha > 0.01) {
      const beamHeight = 290;
      const baseHalfW = 58 * (0.85 + Math.sin(Math.min(1, totalProgress * 2.2) * Math.PI) * 0.22);
      const topHalfW = baseHalfW * 0.36;
      const footY = y + 52;
      const skyY = y - beamHeight;

      if (useGlow) {
        g.moveTo(x - baseHalfW * 1.45, footY)
          .lineTo(x - topHalfW * 1.5, skyY)
          .lineTo(x + topHalfW * 1.5, skyY)
          .lineTo(x + baseHalfW * 1.45, footY)
          .closePath();
        g.fill({ color: 0xffc93c, alpha: pillarAlpha * 0.16 });
      }
      g.moveTo(x - baseHalfW, footY)
        .lineTo(x - topHalfW, skyY)
        .lineTo(x + topHalfW, skyY)
        .lineTo(x + baseHalfW, footY)
        .closePath();
      g.fill({ color: 0xffd966, alpha: pillarAlpha * 0.34 });

      g.moveTo(x - baseHalfW * 0.38, footY)
        .lineTo(x - topHalfW * 0.3, skyY)
        .lineTo(x + topHalfW * 0.3, skyY)
        .lineTo(x + baseHalfW * 0.38, footY)
        .closePath();
      g.fill({ color: 0xfffbe0, alpha: pillarAlpha * 0.55 });
    }

    // 2. Top-to-Bottom Sweeping Golden Halo Ring (0 -> 240ms)
    if (this.elapsedMs <= LEVEL_UP_SWEEP_MS + 40) {
      const sweepT = Math.min(1, this.elapsedMs / LEVEL_UP_SWEEP_MS);
      const sweepY = y - 78 + (78 + 54) * (sweepT * sweepT);
      const sweepFade =
        this.elapsedMs <= LEVEL_UP_SWEEP_MS
          ? 0.96
          : Math.max(0, 1 - (this.elapsedMs - LEVEL_UP_SWEEP_MS) / 40);
      const rx = 68 + sweepT * 10;
      const ry = 24 + sweepT * 6;
      if (useGlow) {
        g.ellipse(x, sweepY, rx, ry).stroke({
          color: 0xffc93c,
          width: 9,
          alpha: sweepFade * 0.35,
        });
      }
      g.ellipse(x, sweepY, rx, ry).stroke({
        color: 0xfffbe0,
        width: 3.8,
        alpha: sweepFade,
      });
    }

    // 3. Dual Golden Ground Shockwaves exploding outward on foot impact (240ms+)
    const shockElapsed = this.elapsedMs - LEVEL_UP_SWEEP_MS;
    if (shockElapsed >= 0 && shockElapsed < LEVEL_UP_SHOCKWAVE_MS) {
      const t = shockElapsed / LEVEL_UP_SHOCKWAVE_MS;
      const eased = 1 - Math.pow(1 - t, 3);
      const r1 = 56 + (212 - 56) * eased;
      const alpha1 = (1 - t) * 0.95;
      const width1 = Math.max(1.4, 7 * (1 - t * 0.72));

      if (useGlow) {
        g.circle(x, y, r1).stroke({ color: 0xffc93c, width: width1 + 6, alpha: alpha1 * 0.28 });
        if (t < 0.4) {
          g.circle(x, y, r1 * 0.85).fill({
            color: 0xffd966,
            alpha: (1 - t / 0.4) * 0.22,
          });
        }
      }
      g.circle(x, y, r1).stroke({ color: 0xffcf40, width: width1, alpha: alpha1 });
      g.circle(x, y, Math.max(4, r1 - 2.5)).stroke({
        color: 0xfffbe0,
        width: Math.max(1, width1 * 0.42),
        alpha: alpha1 * 0.9,
      });
    }

    const shock2Elapsed = shockElapsed - 65;
    if (shock2Elapsed >= 0 && shock2Elapsed < LEVEL_UP_SHOCKWAVE_MS - 65) {
      const t2 = shock2Elapsed / (LEVEL_UP_SHOCKWAVE_MS - 65);
      const eased2 = 1 - Math.pow(1 - t2, 3);
      const r2 = 46 + (175 - 46) * eased2;
      const alpha2 = (1 - t2) * 0.82;
      const width2 = Math.max(1, 4.2 * (1 - t2 * 0.7));
      g.circle(x, y, r2).stroke({ color: 0xffe896, width: width2, alpha: alpha2 });
    }

    // 4. Radial Golden Motes & Diamond Sparks
    for (let i = 0; i < this.motes.length; i++) {
      const m = this.motes[i];
      if (!m) continue;
      const alpha = Math.max(0, m.life / m.maxLife);
      const sz = m.size * (0.45 + alpha * 0.55);
      if (m.isDiamond) {
        g.moveTo(m.x, m.y - sz * 1.45)
          .lineTo(m.x + sz * 0.85, m.y)
          .lineTo(m.x, m.y + sz * 1.45)
          .lineTo(m.x - sz * 0.85, m.y)
          .closePath();
        g.fill({ color: m.color, alpha });
      } else {
        if (useGlow) {
          g.circle(m.x, m.y, sz * 1.8).fill({ color: m.color, alpha: alpha * 0.25 });
        }
        g.circle(m.x, m.y, sz).fill({ color: m.color, alpha });
      }
    }
  }

  destroy(): void {
    if (!this.isActive) return;
    this.isActive = false;
    if (!this.container.destroyed && !this.graphics.destroyed) {
      this.container.removeChild(this.graphics);
    }
    if (!this.graphics.destroyed) {
      this.graphics.destroy();
    }
    if (this.onComplete) {
      this.onComplete();
    }
  }
}
