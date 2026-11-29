import { describe, expect, it } from "bun:test";
import {
  extractArtifactSelectionOptions,
  extractCrystalRollColorOptions,
  extractRewardSelectionActions,
} from "../legalActionUtils";
import type { LegalAction } from "../types";

describe("site conquest reward legal action extractors", () => {
  it("extracts SelectArtifact options in order", () => {
    const actions: LegalAction[] = [
      { SelectArtifact: { card_id: "banner_of_command" } },
      { SelectArtifact: { card_id: "ring_of_flame" } },
      "Undo",
    ];

    const options = extractArtifactSelectionOptions(actions);
    expect(options).toHaveLength(2);
    expect(options[0]?.cardId).toBe("banner_of_command");
    expect(options[1]?.cardId).toBe("ring_of_flame");
    expect(options[0]?.action).toEqual({ SelectArtifact: { card_id: "banner_of_command" } });
  });

  it("extracts ResolveCrystalRollColor options", () => {
    const actions: LegalAction[] = [
      { ResolveCrystalRollColor: { color: "red" } },
      { ResolveCrystalRollColor: { color: "blue" } },
      { ResolveCrystalRollColor: { color: "white" } },
    ];

    const options = extractCrystalRollColorOptions(actions);
    expect(options.map((o) => o.color)).toEqual(["red", "blue", "white"]);
  });

  it("extracts SelectReward, DisbandUnitForReward, and ForfeitUnitReward options", () => {
    const spellActions: LegalAction[] = [
      { SelectReward: { card_id: "fireball", reward_index: 0, unit_id: null } },
      { SelectReward: { card_id: "snowstorm", reward_index: 1, unit_id: null } },
    ];
    const spellParsed = extractRewardSelectionActions(spellActions);
    expect(spellParsed.cardOptions).toHaveLength(2);
    expect(spellParsed.cardOptions[0]?.cardId).toBe("fireball");
    expect(spellParsed.cardOptions[0]?.unitId).toBeNull();
    expect(spellParsed.forfeitUnitAction).toBeUndefined();

    const unitDisbandActions: LegalAction[] = [
      { DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: "herbalists" } },
      "ForfeitUnitReward",
    ];
    const unitParsed = extractRewardSelectionActions(unitDisbandActions);
    expect(unitParsed.disbandUnitOptions).toEqual([
      {
        unitInstanceId: "unit_1",
        rewardUnitId: "herbalists",
        action: { DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: "herbalists" } },
      },
    ]);
    expect(unitParsed.forfeitUnitAction).toBe("ForfeitUnitReward");
  });
});
