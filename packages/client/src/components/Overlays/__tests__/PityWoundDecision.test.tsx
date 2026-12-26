import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { PENDING_KIND_PITY_WOUND } from "../../../rust/types";
import type { LegalAction } from "../../../rust/generated";
import { PityWoundDecision } from "../PityWoundDecision";

let mockPendingKind: string | null = PENDING_KIND_PITY_WOUND;
let mockLegalActions: LegalAction[] = [
  { ResolvePityWound: { remove_wound: true } },
  { ResolvePityWound: { remove_wound: false } },
];

mock.module("../../../hooks/useGame", () => ({
  useGame: () => ({
    sendAction: mock(() => {}),
    legalActions: mockLegalActions,
  }),
}));

mock.module("../../../hooks/useMyPlayer", () => ({
  useMyPlayer: () => (mockPendingKind ? { pending: { kind: mockPendingKind } } : { pending: null }),
}));

describe("PityWoundDecision", () => {
  it("renders both remove and keep wound options when pity_wound_choice is active", () => {
    mockPendingKind = PENDING_KIND_PITY_WOUND;
    mockLegalActions = [
      { ResolvePityWound: { remove_wound: true } },
      { ResolvePityWound: { remove_wound: false } },
    ];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PityWoundDecision />
      </OverlayProvider>
    );
    expect(html).toContain("Pity: remove a Wound?");
    expect(html).toContain("Remove 1 Wound from deck");
    expect(html).toContain("Keep Wounds");
  });

  it("renders nothing when pending kind is not pity_wound_choice", () => {
    mockPendingKind = "glade_wound_choice";
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PityWoundDecision />
      </OverlayProvider>
    );
    expect(html).toBe("");
  });
});
