import { describe, expect, it, mock } from "bun:test";
import { act, type ReactNode } from "react";
import {
  CARD_MARCH,
  CARD_RAGE,
  CARD_WOUND,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  type CardId,
} from "@mage-knight/shared";
import { GameContext } from "../src/context/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { HandCardQuestion } from "../src/components/Overlays/HandCardQuestion";
import { RestCompletionOverlay } from "../src/components/Overlays/RestCompletionOverlay";
import { RewardSelection } from "../src/components/Overlays/RewardSelection";
import { getSpokenQuestion } from "../src/components/Overlays/spokenAnswers";
import { getPieceHeight, PIECE_CARD, PIECE_GAP, PIECE_SKILL } from "../src/components/PiecePicker";
import { getPieceAspect } from "../src/components/PiecePicker/pieceFace";
import { getRowCount } from "../src/components/PiecePicker/pieceLayout";
import { TableQuestion } from "../src/components/TableQuestion";
import { HotkeyHelp } from "../src/components/RoundBoard/HotkeyHelp";
import { getFreeMoves } from "../src/components/TurnActions/FreeMoves";
import type { ClientPendingInfo, ClientPlayer, LegalAction } from "../src/rust/types";
import { createMinimalPlayer, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const UNDO: LegalAction = "Undo";

function ask(question: ReactNode, player: Partial<ClientPlayer>, legalActions: LegalAction[]) {
  const sendAction = mock((_action: LegalAction) => {});
  const context = createMockGameContext(
    createMinimalState({ players: [createMinimalPlayer(player)] }),
    legalActions,
    sendAction
  );
  const dom = mountInDom(
    <OverlayProvider>
      <GameContext.Provider value={context}>{question}</GameContext.Provider>
    </OverlayProvider>
  );
  const cards = () => dom.queryAll("[data-card-id]");
  const click = (button: HTMLElement | undefined) => {
    if (!button) throw new Error("Nothing there to click");
    act(() => button.click());
  };
  const press = (label: string) => {
    const button = dom.queryAll("button").find((entry) => entry.textContent?.includes(label));
    if (!button) throw new Error(`No button reads "${label}"`);
    click(button);
  };
  return { sendAction, cards, click, press, unmount: dom.unmount };
}

function pendingOf(kind: string, rest: Partial<ClientPendingInfo> = {}): ClientPendingInfo {
  return { kind, label: "", options: [], ...rest };
}

describe("resting", () => {
  const restWith = (index: number | null): LegalAction => ({ CompleteRest: { discard_hand_index: index } });

  it("offers only the cards the rules let you discard, by their place in the hand", () => {
    const table = ask(
      <RestCompletionOverlay />,
      { isResting: true, hand: [CARD_WOUND, CARD_RAGE, CARD_MARCH] },
      [restWith(1), restWith(2), UNDO]
    );
    try {
      expect(table.cards().map((card) => card.dataset["cardId"])).toEqual([CARD_RAGE, CARD_MARCH]);
      table.click(table.cards()[1]);
      expect(table.sendAction).toHaveBeenCalledWith(restWith(2));
      table.press("Undo");
      expect(table.sendAction).toHaveBeenLastCalledWith(UNDO);
    } finally {
      table.unmount();
    }
  });

  it("asks about Wounds after the first card, counting the Wounds alone", () => {
    const pickSecond: LegalAction = { SubsetSelect: { index: 1 } };
    const table = ask(
      <RestCompletionOverlay />,
      {
        isResting: true,
        hand: [CARD_MARCH, CARD_WOUND, CARD_WOUND],
        pending: pendingOf("rest_wound_discard", { selected: [0] }),
      },
      [pickSecond, "SubsetConfirm"]
    );
    try {
      const wounds = table.cards() as HTMLButtonElement[];
      expect(wounds.map((card) => card.dataset["cardId"])).toEqual([CARD_WOUND, CARD_WOUND]);
      expect(wounds.map((card) => card.getAttribute("aria-pressed"))).toEqual(["true", "false"]);
      expect(wounds[0]?.disabled).toBe(true);
      table.click(wounds[1]);
      expect(table.sendAction).toHaveBeenCalledWith(pickSecond);
      table.press("Discard one Wound");
      expect(table.sendAction).toHaveBeenLastCalledWith("SubsetConfirm");
    } finally {
      table.unmount();
    }
  });

  it("lets you finish with an empty hand", () => {
    const table = ask(<RestCompletionOverlay />, { isResting: true, hand: [] }, [restWith(null)]);
    try {
      table.press("Finish resting");
      expect(table.sendAction).toHaveBeenCalledWith(restWith(null));
    } finally {
      table.unmount();
    }
  });
});

describe("a free Unit with every Command token in use", () => {
  it("waits for the Unit that leaves before one can join", () => {
    const swap: LegalAction = {
      DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: UNIT_PEASANTS },
    };
    const table = ask(
      <RewardSelection />,
      {
        units: [{ instanceId: "unit_1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }],
        pending: pendingOf("site_reward_choice"),
      },
      [swap, "ForfeitUnitReward"]
    );
    try {
      const [, waiting] = table.cards() as HTMLButtonElement[];
      expect(waiting?.disabled).toBe(true);
      table.click(table.cards()[0]);
      table.click(table.cards()[1]);
      expect(table.sendAction).toHaveBeenCalledWith(swap);
      table.press("Take no Unit");
      expect(table.sendAction).toHaveBeenLastCalledWith("ForfeitUnitReward");
    } finally {
      table.unmount();
    }
  });

  it("resets the leaving-Unit choice when a new reward decision starts", () => {
    const swap: LegalAction = {
      DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: UNIT_PEASANTS },
    };
    const sendAction = mock((_action: LegalAction) => {});
    const player = createMinimalPlayer({
      units: [{ instanceId: "unit_1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }],
      pending: pendingOf("site_reward_choice"),
    });
    const renderReward = (epoch: number, legalActions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(createMinimalState({ players: [player] }), legalActions, sendAction, { epoch })}
        >
          <RewardSelection />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderReward(1, [swap, "ForfeitUnitReward"]));
    try {
      const firstCards = dom.queryAll("[data-card-id]") as HTMLButtonElement[];
      act(() => firstCards[0]!.click());
      expect((dom.queryAll("[data-card-id]")[1] as HTMLButtonElement).disabled).toBe(false);

      // Next reward decision starts (even with the same pending kind and same disband option)
      dom.render(renderReward(2, [{ ...swap }, "ForfeitUnitReward"]));
      const nextCards = dom.queryAll("[data-card-id]") as HTMLButtonElement[];
      expect(nextCards[0]?.getAttribute("aria-pressed")).toBe("false");
      expect(nextCards[1]?.disabled).toBe(true);
    } finally {
      dom.unmount();
    }
  });
});

describe("cards that ask for another card", () => {
  it("shows the card behind each hand index", () => {
    const decompose: LegalAction = { ResolveDecompose: { hand_index: 1 } };
    const table = ask(<HandCardQuestion />, { hand: [CARD_WOUND, CARD_MARCH] }, [decompose]);
    try {
      expect(table.cards().map((card) => card.dataset["cardId"])).toEqual([CARD_MARCH]);
      table.click(table.cards()[0]);
      expect(table.sendAction).toHaveBeenCalledWith(decompose);
    } finally {
      table.unmount();
    }
  });
});

describe("questions and moves without wording of their own", () => {
  const player = createMinimalPlayer({
    units: [{ instanceId: "unit_1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }],
  });

  it("gives every answer its own words", () => {
    const answers: LegalAction[] = [
      { ResolveDiscardForBonus: { choice_index: 0, discard_count: 0 } },
      { ResolveDiscardForBonus: { choice_index: 0, discard_count: 2 } },
      { ResolveDiscardForBonus: { choice_index: 3, discard_count: 1 } },
    ];
    const asked = getSpokenQuestion([...answers, UNDO], player);
    expect(asked?.answers.map(({ text, detail }) => `${text} ${detail ?? ""}`.trim())).toEqual([
      "Move",
      "Move Made stronger by discarding 2 cards",
      "Block Made stronger by discarding 1 card",
    ]);
    expect(asked?.answers.map(({ action }) => action)).toEqual(answers);
  });

  it("leaves Crystal Joy to its own screen", () => {
    const skip: LegalAction = { ResolveCardEndTurnEffect: { decision: { type: "skip" } } };
    const asking = (kind: string) => getSpokenQuestion([skip], { ...player, pending: pendingOf(kind) });
    expect(asking("crystal_joy_reclaim")).toBeNull();
    expect(asking("card_end_turn_effect")?.answers).toHaveLength(1);
  });

  it("names the Unit a banner goes to", () => {
    const assign: LegalAction = {
      AssignBanner: { hand_index: 0, card_id: "banner_of_glory" as CardId, unit_instance_id: "unit_1" },
    };
    expect(getFreeMoves([assign, "EndTurn"], player)).toEqual([
      { label: "Give Banner of Glory to Peasants", action: assign },
    ]);
  });
});

describe("how large the pieces are", () => {
  const laptop = { width: 1440, height: 900 };

  it("shrinks cards until the whole spread fits", () => {
    const few = getPieceHeight(laptop, [{ kind: PIECE_CARD, count: 2, hasHeading: false }]);
    const many = getPieceHeight(laptop, [{ kind: PIECE_CARD, count: 20, hasHeading: false }]);
    expect(many).toBeLessThan(few);
    const rows = getRowCount(20, many * getPieceAspect(PIECE_CARD), laptop.width);
    expect(rows * (many + PIECE_GAP)).toBeLessThan(laptop.height);
  });

  it("keeps skill tokens smaller than cards", () => {
    const card = getPieceHeight(laptop, [{ kind: PIECE_CARD, count: 2, hasHeading: false }]);
    const skill = getPieceHeight(laptop, [{ kind: PIECE_SKILL, count: 2, hasHeading: false }]);
    expect(skill).toBeLessThan(card);
  });
});

describe("answering from the keyboard", () => {
  const press = (dom: ReturnType<typeof mountInDom>, shiftKey = false) => {
    const tab = new dom.happyWindow.KeyboardEvent("keydown", { key: "Tab", shiftKey, bubbles: true, cancelable: true });
    act(() => void document.activeElement?.dispatchEvent(tab as unknown as Event));
    return tab.defaultPrevented;
  };
  const table = (isAsking: boolean) => (
    <OverlayProvider>
      <button id="behind">End Turn</button>
      {isAsking && (
        <TableQuestion>
          <button id="first">Heal 1</button>
          <button id="last">Draw a card</button>
        </TableQuestion>
      )}
    </OverlayProvider>
  );

  it("moves into the question, stays there, and goes back afterwards", () => {
    const dom = mountInDom(table(false));
    dom.query("#behind")?.focus();

    dom.render(table(true));
    expect(document.activeElement?.className).toContain("table-question");

    expect(press(dom)).toBe(true);
    expect(document.activeElement?.id).toBe("first");
    expect(press(dom)).toBe(false);

    dom.query("#last")?.focus();
    expect(press(dom)).toBe(true);
    expect(document.activeElement?.id).toBe("first");
    expect(press(dom, true)).toBe(true);
    expect(document.activeElement?.id).toBe("last");

    dom.render(table(false));
    expect(document.activeElement?.id).toBe("behind");
    dom.unmount();
  });

  it("restores focus inside the question when the focused answer leaves the DOM", async () => {
    const step = (showFirst: boolean) => (
      <OverlayProvider>
        <button id="behind">End Turn</button>
        <TableQuestion phase={showFirst ? "step1" : "step2"}>
          {showFirst && <button id="first">Heal 1</button>}
          <button id="last">Draw a card</button>
        </TableQuestion>
      </OverlayProvider>
    );
    const dom = mountInDom(step(true));
    try {
      dom.query("#first")?.focus();
      expect(document.activeElement?.id).toBe("first");

      dom.render(step(false));
      await act(async () => {
        await Promise.resolve();
      });

      const question = dom.query(".table-question");
      expect(question?.contains(document.activeElement)).toBe(true);
      expect(press(dom)).toBe(true);
      expect(document.activeElement?.id).toBe("last");
    } finally {
      dom.unmount();
    }
  });

  it("gives HotkeyHelp dialog semantics, traps Tab, and restores focus to Keys on close", () => {
    const onClose = mock(() => {});
    const renderHelp = (isOpen: boolean) => (
      <div>
        <button id="keys-trigger" type="button">Keys</button>
        <HotkeyHelp isOpen={isOpen} onClose={onClose} />
      </div>
    );
    const dom = mountInDom(renderHelp(false));
    try {
      dom.query("#keys-trigger")?.focus();
      dom.render(renderHelp(true));

      const dialog = dom.query('[role="dialog"]');
      expect(dialog).not.toBeNull();
      expect(dialog?.getAttribute("aria-modal")).toBe("true");
      expect(dialog?.getAttribute("aria-labelledby")).toBeTruthy();
      expect(dialog?.contains(document.activeElement)).toBe(true);

      expect(press(dom)).toBe(true);
      expect(document.activeElement?.getAttribute("aria-label")).toBe("Close");
      expect(press(dom)).toBe(true);
      expect(document.activeElement?.getAttribute("aria-label")).toBe("Close");

      // Background shortcuts (Ctrl+Z, W) must not reach window listeners while Keys is open
      const windowShortcuts = mock(() => {});
      dom.happyWindow.addEventListener("keydown", windowShortcuts);
      try {
        act(() => {
          document.activeElement?.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true }) as unknown as Event
          );
          document.activeElement?.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "w", bubbles: true }) as unknown as Event
          );
        });
        expect(windowShortcuts).toHaveBeenCalledTimes(0);

        act(() => {
          document.activeElement?.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true }) as unknown as Event
          );
        });
        expect(onClose).toHaveBeenCalledTimes(1);
      } finally {
        dom.happyWindow.removeEventListener("keydown", windowShortcuts);
      }

      dom.render(renderHelp(false));
      expect(document.activeElement?.id).toBe("keys-trigger");
    } finally {
      dom.unmount();
    }
  });
});
