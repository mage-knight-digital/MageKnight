import { describe, expect, it } from "bun:test";
import { getChoiceQuestion, getOnlyPayment } from "../src/components/ChoicePlates";

const ENGINE_LABEL = "Choose an option";

const answers = (...texts: string[]) => texts.map((text, index) => ({ id: String(index), text }));

describe("paying for a card", () => {
  it("returns the sole payment only when the engine offers exactly one legal payment", () => {
    const single = answers("Spend Red Die");
    expect(getOnlyPayment(single)).toEqual(single[0]!);
    expect(getChoiceQuestion(ENGINE_LABEL, single)).toBe("Pay with");
  });

  it("preserves distinct shared and Mana Steal dice even when their labels match", () => {
    const sharedAndReserved = [
      { id: "0", text: "Spend Red Die", pool: "shared" },
      { id: "1", text: "Spend Red Die", pool: "mana_steal" },
    ];
    expect(getOnlyPayment(sharedAndReserved)).toBeNull();
    expect(getChoiceQuestion(ENGINE_LABEL, sharedAndReserved)).toBe("Pay with");
  });

  it("asks when a die and a crystal would both do", () => {
    const mixed = answers("Spend Red Die", "Spend Red Crystal", "Spend Black Die and Red Crystal");
    expect(getOnlyPayment(mixed)).toBeNull();
  });

  it("keeps other answers that look alike, such as two Prowlers", () => {
    const enemies = answers("Prowlers", "Prowlers");
    expect(getOnlyPayment(enemies)).toBeNull();
    expect(getChoiceQuestion(ENGINE_LABEL, enemies)).toBe(ENGINE_LABEL);
  });
});
