import { describe, expect, it } from "bun:test";
import {
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_STANDARD,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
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
});
