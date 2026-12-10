import type { ClientGameState, RustEvent } from "@mage-knight/shared";
import type { ActionLogEntry } from "../../context/GameContext";
import type { ReplayActionFormat, ReplayContextValue } from "../../context/ReplayContext";
import type {
  ClientGameState as WireClientGameState,
  ConnectionStatus,
  SessionMode,
} from "../../rust";
import type { ClipboardWriteResult } from "../../utils/clipboard";

export const DEBUG_REPORT_SCHEMA_VERSION = 1 as const;

export type RustDiagnosticState = ClientGameState &
  Partial<Pick<WireClientGameState, "viewerPlayerId" | "totalRounds" | "gameEnded">>;

export interface DebugFeedbackState {
  readonly isError: boolean;
  readonly message: string;
}

export function formatClipboardFeedback(
  result: ClipboardWriteResult,
  successMessage: string,
  fallbackHint: string
): DebugFeedbackState {
  return result.ok
    ? { isError: false, message: successMessage }
    : { isError: true, message: `${result.reason} ${fallbackHint}` };
}

export interface DebugReportReplayInfo {
  readonly frameIndex: number;
  readonly totalFrames: number;
  readonly outcome: string;
  readonly steps: number;
  readonly actionFormat: ReplayActionFormat;
  readonly artifactName?: string;
  readonly reason?: string;
  readonly displayLegalActions?: readonly string[];
  readonly chosenActionDisplay?: string | null;
}

export interface DebugReportActionLogEntry {
  readonly id: number;
  readonly timestamp: string;
  readonly type: ActionLogEntry["type"];
  readonly data: ActionLogEntry["data"];
}

export interface DebugReportV1 {
  readonly schemaVersion: typeof DEBUG_REPORT_SCHEMA_VERSION;
  readonly exportedAt: string;
  readonly mode: SessionMode;
  readonly connectionStatus: ConnectionStatus | null;
  readonly scenarioId?: string;
  readonly launchMode?: string;
  readonly epoch: number;
  readonly myPlayerId: string;
  readonly viewerPlayerId: string | null;
  readonly seed: number | null;
  readonly state: ClientGameState | WireClientGameState | null;
  readonly legalActions: readonly unknown[];
  readonly events: readonly RustEvent[];
  readonly actionLog: readonly DebugReportActionLogEntry[];
  readonly replay?: DebugReportReplayInfo;
}

export interface BuildDebugReportInput {
  readonly state: ClientGameState | WireClientGameState | null;
  readonly legalActions: readonly unknown[];
  readonly events: readonly RustEvent[];
  readonly actionLog: readonly ActionLogEntry[];
  readonly epoch: number;
  readonly myPlayerId: string;
  readonly sessionMode: SessionMode;
  readonly connectionStatus: ConnectionStatus | null;
  readonly scenarioId?: string;
  readonly launchMode?: string;
  readonly seed: number | null;
  readonly replay?: ReplayContextValue | null;
  readonly exportedAt?: string;
}

/**
 * Build a read-only `DebugReportV1` snapshot using an explicit allowlist of diagnostic fields.
 * Session tokens and unshown `pendingHotseatUpdate` payloads are never accepted or serialized.
 */
export function buildDebugReport(input: BuildDebugReportInput): DebugReportV1 {
  const wireState = input.state as RustDiagnosticState | null;
  const viewerPlayerId = wireState?.viewerPlayerId ?? null;

  return {
    schemaVersion: DEBUG_REPORT_SCHEMA_VERSION,
    exportedAt: input.exportedAt ?? new Date().toISOString(),
    mode: input.sessionMode,
    connectionStatus: input.connectionStatus,
    ...(input.scenarioId !== undefined ? { scenarioId: input.scenarioId } : {}),
    ...(input.launchMode !== undefined ? { launchMode: input.launchMode } : {}),
    epoch: input.epoch,
    myPlayerId: input.myPlayerId,
    viewerPlayerId,
    seed: input.seed,
    state: input.state,
    legalActions: [...input.legalActions],
    events: [...input.events],
    actionLog: input.actionLog.map((entry) => ({
      id: entry.id,
      timestamp:
        entry.timestamp instanceof Date ? entry.timestamp.toISOString() : String(entry.timestamp),
      type: entry.type,
      data: entry.data,
    })),
    ...(input.replay
      ? {
          replay: {
            frameIndex: input.replay.frameIndex,
            totalFrames: input.replay.totalFrames,
            outcome: input.replay.runMetadata.outcome,
            steps: input.replay.runMetadata.steps,
            actionFormat: input.replay.actionFormat,
            ...(input.replay.artifactName !== undefined
              ? { artifactName: input.replay.artifactName }
              : {}),
            ...(input.replay.runMetadata.reason !== undefined
              ? { reason: input.replay.runMetadata.reason }
              : {}),
            ...(input.replay.displayLegalActions.length > 0
              ? { displayLegalActions: [...input.replay.displayLegalActions] }
              : {}),
            ...(input.replay.chosenActionDisplay !== null
              ? { chosenActionDisplay: input.replay.chosenActionDisplay }
              : {}),
          },
        }
      : {}),
  };
}
