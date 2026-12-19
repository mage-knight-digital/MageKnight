import { createContext } from "react";
import type { LegalAction } from "../rust";
import type { PolicyInfo } from "./ReplayProvider";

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
  /** Recorded pre-action legal actions for the current frame (read-only; never fed to GameContext) */
  currentLegalActions: readonly LegalAction[];
  /** Action chosen from the current frame's recorded candidates, null if absent */
  currentChosenAction: LegalAction | null;
  /** Index of the chosen action within currentLegalActions, null if absent */
  currentChosenActionIndex: number | null;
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
