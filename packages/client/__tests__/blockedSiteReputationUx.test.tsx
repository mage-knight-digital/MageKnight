import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import {
  GAME_PHASE_ROUND,
  HERO_TOVAK,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_MAGE_TOWER,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  ROUND_PHASE_PLAYER_TURNS,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_VOLKARES_CAMP,
  TACTIC_EARLY_BIRD,
  TERRAIN_PLAINS,
  TIME_OF_DAY_NIGHT,
  getSitePanelInfo,
  hexKey,
  narrateRustEvent,
} from "@mage-knight/shared";
import { HeroMat } from "../src/components/HeroMat";
import { SiteActionList } from "../src/components/SiteActionList";
import { BURN_MONASTERY_DETAIL } from "../src/components/SiteActionList/siteActionItems";
import { SitePanel } from "../src/components/SitePanel/SitePanel";
import { TurnActions } from "../src/components/TurnActions";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import type { ClientHexState, ClientPlayer, ClientSite, LegalAction } from "../src/rust";
import {
  BURN_MONASTERY_REP_PENALTY,
  MIN_REPUTATION,
  X_SPACE_REPUTATION,
} from "../src/rust/generated/siteRules";
import {
  extractSiteActions,
  getBlockedSiteInteractionReason,
  getSitePanelBlockedReason,
} from "../src/rust/selectors/sites";
import {
  createMinimalState,
  createMockGameContext,
  createWirePlayer,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const MONASTERY_COORD = { q: 3, r: -7 };

function makeSite(
  siteType: ClientSite["siteType"],
  overrides: Partial<ClientSite> = {},
): ClientSite {
  return {
    siteType,
    owner: null,
    isConquered: false,
    isBurned: false,
    cityColor: null,
    mineColor: null,
    ...overrides,
  };
}

function makeHex(site: ClientSite | null, coord = MONASTERY_COORD): ClientHexState {
  return {
    coord,
    terrain: TERRAIN_PLAINS,
    tileId: "countryside_1",
    site,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
  };
}

function makeBlockedPlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return createWirePlayer({
    hero: HERO_TOVAK,
    position: MONASTERY_COORD,
    reputation: X_SPACE_REPUTATION,
    selectedTactic: TACTIC_EARLY_BIRD,
    siteInteractionBlockedByReputation: true,
    ...overrides,
  });
}

describe("blocked site interaction at X-space reputation (-7)", () => {
  it("formats site-specific blocked reasons only when the engine sets the flag", () => {
    const blocked = makeBlockedPlayer();
    const unblocked = createWirePlayer({ reputation: X_SPACE_REPUTATION + 1 });

    expect(getBlockedSiteInteractionReason(unblocked, makeSite(RECRUIT_SITE_MONASTERY))).toBeNull();
    expect(getBlockedSiteInteractionReason(null, makeSite(RECRUIT_SITE_MONASTERY))).toBeNull();

    const monasteryMsg = getBlockedSiteInteractionReason(blocked, makeSite(RECRUIT_SITE_MONASTERY));
    expect(monasteryMsg).toContain(`${X_SPACE_REPUTATION} (X)`);
    expect(monasteryMsg).toContain("buy healing");
    expect(monasteryMsg).toContain("Direct card/skill healing still works");
    expect(monasteryMsg).toContain("Defeat rampaging enemies or raise reputation");

    const villageMsg = getBlockedSiteInteractionReason(blocked, makeSite(RECRUIT_SITE_VILLAGE));
    expect(villageMsg).toContain("buy healing");
    expect(villageMsg).toContain("Direct card/skill healing still works");

    const keepMsg = getBlockedSiteInteractionReason(
      blocked,
      makeSite(RECRUIT_SITE_KEEP, { isConquered: true, owner: blocked.id }),
    );
    expect(keepMsg).toContain(`${X_SPACE_REPUTATION} (X)`);
    expect(keepMsg).not.toContain("buy healing");

    const towerMsg = getBlockedSiteInteractionReason(
      blocked,
      makeSite(RECRUIT_SITE_MAGE_TOWER, { isConquered: true }),
    );
    expect(towerMsg).toContain(`${X_SPACE_REPUTATION} (X)`);

    const cityMsg = getBlockedSiteInteractionReason(
      blocked,
      makeSite("city", { isConquered: true, cityColor: "blue" }),
    );
    expect(cityMsg).toContain(`${X_SPACE_REPUTATION} (X)`);

    for (const gladeType of [SITE_MAGICAL_GLADE, SITE_HIDDEN_VALLEY] as const) {
      const gladeMsg = getBlockedSiteInteractionReason(blocked, makeSite(gladeType));
      expect(gladeMsg).toContain("recruit units");
      expect(gladeMsg).toContain("Glade mana and end-of-turn Wound removal still work");
    }

    for (const campSite of [
      null,
      makeSite(SITE_VOLKARES_CAMP, { isConquered: true }),
      makeSite(RECRUIT_SITE_MONASTERY, { isBurned: true }),
    ]) {
      const campMsg = getBlockedSiteInteractionReason(blocked, campSite);
      expect(campMsg).toContain("camp");
      expect(campMsg).toContain(`${X_SPACE_REPUTATION} (X)`);
    }
  });

  it("marks -7 as (X) / No interaction on HeroMat without adding clutter above -7", () => {
    const renderHeroMat = (player: ClientPlayer) => {
      const state = createMinimalState({
        phase: GAME_PHASE_ROUND,
        roundPhase: ROUND_PHASE_PLAYER_TURNS,
        timeOfDay: TIME_OF_DAY_NIGHT,
        players: [player],
        currentPlayerId: player.id,
        viewerPlayerId: player.id,
      });
      return (
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(state, ["EndTurn"])}>
              <HeroMat />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      );
    };

    const dom = mountInDom(renderHeroMat(makeBlockedPlayer()));
    try {
      expect(dom.container.textContent).toContain(`reputation ${X_SPACE_REPUTATION} (X)`);
      expect(dom.query('[data-testid="hero-mat-rep-x"]')?.textContent).toBe("No interaction");
      expect(dom.query(".hero-mat__level")?.getAttribute("title")).toContain("unless reputation is ignored");

      dom.render(renderHeroMat(makeBlockedPlayer({
        siteInteractionBlockedByReputation: false,
      })));
      expect(dom.container.textContent).toContain(`reputation ${X_SPACE_REPUTATION} (X)`);
      expect(dom.query('[data-testid="hero-mat-rep-x"]')?.textContent).toBe("Normally blocks interaction");

      dom.render(renderHeroMat(makeBlockedPlayer({
        reputation: X_SPACE_REPUTATION + 1,
        siteInteractionBlockedByReputation: false,
      })));
      expect(dom.container.textContent).toContain(`reputation ${X_SPACE_REPUTATION + 1}`);
      expect(dom.container.textContent).not.toContain("(X)");
      expect(dom.query('[data-testid="hero-mat-rep-x"]')).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("shows blocked reason and BurnMonastery warning in TurnActions on a blocked Monastery", () => {
    const player = makeBlockedPlayer();
    const state = createMinimalState({
      phase: GAME_PHASE_ROUND,
      roundPhase: ROUND_PHASE_PLAYER_TURNS,
      timeOfDay: TIME_OF_DAY_NIGHT,
      round: 2,
      players: [player],
      currentPlayerId: player.id,
      viewerPlayerId: player.id,
      map: {
        ...createMinimalState().map,
        hexes: { [hexKey(MONASTERY_COORD)]: makeHex(makeSite(RECRUIT_SITE_MONASTERY)) },
      },
    });
    const actions: LegalAction[] = ["BurnMonastery", "EndTurn"];

    const dom = mountInDom(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider value={createMockGameContext(state, actions)}>
            <TurnActions />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    try {
      const note = dom.query('[data-testid="blocked-site-interaction-note"]');
      expect(note?.textContent).toContain("buy healing");
      expect(note?.textContent).toContain("Direct card/skill healing still works");
      expect(dom.query('[data-testid="move-detail-burn"]')?.textContent).toBe(BURN_MONASTERY_DETAIL);
      expect(BURN_MONASTERY_DETAIL).toContain(`−${BURN_MONASTERY_REP_PENALTY} Reputation`);
      expect(BURN_MONASTERY_DETAIL).toContain(`clamped at ${MIN_REPUTATION}`);
      expect(BURN_MONASTERY_DETAIL).toContain("even if defeated");
      expect(BURN_MONASTERY_DETAIL).toContain("unburned");
      expect(BURN_MONASTERY_DETAIL).toContain("except Bonds of Loyalty");
    } finally {
      dom.unmount();
    }
  });

  it("shows blocked reason in TurnActions on a blocked Village and hides it when unblocked or burned", () => {
    const renderAtSite = (site: ClientSite, playerOverrides: Partial<ClientPlayer> = {}) => {
      const player = makeBlockedPlayer(playerOverrides);
      const state = createMinimalState({
        phase: GAME_PHASE_ROUND,
        roundPhase: ROUND_PHASE_PLAYER_TURNS,
        players: [player],
        currentPlayerId: player.id,
        viewerPlayerId: player.id,
        map: {
          ...createMinimalState().map,
          hexes: { [hexKey(MONASTERY_COORD)]: makeHex(site) },
        },
      });
      return (
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(state, ["EndTurn"])}>
              <TurnActions />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      );
    };

    const dom = mountInDom(renderAtSite(makeSite(RECRUIT_SITE_VILLAGE)));
    try {
      expect(dom.query('[data-testid="blocked-site-interaction-note"]')?.textContent).toContain(
        `${X_SPACE_REPUTATION} (X)`,
      );

      dom.render(
        renderAtSite(makeSite(RECRUIT_SITE_VILLAGE), {
          reputation: X_SPACE_REPUTATION + 1,
          siteInteractionBlockedByReputation: false,
        }),
      );
      expect(dom.query('[data-testid="blocked-site-interaction-note"]')).toBeNull();

      dom.render(
        renderAtSite(makeSite(RECRUIT_SITE_MONASTERY, { isBurned: true }), {
          siteInteractionBlockedByReputation: true,
        }),
      );
      expect(dom.query('[data-testid="blocked-site-interaction-note"]')?.textContent).toContain(
        "camp",
      );
      expect(dom.query('[data-testid="blocked-site-interaction-note"]')?.textContent).not.toContain(
        "buy healing",
      );

      dom.render(
        renderAtSite(makeSite(RECRUIT_SITE_MONASTERY, { isBurned: true }), {
          siteInteractionBlockedByReputation: false,
        }),
      );
      expect(dom.query('[data-testid="blocked-site-interaction-note"]')).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("renders blocked note in SiteActionList even with no legal site actions and shows BurnMonastery detail", () => {
    const blockedMsg = getBlockedSiteInteractionReason(
      makeBlockedPlayer(),
      makeSite(RECRUIT_SITE_VILLAGE),
    );
    const onAction = mock(() => {});
    const dom = mountInDom(
      <SiteActionList
        siteInfo={extractSiteActions(["EndTurn"])}
        blockedReason={blockedMsg}
        position={{ x: 100, y: 100 }}
        onAction={onAction}
        onClose={() => {}}
      />,
    );
    try {
      expect(dom.query('[data-testid="site-action-list-blocked-note"]')?.textContent).toBe(
        blockedMsg ?? undefined,
      );
      expect(dom.container.textContent).toContain("Read about this site");

      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "d" }));
      });
      expect(onAction).toHaveBeenCalledWith({ kind: "openDetails" });

      const monasteryMsg = getBlockedSiteInteractionReason(
        makeBlockedPlayer(),
        makeSite(RECRUIT_SITE_MONASTERY),
      );
      dom.render(
        <SiteActionList
          siteInfo={extractSiteActions(["BurnMonastery"])}
          blockedReason={monasteryMsg}
          position={{ x: 100, y: 100 }}
          onAction={onAction}
          onClose={() => {}}
        />,
      );
      expect(dom.query('[data-testid="site-action-detail-burn"]')?.textContent).toBe(
        BURN_MONASTERY_DETAIL,
      );
    } finally {
      dom.unmount();
    }
  });

  it("shows blocked restriction in SitePanel only when blockedInteractionReason is supplied", () => {
    const blockedMsg = getBlockedSiteInteractionReason(
      makeBlockedPlayer(),
      makeSite(RECRUIT_SITE_MONASTERY),
    );
    const renderPanel = (reason: string | null) => (
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <SitePanel
            isOpen
            siteOptions={null}
            hex={makeHex(makeSite(RECRUIT_SITE_MONASTERY))}
            onClose={() => {}}
            blockedInteractionReason={reason}
          />
        </GameContext.Provider>
      </OverlayProvider>
    );

    const dom = mountInDom(renderPanel(blockedMsg));
    try {
      const restriction = dom.query('[data-testid="site-panel-blocked-reason"]');
      expect(restriction?.textContent).toContain("Interaction unavailable");
      expect(restriction?.textContent).toContain(blockedMsg ?? "");
      expect(dom.container.textContent).toContain("Interaction unavailable at current reputation");

      dom.render(renderPanel(null));
      expect(dom.query('[data-testid="site-panel-blocked-reason"]')).toBeNull();
      expect(dom.container.textContent).toContain("Scouting mode - move here to interact");
    } finally {
      dom.unmount();
    }

    // Scouting a different hex while standing on a blocked site must not surface the banner.
    expect(
      getSitePanelBlockedReason({ q: 0, r: 0 }, MONASTERY_COORD, blockedMsg),
    ).toBeNull();
    expect(
      getSitePanelBlockedReason(MONASTERY_COORD, MONASTERY_COORD, blockedMsg),
    ).toBe(blockedMsg);
  });

  it("aligns shared Monastery panel copy and BurnMonastery event narration with engine rules", () => {
    const info = getSitePanelInfo({ siteType: RECRUIT_SITE_MONASTERY, isConquered: false });
    const burnSection = info?.sections?.find((s) => s.title === "Burning a Monastery");
    const burnText = burnSection?.body.join(" ") ?? "";
    expect(burnText).toContain(`immediately lose ${BURN_MONASTERY_REP_PENALTY} Reputation`);
    expect(burnText).toContain("clamped at −7");
    expect(burnText).toContain("even if you fail");
    expect(burnText).toContain("remains unburned");
    expect(burnText).toContain("Bonds of Loyalty");

    const narration = narrateRustEvent(
      { type: "actionTaken", player_id: "p0", action_type: "BurnMonastery" } as Parameters<typeof narrateRustEvent>[0],
      [{ id: "p0", hero: HERO_TOVAK }],
    );
    expect(narration?.text).toContain("attempted to burn the monastery!");
  });
});
