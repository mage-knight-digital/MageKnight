import { describe, expect, it } from "bun:test";
import {
  UNIT_FORESTERS,
  UNIT_GUARDIAN_GOLEMS,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_STATE_SPENT,
} from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
  TEST_CARD_REFRESHING_WALK,
} from "../../../../__tests__/helpers/clientStateFixtures";
import {
  PENDING_KIND_SITE_REWARD_CHOICE,
  type ClientPendingInfo,
  type ClientPlayerUnit,
  type LegalAction,
  type UnitId,
} from "../../../rust/types";
import {
  buildOfferPaneCards,
  buildUnitRewardViewModel,
  isUnitRewardActive,
  OFFER_PANE_ADVANCED_ACTIONS,
  OFFER_PANE_SPELLS,
  OFFER_PANE_UNITS,
} from "../offerViewModel";

function siteRewardPending(): ClientPendingInfo {
  return {
    kind: PENDING_KIND_SITE_REWARD_CHOICE,
    label: "Choose your reward",
    options: [],
  };
}

function makeUnit(
  instanceId: string,
  unitId: UnitId,
  overrides: Partial<ClientPlayerUnit> = {},
): ClientPlayerUnit {
  return {
    instanceId,
    unitId,
    level: 1,
    state: UNIT_STATE_READY,
    wounded: false,
    woundCount: 0,
    ...overrides,
  };
}

describe("offerViewModel", () => {
  describe("isUnitRewardActive", () => {
    it("is true for direct unit reward, disband unit reward, and forfeit-only unit reward", () => {
      const player = createMinimalPlayer({ pending: siteRewardPending() });
      const directAction: LegalAction = {
        SelectReward: { card_id: UNIT_PEASANTS, reward_index: 0, unit_id: UNIT_PEASANTS },
      };
      const disbandAction: LegalAction = {
        DisbandUnitForReward: { unit_instance_id: "u1", reward_unit_id: UNIT_PEASANTS },
      };

      expect(isUnitRewardActive(player, [directAction, "ForfeitUnitReward"])).toBe(true);
      expect(isUnitRewardActive(player, [disbandAction, "ForfeitUnitReward"])).toBe(true);
      expect(isUnitRewardActive(player, ["ForfeitUnitReward"])).toBe(true);
    });

    it("is false for spell/AA reward, missing pending, or non-site-reward pending", () => {
      const spellAction: LegalAction = {
        SelectReward: { card_id: "fireball", reward_index: 0, unit_id: null },
      };
      const playerWithReward = createMinimalPlayer({ pending: siteRewardPending() });
      const playerNoPending = createMinimalPlayer({ pending: null });
      const playerArtifact = createMinimalPlayer({
        pending: { ...siteRewardPending(), kind: "artifact_selection" },
      });

      expect(isUnitRewardActive(playerWithReward, [spellAction])).toBe(false);
      expect(isUnitRewardActive(playerWithReward, [])).toBe(false);
      expect(isUnitRewardActive(playerNoPending, ["ForfeitUnitReward"])).toBe(false);
      expect(isUnitRewardActive(playerArtifact, ["ForfeitUnitReward"])).toBe(false);
      expect(isUnitRewardActive(null, ["ForfeitUnitReward"])).toBe(false);
    });
  });

  describe("buildUnitRewardViewModel & buildOfferPaneCards", () => {
    it("handles direct free unit recruit with Select (Free) and no disband strip", () => {
      const player = createMinimalPlayer({ pending: siteRewardPending() });
      const rewardPeasants: LegalAction = {
        SelectReward: { card_id: UNIT_PEASANTS, reward_index: 0, unit_id: UNIT_PEASANTS },
      };
      const rewardForester: LegalAction = {
        SelectReward: { card_id: UNIT_FORESTERS, reward_index: 1, unit_id: UNIT_FORESTERS },
      };
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_PEASANTS, UNIT_FORESTERS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });
      const actions: LegalAction[] = [rewardPeasants, rewardForester, "ForfeitUnitReward"];
      const model = buildUnitRewardViewModel(player, actions, null);

      expect(model).toMatchObject({
        isActive: true,
        requiresDisband: false,
        hasNoEligibleDisband: false,
        effectiveDisbandUnitId: null,
        disbandUnits: [],
        banner: {
          title: "Unit Reward — Recruit 1 Unit (Free)",
          subtitle: "No influence cost — select a unit from the offer or forfeit.",
        },
        forfeitAction: "ForfeitUnitReward",
      });

      const sent: LegalAction[] = [];
      const cards = buildOfferPaneCards(OFFER_PANE_UNITS, state, actions, (a) => sent.push(a));
      expect(cards).toHaveLength(2);
      expect(cards[0]?.canAcquire).toBe(true);
      expect(cards[0]?.acquireLabel).toBe("Select (Free)");
      expect(cards[1]?.canAcquire).toBe(true);
      expect(cards[1]?.acquireLabel).toBe("Select (Free)");
      cards[1]?.onAcquire?.();
      expect(sent).toEqual([rewardForester]);
    });

    it("handles command-limit disband flow and Bonds of Loyalty protection", () => {
      const bondsUnit = makeUnit("u_bonds", UNIT_GUARDIAN_GOLEMS, {
        state: UNIT_STATE_SPENT,
        wounded: true,
        woundCount: 1,
      });
      const regularUnit = makeUnit("u_peasants", UNIT_PEASANTS);
      const player = createMinimalPlayer({
        commandTokens: 2,
        units: [bondsUnit, regularUnit],
        pending: siteRewardPending(),
      });
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_FORESTERS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });
      // Engine omits DisbandUnitForReward for Bonds unit u_bonds.
      const disbandRegular: LegalAction = {
        DisbandUnitForReward: { unit_instance_id: "u_peasants", reward_unit_id: UNIT_FORESTERS },
      };
      const actions: LegalAction[] = [disbandRegular, "ForfeitUnitReward"];

      // Before choosing a unit to disband (or with a stale/Bonds ID)
      const before = buildUnitRewardViewModel(player, actions, "u_bonds");
      expect(before.isActive).toBe(true);
      expect(before.requiresDisband).toBe(true);
      expect(before.hasNoEligibleDisband).toBe(false);
      expect(before.effectiveDisbandUnitId).toBeNull();
      expect(before.banner.title).toBe("Unit Reward — Command Limit Full");
      expect(before.disbandUnits).toEqual([
        {
          instanceId: "u_bonds",
          unitId: UNIT_GUARDIAN_GOLEMS,
          isElite: false,
          isWounded: true,
          isReady: false,
          isDisbandable: false,
          isSelected: false,
          statusLabel: "Bonds (Protected)",
        },
        {
          instanceId: "u_peasants",
          unitId: UNIT_PEASANTS,
          isElite: false,
          isWounded: false,
          isReady: true,
          isDisbandable: true,
          isSelected: false,
          statusLabel: undefined,
        },
      ]);

      const cardsBefore = buildOfferPaneCards(OFFER_PANE_UNITS, state, actions, () => {}, "u_bonds");
      expect(cardsBefore[0]).toMatchObject({
        id: UNIT_FORESTERS,
        canAcquire: false,
        acquireLabel: "Disband first",
      });
      expect(cardsBefore[0]?.onAcquire).toBeUndefined();

      // After choosing the eligible regular unit
      const after = buildUnitRewardViewModel(player, actions, "u_peasants");
      expect(after.effectiveDisbandUnitId).toBe("u_peasants");
      expect(after.disbandUnits[1]?.isSelected).toBe(true);
      expect(after.banner).toEqual({
        title: "Unit Reward — Disband & Recruit (Free)",
        subtitle: "Disbanding Peasants — select a reward unit from the offer.",
      });

      const sent: LegalAction[] = [];
      const cardsAfter = buildOfferPaneCards(
        OFFER_PANE_UNITS,
        state,
        actions,
        (a) => sent.push(a),
        "u_peasants",
      );
      expect(cardsAfter[0]).toMatchObject({
        id: UNIT_FORESTERS,
        canAcquire: true,
        acquireLabel: "Replace (Free)",
      });
      cardsAfter[0]?.onAcquire?.();
      expect(sent).toEqual([disbandRegular]);
    });

    it("handles command limit = 1 with only a Bonds of Loyalty unit owned (forfeit-only)", () => {
      const bondsUnit = makeUnit("u_bonds", UNIT_PEASANTS);
      const player = createMinimalPlayer({
        commandTokens: 1,
        units: [bondsUnit],
        pending: siteRewardPending(),
      });
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_FORESTERS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });
      const actions: LegalAction[] = ["ForfeitUnitReward"];

      const model = buildUnitRewardViewModel(player, actions, "u_bonds");
      expect(model).toMatchObject({
        isActive: true,
        requiresDisband: true,
        hasNoEligibleDisband: true,
        effectiveDisbandUnitId: null,
        forfeitAction: "ForfeitUnitReward",
        banner: {
          title: "Unit Reward — Cannot Disband",
          subtitle:
            "Command limit full and no eligible unit can be disbanded. Forfeit the reward to continue.",
        },
      });
      expect(model.disbandUnits).toEqual([
        {
          instanceId: "u_bonds",
          unitId: UNIT_PEASANTS,
          isElite: false,
          isWounded: false,
          isReady: true,
          isDisbandable: false,
          isSelected: false,
          statusLabel: "Bonds (Protected)",
        },
      ]);

      const cards = buildOfferPaneCards(OFFER_PANE_UNITS, state, actions, () => {});
      expect(cards[0]).toMatchObject({
        id: UNIT_FORESTERS,
        canAcquire: false,
        acquireLabel: "Unavailable",
      });
      expect(cards[0]?.onAcquire).toBeUndefined();
    });

    it("pairs duplicate unit IDs in the offer by rewardIndex during direct reward selection", () => {
      const player = createMinimalPlayer({ pending: siteRewardPending() });
      const rewardSlot1: LegalAction = {
        SelectReward: { card_id: UNIT_PEASANTS, reward_index: 1, unit_id: UNIT_PEASANTS },
      };
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_PEASANTS, UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });

      const sent: LegalAction[] = [];
      const cards = buildOfferPaneCards(
        OFFER_PANE_UNITS,
        state,
        [rewardSlot1],
        (a) => sent.push(a),
      );
      cards[1]?.onAcquire?.();
      expect(sent).toEqual([rewardSlot1]);
    });

    it("preserves normal recruitment and purchase labels when no unit reward is active", () => {
      const player = createMinimalPlayer({ pending: null });
      const recruit: LegalAction = {
        RecruitUnit: { unit_id: UNIT_PEASANTS, offer_index: 0, influence_cost: 4 },
      };
      const buySpell: LegalAction = {
        BuySpell: { card_id: "fireball", offer_index: 0, mana_color: "red" },
      };
      const buyCityAA: LegalAction = {
        BuyCityAdvancedAction: { card_id: "ambush", offer_index: 0 },
      };
      const learnMonastery: LegalAction = {
        LearnAdvancedAction: { card_id: TEST_CARD_REFRESHING_WALK, offer_index: 0 },
      };
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_PEASANTS],
          spells: ["fireball"],
          advancedActions: ["ambush"],
          monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK],
        },
      });
      const actions: LegalAction[] = [recruit, buySpell, buyCityAA, learnMonastery];

      expect(buildUnitRewardViewModel(player, actions, null).isActive).toBe(false);

      const unitCards = buildOfferPaneCards(OFFER_PANE_UNITS, state, actions, () => {});
      expect(unitCards[0]?.acquireLabel).toBe("Recruit for 4 Influence");
      expect(unitCards[1]?.acquireLabel).toBe("Learn for 6 Influence");

      const spellCards = buildOfferPaneCards(OFFER_PANE_SPELLS, state, actions, () => {});
      expect(spellCards[0]?.acquireLabel).toBe("Buy for 7 Influence and red mana");

      const aaCards = buildOfferPaneCards(OFFER_PANE_ADVANCED_ACTIONS, state, actions, () => {});
      expect(aaCards[0]?.acquireLabel).toBe("Learn for 6 Influence");
    });

    it("surfaces dual Normal vs Bonds recruitment options and Bonds-only labels cleanly", () => {
      const player = createMinimalPlayer({ pending: null });
      const normalForesters: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_FORESTERS,
          offer_index: 0,
          influence_cost: 5,
          use_bonds_of_loyalty: false,
        },
      };
      const bondsForesters: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_FORESTERS,
          offer_index: 0,
          influence_cost: 0,
          use_bonds_of_loyalty: true,
        },
      };
      const bondsOnlyPeasants: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_PEASANTS,
          offer_index: 1,
          influence_cost: 0,
          use_bonds_of_loyalty: true,
        },
      };
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_FORESTERS, UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });

      const sent: LegalAction[] = [];
      const cards = buildOfferPaneCards(
        OFFER_PANE_UNITS,
        state,
        [normalForesters, bondsForesters, bondsOnlyPeasants],
        (a) => sent.push(a),
      );

      expect(cards[0]).toMatchObject({
        id: UNIT_FORESTERS,
        canAcquire: true,
        acquireLabel: "Recruit: 0 (Bonds) / 5 Inf",
      });
      expect(cards[0]?.recruitSlotOptions?.map((o) => o.action)).toEqual([
        normalForesters,
        bondsForesters,
      ]);
      expect(cards[0]?.onAcquire).toBeUndefined();

      expect(cards[1]).toMatchObject({
        id: UNIT_PEASANTS,
        canAcquire: true,
        acquireLabel: "Recruit for 0 Influence (Bonds)",
      });
      expect(cards[1]?.recruitSlotOptions).toBeUndefined();
      cards[1]?.onAcquire?.();
      expect(sent).toEqual([bondsOnlyPeasants]);
    });

    it("surfaces optional -1 Rep recruit discount alongside full-price and as single option", () => {
      const player = createMinimalPlayer({ pending: null });
      const fullForesters: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_FORESTERS,
          offer_index: 0,
          influence_cost: 5,
          use_bonds_of_loyalty: false,
        },
      };
      const discountedForesters: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_FORESTERS,
          offer_index: 0,
          influence_cost: 3,
          use_bonds_of_loyalty: false,
          discount_reputation_penalty: -1,
        },
      };
      const discountedOnlyPeasants: LegalAction = {
        RecruitUnit: {
          unit_id: UNIT_PEASANTS,
          offer_index: 1,
          influence_cost: 2,
          use_bonds_of_loyalty: false,
          discount_reputation_penalty: -1,
        },
      };
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_FORESTERS, UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
      });

      const cards = buildOfferPaneCards(
        OFFER_PANE_UNITS,
        state,
        [fullForesters, discountedForesters, discountedOnlyPeasants],
        () => {},
      );

      expect(cards[0]).toMatchObject({
        id: UNIT_FORESTERS,
        canAcquire: true,
        acquireLabel: "Recruit: 5 Inf / 3 (-1 Rep)",
      });
      expect(cards[0]?.recruitSlotOptions?.map((o) => o.action)).toEqual([
        fullForesters,
        discountedForesters,
      ]);

      expect(cards[1]).toMatchObject({
        id: UNIT_PEASANTS,
        canAcquire: true,
        acquireLabel: "Recruit for 2 Influence (-1 Rep)",
      });
      expect(cards[1]?.recruitSlotOptions).toBeUndefined();
    });

    it("surfaces LearningDiscount Discard/Hand labels on non-site hexes and coexists with Green City", () => {
      const player = createMinimalPlayer({ pending: null });
      const learnDiscard: LegalAction = {
        BuyLearningAdvancedAction: {
          card_id: "agility",
          offer_index: 0,
          destination: "discard",
        },
      };
      const learnHand: LegalAction = {
        BuyLearningAdvancedAction: {
          card_id: "ambush",
          offer_index: 1,
          destination: "hand",
        },
      };
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [],
          spells: [],
          advancedActions: ["agility", "ambush"],
          monasteryAdvancedActions: [],
        },
      });
      const sent: LegalAction[] = [];
      const aaCards = buildOfferPaneCards(
        OFFER_PANE_ADVANCED_ACTIONS,
        state,
        [learnDiscard, learnHand],
        (a) => sent.push(a),
      );

      expect(aaCards[0]).toMatchObject({
        id: "agility",
        canAcquire: true,
        acquireLabel: "Learn for 6 Influence (Discard)",
      });
      expect(aaCards[0]?.acquireOptions).toBeUndefined();
      aaCards[0]?.onAcquire?.();

      expect(aaCards[1]).toMatchObject({
        id: "ambush",
        canAcquire: true,
        acquireLabel: "Learn for 9 Influence (Hand)",
      });
      expect(aaCards[1]?.acquireOptions).toBeUndefined();
      aaCards[1]?.onAcquire?.();
      expect(sent).toEqual([learnDiscard, learnHand]);

      // Coexistence: Green City + Learning Discard + Learning Hand on the same offer card.
      const buyCity: LegalAction = {
        BuyCityAdvancedAction: { card_id: "agility", offer_index: 0 },
      };
      const learnHandSlot0: LegalAction = {
        BuyLearningAdvancedAction: {
          card_id: "agility",
          offer_index: 0,
          destination: "hand",
        },
      };
      const combined = buildOfferPaneCards(
        OFFER_PANE_ADVANCED_ACTIONS,
        state,
        [buyCity, learnDiscard, learnHandSlot0],
        () => {},
      );
      expect(combined[0]).toMatchObject({
        id: "agility",
        canAcquire: true,
        acquireLabel: "Learn: 6 (City) / 6 (Discard) / 9 (Hand)",
      });
      expect(combined[0]?.acquireOptions?.map((o) => o.action)).toEqual([
        buyCity,
        learnDiscard,
        learnHandSlot0,
      ]);
      expect(combined[0]?.onAcquire).toBeUndefined();
    });
  });
});
