import { expect, test } from "../src/fixtures";
import { startSoloGame } from "../src/setupFlow";
import {
  isActionNamed,
  movePointsLocator,
  moveToAdjacentHex,
  playHandCardBasic,
  readPlayer,
  waitForHandReady,
  type StateUpdateFrame,
} from "../src/soloHelpers";
import { installWsDisconnectController } from "../src/wsDisconnectController";

function getMessageType(payload: unknown): string | null {
  if (typeof payload !== "object" || payload === null) return null;
  const typeValue = (payload as Record<string, unknown>)["type"];
  return typeof typeValue === "string" ? typeValue : null;
}

test("S3: local solo socket disconnect gates input and resumes the same mk-server session", async ({
  page,
  mkServer,
  observer,
  entryUrl,
}) => {
  const wsController = await installWsDisconnectController(page, mkServer.wsUrl, observer);
  try {
    const initialPid = mkServer.pid;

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

    // 1. Committed card play (slot 3 -> +2 Move -> 1002, 4 cards, epoch 1).
    await playHandCardBasic(page, observer, startEpoch, 5, 3, "march");
    const postCardFrame = await observer.waitForStateUpdate(
      (frame) =>
        (frame as unknown as StateUpdateFrame).epoch > startEpoch &&
        readPlayer(frame).movePoints === 1002 &&
        readPlayer(frame).hand.length === 4,
    );
    const postCardEpoch = (postCardFrame as unknown as StateUpdateFrame).epoch;
    expect(postCardEpoch).toBe(1);
    await expect(movePointsLocator(page)).toHaveText("1002");

    // 2. Reversible adjacent hex move (1002 -> 1000, hero off startPos, epoch 2).
    await moveToAdjacentHex(page, observer, postCardEpoch);
    const postMoveFrame = await observer.waitForStateUpdate(
      (frame) =>
        (frame as unknown as StateUpdateFrame).epoch > postCardEpoch &&
        readPlayer(frame).movePoints === 1000 &&
        readPlayer(frame).hand.length === 4,
    );
    const preDisconnectEpoch = (postMoveFrame as unknown as StateUpdateFrame).epoch;
    const preDisconnectHeroCoord = readPlayer(postMoveFrame).position;
    expect(preDisconnectEpoch).toBe(2);
    expect(preDisconnectHeroCoord).not.toEqual(startPos);
    await expect(movePointsLocator(page)).toHaveText("1000");

    const handBeforeDisconnect = await waitForHandReady(page, preDisconnectEpoch, 4);
    const remainingCard0 = handBeforeDisconnect.cards.find((card) => card.originalIndex === 0);
    if (!remainingCard0) {
      throw new Error("Expected remaining hand card slot 0 before disconnect");
    }
    const card0Point = remainingCard0.viewportPoint;

    const overlay = page.getByTestId("session-reconnecting-overlay");
    const endTurnBtn = page.getByTestId("end-turn-btn");
    const undoBtn = page.getByTestId("undo-btn");

    // 3. Drop both sides of connection #1 while holding connection #2 and its server snapshots.
    const disconnectCursor = observer.getFrameCursor();
    await wsController.disconnectBothSides({
      holdNextConnect: true,
      holdNextServerSnapshots: true,
    });

    await expect(overlay).toBeVisible();
    await expect(overlay).toContainText("Reconnecting to game server...");
    await expect(endTurnBtn).toBeDisabled();
    await expect(undoBtn).toBeDisabled();

    // Attempt ordinary undo shortcut and hand click while disconnected.
    await page.keyboard.press("ControlOrMeta+z");
    await page.mouse.click(card0Point.x, card0Point.y);
    await expect(page.getByRole("button", { name: "Play the basic effect" })).toHaveCount(0);

    // 4. Release connection #2 and verify credentialed resume_local_game without duplicate new_game.
    wsController.allowReconnect();
    await wsController.waitForResumeRequest(20_000);

    const framesSinceDisconnect = observer
      .getFrames()
      .filter((frame) => frame.seq >= disconnectCursor);
    const resumeFrame = framesSinceDisconnect.find(
      (frame) => frame.direction === "sent" && getMessageType(frame.payload) === "resume_local_game",
    );
    if (!resumeFrame) {
      throw new Error("Expected observer to record outbound resume_local_game frame");
    }

    const actionsBeforeResume = framesSinceDisconnect.filter(
      (frame) =>
        frame.seq < resumeFrame.seq &&
        frame.direction === "sent" &&
        getMessageType(frame.payload) === "action",
    );
    expect(actionsBeforeResume).toEqual([]);

    const newGameFrames = observer
      .getFrames()
      .filter((frame) => frame.direction === "sent" && getMessageType(frame.payload) === "new_game");
    expect(newGameFrames).toHaveLength(1);

    const resumeCheck = wsController.verifyResumeRequest(preDisconnectEpoch);
    expect(
      resumeCheck,
      `Resume verification failed (expected id fp=${resumeCheck.expectedSessionIdFingerprint}, actual id fp=${resumeCheck.actualSessionIdFingerprint}, expected token fp=${resumeCheck.expectedSessionTokenFingerprint}, actual token fp=${resumeCheck.actualSessionTokenFingerprint}, expectedEpoch=${resumeCheck.expectedEpoch}, actualLastEpoch=${resumeCheck.actualLastEpoch})`,
    ).toMatchObject({
      ok: true,
      hasCapturedSession: true,
      hasResumeRequest: true,
      sessionIdMatches: true,
      sessionTokenMatches: true,
      lastEpochMatches: true,
    });

    // 5. While connection #2 is open but server state_update is held, input must stay gated.
    await wsController.waitForHeldStateUpdate(20_000);
    await expect(overlay).toBeVisible();
    await expect(overlay).toContainText("Restoring game session...");
    await expect(endTurnBtn).toBeDisabled();
    await expect(undoBtn).toBeDisabled();

    await page.keyboard.press("ControlOrMeta+z");
    await page.mouse.click(card0Point.x, card0Point.y);
    await expect(page.getByRole("button", { name: "Play the basic effect" })).toHaveCount(0);

    // 6. Release buffered server frames in FIFO order and verify recovery + settled Pixi scene.
    const releaseCursor = observer.getFrameCursor();
    const actionsWhileGated = observer
      .getFrames()
      .filter(
        (frame) =>
          frame.seq >= disconnectCursor &&
          frame.seq < releaseCursor &&
          frame.direction === "sent" &&
          getMessageType(frame.payload) === "action",
      );
    expect(actionsWhileGated).toEqual([]);

    const releasedCount = wsController.releaseHeldServerFrames();
    expect(releasedCount).toBeGreaterThanOrEqual(1);

    const resumedFrame = await observer.waitForStateUpdate(
      (frame) => (frame as unknown as StateUpdateFrame).epoch === preDisconnectEpoch,
      20_000,
      releaseCursor,
    );
    const resumed = resumedFrame as unknown as StateUpdateFrame;
    expect(resumed.events ?? []).toEqual([]);
    const resumedPlayer = readPlayer(resumedFrame);
    expect(resumedPlayer.movePoints).toBe(1000);
    expect(resumedPlayer.hand).toHaveLength(4);
    expect(resumedPlayer.position).toEqual(preDisconnectHeroCoord);

    await expect(overlay).toHaveCount(0);
    await expect(movePointsLocator(page)).toHaveText("1000");

    await expect
      .poll(async () =>
        page.evaluate(
          ({ epoch, heroCoord }) => {
            const board = window.__mkE2E__?.getBoardStatus();
            const hand = window.__mkE2E__?.getHandTargets();
            const health = window.__mkE2E__?.getRendererHealth();
            return {
              boardReady: Boolean(
                board &&
                  !board.isSettling &&
                  board.renderedEpoch !== null &&
                  board.renderedEpoch >= epoch &&
                  board.heroCoord?.q === heroCoord.q &&
                  board.heroCoord?.r === heroCoord.r,
              ),
              handReady: Boolean(
                hand &&
                  hand.isActive &&
                  !hand.isSettling &&
                  hand.renderedEpoch !== null &&
                  hand.renderedEpoch >= epoch &&
                  hand.cards.length === 4,
              ),
              rendererClean: Boolean(
                health &&
                  (health.glError === null || health.glError === 0) &&
                  health.placeholderTexturesDetected === 0,
              ),
            };
          },
          { epoch: preDisconnectEpoch, heroCoord: preDisconnectHeroCoord },
        ),
      )
      .toEqual({ boardReady: true, handReady: true, rendererClean: true });

    // 7. Post-recovery real UI actions against the same mk-server PID.
    await playHandCardBasic(page, observer, preDisconnectEpoch, 4, 0, "march");
    const postRecoveryCardFrame = await observer.waitForStateUpdate(
      (frame) =>
        (frame as unknown as StateUpdateFrame).epoch > preDisconnectEpoch &&
        readPlayer(frame).movePoints === 1002 &&
        readPlayer(frame).hand.length === 3,
    );
    const postRecoveryCardEpoch = (postRecoveryCardFrame as unknown as StateUpdateFrame).epoch;
    expect(postRecoveryCardEpoch).toBe(3);
    await expect(movePointsLocator(page)).toHaveText("1002");

    await expect(endTurnBtn).toBeEnabled();
    const endTurnCursor = observer.getFrameCursor();
    const endTurnOutboundPromise = observer.waitForOutboundMessage(
      (msg) => msg["type"] === "action" && isActionNamed(msg["action"], "EndTurn"),
      20_000,
      endTurnCursor,
    );
    await endTurnBtn.click();
    await endTurnOutboundPromise;

    const postEndTurnFrame = await observer.waitForStateUpdate(
      (frame) => (frame as unknown as StateUpdateFrame).epoch > postRecoveryCardEpoch,
      20_000,
      endTurnCursor,
    );
    expect((postEndTurnFrame as unknown as StateUpdateFrame).epoch).toBe(4);
    expect(mkServer.pid).toBe(initialPid);
  } finally {
    await wsController.dispose();
  }
});
