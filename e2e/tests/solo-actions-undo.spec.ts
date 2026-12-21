import { expect, test } from "../src/fixtures";
import { startSoloGame } from "../src/setupFlow";

interface PlayerSnapshot {
  hand: string[];
  movePoints: number;
  position: { q: number; r: number };
  selectedTactic: string | null;
}

interface StateUpdateFrame {
  epoch: number;
  state: {
    players: PlayerSnapshot[];
  };
  legal_actions: unknown[];
}

function readPlayer(frame: Record<string, unknown>): PlayerSnapshot {
  const typed = frame as unknown as StateUpdateFrame;
  const player = typed.state.players[0];
  if (!player) throw new Error("Expected player[0] in state_update");
  return player;
}

function isActionNamed(action: unknown, key: string): boolean {
  if (action === key) return true;
  return typeof action === "object" && action !== null && key in action;
}

async function waitForHandReady(
  page: import("@playwright/test").Page,
  expectedEpoch: number,
  expectedCount: number,
) {
  await expect
    .poll(
      async () =>
        page.evaluate(
          ({ epoch, count }) => {
            const hand = window.__mkE2E__?.getHandTargets();
            if (!hand) return null;
            return {
              ok:
                hand.isActive &&
                !hand.isSettling &&
                hand.renderedEpoch === epoch &&
                hand.cards.length === count,
              hand,
            };
          },
          { epoch: expectedEpoch, count: expectedCount },
        ),
      { message: `Expected hand settled at epoch ${expectedEpoch} with ${expectedCount} cards` },
    )
    .toMatchObject({ ok: true });

  const snapshot = await page.evaluate(() => window.__mkE2E__?.getHandTargets());
  if (!snapshot) throw new Error("Missing __mkE2E__ hand targets");
  return snapshot;
}

async function playMarchBasicFromSlot(
  page: import("@playwright/test").Page,
  observer: import("../src/networkObserver").NetworkObserver,
  expectedEpoch: number,
  expectedCount: number,
  originalIndex: number,
) {
  const hand = await waitForHandReady(page, expectedEpoch, expectedCount);
  const target = hand.cards.find((card) => card.originalIndex === originalIndex);
  if (!target) {
    throw new Error(`Card slot ${originalIndex} not found in rendered hand`);
  }
  expect(target.cardId).toBe("march");

  await page.mouse.move(target.viewportPoint.x, target.viewportPoint.y);
  await expect
    .poll(async () =>
      page.evaluate(() => {
        const current = window.__mkE2E__?.getHandTargets();
        return current ? { hovered: current.hoveredIndex, settling: current.isSettling } : null;
      }),
    )
    .toEqual({ hovered: originalIndex, settling: false });

  const updatedHand = await page.evaluate(() => window.__mkE2E__?.getHandTargets());
  const clickCard = updatedHand?.cards.find((card) => card.originalIndex === originalIndex) ?? target;
  await page.mouse.click(clickCard.viewportPoint.x, clickCard.viewportPoint.y);

  const basicButton = page.getByRole("button", { name: "Play the basic effect" });
  await expect(basicButton).toBeVisible();
  const outboundCursor = observer.getFrameCursor();
  const outboundPromise = observer.waitForOutboundMessage(
    (msg) => msg["type"] === "action" && isActionNamed(msg["action"], "PlayCardBasic"),
    20_000,
    outboundCursor,
  );
  await basicButton.click();
  const outbound = await outboundPromise;
  const playPayload = (outbound["action"] as { PlayCardBasic: { hand_index: number; card_id: string } })
    .PlayCardBasic;
  expect(playPayload.hand_index).toBe(originalIndex);
  expect(playPayload.card_id).toBe("march");
}

test("S1: Wedge of Exploration card play, move, double undo epoch monotonicity, replay, and end turn", async ({
  page,
  observer,
  entryUrl,
}) => {
  await startSoloGame(page, {
    entryUrl: entryUrl({ seed: 42 }),
    scenarioTitle: "Wedge of Exploration",
    heroName: "Arythea",
  });

  const initialFrame = await observer.waitForStateUpdate((frame) => {
    const player = readPlayer(frame);
    return Array.isArray(player.hand) && player.hand.length === 5;
  });
  const initialPlayer = readPlayer(initialFrame);
  expect(initialPlayer.hand).toEqual(["march", "march", "march", "march", "march"]);
  expect(initialPlayer.movePoints).toBe(1000);
  expect(initialPlayer.selectedTactic).toBe("early_bird");
  const startPos = initialPlayer.position;
  const startEpoch = (initialFrame as unknown as StateUpdateFrame).epoch;

  await expect
    .poll(async () => page.evaluate(() => window.__mkE2E__?.getIntroStatus()))
    .toMatchObject({ phase: "complete", isIntroComplete: true, isBoardLoading: false });

  // Play non-first original slot 3 (March Basic: +2 Move -> 1002).
  await playMarchBasicFromSlot(page, observer, startEpoch, 5, 3);

  const postCardFrame = await observer.waitForStateUpdate(
    (frame) =>
      (frame as unknown as StateUpdateFrame).epoch > startEpoch &&
      readPlayer(frame).movePoints === 1002 &&
      readPlayer(frame).hand.length === 4,
  );
  const postCardEpoch = (postCardFrame as unknown as StateUpdateFrame).epoch;

  // Wait for UnifiedCardMenu's completion effect to release the overlay and for
  // PixiHexGrid's passive effect to re-bind hex click handlers with isInteractionBlocked=false.
  await expect(page.locator(".app--overlay-active")).toHaveCount(0);
  await expect
    .poll(async () =>
      page.evaluate((epoch) => {
        const board = window.__mkE2E__?.getBoardStatus();
        return board && !board.isSettling && board.renderedEpoch === epoch
          ? board.hexTargets.some((hex) => hex.isAdjacent)
          : false;
      }, postCardEpoch),
    )
    .toBe(true);
  const adjacentTarget = await page.evaluate(() =>
    window.__mkE2E__?.getBoardStatus().hexTargets.find((hex) => hex.isAdjacent) ?? null,
  );
  if (!adjacentTarget) throw new Error("Expected at least one adjacent hex target");

  const moveCursor = observer.getFrameCursor();
  const moveOutboundPromise = observer.waitForOutboundMessage(
    (msg) => msg["type"] === "action" && isActionNamed(msg["action"], "Move"),
    20_000,
    moveCursor,
  );
  await page.mouse.move(adjacentTarget.viewportPoint.x, adjacentTarget.viewportPoint.y);
  await page.mouse.click(adjacentTarget.viewportPoint.x, adjacentTarget.viewportPoint.y);
  await moveOutboundPromise;

  const postMoveFrame = await observer.waitForStateUpdate(
    (frame) =>
      (frame as unknown as StateUpdateFrame).epoch > postCardEpoch &&
      readPlayer(frame).movePoints === 1000 &&
      readPlayer(frame).hand.length === 4,
  );
  const postMoveEpoch = (postMoveFrame as unknown as StateUpdateFrame).epoch;
  const movedPos = readPlayer(postMoveFrame).position;
  expect(movedPos).not.toEqual(startPos);

  // Undo 1: Move -> back at post-card/pre-move state with monotonically incremented epoch.
  const undoButton = page.getByTestId("undo-btn");
  await expect(undoButton).toBeEnabled();
  await undoButton.click();

  const undoMoveFrame = await observer.waitForStateUpdate(
    (frame) =>
      (frame as unknown as StateUpdateFrame).epoch > postMoveEpoch &&
      readPlayer(frame).movePoints === 1002 &&
      readPlayer(frame).hand.length === 4,
  );
  const undoMoveEpoch = (undoMoveFrame as unknown as StateUpdateFrame).epoch;
  expect(readPlayer(undoMoveFrame).position).toEqual(startPos);
  expect(undoMoveEpoch).toBeGreaterThan(postMoveEpoch);

  // Undo 2: Card -> back at pre-card state with monotonically incremented epoch.
  await expect(undoButton).toBeEnabled();
  await undoButton.click();

  const undoCardFrame = await observer.waitForStateUpdate(
    (frame) =>
      (frame as unknown as StateUpdateFrame).epoch > undoMoveEpoch &&
      readPlayer(frame).movePoints === 1000 &&
      readPlayer(frame).hand.length === 5,
  );
  const undoCardEpoch = (undoCardFrame as unknown as StateUpdateFrame).epoch;
  expect(undoCardEpoch).toBeGreaterThan(undoMoveEpoch);

  // Replay card play and end turn.
  await playMarchBasicFromSlot(page, observer, undoCardEpoch, 5, 3);
  const replayCardFrame = await observer.waitForStateUpdate(
    (frame) =>
      (frame as unknown as StateUpdateFrame).epoch > undoCardEpoch &&
      readPlayer(frame).movePoints === 1002 &&
      readPlayer(frame).hand.length === 4,
  );
  const replayCardEpoch = (replayCardFrame as unknown as StateUpdateFrame).epoch;

  const endTurnBtn = page.getByTestId("end-turn-btn");
  await expect(endTurnBtn).toBeEnabled();
  const endTurnCursor = observer.getFrameCursor();
  const endTurnOutboundPromise = observer.waitForOutboundMessage(
    (msg) => msg["type"] === "action" && isActionNamed(msg["action"], "EndTurn"),
    20_000,
    endTurnCursor,
  );
  await endTurnBtn.click();
  await endTurnOutboundPromise;

  const postTurnFrame = await observer.waitForStateUpdate(
    (frame) => (frame as unknown as StateUpdateFrame).epoch > replayCardEpoch,
  );
  const postTurnEpoch = (postTurnFrame as unknown as StateUpdateFrame).epoch;
  expect(readPlayer(postTurnFrame).hand.length).toBeGreaterThan(0);

  await expect(page.locator(".app--overlay-active")).toHaveCount(0);
  await expect
    .poll(async () =>
      page.evaluate((epoch) => {
        const board = window.__mkE2E__?.getBoardStatus();
        const hand = window.__mkE2E__?.getHandTargets();
        return Boolean(
          board &&
            !board.isSettling &&
            board.renderedEpoch !== null &&
            board.renderedEpoch >= epoch &&
            hand &&
            hand.isActive &&
            !hand.isSettling &&
            hand.renderedEpoch !== null &&
            hand.renderedEpoch >= epoch &&
            hand.cards.length > 0,
        );
      }, postTurnEpoch),
    )
    .toBe(true);

  const postTurnHand = await page.evaluate(() => window.__mkE2E__?.getHandTargets() ?? null);
  const postTurnCard = postTurnHand?.cards[0];
  if (!postTurnCard) {
    throw new Error("Expected at least one rendered hand card after EndTurn");
  }
  await page.mouse.move(postTurnCard.viewportPoint.x, postTurnCard.viewportPoint.y);
  await expect
    .poll(async () => page.evaluate(() => window.__mkE2E__?.getHandTargets().isSettling))
    .toBe(false);
  const refreshedPostTurnCard = await page.evaluate(
    (idx) => window.__mkE2E__?.getHandTargets().cards.find((card) => card.originalIndex === idx) ?? null,
    postTurnCard.originalIndex,
  );
  const postTurnClickPt = refreshedPostTurnCard?.viewportPoint ?? postTurnCard.viewportPoint;
  await page.mouse.click(postTurnClickPt.x, postTurnClickPt.y);
  await expect(page.getByRole("button", { name: "Play the basic effect" })).toBeVisible();
});
