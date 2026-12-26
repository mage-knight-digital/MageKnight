import { describe, expect, it } from "bun:test";
import { narrateRustEvent } from "@mage-knight/shared";
import { decodeServerMessage, isActionToken } from "../src/rust/decodeServerMessage";
import { extractInteractiveCombatColorActions } from "../src/rust/legalActionUtils";
import type { LegalAction } from "../src/rust/types";

describe("Interactive Combat client contract & narration (#488)", () => {
  it("extracts SelectInteractiveCombatColor actions in wire order", () => {
    const actions: LegalAction[] = [
      { SelectInteractiveCombatColor: { color: "red" } },
      { SelectInteractiveCombatColor: { color: "blue" } },
      "Undo",
    ];
    const extracted = extractInteractiveCombatColorActions(actions);
    expect(extracted.map((o) => o.color)).toEqual(["red", "blue"]);
  });

  it("validates SelectInteractiveCombatColor payloads strictly", () => {
    expect(isActionToken({ SelectInteractiveCombatColor: { color: "white" } })).toBe(true);
    expect(isActionToken({ SelectInteractiveCombatColor: { color: "purple" } })).toBe(false);
    expect(isActionToken({ SelectInteractiveCombatColor: {} })).toBe(false);
  });

  it("validates interactiveCombatEnabled on lobby_update and rejects invalid values", () => {
    const baseLobby = {
      type: "lobby_update",
      lobby: {
        gameId: "ROOM42",
        scenarioId: "first_reconnaissance_2p",
        playerCount: 2,
        status: "lobby",
        slots: [
          { playerId: "p0", heroId: "tovak", ready: true },
          { playerId: "p1", heroId: "arythea", ready: false },
        ],
        interactiveCombatEnabled: true,
      },
    };
    expect(decodeServerMessage(JSON.stringify(baseLobby))).not.toBeNull();
    expect(
      decodeServerMessage(
        JSON.stringify({
          ...baseLobby,
          lobby: { ...baseLobby.lobby, interactiveCombatEnabled: "yes" },
        }),
      ),
    ).toBeNull();
  });

  it("narrates interactiveCombatDieSelected and interactiveCombatDieRevealed without leaking color", () => {
    const players = [
      { id: "p0", hero: "tovak" },
      { id: "p1", hero: "arythea" },
    ];
    const selected = narrateRustEvent(
      {
        type: "interactiveCombatDieSelected",
        overseer_id: "p1",
        fighting_player_id: "p0",
      },
      players,
    );
    expect(selected?.text).toBe("Arythea secretly chose the Interactive Combat mana die for Tovak");

    const notWhite = narrateRustEvent(
      {
        type: "interactiveCombatDieRevealed",
        fighting_player_id: "p0",
        phase: "ranged_siege",
      },
      players,
    );
    expect(notWhite?.text).toBe("Interactive Combat (Tovak): It is not White");

    const notRed = narrateRustEvent(
      {
        type: "interactiveCombatDieRevealed",
        fighting_player_id: "p0",
        phase: "block",
      },
      players,
    );
    expect(notRed?.text).toBe("Interactive Combat (Tovak): It is not Red");

    const revealed = narrateRustEvent(
      {
        type: "interactiveCombatDieRevealed",
        fighting_player_id: "p0",
        phase: "attack",
        revealed_color: "blue",
      },
      players,
    );
    expect(revealed?.text).toBe("Interactive Combat die revealed for Tovak: Blue");
  });
});
