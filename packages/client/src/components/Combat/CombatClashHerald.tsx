/**
 * CombatClashHerald — non-blocking entry herald framed in overlay-banner-plaque
 * with the bespoke unbroken crossed-broadsword combat-clash-crest emblem.
 *
 * Always `pointer-events: none` and `aria-hidden="true"` inside a fixed
 * `overflow: hidden` wrapper so combat input is never blocked (0ms block).
 */

import { useEffect, useRef, useState, type CSSProperties } from "react";
import { UI_ART } from "../../assets/ui";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import {
  CLASH_HERALD_ENTER_MS,
  CLASH_HERALD_EXIT_MS,
  CLASH_HERALD_HOLD_MS,
  CLASH_HERALD_REDUCED_MS,
} from "./combatTransitions";
import "./CombatClashHerald.css";

export type ClashHeraldPhase = "waiting" | "entering" | "holding" | "exiting";

export interface CombatClashHeraldProps {
  readonly headline: string;
  readonly badge?: string | null;
  /** Vertical center in px inside the measured PhaseTrack.bottom .. enemyControlsBottom safe band. */
  readonly anchorTopPx?: number;
  readonly onDone: () => void;
  readonly delayMs?: number;
  readonly enterMs?: number;
  readonly holdMs?: number;
  readonly exitMs?: number;
}

export function CombatClashHerald({
  headline,
  badge = null,
  anchorTopPx,
  onDone,
  delayMs = 0,
  enterMs = CLASH_HERALD_ENTER_MS,
  holdMs = CLASH_HERALD_HOLD_MS,
  exitMs = CLASH_HERALD_EXIT_MS,
}: CombatClashHeraldProps) {
  const reducedMotion = prefersReducedMotion();
  const safeDelayMs = reducedMotion ? 0 : Math.max(0, delayMs);
  const [phase, setPhase] = useState<ClashHeraldPhase>(() => {
    if (reducedMotion) return "holding";
    return safeDelayMs > 0 ? "waiting" : "entering";
  });
  const onDoneRef = useRef(onDone);

  useEffect(() => {
    onDoneRef.current = onDone;
  }, [onDone]);

  useEffect(() => {
    if (reducedMotion) {
      const exitTimer = window.setTimeout(() => setPhase("exiting"), CLASH_HERALD_REDUCED_MS);
      const doneTimer = window.setTimeout(
        () => onDoneRef.current(),
        CLASH_HERALD_REDUCED_MS + 100,
      );
      return () => {
        window.clearTimeout(exitTimer);
        window.clearTimeout(doneTimer);
      };
    }

    const enterAt = safeDelayMs;
    const holdAt = enterAt + Math.max(0, enterMs);
    const exitAt = holdAt + Math.max(0, holdMs);
    const doneAt = exitAt + Math.max(0, exitMs);

    const timers: number[] = [];
    if (safeDelayMs > 0) {
      timers.push(window.setTimeout(() => setPhase("entering"), enterAt));
    }
    timers.push(
      window.setTimeout(() => setPhase("holding"), holdAt),
      window.setTimeout(() => setPhase("exiting"), exitAt),
      window.setTimeout(() => onDoneRef.current(), doneAt),
    );
    return () => {
      for (const timer of timers) {
        window.clearTimeout(timer);
      }
    };
  }, [safeDelayMs, enterMs, exitMs, holdMs, reducedMotion]);

  if (phase === "waiting") {
    return null;
  }

  const style: CSSProperties | undefined =
    anchorTopPx !== undefined
      ? ({ "--clash-herald-top": `${Math.round(anchorTopPx)}px` } as CSSProperties)
      : undefined;

  return (
    <div
      className="combat-clash-herald-wrap"
      aria-hidden="true"
      style={{ pointerEvents: "none" }}
      data-testid="combat-clash-herald-wrap"
      data-herald-phase={phase}
    >
      <div className="combat-clash-herald__bar combat-clash-herald__bar--top" />
      <div className="combat-clash-herald__bar combat-clash-herald__bar--bottom" />
      <div className="combat-clash-herald__flash" />
      <div
        className="combat-clash-herald"
        data-testid="combat-clash-herald"
        data-herald-phase={phase}
        style={style}
      >
        <div className="combat-clash-herald__ring" />
        <div className="combat-clash-herald__slash" />
        <img
          className="combat-clash-herald__crest"
          src={UI_ART.combatClashCrest}
          alt=""
          aria-hidden="true"
        />
        <div className="combat-clash-herald__plaque">
          <div className="combat-clash-herald__glint" />
          <p className="combat-clash-herald__headline">{headline}</p>
        </div>
        {badge && (
          <div className="combat-clash-herald__badge" data-testid="combat-clash-herald-badge">
            <img src={UI_ART.emblemFortified} alt="" aria-hidden="true" />
            <span>{badge}</span>
          </div>
        )}
      </div>
    </div>
  );
}
