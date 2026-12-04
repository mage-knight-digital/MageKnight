import { ROUND_PHASE_TACTICS_SELECTION, TACTIC_RETHINK } from "@mage-knight/shared";
import { expect, mock, test } from "bun:test";
import {
  RustGameConnection,
  SESSION_MODE_ONLINE,
  type RustGameConnectionOptions,
  type SessionMode,
} from "../RustGameConnection";
import { LOBBY_STATUS_LOBBY } from "../onlineRoomApi";
import { SERVER_MSG_SESSION_JOINED, SERVER_MSG_STATE_UPDATE } from "../types";

const STALE_EPOCH = "stale_epoch";
const SUBSET_CONFIRM = "SubsetConfirm";

function openConnection(sessionMode?: SessionMode) {
  const originalWebSocket = globalThis.WebSocket;
  const sent = mock((_frame: string) => {});
  let receive: ((data: unknown) => void) | undefined;

  class TestSocket {
    static readonly OPEN = 1;
    readonly readyState = TestSocket.OPEN;
    onmessage: ((event: { data: unknown }) => void) | null = null;
    send = sent;
    close = () => {};

    constructor() {
      receive = (data) => this.onmessage?.({ data });
    }
  }

  globalThis.WebSocket = TestSocket as unknown as typeof WebSocket;
  const options = {
    serverUrl: "ws://localhost/ws",
    sessionMode,
    onGameUpdate: mock<RustGameConnectionOptions["onGameUpdate"]>(),
    onError: mock((_message: string, _code?: string) => {}),
    onStatusChange: mock(() => {}),
    onLocalSessionCreated: mock(() => {}),
    onSessionJoined: mock(() => {}),
    onLobbyUpdate: mock(() => {}),
    onGameStarted: mock(() => {}),
  };
  const connection = new RustGameConnection(options);
  try {
    connection.connect();
  } finally {
    globalThis.WebSocket = originalWebSocket;
  }
  return {
    connection,
    options,
    sent,
    deliver: (data: unknown) => receive?.(data),
  };
}

test("invalid Rust WebSocket frames are reported before callbacks", () => {
  const { connection, options, deliver } = openConnection();
  try {
    const invalidFrames = [
      "{",
      new Uint8Array(),
      "null",
      JSON.stringify({ type: SERVER_MSG_STATE_UPDATE, state: [], legal_actions: [], epoch: 0, events: [] }),
      JSON.stringify({ type: SERVER_MSG_SESSION_JOINED, gameId: "FIXTURE", lobby: null }),
      JSON.stringify({ type: "unsupported_message" }),
    ];
    invalidFrames.forEach(deliver);
    expect(options.onError).toHaveBeenCalledTimes(invalidFrames.length);
    expect(options.onGameUpdate).not.toHaveBeenCalled();
    expect(options.onSessionJoined).not.toHaveBeenCalled();
  } finally {
    connection.disconnect();
  }
});

const fixturePath = process.env["MK_WS_CONTRACT_FIXTURE"];

test.skipIf(fixturePath === undefined)("the client consumes live mk-server WebSocket frames", async () => {
  if (!fixturePath) throw new Error("MK_WS_CONTRACT_FIXTURE must point to the Rust fixture");
  const fixture: Record<string, unknown> = await Bun.file(fixturePath).json();
  const solo = openConnection();
  const online = openConnection(SESSION_MODE_ONLINE);

  try {
    solo.deliver(JSON.stringify(fixture["localSession"]));
    expect(solo.options.onLocalSessionCreated).toHaveBeenCalledTimes(1);
    expect(solo.connection.hasResumableLocalSession()).toBe(true);

    solo.deliver(JSON.stringify(fixture["initial"]));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(1);
    const [initial, initialActions, initialEpoch, initialEvents] = solo.options.onGameUpdate.mock.calls[0]!;
    expect(initial["roundPhase"]).toBe(ROUND_PHASE_TACTICS_SELECTION);
    expect(initialEvents).toContainEqual(expect.objectContaining({ type: "gameStarted" }));
    const selectRethink = initialActions.find((action) =>
      typeof action === "object" && "SelectTactic" in action && action.SelectTactic.tactic_id === TACTIC_RETHINK
    );
    if (!selectRethink) throw new Error("Expected the Rethink tactic in the initial snapshot");
    expect(solo.connection.sendAction(selectRethink, initialEpoch)).toBe(true);
    expect(JSON.parse(solo.sent.mock.calls[0]![0])).toEqual(fixture["action"]);

    solo.deliver(JSON.stringify(fixture["pending"]));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(2);
    const [pending, pendingActions, pendingEpoch] = solo.options.onGameUpdate.mock.calls[1]!;
    expect(pendingEpoch).toBe(initialEpoch + 1);
    expect(pending["players"]).toEqual([
      expect.objectContaining({ pending: expect.objectContaining({ kind: TACTIC_RETHINK }) }),
    ]);
    const confirm = pendingActions.find((action) => action === SUBSET_CONFIRM);
    if (!confirm) throw new Error("Expected a confirm action during Rethink");
    expect(solo.connection.sendAction(confirm, pendingEpoch)).toBe(true);
    expect(JSON.parse(solo.sent.mock.calls[1]![0])).toEqual(fixture["confirm"]);

    solo.deliver(JSON.stringify(fixture["staleError"]));
    expect(solo.options.onError).toHaveBeenLastCalledWith(expect.any(String), STALE_EPOCH);
    solo.deliver(JSON.stringify(fixture["resolved"]));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(3);
    const [resolved, , resolvedEpoch] = solo.options.onGameUpdate.mock.calls[2]!;
    expect(resolved["players"]).toEqual([expect.objectContaining({ pending: null })]);
    expect(resolvedEpoch).toBe(pendingEpoch + 1);

    solo.deliver(JSON.stringify(fixture["pong"]));
    expect(solo.options.onError).toHaveBeenCalledTimes(1);
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(3);
    solo.deliver(JSON.stringify(fixture["plainError"]));
    expect(solo.options.onError).toHaveBeenLastCalledWith(expect.any(String), undefined);

    online.deliver(JSON.stringify(fixture["joined"]));
    online.deliver(JSON.stringify(fixture["lobbyUpdate"]));
    const lobby = expect.objectContaining({ status: LOBBY_STATUS_LOBBY, playerCount: 2 });
    expect(online.options.onSessionJoined).toHaveBeenCalledWith(
      "FIXTURE", "player_0", "fixture-token", lobby
    );
    expect(online.options.onLobbyUpdate).toHaveBeenCalledTimes(1);
    expect(online.options.onLobbyUpdate).toHaveBeenCalledWith(lobby);
    expect(online.options.onError).not.toHaveBeenCalled();

    const validUpdate = {
      type: SERVER_MSG_STATE_UPDATE,
      state: initial,
      legal_actions: initialActions,
      epoch: initialEpoch,
      events: initialEvents,
    };
    const invalidUpdates = [
      { ...validUpdate, epoch: -1 },
      { ...validUpdate, epoch: Number.MAX_SAFE_INTEGER + 1 },
      { ...validUpdate, legal_actions: [{ SelectTactic: null }] },
      { ...validUpdate, events: [null] },
      { ...validUpdate, state: { ...initial, players: [null] } },
    ];
    invalidUpdates.forEach((update) => solo.deliver(JSON.stringify(update)));
    expect(solo.options.onError).toHaveBeenCalledTimes(2 + invalidUpdates.length);
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(3);

    // Rust uses an empty current player ID when there is no current selector.
    solo.deliver(JSON.stringify({
      ...validUpdate,
      state: { ...initial, currentPlayerId: "" },
    }));
    expect(solo.options.onGameUpdate).toHaveBeenCalledTimes(4);
  } finally {
    solo.connection.disconnect();
    online.connection.disconnect();
  }
});
