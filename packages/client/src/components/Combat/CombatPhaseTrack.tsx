import { memo, useEffect, useRef, type CSSProperties, type Ref } from "react";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  formatCombatPhase,
  type CombatPhase,
} from "@mage-knight/shared";
import { playSound } from "../../utils/audioManager";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { prefersReducedMotion } from "../../utils/reducedMotion";
import { GameIcon } from "../Icons";
import {
  TableGlyph,
  TABLE_GLYPH_ATTACK,
  TABLE_GLYPH_BLOCK,
  TABLE_GLYPH_RANGED,
  TABLE_GLYPH_WOUND,
  type TableGlyphName,
} from "../TableGlyph";
import type { IncomingDamageSummary } from "./combatMathPreview";
import "./CombatPhaseTrack.css";

const COMPACT_TRACK_THRESHOLD_PX = 600;

interface PhaseStep {
  readonly phase: CombatPhase;
  readonly glyph: TableGlyphName;
  readonly instruction: string;
}

const PHASE_STEPS: readonly PhaseStep[] = [
  {
    phase: COMBAT_PHASE_RANGED_SIEGE,
    glyph: TABLE_GLYPH_RANGED,
    instruction: "Strike before they reach you. Siege breaks one fortification; double stops both.",
  },
  {
    phase: COMBAT_PHASE_BLOCK,
    glyph: TABLE_GLYPH_BLOCK,
    instruction: "Match an attack in full to stop it. Falling short does nothing.",
  },
  {
    phase: COMBAT_PHASE_ASSIGN_DAMAGE,
    glyph: TABLE_GLYPH_WOUND,
    instruction: "Every attack you didn't block lands on you or your units.",
  },
  {
    phase: COMBAT_PHASE_ATTACK,
    glyph: TABLE_GLYPH_ATTACK,
    instruction: "Match an enemy's armor to defeat it.",
  },
];

const FIGHT_WON = "No enemy is left standing.";

interface CombatPhaseTrackProps {
  readonly phase: CombatPhase;
  /** Every enemy is defeated, so all that's left is to leave the field. */
  readonly isWon?: boolean;
  /** Active participant label shown during sequential cooperative city assault. */
  readonly activeFighterLabel?: string;
  /** True when assaulting a fortified site (Keep, Mage Tower, City). */
  readonly isAtFortifiedSite?: boolean;
  /** True when combat crosses a Lost Legion wall. */
  readonly isWallFortified?: boolean;
  /** True during a Ghostly Attack (#505): Ranged/Siege -> Block -> Assign Damage only. */
  readonly isGhostlyAttack?: boolean;
  /** Whether units are generally allowed in this combat (defaults to true for legacy snapshots). */
  readonly unitsAllowed?: boolean;
  /** True when only one chosen unit may participate (Maze/Labyrinth). */
  readonly hasSingleUnitLimit?: boolean;
  /** True when `!unitsAllowed` yet an exempt unit (Bonds of Loyalty) may still participate. */
  readonly hasExemptUnit?: boolean;
  /** Display name of the sole chosen unit when `hasSingleUnitLimit` is true. */
  readonly allowedUnitName?: string;
  /** Remaining unblocked incoming damage summary during Assign Damage. */
  readonly incomingDamage?: IncomingDamageSummary | null;
  /** True while OfferView covers the table so the phase track yields cleanly without blocking tabs. */
  readonly isOfferViewVisible?: boolean;
  /** Optional ref for measuring the rendered bottom edge so enemy rows always clear it. */
  readonly trackRef?: Ref<HTMLElement>;
  /** Optional entrance delay in ms so the track glides in after the Clash Herald clears. */
  readonly entryDelayMs?: number;
}

export function getFortificationBadgeLabel(
  isAtFortifiedSite: boolean,
  isWallFortified: boolean,
): string | null {
  if (isAtFortifiedSite && isWallFortified) {
    return "Fortified site + wall";
  }
  if (isWallFortified) {
    return "Wall fortified";
  }
  if (isAtFortifiedSite) {
    return "Fortified site";
  }
  return null;
}

export function getUnitRestrictionBadge(
  unitsAllowed: boolean,
  hasSingleUnitLimit: boolean,
  hasExemptUnit: boolean,
  allowedUnitName?: string,
): { readonly label: string; readonly title: string } | null {
  if (!unitsAllowed && hasExemptUnit) {
    return {
      label: "Bonds unit only",
      title: "Units cannot be used in this combat, except your unit bound to Bonds of Loyalty.",
    };
  }
  if (!unitsAllowed) {
    return {
      label: "No units allowed",
      title: "Units cannot be used in this combat.",
    };
  }
  if (hasSingleUnitLimit) {
    return {
      label: "1 unit only",
      title: allowedUnitName
        ? `Only ${allowedUnitName} may participate in this combat.`
        : "Only your chosen unit may participate in this combat.",
    };
  }
  return null;
}

/** The four steps of a fight, along the top edge of the table, and what to do in this one. */
export const CombatPhaseTrack = memo(function CombatPhaseTrack({
  phase,
  isWon = false,
  activeFighterLabel,
  isAtFortifiedSite = false,
  isWallFortified = false,
  isGhostlyAttack = false,
  unitsAllowed = true,
  hasSingleUnitLimit = false,
  hasExemptUnit = false,
  allowedUnitName,
  incomingDamage = null,
  isOfferViewVisible = false,
  trackRef,
  entryDelayMs = 0,
}: CombatPhaseTrackProps) {
  const { gap } = useTopHudGap(true);
  const prevPhaseRef = useRef<CombatPhase>(phase);
  useEffect(() => {
    if (prevPhaseRef.current === phase) return;
    prevPhaseRef.current = phase;
    if (!isWon) {
      playSound("combatPhaseShift");
    }
  }, [phase, isWon]);
  const steps = isGhostlyAttack
    ? PHASE_STEPS.filter((step) => step.phase !== COMBAT_PHASE_ATTACK)
    : PHASE_STEPS;
  const currentIndex = steps.findIndex((step) => step.phase === phase);
  const fortificationLabel = !isWon
    ? getFortificationBadgeLabel(isAtFortifiedSite, isWallFortified)
    : null;
  const unitRestriction = !isWon
    ? getUnitRestrictionBadge(unitsAllowed, hasSingleUnitLimit, hasExemptUnit, allowedUnitName)
    : null;
  const instructionText =
    !isWon && phase === COMBAT_PHASE_ASSIGN_DAMAGE && !unitsAllowed && !hasExemptUnit
      ? "Every attack you didn't block lands on your hero (units cannot be used)."
      : steps[currentIndex]?.instruction;
  const isCompact = gap.width < COMPACT_TRACK_THRESHOLD_PX;
  const trackClassName = [
    "phase-track",
    isWon && "phase-track--won",
    isCompact && "phase-track--compact",
    isOfferViewVisible && "phase-track--behind-offers",
  ]
    .filter(Boolean)
    .join(" ");
  const safeEntryDelayMs = entryDelayMs > 0 && !prefersReducedMotion() ? Math.round(entryDelayMs) : 0;
  const trackStyle = {
    left: `${gap.center}px`,
    maxWidth: `${gap.width}px`,
    ...(safeEntryDelayMs > 0 ? { "--phase-track-delay": `${safeEntryDelayMs}ms` } : {}),
  } as CSSProperties;

  return (
    <section
      className={trackClassName}
      style={trackStyle}
      aria-label="Combat phase"
      aria-hidden={isOfferViewVisible || undefined}
      ref={trackRef}
    >
      <ol className="phase-track__steps">
        {steps.map((step, index) => {
          const isCurrent = index === currentIndex;
          const isDone = index < currentIndex;
          const state = isCurrent ? "now" : isDone ? "done" : "next";
          return (
            <li
              key={step.phase}
              className={`phase-track__step phase-track__step--${state}`}
              aria-current={isCurrent ? "step" : undefined}
            >
              {index > 0 && (
                <span
                  className={isDone || isCurrent ? "phase-track__connector phase-track__connector--lit" : "phase-track__connector"}
                  aria-hidden="true"
                />
              )}
              <span
                key={isCurrent ? `${step.phase}-active` : step.phase}
                className={isCurrent ? "phase-track__hex phase-track__hex--pulse" : "phase-track__hex"}
              >
                <TableGlyph name={step.glyph} />
              </span>
              <span className="phase-track__label">{formatCombatPhase(step.phase)}</span>
            </li>
          );
        })}
      </ol>
      <div className="phase-track__sub">
        <p
          key={isWon ? "won" : phase}
          className="phase-track__instruction phase-track__instruction--fade"
          aria-live="polite"
        >
          {activeFighterLabel ? `${activeFighterLabel} — ` : ""}
          {isWon ? FIGHT_WON : instructionText}
        </p>
        {!isWon && incomingDamage && incomingDamage.totalDamage > 0 && (
          <span
            className="phase-track__incoming"
            data-testid="combat-incoming-damage"
            role="status"
            title={`${incomingDamage.totalDamage} unblocked damage remaining across ${incomingDamage.attackCount} ${incomingDamage.attackCount === 1 ? "attack" : "attacks"}`}
          >
            <TableGlyph name={TABLE_GLYPH_WOUND} />
            {isCompact
              ? `Incoming: ${incomingDamage.totalDamage} dmg`
              : `Incoming: ${incomingDamage.totalDamage} dmg (${incomingDamage.attackCount} unblocked)`}
          </span>
        )}
        {fortificationLabel && (
          <span className="phase-track__fortification" data-testid="combat-fortification-badge" role="status">
            <GameIcon type="fortified" size="sm" className="phase-track__fortification-emblem" />
            {fortificationLabel}
          </span>
        )}
        {unitRestriction && (
          <span
            className="phase-track__unit-restriction"
            data-testid="combat-unit-restriction-badge"
            role="status"
            title={unitRestriction.title}
          >
            {unitRestriction.label}
          </span>
        )}
      </div>
    </section>
  );
});
