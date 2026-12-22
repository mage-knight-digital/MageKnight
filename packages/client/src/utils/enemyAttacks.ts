import {
  ABILITY_AMBUSH,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  type Element,
  type EnemyAbilityType,
  type EnemyAttack,
  type EnemyDefinition,
  type ResistanceType,
} from "@mage-knight/shared";
import type { ClientCombatEnemy, ClientEnemyAttack, ClientEnemyAttackDamage } from "../rust";

export interface ElementInfo {
  readonly name: string;
  readonly color: string;
  readonly blockTip: string;
}

const ELEMENT_INFO: Record<Element, ElementInfo> = {
  [ELEMENT_PHYSICAL]: {
    name: "Physical",
    color: "#c8d0d6",
    blockTip: "Any Block type is fully efficient.",
  },
  [ELEMENT_FIRE]: {
    name: "Fire",
    color: "#f0a78f",
    blockTip: "Ice or Cold Fire Block is fully efficient. Other Block types are halved.",
  },
  [ELEMENT_ICE]: {
    name: "Ice",
    color: "#9fd2ee",
    blockTip: "Fire or Cold Fire Block is fully efficient. Other Block types are halved.",
  },
  [ELEMENT_COLD_FIRE]: {
    name: "Cold fire",
    color: "#c9a7e0",
    blockTip: "Only Cold Fire Block is fully efficient. All other Block types are halved.",
  },
};

/** How an attack element is named and colored on screen. Unknown elements read as Physical. */
export function getElementInfo(element: string): ElementInfo {
  return ELEMENT_INFO[element as Element] ?? ELEMENT_INFO[ELEMENT_PHYSICAL];
}

/** The resistances needed to resist an attack element: Cold Fire is only weakened by resisting both Fire and Ice. */
const RESISTANCES_NEEDED: Record<Element, readonly ResistanceType[]> = {
  [ELEMENT_PHYSICAL]: [RESIST_PHYSICAL],
  [ELEMENT_FIRE]: [RESIST_FIRE],
  [ELEMENT_ICE]: [RESIST_ICE],
  [ELEMENT_COLD_FIRE]: [RESIST_FIRE, RESIST_ICE],
};

/** Whether printed `resistances` resist an attack of `element`. */
export function resistsElement(resistances: readonly ResistanceType[], element: Element): boolean {
  const needed = RESISTANCES_NEEDED[element] ?? [];
  return needed.length > 0 && needed.every((resistance) => resistances.includes(resistance));
}

/** Whether units have already absorbed part of this attack, leaving carryover. */
export function hasCarryover({ remainingDamage, totalDamage }: ClientEnemyAttackDamage): boolean {
  return remainingDamage < totalDamage;
}

/** "8 damage", or "5 of 8 damage" once units have absorbed some of it; `noun` names what is counted. */
export function formatDamageAmount(attackDamage: ClientEnemyAttackDamage, noun = "damage"): string {
  const { remainingDamage, totalDamage } = attackDamage;
  return hasCarryover(attackDamage)
    ? `${remainingDamage} of ${totalDamage} ${noun}`
    : `${totalDamage} ${noun}`;
}

export type EnemyAttackEntry = EnemyAttack | ClientEnemyAttack;

export type EnemyAttackSource =
  | Pick<EnemyDefinition, "attack" | "attackElement" | "attacks">
  | Pick<ClientCombatEnemy, "attack" | "attackElement" | "attacks">;

export interface EnemyAttackGroup {
  readonly element: Element;
  readonly damage: number;
  readonly count: number;
}

export function getEnemyAttacks(source: EnemyAttackSource): readonly EnemyAttackEntry[] {
  // An explicit empty list means the leader summons instead of attacking.
  if (source.attacks) {
    return source.attacks;
  }

  return [
    {
      damage: source.attack,
      element: source.attackElement,
    },
  ];
}

export function groupEnemyAttacks(
  attacks: readonly EnemyAttackEntry[]
): EnemyAttackGroup[] {
  const groups: EnemyAttackGroup[] = [];

  for (const attack of attacks) {
    const existingIndex = groups.findIndex(
      (group) =>
        group.element === attack.element && group.damage === attack.damage
    );
    if (existingIndex >= 0) {
      const existing = groups[existingIndex];
      if (existing) {
        groups[existingIndex] = {
          ...existing,
          count: existing.count + 1,
        };
      }
      continue;
    }
    groups.push({
      element: attack.element,
      damage: attack.damage,
      count: 1,
    });
  }

  return groups;
}

export function getEnemyAttackElements(source: EnemyAttackSource): Element[] {
  const elements = new Set<Element>();
  for (const attack of getEnemyAttacks(source)) {
    elements.add(attack.element);
  }
  return [...elements];
}

/** Return an enemy's effective displayed abilities, appending Ambush when granted by the variant. */
export function getEffectiveEnemyAbilities(
  abilities: readonly EnemyAbilityType[],
  hasVariantAmbush: boolean
): readonly EnemyAbilityType[] {
  if (!hasVariantAmbush || abilities.includes(ABILITY_AMBUSH)) {
    return abilities;
  }
  return [...abilities, ABILITY_AMBUSH];
}
