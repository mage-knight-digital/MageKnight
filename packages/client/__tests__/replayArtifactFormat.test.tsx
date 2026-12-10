import { describe, expect, it } from "bun:test";
import { act, useContext } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_MARCH,
  CARD_RAGE,
  type ClientPlayer,
} from "@mage-knight/shared";
import {
  createMinimalPlayer,
  createMinimalState,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  REPLAY_ERROR_INVALID_STRUCTURE,
  REPLAY_ERROR_LEGACY_EVENTS,
  REPLAY_ERROR_LIGHTWEIGHT_FORMAT,
  REPLAY_ERROR_NO_FRAMES,
  ReplayProvider,
  validateReplayArtifact,
  type ArtifactData,
} from "../src/context/ReplayProvider";
import {
  REPLAY_ACTION_FORMAT_DEBUG_STRING,
  REPLAY_ACTION_FORMAT_LEGAL_ACTION,
  REPLAY_ACTION_FORMAT_NONE,
  REPLAY_ARTIFACT_VERSION_CURRENT,
  REPLAY_ARTIFACT_VERSION_LEGACY,
  ReplayContext,
  type ReplayContextValue,
} from "../src/context/ReplayContext";
import { GameContext, type GameContextValue } from "../src/context/GameContext";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import { HexCostReductionOverlay } from "../src/components/Overlays/HexCostReductionOverlay";
import { PolicyInfoPanel } from "../src/components/Replay/PolicyInfoPanel";
import { ReplayControls } from "../src/components/Replay/ReplayControls";
import { ReplayLoadScreen } from "../src/components/Replay/ReplayLoadScreen";
import { OverlayProvider } from "../src/contexts/OverlayContext";
import type { LegalAction } from "../src/rust";
import {
  NOTIFICATION_ROUND_END,
  NOTIFICATION_TURN_CHANGE,
  deriveTurnNotification,
} from "../src/contexts/TurnNotificationContext";

/**
 * Multi-frame Rust-engine replay artifact matching `mk-cli --to-artifact`
 * and `generate_replays.py --artifact` output.
 */
function createRustArtifactFixture(): ArtifactData {
  const basePlayer = createMinimalPlayer({
    hand: [CARD_MARCH, CARD_RAGE],
    deckCount: 14,
  });
  const baseState = createMinimalState({
    turnOrder: ["player_0"],
    players: [basePlayer],
    woundPileCount: null,
  });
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
          state: {
            ...baseState,
            players: [
              {
                ...basePlayer,
                selectedTactic: "early_bird" as ClientPlayer["selectedTactic"],
              },
            ],
          },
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
          state: {
            ...baseState,
            players: [
              {
                ...basePlayer,
                hand: [CARD_RAGE],
                playArea: [CARD_MARCH],
                position: { q: 1, r: -1 },
              },
            ],
          },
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
            state: createMinimalState(),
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
          payload: { state: createMinimalState() },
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
            state: createMinimalState(),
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
            state: createMinimalState(),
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

  it("treats legacy mk-cli debug-string actions as display-only and never exposes them in GameContext.legalActions", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ hand: [CARD_MARCH, CARD_RAGE] })],
    });
    const legacyDebugArtifact = {
      run: { seed: 42, outcome: "ended", steps: 2 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "gameStarted", seed: 42, hero: "arythea" }],
            state: baseState,
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "tacticSelected", player_id: "player_0", tactic_id: "early_bird" }],
            state: baseState,
            legal_actions: [
              'SelectTactic { tactic_id: TacticId("early_bird") }',
              'SelectTactic { tactic_id: TacticId("rethink") }',
            ],
            chosen_action_index: 0,
            chosen_action: 'SelectTactic { tactic_id: TacticId("early_bird") }',
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "turnEnded", player_id: "player_0" }],
            state: baseState,
            legal_actions: [
              'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
              "EndTurn",
            ],
            chosen_action_index: 1,
            chosen_action: "EndTurn",
          },
        },
      ],
    };

    const validation = validateReplayArtifact(legacyDebugArtifact);
    expect(validation.ok).toBe(true);
    if (!validation.ok) return;

    const observed: {
      game: GameContextValue | null;
      replay: ReplayContextValue | null;
    } = { game: null, replay: null };

    function ContextInspector() {
      observed.game = useContext(GameContext);
      observed.replay = useContext(ReplayContext);
      return <ReplayFrameJumper targetFrame={1} />;
    }

    const mounted = mountInDom(
      <ReplayProvider artifact={validation.artifact} playerId="player_0" artifactName="legacy.json">
        <ContextInspector />
      </ReplayProvider>
    );

    try {
      expect(observed.game?.legalActions).toEqual([]);
      expect(observed.replay?.actionFormat).toBe(REPLAY_ACTION_FORMAT_DEBUG_STRING);
      expect(observed.replay?.legalActions).toEqual([]);
      expect(observed.replay?.displayLegalActions).toEqual([]);
      expect(observed.replay?.chosenActionDisplay).toBeNull();

      act(() => {
        observed.replay?.goToFrame(1);
      });
      expect(observed.game?.legalActions).toEqual([]);
      expect(observed.replay?.legalActions).toEqual([]);
      expect(observed.replay?.displayLegalActions).toEqual([
        'SelectTactic { tactic_id: TacticId("early_bird") }',
        'SelectTactic { tactic_id: TacticId("rethink") }',
      ]);
      expect(observed.replay?.chosenActionDisplay).toBe(
        'SelectTactic { tactic_id: TacticId("early_bird") }'
      );

      act(() => {
        observed.replay?.goToFrame(2);
      });
      // Even unit-variant-like "EndTurn" in an unmarked legacy artifact must stay display-only
      expect(observed.game?.legalActions).toEqual([]);
      expect(observed.replay?.legalActions).toEqual([]);
      expect(observed.replay?.displayLegalActions).toEqual([
        'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
        "EndTurn",
      ]);
      expect(observed.replay?.chosenActionDisplay).toBe("EndTurn");
    } finally {
      mounted.unmount();
    }
  });

  it("loads v2 action_format='legal_action' artifacts with structured wire actions and renders Replay controls cleanly", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ hand: [CARD_MARCH, CARD_RAGE] })],
    });
    const tacticAction: LegalAction = { SelectTactic: { tactic_id: "early_bird" } };
    const playAction: LegalAction = { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } };
    const moveAction: LegalAction = { Move: { target: { q: 1, r: 0 }, cost: 2 } };
    const endTurnAction: LegalAction = "EndTurn";

    const v2Artifact = {
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 77, outcome: "ended", steps: 2 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "gameStarted", seed: 77, hero: "arythea" }],
            state: baseState,
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "tacticSelected", player_id: "player_0", tactic_id: "early_bird" }],
            state: baseState,
            legal_actions: [tacticAction, { SelectTactic: { tactic_id: "rethink" } }],
            chosen_action_index: 0,
            chosen_action: tacticAction,
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "turnEnded", player_id: "player_0" }],
            state: baseState,
            legal_actions: [playAction, moveAction, endTurnAction],
            chosen_action_index: 2,
            chosen_action: endTurnAction,
          },
        },
      ],
    };

    const validation = validateReplayArtifact(v2Artifact);
    expect(validation.ok).toBe(true);
    if (!validation.ok) return;

    const observed: {
      game: GameContextValue | null;
      replay: ReplayContextValue | null;
    } = { game: null, replay: null };

    function Inspector() {
      observed.game = useContext(GameContext);
      observed.replay = useContext(ReplayContext);
      return (
        <>
          <ReplayControls />
          <PolicyInfoPanel />
        </>
      );
    }

    const mounted = mountInDom(
      <ReplayProvider artifact={validation.artifact} playerId="player_0" artifactName="v2.json">
        <Inspector />
      </ReplayProvider>
    );

    try {
      expect(observed.replay?.actionFormat).toBe(REPLAY_ACTION_FORMAT_LEGAL_ACTION);
      expect(observed.game?.legalActions).toEqual([]);
      expect(observed.replay?.legalActions).toEqual([]);
      expect(observed.replay?.displayLegalActions).toEqual([]);
      expect(observed.replay?.chosenActionDisplay).toBeNull();

      act(() => {
        observed.replay?.goToFrame(1);
      });
      expect(observed.game?.legalActions).toEqual([]);
      expect(observed.replay?.legalActions).toEqual([
        tacticAction,
        { SelectTactic: { tactic_id: "rethink" } },
      ]);
      expect(observed.replay?.displayLegalActions).toEqual([]);
      expect(observed.replay?.chosenActionDisplay).toBe("Tactic: Early Bird");
      expect(mounted.container.querySelector('[data-testid="replay-chosen-action"]')?.textContent).toBe(
        "Tactic: Early Bird"
      );

      act(() => {
        observed.replay?.goToFrame(2);
      });
      expect(observed.game?.legalActions).toEqual([]);
      expect(observed.replay?.legalActions).toEqual([playAction, moveAction, endTurnAction]);
      expect(observed.replay?.chosenActionDisplay).toBe("End Turn");
      expect(mounted.container.querySelector('[data-testid="replay-chosen-action"]')?.textContent).toBe(
        "End Turn"
      );
    } finally {
      mounted.unmount();
    }

    // Post-choice replay frame with recorded ResolveHexCostReduction candidates must not
    // trigger live HexCostReductionOverlay once player.pending is null.
    const postChoiceArtifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 77, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [],
            state: baseState,
            legal_actions: [
              { ResolveHexCostReduction: { coordinate: { q: 1, r: 0 } } },
              "Undo",
            ],
            chosen_action_index: 0,
            chosen_action: { ResolveHexCostReduction: { coordinate: { q: 1, r: 0 } } },
          },
        },
      ],
    };
    const overlayObserved: {
      game: GameContextValue | null;
      replay: ReplayContextValue | null;
    } = { game: null, replay: null };
    function OverlaySpy() {
      overlayObserved.game = useContext(GameContext);
      overlayObserved.replay = useContext(ReplayContext);
      return <HexCostReductionOverlay />;
    }
    const overlayMounted = mountInDom(
      <ReplayProvider artifact={postChoiceArtifact} playerId="player_0">
        <OverlayProvider>
          <OverlaySpy />
        </OverlayProvider>
      </ReplayProvider>
    );
    try {
      expect(overlayObserved.game?.legalActions).toEqual([]);
      expect(overlayObserved.replay?.legalActions).toEqual([
        { ResolveHexCostReduction: { coordinate: { q: 1, r: 0 } } },
        "Undo",
      ]);
      expect(overlayMounted.container.textContent).not.toContain(
        "Select Hex for Cost Reduction"
      );
    } finally {
      overlayMounted.unmount();
    }

    // Incomplete outer-wire-shaped payloads in v2 artifacts stay unvalidated and fall back safely,
    // while free-powered artifacts (mana_color: null) format properly.
    const incompletePayloadArtifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 78, outcome: "ended", steps: 2 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            legal_actions: [{ PlayCardBasic: { card_id: CARD_MARCH } }],
            chosen_action_index: 0,
            chosen_action: { PlayCardBasic: { card_id: CARD_MARCH } },
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            legal_actions: [{ PlayCardPowered: { hand_index: 0, card_id: "ruby_ring", mana_color: null } }],
            chosen_action_index: 0,
            chosen_action: { PlayCardPowered: { hand_index: 0, card_id: "ruby_ring", mana_color: null } },
          },
        },
      ],
    };
    const incompleteObserved: {
      game: GameContextValue | null;
      replay: ReplayContextValue | null;
    } = { game: null, replay: null };
    function IncompleteSpy() {
      incompleteObserved.game = useContext(GameContext);
      incompleteObserved.replay = useContext(ReplayContext);
      return null;
    }
    const incompleteMounted = mountInDom(
      <ReplayProvider artifact={incompletePayloadArtifact} playerId="player_0">
        <IncompleteSpy />
      </ReplayProvider>
    );
    try {
      expect(incompleteObserved.game?.legalActions).toEqual([]);
      expect(incompleteObserved.replay?.legalActions).toEqual([{ PlayCardBasic: { card_id: CARD_MARCH } }]);
      expect(incompleteObserved.replay?.chosenActionDisplay).toBe('{"PlayCardBasic":{"card_id":"march"}}');

      act(() => {
        incompleteObserved.replay?.goToFrame(1);
      });
      expect(incompleteObserved.replay?.chosenActionDisplay).toBe("Play Ruby Ring (free powered)");
    } finally {
      incompleteMounted.unmount();
    }
  });

  it("validates artifact_version, action_format boundaries, and multi-player frame alignment", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0", "player_1"],
      players: [
        createMinimalPlayer({ id: "player_0" }),
        createMinimalPlayer({ id: "player_1" }),
      ],
    });

    const debugInV2 = validateReplayArtifact({
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            legal_actions: ['PlayCardBasic { hand_index: 0, card_id: CardId("march") }'],
          },
        },
      ],
    });
    expect(debugInV2.ok).toBe(false);
    if (!debugInV2.ok) {
      expect(debugInV2.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const debugChosenInV2 = validateReplayArtifact({
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            chosen_action: 'SelectTactic { tactic_id: TacticId("early_bird") }',
          },
        },
      ],
    });
    expect(debugChosenInV2.ok).toBe(false);

    // Reject non-wire shapes (null payload, arrays, empty strings) in v2 legal_action artifacts
    for (const invalidAction of [
      { PlayCardBasic: null },
      [],
      "",
      42,
    ]) {
      const invalidLegalActions = validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
        action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              state: baseState,
              legal_actions: [invalidAction],
            },
          },
        ],
      });
      expect(invalidLegalActions.ok).toBe(false);

      const invalidChosenAction = validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
        action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              state: baseState,
              chosen_action: invalidAction,
            },
          },
        ],
      });
      expect(invalidChosenAction.ok).toBe(false);
    }

    const unknownActionFormat = validateReplayArtifact({
      action_format: "unknown_future_format",
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: baseState },
        },
      ],
    });
    expect(unknownActionFormat.ok).toBe(false);
    if (!unknownActionFormat.ok) {
      expect(unknownActionFormat.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const badVersionMismatch = validateReplayArtifact({
      artifact_version: REPLAY_ARTIFACT_VERSION_LEGACY,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: baseState },
        },
      ],
    });
    expect(badVersionMismatch.ok).toBe(false);
    if (!badVersionMismatch.ok) {
      expect(badVersionMismatch.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const v2MissingFormat = validateReplayArtifact({
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: baseState },
        },
      ],
    });
    expect(v2MissingFormat.ok).toBe(false);
    if (!v2MissingFormat.ok) {
      expect(v2MissingFormat.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const objectInLegacy = validateReplayArtifact({
      run: { seed: 1, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            legal_actions: [{ Move: { target: { q: 0, r: 0 }, cost: 2 } }],
          },
        },
      ],
    });
    expect(objectInLegacy.ok).toBe(false);
    if (!objectInLegacy.ok) {
      expect(objectInLegacy.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    for (const invalidIndex of [-1, 0.5, Number.MAX_SAFE_INTEGER + 1]) {
      const badIndex = validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
        action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              state: baseState,
              chosen_action_index: invalidIndex,
            },
          },
        ],
      });
      expect(badIndex.ok).toBe(false);
      if (!badIndex.ok) {
        expect(badIndex.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
      }
    }

    // Multi-player interleaved messageLog aligns per-player frames without cross-player index skew
    const multiPlayerArtifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
      action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
      run: { seed: 5, outcome: "ended", steps: 2 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: baseState, events: [] },
        },
        {
          player_id: "player_1",
          message_type: "state_update",
          payload: {
            state: baseState,
            events: [],
            legal_actions: ["EndTurn"],
            chosen_action_index: 0,
            chosen_action: "EndTurn",
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            events: [],
            legal_actions: [{ Explore: { target_center: { q: 1, r: -1 } } }],
            chosen_action_index: 0,
            chosen_action: { Explore: { target_center: { q: 1, r: -1 } } },
          },
        },
      ],
    };

    const mpObserved: { replay: ReplayContextValue | null } = {
      replay: null,
    };
    function MpInspector() {
      mpObserved.replay = useContext(ReplayContext);
      return null;
    }
    const mpMounted = mountInDom(
      <ReplayProvider artifact={multiPlayerArtifact} playerId="player_0">
        <MpInspector />
      </ReplayProvider>
    );
    try {
      expect(mpObserved.replay?.totalFrames).toBe(2);
      act(() => {
        mpObserved.replay?.goToFrame(1);
      });
      // Frame 1 for player_0 is messageLog[2] ("Explore"), NOT messageLog[1] ("EndTurn" for player_1)
      expect(mpObserved.replay?.chosenActionDisplay).toBe("Explore");
      expect(mpObserved.replay?.legalActions).toEqual([
        { Explore: { target_center: { q: 1, r: -1 } } },
      ]);
    } finally {
      mpMounted.unmount();
    }
  });

  it("renders PolicyInfoPanel safely and shows action format metadata in ReplayLoadScreen for both artifact types", async () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0"],
      players: [createMinimalPlayer({ hand: [CARD_MARCH] })],
    });
    const policyArtifact: ArtifactData = {
      run: { seed: 11, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: { state: baseState, events: [] },
          policy_info: {
            chosen_index: 0,
            chosen_action: { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } },
            entropy: 0.42,
            actions: [
              {
                action: { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } },
                prob: 0.75,
                logit: 1.2,
              },
              {
                action: "EndTurn",
                prob: 0.25,
                logit: 0.1,
              },
            ],
          },
        },
      ],
    };

    const policyObserved: { replay: ReplayContextValue | null } = {
      replay: null,
    };
    function PolicySpy() {
      policyObserved.replay = useContext(ReplayContext);
      return <PolicyInfoPanel />;
    }
    const policyMounted = mountInDom(
      <ReplayProvider artifact={policyArtifact} playerId="player_0">
        <PolicySpy />
      </ReplayProvider>
    );
    try {
      expect(policyObserved.replay?.actionFormat).toBe(REPLAY_ACTION_FORMAT_NONE);
      expect(policyMounted.container.textContent).toContain("Play March (basic)");
      expect(policyMounted.container.textContent).toContain("End Turn");
    } finally {
      policyMounted.unmount();
    }

    // Verify ReplayLoadScreen displays legacy vs v2 action format badges cleanly
    const legacyJson = JSON.stringify({
      run: { seed: 42, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            legal_actions: ['PlayCardBasic { hand_index: 0, card_id: CardId("march") }'],
            chosen_action_index: 0,
            chosen_action: 'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
          },
        },
      ],
    });

    const originalFetch = globalThis.fetch;
    try {
      const mountAndLoadArtifact = async (payloadJson: string, expectedLabel: string) => {
        globalThis.fetch = (async () =>
          new Response(
            JSON.stringify([
              { path: "sample.json", name: "sample.json", dir: 0, size: 128, mtime: "2026-12-10T00:00:00Z" },
            ]),
            { status: 200 }
          )) as unknown as typeof fetch;

        const loadDom = mountInDom(<ReplayLoadScreen onLoad={() => {}} />);
        try {
          await act(async () => {
            await Promise.resolve();
            await Promise.resolve();
          });

          globalThis.fetch = (async () =>
            new Response(payloadJson, { status: 200 })) as unknown as typeof fetch;
          const loadBtn = loadDom.container.querySelector(
            ".replay-load-screen__load-button"
          ) as HTMLButtonElement | null;
          expect(loadBtn).not.toBeNull();
          await act(async () => {
            loadBtn?.click();
            await Promise.resolve();
            await Promise.resolve();
          });
          expect(
            loadDom.container.querySelector('[data-testid="replay-load-action-format"]')?.textContent
          ).toContain(expectedLabel);
        } finally {
          loadDom.unmount();
        }
      };

      await mountAndLoadArtifact(legacyJson, "Display-only debug strings (legacy)");

      const v2Json = JSON.stringify({
        artifact_version: REPLAY_ARTIFACT_VERSION_CURRENT,
        action_format: REPLAY_ACTION_FORMAT_LEGAL_ACTION,
        run: { seed: 42, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              state: baseState,
              legal_actions: [{ PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } }, "EndTurn"],
              chosen_action_index: 1,
              chosen_action: "EndTurn",
            },
          },
        ],
      });
      await mountAndLoadArtifact(v2Json, "Structured LegalAction (v2)");
    } finally {
      globalThis.fetch = originalFetch;
    }
  });
});
