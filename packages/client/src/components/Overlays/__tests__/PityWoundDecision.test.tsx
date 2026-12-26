import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { GameContext } from "../../../contexts/GameContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import { PENDING_KIND_PITY_WOUND } from "../../../rust/types";
import type { LegalAction } from "../../../rust/generated";
import { PityWoundDecision } from "../PityWoundDecision";

const REMOVE_ACTION: LegalAction = { ResolvePityWound: { remove_wound: true } };
const KEEP_ACTION: LegalAction = { ResolvePityWound: { remove_wound: false } };

function renderWithPending(pendingKind: string | null, legalActions: LegalAction[]) {
  const player = createMinimalPlayer({
    id: "player_0",
    pending: pendingKind ? { kind: pendingKind, label: "Pity wound choice", options: [] } : null,
  });
  const state = createMinimalState({ players: [player] });
  const ctx = createMockGameContext(state, legalActions);

  return renderToStaticMarkup(
    <GameContext.Provider value={ctx}>
      <OverlayProvider>
        <PityWoundDecision />
      </OverlayProvider>
    </GameContext.Provider>
  );
}

describe("PityWoundDecision", () => {
  it("renders both remove and keep wound options when pity_wound_choice is active", () => {
    const html = renderWithPending(PENDING_KIND_PITY_WOUND, [REMOVE_ACTION, KEEP_ACTION]);
    expect(html).toContain("Pity: remove a Wound?");
    expect(html).toContain("Remove 1 Wound from deck");
    expect(html).toContain("Keep Wounds");
  });

  it("renders only available option when a single ResolvePityWound action is legal", () => {
    const html = renderWithPending(PENDING_KIND_PITY_WOUND, [KEEP_ACTION]);
    expect(html).toContain("Keep Wounds");
    expect(html).not.toContain("Remove 1 Wound from deck");
  });

  it("renders nothing when pending is pity_wound_choice but no ResolvePityWound action is legal", () => {
    const html = renderWithPending(PENDING_KIND_PITY_WOUND, []);
    expect(html).toBe("");
  });

  it("renders nothing when pending kind is not pity_wound_choice", () => {
    const html = renderWithPending("glade_wound_choice", [REMOVE_ACTION, KEEP_ACTION]);
    expect(html).toBe("");
  });

  it("dispatches the matching ResolvePityWound action when each plate is clicked", () => {
    const sendAction = mock(() => {});
    const player = createMinimalPlayer({
      id: "player_0",
      pending: { kind: PENDING_KIND_PITY_WOUND, label: "Pity wound choice", options: [] },
    });
    const state = createMinimalState({ players: [player] });
    const ctx = createMockGameContext(state, [REMOVE_ACTION, KEEP_ACTION], sendAction);
    const mounted = mountInDom(
      <GameContext.Provider value={ctx}>
        <OverlayProvider>
          <PityWoundDecision />
        </OverlayProvider>
      </GameContext.Provider>
    );

    try {
      const buttons = Array.from(mounted.container.querySelectorAll("button"));
      const removeBtn = buttons.find((b) => b.textContent?.includes("Remove 1 Wound from deck"));
      const keepBtn = buttons.find((b) => b.textContent?.includes("Keep Wounds"));
      expect(removeBtn).toBeDefined();
      expect(keepBtn).toBeDefined();

      act(() => {
        removeBtn!.click();
      });
      expect(sendAction).toHaveBeenCalledWith(REMOVE_ACTION);

      act(() => {
        keepBtn!.click();
      });
      expect(sendAction).toHaveBeenCalledWith(KEEP_ACTION);
      expect(sendAction).toHaveBeenCalledTimes(2);
    } finally {
      mounted.unmount();
    }
  });
});
