import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_RANGED_SIEGE,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MAGICAL_SEALS_MILD,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
} from "@mage-knight/shared";
import { CombatPhaseTrack } from "../../Combat/CombatPhaseTrack";
import {
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../../Setup/SetupScreen";
import { formatAction } from "../../../utils/formatAction";
import {
  ACTION_RESOLVE_GHOSTLY_ATTACK,
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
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
});
