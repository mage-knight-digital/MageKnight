import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  MAGICAL_SEALS_HEAVY,
  MAGICAL_SEALS_MILD,
  SCENARIO_FULL_CONQUEST_2P,
  formatMagicalSealsLabel,
} from "@mage-knight/shared";
import { AdventureStep } from "../AdventureStep";
import { LobbyScreen } from "../LobbyScreen";
import { MarchReview } from "../MarchReview";
import {
  SETUP_CATEGORY_LABELS,
  SETUP_SCENARIOS,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";

const FULL_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "full_conquest")!;

describe("Magical Seals setup UI", () => {
  it("attaches variants.magicalSeals only for competitive multiplayer configs without Higher-Level Start", () => {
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
      undefined,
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
      undefined,
      undefined,
      undefined,
      MAGICAL_SEALS_MILD
    );
    expect(soloConfig).not.toBeNull();
    expect(soloConfig?.variants).toBeUndefined();

    const coopLaunch = getSetupScenarioLaunchConfig("full_cooperation", 2)!;
    const coopConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      coopLaunch,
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
      MAGICAL_SEALS_HEAVY
    );
    expect(coopConfig).not.toBeNull();
    expect(coopConfig?.variants).toBeUndefined();

    const lostRelicLaunch = getSetupScenarioLaunchConfig("lost_relic_competitive", 2)!;
    const lostRelicConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      lostRelicLaunch,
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
      MAGICAL_SEALS_MILD
    );
    expect(lostRelicConfig).not.toBeNull();
    expect(lostRelicConfig?.variants).toBeUndefined();

    const higherLevelCombo = createGameConfigForSetup(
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
      { startingLevel: 3, influencePerLevel: 6 },
      undefined,
      undefined,
      undefined,
      MAGICAL_SEALS_HEAVY
    );
    expect(higherLevelCombo).not.toBeNull();
    expect(higherLevelCombo?.higherLevelStart).toEqual({
      startingLevel: 3,
      influencePerLevel: 6,
    });
    expect(higherLevelCombo?.variants).toBeUndefined();
  });

  it("shows Magical Seals selector on AdventureStep only when onMagicalSealsChange is provided", () => {
    const scenario = FULL_CONQUEST_SCENARIO;
    const sharedProps = {
      scenarios: [scenario],
      categoryLabels: SETUP_CATEGORY_LABELS,
      selectedScenarioKey: scenario.key,
      scenario,
      mapTiles: undefined,
      isLaunchable: true,
      onSelectScenario: mock(() => {}),
      onPlayerCountChange: mock(() => {}),
      onNext: mock(() => {}),
    };

    const hiddenHtml = renderToStaticMarkup(<AdventureStep {...sharedProps} playerCount={1} />);
    expect(hiddenHtml).not.toContain("magical-seals-option-mild");

    const shownHtml = renderToStaticMarkup(
      <AdventureStep
        {...sharedProps}
        playerCount={2}
        magicalSeals={MAGICAL_SEALS_MILD}
        onMagicalSealsChange={mock(() => {})}
      />
    );
    expect(shownHtml).toContain("magical-seals-option-off");
    expect(shownHtml).toContain("magical-seals-option-mild");
    expect(shownHtml).toContain("magical-seals-option-heavy");
  });

  it("renders Magical Seals variant in MarchReview and LobbyScreen", () => {
    const scenario = FULL_CONQUEST_SCENARIO;
    const marchHtml = renderToStaticMarkup(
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
    expect(marchHtml).toContain("Magical Seals");
    expect(marchHtml).toContain(formatMagicalSealsLabel(MAGICAL_SEALS_HEAVY));

    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          gameId: "SEAL01",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
            { playerId: null, heroId: null, ready: false },
          ],
          variants: { magicalSeals: MAGICAL_SEALS_HEAVY },
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyHtml).toContain("Magical Seals (Heavy)");
    expect(lobbyHtml).toContain("<dt>Variant</dt><dd>Magical Seals (Heavy)</dd>");
  });
});
