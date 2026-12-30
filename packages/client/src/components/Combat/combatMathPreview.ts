/**
 * Canonical client-side attack & block threshold preview derived strictly from
 * ClientCombatState and ClientPlayer.combatAccumulator, mirroring mk-engine's
 * `combat_resolution.rs` (`efficient + Math.floor(inefficient / 2)`).
 */

import {
  ABILITY_BRUTAL,
  ABILITY_DEFEND,
  ABILITY_FORTIFIED,
  ABILITY_SWIFT,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  type Element,
  type ResistanceType,
} from "@mage-knight/shared";
import type {
  ClientCombatAccumulator,
  ClientCombatEnemy,
  ClientCombatState,
  ElementalValues,
} from "../../rust/types";
import { getEnemyAttacks } from "../../utils/enemyAttacks";

export type EnemyMovePreviewTone = "pass" | "warn" | "muted";

/** Canonical Ranged & Siege status labels shared by live status readouts and War-Chit deduplication. */
export const STATUS_LABEL_NO_RANGED_SIEGE = "No Ranged/Siege";
export const STATUS_LABEL_NEEDS_SIEGE = "Needs Siege";

export interface EnemyMovePreview {
  /** Full readout displayed on button hover or keyboard focus. */
  readonly label: string;
  /** Compact chip displayed inline on the resting move button when points are accumulated. */
  readonly shortBadge: string;
  readonly tone: EnemyMovePreviewTone;
}

export interface EnemyStatusReadout {
  /** Compact live progress line rendered directly under the enemy card when no move button owns the readout. */
  readonly label: string;
  /** 0..1 progress fill ratio for the subtle inline meter bar. */
  readonly progress: number;
  readonly tone: EnemyMovePreviewTone;
}

export interface IncomingDamageSummary {
  readonly totalDamage: number;
  readonly attackCount: number;
}

export interface TargetedGroupReadout {
  readonly label: string;
  readonly progress: number;
  readonly tone: EnemyMovePreviewTone;
  readonly targetCount: number;
  readonly effective: number;
  readonly armorNeeded: number;
  readonly isLethal: boolean;
}

/**
 * Remaining unassigned incoming damage amounts for one enemy during Assign Damage.
 * Returns an empty array for defeated, blocked, or already-assigned enemies.
 */
export function getRemainingIncomingAttacks(enemy: ClientCombatEnemy): readonly number[] {
  if (enemy.isDefeated || enemy.isBlocked) return [];
  if (enemy.attacksDamageRemaining && enemy.attacksDamageRemaining.length > 0) {
    return enemy.attacksDamageRemaining
      .map((attack) => attack.remainingDamage)
      .filter((damage) => damage > 0);
  }
  const brutalMultiplier = enemy.abilities.includes(ABILITY_BRUTAL) ? 2 : 1;
  return getEnemyAttacks(enemy)
    .map((attack) => attack.damage * brutalMultiplier)
    .filter((damage) => damage > 0);
}

/** Total unassigned incoming damage across all living unblocked enemies in combat. */
export function computeTotalIncomingDamage(combat: ClientCombatState): IncomingDamageSummary {
  let totalDamage = 0;
  let attackCount = 0;
  for (const enemy of combat.enemies) {
    const remaining = getRemainingIncomingAttacks(enemy);
    for (const dmg of remaining) {
      totalDamage += dmg;
      attackCount += 1;
    }
  }
  return { totalDamage, attackCount };
}

function addElements(...parts: readonly ElementalValues[]): ElementalValues {
  return {
    physical: parts.reduce((sum, p) => sum + p.physical, 0),
    fire: parts.reduce((sum, p) => sum + p.fire, 0),
    ice: parts.reduce((sum, p) => sum + p.ice, 0),
    coldFire: parts.reduce((sum, p) => sum + p.coldFire, 0),
  };
}

function unionResistances(enemies: readonly ClientCombatEnemy[]): readonly ResistanceType[] {
  const seen = new Set<ResistanceType>();
  for (const enemy of enemies) {
    const res = enemy.effectiveResistances ?? enemy.resistances;
    for (const r of res) seen.add(r);
  }
  return [...seen];
}

function isBlockElementEfficient(blockElement: Element, attackElement: Element): boolean {
  switch (attackElement) {
    case ELEMENT_PHYSICAL:
      return true;
    case ELEMENT_FIRE:
      return blockElement === ELEMENT_ICE || blockElement === ELEMENT_COLD_FIRE;
    case ELEMENT_ICE:
      return blockElement === ELEMENT_FIRE || blockElement === ELEMENT_COLD_FIRE;
    case ELEMENT_COLD_FIRE:
      return blockElement === ELEMENT_COLD_FIRE;
  }
}

export function calculateEffectiveAttackPower(
  elements: ElementalValues,
  resistances: readonly ResistanceType[],
): { readonly effective: number; readonly wasHalved: boolean } {
  const hasPhys = resistances.includes(RESIST_PHYSICAL);
  const hasFire = resistances.includes(RESIST_FIRE);
  const hasIce = resistances.includes(RESIST_ICE);
  const hasColdFire = hasFire && hasIce;

  let efficient = 0;
  let inefficient = 0;
  const pairs: readonly (readonly [number, boolean])[] = [
    [elements.physical, hasPhys],
    [elements.fire, hasFire],
    [elements.ice, hasIce],
    [elements.coldFire, hasColdFire],
  ];
  for (const [value, resisted] of pairs) {
    if (resisted) inefficient += value;
    else efficient += value;
  }
  return {
    effective: efficient + Math.floor(inefficient / 2),
    wasHalved: inefficient > 0,
  };
}

export function calculateEffectiveBlockPower(
  blockElements: ElementalValues,
  attackElement: Element,
): { readonly effective: number; readonly wasHalved: boolean } {
  let efficient = 0;
  let inefficient = 0;
  const pairs: readonly (readonly [Element, number])[] = [
    [ELEMENT_PHYSICAL, blockElements.physical],
    [ELEMENT_FIRE, blockElements.fire],
    [ELEMENT_ICE, blockElements.ice],
    [ELEMENT_COLD_FIRE, blockElements.coldFire],
  ];
  for (const [element, value] of pairs) {
    if (isBlockElementEfficient(element, attackElement)) efficient += value;
    else inefficient += value;
  }
  return {
    effective: efficient + Math.floor(inefficient / 2),
    wasHalved: inefficient > 0,
  };
}

interface AttackGroupMath {
  readonly isRangedPhase: boolean;
  readonly isFortified: boolean;
  readonly targetCount: number;
  readonly baseArmorNeeded: number;
  readonly hasUncountedDefend: boolean;
  readonly effective: number;
  readonly wasHalved: boolean;
  readonly rawTotal: number;
}

function computeAttackGroupMath(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  accumulator: ClientCombatAccumulator,
  selectedTargets: readonly number[] | undefined,
  attackTargets: readonly (ClientCombatEnemy | undefined)[],
): AttackGroupMath {
  const { attack } = accumulator;
  const isRangedPhase = combat.phase === COMBAT_PHASE_RANGED_SIEGE;
  const isFortified =
    enemy.abilities.includes(ABILITY_FORTIFIED) ||
    combat.isAtFortifiedSite ||
    combat.isWallFortified;

  const usableElements = isRangedPhase
    ? isFortified
      ? attack.siegeElements
      : addElements(attack.rangedElements, attack.siegeElements)
    : addElements(attack.normalElements, attack.rangedElements, attack.siegeElements);

  const selectedEnemies = new Set<ClientCombatEnemy>();
  if (combat.declaredAttackTargets && combat.declaredAttackTargets.length > 0) {
    for (const id of combat.declaredAttackTargets) {
      const match = combat.enemies.find((e) => e.instanceId === id && !e.isDefeated);
      if (match) selectedEnemies.add(match);
    }
  } else if (selectedTargets && selectedTargets.length > 0) {
    for (const idx of selectedTargets) {
      const match = attackTargets[idx];
      if (match && !match.isDefeated) selectedEnemies.add(match);
    }
  }
  const includesThisEnemy = selectedEnemies.has(enemy);
  const group = includesThisEnemy ? [...selectedEnemies] : [...selectedEnemies, enemy];
  const groupIds = new Set(group.map((e) => e.instanceId));
  const useDeclaredArmor =
    includesThisEnemy &&
    combat.declaredAttackArmorNeeded !== null &&
    combat.declaredAttackTargets?.includes(enemy.instanceId) === true;

  const baseArmorNeeded = useDeclaredArmor
    ? (combat.declaredAttackArmorNeeded ?? enemy.effectiveArmor)
    : group.reduce((sum, e) => sum + e.effectiveArmor, 0);

  // If another living enemy has Defend and isn't already accounted for by declaredAttackArmorNeeded,
  // avoid promising "Defeats" when Defend could add armor.
  const hasUncountedDefend =
    !useDeclaredArmor &&
    combat.enemies.some(
      (other) =>
        !other.isDefeated &&
        !groupIds.has(other.instanceId) &&
        other.abilities.includes(ABILITY_DEFEND),
    );

  const resistances = unionResistances(group);
  const { effective, wasHalved } = calculateEffectiveAttackPower(usableElements, resistances);
  const rawTotal =
    usableElements.physical + usableElements.fire + usableElements.ice + usableElements.coldFire;

  return {
    isRangedPhase,
    isFortified,
    targetCount: group.length,
    baseArmorNeeded,
    hasUncountedDefend,
    effective,
    wasHalved,
    rawTotal,
  };
}

export function getAttackMovePreview(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  accumulator: ClientCombatAccumulator | undefined,
  selectedTargets: readonly number[] | undefined,
  attackTargets: readonly (ClientCombatEnemy | undefined)[],
): EnemyMovePreview | undefined {
  if (!accumulator || enemy.isDefeated) return undefined;
  if (combat.phase !== COMBAT_PHASE_RANGED_SIEGE && combat.phase !== COMBAT_PHASE_ATTACK) {
    return undefined;
  }

  const math = computeAttackGroupMath(enemy, combat, accumulator, selectedTargets, attackTargets);
  if (math.isRangedPhase && math.isFortified && accumulator.attack.siege === 0 && accumulator.attack.ranged > 0) {
    return {
      label: STATUS_LABEL_NEEDS_SIEGE,
      shortBadge: "Siege",
      tone: "warn",
    };
  }

  const { baseArmorNeeded, hasUncountedDefend, effective, wasHalved, rawTotal, targetCount } = math;

  if (rawTotal === 0) {
    return {
      label: hasUncountedDefend ? `Needs ${baseArmorNeeded}+ atk` : `Needs ${baseArmorNeeded} atk`,
      shortBadge: `0/${baseArmorNeeded}`,
      tone: "muted",
    };
  }

  if (effective >= baseArmorNeeded) {
    if (enemy.isFactionLeader && targetCount === 1 && !hasUncountedDefend && baseArmorNeeded > 0) {
      const levels = Math.floor(effective / baseArmorNeeded);
      return {
        label: `✓ Marks ${levels} Lv`,
        shortBadge: `-${levels}Lv`,
        tone: "pass",
      };
    }
    if (hasUncountedDefend) {
      return {
        label: `${effective} vs ${baseArmorNeeded}+ (Defend)`,
        shortBadge: `${effective}/${baseArmorNeeded}+`,
        tone: "muted",
      };
    }
    return {
      label: `✓ Defeats (${effective}/${baseArmorNeeded})`,
      shortBadge: "✓ Defeats",
      tone: "pass",
    };
  }

  const short = baseArmorNeeded - effective;
  const resTag = wasHalved ? " ½" : "";
  return {
    label: `${short} short (${effective}/${baseArmorNeeded}${resTag})`,
    shortBadge: `-${short}`,
    tone: "warn",
  };
}

/** 0..1 effective attack progress ratio for partial-attack CTA progress slivers. */
export function getAttackMoveProgress(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  accumulator: ClientCombatAccumulator | undefined,
  selectedTargets: readonly number[] | undefined,
  attackTargets: readonly (ClientCombatEnemy | undefined)[],
): number | undefined {
  if (!accumulator || enemy.isDefeated) return undefined;
  if (combat.phase !== COMBAT_PHASE_RANGED_SIEGE && combat.phase !== COMBAT_PHASE_ATTACK) {
    return undefined;
  }
  const math = computeAttackGroupMath(enemy, combat, accumulator, selectedTargets, attackTargets);
  if (math.isRangedPhase && math.isFortified && accumulator.attack.siege === 0) return 0;
  return math.baseArmorNeeded > 0 ? Math.min(1, math.effective / math.baseArmorNeeded) : 1;
}

/**
 * Cohesive Band 3 Combined Target Tally Plate readout for selected attack target(s)
 * in Ranged & Siege or Attack phase (supports single-target and multi-target pooled math).
 */
export function getTargetedGroupReadout(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  accumulator: ClientCombatAccumulator | undefined,
  selectedTargets: readonly number[] | undefined,
  attackTargets: readonly (ClientCombatEnemy | undefined)[],
): TargetedGroupReadout | null {
  if (enemy.isDefeated) return null;
  if (combat.phase !== COMBAT_PHASE_RANGED_SIEGE && combat.phase !== COMBAT_PHASE_ATTACK) {
    return null;
  }
  const effectiveAcc: ClientCombatAccumulator = accumulator ?? {
    attack: {
      normal: 0,
      ranged: 0,
      siege: 0,
      normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    block: 0,
    blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
  };
  const math = computeAttackGroupMath(enemy, combat, effectiveAcc, selectedTargets, attackTargets);
  const { targetCount, baseArmorNeeded, hasUncountedDefend, effective, wasHalved, rawTotal } = math;
  const progress = baseArmorNeeded > 0 ? Math.min(1, effective / baseArmorNeeded) : 1;
  const isLethal = effective >= baseArmorNeeded && !hasUncountedDefend;

  if (isLethal) {
    if (enemy.isFactionLeader && targetCount === 1 && baseArmorNeeded > 0) {
      const levels = Math.floor(effective / baseArmorNeeded);
      return {
        label: `✓ Marks ${levels} Lv`,
        progress: 1,
        tone: "pass",
        targetCount,
        effective,
        armorNeeded: baseArmorNeeded,
        isLethal: true,
      };
    }
    return {
      label: `✓ Defeats (${effective}/${baseArmorNeeded})`,
      progress: 1,
      tone: "pass",
      targetCount,
      effective,
      armorNeeded: baseArmorNeeded,
      isLethal: true,
    };
  }

  if (effective >= baseArmorNeeded && hasUncountedDefend) {
    return {
      label: `${effective}/${baseArmorNeeded}+ (Defend)`,
      progress: 1,
      tone: "muted",
      targetCount,
      effective,
      armorNeeded: baseArmorNeeded,
      isLethal: false,
    };
  }

  const targetSuffix = targetCount >= 2 ? ` · ${targetCount} targets` : "";
  if (rawTotal === 0) {
    return {
      label: `0/${baseArmorNeeded}${hasUncountedDefend ? "+" : ""}${targetSuffix}`,
      progress: 0,
      tone: "muted",
      targetCount,
      effective,
      armorNeeded: baseArmorNeeded,
      isLethal: false,
    };
  }

  const short = baseArmorNeeded - effective;
  const resTag = wasHalved ? " ½" : "";
  return {
    label: `${effective}/${baseArmorNeeded}${resTag} (-${short})${targetSuffix}`,
    progress,
    tone: "warn",
    targetCount,
    effective,
    armorNeeded: baseArmorNeeded,
    isLethal: false,
  };
}

export function getBlockMovePreview(
  enemy: ClientCombatEnemy,
  attackIndex: number,
  accumulator: ClientCombatAccumulator | undefined,
): EnemyMovePreview | undefined {
  if (!accumulator || enemy.isDefeated) return undefined;
  const attacks = getEnemyAttacks(enemy);
  const entry = attacks[attackIndex];
  if (!entry) return undefined;

  const isSwift = enemy.abilities.includes(ABILITY_SWIFT);
  const required = isSwift ? entry.damage * 2 : entry.damage;
  const { effective, wasHalved } = calculateEffectiveBlockPower(
    accumulator.blockElements,
    entry.element,
  );
  const multiTag = attacks.length > 1 ? ` · Atk ${attackIndex + 1}/${attacks.length}` : "";

  if (accumulator.block === 0) {
    return {
      label: `Needs ${required} blk${multiTag}`,
      shortBadge: `0/${required}`,
      tone: "muted",
    };
  }

  if (effective >= required) {
    return {
      label: `✓ Blocks (${effective}/${required})${multiTag}`,
      shortBadge: "✓ Blocks",
      tone: "pass",
    };
  }

  const short = required - effective;
  const halfTag = wasHalved ? " ½" : "";
  return {
    label: `${short} short (${effective}/${required}${halfTag})${multiTag}`,
    shortBadge: `-${short}`,
    tone: "warn",
  };
}

function getElementShortTag(element: Element): string {
  switch (element) {
    case ELEMENT_FIRE:
      return "Fire";
    case ELEMENT_ICE:
      return "Ice";
    case ELEMENT_COLD_FIRE:
      return "Cold Fire";
    case ELEMENT_PHYSICAL:
      return "";
  }
}

/**
 * Always-visible live math readout shown beneath an enemy card whenever no interactive
 * block/attack move button already displays its live threshold (e.g., short Block in
 * Block phase, queued incoming damage during Assign Damage, or Siege-gated enemies
 * in Ranged & Siege).
 */
export function getEnemyStatusMathReadout(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  accumulator: ClientCombatAccumulator | undefined,
  hasInteractiveMathMove: boolean,
  selectedTargets: readonly number[] | undefined,
  attackTargets: readonly (ClientCombatEnemy | undefined)[],
  activeDamageAttackIndex?: number,
): EnemyStatusReadout | null {
  if (enemy.isDefeated || hasInteractiveMathMove) return null;

  if (combat.phase === COMBAT_PHASE_ASSIGN_DAMAGE) {
    if (enemy.isBlocked) return null;
    const attacks = getEnemyAttacks(enemy);
    if (activeDamageAttackIndex !== undefined) {
      if (attacks.length > 1) {
        return {
          label: `Atk ${activeDamageAttackIndex + 1}/${attacks.length}`,
          progress: Math.min(1, (activeDamageAttackIndex + 1) / attacks.length),
          tone: "warn",
        };
      }
      return null;
    }
    const remaining = getRemainingIncomingAttacks(enemy);
    if (remaining.length === 0) return null;
    const label =
      remaining.length > 1
        ? `Queued ${remaining.join("+")} dmg`
        : `Queued ${remaining[0]} dmg`;
    return {
      label,
      progress: 1,
      tone: "warn",
    };
  }

  if (!accumulator) return null;

  if (combat.phase === COMBAT_PHASE_BLOCK) {
    if (enemy.isBlocked) return null;
    const attacks = getEnemyAttacks(enemy);
    const entry = attacks[0];
    if (!entry) return null;

    const isSwift = enemy.abilities.includes(ABILITY_SWIFT);
    const required = isSwift ? entry.damage * 2 : entry.damage;
    if (required <= 0) return null;

    const { effective, wasHalved } = calculateEffectiveBlockPower(
      accumulator.blockElements,
      entry.element,
    );
    const progress = Math.min(1, effective / required);
    const swiftTag = isSwift ? " Swift" : "";
    const elemTag = getElementShortTag(entry.element);
    const multiTag = attacks.length > 1 ? ` · Atk 1/${attacks.length}` : "";

    if (effective >= required) {
      return {
        label: `✓ Blocks (${effective}/${required})${multiTag}`,
        progress: 1,
        tone: "pass",
      };
    }

    if (accumulator.block === 0) {
      const suffix = swiftTag || (elemTag ? ` ${elemTag}` : " Blk");
      return {
        label: `0/${required}${suffix}${multiTag}`,
        progress: 0,
        tone: "muted",
      };
    }

    const short = required - effective;
    const qualifier = wasHalved
      ? elemTag
        ? ` ½ ${elemTag}`
        : " ½"
      : swiftTag;
    return {
      label: `${effective}/${required}${qualifier} (-${short})${multiTag}`,
      progress,
      tone: "warn",
    };
  }

  if (combat.phase === COMBAT_PHASE_RANGED_SIEGE) {
    const hasFortifiedAbility = enemy.abilities.includes(ABILITY_FORTIFIED);
    const hasSiteOrWallFort = combat.isAtFortifiedSite || combat.isWallFortified;
    const isDoubleFortified = hasFortifiedAbility && hasSiteOrWallFort;
    const isFortified = hasFortifiedAbility || hasSiteOrWallFort;

    if (isDoubleFortified) {
      return { label: STATUS_LABEL_NO_RANGED_SIEGE, progress: 0, tone: "muted" };
    }
    if (isFortified && accumulator.attack.siege === 0) {
      return { label: STATUS_LABEL_NEEDS_SIEGE, progress: 0, tone: "warn" };
    }
  }

  if (combat.phase === COMBAT_PHASE_RANGED_SIEGE || combat.phase === COMBAT_PHASE_ATTACK) {
    const preview = getAttackMovePreview(enemy, combat, accumulator, selectedTargets, attackTargets);
    if (!preview) return null;
    const isRangedPhase = combat.phase === COMBAT_PHASE_RANGED_SIEGE;
    const isFortified =
      enemy.abilities.includes(ABILITY_FORTIFIED) ||
      combat.isAtFortifiedSite ||
      combat.isWallFortified;
    const usable = isRangedPhase
      ? isFortified
        ? accumulator.attack.siegeElements
        : addElements(accumulator.attack.rangedElements, accumulator.attack.siegeElements)
      : addElements(
          accumulator.attack.normalElements,
          accumulator.attack.rangedElements,
          accumulator.attack.siegeElements,
        );
    const { effective } = calculateEffectiveAttackPower(
      usable,
      enemy.effectiveResistances ?? enemy.resistances,
    );
    const armor = Math.max(1, enemy.effectiveArmor);
    return {
      label: preview.tone === "muted" ? preview.shortBadge : preview.label,
      progress: Math.min(1, effective / armor),
      tone: preview.tone,
    };
  }

  return null;
}
