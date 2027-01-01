/**
 * CombatExitOverlay — non-blocking combat exit dissolve + optional Victory crest.
 *
 * Mounted briefly after `state.combat` transitions from non-null -> null so the
 * tabletop underneath is immediately interactive at t = 0ms (`pointer-events: none`
 * and `aria-hidden="true"` throughout).
 */

import { useEffect, useRef } from "react";
import { UI_ART } from "../../assets/ui";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import {
  COMBAT_EXIT_DISSOLVE_MS,
  COMBAT_EXIT_REDUCED_MS,
  COMBAT_EXIT_VICTORY_MS,
} from "./combatTransitions";
import "./CombatExitOverlay.css";

export const COMBAT_EXIT_MODE_VICTORY = "victory" as const;
export const COMBAT_EXIT_MODE_DISSOLVE = "dissolve" as const;

export type CombatExitMode = typeof COMBAT_EXIT_MODE_VICTORY | typeof COMBAT_EXIT_MODE_DISSOLVE;

export interface CombatExitOverlayProps {
  readonly mode: CombatExitMode;
  readonly onDone: () => void;
  readonly durationMs?: number;
}

export function CombatExitOverlay({
  mode,
  onDone,
  durationMs,
}: CombatExitOverlayProps) {
  const isVictory = mode === COMBAT_EXIT_MODE_VICTORY;
  const onDoneRef = useRef(onDone);

  useEffect(() => {
    onDoneRef.current = onDone;
  }, [onDone]);

  useEffect(() => {
    const reduced = prefersReducedMotion();
    const defaultMs = isVictory ? COMBAT_EXIT_VICTORY_MS : COMBAT_EXIT_DISSOLVE_MS;
    const ms = reduced ? COMBAT_EXIT_REDUCED_MS : Math.max(0, durationMs ?? defaultMs);
    const timer = window.setTimeout(() => {
      onDoneRef.current();
    }, ms);
    return () => window.clearTimeout(timer);
  }, [durationMs, isVictory]);

  return (
    <div
      className={`combat-exit-overlay combat-exit-overlay--${mode}`}
      data-testid="combat-exit-overlay"
      data-exit-mode={mode}
      style={{ pointerEvents: "none" }}
      aria-hidden="true"
    >
      <div className="combat-exit-overlay__shutter combat-exit-overlay__shutter--left" />
      <div className="combat-exit-overlay__shutter combat-exit-overlay__shutter--right" />
      <div className="combat-exit-overlay__veil" />
      {isVictory && (
        <div className="combat-exit-overlay__center" data-testid="combat-victory-crest">
          <div className="combat-exit-overlay__rays" />
          <div className="combat-exit-overlay__ring" />
          <img
            className="combat-exit-overlay__crest"
            src={UI_ART.victoryCrestEmblem}
            alt=""
            aria-hidden="true"
          />
          <div className="combat-exit-overlay__plaque">
            <div className="combat-exit-overlay__glint" />
            <p className="combat-exit-overlay__label">Victory</p>
          </div>
        </div>
      )}
    </div>
  );
}
