import { describe, expect, it } from "bun:test";
import {
  ABILITY_DEFEND,
  ABILITY_FORTIFIED,
  ABILITY_SWIFT,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  HERO_ARYTHEA,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
} from "@mage-knight/shared";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import { getCardStageRect } from "../src/components/CardInteraction/cardStageGeometry";
import {
  ENEMY_CONTROLS_BOTTOM_GAP,
  getEnemyRow,
} from "../src/components/Combat/combatLayout";
import {
  calculateEffectiveAttackPower,
  calculateEffectiveBlockPower,
  getAttackMovePreview,
  getBlockMovePreview,
} from "../src/components/Combat/combatMathPreview";
import { estimateEnemyPlateHeight } from "../src/components/Combat/PixiEnemyCard";
import { GameContext } from "../src/contexts/GameContext";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

describe("Wave 6 AAA polish unit tests", () => {
  it("computes effective attack power matching mk-engine rounding rules", () => {
    // 5 physical vs Physical resistance -> floor(5/2) = 2
    expect(
      calculateEffectiveAttackPower(
        { physical: 5, fire: 0, ice: 0, coldFire: 0 },
        [RESIST_PHYSICAL],
      ),
    ).toEqual({ effective: 2, wasHalved: true });

    // Cold Fire only resisted when BOTH Fire and Ice resistance are present
    expect(
      calculateEffectiveAttackPower(
        { physical: 0, fire: 0, ice: 0, coldFire: 4 },
        [RESIST_FIRE],
      ),
    ).toEqual({ effective: 4, wasHalved: false });
    expect(
      calculateEffectiveAttackPower(
        { physical: 0, fire: 0, ice: 0, coldFire: 5 },
        [RESIST_FIRE, RESIST_ICE],
      ),
    ).toEqual({ effective: 2, wasHalved: true });

    // Mixed efficient + inefficient: 2 ice + floor((3 phys + 2 fire) / 2) = 2 + 2 = 4
    expect(
      calculateEffectiveAttackPower(
        { physical: 3, fire: 2, ice: 2, coldFire: 0 },
        [RESIST_PHYSICAL, RESIST_FIRE],
      ),
    ).toEqual({ effective: 4, wasHalved: true });
  });

  it("computes effective block power matching mk-engine efficiency table", () => {
    // Fire attack: Ice & Cold Fire full, Physical & Fire halved
    expect(
      calculateEffectiveBlockPower(
        { physical: 3, fire: 2, ice: 2, coldFire: 1 },
        ELEMENT_FIRE,
      ),
    ).toEqual({ effective: 5, wasHalved: true });

    // Ice attack: Fire & Cold Fire full, Physical & Ice halved
    expect(
      calculateEffectiveBlockPower(
        { physical: 2, fire: 3, ice: 1, coldFire: 0 },
        ELEMENT_ICE,
      ),
    ).toEqual({ effective: 4, wasHalved: true });

    // Cold Fire attack: only Cold Fire full
    expect(
      calculateEffectiveBlockPower(
        { physical: 3, fire: 2, ice: 1, coldFire: 2 },
        ELEMENT_COLD_FIRE,
      ),
    ).toEqual({ effective: 5, wasHalved: true });

    // Physical attack: all full
    expect(
      calculateEffectiveBlockPower(
        { physical: 1, fire: 2, ice: 3, coldFire: 1 },
        ELEMENT_PHYSICAL,
      ),
    ).toEqual({ effective: 7, wasHalved: false });
  });

  it("returns accurate Attack and Block previews (Defeats, short, Needs Siege, Swift, Defend caution)", () => {
    const prowlers = createCombatEnemy({
      instanceId: "enemy_1",
      name: "Prowlers",
      armor: 3,
      effectiveArmor: 3,
      attack: 4,
      attackElement: ELEMENT_FIRE,
    });
    const combatRanged = createCombatState({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      enemies: [prowlers],
      eligibleAttackTargets: ["enemy_1"],
    });

    // Ranged 3 with 0 Siege vs fortified Prowlers -> Needs Siege
    const rangedOnly = createZeroCombatAccumulator({
      attack: {
        ...createZeroCombatAccumulator().attack,
        ranged: 3,
        rangedElements: { physical: 3, fire: 0, ice: 0, coldFire: 0 },
      },
    });
    expect(getAttackMovePreview(prowlers, combatRanged, rangedOnly, undefined, [prowlers])).toEqual({
      label: "Needs Siege",
      shortBadge: "Siege",
      tone: "warn",
    });

    // Siege 3 vs armor 3 -> Defeats
    const siegeEnough = createZeroCombatAccumulator({
      attack: {
        ...createZeroCombatAccumulator().attack,
        siege: 3,
        siegeElements: { physical: 3, fire: 0, ice: 0, coldFire: 0 },
      },
    });
    expect(getAttackMovePreview(prowlers, combatRanged, siegeEnough, undefined, [prowlers])).toEqual({
      label: "✓ Defeats (3/3)",
      shortBadge: "✓ Defeats",
      tone: "pass",
    });

    // Physical resistance cuts 5 attack to 2 vs armor 3 -> 1 short
    const physResEnemy = createCombatEnemy({
      instanceId: "enemy_2",
      armor: 3,
      effectiveArmor: 3,
      resistances: [RESIST_PHYSICAL],
      effectiveResistances: [RESIST_PHYSICAL],
    });
    const combatAtk = createCombatState({
      phase: COMBAT_PHASE_ATTACK,
      enemies: [physResEnemy],
      eligibleAttackTargets: ["enemy_2"],
    });
    const fivePhys = createZeroCombatAccumulator({
      attack: {
        ...createZeroCombatAccumulator().attack,
        normal: 5,
        normalElements: { physical: 5, fire: 0, ice: 0, coldFire: 0 },
      },
    });
    expect(getAttackMovePreview(physResEnemy, combatAtk, fivePhys, undefined, [physResEnemy])).toEqual({
      label: "1 short (2/3 ½)",
      shortBadge: "-1",
      tone: "warn",
    });

    // Unaccounted Defend enemy prevents over-promising "Defeats"
    const defender = createCombatEnemy({
      instanceId: "enemy_def",
      abilities: [ABILITY_DEFEND],
    });
    const defendCombat = createCombatState({
      phase: COMBAT_PHASE_ATTACK,
      enemies: [prowlers, defender],
      eligibleAttackTargets: ["enemy_1", "enemy_def"],
    });
    expect(
      getAttackMovePreview(
        prowlers,
        defendCombat,
        createZeroCombatAccumulator({
          attack: {
            ...createZeroCombatAccumulator().attack,
            normal: 3,
            normalElements: { physical: 3, fire: 0, ice: 0, coldFire: 0 },
          },
        }),
        undefined,
        [prowlers, defender],
      ),
    ).toEqual({
      label: "3 vs 3+ (Defend)",
      shortBadge: "3/3+",
      tone: "muted",
    });

    // Block vs Fire attack: 4 physical -> halved to 2 (2 short vs 4)
    const blockLow = createZeroCombatAccumulator({
      block: 4,
      blockElements: { physical: 4, fire: 0, ice: 0, coldFire: 0 },
    });
    expect(getBlockMovePreview(prowlers, 0, blockLow)).toEqual({
      label: "2 short (2/4 ½)",
      shortBadge: "-2",
      tone: "warn",
    });

    // Swift enemy doubles required block (3 -> 6)
    const swiftEnemy = createCombatEnemy({
      instanceId: "enemy_swift",
      attack: 3,
      attackElement: ELEMENT_PHYSICAL,
      abilities: [ABILITY_SWIFT],
    });
    const blockSix = createZeroCombatAccumulator({
      block: 6,
      blockElements: { physical: 6, fire: 0, ice: 0, coldFire: 0 },
    });
    expect(getBlockMovePreview(swiftEnemy, 0, blockSix)).toEqual({
      label: "✓ Blocks (6/6)",
      shortBadge: "✓ Blocks",
      tone: "pass",
    });
    expect(
      createCombatState({ phase: COMBAT_PHASE_BLOCK, enemies: [swiftEnemy] }).phase,
    ).toBe(COMBAT_PHASE_BLOCK);
  });

  it("keeps >= +6px clearance at 1024x768 combat CardStage without compact hysteresis revert", () => {
    const vp = { width: 1024, height: 768 };
    const phaseTrackBottom = 73;
    const stage = getCardStageRect(vp, { inCombat: true });
    const bottomLimit = stage.top - ENEMY_CONTROLS_BOTTOM_GAP;
    const prowlers = createCombatEnemy({
      instanceId: "enemy_1",
      name: "Prowlers",
      abilities: [ABILITY_FORTIFIED],
    });
    const fullReserve = estimateEnemyPlateHeight({
      enemy: prowlers,
      moves: [{ id: "target", label: "Attack this enemy" }],
      isTargeted: false,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isCompact: false,
    });
    const initialRow = getEnemyRow(vp, 3, { phaseTrackBottom, bottomLimit, plateReserveHeight: fullReserve });
    const useCompact = initialRow.isCompact;
    const finalReserve = useCompact
      ? estimateEnemyPlateHeight({
          enemy: prowlers,
          moves: [{ id: "target", label: "Attack this enemy" }],
          isTargeted: false,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isAtFortifiedSite: true,
          isCompact: true,
        })
      : fullReserve;
    const finalRow = useCompact
      ? getEnemyRow(vp, 3, { phaseTrackBottom, bottomLimit, plateReserveHeight: finalReserve })
      : initialRow;
    const plateHeight = estimateEnemyPlateHeight({
      enemy: prowlers,
      moves: [{ id: "target", label: "Attack this enemy" }],
      isTargeted: false,
      phase: COMBAT_PHASE_RANGED_SIEGE,
      isAtFortifiedSite: true,
      isCompact: useCompact,
    });
    const controlsBottom = Math.ceil(finalRow.centers[0]!.y + finalRow.tokenRadius + plateHeight);
    expect(useCompact).toBe(true);
    expect(stage.top - controlsBottom).toBeGreaterThanOrEqual(6);
  });

  it("shows live 'Choosing mana for <Card>…' preview in Chronicle while mana payment is pending", () => {
    const state = createMinimalState({
      players: [
        createMinimalPlayer({
          id: "player_0",
          hero: HERO_ARYTHEA,
          pending: {
            kind: "choice",
            label: "Choose mana source",
            options: ["Spend white crystal", "Spend gold die", "Spend white die"],
          },
        }),
      ],
    });
    const TEST_CARD_SWIFTNESS = "swiftness";
    const events = [
      { type: "turnStarted", player_id: "player_0", round: 1, time_of_day: "day" },
      {
        type: "cardPlayed",
        player_id: "player_0",
        card_id: TEST_CARD_SWIFTNESS,
        mode: "powered",
        mana_color: "white",
        effect_description: "Ranged Attack 3",
      },
    ];
    const mounted = mountInDom(
      <GameContext.Provider value={createMockGameContext(state, [], () => {}, { events })}>
        <ActivityFeed />
      </GameContext.Provider>,
    );
    try {
      const toggle = mounted.query("button.activity-feed__toggle") as HTMLButtonElement | null;
      expect(toggle?.textContent).toBe("Choosing mana for Swiftness…");
      expect(toggle?.querySelector(".activity-feed__latest--pending")).not.toBeNull();
      // Canonical Rust event remains intact in the expanded log.
      const logText = mounted.query("#activity-feed-chronicle")?.textContent ?? "";
      expect(logText).toContain("Arythea played Swiftness");
      expect(logText).toContain("Choosing mana for Swiftness…");
    } finally {
      mounted.unmount();
    }
  });
});
