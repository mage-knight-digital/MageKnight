import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  ALL_HEROES,
  EXPANSION_KRANG,
  EXPANSION_LOST_LEGION,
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
  MANA_GREEN,
  MANA_RED,
  MANA_WHITE,
  MAP_SHAPE_OPEN5,
  MAP_SHAPE_PREDEFINED,
  MAP_SHAPE_WEDGE,
  RAMPAGE_VARIANT_DISPLAY_NAMES,
  RAMPAGE_VARIANT_RAMPAGE,
  SCENARIO_CONQUER_AND_HOLD_2P,
  SCENARIO_FIRST_RECONNAISSANCE,
  SCENARIO_SOLO_CONQUEST,
  SCENARIO_VOLKARES_QUEST_1P,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  VARIANT_LABEL_AMBUSH,
  VARIANT_LABEL_RANDOM_CITIES,
} from "@mage-knight/shared";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { ManaSourceOverlay } from "../src/components/GameBoard/ManaSourceOverlay";
import { hexToPixel } from "../src/components/GameBoard/pixi/hexMath";
import {
  HOVER_ENTER_DELAY_MS,
  SCROLL_SUPPRESS_MS,
} from "../src/components/Setup/AdventureStep";
import { HeroIntro } from "../src/components/Setup/HeroPicker";
import { JoinGame } from "../src/components/Setup/JoinGame";
import {
  ScenarioMapPreview,
  buildMapPreviewCaption,
  computeMapPreviewViewBox,
} from "../src/components/Setup/ScenarioMapPreview";
import {
  SETUP_FILTER_HOTSEAT,
  SETUP_FILTER_SOLO,
  SetupScreen,
} from "../src/components/Setup/SetupScreen";
import {
  WEDGE_UPRIGHT_ROTATION_DEG,
  WEDGE_UPRIGHT_ROTATION_RAD,
  buildCanonicalScenarioPreview,
  buildCustomMapPreview,
} from "../src/components/Setup/customMapPreview";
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
  HERO_PROFILE,
  metaFor,
} from "../src/components/Setup/heroMeta";
import {
  VARIANT_CATALOG,
  VARIANT_KEY_AMBUSH,
  VARIANT_KEY_RAMPAGE,
} from "../src/components/Setup/variantCatalog";
import { SCENARIO_MAPS } from "../src/rust/generated/scenarioMaps";
import { createMinimalState, createMockGameContext } from "./helpers/clientStateFixtures";
import { mountInDom, type MountedDom } from "./helpers/domTestHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../src");

function findButton(dom: MountedDom, label: string): HTMLButtonElement {
  const match = dom
    .queryAll("button")
    .find((el) => (el.getAttribute("aria-label") ?? el.textContent)?.startsWith(label));
  if (!match) {
    throw new Error(`No button starting with "${label}"`);
  }
  return match as HTMLButtonElement;
}

function rotatePoint(x: number, y: number, rad: number) {
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);
  return {
    x: Math.round(x * cos - y * sin),
    y: Math.round(x * sin + y * cos),
  };
}

describe("Pass 4 Wave 1: Setup UX, Visual Signature Cards, Cartographic Maps & Unified Source", () => {
  describe("1. Hero signature card metadata, visual preview & 340px zoom lightbox", () => {
    it("documents all 16 canonical signature cards across all 7 heroes (including Wolfhawk Axe Throw and Krang Battle Rage) and fixes Krang variant copy", () => {
      let totalCards = 0;
      const expectedCardIds = {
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
        const profile = HERO_PROFILE[heroId];
        expect(profile.signatureCards.map((c) => c.cardId)).toEqual([...expectedCardIds[heroId]]);
        totalCards += profile.signatureCards.length;
        for (const card of profile.signatureCards) {
          expect(card.cardId.length).toBeGreaterThan(0);
          expect(card.name.length).toBeGreaterThan(0);
          expect(card.replacesLabel.startsWith("Replaces ")).toBe(true);
          expect(card.basicSummary.length).toBeGreaterThan(4);
          expect(card.poweredSummary.length).toBeGreaterThan(6);
        }
      }

      expect(totalCards).toBe(16);
      expect(metaFor(HERO_WOLFHAWK).signatureCards.map((c) => c.cardId)).toContain(CARD_AXE_THROW);
      expect(metaFor(HERO_KRANG).signatureCards.map((c) => c.cardId)).toContain(
        CARD_KRANG_BATTLE_RAGE,
      );

      // Krang expansion catalog copy no longer mentions Arythea's Battle Versatility
      const krangSummary = VARIANT_CATALOG[EXPANSION_KRANG].ledgerSummary;
      expect(krangSummary).toContain("Savage Harvesting");
      expect(krangSummary).toContain("Ruthless Coercion");
      expect(krangSummary).toContain("Battle Rage");
      expect(krangSummary).not.toContain("Battle Versatility");
    });

    it("opens and closes the 340px signature card zoom lightbox via click, Close button, backdrop, and Escape (and works in JoinGame)", () => {
      const dom = mountInDom(<HeroIntro heroId={HERO_WOLFHAWK} isLostLegionEnabled />);
      try {
        expect(dom.happyWindow.document.body.querySelector('[data-testid="signature-card-zoom"]')).toBeNull();

        const axeBtn = dom.query(`[data-testid="signature-card-${CARD_AXE_THROW}"]`) as HTMLButtonElement | null;
        expect(axeBtn).not.toBeNull();
        expect(axeBtn?.textContent).toContain("Axe Throw");
        expect(axeBtn?.textContent).toContain("Replaces Concentration");
        expect(axeBtn?.textContent).toContain("Move 2 or Ranged Attack 1");
        expect(axeBtn?.textContent).toContain("Ranged Attack 3 (+1 Fame per enemy defeated)");

        // Focus card button, click -> opens zoom lightbox portal and moves focus into dialog
        act(() => {
          axeBtn?.focus();
          axeBtn?.click();
        });
        const zoom = dom.happyWindow.document.body.querySelector('[data-testid="signature-card-zoom"]');
        expect(zoom).not.toBeNull();
        expect(zoom?.textContent).toContain("Axe Throw");
        expect(zoom?.textContent).toContain("Ranged Attack 3 (+1 Fame per enemy defeated)");

        // Close button receives initial focus and Tab stays contained inside dialog
        const closeBtn = dom.happyWindow.document.body.querySelector(
          '[data-testid="signature-card-zoom-close"]',
        ) as HTMLButtonElement | null;
        expect(closeBtn).not.toBeNull();
        expect(dom.happyWindow.document.activeElement as unknown).toBe(closeBtn);
        act(() => {
          zoom?.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "Tab", bubbles: true }),
          );
        });
        expect(dom.happyWindow.document.activeElement as unknown).toBe(closeBtn);

        // Close button dismisses lightbox and restores focus to triggering card button
        act(() => closeBtn?.click());
        expect(dom.happyWindow.document.activeElement as unknown).toBe(axeBtn);
        expect(dom.happyWindow.document.body.querySelector('[data-testid="signature-card-zoom"]')).toBeNull();

        // Re-open and dismiss with Escape key
        act(() => axeBtn?.click());
        expect(dom.happyWindow.document.body.querySelector('[data-testid="signature-card-zoom"]')).not.toBeNull();
        act(() => {
          dom.happyWindow.dispatchEvent(
            new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
          );
        });
        expect(dom.happyWindow.document.body.querySelector('[data-testid="signature-card-zoom"]')).toBeNull();

        // Re-open and dismiss via backdrop click
        act(() => axeBtn?.click());
        const backdrop = dom.happyWindow.document.body.querySelector(
          '[data-testid="signature-card-zoom"]',
        ) as HTMLElement | null;
        act(() => backdrop?.click());
        expect(dom.happyWindow.document.body.querySelector('[data-testid="signature-card-zoom"]')).toBeNull();
      } finally {
        dom.unmount();
      }

      // JoinGame reuses HeroIntro with visual signature cards & Basic/Powered summaries
      const joinHtml = renderToStaticMarkup(
        <JoinGame
          serverUrl="http://localhost:3030"
          initialLobby={{
            gameId: "JOIN42",
            scenarioId: SCENARIO_SOLO_CONQUEST,
            playerCount: 2,
            status: "lobby",
            slots: [
              { playerId: "player_0", heroId: HERO_TOVAK, ready: true },
              { playerId: null, heroId: null, ready: false },
            ],
            balancedDevelopment: false,
            randomCities: false,
            ambushVariant: false,
            randomTileOrientation: false,
            pursuitVariant: false,
            enabledExpansions: [EXPANSION_LOST_LEGION],
          }}
          onJoined={() => {}}
          onBackToMenu={() => {}}
        />,
      );
      expect(joinHtml).toContain("setup-sig-card");
      expect(joinHtml).toContain("Battle Versatility");
      expect(joinHtml).toContain("Attack 2, Block 2, or Ranged 1");
    });
  });

  describe("2. Beat II explicit Change adventure back navigation preserving Beat I settings", () => {
    it("returns from Beat II to Beat I via Change adventure button and top-right scenario pill without losing scenario or variant state", () => {
      const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
      try {
        // Configure Beat I: 3 players + Ambush + Random Cities + All Night
        act(() => findButton(dom, "3").click());
        act(() => findButton(dom, VARIANT_LABEL_AMBUSH).click());
        act(() => findButton(dom, VARIANT_LABEL_RANDOM_CITIES).click());
        act(() => findButton(dom, "All Night").click());
        expect(dom.query('[data-testid="variants-active-count"]')?.textContent).toBe("3 active");

        // Advance to Beat II
        act(() => findButton(dom, "Take your seats").click());
        const backBtn = dom.query('[data-testid="muster-back-btn"]') as HTMLButtonElement | null;
        expect(backBtn).not.toBeNull();
        expect(backBtn?.textContent).toContain("Change adventure");

        // Click Change adventure -> back on Beat I with all 3 variants & 3 players preserved
        act(() => backBtn?.click());
        expect(dom.query('[data-testid="variants-active-count"]')?.textContent).toBe("3 active");
        expect(findButton(dom, "3").getAttribute("aria-pressed")).toBe("true");
        expect(findButton(dom, VARIANT_LABEL_AMBUSH).getAttribute("aria-pressed")).toBe("true");
        expect(findButton(dom, VARIANT_LABEL_RANDOM_CITIES).getAttribute("aria-pressed")).toBe("true");
        expect(findButton(dom, "All Night").getAttribute("aria-pressed")).toBe("true");

        // Advance again and return via top-right spine scenario pill
        act(() => findButton(dom, "Take your seats").click());
        const spineScenarioBtn = dom.query(
          '[data-testid="spine-scenario-back-btn"]',
        ) as HTMLButtonElement | null;
        expect(spineScenarioBtn).not.toBeNull();
        expect(spineScenarioBtn?.textContent).toContain("Full Conquest");
        act(() => spineScenarioBtn?.click());
        expect(dom.query('[data-testid="variants-active-count"]')?.textContent).toBe("3 active");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("3. Scenario map preview symmetry, upright Wedge rotation, centered viewBox & cartographic framing", () => {
    it("lays out Solo Conquest as a symmetrical 1-2-3-4-2 upright Wedge and keeps Open 5 free of stray Red City peninsulas", () => {
      const soloTiles = buildCanonicalScenarioPreview(
        MAP_SHAPE_WEDGE,
        SCENARIO_MAPS[SCENARIO_SOLO_CONQUEST],
      );
      expect(soloTiles).toHaveLength(12);

      // Group rotated centers by row baseline Y
      const rows = new Map<number, number[]>();
      for (const tile of soloTiles) {
        const px = hexToPixel(tile.center);
        const rot = rotatePoint(px.x, px.y, WEDGE_UPRIGHT_ROTATION_RAD);
        const list = rows.get(rot.y) ?? [];
        list.push(rot.x);
        rows.set(rot.y, list);
      }
      const rowCounts = [...rows.entries()]
        .sort((a, b) => b[0] - a[0])
        .map(([, xs]) => xs.sort((a, b) => a - b));

      // Exact 1-2-3-4-2 Wedge row counts, each bilaterally symmetrical around x=0
      expect(rowCounts.map((xs) => xs.length)).toEqual([1, 2, 3, 4, 2]);
      for (const xs of rowCounts) {
        const sum = xs.reduce((acc, x) => acc + x, 0);
        expect(Math.abs(sum)).toBeLessThanOrEqual(1);
      }

      // First Reconnaissance also fills Row 3 evenly (4 tiles) and Row 4 symmetrically (2 tiles)
      const reconTiles = buildCanonicalScenarioPreview(
        MAP_SHAPE_WEDGE,
        SCENARIO_MAPS[SCENARIO_FIRST_RECONNAISSANCE],
      );
      const reconRows = new Map<number, number[]>();
      for (const tile of reconTiles) {
        const px = hexToPixel(tile.center);
        const rot = rotatePoint(px.x, px.y, WEDGE_UPRIGHT_ROTATION_RAD);
        const list = reconRows.get(rot.y) ?? [];
        list.push(rot.x);
        reconRows.set(rot.y, list);
      }
      expect(
        [...reconRows.entries()].sort((a, b) => b[0] - a[0]).map(([, xs]) => xs.length),
      ).toEqual([1, 2, 3, 4, 2]);

      // Custom Open 5 (7 CS + 2 Core + 2 Cities) avoids the bottom-right (7,0) Red City peninsula
      const open5Tiles = buildCustomMapPreview(MAP_SHAPE_OPEN5, 7, 2, 2);
      expect(open5Tiles).toHaveLength(12);
      expect(open5Tiles.some((t) => t.center.q === 7 && t.center.r === 0)).toBe(false);
    });

    it("rotates Wedge upright (-19.11deg), keeps Open/Predefined at 0deg, centers viewBox symmetrically, and renders cartographic details", () => {
      const soloTiles = buildCanonicalScenarioPreview(
        MAP_SHAPE_WEDGE,
        SCENARIO_MAPS[SCENARIO_SOLO_CONQUEST],
      );
      const wedgeVb = computeMapPreviewViewBox(soloTiles, MAP_SHAPE_WEDGE);
      expect(wedgeVb.rotationDeg).toBeCloseTo(WEDGE_UPRIGHT_ROTATION_DEG, 4);
      expect(wedgeVb.x + wedgeVb.width / 2).toBeCloseTo(wedgeVb.centerX, 4);
      expect(wedgeVb.y + wedgeVb.height / 2).toBeCloseTo(wedgeVb.centerY, 4);
      // Symmetrical Wedge centers near x=0
      expect(Math.abs(wedgeVb.centerX)).toBeLessThan(1);

      // Predefined Conquer & Hold and Volkare's Quest stay upright 0deg and symmetrically centered
      const conquerVb = computeMapPreviewViewBox(
        SCENARIO_MAPS[SCENARIO_CONQUER_AND_HOLD_2P],
        MAP_SHAPE_PREDEFINED,
      );
      expect(conquerVb.rotationDeg).toBe(0);
      expect(conquerVb.x + conquerVb.width / 2).toBeCloseTo(conquerVb.centerX, 4);
      expect(conquerVb.y + conquerVb.height / 2).toBeCloseTo(conquerVb.centerY, 4);

      const volkareQuestVb = computeMapPreviewViewBox(
        SCENARIO_MAPS[SCENARIO_VOLKARES_QUEST_1P],
        MAP_SHAPE_PREDEFINED,
      );
      expect(volkareQuestVb.rotationDeg).toBe(0);

      // Cartography caption & SVG markers
      expect(buildMapPreviewCaption(soloTiles, MAP_SHAPE_WEDGE)).toEqual({
        shapeLabel: "Wedge",
        tileCount: 12,
        breakdown: "7 Countryside · 2 Core · 2 Cities",
      });

      const html = renderToStaticMarkup(
        <ScenarioMapPreview tiles={soloTiles} mapShape={MAP_SHAPE_WEDGE} />,
      );
      expect(html).toContain('data-testid="map-cartography-caption"');
      expect(html).toContain("Wedge · 12 tiles");
      expect(html).toContain("7 Countryside · 2 Core · 2 Cities");
      expect(html).toContain('data-testid="map-boundary-ray-left"');
      expect(html).toContain('data-testid="map-boundary-ray-right"');
      expect(html).toContain('data-testid="map-ghost-slot"');
      expect(html).toContain('data-testid="map-portal-ring"');
      expect(html.match(/data-testid="map-city-ring"/g)).toHaveLength(2);
    });
  });

  describe("4. Beat I scroll stability, hover-intent suppression & active variant quick-summary chips", () => {
    it("suppresses hover tooltips while scrolling, enforces hover-intent delay, keeps focus/pin instant, and removes variants in 1 click via summary chips", async () => {
      const dom = mountInDom(<SetupScreen scenarioFilter={SETUP_FILTER_HOTSEAT} />);
      try {
        const featureEl = dom.query(".setup-feature")!;
        const rampageRow = dom.query(`[data-variant-row="${VARIANT_KEY_RAMPAGE}"]`)!;
        const ambushRow = dom.query(`[data-variant-row="${VARIANT_KEY_AMBUSH}"]`)!;

        // Hover does not snap open synchronously at 0ms
        act(() => {
          rampageRow.dispatchEvent(
            new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event,
          );
        });
        expect(dom.query('[data-testid="variant-detail-card"]')).toBeNull();

        // Scroll event cancels queued hover-intent and suppresses subsequent hovers
        act(() => {
          featureEl.dispatchEvent(new dom.happyWindow.Event("scroll") as unknown as Event);
          ambushRow.dispatchEvent(
            new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event,
          );
        });
        await act(async () => {
          await new Promise((resolveTimer) => setTimeout(resolveTimer, HOVER_ENTER_DELAY_MS + 25));
        });
        expect(dom.query('[data-testid="variant-detail-card"]')).toBeNull();

        // Once scroll suppression expires, the row entered during suppression recovers cleanly without re-entering
        await act(async () => {
          await new Promise((resolveTimer) =>
            setTimeout(resolveTimer, SCROLL_SUPPRESS_MS + HOVER_ENTER_DELAY_MS + 35),
          );
        });
        expect(dom.query('[data-testid="variant-detail-card"]')?.getAttribute("data-variant-id")).toBe(
          VARIANT_KEY_AMBUSH,
        );

        // Pin click on ? button is instant (0ms)
        const rampagePin = dom.query(
          `[data-testid="variant-rules-btn-${VARIANT_KEY_RAMPAGE}"]`,
        ) as HTMLButtonElement;
        expect(rampagePin.textContent).toBe("?");
        act(() => rampagePin.click());
        expect(dom.query('[data-testid="variant-detail-card"]')?.getAttribute("data-variant-id")).toBe(
          VARIANT_KEY_RAMPAGE,
        );

        // Active Variants Quick-Summary Ribbon renders removable chips
        expect(dom.query('[data-testid="active-variants-ribbon"]')).toBeNull();
        act(() => findButton(dom, RAMPAGE_VARIANT_DISPLAY_NAMES[RAMPAGE_VARIANT_RAMPAGE]).click());
        act(() => findButton(dom, VARIANT_LABEL_AMBUSH).click());

        const ribbon = dom.query('[data-testid="active-variants-ribbon"]');
        expect(ribbon).not.toBeNull();
        const ambushChip = dom.query(
          `[data-testid="active-variant-chip-${VARIANT_KEY_AMBUSH}"]`,
        ) as HTMLButtonElement | null;
        expect(ambushChip).not.toBeNull();
        expect(ambushChip?.getAttribute("role")).toBeNull();
        expect(ambushChip?.parentElement?.getAttribute("role")).toBe("listitem");
        expect(ambushChip?.textContent).toContain(VARIANT_LABEL_AMBUSH);

        // 1-click remove chip disables Ambush immediately while keeping Rampage!
        act(() => ambushChip?.click());
        expect(dom.query(`[data-testid="active-variant-chip-${VARIANT_KEY_AMBUSH}"]`)).toBeNull();
        expect(dom.query(`[data-testid="active-variant-chip-${VARIANT_KEY_RAMPAGE}"]`)).not.toBeNull();
        expect(dom.query('[data-testid="variants-active-count"]')?.textContent).toBe("1 active");
      } finally {
        dom.unmount();
      }

      // CSS scroll-stability invariants (zero dynamic padding-bottom toggle, absolute scroll cue)
      const setupCss = readFileSync(resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"), "utf8");
      expect(setupCss).toContain("padding: clamp(0.5rem, 1.8vh, 1.3rem) 0.55rem 2.8rem 0.25rem;");
      expect(setupCss).not.toContain('.setup-feature[data-can-scroll-down="true"]');
      expect(setupCss).toContain(".setup-feature-wrap::after");
      expect(setupCss).toContain("border-image-width: 8px 12px;");
    });
  });

  describe("5. Unified bold ManaSourceOverlay tray, dense 5-6 dice & dormant states", () => {
    it("marks 5+ dice trays dense, preserves dormant & taken attributes, and eliminates nested altar / Night hue-rotate filters", () => {
      const regularState = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        source: {
          dice: [
            { id: "d0", color: MANA_RED, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d1", color: MANA_GREEN, isDepleted: false, takenByPlayerId: "player_0", isStolenByTactic: false },
            { id: "d2", color: MANA_BLACK, isDepleted: true, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const regularHtml = renderToStaticMarkup(
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(regularState, [])}>
              <ManaSourceOverlay />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>,
      );
      expect(regularHtml).not.toContain('data-dense="true"');
      expect(regularHtml).toContain('data-taken="true"');
      expect(regularHtml).toContain('data-dormant="true"');

      const denseNightState = createMinimalState({
        timeOfDay: TIME_OF_DAY_NIGHT,
        source: {
          dice: [
            { id: "d0", color: MANA_RED, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d1", color: MANA_BLUE, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d2", color: MANA_GREEN, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d3", color: MANA_WHITE, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d4", color: MANA_GOLD, isDepleted: true, takenByPlayerId: null, isStolenByTactic: false },
            { id: "d5", color: MANA_BLACK, isDepleted: false, takenByPlayerId: null, isStolenByTactic: false },
          ],
        },
      });
      const denseHtml = renderToStaticMarkup(
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <GameContext.Provider value={createMockGameContext(denseNightState, [])}>
              <ManaSourceOverlay />
            </GameContext.Provider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>,
      );
      expect(denseHtml).toContain('data-dense="true"');
      expect(denseHtml.match(/data-testid="mana-die"/g)).toHaveLength(6);
      expect(denseHtml.match(/data-testid="mana-die-dormant-badge"/g)).toHaveLength(1);

      const sourceCss = readFileSync(
        resolve(CLIENT_SRC, "components/GameBoard/ManaSourceOverlay.css"),
        "utf8",
      );
      expect(sourceCss).not.toContain("hue-rotate(");
      expect(sourceCss).not.toContain(".mana-source-overlay__dice::before");
      expect(sourceCss).toContain("width: 3.65em;");
      expect(sourceCss).toContain("width: 3.35em;");
      expect(sourceCss).toContain("width: 2.85em;");
      expect(sourceCss).toContain("right: 2px;");
      expect(sourceCss).toContain("bottom: 2px;");

      const pieceCss = readFileSync(
        resolve(CLIENT_SRC, "components/ManaPiece/ManaPiece.css"),
        "utf8",
      );
      expect(pieceCss).toContain("inset: 8.5%;");
      expect(pieceCss).toContain("width: 68%;");
    });
  });

  it("uses Solo Conquest canonical preview on SetupScreen Beat I with upright Wedge framing", () => {
    const html = renderToStaticMarkup(<SetupScreen scenarioFilter={SETUP_FILTER_SOLO} />);
    expect(html).toContain('data-map-shape="wedge"');
    expect(html).toContain("Wedge · 12 tiles");
    expect(html).toContain('data-testid="map-portal-ring"');
  });
});
