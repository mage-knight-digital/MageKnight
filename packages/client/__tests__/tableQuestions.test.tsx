import { describe, expect, it, mock } from "bun:test";
import { act, StrictMode, useEffect, type ReactNode } from "react";
import {
  CARD_MARCH,
  CARD_RAGE,
  CARD_WOUND,
  MANA_RED,
  ROUND_PHASE_TACTICS_SELECTION,
  SCENARIO_LOST_RELIC_COMPETITIVE_2P,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_STATE_SPENT,
  type CardId,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import {
  AnimationDispatcherProvider,
  useAnimationDispatcher,
} from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { HeroMat } from "../src/components/HeroMat";
import { getUnitAbilityMenuLayout, UnitRow } from "../src/components/Hand/UnitRow";
import { ChoiceSelection } from "../src/components/Overlays/ChoiceSelection";
import { CrystalJoyReclaimDecision } from "../src/components/Overlays/CrystalJoyReclaimDecision";
import { HandCardQuestion } from "../src/components/Overlays/HandCardQuestion";
import { HealingAllocationOverlay } from "../src/components/Overlays/HealingAllocationOverlay";
import { LevelUpRewardSelection } from "../src/components/Overlays/LevelUpRewardSelection";
import { RestCompletionOverlay } from "../src/components/Overlays/RestCompletionOverlay";
import { RewardSelection } from "../src/components/Overlays/RewardSelection";
import { SpokenQuestionOverlay } from "../src/components/Overlays/SpokenQuestionOverlay";
import { getSpokenQuestion } from "../src/components/Overlays/spokenAnswers";
import { getPieceHeight, PIECE_CARD, PIECE_SKILL } from "../src/components/PiecePicker";
import { getPieceAspect } from "../src/components/PiecePicker/pieceFace";
import { getRowCount } from "../src/components/PiecePicker/pieceLayout";
import { SiteActionList } from "../src/components/SiteActionList";
import { WaitingOverlay } from "../src/components/WaitingOverlay";
import { TableQuestion } from "../src/components/TableQuestion";
import { HotkeyHelp } from "../src/components/RoundBoard/HotkeyHelp";
import { FreeMoves, getFreeMoves } from "../src/components/TurnActions/FreeMoves";
import { TurnTally } from "../src/components/TurnActions/TurnTally";
import { useIntroReveal } from "../src/hooks/useIntroReveal";
import { extractSiteActions } from "../src/rust/legalActionUtils";
import { OfferView } from "../src/components/OfferView";
import {
  getEffectiveCommandSlots,
  PENDING_KIND_CARD_END_TURN,
  PENDING_KIND_DISCARD_FOR_BONUS,
  PENDING_KIND_REST_WOUND_DISCARD,
  PENDING_KIND_SITE_REWARD_CHOICE,
  PENDING_KIND_SOURCE_OPENING_DIE_CHOICE,
  PENDING_KIND_SOURCE_OPENING_REROLL,
  PENDING_KIND_UNIT_MAINTENANCE,
  SKILL_NOROWAS_BONDS_OF_LOYALTY,
  type ClientPendingInfo,
  type ClientPlayer,
  type LegalAction,
} from "../src/rust/types";
import { createMinimalPlayer, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const UNDO: LegalAction = "Undo";
const CARD_AMBUSH = "ambush" as CardId;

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
  return { sendAction, cards, click, press, query: dom.query, unmount: dom.unmount };
}

function pendingOf(kind: string, rest: Partial<ClientPendingInfo> = {}): ClientPendingInfo {
  return { kind, label: "", options: [], ...rest };
}

describe("a choice the rules ask for", () => {
  it("keeps two answers that read the same apart, since each is its own move", () => {
    const choose = (index: number): LegalAction => ({ ResolveChoice: { choice_index: index } });
    const sendAction = mock((_action: LegalAction, _epoch?: number) => true);
    const epoch = 7;
    const context = createMockGameContext(
      createMinimalState({
        players: [createMinimalPlayer({ pending: pendingOf("choice", { options: ["Red die", "Red die"] }) })],
      }),
      [choose(0), choose(1)],
      sendAction,
      { epoch }
    );
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={context}>
          <CardInteractionProvider>
            <ChoiceSelection />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      const plates = dom.queryAll("button").filter((button) => button.textContent?.includes("Red die"));
      expect(plates.length).toBe(2);
      expect(sendAction).not.toHaveBeenCalled();
      for (const plate of plates) act(() => plate.click());
      expect(sendAction.mock.calls).toEqual([
        [choose(0), epoch],
        [choose(1), epoch],
      ]);
    } finally {
      dom.unmount();
    }
  });
});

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

  it("keeps legal Unit healing reachable during initial rest and hides while healing is open", () => {
    const openHealing = mock(() => {});
    const healUnit: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "unit_1" } };
    const table = ask(
      <RestCompletionOverlay onOpenHealing={openHealing} isHealingOpen={false} />,
      { isResting: true, hand: [CARD_MARCH] },
      [restWith(0), healUnit],
    );
    try {
      table.press("Heal a Unit");
      expect(openHealing).toHaveBeenCalledTimes(1);
    } finally {
      table.unmount();
    }

    const hidden = ask(
      <RestCompletionOverlay onOpenHealing={openHealing} isHealingOpen={true} />,
      { isResting: true, hand: [CARD_MARCH] },
      [restWith(0), healUnit],
    );
    try {
      expect(hidden.cards()).toHaveLength(0);
    } finally {
      hidden.unmount();
    }
  });
});

describe("a free Unit with every Command token in use", () => {
  it("waits for the Unit that leaves before one can join in OfferView reward mode", () => {
    const swap: LegalAction = {
      DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: UNIT_PEASANTS },
    };
    const onClose = mock(() => {});
    const table = ask(
      <OfferView isVisible isRewardMode onClose={onClose} />,
      {
        units: [{ instanceId: "unit_1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }],
        pending: pendingOf(PENDING_KIND_SITE_REWARD_CHOICE),
      },
      [swap, "ForfeitUnitReward"]
    );
    try {
      const disbandBtn = table.query('[data-testid="disband-unit-unit_1"]') as HTMLButtonElement;
      const offerCards = table.cards() as HTMLButtonElement[];
      const offerPeasants = offerCards.find((card) => card !== disbandBtn)!;
      expect(offerPeasants.disabled).toBe(true);
      expect(offerPeasants.textContent).toContain("Disband first");

      table.click(disbandBtn);
      expect(disbandBtn.getAttribute("aria-pressed")).toBe("true");
      expect(offerPeasants.disabled).toBe(false);
      expect(offerPeasants.textContent).toContain("Replace (Free)");

      // Toggle off deselects and re-locks offer unit
      table.click(disbandBtn);
      expect(disbandBtn.getAttribute("aria-pressed")).toBe("false");
      expect(offerPeasants.disabled).toBe(true);

      // Select again and pick offer unit (does not call onClose in reward mode)
      table.click(disbandBtn);
      table.click(offerPeasants);
      expect(table.sendAction).toHaveBeenCalledWith(swap);
      expect(onClose).not.toHaveBeenCalled();

      table.press("Forfeit Unit Reward");
      expect(table.sendAction).toHaveBeenLastCalledWith("ForfeitUnitReward");
      expect(onClose).not.toHaveBeenCalled();
    } finally {
      table.unmount();
    }
  });

  it("resets the leaving-Unit choice and active tab when a new reward decision starts", () => {
    const swap: LegalAction = {
      DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: UNIT_PEASANTS },
    };
    const sendAction = mock((_action: LegalAction) => {});
    const onClose = mock(() => {});
    const player = createMinimalPlayer({
      units: [{ instanceId: "unit_1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }],
      pending: pendingOf(PENDING_KIND_SITE_REWARD_CHOICE),
    });
    const renderReward = (epoch: number, legalActions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(createMinimalState({ players: [player] }), legalActions, sendAction, { epoch })}
        >
          <OfferView isVisible isRewardMode onClose={onClose} />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderReward(1, [swap, "ForfeitUnitReward"]));
    try {
      const disbandBtn = () => dom.query('[data-testid="disband-unit-unit_1"]') as HTMLButtonElement;
      const offerBtn = () =>
        (dom.queryAll("[data-card-id]") as HTMLButtonElement[]).find((el) => el !== disbandBtn())!;
      expect(disbandBtn().textContent).toContain("Peasants");
      expect(offerBtn().textContent).toContain("Disband first");
      act(() => disbandBtn().click());
      expect(offerBtn().disabled).toBe(false);

      // Q/W/E tabs stay inspectable while banner and forfeit stay visible; Escape/backdrop do not close.
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "w", code: "KeyW", bubbles: true }));
      });
      expect(dom.query('[data-testid="forfeit-unit-reward-btn"]')).not.toBeNull();
      expect(dom.query(".offer-view__reward-title")?.textContent).toContain("Disband & Recruit");
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true }));
      });
      act(() => (dom.query(".offer-view__away") as HTMLButtonElement).click());
      expect(onClose).not.toHaveBeenCalled();

      // Switch back to Units tab and verify reconnect at same epoch keeps selection
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "q", code: "KeyQ", bubbles: true }));
      });
      dom.render(renderReward(1, [{ ...swap }, "ForfeitUnitReward"]));
      expect(disbandBtn().getAttribute("aria-pressed")).toBe("true");
      expect(offerBtn().disabled).toBe(false);

      // Switch to Spells, then start next reward decision (new epoch) -> resets selection & returns to Units
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "w", code: "KeyW", bubbles: true }));
      });
      dom.render(renderReward(2, [{ ...swap }, "ForfeitUnitReward"]));
      expect(dom.query('[data-testid="disband-unit-unit_1"]')).not.toBeNull();
      expect(disbandBtn().getAttribute("aria-pressed")).toBe("false");
      expect(offerBtn().disabled).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("shows Bonds-protected units as non-disbandable and exposes forfeit when none are eligible", () => {
    const table = ask(
      <OfferView isVisible isRewardMode onClose={() => {}} />,
      {
        commandTokens: 1,
        units: [{ instanceId: "u_bonds", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 }],
        pending: pendingOf(PENDING_KIND_SITE_REWARD_CHOICE),
      },
      ["ForfeitUnitReward"]
    );
    try {
      const bondsCard = table.query('[data-testid="disband-unit-u_bonds"]') as HTMLButtonElement;
      expect(bondsCard.disabled).toBe(true);
      expect(bondsCard.textContent).toContain("Bonds (Protected)");
      expect(table.query(".offer-view__reward-title")?.textContent).toBe("Unit Reward — Cannot Disband");
      table.press("Forfeit Unit Reward");
      expect(table.sendAction).toHaveBeenCalledWith("ForfeitUnitReward");
    } finally {
      table.unmount();
    }
  });
});

describe("RewardSelection yields unit rewards to OfferView", () => {
  it("renders nothing for direct, disband, and forfeit-only unit rewards", () => {
    const direct: LegalAction = {
      SelectReward: { card_id: UNIT_PEASANTS, reward_index: 0, unit_id: UNIT_PEASANTS },
    };
    const disband: LegalAction = {
      DisbandUnitForReward: { unit_instance_id: "unit_1", reward_unit_id: UNIT_PEASANTS },
    };
    for (const actions of [[direct, "ForfeitUnitReward"], [disband, "ForfeitUnitReward"], ["ForfeitUnitReward"]]) {
      const table = ask(
        <RewardSelection />,
        { pending: pendingOf(PENDING_KIND_SITE_REWARD_CHOICE) },
        actions as LegalAction[],
      );
      try {
        expect(table.query('[role="dialog"]')).toBeNull();
      } finally {
        table.unmount();
      }
    }
  });

  it("still renders artifact, crystal-roll, and spell/AA rewards", () => {
    const spell: LegalAction = {
      SelectReward: { card_id: "fireball", reward_index: 0, unit_id: null },
    };
    const spellTable = ask(<RewardSelection />, { pending: pendingOf(PENDING_KIND_SITE_REWARD_CHOICE) }, [spell]);
    try {
      expect(spellTable.cards()).toHaveLength(1);
      spellTable.click(spellTable.cards()[0]);
      expect(spellTable.sendAction).toHaveBeenCalledWith(spell);
    } finally {
      spellTable.unmount();
    }

    const artifact: LegalAction = { SelectArtifact: { card_id: "banner_of_glory" } };
    const artifactTable = ask(<RewardSelection />, { pending: pendingOf("artifact_selection") }, [artifact]);
    try {
      expect(artifactTable.cards()).toHaveLength(1);
      artifactTable.click(artifactTable.cards()[0]);
      expect(artifactTable.sendAction).toHaveBeenCalledWith(artifact);
    } finally {
      artifactTable.unmount();
    }

    const crystal: LegalAction = { ResolveCrystalRollColor: { color: "blue" } };
    const crystalTable = ask(<RewardSelection />, { pending: pendingOf("crystal_roll_color") }, [crystal]);
    try {
      expect(document.body.textContent).toContain("You rolled gold");
      crystalTable.press("Blue crystal");
      expect(crystalTable.sendAction).toHaveBeenCalledWith(crystal);
    } finally {
      crystalTable.unmount();
    }

    const crystalChoiceTable = ask(
      <RewardSelection />,
      {
        pending: {
          kind: "crystal_choice",
          label: "Choose crystal color (2 remaining)",
          options: [],
          selected: [],
          cardIds: [],
          skillIds: [],
        },
      },
      [crystal],
    );
    try {
      expect(document.body.textContent).toContain("Choose crystal color (2 remaining)");
      expect(document.body.textContent).not.toContain("You rolled gold");
      expect(document.body.textContent).toContain("mana token instead");
      crystalChoiceTable.press("Blue crystal");
      expect(crystalChoiceTable.sendAction).toHaveBeenCalledWith(crystal);
    } finally {
      crystalChoiceTable.unmount();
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

  it("exposes a clickable Master of Chaos free-advance button only when legal", () => {
    const freeRotate: LegalAction = "RotateMasterOfChaosFree";
    expect(getFreeMoves(["EndTurn"], player)).toEqual([]);
    expect(getFreeMoves([freeRotate, "EndTurn"], player)).toEqual([
      { label: "Master of Chaos (free advance)", action: freeRotate },
    ]);

    const sendAction = mock((_action: LegalAction) => {});
    const renderFreeMoves = (legalActions: LegalAction[]) => (
      <GameContext.Provider
        value={createMockGameContext(createMinimalState({ players: [player] }), legalActions, sendAction)}
      >
        <FreeMoves />
      </GameContext.Provider>
    );

    const hiddenDom = mountInDom(renderFreeMoves(["EndTurn"]));
    try {
      expect(hiddenDom.queryAll("button")).toHaveLength(0);
    } finally {
      hiddenDom.unmount();
    }

    const visibleDom = mountInDom(renderFreeMoves([freeRotate, "EndTurn"]));
    try {
      const buttons = visibleDom.queryAll("button") as HTMLButtonElement[];
      const rotateBtn = buttons.find((b) => b.textContent === "Master of Chaos (free advance)");
      expect(rotateBtn).toBeDefined();
      act(() => rotateBtn!.click());
      expect(sendAction).toHaveBeenCalledTimes(1);
      expect(sendAction).toHaveBeenCalledWith(freeRotate);
    } finally {
      visibleDom.unmount();
    }
  });
});

describe("how large the pieces are", () => {
  const laptop = { width: 1440, height: 900 };

  it("shrinks cards until the whole spread fits including caption height", () => {
    const few = getPieceHeight(laptop, [{ kind: PIECE_CARD, count: 2, hasHeading: false }]);
    const many = getPieceHeight(laptop, [{ kind: PIECE_CARD, count: 20, hasHeading: false }]);
    expect(many).toBeLessThan(few);
    const spreadWidth = laptop.width * 0.92;
    const spreadHeight = laptop.height * 0.7;
    const captionHeight = 56;
    const rows = getRowCount(20, many * getPieceAspect(PIECE_CARD), spreadWidth);
    expect(rows * (many + captionHeight)).toBeLessThanOrEqual(spreadHeight);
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

describe("overlay, mat, and layout regressions", () => {
  it("renders skip-only CrystalJoyReclaimDecision and dispatches Skip reclaim", () => {
    const skip: LegalAction = { ResolveCardEndTurnEffect: { decision: { type: "skip" } } };
    const table = ask(
      <CrystalJoyReclaimDecision />,
      { pending: pendingOf("crystal_joy_reclaim", { cardIds: [] }) },
      [skip],
    );
    try {
      table.press("Skip reclaim");
      expect(table.sendAction).toHaveBeenCalledWith(skip);
    } finally {
      table.unmount();
    }
  });

  it("renders hand cards in CrystalJoyReclaimDecision and dispatches select_discard", () => {
    const pickRage: LegalAction = {
      ResolveCardEndTurnEffect: { decision: { type: "select_discard", discard_index: 1 } },
    };
    const skip: LegalAction = { ResolveCardEndTurnEffect: { decision: { type: "skip" } } };
    const table = ask(
      <CrystalJoyReclaimDecision />,
      { pending: pendingOf("crystal_joy_reclaim", { cardIds: [CARD_WOUND, CARD_RAGE] }) },
      [pickRage, skip],
    );
    try {
      expect(document.body.textContent).toContain("discard a card from your hand to reclaim it");
      const cards = table.cards();
      expect(cards).toHaveLength(1);
      expect(cards[0]?.getAttribute("data-card-id")).toBe(CARD_RAGE);
      table.click(cards[0]);
      expect(table.sendAction).toHaveBeenCalledWith(pickRage);
    } finally {
      table.unmount();
    }
  });

  it("dispatches spoken answers and Undo through SpokenQuestionOverlay", () => {
    const moveAction: LegalAction = { ResolveDiscardForBonus: { choice_index: 0, discard_count: 1 } };
    const table = ask(<SpokenQuestionOverlay />, {}, [moveAction, UNDO]);
    try {
      table.press("Move");
      expect(table.sendAction).toHaveBeenCalledWith(moveAction);
      table.press("Undo");
      expect(table.sendAction).toHaveBeenLastCalledWith(UNDO);
    } finally {
      table.unmount();
    }
  });

  it("presents the pre-tactic skill choice only to its owner in The Lost Relic", () => {
    const choice: LegalAction = { ChooseLevelUpSkill: { skill_index: 0, from_common_pool: false } };
    const pending = pendingOf("level_up_reward", {
      levelUpData: { level: 2, drawnSkills: ["arythea_dark_paths"], commonPoolSkills: [] },
    });
    const state = createMinimalState({
      scenarioId: SCENARIO_LOST_RELIC_COMPETITIVE_2P,
      roundPhase: ROUND_PHASE_TACTICS_SELECTION,
      players: [
        createMinimalPlayer({ id: "player_0", level: 3, pending }),
        createMinimalPlayer({ id: "player_1", level: 3 }),
      ],
    });
    const send = mock((_action: LegalAction) => {});
    const screen = (myPlayerId: string, actions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, actions, send, { myPlayerId })}>
          <WaitingOverlay />
          <LevelUpRewardSelection />
        </GameContext.Provider>
      </OverlayProvider>
    );
    const dom = mountInDom(screen("player_1", []));
    try {
      expect(dom.query(".waiting-overlay")).not.toBeNull();
      expect(dom.query("[data-skill-id]")).toBeNull();
      dom.render(screen("player_0", [choice]));
      expect(dom.query(".waiting-overlay")).toBeNull();
      act(() => dom.query("[data-skill-id]")?.click());
      expect(send).toHaveBeenCalledWith(choice);
    } finally {
      dom.unmount();
    }
  });

  it("distinguishes drawn vs common-pool skills at index 0 and advances to AA selection in LevelUpRewardSelection", () => {
    const drawnAction: LegalAction = { ChooseLevelUpSkill: { skill_index: 0, from_common_pool: false } };
    const commonAction: LegalAction = { ChooseLevelUpSkill: { skill_index: 0, from_common_pool: true } };
    const aaAction: LegalAction = { ChooseLevelUpAdvancedAction: { advanced_action_id: CARD_AMBUSH } };
    const sendAction = mock((_action: LegalAction) => {});
    const pending = pendingOf("level_up_reward", {
      levelUpData: {
        level: 2,
        drawnSkills: ["arythea_dark_paths"],
        commonPoolSkills: ["tovak_double_time"],
      },
    });
    const renderLevelUp = (actions: LegalAction[]) => (
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({ players: [createMinimalPlayer({ pending })] }),
            actions,
            sendAction,
          )}
        >
          <LevelUpRewardSelection />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderLevelUp([drawnAction, commonAction]));
    try {
      const drawnBtn = dom.query('button[data-skill-id="arythea_dark_paths"]');
      const commonBtn = dom.query('button[data-skill-id="tovak_double_time"]');
      expect(drawnBtn !== null && commonBtn !== null).toBe(true);
      act(() => drawnBtn?.click());
      act(() => commonBtn?.click());
      expect(sendAction.mock.calls.map((c) => c[0])).toEqual([drawnAction, commonAction]);

      dom.render(renderLevelUp([aaAction]));
      const aaBtn = dom.query(`button[data-card-id="${CARD_AMBUSH}"]`);
      expect(aaBtn !== null).toBe(true);
      act(() => aaBtn?.click());
      expect(sendAction.mock.calls.at(-1)?.[0]).toEqual(aaAction);
    } finally {
      dom.unmount();
    }
  });

  it("shows Ready vs Spent status for identical wounded units in HealingAllocationOverlay", () => {
    const healA: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_ready" } };
    const healB: LegalAction = { SpendHealingOnUnit: { unit_instance_id: "u_spent" } };
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({
              players: [
                createMinimalPlayer({
                  healingPoints: 2,
                  units: [
                    { instanceId: "u_ready", unitId: UNIT_PEASANTS, level: 1, state: UNIT_STATE_READY, wounded: true, woundCount: 1 },
                    { instanceId: "u_spent", unitId: UNIT_PEASANTS, level: 1, state: UNIT_STATE_SPENT, wounded: true, woundCount: 1 },
                  ],
                }),
              ],
            }),
            [healA, healB],
          )}
        >
          <HealingAllocationOverlay isOpen onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const rows = dom.queryAll("li.healing__row");
      expect(rows).toHaveLength(2);
      expect(rows[0]?.textContent).toContain("Ready");
      expect(rows[1]?.textContent).toContain("Spent");
    } finally {
      dom.unmount();
    }
  });

  it("omits a spent Mana Steal die from TurnTally available mana", () => {
    const availablePlayer = createMinimalPlayer({
      stolenManaDie: { dieId: "die_0", color: MANA_RED },
    });
    const spentPlayer = createMinimalPlayer({
      stolenManaDie: { dieId: "die_0", color: MANA_RED, isUsed: true },
    });
    const dom = mountInDom(<TurnTally player={availablePlayer} combat={null} />);
    try {
      expect(dom.query('ul[aria-label="Mana to spend this turn"]') !== null).toBe(true);
      dom.render(<TurnTally player={spentPlayer} combat={null} />);
      expect(dom.query('ul[aria-label="Mana to spend this turn"]') === null).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("dispatches skill, skill flip-back, interactive-skill return, and tactic actions with epoch from HeroMat", () => {
    const useSkill: LegalAction = { UseSkill: { skill_id: "arythea_burning_power" } };
    const flipSkillBack: LegalAction = { FlipSkillBack: { skill_id: "krang_shamanic_ritual" } };
    const returnSkill: LegalAction = { ReturnInteractiveSkill: { skill_id: "arythea_ritual_of_pain" } };
    const activateTactic: LegalAction = "ActivateTactic";
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const dom = mountInDom(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider
            value={createMockGameContext(
              createMinimalState({
                players: [
                  createMinimalPlayer({
                    skills: ["arythea_burning_power", "arythea_dark_paths", "krang_shamanic_ritual"],
                    selectedTactic: "rethink",
                  }),
                ],
              }),
              [useSkill, flipSkillBack, returnSkill, activateTactic],
              (action, epoch) => {
                sent.push({ action, epoch });
              },
              { epoch: 15 },
            )}
          >
            <HeroMat tabs={null} />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    try {
      // Wave 3: SkillToken falls back to a labeled badge on img error (which happy-dom triggers offline).
      const skillButton = (alt: string) =>
        (dom.queryAll("button.hero-mat__skill").find(
          (btn) => btn.getAttribute("aria-label") === alt || btn.querySelector(`img[alt="${alt}"]`) !== null,
        ) ?? null) as HTMLButtonElement | null;

      // Unavailable skill is aria-disabled and clicking it must not dispatch
      const unavailableBtn = skillButton("Dark Paths");
      expect(unavailableBtn !== null).toBe(true);
      expect(unavailableBtn?.getAttribute("aria-disabled")).toBe("true");
      act(() => unavailableBtn?.click());
      expect(sent).toEqual([]);

      const useBtn = skillButton("Burning Power");
      const flipBtn = skillButton("Flip Shamanic Ritual back");
      const returnBtn = skillButton("Return Ritual of Pain");
      const tacticBtn = dom.query('button.hero-mat__tactic[aria-label*="Rethink"]');
      expect(useBtn !== null && flipBtn !== null && returnBtn !== null && tacticBtn !== null).toBe(true);
      act(() => useBtn?.click());
      act(() => flipBtn?.click());
      act(() => returnBtn?.click());
      act(() => tacticBtn?.click());

      expect(sent).toEqual([
        { action: useSkill, epoch: 15 },
        { action: flipSkillBack, epoch: 15 },
        { action: returnSkill, epoch: 15 },
        { action: activateTactic, epoch: 15 },
      ]);
    } finally {
      dom.unmount();
    }
  });

  it("keeps the whole site list on the screen when the hero stands near an edge", () => {
    const listHeight = 200;
    const list = (y: number) => (
      <SiteActionList
        siteInfo={extractSiteActions(["BeginInteraction"])}
        position={{ x: 100, y }}
        onAction={() => {}}
        onClose={() => {}}
      />
    );
    const dom = mountInDom(<div />);
    Object.defineProperty(dom.happyWindow.HTMLElement.prototype, "offsetHeight", { value: listHeight, configurable: true });
    const bottom = dom.happyWindow.innerHeight;
    // The list is centred on its top, so this is where its middle lies.
    const getMiddle = () => Number.parseFloat(dom.query(".site-action-list")?.style.top ?? "");
    try {
      dom.render(list(40));
      expect(getMiddle()).toBeGreaterThanOrEqual(listHeight / 2);
      dom.render(list(bottom - 10));
      expect(getMiddle()).toBeLessThanOrEqual(bottom - listHeight / 2);
      dom.render(list(bottom / 2));
      expect(getMiddle()).toBe(bottom / 2);
    } finally {
      dom.unmount();
    }
  });

  it("stops focused-button Space in SiteActionList from reaching the window grid listener", () => {
    const windowSpaces = mock(() => {});
    const onClose = mock(() => {});
    const siteInfo = extractSiteActions(["BeginInteraction"]);
    const dom = mountInDom(
      <SiteActionList
        siteInfo={siteInfo}
        position={{ x: 100, y: 100 }}
        onAction={() => {}}
        onClose={onClose}
      />,
    );
    dom.happyWindow.addEventListener("keydown", windowSpaces);
    try {
      const btn = dom.query("button.site-action-list__item");
      expect(btn !== null).toBe(true);
      btn?.focus();
      const spaceEvent = new dom.happyWindow.KeyboardEvent("keydown", {
        key: " ",
        code: "Space",
        bubbles: true,
        cancelable: true,
      });
      act(() => void btn?.dispatchEvent(spaceEvent as unknown as Event));
      expect(windowSpaces).toHaveBeenCalledTimes(0);
      expect(onClose).toHaveBeenCalledTimes(0);
      expect(spaceEvent.defaultPrevented).toBe(false);
    } finally {
      dom.happyWindow.removeEventListener("keydown", windowSpaces);
      dom.unmount();
    }
  });

  it("completes useIntroReveal transitions under React StrictMode during ui-settle", async () => {
    let emitEvent: ((event: "tactics-complete") => void) | null = null;
    function CaptureEmitter() {
      const { emit } = useAnimationDispatcher();
      useEffect(() => {
        emitEvent = emit;
      }, [emit]);
      return null;
    }
    function RevealProbe() {
      const state = useIntroReveal({ delay: 40, duration: 120 });
      return <span data-reveal={state}>{state}</span>;
    }
    const renderTree = (mountProbe: boolean) => (
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete={false}>
          <CaptureEmitter />
          {mountProbe && (
            <StrictMode>
              <RevealProbe />
            </StrictMode>
          )}
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    );
    const dom = mountInDom(renderTree(false));
    try {
      // Trigger ui-settle after GameIntroProvider has subscribed to animation events.
      act(() => emitEvent?.("tactics-complete"));
      // Mounting RevealProbe under StrictMode runs setup -> cleanup -> setup during ui-settle.
      dom.render(renderTree(true));
      expect(dom.query("[data-reveal]")?.getAttribute("data-reveal")).toBe("hidden");

      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 75));
      });
      expect(dom.query("[data-reveal]")?.getAttribute("data-reveal")).toBe("revealing");

      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 130));
      });
      expect(dom.query("[data-reveal]")?.getAttribute("data-reveal")).toBe("visible");
    } finally {
      dom.unmount();
    }
  });

  it("moves UnitAbilityMenu to viewport placement in focus mode at 1280x720 so it never clips above the screen", () => {
    const layout = getUnitAbilityMenuLayout({ width: 1280, height: 720 }, true, 331);
    expect(layout.placement).toBe("viewport");
    expect(layout.maxHeight).toBeLessThanOrEqual(720 - 24);

    const activate: LegalAction = { ActivateUnit: { unit_instance_id: "u_peasants", ability_index: 0 } };
    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(createMinimalState(), [activate])}
      >
        <UnitRow
          units={[{ instanceId: "u_peasants", unitId: UNIT_PEASANTS, level: 1, state: UNIT_STATE_READY, wounded: false, woundCount: 0 }]}
          commandTokens={2}
          viewMode="focus"
          activations={new Map([["u_peasants", [{ abilityIndex: 0, action: activate }]]])}
          openUnitId="u_peasants"
          onOpenChange={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      const menu = dom.happyWindow.document.body.querySelector('.unit-ability-menu[data-unit-instance-id="u_peasants"]');
      expect(menu !== null).toBe(true);
      expect(menu?.getAttribute("data-placement")).toBe("viewport");
    } finally {
      dom.unmount();
    }
  });
});

describe("remaining legal-action workflows (#1230)", () => {
  const twoUnitPlayer = createMinimalPlayer({
    units: [
      { instanceId: "unit_1", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 },
      { instanceId: "unit_2", unitId: UNIT_PEASANTS, state: UNIT_STATE_READY, wounded: false, level: 1, woundCount: 0 },
    ],
  });

  it("maps duplicate cards by concrete hand index for Decompose and Maximal Effect", () => {
    const decomposeSecond: LegalAction = { ResolveDecompose: { hand_index: 2 } };
    const decomposeFirst: LegalAction = { ResolveDecompose: { hand_index: 0 } };
    const decomposeTable = ask(
      <HandCardQuestion />,
      { hand: [CARD_MARCH, CARD_WOUND, CARD_MARCH] },
      [decomposeFirst, decomposeSecond, UNDO],
    );
    try {
      const cards = decomposeTable.cards();
      expect(cards.map((c) => c.dataset["cardId"])).toEqual([CARD_MARCH, CARD_MARCH]);
      decomposeTable.click(cards[1]);
      expect(decomposeTable.sendAction).toHaveBeenCalledWith(decomposeSecond);
      decomposeTable.press("Undo");
      expect(decomposeTable.sendAction).toHaveBeenLastCalledWith(UNDO);
    } finally {
      decomposeTable.unmount();
    }

    const maximalSecond: LegalAction = { ResolveMaximalEffect: { hand_index: 2 } };
    const maximalFirst: LegalAction = { ResolveMaximalEffect: { hand_index: 0 } };
    const maximalTable = ask(
      <HandCardQuestion />,
      { hand: [CARD_MARCH, CARD_WOUND, CARD_MARCH] },
      [maximalFirst, maximalSecond],
    );
    try {
      const cards = maximalTable.cards();
      expect(cards.map((c) => c.dataset["cardId"])).toEqual([CARD_MARCH, CARD_MARCH]);
      maximalTable.click(cards[1]);
      expect(maximalTable.sendAction).toHaveBeenCalledWith(maximalSecond);
    } finally {
      maximalTable.unmount();
    }
  });

  it("prefers owner-visible pending.options for DiscardForBonus and falls back when absent", () => {
    const a0: LegalAction = { ResolveDiscardForBonus: { choice_index: 0, discard_count: 0 } };
    const a1: LegalAction = { ResolveDiscardForBonus: { choice_index: 1, discard_count: 2 } };
    const withPending = {
      ...twoUnitPlayer,
      pending: pendingOf(PENDING_KIND_DISCARD_FOR_BONUS, {
        options: ["Move 2 (+2 per wound)", "Influence 2 (+2 per wound)"],
      }),
    };
    const asked = getSpokenQuestion([a0, a1], withPending);
    expect(asked?.answers.map(({ text, detail }) => `${text} ${detail ?? ""}`.trim())).toEqual([
      "Move 2 (+2 per wound)",
      "Influence 2 (+2 per wound) Made stronger by discarding 2 cards",
    ]);
  });

  it("shows SourceOpeningDieChoice via ChoiceSelection without rewriting heading to Pay with", () => {
    const pickGreen: LegalAction = { ResolveChoice: { choice_index: 0 } };
    const pickBlue: LegalAction = { ResolveChoice: { choice_index: 1 } };
    const sendAction = mock((_action: LegalAction, _epoch?: number) => true);
    const epoch = 4;
    const context = createMockGameContext(
      createMinimalState({
        players: [
          createMinimalPlayer({
            pending: pendingOf(PENDING_KIND_SOURCE_OPENING_DIE_CHOICE, {
              label: "Source Opening: choose extra die",
              options: ["Green Source die", "Blue Source die"],
            }),
          }),
        ],
      }),
      [pickGreen, pickBlue],
      sendAction,
      { epoch },
    );
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={context}>
          <CardInteractionProvider>
            <ChoiceSelection />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      expect(dom.container.textContent).toContain("Source Opening: choose extra die");
      expect(dom.container.textContent).not.toContain("Pay with");
      const buttons = dom.queryAll("button");
      expect(buttons.map((b) => b.textContent)).toEqual(["Green Source die", "Blue Source die"]);
      act(() => buttons[0]?.click());
      expect(sendAction).toHaveBeenCalledWith(pickGreen, epoch);
      act(() => buttons[1]?.click());
      expect(sendAction).toHaveBeenLastCalledWith(pickBlue, epoch);
    } finally {
      dom.unmount();
    }
  });

  it("shows SourceOpeningReroll die-color note from pending.options and dispatches both choices", () => {
    const rerollYes: LegalAction = { ResolveSourceOpeningReroll: { reroll: true } };
    const rerollNo: LegalAction = { ResolveSourceOpeningReroll: { reroll: false } };
    const table = ask(
      <SpokenQuestionOverlay />,
      {
        pending: pendingOf(PENDING_KIND_SOURCE_OPENING_REROLL, {
          options: ["Reroll Red Source die"],
        }),
      },
      [rerollYes, rerollNo],
    );
    try {
      expect(table.query(".choice-plates__note")?.textContent ?? table.query("p")?.textContent).toContain(
        "Reroll Red Source die",
      );
      table.press("Reroll it");
      expect(table.sendAction).toHaveBeenCalledWith(rerollYes);
      table.press("Leave it as it is");
      expect(table.sendAction).toHaveBeenLastCalledWith(rerollNo);
    } finally {
      table.unmount();
    }
  });

  it("isolates multi-unit UnitMaintenance prompts to the first pending unit_instance_id", () => {
    const u1Disband: LegalAction = {
      ResolveUnitMaintenance: {
        unit_instance_id: "unit_1",
        keep_unit: false,
        crystal_color: null,
        new_mana_token_color: null,
      },
    };
    const u1Keep: LegalAction = {
      ResolveUnitMaintenance: {
        unit_instance_id: "unit_1",
        keep_unit: true,
        crystal_color: "blue",
        new_mana_token_color: "green",
      },
    };
    const u2Disband: LegalAction = {
      ResolveUnitMaintenance: {
        unit_instance_id: "unit_2",
        keep_unit: false,
        crystal_color: null,
        new_mana_token_color: null,
      },
    };
    const asked = getSpokenQuestion([u1Disband, u1Keep, u2Disband], {
      ...twoUnitPlayer,
      pending: pendingOf(PENDING_KIND_UNIT_MAINTENANCE),
    });
    expect(asked?.answers.map(({ action }) => action)).toEqual([u1Disband, u1Keep]);
  });

  it("names the card and placement option for OfferDeckPlacement (card_end_turn_effect)", () => {
    const accept: LegalAction = { ResolveCardEndTurnEffect: { decision: { type: "accept" } } };
    const skip: LegalAction = { ResolveCardEndTurnEffect: { decision: { type: "skip" } } };
    const asked = getSpokenQuestion([accept, skip], {
      ...twoUnitPlayer,
      pending: pendingOf(PENDING_KIND_CARD_END_TURN, {
        cardIds: ["steady_tempo" as CardId],
        options: ["Place on top of deck", "Discard normally"],
      }),
    });
    expect(asked?.question).toBe("Put Steady Tempo back into your Deed deck?");
    expect(asked?.answers.map(({ text }) => text)).toEqual(["Place on top of deck", "Discard normally"]);
  });

  it("maps mixed hand wound positions to exact RestWoundDiscard subset indices", () => {
    const pickFirst: LegalAction = { SubsetSelect: { index: 0 } };
    const pickSecond: LegalAction = { SubsetSelect: { index: 1 } };
    const table = ask(
      <RestCompletionOverlay />,
      {
        isResting: true,
        hand: [CARD_MARCH, CARD_WOUND, CARD_RAGE, CARD_WOUND],
        pending: pendingOf(PENDING_KIND_REST_WOUND_DISCARD, { selected: [] }),
      },
      [pickFirst, pickSecond, "SubsetConfirm", UNDO],
    );
    try {
      const wounds = table.cards() as HTMLButtonElement[];
      expect(wounds.map((card) => card.dataset["cardId"])).toEqual([CARD_WOUND, CARD_WOUND]);
      table.click(wounds[1]);
      expect(table.sendAction).toHaveBeenCalledWith(pickSecond);
      table.click(wounds[0]);
      expect(table.sendAction).toHaveBeenCalledWith(pickFirst);
      table.press("Undo");
      expect(table.sendAction).toHaveBeenLastCalledWith(UNDO);
    } finally {
      table.unmount();
    }
  });

  it("lets a non-active online owner click ReturnInteractiveSkill above WaitingOverlay while blocking turn skills", () => {
    const useSkill: LegalAction = { UseSkill: { skill_id: "arythea_burning_power" } };
    const returnSkill: LegalAction = { ReturnInteractiveSkill: { skill_id: "arythea_ritual_of_pain" } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const renderTree = (viewerPlayerId: string, pending: ClientPendingInfo | null = null) => (
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider
            value={createMockGameContext(
              createMinimalState({
                currentPlayerId: "player_other",
                viewerPlayerId,
                players: [
                  createMinimalPlayer({
                    id: "player_0",
                    skills: ["arythea_burning_power"],
                    pending,
                  }),
                  createMinimalPlayer({ id: "player_other", hero: "tovak" }),
                ],
              }),
              [useSkill, returnSkill],
              (action, epoch) => {
                sent.push({ action, epoch });
              },
              { epoch: 21, myPlayerId: "player_0" },
            )}
          >
            <WaitingOverlay />
            <HeroMat tabs={null} />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    );

    // Owner viewing out-of-turn: WaitingOverlay is visible, ReturnInteractiveSkill works, UseSkill is blocked
    const dom = mountInDom(renderTree("player_0"));
    try {
      expect(dom.query(".waiting-overlay")).not.toBeNull();
      // Wave 3: SkillToken falls back to a labeled badge on img error (triggered offline by happy-dom).
      const findSkillBtn = (label: string) =>
        dom.queryAll("button.hero-mat__skill").find(
          (btn) => btn.getAttribute("aria-label") === label || btn.querySelector(`img[alt="${label}"]`) !== null,
        ) as HTMLButtonElement | undefined;
      const useBtn = findSkillBtn("Burning Power") ?? null;
      const returnBtn = findSkillBtn("Return Ritual of Pain") ?? null;
      expect(useBtn).not.toBeNull();
      expect(returnBtn).not.toBeNull();
      act(() => useBtn?.click());
      expect(sent).toEqual([]);
      act(() => returnBtn?.click());
      expect(sent).toEqual([{ action: returnSkill, epoch: 21 }]);

      // Follow-up pending on Player B immediately hides WaitingOverlay
      dom.render(renderTree("player_0", pendingOf("choice", { options: ["Option A"] })));
      expect(dom.query(".waiting-overlay")).toBeNull();

      // Non-owner viewer cannot dispatch ReturnInteractiveSkill
      sent.length = 0;
      dom.render(renderTree("player_other"));
      const nonOwnerReturnBtn = findSkillBtn("Return Ritual of Pain");
      expect(nonOwnerReturnBtn?.getAttribute("aria-disabled")).toBe("true");
      act(() => nonOwnerReturnBtn?.click());
      expect(sent).toEqual([]);
    } finally {
      dom.unmount();
    }
  });

  it("renders AltarTribute, UseBannerCourage, BeginPeacefulMomentHealing, and AssignBanner in FreeMoves", () => {
    const altar: LegalAction = { AltarTribute: { mana_sources: [{ type: "token", color: "red" }] } };
    const courage: LegalAction = { UseBannerCourage: { unit_instance_id: "unit_1" } };
    const peaceful: LegalAction = "BeginPeacefulMomentHealing";
    const assign: LegalAction = {
      AssignBanner: { hand_index: 0, card_id: "banner_of_glory" as CardId, unit_instance_id: "unit_1" },
    };
    const moves = getFreeMoves([altar, courage, peaceful, assign], twoUnitPlayer);
    expect(moves.map(({ label }) => label)).toEqual([
      "Pay red mana at the altar",
      "Ready Peasants with Banner of Courage",
      "Turn Influence into Healing",
      "Give Banner of Glory to Peasants",
    ]);
  });

  it("displays attached banners and their spent state on UnitRow cards", () => {
    const dom = mountInDom(
      <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
        <UnitRow
          units={[
            { instanceId: "unit_1", unitId: UNIT_PEASANTS, level: 1, state: UNIT_STATE_READY, wounded: false, woundCount: 0 },
          ]}
          attachedBanners={[
            { bannerId: "banner_of_glory" as CardId, unitInstanceId: "unit_1", isUsedThisRound: false },
            { bannerId: "banner_of_courage" as CardId, unitInstanceId: "unit_1", isUsedThisRound: true },
          ]}
          commandTokens={2}
          viewMode="ready"
          activations={new Map()}
          openUnitId={null}
          onOpenChange={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      const banners = dom.query('[data-testid="unit-banners-unit_1"]');
      expect(banners).not.toBeNull();
      const children = banners?.querySelectorAll(".unit-row__banner") ?? [];
      expect(children.length).toBe(2);
      expect(children[0]?.textContent).toBe("Banner of Glory");
      expect(children[0]?.classList.contains("unit-row__banner--spent")).toBe(false);
      expect(children[1]?.textContent).toBe("Banner of Courage");
      expect(children[1]?.classList.contains("unit-row__banner--spent")).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("dispatches BuyCityAdvancedActionFromDeck directly from SiteActionList", () => {
    const blindDraw: LegalAction = "BuyCityAdvancedActionFromDeck";
    const onAction = mock(() => {});
    const dom = mountInDom(
      <SiteActionList
        siteInfo={extractSiteActions([blindDraw])}
        position={{ x: 200, y: 200 }}
        onAction={onAction}
        onClose={() => {}}
      />,
    );
    try {
      const drawBtn = dom
        .queryAll("button.site-action-list__item")
        .find((b) => b.textContent?.includes("Learn the top card of the Advanced Action deck"));
      expect(drawBtn).toBeDefined();
      act(() => drawBtn?.click());
      expect(onAction).toHaveBeenCalledWith({ kind: "legalAction", action: blindDraw });
    } finally {
      dom.unmount();
    }
  });

  it("opens a Normal vs Bonds slot picker in OfferView, handles Escape/hotkeys/epoch reset, and dispatches both buttons with epoch", () => {
    const normalRecruit: LegalAction = {
      RecruitUnit: { unit_id: UNIT_PEASANTS, offer_index: 0, influence_cost: 4 },
    };
    const bondsRecruit: LegalAction = {
      RecruitUnit: {
        unit_id: UNIT_PEASANTS,
        offer_index: 0,
        influence_cost: 0,
        use_bonds_of_loyalty: true,
      },
    };
    const state = createMinimalState({
      offers: {
        units: [UNIT_PEASANTS],
        spells: [],
        advancedActions: [],
        monasteryAdvancedActions: [],
      },
    });
    const sent: Array<{ action: LegalAction; expectedEpoch?: number }> = [];
    const onClose = mock(() => {});
    const renderOffer = (epochValue: number) => (
      <OverlayProvider>
        <GameContext.Provider
          value={{
            ...createMockGameContext(state, [normalRecruit, bondsRecruit]),
            epoch: epochValue,
            sendAction: (action: LegalAction, expectedEpoch?: number) => {
              sent.push({ action, expectedEpoch });
            },
          }}
        >
          <OfferView isVisible onClose={onClose} />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderOffer(7));
    try {
      const unitPiece = () => dom.query(".offer-view__row .piece") as HTMLButtonElement | null;
      expect(unitPiece()).not.toBeNull();
      act(() => unitPiece()?.click());

      // Picker stays open without closing OfferView yet and renders outside .offer-view's z-index: 155 stacking context
      expect(onClose).not.toHaveBeenCalled();
      expect(sent).toEqual([]);
      const dialog = dom.query('[data-testid="bonds-recruit-slot-dialog"]');
      expect(dialog).not.toBeNull();
      expect(dialog?.closest(".offer-view")).toBeNull();

      // Offer tab hotkeys (W = Spells) are blocked while the slot picker is open
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", { key: "w", code: "KeyW", bubbles: true }),
        );
      });
      const unitsTab = Array.from(dom.queryAll(".offer-view__tab")).find(
        (b) => b.textContent?.includes("Units"),
      );
      expect(unitsTab?.getAttribute("aria-pressed")).toBe("true");
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]')).not.toBeNull();

      // Escape dismisses only the picker, keeping OfferView open with nothing sent
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true }),
        );
      });
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]')).toBeNull();
      expect(onClose).not.toHaveBeenCalled();
      expect(sent).toEqual([]);

      // Re-open and cancel via "Not yet" button
      act(() => unitPiece()?.click());
      const cancelBtn = Array.from(dom.queryAll("button")).find(
        (b) => b.textContent?.trim() === "Not yet",
      );
      expect(cancelBtn).toBeDefined();
      act(() => cancelBtn?.click());
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]')).toBeNull();
      expect(sent).toEqual([]);

      // Advancing epoch while picker is open clears the stale picker
      act(() => unitPiece()?.click());
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]')).not.toBeNull();
      dom.render(renderOffer(8));
      expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]')).toBeNull();

      // Parameterized dispatch check for BOTH Normal and Bonds buttons with explicit epoch
      for (const [buttonTestId, expectedAction] of [
        ["recruit-slot-normal", normalRecruit],
        ["recruit-slot-bonds", bondsRecruit],
      ] as const) {
        sent.length = 0;
        onClose.mockClear();
        act(() => unitPiece()?.click());
        const btn = dom.query(`[data-testid="${buttonTestId}"]`) as HTMLButtonElement | null;
        expect(btn).not.toBeNull();
        act(() => btn?.click());
        expect(sent).toEqual([{ action: expectedAction, expectedEpoch: 8 }]);
        expect(dom.query('[data-testid="bonds-recruit-slot-dialog"]')).toBeNull();
        expect(onClose).toHaveBeenCalledTimes(1);
      }
    } finally {
      dom.unmount();
    }
  });

  it("badges the Bonds of Loyalty unit and keeps next-level hints accurate in UnitRow", () => {
    const player = createMinimalPlayer({
      commandTokens: 1,
      skills: [SKILL_NOROWAS_BONDS_OF_LOYALTY],
    });
    const effectiveCommandTokens = getEffectiveCommandSlots(player);
    expect(effectiveCommandTokens).toBe(2);

    // 1 of 2 slots used (Bonds still open) -> "Room for another Unit"
    const domOpen = mountInDom(
      <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
        <UnitRow
          units={[
            {
              instanceId: "unit_1",
              unitId: UNIT_PEASANTS,
              level: 1,
              state: UNIT_STATE_READY,
              wounded: false,
              woundCount: 0,
            },
          ]}
          commandTokens={1}
          effectiveCommandTokens={effectiveCommandTokens}
          bondsOfLoyaltyUnitInstanceId="unit_1"
          viewMode="ready"
          activations={new Map()}
          openUnitId={null}
          onOpenChange={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      const badge = domOpen.query('[data-testid="unit-bonds-unit_1"]');
      expect(badge?.textContent).toBe("Bonds of Loyalty");
      expect(domOpen.query(".unit-row__empty")).toBeNull();
      expect(domOpen.query(".unit-row")?.getAttribute("data-next-place")).toBe(
        "Room for another Unit",
      );
    } finally {
      domOpen.unmount();
    }

    // 2 of 2 slots used at level 1 (commandTokens=1 + Bonds) -> next slot at level 3 (not 5)
    const domFull = mountInDom(
      <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
        <UnitRow
          units={[
            {
              instanceId: "unit_1",
              unitId: UNIT_PEASANTS,
              level: 1,
              state: UNIT_STATE_READY,
              wounded: false,
              woundCount: 0,
            },
            {
              instanceId: "unit_2",
              unitId: UNIT_PEASANTS,
              level: 1,
              state: UNIT_STATE_READY,
              wounded: false,
              woundCount: 0,
            },
          ]}
          commandTokens={1}
          effectiveCommandTokens={effectiveCommandTokens}
          bondsOfLoyaltyUnitInstanceId="unit_2"
          viewMode="ready"
          activations={new Map()}
          openUnitId={null}
          onOpenChange={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      expect(domFull.query('[data-testid="unit-bonds-unit_1"]')).toBeNull();
      expect(domFull.query('[data-testid="unit-bonds-unit_2"]')?.textContent).toBe(
        "Bonds of Loyalty",
      );
      expect(domFull.query(".unit-row__empty")).toBeNull();
      expect(domFull.query(".unit-row")?.getAttribute("data-next-place")).toBe(
        "Room for another Unit at level 3",
      );
    } finally {
      domFull.unmount();
    }
  });
});
