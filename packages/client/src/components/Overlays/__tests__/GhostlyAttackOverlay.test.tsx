import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COMBAT_PHASE_ASSIGN_DAMAGE,
  COMBAT_PHASE_ATTACK,
  COMBAT_PHASE_RANGED_SIEGE,
} from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "../../../contexts/GameContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import {
  GHOSTLY_ATTACK_FULL_TURN,
  GHOSTLY_ATTACK_LIMITED,
  type LegalAction,
} from "../../../rust/types";
import { formatAction } from "../../../utils/formatAction";
import { mountInDom } from "../../../../__tests__/helpers/domTestHarness";
import { CombatPhaseTrack } from "../../Combat/CombatPhaseTrack";
import { resolveCombatSealState } from "../../TurnActions/TurnActions";
import { GhostlyAttackOverlay } from "../GhostlyAttackOverlay";

function makeGameContext(
  legalActions: LegalAction[],
  sendAction: (action: LegalAction, epoch: number) => void = () => {}
): GameContextValue {
  return {
    legalActions,
    sendAction,
    epoch: 9,
  } as unknown as GameContextValue;
}

describe("GhostlyAttackOverlay & combat UI", () => {
  it("renders both Full Turn and Limited Combat choices and dispatches the selected action", () => {
    const fullTurn: LegalAction = {
      ResolveGhostlyAttack: { decision: GHOSTLY_ATTACK_FULL_TURN },
    };
    const limited: LegalAction = {
      ResolveGhostlyAttack: { decision: GHOSTLY_ATTACK_LIMITED },
    };
    const sent: Array<{ action: LegalAction; epoch: number }> = [];
    const dom = mountInDom(
      <OverlayProvider>
        <GameContext.Provider
          value={makeGameContext([fullTurn, limited], (action, epoch) => {
            sent.push({ action, epoch });
          })}
        >
          <GhostlyAttackOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );
    try {
      expect(dom.container.textContent).toContain("A Ghostly Attack intercepts you.");
      expect(dom.container.textContent).toContain("Attend Fully (Full Turn)");
      expect(dom.container.textContent).toContain("Limited Combat");
      const limitedBtn = Array.from(dom.container.querySelectorAll("button")).find((btn) =>
        btn.textContent?.includes("Limited Combat")
      );
      expect(limitedBtn).toBeDefined();
      limitedBtn?.click();
      expect(sent).toEqual([{ action: limited, epoch: 9 }]);
    } finally {
      dom.unmount();
    }
  });

  it("renders only Limited Combat when the Round Order token is already flipped", () => {
    const limited: LegalAction = {
      ResolveGhostlyAttack: { decision: GHOSTLY_ATTACK_LIMITED },
    };
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={makeGameContext([limited])}>
          <GhostlyAttackOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );
    expect(html).not.toContain("Attend Fully (Full Turn)");
    expect(html).toContain("Limited Combat");
  });

  it("renders nothing when no ResolveGhostlyAttack actions are legal", () => {
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider value={makeGameContext(["EndTurn"])}>
          <GhostlyAttackOverlay />
        </GameContext.Provider>
      </OverlayProvider>
    );
    expect(html).toBe("");
  });

  it("formats ResolveGhostlyAttack labels, omits Attack phase on the track, and ends combat after AssignDamage", () => {
    expect(
      formatAction({ ResolveGhostlyAttack: { decision: GHOSTLY_ATTACK_FULL_TURN } })
    ).toBe("Attend Fully (Full Turn)");
    expect(
      formatAction({ ResolveGhostlyAttack: { decision: GHOSTLY_ATTACK_LIMITED } })
    ).toBe("Limited Combat");

    const normalTrack = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_RANGED_SIEGE} />
    );
    expect(normalTrack).toContain("Attack");

    const ghostlyTrack = renderToStaticMarkup(
      <CombatPhaseTrack phase={COMBAT_PHASE_ASSIGN_DAMAGE} isGhostlyAttack />
    );
    expect(ghostlyTrack).not.toContain("</span>Attack</li>");
    expect(ghostlyTrack).toContain("</span>Damage</li>");

    const normalSeal = resolveCombatSealState(
      COMBAT_PHASE_ASSIGN_DAMAGE,
      ["EndCombatPhase"],
      true,
      false,
      false
    );
    expect(normalSeal.label).toBe("On to attack");

    const ghostlySeal = resolveCombatSealState(
      COMBAT_PHASE_ASSIGN_DAMAGE,
      ["EndCombatPhase"],
      true,
      false,
      true
    );
    expect(ghostlySeal.label).toBe("End combat");
    const attackSeal = resolveCombatSealState(COMBAT_PHASE_ATTACK, ["EndCombatPhase"], true);
    expect(ghostlySeal.title).toBe(attackSeal.title);
  });
});
