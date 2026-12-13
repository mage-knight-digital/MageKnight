import { describe, expect, it } from "bun:test";
import { getAnswerTexts } from "../src/components/ChoicePlates";

describe("answers in plain words", () => {
  it("names the mana, under a question that says it is paid with", () => {
    expect(getAnswerTexts(["Spend Gold Die", "Spend Black Die and Red Token"])).toEqual([
      "Gold die",
      "Black die and red token",
    ]);
  });

  it("says what happens the way the cards do", () => {
    expect(getAnswerTexts(["Healing 1", "Draw 1"])).toEqual(["Heal 1", "Draw a card"]);
    expect(getAnswerTexts(["Healing 2", "Draw 2"])).toEqual(["Heal 2", "Draw 2 cards"]);
  });

  it("leaves out what follows when it is the same for every answer", () => {
    expect(
      getAnswerTexts(["Discard Promise → Move 3 OR Attack 3", "Discard Threaten → Move 3 OR Attack 3"]),
    ).toEqual(["Discard Promise", "Discard Threaten"]);
  });

  it("keeps what follows when the answers differ in it, or when there is only one", () => {
    expect(getAnswerTexts(["Pay red → Attack 3 OR Block 3", "Pay blue → Block 5"])).toEqual([
      "Pay red: Attack 3 or Block 3",
      "Pay blue: Block 5",
    ]);
    expect(getAnswerTexts(["Discard Promise → Move 3"])).toEqual(["Discard Promise: Move 3"]);
  });

  it("leaves other answers alone", () => {
    expect(getAnswerTexts(["Attack 4", "Prowlers"])).toEqual(["Attack 4", "Prowlers"]);
  });
});
