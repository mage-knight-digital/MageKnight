import { afterEach, describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ACHIEVEMENT_GREATEST_KNOWLEDGE,
  ACHIEVEMENT_MODE_COMPETITIVE,
  BASE_SCORE_LOWEST_FAME,
  TEAM_A,
  TEAM_B,
} from "@mage-knight/shared";
import { GameContext } from "../../../contexts/GameContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { createMockGameContext } from "../../../../__tests__/helpers/clientStateFixtures";
import type { ClientGameState, FinalScoreResult } from "../../../rust";
import { GameOverOverlay } from "../GameOverOverlay";

let mockState: ClientGameState | null = null;
const mockMyPlayerId = "player_0";

function renderGameOver(): string {
  const ctx = createMockGameContext(mockState!, [], () => {}, { myPlayerId: mockMyPlayerId });
  return renderToStaticMarkup(
    <GameContext.Provider value={ctx}>
      <OverlayProvider>
        <GameOverOverlay />
      </OverlayProvider>
    </GameContext.Provider>
  );
}

afterEach(() => {
  mockState = null;
});

function makeTeamState(finalScoreResult: FinalScoreResult): ClientGameState {
  const mkPlayer = (
    id: string,
    hero: "arythea" | "tovak" | "goldyx" | "norowas",
    team: "team_a" | "team_b"
  ) => ({
    id,
    hero,
    team,
    position: { q: 0, r: 0 },
    fame: 10,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [],
    handCount: 0,
    deckCount: 0,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    factionTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: 0,
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    selectedTactic: null,
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    isInteracting: false,
    reputationBonusAppliedThisTurn: false,
    roundOrderTokenFlipped: false,
    eliminated: false,
    pending: null,
  });

  return {
    gameEnded: true,
    winningPlayerId: finalScoreResult.isTied ? null : finalScoreResult.rankings[0] ?? null,
    finalScoreResult,
    players: [
      mkPlayer("player_0", "arythea", TEAM_A),
      mkPlayer("player_1", "tovak", TEAM_A),
      mkPlayer("player_2", "goldyx", TEAM_B),
      mkPlayer("player_3", "norowas", TEAM_B),
    ],
  } as unknown as ClientGameState;
}

function makeFinalScore(overrides: Partial<FinalScoreResult> = {}): FinalScoreResult {
  const baseTeamA = {
    team: TEAM_A,
    playerIds: ["player_0", "player_1"],
    baseScore: 10,
    achievements: {
      categoryScores: [
        {
          category: ACHIEVEMENT_GREATEST_KNOWLEDGE,
          basePoints: 6,
          titleBonus: 3,
          totalPoints: 9,
          hasTitle: true,
          isTied: false,
        },
      ],
      totalAchievementPoints: 9,
    },
    moduleResults: [],
    totalScore: 19,
  };
  const baseTeamB = {
    team: TEAM_B,
    playerIds: ["player_2", "player_3"],
    baseScore: 15,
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
      ],
      totalAchievementPoints: 2,
    },
    moduleResults: [],
    totalScore: 17,
  };
  return {
    config: {
      baseScoreMode: BASE_SCORE_LOWEST_FAME,
      achievements: { enabled: true, mode: ACHIEVEMENT_MODE_COMPETITIVE, overrides: {} },
      modules: [],
    },
    playerResults: [
      { playerId: "player_0", baseScore: 10, achievements: baseTeamA.achievements, moduleResults: [], totalScore: 19 },
      { playerId: "player_1", baseScore: 10, achievements: baseTeamA.achievements, moduleResults: [], totalScore: 19 },
      { playerId: "player_2", baseScore: 15, achievements: baseTeamB.achievements, moduleResults: [], totalScore: 17 },
      { playerId: "player_3", baseScore: 15, achievements: baseTeamB.achievements, moduleResults: [], totalScore: 17 },
    ],
    rankings: ["player_0", "player_1", "player_2", "player_3"],
    isTied: false,
    teamResults: [baseTeamA, baseTeamB],
    winningTeam: TEAM_A,
    ...overrides,
  };
}

function extractRow(html: string, testId: string): string {
  const marker = `data-testid="${testId}"`;
  const markerIdx = html.indexOf(marker);
  expect(markerIdx).toBeGreaterThan(-1);
  const startIdx = html.lastIndexOf("<tr", markerIdx);
  const endIdx = html.indexOf("</tr>", markerIdx);
  expect(startIdx).toBeGreaterThan(-1);
  expect(endIdx).toBeGreaterThan(startIdx);
  return html.slice(startIdx, endIdx + "</tr>".length);
}

describe("GameOverOverlay team scoring", () => {
  test("renders team standings, winning team headline, and member names", () => {
    mockState = makeTeamState(makeFinalScore());
    const html = renderGameOver();

    expect(html).toContain("Team A Wins!");
    const teamARow = extractRow(html, "game-over-team-standing-team_a");
    expect(teamARow).toContain("Arythea &amp; Tovak");
    expect(teamARow).toContain("game-over-table__row--winner");
    expect(teamARow).toContain(">10<");
    expect(teamARow).toContain(">+9<");
    expect(teamARow).toContain(">19<");

    const teamBRow = extractRow(html, "game-over-team-standing-team_b");
    expect(teamBRow).toContain("Goldyx &amp; Norowas");
    expect(teamBRow).not.toContain("game-over-table__row--winner");
    expect(teamBRow).toContain(">15<");
    expect(teamBRow).toContain(">+2<");
    expect(teamBRow).toContain(">17<");
  });

  test("renders tied teams headline when teams tie", () => {
    const score = makeFinalScore({ isTied: true, winningTeam: undefined });
    score.teamResults![1]!.totalScore = 19;
    mockState = makeTeamState(score);
    const html = renderGameOver();

    expect(html).toContain("No Winner (Tie)");
    expect(html).not.toContain("Shared Victory");
    expect(html).not.toContain("game-over-table__row--winner");
    expect(html).not.toContain(">Winner<");
    expect(html).toContain("#1");
    expect(html).toContain("Team A &amp; Team B tied for highest total score");
  });

  test("renders opposing team winner on team concede", () => {
    const score = makeFinalScore({
      winningTeam: TEAM_B,
      concededByPlayerId: "player_0",
      isTied: false,
    });
    mockState = makeTeamState(score);
    const html = renderGameOver();

    expect(html).toContain("Team B Wins!");
    expect(html).toContain("Arythea conceded");
  });

  test("renders heraldic victory crest, hero portrait, total score medallion, expedition summary strip, and plain-English achievement subtitles", () => {
    mockState = makeTeamState(makeFinalScore());
    const html = renderGameOver();

    expect(html).toContain('data-testid="game-over-victory-crest"');
    expect(html).toContain('data-testid="game-over-hero-portrait"');
    expect(html).toContain('data-testid="game-over-total-medallion"');
    expect(html).toContain('data-testid="game-over-expedition-summary"');
    expect(html).toContain("Conquered Sites");
    expect(html).toContain("Spells and Advanced Actions");
    expect(html).toContain("Crystals and Artifacts");
    expect(html).toContain("Recruited Units");
    expect(html).toContain("Conquered Shields");
    expect(html).toContain("Adventure Sites");
    expect(html).toContain("Wounds in Deck");
  });
});
