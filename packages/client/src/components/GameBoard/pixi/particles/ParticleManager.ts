/**
 * Particle Manager
 *
 * Central coordinator for all particle effects in the game.
 */

import { Container, Ticker } from "pixi.js";
import { getMaxWorldParticles } from "../../../../utils/juiceCapabilities";
import type { PixelPosition } from "../types";
import { ParticleEmitter, createMagicSparkles } from "./ParticleEmitter";
import { TileOutlineTracer, HexOutlineTracer } from "./outlineTracers";
import { DropShadow } from "./shadows";
import {
  ConquestStampEffect,
  DustBurstEffect,
  LevelUpEffect,
  MiniDustBurstEffect,
  type MiniDustBurstOptions,
} from "./dustEffects";
import { PortalEffect } from "./PortalEffect";

// Union type for tracers
type OutlineTracer = HexOutlineTracer | TileOutlineTracer;

/**
 * Particle system manager - coordinates all active effects
 */
export class ParticleManager {
  private emitters: Set<ParticleEmitter> = new Set();
  private tracers: Set<OutlineTracer> = new Set();
  private dustEffects: Set<DustBurstEffect> = new Set();
  private miniDustEffects: Set<MiniDustBurstEffect> = new Set();
  private conquestEffects: Set<ConquestStampEffect> = new Set();
  private levelUpEffects: Set<LevelUpEffect> = new Set();
  private portalEffects: Set<PortalEffect> = new Set();
  private shadows: Map<string, DropShadow> = new Map();
  private ticker: Ticker | null = null;
  private tickerCallback: ((ticker: Ticker) => void) | null = null;

  attach(ticker: Ticker): void {
    if (this.ticker) {
      this.detach();
    }
    this.ticker = ticker;
    // Pass real wall-clock elapsedMS so timed effects (especially PortalEffect
    // driving hero-complete) stay on schedule under low FPS; each effect clamps
    // its own physics integration step.
    this.tickerCallback = (t: Ticker) => this.update(t.elapsedMS, performance.now());
    ticker.add(this.tickerCallback);
  }

  detach(): void {
    if (this.ticker && this.tickerCallback) {
      try {
        // Guard against corrupted ticker state during HMR
        this.ticker.remove(this.tickerCallback);
      } catch {
        // Ticker may be in an invalid state during HMR - ignore cleanup errors
      }
    }
    this.ticker = null;
    this.tickerCallback = null;
  }

  private update(deltaMs: number, nowMs?: number): void {
    if (
      this.emitters.size === 0 &&
      this.tracers.size === 0 &&
      this.dustEffects.size === 0 &&
      this.miniDustEffects.size === 0 &&
      this.conquestEffects.size === 0 &&
      this.levelUpEffects.size === 0 &&
      this.portalEffects.size === 0
    ) {
      return;
    }

    // Update emitters
    for (const emitter of this.emitters) {
      if (!emitter.update(deltaMs)) {
        this.emitters.delete(emitter);
      }
    }

    // Update tracers
    for (const tracer of this.tracers) {
      if (!tracer.update(deltaMs)) {
        this.tracers.delete(tracer);
      }
    }

    // Update dust effects
    for (const dust of this.dustEffects) {
      if (!dust.update(deltaMs, nowMs)) {
        this.dustEffects.delete(dust);
      }
    }

    // Update mini dust effects
    for (const dust of this.miniDustEffects) {
      if (!dust.update(deltaMs, nowMs)) {
        this.miniDustEffects.delete(dust);
      }
    }

    // Update conquest stamp effects
    for (const conquest of this.conquestEffects) {
      if (!conquest.update(deltaMs, nowMs)) {
        this.conquestEffects.delete(conquest);
      }
    }

    // Update level-up pillar & shockwave effects
    for (const levelUp of this.levelUpEffects) {
      if (!levelUp.update(deltaMs, nowMs)) {
        this.levelUpEffects.delete(levelUp);
      }
    }

    // Update portal effects
    for (const portal of this.portalEffects) {
      if (!portal.update(deltaMs, nowMs)) {
        this.portalEffects.delete(portal);
      }
    }
  }

  /** Total currently active particle count across all world particle effects. */
  getActiveParticleCount(): number {
    let total = 0;
    for (const e of this.emitters) total += e.getParticleCount();
    for (const t of this.tracers) total += t.getParticleCount();
    for (const d of this.dustEffects) total += d.getParticleCount();
    for (const d of this.miniDustEffects) total += d.getParticleCount();
    for (const c of this.conquestEffects) total += c.getParticleCount();
    for (const l of this.levelUpEffects) total += l.getParticleCount();
    for (const p of this.portalEffects) total += p.getParticleCount();
    return total;
  }

  /** Number of active world effects currently ticking in this manager. */
  getActiveEffectCount(): number {
    return (
      this.emitters.size +
      this.tracers.size +
      this.dustEffects.size +
      this.miniDustEffects.size +
      this.conquestEffects.size +
      this.levelUpEffects.size +
      this.portalEffects.size
    );
  }

  /**
   * Enforce global world particle cap (`MAX_WORLD_PARTICLES_GPU = 180` / `MAX_WORLD_PARTICLES_SW = 64`)
   * by evicting oldest transient bursts first while keeping the newly added effect alive.
   */
  private enforceWorldParticleCap(protectedEffect?: object): void {
    const cap = getMaxWorldParticles();
    let total = this.getActiveParticleCount();
    if (total <= cap) return;

    const evictFrom = <T extends { getParticleCount(): number; destroy(): void }>(
      set: Set<T>
    ) => {
      for (const item of set) {
        if (total <= cap) return;
        if (item === protectedEffect) continue;
        const count = item.getParticleCount();
        set.delete(item);
        item.destroy();
        total -= count;
      }
    };

    // Evict oldest transient bursts first; keep intro portals/tracers intact unless needed
    evictFrom(this.miniDustEffects);
    evictFrom(this.dustEffects);
    evictFrom(this.emitters);
    evictFrom(this.conquestEffects);
    evictFrom(this.tracers);
  }

  addEmitter(emitter: ParticleEmitter): void {
    if (!emitter.isAlive()) return;
    this.emitters.add(emitter);
    this.enforceWorldParticleCap(emitter);
  }

  addTracer(tracer: OutlineTracer): void {
    if (!tracer.isAlive()) return;
    this.tracers.add(tracer);
    this.enforceWorldParticleCap(tracer);
  }

  addShadow(id: string, shadow: DropShadow): void {
    this.shadows.set(id, shadow);
  }

  getShadow(id: string): DropShadow | undefined {
    return this.shadows.get(id);
  }

  removeShadow(id: string): void {
    const shadow = this.shadows.get(id);
    if (shadow) {
      shadow.destroy();
      this.shadows.delete(id);
    }
  }

  /**
   * Create a hex outline trace effect (for single hex)
   */
  traceHexOutline(
    container: Container,
    center: PixelPosition,
    duration: number,
    color?: number,
    onComplete?: () => void
  ): HexOutlineTracer {
    const tracer = new HexOutlineTracer(
      container,
      center,
      duration,
      color,
      onComplete
    );
    this.tracers.add(tracer);
    return tracer;
  }

  /**
   * Create a tile outline trace effect (for full tile cluster)
   */
  traceTileOutline(
    container: Container,
    center: PixelPosition,
    duration: number,
    color?: number,
    onComplete?: () => void
  ): TileOutlineTracer {
    const tracer = new TileOutlineTracer(
      container,
      center,
      duration,
      color,
      onComplete
    );
    this.tracers.add(tracer);
    return tracer;
  }

  /**
   * Create a dust burst effect - spreads outward from tile edges
   */
  dustBurst(
    container: Container,
    origin: PixelPosition,
    onComplete?: () => void
  ): DustBurstEffect {
    const dust = new DustBurstEffect(container, origin, onComplete);
    if (dust.isAlive()) {
      this.dustEffects.add(dust);
      this.enforceWorldParticleCap(dust);
    }
    return dust;
  }

  /**
   * Create a mini dust burst effect for smaller objects (hero steps, enemies, tokens)
   */
  miniDustBurst(
    container: Container,
    origin: PixelPosition,
    radius: number = 20,
    onComplete?: () => void,
    options?: MiniDustBurstOptions
  ): MiniDustBurstEffect {
    const dust = new MiniDustBurstEffect(container, origin, radius, onComplete, options);
    if (dust.isAlive()) {
      this.miniDustEffects.add(dust);
      this.enforceWorldParticleCap(dust);
    }
    return dust;
  }

  /**
   * Create a golden conquest stamp impact (expanding gold ring + sparks + warm dust puff)
   */
  conquestBurst(
    container: Container,
    origin: PixelPosition,
    onComplete?: () => void
  ): ConquestStampEffect {
    const conquest = new ConquestStampEffect(container, origin, onComplete);
    if (conquest.isAlive()) {
      this.conquestEffects.add(conquest);
      this.enforceWorldParticleCap(conquest);
    }
    // Pair with a warm parchment-ochre mini dust puff (auto-skipped under reduced-motion)
    this.miniDustBurst(container, origin, 20, undefined, {
      warmOchre: true,
      maxLifeMs: 360,
      baseCount: 6,
    });
    return conquest;
  }

  /**
   * Create a Diablo 3-style golden Level Up celebration (light pillar + sweeping halo + shockwave)
   */
  levelUpBurst(
    container: Container,
    origin: PixelPosition,
    onComplete?: () => void
  ): LevelUpEffect {
    const levelUp = new LevelUpEffect(container, origin, onComplete);
    if (levelUp.isAlive()) {
      this.levelUpEffects.add(levelUp);
      this.enforceWorldParticleCap(levelUp);
    }
    return levelUp;
  }

  /**
   * Create magic sparkles effect
   */
  magicSparkles(
    container: Container,
    origin: PixelPosition,
    onComplete?: () => void
  ): ParticleEmitter {
    const emitter = createMagicSparkles(container, origin, onComplete);
    if (emitter.isAlive()) {
      this.emitters.add(emitter);
      this.enforceWorldParticleCap(emitter);
    }
    return emitter;
  }

  /**
   * Create a void portal effect for hero emergence
   */
  createPortal(
    container: Container,
    center: PixelPosition,
    options: {
      heroId?: string;
      onHeroEmerge?: () => void;
      onComplete?: () => void;
    } = {}
  ): PortalEffect {
    const portal = new PortalEffect(container, center, options);
    if (portal.isAlive()) {
      this.portalEffects.add(portal);
      this.enforceWorldParticleCap(portal);
    }
    return portal;
  }

  /**
   * Clean up all effects
   */
  clear(): void {
    for (const emitter of this.emitters) {
      emitter.destroy();
    }
    this.emitters.clear();

    for (const tracer of this.tracers) {
      tracer.destroy();
    }
    this.tracers.clear();

    for (const dust of this.dustEffects) {
      dust.destroy();
    }
    this.dustEffects.clear();

    for (const dust of this.miniDustEffects) {
      dust.destroy();
    }
    this.miniDustEffects.clear();

    for (const conquest of this.conquestEffects) {
      conquest.destroy();
    }
    this.conquestEffects.clear();

    for (const levelUp of this.levelUpEffects) {
      levelUp.destroy();
    }
    this.levelUpEffects.clear();

    for (const portal of this.portalEffects) {
      portal.destroy();
    }
    this.portalEffects.clear();

    for (const shadow of this.shadows.values()) {
      shadow.destroy();
    }
    this.shadows.clear();
  }
}
