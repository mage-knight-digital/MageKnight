import { describe, expect, it, mock } from "bun:test";
import { act } from "react";
import {
  ACHIEVEMENT_MODE_COMPETITIVE,
  BASE_SCORE_VICTORY_POINTS,
  DAY_NIGHT_MODE_CUSTOM,
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  DAY_NIGHT_MODE_NIGHT_ARRIVAL,
  ENEMY_MUMMY,
  ENEMY_SWAMP_DRAGON,
  GAME_LAUNCH_MODE_HOTSEAT,
  GAME_PHASE_END,
  GAME_SEAT_CONTROLLER_LOCAL,
  HERO_ARYTHEA,
  HERO_TOVAK,
  SCENARIO_CONQUER_AND_HOLD_2P,
  TIME_OF_DAY_DAY,
  TIME_OF_DAY_NIGHT,
} from "@mage-knight/shared";
import { GameOverOverlay } from "../src/components/Overlays/GameOverOverlay";
import { RoundBoard } from "../src/components/RoundBoard";
import { TurnActions } from "../src/components/TurnActions/TurnActions";
import { GameContext } from "../src/contexts/GameContext";
import { AnimationDispatcherProvider } from "../src/contexts/AnimationDispatcherContext";
import { GameIntroProvider } from "../src/contexts/GameIntroContext";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import {
  TEST_PLAYER_0,
  TEST_PLAYER_1,
  createMinimalState,
  createMockGameContext,
  createMinimalPlayer,
  createWirePlayer,
  createWireState,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import { mountGameProviderHarness } from "./helpers/gameProviderTestHarness";

function mountRoundBoard(
  overrides: Parameters<typeof createMinimalState>[0],
  concedeGame?: () => boolean | void
) {
  const state = createMinimalState(overrides);
  const ctx = {
    ...createMockGameContext(state, []),
    ...(concedeGame ? { concedeGame } : {}),
  };
  return mountInDom(
    <AnimationDispatcherProvider>
      <GameIntroProvider initialComplete>
        <OverlayProvider>
          <GameContext.Provider value={ctx}>
            <RoundBoard />
          </GameContext.Provider>
        </OverlayProvider>
      </GameIntroProvider>
    </AnimationDispatcherProvider>
  );
}

describe("RoundBoard day/night sequence track", () => {
  it("renders engine-projected standard roundSchedule pips with past and current markers", () => {
    const dom = mountRoundBoard({
      round: 2,
      totalRounds: 4,
      timeOfDay: TIME_OF_DAY_NIGHT,
      roundSchedule: [
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
      ],
    });
    try {
      const sequence = dom.query(".round-board__sequence");
      expect(sequence).not.toBeNull();
      expect(sequence?.getAttribute("title")).toBe("Day / Night: Standard (Day / Night)");

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☀", "☾", "☀", "☾"]);
      expect(pips[0]?.classList.contains("is-past")).toBe(true);
      expect(pips[0]?.getAttribute("aria-current")).toBeNull();
      expect(pips[1]?.classList.contains("is-current")).toBe(true);
      expect(pips[1]?.getAttribute("aria-current")).toBe("step");
      expect(pips[2]?.classList.contains("is-past")).toBe(false);
      expect(pips[2]?.classList.contains("is-current")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("renders engine-projected custom roundSchedule pips and surfaces summary in tooltip", () => {
    const dom = mountRoundBoard({
      round: 3,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_NIGHT,
      dayNightSequence: {
        mode: DAY_NIGHT_MODE_CUSTOM,
        pattern: [TIME_OF_DAY_DAY, TIME_OF_DAY_DAY, TIME_OF_DAY_NIGHT],
      },
      roundSchedule: [
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
      ],
    });
    try {
      const sequence = dom.query(".round-board__sequence");
      expect(sequence?.getAttribute("title")).toBe("Day / Night: Custom (Day, Day, Night)");

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☀", "☀", "☾", "☀", "☀", "☾"]);
      expect(pips[0]?.classList.contains("is-past")).toBe(true);
      expect(pips[1]?.classList.contains("is-past")).toBe(true);
      expect(pips[2]?.classList.contains("is-current")).toBe(true);
      expect(pips[2]?.getAttribute("aria-current")).toBe("step");
      expect(pips[3]?.classList.contains("is-past")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("renders engine-projected Night Arrival roundSchedule highlighting Round 1 Night followed by Day", () => {
    const dom = mountRoundBoard({
      round: 1,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_NIGHT,
      dayNightSequence: {
        mode: DAY_NIGHT_MODE_NIGHT_ARRIVAL,
        rerollInitialMana: true,
      },
      roundSchedule: [
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
        TIME_OF_DAY_NIGHT,
        TIME_OF_DAY_DAY,
      ],
    });
    try {
      const sequence = dom.query(".round-board__sequence");
      expect(sequence?.getAttribute("title")).toBe(
        "Day / Night: Night Arrival (reroll Gold/Black)"
      );

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☾", "☀", "☾", "☀", "☾", "☀"]);
      expect(pips[0]?.classList.contains("is-night")).toBe(true);
      expect(pips[0]?.classList.contains("is-current")).toBe(true);
      expect(pips[0]?.getAttribute("aria-current")).toBe("step");
      expect(pips[1]?.classList.contains("is-day")).toBe(true);
      expect(pips[1]?.classList.contains("is-current")).toBe(false);
      expect(pips[1]?.classList.contains("is-past")).toBe(false);
    } finally {
      dom.unmount();
    }
  });

  it("omits the sequence track when roundSchedule is absent", () => {
    const dom = mountRoundBoard({
      round: 1,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_DAY,
    });
    try {
      expect(dom.query(".round-board__sequence")).toBeNull();
      expect(dom.query(".round-board__darkness-badge")).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("renders Day pips and uncertain '?' pips for Darkness is Coming before nightfall", () => {
    const dom = mountRoundBoard({
      round: 2,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_DAY,
      dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
      darknessFallen: false,
    });
    try {
      expect(dom.query(".round-board__darkness-badge")).toBeNull();
      const sequence = dom.query(".round-board__sequence");
      expect(sequence).not.toBeNull();
      expect(sequence?.getAttribute("title")).toBe("Day / Night: Darkness is Coming");

      const pips = dom.queryAll(".round-board__pip");
      expect(pips.map((pip) => pip.textContent)).toEqual(["☀", "☀", "?", "?", "?", "?"]);
      expect(pips[0]?.classList.contains("is-day")).toBe(true);
      expect(pips[0]?.classList.contains("is-past")).toBe(true);
      expect(pips[1]?.classList.contains("is-day")).toBe(true);
      expect(pips[1]?.classList.contains("is-current")).toBe(true);
      expect(pips[1]?.getAttribute("aria-current")).toBe("step");
      for (const pip of pips.slice(2)) {
        expect(pip.classList.contains("is-uncertain")).toBe(true);
        expect(pip.getAttribute("title")).toBe(
          "Undetermined — rolls 2 mana dice at end of each Day round"
        );
      }
    } finally {
      dom.unmount();
    }
  });

  it("replaces uncertain pips with an Eternal Night badge once Darkness has fallen", () => {
    const dom = mountRoundBoard({
      round: 3,
      totalRounds: 6,
      timeOfDay: TIME_OF_DAY_NIGHT,
      dayNightSequence: { mode: DAY_NIGHT_MODE_DARKNESS_IS_COMING },
      darknessFallen: true,
    });
    try {
      expect(dom.query(".round-board__sequence")).toBeNull();
      const badge = dom.query(".round-board__darkness-badge");
      expect(badge).not.toBeNull();
      expect(badge?.textContent).toContain("Eternal Night");
      expect(badge?.getAttribute("title")).toBe(
        "Darkness has fallen — Night until the end of the game"
      );
    } finally {
      dom.unmount();
    }
  });
});

describe("RoundBoard Concede control", () => {
  it("hides Concede when concedeAllowed is false/absent, gameEnded is true, or concedeGame is absent", () => {
    const concedeFn = mock(() => true);
    const dom = mountRoundBoard({ concedeAllowed: false }, concedeFn);
    try {
      expect(dom.queryButton("topbar-concede-btn")).toBeNull();
    } finally {
      dom.unmount();
    }

    const domEnded = mountRoundBoard({ concedeAllowed: true, gameEnded: true }, concedeFn);
    try {
      expect(domEnded.queryButton("topbar-concede-btn")).toBeNull();
    } finally {
      domEnded.unmount();
    }

    const domNoHandler = mountRoundBoard({ concedeAllowed: true });
    try {
      expect(domNoHandler.queryButton("topbar-concede-btn")).toBeNull();
    } finally {
      domNoHandler.unmount();
    }
  });

  it("opens accessible confirmation dialog, supports Cancel and Escape, and dispatches Confirm once", () => {
    const concedeFn = mock(() => true);
    const dom = mountRoundBoard({ concedeAllowed: true }, concedeFn);
    try {
      expect(dom.queryButton("topbar-concede-btn")).not.toBeNull();
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).toBeNull();

      dom.clickButton("topbar-concede-btn");
      const dialog = dom.query('[data-testid="concede-confirm-dialog"]');
      expect(dialog).not.toBeNull();
      expect(dialog?.getAttribute("role")).toBe("dialog");
      expect(dialog?.getAttribute("aria-modal")).toBe("true");

      // Cancel closes without calling concedeGame
      dom.clickButton("concede-cancel-btn");
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).toBeNull();
      expect(concedeFn).toHaveBeenCalledTimes(0);

      // Escape closes without calling concedeGame
      dom.clickButton("topbar-concede-btn");
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).not.toBeNull();
      act(() => {
        dom.happyWindow.dispatchEvent(
          new dom.happyWindow.KeyboardEvent("keydown", { key: "Escape", bubbles: true })
        );
      });
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).toBeNull();
      expect(concedeFn).toHaveBeenCalledTimes(0);

      // Confirm dispatches concedeGame once and closes dialog
      dom.clickButton("topbar-concede-btn");
      dom.clickButton("concede-confirm-btn");
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).toBeNull();
      expect(concedeFn).toHaveBeenCalledTimes(1);
    } finally {
      dom.unmount();
    }
  });

  it("auto-closes open confirmation dialog when concedeAllowed clears or gameEnded becomes true", () => {
    const concedeFn = mock(() => true);
    const openState = createMinimalState({ concedeAllowed: true, gameEnded: false });
    const endedState = createMinimalState({ concedeAllowed: false, gameEnded: true });
    const openCtx = { ...createMockGameContext(openState, []), concedeGame: concedeFn };
    const endedCtx = { ...createMockGameContext(endedState, []), concedeGame: concedeFn };

    const dom = mountInDom(
      <AnimationDispatcherProvider>
        <GameIntroProvider initialComplete>
          <OverlayProvider>
            <GameContext.Provider value={openCtx}>
              <RoundBoard />
            </GameContext.Provider>
          </OverlayProvider>
        </GameIntroProvider>
      </AnimationDispatcherProvider>
    );
    try {
      dom.clickButton("topbar-concede-btn");
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).not.toBeNull();

      // Simulate opponent conceding while modal is open
      dom.render(
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <OverlayProvider>
              <GameContext.Provider value={endedCtx}>
                <RoundBoard />
              </GameContext.Provider>
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      );
      expect(dom.query('[data-testid="concede-confirm-dialog"]')).toBeNull();
      expect(dom.queryButton("topbar-concede-btn")).toBeNull();
      expect(concedeFn).toHaveBeenCalledTimes(0);
    } finally {
      dom.unmount();
    }
  });

  it("bypasses HotseatPassScreen and opens GameOverOverlay immediately when conceding in hotseat", () => {
    const harness = mountGameProviderHarness({
      children: (
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <OverlayProvider>
              <RoundBoard />
              <GameOverOverlay />
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      ),
      gameConfig: {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        scenarioId: SCENARIO_CONQUER_AND_HOLD_2P,
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        playerIds: ["player_0", "player_1"],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
      },
      onClientMessage: (msg, ctx) => {
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "hs_concede_1",
            sessionToken: "hs_concede_tok",
          });
          ctx.deliver({
            type: "state_update",
            state: createWireState({
              turnOrder: ["player_0", "player_1"],
              currentPlayerId: "player_0",
              viewerPlayerId: "player_0",
              players: [
                createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA }),
                createWirePlayer({ id: "player_1", hero: HERO_TOVAK }),
              ],
              concedeAllowed: true,
            }),
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [],
          });
        } else if (msg.type === "concede") {
          ctx.deliver({
            type: "state_update",
            state: createWireState({
              phase: GAME_PHASE_END,
              turnOrder: ["player_0", "player_1"],
              currentPlayerId: "player_1",
              viewerPlayerId: "player_1",
              players: [
                createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA }),
                createWirePlayer({ id: "player_1", hero: HERO_TOVAK }),
              ],
              gameEnded: true,
              winningPlayerId: "player_1",
              finalScoreResult: {
                config: {
                  baseScoreMode: BASE_SCORE_VICTORY_POINTS,
                  achievements: {
                    enabled: false,
                    mode: ACHIEVEMENT_MODE_COMPETITIVE,
                    overrides: {},
                  },
                  modules: [],
                },
                playerResults: [
                  { playerId: "player_0", baseScore: 0, moduleResults: [], totalScore: 0 },
                  { playerId: "player_1", baseScore: 0, moduleResults: [], totalScore: 0 },
                ],
                rankings: ["player_0", "player_1"],
                isTied: false,
                concededByPlayerId: "player_0",
              },
            }),
            legal_actions: [],
            epoch: 1,
            events: [{ type: "gameEnded", reason: "player_conceded" }],
          });
        }
      },
    });
    try {
      harness.sockets[0]!.open();
      harness.dom.clickButton("topbar-concede-btn");
      harness.dom.clickButton("concede-confirm-btn");

      expect(harness.dom.query(".hotseat-pass")).toBeNull();
      expect(harness.dom.query('[data-testid="game-over-overlay"]')).not.toBeNull();
      expect(harness.dom.query('[data-testid="game-over-headline"]')?.textContent).toBe(
        "Tovak Wins!"
      );
      expect(harness.dom.query(".game-over-card__subheadline")?.textContent).toBe(
        "Arythea conceded"
      );
      expect(harness.dom.queryButton("topbar-concede-btn")).toBeNull();
    } finally {
      harness.dispose();
    }
  });

  it("blocks hotseat concede while an action is in-flight to prevent attributing loss to the next seat", () => {
    const sentTypes: string[] = [];
    let pendingDeliver: (() => void) | null = null;
    const harness = mountGameProviderHarness({
      children: (
        <AnimationDispatcherProvider>
          <GameIntroProvider initialComplete>
            <OverlayProvider>
              <RoundBoard />
              <TurnActions />
            </OverlayProvider>
          </GameIntroProvider>
        </AnimationDispatcherProvider>
      ),
      gameConfig: {
        launchMode: GAME_LAUNCH_MODE_HOTSEAT,
        scenarioId: SCENARIO_CONQUER_AND_HOLD_2P,
        heroIds: [HERO_ARYTHEA, HERO_TOVAK],
        playerIds: ["player_0", "player_1"],
        seats: [
          { playerId: "player_0", heroId: HERO_ARYTHEA, controller: GAME_SEAT_CONTROLLER_LOCAL },
          { playerId: "player_1", heroId: HERO_TOVAK, controller: GAME_SEAT_CONTROLLER_LOCAL },
        ],
      },
      onClientMessage: (msg, ctx) => {
        sentTypes.push(msg.type);
        if (msg.type === "new_game") {
          ctx.deliver({
            type: "local_session_created",
            sessionId: "hs_race_1",
            sessionToken: "hs_race_tok",
          });
          ctx.deliver({
            type: "state_update",
            state: createWireState({
              turnOrder: ["player_0", "player_1"],
              currentPlayerId: "player_0",
              viewerPlayerId: "player_0",
              players: [
                createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA }),
                createWirePlayer({ id: "player_1", hero: HERO_TOVAK }),
              ],
              concedeAllowed: true,
            }),
            legal_actions: ["EndTurn"],
            epoch: 0,
            events: [],
          });
        } else if (msg.type === "action") {
          pendingDeliver = () => {
            ctx.deliver({
              type: "state_update",
              state: createWireState({
                turnOrder: ["player_0", "player_1"],
                currentPlayerId: "player_1",
                viewerPlayerId: "player_1",
                players: [
                  createWirePlayer({ id: "player_0", hero: HERO_ARYTHEA }),
                  createWirePlayer({ id: "player_1", hero: HERO_TOVAK }),
                ],
                concedeAllowed: true,
              }),
              legal_actions: ["EndTurn"],
              epoch: 1,
              events: [],
            });
          };
        }
      },
    });
    try {
      harness.sockets[0]!.open();
      // Dispatch EndTurn without server response yet (in-flight).
      harness.dom.clickButton("end-turn-btn");
      expect(sentTypes).toEqual(["new_game", "action"]);

      // Attempting to concede while EndTurn is in-flight must be dropped.
      harness.dom.clickButton("topbar-concede-btn");
      harness.dom.clickButton("concede-confirm-btn");
      expect(sentTypes).toEqual(["new_game", "action"]);

      // Server responds switching viewer to player_1; pending hotseat handoff blocks concede.
      pendingDeliver!();
      harness.dom.clickButton("topbar-concede-btn");
      harness.dom.clickButton("concede-confirm-btn");
      expect(sentTypes).toEqual(["new_game", "action"]);
    } finally {
      harness.dispose();
    }
  });
});

describe("RoundBoard Ghostly Attacks strip", () => {
  it("omits the strip when ghostlyAttacks is not active", () => {
    const dom = mountRoundBoard({});
    try {
      expect(dom.query('[data-testid="ghostly-attacks-strip"]')).toBeNull();
    } finally {
      dom.unmount();
    }
  });

  it("renders Fame track token status, pending attack, and queued attacks", () => {
    const dom = mountRoundBoard({
      players: [
        createMinimalPlayer({ id: TEST_PLAYER_0, hero: HERO_ARYTHEA }),
        createMinimalPlayer({ id: TEST_PLAYER_1, hero: HERO_TOVAK }),
      ],
      turnOrder: [TEST_PLAYER_0, TEST_PLAYER_1],
      ghostlyAttacks: {
        hasBrownToken: true,
        hasRedToken: false,
        pendingAttack: {
          playerId: TEST_PLAYER_0,
          enemyIds: [ENEMY_MUMMY],
          tokenIds: [`${ENEMY_MUMMY}_1`],
        },
        queuedAttacks: [
          {
            playerId: TEST_PLAYER_1,
            enemyIds: [ENEMY_SWAMP_DRAGON],
            tokenIds: [`${ENEMY_SWAMP_DRAGON}_1`],
          },
        ],
      },
    });
    try {
      const strip = dom.query('[data-testid="ghostly-attacks-strip"]');
      expect(strip).not.toBeNull();
      const brownToken = dom.query(".round-board__ghostly-token.is-brown");
      const redToken = dom.query(".round-board__ghostly-token.is-red");
      expect(brownToken?.classList.contains("is-empty")).toBe(false);
      expect(redToken?.classList.contains("is-empty")).toBe(true);

      const pending = dom.query('[data-testid="ghostly-pending-attack"]');
      expect(pending?.textContent).toContain("Arythea (now): Mummy");
      const queued = dom.query(`[data-testid="ghostly-queued-${TEST_PLAYER_1}"]`);
      expect(queued?.textContent).toContain("Tovak: Swamp Dragon");
    } finally {
      dom.unmount();
    }
  });

  it("omits revealed attacks list when no pending or queued attacks exist", () => {
    const dom = mountRoundBoard({
      ghostlyAttacks: {
        hasBrownToken: true,
        hasRedToken: true,
        queuedAttacks: [],
      },
    });
    try {
      expect(dom.query('[data-testid="ghostly-attacks-strip"]')).not.toBeNull();
      expect(dom.query(".round-board__ghostly-list")).toBeNull();
    } finally {
      dom.unmount();
    }
  });
});

