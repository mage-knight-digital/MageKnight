import { describe, expect, it, spyOn } from "bun:test";
import { Assets, Texture } from "pixi.js";
import { act } from "react";
import {
  HERO_ARYTHEA,
  HERO_GOLDYX,
  HERO_TOVAK,
  TACTIC_EARLY_BIRD,
} from "@mage-knight/shared";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { GameView } from "../src/components/GameView";
import {
  VolkareCoopOverlay,
  buildVolkareCoopModel,
} from "../src/components/Overlays/VolkareCoopOverlay";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { CinematicProvider } from "../src/contexts/CinematicContext";
import { DebugDisplayProvider } from "../src/contexts/DebugDisplayContext";
import { GameContext } from "../src/contexts/GameContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import { PixiAppProvider } from "../src/contexts/PixiAppContext";
import {
  ACTION_CANCEL_VOLKARE_COOP,
  ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
  ACTION_PROPOSE_COOPERATIVE_ASSAULT,
  ACTION_PROPOSE_VOLKARE_COOP,
  ACTION_RESPOND_TO_VOLKARE_COOP,
  VOLKARE_COOP_MODE_ASSAULT,
  VOLKARE_COOP_MODE_DEFENSE,
  VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
  VOLKARE_COOP_PHASE_PROPOSING,
  type ClientGameState,
  type ClientVolkareCoopState,
  type LegalAction,
} from "../src/rust/types";
import {
  createCityHexState,
  createCombatState,
  createMinimalPlayer,
  createMinimalState,
  createMockGameContext,
  TEST_PLAYER_0,
  TEST_PLAYER_1,
  TEST_PLAYER_2,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  createPixiDomHarness,
  spyMockPixiApplicationInit,
  stubAtlasFetch,
} from "./helpers/pixiDomHarness";

const VOLKARE_COORD = { q: 1, r: 0 } as const;
const CITY_COORD = { q: 2, r: 0 } as const;

const PROPOSE_SPLIT_A: LegalAction = {
  [ACTION_PROPOSE_VOLKARE_COOP]: {
    invited_player_idxs: [1],
    distribution: [
      { playerIdx: 0, eliteCount: 1, commonCount: 1 },
      { playerIdx: 1, eliteCount: 1, commonCount: 2 },
    ],
  },
};

const PROPOSE_SPLIT_B: LegalAction = {
  [ACTION_PROPOSE_VOLKARE_COOP]: {
    invited_player_idxs: [1],
    distribution: [
      { playerIdx: 0, eliteCount: 2, commonCount: 0 },
      { playerIdx: 1, eliteCount: 0, commonCount: 3 },
    ],
  },
};

const ACCEPT_VOLKARE: LegalAction = {
  [ACTION_RESPOND_TO_VOLKARE_COOP]: { accept: true },
};

const DECLINE_VOLKARE: LegalAction = {
  [ACTION_RESPOND_TO_VOLKARE_COOP]: { accept: false },
};

function makeTwoPlayerState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return createMinimalState({
    currentPlayerId: TEST_PLAYER_0,
    viewerPlayerId: TEST_PLAYER_0,
    players: [
      createMinimalPlayer({
        id: TEST_PLAYER_0,
        hero: HERO_ARYTHEA,
        selectedTactic: TACTIC_EARLY_BIRD,
      }),
      createMinimalPlayer({
        id: TEST_PLAYER_1,
        hero: HERO_TOVAK,
        selectedTactic: TACTIC_EARLY_BIRD,
      }),
    ],
    ...overrides,
  });
}

function makeVolkareCoopState(
  overrides: Partial<ClientVolkareCoopState> = {},
): ClientVolkareCoopState {
  return {
    mode: VOLKARE_COOP_MODE_ASSAULT,
    phase: VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
    volkareCoord: VOLKARE_COORD,
    proposerId: TEST_PLAYER_0,
    proposerIdx: 0,
    eligibleDefenderIds: [],
    invitedPlayerIds: [TEST_PLAYER_1],
    distribution: [
      { playerIdx: 0, eliteCount: 1, commonCount: 1 },
      { playerIdx: 1, eliteCount: 1, commonCount: 2 },
    ],
    acceptedPlayerIds: [],
    participants: [],
    ...overrides,
  };
}

describe("VolkareCoopOverlay cooperative assault proposal", () => {
  it("renders a launcher and proposal dialog to dispatch ProposeVolkareCoop when pendingVolkareCoop is undefined", () => {
    const dispatched: Array<{ action: LegalAction; epoch: number | undefined }> = [];
    const state = makeTwoPlayerState();

    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          state,
          [PROPOSE_SPLIT_A, PROPOSE_SPLIT_B, "EndTurn"],
          (action, epoch) => {
            dispatched.push({ action, epoch });
          },
          { myPlayerId: TEST_PLAYER_0, epoch: 7 },
        )}
      >
        <OverlayProvider>
          <VolkareCoopOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );

    try {
      expect(dom.queryButton("volkare-coop-propose-open-btn")).not.toBeNull();
      expect(dom.query('[data-testid="volkare-coop-propose-overlay"]')).toBeNull();

      dom.clickButton("volkare-coop-propose-open-btn");
      expect(dom.query('[data-testid="volkare-coop-propose-overlay"]')).not.toBeNull();
      expect(dom.container.textContent).toContain("Propose Assault: Volkare");
      expect(dom.container.textContent).toContain("2 Elite, 3 Common");
      expect(dom.container.textContent).toContain("Arythea (You): 1E / 1C · Tovak: 1E / 2C");
      expect(dom.container.textContent).toContain("Arythea (You): 2E / 0C · Tovak: 0E / 3C");

      // Closing with "Not yet" does not dispatch
      dom.clickButton("volkare-coop-propose-close-btn");
      expect(dom.query('[data-testid="volkare-coop-propose-overlay"]')).toBeNull();
      expect(dispatched).toEqual([]);

      // Reopen and dismiss with Escape
      dom.clickButton("volkare-coop-propose-open-btn");
      expect(dom.query('[data-testid="volkare-coop-propose-overlay"]')).not.toBeNull();
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape" }),
        );
      });
      expect(dom.query('[data-testid="volkare-coop-propose-overlay"]')).toBeNull();
      expect(dispatched).toEqual([]);

      // Reopen, select split B, and submit
      dom.clickButton("volkare-coop-propose-open-btn");
      dom.clickButton("volkare-coop-distribution-option-1");
      dom.clickButton("volkare-coop-propose-submit-btn");

      expect(dispatched).toEqual([{ action: PROPOSE_SPLIT_B, epoch: 7 }]);

      // Advancing epoch closes the proposal dialog automatically
      dom.render(
        <GameContext.Provider
          value={createMockGameContext(
            state,
            [PROPOSE_SPLIT_A, PROPOSE_SPLIT_B, "EndTurn"],
            (action, epoch) => {
              dispatched.push({ action, epoch });
            },
            { myPlayerId: TEST_PLAYER_0, epoch: 8 },
          )}
        >
          <OverlayProvider>
            <VolkareCoopOverlay />
          </OverlayProvider>
        </GameContext.Provider>,
      );
      expect(dom.query('[data-testid="volkare-coop-propose-overlay"]')).toBeNull();
      expect(dom.queryButton("volkare-coop-propose-open-btn")).not.toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("lets the proposer switch between ally subsets when multiple invited_player_idxs groups are legal", () => {
    const dispatched: LegalAction[] = [];
    const proposeTovakOnly: LegalAction = {
      [ACTION_PROPOSE_VOLKARE_COOP]: {
        invited_player_idxs: [1],
        distribution: [
          { playerIdx: 0, eliteCount: 1, commonCount: 1 },
          { playerIdx: 1, eliteCount: 1, commonCount: 1 },
        ],
      },
    };
    const proposeBothAllies: LegalAction = {
      [ACTION_PROPOSE_VOLKARE_COOP]: {
        invited_player_idxs: [1, 2],
        distribution: [
          { playerIdx: 0, eliteCount: 1, commonCount: 0 },
          { playerIdx: 1, eliteCount: 1, commonCount: 1 },
          { playerIdx: 2, eliteCount: 0, commonCount: 1 },
        ],
      },
    };

    const state = createMinimalState({
      currentPlayerId: TEST_PLAYER_0,
      viewerPlayerId: TEST_PLAYER_0,
      players: [
        createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
        createMinimalPlayer({ id: TEST_PLAYER_2, hero: HERO_GOLDYX }),
      ],
    });

    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          state,
          [proposeTovakOnly, proposeBothAllies, "EndTurn"],
          (action) => {
            dispatched.push(action);
          },
          { myPlayerId: TEST_PLAYER_0, epoch: 3 },
        )}
      >
        <OverlayProvider>
          <VolkareCoopOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );

    try {
      dom.clickButton("volkare-coop-propose-open-btn");
      expect(dom.queryButton("volkare-coop-group-option-1")).not.toBeNull();
      expect(dom.queryButton("volkare-coop-group-option-1,2")).not.toBeNull();

      dom.clickButton("volkare-coop-group-option-1,2");
      expect(dom.container.textContent).toContain("Tovak, Goldyx");
      expect(dom.container.textContent).toContain(
        "Arythea (You): 1E / 0C · Tovak: 1E / 1C · Goldyx: 0E / 1C",
      );

      dom.clickButton("volkare-coop-propose-submit-btn");
      expect(dispatched).toEqual([proposeBothAllies]);
    } finally {
      dom.unmount();
    }
  });

  it("hides assault proposals during combat, non-turn viewer, viewer mismatch, pending choices, or malformed invitees", () => {
    const baseState = makeTwoPlayerState();
    const player0 = baseState.players[0]!;
    const player1 = baseState.players[1]!;

    expect(
      buildVolkareCoopModel(
        { ...baseState, combat: createCombatState() },
        player0,
        [PROPOSE_SPLIT_A],
      ),
    ).toEqual({ mode: "hidden" });

    expect(
      buildVolkareCoopModel(baseState, player1, [PROPOSE_SPLIT_A]),
    ).toEqual({ mode: "hidden" });

    expect(
      buildVolkareCoopModel(
        { ...baseState, viewerPlayerId: TEST_PLAYER_1 },
        player0,
        [PROPOSE_SPLIT_A],
      ),
    ).toEqual({ mode: "hidden" });

    expect(
      buildVolkareCoopModel(
        baseState,
        { ...player0, pending: { kind: "choice", label: "Choose", options: [] } },
        [PROPOSE_SPLIT_A],
      ),
    ).toEqual({ mode: "hidden" });

    const malformedProposal: LegalAction = {
      [ACTION_PROPOSE_VOLKARE_COOP]: {
        invited_player_idxs: [99],
        distribution: [
          { playerIdx: 0, eliteCount: 1, commonCount: 0 },
          { playerIdx: 99, eliteCount: 0, commonCount: 1 },
        ],
      },
    };
    expect(
      buildVolkareCoopModel(baseState, player0, [malformedProposal]),
    ).toEqual({ mode: "hidden" });
  });
});

describe("VolkareCoopOverlay Defense proposing and awaiting_responses flows", () => {
  it("preserves Volkare Defense proposing UI for solo split, cooperative split, and decline", () => {
    const dispatched: LegalAction[] = [];
    const soloDefense: LegalAction = {
      [ACTION_PROPOSE_VOLKARE_COOP]: {
        invited_player_idxs: [],
        distribution: [
          { playerIdx: 0, eliteCount: 2, commonCount: 3 },
          { playerIdx: 1, eliteCount: 0, commonCount: 0 },
        ],
      },
    };
    const state = makeTwoPlayerState({
      pendingVolkareCoop: makeVolkareCoopState({
        mode: VOLKARE_COOP_MODE_DEFENSE,
        phase: VOLKARE_COOP_PHASE_PROPOSING,
        eligibleDefenderIds: [TEST_PLAYER_0, TEST_PLAYER_1],
        invitedPlayerIds: [],
        distribution: [],
      }),
    });

    // Non-proposer sees nothing
    expect(
      buildVolkareCoopModel(
        { ...state, viewerPlayerId: TEST_PLAYER_1 },
        state.players[1]!,
        [soloDefense, PROPOSE_SPLIT_A, ACTION_DECLINE_VOLKARE_COOP_DEFENSE],
      ),
    ).toEqual({ mode: "hidden" });

    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          state,
          [soloDefense, PROPOSE_SPLIT_A, ACTION_DECLINE_VOLKARE_COOP_DEFENSE],
          (action) => {
            dispatched.push(action);
          },
          { myPlayerId: TEST_PLAYER_0, epoch: 12 },
        )}
      >
        <OverlayProvider>
          <VolkareCoopOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );

    try {
      expect(dom.query('[data-testid="volkare-coop-defense-overlay"]')).not.toBeNull();
      expect(dom.container.textContent).toContain(
        "Volkare attacks! Choose how to divide his Elite and Common troops.",
      );
      expect(dom.container.textContent).toContain("Arythea: 2E / 3C · Tovak: 0E / 0C");

      dom.clickButton("volkare-coop-defense-propose-0");
      dom.clickButton("volkare-coop-defense-propose-1");
      dom.clickButton("volkare-coop-defense-decline-btn");

      expect(dispatched).toEqual([
        soloDefense,
        PROPOSE_SPLIT_A,
        ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
      ]);
    } finally {
      dom.unmount();
    }
  });

  it("preserves Assault and Defense awaiting_responses cancel, accept, and decline flows", () => {
    const dispatched: LegalAction[] = [];
    const assaultAwaitingState = makeTwoPlayerState({
      pendingVolkareCoop: makeVolkareCoopState({
        mode: VOLKARE_COOP_MODE_ASSAULT,
        phase: VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
      }),
    });

    // 1. Assault proposer can cancel
    const dom = mountInDom(
      <GameContext.Provider
        value={createMockGameContext(
          assaultAwaitingState,
          [ACTION_CANCEL_VOLKARE_COOP],
          (action) => {
            dispatched.push(action);
          },
          { myPlayerId: TEST_PLAYER_0, epoch: 15 },
        )}
      >
        <OverlayProvider>
          <VolkareCoopOverlay />
        </OverlayProvider>
      </GameContext.Provider>,
    );

    try {
      expect(dom.query('[data-testid="volkare-coop-response-overlay"]')).not.toBeNull();
      expect(dom.container.textContent).toContain(
        "Volkare Cooperative Assault (Arythea: 1E / 1C · Tovak: 1E / 2C)",
      );
      dom.clickButton("volkare-coop-cancel-btn");

      // 2. Assault invitee can accept or decline
      dom.render(
        <GameContext.Provider
          value={createMockGameContext(
            { ...assaultAwaitingState, viewerPlayerId: TEST_PLAYER_1 },
            [ACCEPT_VOLKARE, DECLINE_VOLKARE],
            (action) => {
              dispatched.push(action);
            },
            { myPlayerId: TEST_PLAYER_1, epoch: 15 },
          )}
        >
          <OverlayProvider>
            <VolkareCoopOverlay />
          </OverlayProvider>
        </GameContext.Provider>,
      );
      dom.clickButton("volkare-coop-accept-btn");
      dom.clickButton("volkare-coop-decline-btn");

      // 3. Defense invitee sees Defense title and can respond
      const defenseAwaitingState = makeTwoPlayerState({
        viewerPlayerId: TEST_PLAYER_1,
        pendingVolkareCoop: makeVolkareCoopState({
          mode: VOLKARE_COOP_MODE_DEFENSE,
          phase: VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
        }),
      });
      dom.render(
        <GameContext.Provider
          value={createMockGameContext(
            defenseAwaitingState,
            [ACCEPT_VOLKARE, DECLINE_VOLKARE],
            (action) => {
              dispatched.push(action);
            },
            { myPlayerId: TEST_PLAYER_1, epoch: 16 },
          )}
        >
          <OverlayProvider>
            <VolkareCoopOverlay />
          </OverlayProvider>
        </GameContext.Provider>,
      );
      expect(dom.container.textContent).toContain(
        "Volkare Cooperative Defense (Arythea: 1E / 1C · Tovak: 1E / 2C)",
      );
      dom.clickButton("volkare-coop-accept-btn");

      expect(dispatched).toEqual([
        ACTION_CANCEL_VOLKARE_COOP,
        ACCEPT_VOLKARE,
        DECLINE_VOLKARE,
        ACCEPT_VOLKARE,
      ]);
    } finally {
      dom.unmount();
    }
  });
});

describe("Volkare cooperative assault controls in the live GameView", () => {
  it("places the launcher in TurnActions alongside city assault, dispatches ProposeVolkareCoop, and lets the invitee respond", async () => {
    const harness = createPixiDomHarness();
    const initSpy = spyMockPixiApplicationInit();
    const fetchSpy = stubAtlasFetch();
    const loadSpy = spyOn(Assets, "load").mockImplementation(
      (async () => Texture.WHITE) as typeof Assets.load,
    );
    const dispatched: LegalAction[] = [];

    const cityPropose: LegalAction = {
      [ACTION_PROPOSE_COOPERATIVE_ASSAULT]: {
        hex_coord: CITY_COORD,
        invited_player_idxs: [1],
        distribution: [
          [0, 2],
          [1, 1],
        ],
      },
    };

    const baseState = makeTwoPlayerState({
      map: {
        hexes: { "2,0": createCityHexState({ coord: CITY_COORD }) },
        tiles: [],
        tileSlots: {},
      },
    });

    const renderGameView = async (
      state: ClientGameState,
      viewer: string,
      legalActions: LegalAction[],
      epoch: number,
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
              { myPlayerId: viewer, epoch },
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
          </GameContext.Provider>,
        );
      });
    };

    const click = async (testId: string) => {
      const button = harness.host.querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
      if (!button) throw new Error(`GameView did not render ${testId}`);
      await act(async () => button.click());
    };

    try {
      await renderGameView(baseState, TEST_PLAYER_0, [PROPOSE_SPLIT_A, cityPropose, "EndTurn"], 1);
      const turnPlate = harness.host.querySelector('[aria-label="Your turn"]');
      expect(turnPlate).not.toBeNull();
      expect(turnPlate!.querySelector('[data-testid="volkare-coop-propose-open-btn"]')).not.toBeNull();
      expect(turnPlate!.querySelector('[data-testid="coop-propose-open-btn"]')).not.toBeNull();

      await click("volkare-coop-propose-open-btn");
      await click("volkare-coop-propose-submit-btn");

      await renderGameView(
        {
          ...baseState,
          pendingVolkareCoop: makeVolkareCoopState({
            mode: VOLKARE_COOP_MODE_ASSAULT,
            phase: VOLKARE_COOP_PHASE_AWAITING_RESPONSES,
          }),
        },
        TEST_PLAYER_1,
        [ACCEPT_VOLKARE, DECLINE_VOLKARE],
        2,
      );
      await click("volkare-coop-accept-btn");

      expect(dispatched).toEqual([PROPOSE_SPLIT_A, ACCEPT_VOLKARE]);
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
