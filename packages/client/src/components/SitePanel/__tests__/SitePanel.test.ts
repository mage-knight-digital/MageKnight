import { describe, expect, it } from "bun:test";
import {
  ABILITY_AMBUSH,
  canRecruitAt,
  ENEMY_PROWLERS,
  getUnit,
  isStartingTile,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_MAGE_TOWER,
  RECRUIT_SITE_MAGICAL_GLADE,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  TILE_ID_STARTING_A,
  TILE_ID_STARTING_B,
  UNIT_HERBALIST,
  UNIT_ILLUSIONISTS,
  UNIT_MAGIC_FAMILIARS,
  UNIT_PEASANTS,
  UNIT_UTEM_GUARDSMEN,
} from "@mage-knight/shared";
import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { getEffectiveEnemyAbilities } from "../../../utils/enemyAttacks";
import { HexTooltip } from "../../HexTooltip";
import { collectUniqueTraits, EnemyDetails } from "../SiteEnemyDetails";
import { getRecruitSiteFromType, getUnitsRecruitableAtSite } from "../SitePanel";

describe("SitePanel getRecruitSiteFromType", () => {
  it("maps Magical Glade and Hidden Valley to RECRUIT_SITE_MAGICAL_GLADE", () => {
    expect(getRecruitSiteFromType(SITE_MAGICAL_GLADE)).toBe(RECRUIT_SITE_MAGICAL_GLADE);
    expect(getRecruitSiteFromType(SITE_HIDDEN_VALLEY)).toBe(RECRUIT_SITE_MAGICAL_GLADE);
  });

  it("exposes Magic Familiars and excludes Peasants for glade recruitment sites", () => {
    const magicFamiliars = getUnit(UNIT_MAGIC_FAMILIARS);
    const peasants = getUnit(UNIT_PEASANTS);
    const gladeRecruitSite = getRecruitSiteFromType(SITE_MAGICAL_GLADE);
    const hiddenValleyRecruitSite = getRecruitSiteFromType(SITE_HIDDEN_VALLEY);

    expect(magicFamiliars).toBeDefined();
    expect(peasants).toBeDefined();
    expect(gladeRecruitSite).toBe(RECRUIT_SITE_MAGICAL_GLADE);
    expect(hiddenValleyRecruitSite).toBe(RECRUIT_SITE_MAGICAL_GLADE);

    expect(canRecruitAt(magicFamiliars!, gladeRecruitSite!)).toBe(true);
    expect(canRecruitAt(magicFamiliars!, hiddenValleyRecruitSite!)).toBe(true);
    expect(canRecruitAt(peasants!, gladeRecruitSite!)).toBe(false);
    expect(canRecruitAt(peasants!, hiddenValleyRecruitSite!)).toBe(false);
  });
});

describe("SitePanel getUnitsRecruitableAtSite", () => {
  const offer = [
    UNIT_PEASANTS,
    UNIT_HERBALIST,
    UNIT_UTEM_GUARDSMEN,
    UNIT_ILLUSIONISTS,
  ];

  it("includes village units at Keeps and monastery units at Mage Towers in Conquer and Hold", () => {
    expect(
      getUnitsRecruitableAtSite(offer, RECRUIT_SITE_KEEP, false).map((u) => u.id)
    ).toEqual([UNIT_UTEM_GUARDSMEN]);
    expect(
      getUnitsRecruitableAtSite(offer, RECRUIT_SITE_KEEP, true).map((u) => u.id)
    ).toEqual([UNIT_PEASANTS, UNIT_HERBALIST, UNIT_UTEM_GUARDSMEN]);

    expect(
      getUnitsRecruitableAtSite(offer, RECRUIT_SITE_MAGE_TOWER, false).map((u) => u.id)
    ).toEqual([UNIT_ILLUSIONISTS]);
    expect(
      getUnitsRecruitableAtSite(offer, RECRUIT_SITE_MAGE_TOWER, true).map((u) => u.id)
    ).toEqual([UNIT_HERBALIST, UNIT_ILLUSIONISTS]);
  });
});

describe("Ambush Variant tooltip and SitePanel display", () => {
  const revealedOrc = {
    tokenId: `${ENEMY_PROWLERS}_0`,
    color: "green" as const,
    isRevealed: true,
    isDefeated: false,
  };

  it("identifies only starting_a and starting_b as starting tiles", () => {
    expect(isStartingTile(TILE_ID_STARTING_A)).toBe(true);
    expect(isStartingTile(TILE_ID_STARTING_B)).toBe(true);
    expect(isStartingTile("countryside_1")).toBe(false);
    expect(isStartingTile("core_1")).toBe(false);
  });

  it("appends ABILITY_AMBUSH without duplicates when hasVariantAmbush is true", () => {
    expect(getEffectiveEnemyAbilities(["swift"], false)).toEqual(["swift"]);
    expect(getEffectiveEnemyAbilities(["swift"], true)).toEqual(["swift", ABILITY_AMBUSH]);
    expect(getEffectiveEnemyAbilities(["swift", ABILITY_AMBUSH], true)).toEqual([
      "swift",
      ABILITY_AMBUSH,
    ]);
  });

  it("includes Ambush in collectUniqueTraits and EnemyDetails when hasVariantAmbush is true", () => {
    expect(collectUniqueTraits([revealedOrc], false).abilities.has(ABILITY_AMBUSH)).toBe(false);
    expect(collectUniqueTraits([revealedOrc], true).abilities.has(ABILITY_AMBUSH)).toBe(true);

    const withoutVariant = renderToStaticMarkup(
      createElement(EnemyDetails, { enemies: [revealedOrc], hasVariantAmbush: false })
    );
    const withVariant = renderToStaticMarkup(
      createElement(EnemyDetails, { enemies: [revealedOrc], hasVariantAmbush: true })
    );
    expect(withoutVariant).not.toContain("Ambush");
    expect(withVariant).toContain("Ambush");
  });

  it("shows Ambush in HexTooltip only for non-starting rampaging hexes when ambushVariant is true", () => {
    const baseHex = {
      coord: { q: 2, r: 0 },
      tileId: "countryside_1" as const,
      terrain: "plains" as const,
      site: null,
      rampagingEnemies: ["orc_marauder" as const],
      enemies: [revealedOrc],
      ruinsToken: null,
      shieldTokens: [],
      hasPortal: false,
    };

    const enabledOnCountryside = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: baseHex,
        coord: baseHex.coord,
        position: { x: 100, y: 100 },
        isVisible: true,
        ambushVariant: true,
      })
    );
    expect(enabledOnCountryside).toContain("Ambush");

    const disabledOnCountryside = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: baseHex,
        coord: baseHex.coord,
        position: { x: 100, y: 100 },
        isVisible: true,
        ambushVariant: false,
      })
    );
    expect(disabledOnCountryside).not.toContain("Ambush");

    const onStartingA = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: { ...baseHex, tileId: TILE_ID_STARTING_A },
        coord: baseHex.coord,
        position: { x: 100, y: 100 },
        isVisible: true,
        ambushVariant: true,
      })
    );
    expect(onStartingA).not.toContain("Ambush");

    const nonRampaging = renderToStaticMarkup(
      createElement(HexTooltip, {
        hex: { ...baseHex, rampagingEnemies: [] },
        coord: baseHex.coord,
        position: { x: 100, y: 100 },
        isVisible: true,
        ambushVariant: true,
      })
    );
    expect(nonRampaging).not.toContain("Ambush");
  });
});
