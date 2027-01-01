import { describe, expect, it, mock, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { act, useEffect } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_MARCH,
  CARD_WOUND,
  COMBAT_PHASE_RANGED_SIEGE,
  ENEMY_ORC,
  ROUND_PHASE_TACTICS_SELECTION,
  TACTIC_EARLY_BIRD,
  TACTIC_PLANNING,
  TACTIC_RETHINK,
  TACTIC_THE_RIGHT_MOMENT,
  TIME_OF_DAY_DAY,
  UNIT_PEASANTS,
  UNIT_STATE_READY,
  UNIT_UTEM_SWORDSMEN,
} from "@mage-knight/shared";
import { GameContext } from "../src/contexts/GameContext";
import {
  AnimationDispatcherProvider,
  useAnimationDispatcher,
} from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider, useOverlay } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { PixiHexGrid } from "../src/components/GameBoard/PixiHexGrid";
import { PlayerHand } from "../src/components/Hand/PlayerHand";
import { TacticRow } from "../src/components/Hand/TacticRow";
import {
  EnemyTooltipContent,
  HexTooltip,
  SiteTooltipContent,
} from "../src/components/HexTooltip";
import {
  SKILL_NOROWAS_BONDS_OF_LOYALTY,
  type ClientCombatState,
  type ClientHexEnemy,
  type ClientHexState,
  type ClientSite,
  type LegalAction,
} from "../src/rust/types";
import { disposeAllTextures } from "../src/utils/pixiTextureLoader";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "./helpers/clientStateFixtures";
import {
  createMockPixiApp,
  createPixiDomHarness,
  PixiTestBinder,
  spyMockPixiApplicationInit,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

const noop = () => {};
const SITE_DUNGEON = "dungeon" as const;
const SITE_VILLAGE = "village" as const;

function createTestTexture(): Texture {
  const canvas = document.createElement("canvas");
  canvas.width = 400;
  canvas.height = 600;
  return Texture.from(canvas);
}

function extractAnimationDelays(html: string): string[] {
  const matches = [...html.matchAll(/animation-delay:([^;"]+)/g)];
  return matches.map((m) => m[1]!.trim());
}

describe("tooltip animation stagger indices", () => {
  it("SiteTooltipContent assigns sequential delays across optional sections and 0s when not animating", () => {
    const dungeon: ClientSite = {
      siteType: SITE_DUNGEON,
      owner: null,
      isConquered: false,
      isBurned: false,
      cityColor: null,
      mineColor: null,
    };

    const animatedHtml = renderToStaticMarkup(
      <SiteTooltipContent
        site={dungeon}
        isAnimating={true}
        startIndex={1}
        timeOfDay={TIME_OF_DAY_DAY}
      />
    );
    // Header(1), Divider(2), Fight(3), Reward(4), Special lines(5, 6)
    expect(extractAnimationDelays(animatedHtml)).toEqual([
      "0.08s",
      "0.16s",
      "0.24s",
      "0.32s",
      "0.4s",
      "0.48s",
    ]);

    const staticHtml = renderToStaticMarkup(
      <SiteTooltipContent
        site={dungeon}
        isAnimating={false}
        startIndex={1}
        timeOfDay={TIME_OF_DAY_DAY}
      />
    );
    expect(extractAnimationDelays(staticHtml)).toEqual(["0s", "0s", "0s", "0s", "0s", "0s"]);
  });

  it("EnemyTooltipContent assigns sequential delays for header, revealed enemies, and unrevealed footer", () => {
    const enemies: ClientHexEnemy[] = [
      { tokenId: `${ENEMY_ORC}_1`, color: "green", isRevealed: true },
      { tokenId: "unknown_beast_1", color: "brown", isRevealed: true },
      { tokenId: null, color: "gray", isRevealed: false },
    ];

    const animatedHtml = renderToStaticMarkup(
      <EnemyTooltipContent
        enemies={enemies}
        isAnimating={true}
        showHeader={true}
        startIndex={2}
      />
    );
    // Header(2), Enemy0(3), Enemy1(4), Unrevealed(5)
    expect(extractAnimationDelays(animatedHtml)).toEqual(["0.16s", "0.24s", "0.32s", "0.4s"]);

    const staticHtml = renderToStaticMarkup(
      <EnemyTooltipContent
        enemies={enemies}
        isAnimating={false}
        showHeader={true}
        startIndex={2}
      />
    );
    expect(extractAnimationDelays(staticHtml)).toEqual(["0s", "0s", "0s", "0s"]);
  });

  it("HexTooltip computes hint delay via shared tooltip animation helper", () => {
    const hex: ClientHexState = {
      coord: { q: 0, r: 0 },
      terrain: "plains",
      tileId: "starting_a",
      site: {
        siteType: SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      },
      enemies: [],
      rampagingEnemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const html = renderToStaticMarkup(
      <HexTooltip
        hex={hex}
        coord={{ q: 0, r: 0 }}
        position={{ x: 100, y: 100 }}
        hexRadius={40}
        isVisible={true}
        timeOfDay={TIME_OF_DAY_DAY}
      />
    );
    // Village has 4 lines (header, divider, interaction, special) => hint index 4 => 0.32s
    expect(html).toContain("hex-tooltip__hint");
    expect(extractAnimationDelays(html).at(-1)).toBe("0.32s");
  });
});

describe("choosing a tactic", () => {
  it("deals the cards after the Source, takes one pick a round, and deals again next round", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const sendAction = mock((_action: LegalAction) => {});

    let emitManaComplete: (() => void) | null = null;
    function AnimationEmitterBridge() {
      const { emit } = useAnimationDispatcher();
      useEffect(() => {
        emitManaComplete = () => emit("mana-source-complete");
        return () => {
          emitManaComplete = null;
        };
      }, [emit]);
      return null;
    }

    const round1Actions: LegalAction[] = [
      { SelectTactic: { tactic_id: TACTIC_EARLY_BIRD } },
      { SelectTactic: { tactic_id: TACTIC_RETHINK } },
    ];
    const round2Actions: LegalAction[] = [
      { SelectTactic: { tactic_id: TACTIC_THE_RIGHT_MOMENT } },
      { SelectTactic: { tactic_id: TACTIC_PLANNING } },
    ];
    const state = createMinimalState({
      roundPhase: ROUND_PHASE_TACTICS_SELECTION,
      turnOrder: ["player_0"],
      players: [createMinimalPlayer()],
    });
    const renderRow = (legalActions: LegalAction[]) => (
      <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction)}>
        <AnimationDispatcherProvider>
          <GameIntroProvider>
            <TacticRow viewMode="ready" isActive />
            <AnimationEmitterBridge />
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );
    const getCards = () => [...document.querySelectorAll<HTMLButtonElement>(".tactic-row__card")];
    const waitForPick = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 600)); });

    try {
      await act(async () => harness.root.render(renderRow(round1Actions)));
      expect(getCards()).toHaveLength(0);

      await act(async () => emitManaComplete?.());
      expect(getCards().map((card) => card.getAttribute("aria-label"))).toEqual(["Early Bird", "Rethink"]);

      // A second click, on either card, changes nothing once one is picked.
      await act(async () => getCards()[0]!.click());
      await act(async () => getCards()[1]!.click());
      await waitForPick();
      expect(sendAction).toHaveBeenCalledTimes(1);
      expect(sendAction).toHaveBeenLastCalledWith(round1Actions[0], 1);

      await act(async () => harness.root.render(renderRow(round2Actions)));
      await act(async () => getCards()[1]!.click());
      await waitForPick();
      expect(sendAction).toHaveBeenCalledTimes(2);
      expect(sendAction).toHaveBeenLastCalledWith(round2Actions[1], 1);
    } finally {
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("captures the pick-time epoch and cancels stale sends if the snapshot changes before the delay fires", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const sendAction = mock((_action: LegalAction, _epoch?: number) => {});

    let emitManaComplete: (() => void) | null = null;
    function AnimationEmitterBridge() {
      const { emit } = useAnimationDispatcher();
      useEffect(() => {
        emitManaComplete = () => emit("mana-source-complete");
        return () => {
          emitManaComplete = null;
        };
      }, [emit]);
      return null;
    }

    const actions1: LegalAction[] = [{ SelectTactic: { tactic_id: TACTIC_EARLY_BIRD } }];
    const actions2: LegalAction[] = [{ SelectTactic: { tactic_id: TACTIC_PLANNING } }];
    const state = createMinimalState({
      roundPhase: ROUND_PHASE_TACTICS_SELECTION,
      turnOrder: ["player_0"],
      players: [createMinimalPlayer()],
    });
    const renderRow = (legalActions: LegalAction[], epoch: number) => (
      <GameContext.Provider value={createMockGameContext(state, legalActions, sendAction, { epoch })}>
        <AnimationDispatcherProvider>
          <GameIntroProvider>
            <TacticRow viewMode="ready" isActive />
            <AnimationEmitterBridge />
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );
    const getCards = () => [...document.querySelectorAll<HTMLButtonElement>(".tactic-row__card")];

    try {
      await act(async () => harness.root.render(renderRow(actions1, 7)));
      await act(async () => emitManaComplete?.());

      // Pick tactic at epoch 7, then receive only an epoch bump (same actions1 reference)
      await act(async () => getCards()[0]!.click());
      await act(async () => harness.root.render(renderRow(actions1, 8)));

      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 600));
      });
      // Epoch-only change must cancel the stale pick from epoch 7
      expect(sendAction).toHaveBeenCalledTimes(0);

      // Next, switch tactic options at epoch 9 and confirm pick sends captured epoch 9
      await act(async () => harness.root.render(renderRow(actions2, 9)));
      await act(async () => getCards()[0]!.click());
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 600));
      });
      expect(sendAction).toHaveBeenCalledTimes(1);
      expect(sendAction).toHaveBeenLastCalledWith(actions2[0], 9);
    } finally {
      fetchSpy.mockRestore();
      await harness.cleanup();
    }
  });
});

describe("PixiHexGrid site action list lifecycle", () => {
  it("closes the site action list when player moves or enters combat and does not reopen on return", async () => {
    const harness = createPixiDomHarness();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
    const initSpy = spyMockPixiApplicationInit(1280, 800);

    const villageHex: ClientHexState = {
      coord: { q: 0, r: 0 },
      terrain: "plains",
      tileId: "starting_a",
      site: {
        siteType: SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      },
      enemies: [],
      rampagingEnemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const siteLegalActions: LegalAction[] = ["BeginInteraction"];

    const renderGrid = (position: { q: number; r: number }, combat: ClientCombatState | null) => {
      const state = createMinimalState({
        turnOrder: ["player_0"],
        players: [createMinimalPlayer({ position })],
        map: {
          hexes: { "0,0": villageHex },
          tiles: [],
          tileSlots: {},
        },
        combat,
      });

      return (
        <GameContext.Provider value={createMockGameContext(state, siteLegalActions)}>
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <CinematicProvider>
                <OverlayProvider>
                  <DebugDisplayProvider>
                    <PixiAppProvider>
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
      await act(async () => {
        harness.root.render(renderGrid({ q: 0, r: 0 }, null));
        await Promise.resolve();
      });

      const pressSpace = async () => {
        await act(async () => {
          harness.dom.window.dispatchEvent(
            new harness.dom.KeyboardEvent("keydown", { code: "Space", key: " ", bubbles: true })
          );
        });
      };

      expect(harness.host.querySelector(".site-action-list")).toBeNull();

      // Open site action list with Space at (0, 0).
      await pressSpace();
      expect(harness.host.querySelector(".site-action-list")).not.toBeNull();

      // Moving player to (1, 0) closes the site action list immediately.
      await act(async () => {
        harness.root.render(renderGrid({ q: 1, r: 0 }, null));
      });
      expect(harness.host.querySelector(".site-action-list")).toBeNull();

      // Returning to (0, 0) must NOT reopen the stale site action list.
      await act(async () => {
        harness.root.render(renderGrid({ q: 0, r: 0 }, null));
      });
      expect(harness.host.querySelector(".site-action-list")).toBeNull();

      // Reopen at (0, 0), then entering combat must close it immediately.
      await pressSpace();
      expect(harness.host.querySelector(".site-action-list")).not.toBeNull();

      const combatState: ClientCombatState = {
        phase: COMBAT_PHASE_RANGED_SIEGE,
        enemies: [],
        woundsThisCombat: 0,
        fameGained: 0,
        isAtFortifiedSite: false,
        isWallFortified: false,
        declaredAttackTargets: null,
        declaredAttackType: null,
        declaredAttackArmorNeeded: null,
        isCombatWon: false,
        isGhostlyAttack: false,
        unitsAllowed: true,
      };
      await act(async () => {
        harness.root.render(renderGrid({ q: 0, r: 0 }, combatState));
      });
      expect(harness.host.querySelector(".site-action-list")).toBeNull();
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      initSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("ignores Space from a focused hand button while keeping Space working on the board", async () => {
    const harness = createPixiDomHarness();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
    const initSpy = spyMockPixiApplicationInit(1280, 800);

    const villageHex: ClientHexState = {
      coord: { q: 0, r: 0 },
      terrain: "plains",
      tileId: "starting_a",
      site: {
        siteType: SITE_VILLAGE,
        owner: null,
        isConquered: false,
        isBurned: false,
        cityColor: null,
        mineColor: null,
      },
      enemies: [],
      rampagingEnemies: [],
      ruinsToken: null,
      shieldTokens: [],
    };
    const state = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ position: { q: 0, r: 0 } })],
      map: { hexes: { "0,0": villageHex }, tiles: [], tileSlots: {} },
    });

    try {
      await act(async () => {
        harness.root.render(
          <GameContext.Provider value={createMockGameContext(state, ["BeginInteraction"])}>
            <AnimationDispatcherProvider>
              <GameIntroProvider>
                <CinematicProvider>
                  <OverlayProvider>
                    <DebugDisplayProvider>
                      <PixiAppProvider>
                        <PixiHexGrid />
                        <button type="button" data-card-id="march">
                          Pick up March
                        </button>
                      </PixiAppProvider>
                    </DebugDisplayProvider>
                  </OverlayProvider>
                </CinematicProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>
        );
        await Promise.resolve();
      });

      const handButton = harness.host.querySelector<HTMLButtonElement>('[data-card-id="march"]');
      expect(handButton).not.toBeNull();
      handButton?.focus();

      const buttonSpace = new harness.dom.KeyboardEvent("keydown", {
        code: "Space",
        key: " ",
        bubbles: true,
        cancelable: true,
      });
      await act(async () => {
        handButton?.dispatchEvent(buttonSpace as unknown as Event);
      });
      expect(buttonSpace.defaultPrevented).toBe(false);
      expect(harness.host.querySelector(".site-action-list") === null).toBe(true);

      const board = harness.host.querySelector<HTMLElement>('[data-testid="pixi-hex-grid"]');
      const boardSpace = new harness.dom.KeyboardEvent("keydown", {
        code: "Space",
        key: " ",
        bubbles: true,
        cancelable: true,
      });
      await act(async () => {
        board?.dispatchEvent(boardSpace as unknown as Event);
      });
      expect(boardSpace.defaultPrevented).toBe(true);
      expect(harness.host.querySelector(".site-action-list") !== null).toBe(true);
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      initSpy.mockRestore();
      await harness.cleanup();
    }
  });

  it("opens SiteActionList on Space when blocked at -7 with no site actions, and omits DETAILS without a site", async () => {
    const harness = createPixiDomHarness();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
    const initSpy = spyMockPixiApplicationInit(1280, 800);

    const renderGrid = (hasSite: boolean) => {
      const hex: ClientHexState = {
        coord: { q: 0, r: 0 },
        terrain: "plains",
        tileId: "starting_a",
        site: hasSite
          ? {
              siteType: SITE_VILLAGE,
              owner: null,
              isConquered: false,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            }
          : null,
        enemies: [],
        rampagingEnemies: [],
        ruinsToken: null,
        shieldTokens: [],
      };
      const state = createMinimalState({
        turnOrder: ["player_0"],
        players: [
          createMinimalPlayer({
            position: { q: 0, r: 0 },
            reputation: -7,
            siteInteractionBlockedByReputation: true,
          }),
        ],
        map: {
          hexes: { "0,0": hex },
          tiles: [],
          tileSlots: {},
        },
        combat: null,
      });

      return (
        <GameContext.Provider value={createMockGameContext(state, ["EndTurn"])}>
          <AnimationDispatcherProvider>
            <GameIntroProvider>
              <CinematicProvider>
                <OverlayProvider>
                  <DebugDisplayProvider>
                    <PixiAppProvider>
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

    const pressSpace = async () => {
      await act(async () => {
        harness.dom.window.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { code: "Space", key: " ", bubbles: true })
        );
      });
    };

    try {
      await act(async () => {
        harness.root.render(renderGrid(true));
        await Promise.resolve();
      });

      await pressSpace();
      expect(harness.host.querySelector(".site-action-list")).not.toBeNull();
      expect(
        harness.host.querySelector('[data-testid="site-action-list-blocked-note"]')?.textContent,
      ).toContain("buy healing");
      expect(harness.host.textContent).toContain("Read about this site");

      // Empty hex adjacent to a conquered Volkare's Camp: keep the blocked note, omit DETAILS.
      await act(async () => {
        harness.root.render(renderGrid(false));
        await Promise.resolve();
      });
      expect(
        harness.host.querySelector('[data-testid="site-action-list-blocked-note"]')?.textContent,
      ).toContain("camp");
      expect(harness.host.textContent).not.toContain("Read about this site");
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      initSpy.mockRestore();
      await harness.cleanup();
    }
  });
});

describe("PlayerHand unit click with updated playerUnits", () => {
  it("opens UnitAbilityMenu for the latest player.units entry when clicked", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());

    const { app, overlayLayer } = createMockPixiApp();

    const unitActions: LegalAction[] = [
      { ActivateUnit: { unit_instance_id: "unit_0", ability_index: 0 } },
    ];

    const renderHand = (unitId: typeof UNIT_PEASANTS | typeof UNIT_UTEM_SWORDSMEN) => (
      <GameContext.Provider
        value={createMockGameContext(
          createMinimalState({
            turnOrder: ["player_0"],
            players: [
              createMinimalPlayer({
                commandTokens: 2,
                hand: [CARD_MARCH],
                units: [
                  {
                    instanceId: "unit_0",
                    unitId,
                    level: 1,
                    state: UNIT_STATE_READY,
                    wounded: false,
                    woundCount: 0,
                  },
                ],
              }),
            ],
          }),
          unitActions
        )}
      >
        <AnimationDispatcherProvider>
          <GameIntroProvider>
            <OverlayProvider>
              <PixiAppProvider>
                <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                  <CardInteractionProvider>
                    <PlayerHand />
                  </CardInteractionProvider>
                </PixiTestBinder>
              </PixiAppProvider>
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameContext.Provider>
    );

    try {
      await act(async () => {
        harness.root.render(renderHand(UNIT_PEASANTS));
        await Promise.resolve();
      });

      // Switch carousel pane to units with E (cards -> units).
      await act(async () => {
        harness.dom.window.dispatchEvent(
          new harness.dom.KeyboardEvent("keydown", { key: "e", code: "KeyE", bubbles: true })
        );
        await Promise.resolve();
        await Promise.resolve();
      });

      // Update player.units to a different unitId at index 0.
      await act(async () => {
        harness.root.render(renderHand(UNIT_UTEM_SWORDSMEN));
        await new Promise((resolve) => setTimeout(resolve, 10));
      });

      const unit = harness.host.querySelector('[data-unit-instance-id="unit_0"]') as HTMLElement | null;
      expect(unit?.getAttribute("aria-label")).toBe("Utem Swordsmen");
      await act(async () => {
        unit?.click();
      });

      // UnitAbilityMenu portals to document.body at z-index 260 and renders Utem Swordsmen (not Peasants).
      expect(harness.dom.document.body.querySelector(".unit-ability-menu")?.textContent).toContain("Utem Swordsmen");
      expect(harness.dom.document.body.textContent).not.toContain("Peasants");
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("closes UnitAbilityMenu when clicking its unit button again and clears unit overlay when switching panes", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
    const { app, overlayLayer } = createMockPixiApp();

    function OverlayProbe() {
      const { isOverlayActive } = useOverlay();
      return <div data-testid="overlay-probe">{String(isOverlayActive)}</div>;
    }

    const legalActions: LegalAction[] = [
      { ActivateUnit: { unit_instance_id: "unit_0", ability_index: 0 } },
      { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } },
    ];

    try {
      await act(async () => {
        harness.root.render(
          <GameContext.Provider
            value={createMockGameContext(
              createMinimalState({
                turnOrder: ["player_0"],
                players: [
                  createMinimalPlayer({
                    commandTokens: 2,
                    hand: [CARD_MARCH],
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
                  }),
                ],
              }),
              legalActions
            )}
          >
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <OverlayProvider>
                  <OverlayProbe />
                  <PixiAppProvider>
                    <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                      <CardInteractionProvider>
                        <PlayerHand />
                      </CardInteractionProvider>
                    </PixiTestBinder>
                  </PixiAppProvider>
                </OverlayProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>
        );
        await Promise.resolve();
      });

      const findTab = (label: string) =>
        [...harness.host.querySelectorAll<HTMLButtonElement>(".hero-mat__tab")].find((btn) =>
          btn.textContent?.includes(label)
        );

      // With the hand put away, W and E bring back what they name, as their tabs do
      const pressKey = (key: string, code: string) =>
        act(async () => {
          harness.dom.window.dispatchEvent(new harness.dom.KeyboardEvent("keydown", { key, code, bubbles: true }));
        });
      for (const [key, code, label] of [["w", "KeyW", "Hand"], ["e", "KeyE", "Units"]] as const) {
        await pressKey("3", "Digit3");
        expect(findTab(label)?.getAttribute("aria-pressed")).toBe("false");
        await pressKey(key, code);
        expect(findTab(label)?.getAttribute("aria-pressed")).toBe("true");
      }

      // Open Units tab and open the unit ability menu (portaled to document.body at z-index 260)
      await act(async () => findTab("Units")?.click());
      const unitButton = harness.host.querySelector<HTMLButtonElement>('button[data-unit-instance-id="unit_0"]');
      expect(unitButton).not.toBeNull();
      await act(async () => unitButton?.click());
      expect(harness.dom.document.body.querySelector(".unit-ability-menu")).not.toBeNull();
      expect(harness.host.querySelector('[data-testid="overlay-probe"]')?.textContent).toBe("true");

      // Finding 8: Clicking the open unit button (mousedown followed by click) must close, not reopen
      await act(async () => {
        unitButton?.dispatchEvent(
          new harness.dom.MouseEvent("mousedown", { bubbles: true }) as unknown as Event
        );
      });
      await act(async () => {
        unitButton?.click();
      });
      expect(harness.dom.document.body.querySelector(".unit-ability-menu") === null).toBe(true);

      // Reopen unit menu, then switch to Hand tab
      await act(async () => unitButton?.click());
      expect(harness.dom.document.body.querySelector(".unit-ability-menu")).not.toBeNull();
      expect(harness.host.querySelector('[data-testid="overlay-probe"]')?.textContent).toBe("true");

      // Finding 6: Switching away from Units clears the unit overlay so Hand is interactive
      await act(async () => findTab("Hand")?.click());
      expect(harness.host.querySelector('[data-testid="overlay-probe"]')?.textContent).toBe("false");
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });

  it("displays Bonds of Loyalty effective command slot total in PlayerHand Units tab and UnitRow", async () => {
    const harness = createPixiDomHarness();
    const fetchSpy = stubAtlasFetch();
    const assetsSpy = spyOn(Assets, "load").mockImplementation(async () => createTestTexture());
    const { app, overlayLayer } = createMockPixiApp();

    const state = createMinimalState({
      turnOrder: ["player_0"],
      players: [
        createMinimalPlayer({
          hero: "norowas",
          commandTokens: 1,
          skills: [SKILL_NOROWAS_BONDS_OF_LOYALTY],
          bondsOfLoyaltyUnitInstanceId: "unit_bonds",
          hand: [CARD_MARCH],
          units: [
            {
              instanceId: "unit_bonds",
              unitId: UNIT_PEASANTS,
              level: 1,
              state: UNIT_STATE_READY,
              wounded: false,
              woundCount: 0,
            },
          ],
        }),
      ],
    });

    try {
      await act(async () => {
        harness.root.render(
          <GameContext.Provider value={createMockGameContext(state, [])}>
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <OverlayProvider>
                  <PixiAppProvider>
                    <PixiTestBinder app={app} overlayLayer={overlayLayer}>
                      <CardInteractionProvider>
                        <PlayerHand />
                      </CardInteractionProvider>
                    </PixiTestBinder>
                  </PixiAppProvider>
                </OverlayProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>
        );
        await Promise.resolve();
      });

      const unitsTab = Array.from(harness.host.querySelectorAll<HTMLButtonElement>(".hero-mat__tab"))
        .find((b) => b.textContent?.startsWith("Units"));
      expect(unitsTab?.textContent).toBe("Units 1 of 2");
      expect(unitsTab?.title).toBe(
        "Your units, 1 of 2 command tokens used (E). Room for another Unit."
      );

      await act(async () => unitsTab?.click());
      expect(harness.host.querySelector('[data-testid="unit-bonds-unit_bonds"]')?.textContent).toBe(
        "Bonds of Loyalty"
      );
      // Wave 4 (P0-4): full card-sized .unit-row__empty is omitted once player owns >= 1 unit;
      // next-slot progress is surfaced via Units tab tooltip & data-next-place.
      expect(harness.host.querySelector(".unit-row__empty")).toBeNull();
      expect(harness.host.querySelector(".unit-row")?.getAttribute("data-next-place")).toBe(
        "Room for another Unit"
      );
    } finally {
      disposeAllTextures();
      assetsSpy.mockRestore();
      fetchSpy.mockRestore();
      app.destroy(true);
      await harness.cleanup();
    }
  });
});
