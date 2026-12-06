import { describe, expect, it } from "bun:test";
import {
  formatCombatPhase,
  isRustEvent,
  narrateRustEvent,
  type NarrationPlayer,
} from "../src/events/narrateRustEvent.js";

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
    ).toBe("Krang played Determination — Block 3");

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
    ).toBe("Krang played Rage (powered by Red) — Attack 4");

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
    ).toBe("Krang played March → Block 3");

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
    ).toBe("Krang played March → Move 1");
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
    ).toBe("Krang chose Gain Red mana (Arythea Motivation)");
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
    ).toBe("Krang blocked Orc War Beasts (3/3 block — fully blocked)");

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
    ).toBe("Krang blocked Hydra attack 2 (2/2 block)");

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
    ).toBe("Krang failed to block Prowlers (2/4 block)");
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
    ).toBe("Krang attacked Orc War Beasts: 5 attack vs 5 armor — DEFEATED (+3 fame)");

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
    ).toBe("Arythea attacked Prowlers, Diggers: 6 ranged attack vs 6 armor — DEFEATED");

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
    ).toBe("Krang attacked Keep Guard: 4 siege attack vs 6 armor — insufficient");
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
    ).toBe("Krang took 3 damage from Cursed Hags (4 wounds, Poison, Paralyze)");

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
    ).toBe("Krang ended Ranged & Siege phase");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseChanged",
          phase: "assign_damage",
          summary: "No unblocked damage",
        },
        PLAYERS,
      )?.text,
    ).toBe("— Assign Damage Phase — No unblocked damage");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseChanged",
          phase: "ranged_siege",
        },
        PLAYERS,
      )?.text,
    ).toBe("— Ranged & Siege Phase —");

    expect(
      narrateRustEvent(
        {
          type: "combatPhaseChanged",
          phase: "RangedSiege",
        },
        PLAYERS,
      )?.text,
    ).toBe("— Ranged & Siege Phase —");
  });

  it("exposes formatCombatPhase handling all snake_case Rust CombatPhase values", () => {
    expect(formatCombatPhase("ranged_siege")).toBe("Ranged & Siege");
    expect(formatCombatPhase("block")).toBe("Block");
    expect(formatCombatPhase("assign_damage")).toBe("Assign Damage");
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
    ).toBe("Orc War Beasts defeated! (+3 fame)");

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
    ).toBe("Prowlers defeated!");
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
});
