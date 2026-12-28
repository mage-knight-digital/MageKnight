import { describe, expect, it, mock, spyOn } from "bun:test";
import {
  Assets,
  Container,
  EventBoundary,
  FederatedContainer,
  Graphics,
  Texture,
  extensions,
  type Application,
} from "pixi.js";
import { act, useContext, useEffect, useState, type ReactNode } from "react";
import {
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  RECRUIT_SITE_KEEP,
  RECRUIT_SITE_VILLAGE,
  SCENARIO_SOLO_CONQUEST,
  TERRAIN_DESERT,
  TERRAIN_FOREST,
  TERRAIN_HILLS,
  TERRAIN_LAKE,
  TERRAIN_MOUNTAIN,
  TERRAIN_PLAINS,
  TERRAIN_SWAMP,
  TERRAIN_WASTELAND,
  TIME_OF_DAY_NIGHT,
  hexKey,
  type GameConfig,
  type HexCoord,
  type Terrain,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider, useOverlay, useRegisterOverlay } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { PixiHexGrid } from "../src/components/GameBoard/PixiHexGrid";
import { useGameBoardSelectors } from "../src/components/GameBoard/hooks/useGameBoardSelectors";
import { useHexInteraction } from "../src/components/GameBoard/hooks/useHexInteraction";
import { hexToPixel } from "../src/components/GameBoard/pixi/hexMath";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import {
  CARTOGRAPHIC_PALETTE_DAY,
  renderHexOverlays,
  type MoveHighlight,
} from "../src/components/GameBoard/pixi/rendering";
import {
  HexCostReductionOverlay,
  buildHexCostReductionModel,
} from "../src/components/Overlays/HexCostReductionOverlay";
import {
  TerrainCostReductionOverlay,
  buildTerrainCostReductionModel,
} from "../src/components/Overlays/TerrainCostReductionOverlay";
import {
  ACTION_UNDO,
  PENDING_KIND_TERRAIN_COST_REDUCTION,
  PENDING_PHASE_HEX_COST_REDUCTION,
  PENDING_PHASE_TERRAIN_COST_REDUCTION,
  type ClientHexState,
  type ClientMapState,
  type ClientPendingInfo,
  type LegalAction,
} from "../src/rust/types";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createWirePlayer,
  createWireState,
} from "./helpers/clientStateFixtures";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";
import {
  PixiAppCapture,
  createPixiDomHarness,
  spyMockPixiApplicationInit,
} from "./helpers/pixiDomHarness";

const SOLO_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_SOLO,
  scenarioId: SCENARIO_SOLO_CONQUEST,
  heroIds: ["arythea"],
  playerIds: ["player_0"],
  seats: [{ playerId: "player_0", heroId: "arythea", controller: GAME_SEAT_CONTROLLER_LOCAL }],
};

const HEX_ORIGIN: HexCoord = { q: 0, r: 0 };
const HEX_FOREST: HexCoord = { q: 1, r: 0 };
const HEX_HILLS: HexCoord = { q: 0, r: -1 };
const HEX_LAKE: HexCoord = { q: -1, r: 0 };

function makeHexState(coord: HexCoord, terrain: Terrain): ClientHexState {
  return {
    coord,
    terrain,
    tileId: "starting_a",
    site: null,
    rampagingEnemies: [],
    enemies: [],
    ruinsToken: null,
    shieldTokens: [],
  };
}

function createTestMap(): ClientMapState {
  return {
    tiles: [
      {
        centerCoord: HEX_ORIGIN,
        revealed: true,
        tileId: "starting_a",
        rotation: 0,
      },
    ],
    hexes: {
      [hexKey(HEX_ORIGIN)]: makeHexState(HEX_ORIGIN, TERRAIN_PLAINS),
      [hexKey(HEX_FOREST)]: makeHexState(HEX_FOREST, TERRAIN_FOREST),
      [hexKey(HEX_HILLS)]: makeHexState(HEX_HILLS, TERRAIN_HILLS),
      [hexKey(HEX_LAKE)]: makeHexState(HEX_LAKE, TERRAIN_LAKE),
    },
    tileSlots: {},
  };
}

function makePending(phase?: string): ClientPendingInfo {
  return {
    kind: PENDING_KIND_TERRAIN_COST_REDUCTION,
    label: "Druidic Paths",
    options: [],
    ...(phase !== undefined ? { phase } : {}),
  };
}

interface DrawInstructionStyle {
  readonly color?: number;
  readonly alpha?: number;
  readonly width?: number;
}

function readGraphicsStyles(graphics: Graphics): {
  fill: DrawInstructionStyle | null;
  stroke: DrawInstructionStyle | null;
} {
  let fill: DrawInstructionStyle | null = null;
  let stroke: DrawInstructionStyle | null = null;
  for (const instr of graphics.context.instructions) {
    const data = instr.data as { style?: DrawInstructionStyle } | undefined;
    if (instr.action === "fill" && data?.style) {
      fill = data.style;
    } else if (instr.action === "stroke" && data?.style) {
      stroke = data.style;
    }
  }
  return { fill, stroke };
}

function OverlayStateSpy({ onChange }: { readonly onChange: (isActive: boolean) => void }) {
  const { isOverlayActive } = useOverlay();
  useEffect(() => {
    onChange(isOverlayActive);
  }, [isOverlayActive, onChange]);
  return null;
}

function BlockingModalStub({ active }: { readonly active: boolean }) {
  useRegisterOverlay(active);
  return null;
}

async function flushAsync(ms = 40): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });
}

describe("terrain & hex cost reduction view-model disambiguation", () => {
  const hexAction: LegalAction = { ResolveHexCostReduction: { coordinate: HEX_FOREST } };
  const terrainAction: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_FOREST } };

  it("activates only Hex model in hex phase and only Terrain model in terrain phase", () => {
    const hexPlayer = createMinimalPlayer({ pending: makePending(PENDING_PHASE_HEX_COST_REDUCTION) });
    const terrainPlayer = createMinimalPlayer({
      pending: makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION),
    });

    const hexInHex = buildHexCostReductionModel(hexPlayer, [hexAction, ACTION_UNDO]);
    const terrainInHex = buildTerrainCostReductionModel(hexPlayer, [hexAction, terrainAction, ACTION_UNDO]);
    expect(hexInHex.isActive).toBe(true);
    expect(hexInHex.undoAction).toBe(ACTION_UNDO);
    expect(terrainInHex.isActive).toBe(false);
    expect(terrainInHex.options).toEqual([]);
    expect(terrainInHex.undoAction).toBeUndefined();

    const hexInTerrain = buildHexCostReductionModel(terrainPlayer, [hexAction, terrainAction, ACTION_UNDO]);
    const terrainInTerrain = buildTerrainCostReductionModel(terrainPlayer, [terrainAction, ACTION_UNDO]);
    expect(hexInTerrain.isActive).toBe(false);
    expect(hexInTerrain.undoAction).toBeUndefined();
    expect(terrainInTerrain.isActive).toBe(true);
    expect(terrainInTerrain.options).toEqual([{ terrain: TERRAIN_FOREST, action: terrainAction }]);
    expect(terrainInTerrain.undoAction).toBe(ACTION_UNDO);
  });

  it("stays inactive for non-owner viewers (phase undefined, empty legalActions) and mismatched actions", () => {
    const nonOwner = createMinimalPlayer({ pending: makePending(undefined) });
    expect(buildHexCostReductionModel(nonOwner, []).isActive).toBe(false);
    expect(buildTerrainCostReductionModel(nonOwner, []).isActive).toBe(false);
    expect(buildHexCostReductionModel(nonOwner, [hexAction]).isActive).toBe(false);
    expect(buildTerrainCostReductionModel(nonOwner, [terrainAction]).isActive).toBe(false);

    const hexPhaseNoActions = createMinimalPlayer({
      pending: makePending(PENDING_PHASE_HEX_COST_REDUCTION),
    });
    expect(buildHexCostReductionModel(hexPhaseNoActions, [ACTION_UNDO]).isActive).toBe(false);

    const terrainPhaseNoActions = createMinimalPlayer({
      pending: makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION),
    });
    expect(buildTerrainCostReductionModel(terrainPhaseNoActions, [ACTION_UNDO]).isActive).toBe(false);
  });
});

describe("mounted overlays + PixiHexGrid end-to-end interaction", () => {
  it("keeps OverlayContext unblocked in Hex mode, renders purple targets, dispatches exact hex clicks with epoch, and switches cleanly to Terrain mode", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const initSpy = spyMockPixiApplicationInit(800, 600);
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load
    );

    const hexForestAction: LegalAction = { ResolveHexCostReduction: { coordinate: HEX_FOREST } };
    const hexHillsAction: LegalAction = { ResolveHexCostReduction: { coordinate: HEX_HILLS } };
    const terrainPlainsAction: LegalAction = {
      ResolveTerrainCostReduction: { terrain: TERRAIN_PLAINS },
    };
    const terrainSwampAction: LegalAction = {
      ResolveTerrainCostReduction: { terrain: TERRAIN_SWAMP },
    };
    const moveHillsAction: LegalAction = { Move: { target: HEX_HILLS, cost: 3 } };

    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, actionEpoch?: number) => {
      sent.push({ action, epoch: actionEpoch });
      return true;
    });

    const overlayState = { active: false };
    const appRef: { current: Application | null } = { current: null };
    const map = createTestMap();

    const renderScene = (
      pending: ClientPendingInfo | null,
      legalActions: LegalAction[],
      epoch: number,
      myPlayerId = "player_0",
    ) => {
      const state = createMinimalState({
        timeOfDay: TIME_OF_DAY_NIGHT,
        map,
        players: [
          createMinimalPlayer({ id: "player_0", position: HEX_ORIGIN, pending }),
          createMinimalPlayer({ id: "player_1", position: HEX_HILLS, pending: null }),
        ],
      });
      return (
        <GameContext.Provider
          value={createMockGameContext(state, legalActions, sendAction, { epoch, myPlayerId })}
        >
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <CinematicProvider>
                <OverlayProvider>
                  <DebugDisplayProvider>
                    <PixiAppProvider>
                      <OverlayStateSpy
                        onChange={(active) => {
                          overlayState.active = active;
                        }}
                      />
                      <PixiAppCapture
                        onApp={(app) => {
                          appRef.current = app;
                        }}
                      />
                      <HexCostReductionOverlay />
                      <TerrainCostReductionOverlay />
                      <PixiHexGrid />
                    </PixiAppProvider>
                  </DebugDisplayProvider>
                </OverlayProvider>
              </CinematicProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>
      );
    };

    try {
      // 1. Hex mode active: HexCostReductionOverlay visible, TerrainCostReductionOverlay hidden, OverlayContext unblocked
      await act(async () => {
        harness.root.render(
          renderScene(
            makePending(PENDING_PHASE_HEX_COST_REDUCTION),
            [hexForestAction, hexHillsAction, ACTION_UNDO],
            7
          )
        );
      });
      await flushAsync();

      expect(
        harness.dom.document.querySelector('[data-testid="hex-cost-reduction-overlay"]')
      ).not.toBeNull();
      expect(
        harness.dom.document.querySelector('[data-testid="terrain-cost-reduction-overlay"]')
      ).toBeNull();
      expect(overlayState.active).toBe(false);

      expect(appRef.current).not.toBeNull();
      const hexOverlays = appRef.current!.stage.getChildByLabel("hexOverlays", true);
      expect(hexOverlays).not.toBeNull();

      const forestHex = hexOverlays!.getChildByLabel(`hex-${hexKey(HEX_FOREST)}`) as Graphics | null;
      const originHex = hexOverlays!.getChildByLabel(`hex-${hexKey(HEX_ORIGIN)}`) as Graphics | null;
      const lakeHex = hexOverlays!.getChildByLabel(`hex-${hexKey(HEX_LAKE)}`) as Graphics | null;
      expect(forestHex).not.toBeNull();
      expect(originHex).not.toBeNull();
      expect(lakeHex).not.toBeNull();

      // Eligible hex has visible purple fill & border; excluded hexes do not
      const forestStyles = readGraphicsStyles(forestHex!);
      expect(forestStyles.fill?.color).toBe(0x9966ff);
      expect(forestStyles.fill?.alpha).toBeCloseTo(0.18, 5);
      expect(forestStyles.stroke?.color).toBe(0x9966ff);
      expect(forestStyles.stroke?.width).toBe(2);
      expect(forestStyles.stroke?.alpha).toBeCloseTo(0.75, 5);

      const lakeStyles = readGraphicsStyles(lakeHex!);
      expect(lakeStyles.fill?.color).not.toBe(0x9966ff);

      // Clicking excluded hexes (player's own hex and Lake) dispatches nothing
      await act(async () => {
        originHex!.emit("pointerdown", { button: 0 } as never);
        lakeHex!.emit("pointerdown", { button: 0 } as never);
      });
      expect(sent).toHaveLength(0);

      // Clicking eligible hex dispatches exact server LegalAction reference + epoch
      await act(async () => {
        forestHex!.emit("pointerdown", { button: 0 } as never);
      });
      expect(sent).toHaveLength(1);
      expect(sent[0]?.action).toBe(hexForestAction);
      expect(sent[0]?.epoch).toBe(7);

      // 2. Updating legalActions to drop hexForestAction immediately re-renders hexOverlays
      await act(async () => {
        harness.root.render(
          renderScene(makePending(PENDING_PHASE_HEX_COST_REDUCTION), [hexHillsAction], 8)
        );
      });
      await flushAsync();

      const updatedForestHex = hexOverlays!.getChildByLabel(
        `hex-${hexKey(HEX_FOREST)}`
      ) as Graphics | null;
      const updatedHillsHex = hexOverlays!.getChildByLabel(
        `hex-${hexKey(HEX_HILLS)}`
      ) as Graphics | null;
      expect(readGraphicsStyles(updatedForestHex!).fill?.color).not.toBe(0x9966ff);
      expect(readGraphicsStyles(updatedHillsHex!).fill?.color).toBe(0x9966ff);

      // 3. Switching phase to "terrain" immediately unmounts Hex overlay, mounts Terrain overlay,
      //    sets OverlayContext active (blocking board hex clicks even when a Move action is present),
      //    and dispatches exact ResolveTerrainCostReduction + epoch
      await act(async () => {
        harness.root.render(
          renderScene(
            makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION),
            [terrainPlainsAction, terrainSwampAction, moveHillsAction, ACTION_UNDO],
            9
          )
        );
      });
      await flushAsync();

      expect(
        harness.dom.document.querySelector('[data-testid="hex-cost-reduction-overlay"]')
      ).toBeNull();
      expect(
        harness.dom.document.querySelector('[data-testid="terrain-cost-reduction-overlay"]')
      ).not.toBeNull();
      expect(overlayState.active).toBe(true);

      // Clicking the legal Move hex while TerrainCostReductionOverlay is open must be blocked
      const hillsDuringTerrain = hexOverlays!.getChildByLabel(
        `hex-${hexKey(HEX_HILLS)}`
      ) as Graphics | null;
      expect(hillsDuringTerrain).not.toBeNull();
      await act(async () => {
        hillsDuringTerrain!.emit("pointerdown", { button: 0 } as never);
      });
      expect(sent).toHaveLength(1);

      const plainsBtn = harness.dom.document.querySelector(
        `button[data-testid="terrain-cost-reduction-option-${TERRAIN_PLAINS}"]`
      ) as HTMLButtonElement | null;
      expect(plainsBtn).not.toBeNull();
      expect(plainsBtn!.textContent).toContain("Plains");

      await act(async () => {
        plainsBtn!.click();
      });
      expect(sent).toHaveLength(2);
      expect(sent[1]?.action).toBe(terrainPlainsAction);
      expect(sent[1]?.epoch).toBe(9);

      // Clearing Terrain pending unblocks PixiHexGrid so clicking the same Move hex dispatches it
      await act(async () => {
        harness.root.render(renderScene(null, [moveHillsAction], 10));
      });
      await flushAsync();
      expect(overlayState.active).toBe(false);
      const hillsAfterTerrain = hexOverlays!.getChildByLabel(
        `hex-${hexKey(HEX_HILLS)}`
      ) as Graphics | null;
      expect(hillsAfterTerrain).not.toBeNull();
      await act(async () => {
        hillsAfterTerrain!.emit("pointerdown", { button: 0 } as never);
      });
      expect(sent).toHaveLength(3);
      expect(sent[2]?.action).toBe(moveHillsAction);
      expect(sent[2]?.epoch).toBe(10);

      // 4. Starting from visible Hex targets for player_0, switching to a distinct non-owning viewer
      //    (player_1 while player_0 holds the redacted pending and legalActions is []) hides both
      //    overlays, strips purple highlight styling, and ignores hex clicks
      await act(async () => {
        harness.root.render(
          renderScene(makePending(PENDING_PHASE_HEX_COST_REDUCTION), [hexForestAction], 11, "player_0")
        );
      });
      await flushAsync();
      const ownerForestHex = hexOverlays!.getChildByLabel(
        `hex-${hexKey(HEX_FOREST)}`
      ) as Graphics | null;
      expect(readGraphicsStyles(ownerForestHex!).fill?.color).toBe(0x9966ff);

      await act(async () => {
        harness.root.render(renderScene(makePending(undefined), [], 12, "player_1"));
      });
      await flushAsync();

      expect(
        harness.dom.document.querySelector('[data-testid="hex-cost-reduction-overlay"]')
      ).toBeNull();
      expect(
        harness.dom.document.querySelector('[data-testid="terrain-cost-reduction-overlay"]')
      ).toBeNull();
      expect(overlayState.active).toBe(false);

      const nonOwnerForestHex = hexOverlays!.getChildByLabel(
        `hex-${hexKey(HEX_FOREST)}`
      ) as Graphics | null;
      expect(nonOwnerForestHex).not.toBeNull();
      expect(readGraphicsStyles(nonOwnerForestHex!).fill?.color).not.toBe(0x9966ff);
      await act(async () => {
        nonOwnerForestHex!.emit("pointerdown", { button: 0 } as never);
      });
      expect(sent).toHaveLength(3);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        initSpy.mockRestore();
        loadSpy.mockRestore();
      }
    }
  });
});

describe("HexCostReductionOverlay Undo & Escape key guards", () => {
  it("dispatches Undo with epoch on button click and Escape, but ignores Escape in editable elements or when another blocking overlay is active", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const hexAction: LegalAction = { ResolveHexCostReduction: { coordinate: HEX_FOREST } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, actionEpoch?: number) => {
      sent.push({ action, epoch: actionEpoch });
      return true;
    });

    const state = createMinimalState({
      players: [createMinimalPlayer({ pending: makePending(PENDING_PHASE_HEX_COST_REDUCTION) })],
    });

    const renderHarness = (legalActions: LegalAction[], epoch: number, blockingModalOpen = false) => (
      <OverlayProvider>
        <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction, { epoch })}>
          <BlockingModalStub active={blockingModalOpen} />
          <input data-testid="editable-input" />
          <textarea data-testid="editable-textarea" />
          <select data-testid="editable-select" />
          <div data-testid="editable-div" contentEditable />
          <HexCostReductionOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );

    try {
      await act(async () => {
        harness.root.render(renderHarness([hexAction, ACTION_UNDO], 15));
      });

      const undoBtn = harness.dom.document.querySelector(
        'button[data-testid="hex-cost-reduction-undo-btn"]'
      ) as HTMLButtonElement | null;
      expect(undoBtn).not.toBeNull();

      // Clicking Undo button sends (ACTION_UNDO, epoch)
      await act(async () => {
        undoBtn!.click();
      });
      expect(sent).toEqual([{ action: ACTION_UNDO, epoch: 15 }]);

      // Pressing Escape inside editable controls must NOT fire Undo
      for (const testId of [
        "editable-input",
        "editable-textarea",
        "editable-select",
        "editable-div",
      ]) {
        const el = harness.dom.document.querySelector(`[data-testid="${testId}"]`)!;
        await act(async () => {
          el.dispatchEvent(
            new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
          );
        });
      }
      expect(sent).toHaveLength(1);

      // Pressing Escape on document body fires Undo with epoch
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(sent).toEqual([
        { action: ACTION_UNDO, epoch: 15 },
        { action: ACTION_UNDO, epoch: 15 },
      ]);

      // When a blocking modal (e.g. OfferView) is open, Escape must NOT trigger Hex Undo
      await act(async () => {
        harness.root.render(renderHarness([hexAction, ACTION_UNDO], 16, true));
      });
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(sent).toHaveLength(2);

      // When Undo is not in legalActions, Undo button is hidden and Escape does nothing
      await act(async () => {
        harness.root.render(renderHarness([hexAction], 17, false));
      });
      expect(
        harness.dom.document.querySelector('button[data-testid="hex-cost-reduction-undo-btn"]')
      ).toBeNull();
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(sent).toHaveLength(2);
    } finally {
      await harness.cleanup();
    }
  });

  it("closes SitePanel on Escape without firing HexCostReductionOverlay Undo, keeps right-click site switching working, yields Escape to blocking overlays above SitePanel, and fires Undo on the next Escape", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const initSpy = spyMockPixiApplicationInit(800, 600);
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load
    );

    const hexAction: LegalAction = { ResolveHexCostReduction: { coordinate: HEX_FOREST } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, actionEpoch?: number) => {
      sent.push({ action, epoch: actionEpoch });
      return true;
    });

    const villageHex: ClientHexState = {
      ...makeHexState(HEX_FOREST, TERRAIN_FOREST),
      site: {
        siteType: RECRUIT_SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      },
    };
    const keepHex: ClientHexState = {
      ...makeHexState(HEX_HILLS, TERRAIN_HILLS),
      site: {
        siteType: RECRUIT_SITE_KEEP,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      },
    };
    const siteMap: ClientMapState = {
      tiles: [
        {
          centerCoord: HEX_ORIGIN,
          revealed: true,
          tileId: "starting_a",
          rotation: 0,
        },
      ],
      hexes: {
        [hexKey(HEX_ORIGIN)]: makeHexState(HEX_ORIGIN, TERRAIN_PLAINS),
        [hexKey(HEX_FOREST)]: villageHex,
        [hexKey(HEX_HILLS)]: keepHex,
      },
      tileSlots: {},
    };

    const state = createMinimalState({
      map: siteMap,
      players: [
        createMinimalPlayer({
          position: HEX_ORIGIN,
          pending: makePending(PENDING_PHASE_HEX_COST_REDUCTION),
        }),
      ],
    });

    const overlayState = { active: false };
    const appRef: { current: Application | null } = { current: null };
    const modalTracker = { escapes: 0 };

    function EscapeClosingBlockingModal({
      active,
      onClose,
    }: {
      readonly active: boolean;
      readonly onClose: () => void;
    }) {
      useRegisterOverlay(active);
      useEffect(() => {
        if (!active) return;
        const onKeyDown = (e: KeyboardEvent) => {
          if (e.key === "Escape") {
            modalTracker.escapes += 1;
            onClose();
          }
        };
        window.addEventListener("keydown", onKeyDown);
        return () => window.removeEventListener("keydown", onKeyDown);
      }, [active, onClose]);
      return null;
    }

    const renderScene = (blockingModalOpen: boolean, onCloseBlockingModal: () => void) => (
      <GameContext.Provider
        value={createMockGameContext(state, [hexAction, ACTION_UNDO], sendAction, { epoch: 19 })}
      >
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <CinematicProvider>
              <OverlayProvider>
                <DebugDisplayProvider>
                  <PixiAppProvider>
                    <OverlayStateSpy
                      onChange={(active) => {
                        overlayState.active = active;
                      }}
                    />
                    <PixiAppCapture
                      onApp={(app) => {
                        appRef.current = app;
                      }}
                    />
                    {/* Mount HexCostReductionOverlay BEFORE PixiHexGrid to match GameView order */}
                    <HexCostReductionOverlay />
                    <EscapeClosingBlockingModal
                      active={blockingModalOpen}
                      onClose={onCloseBlockingModal}
                    />
                    <PixiHexGrid />
                  </PixiAppProvider>
                </DebugDisplayProvider>
              </OverlayProvider>
            </CinematicProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );

    try {
      await act(async () => {
        harness.root.render(renderScene(false, () => {}));
      });
      await flushAsync();

      expect(appRef.current).not.toBeNull();
      const hexOverlays = appRef.current!.stage.getChildByLabel("hexOverlays", true)!;
      const villageOverlay = hexOverlays.getChildByLabel(`hex-${hexKey(HEX_FOREST)}`) as Graphics;
      const keepOverlay = hexOverlays.getChildByLabel(`hex-${hexKey(HEX_HILLS)}`) as Graphics;

      // 1. Right-clicking Village opens SitePanel while keeping OverlayContext.isOverlayActive false
      await act(async () => {
        villageOverlay.emit("rightclick", { preventDefault: () => {} } as never);
      });
      await flushAsync(20);
      expect(overlayState.active).toBe(false);
      expect(harness.dom.document.querySelector(".site-panel--open")).not.toBeNull();
      expect(harness.dom.document.querySelector(".site-panel__name")?.textContent).toContain("Village");

      // 2. Right-clicking Keep while SitePanel is open switches sites cleanly
      await act(async () => {
        keepOverlay.emit("rightclick", { preventDefault: () => {} } as never);
      });
      expect(overlayState.active).toBe(false);
      expect(harness.dom.document.querySelector(".site-panel--open")).not.toBeNull();
      expect(harness.dom.document.querySelector(".site-panel__name")?.textContent).toContain("Keep");

      // 3. When a blocking modal (e.g. OfferView) is open over SitePanel, Escape closes ONLY that modal
      const modalState = { closed: false };
      await act(async () => {
        harness.root.render(
          renderScene(true, () => {
            modalState.closed = true;
          })
        );
      });
      expect(overlayState.active).toBe(true);
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(modalTracker.escapes).toBe(1);
      expect(modalState.closed).toBe(true);
      expect(sent).toHaveLength(0);

      // Re-render with blocking modal closed: SitePanel must still be open
      await act(async () => {
        harness.root.render(renderScene(false, () => {}));
      });
      expect(overlayState.active).toBe(false);
      expect(harness.dom.document.querySelector(".site-panel--open")).not.toBeNull();
      expect(harness.dom.document.querySelector(".site-panel__name")?.textContent).toContain("Keep");

      // Repeated Escape while SitePanel is open is ignored
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true, repeat: true })
        );
      });
      expect(harness.dom.document.querySelector(".site-panel--open")).not.toBeNull();
      expect(sent).toHaveLength(0);

      // 4. First fresh Escape closes SitePanel WITHOUT dispatching HexCostReductionOverlay Undo
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(sent).toHaveLength(0);
      expect(harness.dom.document.querySelector(".site-panel--open")).toBeNull();

      // Key-repeat Escape immediately after dismissing SitePanel must NOT trigger Undo
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true, repeat: true })
        );
      });
      expect(sent).toHaveLength(0);

      // 5. Next fresh Escape (now that SitePanel is closed) DOES dispatch ACTION_UNDO with epoch
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(sent).toEqual([{ action: ACTION_UNDO, epoch: 19 }]);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        initSpy.mockRestore();
        loadSpy.mockRestore();
      }
    }
  });
});

describe("TerrainCostReductionOverlay formatting & GameProvider stale-epoch protection", () => {
  it("renders all 8 non-ocean terrain labels via shared formatter and dispatches exact actions with epoch", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const allTerrains: readonly Terrain[] = [
      TERRAIN_PLAINS,
      TERRAIN_HILLS,
      TERRAIN_FOREST,
      TERRAIN_WASTELAND,
      TERRAIN_DESERT,
      TERRAIN_SWAMP,
      TERRAIN_LAKE,
      TERRAIN_MOUNTAIN,
    ];
    const terrainActions: LegalAction[] = allTerrains.map((terrain) => ({
      ResolveTerrainCostReduction: { terrain },
    }));
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, actionEpoch?: number) => {
      sent.push({ action, epoch: actionEpoch });
      return true;
    });
    const state = createMinimalState({
      timeOfDay: TIME_OF_DAY_NIGHT,
      players: [createMinimalPlayer({ pending: makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION) })],
    });

    try {
      await act(async () => {
        harness.root.render(
          <OverlayProvider>
            <GameContext.Provider
              value={createMockGameContext(state, [...terrainActions, ACTION_UNDO], sendAction, {
                epoch: 23,
              })}
            >
              <TerrainCostReductionOverlay />
            </GameContext.Provider>
          </OverlayProvider>
        );
      });

      const expectedLabels = [
        "Plains",
        "Hills",
        "Forest",
        "Wasteland",
        "Desert",
        "Swamp",
        "Lake",
        "Mountain",
      ];
      for (let i = 0; i < allTerrains.length; i++) {
        const terrain = allTerrains[i]!;
        const btn = harness.dom.document.querySelector(
          `button[data-testid="terrain-cost-reduction-option-${terrain}"]`
        );
        expect(btn).not.toBeNull();
        expect(btn!.textContent).toBe(expectedLabels[i]!);
      }

      const desertBtn = harness.dom.document.querySelector(
        `button[data-testid="terrain-cost-reduction-option-${TERRAIN_DESERT}"]`
      ) as unknown as HTMLButtonElement | null;
      const undoBtn = harness.dom.document.querySelector(
        'button[data-testid="terrain-cost-reduction-undo-btn"]'
      ) as unknown as HTMLButtonElement | null;
      expect(desertBtn).not.toBeNull();
      expect(undoBtn).not.toBeNull();

      await act(async () => {
        desertBtn!.click();
        undoBtn!.click();
      });

      expect(sent).toEqual([
        { action: terrainActions[4]!, epoch: 23 },
        { action: ACTION_UNDO, epoch: 23 },
      ]);
    } finally {
      await harness.cleanup();
    }
  });

  it("handles Escape to Undo with epoch during terrain phase while ignoring repeat, editable targets, and missing Undo", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const plainsAction: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_PLAINS } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, actionEpoch?: number) => {
      sent.push({ action, epoch: actionEpoch });
      return true;
    });

    const renderTerrain = (pending: ClientPendingInfo | null, legalActions: LegalAction[], epoch: number) => {
      const state = createMinimalState({
        timeOfDay: TIME_OF_DAY_NIGHT,
        players: [createMinimalPlayer({ pending })],
      });
      return (
        <OverlayProvider>
          <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction, { epoch })}>
            <input data-testid="terrain-editable-input" />
            <TerrainCostReductionOverlay />
          </GameContext.Provider>
        </OverlayProvider>
      );
    };

    try {
      await act(async () => {
        harness.root.render(
          renderTerrain(
            makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION),
            [plainsAction, ACTION_UNDO],
            27
          )
        );
      });

      // Editable input Escape is ignored
      const inputEl = harness.dom.document.querySelector('[data-testid="terrain-editable-input"]')!;
      await act(async () => {
        inputEl.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true })
        );
      });
      expect(sent).toHaveLength(0);

      // Repeated Escape is ignored
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", {
            key: "Escape",
            bubbles: true,
            cancelable: true,
            repeat: true,
          })
        );
      });
      expect(sent).toHaveLength(0);

      // Fresh Escape dispatches Undo with epoch and prevents default
      const freshEscape = new harness.dom.KeyboardEvent("keydown", {
        key: "Escape",
        bubbles: true,
        cancelable: true,
      });
      await act(async () => {
        harness.dom.document.body.dispatchEvent(freshEscape);
      });
      expect(freshEscape.defaultPrevented).toBe(true);
      expect(sent).toEqual([{ action: ACTION_UNDO, epoch: 27 }]);

      // Without Undo in legalActions, Escape does nothing
      await act(async () => {
        harness.root.render(
          renderTerrain(makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION), [plainsAction], 28)
        );
      });
      await act(async () => {
        harness.dom.document.body.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true })
        );
      });
      expect(sent).toHaveLength(1);
    } finally {
      await harness.cleanup();
    }
  });

  it("drops stale-epoch TerrainCostReductionOverlay clicks in mounted GameProvider while delivering current-epoch clicks", () => {
    const plainsAction: LegalAction = { ResolveTerrainCostReduction: { terrain: TERRAIN_PLAINS } };
    const sentFrames: Array<{ type: "action"; action: LegalAction; epoch: number }> = [];
    const deliveries: {
      deliverEpoch41: (() => void) | null;
      deliverEpoch42: (() => void) | null;
      deliverEpoch43: (() => void) | null;
    } = {
      deliverEpoch41: null,
      deliverEpoch42: null,
      deliverEpoch43: null,
    };

    const terrainState = () =>
      createWireState({
        timeOfDay: TIME_OF_DAY_NIGHT,
        players: [
          createWirePlayer({
            pending: makePending(PENDING_PHASE_TERRAIN_COST_REDUCTION),
          }),
        ],
      });

    // Latches the initial epoch-41 context (with the live GameProvider.sendAction) so we can click
    // a genuinely stale TerrainCostReductionOverlay render after GameProvider advances to epoch 42.
    function FrozenEpochSnapshot({ children }: { readonly children: ReactNode }) {
      const liveCtx = useContext(GameContext);
      const [frozenCtx, setFrozenCtx] = useState<GameContextValue | null>(null);
      if (frozenCtx === null && liveCtx !== null) {
        setFrozenCtx(liveCtx);
      }
      if (!frozenCtx) return null;
      return <GameContext.Provider value={frozenCtx}>{children}</GameContext.Provider>;
    }

    const harness = mountGameProviderHarness({
      gameConfig: SOLO_CONFIG,
      initialReadyState: 1,
      onConnect: (ctx) => {
        deliveries.deliverEpoch41 = () => {
          ctx.open();
          ctx.deliverImmediate({
            type: "state_update",
            state: terrainState(),
            legal_actions: [plainsAction, ACTION_UNDO],
            epoch: 41,
            events: [],
          });
        };
        deliveries.deliverEpoch42 = () => {
          ctx.deliverImmediate({
            type: "state_update",
            state: terrainState(),
            legal_actions: [plainsAction, ACTION_UNDO],
            epoch: 42,
            events: [],
          });
        };
      },
      onClientMessage: (msg, ctx) => {
        if (msg.type !== "action") return;
        sentFrames.push(msg);
        deliveries.deliverEpoch43 = () => {
          ctx.deliverImmediate({
            type: "state_update",
            state: createWireState({
              players: [createWirePlayer({ pending: null })],
            }),
            legal_actions: ["EndTurn"],
            epoch: 43,
            events: [],
          });
        };
      },
      children: (
        <OverlayProvider>
          <div data-testid="stale-epoch-view">
            <FrozenEpochSnapshot>
              <TerrainCostReductionOverlay />
            </FrozenEpochSnapshot>
          </div>
          <div data-testid="live-epoch-view">
            <HexCostReductionOverlay />
            <TerrainCostReductionOverlay />
          </div>
        </OverlayProvider>
      ),
    });

    try {
      // Mount at epoch 41 (latches stale-epoch-view at epoch 41), then advance ONLY epoch to 42
      act(() => {
        deliveries.deliverEpoch41?.();
      });
      act(() => {
        deliveries.deliverEpoch42?.();
      });
      expect(harness.getCtx()?.epoch).toBe(42);

      // Clicking the stale epoch-41 TerrainCostReductionOverlay plate is dropped by GameProvider
      const stalePlainsBtn = harness.dom.query(
        `[data-testid="stale-epoch-view"] button[data-testid="terrain-cost-reduction-option-${TERRAIN_PLAINS}"]`
      );
      expect(stalePlainsBtn).not.toBeNull();
      act(() => {
        stalePlainsBtn!.click();
      });
      expect(sentFrames).toHaveLength(0);

      // Clicking the live epoch-42 plate sends epoch 42 once; duplicate in-flight click is dropped
      const livePlainsBtn = harness.dom.query(
        `[data-testid="live-epoch-view"] button[data-testid="terrain-cost-reduction-option-${TERRAIN_PLAINS}"]`
      );
      expect(livePlainsBtn).not.toBeNull();
      act(() => {
        livePlainsBtn!.click();
        livePlainsBtn!.click();
      });
      expect(sentFrames).toEqual([{ type: "action", action: plainsAction, epoch: 42 }]);

      act(() => {
        deliveries.deliverEpoch43?.();
      });
      expect(
        harness.dom.query(
          `[data-testid="live-epoch-view"] button[data-testid="terrain-cost-reduction-option-${TERRAIN_PLAINS}"]`
        )
      ).toBeNull();
    } finally {
      harness.dispose();
    }
  });
});

describe("useGameBoardSelectors + useHexInteraction edge cases", () => {
  it("dispatches ResolveHexCostReduction even when playerPosition is null, and blocks when !isMyTurn or isInteractionBlocked", async () => {
    const harness = createPixiDomHarness({ width: 800, height: 600 });
    const hexForestAction: LegalAction = { ResolveHexCostReduction: { coordinate: HEX_FOREST } };
    const sent: Array<{ action: LegalAction; epoch?: number }> = [];
    const sendAction = mock((action: LegalAction, actionEpoch?: number) => {
      sent.push({ action, epoch: actionEpoch });
      return true;
    });

    interface HookProbeApi {
      readonly getMoveHighlight: (coord: HexCoord) => MoveHighlight;
      readonly handleHexClick: (coord: HexCoord) => void;
      readonly hexCostReductionTargets: readonly HexCoord[];
    }
    const apiRef: { current: HookProbeApi | null } = { current: null };
    const captureApi = (api: HookProbeApi) => {
      apiRef.current = api;
    };

    function HookProbe({
      legalActions,
      playerPosition,
      isMyTurn,
      isInteractionBlocked,
      epoch,
      onApi,
    }: {
      readonly legalActions: LegalAction[];
      readonly playerPosition: HexCoord | null;
      readonly isMyTurn: boolean;
      readonly isInteractionBlocked: boolean;
      readonly epoch: number;
      readonly onApi: (api: HookProbeApi) => void;
    }) {
      const selectors = useGameBoardSelectors({
        state: null,
        hoveredHex: null,
        playerPosition,
        legalActions,
      });
      const interaction = useHexInteraction({
        validMoveTargets: selectors.validMoveTargets,
        reachableHexes: selectors.reachableHexes,
        challengeTargetHexes: selectors.challengeTargetHexes,
        hexCostReductionTargets: selectors.hexCostReductionTargets,
        playerPosition,
        sendAction,
        epoch,
        isMyTurn,
        rustMoveActions: selectors.rustMoveActions,
        rustExploreActions: selectors.rustExploreActions,
        rustChallengeActions: selectors.rustChallengeActions,
        rustHexCostReductionActions: selectors.rustHexCostReductionActions,
        isInteractionBlocked,
      });
      useEffect(() => {
        onApi({
          getMoveHighlight: interaction.getMoveHighlight,
          handleHexClick: interaction.handleHexClick,
          hexCostReductionTargets: selectors.hexCostReductionTargets,
        });
      }, [
        onApi,
        interaction.getMoveHighlight,
        interaction.handleHexClick,
        selectors.hexCostReductionTargets,
      ]);
      return null;
    }

    try {
      // playerPosition === null must still dispatch ResolveHexCostReduction
      await act(async () => {
        harness.root.render(
          <HookProbe
            legalActions={[hexForestAction]}
            playerPosition={null}
            isMyTurn
            isInteractionBlocked={false}
            epoch={31}
            onApi={captureApi}
          />
        );
      });

      expect(apiRef.current).not.toBeNull();
      expect(apiRef.current!.hexCostReductionTargets).toEqual([HEX_FOREST]);
      expect(apiRef.current!.getMoveHighlight(HEX_FOREST)).toEqual({ type: "cost_reduction" });
      expect(apiRef.current!.getMoveHighlight(HEX_LAKE)).toEqual({ type: "none" });

      apiRef.current!.handleHexClick(HEX_LAKE);
      expect(sent).toHaveLength(0);

      apiRef.current!.handleHexClick(HEX_FOREST);
      expect(sent).toEqual([{ action: hexForestAction, epoch: 31 }]);

      // isMyTurn === false blocks dispatch
      await act(async () => {
        harness.root.render(
          <HookProbe
            legalActions={[hexForestAction]}
            playerPosition={HEX_ORIGIN}
            isMyTurn={false}
            isInteractionBlocked={false}
            epoch={32}
            onApi={captureApi}
          />
        );
      });
      apiRef.current!.handleHexClick(HEX_FOREST);
      expect(sent).toHaveLength(1);

      // isInteractionBlocked === true blocks dispatch
      await act(async () => {
        harness.root.render(
          <HookProbe
            legalActions={[hexForestAction]}
            playerPosition={HEX_ORIGIN}
            isMyTurn
            isInteractionBlocked
            epoch={33}
            onApi={captureApi}
          />
        );
      });
      apiRef.current!.handleHexClick(HEX_FOREST);
      expect(sent).toHaveLength(1);
    } finally {
      await harness.cleanup();
    }
  });
});

describe("renderHexOverlays cost_reduction styling", () => {
  it("renders cost_reduction with visible purple fill and per-hex stroke (default and hovered) vs adjacent's subtle borderless fill", () => {
    const { layers } = createWorldLayers();
    const hexes: Record<string, ClientHexState> = {
      [hexKey(HEX_FOREST)]: makeHexState(HEX_FOREST, TERRAIN_FOREST),
      [hexKey(HEX_HILLS)]: makeHexState(HEX_HILLS, TERRAIN_HILLS),
      [hexKey(HEX_ORIGIN)]: makeHexState(HEX_ORIGIN, TERRAIN_PLAINS),
    };
    const getHighlight = (coord: HexCoord): MoveHighlight => {
      if (coord.q === HEX_FOREST.q && coord.r === HEX_FOREST.r) {
        return { type: "cost_reduction" };
      }
      if (coord.q === HEX_HILLS.q && coord.r === HEX_HILLS.r) {
        return { type: "adjacent", cost: 3 };
      }
      return { type: "none" };
    };

    // Unhovered pass
    renderHexOverlays(layers, hexes, getHighlight, null, () => {}, () => {});

    const costReductionGraphic = layers.hexOverlays.getChildByLabel(
      `hex-${hexKey(HEX_FOREST)}`
    ) as Graphics;
    const adjacentGraphic = layers.hexOverlays.getChildByLabel(
      `hex-${hexKey(HEX_HILLS)}`
    ) as Graphics;

    const costReductionStyle = readGraphicsStyles(costReductionGraphic);
    const adjacentStyle = readGraphicsStyles(adjacentGraphic);

    expect(costReductionStyle.fill?.color).toBe(0x9966ff);
    expect(costReductionStyle.fill?.alpha).toBeCloseTo(0.18, 5);
    expect(costReductionStyle.stroke?.color).toBe(0x9966ff);
    expect(costReductionStyle.stroke?.width).toBe(2);
    expect(costReductionStyle.stroke?.alpha).toBeCloseTo(0.75, 5);
    expect(costReductionGraphic.cursor).toBe("pointer");

    // Contrast against adjacent highlight (relies on boundaryOutline, so subtle fill & 0 strokeAlpha)
    expect(adjacentStyle.fill?.alpha).toBeCloseTo(CARTOGRAPHIC_PALETTE_DAY.reachableFillAlpha, 5);
    expect(adjacentStyle.stroke?.alpha).toBe(0);
    expect(costReductionStyle.fill!.alpha!).toBeGreaterThan(adjacentStyle.fill!.alpha!);
    expect(costReductionStyle.stroke!.alpha!).toBeGreaterThan(adjacentStyle.stroke!.alpha!);

    // Hovered pass strengthens cost_reduction fill, strokeWidth, and strokeAlpha
    renderHexOverlays(layers, hexes, getHighlight, HEX_FOREST, () => {}, () => {});
    const hoveredCostReduction = layers.hexOverlays.getChildByLabel(
      `hex-${hexKey(HEX_FOREST)}`
    ) as Graphics;
    const hoveredStyle = readGraphicsStyles(hoveredCostReduction);

    expect(hoveredStyle.fill?.color).toBe(0x9966ff);
    expect(hoveredStyle.fill?.alpha).toBeCloseTo(0.32, 5);
    expect(hoveredStyle.stroke?.color).toBe(0x9966ff);
    expect(hoveredStyle.stroke?.width).toBe(3);
    expect(hoveredStyle.stroke?.alpha).toBeCloseTo(0.95, 5);
  });

  it("constrains Pixi hit-testing to the hex fill polygon so a 3px cost_reduction stroke does not steal clicks from an adjacent excluded hex", () => {
    // Pixi's browserAll init mixes FederatedContainer into Container; ensure it is loaded in headless bun tests.
    if (typeof Container.prototype.isInteractive !== "function") {
      extensions.mixin(Container, FederatedContainer);
    }

    const { layers } = createWorldLayers();
    // Place excluded HEX_ORIGIN before hovered cost_reduction HEX_FOREST so HEX_FOREST sits on top
    // in z-order (where an unconstrained 3px stroke would bleed 1.5 world units into HEX_ORIGIN).
    const hexes: Record<string, ClientHexState> = {
      [hexKey(HEX_ORIGIN)]: makeHexState(HEX_ORIGIN, TERRAIN_PLAINS),
      [hexKey(HEX_FOREST)]: makeHexState(HEX_FOREST, TERRAIN_FOREST),
    };
    const getHighlight = (coord: HexCoord): MoveHighlight =>
      coord.q === HEX_FOREST.q && coord.r === HEX_FOREST.r
        ? { type: "cost_reduction" }
        : { type: "none" };

    renderHexOverlays(layers, hexes, getHighlight, HEX_FOREST, () => {}, () => {});

    const originGraphic = layers.hexOverlays.getChildByLabel(`hex-${hexKey(HEX_ORIGIN)}`) as Graphics;
    const forestGraphic = layers.hexOverlays.getChildByLabel(`hex-${hexKey(HEX_FOREST)}`) as Graphics;

    const originCenter = hexToPixel(HEX_ORIGIN);
    const forestCenter = hexToPixel(HEX_FOREST);
    const edgeMid = {
      x: (originCenter.x + forestCenter.x) / 2,
      y: (originCenter.y + forestCenter.y) / 2,
    };
    const dx = forestCenter.x - originCenter.x;
    const dy = forestCenter.y - originCenter.y;
    const dist = Math.hypot(dx, dy);
    const ux = dx / dist;
    const uy = dy / dist;

    // 0.5 world units inside HEX_ORIGIN is strictly within the 1.5px outer half of HEX_FOREST's 3px stroke
    const probeInsideOrigin = { x: edgeMid.x - ux * 0.5, y: edgeMid.y - uy * 0.5 };
    const probeInsideForest = { x: edgeMid.x + ux * 0.5, y: edgeMid.y + uy * 0.5 };

    // Confirm Pixi's stroke-inclusive default Graphics.containsPoint WOULD bleed into HEX_ORIGIN
    expect(forestGraphic.containsPoint(probeInsideOrigin)).toBe(true);

    // With explicit Polygon hitArea, Pixi EventBoundary hitTest resolves each side of the shared edge accurately
    const boundary = new EventBoundary(layers.hexOverlays);
    expect(boundary.hitTest(probeInsideOrigin.x, probeInsideOrigin.y)).toBe(originGraphic);
    expect(boundary.hitTest(probeInsideForest.x, probeInsideForest.y)).toBe(forestGraphic);
  });

  it("reuses hex overlay Graphics across hover updates and preserves transformed hit-testing", () => {
    if (typeof Container.prototype.isInteractive !== "function") {
      extensions.mixin(Container, FederatedContainer);
    }

    const { world, layers } = createWorldLayers();
    // Simulate a rendered frame: root stage is a renderGroup whose worldTransform is identity,
    // and world/hexOverlays carry the camera transform in relativeGroupTransform.
    const stage = new Container();
    stage.enableRenderGroup();
    stage.addChild(world);
    layers.hexOverlays.relativeGroupTransform.set(0.8, 0, 0, 0.8, 420, 310);

    const initialHexes: Record<string, ClientHexState> = {
      [hexKey(HEX_ORIGIN)]: makeHexState(HEX_ORIGIN, TERRAIN_PLAINS),
      [hexKey(HEX_HILLS)]: makeHexState(HEX_HILLS, TERRAIN_HILLS),
    };
    const getHighlight = (coord: HexCoord): MoveHighlight =>
      coord.q === HEX_HILLS.q && coord.r === HEX_HILLS.r
        ? { type: "adjacent", cost: 2 }
        : { type: "none" };

    renderHexOverlays(layers, initialHexes, getHighlight, null, () => {}, () => {});

    const hillsBeforeHover = layers.hexOverlays.getChildByLabel(
      `hex-${hexKey(HEX_HILLS)}`
    ) as Graphics;
    const boundary = new EventBoundary(stage);
    const hillsLocal = hexToPixel(HEX_HILLS);
    const hillsScreen = layers.hexOverlays.relativeGroupTransform.apply(hillsLocal);
    expect(boundary.hitTest(hillsScreen.x, hillsScreen.y)).toBe(hillsBeforeHover);

    // Trigger hover redraw and add a newly revealed hex before any renderer transform update.
    const expandedHexes: Record<string, ClientHexState> = {
      ...initialHexes,
      [hexKey(HEX_FOREST)]: makeHexState(HEX_FOREST, TERRAIN_FOREST),
    };
    renderHexOverlays(layers, expandedHexes, getHighlight, HEX_HILLS, () => {}, () => {});

    const hillsAfterHover = layers.hexOverlays.getChildByLabel(
      `hex-${hexKey(HEX_HILLS)}`
    ) as Graphics;
    const forestAdded = layers.hexOverlays.getChildByLabel(
      `hex-${hexKey(HEX_FOREST)}`
    ) as Graphics;
    const forestScreen = layers.hexOverlays.relativeGroupTransform.apply(hexToPixel(HEX_FOREST));

    expect(hillsAfterHover).toBe(hillsBeforeHover);
    expect(boundary.hitTest(hillsScreen.x, hillsScreen.y)).toBe(hillsBeforeHover);
    expect(boundary.hitTest(forestScreen.x, forestScreen.y)).toBe(forestAdded);
    expect(readGraphicsStyles(hillsAfterHover).fill?.alpha).toBeCloseTo(
      CARTOGRAPHIC_PALETTE_DAY.reachableHoverFillAlpha,
      5,
    );
  });
});
