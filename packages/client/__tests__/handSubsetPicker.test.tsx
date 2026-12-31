import { describe, expect, it } from "bun:test";
import { CARD_MARCH, CARD_RAGE, CARD_WOUND, TACTIC_MIDNIGHT_MEDITATION, TACTIC_RETHINK } from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider, useOverlay } from "../src/contexts/OverlayContext";
import { DiscardCardsForAttackDecision } from "../src/components/Overlays/DiscardCardsForAttackDecision";
import { RethinkDecision } from "../src/components/Overlays/RethinkDecision";
import { MidnightMeditationDecision } from "../src/components/Overlays/MidnightMeditationDecision";
import { useCombatActions } from "../src/hooks/useCombatActions";
import {
  ACTION_SUBSET_CONFIRM,
  PENDING_KIND_ATTACK_TARGETS,
  PENDING_KIND_DISCARD_CARDS_FOR_ATTACK,
  type LegalAction,
} from "../src/rust";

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

  it("excludes Wounds and maps pool indices for DiscardCardsForAttackDecision while preserving hand index", () => {
    const dispatched: LegalAction[] = [];
    const state = createWireState({
      players: [
        createWirePlayer({
          hand: [CARD_MARCH, CARD_WOUND, CARD_RAGE],
          pending: {
            kind: PENDING_KIND_DISCARD_CARDS_FOR_ATTACK,
            label: "Select cards to discard for attack",
            options: [],
            selected: [1],
          },
        }),
      ],
    });
    const legalActions: LegalAction[] = [
      { [SUBSET_SELECT]: { index: 0 } },
      { [SUBSET_SELECT]: { index: 1 } },
      ACTION_SUBSET_CONFIRM,
    ];
    const ctx = createMockGameContext(state, legalActions, (action) => {
      dispatched.push(action);
    });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <DiscardCardsForAttackDecision />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      const overlay = dom.query(`[data-testid="${PENDING_KIND_DISCARD_CARDS_FOR_ATTACK}-overlay"]`);
      expect(overlay).not.toBeNull();
      const card0 = dom.queryButton(`${PENDING_KIND_DISCARD_CARDS_FOR_ATTACK}-card-0`);
      const card1 = dom.queryButton(`${PENDING_KIND_DISCARD_CARDS_FOR_ATTACK}-card-1`);
      const card2 = dom.queryButton(`${PENDING_KIND_DISCARD_CARDS_FOR_ATTACK}-card-2`);
      expect(card0?.getAttribute("data-card-id")).toBe(CARD_MARCH);
      expect(card0?.getAttribute("data-hand-index")).toBe("0");
      expect(card1?.getAttribute("data-card-id")).toBe(CARD_RAGE);
      expect(card1?.getAttribute("data-hand-index")).toBe("2");
      expect(card1?.getAttribute("aria-pressed")).toBe("true");
      expect(card2).toBeNull();

      dom.clickButton(`${PENDING_KIND_DISCARD_CARDS_FOR_ATTACK}-card-0`);
      expect(dispatched).toEqual([{ [SUBSET_SELECT]: { index: 0 } }]);
    } finally {
      dom.unmount();
    }
  });
});

function CombatTargetsSpy() {
  const { isSelectingTargets } = useCombatActions();
  return <span data-testid="selecting-targets">{String(isSelectingTargets)}</span>;
}

describe("useCombatActions isSelectingTargets isolation", () => {
  it("reports false for discard_cards_for_attack and true for attack_targets or null pending", () => {
    const legalActions: LegalAction[] = [
      { [SUBSET_SELECT]: { index: 0 } },
      ACTION_SUBSET_CONFIRM,
    ];

    for (const [kind, expected] of [
      [PENDING_KIND_DISCARD_CARDS_FOR_ATTACK, "false"],
      [PENDING_KIND_ATTACK_TARGETS, "true"],
      [null, "true"],
    ] as const) {
      const state = createWireState({
        players: [
          createWirePlayer({
            pending: kind === null ? null : { kind, label: kind, options: [], selected: [] },
          }),
        ],
      });
      const ctx = createMockGameContext(state, legalActions);
      const dom = mountInDom(
        <GameContext.Provider value={ctx}>
          <CombatTargetsSpy />
        </GameContext.Provider>
      );
      try {
        expect(dom.query('[data-testid="selecting-targets"]')?.textContent).toBe(expected);
      } finally {
        dom.unmount();
      }
    }
  });
});
