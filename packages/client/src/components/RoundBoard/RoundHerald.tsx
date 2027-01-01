/**
 * RoundHerald — non-blocking top-center ribbon for round advances and Day <-> Night shifts.
 *
 * Always `pointer-events: none` and `aria-hidden="true"` inside a fixed
 * `overflow: hidden` wrapper, anchored strictly below `max(RoundBoard.bottom, ManaSource.bottom)`.
 */

import { useEffect, useRef, useState, type CSSProperties } from "react";
import { TIME_OF_DAY_NIGHT, type TimeOfDay } from "@mage-knight/shared";
import { UI_ART } from "../../assets/ui";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import "./RoundHerald.css";

export const ROUND_HERALD_ENTER_MS = 280;
export const ROUND_HERALD_HOLD_MS = 960;
export const ROUND_HERALD_EXIT_MS = 320;
export const ROUND_HERALD_REDUCED_MS = 320;

export type RoundHeraldPhase = "entering" | "holding" | "exiting";

export interface RoundHeraldPayload {
  readonly round: number;
  readonly timeOfDay: TimeOfDay;
  readonly skyChanged: boolean;
}

/** Build player-facing label for a Round / Day <-> Night herald ribbon. */
export function formatRoundHeraldLabel(payload: RoundHeraldPayload): string {
  const isNight = payload.timeOfDay === TIME_OF_DAY_NIGHT;
  if (payload.skyChanged) {
    return isNight
      ? `Round ${payload.round} — Night Falls`
      : `Round ${payload.round} — Dawn Breaks`;
  }
  return `Round ${payload.round} — ${isNight ? "Night" : "Day"}`;
}

/** Compute safe vertical anchor below RoundBoard and ManaSource overlays. */
export function computeRoundHeraldTopPx(): number {
  if (typeof document === "undefined") return 112;
  let bottom = 0;
  for (const selector of [".round-board__plate", ".round-board__utils", ".mana-source-overlay"]) {
    const el = document.querySelector(selector);
    if (!el) continue;
    const rect = el.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0 && rect.top < 160) {
      bottom = Math.max(bottom, Math.ceil(rect.bottom));
    }
  }
  const viewportH = typeof window !== "undefined" ? window.innerHeight : 900;
  const fallback = Math.round(viewportH * 0.24);
  const safeTop = bottom > 0 ? bottom + 12 : fallback;
  return Math.max(72, Math.min(viewportH - 120, safeTop));
}

export interface RoundHeraldProps {
  readonly payload: RoundHeraldPayload;
  readonly anchorTopPx?: number;
  readonly onDone: () => void;
  readonly enterMs?: number;
  readonly holdMs?: number;
  readonly exitMs?: number;
}

export function RoundHerald({
  payload,
  anchorTopPx,
  onDone,
  enterMs = ROUND_HERALD_ENTER_MS,
  holdMs = ROUND_HERALD_HOLD_MS,
  exitMs = ROUND_HERALD_EXIT_MS,
}: RoundHeraldProps) {
  const reducedMotion = prefersReducedMotion();
  const [phase, setPhase] = useState<RoundHeraldPhase>(() =>
    reducedMotion ? "holding" : "entering",
  );
  const onDoneRef = useRef(onDone);

  useEffect(() => {
    onDoneRef.current = onDone;
  }, [onDone]);

  useEffect(() => {
    if (reducedMotion) {
      const exitTimer = window.setTimeout(() => setPhase("exiting"), ROUND_HERALD_REDUCED_MS);
      const doneTimer = window.setTimeout(
        () => onDoneRef.current(),
        ROUND_HERALD_REDUCED_MS + 100,
      );
      return () => {
        window.clearTimeout(exitTimer);
        window.clearTimeout(doneTimer);
      };
    }

    const holdTimer = window.setTimeout(() => setPhase("holding"), Math.max(0, enterMs));
    const exitTimer = window.setTimeout(
      () => setPhase("exiting"),
      Math.max(0, enterMs) + Math.max(0, holdMs),
    );
    const doneTimer = window.setTimeout(
      () => onDoneRef.current(),
      Math.max(0, enterMs) + Math.max(0, holdMs) + Math.max(0, exitMs),
    );
    return () => {
      window.clearTimeout(holdTimer);
      window.clearTimeout(exitTimer);
      window.clearTimeout(doneTimer);
    };
  }, [enterMs, exitMs, holdMs, reducedMotion]);

  const isNight = payload.timeOfDay === TIME_OF_DAY_NIGHT;
  // Measure safe top anchor once per mount so entering/holding/exiting flips never trigger forced layout reads.
  const [measuredTopPx] = useState<number>(() => anchorTopPx ?? computeRoundHeraldTopPx());
  const topPx = anchorTopPx ?? measuredTopPx;
  const style: CSSProperties = { "--round-herald-top": `${Math.round(topPx)}px` } as CSSProperties;

  return (
    <div
      className={`round-herald-wrap${isNight ? " round-herald-wrap--night" : " round-herald-wrap--day"}`}
      data-testid="round-herald-wrap"
      data-herald-phase={phase}
      aria-hidden="true"
      style={{ pointerEvents: "none" }}
    >
      <div className="round-herald__sky-wash" />
      <div
        className={`round-herald${isNight ? " round-herald--night" : ""}`}
        data-testid="round-herald"
        data-herald-phase={phase}
        style={style}
      >
        <div className="round-herald__glint" />
        <img
          className="round-herald__crest"
          src={isNight ? UI_ART.crestMoonNight : UI_ART.crestSunDay}
          alt=""
          aria-hidden="true"
        />
        <p className="round-herald__label">{formatRoundHeraldLabel(payload)}</p>
      </div>
    </div>
  );
}
