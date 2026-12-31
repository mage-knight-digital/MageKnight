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

export type ClashHeraldPhase = "entering" | "holding" | "exiting";

export interface CombatClashHeraldProps {
  readonly headline: string;
  readonly badge?: string | null;
  /** Vertical center in px inside the measured PhaseTrack.bottom .. enemyControlsBottom safe band. */
  readonly anchorTopPx?: number;
  readonly onDone: () => void;
  readonly enterMs?: number;
  readonly holdMs?: number;
  readonly exitMs?: number;
}

export function CombatClashHerald({
  headline,
  badge = null,
  anchorTopPx,
  onDone,
  enterMs = CLASH_HERALD_ENTER_MS,
  holdMs = CLASH_HERALD_HOLD_MS,
  exitMs = CLASH_HERALD_EXIT_MS,
}: CombatClashHeraldProps) {
  const reducedMotion = prefersReducedMotion();
  const [phase, setPhase] = useState<ClashHeraldPhase>(() =>
    reducedMotion ? "holding" : "entering",
  );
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
