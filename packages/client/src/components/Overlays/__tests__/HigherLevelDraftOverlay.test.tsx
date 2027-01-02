import { describe, expect, it } from "bun:test";
import { UNIT_MAGIC_FAMILIARS } from "@mage-knight/shared";
import { renderToStaticMarkup } from "react-dom/server";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import {
  SKILL_NOROWAS_BONDS_OF_LOYALTY,
  type ClientHigherLevelDraftData,
  type ClientPlayer,
  type LegalAction,
} from "../../../rust/types";
import { HigherLevelDraftPanel } from "../HigherLevelDraftOverlay";

function makePlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return {
    id: "player_0",
    hero: "arythea",
    position: { q: 0, r: 0 },
    fame: 10,
    level: 3,
    reputation: 0,
    armor: 3,
    handLimit: 5,
    commandTokens: 2,
    hand: [],
    handCount: 5,
    deckCount: 11,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 2, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    factionTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: { normal: 0, ranged: 0, siege: 0, normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 }, rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 }, siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 } },
      block: 0,
      blockElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
    },
    selectedTactic: null,
    tacticFlipped: false,
    stolenManaDie: null,
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromhandThisTurn: false,
    isResting: false,
    knockedOut: false,
    isInteracting: false,
    reputationBonusAppliedThisTurn: false,
    roundOrderTokenFlipped: false,
    eliminated: false,
    pending: null,
    ...overrides,
  } as ClientPlayer;
}

const sampleDraft: ClientHigherLevelDraftData = {
  startingLevel: 3,
  influenceRemaining: 18,
  freeAasRemaining: 1,
  drawnAas: ["agility"],
  drawnUnits: ["peasants"],
  drawnUnitCosts: [4],
  drawnSpells: ["fireball"],
  drawnArtifacts: ["horn_of_wrath"],
};

describe("HigherLevelDraftPanel", () => {
  it("renders pool sections, counters, disabled Finish while free AA remains, and leftover Fame hint", () => {
    const actions: LegalAction[] = [
      { ResolveHigherLevelDraft: { action: { type: "claim_free_advanced_action", index: 0 } } },
      { ResolveHigherLevelDraft: { action: { type: "buy_unit", index: 0 } } },
      { ResolveHigherLevelDraft: { action: { type: "buy_spell", index: 0, use_crystal: false } } },
      { ResolveHigherLevelDraft: { action: { type: "buy_spell", index: 0, use_crystal: true } } },
      { ResolveHigherLevelDraft: { action: { type: "buy_artifact", index: 0 } } },
      { ResolveHigherLevelDraft: { action: { type: "buy_crystal", color: "red" } } },
      "Undo",
    ];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <HigherLevelDraftPanel
          draft={sampleDraft}
          player={makePlayer()}
          legalActions={actions}
          onAction={() => {}}
        />
      </OverlayProvider>
    );

    expect(html).toContain("Higher-Level Start Draft (Level 3)");
    expect(html).toContain("Influence:");
    expect(html).toContain("18");
    expect(html).toContain("Free AAs:");
    expect(html).toContain("Units:");
    expect(html).toContain('data-testid="draft-command-slots">Units: <strong>0 / 2</strong>');
    expect(html).toContain("Claim Free");
    expect(html).toContain("Recruit (4)");
    expect(html).toContain("Buy (9)");
    expect(html).toContain("Buy (7 + crystal)");
    expect(html).toContain("Buy (12)");
    expect(html).toContain('aria-label="Claim Free — Agility"');
    expect(html).toContain('aria-label="Recruit (4) — Peasants"');
    expect(html).toContain('aria-label="Buy (9) — Fireball"');
    expect(html).toContain('aria-label="Buy (7 + crystal) — Fireball"');
    expect(html).toContain('aria-label="Buy (12) — Horn of Wrath"');
    expect(html).toContain("Agility");
    expect(html).toContain("Peasants");
    expect(html).toContain("Fireball");
    expect(html).toContain("Horn of Wrath");
    expect(html).toContain('data-testid="draft-undo-btn"');
    expect(html).toContain("Finishing with unspent Influence grants +1 Fame.");
    expect(html).toContain('data-testid="draft-finish-btn" disabled=""');
  });

  it("enables Finish, hides Undo when unavailable, and hides leftover Fame hint when free AA and influence are 0", () => {
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <HigherLevelDraftPanel
          draft={{ ...sampleDraft, influenceRemaining: 0, freeAasRemaining: 0 }}
          player={makePlayer()}
          legalActions={[{ ResolveHigherLevelDraft: { action: { type: "finish" } } }]}
          onAction={() => {}}
        />
      </OverlayProvider>
    );

    expect(html).not.toContain("draft-undo-btn");
    expect(html).not.toContain("draft-leftover-fame-hint");
    expect(html).not.toContain('data-testid="draft-finish-btn" disabled=""');
  });

  it("includes the Bonds of Loyalty extra command slot in the draft command-slot total", () => {
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <HigherLevelDraftPanel
          draft={sampleDraft}
          player={makePlayer({
            hero: "norowas",
            commandTokens: 1,
            skills: [SKILL_NOROWAS_BONDS_OF_LOYALTY],
          })}
          legalActions={[{ ResolveHigherLevelDraft: { action: { type: "finish" } } }]}
          onAction={() => {}}
        />
      </OverlayProvider>
    );

    expect(html).toContain('data-testid="draft-command-slots">Units: <strong>0 / 2</strong>');
  });

  it("renders per-crystal recruit buttons for Magic Familiars and a disabled crystal hint when unaffordable", () => {
    const mfDraft: ClientHigherLevelDraftData = {
      ...sampleDraft,
      drawnUnits: [UNIT_MAGIC_FAMILIARS],
      drawnUnitCosts: [6],
    };
    const withCrystalsHtml = renderToStaticMarkup(
      <OverlayProvider>
        <HigherLevelDraftPanel
          draft={mfDraft}
          player={makePlayer({ crystals: { red: 1, blue: 1, green: 0, white: 0 } })}
          legalActions={[
            {
              ResolveHigherLevelDraft: {
                action: { type: "buy_unit", index: 0, mana_color: "red" },
              },
            },
            {
              ResolveHigherLevelDraft: {
                action: { type: "buy_unit", index: 0, mana_color: "blue" },
              },
            },
          ]}
          onAction={() => {}}
        />
      </OverlayProvider>
    );
    expect(withCrystalsHtml).toContain('aria-label="Recruit (6 + Red) — Magic Familiars"');
    expect(withCrystalsHtml).toContain('aria-label="Recruit (6 + Blue) — Magic Familiars"');

    const noCrystalsHtml = renderToStaticMarkup(
      <OverlayProvider>
        <HigherLevelDraftPanel
          draft={mfDraft}
          player={makePlayer({ crystals: { red: 0, blue: 0, green: 0, white: 0 } })}
          legalActions={[{ ResolveHigherLevelDraft: { action: { type: "finish" } } }]}
          onAction={() => {}}
        />
      </OverlayProvider>
    );
    expect(noCrystalsHtml).toContain('aria-label="Recruit (6 + crystal) — Magic Familiars" disabled=""');
  });
});
