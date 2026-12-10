/**
 * HealingAllocationOverlay - Allocate healing points between hero wounds and wounded units.
 *
 * Supports:
 * - Site healing at Villages (3 Inf/HP) and Monasteries (2 Inf/HP), combined with any
 *   accumulated healing points from cards/skills/units.
 * - Pool-only healing (SpendHealingOnUnit) anywhere outside combat, including while Resting.
 * - Multi-level units (cost = unit level per wound) and poisoned units (2 wounds, partial or full).
 * - Multi-step dispatch across sequential Rust engine epochs on Confirm.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { hexKey, UNIT_STATE_READY } from "@mage-knight/shared";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  computeHealingBudget,
  evaluateHealingAllocation,
  pickNextHealingAction,
  type HealingAllocationDraft,
} from "../../rust/legalActionUtils";
import type { RustClientPlayer } from "../../rust/types";
import "./HealingAllocationOverlay.css";

const ROMAN_LEVELS: Record<number, string> = {
  1: "I",
  2: "II",
  3: "III",
  4: "IV",
};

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
  useRegisterOverlay(isOpen);

  if (!isOpen) {
    return null;
  }

  return <HealingAllocationDialog onClose={onClose} />;
}

function HealingAllocationDialog({ onClose }: { onClose: () => void }) {
  const { state, legalActions, sendAction, epoch } = useGame();
  const player = useMyPlayer();

  const [draft, setDraft] = useState<HealingAllocationDraft>(EMPTY_DRAFT);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const remainingPlanRef = useRef<HealingAllocationDraft | null>(null);
  const lastDispatchedEpochRef = useRef<number | null>(null);

  // Determine the site type on the player's current hex
  const currentSiteType = useMemo(() => {
    if (!state || !player?.position) return null;
    const hex = state.map.hexes[hexKey(player.position)];
    return hex?.site?.siteType ?? null;
  }, [state, player?.position]);

  const budget = useMemo(() => {
    if (!player) return null;
    // #1326: useMyPlayer still returns legacy ClientPlayer until GameContext migrates
    return computeHealingBudget(
      player as unknown as RustClientPlayer,
      currentSiteType,
      legalActions,
    );
  }, [player, currentSiteType, legalActions]);

  const evaluation = useMemo(() => {
    if (!budget) return null;
    return evaluateHealingAllocation(budget, draft);
  }, [budget, draft]);

  // Synchronize remaining steps of a multi-action confirmation with incoming server epochs
  useEffect(() => {
    const remaining = remainingPlanRef.current;
    if (!remaining) return;
    if (lastDispatchedEpochRef.current === epoch) return;

    if (!hasRemainingSteps(remaining)) {
      remainingPlanRef.current = null;
      lastDispatchedEpochRef.current = null;
      onClose();
      return;
    }

    const next = pickNextHealingAction(remaining, legalActions);
    if (!next) {
      remainingPlanRef.current = null;
      lastDispatchedEpochRef.current = null;
      onClose();
      return;
    }

    lastDispatchedEpochRef.current = epoch;
    remainingPlanRef.current = next.remainingDraft;
    sendAction(next.action);
  }, [epoch, legalActions, sendAction, onClose]);

  const canIncrementHero = useMemo(() => {
    if (!budget || isSubmitting) return false;
    return evaluateHealingAllocation(budget, {
      ...draft,
      heroWounds: draft.heroWounds + 1,
    }).isValid;
  }, [budget, draft, isSubmitting]);

  const handleAdjustHero = useCallback((delta: number) => {
    setDraft((prev) => ({
      ...prev,
      heroWounds: Math.max(0, prev.heroWounds + delta),
    }));
  }, []);

  const handleAdjustUnit = useCallback((instanceId: string, delta: number) => {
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

  const handleReset = useCallback(() => {
    setDraft(EMPTY_DRAFT);
  }, []);

  const handleConfirm = useCallback(() => {
    if (!evaluation?.canConfirm || isSubmitting) return;
    const first = pickNextHealingAction(draft, legalActions);
    if (!first) return;

    if (!hasRemainingSteps(first.remainingDraft)) {
      sendAction(first.action);
      onClose();
      return;
    }

    setIsSubmitting(true);
    lastDispatchedEpochRef.current = epoch;
    remainingPlanRef.current = first.remainingDraft;
    sendAction(first.action);
  }, [evaluation?.canConfirm, isSubmitting, draft, legalActions, epoch, sendAction, onClose]);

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

  const title =
    budget.mode === "site" && budget.siteName
      ? `${budget.siteName} Healing`
      : "Spend Healing Points";

  const subtitle =
    budget.mode === "site" && budget.healCost !== null
      ? `${budget.healCost} Influence = 1 Healing Point`
      : "Allocate accumulated healing points to wounded units";

  const hasAnyTargets = budget.canHealHero || budget.woundedUnits.length > 0;
  const remainingInfluence = Math.max(0, budget.effectiveInfluence - evaluation.influenceCost);

  return (
    <div
      className="overlay healing-allocation-backdrop"
      onClick={!isSubmitting ? onClose : undefined}
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div
        className="overlay__content healing-allocation"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="healing-allocation__header">
          <div>
            <h2 className="healing-allocation__title">{title}</h2>
            <p className="healing-allocation__subtitle">{subtitle}</p>
          </div>
          <button
            type="button"
            className="healing-allocation__close"
            onClick={onClose}
            disabled={isSubmitting}
            aria-label="Close healing dialog"
          >
            &times;
          </button>
        </div>

        {/* Budget Summary Strip */}
        <div className="healing-allocation__budget">
          <div className="healing-allocation__stat">
            <span className="healing-allocation__stat-label">Healing Points</span>
            <span className="healing-allocation__stat-value healing-allocation__stat-value--heal">
              {evaluation.allocatedPoints} / {budget.totalAvailablePoints} HP
            </span>
            {budget.poolHealingPoints > 0 && budget.mode === "site" && (
              <span className="healing-allocation__stat-detail">
                {budget.poolHealingPoints} pool + {budget.buyableHealingPoints} site
              </span>
            )}
          </div>

          {budget.mode === "site" && (
            <div className="healing-allocation__stat">
              <span className="healing-allocation__stat-label">Influence Cost</span>
              <span className="healing-allocation__stat-value healing-allocation__stat-value--influence">
                {evaluation.influenceCost} / {budget.effectiveInfluence}
              </span>
              <span className="healing-allocation__stat-detail">
                {remainingInfluence} remaining
                {budget.reputationBonusPending !== 0
                  ? ` (incl. ${budget.reputationBonusPending > 0 ? "+" : ""}${budget.reputationBonusPending} rep)`
                  : ""}
              </span>
            </div>
          )}
        </div>

        {/* Target Rows */}
        {!hasAnyTargets ? (
          <p className="healing-allocation__empty">
            No hero wounds or wounded units available to heal.
          </p>
        ) : (
          <div className="healing-allocation__targets">
            {/* Hero Wounds Row */}
            {budget.heroWoundsInHand > 0 && (
              <div className="healing-allocation__section">
                <h3 className="healing-allocation__section-title">Hero</h3>
                <div
                  className={`healing-allocation__row ${
                    draft.heroWounds > 0 ? "healing-allocation__row--active" : ""
                  }`}
                >
                  <div className="healing-allocation__target-info">
                    <div className="healing-allocation__target-name">
                      Hero Wounds in Hand
                      <span className="healing-allocation__badge healing-allocation__badge--wound">
                        {budget.heroWoundsInHand} wound{budget.heroWoundsInHand !== 1 ? "s" : ""}
                      </span>
                    </div>
                    <div className="healing-allocation__target-meta">
                      {budget.canHealHero && budget.healCost !== null
                        ? `1 HP (${budget.healCost} Inf) per wound`
                        : "Requires site influence to buy hero healing"}
                    </div>
                  </div>

                  <div className="healing-allocation__controls">
                    <button
                      type="button"
                      className="healing-allocation__step-btn"
                      onClick={() => handleAdjustHero(-1)}
                      disabled={draft.heroWounds <= 0 || isSubmitting}
                      aria-label="Decrease hero wounds healed"
                    >
                      -
                    </button>
                    <span className="healing-allocation__count" data-testid="hero-heal-count">
                      {draft.heroWounds}
                    </span>
                    <button
                      type="button"
                      className="healing-allocation__step-btn"
                      onClick={() => handleAdjustHero(1)}
                      disabled={!canIncrementHero}
                      aria-label="Increase hero wounds healed"
                    >
                      +
                    </button>
                  </div>
                </div>
              </div>
            )}

            {/* Wounded Units Section */}
            {budget.woundedUnits.length > 0 && (
              <div className="healing-allocation__section">
                <h3 className="healing-allocation__section-title">Wounded Units</h3>
                {budget.woundedUnits.map((unit) => {
                  const allocated = draft.unitHeals[unit.instanceId] ?? 0;
                  const canIncrementUnit =
                    !isSubmitting &&
                    evaluateHealingAllocation(budget, {
                      ...draft,
                      unitHeals: {
                        ...draft.unitHeals,
                        [unit.instanceId]: allocated + 1,
                      },
                    }).isValid;

                  const romanLevel = ROMAN_LEVELS[unit.level] ?? String(unit.level);
                  const costLabel =
                    budget.mode === "site" && budget.healCost !== null
                      ? `${unit.level} HP (${unit.level * budget.healCost} Inf) per wound`
                      : `${unit.level} HP per wound`;

                  let poisonHint: string | null = null;
                  if (unit.isPoisoned) {
                    if (allocated === 1) {
                      poisonHint = "Partial heal — 1 wound will remain";
                    } else if (allocated === 2) {
                      poisonHint = "Full heal — removes both poison wounds";
                    }
                  }

                  return (
                    <div
                      key={unit.instanceId}
                      className={`healing-allocation__row ${
                        allocated > 0 ? "healing-allocation__row--active" : ""
                      }`}
                    >
                      <div className="healing-allocation__target-info">
                        <div className="healing-allocation__target-name">
                          <span>{unit.name}</span>
                          <span className="healing-allocation__badge healing-allocation__badge--level">
                            Lv {romanLevel}
                          </span>
                          <span
                            className={`healing-allocation__badge ${
                              unit.isPoisoned
                                ? "healing-allocation__badge--poison"
                                : "healing-allocation__badge--wound"
                            }`}
                          >
                            {unit.isPoisoned ? "Poisoned (2 wounds)" : "1 wound"}
                          </span>
                          {unit.state !== UNIT_STATE_READY && (
                            <span className="healing-allocation__badge healing-allocation__badge--spent">
                              Spent
                            </span>
                          )}
                        </div>
                        <div className="healing-allocation__target-meta">
                          {costLabel}
                          {poisonHint ? ` · ${poisonHint}` : ""}
                        </div>
                      </div>

                      <div className="healing-allocation__controls">
                        <button
                          type="button"
                          className="healing-allocation__step-btn"
                          onClick={() => handleAdjustUnit(unit.instanceId, -1)}
                          disabled={allocated <= 0 || isSubmitting}
                          aria-label={`Decrease wounds healed for ${unit.name}`}
                        >
                          -
                        </button>
                        <span
                          className="healing-allocation__count"
                          data-testid={`unit-heal-count-${unit.instanceId}`}
                        >
                          {allocated}
                        </span>
                        <button
                          type="button"
                          className="healing-allocation__step-btn"
                          onClick={() => handleAdjustUnit(unit.instanceId, 1)}
                          disabled={!canIncrementUnit}
                          aria-label={`Increase wounds healed for ${unit.name}`}
                        >
                          +
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {/* Footer Actions */}
        <div className="healing-allocation__footer">
          <div className="healing-allocation__summary-text">
            {evaluation.allocatedPoints > 0
              ? `Allocating ${evaluation.allocatedPoints} HP${
                  budget.mode === "site" ? ` (${evaluation.influenceCost} Influence)` : ""
                }`
              : `${evaluation.remainingPoints} HP available to allocate`}
          </div>

          <div className="healing-allocation__buttons">
            {evaluation.allocatedPoints > 0 && (
              <button
                type="button"
                className="healing-allocation__btn healing-allocation__btn--ghost"
                onClick={handleReset}
                disabled={isSubmitting}
              >
                Reset
              </button>
            )}
            <button
              type="button"
              className="healing-allocation__btn healing-allocation__btn--secondary"
              onClick={onClose}
              disabled={isSubmitting}
            >
              Cancel
            </button>
            <button
              type="button"
              className="healing-allocation__btn healing-allocation__btn--confirm"
              onClick={handleConfirm}
              disabled={!evaluation.canConfirm || isSubmitting}
              data-testid="confirm-healing-btn"
            >
              {isSubmitting ? "Healing..." : "Confirm Healing"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
