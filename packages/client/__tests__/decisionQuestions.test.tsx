import { describe, expect, it, mock } from "bun:test";
import { act, type ReactNode } from "react";
import { CARD_MARCH, CARD_RAGE, MANA_BLUE, MANA_GOLD, ROUND_PHASE_TACTIC_REMOVAL, SITE_HIDDEN_VALLEY, UNIT_PEASANTS, type CardId, type RustEvent } from "@mage-knight/shared";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { getChoicePicture } from "../src/components/ChoicePlates/choicePicture";
import { PlayerHand } from "../src/components/Hand/PlayerHand";
import { TacticRow } from "../src/components/Hand/TacticRow";
import { UI_ART } from "../src/assets/ui";
import { GameIcon } from "../src/components/Icons";
import { OfferView } from "../src/components/OfferView";
import { ChoiceSelection } from "../src/components/Overlays/ChoiceSelection";
import { GladeWoundDecision } from "../src/components/Overlays/GladeWoundDecision";
import { LongNightDecision } from "../src/components/Overlays/LongNightDecision";
import { ManaStealDecision } from "../src/components/Overlays/ManaStealDecision";
import { MeditationDecision } from "../src/components/Overlays/MeditationDecision";
import { PlunderDecisionOverlay } from "../src/components/Overlays/PlunderDecisionOverlay";
import { VolkareAttackOverlay } from "../src/components/Overlays/VolkareAttackOverlay";
import { PreparationDecision } from "../src/components/Overlays/PreparationDecision";
import { PENDING_KIND_TACTIC_DECISION } from "../src/components/Overlays/tacticDecision";
import { TerrainCostReductionOverlay } from "../src/components/Overlays/TerrainCostReductionOverlay";
import { TABLE_GLYPH_ATTACK } from "../src/components/TableGlyph";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import type { ClientSourceDie } from "../src/rust/generated/ClientSourceDie";
import { getSkillDescription } from "../src/rust/generated/skillDescriptions";
import {
  PENDING_KIND_TERRAIN_COST_REDUCTION,
  VOLKARE_ATTACK_FLEE,
  VOLKARE_ATTACK_FULL_TURN,
  VOLKARE_ATTACK_LIMITED,
  PENDING_PHASE_TERRAIN_COST_REDUCTION,
  type ClientPendingInfo,
  type ClientPlayer,
  type LegalAction,
} from "../src/rust/types";
import { extractTacticOptions } from "../src/rust/legalActionUtils";
import { formatAction } from "../src/utils/formatAction";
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

describe("Volkare attacks", () => {
  const limited = { ResolveVolkareAttack: { decision: VOLKARE_ATTACK_LIMITED } };
  const full = { ResolveVolkareAttack: { decision: VOLKARE_ATTACK_FULL_TURN } };
  const flee = { ResolveVolkareAttack: { decision: VOLKARE_ATTACK_FLEE } };

  it("sends the chosen action even when the engine orders the decisions differently", () => {
    const table = ask(<VolkareAttackOverlay />, [flee, limited, full]);
    try {
      table.press("Face Volkare (Full Turn)");
      table.press("Flee");
      table.press("Face Volkare (Limited)");
      expect(table.sent).toEqual([full, flee, limited]);
    } finally {
      table.unmount();
    }
  });

  it("only offers limited combat when the defender cannot flee or take a turn", () => {
    const table = ask(<VolkareAttackOverlay />, [limited, UNDO]);
    try {
      expect(table.answers()).toHaveLength(1);
      table.press("Face Volkare (Limited)");
      expect(table.sent).toEqual([limited]);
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
      expect(table.text()).toContain("Magical Glade");
      expect(table.answers()).toEqual(["One from your discard pile", "Keep them all"]);
      table.press("Keep them all");
      table.press("One from your discard pile");
      expect(table.sent).toEqual([answer("skip"), answer("discard")]);
    } finally {
      table.unmount();
    }
  });

  it("GladeWoundDecision names Hidden Valley when standing on a hidden_valley hex", () => {
    const answer = (choice: string) => ({ ResolveGladeWound: { choice } }) as LegalAction;
    const state = createMinimalState({
      players: [
        createMinimalPlayer({
          position: { q: 1, r: -1 },
          pending: pendingOf("glade_wound_choice"),
        }),
      ],
      map: {
        hexes: {
          "1,-1": {
            coord: { q: 1, r: -1 },
            terrain: "mountain",
            tileId: "starting_a",
            overlayTile: SITE_HIDDEN_VALLEY,
            site: {
              siteType: SITE_HIDDEN_VALLEY,
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            },
            enemies: [],
            rampagingEnemies: [],
            ruinsToken: null,
            shieldTokens: [],
          },
        },
        tiles: [],
      },
    });
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            state,
            [answer("hand"), answer("discard"), answer("skip")],
            () => true
          )}
        >
          <GladeWoundDecision />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      expect(dom.container.textContent).toContain("Hidden Valley");
      expect(dom.container.textContent).not.toContain("Magical Glade");
    } finally {
      dom.unmount();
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
      pending: pendingOf(PENDING_KIND_TERRAIN_COST_REDUCTION, {
        phase: PENDING_PHASE_TERRAIN_COST_REDUCTION,
      }),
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
      expect(document.activeElement?.textContent).toContain("Units");
      dom.render(table(false));
      expect(document.activeElement).toBe(opener);
    } finally {
      dom.unmount();
    }
  });
});

describe("ChoiceSelection duplicate-label choices", () => {
  it("keeps identical-label ResolveChoice buttons distinct and sends each matching action with the current epoch", () => {
    const choice0: LegalAction = { ResolveChoice: { choice_index: 0 } };
    const choice1: LegalAction = { ResolveChoice: { choice_index: 1 } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const state = createMinimalState({
      players: [
        createMinimalPlayer({
          pending: pendingOf("choice", { label: "Choose mana", options: ["Spend Red Die", "Spend Red Die"] }),
        }),
      ],
    });
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            state,
            [choice0, choice1],
            (action, epoch) => {
              sent.push({ action, epoch });
            },
            { epoch: 14 },
          )}
        >
          <CardInteractionProvider>
            <ChoiceSelection />
          </CardInteractionProvider>
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const plates = dom.queryAll("button.choice-plates__plate");
      expect(plates).toHaveLength(2);
      act(() => plates[0]?.click());
      act(() => plates[1]?.click());
      expect(sent).toEqual([
        { action: choice0, epoch: 14 },
        { action: choice1, epoch: 14 },
      ]);
    } finally {
      dom.unmount();
    }
  });
});

describe("tactic selection and round-transition regressions", () => {
  it("clears the picked tactic in TacticRow when sendAction returns false and retains it on success", async () => {
    const tacticA: LegalAction = { SelectTactic: { tactic_id: "early_bird" as LegalAction extends never ? never : string } } as unknown as LegalAction;
    const tacticB: LegalAction = { SelectTactic: { tactic_id: "rethink" as LegalAction extends never ? never : string } } as unknown as LegalAction;
    const legalActions = [tacticA, tacticB];
    const state = createMinimalState({ players: [createMinimalPlayer({ selectedTactic: null })] });
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    let allowSend = false;
    const sendAction = (action: LegalAction, epoch?: number) => {
      if (!allowSend) return false;
      sent.push({ action, epoch });
      return true;
    };

    const dom = mountInDom(
      <OverlayProvider>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction, { epoch: 5 })}>
              <TacticRow viewMode="ready" isActive />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </OverlayProvider>,
    );
    try {
      const buttons = dom.queryAll("button.tactic-row__card");
      expect(buttons).toHaveLength(2);
      act(() => buttons[0]?.click());
      expect(buttons[0]?.className).toContain("tactic-row__card--picked");

      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 560));
      });
      // Failed sendAction(false) cleared pick so the player can choose again
      expect(sent).toHaveLength(0);
      expect(dom.query("button.tactic-row__card--picked") === null).toBe(true);

      allowSend = true;
      act(() => dom.queryAll("button.tactic-row__card")[1]?.click());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 560));
      });
      expect(sent).toEqual([{ action: tacticB, epoch: 5 }]);
      expect(dom.query("button.tactic-row__card--picked") !== null).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("renders selectable RemoveTactic options in TacticRow during tactic_removal even with selectedTactic set", async () => {
    const removeA = { RemoveTactic: { tactic_id: "early_bird" } } as unknown as LegalAction;
    const removeB = { RemoveTactic: { tactic_id: "planning" } } as unknown as LegalAction;
    const legalActions = [removeA, removeB];

    const extracted = extractTacticOptions(legalActions);
    expect(extracted).toHaveLength(2);
    expect(extracted[0]?.kind).toBe("remove");
    expect(extracted[0]?.tacticId).toBe("early_bird");
    expect(formatAction(removeA)).toBe("Remove tactic: Early Bird");

    const state = createMinimalState({
      roundPhase: ROUND_PHASE_TACTIC_REMOVAL,
      players: [createMinimalPlayer({ selectedTactic: "early_bird" })],
    });
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = (action: LegalAction, epoch?: number) => {
      sent.push({ action, epoch });
      return true;
    };

    const dom = mountInDom(
      <OverlayProvider>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction, { epoch: 9 })}>
              <TacticRow viewMode="ready" isActive />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </OverlayProvider>,
    );
    try {
      expect(dom.query("#tactic-row-title")?.textContent).toBe("Remove a tactic from the game");
      const buttons = dom.queryAll("button.tactic-row__card");
      expect(buttons).toHaveLength(2);
      act(() => buttons[1]?.click());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 560));
      });
      expect(sent).toEqual([{ action: removeB, epoch: 9 }]);
    } finally {
      dom.unmount();
    }
  });

  it("keeps the Tactics pane active when Units was open and a new round starts with TurnStarted + SelectTactic", () => {
    const unitPlayer = createMinimalPlayer({
      hand: [CARD_MARCH],
      units: [{ instanceId: "u1", unitId: UNIT_PEASANTS, level: 1, state: "ready", wounded: false, woundCount: 0 }],
    });
    const turnStarted = (n: number): RustEvent => ({ type: "turnStarted", player_id: "player_0", seq: n }) as unknown as RustEvent;
    const selectTactic = { SelectTactic: { tactic_id: "early_bird" } } as unknown as LegalAction;

    const renderHand = (events: RustEvent[], legalActions: LegalAction[], selectedTactic: string | null) => (
      <OverlayProvider>
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <PixiAppProvider>
              <GameContext.Provider
                value={createMockGameContext(
                  createMinimalState({
                    players: [{ ...unitPlayer, selectedTactic }],
                  }),
                  legalActions,
                  () => true,
                  { events },
                )}
              >
                <CardInteractionProvider>
                  <PlayerHand />
                </CardInteractionProvider>
              </GameContext.Provider>
            </PixiAppProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderHand([turnStarted(1)], ["EndTurn"], "early_bird"));
    const findTab = (label: string) =>
      dom.queryAll("button.hero-mat__tab").find((el) => el.textContent?.includes(label));
    try {
      const unitsTab = findTab("Units");
      expect(unitsTab !== undefined).toBe(true);
      act(() => unitsTab?.click());
      expect(unitsTab?.getAttribute("aria-pressed")).toBe("true");

      // New round: TurnStarted + SelectTactic in the same update must keep Tactics active
      dom.render(renderHand([turnStarted(1), turnStarted(2)], [selectTactic], null));
      expect(findTab("Tactics")?.getAttribute("aria-pressed")).toBe("true");

      // Regular turn (no SelectTactic) from Units still switches back to Hand
      dom.render(renderHand([turnStarted(1), turnStarted(2)], ["EndTurn"], "early_bird"));
      act(() => findTab("Units")?.click());
      expect(findTab("Units")?.getAttribute("aria-pressed")).toBe("true");
      dom.render(renderHand([turnStarted(1), turnStarted(2), turnStarted(3)], ["EndTurn"], "early_bird"));
      expect(findTab("Hand")?.getAttribute("aria-pressed")).toBe("true");
    } finally {
      dom.unmount();
    }
  });
});

describe("GameIcon delegates shared symbols to TableGlyph and bespoke emblems", () => {
  it("renders TableGlyph SVG for shared glyphs, bespoke emblems for core stats/elements/fortified, and PNG assets for remaining board tokens", () => {
    const dom = mountInDom(
      <div>
        <GameIcon type="attack" size={20} />
        <GameIcon type="block" size={20} />
        <GameIcon type="heal" size={20} />
        <GameIcon type="influence" size={20} />
        <GameIcon type="fortified" size={20} />
        <GameIcon type="unfortified" size={20} />
        <GameIcon type="armor" size={20} />
        <GameIcon type="fame" size={20} />
        <GameIcon type="fire" size={20} />
        <GameIcon type="ice" size={20} />
        <GameIcon type="poison" size={20} />
      </div>,
    );
    try {
      for (const glyphType of ["block", "heal", "influence", "unfortified"]) {
        const iconEl = dom.query(`.game-icon--${glyphType}`);
        expect(iconEl !== null).toBe(true);
        expect(iconEl?.querySelector("svg.table-glyph") !== null).toBe(true);
        expect(iconEl?.style.backgroundImage ?? "").toBe("");
      }
      for (const [emblemType, expectedSrc] of [
        ["attack", UI_ART.emblemAttackPhysical],
        ["armor", UI_ART.emblemArmor],
        ["fame", UI_ART.emblemFame],
        ["fire", UI_ART.emblemFire],
        ["ice", UI_ART.emblemIce],
        ["fortified", UI_ART.emblemFortified],
      ] as const) {
        const emblemEl = dom.query(`.game-icon--${emblemType}`);
        expect(emblemEl !== null).toBe(true);
        expect(emblemEl?.querySelector("img.game-icon__emblem")?.getAttribute("src")).toBe(
          expectedSrc,
        );
      }
      const poisonEl = dom.query(".game-icon--poison");
      expect(poisonEl !== null).toBe(true);
      expect(poisonEl?.querySelector("svg.table-glyph") === null).toBe(true);
      expect(poisonEl?.style.backgroundImage).toContain("poison.png");
    } finally {
      dom.unmount();
    }
  });
});

describe("generated skill descriptions", () => {
  it("returns usage-and-phase-prefixed engine descriptions for known skills and undefined for unknown or prototype keys", () => {
    expect(getSkillDescription("arythea_dark_paths")).toMatch(/^Once a turn: /);
    expect(getSkillDescription("goldyx_potion_making")).toBe("Once a round, outside combat: Healing 2");
    expect(getSkillDescription("tovak_i_feel_no_pain")).toContain("outside combat");
    expect(getSkillDescription("norowas_bonds_of_loyalty")).toMatch(/^Always: /);
    expect(getSkillDescription("norowas_bonds_of_loyalty")).toContain("cannot be disbanded");
    expect(getSkillDescription("krang_regenerate")).toContain("Red/Gold");
    expect(getSkillDescription("braevalar_shapeshift")).toBe(
      "Once a turn: Transform a Basic Action card's fixed Move, Attack, or Block into another of those types (elements preserved; Ranged/Siege excluded)",
    );
    expect(getSkillDescription("somebody_elses_trick")).toBeUndefined();
    expect(getSkillDescription("toString")).toBeUndefined();
  });
});
