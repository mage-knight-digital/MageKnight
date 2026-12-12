/**
 * What the player can do to each enemy right now, read from the legal actions.
 */

import {
  ABILITY_FORTIFIED,
  ABILITY_UNFORTIFIED,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMIES,
} from "@mage-knight/shared";
import type { CombatActions } from "../../hooks/useCombatActions";
import { getEnemyDamageAssignment } from "../../rust/legalActionUtils";
import type { ClientCombatEnemy, ClientCombatState, LegalAction } from "../../rust/types";
import { getEnemyAttacks } from "../../utils/enemyAttacks";

export interface EnemyMove {
  readonly id: string;
  readonly label: string;
  /** Missing on the move that first asks who takes the damage. */
  readonly action?: LegalAction;
  /** Allowed, but nothing you hold out yet would come of it. */
  readonly isQuiet?: boolean;
}

/** Enemies that summoned others leave the client's list but keep their place in the engine's. */
const STARTING_ENEMY_PREFIX = "enemy_";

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
  const starting = enemies.find((enemy) => enemy.instanceId === `${STARTING_ENEMY_PREFIX}${engineIndex}`);
  if (starting) return starting;
  const canHit = enemies.filter((enemy) => !enemy.isDefeated && !enemy.isBlocked);
  const summons = canHit.filter((enemy) => !enemy.instanceId.startsWith(STARTING_ENEMY_PREFIX));
  if (summons.length === 1) return summons[0];
  if (summons.length > 1) return undefined;
  return canHit.length === 1 ? canHit[0] : undefined;
}

/** Siege reaches past one fortification. Two keep an enemy out of reach until the attack phase. */
function isOutOfReach(enemy: ClientCombatEnemy, combat: ClientCombatState): boolean {
  return (
    combat.phase === COMBAT_PHASE_RANGED_SIEGE &&
    combat.isAtFortifiedSite &&
    enemy.abilities.includes(ABILITY_FORTIFIED) &&
    !enemy.abilities.includes(ABILITY_UNFORTIFIED)
  );
}

/** The enemies an attack can be aimed at, in the exact order the engine numbers them. */
export function getAttackTargets(combat: ClientCombatState): readonly (ClientCombatEnemy | undefined)[] {
  if (combat.eligibleAttackTargets !== undefined) {
    return combat.eligibleAttackTargets.map((instanceId) =>
      combat.enemies.find((enemy) => enemy.instanceId === instanceId),
    );
  }
  return combat.enemies.filter((enemy) => !enemy.isDefeated && !isOutOfReach(enemy, combat));
}

function nameAttack(verb: string, attackIndex: number, attackCount: number): string {
  return attackCount > 1 ? `${verb} attack ${attackIndex + 1}` : verb;
}

export function getEnemyMoves(
  enemy: ClientCombatEnemy,
  combat: ClientCombatState,
  actions: CombatActions,
  hasAttack = true,
): readonly EnemyMove[] {
  if (enemy.isDefeated) return [];

  const attackCount = getEnemyAttacks(ENEMIES[enemy.enemyId as keyof typeof ENEMIES] ?? enemy).length;
  const isThisEnemy = (option: { enemyInstanceId: string }) => option.enemyInstanceId === enemy.instanceId;
  const moves: EnemyMove[] = [];

  for (const { attackIndex, action } of actions.blockActions.filter(isThisEnemy)) {
    moves.push({ id: `block-${attackIndex}`, label: nameAttack("Block", attackIndex, attackCount), action });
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
  if (damage) moves.push({ id: "damage", label: "Take the damage" });

  const targetIndex = getAttackTargets(combat).indexOf(enemy);
  const target = actions.subsetSelectOptions.find((option) => option.index === targetIndex);
  if (target) {
    // With no ranged or siege attack out, moving on to the block is the likely move.
    const isQuiet = combat.phase === COMBAT_PHASE_RANGED_SIEGE && !hasAttack;
    moves.push({ id: "target", label: "Attack this enemy", action: target.action, isQuiet });
  }

  return moves;
}

/** The damage this enemy is dealing now, with who may take it. */
export function getEnemyDamage(enemy: ClientCombatEnemy, combat: ClientCombatState, actions: CombatActions) {
  const engineIndex = (actions.damageToHeroOptions[0] ?? actions.damageToUnitOptions[0])?.enemyIndex;
  if (
    engineIndex === undefined ||
    findEnemyDealingDamage(combat.enemies, engineIndex, combat.pendingDamageEnemyId) !== enemy
  ) {
    return null;
  }
  return getEnemyDamageAssignment(engineIndex, actions.damageToHeroOptions, actions.damageToUnitOptions);
}

/** Pending damage that could not be tied to one visible enemy card. */
export function getUnmatchedDamage(combat: ClientCombatState, actions: CombatActions) {
  const engineIndex = (actions.damageToHeroOptions[0] ?? actions.damageToUnitOptions[0])?.enemyIndex;
  if (engineIndex === undefined) return null;
  if (findEnemyDealingDamage(combat.enemies, engineIndex, combat.pendingDamageEnemyId)) return null;
  return getEnemyDamageAssignment(engineIndex, actions.damageToHeroOptions, actions.damageToUnitOptions);
}
