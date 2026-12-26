import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import type { LegalAction } from "../../../rust/types";
import { PityWoundDecisionPanel } from "../PityWoundDecision";

describe("PityWoundDecisionPanel", () => {
  it("renders both Remove 1 Wound and Keep Wounds buttons when both actions are legal", () => {
    const actions: LegalAction[] = [
      { ResolvePityWound: { remove_wound: true } },
      { ResolvePityWound: { remove_wound: false } },
    ];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PityWoundDecisionPanel legalActions={actions} onSelect={() => {}} />
      </OverlayProvider>
    );

    expect(html).toContain("Mercy for the Least Famous");
    expect(html).toContain("Remove 1 Wound");
    expect(html).toContain("Keep Wounds");
  });

  it("renders only Keep Wounds when remove_wound: true is absent from legalActions", () => {
    const actions: LegalAction[] = [{ ResolvePityWound: { remove_wound: false } }];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PityWoundDecisionPanel legalActions={actions} onSelect={() => {}} />
      </OverlayProvider>
    );

    expect(html).not.toContain("Remove 1 Wound");
    expect(html).toContain("Keep Wounds");
  });

  it("renders nothing when no ResolvePityWound actions are present", () => {
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <PityWoundDecisionPanel legalActions={["Undo"]} onSelect={() => {}} />
      </OverlayProvider>
    );

    expect(html).toBe("");
  });
});
