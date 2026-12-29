import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ALL_TACTIC_IDS,
  DAY_TACTIC_IDS,
  HERO_NOROWAS,
  MANA_BLUE,
  NIGHT_TACTIC_IDS,
  ROUND_PHASE_TACTICS_SELECTION,
  TACTIC_EARLY_BIRD,
  TACTIC_GREAT_START,
  TACTIC_LONG_NIGHT,
  TACTIC_MANA_SEARCH,
  TACTIC_MANA_STEAL,
  TACTIC_MIDNIGHT_MEDITATION,
  TACTIC_PLANNING,
  TACTIC_PREPARATION,
  TACTIC_RETHINK,
  TACTIC_SPARING_POWER,
  TACTIC_THE_RIGHT_MOMENT,
  TIME_OF_DAY_DAY,
} from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import { AnimationDispatcherProvider } from "../../../contexts/AnimationDispatcherContext";
import { GameContext } from "../../../contexts/GameContext";
import { GameIntroProvider } from "../../../contexts/GameIntroContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import {
  ACTION_ACTIVATE_TACTIC,
  ACTION_INITIATE_MANA_SEARCH,
  type LegalAction,
} from "../../../rust/types";
import { SparingPowerDecision } from "../../Overlays/SparingPowerDecision";
import { PENDING_KIND_TACTIC_DECISION } from "../../Overlays/tacticDecision";
import { getFreeMoves } from "../../TurnActions/FreeMoves";
import {
  getTacticMetadata,
  resolveHeldTacticStatus,
  TACTIC_CATALOG,
} from "../tacticCatalog";
import { TacticRow } from "../TacticRow";

describe("Wave 3 Rank #2: tacticCatalog, TacticRow inspection, FreeMoves tactics, and SparingPowerDecision", () => {
  it("defines complete canonical metadata for all 12 Day & Night tactics without label glue", () => {
    expect(Object.keys(TACTIC_CATALOG)).toHaveLength(ALL_TACTIC_IDS.length);
    const dayOrders = DAY_TACTIC_IDS.map((id) => TACTIC_CATALOG[id].order);
    const nightOrders = NIGHT_TACTIC_IDS.map((id) => TACTIC_CATALOG[id].order);
    expect(dayOrders).toEqual([1, 2, 3, 4, 5, 6]);
    expect(nightOrders).toEqual([1, 2, 3, 4, 5, 6]);

    for (const id of ALL_TACTIC_IDS) {
      const meta = getTacticMetadata(id);
      expect(meta).not.toBeNull();
      expect(meta!.summary.length).toBeGreaterThan(10);
      expect(meta!.summary).not.toMatch(/[→·—]/);
      expect(meta!.shortTiming).not.toMatch(/[→·—]/);
    }
  });

  it("derives crisp held-tactic statuses across on_pick, hold_die, passive, activatable, and per_turn tactics", () => {
    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_GREAT_START,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Used", isSpent: true });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_RETHINK,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
        isPendingPickEffect: true,
      }),
    ).toMatchObject({ label: "Resolving", isSpent: false });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_PREPARATION,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Used", isSpent: true });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_MANA_STEAL,
        tacticFlipped: false,
        stolenManaDie: { dieId: "d1", color: MANA_BLUE, isUsed: false },
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Die held", isSpent: false });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_MANA_STEAL,
        tacticFlipped: false,
        stolenManaDie: { dieId: "d1", color: MANA_BLUE, isUsed: true },
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Used", isSpent: true });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_PLANNING,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Passive", isSpent: false });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_THE_RIGHT_MOMENT,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: true,
      }),
    ).toMatchObject({ label: "Use now", isActionable: true, isSpent: false });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_MANA_SEARCH,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Used this turn", isSpent: false });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_LONG_NIGHT,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Ready", isSpent: false });

    expect(
      resolveHeldTacticStatus({
        tacticId: TACTIC_SPARING_POWER,
        tacticFlipped: false,
        stolenManaDie: null,
        canActivateNow: false,
      }),
    ).toMatchObject({ label: "Active", isSpent: false });
  });

  it("renders order/timing plates on TacticRow and reveals the Tactic Detail Plate with Dummy comparison on focus", () => {
    const player = createMinimalPlayer({ selectedTactic: null });
    const state = createMinimalState({
      timeOfDay: TIME_OF_DAY_DAY,
      roundPhase: ROUND_PHASE_TACTICS_SELECTION,
      players: [player],
      dummyPlayer: {
        hero: HERO_NOROWAS,
        deckCount: 16,
        discardCount: 0,
        tacticId: TACTIC_GREAT_START,
      },
    });
    const actions: LegalAction[] = [
      { SelectTactic: { tactic_id: TACTIC_EARLY_BIRD } },
      { SelectTactic: { tactic_id: TACTIC_MANA_STEAL } },
      { SelectTactic: { tactic_id: TACTIC_THE_RIGHT_MOMENT } },
    ];

    const dom = mountInDom(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider value={createMockGameContext(state, actions)}>
            <TacticRow viewMode="ready" isActive />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );

    try {
      expect(dom.query(`[data-testid="row-tactic-meta-${TACTIC_MANA_STEAL}"]`)?.textContent).toContain("#3");
      expect(dom.query(`[data-testid="row-tactic-meta-${TACTIC_MANA_STEAL}"]`)?.textContent).toContain("Hold die");
      expect(dom.query('[data-testid="row-tactic-detail-plate"]') === null).toBe(true);
      expect(dom.container.querySelectorAll('[data-testid^="tactic-"]').length).toBe(actions.length);

      const manaStealBtn = dom.query(`[data-testid="tactic-${TACTIC_MANA_STEAL}"]`) as HTMLButtonElement;
      act(() => {
        manaStealBtn.focus();
      });

      const detail = dom.query('[data-testid="row-tactic-detail-plate"]');
      expect(detail !== null).toBe(true);
      expect(detail?.textContent).toContain("Mana Steal");
      expect(detail?.textContent).toContain("Plays #3 in turn order");
      expect(dom.query('[data-testid="row-tactic-detail-dummy-order"]')?.textContent).toBe(
        "Plays before Dummy Norowas (#5)",
      );
      // Keep [data-testid^="tactic-"] strictly reserved for selectable tactic cards (E2E invariant).
      expect(dom.container.querySelectorAll('[data-testid^="tactic-"]').length).toBe(actions.length);

      const rightMomentBtn = dom.query(`[data-testid="tactic-${TACTIC_THE_RIGHT_MOMENT}"]`) as HTMLButtonElement;
      act(() => {
        rightMomentBtn.focus();
      });
      expect(dom.query('[data-testid="row-tactic-detail-dummy-order"]')?.textContent).toBe(
        "Plays after Dummy Norowas (#5)",
      );
    } finally {
      dom.unmount();
    }
  });

  it("exposes ActivateTactic and InitiateManaSearch directly in FreeMoves", () => {
    const rightMomentPlayer = createMinimalPlayer({ selectedTactic: TACTIC_THE_RIGHT_MOMENT });
    const rightMomentMoves = getFreeMoves([ACTION_ACTIVATE_TACTIC], rightMomentPlayer);
    expect(rightMomentMoves).toHaveLength(1);
    expect(rightMomentMoves[0]?.label).toBe("Use The Right Moment");
    expect(rightMomentMoves[0]?.detail).toContain("Take another turn");

    const midnightPlayer = createMinimalPlayer({ selectedTactic: TACTIC_MIDNIGHT_MEDITATION });
    const midnightMoves = getFreeMoves([ACTION_ACTIVATE_TACTIC], midnightPlayer);
    expect(midnightMoves[0]?.label).toBe("Use Midnight Meditation");
    expect(midnightMoves[0]?.detail).toContain("Shuffle up to 5 cards");

    const manaSearchPlayer = createMinimalPlayer({ selectedTactic: TACTIC_MANA_SEARCH });
    const manaSearchMoves = getFreeMoves([ACTION_INITIATE_MANA_SEARCH], manaSearchPlayer);
    expect(manaSearchMoves[0]?.label).toBe("Use Mana Search");
    expect(manaSearchMoves[0]?.detail).toContain("Reroll up to 2 Source dice");
  });

  it("labels the 0-card Sparing Power choice as 'Give up Sparing Power'", () => {
    const player = createMinimalPlayer({
      selectedTactic: TACTIC_SPARING_POWER,
      pending: {
        kind: PENDING_KIND_TACTIC_DECISION,
        label: "Sparing Power",
        options: ["0"],
      },
    });
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(createMinimalState({ players: [player] }), [
            { ResolveTacticDecision: { data: { type: "sparing_power_stash" } } },
            { ResolveTacticDecision: { data: { type: "sparing_power_take" } } },
          ])}
        >
          <SparingPowerDecision />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    expect(html).toContain("Give up Sparing Power");
    expect(html).toContain("Take 0 cards and spend Sparing Power for the rest of this Night.");
    expect(html).not.toContain("Put the tactic away");
  });
});
