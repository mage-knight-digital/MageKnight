/**
 * What the cards in front of you are worth in the current phase of a fight.
 */

import {
  ABILITY_DEFEND,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  type Element,
} from "@mage-knight/shared";
import {
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_PHASE_RANGED_SIEGE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_BLOCK,
  type ClientCombatAccumulator,
  type ClientCombatEnemy,
  type ClientCombatState,
  type ClientPvpCombatState,
  type ElementalValues,
} from "../../rust/types";
import {
  TABLE_GLYPH_ATTACK,
  TABLE_GLYPH_BLOCK,
  TABLE_GLYPH_RANGED,
  TABLE_GLYPH_SIEGE,
  TABLE_GLYPH_WOUND,
  type TableGlyphName,
} from "../TableGlyph";
import { resistsElement } from "../../utils/enemyAttacks";

type ElementKey = keyof ElementalValues;

const ELEMENT_WORDS: Record<ElementKey, string> = {
  physical: "physical",
  fire: "fire",
  ice: "ice",
  coldFire: "cold fire",
};
const ELEMENT_KEYS: readonly ElementKey[] = ["physical", "fire", "ice", "coldFire"];

const ELEMENT_BY_KEY: Record<ElementKey, Element> = {
  physical: ELEMENT_PHYSICAL,
  fire: ELEMENT_FIRE,
  ice: ELEMENT_ICE,
  coldFire: ELEMENT_COLD_FIRE,
};

export interface CombatTallyEntry {
  readonly label: string;
  readonly glyph: TableGlyphName;
  readonly points: number;
  /** What the points are made of: "2 fire and 1 ice", or "4 and 2 from Defend". */
  readonly detail?: string;
}

function joinWords(words: readonly string[]): string {
  return words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words.at(-1)}`;
}

function addElements(...parts: readonly ElementalValues[]): ElementalValues {
  const sum = (key: ElementKey) => parts.reduce((total, part) => total + part[key], 0);
  return { physical: sum("physical"), fire: sum("fire"), ice: sum("ice"), coldFire: sum("coldFire") };
}

function describeElements(values: ElementalValues): string | undefined {
  const present = ELEMENT_KEYS.filter((key) => key !== "physical" && values[key] > 0);
  return present.length > 0 ? joinWords(present.map((key) => `${values[key]} ${ELEMENT_WORDS[key]}`)) : undefined;
}

/** An enemy with Defend raises the armor of the one you attack, which its token doesn't show. */
function describeDefend(combat: ClientCombatState, armorNeeded: number): string | undefined {
  const printed = combat.enemies
    .filter(({ instanceId }) => combat.declaredAttackTargets?.includes(instanceId))
    .reduce((total, enemy) => total + enemy.effectiveArmor, 0);
  const isDefended = combat.enemies.some((enemy) => enemy.abilities.includes(ABILITY_DEFEND));
  return isDefended && armorNeeded > printed ? `${printed} and ${armorNeeded - printed} from Defend` : undefined;
}

/** A Faction Leader loses one level per multiple of its armor you beat. */
function describeLeaderLevels(combat: ClientCombatState): string | undefined {
  const levels = combat.declaredAttackLevelsReduced;
  if (levels === undefined) return undefined;
  return `Marks ${levels} Faction Leader ${levels === 1 ? "level" : "levels"}`;
}

export function getCombatTally(combat: ClientCombatState, accumulator: ClientCombatAccumulator): readonly CombatTallyEntry[] {
  const { attack, block, blockElements } = accumulator;
  const armorNeeded = combat.declaredAttackArmorNeeded;
  const toBeat: readonly CombatTallyEntry[] =
    armorNeeded === null
      ? []
      : [{
          label: "Armor to beat",
          glyph: TABLE_GLYPH_BLOCK,
          points: armorNeeded,
          detail: [describeDefend(combat, armorNeeded), describeLeaderLevels(combat)]
            .filter((note) => note !== undefined)
            .join(". ") || undefined,
        }];

  switch (combat.phase) {
    case COMBAT_PHASE_RANGED_SIEGE:
      return [
        { label: "Ranged", glyph: TABLE_GLYPH_RANGED, points: attack.ranged, detail: describeElements(attack.rangedElements) },
        { label: "Siege", glyph: TABLE_GLYPH_SIEGE, points: attack.siege, detail: describeElements(attack.siegeElements) },
        ...toBeat,
      ];
    case COMBAT_PHASE_BLOCK:
      return [{ label: "Block", glyph: TABLE_GLYPH_BLOCK, points: block, detail: describeElements(blockElements) }];
    case COMBAT_PHASE_ASSIGN_DAMAGE:
      return [{ label: "Wounds this fight", glyph: TABLE_GLYPH_WOUND, points: combat.woundsThisCombat }];
    case COMBAT_PHASE_ATTACK:
      return [
        {
          label: "Attack",
          glyph: TABLE_GLYPH_ATTACK,
          points: attack.normal + attack.ranged + attack.siege,
          detail: describeElements(addElements(attack.normalElements, attack.rangedElements, attack.siegeElements)),
        },
        ...toBeat,
      ];
  }
}

function getResistedElements(enemy: ClientCombatEnemy): readonly ElementKey[] {
  const resistances = enemy.effectiveResistances ?? enemy.resistances;
  return ELEMENT_KEYS.filter((key) => resistsElement(resistances, ELEMENT_BY_KEY[key]));
}

/**
 * Name the enemies that halve part of your attack. Once targets are chosen only
 * they matter; before that, anyone still standing does.
 */
export function getResistanceNotes(combat: ClientCombatState, accumulator: ClientCombatAccumulator): readonly string[] {
  if (combat.phase !== COMBAT_PHASE_RANGED_SIEGE && combat.phase !== COMBAT_PHASE_ATTACK) return [];
  const { attack } = accumulator;
  const isRanged = combat.phase === COMBAT_PHASE_RANGED_SIEGE;
  const values = isRanged
    ? addElements(attack.rangedElements, attack.siegeElements)
    : addElements(attack.normalElements, attack.rangedElements, attack.siegeElements);

  const targets = combat.enemies.filter(
    (enemy) => !enemy.isDefeated && (combat.declaredAttackTargets?.includes(enemy.instanceId) ?? true),
  );
  const notes = targets.flatMap((enemy) => {
    const halved = getResistedElements(enemy).filter((key) => values[key] > 0);
    return halved.length > 0
      ? [`Half strength against ${enemy.name}: ${joinWords(halved.map((key) => ELEMENT_WORDS[key]))}`]
      : [];
  });
  return [...new Set(notes)];
}

export function getPvpCombatTally(
  pvpCombat: ClientPvpCombatState,
  accumulator: ClientCombatAccumulator,
): readonly CombatTallyEntry[] {
  const { attack, block, blockElements } = accumulator;
  if (pvpCombat.phase === PVP_PHASE_DEFENDER_ATTENDANCE) return [];

  if (pvpCombat.subPhase === PVP_SUB_PHASE_BLOCK) {
    return [
      {
        label: "Block",
        glyph: TABLE_GLYPH_BLOCK,
        points: block,
        detail: describeElements(blockElements),
      },
    ];
  }
  if (pvpCombat.subPhase === PVP_SUB_PHASE_ASSIGN_DAMAGE) {
    return [
      {
        label: "Damage left",
        glyph: TABLE_GLYPH_WOUND,
        points: pvpCombat.pendingAttack?.remainingDamage ?? 0,
      },
    ];
  }
  if (pvpCombat.phase === PVP_PHASE_RANGED_SIEGE) {
    return [
      {
        label: "Ranged",
        glyph: TABLE_GLYPH_RANGED,
        points: attack.ranged,
        detail: describeElements(attack.rangedElements),
      },
      {
        label: "Siege",
        glyph: TABLE_GLYPH_SIEGE,
        points: attack.siege,
        detail: describeElements(attack.siegeElements),
      },
    ];
  }
  return [
    {
      label: "Attack",
      glyph: TABLE_GLYPH_ATTACK,
      points: attack.normal + attack.ranged + attack.siege,
      detail: describeElements(
        addElements(attack.normalElements, attack.rangedElements, attack.siegeElements),
      ),
    },
  ];
}
