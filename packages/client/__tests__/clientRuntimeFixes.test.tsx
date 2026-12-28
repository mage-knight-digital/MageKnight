import { describe, expect, it } from "bun:test";
import {
  UNITS,
  UNIT_FIRE_MAGES,
  UNIT_HEROES,
  UNIT_HERO_BLUE,
  UNIT_ICE_GOLEMS,
  UNIT_ICE_MAGES,
  UNIT_PEASANTS,
  UNIT_UTEM_CROSSBOWMEN,
  UNIT_UTEM_SWORDSMEN,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import {
  UnitAbilityMenu,
  buildUnitAbilityItems,
} from "../src/components/Hand/UnitAbilityMenu";
import { OFFER_PANE_UNITS, OfferView } from "../src/components/OfferView";
import { buildOfferPaneCards } from "../src/components/OfferView/offerViewModel";
import {
  NOTIFICATION_DARKNESS_FALLEN,
  NOTIFICATION_ROUND_END,
  NOTIFICATION_TURN_CHANGE,
  deriveTurnNotification,
} from "../src/contexts/TurnNotificationContext";
import {
  RUST_EVENT_DARKNESS_CHECK,
  RUST_EVENT_ROUND_ENDED,
  RUST_EVENT_TURN_STARTED,
} from "../src/rust";
import type {
  ClientCombatEnemy,
  ClientCombatState,
  ClientGameState,
  ClientPlayer,
  LegalAction,
} from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_CARD_CRYSTAL_MASTERY,
  TEST_CARD_REFRESHING_WALK,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

describe("issue #1212 client runtime bug fixes", () => {
  it("aligns shared UNITS ability slots with Rust ability_index and renders UnitAbilityMenu buttons", () => {
    expect(UNITS[UNIT_UTEM_CROSSBOWMEN].abilities).toHaveLength(3);
    expect(UNITS[UNIT_UTEM_SWORDSMEN].abilities).toHaveLength(3);
    expect(UNITS[UNIT_ICE_GOLEMS].abilities).toHaveLength(3);
    expect(UNITS[UNIT_FIRE_MAGES].abilities).toHaveLength(4);
    expect(UNITS[UNIT_FIRE_MAGES].armor).toBe(4);
    expect(UNITS[UNIT_ICE_MAGES].abilities).toHaveLength(4);
    expect(UNITS[UNIT_HEROES].abilities).toHaveLength(3);
    expect(UNITS[UNIT_HERO_BLUE].abilities).toHaveLength(4);

    const activateAction: LegalAction = {
      ActivateUnit: { unit_instance_id: "unit_0", ability_index: 2 },
    };
    const items = buildUnitAbilityItems(UNIT_UTEM_CROSSBOWMEN, [
      { abilityIndex: 2, action: activateAction },
    ]);
    expect(items).toHaveLength(3);
    expect(items[0]?.name).toBe("Attack");
    expect(items[0]?.canActivate).toBe(false);
    expect(items[1]?.name).toBe("Block");
    expect(items[1]?.canActivate).toBe(false);
    expect(items[2]?.name).toBe("Ranged Attack");
    expect(items[2]?.value).toBe(2);
    expect(items[2]?.canActivate).toBe(true);
    expect(items[2]?.action).toEqual(activateAction);

    // Defensive fallback if an unexpected ability index exceeds static definitions
    const extraAction: LegalAction = {
      ActivateUnit: { unit_instance_id: "unit_0", ability_index: 5 },
    };
    const fallbackItems = buildUnitAbilityItems(UNIT_PEASANTS, [
      { abilityIndex: 5, action: extraAction },
    ]);
    expect(fallbackItems.at(-1)).toEqual({
      index: 5,
      name: "Ability 6",
      canActivate: true,
      action: extraAction,
    });

    const state = createMinimalState();
    const dispatched: LegalAction[] = [];
    const ctx = createMockGameContext(state, [activateAction], (action) => {
      dispatched.push(action);
    });
    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <UnitAbilityMenu
          unitInstanceId="unit_0"
          unitId={UNIT_UTEM_CROSSBOWMEN}
          activations={[{ abilityIndex: 2, action: activateAction }]}
          onClose={() => {}}
        />
      </GameContext.Provider>
    );
    try {
      expect(dom.happyWindow.document.body.textContent).toContain("Utem Crossbowmen");
      const abilityButtons = Array.from(
        dom.happyWindow.document.body.querySelectorAll("button.choice-plates__plate")
      ) as unknown as HTMLButtonElement[];
      expect(abilityButtons).toHaveLength(3);
      expect(abilityButtons[0]?.textContent).toContain("Attack 3");
      expect(abilityButtons[0]?.disabled).toBe(true);
      expect(abilityButtons[1]?.textContent).toContain("Block 3");
      expect(abilityButtons[1]?.disabled).toBe(true);
      expect(abilityButtons[2]?.textContent).toContain("Ranged Attack 2");
      expect(abilityButtons[2]?.disabled).toBe(false);

      abilityButtons[0]?.click();
      abilityButtons[1]?.click();
      expect(dispatched).toEqual([]);

      abilityButtons[2]?.click();
      expect(dispatched).toEqual([activateAction]);
    } finally {
      dom.unmount();
    }
  });

  it("derives the offers eligibility from legalActions and dispatches Rust LegalActions", () => {
    const dispatched: LegalAction[] = [];
    const sendAction = (action: LegalAction) => dispatched.push(action);

    const buySpellAction: LegalAction = {
      BuySpell: { card_id: "fireball", offer_index: 0, mana_color: "red" },
    };
    const learnAaAction: LegalAction = {
      LearnAdvancedAction: { card_id: TEST_CARD_REFRESHING_WALK, offer_index: 0 },
    };
    const selectAaRewardAction: LegalAction = {
      SelectReward: { card_id: "ambush", reward_index: 0, unit_id: null },
    };

    const state = createMinimalState({
      offers: {
        units: [UNIT_PEASANTS],
        advancedActions: ["ambush", "swift_bolt"],
        spells: ["fireball", "snowstorm"],
        monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK],
      },
    });

    const legalActions: LegalAction[] = [
      buySpellAction,
      learnAaAction,
      selectAaRewardAction,
    ];

    const unitPaneCards = buildOfferPaneCards("units", state, legalActions, sendAction);
    expect(unitPaneCards[0]?.canAcquire).toBe(false);
    const monasteryCard = unitPaneCards.find((c) => c.id === TEST_CARD_REFRESHING_WALK);
    expect(monasteryCard?.canAcquire).toBe(true);
    monasteryCard?.onAcquire?.();

    const spellPaneCards = buildOfferPaneCards("spells", state, legalActions, sendAction);
    expect(spellPaneCards[0]?.canAcquire).toBe(true);
    expect(spellPaneCards[1]?.canAcquire).toBe(false);
    spellPaneCards[0]?.onAcquire?.();

    const aaPaneCards = buildOfferPaneCards("advancedActions", state, legalActions, sendAction);
    expect(aaPaneCards[0]?.canAcquire).toBe(true);
    expect(aaPaneCards[1]?.canAcquire).toBe(false);
    aaPaneCards[0]?.onAcquire?.();

    expect(dispatched).toEqual([
      learnAaAction,
      buySpellAction,
      selectAaRewardAction,
    ]);
  });

  it("supports ChooseLevelUpAdvancedAction, BuyCityAdvancedAction, and unit SelectReward in the offers", () => {
    const dispatched: LegalAction[] = [];
    const sendAction = (action: LegalAction) => dispatched.push(action);

    const unitRewardAction: LegalAction = {
      SelectReward: { card_id: UNIT_PEASANTS, reward_index: 0, unit_id: UNIT_PEASANTS },
    };
    const levelUpAaAction: LegalAction = {
      ChooseLevelUpAdvancedAction: { advanced_action_id: "ambush" },
    };
    const cityAaAction: LegalAction = {
      BuyCityAdvancedAction: { card_id: "swift_bolt", offer_index: 1 },
    };

    const state = createMinimalState({
      offers: {
        units: [UNIT_PEASANTS],
        advancedActions: ["ambush", "swift_bolt"],
        spells: [],
        monasteryAdvancedActions: [],
      },
    });

    const unitCards = buildOfferPaneCards("units", state, [unitRewardAction], sendAction);
    expect(unitCards).toHaveLength(1);
    expect(unitCards[0]?.canAcquire).toBe(true);
    expect(unitCards[0]?.acquireLabel).toBe("Select (Free)");
    unitCards[0]?.onAcquire?.();

    const aaCards = buildOfferPaneCards(
      "advancedActions",
      state,
      [levelUpAaAction, cityAaAction],
      sendAction
    );
    expect(aaCards[0]?.canAcquire).toBe(true);
    expect(aaCards[1]?.canAcquire).toBe(true);
    expect(aaCards[1]?.acquireLabel).toBe("Learn for 6 Influence");
    aaCards[0]?.onAcquire?.();
    aaCards[1]?.onAcquire?.();

    expect(dispatched).toEqual([unitRewardAction, levelUpAaAction, cityAaAction]);
  });

  it("renders Monastery Advanced Actions in OfferView for scouting and pairs LearnAdvancedAction by offerIndex without duplicates", () => {
    // 1. Scouting away from a Monastery: cards appear in Units pane as non-clickable cards with "Monastery only".
    const scoutState = createMinimalState({
      offers: {
        units: [UNIT_PEASANTS],
        advancedActions: [],
        spells: [],
        monasteryAdvancedActions: [TEST_CARD_CRYSTAL_MASTERY, TEST_CARD_REFRESHING_WALK],
      },
    });
    const scoutCards = buildOfferPaneCards(OFFER_PANE_UNITS, scoutState, [], () => {});
    expect(scoutCards).toHaveLength(3);
    expect(scoutCards[1]).toEqual({
      id: TEST_CARD_CRYSTAL_MASTERY,
      canAcquire: false,
      acquireLabel: "Monastery only",
      isAction: true,
    });
    expect(scoutCards[2]).toEqual({
      id: TEST_CARD_REFRESHING_WALK,
      canAcquire: false,
      acquireLabel: "Monastery only",
      isAction: true,
    });

    const scoutDom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(scoutState, [])}>
          <OfferView isVisible onClose={() => {}} initialTab={OFFER_PANE_UNITS} />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      expect(scoutDom.queryAll("button.piece--pickable")).toHaveLength(0);
      expect(scoutDom.queryAll(".piece__face--unit")).toHaveLength(1);
      expect(scoutDom.queryAll(".piece__face--card")).toHaveLength(2);
      const captions = scoutDom.queryAll(".piece__caption").map((el) => ({
        text: el.textContent,
        gold: el.classList.contains("piece__caption--gold"),
      }));
      expect(captions).toEqual([
        { text: "Monastery only", gold: false },
        { text: "Monastery only", gold: false },
      ]);
    } finally {
      scoutDom.unmount();
    }

    // 2. Multiple revealed Monasteries where only slot 1 is purchasable: no duplicates and exact index pairing.
    const learnSlot1: LegalAction = {
      LearnAdvancedAction: { card_id: TEST_CARD_REFRESHING_WALK, offer_index: 1 },
    };
    const dispatched: LegalAction[] = [];
    const mixedCards = buildOfferPaneCards(OFFER_PANE_UNITS, scoutState, [learnSlot1], (action) =>
      dispatched.push(action)
    );
    expect(mixedCards).toHaveLength(3);
    expect(mixedCards[1]?.id).toBe(TEST_CARD_CRYSTAL_MASTERY);
    expect(mixedCards[1]?.canAcquire).toBe(false);
    expect(mixedCards[1]?.acquireLabel).toBe("Monastery only");
    expect(mixedCards[1]?.onAcquire).toBeUndefined();
    expect(mixedCards[2]?.id).toBe(TEST_CARD_REFRESHING_WALK);
    expect(mixedCards[2]?.canAcquire).toBe(true);
    expect(mixedCards[2]?.acquireLabel).toBe("Learn for 6 Influence");
    expect(mixedCards[2]?.isAction).toBe(true);
    mixedCards[2]?.onAcquire?.();
    expect(dispatched).toEqual([learnSlot1]);

    // 3. Duplicate card IDs with only offer_index 1 legal must bind slot 1 without stealing it for slot 0.
    const duplicateState = createMinimalState({
      offers: {
        units: [],
        advancedActions: [],
        spells: [],
        monasteryAdvancedActions: [TEST_CARD_CRYSTAL_MASTERY, TEST_CARD_CRYSTAL_MASTERY],
      },
    });
    const learnDupSlot1: LegalAction = {
      LearnAdvancedAction: { card_id: TEST_CARD_CRYSTAL_MASTERY, offer_index: 1 },
    };
    const dupCards = buildOfferPaneCards(OFFER_PANE_UNITS, duplicateState, [learnDupSlot1], () => {});
    expect(dupCards).toHaveLength(2);
    expect(dupCards[0]?.canAcquire).toBe(false);
    expect(dupCards[0]?.acquireLabel).toBe("Monastery only");
    expect(dupCards[1]?.canAcquire).toBe(true);
    expect(dupCards[1]?.acquireLabel).toBe("Learn for 6 Influence");

    // 4. After slot 0 is bought (slot 1 shifts to offer_index 0), clicking the OfferView button buys it and closes.
    const shiftedState = createMinimalState({
      offers: {
        units: [],
        advancedActions: [],
        spells: [],
        monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK],
      },
    });
    const learnShifted: LegalAction = {
      LearnAdvancedAction: { card_id: TEST_CARD_REFRESHING_WALK, offer_index: 0 },
    };
    const buyDispatched: LegalAction[] = [];
    let closedCount = 0;
    const buyDom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(shiftedState, [learnShifted], (action) => {
            buyDispatched.push(action);
          })}
        >
          <OfferView isVisible onClose={() => { closedCount += 1; }} initialTab={OFFER_PANE_UNITS} />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      const buttons = buyDom.queryAll("button.piece--pickable") as HTMLButtonElement[];
      expect(buttons).toHaveLength(1);
      expect(buyDom.queryAll(".piece__face--card")).toHaveLength(1);
      expect(buttons[0]?.textContent).toContain("Learn for 6 Influence");
      expect(buttons[0]?.querySelector(".piece__caption--gold")).not.toBeNull();
      buttons[0]?.click();
      expect(buyDispatched).toEqual([learnShifted]);
      expect(closedCount).toBe(1);
    } finally {
      buyDom.unmount();
    }
  });

  it("only enables monastery purchases with an exact offer slot and card ID match", () => {
    const baseState = createMinimalState();
    const state = createMinimalState({
      offers: { ...baseState.offers, units: [], monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK] },
    });
    const mismatchedActions: LegalAction[] = [
      { LearnAdvancedAction: { card_id: TEST_CARD_REFRESHING_WALK, offer_index: 1 } },
      { LearnAdvancedAction: { card_id: TEST_CARD_CRYSTAL_MASTERY, offer_index: 0 } },
    ];

    const cards = buildOfferPaneCards(OFFER_PANE_UNITS, state, mismatchedActions, () => {});

    expect(cards).toEqual([{
      id: TEST_CARD_REFRESHING_WALK,
      canAcquire: false,
      acquireLabel: "Monastery only",
      isAction: true,
    }]);
  });

  it("derives turn transition notifications from Rust turnStarted, turnEnded, and roundEnded events", () => {
    const state = createMinimalState({ currentPlayerId: "player_1" });

    expect(
      deriveTurnNotification(
        [
          { type: "turnEnded", player_id: "player_0" },
          { type: "turnStarted", player_id: "player_1", round: 1, time_of_day: "day" },
        ],
        state,
        "player_0"
      )
    ).toEqual({
      message: "Arythea's turn",
      type: NOTIFICATION_TURN_CHANGE,
    });

    const myTurnState = createMinimalState({ currentPlayerId: "player_0" });
    expect(
      deriveTurnNotification(
        [{ type: "turnEnded", player_id: "player_1" }],
        myTurnState,
        "player_0"
      )
    ).toEqual({
      message: "Your turn",
      type: NOTIFICATION_TURN_CHANGE,
    });

    // Initial game boot batch should not trigger a turn-change toast
    expect(
      deriveTurnNotification(
        [
          { type: "gameStarted", seed: 42, hero: "krang" },
          { type: "turnStarted", player_id: "player_0", round: 1, time_of_day: "day" },
        ],
        myTurnState,
        "player_0"
      )
    ).toBeNull();

    // End-of-turn paused on a pending choice should not fire a premature toast
    const pausedEndTurnState = createMinimalState({
      currentPlayerId: "player_0",
      players: [
        createMinimalPlayer({
          id: "player_0",
          hero: "krang",
          pending: {
            kind: "glade_wound_choice",
            label: "Glade wound location",
            options: ["Hand", "Discard"],
          } as ClientPlayer["pending"],
        }),
      ],
    });
    expect(
      deriveTurnNotification(
        [{ type: "turnEnded", player_id: "player_0" }],
        pausedEndTurnState,
        "player_0"
      )
    ).toBeNull();

    // Standalone roundEnded batch emits round-end notification
    expect(
      deriveTurnNotification(
        [{ type: "roundEnded", round: 2 }],
        myTurnState,
        "player_0"
      )
    ).toEqual({
      message: "Round 2 ended",
      type: NOTIFICATION_ROUND_END,
    });

    // darknessCheck takes priority over turnStarted in the same round-transition batch
    expect(
      deriveTurnNotification(
        [
          { type: RUST_EVENT_ROUND_ENDED, round: 1 },
          {
            type: RUST_EVENT_DARKNESS_CHECK,
            round: 1,
            die_1: "red",
            die_2: "black",
            darkness_fallen: true,
          },
          { type: RUST_EVENT_TURN_STARTED, player_id: "player_0", round: 2, time_of_day: "night" },
        ],
        myTurnState,
        "player_0"
      )
    ).toEqual({
      message: "Darkness has fallen! (Red, Black) — Eternal Night begins",
      type: NOTIFICATION_DARKNESS_FALLEN,
    });

    expect(
      deriveTurnNotification(
        [
          { type: RUST_EVENT_ROUND_ENDED, round: 1 },
          {
            type: RUST_EVENT_DARKNESS_CHECK,
            round: 1,
            die_1: "green",
            die_2: "gold",
            darkness_fallen: false,
          },
          { type: RUST_EVENT_TURN_STARTED, player_id: "player_0", round: 2, time_of_day: "day" },
        ],
        myTurnState,
        "player_0"
      )
    ).toEqual({
      message: "Darkness Check (Green, Gold) — Day continues",
      type: NOTIFICATION_ROUND_END,
    });

    // Strict boolean check: non-boolean truthy value like "false" must NOT trigger Eternal Night
    expect(
      deriveTurnNotification(
        [
          {
            type: RUST_EVENT_DARKNESS_CHECK,
            round: 1,
            die_1: "green",
            die_2: "gold",
            darkness_fallen: "false",
          },
        ],
        myTurnState,
        "player_0"
      )
    ).toEqual({
      message: "Darkness Check (Green, Gold) — Day continues",
      type: NOTIFICATION_ROUND_END,
    });
  });
});
