import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_RANGED_SIEGE,
  HERO_ARYTHEA,
  TACTIC_EARLY_BIRD,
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
import type { ClientGameState, LegalAction } from "../../../rust/types";
import { TurnActions } from "../TurnActions";

function buildTurnActionsTree(
  state: ClientGameState,
  actions: LegalAction[],
  options: { readonly initialComplete?: boolean } = {},
) {
  const ctx = createMockGameContext(state, actions);
  return (
    <AnimationDispatcherProvider>
      <GameIntroProvider initialComplete={options.initialComplete ?? false}>
        <GameContext.Provider value={ctx}>
          <TurnActions />
        </GameContext.Provider>
      </GameIntroProvider>
    </AnimationDispatcherProvider>
  );
}

describe("TurnActions cohesive TurnPlate reveal (Wave 1)", () => {
  it("renders TurnTally, action buttons, and End Turn seal immediately upon tactic selection even before GameIntro completes", () => {
    const player = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      selectedTactic: TACTIC_EARLY_BIRD,
      deckCount: 11,
      discardCount: 0,
    });
    const state = createMinimalState({ players: [player] });

    const html = renderToStaticMarkup(
      buildTurnActionsTree(state, ["EndTurn", "DeclareRest"], { initialComplete: false }),
    );

    expect(html).toContain('class="turn-plate"');
    expect(html).toContain('class="turn-tally"');
    expect(html).toContain('data-testid="declare-rest-btn"');
    expect(html).toContain('data-testid="undo-btn"');
    expect(html).toContain('data-testid="end-turn-btn"');
    expect(html).toContain("end-turn-seal--intro-reveal");
  });

  it("reveals plate contents immediately on post-mount tactic selection and clears the reveal without restarting", () => {
    const scheduled: Array<() => void> = [];
    const originalSetTimeout = globalThis.setTimeout;
    const originalClearTimeout = globalThis.clearTimeout;
    globalThis.setTimeout = ((cb: () => void) => {
      scheduled.push(cb);
      return scheduled.length;
    }) as unknown as typeof setTimeout;
    globalThis.clearTimeout = (() => {}) as unknown as typeof clearTimeout;

    const basePlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      selectedTactic: null,
      deckCount: 11,
      discardCount: 0,
    });
    const beforeTacticState = createMinimalState({ players: [basePlayer] });
    const afterTacticState = createMinimalState({
      players: [{ ...basePlayer, selectedTactic: TACTIC_EARLY_BIRD }],
    });

    const mounted = mountInDom(
      buildTurnActionsTree(beforeTacticState, [], { initialComplete: false }),
    );
    try {
      expect(mounted.query(".turn-plate")).toBeNull();

      // Transition the same mounted instance from no tactic -> selected tactic
      mounted.render(
        buildTurnActionsTree(afterTacticState, ["EndTurn", "DeclareRest"], {
          initialComplete: false,
        }),
      );

      expect(mounted.query(".turn-plate")).not.toBeNull();
      expect(mounted.query(".turn-tally")).not.toBeNull();
      expect(mounted.queryButton("end-turn-btn")).not.toBeNull();
      expect(mounted.query(".end-turn-seal--intro-reveal")).not.toBeNull();
      expect(scheduled.length).toBeGreaterThanOrEqual(1);

      // Flush the reveal completion timer
      act(() => {
        while (scheduled.length > 0) {
          scheduled.shift()?.();
        }
      });
      expect(mounted.query(".end-turn-seal--intro-reveal")).toBeNull();

      // Subsequent state updates must NOT restart the intro reveal
      mounted.render(
        buildTurnActionsTree(
          createMinimalState({
            players: [{ ...basePlayer, selectedTactic: TACTIC_EARLY_BIRD, movePoints: 2 }],
          }),
          ["EndTurn"],
          { initialComplete: false },
        ),
      );
      expect(mounted.query(".end-turn-seal--intro-reveal")).toBeNull();
    } finally {
      mounted.unmount();
      globalThis.setTimeout = originalSetTimeout;
      globalThis.clearTimeout = originalClearTimeout;
    }
  });

  it("renders immediately without intro reveal animation when already settled or in a combat drill", () => {
    const player = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      selectedTactic: null,
    });
    const state = createMinimalState({
      players: [player],
      combat: {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        enemies: [],
        woundsThisCombat: 0,
        fameGained: 0,
        isAtFortifiedSite: false,
        isWallFortified: false,
        declaredAttackTargets: null,
        declaredAttackType: null,
        declaredAttackArmorNeeded: null,
        isCombatWon: false,
        isGhostlyAttack: false,
        unitsAllowed: true,
      },
    });

    const html = renderToStaticMarkup(
      buildTurnActionsTree(state, ["EndCombatPhase"], { initialComplete: false }),
    );

    expect(html).toContain('data-testid="end-turn-btn"');
    expect(html).toContain("On to block");
    expect(html).not.toContain("end-turn-seal--intro-reveal");
  });
});
