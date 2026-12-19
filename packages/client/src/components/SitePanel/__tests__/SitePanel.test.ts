import { describe, expect, it } from "bun:test";
import {
  canRecruitAt,
  getUnit,
  RECRUIT_SITE_MAGICAL_GLADE,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  UNIT_MAGIC_FAMILIARS,
  UNIT_PEASANTS,
} from "@mage-knight/shared";
import { getRecruitSiteFromType } from "../SitePanel";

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
