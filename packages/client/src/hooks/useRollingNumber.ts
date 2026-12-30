/**
 * Lightweight rolling integer counter hook for `tabular-nums` HUD tallies.
 *
 * - Scales duration to `clamp(140 + |delta| * 28, 160, 280)ms` using `easeOutCubic`.
 * - Updates React state ONLY when `Math.round(current)` actually changes (at most
 *   `|delta|` renders, never 60 redundant re-renders).
 * - Immediately snaps to `target` with zero `requestAnimationFrame` work when
 *   `prefers-reduced-motion: reduce` is active or `|delta| <= 1`.
 * - Supports `resetKey` (e.g., player ID during spectator switching) to snap without
 *   false pulse/audio feedback.
 */

import { useEffect, useRef, useState } from "react";
import { prefersReducedMotion } from "../utils/reducedMotion";

export type RollingDirection = "up" | "down" | "idle";

export interface UseRollingNumberOptions {
  /** Override interpolation duration in ms (otherwise scaled by `|delta|` in `[160, 280]`). */
  readonly durationMs?: number;
  /** Optional callback fired on each integer step (or immediate change under reduced-motion). */
  readonly onTick?: (direction: "up" | "down") => void;
  /** When this identity key changes, reset baseline immediately without rolling or pulsing. */
  readonly resetKey?: string | number;
}

export interface RollingNumberState {
  readonly value: number;
  readonly direction: RollingDirection;
  readonly pulseKey: number;
}

interface RollJob {
  readonly from: number;
  readonly to: number;
  readonly direction: "up" | "down";
  readonly durationMs: number;
  readonly jobId: number;
}

function easeOutCubic(t: number): number {
  return 1 - Math.pow(1 - t, 3);
}

export function computeRollingDurationMs(delta: number, overrideMs?: number): number {
  if (overrideMs !== undefined) return Math.max(1, overrideMs);
  return Math.min(280, Math.max(160, 140 + Math.abs(delta) * 28));
}

export function useRollingNumber(
  target: number,
  options?: UseRollingNumberOptions,
): RollingNumberState {
  const durationOverride = options?.durationMs;
  const resetKey = options?.resetKey;

  const [state, setState] = useState<RollingNumberState>(() => ({
    value: target,
    direction: "idle",
    pulseKey: 0,
  }));
  const [tracked, setTracked] = useState({ target, resetKey });
  const [animJob, setAnimJob] = useState<RollJob | null>(null);

  const onTickRef = useRef(options?.onTick);
  useEffect(() => {
    onTickRef.current = options?.onTick;
  });

  const lastImmediatePulseRef = useRef(0);

  if (tracked.resetKey !== resetKey) {
    setTracked({ target, resetKey });
    setAnimJob(null);
    setState({ value: target, direction: "idle", pulseKey: 0 });
  } else if (tracked.target !== target) {
    const from = state.value;
    const delta = target - from;
    setTracked({ target, resetKey });
    if (delta === 0) {
      setAnimJob(null);
    } else {
      const direction: "up" | "down" = delta > 0 ? "up" : "down";
      const nextPulseKey = state.pulseKey + 1;
      const canAnimate =
        Math.abs(delta) > 1 &&
        !prefersReducedMotion() &&
        typeof window !== "undefined" &&
        typeof window.requestAnimationFrame === "function";

      if (!canAnimate) {
        setAnimJob(null);
        setState({ value: target, direction, pulseKey: nextPulseKey });
      } else {
        setState({ value: from, direction, pulseKey: nextPulseKey });
        setAnimJob({
          from,
          to: target,
          direction,
          durationMs: computeRollingDurationMs(delta, durationOverride),
          jobId: nextPulseKey,
        });
      }
    }
  }

  // Fire onTick once for immediate snaps (reduced-motion or |delta| === 1).
  useEffect(() => {
    if (state.pulseKey === 0) {
      lastImmediatePulseRef.current = 0;
      return;
    }
    if (animJob !== null) return;
    if (lastImmediatePulseRef.current === state.pulseKey) return;
    lastImmediatePulseRef.current = state.pulseKey;
    if (state.direction === "up" || state.direction === "down") {
      onTickRef.current?.(state.direction);
    }
  }, [state.pulseKey, state.direction, animJob]);

  // Smooth rAF interpolation for multi-step rolls, updating React state strictly on integer steps.
  useEffect(() => {
    if (!animJob) return;

    let rafId = 0;
    let startTime: number | null = null;
    let lastEmitted = animJob.from;
    let cancelled = false;

    const step = (timestamp: number) => {
      if (cancelled) return;
      if (startTime === null) startTime = timestamp;
      const elapsed = Math.max(0, timestamp - startTime);
      const progress = Math.min(1, elapsed / animJob.durationMs);
      const eased = easeOutCubic(progress);
      const nextValue =
        progress >= 1
          ? animJob.to
          : Math.round(animJob.from + (animJob.to - animJob.from) * eased);

      if (nextValue !== lastEmitted) {
        lastEmitted = nextValue;
        setState((prev) =>
          prev.value === nextValue ? prev : { ...prev, value: nextValue },
        );
        onTickRef.current?.(animJob.direction);
      }

      if (progress < 1) {
        rafId = window.requestAnimationFrame(step);
      }
    };

    rafId = window.requestAnimationFrame(step);
    return () => {
      cancelled = true;
      window.cancelAnimationFrame(rafId);
    };
  }, [animJob]);

  return state;
}
