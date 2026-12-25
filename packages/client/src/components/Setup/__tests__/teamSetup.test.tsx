import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SCENARIO_FULL_CONQUEST_4P,
  SCENARIO_FULL_CONQUEST_4P_TEAMS,
  SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES,
  TEAM_A,
  TEAM_B,
  isTeamScenario,
} from "@mage-knight/shared";
import type { ClientPlayer, LobbyState } from "../../../rust";
import { PlayerEntry } from "../../PlayerList/PlayerEntry";
import { LobbyScreen } from "../LobbyScreen";
import { MusterStep } from "../MusterStep";
import {
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";
import { onlineSeatRows } from "../seats";

describe("Team Game setup helpers", () => {
  test("resolves launch configs for both 2v2 Full Conquest variants", () => {
    expect(isTeamScenario(SCENARIO_FULL_CONQUEST_4P_TEAMS)).toBe(true);
    expect(isTeamScenario(SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES)).toBe(true);
    expect(getSetupScenarioLaunchConfig("full_conquest_teams", 4)?.scenarioId).toBe(
      SCENARIO_FULL_CONQUEST_4P_TEAMS
    );
    expect(getSetupScenarioLaunchConfig("full_conquest_teams_2cities", 4)?.scenarioId).toBe(
      SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES
    );
  });

  test("validates balanced 2v2 teams and defaults when omitted", () => {
    const heroes = ["arythea", "tovak", "goldyx", "norowas"] as const;
    const launch = { scenarioId: SCENARIO_FULL_CONQUEST_4P_TEAMS };

    const defaultCfg = createGameConfigForSetup(4, heroes, launch);
    expect(defaultCfg?.seats.map((s) => s.team)).toEqual([TEAM_A, TEAM_B, TEAM_A, TEAM_B]);

    const customCfg = createGameConfigForSetup(
      4,
      heroes,
      launch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      [TEAM_A, TEAM_A, TEAM_B, TEAM_B]
    );
    expect(customCfg?.seats.map((s) => s.team)).toEqual([TEAM_A, TEAM_A, TEAM_B, TEAM_B]);

    const unbalanced = createGameConfigForSetup(
      4,
      heroes,
      launch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      [TEAM_A, TEAM_A, TEAM_A, TEAM_B]
    );
    expect(unbalanced).toBeNull();
  });

  test("onlineSeatRows includes team labels and confirmation state", () => {
    const rows = onlineSeatRows(
      [
        { playerId: "player_0", heroId: "arythea", team: TEAM_A, teamConfirmed: true },
        { playerId: "player_1", heroId: "tovak", team: TEAM_B, teamConfirmed: false },
        { playerId: null, heroId: null, team: TEAM_A, teamConfirmed: false },
        { playerId: "player_3", heroId: null },
      ],
      0
    );
    expect(rows[0]?.note).toBe("Arythea · Team A (confirmed)");
    expect(rows[0]?.team).toBe(TEAM_A);
    expect(rows[1]?.note).toBe("Tovak · Team B");
    expect(rows[1]?.team).toBe(TEAM_B);
    expect(rows[2]?.note).toBe("Open seat · Team A");
    expect(rows[3]?.note).toBe("Choosing a hero");
    expect(rows[3]?.team).toBeUndefined();
  });

  test("PlayerEntry renders team badge only when player has a team", () => {
    const basePlayer = {
      id: "player_0",
      hero: "arythea",
      level: 2,
      fame: 12,
      armor: 3,
      movePoints: 0,
      influencePoints: 0,
      roundOrderTokenFlipped: false,
      eliminated: false,
    } as unknown as ClientPlayer;

    const withTeam = renderToStaticMarkup(
      <PlayerEntry player={{ ...basePlayer, team: TEAM_A }} isActive={false} isLocalPlayer />
    );
    expect(withTeam).toContain("player-entry__team--team_a");
    expect(withTeam).toContain("Team A");

    const withoutTeam = renderToStaticMarkup(
      <PlayerEntry player={basePlayer} isActive={false} isLocalPlayer />
    );
    expect(withoutTeam).not.toContain("player-entry__team");
  });

  test("MusterStep enforces balanced local 2v2 teams and exposes randomize controls", () => {
    const commonProps = {
      availableHeroes: ["arythea", "tovak", "goldyx", "norowas"] as const,
      seats: ["arythea", "tovak", "goldyx", "norowas"] as const,
      activeSeatIndex: 0,
      allSelected: true,
      onSelectSeat: () => {},
      onAssignHero: () => {},
      onClearSeat: () => {},
      onNext: () => {},
    };

    const unbalancedHtml = renderToStaticMarkup(
      <MusterStep
        {...commonProps}
        teams={[TEAM_A, TEAM_A, TEAM_A, TEAM_B]}
        teamsBalanced={false}
        onSelectTeam={() => {}}
        onRandomizeTeams={() => {}}
      />
    );
    expect(unbalancedHtml).toContain("Randomize teams");
    expect(unbalancedHtml).toContain("Assign 2 players to Team A and 2 players to Team B.");
    expect(unbalancedHtml).toContain('disabled=""');

    const balancedHtml = renderToStaticMarkup(
      <MusterStep
        {...commonProps}
        teams={[TEAM_A, TEAM_B, TEAM_A, TEAM_B]}
        teamsBalanced
        onSelectTeam={() => {}}
        onRandomizeTeams={() => {}}
      />
    );
    expect(balancedHtml).toContain("Randomize teams");
    expect(balancedHtml).not.toContain("Assign 2 players to Team A and 2 players to Team B.");

    const onlineCreatorHtml = renderToStaticMarkup(
      <MusterStep
        {...commonProps}
        onlineRoomSize={4}
        randomizeTeams
        onToggleRandomizeTeams={() => {}}
      />
    );
    expect(onlineCreatorHtml).toContain("Randomize teams on lobby creation");
    expect(onlineCreatorHtml).not.toContain("Assign 2 players to Team A");
  });

  test("LobbyScreen handles team confirmation, waiting states, imbalance, and non-team rooms", () => {
    const mkLobby = (slots: LobbyState["slots"], scenarioId: string = SCENARIO_FULL_CONQUEST_4P_TEAMS): LobbyState => ({
      gameId: "TEAM01",
      scenarioId,
      playerCount: 4,
      status: "lobby",
      slots,
    });

    const unconfirmedHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={mkLobby([
          { playerId: "player_0", heroId: "arythea", team: TEAM_A, teamConfirmed: false, ready: false },
          { playerId: "player_1", heroId: "tovak", team: TEAM_B, teamConfirmed: false, ready: false },
          { playerId: "player_2", heroId: "goldyx", team: TEAM_A, teamConfirmed: false, ready: false },
          { playerId: "player_3", heroId: "norowas", team: TEAM_B, teamConfirmed: false, ready: false },
        ])}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onSelectTeam={() => {}}
        onLeave={() => {}}
      />
    );
    expect(unconfirmedHtml).toContain("Confirm your team");
    expect(unconfirmedHtml).toContain("Confirm Team A");
    expect(unconfirmedHtml).toContain("Team A");
    expect(unconfirmedHtml).toContain("Team B");

    const waitingConfirmHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={mkLobby([
          { playerId: "player_0", heroId: "arythea", team: TEAM_A, teamConfirmed: true, ready: true },
          { playerId: "player_1", heroId: "tovak", team: TEAM_B, teamConfirmed: true, ready: true },
          { playerId: "player_2", heroId: "goldyx", team: TEAM_A, teamConfirmed: false, ready: false },
          { playerId: "player_3", heroId: "norowas", team: TEAM_B, teamConfirmed: false, ready: false },
        ])}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onSelectTeam={() => {}}
        onLeave={() => {}}
      />
    );
    expect(waitingConfirmHtml).toContain("Waiting for two players to confirm teams");
    expect(waitingConfirmHtml).toContain("Confirmed");

    const imbalancedHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={mkLobby([
          { playerId: "player_0", heroId: "arythea", team: TEAM_A, teamConfirmed: true, ready: true },
          { playerId: "player_1", heroId: "tovak", team: TEAM_A, teamConfirmed: true, ready: true },
          { playerId: "player_2", heroId: "goldyx", team: TEAM_A, teamConfirmed: true, ready: true },
          { playerId: "player_3", heroId: "norowas", team: TEAM_B, teamConfirmed: true, ready: true },
        ])}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onSelectTeam={() => {}}
        onLeave={() => {}}
      />
    );
    expect(imbalancedHtml).toContain("Waiting for balanced teams (2 vs 2)");

    const nonTeamHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={mkLobby(
          [
            { playerId: "player_0", heroId: "arythea", ready: true },
            { playerId: "player_1", heroId: "tovak", ready: true },
            { playerId: "player_2", heroId: null, ready: false },
            { playerId: "player_3", heroId: null, ready: false },
          ],
          SCENARIO_FULL_CONQUEST_4P
        )}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onSelectTeam={() => {}}
        onLeave={() => {}}
      />
    );
    expect(nonTeamHtml).not.toContain("Your team");
    expect(nonTeamHtml).not.toContain("Confirm Team");
  });
});
