import { describe, expect, it } from "bun:test";
import { act } from "react";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_BLOCK,
  ELEMENT_FIRE,
  HERO_ARYTHEA,
  UNIT_STATE_READY,
  UNIT_THUGS,
} from "@mage-knight/shared";
import { GameContext } from "../src/context/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CombatOverlay, shouldOpenDamageAssignmentPanel } from "../src/components/Combat/CombatOverlay";
import { DamageAssignmentPanel } from "../src/components/Combat/DamageAssignmentPanel";
import { CombatMoves } from "../src/components/TurnActions/CombatMoves";
import type { ClientCombatState, LegalAction } from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

function createCombatState(): ClientCombatState {
  return {
    phase: COMBAT_PHASE_ASSIGN_DAMAGE,
    enemies: [
      {
        instanceId: "enemy_0",
        enemyId: "ironclads",
        name: "Ironclads",
        color: "green",
        attack: 4,
        attackElement: "physical",
        armor: 3,
        effectiveArmor: 3,
        fame: 4,
        resistances: ["physical"],
        abilities: ["brutal"],
        attacks: null,
        isBlocked: false,
        isDefeated: false,
      },
    ],
    woundsThisCombat: 0,
    fameGained: 0,
    isAtFortifiedSite: false,
    declaredAttackTargets: null,
    declaredAttackType: null,
    declaredAttackArmorNeeded: null,
  };
}

function createThugsCombatState(combat: ClientCombatState) {
  return createMinimalState({
    turnOrder: ["player_0"],
    players: [
      createMinimalPlayer({
        hero: HERO_ARYTHEA,
        influencePoints: 2,
        units: [
          {
            instanceId: "unit_thug_0",
            unitId: UNIT_THUGS,
            level: 1,
            state: UNIT_STATE_READY,
            wounded: false,
            woundCount: 0,
          },
        ],
      }),
    ],
    combat,
  });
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
    const state = createThugsCombatState(combat);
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
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(state, [], (action) => {
            sentActions.push(action);
          })}
        >
          <DamageAssignmentPanel
            enemyName="Ironclads"
            heroAction={heroAction}
            unitActions={unitActions}
            thugsPaymentActions={thugsPaymentActions}
            onPayThugsInfluence={(action) => paymentCalls.push(action)}
            onSendAction={(action) => assignCalls.push(action)}
            onCancel={() => {
              cancelCalls += 1;
            }}
          />
        </GameContext.Provider>
      </OverlayProvider>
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

  it("offers PayThugsDamageInfluence on the turn plate during AssignDamage", () => {
    const sentActions: LegalAction[] = [];
    const combat = createCombatState();
    const state = createThugsCombatState(combat);
    const payThugsAction: LegalAction = {
      PayThugsDamageInfluence: { unit_instance_id: "unit_thug_0" },
    };
    const legalActions: LegalAction[] = [
      { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } },
      payThugsAction,
    ];

    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(state, legalActions, (action) => {
          sentActions.push(action);
        })}
      >
        <CombatMoves />
      </GameContext.Provider>,
    );
    try {
      expect(dom.queryButton("dock-pay-thugs-unit_thug_0")).not.toBeNull();
      dom.clickButton("dock-pay-thugs-unit_thug_0");
      expect(sentActions).toEqual([payThugsAction]);
    } finally {
      dom.unmount();
    }
  });

  it("opens DamageAssignmentPanel from CombatOverlay without prematurely assigning hero damage and clears it on phase change", () => {
    const sentActions: LegalAction[] = [];
    const combat = createCombatState();
    const heroAction: LegalAction = { AssignDamageToHero: { enemy_index: 0, attack_index: 0 } };
    const payThugsAction: LegalAction = {
      PayThugsDamageInfluence: { unit_instance_id: "unit_thug_0" },
    };

    const renderOverlay = (currentCombat: ClientCombatState, actions: LegalAction[]) => (
      <OverlayProvider>
        <PixiAppProvider>
          <GameContext.Provider
            value={createMockGameContext(createThugsCombatState(currentCombat), actions, (action) => {
              sentActions.push(action);
            })}
          >
            <CombatOverlay combat={currentCombat} />
          </GameContext.Provider>
        </PixiAppProvider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderOverlay(combat, [heroAction, payThugsAction]));
    try {
      expect(dom.queryButton("pay-thugs-unit_thug_0") === null).toBe(true);
      dom.clickText("button", "Take the damage: Ironclads");

      // Panel opens with combat-wide Thugs wording and hero damage was NOT dispatched yet
      expect(sentActions).toEqual([]);
      const thugsBtn = dom.queryButton("pay-thugs-unit_thug_0");
      expect(thugsBtn !== null).toBe(true);
      expect(thugsBtn?.textContent).toContain("can take damage this combat");

      // Undo restores Block phase -> clears damageQuestion; returning to AssignDamage must NOT auto-reopen it
      dom.render(renderOverlay({ ...combat, phase: COMBAT_PHASE_BLOCK }, []));
      expect(dom.queryButton("pay-thugs-unit_thug_0") === null).toBe(true);

      dom.render(renderOverlay(combat, [heroAction, payThugsAction]));
      expect(dom.queryButton("pay-thugs-unit_thug_0") === null).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("renders neutral damage assignment when two unblocked summons lack pendingDamageEnemyId", () => {
    const sentActions: LegalAction[] = [];
    const base = createCombatState();
    const summonA = { ...base.enemies[0]!, instanceId: "summon_0", name: "Prowlers" };
    const summonB = { ...base.enemies[0]!, instanceId: "summon_1", name: "Wolf Riders" };
    const combat: ClientCombatState = { ...base, enemies: [summonA, summonB] };
    const heroAction: LegalAction = { AssignDamageToHero: { enemy_index: 2, attack_index: 0 } };

    const dom = mountInDom(
      <OverlayProvider>
        <PixiAppProvider>
          <GameContext.Provider
            value={createMockGameContext(createThugsCombatState(combat), [heroAction], (action) => {
              sentActions.push(action);
            })}
          >
            <CombatOverlay combat={combat} />
          </GameContext.Provider>
        </PixiAppProvider>
      </OverlayProvider>,
    );
    try {
      // Must show neutral prompt (no wrong enemy name) and allow taking the damage
      const panel = dom.happyWindow.document.body.querySelector('[data-testid="damage-assignment-panel"]');
      expect(panel !== null).toBe(true);
      expect(panel?.textContent).toContain("Who takes the damage?");
      expect(panel?.textContent).not.toContain("from Prowlers");
      dom.clickButton("damage-take-all-btn");
      expect(sentActions).toEqual([heroAction]);
    } finally {
      dom.unmount();
    }
  });

  it("renders and dispatches phaseMove and fire ApplyBlockBoost from CombatMoves with epoch", () => {
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const combat: ClientCombatState = { ...createCombatState(), phase: COMBAT_PHASE_BLOCK };
    const state = createThugsCombatState(combat);
    const boostFire: LegalAction = { ApplyBlockBoost: { element: ELEMENT_FIRE } };
    const endPhase: LegalAction = "EndCombatPhase";

    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          state,
          [boostFire, endPhase],
          (action, epoch) => {
            sent.push({ action, epoch });
          },
          { epoch: 9 },
        )}
      >
        <CombatMoves phaseMove={{ label: "End combat", action: endPhase }} />
      </GameContext.Provider>,
    );
    try {
      const buttons = dom.queryAll("button");
      const boostBtn = buttons.find((b) => b.textContent?.includes("Add your bonus to fire block"));
      expect(boostBtn !== undefined).toBe(true);
      act(() => boostBtn?.click());
      dom.clickText("button", "End combat");
      expect(sent).toEqual([
        { action: boostFire, epoch: 9 },
        { action: endPhase, epoch: 9 },
      ]);
    } finally {
      dom.unmount();
    }
  });
});
