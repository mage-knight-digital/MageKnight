import { describe, expect, it } from "bun:test";
import {
  formatCombatPhase,
  isRustEvent,
  narrateRustEvent,
  parseDarknessCheckEvent,
  type NarrationPlayer,
} from "../src/events/narrateRustEvent.js";
import { formatEntityName, splitPascalCase } from "../src/index.js";

const PLAYERS: readonly NarrationPlayer[] = [
  { id: "player_0", hero: "krang" },
  { id: "player_1", hero: "arythea" },
];

describe("narrateRustEvent", () => {
  it("formats cardPlayed for basic, powered with mana color, and sideways with boosted value", () => {
    expect(
      narrateRustEvent(
        {
          type: "cardPlayed",
          player_id: "player_0",
          card_id: "determination",
          mode: "basic",
          effect_description: "Block 3",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang played Determination for Block 3");

    expect(
      narrateRustEvent(
        {
          type: "cardPlayed",
          player_id: "player_0",
          card_id: "rage",
          mode: "powered",
          effect_description: "Attack 4",
          mana_color: "red",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang played Rage with red mana for Attack 4");

    expect(
      narrateRustEvent(
        {
          type: "cardPlayed",
          player_id: "player_0",
          card_id: "march",
          mode: { sideways: "block" },
          effect_description: "Block 3",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang played March sideways for Block 3");

    expect(
      narrateRustEvent(
        {
          type: "cardPlayed",
          player_id: "player_0",
          card_id: "march",
          mode: { sideways: "move" },
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang played March sideways for Move 1");
  });

  it("formats choiceResolved with chosen description and source", () => {
    expect(
      narrateRustEvent(
        {
          type: "choiceResolved",
          player_id: "player_0",
          choice_index: 0,
          card_id: "concentration",
          chosen_description: "Red Mana 1",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang chose Red Mana 1 (Concentration)");

    expect(
      narrateRustEvent(
        {
          type: "choiceResolved",
          player_id: "player_0",
          choice_index: 1,
          skill_id: "arythea_motivation",
          chosen_description: "Gain Red mana",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang chose Gain Red mana (Motivation)");
  });

  it("formats blockDeclared for fully blocked, partial multi-attack, and failed blocks", () => {
    expect(
      narrateRustEvent(
        {
          type: "blockDeclared",
          player_id: "player_0",
          enemy_id: "orc_war_beasts",
          attack_index: 0,
          block_used: 3,
          required_block: 3,
          success: true,
          enemy_fully_blocked: true,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang fully blocked Orc War Beasts (Block 3 of 3)");

    expect(
      narrateRustEvent(
        {
          type: "blockDeclared",
          player_id: "player_0",
          enemy_id: "hydra",
          attack_index: 1,
          block_used: 2,
          required_block: 2,
          success: true,
          enemy_fully_blocked: false,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang blocked Hydra attack 2 (Block 2 of 2)");

    expect(
      narrateRustEvent(
        {
          type: "blockDeclared",
          player_id: "player_0",
          enemy_id: "prowlers",
          attack_index: 0,
          block_used: 2,
          required_block: 4,
          success: false,
          enemy_fully_blocked: false,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang failed to block Prowlers (Block 2 of 4)");
  });

  it("formats attackResolved for melee/ranged/siege defeated and insufficient attacks", () => {
    expect(
      narrateRustEvent(
        {
          type: "attackResolved",
          player_id: "player_0",
          attack_type: "melee",
          enemy_ids: ["orc_war_beasts"],
          effective_attack: 5,
          total_armor: 5,
          defeated: true,
          fame_gained: 3,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang defeated Orc War Beasts for 3 Fame (Attack 5 against Armor 5)");

    expect(
      narrateRustEvent(
        {
          type: "attackResolved",
          player_id: "player_1",
          attack_type: "ranged",
          enemy_ids: ["prowlers", "diggers"],
          effective_attack: 6,
          total_armor: 6,
          defeated: true,
          fame_gained: 0,
        },
        PLAYERS,
      )?.text,
    ).toBe("Arythea defeated Prowlers, Diggers (Ranged Attack 6 against Armor 6)");

    expect(
      narrateRustEvent(
        {
          type: "attackResolved",
          player_id: "player_0",
          attack_type: "siege",
          enemy_ids: ["keep_guard"],
          effective_attack: 4,
          total_armor: 6,
          defeated: false,
          fame_gained: 0,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang could not defeat Keep Guard (Siege Attack 4 against Armor 6)");
  });

  it("formats damageAssigned for hero and unit outcomes without duplicate poison label", () => {
    expect(
      narrateRustEvent(
        {
          type: "damageAssigned",
          player_id: "player_0",
          enemy_id: "cursed_hags",
          attack_index: 0,
          damage: 3,
          wounds: 4,
          poison: true,
          paralyze: true,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang took 3 damage from Cursed Hags (4 Wounds, Poison, Paralyze)");

    expect(
      narrateRustEvent(
        {
          type: "damageAssigned",
          player_id: "player_0",
          enemy_id: "prowlers",
          attack_index: 0,
          damage: 4,
          target_unit_id: "peasants",
          wounds: 1,
          unit_destroyed: false,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang assigned 4 damage from Prowlers to Peasants (wounded)");

    expect(
      narrateRustEvent(
        {
          type: "damageAssigned",
          player_id: "player_0",
          enemy_id: "cursed_hags",
          attack_index: 0,
          damage: 3,
          target_unit_id: "peasants",
          wounds: 2,
          unit_destroyed: false,
          poison: true,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang assigned 3 damage from Cursed Hags to Peasants (poisoned)");

    expect(
      narrateRustEvent(
        {
          type: "damageAssigned",
          player_id: "player_0",
          enemy_id: "prowlers",
          attack_index: 0,
          damage: 4,
          target_unit_id: "peasants",
          wounds: 1,
          unit_destroyed: true,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang assigned 4 damage from Prowlers to Peasants (destroyed)");

    expect(
      narrateRustEvent(
        {
          type: "damageAssigned",
          player_id: "player_0",
          enemy_id: "prowlers",
          attack_index: 0,
          damage: 4,
          target_unit_id: "altem_guardians",
          wounds: 0,
          unit_destroyed: false,
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang assigned 4 damage from Prowlers to Altem Guardians (resisted)");
  });

  it("formats combatPhaseEnded and combatPhaseChanged for snake_case and PascalCase", () => {
    expect(
      narrateRustEvent(
        {
          type: "combatPhaseEnded",
          player_id: "player_0",
          phase: "ranged_siege",
          summary: "Skipped Ranged/Siege",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang skipped Ranged/Siege");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseEnded",
          player_id: "player_0",
          phase: "block",
          summary: "All attacks blocked",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang: All attacks blocked");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseEnded",
          player_id: "player_0",
          phase: "ranged_siege",
        },
        PLAYERS,
      )?.text,
    ).toBe("Krang ended the ranged and siege phase");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseChanged",
          phase: "assign_damage",
          summary: "No unblocked damage",
        },
        PLAYERS,
      )?.text,
    ).toBe("Damage phase: No unblocked damage");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseChanged",
          phase: "ranged_siege",
        },
        PLAYERS,
      )?.text,
    ).toBe("Ranged and siege phase");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseChanged",
          phase: "RangedSiege",
        },
        PLAYERS,
      )?.text,
    ).toBe("Ranged and siege phase");
  });

  it("exposes formatCombatPhase handling all snake_case Rust CombatPhase values", () => {
    expect(formatCombatPhase("ranged_siege")).toBe("Ranged and siege");
    expect(formatCombatPhase("block")).toBe("Block");
    expect(formatCombatPhase("assign_damage")).toBe("Damage");
    expect(formatCombatPhase("attack")).toBe("Attack");
  });

  it("formats enemyDefeated with positive or zero fame", () => {
    expect(
      narrateRustEvent(
        {
          type: "enemyDefeated",
          player_id: "player_0",
          enemy_id: "orc_war_beasts",
          fame_gained: 3,
        },
        PLAYERS,
      )?.text,
    ).toBe("Orc War Beasts defeated for 3 Fame");

    expect(
      narrateRustEvent(
        {
          type: "enemyDefeated",
          player_id: "player_0",
          enemy_id: "prowlers",
          fame_gained: 0,
        },
        PLAYERS,
      )?.text,
    ).toBe("Prowlers defeated");
  });

  it("tells what a selection was for, once, when it is finished", () => {
    const selection = { player_id: "player_0", kind: "attack_targets" };
    expect(narrateRustEvent({ type: "subsetSelectionStarted", ...selection }, PLAYERS)).toBeNull();
    expect(narrateRustEvent({ type: "subsetSelectionConfirmed", count: 1, ...selection }, PLAYERS)?.text)
      .toBe("Krang chose who to attack");
  });

  it("identifies Rust camelCase events and rejects legacy or malformed events", () => {
    expect(isRustEvent({ type: "cardPlayed", player_id: "player_0" })).toBe(true);
    expect(isRustEvent({ type: "turnStarted", player_id: "player_0" })).toBe(true);
    expect(isRustEvent({ type: "undone" })).toBe(true);

    expect(isRustEvent({ type: "GAME_STARTED" })).toBe(false);
    expect(isRustEvent({ type: "TURN_ENDED" })).toBe(false);
    expect(isRustEvent({ type: "PLAYER_MOVED" })).toBe(false);
    expect(isRustEvent({ type: "card_played" })).toBe(false);
    expect(isRustEvent({ type: "" })).toBe(false);
    expect(isRustEvent({ type: 123 })).toBe(false);
    expect(isRustEvent({})).toBe(false);
    expect(isRustEvent(null)).toBe(false);
    expect(isRustEvent("cardPlayed")).toBe(false);
  });

  it("says what mana paid for a card, not that a payment was chosen", () => {
    const paid = (chosen_description: string) =>
      narrateRustEvent(
        { type: "choiceResolved", player_id: "player_0", card_id: "rage", chosen_description },
        PLAYERS,
      )?.text;
    expect(paid("Spend Gold Die")).toBe("Krang paid for Rage with a gold die");
    expect(paid("Spend Red Crystal")).toBe("Krang paid for Rage with a red crystal");
    expect(paid("Spend Black Die and Red Token")).toBe("Krang paid for Rage with a black die and red token");
    expect(paid("Attack 3")).toBe("Krang chose Attack 3 (Rage)");
  });

  it("narrates ResolvePityWound", () => {
    expect(
      narrateRustEvent(
        { type: "actionTaken", player_id: "player_0", action_type: "ResolvePityWound" },
        PLAYERS,
      )?.text,
    ).toBe("Krang resolved pity wound");
  });

  it("never shows the engine's own names for actions", () => {
    const took = (action_type: string) =>
      narrateRustEvent({ type: "actionTaken", player_id: "player_0", action_type }, PLAYERS);
    // The outcome of a selection has a line of its own.
    expect(took("SubsetSelect")).toBeNull();
    expect(took("SubsetConfirm")).toBeNull();
    expect(took("AssignBanner")?.text).toBe("Krang gave a Unit a banner");
    expect(took("RotateMasterOfChaosFree")?.text).toBe("Krang advanced Master of Chaos for free");
    expect(took("FlipSkillBack")?.text).toBe("Krang flipped a skill back face-up");
    expect(took("SomethingAddedLater")?.text).toBe("Krang: something added later");
  });

  it("spells names as they are printed", () => {
    expect(formatEntityName("arythea_power_of_pain")).toBe("Power of Pain");
    expect(formatEntityName("tovak_i_dont_give_a_damn")).toBe("I Don't Give a Damn");
    expect(formatEntityName("wolfhawk_wolfs_howl")).toBe("Wolf's Howl");
    expect(formatEntityName("the_right_moment")).toBe("The Right Moment");
    expect(formatEntityName("from_the_dusk")).toBe("From the Dusk");
    expect(formatEntityName("krang")).toBe("Krang");
    expect(formatEntityName("constructor")).toBe("Constructor");
  });

  it("splits PascalCase identifiers into space-separated words", () => {
    expect(splitPascalCase("EndTurn")).toBe("End Turn");
    expect(splitPascalCase("SomethingAddedLater")).toBe("Something Added Later");
    expect(splitPascalCase("BurnMonastery")).toBe("Burn Monastery");
    expect(splitPascalCase("Move")).toBe("Move");
    expect(splitPascalCase("")).toBe("");
    expect(splitPascalCase("ALREADY_UPPER")).toBe("ALREADY_UPPER");
  });

  it("names a skill without the engine's short notes on it", () => {
    const event = {
      type: "skillUsed",
      player_id: "player_1",
      skill_id: "arythea_invocation",
      effect_description: "Discard a card, play an AA from offer",
    };
    expect(narrateRustEvent(event, PLAYERS)?.text).toBe("Arythea used Invocation");
  });

  it("puts the engine's shorthand for effects into words", () => {
    const event = {
      type: "cardPlayed",
      player_id: "player_1",
      card_id: "improvisation",
      mode: "basic",
      effect_description: "Discard card → Move 3 OR Attack 3",
    };
    expect(narrateRustEvent(event, PLAYERS)?.text).toBe(
      "Arythea played Improvisation for Discard card: Move 3 or Attack 3",
    );
  });

  it("distinguishes keeping all Wounds from discarding Wounds when resting", () => {
    expect(
      narrateRustEvent(
        { type: "subsetSelectionConfirmed", player_id: "player_0", kind: "rest_wound_discard", count: 0 },
        PLAYERS,
      )?.text,
    ).toBe("Krang kept their Wounds while resting");
    expect(
      narrateRustEvent(
        { type: "subsetSelectionConfirmed", player_id: "player_0", kind: "rest_wound_discard", count: 2 },
        PLAYERS,
      )?.text,
    ).toBe("Krang discarded Wounds while resting");
  });

  it("narrates discard_cards_for_attack subset confirmations for 0, 1, and multiple cards", () => {
    expect(
      narrateRustEvent(
        { type: "subsetSelectionConfirmed", player_id: "player_0", kind: "discard_cards_for_attack", count: 0 },
        PLAYERS,
      )?.text,
    ).toBe("Krang kept their cards");
    expect(
      narrateRustEvent(
        { type: "subsetSelectionConfirmed", player_id: "player_0", kind: "discard_cards_for_attack", count: 1 },
        PLAYERS,
      )?.text,
    ).toBe("Krang discarded 1 card for attack");
    expect(
      narrateRustEvent(
        { type: "subsetSelectionConfirmed", player_id: "player_0", kind: "discard_cards_for_attack", count: 3 },
        PLAYERS,
      )?.text,
    ).toBe("Krang discarded 3 cards for attack");
  });

  it("formats darknessCheck for both Eternal Nightfall and Day continuation", () => {
    expect(
      narrateRustEvent(
        {
          type: "darknessCheck",
          round: 1,
          die_1: "red",
          die_2: "blue",
          darkness_fallen: false,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Round 1 Darkness Check (Red, Blue): No black mana rolled — another Day dawns.",
      category: "lifecycle",
    });

    expect(
      narrateRustEvent(
        {
          type: "darknessCheck",
          round: 2,
          die_1: "gold",
          die_2: "black",
          darkness_fallen: true,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Round 2 Darkness Check (Gold, Black): Darkness has fallen! Eternal Night begins.",
      category: "lifecycle",
    });

    // Strict boolean check: non-boolean truthy value like "false" must NOT narrate Eternal Night
    expect(
      narrateRustEvent(
        {
          type: "darknessCheck",
          round: 1,
          die_1: "red",
          die_2: "blue",
          darkness_fallen: "false",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Round 1 Darkness Check (Red, Blue): No black mana rolled — another Day dawns.",
      category: "lifecycle",
    });

    // Non-string die values omit the dice label instead of throwing
    expect(
      narrateRustEvent(
        {
          type: "darknessCheck",
          round: 1,
          die_1: 123,
          die_2: "black",
          darkness_fallen: true,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Round 1 Darkness Check: Darkness has fallen! Eternal Night begins.",
      category: "lifecycle",
    });

    expect(
      parseDarknessCheckEvent({
        die1: "green",
        die2: "black",
        darknessFallen: true,
      }),
    ).toEqual({
      diceLabel: " (Green, Black)",
      darknessFallen: true,
    });
    expect(parseDarknessCheckEvent({ die_1: "red", die_2: 42, darkness_fallen: "false" })).toEqual({
      diceLabel: "",
      darknessFallen: false,
    });
  });

  it("narrates pvpCombatStarted and pvpAttendanceChosen events", () => {
    expect(
      narrateRustEvent(
        {
          type: "pvpCombatStarted",
          aggressor_id: "player_0",
          defender_id: "player_1",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang attacks Arythea!",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpCombatStarted",
          aggressorId: "player_1",
          defenderId: "player_0",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea attacks Krang!",
      category: "combat",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpAttendanceChosen",
          player_id: "player_1",
          attendance: "full",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea defends with full attendance",
      category: "combat",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpAttendanceChosen",
          player_id: "player_1",
          attendance: "partial",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea defends with partial attendance",
      category: "combat",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpCombatStarted",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Aggressor attacks Defender!",
      category: "combat",
    });
  });

  it("narrates pvpAttackDeclared, pvpAttackPassed, pvpBlockResolved, and pvpPhaseChanged events", () => {
    expect(
      narrateRustEvent(
        {
          type: "pvpAttackDeclared",
          attacker_id: "player_1",
          blocker_id: "player_0",
          phase: "ranged_siege",
          total_attack: 4,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea declares attack against Krang for 4",
      category: "combat",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpAttackPassed",
          player_id: "player_0",
          phase: "melee",
          consecutive_passes: 1,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang passes in PvP combat",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpBlockResolved",
          blocker_id: "player_0",
          attacker_id: "player_1",
          phase: "ranged_siege",
          remaining_damage: 0,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang fully blocks the attack",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpBlockResolved",
          blocker_id: "player_0",
          attacker_id: "player_1",
          phase: "ranged_siege",
          remaining_damage: 2,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang blocks, leaving 2 damage",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpPhaseChanged",
          phase: "melee",
          sub_phase: "attack",
          active_player_id: "player_0",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "PvP Melee: Attack — Krang",
      category: "combat",
      playerId: "player_0",
    });
  });

  it("narrates pvpDamageAssigned, pvpArtifactStolen, pvpForcedRetreat, and pvpCombatEnded events", () => {
    expect(
      narrateRustEvent(
        {
          type: "pvpDamageAssigned",
          attacker_id: "player_0",
          blocker_id: "player_1",
          damage: 3,
          wounds: 1,
          knocked_out: true,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang assigns 3 damage to Arythea — Arythea is knocked out!",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpDamageAssigned",
          attacker_id: "player_0",
          blocker_id: "player_1",
          damage: 3,
          target_unit_id: "peasants",
          wounds: 0,
          fortitude_negated: true,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang assigns 3 damage to Arythea's Peasants (negated by Banner of Fortitude)",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpArtifactStolen",
          attacker_id: "player_0",
          blocker_id: "player_1",
          card_id: "ruby_ring",
          location: "discard",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang steals Ruby Ring from Arythea",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpForcedRetreat",
          attacker_id: "player_0",
          blocker_id: "player_1",
          destination: { q: 2, r: 0 },
          damage_spent: 2,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang forces Arythea to retreat to (2, 0)",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpCombatEnded",
          aggressor_id: "player_0",
          defender_id: "player_1",
          outcome: "victory_by_retreat",
          victor_id: "player_0",
          loser_id: "player_1",
          fame_gained: 5,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "PvP ended: Krang drove back Arythea (+5 Fame)",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpCombatEnded",
          aggressor_id: "player_0",
          defender_id: "player_1",
          outcome: "victory_by_retreat",
          victor_id: "player_0",
          loser_id: "player_1",
          fame_gained: 5,
          keep_transferred: true,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "PvP ended: Krang drove back Arythea and captured the Keep (+5 Fame)",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpCombatEnded",
          aggressor_id: "player_0",
          defender_id: "player_1",
          outcome: "draw",
          fame_gained: 0,
          aggressor_withdrew_to: { q: 0, r: 0 },
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "PvP ended in a draw — aggressor withdrew to (0, 0)",
      category: "combat",
    });

    // Malformed runtime fields fall back safely without throwing or coercing "false" to true.
    expect(
      narrateRustEvent(
        {
          type: "pvpDamageAssigned",
          attacker_id: "player_0",
          blocker_id: "player_1",
          damage: { toString: 0 },
          knocked_out: "false",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang assigns 0 damage to Arythea",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpForcedRetreat",
          attacker_id: "player_0",
          blocker_id: "player_1",
          destination: { q: { toString: 0 }, r: 0 },
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang forces Arythea to retreat",
      category: "combat",
      playerId: "player_0",
    });

    // Additional fallback branches: unit wound without Fortitude, missing card_id, unknown outcome.
    expect(
      narrateRustEvent(
        {
          type: "pvpDamageAssigned",
          attacker_id: "player_0",
          blocker_id: "player_1",
          damage: 4,
          target_unit_id: "scouts",
          wounds: 1,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang assigns 4 damage to Arythea's Scouts (wounded)",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpArtifactStolen",
          attacker_id: "player_0",
          blocker_id: "player_1",
          location: "discard",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang steals an artifact from Arythea",
      category: "combat",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpCombatEnded",
          aggressor_id: "player_0",
          defender_id: "player_1",
          outcome: "unexpected_future_outcome",
          fame_gained: 0,
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "PvP ended in a draw",
      category: "combat",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpAttackCancelled",
          attacker_id: "player_0",
          blocker_id: "player_1",
          phase: "melee",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea cancels Krang's Melee attack",
      category: "combat",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpAttackCancelled",
          attacker_id: "player_0",
          blocker_id: "player_1",
          phase: "ranged_siege",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea cancels Krang's Ranged/Siege attack",
      category: "combat",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "pvpAttackCancelled",
          attacker_id: "player_0",
          blocker_id: "player_1",
          phase: "unexpected_phase",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea cancels Krang's PvP attack",
      category: "combat",
      playerId: "player_1",
    });
  });

  it("narrates magicalSealRemoved events", () => {
    expect(
      narrateRustEvent(
        {
          type: "magicalSealRemoved",
          player_id: "player_0",
          row: 3,
          mana_color: "blue",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang broke the Magical Seal on row 3 (Blue mana)",
      category: "lifecycle",
      playerId: "player_0",
    });
  });

  it("narrates factionTokenDrawn events in snake_case and camelCase", () => {
    expect(
      narrateRustEvent(
        {
          type: "factionTokenDrawn",
          player_id: "player_0",
          token_id: "healing_herbs",
          faction: "elementalist",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang drew Healing Herbs (Elementalist)",
      category: "progression",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "factionTokenDrawn",
          playerId: "player_1",
          tokenId: "orb_of_twilight",
          faction: "dark_crusaders",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea drew Orb of Twilight (Dark Crusaders)",
      category: "progression",
      playerId: "player_1",
    });
  });

  it("narrates UseFactionToken and DiscardFactionTokenForBonus actionTaken fallbacks", () => {
    expect(
      narrateRustEvent(
        {
          type: "actionTaken",
          player_id: "player_0",
          action_type: "UseFactionToken",
          detail: "ice_shard",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang used a faction token: ice_shard",
      category: "lifecycle",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "actionTaken",
          player_id: "player_1",
          action_type: "DiscardFactionTokenForBonus",
          detail: "fire_gem (Influence)",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea discarded a faction token: fire_gem (Influence)",
      category: "lifecycle",
      playerId: "player_1",
    });
  });

  it("narrates PreparationSelect, SparingPowerTake, and SparingPowerStash without card names", () => {
    expect(
      narrateRustEvent(
        {
          type: "actionTaken",
          player_id: "player_0",
          action_type: "PreparationSelect",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang selected a card (Preparation)",
      category: "lifecycle",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "actionTaken",
          player_id: "player_0",
          action_type: "SparingPowerTake",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang took stashed cards (Sparing Power)",
      category: "lifecycle",
      playerId: "player_0",
    });

    expect(
      narrateRustEvent(
        {
          type: "actionTaken",
          player_id: "player_1",
          action_type: "SparingPowerStash",
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea stashed a card (Sparing Power)",
      category: "lifecycle",
      playerId: "player_1",
    });
  });

  it("formats handRevealed with card names and empty hand", () => {
    expect(
      narrateRustEvent(
        {
          type: "handRevealed",
          player_id: "player_1",
          cards: ["ruby_ring", "wound"],
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Arythea revealed hand: Ruby Ring, Wound",
      category: "cards",
      playerId: "player_1",
    });

    expect(
      narrateRustEvent(
        {
          type: "handRevealed",
          player_id: "player_0",
          cards: [],
        },
        PLAYERS,
      ),
    ).toEqual({
      text: "Krang revealed hand: empty hand",
      category: "cards",
      playerId: "player_0",
    });
  });
});
