/**
 * Shared game-feel capability guards for hardware GPU, software WebGL
 * (SwiftShader/llvmpipe), and `prefers-reduced-motion: reduce`.
 */

import { prefersReducedMotion } from "./reducedMotion";
import { isSoftwareWebGLRenderer } from "./webglCapabilities";

/** Active particle pool ceiling on hardware GPUs (world map & board VFX). */
export const MAX_WORLD_PARTICLES_GPU = 180;
/** Active particle pool ceiling on software WebGL renderers (world map & board VFX). */
export const MAX_WORLD_PARTICLES_SW = 64;
/** Active particle pool ceiling on hardware GPUs (combat stage VFX). */
export const MAX_COMBAT_PARTICLES_GPU = 120;
/** Active particle pool ceiling on software WebGL renderers (combat stage VFX). */
export const MAX_COMBAT_PARTICLES_SW = 48;

const SOFTWARE_PARTICLE_DENSITY_SCALE = 0.4;

/**
 * Multiplier for particle burst counts:
 * - `0` under `prefers-reduced-motion: reduce`
 * - `0.4` under software WebGL (SwiftShader / llvmpipe)
 * - `1.0` on hardware GPUs
 */
export function getParticleDensityScale(): number {
  if (prefersReducedMotion()) return 0;
  if (isSoftwareWebGLRenderer()) return SOFTWARE_PARTICLE_DENSITY_SCALE;
  return 1.0;
}

/**
 * Scale a burst particle count according to current motion & WebGL capabilities.
 * Returns `0` when reduced-motion is active, and clamps active bursts to at least
 * `minWhenActive` (default `3`) when software WebGL scaling applies.
 */
export function scaleParticleCount(baseCount: number, minWhenActive = 3): number {
  const scale = getParticleDensityScale();
  if (scale <= 0 || baseCount <= 0) return 0;
  if (scale >= 1) return Math.round(baseCount);
  return Math.min(baseCount, Math.max(minWhenActive, Math.ceil(baseCount * scale)));
}

/**
 * Whether multi-pass soft glow halos should be rendered around particles/orbs.
 * Disabled on software WebGL (reduces overdraw) and `prefers-reduced-motion: reduce`.
 */
export function shouldUseGlowHalos(): boolean {
  return !prefersReducedMotion() && !isSoftwareWebGLRenderer();
}

/**
 * Whether subtle pointer hover micro-tilt and specular sheen sweeps should run.
 * Disabled on `prefers-reduced-motion: reduce` and software WebGL.
 */
export function shouldUseHoverTilt(): boolean {
  return !prefersReducedMotion() && !isSoftwareWebGLRenderer();
}

export function getMaxWorldParticles(): number {
  return isSoftwareWebGLRenderer() ? MAX_WORLD_PARTICLES_SW : MAX_WORLD_PARTICLES_GPU;
}

export function getMaxCombatParticles(): number {
  return isSoftwareWebGLRenderer() ? MAX_COMBAT_PARTICLES_SW : MAX_COMBAT_PARTICLES_GPU;
}
