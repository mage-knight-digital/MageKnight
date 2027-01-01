import { describe, expect, it } from "bun:test";
import {
  VOLKARE_ATTACK_FLEE,
  VOLKARE_ATTACK_FULL_TURN,
  VOLKARE_ATTACK_LIMITED,
} from "../src/rust/types";
import { formatAction } from "../src/utils/formatAction";

describe("formatAction", () => {
  it("labels all three responses to Volkare", () => {
    for (const [decision, label] of [
      [VOLKARE_ATTACK_LIMITED, "Face Volkare (Limited)"],
      [VOLKARE_ATTACK_FULL_TURN, "Face Volkare (Full Turn)"],
      [VOLKARE_ATTACK_FLEE, "Flee"],
    ] as const) {
      expect(formatAction({ ResolveVolkareAttack: { decision } })).toBe(label);
    }
  });

  it("formats card play variants using typed fields", () => {
    expect(formatAction({ PlayCardBasic: { hand_index: 0, card_id: "march" } })).toBe(
      "Play March (basic)"
    );
    expect(
      formatAction({ PlayCardPowered: { hand_index: 1, card_id: "swiftness", mana_color: "white" } })
    ).toBe("Play Swiftness (white powered)");
    expect(
      formatAction({ PlayCardSideways: { hand_index: 2, card_id: "rage", sideways_as: "move" } })
    ).toBe("Rage sideways → Move");
  });

  it("formats BuySpell and LearnAdvancedAction using card_id", () => {
    expect(
      formatAction({ BuySpell: { card_id: "fireball", offer_index: 0, mana_color: "red" } })
    ).toBe("Buy spell: Fireball");
    expect(
      formatAction({ LearnAdvancedAction: { card_id: "ice_bolt", offer_index: 1 } })
    ).toBe("Learn AA: Ice Bolt");
    expect(
      formatAction({
        BuyLearningAdvancedAction: {
          card_id: "agility",
          offer_index: 0,
          destination: "discard",
        },
      })
    ).toBe("Learn AA (Discard): Agility");
    expect(
      formatAction({
        BuyLearningAdvancedAction: {
          card_id: "agility",
          offer_index: 0,
          destination: "hand",
        },
      })
    ).toBe("Learn AA (Hand): Agility");
  });

  it("formats movement, level-up, unit variants, and fallback variants", () => {
    expect(formatAction({ Move: { target: { q: 2, r: -1 }, cost: 2 } })).toBe("Move to (2,-1)");
    expect(
      formatAction({ ChooseLevelUpSkill: { skill_index: 0, from_common_pool: true } })
    ).toBe("Level skill #0 (common)");
    expect(formatAction("EndTurn")).toBe("End Turn");
    expect(formatAction("RotateMasterOfChaosFree")).toBe("Master of Chaos (free advance)");
    expect(formatAction({ FlipSkillBack: { skill_id: "krang_arcane_disguise" } })).toBe(
      "Flip back: Arcane Disguise",
    );
    expect(formatAction("BurnMonastery")).toBe("Burn Monastery");
    expect(formatAction({ SelectArtifact: { card_id: "banner_of_glory" } })).toBe(
      "Select Artifact: Banner of Glory"
    );
    expect(
      formatAction({
        RecruitUnit: { unit_id: "foresters", offer_index: 0, influence_cost: 5 },
      })
    ).toBe("Recruit Foresters");
    expect(
      formatAction({
        RecruitUnit: {
          unit_id: "foresters",
          offer_index: 0,
          influence_cost: 0,
          use_bonds_of_loyalty: true,
        },
      })
    ).toBe("Recruit Foresters (Bonds)");
  });

  it("formats cooperative assault actions", () => {
    expect(
      formatAction({
        ProposeCooperativeAssault: {
          hex_coord: { q: 2, r: -1 },
          invited_player_idxs: [1],
          distribution: [
            [0, 1],
            [1, 1],
          ],
        },
      })
    ).toBe("Propose cooperative assault (2,-1)");
    expect(formatAction({ RespondToCooperativeProposal: { accept: true } })).toBe(
      "Accept cooperative assault"
    );
    expect(formatAction({ RespondToCooperativeProposal: { accept: false } })).toBe(
      "Decline cooperative assault"
    );
    expect(formatAction("CancelCooperativeProposal")).toBe("Cancel cooperative assault");
  });

  it("formats PvP combat actions", () => {
    expect(formatAction({ InitiatePvp: { target_player_id: "player_1" } })).toBe("Attack Player 1");
    expect(formatAction({ ChoosePvpAttendance: { attendance: "full" } })).toBe("Full Attendance");
    expect(formatAction({ ChoosePvpAttendance: { attendance: "partial" } })).toBe(
      "Partial Attendance"
    );
    expect(formatAction("AssignPvpDamageToHero")).toBe("Assign PvP damage to Hero");
    expect(formatAction({ AssignPvpDamageToUnit: { unit_instance_id: "unit_0" } })).toBe(
      "Assign PvP damage to Unit 0"
    );
    expect(
      formatAction({ StealPvpArtifact: { card_id: "ruby_ring", location: "discard" } })
    ).toBe("Steal Ruby Ring (discard pile)");
    expect(
      formatAction({ StealPvpArtifact: { card_id: "ruby_ring", location: "play_area" } })
    ).toBe("Steal Ruby Ring (play area)");
    expect(
      formatAction({
        StealPvpArtifact: {
          card_id: "banner_of_courage",
          location: "wounded_unit",
          unit_instance_id: "unit_1",
        },
      })
    ).toBe("Steal Banner of Courage (wounded unit)");
    expect(
      formatAction({ ForcePvpRetreat: { destination: { q: 2, r: -1 }, cost: 3 } })
    ).toBe("Force retreat to (2,-1) (cost 3)");
  });
});
