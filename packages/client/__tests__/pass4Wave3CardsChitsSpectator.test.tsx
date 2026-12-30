import { beforeAll, describe, expect, it, spyOn } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, Graphics, Rectangle, Texture } from "pixi.js";
import {
  ABILITY_ARCANE_IMMUNITY,
  ABILITY_BRUTAL,
  ABILITY_DEFEND,
  ABILITY_FORTIFIED,
  ABILITY_PARALYZE,
  ABILITY_POISON,
  ABILITY_SWIFT,
  CARD_MARCH,
  CARD_RAGE,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ENEMY_SHADOW,
  HERO_ARYTHEA,
  HERO_TOVAK,
  RESIST_FIRE,
  RESIST_ICE,
  TACTIC_EARLY_BIRD,
  TACTIC_RETHINK,
  TIME_OF_DAY_DAY,
  humanizeEffectDescription,
  narrateRustEvent,
  type RustEvent,
} from "@mage-knight/shared";
import { getCardBackUrl } from "../src/assets/assetPaths";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CardInteractionProvider, UnifiedCardMenu, useCardInteraction } from "../src/components/CardInteraction";
import {
  CARD_INTERACTION_OPEN_MENU,
  CARD_INTERACTION_STATE_IDLE,
} from "../src/components/CardInteraction/types";
import {
  PixiEnemyCard,
  estimateEnemyPlateHeight,
  estimateTraitPillWidth,
  getTraitWellWidth,
  type EnemyCardData,
} from "../src/components/Combat/PixiEnemyCard";
import {
  DECORATION_REVEAL_START_PROGRESS,
  LAY_DOWN_DURATION_MS,
  PixiPlayArea,
} from "../src/components/Hand/PixiPlayArea";
import { PlayerHand } from "../src/components/Hand/PlayerHand";
import { formatPlayedCardEffect } from "../src/components/Hand/playedCards";
import { TurnActions } from "../src/components/TurnActions/TurnActions";
import {
  SPECTATOR_VIEW_MY_HAND,
  SPECTATOR_VIEW_WATCHING,
  TurnSpectatorDock,
  resolveSpectatorContext,
} from "../src/components/WaitingOverlay";
import * as audioManager from "../src/utils/audioManager";
import { SPRITE_INSET_FRACTION, loadAtlas, resetAtlasCache } from "../src/utils/cardAtlas";
import {
  disposeAllTextures,
  getCachedCardTexture,
  getCardTexture,
} from "../src/utils/pixiTextureLoader";
import {
  CARD_CORNER_RADIUS_FRACTION,
  disposeRoundedCardTextures,
  getRoundedCardTexture,
  getRoundedCardTextureCacheSize,
} from "../src/utils/roundedCardTexture";
import { CARD_ARYTHEA_BATTLE_VERSATILITY } from "../src/components/Setup/heroMeta";
import {
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_SUB_PHASE_BLOCK,
  type CardId,
  type LegalAction,
} from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "./helpers/pixiDomHarness";

const CLIENT_SRC = resolve(import.meta.dir, "../src");
const TEST_CARD_MANA_DRAW = "mana_draw" as CardId;
const TEST_CARD_IMPROVISATION = "improvisation" as CardId;

function collectGraphicsColors(root: Container): number[] {
  const colors: number[] = [];
  const visit = (node: Container) => {
    if (node instanceof Graphics) {
      for (const instruction of node.context.instructions) {
        const data = instruction.data as
          | { readonly style?: { readonly color?: number } }
          | undefined;
        if (typeof data?.style?.color === "number") {
          colors.push(data.style.color);
        }
      }
    }
    for (const child of node.children) {
      if (child instanceof Container) {
        visit(child);
      }
    }
  };
  visit(root);
  return colors;
}

describe("Pass 4 Wave 3: Card Framing, War-Chits, Zero-Gap Play Motion, Choice SFX & Turn Spectator", () => {
  beforeAll(async () => {
    if (!getYoga()) {
      await new LayoutSystem().init({
        layout: {
          autoUpdate: false,
          enableDebug: false,
          debugModificationCount: 50,
          throttle: 100,
        },
      });
    }
  });

  describe("1. Card framing overhaul, 2% inset, rounded texture cache, enum humanization & polishes", () => {
    it("uses 0.02 sprite inset, points getCardBackUrl to atlas/cards/card_back.jpg, and replaces white borders across CSS & Pixi", () => {
      expect(SPRITE_INSET_FRACTION).toBe(0.02);
      expect(CARD_CORNER_RADIUS_FRACTION).toBe(0.046);
      expect(getCardBackUrl()).toContain("atlas/cards/card_back.jpg");

      const handSrc = readFileSync(
        resolve(CLIENT_SRC, "components/Hand/PixiFloatingHand.tsx"),
        "utf8",
      );
      expect(handSrc).not.toContain("0xf6f4d6");
      expect(handSrc).toContain("card-frame-staged");

      const tacticCss = readFileSync(
        resolve(CLIENT_SRC, "components/Hand/TacticRow.css"),
        "utf8",
      );
      expect(tacticCss).not.toContain("0 0 0 2px var(--text-primary)");
      expect(tacticCss).toContain("var(--brass-trim)");

      const unitCss = readFileSync(resolve(CLIENT_SRC, "components/Hand/UnitRow.css"), "utf8");
      expect(unitCss).not.toContain("0 0 0 2px var(--text-primary)");
      expect(unitCss).toContain("var(--brass-trim)");

      const iconCss = readFileSync(resolve(CLIENT_SRC, "components/Icons/GameIcon.css"), "utf8");
      expect(iconCss).toContain(".game-icon--defend .game-icon__emblem");
      expect(iconCss).toContain("brightness(1.12)");

      const adventureSrc = readFileSync(
        resolve(CLIENT_SRC, "components/Setup/AdventureStep.tsx"),
        "utf8",
      );
      expect(adventureSrc).toContain("setup-button setup-button--ghost setup-custom-map__reset");
    });

    it("caches rounded card textures when Canvas 2D is available and disposes cleanly via disposeAllTextures", async () => {
      disposeRoundedCardTextures();
      expect(getRoundedCardTextureCacheSize()).toBe(0);

      // Headless Texture.WHITE has no HTMLImageElement/Canvas drawable -> clean null fallback
      expect(getRoundedCardTexture("card:headless", Texture.WHITE)).toBeNull();
      expect(getRoundedCardTextureCacheSize()).toBe(0);

      // When a real Canvas drawable and 2D clip context exist, caches once and disposes cleanly
      const domHarness = createPixiDomHarness();
      const fakeDrawable = document.createElement("canvas");
      fakeDrawable.width = 200;
      fakeDrawable.height = 280;
      const origCreateElement = document.createElement.bind(document);
      const createSpy = spyOn(document, "createElement").mockImplementation(((tag: string) => {
        if (tag === "canvas") {
          const el = origCreateElement("canvas") as HTMLCanvasElement;
          el.getContext = (() => ({
            save: () => {},
            restore: () => {},
            beginPath: () => {},
            moveTo: () => {},
            lineTo: () => {},
            quadraticCurveTo: () => {},
            closePath: () => {},
            clip: () => {},
            drawImage: () => {},
            imageSmoothingEnabled: true,
            imageSmoothingQuality: "high",
          })) as unknown as HTMLCanvasElement["getContext"];
          return el;
        }
        return origCreateElement(tag);
      }) as typeof document.createElement);

      const mockTex = new Texture({
        source: Texture.WHITE.source,
        frame: new Rectangle(0, 0, 200, 280),
      });
      const origResource = mockTex.source.resource;
      (mockTex.source as { resource: unknown }).resource = fakeDrawable;

      try {
        const first = getRoundedCardTexture("card:test_march", mockTex, {
          sx: 4,
          sy: 6,
          sw: 192,
          sh: 268,
        });
        expect(first).not.toBeNull();
        expect(getRoundedCardTextureCacheSize()).toBe(1);

        const second = getRoundedCardTexture("card:test_march", mockTex);
        expect(second).toBe(first);
        expect(getRoundedCardTextureCacheSize()).toBe(1);

        disposeAllTextures();
        expect(getRoundedCardTextureCacheSize()).toBe(0);
      } finally {
        (mockTex.source as { resource: unknown }).resource = origResource;
        createSpy.mockRestore();
        mockTex.destroy(false);
        await domHarness.cleanup();
      }
    });

    it("humanizes raw RuleOverride engine enum strings across ActivityFeed narration and PixiPlayArea effect pills", () => {
      expect(humanizeEffectDescription("ExtraSourceDie")).toBe("+1 Source Die");
      expect(humanizeEffectDescription("BlackAsAnyColor")).toBe("Black as Any");
      expect(humanizeEffectDescription("GoldAsBlack")).toBe("Gold as Black");
      expect(humanizeEffectDescription("IgnoreRampagingProvoke")).toBe("No Provoke");

      expect(formatPlayedCardEffect("ExtraSourceDie", "basic")).toBe("+1 Source Die");
      expect(formatPlayedCardEffect("BlackAsAnyColor", "powered")).toBe("Black as Any");

      const narrated = narrateRustEvent(
        {
          type: "cardPlayed",
          player_id: "player_0",
          card_id: TEST_CARD_MANA_DRAW,
          mode: "basic",
          effect_description: "ExtraSourceDie",
        } as unknown as RustEvent,
        [{ id: "player_0", hero: HERO_ARYTHEA }],
      );
      expect(narrated?.text).toBe("Arythea played Mana Draw for +1 Source Die");
      expect(narrated?.text).not.toContain("ExtraSourceDie");
    });
  });

  describe("2. Sculpted tabletop War-Chits & combat vertical budget guardrails", () => {
    it("uses 18px standard / 14px compact emblem wells, estimates realistic War-Chit widths, and accounts for 4+ trait rows", () => {
      expect(getTraitWellWidth(false, 216)).toBe(18);
      expect(getTraitWellWidth(true, 216)).toBe(14);
      expect(getTraitWellWidth(false, 174)).toBe(14);

      const standardW = estimateTraitPillWidth("Arcane Immune", false, 216);
      const compactW = estimateTraitPillWidth("Arcane Immune", true, 174);
      expect(standardW).toBeGreaterThan(compactW);
      expect(standardW).toBeGreaterThanOrEqual(105);

      // 7-trait fortified enemy overflows past 3 rows on narrow 174px plates -> uncapped height grows accordingly
      const stackedEnemy = {
        instanceId: "delphana_0",
        enemyId: ENEMY_SHADOW,
        name: "Delphana Masters",
        color: "white" as const,
        attack: 5,
        attackElement: ELEMENT_COLD_FIRE,
        armor: 8,
        effectiveArmor: 8,
        fame: 9,
        resistances: [RESIST_FIRE, RESIST_ICE],
        effectiveResistances: [RESIST_FIRE, RESIST_ICE],
        abilities: [
          ABILITY_FORTIFIED,
          ABILITY_SWIFT,
          ABILITY_BRUTAL,
          ABILITY_POISON,
          ABILITY_PARALYZE,
          ABILITY_ARCANE_IMMUNITY,
          ABILITY_DEFEND,
        ],
        attacks: null,
        isBlocked: false,
        isDefeated: false,
        isVolkare: false,
        isFactionLeader: false,
      };
      const narrowHeight = estimateEnemyPlateHeight({
        enemy: stackedEnemy,
        moves: [],
        isTargeted: false,
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isEligibleTarget: false,
        plateWidth: 174,
        isCompact: true,
      });
      const wideHeight = estimateEnemyPlateHeight({
        enemy: stackedEnemy,
        moves: [],
        isTargeted: false,
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isEligibleTarget: false,
        plateWidth: 260,
        isCompact: true,
      });
      expect(narrowHeight).toBeGreaterThan(wideHeight);
    });

    it("renders dual diagonal Ember+Frost Cold Fire War-Chits in PixiEnemyCard and removes 999px combat pills", async () => {
      const cardData: EnemyCardData = {
        enemy: {
          instanceId: "shadow_cf",
          enemyId: ENEMY_SHADOW,
          name: "Shadow",
          color: "violet",
          attack: 5,
          attackElement: ELEMENT_COLD_FIRE,
          armor: 5,
          effectiveArmor: 5,
          fame: 5,
          resistances: [],
          effectiveResistances: [],
          abilities: [ABILITY_FORTIFIED, ABILITY_DEFEND],
          attacks: null,
          isBlocked: false,
          isDefeated: false,
          isVolkare: false,
          isFactionLeader: false,
        },
        position: { x: 240, y: 180 },
        tokenRadius: 48,
        width: 196,
        isTargeted: false,
        moves: [],
        phase: COMBAT_PHASE_RANGED_SIEGE,
      };

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={[cardData]} isNight={false} />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });
        const colors = collectGraphicsColors(overlayLayer);
        // Dual diagonal Ember (0x462119) + Frost (0x183044) split + recessed iron well (0x0d121c)
        expect(colors).toContain(0x462119);
        expect(colors).toContain(0x183044);
        expect(colors).toContain(0x0d121c);
      } finally {
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }

      const phaseCss = readFileSync(
        resolve(CLIENT_SRC, "components/Combat/CombatPhaseTrack.css"),
        "utf8",
      );
      expect(phaseCss).not.toContain("border-radius: 999px");

      const siteCss = readFileSync(
        resolve(CLIENT_SRC, "components/SitePanel/SitePanel.css"),
        "utf8",
      );
      expect(siteCss).toContain(".site-panel__enemy-trait");
      expect(siteCss).toContain("clip-path: polygon(");
    });
  });

  describe("3. Zero-gap synchronous PixiPlayArea handoff & arrival-settled decorations", () => {
    it("spawns cached played cards synchronously on frame 0, glides sideways 0deg->+90deg, and hides badges until progress >= 0.7", async () => {
      expect(LAY_DOWN_DURATION_MS).toBe(320);
      expect(DECORATION_REVEAL_START_PROGRESS).toBe(0.7);

      // Seed cardAtlas with a minimal basic_actions sheet & pre-warm sheet texture in Pixi Assets.cache
      resetAtlasCache();
      disposeAllTextures();
      const sheetFile = "atlas/cards/basic_actions.jpg";
      const sheetUrl = `/assets/${sheetFile}`;
      const origFetch = globalThis.fetch;
      globalThis.fetch = (async () =>
        ({
          json: async () => ({
            sheets: {
              basic_actions: {
                file: sheetFile,
                width: 4000,
                height: 2800,
                cols: 4,
                rows: 2,
                cardWidth: 1000,
                cardHeight: 1400,
              },
              crystals: {
                file: "icons/basic_crystals.png",
                width: 1536,
                height: 1024,
                cols: 4,
                rows: 1,
                iconWidth: 384,
                iconHeight: 1024,
              },
            },
            cards: {
              basic_actions: {
                [CARD_MARCH]: { row: 0, col: 0 },
                [CARD_RAGE]: { row: 0, col: 1 },
              },
              advanced_actions: {},
              spells: {},
              artifacts: {},
              wound: {},
            },
            units: { regular: {}, elite: {} },
            tactics: {},
            crystals: {},
          }),
        }) as unknown as Response) as unknown as typeof fetch;

      const sheetTexture = new Texture({
        source: Texture.WHITE.source,
        frame: new Rectangle(0, 0, 4000, 2800),
      });
      Assets.cache.set(sheetUrl, sheetTexture);

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      try {
        await loadAtlas();
        // Synchronous fast-path resolves CARD_MARCH & CARD_RAGE without awaiting any Promise
        const syncMarch = getCachedCardTexture(CARD_MARCH);
        const syncRage = getCachedCardTexture(CARD_RAGE);
        expect(syncMarch).not.toBeNull();
        expect(syncRage).not.toBeNull();
        expect(await getCardTexture(CARD_MARCH)).toBe(syncMarch!);

        // Initial empty mount establishes first draw
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiPlayArea cards={[]} viewMode="ready" isVisible />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        // Play CARD_RAGE sideways -> spawns SYNCHRONOUSLY inside useLayoutEffect on frame 0!
        const effectBadges = new Map<string, string>([[`${CARD_RAGE}-0`, "+1 Move"]]);
        act(() => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiPlayArea
                  cards={[
                    {
                      key: `${CARD_RAGE}-0`,
                      cardId: CARD_RAGE,
                      isSideways: true,
                      isPowered: false,
                    },
                  ]}
                  effectBadges={effectBadges}
                  viewMode="ready"
                  isVisible
                />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        const playAreaRoot = overlayLayer.children.find((c) => c.label === "play-area") as
          | Container
          | undefined;
        expect(playAreaRoot).toBeDefined();
        expect(playAreaRoot?.children).toHaveLength(1);
        const cardContainer = playAreaRoot!.children[0] as Container;
        // Starts upright (rotation === 0) at stage before gliding to +90deg!
        expect(cardContainer.rotation).toBe(0);
        // Decorations container starts hidden (alpha === 0) so no giant 3.8x badge flies mid-air!
        const decorations = cardContainer.getChildByLabel("played-card-decorations");
        expect(decorations).not.toBeNull();
        expect(decorations?.alpha).toBe(0);
      } finally {
        globalThis.fetch = origFetch;
        Assets.cache.remove(sheetUrl);
        sheetTexture.destroy(false);
        disposeAllTextures();
        resetAtlasCache();
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });
  });

  describe("4. Choice-card SFX commitment contract (UnifiedCardMenu)", () => {
    it("fires cardPlay strictly ONCE on committed ACTION_COMPLETED, and ZERO times on initial click, intermediate choices, or Undo", () => {
      const playSoundSpy = spyOn(audioManager, "playSound").mockImplementation(() => {});
      const sentActions: LegalAction[] = [];

      const basicPlayAction: LegalAction = {
        PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH },
      };
      const choiceCardBasicAction: LegalAction = {
        PlayCardBasic: { hand_index: 0, card_id: TEST_CARD_IMPROVISATION },
      };
      const choice0: LegalAction = { ResolveChoice: { choice_index: 0 } };
      const choice1: LegalAction = { ResolveChoice: { choice_index: 1 } };

      let openTrigger: ((cardId: CardId, action: LegalAction, ep: number) => void) | null = null;
      let latestStateType: string = CARD_INTERACTION_STATE_IDLE;

      function TriggerProbe() {
        const { state, dispatch } = useCardInteraction();
        latestStateType = state.type;
        openTrigger = (cardId, action, ep) => {
          dispatch({
            type: CARD_INTERACTION_OPEN_MENU,
            cardId,
            cardIndex: 0,
            snapshotEpoch: ep,
            cardActions: {
              handIndex: 0,
              cardId,
              basic: action,
              powered: [],
              sideways: [],
            },
          });
        };
        return null;
      }

      const renderMenu = (params: {
        readonly epoch: number;
        readonly legalActions: LegalAction[];
        readonly pending: { readonly kind: string; readonly label: string; readonly options: string[] } | null;
      }) => {
        const player = createMinimalPlayer({
          hand: [CARD_MARCH, TEST_CARD_IMPROVISATION, CARD_ARYTHEA_BATTLE_VERSATILITY],
          pending: params.pending,
        });
        const state = createMinimalState({ players: [player] });
        const ctx = createMockGameContext(
          state,
          params.legalActions,
          (action) => {
            sentActions.push(action);
            return true;
          },
          { epoch: params.epoch },
        );
        return (
          <OverlayProvider>
            <GameContext.Provider value={ctx}>
              <CardInteractionProvider>
                <TriggerProbe />
                <UnifiedCardMenu />
              </CardInteractionProvider>
            </GameContext.Provider>
          </OverlayProvider>
        );
      };

      const countCardPlaySounds = () =>
        playSoundSpy.mock.calls.filter(([name]) => name === "cardPlay").length;

      const dom = mountInDom(renderMenu({ epoch: 1, legalActions: [basicPlayAction], pending: null }));
      try {
        // --- Case A: Basic play ---
        act(() => openTrigger?.(CARD_MARCH, basicPlayAction, 1));
        const basicBtn = dom.query(".card-stage__panel--basic") as HTMLButtonElement | null;
        expect(basicBtn).not.toBeNull();
        act(() => basicBtn?.click());
        // Click sends action but waits for engine commit -> 0 cardPlay SFX yet!
        expect(sentActions).toHaveLength(1);
        expect(countCardPlaySounds()).toBe(0);

        // Engine responds on epoch 2 with no pending choice -> committed! Fires ONCE.
        dom.render(renderMenu({ epoch: 2, legalActions: ["EndTurn"], pending: null }));
        expect(countCardPlaySounds()).toBe(1);
        expect(latestStateType).toBe(CARD_INTERACTION_STATE_IDLE);

        // --- Case B: 2-step Choice card (Improvisation) ---
        playSoundSpy.mockClear();
        act(() => openTrigger?.(TEST_CARD_IMPROVISATION, choiceCardBasicAction, 2));
        act(() => (dom.query(".card-stage__panel--basic") as HTMLButtonElement | null)?.click());
        expect(countCardPlaySounds()).toBe(0);

        // Engine replies on epoch 3 with step 1 pending choice -> 0 cardPlay SFX!
        dom.render(
          renderMenu({
            epoch: 3,
            legalActions: [choice0, choice1, "Undo"],
            pending: { kind: "choice", label: "Discard a card", options: ["March", "Rage"] },
          }),
        );
        expect(countCardPlaySounds()).toBe(0);

        // Player picks step 1 option -> still 0 cardPlay SFX!
        const step1Btn = dom.queryAll(".choice-plates__plate")[0] as HTMLButtonElement | undefined;
        expect(step1Btn).toBeDefined();
        act(() => step1Btn?.click());
        expect(countCardPlaySounds()).toBe(0);

        // Engine replies on epoch 4 with step 2 pending choice -> still 0 cardPlay SFX!
        dom.render(
          renderMenu({
            epoch: 4,
            legalActions: [choice0, choice1, "Undo"],
            pending: { kind: "choice", label: "Choose bonus", options: ["Move 3", "Attack 3"] },
          }),
        );
        expect(countCardPlaySounds()).toBe(0);

        // Player picks final step -> 0 SFX until engine commits on epoch 5 -> fires ONCE!
        const step2Btn = dom.queryAll(".choice-plates__plate")[0] as HTMLButtonElement | undefined;
        act(() => step2Btn?.click());
        expect(countCardPlaySounds()).toBe(0);

        dom.render(renderMenu({ epoch: 5, legalActions: ["EndTurn"], pending: null }));
        expect(countCardPlaySounds()).toBe(1);

        // --- Case C: Undo during Choice fires ZERO cardPlay SFX ---
        playSoundSpy.mockClear();
        act(() => openTrigger?.(TEST_CARD_IMPROVISATION, choiceCardBasicAction, 5));
        act(() => (dom.query(".card-stage__panel--basic") as HTMLButtonElement | null)?.click());
        dom.render(
          renderMenu({
            epoch: 6,
            legalActions: [choice0, choice1, "Undo"],
            pending: { kind: "choice", label: "Choose effect", options: ["Move 2", "Block 2"] },
          }),
        );
        const undoBtn = dom
          .queryAll("button")
          .find((el) => el.textContent?.includes("Undo")) as HTMLButtonElement | undefined;
        expect(undoBtn).toBeDefined();
        act(() => undoBtn?.click());
        expect(countCardPlaySounds()).toBe(0);
      } finally {
        playSoundSpy.mockRestore();
        dom.unmount();
      }
    });
  });

  describe("5. Multiplayer Live Turn Spectator Tabletop (TurnSpectatorDock, card-backs, HeroMat & TurnPlate)", () => {
    it("replaces full-screen WaitingOverlay scrim with non-blocking TurnSpectatorDock and switches Watching <Hero> <-> My Hand without leaking secret cards", () => {
      const myPlayer = createMinimalPlayer({
        id: "player_0",
        hero: HERO_ARYTHEA,
        hand: [CARD_MARCH, CARD_RAGE],
        handCount: 2,
        handLimit: 5,
        deckCount: 11,
        discardCount: 1,
        selectedTactic: TACTIC_EARLY_BIRD,
        movePoints: 0,
      });
      const opponent = createMinimalPlayer({
        id: "player_1",
        hero: HERO_TOVAK,
        // Even if a test fixture populates hand, spectator mode MUST NEVER expose opponent card IDs!
        hand: [TEST_CARD_MANA_DRAW],
        handCount: 4,
        handLimit: 5,
        deckCount: 9,
        discardCount: 3,
        playArea: [CARD_MARCH],
        selectedTactic: TACTIC_RETHINK,
        movePoints: 4,
        influencePoints: 2,
      });
      const state = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        currentPlayerId: opponent.id,
        players: [myPlayer, opponent],
      });
      const events = [
        {
          type: "cardPlayed",
          player_id: opponent.id,
          card_id: CARD_MARCH,
          mode: "basic",
          effect_description: "Move 2",
        },
      ] as unknown as RustEvent[];

      const ctx = createMockGameContext(state, [], () => {}, {
        myPlayerId: myPlayer.id,
        events,
      });

      const spec = resolveSpectatorContext(state, myPlayer, false, []);
      expect(spec.isWaiting).toBe(true);
      expect(spec.canSpectateOpponent).toBe(true);
      expect(spec.heroDisplayName).toBe("Tovak");
      expect(spec.inlineTally).toEqual(["Move 4", "Infl 2"]);

      // Verify WaitingOverlay CSS no longer uses a full-screen scrim
      const waitingCss = readFileSync(
        resolve(CLIENT_SRC, "components/WaitingOverlay/WaitingOverlay.css"),
        "utf8",
      );
      expect(waitingCss).not.toContain("background: var(--scrim-soft)");
      expect(waitingCss).not.toContain("inset: 0;");

      // Render Watching Tovak mode
      const watchingHtml = renderToStaticMarkup(
        <OverlayProvider>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <GameContext.Provider value={ctx}>
                <PixiAppProvider>
                  <CardInteractionProvider>
                    <TurnSpectatorDock spectatorViewMode={SPECTATOR_VIEW_WATCHING} />
                    <PlayerHand spectatedPlayer={opponent} />
                    <TurnActions spectatedPlayer={opponent} />
                  </CardInteractionProvider>
                </PixiAppProvider>
              </GameContext.Provider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </OverlayProvider>,
      );

      // Dock shows Tovak's turn, visible .waiting-overlay__message contract, legacy waiting narration, and Watching Tovak / My Hand toggle
      expect(watchingHtml).toContain('data-testid="turn-spectator-dock"');
      expect(watchingHtml).toContain('class="spectator-dock__title waiting-overlay__message"');
      expect(watchingHtml).toContain("Tovak&#x27;s Turn");
      expect(watchingHtml).toContain("Waiting for tovak&#x27;s turn...");
      expect(watchingHtml).toContain('data-testid="spectator-watch-btn"');
      expect(watchingHtml).toContain('data-testid="spectator-my-hand-btn"');

      // PvP Defender Attendance surfaces the specific waiting prompt visibly inside .waiting-overlay__message
      const pvpWaitingState = createMinimalState({
        timeOfDay: TIME_OF_DAY_DAY,
        currentPlayerId: opponent.id,
        players: [myPlayer, opponent],
        pvpCombat: {
          attackerId: myPlayer.id,
          defenderId: opponent.id,
          phase: PVP_PHASE_DEFENDER_ATTENDANCE,
          subPhase: PVP_SUB_PHASE_BLOCK,
          round: 1,
        } as unknown as NonNullable<ReturnType<typeof createMinimalState>["pvpCombat"]>,
      });
      const pvpWaitingHtml = renderToStaticMarkup(
        <OverlayProvider>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <GameContext.Provider
                value={createMockGameContext(pvpWaitingState, [], () => {}, { myPlayerId: myPlayer.id })}
              >
                <TurnSpectatorDock spectatorViewMode={SPECTATOR_VIEW_WATCHING} />
              </GameContext.Provider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </OverlayProvider>,
      );
      expect(pvpWaitingHtml).toContain(
        '<span class="spectator-dock__title waiting-overlay__message">Waiting for tovak to choose Defender Attendance...</span>',
      );

      // HeroMat renders Tovak read-only with clear Spectating ribbon and hand count 4 / 5
      expect(watchingHtml).toContain('data-spectating="true"');
      expect(watchingHtml).toContain('data-testid="hero-mat-spectating-ribbon"');
      expect(watchingHtml).toContain("Spectating · Tovak");
      expect(watchingHtml).toContain("Hand 4 / 5");

      // TurnPlate renders Tovak's live deck/used counts & non-interactive Tovak's Turn seal (no Undo/Rest)
      expect(watchingHtml).toContain("Deck 9");
      expect(watchingHtml).toContain("Used 3");
      expect(watchingHtml).not.toContain('data-testid="undo-btn"');

      // Live opponent playArea card March is visible in accessible list, while secret opponent hand card Mana Draw is NEVER leaked
      expect(watchingHtml).toContain("March (+2 Move)");
      expect(watchingHtml).not.toContain("Mana Draw");
      expect(watchingHtml).not.toContain(`data-card-id="${TEST_CARD_MANA_DRAW}"`);

      // Switching to My Hand renders Arythea's own mat & counts without Spectating ribbon, plus activity dot when opponent played
      const myHandHtml = renderToStaticMarkup(
        <OverlayProvider>
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <GameContext.Provider value={ctx}>
                <PixiAppProvider>
                  <CardInteractionProvider>
                    <TurnSpectatorDock
                      spectatorViewMode={SPECTATOR_VIEW_MY_HAND}
                      hasNewOpponentPlay
                    />
                    <PlayerHand spectatedPlayer={null} />
                    <TurnActions spectatedPlayer={null} />
                  </CardInteractionProvider>
                </PixiAppProvider>
              </GameContext.Provider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </OverlayProvider>,
      );

      expect(myHandHtml).toContain('data-testid="spectator-activity-dot"');
      expect(myHandHtml).not.toContain('data-testid="hero-mat-spectating-ribbon"');
      expect(myHandHtml).toContain("Arythea");
      expect(myHandHtml).toContain("Hand 2 / 5");
      expect(myHandHtml).toContain("Deck 11");
      expect(myHandHtml).toContain("Used 1");
    });
  });
});
