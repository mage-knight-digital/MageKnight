import { describe, expect, it } from "bun:test";
import { act, useContext } from "react";
import {
  CARD_MARCH,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_LAUNCH_MODE_SOLO,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_TOVAK,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_SOLO_CONQUEST,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  type CardId,
  type GameConfig,
} from "@mage-knight/shared";
import { DebugPanel } from "../src/components/DebugPanel";
import {
  DEBUG_REPORT_SCHEMA_VERSION,
  buildDebugReport,
  describeDebugLegalAction,
  type DebugReportV1,
} from "../src/components/DebugPanel/debugReport";
import {
  ACTION_LOG_MAX_ENTRIES,
  ACTION_LOG_TYPE_ACTION,
  ACTION_LOG_TYPE_EVENTS,
  GameContext,
  capActionLogEntries,
  deriveSeedFromEvents,
  type ActionLogEntry,
  type GameContextValue,
} from "../src/contexts/GameContext";
import {
  REPLAY_ARTIFACT_VERSION,
  ReplayProvider,
  type ArtifactData,
} from "../src/contexts/ReplayProvider";
import { DebugDisplayProvider, useDebugDisplay } from "../src/contexts/DebugDisplayContext";
import { useReplay } from "../src/hooks/useReplay";
import {
  ERR_DEBUG_UNAVAILABLE,
  ERR_INVALID_PAYLOAD,
  LOBBY_STATUS_STARTED,
  RUST_EVENT_GAME_STARTED,
  SESSION_MODE_LOCAL,
  SESSION_MODE_ONLINE,
  SESSION_MODE_REPLAY,
  WS_CLOSE_POLICY_VIOLATION,
  isWireLegalAction,
  type ClientMessage,
  type GameEvent,
  type LegalAction,
  type LobbyState,
  type OnlineSessionParams,
} from "../src/rust";
import { writeToClipboard } from "../src/utils/clipboard";
import {
  createMinimalPlayer,
  createMinimalState,
  createWirePlayer,
  createWireState,
} from "./helpers/clientStateFixtures";
import { mountInDom, setClipboardMock, type MountedDom } from "./helpers/domTestHarness";
import type { FakeSocketContext } from "./helpers/fakeWebSocketHarness";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";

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

function mountDebugPanelWithGameProvider(options: {
  readonly gameConfig?: GameConfig;
  readonly onlineSession?: OnlineSessionParams;
  readonly seed?: number;
  readonly devEnabled?: boolean;
  readonly onClientMessage?: (msg: ClientMessage, ctx: FakeSocketContext) => void;
}) {
  let latestDisplaySettings: ReturnType<typeof useDebugDisplay>["settings"] | null = null;

  function SpyHarness() {
    const ctx = useContext(GameContext);
    latestDisplaySettings = useDebugDisplay().settings;
    return (
      <>
        <button
          type="button"
          data-testid="send-test-action"
          onClick={() =>
            ctx?.sendAction({
              PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH },
            })
          }
        >
          Send Test Action
        </button>
        <DebugPanel devEnabled={options.devEnabled} />
      </>
    );
  }

  const harness = mountGameProviderHarness({
    gameConfig: options.gameConfig,
    onlineSession: options.onlineSession,
    seed: options.seed,
    devEnabled: options.devEnabled,
    onClientMessage: options.onClientMessage,
    children: (
      <DebugDisplayProvider>
        <SpyHarness />
      </DebugDisplayProvider>
    ),
  });

  return {
    ...harness,
    getDisplaySettings: () => latestDisplaySettings,
  };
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
  it("validates wire LegalAction shapes with isWireLegalAction and formats actions via describeDebugLegalAction", () => {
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
      variant: "PlayCardBasic",
      label: "Play March (basic)",
      rawData: { hand_index: 0, card_id: CARD_MARCH },
    });

    // Malformed wire-shaped payload (e.g. Move without target) falls back safely to JSON
    expect(describeDebugLegalAction({ Move: {} } as unknown as LegalAction)).toEqual({
      variant: "Move",
      label: '{"Move":{}}',
    });
  });

  it("handles capActionLogEntries non-positive bounds and deriveSeedFromEvents edge cases", () => {
    const sample: ActionLogEntry[] = [
      { id: 1, timestamp: new Date(0), type: ACTION_LOG_TYPE_ACTION, data: "EndTurn" },
    ];
    expect(capActionLogEntries(sample, 0)).toEqual([]);
    expect(capActionLogEntries(sample, -5)).toEqual([]);

    expect(
      deriveSeedFromEvents(
        [{ type: RUST_EVENT_GAME_STARTED, seed: Number.NaN, hero: HERO_ARYTHEA }],
        false
      )
    ).toBeNull();
    expect(
      deriveSeedFromEvents(
        [{ type: RUST_EVENT_GAME_STARTED, seed: Number.POSITIVE_INFINITY, hero: HERO_ARYTHEA }],
        false
      )
    ).toBeNull();
    expect(
      deriveSeedFromEvents([{ type: RUST_EVENT_GAME_STARTED, seed: 0, hero: HERO_ARYTHEA }], false)
    ).toBe(0);
    expect(
      deriveSeedFromEvents([{ type: RUST_EVENT_GAME_STARTED, seed: 0, hero: HERO_ARYTHEA }], true)
    ).toBeNull();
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
            effectiveArmor: 3,
            fame: 2,
            abilities: [],
            resistances: [],
            attacks: null,
            isBlocked: false,
            isDefeated: false,
            isVolkare: false,
            isFactionLeader: false,
          },
        ],
        woundsThisCombat: 1,
        fameGained: 0,
        isAtFortifiedSite: false,
        isWallFortified: false,
        declaredAttackTargets: null,
        declaredAttackType: null,
        declaredAttackArmorNeeded: null,
        isCombatWon: false,
        isGhostlyAttack: false,
        unitsAllowed: true,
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
      expect(harness.dom.query('[data-testid="debug-day-night-sequence"]')?.textContent).toBe(
        "Standard (Day / Night)"
      );
      harness.sockets[0]!.deliver({
        type: "state_update",
        state: {
          ...wireState,
          dayNightSequence: {
            mode: DAY_NIGHT_MODE_CUSTOM,
            pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
          },
        },
        legal_actions: actions,
        epoch: 4,
        events: [],
      });
      expect(harness.dom.query('[data-testid="debug-day-night-sequence"]')?.textContent).toBe(
        "Custom (Day, Day, Night)"
      );
      expect(
        harness.dom.queryAll("dt").find((el) => el.textContent === "Darkness Fallen")
      ).toBeUndefined();
      harness.sockets[0]!.deliver({
        type: "state_update",
        state: {
          ...wireState,
          dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
        },
        legal_actions: actions,
        epoch: 5,
        events: [],
      });
      expect(harness.dom.query('[data-testid="debug-day-night-sequence"]')?.textContent).toBe(
        "Darkness is Coming"
      );
      expect(
        harness.dom.queryAll("dt").find((el) => el.textContent === "Darkness Fallen")?.nextElementSibling
          ?.textContent
      ).toBe("No");
      harness.sockets[0]!.deliver({
        type: "state_update",
        state: {
          ...wireState,
          dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
          darknessFallen: true,
        },
        legal_actions: actions,
        epoch: 6,
        events: [],
      });
      expect(
        harness.dom.queryAll("dt").find((el) => el.textContent === "Darkness Fallen")?.nextElementSibling
          ?.textContent
      ).toBe("Yes");
      harness.sockets[0]!.deliver({
        type: "state_update",
        state: wireState,
        legal_actions: actions,
        epoch: 3,
        events: [],
      });
      expect(harness.dom.query('[data-testid="debug-current-player"]')?.textContent).toBe(
        "player_0"
      );
      expect(harness.dom.query('[data-testid="debug-seed"]')?.textContent).toBe("424242");
      expect(harness.dom.query('[data-testid="debug-scenario"]')?.textContent).toBe(
        SCENARIO_SOLO_CONQUEST
      );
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

      // Filter legal actions via trimmed rawData JSON match (not present in human label) and label match
      harness.dom.setInputValue('input[aria-label="Filter legal actions"]', '  "hand_index":0  ');
      const rawFilteredText =
        harness.dom.query('[data-testid="debug-legal-actions"]')?.textContent ?? "";
      expect(rawFilteredText).toContain("Play March (basic)");
      expect(rawFilteredText).not.toContain("Move to (1,0)");
      expect(rawFilteredText).not.toContain("End Turn");
      expect(harness.dom.container.textContent).toContain("Legal Actions (1 / 3)");

      harness.dom.setInputValue('input[aria-label="Filter legal actions"]', "march");
      const filteredText =
        harness.dom.query('[data-testid="debug-legal-actions"]')?.textContent ?? "";
      expect(filteredText).toContain("Play March (basic)");
      expect(filteredText).not.toContain("Move to (1,0)");
      expect(harness.dom.container.textContent).toContain("Legal Actions (1 / 3)");

      harness.dom.setInputValue('input[aria-label="Filter legal actions"]', "");
      expect(harness.dom.container.textContent).toContain("Legal Actions (3)");

      // Log to Console emits DebugReportV1, state, legalActions, and epoch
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
      const reportLog = loggedArgs.find((args) => args[0] === "=== DEBUG REPORT ===");
      expect(reportLog).toBeDefined();
      expect(reportLog?.[1]).toMatchObject({
        schemaVersion: DEBUG_REPORT_SCHEMA_VERSION,
        mode: SESSION_MODE_LOCAL,
        connectionStatus: "connected",
        scenarioId: SCENARIO_SOLO_CONQUEST,
        launchMode: GAME_LAUNCH_MODE_SOLO,
        epoch: 3,
        myPlayerId: "player_0",
        viewerPlayerId: "player_0",
        seed: 424242,
      });
      expect(loggedArgs.some((args) => args[0] === "=== EPOCH ===" && args[1] === 3)).toBe(true);
      expect(loggedArgs.some((args) => args[0] === "=== LEGAL ACTIONS ===")).toBe(true);
      expect(loggedArgs.some((args) => args[0] === "=== RUST CLIENT STATE ===")).toBe(true);
    } finally {
      harness.dispose();
    }
  });

  it("falls back to configured local seed when events omit gameStarted, while keeping online seed redacted", async () => {
    const localSeedHarness = mountDebugPanelWithGameProvider({
      gameConfig: SOLO_CONFIG,
      seed: 5555,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "state_update",
            state: createWireState(),
            legal_actions: ["EndTurn"],
            epoch: 1,
            events: [],
          });
        }
      },
    });

    try {
      localSeedHarness.sockets[0]!.open();
      localSeedHarness.dom.clickText("button", "Debug");
      expect(localSeedHarness.dom.query('[data-testid="debug-seed"]')?.textContent).toBe("5555");

      let copiedJson = "";
      setClipboardMock(localSeedHarness.dom.happyWindow, {
        writeText: async (text: string) => {
          copiedJson = text;
        },
      });
      await clickAsyncButton(localSeedHarness.dom, "Copy Bug Report");
      const parsed = JSON.parse(copiedJson) as DebugReportV1;
      expect(parsed.mode).toBe(SESSION_MODE_LOCAL);
      expect(parsed.seed).toBe(5555);
    } finally {
      localSeedHarness.dispose();
    }

    // Even if a seed prop is provided, an online session with redacted seed: 0 keeps seed null.
    const lobby: LobbyState = {
      gameId: "ROOM55",
      scenarioId: SCENARIO_SOLO_CONQUEST,
      playerCount: 1,
      status: LOBBY_STATUS_STARTED,
      slots: [{ playerId: "player_0", heroId: HERO_ARYTHEA, ready: true }],
    };
    const onlineRedactedHarness = mountDebugPanelWithGameProvider({
      seed: 5555,
      onlineSession: {
        gameId: "ROOM55",
        playerId: "player_0",
        sessionToken: "secret-token-5555",
        initialLobby: lobby,
      },
    });

    try {
      onlineRedactedHarness.sockets[0]!.open();
      onlineRedactedHarness.sockets[0]!.deliver({
        type: "state_update",
        state: createWireState(),
        legal_actions: ["EndTurn"],
        epoch: 1,
        events: [{ type: RUST_EVENT_GAME_STARTED, seed: 0, hero: HERO_ARYTHEA }],
      });
      onlineRedactedHarness.dom.clickText("button", "Debug");
      expect(onlineRedactedHarness.dom.query('[data-testid="debug-seed"]')?.textContent).toBe(
        "Redacted (online)"
      );
      expect(onlineRedactedHarness.getCtx()?.seed).toBeNull();
    } finally {
      onlineRedactedHarness.dispose();
    }

    // Non-zero online seed in initial gameStarted event is surfaced normally.
    const onlineSeedHarness = mountDebugPanelWithGameProvider({
      onlineSession: {
        gameId: "ROOM56",
        playerId: "player_0",
        sessionToken: "secret-token-6789",
        initialLobby: { ...lobby, gameId: "ROOM56" },
      },
    });
    try {
      onlineSeedHarness.sockets[0]!.open();
      onlineSeedHarness.sockets[0]!.deliver({
        type: "state_update",
        state: createWireState(),
        legal_actions: ["EndTurn"],
        epoch: 1,
        events: [{ type: RUST_EVENT_GAME_STARTED, seed: 6789, hero: HERO_ARYTHEA }],
      });
      onlineSeedHarness.dom.clickText("button", "Debug");
      expect(onlineSeedHarness.dom.query('[data-testid="debug-seed"]')?.textContent).toBe("6789");
      expect(onlineSeedHarness.getCtx()?.seed).toBe(6789);
    } finally {
      onlineSeedHarness.dispose();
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
      expect(harness.dom.container.textContent).toContain("PlayCardBasic");

      // Expand and collapse log entries
      harness.dom.clickText("button", "Expand All");
      expect(harness.dom.container.textContent).toContain('"cardPlayed"');
      harness.dom.clickText("button", "Collapse All");
      expect(harness.dom.query(".event-log-entry__data")).toBeNull();

      // Disable logging: subsequent actions and server event batches must not be appended
      const loggingToggle = harness.dom.query(
        ".event-log-tab__toggle input[type='checkbox']"
      ) as HTMLInputElement | null;
      expect(loggingToggle?.checked).toBe(true);
      act(() => {
        loggingToggle?.click();
      });
      expect(harness.getCtx()?.isActionLogEnabled).toBe(false);
      act(() => {
        harness.dom.query('[data-testid="send-test-action"]')?.click();
      });
      expect(harness.getCtx()?.actionLog).toHaveLength(3);

      // Re-enable logging and push > 200 event updates to verify bounded FIFO cap at 200 entries
      act(() => {
        loggingToggle?.click();
      });
      expect(harness.getCtx()?.isActionLogEnabled).toBe(true);
      for (let i = 0; i < ACTION_LOG_MAX_ENTRIES + 5; i++) {
        epoch += 1;
        harness.sockets[0]!.deliver({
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

      // Fresh local game replacement while logging is disabled clears the stale log
      act(() => {
        loggingToggle?.click();
      });
      expect(harness.getCtx()?.isActionLogEnabled).toBe(false);
      harness.sockets[0]!.deliver({
        type: "local_session_created",
        sessionId: "sess_clear_test",
        sessionToken: "tok_clear_test",
      });
      harness.sockets[0]!.closeFromServer(WS_CLOSE_POLICY_VIOLATION, "closed for restart test");
      harness.dom.clickButton("restart-local-game-button");
      harness.sockets[1]!.open();
      expect(harness.getCtx()?.actionLog).toEqual([]);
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
      onlineHarness.sockets[0]!.deliver({
        type: "session_joined",
        gameId: "ROOM99",
        playerId: "player_0",
        sessionToken: "secret-token-xyz",
        lobby,
      });
      onlineHarness.sockets[0]!.deliver({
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
      const copySuccessFeedback = onlineHarness.dom.query('[data-testid="bug-report-feedback"]');
      expect(copySuccessFeedback?.getAttribute("role")).toBe("status");
      expect(copySuccessFeedback?.textContent).toBe("Copied bug report JSON to clipboard.");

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
        expect(parsed.connectionStatus).toBe("connected");
        expect(parsed.scenarioId).toBe(SCENARIO_FULL_CONQUEST_2P);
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

  it("inspects v2 recorded legal actions from ReplayContext while keeping GameContext.legalActions empty and tracks frame-bounded replay events across scrubbing and 200-entry cap", async () => {
    const replayState = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ id: "player_0", hand: [CARD_MARCH] })],
    });
    const frame0Action: LegalAction = { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } };
    const artifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 9001, outcome: "ended", steps: 3 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: replayState,
            // Intentionally distinct from run.seed (9001) to prove run.seed takes precedence.
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 1234, hero: HERO_ARYTHEA }],
            legal_actions: [frame0Action, "EndTurn"],
            chosen_action_index: 0,
            chosen_action: frame0Action,
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: replayState,
            events: [],
            legal_actions: ["EndTurn"],
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: replayState,
            events: [
              {
                type: "cardPlayed",
                player_id: "player_0",
                card_id: CARD_MARCH,
                mode: "basic",
              },
            ],
            legal_actions: ["EndTurn"],
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: replayState,
            events: [{ type: "turnEnded", player_id: "player_0" }],
            legal_actions: [],
          },
        },
      ],
    };

    const ctxRef: { current: GameContextValue | null } = { current: null };
    const replayRef: { current: ReturnType<typeof useReplay> } = { current: null };
    function ReplayNavHarness() {
      ctxRef.current = useContext(GameContext);
      const replay = useReplay();
      replayRef.current = replay;
      return (
        <>
          <button
            type="button"
            data-testid="replay-next"
            onClick={() => replay?.stepForward()}
          >
            Next Frame
          </button>
          <button
            type="button"
            data-testid="replay-prev"
            onClick={() => replay?.stepBack()}
          >
            Prev Frame
          </button>
          <button
            type="button"
            data-testid="replay-jump-end"
            onClick={() => replay?.goToFrame((replay?.totalFrames ?? 1) - 1)}
          >
            Jump End
          </button>
          <DebugPanel />
        </>
      );
    }

    const dom = mountInDom(
      <ReplayProvider artifact={artifact} playerId="player_0" artifactName="mk-cli-sample.json">
        <DebugDisplayProvider>
          <ReplayNavHarness />
        </DebugDisplayProvider>
      </ReplayProvider>
    );

    try {
      dom.clickText("button", "Debug");

      expect(ctxRef.current?.legalActions).toEqual([]);
      expect(replayRef.current?.currentLegalActions).toEqual([frame0Action, "EndTurn"]);
      expect(replayRef.current?.currentChosenAction).toEqual(frame0Action);
      expect(replayRef.current?.currentChosenActionIndex).toBe(0);

      expect(dom.query('[data-testid="debug-seed"]')?.textContent).toBe("9001");
      const actionsText = dom.query('[data-testid="debug-legal-actions"]')?.textContent ?? "";
      expect(actionsText).toContain("Play March (basic)");
      expect(actionsText).toContain("End Turn");
      expect(actionsText).not.toContain("Display-only (replay)");

      // Exported replay report includes replay metadata, mode="replay", and inspected candidates
      let copiedJson = "";
      setClipboardMock(dom.happyWindow, {
        writeText: async (text: string) => {
          copiedJson = text;
        },
      });
      await clickAsyncButton(dom, "Copy Bug Report");
      const report = JSON.parse(copiedJson) as DebugReportV1;
      expect(report.mode).toBe(SESSION_MODE_REPLAY);
      expect(report.connectionStatus).toBeNull();
      expect(report.seed).toBe(9001);
      expect(report.legalActions).toEqual([frame0Action, "EndTurn"]);
      expect(report.replay).toEqual({
        frameIndex: 0,
        totalFrames: 4,
        outcome: "ended",
        steps: 3,
        artifactName: "mk-cli-sample.json",
      });

      // Frame 0: Event Log shows only frame 0's batch; future frames stay out of the log
      dom.clickText("button", "Event Log");
      expect(dom.query('[data-testid="event-log-stats"]')?.textContent).toContain(
        "1 entries (0 actions, 1 event batches)"
      );
      expect(dom.query('[data-testid="event-log-stats"]')?.textContent).toContain(
        "Read-only replay"
      );
      const clearBtn = dom.queryAll("button").find((b) => b.textContent?.trim() === "Clear") as
        | HTMLButtonElement
        | undefined;
      expect(clearBtn?.disabled).toBe(true);
      dom.clickText("button", "Expand All");
      expect(dom.container.textContent).toContain("gameStarted");
      expect(dom.container.textContent).not.toContain("cardPlayed");
      expect(dom.container.textContent).not.toContain("turnEnded");

      // Step to Frame 1 (empty events: []): must skip empty-events frames
      dom.clickButton("replay-next");
      expect(dom.query('[data-testid="event-log-stats"]')?.textContent).toContain(
        "1 entries (0 actions, 1 event batches)"
      );
      expect(ctxRef.current?.actionLog).toHaveLength(1);

      // Step to Frame 2 (cardPlayed): frame 0 + frame 2 batches appear in order; frame 3 absent
      dom.clickButton("replay-next");
      expect(dom.query('[data-testid="event-log-stats"]')?.textContent).toContain(
        "2 entries (0 actions, 2 event batches)"
      );
      expect(ctxRef.current?.actionLog.map((e) => e.id)).toEqual([1, 3]);
      dom.clickText("button", "Expand All");
      expect(dom.container.textContent).toContain("cardPlayed");
      expect(dom.container.textContent).not.toContain("turnEnded");

      // Step back to Frame 1: frame 2 batch leaves the log
      dom.clickButton("replay-prev");
      expect(dom.query('[data-testid="event-log-stats"]')?.textContent).toContain(
        "1 entries (0 actions, 1 event batches)"
      );
      expect(ctxRef.current?.actionLog.map((e) => e.id)).toEqual([1]);
    } finally {
      dom.unmount();
    }

    // Replay >200 frames cap & missing run.seed fallback to gameStarted event
    const totalManyFrames = ACTION_LOG_MAX_ENTRIES + 5;
    const largeArtifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: {
        seed: undefined as unknown as number,
        outcome: "ended",
        steps: totalManyFrames,
      },
      messageLog: Array.from({ length: totalManyFrames }, (_, i) => ({
        player_id: "player_0",
        message_type: "state_update",
        payload: {
          state: replayState,
          events:
            i === 0
              ? [{ type: RUST_EVENT_GAME_STARTED, seed: 8888, hero: HERO_ARYTHEA }]
              : [{ type: "actionTaken", player_id: "player_0", action_type: `frame_${i}` }],
          legal_actions: [],
        },
      })),
    };

    const largeDom = mountInDom(
      <ReplayProvider artifact={largeArtifact} playerId="player_0">
        <DebugDisplayProvider>
          <ReplayNavHarness />
        </DebugDisplayProvider>
      </ReplayProvider>
    );

    try {
      largeDom.clickText("button", "Debug");
      expect(largeDom.query('[data-testid="debug-seed"]')?.textContent).toBe("8888");
      largeDom.clickButton("replay-jump-end");
      expect(ctxRef.current?.actionLog).toHaveLength(ACTION_LOG_MAX_ENTRIES);
      expect(ctxRef.current?.actionLog[0]?.id).toBe(6);
      expect(ctxRef.current?.actionLog[ACTION_LOG_MAX_ENTRIES - 1]?.id).toBe(totalManyFrames);
    } finally {
      largeDom.unmount();
    }
  });

  it("supports execCommand fallback and shows inline feedback on clipboard success and failure", async () => {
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

      // Case 0: writeText rejects, execCommand("copy") fallback copies selected textarea value & removes element
      setClipboardMock(harness.dom.happyWindow, {
        writeText: async () => Promise.reject(new Error("Clipboard permission denied")),
      });
      let copiedTextareaValue = "";
      let selectedAll = false;
      let fallbackCommand = "";
      Object.defineProperty(harness.dom.happyWindow.document, "execCommand", {
        configurable: true,
        value: (cmd: string) => {
          fallbackCommand = cmd;
          const active = harness.dom.happyWindow.document.activeElement as unknown as
            | HTMLTextAreaElement
            | null;
          copiedTextareaValue = active?.value ?? "";
          selectedAll =
            active !== null &&
            active.tagName === "TEXTAREA" &&
            active.selectionStart === 0 &&
            active.selectionEnd === copiedTextareaValue.length;
          return true;
        },
      });
      const okFallback = await writeToClipboard("fallback-payload");
      expect(okFallback).toEqual({ ok: true });
      expect(fallbackCommand).toBe("copy");
      expect(copiedTextareaValue).toBe("fallback-payload");
      expect(selectedAll).toBe(true);
      expect(harness.dom.happyWindow.document.querySelector("textarea")).toBeNull();

      // Disable execCommand for failure-path verification
      Object.defineProperty(harness.dom.happyWindow.document, "execCommand", {
        configurable: true,
        value: undefined,
      });

      // Case 1: navigator.clipboard.writeText rejects and no fallback succeeds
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

      // Case 3: EventLogTab Copy Log rejection and success feedback
      setClipboardMock(harness.dom.happyWindow, {
        writeText: async () => Promise.reject(new Error("Log copy denied")),
      });
      harness.dom.clickText("button", "Event Log");
      await clickAsyncButton(harness.dom, "Copy Log");

      const logFeedback = harness.dom.query('[data-testid="event-log-copy-feedback"]');
      expect(logFeedback?.getAttribute("role")).toBe("alert");
      expect(logFeedback?.textContent).toContain("Log copy denied");
      expect(logFeedback?.textContent).toContain("Download JSON");

      let copiedLogText = "";
      setClipboardMock(harness.dom.happyWindow, {
        writeText: async (text: string) => {
          copiedLogText = text;
        },
      });
      await clickAsyncButton(harness.dom, "Copy Log");

      const logSuccessFeedback = harness.dom.query('[data-testid="event-log-copy-feedback"]');
      expect(logSuccessFeedback?.getAttribute("role")).toBe("status");
      expect(logSuccessFeedback?.textContent).toBe("Copied event log to clipboard.");
      expect(copiedLogText).toContain("gameStarted");
    } finally {
      harness.dispose();
    }
  });

  it("preserves DisplayTab toggles, AudioTab rendering, and full Arrow/Home/End keyboard tab navigation", () => {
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

      // Drive keyboard navigation from actual DOM focus
      const sendKeyFromFocusedTab = (key: string) => {
        const active = harness.dom.happyWindow.document.activeElement;
        expect(active).not.toBeNull();
        act(() => {
          active?.dispatchEvent(
            new harness.dom.happyWindow.KeyboardEvent("keydown", {
              key,
              bubbles: true,
            })
          );
        });
      };

      const audioTab = harness.dom.query("#debug-tab-audio") as HTMLButtonElement | null;
      expect(audioTab?.getAttribute("tabindex")).toBe("0");
      expect(harness.dom.query("#debug-tab-display")?.getAttribute("tabindex")).toBe("-1");
      act(() => {
        audioTab?.focus();
      });
      expect(harness.dom.happyWindow.document.activeElement?.id).toBe("debug-tab-audio");

      // Audio -> ArrowRight -> Display
      sendKeyFromFocusedTab("ArrowRight");
      expect(harness.dom.happyWindow.document.activeElement?.id).toBe("debug-tab-display");
      expect(harness.dom.query("#debug-tab-display")?.getAttribute("aria-selected")).toBe("true");
      expect(harness.dom.query("#debug-tab-display")?.getAttribute("tabindex")).toBe("0");
      expect(harness.dom.query("#debug-tab-audio")?.getAttribute("tabindex")).toBe("-1");

      // Home -> Client State
      sendKeyFromFocusedTab("Home");
      expect(harness.dom.happyWindow.document.activeElement?.id).toBe("debug-tab-client-state");
      expect(harness.dom.query("#debug-tab-client-state")?.getAttribute("aria-selected")).toBe(
        "true"
      );
      expect(harness.dom.query("#debug-tab-client-state")?.getAttribute("tabindex")).toBe("0");

      // Client State -> ArrowLeft wraps to the last visible tab (Playtest in DEV local, Event Log otherwise)
      const lastTabId = import.meta.env.DEV ? "debug-tab-playtest" : "debug-tab-eventlog";
      sendKeyFromFocusedTab("ArrowLeft");
      expect(harness.dom.happyWindow.document.activeElement?.id).toBe(lastTabId);
      expect(harness.dom.query(`#${lastTabId}`)?.getAttribute("aria-selected")).toBe("true");
      expect(harness.dom.query(`#${lastTabId}`)?.getAttribute("tabindex")).toBe("0");

      // Last tab -> ArrowRight wraps to Client State
      sendKeyFromFocusedTab("ArrowRight");
      expect(harness.dom.happyWindow.document.activeElement?.id).toBe("debug-tab-client-state");
      expect(harness.dom.query("#debug-tab-client-state")?.getAttribute("aria-selected")).toBe(
        "true"
      );

      // End -> last visible tab
      sendKeyFromFocusedTab("End");
      expect(harness.dom.happyWindow.document.activeElement?.id).toBe(lastTabId);
      expect(harness.dom.query(`#${lastTabId}`)?.getAttribute("aria-selected")).toBe("true");
    } finally {
      harness.dispose();
    }
  });

  it("gates Playtest tab to dev local sessions and handles launches, inline errors, and stale-state resets", () => {
    // 0. Unconditionally verify prod-disabled branch (devEnabled=false) on both Bun 1.3 and Bun 1.5+.
    const prodLocalHarness = mountDebugPanelWithGameProvider({
      gameConfig: SOLO_CONFIG,
      devEnabled: false,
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
      prodLocalHarness.sockets[0]!.open();
      prodLocalHarness.dom.clickText("button", "Debug");
      expect(prodLocalHarness.dom.query("#debug-tab-playtest")).toBeNull();
      expect(prodLocalHarness.getCtx()?.launchDevFixture).toBeUndefined();
    } finally {
      prodLocalHarness.dispose();
    }

    // 1. Hidden in online mode even when devEnabled=true.
    const onlineHarness = mountDebugPanelWithGameProvider({
      devEnabled: true,
      onlineSession: {
        gameId: "ROOM_PT",
        playerId: "player_0",
        sessionToken: "tok-pt",
        initialLobby: {
          gameId: "ROOM_PT",
          scenarioId: SCENARIO_SOLO_CONQUEST,
          playerCount: 1,
          status: LOBBY_STATUS_STARTED,
          slots: [{ playerId: "player_0", heroId: HERO_ARYTHEA, ready: true }],
        },
      },
    });
    try {
      onlineHarness.sockets[0]!.open();
      onlineHarness.sockets[0]!.deliver({
        type: "state_update",
        state: createWireState(),
        legal_actions: ["EndTurn"],
        epoch: 0,
        events: [],
      });
      onlineHarness.dom.clickText("button", "Debug");
      expect(onlineHarness.dom.query("#debug-tab-playtest")).toBeNull();
      expect(onlineHarness.getCtx()?.launchDevFixture).toBeUndefined();
    } finally {
      onlineHarness.dispose();
    }

    // 2. Hidden in replay mode even when devEnabled=true.
    const artifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 42, outcome: "win", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: createMinimalState(), legal_actions: ["EndTurn"] },
        },
      ],
    };
    const replayDom = mountInDom(
      <ReplayProvider artifact={artifact} playerId="player_0">
        <DebugDisplayProvider>
          <DebugPanel devEnabled />
        </DebugDisplayProvider>
      </ReplayProvider>
    );
    try {
      replayDom.clickText("button", "Debug");
      expect(replayDom.query("#debug-tab-playtest")).toBeNull();
    } finally {
      replayDom.unmount();
    }

    // 3. Hotseat local session with devEnabled=true: launches, inline error rollback
    //    (no Session Lost overlay), and mid-turn / pending-hotseat stale-state reset on fixture switch.
    let deferFixtureResponse = false;
    let throwOnFixtureSend = false;
    const sentFixtures: Array<Extract<ClientMessage, { type: "dev_launch_fixture" }>> = [];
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
        createWirePlayer({ id: "player_1", hero: HERO_TOVAK }),
      ],
    });

    const harness = mountDebugPanelWithGameProvider({
      gameConfig: HOTSEAT_CONFIG,
      seed: 100,
      devEnabled: true,
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "sess_initial",
            sessionToken: "tok_initial",
          });
          ctx.deliver({
            type: "state_update",
            state: p0State,
            legal_actions: [{ PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } }, "EndTurn"],
            epoch: 2,
            events: [{ type: RUST_EVENT_GAME_STARTED, seed: 100, hero: HERO_ARYTHEA }],
          });
        } else if (msg.type === "action") {
          // Trigger pendingHotseatUpdate before fixture switch.
          ctx.deliver({
            type: "state_update",
            state: p1State,
            legal_actions: ["EndTurn"],
            epoch: 3,
            events: [{ type: "actionTaken", player_id: "player_1", action_type: "handoff" }],
          });
        } else if (msg.type === "dev_launch_fixture") {
          if (throwOnFixtureSend) {
            throw new Error("socket send boom");
          }
          sentFixtures.push(msg);
          if (deferFixtureResponse) {
            return;
          }
          if (msg.scenario?.includes("bogus_1")) {
            ctx.deliver({
              type: "error",
              message: "Unknown enemy 'bogus'.",
              errorCode: ERR_INVALID_PAYLOAD,
            });
          } else if (msg.seed === 999) {
            ctx.deliver({
              type: "error",
              message: "Dev fixtures are unavailable.",
              errorCode: ERR_DEBUG_UNAVAILABLE,
            });
          } else {
            ctx.deliver({
              type: "local_session_created",
              sessionId: "sess_fixture",
              sessionToken: "tok_fixture",
            });
            ctx.deliver({
              type: "state_update",
              state: createWireState({
                currentPlayerId: "player_0",
                viewerPlayerId: "player_0",
                players: [createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA })],
              }),
              legal_actions: ["EndTurn"],
              epoch: 0,
              events: [
                {
                  type: RUST_EVENT_GAME_STARTED,
                  seed: msg.seed ?? 555,
                  hero: HERO_ARYTHEA,
                },
              ],
            });
          }
        }
      },
    });

    try {
      harness.sockets[0]!.open();
      harness.dom.clickText("button", "Debug");
      expect(harness.dom.query("#debug-tab-playtest")).not.toBeNull();
      harness.dom.clickText("button", "Playtest");

      // Create actionLog entries and pending hotseat handoff.
      act(() => {
        harness.dom.query('[data-testid="send-test-action"]')?.click();
      });
      expect(harness.getCtx()?.actionLog.length).toBeGreaterThan(0);
      expect(harness.dom.query(".hotseat-pass")).not.toBeNull();

      // In-game ERR_INVALID_PAYLOAD shows inline banner without Session Lost overlay.
      harness.dom.setInputValue('[data-testid="playtest-combat-enemies"]', "bogus_1");
      harness.dom.clickButton("playtest-launch-combat-btn");
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Unknown enemy 'bogus'."
      );
      expect(harness.getCtx()?.state).not.toBeNull();
      expect(harness.getCtx()?.epoch).toBe(2);

      // New local validation error overrides stale server error, and repeated server error replaces it again.
      harness.dom.setInputValue('[data-testid="playtest-seed-input"]', "");
      harness.dom.clickButton("playtest-restart-seed-btn");
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Enter a seed to restart with."
      );
      harness.dom.clickButton("playtest-launch-combat-btn");
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Unknown enemy 'bogus'."
      );

      // In-flight fixture launch blocks overlapping actions and fixture dispatches until rejected.
      deferFixtureResponse = true;
      harness.dom.setInputValue('[data-testid="playtest-combat-enemies"]', "diggers_1");
      harness.dom.clickButton("playtest-launch-combat-btn");
      expect(harness.getCtx()?.sendAction("EndTurn")).toBe(false);
      let secondDispatchAllowed = true;
      act(() => {
        secondDispatchAllowed = harness.getCtx()?.launchDevFixture?.({ seed: 111 }) ?? true;
      });
      expect(secondDispatchAllowed).toBe(false);
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Wait for the current action or fixture launch to finish."
      );
      deferFixtureResponse = false;
      harness.sockets[0]!.deliver({
        type: "error",
        message: "Rejected in-flight fixture.",
        errorCode: ERR_INVALID_PAYLOAD,
      });
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Rejected in-flight fixture."
      );

      // In-game ERR_DEBUG_UNAVAILABLE also preserves the live session.
      harness.dom.setInputValue('[data-testid="playtest-seed-input"]', "999");
      harness.dom.clickButton("playtest-restart-seed-btn");
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Dev fixtures are unavailable."
      );
      expect(harness.getCtx()?.epoch).toBe(2);

      // Valid CombatDrill clears actionLog, pendingHotseatUpdate, and updates displayed seed/epoch.
      harness.dom.setInputValue('[data-testid="playtest-seed-input"]', "321");
      harness.dom.setInputValue('[data-testid="playtest-combat-enemies"]', "diggers_1");
      harness.dom.clickButton("playtest-launch-combat-btn");
      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.dom.query('[data-testid="playtest-active-seed"]')?.textContent).toBe("321");
      expect(harness.dom.query('[data-testid="playtest-active-epoch"]')?.textContent).toBe("0");
      expect(harness.getCtx()?.actionLog).toHaveLength(1);
      expect(harness.getCtx()?.actionLog[0]?.data).toEqual([
        { type: RUST_EVENT_GAME_STARTED, seed: 321, hero: HERO_ARYTHEA },
      ]);
      expect(sentFixtures[sentFixtures.length - 1]).toMatchObject({
        type: "dev_launch_fixture",
        hero: HERO_ARYTHEA,
        seed: 321,
      });

      // Exploration preset launch & custom exploration launch.
      harness.dom.clickButton("playtest-launch-preset-btn");
      expect(sentFixtures[sentFixtures.length - 1]).toMatchObject({
        type: "dev_launch_fixture",
        scenario: "exploration",
        seed: 321,
      });
      harness.dom.setInputValue('[data-testid="playtest-exploration-countryside"]', "3");
      harness.dom.setInputValue('[data-testid="playtest-exploration-core"]', "1");
      harness.dom.setInputValue('[data-testid="playtest-exploration-move"]', "12");
      harness.dom.clickButton("playtest-launch-exploration-btn");
      expect(JSON.parse(sentFixtures[sentFixtures.length - 1]?.scenario ?? "{}")).toEqual({
        type: "ExplorationDrill",
        countryside_count: 3,
        core_tile_count: 1,
        starting_move_points: 12,
      });

      // Throwing ws.send during launchDevFixture clears in-flight guard and keeps sendAction usable (F2).
      throwOnFixtureSend = true;
      harness.dom.setInputValue('[data-testid="playtest-seed-input"]', "456");
      harness.dom.clickButton("playtest-restart-seed-btn");
      expect(harness.dom.query('[data-testid="session-lost-overlay"]')).toBeNull();
      expect(harness.dom.query('[data-testid="playtest-feedback"]')?.textContent).toBe(
        "Not connected to an active local game session."
      );
      throwOnFixtureSend = false;
      expect(harness.getCtx()?.sendAction("EndTurn")).toBe(true);
    } finally {
      harness.dispose();
    }
  });
});
