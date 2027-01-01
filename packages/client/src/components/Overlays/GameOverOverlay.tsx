import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import {
  ACHIEVEMENT_GREATEST_ADVENTURER,
  ACHIEVEMENT_GREATEST_BEATING,
  ACHIEVEMENT_GREATEST_CONQUEROR,
  ACHIEVEMENT_GREATEST_KNOWLEDGE,
  ACHIEVEMENT_GREATEST_LEADER,
  ACHIEVEMENT_GREATEST_LOOT,
  ACHIEVEMENT_MODE_COOP_LOWEST_ONLY,
  ALL_ACHIEVEMENT_CATEGORIES,
  BASE_SCORE_VICTORY_POINTS,
  CARD_WOUND,
  HERO_NAMES,
  hexKey,
  OBJECTIVE_CITIES_CONQUERED,
  OBJECTIVE_FACTION_LEADERS_DEFEATED,
  OBJECTIVE_GRAVEYARDS_SEALED,
  SCORING_MODULE_CITY_CONQUEST,
  SCORING_MODULE_FACTION,
  SCORING_MODULE_MINE,
  SCORING_MODULE_OBJECTIVE_COMPLETION,
  SCORING_MODULE_RELIC,
  SCORING_MODULE_TIME_EFFICIENCY,
  SCORING_MODULE_VICTORY_POINTS,
  SCORING_MODULE_VOLKARE,
  TEAM_A,
  TEAM_LABELS,
  isHiddenValleyScenario,
  isOneToReturnScenario,
} from "@mage-knight/shared";
import type {
  AchievementCategory,
  ClientHexState,
  ClientPlayer,
  FinalScoreResult,
  PlayerScoreResult,
  ScoringModuleType,
  TeamScoreResult,
} from "../../rust";
import { getHeroTokenUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import { useGame } from "../../hooks/useGame";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import "./GameOverOverlay.css";

const ACHIEVEMENT_LABELS: Record<AchievementCategory, string> = {
  [ACHIEVEMENT_GREATEST_KNOWLEDGE]: "Greatest Knowledge",
  [ACHIEVEMENT_GREATEST_LOOT]: "Greatest Loot",
  [ACHIEVEMENT_GREATEST_LEADER]: "Greatest Leader",
  [ACHIEVEMENT_GREATEST_CONQUEROR]: "Greatest Conqueror",
  [ACHIEVEMENT_GREATEST_ADVENTURER]: "Greatest Adventurer",
  [ACHIEVEMENT_GREATEST_BEATING]: "Greatest Beating",
};

const ACHIEVEMENT_SUBTITLES: Record<AchievementCategory, string> = {
  [ACHIEVEMENT_GREATEST_KNOWLEDGE]: "Spells and Advanced Actions",
  [ACHIEVEMENT_GREATEST_LOOT]: "Crystals and Artifacts",
  [ACHIEVEMENT_GREATEST_LEADER]: "Recruited Units",
  [ACHIEVEMENT_GREATEST_CONQUEROR]: "Conquered Shields",
  [ACHIEVEMENT_GREATEST_ADVENTURER]: "Adventure Sites",
  [ACHIEVEMENT_GREATEST_BEATING]: "Wounds in Deck",
};

const MODULE_LABELS: Record<ScoringModuleType, string> = {
  [SCORING_MODULE_CITY_CONQUEST]: "City Conquest",
  [SCORING_MODULE_TIME_EFFICIENCY]: "Time Efficiency",
  [SCORING_MODULE_OBJECTIVE_COMPLETION]: "Objective Completion",
  [SCORING_MODULE_MINE]: "Mine Liberation",
  [SCORING_MODULE_RELIC]: "Relic Hunting",
  [SCORING_MODULE_FACTION]: "Faction Standing",
  [SCORING_MODULE_VOLKARE]: "Volkare's Defeat",
  [SCORING_MODULE_VICTORY_POINTS]: "Victory Points",
};

export interface GameOverOverlayProps {
  readonly onReturnToMenu?: () => void;
}

interface RankedEntry {
  readonly rank: number;
  readonly playerId: string;
  readonly playerName: string;
  readonly isMe: boolean;
  readonly isWinner: boolean;
  readonly score: PlayerScoreResult;
}

interface RankedTeamEntry {
  readonly rank: number;
  readonly teamResult: TeamScoreResult;
  readonly label: string;
  readonly memberNames: string;
  readonly isMyTeam: boolean;
  readonly isWinner: boolean;
}

function formatSignedPoints(points: number): string {
  if (points > 0) return `+${points}`;
  return String(points);
}

function resolvePlayerName(playerId: string, players: readonly ClientPlayer[]): string {
  const player = players.find((p) => p.id === playerId);
  if (!player) return playerId;
  return HERO_NAMES[player.hero] ?? player.hero;
}

function formatObjectiveBanner(
  result: FinalScoreResult,
  isHiddenValley = false
): {
  readonly text: string;
  readonly succeeded: boolean;
} | null {
  if (result.objectiveCompleted === undefined) {
    return null;
  }
  const hasVolkare = result.config.modules.some((m) => m.type === SCORING_MODULE_VOLKARE);
  const hasRelic = result.config.modules.some((m) => m.type === SCORING_MODULE_RELIC);
  const isCoopOrSoloRelic = result.config.modules.some(
    (m) => m.type === SCORING_MODULE_RELIC && !m.titleName
  );
  const hasGraveyardsObjective = result.config.modules.some(
    (m) =>
      m.type === SCORING_MODULE_OBJECTIVE_COMPLETION &&
      m.objectives.some((o) => o.id === OBJECTIVE_GRAVEYARDS_SEALED)
  );
  const hasFactionLeadersObjective = result.config.modules.some(
    (m) =>
      m.type === SCORING_MODULE_OBJECTIVE_COMPLETION &&
      m.objectives.some((o) => o.id === OBJECTIVE_FACTION_LEADERS_DEFEATED)
  );
  if (!result.objectiveCompleted) {
    return {
      text: hasVolkare
        ? "Defeat — Volkare Prevails"
        : isCoopOrSoloRelic
          ? "Defeat — Not All Relic Pieces Found"
          : hasGraveyardsObjective
            ? "Defeat — Objective Not Completed"
            : isHiddenValley
              ? "Defeat — High Priestess Survived"
              : hasFactionLeadersObjective
                ? "Defeat — Faction Leaders Survived"
                : "Game Over — Mission Incomplete",
      succeeded: false,
    };
  }
  if (hasVolkare) {
    return { text: "Victory — Volkare Defeated!", succeeded: true };
  }
  if (hasRelic) {
    return { text: "Victory — All Relic Pieces Found!", succeeded: true };
  }
  if (hasGraveyardsObjective) {
    return { text: "Victory — Graveyards Sealed & Necromancer Defeated!", succeeded: true };
  }
  if (isHiddenValley) {
    return { text: "Victory — High Priestess Defeated!", succeeded: true };
  }
  if (hasFactionLeadersObjective) {
    return { text: "Victory — All Faction Leaders Defeated!", succeeded: true };
  }
  const isCityObjective = result.config.modules.some(
    (m) =>
      m.type === SCORING_MODULE_CITY_CONQUEST ||
      (m.type === SCORING_MODULE_OBJECTIVE_COMPLETION &&
        m.objectives.some((o) => o.id === OBJECTIVE_CITIES_CONQUERED))
  );
  return {
    text: isCityObjective
      ? "Victory — All Cities Conquered!"
      : "Victory — Mission Accomplished!",
    succeeded: true,
  };
}

function countConqueredSitesForPlayer(
  mapHexes: Record<string, ClientHexState> | undefined,
  playerId: string,
): number {
  if (!mapHexes) return 0;
  let count = 0;
  const seenPairs = new Set<string>();
  for (const hex of Object.values(mapHexes)) {
    const site = hex.site;
    if (!site || !site.isConquered) continue;
    const ownsSite = site.owner === playerId || hex.shieldTokens.includes(playerId);
    if (!ownsSite) continue;
    if (site.partnerCoord) {
      const a = hexKey(hex.coord);
      const b = hexKey(site.partnerCoord);
      const pairKey = a < b ? `${a}|${b}` : `${b}|${a}`;
      if (seenPairs.has(pairKey)) continue;
      seenPairs.add(pairKey);
    }
    count += 1;
  }
  return count;
}

export function GameOverOverlay({ onReturnToMenu }: GameOverOverlayProps = {}) {
  const { state, myPlayerId } = useGame();

  if (!state?.gameEnded) {
    return null;
  }

  return (
    <GameOverScoreboard
      players={state.players}
      mapHexes={state.map?.hexes}
      winningPlayerId={state.winningPlayerId ?? null}
      finalScore={state.finalScoreResult}
      isPortalReturn={isOneToReturnScenario(state.scenarioId)}
      isHiddenValley={isHiddenValleyScenario(state.scenarioId)}
      myPlayerId={myPlayerId}
      onReturnToMenu={onReturnToMenu}
    />
  );
}

interface GameOverScoreboardProps {
  readonly players: readonly ClientPlayer[];
  readonly mapHexes?: Record<string, ClientHexState>;
  readonly winningPlayerId: string | null;
  readonly finalScore: FinalScoreResult | undefined;
  readonly isPortalReturn?: boolean;
  readonly isHiddenValley?: boolean;
  readonly myPlayerId: string;
  readonly onReturnToMenu?: () => void;
}

const FOCUSABLE_SELECTOR =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';
const RECONNECT_OVERLAY_SELECTOR = ".online-reconnect-overlay";

function GameOverScoreboard({
  players,
  mapHexes,
  winningPlayerId,
  finalScore,
  isPortalReturn = false,
  isHiddenValley = false,
  myPlayerId,
  onReturnToMenu,
}: GameOverScoreboardProps) {
  const [isMinimized, setIsMinimized] = useState(false);
  const dialogRef = useRef<HTMLDivElement>(null);
  const showScoreboardBtnRef = useRef<HTMLButtonElement>(null);

  useRegisterOverlay(!isMinimized);

  useEffect(() => {
    if (isMinimized) {
      showScoreboardBtnRef.current?.focus();
    } else if (!document.querySelector(RECONNECT_OVERLAY_SELECTOR)) {
      dialogRef.current?.focus();
    }
  }, [isMinimized]);

  const handleDialogKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (document.querySelector(RECONNECT_OVERLAY_SELECTOR)) return;

    if (e.key === "Escape") {
      e.preventDefault();
      setIsMinimized(true);
      return;
    }

    if (e.key !== "Tab") return;
    const dialog = dialogRef.current;
    if (!dialog) return;

    const focusables = Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
    if (focusables.length === 0) {
      e.preventDefault();
      dialog.focus();
      return;
    }

    const first = focusables[0]!;
    const last = focusables[focusables.length - 1]!;
    const active = document.activeElement;

    if (e.shiftKey) {
      if (active === first || active === dialog || !dialog.contains(active)) {
        e.preventDefault();
        last.focus();
      }
    } else if (active === last || active === dialog || !dialog.contains(active)) {
      e.preventDefault();
      first.focus();
    }
  };

  const isSoloFailure = players.length === 1 && finalScore?.objectiveCompleted === false;
  const concededByPlayerId = finalScore?.concededByPlayerId;

  const rankedEntries = useMemo<readonly RankedEntry[]>(() => {
    if (!finalScore) return [];
    const byId = new Map(finalScore.playerResults.map((pr) => [pr.playerId, pr]));
    const orderedIds =
      finalScore.rankings.length > 0
        ? finalScore.rankings
        : finalScore.playerResults.map((pr) => pr.playerId);

    const orderedScores: PlayerScoreResult[] = [];
    for (const id of orderedIds) {
      const pr = byId.get(id);
      if (pr) orderedScores.push(pr);
    }
    const topScore =
      orderedScores.length > 0
        ? Math.max(...orderedScores.map((pr) => pr.totalScore))
        : 0;

    let currentRank = 1;
    return orderedScores.map((score, index) => {
      if (index > 0 && score.totalScore < orderedScores[index - 1]!.totalScore) {
        currentRank = index + 1;
      }
      const isWinner = isSoloFailure
        ? false
        : concededByPlayerId != null
          ? winningPlayerId === score.playerId
          : finalScore.isTied
            ? score.totalScore === topScore
            : winningPlayerId === score.playerId;
      return {
        rank: currentRank,
        playerId: score.playerId,
        playerName: resolvePlayerName(score.playerId, players),
        isMe: score.playerId === myPlayerId,
        isWinner,
        score,
      };
    });
  }, [finalScore, isSoloFailure, concededByPlayerId, players, myPlayerId, winningPlayerId]);

  const rankedTeamEntries = useMemo<readonly RankedTeamEntry[]>(() => {
    const teamResults = finalScore?.teamResults;
    if (!teamResults || teamResults.length === 0) return [];
    const sorted = [...teamResults].sort(
      (a, b) => b.totalScore - a.totalScore || (a.team === TEAM_A ? -1 : 1)
    );
    let currentRank = 1;
    return sorted.map((teamResult, index) => {
      if (index > 0 && teamResult.totalScore < sorted[index - 1]!.totalScore) {
        currentRank = index + 1;
      }
      const isWinner = finalScore.winningTeam === teamResult.team;
      return {
        rank: currentRank,
        teamResult,
        label: TEAM_LABELS[teamResult.team],
        memberNames: teamResult.playerIds
          .map((id) => resolvePlayerName(id, players))
          .join(" & "),
        isMyTeam: teamResult.playerIds.includes(myPlayerId),
        isWinner,
      };
    });
  }, [finalScore, players, myPlayerId]);

  const isTeamMode = rankedTeamEntries.length > 0;
  const objectiveBanner = finalScore
    ? formatObjectiveBanner(finalScore, isHiddenValley)
    : null;

  const isVictoryPointsMode =
    finalScore?.config.baseScoreMode === BASE_SCORE_VICTORY_POINTS;
  let headline = "Game Over";
  let subheadline: string | null = null;
  if (isTeamMode && finalScore) {
    if (concededByPlayerId != null && finalScore.winningTeam) {
      const concederName = resolvePlayerName(concededByPlayerId, players);
      headline = `${TEAM_LABELS[finalScore.winningTeam]} Wins!`;
      subheadline = `${concederName} conceded`;
    } else if (finalScore.isTied) {
      headline = "No Winner (Tie)";
      const topScore = rankedTeamEntries[0]?.teamResult.totalScore;
      const tiedLabels = rankedTeamEntries
        .filter((entry) => entry.teamResult.totalScore === topScore)
        .map((entry) => entry.label);
      if (tiedLabels.length > 0) {
        subheadline = isVictoryPointsMode
          ? `${tiedLabels.join(" & ")} tied on Victory Points`
          : `${tiedLabels.join(" & ")} tied for highest total score`;
      }
    } else if (finalScore.winningTeam) {
      const winnerEntry = rankedTeamEntries.find(
        (entry) => entry.teamResult.team === finalScore.winningTeam
      );
      headline = `${TEAM_LABELS[finalScore.winningTeam]} Wins!`;
      if (winnerEntry) {
        subheadline = winnerEntry.memberNames;
      }
    }
  } else if (isSoloFailure) {
    const soloName = resolvePlayerName(players[0]!.id, players);
    headline = `Defeat — ${soloName}`;
  } else if (concededByPlayerId != null && winningPlayerId) {
    const winnerName = resolvePlayerName(winningPlayerId, players);
    const concederName = resolvePlayerName(concededByPlayerId, players);
    headline = `${winnerName} Wins!`;
    subheadline = `${concederName} conceded`;
  } else if (finalScore?.isTied) {
    if (isVictoryPointsMode) {
      headline = "No Winner (Tie)";
      const tiedNames = rankedEntries
        .filter((entry) => entry.isWinner)
        .map((entry) => entry.playerName);
      if (tiedNames.length > 0) {
        subheadline = `${tiedNames.join(" & ")} tied on Victory Points`;
      }
    } else {
      headline = "Shared Victory (Tie)";
      const tiedNames = rankedEntries
        .filter((entry) => entry.isWinner)
        .map((entry) => entry.playerName);
      if (tiedNames.length > 0) {
        subheadline = `${tiedNames.join(" & ")} tied for highest total score`;
      }
    }
  } else if (winningPlayerId) {
    const winnerName = resolvePlayerName(winningPlayerId, players);
    headline = players.length === 1 ? `Victory — ${winnerName}` : `${winnerName} Wins!`;
    if (isPortalReturn && !finalScore) {
      subheadline = "Stood on the Portal when the final round ended";
    }
  } else if (!finalScore) {
    headline = "No Winner";
    if (isPortalReturn) {
      subheadline = players.every((p) => p.eliminated)
        ? "All heroes were eliminated when the Portal closed"
        : "No hero stood on the Portal when the final round ended";
    }
  }

  if (isMinimized) {
    return (
      <div
        className="game-over-minimized"
        data-testid="game-over-minimized-bar"
        role="region"
        aria-label="Final game summary"
      >
        <span className="game-over-minimized__headline">{headline}</span>
        <div className="game-over-minimized__actions">
          <button
            ref={showScoreboardBtnRef}
            type="button"
            className="game-over__btn game-over__btn--primary"
            data-testid="game-over-show-scoreboard"
            onClick={() => setIsMinimized(false)}
          >
            Show Scoreboard
          </button>
          {onReturnToMenu && (
            <button
              type="button"
              className="game-over__btn game-over__btn--ghost"
              data-testid="game-over-return-menu"
              onClick={onReturnToMenu}
            >
              Return to Main Menu
            </button>
          )}
        </div>
      </div>
    );
  }

  const hasAchievements = isTeamMode
    ? rankedTeamEntries.some((entry) => entry.teamResult.achievements != null)
    : rankedEntries.some((entry) => entry.score.achievements != null);
  const firstModuleResults = isTeamMode
    ? rankedTeamEntries[0]?.teamResult.moduleResults
    : rankedEntries[0]?.score.moduleResults;
  const moduleTypeCounts = new Map<ScoringModuleType, number>();
  const moduleSlots = (firstModuleResults ?? []).map((mod, slotIdx) => {
    const occurrenceIdx = moduleTypeCounts.get(mod.moduleType) ?? 0;
    moduleTypeCounts.set(mod.moduleType, occurrenceIdx + 1);
    return { slotIdx, moduleType: mod.moduleType, occurrenceIdx };
  });
  const hasModules = moduleSlots.length > 0;
  const showRelicPieces =
    !isTeamMode && players.some((player) => player.relicPieces !== undefined);
  const hideBaseColumn =
    isVictoryPointsMode &&
    moduleSlots.some((s) => s.moduleType === SCORING_MODULE_VICTORY_POINTS);
  const displayColumns = isTeamMode
    ? rankedTeamEntries.map((entry) => ({
        key: entry.teamResult.team,
        name: entry.label,
        achievements: entry.teamResult.achievements,
        moduleResults: entry.teamResult.moduleResults,
      }))
    : rankedEntries.map((entry) => ({
        key: entry.playerId,
        name: entry.playerName,
        achievements: entry.score.achievements,
        moduleResults: entry.score.moduleResults,
      }));

  const featuredPlayer =
    (winningPlayerId && !isTeamMode && !isSoloFailure
      ? players.find((p) => p.id === winningPlayerId)
      : null) ??
    players.find((p) => p.id === myPlayerId) ??
    players[0] ??
    null;

  const featuredScoreTotal = isTeamMode
    ? rankedTeamEntries[0]?.teamResult.totalScore ?? null
    : featuredPlayer
      ? (rankedEntries.find((entry) => entry.playerId === featuredPlayer.id)?.score.totalScore ??
          rankedEntries[0]?.score.totalScore ??
          null)
      : (rankedEntries[0]?.score.totalScore ?? null);

  const featuredScoreRecord = featuredPlayer
    ? rankedEntries.find((entry) => entry.playerId === featuredPlayer.id)?.score ?? null
    : null;
  const beatingScore = featuredScoreRecord?.achievements?.categoryScores.find(
    (entry) => entry.category === ACHIEVEMENT_GREATEST_BEATING,
  );
  const featuredWoundsCount =
    beatingScore && beatingScore.basePoints <= 0
      ? Math.round(Math.abs(beatingScore.basePoints) / 2)
      : (featuredPlayer?.hand.filter((card) => card === CARD_WOUND).length ?? 0);
  const featuredConqueredSites = featuredPlayer
    ? countConqueredSitesForPlayer(mapHexes, featuredPlayer.id)
    : 0;

  return (
    <div
      ref={dialogRef}
      className="game-over-overlay wt-scrim-in"
      data-testid="game-over-overlay"
      role="dialog"
      aria-modal="true"
      aria-labelledby="game-over-headline"
      tabIndex={-1}
      onKeyDown={handleDialogKeyDown}
    >
      <div className="game-over-card wt-modal-in">
        <header className="game-over-card__header">
          <img
            className="game-over-card__crest"
            src={UI_ART.victoryCrestEmblem}
            alt=""
            aria-hidden="true"
            data-testid="game-over-victory-crest"
          />
          {objectiveBanner && (
            <div
              className={`game-over-card__banner ${
                objectiveBanner.succeeded
                  ? "game-over-card__banner--success"
                  : "game-over-card__banner--incomplete"
              }`}
              data-testid="game-over-objective-banner"
            >
              {objectiveBanner.text}
            </div>
          )}
          <div className="game-over-card__hero-row">
            {featuredPlayer && (
              <div className="game-over-hero-medallion" data-testid="game-over-hero-portrait">
                <img src={getHeroTokenUrl(featuredPlayer.hero)} alt="" />
                <img
                  className="game-over-hero-medallion__bezel"
                  src={UI_ART.heroHexBezel}
                  alt=""
                  aria-hidden="true"
                />
              </div>
            )}
            <div className="game-over-card__title-block">
              <h1
                id="game-over-headline"
                className="game-over-card__headline"
                data-testid="game-over-headline"
              >
                {headline}
              </h1>
              {subheadline && <p className="game-over-card__subheadline">{subheadline}</p>}
            </div>
            {featuredScoreTotal !== null && (
              <div className="game-over-total-medallion" data-testid="game-over-total-medallion">
                <span className="game-over-total-medallion__label">
                  {isTeamMode ? "Winning Score" : "Total Score"}
                </span>
                <strong className="game-over-total-medallion__value">{featuredScoreTotal}</strong>
              </div>
            )}
          </div>
          {featuredPlayer && (
            <dl className="game-over-expedition-strip" data-testid="game-over-expedition-summary">
              <div className="game-over-expedition-strip__item">
                <dt>Level</dt>
                <dd>{featuredPlayer.level}</dd>
              </div>
              <div className="game-over-expedition-strip__item">
                <dt>Fame</dt>
                <dd>{featuredPlayer.fame}</dd>
              </div>
              <div className="game-over-expedition-strip__item">
                <dt>Units</dt>
                <dd>{featuredPlayer.units.length}</dd>
              </div>
              <div className="game-over-expedition-strip__item">
                <dt>Conquered Sites</dt>
                <dd>{featuredConqueredSites}</dd>
              </div>
              <div className="game-over-expedition-strip__item">
                <dt>Wounds</dt>
                <dd>{featuredWoundsCount}</dd>
              </div>
            </dl>
          )}
        </header>

        {rankedEntries.length > 0 ? (
          <div className="game-over-card__body">
            <section className="game-over-section" aria-label="Final Standings">
              <h2 className="game-over-section__title">Final Standings</h2>
              <table className="game-over-table" data-testid="game-over-standings-table">
                <thead>
                  <tr>
                    <th>Rank</th>
                    <th>{isTeamMode ? "Team" : "Hero"}</th>
                    {showRelicPieces && <th className="game-over-table__num">Relic Pieces</th>}
                    {!hideBaseColumn && (
                      <th className="game-over-table__num">
                        {isVictoryPointsMode ? "Victory Points" : "Base Fame"}
                      </th>
                    )}
                    {hasAchievements && <th className="game-over-table__num">Achievements</th>}
                    {hasModules && (
                      <th className="game-over-table__num">
                        {hideBaseColumn ? "Victory Points" : "Scenario Bonus"}
                      </th>
                    )}
                    <th className="game-over-table__num">Total</th>
                  </tr>
                </thead>
                <tbody>
                  {isTeamMode
                    ? rankedTeamEntries.map((entry) => {
                        const achievementTotal =
                          entry.teamResult.achievements?.totalAchievementPoints ?? 0;
                        const moduleTotal = entry.teamResult.moduleResults.reduce(
                          (sum, mod) => sum + mod.points,
                          0
                        );
                        const teamConceded =
                          concededByPlayerId != null &&
                          entry.teamResult.playerIds.includes(concededByPlayerId);
                        return (
                          <tr
                            key={entry.teamResult.team}
                            className={entry.isWinner ? "game-over-table__row--winner" : undefined}
                            data-testid={`game-over-team-standing-${entry.teamResult.team}`}
                          >
                            <td className="game-over-table__rank">#{entry.rank}</td>
                            <td className="game-over-table__hero">
                              <span>
                                {entry.label} ({entry.memberNames})
                              </span>
                              {entry.isMyTeam && (
                                <span className="game-over-badge game-over-badge--you">You</span>
                              )}
                              {entry.isWinner && (
                                <span className="game-over-badge game-over-badge--winner">
                                  Winner
                                </span>
                              )}
                              {teamConceded && (
                                <span className="game-over-badge game-over-badge--conceded">
                                  Conceded
                                </span>
                              )}
                            </td>
                            {!hideBaseColumn && (
                              <td className="game-over-table__num">{entry.teamResult.baseScore}</td>
                            )}
                            {hasAchievements && (
                              <td className="game-over-table__num">
                                {formatSignedPoints(achievementTotal)}
                              </td>
                            )}
                            {hasModules && (
                              <td className="game-over-table__num">
                                {formatSignedPoints(moduleTotal)}
                              </td>
                            )}
                            <td className="game-over-table__num game-over-table__total">
                              {entry.teamResult.totalScore}
                            </td>
                          </tr>
                        );
                      })
                    : rankedEntries.map((entry) => {
                    const achievementTotal =
                      entry.score.achievements?.totalAchievementPoints ?? 0;
                    const moduleTotal = entry.score.moduleResults.reduce(
                      (sum, mod) => sum + mod.points,
                      0
                    );
                    return (
                      <tr
                        key={entry.playerId}
                        className={entry.isWinner ? "game-over-table__row--winner" : undefined}
                        data-testid={`game-over-standing-${entry.playerId}`}
                      >
                        <td className="game-over-table__rank">#{entry.rank}</td>
                        <td className="game-over-table__hero">
                          <span>{entry.playerName}</span>
                          {entry.isMe && <span className="game-over-badge game-over-badge--you">You</span>}
                          {entry.isWinner && (
                            <span className="game-over-badge game-over-badge--winner">
                              {finalScore?.isTied && concededByPlayerId == null ? "Tied" : "Winner"}
                            </span>
                          )}
                          {concededByPlayerId === entry.playerId && (
                            <span className="game-over-badge game-over-badge--conceded">
                              Conceded
                            </span>
                          )}
                        </td>
                        {showRelicPieces && (
                          <td className="game-over-table__num">
                            {players.find((player) => player.id === entry.playerId)?.relicPieces ?? "—"}
                          </td>
                        )}
                        {!hideBaseColumn && (
                          <td className="game-over-table__num">{entry.score.baseScore}</td>
                        )}
                        {hasAchievements && (
                          <td className="game-over-table__num">
                            {formatSignedPoints(achievementTotal)}
                          </td>
                        )}
                        {hasModules && (
                          <td className="game-over-table__num">
                            {formatSignedPoints(moduleTotal)}
                          </td>
                        )}
                        <td className="game-over-table__num game-over-table__total">
                          {entry.score.totalScore}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </section>

            {hasAchievements && (
              <section className="game-over-section" aria-label="Achievements Breakdown">
                <h2 className="game-over-section__title">
                  {finalScore?.config.achievements.mode === ACHIEVEMENT_MODE_COOP_LOWEST_ONLY
                    ? "Achievements (Balanced Development)"
                    : "Achievements"}
                </h2>
                <table className="game-over-table" data-testid="game-over-achievements-table">
                  <thead>
                    <tr>
                      <th>Category</th>
                      {displayColumns.map((col) => (
                        <th key={col.key} className="game-over-table__num">
                          {col.name}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {ALL_ACHIEVEMENT_CATEGORIES.map((category) => {
                      const overrideTitle = displayColumns
                        .map(
                          (col) =>
                            col.achievements?.categoryScores.find((c) => c.category === category)
                              ?.titleName
                        )
                        .find((name): name is string => Boolean(name));
                      return (
                      <tr key={category}>
                        <td>
                          <span className="game-over-achievement-name">
                            {overrideTitle ?? ACHIEVEMENT_LABELS[category]}
                          </span>
                          <span className="game-over-achievement-subtitle">
                            {ACHIEVEMENT_SUBTITLES[category]}
                          </span>
                        </td>
                        {displayColumns.map((col) => {
                          const catScore = col.achievements?.categoryScores.find(
                            (c) => c.category === category
                          );
                          if (!catScore) {
                            return (
                              <td key={col.key} className="game-over-table__num">
                                —
                              </td>
                            );
                          }
                          return (
                            <td key={col.key} className="game-over-table__num">
                              <span className="game-over-achievement-cell">
                                <span>{catScore.totalPoints}</span>
                                {catScore.hasTitle && (
                                  <span
                                    className={`game-over-badge ${
                                      catScore.titleBonus < 0
                                        ? "game-over-badge--penalty"
                                        : "game-over-badge--title"
                                    }`}
                                  >
                                    {catScore.isTied ? "Tied" : "Title"}{" "}
                                    {formatSignedPoints(catScore.titleBonus)}
                                  </span>
                                )}
                              </span>
                            </td>
                          );
                        })}
                      </tr>
                      );
                    })}
                  </tbody>
                  <tfoot>
                    <tr className="game-over-table__footer">
                      <td>Total Achievements</td>
                      {displayColumns.map((col) => (
                        <td key={col.key} className="game-over-table__num">
                          {formatSignedPoints(col.achievements?.totalAchievementPoints ?? 0)}
                        </td>
                      ))}
                    </tr>
                  </tfoot>
                </table>
              </section>
            )}

            {hasModules && (
              <section className="game-over-section" aria-label="Scenario Modules Breakdown">
                <h2 className="game-over-section__title">Scenario Scoring</h2>
                <div className="game-over-modules" data-testid="game-over-modules">
                  {moduleSlots.map(({ slotIdx, moduleType, occurrenceIdx }) => {
                    const isRepeated = (moduleTypeCounts.get(moduleType) ?? 0) > 1;
                    const cfgMod = finalScore?.config.modules.filter((m) => m.type === moduleType)[
                      occurrenceIdx
                    ];
                    const title =
                      cfgMod?.type === SCORING_MODULE_FACTION
                        ? cfgMod.titleName
                        : (MODULE_LABELS[moduleType] ?? moduleType);
                    const testId = isRepeated
                      ? `game-over-module-${moduleType}-${slotIdx}`
                      : `game-over-module-${moduleType}`;
                    return (
                      <div
                        key={`${moduleType}-${slotIdx}`}
                        className="game-over-module"
                        data-testid={testId}
                      >
                        <h3 className="game-over-module__title">{title}</h3>
                        <div className="game-over-module__players">
                          {displayColumns.map((col) => {
                            const mod = col.moduleResults[slotIdx];
                            if (!mod || mod.moduleType !== moduleType) return null;
                            return (
                              <div
                                key={col.key}
                                className="game-over-module__player"
                                data-testid={`${testId}-${col.key}`}
                              >
                                <div className="game-over-module__player-header">
                                  <span className="game-over-module__player-name">
                                    {col.name}
                                    {mod.title && (
                                      <span className="game-over-badge game-over-badge--title">
                                        {mod.title.name}
                                        {mod.title.isTied ? " (Tied)" : ""}{" "}
                                        {formatSignedPoints(mod.title.bonus)}
                                      </span>
                                    )}
                                  </span>
                                  <span className="game-over-module__player-points">
                                    {formatSignedPoints(mod.points)}
                                  </span>
                                </div>
                                {mod.breakdown.length > 0 && (
                                  <ul className="game-over-module__breakdown">
                                    {mod.breakdown.map((item, idx) => (
                                      <li key={`${item.description}-${idx}`}>
                                        <span>
                                          {item.description}
                                          {item.quantity !== undefined && item.quantity > 0
                                            ? ` (×${item.quantity})`
                                            : ""}
                                        </span>
                                        <span className="game-over-table__num">
                                          {formatSignedPoints(item.points)}
                                        </span>
                                      </li>
                                    ))}
                                  </ul>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </section>
            )}
          </div>
        ) : (
          <p className="game-over-card__empty">
            {isPortalReturn
              ? "Victory in One to Return is decided solely by standing on the Portal — no score is recorded."
              : "Final scores are unavailable for this session."}
          </p>
        )}

        <footer className="game-over-card__footer">
          <button
            type="button"
            className="game-over__btn game-over__btn--secondary"
            data-testid="game-over-inspect-board"
            onClick={() => setIsMinimized(true)}
          >
            Inspect Final Board
          </button>
          {onReturnToMenu && (
            <button
              type="button"
              className="game-over__btn game-over__btn--primary"
              data-testid="game-over-return-menu"
              onClick={onReturnToMenu}
            >
              Return to Main Menu
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}
