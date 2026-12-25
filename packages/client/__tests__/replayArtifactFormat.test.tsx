import { describe, expect, it } from "bun:test";
import { act, useContext } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CARD_MARCH,
  CARD_RAGE,
} from "@mage-knight/shared";
import {
  createCityHexState,
  createMinimalPlayer,
  createMinimalState,
  TEST_CARD_CRYSTAL_MASTERY,
  TEST_CARD_REFRESHING_WALK,
  TEST_RUINS_TOKEN_ALTAR_BLUE,
} from "./helpers/clientStateFixtures";
import { mountInDom } from "./helpers/domTestHarness";
import {
  isCombatCooperativeFields,
  isCooperativeAssaultState,
} from "../src/rust/decodeServerMessage";
import {
  REPLAY_ARTIFACT_VERSION,
  REPLAY_ERROR_INVALID_STRUCTURE,
  REPLAY_ERROR_LEGACY_EVENTS,
  REPLAY_ERROR_LIGHTWEIGHT_FORMAT,
  REPLAY_ERROR_NO_FRAMES,
  REPLAY_ERROR_UNSUPPORTED_VERSION,
  ReplayProvider,
  validateReplayArtifact,
  type ArtifactData,
} from "../src/contexts/ReplayProvider";
import { GameContext } from "../src/contexts/GameContext";
import { ReplayContext } from "../src/contexts/ReplayContext";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
import { CardInteractionProvider } from "../src/components/CardInteraction";
import { ChoiceSelection } from "../src/components/Overlays/ChoiceSelection";
import { PlunderDecisionOverlay } from "../src/components/Overlays/PlunderDecisionOverlay";
import {
  NOTIFICATION_ROUND_END,
  NOTIFICATION_TURN_CHANGE,
  deriveTurnNotification,
} from "../src/contexts/TurnNotificationContext";
import {
  RUST_EVENT_DARKNESS_CHECK,
  RUST_EVENT_ROUND_ENDED,
  RUST_EVENT_TURN_STARTED,
} from "../src/rust";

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
    artifact_version: REPLAY_ARTIFACT_VERSION,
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
                selectedTactic: "early_bird",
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
      expect(text).toContain("Krang took the tactic Early Bird");
      expect(text).toContain("Round 1, Day: Krang's turn");
      expect(text).toContain("Krang played March for Move 2");
      expect(text).toContain("Krang moved");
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

  it("accepts artifact_version 2 wire actions and float policy_info, and rejects unversioned, debug-string, and malformed payloads", () => {
    const validateFrame = (
      legalActions: unknown,
      stateFields: object = {},
      entryFields: object = {},
      payloadFields: object = {},
      topLevel: object = { artifact_version: REPLAY_ARTIFACT_VERSION }
    ) =>
      validateReplayArtifact({
        ...topLevel,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              state: { ...createMinimalState(), ...stateFields },
              events: [],
              legal_actions: legalActions,
              ...payloadFields,
            },
            ...entryFields,
          },
        ],
      });
    const propose = {
      hex_coord: { q: 2, r: 0 },
      invited_player_idxs: [1],
      distribution: [
        [0, 2],
        [1, 1],
      ],
    };

    const accepted = validateFrame(
      [
        "EndTurn",
        { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } },
        { ProposeCooperativeAssault: propose },
        { RespondToCooperativeProposal: { accept: false } },
      ],
      {},
      {},
      { chosen_action_index: 1, chosen_action: { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } } }
    );
    expect(accepted.ok).toBe(true);

    // Unversioned artifact (even with unit-variant-only legal_actions) must be rejected by version gate
    for (const badVersion of [{}, { artifact_version: 1 }, { artifact_version: 3 }, { artifact_version: "2" }]) {
      const result = validateFrame(["EndTurn"], {}, {}, {}, badVersion);
      expect(result.ok ? "accepted" : result.code, JSON.stringify(badVersion)).toBe(
        REPLAY_ERROR_UNSUPPORTED_VERSION
      );
      if (!result.ok) {
        expect(result.message).toContain("mk-cli --replay");
      }
    }

    // Legacy mk-cli debug strings inside an artifact_version: 2 envelope are rejected explicitly
    const debugString = 'PlayCardBasic { hand_index: 0, card_id: CardId("march") }';
    for (const [label, result] of [
      ["legal_actions", validateFrame([debugString])],
      ["chosen_action", validateFrame(["EndTurn"], {}, {}, { chosen_action: debugString })],
      [
        "policy_info.chosen_action",
        validateFrame([], {}, {
          policy_info: {
            chosen_index: 0,
            chosen_action: debugString,
            entropy: 0.42,
            actions: [{ action: "EndTurn", prob: 0.75, logit: -0.15 }],
          },
        }),
      ],
      [
        "policy_info.actions",
        validateFrame([], {}, {
          policy_info: {
            chosen_index: 0,
            chosen_action: "EndTurn",
            entropy: 0.42,
            actions: [{ action: debugString, prob: 0.75, logit: -0.15 }],
          },
        }),
      ],
    ] as const) {
      expect(result.ok ? "accepted" : result.code, label).toBe(REPLAY_ERROR_UNSUPPORTED_VERSION);
    }

    const proposal = {
      initiatorId: "player_0",
      initiatorIdx: 0,
      hexCoord: { q: 2, r: 0 },
      invitedPlayerIds: ["player_1"],
      invitedPlayerIdxs: [1],
      distribution: [{ playerId: "player_0", playerIdx: 0, enemyCount: 1 }],
      acceptedPlayerIds: [],
      acceptedPlayerIdxs: [],
    };
    expect(validateFrame([], { pendingCooperativeAssault: proposal }).ok).toBe(true);
    const malformedProposal = validateFrame([], {
      pendingCooperativeAssault: { ...proposal, distribution: null },
    });
    expect(malformedProposal.ok ? "accepted" : malformedProposal.code).toBe(
      REPLAY_ERROR_INVALID_STRUCTURE
    );

    // Valid policy_info with float fields (prob, logit, entropy) and malformed variants
    const validatePolicy = (policyInfo: unknown) =>
      validateFrame([], {}, { policy_info: policyInfo });
    const policyEntry = (action: unknown, prob: unknown = 0.75, logit: unknown = -0.15) => ({
      action,
      prob,
      logit,
    });
    expect(validatePolicy(null).ok).toBe(true);
    expect(
      validatePolicy({
        chosen_index: 0,
        chosen_action: "EndTurn",
        entropy: 0.42,
        actions: [
          policyEntry("EndTurn", 0.75, -0.15),
          policyEntry({ ProposeCooperativeAssault: propose }, 0.25, -1.25),
        ],
      }).ok
    ).toBe(true);
    for (const malformedPolicy of [
      "EndTurn",
      {},
      { chosen_index: -1, chosen_action: "EndTurn", entropy: 0.42, actions: [] },
      { chosen_index: 0.5, chosen_action: "EndTurn", entropy: 0.42, actions: [] },
      { chosen_index: 0, chosen_action: null, entropy: 0.42, actions: [] },
      { chosen_index: 0, chosen_action: { ProposeCooperativeAssault: {} }, entropy: 0.42, actions: [] },
      { chosen_index: 0, chosen_action: "EndTurn", entropy: Number.NaN, actions: [] },
      { chosen_index: 0, chosen_action: "EndTurn", entropy: Number.POSITIVE_INFINITY, actions: [] },
      { chosen_index: 0, chosen_action: "EndTurn", entropy: 0.42, actions: [null] },
      { chosen_index: 0, chosen_action: "EndTurn", entropy: 0.42, actions: [policyEntry(null)] },
      {
        chosen_index: 0,
        chosen_action: "EndTurn",
        entropy: 0.42,
        actions: [policyEntry({ ProposeCooperativeAssault: null })],
      },
      {
        chosen_index: 0,
        chosen_action: "EndTurn",
        entropy: 0.42,
        actions: [policyEntry("EndTurn", Number.NaN, 0)],
      },
      {
        chosen_index: 0,
        chosen_action: "EndTurn",
        entropy: 0.42,
        actions: [policyEntry("EndTurn", 0.5, "0.1")],
      },
    ]) {
      const result = validatePolicy(malformedPolicy);
      expect(result.ok ? "accepted" : result.code, JSON.stringify(malformedPolicy)).toBe(
        REPLAY_ERROR_INVALID_STRUCTURE
      );
    }

    for (const badChosen of [
      { chosen_action: null },
      { chosen_action: { PlayCardBasic: null } },
      { chosen_action: { ProposeCooperativeAssault: {} } },
      { chosen_action_index: -1 },
      { chosen_action_index: 1.5 },
      { chosen_action_index: "0" },
    ]) {
      const result = validateFrame(["EndTurn"], {}, {}, badChosen);
      expect(result.ok ? "accepted" : result.code, JSON.stringify(badChosen)).toBe(
        REPLAY_ERROR_INVALID_STRUCTURE
      );
    }

    for (const malformed of [
      null,
      "EndTurn",
      [null],
      [{ ProposeCooperativeAssault: null }],
      [{ ProposeCooperativeAssault: { ...propose, hex_coord: null } }],
      [{ ProposeCooperativeAssault: { ...propose, distribution: [null] } }],
      [{ RespondToCooperativeProposal: {} }],
      [{ ResolveVolkareAttack: { decision: null } }],
      [{ "lowercase": {} }],
      [{ TooMany: {}, Keys: {} }],
      [{ ArrayPayload: [] }],
    ]) {
      const result = validateFrame(malformed);
      expect(result.ok ? "accepted" : result.code, JSON.stringify(malformed)).toBe(
        REPLAY_ERROR_INVALID_STRUCTURE
      );
    }
  });

  it("keeps GameContext.legalActions empty in replay mode so live decision overlays never mount", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0"],
      players: [
        createMinimalPlayer({
          id: "player_0",
          pending: {
            kind: "choice",
            label: "Choose reward",
            options: ["Option A", "Option B"],
          },
        }),
      ],
    });
    const recordedActions = [
      { ResolveChoice: { choice_index: 0 } },
      { ResolveChoice: { choice_index: 1 } },
      "PlunderSite",
      "DeclinePlunder",
    ] as ArtifactData["messageLog"][number]["payload"]["legal_actions"];
    const artifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 42, outcome: "in_progress", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            events: [],
            legal_actions: recordedActions,
            chosen_action_index: 2,
            chosen_action: "PlunderSite",
          },
        },
      ],
    };

    const observed: {
      gameActions: unknown[];
      replayActions: readonly unknown[];
      chosen: unknown;
      chosenIndex: number | null;
    } = {
      gameActions: ["sentinel"],
      replayActions: [],
      chosen: null,
      chosenIndex: null,
    };
    function Probe() {
      const game = useContext(GameContext);
      const replay = useContext(ReplayContext);
      observed.gameActions = game?.legalActions ?? [];
      observed.replayActions = replay?.currentLegalActions ?? [];
      observed.chosen = replay?.currentChosenAction ?? null;
      observed.chosenIndex = replay?.currentChosenActionIndex ?? null;
      return null;
    }

    const mounted = mountInDom(
      <ReplayProvider artifact={artifact} playerId="player_0">
        <CardInteractionProvider>
          <Probe />
          <ChoiceSelection />
          <PlunderDecisionOverlay />
        </CardInteractionProvider>
      </ReplayProvider>
    );
    try {
      expect(observed.gameActions).toEqual([]);
      expect(observed.replayActions).toEqual(recordedActions ?? []);
      expect(observed.chosen).toBe("PlunderSite");
      expect(observed.chosenIndex).toBe(2);
      expect(mounted.container.textContent).not.toContain("Plunder this village?");
      expect(mounted.container.textContent).not.toContain("Option A");
      expect(mounted.container.textContent).not.toContain("Option B");
    } finally {
      mounted.unmount();
    }
  });

  it("logs formatted chosenAction from extracted ReplayFrame even when messageLog has non-state_update or other-player entries", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0", "player_1"],
      players: [
        createMinimalPlayer({ id: "player_0" }),
        createMinimalPlayer({ id: "player_1" }),
      ],
    });
    const chosen = { PlayCardBasic: { hand_index: 0, card_id: CARD_MARCH } };
    const artifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 7, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_1",
          message_type: "pong",
          payload: {},
        },
        {
          player_id: "player_1",
          message_type: "state_update",
          payload: {
            state: baseState,
            events: [],
            chosen_action: "EndTurn",
            chosen_action_index: 0,
            legal_actions: ["EndTurn"],
          },
        },
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            state: baseState,
            events: [],
            chosen_action: chosen,
            chosen_action_index: 0,
            legal_actions: [chosen],
          },
        },
      ],
    };

    const loggedHeaders: string[] = [];
    const origGroupCollapsed = console.groupCollapsed;
    const origLog = console.log;
    const origGroupEnd = console.groupEnd;
    console.groupCollapsed = (...args: unknown[]) => {
      loggedHeaders.push(String(args[0]));
    };
    console.log = () => {};
    console.groupEnd = () => {};

    const mounted = mountInDom(
      <ReplayProvider artifact={artifact} playerId="player_0">
        <div />
      </ReplayProvider>
    );
    try {
      expect(loggedHeaders).toEqual(["[Replay] Frame 0/0 → Play March (basic)"]);
    } finally {
      mounted.unmount();
      console.groupCollapsed = origGroupCollapsed;
      console.log = origLog;
      console.groupEnd = origGroupEnd;
    }
  });

  it("rejects malformed artifacts and empty messageLog artifacts explicitly", () => {
    const malformed = validateReplayArtifact({ foo: "bar" });
    expect(malformed.ok).toBe(false);
    if (!malformed.ok) {
      expect(malformed.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const emptyFrames = validateReplayArtifact({
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 1, outcome: "ended", steps: 0 },
      messageLog: [],
    });
    expect(emptyFrames.ok).toBe(false);
    if (!emptyFrames.ok) {
      expect(emptyFrames.code).toBe(REPLAY_ERROR_NO_FRAMES);
    }

    const missingPlayers = validateReplayArtifact({
      artifact_version: REPLAY_ARTIFACT_VERSION,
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
      artifact_version: REPLAY_ARTIFACT_VERSION,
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
      artifact_version: REPLAY_ARTIFACT_VERSION,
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
      artifact_version: REPLAY_ARTIFACT_VERSION,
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
      artifact_version: REPLAY_ARTIFACT_VERSION,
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

  it("normalizes missing tile rotation in pre-#88 replay frames to 0 at the JSON boundary", () => {
    const baseState = createMinimalState();
    const legacyTile = JSON.parse(
      JSON.stringify({ centerCoord: { q: 0, r: 0 }, revealed: true, tileId: "starting_a" })
    ) as typeof baseState.map.tiles[number];
    const rotatedTile = {
      centerCoord: { q: 1, r: -3 },
      revealed: true,
      tileId: "countryside_1" as const,
      rotation: 3,
    };
    const artifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 42, outcome: "ended", steps: 1 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [{ type: "gameStarted", seed: 42, hero: "krang" }],
            state: {
              ...baseState,
              map: {
                ...baseState.map,
                tiles: [legacyTile, rotatedTile],
              },
            },
          },
        },
      ],
    };

    let observedTiles: typeof baseState.map.tiles = [];
    function TilesProbe() {
      const ctx = useContext(GameContext);
      observedTiles = ctx?.state?.map.tiles ?? [];
      return null;
    }

    const validation = validateReplayArtifact(artifact);
    expect(validation.ok).toBe(true);
    if (!validation.ok) return;

    const mounted = mountInDom(
      <ReplayProvider artifact={validation.artifact} playerId="player_0">
        <TilesProbe />
      </ReplayProvider>
    );
    try {
      expect(observedTiles).toHaveLength(2);
      expect(observedTiles[0]?.rotation).toBe(0);
      expect(observedTiles[1]?.rotation).toBe(3);
    } finally {
      mounted.unmount();
    }
  });

  it("validates and narrates replay artifacts containing darknessCheck events", () => {
    const baseState = createMinimalState();
    const validArtifact: ArtifactData = {
      artifact_version: REPLAY_ARTIFACT_VERSION,
      run: { seed: 42, outcome: "ended", steps: 2 },
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [
              { type: RUST_EVENT_ROUND_ENDED, round: 1 },
              {
                type: RUST_EVENT_DARKNESS_CHECK,
                round: 1,
                die_1: "red",
                die_2: "black",
                darkness_fallen: true,
              },
              {
                type: RUST_EVENT_TURN_STARTED,
                player_id: "player_0",
                round: 2,
                time_of_day: "night",
              },
            ],
            state: baseState,
          },
        },
      ],
    };

    const validation = validateReplayArtifact(validArtifact);
    expect(validation.ok).toBe(true);
    if (!validation.ok) return;

    const mounted = mountInDom(
      <ReplayProvider artifact={validation.artifact} playerId="player_0">
        <ActivityFeed />
      </ReplayProvider>
    );
    try {
      expect(mounted.container.textContent).toContain(
        "Round 1 Darkness Check (Red, Black): Darkness has fallen! Eternal Night begins."
      );
    } finally {
      mounted.unmount();
    }

    const malformed = validateReplayArtifact({
      ...validArtifact,
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [
              {
                type: RUST_EVENT_DARKNESS_CHECK,
                round: 1,
                die_1: 123,
                die_2: "black",
                darkness_fallen: true,
              },
            ],
            state: baseState,
          },
        },
      ],
    });
    expect(malformed.ok).toBe(false);
    if (!malformed.ok) {
      expect(malformed.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const malformedDarknessFallen = validateReplayArtifact({
      ...validArtifact,
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [
              {
                type: RUST_EVENT_DARKNESS_CHECK,
                round: 1,
                die_1: "red",
                die_2: "blue",
                darkness_fallen: "false",
              },
            ],
            state: baseState,
          },
        },
      ],
    });
    expect(malformedDarknessFallen.ok).toBe(false);
    if (!malformedDarknessFallen.ok) {
      expect(malformedDarknessFallen.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }

    const explicitFalse = validateReplayArtifact({
      ...validArtifact,
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [
              {
                type: RUST_EVENT_DARKNESS_CHECK,
                round: 1,
                die_1: "red",
                die_2: "blue",
                darkness_fallen: false,
              },
            ],
            state: baseState,
          },
        },
      ],
    });
    expect(explicitFalse.ok).toBe(true);

    const missingDarknessFallen = validateReplayArtifact({
      ...validArtifact,
      messageLog: [
        {
          player_id: "player_0",
          message_type: "state_update",
          payload: {
            events: [
              {
                type: RUST_EVENT_DARKNESS_CHECK,
                round: 1,
                die_1: "red",
                die_2: "blue",
              },
            ],
            state: baseState,
          },
        },
      ],
    });
    expect(missingDarknessFallen.ok).toBe(false);
    if (!missingDarknessFallen.ok) {
      expect(missingDarknessFallen.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
    }
  });

  it("validates offers.monasteryAdvancedActions and rejects pre-change or malformed replay offers", () => {
    const baseState = createMinimalState();
    const wrapOffers = (offers: unknown) =>
      validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION,
        run: { seed: 42, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              events: [],
              state: { ...baseState, offers },
            },
          },
        ],
      });

    const populated = wrapOffers({
      ...baseState.offers,
      monasteryAdvancedActions: [TEST_CARD_REFRESHING_WALK, TEST_CARD_CRYSTAL_MASTERY],
    });
    expect(populated.ok).toBe(true);

    const legacyOffers = {
      units: baseState.offers.units,
      advancedActions: baseState.offers.advancedActions,
      spells: baseState.offers.spells,
    };
    const malformedCases: unknown[] = [
      undefined,
      null,
      legacyOffers,
      { ...baseState.offers, monasteryAdvancedActions: null },
      { ...baseState.offers, monasteryAdvancedActions: [123] },
      { ...baseState.offers, monasteryAdvancedActions: [""] },
      { ...baseState.offers, units: [123] },
    ];
    for (const badOffers of malformedCases) {
      const result = wrapOffers(badOffers);
      expect(result.ok, JSON.stringify(badOffers)).toBe(false);
      if (!result.ok) {
        expect(result.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
        expect(result.message).toContain("offers.monasteryAdvancedActions");
      }
    }
  });

  it("validates map.hexes[*].ruinsToken and rejects pre-change or malformed replay hexes", () => {
    const baseState = createMinimalState();
    const validHex = createCityHexState({ coord: { q: 0, r: 0 } });
    const wrapHexes = (hexes: Record<string, unknown>) =>
      validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION,
        run: { seed: 42, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              events: [],
              state: { ...baseState, map: { ...baseState.map, hexes } },
            },
          },
        ],
      });

    expect(
      wrapHexes({
        "0,0": { ...validHex, ruinsToken: null },
        "1,0": { ...validHex, coord: { q: 1, r: 0 }, ruinsToken: { isRevealed: false, tokenId: null } },
        "0,1": {
          ...validHex,
          coord: { q: 0, r: 1 },
          ruinsToken: { isRevealed: true, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE },
        },
      }).ok
    ).toBe(true);

    const legacyHex = Object.fromEntries(
      Object.entries(validHex).filter(([key]) => key !== "ruinsToken")
    );
    const malformedHexes: unknown[] = [
      legacyHex,
      { ...validHex, ruinsToken: "altar_blue" },
      { ...validHex, ruinsToken: { isRevealed: false, tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE } },
      { ...validHex, ruinsToken: { isRevealed: true, tokenId: null } },
      { ...validHex, ruinsToken: { isRevealed: true, tokenId: "" } },
      { ...validHex, ruinsToken: { isRevealed: "yes", tokenId: TEST_RUINS_TOKEN_ALTAR_BLUE } },
    ];
    for (const badHex of malformedHexes) {
      const result = wrapHexes({ "0,0": badHex });
      expect(result.ok, JSON.stringify(badHex)).toBe(false);
      if (!result.ok) {
        expect(result.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
        expect(result.message).toContain("ruinsToken");
      }
    }
  });

  it("validates cooperative fields on replay state_update combat snapshots", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0", "player_1"],
      players: [
        createMinimalPlayer({ id: "player_0" }),
        createMinimalPlayer({ id: "player_1" }),
      ],
    });
    const wrapCombat = (combat: unknown) =>
      validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              events: [],
              state: { ...baseState, combat },
            },
          },
        ],
      });

    expect(
      wrapCombat({
        phase: "attack",
        enemies: [],
        woundsThisCombat: 0,
        fameGained: 0,
        isAtFortifiedSite: true,
        isWallFortified: false,
        declaredAttackTargets: null,
        declaredAttackType: null,
        declaredAttackArmorNeeded: null,
        isCombatWon: false,
        cooperativeParticipants: ["player_0", "player_1"],
        activeCooperativeParticipantId: "player_0",
        enemyAssignments: { player_0: ["enemy_0"] },
      }).ok
    ).toBe(true);

    const badCombats: unknown[] = [
      { cooperativeParticipants: ["player_0", ""] },
      { activeCooperativeParticipantId: 42 },
      { enemyAssignments: { player_0: "enemy_0" } },
      "not-an-object",
    ];
    for (const badCombat of badCombats) {
      const result = wrapCombat(badCombat);
      expect(result.ok, JSON.stringify(badCombat)).toBe(false);
      if (!result.ok) {
        expect(result.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
        expect(result.message).toContain("combat");
      }
    }
  });

  it("validates top-level cooperativeAssault in both decodeServerMessage and ReplayProvider", () => {
    const valid = {
      cityCoord: { q: 2, r: 0 },
      participants: ["player_0", "player_1"],
      activeParticipantId: "player_0",
      challengedRampagingHexes: [{ q: 1, r: 0 }],
    };
    expect(isCooperativeAssaultState(valid)).toBe(true);
    expect(isCooperativeAssaultState({ ...valid, activeParticipantId: "" })).toBe(false);
    expect(isCooperativeAssaultState({ ...valid, participants: [123] })).toBe(false);
    expect(isCooperativeAssaultState({ ...valid, challengedRampagingHexes: ["bad"] })).toBe(false);
    expect(isCombatCooperativeFields({ cooperativeParticipants: ["player_0"] })).toBe(true);
    expect(isCombatCooperativeFields({ enemyAssignments: { player_0: [42] } })).toBe(false);

    const baseState = createMinimalState({
      turnOrder: ["player_0", "player_1"],
      players: [
        createMinimalPlayer({ id: "player_0" }),
        createMinimalPlayer({ id: "player_1" }),
      ],
    });
    const wrapCoop = (cooperativeAssault: unknown) =>
      validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              events: [],
              state: { ...baseState, cooperativeAssault },
            },
          },
        ],
      });
    expect(wrapCoop(valid).ok).toBe(true);
    const bad = wrapCoop({ ...valid, cityCoord: { q: 1.5, r: 0 } });
    expect(bad.ok).toBe(false);
    if (!bad.ok) {
      expect(bad.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
      expect(bad.message).toContain("cooperativeAssault");
    }
  });

  it("validates KNOWN_EVENT_STRING_FIELDS for PvP combat events in ReplayProvider", () => {
    const baseState = createMinimalState({
      turnOrder: ["player_0", "player_1"],
      players: [
        createMinimalPlayer({ id: "player_0" }),
        createMinimalPlayer({ id: "player_1" }),
      ],
    });
    const wrapEvents = (events: unknown[]) =>
      validateReplayArtifact({
        artifact_version: REPLAY_ARTIFACT_VERSION,
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: { events, state: baseState },
          },
        ],
      });

    const validEvents = [
      {
        type: "pvpAttackDeclared",
        attacker_id: "player_0",
        blocker_id: "player_1",
        phase: "rangedSiege",
      },
      { type: "pvpAttackPassed", player_id: "player_1", phase: "rangedSiege" },
      {
        type: "pvpBlockResolved",
        blocker_id: "player_1",
        attacker_id: "player_0",
        phase: "melee",
      },
      {
        type: "pvpPhaseChanged",
        phase: "melee",
        sub_phase: "attack",
        active_player_id: "player_0",
      },
      {
        type: "pvpDamageAssigned",
        attacker_id: "player_0",
        blocker_id: "player_1",
        damage: 3,
        target_unit_id: "peasants",
        wounds: 1,
      },
      {
        type: "pvpArtifactStolen",
        attacker_id: "player_0",
        blocker_id: "player_1",
        card_id: "ruby_ring",
        location: "discard",
      },
      {
        type: "pvpForcedRetreat",
        attacker_id: "player_0",
        blocker_id: "player_1",
        destination: { q: 2, r: 0 },
        damage_spent: 2,
      },
      {
        type: "pvpAttackCancelled",
        attacker_id: "player_0",
        blocker_id: "player_1",
        phase: "melee",
      },
      {
        type: "pvpCombatEnded",
        aggressor_id: "player_0",
        defender_id: "player_1",
        outcome: "victory_by_retreat",
        victor_id: "player_0",
        loser_id: "player_1",
        fame_gained: 3,
      },
    ];
    expect(wrapEvents(validEvents).ok).toBe(true);

    const invalidCases: Array<{ label: string; event: Record<string, unknown> }> = [
      {
        label: "pvpAttackDeclared non-string attacker_id",
        event: { ...validEvents[0], attacker_id: 123 },
      },
      {
        label: "pvpAttackPassed non-string phase",
        event: { ...validEvents[1], phase: 99 },
      },
      {
        label: "pvpBlockResolved non-string blocker_id",
        event: { ...validEvents[2], blocker_id: 42 },
      },
      {
        label: "pvpPhaseChanged non-string sub_phase",
        event: { ...validEvents[3], sub_phase: 7 },
      },
      {
        label: "pvpPhaseChanged non-string camelCase subPhase",
        event: { ...validEvents[3], subPhase: 7 },
      },
      {
        label: "pvpDamageAssigned non-string target_unit_id",
        event: { ...validEvents[4], target_unit_id: 99 },
      },
      {
        label: "pvpArtifactStolen non-string location",
        event: { ...validEvents[5], location: 12 },
      },
      {
        label: "pvpForcedRetreat non-string blocker_id",
        event: { ...validEvents[6], blocker_id: 12 },
      },
      {
        label: "pvpAttackCancelled non-string phase",
        event: { ...validEvents[7], phase: 3 },
      },
      {
        label: "pvpCombatEnded non-string outcome",
        event: { ...validEvents[8], outcome: 5 },
      },
    ];
    for (const { label, event } of invalidCases) {
      const result = wrapEvents([event]);
      expect(result.ok, label).toBe(false);
      if (!result.ok) {
        expect(result.code).toBe(REPLAY_ERROR_INVALID_STRUCTURE);
      }
    }
  });
});
