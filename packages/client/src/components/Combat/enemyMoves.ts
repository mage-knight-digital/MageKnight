/**
 * What the player can do to each enemy right now, read from the legal actions.
 */

import { COMBAT_PHASE_RANGED_SIEGE, ENEMIES } from "@mage-knight/shared";
import type { CombatActions } from "../../hooks/useCombatActions";
import { getEnemyDamageAssignment } from "../../rust/legalActionUtils";
import type {
  ClientCombatAccumulator,
  ClientCombatEnemy,
  ClientCombatState,
  ClientEnemyAttackDamage,
  LegalAction,
} from "../../rust/types";
import { formatDamageAmount, getEnemyAttacks } from "../../utils/enemyAttacks";
import {
  getAttackMovePreview,
  getAttackMoveProgress,
  getBlockMovePreview,
  type EnemyMovePreview,
} from "./combatMathPreview";

export interface EnemyMove {
  readonly id: string;
  readonly label: string;
  /** Missing on the move that first asks who takes the damage. */
  readonly action?: LegalAction;
  /** Allowed, but nothing you hold out yet would come of it. */
  readonly isQuiet?: boolean;
  /** Live threshold preview derived from the current combat accumulator. */
  readonly preview?: EnemyMovePreview;
  /** 0..1 progress fill ratio for partial attack CTA progress slivers. */
  readonly progress?: number;
}

/** Enemies that summoned others leave the client's list but keep their place in the engine's. */
export const STARTING_ENEMY_PREFIX = "enemy_";

/**
 * Find the enemy a damage action is about. Uses the engine's canonical
 * `pendingDamageEnemyId` when provided. Otherwise falls back to matching a
 * starting enemy or a single unambiguous unblocked summon; returns `undefined`
 * when multiple unblocked summons make the source ambiguous.
 */
export function findEnemyDealingDamage(
  enemies: readonly ClientCombatEnemy[],
  engineIndex: number,
  pendingDamageEnemyId?: string,
): ClientCombatEnemy | undefined {
  if (pendingDamageEnemyId !== undefined) {
    return enemies.find((enemy) => enemy.instanceId === pendingDamageEnemyId);
  }
  if (enemies.some((enemy) => enemy.engineIndex !== undefined)) {
    return enemies.find((enemy) => enemy.engineIndex === engineIndex);
  }
  const starting = enemies.find((enemy) => enemy.instanceId === `${STARTING_ENEMY_PREFIX}${engineIndex}`);
  if (starting) return starting;
  const canHit = enemies.filter((enemy) => !enemy.isDefeated && !enemy.isBlocked);
  const summons = canHit.filter((enemy) => !enemy.instanceId.startsWith(STARTING_ENEMY_PREFIX));
  if (summons.length === 1) return summons[0];
  if (summons.length > 1) return undefined;
  return canHit.length === 1 ? canHit[0] : undefined;
}

/**
 * The enemies an attack can be aimed at, in the exact order the engine numbers
 * them. The engine already scopes `eligibleAttackTargets` via `player_faces_enemy`
 * (including summoned enemies) during cooperative combat. None while the player
 * is picking something else, such as dice.
 */
export function getAttackTargets(combat: ClientCombatState): readonly (ClientCombatEnemy | undefined)[] {
  return (combat.eligibleAttackTargets ?? []).map((instanceId) =>
    combat.enemies.find((enemy) => enemy.instanceId === instanceId),
  );
}

function nameAttack(verb: string, attackIndex: number, attackCount: number): string {
  return attackCount > 1 ? `${verb} attack ${attackIndex + 1}` : verb;
}

export function getEnemyMoves(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  actions: CombatActions,
  hasAttack = true,
  accumulator?: ClientCombatAccumulator,
  selectedTargets?: readonly number[],
): readonly EnemyMove[] {
  if (enemy.isDefeated) return [];

  const attackCount = getEnemyAttacks(ENEMIES[enemy.enemyId as keyof typeof ENEMIES] ?? enemy).length;
  const isThisEnemy = (option: { enemyInstanceId: string }) => option.enemyInstanceId === enemy.instanceId;
  const moves: EnemyMove[] = [];

  for (const { attackIndex, action } of actions.blockActions.filter(isThisEnemy)) {
    const preview = getBlockMovePreview(enemy, attackIndex, accumulator);
    moves.push({
      id: `block-${attackIndex}`,
      label: nameAttack("Block", attackIndex, attackCount),
      action,
      preview,
    });
  }
  for (const { action } of actions.cumbersomeActions.filter(isThisEnemy)) {
    moves.push({ id: "cumbersome", label: "Spend 1 Move to weaken it", action });
  }
  for (const { attackIndex, unitInstanceId, action } of actions.bannerFearActions.filter(isThisEnemy)) {
    moves.push({
      id: `fear-${unitInstanceId}-${attackIndex}`,
      label: nameAttack("Scare off with the banner", attackIndex, attackCount),
      action,
    });
  }

  const damage = getEnemyDamage(enemy, combat, actions);
  if (damage) {
    moves.push({ id: "damage", label: nameDamageMove(getAttackDamage(enemy, damage.attackIndex)) });
  }

  const attackTargets = getAttackTargets(combat);
  const targetIndex = attackTargets.indexOf(enemy);
  const target = actions.subsetSelectOptions.find((option) => option.index === targetIndex);
  if (target) {
    const preview = getAttackMovePreview(enemy, combat, accumulator, selectedTargets, attackTargets);
    const progress = getAttackMoveProgress(enemy, combat, accumulator, selectedTargets, attackTargets);
    const isTargeted =
      actions.declaredAttackTargets.includes(enemy.instanceId) ||
      (selectedTargets?.includes(targetIndex) ?? false);
    // Reserve bright gold strictly for attacks that can defeat a target now (or active selections).
    // When accumulator is known (live play), zero/short attacks render in quiet slate with their math readout.
    const isQuiet = accumulator
      ? !isTargeted && preview?.tone !== "pass"
      : combat.phase === COMBAT_PHASE_RANGED_SIEGE && !hasAttack;
    moves.push({ id: "target", label: "Attack this enemy", action: target.action, isQuiet, preview, progress });
  }

  return moves;
}

/** The engine's incoming and remaining damage for one attack, absent outside AssignDamage or in old replays. */
export function getAttackDamage(
  enemy: ClientCombatEnemy | undefined,
  attackIndex: number,
): ClientEnemyAttackDamage | undefined {
  return enemy?.attacksDamageRemaining?.[attackIndex];
}

/** "Take 8 damage", or "Take 5 of 8 damage" once units have absorbed some of it. */
export function nameDamageMove(attackDamage: ClientEnemyAttackDamage | undefined): string {
  return attackDamage ? `Take ${formatDamageAmount(attackDamage)}` : "Take the damage";
}

function getOfferedDamageEnemyIndices(actions: CombatActions): number[] {
  const indices: number[] = [];
  for (const option of actions.damageToHeroOptions) {
    if (!indices.includes(option.enemyIndex)) indices.push(option.enemyIndex);
  }
  for (const option of actions.damageToUnitOptions) {
    if (!indices.includes(option.enemyIndex)) indices.push(option.enemyIndex);
  }
  indices.sort((a, b) => a - b);
  return indices;
}

function resolveEnemyForDamageIndex(
  combat: ClientCombatState,
  engineIndex: number,
  usePendingDamageEnemyId: boolean,
): ClientCombatEnemy | undefined {
  return findEnemyDealingDamage(
    combat.enemies,
    engineIndex,
    usePendingDamageEnemyId ? combat.pendingDamageEnemyId : undefined,
  );
}

/**
 * The damage this enemy is dealing now, with who may take it. With `expectedAttackIndex`, only
 * while that attack is still the one awaiting assignment.
 */
export function getEnemyDamage(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  actions: CombatActions,
  expectedAttackIndex?: number,
) {
  const offeredIndices = getOfferedDamageEnemyIndices(actions);
  const usePendingDamageEnemyId = offeredIndices.length === 1;
  const engineIndex = offeredIndices.find(
    (index) => resolveEnemyForDamageIndex(combat, index, usePendingDamageEnemyId) === enemy,
  );
  if (engineIndex === undefined) {
    return null;
  }
  return getEnemyDamageAssignment(
    engineIndex,
    actions.damageToHeroOptions,
    actions.damageToUnitOptions,
    expectedAttackIndex,
  );
}

/** Pending damage when no offered attack could be tied to a visible enemy card. */
export function getUnmatchedDamage(combat: ClientCombatState, actions: CombatActions) {
  const offeredIndices = getOfferedDamageEnemyIndices(actions);
  if (offeredIndices.length === 0) return null;
  const usePendingDamageEnemyId = offeredIndices.length === 1;
  if (
    offeredIndices.some(
      (index) => resolveEnemyForDamageIndex(combat, index, usePendingDamageEnemyId) !== undefined,
    )
  ) {
    return null;
  }
  return getEnemyDamageAssignment(
    offeredIndices[0]!,
    actions.damageToHeroOptions,
    actions.damageToUnitOptions,
  );
}
