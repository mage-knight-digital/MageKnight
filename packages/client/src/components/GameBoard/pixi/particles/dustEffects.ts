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

    // Layer 1: Asymmetric clustered soft dust clouds (never a uniform polka-dot ring)
    const clusterBaseAngle = Math.random() * Math.PI * 2;
    const clusterOffsets = [0, 1.9 + Math.random() * 0.7, 3.8 + Math.random() * 0.9] as const;

    for (let i = 0; i < layer1Count; i++) {
      const angle = warmOchre
        ? clusterBaseAngle + clusterOffsets[i % clusterOffsets.length]! + (Math.random() - 0.5) * 0.75
        : Math.random() * Math.PI * 2;
      const radialJitter = warmOchre ? 0.85 + Math.random() * 0.32 : 1;
      const startX = this.center.x + Math.cos(angle) * (this.radius * radialJitter);
      const startY = this.center.y + Math.sin(angle) * (this.radius * radialJitter);
      const outwardSpeed = warmOchre ? 24 + Math.random() * 96 : 8 + Math.random() * 15;
      const vyFactor = warmOchre ? 0.8 + Math.random() * 0.25 : 0.25;
      const sizeScale = warmOchre ? 0.55 + Math.random() * 1.05 : 1;
      const startSz = warmOchre ? 6.5 * sizeScale : 3;
      const endSz = warmOchre ? 19 * sizeScale : 8;
      const startAlpha = warmOchre ? 0.36 + Math.random() * 0.28 : 0.35;
      const life = minLife1 + Math.random() * Math.max(0, maxLife1 - minLife1);

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * vyFactor,
        life,
        maxLife: maxLife1,
        size: startSz,
        startSize: startSz,
        endSize: endSz,
        color: layer1Palette[Math.floor(Math.random() * layer1Palette.length)] ?? layer1Palette[0],
        alpha: startAlpha,
        startAlpha,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 2.2,
        gravity: warmOchre ? 3 : 5,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 4 + Math.random() * 3,
        turbulenceAmp: warmOchre ? 10 + Math.random() * 12 : 3 + Math.random() * 2,
        layer: 1,
      });
    }

    // Layer 2: Crisp irregular tiny dust specks & kicked-up earth grit
    for (let i = 0; i < layer2Count; i++) {
      const angle = warmOchre
        ? clusterBaseAngle + clusterOffsets[i % clusterOffsets.length]! + (Math.random() - 0.5) * 0.95
        : Math.random() * Math.PI * 2;
      const radialJitter = warmOchre ? 0.92 + Math.random() * 0.26 : 1.1;
      const startX = this.center.x + Math.cos(angle) * (this.radius * radialJitter);
      const startY = this.center.y + Math.sin(angle) * (this.radius * radialJitter);
      const outwardSpeed = warmOchre ? 48 + Math.random() * 88 : 12 + Math.random() * 18;
      const vyFactor = warmOchre ? 0.85 : 0.3;
      const startSz = warmOchre ? 2.2 + Math.random() * 2.6 : 2;
      const endSz = warmOchre ? startSz * 0.55 : 5;
      const startAlpha = warmOchre ? 0.55 + Math.random() * 0.3 : 0.45;
      const life = minLife2 + Math.random() * Math.max(0, maxLife2 - minLife2);

      this.particles.push({
        x: startX,
        y: startY,
        vx: Math.cos(angle) * outwardSpeed,
        vy: Math.sin(angle) * outwardSpeed * vyFactor,
        life,
        maxLife: maxLife2,
        size: startSz,
        startSize: startSz,
        endSize: endSz,
        color: layer2Palette[Math.floor(Math.random() * layer2Palette.length)] ?? layer2Palette[0],
        alpha: startAlpha,
        startAlpha,
        endAlpha: 0,
        rotation: Math.random() * Math.PI * 2,
        rotationSpeed: (Math.random() - 0.5) * 5,
        gravity: warmOchre ? 14 : 8,
        turbulencePhase: Math.random() * Math.PI * 2,
        turbulenceSpeed: 4 + Math.random() * 2,
        turbulenceAmp: warmOchre ? 5 : 2 + Math.random() * 2,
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
    const warmOchre = Boolean(this.options?.warmOchre);

    // Render in fixed layer order (1 -> 2) with zero array copy or sort allocations.
    for (let layer = 1; layer <= 2; layer++) {
      for (let i = 0; i < this.particles.length; i++) {
        const p = this.particles[i];
        if (!p || p.layer !== layer) continue;
        if (warmOchre && layer === 1) {
          // Soft multi-lobe organic dust cloud (faint outer wisp + offset denser puffs)
          const cosR = Math.cos(p.rotation);
          const sinR = Math.sin(p.rotation);
          const lobeOff = p.size * 0.36;
          this.graphics
            .circle(p.x, p.y, p.size * 1.25)
            .fill({ color: p.color, alpha: p.alpha * 0.28 });
          this.graphics
            .circle(p.x + cosR * lobeOff, p.y + sinR * lobeOff, p.size * 0.72)
            .fill({ color: p.color, alpha: p.alpha * 0.55 });
          this.graphics
            .circle(p.x - cosR * lobeOff * 0.7, p.y - sinR * lobeOff * 0.7, p.size * 0.58)
            .fill({ color: p.color, alpha: p.alpha * 0.48 });
        } else if (warmOchre && layer === 2) {
          // Irregular tiny grit speck / pebble chip
          const c = Math.cos(p.rotation);
          const s = Math.sin(p.rotation);
          const hw = p.size * 1.15;
          const hh = p.size * 0.7;
          this.graphics
            .moveTo(p.x + c * hw - s * hh, p.y + s * hw + c * hh)
            .lineTo(p.x - c * hw - s * hh, p.y - s * hw + c * hh)
            .lineTo(p.x - c * hw + s * hh, p.y - s * hw - c * hh)
            .lineTo(p.x + c * hw + s * hh, p.y + s * hw - c * hh)
            .closePath()
            .fill({ color: p.color, alpha: p.alpha });
        } else {
          this.graphics
            .circle(p.x, p.y, p.size)
            .fill({ color: p.color, alpha: p.alpha });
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
  angle: number;
  angularVel: number;
  radius: number;
  radialVel: number;
  size: number;
  color: number;
  life: number;
  maxLife: number;
  kind: number; // 0 = streaking comet spark, 1 = spinning 4-pt star, 2 = soft ember
}

const LEVEL_UP_CONVERGE_MS = 250;
const LEVEL_UP_SHOCKWAVE_MS = 560;
const LEVEL_UP_TOTAL_MS = 860;
const LEVEL_UP_REDUCED_MS = 220;
const LEVEL_UP_MOTE_COLORS = [0xfffbe0, 0xffe680, 0xffcf40, 0xf2a922] as const;

function drawSpiralSpiritRibbon(
  g: Graphics,
  cx: number,
  cy: number,
  headAngle: number,
  arcLen: number,
  headRadius: number,
  tailRadius: number,
  maxHalfW: number,
  color: number,
  alpha: number,
): void {
  const steps = 10;
  // Forward outer edge (tail -> head)
  for (let i = 0; i <= steps; i++) {
    const u = i / steps;
    const a = headAngle - arcLen * (1 - u);
    const r = tailRadius + (headRadius - tailRadius) * u;
    const w = maxHalfW * Math.pow(u, 1.35) * (1 - Math.max(0, (u - 0.85) / 0.15) * 0.45);
    const px = cx + Math.cos(a) * (r + w);
    const py = cy + Math.sin(a) * (r + w);
    if (i === 0) g.moveTo(px, py);
    else g.lineTo(px, py);
  }
  // Return inner edge (head -> tail)
  for (let i = steps; i >= 0; i--) {
    const u = i / steps;
    const a = headAngle - arcLen * (1 - u);
    const r = tailRadius + (headRadius - tailRadius) * u;
    const w = maxHalfW * Math.pow(u, 1.35) * (1 - Math.max(0, (u - 0.85) / 0.15) * 0.45);
    const px = cx + Math.cos(a) * Math.max(4, r - w);
    const py = cy + Math.sin(a) * Math.max(4, r - w);
    g.lineTo(px, py);
  }
  g.closePath();
  g.fill({ color, alpha });
}

/**
 * Top-down 2D Diablo 3-inspired Level Up celebration rendered above the hero token (`layers.ui`):
 * 1. Three luminous golden "holy spirit" ribbons swirl clockwise around the hero medallion,
 *    tightening inward while a rotating 8-point golden sunburst crest charges up (`0-250ms`).
 * 2. At peak convergence (`250ms`), a radiant white-gold flash & dual ground shockwaves
 *    explode outward across the surrounding hexes with 32 swirling golden comet-sparks,
 *    spinning stars, and lingering golden embers (`250-860ms`).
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
    const count = scaleParticleCount(32, 8);
    for (let i = 0; i < count; i++) {
      const angle = (i / Math.max(1, count)) * Math.PI * 2 + (Math.random() - 0.5) * 0.28;
      const startR = 52 + Math.random() * 18;
      const radialVel = 150 + Math.random() * 185;
      const angularVel = (1.6 + Math.random() * 1.4) * (i % 5 === 0 ? -0.6 : 1);
      const maxLife = 380 + Math.random() * 220;
      const px = this.center.x + Math.cos(angle) * startR;
      const py = this.center.y + Math.sin(angle) * startR;
      this.motes.push({
        x: px,
        y: py,
        vx: 0,
        vy: 0,
        angle,
        angularVel,
        radius: startR,
        radialVel,
        size: 3.2 + Math.random() * 3.4,
        color: LEVEL_UP_MOTE_COLORS[i % LEVEL_UP_MOTE_COLORS.length]!,
        life: maxLife,
        maxLife,
        kind: i % 3,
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

    if (!this.reducedMotion && !this.shockwaveSpawned && this.elapsedMs >= LEVEL_UP_CONVERGE_MS) {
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
      // Polar spiral kinematics: expands radially outward while swirling tangentially around hero!
      const prevX = m.x;
      const prevY = m.y;
      m.radialVel *= 0.935;
      m.angularVel *= 0.965;
      m.radius += m.radialVel * dt;
      m.angle += m.angularVel * dt;
      m.x = this.center.x + Math.cos(m.angle) * m.radius;
      m.y = this.center.y + Math.sin(m.angle) * m.radius;
      m.vx = m.x - prevX;
      m.vy = m.y - prevY;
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

    // 1. Swirling "Holy Ghost" Golden Spirit Ribbons (3 arms spiraling inward -> bursting outward)
    if (totalProgress < 0.78) {
      const swirlT = totalProgress / 0.78;
      const convergeT = Math.min(1, this.elapsedMs / LEVEL_UP_CONVERGE_MS);
      const postT = Math.max(0, (this.elapsedMs - LEVEL_UP_CONVERGE_MS) / (this.durationMs * 0.55));
      const spinAngle = swirlT * Math.PI * 2.85;
      // Tightens in from 132px -> 56px during charge, then flings outward 56px -> 148px on burst!
      const headR =
        this.elapsedMs < LEVEL_UP_CONVERGE_MS
          ? 132 - (132 - 56) * (1 - Math.pow(1 - convergeT, 2))
          : 56 + (148 - 56) * (1 - Math.pow(1 - Math.min(1, postT), 3));
      const tailR = headR + (this.elapsedMs < LEVEL_UP_CONVERGE_MS ? 34 : -24);
      const spiritAlpha =
        swirlT < 0.14
          ? swirlT / 0.14
          : Math.max(0, 1 - Math.max(0, (swirlT - 0.35) / 0.65));
      const ribbonW = 10.5 * (1 - swirlT * 0.55);
      const arcSpan = 1.65 - swirlT * 0.45;
      const armCount = useGlow ? 3 : 2;

      for (let arm = 0; arm < armCount; arm++) {
        const a = spinAngle + (arm / armCount) * Math.PI * 2;
        if (useGlow) {
          drawSpiralSpiritRibbon(g, x, y, a, arcSpan, headR, tailR, ribbonW * 1.75, 0xffb82e, spiritAlpha * 0.24);
        }
        drawSpiralSpiritRibbon(g, x, y, a, arcSpan, headR, tailR, ribbonW, 0xffd966, spiritAlpha * 0.78);
        drawSpiralSpiritRibbon(g, x, y, a, arcSpan * 0.68, headR, headR + (tailR - headR) * 0.68, ribbonW * 0.42, 0xfffbe0, spiritAlpha * 0.96);

        // Luminous spirit head star at tip of each swirling ribbon
        const hx = x + Math.cos(a) * headR;
        const hy = y + Math.sin(a) * headR;
        const starR = 7.5 * spiritAlpha;
        if (starR > 1) {
          g.moveTo(hx, hy - starR * 1.4)
            .lineTo(hx + starR * 0.65, hy)
            .lineTo(hx, hy + starR * 1.4)
            .lineTo(hx - starR * 0.65, hy)
            .closePath()
            .fill({ color: 0xfffbe0, alpha: spiritAlpha * 0.95 });
        }
      }
    }

    // 2. Rotating 8-Point Golden Sunburst Halo hugging the Hero Medallion
    if (totalProgress < 0.68) {
      const haloT = totalProgress / 0.68;
      const haloAlpha =
        haloT < 0.25 ? haloT / 0.25 : Math.max(0, 1 - (haloT - 0.25) / 0.75);
      const haloRot = totalProgress * Math.PI * 1.35;
      const innerR = 59;
      const spikeReach = 24 * Math.sin(Math.min(1, haloT * 1.15) * Math.PI);
      const rayCount = 8;

      if (spikeReach > 1) {
        for (let i = 0; i < rayCount; i++) {
          const a = haloRot + (i / rayCount) * Math.PI * 2;
          const cosA = Math.cos(a);
          const sinA = Math.sin(a);
          const perpX = -sinA;
          const perpY = cosA;
          const halfW = i % 2 === 0 ? 7.5 : 5;
          const len = i % 2 === 0 ? spikeReach * 1.25 : spikeReach * 0.8;
          const bx = x + cosA * innerR;
          const by = y + sinA * innerR;
          const tx = x + cosA * (innerR + len);
          const ty = y + sinA * (innerR + len);
          g.moveTo(bx + perpX * halfW, by + perpY * halfW)
            .lineTo(tx, ty)
            .lineTo(bx - perpX * halfW, by - perpY * halfW)
            .closePath()
            .fill({ color: i % 2 === 0 ? 0xfff4b8 : 0xffcf40, alpha: haloAlpha * 0.85 });
        }
      }

      g.circle(x, y, innerR).stroke({
        color: 0xfff6c2,
        width: 3.5 * haloAlpha + 1,
        alpha: haloAlpha * 0.92,
      });
    }

    // 3. Peak Flash + Dual Golden Ground Shockwaves exploding outward (250ms+)
    const shockElapsed = this.elapsedMs - LEVEL_UP_CONVERGE_MS;
    if (shockElapsed >= 0 && shockElapsed < LEVEL_UP_SHOCKWAVE_MS) {
      const t = shockElapsed / LEVEL_UP_SHOCKWAVE_MS;
      const eased = 1 - Math.pow(1 - t, 3);
      const r1 = 56 + (222 - 56) * eased;
      const alpha1 = (1 - t) * 0.96;
      const width1 = Math.max(1.4, 7.5 * (1 - t * 0.72));

      if (t < 0.28) {
        const flashAlpha = (1 - t / 0.28) * 0.55;
        g.circle(x, y, 76 + eased * 42).fill({ color: 0xfff6c2, alpha: flashAlpha });
      }
      if (useGlow) {
        g.circle(x, y, r1).stroke({ color: 0xffb82e, width: width1 + 7, alpha: alpha1 * 0.28 });
      }
      g.circle(x, y, r1).stroke({ color: 0xffcf40, width: width1, alpha: alpha1 });
      g.circle(x, y, Math.max(4, r1 - 2.8)).stroke({
        color: 0xfffbe0,
        width: Math.max(1, width1 * 0.45),
        alpha: alpha1 * 0.92,
      });
    }

    const shock2Elapsed = shockElapsed - 70;
    if (shock2Elapsed >= 0 && shock2Elapsed < LEVEL_UP_SHOCKWAVE_MS - 70) {
      const t2 = shock2Elapsed / (LEVEL_UP_SHOCKWAVE_MS - 70);
      const eased2 = 1 - Math.pow(1 - t2, 3);
      const r2 = 48 + (182 - 48) * eased2;
      const alpha2 = (1 - t2) * 0.85;
      const width2 = Math.max(1, 4.5 * (1 - t2 * 0.7));
      g.circle(x, y, r2).stroke({ color: 0xffe896, width: width2, alpha: alpha2 });
    }

    // 4. Swirling Golden Comet-Sparks, 4-Point Stars & Embers
    for (let i = 0; i < this.motes.length; i++) {
      const m = this.motes[i];
      if (!m) continue;
      const alpha = Math.max(0, m.life / m.maxLife);
      const sz = m.size * (0.45 + alpha * 0.55);

      if (m.kind === 0) {
        // Velocity-aligned streaking golden comet spark
        const vLen = Math.hypot(m.vx, m.vy) || 1;
        const dx = m.vx / vLen;
        const dy = m.vy / vLen;
        const nx = -dy;
        const ny = dx;
        const tailLen = Math.min(22, Math.max(sz * 2.2, vLen * 2.4));
        g.moveTo(m.x + dx * sz * 1.3, m.y + dy * sz * 1.3)
          .lineTo(m.x + nx * sz * 0.55, m.y + ny * sz * 0.55)
          .lineTo(m.x - dx * tailLen, m.y - dy * tailLen)
          .lineTo(m.x - nx * sz * 0.55, m.y - ny * sz * 0.55)
          .closePath()
          .fill({ color: m.color, alpha });
      } else if (m.kind === 1) {
        // Spinning 4-point radiant star
        const rot = m.angle * 2.5;
        const c = Math.cos(rot);
        const s = Math.sin(rot);
        const rx = sz * 1.8;
        const ry = sz * 0.65;
        g.moveTo(m.x + c * rx, m.y + s * rx)
          .lineTo(m.x - s * ry, m.y + c * ry)
          .lineTo(m.x - c * rx, m.y - s * rx)
          .lineTo(m.x + s * ry, m.y - c * ry)
          .closePath()
          .fill({ color: m.color, alpha });
        g.moveTo(m.x - s * rx, m.y + c * rx)
          .lineTo(m.x - c * ry, m.y - s * ry)
          .lineTo(m.x + s * rx, m.y - c * rx)
          .lineTo(m.x + c * ry, m.y + s * ry)
          .closePath()
          .fill({ color: 0xfffbe0, alpha: alpha * 0.85 });
      } else {
        // Soft lingering golden ember
        if (useGlow) {
          g.circle(m.x, m.y, sz * 1.9).fill({ color: m.color, alpha: alpha * 0.24 });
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
