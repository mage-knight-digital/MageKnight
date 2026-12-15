import { beforeAll, describe, expect, it } from "bun:test";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Container, Text } from "pixi.js";
import { act } from "react";
import {
  ABILITY_BRUTAL,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  ENEMY_IRONCLADS,
  ENEMY_ORC_SKIRMISHERS,
  HERO_ARYTHEA,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  UNIT_ALTEM_MAGES,
  UNIT_FIRE_MAGES,
  UNIT_GUARDIAN_GOLEMS,
  UNIT_PEASANTS,
  UNIT_SORCERERS,
  UNIT_STATE_READY,
  UNIT_THUGS,
  UNIT_UTEM_GUARDSMEN,
} from "@mage-knight/shared";
import { GameContext } from "../src/context/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CombatOverlay } from "../src/components/Combat/CombatOverlay";
import { DamageAssignmentPanel, describeAttackDamage } from "../src/components/Combat/DamageAssignmentPanel";
import { getEnemyMoves, nameDamageMove } from "../src/components/Combat/enemyMoves";
import { PixiEnemyCard } from "../src/components/Combat/PixiEnemyCard";
import type { CombatActions } from "../src/hooks/useCombatActions";
import type {
  ClientCombatEnemy,
  ClientCombatState,
  ClientEnemyAttackDamage,
  ClientPlayerUnit,
  LegalAction,
} from "../src/rust/types";
import { getElementInfo, resistsElement } from "../src/utils/enemyAttacks";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom, type MountedDom } from "./helpers/domTestHarness";
import { createMockPixiApp, createPixiDomHarness, PixiTestBinder } from "./helpers/pixiDomHarness";

const PANEL_SELECTOR = '[data-testid="damage-assignment-panel"]';

function brutalPhysical(remainingDamage: number, totalDamage = 8): ClientEnemyAttackDamage {
  return {
    totalDamage,
    remainingDamage,
    element: ELEMENT_PHYSICAL,
    isBrutal: true,
    isPoison: false,
    isParalyze: false,
  };
}

function readyUnit(instanceId: string, unitId: string): ClientPlayerUnit {
  return { instanceId, unitId, level: 1, state: UNIT_STATE_READY, wounded: false, woundCount: 0 };
}

function ironclads(attacksDamageRemaining?: ClientEnemyAttackDamage[]): ClientCombatEnemy {
  return createCombatEnemy({
    enemyId: ENEMY_IRONCLADS,
    name: "Ironclads",
    resistances: [RESIST_PHYSICAL],
    abilities: [ABILITY_BRUTAL],
    ...(attacksDamageRemaining ? { attacksDamageRemaining } : {}),
  });
}

function assignDamageCombat(enemy: ClientCombatEnemy): ClientCombatState {
  return createCombatState({ phase: COMBAT_PHASE_ASSIGN_DAMAGE, enemies: [enemy] });
}

const hero = (attackIndex = 0): LegalAction => ({
  AssignDamageToHero: { enemy_index: 0, attack_index: attackIndex },
});
const toUnit = (unitInstanceId: string, attackIndex = 0): LegalAction => ({
  AssignDamageToUnit: { enemy_index: 0, attack_index: attackIndex, unit_instance_id: unitInstanceId },
});

function mountOverlay(
  units: ClientPlayerUnit[],
  sent: LegalAction[],
  /** Mirrors GameProvider refusing a dispatch while another answer is in flight. */
  accept?: (action: LegalAction) => boolean,
) {
  const renderOverlay = (combat: ClientCombatState, actions: LegalAction[]) => (
    <OverlayProvider>
      <PixiAppProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({
              turnOrder: ["player_0"],
              players: [createMinimalPlayer({ hero: HERO_ARYTHEA, influencePoints: 2, units })],
              combat,
            }),
            actions,
            (action) => {
              if (accept && !accept(action)) return false;
              sent.push(action);
              return true;
            },
          )}
        >
          <CombatOverlay combat={combat} />
        </GameContext.Provider>
      </PixiAppProvider>
    </OverlayProvider>
  );
  return renderOverlay;
}

function panelText(dom: MountedDom): string | null {
  return dom.happyWindow.document.body.querySelector(PANEL_SELECTOR)?.textContent ?? null;
}

describe("Split damage assignment keeps the question open", () => {
  it("stays open across Unit -> Unit carryover, shows remaining damage, and closes when the hero takes the rest", () => {
    const sent: LegalAction[] = [];
    const units = [readyUnit("unit_0", UNIT_PEASANTS), readyUnit("unit_1", UNIT_UTEM_GUARDSMEN)];
    const render = mountOverlay(units, sent);

    const dom = mountInDom(
      render(assignDamageCombat(ironclads([brutalPhysical(8)])), [hero(), toUnit("unit_0"), toUnit("unit_1")]),
    );
    try {
      dom.clickText("button", "Take 8 damage: Ironclads");
      expect(panelText(dom)).toContain("8 Physical damage, Brutal");
      expect(dom.queryButton("assign-unit-unit_0")?.textContent).toContain("Peasants, armor 3");

      // Peasants absorb 3: the question stays open while the engine answers.
      dom.clickButton("assign-unit-unit_0");
      expect(sent).toEqual([toUnit("unit_0")]);
      expect(panelText(dom)).not.toBeNull();

      // 5 of 8 left: Utem Guardsmen and the hero can still take it.
      dom.render(render(assignDamageCombat(ironclads([brutalPhysical(5)])), [hero(), toUnit("unit_1")]));
      expect(panelText(dom)).toContain("5 of 8 Physical damage left, Brutal");
      expect(dom.queryButton("assign-unit-unit_0")).toBeNull();
      expect(dom.queryButton("assign-unit-unit_1")).not.toBeNull();
      expect(panelText(dom)).not.toContain("Only your hero can take the rest.");

      dom.clickButton("assign-unit-unit_1");
      expect(panelText(dom)).not.toBeNull();

      // Only the hero is left for the last 2: the question still stands, with a way back out.
      dom.render(render(assignDamageCombat(ironclads([brutalPhysical(2)])), [hero()]));
      expect(panelText(dom)).toContain("2 of 8 Physical damage left, Brutal");
      expect(panelText(dom)).toContain("Only your hero can take the rest.");
      expect(dom.queryButton("damage-take-all-btn")).not.toBeNull();
      expect(panelText(dom)).toContain("Not yet");

      dom.clickButton("damage-take-all-btn");
      expect(sent).toEqual([toUnit("unit_0"), toUnit("unit_1"), hero()]);
      expect(panelText(dom)).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("closes when a multi-attack enemy moves on to its next attack, and Undo does not reopen it", () => {
    const sent: LegalAction[] = [];
    const units = [readyUnit("unit_0", UNIT_PEASANTS)];
    const render = mountOverlay(units, sent);
    const skirmishers = (first: number, second: number) =>
      createCombatEnemy({
        enemyId: ENEMY_ORC_SKIRMISHERS,
        name: "Orc Skirmishers",
        attacks: [
          { damage: 1, element: ELEMENT_PHYSICAL, ability: null },
          { damage: 1, element: ELEMENT_PHYSICAL, ability: null },
        ],
        attacksDamageRemaining: [
          { ...brutalPhysical(first, 1), isBrutal: false },
          { ...brutalPhysical(second, 1), isBrutal: false },
        ],
      });
    const firstAttack = assignDamageCombat(skirmishers(1, 1));
    const firstActions = [hero(0), toUnit("unit_0", 0)];

    const dom = mountInDom(render(firstAttack, firstActions));
    try {
      dom.clickText("button", "Take 1 damage: Orc Skirmishers");
      dom.clickButton("assign-unit-unit_0");
      expect(panelText(dom)).not.toBeNull();

      // Attack 1 is settled and the engine now asks about attack 2 of the same enemy.
      dom.render(render(assignDamageCombat(skirmishers(0, 1)), [hero(1), toUnit("unit_0", 1)]));
      expect(panelText(dom)).toBeNull();

      // Undo brings attack 1 back; the closed question stays closed until asked again.
      dom.render(render(firstAttack, firstActions));
      expect(panelText(dom)).toBeNull();
      dom.clickText("button", "Take 1 damage: Orc Skirmishers");
      expect(panelText(dom)).not.toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("stays open after paying Thugs and after a partial unit absorption, with unlocked Thugs still offered", () => {
    const sent: LegalAction[] = [];
    const units = [readyUnit("unit_thug", UNIT_THUGS), readyUnit("unit_0", UNIT_PEASANTS)];
    const render = mountOverlay(units, sent);
    const payThugs: LegalAction = { PayThugsDamageInfluence: { unit_instance_id: "unit_thug" } };

    const dom = mountInDom(
      render(assignDamageCombat(ironclads([brutalPhysical(8)])), [hero(), toUnit("unit_0"), payThugs]),
    );
    try {
      dom.clickText("button", "Take 8 damage: Ironclads");
      dom.clickButton("pay-thugs-unit_thug");
      expect(sent).toEqual([payThugs]);

      dom.render(
        render(assignDamageCombat(ironclads([brutalPhysical(8)])), [hero(), toUnit("unit_thug"), toUnit("unit_0")]),
      );
      expect(dom.queryButton("assign-unit-unit_thug")).not.toBeNull();

      dom.clickButton("assign-unit-unit_0");
      dom.render(render(assignDamageCombat(ironclads([brutalPhysical(5)])), [hero(), toUnit("unit_thug")]));
      expect(panelText(dom)).toContain("5 of 8 Physical damage left");
      expect(dom.queryButton("assign-unit-unit_thug")).not.toBeNull();
    } finally {
      dom.unmount();
    }
  });
});

describe("Damage question across refused dispatches and disconnects", () => {
  it("keeps the question open when the hero answer is refused while a unit answer is in flight", () => {
    const sent: LegalAction[] = [];
    const units = [readyUnit("unit_0", UNIT_PEASANTS), readyUnit("unit_1", UNIT_UTEM_GUARDSMEN)];
    let isInFlight = false;
    const render = mountOverlay(units, sent, () => {
      if (isInFlight) return false;
      isInFlight = true;
      return true;
    });

    const dom = mountInDom(
      render(assignDamageCombat(ironclads([brutalPhysical(8)])), [hero(), toUnit("unit_0"), toUnit("unit_1")]),
    );
    try {
      dom.clickText("button", "Take 8 damage: Ironclads");
      dom.clickButton("assign-unit-unit_0");
      dom.clickButton("damage-take-all-btn");
      expect(sent).toEqual([toUnit("unit_0")]);
      expect(panelText(dom)).not.toBeNull();

      // The unit reply lands; the same question is still there for the carryover.
      isInFlight = false;
      dom.render(render(assignDamageCombat(ironclads([brutalPhysical(5)])), [hero(), toUnit("unit_1")]));
      expect(panelText(dom)).toContain("5 of 8 Physical damage left");
    } finally {
      dom.unmount();
    }
  });

  it("brings the question back after a disconnect on the same attack, and drops it if the attack changed", () => {
    const sent: LegalAction[] = [];
    const units = [readyUnit("unit_0", UNIT_PEASANTS), readyUnit("unit_1", UNIT_UTEM_GUARDSMEN)];
    const render = mountOverlay(units, sent);
    const carryover = assignDamageCombat(ironclads([brutalPhysical(5)]));

    const dom = mountInDom(
      render(assignDamageCombat(ironclads([brutalPhysical(8)])), [hero(), toUnit("unit_0"), toUnit("unit_1")]),
    );
    try {
      dom.clickText("button", "Take 8 damage: Ironclads");
      dom.clickButton("assign-unit-unit_0");

      // Session drops: no legal actions, combat state retained.
      dom.render(render(carryover, []));
      expect(panelText(dom)).toBeNull();

      // Reconnected on the same pending attack: the question returns.
      dom.render(render(carryover, [hero(), toUnit("unit_1")]));
      expect(panelText(dom)).toContain("5 of 8 Physical damage left");

      // Another drop, then the engine has moved on to a different attack: the question is gone for good.
      dom.render(render(carryover, []));
      dom.render(render(carryover, [hero(1)]));
      expect(panelText(dom)).toBeNull();
      dom.render(render(carryover, [hero(), toUnit("unit_1")]));
      expect(panelText(dom)).toBeNull();
    } finally {
      dom.unmount();
    }
  });
});

describe("Damage assignment readouts", () => {
  it("marks units whose printed resistances cover the attack element, with Cold Fire needing both Fire and Ice", () => {
    const units = [
      readyUnit("unit_altem", UNIT_ALTEM_MAGES),
      readyUnit("unit_sorc", UNIT_SORCERERS),
      readyUnit("unit_fire", UNIT_FIRE_MAGES),
      readyUnit("unit_golem", UNIT_GUARDIAN_GOLEMS),
    ];
    const state = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ hero: HERO_ARYTHEA, units })],
    });
    const unitActions = units.map(({ instanceId }) => ({ unitInstanceId: instanceId, action: toUnit(instanceId) }));
    const renderPanel = (attackDamage?: ClientEnemyAttackDamage) => (
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, [], () => {})}>
          <DamageAssignmentPanel attackDamage={attackDamage} unitActions={unitActions} onSendAction={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>
    );
    const coldFire = { ...brutalPhysical(5, 5), element: ELEMENT_COLD_FIRE, isBrutal: false };

    const dom = mountInDom(renderPanel(coldFire));
    try {
      expect(dom.queryButton("assign-unit-unit_altem")?.textContent).toContain("resists cold fire");
      expect(dom.queryButton("assign-unit-unit_sorc")?.textContent).toContain("resists cold fire");
      expect(dom.queryButton("assign-unit-unit_fire")?.textContent).not.toContain("resists");
      expect(dom.queryButton("assign-unit-unit_golem")?.textContent).not.toContain("resists");

      dom.render(renderPanel({ ...coldFire, element: ELEMENT_PHYSICAL }));
      expect(dom.queryButton("assign-unit-unit_golem")?.textContent).toContain("resists physical");
      expect(dom.queryButton("assign-unit-unit_altem")?.textContent).not.toContain("resists");

      // Without the engine's readout (old replays) no resistance is guessed.
      dom.render(renderPanel(undefined));
      expect(dom.queryButton("assign-unit-unit_golem")?.textContent).not.toContain("resists");
      expect(panelText(dom)).not.toContain("damage left");
    } finally {
      dom.unmount();
    }
  });

  it("resolves element resistance and names for every attack element", () => {
    expect(resistsElement([RESIST_FIRE, RESIST_ICE], ELEMENT_COLD_FIRE)).toBe(true);
    expect(resistsElement([RESIST_FIRE], ELEMENT_COLD_FIRE)).toBe(false);
    expect(resistsElement([RESIST_ICE], ELEMENT_ICE)).toBe(true);
    expect(resistsElement([RESIST_PHYSICAL], ELEMENT_FIRE)).toBe(false);
    expect(resistsElement([], ELEMENT_PHYSICAL)).toBe(false);
    expect(getElementInfo(ELEMENT_COLD_FIRE).name).toBe("Cold fire");
    expect(getElementInfo("unknown").name).toBe("Physical");
  });

  it("describes remaining damage with its active traits", () => {
    expect(describeAttackDamage(brutalPhysical(8))).toBe("8 Physical damage, Brutal");
    expect(describeAttackDamage({ ...brutalPhysical(2, 6), element: ELEMENT_FIRE, isBrutal: false, isPoison: true, isParalyze: true }))
      .toBe("2 of 6 Fire damage left, Poison, Paralyze");
  });

  it("names the damage move from the engine's remaining damage, falling back without it", () => {
    expect(nameDamageMove(brutalPhysical(8))).toBe("Take 8 damage");
    expect(nameDamageMove(brutalPhysical(5))).toBe("Take 5 of 8 damage");
    expect(nameDamageMove(undefined)).toBe("Take the damage");
  });
});

describe("PixiEnemyCard damage move", () => {
  beforeAll(async () => {
    if (!getYoga()) {
      await new LayoutSystem().init({
        layout: { autoUpdate: false, enableDebug: false, debugModificationCount: 50, throttle: 100 },
      });
    }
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
    damageToHeroOptions: [{ enemyIndex: 0, attackIndex: 0, action: hero() }],
    damageToUnitOptions: [],
    thugsDamagePayment: [],
  };

  it("labels the button with remaining of total damage and falls back when the readout is missing", async () => {
    const harness = createPixiDomHarness();
    const { app, overlayLayer } = createMockPixiApp();
    const renderCard = (enemy: ClientCombatEnemy) => (
      <PixiAppProvider>
        <PixiTestBinder app={app} overlayLayer={overlayLayer}>
          <PixiEnemyCard
            enemies={[{
              enemy,
              position: { x: 400, y: 240 },
              tokenRadius: 48,
              width: 200,
              isTargeted: false,
              moves: getEnemyMoves(enemy, assignDamageCombat(enemy), NO_COMBAT_ACTIONS),
            }]}
          />
        </PixiTestBinder>
      </PixiAppProvider>
    );
    const moveText = (): string => {
      const root = overlayLayer.children[0] as Container;
      const card = root.children.find((child) => child.label === "enemy-card-enemy_0") as Container;
      const button = card.children.find((child) => child.label === "move-damage") as Container;
      return (button.children.find((child) => child instanceof Text) as Text).text;
    };

    try {
      await act(async () => harness.root.render(renderCard(ironclads([brutalPhysical(8)]))));
      expect(moveText()).toBe("Take 8 damage");
      await act(async () => harness.root.render(renderCard(ironclads([brutalPhysical(5)]))));
      expect(moveText()).toBe("Take 5 of 8 damage");
      await act(async () => harness.root.render(renderCard(ironclads())));
      expect(moveText()).toBe("Take the damage");
    } finally {
      await harness.cleanup();
      app.destroy(true);
    }
  });
});

describe("CombatOverlay Volkare victory phase-track readout", () => {
  it("marks combat won once all non-Volkare troops are defeated even while Volkare remains undefeated", () => {
    const sent: LegalAction[] = [];
    const render = mountOverlay([], sent);
    const volkare = createCombatEnemy({
      instanceId: "volkare_0",
      enemyId: "volkare",
      name: "General Volkare",
      color: "red",
      attack: 3,
      attackElement: "fire",
      armor: 0,
      effectiveArmor: 0,
      fame: 0,
      abilities: ["brutal", "assassination", "arcane_immunity"],
      resistances: [],
      isDefeated: false,
      isVolkare: true,
    });
    const livingTroop = createCombatEnemy({ instanceId: "enemy_0", isDefeated: false });
    const defeatedTroop = createCombatEnemy({ instanceId: "enemy_0", isDefeated: true });

    const dom = mountInDom(
      render(
        createCombatState({ phase: COMBAT_PHASE_ATTACK, enemies: [livingTroop, volkare] }),
        ["EndCombatPhase"],
      ),
    );
    try {
      const instruction = () =>
        dom.happyWindow.document.body.querySelector(".phase-track__instruction")?.textContent?.trim();
      expect(instruction()).not.toBe("No enemy is left standing.");

      dom.render(
        render(
          createCombatState({ phase: COMBAT_PHASE_ATTACK, enemies: [defeatedTroop, volkare] }),
          ["EndCombatPhase"],
        ),
      );
      expect(instruction()).toBe("No enemy is left standing.");

      // In Block phase, combat is not yet won while Volkare's personal attack is unblocked and uncancelled.
      dom.render(
        render(
          createCombatState({
            phase: COMBAT_PHASE_BLOCK,
            enemies: [defeatedTroop, { ...volkare, isBlocked: false, isAttackCancelled: false }],
          }),
          ["EndCombatPhase"],
        ),
      );
      expect(instruction()).not.toBe("No enemy is left standing.");

      dom.render(
        render(
          createCombatState({ phase: COMBAT_PHASE_BLOCK, enemies: [defeatedTroop, { ...volkare, isBlocked: true }] }),
          ["EndCombatPhase"],
        ),
      );
      expect(instruction()).toBe("No enemy is left standing.");

      // After a Ranged/Siege troop wipeout with a surviving provoked enemy defeated in Block (e.g. Disintegrate),
      // Volkare's personal attack is cancelled (isBlocked remains false) and combat is won.
      dom.render(
        render(
          createCombatState({
            phase: COMBAT_PHASE_BLOCK,
            enemies: [defeatedTroop, { ...volkare, isBlocked: false, isAttackCancelled: true }],
          }),
          ["EndCombatPhase"],
        ),
      );
      expect(instruction()).toBe("No enemy is left standing.");

      // In Assign Damage phase, combat is not yet won while Volkare still has unassigned damage.
      dom.render(
        render(
          createCombatState({
            phase: COMBAT_PHASE_ASSIGN_DAMAGE,
            enemies: [
              defeatedTroop,
              { ...volkare, isBlocked: false, attacksDamageRemaining: [brutalPhysical(6, 6)] },
            ],
          }),
          ["EndCombatPhase"],
        ),
      );
      expect(instruction()).not.toBe("No enemy is left standing.");

      dom.render(
        render(
          createCombatState({
            phase: COMBAT_PHASE_ASSIGN_DAMAGE,
            enemies: [
              defeatedTroop,
              { ...volkare, isBlocked: false, attacksDamageRemaining: [brutalPhysical(0, 6)] },
            ],
          }),
          ["EndCombatPhase"],
        ),
      );
      expect(instruction()).toBe("No enemy is left standing.");
    } finally {
      dom.unmount();
    }
  });
});
