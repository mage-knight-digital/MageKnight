import { describe, expect, it } from "bun:test";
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
import { AnimationDispatcherProvider } from "../../../contexts/AnimationDispatcherContext";
import { GameContext } from "../../../contexts/GameContext";
import { GameIntroProvider } from "../../../contexts/GameIntroContext";
import type { ClientGameState, LegalAction } from "../../../rust/types";
import { TurnActions } from "../TurnActions";

function renderTurnActions(
  state: ClientGameState,
  actions: LegalAction[],
  options: { readonly initialComplete?: boolean } = {},
): string {
  const ctx = createMockGameContext(state, actions);
  return renderToStaticMarkup(
    <AnimationDispatcherProvider>
      <GameIntroProvider initialComplete={options.initialComplete ?? false}>
        <GameContext.Provider value={ctx}>
          <TurnActions />
        </GameContext.Provider>
      </GameIntroProvider>
    </AnimationDispatcherProvider>,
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

    const html = renderTurnActions(state, ["EndTurn", "DeclareRest"], {
      initialComplete: false,
    });

    expect(html).toContain('class="turn-plate"');
    expect(html).toContain('class="turn-tally"');
    expect(html).toContain('data-testid="declare-rest-btn"');
    expect(html).toContain('data-testid="undo-btn"');
    expect(html).toContain('data-testid="end-turn-btn"');
    expect(html).toContain("end-turn-seal--intro-reveal");
  });

  it("stays hidden before a tactic is chosen outside combat", () => {
    const player = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      selectedTactic: null,
    });
    const state = createMinimalState({ players: [player] });

    const html = renderTurnActions(state, [], { initialComplete: false });
    expect(html).toBe("");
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
      },
    });

    const html = renderTurnActions(state, ["EndCombatPhase"], {
      initialComplete: false,
    });

    expect(html).toContain('data-testid="end-turn-btn"');
    expect(html).toContain("On to block");
    expect(html).not.toContain("end-turn-seal--intro-reveal");
  });
});
