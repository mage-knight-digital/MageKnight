const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

/** Whether the player asked their system for less movement. Read at the moment an animation starts. */
export function prefersReducedMotion(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia(REDUCED_MOTION_QUERY).matches;
}
