import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  MAGICAL_SEALS_HEAVY,
  MAGICAL_SEALS_MILD,
  SCENARIO_FIRST_RECONNAISSANCE_2P,
  formatMagicalSealsLabel,
} from "@mage-knight/shared";
import { AdventureStep } from "../AdventureStep";
import { MarchReview } from "../MarchReview";
import {
  SETUP_CATEGORY_LABELS,
  SETUP_SCENARIOS,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";

const FULL_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "full_conquest")!;

describe("Magical Seals setup UI", () => {
  it("attaches variants.magicalSeals only for multiplayer configs", () => {
    const launch2p = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    const mpConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      launch2p,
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
      MAGICAL_SEALS_HEAVY
    );
    expect(mpConfig?.variants).toEqual({ magicalSeals: MAGICAL_SEALS_HEAVY });

    const launch1p = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const soloConfig = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      launch1p,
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
      MAGICAL_SEALS_MILD
    );
    expect(soloConfig?.variants).toBeUndefined();
  });

  it("shows Magical Seals selector on AdventureStep only for 2+ players", () => {
    const scenario = FULL_CONQUEST_SCENARIO;
    const sharedProps = {
      scenarios: [scenario],
      categoryLabels: SETUP_CATEGORY_LABELS,
      selectedScenarioKey: scenario.key,
      scenario,
      mapTiles: undefined,
      isLaunchable: true,
      onMagicalSealsChange: mock(() => {}),
      onSelectScenario: mock(() => {}),
      onPlayerCountChange: mock(() => {}),
      onNext: mock(() => {}),
    };

    const soloHtml = renderToStaticMarkup(<AdventureStep {...sharedProps} playerCount={1} />);
    expect(soloHtml).not.toContain("magical-seals-option-mild");

    const mpHtml = renderToStaticMarkup(
      <AdventureStep {...sharedProps} playerCount={2} magicalSeals={MAGICAL_SEALS_MILD} />
    );
    expect(mpHtml).toContain("magical-seals-option-off");
    expect(mpHtml).toContain("magical-seals-option-mild");
    expect(mpHtml).toContain("magical-seals-option-heavy");
  });

  it("renders Magical Seals variant in MarchReview", () => {
    const scenario = FULL_CONQUEST_SCENARIO;
    const html = renderToStaticMarkup(
      <MarchReview
        scenario={scenario}
        seats={[HERO_ARYTHEA, HERO_TOVAK]}
        mapTiles={undefined}
        magicalSeals={MAGICAL_SEALS_HEAVY}
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    expect(html).toContain("Magical Seals");
    expect(html).toContain(formatMagicalSealsLabel(MAGICAL_SEALS_HEAVY));
    expect(SCENARIO_FIRST_RECONNAISSANCE_2P).toBeTruthy();
  });
});
