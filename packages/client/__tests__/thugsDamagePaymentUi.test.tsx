import { describe, expect, it } from "bun:test";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  HERO_ARYTHEA,
  UNIT_STATE_READY,
  UNIT_THUGS,
} from "@mage-knight/shared";
import { GameContext } from "../src/context/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import {
  CombatOverlay,
  shouldOpenDamageAssignmentPanel,
} from "../src/components/Combat/CombatOverlay";
import { DamageAssignmentPanel } from "../src/components/Combat/DamageAssignmentPanel";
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
      <GameContext.Provider
        value={createMockGameContext(state, [], (action) => {
          sentActions.push(action);
        })}
      >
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
    const state = createThugsCombatState(combat);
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
            <GameContext.Provider
              value={createMockGameContext(state, legalActions, (action) => {
                sentActions.push(action);
              })}
            >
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
