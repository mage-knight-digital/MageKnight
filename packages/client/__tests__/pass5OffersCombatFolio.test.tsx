import { beforeAll, describe, expect, it, mock } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, type ReactNode } from "react";
import { getYoga, LayoutSystem } from "@pixi/layout";
import { Assets, Container, Graphics, Rectangle, Sprite, Texture } from "pixi.js";
import {
  ABILITY_AMBUSH,
  ABILITY_ARCANE_IMMUNITY,
  ABILITY_ASSASSINATION,
  ABILITY_BRUTAL,
  ABILITY_CUMBERSOME,
  ABILITY_DEFEND,
  ABILITY_ELUSIVE,
  ABILITY_FORTIFIED,
  ABILITY_PARALYZE,
  ABILITY_POISON,
  ABILITY_SUMMON,
  ABILITY_SWIFT,
  ABILITY_UNFORTIFIED,
  ABILITY_VAMPIRIC,
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_BLOCK,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  ELEMENT_FIRE,
  ELEMENT_ICE,
  ELEMENT_PHYSICAL,
  ENEMY_COLOR_BROWN,
  ENEMY_COLOR_RED,
  ENEMY_COLOR_VIOLET,
  ENEMY_CORRUPTED_PRIESTS,
  ENEMY_DIGGERS,
  ENEMY_FIRE_MAGES,
  ENEMY_GUARDSMEN,
  ENEMY_ICE_MAGES,
  ENEMY_PROWLERS,
  HERO_ARYTHEA,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  TIME_OF_DAY_DAY,
  UNIT_MAGIC_FAMILIARS,
  UNIT_PEASANTS,
  UNIT_SCOUTS,
  UNIT_STATE_READY,
  UNIT_UTEM_GUARDSMEN,
  type CardId,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider, usePixiApp } from "../src/contexts/PixiAppContext";
import { OfferView } from "../src/components/OfferView/OfferView";
import { computeRecruitCalloutPosition } from "../src/components/OfferView/offerViewModel";
import { getPieceAspect, getPieceHeight, PIECE_CARD } from "../src/components/PiecePicker";
import {
  computeThreeBandPlateHeight,
  ENEMY_PLATE_BAND1_HEIGHT,
  ENEMY_PLATE_BAND1_HEIGHT_COMPACT,
  ENEMY_PLATE_BAND2_HEIGHT,
  ENEMY_PLATE_BAND2_HEIGHT_COMPACT,
  ENEMY_PLATE_BAND3_HEIGHT,
  ENEMY_PLATE_BAND3_HEIGHT_COMPACT,
  ENEMY_PLATE_GAP,
  ENEMY_PLATE_GAP_COMPACT,
  ENEMY_PLATE_ROW_GAP,
  ENEMY_PLATE_ROW_GAP_COMPACT,
  getEnemyRow,
} from "../src/components/Combat/combatLayout";
import {
  getEnemyStatusMathReadout,
  getRemainingIncomingAttacks,
  getTargetedGroupReadout,
  STATUS_LABEL_NEEDS_SIEGE,
  STATUS_LABEL_NO_RANGED_SIEGE,
} from "../src/components/Combat/combatMathPreview";
import {
  estimateEnemyPlateHeight,
  FORTIFIED_ICON_ASSET_URL,
  getEnemyTraitTags,
  PixiEnemyCard,
  splitEnemyCardMoves,
  type EnemyCardData,
} from "../src/components/Combat/PixiEnemyCard";
import {
  PixiEnemyTokens,
  type EnemyTokenData,
  type HoveredTokenPreview,
} from "../src/components/Combat/PixiEnemyTokens";
import { EnemyDetailPanel } from "../src/components/Combat/EnemyDetailPanel";
import { DamageAssignmentPanel } from "../src/components/Combat/DamageAssignmentPanel";
import {
  PENDING_KIND_SITE_REWARD_CHOICE,
  type ClientCombatEnemy,
  type LegalAction,
} from "../src/rust/types";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
} from "./helpers/pixiDomHarness";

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

const CLIENT_SRC = resolve(import.meta.dir, "../src");
const TEST_SPELL_FIREBALL = "fireball" as CardId;
const TEST_SPELL_SNOWSTORM = "snowstorm" as CardId;
const TEST_AA_INTO_THE_HEAT = "into_the_heat" as CardId;
const TEST_AA_DECOMPOSE = "decompose" as CardId;

const ALL_SIX_VIEWPORTS = [
  { width: 1920, height: 1080 },
  { width: 1440, height: 900 },
  { width: 1280, height: 720 },
  { width: 1024, height: 768 },
  { width: 960, height: 640 },
  { width: 1280, height: 600 },
] as const;

function renderWithGame(
  state: ReturnType<typeof createMinimalState>,
  legalActions: LegalAction[],
  children: ReactNode,
  sendAction = mock(() => true),
) {
  return (
    <GameContext.Provider
      value={{
        state,
        events: [],
        legalActions,
        epoch: 1,
        sendAction,
        canUndo: false,
        canRedo: false,
        undo: () => {},
        redo: () => {},
        newGame: () => {},
        loadState: () => {},
        connectionStatus: "connected",
        isMyTurn: true,
        myPlayerId: "player_0",
        mode: "local",
      } as never}
    >
      <OverlayProvider>{children}</OverlayProvider>
    </GameContext.Provider>
  );
}

describe("Pass 5 Wave 1: OfferView Sockets, 3-Band Combat Stage (Decision A1) & Enemy Folio", () => {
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
  describe("Pillar 1: OfferView clean jewel-box sockets & Hearthstone-style hover Recruit callout", () => {
    it("publishes --offer-card-width, renders zero resting site pill boxes, and reveals painted site miniatures on hover/focus", () => {
      const state = createMinimalState({
        offers: {
          units: [UNIT_SCOUTS, UNIT_UTEM_GUARDSMEN, UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS],
          spells: [TEST_SPELL_FIREBALL, TEST_SPELL_SNOWSTORM],
          advancedActions: [TEST_AA_INTO_THE_HEAT],
          monasteryAdvancedActions: [TEST_AA_DECOMPOSE],
        },
        players: [createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA })],
      });

      const dom = mountInDom(
        renderWithGame(state, [], <OfferView isVisible onClose={() => {}} />),
      );
      try {
        const body = dom.happyWindow.document.body;
        const row = dom.query(".offer-view__row") as HTMLElement | null;
        expect(row).not.toBeNull();
        const cssVar = row?.style.getPropertyValue("--offer-card-width") ?? "";
        expect(cssVar).toMatch(/^\d+px$/);
        const cardWidthPx = Number.parseInt(cssVar, 10);
        expect(cardWidthPx).toBeGreaterThan(60);

        // Every card (Scouts, Guardsmen, Magic Familiars, Peasants, Monastery AA) uses uniform .offer-view__slot
        const slots = dom.queryAll(".offer-view__slot") as HTMLElement[];
        expect(slots).toHaveLength(5);
        expect(slots[4]?.classList.contains("offer-view__slot--monastery")).toBe(true);
        expect(slots[4]?.textContent).toContain("6 Influence · Monastery");

        // Resting state renders ZERO site badge pills and ZERO unmounted site miniature <img> nodes
        expect(body.querySelectorAll(".offer-view__site-badge")).toHaveLength(0);
        expect(body.querySelector('[data-testid="offer-unit-recruit-callout"]')).toBeNull();

        // Hovering Scouts reveals sleek portaled Recruit At callout with all 5 painted site miniatures + names
        act(() => {
          slots[0]?.dispatchEvent(new dom.happyWindow.MouseEvent("mouseover", { bubbles: true }) as unknown as Event);
        });
        const scoutsCallout = body.querySelector('[data-testid="offer-unit-recruit-callout"]');
        expect(scoutsCallout).not.toBeNull();
        expect(scoutsCallout?.textContent).toContain("Recruit at");
        const scoutItems = scoutsCallout?.querySelectorAll(".offer-view__callout-site");
        expect(scoutItems?.length).toBe(5);
        const scoutIconSrcs = Array.from(
          scoutsCallout?.querySelectorAll(".offer-view__callout-icon") ?? [],
        ).map((img) => img.getAttribute("src") ?? "");
        expect(scoutIconSrcs.some((s) => s.includes("sites/village.png"))).toBe(true);
        expect(scoutIconSrcs.some((s) => s.includes("sites/keep.png"))).toBe(true);
        expect(scoutIconSrcs.some((s) => s.includes("sites/mage_tower.png"))).toBe(true);
        expect(scoutIconSrcs.some((s) => s.includes("sites/monastery.png"))).toBe(true);
        expect(scoutIconSrcs.some((s) => s.includes("sites/city_blue.png"))).toBe(true);

        // Moving pointer away dismisses the callout cleanly
        act(() => {
          slots[0]?.dispatchEvent(new dom.happyWindow.MouseEvent("mouseout", { bubbles: true }) as unknown as Event);
        });
        expect(body.querySelector('[data-testid="offer-unit-recruit-callout"]')).toBeNull();

        // Keyboard focus on Magic Familiars reveals Monastery, Mage Tower, and Magical Glade (clean SVG glyph, never numbered magic_glade.png)
        act(() => {
          slots[2]?.dispatchEvent(new dom.happyWindow.FocusEvent("focusin", { bubbles: true }) as unknown as Event);
        });
        const familiarsCallout = body.querySelector('[data-testid="offer-unit-recruit-callout"]');
        expect(familiarsCallout).not.toBeNull();
        expect(familiarsCallout?.textContent).toContain("Magical Glade");
        expect(familiarsCallout?.querySelector(".offer-view__callout-glade svg.table-glyph")).not.toBeNull();
        expect(familiarsCallout?.innerHTML).not.toContain("magic_glade.png");

        act(() => {
          slots[2]?.dispatchEvent(new dom.happyWindow.FocusEvent("focusout", { bubbles: true }) as unknown as Event);
        });
        expect(body.querySelector('[data-testid="offer-unit-recruit-callout"]')).toBeNull();
      } finally {
        dom.unmount();
      }

      const css = readFileSync(resolve(CLIENT_SRC, "components/OfferView/OfferView.css"), "utf8");
      expect(css).toMatch(/\.offer-view__row\s*\{[^}]*align-items:\s*stretch;/s);
      expect(css).toMatch(
        /\.offer-view__slot\s*\{[^}]*box-sizing:\s*border-box;[^}]*flex:\s*0 0 auto;[^}]*width:\s*calc\(var\(--offer-card-width\)\s*\+\s*var\(--offer-slot-pad-x\)\s*\*\s*2\);/s,
      );
      expect(css).not.toContain(".offer-view__site-badge");
      expect(css).toContain(".offer-view__recruit-callout");
      expect(css).toContain(".offer-view__slot--disband-selected");
      expect(css).not.toContain("backdrop-filter");
    });

    it("clamps hover Recruit At callout inside viewport edges and flips cleanly above on tight viewports", () => {
      // Standard desktop room below -> anchors below with zero caret shift
      const below = computeRecruitCalloutPosition(
        { left: 600, right: 840, top: 200, bottom: 540, width: 240, height: 340 },
        { width: 1440, height: 900 },
        5,
      );
      expect(below.placement).toBe("below");
      expect(below.left).toBe(720);
      expect(below.caretOffsetX).toBe(0);

      // Tight bottom edge (e.g. 1280x600) -> flips cleanly above without clipping off bottom
      const above = computeRecruitCalloutPosition(
        { left: 520, right: 760, top: 220, bottom: 540, width: 240, height: 320 },
        { width: 1280, height: 600 },
        5,
      );
      expect(above.placement).toBe("above");
      expect(above.top).toBe(210);

      // Leftmost card near x=20 clamps callout center inward and shifts caret left toward card center
      const leftEdge = computeRecruitCalloutPosition(
        { left: 20, right: 180, top: 180, bottom: 440, width: 160, height: 260 },
        { width: 960, height: 640 },
        5,
      );
      expect(leftEdge.left - leftEdge.maxWidth / 2).toBeGreaterThanOrEqual(12);
      expect(leftEdge.caretOffsetX).toBeLessThan(0);
    });

    it("applies fixed-width .offer-view__slot sockets and crimson-brass --disband-selected state to Reward/Disband mode", () => {
      const disbandAction: LegalAction = {
        DisbandUnitForReward: {
          unit_instance_id: "unit_0",
          reward_unit_id: UNIT_SCOUTS,
        },
      };
      const forfeitAction: LegalAction = "ForfeitUnitReward";

      const player = createMinimalPlayer({
        id: "player_0",
        hero: HERO_ARYTHEA,
        units: [
          {
            instanceId: "unit_0",
            unitId: UNIT_PEASANTS,
            level: 1,
            state: UNIT_STATE_READY,
            wounded: false,
            woundCount: 0,
          },
        ],
        pending: {
          kind: PENDING_KIND_SITE_REWARD_CHOICE,
          label: "Unit Reward",
        } as never,
      });

      const state = createMinimalState({
        offers: {
          units: [UNIT_SCOUTS, UNIT_UTEM_GUARDSMEN],
          spells: [],
          advancedActions: [],
          monasteryAdvancedActions: [],
        },
        players: [player],
      });

      const dom = mountInDom(
        renderWithGame(
          state,
          [disbandAction, forfeitAction],
          <OfferView isVisible isRewardMode onClose={() => {}} />,
        ),
      );
      try {
        const rows = dom.queryAll(".offer-view__row") as HTMLElement[];
        expect(rows).toHaveLength(2);
        // Both Disband row and Unit Offer row publish identical --offer-card-width
        const disbandWidth = rows[0]?.style.getPropertyValue("--offer-card-width");
        const offerWidth = rows[1]?.style.getPropertyValue("--offer-card-width");
        expect(disbandWidth).toMatch(/^\d+px$/);
        expect(disbandWidth).toBe(offerWidth);

        const disbandSlots = rows[0]?.querySelectorAll(".offer-view__slot");
        expect(disbandSlots?.length).toBe(1);
        expect(disbandSlots?.[0]?.classList.contains("offer-view__slot--disband-selected")).toBe(false);

        // Selecting the disband unit highlights its fixed-width socket with --disband-selected
        const disbandBtn = dom.queryButton("disband-unit-unit_0");
        expect(disbandBtn).not.toBeNull();
        dom.clickButton("disband-unit-unit_0");
        expect(
          rows[0]?.querySelector(".offer-view__slot")?.classList.contains("offer-view__slot--disband-selected"),
        ).toBe(true);
      } finally {
        dom.unmount();
      }
    });

    it("keeps 5-unit rows single-row across all 6 viewports without site-pill vertical bloat", () => {
      for (const vp of ALL_SIX_VIEWPORTS) {
        const count = 5;
        const maxSpreadWidth = Math.max(240, vp.width * 0.92 - count * 26);
        const maxSpreadHeight = Math.max(120, Math.round(vp.height * 0.62));
        const height = getPieceHeight(
          vp,
          [{ kind: PIECE_CARD, count, hasHeading: false }],
          { maxSpreadWidth, maxSpreadHeight, captionHeight: 44 },
        );
        const cardWidth = Math.ceil(height * getPieceAspect(PIECE_CARD));
        const totalRowPx = count * (cardWidth + 26) + (count - 1) * 20;
        expect(totalRowPx).toBeLessThanOrEqual(vp.width * 0.96);
      }
    });
  });

  describe("Pillar 2: Blizzard-Level Combat Stage, Decision A1 & All 4 Phases", () => {
    it("Decision A1 strips all printed innate traits and phase gates while surfacing dynamic modifiers in strict priority order", () => {
      const loadedInnateEnemy = createCombatEnemy({
        instanceId: "enemy_0",
        enemyId: ENEMY_CORRUPTED_PRIESTS,
        name: "Corrupted Priests",
        attack: 4,
        attackElement: ELEMENT_COLD_FIRE,
        armor: 5,
        effectiveArmor: 5,
        resistances: [RESIST_PHYSICAL, RESIST_FIRE, RESIST_ICE],
        effectiveResistances: [RESIST_PHYSICAL, RESIST_FIRE, RESIST_ICE],
        abilities: [
          ABILITY_FORTIFIED,
          ABILITY_SWIFT,
          ABILITY_BRUTAL,
          ABILITY_POISON,
          ABILITY_PARALYZE,
          ABILITY_ASSASSINATION,
          ABILITY_ARCANE_IMMUNITY,
          ABILITY_DEFEND,
          ABILITY_SUMMON,
          ABILITY_ELUSIVE,
          ABILITY_CUMBERSOME,
          ABILITY_VAMPIRIC,
          ABILITY_AMBUSH,
        ],
      });

      // Without dynamic battlefield state -> 0 Band 2 tags!
      expect(
        getEnemyTraitTags({
          enemy: loadedInnateEnemy,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isAtFortifiedSite: false,
          isWallFortified: false,
          isEligibleTarget: false,
        }),
      ).toEqual([]);

      // Unmodified innate Unfortified (e.g. custom/unlisted enemy without stripped Fortified) also emits 0 Band 2 tags
      const innateUnfortified = createCombatEnemy({
        instanceId: "enemy_u",
        enemyId: "unlisted_unfortified_foe" as never,
        abilities: [ABILITY_UNFORTIFIED],
      });
      expect(getEnemyTraitTags({ enemy: innateUnfortified })).toEqual([]);

      // Non-fortified enemy at fortified site -> "Site Fortified"; wall-only -> "Wall Fortified" strictly in Ranged & Siege
      const prowlers = createCombatEnemy({ instanceId: "enemy_1", enemyId: ENEMY_PROWLERS, abilities: [] });
      expect(
        getEnemyTraitTags({
          enemy: prowlers,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isAtFortifiedSite: true,
        }).map((t) => t.label),
      ).toEqual(["Site Fortified"]);
      expect(
        getEnemyTraitTags({
          enemy: prowlers,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isWallFortified: true,
        }).map((t) => t.label),
      ).toEqual(["Wall Fortified"]);

      // Phase-scoped fortification: omitted in Block, Assign Damage, and Attack phases
      for (const nonRangedPhase of [
        COMBAT_PHASE_BLOCK,
        COMBAT_PHASE_ASSIGN_DAMAGE,
        COMBAT_PHASE_ATTACK,
      ] as const) {
        expect(
          getEnemyTraitTags({
            enemy: prowlers,
            phase: nonRangedPhase,
            isAtFortifiedSite: true,
            isWallFortified: true,
          }),
        ).toEqual([]);
        expect(
          getEnemyTraitTags({
            enemy: createCombatEnemy({ instanceId: "enemy_f", abilities: [ABILITY_FORTIFIED] }),
            phase: nonRangedPhase,
            isAtFortifiedSite: true,
          }),
        ).toEqual([]);
      }

      // Stripped innate Fortified (e.g. Expose on Diggers) emits "Unfortified" in Ranged & Siege, omitted in Attack
      const exposedDiggers = createCombatEnemy({
        instanceId: "summoned_2_diggers",
        enemyId: ENEMY_DIGGERS,
        name: "Diggers",
        attack: 1, // base Diggers attack is 3
        armor: 3,
        effectiveArmor: 1,
        abilities: [], // innate Fortified removed
        resistances: [RESIST_PHYSICAL, RESIST_FIRE],
        effectiveResistances: [],
        isBlocked: true,
      });

      expect(
        getEnemyTraitTags({
          enemy: exposedDiggers,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isTargeted: true,
        }).map((t) => t.label),
      ).toEqual([
        "Unfortified",
        "Armor 3 → 1",
        "Res Removed",
        "Atk 3→1",
        "Summoned",
        "Targeted",
      ]);

      expect(
        getEnemyTraitTags({
          enemy: exposedDiggers,
          phase: COMBAT_PHASE_ATTACK,
          isTargeted: true,
        }).map((t) => t.label),
      ).toEqual([
        "Armor 3 → 1",
        "Res Removed",
        "Atk 3→1",
        "Summoned",
        "Targeted",
        "Blocked",
      ]);

      // Blocked is ONLY emitted in Band 2 during ATTACK phase (Block & Assign Damage own Band 3 ✓ Blocked seal)
      expect(
        getEnemyTraitTags({ enemy: { ...prowlers, isBlocked: true }, phase: COMBAT_PHASE_BLOCK }),
      ).toEqual([]);
      expect(
        getEnemyTraitTags({ enemy: { ...prowlers, isBlocked: true }, phase: COMBAT_PHASE_ASSIGN_DAMAGE }),
      ).toEqual([]);
      expect(
        getEnemyTraitTags({ enemy: { ...prowlers, isBlocked: true }, phase: COMBAT_PHASE_ATTACK }).map(
          (t) => t.label,
        ),
      ).toEqual(["Blocked"]);
    });

    it("locks uniform 3-Band vertical skeleton with 0px Band 3 Y variance, empty hairline divider, +N overflow cap, and Band 4 secondary isolation", async () => {
      const zeroModsEnemy = createCombatEnemy({
        instanceId: "enemy_0",
        name: "Prowlers",
        abilities: [ABILITY_BRUTAL, ABILITY_POISON],
      });
      const threeModsEnemy = createCombatEnemy({
        instanceId: "summoned_1_guardsmen",
        enemyId: ENEMY_GUARDSMEN,
        name: "Guardsmen",
        armor: 7,
        effectiveArmor: 5,
        abilities: [ABILITY_FORTIFIED],
        resistances: [RESIST_PHYSICAL],
        effectiveResistances: [],
      });
      const cumbersomeEnemy = createCombatEnemy({
        instanceId: "enemy_2",
        name: "Ironclads",
        abilities: [ABILITY_CUMBERSOME],
      });

      // Deterministic 3-Band heights (std: 10 + 98 = 108px; compact: 6 + 78 = 84px)
      expect(computeThreeBandPlateHeight(false, 0)).toBe(
        ENEMY_PLATE_GAP +
          ENEMY_PLATE_BAND1_HEIGHT +
          ENEMY_PLATE_ROW_GAP +
          ENEMY_PLATE_BAND2_HEIGHT +
          ENEMY_PLATE_ROW_GAP +
          ENEMY_PLATE_BAND3_HEIGHT,
      );
      expect(computeThreeBandPlateHeight(true, 0)).toBe(
        ENEMY_PLATE_GAP_COMPACT +
          ENEMY_PLATE_BAND1_HEIGHT_COMPACT +
          ENEMY_PLATE_ROW_GAP_COMPACT +
          ENEMY_PLATE_BAND2_HEIGHT_COMPACT +
          ENEMY_PLATE_ROW_GAP_COMPACT +
          ENEMY_PLATE_BAND3_HEIGHT_COMPACT,
      );
      expect(
        estimateEnemyPlateHeight({ enemy: zeroModsEnemy, moves: [], isTargeted: false, phase: COMBAT_PHASE_BLOCK }),
      ).toBe(
        estimateEnemyPlateHeight({
          enemy: threeModsEnemy,
          moves: [],
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          isAtFortifiedSite: true,
        }),
      );

      // Cumbersome during Block phase (when not yet blockable) yields Band 3 to Block Demand and sits in Band 4
      const split = splitEnemyCardMoves({
        enemy: cumbersomeEnemy,
        phase: COMBAT_PHASE_BLOCK,
        moves: [{ id: "cumbersome", label: "Spend 1 Move to weaken it" }],
      });
      expect(split.primaryMove).toBeNull();
      expect(split.secondaryMoves).toHaveLength(1);

      const cards: EnemyCardData[] = [
        {
          enemy: zeroModsEnemy,
          position: { x: 180, y: 180 },
          tokenRadius: 48,
          width: 210,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [],
          statusReadout: { label: "0/4 Blk", progress: 0, tone: "muted" },
        },
        {
          enemy: threeModsEnemy,
          position: { x: 420, y: 180 },
          tokenRadius: 48,
          width: 210,
          isTargeted: false,
          isAtFortifiedSite: true,
          phase: COMBAT_PHASE_BLOCK,
          moves: [],
          statusReadout: { label: "0/3 Blk", progress: 0, tone: "muted" },
        },
        {
          enemy: cumbersomeEnemy,
          position: { x: 660, y: 180 },
          tokenRadius: 48,
          width: 210,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [{ id: "cumbersome", label: "Spend 1 Move to weaken it" }],
          statusReadout: { label: "0/4 Blk", progress: 0, tone: "muted" },
        },
      ];

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={cards} isNight={false} />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });

        const root = overlayLayer.children[0] as Container;
        const c0 = root.children.find((c) => c.label === "enemy-card-enemy_0") as Container;
        const c1 = root.children.find((c) => c.label === "enemy-card-summoned_1_guardsmen") as Container;
        const c2 = root.children.find((c) => c.label === "enemy-card-enemy_2") as Container;

        // Every enemy card has identical Band 1 / Band 2 / Band 3 heights and vertical slots
        for (const card of [c0, c1, c2]) {
          expect(card.children[0]?.label).toBe("name-section");
          expect(card.children[1]?.label).toBe("trait-badges");
          expect(card.children[2]?.label).toBe("math-readout-badge");
          expect((card.children[0] as Container).layout?.style.height).toBe(ENEMY_PLATE_BAND1_HEIGHT);
          expect((card.children[1] as Container).layout?.style.height).toBe(ENEMY_PLATE_BAND2_HEIGHT);
          expect((card.children[2] as Container).layout?.style.height).toBe(ENEMY_PLATE_BAND3_HEIGHT);
        }

        // Enemy 0 (0 dynamic modifiers) renders subtle centered hairline divider in Band 2
        const band2Zero = c0.children[1] as Container;
        expect(band2Zero.children.find((c) => c.label === "band2-empty-divider")).toBeDefined();

        // Enemy 1 (3 dynamic modifiers in Block: Armor 7→5, No Phys Res, Summoned) caps Band 2 to 1 row + compact +N overflow pip
        const band2Overflow = c1.children[1] as Container;
        expect(band2Overflow.children.find((c) => c.label === "band2-overflow-pip")).toBeDefined();

        // Enemy 2 places Cumbersome in Band 4 (children[3]) below Band 3 without shifting Band 3!
        expect(c2.children[3]?.label).toBe("move-cumbersome");
      } finally {
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });

    it("assigns explicit Rectangle hitArea on interactive move buttons so fast clicks/touch taps survive hoverLayer mount", async () => {
      const onMove = mock(() => {});
      const blockMove = {
        id: "block-0",
        label: "Block",
        preview: { label: "✓ Blocks (4/3)", shortBadge: "✓ Blocks", tone: "pass" as const },
      };
      const targetMove = {
        id: "target",
        label: "Attack this enemy",
        isQuiet: true,
        preview: { label: "Needs 5 atk", shortBadge: "0/5", tone: "muted" as const },
      };
      const damageMove = { id: "damage", label: "Take 4 damage" };

      const cards: EnemyCardData[] = [
        {
          enemy: createCombatEnemy({ instanceId: "enemy_0" }),
          position: { x: 180, y: 180 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [blockMove],
        },
        {
          enemy: createCombatEnemy({ instanceId: "enemy_1" }),
          position: { x: 420, y: 180 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_ATTACK,
          moves: [targetMove],
        },
        {
          enemy: createCombatEnemy({ instanceId: "enemy_2" }),
          position: { x: 660, y: 180 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_ASSIGN_DAMAGE,
          moves: [damageMove],
        },
      ];

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={cards} isNight={false} onMove={onMove} />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });
        const root = overlayLayer.children[0] as Container;
        const c0 = root.children.find((c) => c.label === "enemy-card-enemy_0") as Container;
        const c1 = root.children.find((c) => c.label === "enemy-card-enemy_1") as Container;
        const c2 = root.children.find((c) => c.label === "enemy-card-enemy_2") as Container;

        for (const [card, expectedLabel] of [
          [c0, "move-block-0"],
          [c1, "move-target"],
          [c2, "move-damage"],
        ] as const) {
          const btn = card.children[2] as Container;
          expect(btn.label).toBe(expectedLabel);
          expect(btn.hitArea).toBeInstanceOf(Rectangle);
          const rect = btn.hitArea as Rectangle;
          expect(rect.x).toBe(0);
          expect(rect.y).toBe(0);
          expect(rect.width).toBe(204);
          expect(rect.height).toBe(ENEMY_PLATE_BAND3_HEIGHT);
          expect(rect.contains(100, 17)).toBe(true);
        }

        // Simulate same-frame pointerenter (which lazy-mounts hoverLayer & hides restLayer) immediately followed by pointertap
        const blockBtn = c0.children[2] as Container;
        blockBtn.emit("pointerenter", {} as never);
        blockBtn.emit("pointertap", { stopPropagation: () => {} } as never);
        expect(onMove).toHaveBeenCalledTimes(1);
      } finally {
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });

    it("renders the canonical icons/fortified.png sprite inside Band 2 Fortified and Unfortified chits", async () => {
      expect(FORTIFIED_ICON_ASSET_URL).toContain("icons/fortified.png");
      const fortTexture = new Texture({
        source: Texture.WHITE.source,
        frame: new Rectangle(0, 0, 256, 256),
      });
      Assets.cache.set(FORTIFIED_ICON_ASSET_URL, fortTexture);

      const cards: EnemyCardData[] = [
        {
          enemy: createCombatEnemy({
            instanceId: "enemy_site_fort",
            enemyId: ENEMY_PROWLERS,
            abilities: [],
          }),
          position: { x: 200, y: 180 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isAtFortifiedSite: true,
          moves: [],
        },
        {
          enemy: createCombatEnemy({
            instanceId: "enemy_unfort",
            enemyId: ENEMY_DIGGERS,
            abilities: [],
          }),
          position: { x: 440, y: 180 },
          tokenRadius: 44,
          width: 204,
          isTargeted: false,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          isAtFortifiedSite: false,
          moves: [],
        },
      ];

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={cards} isNight={false} />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });
        const root = overlayLayer.children[0] as Container;
        const fortCard = root.children.find((c) => c.label === "enemy-card-enemy_site_fort") as Container;
        const fortBand2 = fortCard.children[1] as Container;
        const fortSprite = fortBand2.children.find((c) => c.label === "trait-icon-fortified");
        expect(fortSprite).toBeInstanceOf(Sprite);

        const unfortCard = root.children.find((c) => c.label === "enemy-card-enemy_unfort") as Container;
        const unfortBand2 = unfortCard.children[1] as Container;
        const unfortSprite = unfortBand2.children.find((c) => c.label === "trait-icon-unfortified");
        expect(unfortSprite).toBeInstanceOf(Sprite);
        expect(unfortBand2.children.find((c) => c.label === "trait-icon-unfortified-slash")).toBeDefined();
      } finally {
        Assets.cache.remove(FORTIFIED_ICON_ASSET_URL);
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
        fortTexture.destroy(false);
      }
    });

    it("renders all 4 combat phases (Ranged gates, Elemental Block stripe, Assign Damage CTA & Brutal queue, Multi-Target Group Plate)", async () => {
      const priest = createCombatEnemy({
        instanceId: "enemy_0",
        enemyId: ENEMY_CORRUPTED_PRIESTS,
        name: "Corrupted Priests",
        attack: 4,
        attackElement: ELEMENT_COLD_FIRE,
        armor: 5,
        effectiveArmor: 5,
      });
      const ironclad = createCombatEnemy({
        instanceId: "enemy_1",
        name: "Ironclads",
        attack: 4,
        attackElement: ELEMENT_PHYSICAL,
        armor: 7,
        effectiveArmor: 7,
        abilities: [ABILITY_BRUTAL],
      });

      // Brutal fallback doubles incoming queued damage when attacksDamageRemaining is absent
      expect(getRemainingIncomingAttacks(ironclad)).toEqual([8]);

      // Multi-target Attack pooled math readouts (0/12 · 2 targets, 5/12 (-7) · 2 targets, ✓ Defeats (12/12))
      const attackCombat = createCombatState({
        phase: COMBAT_PHASE_ATTACK,
        enemies: [priest, ironclad],
        eligibleAttackTargets: [priest.instanceId, ironclad.instanceId],
      });
      const targets = [priest, ironclad];

      const zeroAcc = createZeroCombatAccumulator();
      expect(getTargetedGroupReadout(priest, attackCombat, zeroAcc, [0, 1], targets)?.label).toBe(
        "0/12 · 2 targets",
      );

      const partialAcc = {
        ...zeroAcc,
        attack: {
          ...zeroAcc.attack,
          normal: 5,
          normalElements: { physical: 5, fire: 0, ice: 0, coldFire: 0 },
        },
      };
      expect(getTargetedGroupReadout(priest, attackCombat, partialAcc, [0, 1], targets)?.label).toBe(
        "5/12 (-7) · 2 targets",
      );

      const lethalAcc = {
        ...zeroAcc,
        attack: {
          ...zeroAcc.attack,
          normal: 12,
          normalElements: { physical: 12, fire: 0, ice: 0, coldFire: 0 },
        },
      };
      const lethalReadout = getTargetedGroupReadout(priest, attackCombat, lethalAcc, [0, 1], targets);
      expect(lethalReadout?.label).toBe("✓ Defeats (12/12)");
      expect(lethalReadout?.isLethal).toBe(true);

      // Render Band 3 across Block (Cold Fire dual stripe), Assign Damage (Crimson-Gold CTA), Needs Siege (reticle), and Lethal Targeted Group Plate
      const cards: EnemyCardData[] = [
        {
          enemy: priest,
          position: { x: 140, y: 180 },
          tokenRadius: 44,
          width: 196,
          isTargeted: false,
          phase: COMBAT_PHASE_BLOCK,
          moves: [],
          statusReadout: getEnemyStatusMathReadout(
            priest,
            createCombatState({ phase: COMBAT_PHASE_BLOCK, enemies: [priest] }),
            zeroAcc,
            false,
            undefined,
            [],
          ),
        },
        {
          enemy: ironclad,
          position: { x: 360, y: 180 },
          tokenRadius: 44,
          width: 196,
          isTargeted: false,
          phase: COMBAT_PHASE_ASSIGN_DAMAGE,
          moves: [{ id: "damage", label: "Take 8 damage" }],
        },
        {
          enemy: createCombatEnemy({ instanceId: "enemy_2", abilities: [ABILITY_FORTIFIED] }),
          position: { x: 580, y: 180 },
          tokenRadius: 44,
          width: 196,
          isTargeted: false,
          phase: COMBAT_PHASE_RANGED_SIEGE,
          moves: [],
          statusReadout: { label: STATUS_LABEL_NEEDS_SIEGE, progress: 0, tone: "warn" },
        },
        {
          enemy: createCombatEnemy({ instanceId: "enemy_3", armor: 5, effectiveArmor: 5 }),
          position: { x: 800, y: 180 },
          tokenRadius: 44,
          width: 196,
          isTargeted: true,
          phase: COMBAT_PHASE_ATTACK,
          moves: [],
          targetedGroupReadout: lethalReadout,
        },
      ];

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <PixiEnemyCard enemies={cards} isNight={false} />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });
        const root = overlayLayer.children[0] as Container;
        const blockCard = root.children.find((c) => c.label === "enemy-card-enemy_0") as Container;
        const blockBand3 = blockCard.children[2] as Container;
        expect(blockBand3.children.find((c) => c.label === "block-element-accent-cold_fire")).toBeDefined();

        const damageCard = root.children.find((c) => c.label === "enemy-card-enemy_1") as Container;
        const damageBand3 = damageCard.children[2] as Container;
        expect(damageBand3.label).toBe("move-damage");
        expect(damageBand3.children.find((c) => c.label === "damage-cta-stripe")).toBeDefined();

        const siegeCard = root.children.find((c) => c.label === "enemy-card-enemy_2") as Container;
        const siegeBand3 = siegeCard.children[2] as Container;
        expect(siegeBand3.children.find((c) => c.label === "needs-siege-reticle")).toBeDefined();

        const targetCard = root.children.find((c) => c.label === "enemy-card-enemy_3") as Container;
        const targetBand3 = targetCard.children[2] as Container;
        expect(targetBand3.label).toBe("targeted-group-plate");
        expect(collectGraphicsColors(targetBand3)).toContain(0x173a2b);
        expect(collectGraphicsColors(targetBand3)).toContain(0xefc337);
      } finally {
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });

    it("bridges bidirectional Token <-> Band 1 Nameplate inspect hover and renders Fortress-Ward Veil on ineligible Ranged & Siege tokens", async () => {
      const eligible = createCombatEnemy({ instanceId: "enemy_0", name: "Prowlers" });
      const ineligible = createCombatEnemy({
        instanceId: "enemy_1",
        name: "Guardsmen",
        abilities: [ABILITY_FORTIFIED],
      });
      const attacker = createCombatEnemy({ instanceId: "enemy_2", name: "Orcs" });

      const tokenBridgeRef = { current: null as ((t: HoveredTokenPreview | null) => void) | null };
      const cardBridgeRef = { current: null as ((id: string | null) => void) | null };

      const handleHover = (id: string | null) => {
        tokenBridgeRef.current?.(id ? { instanceId: id, isInspect: true } : null);
        cardBridgeRef.current?.(id);
      };

      const row = getEnemyRow({ width: 1280, height: 720 }, 3);
      const tokens: EnemyTokenData[] = [
        { enemy: eligible, isTargeted: false, isIneligible: false },
        { enemy: ineligible, isTargeted: false, isIneligible: true },
        { enemy: attacker, isTargeted: false, isActiveAttacker: true },
      ];
      const cards: EnemyCardData[] = tokens.map((t, i) => ({
        enemy: t.enemy,
        position: row.centers[i]!,
        tokenRadius: row.tokenRadius,
        width: row.plateWidth,
        isTargeted: false,
        phase: COMBAT_PHASE_RANGED_SIEGE,
        moves: [],
        statusReadout: t.isIneligible
          ? { label: STATUS_LABEL_NO_RANGED_SIEGE, progress: 0, tone: "muted" }
          : null,
      }));

      const harness = createPixiDomHarness();
      const { app, overlayLayer } = createMockPixiApp();
      function MountedStage() {
        const ctx = usePixiApp();
        if (!ctx.app) return null;
        return (
          <>
            <PixiEnemyTokens
              enemies={tokens}
              row={row}
              onEnemyHover={handleHover}
              hoveredBridgeRef={tokenBridgeRef}
            />
            <PixiEnemyCard
              enemies={cards}
              isNight={false}
              onEnemyHover={handleHover}
              hoveredCardBridgeRef={cardBridgeRef}
            />
          </>
        );
      }

      try {
        await act(async () => {
          harness.root.render(
            <PixiAppProvider>
              <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                <MountedStage />
              </PixiTestBinder>
            </PixiAppProvider>,
          );
        });
        // Flush async texture-load promise in PixiEnemyTokens
        await act(async () => {
          await Promise.resolve();
          await Promise.resolve();
        });

        const tokenLayer = overlayLayer.children.find((c) => c.label.startsWith("enemy-tokens-")) as Container;
        const cardLayer = overlayLayer.children.find((c) => c.label.startsWith("enemy-cards-")) as Container;
        expect(tokenLayer).toBeDefined();
        expect(cardLayer).toBeDefined();

        const token0 = tokenLayer.children.find((c) => c.label === "enemy-enemy_0") as Container;
        const token1 = tokenLayer.children.find((c) => c.label === "enemy-enemy_1") as Container;
        const token2 = tokenLayer.children.find((c) => c.label === "enemy-enemy_2") as Container;
        const card0 = cardLayer.children.find((c) => c.label === "enemy-card-enemy_0") as Container;
        const name0 = card0.children.find((c) => c.label === "name-section") as Container;
        const hoverBorder0 = name0.children.find((c) => c.label === "name-hover-border") as Graphics;
        const pip0 = name0.children.find((c) => c.label === "folio-inspect-pip") as Container;
        const pipRest0 = pip0.children.find((c) => c.label === "folio-inspect-pip-rest") as Container;
        const pipHover0 = pip0.children.find((c) => c.label === "folio-inspect-pip-hover") as Container;

        // Ineligible token wears Fortress-Ward Veil; active attacker token wears crimson-amber halo (0xe06d58)
        expect(token1.children.find((c) => c.label === "enemy-ineligible-veil")).toBeDefined();
        expect(collectGraphicsColors(token2)).toContain(0xe06d58);

        // Resting state: ⓘ pip at rest, hover border hidden
        expect(pipRest0.visible).toBe(true);
        expect(pipHover0.visible).toBe(false);
        expect(hoverBorder0.visible).toBe(false);

        // 1. Hovering Band 1 Nameplate highlights BOTH nameplate ⓘ pip + Burnished Antique-Brass Inspect Halo (0xdfc07a) on token
        name0.emit("pointerenter", {} as never);
        expect(pipHover0.visible).toBe(true);
        expect(hoverBorder0.visible).toBe(true);
        expect(collectGraphicsColors(token0)).toContain(0xdfc07a);

        // Leave nameplate restores both
        name0.emit("pointerleave", {} as never);
        expect(pipRest0.visible).toBe(true);
        expect(pipHover0.visible).toBe(false);
        expect(hoverBorder0.visible).toBe(false);

        // 2. Hovering circular enemy token highlights BOTH token halo + Band 1 Nameplate ⓘ pip
        token0.emit("pointerenter", {} as never);
        expect(pipHover0.visible).toBe(true);
        expect(hoverBorder0.visible).toBe(true);
        expect(collectGraphicsColors(token0)).toContain(0xdfc07a);

        token0.emit("pointerleave", {} as never);
        expect(pipHover0.visible).toBe(false);
        expect(hoverBorder0.visible).toBe(false);
      } finally {
        await harness.cleanup();
        overlayLayer.destroy({ children: true });
      }
    });

    it("fixes DamageAssignmentPanel header clipping via flex: 1 1 auto; min-width: 0; text-wrap: balance in ChoicePlates.css", () => {
      const css = readFileSync(resolve(CLIENT_SRC, "components/ChoicePlates/ChoicePlates.css"), "utf8");
      expect(css).toMatch(
        /\.choice-plates__header\s+\.choice-plates__question\s*\{[^}]*flex:\s*1 1 auto;[^}]*min-width:\s*0;[^}]*margin-bottom:\s*0;[^}]*text-wrap:\s*balance;/s,
      );

      const player = createMinimalPlayer({ id: "player_0", hero: HERO_ARYTHEA });
      const state = createMinimalState({ players: [player], timeOfDay: TIME_OF_DAY_DAY });
      const dom = mountInDom(
        renderWithGame(
          state,
          [],
          <DamageAssignmentPanel
            enemyName="Corrupted Priests"
            heroAction={{ AssignDamageToHero: { enemy_index: 0, attack_index: 0 } }}
            unitActions={[]}
            onSendAction={() => {}}
          />,
        ),
      );
      try {
        const question = dom.happyWindow.document.body.querySelector(
          ".choice-plates__header .choice-plates__question",
        );
        expect(question?.textContent).toBe("Who takes the damage from Corrupted Priests?");
      } finally {
        dom.unmount();
      }
    });
  });

  describe("Pillar 3: EnemyDetailPanel canonical game symbols & dark-enamel element badges", () => {
    it("renders canonical board-game PNG icons for Attack/Element/Armor/Fame/Fortified and cohesive dark-enamel element badges", () => {
      const fireMages = createCombatEnemy({
        enemyId: ENEMY_FIRE_MAGES,
        name: "Fire Mages",
        color: ENEMY_COLOR_VIOLET,
        attack: 3,
        attackElement: ELEMENT_FIRE,
        armor: 5,
        effectiveArmor: 5,
      });
      const iceMages = createCombatEnemy({
        enemyId: ENEMY_ICE_MAGES,
        name: "Ice Mages",
        color: ENEMY_COLOR_VIOLET,
        attack: 4,
        attackElement: ELEMENT_ICE,
        armor: 5,
        effectiveArmor: 5,
      });
      const priests = createCombatEnemy({
        enemyId: ENEMY_CORRUPTED_PRIESTS,
        name: "Corrupted Priests",
        color: ENEMY_COLOR_RED,
        attack: 4,
        attackElement: ELEMENT_COLD_FIRE,
        armor: 5,
        effectiveArmor: 5,
        abilities: [ABILITY_FORTIFIED],
      });
      const guardsmen = createCombatEnemy({
        enemyId: ENEMY_GUARDSMEN,
        name: "Guardsmen",
        color: ENEMY_COLOR_VIOLET,
        attack: 3,
        attackElement: ELEMENT_PHYSICAL,
        armor: 7,
        effectiveArmor: 7,
        abilities: [ABILITY_FORTIFIED],
      });

      for (const [enemy, elementClass, expectedAttackIcon] of [
        [fireMages, "enemy-detail-element-badge--fire", "icons/fire_attack.png"],
        [iceMages, "enemy-detail-element-badge--ice", "icons/ice_attack.png"],
        [priests, "enemy-detail-element-badge--cold_fire", "icons/cold_fire_attack.png"],
      ] as const) {
        const dom = mountInDom(<EnemyDetailPanel enemy={enemy} onClose={() => {}} />);
        try {
          const body = dom.happyWindow.document.body;
          const badge = body.querySelector(`.enemy-detail-element-badge.${elementClass}`) as HTMLElement | null;
          expect(badge).not.toBeNull();
          // Zero flat pastel inline style={{ background }} override!
          expect(badge?.style.background).toBe("");
          expect(badge?.style.backgroundColor).toBe("");

          // Balanced 3-plinth stat tray uses canonical PNG symbols for attack element, armor, and fame
          const statIcons = Array.from(body.querySelectorAll(".enemy-detail-stat-icon.game-icon")) as unknown as HTMLElement[];
          expect(statIcons).toHaveLength(3);
          expect(statIcons[0]?.style.backgroundImage).toContain(expectedAttackIcon);
          expect(statIcons[1]?.style.backgroundImage).toContain("icons/armor.png");
          expect(statIcons[2]?.style.backgroundImage).toContain("icons/fame.png");

          const elementIcon = body.querySelector(".enemy-detail-element-icon.game-icon") as unknown as HTMLElement | null;
          expect(elementIcon?.style.backgroundImage).toContain(expectedAttackIcon);
        } finally {
          dom.unmount();
        }
      }

      // Physical enemy renders canonical stone fist (icons/attack.png) and stone tower (icons/fortified.png)
      const domPhys = mountInDom(<EnemyDetailPanel enemy={guardsmen} onClose={() => {}} />);
      try {
        const body = domPhys.happyWindow.document.body;
        const statIcons = Array.from(body.querySelectorAll(".enemy-detail-stat-icon.game-icon")) as unknown as HTMLElement[];
        expect(statIcons[0]?.style.backgroundImage).toContain("icons/attack.png");
        const fortIcon = body.querySelector(".enemy-detail-ability-icon.game-icon--fortified") as unknown as HTMLElement | null;
        expect(fortIcon?.style.backgroundImage).toContain("icons/fortified.png");
      } finally {
        domPhys.unmount();
      }
    });

    it("locks uncropped full-bleed (0,2,0) canonical icon sizing over .game-icon--size-md, 3-plinth stat tray, and dark-enamel element CSS", () => {
      const css = readFileSync(resolve(CLIENT_SRC, "components/Combat/EnemyDetailPanel.css"), "utf8");
      // (0,2,0) specificity beats .game-icon--size-md (0,1,0) with uncropped full-bleed silhouette rendering
      expect(css).toMatch(/\.enemy-detail-stat-icon\.game-icon\s*\{[^}]*width:\s*2\.65rem;[^}]*height:\s*2\.65rem;[^}]*min-width:\s*38px;[^}]*border-radius:\s*0;/s);
      expect(css).toMatch(
        /\.enemy-detail-ability-icon\.game-icon,\s*\.enemy-detail-resistance-icon\.game-icon,\s*img\.enemy-detail-ability-icon\s*\{[^}]*width:\s*2\.1rem;[^}]*height:\s*2\.1rem;[^}]*min-width:\s*32px;[^}]*border-radius:\s*0;/s,
      );
      expect(css).toMatch(/\.enemy-detail-element-icon\.game-icon\s*\{[^}]*width:\s*1\.6rem;[^}]*height:\s*1\.6rem;/s);
      // 3-plinth recessed grid tray + dark-enamel Fire/Ice/Cold Fire medallions
      expect(css).toMatch(/\.enemy-detail-stats\s*\{[^}]*display:\s*grid;/s);
      expect(css).toContain(".enemy-detail-element-badge--fire");
      expect(css).toContain(".enemy-detail-element-badge--ice");
      expect(css).toContain(".enemy-detail-element-badge--cold_fire");
      expect(css).toMatch(/@media \(max-height: 760px\)\s*\{[\s\S]*\.enemy-detail-stat-icon\.game-icon\s*\{\s*width:\s*2\.35rem;\s*height:\s*2\.35rem;/);
      expect(css).not.toContain("backdrop-filter");
      expect(css).toContain("tabular-nums lining-nums");
    });

    it("handles multi-attack enemies inside .enemy-detail-stat--multi-attack without overflowing", () => {
      const multi = createCombatEnemy({
        enemyId: "unlisted_multi_hydra" as never,
        name: "Hydra",
        color: ENEMY_COLOR_BROWN,
        armor: 6,
        effectiveArmor: 6,
        attacks: [
          { damage: 3, element: ELEMENT_FIRE, ability: null },
          { damage: 3, element: ELEMENT_FIRE, ability: null },
          { damage: 2, element: ELEMENT_ICE, ability: null },
        ],
      });
      const dom = mountInDom(<EnemyDetailPanel enemy={multi} onClose={() => {}} />);
      try {
        const attackPlinth = dom.happyWindow.document.body.querySelector(
          ".enemy-detail-stat--attacks.enemy-detail-stat--multi-attack",
        );
        expect(attackPlinth).not.toBeNull();
        expect(attackPlinth?.querySelectorAll(".enemy-detail-stat-icon.game-icon").length).toBe(2);
      } finally {
        dom.unmount();
      }
    });
  });
});
