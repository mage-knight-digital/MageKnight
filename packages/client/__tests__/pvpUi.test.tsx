import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Text, Texture } from "pixi.js";
import { act, type ReactNode } from "react";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  TACTIC_EARLY_BIRD,
  TERRAIN_PLAINS,
  UNIT_FIRE_MAGES,
  UNIT_ICE_GOLEMS,
} from "@mage-knight/shared";
import {
  CardInteractionProvider,
} from "../src/components/CardInteraction";
import { resolvePlayAnswer } from "../src/components/CardInteraction/cardPlayAnswer";
import {
  CARD_INTERACTION_ACTION_COMPLETED,
  CARD_INTERACTION_STATE_COMPLETING,
} from "../src/components/CardInteraction/types";
import { GameView } from "../src/components/GameView";
import { ChoiceSelection } from "../src/components/Overlays/ChoiceSelection";
import {
  DECISION_MANA_STEAL,
  DECISION_PREPARATION,
  PENDING_KIND_RETHINK,
  PENDING_KIND_TACTIC_DECISION,
} from "../src/components/Overlays/tacticDecision";
import {
  PvpAssignDamagePanel,
  PvpAttendanceModal,
  PvpCombatHud,
  PvpInitiationPrompt,
  PvpTargetPicker,
} from "../src/components/Pvp";
import { getUnitDisplayInfo } from "../src/components/Pvp/pvpDisplayUtils";
import { useHexInteraction } from "../src/components/GameBoard/hooks/useHexInteraction";
import { renderHexOverlays, updateHexOverlayHover } from "../src/components/GameBoard/pixi/rendering/overlays";
import { createWorldLayers } from "../src/components/GameBoard/pixi/worldLayers";
import { resolvePvpCombatSealState } from "../src/components/TurnActions/TurnActions";
import { getPvpCombatTally } from "../src/components/Combat/combatTally";
import { WaitingOverlay } from "../src/components/WaitingOverlay";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameContext } from "../src/contexts/GameContext";
import { resolveHotseatViewerPlayerId } from "../src/contexts/GameProvider";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import {
  NOTIFICATION_PVP_ALERT,
  NOTIFICATION_PVP_OUTCOME,
  deriveTurnNotification,
} from "../src/contexts/TurnNotificationContext";
import type {
  ClientGameState,
  ClientPvpCombatState,
  LegalAction,
  TileId,
} from "../src/rust";
import {
  ACTION_END_COMBAT_PHASE,
  ACTION_RESOLVE_ATTACK,
  CARD_BANNER_OF_FORTITUDE,
  PENDING_KIND_PLUNDER,
  PVP_ARTIFACT_LOCATION_DISCARD,
  PVP_ARTIFACT_LOCATION_PLAY_AREA,
  PVP_ARTIFACT_LOCATION_WOUNDED_UNIT,
  PVP_ATTENDANCE_FULL,
  PVP_ATTENDANCE_PARTIAL,
  PVP_OUTCOME_DRAW,
  PVP_OUTCOME_VICTORY_BY_RETREAT,
  PVP_PHASE_DEFENDER_ATTENDANCE,
  PVP_PHASE_MELEE,
  PVP_PHASE_RANGED_SIEGE,
  PVP_SUB_PHASE_ASSIGN_DAMAGE,
  PVP_SUB_PHASE_ATTACK,
  PVP_SUB_PHASE_BLOCK,
  PVP_TARGET_PICKER_BANNER_OF_FEAR,
  PVP_TARGET_PICKER_BURNING_SHIELD,
  PVP_TARGET_PICKER_KNOW_YOUR_PREY,
  PVP_TARGET_PICKER_POSSESS_ENEMY,
  PVP_TARGET_PICKER_SELECT_COMBAT_ENEMY,
  PVP_TARGET_PICKER_SHIELD_BASH,
  PVP_TARGET_PICKER_WINGS_OF_NIGHT,
  RUST_EVENT_PVP_ATTACK_CANCELLED,
  RUST_EVENT_PVP_COMBAT_ENDED,
  RUST_EVENT_PVP_DAMAGE_ASSIGNED,
  SITE_TYPE_KEEP,
} from "../src/rust/types";
import {
  TEST_PLAYER_0,
  TEST_PLAYER_1,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createZeroCombatAccumulator,
} from "./helpers/clientStateFixtures";
import {
  createPixiDomHarness,
  spyMockPixiApplicationInit,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

const COMBAT_HEX = { q: 1, r: 0 } as const;
const RETREAT_HEX = { q: 2, r: 0 } as const;
const TEST_TILE_ID: TileId = "core_6_blue_city";

function makePvpState(overrides: Partial<ClientPvpCombatState> = {}): ClientPvpCombatState {
  return {
    aggressorId: TEST_PLAYER_0,
    defenderId: TEST_PLAYER_1,
    combatHexCoord: COMBAT_HEX,
    isAtFortifiedSite: false,
    phase: PVP_PHASE_RANGED_SIEGE,
    subPhase: PVP_SUB_PHASE_ATTACK,
    currentAttackerId: TEST_PLAYER_1,
    defenderAttendance: PVP_ATTENDANCE_PARTIAL,
    swiftnessRemoved: false,
    consecutivePasses: 0,
    ...overrides,
  };
}

function makeBaseState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return createMinimalState({
    currentPlayerId: TEST_PLAYER_0,
    players: [
      createMinimalPlayer({
        id: TEST_PLAYER_0,
        hero: HERO_ARYTHEA,
        position: COMBAT_HEX,
        selectedTactic: TACTIC_EARLY_BIRD,
      }),
      createMinimalPlayer({
        id: TEST_PLAYER_1,
        hero: HERO_TOVAK,
        position: COMBAT_HEX,
        selectedTactic: TACTIC_EARLY_BIRD,
        armor: 3,
        units: [
          {
            instanceId: "u_fire",
            unitId: UNIT_FIRE_MAGES,
            level: 3,
            state: "ready",
            wounded: false,
            woundCount: 0,
          },
          {
            instanceId: "u_ice",
            unitId: UNIT_ICE_GOLEMS,
            level: 3,
            state: "spent",
            wounded: false,
            woundCount: 0,
          },
        ],
        attachedBanners: [
          {
            bannerId: CARD_BANNER_OF_FORTITUDE,
            unitInstanceId: "u_ice",
            isUsedThisRound: false,
          },
        ],
      }),
    ],
    map: {
      hexes: {
        "1,0": {
          coord: COMBAT_HEX,
          terrain: TERRAIN_PLAINS,
          tileId: TEST_TILE_ID,
          site: {
            siteType: SITE_TYPE_KEEP,
            owner: TEST_PLAYER_1,
            isConquered: true,
            isBurned: false,
            cityColor: null,
            mineColor: null,
          },
          rampagingEnemies: [],
          enemies: [],
          ruinsToken: null,
          shieldTokens: [TEST_PLAYER_1],
        },
        "2,0": {
          coord: RETREAT_HEX,
          terrain: TERRAIN_PLAINS,
          tileId: TEST_TILE_ID,
          site: null,
          rampagingEnemies: [],
          enemies: [],
          ruinsToken: null,
          shieldTokens: [],
        },
      },
      tiles: [],
      tileSlots: {},
    },
    ...overrides,
  });
}

async function withMounted(
  state: ClientGameState,
  viewer: string,
  legalActions: LegalAction[],
  element: ReactNode,
  fn: (ctx: {
    host: HTMLElement;
    dispatched: LegalAction[];
    rerender: (nextState: ClientGameState, nextViewer: string, nextActions: LegalAction[], nextElement: ReactNode) => Promise<void>;
  }) => Promise<void>,
) {
  const harness = createPixiDomHarness();
  const dispatched: LegalAction[] = [];

  const renderTree = async (
    s: ClientGameState,
    v: string,
    actions: LegalAction[],
    el: ReactNode,
  ) => {
    await act(async () => {
      harness.root.render(
        <GameContext.Provider
          value={createMockGameContext(
            { ...s, viewerPlayerId: v },
            actions,
            (action) => {
              dispatched.push(action);
            },
            { myPlayerId: v, epoch: 7 },
          )}
        >
          <AnimationDispatcherProvider>
            <GameIntroProvider initialComplete>
              <CinematicProvider>
                <OverlayProvider>
                  <DebugDisplayProvider>
                    <PixiAppProvider>
                      <CardInteractionProvider>{el}</CardInteractionProvider>
                    </PixiAppProvider>
                  </DebugDisplayProvider>
                </OverlayProvider>
              </CinematicProvider>
            </GameIntroProvider>
          </AnimationDispatcherProvider>
        </GameContext.Provider>,
      );
    });
  };

  try {
    await renderTree(state, viewer, legalActions, element);
    await fn({ host: harness.host, dispatched, rerender: renderTree });
  } finally {
    await harness.cleanup();
  }
}

describe("PvP client UI overlays and interactive target pickers (#1578)", () => {
  it("renders PvpInitiationPrompt with fortified note and dispatches InitiatePvp", async () => {
    const initiate: LegalAction = { InitiatePvp: { target_player_id: TEST_PLAYER_1 } };
    const moveAway: LegalAction = { Move: { target: RETREAT_HEX, cost: 2 } };
    await withMounted(
      makeBaseState(),
      TEST_PLAYER_0,
      [initiate, moveAway, "EndTurn"],
      <PvpInitiationPrompt />,
      async ({ host, dispatched }) => {
        const prompt = host.querySelector('[data-testid="pvp-initiation-prompt"]');
        expect(prompt).not.toBeNull();
        expect(prompt!.textContent).toContain("Fortified site");
        expect(prompt!.textContent).toContain("move off this hex");

        const btn = host.querySelector<HTMLButtonElement>(`[data-testid="pvp-initiate-${TEST_PLAYER_1}"]`);
        expect(btn).not.toBeNull();
        await act(async () => btn!.click());
        expect(dispatched).toEqual([initiate]);
      },
    );
  });

  it("renders PvpAttendanceModal consequences, handles Partial-only, and yields to Plunder", async () => {
    const fullAction: LegalAction = { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_FULL } };
    const partialAction: LegalAction = { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_PARTIAL } };
    const pvp = makePvpState({
      phase: PVP_PHASE_DEFENDER_ATTENDANCE,
      defenderAttendance: undefined,
      currentAttackerId: undefined,
      isAtFortifiedSite: true,
    });
    const base = makeBaseState({ currentPlayerId: TEST_PLAYER_1, pvpCombat: pvp });

    await withMounted(
      base,
      TEST_PLAYER_1,
      [fullAction, partialAction],
      <PvpAttendanceModal />,
      async ({ host, dispatched, rerender }) => {
        const modal = host.querySelector('[data-testid="pvp-attendance-modal"]');
        expect(modal).not.toBeNull();
        expect(modal!.textContent).toContain("Keep (Fortified)");
        expect(modal!.textContent).toContain("ownership of this Keep transfers");
        expect(modal!.textContent).toContain("Double pass in Melee ends in a draw");

        const partialBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-partial"]');
        expect(partialBtn).not.toBeNull();
        await act(async () => partialBtn!.click());
        expect(dispatched).toEqual([partialAction]);

        // Only Partial available -> shows unavailable Full explanation.
        await rerender(base, TEST_PLAYER_1, [partialAction], <PvpAttendanceModal />);
        expect(host.querySelector('[data-testid="pvp-attendance-full"]')).toBeNull();
        expect(host.textContent).toContain("no non-Wound cards in hand");

        // Yields to Plunder decision.
        const plunderState = makeBaseState({
          currentPlayerId: TEST_PLAYER_1,
          pvpCombat: pvp,
          players: base.players.map((p) =>
            p.id === TEST_PLAYER_1
              ? {
                  ...p,
                  pending: { kind: PENDING_KIND_PLUNDER, label: "Plunder?", options: ["Yes", "No"] },
                }
              : p,
          ),
        });
        await rerender(plunderState, TEST_PLAYER_1, [fullAction, partialAction], <PvpAttendanceModal />);
        expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).toBeNull();
      },
    );
  });

  it("keeps pre-attendance Sparing Power and other tactic prompts accessible in GameView", async () => {
    const initSpy = spyMockPixiApplicationInit();
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load,
    );
    const pvp = makePvpState({
      phase: PVP_PHASE_DEFENDER_ATTENDANCE,
      defenderAttendance: undefined,
      currentAttackerId: undefined,
    });
    const base = makeBaseState({ currentPlayerId: TEST_PLAYER_1, pvpCombat: pvp });
    const withSparingPower: ClientGameState = {
      ...base,
      players: base.players.map((p) =>
        p.id === TEST_PLAYER_1
          ? {
              ...p,
              pending: {
                kind: "tactic_decision",
                label: "Sparing Power",
                options: ["1"],
              },
            }
          : p,
      ),
    };
    const takeAction: LegalAction = { ResolveTacticDecision: { data: { type: "sparing_power_take" } } };
    const sparingActions: LegalAction[] = [
      { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_FULL } },
      { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_PARTIAL } },
      { ResolveTacticDecision: { data: { type: "sparing_power_stash" } } },
      takeAction,
    ];

    const withManaStealNoPvp: ClientGameState = makeBaseState({
      currentPlayerId: TEST_PLAYER_1,
      players: base.players.map((p) =>
        p.id === TEST_PLAYER_1
          ? {
              ...p,
              pending: {
                kind: PENDING_KIND_TACTIC_DECISION,
                label: "Mana Steal",
                options: ["0"],
              },
            }
          : p,
      ),
    });
    const manaStealAction: LegalAction = {
      ResolveTacticDecision: { data: { type: DECISION_MANA_STEAL, die_index: 0 } },
    };
    const manaStealActions: LegalAction[] = [
      { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_FULL } },
      { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_PARTIAL } },
      manaStealAction,
    ];
    const withManaStealPvp: ClientGameState = { ...withManaStealNoPvp, pvpCombat: pvp };
    const withResolvedTacticPvp: ClientGameState = {
      ...base,
      players: base.players.map((p) =>
        p.id === TEST_PLAYER_1 ? { ...p, pending: null } : p,
      ),
      pvpCombat: pvp,
    };
    const attendanceOnlyActions: LegalAction[] = [
      { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_FULL } },
      { ChoosePvpAttendance: { attendance: PVP_ATTENDANCE_PARTIAL } },
    ];
    const withPreparationPvp: ClientGameState = {
      ...base,
      players: base.players.map((p) =>
        p.id === TEST_PLAYER_1
          ? {
              ...p,
              pending: {
                kind: PENDING_KIND_TACTIC_DECISION,
                label: "Preparation",
                options: [],
                cardIds: ["march"],
              },
            }
          : p,
      ),
      pvpCombat: pvp,
    };
    const preparationActions: LegalAction[] = [
      ...attendanceOnlyActions,
      { ResolveTacticDecision: { data: { type: DECISION_PREPARATION, deck_card_index: 0 } } },
    ];
    const withRethinkPvp: ClientGameState = {
      ...base,
      players: base.players.map((p) =>
        p.id === TEST_PLAYER_1
          ? {
              ...p,
              hand: ["march"],
              pending: {
                kind: PENDING_KIND_RETHINK,
                label: "Rethink",
                options: [],
              },
            }
          : p,
      ),
      pvpCombat: pvp,
    };
    const rethinkActions: LegalAction[] = [
      ...attendanceOnlyActions,
      { SubsetSelect: { index: 0 } },
      "SubsetConfirm",
    ];
    const assertInlineReturnControl = (host: HTMLElement): HTMLButtonElement => {
      const backBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-back-to-attendance-btn"]');
      expect(backBtn).not.toBeNull();
      const overlay = host.querySelector(".table-question");
      expect(overlay).not.toBeNull();
      expect(overlay?.contains(backBtn!)).toBe(true);
      expect(host.querySelector(".pvp-shell")).toBeNull();
      const focusable = [...overlay!.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
      expect(focusable).toContain(backBtn!);
      return backBtn!;
    };
    try {
      // 1. Sparing Power renders inline inside PvpAttendanceModal without double-mounting a second TableQuestion.
      await withMounted(
        withSparingPower,
        TEST_PLAYER_1,
        sparingActions,
        <GameView />,
        async ({ host, dispatched, rerender }) => {
          await act(async () => {
            // GameView mounts PvpCombatOverlays behind React.lazy; await the dynamic
            // import explicitly so Suspense never races React's act() flush on slow I/O.
            await import("../src/components/Pvp/PvpCombatOverlays");
            await Promise.resolve();
            await Promise.resolve();
          });
          expect(host.querySelectorAll('[data-testid="pvp-attendance-modal"]')).toHaveLength(1);
          expect(host.querySelectorAll(".table-question")).toHaveLength(1);
          expect(host.textContent).toContain("Put one more under it");
          const takeBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-sparing-take"]');
          expect(takeBtn?.textContent).toContain("Take them into your hand");
          await act(async () => takeBtn!.click());
          expect(dispatched).toEqual([takeAction]);

          // 2. Control render (no PvP): real ManaStealDecision renders its heading without return control.
          await rerender(withManaStealNoPvp, TEST_PLAYER_1, [manaStealAction], <GameView />);
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).toBeNull();
          expect(host.querySelector('[data-testid="pvp-back-to-attendance-btn"]')).toBeNull();
          expect(host.textContent).toContain("Which die do you steal from the Source?");

          // 3. During Defender Attendance: launcher opens ManaStealDecision with inline return control inside TableQuestion.
          await rerender(withManaStealPvp, TEST_PLAYER_1, manaStealActions, <GameView />);
          let openBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-open-tactic"]');
          expect(openBtn?.textContent).toContain("Use Mana Steal before Attendance");
          await act(async () => openBtn!.click());
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).toBeNull();
          expect(host.textContent).toContain("Which die do you steal from the Source?");
          let backBtn = assertInlineReturnControl(host);
          await act(async () => backBtn.click());
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).not.toBeNull();

          // 4. Preparation renders inline return control inside its TableQuestion / PiecePicker.
          await rerender(withPreparationPvp, TEST_PLAYER_1, preparationActions, <GameView />);
          openBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-open-tactic"]');
          expect(openBtn?.textContent).toContain("Use Preparation before Attendance");
          await act(async () => openBtn!.click());
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).toBeNull();
          expect(host.textContent).toContain("Take any card from your Deed deck");
          backBtn = assertInlineReturnControl(host);
          await act(async () => backBtn.click());
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).not.toBeNull();

          // 5. Rethink renders inline return control inside its TableQuestion / PiecePicker.
          await rerender(withRethinkPvp, TEST_PLAYER_1, rethinkActions, <GameView />);
          openBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-open-tactic"]');
          expect(openBtn?.textContent).toContain("Use Rethink before Attendance");
          await act(async () => openBtn!.click());
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).toBeNull();
          expect(host.textContent).toContain("Rethink your hand");
          backBtn = assertInlineReturnControl(host);
          await act(async () => backBtn.click());
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).not.toBeNull();

          // 6. Opening and resolving Mana Steal clears session key so next combat does not auto-open it.
          await rerender(withManaStealPvp, TEST_PLAYER_1, manaStealActions, <GameView />);
          openBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-open-tactic"]');
          await act(async () => openBtn!.click());
          expect(host.textContent).toContain("Which die do you steal from the Source?");
          await rerender(withResolvedTacticPvp, TEST_PLAYER_1, attendanceOnlyActions, <GameView />);
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).not.toBeNull();
          await rerender(withManaStealPvp, TEST_PLAYER_1, manaStealActions, <GameView />);
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).not.toBeNull();
          expect(host.textContent).not.toContain("Which die do you steal from the Source?");

          // 7. Changing viewer clears session key so returning to TEST_PLAYER_1 does not auto-open it.
          openBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-attendance-open-tactic"]');
          await act(async () => openBtn!.click());
          expect(host.textContent).toContain("Which die do you steal from the Source?");
          await rerender(withManaStealPvp, TEST_PLAYER_0, attendanceOnlyActions, <GameView />);
          await rerender(withManaStealPvp, TEST_PLAYER_1, manaStealActions, <GameView />);
          expect(host.querySelector('[data-testid="pvp-attendance-modal"]')).not.toBeNull();
          expect(host.textContent).not.toContain("Which die do you steal from the Source?");
        },
      );
    } finally {
      loadSpy.mockRestore();
      fetchSpy.mockRestore();
      initSpy.mockRestore();
    }
  });

  it("renders PvpCombatHud with Swiftness, passes, elements, manaSpent, unit contributions, and Banner of Fear", async () => {
    const fearAction: LegalAction = {
      UseBannerFear: {
        unit_instance_id: "u_agg_0",
        enemy_instance_id: "u_fire",
        attack_index: 0,
      },
    };
    const pvp = makePvpState({
      phase: PVP_PHASE_RANGED_SIEGE,
      subPhase: PVP_SUB_PHASE_BLOCK,
      currentAttackerId: TEST_PLAYER_1,
      swiftnessRemoved: false,
      consecutivePasses: 1,
      isAtFortifiedSite: true,
      pendingAttack: {
        elements: { physical: 2, fire: 4, ice: 0, coldFire: 1 },
        totalAttack: 7,
        remainingDamage: 7,
        blockApplied: 0,
        isMelee: false,
        heroContributed: true,
        manaSpent: 2,
        contributions: [
          {
            unitInstanceId: "u_fire",
            elements: { physical: 0, fire: 4, ice: 0, coldFire: 0 },
            prevented: false,
          },
          {
            unitInstanceId: "u_ice",
            elements: { physical: 0, fire: 0, ice: 2, coldFire: 0 },
            prevented: true,
          },
        ],
      },
    });
    await withMounted(
      makeBaseState({ currentPlayerId: TEST_PLAYER_0, pvpCombat: pvp }),
      TEST_PLAYER_0,
      [fearAction, ACTION_END_COMBAT_PHASE],
      <PvpCombatHud />,
      async ({ host, dispatched, rerender }) => {
        expect(host.querySelector('[data-testid="pvp-role-badge"]')?.textContent).toContain("You are Blocking");
        expect(host.querySelector('[data-testid="pvp-swiftness-badge"]')?.textContent).toContain("Swift-like (2:1 Block)");
        expect(host.querySelector('[data-testid="pvp-pass-counter"]')?.textContent).toContain("Passes: 1/2 (next pass advances to Melee)");
        expect(host.querySelector('[data-testid="pvp-attack-elements"]')?.textContent).toContain("4 Fire");
        expect(host.querySelector('[data-testid="pvp-mana-spent-badge"]')?.textContent).toContain("Mana spent: 2 (scales Cold Toughness)");
        expect(host.querySelector('[data-testid="pvp-contribution-u_fire"]')?.getAttribute("data-prevented")).toBe("false");
        expect(host.querySelector('[data-testid="pvp-contribution-u_ice"]')?.getAttribute("data-prevented")).toBe("true");

        const fearBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-banner-fear-u_fire"]');
        expect(fearBtn).not.toBeNull();
        await act(async () => fearBtn!.click());
        expect(dispatched).toEqual([fearAction]);

        // Multiple Banner of Fear sources targeting the same unit render distinct testIds and labels.
        const secondFearAction: LegalAction = {
          UseBannerFear: {
            unit_instance_id: "u_agg_1",
            enemy_instance_id: "u_fire",
            attack_index: 0,
          },
        };
        await rerender(
          makeBaseState({ currentPlayerId: TEST_PLAYER_0, pvpCombat: pvp }),
          TEST_PLAYER_0,
          [fearAction, secondFearAction, ACTION_END_COMBAT_PHASE],
          <PvpCombatHud />,
        );
        expect(host.querySelector('[data-testid="pvp-banner-fear-u_agg_0-u_fire"]')).not.toBeNull();
        expect(host.querySelector('[data-testid="pvp-banner-fear-u_agg_1-u_fire"]')).not.toBeNull();

        // 0 consecutive passes in Ranged & Siege reports 2 consecutive passes.
        await rerender(
          makeBaseState({
            currentPlayerId: TEST_PLAYER_0,
            pvpCombat: makePvpState({
              phase: PVP_PHASE_RANGED_SIEGE,
              subPhase: PVP_SUB_PHASE_ATTACK,
              consecutivePasses: 0,
            }),
          }),
          TEST_PLAYER_0,
          [ACTION_END_COMBAT_PHASE],
          <PvpCombatHud />,
        );
        expect(host.querySelector('[data-testid="pvp-pass-counter"]')?.textContent).toContain("Passes: 0/2 (2 consecutive passes advance to Melee)");

        // 0 consecutive passes in Melee reports 2 consecutive passes end in a Draw.
        await rerender(
          makeBaseState({
            currentPlayerId: TEST_PLAYER_0,
            pvpCombat: makePvpState({
              phase: PVP_PHASE_MELEE,
              subPhase: PVP_SUB_PHASE_ATTACK,
              consecutivePasses: 0,
            }),
          }),
          TEST_PLAYER_0,
          [ACTION_END_COMBAT_PHASE],
          <PvpCombatHud />,
        );
        expect(host.querySelector('[data-testid="pvp-pass-counter"]')?.textContent).toContain("Passes: 0/2 (2 consecutive passes end in a Draw)");

        // Swiftness removed + Melee 1-pass copy.
        await rerender(
          makeBaseState({
            currentPlayerId: TEST_PLAYER_0,
            pvpCombat: makePvpState({
              phase: PVP_PHASE_MELEE,
              subPhase: PVP_SUB_PHASE_BLOCK,
              swiftnessRemoved: true,
              consecutivePasses: 1,
            }),
          }),
          TEST_PLAYER_0,
          [ACTION_END_COMBAT_PHASE],
          <PvpCombatHud />,
        );
        expect(host.querySelector('[data-testid="pvp-swiftness-badge"]')?.textContent).toContain("Swiftness Removed (1:1 Block)");
        expect(host.querySelector('[data-testid="pvp-pass-counter"]')?.textContent).toContain("next pass ends in a Draw");
      },
    );
  });

  it("renders PvpAssignDamagePanel for hero/units/Taunt/StealArtifact/ForceRetreat and highlights retreat hexes", async () => {
    const heroAction: LegalAction = "AssignPvpDamageToHero";
    const unitAction: LegalAction = { AssignPvpDamageToUnit: { unit_instance_id: "u_ice" } };
    const stealDiscard: LegalAction = {
      StealPvpArtifact: { card_id: "ruby_ring", location: PVP_ARTIFACT_LOCATION_DISCARD },
    };
    const stealPlay: LegalAction = {
      StealPvpArtifact: { card_id: "sapphire_ring", location: PVP_ARTIFACT_LOCATION_PLAY_AREA },
    };
    const stealWounded: LegalAction = {
      StealPvpArtifact: {
        card_id: "banner_of_courage",
        location: PVP_ARTIFACT_LOCATION_WOUNDED_UNIT,
        unit_instance_id: "u_fire",
      },
    };
    const retreatAction: LegalAction = {
      ForcePvpRetreat: { destination: RETREAT_HEX, cost: 2 },
    };

    const pvp = makePvpState({
      phase: PVP_PHASE_MELEE,
      subPhase: PVP_SUB_PHASE_ASSIGN_DAMAGE,
      currentAttackerId: TEST_PLAYER_0,
      pendingAttack: {
        elements: { physical: 0, fire: 8, ice: 0, coldFire: 0 },
        totalAttack: 8,
        remainingDamage: 6,
        blockApplied: 2,
        isMelee: true,
        heroContributed: true,
        tauntRedirectUnitId: "u_ice",
        manaSpent: 0,
      },
      unitStats: {
        u_ice: {
          effectiveArmor: 3,
          effectiveResistances: ["ice"],
          damageCost: 6,
        },
      },
    });

    await withMounted(
      makeBaseState({ currentPlayerId: TEST_PLAYER_0, pvpCombat: pvp }),
      TEST_PLAYER_0,
      [heroAction, unitAction, stealDiscard, stealPlay, stealWounded, retreatAction, ACTION_END_COMBAT_PHASE, "Undo"],
      <PvpAssignDamagePanel />,
      async ({ host, dispatched, rerender }) => {
        expect(host.querySelector('[data-testid="pvp-remaining-damage"]')?.textContent).toBe("6 left");
        expect(host.querySelector('[data-testid="pvp-taunt-redirect-banner"]')?.textContent).toContain("Ice Golems");

        const iceBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-assign-unit-u_ice"]');
        expect(iceBtn?.getAttribute("data-taunt-mandatory")).toBe("true");
        expect(iceBtn?.textContent).toContain("Armor 3 (printed 4)");
        expect(iceBtn?.textContent).toContain("2× resisted");
        expect(iceBtn?.textContent).toContain("Banner of Fortitude");

        const heroBtn = host.querySelector<HTMLButtonElement>('[data-testid="pvp-assign-hero-btn"]');
        expect(heroBtn?.textContent).toContain("Costs 3 damage (1 Wound before wound prevention)");

        await act(async () => heroBtn?.click());
        await act(async () => iceBtn!.click());
        await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-steal-artifact-discard-ruby_ring"]')?.click());
        await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-steal-artifact-play_area-sapphire_ring"]')?.click());
        await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-steal-artifact-wounded_unit-banner_of_courage-u_fire"]')?.click());
        await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-force-retreat-2-0"]')?.click());
        await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-assign-done-btn"]')?.click());
        await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-assign-undo-btn"]')?.click());

        expect(dispatched).toEqual([
          heroAction,
          unitAction,
          stealDiscard,
          stealPlay,
          stealWounded,
          retreatAction,
          ACTION_END_COMBAT_PHASE,
          "Undo",
        ]);

        // After Taunt unit absorbs damage, tauntRedirectUnitId remains on pendingAttack
        // but u_ice is no longer in unitDamageOptions -> mandatory banner must disappear.
        await rerender(
          makeBaseState({ currentPlayerId: TEST_PLAYER_0, pvpCombat: pvp }),
          TEST_PLAYER_0,
          [heroAction, ACTION_END_COMBAT_PHASE],
          <PvpAssignDamagePanel />,
        );
        expect(host.querySelector('[data-testid="pvp-taunt-redirect-banner"]')).toBeNull();

        // When unitStats is omitted (e.g. older server), do not quote printed armor as exact damage cost.
        const withoutStatsPvp = makePvpState({
          phase: PVP_PHASE_MELEE,
          subPhase: PVP_SUB_PHASE_ASSIGN_DAMAGE,
          currentAttackerId: TEST_PLAYER_0,
          pendingAttack: {
            elements: { physical: 0, fire: 8, ice: 0, coldFire: 0 },
            totalAttack: 8,
            remainingDamage: 8,
            blockApplied: 0,
            isMelee: true,
            heroContributed: true,
            manaSpent: 0,
          },
        });
        await rerender(
          makeBaseState({ currentPlayerId: TEST_PLAYER_0, pvpCombat: withoutStatsPvp }),
          TEST_PLAYER_0,
          [unitAction, ACTION_END_COMBAT_PHASE],
          <PvpAssignDamagePanel />,
        );
        expect(host.querySelector('[data-testid="pvp-assign-unit-u_ice"]')?.textContent).toContain(
          "Cost varies by resistance",
        );
      },
    );

    // Verify useHexInteraction highlights pvp_retreat with cost and dispatches ForcePvpRetreat.
    const hexDispatched: LegalAction[] = [];
    let interaction!: ReturnType<typeof useHexInteraction>;
    function Probe() {
      interaction = useHexInteraction({
        validMoveTargets: [],
        reachableHexes: [],
        challengeTargetHexes: [],
        hexCostReductionTargets: [],
        pvpRetreatTargets: [{ hex: RETREAT_HEX, cost: 2 }],
        rustPvpRetreatActions: new Map([["2,0", retreatAction]]),
        playerPosition: COMBAT_HEX,
        sendAction: (a) => {
          hexDispatched.push(a);
        },
        isMyTurn: false,
      });
      return null;
    }
    const harness = createPixiDomHarness();
    try {
      await act(async () => {
        harness.root.render(<Probe />);
      });
      expect(interaction.getMoveHighlight(RETREAT_HEX)).toEqual({ type: "pvp_retreat", cost: 2 });
      interaction.handleHexClick(RETREAT_HEX);
      expect(hexDispatched).toEqual([retreatAction]);
    } finally {
      await harness.cleanup();
    }
  });

  it("renders all 7 PvpTargetPicker kinds, excludes resisted units, and suppresses ChoiceSelection/UnifiedCardMenu", async () => {
    const pickerCases = [
      {
        kind: PVP_TARGET_PICKER_SELECT_COMBAT_ENEMY,
        excludedResistance: "fire" as const,
        excludedUnitIds: ["u_fire"],
        options: [{ choiceIndex: 0, unitInstanceId: "u_ice", isOpponentAttack: false, isDone: false, label: "Ice Golems" }],
        expectedHeading: "Select Combat Target",
      },
      {
        kind: PVP_TARGET_PICKER_KNOW_YOUR_PREY,
        options: [
          { choiceIndex: 0, unitInstanceId: "u_fire", isOpponentAttack: false, isDone: false, label: "Fire Mages" },
          { choiceIndex: 1, isOpponentAttack: true, isDone: false, label: "Opponent Attack" },
        ],
        expectedHeading: "Know Your Prey",
      },
      {
        kind: PVP_TARGET_PICKER_BURNING_SHIELD,
        excludedResistance: "fire" as const,
        excludedUnitIds: ["u_fire"],
        options: [{ choiceIndex: 0, unitInstanceId: "u_ice", isOpponentAttack: false, isDone: false, label: "Ice Golems" }],
        expectedHeading: "Burning Shield",
      },
      {
        kind: PVP_TARGET_PICKER_SHIELD_BASH,
        excludedResistance: "ice" as const,
        excludedUnitIds: ["u_ice"],
        armorReduction: 3,
        options: [{ choiceIndex: 0, unitInstanceId: "u_fire", isOpponentAttack: false, isDone: false, label: "Fire Mages" }],
        expectedHeading: "Shield Bash",
      },
      {
        kind: PVP_TARGET_PICKER_WINGS_OF_NIGHT,
        targetsSoFar: 1,
        options: [
          { choiceIndex: 0, isOpponentAttack: false, isDone: true, label: "Done" },
          { choiceIndex: 1, unitInstanceId: "u_fire", isOpponentAttack: false, isDone: false, label: "Fire Mages" },
        ],
        expectedHeading: "Wings of Night",
      },
      {
        kind: PVP_TARGET_PICKER_BANNER_OF_FEAR,
        targetsSoFar: 1,
        options: [
          { choiceIndex: 0, isOpponentAttack: false, isDone: true, label: "Done" },
          { choiceIndex: 1, unitInstanceId: "u_fire", isOpponentAttack: false, isDone: false, label: "Fire Mages" },
        ],
        expectedHeading: "Banner of Fear",
      },
      {
        kind: PVP_TARGET_PICKER_POSSESS_ENEMY,
        options: [{ choiceIndex: 0, unitInstanceId: "u_ice", isOpponentAttack: false, isDone: false, label: "Ice Golems" }],
        expectedHeading: "Possess Enemy",
      },
    ];

    for (const testCase of pickerCases) {
      const pending = {
        kind: "choice",
        label: testCase.expectedHeading,
        options: testCase.options.map((o) => o.label),
        pvpTargetPicker: {
          kind: testCase.kind,
          excludedResistance: testCase.excludedResistance,
          excludedUnitIds: testCase.excludedUnitIds,
          armorReduction: testCase.armorReduction,
          targetsSoFar: testCase.targetsSoFar,
          options: testCase.options,
        },
      };
      const base = makeBaseState({
        pvpCombat: makePvpState({
          phase: PVP_PHASE_MELEE,
          subPhase: PVP_SUB_PHASE_BLOCK,
          currentAttackerId: TEST_PLAYER_1,
          unitStats: {
            u_fire: { effectiveArmor: 4, effectiveResistances: ["fire"] },
            u_ice: { effectiveArmor: 3, effectiveResistances: ["ice"] },
          },
        }),
      });
      const state: ClientGameState = {
        ...base,
        players: base.players.map((p) => (p.id === TEST_PLAYER_0 ? { ...p, pending } : p)),
      };
      const actions: LegalAction[] = testCase.options.map((opt) => ({
        ResolveChoice: { choice_index: opt.choiceIndex },
      }));

      // Card play answer must complete card interaction rather than double-rendering UnifiedCardMenu.
      expect(
        resolvePlayAnswer(
          {
            type: CARD_INTERACTION_STATE_COMPLETING,
            cardId: "shield_bash",
            cardIndex: 0,
            snapshotEpoch: 6,
            cardActions: { handIndex: 0, cardId: "shield_bash", powered: [], sideways: [] },
          },
          { epoch: 7, hasChoices: true, pending },
        ),
      ).toEqual({ type: CARD_INTERACTION_ACTION_COMPLETED });

      await withMounted(
        state,
        TEST_PLAYER_0,
        actions,
        <>
          <ChoiceSelection />
          <PvpTargetPicker />
        </>,
        async ({ host, dispatched }) => {
          expect(host.querySelectorAll('[data-testid="pvp-target-picker"]')).toHaveLength(1);
          expect(host.querySelector(".choice-plates")).toBeNull();
          expect(host.textContent).toContain(testCase.expectedHeading);

          if (testCase.excludedResistance) {
            expect(host.querySelector('[data-testid="pvp-picker-exclusion"]')?.textContent).toContain(
              testCase.excludedResistance === "fire" ? "Fire" : "Ice",
            );
          }
          for (const uid of testCase.excludedUnitIds ?? []) {
            const el = host.querySelector(`[data-testid="pvp-excluded-unit-${uid}"]`);
            expect(el?.getAttribute("aria-disabled")).toBe("true");
          }

          if (testCase.kind === PVP_TARGET_PICKER_KNOW_YOUR_PREY) {
            await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-target-opponent-attack"]')?.click());
            expect(dispatched).toEqual([{ ResolveChoice: { choice_index: 1 } }]);
          } else if (
            testCase.kind === PVP_TARGET_PICKER_WINGS_OF_NIGHT ||
            testCase.kind === PVP_TARGET_PICKER_BANNER_OF_FEAR
          ) {
            await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-target-done-btn"]')?.click());
            expect(dispatched).toEqual([{ ResolveChoice: { choice_index: 0 } }]);
          } else {
            await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="pvp-target-option-0"]')?.click());
            expect(dispatched).toEqual([{ ResolveChoice: { choice_index: 0 } }]);
          }
        },
      );
    }
  });

  it("derives TurnActions seals, TurnTally, WaitingOverlay text, and PvP outcome/alert toasts", async () => {
    const attackSeal = resolvePvpCombatSealState(
      makePvpState({ phase: PVP_PHASE_MELEE, subPhase: PVP_SUB_PHASE_ATTACK }),
      [ACTION_RESOLVE_ATTACK, ACTION_END_COMBAT_PHASE],
      true,
    );
    expect(attackSeal?.label).toBe("Declare Attack");
    expect(attackSeal?.phaseMove?.label).toBe("Pass Attack");

    const blockSeal = resolvePvpCombatSealState(
      makePvpState({ phase: PVP_PHASE_MELEE, subPhase: PVP_SUB_PHASE_BLOCK }),
      [ACTION_END_COMBAT_PHASE],
      true,
    );
    expect(blockSeal?.label).toBe("Finish Blocking");

    const tally = getPvpCombatTally(
      makePvpState({ phase: PVP_PHASE_MELEE, subPhase: PVP_SUB_PHASE_ATTACK }),
      createZeroCombatAccumulator({
        attack: {
          normal: 5,
          ranged: 0,
          siege: 0,
          normalElements: { physical: 3, fire: 2, ice: 0, coldFire: 0 },
          rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
          siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        },
      }),
    );
    expect(tally[0]?.label).toBe("Attack");
    expect(tally[0]?.points).toBe(5);
    expect(tally[0]?.detail).toBe("2 fire");

    await withMounted(
      makeBaseState({
        currentPlayerId: TEST_PLAYER_1,
        pvpCombat: makePvpState({ phase: PVP_PHASE_DEFENDER_ATTENDANCE, defenderAttendance: undefined }),
      }),
      TEST_PLAYER_0,
      [],
      <WaitingOverlay />,
      async ({ host }) => {
        expect(host.textContent).toContain("choose Defender Attendance");
      },
    );

    const state = makeBaseState();
    expect(
      deriveTurnNotification(
        [
          {
            type: RUST_EVENT_PVP_COMBAT_ENDED,
            outcome: PVP_OUTCOME_VICTORY_BY_RETREAT,
            victor_id: TEST_PLAYER_0,
            loser_id: TEST_PLAYER_1,
            fame_gained: 5,
            keep_transferred: true,
          },
          { type: "turnStarted", player_id: TEST_PLAYER_1 },
        ],
        state,
        TEST_PLAYER_0,
      ),
    ).toEqual({
      message: "PvP Victory: Arythea drove back Tovak and captured the Keep (+5 Fame)",
      type: NOTIFICATION_PVP_OUTCOME,
    });

    expect(
      deriveTurnNotification(
        [
          {
            type: RUST_EVENT_PVP_COMBAT_ENDED,
            outcome: PVP_OUTCOME_DRAW,
            fame_gained: 0,
            aggressor_withdrew_to: { q: 0, r: 0 },
          },
        ],
        state,
        TEST_PLAYER_0,
      ),
    ).toEqual({
      message: "PvP Draw — aggressor withdrew to (0, 0)",
      type: NOTIFICATION_PVP_OUTCOME,
    });

    expect(
      deriveTurnNotification(
        [
          {
            type: RUST_EVENT_PVP_ATTACK_CANCELLED,
            attacker_id: TEST_PLAYER_0,
            blocker_id: TEST_PLAYER_1,
            phase: PVP_PHASE_MELEE,
          },
        ],
        state,
        TEST_PLAYER_0,
      ),
    ).toEqual({
      message: "Tovak cancelled Arythea's Melee attack",
      type: NOTIFICATION_PVP_ALERT,
    });

    expect(
      deriveTurnNotification(
        [
          {
            type: RUST_EVENT_PVP_ATTACK_CANCELLED,
            attacker_id: TEST_PLAYER_0,
            blocker_id: TEST_PLAYER_1,
            phase: PVP_PHASE_RANGED_SIEGE,
          },
        ],
        state,
        TEST_PLAYER_0,
      ),
    ).toEqual({
      message: "Tovak cancelled Arythea's Ranged & Siege attack",
      type: NOTIFICATION_PVP_ALERT,
    });

    expect(
      deriveTurnNotification(
        [
          {
            type: RUST_EVENT_PVP_DAMAGE_ASSIGNED,
            attacker_id: TEST_PLAYER_0,
            blocker_id: TEST_PLAYER_1,
            damage: 3,
            wounds: 1,
            knocked_out: true,
          },
        ],
        state,
        TEST_PLAYER_0,
      ),
    ).toEqual({
      message: "Tovak was knocked out by Arythea!",
      type: NOTIFICATION_PVP_ALERT,
    });
  });

  it("preserves stripped empty effectiveResistances when stats exist and falls back only when stats are absent", () => {
    const unit = makeBaseState().players[1]!.units[0]!; // Fire Mages (printed Fire resistance)
    const stripped = getUnitDisplayInfo(unit, {
      effectiveArmor: 4,
      effectiveResistances: [],
    });
    expect(stripped.resistances).toEqual([]);

    const missing = getUnitDisplayInfo(unit, undefined);
    expect(missing.resistances).toContain("fire");
  });

  it("resolves hotseat viewer from pvpTargetPicker when viewerPlayerId is absent", () => {
    const base = makeBaseState({ viewerPlayerId: undefined, currentPlayerId: TEST_PLAYER_0 });
    const withPickerOnly: ClientGameState = {
      ...base,
      players: base.players.map((p) =>
        p.id === TEST_PLAYER_1
          ? {
              ...p,
              hand: [],
              pending: {
                kind: "choice",
                label: "Pick target",
                options: [],
                pvpTargetPicker: {
                  kind: PVP_TARGET_PICKER_POSSESS_ENEMY,
                  excludedUnitIds: [],
                  options: [],
                },
              },
            }
          : { ...p, hand: [] },
      ),
    };
    expect(resolveHotseatViewerPlayerId(withPickerOnly)).toBe(TEST_PLAYER_1);
  });

  it("renders pvp_retreat cost badge in renderHexOverlays even when not hovered", () => {
    const { layers } = createWorldLayers();
    const state = makeBaseState();
    renderHexOverlays(
      layers,
      state.map.hexes,
      (coord) =>
        coord.q === RETREAT_HEX.q && coord.r === RETREAT_HEX.r
          ? { type: "pvp_retreat", cost: 2 }
          : { type: "none" },
      null,
      () => {},
      () => {},
    );
    const countCostBadgeTwo = () =>
      layers.hexOverlays.children.filter(
        (child): child is Text => child instanceof Text && child.text === "2",
      ).length;
    expect(countCostBadgeTwo()).toBe(1);

    updateHexOverlayHover(layers, null, RETREAT_HEX);
    expect(countCostBadgeTwo()).toBe(1);

    updateHexOverlayHover(layers, RETREAT_HEX, null);
    expect(countCostBadgeTwo()).toBe(1);
  });
});
