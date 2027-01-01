/**
 * HealingAllocationOverlay - share healing out between your own Wounds and your wounded Units.
 *
 * Supports:
 * - Site healing at Villages (3 Inf/HP) and Monasteries (2 Inf/HP), combined with any
 *   accumulated healing points from cards/skills/units.
 * - Pool-only healing (SpendHealingOnHero / SpendHealingOnUnit) anywhere outside combat, including while Resting.
 * - Multi-level units (cost = unit level per wound) and poisoned units (2 wounds, partial or full).
 * - Multi-step dispatch across sequential Rust engine epochs on Confirm.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { hexKey, UNIT_STATE_READY } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import type { LegalAction } from "../../rust/types";
import {
  computeHealingBudget,
  evaluateHealingAllocation,
  getConqueredVolkareCampShieldBonus,
  pickNextHealingAction,
  type HealingAllocationDraft,
} from "../../rust/healingAllocation";
import { TableQuestion } from "../TableQuestion";
import "./HealingAllocationOverlay.css";

const EMPTY_DRAFT: HealingAllocationDraft = {
  heroWounds: 0,
  unitHeals: {},
};

function hasRemainingSteps(plan: HealingAllocationDraft): boolean {
  return (
    plan.heroWounds > 0 ||
    Object.values(plan.unitHeals).some((count) => count > 0)
  );
}

export interface HealingAllocationOverlayProps {
  isOpen: boolean;
  onClose: () => void;
}

export function HealingAllocationOverlay({ isOpen, onClose }: HealingAllocationOverlayProps) {
  if (!isOpen) return null;
  return <HealingAllocationDialog onClose={onClose} />;
}

interface HealRowChip {
  readonly label: string;
  readonly tone?: "default" | "alert" | "muted";
}

interface HealRowProps {
  readonly name: string;
  readonly detail?: string;
  readonly chips?: readonly HealRowChip[];
  readonly count: number;
  readonly countTestId: string;
  readonly canAdd: boolean;
  readonly canRemove: boolean;
  readonly onAdjust: (delta: number) => void;
}

function HealRow({
  name,
  detail,
  chips,
  count,
  countTestId,
  canAdd,
  canRemove,
  onAdjust,
}: HealRowProps) {
  return (
    <li className={`healing__row ${count > 0 ? "healing__row--picked" : ""}`}>
      <span className="healing__name">
        <span className="healing__name-title">{name}</span>
        {chips && chips.length > 0 && (
          <span className="healing__chips">
            {chips.map((chip, index) => (
              <span
                key={`${chip.label}-${index}`}
                className={
                  chip.tone === "alert"
                    ? "healing__chip healing__chip--alert"
                    : chip.tone === "muted"
                      ? "healing__chip healing__chip--muted"
                      : "healing__chip"
                }
              >
                {chip.label}
              </span>
            ))}
          </span>
        )}
        {detail && <small>{detail}</small>}
      </span>
      <button type="button" className="healing__step" onClick={() => onAdjust(-1)} disabled={!canRemove} aria-label={`Heal one less: ${name}`}>
        −
      </button>
      <output className="healing__count" data-testid={countTestId}>{count}</output>
      <button type="button" className="healing__step" onClick={() => onAdjust(1)} disabled={!canAdd} aria-label={`Heal one more: ${name}`}>
        +
      </button>
    </li>
  );
}

function countWounds(count: number): string {
  return count === 1 ? "1 Wound" : `${count} Wounds`;
}

interface ActiveSubmission {
  readonly submitId: number;
  readonly baselineErrorId: number;
  readonly dispatchedEpoch: number;
  readonly remainingPlan: HealingAllocationDraft;
  readonly queuedAction: LegalAction | null;
}

function HealingAllocationDialog({ onClose }: { onClose: () => void }) {
  const { state, legalActions, sendAction, epoch, connectionStatus, lastActionError } = useGame();
  const player = useMyPlayer();

  const [draft, setDraft] = useState<HealingAllocationDraft>(EMPTY_DRAFT);
  const [submission, setSubmission] = useState<ActiveSubmission | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [shouldClose, setShouldClose] = useState(false);
  const submitSeqRef = useRef(0);
  const lastSentKeyRef = useRef<string | null>(null);
  const isSubmitting = submission !== null;

  // Determine the site on the player's current hex
  const currentSite =
    state && player?.position
      ? state.map.hexes[hexKey(player.position)]?.site ?? null
      : null;

  const campShieldBonus = useMemo(
    () => getConqueredVolkareCampShieldBonus(state, player),
    [state, player],
  );

  const budget = useMemo(() => {
    if (!player) return null;
    return computeHealingBudget(
      player,
      currentSite?.siteType ?? null,
      legalActions,
      currentSite?.isBurned ?? false,
      campShieldBonus,
    );
  }, [player, currentSite?.siteType, currentSite?.isBurned, legalActions, campShieldBonus]);

  const evaluation = useMemo(() => {
    if (!budget) return null;
    return evaluateHealingAllocation(budget, draft);
  }, [budget, draft]);

  // Adjust submission state during render when an error, disconnect, or new epoch arrives.
  // This avoids setState-in-effect cascading renders while keeping WebSocket dispatch in an effect.
  if (submission !== null) {
    if (lastActionError !== null && lastActionError !== undefined && lastActionError.id > submission.baselineErrorId) {
      setSubmission(null);
      setActionError(lastActionError.message);
    } else if (connectionStatus !== null && connectionStatus !== "connected") {
      // Drop the uncertain draft because the server may have accepted the in-flight heal before disconnecting.
      setSubmission(null);
      setDraft(EMPTY_DRAFT);
      setActionError(
        "Connection lost while applying healing. Check your wounds and select any remaining heals after reconnecting.",
      );
    } else if (submission.dispatchedEpoch !== epoch) {
      if (!hasRemainingSteps(submission.remainingPlan)) {
        setSubmission(null);
        setShouldClose(true);
      } else {
        setDraft(submission.remainingPlan);
        const next = pickNextHealingAction(submission.remainingPlan, legalActions);
        if (!next) {
          setSubmission(null);
          setActionError(
            "The remaining healing actions are no longer available. Adjust your allocation or try again.",
          );
        } else {
          setSubmission({
            ...submission,
            dispatchedEpoch: epoch,
            remainingPlan: next.remainingDraft,
            queuedAction: next.action,
          });
        }
      }
    }
  }

  // Close after the final acknowledged epoch completes
  useEffect(() => {
    if (shouldClose) {
      onClose();
    }
  }, [shouldClose, onClose]);

  // Dispatch queued follow-up step for the newly advanced epoch
  useEffect(() => {
    if (!submission || submission.queuedAction === null) return;
    const dispatchKey = `${submission.submitId}:${submission.dispatchedEpoch}`;
    if (lastSentKeyRef.current === dispatchKey) return;
    lastSentKeyRef.current = dispatchKey;
    if (sendAction(submission.queuedAction) === false) {
      let cancelled = false;
      const failedSubmitId = submission.submitId;
      queueMicrotask(() => {
        if (cancelled) return;
        setSubmission((prev) => (prev?.submitId === failedSubmitId ? null : prev));
        setActionError("Could not send the next healing action. Please try again.");
      });
      return () => {
        cancelled = true;
      };
    }
  }, [submission, sendAction]);

  const canIncrementHero = useMemo(() => {
    if (!budget || isSubmitting) return false;
    return evaluateHealingAllocation(budget, {
      ...draft,
      heroWounds: draft.heroWounds + 1,
    }).isValid;
  }, [budget, draft, isSubmitting]);

  const handleAdjustHero = useCallback((delta: number) => {
    setActionError(null);
    setDraft((prev) => ({
      ...prev,
      heroWounds: Math.max(0, prev.heroWounds + delta),
    }));
  }, []);

  const handleAdjustUnit = useCallback((instanceId: string, delta: number) => {
    setActionError(null);
    setDraft((prev) => {
      const current = prev.unitHeals[instanceId] ?? 0;
      const next = Math.max(0, current + delta);
      const nextUnitHeals = { ...prev.unitHeals };
      if (next === 0) {
        delete nextUnitHeals[instanceId];
      } else {
        nextUnitHeals[instanceId] = next;
      }
      return {
        ...prev,
        unitHeals: nextUnitHeals,
      };
    });
  }, []);

  const handleConfirm = useCallback(() => {
    if (!evaluation?.canConfirm || isSubmitting) return;
    const first = pickNextHealingAction(draft, legalActions);
    if (!first) {
      setActionError("No matching legal healing action is currently available.");
      return;
    }

    if (!hasRemainingSteps(first.remainingDraft)) {
      if (sendAction(first.action) === false) {
        setActionError("Could not send healing action. Please try again.");
        return;
      }
      onClose();
      return;
    }

    if (sendAction(first.action) === false) {
      setActionError("Could not send healing action. Please try again.");
      return;
    }

    const submitId = ++submitSeqRef.current;
    lastSentKeyRef.current = `${submitId}:${epoch}`;
    setActionError(null);
    setSubmission({
      submitId,
      baselineErrorId: lastActionError?.id ?? 0,
      dispatchedEpoch: epoch,
      remainingPlan: first.remainingDraft,
      queuedAction: null,
    });
  }, [
    evaluation?.canConfirm,
    isSubmitting,
    draft,
    legalActions,
    epoch,
    sendAction,
    onClose,
    lastActionError?.id,
  ]);

  // Keyboard shortcuts: Escape to close, Enter to confirm
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !isSubmitting) {
        event.preventDefault();
        onClose();
      } else if (event.key === "Enter" && evaluation?.canConfirm && !isSubmitting) {
        event.preventDefault();
        handleConfirm();
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isSubmitting, evaluation?.canConfirm, onClose, handleConfirm]);

  if (!player || !budget || !evaluation) {
    return null;
  }

  const isAtSite = budget.mode === "site" && budget.healCost !== null;
  const title = isAtSite && budget.siteName ? `Healing at the ${budget.siteName}` : "Share out your healing";
  const price = (points: number) =>
    isAtSite && budget.healCost !== null
      ? `${points * budget.healCost} Influence for each Wound`
      : `${points} healing for each Wound`;
  const hasAnyTargets = budget.heroWoundsInHand > 0 || budget.woundedUnits.length > 0;
  const hasPoisonedUnit = budget.woundedUnits.some((unit) => unit.isPoisoned);
  const totalUnitHeals = Object.values(draft.unitHeals).reduce((sum, count) => sum + count, 0);
  const allocationParts: string[] = [];
  if (draft.heroWounds > 0) {
    allocationParts.push(
      draft.heroWounds === 1 ? "1 Hero Wound" : `${draft.heroWounds} Hero Wounds`,
    );
  }
  if (totalUnitHeals > 0) {
    allocationParts.push(
      totalUnitHeals === 1 ? "1 Unit Wound" : `${totalUnitHeals} Unit Wounds`,
    );
  }
  const allocationCostSummary = isAtSite
    ? `${evaluation.influenceCost} Influence`
    : `${evaluation.allocatedPoints} healing`;
  const allocationSummary =
    allocationParts.length > 0
      ? `Selected: ${allocationParts.join(" and ")} (${allocationCostSummary})`
      : hasAnyTargets
        ? "Use + to choose wounds to heal."
        : null;

  return (
    <TableQuestion>
      <div className="healing wt-modal-in" role="dialog" aria-modal="true" aria-label={title}>
        <h2 className="healing__title">{title}</h2>
        <p className="healing__budget">
          {isAtSite
            ? `You have ${Math.max(0, budget.effectiveInfluence - evaluation.influenceCost)} Influence left to spend.`
            : `You have ${evaluation.remainingPoints} healing left to give.`}
          {isAtSite && budget.poolHealingPoints > 0 && ` ${budget.poolHealingPoints} healing from your cards can heal your Wounds or your Units.`}
          {isAtSite && budget.reputationBonusPending !== 0 && " Your Reputation is already counted."}
        </p>

        {hasPoisonedUnit && (
          <p className="healing__poison-note" data-testid="healing-poison-note">
            Poisoned units take 2 Wounds. Healing 1 removes half the poison damage; healing 2 clears it.
          </p>
        )}

        {!hasAnyTargets && <p className="healing__budget">Nobody is wounded.</p>}
        {actionError && (
          <p className="healing__error" role="alert" data-testid="healing-error">
            {actionError}
          </p>
        )}
        <ul className="healing__rows">
          {budget.heroWoundsInHand > 0 && (
            <HealRow
              name={`${countWounds(budget.heroWoundsInHand)} in your hand`}
              detail={budget.canHealHero ? price(1) : "No healing available for your Wounds"}
              count={draft.heroWounds}
              countTestId="hero-heal-count"
              canAdd={canIncrementHero}
              canRemove={draft.heroWounds > 0 && !isSubmitting}
              onAdjust={handleAdjustHero}
            />
          )}
          {budget.woundedUnits.map((unit) => {
            const allocated = draft.unitHeals[unit.instanceId] ?? 0;
            const playerUnit = player.units.find((entry) => entry.instanceId === unit.instanceId);
            const readiness = playerUnit
              ? playerUnit.state === UNIT_STATE_READY
                ? "Ready"
                : "Spent"
              : null;
            const chips: HealRowChip[] = [];
            if (readiness) {
              chips.push({
                label: readiness,
                tone: readiness === "Spent" ? "muted" : "default",
              });
            }
            if (unit.isPoisoned) {
              chips.push({ label: "Poisoned: 2 Wounds", tone: "alert" });
            }
            chips.push({ label: price(unit.level), tone: "muted" });
            const canAdd =
              !isSubmitting &&
              evaluateHealingAllocation(budget, {
                ...draft,
                unitHeals: { ...draft.unitHeals, [unit.instanceId]: allocated + 1 },
              }).isValid;
            return (
              <HealRow
                key={unit.instanceId}
                name={unit.name}
                chips={chips}
                count={allocated}
                countTestId={`unit-heal-count-${unit.instanceId}`}
                canAdd={canAdd}
                canRemove={allocated > 0 && !isSubmitting}
                onAdjust={(delta) => handleAdjustUnit(unit.instanceId, delta)}
              />
            );
          })}
        </ul>

        {allocationSummary && (
          <p className="healing__summary" data-testid="healing-allocation-summary" aria-live="polite">
            {allocationSummary}
          </p>
        )}

        <div className="healing__buttons">
          <button type="button" className="healing__button" onClick={onClose} disabled={isSubmitting}>
            Not now
          </button>
          <button
            type="button"
            className="healing__button healing__button--confirm"
            onClick={handleConfirm}
            disabled={!evaluation.canConfirm || isSubmitting}
            data-testid="confirm-healing-btn"
          >
            {isSubmitting ? "Healing…" : "Heal"}
          </button>
        </div>
      </div>
    </TableQuestion>
  );
}
