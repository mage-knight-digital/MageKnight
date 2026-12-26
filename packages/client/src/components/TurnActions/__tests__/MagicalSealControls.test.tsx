import { describe, expect, it, mock } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { MANA_GOLD, MANA_RED } from "@mage-knight/shared";
import { extractMagicalSealActions } from "../../../rust/legalActionUtils";
import type { MagicalSeal } from "../../../rust/generated";
import type { LegalAction } from "../../../rust/types";
import { formatAction } from "../../../utils/formatAction";
import { MagicalSealControls } from "../MagicalSealControls";

describe("MagicalSealControls", () => {
  const seals: MagicalSeal[] = [
    { row: 2, threshold: 3, color: MANA_GOLD },
    { row: 3, threshold: 8, color: MANA_RED },
  ];
  const actions: LegalAction[] = [
    "EndTurn",
    { RemoveMagicalSeal: { row: 2, mana_color: MANA_GOLD } },
    { RemoveMagicalSeal: { row: 2, mana_color: MANA_RED } },
  ];

  it("extracts and formats RemoveMagicalSeal legal actions", () => {
    const extracted = extractMagicalSealActions(actions);
    expect(extracted).toHaveLength(2);
    expect(extracted[0]).toMatchObject({ row: 2, manaColor: MANA_GOLD });
    expect(extracted[1]).toMatchObject({ row: 2, manaColor: MANA_RED });
    expect(formatAction(actions[1]!)).toBe("Break row 2 seal (Gold mana)");
  });

  it("renders inline seal-breaking controls with active cap tooltip", () => {
    const html = renderToStaticMarkup(
      <MagicalSealControls
        magicalSeals={seals}
        legalActions={actions}
        epoch={4}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toContain("magical-seal-controls");
    expect(html).toContain("break-seal-2-gold");
    expect(html).toContain("break-seal-2-red");
    expect(html).toContain("currently capped at 2 Fame");
  });

  it("renders nothing when no RemoveMagicalSeal action is legal", () => {
    const html = renderToStaticMarkup(
      <MagicalSealControls
        magicalSeals={seals}
        legalActions={["EndTurn"]}
        epoch={4}
        onDispatch={mock(() => {})}
      />
    );
    expect(html).toBe("");
  });
});
