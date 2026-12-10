import type { ClientGameState, RustEvent } from "@mage-knight/shared";
import {
  SESSION_MODE_REPLAY,
  type ActionLogEntry,
  type GameSessionMode,
} from "../../context/GameContext";
import type { ReplayContextValue } from "../../context/ReplayContext";
import {
  actionData,
  actionType,
  type ClientGameState as WireClientGameState,
  type ConnectionStatus,
  type LegalAction,
} from "../../rust";
import { formatAction } from "../../utils/formatAction";

export const DEBUG_REPORT_SCHEMA_VERSION = 1 as const;

const WIRE_ACTION_VARIANT_PATTERN = /^[A-Z][A-Za-z0-9]*$/;
const DEBUG_VARIANT_PREFIX_PATTERN = /^([A-Za-z0-9_]+)/;

export type RustDiagnosticState = ClientGameState &
  Partial<Pick<WireClientGameState, "viewerPlayerId" | "totalRounds" | "gameEnded">>;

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
  readonly mode: GameSessionMode;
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
  readonly sessionMode: GameSessionMode;
  readonly connectionStatus: ConnectionStatus | null;
  readonly scenarioId?: string;
  readonly launchMode?: string;
  readonly seed: number | null;
  readonly replay?: ReplayContextValue | null;
  readonly exportedAt?: string;
}

export interface FormattedDebugAction {
  readonly isWire: boolean;
  readonly variant: string;
  readonly label: string;
  readonly rawData?: Record<string, unknown>;
}

export type ClipboardWriteResult =
  | { readonly ok: true }
  | { readonly ok: false; readonly reason: string };

/**
 * Distinguish typed wire `LegalAction` payloads from `#1345` `mk-cli` Debug-formatted strings
 * such as `"PlayCardBasic { hand_index: 0, card_id: CardId(\"march\") }"`.
 */
export function isWireLegalAction(entry: unknown): entry is LegalAction {
  if (typeof entry === "string") {
    return WIRE_ACTION_VARIANT_PATTERN.test(entry);
  }
  if (typeof entry === "object" && entry !== null && !Array.isArray(entry)) {
    const keys = Object.keys(entry);
    if (keys.length !== 1) return false;
    const key = keys[0]!;
    if (!WIRE_ACTION_VARIANT_PATTERN.test(key)) return false;
    const payload = (entry as Record<string, unknown>)[key];
    return typeof payload === "object" && payload !== null && !Array.isArray(payload);
  }
  return false;
}

/** Format a wire `LegalAction` or display-only replay action string safely without mangling. */
export function describeDebugLegalAction(entry: unknown): FormattedDebugAction {
  if (isWireLegalAction(entry)) {
    const variant = actionType(entry);
    const rawData = actionData(entry);
    try {
      return {
        isWire: true,
        variant,
        label: formatAction(entry),
        ...(rawData !== undefined ? { rawData } : {}),
      };
    } catch {
      return {
        isWire: false,
        variant,
        label: JSON.stringify(entry) ?? variant,
      };
    }
  }

  const rawText = typeof entry === "string" ? entry : JSON.stringify(entry) ?? String(entry);
  const match = DEBUG_VARIANT_PREFIX_PATTERN.exec(rawText.trim());
  return {
    isWire: false,
    variant: match?.[1] ?? "DisplayOnly",
    label: rawText,
  };
}

/**
 * Build a read-only `DebugReportV1` snapshot using an explicit allowlist of diagnostic fields.
 * Session tokens and unshown `pendingHotseatUpdate` payloads are never accepted or serialized.
 */
export function buildDebugReport(input: BuildDebugReportInput): DebugReportV1 {
  const wireState = input.state as RustDiagnosticState | null;
  const viewerPlayerId = wireState?.viewerPlayerId ?? null;
  const mode: GameSessionMode = input.replay ? SESSION_MODE_REPLAY : input.sessionMode;
  const seed = input.seed ?? input.replay?.runMetadata.seed ?? null;

  return {
    schemaVersion: DEBUG_REPORT_SCHEMA_VERSION,
    exportedAt: input.exportedAt ?? new Date().toISOString(),
    mode,
    connectionStatus: input.connectionStatus,
    ...(input.scenarioId !== undefined ? { scenarioId: input.scenarioId } : {}),
    ...(input.launchMode !== undefined ? { launchMode: input.launchMode } : {}),
    epoch: input.epoch,
    myPlayerId: input.myPlayerId,
    viewerPlayerId,
    seed,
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

/** Write text to the browser clipboard without throwing or leaking unhandled rejections. */
export async function writeToClipboard(text: string): Promise<ClipboardWriteResult> {
  if (typeof navigator === "undefined" || typeof navigator.clipboard?.writeText !== "function") {
    return { ok: false, reason: "Clipboard API is unavailable in this environment." };
  }
  try {
    await navigator.clipboard.writeText(text);
    return { ok: true };
  } catch (err) {
    const reason = err instanceof Error && err.message ? err.message : "Clipboard write failed.";
    return { ok: false, reason };
  }
}
