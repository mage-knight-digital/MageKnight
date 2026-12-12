import { describe, expect, it, mock } from "bun:test";
import { act, type ReactNode } from "react";
import { CARD_MARCH, CARD_RAGE, MANA_BLUE, MANA_GOLD, type CardId } from "@mage-knight/shared";
import { getChoicePicture } from "../src/components/ChoicePlates/choicePicture";
import { OfferView } from "../src/components/OfferView";
import { GladeWoundDecision } from "../src/components/Overlays/GladeWoundDecision";
import { LongNightDecision } from "../src/components/Overlays/LongNightDecision";
import { ManaStealDecision } from "../src/components/Overlays/ManaStealDecision";
import { MeditationDecision } from "../src/components/Overlays/MeditationDecision";
import { PlunderDecisionOverlay } from "../src/components/Overlays/PlunderDecisionOverlay";
import { PreparationDecision } from "../src/components/Overlays/PreparationDecision";
import { PENDING_KIND_TACTIC_DECISION } from "../src/components/Overlays/tacticDecision";
import { TerrainCostReductionOverlay } from "../src/components/Overlays/TerrainCostReductionOverlay";
import { TABLE_GLYPH_ATTACK } from "../src/components/TableGlyph";
import { GameContext } from "../src/context/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import type { ClientSourceDie } from "../src/rust/generated/ClientSourceDie";
import type { ClientPendingInfo, ClientPlayer, LegalAction } from "../src/rust/types";
import { createMinimalPlayer, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const CARD_TRANQUILITY = "tranquility" as CardId;
const UNDO: LegalAction = "Undo";

const pendingOf = (kind: string, rest: Partial<ClientPendingInfo> = {}): ClientPendingInfo => ({
  kind,
  label: "",
  options: [],
  ...rest,
});

/** Puts one question to the player and reports what each answer sends to the engine. */
function ask(
  question: ReactNode,
  legalActions: LegalAction[],
  player: Partial<ClientPlayer> = {},
  dice: ClientSourceDie[] = []
) {
  const sent: LegalAction[] = [];
  const sendAction = mock((action: LegalAction) => {
    sent.push(action);
    return true;
  });
  const state = createMinimalState({ players: [createMinimalPlayer(player)], source: { dice } });
  const dom = mountInDom(
    <OverlayProvider>
      <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction)}>{question}</GameContext.Provider>
    </OverlayProvider>
  );
  // A card carries its name on the picture inside its button.
  const read = (button: HTMLElement) =>
    button.querySelector("[aria-label]")?.getAttribute("aria-label") ?? button.textContent ?? "";
  return {
    sent,
    text: () => dom.container.textContent ?? "",
    answers: () => dom.queryAll("button").map(read),
    press: (label: string) => {
      const button = dom.queryAll("button").find((entry) => read(entry).includes(label));
      if (!button) throw new Error(`No answer reads "${label}"`);
      act(() => button.click());
    },
    unmount: dom.unmount,
  };
}

describe("tactic decisions", () => {
  const decide = (data: Record<string, unknown>) => ({ ResolveTacticDecision: { data } }) as unknown as LegalAction;

  it("Mana Steal names each die by its color, says who holds it, and takes the one picked", () => {
    const dice: ClientSourceDie[] = [
      { id: "die_0", color: MANA_BLUE, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
      { id: "die_1", color: MANA_GOLD, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
      { id: "die_2", color: MANA_BLUE, isDepleted: false, takenByPlayerId: "player_1", isStolenByTactic: true },
    ];
    const steal = (index: number) => decide({ type: "mana_steal", die_index: index });
    const table = ask(
      <ManaStealDecision />,
      [steal(0), steal(2), decide({ type: "long_night_skip" })],
      { pending: pendingOf(PENDING_KIND_TACTIC_DECISION) },
      dice
    );
    try {
      const answers = table.answers();
      expect(answers.length).toBe(2);
      expect(answers[0]).toContain("Blue die");
      expect(answers[0]).not.toContain("Another player");
      expect(answers[1]).toContain("Another player holds it now.");
      table.press("Another player holds it now.");
      expect(table.sent).toEqual([steal(2)]);
    } finally {
      table.unmount();
    }
  });

  it("Long Night counts the cards it would put back and sends the matching answer", () => {
    const activate = decide({ type: "long_night_activate" });
    const skip = decide({ type: "long_night_skip" });
    const pending = pendingOf(PENDING_KIND_TACTIC_DECISION, { options: ["6"] });
    const one = ask(<LongNightDecision />, [activate, skip], { hand: [CARD_MARCH], discardCount: 1, pending });
    try {
      expect(one.text()).toContain("You hold 1 card and may draw up to 6.");
      expect(one.text()).toContain("Put 1 card from your discard pile");
      one.press("Use Long Night");
      one.press("Stop drawing");
      expect(one.sent).toEqual([activate, skip]);
    } finally {
      one.unmount();
    }

    const many = ask(<LongNightDecision />, [skip], { hand: [CARD_MARCH, CARD_RAGE], discardCount: 8, pending });
    try {
      expect(many.text()).toContain("You hold 2 cards");
      expect(many.answers().length).toBe(1);
      expect(many.answers()[0]).toContain("Stop drawing");
    } finally {
      many.unmount();
    }
  });

  it("Preparation shows the deck and takes the card at the place picked", () => {
    const take = (index: number) => decide({ type: "preparation", deck_card_index: index });
    const table = ask(<PreparationDecision />, [take(0), take(1)], {
      pending: pendingOf(PENDING_KIND_TACTIC_DECISION, { cardIds: [CARD_MARCH, CARD_RAGE] }),
    });
    try {
      table.press("Rage");
      expect(table.sent).toEqual([take(1)]);
    } finally {
      table.unmount();
    }
  });
});

describe("Meditation", () => {
  const meditate = (index: number, onTop: boolean | null) =>
    ({ ResolveMeditation: { selection_index: index, place_on_top: onTop } }) as unknown as LegalAction;

  it("picks cards out of the discard pile until you say you are done", () => {
    const done: LegalAction = "MeditationDoneSelecting";
    const table = ask(<MeditationDecision />, [meditate(0, null), meditate(1, null), done], {
      pending: pendingOf("meditation", { cardIds: [CARD_MARCH, CARD_TRANQUILITY] }),
    });
    try {
      table.press("Tranquility");
      table.press("Done");
      expect(table.sent).toEqual([meditate(1, null), done]);
    } finally {
      table.unmount();
    }
  });

  it("names both cards in the order they will be drawn", () => {
    const table = ask(
      <MeditationDecision />,
      [meditate(0, true), meditate(0, false), meditate(1, true), meditate(1, false)],
      { pending: pendingOf("meditation", { cardIds: [CARD_MARCH, CARD_RAGE] }) }
    );
    try {
      expect(table.answers()).toEqual([
        "On top: March, then Rage",
        "At the bottom: March, then Rage",
        "On top: Rage, then March",
        "At the bottom: Rage, then March",
      ]);
      table.press("On top: Rage, then March");
      expect(table.sent).toEqual([meditate(1, true)]);
    } finally {
      table.unmount();
    }
  });
});

describe("questions a place asks", () => {
  it("a Magical Glade offers only the piles that hold a Wound", () => {
    const answer = (choice: string) => ({ ResolveGladeWound: { choice } }) as LegalAction;
    const table = ask(<GladeWoundDecision />, [answer("discard"), answer("skip")], {
      pending: pendingOf("glade_wound_choice"),
    });
    try {
      expect(table.answers()).toEqual(["One from your discard pile", "Keep them all"]);
      table.press("Keep them all");
      table.press("One from your discard pile");
      expect(table.sent).toEqual([answer("skip"), answer("discard")]);
    } finally {
      table.unmount();
    }
  });

  it("a village can be plundered or left in peace, and is not asked about otherwise", () => {
    const table = ask(<PlunderDecisionOverlay />, ["PlunderSite", "DeclinePlunder"]);
    try {
      table.press("Leave it in peace");
      table.press("Plunder it");
      expect(table.sent).toEqual(["DeclinePlunder", "PlunderSite"]);
    } finally {
      table.unmount();
    }

    const elsewhere = ask(<PlunderDecisionOverlay />, ["EndTurn"]);
    try {
      expect(elsewhere.text()).toBe("");
    } finally {
      elsewhere.unmount();
    }
  });

  it("a cheaper terrain is chosen by name and can be taken back", () => {
    const cheaper = (terrain: string) => ({ ResolveTerrainCostReduction: { terrain } }) as LegalAction;
    const table = ask(<TerrainCostReductionOverlay />, [cheaper("hills"), cheaper("swamp"), UNDO], {
      pending: pendingOf("terrain_cost_reduction"),
    });
    try {
      table.press("Swamp");
      table.press("Undo");
      expect(table.sent).toEqual([cheaper("swamp"), UNDO]);
    } finally {
      table.unmount();
    }
  });
});

describe("the symbol beside an answer", () => {
  it("is shown only when the words name one thing", () => {
    expect(getChoicePicture("Gain a blue crystal")).toEqual({ kind: "mana", color: MANA_BLUE });
    expect(getChoicePicture("Attack 3")).toEqual({ kind: "glyph", name: TABLE_GLYPH_ATTACK });
    expect(getChoicePicture("Attack 3 or Block 3")).toBeNull();
    expect(getChoicePicture("Pay a blue die and a gold die")).toBeNull();
    expect(getChoicePicture("Blue City")).toBeNull();
  });
});

describe("the offers", () => {
  it("take the keyboard to the open tab and give it back when they are put away", () => {
    const state = createMinimalState({ players: [createMinimalPlayer()] });
    const table = (isVisible: boolean) => (
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, [])}>
          <button type="button" data-testid="opener">Offers</button>
          <OfferView isVisible={isVisible} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>
    );
    const dom = mountInDom(table(false));
    try {
      const opener = dom.query('[data-testid="opener"]');
      act(() => opener?.focus());
      dom.render(table(true));
      expect(document.activeElement?.textContent).toBe("Units");
      dom.render(table(false));
      expect(document.activeElement).toBe(opener);
    } finally {
      dom.unmount();
    }
  });
});
