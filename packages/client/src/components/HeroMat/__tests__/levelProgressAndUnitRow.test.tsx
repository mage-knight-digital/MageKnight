import { readFileSync } from "node:fs";
import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_WOUND,
  HERO_ARYTHEA,
  MANA_RED,
  TACTIC_GREAT_START,
  TACTIC_MANA_SEARCH,
  TACTIC_MANA_STEAL,
  UNIT_FIRE_GOLEMS,
  UNIT_ICE_GOLEMS,
  UNIT_STATE_READY,
  UNIT_STATE_SPENT,
} from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { AnimationDispatcherProvider } from "../../../contexts/AnimationDispatcherContext";
import { GameContext } from "../../../contexts/GameContext";
import { GameIntroProvider } from "../../../contexts/GameIntroContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { ACTION_INITIATE_MANA_SEARCH, type LegalAction } from "../../../rust/types";
import { UnitRow } from "../../Hand/UnitRow";
import { HealingAllocationOverlay } from "../../Overlays/HealingAllocationOverlay";
import { LevelUpRewardSelection } from "../../Overlays/LevelUpRewardSelection";
import { HeroMat } from "../HeroMat";
import { describeLevelUnlock, getLevelProgressionInfo } from "../heroMatData";

describe("Wave 3 Rank #4: HeroMat Fame progression, UnitRow ribbons/resistances, Healing clarity, Level-Up 2-step", () => {
  it("computes canonical Fame bar progress, pending level-ups, and unlock summaries across Levels 1-10", () => {
    expect(describeLevelUnlock(2)).toBe("Skill and Action");
    expect(describeLevelUnlock(3)).toBe("Armor 3, Command slot");
    expect(describeLevelUnlock(5)).toBe("Hand 6, Command slot");
    expect(describeLevelUnlock(7)).toBe("Armor 4, Command slot");
    expect(describeLevelUnlock(9)).toBe("Hand 7, Command slot");

    const lv1Mid = getLevelProgressionInfo(1, 2);
    expect(lv1Mid.pendingLevelUps).toBe(0);
    expect(lv1Mid.nextLevel).toBe(2);
    expect(lv1Mid.nextThreshold).toBe(3);
    expect(lv1Mid.progressFraction).toBeCloseTo(2 / 3, 5);
    expect(lv1Mid.nextUnlockLabel).toBe("Skill and Action");

    // Negative fame clamps bar to 0
    expect(getLevelProgressionInfo(1, -2).progressFraction).toBe(0);

    // Pending single and multi-level ups
    const lv1PendingOne = getLevelProgressionInfo(1, 5);
    expect(lv1PendingOne.pendingLevelUps).toBe(1);
    expect(lv1PendingOne.progressFraction).toBe(1);

    const lv1PendingTwo = getLevelProgressionInfo(1, 9);
    expect(lv1PendingTwo.pendingLevelUps).toBe(2);

    // Max level 10
    const lv10 = getLevelProgressionInfo(10, 75);
    expect(lv10.nextLevel).toBeNull();
    expect(lv10.nextUnlockLabel).toBeNull();
    expect(lv10.progressFraction).toBe(1);
  });

  it("renders Fame progress bar, level forecast, and spent/actionable tactic status on HeroMat", () => {
    const spentTacticPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      level: 2,
      fame: 5,
      selectedTactic: TACTIC_GREAT_START,
      tacticFlipped: false,
    });
    const htmlSpent = renderToStaticMarkup(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider
            value={createMockGameContext(createMinimalState({ players: [spentTacticPlayer] }), [])}
          >
            <HeroMat />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    expect(htmlSpent).toContain('data-testid="hero-mat-fame-bar"');
    expect(htmlSpent).toContain('data-testid="hero-mat-level-forecast"');
    expect(htmlSpent).toContain("Lv 3: Armor 3, Command slot");
    expect(htmlSpent).toContain("hero-mat__tactic--spent");
    expect(htmlSpent).toContain('data-testid="hero-mat-tactic-status"');
    expect(htmlSpent).toContain(">Used<");
    expect(htmlSpent).toContain('data-testid="hero-mat-tactic-closer-caption"');
    expect(htmlSpent).toContain("#5 Great Start");

    const readyPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      level: 1,
      fame: 4,
      selectedTactic: TACTIC_MANA_SEARCH,
    });
    const htmlReady = renderToStaticMarkup(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider
            value={createMockGameContext(
              createMinimalState({ players: [readyPlayer] }),
              [ACTION_INITIATE_MANA_SEARCH],
            )}
          >
            <HeroMat />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    expect(htmlReady).toContain("Level 2 ready at end of turn");
    expect(htmlReady).toContain(">Use now<");

    const stolenDiePlayer = createMinimalPlayer({
      selectedTactic: TACTIC_MANA_STEAL,
      stolenManaDie: { dieId: "die_1", color: MANA_RED, isUsed: false },
    });
    const htmlDie = renderToStaticMarkup(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider
            value={createMockGameContext(createMinimalState({ players: [stolenDiePlayer] }), [])}
          >
            <HeroMat />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    expect(htmlDie).toContain(">Die held<");
  });

  it("renders UnitRow top status ribbon and high-contrast Resistance badges", () => {
    const html = renderToStaticMarkup(
      <UnitRow
        units={[
          {
            instanceId: "u_fire",
            unitId: UNIT_FIRE_GOLEMS,
            level: 3,
            state: UNIT_STATE_READY,
            wounded: true,
            woundCount: 2,
          },
          {
            instanceId: "u_ice",
            unitId: UNIT_ICE_GOLEMS,
            level: 3,
            state: UNIT_STATE_SPENT,
            wounded: false,
            woundCount: 0,
          },
        ]}
        commandTokens={2}
        viewMode="ready"
        activations={new Map()}
        openUnitId={null}
        onOpenChange={() => {}}
      />,
    );

    expect(html).toContain('data-testid="unit-condition-u_fire"');
    expect(html).toContain("unit-row__condition--wounded");
    expect(html).toContain("2 Wounds");
    expect(html).toContain('data-testid="unit-resistances-u_fire"');
    expect(html).toContain("Phys");
    expect(html).toContain("Fire");

    expect(html).toContain('data-testid="unit-condition-u_ice"');
    expect(html).toContain("unit-row__condition--spent");
    expect(html).toContain("Spent");
    expect(html).toContain('data-testid="unit-resistances-u_ice"');
    expect(html).toContain("Ice");
  });

  it("renders structured chips (zero middle-dot glue), poison rules note, and live allocation summary in HealingAllocationOverlay", () => {
    const player = createMinimalPlayer({
      hand: [CARD_WOUND],
      healingPoints: 4,
      units: [
        {
          instanceId: "u_golem",
          unitId: UNIT_FIRE_GOLEMS,
          level: 3,
          state: UNIT_STATE_READY,
          wounded: true,
          woundCount: 2,
        },
      ],
    });
    const actions: LegalAction[] = [{ SpendHealingOnUnit: { unit_instance_id: "u_golem" } }];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(createMinimalState({ players: [player] }), actions)}
        >
          <HealingAllocationOverlay isOpen onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>,
    );

    expect(html).toContain('data-testid="healing-poison-note"');
    expect(html).toContain("Poisoned units take 2 Wounds");
    expect(html).toContain("Poisoned: 2 Wounds");
    expect(html).not.toContain(" · ");
    expect(html).toContain('data-testid="healing-allocation-summary"');
    expect(html).toContain("Use + to choose wounds to heal.");
  });

  it("frames even-level LevelUpRewardSelection explicitly as step 1 of 2 and step 2 of 2", () => {
    const step1Player = createMinimalPlayer({
      pending: {
        kind: "level_up_reward",
        label: "Level Up",
        options: [],
        levelUpData: {
          level: 2,
          drawnSkills: ["arythea_dark_paths", "arythea_burning_power"],
          commonPoolSkills: [],
        },
      },
    });
    const step1Html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(createMinimalState({ players: [step1Player] }), [
            { ChooseLevelUpSkill: { skill_index: 0, from_common_pool: false } },
          ])}
        >
          <LevelUpRewardSelection />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    expect(step1Html).toContain("Level 2, step 1 of 2: choose a Skill");

    const step2Html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(createMinimalState({ players: [step1Player] }), [
            { ChooseLevelUpAdvancedAction: { advanced_action_id: "ambush" } },
          ])}
        >
          <LevelUpRewardSelection />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    expect(step2Html).toContain("Level 2, step 2 of 2: choose an Advanced Action");
  });

  it("stacks hovered UnitRow and TacticRow cards strictly above focused siblings", () => {
    const readZIndex = (css: string, selector: string): number => {
      const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const match = css.match(new RegExp(`${escaped}\\s*\\{[^}]*z-index:\\s*(-?\\d+)`));
      expect(match, `expected z-index rule for ${selector}`).not.toBeNull();
      return Number(match![1]);
    };

    const unitCss = readFileSync(new URL("../../Hand/UnitRow.css", import.meta.url), "utf8");
    const unitRest = readZIndex(unitCss, ".unit-row > li");
    const unitFocusWithin = readZIndex(unitCss, ".unit-row > li:focus-within");
    const unitFocusVisible = readZIndex(unitCss, ".unit-row > li:has(:focus-visible)");
    const unitHover = readZIndex(unitCss, ".unit-row > li:hover");
    const unitRaised = readZIndex(unitCss, ".unit-row > li.unit-row__place--raised");
    expect(unitRest).toBeLessThan(unitFocusWithin);
    expect(unitFocusWithin).toBeLessThan(unitFocusVisible);
    expect(unitFocusVisible).toBeLessThan(unitHover);
    expect(unitHover).toBeLessThan(unitRaised);

    const tacticCss = readFileSync(new URL("../../Hand/TacticRow.css", import.meta.url), "utf8");
    const tacticRest = readZIndex(tacticCss, ".tactic-row__cards > li");
    const tacticFocusWithin = readZIndex(tacticCss, ".tactic-row__cards > li:focus-within");
    const tacticFocusVisible = readZIndex(tacticCss, ".tactic-row__cards > li:has(:focus-visible)");
    const tacticHover = readZIndex(tacticCss, ".tactic-row__cards > li:hover");
    expect(tacticRest).toBeLessThan(tacticFocusWithin);
    expect(tacticFocusWithin).toBeLessThan(tacticFocusVisible);
    expect(tacticFocusVisible).toBeLessThan(tacticHover);
  });
});
