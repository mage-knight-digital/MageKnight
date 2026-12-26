import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  MAGICAL_SEALS_HEAVY,
  MAGICAL_SEALS_MILD,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_COOPERATION_2P,
  narrateRustEvent,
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
import { PlayerEntry } from "../../PlayerList/PlayerEntry";
import { extractMagicalSealActions } from "../../../rust/legalActionUtils";
import { formatAction } from "../../../utils/formatAction";
import type { ClientPlayer, LegalAction } from "../../../rust/types";

const FULL_CONQUEST_SCENARIO = SETUP_SCENARIOS.find((s) => s.key === "full_conquest")!;

describe("Magical Seals setup & client helpers (#503)", () => {
  it("sets magicalSeals on competitive multiplayer configs and omits it for solo/coop", () => {
    const mpLaunch = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    const mildCfg = createGameConfigForSetup(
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
      MAGICAL_SEALS_MILD
    );
    expect(mildCfg?.magicalSeals).toBe(MAGICAL_SEALS_MILD);

    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const soloCfg = createGameConfigForSetup(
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
      MAGICAL_SEALS_HEAVY
    );
    expect(soloCfg?.magicalSeals).toBeUndefined();

    const coopLaunch = {
      ...mpLaunch,
      scenarioId: SCENARIO_FULL_COOPERATION_2P,
    };
    const coopCfg = createGameConfigForSetup(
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
      MAGICAL_SEALS_MILD
    );
    expect(coopCfg?.magicalSeals).toBeUndefined();
  });

  it("renders Off / Mild / Heavy selector in AdventureStep only when supported", () => {
    const supportedHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        isLaunchable
        magicalSeals={MAGICAL_SEALS_HEAVY}
        supportsMagicalSeals
        onMagicalSealsChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(supportedHtml).toContain("Magical Seals");
    expect(supportedHtml).toContain(">Off</button>");
    expect(supportedHtml).toContain(">Mild</button>");
    expect(supportedHtml).toContain(">Heavy</button>");

    const hiddenHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        isLaunchable
        supportsMagicalSeals={false}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(hiddenHtml).not.toContain("Magical Seals");

    const errorHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[FULL_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        isLaunchable={false}
        magicalSeals={MAGICAL_SEALS_MILD}
        supportsMagicalSeals
        magicalSealsError="Magical Seals (Mild) caps starting Fame at 7, which is incompatible with starting level 3."
        onMagicalSealsChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(errorHtml).toContain('role="alert"');
    expect(errorHtml).toContain("incompatible with starting level 3");

    // Incompatible (startingLevel, magicalSeals) returns null; compatible returns config; Lost Relic omits seals.
    const mpLaunch = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    expect(
      createGameConfigForSetup(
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
        { startingLevel: 3 },
        MAGICAL_SEALS_MILD
      )
    ).toBeNull();
    expect(
      createGameConfigForSetup(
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
        { startingLevel: 2 },
        MAGICAL_SEALS_HEAVY
      )
    ).toBeNull();
    const compatCfg = createGameConfigForSetup(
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
      { startingLevel: 2 },
      MAGICAL_SEALS_MILD
    );
    expect(compatCfg?.magicalSeals).toBe(MAGICAL_SEALS_MILD);
    expect(compatCfg?.higherLevelStart?.startingLevel).toBe(2);

    const lostRelicLaunch = getSetupScenarioLaunchConfig("lost_relic_competitive", 2)!;
    const lostRelicCfg = createGameConfigForSetup(
      2,
      ["arythea", "tovak"],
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
      MAGICAL_SEALS_MILD
    );
    expect(lostRelicCfg?.magicalSeals).toBeUndefined();
  });

  it("displays active Magical Seals variant in MarchReview and LobbyScreen", () => {
    const marchHtml = renderToStaticMarkup(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={["arythea", "tovak"]}
        mapTiles={undefined}
        magicalSeals={MAGICAL_SEALS_MILD}
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    expect(marchHtml).toContain("Magical Seals (Mild)");

    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          gameId: "ROOM1",
          scenarioId: SCENARIO_FULL_CONQUEST_2P,
          playerCount: 2,
          status: "lobby",
          slots: [
            { playerId: "player_0", heroId: "arythea", ready: false },
            { playerId: null, heroId: null, ready: false },
          ],
          magicalSeals: MAGICAL_SEALS_HEAVY,
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyHtml).toContain("Magical Seals (Heavy)");
  });

  it("extracts, formats, and narrates Magical Seal removal and displays capped Fame", () => {
    const removeAction: LegalAction = {
      RemoveMagicalSeal: { row: 3, mana_color: "red" },
    };
    const extracted = extractMagicalSealActions(["EndTurn", removeAction]);
    expect(extracted).toEqual([
      { row: 3, manaColor: "red", action: removeAction },
    ]);
    expect(formatAction(removeAction)).toBe("Break seal on row 3 (Red mana)");

    const narrated = narrateRustEvent(
      { type: "magicalSealRemoved", player_id: "player_0", row: 3, mana_color: "red" },
      [{ id: "player_0", hero: "arythea" }]
    );
    expect(narrated?.text).toContain("broke the Magical Seal on row 3 (red mana)");

    const player = {
      id: "player_0",
      hero: "arythea",
      level: 2,
      fame: 7,
      armor: 3,
      movePoints: 0,
      influencePoints: 0,
      roundOrderTokenFlipped: false,
    } as unknown as ClientPlayer;
    const cappedHtml = renderToStaticMarkup(
      <PlayerEntry player={player} isActive isLocalPlayer fameCap={7} />
    );
    expect(cappedHtml).toContain("7 Fame (capped at 7)");

    const uncappedHtml = renderToStaticMarkup(
      <PlayerEntry player={player} isActive isLocalPlayer fameCap={20} />
    );
    expect(uncappedHtml).not.toContain("capped at");
  });
});
