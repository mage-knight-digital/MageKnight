import { createContext } from "react";
import type { LegalAction } from "../rust";

export const REPLAY_ARTIFACT_VERSION_LEGACY = 1 as const;
export const REPLAY_ARTIFACT_VERSION_CURRENT = 2 as const;

export const REPLAY_ACTION_FORMAT_LEGAL_ACTION = "legal_action" as const;
export const REPLAY_ACTION_FORMAT_DEBUG_STRING = "debug_string" as const;
export const REPLAY_ACTION_FORMAT_NONE = "none" as const;

export type ReplayArtifactActionFormat =
  | typeof REPLAY_ACTION_FORMAT_LEGAL_ACTION
  | typeof REPLAY_ACTION_FORMAT_DEBUG_STRING;

export type ReplayActionFormat =
  | ReplayArtifactActionFormat
  | typeof REPLAY_ACTION_FORMAT_NONE;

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

export interface ReplayContextValue {
  /** Current frame index (0-based) */
  frameIndex: number;
  /** Total number of frames */
  totalFrames: number;
  /** Whether auto-playback is running */
  isPlaying: boolean;
  /** Playback speed multiplier */
  speed: number;
  /** Artifact run metadata (seed, outcome, steps) */
  runMetadata: {
    seed: number;
    outcome: string;
    steps: number;
    reason?: string;
  };
  /** Name/filename of the loaded artifact */
  artifactName?: string;
  /** Action representation format used by the loaded artifact */
  actionFormat: ReplayActionFormat;
  /**
   * Recorded wire-shaped action candidates for structured v2 artifacts (`action_format: "legal_action"`).
   * Exposed as unvalidated diagnostic data (`readonly unknown[]`) and kept out of GameContext.legalActions
   * so live action overlays never trigger for pre-action candidates on post-action replay states.
   */
  legalActions: readonly unknown[];
  /**
   * Display-only action strings from legacy mk-cli debug-string artifacts.
   * Empty for structured LegalAction artifacts.
   */
  displayLegalActions: readonly string[];
  /** Display-only chosen action label for the current frame, if recorded */
  chosenActionDisplay: string | null;
  /** Policy info for the current frame, null for oracle frames */
  currentPolicyInfo: PolicyInfo | null;
  /** Go to a specific frame */
  goToFrame: (index: number) => void;
  /** Step forward one frame */
  stepForward: () => void;
  /** Step backward one frame */
  stepBack: () => void;
  /** Toggle play/pause */
  togglePlay: () => void;
  /** Set playback speed */
  setSpeed: (speed: number) => void;
}

export const ReplayContext = createContext<ReplayContextValue | null>(null);
