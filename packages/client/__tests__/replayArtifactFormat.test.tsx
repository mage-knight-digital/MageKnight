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
  REPLAY_ERROR_INVALID_STRUCTURE,
  REPLAY_ERROR_LEGACY_EVENTS,
  REPLAY_ERROR_LIGHTWEIGHT_FORMAT,
  REPLAY_ERROR_NO_FRAMES,
  ReplayProvider,
  validateReplayArtifact,
  type ArtifactData,
} from "../src/context/ReplayProvider";
import { GameContext } from "../src/context/GameContext";
import { ReplayContext } from "../src/context/ReplayContext";
import { ActivityFeed } from "../src/components/ActivityFeed/ActivityFeed";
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

  it("rejects malformed actions and proposals, and accepts wire tokens and mk-cli debug strings", () => {
    const validateFrame = (
      legalActions: unknown,
      stateFields: object = {},
      entryFields: object = {}
    ) =>
      validateReplayArtifact({
        run: { seed: 1, outcome: "ended", steps: 1 },
        messageLog: [
          {
            player_id: "player_0",
            message_type: "state_update",
            payload: {
              state: { ...createMinimalState(), ...stateFields },
              events: [],
              legal_actions: legalActions,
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

    const accepted = validateFrame([
      "EndTurn",
      'PlayCardBasic { hand_index: 0, card_id: CardId("march") }',
      { ProposeCooperativeAssault: propose },
      { RespondToCooperativeProposal: { accept: false } },
    ]);
    expect(accepted.ok).toBe(true);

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

    // The policy panel formats these actions while it renders, so they get the same check
    const validatePolicy = (policyInfo: unknown) =>
      validateFrame([], {}, { policy_info: policyInfo });
    const policyEntry = (action: unknown) => ({ action, prob: 1, logit: 0 });
    expect(validatePolicy(null).ok).toBe(true);
    expect(
      validatePolicy({
        chosen_index: 0,
        chosen_action: "EndTurn",
        entropy: 0,
        actions: [policyEntry("EndTurn"), policyEntry({ ProposeCooperativeAssault: propose })],
      }).ok
    ).toBe(true);
    for (const malformedPolicy of [
      "EndTurn",
      {},
      { actions: [null] },
      { actions: [policyEntry(null)] },
      { actions: [policyEntry({ ProposeCooperativeAssault: null })] },
    ]) {
      const result = validatePolicy(malformedPolicy);
      expect(result.ok ? "accepted" : result.code, JSON.stringify(malformedPolicy)).toBe(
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
    ]) {
      const result = validateFrame(malformed);
      expect(result.ok ? "accepted" : result.code, JSON.stringify(malformed)).toBe(
        REPLAY_ERROR_INVALID_STRUCTURE
      );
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
});
