import { expect, type Page } from "@playwright/test";
import type { NetworkObserver } from "./networkObserver";

export interface PendingState {
  kind: string;
  selected?: number[];
}

export interface PlayerSnapshot {
  hero: string;
  hand: string[];
  playArea: unknown[];
  movePoints: number;
  influencePoints: number;
  position: { q: number; r: number };
  selectedTactic: string | null;
  pending: PendingState | null;
}

export interface StateUpdateFrame {
  epoch: number;
  events?: unknown[];
  state: {
    round: number;
    timeOfDay: string;
    players: PlayerSnapshot[];
  };
  legal_actions: unknown[];
}

export function asStateUpdate(frame: Record<string, unknown>): StateUpdateFrame {
  return frame as unknown as StateUpdateFrame;
}

export function readPlayer(frame: Record<string, unknown>): PlayerSnapshot {
  const player = asStateUpdate(frame).state.players[0];
  if (!player) throw new Error("Expected player[0] in state_update");
  return player;
}

export function isActionNamed(action: unknown, key: string): boolean {
  if (action === key) return true;
  return typeof action === "object" && action !== null && key in action;
}

export function movePointsLocator(page: Page) {
  return page.locator(".turn-tally__entry").filter({ hasText: "Move" }).locator(".turn-tally__points");
}

export async function waitForHandReady(
  page: Page,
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

export async function playHandCardBasic(
  page: Page,
  observer: NetworkObserver,
  expectedEpoch: number,
  expectedCount: number,
  originalIndex: number,
  expectedCardId?: string,
): Promise<{ handIndex: number; cardId: string }> {
  const hand = await waitForHandReady(page, expectedEpoch, expectedCount);
  const target = hand.cards.find((card) => card.originalIndex === originalIndex);
  if (!target) {
    throw new Error(`Card slot ${originalIndex} not found in rendered hand`);
  }
  if (expectedCardId !== undefined) {
    expect(target.cardId).toBe(expectedCardId);
  }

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
  if (expectedCardId !== undefined) {
    expect(playPayload.card_id).toBe(expectedCardId);
  }
  return { handIndex: playPayload.hand_index, cardId: playPayload.card_id };
}

export async function moveToAdjacentHex(
  page: Page,
  observer: NetworkObserver,
  expectedEpoch: number,
): Promise<void> {
  // Wait for any card menu overlay to release and for PixiHexGrid's passive effect
  // to re-bind hex click handlers with isInteractionBlocked=false.
  await expect(page.locator(".app--overlay-active")).toHaveCount(0);
  await expect
    .poll(async () =>
      page.evaluate((epoch) => {
        const board = window.__mkE2E__?.getBoardStatus();
        return board && !board.isSettling && board.renderedEpoch === epoch
          ? board.hexTargets.some((hex) => hex.isAdjacent)
          : false;
      }, expectedEpoch),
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
}
