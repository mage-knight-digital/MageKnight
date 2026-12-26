import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import {
  PENDING_KIND_DRAFTED_AA_DECK_INSERT,
  PENDING_KIND_INITIAL_AA_DRAFT,
  type ClientPlayer,
  type LegalAction,
} from "../../../rust/types";
import { DraftAtStartPanel } from "../DraftAtStartOverlay";

function makePlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return {
    id: "player_0",
    hero: "arythea",
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: [],
    handCount: 0,
    deckCount: 16,
    discardCount: 0,
    playArea: [],
    draftedAaCards: [],
    draftedAaCount: 0,
    units: [],
    attachedBanners: [],
    skills: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    manaTokens: [],
    keptEnemyTokens: [],
    factionTokens: [],
    movePoints: 0,
    influencePoints: 0,
    healingPoints: 0,
    combatAccumulator: {
      attack: {
        normal: 0,
        ranged: 0,
        siege: 0,
        normalElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        rangedElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
        siegeElements: { physical: 0, fire: 0, ice: 0, coldFire: 0 },
      },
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

describe("DraftAtStartPanel", () => {
  it("renders initial draft hand, pick counter, and secret set-aside cards", () => {
    const actions: LegalAction[] = [
      { ResolveInitialAaDraft: { selection_index: 0 } },
      { ResolveInitialAaDraft: { selection_index: 1 } },
      { ResolveInitialAaDraft: { selection_index: 2 } },
    ];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <DraftAtStartPanel
          mode={PENDING_KIND_INITIAL_AA_DRAFT}
          cardIds={["agility", "diplomacy", "intimidation"]}
          player={makePlayer({
            draftedAaCards: ["learning"],
            draftedAaCount: 1,
          })}
          legalActions={actions}
          onAction={() => {}}
        />
      </OverlayProvider>
    );

    expect(html).toContain("Drafting at the Start");
    expect(html).toContain("Pick 2 of 3");
    expect(html).toContain("Your Secret Set-Aside Cards (1)");
    expect(html).toContain("Agility");
    expect(html).toContain("Diplomacy");
    expect(html).toContain("Intimidation");
    expect(html).toContain("draft-card-option-0");
    expect(html).toContain("draft-card-option-2");
  });

  it("renders end-of-Day-round deck insertion options", () => {
    const actions: LegalAction[] = [
      { ResolveDraftedAaInsert: { selection_index: 0 } },
      { ResolveDraftedAaInsert: { selection_index: 1 } },
    ];
    const html = renderToStaticMarkup(
      <OverlayProvider>
        <DraftAtStartPanel
          mode={PENDING_KIND_DRAFTED_AA_DECK_INSERT}
          cardIds={["learning", "path_finding"]}
          player={makePlayer({
            draftedAaCards: ["learning", "path_finding"],
            draftedAaCount: 2,
          })}
          legalActions={actions}
          onAction={() => {}}
        />
      </OverlayProvider>
    );

    expect(html).toContain("Shuffle a Drafted Advanced Action Into Your Deck");
    expect(html).toContain("2 drafted cards remaining");
    expect(html).toContain("Learning");
    expect(html).toContain("Path Finding");
  });
});
