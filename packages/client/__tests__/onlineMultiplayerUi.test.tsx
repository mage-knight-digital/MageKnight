import { describe, expect, it } from "bun:test";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
import {
  DAY_NIGHT_MODE_ALL_NIGHT,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_STANDARD,
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
  SCENARIO_FULL_CONQUEST_2P,
  SCENARIO_FULL_CONQUEST_3P,
  SCENARIO_FULL_COOPERATION_2P,
  SCENARIO_LOST_RELIC_COMPETITIVE_2P,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
  VARIANT_LABEL_GHOSTLY_ATTACKS,
} from "@mage-knight/shared";
import {
  installHappyDomGlobals,
  mountInDom,
  setClipboardMock,
} from "./helpers/domTestHarness";
import { installFakeWebSocket } from "./helpers/fakeWebSocketHarness";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";
import {
  ERR_GAME_ALREADY_STARTED,
  ERR_GAME_FULL,
  ERR_GAME_NOT_FOUND,
  ERR_HERO_ALREADY_TAKEN,
  ERR_HERO_NOT_AVAILABLE,
  ERR_PROTOCOL_MISMATCH,
  LOBBY_STATUS_LOBBY,
  LOBBY_STATUS_STARTED,
  OnlineRoomApiError,
  PROTOCOL_MISMATCH_MESSAGE,
  PROTOCOL_VERSION,
  PROTOCOL_VERSION_HEADER,
  buildGamePath,
  buildShareableGameUrl,
  clearOnlineSession,
  createOnlineRoom,
  extractGameIdFromPath,
  fetchOnlineRoomLobby,
  formatOnlineError,
  joinOnlineRoom,
  loadOnlineSession,
  parseGameCodeInput,
  saveOnlineSession,
  type ConnectionStatus,
  type LobbySlot,
  type LobbyState,
} from "../src/rust";
import { decodeServerMessage } from "../src/rust/decodeServerMessage";
import { SERVER_MSG_LOBBY_UPDATE } from "../src/rust/types";
import { createWireState } from "./helpers/clientStateFixtures";
import {
  JoinGame,
  LobbyScreen,
  MainMenu,
  SETUP_MODE_CREATE_ONLINE,
  SetupScreen,
} from "../src/components/Setup";

function createMemoryStorage(): Storage {
  const store = new Map<string, string>();
  return {
    get length() {
      return store.size;
    },
    clear() {
      store.clear();
    },
    getItem(key: string) {
      return store.get(key) ?? null;
    },
    key(index: number) {
      return Array.from(store.keys())[index] ?? null;
    },
    removeItem(key: string) {
      store.delete(key);
    },
    setItem(key: string, value: string) {
      store.set(key, value);
    },
  };
}

describe("online room URL and code helpers", () => {
  it("extracts normalized game IDs from /game/<id> paths", () => {
    expect(extractGameIdFromPath("/game/abc123")).toBe("ABC123");
    expect(extractGameIdFromPath("/game/XYZ789/")).toBe("XYZ789");
    expect(extractGameIdFromPath("/")).toBeNull();
    expect(extractGameIdFromPath("/game/")).toBeNull();
    expect(extractGameIdFromPath("/other/abc123")).toBeNull();
  });

  it("parses raw codes and shareable URLs", () => {
    expect(parseGameCodeInput("abc123")).toBe("ABC123");
    expect(parseGameCodeInput("  k9m2pq  ")).toBe("K9M2PQ");
    expect(parseGameCodeInput("http://localhost:3000/game/ab34cd?serverUrl=ws://localhost:3030/ws")).toBe(
      "AB34CD"
    );
    expect(parseGameCodeInput("/game/xyz123")).toBe("XYZ123");
    expect(parseGameCodeInput("")).toBeNull();
    expect(parseGameCodeInput("not a valid code!")).toBeNull();
  });

  it("builds game paths and shareable URLs preserving serverUrl overrides", () => {
    expect(buildGamePath("abc123")).toBe("/game/ABC123");
    expect(buildGamePath("abc123", "?serverUrl=ws%3A%2F%2F127.0.0.1%3A3031%2Fws")).toBe(
      "/game/ABC123?serverUrl=ws%3A%2F%2F127.0.0.1%3A3031%2Fws"
    );
    expect(buildShareableGameUrl("abc123", "http://localhost:3000")).toBe(
      "http://localhost:3000/game/ABC123"
    );
  });
});

describe("online session storage", () => {
  it("saves, loads, and clears per-game session credentials", () => {
    const storage = createMemoryStorage();
    saveOnlineSession(
      {
        gameId: "abc123",
        playerId: "player_0",
        sessionToken: "secret_tok",
      },
      storage
    );

    expect(loadOnlineSession("ABC123", storage)).toEqual({
      gameId: "ABC123",
      playerId: "player_0",
      sessionToken: "secret_tok",
    });

    clearOnlineSession("abc123", storage);
    expect(loadOnlineSession("ABC123", storage)).toBeNull();
  });
});

describe("online room HTTP API", () => {
  const sampleLobby: LobbyState = {
    gameId: "ABC123",
    scenarioId: SCENARIO_FULL_CONQUEST_2P,
    playerCount: 2,
    status: LOBBY_STATUS_LOBBY,
    slots: [
      { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
      { playerId: null, heroId: null, ready: false },
    ],
  };

  it("creates, fetches, and joins rooms via HTTP", async () => {
    const calls: Array<{ url: string; method: string; body?: string; headers?: Headers }> = [];
    const mockFetch: typeof fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      const method = init?.method ?? "GET";
      calls.push({
        url,
        method,
        body: typeof init?.body === "string" ? init.body : undefined,
        headers: new Headers(init?.headers),
      });

      if (url.endsWith("/games") && method === "POST") {
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId: "ABC123",
            playerId: "player_0",
            sessionToken: "tok_0",
            lobby: sampleLobby,
          }),
          { status: 201 }
        );
      }
      if (url.endsWith("/games/ABC123") && method === "GET") {
        return new Response(JSON.stringify({ lobby: sampleLobby }), { status: 200 });
      }
      if (url.endsWith("/games/ABC123/join") && method === "POST") {
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId: "ABC123",
            playerId: "player_1",
            sessionToken: "tok_1",
            lobby: {
              ...sampleLobby,
              slots: [
                { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
                { playerId: "player_1", heroId: null, ready: false },
              ],
            },
          }),
          { status: 200 }
        );
      }
      return new Response("not found", { status: 404 });
    }) as typeof fetch;

    const created = await createOnlineRoom(
      "ws://localhost:3030/ws",
      { playerCount: 2, scenarioId: SCENARIO_FULL_CONQUEST_2P, heroId: HERO_ARYTHEA },
      mockFetch
    );
    expect(created.protocolVersion).toBe(PROTOCOL_VERSION);
    expect(created.gameId).toBe("ABC123");
    expect(created.playerId).toBe("player_0");

    const lobby = await fetchOnlineRoomLobby("ws://localhost:3030/ws", "abc123", mockFetch);
    expect(lobby.playerCount).toBe(2);

    const joined = await joinOnlineRoom("ws://localhost:3030/ws", "abc123", {}, mockFetch);
    expect(joined.protocolVersion).toBe(PROTOCOL_VERSION);
    expect(joined.playerId).toBe("player_1");
    expect(joined.sessionToken).toBe("tok_1");

    expect(calls[0]?.url).toBe("http://localhost:3030/games");
    expect(calls[0]?.headers?.get(PROTOCOL_VERSION_HEADER)).toBe(String(PROTOCOL_VERSION));
    expect(calls[1]?.url).toBe("http://localhost:3030/games/ABC123");
    expect(calls[1]?.headers?.get(PROTOCOL_VERSION_HEADER)).toBeNull();
    expect(calls[2]?.url).toBe("http://localhost:3030/games/ABC123/join");
    expect(calls[2]?.headers?.get(PROTOCOL_VERSION_HEADER)).toBe(String(PROTOCOL_VERSION));
  });

  it("rejects HTTP 426 protocol_mismatch and mismatched bootstrap protocolVersion", async () => {
    const mismatchFetch: typeof fetch = Object.assign(
      async () =>
        new Response(
          JSON.stringify({ error: ERR_PROTOCOL_MISMATCH, message: PROTOCOL_MISMATCH_MESSAGE }),
          { status: 426 }
        ),
      { preconnect: fetch.preconnect }
    );

    await expect(
      createOnlineRoom("ws://localhost:3030/ws", { playerCount: 2 }, mismatchFetch)
    ).rejects.toMatchObject({
      code: ERR_PROTOCOL_MISMATCH,
      message: PROTOCOL_MISMATCH_MESSAGE,
      status: 426,
    });

    const staleBodyFetch: typeof fetch = Object.assign(
      async () =>
        new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION + 1,
            gameId: "ABC123",
            playerId: "player_1",
            sessionToken: "tok_1",
            lobby: sampleLobby,
          }),
          { status: 200 }
        ),
      { preconnect: fetch.preconnect }
    );

    await expect(
      joinOnlineRoom("ws://localhost:3030/ws", "ABC123", {}, staleBodyFetch)
    ).rejects.toMatchObject({
      code: ERR_PROTOCOL_MISMATCH,
      message: PROTOCOL_MISMATCH_MESSAGE,
    });
  });

  it("maps structured HTTP errors into OnlineRoomApiError", async () => {
    const errorCodes = [
      { status: 404, error: ERR_GAME_NOT_FOUND, message: "Game not found" },
      { status: 409, error: ERR_GAME_FULL, message: "Room full" },
      { status: 409, error: ERR_GAME_ALREADY_STARTED, message: "Started" },
      { status: 400, error: ERR_HERO_NOT_AVAILABLE, message: "Hero requires expansion" },
    ];

    for (const entry of errorCodes) {
      const mockFetch: typeof fetch = Object.assign(
        async () =>
          new Response(JSON.stringify({ error: entry.error, message: entry.message }), {
            status: entry.status,
          }),
        { preconnect: fetch.preconnect }
      );

      let caught: unknown;
      try {
        await joinOnlineRoom("ws://localhost:3030/ws", "ABC123", {}, mockFetch);
      } catch (err) {
        caught = err;
      }

      expect(caught).toBeInstanceOf(OnlineRoomApiError);
      expect((caught as OnlineRoomApiError).code).toBe(entry.error);
      expect((caught as OnlineRoomApiError).message).toBe(formatOnlineError(entry.error));
    }
  });
});

describe("online setup & lobby UI rendering", () => {
  it("renders MainMenu with Solo Game, Create Game, and Join Game", () => {
    const html = renderToStaticMarkup(
      <MainMenu
        onSelectSolo={() => {}}
        onSelectCreate={() => {}}
        onSelectJoin={() => {}}
        onSelectHotseat={() => {}}
      />
    );

    expect(html).toContain("Solo Game");
    expect(html).toContain("Create Game");
    expect(html).toContain("Join Game");
  });

  it("renders SetupScreen in create-online mode with multiplayer scenarios", () => {
    const html = renderToStaticMarkup(
      <SetupScreen
        mode={SETUP_MODE_CREATE_ONLINE}
        onBackToMenu={() => {}}
        onCreateOnlineRoom={() => {}}
      />
    );

    expect(html).toContain("Full Conquest");
    expect(html).toContain("Blitz Conquest");
    expect(html).not.toContain("First Reconnaissance");
  });

  it("renders JoinGame code entry screen when no lobby is loaded", () => {
    const html = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:3030/ws"
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );

    expect(html).toContain("Join Game");
    expect(html).toContain("Room code or invite link");
    expect(html).toContain("Find room");
  });

  it("offers Braevalar in both the Lost Relic join and lobby hero pickers", () => {
    const lobby: LobbyState = {
      gameId: "ABC123",
      scenarioId: SCENARIO_LOST_RELIC_COMPETITIVE_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    for (const view of [
      <JoinGame serverUrl="ws://localhost:3030/ws" initialLobby={lobby} onJoined={() => {}} onBackToMenu={() => {}} />,
      <LobbyScreen lobby={lobby} myPlayerId="player_0" connectionStatus="connected"
        errorMessage={null} onSelectHero={() => {}} onLeave={() => {}} />,
    ]) {
      const html = renderToStaticMarkup(view);
      expect(html).toContain("The Lost Relic (Competitive)");
      expect(html).toContain("Braevalar");
      expect(html).not.toContain("Wolfhawk");
    }
  });

  it("renders JoinGame hero picker with taken hero disabled", () => {
    const lobby: LobbyState = {
      gameId: "ABC123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const html = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:3030/ws"
        initialLobby={lobby}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );

    expect(html).toContain("ABC123");
    expect(html).toContain("Arythea");
    expect(html).toContain("Player 1");
    expect(html).toContain("Player 2 (you)");
    expect(html.match(/aria-disabled="true"/g)).toHaveLength(1);
  });

  describe("picking a hero to join with", () => {
    const lobbyWith = (hostHero: LobbySlot["heroId"]): LobbyState => ({
      gameId: "ABC123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: hostHero, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    });
    function mountJoin(hostHero: LobbySlot["heroId"]) {
      const dom = mountInDom(
        <JoinGame
          serverUrl="ws://localhost:3030/ws"
          initialLobby={lobbyWith(hostHero)}
          onJoined={() => {}}
          onBackToMenu={() => {}}
        />
      );
      const button = (label: string) =>
        dom.queryAll("button").find((b) => b.textContent?.startsWith(label)) as HTMLButtonElement;
      const mySeat = () => dom.query('.setup-party__seats [aria-current="true"]')?.textContent;
      return { dom, button, mySeat };
    }

    it("only lets a free hero join", () => {
      const { dom, button, mySeat } = mountJoin(HERO_ARYTHEA);
      try {
        act(() => button("Arythea").click());
        expect(button("Join game").disabled).toBe(true);
        expect(mySeat()).toContain("Choosing a hero");

        act(() => button("Goldyx").click());
        expect(button("Join game").disabled).toBe(false);
        expect(mySeat()).toContain("Goldyx");
      } finally {
        dom.unmount();
      }
    });

    it("gives up a hero someone else took while joining failed", async () => {
      const { dom, button, mySeat } = mountJoin(HERO_ARYTHEA);
      const origFetch = globalThis.fetch;
      globalThis.fetch = (async (_input: RequestInfo | URL, init?: RequestInit) =>
        init?.method === "POST"
          ? Response.json({ error: "Try again." }, { status: 503 })
          : Response.json({ lobby: lobbyWith(HERO_GOLDYX) })) as typeof fetch;
      try {
        act(() => button("Goldyx").click());
        await act(async () => {
          button("Join game").click();
          await new Promise((resolve) => setTimeout(resolve, 0));
        });
        expect(mySeat()).toContain("Choosing a hero");
        expect(button("Join game").disabled).toBe(true);
        expect(dom.query('[role="alert"]')?.textContent).toBe(
          formatOnlineError(ERR_HERO_ALREADY_TAKEN)
        );
      } finally {
        globalThis.fetch = origFetch;
        dom.unmount();
      }
    });

    describe("while the room is watched for other players' picks", () => {
      /** Stands in for the timer, the server and the request time limit. */
      function watchRoom() {
        const original = {
          setInterval: globalThis.setInterval,
          fetch: globalThis.fetch,
          timeout: AbortSignal.timeout,
        };
        const ticks: Array<() => void> = [];
        const requests: Array<(response: Response) => void> = [];
        const timeLimits: AbortController[] = [];
        globalThis.setInterval = ((tick: () => void) =>
          ticks.push(tick)) as unknown as typeof setInterval;
        AbortSignal.timeout = () => {
          const limit = new AbortController();
          timeLimits.push(limit);
          return limit.signal;
        };
        globalThis.fetch = ((_input: RequestInfo | URL, init?: RequestInit) =>
          new Promise<Response>((resolve, reject) => {
            requests.push(resolve);
            init?.signal?.addEventListener("abort", () => reject(init.signal?.reason));
          })) as unknown as typeof fetch;
        const joining = mountJoin(HERO_ARYTHEA);
        const settle = (change: () => void) =>
          act(async () => {
            change();
            await new Promise((resolve) => setTimeout(resolve, 0));
          });
        return {
          ...joining,
          requests,
          hostSeat: () => joining.dom.query(".setup-party__seats li")?.textContent,
          tick: () => ticks[0]!(),
          answer: (index: number, hostHero: LobbySlot["heroId"]) =>
            settle(() => requests[index]!(Response.json({ lobby: lobbyWith(hostHero) }))),
          runOutOfTime: (index: number) => settle(() => timeLimits[index]!.abort()),
          stop: () => {
            joining.dom.unmount();
            globalThis.setInterval = original.setInterval;
            globalThis.fetch = original.fetch;
            AbortSignal.timeout = original.timeout;
          },
        };
      }

      it("waits for one answer before asking again, so none arrive out of order", async () => {
        const { tick, answer, requests, hostSeat, button, mySeat, stop } = watchRoom();
        try {
          act(() => button("Goldyx").click());
          tick();
          tick();
          expect(requests).toHaveLength(1);

          await answer(0, HERO_TOVAK);
          expect(hostSeat()).toContain("Tovak");
          expect(mySeat()).toContain("Goldyx");

          tick();
          expect(requests).toHaveLength(2);
          await answer(1, HERO_GOLDYX);
          expect(hostSeat()).toContain("Goldyx");
          expect(mySeat()).toContain("Choosing a hero");
          expect(button("Join game").disabled).toBe(true);
        } finally {
          stop();
        }
      });

      it("gives up on a request that hangs and asks again", async () => {
        const { tick, answer, runOutOfTime, requests, hostSeat, stop } = watchRoom();
        try {
          tick();
          await runOutOfTime(0);
          tick();
          expect(requests).toHaveLength(2);
          await answer(1, HERO_TOVAK);
          expect(hostSeat()).toContain("Tovak");
        } finally {
          stop();
        }
      });
    });
  });

  it("renders LobbyScreen with all player slots, waiting count, and copy link button", () => {
    const lobby: LobbyState = {
      gameId: "K9M2PQ",
      scenarioId: SCENARIO_FULL_CONQUEST_3P,
      playerCount: 3,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: "player_1", heroId: null, ready: false },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const html = renderToStaticMarkup(
      <LobbyScreen
        lobby={lobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );

    expect(html).toContain("K9M2PQ");
    expect(html).toContain("Waiting for one more player");
    expect(html).toContain("Copy link");
    expect(html).toContain("/game/K9M2PQ");
    expect(html).toContain("Arythea");
    expect(html).toContain("Player 1");
    expect(html).toContain("Player 2");
    expect(html).toContain("Player 3");
    expect(html).toContain("Choosing a hero");
    expect(html).toContain("Open seat");
  });

  it("wires LobbyScreen Copy link through writeToClipboard on success, failure, and reset timer", async () => {
    const lobby: LobbyState = {
      gameId: "K9M2PQ",
      scenarioId: SCENARIO_FULL_CONQUEST_3P,
      playerCount: 3,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: "player_1", heroId: null, ready: false },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const scheduledTimers: Array<{ fn: () => void; ms: number | undefined }> = [];
    const origSetTimeout = globalThis.setTimeout;
    globalThis.setTimeout = ((fn: () => void, ms?: number) => {
      scheduledTimers.push({ fn, ms });
      return scheduledTimers.length as unknown as ReturnType<typeof setTimeout>;
    }) as typeof setTimeout;

    const dom = mountInDom(
      <LobbyScreen
        lobby={lobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );

    try {
      // Clipboard failure leaves button label at "Copy link" without showing "Copied"
      setClipboardMock(dom.happyWindow, {
        writeText: async () => Promise.reject(new Error("denied")),
      });
      await act(async () => {
        const copyBtn = dom.queryAll("button").find((b) => b.textContent?.trim() === "Copy link");
        expect(copyBtn).toBeDefined();
        copyBtn?.click();
        await Promise.resolve();
      });
      expect(dom.container.textContent).toContain("Copy link");
      expect(dom.container.textContent).not.toContain("Copied");

      // Clipboard success copies share URL, updates label to "Copied", and resets after timer
      let copiedText = "";
      setClipboardMock(dom.happyWindow, {
        writeText: async (text: string) => {
          copiedText = text;
        },
      });
      await act(async () => {
        const copyBtn = dom.queryAll("button").find((b) => b.textContent?.trim() === "Copy link");
        copyBtn?.click();
        await Promise.resolve();
      });
      expect(copiedText).toContain("/game/K9M2PQ");
      expect(dom.container.textContent).toContain("Copied");
      expect(scheduledTimers).toHaveLength(1);
      expect(scheduledTimers[0]?.ms).toBe(2000);

      act(() => {
        scheduledTimers[0]?.fn();
      });
      expect(dom.container.textContent).toContain("Copy link");
      expect(dom.container.textContent).not.toContain("Copied");
    } finally {
      globalThis.setTimeout = origSetTimeout;
      dom.unmount();
    }
  });

  it("explains why a full or started room cannot be joined", () => {
    const fullLobby: LobbyState = {
      gameId: "ABC123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: "player_1", heroId: null, ready: false },
      ],
    };
    const render = (lobby: LobbyState) =>
      renderToStaticMarkup(
        <JoinGame
          serverUrl="ws://localhost:3030/ws"
          initialLobby={lobby}
          onJoined={() => {}}
          onBackToMenu={() => {}}
        />
      );

    expect(render(fullLobby)).toContain("Room Full");
    expect(render({ ...fullLobby, status: LOBBY_STATUS_STARTED })).toContain("Game Started");
  });

  it("lets the local player switch to free heroes only, and only while connected", () => {
    const lobby: LobbyState = {
      gameId: "K9M2PQ",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: "player_1", heroId: HERO_TOVAK, ready: true },
      ],
    };
    const picked: string[] = [];
    const lobbyScreen = (connectionStatus: ConnectionStatus) => (
      <LobbyScreen
        lobby={lobby}
        myPlayerId="player_0"
        connectionStatus={connectionStatus}
        errorMessage={null}
        onSelectHero={(heroId) => picked.push(heroId)}
        onLeave={() => {}}
      />
    );
    const dom = mountInDom(lobbyScreen("connected"));
    const hero = (name: string) =>
      dom.queryAll("button").find((b) => b.textContent?.startsWith(name)) as HTMLButtonElement;

    try {
      act(() => hero("Tovak").click());
      expect(picked).toEqual([]);
      act(() => hero("Goldyx").click());
      expect(picked).toEqual([HERO_GOLDYX]);

      dom.render(lobbyScreen("reconnecting"));
      expect(hero("Goldyx").disabled).toBe(true);
    } finally {
      dom.unmount();
    }
  });

  it("says who the lobby is waiting for once every seat is filled", () => {
    const render = (heroIds: readonly LobbySlot["heroId"][]) =>
      renderToStaticMarkup(
        <LobbyScreen
          lobby={{
            gameId: "K9M2PQ",
            scenarioId: SCENARIO_FULL_CONQUEST_3P,
            playerCount: 3,
            status: LOBBY_STATUS_LOBBY,
            slots: heroIds.map((heroId, index) => ({
              playerId: `player_${index}`,
              heroId,
              ready: heroId !== null,
            })),
          }}
          myPlayerId="player_0"
          connectionStatus="connected"
          errorMessage={null}
          onSelectHero={() => {}}
          onLeave={() => {}}
        />
      );

    expect(render([HERO_ARYTHEA, null, null])).toContain("Waiting for two players to pick a hero");
    expect(render([null, HERO_TOVAK, HERO_GOLDYX])).toContain("Pick your hero");

    expect(render([HERO_ARYTHEA, null, null])).not.toContain("Invite link");
  });

  it("leaves the lobby when the last pick starts the game", () => {
    const room = (heroId: LobbySlot["heroId"], status: LobbyState["status"]): LobbyState => ({
      gameId: "K9M2PQ",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: "player_1", heroId, ready: heroId !== null },
      ],
    });
    const choosing = room(null, LOBBY_STATUS_LOBBY);
    const { dom, sockets, dispose } = mountGameProviderHarness({
      onlineSession: {
        gameId: choosing.gameId,
        playerId: "player_0",
        sessionToken: "token",
        initialLobby: choosing,
      },
      children: null,
    });
    try {
      sockets[0]!.open();
      expect(dom.container.textContent).toContain("Waiting for one player to pick a hero");

      sockets[0]!.deliver({
        type: SERVER_MSG_LOBBY_UPDATE,
        lobby: room(HERO_TOVAK, LOBBY_STATUS_STARTED),
      });
      expect(dom.container.textContent).toBe("Starting game...");
    } finally {
      dispose();
    }
  });

  it("shows refresh error in lobby and active online game on protocol mismatch without clearing stored credentials", () => {
    const lobby: LobbyState = {
      gameId: "VER123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    // 1. Lobby mode mismatch
    let invalidSessionCalls = 0;
    const lobbyHarness = mountGameProviderHarness({
      autoHello: false,
      onInvalidOnlineSession: () => {
        invalidSessionCalls += 1;
      },
      onlineSession: {
        gameId: "VER123",
        playerId: "player_0",
        sessionToken: "saved-secret-token",
        initialLobby: lobby,
      },
      children: null,
    });
    try {
      saveOnlineSession({
        gameId: "VER123",
        playerId: "player_0",
        sessionToken: "saved-secret-token",
      });
      lobbyHarness.sockets[0]!.open();
      lobbyHarness.sockets[0]!.deliver({
        type: "error",
        message: PROTOCOL_MISMATCH_MESSAGE,
        errorCode: ERR_PROTOCOL_MISMATCH,
      });
      expect(lobbyHarness.dom.container.textContent).toContain(PROTOCOL_MISMATCH_MESSAGE);
      expect(invalidSessionCalls).toBe(0);
      expect(loadOnlineSession("VER123")).toEqual({
        gameId: "VER123",
        playerId: "player_0",
        sessionToken: "saved-secret-token",
      });
    } finally {
      lobbyHarness.dispose();
    }

    // 2. Active online game reconnect mismatch
    const activeHarness = mountGameProviderHarness({
      autoHello: false,
      onInvalidOnlineSession: () => {
        invalidSessionCalls += 1;
      },
      onlineSession: {
        gameId: "VER123",
        playerId: "player_0",
        sessionToken: "saved-secret-token",
        initialLobby: { ...lobby, status: LOBBY_STATUS_STARTED },
      },
      children: <div>active-game</div>,
    });
    try {
      saveOnlineSession({
        gameId: "VER123",
        playerId: "player_0",
        sessionToken: "saved-secret-token",
      });
      activeHarness.sockets[0]!.open();
      activeHarness.sockets[0]!.deliver({
        type: "hello",
        protocolVersion: PROTOCOL_VERSION,
      });
      activeHarness.sockets[0]!.deliver({
        type: "state_update",
        state: createWireState(),
        legal_actions: [],
        epoch: 1,
        events: [],
      });
      expect(activeHarness.dom.container.textContent).toContain("active-game");

      // Mid-game mismatch on error or unverified reconnect renders terminal error and preserves token
      activeHarness.sockets[0]!.deliver({
        type: "error",
        message: PROTOCOL_MISMATCH_MESSAGE,
        errorCode: ERR_PROTOCOL_MISMATCH,
      });
      expect(activeHarness.dom.container.textContent).toContain(PROTOCOL_MISMATCH_MESSAGE);
      expect(invalidSessionCalls).toBe(0);
      expect(loadOnlineSession("VER123")).toEqual({
        gameId: "VER123",
        playerId: "player_0",
        sessionToken: "saved-secret-token",
      });
    } finally {
      activeHarness.dispose();
    }
  });

  it("displays non-standard dayNightSequence summary in LobbyScreen and omits it for standard", () => {
    const baseLobby: LobbyState = {
      gameId: "DAY123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const standardHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={baseLobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(standardHtml).not.toContain("<dt>Cycle</dt>");

    const allNightHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{ ...baseLobby, dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT } }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(allNightHtml).toContain("<dt>Cycle</dt>");
    expect(allNightHtml).toContain("All Night");

    const customHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{
          ...baseLobby,
          dayNightSequence: {
            mode: DAY_NIGHT_MODE_CUSTOM,
            pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
          },
        }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(customHtml).toContain("Custom (Day, Day, Night)");
  });

  it("displays non-standard dayNightSequence summary in JoinGame Stage 2 and omits it for standard", () => {
    const baseLobby: LobbyState = {
      gameId: "DAY456",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };
    const renderJoin = (lobby: LobbyState) =>
      renderToStaticMarkup(
        <JoinGame
          serverUrl="ws://localhost:3030/ws"
          initialLobby={lobby}
          onJoined={() => {}}
          onBackToMenu={() => {}}
        />
      );

    expect(renderJoin(baseLobby)).not.toContain("Cycle:");
    expect(
      renderJoin({ ...baseLobby, dayNightSequence: { mode: DAY_NIGHT_MODE_STANDARD } })
    ).not.toContain("Cycle:");

    expect(
      renderJoin({ ...baseLobby, dayNightSequence: { mode: DAY_NIGHT_MODE_ALL_NIGHT } })
    ).toContain("Cycle: All Night");

    expect(
      renderJoin({
        ...baseLobby,
        dayNightSequence: {
          mode: DAY_NIGHT_MODE_CUSTOM,
          pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
        },
      })
    ).toContain("Cycle: Custom (Day, Day, Night)");
  });

  it("wires App online room creation through toWireDayNightSequence in POST /games", async () => {
    const happyDom = installHappyDomGlobals({ url: "http://localhost:3000/" });
    const wsHarness = installFakeWebSocket({ autoHello: true });
    const origFetch = globalThis.fetch;
    const postBodies: Array<Record<string, unknown>> = [];

    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      if (url.endsWith("/games") && init?.method === "POST") {
        const parsed = JSON.parse(String(init.body ?? "{}")) as Record<string, unknown>;
        postBodies.push(parsed);
        const gameId = postBodies.length === 1 ? "CUS123" : "STD456";
        const lobby: LobbyState = {
          gameId,
          scenarioId: String(parsed["scenarioId"] ?? SCENARIO_FULL_CONQUEST_2P),
          playerCount: Number(parsed["playerCount"] ?? 2),
          status: LOBBY_STATUS_LOBBY,
          slots: [
            {
              playerId: "player_0",
              heroId: (parsed["heroId"] as LobbySlot["heroId"] | undefined) ?? HERO_GOLDYX,
              ready: true,
            },
            { playerId: null, heroId: null, ready: false },
          ],
          ...(parsed["dayNightSequence"]
            ? { dayNightSequence: parsed["dayNightSequence"] as LobbyState["dayNightSequence"] }
            : {}),
        };
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId,
            playerId: "player_0",
            sessionToken: `tok_${postBodies.length}`,
            lobby,
          }),
          { status: 201 }
        );
      }
      return new Response("not found", { status: 404 });
    }) as typeof fetch;

    const { App } = await import("../src/App");
    const container = happyDom.happyWindow.document.createElement("div");
    happyDom.happyWindow.document.body.appendChild(container);
    let root: Root | null = null;

    const clickButton = (label: string) => {
      const buttons = Array.from(container.querySelectorAll("button")) as unknown as HTMLButtonElement[];
      const match = buttons.find(
        (btn) =>
          btn.getAttribute("aria-label") === label ||
          btn.textContent?.trim() === label ||
          btn.textContent?.trim().startsWith(label)
      );
      if (!match) {
        throw new Error(
          `Button matching "${label}" not found. Available: ${buttons
            .map((b) => b.getAttribute("aria-label") ?? b.textContent?.trim())
            .join(", ")}`
        );
      }
      act(() => {
        match.click();
      });
    };

    try {
      act(() => {
        root = createRoot(container as unknown as Element);
        root.render(<App />);
      });

      // 1. Create an online room with a custom Day/Night pattern -> POST /games includes dayNightSequence.
      clickButton("Create Game");
      clickButton("Custom");
      clickButton("Pattern slot 1: Day");
      clickButton("Choose your hero");
      clickButton("Goldyx");
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(1);
      expect(postBodies[0]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        heroId: HERO_GOLDYX,
        dayNightSequence: {
          mode: DAY_NIGHT_MODE_CUSTOM,
          pattern: [TIME_OF_DAY_NIGHT, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
        },
      });
      expect(container.textContent).toContain("Custom (Night, Day, Night)");

      // 2. Leave lobby and create a Standard room -> POST /games omits dayNightSequence.
      clickButton("Leave");
      clickButton("Create Game");
      clickButton("Choose your hero");
      clickButton("Arythea");
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(2);
      expect(postBodies[1]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        heroId: HERO_ARYTHEA,
      });
      expect(postBodies[1]).not.toHaveProperty("dayNightSequence");
    } finally {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        globalThis.fetch = origFetch;
        wsHarness.restore();
        happyDom.restore();
      }
    }
  });

  it("displays Balanced Development suffix in LobbyScreen only when enabled", () => {
    const baseLobby: LobbyState = {
      gameId: "BAL123",
      scenarioId: SCENARIO_FULL_COOPERATION_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const standardHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={baseLobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(standardHtml).toContain("Full Cooperation");
    expect(standardHtml).not.toContain("Balanced Development");

    const balancedHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{ ...baseLobby, balancedDevelopment: true }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(balancedHtml).toContain("Full Cooperation · Balanced Development");
  });

  it("App forwards balancedDevelopment in POST /games when creating an online Full Cooperation room", async () => {
    const happyDom = installHappyDomGlobals({ url: "http://localhost:5173/" });
    const wsHarness = installFakeWebSocket({ autoHello: true });
    const origFetch = globalThis.fetch;
    const postBodies: Record<string, unknown>[] = [];

    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      if (url.endsWith("/games") && init?.method === "POST") {
        const parsed = JSON.parse(String(init.body ?? "{}")) as Record<string, unknown>;
        postBodies.push(parsed);
        const gameId = postBodies.length === 1 ? "BAL001" : "BAL002";
        const lobby: LobbyState = {
          gameId,
          scenarioId: String(parsed["scenarioId"] ?? SCENARIO_FULL_COOPERATION_2P),
          playerCount: Number(parsed["playerCount"] ?? 2),
          status: LOBBY_STATUS_LOBBY,
          slots: [
            {
              playerId: "player_0",
              heroId: (parsed["heroId"] as LobbySlot["heroId"] | undefined) ?? HERO_ARYTHEA,
              ready: true,
            },
            { playerId: null, heroId: null, ready: false },
          ],
          ...(parsed["balancedDevelopment"] === true ? { balancedDevelopment: true } : {}),
        };
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId,
            playerId: "player_0",
            sessionToken: `tok_${postBodies.length}`,
            lobby,
          }),
          { status: 201 }
        );
      }
      return new Response("not found", { status: 404 });
    }) as typeof fetch;

    const { App } = await import("../src/App");
    const container = happyDom.happyWindow.document.createElement("div");
    happyDom.happyWindow.document.body.appendChild(container);
    let root: Root | null = null;

    const clickButton = (label: string) => {
      const buttons = Array.from(container.querySelectorAll("button")) as unknown as HTMLButtonElement[];
      const match = buttons.find(
        (btn) =>
          btn.getAttribute("aria-label") === label ||
          btn.textContent?.trim() === label ||
          btn.textContent?.trim().startsWith(label)
      );
      if (!match) {
        throw new Error(
          `Button matching "${label}" not found. Available: ${buttons
            .map((b) => b.getAttribute("aria-label") ?? b.textContent?.trim())
            .join(", ")}`
        );
      }
      act(() => {
        match.click();
      });
    };

    try {
      act(() => {
        root = createRoot(container as unknown as Element);
        root.render(<App />);
      });

      // 1. Balanced Development ON -> POST /games includes balancedDevelopment: true and LobbyScreen shows suffix.
      clickButton("Create Game");
      clickButton("Full Cooperation");
      clickButton("Balanced Development");
      clickButton("Choose your hero");
      clickButton("Arythea");
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(1);
      expect(postBodies[0]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_COOPERATION_2P,
        heroId: HERO_ARYTHEA,
        balancedDevelopment: true,
      });
      expect(container.textContent).toContain("Full Cooperation · Balanced Development");

      // 2. Standard Full Cooperation -> POST /games omits balancedDevelopment and LobbyScreen omits suffix.
      clickButton("Leave");
      clickButton("Create Game");
      clickButton("Full Cooperation");
      clickButton("Choose your hero");
      clickButton("Tovak");
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(2);
      expect(postBodies[1]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_COOPERATION_2P,
        heroId: HERO_TOVAK,
      });
      expect(postBodies[1]).not.toHaveProperty("balancedDevelopment");
      expect(container.textContent).not.toContain("Balanced Development");
    } finally {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        globalThis.fetch = origFetch;
        wsHarness.restore();
        happyDom.restore();
      }
    }
  });

  it("displays cityLevel in LobbyScreen and JoinGame only when set", () => {
    const baseLobby: LobbyState = {
      gameId: "CTY123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const defaultLobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={baseLobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(defaultLobbyHtml).not.toContain("City Level");

    const customLobbyHtml = renderToStaticMarkup(
      <LobbyScreen
        lobby={{ ...baseLobby, cityLevel: 9 }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(customLobbyHtml).toContain("City Level 9");

    const defaultJoinHtml = renderToStaticMarkup(
      <JoinGame
        serverUrl="http://localhost:8080"
        initialLobby={baseLobby}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(defaultJoinHtml).not.toContain("City Level");

    const customJoinHtml = renderToStaticMarkup(
      <JoinGame
        serverUrl="http://localhost:8080"
        initialLobby={{ ...baseLobby, cityLevel: 9 }}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(customJoinHtml).toContain("City Level 9");
  });

  it("App forwards cityLevel in POST /games when creating an online room", async () => {
    const happyDom = installHappyDomGlobals({ url: "http://localhost:5173/" });
    const wsHarness = installFakeWebSocket({ autoHello: true });
    const origFetch = globalThis.fetch;
    const postBodies: Record<string, unknown>[] = [];

    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      if (url.endsWith("/games") && init?.method === "POST") {
        const parsed = JSON.parse(String(init.body)) as Record<string, unknown>;
        postBodies.push(parsed);
        const lobby: LobbyState = {
          gameId: `CTY${postBodies.length}`,
          scenarioId: String(parsed["scenarioId"]),
          playerCount: Number(parsed["playerCount"]),
          status: LOBBY_STATUS_LOBBY,
          ...(typeof parsed["cityLevel"] === "number" ? { cityLevel: parsed["cityLevel"] } : {}),
          slots: [
            { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
            { playerId: null, heroId: null, ready: false },
          ],
        };
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId: lobby.gameId,
            playerId: "player_0",
            sessionToken: "tok",
            lobby,
          }),
          { status: 201, headers: { "Content-Type": "application/json" } }
        );
      }
      return new Response("not found", { status: 404 });
    }) as typeof fetch;

    const { App } = await import("../src/App");
    const container = document.createElement("div");
    document.body.appendChild(container);
    let root: ReturnType<typeof createRoot> | null = null;
    const clickButton = (text: string) => {
      const btn = Array.from(container.querySelectorAll("button")).find((el) =>
        el.textContent?.trim().includes(text)
      );
      if (!btn) throw new Error(`Button not found: ${text}`);
      btn.click();
    };
    const clickAria = (label: string) => {
      const btn = container.querySelector(`button[aria-label="${label}"]`) as HTMLButtonElement | null;
      if (!btn) throw new Error(`Button not found for aria-label: ${label}`);
      btn.click();
    };

    try {
      await act(async () => {
        root = createRoot(container);
        root.render(<App />);
      });
      await act(async () => {
        clickButton("Create Game");
      });
      await act(async () => {
        clickButton("Full Conquest");
      });
      await act(async () => {
        clickAria("Increase city level");
      });
      await act(async () => {
        clickAria("Increase city level");
      });
      await act(async () => {
        clickButton("Choose your hero");
      });
      await act(async () => {
        clickButton("Arythea");
      });
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(1);
      expect(postBodies[0]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        heroId: HERO_ARYTHEA,
        cityLevel: 6,
      });
      expect(container.textContent).toContain("City Level 6");
    } finally {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        globalThis.fetch = origFetch;
        wsHarness.restore();
        happyDom.restore();
      }
    }
  });

  it("displays Ambush Variant in LobbyScreen and JoinGame only when enabled", () => {
    const baseLobby: LobbyState = {
      gameId: "AMB123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const lobbyOff = renderToStaticMarkup(
      <LobbyScreen
        lobby={baseLobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyOff).not.toContain("Ambush Variant");

    const lobbyOn = renderToStaticMarkup(
      <LobbyScreen
        lobby={{ ...baseLobby, ambushVariant: true }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyOn).toContain("Ambush Variant");

    const joinOff = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:3030/ws"
        initialLobby={baseLobby}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(joinOff).not.toContain("Ambush Variant");

    const joinOn = renderToStaticMarkup(
      <JoinGame
        serverUrl="ws://localhost:3030/ws"
        initialLobby={{ ...baseLobby, ambushVariant: true }}
        onJoined={() => {}}
        onBackToMenu={() => {}}
      />
    );
    expect(joinOn).toContain("Ambush Variant");
  });

  it("App forwards ambushVariant in POST /games when toggled in online room creation", async () => {
    const happyDom = installHappyDomGlobals({ url: "http://localhost:3000/" });
    const wsHarness = installFakeWebSocket({ autoHello: true });
    const origFetch = globalThis.fetch;
    const postBodies: Array<Record<string, unknown>> = [];

    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      if (url.endsWith("/games") && init?.method === "POST") {
        const parsed = JSON.parse(String(init.body ?? "{}")) as Record<string, unknown>;
        postBodies.push(parsed);
        const lobby: LobbyState = {
          gameId: "AMB999",
          scenarioId: String(parsed["scenarioId"] ?? SCENARIO_FULL_CONQUEST_2P),
          playerCount: Number(parsed["playerCount"] ?? 2),
          status: LOBBY_STATUS_LOBBY,
          slots: [
            {
              playerId: "player_0",
              heroId: (parsed["heroId"] as LobbySlot["heroId"] | undefined) ?? HERO_ARYTHEA,
              ready: true,
            },
            { playerId: null, heroId: null, ready: false },
          ],
          ...(parsed["ambushVariant"] ? { ambushVariant: true } : {}),
        };
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId: "AMB999",
            playerId: "player_0",
            sessionToken: "tok_amb",
            lobby,
          }),
          { status: 201, headers: { "Content-Type": "application/json" } }
        );
      }
      return new Response("not found", { status: 404 });
    }) as typeof fetch;

    const { App } = await import("../src/App");
    const container = document.createElement("div");
    document.body.appendChild(container);
    let root: ReturnType<typeof createRoot> | null = null;
    const clickButton = (text: string) => {
      const btn = Array.from(container.querySelectorAll("button")).find((el) =>
        el.textContent?.trim().includes(text)
      );
      if (!btn) throw new Error(`Button not found: ${text}`);
      btn.click();
    };

    try {
      await act(async () => {
        root = createRoot(container);
        root.render(<App />);
      });
      await act(async () => {
        clickButton("Create Game");
      });
      await act(async () => {
        clickButton("Full Conquest");
      });
      await act(async () => {
        clickButton("Ambush");
      });
      await act(async () => {
        clickButton("Choose your hero");
      });
      await act(async () => {
        clickButton("Arythea");
      });
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(1);
      expect(postBodies[0]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        heroId: HERO_ARYTHEA,
        ambushVariant: true,
      });
      expect(container.textContent).toContain("Ambush Variant");
    } finally {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        globalThis.fetch = origFetch;
        wsHarness.restore();
        happyDom.restore();
      }
    }
  });

  it("displays ghostlyAttacks in LobbyScreen, forwards in POST /games, and validates in decodeServerMessage", async () => {
    const baseLobby: LobbyState = {
      gameId: "GHO123",
      scenarioId: SCENARIO_FULL_CONQUEST_2P,
      playerCount: 2,
      status: LOBBY_STATUS_LOBBY,
      slots: [
        { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
        { playerId: null, heroId: null, ready: false },
      ],
    };

    const lobbyOff = renderToStaticMarkup(
      <LobbyScreen
        lobby={baseLobby}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyOff).not.toContain(VARIANT_LABEL_GHOSTLY_ATTACKS);

    const lobbyOn = renderToStaticMarkup(
      <LobbyScreen
        lobby={{ ...baseLobby, ghostlyAttacks: true }}
        myPlayerId="player_0"
        connectionStatus="connected"
        errorMessage={null}
        onSelectHero={() => {}}
        onLeave={() => {}}
      />
    );
    expect(lobbyOn).toContain(VARIANT_LABEL_GHOSTLY_ATTACKS);

    expect(
      decodeServerMessage(
        JSON.stringify({ type: SERVER_MSG_LOBBY_UPDATE, lobby: baseLobby })
      )
    ).not.toBeNull();
    expect(
      decodeServerMessage(
        JSON.stringify({
          type: SERVER_MSG_LOBBY_UPDATE,
          lobby: { ...baseLobby, ghostlyAttacks: true },
        })
      )
    ).not.toBeNull();
    expect(
      decodeServerMessage(
        JSON.stringify({
          type: SERVER_MSG_LOBBY_UPDATE,
          lobby: { ...baseLobby, ghostlyAttacks: "yes" },
        })
      )
    ).toBeNull();

    const happyDom = installHappyDomGlobals({ url: "http://localhost:3000/" });
    const wsHarness = installFakeWebSocket({ autoHello: true });
    const origFetch = globalThis.fetch;
    const postBodies: Array<Record<string, unknown>> = [];

    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      if (url.endsWith("/games") && init?.method === "POST") {
        const parsed = JSON.parse(String(init.body ?? "{}")) as Record<string, unknown>;
        postBodies.push(parsed);
        const lobby: LobbyState = {
          ...baseLobby,
          ...(parsed["ghostlyAttacks"] === true ? { ghostlyAttacks: true } : {}),
        };
        return new Response(
          JSON.stringify({
            protocolVersion: PROTOCOL_VERSION,
            gameId: "GHO123",
            playerId: "player_0",
            sessionToken: "tok_gho",
            lobby,
          }),
          { status: 201, headers: { "Content-Type": "application/json" } }
        );
      }
      return new Response("not found", { status: 404 });
    }) as typeof fetch;

    const { App } = await import("../src/App");
    const container = document.createElement("div");
    document.body.appendChild(container);
    let root: ReturnType<typeof createRoot> | null = null;
    const clickButton = (text: string) => {
      const btn = Array.from(container.querySelectorAll("button")).find((el) =>
        el.textContent?.trim().includes(text)
      );
      if (!btn) throw new Error(`Button not found: ${text}`);
      btn.click();
    };

    try {
      await act(async () => {
        root = createRoot(container);
        root.render(<App />);
      });
      await act(async () => {
        clickButton("Create Game");
      });
      await act(async () => {
        clickButton("Full Conquest");
      });
      await act(async () => {
        clickButton(VARIANT_LABEL_GHOSTLY_ATTACKS);
      });
      await act(async () => {
        clickButton("Choose your hero");
      });
      await act(async () => {
        clickButton("Arythea");
      });
      await act(async () => {
        clickButton("Create room");
        await new Promise((resolve) => setTimeout(resolve, 0));
      });

      expect(postBodies).toHaveLength(1);
      expect(postBodies[0]).toMatchObject({
        playerCount: 2,
        scenarioId: SCENARIO_FULL_CONQUEST_2P,
        heroId: HERO_ARYTHEA,
        ghostlyAttacks: true,
      });
      expect(container.textContent).toContain(VARIANT_LABEL_GHOSTLY_ATTACKS);
    } finally {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        globalThis.fetch = origFetch;
        wsHarness.restore();
        happyDom.restore();
      }
    }
  });
});
