import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMY_DRAGON_SUMMONER,
  ENEMY_MUMMY,
  ENEMY_SWAMP_DRAGON,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MAGICAL_SEALS_MILD,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
} from "@mage-knight/shared";
import { CombatPhaseTrack } from "../../Combat/CombatPhaseTrack";
import { GhostlyAttackOverlay } from "../GhostlyAttackOverlay";
import { GameContext } from "../../../contexts/GameContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import {
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import {
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../../Setup/SetupScreen";
import { formatAction } from "../../../utils/formatAction";
import {
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
  type LegalAction,
} from "../../../rust/types";

describe("Ghostly Attacks client UI (#505)", () => {
  it("omits Attack phase from CombatPhaseTrack when isGhostlyAttack is true", () => {
    const standardHtml = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} />
    );
    expect(standardHtml).toContain("Attack");

    const ghostlyHtml = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_ASSIGN_DAMAGE} isGhostlyAttack />
    );
    expect(ghostlyHtml).toContain("Ranged and siege");
    expect(ghostlyHtml).toContain("Block");
    expect(ghostlyHtml).toContain("Damage");
    expect(ghostlyHtml).not.toContain(`>${COMBAT_PHASE_ATTACK}<`);
    expect(ghostlyHtml).not.toContain("Match an enemy&#x27;s armor");
  });

  it("formats ResolveGhostlyAttack actions", () => {
    expect(
      formatAction({
        [ACTION_RESOLVE_GHOSTLY_ATTACK]: { decision: GHOSTLY_ATTACK_FULL_TURN },
      })
    ).toBe("Attend Fully (Full Turn)");
    expect(
      formatAction({
        [ACTION_RESOLVE_GHOSTLY_ATTACK]: { decision: GHOSTLY_ATTACK_LIMITED },
      })
    ).toBe("Limited Combat");
  });

  it("attaches variants.ghostlyAttacks for 2p+ competitive games and enforces exclusivity with Magical Seals", () => {
    const launch2p = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    const ghostlyConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      launch2p,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      true
    );
    expect(ghostlyConfig?.variants).toEqual({ ghostlyAttacks: true });

    const exclusiveConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      launch2p,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      MAGICAL_SEALS_MILD,
      true
    );
    expect(exclusiveConfig?.variants).toEqual({ magicalSeals: MAGICAL_SEALS_MILD });
    expect(VARIANT_LABEL_GHOSTLY_ATTACKS).toBe("Ghostly Attacks");
  });

  it("displays revealed attacking ghostly enemies before Full Turn vs Limited Combat decision", () => {
    const sendAction = mock(() => {});
    const fullTurnAction: LegalAction = {
      [ACTION_RESOLVE_GHOSTLY_ATTACK]: { decision: GHOSTLY_ATTACK_FULL_TURN },
    };
    const limitedAction: LegalAction = {
      [ACTION_RESOLVE_GHOSTLY_ATTACK]: { decision: GHOSTLY_ATTACK_LIMITED },
    };
    const state = createMinimalState({
      ghostlyAttacks: {
        hasBrownToken: true,
        hasRedToken: true,
        queuedAttacks: [],
        pendingAttack: {
          playerId: TEST_PLAYER_0,
          enemyIds: [ENEMY_MUMMY, ENEMY_SWAMP_DRAGON],
          tokenIds: [`${ENEMY_MUMMY}_1`, `${ENEMY_SWAMP_DRAGON}_1`],
        },
      },
    });
    const ctx = {
      ...createMockGameContext(state, [fullTurnAction, limitedAction]),
      sendAction,
      epoch: 7,
    };

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <GhostlyAttackOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      const enemiesSection = dom.query('[data-testid="ghostly-attack-enemies"]');
      expect(enemiesSection).not.toBeNull();
      const text = enemiesSection?.textContent ?? "";
      expect(text).toContain("Attacking Ghostly Enemies");
      expect(text).toContain("Mummy");
      expect(text).toContain("Swamp Dragon");
      expect(text).toContain("Armor 5");
      expect(text).toContain("Armor 9");

      const buttons = dom.queryAll(".choice-plates__plate");
      expect(buttons.length).toBe(2);
      buttons[1]?.click();
      expect(sendAction).toHaveBeenCalledWith(limitedAction, 7);
    } finally {
      dom.unmount();
    }
  });

  it("renders summon enemy details and singular heading for a single ghostly enemy", () => {
    const limitedAction: LegalAction = {
      [ACTION_RESOLVE_GHOSTLY_ATTACK]: { decision: GHOSTLY_ATTACK_LIMITED },
    };
    const state = createMinimalState({
      ghostlyAttacks: {
        hasBrownToken: true,
        hasRedToken: true,
        queuedAttacks: [],
        pendingAttack: {
          playerId: TEST_PLAYER_0,
          enemyIds: [ENEMY_DRAGON_SUMMONER],
          tokenIds: [`${ENEMY_DRAGON_SUMMONER}_1`],
        },
      },
    });
    const ctx = createMockGameContext(state, [limitedAction]);

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <GhostlyAttackOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      const enemiesSection = dom.query('[data-testid="ghostly-attack-enemies"]');
      expect(enemiesSection).not.toBeNull();
      const text = enemiesSection?.textContent ?? "";
      expect(text).toContain("Attacking Ghostly Enemy");
      expect(text).not.toContain("Attacking Ghostly Enemies");
      expect(text).toContain("Dragon Summoner");
      expect(text).toContain("Attack Summon ×2");
      expect(text).toContain("Armor 8");
      expect(text).toContain("Arcane Immunity");
      expect(text).toContain("Resists: Physical");
    } finally {
      dom.unmount();
    }
  });

  it("still renders choice plates when pendingAttack metadata is absent", () => {
    const fullTurnAction: LegalAction = {
      [ACTION_RESOLVE_GHOSTLY_ATTACK]: { decision: GHOSTLY_ATTACK_FULL_TURN },
    };
    const state = createMinimalState({});
    const ctx = createMockGameContext(state, [fullTurnAction]);

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={ctx}>
          <GhostlyAttackOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      expect(dom.query('[data-testid="ghostly-attack-enemies"]')).toBeNull();
      expect(dom.queryAll(".choice-plates__plate").length).toBe(1);
    } finally {
      dom.unmount();
    }
  });
});

