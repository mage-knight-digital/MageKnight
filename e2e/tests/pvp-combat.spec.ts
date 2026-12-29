import { expect, test } from "../src/fixtures";
import type { Page } from "@playwright/test";
import type { NetworkObserver } from "../src/networkObserver";
import { asStateUpdate as baseAsStateUpdate } from "../src/soloHelpers";

interface HexCoord {
  readonly q: number;
  readonly r: number;
}

interface HexSnapshot {
  readonly coord: HexCoord;
  readonly terrain: string;
  readonly site: { readonly siteType: string } | null;
  readonly rampagingEnemies: unknown[];
  readonly enemies: unknown[];
}

interface PlayerSnapshot {
  readonly id: string;
  readonly hero: string;
  readonly position: HexCoord | null;
  readonly hand: string[];
  readonly handCount: number;
  readonly movePoints: number;
  readonly selectedTactic: string | null;
  readonly combatAccumulator?: {
    readonly attack: {
      readonly normal: number;
      readonly ranged: number;
      readonly siege: number;
    };
  };
}

interface PvpPendingAttackSnapshot {
  readonly totalAttack: number;
  readonly remainingDamage: number;
  readonly blockApplied: number;
  readonly isMelee: boolean;
}

interface PvpCombatSnapshot {
  readonly aggressorId: string;
  readonly defenderId: string;
  readonly combatHexCoord: HexCoord;
  readonly isAtFortifiedSite: boolean;
  readonly phase: string;
  readonly subPhase: string;
  readonly currentAttackerId?: string;
  readonly defenderAttendance?: string;
  readonly swiftnessRemoved: boolean;
  readonly consecutivePasses: number;
  readonly pendingAttack?: PvpPendingAttackSnapshot;
}

interface StateUpdateFrame {
  readonly epoch: number;
  readonly events: Array<{ readonly type: string; readonly outcome?: string }>;
  readonly state: {
    readonly round: number;
    readonly roundPhase: string;
    readonly currentPlayerId: string;
    readonly players: PlayerSnapshot[];
    readonly map: { readonly hexes: Record<string, HexSnapshot> };
    readonly pvpCombat?: PvpCombatSnapshot | null;
  };
  readonly legal_actions: unknown[];
}

interface LobbyUpdateFrame {
  readonly type: "lobby_update";
  readonly lobby: {
    readonly gameId: string;
    readonly status: string;
    readonly slots: Array<{ readonly ready: boolean }>;
  };
}

function asStateUpdate(frame: Record<string, unknown>): StateUpdateFrame {
  return baseAsStateUpdate(frame) as unknown as StateUpdateFrame;
}

function findPlayer(frame: StateUpdateFrame, playerId: string): PlayerSnapshot {
  const player = frame.state.players.find((entry) => entry.id === playerId);
  if (!player) {
    throw new Error(`Expected ${playerId} in state_update`);
  }
  return player;
}

function isObjectAction(action: unknown, key: string): boolean {
  return typeof action === "object" && action !== null && key in action;
}

function extractMoveTargets(legalActions: readonly unknown[]): Array<{ target: HexCoord; cost: number }> {
  const targets: Array<{ target: HexCoord; cost: number }> = [];
  for (const action of legalActions) {
    if (isObjectAction(action, "Move")) {
      const payload = (action as { Move: { target: HexCoord; cost: number } }).Move;
      targets.push({ target: payload.target, cost: payload.cost });
    }
  }
  return targets;
}

function extractSidewaysIndex(legalActions: readonly unknown[], sidewaysAs: "move" | "attack"): number | null {
  for (const action of legalActions) {
    if (isObjectAction(action, "PlayCardSideways")) {
      const payload = (
        action as { PlayCardSideways: { hand_index: number; sideways_as: string } }
      ).PlayCardSideways;
      if (payload.sideways_as === sidewaysAs) {
        return payload.hand_index;
      }
    }
  }
  return null;
}

function extractForceRetreatDestinations(legalActions: readonly unknown[]): HexCoord[] {
  const destinations: HexCoord[] = [];
  for (const action of legalActions) {
    if (isObjectAction(action, "ForcePvpRetreat")) {
      const payload = (action as { ForcePvpRetreat: { destination: HexCoord } }).ForcePvpRetreat;
      destinations.push(payload.destination);
    }
  }
  return destinations;
}

async function waitForBoardReady(page: Page, expectedEpoch: number): Promise<void> {
  await expect
    .poll(async () =>
      page.evaluate((epoch) => {
        const board = window.__mkE2E__?.getBoardStatus();
        return Boolean(board && !board.isSettling && board.renderedEpoch !== null && board.renderedEpoch >= epoch);
      }, expectedEpoch),
    )
    .toBe(true);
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
              hand.renderedEpoch !== null &&
              hand.renderedEpoch >= epoch &&
              hand.cards.some((card) => card.originalIndex === idx),
          );
        },
        { epoch: expectedEpoch, idx: originalIndex },
      ),
    )
    .toBe(true);

  const initial = await page.evaluate(
    (idx) => window.__mkE2E__?.getHandTargets().cards.find((card) => card.originalIndex === idx) ?? null,
    originalIndex,
  );
  if (!initial) {
    throw new Error(`Rendered hand missing card index ${originalIndex}`);
  }
  await page.mouse.move(initial.viewportPoint.x, initial.viewportPoint.y);
  await expect
    .poll(async () => page.evaluate(() => window.__mkE2E__?.getHandTargets().isSettling))
    .toBe(false);
  const refreshed = await page.evaluate(
    (idx) => window.__mkE2E__?.getHandTargets().cards.find((card) => card.originalIndex === idx) ?? null,
    originalIndex,
  );
  return refreshed?.viewportPoint ?? initial.viewportPoint;
}

async function playSidewaysCard(
  page: Page,
  observer: NetworkObserver,
  peerObserver: NetworkObserver,
  currentFrame: StateUpdateFrame,
  sidewaysAs: "move" | "attack",
): Promise<{ self: StateUpdateFrame; peer: StateUpdateFrame }> {
  const handIndex = extractSidewaysIndex(currentFrame.legal_actions, sidewaysAs);
  if (handIndex === null) {
    throw new Error(`Expected legal PlayCardSideways(${sidewaysAs}) action`);
  }

  const cardPt = await waitForCardReady(page, currentFrame.epoch, handIndex);
  await page.mouse.click(cardPt.x, cardPt.y);

  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  const label = sidewaysAs === "move" ? "+1 Move" : "+1 Attack";
  const cursorSelf = observer.getFrameCursor();
  const cursorPeer = peerObserver.getFrameCursor();
  await dialog.getByRole("button", { name: label, exact: true }).click();

  const [selfRaw, peerRaw] = await Promise.all([
    observer.waitForStateUpdate((f) => asStateUpdate(f).epoch > currentFrame.epoch, 20_000, cursorSelf),
    peerObserver.waitForStateUpdate((f) => asStateUpdate(f).epoch > currentFrame.epoch, 20_000, cursorPeer),
  ]);
  return { self: asStateUpdate(selfRaw), peer: asStateUpdate(peerRaw) };
}

async function clickHex(
  page: Page,
  observer: NetworkObserver,
  peerObserver: NetworkObserver,
  currentEpoch: number,
  target: HexCoord,
): Promise<{ self: StateUpdateFrame; peer: StateUpdateFrame }> {
  await waitForBoardReady(page, currentEpoch);
  const hexPoint = await page.evaluate(({ q, r }) => {
    const board = window.__mkE2E__?.getBoardStatus();
    const match = board?.hexTargets.find((h) => h.q === q && h.r === r && h.isReachable);
    return match?.viewportPoint ?? null;
  }, target);
  if (!hexPoint) {
    throw new Error(`Expected reachable rendered hex (${target.q},${target.r}) at epoch ${currentEpoch}`);
  }
  const cursorSelf = observer.getFrameCursor();
  const cursorPeer = peerObserver.getFrameCursor();
  await page.mouse.click(hexPoint.x, hexPoint.y);

  const [selfRaw, peerRaw] = await Promise.all([
    observer.waitForStateUpdate((f) => asStateUpdate(f).epoch > currentEpoch, 20_000, cursorSelf),
    peerObserver.waitForStateUpdate((f) => asStateUpdate(f).epoch > currentEpoch, 20_000, cursorPeer),
  ]);
  return { self: asStateUpdate(selfRaw), peer: asStateUpdate(peerRaw) };
}

function chooseSafeNonExemptHex(frame: StateUpdateFrame): HexCoord {
  const candidates = Object.values(frame.state.map.hexes).filter(
    (hex) =>
      hex.terrain === "plains" &&
      hex.site === null &&
      hex.rampagingEnemies.length === 0 &&
      hex.enemies.length === 0 &&
      !(hex.coord.q === 0 && hex.coord.r === 0),
  );
  const axialDist = (coord: HexCoord) =>
    (Math.abs(coord.q) + Math.abs(coord.r) + Math.abs(coord.q + coord.r)) / 2;
  candidates.sort((a, b) => axialDist(a.coord) - axialDist(b.coord));
  const picked = candidates[0];
  if (!picked) {
    throw new Error("Expected at least one safe plains hex on starting tile");
  }
  return picked.coord;
}

test("two-player PvP exchange covers initiation, attendance, combat HUD, block, damage/retreat, and outcome toast", async ({
  twoPlayerSession,
}) => {
  test.setTimeout(180_000);
  const { pageA, pageB, observerA, observerB, entryUrl } = twoPlayerSession;

  // 1. Create Full Conquest 2P room (Arythea = player_0, Tovak = player_1).
  await pageA.goto(entryUrl({ seed: 42 }));
  await pageA.getByRole("button", { name: /Create Game/i }).click();
  await pageA.getByRole("button", { name: /^Full Conquest Conquer every city/i }).click();
  await pageA.getByRole("button", { name: "2 players" }).click();
  await pageA.getByRole("button", { name: "Choose your hero" }).click();
  await pageA.getByRole("button", { name: /^Arythea\b/i }).click();
  await pageA.getByRole("button", { name: "Create room" }).click();

  await expect(pageA).toHaveURL(/\/game\/[A-Za-z0-9_-]+\?.*serverUrl=/);
  const gameId = /^\/game\/([A-Za-z0-9_-]+)\/?$/.exec(new URL(pageA.url()).pathname)?.[1]?.toUpperCase();
  if (!gameId) {
    throw new Error("Missing gameId in room URL");
  }
  const inviteUrl = await pageA.getByLabel("Invite link").inputValue();

  await pageB.goto(inviteUrl);
  await pageB.getByRole("button", { name: /^Tovak\b/i }).click();
  await pageB.getByRole("button", { name: "Join game" }).click();

  const waitStarted = async (observer: NetworkObserver, label: string) => {
    const lobby = await observer.waitForFrame((frame) => {
      if (frame.direction !== "received" || typeof frame.payload !== "object" || frame.payload === null) return false;
      const p = frame.payload as Partial<LobbyUpdateFrame>;
      return (
        p.type === "lobby_update" &&
        p.lobby?.gameId === gameId &&
        p.lobby.status === "started" &&
        p.lobby.slots.length === 2 &&
        p.lobby.slots.every((s) => s.ready)
      );
    }, 20_000, `${label} started lobby`);
    const started = await observer.waitForFrame(
      (frame) =>
        frame.direction === "received" &&
        typeof frame.payload === "object" &&
        frame.payload !== null &&
        (frame.payload as { type?: unknown }).type === "game_started",
      20_000,
      `${label} game_started`,
      lobby.seq + 1,
    );
    return observer.waitForStateUpdate((f) => asStateUpdate(f).state.roundPhase === "tactics_selection", 20_000, started.seq + 1);
  };

  await Promise.all([waitStarted(observerA, "A"), waitStarted(observerB, "B")]);

  // 2. Select tactics so player_1 (Tovak) acts first and player_0 (Arythea) acts second.
  const tacticCursorA = observerA.getFrameCursor();
  await pageB.getByTestId("tactic-early_bird").click();
  await observerA.waitForStateUpdate(
    (f) => findPlayer(asStateUpdate(f), "player_1").selectedTactic === "early_bird",
    20_000,
    tacticCursorA,
  );
  const turnsCursorA = observerA.getFrameCursor();
  const turnsCursorB = observerB.getFrameCursor();
  await pageA.getByTestId("tactic-the_right_moment").click();
  const [turn1ARaw, turn1BRaw] = await Promise.all([
    observerA.waitForStateUpdate(
      (f) => asStateUpdate(f).state.roundPhase === "player_turns" && asStateUpdate(f).state.currentPlayerId === "player_1",
      20_000,
      turnsCursorA,
    ),
    observerB.waitForStateUpdate(
      (f) => asStateUpdate(f).state.roundPhase === "player_turns" && asStateUpdate(f).state.currentPlayerId === "player_1",
      20_000,
      turnsCursorB,
    ),
  ]);

  await expect
    .poll(async () => pageA.evaluate(() => window.__mkE2E__?.getIntroStatus()))
    .toMatchObject({ phase: "complete", isIntroComplete: true, isBoardLoading: false });
  await expect
    .poll(async () => pageB.evaluate(() => window.__mkE2E__?.getIntroStatus()))
    .toMatchObject({ phase: "complete", isIntroComplete: true, isBoardLoading: false });

  // 3. Tovak moves onto an adjacent safe non-exempt Plains hex and ends Turn 1.
  let frameB = asStateUpdate(turn1BRaw);
  let frameA = asStateUpdate(turn1ARaw);
  const meetingHex = chooseSafeNonExemptHex(frameB);

  for (let plays = 0; plays < 3; plays += 1) {
    if (extractMoveTargets(frameB.legal_actions).some((m) => m.target.q === meetingHex.q && m.target.r === meetingHex.r)) {
      break;
    }
    const next = await playSidewaysCard(pageB, observerB, observerA, frameB, "move");
    frameB = next.self;
    frameA = next.peer;
  }

  expect(
    extractMoveTargets(frameB.legal_actions).some((m) => m.target.q === meetingHex.q && m.target.r === meetingHex.r),
  ).toBe(true);
  ({ self: frameB, peer: frameA } = await clickHex(pageB, observerB, observerA, frameB.epoch, meetingHex));
  expect(findPlayer(frameB, "player_1").position).toEqual(meetingHex);

  const endTurnCursorA = observerA.getFrameCursor();
  const endTurnCursorB = observerB.getFrameCursor();
  await expect(pageB.getByTestId("end-turn-btn")).toBeEnabled();
  await pageB.getByTestId("end-turn-btn").click();
  [frameA, frameB] = (await Promise.all([
    observerA.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameA.epoch && asStateUpdate(f).state.currentPlayerId === "player_0",
      20_000,
      endTurnCursorA,
    ),
    observerB.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameB.epoch && asStateUpdate(f).state.currentPlayerId === "player_0",
      20_000,
      endTurnCursorB,
    ),
  ])).map(asStateUpdate) as [StateUpdateFrame, StateUpdateFrame];

  // 4. Arythea moves onto the same hex and initiates PvP.
  for (let plays = 0; plays < 3; plays += 1) {
    if (extractMoveTargets(frameA.legal_actions).some((m) => m.target.q === meetingHex.q && m.target.r === meetingHex.r)) {
      break;
    }
    const next = await playSidewaysCard(pageA, observerA, observerB, frameA, "move");
    frameA = next.self;
    frameB = next.peer;
  }

  expect(
    extractMoveTargets(frameA.legal_actions).some((m) => m.target.q === meetingHex.q && m.target.r === meetingHex.r),
  ).toBe(true);
  ({ self: frameA, peer: frameB } = await clickHex(pageA, observerA, observerB, frameA.epoch, meetingHex));
  expect(findPlayer(frameA, "player_0").position).toEqual(meetingHex);

  await expect(pageA.getByTestId("pvp-initiation-prompt")).toBeVisible();
  const initiateBtn = pageA.getByTestId("pvp-initiate-player_1");
  await expect(initiateBtn).toBeVisible();

  const initCursorA = observerA.getFrameCursor();
  const initCursorB = observerB.getFrameCursor();
  await initiateBtn.click();
  [frameA, frameB] = (await Promise.all([
    observerA.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameA.epoch && asStateUpdate(f).state.pvpCombat?.phase === "defender_attendance",
      20_000,
      initCursorA,
    ),
    observerB.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameB.epoch && asStateUpdate(f).state.pvpCombat?.phase === "defender_attendance",
      20_000,
      initCursorB,
    ),
  ])).map(asStateUpdate) as [StateUpdateFrame, StateUpdateFrame];

  // 5. Defender Attendance modal on Tovak (pageB) + waiting copy on Arythea (pageA).
  await expect(pageB.getByTestId("pvp-attendance-modal")).toBeVisible();
  await expect(pageA.locator(".waiting-overlay__message")).toContainText("choose Defender Attendance");

  const attCursorA = observerA.getFrameCursor();
  const attCursorB = observerB.getFrameCursor();
  await pageB.getByTestId("pvp-attendance-partial").click();
  [frameA, frameB] = (await Promise.all([
    observerA.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameA.epoch && asStateUpdate(f).state.pvpCombat?.phase === "ranged_siege",
      20_000,
      attCursorA,
    ),
    observerB.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameB.epoch && asStateUpdate(f).state.pvpCombat?.phase === "ranged_siege",
      20_000,
      attCursorB,
    ),
  ])).map(asStateUpdate) as [StateUpdateFrame, StateUpdateFrame];

  // 6. Ranged & Siege phase banner & double pass -> Melee.
  await expect(pageA.getByTestId("pvp-phase-banner")).toContainText("Ranged & Siege");
  await expect(pageB.getByTestId("pvp-phase-banner")).toContainText("Ranged & Siege");

  const pageById = { player_0: pageA, player_1: pageB } as const;
  const observerById = { player_0: observerA, player_1: observerB } as const;
  const frameById = () => ({ player_0: frameA, player_1: frameB });

  const passCurrentActor = async () => {
    const activeId = frameA.state.currentPlayerId as "player_0" | "player_1";
    const activePage = pageById[activeId];
    const cA = observerA.getFrameCursor();
    const cB = observerB.getFrameCursor();
    await expect(activePage.getByTestId("end-turn-btn")).toBeEnabled();
    await activePage.getByTestId("end-turn-btn").click();
    [frameA, frameB] = (await Promise.all([
      observerA.waitForStateUpdate((f) => asStateUpdate(f).epoch > frameA.epoch, 20_000, cA),
      observerB.waitForStateUpdate((f) => asStateUpdate(f).epoch > frameB.epoch, 20_000, cB),
    ])).map(asStateUpdate) as [StateUpdateFrame, StateUpdateFrame];
  };

  await passCurrentActor();
  await expect(pageA.getByTestId("pvp-pass-counter")).toContainText("Passes: 1/2");
  await expect(pageB.getByTestId("pvp-pass-counter")).toContainText("Passes: 1/2");

  await passCurrentActor();
  expect(frameA.state.pvpCombat?.phase).toBe("melee");
  await expect(pageA.getByTestId("pvp-phase-banner")).toContainText("Melee");
  await expect(pageB.getByTestId("pvp-phase-banner")).toContainText("Melee");

  // 7. In Melee, active attacker plays sideways Attack cards, declares Attack, blocker finishes blocking.
  const attackerId = (frameA.state.pvpCombat?.currentAttackerId ?? frameA.state.currentPlayerId) as "player_0" | "player_1";
  const blockerId = attackerId === "player_0" ? "player_1" : "player_0";
  const attackerPage = pageById[attackerId];
  const blockerPage = pageById[blockerId];
  const attackerObs = observerById[attackerId];
  const blockerObs = observerById[blockerId];

  for (let plays = 0; plays < 2; plays += 1) {
    const activeFrame = frameById()[attackerId];
    if (extractSidewaysIndex(activeFrame.legal_actions, "attack") === null) {
      break;
    }
    const next = await playSidewaysCard(attackerPage, attackerObs, blockerObs, activeFrame, "attack");
    if (attackerId === "player_0") {
      frameA = next.self;
      frameB = next.peer;
    } else {
      frameB = next.self;
      frameA = next.peer;
    }
  }

  const attackPoints =
    findPlayer(frameById()[attackerId], attackerId).combatAccumulator?.attack.normal ?? 0;
  expect(attackPoints).toBeGreaterThanOrEqual(2);

  const declCursorA = observerA.getFrameCursor();
  const declCursorB = observerB.getFrameCursor();
  await expect(attackerPage.getByTestId("end-turn-btn")).toContainText("Declare Attack");
  await attackerPage.getByTestId("end-turn-btn").click();
  [frameA, frameB] = (await Promise.all([
    observerA.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameA.epoch && asStateUpdate(f).state.pvpCombat?.subPhase === "block",
      20_000,
      declCursorA,
    ),
    observerB.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameB.epoch && asStateUpdate(f).state.pvpCombat?.subPhase === "block",
      20_000,
      declCursorB,
    ),
  ])).map(asStateUpdate) as [StateUpdateFrame, StateUpdateFrame];

  await expect(pageA.getByTestId("pvp-pending-attack")).toBeVisible();
  await expect(pageB.getByTestId("pvp-pending-attack")).toBeVisible();
  await expect(pageA.getByTestId("pvp-attack-elements")).toBeVisible();
  await expect(pageB.getByTestId("pvp-attack-elements")).toBeVisible();

  // 8. Blocker finishes blocking -> Assign Damage panel & retreat highlight check.
  const blkCursorA = observerA.getFrameCursor();
  const blkCursorB = observerB.getFrameCursor();
  await expect(blockerPage.getByTestId("end-turn-btn")).toContainText("Finish Blocking");
  await blockerPage.getByTestId("end-turn-btn").click();
  [frameA, frameB] = (await Promise.all([
    observerA.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameA.epoch && asStateUpdate(f).state.pvpCombat?.subPhase === "assign_damage",
      20_000,
      blkCursorA,
    ),
    observerB.waitForStateUpdate(
      (f) => asStateUpdate(f).epoch > frameB.epoch && asStateUpdate(f).state.pvpCombat?.subPhase === "assign_damage",
      20_000,
      blkCursorB,
    ),
  ])).map(asStateUpdate) as [StateUpdateFrame, StateUpdateFrame];

  await expect(attackerPage.getByTestId("pvp-assign-damage-panel")).toBeVisible();
  await expect(attackerPage.getByTestId("pvp-remaining-damage")).toBeVisible();

  const retreatTargets = extractForceRetreatDestinations(frameById()[attackerId].legal_actions);
  expect(retreatTargets.length).toBeGreaterThan(0);
  const target = retreatTargets[0]!;
  await expect(attackerPage.getByTestId(`pvp-force-retreat-${target.q}-${target.r}`)).toBeVisible();

  await waitForBoardReady(attackerPage, frameById()[attackerId].epoch);
  const isHighlighted = await attackerPage.evaluate(({ q, r }) => {
    const board = window.__mkE2E__?.getBoardStatus();
    return board?.hexTargets.some((h) => h.q === q && h.r === r && h.isReachable) ?? false;
  }, target);
  expect(isHighlighted).toBe(true);

  const retResult = await clickHex(attackerPage, attackerObs, blockerObs, frameById()[attackerId].epoch, target);
  if (attackerId === "player_0") {
    frameA = retResult.self;
    frameB = retResult.peer;
  } else {
    frameB = retResult.self;
    frameA = retResult.peer;
  }

  expect(frameA.state.pvpCombat ?? null).toBeNull();
  expect(frameB.state.pvpCombat ?? null).toBeNull();
  for (const frame of [frameA, frameB]) {
    expect(findPlayer(frame, blockerId).position).toEqual(target);
    expect(findPlayer(frame, attackerId).position).toEqual(meetingHex);
  }
  const heroNameById = { player_0: "Arythea", player_1: "Tovak" } as const;
  const expectedToast = `PvP Victory: ${heroNameById[attackerId]} drove back ${heroNameById[blockerId]}`;
  await expect(pageA.getByTestId("turn-notification-toast")).toContainText(expectedToast);
  await expect(pageB.getByTestId("turn-notification-toast")).toContainText(expectedToast);

  for (const page of [pageA, pageB]) {
    const health = await page.evaluate(() => window.__mkE2E__?.getRendererHealth() ?? null);
    expect(health).not.toBeNull();
    expect(health?.glError === null || health?.glError === 0).toBe(true);
    expect(health?.placeholderTexturesDetected).toBe(0);
  }
});
