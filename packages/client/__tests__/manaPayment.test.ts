import { describe, expect, it } from "bun:test";
import { getChoiceQuestion, getDistinctAnswers, getOnlyPayment } from "../src/components/ChoicePlates";

const ENGINE_LABEL = "Choose an option";

const answers = (...texts: string[]) => texts.map((text, index) => ({ id: String(index), text }));

describe("paying for a card", () => {
  it("offers two dice of one color as one way to pay", () => {
    const dice = answers("Spend Red Die", "Spend Red Die");
    expect(getDistinctAnswers(dice)).toEqual([dice[0]!]);
    expect(getOnlyPayment(dice)).toEqual(dice[0]!);
    expect(getChoiceQuestion(ENGINE_LABEL, dice)).toBe("Pay with");
  });

  it("asks when a die and a crystal would both do", () => {
    const mixed = answers("Spend Red Die", "Spend Red Crystal", "Spend Black Die and Red Crystal");
    expect(getDistinctAnswers(mixed)).toEqual(mixed);
    expect(getOnlyPayment(mixed)).toBeNull();
  });

  it("keeps other answers that look alike, such as two Prowlers", () => {
    const enemies = answers("Prowlers", "Prowlers");
    expect(getDistinctAnswers(enemies)).toEqual(enemies);
    expect(getOnlyPayment(enemies)).toBeNull();
    expect(getChoiceQuestion(ENGINE_LABEL, enemies)).toBe(ENGINE_LABEL);
  });
});
