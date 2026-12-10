import { useMemo, useState } from "react";
import { REPLAY_ACTION_FORMAT_DEBUG_STRING } from "../../context/ReplayContext";
import { useGame } from "../../hooks/useGame";
import { useReplay } from "../../hooks/useReplay";
import { SESSION_MODE_ONLINE, type RustClientPendingInfo } from "../../rust";
import { writeToClipboard } from "../../utils/clipboard";
import {
  describeDebugLegalAction,
  describeDisplayOnlyReplayAction,
  type FormattedDebugAction,
} from "../../utils/formatAction";
import { DebugFeedbackBanner } from "./DebugFeedbackBanner";
import {
  buildDebugReport,
  formatClipboardFeedback,
  type DebugFeedbackState,
  type RustDiagnosticState,
} from "./debugReport";

interface GroupedActionItem {
  readonly index: number;
  readonly formatted: FormattedDebugAction;
}

export function ClientStateTab() {
  const {
    state,
    legalActions,
    events,
    actionLog,
    epoch,
    myPlayerId,
    sessionMode,
    connectionStatus,
    scenarioId,
    launchMode,
    seed,
  } = useGame();
  const replay = useReplay();
  const [actionFilter, setActionFilter] = useState("");
  const [feedback, setFeedback] = useState<DebugFeedbackState | null>(null);

  const diagnosticState = state as RustDiagnosticState | null;
  const viewerPlayerId = diagnosticState?.viewerPlayerId ?? null;
  const totalRounds = diagnosticState?.totalRounds;

  const activePlayer = useMemo(() => {
    if (!diagnosticState) return undefined;
    const targetId = viewerPlayerId ?? myPlayerId;
    return (
      diagnosticState.players.find((p) => p.id === targetId) ??
      diagnosticState.players.find((p) => p.id === diagnosticState.currentPlayerId) ??
      diagnosticState.players[0]
    );
  }, [diagnosticState, myPlayerId, viewerPlayerId]);

  const isDisplayOnlyReplayActions =
    replay != null && legalActions.length === 0 && replay.displayLegalActions.length > 0;
  const effectiveWireActions =
    replay != null && legalActions.length === 0 ? replay.legalActions : legalActions;
  const displayedActionCount = isDisplayOnlyReplayActions
    ? replay.displayLegalActions.length
    : effectiveWireActions.length;

  const { groupedActions, filteredCount } = useMemo(() => {
    const query = actionFilter.trim().toLowerCase();
    const groups = new Map<string, GroupedActionItem[]>();
    let matched = 0;
    const displayActions = isDisplayOnlyReplayActions ? replay.displayLegalActions : [];

    for (let i = 0; i < displayedActionCount; i++) {
      const formatted = isDisplayOnlyReplayActions
        ? describeDisplayOnlyReplayAction(displayActions[i]!)
        : describeDebugLegalAction(effectiveWireActions[i]);
      if (query.length > 0) {
        const haystack = [
          formatted.variant,
          formatted.label,
          formatted.rawData ? JSON.stringify(formatted.rawData) : "",
        ]
          .join(" ")
          .toLowerCase();
        if (!haystack.includes(query)) {
          continue;
        }
      }
      matched++;
      const existing = groups.get(formatted.variant);
      const item: GroupedActionItem = { index: i, formatted };
      if (existing) {
        existing.push(item);
      } else {
        groups.set(formatted.variant, [item]);
      }
    }

    return { groupedActions: groups, filteredCount: matched };
  }, [
    isDisplayOnlyReplayActions,
    replay,
    displayedActionCount,
    effectiveWireActions,
    actionFilter,
  ]);

  if (!diagnosticState) {
    return null;
  }

  const createReport = () =>
    buildDebugReport({
      state: diagnosticState,
      legalActions: effectiveWireActions,
      events,
      actionLog,
      epoch,
      myPlayerId,
      sessionMode,
      connectionStatus,
      scenarioId,
      launchMode,
      seed,
      replay,
    });

  const handleCopyBugReport = async () => {
    const json = JSON.stringify(createReport(), null, 2);
    const result = await writeToClipboard(json);
    setFeedback(
      formatClipboardFeedback(
        result,
        "Copied bug report JSON to clipboard.",
        "Use Download JSON or Log to Console instead."
      )
    );
  };

  const handleDownloadReport = () => {
    const formatted = JSON.stringify(createReport(), null, 2);
    const blob = new Blob([formatted], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = `mage-knight-debug-report-${Date.now()}.json`;
    link.click();
    URL.revokeObjectURL(url);
    setFeedback({ isError: false, message: "Downloaded DebugReportV1 JSON." });
  };

  const handleLogToConsole = () => {
    const report = createReport();
    console.log("=== DEBUG REPORT ===", report);
    console.log("=== RUST CLIENT STATE ===", diagnosticState);
    console.log("=== LEGAL ACTIONS ===", effectiveWireActions);
    console.log("=== EPOCH ===", epoch);
    setFeedback({
      isError: false,
      message: "Logged DebugReportV1, state, legalActions, and epoch to console.",
    });
  };

  const pending = (activePlayer?.pending ?? null) as RustClientPendingInfo | null;
  const pendingSummary = pending
    ? `${pending.kind}${pending.phase ? ` (${pending.phase})` : ""}: ${pending.label}${
        pending.options.length > 0 ? ` [${pending.options.length} opts]` : ""
      }`
    : "None";

  const combat = diagnosticState.combat;
  const combatSummary = combat
    ? `${combat.phase} (${combat.enemies.length} enemies, ${combat.woundsThisCombat} wounds${
        combat.isAtFortifiedSite ? ", fortified" : ""
      })`
    : "None";

  const seedLabel =
    seed !== null
      ? String(seed)
      : sessionMode === SESSION_MODE_ONLINE
        ? "Redacted (online)"
        : "Unavailable";

  const roundLabel =
    totalRounds != null
      ? `${diagnosticState.round} / ${totalRounds}`
      : String(diagnosticState.round);

  return (
    <div className="debug-panel__client-state">
      <section className="debug-panel__section">
        <h4>Rust State Summary</h4>
        <dl className="debug-panel__summary-grid">
          <dt>Mode</dt>
          <dd>
            {sessionMode}
            {launchMode && launchMode !== sessionMode ? ` (${launchMode})` : ""}
          </dd>

          <dt>{replay ? "Replay Frame" : "Connection"}</dt>
          <dd>
            {replay
              ? `${replay.frameIndex + 1} / ${replay.totalFrames} (${replay.runMetadata.outcome})`
              : (connectionStatus ?? "N/A")}
          </dd>

          <dt>Epoch</dt>
          <dd data-testid="debug-epoch">{epoch}</dd>

          <dt>Round</dt>
          <dd data-testid="debug-round">{roundLabel}</dd>

          <dt>Phase</dt>
          <dd data-testid="debug-phase">
            {diagnosticState.phase} / {diagnosticState.roundPhase} / {diagnosticState.timeOfDay}
          </dd>

          <dt>Current Player</dt>
          <dd data-testid="debug-current-player">{diagnosticState.currentPlayerId}</dd>

          <dt>My Player</dt>
          <dd>
            {myPlayerId}
            {viewerPlayerId && viewerPlayerId !== myPlayerId ? ` (viewer: ${viewerPlayerId})` : ""}
          </dd>

          <dt>Seed</dt>
          <dd data-testid="debug-seed">{seedLabel}</dd>

          {scenarioId && (
            <>
              <dt>Scenario</dt>
              <dd data-testid="debug-scenario">{scenarioId}</dd>
            </>
          )}

          <dt>Pending</dt>
          <dd data-testid="debug-pending">{pendingSummary}</dd>

          <dt>Combat</dt>
          <dd data-testid="debug-combat">{combatSummary}</dd>

          {replay && replay.chosenActionDisplay !== null && (
            <>
              <dt>Chosen Action</dt>
              <dd data-testid="debug-chosen-action">
                {replay.chosenActionDisplay}
                {replay.actionFormat === REPLAY_ACTION_FORMAT_DEBUG_STRING && (
                  <>
                    {" "}
                    <span className="debug-panel__badge debug-panel__badge--replay">
                      Display-only (replay)
                    </span>
                  </>
                )}
              </dd>
            </>
          )}
        </dl>
      </section>

      <section className="debug-panel__section">
        <h4>Diagnostics Export</h4>
        <div className="debug-panel__row">
          <button
            type="button"
            onClick={() => {
              void handleCopyBugReport();
            }}
            title="Copy DebugReportV1 JSON to clipboard"
          >
            Copy Bug Report
          </button>
          <button
            type="button"
            onClick={handleDownloadReport}
            title="Download DebugReportV1 JSON snapshot"
          >
            Download JSON
          </button>
          <button
            type="button"
            onClick={handleLogToConsole}
            title="Log Rust state, legalActions, and epoch to browser console"
          >
            Log to Console
          </button>
        </div>
        <DebugFeedbackBanner feedback={feedback} testId="bug-report-feedback" />
      </section>

      <section className="debug-panel__section">
        <h4>
          {isDisplayOnlyReplayActions ? "Replay Actions (Display-only)" : "Legal Actions"} (
          {actionFilter.trim()
            ? `${filteredCount} / ${displayedActionCount}`
            : displayedActionCount}
          )
        </h4>
        <div className="debug-panel__row">
          <input
            type="search"
            className="debug-panel__filter"
            value={actionFilter}
            onChange={(e) => setActionFilter(e.target.value)}
            placeholder="Filter legal actions..."
            aria-label="Filter legal actions"
          />
        </div>

        <div className="debug-panel__actions-list" data-testid="debug-legal-actions">
          {displayedActionCount === 0 ? (
            <div className="debug-panel__empty">No legal actions available.</div>
          ) : filteredCount === 0 ? (
            <div className="debug-panel__empty">No matching legal actions.</div>
          ) : (
            Array.from(groupedActions.entries()).map(([variant, items]) => (
              <div key={variant} className="debug-panel__action-group">
                <div className="debug-panel__action-group-header">
                  <span>{variant}</span>
                  <span className="debug-panel__badge">{items.length}</span>
                </div>
                {items.map(({ index, formatted }) => (
                  <div key={index} className="debug-panel__action-item">
                    <div className="debug-panel__action-main">
                      <span className="debug-panel__action-index">#{index}</span>
                      <span className="debug-panel__action-label">{formatted.label}</span>
                      {!formatted.isWire && (
                        <span className="debug-panel__badge debug-panel__badge--replay">
                          Display-only (replay)
                        </span>
                      )}
                    </div>
                    {formatted.rawData && Object.keys(formatted.rawData).length > 0 && (
                      <code className="debug-panel__action-data">
                        {JSON.stringify(formatted.rawData)}
                      </code>
                    )}
                  </div>
                ))}
              </div>
            ))
          )}
        </div>
      </section>
    </div>
  );
}
