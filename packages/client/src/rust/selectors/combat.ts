import type { LegalAction } from "../types";

export interface UnitActivation {
  abilityIndex: number;
  action: LegalAction;
}

export function extractUnitActions(actions: LegalAction[]): Map<string, UnitActivation[]> {
  const map = new Map<string, UnitActivation[]>();
  for (const action of actions) {
    if (typeof action === "string" || !("ActivateUnit" in action)) continue;
    const { unit_instance_id: unitId, ability_index: abilityIndex } = action.ActivateUnit;
    let list = map.get(unitId);
    if (!list) {
      list = [];
      map.set(unitId, list);
    }
    list.push({ abilityIndex, action });
  }
  return map;
}

export interface BlockActionOption {
  enemyInstanceId: string;
  attackIndex: number;
  action: LegalAction;
}

export function extractBlockActions(actions: LegalAction[]): BlockActionOption[] {
  const result: BlockActionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "DeclareBlock" in action) {
      result.push({
        enemyInstanceId: action.DeclareBlock.enemy_instance_id,
        attackIndex: action.DeclareBlock.attack_index,
        action,
      });
    }
  }
  return result;
}

export interface CumbersomeActionOption {
  enemyInstanceId: string;
  action: LegalAction;
}

export function extractCumbersomeActions(actions: LegalAction[]): CumbersomeActionOption[] {
  const result: CumbersomeActionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "SpendMoveOnCumbersome" in action) {
      result.push({
        enemyInstanceId: action.SpendMoveOnCumbersome.enemy_instance_id,
        action,
      });
    }
  }
  return result;
}

export interface BannerFearActionOption {
  unitInstanceId: string;
  enemyInstanceId: string;
  attackIndex: number;
  action: LegalAction;
}

export function extractBannerFearActions(actions: LegalAction[]): BannerFearActionOption[] {
  const result: BannerFearActionOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "UseBannerFear" in action) {
      result.push({
        unitInstanceId: action.UseBannerFear.unit_instance_id,
        enemyInstanceId: action.UseBannerFear.enemy_instance_id,
        attackIndex: action.UseBannerFear.attack_index,
        action,
      });
    }
  }
  return result;
}

export interface DamageToHeroOption {
  enemyIndex: number;
  attackIndex: number;
  action: LegalAction;
}

export function extractDamageToHeroOptions(actions: LegalAction[]): DamageToHeroOption[] {
  const result: DamageToHeroOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "AssignDamageToHero" in action) {
      result.push({
        enemyIndex: action.AssignDamageToHero.enemy_index,
        attackIndex: action.AssignDamageToHero.attack_index,
        action,
      });
    }
  }
  return result;
}

export interface DamageToUnitOption {
  enemyIndex: number;
  attackIndex: number;
  unitInstanceId: string;
  action: LegalAction;
}

export function extractDamageToUnitOptions(actions: LegalAction[]): DamageToUnitOption[] {
  const result: DamageToUnitOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "AssignDamageToUnit" in action) {
      result.push({
        enemyIndex: action.AssignDamageToUnit.enemy_index,
        attackIndex: action.AssignDamageToUnit.attack_index,
        unitInstanceId: action.AssignDamageToUnit.unit_instance_id,
        action,
      });
    }
  }
  return result;
}

export interface EnemyDamageAssignment {
  enemyIndex: number;
  attackIndex: number;
  heroAction?: LegalAction;
  unitActions: { unitInstanceId: string; action: LegalAction }[];
}

/**
 * The damage assignment the engine offers for `enemyIndex`. With `expectedAttackIndex`, returns
 * null unless that exact attack is still the one awaiting assignment.
 */
export function getEnemyDamageAssignment(
  enemyIndex: number,
  heroOptions: DamageToHeroOption[],
  unitOptions: DamageToUnitOption[],
  expectedAttackIndex?: number,
): EnemyDamageAssignment | null {
  const heroOpt = heroOptions.find((d) => d.enemyIndex === enemyIndex);
  const matchingUnits = unitOptions.filter((d) => d.enemyIndex === enemyIndex);
  const attackIndex = heroOpt?.attackIndex ?? matchingUnits[0]?.attackIndex;
  if (attackIndex === undefined) {
    return null;
  }
  if (expectedAttackIndex !== undefined && attackIndex !== expectedAttackIndex) {
    return null;
  }

  return {
    enemyIndex,
    attackIndex,
    heroAction: heroOpt?.action,
    unitActions: matchingUnits
      .filter((u) => u.attackIndex === attackIndex)
      .map((u) => ({ unitInstanceId: u.unitInstanceId, action: u.action })),
  };
}

export interface ConvertMoveToAttackOption {
  movePoints: number;
  attackType: string;
  action: LegalAction;
}

export function extractConvertMoveToAttack(actions: LegalAction[]): ConvertMoveToAttackOption[] {
  const result: ConvertMoveToAttackOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ConvertMoveToAttack" in action) {
      result.push({
        movePoints: action.ConvertMoveToAttack.move_points,
        attackType: action.ConvertMoveToAttack.attack_type,
        action,
      });
    }
  }
  return result;
}

export interface ConvertInfluenceToBlockOption {
  influencePoints: number;
  element: string | null;
  action: LegalAction;
}

export function extractConvertInfluenceToBlock(
  actions: LegalAction[],
): ConvertInfluenceToBlockOption[] {
  const result: ConvertInfluenceToBlockOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ConvertInfluenceToBlock" in action) {
      result.push({
        influencePoints: action.ConvertInfluenceToBlock.influence_points,
        element: action.ConvertInfluenceToBlock.element,
        action,
      });
    }
  }
  return result;
}

export interface BlockBoostOption {
  element: string;
  action: LegalAction;
}

export function extractBlockBoosts(actions: LegalAction[]): BlockBoostOption[] {
  const result: BlockBoostOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "ApplyBlockBoost" in action) {
      result.push({ element: action.ApplyBlockBoost.element, action });
    }
  }
  return result;
}

export interface ThugsDamagePaymentOption {
  unitInstanceId: string;
  action: LegalAction;
}

export function extractThugsDamagePayment(actions: LegalAction[]): ThugsDamagePaymentOption[] {
  const result: ThugsDamagePaymentOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "PayThugsDamageInfluence" in action) {
      result.push({
        unitInstanceId: action.PayThugsDamageInfluence.unit_instance_id,
        action,
      });
    }
  }
  return result;
}

export interface InteractiveCombatColorOption {
  color: "red" | "blue" | "green" | "white" | "gold" | "black";
  action: LegalAction;
}

export function extractInteractiveCombatColorActions(
  actions: LegalAction[],
): InteractiveCombatColorOption[] {
  const result: InteractiveCombatColorOption[] = [];
  for (const action of actions) {
    if (typeof action !== "string" && "SelectInteractiveCombatColor" in action) {
      result.push({
        color: action.SelectInteractiveCombatColor.color,
        action,
      });
    }
  }
  return result;
}
