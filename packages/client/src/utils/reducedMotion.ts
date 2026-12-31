const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

/** Whether the player asked their system for less movement. Read at the moment an animation starts. */
export function prefersReducedMotion(): boolean {
  const matchMediaFn =
    typeof window !== "undefined"
      ? window.matchMedia
      : typeof globalThis !== "undefined"
        ? globalThis.matchMedia
        : undefined;
  return typeof matchMediaFn === "function" && matchMediaFn(REDUCED_MOTION_QUERY).matches;
}
