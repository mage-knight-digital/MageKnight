import { describe, expect, it } from "bun:test";
import {
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_STANDARD,
  MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  formatDayNightSequenceSummary,
  resolveDayNightSequenceForRounds,
} from "../src/index.js";

describe("day/night sequence helpers", () => {
  it("resolves standard, all-day, all-night, and cyclic custom sequences across rounds", () => {
    expect(MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN).toBe(16);

    expect(resolveDayNightSequenceForRounds(4)).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(
      resolveDayNightSequenceForRounds(4, { mode: DAY_NIGHT_MODE_STANDARD })
    ).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(
      resolveDayNightSequenceForRounds(4, { mode: DAY_NIGHT_MODE_ALL_DAY })
    ).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
    ]);
    expect(
      resolveDayNightSequenceForRounds(4, { mode: DAY_NIGHT_MODE_ALL_NIGHT })
    ).toEqual([
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(
      resolveDayNightSequenceForRounds(6, {
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
      })
    ).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(resolveDayNightSequenceForRounds(0)).toEqual([]);
    expect(
      resolveDayNightSequenceForRounds(2, {
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [],
      })
    ).toEqual([TIME_OF_DAY_DAY, TIME_OF_DAY_DAY]);
  });

  it("formats human-readable summaries for each mode", () => {
    expect(formatDayNightSequenceSummary()).toBe("Standard (Day / Night)");
    expect(formatDayNightSequenceSummary({ mode: DAY_NIGHT_MODE_STANDARD })).toBe(
      "Standard (Day / Night)"
    );
    expect(formatDayNightSequenceSummary({ mode: DAY_NIGHT_MODE_ALL_DAY })).toBe(
      "All Day"
    );
    expect(formatDayNightSequenceSummary({ mode: DAY_NIGHT_MODE_ALL_NIGHT })).toBe(
      "All Night"
    );
    expect(
      formatDayNightSequenceSummary({
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
      })
    ).toBe("Custom (Day, Day, Night)");
  });
});
