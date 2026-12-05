import { describe, expect, it } from "bun:test";
import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { Window } from "happy-dom";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  UNIT_STATE_READY,
  UNIT_THUGS,
  type ClientCombatState,
  type ClientGameState,
  type ClientPlayer,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/context/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import {
  CombatOverlay,
  shouldOpenDamageAssignmentPanel,
} from "../src/components/Combat/CombatOverlay";
import { DamageAssignmentPanel } from "../src/components/Combat/DamageAssignmentPanel";
import type { LegalAction } from "../src/rust/types";

interface MountedDom {
  readonly container: HTMLElement;
  render(node: ReactNode): void;
  queryButton(testId: string): HTMLButtonElement | null;
  clickButton(testId: string): void;
  unmount(): void;
}

function mountInDom(initialNode: ReactNode): MountedDom {
  const happyWindow = new Window();
  const prevGlobals = {
    window: globalThis.window,
    document: globalThis.document,
    navigator: globalThis.navigator,
    HTMLElement: globalThis.HTMLElement,
    Node: globalThis.Node,
    IS_REACT_ACT_ENVIRONMENT: (globalThis as Record<string, unknown>)["IS_REACT_ACT_ENVIRONMENT"],
  };

  Object.assign(globalThis, {
    window: happyWindow,
    document: happyWindow.document,
    navigator: happyWindow.navigator,
    HTMLElement: happyWindow.HTMLElement,
    Node: happyWindow.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });

  const container = happyWindow.document.createElement("div");
  happyWindow.document.body.appendChild(container);

  let root: Root | null = null;
  const render = (node: ReactNode) => {
    act(() => {
      if (!root) {
        root = createRoot(container as unknown as Element);
      }
      root.render(node);
    });
  };
  render(initialNode);

  const queryButton = (testId: string): HTMLButtonElement | null =>
    happyWindow.document.body.querySelector(
      `button[data-testid="${testId}"]`,
    ) as unknown as HTMLButtonElement | null;

  const clickButton = (testId: string) => {
    const button = queryButton(testId);
    if (!button) {
      throw new Error(`Expected button with data-testid="${testId}"`);
    }
    act(() => {
      button.click();
    });
  };

  const unmount = () => {
    try {
      act(() => {
        root?.unmount();
      });
    } finally {
      Object.assign(globalThis, prevGlobals);
      void happyWindow.close();
    }
  };

  return {
    container: container as unknown as HTMLElement,
    render,
    queryButton,
    clickButton,
    unmount,
  };
}

function createPlayerWithThugs(influencePoints = 2): ClientPlayer {
  return {
    id: "player_0",
    hero: "arythea",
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
    units: [
      {
        instanceId: "unit_thug_0",
        unitId: UNIT_THUGS,
        level: 1,
        state: UNIT_STATE_READY,
        wounded: false,
        poisoned: false,
        usedResistanceThisCombat: false,
        manaToken: null,
      },
    ],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints,
    healingPoints: 0,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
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
  } as unknown as ClientPlayer;
}

function createCombatState(): ClientCombatState {
  return {
    phase: COMBAT_PHASE_ASSIGN_DAMAGE,
    enemies: [
      {
        instanceId: "enemy_0",
        enemyId: "ironclads" as never,
        name: "Ironclads",
        color: "green" as never,
        attack: 4,
        attackElement: "physical",
        armor: 3,
        fame: 4,
        resistances: ["physical"],
        abilities: ["brutal"],
        attacks: null,
        isBlocked: false,
        isDefeated: false,
      } as unknown as ClientCombatState["enemies"][number],
    ],
    woundsThisCombat: 0,
    fameGained: 0,
    isAtFortifiedSite: false,
    declaredAttackTargets: null,
    declaredAttackType: null,
    declaredAttackArmorNeeded: null,
  };
}

function createGameState(combat: ClientCombatState): ClientGameState {
  return {
    phase: "round",
    roundPhase: "player_turns",
    timeOfDay: "day",
    round: 1,
    turnOrder: ["player_0"],
    currentPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [createPlayerWithThugs()],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    offers: { units: [], advancedActions: [], spells: [], artifacts: [] },
    source: { dice: [] },
    combat,
    dummyPlayer: null,
    scenarioEndTriggered: false,
  } as unknown as ClientGameState;
}

function createContextValue(
  state: ClientGameState,
  legalActions: LegalAction[],
  sentActions: LegalAction[],
): GameContextValue {
  return {
    state,
    events: [],
    sendAction: ((action: LegalAction) => {
      sentActions.push(action);
    }) as GameContextValue["sendAction"],
    myPlayerId: "player_0",
    actionLog: [],
    clearActionLog: () => {},
    isActionLogEnabled: false,
    setActionLogEnabled: () => {},
    legalActions,
    epoch: 1,
  };
}

describe("Thugs damage payment combat UI", () => {
  it("opens DamageAssignmentPanel instead of auto-sending hero damage when Thugs payment is available", () => {
    const heroAction: LegalAction = { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } };
    expect(
      shouldOpenDamageAssignmentPanel(
        { enemyIndex: 0, attackIndex: 0, heroAction, unitActions: [] },
        1,
      ),
    ).toBe(true);
    expect(
      shouldOpenDamageAssignmentPanel(
        { enemyIndex: 0, attackIndex: 0, heroAction, unitActions: [] },
        0,
      ),
    ).toBe(false);
  });

  it("renders PayThugsDamageInfluence in DamageAssignmentPanel, transitions to unlocked Thugs assignment, and keeps hero fallback", () => {
    const sentActions: LegalAction[] = [];
    const combat = createCombatState();
    const state = createGameState(combat);
    const heroAction: LegalAction = { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } };
    const payThugsAction: LegalAction = {
      PayThugsDamageInfluence: { unit_instance_id: "unit_thug_0" },
    };
    const assignThugsAction: LegalAction = {
      AssignDamageToUnit: {
        enemy_index: 0,
        attack_index: 0,
        unit_instance_id: "unit_thug_0",
      },
    };

    const paymentCalls: LegalAction[] = [];
    const assignCalls: LegalAction[] = [];
    let cancelCalls = 0;

    const wrapPanel = (
      unitActions: { unitInstanceId: string; action: LegalAction }[],
      thugsPaymentActions: { unitInstanceId: string; action: LegalAction }[],
    ) => (
      <GameContext.Provider value={createContextValue(state, [], sentActions)}>
        <DamageAssignmentPanel
          enemyIndex={0}
          attackIndex={0}
          enemyName="Ironclads"
          heroAction={heroAction}
          unitActions={unitActions}
          thugsPaymentActions={thugsPaymentActions}
          onPayThugsInfluence={(action) => paymentCalls.push(action)}
          onSendAction={(action) => assignCalls.push(action)}
          onCancel={() => {
            cancelCalls += 1;
          }}
          combat={combat}
        />
      </GameContext.Provider>
    );

    const dom = mountInDom(
      wrapPanel([], [{ unitInstanceId: "unit_thug_0", action: payThugsAction }]),
    );
    try {
      // Before paying: pay button and hero fallback are both rendered; unit assign button is absent
      expect(dom.queryButton("pay-thugs-unit_thug_0")).not.toBeNull();
      expect(dom.queryButton("assign-unit-unit_thug_0")).toBeNull();
      expect(dom.queryButton("damage-take-all-btn")).not.toBeNull();

      // Clicking Pay sends PayThugsDamageInfluence without closing/canceling the panel
      dom.clickButton("pay-thugs-unit_thug_0");
      expect(paymentCalls).toEqual([payThugsAction]);
      expect(assignCalls).toEqual([]);
      expect(cancelCalls).toBe(0);

      // Refreshed legal actions after payment remove payment button and expose unlocked Thugs assignment
      dom.render(wrapPanel([{ unitInstanceId: "unit_thug_0", action: assignThugsAction }], []));
      expect(dom.queryButton("pay-thugs-unit_thug_0")).toBeNull();
      expect(dom.queryButton("assign-unit-unit_thug_0")).not.toBeNull();
      expect(dom.queryButton("damage-take-all-btn")).not.toBeNull();

      dom.clickButton("assign-unit-unit_thug_0");
      expect(assignCalls).toEqual([assignThugsAction]);

      // Declining to pay before payment still allows assigning damage to the hero
      dom.render(wrapPanel([], [{ unitInstanceId: "unit_thug_0", action: payThugsAction }]));
      dom.clickButton("damage-take-all-btn");
      expect(assignCalls).toEqual([assignThugsAction, heroAction]);
    } finally {
      dom.unmount();
    }
  });

  it("renders PayThugsDamageInfluence dock button in CombatOverlay during AssignDamage", () => {
    const sentActions: LegalAction[] = [];
    const combat = createCombatState();
    const state = createGameState(combat);
    const payThugsAction: LegalAction = {
      PayThugsDamageInfluence: { unit_instance_id: "unit_thug_0" },
    };
    const legalActions: LegalAction[] = [
      { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } },
      payThugsAction,
    ];

    const dom = mountInDom(
      <AnimationDispatcherProvider>
        <GameIntroProvider>
          <PixiAppProvider>
            <GameContext.Provider value={createContextValue(state, legalActions, sentActions)}>
              <CombatOverlay combat={combat} />
            </GameContext.Provider>
          </PixiAppProvider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    try {
      expect(dom.queryButton("dock-pay-thugs-unit_thug_0")).not.toBeNull();
      dom.clickButton("dock-pay-thugs-unit_thug_0");
      expect(sentActions).toEqual([payThugsAction]);
    } finally {
      dom.unmount();
    }
  });
});
