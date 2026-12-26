import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ENVY_AND_PITY_INTENSE,
  ENVY_AND_PITY_NORMAL,
  HERO_ARYTHEA,
  HERO_TOVAK,
  MAGICAL_SEALS_MILD,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_LOST_RELIC_COMPETITIVE,
  formatEnvyAndPityLabel,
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

describe("Envy & Pity setup UI", () => {
  it("attaches variants.envyAndPity for competitive multiplayer (including Higher-Level Start) and rejects solo/coop", () => {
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
      { startingLevel: 3, influencePerLevel: 6 },
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      ENVY_AND_PITY_NORMAL
    );
    expect(mpConfig?.variants).toEqual({ envyAndPity: ENVY_AND_PITY_NORMAL });

    // Mutual exclusivity: Magical Seals wins over Envy & Pity if both passed directly without Higher-Level Start.
    const conflictConfig = createGameConfigForSetup(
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
      MAGICAL_SEALS_MILD,
      false,
      ENVY_AND_PITY_INTENSE
    );
    expect(conflictConfig?.variants).toEqual({ magicalSeals: MAGICAL_SEALS_MILD });

    // Solo drops envyAndPity.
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
      undefined,
      false,
      ENVY_AND_PITY_INTENSE
    );
    expect(soloConfig).not.toBeNull();
    expect(soloConfig?.variants).toBeUndefined();

    // Cooperative drops envyAndPity.
    const launchCoop = getSetupScenarioLaunchConfig("full_cooperation", 2)!;
    const coopConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      launchCoop,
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
      ENVY_AND_PITY_NORMAL
    );
    expect(coopConfig).not.toBeNull();
    expect(coopConfig?.variants).toBeUndefined();

    // Cooperative Volkare's Return drops envyAndPity (rejected by mk-server).
    const launchVolkare = getSetupScenarioLaunchConfig("volkares_return", 2)!;
    const volkareConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      launchVolkare,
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
      ENVY_AND_PITY_NORMAL
    );
    expect(volkareConfig).not.toBeNull();
    expect(volkareConfig?.variants).toBeUndefined();

    // Competitive Lost Relic allows Envy & Pity even though Magical Seals excludes it.
    const launchLostRelic = getSetupScenarioLaunchConfig(SCENARIO_LOST_RELIC_COMPETITIVE, 2)!;
    const lostRelicConfig = createGameConfigForSetup(
      2,
      [HERO_ARYTHEA, HERO_TOVAK],
      launchLostRelic,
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
      ENVY_AND_PITY_INTENSE
    );
    expect(lostRelicConfig).not.toBeNull();
    expect(lostRelicConfig?.variants).toEqual({ envyAndPity: ENVY_AND_PITY_INTENSE });
  });

  it("renders Envy & Pity controls in AdventureStep, MarchReview, and LobbyScreen", () => {
    const adventureHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey={FULL_CONQUEST_SCENARIO.key}
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        mapTiles={undefined}
        isLaunchable
        envyAndPity={ENVY_AND_PITY_NORMAL}
        onEnvyAndPityChange={mock(() => {})}
        onSelectScenario={mock(() => {})}
        onPlayerCountChange={mock(() => {})}
        onNext={mock(() => {})}
      />
    );
    expect(adventureHtml).toContain("envy-and-pity-option-off");
    expect(adventureHtml).toContain("envy-and-pity-option-normal");
    expect(adventureHtml).toContain("envy-and-pity-option-intense");

    const marchHtml = renderToStaticMarkup(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={[HERO_ARYTHEA, HERO_TOVAK]}
        mapTiles={undefined}
        envyAndPity={ENVY_AND_PITY_INTENSE}
        isLaunchable
        onBack={mock(() => {})}
        onLaunch={mock(() => {})}
      />
    );
    expect(marchHtml).toContain("Envy &amp; Pity");
    expect(marchHtml).toContain(formatEnvyAndPityLabel(ENVY_AND_PITY_INTENSE));

    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          gameId: "ENVY01",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: HERO_ARYTHEA, ready: false },
            { playerId: null, heroId: null, ready: false },
          ],
          variants: { envyAndPity: ENVY_AND_PITY_INTENSE },
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={mock(() => {})}
        onLeave={mock(() => {})}
      />
    );
    expect(lobbyHtml).toContain("Envy &amp; Pity");
    expect(lobbyHtml).toContain(formatEnvyAndPityLabel(ENVY_AND_PITY_INTENSE));
  });
});
