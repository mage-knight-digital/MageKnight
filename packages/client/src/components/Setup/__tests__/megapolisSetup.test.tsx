import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  getMegapolisCityCount,
  getSitePanelInfo,
  getSiteTooltipInfo,
} from "@mage-knight/shared";
import { AdventureStep } from "../AdventureStep";
import {
  SETUP_CATEGORY_LABELS,
  SETUP_SCENARIOS,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";

const SOLO_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "solo_conquest")!;

describe("Megapolis setup and presentation", () => {
  it("validates Megapolis scenario eligibility and bounds in createGameConfigForSetup", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const validTwo = createGameConfigForSetup(
      1,
      ["arythea"],
      soloLaunch,
      [],
      undefined,
      false,
      false,
      undefined,
      false,
      false,
      false,
      false,
      false,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      undefined,
      undefined,
      undefined,
      undefined,
      { count: 2, level: 15 }
    );
    expect(validTwo?.megapolis).toEqual({ count: 2, level: 15 });

    // Out-of-bounds levels rejected.
    expect(
      createGameConfigForSetup(
        1,
        ["arythea"],
        soloLaunch,
        [],
        undefined,
        false,
        false,
        undefined,
        false,
        false,
        false,
        false,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        { count: 1, level: 25 }
      )
    ).toBeNull();

    // 3-city scenario allows count=1, rejects count=2.
    const full3Launch = getSetupScenarioLaunchConfig("full_conquest", 3)!;
    expect(getMegapolisCityCount(full3Launch.scenarioId)).toBe(3);
    expect(
      createGameConfigForSetup(
        3,
        ["arythea", "tovak", "goldyx"],
        full3Launch,
        [],
        undefined,
        false,
        false,
        undefined,
        false,
        false,
        false,
        false,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        { count: 1, level: 12 }
      )?.megapolis
    ).toEqual({ count: 1, level: 12 });
    expect(
      createGameConfigForSetup(
        3,
        ["arythea", "tovak", "goldyx"],
        full3Launch,
        [],
        undefined,
        false,
        false,
        undefined,
        false,
        false,
        false,
        false,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        { count: 2, level: 12 }
      )
    ).toBeNull();

    // Ineligible scenarios return null.
    const firstRecon = getSetupScenarioLaunchConfig("standard", 1)!;
    expect(getMegapolisCityCount(firstRecon.scenarioId)).toBeNull();
    expect(
      createGameConfigForSetup(
        1,
        ["arythea"],
        firstRecon,
        [],
        undefined,
        false,
        false,
        undefined,
        false,
        false,
        false,
        false,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        undefined,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        { count: 1, level: 12 }
      )
    ).toBeNull();

    // Volkare's Camp variant disables Megapolis even on an otherwise eligible scenario.
    expect(
      createGameConfigForSetup(
        1,
        ["arythea"],
        soloLaunch,
        [],
        undefined,
        false,
        false,
        undefined,
        false,
        false,
        false,
        false,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        "city_replacement_guaranteed",
        undefined,
        false,
        undefined,
        undefined,
        undefined,
        undefined,
        { count: 1, level: 12 }
      )
    ).toBeNull();
  });

  it("renders Megapolis toggle and split level readout in AdventureStep", () => {
    const html = renderToStaticMarkup(
      <AdventureStep
        scenarios={[SOLO_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="solo_conquest"
        scenario={SOLO_CONQUEST_SCENARIO}
        playerCount={1}
        mapTiles={undefined}
        isLaunchable
        megapolisCityCount={2}
        megapolisMode={2}
        megapolisLevel={15}
        onMegapolisModeChange={() => {}}
        onMegapolisLevelChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );

    expect(html).toContain("Megapolis");
    expect(html).toContain("1 Megapolis");
    expect(html).toContain("2 Megapolises");
    expect(html).toContain("Level 15 (8+7)");
  });

  it("formats Megapolis tooltip and panel names, bonuses, and dual services", () => {
    const unconquered = getSiteTooltipInfo({
      siteType: "city",
      isConquered: false,
      cityColor: MANA_RED,
      partnerCityColor: MANA_GREEN,
      cityLevel: 15,
    });
    expect(unconquered?.name).toBe("Megapolis (Red / Green)");
    expect(unconquered?.fight).toBe("Level 15 Megapolis garrison");
    expect(unconquered?.special).toContain("Red: Physical attacks gain Brutal");
    expect(unconquered?.special).toContain("Green: Physical attacks gain Poison");

    const conqueredPanel = getSitePanelInfo({
      siteType: "city",
      isConquered: true,
      cityColor: MANA_BLUE,
      partnerCityColor: MANA_WHITE,
      cityLevel: 12,
    });
    expect(conqueredPanel?.services).toContain("Blue: Buy Spells (7 Inf + mana)");
    expect(conqueredPanel?.services).toContain("White: Recruit any unit / Add Elite (2 Inf)");
  });
});
