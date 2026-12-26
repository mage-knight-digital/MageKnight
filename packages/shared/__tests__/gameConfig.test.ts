import { describe, expect, it } from "bun:test";
import {
  DAY_NIGHT_MODE_ALL_DAY,
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  DAY_NIGHT_MODE_STANDARD,
  DEFAULT_CUSTOM_DAY_NIGHT_PATTERN,
  DEFAULT_FRIENDLY_VARIANTS,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  VARIANT_LABEL_FRIENDLY_MANA,
  VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
  VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
  VARIANT_LABEL_NO_PVP_COMBAT,
  expandDayNightSequencePreview,
  formatDayNightSequenceSummary,
  formatFriendlyVariantLabels,
  formatScenarioRounds,
  formatTimeOfDay,
  formatTimeOfDayGlyph,
  getNonStandardDayNightSequence,
  hasAnyFriendlyVariant,
  supportsDayNightSequence,
} from "../src/index.js";

describe("day/night sequence helpers", () => {
  it("formats time of day and human-readable summaries for each mode", () => {
    expect(formatTimeOfDay(TIME_OF_DAY_DAY)).toBe("Day");
    expect(formatTimeOfDay(TIME_OF_DAY_NIGHT)).toBe("Night");
    expect(formatTimeOfDayGlyph(TIME_OF_DAY_DAY)).toBe("☀");
    expect(formatTimeOfDayGlyph(TIME_OF_DAY_NIGHT)).toBe("☾");
    expect(formatScenarioRounds(1)).toBe("1 round");
    expect(formatScenarioRounds(6)).toBe("6 rounds");
    expect(formatScenarioRounds("Open drill")).toBe("Open drill");
    expect(DEFAULT_CUSTOM_DAY_NIGHT_PATTERN).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(supportsDayNightSequence({})).toBe(true);
    expect(supportsDayNightSequence({ serverScenario: undefined })).toBe(true);
    expect(supportsDayNightSequence({ serverScenario: "exploration" })).toBe(false);

    expect(getNonStandardDayNightSequence()).toBeUndefined();
    expect(getNonStandardDayNightSequence({ mode: DAY_NIGHT_MODE_STANDARD })).toBeUndefined();
    expect(getNonStandardDayNightSequence({ mode: DAY_NIGHT_MODE_ALL_NIGHT })).toEqual({
      mode: DAY_NIGHT_MODE_ALL_NIGHT,
    });
    expect(
      getNonStandardDayNightSequence({
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: true,
      })
    ).toEqual({
      mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
      rerollInitialMana: true,
    });
    expect(
      getNonStandardDayNightSequence({
        mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
      })
    ).toEqual({
      mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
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
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: true,
      })
    ).toBe("Night Arrival (reroll Gold/Black)");
    expect(
      formatDayNightSequenceSummary({
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: false,
      })
    ).toBe("Night Arrival (standard mana)");
    expect(
      formatDayNightSequenceSummary({
        mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING,
      })
    ).toBe("Darkness is Coming");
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

  it("expands Setup UI previews for Night Arrival and Custom modes with edge-case fallbacks", () => {
    expect(
      expandDayNightSequencePreview(
        {
          mode: DAY_NIGHT_MODE_CUSTOM,
          pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
        },
        6
      )
    ).toEqual([
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
    ]);
    expect(
      expandDayNightSequencePreview({ mode: DAY_NIGHT_MODE_CUSTOM, pattern: [] }, 3)
    ).toEqual([TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_DAY]);
    expect(
      expandDayNightSequencePreview({ mode: DAY_NIGHT_MODE_CUSTOM, pattern: [TIME_OF_DAY_NIGHT] }, 0)
    ).toEqual([]);
    expect(
      expandDayNightSequencePreview(
        { mode: DAY_NIGHT_MODE_CUSTOM, pattern: [TIME_OF_DAY_NIGHT] },
        -2
      )
    ).toEqual([]);
    expect(
      expandDayNightSequencePreview(
        { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: true },
        6
      )
    ).toEqual([
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
      TIME_OF_DAY_NIGHT,
      TIME_OF_DAY_DAY,
    ]);
    expect(
      expandDayNightSequencePreview(
        { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: false },
        3
      )
    ).toEqual([TIME_OF_DAY_NIGHT, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT]);
    expect(
      expandDayNightSequencePreview(
        { mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL, rerollInitialMana: true },
        0
      )
    ).toEqual([]);
    expect(expandDayNightSequencePreview({ mode: DAY_NIGHT_MODE_STANDARD }, 6)).toEqual([]);
    expect(expandDayNightSequencePreview({ mode: DAY_NIGHT_MODE_ALL_DAY }, 6)).toEqual([]);
    expect(expandDayNightSequencePreview({ mode: DAY_NIGHT_MODE_ALL_NIGHT }, 6)).toEqual([]);
    expect(
      expandDayNightSequencePreview({ mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING }, 6)
    ).toEqual([]);
  });
});

describe("friendly game variant helpers", () => {
  it("detects active toggles and formats display labels in canonical order", () => {
    expect(hasAnyFriendlyVariant(undefined)).toBe(false);
    expect(hasAnyFriendlyVariant(DEFAULT_FRIENDLY_VARIANTS)).toBe(false);
    expect(formatFriendlyVariantLabels(undefined)).toEqual([]);
    expect(formatFriendlyVariantLabels(DEFAULT_FRIENDLY_VARIANTS)).toEqual([]);

    expect(
      hasAnyFriendlyVariant({
        ...DEFAULT_FRIENDLY_VARIANTS,
        friendlyMana: true,
      })
    ).toBe(true);
    expect(
      formatFriendlyVariantLabels({
        noInteractiveSpells: true,
        noInteractiveSkills: true,
        noPvpCombat: true,
        friendlyMana: true,
      })
    ).toEqual([
      VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
      VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
      VARIANT_LABEL_NO_PVP_COMBAT,
      VARIANT_LABEL_FRIENDLY_MANA,
    ]);
    expect(
      formatFriendlyVariantLabels({
        noInteractiveSpells: false,
        noInteractiveSkills: true,
        noPvpCombat: false,
        friendlyMana: true,
      })
    ).toEqual([VARIANT_LABEL_NO_INTERACTIVE_SKILLS, VARIANT_LABEL_FRIENDLY_MANA]);
  });
});
