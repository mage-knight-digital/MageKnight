import {
  useState,
  useCallback,
  useEffect,
  useRef,
  useMemo,
  type ReactNode,
} from "react";
import { isRustEvent, type ClientGameState, type RustEvent } from "@mage-knight/shared";
import { GameContext, type GameContextValue } from "./GameContext";
import type { LegalAction } from "../rust/types";
import { ReplayContext, type ReplayContextValue } from "./ReplayContext";

// ---------------------------------------------------------------------------
// Artifact types (matches Python SDK reporting.py)
// ---------------------------------------------------------------------------

interface ArtifactRunMetadata {
  seed: number;
  outcome: string;
  steps: number;
  reason?: string;
}

export interface PolicyActionEntry {
  action: LegalAction;
  prob: number;
  logit: number;
}

export interface PolicyInfo {
  chosen_index: number;
  chosen_action: LegalAction;
  entropy: number;
  actions: PolicyActionEntry[];
}

interface ArtifactMessageLogEntry {
  player_id: string;
  message_type: string;
  payload: {
    events?: unknown[];
    state?: ClientGameState;
    legal_actions?: LegalAction[];
    chosen_action?: string;
    chosen_action_index?: number;
  };
  policy_info?: PolicyInfo;
}

export interface ArtifactData {
  run: ArtifactRunMetadata;
  actionTrace?: unknown[];
  messageLog: ArtifactMessageLogEntry[];
}

// ---------------------------------------------------------------------------
// Frame extraction
// ---------------------------------------------------------------------------

interface ReplayFrame {
  state: ClientGameState;
  events: readonly RustEvent[];
  legalActions: LegalAction[];
  policyInfo?: PolicyInfo;
}

function extractFrames(artifact: ArtifactData, playerId: string): ReplayFrame[] {
  const frames: ReplayFrame[] = [];
  for (const entry of artifact.messageLog) {
    if (
      entry.player_id === playerId &&
      entry.message_type === "state_update" &&
      entry.payload?.state
    ) {
      const rawEvents = Array.isArray(entry.payload.events)
        ? entry.payload.events
        : [];
      frames.push({
        state: entry.payload.state,
        events: rawEvents.filter(isRustEvent),
        legalActions: entry.payload.legal_actions ?? [],
        policyInfo: entry.policy_info,
      });
    }
  }
  return frames;
}

/** Get unique player IDs from the artifact message log */
export function getPlayerIds(artifact: ArtifactData): string[] {
  const ids = new Set<string>();
  for (const entry of artifact.messageLog) {
    if (entry.message_type === "state_update" && entry.payload?.state) {
      ids.add(entry.player_id);
    }
  }
  return [...ids];
}

/** Basic structural validation of artifact JSON */
export function isValidArtifact(data: unknown): data is ArtifactData {
  if (typeof data !== "object" || data === null) return false;
  const obj = data as Record<string, unknown>;
  return (
    typeof obj["run"] === "object" &&
    obj["run"] !== null &&
    Array.isArray(obj["messageLog"])
  );
}

export const REPLAY_ERROR_INVALID_STRUCTURE = "invalid_structure" as const;
export const REPLAY_ERROR_LIGHTWEIGHT_FORMAT = "lightweight_replay" as const;
export const REPLAY_ERROR_NO_FRAMES = "no_frames" as const;
export const REPLAY_ERROR_LEGACY_EVENTS = "legacy_events" as const;

export type ReplayArtifactErrorCode =
  | typeof REPLAY_ERROR_INVALID_STRUCTURE
  | typeof REPLAY_ERROR_LIGHTWEIGHT_FORMAT
  | typeof REPLAY_ERROR_NO_FRAMES
  | typeof REPLAY_ERROR_LEGACY_EVENTS;

export type ReplayArtifactValidationResult =
  | {
      readonly ok: true;
      readonly artifact: ArtifactData;
      readonly playerIds: readonly string[];
    }
  | {
      readonly ok: false;
      readonly code: ReplayArtifactErrorCode;
      readonly message: string;
    };

/**
 * Validate a parsed replay JSON artifact at the load boundary.
 * Accepts only Rust-engine replay artifacts (with `run`, `messageLog`, and Rust events)
 * and fails explicitly for lightweight eval replays or legacy TS-engine event formats.
 */
export function validateReplayArtifact(data: unknown): ReplayArtifactValidationResult {
  if (typeof data === "object" && data !== null) {
    const obj = data as Record<string, unknown>;
    if (Array.isArray(obj["actions"]) && !Array.isArray(obj["messageLog"])) {
      return {
        ok: false,
        code: REPLAY_ERROR_LIGHTWEIGHT_FORMAT,
        message:
          "Lightweight replay files are not directly playable. Convert first with: mk-cli --replay <file> --to-artifact <output.json>",
      };
    }
  }

  if (!isValidArtifact(data)) {
    return {
      ok: false,
      code: REPLAY_ERROR_INVALID_STRUCTURE,
      message: "Invalid artifact format: missing 'run' or 'messageLog' fields.",
    };
  }

  const playerIds = getPlayerIds(data);
  if (playerIds.length === 0) {
    return {
      ok: false,
      code: REPLAY_ERROR_NO_FRAMES,
      message: "No state_update frames found in this artifact.",
    };
  }

  for (const entry of data.messageLog) {
    if (entry.message_type !== "state_update" || !entry.payload?.state) {
      continue;
    }
    const state = entry.payload.state as unknown;
    if (
      typeof state !== "object" ||
      state === null ||
      !Array.isArray((state as { players?: unknown }).players)
    ) {
      return {
        ok: false,
        code: REPLAY_ERROR_INVALID_STRUCTURE,
        message:
          "Invalid artifact format: state_update entry is missing a 'players' array.",
      };
    }
    const events = entry.payload.events;
    if (events === undefined) {
      continue;
    }
    if (!Array.isArray(events) || events.some((event) => !isRustEvent(event))) {
      return {
        ok: false,
        code: REPLAY_ERROR_LEGACY_EVENTS,
        message:
          "Unsupported legacy TypeScript-engine replay format. Only Rust-engine replay artifacts are supported.",
      };
    }
  }

  return {
    ok: true,
    artifact: data,
    playerIds,
  };
}

// ---------------------------------------------------------------------------
// ReplayProvider
// ---------------------------------------------------------------------------

const SPEED_OPTIONS = [0.5, 1, 2, 4, 8] as const;
const BASE_INTERVAL_MS = 1000;

// No-op functions for the GameContext
const NOOP_SEND_ACTION = () => {};
const NOOP_CLEAR_LOG = () => {};

interface ReplayProviderProps {
  artifact: ArtifactData;
  playerId: string;
  artifactName?: string;
  children: ReactNode;
}

export { SPEED_OPTIONS };

export function ReplayProvider({ artifact, playerId, artifactName, children }: ReplayProviderProps) {
  const frames = useMemo(
    () => extractFrames(artifact, playerId),
    [artifact, playerId]
  );

  const [frameIndex, setFrameIndex] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);

  const frameIndexRef = useRef(frameIndex);
  useEffect(() => {
    frameIndexRef.current = frameIndex;
  }, [frameIndex]);

  const speedRef = useRef(speed);
  useEffect(() => {
    speedRef.current = speed;
  }, [speed]);

  const maxIndex = frames.length - 1;

  // Navigation callbacks (always defined, even if frames is empty)
  const goToFrame = useCallback(
    (index: number) => {
      setFrameIndex(Math.max(0, Math.min(index, maxIndex)));
    },
    [maxIndex]
  );

  const stepForward = useCallback(() => {
    setFrameIndex((prev) => Math.min(prev + 1, maxIndex));
  }, [maxIndex]);

  const stepBack = useCallback(() => {
    setFrameIndex((prev) => Math.max(prev - 1, 0));
  }, []);

  const togglePlay = useCallback(() => {
    setIsPlaying((prev) => !prev);
  }, []);

  const handleSetSpeed = useCallback((newSpeed: number) => {
    setSpeed(newSpeed);
  }, []);

  // Auto-advance timer
  useEffect(() => {
    if (!isPlaying || frames.length === 0) return;

    const intervalId = setInterval(() => {
      if (frameIndexRef.current >= maxIndex) {
        setIsPlaying(false);
        return;
      }
      setFrameIndex((prev) => prev + 1);
    }, BASE_INTERVAL_MS / speedRef.current);

    return () => clearInterval(intervalId);
  }, [isPlaying, speed, frames.length, maxIndex]);

  // Build GameContext value from current frame
  const currentFrame = frames.length > 0 ? frames[frameIndex] : undefined;
  const currentState = currentFrame?.state ?? null;
  const frameLegalActions = currentFrame?.legalActions;
  const currentLegalActions = useMemo(
    () => frameLegalActions ?? [],
    [frameLegalActions]
  );

  // Log current frame to console for debugging (inspect in DevTools)
  useEffect(() => {
    if (frames.length === 0 || !frames[frameIndex]) return;
    const frame = frames[frameIndex]!;
    const raw = artifact.messageLog[frameIndex];
    const player = frame.state.players?.[0];
    const eventTypes = frame.events.map((e) => e.type).join(", ");
    const chosenAction = raw?.payload?.chosen_action;
    const header = chosenAction
      ? `[Replay] Frame ${frameIndex}/${frames.length - 1} → ${chosenAction}`
      : `[Replay] Frame ${frameIndex}/${frames.length - 1}`;
    console.groupCollapsed(header, eventTypes);
    console.log("State:", frame.state);
    console.log("Events:", frame.events);
    if (player) {
      console.log("Player:", {
        position: player.position,
        fame: player.fame,
        level: player.level,
        reputation: player.reputation,
        hand: player.hand,
        playArea: player.playArea,
        units: player.units,
        crystals: player.crystals,
        manaTokens: player.manaTokens,
        movePoints: player.movePoints,
        influencePoints: player.influencePoints,
        pending: player.pending,
      });
    }
    if (frame.state.combat) {
      console.log("Combat:", frame.state.combat);
    }
    const legalActions = raw?.payload?.legal_actions;
    const chosenIndex = raw?.payload?.chosen_action_index;
    if (legalActions) {
      console.log(`Legal Actions (${legalActions.length}, chose #${chosenIndex}):`, legalActions);
    }
    console.groupEnd();
  }, [frameIndex, frames, artifact.messageLog]);

  // Accumulate all events from frame 0 through current frame for the activity feed
  const accumulatedEvents: readonly RustEvent[] = useMemo(() => {
    if (frames.length === 0) return [];
    const all: RustEvent[] = [];
    for (let i = 0; i <= frameIndex; i++) {
      all.push(...frames[i]!.events);
    }
    return all;
  }, [frames, frameIndex]);

  const gameValue: GameContextValue = useMemo(
    () => ({
      state: currentState,
      events: accumulatedEvents,
      sendAction: NOOP_SEND_ACTION,
      myPlayerId: playerId,
      actionLog: [],
      clearActionLog: NOOP_CLEAR_LOG,
      isActionLogEnabled: false,
      setActionLogEnabled: NOOP_CLEAR_LOG,
      legalActions: currentLegalActions,
      epoch: 0,
    }),
    [currentState, accumulatedEvents, playerId, currentLegalActions]
  );

  // Build ReplayContext value
  const currentPolicyInfo = currentFrame?.policyInfo ?? null;

  const replayValue: ReplayContextValue = useMemo(
    () => ({
      frameIndex,
      totalFrames: frames.length,
      isPlaying,
      speed,
      runMetadata: {
        seed: artifact.run.seed,
        outcome: artifact.run.outcome,
        steps: artifact.run.steps,
        reason: artifact.run.reason,
      },
      artifactName,
      currentPolicyInfo,
      goToFrame,
      stepForward,
      stepBack,
      togglePlay,
      setSpeed: handleSetSpeed,
    }),
    [
      frameIndex,
      frames.length,
      isPlaying,
      speed,
      artifact.run,
      artifactName,
      currentPolicyInfo,
      goToFrame,
      stepForward,
      stepBack,
      togglePlay,
      handleSetSpeed,
    ]
  );

  // Error: no frames found (after all hooks)
  if (frames.length === 0) {
    return (
      <div className="loading-screen error">
        <p>No replay frames found</p>
        <p className="error-message">
          No state_update messages found for player &ldquo;{playerId}&rdquo; in
          this artifact.
        </p>
      </div>
    );
  }

  return (
    <ReplayContext.Provider value={replayValue}>
      <GameContext.Provider value={gameValue}>{children}</GameContext.Provider>
    </ReplayContext.Provider>
  );
}
