import {
  CARD_WOUND,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  formatEntityName,
  getUnit,
  hexKey,
  type UnitState,
} from "@mage-knight/shared";
import {
  MAX_REPUTATION,
  MIN_REPUTATION,
  REPUTATION_INFLUENCE_BONUS,
  SITE_HEALING_COSTS,
  X_SPACE_REPUTATION,
} from "./generated/siteRules";
import { extractSiteActions } from "./selectors/sites";
import type { ClientGameState, ClientPlayer, LegalAction, SiteType, UnitId } from "./types";

/** Reputation track influence modifier matching mk-engine's table. */
export function reputationInfluenceBonus(reputation: number): number {
  const clamped = Math.max(MIN_REPUTATION, Math.min(MAX_REPUTATION, reputation));
  return REPUTATION_INFLUENCE_BONUS[clamped] ?? 0;
}

/** Official Mage Knight healing cost per healing point by site type (Village=3, Monastery=2). */
export function getSiteHealingCost(siteType: string | null | undefined): number | null {
  if (!siteType || !Object.hasOwn(SITE_HEALING_COSTS, siteType)) return null;
  return SITE_HEALING_COSTS[siteType as SiteType] ?? null;
}

/**
 * Count the player's shield tokens on a conquered Volkare's Camp at distance <= 1,
 * matching `mk-engine` commerce.rs camp_shield_bonus.
 */
export function getConqueredVolkareCampShieldBonus(
  state: ClientGameState | null,
  player: ClientPlayer | null,
): number {
  const camp = state?.volkareCamp;
  if (!state || !player?.position || !camp?.isConquered) return 0;
  const dq = player.position.q - camp.coord.q;
  const dr = player.position.r - camp.coord.r;
  if (Math.max(Math.abs(dq), Math.abs(dr), Math.abs(dq + dr)) > 1) return 0;
  const campHex = state.map.hexes[hexKey(camp.coord)];
  if (!campHex) return 0;
  return campHex.shieldTokens.filter((id) => id === player.id).length;
}

export interface WoundedUnitHealingInfo {
  readonly instanceId: string;
  readonly unitId: UnitId;
  readonly name: string;
  readonly level: number;
  readonly woundCount: number;
  readonly isPoisoned: boolean;
  readonly state: UnitState;
}

export interface HealingBudgetSummary {
  readonly mode: "site" | "pool";
  readonly siteName: string | null;
  readonly healCost: number | null;
  readonly effectiveInfluence: number;
  readonly reputationBonusPending: number;
  readonly buyableHealingPoints: number;
  readonly poolHealingPoints: number;
  readonly totalAvailablePoints: number;
  readonly heroWoundsInHand: number;
  readonly canHealHero: boolean;
  readonly woundedUnits: readonly WoundedUnitHealingInfo[];
}

export interface HealingAllocationDraft {
  readonly heroWounds: number;
  readonly unitHeals: Readonly<Record<string, number>>;
}

export interface HealingAllocationEvaluation {
  readonly heroPoints: number;
  readonly unitPoints: number;
  readonly allocatedPoints: number;
  readonly remainingPoints: number;
  readonly poolPointsUsed: number;
  readonly boughtPoints: number;
  readonly influenceCost: number;
  readonly isValid: boolean;
  readonly canConfirm: boolean;
}

export function formatUnitDisplayName(unitId: string): string {
  return getUnit(unitId)?.name ?? formatEntityName(unitId);
}

/** Compute healing budget and targets for the Healing Allocation UI. */
export function computeHealingBudget(
  player: ClientPlayer,
  siteType: string | null | undefined,
  legalActions: readonly LegalAction[],
  siteIsBurned = false,
  campShieldBonus = 0,
): HealingBudgetSummary {
  const siteInfo = extractSiteActions([...legalActions]);
  const healCost = getSiteHealingCost(siteType);
  const hasLegalSiteHeal = siteInfo.canHealAtSite;
  const isSiteMode =
    !siteIsBurned &&
    healCost !== null &&
    !player.isResting &&
    !player.siteInteractionBlockedByReputation &&
    (hasLegalSiteHeal || (player.isInteracting && player.reputation !== X_SPACE_REPUTATION));
  const poolHealingPoints = Math.max(0, player.healingPoints);
  const heroWoundsInHand = player.hand.filter((card) => card === CARD_WOUND).length;

  const woundedUnits: WoundedUnitHealingInfo[] = [];
  for (const unit of player.units) {
    if (!unit.wounded || unit.woundCount <= 0) continue;
    woundedUnits.push({
      instanceId: unit.instanceId,
      unitId: unit.unitId,
      name: formatUnitDisplayName(unit.unitId),
      level: unit.level,
      woundCount: unit.woundCount,
      isPoisoned: unit.woundCount >= 2,
      state: unit.state,
    });
  }

  // Derive the minimum buyable healing points proven by the authoritative engine's legalActions:
  // - InteractSite { healing } guarantees at least `healing` buyable HP.
  // - HealUnitAtSite { unit_instance_id } guarantees at least `max(0, unit.level - poolHealingPoints)` buyable HP.
  let minBuyableFromActions = 0;
  if (isSiteMode && hasLegalSiteHeal) {
    for (const opt of siteInfo.healOptions) {
      if (opt.healing > minBuyableFromActions) {
        minBuyableFromActions = opt.healing;
      }
    }
    const woundedUnitsById = new Map(woundedUnits.map((u) => [u.instanceId, u]));
    for (const unitAction of siteInfo.healUnitSiteActions) {
      const unit = woundedUnitsById.get(unitAction.unitInstanceId);
      if (!unit) continue;
      const neededBoughtHp = Math.max(0, unit.level - poolHealingPoints);
      if (neededBoughtHp > minBuyableFromActions) {
        minBuyableFromActions = neededBoughtHp;
      }
    }
  }

  // At X-space (-7), the engine only emits site-healing actions when RuleOverride::IgnoreReputation
  // is active (effective reputation = 0), so no negative reputation penalty applies.
  const ignoreReputationInferred =
    isSiteMode && hasLegalSiteHeal && player.reputation === X_SPACE_REPUTATION;
  const rawRepPending =
    isSiteMode && !player.reputationBonusAppliedThisTurn && !ignoreReputationInferred
      ? reputationInfluenceBonus(player.reputation)
      : 0;
  const pendingCampBonus =
    isSiteMode && !player.reputationBonusAppliedThisTurn ? Math.max(0, campShieldBonus) : 0;

  const estimatedEffectiveInfluence = isSiteMode
    ? Math.max(0, player.influencePoints + rawRepPending + pendingCampBonus)
    : 0;
  const minInfluenceFromActions =
    isSiteMode && healCost !== null ? minBuyableFromActions * healCost : 0;

  // When legalActions prove more influence than raw reputation implies (e.g. IgnoreReputation
  // suppressing a negative reputation penalty or an unpassed camp shield bonus), trust the
  // authoritative legalActions floor.
  const effectiveInfluence = isSiteMode
    ? Math.max(estimatedEffectiveInfluence, minInfluenceFromActions)
    : 0;
  const repPending =
    rawRepPending < 0 && minInfluenceFromActions > estimatedEffectiveInfluence
      ? 0
      : rawRepPending;
  const buyableHealingPoints =
    isSiteMode && healCost !== null
      ? Math.max(Math.floor(effectiveInfluence / healCost), minBuyableFromActions)
      : 0;
  const totalAvailablePoints = buyableHealingPoints + poolHealingPoints;

  const siteName =
    siteType === RECRUIT_SITE_VILLAGE
      ? "Village"
      : siteType === RECRUIT_SITE_MONASTERY
        ? "Monastery"
        : null;

  return {
    mode: isSiteMode ? "site" : "pool",
    siteName: isSiteMode ? siteName : null,
    healCost: isSiteMode ? healCost : null,
    effectiveInfluence,
    reputationBonusPending: repPending,
    buyableHealingPoints,
    poolHealingPoints,
    totalAvailablePoints,
    heroWoundsInHand,
    canHealHero: heroWoundsInHand > 0 && totalAvailablePoints > 0,
    woundedUnits,
  };
}

/** Validate a draft allocation against available healing points and influence. */
export function evaluateHealingAllocation(
  budget: HealingBudgetSummary,
  draft: HealingAllocationDraft,
): HealingAllocationEvaluation {
  let valid = true;

  const heroWounds = draft.heroWounds;
  if (
    !Number.isInteger(heroWounds) ||
    heroWounds < 0 ||
    heroWounds > budget.heroWoundsInHand ||
    (heroWounds > 0 && !budget.canHealHero)
  ) {
    valid = false;
  }

  const unitsById = new Map(budget.woundedUnits.map((u) => [u.instanceId, u]));
  let unitPoints = 0;
  for (const [instanceId, count] of Object.entries(draft.unitHeals)) {
    if (count === 0) continue;
    const unit = unitsById.get(instanceId);
    if (!unit || !Number.isInteger(count) || count < 0 || count > unit.woundCount) {
      valid = false;
      continue;
    }
    unitPoints += count * unit.level;
  }

  const heroPoints = Math.max(0, heroWounds);
  const allocatedPoints = heroPoints + unitPoints;

  // Pool healing points are free and may cover either hero Wounds or wounded Units
  // before Influence is spent at a healing site.
  const poolPointsUsed = Math.min(budget.poolHealingPoints, allocatedPoints);
  const boughtPoints = allocatedPoints - poolPointsUsed;
  const influenceCost = budget.healCost !== null ? boughtPoints * budget.healCost : 0;

  if (budget.mode === "pool" && boughtPoints > 0) {
    valid = false;
  }
  if (boughtPoints > budget.buyableHealingPoints) {
    valid = false;
  }
  if (allocatedPoints > budget.totalAvailablePoints) {
    valid = false;
  }

  const remainingPoints = Math.max(0, budget.totalAvailablePoints - allocatedPoints);

  return {
    heroPoints,
    unitPoints,
    allocatedPoints,
    remainingPoints,
    poolPointsUsed,
    boughtPoints,
    influenceCost,
    isValid: valid,
    canConfirm: valid && allocatedPoints > 0,
  };
}

export interface NextHealingStep {
  readonly action: LegalAction;
  readonly remainingDraft: HealingAllocationDraft;
}

/**
 * Pick the next executable LegalAction to fulfill a confirmed HealingAllocationDraft.
 *
 * Executes unit heals first so pool healing points combine with site influence cleanly;
 * for hero wounds, prefers free SpendHealingOnHero before paid InteractSite.
 */
export function pickNextHealingAction(
  draft: HealingAllocationDraft,
  legalActions: readonly LegalAction[],
): NextHealingStep | null {
  // 1. Unit heals first (prefer SpendHealingOnUnit if pool covers level, else HealUnitAtSite)
  for (const [instanceId, count] of Object.entries(draft.unitHeals)) {
    if (count <= 0) continue;

    const poolAction = legalActions.find(
      (a) =>
        typeof a !== "string" &&
        "SpendHealingOnUnit" in a &&
        a.SpendHealingOnUnit.unit_instance_id === instanceId,
    );
    const siteAction = legalActions.find(
      (a) =>
        typeof a !== "string" &&
        "HealUnitAtSite" in a &&
        a.HealUnitAtSite.unit_instance_id === instanceId,
    );
    const chosen = poolAction ?? siteAction;
    if (!chosen) continue;

    const nextUnitHeals: Record<string, number> = { ...draft.unitHeals };
    if (count - 1 <= 0) {
      delete nextUnitHeals[instanceId];
    } else {
      nextUnitHeals[instanceId] = count - 1;
    }

    return {
      action: chosen,
      remainingDraft: {
        heroWounds: draft.heroWounds,
        unitHeals: nextUnitHeals,
      },
    };
  }

  // 2. Hero wounds (prefer free SpendHealingOnHero before paid InteractSite)
  if (draft.heroWounds > 0) {
    const poolHeroAction = legalActions.find((a) => a === "SpendHealingOnHero");
    if (poolHeroAction) {
      return {
        action: poolHeroAction,
        remainingDraft: {
          heroWounds: draft.heroWounds - 1,
          unitHeals: { ...draft.unitHeals },
        },
      };
    }

    const exact = legalActions.find(
      (a) =>
        typeof a !== "string" &&
        "InteractSite" in a &&
        a.InteractSite.healing === draft.heroWounds,
    );
    if (exact) {
      return {
        action: exact,
        remainingDraft: {
          heroWounds: 0,
          unitHeals: { ...draft.unitHeals },
        },
      };
    }

    // Fallback: largest InteractSite <= draft.heroWounds
    let best: { healing: number; action: LegalAction } | null = null;
    for (const a of legalActions) {
      if (typeof a === "string" || !("InteractSite" in a)) continue;
      const healing = a.InteractSite.healing;
      if (healing <= draft.heroWounds && (!best || healing > best.healing)) {
        best = { healing, action: a };
      }
    }
    if (best) {
      return {
        action: best.action,
        remainingDraft: {
          heroWounds: draft.heroWounds - best.healing,
          unitHeals: { ...draft.unitHeals },
        },
      };
    }
  }

  return null;
}
