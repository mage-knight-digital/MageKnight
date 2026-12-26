import { describe, expect, it } from "bun:test";
import {
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_NECROPOLIS,
  SITE_VOLKARES_CAMP,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  getSitePanelInfo,
  getSiteTooltipInfo,
} from "../src/index.js";

describe("locations requiring liberation", () => {
  for (const [siteType, reward, movement] of [
    [SITE_MAGICAL_GLADE, "Artifact", null],
    [SITE_HIDDEN_VALLEY, "Artifact", "Move cost: 2"],
    [SITE_GRAVEYARD, "Spell", "Move cost: Underlying terrain"],
    [SITE_NECROPOLIS, "Spell", "Move cost: 2"],
  ] as const) {
    it(`locks ${siteType} benefits until the last guard falls`, () => {
      const locked = { siteType, requiresLiberation: true, isConquered: false };
      const tooltip = getSiteTooltipInfo(locked);
      const panel = getSitePanelInfo(locked);
      for (const info of [tooltip, panel]) {
        expect(info?.fight).toBe("Guarding faction enemies");
        expect(info?.reward).toBe(`${reward} + 1 Reputation`);
        expect(info?.special).toContain("Location effects locked until liberated");
        expect(info?.special?.includes("Night rules apply")).toBe(reward === "Spell");
        if (movement) expect(info?.special).toContain(movement);
      }
      expect(tooltip?.interaction).toBeUndefined();
      expect(panel?.services).toBeUndefined();
      expect(panel?.sections).toBeUndefined();

      const liberated = { ...locked, isConquered: true };
      const ordinary = { siteType, isConquered: false };
      expect(getSiteTooltipInfo(liberated)).toEqual(getSiteTooltipInfo(ordinary));
      expect(getSitePanelInfo(liberated)).toEqual(getSitePanelInfo(ordinary));
    });
  }
});

describe("overlay tile site metadata", () => {
  it("provides readable names and move-cost notes for overlay sites", () => {
    const cases = [
      { siteType: SITE_HIDDEN_VALLEY, name: "Hidden Valley", costText: "2" },
      { siteType: SITE_NECROPOLIS, name: "Necropolis", costText: "2" },
      { siteType: SITE_GRAVEYARD, name: "Graveyard", costText: "Underlying terrain" },
    ] as const;

    for (const { siteType, name, costText } of cases) {
      const tooltip = getSiteTooltipInfo({ siteType, isConquered: false });
      expect(tooltip).not.toBeNull();
      expect(tooltip?.name).toBe(name);
      expect(tooltip?.special?.some((line) => line.includes(costText))).toBe(true);

      const panel = getSitePanelInfo({ siteType, isConquered: false });
      expect(panel).not.toBeNull();
      expect(panel?.isFortified).toBe(false);
      expect(panel?.special?.some((line) => line.includes(costText))).toBe(true);
    }

    const graveyardTooltip = getSiteTooltipInfo({ siteType: SITE_GRAVEYARD, isConquered: false });
    expect(graveyardTooltip?.interaction).toBe("Day: Night rules apply here");
    expect(graveyardTooltip?.special).toEqual([
      "Night turn start: +1 Black mana token",
      "Move cost: Underlying terrain",
    ]);

    const graveyardPanel = getSitePanelInfo({ siteType: SITE_GRAVEYARD, isConquered: false });
    expect(graveyardPanel?.sections?.map((section) => section.title)).toEqual([
      "Imbued With Dark Magic",
      "Movement",
    ]);
  });

  it("describes Necropolis Imbued With Dark Magic rules and move cost 2", () => {
    const tooltip = getSiteTooltipInfo({ siteType: SITE_NECROPOLIS, isConquered: false });
    expect(tooltip?.name).toBe("Necropolis");
    expect(tooltip?.interaction).toBe("Night rules by day; Black mana by night");
    expect(tooltip?.special).toEqual(["Move cost: 2"]);

    const panel = getSitePanelInfo({ siteType: SITE_NECROPOLIS, isConquered: false });
    expect(panel?.services).toEqual([
      "Day: Night rules apply while here",
      "Night: Start turn here to gain 1 Black mana token",
    ]);
    expect(panel?.sections?.some((s) => s.title === "Imbued With Dark Magic")).toBe(true);
    expect(
      panel?.sections?.some(
        (s) => s.title === "Movement" && s.body.includes("The move cost of the Necropolis space is 2.")
      )
    ).toBe(true);
  });

  it("exposes Magical Glade mechanics and fixed move cost for Hidden Valley", () => {
    const tooltip = getSiteTooltipInfo({ siteType: SITE_HIDDEN_VALLEY, isConquered: false });
    expect(tooltip?.name).toBe("Hidden Valley");
    expect(tooltip?.interaction).toBe("Start: Gold/black mana. End: Discard wound");
    expect(tooltip?.special).toEqual(["Move cost: 2"]);

    const panel = getSitePanelInfo({ siteType: SITE_HIDDEN_VALLEY, isConquered: false });
    expect(panel?.services).toEqual([
      "Start of turn: Gain gold mana (day) or black mana (night)",
      "End of turn: Discard 1 Wound from hand or discard pile",
    ]);
    expect(panel?.special).toEqual(["Move cost: 2 (fixed, ignores underlying terrain)"]);
    expect(panel?.sections?.map((section) => section.title)).toEqual([
      "Imbued With Magic",
      "Healing Essence",
      "Movement",
    ]);
  });
});

const ALL_15_BOARD_SITES = [
  "keep",
  "mage_tower",
  "tomb",
  "ancient_ruins",
  "magical_glade",
  "mine",
  "village",
  "monastery",
  "dungeon",
  "monster_den",
  "spawning_grounds",
  "city",
  "deep_mine",
  "maze",
  "labyrinth",
] as const;

describe("all 15 board site definitions", () => {
  it("returns non-null tooltip and panel metadata for every board site type", () => {
    for (const siteType of ALL_15_BOARD_SITES) {
      for (const isConquered of [false, true]) {
        for (const timeOfDay of [TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT]) {
          const ctx = {
            siteType,
            isConquered,
            timeOfDay,
            hasUnrevealedEnemies: !isConquered,
            hasEnemies: !isConquered,
            mineColor: "red" as const,
            cityColor: "green" as const,
          };
          const tooltip = getSiteTooltipInfo(ctx);
          const panel = getSitePanelInfo(ctx);
          expect(tooltip, `${siteType} tooltip`).not.toBeNull();
          expect(tooltip!.name.length, `${siteType} name`).toBeGreaterThan(0);
          expect(panel, `${siteType} panel`).not.toBeNull();
        }
      }
    }
  });

  it("treats monastery with isBurned=true as burned even when isConquered=false", () => {
    const ctx = { siteType: "monastery", isConquered: false, isBurned: true };
    const tooltip = getSiteTooltipInfo(ctx);
    const panel = getSitePanelInfo(ctx);

    expect(tooltip?.name).toBe("Burned Monastery");
    expect(tooltip?.interaction).toBe("Destroyed - no services available");
    expect(tooltip?.special).toBeUndefined();
    expect(panel?.services).toBeUndefined();
    expect(panel?.sections?.[0]?.title).toBe("Destroyed");
  });

  it("formats city colors and switches between garrison assault and full services", () => {
    for (const color of ["white", "green", "red", "blue"] as const) {
      const expectedName = `${color[0]!.toUpperCase()}${color.slice(1)} City`;
      const unconqueredNight = {
        siteType: "city",
        isConquered: false,
        cityColor: color,
        timeOfDay: TIME_OF_DAY_NIGHT,
        hasUnrevealedEnemies: true,
      };
      expect(getSiteTooltipInfo(unconqueredNight)).toEqual({
        name: expectedName,
        fight: "City garrison (revealed on assault)",
        special: ["Fortified (Siege required)", "Assault: −1 Reputation"],
      });
      expect(getSitePanelInfo(unconqueredNight)).toEqual({
        fight: "City garrison (revealed on assault)",
        isFortified: true,
        special: ["Assault: −1 Reputation"],
      });

      const conquered = { siteType: "city", isConquered: true, cityColor: color };
      expect(getSiteTooltipInfo(conquered)).toEqual({
        name: expectedName,
        interaction: "Full city services",
      });
      expect(getSitePanelInfo(conquered)).toEqual({
        services: ["Full city services available"],
      });
    }

    // Defaults to Blue City when cityColor is omitted
    expect(getSiteTooltipInfo({ siteType: "city", isConquered: false })?.name).toBe("Blue City");

    // Includes effective cityLevel in unconquered garrison label
    const leveledCity = {
      siteType: "city",
      isConquered: false,
      cityColor: "green" as const,
      cityLevel: 9,
      timeOfDay: TIME_OF_DAY_NIGHT,
      hasUnrevealedEnemies: true,
    };
    expect(getSiteTooltipInfo(leveledCity)?.fight).toBe(
      "Level 9 City garrison (revealed on assault)"
    );
    expect(getSitePanelInfo(leveledCity)?.fight).toBe(
      "Level 9 City garrison (revealed on assault)"
    );
    expect(getSiteTooltipInfo(leveledCity)?.name).toBe("Green City");
  });

  it("preserves special bullets without sections for all 7 migrated sites", () => {
    const cases = [
      {
        siteType: "dungeon",
        unconqueredReward: "Spell (gold/black die) or Artifact (color die)",
        expectedSpecial: ["Night mana rules (no gold, black available)", "No units allowed"],
      },
      {
        siteType: "monster_den",
        unconqueredReward: "2 Crystal rolls",
        expectedSpecial: ["Undefeated enemy remains"],
      },
      {
        siteType: "spawning_grounds",
        unconqueredReward: "1 Artifact + 3 Crystal rolls",
        expectedSpecial: ["Undefeated enemies remain"],
      },
      {
        siteType: "maze",
        unconqueredReward: "Varies by path (2/4/6 Move cost)",
        expectedSpecial: ["One unit allowed", "Enemy discarded after combat"],
      },
      {
        siteType: "labyrinth",
        unconqueredReward: "Varies by path + Advanced Action",
        expectedSpecial: ["One unit allowed", "Enemy discarded after combat"],
      },
    ];

    for (const c of cases) {
      const panelDay = getSitePanelInfo({
        siteType: c.siteType,
        isConquered: false,
        timeOfDay: TIME_OF_DAY_DAY,
        hasUnrevealedEnemies: true,
      });
      expect(panelDay?.sections).toBeUndefined();
      expect(panelDay?.reward).toBe(c.unconqueredReward);
      expect(panelDay?.special).toEqual(c.expectedSpecial);

      const panelNight = getSitePanelInfo({
        siteType: c.siteType,
        isConquered: false,
        timeOfDay: TIME_OF_DAY_NIGHT,
        hasUnrevealedEnemies: true,
      });
      expect(panelNight?.fight).toContain("(revealed on assault)");
    }

    const conqueredDungeon = getSitePanelInfo({ siteType: "dungeon", isConquered: true });
    expect(conqueredDungeon?.reward).toBe("Fame only");

    const deepMinePanel = getSitePanelInfo({ siteType: "deep_mine", isConquered: false });
    expect(deepMinePanel).toEqual({
      services: ["End turn here: Gain 1 crystal (choose color)"],
    });
    expect(getSiteTooltipInfo({ siteType: "deep_mine", isConquered: false })).toEqual({
      name: "Deep Mine",
      interaction: "End turn: Gain crystal (choose color)",
    });
  });

  it("formats mine colors for occupied and liberated mines", () => {
    for (const color of ["white", "green", "red", "blue"] as const) {
      const expectedName = `${color[0]!.toUpperCase()}${color.slice(1)} Mine`;
      const liberated = getSiteTooltipInfo({
        siteType: "mine",
        isConquered: true,
        mineColor: color,
      });
      expect(liberated?.name).toBe(expectedName);
      expect(liberated?.interaction).toBe(`End turn: Gain ${color} crystal`);
    }
  });

  it("renders Volkare's Camp as a destroyed city ruin when isDestroyed is true", () => {
    const tooltip = getSiteTooltipInfo({
      siteType: SITE_VOLKARES_CAMP,
      isConquered: false,
      isDestroyed: true,
      hasUnrevealedEnemies: true,
    });
    expect(tooltip?.fight).toContain("red Draconum");
    expect(tooltip?.reward).toBe("1 relic piece");
    expect(tooltip?.special).toContain("2 Move to enter · One hero per space");
    expect(tooltip?.special).toContain("Reveal the guard when adjacent, day or night");

    const panel = getSitePanelInfo({
      siteType: SITE_VOLKARES_CAMP,
      isConquered: false,
      isDestroyed: true,
    });
    expect(panel?.isFortified).toBe(false);
    expect(panel?.reward).toBe("1 relic piece");
    expect(panel?.services).toBeUndefined();

    const conqueredPanel = getSitePanelInfo({
      siteType: SITE_VOLKARES_CAMP,
      isConquered: true,
      isDestroyed: true,
    });
    expect(conqueredPanel?.isFortified).toBe(false);
    expect(conqueredPanel?.services).toBeUndefined();
    expect(conqueredPanel?.special).toEqual(["2 Move to enter · One hero per space"]);
  });
});
