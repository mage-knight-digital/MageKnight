import { describe, expect, it } from "bun:test";
import { act, useContext, type ReactNode } from "react";
import {
  CARD_MARCH,
  CARD_RAGE,
  CITY_COLOR_BLUE,
  CITY_COLOR_RED,
  COMBAT_PHASE_RANGED_SIEGE,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
  RECRUIT_SITE_CITY,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_CONQUEST_3P,
  TERRAIN_PLAINS,
  type GameConfig,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/contexts/GameContext";
import { evaluateActionDispatch } from "../src/contexts/GameProvider";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import { CombatOverlay } from "../src/components/Combat/CombatOverlay";
import {
  CooperativeAssaultOverlay,
  buildCooperativeAssaultModel,
} from "../src/components/Overlays/CooperativeAssaultOverlay";
import { WaitingOverlay } from "../src/components/WaitingOverlay";
import { CombatPhaseTrack } from "../src/components/Combat/CombatPhaseTrack";
import {
  LOBBY_STATUS_STARTED,
  SESSION_MODE_REPLAY,
  type LegalAction,
  type ServerMessage,
} from "../src/rust";
import {
  ACTION_CANCEL_COOPERATIVE_PROPOSAL,
  ACTION_PROPOSE_COOPERATIVE_ASSAULT,
  ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL,
  type ClientCombatState,
  type ClientCooperativeAssaultProposal as WireClientCooperativeAssaultProposal,
  type ClientGameState as WireClientGameState,
} from "../src/rust/types";
import {
  createCombatEnemy,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  createWirePlayer,
  createWireState,
  TEST_PLAYER_0,
  TEST_PLAYER_1,
  TEST_PLAYER_2,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import type { FakeSocketContext } from "./helpers/fakeWebSocketHarness";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";

const HOTSEAT_2P_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_HOTSEAT,
  scenarioId: SCENARIO_FULL_CONQUEST_2P,
  heroIds: [HERO_ARYTHEA, HERO_TOVAK],
  playerIds: [TEST_PLAYER_0, TEST_PLAYER_1],
  seats: [
    { playerId: TEST_PLAYER_0, heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
    { playerId: TEST_PLAYER_1, heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

const HOTSEAT_3P_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_HOTSEAT,
  scenarioId: SCENARIO_FULL_CONQUEST_3P,
  heroIds: [HERO_ARYTHEA, HERO_TOVAK, HERO_GOLDYX],
  playerIds: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
  seats: [
    { playerId: TEST_PLAYER_0, heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
    { playerId: TEST_PLAYER_1, heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
    { playerId: TEST_PLAYER_2, heroId: HERO_GOLDYX, controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

const CITY_COORD = { q: 2, r: 0 } as const;

const CITY_MAP_HEXES: WireClientGameState["map"]["hexes"] = {
  "2,0": {
    coord: CITY_COORD,
    terrain: TERRAIN_PLAINS,
    tileId: "core_6_blue_city",
    site: {
      siteType: RECRUIT_SITE_CITY,
      owner: null,
      isConquered: false,
      isBurned: false,
      cityColor: CITY_COLOR_BLUE,
      mineColor: null,
    },
    rampagingEnemies: [],
    enemies: [
      { color: "gray", isRevealed: true, tokenId: "guardsmen_1" },
      { color: "gray", isRevealed: true, tokenId: "prowlers_1" },
      { color: "violet", isRevealed: true, tokenId: "alchemists_1" },
    ],
    ruinsToken: null,
    shieldTokens: [],
  },
};

interface WireSnapshot {
  readonly state: WireClientGameState;
  readonly legalActions: LegalAction[];
  readonly epoch: number;
}

function mountCoopSessionHarness(options: {
  readonly gameConfig?: GameConfig;
  readonly onlinePlayerId?: string;
  readonly initialSnapshot: WireSnapshot;
  readonly onServerAction?: (action: LegalAction, current: WireSnapshot) => WireSnapshot | null;
  readonly children: ReactNode;
}) {
  let activeSnapshot = options.initialSnapshot;
  const queuedDeliveries: Array<() => void> = [];
  const sentActions: Array<{ type: "action"; action: LegalAction; epoch: number }> = [];
  let activeCtx: FakeSocketContext | null = null;
  let capturedCtx: GameContextValue | null = null;

  function CtxProbe() {
    capturedCtx = useContext(GameContext);
    return null;
  }

  const queueFrame = (ctx: FakeSocketContext, msg: ServerMessage): void => {
    queuedDeliveries.push(() => ctx.deliverImmediate(msg));
  };

  const onlineSession = options.onlinePlayerId
    ? {
        gameId: "COOP01",
        playerId: options.onlinePlayerId,
        sessionToken: `token_${options.onlinePlayerId}`,
        initialLobby: {
          gameId: "COOP01",
          scenarioId: SCENARIO_FULL_CONQUEST_3P,
          playerCount: options.initialSnapshot.state.players.length,
          status: LOBBY_STATUS_STARTED,
          slots: options.initialSnapshot.state.players.map((p) => ({
            playerId: p.id,
            heroId: p.hero,
            ready: true,
          })),
        },
      }
    : undefined;

  const harness = mountGameProviderHarness({
    gameConfig: onlineSession ? undefined : (options.gameConfig ?? HOTSEAT_2P_CONFIG),
    onlineSession,
    initialReadyState: 1,
    onConnect: (ctx) => {
      activeCtx = ctx;
      queuedDeliveries.push(() => {
        ctx.open();
        ctx.deliverImmediate({
          type: "state_update",
          state: activeSnapshot.state,
          legal_actions: activeSnapshot.legalActions,
          epoch: activeSnapshot.epoch,
          events: [],
        });
      });
    },
    onClientMessage: (parsed, ctx) => {
      if (parsed.type !== "action") return;
      sentActions.push(parsed);

      if (parsed.epoch !== activeSnapshot.epoch) {
        queueFrame(ctx, {
          type: "error",
          message: `Stale epoch: expected ${activeSnapshot.epoch}, got ${parsed.epoch}.`,
          errorCode: "stale_epoch",
        });
        return;
      }

      const next = options.onServerAction?.(parsed.action, activeSnapshot) ?? null;
      if (!next) {
        queueFrame(ctx, {
          type: "error",
          message: "Action is not legal in the current state.",
          errorCode: "action_not_legal",
        });
        return;
      }

      activeSnapshot = next;
      queueFrame(ctx, {
        type: "state_update",
        state: activeSnapshot.state,
        legal_actions: activeSnapshot.legalActions,
        epoch: activeSnapshot.epoch,
        events: [],
      });
    },
    children: (
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <OverlayProvider>
            <CtxProbe />
            {options.children}
          </OverlayProvider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    ),
  });

  const flush = (): void => {
    act(() => {
      while (queuedDeliveries.length > 0) {
        const next = queuedDeliveries.shift();
        next?.();
      }
    });
  };

  try {
    flush();
  } catch (err) {
    harness.dispose();
    throw err;
  }

  return {
    dom: harness.dom,
    sentActions,
    getContext: () => capturedCtx,
    socketCount: () => harness.sockets.length,
    disconnectFromServer(): void {
      activeCtx?.closeFromServer(1006, "network lost");
    },
    flush,
    pushServerSnapshot(next: WireSnapshot): void {
      activeSnapshot = next;
      act(() => {
        activeCtx?.deliverImmediate({
          type: "state_update",
          state: next.state,
          legal_actions: next.legalActions,
          epoch: next.epoch,
          events: [],
        });
      });
    },
    dispose: harness.dispose,
  };
}

function makeProposal(
  overrides: Partial<WireClientCooperativeAssaultProposal> = {}
): WireClientCooperativeAssaultProposal {
  return {
    initiatorId: TEST_PLAYER_0,
    initiatorIdx: 0,
    hexCoord: CITY_COORD,
    cityColor: CITY_COLOR_BLUE,
    invitedPlayerIds: [TEST_PLAYER_1],
    invitedPlayerIdxs: [1],
    distribution: [
      { playerId: TEST_PLAYER_0, playerIdx: 0, enemyCount: 2 },
      { playerId: TEST_PLAYER_1, playerIdx: 1, enemyCount: 1 },
    ],
    acceptedPlayerIds: [],
    acceptedPlayerIdxs: [],
    ...overrides,
  };
}

describe("issue #1254 cooperative assault proposal, response, and cancel flows", () => {
  it("runs hotseat proposer -> handoff privacy -> decline -> re-propose -> accept -> combat flow", () => {
    const proposeSplitA: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 2],
          [1, 1],
        ],
      },
    };
    const proposeSplitB: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 1],
          [1, 2],
        ],
      },
    };
    const acceptAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: true } };
    const declineAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: false } };

    const makeProposerReadySnapshot = (epoch: number): WireSnapshot => ({
      epoch,
      legalActions: [proposeSplitA, proposeSplitB, "EndTurn"],
      state: createWireState({
        turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
        currentPlayerId: TEST_PLAYER_0,
        viewerPlayerId: TEST_PLAYER_0,
        map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
        players: [
          createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [CARD_MARCH], handCount: 1 }),
          createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [], handCount: 1 }),
        ],
      }),
    });

    const mounted = mountCoopSessionHarness({
      gameConfig: HOTSEAT_2P_CONFIG,
      initialSnapshot: makeProposerReadySnapshot(10),
      onServerAction: (action, cur) => {
        if (typeof action === "object" && ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
          const dist = action.ProposeCooperativeAssault.distribution;
          return {
            epoch: cur.epoch + 1,
            legalActions: [acceptAction, declineAction],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_1,
              map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
              pendingCooperativeAssault: makeProposal({
                distribution: dist.map(([idx, count]) => ({
                  playerId: `player_${idx}`,
                  playerIdx: idx,
                  enemyCount: count,
                })),
              }),
              players: [
                createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
                createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [CARD_RAGE], handCount: 1 }),
              ],
            }),
          };
        }
        if (typeof action === "object" && ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL in action) {
          if (!action.RespondToCooperativeProposal.accept) {
            return makeProposerReadySnapshot(cur.epoch + 1);
          }
          return {
            epoch: cur.epoch + 1,
            legalActions: ["EndCombatPhase"],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_0,
              map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
              combat: {
                phase: COMBAT_PHASE_RANGED_SIEGE,
                enemies: [],
                woundsThisCombat: 0,
                fameGained: 0,
                isAtFortifiedSite: true,
                isWallFortified: false,
                declaredAttackTargets: null,
                declaredAttackType: null,
                declaredAttackArmorNeeded: null,
                isCombatWon: false,
                isGhostlyAttack: false,
                unitsAllowed: true,
              },
              players: [
                createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [CARD_MARCH], handCount: 1 }),
                createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [], handCount: 1 }),
              ],
            }),
          };
        }
        return null;
      },
      children: (
        <>
          <WaitingOverlay />
          <CooperativeAssaultOverlay />
        </>
      ),
    });

    try {
      // 1. Proposer opens proposal modal and selects split B (1 for Arythea, 2 for Tovak)
      expect(mounted.dom.queryButton("coop-propose-open-btn")).not.toBeNull();
      expect(mounted.dom.container.querySelector('[data-testid="cooperative-assault-propose-overlay"]')).toBeNull();

      mounted.dom.clickButton("coop-propose-open-btn");
      expect(mounted.dom.container.textContent).toContain("Blue City");
      expect(mounted.dom.container.textContent).toContain("Arythea (You): 2 enemies, Tovak: 1 enemy");
      expect(mounted.dom.container.textContent).toContain("Arythea (You): 1 enemy, Tovak: 2 enemies");

      mounted.dom.clickButton("coop-distribution-option-1");
      expect(mounted.dom.queryButton("coop-distribution-option-1")?.getAttribute("aria-pressed")).toBe("true");

      mounted.dom.clickButton("coop-propose-submit-btn");
      mounted.flush();

      expect(mounted.sentActions).toEqual([
        { type: "action", action: proposeSplitB, epoch: 10 },
      ]);

      // 2. Privacy handoff gate: HotseatPassScreen covers player_1's response overlay until Reveal turn
      expect(mounted.dom.container.textContent).toContain("Pass to Tovak");
      expect(mounted.dom.queryButton("coop-accept-btn")).toBeNull();
      expect(mounted.dom.queryButton("coop-decline-btn")).toBeNull();
      // Dispatching any action while HotseatPassScreen is active is blocked by GameProvider
      expect(
        evaluateActionDispatch({
          actionEpoch: 11,
          currentEpoch: 11,
          inFlightEpoch: null,
          hasPendingHotseatHandoff: true,
        }).allowed
      ).toBe(false);

      // 3. Invitee reveals turn -> WaitingOverlay stays suppressed, response dialog appears
      mounted.dom.clickText("button", "Reveal turn");
      expect(mounted.dom.container.textContent).not.toContain("Pass to Tovak");
      expect(mounted.dom.container.textContent).not.toContain("Waiting for");
      expect(mounted.dom.container.textContent).toContain("Assault Invitation: Blue City");
      expect(mounted.dom.container.textContent).toContain("Arythea proposes a joint assault");
      expect(mounted.dom.queryButton("coop-accept-btn")).not.toBeNull();
      expect(mounted.dom.queryButton("coop-decline-btn")).not.toBeNull();

      // 4. Invitee declines -> hands back to proposer, proposal cleared, propose modal remains closed
      mounted.dom.clickButton("coop-decline-btn");
      mounted.flush();
      expect(mounted.sentActions[1]).toEqual({
        type: "action",
        action: declineAction,
        epoch: 11,
      });
      expect(mounted.dom.container.textContent).toContain("Pass to Arythea");
      mounted.dom.clickText("button", "Reveal turn");
      expect(mounted.dom.queryButton("coop-propose-open-btn")).not.toBeNull();
      expect(mounted.dom.container.querySelector('[data-testid="cooperative-assault-propose-overlay"]')).toBeNull();

      // 5. Proposer re-proposes split A -> invitee reveals and accepts -> cooperative combat starts
      mounted.dom.clickButton("coop-propose-open-btn");
      mounted.dom.clickButton("coop-propose-submit-btn");
      mounted.flush();
      expect(mounted.sentActions[2]).toEqual({
        type: "action",
        action: proposeSplitA,
        epoch: 12,
      });

      mounted.dom.clickText("button", "Reveal turn");
      mounted.dom.clickButton("coop-accept-btn");
      mounted.flush();
      expect(mounted.sentActions[3]).toEqual({
        type: "action",
        action: acceptAction,
        epoch: 13,
      });

      expect(mounted.dom.container.textContent).toContain("Pass to Arythea");
      mounted.dom.clickText("button", "Reveal turn");
      expect(mounted.getContext()?.state?.combat?.phase).toBe(COMBAT_PHASE_RANGED_SIEGE);
      expect(mounted.dom.queryButton("coop-accept-btn")).toBeNull();
      expect(mounted.dom.queryButton("coop-propose-open-btn")).toBeNull();
    } finally {
      mounted.dispose();
    }
  });

  it("walks through 3-player hotseat partial acceptance across two invitees", () => {
    const acceptAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: true } };
    const declineAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: false } };
    const basePlayers = [
      createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
      createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [CARD_RAGE], handCount: 1 }),
      createWirePlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX, hand: [], handCount: 1 }),
    ];

    const mounted = mountCoopSessionHarness({
      gameConfig: HOTSEAT_3P_CONFIG,
      initialSnapshot: {
        epoch: 30,
        legalActions: [acceptAction, declineAction],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_1,
          map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
          pendingCooperativeAssault: makeProposal({
            invitedPlayerIds: [TEST_PLAYER_1, TEST_PLAYER_2],
            invitedPlayerIdxs: [1, 2],
            distribution: [
              { playerId: TEST_PLAYER_0, playerIdx: 0, enemyCount: 1 },
              { playerId: TEST_PLAYER_1, playerIdx: 1, enemyCount: 1 },
              { playerId: TEST_PLAYER_2, playerIdx: 2, enemyCount: 1 },
            ],
            acceptedPlayerIds: [],
            acceptedPlayerIdxs: [],
          }),
          players: basePlayers,
        }),
      },
      onServerAction: (action, cur) => {
        if (
          cur.epoch === 30 &&
          typeof action === "object" &&
          ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL in action &&
          action.RespondToCooperativeProposal.accept
        ) {
          return {
            epoch: 31,
            legalActions: [acceptAction, declineAction],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_2,
              map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
              pendingCooperativeAssault: makeProposal({
                invitedPlayerIds: [TEST_PLAYER_1, TEST_PLAYER_2],
                invitedPlayerIdxs: [1, 2],
                distribution: [
                  { playerId: TEST_PLAYER_0, playerIdx: 0, enemyCount: 1 },
                  { playerId: TEST_PLAYER_1, playerIdx: 1, enemyCount: 1 },
                  { playerId: TEST_PLAYER_2, playerIdx: 2, enemyCount: 1 },
                ],
                acceptedPlayerIds: [TEST_PLAYER_1],
                acceptedPlayerIdxs: [1],
              }),
              players: [
                createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
                createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [], handCount: 1 }),
                createWirePlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX, hand: [CARD_MARCH], handCount: 1 }),
              ],
            }),
          };
        }
        return null;
      },
      children: (
        <>
          <WaitingOverlay />
          <CooperativeAssaultOverlay />
        </>
      ),
    });

    try {
      expect(mounted.dom.container.textContent).toContain("Tovak (You)");
      mounted.dom.clickButton("coop-accept-btn");
      mounted.flush();

      // Handoff to Goldyx (player_2), hidden behind Pass screen until Reveal turn
      expect(mounted.dom.container.textContent).toContain("Pass to Goldyx");
      expect(mounted.dom.container.textContent).not.toContain("Goldyx (You)");
      expect(mounted.dom.container.textContent).not.toContain("Accepted");
      // Even if a stale button remains underneath HotseatPassScreen, GameProvider blocks dispatch
      mounted.dom.clickButton("coop-accept-btn");
      expect(mounted.sentActions).toHaveLength(1);

      // Focus trap must suspend while HotseatPassScreen is topmost so Tab keeps Reveal turn accessible
      const revealBtn = mounted.dom.query(".hotseat-pass__button");
      expect(revealBtn).not.toBeNull();
      act(() => {
        revealBtn?.focus();
      });
      const tabDuringHandoff = new KeyboardEvent("keydown", { key: "Tab", cancelable: true });
      act(() => {
        window.dispatchEvent(tabDuringHandoff);
      });
      expect(tabDuringHandoff.defaultPrevented).toBe(false);
      expect(Object.is(document.activeElement, revealBtn)).toBe(true);

      mounted.dom.clickText("button", "Reveal turn");
      expect(mounted.dom.container.textContent).toContain("Goldyx (You)");
      // An accepted invitee keeps their next turn if a later invitee declines
      expect(mounted.dom.container.textContent).toContain(
        "If all invitees accept, your Round Order token flips and you skip your next turn.",
      );
      expect(Object.is(document.activeElement, mounted.dom.queryButton("coop-decline-btn"))).toBe(
        true,
      );
      expect(
        mounted.dom.query('[data-testid="coop-participant-player_1"]')?.textContent
      ).toContain("Accepted");
      expect(
        mounted.dom.query('[data-testid="coop-participant-player_2"]')?.textContent
      ).toContain("Awaiting response");
    } finally {
      mounted.dispose();
    }
  });

  it("supports online proposer waiting + cancel, online invitee response, and uninvited/accepted viewer gating", () => {
    const proposeAction: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 2],
          [1, 1],
        ],
      },
    };
    const cancelAction: LegalAction = ACTION_CANCEL_COOPERATIVE_PROPOSAL;
    const acceptAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: true } };
    const declineAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: false } };

    // 1. Online proposer proposes and cancels
    const proposerOnline = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_0,
      initialSnapshot: {
        epoch: 40,
        legalActions: [proposeAction, "EndTurn"],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_0,
          map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [CARD_MARCH], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [], handCount: 1 }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (typeof action === "object" && ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
          return {
            epoch: cur.epoch + 1,
            legalActions: [cancelAction, "EndTurn"],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_0,
              map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
              pendingCooperativeAssault: makeProposal(),
              players: cur.state.players,
            }),
          };
        }
        if (action === cancelAction) {
          return {
            epoch: cur.epoch + 1,
            legalActions: [proposeAction, "EndTurn"],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_0,
              map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
              players: cur.state.players,
            }),
          };
        }
        return null;
      },
      children: (
        <>
          <WaitingOverlay />
          <CooperativeAssaultOverlay />
        </>
      ),
    });

    try {
      proposerOnline.dom.clickButton("coop-propose-open-btn");
      proposerOnline.dom.clickButton("coop-propose-submit-btn");
      proposerOnline.flush();

      // Online proposer stays on their view, sees pending overlay + Cancel, NO Accept/Decline
      expect(
        proposerOnline.dom.query('[data-testid="cooperative-assault-pending-overlay"]')
      ).not.toBeNull();
      expect(proposerOnline.dom.container.textContent).toContain("Proposal Pending: Blue City");
      expect(proposerOnline.dom.queryButton("coop-cancel-btn")).not.toBeNull();
      expect(proposerOnline.dom.queryButton("coop-accept-btn")).toBeNull();
      expect(proposerOnline.dom.queryButton("coop-decline-btn")).toBeNull();

      proposerOnline.dom.clickButton("coop-cancel-btn");
      proposerOnline.flush();
      expect(proposerOnline.sentActions).toEqual([
        { type: "action", action: proposeAction, epoch: 40 },
        { type: "action", action: cancelAction, epoch: 41 },
      ]);
      expect(
        proposerOnline.dom.query('[data-testid="cooperative-assault-pending-overlay"]')
      ).toBeNull();
      expect(proposerOnline.dom.queryButton("coop-propose-open-btn")).not.toBeNull();
    } finally {
      proposerOnline.dispose();
    }

    // 2. Online invitee sees response dialog without WaitingOverlay blocking it
    const inviteeOnline = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_1,
      initialSnapshot: {
        epoch: 50,
        legalActions: [acceptAction, declineAction],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_1,
          map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
          pendingCooperativeAssault: makeProposal(),
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [CARD_RAGE], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX, hand: [], handCount: 1 }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (typeof action === "object" && ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL in action) {
          return {
            epoch: cur.epoch + 1,
            legalActions: [],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_1,
              map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
              players: cur.state.players,
            }),
          };
        }
        return null;
      },
      children: (
        <>
          <WaitingOverlay />
          <CooperativeAssaultOverlay />
        </>
      ),
    });

    try {
      expect(inviteeOnline.dom.container.textContent).not.toContain("Waiting for");
      expect(inviteeOnline.dom.queryButton("coop-accept-btn")).not.toBeNull();
      expect(inviteeOnline.dom.queryButton("coop-decline-btn")).not.toBeNull();
      expect(inviteeOnline.dom.queryButton("coop-cancel-btn")).toBeNull();

      inviteeOnline.dom.clickButton("coop-accept-btn");
      inviteeOnline.flush();
      expect(inviteeOnline.sentActions).toEqual([
        { type: "action", action: acceptAction, epoch: 50 },
      ]);
      expect(inviteeOnline.dom.queryButton("coop-accept-btn")).toBeNull();
    } finally {
      inviteeOnline.dispose();
    }

    // 2b. Idle online invitee returns cleanly to waiting view if proposer cancels first
    const idleInviteeOnline = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_1,
      initialSnapshot: {
        epoch: 50,
        legalActions: [acceptAction, declineAction],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_1,
          map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
          pendingCooperativeAssault: makeProposal(),
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [CARD_RAGE], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX, hand: [], handCount: 1 }),
          ],
        }),
      },
      children: (
        <>
          <WaitingOverlay />
          <CooperativeAssaultOverlay />
        </>
      ),
    });
    try {
      expect(idleInviteeOnline.dom.queryButton("coop-accept-btn")).not.toBeNull();
      expect(idleInviteeOnline.dom.queryButton("coop-decline-btn")).not.toBeNull();
      expect(idleInviteeOnline.dom.container.textContent).not.toContain("Waiting for");

      idleInviteeOnline.pushServerSnapshot({
        epoch: 51,
        legalActions: ["EndTurn"],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_1,
          map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [CARD_RAGE], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX, hand: [], handCount: 1 }),
          ],
        }),
      });

      expect(idleInviteeOnline.dom.queryButton("coop-accept-btn")).toBeNull();
      expect(idleInviteeOnline.dom.queryButton("coop-decline-btn")).toBeNull();
      expect(idleInviteeOnline.dom.container.textContent).toContain("Waiting for arythea's turn...");
      expect(idleInviteeOnline.sentActions).toEqual([]);
    } finally {
      idleInviteeOnline.dispose();
    }

    // 3. Online uninvited 3rd player sees WaitingOverlay, zero cooperative action buttons
    // (even if response tokens were injected alongside uninvited status)
    const uninvitedOnline = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_2,
      initialSnapshot: {
        epoch: 50,
        legalActions: [acceptAction, declineAction],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_2,
          map: { hexes: CITY_MAP_HEXES, tiles: [], tileSlots: {} },
          pendingCooperativeAssault: makeProposal(),
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA, hand: [], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK, hand: [], handCount: 1 }),
            createWirePlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX, hand: [CARD_MARCH], handCount: 1 }),
          ],
        }),
      },
      children: (
        <>
          <WaitingOverlay />
          <CooperativeAssaultOverlay />
        </>
      ),
    });

    try {
      expect(uninvitedOnline.dom.container.textContent).toContain(
        "Waiting for cooperative assault responses..."
      );
      expect(uninvitedOnline.dom.queryButton("coop-accept-btn")).toBeNull();
      expect(uninvitedOnline.dom.queryButton("coop-decline-btn")).toBeNull();
      expect(uninvitedOnline.dom.queryButton("coop-cancel-btn")).toBeNull();
      expect(uninvitedOnline.dom.queryButton("coop-propose-open-btn")).toBeNull();
    } finally {
      uninvitedOnline.dispose();
    }
  });

  it("enforces wrong-player, viewer mismatch, and non-offered action guards", () => {
    const acceptAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: true } };
    const declineAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: false } };
    const cancelAction: LegalAction = ACTION_CANCEL_COOPERATIVE_PROPOSAL;
    const proposal = makeProposal({
      invitedPlayerIds: [TEST_PLAYER_1, TEST_PLAYER_2],
      invitedPlayerIdxs: [1, 2],
      distribution: [
        { playerId: TEST_PLAYER_0, playerIdx: 0, enemyCount: 1 },
        { playerId: TEST_PLAYER_1, playerIdx: 1, enemyCount: 1 },
        { playerId: TEST_PLAYER_2, playerIdx: 2, enemyCount: 1 },
      ],
      acceptedPlayerIds: [TEST_PLAYER_2],
      acceptedPlayerIdxs: [2],
    });

    const sharedState = createMinimalState({
      turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1, TEST_PLAYER_2, "player_3"],
      currentPlayerId: TEST_PLAYER_0,
      viewerPlayerId: TEST_PLAYER_1,
      pendingCooperativeAssault: proposal,
      players: [
        createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
        createMinimalPlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX }),
        createMinimalPlayer({ id: "player_3", hero: HERO_ARYTHEA }),
      ],
    });

    // Wrong displayed player (initiator player_0, accepted player_2, uninvited player_3) with matching
    // viewerPlayerId still cannot render response controls even when response tokens are present
    for (const wrongPlayerId of [TEST_PLAYER_0, TEST_PLAYER_2, "player_3"]) {
      const dom = mountInDom(
        <GameContext.Provider
          value={createMockGameContext(
            { ...sharedState, viewerPlayerId: wrongPlayerId },
            [acceptAction, declineAction],
            () => {},
            {
              myPlayerId: wrongPlayerId,
              epoch: 7,
            },
          )}
        >
          <OverlayProvider>
            <CooperativeAssaultOverlay />
          </OverlayProvider>
        </GameContext.Provider>
      );
      try {
        expect(dom.queryButton("coop-accept-btn")).toBeNull();
        expect(dom.queryButton("coop-decline-btn")).toBeNull();
      } finally {
        dom.unmount();
      }
    }

    // Unknown player cannot render response controls
    const unknownDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(sharedState, [acceptAction, declineAction], () => {}, {
          myPlayerId: "unknown_player",
          epoch: 7,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(unknownDom.queryButton("coop-accept-btn")).toBeNull();
      expect(unknownDom.queryButton("coop-decline-btn")).toBeNull();
    } finally {
      unknownDom.unmount();
    }

    // An imported replay can name players who are not in the game: skip those splits, keep the rest
    const replayProposer = { ...sharedState, viewerPlayerId: TEST_PLAYER_0 };
    const makePropose = (invitedIdx: number): LegalAction => ({
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [invitedIdx],
        distribution: [
          [0, 1],
          [invitedIdx, 2],
        ],
      },
    });
    const unresolvedPropose = makePropose(9);
    const resolvedPropose = makePropose(1);
    const proposeModel = buildCooperativeAssaultModel(
      { ...replayProposer, pendingCooperativeAssault: undefined },
      sharedState.players[0]!,
      [unresolvedPropose, resolvedPropose],
    );
    expect(
      proposeModel.mode === "propose_available" &&
        proposeModel.cityGroups.map((g) => ({
          heroes: g.invitedHeroes,
          garrison: g.garrisonCount,
          actions: g.distributions.map((d) => d.action),
        })),
    ).toEqual([{ heroes: ["Tovak"], garrison: 3, actions: [resolvedPropose] }]);
    expect(
      buildCooperativeAssaultModel(
        { ...replayProposer, pendingCooperativeAssault: undefined },
        sharedState.players[0]!,
        [unresolvedPropose],
      ).mode,
    ).toBe("hidden");
    expect(
      buildCooperativeAssaultModel(
        {
          ...replayProposer,
          pendingCooperativeAssault: {
            ...proposal,
            distribution: [{ playerId: "player_9", playerIdx: 9, enemyCount: 3 }],
          },
        },
        sharedState.players[0]!,
        [cancelAction],
      ).mode,
    ).toBe("hidden");

    // Mismatched viewerPlayerId hides even for invited player_1
    const mismatchModel = buildCooperativeAssaultModel(
      { ...sharedState, viewerPlayerId: TEST_PLAYER_0 },
      sharedState.players[1]!,
      [acceptAction, declineAction]
    );
    expect(mismatchModel.mode).toBe("hidden");

    // Initiator without CancelCooperativeProposal in legalActions does not get a Cancel button
    const initiatorNoCancelModel = buildCooperativeAssaultModel(
      { ...sharedState, viewerPlayerId: TEST_PLAYER_0 },
      sharedState.players[0]!,
      ["EndTurn"]
    );
    expect(initiatorNoCancelModel.mode).toBe("waiting_initiator");
    if (initiatorNoCancelModel.mode === "waiting_initiator") {
      expect(initiatorNoCancelModel.cancelAction).toBeUndefined();
    }

    // Invitee with only Decline offered cannot click Accept
    const declineOnlyDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(sharedState, [declineAction], () => {}, {
          myPlayerId: TEST_PLAYER_1,
          epoch: 7,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(declineOnlyDom.queryButton("coop-accept-btn")).toBeNull();
      expect(declineOnlyDom.queryButton("coop-decline-btn")).not.toBeNull();
    } finally {
      declineOnlyDom.unmount();
    }

    // Active combat suppresses both responder controls and model even when pending proposal & tokens exist
    const activeCombat: ClientCombatState = {
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [],
      woundsThisCombat: 0,
      fameGained: 0,
      isAtFortifiedSite: true,
      isWallFortified: false,
      declaredAttackTargets: null,
      declaredAttackType: null,
      declaredAttackArmorNeeded: null,
      isCombatWon: false,
      isGhostlyAttack: false,
      unitsAllowed: true,
    };
    const combatState = { ...sharedState, viewerPlayerId: TEST_PLAYER_1, combat: activeCombat };
    expect(
      buildCooperativeAssaultModel(combatState, combatState.players[1]!, [acceptAction, declineAction])
        .mode,
    ).toBe("hidden");

    const combatDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(combatState, [acceptAction, declineAction], () => {}, {
          myPlayerId: TEST_PLAYER_1,
          epoch: 7,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    try {
      expect(combatDom.queryButton("coop-accept-btn")).toBeNull();
      expect(combatDom.queryButton("coop-decline-btn")).toBeNull();
      expect(combatDom.queryButton("coop-cancel-btn")).toBeNull();
      expect(combatDom.queryButton("coop-propose-open-btn")).toBeNull();
    } finally {
      combatDom.unmount();
    }

    // Active combat also suppresses eligible proposer controls (Cancel & Propose) and clearing combat restores them
    const initiatorCombatState = { ...sharedState, viewerPlayerId: TEST_PLAYER_0, combat: activeCombat };
    expect(
      buildCooperativeAssaultModel(initiatorCombatState, initiatorCombatState.players[0]!, [
        cancelAction,
      ]).mode,
    ).toBe("hidden");
    const initiatorCombatDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(initiatorCombatState, [cancelAction], () => {}, {
          myPlayerId: TEST_PLAYER_0,
          epoch: 7,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(initiatorCombatDom.queryButton("coop-cancel-btn")).toBeNull();
    } finally {
      initiatorCombatDom.unmount();
    }

    const initiatorClearedDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          { ...initiatorCombatState, combat: null },
          [cancelAction],
          () => {},
          { myPlayerId: TEST_PLAYER_0, epoch: 8 },
        )}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(initiatorClearedDom.queryButton("coop-cancel-btn")).not.toBeNull();
    } finally {
      initiatorClearedDom.unmount();
    }

    const proposeEligibleState = {
      ...sharedState,
      viewerPlayerId: TEST_PLAYER_0,
      pendingCooperativeAssault: undefined,
    };
    const proposeActionForGuard: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 1],
          [1, 1],
        ],
      },
    };
    expect(
      buildCooperativeAssaultModel(
        { ...proposeEligibleState, combat: activeCombat },
        proposeEligibleState.players[0]!,
        [proposeActionForGuard],
      ).mode,
    ).toBe("hidden");
    const proposeCombatDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          { ...proposeEligibleState, combat: activeCombat },
          [proposeActionForGuard],
          () => {},
          { myPlayerId: TEST_PLAYER_0, epoch: 9 },
        )}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(proposeCombatDom.queryButton("coop-propose-open-btn")).toBeNull();
    } finally {
      proposeCombatDom.unmount();
    }
    const proposeClearedDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          { ...proposeEligibleState, combat: null },
          [proposeActionForGuard],
          () => {},
          { myPlayerId: TEST_PLAYER_0, epoch: 10 },
        )}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(proposeClearedDom.queryButton("coop-propose-open-btn")).not.toBeNull();
    } finally {
      proposeClearedDom.unmount();
    }

    // Active player.pending suppresses the proposal launcher and clearing it restores the launcher
    const pendingProposer = createMinimalPlayer({
      id: TEST_PLAYER_0,
      hero: HERO_ARYTHEA,
      pending: {
        kind: "choice",
        label: "Choose card",
        options: ["March"],
      },
    });
    const pendingProposerState = {
      ...proposeEligibleState,
      players: [pendingProposer, proposeEligibleState.players[1]!],
    };
    expect(
      buildCooperativeAssaultModel(pendingProposerState, pendingProposer, [
        proposeActionForGuard,
      ]).mode,
    ).toBe("hidden");
    const pendingProposeDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(pendingProposerState, [proposeActionForGuard], () => {}, {
          myPlayerId: TEST_PLAYER_0,
          epoch: 11,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(pendingProposeDom.queryButton("coop-propose-open-btn")).toBeNull();
    } finally {
      pendingProposeDom.unmount();
    }

    const clearedPendingPlayer = createMinimalPlayer({
      id: TEST_PLAYER_0,
      hero: HERO_ARYTHEA,
      pending: null,
    });
    const clearedPendingDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          {
            ...proposeEligibleState,
            players: [clearedPendingPlayer, proposeEligibleState.players[1]!],
          },
          [proposeActionForGuard],
          () => {},
          { myPlayerId: TEST_PLAYER_0, epoch: 12 },
        )}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      expect(clearedPendingDom.queryButton("coop-propose-open-btn")).not.toBeNull();
    } finally {
      clearedPendingDom.unmount();
    }

    // Direct sendAction(action, actionEpoch) assertions before GameProvider's fallback epoch logic
    const dispatchedCalls: Array<{ action: LegalAction; actionEpoch: number | undefined }> = [];
    const recordSendAction = (action: LegalAction, actionEpoch?: number) => {
      dispatchedCalls.push({ action, actionEpoch });
    };

    const proposeEpochDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          { ...proposeEligibleState, combat: null },
          [proposeActionForGuard],
          recordSendAction,
          { myPlayerId: TEST_PLAYER_0, epoch: 41 },
        )}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      proposeEpochDom.clickButton("coop-propose-open-btn");
      proposeEpochDom.clickButton("coop-propose-submit-btn");
    } finally {
      proposeEpochDom.unmount();
    }

    const cancelEpochDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          { ...sharedState, viewerPlayerId: TEST_PLAYER_0 },
          [cancelAction],
          recordSendAction,
          { myPlayerId: TEST_PLAYER_0, epoch: 42 },
        )}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      cancelEpochDom.clickButton("coop-cancel-btn");
    } finally {
      cancelEpochDom.unmount();
    }

    const acceptEpochDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(sharedState, [acceptAction, declineAction], recordSendAction, {
          myPlayerId: TEST_PLAYER_1,
          epoch: 43,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      acceptEpochDom.clickButton("coop-accept-btn");
    } finally {
      acceptEpochDom.unmount();
    }

    const declineEpochDom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(sharedState, [acceptAction, declineAction], recordSendAction, {
          myPlayerId: TEST_PLAYER_1,
          epoch: 44,
        })}
      >
        <OverlayProvider>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );
    try {
      declineEpochDom.clickButton("coop-decline-btn");
    } finally {
      declineEpochDom.unmount();
    }

    expect(dispatchedCalls).toEqual([
      { action: proposeActionForGuard, actionEpoch: 41 },
      { action: cancelAction, actionEpoch: 42 },
      { action: acceptAction, actionEpoch: 43 },
      { action: declineAction, actionEpoch: 44 },
    ]);
  });

  it("blocks duplicate in-flight responses, recovers on error, and supports multi-city proposal selection", () => {
    const cityB = { q: -1, r: 2 } as const;
    const proposeCityA: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 1],
          [1, 1],
        ],
      },
    };
    const proposeCityB: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: cityB,
        invited_player_idxs: [1],
        distribution: [
          [0, 2],
          [1, 1],
        ],
      },
    };
    let rejectFirst = true;

    const multiCity = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_0,
      initialSnapshot: {
        epoch: 90,
        legalActions: [proposeCityA, proposeCityB],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_0,
          map: {
            hexes: {
              ...CITY_MAP_HEXES,
              "-1,2": {
                coord: cityB,
                terrain: TERRAIN_PLAINS,
                tileId: "core_8_red_city",
                site: {
                  siteType: RECRUIT_SITE_CITY,
                  owner: null,
                  isConquered: false,
                  isBurned: false,
                  cityColor: CITY_COLOR_RED,
                  mineColor: null,
                },
                rampagingEnemies: [],
                enemies: [],
                ruinsToken: null,
                shieldTokens: [],
              },
            },
            tiles: [],
            tileSlots: {},
          },
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (rejectFirst) {
          rejectFirst = false;
          return null;
        }
        if (typeof action === "object" && ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
          return {
            epoch: cur.epoch + 1,
            legalActions: [ACTION_CANCEL_COOPERATIVE_PROPOSAL],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_0,
              pendingCooperativeAssault: makeProposal({
                hexCoord: action.ProposeCooperativeAssault.hex_coord,
                cityColor: CITY_COLOR_RED,
                distribution: action.ProposeCooperativeAssault.distribution.map(([idx, count]) => ({
                  playerId: `player_${idx}`,
                  playerIdx: idx,
                  enemyCount: count,
                })),
              }),
              players: cur.state.players,
            }),
          };
        }
        return null;
      },
      children: <CooperativeAssaultOverlay />,
    });

    try {
      multiCity.dom.clickButton("coop-propose-open-btn");
      expect(
        multiCity.dom.query('[data-testid="cooperative-assault-propose-overlay"]')
      ).not.toBeNull();
      multiCity.dom.clickButton("coop-propose-close-btn");
      expect(
        multiCity.dom.query('[data-testid="cooperative-assault-propose-overlay"]')
      ).toBeNull();

      multiCity.dom.clickButton("coop-propose-open-btn");
      multiCity.dom.clickButton("coop-city-option--1,2");
      expect(multiCity.dom.container.textContent).toContain("Propose Assault: Red City");

      // First click sends proposal; second duplicate click before flush is suppressed
      multiCity.dom.clickButton("coop-propose-submit-btn");
      multiCity.dom.clickButton("coop-propose-submit-btn");
      expect(multiCity.sentActions).toHaveLength(1);

      // Server error keeps modal open and clears in-flight lock so retry succeeds
      multiCity.flush();
      expect(multiCity.dom.queryButton("coop-propose-submit-btn")).not.toBeNull();

      multiCity.dom.clickButton("coop-propose-submit-btn");
      multiCity.flush();
      expect(multiCity.sentActions).toHaveLength(2);
      expect(multiCity.sentActions[1]).toEqual({
        type: "action",
        action: proposeCityB,
        epoch: 90,
      });
      expect(multiCity.dom.container.textContent).toContain("Proposal Pending: Red City");
    } finally {
      multiCity.dispose();
    }
  });

  it("manages keyboard focus across proposal, waiting, and responder modal dialogs", () => {
    const proposeAction: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 1],
          [1, 1],
        ],
      },
    };
    const acceptAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: true } };
    const declineAction: LegalAction = { [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: false } };
    const cityMap: WireClientGameState["map"] = {
      hexes: CITY_MAP_HEXES,
      tiles: [],
      tileSlots: {},
    };

    // 1. Propose modal: focuses dialog controls, traps Tab/Shift+Tab, and restores launcher focus on Escape
    const proposerHarness = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_0,
      initialSnapshot: {
        epoch: 10,
        legalActions: [proposeAction, "EndTurn"],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_0,
          map: cityMap,
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
          ],
        }),
      },
      onServerAction: (action, cur) => {
        if (typeof action === "object" && ACTION_PROPOSE_COOPERATIVE_ASSAULT in action) {
          return {
            epoch: cur.epoch + 1,
            legalActions: [ACTION_CANCEL_COOPERATIVE_PROPOSAL],
            state: createWireState({
              turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
              currentPlayerId: TEST_PLAYER_0,
              viewerPlayerId: TEST_PLAYER_0,
              map: cityMap,
              pendingCooperativeAssault: makeProposal({}),
              players: cur.state.players,
            }),
          };
        }
        return null;
      },
      children: <CooperativeAssaultOverlay />,
    });

    try {
      const launcher = proposerHarness.dom.queryButton("coop-propose-open-btn");
      expect(launcher).not.toBeNull();
      act(() => {
        launcher?.focus();
      });
      proposerHarness.dom.clickButton("coop-propose-open-btn");

      const proposeDialog = proposerHarness.dom.query(
        '[data-testid="cooperative-assault-propose-overlay"]',
      );
      expect(proposeDialog).not.toBeNull();

      const closeBtn = proposerHarness.dom.queryButton("coop-propose-close-btn");
      const submitBtn = proposerHarness.dom.queryButton("coop-propose-submit-btn");
      const firstDistBtn = proposerHarness.dom.queryButton("coop-distribution-option-0");
      expect(closeBtn).not.toBeNull();
      expect(submitBtn).not.toBeNull();
      expect(firstDistBtn).not.toBeNull();
      expect(Object.is(document.activeElement, firstDistBtn)).toBe(true);

      // Forward Tab on last element wraps to first element inside dialog
      act(() => {
        submitBtn?.focus();
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", cancelable: true }));
      });
      expect(Object.is(document.activeElement, firstDistBtn)).toBe(true);

      // Shift+Tab on first element wraps to last element inside dialog
      act(() => {
        window.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, cancelable: true }),
        );
      });
      expect(Object.is(document.activeElement, submitBtn)).toBe(true);

      // Escape closes modal and restores focus to the re-mounted launcher button
      act(() => {
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
      });
      expect(
        proposerHarness.dom.query('[data-testid="cooperative-assault-propose-overlay"]'),
      ).toBeNull();
      const restoredLauncher = proposerHarness.dom.queryButton("coop-propose-open-btn");
      expect(Object.is(document.activeElement, restoredLauncher)).toBe(true);

      // 2. Waiting initiator modal moves focus inside the pending dialog
      proposerHarness.dom.clickButton("coop-propose-open-btn");
      proposerHarness.dom.clickButton("coop-propose-submit-btn");
      proposerHarness.flush();
      const cancelBtn = proposerHarness.dom.queryButton("coop-cancel-btn");
      expect(cancelBtn).not.toBeNull();
      expect(Object.is(document.activeElement, cancelBtn)).toBe(true);
    } finally {
      proposerHarness.dispose();
    }

    // 3. Responder modal moves initial focus inside dialog and traps Tab between Decline/Accept
    const responderHarness = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_1,
      initialSnapshot: {
        epoch: 11,
        legalActions: [acceptAction, declineAction],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_1,
          map: cityMap,
          pendingCooperativeAssault: makeProposal({}),
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
          ],
        }),
      },
      onServerAction: () => null,
      children: <CooperativeAssaultOverlay />,
    });

    try {
      const declineBtn = responderHarness.dom.queryButton("coop-decline-btn");
      const acceptBtn = responderHarness.dom.queryButton("coop-accept-btn");
      expect(declineBtn).not.toBeNull();
      expect(acceptBtn).not.toBeNull();
      expect(Object.is(document.activeElement, declineBtn)).toBe(true);

      act(() => {
        acceptBtn?.focus();
        window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", cancelable: true }));
      });
      expect(Object.is(document.activeElement, declineBtn)).toBe(true);

      act(() => {
        window.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, cancelable: true }),
        );
      });
      expect(Object.is(document.activeElement, acceptBtn)).toBe(true);
    } finally {
      responderHarness.dispose();
    }
  });

  it("suspends cooperative focus trap during online reconnect overlay and resumes when cleared", async () => {
    const cancelAction: LegalAction = ACTION_CANCEL_COOPERATIVE_PROPOSAL;
    const cityMap: WireClientGameState["map"] = {
      hexes: CITY_MAP_HEXES,
      tiles: [],
      tileSlots: {},
    };
    const reconnectHarness = mountCoopSessionHarness({
      onlinePlayerId: TEST_PLAYER_0,
      initialSnapshot: {
        epoch: 10,
        legalActions: [cancelAction],
        state: createWireState({
          turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
          currentPlayerId: TEST_PLAYER_0,
          viewerPlayerId: TEST_PLAYER_0,
          map: cityMap,
          pendingCooperativeAssault: makeProposal({}),
          players: [
            createWirePlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
            createWirePlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
          ],
        }),
      },
      children: (
        <>
          <button type="button" data-testid="outside-coop-focus-target">
            Outside
          </button>
          <CooperativeAssaultOverlay />
        </>
      ),
    });

    try {
      const pendingDialog = reconnectHarness.dom.query(
        '[data-testid="cooperative-assault-pending-overlay"]',
      );
      const outsideTarget = reconnectHarness.dom.queryButton("outside-coop-focus-target");
      expect(pendingDialog).not.toBeNull();
      expect(reconnectHarness.dom.queryButton("coop-cancel-btn")).not.toBeNull();
      expect(outsideTarget).not.toBeNull();

      // Disconnect triggers GameProvider's .online-reconnect-overlay above the waiting initiator dialog
      reconnectHarness.disconnectFromServer();
      expect(reconnectHarness.dom.query(".online-reconnect-overlay")).not.toBeNull();
      expect(
        reconnectHarness.dom.query('[data-testid="cooperative-assault-pending-overlay"]'),
      ).not.toBeNull();

      act(() => {
        outsideTarget?.focus();
      });
      const tabWhileReconnecting = new KeyboardEvent("keydown", { key: "Tab", cancelable: true });
      act(() => {
        window.dispatchEvent(tabWhileReconnecting);
      });
      expect(tabWhileReconnecting.defaultPrevented).toBe(false);
      expect(Object.is(document.activeElement, outsideTarget)).toBe(true);

      // Allow reconnect socket to open & deliver authoritative state_update, clearing .online-reconnect-overlay
      for (let attempt = 0; attempt < 40 && reconnectHarness.socketCount() < 2; attempt += 1) {
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 5));
        });
      }
      expect(reconnectHarness.socketCount()).toBeGreaterThanOrEqual(2);
      reconnectHarness.flush();
      expect(reconnectHarness.dom.query(".online-reconnect-overlay")).toBeNull();
      // The same epoch is redelivered, so focus must return without waiting for a Tab press
      expect(pendingDialog?.contains(document.activeElement)).toBe(true);

      // With reconnect overlay cleared, Tab traps back inside the waiting initiator dialog
      act(() => {
        outsideTarget?.focus();
      });
      const tabAfterReconnect = new KeyboardEvent("keydown", { key: "Tab", cancelable: true });
      act(() => {
        window.dispatchEvent(tabAfterReconnect);
      });
      expect(tabAfterReconnect.defaultPrevented).toBe(true);
      expect(pendingDialog?.contains(document.activeElement)).toBe(true);
    } finally {
      reconnectHarness.dispose();
    }
  });

  it("leaves keyboard focus on replay controls while stepping through a pending proposal", () => {
    const declineAction: LegalAction = {
      [ACTION_RESPOND_TO_COOPERATIVE_PROPOSAL]: { accept: false },
    };
    const renderReplayFrame = () => (
      <GameContext.Provider
        value={createMockGameContext(
          createMinimalState({
            currentPlayerId: TEST_PLAYER_0,
            viewerPlayerId: TEST_PLAYER_1,
            pendingCooperativeAssault: makeProposal({}),
            players: [
              createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
              createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
            ],
          }),
          [declineAction],
          () => {},
          { myPlayerId: TEST_PLAYER_1, epoch: 0, sessionMode: SESSION_MODE_REPLAY },
        )}
      >
        <OverlayProvider>
          <button type="button" data-testid="replay-step-btn">
            Step
          </button>
          <CooperativeAssaultOverlay />
        </OverlayProvider>
      </GameContext.Provider>
    );
    const dom = mountInDom(renderReplayFrame());
    try {
      const stepButton = dom.queryButton("replay-step-btn");
      expect(dom.query('[data-testid="cooperative-assault-response-overlay"]')).not.toBeNull();
      act(() => stepButton?.focus());

      // The next frame must not pull focus into the dialog, and Tab must be free to move on.
      dom.render(renderReplayFrame());
      expect(Object.is(document.activeElement, stepButton)).toBe(true);
      const tab = new KeyboardEvent("keydown", { key: "Tab", cancelable: true });
      act(() => {
        window.dispatchEvent(tab);
      });
      expect(tab.defaultPrevented).toBe(false);
      expect(Object.is(document.activeElement, stepButton)).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("renders activeFighterLabel prefix in CombatPhaseTrack during cooperative combat", () => {
    const dom = mountInDom(
      <CombatPhaseTrack
        phase={COMBAT_PHASE_RANGED_SIEGE}
        activeFighterLabel="Cooperative assault: tovak"
      />
    );
    try {
      expect(dom.container.textContent).toContain("Cooperative assault: tovak —");
    } finally {
      dom.unmount();
    }
  });

  it("renders cooperative city assault waiting copy in WaitingOverlay for non-active players", () => {
    const state = createMinimalState({
      turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
      currentPlayerId: TEST_PLAYER_1,
      players: [
        createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
      ],
      cooperativeAssault: {
        cityCoord: CITY_COORD,
        participants: [TEST_PLAYER_0, TEST_PLAYER_1],
        activeParticipantId: TEST_PLAYER_1,
      },
    });
    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(state, [], () => {}, { myPlayerId: TEST_PLAYER_0 })}
      >
        <WaitingOverlay />
      </GameContext.Provider>
    );
    try {
      expect(dom.container.textContent).toContain(
        `Waiting for ${HERO_TOVAK}'s cooperative city assault...`
      );
    } finally {
      dom.unmount();
    }
  });

  it("uses activeCooperativeParticipantId in CombatOverlay when viewer differs from active fighter", () => {
    const combat = createCombatState({
      phase: COMBAT_PHASE_RANGED_SIEGE,
      enemies: [createCombatEnemy({ instanceId: "enemy_0", name: "Prowlers" })],
      cooperativeParticipants: [TEST_PLAYER_0, TEST_PLAYER_1],
      activeCooperativeParticipantId: TEST_PLAYER_1,
    });
    const state = createMinimalState({
      turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
      currentPlayerId: TEST_PLAYER_0,
      players: [
        createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
      ],
      combat,
    });
    const dom = mountInDom(
      <OverlayProvider>
        <PixiAppProvider>
          <GameContext.Provider
            value={createMockGameContext(state, [], () => {}, { myPlayerId: TEST_PLAYER_0 })}
          >
            <CombatOverlay combat={combat} />
          </GameContext.Provider>
        </PixiAppProvider>
      </OverlayProvider>
    );
    try {
      expect(dom.container.textContent).toContain(`Cooperative assault: ${HERO_TOVAK} —`);
      expect(dom.container.textContent).not.toContain(`Cooperative assault: ${HERO_ARYTHEA}`);
    } finally {
      dom.unmount();
    }
  });
});
