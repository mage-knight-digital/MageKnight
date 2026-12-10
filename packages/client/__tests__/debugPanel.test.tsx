import { describe, expect, it } from "bun:test";
import { act, useContext, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { Window } from "happy-dom";
import {
  CARD_MARCH,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_TOVAK,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_SOLO_CONQUEST,
  type CardId,
  type GameConfig,
} from "@mage-knight/shared";
import { DebugPanel } from "../src/components/DebugPanel";
import {
  DEBUG_REPORT_SCHEMA_VERSION,
  buildDebugReport,
  describeDebugLegalAction,
  isWireLegalAction,
  type DebugReportV1,
} from "../src/components/DebugPanel/debugReport";
import {
  ACTION_LOG_MAX_ENTRIES,
  ACTION_LOG_TYPE_ACTION,
  ACTION_LOG_TYPE_EVENTS,
  GameContext,
  SESSION_MODE_REPLAY,
  type GameContextValue,
} from "../src/context/GameContext";
import { GameProvider } from "../src/context/GameProvider";
import { ReplayProvider, type ArtifactData } from "../src/context/ReplayProvider";
import { DebugDisplayProvider, useDebugDisplay } from "../src/contexts/DebugDisplayContext";
import {
  LOBBY_STATUS_STARTED,
  RUST_EVENT_GAME_STARTED,
  SESSION_MODE_LOCAL,
  SESSION_MODE_ONLINE,
  type ClientMessage,
  type GameEvent,
  type LegalAction,
  type LobbyState,
  type OnlineSessionParams,
  type ServerMessage,
} from "../src/rust";
import {
  createMinimalPlayer,
  createMinimalState,
  createWirePlayer,
  createWireState,
} from "./helpers/clientStateFixtures";

interface MountedDom {
  readonly happyWindow: Window;
  readonly container: HTMLElement;
  query(selector: string): HTMLElement | null;
  queryAll(selector: string): HTMLElement[];
  clickText(tag: string, text: string): void;
  setInputValue(selector: string, value: string): void;
  unmount(): void;
}

function mountInDom(initialNode: ReactNode): MountedDom {
  const happyWindow = new Window();
  const prevGlobals = {
    window: globalThis.window,
    document: globalThis.document,
    navigator: globalThis.navigator,
    HTMLElement: globalThis.HTMLElement,
    HTMLInputElement: globalThis.HTMLInputElement,
    HTMLAnchorElement: globalThis.HTMLAnchorElement,
    Node: globalThis.Node,
    Event: globalThis.Event,
    KeyboardEvent: globalThis.KeyboardEvent,
    Blob: globalThis.Blob,
    URL: globalThis.URL,
    IS_REACT_ACT_ENVIRONMENT: (globalThis as Record<string, unknown>)["IS_REACT_ACT_ENVIRONMENT"],
  };

  Object.assign(globalThis, {
    window: happyWindow,
    document: happyWindow.document,
    navigator: happyWindow.navigator,
    HTMLElement: happyWindow.HTMLElement,
    HTMLInputElement: happyWindow.HTMLInputElement,
    HTMLAnchorElement: happyWindow.HTMLAnchorElement,
    Node: happyWindow.Node,
    Event: happyWindow.Event,
    KeyboardEvent: happyWindow.KeyboardEvent,
    Blob: happyWindow.Blob,
    URL: happyWindow.URL,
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

  const findByText = (tag: string, text: string): HTMLElement => {
    const els = Array.from(container.querySelectorAll(tag)) as unknown as HTMLElement[];
    const match = els.find((el) => el.textContent?.trim() === text);
    if (!match) {
      throw new Error(`Could not find <${tag}> with exact text "${text}"`);
    }
    return match;
  };

  return {
    happyWindow,
    container: container as unknown as HTMLElement,
    query(selector: string): HTMLElement | null {
      return container.querySelector(selector) as unknown as HTMLElement | null;
    },
    queryAll(selector: string): HTMLElement[] {
      return Array.from(container.querySelectorAll(selector)) as unknown as HTMLElement[];
    },
    clickText(tag: string, text: string) {
      const el = findByText(tag, text);
      act(() => {
        el.click();
      });
    },
    setInputValue(selector: string, value: string) {
      const input = container.querySelector(selector) as
        | (HTMLInputElement & { attachEvent?: () => void; detachEvent?: () => void })
        | null;
      if (!input) {
        throw new Error(`Could not find input "${selector}"`);
      }
      // React evaluates `isEventSupported("input")` at import time; when happy-dom is mounted
      // per-test after react-dom loads, React falls back to the focusin/keyup polyfill.
      input.attachEvent ??= () => {};
      input.detachEvent ??= () => {};
      const setter = Object.getOwnPropertyDescriptor(
        happyWindow.HTMLInputElement.prototype,
        "value"
      )?.set;
      act(() => {
        input.dispatchEvent(
          new happyWindow.Event("focusin", { bubbles: true }) as unknown as Event
        );
        setter?.call(input, value);
        input.dispatchEvent(
          new happyWindow.Event("input", { bubbles: true }) as unknown as Event
        );
        input.dispatchEvent(
          new happyWindow.Event("keyup", { bubbles: true }) as unknown as Event
        );
        input.dispatchEvent(
          new happyWindow.Event("focusout", { bubbles: true }) as unknown as Event
        );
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

const SOLO_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_SOLO,
  scenarioId: SCENARIO_SOLO_CONQUEST,
  heroIds: [HERO_ARYTHEA],
  playerIds: ["player_0"],
  seats: [
    { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

const HOTSEAT_CONFIG: GameConfig = {
  launchMode: GAME_LAUNCH_MODE_HOTSEAT,
  scenarioId: SCENARIO_FULL_CONQUEST_2P,
  heroIds: [HERO_ARYTHEA, HERO_TOVAK],
  playerIds: ["player_0", "player_1"],
  seats: [
    { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
    { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
  ],
};

interface SocketScriptContext {
  deliver(msg: ServerMessage): void;
}

function mountDebugPanelWithGameProvider(options: {
  readonly gameConfig?: GameConfig;
  readonly onlineSession?: OnlineSessionParams;
  readonly seed?: number;
  readonly onClientMessage?: (msg: ClientMessage, ctx: SocketScriptContext) => void;
}) {
  const sentFrames: ClientMessage[] = [];
  const sockets: Array<{
    open(): void;
    ctx: SocketScriptContext;
  }> = [];
  let latestCtx: GameContextValue | null = null;
  let latestDisplaySettings: ReturnType<typeof useDebugDisplay>["settings"] | null = null;

  class FakeWebSocket {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSED = 3;

    readyState = FakeWebSocket.CONNECTING;
    onopen: (() => void) | null = null;
    onmessage: ((event: { data: string }) => void) | null = null;
    onclose: ((event: { code: number; reason: string }) => void) | null = null;
    onerror: (() => void) | null = null;

    readonly ctx: SocketScriptContext;

    constructor(_url: string) {
      this.ctx = {
        deliver: (msg: ServerMessage) => {
          act(() => {
            this.onmessage?.({ data: JSON.stringify(msg) });
          });
        },
      };
      sockets.push({
        open: () => {
          this.readyState = FakeWebSocket.OPEN;
          act(() => {
            this.onopen?.();
          });
        },
        ctx: this.ctx,
      });
    }

    send(raw: string): void {
      const parsed = JSON.parse(raw) as ClientMessage;
      sentFrames.push(parsed);
      options.onClientMessage?.(parsed, this.ctx);
    }

    close(): void {
      this.readyState = FakeWebSocket.CLOSED;
    }
  }

  function SpyHarness() {
    latestCtx = useContext(GameContext);
    latestDisplaySettings = useDebugDisplay().settings;
    return (
      <>
        <button
          type="button"
          data-testid="send-test-action"
          onClick={() =>
            latestCtx?.sendAction({
              PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH },
            })
          }
        >
          Send Test Action
        </button>
        <DebugPanel />
      </>
    );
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
        seed={options.seed}
        reconnectBaseDelayMs={1}
      >
        <DebugDisplayProvider>
          <SpyHarness />
        </DebugDisplayProvider>
      </GameProvider>
    );
  } catch (err) {
    dispose();
    throw err;
  }

  return {
    dom,
    sockets,
    sentFrames,
    getCtx: () => latestCtx,
    getDisplaySettings: () => latestDisplaySettings,
    dispose,
  };
}

function setClipboardMock(
  happyWindow: Window,
  impl: { writeText: (text: string) => Promise<void> } | undefined
): void {
  Object.defineProperty(happyWindow.navigator, "clipboard", {
    configurable: true,
    value: impl,
  });
  Object.defineProperty(globalThis.navigator, "clipboard", {
    configurable: true,
    value: impl,
  });
}

async function clickAsyncButton(dom: MountedDom, label: string): Promise<void> {
  const buttons = dom.queryAll("button");
  const btn = buttons.find((el) => el.textContent?.trim() === label);
  if (!btn) {
    throw new Error(`Button "${label}" not found`);
  }
  await act(async () => {
    btn.click();
    await Promise.resolve();
  });
}

describe("Issue #1214: Read-only Rust Diagnostics Debug Panel", () => {
  it("guards #1345 mk-cli debug strings cleanly with isWireLegalAction and describeDebugLegalAction", () => {
    expect(isWireLegalAction("EndTurn")).toBe(true);
    expect(isWireLegalAction({ PlayCardBasic: { hand_index: 0, card_id: "march" } })).toBe(true);

    const debugString = 'PlayCardBasic { hand_index: 0, card_id: CardId("march") }';
    expect(isWireLegalAction(debugString)).toBe(false);
    expect(isWireLegalAction({})).toBe(false);
    expect(isWireLegalAction([])).toBe(false);
    expect(isWireLegalAction(null)).toBe(false);
    expect(isWireLegalAction({ PlayCardBasic: null })).toBe(false);

    const formattedWire = describeDebugLegalAction({
      PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH },
    });
    expect(formattedWire).toEqual({
      isWire: true,
      variant: "PlayCardBasic",
      label: "Play March (basic)",
      rawData: { hand_index: 0, card_id: CARD_MARCH },
    });

    const formattedDebug = describeDebugLegalAction(debugString);
    expect(formattedDebug).toEqual({
      isWire: false,
      variant: "PlayCardBasic",
      label: debugString,
    });

    // Malformed wire-shaped replay payload (e.g. Move without target) falls back safely
    expect(describeDebugLegalAction({ Move: {} })).toEqual({
      isWire: false,
      variant: "Move",
      label: '{"Move":{}}',
    });
  });

  it("renders live Rust epoch, state summary, and filterable legalActions without state.validActions", () => {
    const wireState = createWireState({
      round: 2,
      totalRounds: 6,
      phase: "round",
      roundPhase: "player_turns",
      timeOfDay: "night",
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players: [
        createWirePlayer({
          id: "player_0",
          pending: {
            kind: "choice",
            label: "Choose bonus",
            options: ["+1 Move", "+1 Influence"],
          },
        }),
      ],
      combat: {
        phase: "block",
        enemies: [
          {
            instanceId: "enemy_0",
            enemyId: "orc_marauder",
            name: "Orc Marauder",
            color: "green",
            attack: 3,
            attackElement: "physical",
            armor: 3,
            fame: 2,
            abilities: [],
            resistances: [],
            attacks: null,
            isBlocked: false,
            isDefeated: false,
          },
        ],
        woundsThisCombat: 1,
        fameGained: 0,
        isAtFortifiedSite: false,
        declaredAttackTargets: null,
        declaredAttackType: null,
        declaredAttackArmorNeeded: null,
      },
    });

    const actions: LegalAction[] = [
      { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } },
      { Move: { target: { q: 1, r: 0 }, cost: 2 } },
      "EndTurn",
    ];

    const harness = mountDebugPanelWithGameProvider({
      gameConfig: SOLO_CONFIG,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "state_update",
            state: wireState,
            legal_actions: actions,
            epoch: 3,
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 424242, hero: HERO_ARYTHEA }],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickText("button", "Debug");

      expect(harness.dom.query('[data-testid="debug-epoch"]')?.textContent).toBe("3");
      expect(harness.dom.query('[data-testid="debug-round"]')?.textContent).toBe("2 / 6");
      expect(harness.dom.query('[data-testid="debug-phase"]')?.textContent).toBe(
        "round / player_turns / night"
      );
      expect(harness.dom.query('[data-testid="debug-current-player"]')?.textContent).toBe(
        "player_0"
      );
      expect(harness.dom.query('[data-testid="debug-seed"]')?.textContent).toBe("424242");
      expect(harness.dom.query('[data-testid="debug-pending"]')?.textContent).toContain(
        "choice: Choose bonus [2 opts]"
      );
      expect(harness.dom.query('[data-testid="debug-combat"]')?.textContent).toContain(
        "block (1 enemies, 1 wounds)"
      );

      const actionsText = harness.dom.query('[data-testid="debug-legal-actions"]')?.textContent ?? "";
      expect(actionsText).toContain("Play March (basic)");
      expect(actionsText).toContain("Move to (1,0)");
      expect(actionsText).toContain("End Turn");

      // Filter legal actions and clear filter
      harness.dom.setInputValue('input[aria-label="Filter legal actions"]', "march");
      const filteredText =
        harness.dom.query('[data-testid="debug-legal-actions"]')?.textContent ?? "";
      expect(filteredText).toContain("Play March (basic)");
      expect(filteredText).not.toContain("Move to (1,0)");
      expect(harness.dom.container.textContent).toContain("Legal Actions (1 / 3)");

      harness.dom.setInputValue('input[aria-label="Filter legal actions"]', "");
      expect(harness.dom.container.textContent).toContain("Legal Actions (3)");

      // Log to Console emits state, legalActions, and epoch
      const loggedArgs: unknown[][] = [];
      const origLog = console.log;
      console.log = (...args: unknown[]) => {
        loggedArgs.push(args);
      };
      try {
        harness.dom.clickText("button", "Log to Console");
      } finally {
        console.log = origLog;
      }
      expect(loggedArgs.some((args) => args[0] === "=== EPOCH ===" && args[1] === 3)).toBe(true);
      expect(loggedArgs.some((args) => args[0] === "=== LEGAL ACTIONS ===")).toBe(true);
      expect(loggedArgs.some((args) => args[0] === "=== RUST CLIENT STATE ===")).toBe(true);
    } finally {
      harness.dispose();
    }
  });

  it("records both action and events batches in EventLogTab and enforces the 200-entry cap", () => {
    let epoch = 1;
    const harness = mountDebugPanelWithGameProvider({
      gameConfig: SOLO_CONFIG,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "state_update",
            state: createWireState(),
            legal_actions: [{ PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } }],
            epoch,
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 777, hero: HERO_ARYTHEA }],
          });
        } else if (msg.type === "action") {
          epoch += 1;
          ctx.deliver({
            type: "state_update",
            state: createWireState({ round: 2 }),
            legal_actions: ["EndTurn"],
            epoch,
            events: [
              {
                type: "cardPlayed",
                player_id: "player_0",
                card_id: CARD_MARCH,
                mode: "basic",
              },
            ],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickText("button", "Debug");

      // Send a live action which produces an "action" entry + an "events" entry
      act(() => {
        harness.dom.query('[data-testid="send-test-action"]')?.click();
      });

      harness.dom.clickText("button", "Event Log");
      expect(harness.getCtx()?.sessionMode).toBe(SESSION_MODE_LOCAL);
      expect(harness.getCtx()?.actionLog.map((e) => e.type)).toEqual([
        ACTION_LOG_TYPE_EVENTS,
        ACTION_LOG_TYPE_ACTION,
        ACTION_LOG_TYPE_EVENTS,
      ]);
      const statsText = harness.dom.query('[data-testid="event-log-stats"]')?.textContent ?? "";
      expect(statsText).toContain("3 entries (1 actions, 2 event batches)");

      // Expand and collapse log entries
      harness.dom.clickText("button", "Expand All");
      expect(harness.dom.container.textContent).toContain('"cardPlayed"');
      harness.dom.clickText("button", "Collapse All");
      expect(harness.dom.query(".event-log-entry__data")).toBeNull();

      // Push > 200 additional event updates and verify bounded FIFO cap at 200 entries
      for (let i = 0; i < ACTION_LOG_MAX_ENTRIES + 5; i++) {
        epoch += 1;
        harness.sockets[0]!.ctx.deliver({
          type: "state_update",
          state: createWireState(),
          legal_actions: ["EndTurn"],
          epoch,
          events: [{ type: "actionTaken", player_id: "player_0", action_type: `step_${i}` }],
        });
      }

      const logEntries = harness.getCtx()?.actionLog ?? [];
      expect(logEntries).toHaveLength(ACTION_LOG_MAX_ENTRIES);
      const lastEvents = logEntries[logEntries.length - 1]?.data as readonly GameEvent[];
      expect(lastEvents[0]).toMatchObject({ action_type: `step_${ACTION_LOG_MAX_ENTRIES + 4}` });
      const firstEntryData = logEntries[0]?.data;
      expect(JSON.stringify(firstEntryData)).not.toContain("step_0");
    } finally {
      harness.dispose();
    }
  });

  it("never leaks online sessionToken or unshown pendingHotseatUpdate in Copy Bug Report or Download JSON", async () => {
    const lobby: LobbyState = {
      gameId: "ROOM99",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_STARTED,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: "player_1", heroId: HERO_TOVAK, ready: true },
      ],
    };
    const onlineSession: OnlineSessionParams = {
      gameId: "ROOM99",
      playerId: "player_0",
      sessionToken: "secret-token-xyz",
      initialLobby: lobby,
    };

    const onlineHarness = mountDebugPanelWithGameProvider({ onlineSession });
    try {
      onlineHarness.sockets[0]!.open();
      onlineHarness.sockets[0]!.ctx.deliver({
        type: "session_joined",
        gameId: "ROOM99",
        playerId: "player_0",
        sessionToken: "secret-token-xyz",
        lobby,
      });
      onlineHarness.sockets[0]!.ctx.deliver({
        type: "state_update",
        state: createWireState(),
        legal_actions: ["EndTurn"],
        epoch: 4,
        events: [{ type: RUST_EVENT_GAME_STARTED, seed: 0, hero: HERO_ARYTHEA }],
      });

      onlineHarness.dom.clickText("button", "Debug");
      expect(onlineHarness.dom.query('[data-testid="debug-seed"]')?.textContent).toBe(
        "Redacted (online)"
      );

      let copiedJson = "";
      setClipboardMock(onlineHarness.dom.happyWindow, {
        writeText: async (text: string) => {
          copiedJson = text;
        },
      });
      await clickAsyncButton(onlineHarness.dom, "Copy Bug Report");

      let downloadedJson = "";
      const origCreateObjectURL = globalThis.URL.createObjectURL;
      const origRevokeObjectURL = globalThis.URL.revokeObjectURL;
      const origAnchorClick = onlineHarness.dom.happyWindow.HTMLAnchorElement.prototype.click;
      globalThis.URL.createObjectURL = ((blob: Blob) => {
        void blob.text().then((t) => {
          downloadedJson = t;
        });
        return "blob:test-debug-report";
      }) as typeof URL.createObjectURL;
      globalThis.URL.revokeObjectURL = () => {};
      onlineHarness.dom.happyWindow.HTMLAnchorElement.prototype.click = () => {};

      try {
        await act(async () => {
          const buttons = onlineHarness.dom.queryAll("button");
          buttons.find((b) => b.textContent?.trim() === "Download JSON")?.click();
          await Promise.resolve();
        });
      } finally {
        globalThis.URL.createObjectURL = origCreateObjectURL;
        globalThis.URL.revokeObjectURL = origRevokeObjectURL;
        onlineHarness.dom.happyWindow.HTMLAnchorElement.prototype.click = origAnchorClick;
      }

      for (const serialized of [copiedJson, downloadedJson]) {
        expect(serialized).not.toBe("");
        expect(serialized).not.toContain("secret-token-xyz");
        expect(serialized).not.toContain("sessionToken");
        const parsed = JSON.parse(serialized) as DebugReportV1;
        expect(parsed.schemaVersion).toBe(DEBUG_REPORT_SCHEMA_VERSION);
        expect(parsed.mode).toBe(SESSION_MODE_ONLINE);
        expect(parsed.seed).toBeNull();
        expect(parsed.epoch).toBe(4);
        expect(parsed.myPlayerId).toBe("player_0");
        expect(parsed.viewerPlayerId).toBe("player_0");
      }
    } finally {
      onlineHarness.dispose();
    }

    // Hotseat privacy isolation: unshown pendingHotseatUpdate must not leak before Continue
    const p0State = createWireState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_0",
      viewerPlayerId: "player_0",
      players: [
        createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA }),
        createWirePlayer({ id: "player_1", hero: HERO_TOVAK, hand: [] }),
      ],
    });
    const p1State = createWireState({
      turnOrder: ["player_0", "player_1"],
      currentPlayerId: "player_1",
      viewerPlayerId: "player_1",
      players: [
        createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA, hand: [] }),
        createWirePlayer({
          id: "player_1",
          hero: HERO_TOVAK,
          hand: ["secret_p1_card" as CardId],
        }),
      ],
    });

    const hotseatHarness = mountDebugPanelWithGameProvider({
      gameConfig: HOTSEAT_CONFIG,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "state_update",
            state: p0State,
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 555, hero: HERO_ARYTHEA }],
          });
        } else if (msg.type === "action") {
          ctx.deliver({
            type: "state_update",
            state: p1State,
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [
              {
                type: "actionTaken",
                player_id: "player_1",
                action_type: "secret_handoff_event",
              },
            ],
          });
        }
      },
    });

    try {
      hotseatHarness.sockets[0]!.open();
      hotseatHarness.dom.clickText("button", "Debug");

      act(() => {
        hotseatHarness.dom.query('[data-testid="send-test-action"]')?.click();
      });

      // HotseatPassScreen is active — pendingHotseatUpdate must NOT be present in exported report
      expect(hotseatHarness.dom.query(".hotseat-pass")).not.toBeNull();
      let preContinueJson = "";
      setClipboardMock(hotseatHarness.dom.happyWindow, {
        writeText: async (text: string) => {
          preContinueJson = text;
        },
      });
      await clickAsyncButton(hotseatHarness.dom, "Copy Bug Report");
      expect(preContinueJson).not.toContain("secret_p1_card");
      expect(preContinueJson).not.toContain("secret_handoff_event");
      expect(preContinueJson).not.toContain("pendingHotseatUpdate");

      // Also verify direct buildDebugReport ignores unexpected extra properties
      const dirtyReport = buildDebugReport({
        ...(hotseatHarness.getCtx() as GameContextValue),
        ...({ sessionToken: "secret-token-xyz", pendingHotseatUpdate: p1State } as Record<
          string,
          unknown
        >),
      });
      const dirtySerialized = JSON.stringify(dirtyReport);
      expect(dirtySerialized).not.toContain("secret-token-xyz");
      expect(dirtySerialized).not.toContain("pendingHotseatUpdate");
      expect(dirtySerialized).not.toContain("secret_p1_card");

      // After completing hotseat handoff, player_1's state and events are legitimately visible
      const continueBtn = hotseatHarness.dom.query(".hotseat-pass__button");
      expect(continueBtn).not.toBeNull();
      act(() => {
        continueBtn?.click();
      });
      let postContinueJson = "";
      setClipboardMock(hotseatHarness.dom.happyWindow, {
        writeText: async (text: string) => {
          postContinueJson = text;
        },
      });
      await clickAsyncButton(hotseatHarness.dom, "Copy Bug Report");
      expect(postContinueJson).toContain("secret_p1_card");
      expect(postContinueJson).toContain("secret_handoff_event");
    } finally {
      hotseatHarness.dispose();
    }
  });

  it("renders #1345 mk-cli debug-string legal_actions as Display-only (replay) and shows read-only replay events", async () => {
    const debugActionStr = 'PlayCardBasic { hand_index: 0, card_id: CardId("march") }';
    const replayState = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ id: "player_0", hand: [CARD_MARCH] })],
    });
    const artifact: ArtifactData = {
      run: { seed: 9001, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: replayState,
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 9001, hero: HERO_ARYTHEA }],
            legal_actions: [
              debugActionStr as unknown as LegalAction,
              { Move: {} } as unknown as LegalAction,
            ],
          },
        },
      ],
    };

    const dom = mountInDom(
      <ReplayProvider artifact={artifact} playerId="player_0" artifactName="mk-cli-sample.json">
        <DebugDisplayProvider>
          <DebugPanel />
        </DebugDisplayProvider>
      </ReplayProvider>
    );

    try {
      dom.clickText("button", "Debug");

      expect(dom.query('[data-testid="debug-seed"]')?.textContent).toBe("9001");
      const actionsText = dom.query('[data-testid="debug-legal-actions"]')?.textContent ?? "";
      expect(actionsText).toContain(debugActionStr);
      expect(actionsText).toContain('{"Move":{}}');
      expect(actionsText).toContain("Display-only (replay)");
      expect(actionsText).not.toContain("Play Card Basic");

      // Exported replay report includes replay metadata and mode="replay"
      let copiedJson = "";
      setClipboardMock(dom.happyWindow, {
        writeText: async (text: string) => {
          copiedJson = text;
        },
      });
      await clickAsyncButton(dom, "Copy Bug Report");
      const report = JSON.parse(copiedJson) as DebugReportV1;
      expect(report.mode).toBe(SESSION_MODE_REPLAY);
      expect(report.seed).toBe(9001);
      expect(report.replay).toEqual({
        frameIndex: 0,
        totalFrames: 1,
        outcome: "ended",
        steps: 1,
        artifactName: "mk-cli-sample.json",
      });

      // Event Log tab shows read-only replay event batches and disables Clear/Logging toggle
      dom.clickText("button", "Event Log");
      const statsText = dom.query('[data-testid="event-log-stats"]')?.textContent ?? "";
      expect(statsText).toContain("1 entries (0 actions, 1 event batches)");
      expect(statsText).toContain("Read-only replay");
      const clearBtn = dom.queryAll("button").find((b) => b.textContent?.trim() === "Clear") as
        | HTMLButtonElement
        | undefined;
      expect(clearBtn?.disabled).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("shows inline error feedback with fallback hint when clipboard rejects or is unavailable", async () => {
    const harness = mountDebugPanelWithGameProvider({
      gameConfig: SOLO_CONFIG,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "state_update",
            state: createWireState(),
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 123, hero: HERO_ARYTHEA }],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickText("button", "Debug");

      // Case 1: navigator.clipboard.writeText rejects
      setClipboardMock(harness.dom.happyWindow, {
        writeText: async () => Promise.reject(new Error("Clipboard permission denied")),
      });
      await clickAsyncButton(harness.dom, "Copy Bug Report");

      const reportFeedback = harness.dom.query('[data-testid="bug-report-feedback"]');
      expect(reportFeedback?.getAttribute("role")).toBe("alert");
      expect(reportFeedback?.textContent).toContain("Clipboard permission denied");
      expect(reportFeedback?.textContent).toContain("Download JSON");

      // Case 2: navigator.clipboard is undefined
      setClipboardMock(harness.dom.happyWindow, undefined);
      await clickAsyncButton(harness.dom, "Copy Bug Report");

      const missingFeedback = harness.dom.query('[data-testid="bug-report-feedback"]');
      expect(missingFeedback?.getAttribute("role")).toBe("alert");
      expect(missingFeedback?.textContent).toContain("Clipboard API is unavailable");

      // Case 3: EventLogTab Copy Log rejection
      setClipboardMock(harness.dom.happyWindow, {
        writeText: async () => Promise.reject(new Error("Log copy denied")),
      });
      harness.dom.clickText("button", "Event Log");
      await clickAsyncButton(harness.dom, "Copy Log");

      const logFeedback = harness.dom.query('[data-testid="event-log-copy-feedback"]');
      expect(logFeedback?.getAttribute("role")).toBe("alert");
      expect(logFeedback?.textContent).toContain("Log copy denied");
      expect(logFeedback?.textContent).toContain("Download JSON");
    } finally {
      harness.dispose();
    }
  });

  it("preserves DisplayTab toggles updating DebugDisplayContext and renders AudioTab intact", () => {
    const harness = mountDebugPanelWithGameProvider({
      gameConfig: SOLO_CONFIG,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "state_update",
            state: createWireState(),
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [],
          });
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickText("button", "Debug");

      // DisplayTab toggles
      harness.dom.clickText("button", "Display");
      expect(harness.getDisplaySettings()).toEqual({
        showCoordinates: false,
        showBoundaryEdges: false,
        showTileNames: false,
      });

      const checkboxes = harness.dom.queryAll('input[type="checkbox"]') as HTMLInputElement[];
      expect(checkboxes).toHaveLength(3);
      for (const box of checkboxes) {
        act(() => {
          box.click();
        });
      }
      expect(harness.getDisplaySettings()).toEqual({
        showCoordinates: true,
        showBoundaryEdges: true,
        showTileNames: true,
      });

      // AudioTab renders intact
      harness.dom.clickText("button", "Audio");
      const panelText = harness.dom.query('[data-testid="debug-panel"]')?.textContent ?? "";
      expect(panelText).toContain("Sound Effects");
      expect(panelText).toContain("Ambient Music");
      expect(panelText).toContain("Mute");
      expect(panelText).toContain("Play All");

      // Keyboard ArrowRight / ArrowLeft roving tabIndex navigation across tabs
      const audioTab = harness.dom.query('#debug-tab-audio') as HTMLButtonElement | null;
      expect(audioTab?.getAttribute("tabindex")).toBe("0");
      expect(harness.dom.query('#debug-tab-display')?.getAttribute("tabindex")).toBe("-1");
      act(() => {
        audioTab?.dispatchEvent(
          new harness.dom.happyWindow.KeyboardEvent("keydown", {
            key: "ArrowRight",
            bubbles: true,
          }) as unknown as Event
        );
      });
      expect(harness.dom.query('#debug-tab-display')?.getAttribute("aria-selected")).toBe("true");
      expect(harness.dom.query('#debug-tab-display')?.getAttribute("tabindex")).toBe("0");
      expect(audioTab?.getAttribute("tabindex")).toBe("-1");
    } finally {
      harness.dispose();
    }
  });
});
