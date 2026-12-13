/**
 * HealingAllocationOverlay - share healing out between your own Wounds and your wounded Units.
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
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  computeHealingBudget,
  evaluateHealingAllocation,
  pickNextHealingAction,
  type HealingAllocationDraft,
} from "../../rust/legalActionUtils";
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

interface HealRowProps {
  readonly name: string;
  readonly detail: string;
  readonly count: number;
  readonly countTestId: string;
  readonly canAdd: boolean;
  readonly canRemove: boolean;
  readonly onAdjust: (delta: number) => void;
}

function HealRow({ name, detail, count, countTestId, canAdd, canRemove, onAdjust }: HealRowProps) {
  return (
    <li className={`healing__row ${count > 0 ? "healing__row--picked" : ""}`}>
      <span className="healing__name">
        {name}
        <small>{detail}</small>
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
    return computeHealingBudget(player, currentSiteType, legalActions);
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

  const isAtSite = budget.mode === "site" && budget.healCost !== null;
  const title = isAtSite && budget.siteName ? `Healing at the ${budget.siteName}` : "Share out your healing";
  const price = (points: number) =>
    isAtSite && budget.healCost !== null
      ? `${points * budget.healCost} Influence for each Wound`
      : `${points} healing for each Wound`;
  const hasAnyTargets = budget.heroWoundsInHand > 0 || budget.woundedUnits.length > 0;

  return (
    <TableQuestion>
      <div className="healing" role="dialog" aria-modal="true" aria-label={title}>
        <h2 className="healing__title">{title}</h2>
        <p className="healing__budget">
          {isAtSite
            ? `You have ${Math.max(0, budget.effectiveInfluence - evaluation.influenceCost)} Influence left to spend.`
            : `You have ${evaluation.remainingPoints} healing left to give.`}
          {isAtSite && budget.poolHealingPoints > 0 && ` ${budget.poolHealingPoints} healing from your cards covers unit wounds first.`}
          {isAtSite && budget.reputationBonusPending !== 0 && " Your Reputation is already counted."}
        </p>

        {!hasAnyTargets && <p className="healing__budget">Nobody is wounded.</p>}
        <ul className="healing__rows">
          {budget.heroWoundsInHand > 0 && (
            <HealRow
              name={`${countWounds(budget.heroWoundsInHand)} in your hand`}
              detail={budget.canHealHero ? price(1) : "Only healing bought at a site can remove these here"}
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
                detail={[
                  readiness,
                  unit.isPoisoned ? "Poisoned (2 Wounds)" : null,
                  price(unit.level),
                ].filter(Boolean).join(" · ")}
                count={allocated}
                countTestId={`unit-heal-count-${unit.instanceId}`}
                canAdd={canAdd}
                canRemove={allocated > 0 && !isSubmitting}
                onAdjust={(delta) => handleAdjustUnit(unit.instanceId, delta)}
              />
            );
          })}
        </ul>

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
