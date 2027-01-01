/**
 * useCombatActions — derives all combat UI state from legalActions[].
 *
 * Follows the same pattern as extractTurnOptions() in TurnActions.tsx,
 * but covers every combat phase: block, attack (subset select → confirm),
 * and damage assignment.
 */

import { useMemo } from "react";
import {
  ACTION_RESOLVE_ATTACK,
  ACTION_SUBSET_CONFIRM,
  PENDING_KIND_ATTACK_TARGETS,
} from "../rust/types";
import { useGame } from "./useGame";
import { useMyPlayer } from "./useMyPlayer";
import {
  extractBlockActions,
  extractCumbersomeActions,
  extractBannerFearActions,
  extractSubsetSelectOptions,
  extractDamageToHeroOptions,
  extractDamageToUnitOptions,
  extractConvertMoveToAttack,
  extractConvertInfluenceToBlock,
  extractBlockBoosts,
  extractThugsDamagePayment,
  extractTurnOptions,
  findAction,
  hasAction,
  type BlockActionOption,
  type CumbersomeActionOption,
  type BannerFearActionOption,
  type SubsetSelectOption,
  type DamageToHeroOption,
  type DamageToUnitOption,
  type ConvertMoveToAttackOption,
  type ConvertInfluenceToBlockOption,
  type BlockBoostOption,
  type ThugsDamagePaymentOption,
} from "../rust/legalActionUtils";
import type { LegalAction } from "../rust/types";

export interface CombatActions {
  canEndPhase: boolean;
  endPhaseAction: LegalAction | undefined;
  canUndo: boolean;
  undoAction: LegalAction | undefined;

  // Block phase
  blockActions: BlockActionOption[];
  cumbersomeActions: CumbersomeActionOption[];
  bannerFearActions: BannerFearActionOption[];
  convertInfluenceToBlock: ConvertInfluenceToBlockOption[];
  blockBoosts: BlockBoostOption[];
  payHeroesAssaultAction: LegalAction | undefined;

  // Attack phase
  convertMoveToAttack: ConvertMoveToAttackOption[];

  // Attack phase — target selection (SubsetSelect/SubsetConfirm)
  isSelectingTargets: boolean;
  subsetSelectOptions: SubsetSelectOption[];
  subsetConfirmAction: LegalAction | undefined;

  // Attack phase — resolve declared attack
  resolveAttackAction: LegalAction | undefined;

  // Attack phase — declared attack info
  hasDeclaredAttack: boolean;
  declaredAttackTargets: readonly string[];
  declaredAttackType: string | null;
  declaredAttackArmorNeeded: number;

  // Damage phase
  damageToHeroOptions: DamageToHeroOption[];
  damageToUnitOptions: DamageToUnitOption[];
  thugsDamagePayment: ThugsDamagePaymentOption[];
}

export function useCombatActions(): CombatActions {
  const { legalActions, state } = useGame();
  const myPlayer = useMyPlayer();
  const pendingKind = myPlayer?.pending?.kind ?? null;

  return useMemo(() => {
    const turnOpts = extractTurnOptions(legalActions);

    const subsetSelectOptions = extractSubsetSelectOptions(legalActions);
    const subsetConfirmAction = findAction(legalActions, ACTION_SUBSET_CONFIRM);
    const isTargetSubset = pendingKind === null || pendingKind === PENDING_KIND_ATTACK_TARGETS;

    const combat = state?.combat;
    const declaredTargets = combat?.declaredAttackTargets ?? null;
    const hasDeclaredAttack = declaredTargets != null && declaredTargets.length > 0;

    return {
      canEndPhase: turnOpts.canEndCombatPhase,
      endPhaseAction: turnOpts.endCombatPhaseAction,
      canUndo: turnOpts.canUndo,
      undoAction: turnOpts.undoAction,

      blockActions: extractBlockActions(legalActions),
      cumbersomeActions: extractCumbersomeActions(legalActions),
      bannerFearActions: extractBannerFearActions(legalActions),
      convertInfluenceToBlock: extractConvertInfluenceToBlock(legalActions),
      blockBoosts: extractBlockBoosts(legalActions),
      payHeroesAssaultAction: findAction(legalActions, "PayHeroesAssaultInfluence"),

      convertMoveToAttack: extractConvertMoveToAttack(legalActions),

      isSelectingTargets: isTargetSubset && (subsetSelectOptions.length > 0 || hasAction(legalActions, ACTION_SUBSET_CONFIRM)),
      subsetSelectOptions,
      subsetConfirmAction,

      resolveAttackAction: findAction(legalActions, ACTION_RESOLVE_ATTACK),

      hasDeclaredAttack,
      declaredAttackTargets: declaredTargets ?? [],
      declaredAttackType: combat?.declaredAttackType ?? null,
      declaredAttackArmorNeeded: combat?.declaredAttackArmorNeeded ?? 0,

      damageToHeroOptions: extractDamageToHeroOptions(legalActions),
      damageToUnitOptions: extractDamageToUnitOptions(legalActions),
      thugsDamagePayment: extractThugsDamagePayment(legalActions),
    };
  }, [legalActions, state?.combat, pendingKind]);
}
