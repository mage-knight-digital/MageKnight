import { describe, expect, it, mock } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, useEffect } from "react";
import {
  ABILITY_ARCANE_IMMUNITY,
  ABILITY_ASSASSINATION,
  ABILITY_BRUTAL,
  ABILITY_FORTIFIED,
  ABILITY_PARALYZE,
  ABILITY_POISON,
  ABILITY_SWIFT,
  CARD_MARCH,
  CARD_RAGE,
  CARD_WOUND,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_PHYSICAL,
  HERO_ARYTHEA,
  MANA_BLACK,
  MANA_GOLD,
  MANA_RED,
  RESIST_FIRE,
  RESIST_PHYSICAL,
  TIME_OF_DAY_DAY,
  UNIT_FIRE_MAGES,
  UNIT_PEASANTS,
  type CardId,
  type RustEvent,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import {
  estimateEnemyPlateHeight,
  getEnemyTraitTags,
  partitionTraitRows,
} from "../src/components/Combat/PixiEnemyCard";
import { getEnemyStatusMathReadout } from "../src/components/Combat/combatMathPreview";
import { getEnemyMoves } from "../src/components/Combat/enemyMoves";
import {
  DamageAssignmentPanel,
  computeHeroDamageOutcome,
  computeUnitDamageOutcome,
} from "../src/components/Combat/DamageAssignmentPanel";
import {
  hasUnusedCombatPoints,
  resolveCombatSealState,
} from "../src/components/TurnActions/TurnActions";
import { getAutoResolvableSingleChoice } from "../src/components/ChoicePlates";
import {
  CardInteractionProvider,
  UnifiedCardMenu,
  getPoweredDisabledReason,
  useCardInteraction,
  type CardInteractionAction,
  type CardInteractionState,
} from "../src/components/CardInteraction";
import { CARD_INTERACTION_OPEN_MENU } from "../src/components/CardInteraction/types";
import { ChoiceSelection } from "../src/components/Overlays/ChoiceSelection";
import { getPlayedCardEffectBadges } from "../src/components/Hand/playedCards";
import {
  WOUND_COMPACT_THRESHOLD,
  computeHandCompaction,
  getCompactedRestPoses,
} from "../src/components/Hand/handFan";
import { groupCardActions } from "../src/rust/legalActionUtils";
import type { ClientCombatEnemy, ClientEnemyAttackDamage, ClientPendingInfo, LegalAction } from "../src/rust/types";
import type { CombatActions } from "../src/hooks/useCombatActions";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const CARD_DETERMINATION = "determination" as CardId;
const CARD_SWIFTNESS = "swiftness" as CardId;
const CARD_EXPLOSIVE_BOLT = "explosive_bolt" as CardId;
const CARD_POWER_OF_CRYSTALS = "power_of_crystals" as CardId;
const CARD_RUSH_OF_ADRENALINE = "rush_of_adrenaline" as CardId;
const CARD_CHILLING_STARE = "chilling_stare" as CardId;
const noop = () => {};

const EMPTY_COMBAT_ACTIONS: CombatActions = {
  canEndPhase: false,
  endPhaseAction: undefined,
  canUndo: false,
  undoAction: undefined,
  blockActions: [],
  resolveAttackAction: undefined,
  subsetSelectOptions: [],
  subsetConfirmAction: undefined,
  isSelectingTargets: false,
  hasDeclaredAttack: false,
  declaredAttackTargets: [],
  declaredAttackType: null,
  declaredAttackArmorNeeded: 0,
  damageToHeroOptions: [],
  damageToUnitOptions: [],
  thugsDamagePayment: [],
  cumbersomeActions: [],
  bannerFearActions: [],
  convertMoveToAttack: [],
  convertInfluenceToBlock: [],
  blockBoosts: [],
  payHeroesAssaultAction: undefined,
};

interface CardHandle {
  state: CardInteractionState;
  dispatch: (action: CardInteractionAction) => void;
}

function CardProbe({ handle }: { readonly handle: CardHandle }) {
  const { state, dispatch } = useCardInteraction();
  useEffect(() => {
    handle.state = state;
    handle.dispatch = dispatch;
  });
  return null;
}

describe("Wave 3: Combat Readouts, Consequence Previews, Card Flow & Table Feel", () => {
  describe("Pillar 1: Complete enemy traits, always-visible math, and Gold CTA hierarchy", () => {
    it("strips printed innate enemy traits under tokens (Decision A1) and keeps uniform 3-Band plate height across enemies", () => {
      const altemMages = createCombatEnemy({
        instanceId: "enemy_altem",
        name: "Altem Mages",
        attack: 4,
        attackElement: ELEMENT_COLD_FIRE,
        armor: 8,
        effectiveArmor: 8,
        abilities: [
          ABILITY_FORTIFIED,
          ABILITY_BRUTAL,
          ABILITY_POISON,
          ABILITY_ARCANE_IMMUNITY,
        ],
        resistances: [RESIST_PHYSICAL],
        effectiveResistances: [RESIST_PHYSICAL],
      });

      const tags = getEnemyTraitTags({
        enemy: altemMages,
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isEligibleTarget: false,
      });
      const labels = tags.map((tag) => tag.label);

      expect(labels).toEqual(["Fortified ×2"]);
      expect(labels).not.toContain("Brutal");
      expect(labels).not.toContain("Poison");
      expect(labels).not.toContain("Arcane Immune");
      expect(labels).not.toContain("Phys Res");
      expect(labels).not.toContain("Cold Fire");

      // Phase-scoped fortification: omitted once combat advances past Ranged & Siege
      expect(
        getEnemyTraitTags({
          enemy: altemMages,
          phase: COMBAT_PHASE_BLOCK,
          isAtFortifiedSite: true,
        }),
      ).toEqual([]);

      const rows = partitionTraitRows(tags, 216);
      expect(rows.length).toBe(1);

      const doubleFortHeight = estimateEnemyPlateHeight({
        enemy: altemMages,
        moves: [],
        isTargeted: false,
        phase: COMBAT_PHASE_BLOCK,
        isAtFortifiedSite: true,
        plateWidth: 216,
      });
      const plainHeight = estimateEnemyPlateHeight({
        enemy: createCombatEnemy({ abilities: [ABILITY_SWIFT] }),
        moves: [],
        isTargeted: false,
        phase: COMBAT_PHASE_BLOCK,
        plateWidth: 216,
      });
      expect(doubleFortHeight).toBe(plainHeight);
    });

    it("surfaces dynamic battlefield modifiers in strict priority order while stripping unmodified innate abilities", () => {
      const innateOnly = createCombatEnemy({
        abilities: [ABILITY_PARALYZE, ABILITY_ASSASSINATION, ABILITY_SWIFT],
      });
      expect(getEnemyTraitTags({ enemy: innateOnly })).toEqual([]);

      const modified = createCombatEnemy({
        instanceId: "summoned_1_prowlers",
        armor: 5,
        effectiveArmor: 3,
        resistances: [RESIST_PHYSICAL],
        effectiveResistances: [],
        abilities: [ABILITY_FORTIFIED],
        isBlocked: true,
      });
      const rangedLabels = getEnemyTraitTags({
        enemy: modified,
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isTargeted: true,
      }).map((tag) => tag.label);
      expect(rangedLabels).toEqual([
        "Fortified ×2",
        "Armor 5 → 3",
        "No Phys Res",
        "Summoned",
        "Targeted",
      ]);

      const attackLabels = getEnemyTraitTags({
        enemy: modified,
        phase: COMBAT_PHASE_ATTACK,
        isAtFortifiedSite: true,
        isTargeted: true,
      }).map((tag) => tag.label);
      expect(attackLabels).toEqual([
        "Armor 5 → 3",
        "No Phys Res",
        "Summoned",
        "Targeted",
        "Blocked",
      ]);
    });

    it("always shows live effective Block progress when short (Swift, Fire, Cold Fire, and 0 Block)", () => {
      const wolfRiders: ClientCombatEnemy = createCombatEnemy({
        instanceId: "enemy_wolf",
        name: "Wolf Riders",
        attack: 3,
        attackElement: ELEMENT_PHYSICAL,
        abilities: [ABILITY_SWIFT],
      });
      const fireGolems: ClientCombatEnemy = createCombatEnemy({
        instanceId: "enemy_fire",
        name: "Fire Golems",
        attack: 3,
        attackElement: ELEMENT_FIRE,
      });
      const altemMages: ClientCombatEnemy = createCombatEnemy({
        instanceId: "enemy_altem",
        name: "Altem Mages",
        attack: 4,
        attackElement: ELEMENT_COLD_FIRE,
      });
      const blockCombat = createCombatState({
        phase: COMBAT_PHASE_BLOCK,
        enemies: [wolfRiders, fireGolems, altemMages],
      });

      const zeroAcc = createZeroCombatAccumulator();
      expect(
        getEnemyStatusMathReadout(wolfRiders, blockCombat, zeroAcc, false, undefined, []),
      ).toEqual({
        label: "0/6 Swift",
        progress: 0,
        tone: "muted",
      });

      const blockFive = createZeroCombatAccumulator({
        block: 5,
        blockElements: { physical: 5, fire: 0, ice: 0, coldFire: 0 },
      });
      expect(
        getEnemyStatusMathReadout(wolfRiders, blockCombat, blockFive, false, undefined, []),
      ).toEqual({
        label: "5/6 Swift (-1)",
        progress: 5 / 6,
        tone: "warn",
      });
      expect(
        getEnemyStatusMathReadout(fireGolems, blockCombat, blockFive, false, undefined, []),
      ).toEqual({
        label: "2/3 ½ Fire (-1)",
        progress: 2 / 3,
        tone: "warn",
      });
      expect(
        getEnemyStatusMathReadout(altemMages, blockCombat, blockFive, false, undefined, []),
      ).toEqual({
        label: "2/4 ½ Cold Fire (-2)",
        progress: 2 / 4,
        tone: "warn",
      });

      // Fortified enemy in Ranged & Siege without Siege points stays legible at rest
      const fortifiedRanged = createCombatState({
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        enemies: [fireGolems],
      });
      expect(
        getEnemyStatusMathReadout(fireGolems, fortifiedRanged, zeroAcc, false, undefined, []),
      ).toEqual({
        label: "Needs Siege",
        progress: 0,
        tone: "warn",
      });
    });

    it("keeps Attack buttons in quiet slate when Attack is 0 or short, flipping to bright gold only when enough", () => {
      const targetEnemy = createCombatEnemy({ instanceId: "enemy_0", armor: 4, effectiveArmor: 4 });
      const combat = createCombatState({
        phase: COMBAT_PHASE_ATTACK,
        enemies: [targetEnemy],
        eligibleAttackTargets: ["enemy_0"],
      });
      const actions: CombatActions = {
        ...EMPTY_COMBAT_ACTIONS,
        subsetSelectOptions: [{ index: 0, action: { SubsetSelect: { index: 0 } } }],
      };

      const zeroMove = getEnemyMoves(targetEnemy, combat, actions, false, createZeroCombatAccumulator())[0];
      expect(zeroMove?.isQuiet).toBe(true);
      expect(zeroMove?.preview?.shortBadge).toBe("0/4");

      const shortAcc = createZeroCombatAccumulator({
        attack: {
          ...createZeroCombatAccumulator().attack,
          normal: 3,
          normalElements: { physical: 3, fire: 0, ice: 0, coldFire: 0 },
        },
      });
      const shortMove = getEnemyMoves(targetEnemy, combat, actions, true, shortAcc)[0];
      expect(shortMove?.isQuiet).toBe(true);

      const lethalAcc = createZeroCombatAccumulator({
        attack: {
          ...createZeroCombatAccumulator().attack,
          normal: 4,
          normalElements: { physical: 4, fire: 0, ice: 0, coldFire: 0 },
        },
      });
      const lethalMove = getEnemyMoves(targetEnemy, combat, actions, true, lethalAcc)[0];
      expect(lethalMove?.isQuiet).toBe(false);
      expect(lethalMove?.preview?.tone).toBe("pass");
    });

    it("demotes On to damage / End combat seal to quiet bronze when unused combat points can still apply", () => {
      const blockCombat = createCombatState({ phase: COMBAT_PHASE_BLOCK });
      const blockAcc = createZeroCombatAccumulator({
        block: 5,
        blockElements: { physical: 5, fire: 0, ice: 0, coldFire: 0 },
      });
      const declareBlock: LegalAction = { DeclareBlock: { enemy_instance_id: "enemy_0", attack_index: 0 } };
      const endPhase: LegalAction = "EndCombatPhase";

      expect(hasUnusedCombatPoints(blockCombat, [declareBlock, endPhase], blockAcc)).toBe(true);
      expect(hasUnusedCombatPoints(blockCombat, [endPhase], blockAcc)).toBe(false);
      expect(hasUnusedCombatPoints(blockCombat, [declareBlock, endPhase], createZeroCombatAccumulator())).toBe(false);

      const demotedSeal = resolveCombatSealState(
        COMBAT_PHASE_BLOCK,
        [declareBlock, endPhase],
        true,
        false,
        true,
      );
      expect(demotedSeal.isDemoted).toBe(true);
      expect(demotedSeal.title).toContain("Unused points");
      expect(demotedSeal.disabled).toBe(false);

      const cleanSeal = resolveCombatSealState(COMBAT_PHASE_BLOCK, [endPhase], true, false, false);
      expect(cleanSeal.isDemoted).toBeUndefined();
    });
  });

  describe("Pillar 2: Consequence-rich DamageAssignmentPanel & EnemyDetailPanel scroll-fade", () => {
    it("computes canonical Hero Wound, Poison, Paralyze, and Knockout outcomes", () => {
      const brutalPoison: ClientEnemyAttackDamage = {
        totalDamage: 8,
        remainingDamage: 8,
        element: ELEMENT_PHYSICAL,
        isBrutal: true,
        isPoison: true,
        isParalyze: false,
      };
      const nearKo = computeHeroDamageOutcome(brutalPoison, 2, 5, 0);
      expect(nearKo.woundsToHand).toBe(4);
      expect(nearKo.poisonToDiscard).toBe(4);
      expect(nearKo.isKnockout).toBe(false);
      expect(nearKo.summary).toBe("4 Wounds to hand, +4 Poison to discard");

      const ko = computeHeroDamageOutcome(brutalPoison, 2, 5, 1);
      expect(ko.isKnockout).toBe(true);
      expect(ko.knockoutWarning).toBe("Knocked out: remaining hand discarded");
    });

    it("computes canonical Unit Absorb, Resistance, Poison, and Paralyze outcomes", () => {
      const fireHit: ClientEnemyAttackDamage = {
        totalDamage: 3,
        remainingDamage: 3,
        element: ELEMENT_FIRE,
        isBrutal: false,
        isPoison: false,
        isParalyze: false,
      };
      const resisted = computeUnitDamageOutcome(fireHit, 3, [RESIST_FIRE], false);
      expect(resisted.unharmed).toBe(true);
      expect(resisted.damageAbsorbed).toBe(3);
      expect(resisted.remainingDamage).toBe(0);
      expect(resisted.summary).toBe("Absorbs 3, unharmed");

      const heavyPoison: ClientEnemyAttackDamage = {
        totalDamage: 8,
        remainingDamage: 8,
        element: ELEMENT_FIRE,
        isBrutal: false,
        isPoison: true,
        isParalyze: false,
      };
      const resistedOverflow = computeUnitDamageOutcome(heavyPoison, 3, [RESIST_FIRE], false);
      expect(resistedOverflow.damageAbsorbed).toBe(6);
      expect(resistedOverflow.remainingDamage).toBe(2);
      expect(resistedOverflow.unitPoisoned).toBe(true);
      expect(resistedOverflow.summary).toBe("Absorbs 6, wounded (2 Poison wounds), 2 damage left");

      const paralyzeHit: ClientEnemyAttackDamage = {
        totalDamage: 4,
        remainingDamage: 4,
        element: ELEMENT_PHYSICAL,
        isBrutal: false,
        isPoison: false,
        isParalyze: true,
      };
      const destroyed = computeUnitDamageOutcome(paralyzeHit, 3, [], false);
      expect(destroyed.unitDestroyed).toBe(true);
      expect(destroyed.remainingDamage).toBe(1);
      expect(destroyed.summary).toBe("Absorbs 3, destroyed by Paralyze, 1 damage left");
    });

    it("renders Knockout warning and non-breaking armor labels inside DamageAssignmentPanel", () => {
      const player = createMinimalPlayer({
        hero: HERO_ARYTHEA,
        armor: 2,
        handLimit: 5,
        units: [
          {
            instanceId: "u_peasants",
            unitId: UNIT_PEASANTS,
            level: 1,
            state: "ready",
            wounded: false,
            woundCount: 0,
          },
          {
            instanceId: "u_fire",
            unitId: UNIT_FIRE_MAGES,
            level: 3,
            state: "ready",
            wounded: false,
            woundCount: 0,
          },
        ],
      });
      const state = createMinimalState({ players: [player] });
      const attackDamage: ClientEnemyAttackDamage = {
        totalDamage: 10,
        remainingDamage: 10,
        element: ELEMENT_FIRE,
        isBrutal: true,
        isPoison: true,
        isParalyze: false,
      };

      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <DamageAssignmentPanel
              enemyName="Altem Mages"
              attackDamage={attackDamage}
              priorWoundsThisCombat={0}
              heroAction={"EndTurn" as LegalAction}
              unitActions={[
                { unitInstanceId: "u_peasants", action: "EndTurn" as LegalAction },
                { unitInstanceId: "u_fire", action: "EndTurn" as LegalAction },
              ]}
              onSendAction={noop}
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );

      try {
        const panel = document.body.querySelector('[data-testid="damage-assignment-panel"]');
        const heroBtn = panel?.querySelector('[data-testid="damage-take-all-btn"]');
        expect(heroBtn?.querySelector(".choice-plates__nowrap")?.textContent).toBe("armor 2");
        expect(heroBtn?.textContent).toContain("5 Wounds to hand, +5 Poison to discard");
        expect(heroBtn?.querySelector(".choice-plates__detail--danger")?.textContent).toBe(
          "Knocked out: remaining hand discarded",
        );

        const peasantsBtn = panel?.querySelector('[data-testid="assign-unit-u_peasants"]');
        expect(peasantsBtn?.textContent).toContain("Absorbs 3, wounded (2 Poison wounds), 7 damage left");

        const fireMagesBtn = panel?.querySelector('[data-testid="assign-unit-u_fire"]');
        expect(fireMagesBtn?.textContent).toContain("resists fire");
      } finally {
        dom.unmount();
      }
    });

    it("wires full-width ChoicePlates note bar and EnemyDetailPanel scroll-fade CSS", () => {
      const srcRoot = resolve(import.meta.dir, "../src");
      const choiceCss = readFileSync(resolve(srcRoot, "components/ChoicePlates/ChoicePlates.css"), "utf8");
      expect(choiceCss).toContain("max-width: none;");
      expect(choiceCss).toContain("width: 100%;");

      const detailCss = readFileSync(resolve(srcRoot, "components/Combat/EnemyDetailPanel.css"), "utf8");
      expect(detailCss).toContain('data-can-scroll-down="true"');
      expect(detailCss).toContain("enemy-detail-scroll-cue");
    });
  });

  describe("Pillar 3: 1-option ChoicePlate bypass, specific mana colors & multi-Wound compaction", () => {
    it("auto-resolves 1-option non-payment choices even with Undo while preserving single mana payment confirmation", () => {
      const singleBlock = [{ id: "0", text: "Block 2" }];
      expect(getAutoResolvableSingleChoice(singleBlock, true)).toEqual(singleBlock[0]!);
      expect(getAutoResolvableSingleChoice(singleBlock, false)).toEqual(singleBlock[0]!);

      const singleManaPay = [{ id: "0", text: "Spend Red Die" }];
      expect(getAutoResolvableSingleChoice(singleManaPay, true)).toBeNull();
      expect(getAutoResolvableSingleChoice(singleManaPay, false)).toEqual(singleManaPay[0]!);

      const twoChoices = [
        { id: "0", text: "Attack 2" },
        { id: "1", text: "Block 2" },
      ];
      expect(getAutoResolvableSingleChoice(twoChoices, true)).toBeNull();
    });

    it("executes Determination basic directly in Block phase when only 1 legal choice exists alongside Undo", () => {
      const playBasic: LegalAction = { PlayCardBasic: { hand_index: 0, card_id: CARD_DETERMINATION } };
      const resolveBlock: LegalAction = { ResolveChoice: { choice_index: 0 } };
      const undo: LegalAction = "Undo";
      const sent: Array<{ action: LegalAction; epoch?: number }> = [];
      const sendAction = mock((action: LegalAction, epoch?: number) => {
        sent.push({ action, epoch });
        return true;
      });
      const handle: CardHandle = { state: { type: "idle" }, dispatch: noop };

      const renderScene = (epoch: number, pending: ClientPendingInfo | null, legalActions: LegalAction[]) => (
        <OverlayProvider>
          <GameContext.Provider
            value={createMockGameContext(
              createMinimalState({
                players: [createMinimalPlayer({ hand: [CARD_DETERMINATION], pending })],
              }),
              legalActions,
              sendAction,
              { epoch },
            )}
          >
            <CardInteractionProvider>
              <CardProbe handle={handle} />
              <UnifiedCardMenu />
            </CardInteractionProvider>
          </GameContext.Provider>
        </OverlayProvider>
      );

      const dom = mountInDom(renderScene(1, null, [playBasic]));
      try {
        const cardActions = groupCardActions([playBasic]).get(0)!;
        act(() => {
          handle.dispatch({
            type: CARD_INTERACTION_OPEN_MENU,
            cardId: CARD_DETERMINATION,
            cardIndex: 0,
            snapshotEpoch: 1,
            cardActions,
          });
        });
        act(() => dom.query('button[aria-label="Play the basic effect"]')?.click());

        dom.render(
          renderScene(2, { kind: "choice", label: "Choose an option", options: ["Block 2"] }, [resolveBlock, undo]),
        );

        expect(sent).toEqual([
          { action: playBasic, epoch: 1 },
          { action: resolveBlock, epoch: 2 },
        ]);
        expect(handle.state.type).toBe("completing");
        expect(dom.queryAll("button.choice-plates__plate")).toHaveLength(0);
      } finally {
        dom.unmount();
      }
    });

    it("names the specific required mana color on disabled powered card panels when player lacks that color", () => {
      const stateWithDormantBlack = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        source: {
          dice: [
            { id: "d0", color: MANA_BLACK, isDepleted: true, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const player = createMinimalPlayer();

      expect(getPoweredDisabledReason(stateWithDormantBlack, player, true, CARD_SWIFTNESS)).toBe("Needs white mana");
      expect(getPoweredDisabledReason(stateWithDormantBlack, player, true, CARD_RAGE)).toBe("Needs red mana");
      expect(getPoweredDisabledReason(stateWithDormantBlack, player, true, CARD_DETERMINATION)).toBe("Needs blue mana");
      expect(getPoweredDisabledReason(stateWithDormantBlack, player, true, CARD_MARCH)).toBe("Needs green mana");
    });

    it("names both required colors for UE dual-color advanced actions and accepts either color", () => {
      const stateWithDormantBlack = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        source: {
          dice: [
            { id: "d0", color: MANA_BLACK, isDepleted: true, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const playerOnlyBlue = createMinimalPlayer({
        crystals: { red: 0, blue: 1, green: 0, white: 0 },
      });
      const playerOnlyWhite = createMinimalPlayer({
        crystals: { red: 0, blue: 0, green: 0, white: 1 },
      });
      const playerOnlyRed = createMinimalPlayer({
        crystals: { red: 1, blue: 0, green: 0, white: 0 },
      });
      const playerNoCrystals = createMinimalPlayer();
      const stateInBlock = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        combat: createCombatState({ phase: COMBAT_PHASE_BLOCK }),
        source: {
          dice: [
            { id: "d0", color: MANA_BLACK, isDepleted: true, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });

      expect(getPoweredDisabledReason(stateWithDormantBlack, playerOnlyBlue, true, CARD_EXPLOSIVE_BOLT)).toBe(
        "Needs white or red mana",
      );
      expect(getPoweredDisabledReason(stateWithDormantBlack, playerOnlyWhite, true, CARD_EXPLOSIVE_BOLT)).toBe(
        "Can't power now",
      );
      expect(getPoweredDisabledReason(stateInBlock, playerOnlyWhite, true, CARD_EXPLOSIVE_BOLT)).toBe(
        "Block phase only",
      );
      expect(getPoweredDisabledReason(stateInBlock, playerOnlyRed, true, CARD_EXPLOSIVE_BOLT)).toBe(
        "Block phase only",
      );
      expect(getPoweredDisabledReason(stateWithDormantBlack, playerNoCrystals, true, CARD_POWER_OF_CRYSTALS)).toBe(
        "Needs green or blue mana",
      );
      expect(getPoweredDisabledReason(stateWithDormantBlack, playerNoCrystals, true, CARD_RUSH_OF_ADRENALINE)).toBe(
        "Needs red or green mana",
      );
      expect(getPoweredDisabledReason(stateWithDormantBlack, playerNoCrystals, true, CARD_CHILLING_STARE)).toBe(
        "Needs blue or white mana",
      );
    });

    it("[P0] chains Undo cleanly instead of re-resolving a 1-option choice after Undo", () => {
      const resolveBlock: LegalAction = { ResolveChoice: { choice_index: 0 } };
      const undo: LegalAction = "Undo";
      const sent: Array<{ action: LegalAction; epoch?: number }> = [];
      const sendAction = mock((action: LegalAction, epoch?: number) => {
        sent.push({ action, epoch });
        return true;
      });
      const playerId = "player_0";
      const pendingBlock: ClientPendingInfo = {
        kind: "choice",
        label: "Choose an option",
        options: ["Block 2"],
      };
      const undoEvents = [
        {
          type: "cardPlayed",
          player_id: playerId,
          card_id: CARD_DETERMINATION,
          mode: "basic",
          effect_description: "Attack 2 OR Block 2",
        },
        {
          type: "choiceResolved",
          player_id: playerId,
          card_id: CARD_DETERMINATION,
          choice_index: 0,
          chosen_description: "Block 2",
        },
        { type: "undone", player_id: playerId },
      ] as unknown as RustEvent[];

      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider
            value={createMockGameContext(
              createMinimalState({
                players: [createMinimalPlayer({ id: playerId, pending: pendingBlock })],
              }),
              [resolveBlock, undo],
              sendAction,
              { epoch: 4, events: undoEvents },
            )}
          >
            <CardInteractionProvider>
              <ChoiceSelection />
            </CardInteractionProvider>
          </GameContext.Provider>
        </OverlayProvider>,
      );

      try {
        expect(sent).toEqual([{ action: undo, epoch: 4 }]);
      } finally {
        dom.unmount();
      }
    });

    it("[P1] does not falsely claim 'Needs red mana' for Rage in Block phase when usable Day Gold or Red mana is available", () => {
      const blockCombat = createCombatState({ phase: COMBAT_PHASE_BLOCK });
      const stateWithDayGold = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        combat: blockCombat,
        source: {
          dice: [
            { id: "d0", color: MANA_GOLD, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const playerNoCrystals = createMinimalPlayer();
      const reasonWithGold = getPoweredDisabledReason(stateWithDayGold, playerNoCrystals, true, CARD_RAGE);
      expect(reasonWithGold).not.toBe("Needs red mana");
      expect(reasonWithGold).toBe("Block phase only");

      const stateWithRedCrystal = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        combat: blockCombat,
        source: {
          dice: [
            { id: "d0", color: MANA_GOLD, isDepleted: false, takenByPlayerId: "other_player", isStolenByTactic: false },
          ],
        },
      });
      const playerWithRedCrystal = createMinimalPlayer({
        crystals: { red: 1, blue: 0, green: 0, white: 0 },
      });
      expect(
        getPoweredDisabledReason(stateWithRedCrystal, playerWithRedCrystal, true, CARD_RAGE),
      ).toBe("Block phase only");
    });

    it("[P2] displays the resolved choice badge (+2 Block) instead of truncated 'Attack 2 OR Blo...' on choice cards", () => {
      const playerId = "player_0";
      const events = [
        {
          type: "cardPlayed",
          player_id: playerId,
          card_id: CARD_DETERMINATION,
          mode: "basic",
          effect_description: "Attack 2 OR Block 2",
        },
        {
          type: "choiceResolved",
          player_id: playerId,
          card_id: CARD_DETERMINATION,
          choice_index: 0,
          chosen_description: "Block 2",
        },
      ] as unknown as RustEvent[];

      const badges = getPlayedCardEffectBadges([CARD_DETERMINATION], events, playerId);
      expect(badges.get(`${CARD_DETERMINATION}-0`)).toBe("+2 Block");

      // Mana payment choiceResolved must NOT overwrite a powered card's yielded effect badge
      const poweredEvents = [
        {
          type: "cardPlayed",
          player_id: playerId,
          card_id: CARD_SWIFTNESS,
          mode: "powered",
          mana_color: "white",
          effect_description: "Ranged Attack 3",
        },
        {
          type: "choiceResolved",
          player_id: playerId,
          card_id: CARD_SWIFTNESS,
          choice_index: 0,
          chosen_description: "Spend White Crystal",
        },
      ] as unknown as RustEvent[];
      const poweredBadges = getPlayedCardEffectBadges([CARD_SWIFTNESS], poweredEvents, playerId);
      expect(poweredBadges.get(`${CARD_SWIFTNESS}-0`)).toBe("+3 Ranged");
    });

    it("compacts >= 4 unplayable Wound cards into a single badged stack so playable cards keep wide spacing", () => {
      const smallWounds: CardId[] = [CARD_MARCH, CARD_WOUND, CARD_WOUND, CARD_WOUND];
      expect(computeHandCompaction(smallWounds, new Set([0]), "ready").isCompacted).toBe(false);

      const postKnockoutHand: CardId[] = [
        CARD_MARCH,
        CARD_RAGE,
        CARD_WOUND,
        CARD_WOUND,
        CARD_WOUND,
        CARD_WOUND,
        CARD_WOUND,
        CARD_WOUND,
      ];
      const playable = new Set([0, 1]);
      const compaction = computeHandCompaction(postKnockoutHand, playable, "ready");
      expect(compaction.isCompacted).toBe(true);
      expect(compaction.woundCount).toBe(6);
      expect(compaction.woundCount).toBeGreaterThanOrEqual(WOUND_COMPACT_THRESHOLD);
      expect(compaction.anchorIndex).toBe(2);
      expect(compaction.primaryIndices).toEqual([0, 1, 2]);
      expect(compaction.stackedIndices.size).toBe(5);

      const poses = getCompactedRestPoses(
        postKnockoutHand,
        compaction,
        120,
        "ready",
        { width: 1440, height: 900 },
        168,
      );
      expect(poses).toHaveLength(postKnockoutHand.length);
      // Playable cards 0 and 1 get generous spacing (3-slot fan, not crushed 8-card fan)
      const gapPlayable = poses[1]!.x - poses[0]!.x;
      expect(gapPlayable).toBeGreaterThan(70);
      // Trailing wounds tuck tightly behind anchor index 2
      expect(poses[3]!.x - poses[2]!.x).toBeLessThanOrEqual(8);
    });
  });

  describe("Pillar 4: Tactile game feel pulses & Night contrast", () => {
    it("defines reduced-motion-safe crystal-spend pulse, phase-beat pulse, and sharpened Night rim", () => {
      const srcRoot = resolve(import.meta.dir, "../src");
      const heroCss = readFileSync(resolve(srcRoot, "components/HeroMat/HeroMat.css"), "utf8");
      expect(heroCss).toContain("crystal-spend-pulse");
      expect(heroCss).toContain("prefers-reduced-motion: reduce");

      const phaseCss = readFileSync(resolve(srcRoot, "components/Combat/CombatPhaseTrack.css"), "utf8");
      expect(phaseCss).toContain("phase-hex-beat");
      expect(phaseCss).toContain("prefers-reduced-motion: reduce");

      const indexCss = readFileSync(resolve(srcRoot, "styles/index.css"), "utf8");
      expect(indexCss).toContain("rgb(164 176 206 / 0.58)");
    });
  });
});
