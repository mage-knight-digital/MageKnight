import type { RustEvent } from "@mage-knight/shared";
import type { ActionLogEntry } from "../../contexts/GameContext";
import type { ReplayContextValue } from "../../contexts/ReplayContext";
import {
  actionData,
  actionType,
  type ClientGameState,
  type ConnectionStatus,
  type LegalAction,
  type SessionMode,
} from "../../rust";
import type { ClipboardWriteResult } from "../../utils/clipboard";
import { formatAction } from "../../utils/formatAction";

export const DEBUG_REPORT_SCHEMA_VERSION = 1 as const;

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
  readonly artifactName?: string;
  readonly reason?: string;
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
  readonly state: ClientGameState | null;
  readonly legalActions: readonly LegalAction[];
  readonly events: readonly RustEvent[];
  readonly actionLog: readonly DebugReportActionLogEntry[];
  readonly replay?: DebugReportReplayInfo;
}

export interface BuildDebugReportInput {
  readonly state: ClientGameState | null;
  readonly legalActions: readonly LegalAction[];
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

export interface FormattedDebugAction {
  readonly variant: string;
  readonly label: string;
  readonly rawData?: Record<string, unknown>;
}

/** Format a wire `LegalAction` for the debug panel, falling back to JSON if a field is missing. */
export function describeDebugLegalAction(action: LegalAction): FormattedDebugAction {
  const variant = actionType(action);
  const rawData = actionData(action);
  try {
    return {
      variant,
      label: formatAction(action),
      ...(rawData !== undefined ? { rawData } : {}),
    };
  } catch {
    return {
      variant,
      label: JSON.stringify(action) ?? variant,
    };
  }
}

/**
 * Build a read-only `DebugReportV1` snapshot using an explicit allowlist of diagnostic fields.
 * Session tokens and unshown `pendingHotseatUpdate` payloads are never accepted or serialized.
 */
export function buildDebugReport(input: BuildDebugReportInput): DebugReportV1 {
  const viewerPlayerId = input.state?.viewerPlayerId ?? null;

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
            ...(input.replay.artifactName !== undefined
              ? { artifactName: input.replay.artifactName }
              : {}),
            ...(input.replay.runMetadata.reason !== undefined
              ? { reason: input.replay.runMetadata.reason }
              : {}),
          },
        }
      : {}),
  };
}
