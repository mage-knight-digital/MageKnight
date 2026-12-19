import { describe, expect, it } from "bun:test";
import {
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
} from "@mage-knight/shared";
import { RoundBoard } from "../src/components/RoundBoard";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

function mountRoundBoard(overrides: Parameters<typeof createMinimalState>[0]) {
  const state = createMinimalState(overrides);
  const ctx = createMockGameContext(state, []);
  return mountInDom(
    <AnimationDispatcherProvider>
      <GameIntroProvider initialComplete>
        <GameContext.Provider value={ctx}>
          <RoundBoard />
        </GameContext.Provider>
      </GameIntroProvider>
    </AnimationDispatcherProvider>
  );
}

describe("RoundBoard day/night sequence track", () => {
  it("renders engine-projected standard roundSchedule pips with past and current markers", () => {
    const dom = mountRoundBoard({
      round: 2,
      totalRounds: 4,
      timeOfDay: TIME_OF_DAY_NIGHT,
      roundSchedule: [
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
      ],
    });
    try {
      const sequence = dom.query(".round-board__sequence");
      expect(sequence).not.toBeNull();
      expect(sequence?.getAttribute("title")).toBe("Day / Night: Standard (Day / Night)");

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☀", "☾", "☀", "☾"]);
      expect(pips[0]?.classList.contains("is-past")).toBe(true);
      expect(pips[0]?.getAttribute("aria-current")).toBeNull();
      expect(pips[1]?.classList.contains("is-current")).toBe(true);
      expect(pips[1]?.getAttribute("aria-current")).toBe("step");
      expect(pips[2]?.classList.contains("is-past")).toBe(false);
      expect(pips[2]?.classList.contains("is-current")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("renders engine-projected custom roundSchedule pips and surfaces summary in tooltip", () => {
    const dom = mountRoundBoard({
      round: 3,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_NIGHT,
      dayNightSequence: {
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
      },
      roundSchedule: [
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
      ],
    });
    try {
      const sequence = dom.query(".round-board__sequence");
      expect(sequence?.getAttribute("title")).toBe("Day / Night: Custom (Day, Day, Night)");

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☀", "☀", "☾", "☀", "☀", "☾"]);
      expect(pips[0]?.classList.contains("is-past")).toBe(true);
      expect(pips[1]?.classList.contains("is-past")).toBe(true);
      expect(pips[2]?.classList.contains("is-current")).toBe(true);
      expect(pips[2]?.getAttribute("aria-current")).toBe("step");
      expect(pips[3]?.classList.contains("is-past")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("renders engine-projected Night Arrival roundSchedule highlighting Round 1 Night followed by Day", () => {
    const dom = mountRoundBoard({
      round: 1,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_NIGHT,
      dayNightSequence: {
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: true,
      },
      roundSchedule: [
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
      ],
    });
    try {
      const sequence = dom.query(".round-board__sequence");
      expect(sequence?.getAttribute("title")).toBe(
        "Day / Night: Night Arrival (reroll Gold/Black)"
      );

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☾", "☀", "☾", "☀", "☾", "☀"]);
      expect(pips[0]?.classList.contains("is-night")).toBe(true);
      expect(pips[0]?.classList.contains("is-current")).toBe(true);
      expect(pips[0]?.getAttribute("aria-current")).toBe("step");
      expect(pips[1]?.classList.contains("is-day")).toBe(true);
      expect(pips[1]?.classList.contains("is-current")).toBe(false);
      expect(pips[1]?.classList.contains("is-past")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("omits the sequence track when roundSchedule is absent", () => {
    const dom = mountRoundBoard({
      round: 1,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_DAY,
    });
    try {
      expect(dom.query(".round-board__sequence")).toBeNull();
      expect(dom.query(".round-board__darkness-badge")).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("renders Day pips and uncertain '?' pips for Darkness is Coming before nightfall", () => {
    const dom = mountRoundBoard({
      round: 2,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_DAY,
      dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
      darknessFallen: false,
    });
    try {
      expect(dom.query(".round-board__darkness-badge")).toBeNull();
      const sequence = dom.query(".round-board__sequence");
      expect(sequence).not.toBeNull();
      expect(sequence?.getAttribute("title")).toBe("Day / Night: Darkness is Coming");

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☀", "☀", "?", "?", "?", "?"]);
      expect(pips[0]?.classList.contains("is-day")).toBe(true);
      expect(pips[0]?.classList.contains("is-past")).toBe(true);
      expect(pips[1]?.classList.contains("is-day")).toBe(true);
      expect(pips[1]?.classList.contains("is-current")).toBe(true);
      expect(pips[1]?.getAttribute("aria-current")).toBe("step");
      for (const pip of pips.slice(2)) {
        expect(pip.classList.contains("is-uncertain")).toBe(true);
        expect(pip.getAttribute("title")).toBe(
          "Undetermined — rolls 2 mana dice at end of each Day round"
        );
      }
    } finally {
      dom.unmount();
    }
  });

  it("replaces uncertain pips with an Eternal Night badge once Darkness has fallen", () => {
    const dom = mountRoundBoard({
      round: 3,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_NIGHT,
      dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
      darknessFallen: true,
    });
    try {
      expect(dom.query(".round-board__sequence")).toBeNull();
      const badge = dom.query(".round-board__darkness-badge");
      expect(badge).not.toBeNull();
      expect(badge?.textContent).toContain("Eternal Night");
      expect(badge?.getAttribute("title")).toBe(
        "Darkness has fallen — Night until the end of the game"
      );
    } finally {
      dom.unmount();
    }
  });
});
