import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import {
  ENEMY_CENTAUR_OUTRIDERS,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_MONASTERY,
  RECRUIT_SITE_VILLAGE,
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  UNIT_MAGIC_FAMILIARS,
  type SiteOptions,
} from "@mage-knight/shared";
import { HexTooltip } from "../src/components/HexTooltip/HexTooltip";
import { SiteTooltipContent } from "../src/components/HexTooltip/SiteTooltipContent";
import { FreeExploreOverlay, buildFreeExploreModel } from "../src/components/Overlays/FreeExploreOverlay";
import { SiteActionList } from "../src/components/SiteActionList/SiteActionList";
import { SitePanel } from "../src/components/SitePanel/SitePanel";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider, useOverlay } from "../src/contexts/OverlayContext";
import {
  ACTION_SKIP_FREE_EXPLORE,
  ACTION_UNDO,
  PENDING_KIND_FREE_EXPLORE,
  type ClientHexState,
  type ClientPlayer,
  type ClientSite,
  type LegalAction,
} from "../src/rust";
import { extractSiteActions } from "../src/rust/selectors/sites";
import { createMinimalState, createMockGameContext, createWirePlayer } from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

function makeSite(siteType: ClientSite["siteType"], overrides: Partial<ClientSite> = {}): ClientSite {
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

function makeHex(site: ClientSite, overrides: Partial<ClientHexState> = {}): ClientHexState {
  return {
    coord: { q: 1, r: 0 },
    terrain: "plains",
    site,
    enemies: [],
    shieldTokens: [],
    rampagingEnemies: [],
    ...overrides,
  } as ClientHexState;
}

describe("SitePanel and SiteTooltipContent parity after shared siteInfo migration", () => {
  it("shows the guard and relic claim instead of city benefits in both views", () => {
    const views = (isConquered: boolean) => {
      const site = makeSite("city", { isDestroyed: true, isConquered, owner: isConquered ? "player_0" : null });
      const hex = makeHex(site, {
        shieldTokens: isConquered ? ["player_0"] : [],
        enemies: isConquered ? [] : [{ color: "red", isRevealed: false, tokenId: null }],
      });
      return (
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
            <SitePanel isOpen siteOptions={null} hex={hex} onClose={() => {}} timeOfDay={TIME_OF_DAY_NIGHT} />
            <SiteTooltipContent site={site} isAnimating={false} enemies={hex.enemies}
              shieldTokens={hex.shieldTokens} timeOfDay={TIME_OF_DAY_NIGHT} />
          </GameContext.Provider>
        </OverlayProvider>
      );
    };
    const dom = mountInDom(views(false));
    try {
      for (const selector of [".site-panel", ".site-tooltip"]) {
        const text = dom.query(selector)?.textContent;
        expect(text).toContain("Destroyed City");
        expect(text).toContain("2 Move to enter");
        expect(text).toContain("One hero per space");
        expect(text).toContain("red Draconum");
        expect(text).toContain("adjacent, day or night");
        expect(text).toContain("1 relic piece");
        expect(text).not.toContain("Fortified Site");
        expect(text).not.toContain("Assault");
      }
      dom.render(views(true));
      for (const selector of [".site-panel", ".site-tooltip"]) {
        const text = dom.query(selector)?.textContent;
        expect(text).toContain("Relic claimed");
        expect(text).not.toContain("Draconum");
        expect(text).not.toContain("city services");
        expect(text).not.toContain("City Shields");
      }
    } finally {
      dom.unmount();
    }
  });

  it("replaces the liberation notice with active glade effects in both views", () => {
    const state = createMinimalState();
    state.offers.units = [UNIT_MAGIC_FAMILIARS];
    const views = (isConquered: boolean, siteOptions: SiteOptions | null = null) => {
      const site = makeSite(SITE_HIDDEN_VALLEY, { requiresLiberation: true, isConquered });
      return (
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <SitePanel isOpen siteOptions={siteOptions} hex={makeHex(site)} onClose={() => {}} />
            <SiteTooltipContent site={site} isAnimating={false} />
          </GameContext.Provider>
        </OverlayProvider>
      );
    };
    const dom = mountInDom(views(false));
    try {
      for (const selector of [".site-panel", ".site-tooltip"]) {
        expect(dom.query(`${selector}__status`)?.textContent).toBe("Unliberated");
        expect(dom.query(selector)?.textContent).toContain("Artifact + 1 Reputation");
        expect(dom.query(selector)?.textContent).toContain("Location effects locked");
      }
      expect(dom.container.textContent).not.toContain("Healing Essence");
      const arrival = {
        siteType: SITE_HIDDEN_VALLEY, siteName: "Hidden Valley", owner: null,
        isConquered: false, canEnter: false, canInteract: true,
        interactOptions: {
          canHeal: false, canRecruit: true, canBuySpells: false, canBuyAdvancedActions: false,
        },
      };
      dom.render(views(false, arrival));
      expect(dom.query(".site-panel")?.textContent).toContain("Location effects locked");
      expect(dom.query(".site-panel")?.textContent).not.toContain("Recruit Units");
      dom.render(views(true, { ...arrival, isConquered: true }));
      expect(dom.query(".site-panel")?.textContent).toContain("Magic Familiars");
      for (const selector of [".site-panel", ".site-tooltip"]) {
        expect(dom.query(`${selector}__status`)?.textContent).toBe("Liberated");
        expect(dom.query(selector)?.textContent).not.toContain("Guarding faction enemies");
      }
      expect(dom.query(".site-panel")?.textContent).toContain("Healing Essence");
      expect(dom.query(".site-tooltip")?.textContent).toContain("Discard wound");
    } finally {
      dom.unmount();
    }
  });

  it("renders Rules special bullets for all migrated adventure sites in scouting mode", () => {
    const cases: Array<{
      siteType: ClientSite["siteType"];
      expectedName: string;
      expectedRule: string;
      expectedReward: string;
    }> = [
      {
        siteType: "dungeon",
        expectedName: "Dungeon",
        expectedRule: "Night mana rules (no gold, black available)",
        expectedReward: "Spell (gold/black die) or Artifact (color die)",
      },
      {
        siteType: "monster_den",
        expectedName: "Monster Den",
        expectedRule: "Undefeated enemy remains",
        expectedReward: "2 Crystal rolls",
      },
      {
        siteType: "spawning_grounds",
        expectedName: "Spawning Grounds",
        expectedRule: "Undefeated enemies remain",
        expectedReward: "1 Artifact + 3 Crystal rolls",
      },
      {
        siteType: "maze",
        expectedName: "Maze",
        expectedRule: "One unit allowed",
        expectedReward: "Varies by path (2/4/6 Move cost)",
      },
      {
        siteType: "labyrinth",
        expectedName: "Labyrinth",
        expectedRule: "Enemy discarded after combat",
        expectedReward: "Varies by path + Advanced Action",
      },
    ];

    for (const c of cases) {
      const hex = makeHex(makeSite(c.siteType));
      const dom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
            <SitePanel
              isOpen
              siteOptions={null}
              hex={hex}
              onClose={() => {}}
              timeOfDay={TIME_OF_DAY_DAY}
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      try {
        expect(dom.query(".site-panel__name")?.textContent).toBe(c.expectedName);
        expect(dom.container.textContent).toContain("Rules");
        expect(dom.container.textContent).toContain(c.expectedRule);
        expect(dom.container.textContent).toContain(c.expectedReward);
      } finally {
        dom.unmount();
      }
    }
  });

  it("renders unconquered city fortification & Assault rule, and conquered city services", () => {
    const unconqueredHex = makeHex(
      makeSite("city", { cityColor: "green", cityLevel: 9, isConquered: false })
    );
    const domUnconquered = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <SitePanel
            isOpen
            siteOptions={null}
            hex={unconqueredHex}
            onClose={() => {}}
            timeOfDay={TIME_OF_DAY_NIGHT}
          />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      expect(domUnconquered.query(".site-panel__name")?.textContent).toBe("Green City");
      expect(domUnconquered.container.textContent).toContain("Level 9 City garrison");
      expect(domUnconquered.container.textContent).toContain("Fortified Site");
      expect(domUnconquered.container.textContent).toContain("Assault: −1 Reputation");
    } finally {
      domUnconquered.unmount();
    }

    const conqueredHex = makeHex(makeSite("city", { cityColor: "red", isConquered: true }));
    const domConquered = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <SitePanel isOpen siteOptions={null} hex={conqueredHex} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      expect(domConquered.query(".site-panel__name")?.textContent).toBe("Red City");
      expect(domConquered.query(".site-panel__status")?.textContent).toBe("Conquered");
      expect(domConquered.container.textContent).toContain("Full city services available");
    } finally {
      domConquered.unmount();
    }
  });

  it("reports Burned Monastery with no services when isBurned=true and isConquered=false", () => {
    const burnedSite = makeSite(RECRUIT_SITE_MONASTERY, { isBurned: true, isConquered: false });
    const panelDom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <SitePanel isOpen siteOptions={null} hex={makeHex(burnedSite)} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      expect(panelDom.query(".site-panel__name")?.textContent).toBe("Burned Monastery");
      expect(panelDom.container.textContent).toContain("Destroyed");
      expect(panelDom.container.textContent).not.toContain("2 Influence = 1 Healing");
    } finally {
      panelDom.unmount();
    }

    const tooltipDom = mountInDom(
      <SiteTooltipContent site={burnedSite} isAnimating={false} />,
    );
    try {
      expect(tooltipDom.query(".site-tooltip__name")?.textContent).toBe("Burned Monastery");
      expect(tooltipDom.container.textContent).toContain("Destroyed - no services available");
    } finally {
      tooltipDom.unmount();
    }
  });

  it("preserves crystal icon rendering in SiteTooltipContent for crystal sites", () => {
    for (const siteType of ["monster_den", "spawning_grounds", "deep_mine"] as const) {
      const dom = mountInDom(
        <SiteTooltipContent site={makeSite(siteType)} isAnimating={false} />,
      );
      try {
        expect(dom.queryAll(".game-icon").length).toBeGreaterThan(0);
        // Ensure all 4 basic crystal icons are rendered inside the tooltip line
        const crystals = dom.queryAll(".crystal-icon");
        expect(crystals).toHaveLength(4);
      } finally {
        dom.unmount();
      }
    }
  });

  it("wires arrival-mode SitePanel actions and SiteActionList keyboard shortcuts", () => {
    const onClose = mock(() => {});
    const onOpenHealing = mock(() => {});
    const onNavigateToUnitOffer = mock(() => {});

    const siteOptions: SiteOptions = {
      siteType: RECRUIT_SITE_VILLAGE,
      siteName: "Village",
      owner: null,
      isConquered: false,
      canEnter: false,
      canInteract: true,
      interactOptions: {
        canHeal: true,
        healCost: 3,
        canRecruit: true,
        canBuySpells: false,
        canBuyAdvancedActions: false,
      },
    };

    const panelDom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <SitePanel
            isOpen
            siteOptions={siteOptions}
            hex={makeHex(makeSite(RECRUIT_SITE_VILLAGE))}
            onClose={onClose}
            isArrivalMode
            canHealNow
            onOpenHealing={onOpenHealing}
            onNavigateToUnitOffer={onNavigateToUnitOffer}
          />
        </GameContext.Provider>
      </OverlayProvider>,
    );

    try {
      const actionButtons = panelDom.queryAll("button.site-panel__view-offer-link") as HTMLButtonElement[];
      expect(actionButtons.map((b) => b.textContent?.trim())).toEqual([
        "Allocate Healing",
        "View in Offer",
      ]);
      act(() => actionButtons[0]!.click());
      expect(onClose).toHaveBeenCalledTimes(1);
      expect(onOpenHealing).toHaveBeenCalledTimes(1);

      act(() => actionButtons[1]!.click());
      expect(onNavigateToUnitOffer).toHaveBeenCalledTimes(1);

      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      });
      expect(onClose).toHaveBeenCalledTimes(2);
    } finally {
      panelDom.unmount();
    }

    const actions: LegalAction[] = [
      { InteractSite: { healing: 1 } },
      { RecruitUnit: { unit_id: "peasants", offer_index: 0, influence_cost: 4 } },
    ];
    const onSiteAction = mock(() => {});
    const onListClose = mock(() => {});
    const listDom = mountInDom(
      <SiteActionList
        siteInfo={extractSiteActions(actions)}
        position={{ x: 200, y: 200 }}
        onAction={onSiteAction}
        onClose={onListClose}
      />,
    );
    try {
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "h" }));
      });
      expect(onSiteAction).toHaveBeenCalledWith({ kind: "openHealing" });

      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "r" }));
      });
      expect(onSiteAction).toHaveBeenCalledWith({ kind: "openUnitOffer" });

      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "d" }));
      });
      expect(onSiteAction).toHaveBeenCalledWith({ kind: "openDetails" });

      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      });
      expect(onListClose).toHaveBeenCalledTimes(1);
    } finally {
      listDom.unmount();
    }
  });

  it("shows Liberated (Unsealed) and Sealed status with sealing instructions and SealGraveyard action", () => {
    const views = (isConquered: boolean, isSealed: boolean) => {
      const site = makeSite(SITE_GRAVEYARD, {
        requiresLiberation: true,
        isConquered,
        isSealed,
      });
      return (
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
            <SitePanel isOpen siteOptions={null} hex={makeHex(site)} onClose={() => {}} />
            <SiteTooltipContent site={site} isAnimating={false} />
          </GameContext.Provider>
        </OverlayProvider>
      );
    };

    const dom = mountInDom(views(false, false));
    try {
      for (const selector of [".site-panel", ".site-tooltip"]) {
        expect(dom.query(`${selector}__status`)?.textContent).toBe("Unliberated");
        expect(dom.query(selector)?.textContent).toContain("Progressive scenario reward");
        expect(dom.query(selector)?.textContent).not.toContain("Spell + 1 Reputation");
      }
      dom.render(views(true, false));
      for (const selector of [".site-panel", ".site-tooltip"]) {
        expect(dom.query(`${selector}__status`)?.textContent).toBe("Liberated (Unsealed)");
        expect(dom.query(selector)?.textContent).toContain("1 mana");
      }
      dom.render(views(true, true));
      for (const selector of [".site-panel", ".site-tooltip"]) {
        expect(dom.query(`${selector}__status`)?.textContent).toBe("Sealed");
        expect(dom.query(selector)?.textContent).not.toContain("Pay 1 mana");
      }
    } finally {
      dom.unmount();
    }

    const actions: LegalAction[] = [
      { SealGraveyard: { mana_source: { type: "token", color: "black" } } },
      { SealGraveyard: { mana_source: { type: "die", color: "green", dieId: "die_1" } } },
      { SealGraveyard: { mana_source: { type: "die", color: "green", dieId: "die_2" } } },
      { SealGraveyard: { mana_source: { type: "crystal", color: "red" } } },
    ];
    const info = extractSiteActions(actions);
    expect(info.sealGraveyardActions).toHaveLength(4);
    expect(info.hasSiteActions).toBe(true);
    const onSiteAction = mock(() => {});
    const listDom = mountInDom(
      <SiteActionList
        siteInfo={info}
        position={{ x: 100, y: 100 }}
        onAction={onSiteAction}
        onClose={() => {}}
      />
    );
    try {
      expect(listDom.container.textContent).toContain("Seal graveyard (Black token)");
      expect(listDom.container.textContent).toContain("Seal graveyard (Green die #1)");
      expect(listDom.container.textContent).toContain("Seal graveyard (Green die #2)");
      expect(listDom.container.textContent).toContain("Seal graveyard (Red crystal)");
      const firstButton = listDom.query("button");
      expect(firstButton).not.toBeNull();
      act(() => {
        firstButton!.click();
      });
      expect(onSiteAction).toHaveBeenCalledWith({ kind: "legalAction", action: actions[0] });
    } finally {
      listDom.unmount();
    }
  });

  it("renders FreeExploreOverlay non-blockingly and dispatches SkipFreeExplore and Undo", () => {
    function OverlayProbe() {
      const { isOverlayActive } = useOverlay();
      return <span data-testid="overlay-probe">{String(isOverlayActive)}</span>;
    }

    const skipAction: LegalAction = ACTION_SKIP_FREE_EXPLORE;
    const undoAction: LegalAction = ACTION_UNDO;
    const exploreAction: LegalAction = { Explore: { target_center: { q: 3, r: -1 } } };
    const player: ClientPlayer = createWirePlayer({
      pending: {
        kind: PENDING_KIND_FREE_EXPLORE,
        label: "Free explore (2 remaining) — place a tile anywhere or skip",
        options: [],
      },
    });

    const inactive = buildFreeExploreModel(createWirePlayer({ pending: null }), [skipAction]);
    expect(inactive.isActive).toBe(false);
    const inactiveEmpty = buildFreeExploreModel(player, []);
    expect(inactiveEmpty.isActive).toBe(false);

    const active = buildFreeExploreModel(player, [exploreAction, skipAction, undoAction]);
    expect(active.isActive).toBe(true);
    expect(active.skipAction).toBe(skipAction);
    expect(active.undoAction).toBe(undoAction);

    const sendAction = mock(() => {});
    const state = {
      ...createMinimalState(),
      players: [player],
      currentPlayerId: player.id,
      turnOrder: [player.id],
    };
    const ctx = createMockGameContext(state, [exploreAction, skipAction, undoAction], sendAction, {
      myPlayerId: player.id,
    });
    const dom = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <OverlayProbe />
          <FreeExploreOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(dom.query('[data-testid="free-explore-overlay"]')?.textContent).toContain(
        "Free explore (2 remaining)",
      );
      expect(dom.query('[data-testid="overlay-probe"]')?.textContent).toBe("false");

      const skipBtn = dom.query('[data-testid="free-explore-skip-btn"]') as HTMLButtonElement;
      const undoBtn = dom.query('[data-testid="free-explore-undo-btn"]') as HTMLButtonElement;
      act(() => {
        skipBtn.click();
      });
      expect(sendAction).toHaveBeenCalledWith(skipAction, ctx.epoch);
      act(() => {
        undoBtn.click();
      });
      expect(sendAction).toHaveBeenCalledWith(undoAction, ctx.epoch);
    } finally {
      dom.unmount();
    }
  });

  it("shows Ambush once in HexTooltip and SitePanel when hex.hasAmbush is true", () => {
    const baseHex = {
      coord: { q: 2, r: 0 },
      terrain: "plains",
      tileId: "countryside_1",
      site: makeSite(RECRUIT_SITE_KEEP),
      rampagingEnemies: ["orc_marauder"],
      enemies: [{ tokenId: `${ENEMY_CENTAUR_OUTRIDERS}_1`, color: "green", isRevealed: true }],
      ruinsToken: null,
      shieldTokens: [],
    } satisfies ClientHexState;
    const ambushHex = { ...baseHex, hasAmbush: true } satisfies ClientHexState;

    const countBadge = (selector: string) =>
      dom.queryAll(selector).filter((el) => el.textContent?.trim() === "Ambush").length;

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext({ ...createMinimalState(), ambushVariant: false }, [])}>
          <SitePanel isOpen siteOptions={null} hex={baseHex} onClose={() => {}} />
          <HexTooltip
            hex={baseHex}
            coord={baseHex.coord}
            position={{ x: 100, y: 100 }}
            isVisible
            ambushVariant={false}
          />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      // Negative control: no Ambush badge without hasAmbush or ambushVariant.
      expect(countBadge(".site-panel__enemy-trait")).toBe(0);
      expect(countBadge(".enemy-tooltip__ability-name")).toBe(0);

      dom.render(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext({ ...createMinimalState(), ambushVariant: false }, [])}>
            <SitePanel isOpen siteOptions={null} hex={ambushHex} onClose={() => {}} />
            <HexTooltip
              hex={ambushHex}
              coord={ambushHex.coord}
              position={{ x: 100, y: 100 }}
              isVisible
              ambushVariant={false}
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      expect(countBadge(".site-panel__enemy-trait")).toBe(1);
      expect(countBadge(".enemy-tooltip__ability-name")).toBe(1);

      // Even if ambushVariant is also true, Ambush must not duplicate.
      dom.render(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext({ ...createMinimalState(), ambushVariant: true }, [])}>
            <SitePanel isOpen siteOptions={null} hex={ambushHex} onClose={() => {}} />
            <HexTooltip
              hex={ambushHex}
              coord={ambushHex.coord}
              position={{ x: 100, y: 100 }}
              isVisible
              ambushVariant
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      expect(countBadge(".site-panel__enemy-trait")).toBe(1);
      expect(countBadge(".enemy-tooltip__ability-name")).toBe(1);
    } finally {
      dom.unmount();
    }
  });
});
