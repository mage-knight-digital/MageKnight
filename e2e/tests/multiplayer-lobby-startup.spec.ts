import { expect, test } from "../src/fixtures";
import type { Page } from "@playwright/test";

interface SessionDigest {
  readonly key: string;
  readonly gameId: string;
  readonly playerId: string;
  readonly hasToken: boolean;
  readonly tokenDigest: string;
}

interface PlayerSnapshot {
  readonly id: string;
  readonly hero: string;
  readonly hand: string[];
  readonly handCount: number;
  readonly playArea: unknown[];
  readonly movePoints: number;
  readonly selectedTactic: string | null;
}

interface StateUpdateFrame {
  readonly epoch: number;
  readonly events: Array<{ readonly type: string; readonly seed?: number }>;
  readonly state: {
    readonly round: number;
    readonly roundPhase: string;
    readonly timeOfDay: string;
    readonly viewerPlayerId?: string;
    readonly currentPlayerId: string;
    readonly turnOrder: string[];
    readonly players: PlayerSnapshot[];
    readonly source: { readonly dice: unknown[] };
    readonly offers: unknown;
  };
  readonly legal_actions: unknown[];
}

interface LobbyUpdateFrame {
  readonly type: "lobby_update";
  readonly lobby: {
    readonly gameId: string;
    readonly status: string;
    readonly slots: Array<{
      readonly playerId: string | null;
      readonly heroId: string | null;
      readonly ready: boolean;
    }>;
  };
}

function asStateUpdate(frame: Record<string, unknown>): StateUpdateFrame {
  return frame as unknown as StateUpdateFrame;
}

function findPlayer(frame: StateUpdateFrame, playerId: string): PlayerSnapshot {
  const player = frame.state.players.find((entry) => entry.id === playerId);
  if (!player) {
    throw new Error(`Expected ${playerId} in state_update`);
  }
  return player;
}

function extractSelectTacticIds(legalActions: unknown[]): string[] {
  const ids: string[] = [];
  for (const action of legalActions) {
    if (typeof action === "object" && action !== null && "SelectTactic" in action) {
      ids.push((action as { SelectTactic: { tactic_id: string } }).SelectTactic.tactic_id);
    }
  }
  return ids;
}

async function listOnlineSessionKeys(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const keys: string[] = [];
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const key = window.sessionStorage.key(i);
      if (key && key.startsWith("mk_online_session:")) {
        keys.push(key);
      }
    }
    return keys;
  });
}

async function readSessionDigest(page: Page, gameId: string): Promise<SessionDigest> {
  return page.evaluate(async (expectedGameId) => {
    const key = `mk_online_session:${expectedGameId.toUpperCase()}`;
    const raw = window.sessionStorage.getItem(key);
    if (!raw) {
      throw new Error(`Missing sessionStorage entry for ${key}`);
    }
    const parsed = JSON.parse(raw) as {
      gameId?: unknown;
      playerId?: unknown;
      sessionToken?: unknown;
    };
    const token = typeof parsed.sessionToken === "string" ? parsed.sessionToken : "";
    const digestBytes = await window.crypto.subtle.digest(
      "SHA-256",
      new TextEncoder().encode(token),
    );
    const tokenDigest = Array.from(new Uint8Array(digestBytes))
      .map((byte) => byte.toString(16).padStart(2, "0"))
      .join("");
    return {
      key,
      gameId: typeof parsed.gameId === "string" ? parsed.gameId : "",
      playerId: typeof parsed.playerId === "string" ? parsed.playerId : "",
      hasToken: token.length > 0,
      tokenDigest,
    };
  }, gameId);
}

async function waitForCardReady(page: Page, expectedEpoch: number, originalIndex: number) {
  await expect
    .poll(async () =>
      page.evaluate(
        ({ epoch, idx }) => {
          const hand = window.__mkE2E__?.getHandTargets();
          return Boolean(
            hand &&
              hand.isActive &&
              !hand.isSettling &&
              hand.renderedEpoch === epoch &&
              hand.cards.some((card) => card.originalIndex === idx),
          );
        },
        { epoch: expectedEpoch, idx: originalIndex },
      ),
    )
    .toBe(true);

  const initialTarget = await page.evaluate(
    (idx) =>
      window.__mkE2E__?.getHandTargets().cards.find((card) => card.originalIndex === idx) ?? null,
    originalIndex,
  );
  if (!initialTarget) {
    throw new Error(`Rendered hand missing card index ${originalIndex}`);
  }
  await page.mouse.move(initialTarget.viewportPoint.x, initialTarget.viewportPoint.y);
  await expect
    .poll(async () => page.evaluate(() => window.__mkE2E__?.getHandTargets().isSettling))
    .toBe(false);
  const refreshedTarget = await page.evaluate(
    (idx) =>
      window.__mkE2E__?.getHandTargets().cards.find((card) => card.originalIndex === idx) ?? null,
    originalIndex,
  );
  return refreshedTarget?.viewportPoint ?? initialTarget.viewportPoint;
}

test("S4: two-player lobby creation, invite join, sequential tactics, per-viewer filtering, and first turn play", async ({
  twoPlayerSession,
}) => {
  const { pageA, pageB, observerA, observerB, entryUrl, staticServer } = twoPlayerSession;

  // 1. Room creation & Lobby A.
  await pageA.goto(entryUrl({ seed: 42 }));
  expect(await listOnlineSessionKeys(pageA)).toEqual([]);

  await pageA.getByRole("button", { name: /Create Game/i }).click();
  await pageA.getByRole("button", { name: /^Full Conquest Conquer every city/i }).click();
  await pageA.getByRole("button", { name: "2 players" }).click();
  await pageA.getByRole("button", { name: "Choose your hero" }).click();
  await pageA.getByRole("button", { name: /^Arythea\b/i }).click();
  await pageA.getByRole("button", { name: "Create room" }).click();

  await expect(pageA).toHaveURL(/\/game\/[A-Za-z0-9_-]+\?.*serverUrl=/);
  const roomUrlA = new URL(pageA.url());
  const gameIdMatch = /^\/game\/([A-Za-z0-9_-]+)\/?$/.exec(roomUrlA.pathname);
  if (!gameIdMatch?.[1]) {
    throw new Error(`Unexpected lobby URL pathname: ${roomUrlA.pathname}`);
  }
  const gameId = gameIdMatch[1].toUpperCase();
  expect(roomUrlA.searchParams.get("serverUrl")).toBeTruthy();

  await expect(pageA.getByRole("heading", { name: "Waiting for one more player" })).toBeVisible();
  const seatListA = pageA.getByRole("list", { name: "Players" });
  await expect(seatListA).toContainText("Player 1 (you)");
  await expect(seatListA).toContainText("Arythea");
  await expect(seatListA).toContainText("Open seat");

  const inviteInput = pageA.getByLabel("Invite link");
  await expect(inviteInput).toHaveAttribute("id", "lobby-invite-link");
  const inviteUrl = await inviteInput.inputValue();
  expect(inviteUrl.startsWith(`${staticServer.origin}/game/`)).toBe(true);
  expect(inviteUrl).toContain("serverUrl=");

  // 2. Invite deep-link & Join B.
  await pageB.goto(inviteUrl);
  expect(await listOnlineSessionKeys(pageB)).toEqual([]);

  await expect(pageB.getByText("Pick a hero nobody has taken.")).toBeVisible();
  await expect(pageB.getByRole("button", { name: /Create Game/i })).toHaveCount(0);

  const takenArytheaBtn = pageB.getByRole("button", { name: /^Arythea\b/i });
  await expect(takenArytheaBtn).toHaveClass(/is-taken/);
  await expect(takenArytheaBtn).toHaveAttribute("aria-disabled", "true");
  const joinGameBtn = pageB.getByRole("button", { name: "Join game" });
  await expect(joinGameBtn).toBeDisabled();
  await takenArytheaBtn.click({ force: true });
  await expect(joinGameBtn).toBeDisabled();

  await pageB.getByRole("button", { name: /^Tovak\b/i }).click();
  await expect(joinGameBtn).toBeEnabled();
  await joinGameBtn.click();

  // Compare session identities via SHA-256 digests so raw sessionTokens never enter Node memory or logs.
  await expect.poll(async () => (await listOnlineSessionKeys(pageA)).length).toBe(1);
  await expect.poll(async () => (await listOnlineSessionKeys(pageB)).length).toBe(1);
  const digestA = await readSessionDigest(pageA, gameId);
  const digestB = await readSessionDigest(pageB, gameId);
  expect(digestA.gameId).toBe(gameId);
  expect(digestB.gameId).toBe(gameId);
  expect(digestA.playerId).toBe("player_0");
  expect(digestB.playerId).toBe("player_1");
  expect(digestA.hasToken).toBe(true);
  expect(digestB.hasToken).toBe(true);
  expect(digestA.tokenDigest).not.toBe(digestB.tokenDigest);

  // 3. Auto-start & per-viewer filtering.
  const isStartedLobby = (frame: { direction: string; payload: unknown }) => {
    if (frame.direction !== "received" || typeof frame.payload !== "object" || frame.payload === null) {
      return false;
    }
    const payload = frame.payload as Partial<LobbyUpdateFrame>;
    return (
      payload.type === "lobby_update" &&
      payload.lobby?.gameId === gameId &&
      payload.lobby.status === "started" &&
      payload.lobby.slots.length === 2 &&
      payload.lobby.slots.every((slot) => slot.ready)
    );
  };
  const isGameStarted = (frame: { direction: string; payload: unknown }) => {
    if (frame.direction !== "received" || typeof frame.payload !== "object" || frame.payload === null) {
      return false;
    }
    const payload = frame.payload as { type?: unknown; gameId?: unknown };
    return payload.type === "game_started" && payload.gameId === gameId;
  };
  const isInitialTactics = (frame: Record<string, unknown>) =>
    asStateUpdate(frame).state.roundPhase === "tactics_selection";

  const awaitStartupState = async (
    observer: typeof observerA,
    label: string,
  ) => {
    const lobby = await observer.waitForFrame(isStartedLobby, 20_000, `${label} started lobby_update`);
    const started = await observer.waitForFrame(
      isGameStarted,
      20_000,
      `${label} game_started`,
      lobby.seq + 1,
    );
    return observer.waitForStateUpdate(isInitialTactics, 20_000, started.seq + 1);
  };

  const [initialFrameA, initialFrameB] = await Promise.all([
    awaitStartupState(observerA, "client A"),
    awaitStartupState(observerB, "client B"),
  ]);

  const initialA = asStateUpdate(initialFrameA);
  const initialB = asStateUpdate(initialFrameB);

  // Public equivalence + redacted seed.
  expect(initialA.state.round).toBe(1);
  expect(initialB.state.round).toBe(1);
  expect(initialA.state.timeOfDay).toBe("day");
  expect(initialB.state.timeOfDay).toBe("day");
  expect(initialA.state.turnOrder).toEqual(initialB.state.turnOrder);
  expect(initialA.state.source.dice).toEqual(initialB.state.source.dice);
  expect(initialA.state.offers).toEqual(initialB.state.offers);
  const startedEventA = initialA.events.find((event) => event.type === "gameStarted");
  const startedEventB = initialB.events.find((event) => event.type === "gameStarted");
  expect(startedEventA?.seed).toBe(0);
  expect(startedEventB?.seed).toBe(0);

  // Strict private view isolation.
  expect(initialA.state.viewerPlayerId).toBe("player_0");
  expect(initialB.state.viewerPlayerId).toBe("player_1");
  expect(initialA.state.players.map((p) => p.id)).toEqual(["player_0", "player_1"]);
  expect(initialB.state.players.map((p) => p.id)).toEqual(["player_0", "player_1"]);

  const initialA_p0 = findPlayer(initialA, "player_0");
  const initialA_p1 = findPlayer(initialA, "player_1");
  const initialB_p0 = findPlayer(initialB, "player_0");
  const initialB_p1 = findPlayer(initialB, "player_1");

  expect(initialA_p0.hand).toHaveLength(5);
  expect(initialA_p0.handCount).toBe(5);
  expect(initialA_p1.hand).toEqual([]);
  expect(initialA_p1.handCount).toBe(5);

  expect(initialB_p1.hand).toHaveLength(5);
  expect(initialB_p1.handCount).toBe(5);
  expect(initialB_p0.hand).toEqual([]);
  expect(initialB_p0.handCount).toBe(5);

  expect(initialA.legal_actions).toEqual([]);
  expect(extractSelectTacticIds(initialB.legal_actions)).toHaveLength(6);

  // 4. Sequential tactic selection (player_1 -> player_0).
  await expect(pageA.locator(".waiting-overlay__message")).toBeVisible();
  await expect(pageA.locator('[data-testid^="tactic-"]')).toHaveCount(0);
  await expect(pageB.locator('[data-testid^="tactic-"]')).toHaveCount(6);
  const cursorAfterStartA = observerA.getFrameCursor();
  const cursorAfterStartB = observerB.getFrameCursor();

  await pageB.getByTestId("tactic-early_bird").click();

  await Promise.all([
    observerB.waitForStateUpdate(
      (frame) => {
        const parsed = asStateUpdate(frame);
        return (
          parsed.state.roundPhase === "tactics_selection" &&
          findPlayer(parsed, "player_1").selectedTactic === "early_bird"
        );
      },
      20_000,
      cursorAfterStartB,
    ),
    observerA.waitForStateUpdate(
      (frame) => {
        const parsed = asStateUpdate(frame);
        return (
          parsed.state.roundPhase === "tactics_selection" &&
          findPlayer(parsed, "player_1").selectedTactic === "early_bird" &&
          extractSelectTacticIds(parsed.legal_actions).length === 5
        );
      },
      20_000,
      cursorAfterStartA,
    ),
  ]);

  await expect(pageB.locator(".waiting-overlay__message")).toBeVisible();
  await expect(pageB.locator('[data-testid^="tactic-"]')).toHaveCount(0);
  await expect(pageA.locator('[data-testid^="tactic-"]')).toHaveCount(5);
  await expect(pageA.getByTestId("tactic-early_bird")).toHaveCount(0);

  const cursorBeforeATactic = observerA.getFrameCursor();
  const cursorBeforeATacticB = observerB.getFrameCursor();
  await pageA.getByTestId("tactic-the_right_moment").click();

  // 5. PlayerTurns (currentPlayerId === "player_1").
  const [turnFrameA, turnFrameB] = await Promise.all([
    observerA.waitForStateUpdate(
      (frame) => {
        const parsed = asStateUpdate(frame);
        return (
          parsed.state.roundPhase === "player_turns" &&
          parsed.state.currentPlayerId === "player_1"
        );
      },
      20_000,
      cursorBeforeATactic,
    ),
    observerB.waitForStateUpdate(
      (frame) => {
        const parsed = asStateUpdate(frame);
        return (
          parsed.state.roundPhase === "player_turns" &&
          parsed.state.currentPlayerId === "player_1"
        );
      },
      20_000,
      cursorBeforeATacticB,
    ),
  ]);

  const turnStateA = asStateUpdate(turnFrameA);
  const turnStateB = asStateUpdate(turnFrameB);

  await expect
    .poll(async () => pageA.evaluate(() => window.__mkE2E__?.getIntroStatus()))
    .toMatchObject({ phase: "complete", isIntroComplete: true, isBoardLoading: false });
  await expect
    .poll(async () => pageB.evaluate(() => window.__mkE2E__?.getIntroStatus()))
    .toMatchObject({ phase: "complete", isIntroComplete: true, isBoardLoading: false });

  // Active client B assertions (at turn start before playing a card, End Turn is disabled until a card is played).
  await expect(pageB.locator(".waiting-overlay__message")).toHaveCount(0);
  await expect(pageB.getByTestId("end-turn-btn")).toBeVisible();
  await expect(pageB.getByTestId("end-turn-btn")).toBeDisabled();
  await expect(pageB.locator(".player-list-panel__turn")).toHaveText("It is your turn");
  const handCountB = await pageB.evaluate(() => window.__mkE2E__?.getHandTargets().cards.length ?? 0);
  expect(handCountB).toBe(5);

  // Waiting client A assertions.
  await expect(pageA.locator(".waiting-overlay__message")).toBeVisible();
  await expect(pageA.getByTestId("end-turn-btn")).toBeVisible();
  await expect(pageA.getByTestId("end-turn-btn")).toBeDisabled();
  await expect(pageA.locator(".player-list-panel__turn")).toHaveText("Tovak is playing");

  // Attempt clicking hand card 0 on waiting client A (must NOT open UnifiedCardMenu).
  // Wait two animation frames after dispatch so a deferred render cannot slip past toHaveCount(0).
  const cursorBeforeBlockedClickA = observerA.getFrameCursor();
  const card0PointA = await waitForCardReady(pageA, turnStateA.epoch, 0);
  await pageA.mouse.click(card0PointA.x, card0PointA.y);
  await pageA.evaluate(
    () =>
      new Promise<void>((resolveRaf) =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolveRaf())),
      ),
  );
  await expect(pageA.getByRole("dialog")).toHaveCount(0);

  // Play hand card 0 sideways as Move on active client B.
  const card0PointB = await waitForCardReady(pageB, turnStateB.epoch, 0);
  await pageB.mouse.click(card0PointB.x, card0PointB.y);

  const cardDialogB = pageB.getByRole("dialog");
  await expect(cardDialogB).toBeVisible();
  const moveSidewaysBtn = cardDialogB.getByRole("button", { name: "+1 Move", exact: true });
  await expect(moveSidewaysBtn).toBeVisible();

  const cursorBeforePlayB = observerB.getFrameCursor();
  const cursorBeforePlayA = observerA.getFrameCursor();
  const outboundPromiseB = observerB.waitForOutboundMessage(
    (msg) =>
      msg["type"] === "action" &&
      typeof msg["action"] === "object" &&
      msg["action"] !== null &&
      "PlayCardSideways" in msg["action"],
    20_000,
    cursorBeforePlayB,
  );

  await moveSidewaysBtn.click();
  const outboundB = await outboundPromiseB;
  const sidewaysPayload = (
    outboundB["action"] as {
      PlayCardSideways: { hand_index: number; card_id: string; sideways_as: string };
    }
  ).PlayCardSideways;
  expect(sidewaysPayload.hand_index).toBe(0);
  expect(sidewaysPayload.sideways_as).toBe("move");

  const [afterFrameB, afterFrameA] = await Promise.all([
    observerB.waitForStateUpdate(
      (frame) => asStateUpdate(frame).epoch > turnStateB.epoch,
      20_000,
      cursorBeforePlayB,
    ),
    observerA.waitForStateUpdate(
      (frame) => asStateUpdate(frame).epoch > turnStateA.epoch,
      20_000,
      cursorBeforePlayA,
    ),
  ]);

  const afterB = asStateUpdate(afterFrameB);
  const afterA = asStateUpdate(afterFrameA);
  expect(afterB.epoch).toBe(afterA.epoch);

  const afterB_p1 = findPlayer(afterB, "player_1");
  const afterA_p1 = findPlayer(afterA, "player_1");
  expect(afterB_p1.movePoints).toBe(1);
  expect(afterA_p1.movePoints).toBe(1);
  expect(afterB_p1.playArea).toHaveLength(1);
  expect(afterA_p1.playArea).toHaveLength(1);
  expect(afterB_p1.handCount).toBe(4);
  expect(afterA_p1.handCount).toBe(4);
  expect(afterB_p1.hand).toHaveLength(4);
  expect(afterA_p1.hand).toEqual([]);
  await expect(pageB.getByTestId("end-turn-btn")).toBeEnabled();
  await expect(pageA.getByTestId("end-turn-btn")).toBeDisabled();

  // Sleep-free check: waiting client A sent zero outbound action frames through client B's play ack.
  await expect(pageA.getByRole("dialog")).toHaveCount(0);
  const leakedActionsA = observerA.getFrames().filter(
    (frame) =>
      frame.seq >= cursorBeforeBlockedClickA &&
      frame.direction === "sent" &&
      typeof frame.payload === "object" &&
      frame.payload !== null &&
      (frame.payload as Record<string, unknown>)["type"] === "action",
  );
  expect(leakedActionsA).toEqual([]);

  // Renderer health check on both pages (also verified on fixture teardown).
  for (const page of [pageA, pageB]) {
    const health = await page.evaluate(() => window.__mkE2E__?.getRendererHealth() ?? null);
    expect(health).not.toBeNull();
    expect(health?.glError === null || health?.glError === 0).toBe(true);
    expect(health?.placeholderTexturesDetected).toBe(0);
  }
});
