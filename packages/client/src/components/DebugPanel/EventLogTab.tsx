/**
 * EventLogTab - Debug view of all actions and server event batches
 *
 * Shows a chronological log of:
 * - Actions sent to the server (blue)
 * - Event batches received from the server or replay frame (green)
 *
 * Useful for debugging issues where the UI doesn't respond as expected.
 */

import { useEffect, useRef, useState } from "react";
import type { RustEvent } from "@mage-knight/shared";
import {
  ACTION_LOG_TYPE_ACTION,
  SESSION_MODE_REPLAY,
  type ActionLogEntry,
} from "../../context/GameContext";
import { useGame } from "../../hooks/useGame";
import { useReplay } from "../../hooks/useReplay";
import { actionType, type LegalAction } from "../../rust/types";
import { isWireLegalAction, writeToClipboard } from "./debugReport";

interface CopyFeedbackState {
  readonly isError: boolean;
  readonly message: string;
}

export function EventLogTab() {
  const {
    actionLog,
    clearActionLog,
    isActionLogEnabled,
    setActionLogEnabled,
    sessionMode,
  } = useGame();
  const replay = useReplay();
  const logContainerRef = useRef<HTMLDivElement>(null);
  const isMountedRef = useRef(true);
  const [autoScroll, setAutoScroll] = useState(true);
  const [expandedEntries, setExpandedEntries] = useState<Set<number>>(new Set());
  const [copyFeedback, setCopyFeedback] = useState<CopyFeedbackState | null>(null);

  const isReplay = sessionMode === SESSION_MODE_REPLAY || replay !== null;

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  // Auto-scroll to bottom when new entries are added
  useEffect(() => {
    if (autoScroll && logContainerRef.current) {
      logContainerRef.current.scrollTop = logContainerRef.current.scrollHeight;
    }
  }, [actionLog, autoScroll]);

  const toggleEntry = (id: number) => {
    setExpandedEntries((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  const expandAll = () => {
    setExpandedEntries(new Set(actionLog.map((e) => e.id)));
  };

  const collapseAll = () => {
    setExpandedEntries(new Set());
  };

  const formatEntryTime = (entry: ActionLogEntry): string => {
    return isReplay ? `Frame ${entry.id - 1}` : entry.timestamp.toLocaleTimeString();
  };

  const copyLogToClipboard = async () => {
    const logText = actionLog
      .map((entry) => {
        const time = formatEntryTime(entry);
        const type = entry.type.toUpperCase();
        const data = JSON.stringify(entry.data, null, 2);
        return `[${time}] ${type}:\n${data}`;
      })
      .join("\n\n");

    const result = await writeToClipboard(logText);
    if (!isMountedRef.current) return;
    if (result.ok) {
      setCopyFeedback({ isError: false, message: "Copied event log to clipboard." });
    } else {
      setCopyFeedback({
        isError: true,
        message: `${result.reason} Expand entries below or use Client State → Download JSON.`,
      });
    }
  };

  const formatActionSummary = (action: LegalAction): string => {
    return isWireLegalAction(action) ? actionType(action) : String(action);
  };

  const formatEventsSummary = (events: readonly RustEvent[]): string => {
    if (events.length === 0) return "No events";
    if (events.length === 1) {
      const event = events[0];
      return event ? event.type : "Unknown event";
    }
    const first = events[0];
    return `${first?.type || "Unknown"} +${events.length - 1} more`;
  };

  const renderEntry = (entry: ActionLogEntry) => {
    const isExpanded = expandedEntries.has(entry.id);
    const time = formatEntryTime(entry);
    const isAction = entry.type === ACTION_LOG_TYPE_ACTION;

    const summary = isAction
      ? formatActionSummary(entry.data as LegalAction)
      : formatEventsSummary(entry.data as readonly RustEvent[]);

    return (
      <div
        key={entry.id}
        className={`event-log-entry event-log-entry--${entry.type}`}
      >
        <button
          type="button"
          className="event-log-entry__header"
          onClick={() => toggleEntry(entry.id)}
          aria-expanded={isExpanded}
        >
          <span className="event-log-entry__expand">
            {isExpanded ? "▼" : "▶"}
          </span>
          <span className="event-log-entry__time">{time}</span>
          <span className={`event-log-entry__type event-log-entry__type--${entry.type}`}>
            {isAction ? "ACTION" : "EVENTS"}
          </span>
          <span className="event-log-entry__summary">{summary}</span>
        </button>
        {isExpanded && (
          <pre className="event-log-entry__data">
            {JSON.stringify(entry.data, null, 2)}
          </pre>
        )}
      </div>
    );
  };

  const actionCount = actionLog.filter((e) => e.type === ACTION_LOG_TYPE_ACTION).length;
  const eventBatchCount = actionLog.length - actionCount;

  return (
    <div className="event-log-tab">
      <div className="event-log-tab__controls">
        <label
          className="event-log-tab__toggle"
          title={isReplay ? "Replay event log is read-only" : undefined}
        >
          <input
            type="checkbox"
            checked={isActionLogEnabled}
            disabled={isReplay}
            onChange={(e) => setActionLogEnabled(e.target.checked)}
          />
          Logging Enabled
        </label>
        <label className="event-log-tab__toggle">
          <input
            type="checkbox"
            checked={autoScroll}
            onChange={(e) => setAutoScroll(e.target.checked)}
          />
          Auto-scroll
        </label>
        <button type="button" onClick={expandAll}>
          Expand All
        </button>
        <button type="button" onClick={collapseAll}>
          Collapse All
        </button>
        <button
          type="button"
          onClick={() => {
            void copyLogToClipboard();
          }}
        >
          Copy Log
        </button>
        <button
          type="button"
          onClick={clearActionLog}
          disabled={isReplay}
          title={isReplay ? "Replay event log is read-only" : undefined}
        >
          Clear
        </button>
      </div>

      {copyFeedback && (
        <div
          className={`debug-panel__feedback ${
            copyFeedback.isError ? "debug-panel__feedback--error" : "debug-panel__feedback--ok"
          }`}
          role={copyFeedback.isError ? "alert" : "status"}
          data-testid="event-log-copy-feedback"
        >
          {copyFeedback.message}
        </div>
      )}

      <div className="event-log-tab__stats" data-testid="event-log-stats">
        {actionLog.length} entries ({actionCount} actions, {eventBatchCount} event batches)
        {isReplay && <span className="debug-panel__badge debug-panel__badge--replay">Read-only replay</span>}
      </div>

      <div className="event-log-tab__log" ref={logContainerRef}>
        {actionLog.length === 0 ? (
          <div className="event-log-tab__empty">
            {isReplay
              ? "No events recorded in the loaded replay frames yet."
              : "No log entries yet. Perform actions to see them logged here."}
          </div>
        ) : (
          actionLog.map(renderEntry)
        )}
      </div>
    </div>
  );
}
