import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  EXPANSION_LOST_LEGION,
  HERO_ARYTHEA,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  SCENARIO_FULL_CONQUEST_2P,
  SITE_VOLKARES_CAMP,
  VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE,
  VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED,
  VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM,
  VOLKARE_CAMP_MODE_EXCLUDED,
  getScenarioExpansions,
  isVolkareCampCityReplacementMode,
} from "@mage-knight/shared";
import { CityShieldSummary } from "../../CityShieldSummary/CityShieldSummary";
import { HexTooltip } from "../../HexTooltip";
import { buildSiteActionItems } from "../../SiteActionList/siteActionItems";
import { extractSiteActions } from "../../../rust/selectors/sites";
import { decodeServerMessage } from "../../../rust/decodeServerMessage";
import { LOBBY_STATUS_LOBBY } from "../../../rust/onlineRoomApi";
import { formatAction } from "../../../utils/formatAction";
import { getConqueredCityLeaderId, summarizeCityShields } from "../../../utils/cityShields";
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

describe("Volkare's Camp in Place of a City setup and presentation", () => {
  it("builds GameConfig with volkareCampTile on Conquest scenarios and omits when excluded or unsupported", () => {
    const soloLaunch = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const guaranteed = createGameConfigForSetup(
      1,
      [HERO_WOLFHAWK],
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
      VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED
    );
    expect(guaranteed?.volkareCampTile).toBe(VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED);
    expect(guaranteed?.enabledExpansions).toContain(EXPANSION_LOST_LEGION);
    expect(
      getScenarioExpansions(
        SCENARIO_FULL_CONQUEST_2P,
        [],
        isVolkareCampCityReplacementMode(VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED)
      )
    ).toContain(EXPANSION_LOST_LEGION);

    const excluded = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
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
      VOLKARE_CAMP_MODE_EXCLUDED
    );
    expect(excluded?.volkareCampTile).toBeUndefined();
    expect(excluded?.enabledExpansions ?? []).not.toContain(EXPANSION_LOST_LEGION);

    const wolfhawkExcluded = createGameConfigForSetup(
      1,
      [HERO_WOLFHAWK],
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
      VOLKARE_CAMP_MODE_EXCLUDED
    );
    expect(wolfhawkExcluded).toBeNull();

    const reconLaunch = getSetupScenarioLaunchConfig("standard", 1)!;
    const unsupported = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      reconLaunch,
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
      VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM
    );
    expect(unsupported?.volkareCampTile).toBeUndefined();

    const drillRejected = createGameConfigForSetup(
      1,
      [HERO_ARYTHEA],
      { ...soloLaunch, serverScenario: "exploration_tiny" },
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
      VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE
    );
    expect(drillRejected?.volkareCampTile).toBeUndefined();
  });

  it("renders Volkare's Camp selector in AdventureStep and summary rows in MarchReview, LobbyScreen, and JoinGame", () => {
    const adventureHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={[SOLO_CONQUEST_SCENARIO]}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="solo_conquest"
        scenario={SOLO_CONQUEST_SCENARIO}
        playerCount={1}
        mapTiles={undefined}
        isLaunchable
        volkareCampTile={VOLKARE_CAMP_MODE_CITY_REPLACEMENT_FINAL_CHALLENGE}
        onVolkareCampTileChange={() => {}}
        onSelectScenario={() => {}}
        onPlayerCountChange={() => {}}
        onNext={() => {}}
      />
    );
    expect(adventureHtml).toContain("aria-label=\"Volkare&#x27;s Camp\"");
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="true"[^>]*>Final Challenge<\/button>/);
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="false"[^>]*>Guaranteed<\/button>/);
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="false"[^>]*>Random<\/button>/);
    expect(adventureHtml).toMatch(/<button[^>]*aria-pressed="false"[^>]*>Off<\/button>/);

    const marchHtml = renderToStaticMarkup(
      <MarchReview
        scenario={SOLO_CONQUEST_SCENARIO}
        seats={[HERO_ARYTHEA]}
        mapTiles={undefined}
        volkareCampTile={VOLKARE_CAMP_MODE_CITY_REPLACEMENT_GUARANTEED}
        isLaunchable
        onBack={() => {}}
        onLaunch={() => {}}
      />
    );
    expect(marchHtml).toContain("Volkare&#x27;s Camp");
    expect(marchHtml).toContain("Guaranteed");

    const lobby = {
      gameId: "room-499",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      status: LOBBY_STATUS_LOBBY,
      playerCount: 2,
      volkareCampTile: VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM,
      slots: [
        { playerId: "p0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={lobby}
        myPlayerId="p0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyHtml).toContain("Volkare&#x27;s Camp (Random)");
    expect(lobbyHtml).toContain("Wolfhawk");

    const decoded = decodeServerMessage(JSON.stringify({ type: "lobby_update", lobby }));
    expect(decoded?.type).toBe("lobby_update");
    if (decoded?.type === "lobby_update") {
      expect(decoded.lobby.volkareCampTile).toBe(VOLKARE_CAMP_MODE_CITY_REPLACEMENT_RANDOM);
    }

    const invalidDecoded = decodeServerMessage(
      JSON.stringify({
        type: "lobby_update",
        lobby: { ...lobby, volkareCampTile: "bogus_mode" },
      })
    );
    expect(invalidDecoded).toBeNull();

    const joinHtml = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:3030/ws"
        initialLobby={lobby}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(joinHtml).toContain("Volkare&#x27;s Camp: Random");
    expect(joinHtml).toContain("Wolfhawk");
  });

  it("supports Volkare's Camp shields, wording, pursuit badges, actions, and formatting", () => {
    const campSite = {
      siteType: SITE_VOLKARES_CAMP,
      isConquered: true,
      owner: "p0",
      isDestroyed: false,
    };
    expect(getConqueredCityLeaderId(campSite)).toBe("p0");
    expect(
      summarizeCityShields(campSite, ["p0", "p0", "p1"], [
        { id: "p0", hero: HERO_ARYTHEA },
        { id: "p1", hero: HERO_TOVAK },
      ]).map((e) => ({ playerId: e.playerId, count: e.count, isLeader: e.isLeader }))
    ).toEqual([
      { playerId: "p0", count: 2, isLeader: true },
      { playerId: "p1", count: 1, isLeader: false },
    ]);

    const summaryHtml = renderToStaticMarkup(
      <CityShieldSummary
        site={campSite}
        shieldTokens={["p0", "p0", "p1"]}
        players={[
          { id: "p0", hero: HERO_ARYTHEA },
          { id: "p1", hero: HERO_TOVAK },
        ]}
        variant="panel"
      />
    );
    expect(summaryHtml).toContain("Camp Shields");
    expect(summaryHtml).toContain("owned Keeps (+1 if Leader)");

    const tooltipHtml = renderToStaticMarkup(
      <HexTooltip
        hex={{
          coord: { q: 1, r: 0 },
          tileId: "core_volkare",
          terrain: "hills",
          site: null,
          rampagingEnemies: [],
          enemies: [],
          ruinsToken: null,
          shieldTokens: [],
        }}
        coord={{ q: 1, r: 0 }}
        position={{ x: 100, y: 100 }}
        isVisible
        pursuedByPlayerId="p0"
        players={[{ id: "p0", hero: HERO_ARYTHEA }]}
      />
    );
    expect(tooltipHtml).toContain("Stragglers hunted");
    expect(tooltipHtml).toContain("Arythea");

    const addRegular = "AddRegularUnitToOffer" as const;
    const pursueGreen = { PursueStragglers: { target: "green" as const } };
    const pursueRed = { PursueStragglers: { target: "red" as const } };
    const pursueBoth = { PursueStragglers: { target: "both" as const } };
    const activateGlade = { ActivateMagicalGlade: {} };
    const items = buildSiteActionItems(
      extractSiteActions([addRegular, pursueGreen, pursueRed, pursueBoth, activateGlade])
    );
    expect(items.map((i) => i.label)).toEqual([
      "Add Regular Unit (1 Influence)",
      "Hunt Stragglers: Green",
      "Hunt Stragglers: Red",
      "Hunt Stragglers: Both",
      "Mark magical glade",
    ]);
    const shortcuts = items.map((i) => i.shortcut);
    expect(new Set(shortcuts).size).toBe(shortcuts.length);
    expect(formatAction(addRegular)).toContain("Regular Unit");
    expect(formatAction(pursueBoth)).toContain("Stragglers");
  });
});
