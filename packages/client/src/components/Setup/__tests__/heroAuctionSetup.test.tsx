import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { HERO_ARYTHEA, HERO_TOVAK, VARIANT_LABEL_AUCTION_HEROES } from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { GameContext } from "../../../contexts/GameContext";
import { PlayerEntry } from "../../PlayerList/PlayerEntry";
import { AdventureStep } from "../AdventureStep";
import { HeroAuctionView } from "../HeroAuctionView";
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

describe("Auctioning the Heroes setup and UI", () => {
  it("builds hotseat config with auctionHeroes without pre-locked hero validation and skips solo", () => {
    const launch2p = getSetupScenarioLaunchConfig("full_conquest", 2)!;
    const config = createGameConfigForSetup(
      2,
      [null, null],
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
      undefined,
      false,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      true
    );
    expect(config).not.toBeNull();
    expect(config?.launchMode).toBe("hotseat");
    expect(config?.auctionHeroes).toBe(true);
    expect(config?.heroIds.length).toBe(2);

    const launch1p = getSetupScenarioLaunchConfig("solo_conquest", 1)!;
    const solo = createGameConfigForSetup(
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
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      false,
      true
    );
    expect(solo).not.toBeNull();
    expect(solo?.launchMode).toBe("solo");
    expect(solo?.auctionHeroes).toBeUndefined();
  });

  it("renders auction toggle in AdventureStep and auction summary in MarchReview", () => {
    const advHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={SETUP_SCENARIOS}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        mapTiles={undefined}
        isLaunchable={true}
        auctionHeroes={true}
        onToggleAuctionHeroes={mock(() => {})}
        onSelectScenario={mock(() => {})}
        onPlayerCountChange={mock(() => {})}
        onNext={mock(() => {})}
      />
    );
    expect(advHtml).toContain(VARIANT_LABEL_AUCTION_HEROES);
    const toggleTag = advHtml.match(/<button[^>]*data-testid="toggle-auction-heroes"[^>]*>/)?.[0];
    expect(toggleTag).toBeDefined();
    expect(toggleTag).toContain('aria-pressed="true"');

    const advSubmittingHtml = renderToStaticMarkup(
      <AdventureStep
        scenarios={SETUP_SCENARIOS}
        categoryLabels={SETUP_CATEGORY_LABELS}
        selectedScenarioKey="full_conquest"
        scenario={FULL_CONQUEST_SCENARIO}
        playerCount={2}
        mapTiles={undefined}
        isLaunchable={true}
        auctionHeroes={true}
        isSubmitting={true}
        errorMessage="Room creation failed."
        onToggleAuctionHeroes={mock(() => {})}
        onSelectScenario={mock(() => {})}
        onPlayerCountChange={mock(() => {})}
        onNext={mock(() => {})}
      />
    );
    expect(advSubmittingHtml).toContain('role="alert"');
    expect(advSubmittingHtml).toContain("Room creation failed.");
    const nextButtonTag = advSubmittingHtml.match(
      /<button[^>]*class="[^"]*setup-adventure__next[^"]*"[^>]*>/
    )?.[0];
    expect(nextButtonTag).toBeDefined();
    expect(nextButtonTag).toContain("disabled=");

    const marchHtml = renderToStaticMarkup(
      <MarchReview
        scenario={FULL_CONQUEST_SCENARIO}
        seats={[null, null]}
        mapTiles={undefined}
        auctionHeroes={true}
        isLaunchable={true}
        onBack={mock(() => {})}
        onLaunch={mock(() => {})}
      />
    );
    expect(marchHtml).toContain(VARIANT_LABEL_AUCTION_HEROES);
    expect(marchHtml).toContain("Change adventure");
    expect(marchHtml).toContain("auctioned for Fame");
  });

  it("hides hero picking in LobbyScreen and JoinGame when lobby.auctionHeroes is true", () => {
    const lobby = {
      gameId: "AUC123",
      scenarioId: "full_conquest_2p",
      playerCount: 2,
      status: "lobby" as const,
      auctionHeroes: true,
      slots: [
        { playerId: "player_0", heroId: null, ready: false },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const lobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={lobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={mock(() => {})}
        onLeave={mock(() => {})}
      />
    );
    expect(lobbyHtml).toContain("hero auction starts automatically");
    expect(lobbyHtml).not.toContain("Pick your hero");
    expect(lobbyHtml).not.toContain('aria-label="Heroes"');

    const unbalancedTeamAuctionLobby = {
      gameId: "AUCTM4",
      scenarioId: "blitz_team_conquest_4p",
      playerCount: 4,
      status: "lobby" as const,
      auctionHeroes: true,
      slots: [
        { playerId: "player_0", heroId: null, ready: false, team: "team_a" as const, teamConfirmed: true },
        { playerId: "player_1", heroId: null, ready: false, team: "team_a" as const, teamConfirmed: true },
        { playerId: "player_2", heroId: null, ready: false, team: "team_a" as const, teamConfirmed: false },
        { playerId: "player_3", heroId: null, ready: false, team: "team_b" as const, teamConfirmed: false },
      ],
    };
    const teamLobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={unbalancedTeamAuctionLobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={mock(() => {})}
        onSelectTeam={mock(() => {})}
        onLeave={mock(() => {})}
      />
    );
    expect(teamLobbyHtml).toContain("Waiting for balanced teams (2 vs 2)");
    expect(teamLobbyHtml).not.toContain("to pick a hero");
    expect(teamLobbyHtml).toContain("teams are balanced (2 vs 2), and everyone has confirmed their team");

    const joinHtml = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:3001/ws"
        initialLobby={lobby}
        onJoined={mock(() => {})}
        onBackToMenu={mock(() => {})}
      />
    );
    expect(joinHtml).toContain(VARIANT_LABEL_AUCTION_HEROES);
    expect(joinHtml).not.toContain('aria-label="Heroes"');
    expect(joinHtml).toContain("Join game");
    expect(joinHtml).not.toContain("disabled=");
  });

  it("renders negative Fame with Fame-track wrap tooltip in PlayerEntry", () => {
    const player = createMinimalPlayer({
      id: "player_0",
      hero: HERO_TOVAK,
      fame: -2,
      level: 1,
      armor: 2,
    });
    const html = renderToStaticMarkup(
      <PlayerEntry player={player} isActive={true} isLocalPlayer={true} />
    );
    expect(html).toContain("-2 Fame");
    expect(html).toContain("player-entry__fame--negative");
    expect(html).toContain("track space 118");
  });

  it("renders HeroAuctionView match and raise controls when earlier bidder responds", () => {
    const auction = {
      selectionOrder: ["player_1", "player_0"],
      availableHeroes: [HERO_ARYTHEA, HERO_TOVAK],
      assignments: [],
      subPhase: "bidding" as const,
      pickerId: "player_1",
      nominatedHero: HERO_ARYTHEA,
      highestBidder: "player_0",
      highestBid: 3,
      currentActorId: "player_1",
      minBid: 3,
      canMatch: true,
    };
    const state = createMinimalState({
      phase: "setup",
      players: [
        createMinimalPlayer({ id: "player_0", hero: HERO_TOVAK }),
        createMinimalPlayer({ id: "player_1", hero: HERO_ARYTHEA }),
      ],
      heroAuction: auction,
    });
    const ctx = createMockGameContext(state, [
      { BidHeroAuction: { fame: 3 } },
      { BidHeroAuction: { fame: 4 } },
      "PassHeroAuction",
    ]);
    const html = renderToStaticMarkup(
      <GameContext.Provider value={ctx}>
        <HeroAuctionView state={state} auction={auction} />
      </GameContext.Provider>
    );
    expect(html).toContain("Match (3 Fame)");
    expect(html).toContain("Bid 4 Fame");
    expect(html).toContain("Give Up (Pass)");
    expect(html).toContain("Order #1");
    expect(html).toContain("Order #2");
  });
});
