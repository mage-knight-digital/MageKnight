import { describe, expect, it } from "bun:test";
import {
  ABILITY_DEFEND,
  ABILITY_FORTIFIED,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_PHYSICAL,
  ENEMY_COLOR_GREEN,
  ENEMY_ORC_SUMMONERS,
  ENEMY_PROWLERS,
  RESIST_FIRE,
  RESIST_ICE,
} from "@mage-knight/shared";
import { getEnemyRow } from "../src/components/Combat/combatLayout";
import { getCombatTally, getResistanceNotes } from "../src/components/Combat/combatTally";
import { findEnemyDealingDamage, getAttackTargets, getEnemyMoves } from "../src/components/Combat/enemyMoves";
import { EFFECT_ATTACK, EFFECT_BLOCK, EFFECT_DAMAGE } from "../src/components/Combat/PixiScreenEffects";
import { getNewEffect } from "../src/components/Combat/useCombatEffects";
import { resolveCombatSealState } from "../src/components/TurnActions/TurnActions";
import type { CombatActions } from "../src/hooks/useCombatActions";
import type {
  ClientCombatAccumulator,
  ClientCombatEnemy,
  ClientCombatState,
  LegalAction,
} from "../src/rust/types";

const NO_ELEMENTS = { physical: 0, fire: 0, ice: 0, coldFire: 0 };

function createEnemy(overrides: Partial<ClientCombatEnemy> = {}): ClientCombatEnemy {
  return {
    instanceId: "enemy_0",
    enemyId: ENEMY_PROWLERS,
    name: "Prowlers",
    attack: 4,
    attackElement: ELEMENT_PHYSICAL,
    armor: 3,
    effectiveArmor: overrides.armor ?? 3,
    color: ENEMY_COLOR_GREEN,
    attacks: null,
    fame: 2,
    abilities: [],
    resistances: [],
    isBlocked: false,
    isDefeated: false,
    ...overrides,
  };
}

function createCombat(overrides: Partial<ClientCombatState> = {}): ClientCombatState {
  return {
    phase: COMBAT_PHASE_ATTACK,
    enemies: [createEnemy()],
    woundsThisCombat: 0,
    fameGained: 0,
    isAtFortifiedSite: false,
    declaredAttackTargets: null,
    declaredAttackType: null,
    declaredAttackArmorNeeded: null,
    ...overrides,
  };
}

function createAccumulator(overrides: Partial<ClientCombatAccumulator> = {}): ClientCombatAccumulator {
  return {
    attack: {
      normal: 0,
      ranged: 0,
      siege: 0,
      normalElements: NO_ELEMENTS,
      rangedElements: NO_ELEMENTS,
      siegeElements: NO_ELEMENTS,
    },
    block: 0,
    blockElements: NO_ELEMENTS,
    ...overrides,
  };
}

const ELEMENTAL_RANGED = createAccumulator({
  attack: {
    ...createAccumulator().attack,
    ranged: 6,
    rangedElements: { physical: 1, fire: 2, ice: 1, coldFire: 2 },
  },
});

const NO_COMBAT_ACTIONS: CombatActions = {
  canEndPhase: false,
  endPhaseAction: undefined,
  canUndo: false,
  undoAction: undefined,
  blockActions: [],
  cumbersomeActions: [],
  bannerFearActions: [],
  convertInfluenceToBlock: [],
  blockBoosts: [],
  payHeroesAssaultAction: undefined,
  convertMoveToAttack: [],
  isSelectingTargets: false,
  subsetSelectOptions: [],
  subsetConfirmAction: undefined,
  resolveAttackAction: undefined,
  hasDeclaredAttack: false,
  declaredAttackTargets: [],
  declaredAttackType: null,
  declaredAttackArmorNeeded: 0,
  damageToHeroOptions: [],
  damageToUnitOptions: [],
  thugsDamagePayment: [],
};

describe("enemies in a fight", () => {
  it("finds a summoned enemy although the engine still counts the summoner the player can't see", () => {
    // Engine list: [orc summoners (hidden), prowlers (summoned)], so the damage has index 1.
    const summoned = createEnemy({ instanceId: "summoned_0_prowlers" });
    expect(findEnemyDealingDamage([summoned], 1)).toBe(summoned);
  });

  it("goes by the engine's number when a hidden summoner stood before a starting enemy", () => {
    const starting = createEnemy({ instanceId: "enemy_1" });
    const summoned = createEnemy({ instanceId: "summoned_0_prowlers" });
    expect(findEnemyDealingDamage([starting, summoned], 1)).toBe(starting);
    expect(findEnemyDealingDamage([starting, summoned], 2)).toBe(summoned);
  });

  it("numbers attack targets without the ones that are out of reach", () => {
    const behindTwoWalls = createEnemy({ instanceId: "enemy_0", abilities: [ABILITY_FORTIFIED] });
    const behindOneWall = createEnemy({ instanceId: "enemy_1" });
    const defeated = createEnemy({ instanceId: "enemy_2", enemyId: ENEMY_ORC_SUMMONERS, isDefeated: true });
    const enemies = [behindTwoWalls, behindOneWall, defeated];
    const siege = createCombat({ phase: COMBAT_PHASE_RANGED_SIEGE, isAtFortifiedSite: true, enemies });

    expect(getAttackTargets(siege)).toEqual([behindOneWall]);
    expect(getAttackTargets({ ...siege, phase: COMBAT_PHASE_ATTACK })).toEqual([behindTwoWalls, behindOneWall]);
  });

  it("holds back on attacking in the ranged phase until some attack is out", () => {
    const aim: LegalAction = { SubsetSelect: { index: 0 } };
    const actions = { ...NO_COMBAT_ACTIONS, subsetSelectOptions: [{ index: 0, action: aim }] };
    const ranged = createCombat({ phase: COMBAT_PHASE_RANGED_SIEGE });
    const getAim = (combat: ClientCombatState, hasAttack: boolean) =>
      getEnemyMoves(combat.enemies[0]!, combat, actions, hasAttack)[0];

    expect(getAim(ranged, false)).toMatchObject({ action: aim, isQuiet: true });
    expect(getAim(ranged, true)?.isQuiet).toBe(false);
    // In the attack phase aiming comes first, so it always leads.
    expect(getAim(createCombat(), false)?.isQuiet).toBe(false);
  });

  it("keeps a crowd on the screen and its plates apart", () => {
    const viewport = { width: 1280, height: 720 };
    const { centers, plateWidth, tokenRadius } = getEnemyRow(viewport, 8);
    expect(centers).toHaveLength(8);
    expect(centers[0]!.x - tokenRadius).toBeGreaterThanOrEqual(0);
    expect(centers[7]!.x + tokenRadius).toBeLessThanOrEqual(viewport.width);
    expect(centers[1]!.x - centers[0]!.x).toBeGreaterThan(plateWidth);
  });

  it("keeps crowded enemy rows and plates inside narrow viewports", () => {
    for (const viewport of [
      { width: 768, height: 720 },
      { width: 360, height: 720 },
    ]) {
      const { centers, plateWidth, tokenRadius } = getEnemyRow(viewport, 8);
      expect(centers).toHaveLength(8);
      expect(centers[0]!.x - tokenRadius).toBeGreaterThanOrEqual(0);
      expect(centers[7]!.x + tokenRadius).toBeLessThanOrEqual(viewport.width);
      expect(centers[0]!.x - plateWidth / 2).toBeGreaterThanOrEqual(0);
      expect(centers[7]!.x + plateWidth / 2).toBeLessThanOrEqual(viewport.width);
      expect(centers[1]!.x - centers[0]!.x).toBeGreaterThan(plateWidth);
    }
  });
});

describe("what your cards add up to in a fight", () => {
  it("keeps ranged and siege apart and names their elements", () => {
    const tally = getCombatTally(createCombat({ phase: COMBAT_PHASE_RANGED_SIEGE }), ELEMENTAL_RANGED);
    expect(tally.map(({ label, points }) => [label, points])).toEqual([["Ranged", 6], ["Siege", 0]]);
    expect(tally[0]?.detail).toBe("2 fire, 1 ice and 2 cold fire");
    expect(tally[1]?.detail).toBeUndefined();
  });

  it("shows the armor to beat once a target is chosen", () => {
    const combat = createCombat({ declaredAttackTargets: ["enemy_0"], declaredAttackArmorNeeded: 3 });
    expect(getCombatTally(combat, createAccumulator()).at(-1)).toMatchObject({ label: "Armor to beat", points: 3 });
  });

  it("says where armor beyond the enemy's token comes from", () => {
    const protector = createEnemy({ armor: 4, abilities: [ABILITY_DEFEND] });
    const combat = createCombat({
      enemies: [protector],
      declaredAttackTargets: [protector.instanceId],
      declaredAttackArmorNeeded: 6,
    });
    const toBeat = getCombatTally(combat, createAccumulator()).find(({ label }) => label === "Armor to beat");
    expect(toBeat).toMatchObject({ points: 6, detail: "4 and 2 from Defend" });

    const plain = getCombatTally({ ...combat, declaredAttackArmorNeeded: 4 }, createAccumulator());
    expect(plain.find(({ label }) => label === "Armor to beat")?.detail).toBeUndefined();
  });

  it("warns which elements a resistant enemy halves", () => {
    const fireMages = createEnemy({ name: "Fire Mages", resistances: [RESIST_FIRE, RESIST_ICE] });
    const combat = createCombat({ phase: COMBAT_PHASE_RANGED_SIEGE, enemies: [fireMages] });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual([
      "Half strength against Fire Mages: fire, ice and cold fire",
    ]);
  });

  it("keeps cold fire whole against an enemy that resists only fire", () => {
    const combat = createCombat({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [createEnemy({ resistances: [RESIST_FIRE] })],
    });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual(["Half strength against Prowlers: fire"]);
  });

  it("warns only about the enemies you are attacking once they are chosen", () => {
    const resistant = createEnemy({ instanceId: "enemy_1", resistances: [RESIST_FIRE] });
    const combat = createCombat({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [createEnemy(), resistant],
      declaredAttackTargets: ["enemy_0"],
    });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual([]);
  });
});

describe("the gold button in a fight", () => {
  const END_PHASE: LegalAction = "EndCombatPhase";
  const STRIKE: LegalAction = "ResolveAttack";
  const CONFIRM: LegalAction = "SubsetConfirm";

  it("is named after the phase that comes next", () => {
    expect(resolveCombatSealState(COMBAT_PHASE_BLOCK, [END_PHASE], true)).toMatchObject({
      label: "On to damage",
      action: END_PHASE,
      disabled: false,
    });
  });

  it("strikes first when the attack is strong enough, and still offers the next phase", () => {
    const seal = resolveCombatSealState(COMBAT_PHASE_ATTACK, [END_PHASE, STRIKE], true);
    expect(seal).toMatchObject({ label: "Strike", action: STRIKE, phaseMove: { label: "End combat", action: END_PHASE } });
  });

  it("confirms the targets while they are being picked", () => {
    expect(resolveCombatSealState(COMBAT_PHASE_ATTACK, [CONFIRM], true)).toMatchObject({
      label: "Confirm targets",
      action: CONFIRM,
      phaseMove: undefined,
    });
  });

  it("is off while there is nothing to end, or on someone else's turn", () => {
    expect(resolveCombatSealState(COMBAT_PHASE_BLOCK, [], true).disabled).toBe(true);
    expect(resolveCombatSealState(COMBAT_PHASE_BLOCK, [END_PHASE], false).disabled).toBe(true);
  });
});

describe("blows landing", () => {
  const before = { wounds: 0, blocked: 0, defeated: 0 };

  it("flashes for the blow that changed the table", () => {
    expect(getNewEffect(before, { ...before, wounds: 2 })).toBe(EFFECT_DAMAGE);
    expect(getNewEffect(before, { ...before, blocked: 1 })).toBe(EFFECT_BLOCK);
    expect(getNewEffect(before, { ...before, blocked: 1, defeated: 1 })).toBe(EFFECT_ATTACK);
    expect(getNewEffect(before, before)).toBeNull();
  });
});
