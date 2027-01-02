import { describe, expect, it } from "bun:test";
import {
  ABILITY_DEFEND,
  ABILITY_FORTIFIED,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMY_ORC_SUMMONERS,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
} from "@mage-knight/shared";
import { getMarkedLeaderLevels } from "../src/components/Combat/CombatOverlay";
import { getEnemyRow } from "../src/components/Combat/combatLayout";
import { getCombatTally, getResistanceNotes } from "../src/components/Combat/combatTally";
import {
  findEnemyDealingDamage,
  getAttackTargets,
  getEnemyMoves,
  getUnmatchedDamage,
} from "../src/components/Combat/enemyMoves";
import { fitBadgeWidth, getEnemyTraitTags } from "../src/components/Combat/PixiEnemyCard";
import { EFFECT_ATTACK, EFFECT_BLOCK, EFFECT_DAMAGE } from "../src/components/Combat/PixiScreenEffects";
import { getNewEffect } from "../src/components/Combat/useCombatEffects";
import { resolveCombatSealState } from "../src/components/TurnActions/TurnActions";
import type { CombatActions } from "../src/hooks/useCombatActions";
import type {
  ClientCombatState,
  ClientFactionLeaderState,
  LegalAction,
} from "../src/rust/types";
import {
  createCombatEnemy,
  createCombatState,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";

const ELEMENTAL_RANGED = createZeroCombatAccumulator({
  attack: {
    ...createZeroCombatAccumulator().attack,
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
    const summoned = createCombatEnemy({ instanceId: "summoned_0_prowlers" });
    expect(findEnemyDealingDamage([summoned], 1)).toBe(summoned);
  });

  it("goes by the engine's number when a hidden summoner stood before a starting enemy", () => {
    const starting = createCombatEnemy({ instanceId: "enemy_1" });
    const summoned = createCombatEnemy({ instanceId: "summoned_0_prowlers" });
    expect(findEnemyDealingDamage([starting, summoned], 1)).toBe(starting);
    expect(findEnemyDealingDamage([starting, summoned], 2)).toBe(summoned);
  });

  it("attaches each summoned hit to the exact summon from pendingDamageEnemyId and refuses ambiguous fallbacks", () => {
    const summonA = createCombatEnemy({ instanceId: "summon_0", name: "Prowlers" });
    const summonB = createCombatEnemy({ instanceId: "summon_1", name: "Wolf Riders" });
    const heroHit1: LegalAction = { AssignDamageToHero: { enemy_index: 1, attack_index: 0 } };
    const heroHit2: LegalAction = { AssignDamageToHero: { enemy_index: 2, attack_index: 0 } };

    // Hit 1: pendingDamageEnemyId points to summon_0
    const combat1 = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [summonA, summonB],
      pendingDamageEnemyId: "summon_0",
    });
    const actions1 = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [{ enemyIndex: 1, attackIndex: 0, action: heroHit1 }],
    };
    expect(getEnemyMoves(summonA, combat1, actions1).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(summonB, combat1, actions1)).toEqual([]);

    // Hit 2 after resolving hit 1: summon_0 is still unblocked/undefeated, but pendingDamageEnemyId advanced to summon_1
    const combat2 = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [summonA, summonB],
      pendingDamageEnemyId: "summon_1",
    });
    const actions2 = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [{ enemyIndex: 2, attackIndex: 0, action: heroHit2 }],
    };
    expect(getEnemyMoves(summonA, combat2, actions2)).toEqual([]);
    expect(getEnemyMoves(summonB, combat2, actions2).map(({ id }) => id)).toEqual(["damage"]);

    // Without pendingDamageEnemyId and two unblocked summons, never attach to the wrong summon; expose unmatched neutral damage
    const ambiguousCombat = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [summonA, summonB],
    });
    expect(findEnemyDealingDamage([summonA, summonB], 2)).toBeUndefined();
    expect(getEnemyMoves(summonA, ambiguousCombat, actions2)).toEqual([]);
    expect(getEnemyMoves(summonB, ambiguousCombat, actions2)).toEqual([]);
    expect(getUnmatchedDamage(ambiguousCombat, actions2)?.heroAction).toEqual(heroHit2);
  });

  it("lets the player pick any offered starting enemy when multiple enemyIndex options are legal", () => {
    const diggers = createCombatEnemy({ instanceId: "enemy_0", name: "Diggers" });
    const prowlers = createCombatEnemy({ instanceId: "enemy_1", name: "Prowlers" });
    const hags = createCombatEnemy({ instanceId: "enemy_2", name: "Cursed Hags" });
    const heroHit0: LegalAction = { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } };
    const heroHit1: LegalAction = { AssignDamageToHero: { enemy_index: 1, attack_index: 0 } };
    const combat = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [diggers, prowlers, hags],
      pendingDamageEnemyId: "enemy_0",
    });
    const actions = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [
        { enemyIndex: 0, attackIndex: 0, action: heroHit0 },
        { enemyIndex: 1, attackIndex: 0, action: heroHit1 },
      ],
    };

    expect(getEnemyMoves(diggers, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(prowlers, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(hags, combat, actions)).toEqual([]);
    expect(getUnmatchedDamage(combat, actions)).toBeNull();
  });

  it("resolves Volkare plus a summon directly via engineIndex", () => {
    const volkare = createCombatEnemy({
      instanceId: "volkare",
      name: "General Volkare",
      isVolkare: true,
      engineIndex: 1,
    });
    const summon = createCombatEnemy({
      instanceId: "summon_0",
      name: "Prowlers",
      engineIndex: 2,
    });
    const heroHit1: LegalAction = { AssignDamageToHero: { enemy_index: 1, attack_index: 0 } };
    const heroHit2: LegalAction = { AssignDamageToHero: { enemy_index: 2, attack_index: 0 } };
    const combat = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [volkare, summon],
      pendingDamageEnemyId: "volkare",
    });
    const actions = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [
        { enemyIndex: 1, attackIndex: 0, action: heroHit1 },
        { enemyIndex: 2, attackIndex: 0, action: heroHit2 },
      ],
    };

    expect(getEnemyMoves(volkare, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(summon, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getUnmatchedDamage(combat, actions)).toBeNull();
  });

  it("resolves a starting enemy plus two unblocked summons directly via engineIndex", () => {
    const starting = createCombatEnemy({ instanceId: "enemy_0", name: "Diggers", engineIndex: 0 });
    const summonA = createCombatEnemy({ instanceId: "summon_0", name: "Prowlers", engineIndex: 2 });
    const summonB = createCombatEnemy({ instanceId: "summon_1", name: "Wolf Riders", engineIndex: 3 });
    const heroHit0: LegalAction = { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } };
    const heroHit2: LegalAction = { AssignDamageToHero: { enemy_index: 2, attack_index: 0 } };
    const heroHit3: LegalAction = { AssignDamageToHero: { enemy_index: 3, attack_index: 0 } };
    const combat = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [starting, summonA, summonB],
      pendingDamageEnemyId: "enemy_0",
    });
    const actions = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [
        { enemyIndex: 0, attackIndex: 0, action: heroHit0 },
        { enemyIndex: 2, attackIndex: 0, action: heroHit2 },
        { enemyIndex: 3, attackIndex: 0, action: heroHit3 },
      ],
    };

    expect(getEnemyMoves(starting, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(summonA, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(summonB, combat, actions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getUnmatchedDamage(combat, actions)).toBeNull();
  });

  it("handles legacy fixtures without engineIndex without blocking matched enemies", () => {
    const starting = createCombatEnemy({ instanceId: "enemy_0", name: "Diggers" });
    const summonA = createCombatEnemy({ instanceId: "summon_0", name: "Prowlers" });
    const summonB = createCombatEnemy({ instanceId: "summon_1", name: "Wolf Riders" });
    const heroHit0: LegalAction = { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } };
    const heroHit2: LegalAction = { AssignDamageToHero: { enemy_index: 2, attack_index: 0 } };
    const heroHit3: LegalAction = { AssignDamageToHero: { enemy_index: 3, attack_index: 0 } };

    // Mixed starting enemy + 2 ambiguous summons: enemy_0 matches, so fallback modal stays suppressed.
    const mixedCombat = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [starting, summonA, summonB],
      pendingDamageEnemyId: "enemy_0",
    });
    const mixedActions = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [
        { enemyIndex: 3, attackIndex: 0, action: heroHit3 },
        { enemyIndex: 0, attackIndex: 0, action: heroHit0 },
        { enemyIndex: 2, attackIndex: 0, action: heroHit2 },
      ],
    };
    expect(getEnemyMoves(starting, mixedCombat, mixedActions).map(({ id }) => id)).toEqual(["damage"]);
    expect(getEnemyMoves(summonA, mixedCombat, mixedActions)).toEqual([]);
    expect(getEnemyMoves(summonB, mixedCombat, mixedActions)).toEqual([]);
    expect(getUnmatchedDamage(mixedCombat, mixedActions)).toBeNull();

    // Pure 2 ambiguous summons with unsorted offered indices: falls back to lowest offered index.
    const pureCombat = createCombatState({
      phase: COMBAT_PHASE_ASSIGN_DAMAGE,
      enemies: [summonA, summonB],
      pendingDamageEnemyId: "summon_0",
    });
    const pureActions = {
      ...NO_COMBAT_ACTIONS,
      damageToHeroOptions: [
        { enemyIndex: 3, attackIndex: 0, action: heroHit3 },
        { enemyIndex: 2, attackIndex: 0, action: heroHit2 },
      ],
    };
    expect(getEnemyMoves(summonA, pureCombat, pureActions)).toEqual([]);
    expect(getEnemyMoves(summonB, pureCombat, pureActions)).toEqual([]);
    expect(getUnmatchedDamage(pureCombat, pureActions)?.heroAction).toEqual(heroHit2);
  });

  it("numbers attack targets from Rust's eligibleAttackTargets even after Expose removes Fortified", () => {
    const exposedDiggers = createCombatEnemy({ instanceId: "enemy_0", name: "Diggers", abilities: [ABILITY_FORTIFIED] });
    const prowlers = createCombatEnemy({ instanceId: "enemy_1", name: "Prowlers" });
    const defeated = createCombatEnemy({ instanceId: "enemy_2", enemyId: ENEMY_ORC_SUMMONERS, isDefeated: true });
    const enemies = [exposedDiggers, prowlers, defeated];

    // After Expose nullifies enemy_0's Fortified, Rust includes both enemy_0 (index 0) and enemy_1 (index 1).
    // Clicking prowlers (enemy_1) MUST dispatch SubsetSelect { index: 1 }, NOT index 0.
    const exposedSiege = createCombatState({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      enemies,
      eligibleAttackTargets: ["enemy_0", "enemy_1"],
    });
    const select0: LegalAction = { SubsetSelect: { index: 0 } };
    const select1: LegalAction = { SubsetSelect: { index: 1 } };
    const actions = {
      ...NO_COMBAT_ACTIONS,
      subsetSelectOptions: [
        { index: 0, action: select0 },
        { index: 1, action: select1 },
      ],
    };
    expect(getAttackTargets(exposedSiege)).toEqual([exposedDiggers, prowlers]);
    expect(getEnemyMoves(exposedDiggers, exposedSiege, actions)[0]?.action).toEqual(select0);
    expect(getEnemyMoves(prowlers, exposedSiege, actions)[0]?.action).toEqual(select1);
  });

  it("does not take the dice of a Mana Search in a fight for enemies to attack", () => {
    // The engine leaves eligibleAttackTargets out while the player picks something else.
    const searching = createCombatState({ phase: COMBAT_PHASE_ATTACK });
    const pickDie: LegalAction = { SubsetSelect: { index: 0 } };
    const actions = { ...NO_COMBAT_ACTIONS, subsetSelectOptions: [{ index: 0, action: pickDie }] };
    expect(getAttackTargets(searching)).toEqual([]);
    expect(searching.enemies.flatMap((enemy) => getEnemyMoves(enemy, searching, actions))).toEqual([]);
  });

  it("holds back on attacking in the ranged phase until some attack is out", () => {
    const aim: LegalAction = { SubsetSelect: { index: 0 } };
    const actions = { ...NO_COMBAT_ACTIONS, subsetSelectOptions: [{ index: 0, action: aim }] };
    const ranged = createCombatState({ phase: COMBAT_PHASE_RANGED_SIEGE, eligibleAttackTargets: ["enemy_0"] });
    const getAim = (combat: ClientCombatState, hasAttack: boolean) =>
      getEnemyMoves(combat.enemies[0]!, combat, actions, hasAttack)[0];

    expect(getAim(ranged, false)).toMatchObject({ action: aim, isQuiet: true });
    expect(getAim(ranged, true)?.isQuiet).toBe(false);
    // In the attack phase aiming comes first, so it always leads.
    expect(getAim(createCombatState({ eligibleAttackTargets: ["enemy_0"] }), false)?.isQuiet).toBe(false);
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

    // Five enemies at 360px have ~65px plateWidth: badges must clamp to plateWidth so neighbors cannot overlap.
    const crowded = getEnemyRow({ width: 360, height: 720 }, 5);
    const badge = fitBadgeWidth(120, crowded.plateWidth);
    expect(badge.width).toBeLessThanOrEqual(crowded.plateWidth);
    expect(badge.scale).toBeLessThan(1);
    expect(crowded.centers[1]!.x - crowded.centers[0]!.x).toBeGreaterThanOrEqual(badge.width);
  });
});

describe("what your cards add up to in a fight", () => {
  it("keeps ranged and siege apart and names their elements", () => {
    const tally = getCombatTally(createCombatState({ phase: COMBAT_PHASE_RANGED_SIEGE }), ELEMENTAL_RANGED);
    expect(tally.map(({ label, points }) => [label, points])).toEqual([["Ranged", 6], ["Siege", 0]]);
    expect(tally[0]?.detail).toBe("2 fire, 1 ice and 2 cold fire");
    expect(tally[1]?.detail).toBeUndefined();
  });

  it("shows the armor to beat once a target is chosen", () => {
    const combat = createCombatState({ declaredAttackTargets: ["enemy_0"], declaredAttackArmorNeeded: 3 });
    expect(getCombatTally(combat, createZeroCombatAccumulator()).at(-1)).toMatchObject({ label: "Armor to beat", points: 3 });
  });

  it("says where armor beyond the enemy's token comes from", () => {
    const protector = createCombatEnemy({ armor: 4, abilities: [ABILITY_DEFEND] });
    const combat = createCombatState({
      enemies: [protector],
      declaredAttackTargets: [protector.instanceId],
      declaredAttackArmorNeeded: 6,
    });
    const toBeat = getCombatTally(combat, createZeroCombatAccumulator()).find(({ label }) => label === "Armor to beat");
    expect(toBeat).toMatchObject({ points: 6, detail: "4 and 2 from Defend" });

    const plain = getCombatTally({ ...combat, declaredAttackArmorNeeded: 4 }, createZeroCombatAccumulator());
    expect(plain.find(({ label }) => label === "Armor to beat")?.detail).toBeUndefined();
  });

  it("previews how many Faction Leader levels the declared attack marks", () => {
    const combat = createCombatState({
      declaredAttackTargets: ["enemy_0"],
      declaredAttackArmorNeeded: 4,
      declaredAttackLevelsReduced: 2,
    });
    const toBeat = getCombatTally(combat, createZeroCombatAccumulator()).at(-1);
    expect(toBeat).toMatchObject({ points: 4, detail: "Marks 2 Faction Leader levels" });
    const one = getCombatTally({ ...combat, declaredAttackLevelsReduced: 1 }, createZeroCombatAccumulator());
    expect(one.at(-1)?.detail).toBe("Marks 1 Faction Leader level");
  });

  it("lists the Shield-marked levels of the leader being inspected, highest first", () => {
    const leader = createCombatEnemy({ isFactionLeader: true, faction: "elementalist" });
    const dial = {
      faction: "elementalist",
      markedLevels: { 3: "player_0", 5: "player_0", 4: "player_1" },
    } as unknown as ClientFactionLeaderState;
    expect(getMarkedLeaderLevels([dial], leader)).toEqual([5, 4, 3]);
    expect(getMarkedLeaderLevels([dial], createCombatEnemy({ faction: "elementalist" }))).toEqual([]);
    expect(getMarkedLeaderLevels(undefined, leader)).toEqual([]);
  });

  it("warns which elements a resistant enemy halves", () => {
    const fireMages = createCombatEnemy({ name: "Fire Mages", resistances: [RESIST_FIRE, RESIST_ICE] });
    const combat = createCombatState({ phase: COMBAT_PHASE_RANGED_SIEGE, enemies: [fireMages] });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual([
      "Half strength against Fire Mages: fire, ice and cold fire",
    ]);
  });

  it("keeps cold fire whole against an enemy that resists only fire", () => {
    const combat = createCombatState({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [createCombatEnemy({ resistances: [RESIST_FIRE] })],
    });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual(["Half strength against Prowlers: fire"]);
  });

  it("warns only about the enemies you are attacking once they are chosen", () => {
    const resistant = createCombatEnemy({ instanceId: "enemy_1", resistances: [RESIST_FIRE] });
    const combat = createCombatState({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [createCombatEnemy(), resistant],
      declaredAttackTargets: ["enemy_0"],
    });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual([]);
  });

  it("uses effectiveResistances so removed resistances (e.g. Expose) stop warning", () => {
    const exposed = createCombatEnemy({
      name: "Orc Stonethrowers",
      resistances: [RESIST_PHYSICAL],
      effectiveResistances: [],
    });
    const stillResistant = createCombatEnemy({
      instanceId: "enemy_1",
      name: "Fire Mages",
      resistances: [RESIST_FIRE],
      effectiveResistances: [RESIST_FIRE],
    });
    const combat = createCombatState({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [exposed, stillResistant],
    });
    expect(getResistanceNotes(combat, ELEMENTAL_RANGED)).toEqual([
      "Half strength against Fire Mages: fire",
    ]);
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

  it("reads End combat in earlier phases once the combat is won", () => {
    expect(resolveCombatSealState(COMBAT_PHASE_RANGED_SIEGE, [END_PHASE], true, true)).toMatchObject({
      label: "End combat",
      action: END_PHASE,
      disabled: false,
    });
    expect(resolveCombatSealState(COMBAT_PHASE_RANGED_SIEGE, [END_PHASE], true, false)).toMatchObject({
      label: "On to block",
      action: END_PHASE,
      disabled: false,
    });
    expect(resolveCombatSealState(COMBAT_PHASE_BLOCK, [END_PHASE], true, true)).toMatchObject({
      label: "End combat",
      action: END_PHASE,
      disabled: false,
    });
    expect(resolveCombatSealState(COMBAT_PHASE_ASSIGN_DAMAGE, [END_PHASE], true, true)).toMatchObject({
      label: "End combat",
      action: END_PHASE,
      disabled: false,
    });
    expect(resolveCombatSealState(COMBAT_PHASE_RANGED_SIEGE, [END_PHASE, STRIKE], true, true)).toMatchObject({
      label: "Strike",
      action: STRIKE,
      phaseMove: { label: "End combat", action: END_PHASE },
    });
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

describe("cooperative assault target scoping", () => {
  it("relies directly on engine-provided eligibleAttackTargets without client re-filtering", () => {
    const enemy0 = createCombatEnemy({ instanceId: "enemy_0", name: "Guardsmen" });
    const summoned = createCombatEnemy({ instanceId: "summoned_1_prowlers", name: "Prowlers" });
    const combat = createCombatState({
      phase: COMBAT_PHASE_ATTACK,
      enemies: [enemy0, summoned],
      eligibleAttackTargets: ["enemy_0", "summoned_1_prowlers"],
      cooperativeParticipants: ["p0", "p1"],
      activeCooperativeParticipantId: "p0",
      enemyAssignments: {
        p0: ["enemy_0"],
      },
    });
    expect(getAttackTargets(combat)).toEqual([enemy0, summoned]);
  });

  it("returns all eligible attack targets outside cooperative combat", () => {
    const enemy0 = createCombatEnemy({ instanceId: "enemy_0", name: "Guardsmen" });
    const enemy1 = createCombatEnemy({ instanceId: "enemy_1", name: "Swordsmen" });
    const combat = createCombatState({
      phase: COMBAT_PHASE_ATTACK,
      enemies: [enemy0, enemy1],
      eligibleAttackTargets: ["enemy_0", "enemy_1"],
    });
    expect(getAttackTargets(combat)).toEqual([enemy0, enemy1]);
  });
});

describe("Wave 3 dynamic combat vertical budget and enemy trait badges", () => {
  it("keeps enemy tokens >=24px below CombatPhaseTrack and controls above CardStage across all 6 viewports", () => {
    const phaseTrackBottom = 108;
    const plateReserve = 128;
    for (const viewport of [
      { width: 1920, height: 1080 },
      { width: 1440, height: 900 },
      { width: 1280, height: 720 },
      { width: 1024, height: 768 },
      { width: 960, height: 640 },
      { width: 1280, height: 600 },
    ]) {
      const stageTop = Math.round(viewport.height * 0.49);
      const bottomLimit = Math.max(phaseTrackBottom + 120, stageTop - 16);
      const row = getEnemyRow(viewport, 3, {
        phaseTrackBottom,
        bottomLimit,
        plateReserveHeight: plateReserve,
      });
      const tokenTop = row.centers[0]!.y - row.tokenRadius - 6;
      expect(tokenTop - phaseTrackBottom).toBeGreaterThanOrEqual(24);
      expect(row.centers[0]!.y + row.tokenRadius).toBeLessThan(bottomLimit);
    }
  });

  it("derives dynamic Band 2 battlefield modifiers under Decision A1 and omits printed innate traits and phase gates", () => {
    const diggers = createCombatEnemy({
      name: "Diggers",
      abilities: [ABILITY_FORTIFIED],
      resistances: [RESIST_FIRE],
    });
    // Innate-only Fortified & Fire Res live on the printed token + Enemy Detail Folio; Band 2 stays clean.
    const innateOnlyLabels = getEnemyTraitTags({
      enemy: diggers,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: false,
      isEligibleTarget: false,
    }).map((t) => t.label);
    expect(innateOnlyLabels).toEqual([]);

    // Fortified site + innate Fortified emits dynamic "Fortified ×2" (and never duplicates "No Ranged/Siege").
    const doubleLabels = getEnemyTraitTags({
      enemy: diggers,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
    }).map((t) => t.label);
    expect(doubleLabels).toEqual(["Fortified ×2"]);

    // Non-fortified enemy at a fortified site emits dynamic "Site Fortified"; stripped resistance emits "No Fire Res".
    const siteFortStripped = getEnemyTraitTags({
      enemy: createCombatEnemy({
        name: "Fire Golems",
        abilities: [],
        resistances: [RESIST_FIRE],
        effectiveResistances: [],
      }),
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
    }).map((t) => t.label);
    expect(siteFortStripped).toEqual(["Site Fortified", "No Fire Res"]);

    const defeatedLabels = getEnemyTraitTags({
      enemy: { ...diggers, isDefeated: true },
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isEligibleTarget: false,
    });
    expect(defeatedLabels).toEqual([]);
  });
});
