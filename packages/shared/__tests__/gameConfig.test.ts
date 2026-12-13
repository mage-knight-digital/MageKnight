import { describe, expect, it } from "bun:test";
import {
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_STANDARD,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  expandCustomDayNightPattern,
  formatDayNightSequenceSummary,
  formatTimeOfDay,
  getNonStandardDayNightSequence,
} from "../src/index.js";

describe("day/night sequence helpers", () => {
  it("formats time of day and human-readable summaries for each mode", () => {
    expect(formatTimeOfDay(TIME_OF_DAY_DAY)).toBe("Day");
    expect(formatTimeOfDay(TIME_OF_DAY_NIGHT)).toBe("Night");

    expect(getNonStandardDayNightSequence()).toBeUndefined();
    expect(getNonStandardDayNightSequence({ mode: DAY_NIGHT_MODE_STANDARD })).toBeUndefined();
    expect(getNonStandardDayNightSequence({ mode: DAY_NIGHT_MODE_ALL_NIGHT })).toEqual({
      mode: DAY_NIGHT_MODE_ALL_NIGHT,
    });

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
    expect(
      formatDayNightSequenceSummary({
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [],
      })
    ).toBe("Custom");
  });

  it("expands repeating custom patterns and falls back to Day on empty patterns", () => {
    expect(
      expandCustomDayNightPattern([TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT], 6)
    ).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(expandCustomDayNightPattern([], 3)).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
    ]);
    expect(expandCustomDayNightPattern([TIME_OF_DAY_NIGHT], 0)).toEqual([]);
    expect(expandCustomDayNightPattern([TIME_OF_DAY_NIGHT], -2)).toEqual([]);
  });
});
