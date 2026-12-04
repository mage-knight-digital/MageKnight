import { describe, expect, it } from "bun:test";
import { act, useContext, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { Window } from "happy-dom";
import {
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  ROUND_PHASE_PLAYER_TURNS,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_SOLO_CONQUEST,
  type CardId,
  type ClientGameState,
  type ClientPlayer,
  type GameConfig,
  type GameEvent,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../src/context/GameContext";
import { GameProvider } from "../src/context/GameProvider";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { TurnActions } from "../src/components/TurnActions/TurnActions";
import {
  ERR_LOCAL_SESSION_NOT_FOUND,
  ERR_SERVER_AT_CAPACITY,
  LOBBY_STATUS_STARTED,
  type ClientMessage,
  type LegalAction,
  type LobbyState,
  type OnlineSessionParams,
  type RustClientGameStateFields,
  type RustClientPlayerFields,
  type ServerMessage,
} from "../src/rust";

// =============================================================================
// Happy-DOM test environment helpers
// =============================================================================

interface MountedDom {
  readonly container: HTMLElement;
  query(selector: string): HTMLElement | null;
  queryButton(testId: string): HTMLButtonElement | null;
  clickButton(testId: string): void;
  clickSelector(selector: string): void;
  unmount(): void;
}

function mountInDom(initialNode: ReactNode): MountedDom {
  const happyWindow = new Window();
  const prevGlobals = {
    window: globalThis.window,
    document: globalThis.document,
    navigator: globalThis.navigator,
    HTMLElement: globalThis.HTMLElement,
    Node: globalThis.Node,
    Event: globalThis.Event,
    KeyboardEvent: globalThis.KeyboardEvent,
    IS_REACT_ACT_ENVIRONMENT: (globalThis as Record<string, unknown>)["IS_REACT_ACT_ENVIRONMENT"],
  };

  Object.assign(globalThis, {
    window: happyWindow,
    document: happyWindow.document,
    navigator: happyWindow.navigator,
    HTMLElement: happyWindow.HTMLElement,
    Node: happyWindow.Node,
    Event: happyWindow.Event,
    KeyboardEvent: happyWindow.KeyboardEvent,
    IS_REACT_ACT_ENVIRONMENT: true,
  });

  const restoreGlobals = (): void => {
    try {
      void happyWindow.close();
    } finally {
      Object.assign(globalThis, prevGlobals);
    }
  };

  let root: Root | null = null;
  let container: ReturnType<Window["document"]["createElement"]>;
  try {
    container = happyWindow.document.createElement("div");
    happyWindow.document.body.appendChild(container);
    act(() => {
      root = createRoot(container as unknown as Element);
      root.render(initialNode);
    });
  } catch (err) {
    try {
      act(() => {
        root?.unmount();
      });
    } finally {
      restoreGlobals();
    }
    throw err;
  }

  return {
    container: container as unknown as HTMLElement,
    query(selector: string): HTMLElement | null {
      return container.querySelector(selector) as unknown as HTMLElement | null;
    },
    queryButton(testId: string): HTMLButtonElement | null {
      return container.querySelector(
        `button[data-testid="${testId}"]`
      ) as unknown as HTMLButtonElement | null;
    },
    clickButton(testId: string) {
      const btn = container.querySelector(
        `button[data-testid="${testId}"]`
      ) as unknown as HTMLButtonElement | null;
      expect(btn).not.toBeNull();
      expect(btn?.disabled).toBe(false);
      act(() => {
        btn?.click();
      });
    },
    clickSelector(selector: string) {
      const btn = container.querySelector(selector) as unknown as HTMLButtonElement | null;
      expect(btn).not.toBeNull();
      act(() => {
        btn?.click();
      });
    },
    unmount() {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        restoreGlobals();
      }
    },
  };
}

// =============================================================================
// Fixture builders
// =============================================================================

const SOLO_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_SOLO,
  scenarioId: SCENARIO_SOLO_CONQUEST,
  heroIds: ["arythea"],
  playerIds: ["player_0"],
  seats: [
    { playerId: "player_0", heroId: "arythea", controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

const HOTSEAT_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_HOTSEAT,
  scenarioId: SCENARIO_FULL_CONQUEST_2P,
  heroIds: ["arythea", "tovak"],
  playerIds: ["player_0", "player_1"],
  seats: [
    { playerId: "player_0", heroId: "arythea", controller: GAME_SEAT_CONTROLLER_LOCAL },
    { playerId: "player_1", heroId: "tovak", controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

function makePlayer(
  overrides: Partial<ClientPlayer & RustClientPlayerFields> = {}
): ClientPlayer {
  return {
    id: "player_0",
    hero: "arythea",
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: ["march"],
    handCount: 1,
    deckCount: 10,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    selectedTactic: "early_bird" as ClientPlayer["selectedTactic"],
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    pending: null,
    ...overrides,
  } as ClientPlayer;
}

function makeState(
  overrides: Partial<ClientGameState & RustClientGameStateFields> = {}
): ClientGameState & RustClientGameStateFields {
  return {
    phase: "round",
    roundPhase: ROUND_PHASE_PLAYER_TURNS,
    timeOfDay: "day",
    round: 1,
    turnOrder: ["player_0"],
    currentPlayerId: "player_0",
    viewerPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [makePlayer()],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: { dice: [] },
    offers: {
      units: [],
      advancedActions: [],
      spells: [],
      commonSkills: [],
      monasteryAdvancedActions: [],
    },
    deckCounts: { spells: 10, advancedActions: 10, artifacts: 10, units: 10 },
    combat: null,
    woundPileCount: 16,
    scenarioEndTriggered: false,
    gameEnded: false,
    totalRounds: 6,
    dummyPlayer: null,
    ...overrides,
  } as unknown as ClientGameState & RustClientGameStateFields;
}

function sampleEvent(type: string, playerId = "player_0"): GameEvent {
  return { type, playerId } as unknown as GameEvent;
}

// =============================================================================
// FakeWebSocket harness
// =============================================================================

interface SocketScriptContext {
  readonly connectionIndex: number;
  readonly url: string;
  deliver(msg: ServerMessage): void;
  closeFromServer(code?: number, reason?: string): void;
}

function mountRecoveryHarness(options: {
  readonly gameConfig?: GameConfig;
  readonly onlineSession?: OnlineSessionParams;
  readonly onConnect: (ctx: SocketScriptContext) => void;
  readonly onClientMessage: (msg: ClientMessage, ctx: SocketScriptContext) => void;
  readonly onExitLocal?: () => void;
}) {
  const sentFrames: ClientMessage[] = [];
  const sockets: FakeWebSocket[] = [];
  let connectionSeq = 0;
  let latestCtx: GameContextValue | null = null;

  class FakeWebSocket {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSED = 3;

    readyState = FakeWebSocket.CONNECTING;
    onopen: (() => void) | null = null;
    onmessage: ((event: { data: string }) => void) | null = null;
    onclose: ((event: { code: number; reason: string }) => void) | null = null;
    onerror: (() => void) | null = null;

    readonly connectionIndex: number;
    readonly url: string;
    readonly ctx: SocketScriptContext;

    constructor(url: string) {
      this.connectionIndex = ++connectionSeq;
      this.url = url;
      sockets.push(this);
      this.ctx = {
        connectionIndex: this.connectionIndex,
        url,
        deliver: (msg: ServerMessage) => {
          act(() => {
            this.onmessage?.({ data: JSON.stringify(msg) });
          });
        },
        closeFromServer: (code = 1006, reason = "") => {
          if (this.readyState === FakeWebSocket.CLOSED) return;
          this.readyState = FakeWebSocket.CLOSED;
          act(() => {
            this.onclose?.({ code, reason });
          });
        },
      };
      options.onConnect(this.ctx);
    }

    open(): void {
      this.readyState = FakeWebSocket.OPEN;
      act(() => {
        this.onopen?.();
      });
    }

    closeFromServer(code = 1006, reason = ""): void {
      this.ctx.closeFromServer(code, reason);
    }

    send(raw: string): void {
      const parsed = JSON.parse(raw) as ClientMessage;
      sentFrames.push(parsed);
      options.onClientMessage(parsed, this.ctx);
    }

    close(): void {
      this.readyState = FakeWebSocket.CLOSED;
    }
  }

  function ContextSpy() {
    latestCtx = useContext(GameContext);
    return <TurnActions />;
  }

  const originalWebSocket = globalThis.WebSocket;
  (globalThis as unknown as { WebSocket: unknown }).WebSocket = FakeWebSocket;

  let dom: MountedDom | null = null;
  const dispose = (): void => {
    try {
      dom?.unmount();
    } finally {
      (globalThis as unknown as { WebSocket: unknown }).WebSocket = originalWebSocket;
    }
  };

  try {
    dom = mountInDom(
      <GameProvider
        serverUrl="ws://localhost:3030/ws"
        gameConfig={options.gameConfig}
        onlineSession={options.onlineSession}
        reconnectBaseDelayMs={1}
        onExitLocal={options.onExitLocal}
      >
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <ContextSpy />
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      </GameProvider>
    );
  } catch (err) {
    dispose();
    throw err;
  }

  return {
    dom,
    sentFrames,
    sockets,
    getCtx: () => latestCtx,
    dispose,
  };
}

async function waitForSocketCount(sockets: readonly unknown[], expected: number): Promise<void> {
  await act(async () => {
    for (let i = 0; i < 40; i++) {
      if (sockets.length >= expected) return;
      await new Promise((resolve) => setTimeout(resolve, 2));
    }
    throw new Error(`Timed out waiting for socket #${expected} (got ${sockets.length})`);
  });
}

// =============================================================================
// Tests
// =============================================================================

describe("Issue #1243: solo & hotseat disconnect preservation and explicit recovery", () => {
  it("preserves solo session across disconnect + resume, disables actions until authoritative snapshot, and never replays new_game", async () => {
    let serverEpoch = 0;
    let currentState = makeState();
    const initialEvents = [sampleEvent("game_started"), sampleEvent("turn_started")];
    const actionEvent = sampleEvent("card_played");

    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "sess_solo_1",
            sessionToken: "tok_solo_1",
          });
          ctx.deliver({
            type: "state_update",
            state: currentState as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: serverEpoch,
            events: initialEvents,
          });
          return;
        }
        if (msg.type === "action") {
          serverEpoch += 1;
          currentState = makeState({ round: 2 });
          ctx.deliver({
            type: "state_update",
            state: currentState as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: serverEpoch,
            events: [actionEvent],
          });
          return;
        }
        if (msg.type === "resume_local_game") {
          // Deliberately wait for test to inspect awaiting-snapshot state before replying!
        }
      },
    });

    try {
      // Open socket #1 -> sends new_game once
      harness.sockets[0]!.open();
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(1);
      expect(harness.getCtx()?.epoch).toBe(0);
      expect(harness.getCtx()?.events).toHaveLength(2);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);

      // Perform a real UI action advancing epoch to 1
      harness.dom.clickButton("end-turn-btn");
      expect(harness.getCtx()?.epoch).toBe(1);
      expect(harness.getCtx()?.events).toHaveLength(3);
      expect(harness.getCtx()?.actionLog).toHaveLength(1);

      // Drop socket #1 unexpectedly
      harness.sockets[0]!.closeFromServer();

      // While reconnecting: actions disabled, overlay shown, sendAction blocked
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);
      expect(harness.getCtx()?.legalActions).toEqual([]);
      act(() => {
        harness.getCtx()?.sendAction("EndTurn", 1);
      });
      expect(harness.sentFrames.filter((f) => f.type === "action")).toHaveLength(1);

      // Wait for reconnect socket #2 and open it
      await waitForSocketCount(harness.sockets, 2);
      harness.sockets[1]!.open();

      // Must send resume_local_game and NEVER a second new_game
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(1);
      expect(harness.sentFrames.filter((f) => f.type === "resume_local_game")).toEqual([
        {
          type: "resume_local_game",
          sessionId: "sess_solo_1",
          sessionToken: "tok_solo_1",
          lastEpoch: 1,
        },
      ]);

      // Still awaiting authoritative snapshot after onopen -> actions STILL disabled!
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);
      act(() => {
        harness.getCtx()?.sendAction("EndTurn", 1);
      });
      expect(harness.sentFrames.filter((f) => f.type === "action")).toHaveLength(1);

      // Deliver authoritative resume snapshot (with empty events)
      harness.sockets[1]!.ctx.deliver({
        type: "state_update",
        state: currentState as unknown as Record<string, unknown>,
        legal_actions: ["EndTurn"],
        epoch: serverEpoch,
        events: [],
      });

      // Overlay gone, actions re-enabled, history preserved without duplication
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
      expect(harness.getCtx()?.epoch).toBe(1);
      expect(harness.getCtx()?.state?.round).toBe(2);
      expect(harness.getCtx()?.events).toHaveLength(3);

      // Subsequent UI click works with resumed epoch 1
      harness.dom.clickButton("end-turn-btn");
      const actionsSent = harness.sentFrames.filter((f) => f.type === "action");
      expect(actionsSent).toHaveLength(2);
      expect(actionsSent[1]).toEqual({ type: "action", action: "EndTurn", epoch: 1 });
    } finally {
      harness.dispose();
    }
  });

  it("preserves hotseat handoff privacy across disconnect + resume and blocks revealing while disconnected", async () => {
    const p0TurnState = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players: [
        makePlayer({ id: "player_0", hero: "arythea" }),
        makePlayer({ id: "player_1", hero: "tovak", hand: [] }),
      ],
    });
    const p1TurnState = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_1",
      viewerPlayerId: "player_1",
      players: [
        makePlayer({ id: "player_0", hero: "arythea", hand: [] }),
        makePlayer({ id: "player_1", hero: "tovak", hand: ["swiftness" as CardId] }),
      ],
    });

    const harness = mountRecoveryHarness({
      gameConfig: HOTSEAT_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "sess_hs_1",
            sessionToken: "tok_hs_1",
          });
          ctx.deliver({
            type: "state_update",
            state: p0TurnState as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [sampleEvent("game_started")],
          });
          return;
        }
        if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: p1TurnState as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("turn_started", "player_1")],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");

      // Advance to player_1 -> HotseatPassScreen appears
      harness.dom.clickButton("end-turn-btn");
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");

      // Disconnect while pass screen is up
      harness.sockets[0]!.closeFromServer();
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).not.toBeNull();

      // Clicking "Reveal turn" while disconnected must NOT reveal player_1
      harness.dom.clickSelector(".hotseat-pass__button");
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();

      // Reconnect and deliver authoritative snapshot for player_1
      await waitForSocketCount(harness.sockets, 2);
      harness.sockets[1]!.open();
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(1);
      expect(harness.sentFrames.filter((f) => f.type === "resume_local_game")).toHaveLength(1);

      harness.sockets[1]!.ctx.deliver({
        type: "state_update",
        state: p1TurnState as unknown as Record<string, unknown>,
        legal_actions: ["EndTurn"],
        epoch: 1,
        events: [],
      });

      // Handoff privacy preserved: still on player_0 until player_1 clicks Reveal turn
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).toBeNull();
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");

      harness.dom.clickSelector(".hotseat-pass__button");
      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.getCtx()?.myPlayerId).toBe("player_1");
      expect(harness.getCtx()?.epoch).toBe(1);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
    } finally {
      harness.dispose();
    }
  });

  it("shows lost-session state on servers without resume support and resets history + handoff on explicit restart", async () => {
    let gameRun = 0;
    const p0State = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players: [
        makePlayer({ id: "player_0", hero: "arythea" }),
        makePlayer({ id: "player_1", hero: "tovak", hand: [] }),
      ],
    });
    const p1State = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_1",
      viewerPlayerId: "player_1",
      players: [
        makePlayer({ id: "player_0", hero: "arythea", hand: [] }),
        makePlayer({ id: "player_1", hero: "tovak", hand: ["march" as CardId] }),
      ],
    });

    const harness = mountRecoveryHarness({
      gameConfig: HOTSEAT_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          gameRun += 1;
          // Intentionally omit local_session_created to simulate a server without local resume
          ctx.deliver({
            type: "state_update",
            state: p0State as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [sampleEvent(`fresh_game_${gameRun}`)],
          });
          return;
        }
        if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: p1State as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("old_action_event", "player_1")],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("end-turn-btn");
      expect(harness.getCtx()?.events).toEqual([sampleEvent("fresh_game_1")]);
      expect(harness.getCtx()?.actionLog).toHaveLength(1);
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();

      // Disconnect: no second socket or silent new_game; lost-session overlay shown
      harness.sockets[0]!.closeFromServer();
      expect(harness.sockets).toHaveLength(1);
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(1);
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);

      // Explicit restart creates a fresh socket, clears old history/actionLog/handoff, and sends new_game
      harness.dom.clickButton("restart-local-game-button");
      expect(harness.sockets).toHaveLength(2);
      harness.sockets[1]!.open();

      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(2);
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.getCtx()?.epoch).toBe(0);
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");
      expect(harness.getCtx()?.actionLog).toEqual([]);
      expect(harness.getCtx()?.events).toEqual([sampleEvent("fresh_game_2")]);
    } finally {
      harness.dispose();
    }
  });

  it("shows lost-session state when server rejects resume with local_session_not_found and recovers via explicit restart", async () => {
    let newGameCount = 0;
    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          newGameCount += 1;
          ctx.deliver({
            type: "local_session_created",
            sessionId: `sess_${newGameCount}`,
            sessionToken: `tok_${newGameCount}`,
          });
          ctx.deliver({
            type: "state_update",
            state: makeState() as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [sampleEvent(`start_${newGameCount}`)],
          });
          return;
        }
        if (msg.type === "resume_local_game") {
          ctx.deliver({
            type: "error",
            message: "Local game session was not found or has expired.",
            errorCode: ERR_LOCAL_SESSION_NOT_FOUND,
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      expect(harness.getCtx()?.events).toEqual([sampleEvent("start_1")]);

      harness.sockets[0]!.closeFromServer();
      await waitForSocketCount(harness.sockets, 2);
      harness.sockets[1]!.open();

      // Resume rejected -> lost-session overlay shown, never auto-replays new_game
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(1);
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);

      // Explicit restart sends new_game over the open socket and resets history
      harness.dom.clickButton("restart-local-game-button");
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(2);
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.getCtx()?.events).toEqual([sampleEvent("start_2")]);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
    } finally {
      harness.dispose();
    }
  });

  it("preserves online session reattachment and gates actions until authoritative snapshot arrives", async () => {
    const lobby: LobbyState = {
      gameId: "ROOM42",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_STARTED,
      slots: [
        { playerId: "player_0", heroId: "arythea", ready: true },
        { playerId: "player_1", heroId: "tovak", ready: true },
      ],
    };
    const onlineSession: OnlineSessionParams = {
      gameId: "ROOM42",
      playerId: "player_0",
      sessionToken: "online_tok_0",
      initialLobby: lobby,
    };

    const harness = mountRecoveryHarness({
      onlineSession,
      onConnect: () => {},
      onClientMessage: () => {},
    });

    try {
      harness.sockets[0]!.open();
      harness.sockets[0]!.ctx.deliver({
        type: "session_joined",
        gameId: "ROOM42",
        playerId: "player_0",
        sessionToken: "online_tok_0",
        lobby,
      });
      harness.sockets[0]!.ctx.deliver({
        type: "state_update",
        state: makeState() as unknown as Record<string, unknown>,
        legal_actions: ["EndTurn"],
        epoch: 2,
        events: [sampleEvent("game_started")],
      });

      expect(harness.getCtx()?.epoch).toBe(2);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);

      // Online socket drops
      harness.sockets[0]!.closeFromServer();
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);

      await waitForSocketCount(harness.sockets, 2);
      harness.sockets[1]!.open();
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(0);
      // Still gated after onopen before authoritative state_update arrives
      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);

      // Reattach delivers SessionJoined + authoritative StateUpdate
      harness.sockets[1]!.ctx.deliver({
        type: "session_joined",
        gameId: "ROOM42",
        playerId: "player_0",
        sessionToken: "online_tok_0",
        lobby,
      });
      harness.sockets[1]!.ctx.deliver({
        type: "state_update",
        state: makeState({ round: 3 }) as unknown as Record<string, unknown>,
        legal_actions: ["EndTurn"],
        epoch: 3,
        events: [],
      });

      expect(harness.dom.query('[data-testid="session-reconnecting-overlay"]')).toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
      expect(harness.getCtx()?.epoch).toBe(3);
      expect(harness.getCtx()?.state?.round).toBe(3);
      expect(harness.getCtx()?.events).toEqual([sampleEvent("game_started")]);
    } finally {
      harness.dispose();
    }
  });

  it("caps local reconnect retries when replacement sockets open then close before delivering state_update", async () => {
    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "local_cap_1",
            sessionToken: "tok_cap_1",
          });
          ctx.deliver({
            type: "state_update",
            state: makeState() as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("start_1")],
          });
        } else if (msg.type === "resume_local_game" && ctx.connectionIndex === 7) {
          ctx.deliver({
            type: "state_update",
            state: makeState({ round: 2 }) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);

      // Drop initial socket, then open-and-close all 5 reconnect attempts without sending state_update
      harness.sockets[0]!.closeFromServer();
      for (let attempt = 1; attempt <= 5; attempt++) {
        await waitForSocketCount(harness.sockets, attempt + 1);
        const sock = harness.sockets[attempt]!;
        sock.open();
        sock.closeFromServer();
      }

      // Give any stray timer a brief window to confirm no 7th socket is created
      await new Promise((resolve) => setTimeout(resolve, 40));
      expect(harness.sockets).toHaveLength(6);

      const overlay = harness.dom.query('[data-testid="session-lost-overlay"]');
      expect(overlay).not.toBeNull();
      expect(overlay?.textContent).toContain("Connection Lost");
      expect(harness.dom.queryButton("retry-local-reconnect-button")).not.toBeNull();
      expect(harness.dom.queryButton("restart-local-game-button")).not.toBeNull();
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(true);

      // Clicking Retry Connection opens socket #7, sends resume_local_game (never new_game), and recovers
      harness.dom.clickButton("retry-local-reconnect-button");
      await waitForSocketCount(harness.sockets, 7);
      harness.sockets[6]!.open();

      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(1);
      expect(harness.sentFrames[harness.sentFrames.length - 1]).toEqual({
        type: "resume_local_game",
        sessionId: "local_cap_1",
        sessionToken: "tok_cap_1",
        lastEpoch: 1,
      });
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.getCtx()?.state?.round).toBe(2);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
    } finally {
      harness.dispose();
    }
  });

  it("sends lastEpoch on local resume, replays missed events, and preserves unapplied pendingHotseatUpdate events", async () => {
    const players = [makePlayer({ id: "player_0" }), makePlayer({ id: "player_1", hero: "tovak" })];
    const p0State = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players,
    });
    const p1State = (round = 1) =>
      makeState({
        round,
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_1",
        viewerPlayerId: "player_1",
        players,
      });

    const harness = mountRecoveryHarness({
      gameConfig: HOTSEAT_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "local_hotseat_epoch",
            sessionToken: "tok_hotseat_epoch",
          });
          ctx.deliver({
            type: "state_update",
            state: p0State as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("p0_turn_start")],
          });
        } else if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: p1State(1) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 2,
            events: [sampleEvent("p0_ended", "player_0")],
          });
        } else if (msg.type === "resume_local_game") {
          if (ctx.connectionIndex === 2) {
            // Same-epoch resume with empty events must preserve pendingHotseatUpdate events
            ctx.deliver({
              type: "state_update",
              state: p1State(1) as unknown as Record<string, unknown>,
              legal_actions: ["EndTurn"],
              epoch: 2,
              events: [],
            });
          } else if (ctx.connectionIndex === 3) {
            // Newer-epoch resume replays missed events since lastEpoch
            ctx.deliver({
              type: "state_update",
              state: p1State(2) as unknown as Record<string, unknown>,
              legal_actions: ["EndTurn"],
              epoch: 3,
              events: [sampleEvent("missed_event", "player_1")],
            });
          }
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("end-turn-btn");

      // Handoff screen is visible for player_1 before revealing turn
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();

      // Drop socket and reconnect at epoch 2 with empty events
      harness.sockets[0]!.closeFromServer();
      await waitForSocketCount(harness.sockets, 2);
      harness.sockets[1]!.open();

      expect(harness.sentFrames[harness.sentFrames.length - 1]).toEqual({
        type: "resume_local_game",
        sessionId: "local_hotseat_epoch",
        sessionToken: "tok_hotseat_epoch",
        lastEpoch: 2,
      });

      // Drop again and reconnect at epoch 3 delivering missed event
      harness.sockets[1]!.closeFromServer();
      await waitForSocketCount(harness.sockets, 3);
      harness.sockets[2]!.open();

      expect(harness.sentFrames[harness.sentFrames.length - 1]).toEqual({
        type: "resume_local_game",
        sessionId: "local_hotseat_epoch",
        sessionToken: "tok_hotseat_epoch",
        lastEpoch: 2,
      });

      // Reveal turn: both prior pending event and missed event must be present
      harness.dom.clickSelector(".hotseat-pass__button");
      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.getCtx()?.epoch).toBe(3);
      expect(harness.getCtx()?.events).toEqual([
        sampleEvent("p0_turn_start"),
        sampleEvent("p0_ended", "player_0"),
        sampleEvent("missed_event", "player_1"),
      ]);
    } finally {
      harness.dispose();
    }
  });

  it("recovers cleanly when an initial new_game is rejected before the first snapshot", async () => {
    let newGameAttempts = 0;
    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          newGameAttempts++;
          if (newGameAttempts === 1) {
            ctx.deliver({
              type: "error",
              message: "Server is at capacity.",
              errorCode: ERR_SERVER_AT_CAPACITY,
            });
          } else {
            ctx.deliver({
              type: "local_session_created",
              sessionId: "local_retry_start",
              sessionToken: "tok_retry_start",
            });
            ctx.deliver({
              type: "state_update",
              state: makeState() as unknown as Record<string, unknown>,
              legal_actions: ["EndTurn"],
              epoch: 1,
              events: [sampleEvent("started_after_retry")],
            });
          }
        }
      },
    });

    try {
      harness.sockets[0]!.open();

      const lostOverlay = harness.dom.query('[data-testid="session-lost-overlay"]');
      expect(lostOverlay).not.toBeNull();
      expect(harness.dom.container.textContent).not.toContain("Initializing game...");
      expect(harness.dom.queryButton("retry-local-reconnect-button")).toBeNull();
      expect(harness.dom.queryButton("restart-local-game-button")).not.toBeNull();

      harness.dom.clickButton("restart-local-game-button");
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.getCtx()?.events).toEqual([sampleEvent("started_after_retry")]);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
    } finally {
      harness.dispose();
    }
  });

  it("sends abandonSessionId on restart and preserves history/actionLog when rolling back a rejected restart", async () => {
    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          if (ctx.connectionIndex === 1) {
            ctx.deliver({
              type: "local_session_created",
              sessionId: "local_prev_1",
              sessionToken: "tok_prev_1",
            });
            ctx.deliver({
              type: "state_update",
              state: makeState() as unknown as Record<string, unknown>,
              legal_actions: ["EndTurn"],
              epoch: 1,
              events: [sampleEvent("prev_game_event")],
            });
          } else {
            ctx.deliver({
              type: "error",
              message: "Server is at capacity.",
              errorCode: ERR_SERVER_AT_CAPACITY,
            });
          }
        } else if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: makeState({ round: 2 }) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 2,
            events: [sampleEvent("prev_action_event")],
          });
        } else if (msg.type === "resume_local_game" && ctx.connectionIndex >= 6) {
          ctx.deliver({
            type: "state_update",
            state: makeState({ round: 2 }) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 2,
            events: [],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("end-turn-btn");
      expect(harness.getCtx()?.epoch).toBe(2);
      expect(harness.getCtx()?.events).toEqual([
        sampleEvent("prev_game_event"),
        sampleEvent("prev_action_event"),
      ]);
      expect(harness.getCtx()?.actionLog).toHaveLength(1);

      // Exhaust reconnect attempts to reach the Connection Lost screen over a disconnected socket.
      harness.sockets[0]!.closeFromServer();
      for (let attempt = 1; attempt <= 5; attempt++) {
        await waitForSocketCount(harness.sockets, attempt + 1);
        harness.sockets[attempt]!.closeFromServer();
      }
      await new Promise((resolve) => setTimeout(resolve, 40));

      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("retry-local-reconnect-button")).not.toBeNull();

      // Explicit restart sends abandonSessionId/abandonSessionToken for previous local session
      harness.dom.clickButton("restart-local-game-button");
      await waitForSocketCount(harness.sockets, 7);
      harness.sockets[6]!.open();

      const restartFrame = harness.sentFrames[harness.sentFrames.length - 1];
      expect(restartFrame?.type).toBe("new_game");
      expect(restartFrame).toMatchObject({
        type: "new_game",
        abandonSessionId: "local_prev_1",
        abandonSessionToken: "tok_prev_1",
      });

      // Restart rejected -> rolls back previousLocalSession so Retry Connection is offered
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("retry-local-reconnect-button")).not.toBeNull();
      expect(harness.dom.queryButton("restart-local-game-button")).not.toBeNull();

      // Clicking Retry Connection over the already-open socket #7 resumes the prior session cleanly
      harness.dom.clickButton("retry-local-reconnect-button");
      expect(harness.sentFrames[harness.sentFrames.length - 1]).toEqual({
        type: "resume_local_game",
        sessionId: "local_prev_1",
        sessionToken: "tok_prev_1",
        lastEpoch: 2,
      });
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.getCtx()?.state?.round).toBe(2);
      expect(harness.getCtx()?.events).toEqual([
        sampleEvent("prev_game_event"),
        sampleEvent("prev_action_event"),
      ]);
      expect(harness.getCtx()?.actionLog).toHaveLength(1);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
    } finally {
      harness.dispose();
    }
  });

  it("preserves hotseat pass-screen handoff when an explicit restart is rejected and Retry resumes", async () => {
    const p0State = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players: [
        makePlayer({ id: "player_0", hero: "arythea" }),
        makePlayer({ id: "player_1", hero: "tovak", hand: [] }),
      ],
    });
    const p1State = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_1",
      viewerPlayerId: "player_1",
      players: [
        makePlayer({ id: "player_0", hero: "arythea", hand: [] }),
        makePlayer({ id: "player_1", hero: "tovak", hand: ["swiftness" as CardId] }),
      ],
    });

    const harness = mountRecoveryHarness({
      gameConfig: HOTSEAT_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          if (ctx.connectionIndex === 1) {
            ctx.deliver({
              type: "local_session_created",
              sessionId: "hs_restart_1",
              sessionToken: "hs_tok_1",
            });
            ctx.deliver({
              type: "state_update",
              state: p0State as unknown as Record<string, unknown>,
              legal_actions: ["EndTurn"],
              epoch: 1,
              events: [sampleEvent("hs_start")],
            });
          } else {
            ctx.deliver({
              type: "error",
              message: "Server is at capacity.",
              errorCode: ERR_SERVER_AT_CAPACITY,
            });
          }
        } else if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: p1State as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 2,
            events: [sampleEvent("hs_p0_ended", "player_0")],
          });
        } else if (msg.type === "resume_local_game" && ctx.connectionIndex >= 6) {
          ctx.deliver({
            type: "state_update",
            state: p1State as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 2,
            events: [],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("end-turn-btn");
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");
      expect(harness.getCtx()?.state?.players[1]?.hand).toEqual([]);

      // Drop socket while pass screen is active and exhaust reconnects
      harness.sockets[0]!.closeFromServer();
      for (let attempt = 1; attempt <= 5; attempt++) {
        await waitForSocketCount(harness.sockets, attempt + 1);
        harness.sockets[attempt]!.closeFromServer();
      }
      await new Promise((resolve) => setTimeout(resolve, 40));

      // Attempt restart -> rejected by server
      harness.dom.clickButton("restart-local-game-button");
      await waitForSocketCount(harness.sockets, 7);
      harness.sockets[6]!.open();
      expect(harness.dom.queryButton("retry-local-reconnect-button")).not.toBeNull();

      // Retry resumes old game -> pass screen MUST still hide player_1's hand until confirmed
      harness.dom.clickButton("retry-local-reconnect-button");
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();
      expect(harness.getCtx()?.myPlayerId).toBe("player_0");
      expect(harness.getCtx()?.state?.players[1]?.hand).toEqual([]);

      harness.dom.clickSelector(".hotseat-pass__button");
      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.getCtx()?.myPlayerId).toBe("player_1");
      expect(harness.getCtx()?.state?.players[1]?.hand).toEqual(["swiftness" as CardId]);
      expect(harness.getCtx()?.events).toEqual([
        sampleEvent("hs_start"),
        sampleEvent("hs_p0_ended", "player_0"),
      ]);
    } finally {
      harness.dispose();
    }
  });

  it("keeps previous local game recoverable via Retry when restart socket closes before server reply", async () => {
    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game" && ctx.connectionIndex === 1) {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "local_drop_restart",
            sessionToken: "tok_drop_restart",
          });
          ctx.deliver({
            type: "state_update",
            state: makeState() as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("before_drop")],
          });
        } else if (msg.type === "resume_local_game" && ctx.connectionIndex === 8) {
          ctx.deliver({
            type: "state_update",
            state: makeState({ round: 3 }) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.sockets[0]!.closeFromServer();
      for (let attempt = 1; attempt <= 5; attempt++) {
        await waitForSocketCount(harness.sockets, attempt + 1);
        harness.sockets[attempt]!.closeFromServer();
      }
      await new Promise((resolve) => setTimeout(resolve, 40));

      // Click Start New Game -> opens socket #7, sends new_game, then socket #7 drops before replying
      harness.dom.clickButton("restart-local-game-button");
      await waitForSocketCount(harness.sockets, 7);
      harness.sockets[6]!.open();
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(2);
      harness.sockets[6]!.closeFromServer();

      // Must NOT auto-replay new_game and must offer Retry Connection for previous game
      await new Promise((resolve) => setTimeout(resolve, 40));
      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(2);
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("retry-local-reconnect-button")).not.toBeNull();

      // Clicking Retry Connection opens socket #8, sends resume_local_game (still only 2 new_games), recovers
      harness.dom.clickButton("retry-local-reconnect-button");
      await waitForSocketCount(harness.sockets, 8);
      harness.sockets[7]!.open();

      expect(harness.sentFrames.filter((f) => f.type === "new_game")).toHaveLength(2);
      expect(harness.sentFrames[harness.sentFrames.length - 1]).toEqual({
        type: "resume_local_game",
        sessionId: "local_drop_restart",
        sessionToken: "tok_drop_restart",
        lastEpoch: 1,
      });
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.getCtx()?.state?.round).toBe(3);
      expect(harness.getCtx()?.events).toEqual([sampleEvent("before_drop")]);
      expect(harness.dom.queryButton("end-turn-btn")?.disabled).toBe(false);
    } finally {
      harness.dispose();
    }
  });

  it("keeps replacementPendingReset across manual Retry when replacement B created before first snapshot", async () => {
    const harness = mountRecoveryHarness({
      gameConfig: SOLO_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          if (ctx.connectionIndex === 1) {
            ctx.deliver({
              type: "local_session_created",
              sessionId: "game_a",
              sessionToken: "tok_a",
            });
            ctx.deliver({
              type: "state_update",
              state: makeState() as unknown as Record<string, unknown>,
              legal_actions: ["EndTurn"],
              epoch: 1,
              events: [sampleEvent("game_a_start")],
            });
          } else {
            // Game B created, then socket closes BEFORE B's first state_update arrives
            ctx.deliver({
              type: "local_session_created",
              sessionId: "game_b",
              sessionToken: "tok_b",
            });
            ctx.closeFromServer();
          }
        } else if (msg.type === "resume_local_game" && ctx.connectionIndex === 13) {
          ctx.deliver({
            type: "state_update",
            state: makeState({ round: 1 }) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("game_b_start")],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("end-turn-btn");
      harness.sockets[0]!.ctx.deliver({
        type: "state_update",
        state: makeState({ round: 2 }) as unknown as Record<string, unknown>,
        legal_actions: ["EndTurn"],
        epoch: 2,
        events: [sampleEvent("game_a_turn")],
      });
      expect(harness.getCtx()?.actionLog).toHaveLength(1);

      harness.sockets[0]!.closeFromServer();
      for (let attempt = 1; attempt <= 5; attempt++) {
        await waitForSocketCount(harness.sockets, attempt + 1);
        harness.sockets[attempt]!.closeFromServer();
      }
      await new Promise((resolve) => setTimeout(resolve, 40));

      // Trigger restart -> socket #7 creates game B then drops before B's first state_update
      harness.dom.clickButton("restart-local-game-button");
      await waitForSocketCount(harness.sockets, 7);
      harness.sockets[6]!.open();

      // Exhaust auto-reconnect attempts (sockets #8..#12) for game B
      for (let idx = 7; idx <= 11; idx++) {
        await waitForSocketCount(harness.sockets, idx + 1);
        harness.sockets[idx]!.closeFromServer();
      }
      await new Promise((resolve) => setTimeout(resolve, 40));

      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).not.toBeNull();
      expect(harness.dom.queryButton("retry-local-reconnect-button")).not.toBeNull();

      // Manual Retry Connection resumes game B and must still reset game A's history and actionLog
      harness.dom.clickButton("retry-local-reconnect-button");
      await waitForSocketCount(harness.sockets, 13);
      harness.sockets[12]!.open();

      expect(harness.sentFrames[harness.sentFrames.length - 1]).toEqual({
        type: "resume_local_game",
        sessionId: "game_b",
        sessionToken: "tok_b",
      });
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.getCtx()?.events).toEqual([sampleEvent("game_b_start")]);
      expect(harness.getCtx()?.actionLog).toEqual([]);
      expect(harness.getCtx()?.state?.round).toBe(1);
    } finally {
      harness.dispose();
    }
  });

  it("carries held hotseat events into activity log when takeover advances back to visible viewer", async () => {
    const p0State = (round = 1) =>
      makeState({
        round,
        turnOrder: ["player_0", "player_1"],
        currentPlayerId: "player_0",
        viewerPlayerId: "player_0",
        players: [
          makePlayer({ id: "player_0", hero: "arythea" }),
          makePlayer({ id: "player_1", hero: "tovak", hand: [] }),
        ],
      });
    const p1State = makeState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_1",
      viewerPlayerId: "player_1",
      players: [
        makePlayer({ id: "player_0", hero: "arythea", hand: [] }),
        makePlayer({ id: "player_1", hero: "tovak", hand: ["march" as CardId] }),
      ],
    });

    const harness = mountRecoveryHarness({
      gameConfig: HOTSEAT_CONFIG,
      onConnect: () => {},
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "hs_takeover_1",
            sessionToken: "hs_tok_takeover_1",
          });
          ctx.deliver({
            type: "state_update",
            state: p0State(1) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [sampleEvent("hs_start")],
          });
        } else if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: p1State as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 2,
            events: [sampleEvent("p0_ended", "player_0")],
          });
        } else if (msg.type === "resume_local_game") {
          // A second viewer took over player_1's turn and returned control to player_0 at epoch 3
          ctx.deliver({
            type: "state_update",
            state: p0State(2) as unknown as Record<string, unknown>,
            legal_actions: ["EndTurn"],
            epoch: 3,
            events: [sampleEvent("p1_ended", "player_1")],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("end-turn-btn");
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();

      harness.sockets[0]!.closeFromServer();
      await waitForSocketCount(harness.sockets, 2);
      harness.sockets[1]!.open();

      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.getCtx()?.epoch).toBe(3);
      expect(harness.getCtx()?.events).toEqual([
        sampleEvent("hs_start"),
        sampleEvent("p0_ended", "player_0"),
        sampleEvent("p1_ended", "player_1"),
      ]);
    } finally {
      harness.dispose();
    }
  });
});
