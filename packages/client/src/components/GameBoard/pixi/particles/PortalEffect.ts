/**
 * Portal Effect
 *
 * Theatrical void portal effect for hero entrance.
 * Creates a swirling magical portal that the hero emerges from,
 * befitting the lore of Mage Knights sent from the Council of the Void.
 */

import { Container, Graphics } from "pixi.js";
import type { HeroId } from "@mage-knight/shared";
import {
  getParticleDensityScale,
  scaleParticleCount,
  shouldUseGlowHalos,
} from "../../../../utils/juiceCapabilities";
import { prefersReducedMotion } from "../../../../utils/reducedMotion";
import { HERO_COLOR_PALETTE, type HeroPortalColors } from "../../../Setup/heroMeta";
import type { PixelPosition } from "../types";
import { HEX_SIZE } from "../types";
import type { Particle } from "./types";
import {
  PORTAL_OPEN_DURATION_MS,
  PORTAL_HOLD_DURATION_MS,
  PORTAL_HERO_EMERGE_DURATION_MS,
  PORTAL_CLOSE_DURATION_MS,
} from "./constants";

// Debug: Slow down animations for analysis (1 = normal, higher = slower)
const DEBUG_PORTAL_SLOWDOWN = 1; // Normal speed

/**
 * Void Portal Effect - theatrical hero entrance
 *
 * Phases:
 * 1. Portal opens - ring expands from nothing, void particles swirl in
 * 2. Hero emerges - rises up through the portal
 * 3. Portal closes - ring contracts and fades, final energy burst
 */
export class PortalEffect {
  private graphics: Graphics;
  private particles: Particle[] = [];
  private isActive = true;
  private elapsed = 0;
  private readonly createdAt = performance.now();
  private hasTicked = false;

  // Animation phases
  private phase: "opening" | "hold" | "emerging" | "breath" | "closing" =
    "opening";
  private phaseElapsed = 0;

  // Portal ring properties
  private portalRadius = 0;
  private targetRadius: number;
  private ringRotation = 0;

  // Callbacks
  private onHeroEmerge?: () => void;
  private onComplete?: () => void;

  // Debug: freeze animation
  private debugFreezeUntil = 0;

  // Color scheme - themed to hero
  private colors: {
    primary: number;
    secondary: number;
    glow: number;
    spark: number;
    energy: number;
  };

  // Default fallback colors for unrecognized heroes
  private static readonly DEFAULT_PORTAL_COLORS: HeroPortalColors = {
    primary: 0x6633ff, // Purple
    secondary: 0x9966ff, // Lighter purple
    glow: 0x3311aa, // Dark purple
    energy: 0xaa88ff, // Bright purple
  };

  constructor(
    private container: Container,
    private center: PixelPosition,
    options: {
      heroId?: string;
      onHeroEmerge?: () => void;
      onComplete?: () => void;
    } = {}
  ) {
    this.graphics = new Graphics();
    this.container.addChild(this.graphics);
    this.targetRadius = HEX_SIZE * 0.8;
    this.onHeroEmerge = options.onHeroEmerge;
    this.onComplete = options.onComplete;

    const heroColors =
      options.heroId && options.heroId in HERO_COLOR_PALETTE
        ? HERO_COLOR_PALETTE[options.heroId as HeroId].portal
        : PortalEffect.DEFAULT_PORTAL_COLORS;

    this.colors = {
      primary: heroColors.primary,
      secondary: heroColors.secondary,
      glow: heroColors.glow,
      energy: heroColors.energy,
      spark: 0xffffff, // White sparks for all heroes
    };

    // Spawn initial swirl particles (scaled for SwiftShader; 0 under reduced-motion)
    const initialSwirl = scaleParticleCount(15, 6);
    if (initialSwirl > 0) {
      this.spawnSwirlParticles(initialSwirl);
    }
  }

  getParticleCount(): number {
    return this.particles.length;
  }

  isAlive(): boolean {
    return this.isActive;
  }

  private spawnSwirlParticles(count: number): void {
    // Use current portal radius so particles match the portal size
    const currentRadius = Math.max(this.portalRadius, this.targetRadius * 0.2);
    // Scale factor based on how open the portal is (0.2 to 1.0)
    const portalScale = currentRadius / this.targetRadius;

    for (let i = 0; i < count; i++) {
      const angle = Math.random() * Math.PI * 2;
      // Spawn particles relative to current portal size, slightly outside
      const distance = currentRadius * (0.8 + Math.random() * 0.6);

      // Scale particle size with portal - smaller when portal is small
      const baseSize = 1.5 + Math.random() * 2;
      const scaledSize = baseSize * (0.5 + portalScale * 0.5);

      // Slower rotation when portal is small
      const baseRotation = 1.5 + Math.random() * 1.5;
      const scaledRotation = baseRotation * (0.4 + portalScale * 0.6);

      this.particles.push({
        x: this.center.x + Math.cos(angle) * distance,
        y: this.center.y + Math.sin(angle) * distance,
        vx: 0, // Will be calculated in update for spiral motion
        vy: 0,
        life: 800 + Math.random() * 600,
        maxLife: 1400,
        size: scaledSize,
        startSize: scaledSize,
        endSize: 0,
        color: Math.random() < 0.3 ? this.colors.spark : this.colors.secondary,
        alpha: 0.7,
        startAlpha: 0.7,
        endAlpha: 0,
        rotation: angle,
        rotationSpeed: scaledRotation,
        gravity: 0,
      });
    }
  }

  // Shockwave ring state
  private shockwaveRadius = 0;
  private shockwaveActive = false;
  private shockwaveMaxRadius = 0;

  private spawnEnergyBurst(): void {
    // Instead of particle burst, trigger a shockwave ring
    this.shockwaveActive = true;
    this.shockwaveRadius = this.targetRadius * 0.5; // Start from inner portal
    this.shockwaveMaxRadius = this.targetRadius * 2; // Expand to 2x portal size
  }

  private updateShockwave(dt: number): void {
    if (!this.shockwaveActive) return;

    // Expand rapidly
    const expandSpeed = this.targetRadius * 3; // Fast expansion
    this.shockwaveRadius += expandSpeed * dt;

    // Deactivate when fully expanded
    if (this.shockwaveRadius >= this.shockwaveMaxRadius) {
      this.shockwaveActive = false;
    }
  }

  private renderShockwave(): void {
    if (!this.shockwaveActive) return;

    // Calculate alpha - fade out as it expands
    const progress =
      (this.shockwaveRadius - this.targetRadius * 0.5) /
      (this.shockwaveMaxRadius - this.targetRadius * 0.5);
    const alpha = 0.6 * (1 - progress);

    // Draw expanding ring
    this.graphics
      .circle(this.center.x, this.center.y, this.shockwaveRadius)
      .stroke({ width: 3, color: this.colors.energy, alpha });
  }

  update(deltaMs: number, nowMs?: number): boolean {
    if (!this.isActive) return false;

    let stepMs = deltaMs;
    if (nowMs !== undefined) {
      if (!this.hasTicked) {
        this.hasTicked = true;
        stepMs = Math.max(0, Math.min(deltaMs, nowMs - this.createdAt));
      } else {
        stepMs = Math.max(0, deltaMs);
      }
    }

    // DEBUG: Freeze animation if set
    if (this.debugFreezeUntil > 0 && this.elapsed < this.debugFreezeUntil) {
      this.elapsed += stepMs;
      this.render(); // Still render, just don't update
      return true;
    }

    this.elapsed += stepMs;
    this.phaseElapsed += stepMs;
    // Clamp physics integration step for visual stability on slow frames while
    // advancing phase timelines and lifetimes by full real elapsed time.
    const dt = Math.min(stepMs, 100) / 1000;

    // Advance phases carrying overshoot across boundaries so a single slow frame
    // never stretches opening -> hold -> emerging across multiple extra frames.
    this.advancePhases();

    // Rotate the portal ring
    this.ringRotation += dt * 2;

    // Update shockwave
    this.updateShockwave(dt);

    // Update particles with spiral motion using O(1) swap-with-last removal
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

      // Black hole swirl - orbit around center with slow inward pull
      if (p.rotationSpeed > 0) {
        // Calculate current distance from center
        const dx = p.x - this.center.x;
        const dy = p.y - this.center.y;
        const distance = Math.sqrt(dx * dx + dy * dy);
        const currentAngle = Math.atan2(dy, dx);

        // Slower rotation when far, faster when close (black hole effect)
        // At targetRadius: base speed. Closer = faster, farther = slower
        const distanceRatio = Math.max(distance, 10) / this.targetRadius;
        const orbitSpeed = p.rotationSpeed / distanceRatio; // Inverse - closer = faster
        const newAngle = currentAngle + orbitSpeed * dt;

        // Very slow inward pull - mostly orbiting
        const inwardPull = 8 * dt;
        const newDistance = Math.max(5, distance - inwardPull);

        p.x = this.center.x + Math.cos(newAngle) * newDistance;
        p.y = this.center.y + Math.sin(newAngle) * newDistance;
      } else {
        // Normal physics for burst particles
        p.vy += p.gravity * dt * 50;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
      }

      // Interpolate properties
      const progress = 1 - p.life / p.maxLife;
      p.size = p.startSize + (p.endSize - p.startSize) * progress;
      p.alpha = p.startAlpha + (p.endAlpha - p.startAlpha) * progress;
    }

    // Continuously spawn swirl particles during opening and emerging (scaled by density)
    const densityScale = getParticleDensityScale();
    if (densityScale > 0 && this.phase !== "closing" && Math.random() < 0.3 * densityScale) {
      this.spawnSwirlParticles(1);
    }

    this.render();

    // Complete when closing done and no particles
    if (
      this.phase === "closing" &&
      this.phaseElapsed > PORTAL_CLOSE_DURATION_MS &&
      this.particles.length === 0
    ) {
      this.destroy();
      return false;
    }

    return true;
  }

  private advancePhases(): void {
    // At most 5 phase transitions can occur in a single tick.
    for (let transitions = 0; transitions < 5; transitions += 1) {
      switch (this.phase) {
        case "opening":
          if (!this.updateOpening()) return;
          break;
        case "hold":
          if (!this.updateHold()) return;
          break;
        case "emerging":
          if (!this.updateEmerging()) return;
          break;
        case "breath":
          if (!this.updateBreath()) return;
          break;
        case "closing":
          this.updateClosing();
          return;
      }
    }
  }

  private updateOpening(): boolean {
    // Expand portal ring
    const progress = Math.min(this.phaseElapsed / PORTAL_OPEN_DURATION_MS, 1);
    // Ease out cubic for smooth deceleration
    const eased = 1 - Math.pow(1 - progress, 3);
    this.portalRadius = this.targetRadius * eased;

    // Transition to hold when open, carrying overshoot forward
    if (this.phaseElapsed >= PORTAL_OPEN_DURATION_MS) {
      this.phaseElapsed -= PORTAL_OPEN_DURATION_MS;
      this.phase = "hold";
      return true;
    }
    return false;
  }

  private updateHold(): boolean {
    // Portal stays fully open, letting the vortex swirl
    this.portalRadius = this.targetRadius;

    // Transition to emerging after hold, carrying overshoot forward
    if (this.phaseElapsed >= PORTAL_HOLD_DURATION_MS) {
      this.phaseElapsed -= PORTAL_HOLD_DURATION_MS;
      this.phase = "emerging";
      // Trigger hero emergence callback
      if (this.onHeroEmerge) {
        this.onHeroEmerge();
      }
      this.spawnEnergyBurst();
      return true;
    }
    return false;
  }

  private updateEmerging(): boolean {
    // Portal stays open during emergence
    this.portalRadius = this.targetRadius;

    // Transition to breath (anticipation before close), carrying overshoot forward
    if (this.phaseElapsed >= PORTAL_HERO_EMERGE_DURATION_MS) {
      this.phaseElapsed -= PORTAL_HERO_EMERGE_DURATION_MS;
      this.phase = "breath";
      // Signal hero emergence complete - tactics can now appear
      // The portal will continue its closing animation independently
      if (this.onComplete) {
        this.onComplete();
        this.onComplete = undefined; // Only call once
      }
      return true;
    }
    return false;
  }

  private updateBreath(): boolean {
    // Quick inhale - portal expands slightly before closing
    const breathDuration = 200 * DEBUG_PORTAL_SLOWDOWN; // Short breath
    const progress = Math.min(this.phaseElapsed / breathDuration, 1);

    // Ease out - quick expansion that slows
    const eased = 1 - Math.pow(1 - progress, 2);
    // Expand to 110% of target size
    this.portalRadius = this.targetRadius * (1 + 0.1 * eased);

    // Transition to closing, carrying overshoot forward
    if (this.phaseElapsed >= breathDuration) {
      this.phaseElapsed -= breathDuration;
      this.phase = "closing";
      return true;
    }
    return false;
  }

  private updateClosing(): void {
    const progress = Math.min(this.phaseElapsed / PORTAL_CLOSE_DURATION_MS, 1);
    // Ease in - accelerate the close (starts from expanded breath size)
    const eased = progress * progress;
    const startRadius = this.targetRadius * 1.1; // Start from breath expansion
    this.portalRadius = startRadius * (1 - eased);
  }

  private render(): void {
    this.graphics.clear();

    const reducedMotion = prefersReducedMotion();
    const useGlow = shouldUseGlowHalos();

    if (this.portalRadius > 1) {
      if (reducedMotion) {
        // Static crisp ring without swirling pulse wobble
        const ringAlpha = this.phase === "closing"
          ? Math.max(0, 0.55 * (this.portalRadius / this.targetRadius))
          : 0.55;
        this.graphics
          .circle(this.center.x, this.center.y, this.targetRadius * 0.85)
          .stroke({ width: 3, color: this.colors.primary, alpha: ringAlpha });
        return;
      }

      // Draw void glow (larger, softer — hardware GPU only)
      if (useGlow) {
        const glowRadius = this.portalRadius * 1.5;
        this.graphics
          .circle(this.center.x, this.center.y, glowRadius)
          .fill({ color: this.colors.glow, alpha: 0.2 });
      }

      // Draw inner void darkness - gets more solid as portal opens
      const voidAlpha = Math.min(
        0.85,
        0.4 + (this.portalRadius / this.targetRadius) * 0.45
      );
      this.graphics
        .circle(this.center.x, this.center.y, this.portalRadius * 0.7)
        .fill({ color: 0x050510, alpha: voidAlpha });

      // Rotating accretion disk - solid rings with pulsing alpha to show rotation
      // Outer ring - with slight alpha variation based on rotation
      const outerPulse = 0.4 + 0.15 * Math.sin(this.ringRotation * 2);
      this.graphics
        .circle(this.center.x, this.center.y, this.portalRadius)
        .stroke({ width: 6, color: this.colors.primary, alpha: outerPulse });

      // Middle ring - faster pulse
      const middlePulse = 0.5 + 0.2 * Math.sin(this.ringRotation * 3);
      this.graphics
        .circle(this.center.x, this.center.y, this.portalRadius * 0.88)
        .stroke({ width: 4, color: this.colors.secondary, alpha: middlePulse });

      // Inner ring - fastest pulse
      const innerPulse = 0.5 + 0.25 * Math.sin(this.ringRotation * 4);
      this.graphics
        .circle(this.center.x, this.center.y, this.portalRadius * 0.76)
        .stroke({ width: 2, color: this.colors.energy, alpha: innerPulse });
    }

    // Draw particles
    for (let i = 0; i < this.particles.length; i++) {
      const p = this.particles[i];
      if (!p) continue;
      this.graphics
        .circle(p.x, p.y, p.size)
        .fill({ color: p.color, alpha: p.alpha });
    }

    // Draw shockwave on top
    this.renderShockwave();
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
    const cb = this.onComplete;
    this.onComplete = undefined;
    cb?.();
  }

  /**
   * Get progress through hero emergence (0-1)
   * Used to sync hero animation with portal
   */
  getHeroProgress(): number {
    if (this.phase === "opening") return 0;
    if (this.phase === "emerging") {
      return Math.min(this.phaseElapsed / PORTAL_HERO_EMERGE_DURATION_MS, 1);
    }
    return 1;
  }

  isInEmergingPhase(): boolean {
    return this.phase === "emerging";
  }
}
