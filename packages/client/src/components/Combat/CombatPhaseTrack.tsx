import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  formatCombatPhase,
  type CombatPhase,
} from "@mage-knight/shared";
import {
  TableGlyph,
  TABLE_GLYPH_ATTACK,
  TABLE_GLYPH_BLOCK,
  TABLE_GLYPH_RANGED,
  TABLE_GLYPH_WOUND,
  type TableGlyphName,
} from "../TableGlyph";
import "./CombatPhaseTrack.css";

interface PhaseStep {
  readonly phase: CombatPhase;
  readonly glyph: TableGlyphName;
  readonly instruction: string;
}

const PHASE_STEPS: readonly PhaseStep[] = [
  {
    phase: COMBAT_PHASE_RANGED_SIEGE,
    glyph: TABLE_GLYPH_RANGED,
    instruction: "Strike before they reach you. Siege gets past one fortification; double fortification stops both.",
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
}

export function getFortificationBadgeLabel(
  isAtFortifiedSite: boolean,
  isWallFortified: boolean,
): string | null {
  if (isAtFortifiedSite && isWallFortified) {
    return "Fortified Site + Wall";
  }
  if (isWallFortified) {
    return "Wall Fortified";
  }
  if (isAtFortifiedSite) {
    return "Fortified Site";
  }
  return null;
}

/** The four steps of a fight, along the top edge of the table, and what to do in this one. */
export function CombatPhaseTrack({
  phase,
  isWon = false,
  activeFighterLabel,
  isAtFortifiedSite = false,
  isWallFortified = false,
  isGhostlyAttack = false,
}: CombatPhaseTrackProps) {
  const steps = isGhostlyAttack
    ? PHASE_STEPS.filter((step) => step.phase !== COMBAT_PHASE_ATTACK)
    : PHASE_STEPS;
  const currentIndex = steps.findIndex((step) => step.phase === phase);
  const fortificationLabel = !isWon
    ? getFortificationBadgeLabel(isAtFortifiedSite, isWallFortified)
    : null;

  return (
    <section className="phase-track" aria-label="Combat phase">
      <ol className="phase-track__steps">
        {steps.map((step, index) => {
          const isCurrent = index === currentIndex;
          const state = isCurrent ? "now" : index < currentIndex ? "done" : "next";
          return (
            <li
              key={step.phase}
              className={`phase-track__step phase-track__step--${state}`}
              aria-current={isCurrent ? "step" : undefined}
            >
              <span className="phase-track__hex"><TableGlyph name={step.glyph} /></span>
              {formatCombatPhase(step.phase)}
            </li>
          );
        })}
      </ol>
      <p className="phase-track__instruction" aria-live="polite">
        {activeFighterLabel ? `${activeFighterLabel} — ` : ""}
        {isWon ? FIGHT_WON : steps[currentIndex]?.instruction}
      </p>
      {fortificationLabel && (
        <p className="phase-track__fortification" data-testid="combat-fortification-badge">
          {fortificationLabel}
        </p>
      )}
    </section>
  );
}
