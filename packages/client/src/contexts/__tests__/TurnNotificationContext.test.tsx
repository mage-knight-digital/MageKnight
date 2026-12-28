import { describe, expect, it } from "bun:test";
import {
  HERO_NOROWAS,
  HERO_TOVAK,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
} from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
} from "../../../__tests__/helpers/clientStateFixtures";
import {
  RUST_EVENT_ROUND_ENDED,
  RUST_EVENT_TURN_STARTED,
} from "../../rust/types";
import {
  deriveFinalTurnNotification,
  deriveTurnNotification,
  NOTIFICATION_FINAL_TURN,
  NOTIFICATION_ROUND_END,
} from "../TurnNotificationContext";

describe("Wave 3 Rank #1: TurnNotificationContext round transitions & final-turn alert", () => {
  it("prioritizes RoundEnded over TurnStarted and emits a 2-line Night transition beat", () => {
    const state = createMinimalState({
      round: 2,
      timeOfDay: TIME_OF_DAY_NIGHT,
      players: [createMinimalPlayer({ id: "player_0", hero: HERO_TOVAK })],
    });

    const notification = deriveTurnNotification(
      [
        { type: RUST_EVENT_TURN_STARTED, player_id: "player_0", round: 2 },
        { type: RUST_EVENT_ROUND_ENDED, round: 1 },
      ],
      state,
      "player_0",
    );

    expect(notification?.type).toBe(NOTIFICATION_ROUND_END);
    expect(notification?.message).toBe("Night falls: Round 2 of 6");
    expect(notification?.detail).toContain("Forest costs 5, Desert costs 3");
    expect(notification?.detail).toContain("Black mana is active");
  });

  it("emits a 2-line Day breaks transition beat when transitioning from Night to Day", () => {
    const state = createMinimalState({
      round: 3,
      timeOfDay: TIME_OF_DAY_DAY,
    });

    const notification = deriveTurnNotification(
      [{ type: RUST_EVENT_ROUND_ENDED, round: 2 }],
      state,
      "player_0",
    );

    expect(notification?.type).toBe(NOTIFICATION_ROUND_END);
    expect(notification?.message).toBe("Day breaks: Round 3 of 6");
    expect(notification?.detail).toContain("Forest costs 3, Desert costs 5");
    expect(notification?.detail).toContain("Gold mana is wild");
  });

  it("preserves compact 'Round N ended' when state has not advanced to a new round or game ended", () => {
    const endedGameState = createMinimalState({
      round: 6,
      gameEnded: true,
      timeOfDay: TIME_OF_DAY_NIGHT,
    });
    const notification = deriveTurnNotification(
      [{ type: RUST_EVENT_ROUND_ENDED, round: 6 }],
      endedGameState,
      "player_0",
    );
    expect(notification?.message).toBe("Round 6 ended");
    expect(notification?.detail).toBeUndefined();
  });

  it("derives a one-shot final-turn notification when Dummy Player empties its deck", () => {
    const state = createMinimalState({
      endOfRoundAnnouncedBy: "__dummy__",
      dummyPlayer: {
        hero: HERO_NOROWAS,
        deckCount: 0,
        discardCount: 16,
        tacticId: null,
      },
    });

    const first = deriveFinalTurnNotification(null, state, "player_0");
    expect(first?.type).toBe(NOTIFICATION_FINAL_TURN);
    expect(first?.message).toBe("Final turn of the round");
    expect(first?.detail).toContain("Dummy Norowas ran out of cards");

    // No duplicate toast when already announced
    const repeated = deriveFinalTurnNotification("__dummy__", state, "player_0");
    expect(repeated).toBeNull();
  });
});
