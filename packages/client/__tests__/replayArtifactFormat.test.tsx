import { describe, expect, it } from "bun:test";
import { act, useContext, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
import { Window } from "happy-dom";
import type { CardId, ClientGameState, ClientPlayer } from "@mage-knight/shared";
import {
  REPLAY_ERROR_INVALID_STRUCTURE,
  REPLAY_ERROR_LEGACY_EVENTS,
  REPLAY_ERROR_LIGHTWEIGHT_FORMAT,
  REPLAY_ERROR_NO_FRAMES,
  ReplayProvider,
  validateReplayArtifact,
  type ArtifactData,
} from "../src/context/ReplayProvider";
import { ReplayContext } from "../src/context/ReplayContext";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import {
  NOTIFICATION_ROUND_END,
  NOTIFICATION_TURN_CHANGE,
  deriveTurnNotification,
} from "../src/contexts/TurnNotificationContext";

function createReplayPlayer(overrides: Partial<ClientPlayer> = {}): ClientPlayer {
  return {
    id: "player_0",
    hero: "krang",
    position: { q: 0, r: 0 },
    fame: 0,
    level: 1,
    reputation: 0,
    armor: 2,
    handLimit: 5,
    commandTokens: 1,
    hand: ["march", "rage"],
    deckCount: 14,
    discardCount: 0,
    playArea: [],
    units: [],
    attachedBanners: [],
    crystals: { red: 0, blue: 0, green: 0, white: 0 },
    skills: [],
    keptEnemyTokens: [],
    movePoints: 0,
    influencePoints: 0,
    manaTokens: [],
    hasMovedThisTurn: false,
    hasTakenActionThisTurn: false,
    hasCombattedThisTurn: false,
    usedManaFromSource: false,
    playedCardFromHandThisTurn: false,
    isResting: false,
    knockedOut: false,
    selectedTactic: null,
    tacticFlipped: false,
    pending: null,
    pendingChoice: null,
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
    pendingRewards: [],
    pendingGladeWoundChoice: false,
    pendingDiscard: null,
    pendingDeepMineChoice: null,
    pendingUnitMaintenance: null,
    healingPoints: 0,
    stolenManaDie: null,
    pendingLevelUpRewards: [],
    pendingLevelUps: [],
    ...overrides,
  } as ClientPlayer;
}

function createReplayState(overrides: Partial<ClientGameState> = {}): ClientGameState {
  return {
    phase: "round",
    roundPhase: "player_turns",
    timeOfDay: "day",
    round: 1,
    turnOrder: ["player_0"],
    currentPlayerId: "player_0",
    endOfRoundAnnouncedBy: null,
    players: [createReplayPlayer()],
    map: { hexes: {}, tiles: [], tileSlots: {} },
    source: { dice: [] },
    offers: {
      units: [],
      advancedActions: [],
      spells: [],
      commonSkills: [],
      monasteryAdvancedActions: [],
    },
    combat: null,
    scenarioEndTriggered: false,
    deckCounts: {
      spells: 10,
      advancedActions: 20,
      artifacts: 10,
      regularUnits: 8,
      eliteUnits: 6,
    },
    woundPileCount: null,
    dummyPlayer: null,
    validActions: {
      mode: "cannot_act",
      reason: "Replay",
    },
    ...overrides,
  };
}

/**
 * Multi-frame Rust-engine replay artifact matching `mk-cli --to-artifact`
 * and `generate_replays.py --artifact` output.
 */
function createRustArtifactFixture(): ArtifactData {
  const baseState = createReplayState();
  return {
    run: {
      seed: 42,
      outcome: "ended",
      steps: 4,
    },
    messageLog: [
      {
        player_id: "player_0",
        message_type: "state_update",
        payload: {
          events: [{ type: "gameStarted", seed: 42, hero: "krang" }],
          state: baseState,
        },
      },
      {
        player_id: "player_0",
        message_type: "state_update",
        payload: {
          events: [
            { type: "tacticSelected", player_id: "player_0", tactic_id: "early_bird" },
            { type: "turnStarted", player_id: "player_0", round: 1, time_of_day: "day" },
          ],
          state: createReplayState({
            players: [
              createReplayPlayer({
                selectedTactic: "early_bird" as ClientPlayer["selectedTactic"],
              }),
            ],
          }),
        },
      },
      {
        player_id: "player_0",
        message_type: "state_update",
        payload: {
          events: [
            {
              type: "cardPlayed",
              player_id: "player_0",
              card_id: "march",
              mode: "basic",
              effect_description: "Move 2",
            },
            {
              type: "playerMoved",
              player_id: "player_0",
              from: { q: 0, r: 0 },
              to: { q: 1, r: -1 },
            },
          ],
          state: createReplayState({
            players: [
              createReplayPlayer({
                hand: ["rage" as CardId],
                playArea: ["march" as CardId],
                position: { q: 1, r: -1 },
              }),
            ],
          }),
        },
      },
      {
        player_id: "player_0",
        message_type: "state_update",
        payload: {
          events: [{ type: "turnEnded", player_id: "player_0" }],
          state: baseState,
        },
      },
      {
        player_id: "player_0",
        message_type: "state_update",
        payload: {
          events: [{ type: "roundEnded", round: 1 }],
          state: baseState,
        },
      },
    ],
  };
}

function mountInDom(node: ReactNode): { container: HTMLElement; unmount: () => void } {
  const happyWindow = new Window();
  const prevGlobals = {
    window: globalThis.window,
    document: globalThis.document,
    navigator: globalThis.navigator,
    HTMLElement: globalThis.HTMLElement,
    HTMLInputElement: globalThis.HTMLInputElement,
    HTMLTextAreaElement: globalThis.HTMLTextAreaElement,
    Node: globalThis.Node,
    requestAnimationFrame: globalThis.requestAnimationFrame,
    IS_REACT_ACT_ENVIRONMENT: (globalThis as Record<string, unknown>)["IS_REACT_ACT_ENVIRONMENT"],
  };

  Object.assign(globalThis, {
    window: happyWindow,
    document: happyWindow.document,
    navigator: happyWindow.navigator,
    HTMLElement: happyWindow.HTMLElement,
    HTMLInputElement: happyWindow.HTMLInputElement,
    HTMLTextAreaElement: happyWindow.HTMLTextAreaElement,
    Node: happyWindow.Node,
    requestAnimationFrame: (cb: FrameRequestCallback) => {
      cb(0);
      return 0;
    },
    IS_REACT_ACT_ENVIRONMENT: true,
  });

  const container = happyWindow.document.createElement("div");
  happyWindow.document.body.appendChild(container);
  let root: Root | null = null;

  act(() => {
    root = createRoot(container as unknown as Element);
    root.render(node);
  });

  return {
    container: container as unknown as HTMLElement,
    unmount() {
      try {
        act(() => {
          root?.unmount();
        });
      } finally {
        try {
          void happyWindow.close();
        } finally {
          Object.assign(globalThis, prevGlobals);
        }
      }
    },
  };
}

function ReplayFrameJumper({ targetFrame }: { targetFrame: number }) {
  const replay = useContext(ReplayContext);
  return (
    <button
      type="button"
      data-testid="jump-frame"
      onClick={() => replay?.goToFrame(targetFrame)}
    >
      Jump
    </button>
  );
}

describe("replay artifact boundary validation and format fixtures", () => {
  it("accepts Rust-engine replay artifacts and narrates chronicle frames", () => {
    const fixture = createRustArtifactFixture();
    const validation = validateReplayArtifact(fixture);
    expect(validation.ok).toBe(true);
    if (!validation.ok) return;
    expect(validation.playerIds).toEqual(["player_0"]);

    const mounted = mountInDom(
      <ReplayProvider artifact={validation.artifact} playerId="player_0" artifactName="rust.json">
        <ReplayFrameJumper targetFrame={4} />
        <ActivityFeed />
      </ReplayProvider>
    );

    try {
      const jumpBtn = mounted.container.querySelector('button[data-testid="jump-frame"]') as HTMLButtonElement | null;
      expect(jumpBtn).not.toBeNull();
      act(() => {
        jumpBtn?.click();
      });

      const text = mounted.container.textContent ?? "";
      expect(text).toContain("The tale opens with Krang.");
      expect(text).toContain("Krang selected tactic: Early Bird");
      expect(text).toContain("Round 1, Day: Krang's turn");
      expect(text).toContain("Krang played March — Move 2");
      expect(text).toContain("Krang moved to (1, -1)");
      expect(text).toContain("Krang ended their turn");
      expect(text).toContain("Round 1 ended");
    } finally {
      mounted.unmount();
    }
  });

  it("derives turn and round notifications across Rust replay fixture frames", () => {
    const fixture = createRustArtifactFixture();
    const frames = fixture.messageLog;

    // Frame 0: gameStarted suppresses intro toast
    const f0 = frames[0]!.payload;
    expect(deriveTurnNotification(f0.events ?? [], f0.state!, "player_0")).toBeNull();

    // Frame 1: turnStarted emits turn-change toast
    const f1 = frames[1]!.payload;
    expect(deriveTurnNotification(f1.events ?? [], f1.state!, "player_0")).toEqual({
      message: "Your turn",
      type: NOTIFICATION_TURN_CHANGE,
    });

    // Frame 3: turnEnded transitions to currentPlayerId
    const f3 = frames[3]!.payload;
    expect(deriveTurnNotification(f3.events ?? [], f3.state!, "player_0")).toEqual({
      message: "Your turn",
      type: NOTIFICATION_TURN_CHANGE,
    });

    // Frame 4: roundEnded emits round-end toast
    const f4 = frames[4]!.payload;
    expect(deriveTurnNotification(f4.events ?? [], f4.state!, "player_0")).toEqual({
      message: "Round 1 ended",
      type: NOTIFICATION_ROUND_END,
    });
  });

  it("also renders cleanly in SSR static markup on the initial frame", () => {
    const fixture = createRustArtifactFixture();
    const html = renderToStaticMarkup(
      <ReplayProvider artifact={fixture} playerId="player_0">
        <ActivityFeed />
      </ReplayProvider>
    );
    expect(html).toContain("The tale opens with Krang.");
  });

  it("rejects dropped legacy TypeScript-engine replay artifacts with an explicit error", () => {
    const legacyArtifact = {
      run: { seed: 42, outcome: "ended", steps: 2 },
      messageLog: [
        {
          player_id: "player1",
          message_type: "state_update",
          payload: {
            events: [
              { type: "GAME_STARTED", playerCount: 1, scenario: "solo_conquest" },
              { type: "PLAYER_MOVED", playerId: "player1", from: { q: 0, r: 0 }, to: { q: 1, r: -1 } },
              { type: "TURN_ENDED", playerId: "player1", nextPlayerId: null, cardsDiscarded: 0, cardsDrawn: 0 },
            ],
            state: createReplayState(),
          },
        },
      ],
    };

    const result = validateReplayArtifact(legacyArtifact);
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(REPLAY_ERROR_LEGACY_EVENTS);
      expect(result.message).toContain("legacy TypeScript-engine");
    }
  });

  it("rejects lightweight eval replays with conversion guidance", () => {
    const lightweightReplay = {
      seed: 42,
      hero: "arythea",
      actions: [0, 2, 1],
      steps: 3,
    };

    const result = validateReplayArtifact(lightweightReplay);
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.code).toBe(REPLAY_ERROR_LIGHTWEIGHT_FORMAT);
      expect(result.message).toContain("mk-cli --replay");
    }
  });

  it("rejects malformed artifacts and empty messageLog artifacts explicitly", () => {
    const malformed = validateReplayArtifact({ foo: "bar" });
    expect(malformed.ok).toBe(false);
    if (!malformed.ok) {
      expect(malformed.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const emptyFrames = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 0 },
      messageLog: [],
    });
    expect(emptyFrames.ok).toBe(false);
    if (!emptyFrames.ok) {
      expect(emptyFrames.code).toBe(REPLAY_ERROR_NO_FRAMES);
    }

    const missingPlayers = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: {}, events: [] },
        },
      ],
    });
    expect(missingPlayers.ok).toBe(false);
    if (!missingPlayers.ok) {
      expect(missingPlayers.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const omittedEvents = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: createReplayState() },
        },
      ],
    });
    expect(omittedEvents.ok).toBe(true);

    const malformedPlayers = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: { players: [null] }, events: [] },
        },
      ],
    });
    expect(malformedPlayers.ok).toBe(false);
    if (!malformedPlayers.ok) {
      expect(malformedPlayers.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const numericCardId = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: createReplayState(),
            events: [{ type: "cardPlayed", player_id: "player_0", card_id: 123 }],
          },
        },
      ],
    });
    expect(numericCardId.ok).toBe(false);
    if (!numericCardId.ok) {
      expect(numericCardId.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const stringCardIdAndUnknownTag = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: createReplayState(),
            events: [
              { type: "cardPlayed", player_id: "player_0", card_id: "march", mode: "basic" },
              { type: "futureRustEvent", count: 42 },
              { type: "constructor" },
              { type: "toString" },
            ],
          },
        },
      ],
    });
    expect(stringCardIdAndUnknownTag.ok).toBe(true);
  });
});
