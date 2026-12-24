import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  GAME_PHASE_END,
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
  SCENARIO_ONE_TO_RETURN_2P,
  SCENARIO_ONE_TO_RETURN_3P,
  SCENARIO_ONE_TO_RETURN_4P,
  SCENARIO_ONE_TO_RETURN_EPIC_2P,
  SCENARIO_ONE_TO_RETURN_EPIC_3P,
  SCENARIO_ONE_TO_RETURN_EPIC_4P,
  SITE_PORTAL,
  TIME_OF_DAY_NIGHT,
  getSiteTooltipInfo,
  narrateRustEvent,
} from "@mage-knight/shared";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { GameOverOverlay } from "../src/components/Overlays/GameOverOverlay";
import { PlayerListPanel } from "../src/components/PlayerList";
import { getSetupScenarioLaunchConfig } from "../src/components/Setup/SetupScreen";
import type { ClientGameState } from "../src/rust";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";

function makeOtrState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return createMinimalState({
    phase: GAME_PHASE_END,
    timeOfDay: TIME_OF_DAY_NIGHT,
    round: 4,
    currentPlayerId: "player_1",
    turnOrder: ["player_1"],
    players: [
      createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA, eliminated: true, position: null }),
      createMinimalPlayer({ id: "player_1", hero: HERO_TOVAK, eliminated: false }),
    ],
    scenarioId: SCENARIO_ONE_TO_RETURN_2P,
    gameEnded: true,
    winningPlayerId: "player_1",
    totalRounds: 4,
    portalClosed: true,
    ...overrides,
  });
}

function renderWithGame(state: ClientGameState, node: React.ReactElement): string {
  const ctxValue = createMockGameContext(state, [], undefined, { myPlayerId: "player_1" });
  return renderToStaticMarkup(
    <GameContext.Provider value={ctxValue}>
      <AnimationDispatcherProvider>
        <OverlayProvider>
          <GameIntroProvider initialComplete>{node}</GameIntroProvider>
        </OverlayProvider>
      </AnimationDispatcherProvider>
    </GameContext.Provider>
  );
}

describe("One to Return UI & shared helpers", () => {
  it("maps Standard and Epic SetupScreen entries to all 6 scenario IDs", () => {
    expect(getSetupScenarioLaunchConfig("one_to_return", 2)?.scenarioId).toBe(
      SCENARIO_ONE_TO_RETURN_2P
    );
    expect(getSetupScenarioLaunchConfig("one_to_return", 3)?.scenarioId).toBe(
      SCENARIO_ONE_TO_RETURN_3P
    );
    expect(getSetupScenarioLaunchConfig("one_to_return", 4)?.scenarioId).toBe(
      SCENARIO_ONE_TO_RETURN_4P
    );
    expect(getSetupScenarioLaunchConfig("one_to_return_epic", 2)?.scenarioId).toBe(
      SCENARIO_ONE_TO_RETURN_EPIC_2P
    );
    expect(getSetupScenarioLaunchConfig("one_to_return_epic", 3)?.scenarioId).toBe(
      SCENARIO_ONE_TO_RETURN_EPIC_3P
    );
    expect(getSetupScenarioLaunchConfig("one_to_return_epic", 4)?.scenarioId).toBe(
      SCENARIO_ONE_TO_RETURN_EPIC_4P
    );
  });

  it("shows open vs closed Portal tooltip rules", () => {
    const open = getSiteTooltipInfo({ siteType: SITE_PORTAL, isConquered: false, portalClosed: false });
    expect(open?.name).toBe("Portal");
    expect(open?.special?.join(" ")).toContain("Round 1 end");

    const closed = getSiteTooltipInfo({ siteType: SITE_PORTAL, isConquered: false, portalClosed: true });
    expect(closed?.name).toBe("Closed Portal");
    expect(closed?.special?.join(" ")).toContain("empty Plains");
  });

  it("narrates playerEliminated and gameEnded with winner", () => {
    const players = [
      { id: "player_0", hero: HERO_ARYTHEA },
      { id: "player_1", hero: HERO_TOVAK },
      { id: "player_2", hero: HERO_GOLDYX },
    ];
    const elim = narrateRustEvent(
      { type: "playerEliminated", playerId: "player_0", reason: "portal_closed_day_1" },
      players
    );
    expect(elim?.text).toContain("Arythea");
    expect(elim?.text).toContain("eliminated");

    const ended = narrateRustEvent(
      { type: "gameEnded", reason: "portal_return_victory", winningPlayerId: "player_1" },
      players
    );
    expect(ended?.text).toContain("Tovak wins");
  });

  it("keeps eliminated players visible with an Eliminated badge in PlayerListPanel", () => {
    const html = renderWithGame(makeOtrState({ gameEnded: false }), <PlayerListPanel />);
    expect(html).toContain("Tovak");
    expect(html).toContain("Arythea");
    expect(html).toContain("Eliminated");
    expect(html).toContain("player-entry--eliminated");
  });

  it("renders Winner and No Winner headlines cleanly when finalScoreResult is absent", () => {
    const winHtml = renderWithGame(makeOtrState(), <GameOverOverlay />);
    expect(winHtml).toContain("Tovak Wins!");
    expect(winHtml).toContain("Stood on the Portal when the final round ended");

    const noWinHtml = renderWithGame(
      makeOtrState({ winningPlayerId: null }),
      <GameOverOverlay />
    );
    expect(noWinHtml).toContain("No Winner");
    expect(noWinHtml).toContain("No hero stood on the Portal when the final round ended");

    const allElimHtml = renderWithGame(
      makeOtrState({
        winningPlayerId: null,
        turnOrder: [],
        players: [
          createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA, eliminated: true }),
          createMinimalPlayer({ id: "player_1", hero: HERO_TOVAK, eliminated: true }),
        ],
      }),
      <GameOverOverlay />
    );
    expect(allElimHtml).toContain("No Winner");
    expect(allElimHtml).toContain("All heroes were eliminated when the Portal closed");
  });
});
