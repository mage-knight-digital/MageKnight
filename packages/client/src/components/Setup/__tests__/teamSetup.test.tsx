import { describe, expect, test } from "bun:test";
import {
  SCENARIO_FULL_CONQUEST_4P_TEAMS,
  SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES,
  TEAM_A,
  TEAM_B,
  isTeamScenario,
} from "@mage-knight/shared";
import {
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";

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
});
