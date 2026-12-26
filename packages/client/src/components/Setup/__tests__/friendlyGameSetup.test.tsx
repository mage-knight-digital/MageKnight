import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  DEFAULT_FRIENDLY_VARIANTS,
  SCENARIO_FULL_CONQUEST_2P,
  VARIANT_LABEL_FRIENDLY_MANA,
  VARIANT_LABEL_NO_INTERACTIVE_SKILLS,
  VARIANT_LABEL_NO_INTERACTIVE_SPELLS,
  VARIANT_LABEL_NO_PVP_COMBAT,
  type FriendlyGameVariants,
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

const SOLO_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "solo_conquest")!;
const FULL_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "full_conquest")!;

const ALL_FRIENDLY: FriendlyGameVariants = {
  noInteractiveSpells: true,
  noInteractiveSkills: true,
  noPvpCombat: true,
  friendlyMana: true,
};

describe("Friendly Game Rules setup UI", () => {
  it("omits friendlyVariants when all flags are false and strips multiplayer-only flags in solo", () => {
    const mpLaunch = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    const defaultMp = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
      mpLaunch,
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
      DEFAULT_FRIENDLY_VARIANTS
    );
    expect(defaultMp?.friendlyVariants).toBeUndefined();

    const allMp = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
      mpLaunch,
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
      ALL_FRIENDLY
    );
    expect(allMp?.friendlyVariants).toEqual(ALL_FRIENDLY);

    // Composes cleanly with competitive variants (e.g. Magical Seals)
    const composedMp = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
      mpLaunch,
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
      "mild",
      false,
      undefined,
      undefined,
      undefined,
      ALL_FRIENDLY
    );
    expect(composedMp?.variants).toEqual({ magicalSeals: "mild" });
    expect(composedMp?.friendlyVariants).toEqual(ALL_FRIENDLY);

    // Composes cleanly with 5p More Players
    const fivePlayerLaunch = getSetupScenarioLaunchConfig("full_conquest", 5)!;
    const fivePlayer = createGameConfigForSetup(
      5,
      ["arythea", "tovak", "goldyx", "norowas", "wolfhawk"],
      fivePlayerLaunch,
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
      ALL_FRIENDLY
    );
    expect(fivePlayer?.friendlyVariants).toEqual(ALL_FRIENDLY);

    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const soloWithAll = createGameConfigForSetup(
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
      ALL_FRIENDLY
    );
    expect(soloWithAll?.friendlyVariants).toEqual({
      noInteractiveSpells: false,
      noInteractiveSkills: false,
      noPvpCombat: false,
      friendlyMana: true,
    });
  });

  it("shows only Friendly Mana in solo and all 4 toggles in multiplayer", () => {
    const soloHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[SOLO_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="solo_conquest"
        scenario={SOLO_CONQUEST_SCENARIO}
        playerCount={1}
        mapTiles={undefined}
        isLaunchable
        friendlyVariants={{ ...DEFAULT_FRIENDLY_VARIANTS, friendlyMana: true }}
        onToggleFriendlyVariant={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(soloHtml).toContain("Friendly Rules");
    expect(soloHtml).toContain(VARIANT_LABEL_FRIENDLY_MANA);
    expect(soloHtml).not.toContain(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
    expect(soloHtml).not.toContain(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);
    expect(soloHtml).not.toContain(VARIANT_LABEL_NO_PVP_COMBAT);

    const mpHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        mapTiles={undefined}
        isLaunchable
        friendlyVariants={{
          ...DEFAULT_FRIENDLY_VARIANTS,
          noPvpCombat: true,
          friendlyMana: true,
        }}
        onToggleFriendlyVariant={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(mpHtml).toContain(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
    expect(mpHtml).toContain(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);
    expect(mpHtml).toContain(VARIANT_LABEL_NO_PVP_COMBAT);
    expect(mpHtml).toContain(VARIANT_LABEL_FRIENDLY_MANA);
    expect(mpHtml).toMatch(
      new RegExp(`<button[^>]*aria-pressed="true"[^>]*>${VARIANT_LABEL_NO_PVP_COMBAT}</button>`)
    );
    expect(mpHtml).toMatch(
      new RegExp(`<button[^>]*aria-pressed="false"[^>]*>${VARIANT_LABEL_NO_INTERACTIVE_SPELLS}</button>`)
    );
  });

  it("displays active Friendly Rules in MarchReview, LobbyScreen, and JoinGame", () => {
    const active: FriendlyGameVariants = {
      noInteractiveSpells: true,
      noInteractiveSkills: false,
      noPvpCombat: true,
      friendlyMana: true,
    };

    const marchHtml = renderToStaticMarkup(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={["arythea", "tovak"]}
        mapTiles={undefined}
        friendlyVariants={active}
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    expect(marchHtml).toContain("Friendly Rules");
    expect(marchHtml).toContain(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
    expect(marchHtml).toContain(VARIANT_LABEL_NO_PVP_COMBAT);
    expect(marchHtml).toContain(VARIANT_LABEL_FRIENDLY_MANA);
    expect(marchHtml).not.toContain(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);

    const lobby = {
      gameId: "FRND01",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: "lobby" as const,
      slots: [
        { playerId: "player_0", heroId: "arythea" as const, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
      balancedDevelopment: false,
      randomCities: false,
      ambushVariant: false,
      randomTileOrientation: false,
      pursuitVariant: false,
      friendlyVariants: active,
    };

    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={lobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyHtml).toContain(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
    expect(lobbyHtml).toContain(VARIANT_LABEL_NO_PVP_COMBAT);
    expect(lobbyHtml).toContain(VARIANT_LABEL_FRIENDLY_MANA);
    expect(lobbyHtml).not.toContain(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);

    const joinHtml = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:9999/ws"
        initialLobby={lobby}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(joinHtml).toContain(VARIANT_LABEL_NO_INTERACTIVE_SPELLS);
    expect(joinHtml).toContain(VARIANT_LABEL_NO_PVP_COMBAT);
    expect(joinHtml).toContain(VARIANT_LABEL_FRIENDLY_MANA);
    expect(joinHtml).not.toContain(VARIANT_LABEL_NO_INTERACTIVE_SKILLS);
  });
});
