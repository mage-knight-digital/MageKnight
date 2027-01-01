import { describe, expect, it } from "bun:test";
import {
  CARD_WOUND,
  CARD_MARCH,
  CITY_COLOR_BLUE,
  COMBAT_PHASE_RANGED_SIEGE,
  HERO_ARYTHEA,
  HERO_KRANG,
  MANA_RED,
  MANA_BLUE,
  PLAY_SIDEWAYS_AS_MOVE,
  PLAY_SIDEWAYS_AS_ATTACK,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  TERRAIN_DESERT,
  TERRAIN_FOREST,
  TERRAIN_PLAINS,
  UNIT_STATE_READY,
  UNIT_STATE_SPENT,
  UNIT_UTEM_GUARDSMEN,
} from "@mage-knight/shared";
import {
  computeHealingBudget,
  evaluateHealingAllocation,
  extractAddRampagingHexTargets,
  extractArtifactSelectionOptions,
  extractChallengeTargets,
  extractCircletOfProficiencyOptions,
  extractConfirmRampagingChallenge,
  extractControlOverOffersOptions,
  extractCooperativeAssaultActions,
  extractCrystalRollColorOptions,
  extractDamageToHeroOptions,
  extractDamageToUnitOptions,
  extractDraftedAaInsertOptions,
  extractHexCostReductionTargets,
  extractInitialAaDraftOptions,
  extractMazeEntryActions,
  extractPursuitMoveTargets,
  extractRewardSelectionActions,
  extractSiteActions,
  extractTerrainCostReductionOptions,
  extractThugsDamagePayment,
  extractTomeOfAllSpellsOptions,
  extractTurnOptions,
  extractVolkareCoopActions,
  getConqueredVolkareCampShieldBonus,
  getEnemyDamageAssignment,
  getSiteHealingCost,
  groupCardActions,
  isCooperativeAssaultResponder,
  isVolkareCoopActiveParticipant,
  pickNextHealingAction,
  reputationInfluenceBonus,
} from "../legalActionUtils";
import {
  ACTION_CANCEL_VOLKARE_COOP,
  ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
  ACTION_PROPOSE_VOLKARE_COOP,
  ACTION_RESPOND_TO_VOLKARE_COOP,
  PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION,
  PENDING_KIND_CONTROL_OVER_OFFERS,
  PENDING_KIND_PURSUIT_MOVE_CHOICE,
  type ClientCombatState,
  type ClientGameState,
  type ClientPlayer,
  type ClientPlayerUnit,
  type LegalAction,
} from "../types";
import {
  createMinimalPlayer,
  createMinimalState,
} from "../../../__tests__/helpers/clientStateFixtures";

it("keeps actions for duplicate cards in separate hand-slot groups", () => {
  const actions: LegalAction[] = [
    { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } },
    { PlayCardBasic: { hand_index: 1, card_id: CARD_MARCH } },
    { PlayCardSideways: { hand_index: 0, card_id: CARD_MARCH, sideways_as: PLAY_SIDEWAYS_AS_MOVE } },
    { PlayCardSideways: { hand_index: 1, card_id: CARD_MARCH, sideways_as: PLAY_SIDEWAYS_AS_ATTACK } },
    { PlayCardPowered: { hand_index: 0, card_id: CARD_MARCH, mana_color: MANA_RED } },
    { PlayCardPowered: { hand_index: 0, card_id: CARD_MARCH, mana_color: MANA_BLUE } },
    { PlayCardPowered: { hand_index: 1, card_id: CARD_MARCH, mana_color: null } },
  ];
  const groups = groupCardActions(actions);
  expect(groups.size).toBe(2);
  expect(groups.get(0)?.basic).toEqual(actions[0]!);
  expect(groups.get(1)?.basic).toEqual(actions[1]!);
  expect(groups.get(0)?.sideways.map((entry) => entry.action)).toEqual([actions[2]!]);
  expect(groups.get(1)?.sideways.map((entry) => entry.action)).toEqual([actions[3]!]);
  expect(groups.get(0)?.powered.map((entry) => entry.action)).toEqual([actions[4]!, actions[5]!]);
  expect(groups.get(1)?.powered.map((entry) => entry.action)).toEqual([actions[6]!]);
});

describe("site conquest reward legal action extractors", () => {
  it("extracts SelectArtifact options in order", () => {
    const actions: LegalAction[] = [
      { SelectArtifact: { card_id: "banner_of_command" } },
      { SelectArtifact: { card_id: "ring_of_flame" } },
      "Undo",
    ];

    const options = extractArtifactSelectionOptions(actions);
    expect(options).toHaveLength(2);
    expect(options[0]?.cardId).toBe("banner_of_command");
    expect(options[1]?.cardId).toBe("ring_of_flame");
    expect(options[0]?.action).toEqual({ SelectArtifact: { card_id: "banner_of_command" } });
  });

  it("extracts ResolveCrystalRollColor options", () => {
    const actions: LegalAction[] = [
      { ResolveCrystalRollColor: { color: "red" } },
      { ResolveCrystalRollColor: { color: "blue" } },
      { ResolveCrystalRollColor: { color: "white" } },
    ];

    const options = extractCrystalRollColorOptions(actions);
    expect(options.map((o) => o.color)).toEqual(["red", "blue", "white"]);
  });

  it("extracts Maze/Labyrinth path and abandon actions", () => {
    const actions: LegalAction[] = [
      { EnterMazePath: { path: "short" } },
      { EnterMazePath: { path: "long" } },
      "AbandonMazeEntry",
    ];
    const parsed = extractMazeEntryActions(actions);
    expect(parsed.pathOptions.map((o) => o.path)).toEqual(["short", "long"]);
    expect(parsed.abandonAction).toBe("AbandonMazeEntry");
  });

  it("extracts SelectReward, DisbandUnitForReward, and ForfeitUnitReward options", () => {
    const spellActions: LegalAction[] = [
      { SelectReward: { card_id: "fireball", reward_index: 0, unit_id: null } },
      { SelectReward: { card_id: "snowstorm", reward_index: 1, unit_id: null } },
    ];
    const spellParsed = extractRewardSelectionActions(spellActions);
    expect(spellParsed.cardOptions).toHaveLength(2);
    expect(spellParsed.cardOptions[0]?.cardId).toBe("fireball");
    expect(spellParsed.cardOptions[0]?.unitId).toBeNull();
    expect(spellParsed.forfeitUnitAction).toBeUndefined();

    const unitDisbandActions: LegalAction[] = [
      { DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: "herbalists" } },
      "ForfeitUnitReward",
    ];
    const unitParsed = extractRewardSelectionActions(unitDisbandActions);
    expect(unitParsed.disbandUnitOptions).toEqual([
      {
        unitInstanceId: "unit_1",
        rewardUnitId: "herbalists",
        action: { DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: "herbalists" } },
      },
    ]);
    expect(unitParsed.forfeitUnitAction).toBe("ForfeitUnitReward");
  });
});

describe("site & unit healing allocation helpers", () => {
  it("extracts site unit healing and pool unit healing legal actions", () => {
    const actions: LegalAction[] = [
      { InteractSite: { healing: 1 } },
      { HealUnitAtSite: { unit_instance_id: "u1" } },
      "SpendHealingOnHero",
      { SpendHealingOnUnit: { unit_instance_id: "u2" } },
    ];
    const info = extractSiteActions(actions);
    expect(info.canHealAtSite).toBe(true);
    expect(info.canSpendHealingFromPool).toBe(true);
    expect(info.hasSiteActions).toBe(true);
    expect(info.healOptions).toHaveLength(1);
    expect(info.healUnitSiteActions).toEqual([
      { unitInstanceId: "u1", action: { HealUnitAtSite: { unit_instance_id: "u1" } } },
    ]);
    expect(info.spendHealingHeroAction).toBe("SpendHealingOnHero");
    expect(info.spendHealingUnitActions).toEqual([
      { unitInstanceId: "u2", action: { SpendHealingOnUnit: { unit_instance_id: "u2" } } },
    ]);
  });

  it("returns official site healing costs (Village=3, Monastery=2, RefugeeCamp=null)", () => {
    expect(getSiteHealingCost(RECRUIT_SITE_VILLAGE)).toBe(3);
    expect(getSiteHealingCost(RECRUIT_SITE_MONASTERY)).toBe(2);
    expect(getSiteHealingCost("refugee_camp")).toBeNull();
    expect(getSiteHealingCost("keep")).toBeNull();
    expect(reputationInfluenceBonus(5)).toBe(2);
    expect(reputationInfluenceBonus(-3)).toBe(-1);
  });

  it("computes site healing budget including pending reputation bonus and poisoned units", () => {
    const unitLv2: ClientPlayerUnit = {
      instanceId: "u_guards",
      unitId: "utem_guardsmen",
      state: UNIT_STATE_SPENT,
      wounded: true,
      level: 2,
      woundCount: 2,
    };

    const player: ClientPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      commandTokens: 2,
      hand: [CARD_WOUND, CARD_WOUND, CARD_MARCH],
      influencePoints: 4,
      reputation: 5, // +2 pending bonus -> 6 effective influence -> 2 HP at Village
      units: [unitLv2],
      hasTakenActionThisTurn: true,
      playedCardFromHandThisTurn: true,
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });

    const budget = computeHealingBudget(player, RECRUIT_SITE_VILLAGE, [
      { InteractSite: { healing: 1 } },
      { InteractSite: { healing: 2 } },
      { HealUnitAtSite: { unit_instance_id: "u_guards" } },
    ]);

    expect(budget.mode).toBe("site");
    expect(budget.healCost).toBe(3);
    expect(budget.reputationBonusPending).toBe(2);
    expect(budget.effectiveInfluence).toBe(6);
    expect(budget.buyableHealingPoints).toBe(2);
    expect(budget.heroWoundsInHand).toBe(2);
    expect(budget.woundedUnits).toHaveLength(1);
    expect(budget.woundedUnits[0]?.isPoisoned).toBe(true);
    expect(budget.woundedUnits[0]?.woundCount).toBe(2);
    expect(budget.woundedUnits[0]?.level).toBe(2);
  });

  it("validates split hero + unit allocations and prevents over-allocation", () => {
    const unitLv2: ClientPlayerUnit = {
      instanceId: "u_guards",
      unitId: "utem_guardsmen",
      state: UNIT_STATE_READY,
      wounded: true,
      level: 2,
      woundCount: 1,
    };

    const player: ClientPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      commandTokens: 2,
      hand: [CARD_WOUND, CARD_WOUND, CARD_MARCH],
      influencePoints: 9, // 3 HP at Village
      units: [unitLv2],
      hasTakenActionThisTurn: true,
      playedCardFromHandThisTurn: true,
      isInteracting: true,
      reputationBonusAppliedThisTurn: true,
    });
    const budget = computeHealingBudget(player, RECRUIT_SITE_VILLAGE, [
      { InteractSite: { healing: 1 } },
      { HealUnitAtSite: { unit_instance_id: "u_guards" } },
    ]);

    // 1 hero wound (1 HP) + 1 level-2 unit wound (2 HP) = 3 HP (9 Inf) -> valid
    const split = evaluateHealingAllocation(budget, {
      heroWounds: 1,
      unitHeals: { u_guards: 1 },
    });
    expect(split.isValid).toBe(true);
    expect(split.canConfirm).toBe(true);
    expect(split.allocatedPoints).toBe(3);
    expect(split.remainingPoints).toBe(0);
    expect(split.influenceCost).toBe(9);

    // 2 hero wounds + 1 level-2 unit = 4 HP > 3 HP -> invalid (over-allocated)
    const over = evaluateHealingAllocation(budget, {
      heroWounds: 2,
      unitHeals: { u_guards: 1 },
    });
    expect(over.isValid).toBe(false);
    expect(over.canConfirm).toBe(false);

    // 2 wounds on a non-poisoned unit -> invalid
    const tooManyUnitWounds = evaluateHealingAllocation(budget, {
      heroWounds: 0,
      unitHeals: { u_guards: 2 },
    });
    expect(tooManyUnitWounds.isValid).toBe(false);
  });

  it("supports partial and full healing on poisoned units and combines pool + site HP", () => {
    const poisonedLv2: ClientPlayerUnit = {
      instanceId: "u_poison",
      unitId: "utem_guardsmen",
      state: UNIT_STATE_READY,
      wounded: true,
      level: 2,
      woundCount: 2,
    };

    // 1 pool HP + 6 Inf at Monastery (3 buyable HP) = 4 total HP -> enough for full 2-wound heal!
    const player: ClientPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      commandTokens: 2,
      hand: [CARD_WOUND, CARD_WOUND, CARD_MARCH],
      influencePoints: 6,
      healingPoints: 1,
      units: [poisonedLv2],
      hasTakenActionThisTurn: true,
      playedCardFromHandThisTurn: true,
      isInteracting: true,
      reputationBonusAppliedThisTurn: true,
    });
    const budget = computeHealingBudget(player, RECRUIT_SITE_MONASTERY, [
      { HealUnitAtSite: { unit_instance_id: "u_poison" } },
    ]);

    const partial = evaluateHealingAllocation(budget, {
      heroWounds: 0,
      unitHeals: { u_poison: 1 },
    });
    expect(partial.isValid).toBe(true);
    expect(partial.poolPointsUsed).toBe(1);
    expect(partial.boughtPoints).toBe(1);
    expect(partial.influenceCost).toBe(2);

    const full = evaluateHealingAllocation(budget, {
      heroWounds: 0,
      unitHeals: { u_poison: 2 },
    });
    expect(full.isValid).toBe(true);
    expect(full.allocatedPoints).toBe(4);
    expect(full.poolPointsUsed).toBe(1);
    expect(full.boughtPoints).toBe(3);
    expect(full.influenceCost).toBe(6);
  });

  it("uses pool-only mode during Resting (blocks site influence healing)", () => {
    const unitLv2: ClientPlayerUnit = {
      instanceId: "u_guards",
      unitId: "utem_guardsmen",
      state: UNIT_STATE_READY,
      wounded: true,
      level: 2,
      woundCount: 1,
    };

    const player: ClientPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      commandTokens: 2,
      hand: [CARD_WOUND, CARD_WOUND, CARD_MARCH],
      isResting: true,
      influencePoints: 10,
      healingPoints: 2,
      units: [unitLv2],
      hasTakenActionThisTurn: true,
      playedCardFromHandThisTurn: true,
      isInteracting: false,
      reputationBonusAppliedThisTurn: true,
    });
    const budget = computeHealingBudget(player, RECRUIT_SITE_VILLAGE, [
      { SpendHealingOnUnit: { unit_instance_id: "u_guards" } },
    ]);

    expect(budget.mode).toBe("pool");
    expect(budget.canHealHero).toBe(true);
    expect(budget.buyableHealingPoints).toBe(0);
    expect(budget.poolHealingPoints).toBe(2);

    const unitHeal = evaluateHealingAllocation(budget, {
      heroWounds: 0,
      unitHeals: { u_guards: 1 },
    });
    expect(unitHeal.isValid).toBe(true);
    expect(unitHeal.influenceCost).toBe(0);

    const heroHealDuringRest = evaluateHealingAllocation(budget, {
      heroWounds: 1,
      unitHeals: {},
    });
    expect(heroHealDuringRest.isValid).toBe(true);
    expect(heroHealDuringRest.poolPointsUsed).toBe(1);
    expect(heroHealDuringRest.boughtPoints).toBe(0);
    expect(heroHealDuringRest.influenceCost).toBe(0);
  });

  it("dispatches unit heals before hero wounds across sequential steps", () => {
    const initialDraft = {
      heroWounds: 1,
      unitHeals: { u_poison: 2 },
    };

    const step1 = pickNextHealingAction(initialDraft, [
      { InteractSite: { healing: 1 } },
      { SpendHealingOnUnit: { unit_instance_id: "u_poison" } },
      { HealUnitAtSite: { unit_instance_id: "u_poison" } },
    ]);
    // Prefers SpendHealingOnUnit when pool covers the unit level
    expect(step1?.action).toEqual({ SpendHealingOnUnit: { unit_instance_id: "u_poison" } });
    expect(step1?.remainingDraft).toEqual({ heroWounds: 1, unitHeals: { u_poison: 1 } });

    const step2 = pickNextHealingAction(step1!.remainingDraft, [
      { InteractSite: { healing: 1 } },
      { HealUnitAtSite: { unit_instance_id: "u_poison" } },
    ]);
    expect(step2?.action).toEqual({ HealUnitAtSite: { unit_instance_id: "u_poison" } });
    expect(step2?.remainingDraft).toEqual({ heroWounds: 1, unitHeals: {} });

    const step3 = pickNextHealingAction(step2!.remainingDraft, [
      { InteractSite: { healing: 1 } },
    ]);
    expect(step3?.action).toEqual({ InteractSite: { healing: 1 } });
    expect(step3?.remainingDraft).toEqual({ heroWounds: 0, unitHeals: {} });

    const done = pickNextHealingAction(step3!.remainingDraft, []);
    expect(done).toBeNull();
  });

  it("prefers free SpendHealingOnHero before paid InteractSite and deducts pool points for hero wounds", () => {
    const player: ClientPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      hand: [CARD_WOUND, CARD_WOUND, CARD_MARCH],
      influencePoints: 6,
      healingPoints: 1,
      isInteracting: true,
      reputationBonusAppliedThisTurn: true,
    });
    const budget = computeHealingBudget(player, RECRUIT_SITE_VILLAGE, [
      "SpendHealingOnHero",
      { InteractSite: { healing: 1 } },
      { InteractSite: { healing: 2 } },
    ]);

    const evalOne = evaluateHealingAllocation(budget, { heroWounds: 1, unitHeals: {} });
    expect(evalOne.isValid).toBe(true);
    expect(evalOne.poolPointsUsed).toBe(1);
    expect(evalOne.boughtPoints).toBe(0);
    expect(evalOne.influenceCost).toBe(0);

    const evalTwo = evaluateHealingAllocation(budget, { heroWounds: 2, unitHeals: {} });
    expect(evalTwo.isValid).toBe(true);
    expect(evalTwo.poolPointsUsed).toBe(1);
    expect(evalTwo.boughtPoints).toBe(1);
    expect(evalTwo.influenceCost).toBe(3);

    const step1 = pickNextHealingAction({ heroWounds: 2, unitHeals: {} }, [
      "SpendHealingOnHero",
      { InteractSite: { healing: 1 } },
      { InteractSite: { healing: 2 } },
    ]);
    expect(step1?.action).toBe("SpendHealingOnHero");
    expect(step1?.remainingDraft).toEqual({ heroWounds: 1, unitHeals: {} });

    const step2 = pickNextHealingAction(step1!.remainingDraft, [
      { InteractSite: { healing: 1 } },
      { InteractSite: { healing: 2 } },
    ]);
    expect(step2?.action).toEqual({ InteractSite: { healing: 1 } });
    expect(step2?.remainingDraft).toEqual({ heroWounds: 0, unitHeals: {} });
  });

  it("blocks site healing at a burned monastery even when isConquered is false", () => {
    const unit: ClientPlayerUnit = {
      instanceId: "u_peasants",
      unitId: "peasants",
      state: UNIT_STATE_READY,
      wounded: true,
      level: 1,
      woundCount: 1,
    };
    const player: ClientPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      hand: [CARD_WOUND],
      influencePoints: 10,
      reputation: 5,
      healingPoints: 1,
      units: [unit],
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });

    const budget = computeHealingBudget(
      player,
      RECRUIT_SITE_MONASTERY,
      [{ SpendHealingOnUnit: { unit_instance_id: "u_peasants" } }],
      true,
    );

    expect(budget.mode).toBe("pool");
    expect(budget.siteName).toBeNull();
    expect(budget.healCost).toBeNull();
    expect(budget.buyableHealingPoints).toBe(0);
    expect(budget.reputationBonusPending).toBe(0);
    expect(budget.effectiveInfluence).toBe(0);
    expect(budget.poolHealingPoints).toBe(1);
    expect(budget.canHealHero).toBe(true);
  });

  it("matches mk-engine commerce.rs reputation influence bonus table and X-space (-7) block", () => {
    const expectedTable: ReadonlyArray<[number, number]> = [
      [-8, -5],
      [-7, -5],
      [-6, -5],
      [-5, -3],
      [-4, -2],
      [-3, -1],
      [-2, -1],
      [-1, 0],
      [0, 0],
      [1, 0],
      [2, 1],
      [3, 1],
      [4, 2],
      [5, 2],
      [6, 3],
      [7, 5],
      [8, 5],
    ];
    for (const [rep, bonus] of expectedTable) {
      expect(reputationInfluenceBonus(rep)).toBe(bonus);
    }

    const xSpacePlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      hand: [CARD_WOUND],
      influencePoints: 12,
      reputation: -7,
      healingPoints: 2,
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });
    const budget = computeHealingBudget(xSpacePlayer, RECRUIT_SITE_VILLAGE, []);
    expect(budget.mode).toBe("pool");
    expect(budget.buyableHealingPoints).toBe(0);
    expect(budget.poolHealingPoints).toBe(2);
    expect(budget.canHealHero).toBe(true);

    // When IgnoreReputation lets healing proceed at -7, InteractSite is legal and rep bonus is 0.
    const disguisedBudget = computeHealingBudget(
      { ...xSpacePlayer, siteInteractionBlockedByReputation: false },
      RECRUIT_SITE_MONASTERY,
      [{ InteractSite: { healing: 1 } }],
    );
    expect(disguisedBudget.mode).toBe("site");
    expect(disguisedBudget.reputationBonusPending).toBe(0);
    expect(disguisedBudget.effectiveInfluence).toBe(12);
    expect(disguisedBudget.canHealHero).toBe(true);
  });

  it("allows site healing at X-space (-7) when legalActions include InteractSite (IgnoreReputation)", () => {
    const xSpaceIgnoreRepPlayer = createMinimalPlayer({
      hero: HERO_KRANG,
      hand: [CARD_WOUND, CARD_WOUND, CARD_MARCH],
      influencePoints: 6,
      reputation: -7,
      healingPoints: 0,
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });
    const budget = computeHealingBudget(xSpaceIgnoreRepPlayer, RECRUIT_SITE_VILLAGE, [
      { InteractSite: { healing: 1 } },
      { InteractSite: { healing: 2 } },
    ]);

    expect(budget.mode).toBe("site");
    expect(budget.healCost).toBe(3);
    expect(budget.reputationBonusPending).toBe(0);
    expect(budget.effectiveInfluence).toBe(6);
    expect(budget.buyableHealingPoints).toBe(2);
    expect(budget.canHealHero).toBe(true);

    const evaluation = evaluateHealingAllocation(budget, {
      heroWounds: 2,
      unitHeals: {},
    });
    expect(evaluation.isValid).toBe(true);
    expect(evaluation.canConfirm).toBe(true);
    expect(evaluation.influenceCost).toBe(6);
  });

  it("honors legal InteractSite when IgnoreReputation suppresses a negative reputation penalty", () => {
    const negativeRepIgnorePlayer = createMinimalPlayer({
      hero: HERO_KRANG,
      hand: [CARD_WOUND, CARD_MARCH],
      influencePoints: 3,
      reputation: -6, // raw penalty -5 would drop influence to 0, but IgnoreReputation sets rep to 0
      healingPoints: 0,
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });
    const budget = computeHealingBudget(negativeRepIgnorePlayer, RECRUIT_SITE_VILLAGE, [
      { InteractSite: { healing: 1 } },
    ]);

    expect(budget.mode).toBe("site");
    expect(budget.reputationBonusPending).toBe(0);
    expect(budget.effectiveInfluence).toBe(3);
    expect(budget.buyableHealingPoints).toBe(1);
    expect(budget.canHealHero).toBe(true);

    const evaluation = evaluateHealingAllocation(budget, {
      heroWounds: 1,
      unitHeals: {},
    });
    expect(evaluation.isValid).toBe(true);
    expect(evaluation.canConfirm).toBe(true);
  });

  it("honors Volkare's Camp shield bonus proven by legal InteractSite and HealUnitAtSite", () => {
    // 2 base Influence + 1 camp shield = 3 effective Influence at Village (cost 3)
    const campHeroPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      hand: [CARD_WOUND, CARD_MARCH],
      influencePoints: 2,
      reputation: 0,
      healingPoints: 0,
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });
    const heroBudget = computeHealingBudget(campHeroPlayer, RECRUIT_SITE_VILLAGE, [
      { InteractSite: { healing: 1 } },
    ]);

    expect(heroBudget.mode).toBe("site");
    expect(heroBudget.effectiveInfluence).toBe(3);
    expect(heroBudget.buyableHealingPoints).toBe(1);
    expect(heroBudget.canHealHero).toBe(true);
    expect(
      evaluateHealingAllocation(heroBudget, { heroWounds: 1, unitHeals: {} }).canConfirm,
    ).toBe(true);

    // Same camp shield bonus when healing a level-2 unit with 1 pool HP + 1 site-bought HP
    const unitLv2: ClientPlayerUnit = {
      instanceId: "u_guards",
      unitId: UNIT_UTEM_GUARDSMEN,
      state: UNIT_STATE_READY,
      wounded: true,
      level: 2,
      woundCount: 1,
    };
    const campUnitPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      hand: [CARD_MARCH],
      influencePoints: 2,
      reputation: 0,
      healingPoints: 1,
      units: [unitLv2],
      isInteracting: true,
      reputationBonusAppliedThisTurn: false,
    });
    const unitBudget = computeHealingBudget(campUnitPlayer, RECRUIT_SITE_VILLAGE, [
      { HealUnitAtSite: { unit_instance_id: "u_guards" } },
    ]);

    expect(unitBudget.mode).toBe("site");
    expect(unitBudget.effectiveInfluence).toBe(3);
    expect(unitBudget.buyableHealingPoints).toBe(1);
    expect(unitBudget.totalAvailablePoints).toBe(2);
    expect(
      evaluateHealingAllocation(unitBudget, { heroWounds: 0, unitHeals: { u_guards: 1 } })
        .canConfirm,
    ).toBe(true);
  });

  it("counts only own shields on an adjacent conquered Volkare's Camp and does not double-count after bonus is applied", () => {
    const playerAtOrigin = createMinimalPlayer({
      id: "player_0",
      hero: HERO_ARYTHEA,
      position: { q: 0, r: 0 },
      hand: [CARD_WOUND],
      influencePoints: 2,
      reputation: 0,
      isInteracting: true,
      reputationBonusAppliedThisTurn: true,
    });

    const baseState = createMinimalState({
      players: [playerAtOrigin],
      volkareCamp: {
        coord: { q: 1, r: 0 },
        level: 5,
        isConquered: true,
        pursuedHexes: {},
      },
      map: {
        hexes: {
          "1,0": {
            coord: { q: 1, r: 0 },
            terrain: TERRAIN_PLAINS,
            site: null,
            enemies: [],
            shieldTokens: ["player_0", "player_1", "player_0"],
            rampagingEnemies: [],
            tileId: "core_1",
            ruinsToken: null,
          },
          "2,0": {
            coord: { q: 2, r: 0 },
            terrain: TERRAIN_PLAINS,
            site: null,
            enemies: [],
            shieldTokens: ["player_0", "player_0"],
            rampagingEnemies: [],
            tileId: "core_1",
            ruinsToken: null,
          },
        },
        tiles: [],
        tileSlots: {},
      },
    });

    // Adjacent conquered camp counts only player_0's 2 shields (ignores player_1's shield)
    expect(getConqueredVolkareCampShieldBonus(baseState, playerAtOrigin)).toBe(2);

    // Unconquered camp gives 0
    expect(
      getConqueredVolkareCampShieldBonus(
        {
          ...baseState,
          volkareCamp: { ...baseState.volkareCamp!, isConquered: false },
        },
        playerAtOrigin,
      ),
    ).toBe(0);

    // Conquered camp at distance 2 gives 0
    expect(
      getConqueredVolkareCampShieldBonus(
        {
          ...baseState,
          volkareCamp: { ...baseState.volkareCamp!, coord: { q: 2, r: 0 } },
        },
        playerAtOrigin,
      ),
    ).toBe(0);

    // Once reputationBonusAppliedThisTurn is true, campShieldBonus is NOT added again
    const alreadyAppliedBudget = computeHealingBudget(
      playerAtOrigin,
      RECRUIT_SITE_VILLAGE,
      [],
      false,
      2,
    );
    expect(alreadyAppliedBudget.effectiveInfluence).toBe(2);
    expect(alreadyAppliedBudget.buyableHealingPoints).toBe(0);
    expect(alreadyAppliedBudget.canHealHero).toBe(false);
  });
});

describe("getEnemyDamageAssignment", () => {
  it("keeps forced unit-only Taunt redirects playable without hero option", () => {
    const actions: LegalAction[] = [
      { AssignDamageToUnit: { enemy_index: 0, attack_index: 0, unit_instance_id: "unit_st" } },
    ];
    const heroOptions = extractDamageToHeroOptions(actions);
    const unitOptions = extractDamageToUnitOptions(actions);

    const assignment = getEnemyDamageAssignment(0, heroOptions, unitOptions);
    expect(assignment).toEqual({
      enemyIndex: 0,
      attackIndex: 0,
      heroAction: undefined,
      unitActions: [
        {
          unitInstanceId: "unit_st",
          action: {
            AssignDamageToUnit: {
              enemy_index: 0,
              attack_index: 0,
              unit_instance_id: "unit_st",
            },
          },
        },
      ],
    });
  });

  it("includes both hero and matching attack unit actions when both are legal", () => {
    const actions: LegalAction[] = [
      { AssignDamageToHero: { enemy_index: 1, attack_index: 1 } },
      { AssignDamageToUnit: { enemy_index: 1, attack_index: 1, unit_instance_id: "unit_p" } },
      { AssignDamageToUnit: { enemy_index: 1, attack_index: 0, unit_instance_id: "unit_old" } },
    ];
    const heroOptions = extractDamageToHeroOptions(actions);
    const unitOptions = extractDamageToUnitOptions(actions);

    const assignment = getEnemyDamageAssignment(1, heroOptions, unitOptions);
    expect(assignment).toEqual({
      enemyIndex: 1,
      attackIndex: 1,
      heroAction: { AssignDamageToHero: { enemy_index: 1, attack_index: 1 } },
      unitActions: [
        {
          unitInstanceId: "unit_p",
          action: {
            AssignDamageToUnit: {
              enemy_index: 1,
              attack_index: 1,
              unit_instance_id: "unit_p",
            },
          },
        },
      ],
    });
  });

  it("returns hero-only assignment and null when enemy has no damage options", () => {
    const actions: LegalAction[] = [{ AssignDamageToHero: { enemy_index: 0, attack_index: 0 } }];
    const heroOptions = extractDamageToHeroOptions(actions);
    const unitOptions = extractDamageToUnitOptions(actions);

    expect(getEnemyDamageAssignment(0, heroOptions, unitOptions)).toEqual({
      enemyIndex: 0,
      attackIndex: 0,
      heroAction: { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } },
      unitActions: [],
    });
    expect(getEnemyDamageAssignment(2, heroOptions, unitOptions)).toBeNull();
  });

  it("returns null when the pending attack no longer matches expectedAttackIndex", () => {
    const actions: LegalAction[] = [
      { AssignDamageToHero: { enemy_index: 0, attack_index: 1 } },
      { AssignDamageToUnit: { enemy_index: 0, attack_index: 1, unit_instance_id: "unit_p" } },
    ];
    const heroOptions = extractDamageToHeroOptions(actions);
    const unitOptions = extractDamageToUnitOptions(actions);

    expect(getEnemyDamageAssignment(0, heroOptions, unitOptions, 0)).toBeNull();
    expect(getEnemyDamageAssignment(0, heroOptions, unitOptions, 1)?.attackIndex).toBe(1);
    expect(getEnemyDamageAssignment(0, heroOptions, unitOptions)?.attackIndex).toBe(1);
  });

  it("extracts PayThugsDamageInfluence options by unit instance ID", () => {
    const actions: LegalAction[] = [
      { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } },
      { PayThugsDamageInfluence: { unit_instance_id: "unit_thug_1" } },
      { PayThugsDamageInfluence: { unit_instance_id: "unit_thug_2" } },
    ];

    expect(extractThugsDamagePayment(actions)).toEqual([
      {
        unitInstanceId: "unit_thug_1",
        action: { PayThugsDamageInfluence: { unit_instance_id: "unit_thug_1" } },
      },
      {
        unitInstanceId: "unit_thug_2",
        action: { PayThugsDamageInfluence: { unit_instance_id: "unit_thug_2" } },
      },
    ]);
  });

  it("extracts ResolveTomeOfAllSpells and ResolveCircletOfProficiency options preserving sparse indices", () => {
    const tome2: LegalAction = { ResolveTomeOfAllSpells: { selection_index: 2 } };
    const tome4: LegalAction = { ResolveTomeOfAllSpells: { selection_index: 4 } };
    const circlet0: LegalAction = { ResolveCircletOfProficiency: { selection_index: 0 } };
    const circlet1: LegalAction = { ResolveCircletOfProficiency: { selection_index: 1 } };
    const actions: LegalAction[] = [tome2, circlet0, "Undo", tome4, circlet1];

    expect(extractTomeOfAllSpellsOptions(actions)).toEqual([
      { selectionIndex: 2, action: tome2 },
      { selectionIndex: 4, action: tome4 },
    ]);
    expect(extractCircletOfProficiencyOptions(actions)).toEqual([
      { selectionIndex: 0, action: circlet0 },
      { selectionIndex: 1, action: circlet1 },
    ]);
  });
});

describe("cooperative assault legal action extractors", () => {
  it("extracts exact ProposeCooperativeAssault, RespondToCooperativeProposal, and CancelCooperativeProposal tokens", () => {
    const propose1: LegalAction = {
      ProposeCooperativeAssault: {
        hex_coord: { q: 2, r: 0 },
        invited_player_idxs: [1],
        distribution: [
          [0, 2],
          [1, 1],
        ],
      },
    };
    const propose2: LegalAction = {
      ProposeCooperativeAssault: {
        hex_coord: { q: 2, r: 0 },
        invited_player_idxs: [1],
        distribution: [
          [0, 1],
          [1, 2],
        ],
      },
    };
    const accept: LegalAction = { RespondToCooperativeProposal: { accept: true } };
    const decline: LegalAction = { RespondToCooperativeProposal: { accept: false } };
    const cancel: LegalAction = "CancelCooperativeProposal";

    const proposeExtracted = extractCooperativeAssaultActions(["EndTurn", propose1, propose2]);
    expect(proposeExtracted.proposeOptions).toHaveLength(2);
    expect(proposeExtracted.proposeOptions[0]?.action).toBe(propose1);
    expect(proposeExtracted.proposeOptions[1]?.action).toBe(propose2);
    expect(proposeExtracted.acceptAction).toBeUndefined();
    expect(proposeExtracted.declineAction).toBeUndefined();
    expect(proposeExtracted.cancelAction).toBeUndefined();

    const respondExtracted = extractCooperativeAssaultActions([accept, decline]);
    expect(respondExtracted.proposeOptions).toEqual([]);
    expect(respondExtracted.acceptAction).toBe(accept);
    expect(respondExtracted.declineAction).toBe(decline);
    expect(respondExtracted.cancelAction).toBeUndefined();

    const cancelExtracted = extractCooperativeAssaultActions([cancel, "EndTurn"]);
    expect(cancelExtracted.cancelAction).toBe(cancel);
  });

  it("validates responder eligibility strictly against proposal, viewerPlayerId, and legalActions", () => {
    const accept: LegalAction = { RespondToCooperativeProposal: { accept: true } };
    const decline: LegalAction = { RespondToCooperativeProposal: { accept: false } };
    const baseProposal: NonNullable<ClientGameState["pendingCooperativeAssault"]> = {
      initiatorId: "player_0",
      initiatorIdx: 0,
      hexCoord: { q: 2, r: 0 },
      cityColor: CITY_COLOR_BLUE,
      invitedPlayerIds: ["player_1", "player_2"],
      invitedPlayerIdxs: [1, 2],
      distribution: [
        { playerId: "player_0", playerIdx: 0, enemyCount: 1 },
        { playerId: "player_1", playerIdx: 1, enemyCount: 1 },
        { playerId: "player_2", playerIdx: 2, enemyCount: 1 },
      ],
      acceptedPlayerIds: ["player_2"],
      acceptedPlayerIdxs: [2],
    };
    const state = createMinimalState({
      turnOrder: ["player_0", "player_1", "player_2", "player_3"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_1",
      players: [
        createMinimalPlayer({ id: "player_0" }),
        createMinimalPlayer({ id: "player_1" }),
        createMinimalPlayer({ id: "player_2" }),
        createMinimalPlayer({ id: "player_3" }),
      ],
      pendingCooperativeAssault: baseProposal,
    });

    expect(isCooperativeAssaultResponder(state, "player_1", [accept, decline])).toBe(true);
    // Initiator is never a responder even if response tokens were injected
    expect(isCooperativeAssaultResponder({ ...state, viewerPlayerId: "player_0" }, "player_0", [accept])).toBe(false);
    // Unmasked initiator exclusion: even if initiator id appears in invitedPlayerIds, initiator cannot respond
    expect(
      isCooperativeAssaultResponder(
        {
          ...state,
          viewerPlayerId: "player_0",
          pendingCooperativeAssault: {
            ...baseProposal,
            invitedPlayerIds: ["player_0", "player_1", "player_2"],
            invitedPlayerIdxs: [0, 1, 2],
          },
        },
        "player_0",
        [accept, decline],
      ),
    ).toBe(false);
    // Already-accepted invitee cannot respond again
    expect(isCooperativeAssaultResponder({ ...state, viewerPlayerId: "player_2" }, "player_2", [accept])).toBe(false);
    // Non-initiator, uninvited player with matching viewerPlayerId and response actions is excluded
    expect(
      isCooperativeAssaultResponder({ ...state, viewerPlayerId: "player_3" }, "player_3", [accept, decline]),
    ).toBe(false);
    // Mismatched viewerPlayerId blocks submission under wrong player
    expect(isCooperativeAssaultResponder({ ...state, viewerPlayerId: "player_0" }, "player_1", [accept])).toBe(false);
    // Requires at least one RespondToCooperativeProposal legal action
    expect(isCooperativeAssaultResponder(state, "player_1", ["EndTurn"])).toBe(false);
    // Active combat suppresses cooperative responder gating even when proposal and response actions are present
    const activeCombat: ClientCombatState = {
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [],
      woundsThisCombat: 0,
      fameGained: 0,
      isAtFortifiedSite: true,
      isWallFortified: false,
      declaredAttackTargets: null,
      declaredAttackType: null,
      declaredAttackArmorNeeded: null,
      isCombatWon: false,
      isGhostlyAttack: false,
      unitsAllowed: true,
    };
    expect(
      isCooperativeAssaultResponder({ ...state, combat: activeCombat }, "player_1", [accept, decline]),
    ).toBe(false);
  });
});

describe("terrain and hex cost reduction legal action extractors", () => {
  it("extracts ResolveHexCostReduction targets in order with exact action references", () => {
    const hexA: LegalAction = { ResolveHexCostReduction: { coordinate: { q: 1, r: 0 } } };
    const hexB: LegalAction = { ResolveHexCostReduction: { coordinate: { q: 0, r: -1 } } };
    const terrainAction: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_FOREST } };

    const extracted = extractHexCostReductionTargets(["Undo", hexA, terrainAction, hexB, "EndTurn"]);
    expect(extracted).toHaveLength(2);
    expect(extracted[0]?.coordinate).toEqual({ q: 1, r: 0 });
    expect(extracted[0]?.action).toBe(hexA);
    expect(extracted[1]?.coordinate).toEqual({ q: 0, r: -1 });
    expect(extracted[1]?.action).toBe(hexB);
  });

  it("extracts ResolveTerrainCostReduction options in order with exact action references", () => {
    const plains: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_PLAINS } };
    const forest: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_FOREST } };
    const desert: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_DESERT } };
    const hexAction: LegalAction = { ResolveHexCostReduction: { coordinate: { q: 1, r: 0 } } };

    const extracted = extractTerrainCostReductionOptions([hexAction, plains, "Undo", forest, desert]);
    expect(extracted).toHaveLength(3);
    expect(extracted.map((entry) => entry.terrain)).toEqual([
      TERRAIN_PLAINS,
      TERRAIN_FOREST,
      TERRAIN_DESERT,
    ]);
    expect(extracted[0]?.action).toBe(plains);
    expect(extracted[1]?.action).toBe(forest);
    expect(extracted[2]?.action).toBe(desert);
  });
});

describe("multi-hex rampaging challenge helpers", () => {
  it("extracts both ChallengeRampaging and AddRampagingHex in extractChallengeTargets", () => {
    const challenge: LegalAction = { ChallengeRampaging: { hex: { q: 1, r: 0 } } };
    const add: LegalAction = { AddRampagingHex: { hex: { q: 2, r: -1 } } };
    const confirm: LegalAction = "ConfirmRampagingChallenge";

    const extracted = extractChallengeTargets([challenge, add, confirm, "Undo"]);
    expect(extracted).toHaveLength(2);
    expect(extracted[0]).toEqual({ hex: { q: 1, r: 0 }, action: challenge });
    expect(extracted[1]).toEqual({ hex: { q: 2, r: -1 }, action: add });
  });

  it("extracts AddRampagingHex targets and ConfirmRampagingChallenge separately", () => {
    const addA: LegalAction = { AddRampagingHex: { hex: { q: 0, r: -1 } } };
    const addB: LegalAction = { AddRampagingHex: { hex: { q: 1, r: 0 } } };
    const confirm: LegalAction = "ConfirmRampagingChallenge";

    expect(extractAddRampagingHexTargets([addA, confirm, addB, "Undo"])).toEqual([
      { hex: { q: 0, r: -1 }, action: addA },
      { hex: { q: 1, r: 0 }, action: addB },
    ]);
    expect(extractConfirmRampagingChallenge([addA, confirm])).toBe(confirm);
    expect(extractConfirmRampagingChallenge([addA, "Undo"])).toBeUndefined();
    expect(PENDING_KIND_CHALLENGE_RAMPAGING_SELECTION).toBe("challenge_rampaging_selection");
  });
});

describe("Pursuit legal action helpers", () => {
  it("extracts ResolvePursuitMove targets and EndMovement turn option", () => {
    const moveA: LegalAction = { ResolvePursuitMove: { target: { q: -1, r: 1 } } };
    const moveB: LegalAction = { ResolvePursuitMove: { target: { q: 1, r: 1 } } };

    expect(extractPursuitMoveTargets(["Undo", moveA, "EndMovement", moveB])).toEqual([
      { target: { q: -1, r: 1 }, action: moveA },
      { target: { q: 1, r: 1 }, action: moveB },
    ]);
    const turnOptions = extractTurnOptions(["Undo", "EndMovement"]);
    expect(turnOptions.canEndMovement).toBe(true);
    expect(turnOptions.endMovementAction).toBe("EndMovement");
    expect(PENDING_KIND_PURSUIT_MOVE_CHOICE).toBe("pursuit_move_choice");
  });
});

describe("Control Over the Offers legal action helpers", () => {
  it("extracts ResolveControlOverOffers options and exports pending kind constant", () => {
    const none: LegalAction = {
      ResolveControlOverOffers: { remove_middle_aa: false, remove_middle_spell: false },
    };
    const aaOnly: LegalAction = {
      ResolveControlOverOffers: { remove_middle_aa: true, remove_middle_spell: false },
    };
    expect(extractControlOverOffersOptions(["Undo", none, aaOnly])).toEqual([
      { removeMiddleAa: false, removeMiddleSpell: false, action: none },
      { removeMiddleAa: true, removeMiddleSpell: false, action: aaOnly },
    ]);
    expect(PENDING_KIND_CONTROL_OVER_OFFERS).toBe("control_over_offers");
  });
});

describe("Volkare cooperative combat active participant selector", () => {
  const baseCoop = (): NonNullable<ClientGameState["pendingVolkareCoop"]> => ({
    mode: "assault",
    phase: "proposing",
    volkareCoord: { q: 1, r: 0 },
    proposerId: "player_0",
    proposerIdx: 0,
    eligibleDefenderIds: ["player_0", "player_1"],
    invitedPlayerIds: ["player_1"],
    distribution: [],
    acceptedPlayerIds: [],
    participants: [],
    activeParticipantId: "player_1",
  });

  it("identifies active participants across proposing, awaiting_responses, pre_move, awaiting_attention, and in_combat", () => {
    const proposingState = createMinimalState({
      viewerPlayerId: "player_0",
      pendingVolkareCoop: { ...baseCoop(), phase: "proposing" },
    });
    expect(isVolkareCoopActiveParticipant(proposingState, "player_0", ["DeclineVolkareCoopDefense"])).toBe(true);
    expect(isVolkareCoopActiveParticipant(proposingState, "player_1", ["DeclineVolkareCoopDefense"])).toBe(false);

    const awaitingState = createMinimalState({
      viewerPlayerId: "player_1",
      pendingVolkareCoop: { ...baseCoop(), phase: "awaiting_responses" },
    });
    expect(isVolkareCoopActiveParticipant(awaitingState, "player_1", [{ RespondToVolkareCoop: { accept: true } }])).toBe(true);
    expect(isVolkareCoopActiveParticipant(awaitingState, "player_1", ["Undo"])).toBe(false);

    const preMoveState = createMinimalState({
      viewerPlayerId: "player_1",
      pendingVolkareCoop: { ...baseCoop(), phase: "pre_move" },
    });
    expect(isVolkareCoopActiveParticipant(preMoveState, "player_1", [{ Move: { target: { q: 1, r: 0 }, cost: 2 } }])).toBe(true);
    expect(isVolkareCoopActiveParticipant(preMoveState, "player_0", [{ Move: { target: { q: 1, r: 0 }, cost: 2 } }])).toBe(false);

    const attentionState = createMinimalState({
      viewerPlayerId: "player_1",
      pendingVolkareCoop: { ...baseCoop(), mode: "defense", phase: "awaiting_attention" },
    });
    expect(isVolkareCoopActiveParticipant(attentionState, "player_1", [{ ResolveVolkareAttack: { decision: "face_volkare_limited" } }])).toBe(true);

    const inCombatState = createMinimalState({
      viewerPlayerId: "player_1",
      combat: {} as ClientCombatState,
      pendingVolkareCoop: { ...baseCoop(), mode: "defense", phase: "in_combat" },
    });
    expect(isVolkareCoopActiveParticipant(inCombatState, "player_1", ["EndCombatPhase"])).toBe(true);
    expect(isVolkareCoopActiveParticipant(inCombatState, "player_0", ["EndCombatPhase"])).toBe(false);
  });

  it("extracts exact Volkare cooperative proposal, response, cancel, and decline-defense actions", () => {
    const proposeA: LegalAction = {
      [ACTION_PROPOSE_VOLKARE_COOP]: {
        invited_player_idxs: [1],
        distribution: [
          { playerIdx: 0, eliteCount: 1, commonCount: 1 },
          { playerIdx: 1, eliteCount: 1, commonCount: 2 },
        ],
      },
    };
    const proposeB: LegalAction = {
      [ACTION_PROPOSE_VOLKARE_COOP]: {
        invited_player_idxs: [1, 2],
        distribution: [
          { playerIdx: 0, eliteCount: 1, commonCount: 0 },
          { playerIdx: 1, eliteCount: 1, commonCount: 1 },
          { playerIdx: 2, eliteCount: 0, commonCount: 2 },
        ],
      },
    };
    const accept: LegalAction = { [ACTION_RESPOND_TO_VOLKARE_COOP]: { accept: true } };
    const decline: LegalAction = { [ACTION_RESPOND_TO_VOLKARE_COOP]: { accept: false } };

    const extracted = extractVolkareCoopActions([
      "EndTurn",
      proposeA,
      accept,
      ACTION_CANCEL_VOLKARE_COOP,
      proposeB,
      decline,
      ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
      "Undo",
    ]);

    expect(extracted.proposeOptions).toHaveLength(2);
    expect(extracted.proposeOptions[0]?.invitedPlayerIdxs).toEqual([1]);
    expect(extracted.proposeOptions[0]?.action).toBe(proposeA);
    expect(extracted.proposeOptions[1]?.invitedPlayerIdxs).toEqual([1, 2]);
    expect(extracted.proposeOptions[1]?.action).toBe(proposeB);
    expect(extracted.acceptAction).toBe(accept);
    expect(extracted.declineAction).toBe(decline);
    expect(extracted.cancelAction).toBe(ACTION_CANCEL_VOLKARE_COOP);
    expect(extracted.declineDefenseAction).toBe(ACTION_DECLINE_VOLKARE_COOP_DEFENSE);
  });

  it("extracts ResolveInitialAaDraft and ResolveDraftedAaInsert options", () => {
    const actions: LegalAction[] = [
      { ResolveInitialAaDraft: { selection_index: 0 } },
      { ResolveInitialAaDraft: { selection_index: 2 } },
      { ResolveDraftedAaInsert: { selection_index: 1 } },
      "Undo",
    ];
    expect(extractInitialAaDraftOptions(actions).map((o) => o.selectionIndex)).toEqual([0, 2]);
    expect(extractDraftedAaInsertOptions(actions).map((o) => o.selectionIndex)).toEqual([1]);
  });
});
