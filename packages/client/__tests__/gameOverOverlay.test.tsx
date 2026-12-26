import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import {
  ACHIEVEMENT_GREATEST_ADVENTURER,
  ACHIEVEMENT_GREATEST_BEATING,
  ACHIEVEMENT_GREATEST_CONQUEROR,
  ACHIEVEMENT_GREATEST_KNOWLEDGE,
  ACHIEVEMENT_GREATEST_LEADER,
  ACHIEVEMENT_GREATEST_LOOT,
  ACHIEVEMENT_MODE_COMPETITIVE,
  ACHIEVEMENT_MODE_COOP_BEST_ONLY,
  ACHIEVEMENT_MODE_COOP_LOWEST_ONLY,
  BASE_SCORE_INDIVIDUAL_FAME,
  BASE_SCORE_LOWEST_FAME,
  BASE_SCORE_VICTORY_POINTS,
  FACTION_DARK_CRUSADERS_SCORING_ID,
  FACTION_ELEMENTALIST_SCORING_ID,
  GAME_PHASE_END,
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
  OBJECTIVE_FACTION_LEADERS_DEFEATED,
  OBJECTIVE_GRAVEYARDS_SEALED,
  SCENARIO_HIDDEN_VALLEY_COMP_2P,
  SCENARIO_HIDDEN_VALLEY_COOP_2P,
  SCENARIO_HIDDEN_VALLEY_SOLO,
  SCORING_MODULE_CITY_CONQUEST,
  SCORING_MODULE_FACTION,
  SCORING_MODULE_OBJECTIVE_COMPLETION,
  SCORING_MODULE_RELIC,
  SCORING_MODULE_VICTORY_POINTS,
} from "@mage-knight/shared";
import type { FinalScoreResult } from "../src/rust";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider, useOverlay } from "../src/contexts/OverlayContext";
import { GameOverOverlay } from "../src/components/Overlays/GameOverOverlay";
import { WaitingOverlay } from "../src/components/WaitingOverlay";
import {
  createMockGameContext,
  createWirePlayer,
  createWireState,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

function OverlayStatusProbe() {
  const { isOverlayActive } = useOverlay();
  return <div data-testid="overlay-active-probe">{String(isOverlayActive)}</div>;
}

function createFullConquestFinalScore(options: {
  readonly isTied: boolean;
  readonly objectiveCompleted?: boolean;
}): FinalScoreResult {
  const { isTied, objectiveCompleted = true } = options;
  return {
    config: {
      baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
      achievements: {
        enabled: true,
        mode: ACHIEVEMENT_MODE_COMPETITIVE,
        overrides: {},
      },
      modules: [
        {
          type: SCORING_MODULE_CITY_CONQUEST,
          leaderPoints: 7,
          participantPoints: 4,
          titleName: "Greatest City Conqueror",
          titleBonus: 5,
          titleTiedBonus: 2,
        },
      ],
    },
    playerResults: [
      {
        playerId: "player_0",
        baseScore: 20,
        achievements: {
          categoryScores: [
            {
              category: ACHIEVEMENT_GREATEST_KNOWLEDGE,
              basePoints: 4,
              titleBonus: 3,
              totalPoints: 7,
              hasTitle: true,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_LOOT,
              basePoints: 2,
              titleBonus: 0,
              totalPoints: 2,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_LEADER,
              basePoints: 3,
              titleBonus: 0,
              totalPoints: 3,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_CONQUEROR,
              basePoints: 2,
              titleBonus: 0,
              totalPoints: 2,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_ADVENTURER,
              basePoints: 0,
              titleBonus: 0,
              totalPoints: 0,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_BEATING,
              basePoints: -2,
              titleBonus: -3,
              totalPoints: -5,
              hasTitle: true,
              isTied: false,
            },
          ],
          totalAchievementPoints: 9,
        },
        moduleResults: [
          {
            moduleType: SCORING_MODULE_CITY_CONQUEST,
            points: isTied ? 9 : 7,
            breakdown: isTied
              ? [
                  { description: "City leader", points: 7, quantity: 1 },
                  { description: "Greatest City Conqueror (tied)", points: 2 },
                ]
              : [{ description: "City leader", points: 7, quantity: 1 }],
            title: isTied
              ? { name: "Greatest City Conqueror", bonus: 2, isTied: true }
              : undefined,
          },
        ],
        totalScore: isTied ? 38 : 36,
      },
      {
        playerId: "player_1",
        baseScore: isTied ? 25 : 22,
        achievements: {
          categoryScores: [
            {
              category: ACHIEVEMENT_GREATEST_KNOWLEDGE,
              basePoints: 2,
              titleBonus: 0,
              totalPoints: 2,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_LOOT,
              basePoints: 2,
              titleBonus: 0,
              totalPoints: 2,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_LEADER,
              basePoints: 0,
              titleBonus: 0,
              totalPoints: 0,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_CONQUEROR,
              basePoints: 0,
              titleBonus: 0,
              totalPoints: 0,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_ADVENTURER,
              basePoints: 0,
              titleBonus: 0,
              totalPoints: 0,
              hasTitle: false,
              isTied: false,
            },
            {
              category: ACHIEVEMENT_GREATEST_BEATING,
              basePoints: 0,
              titleBonus: 0,
              totalPoints: 0,
              hasTitle: false,
              isTied: false,
            },
          ],
          totalAchievementPoints: 4,
        },
        moduleResults: [
          {
            moduleType: SCORING_MODULE_CITY_CONQUEST,
            points: isTied ? 9 : 16,
            breakdown: isTied
              ? [
                  { description: "City leader", points: 7, quantity: 1 },
                  { description: "Greatest City Conqueror (tied)", points: 2 },
                ]
              : [
                  { description: "City leader", points: 7, quantity: 1 },
                  { description: "City participant", points: 4, quantity: 1 },
                  { description: "Greatest City Conqueror", points: 5 },
                ],
            title: {
              name: "Greatest City Conqueror",
              bonus: isTied ? 2 : 5,
              isTied,
            },
          },
        ],
        totalScore: isTied ? 38 : 42,
      },
      {
        playerId: "player_2",
        baseScore: 12,
        achievements: {
          categoryScores: [],
          totalAchievementPoints: 0,
        },
        moduleResults: [
          {
            moduleType: SCORING_MODULE_CITY_CONQUEST,
            points: 0,
            breakdown: [{ description: "No cities conquered", points: 0, quantity: 0 }],
          },
        ],
        totalScore: 12,
      },
    ],
    rankings: isTied
      ? ["player_0", "player_1", "player_2"]
      : ["player_1", "player_0", "player_2"],
    isTied,
    objectiveCompleted,
  };
}

function createTwoOrThreePlayerEndedState(options: {
  readonly gameEnded: boolean;
  readonly isTied?: boolean;
  readonly objectiveCompleted?: boolean;
}) {
  const { gameEnded, isTied = false, objectiveCompleted = true } = options;
  const finalScore = gameEnded
    ? createFullConquestFinalScore({ isTied, objectiveCompleted })
    : undefined;
  return createWireState({
    phase: gameEnded ? GAME_PHASE_END : "round",
    turnOrder: ["player_0", "player_1", "player_2"],
    currentPlayerId: "player_1",
    viewerPlayerId: "player_0",
    players: [
      createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA }),
      createWirePlayer({ id: "player_1", hero: HERO_TOVAK }),
      createWirePlayer({ id: "player_2", hero: HERO_GOLDYX }),
    ],
    gameEnded,
    winningPlayerId: gameEnded ? (isTied ? null : "player_1") : null,
    finalScoreResult: finalScore,
  });
}

describe("GameOverOverlay & WaitingOverlay game-end behavior", () => {
  it("ranks players with an incomplete relic and shows piece counts, bonuses and title", () => {
    const state = createTwoOrThreePlayerEndedState({ gameEnded: true, objectiveCompleted: false });
    const score = state.finalScoreResult!;
    const titleName = "Greatest Relic Hunter";
    score.config.modules = [{
      type: SCORING_MODULE_RELIC, pointsPerPiece: 4, titleName, titleBonus: 4, titleTiedBonus: 2,
    }];
    for (const player of state.players) {
      player.relicPieces = player.id === state.winningPlayerId ? 2 : 0;
      const result = score.playerResults.find((entry) => entry.playerId === player.id)!;
      result.moduleResults = [{
        moduleType: SCORING_MODULE_RELIC,
        points: player.relicPieces ? 12 : 0,
        breakdown: player.relicPieces
          ? [{ description: "Relic pieces", quantity: 2, points: 8 }, { description: titleName, points: 4 }]
          : [{ description: "No relic pieces found", quantity: 0, points: 0 }],
        ...(player.relicPieces && { title: { name: titleName, bonus: 4, isTied: false } }),
      }];
      result.totalScore = result.baseScore + (result.achievements?.totalAchievementPoints ?? 0)
        + result.moduleResults[0]!.points;
    }
    const dom = mountInDom(
      <GameContext.Provider value={createMockGameContext(state, [])}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(dom.query('[data-testid="game-over-objective-banner"]')?.textContent).toContain("Mission Incomplete");
      expect(dom.query('[data-testid="game-over-headline"]')?.textContent).toBe("Tovak Wins!");
      const table = '[data-testid="game-over-standings-table"]';
      expect(dom.query(`${table} th:nth-child(3)`)?.textContent).toBe("Relic Pieces");
      expect(dom.queryAll(`${table} tbody td:nth-child(3)`).map((cell) => cell.textContent)).toEqual(["2", "0", "0"]);
      expect(dom.query(".game-over-module__title")?.textContent).toBe("Relic Hunting");
      const winner = dom.query('[data-testid="game-over-module-relic-player_1"]')?.textContent;
      expect(winner).toContain("Greatest Relic Hunter +4");
      expect(winner).toContain("Relic pieces (×2)");
      expect(winner).toContain("+12");
    } finally {
      dom.unmount();
    }
  });

  it("shows the relic victory banner for competitive Lost Relic when all pieces are found", () => {
    const state = createTwoOrThreePlayerEndedState({ gameEnded: true, objectiveCompleted: true });
    state.finalScoreResult!.config.modules = [{
      type: SCORING_MODULE_RELIC,
      pointsPerPiece: 4,
      titleName: "Greatest Relic Hunter",
      titleBonus: 4,
      titleTiedBonus: 2,
    }];
    const dom = mountInDom(
      <GameContext.Provider value={createMockGameContext(state, [])}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(dom.query('[data-testid="game-over-objective-banner"]')?.textContent).toBe(
        "Victory — All Relic Pieces Found!"
      );
    } finally {
      dom.unmount();
    }
  });

  it("shows coop/solo relic victory and defeat banners when titleName is absent", () => {
    for (const [objectiveCompleted, expectedText] of [
      [true, "Victory — All Relic Pieces Found!"],
      [false, "Defeat — Not All Relic Pieces Found"],
    ] as const) {
      const state = createTwoOrThreePlayerEndedState({ gameEnded: true, objectiveCompleted });
      state.finalScoreResult!.config.modules = [{
        type: SCORING_MODULE_RELIC,
        pointsPerPiece: 5,
        everyPlayerFoundBonus: 5,
        allPiecesFoundBonus: 10,
      }];
      const dom = mountInDom(
        <GameContext.Provider value={createMockGameContext(state, [])}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        expect(dom.query('[data-testid="game-over-objective-banner"]')?.textContent).toBe(expectedText);
      } finally {
        dom.unmount();
      }
    }
  });

  it("renders sole winner standings, achievements, CityConquest title breakdown, and return-to-menu action", () => {
    const onReturnToMenu = mock(() => {});
    const state = createTwoOrThreePlayerEndedState({
      gameEnded: true,
      isTied: false,
      objectiveCompleted: true,
    });
    const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <OverlayStatusProbe />
          <GameOverOverlay onReturnToMenu={onReturnToMenu} />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      expect(dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(dom.query('[data-testid="overlay-active-probe"]')?.textContent).toBe("true");
      expect(dom.query('[data-testid="game-over-objective-banner"]')?.textContent).toBe(
        "Victory — All Cities Conquered!"
      );
      expect(dom.query('[data-testid="game-over-headline"]')?.textContent).toBe("Tovak Wins!");

      // Standings sorted by rankings: Tovak (#1, 42), Arythea (#2, 36), Goldyx (#3, 12)
      const standingsRows = dom.queryAll('[data-testid="game-over-standings-table"] tbody tr');
      expect(standingsRows.length).toBe(3);
      expect(standingsRows[0]?.textContent).toContain("#1");
      expect(standingsRows[0]?.textContent).toContain("Tovak");
      expect(standingsRows[0]?.textContent).toContain("Winner");
      expect(standingsRows[0]?.textContent).toContain("42");
      expect(standingsRows[1]?.textContent).toContain("#2");
      expect(standingsRows[1]?.textContent).toContain("Arythea");
      expect(standingsRows[1]?.textContent).toContain("You");
      expect(standingsRows[1]?.textContent).toContain("36");

      // Achievements table shows categories & titles
      const achievementsText =
        dom.query('[data-testid="game-over-achievements-table"]')?.textContent ?? "";
      expect(achievementsText).toContain("Greatest Knowledge");
      expect(achievementsText).toContain("Title +3");
      expect(achievementsText).toContain("Greatest Beating");
      expect(achievementsText).toContain("Title -3");

      // CityConquest module shows Tovak's Greatest City Conqueror (+5) + breakdown
      const tovakModText =
        dom.query('[data-testid="game-over-module-city_conquest-player_1"]')?.textContent ?? "";
      expect(tovakModText).toContain("Greatest City Conqueror +5");
      expect(tovakModText).toContain("City leader (×1)");
      expect(tovakModText).toContain("City participant (×1)");
      expect(tovakModText).toContain("+16");

      // Return to Main Menu invokes callback
      dom.clickButton("game-over-return-menu");
      expect(onReturnToMenu).toHaveBeenCalledTimes(1);
    } finally {
      dom.unmount();
    }
  });

  it("renders Shared Victory (Tie) with tied ranks and Mission Incomplete banner when applicable", () => {
    const state = createTwoOrThreePlayerEndedState({
      gameEnded: true,
      isTied: true,
      objectiveCompleted: false,
    });
    const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      expect(dom.query('[data-testid="game-over-objective-banner"]')?.textContent).toBe(
        "Game Over — Mission Incomplete"
      );
      expect(dom.query('[data-testid="game-over-headline"]')?.textContent).toBe(
        "Shared Victory (Tie)"
      );
      expect(dom.query(".game-over-card__subheadline")?.textContent).toBe(
        "Arythea & Tovak tied for highest total score"
      );

      // Tied #1 and #1, followed by #3
      const standingsRows = dom.queryAll('[data-testid="game-over-standings-table"] tbody tr');
      expect(standingsRows[0]?.textContent).toContain("#1");
      expect(standingsRows[0]?.textContent).toContain("Tied");
      expect(standingsRows[1]?.textContent).toContain("#1");
      expect(standingsRows[1]?.textContent).toContain("Tied");
      expect(standingsRows[2]?.textContent).toContain("#3");

      const p0ModText =
        dom.query('[data-testid="game-over-module-city_conquest-player_0"]')?.textContent ?? "";
      expect(p0ModText).toContain("Greatest City Conqueror (Tied) +2");
    } finally {
      dom.unmount();
    }
  });

  it("toggles between full scoreboard modal and minimized board-inspection mode, and resets when gameEnded clears", () => {
    const endedState = createTwoOrThreePlayerEndedState({ gameEnded: true });
    const midGameState = createTwoOrThreePlayerEndedState({ gameEnded: false });
    const endedCtx = createMockGameContext(endedState, [], () => {}, { myPlayerId: "player_0" });
    const midCtx = createMockGameContext(midGameState, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={endedCtx}>
        <OverlayProvider>
          <OverlayStatusProbe />
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      // Initially full modal is shown and overlay is registered
      expect(dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(dom.query('[data-testid="game-over-minimized-bar"]')).toBeNull();
      expect(dom.query('[data-testid="overlay-active-probe"]')?.textContent).toBe("true");

      // Minimize to inspect final board -> unregisters overlay so map tooltips/panning work
      dom.clickButton("game-over-inspect-board");
      expect(dom.query('[data-testid="game-over-overlay"]')).toBeNull();
      expect(dom.query('[data-testid="game-over-minimized-bar"]')).not.toBeNull();
      expect(dom.query('[data-testid="overlay-active-probe"]')?.textContent).toBe("false");

      // Reopen scoreboard
      dom.clickButton("game-over-show-scoreboard");
      expect(dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(dom.query('[data-testid="overlay-active-probe"]')?.textContent).toBe("true");

      // Minimize again, then scrub back to mid-game frame (Replay) and forward to end frame:
      // overlay must hide mid-game and reset to full modal on re-entering gameEnded.
      dom.clickButton("game-over-inspect-board");
      expect(dom.query('[data-testid="game-over-minimized-bar"]')).not.toBeNull();

      dom.render(
        <GameContext.Provider value={midCtx}>
          <OverlayProvider>
            <OverlayStatusProbe />
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      expect(dom.query('[data-testid="game-over-overlay"]')).toBeNull();
      expect(dom.query('[data-testid="game-over-minimized-bar"]')).toBeNull();

      dom.render(
        <GameContext.Provider value={endedCtx}>
          <OverlayProvider>
            <OverlayStatusProbe />
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      expect(dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(dom.query('[data-testid="game-over-minimized-bar"]')).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("suppresses WaitingOverlay when gameEnded is true even when it is another player's turn", () => {
    const midGameState = createTwoOrThreePlayerEndedState({ gameEnded: false });
    const endedState = createTwoOrThreePlayerEndedState({ gameEnded: true });
    // myPlayerId is player_0 while currentPlayerId is player_1 -> WaitingOverlay shows mid-game
    const midCtx = createMockGameContext(midGameState, [], () => {}, { myPlayerId: "player_0" });
    const endedCtx = createMockGameContext(endedState, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={midCtx}>
        <WaitingOverlay />
      </GameContext.Provider>
    );

    try {
      expect(dom.query(".waiting-overlay")).not.toBeNull();
      expect(dom.container.textContent).toContain("Waiting for tovak's turn");

      dom.render(
        <GameContext.Provider value={endedCtx}>
          <WaitingOverlay />
        </GameContext.Provider>
      );
      expect(dom.query(".waiting-overlay")).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("renders Defeat without a Winner badge on solo mission failure even when winningPlayerId is populated", () => {
    const soloFailScore: FinalScoreResult = {
      config: {
        baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
        achievements: {
          enabled: false,
          mode: ACHIEVEMENT_MODE_COMPETITIVE,
          overrides: {},
        },
        modules: [],
      },
      playerResults: [
        {
          playerId: "player_0",
          baseScore: 14,
          moduleResults: [],
          totalScore: 14,
        },
      ],
      rankings: ["player_0"],
      isTied: false,
      objectiveCompleted: false,
    };
    const state = createWireState({
      phase: GAME_PHASE_END,
      turnOrder: ["player_0"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players: [createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA })],
      gameEnded: true,
      winningPlayerId: "player_0",
      finalScoreResult: soloFailScore,
    });
    const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      expect(dom.query('[data-testid="game-over-objective-banner"]')?.textContent).toBe(
        "Game Over — Mission Incomplete"
      );
      expect(dom.query('[data-testid="game-over-headline"]')?.textContent).toBe(
        "Defeat — Arythea"
      );
      const row = dom.query('[data-testid="game-over-standing-player_0"]');
      expect(row?.textContent).not.toContain("Winner");
      expect(row?.classList.contains("game-over-table__row--winner")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("manages initial focus, Tab containment, reconnect-overlay suspension, and minimize/reopen focus restoration", () => {
    const state = createTwoOrThreePlayerEndedState({ gameEnded: true });
    const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <GameOverOverlay onReturnToMenu={() => {}} />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      const dialog = dom.query('[data-testid="game-over-overlay"]')!;
      const inspectBtn = dom.queryButton("game-over-inspect-board")!;
      const returnBtn = dom.queryButton("game-over-return-menu")!;

      // Initial focus moves into the modal dialog
      expect(Object.is(dom.happyWindow.document.activeElement, dialog)).toBe(true);

      // Tab from last button wraps to first button
      returnBtn.focus();
      dialog.dispatchEvent(
        new dom.happyWindow.KeyboardEvent("keydown", {
          key: "Tab",
          bubbles: true,
          cancelable: true,
        }) as unknown as Event
      );
      expect(Object.is(dom.happyWindow.document.activeElement, inspectBtn)).toBe(true);

      // Shift+Tab from first button wraps to last button
      inspectBtn.focus();
      dialog.dispatchEvent(
        new dom.happyWindow.KeyboardEvent("keydown", {
          key: "Tab",
          shiftKey: true,
          bubbles: true,
          cancelable: true,
        }) as unknown as Event
      );
      expect(Object.is(dom.happyWindow.document.activeElement, returnBtn)).toBe(true);

      // When a higher-priority reconnect overlay is present, Escape and Tab both suspend
      const reconnectEl = dom.happyWindow.document.createElement("div");
      reconnectEl.className = "online-reconnect-overlay";
      dom.happyWindow.document.body.appendChild(reconnectEl);
      returnBtn.focus();
      const suspendedTab = new dom.happyWindow.KeyboardEvent("keydown", {
        key: "Tab",
        bubbles: true,
        cancelable: true,
      });
      dialog.dispatchEvent(suspendedTab as unknown as Event);
      expect(suspendedTab.defaultPrevented).toBe(false);
      expect(Object.is(dom.happyWindow.document.activeElement, returnBtn)).toBe(true);

      const suspendedEsc = new dom.happyWindow.KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
        cancelable: true,
      });
      dialog.dispatchEvent(suspendedEsc as unknown as Event);
      expect(suspendedEsc.defaultPrevented).toBe(false);
      expect(dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      reconnectEl.remove();

      // Escape minimizes to Inspect Final Board and focuses "Show Scoreboard"
      const escEvt = new dom.happyWindow.KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
        cancelable: true,
      });
      act(() => {
        dialog.dispatchEvent(escEvt as unknown as Event);
      });
      expect(escEvt.defaultPrevented).toBe(true);
      expect(dom.query('[data-testid="game-over-overlay"]')).toBeNull();
      const showBtn = dom.queryButton("game-over-show-scoreboard")!;
      expect(Object.is(dom.happyWindow.document.activeElement, showBtn)).toBe(true);

      dom.clickButton("game-over-show-scoreboard");
      const reopenedDialog = dom.query('[data-testid="game-over-overlay"]')!;
      expect(Object.is(dom.happyWindow.document.activeElement, reopenedDialog)).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("labels the Achievements section for Balanced Development when mode is coop_lowest_only", () => {
    const baseScore = createFullConquestFinalScore({ isTied: false });
    const balancedScore: FinalScoreResult = {
      ...baseScore,
      config: {
        ...baseScore.config,
        achievements: {
          ...baseScore.config.achievements,
          mode: ACHIEVEMENT_MODE_COOP_LOWEST_ONLY,
        },
      },
    };
    const state = {
      ...createTwoOrThreePlayerEndedState({ gameEnded: true }),
      finalScoreResult: balancedScore,
    };
    const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });

    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(dom.container.textContent).toContain("Achievements (Balanced Development)");
    } finally {
      dom.unmount();
    }
  });

  it("renders Conquer and Hold Victory Points breakdown and No Winner (Tie) headline", () => {
    const vpScore = (isTied: boolean): FinalScoreResult => ({
      config: {
        baseScoreMode: BASE_SCORE_VICTORY_POINTS,
        achievements: {
          enabled: false,
          mode: ACHIEVEMENT_MODE_COMPETITIVE,
          overrides: {},
        },
        modules: [
          {
            type: SCORING_MODULE_VICTORY_POINTS,
            keepPoints: 3,
            mageTowerPoints: 2,
          },
        ],
      },
      playerResults: [
        {
          playerId: "player_0",
          baseScore: 0,
          moduleResults: [
            {
              moduleType: SCORING_MODULE_VICTORY_POINTS,
              points: isTied ? 12 : 10,
              breakdown: [
                { description: "Controlled Keeps", points: 6, quantity: 2 },
                { description: "Controlled Mage Towers", points: isTied ? 6 : 4, quantity: isTied ? 3 : 2 },
              ],
            },
          ],
          totalScore: isTied ? 12 : 10,
        },
        {
          playerId: "player_1",
          baseScore: 0,
          moduleResults: [
            {
              moduleType: SCORING_MODULE_VICTORY_POINTS,
              points: isTied ? 12 : 5,
              breakdown: [
                { description: "Controlled Keeps", points: isTied ? 6 : 3, quantity: isTied ? 2 : 1 },
                { description: "Controlled Mage Towers", points: isTied ? 6 : 2, quantity: isTied ? 3 : 1 },
              ],
            },
          ],
          totalScore: isTied ? 12 : 5,
        },
      ],
      rankings: ["player_0", "player_1"],
      isTied,
    });

    const tieState = {
      ...createTwoOrThreePlayerEndedState({ gameEnded: true, isTied: true }),
      winningPlayerId: null,
      finalScoreResult: vpScore(true),
    };
    const tieCtx = createMockGameContext(tieState, [], () => {}, { myPlayerId: "player_0" });
    const dom = mountInDom(
      <GameContext.Provider value={tieCtx}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(dom.query('[data-testid="game-over-headline"]')?.textContent).toBe("No Winner (Tie)");
      expect(dom.container.textContent).toContain("Victory Points");
      expect(dom.container.textContent).toContain("Controlled Keeps");
      expect(dom.container.textContent).not.toContain("Base Fame");
    } finally {
      dom.unmount();
    }
  });

  it("prioritizes winningPlayerId and Conceded badge over tie when conceded with equal or higher score", () => {
    const concededScore = (p0Score: number, p1Score: number, isTied: boolean): FinalScoreResult => ({
      config: {
        baseScoreMode: BASE_SCORE_VICTORY_POINTS,
        achievements: {
          enabled: false,
          mode: ACHIEVEMENT_MODE_COMPETITIVE,
          overrides: {},
        },
        modules: [],
      },
      playerResults: [
        { playerId: "player_0", baseScore: p0Score, moduleResults: [], totalScore: p0Score },
        { playerId: "player_1", baseScore: p1Score, moduleResults: [], totalScore: p1Score },
      ],
      rankings: ["player_0", "player_1"],
      isTied,
      concededByPlayerId: "player_0",
    });

    for (const [p0, p1, isTied] of [
      [0, 0, true],
      [12, 5, false],
    ] as const) {
      const state = {
        ...createTwoOrThreePlayerEndedState({ gameEnded: true, isTied }),
        winningPlayerId: "player_1",
        finalScoreResult: concededScore(p0, p1, isTied),
      };
      const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });
      const dom = mountInDom(
        <GameContext.Provider value={ctx}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        expect(dom.query('[data-testid="game-over-headline"]')?.textContent).toBe("Tovak Wins!");
        expect(dom.query(".game-over-card__subheadline")?.textContent).toBe("Arythea conceded");
        const p0Row = dom.query('[data-testid="game-over-standing-player_0"]');
        const p1Row = dom.query('[data-testid="game-over-standing-player_1"]');
        expect(p0Row?.querySelector(".game-over-badge--conceded")?.textContent).toBe("Conceded");
        expect(p0Row?.querySelector(".game-over-badge--winner")).toBeNull();
        expect(p1Row?.querySelector(".game-over-badge--winner")?.textContent).toBe("Winner");
        expect(p1Row?.querySelector(".game-over-badge--conceded")).toBeNull();
      } finally {
        dom.unmount();
      }
    }
  });

  it("renders dual Faction scoring modules distinctly with config titleName", () => {
    const state = {
      ...createTwoOrThreePlayerEndedState({ gameEnded: true, isTied: false }),
      winningPlayerId: "player_0",
      finalScoreResult: {
        config: {
          baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
          achievements: {
            enabled: false,
            mode: ACHIEVEMENT_MODE_COMPETITIVE,
            overrides: {},
          },
          modules: [
            {
              type: SCORING_MODULE_FACTION,
              factionName: FACTION_ELEMENTALIST_SCORING_ID,
              titleName: "Elementalist's Greatest Enemy",
              titleBonus: 5,
              titleTiedBonus: 2,
            },
            {
              type: SCORING_MODULE_FACTION,
              factionName: FACTION_DARK_CRUSADERS_SCORING_ID,
              titleName: "Dark Crusader's Greatest Enemy",
              titleBonus: 5,
              titleTiedBonus: 2,
            },
          ],
        },
        playerResults: [
          {
            playerId: "player_0",
            baseScore: 10,
            moduleResults: [
              {
                moduleType: SCORING_MODULE_FACTION,
                points: 5,
                breakdown: [{ description: "Elementalist's Greatest Enemy", points: 5 }],
                title: { name: "Elementalist's Greatest Enemy", bonus: 5, isTied: false },
              },
              {
                moduleType: SCORING_MODULE_FACTION,
                points: 0,
                breakdown: [{ description: "No faction tokens", points: 0, quantity: 0 }],
              },
            ],
            totalScore: 15,
          },
          {
            playerId: "player_1",
            baseScore: 8,
            moduleResults: [
              {
                moduleType: SCORING_MODULE_FACTION,
                points: 0,
                breakdown: [{ description: "No faction tokens", points: 0, quantity: 0 }],
              },
              {
                moduleType: SCORING_MODULE_FACTION,
                points: 5,
                breakdown: [{ description: "Dark Crusader's Greatest Enemy", points: 5 }],
                title: { name: "Dark Crusader's Greatest Enemy", bonus: 5, isTied: false },
              },
            ],
            totalScore: 13,
          },
        ],
        rankings: ["player_0", "player_1"],
        isTied: false,
      },
    };
    const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });
    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      const slot0 = dom.query('[data-testid="game-over-module-faction-0"]');
      const slot1 = dom.query('[data-testid="game-over-module-faction-1"]');
      expect(slot0?.querySelector(".game-over-module__title")?.textContent).toBe(
        "Elementalist's Greatest Enemy"
      );
      expect(slot1?.querySelector(".game-over-module__title")?.textContent).toBe(
        "Dark Crusader's Greatest Enemy"
      );
      expect(
        slot0?.querySelector('[data-testid="game-over-module-faction-0-player_0"]')?.textContent
      ).toContain("+5");
      expect(
        slot0?.querySelector('[data-testid="game-over-module-faction-0-player_1"]')?.textContent
      ).toContain("0");
      expect(
        slot0?.querySelector('[data-testid="game-over-module-faction-0-player_1"] .game-over-module__badge')
      ).toBeNull();
      expect(
        slot1?.querySelector('[data-testid="game-over-module-faction-1-player_1"]')?.textContent
      ).toContain("+5");
      expect(
        slot1?.querySelector('[data-testid="game-over-module-faction-1-player_0"]')?.textContent
      ).toContain("0");
      expect(
        slot1?.querySelector('[data-testid="game-over-module-faction-1-player_0"] .game-over-module__badge')
      ).toBeNull();
    } finally {
      dom.unmount();
    }

    // Single Faction module preserves singleton data-testid without index suffix.
    const singleState = {
      ...state,
      finalScoreResult: {
        ...state.finalScoreResult,
        config: {
          ...state.finalScoreResult.config,
          modules: [state.finalScoreResult.config.modules[0]!],
        },
        playerResults: state.finalScoreResult.playerResults.map((pr) => ({
          ...pr,
          moduleResults: [pr.moduleResults[0]!],
        })),
      },
    };
    const singleCtx = createMockGameContext(singleState, [], () => {}, { myPlayerId: "player_0" });
    const singleDom = mountInDom(
      <GameContext.Provider value={singleCtx}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      const singleton = singleDom.query('[data-testid="game-over-module-faction"]');
      expect(singleton).not.toBeNull();
      expect(singleton?.querySelector(".game-over-module__title")?.textContent).toBe(
        "Elementalist's Greatest Enemy"
      );
      expect(singleDom.query('[data-testid="game-over-module-faction-0"]')).toBeNull();
    } finally {
      singleDom.unmount();
    }
  });

  it("renders faction leaders victory and defeat banners", () => {
    for (const [objectiveCompleted, expected, expectedClass] of [
      [true, "Victory — All Faction Leaders Defeated!", "game-over-card__banner--success"],
      [false, "Defeat — Faction Leaders Survived", "game-over-card__banner--incomplete"],
    ] as const) {
      const state = {
        ...createTwoOrThreePlayerEndedState({ gameEnded: true, isTied: false }),
        winningPlayerId: objectiveCompleted ? "player_0" : null,
        finalScoreResult: {
          config: {
            baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
            achievements: { enabled: false, mode: ACHIEVEMENT_MODE_COMPETITIVE, overrides: {} },
            modules: [
              {
                type: SCORING_MODULE_OBJECTIVE_COMPLETION,
                objectives: [
                  {
                    id: OBJECTIVE_FACTION_LEADERS_DEFEATED,
                    description: "Avatars of Tezla defeated",
                    pointsEach: 10,
                  },
                ],
              },
            ],
          },
          playerResults: [
            { playerId: "player_0", baseScore: 10, moduleResults: [], totalScore: 10 },
            { playerId: "player_1", baseScore: 8, moduleResults: [], totalScore: 8 },
          ],
          rankings: ["player_0", "player_1"],
          isTied: false,
          objectiveCompleted,
        },
      };
      const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });
      const dom = mountInDom(
        <GameContext.Provider value={ctx}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        const banner = dom.query('[data-testid="game-over-objective-banner"]');
        expect(banner?.textContent).toBe(expected);
        expect(banner?.classList.contains(expectedClass)).toBe(true);
      } finally {
        dom.unmount();
      }
    }
  });

  it("renders Graveyards Sealed objective banners for victory, coop tie, and solo/mp defeat", () => {
    const modules = [
      {
        type: SCORING_MODULE_OBJECTIVE_COMPLETION,
        objectives: [
          {
            id: OBJECTIVE_GRAVEYARDS_SEALED,
            description: "Graveyards sealed",
            pointsEach: 5,
          },
          {
            id: OBJECTIVE_FACTION_LEADERS_DEFEATED,
            description: "Necromancer defeated",
            pointsEach: 10,
          },
        ],
        allObjectivesCompletedBonus: 10,
      },
    ];
    for (const [objectiveCompleted, isTied, isCoop, expected, expectedClass] of [
      [
        true,
        false,
        false,
        "Victory — Graveyards Sealed & Necromancer Defeated!",
        "game-over-card__banner--success",
      ],
      [
        true,
        true,
        true,
        "Victory — Graveyards Sealed & Necromancer Defeated!",
        "game-over-card__banner--success",
      ],
      [false, false, false, "Defeat — Objective Not Completed", "game-over-card__banner--incomplete"],
    ] as const) {
      const state = {
        ...createTwoOrThreePlayerEndedState({ gameEnded: true, isTied }),
        winningPlayerId: objectiveCompleted && !isTied ? "player_0" : null,
        finalScoreResult: {
          config: {
            baseScoreMode: isCoop ? BASE_SCORE_LOWEST_FAME : BASE_SCORE_INDIVIDUAL_FAME,
            achievements: {
              enabled: false,
              mode: isCoop ? ACHIEVEMENT_MODE_COOP_BEST_ONLY : ACHIEVEMENT_MODE_COMPETITIVE,
              overrides: {},
            },
            modules,
          },
          playerResults: [
            { playerId: "player_0", baseScore: 10, moduleResults: [], totalScore: 10 },
            { playerId: "player_1", baseScore: 8, moduleResults: [], totalScore: isTied ? 10 : 8 },
          ],
          rankings: ["player_0", "player_1"],
          isTied,
          objectiveCompleted,
        },
      };
      const ctx = createMockGameContext(state, [], () => {}, { myPlayerId: "player_0" });
      const dom = mountInDom(
        <GameContext.Provider value={ctx}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        const banner = dom.query('[data-testid="game-over-objective-banner"]');
        expect(banner?.textContent).toBe(expected);
        expect(banner?.classList.contains(expectedClass)).toBe(true);
      } finally {
        dom.unmount();
      }
    }

    const soloDefeatState = createWireState({
      phase: GAME_PHASE_END,
      gameEnded: true,
      winningPlayerId: null,
      players: [createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA, fame: 4 })],
      finalScoreResult: {
        config: {
          baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
          achievements: { enabled: false, mode: ACHIEVEMENT_MODE_COMPETITIVE, overrides: {} },
          modules,
        },
        playerResults: [{ playerId: "player_0", baseScore: 4, moduleResults: [], totalScore: 4 }],
        rankings: ["player_0"],
        isTied: false,
        objectiveCompleted: false,
      },
    });
    const soloDom = mountInDom(
      <GameContext.Provider value={createMockGameContext(soloDefeatState, [], () => {}, { myPlayerId: "player_0" })}>
        <OverlayProvider>
          <GameOverOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(soloDom.query('[data-testid="game-over-objective-banner"]')?.textContent).toBe(
        "Defeat — Objective Not Completed"
      );
      expect(soloDom.container.textContent).toContain("Defeat");
    } finally {
      soloDom.unmount();
    }
  });

  it("renders High Priestess victory and defeat banners for Hidden Valley Coop and Solo", () => {
    const modules: FinalScoreResult["config"]["modules"] = [
      {
        type: SCORING_MODULE_OBJECTIVE_COMPLETION,
        objectives: [
          {
            id: OBJECTIVE_FACTION_LEADERS_DEFEATED,
            description: "High Priestess defeated",
            pointsEach: 20,
          },
        ],
      },
    ];

    for (const [objectiveCompleted, expectedText, expectedClass] of [
      [true, "Victory — High Priestess Defeated!", "game-over-card__banner--success"],
      [false, "Defeat — High Priestess Survived", "game-over-card__banner--incomplete"],
    ] as const) {
      const coopState = {
        ...createTwoOrThreePlayerEndedState({ gameEnded: true }),
        scenarioId: SCENARIO_HIDDEN_VALLEY_COOP_2P,
        winningPlayerId: objectiveCompleted ? "player_0" : null,
        finalScoreResult: {
          config: {
            baseScoreMode: BASE_SCORE_LOWEST_FAME,
            achievements: { enabled: false, mode: ACHIEVEMENT_MODE_COOP_BEST_ONLY, overrides: {} },
            modules,
          },
          playerResults: [
            { playerId: "player_0", baseScore: 10, moduleResults: [], totalScore: 10 },
            { playerId: "player_1", baseScore: 12, moduleResults: [], totalScore: 12 },
          ],
          rankings: ["player_0", "player_1"],
          isTied: false,
          objectiveCompleted,
        },
      };
      const coopDom = mountInDom(
        <GameContext.Provider value={createMockGameContext(coopState, [], () => {}, { myPlayerId: "player_0" })}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        const banner = coopDom.query('[data-testid="game-over-objective-banner"]');
        expect(banner?.textContent).toBe(expectedText);
        expect(banner?.classList.contains(expectedClass)).toBe(true);
      } finally {
        coopDom.unmount();
      }

      const soloState = createWireState({
        phase: GAME_PHASE_END,
        scenarioId: SCENARIO_HIDDEN_VALLEY_SOLO,
        gameEnded: true,
        winningPlayerId: objectiveCompleted ? "player_0" : null,
        players: [createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA, fame: 8 })],
        finalScoreResult: {
          config: {
            baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
            achievements: { enabled: false, mode: ACHIEVEMENT_MODE_COMPETITIVE, overrides: {} },
            modules,
          },
          playerResults: [{ playerId: "player_0", baseScore: 8, moduleResults: [], totalScore: 8 }],
          rankings: ["player_0"],
          isTied: false,
          objectiveCompleted,
        },
      });
      const soloDom = mountInDom(
        <GameContext.Provider value={createMockGameContext(soloState, [], () => {}, { myPlayerId: "player_0" })}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        const banner = soloDom.query('[data-testid="game-over-objective-banner"]');
        expect(banner?.textContent).toBe(expectedText);
        expect(banner?.classList.contains(expectedClass)).toBe(true);
      } finally {
        soloDom.unmount();
      }

      const compState = {
        ...createTwoOrThreePlayerEndedState({ gameEnded: true }),
        scenarioId: SCENARIO_HIDDEN_VALLEY_COMP_2P,
        winningPlayerId: objectiveCompleted ? "player_0" : null,
        finalScoreResult: {
          config: {
            baseScoreMode: BASE_SCORE_INDIVIDUAL_FAME,
            achievements: { enabled: true, mode: ACHIEVEMENT_MODE_COMPETITIVE, overrides: {} },
            modules: [
              {
                type: SCORING_MODULE_FACTION,
                factionName: FACTION_ELEMENTALIST_SCORING_ID,
                titleName: "Greatest Enemy",
                titleBonus: 5,
                titleTiedBonus: 2,
              },
            ],
          },
          playerResults: [
            { playerId: "player_0", baseScore: 14, moduleResults: [], totalScore: 14 },
            { playerId: "player_1", baseScore: 10, moduleResults: [], totalScore: 10 },
          ],
          rankings: ["player_0", "player_1"],
          isTied: false,
          objectiveCompleted,
        },
      };
      const compDom = mountInDom(
        <GameContext.Provider value={createMockGameContext(compState, [], () => {}, { myPlayerId: "player_0" })}>
          <OverlayProvider>
            <GameOverOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        const banner = compDom.query('[data-testid="game-over-objective-banner"]');
        expect(banner?.textContent).toBe(expectedText);
        expect(banner?.classList.contains(expectedClass)).toBe(true);
      } finally {
        compDom.unmount();
      }
    }
  });
});
