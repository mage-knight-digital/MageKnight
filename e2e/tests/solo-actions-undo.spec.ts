import { expect, test } from "../src/fixtures";
import { startSoloGame } from "../src/setupFlow";
import {
  isActionNamed,
  movePointsLocator,
  moveToAdjacentHex,
  playHandCardBasic,
  readPlayer,
  type StateUpdateFrame,
} from "../src/soloHelpers";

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
  await expect(movePointsLocator(page)).toHaveText("1000");

  // Play non-first original slot 3 (March Basic: +2 Move -> 1002).
  await playHandCardBasic(page, observer, startEpoch, 5, 3, "march");

  const postCardFrame = await observer.waitForStateUpdate(
    (frame) =>
      (frame as unknown as StateUpdateFrame).epoch > startEpoch &&
      readPlayer(frame).movePoints === 1002 &&
      readPlayer(frame).hand.length === 4,
  );
  const postCardEpoch = (postCardFrame as unknown as StateUpdateFrame).epoch;
  await expect(movePointsLocator(page)).toHaveText("1002");

  await moveToAdjacentHex(page, observer, postCardEpoch);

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
  await playHandCardBasic(page, observer, undoCardEpoch, 5, 3, "march");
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
