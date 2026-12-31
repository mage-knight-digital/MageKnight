/**
 * LaunchCurtain — full-viewport tabletop launch bridge & return-to-menu veil.
 *
 * - "launch" mode covers the initial GameShell mount / state handshake with an
 *   opaque war-table curtain, brass compass rose, and divider, holding for a
 *   brief aesthetic minimum before parting with `pointer-events: none` on
 *   frame 0 of exit.
 * - "return" mode plays a lightweight slate veil dissolve when returning from
 *   an active game to the main menu, never blocking interaction.
 */

import { useEffect, useRef, useState } from "react";
import { UI_ART } from "../../assets/ui";
import "./LaunchCurtain.css";

export const LAUNCH_CURTAIN_MIN_HOLD_MS = 220;
export const LAUNCH_CURTAIN_SOFT_CAP_MS = 600;
export const LAUNCH_CURTAIN_EXIT_MS = 340;
export const RETURN_CURTAIN_EXIT_MS = 220;
export const REDUCED_MOTION_EXIT_MS = 90;

export const CURTAIN_MODE_LAUNCH = "launch" as const;
export const CURTAIN_MODE_RETURN = "return" as const;

export type LaunchCurtainMode = typeof CURTAIN_MODE_LAUNCH | typeof CURTAIN_MODE_RETURN;

export type LaunchCurtainPhase = "holding" | "exiting";

export interface LaunchCurtainProps {
  readonly mode: LaunchCurtainMode;
  readonly isReady: boolean;
  readonly onExited: () => void;
  readonly minHoldMs?: number;
  readonly softCapMs?: number;
  readonly exitDurationMs?: number;
  readonly label?: string;
  readonly slowLabel?: string;
}

function prefersReducedMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function LaunchCurtain({
  mode,
  isReady,
  onExited,
  minHoldMs = LAUNCH_CURTAIN_MIN_HOLD_MS,
  softCapMs = LAUNCH_CURTAIN_SOFT_CAP_MS,
  exitDurationMs,
  label = "Preparing the Realm…",
  slowLabel = "Waiting for the table…",
}: LaunchCurtainProps) {
  const isReturn = mode === CURTAIN_MODE_RETURN;
  const reducedMotion = prefersReducedMotion();
  const effectiveHoldMs = reducedMotion ? 0 : Math.max(0, minHoldMs);
  const [minHoldElapsed, setMinHoldElapsed] = useState<boolean>(
    () => isReturn || effectiveHoldMs === 0,
  );
  const [isSlow, setIsSlow] = useState(false);
  const onExitedRef = useRef(onExited);

  const phase: LaunchCurtainPhase =
    isReturn || (isReady && minHoldElapsed) ? "exiting" : "holding";

  useEffect(() => {
    onExitedRef.current = onExited;
  }, [onExited]);

  // Hold minimum aesthetic pause for launch mode so rapid local loads feel intentional.
  useEffect(() => {
    if (isReturn || minHoldElapsed || effectiveHoldMs === 0) return;
    const timer = window.setTimeout(() => setMinHoldElapsed(true), effectiveHoldMs);
    return () => window.clearTimeout(timer);
  }, [isReturn, minHoldElapsed, effectiveHoldMs]);

  // Surface calm secondary copy if network / chunk load takes past the soft cap.
  useEffect(() => {
    if (isReturn || isReady || phase === "exiting") return;
    const timer = window.setTimeout(() => setIsSlow(true), Math.max(0, softCapMs));
    return () => window.clearTimeout(timer);
  }, [isReturn, isReady, phase, softCapMs]);

  // Unmount cleanly after exit dissolve completes.
  useEffect(() => {
    if (phase !== "exiting") return;
    const defaultDuration = isReturn ? RETURN_CURTAIN_EXIT_MS : LAUNCH_CURTAIN_EXIT_MS;
    const duration = reducedMotion
      ? REDUCED_MOTION_EXIT_MS
      : Math.max(0, exitDurationMs ?? defaultDuration);
    const timer = window.setTimeout(() => {
      onExitedRef.current();
    }, duration);
    return () => window.clearTimeout(timer);
  }, [phase, isReturn, exitDurationMs, reducedMotion]);

  const isExiting = phase === "exiting";

  return (
    <div
      className={`launch-curtain${isReturn ? " launch-curtain--return" : ""}`}
      data-testid="launch-curtain"
      data-curtain-mode={mode}
      data-curtain-phase={phase}
      style={isExiting ? { pointerEvents: "none" } : undefined}
      role={isExiting ? undefined : "status"}
      aria-live={isExiting ? undefined : "polite"}
      aria-hidden={isExiting ? true : undefined}
    >
      {!isReturn && (
        <div className="launch-curtain__inner">
          <img
            className="launch-curtain__compass"
            src={UI_ART.brassCompassRose}
            alt=""
            aria-hidden="true"
          />
          <img
            className="launch-curtain__divider"
            src={UI_ART.cardTrayDivider}
            alt=""
            aria-hidden="true"
          />
          <p className="launch-curtain__label">{label}</p>
          {isSlow && !isReady && (
            <p className="launch-curtain__sublabel">{slowLabel}</p>
          )}
        </div>
      )}
    </div>
  );
}
