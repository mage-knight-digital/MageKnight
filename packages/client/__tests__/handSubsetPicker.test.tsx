import { describe, expect, it } from "bun:test";
import { CARD_MARCH, CARD_RAGE, TACTIC_MIDNIGHT_MEDITATION, TACTIC_RETHINK } from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider, useOverlay } from "../src/contexts/OverlayContext";
import { RethinkDecision } from "../src/components/Overlays/RethinkDecision";
import { MidnightMeditationDecision } from "../src/components/Overlays/MidnightMeditationDecision";
import { ACTION_SUBSET_CONFIRM, type LegalAction } from "../src/rust";

const SUBSET_SELECT = "SubsetSelect" as const;
import { createMockGameContext, createWirePlayer, createWireState } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

function OverlaySpy() {
  const { isOverlayActive } = useOverlay();
  return <span data-testid="overlay-active">{String(isOverlayActive)}</span>;
}

describe("HandSubsetPicker shared contract", () => {
  it("registers overlay, exposes indexed test IDs and unique labels for duplicate Rethink cards, and marks dialog modal", () => {
    const dispatched: LegalAction[] = [];
    const state = createWireState({
      players: [
        createWirePlayer({
          hand: [CARD_MARCH, CARD_MARCH, CARD_RAGE],
          selectedTactic: TACTIC_RETHINK,
          pending: {
            kind: TACTIC_RETHINK,
            label: "Rethink",
            options: [],
            selected: [1],
          },
        }),
      ],
    });
    const legalActions: LegalAction[] = [
      { [SUBSET_SELECT]: { index: 0 } },
      { [SUBSET_SELECT]: { index: 1 } },
      { [SUBSET_SELECT]: { index: 2 } },
      ACTION_SUBSET_CONFIRM,
    ];
    const ctx = createMockGameContext(state, legalActions, (action) => {
      dispatched.push(action);
    });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <OverlaySpy />
          <RethinkDecision />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      expect(dom.query('[data-testid="overlay-active"]')?.textContent).toBe("true");
      const overlay = dom.query('[data-testid="rethink-overlay"]');
      expect(overlay).not.toBeNull();
      const dialog = overlay?.querySelector('[role="dialog"]');
      expect(dialog?.getAttribute("aria-modal")).toBe("true");

      const card0 = dom.queryButton("rethink-card-0");
      const card1 = dom.queryButton("rethink-card-1");
      const card2 = dom.queryButton("rethink-card-2");
      expect(card0).not.toBeNull();
      expect(card1).not.toBeNull();
      expect(card2).not.toBeNull();

      expect(card0?.getAttribute("data-hand-index")).toBe("0");
      expect(card1?.getAttribute("data-hand-index")).toBe("1");
      expect(card2?.getAttribute("data-hand-index")).toBe("2");
      expect(card0?.getAttribute("data-card-id")).toBe(CARD_MARCH);
      expect(card1?.getAttribute("data-card-id")).toBe(CARD_MARCH);
      expect(card1?.getAttribute("aria-pressed")).toBe("true");

      const label0 = card0?.getAttribute("aria-label");
      const label1 = card1?.getAttribute("aria-label");
      const label2 = card2?.getAttribute("aria-label");
      expect(label0).toBe("March (Card 1)");
      expect(label1).toBe("March (Card 2)");
      expect(label2).toBe("Rage (Card 3)");
      expect(label0).not.toBe(label1);

      dom.clickButton("rethink-card-0");
      expect(dispatched).toEqual([{ [SUBSET_SELECT]: { index: 0 } }]);
    } finally {
      dom.unmount();
    }
  });

  it("applies the same indexed overlay and card contract to MidnightMeditationDecision", () => {
    const state = createWireState({
      players: [
        createWirePlayer({
          hand: [CARD_MARCH, CARD_MARCH],
          selectedTactic: TACTIC_MIDNIGHT_MEDITATION,
          pending: {
            kind: TACTIC_MIDNIGHT_MEDITATION,
            label: "Midnight Meditation",
            options: [],
            selected: [],
          },
        }),
      ],
    });
    const legalActions: LegalAction[] = [
      { [SUBSET_SELECT]: { index: 0 } },
      { [SUBSET_SELECT]: { index: 1 } },
      ACTION_SUBSET_CONFIRM,
    ];
    const ctx = createMockGameContext(state, legalActions);

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <MidnightMeditationDecision />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      const overlay = dom.query('[data-testid="midnight_meditation-overlay"]');
      expect(overlay).not.toBeNull();
      expect(overlay?.querySelector('[role="dialog"]')?.getAttribute("aria-modal")).toBe("true");
      expect(dom.queryButton("midnight_meditation-card-0")?.getAttribute("aria-label")).toBe("March (Card 1)");
      expect(dom.queryButton("midnight_meditation-card-1")?.getAttribute("aria-label")).toBe("March (Card 2)");
    } finally {
      dom.unmount();
    }
  });
});
