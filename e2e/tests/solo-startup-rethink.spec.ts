import { expect, test } from "../src/fixtures";
import { startSoloGame } from "../src/setupFlow";

interface PendingState {
  kind: string;
  selected?: number[];
}

interface PlayerSnapshot {
  hero: string;
  hand: string[];
  selectedTactic: string | null;
  pending: PendingState | null;
}

interface StateUpdateFrame {
  epoch: number;
  state: {
    round: number;
    timeOfDay: string;
    players: PlayerSnapshot[];
  };
  legal_actions: unknown[];
}

function asStateUpdate(frame: Record<string, unknown>): StateUpdateFrame {
  return frame as unknown as StateUpdateFrame;
}

function readPlayer(frame: Record<string, unknown>): PlayerSnapshot {
  const player = asStateUpdate(frame).state.players[0];
  if (!player) throw new Error("Expected player[0] in state_update");
  return player;
}

function isPlayCardAction(action: unknown): boolean {
  if (typeof action !== "object" || action === null) return false;
  return "PlayCardBasic" in action || "PlayCardPowered" in action || "PlayCardSideways" in action;
}

function findFirstBasicPlayableHandIndex(legalActions: unknown[]): number | null {
  for (const action of legalActions) {
    if (typeof action === "object" && action !== null && "PlayCardBasic" in action) {
      const payload = (action as { PlayCardBasic: { hand_index: number } }).PlayCardBasic;
      return payload.hand_index;
    }
  }
  return null;
}

test("S2: First Reconnaissance pre-intro Rethink blocks hand input, selects indexed card, confirms, and plays normally", async ({
  page,
  observer,
  entryUrl,
}) => {
  await startSoloGame(page, {
    entryUrl: entryUrl({ seed: 42 }),
    scenarioTitle: "First Reconnaissance",
    heroName: "Arythea",
  });

  // Semantic setup equivalence with ws_contract_fixture.rs (Arythea, seed 42, first_reconnaissance).
  const initialFrame = await observer.waitForStateUpdate((frame) => {
    const typed = asStateUpdate(frame);
    return typed.state.players.length === 1 && typed.legal_actions.length > 0;
  });
  const initial = asStateUpdate(initialFrame);
  expect(initial.state.round).toBe(1);
  expect(initial.state.timeOfDay).toBe("day");
  expect(initial.state.players[0]?.hero).toBe("arythea");
  expect(initial.state.players[0]?.pending).toBeNull();
  const offersRethink = initial.legal_actions.some(
    (action) =>
      typeof action === "object" &&
      action !== null &&
      "SelectTactic" in action &&
      (action as { SelectTactic: { tactic_id: string } }).SelectTactic.tactic_id === "rethink",
  );
  expect(offersRethink).toBe(true);

  const rethinkBtn = page.getByTestId("tactic-rethink");
  await expect(rethinkBtn).toBeVisible();

  const introBeforeClick = await page.evaluate(() => window.__mkE2E__?.getIntroStatus());
  expect(introBeforeClick?.isIntroComplete).toBe(false);
  await rethinkBtn.click();

  // TacticRow waits PICK_MS=500ms before sending SelectTactic.
  const pendingFrame = await observer.waitForStateUpdate((frame) => {
    const player = readPlayer(frame);
    return player.selectedTactic === "rethink" && player.pending?.kind === "rethink";
  });
  const pendingEpoch = asStateUpdate(pendingFrame).epoch;

  // Wait for UI_SETTLE_TOTAL_MS=1100ms until global intro finishes while Rethink stays open.
  await expect
    .poll(async () => page.evaluate(() => window.__mkE2E__?.getIntroStatus()))
    .toMatchObject({ phase: "complete", isIntroComplete: true, isBoardLoading: false });

  const rethinkOverlay = page.getByTestId("rethink-overlay");
  await expect(rethinkOverlay).toBeVisible();
  const dialog = rethinkOverlay.getByRole("dialog");
  await expect(dialog).toHaveAttribute("aria-modal", "true");

  const endTurnBtn = page.getByTestId("end-turn-btn");
  await expect(endTurnBtn).toBeVisible();
  await expect(endTurnBtn).toBeDisabled();

  // Attempt ordinary hand input while Rethink is open (no sleeps; bounded by subsequent SubsetSelect ack).
  const frameCursorBeforeBlockedClicks = observer.getFrameCursor();
  await page.mouse.click(640, 760);
  await expect(page.getByRole("button", { name: "Play the basic effect" })).toHaveCount(0);

  const card0 = page.getByTestId("rethink-card-0");
  await expect(card0).toBeVisible();
  await expect(card0).toHaveAttribute("data-hand-index", "0");
  const card0Label = await card0.getAttribute("aria-label");
  expect(card0Label).toMatch(/\(Card 1\)$/);

  await card0.click();
  const selectedFrame = await observer.waitForStateUpdate((frame) => {
    const typed = asStateUpdate(frame);
    return (
      typed.epoch > pendingEpoch &&
      typed.state.players[0]?.pending?.kind === "rethink" &&
      (typed.state.players[0]?.pending?.selected ?? []).includes(0)
    );
  });

  const framesDuringRethink = observer
    .getFrames()
    .filter((frame) => frame.seq >= frameCursorBeforeBlockedClicks);
  const leakedPlayCards = framesDuringRethink.filter(
    (frame) =>
      frame.direction === "sent" &&
      typeof frame.payload === "object" &&
      frame.payload !== null &&
      isPlayCardAction((frame.payload as Record<string, unknown>)["action"]),
  );
  expect(leakedPlayCards).toEqual([]);

  await expect(card0).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Swap 1 card" }).click();

  const afterConfirmEpoch = asStateUpdate(selectedFrame).epoch;
  const clearedFrame = await observer.waitForStateUpdate((frame) => {
    const typed = asStateUpdate(frame);
    return typed.epoch > afterConfirmEpoch && typed.state.players[0]?.pending === null;
  });
  const cleared = asStateUpdate(clearedFrame);
  await expect(rethinkOverlay).toBeHidden();

  // Complete an ordinary hand card play after Rethink clears.
  const playableIndex = findFirstBasicPlayableHandIndex(cleared.legal_actions);
  if (playableIndex === null) {
    throw new Error("Expected at least one PlayCardBasic action after Rethink confirmed");
  }

  await expect
    .poll(async () =>
      page.evaluate(
        (epoch) => {
          const hand = window.__mkE2E__?.getHandTargets();
          return Boolean(hand && hand.isActive && !hand.isSettling && hand.renderedEpoch === epoch);
        },
        cleared.epoch,
      ),
    )
    .toBe(true);

  const handTargets = await page.evaluate(() => window.__mkE2E__?.getHandTargets());
  const cardTarget = handTargets?.cards.find((card) => card.originalIndex === playableIndex);
  if (!cardTarget) {
    throw new Error(`Rendered hand missing playable card index ${playableIndex}`);
  }

  await page.mouse.move(cardTarget.viewportPoint.x, cardTarget.viewportPoint.y);
  await expect
    .poll(async () => page.evaluate(() => window.__mkE2E__?.getHandTargets().isSettling))
    .toBe(false);
  const refreshedTarget = await page.evaluate(
    (idx) => window.__mkE2E__?.getHandTargets().cards.find((card) => card.originalIndex === idx) ?? null,
    playableIndex,
  );
  const clickPt = refreshedTarget?.viewportPoint ?? cardTarget.viewportPoint;
  await page.mouse.click(clickPt.x, clickPt.y);

  const playBasicBtn = page.getByRole("button", { name: "Play the basic effect" });
  await expect(playBasicBtn).toBeVisible();
  const outboundCursor = observer.getFrameCursor();
  const outboundPromise = observer.waitForOutboundMessage(
    (msg) =>
      msg["type"] === "action" &&
      typeof msg["action"] === "object" &&
      msg["action"] !== null &&
      "PlayCardBasic" in msg["action"],
    20_000,
    outboundCursor,
  );
  await playBasicBtn.click();
  await outboundPromise;

  await observer.waitForStateUpdate((frame) => asStateUpdate(frame).epoch > cleared.epoch);
});
