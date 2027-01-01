import { useMemo, useState } from "react";
import {
  DAY_NIGHT_MODE_DARKNESS_IS_COMING,
  formatDayNightSequenceSummary,
} from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useReplay } from "../../hooks/useReplay";
import { SESSION_MODE_ONLINE } from "../../rust";
import { writeToClipboard } from "../../utils/clipboard";
import { DebugFeedbackBanner } from "./DebugFeedbackBanner";
import {
  buildDebugReport,
  describeDebugLegalAction,
  formatClipboardFeedback,
  type DebugFeedbackState,
  type FormattedDebugAction,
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
  const inspectedLegalActions = replay ? replay.currentLegalActions : legalActions;
  const [actionFilter, setActionFilter] = useState("");
  const [feedback, setFeedback] = useState<DebugFeedbackState | null>(null);

  const viewerPlayerId = state?.viewerPlayerId ?? null;
  const totalRounds = state?.totalRounds;

  const activePlayer = useMemo(() => {
    if (!state) return undefined;
    const targetId = viewerPlayerId ?? myPlayerId;
    return (
      state.players.find((p) => p.id === targetId) ??
      state.players.find((p) => p.id === state.currentPlayerId) ??
      state.players[0]
    );
  }, [state, myPlayerId, viewerPlayerId]);

  const { groupedActions, filteredCount } = useMemo(() => {
    const query = actionFilter.trim().toLowerCase();
    const groups = new Map<string, GroupedActionItem[]>();
    let matched = 0;

    for (let i = 0; i < inspectedLegalActions.length; i++) {
      const entry = inspectedLegalActions[i]!;
      const formatted = describeDebugLegalAction(entry);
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
  }, [inspectedLegalActions, actionFilter]);

  if (!state) {
    return null;
  }

  const createReport = () =>
    buildDebugReport({
      state,
      legalActions: inspectedLegalActions,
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
    console.log("=== RUST CLIENT STATE ===", state);
    console.log("=== LEGAL ACTIONS ===", inspectedLegalActions);
    console.log("=== EPOCH ===", epoch);
    setFeedback({
      isError: false,
      message: "Logged DebugReportV1, state, legalActions, and epoch to console.",
    });
  };

  const pending = activePlayer?.pending ?? null;
  const pendingSummary = pending
    ? `${pending.kind}${pending.phase ? ` (${pending.phase})` : ""}: ${pending.label}${
        pending.options.length > 0 ? ` [${pending.options.length} opts]` : ""
      }`
    : "None";

  const combat = state.combat;
  const combatSummary = combat
    ? `${combat.phase} (${combat.enemies.length} enemies, ${combat.woundsThisCombat} wounds${
        combat.isAtFortifiedSite ? ", fortified" : ""
      }${combat.isWallFortified ? ", wall-fortified" : ""}${
        combat.unitsAllowed === false ? ", no units" : ""
      }${
        combat.unitsAllowed !== false && combat.allowedUnitInstanceId ? ", 1 unit only" : ""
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
      ? `${state.round} / ${totalRounds}`
      : String(state.round);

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
            {state.phase} / {state.roundPhase} / {state.timeOfDay}
          </dd>

          <dt>Day / Night</dt>
          <dd data-testid="debug-day-night-sequence">
            {formatDayNightSequenceSummary(state.dayNightSequence)}
          </dd>

          {state.dayNightSequence?.mode === DAY_NIGHT_MODE_DARKNESS_IS_COMING && (
            <>
              <dt>Darkness Fallen</dt>
              <dd data-testid="debug-darkness-fallen">{state.darknessFallen ? "Yes" : "No"}</dd>
            </>
          )}

          <dt>Current Player</dt>
          <dd data-testid="debug-current-player">{state.currentPlayerId}</dd>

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
          Legal Actions (
          {actionFilter.trim()
            ? `${filteredCount} / ${inspectedLegalActions.length}`
            : inspectedLegalActions.length})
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
          {inspectedLegalActions.length === 0 ? (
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
