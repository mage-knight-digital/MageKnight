/**
 * LaunchCurtain — full-viewport tabletop launch bridge & return-to-menu veil.
 *
 * - "launch" mode covers the initial GameShell mount / state handshake /
 *   PixiHexGrid board load with an opaque (`opacity: 1` on frame 0) war-table
 *   curtain, brass compass rose, and divider, holding for a brief aesthetic
 *   minimum before parting with `pointer-events: none` on frame 0 of exit.
 *   A safety cap (`maxWaitMs`) prevents wedging if WebGL or the server stalls.
 * - "return" mode plays a lightweight slate veil dissolve when returning from
 *   an active game to the main menu, never blocking interaction.
 */

import { useEffect, useRef, useState } from "react";
import { UI_ART } from "../../assets/ui";
import "./LaunchCurtain.css";

export const LAUNCH_CURTAIN_MIN_HOLD_MS = 380;
export const LAUNCH_CURTAIN_SOFT_CAP_MS = 600;
export const LAUNCH_CURTAIN_MAX_WAIT_MS = 4000;
export const LAUNCH_CURTAIN_EXIT_MS = 520;
export const RETURN_CURTAIN_EXIT_MS = 340;
export const REDUCED_MOTION_EXIT_MS = 90;

export const CURTAIN_MODE_LAUNCH = "launch" as const;
export const CURTAIN_MODE_RETURN = "return" as const;
export const LAUNCH_CURTAIN_ATTR = "data-launch-curtain" as const;

export type LaunchCurtainMode = typeof CURTAIN_MODE_LAUNCH | typeof CURTAIN_MODE_RETURN;

export type LaunchCurtainPhase = "holding" | "exiting";

export interface LaunchCurtainProps {
  readonly mode: LaunchCurtainMode;
  readonly isReady: boolean;
  readonly onExited: () => void;
  readonly minHoldMs?: number;
  readonly softCapMs?: number;
  readonly maxWaitMs?: number;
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
  maxWaitMs = LAUNCH_CURTAIN_MAX_WAIT_MS,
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
  const [isSafetyExpired, setIsSafetyExpired] = useState(false);
  const onExitedRef = useRef(onExited);

  const effectiveReady = isReady || isSafetyExpired;
  const phase: LaunchCurtainPhase =
    isReturn || (effectiveReady && minHoldElapsed) ? "exiting" : "holding";

  useEffect(() => {
    onExitedRef.current = onExited;
  }, [onExited]);

  // Signal document root so redundant loading overlays stay suppressed underneath.
  useEffect(() => {
    if (typeof document === "undefined" || isReturn) return;
    const root = document.documentElement;
    root.setAttribute(LAUNCH_CURTAIN_ATTR, phase);
    return () => {
      root.removeAttribute(LAUNCH_CURTAIN_ATTR);
    };
  }, [isReturn, phase]);

  // Hold minimum aesthetic pause for launch mode so rapid local loads feel intentional.
  useEffect(() => {
    if (isReturn || minHoldElapsed || effectiveHoldMs === 0) return;
    const timer = window.setTimeout(() => setMinHoldElapsed(true), effectiveHoldMs);
    return () => window.clearTimeout(timer);
  }, [isReturn, minHoldElapsed, effectiveHoldMs]);

  // Surface calm secondary copy if network / chunk load takes past the soft cap.
  useEffect(() => {
    if (isReturn || effectiveReady || phase === "exiting") return;
    const timer = window.setTimeout(() => setIsSlow(true), Math.max(0, softCapMs));
    return () => window.clearTimeout(timer);
  }, [isReturn, effectiveReady, phase, softCapMs]);

  // Safety fallback so a stalled WebGL context or unreachable server can never wedge the curtain.
  useEffect(() => {
    if (isReturn || isReady || isSafetyExpired) return;
    const timer = window.setTimeout(() => setIsSafetyExpired(true), Math.max(0, maxWaitMs));
    return () => window.clearTimeout(timer);
  }, [isReturn, isReady, isSafetyExpired, maxWaitMs]);

  // Unmount reliably via timer (never solely reliant on CSS animationend under SW contention).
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
      <div className="launch-curtain__door launch-curtain__door--left" aria-hidden="true" />
      <div className="launch-curtain__door launch-curtain__door--right" aria-hidden="true" />
      {!isReturn && (
        <div className="launch-curtain__inner">
          <div className="launch-curtain__medallion">
            <div className="launch-curtain__ring" aria-hidden="true" />
            <img
              className="launch-curtain__compass"
              src={UI_ART.brassCompassRose}
              alt=""
              aria-hidden="true"
            />
          </div>
          <img
            className="launch-curtain__divider"
            src={UI_ART.cardTrayDivider}
            alt=""
            aria-hidden="true"
          />
          <p className="launch-curtain__label">{label}</p>
          {isSlow && !effectiveReady && (
            <p className="launch-curtain__sublabel">{slowLabel}</p>
          )}
        </div>
      )}
    </div>
  );
}
