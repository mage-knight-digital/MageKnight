import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ALL_HEROES,
  BASE_HEROES,
  HERO_ARYTHEA,
  HERO_BRAEVALAR,
  HERO_GOLDYX,
  HERO_KRANG,
  HERO_NOROWAS,
  HERO_TOVAK,
  HERO_WOLFHAWK,
  MANA_BLACK,
  MANA_BLUE,
  MANA_GOLD,
  MANA_RED,
  SITE_GRAVEYARD,
  SITE_HIDDEN_VALLEY,
  SITE_MAGICAL_GLADE,
  SITE_NECROPOLIS,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  UNIT_PEASANTS,
  UNIT_THUGS,
} from "@mage-knight/shared";
import { Container, Sprite } from "pixi.js";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { HeroMat } from "../src/components/HeroMat";
import { ManaSourceOverlay, getDormantDieTooltip } from "../src/components/GameBoard/ManaSourceOverlay";
import { HexTooltip } from "../src/components/HexTooltip";
import { getSiteInteractionIconType } from "../src/components/HexTooltip/SiteTooltipContent";
import { MainMenu } from "../src/components/Setup/MainMenu";
import { HeroIntro } from "../src/components/Setup/HeroPicker";
import { MusterStep } from "../src/components/Setup/MusterStep";
import { MarchReview } from "../src/components/Setup/MarchReview";
import { SETUP_SCENARIOS, getSetupScenarioMap } from "../src/components/Setup/SetupScreen";
import {
  CARD_ARYTHEA_BATTLE_VERSATILITY,
  CARD_ARYTHEA_MANA_PULL,
  CARD_AXE_THROW,
  CARD_BRAEVALAR_DRUIDIC_PATHS,
  CARD_BRAEVALAR_ONE_WITH_THE_LAND,
  CARD_GOLDYX_CRYSTAL_JOY,
  CARD_GOLDYX_WILL_FOCUS,
  CARD_KRANG_BATTLE_RAGE,
  CARD_KRANG_RUTHLESS_COERCION,
  CARD_KRANG_SAVAGE_HARVESTING,
  CARD_NOROWAS_NOBLE_MANNERS,
  CARD_NOROWAS_REJUVENATE,
  CARD_TOVAK_COLD_TOUGHNESS,
  CARD_TOVAK_INSTINCT,
  CARD_WOLFHAWK_SWIFT_REFLEXES,
  CARD_WOLFHAWK_TIRELESSNESS,
  HERO_BASE_ARMOR,
  HERO_BASE_HAND_LIMIT,
  HERO_STARTING_DECK_SIZE,
  metaFor,
} from "../src/components/Setup/heroMeta";
import {
  buildOfferPaneCards,
  computeEffectiveUnitRecruitCost,
  OFFER_PANE_UNITS,
} from "../src/components/OfferView/offerViewModel";
import {
  CARTOGRAPHIC_PALETTE_DAY,
  CARTOGRAPHIC_PALETTE_NIGHT,
  getCartographicPalette,
  renderPathPreview,
  renderReachabilityBoundary,
} from "../src/components/GameBoard/pixi/rendering";
import { BackgroundAtmosphere } from "../src/components/GameBoard/pixi/background/BackgroundAtmosphere";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_CARD_REFRESHING_WALK,
} from "./helpers/clientStateFixtures";
import { createPixiDomHarness } from "./helpers/pixiDomHarness";

const noop = () => {};

describe("Wave 1: Game Identity, Atmosphere, Setup & HUD Craft", () => {
  describe("Pillar 1: Main Menu, Hero Picker profile & March Review", () => {
    it("gives Solo Game primary plaque emphasis on MainMenu", () => {
      const html = renderToStaticMarkup(
        <MainMenu
          onSelectSolo={noop}
          onSelectCreate={noop}
          onSelectJoin={noop}
          onSelectHotseat={noop}
        />,
      );
      expect(html).toContain("setup-menu__choice--primary");
      expect(html).toContain("Solo Game");
      expect(html).toContain("Local Hotseat");
    });

    it("provides canonical mechanical profiles and complete signature cards for every hero", () => {
      const expectedSignatureCards = {
        [HERO_ARYTHEA]: [CARD_ARYTHEA_BATTLE_VERSATILITY, CARD_ARYTHEA_MANA_PULL],
        [HERO_TOVAK]: [CARD_TOVAK_COLD_TOUGHNESS, CARD_TOVAK_INSTINCT],
        [HERO_GOLDYX]: [CARD_GOLDYX_WILL_FOCUS, CARD_GOLDYX_CRYSTAL_JOY],
        [HERO_NOROWAS]: [CARD_NOROWAS_NOBLE_MANNERS, CARD_NOROWAS_REJUVENATE],
        [HERO_WOLFHAWK]: [
          CARD_WOLFHAWK_SWIFT_REFLEXES,
          CARD_WOLFHAWK_TIRELESSNESS,
          CARD_AXE_THROW,
        ],
        [HERO_KRANG]: [
          CARD_KRANG_SAVAGE_HARVESTING,
          CARD_KRANG_RUTHLESS_COERCION,
          CARD_KRANG_BATTLE_RAGE,
        ],
        [HERO_BRAEVALAR]: [CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_BRAEVALAR_DRUIDIC_PATHS],
      } as const;

      for (const heroId of ALL_HEROES) {
        const meta = metaFor(heroId);
        expect(meta.baseArmor).toBe(HERO_BASE_ARMOR);
        expect(meta.handLimit).toBe(HERO_BASE_HAND_LIMIT);
        expect(meta.startingDeckSize).toBe(HERO_STARTING_DECK_SIZE);
        expect(meta.signatureCards.map((c) => c.cardId)).toEqual([...expectedSignatureCards[heroId]]);
        expect(meta.playstyle.length).toBeGreaterThan(20);
      }
    });

    it("separates preview vs chosen hero status and renders the Knight Profile strip", () => {
      const previewHtml = renderToStaticMarkup(
        <HeroIntro heroId={HERO_ARYTHEA} isSeated={false} showSelectionState />,
      );
      expect(previewHtml).toContain("Previewing. Click portrait to choose.");
      expect(previewHtml).toContain("Battle Versatility");
      expect(previewHtml).toContain("Mana Pull");
      expect(previewHtml).toContain("Base armor");
      expect(previewHtml).toContain("Hand limit");

      const chosenHtml = renderToStaticMarkup(
        <HeroIntro heroId={HERO_TOVAK} isSeated showSelectionState />,
      );
      expect(chosenHtml).toContain("Selected: Tovak");
      expect(chosenHtml).toContain("Cold Toughness");

      const unselectedMuster = renderToStaticMarkup(
        <MusterStep
          availableHeroes={BASE_HEROES}
          seats={[null]}
          activeSeatIndex={0}
          allSelected={false}
          onSelectSeat={noop}
          onAssignHero={noop}
          onClearSeat={noop}
          onNext={noop}
        />,
      );
      expect(unselectedMuster).toContain("Previewing");
      expect(unselectedMuster).toContain("Choose Arythea");
      expect(unselectedMuster).not.toContain('class="setup-hex is-shown');

      const seatedMuster = renderToStaticMarkup(
        <MusterStep
          availableHeroes={BASE_HEROES}
          seats={[HERO_ARYTHEA]}
          activeSeatIndex={0}
          allSelected
          onSelectSeat={noop}
          onAssignHero={noop}
          onClearSeat={noop}
          onNext={noop}
        />,
      );
      expect(seatedMuster).toContain("Selected: Arythea");
      expect(seatedMuster).toContain("is-seated");
    });

    it("renders a balanced Expedition Summary on MarchReview", () => {
      const scenario = SETUP_SCENARIOS[0]!;
      const html = renderToStaticMarkup(
        <MarchReview
          scenario={scenario}
          seats={[HERO_ARYTHEA]}
          mapTiles={getSetupScenarioMap(scenario.key, 1)}
          isLaunchable
          onBack={noop}
          onLaunch={noop}
        />,
      );
      expect(html).toContain('data-testid="march-expedition-summary"');
      expect(html).toContain("Expedition summary");
      expect(html).toContain("Battle Versatility, Mana Pull");
      expect(html).toContain("Armor 2, Hand limit 5, 16 cards");
    });
  });

  describe("Pillar 2: HeroMat, ManaSource, HexTooltip & OfferView", () => {
    it("renders explicit Hand Limit, armor/fame tooltips, and distinct filled vs empty crystal sockets", () => {
      const player = createMinimalPlayer({
        hero: HERO_ARYTHEA,
        armor: 2,
        fame: 1,
        handLimit: 5,
        crystals: { red: 2, blue: 0, green: 1, white: 0 },
      });
      const state = createMinimalState({ players: [player] });
      const ctx = createMockGameContext(state, []);

      const html = renderToStaticMarkup(
        <GameContext.Provider value={ctx}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <HeroMat />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>,
      );

      expect(html).toContain('data-testid="hero-mat-hand-limit"');
      expect(html).toContain("Hand limit 5");
      expect(html).toContain("Enemy damage is divided by your Armor");
      expect(html).toContain("Next level at 3 Fame to gain a Skill or Command token.");
      // 3 filled sockets (2 red + 1 green), 9 empty sockets across the 12 crystal slots.
      expect(html.match(/hero-mat__crystal-slot--filled/g)).toHaveLength(3);
      expect(html.match(/hero-mat__crystal-slot--empty/g)).toHaveLength(9);
    });

    it("marks dormant Day-Black and Night-Gold source dice with explicit lock badges and tooltips", () => {
      expect(getDormantDieTooltip(MANA_BLACK, TIME_OF_DAY_DAY)).toBe(
        "Black mana is dormant by day",
      );
      expect(getDormantDieTooltip(MANA_GOLD, TIME_OF_DAY_NIGHT)).toBe(
        "Gold mana is dormant at night",
      );

      const dayState = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        source: {
          dice: [
            { id: "d1", color: MANA_RED, takenByPlayerId: null, isDepleted: false, isStolenByTactic: false },
            { id: "d2", color: MANA_BLACK, takenByPlayerId: null, isDepleted: true, isStolenByTactic: false },
          ],
        },
      });
      const dayHtml = renderToStaticMarkup(
        <GameContext.Provider value={createMockGameContext(dayState, [])}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <ManaSourceOverlay />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>,
      );
      expect(dayHtml).toContain("Black mana is dormant by day");
      expect(dayHtml.match(/data-testid="mana-die-dormant-badge"/g)).toHaveLength(1);

      const nightState = createMinimalState({
        timeOfDay: TIME_OF_DAY_NIGHT,
        source: {
          dice: [
            { id: "d1", color: MANA_BLUE, takenByPlayerId: null, isDepleted: false, isStolenByTactic: false },
            { id: "d2", color: MANA_GOLD, takenByPlayerId: null, isDepleted: true, isStolenByTactic: false },
          ],
        },
      });
      const nightHtml = renderToStaticMarkup(
        <GameContext.Provider value={createMockGameContext(nightState, [])}>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <ManaSourceOverlay />
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>,
      );
      expect(nightHtml).toContain("Gold mana is dormant at night");
      expect(nightHtml.match(/data-testid="mana-die-dormant-badge"/g)).toHaveLength(1);
    });

    it("uses the mana glyph on non-Influence sites and removes middle-dot glue from HexTooltip", () => {
      expect(getSiteInteractionIconType(SITE_MAGICAL_GLADE)).toBe("mana");
      expect(getSiteInteractionIconType(SITE_HIDDEN_VALLEY)).toBe("mana");
      expect(getSiteInteractionIconType(SITE_NECROPOLIS)).toBe("mana");
      expect(getSiteInteractionIconType(SITE_GRAVEYARD)).toBe("mana");
      expect(getSiteInteractionIconType("mine")).toBe("end_turn");
      expect(getSiteInteractionIconType("deep_mine")).toBe("end_turn");
      expect(getSiteInteractionIconType("village")).toBe("influence");

      const gladeHex = {
        coord: { q: 1, r: 0 },
        tileId: "countryside_1" as const,
        terrain: "forest" as const,
        site: {
          siteType: SITE_MAGICAL_GLADE,
          isConquered: false,
          isBurned: false,
          owner: null,
          cityColor: null,
          mineColor: null,
        },
        rampagingEnemies: [],
        enemies: [],
        ruinsToken: null,
        shieldTokens: [],
        hasPortal: false,
      };
      const html = renderToStaticMarkup(
        createElement(HexTooltip, {
          hex: gladeHex,
          coord: gladeHex.coord,
          position: { x: 200, y: 200 },
          isVisible: true,
        }),
      );
      expect(html).toContain("game-icon--mana");
      expect(html).not.toContain("game-icon--influence");
      expect(html).toContain("Space for actions. Right-click for details.");
      expect(html).not.toContain("•");
    });

    it("computes effective unit recruitment cost with Reputation modifier and Monastery AA detail", () => {
      // Peasants base cost 4: rep 0 -> 4, rep +2 (+1 bonus) -> 3, rep -3 (-1 bonus) -> 5, rep -7 -> X-space
      expect(computeEffectiveUnitRecruitCost(UNIT_PEASANTS, 0)).toMatchObject({
        baseCost: 4,
        effectiveCost: 4,
        label: "Cost 4 Influence",
      });
      expect(computeEffectiveUnitRecruitCost(UNIT_PEASANTS, 2)).toMatchObject({
        baseCost: 4,
        effectiveCost: 3,
        label: "3 Influence with rep (base 4)",
      });
      expect(computeEffectiveUnitRecruitCost(UNIT_PEASANTS, -3)).toMatchObject({
        baseCost: 4,
        effectiveCost: 5,
        label: "5 Influence with rep (base 4)",
      });
      expect(computeEffectiveUnitRecruitCost(UNIT_PEASANTS, -7)).toMatchObject({
        isBlockedByXSpace: true,
        label: "Base 4 Influence (reputation X)",
      });

      // Thugs reverse reputation: negative rep makes them cheaper, positive makes them pricier.
      expect(computeEffectiveUnitRecruitCost(UNIT_THUGS, -4)).toMatchObject({
        baseCost: 5,
        effectiveCost: 3,
        label: "3 Influence with rep (base 5)",
      });
      expect(computeEffectiveUnitRecruitCost(UNIT_THUGS, 4)).toMatchObject({
        baseCost: 5,
        effectiveCost: 7,
        label: "7 Influence with rep (base 5)",
      });

      const player = createMinimalPlayer({ reputation: 4 });
      const state = createMinimalState({
        players: [player],
        offers: {
          units: [UNIT_PEASANTS],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK],
        },
      });
      const cards = buildOfferPaneCards(OFFER_PANE_UNITS, state, [], noop);
      expect(cards[0]?.detail).toBe("2 Influence with rep (base 4)");
      expect(cards[1]?.isAction).toBe(true);
      expect(cards[1]?.acquireLabel).toBe("Monastery only");
    });
  });

  describe("Pillar 3: Cartographic Map Overlays & PixiJS Day/Night Sync", () => {
    it("eliminates raw neon debug green and provides distinct Day & Night cartographic palettes", () => {
      const NEON_GREEN = 0x00ff00;
      const day = getCartographicPalette(false);
      const night = getCartographicPalette(true);

      expect(day).toBe(CARTOGRAPHIC_PALETTE_DAY);
      expect(night).toBe(CARTOGRAPHIC_PALETTE_NIGHT);
      for (const value of [...Object.values(day), ...Object.values(night)]) {
        expect(value).not.toBe(NEON_GREEN);
      }
      expect(day.reachableFill).not.toBe(night.reachableFill);
      expect(day.reachableBoundary).not.toBe(night.reachableBoundary);
      expect(day.pathLine).not.toBe(night.pathLine);

      // Verify pathPreview & boundaryOutline render cleanly for both Day and Night without throwing.
      const { layers } = createWorldLayers();
      renderPathPreview(
        layers,
        [
          { q: 0, r: 0 },
          { q: 1, r: 0 },
          { q: 1, r: -1 },
        ],
        false,
        false,
      );
      expect(layers.pathPreview.children).toHaveLength(1);
      renderPathPreview(
        layers,
        [
          { q: 0, r: 0 },
          { q: 1, r: 0 },
        ],
        true,
        true,
      );
      expect(layers.pathPreview.children).toHaveLength(1);

      renderReachabilityBoundary(
        layers,
        [{ hex: { q: 1, r: 0 }, totalCost: 2, isTerminal: false }],
        [],
        { q: 0, r: 0 },
        false,
        true,
      );
      expect(layers.hexOverlays.children.some((c) => c.label === "reachability-boundary")).toBe(
        true,
      );
    });

    it("synchronizes BackgroundAtmosphere immediately with data-time-of-day and setNight", async () => {
      const harness = createPixiDomHarness({ width: 800, height: 600 });
      const prevMutationObserver = globalThis.MutationObserver;
      globalThis.MutationObserver =
        harness.dom.MutationObserver as unknown as typeof MutationObserver;
      try {
        document.documentElement.setAttribute("data-time-of-day", TIME_OF_DAY_NIGHT);
        const bg = new BackgroundAtmosphere({ dustCount: 6 });
        bg.initialize(800, 600);

        const container: Container = bg.getContainer();
        const daySprite = container.getChildByLabel("gradient", true);
        const nightSprite = container.getChildByLabel("gradient-night", true);
        expect(daySprite instanceof Sprite).toBe(true);
        expect(nightSprite instanceof Sprite).toBe(true);
        expect(bg.getNightBlend()).toBe(1);
        expect(nightSprite?.visible).toBe(true);
        expect(nightSprite?.alpha).toBe(1);
        expect(daySprite?.visible).toBe(false);

        bg.setNight(false, { immediate: true });
        expect(bg.getNightBlend()).toBe(0);
        expect(daySprite?.visible).toBe(true);
        expect(nightSprite?.visible).toBe(false);

        // Mutating documentElement data-time-of-day from "day" -> "night" updates BackgroundAtmosphere immediately.
        document.documentElement.setAttribute("data-time-of-day", TIME_OF_DAY_DAY);
        await new Promise((r) => setTimeout(r, 0));
        expect(bg.getTargetNightBlend()).toBe(0);

        document.documentElement.setAttribute("data-time-of-day", TIME_OF_DAY_NIGHT);
        await new Promise((r) => setTimeout(r, 0));
        expect(bg.getTargetNightBlend()).toBe(1);
        expect(bg.getNightBlend()).toBe(1);
        expect(nightSprite?.visible).toBe(true);

        bg.destroy();
      } finally {
        globalThis.MutationObserver = prevMutationObserver;
        document.documentElement.removeAttribute("data-time-of-day");
        await harness.cleanup();
      }
    });
  });

  describe("Pillar 4: Typography Floor & Copy Discipline", () => {
    it("removes uppercase text-transform from CombatPhaseTrack fortification pill", () => {
      const css = readFileSync(
        resolve(import.meta.dir, "../src/components/Combat/CombatPhaseTrack.css"),
        "utf8",
      );
      expect(css).not.toContain("text-transform: uppercase");
    });
  });
});
