import { describe, expect, it } from "bun:test";
import { act } from "react";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  ABILITY_ARCANE_IMMUNITY,
  ABILITY_BRUTAL,
  ABILITY_FORTIFIED,
  ABILITY_POISON,
  ABILITY_SWIFT,
  COMBAT_PHASE_RANGED_SIEGE,
  ELEMENT_COLD_FIRE,
  HERO_ARYTHEA,
  RECRUIT_SITE_VILLAGE,
  RESIST_FIRE,
  RESIST_ICE,
  RESIST_PHYSICAL,
  SITE_PORTAL,
  TERRAIN_PLAINS,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
} from "@mage-knight/shared";
import { SKILL_DESCRIPTIONS } from "../src/rust/generated/skillDescriptions";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider, useRegisterOverlay } from "../src/contexts/OverlayContext";
import { ActivityFeed, computeCombatChronicleMaxHeight } from "../src/components/ActivityFeed/ActivityFeed";
import {
  CARD_ASPECT,
  getCardStageAsideLayout,
  getCardStageRect,
  resolveChoiceAsideBottomClearance,
} from "../src/components/CardInteraction/cardStageGeometry";
import { observeElementsResize } from "../src/utils/observeResize";
import {
  ENEMY_TOKEN_RIM_OFFSET,
  getEnemyRow,
  PHASE_TRACK_TO_TOKEN_GAP,
  ROUND_BOARD_TO_TOKEN_GAP,
} from "../src/components/Combat/combatLayout";
import { estimateEnemyPlateHeight } from "../src/components/Combat/PixiEnemyCard";
import {
  computeCameraMinZoom,
  expandCameraBoundsForTiles,
  syncCameraOnResize,
} from "../src/components/GameBoard/hooks/boardCameraFraming";
import { createInitialCameraState, handleWheelZoom } from "../src/components/GameBoard/pixi/camera";
import { getHandPlacement, getHandWidth, getRaisedPose, getRestPoses, shouldShowExpandHandHint } from "../src/components/Hand/handFan";
import { computeUnitAbilityMenuPosition, UnitAbilityMenu } from "../src/components/Hand/UnitAbilityMenu";
import { computeUnitRowLayout, MIN_READY_UNIT_WIDTH, UnitRow } from "../src/components/Hand/UnitRow";
import { HeroMat } from "../src/components/HeroMat";
import { computeHexTooltipPosition, HexTooltip } from "../src/components/HexTooltip/HexTooltip";
import { getPieceHeight } from "../src/components/PiecePicker/pieceLayout";
import { PIECE_CARD } from "../src/components/PiecePicker/pieceFace";
import { SitePanel } from "../src/components/SitePanel/SitePanel";
import type { ClientCombatEnemy, ClientHexState, LegalAction } from "../src/rust/types";
import { CARD_FAN_BASE_SCALE } from "../src/utils/cardFanLayout";
import {
  CORNER_PLATE_MAX_WIDTH,
  getCornerPlateWidth,
  getTableMiddle,
} from "../src/utils/tableLayout";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import type { Application } from "pixi.js";

const ALL_SIX_VIEWPORTS = [
  { name: "1920x1080", width: 1920, height: 1080 },
  { name: "1440x900", width: 1440, height: 900 },
  { name: "1280x720", width: 1280, height: 720 },
  { name: "1024x768", width: 1024, height: 768 },
  { name: "960x640", width: 960, height: 640 },
  { name: "1280x600", width: 1280, height: 600 },
] as const;

const CLIENT_SRC = resolve(import.meta.dir, "../src");

function makeAltemMages(id: string): ClientCombatEnemy {
  return {
    instanceId: id,
    enemyId: id,
    name: "Altem Mages",
    armor: 8,
    effectiveArmor: 8,
    attack: 4,
    attackElement: ELEMENT_COLD_FIRE,
    attacks: [{ damage: 4, element: ELEMENT_COLD_FIRE, count: 1 }],
    abilities: [ABILITY_FORTIFIED, ABILITY_POISON, ABILITY_BRUTAL, ABILITY_SWIFT, ABILITY_ARCANE_IMMUNITY],
    resistances: [RESIST_PHYSICAL, RESIST_FIRE, RESIST_ICE],
    effectiveResistances: [RESIST_PHYSICAL, RESIST_FIRE, RESIST_ICE],
    fame: 8,
    isBlocked: false,
    isDefeated: false,
    summonedBy: null,
  } as unknown as ClientCombatEnemy;
}

describe("Wave 4 scaling, viewport resilience & zero-overlap invariants", () => {
  it("P0-1: compacts HeroMat skills row at >=5 skills and keeps HeroMat + TurnPlate width lockstepped with tableLayout.ts", () => {
    const sixSkills = Object.keys(SKILL_DESCRIPTIONS).slice(0, 6);
    const state = createMinimalState({
      players: [createMinimalPlayer({ hero: HERO_ARYTHEA, skills: sixSkills })],
    });
    const dom = mountInDom(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <HeroMat tabs={null} />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    try {
      const skillsEl = dom.query(".hero-mat__skills");
      expect(skillsEl).not.toBeNull();
      expect(skillsEl?.classList.contains("hero-mat__skills--compact")).toBe(true);
      expect(skillsEl?.getAttribute("data-skill-count")).toBe("6");
    } finally {
      dom.unmount();
    }

    // Lockstep verification: ultrawide cap 390px (15.6px * 25) matches HeroMat.css & TurnActions.css
    expect(getCornerPlateWidth({ width: 1920, height: 1080 })).toBe(CORNER_PLATE_MAX_WIDTH);
    expect(CORNER_PLATE_MAX_WIDTH).toBe(390);
    expect(getTableMiddle({ width: 1920, height: 1080 }).width).toBe(1140);

    const heroCss = readFileSync(resolve(CLIENT_SRC, "components/HeroMat/HeroMat.css"), "utf8");
    const turnCss = readFileSync(resolve(CLIENT_SRC, "components/TurnActions/TurnActions.css"), "utf8");
    expect(heroCss).toContain("font-size: min(var(--table-unit), 15.6px)");
    expect(turnCss).toContain("font-size: min(var(--table-unit), 15.6px)");
    expect(heroCss).toContain(".hero-mat__skills--compact");
    expect(heroCss).toContain("font-size: 1em;");
    expect(heroCss).toContain("@media (max-height: 720px)");
  });

  it("P0-1 & P2-3: fits 4 dense fortified multi-trait enemies above lower HUD and pushes wide 6-enemy rows below RoundBoard", () => {
    const altem = makeAltemMages("altem_mages_1");
    for (const vp of ALL_SIX_VIEWPORTS) {
      const phaseBottom = vp.height <= 640 ? 64 : 92;
      const simulatedHeroMatTabsTop = Math.round(vp.height * 0.71);
      const bottomLimit = simulatedHeroMatTabsTop - 12;
      const reserve = estimateEnemyPlateHeight({
        enemy: altem,
        moves: [{ id: "atk", label: "Attack", isQuiet: false }],
        isTargeted: false,
        phase: COMBAT_PHASE_RANGED_SIEGE,
        isAtFortifiedSite: true,
        isEligibleTarget: false,
        plateWidth: 200,
        isCompact: true,
      });
      const row = getEnemyRow(vp, 4, {
        phaseTrackBottom: phaseBottom,
        bottomLimit,
        plateReserveHeight: reserve,
      });
      const topRim = row.centers[0]!.y - row.tokenRadius;
      const controlsBottom = row.centers[0]!.y + row.tokenRadius + reserve;
      expect(topRim).toBeGreaterThanOrEqual(phaseBottom + PHASE_TRACK_TO_TOKEN_GAP + ENEMY_TOKEN_RIM_OFFSET - 0.1);
      expect(controlsBottom).toBeLessThanOrEqual(bottomLimit + 0.5);
    }

    // P2-3: 6-enemy row extending under RoundBoard clears RoundBoard.bottom + 12px
    const wideRow = getEnemyRow({ width: 1280, height: 720 }, 6, {
      phaseTrackBottom: 68,
      roundBoardBottom: 118,
      roundBoardRight: 320,
      bottomLimit: 480,
      plateReserveHeight: 120,
    });
    const tokenTop = wideRow.centers[0]!.y - wideRow.tokenRadius;
    expect(tokenTop).toBeGreaterThanOrEqual(118 + ROUND_BOARD_TO_TOKEN_GAP + ENEMY_TOKEN_RIM_OFFSET - 0.1);
  });

  it("P0-2: gives combat ChoicePlates >=250px height across ALL 6 viewports (incl. 1280x720 & 1024x768) with pinned Undo and scroll fade CSS", () => {
    const enemyBottomByVp: Record<string, number> = {
      "1920x1080": 420,
      "1440x900": 366,
      "1280x720": 325,
      "1024x768": 340,
      "960x640": 300,
      "1280x600": 276,
    };
    const turnPlateClearanceByVp: Record<string, number> = {
      "1920x1080": 280,
      "1440x900": 287,
      "1280x720": 200,
      "1024x768": 200,
      "960x640": 191,
      "1280x600": 191,
    };
    for (const vp of ALL_SIX_VIEWPORTS) {
      const stage = getCardStageRect(vp, { inCombat: true });
      const minAsideTop = enemyBottomByVp[vp.name]! + 8;
      const resolvedClearance = resolveChoiceAsideBottomClearance({
        viewportHeight: vp.height,
        stageTop: stage.top,
        bottomClearance: turnPlateClearanceByVp[vp.name]!,
        minAsideTop,
        inCombat: true,
      });
      expect(resolvedClearance).toBe(24);
      const aside = getCardStageAsideLayout(vp, stage, resolvedClearance, { minTop: minAsideTop });
      expect(aside.placement).toBe("beside");
      expect(aside.maxHeight).toBeGreaterThanOrEqual(260);
      if (vp.name === "1280x720" || vp.name === "1024x768") {
        expect(aside.maxHeight).toBeGreaterThanOrEqual(340);
      }
      expect(aside.top + aside.maxHeight).toBeLessThanOrEqual(vp.height - 24);
    }

    // Outside combat, short viewports where defaultRoom < 280px also relax to 24px
    expect(
      resolveChoiceAsideBottomClearance({
        viewportHeight: 720,
        stageTop: 343,
        bottomClearance: 200,
        inCombat: false,
      }),
    ).toBe(24);

    const choiceCss = readFileSync(resolve(CLIENT_SRC, "components/ChoicePlates/ChoicePlates.css"), "utf8");
    const menuCss = readFileSync(resolve(CLIENT_SRC, "components/CardInteraction/UnifiedCardMenu.css"), "utf8");
    expect(choiceCss).toContain('.choice-plates__list[data-can-scroll-down="true"]');
    expect(choiceCss).toContain("flex: 1 1 auto;");
    expect(choiceCss).toContain("min-height: 0;");
    expect(menuCss).toContain(".card-stage__beside--above.card-stage__beside--short .choice-plates");
  });

  it("P0-3: portals UnitAbilityMenu to document.body and clamps horizontally clear of HeroMat and TurnPlate across all 6 viewports", () => {
    const menuSize = { width: 248, height: 220 };
    for (const vp of ALL_SIX_VIEWPORTS) {
      const plateW = getCornerPlateWidth(vp);
      const heroRight = plateW;
      const turnLeft = vp.width - plateW;
      const middleWidth = turnLeft - heroRight;

      // Unit #1 hugging HeroMat right edge, and Unit #5 hugging TurnPlate left edge
      for (const anchorX of [heroRight + 20, turnLeft - 60]) {
        const pos = computeUnitAbilityMenuPosition({
          viewport: vp,
          anchorRect: { left: anchorX, top: vp.height - 140, width: 92 },
          menuSize,
          heroMatRight: heroRight,
          turnPlateLeft: turnLeft,
        });
        expect(pos.left).toBeGreaterThanOrEqual(12);
        expect(pos.left + menuSize.width).toBeLessThanOrEqual(vp.width - 12);
        expect(pos.top).toBeGreaterThanOrEqual(12);
        expect(pos.top + menuSize.height).toBeLessThanOrEqual(vp.height - 12);
        if (middleWidth >= menuSize.width + 16) {
          expect(pos.mode).toBe("anchored");
          expect(pos.left).toBeGreaterThanOrEqual(heroRight + 8);
          expect(pos.left + menuSize.width).toBeLessThanOrEqual(turnLeft - 8);
        } else {
          expect(pos.mode).toBe("viewport");
        }
      }
    }

    // Verify portal into document.body even when placement="above"
    const activate: LegalAction = { ActivateUnit: { unit_instance_id: "u_1", ability_index: 0 } };
    const dom = mountInDom(
      <GameContext.Provider value={createMockGameContext(createMinimalState(), [activate])}>
        <UnitAbilityMenu
          unitInstanceId="u_1"
          unitId={UNIT_PEASANTS}
          activations={[{ abilityIndex: 0, action: activate }]}
          placement="above"
          onClose={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      expect(dom.container.querySelector(".unit-ability-menu")).toBeNull();
      const portaled = dom.happyWindow.document.body.querySelector(
        '.unit-ability-menu[data-unit-instance-id="u_1"]',
      );
      expect(portaled).not.toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("P0-4: keeps 5-unit UnitRow cards >= 88px wide inside middleWidth and only renders .unit-row__empty at 0 units", () => {
    for (const vp of ALL_SIX_VIEWPORTS) {
      const middleWidth = getTableMiddle(vp).width;
      const layout = computeUnitRowLayout(vp, 5, false);
      expect(layout.width).toBeGreaterThanOrEqual(MIN_READY_UNIT_WIDTH);
      expect(layout.totalWidth).toBeLessThanOrEqual(middleWidth);
    }

    const domEmpty = mountInDom(
      <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
        <UnitRow
          units={[]}
          commandTokens={2}
          viewMode="ready"
          activations={new Map()}
          openUnitId={null}
          onOpenChange={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      expect(domEmpty.query(".unit-row__empty")?.textContent).toBe("Recruit your first Unit at a village");
    } finally {
      domEmpty.unmount();
    }

    const fiveUnits = Array.from({ length: 5 }, (_, i) => ({
      instanceId: `u_${i}`,
      unitId: UNIT_PEASANTS,
      level: 1,
      state: UNIT_STATE_READY,
      wounded: false,
      woundCount: 0,
    }));
    const domFive = mountInDom(
      <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
        <UnitRow
          units={fiveUnits}
          commandTokens={1}
          viewMode="ready"
          activations={new Map()}
          openUnitId={null}
          onOpenChange={() => {}}
        />
      </GameContext.Provider>,
    );
    try {
      expect(domFive.query(".unit-row__empty")).toBeNull();
      expect(domFive.queryAll("button[data-unit-instance-id]")).toHaveLength(5);
    } finally {
      domFive.unmount();
    }
  });

  it("P0-5: clamps HexTooltip inside all 4 viewport edges and flips left on easternmost hexes across all 6 viewports", () => {
    const tooltipSize = { width: 310, height: 240 };
    for (const vp of ALL_SIX_VIEWPORTS) {
      const anchors = [
        { name: "north", x: vp.width / 2, y: 24 },
        { name: "south", x: vp.width / 2, y: vp.height - 20 },
        { name: "west", x: 18, y: vp.height / 2 },
        { name: "east", x: vp.width - 36, y: vp.height / 2 },
      ];
      for (const anchor of anchors) {
        const pos = computeHexTooltipPosition({
          position: anchor,
          hexRadius: 64,
          tooltipSize,
          viewport: vp,
        });
        expect(pos.left).toBeGreaterThanOrEqual(8);
        expect(pos.left + tooltipSize.width).toBeLessThanOrEqual(vp.width - 8);
        expect(pos.top).toBeGreaterThanOrEqual(8);
        expect(pos.top + tooltipSize.height).toBeLessThanOrEqual(vp.height - 8);
        if (anchor.name === "east") {
          expect(pos.flippedLeft).toBe(true);
        }
      }
    }

    const hex: ClientHexState = {
      coord: { q: 4, r: -1 },
      terrain: TERRAIN_PLAINS,
      tileId: "countryside_1",
      site: {
        siteType: RECRUIT_SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
        isDestroyed: false,
        requiresLiberation: false,
        isSealed: false,
      },
      rampagingEnemies: [],
      enemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const dom = mountInDom(
      <HexTooltip hex={hex} coord={hex.coord} position={{ x: 1400, y: 20 }} hexRadius={64} isVisible />,
    );
    try {
      const el = dom.query(".hex-tooltip") as HTMLElement | null;
      expect(el).not.toBeNull();
      expect(el?.getAttribute("data-flipped")).toBe("left");
      expect(parseFloat(el?.style.top ?? "-1")).toBeGreaterThanOrEqual(8);
    } finally {
      dom.unmount();
    }
  });

  it("P0-6: updates camera screen size and dynamic minZoom on resize and tile expansion so wheel zoom-out fits 10 tiles", () => {
    const camera = createInitialCameraState();
    camera.screenWidth = 1920;
    camera.screenHeight = 1080;
    camera.bounds = { minX: -1200, maxX: 1200, minY: -1000, maxY: 1000 };
    camera.minZoom = computeCameraMinZoom(1920, 1080, camera.bounds);
    camera.zoom = 0.64;
    camera.targetZoom = 0.64;

    // Expand bounds with distant explored tiles (10-tile Recon Explore footprint)
    expandCameraBoundsForTiles(camera, [
      { tileId: "countryside_1", centerCoord: { q: 8, r: -4 }, revealed: true, rotation: 0 },
      { tileId: "core_1", centerCoord: { q: -6, r: 5 }, revealed: true, rotation: 0 },
    ]);
    const expandedMinAt1080 = camera.minZoom;

    // Resize 1920x1080 -> 960x640 must lower minZoom proportionally and let wheel zoom-out unlock
    syncCameraOnResize(camera, 960, 640);
    expect(camera.screenWidth).toBe(960);
    expect(camera.screenHeight).toBe(640);
    expect(camera.minZoom).toBeLessThan(expandedMinAt1080);
    expect(camera.minZoom).toBeLessThan(0.35);

    const fakeApp = { screen: { width: 960, height: 640 } } as Application;
    const fakeEvent = {
      deltaY: 120,
      clientX: 480,
      clientY: 320,
      preventDefault: () => {},
      target: { getBoundingClientRect: () => ({ left: 0, top: 0 }) },
    } as unknown as WheelEvent;
    for (let i = 0; i < 15; i++) {
      handleWheelZoom(fakeEvent, fakeApp, camera);
      camera.zoom = camera.targetZoom;
    }
    expect(camera.targetZoom).toBeCloseTo(camera.minZoom, 4);
    expect(camera.targetZoom).toBeLessThan(0.35);
  });

  it("P0-7 & P1-3: caps combat raised hand card below enemyControlsBottomY + 6 and surfaces Expand hand (1) on crowded 11-card fans", () => {
    for (const vp of ALL_SIX_VIEWPORTS) {
      const cardHeight = Math.round(vp.height * CARD_FAN_BASE_SCALE);
      const card = { width: Math.round(cardHeight * CARD_ASPECT), height: cardHeight };
      const poses = getRestPoses(11, card.width, "ready", vp, card.height);
      const placement = getHandPlacement(
        "ready",
        vp,
        getHandWidth(11, card.width, "ready", vp, card.height),
        card.height,
      );
      const enemyBottom = Math.round(vp.height * 0.52);
      for (const rest of poses) {
        const raised = getRaisedPose(rest, placement, vp, card, { minTopY: enemyBottom + 6 });
        const screenBottom = placement.y + raised.y * placement.scale;
        const raisedTop = screenBottom - card.height * raised.scale * placement.scale;
        expect(raisedTop).toBeGreaterThanOrEqual(enemyBottom + 5.5);
      }
    }

    // 11-card hand at 960x640 triggers Expand hand (1); 5-card hand or focus mode does not
    const vp960 = { width: 960, height: 640 };
    const cardH = Math.round(vp960.height * CARD_FAN_BASE_SCALE);
    const cardW = Math.round(cardH * CARD_ASPECT);
    expect(shouldShowExpandHandHint(11, 11, cardW, "ready", vp960, cardH)).toBe(true);
    expect(shouldShowExpandHandHint(5, 5, cardW, "ready", vp960, cardH)).toBe(false);
    expect(shouldShowExpandHandHint(11, 11, cardW, "focus", vp960, cardH)).toBe(false);
  });

  it("P1-1: collapses expanded ActivityFeed on Escape and outside click, and caps combat height clear of enemies", () => {
    expect(computeCombatChronicleMaxHeight(475, 330)).toBe(133);
    expect(computeCombatChronicleMaxHeight(420, 340)).toBe(68);

    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <div data-testid="outside-area">Outside</div>
          <ActivityFeed />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const toggle = dom.query(".activity-feed__toggle") as HTMLButtonElement | null;
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");

      act(() => {
        toggle?.click();
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");

      // Escape collapses Chronicle
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
        );
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");

      // Reopen, click inside -> stays open; click outside -> collapses
      act(() => {
        toggle?.click();
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");
      act(() => {
        dom.query(".activity-feed__messages")?.dispatchEvent(
          new dom.happyWindow.MouseEvent("mousedown", { bubbles: true }) as unknown as Event,
        );
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");
      act(() => {
        dom.query('[data-testid="outside-area"]')?.dispatchEvent(
          new dom.happyWindow.MouseEvent("mousedown", { bubbles: true }) as unknown as Event,
        );
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");
    } finally {
      dom.unmount();
    }
  });

  it("P1-5, P1-6, P2-1, P2-2: verifies SitePanel empty artwork omission, gated Setup mask, HotkeyHelp short-height CSS, and OfferView 1280x600 sizing", () => {
    // P1-5: SitePanel omits placeholder artwork box when no sprite exists
    const portalHex: ClientHexState = {
      coord: { q: 0, r: 0 },
      terrain: TERRAIN_PLAINS,
      tileId: "starting_a",
      site: {
        siteType: SITE_PORTAL,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
        isDestroyed: false,
        requiresLiberation: false,
        isSealed: false,
      },
      rampagingEnemies: [],
      enemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(createMinimalState(), [])}>
          <SitePanel isOpen siteOptions={null} hex={portalHex} onClose={() => {}} />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      expect(dom.query(".site-panel__artwork")).toBeNull();
      expect(dom.query(".site-panel__artwork-placeholder")).toBeNull();
    } finally {
      dom.unmount();
    }

    const siteCss = readFileSync(resolve(CLIENT_SRC, "components/SitePanel/SitePanel.css"), "utf8");
    expect(siteCss).toContain("clamp(84px, 16vh, 148px)");
    expect(siteCss).toContain('.site-panel__content[data-can-scroll-down="true"]');

    // P1-6: SetupScreen list fade gated strictly on data-can-scroll-down
    const setupCss = readFileSync(resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"), "utf8");
    expect(setupCss).toContain('.setup-adventure__list[data-can-scroll-down="true"]');
    expect(setupCss).toContain("@media (max-height: 680px)");

    // P2-1: HotkeyHelp short-viewport compaction
    const hotkeyCss = readFileSync(resolve(CLIENT_SRC, "components/RoundBoard/HotkeyHelp.css"), "utf8");
    expect(hotkeyCss).toContain("@media (max-height: 680px)");

    // P2-2: OfferView uses full available band at 1280x600 without 108px dead void
    const offerHeight = getPieceHeight(
      { width: 1280, height: 600 },
      [{ kind: PIECE_CARD, count: 4, hasHeading: false }],
      { maxSpreadHeight: 330, captionHeight: 16 },
    );
    expect(offerHeight).toBeGreaterThanOrEqual(290);
    expect(offerHeight + 16).toBeLessThanOrEqual(330);
  });

  it("P0 QA fix: observeElementsResize coalesces resize bursts into deferred RAF and cancels cleanly on cleanup", () => {
    const origResizeObserver = globalThis.ResizeObserver;
    const origWindow = globalThis.window;
    const triggerRef: { current: (() => void) | null } = { current: null };
    let disconnected = false;
    const queuedFrames = new Map<number, () => void>();
    let nextRafId = 1;
    const cancelledIds: number[] = [];

    class FakeResizeObserver {
      constructor(cb: ResizeObserverCallback) {
        triggerRef.current = () => cb([], this as unknown as ResizeObserver);
      }
      observe() {}
      unobserve() {}
      disconnect() {
        disconnected = true;
      }
    }

    globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
    globalThis.window = {
      requestAnimationFrame: (cb: FrameRequestCallback) => {
        const id = nextRafId++;
        queuedFrames.set(id, () => cb(0));
        return id;
      },
      cancelAnimationFrame: (id: number) => {
        cancelledIds.push(id);
        queuedFrames.delete(id);
      },
    } as unknown as Window & typeof globalThis;

    try {
      let calls = 0;
      const stop = observeElementsResize([{} as Element], () => {
        calls += 1;
      });
      // Burst of 3 resize notifications must NOT fire synchronously and must coalesce into 1 RAF
      triggerRef.current?.();
      triggerRef.current?.();
      triggerRef.current?.();
      expect(calls).toBe(0);
      expect(queuedFrames.size).toBe(1);

      const frame = Array.from(queuedFrames.values())[0];
      queuedFrames.clear();
      frame?.();
      expect(calls).toBe(1);

      // Pending RAF is cancelled and observer disconnected on cleanup
      triggerRef.current?.();
      expect(queuedFrames.size).toBe(1);
      stop();
      expect(disconnected).toBe(true);
      expect(cancelledIds).toHaveLength(1);
      expect(queuedFrames.size).toBe(0);
    } finally {
      globalThis.ResizeObserver = origResizeObserver;
      globalThis.window = origWindow;
    }
  });

  it("P1 QA fix: ActivityFeed collapses on Escape during activeCombat while yielding when a modal sits above combat", () => {
    function CombatOverlayRegistration({ extraModal }: { readonly extraModal: boolean }) {
      // Mirrors GameView.tsx:176 baseline combat overlay registration + optional higher modal (e.g. CardStage)
      useRegisterOverlay(true);
      useRegisterOverlay(extraModal);
      return null;
    }

    const combatState = createMinimalState({
      combat: {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        enemies: [],
        woundsThisCombat: 0,
        isAtFortifiedSite: false,
        isWallFortified: false,
        isCombatWon: false,
      } as unknown as ReturnType<typeof createMinimalState>["combat"],
    });

    // 1. Baseline combat overlay active -> Escape MUST collapse expanded Chronicle
    const domCombat = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(combatState, [])}>
          <CombatOverlayRegistration extraModal={false} />
          <ActivityFeed />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const toggle = domCombat.query(".activity-feed__toggle") as HTMLButtonElement | null;
      act(() => {
        toggle?.click();
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");
      act(() => {
        domCombat.happyWindow.dispatchEvent(
          new domCombat.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
        );
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("false");
    } finally {
      domCombat.unmount();
    }

    // 2. Higher modal open above combat (e.g. CardStage / UnitAbilityMenu) -> Chronicle yields Escape
    const domModal = mountInDom(
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(combatState, [])}>
          <CombatOverlayRegistration extraModal={true} />
          <ActivityFeed />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    try {
      const toggle = domModal.query(".activity-feed__toggle") as HTMLButtonElement | null;
      act(() => {
        toggle?.click();
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");
      act(() => {
        domModal.happyWindow.dispatchEvent(
          new domModal.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
        );
      });
      expect(toggle?.getAttribute("aria-expanded")).toBe("true");
    } finally {
      domModal.unmount();
    }
  });

  it("Pass 2 Wave 4 compact-viewport hardening: Setup matrix containment, RoundBoard/HeroMat short-height clearance, HotkeyHelp cascade order, and single-line GameOver pill", () => {
    // P0-1: VariantDetailCard & comparison matrix never overflow horizontally at 960x640
    const setupCss = readFileSync(resolve(CLIENT_SRC, "components/Setup/SetupScreen.css"), "utf8");
    const ledgerBlock = setupCss.slice(
      setupCss.indexOf(".setup-variant-ledger {"),
      setupCss.indexOf(".setup-variant-ledger__head {"),
    );
    expect(ledgerBlock).toContain("grid-template-columns: minmax(0, 1fr);");
    expect(ledgerBlock).toContain("overflow-x: hidden;");
    const matrixBlock = setupCss.slice(
      setupCss.indexOf(".setup-variant-ledger__matrix {"),
      setupCss.indexOf(".setup-variant-ledger__tiers {"),
    );
    expect(matrixBlock).toContain("table-layout: fixed;");
    expect(matrixBlock).toContain("white-space: normal;");
    expect(matrixBlock).not.toContain("white-space: nowrap;");
    expect(matrixBlock).toContain("@media (max-width: 1100px)");

    // P0-2: RoundBoard 6-pip single row + short-viewport compaction + HeroMat close-up scaling
    const roundBoardCss = readFileSync(resolve(CLIENT_SRC, "components/RoundBoard/RoundBoard.css"), "utf8");
    expect(roundBoardCss).toContain("min-width: 1.45em;");
    expect(roundBoardCss).toContain("@media (max-height: 680px)");
    expect(roundBoardCss).toContain("height: 4.5em;");

    const heroMatCss = readFileSync(resolve(CLIENT_SRC, "components/HeroMat/HeroMat.css"), "utf8");
    expect(heroMatCss).toContain("@media (max-height: 680px)");
    expect(heroMatCss).toContain("bottom: calc(100% + max(32px, 2.2em));");

    const heroMatTsx = readFileSync(resolve(CLIENT_SRC, "components/HeroMat/HeroMat.tsx"), "utf8");
    expect(heroMatTsx).toContain("viewport.height <= 640 ? 2.1 : TACTIC_CLOSE_UP_SCALE");

    // P1-1: HotkeyHelp 680px breakpoint stays strictly tighter than 760px + 4-col terrain at 1280x600
    const hotkeyCss = readFileSync(resolve(CLIENT_SRC, "components/RoundBoard/HotkeyHelp.css"), "utf8");
    const mq760Idx = hotkeyCss.indexOf("@media (max-height: 760px)");
    const mq680Idx = hotkeyCss.indexOf("@media (max-height: 680px)");
    const mq640Idx = hotkeyCss.indexOf("@media (max-height: 640px) and (min-width: 900px)");
    expect(mq760Idx).toBeGreaterThan(-1);
    expect(mq680Idx).toBeGreaterThan(mq760Idx);
    expect(mq640Idx).toBeGreaterThan(mq680Idx);

    const mq760Block = hotkeyCss.slice(mq760Idx, mq680Idx);
    const mq680Block = hotkeyCss.slice(mq680Idx, mq640Idx);
    const mq640Block = hotkeyCss.slice(mq640Idx);
    const parseTitleRem = (block: string) => {
      const m = block.match(/\.hotkey-help__title\s*\{\s*font-size:\s*([\d.]+)rem/);
      return m ? Number(m[1]) : Number.NaN;
    };
    const parseContentPadBottom = (block: string) => {
      const m = block.match(/\.hotkey-help__content\s*\{[^}]*padding-bottom:\s*([\d.]+)rem/);
      return m ? Number(m[1]) : Number.NaN;
    };
    expect(parseTitleRem(mq680Block)).toBeLessThan(parseTitleRem(mq760Block));
    expect(parseContentPadBottom(mq680Block)).toBeLessThan(parseContentPadBottom(mq760Block));
    expect(mq640Block).toContain("grid-template-columns: repeat(4, minmax(0, 1fr));");

    // P2: Minimized GameOverOverlay Inspect Board pill stays single-line at 960x640
    const gameOverCss = readFileSync(resolve(CLIENT_SRC, "components/Overlays/GameOverOverlay.css"), "utf8");
    const minimizedSection = gameOverCss.slice(gameOverCss.indexOf(".game-over-minimized {"));
    expect(minimizedSection).toContain(".game-over-minimized__headline");
    expect(minimizedSection).toContain(".game-over-minimized .game-over__btn");
    expect(minimizedSection.match(/white-space:\s*nowrap;/g)?.length ?? 0).toBeGreaterThanOrEqual(2);
  });
});
