import { describe, expect, it } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ALL_MANA_COLORS,
  CARD_MARCH,
  CARD_RAGE,
  MANA_BLACK,
  MANA_BLUE,
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  RECRUIT_SITE_VILLAGE,
  SITE_MAGICAL_GLADE,
  TIME_OF_DAY_DAY,
  getSitePanelInfo,
  type RustEvent,
} from "@mage-knight/shared";
import { MANA_CRYSTAL_ART, UI_ART, UI_CSS_ASSET_VARS } from "../src/assets/ui";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { DamageAssignmentPanel } from "../src/components/Combat/DamageAssignmentPanel";
import { HeroMat } from "../src/components/HeroMat";
import { ManaSourceOverlay } from "../src/components/GameBoard/ManaSourceOverlay";
import { ChoicePlates } from "../src/components/ChoicePlates";
import { getChoiceManaVariant } from "../src/components/ChoicePlates/choicePicture";
import { MainMenu } from "../src/components/Setup/MainMenu";
import { ScenarioMapPreview } from "../src/components/Setup/ScenarioMapPreview";
import { SETUP_SCENARIOS, getSetupScenarioMap } from "../src/components/Setup/SetupScreen";
import { SiteScoutingSections } from "../src/components/SitePanel/SiteScoutingSections";
import { GladeWoundDecision } from "../src/components/Overlays/GladeWoundDecision";
import { PityWoundDecision } from "../src/components/Overlays/PityWoundDecision";
import {
  formatPlayedCardEffect,
  getPlayedCardEffectBadges,
} from "../src/components/Hand/playedCards";
import { PENDING_KIND_PITY_WOUND, type LegalAction } from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";

const noop = () => {};

function collectCssFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      out.push(...collectCssFiles(full));
    } else if (entry.endsWith(".css")) {
      out.push(full);
    }
  }
  return out;
}

describe("Wave 2: Nano Banana UI Art Integration", () => {
  describe("Asset registry & zero CSS base64 inlining", () => {
    it("exports all 16 Wave 2 bespoke assets via static ES imports and CSS custom properties", () => {
      const wave2Keys: ReadonlyArray<keyof typeof UI_ART> = [
        "tableSurfaceDay",
        "tableSurfaceNight",
        "menuCitadelVista",
        "crystalSocketHex",
        "manaCrystalRed",
        "manaCrystalBlue",
        "manaCrystalGreen",
        "manaCrystalWhite",
        "manaCrystalGold",
        "manaCrystalBlack",
        "manaDieBezel",
        "brassCompassRose",
        "playedCardMat",
        "sitePedestalFrame",
        "woundSealMedallion",
        "setupPlaqueFrame",
      ];

      for (const key of wave2Keys) {
        expect(UI_ART[key].length).toBeGreaterThan(0);
        expect(UI_ART[key]).toContain(".webp");
      }

      const uniqueCrystalUrls = new Set(ALL_MANA_COLORS.map((color) => MANA_CRYSTAL_ART[color]));
      expect(uniqueCrystalUrls.size).toBe(ALL_MANA_COLORS.length);

      const cssVarNames = new Set(UI_CSS_ASSET_VARS.map(([name]) => name));
      for (const expectedVar of [
        "--ui-table-day",
        "--ui-table-night",
        "--ui-menu-vista",
        "--ui-crystal-socket",
        "--ui-mana-die-bezel",
        "--ui-brass-compass",
        "--ui-played-card-mat",
        "--ui-site-pedestal",
        "--ui-wound-seal",
        "--ui-setup-plaque",
      ]) {
        expect(cssVarNames.has(expectedVar)).toBe(true);
      }
    });

    it("never hardcodes direct .webp url(...) paths in client CSS and tiles 1024px war-table surfaces", () => {
      const srcRoot = resolve(import.meta.dir, "../src");
      const cssFiles = collectCssFiles(srcRoot);
      expect(cssFiles.length).toBeGreaterThan(5);

      for (const file of cssFiles) {
        const css = readFileSync(file, "utf8");
        expect(css).not.toMatch(/url\([^)]*\.webp/i);
      }

      const indexCss = readFileSync(resolve(srcRoot, "styles/index.css"), "utf8");
      expect(indexCss).toContain("var(--ui-table-day) center / 1024px 1024px repeat");
      expect(indexCss).toContain("var(--ui-table-night) center / 1024px 1024px repeat");

      const setupCss = readFileSync(resolve(srcRoot, "components/Setup/SetupScreen.css"), "utf8");
      expect(setupCss).toContain("var(--ui-setup-plaque)");
      expect(setupCss).toContain("padding: clamp(0.5rem, 1.8vh, 1.3rem) 0.55rem 2.8rem 0.25rem;");

      const siteCss = readFileSync(resolve(srcRoot, "components/SitePanel/SitePanel.css"), "utf8");
      expect(siteCss).toContain("var(--ui-site-pedestal)");
    });
  });

  describe("Main Menu vista & Setup cartographic compass rose", () => {
    it("renders menu-citadel-vista instead of legacy day_board.png on MainMenu", () => {
      const html = renderToStaticMarkup(
        <MainMenu
          onSelectSolo={noop}
          onSelectCreate={noop}
          onSelectJoin={noop}
          onSelectHotseat={noop}
        />,
      );
      expect(html).toContain(UI_ART.menuCitadelVista);
      expect(html).not.toContain("day_board.png");
    });

    it("anchors brass-compass-rose behind ScenarioMapPreview without altering SVG tile <image> count", () => {
      const tiles = getSetupScenarioMap(SETUP_SCENARIOS[0]!.key, 1)!;
      const html = renderToStaticMarkup(<ScenarioMapPreview tiles={tiles} />);
      expect(html).toContain("setup-adventure__compass");
      expect(html).toContain(UI_ART.brassCompassRose);
      expect(html.match(/<image /g)).toHaveLength(tiles.length);
    });
  });

  describe("HeroMat sockets, ManaSource die bezels & Crystal-vs-Die payments", () => {
    it("renders crystal-socket-hex in all 12 HeroMat slots and faceted crystals only in filled slots", () => {
      const player = createMinimalPlayer({
        crystals: { [MANA_RED]: 2, [MANA_BLUE]: 1, [MANA_GREEN]: 0, [MANA_WHITE]: 0 },
      });
      const state = createMinimalState({ players: [player] });
      const html = renderToStaticMarkup(
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(state, [])}>
              <HeroMat />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>,
      );

      expect(html.match(/hero-mat__crystal-socket/g)).toHaveLength(12);
      expect(html.match(/class="hero-mat__crystal"/g)).toHaveLength(3);
      expect(html).toContain(UI_ART.crystalSocketHex);
      expect(html).toContain(MANA_CRYSTAL_ART[MANA_RED]);
      expect(html).toContain(MANA_CRYSTAL_ART[MANA_BLUE]);
      expect(html).not.toContain(MANA_CRYSTAL_ART[MANA_GREEN]);
      expect(html).not.toContain(MANA_CRYSTAL_ART[MANA_WHITE]);
    });

    it("frames ManaSource dice with mana-die-bezel while keeping dormant badges", () => {
      const state = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        source: {
          dice: [
            { id: "d0", color: MANA_RED, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d1", color: MANA_BLACK, isDepleted: true, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const html = renderToStaticMarkup(
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(state, [])}>
              <ManaSourceOverlay />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>,
      );

      expect(html).toContain("mana-piece--die");
      expect(html.match(/mana-piece__bezel/g)).toHaveLength(2);
      expect(html).toContain(UI_ART.manaDieBezelSlim);
      expect(html).toContain('data-testid="mana-die-dormant-badge"');
    });

    it("distinguishes faceted crystals from framed dice and loose tokens on ChoicePlates", () => {
      expect(getChoiceManaVariant("Spend Blue Crystal")).toBe("crystal");
      expect(getChoiceManaVariant("Spend Blue Die")).toBe("die");
      expect(getChoiceManaVariant("Spend Blue Mana")).toBe("token");

      const html = renderToStaticMarkup(
        <ChoicePlates
          question="Pay with"
          plates={[
            { id: "c", text: "Blue crystal" },
            { id: "d", text: "Blue die" },
            { id: "t", text: "Blue mana" },
          ]}
          onSelect={noop}
        />,
      );

      expect(html).toContain('data-variant="crystal"');
      expect(html).toContain(MANA_CRYSTAL_ART[MANA_BLUE]);
      expect(html).toContain('data-variant="die"');
      expect(html).toContain(UI_ART.manaDieBezelSlim);
    });
  });

  describe("Wound seal medallion & SitePanel Services glyph polish", () => {
    it("renders wound-seal-medallion on alert ChoicePlates and Wound decisions", () => {
      const alertHtml = renderToStaticMarkup(
        <ChoicePlates
          question="Who takes the damage?"
          note="5 Physical damage"
          medallionSrc={UI_ART.woundSealMedallion}
          tone="alert"
          plates={[{ id: "hero", text: "Tovak, armor 2" }]}
          onSelect={noop}
        />,
      );
      expect(alertHtml).toContain("choice-plates--alert");
      expect(alertHtml).toContain("choice-plates__medallion");
      expect(alertHtml).toContain(UI_ART.woundSealMedallion);

      const damageState = createMinimalState({ players: [createMinimalPlayer()] });
      const damageDom = mountInDom(
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(damageState, [])}>
            <DamageAssignmentPanel
              enemyName="Orc Marauders"
              heroAction={"EndTurn" as LegalAction}
              unitActions={[]}
              onSendAction={noop}
            />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      try {
        const panel = document.body.querySelector('[data-testid="damage-assignment-panel"]');
        expect(panel?.querySelector(".choice-plates--alert") !== null).toBe(true);
        const medallion = panel?.querySelector("img.choice-plates__medallion");
        expect(medallion?.getAttribute("src")).toBe(UI_ART.woundSealMedallion);
      } finally {
        damageDom.unmount();
      }

      const gladeState = createMinimalState({
        players: [
          createMinimalPlayer({
            pending: {
              kind: "glade_wound_choice",
              label: "",
              options: [],
            },
          }),
        ],
      });
      const gladeHtml = renderToStaticMarkup(
        <OverlayProvider>
          <GameContext.Provider
            value={createMockGameContext(gladeState, [
              { ResolveGladeWound: { choice: "hand" } } as LegalAction,
              { ResolveGladeWound: { choice: "skip" } } as LegalAction,
            ])}
          >
            <GladeWoundDecision />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      expect(gladeHtml).toContain(UI_ART.woundSealMedallion);

      const pityState = createMinimalState({
        players: [
          createMinimalPlayer({
            pending: {
              kind: PENDING_KIND_PITY_WOUND,
              label: "",
              options: [],
            },
          }),
        ],
      });
      const pityHtml = renderToStaticMarkup(
        <OverlayProvider>
          <GameContext.Provider
            value={createMockGameContext(pityState, [
              { ResolvePityWound: { remove_wound: true } } as LegalAction,
              { ResolvePityWound: { remove_wound: false } } as LegalAction,
            ])}
          >
            <PityWoundDecision />
          </GameContext.Provider>
        </OverlayProvider>,
      );
      expect(pityHtml).toContain(UI_ART.woundSealMedallion);
    });

    it("uses mana glyph on Magical Glade Services heading and influence glyph on Village Services", () => {
      const gladeInfo = getSitePanelInfo({ siteType: SITE_MAGICAL_GLADE, isConquered: false })!;
      const gladeHtml = renderToStaticMarkup(
        <SiteScoutingSections
          info={gladeInfo}
          site={{ siteType: SITE_MAGICAL_GLADE, isDestroyed: false }}
          shouldShowSpecial={false}
          recruitableUnits={null}
          canHealNow={false}
          onClose={noop}
        />,
      );
      expect(gladeHtml).toContain("game-icon--mana");
      expect(gladeHtml).not.toContain("game-icon--influence");

      const villageInfo = getSitePanelInfo({ siteType: RECRUIT_SITE_VILLAGE, isConquered: false })!;
      const villageHtml = renderToStaticMarkup(
        <SiteScoutingSections
          info={villageInfo}
          site={{ siteType: RECRUIT_SITE_VILLAGE, isDestroyed: false }}
          shouldShowSpecial={false}
          recruitableUnits={null}
          canHealNow={false}
          onClose={noop}
        />,
      );
      expect(villageHtml).toContain("game-icon--influence");
    });
  });

  describe("Played cards yielded-effect badges", () => {
    it("formats compact yielded-effect labels for basic, powered, elemental, and sideways plays", () => {
      expect(formatPlayedCardEffect("Move 2", "basic")).toBe("+2 Move");
      expect(formatPlayedCardEffect("Attack 4 Fire", "powered")).toBe("+4 Fire Atk");
      expect(formatPlayedCardEffect("Siege Attack 3", "powered")).toBe("+3 Siege");
      expect(formatPlayedCardEffect("Influence 4", "powered")).toBe("+4 Infl");
      expect(formatPlayedCardEffect("Healing 2", "basic")).toBe("+2 Heal");
      expect(formatPlayedCardEffect("Gain Gold Mana", "basic")).toBe("+Gold Mana");
      expect(formatPlayedCardEffect(undefined, { sideways: "block" })).toBe("+1 Block");
      expect(formatPlayedCardEffect(undefined, "basic")).toBeNull();
    });

    it("maps surviving card plays to per-key yielded-effect badges across undos", () => {
      const playerId = "player_0";
      const events = [
        {
          type: "cardPlayed",
          player_id: playerId,
          card_id: CARD_MARCH,
          mode: "basic",
          effect_description: "Move 2",
        },
        {
          type: "cardPlayed",
          player_id: playerId,
          card_id: CARD_RAGE,
          mode: "powered",
          mana_color: MANA_RED,
          effect_description: "Attack 4",
        },
        { type: "undone", player_id: playerId },
        {
          type: "cardPlayed",
          player_id: playerId,
          card_id: CARD_RAGE,
          mode: { sideways: "attack" },
        },
      ] as unknown as RustEvent[];

      const badges = getPlayedCardEffectBadges([CARD_MARCH, CARD_RAGE], events, playerId);
      expect(badges.get(`${CARD_MARCH}-0`)).toBe("+2 Move");
      expect(badges.get(`${CARD_RAGE}-0`)).toBe("+1 Attack");
    });
  });
});
