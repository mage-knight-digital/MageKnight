import { describe, expect, test } from "bun:test";
import {
  ERR_TEAMS_NOT_SUPPORTED,
  ERR_TEAM_NOT_BALANCED,
  formatOnlineError,
} from "../onlineRoomApi";

describe("formatOnlineError team errors", () => {
  test("maps ERR_TEAMS_NOT_SUPPORTED to a user-friendly message", () => {
    expect(formatOnlineError(ERR_TEAMS_NOT_SUPPORTED)).toBe(
      "Team selection is only available for team scenarios."
    );
  });

  test("maps ERR_TEAM_NOT_BALANCED to default message or custom server fallback", () => {
    expect(formatOnlineError(ERR_TEAM_NOT_BALANCED)).toBe(
      "Teams must have 2 players on Team A and 2 players on Team B."
    );
    expect(formatOnlineError(ERR_TEAM_NOT_BALANCED, "   ")).toBe(
      "Teams must have 2 players on Team A and 2 players on Team B."
    );
    expect(formatOnlineError(ERR_TEAM_NOT_BALANCED, "Custom team balance error.")).toBe(
      "Custom team balance error."
    );
  });

  test("falls back cleanly for unknown error codes", () => {
    expect(formatOnlineError("unknown_code", "Server detail")).toBe("Server detail");
    expect(formatOnlineError(undefined)).toBe(
      "Something went wrong communicating with the game server."
    );
  });
});
