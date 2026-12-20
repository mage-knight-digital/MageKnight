import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { act } from "react";
import {
  HERO_ARYTHEA,
  HERO_TOVAK,
  TACTIC_EARLY_BIRD,
} from "@mage-knight/shared";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { GameView } from "../src/components/GameView";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import type { LegalAction } from "../src/rust";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0 as PROPOSER,
  TEST_PLAYER_1 as INVITEE,
} from "./helpers/clientStateFixtures";
import {
  createPixiDomHarness,
  spyMockPixiApplicationInit,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

const CITY_COORD = { q: 2, r: 0 } as const;
const PROPOSE: LegalAction = {
  ProposeCooperativeAssault: {
    hex_coord: CITY_COORD,
    invited_player_idxs: [1],
    distribution: [
      [0, 2],
      [1, 1],
    ],
  },
};
const ACCEPT: LegalAction = { RespondToCooperativeProposal: { accept: true } };
const DECLINE: LegalAction = { RespondToCooperativeProposal: { accept: false } };

describe("cooperative assault controls in the live game view", () => {
  it("lets the proposer open a proposal and the invitee answer it from GameView", async () => {
    const harness = createPixiDomHarness();
    const initSpy = spyMockPixiApplicationInit();
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load
    );
    const dispatched: LegalAction[] = [];

    const baseState = createMinimalState({
      currentPlayerId: PROPOSER,
      players: [
        createMinimalPlayer({
          id: PROPOSER,
          hero: HERO_ARYTHEA,
          selectedTactic: TACTIC_EARLY_BIRD,
        }),
        createMinimalPlayer({ id: INVITEE, hero: HERO_TOVAK, selectedTactic: TACTIC_EARLY_BIRD }),
      ],
      map: {
        hexes: { "2,0": createCityHexState({ coord: CITY_COORD }) },
        tiles: [],
        tileSlots: {},
      },
    });

    const renderGameView = async (
      state: typeof baseState,
      viewer: string,
      legalActions: LegalAction[]
    ) => {
      await act(async () => {
        harness.root.render(
          <GameContext.Provider
            value={createMockGameContext(
              { ...state, viewerPlayerId: viewer },
              legalActions,
              (action) => {
                dispatched.push(action);
              },
              { myPlayerId: viewer, epoch: 1 }
            )}
          >
            <AnimationDispatcherProvider>
              <GameIntroProvider initialComplete>
                <CinematicProvider>
                  <OverlayProvider>
                    <DebugDisplayProvider>
                      <PixiAppProvider>
                        <CardInteractionProvider>
                          <GameView />
                        </CardInteractionProvider>
                      </PixiAppProvider>
                    </DebugDisplayProvider>
                  </OverlayProvider>
                </CinematicProvider>
              </GameIntroProvider>
            </AnimationDispatcherProvider>
          </GameContext.Provider>
        );
      });
    };
    const click = async (testId: string) => {
      const button = harness.host.querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
      if (!button) throw new Error(`GameView did not render ${testId}`);
      await act(async () => button.click());
    };

    try {
      await renderGameView(baseState, PROPOSER, [PROPOSE, "EndTurn"]);
      const turnPlate = harness.host.querySelector('[aria-label="Your turn"]');
      expect(turnPlate).not.toBeNull();
      expect(turnPlate!.querySelector('[data-testid="coop-propose-open-btn"]')).not.toBeNull();
      await click("coop-propose-open-btn");
      await click("coop-propose-submit-btn");

      await renderGameView(
        {
          ...baseState,
          pendingCooperativeAssault: {
            initiatorId: PROPOSER,
            initiatorIdx: 0,
            hexCoord: CITY_COORD,
            invitedPlayerIds: [INVITEE],
            invitedPlayerIdxs: [1],
            distribution: [
              { playerId: PROPOSER, playerIdx: 0, enemyCount: 2 },
              { playerId: INVITEE, playerIdx: 1, enemyCount: 1 },
            ],
            acceptedPlayerIds: [],
            acceptedPlayerIdxs: [],
          },
        },
        INVITEE,
        [ACCEPT, DECLINE]
      );
      await click("coop-decline-btn");

      expect(dispatched).toEqual([PROPOSE, DECLINE]);
    } finally {
      try {
        await harness.cleanup();
      } finally {
        loadSpy.mockRestore();
        fetchSpy.mockRestore();
        initSpy.mockRestore();
      }
    }
  });
});
