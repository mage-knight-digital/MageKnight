import { expect, mock, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { ActionUpgradesPanel } from "../ActionUpgradesOverlay";
import { ACTION_UNDO, type LegalAction } from "../../../rust/types";

const PICK_AA_0: LegalAction = {
  ResolveActionUpgrades: { action: { type: "pick_advanced_action", aa_index: 0 } },
};
const SKIP: LegalAction = {
  ResolveActionUpgrades: { action: { type: "skip" } },
};
const THROW_0: LegalAction = {
  ResolveActionUpgrades: { action: { type: "throw_away_card", card_index: 0 } },
};

const BASE_STATE = {
  displayedAas: ["intimidate", "diplomacy"],
  remainingPickOrder: ["player_1", "player_0"],
  scores: [
    { playerId: "player_1", score: 5, fame: 10, level: 1, levelBonus: 0 },
    { playerId: "player_0", score: 17, fame: 20, level: 3, levelBonus: 6 },
  ],
};

test("renders scoreboard, selectable AA pick, non-matching AA disabled, and Skip", () => {
  const html = renderToStaticMarkup(
    <OverlayProvider>
      <ActionUpgradesPanel
        actionUpgrades={BASE_STATE}
        prompt={{
          phase: "select_new_aa",
          throwableCards: ["rage", "march"],
        }}
        viewerPlayerId="player_1"
        legalActions={[PICK_AA_0, SKIP]}
        onAction={mock(() => {})}
      />
    </OverlayProvider>
  );

  expect(html).toContain("action-upgrades-scoreboard");
  expect(html).toContain("Player 1");
  expect(html).toContain("(You)");
  expect(html).toContain("+6");
  expect(html).toContain("data-testid=\"action-upgrades-pick-0\"");
  expect(html).toContain("No Match");
  expect(html).toContain("data-testid=\"action-upgrades-skip\"");
});

test("renders throw-away matching highlights and Back (Undo) during select_throw_away_card", () => {
  const html = renderToStaticMarkup(
    <OverlayProvider>
      <ActionUpgradesPanel
        actionUpgrades={BASE_STATE}
        prompt={{
          phase: "select_throw_away_card",
          throwableCards: ["rage", "march"],
          selectedAaIndex: 0,
        }}
        viewerPlayerId="player_1"
        legalActions={[THROW_0, ACTION_UNDO]}
        onAction={mock(() => {})}
      />
    </OverlayProvider>
  );

  expect(html).toContain("is-match");
  expect(html).toContain("is-dimmed");
  expect(html).toContain("data-testid=\"action-upgrades-throw-0\"");
  expect(html).toContain("Not Eligible");
  expect(html).toContain("data-testid=\"action-upgrades-back\"");
  expect(html).not.toContain("data-testid=\"action-upgrades-skip\"");
});
