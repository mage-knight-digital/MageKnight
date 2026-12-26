import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ENVY_AND_PITY_INTENSE,
  ENVY_AND_PITY_NONE,
  ENVY_AND_PITY_NORMAL,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_COOPERATION_2P,
  supportsEnvyAndPity,
} from "@mage-knight/shared";
import { AdventureStep } from "../AdventureStep";
import { JoinGame } from "../JoinGame";
import { LobbyScreen } from "../LobbyScreen";
import { MarchReview } from "../MarchReview";
import {
  SETUP_CATEGORY_LABELS,
  SETUP_SCENARIOS,
  createGameConfigForSetup,
  getSetupScenarioLaunchConfig,
} from "../SetupScreen";

const FULL_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "full_conquest")!;

describe("Envy and Pity setup & lobby UI", () => {
  it("allows Envy and Pity only for competitive multiplayer scenarios", () => {
    expect(supportsEnvyAndPity(1, SCENARIO_FULL_CONQUEST_2P)).toBe(false);
    expect(supportsEnvyAndPity(2, SCENARIO_FULL_COOPERATION_2P)).toBe(false);
    expect(supportsEnvyAndPity(2, SCENARIO_FULL_CONQUEST_2P)).toBe(true);

    const compLaunch = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    const enabled = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
      compLaunch,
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
      ENVY_AND_PITY_INTENSE
    );
    expect(enabled?.envyAndPity).toBe(ENVY_AND_PITY_INTENSE);

    const off = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
      compLaunch,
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
      ENVY_AND_PITY_NONE
    );
    expect(off?.envyAndPity).toBeUndefined();

    const coopLaunch = getSetupScenarioLaunchConfig("full_cooperation", 2)!;
    const coopRejected = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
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
      ENVY_AND_PITY_NORMAL
    );
    expect(coopRejected?.envyAndPity).toBeUndefined();

    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const soloRejected = createGameConfigForSetup(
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
      ENVY_AND_PITY_NORMAL
    );
    expect(soloRejected?.envyAndPity).toBeUndefined();
  });

  it("renders Off/Normal/Intense selector in AdventureStep, summary in MarchReview, and badge in LobbyScreen", () => {
    const adventureHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        mapTiles={undefined}
        isLaunchable
        envyAndPity={ENVY_AND_PITY_NORMAL}
        onEnvyAndPityChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(adventureHtml).toContain("Envy &amp; Pity");
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="false"[^>]*>Off<\/button>/);
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="true"[^>]*>Normal<\/button>/);
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="false"[^>]*>Intense<\/button>/);

    const marchHtml = renderToStaticMarkup(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={["arythea", "tovak"]}
        mapTiles={undefined}
        envyAndPity={ENVY_AND_PITY_INTENSE}
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    expect(marchHtml).toContain("Envy &amp; Pity (Intense)");

    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          gameId: "ABC234",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: "arythea", ready: true },
            { playerId: null, heroId: null, ready: false },
          ],
          envyAndPity: ENVY_AND_PITY_NORMAL,
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyHtml).toContain("Envy &amp; Pity (Normal)");

    const joinHtml = renderToStaticMarkup(
      <JoinGame
        serverUrl="http://localhost:3001"
        initialGameId="ABC234"
        initialLobby={{
          gameId: "ABC234",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: "arythea", ready: true },
            { playerId: null, heroId: null, ready: false },
          ],
          envyAndPity: ENVY_AND_PITY_INTENSE,
        }}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(joinHtml).toContain("Envy &amp; Pity (Intense)");
  });
});
