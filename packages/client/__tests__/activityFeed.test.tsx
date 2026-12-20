import { describe, expect, it } from "bun:test";
import { act } from "react";
import { HERO_KRANG } from "@mage-knight/shared";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import { GameContext } from "../src/contexts/GameContext";
import { createMinimalPlayer, createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const TOGGLE_SELECTOR = "button.activity-feed__toggle";

describe("ActivityFeed", () => {
  it("starts collapsed with Chronicle aria-label when empty, and toggles via click and L key", () => {
    const state = createMinimalState({
      players: [createMinimalPlayer({ id: "player_0", hero: HERO_KRANG })],
    });
    const mounted = mountInDom(
      <GameContext.Provider value={createMockGameContext(state, [], () => {}, { events: [] })}>
        <ActivityFeed />
      </GameContext.Provider>
    );

    try {
      const toggle = mounted.query(TOGGLE_SELECTOR) as HTMLButtonElement | null;
      expect(toggle).not.toBeNull();
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");
      expect(toggle?.getAttribute("aria-label")).toBe("Chronicle");
      expect(toggle?.textContent).toBe("Chronicle");

      act(() => {
        toggle?.click();
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");

      act(() => {
        toggle?.click();
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");

      act(() => {
        mounted.happyWindow.dispatchEvent(new mounted.happyWindow.KeyboardEvent("keydown", { key: "l", bubbles: true }));
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");

      act(() => {
        mounted.happyWindow.dispatchEvent(new mounted.happyWindow.KeyboardEvent("keydown", { key: "l", bubbles: true }));
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");
    } finally {
      mounted.unmount();
    }
  });

  it("includes the latest narrated event in the toggle aria-label when populated", () => {
    const state = createMinimalState({
      players: [createMinimalPlayer({ id: "player_0", hero: HERO_KRANG })],
    });
    const events = [
      { type: "gameStarted", player_count: 1, scenario: "first_reconnaissance" },
      { type: "turnStarted", player_id: "player_0", round: 1, time_of_day: "day" },
    ];
    const mounted = mountInDom(
      <GameContext.Provider value={createMockGameContext(state, [], () => {}, { events })}>
        <ActivityFeed />
      </GameContext.Provider>
    );

    try {
      const toggle = mounted.query(TOGGLE_SELECTOR) as HTMLButtonElement | null;
      expect(toggle).not.toBeNull();
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");
      expect(toggle?.getAttribute("aria-label")).toBe("Chronicle: Round 1, Day: Krang's turn");
      expect(toggle?.textContent).toBe("Round 1, Day: Krang's turn");
    } finally {
      mounted.unmount();
    }
  });
});
