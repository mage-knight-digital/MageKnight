import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_RANGED_SIEGE,
  UNITS,
  UNIT_FIRE_MAGES,
  UNIT_HEROES,
  UNIT_HERO_BLUE,
  UNIT_ICE_GOLEMS,
  UNIT_ICE_MAGES,
  UNIT_PEASANTS,
  UNIT_UTEM_CROSSBOWMEN,
  UNIT_UTEM_SWORDSMEN,
  type ClientCombatState,
  type ClientGameState,
  type ClientPlayer,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/context/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CombatOverlay } from "../src/components/Combat/CombatOverlay";
import {
  UnitAbilityMenu,
  buildUnitAbilityItems,
} from "../src/components/Hand/UnitAbilityMenu";
import { buildOfferPaneCards } from "../src/components/OfferView/PixiOfferView";
import {
  NOTIFICATION_ROUND_END,
  NOTIFICATION_TURN_CHANGE,
  deriveTurnNotification,
} from "../src/contexts/TurnNotificationContext";
import type { LegalAction } from "../src/rust/types";

function createMinimalPlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return {
    id: "player_0",
    hero: "krang",
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [],
    handCount: 0,
    deckCount: 10,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 6,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 2, ice: 2, coldFire: 2 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    selectedTactic: null,
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    pending: null,
    ...overrides,
  } as ClientPlayer;
}

function createMinimalState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return {
    phase: "round",
    roundPhase: "player_turns",
    timeOfDay: "day",
    round: 1,
    turnOrder: ["player_0", "player_1"],
    currentPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [
      createMinimalPlayer({ id: "player_0", hero: "krang" }),
      createMinimalPlayer({ id: "player_1", hero: "arythea" }),
    ],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: { dice: [] },
    offers: {
      units: [UNIT_PEASANTS],
      advancedActions: ["ambush" as never],
      spells: ["fireball" as never],
      commonSkills: [],
      monasteryAdvancedActions: [],
    },
    deckCounts: { spells: 10, advancedActions: 10, artifacts: 10, units: 10 },
    combat: null,
    woundPileCount: 16,
    scenarioEndTriggered: false,
    gameEnded: false,
    totalRounds: 6,
    dummyPlayer: null,
    ...overrides,
  } as unknown as ClientGameState;
}

function createMockGameContext(
  state: ClientGameState,
  legalActions: LegalAction[],
  sendAction: (action: LegalAction) => void = () => {}
): GameContextValue {
  return {
    state,
    events: [],
    sendAction: sendAction as GameContextValue["sendAction"],
    myPlayerId: "player_0",
    saveGame: () => null,
    loadGame: () => {},
    actionLog: [],
    clearActionLog: () => {},
    isActionLogEnabled: false,
    setActionLogEnabled: () => {},
    legalActions,
    epoch: 1,
  };
}

describe("issue #1212 client runtime bug fixes", () => {
  it("aligns shared UNITS ability slots with Rust ability_index and renders UnitAbilityMenu buttons", () => {
    expect(UNITS[UNIT_UTEM_CROSSBOWMEN].abilities).toHaveLength(3);
    expect(UNITS[UNIT_UTEM_SWORDSMEN].abilities).toHaveLength(3);
    expect(UNITS[UNIT_ICE_GOLEMS].abilities).toHaveLength(3);
    expect(UNITS[UNIT_FIRE_MAGES].abilities).toHaveLength(4);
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
    const ctx = createMockGameContext(state, [activateAction]);
    const rect = { left: 100, top: 200, width: 80, height: 112 } as DOMRect;
    const html = renderToStaticMarkup(
      <GameContext.Provider value={ctx}>
        <UnitAbilityMenu
          unitInstanceId="unit_0"
          unitId={UNIT_UTEM_CROSSBOWMEN}
          activations={[{ abilityIndex: 2, action: activateAction }]}
          sourceRect={rect}
          onClose={() => {}}
        />
      </GameContext.Provider>
    );

    expect(html).toContain("Utem Crossbowmen");
    const abilityButtons = html.match(/<button class="unit-ability-menu__ability[\s\S]*?<\/button>/g) ?? [];
    expect(abilityButtons).toHaveLength(3);
    expect(abilityButtons[0]).toContain("unit-ability-menu__ability--disabled");
    expect(abilityButtons[0]).toContain("Attack 3");
    expect(abilityButtons[1]).toContain("unit-ability-menu__ability--disabled");
    expect(abilityButtons[1]).toContain("Block 3");
    expect(abilityButtons[2]).toContain("unit-ability-menu__ability--activatable");
    expect(abilityButtons[2]).not.toContain("disabled");
    expect(abilityButtons[2]).toContain("Ranged Attack 2");
  });

  it("derives PixiOfferView eligibility from legalActions and dispatches Rust LegalActions", () => {
    const dispatched: LegalAction[] = [];
    const sendAction = (action: LegalAction) => dispatched.push(action);

    const buySpellAction: LegalAction = {
      BuySpell: { card_id: "fireball", offer_index: 0, mana_color: "red" },
    };
    const learnAaAction: LegalAction = {
      LearnAdvancedAction: { card_id: "refreshing_walk", offer_index: 0 },
    };
    const selectAaRewardAction: LegalAction = {
      SelectReward: { card_id: "ambush", reward_index: 0, unit_id: null },
    };

    // Simulate Rust client state where monasteryAdvancedActions is omitted on state.offers
    const state = createMinimalState({
      offers: {
        units: [UNIT_PEASANTS],
        advancedActions: ["ambush" as never, "swift_bolt" as never],
        spells: ["fireball" as never, "snowstorm" as never],
      } as unknown as ClientGameState["offers"],
    });

    const legalActions: LegalAction[] = [
      buySpellAction,
      learnAaAction,
      selectAaRewardAction,
    ];

    const unitPaneCards = buildOfferPaneCards("units", state, legalActions, sendAction);
    expect(unitPaneCards[0]?.canAcquire).toBe(false);
    const monasteryCard = unitPaneCards.find((c) => c.id === "refreshing_walk");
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

  it("supports ChooseLevelUpAdvancedAction, BuyCityAdvancedAction, and unit SelectReward in PixiOfferView", () => {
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
        advancedActions: ["ambush" as never, "swift_bolt" as never],
        spells: [],
        commonSkills: [],
        monasteryAdvancedActions: ["regeneration" as never],
      },
    });

    const unitCards = buildOfferPaneCards("units", state, [unitRewardAction], sendAction);
    expect(unitCards[0]?.canAcquire).toBe(true);
    expect(unitCards[0]?.acquireLabel).toBe("Select");
    expect(unitCards[1]?.id).toBe("regeneration");
    expect(unitCards[1]?.canAcquire).toBe(false);
    unitCards[0]?.onAcquire?.();

    const aaCards = buildOfferPaneCards(
      "advancedActions",
      state,
      [levelUpAaAction, cityAaAction],
      sendAction
    );
    expect(aaCards[0]?.canAcquire).toBe(true);
    expect(aaCards[1]?.canAcquire).toBe(true);
    expect(aaCards[1]?.acquireLabel).toBe("Buy (6)");
    aaCards[0]?.onAcquire?.();
    aaCards[1]?.onAcquire?.();

    expect(dispatched).toEqual([unitRewardAction, levelUpAaAction, cityAaAction]);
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
  });

  it("renders actual Unicode arrows and warning symbols instead of raw escape text in CombatOverlay", () => {
    const prevWindowDescriptor = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      value: {
        innerWidth: 1280,
        innerHeight: 720,
        addEventListener: () => {},
        removeEventListener: () => {},
      },
      configurable: true,
    });

    try {
      const baseEnemy = {
        instanceId: "enemy_0",
        enemyId: "fire_mages" as never,
        name: "Fire Mages",
        color: "violet" as never,
        attack: 5,
        attackElement: "fire",
        armor: 5,
        fame: 4,
        resistances: ["fire", "ice"],
        abilities: [],
        attacks: null,
        isBlocked: false,
        isDefeated: false,
      } as unknown as ClientCombatState["enemies"][number];

      const combatUnfortified: ClientCombatState = {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        enemies: [baseEnemy],
        woundsThisCombat: 0,
        fameGained: 0,
        isAtFortifiedSite: false,
        declaredAttackTargets: null,
        declaredAttackType: null,
        declaredAttackArmorNeeded: null,
      };

      const legalActions: LegalAction[] = [
        { ConvertMoveToAttack: { move_points: 2, attack_type: "ranged" } },
        { ConvertInfluenceToBlock: { influence_points: 2, element: null } },
      ];

      const htmlUnfortified = renderToStaticMarkup(
        <AnimationDispatcherProvider>
          <GameIntroProvider>
            <PixiAppProvider>
              <GameContext.Provider
                value={createMockGameContext(
                  createMinimalState({ combat: combatUnfortified }),
                  legalActions
                )}
              >
                <CombatOverlay combat={combatUnfortified} />
              </GameContext.Provider>
            </PixiAppProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      );

      expect(htmlUnfortified).not.toContain("\\u2192");
      expect(htmlUnfortified).not.toContain("\\u26A0");
      expect(htmlUnfortified).toContain("→1");
      expect(htmlUnfortified).toContain("⚠️ Some enemies resist elemental attacks");
      expect(htmlUnfortified).toContain("Convert 2 Move → Ranged");
      expect(htmlUnfortified).toContain("Convert 2 influence → block");

      // Also verify the split Ranged/Siege accumulator branch when fortified
      const combatFortified: ClientCombatState = {
        ...combatUnfortified,
        isAtFortifiedSite: true,
      };
      const htmlFortified = renderToStaticMarkup(
        <AnimationDispatcherProvider>
          <GameIntroProvider>
            <PixiAppProvider>
              <GameContext.Provider
                value={createMockGameContext(
                  createMinimalState({ combat: combatFortified }),
                  []
                )}
              >
                <CombatOverlay combat={combatFortified} />
              </GameContext.Provider>
            </PixiAppProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      );

      expect(htmlFortified).not.toContain("\\u2192");
      expect(htmlFortified).toContain("→1");
    } finally {
      if (prevWindowDescriptor) {
        Object.defineProperty(globalThis, "window", prevWindowDescriptor);
      } else {
        Reflect.deleteProperty(globalThis, "window");
      }
    }
  });
});
