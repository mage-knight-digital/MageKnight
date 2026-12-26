/**
 * Persistent progress spine for the setup flow.
 * Reads I · II · III across the top and shows the chosen scenario while heroes
 * are picked. Completed steps are clickable to step back; future steps are
 * locked.
 */

import { UI_ART } from "../../assets/ui";

export const SETUP_STEP_ADVENTURE = "adventure" as const;
export const SETUP_STEP_PARTY = "party" as const;
export const SETUP_STEP_MARCH = "march" as const;

export type SetupStepKey =
  | typeof SETUP_STEP_ADVENTURE
  | typeof SETUP_STEP_PARTY
  | typeof SETUP_STEP_MARCH;

export interface SetupSpineStep {
  readonly key: SetupStepKey;
  readonly numeral: string;
  readonly label: string;
}

const SETUP_SPINE_STEPS: readonly SetupSpineStep[] = [
  { key: SETUP_STEP_ADVENTURE, numeral: "I", label: "Adventure" },
  { key: SETUP_STEP_PARTY, numeral: "II", label: "Party" },
  { key: SETUP_STEP_MARCH, numeral: "III", label: "March" },
] as const;

interface SetupSpineProps {
  readonly stepIndex: number;
  readonly maxStep: number;
  readonly scenarioTitle: string;
  readonly steps?: readonly SetupSpineStep[];
  readonly subtitle?: string;
  /** Keeps the player here while something they started is still under way. */
  readonly isLocked?: boolean;
  readonly onGoToStep: (index: number) => void;
  readonly onBackToMenu?: () => void;
}

export function SetupSpine({
  stepIndex,
  maxStep,
  scenarioTitle,
  steps = SETUP_SPINE_STEPS,
  subtitle = "The Muster",
  isLocked = false,
  onGoToStep,
  onBackToMenu,
}: SetupSpineProps) {
  return (
    <header className="setup-spine">
      <div className="setup-spine__brand">
        <img className="setup-spine__crest" src={UI_ART.crestSunDay} alt="" aria-hidden="true" />
        <b>Mage Knight</b>
        <span>{subtitle}</span>
      </div>

      <nav className="setup-spine__steps" aria-label="Setup progress">
        {steps.map((spineStep, index) => {
          const state =
            index === stepIndex ? "is-active" : index < stepIndex ? "is-done" : "";
          const reachable = index <= maxStep && !isLocked;
          return (
            <div className="setup-spine__step-wrap" key={spineStep.key}>
              {index > 0 && (
                <span
                  className={`setup-spine__link ${index <= stepIndex ? "is-done" : ""}`}
                  aria-hidden="true"
                />
              )}
              <button
                type="button"
                className={`setup-spine__step ${state}`}
                disabled={!reachable}
                onClick={() => onGoToStep(index)}
                aria-current={index === stepIndex ? "step" : undefined}
              >
                <span>{spineStep.numeral}</span>
                <span>{spineStep.label}</span>
              </button>
            </div>
          );
        })}
      </nav>

      <div className="setup-spine__context">
        {stepIndex === 1 && <span className="setup-spine__context-value">{scenarioTitle}</span>}
        {onBackToMenu && (
          <button
            type="button"
            className="setup-button setup-button--ghost"
            disabled={isLocked}
            onClick={onBackToMenu}
          >
            Main Menu
          </button>
        )}
      </div>
    </header>
  );
}
