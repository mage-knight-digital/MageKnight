import { describe, expect, it } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { HERO_ARYTHEA, HERO_GOLDYX, HERO_TOVAK } from "@mage-knight/shared";
import { mountInDom, setClipboardMock } from "./helpers/domTestHarness";
import {
  ERR_GAME_ALREADY_STARTED,
  ERR_GAME_FULL,
  ERR_GAME_NOT_FOUND,
  ERR_HERO_ALREADY_TAKEN,
  ERR_HERO_NOT_AVAILABLE,
  LOBBY_STATUS_LOBBY,
  LOBBY_STATUS_STARTED,
  OnlineRoomApiError,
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
    scenarioId: "full_conquest_2p",
    playerCount: 2,
    status: LOBBY_STATUS_LOBBY,
    slots: [
      { playerId: "player_0", heroId: HERO_ARYTHEA, ready: true },
      { playerId: null, heroId: null, ready: false },
    ],
  };

  it("creates, fetches, and joins rooms via HTTP", async () => {
    const calls: Array<{ url: string; method: string; body?: string }> = [];
    const mockFetch: typeof fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      const method = init?.method ?? "GET";
      calls.push({
        url,
        method,
        body: typeof init?.body === "string" ? init.body : undefined,
      });

      if (url.endsWith("/games") && method === "POST") {
        return new Response(
          JSON.stringify({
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
      { playerCount: 2, scenarioId: "full_conquest_2p", heroId: HERO_ARYTHEA },
      mockFetch
    );
    expect(created.gameId).toBe("ABC123");
    expect(created.playerId).toBe("player_0");

    const lobby = await fetchOnlineRoomLobby("ws://localhost:3030/ws", "abc123", mockFetch);
    expect(lobby.playerCount).toBe(2);

    const joined = await joinOnlineRoom("ws://localhost:3030/ws", "abc123", {}, mockFetch);
    expect(joined.playerId).toBe("player_1");
    expect(joined.sessionToken).toBe("tok_1");

    expect(calls[0]?.url).toBe("http://localhost:3030/games");
    expect(calls[1]?.url).toBe("http://localhost:3030/games/ABC123");
    expect(calls[2]?.url).toBe("http://localhost:3030/games/ABC123/join");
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

  it("renders JoinGame hero picker with taken hero disabled", () => {
    const lobby: LobbyState = {
      gameId: "ABC123",
      scenarioId: "full_conquest_2p",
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
      scenarioId: "full_conquest_2p",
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

    it("ignores an answer about the room that arrives after a newer one", async () => {
      const polls: Array<() => void> = [];
      const origSetInterval = globalThis.setInterval;
      globalThis.setInterval = ((poll: () => void) => polls.push(poll)) as unknown as typeof setInterval;
      const origFetch = globalThis.fetch;
      const answers: Array<(response: Response) => void> = [];
      globalThis.fetch = (() =>
        new Promise<Response>((resolve) => answers.push(resolve))) as unknown as typeof fetch;
      try {
        const { dom, button, mySeat } = mountJoin(HERO_ARYTHEA);
        const answer = (index: number, hostHero: LobbySlot["heroId"]) =>
          act(async () => {
            answers[index]!(Response.json({ lobby: lobbyWith(hostHero) }));
            await new Promise((resolve) => setTimeout(resolve, 0));
          });
        try {
          polls[0]!();
          polls[0]!();
          await answer(1, HERO_TOVAK);
          expect(dom.query(".setup-party__seats li")?.textContent).toContain("Tovak");
          act(() => button("Goldyx").click());

          await answer(0, HERO_GOLDYX);
          expect(mySeat()).toContain("Goldyx");
          expect(button("Join game").disabled).toBe(false);
        } finally {
          dom.unmount();
        }
      } finally {
        globalThis.setInterval = origSetInterval;
        globalThis.fetch = origFetch;
      }
    });
  });

  it("renders LobbyScreen with all player slots, waiting count, and copy link button", () => {
    const lobby: LobbyState = {
      gameId: "K9M2PQ",
      scenarioId: "full_conquest_3p",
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
      scenarioId: "full_conquest_3p",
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
      scenarioId: "full_conquest_2p",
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
      scenarioId: "full_conquest_2p",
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
            scenarioId: "full_conquest_3p",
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

    const allReady = render([HERO_ARYTHEA, HERO_TOVAK, HERO_GOLDYX]);
    expect(allReady).toContain("Starting the game");
    expect(allReady).not.toContain("Invite link");
  });
});
