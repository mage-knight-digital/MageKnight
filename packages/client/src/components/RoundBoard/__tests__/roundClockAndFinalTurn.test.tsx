import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_MARCH,
  CARD_WOUND,
  HERO_ARYTHEA,
  HERO_NOROWAS,
  MANA_BLUE,
  TACTIC_EARLY_BIRD,
  TACTIC_GREAT_START,
  TERRAIN_PLAINS,
  TIME_OF_DAY_DAY,
} from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
} from "../../../../__tests__/helpers/clientStateFixtures";
import { AnimationDispatcherProvider } from "../../../contexts/AnimationDispatcherContext";
import { GameContext } from "../../../contexts/GameContext";
import { GameIntroProvider } from "../../../contexts/GameIntroContext";
import { OverlayProvider } from "../../../contexts/OverlayContext";
import { type ClientGameState, type LegalAction } from "../../../rust/types";
import { RestCompletionOverlay } from "../../Overlays/RestCompletionOverlay";
import { resolveTurnSealState, TurnActions } from "../../TurnActions/TurnActions";
import { HotkeyHelp } from "../HotkeyHelp";
import { RoundBoard } from "../RoundBoard";

function renderRoundBoard(state: ClientGameState, actions: LegalAction[] = []): string {
  const ctx = createMockGameContext(state, actions);
  return renderToStaticMarkup(
    <AnimationDispatcherProvider>
      <GameContext.Provider value={ctx}>
        <GameIntroProvider initialComplete>
          <RoundBoard />
        </GameIntroProvider>
      </GameContext.Provider>
    </AnimationDispatcherProvider>,
  );
}

describe("Wave 3 Rank #1 & #5: RoundBoard clock, Final Turn banner, Map Standing, Rest clarity, and Terrain Key", () => {
  it("displays Dummy Player deck clock, low-deck warning, tactic badge, and Final Turn banner", () => {
    const state = createMinimalState({
      round: 2,
      timeOfDay: TIME_OF_DAY_DAY,
      endOfRoundAnnouncedBy: "__dummy__",
      dummyPlayer: {
        hero: HERO_NOROWAS,
        deckCount: 2,
        discardCount: 14,
        tacticId: TACTIC_GREAT_START,
      },
    });

    const html = renderRoundBoard(state);
    expect(html).toContain('data-testid="round-board-final-turn"');
    expect(html).toContain("Final turn of the round");
    expect(html).toContain("Dummy Norowas ended the round");
    expect(html).toContain('data-testid="round-board-dummy-clock"');
    expect(html).toContain('data-low-deck="true"');
    expect(html).toContain("Deck 2");
    expect(html).toContain("Used 14");
    expect(html).toContain('data-testid="round-board-dummy-tactic"');
    expect(html).toContain("#5 Great Start");
  });

  it("shows 'Deck empty' when Dummy Player has 0 cards remaining and hides Final Turn banner once game ends", () => {
    const state = createMinimalState({
      gameEnded: true,
      endOfRoundAnnouncedBy: "__dummy__",
      dummyPlayer: {
        hero: HERO_NOROWAS,
        deckCount: 0,
        discardCount: 16,
        tacticId: TACTIC_EARLY_BIRD,
      },
    });

    const html = renderRoundBoard(state);
    expect(html).toContain("Deck empty");
    expect(html).not.toContain('data-testid="round-board-final-turn"');
  });

  it("deduplicates 2-hex Megapolis cities and counts owned Keeps in Map Standing", () => {
    const baseState = createMinimalState();
    const state: ClientGameState = {
      ...baseState,
      map: {
        ...baseState.map,
        hexes: {
          "2,0": {
            coord: { q: 2, r: 0 },
            tileId: "core_6_blue_city",
            terrain: TERRAIN_PLAINS,
            site: {
              siteType: "city",
              owner: "player_0",
              isConquered: true,
              isBurned: false,
              cityColor: MANA_BLUE,
              mineColor: null,
              cityLevel: 5,
              partnerCoord: { q: 3, r: 0 },
            },
            rampagingEnemies: [],
            enemies: [],
            ruinsToken: null,
            shieldTokens: ["player_0"],
          },
          "3,0": {
            coord: { q: 3, r: 0 },
            tileId: "core_6_blue_city",
            terrain: TERRAIN_PLAINS,
            site: {
              siteType: "city",
              owner: "player_0",
              isConquered: true,
              isBurned: false,
              cityColor: MANA_BLUE,
              mineColor: null,
              cityLevel: 5,
              partnerCoord: { q: 2, r: 0 },
            },
            rampagingEnemies: [],
            enemies: [],
            ruinsToken: null,
            shieldTokens: ["player_0"],
          },
          "1,0": {
            coord: { q: 1, r: 0 },
            tileId: "countryside_1",
            terrain: TERRAIN_PLAINS,
            site: {
              siteType: "keep",
              owner: "player_0",
              isConquered: true,
              isBurned: false,
              cityColor: null,
              mineColor: null,
            },
            rampagingEnemies: [],
            enemies: [],
            ruinsToken: null,
            shieldTokens: ["player_0"],
          },
        },
      },
    };

    const html = renderRoundBoard(state);
    expect(html).toContain('data-testid="round-board-map-standing"');
    expect(html).toContain("Cities");
    expect(html).toContain("1 / 1");
    expect(html).toContain("Keeps");
  });

  it("relables TurnActions seal to 'End Final Turn', labels Slow Recovery vs Rest, and explains Announce End of Round", () => {
    const finalTurnSeal = resolveTurnSealState(
      {
        canEndTurn: true,
        canForfeitTurn: false,
        canAnnounceEndOfRound: false,
        canDeclareRest: false,
        canUndo: false,
        canActivateTactic: false,
        canEndCombatPhase: false,
        canEndMovement: false,
        endTurnAction: "EndTurn",
      },
      true,
      true,
      false,
      true,
    );
    expect(finalTurnSeal.label).toBe("End Final Turn");

    const slowRecoveryPlayer = createMinimalPlayer({
      hero: HERO_ARYTHEA,
      selectedTactic: TACTIC_EARLY_BIRD,
      hand: [CARD_WOUND, CARD_WOUND],
    });
    const state = createMinimalState({
      players: [slowRecoveryPlayer],
      endOfRoundAnnouncedBy: "__dummy__",
    });
    const ctx = createMockGameContext(state, ["EndTurn", "DeclareRest", "AnnounceEndOfRound"]);
    const html = renderToStaticMarkup(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <GameContext.Provider value={ctx}>
            <TurnActions />
          </GameContext.Provider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>,
    );
    expect(html).toContain("End Final Turn");
    expect(html).toContain("Slow Recovery");
    expect(html).toContain('data-testid="announce-end-of-round-detail"');
    expect(html).toContain("Your deck is empty. Other players get one final turn before the round ends.");
  });

  it("frames Standard Rest vs Slow Recovery distinctly in RestCompletionOverlay", () => {
    const standardPlayer = createMinimalPlayer({
      isResting: true,
      hand: [CARD_MARCH, CARD_WOUND],
      pending: null,
    });
    const standardHtml = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({ players: [standardPlayer] }),
            [{ CompleteRest: { discard_hand_index: 0 } }],
          )}
        >
          <RestCompletionOverlay />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    expect(standardHtml).toContain("Standard Rest: discard one card");
    expect(standardHtml).toContain("your 1 Wound");

    const slowPlayer = createMinimalPlayer({
      isResting: true,
      hand: [CARD_WOUND, CARD_WOUND],
      pending: null,
    });
    const slowHtml = renderToStaticMarkup(
      <OverlayProvider>
        <GameContext.Provider
          value={createMockGameContext(
            createMinimalState({ players: [slowPlayer] }),
            [{ CompleteRest: { discard_hand_index: 0 } }],
          )}
        >
          <RestCompletionOverlay />
        </GameContext.Provider>
      </OverlayProvider>,
    );
    expect(slowHtml).toContain("Slow Recovery: discard one Wound");
  });

  it("includes the canonical Day / Night Terrain Move Costs key inside HotkeyHelp", () => {
    const html = renderToStaticMarkup(<HotkeyHelp isOpen onClose={() => {}} />);
    expect(html).toContain('data-testid="hotkey-terrain-costs"');
    expect(html).toContain("Terrain Move Costs");
    expect(html).toContain("Plains");
    expect(html).toContain("Forest");
    expect(html).toContain("Desert");
    expect(html).toContain("Impassable");
    expect(html).toContain("Explore a new map tile: 2 Move");
  });
});
