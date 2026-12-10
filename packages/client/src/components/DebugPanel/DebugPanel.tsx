/**
 * DebugPanel - Read-only Rust diagnostics, event log, display, and audio controls.
 *
 * Tabbed interface providing controls for:
 * - Client State: Live Rust snapshot summary, filterable legal actions, and bug-report export
 * - Audio: Sound effects, ambient music
 * - Display: Map debug display toggles
 * - Event Log: Chronological action and event-batch diagnostics
 */

import { useState } from "react";
import { useGame } from "../../hooks/useGame";
import { AudioTab } from "./AudioTab";
import { ClientStateTab } from "./ClientStateTab";
import { DisplayTab } from "./DisplayTab";
import { EventLogTab } from "./EventLogTab";
import "./DebugPanel.css";

const DEBUG_TAB = {
  CLIENT_STATE: "client-state",
  AUDIO: "audio",
  DISPLAY: "display",
  EVENT_LOG: "eventlog",
} as const;

const TABS = [
  { id: DEBUG_TAB.CLIENT_STATE, label: "Client State" },
  { id: DEBUG_TAB.AUDIO, label: "Audio" },
  { id: DEBUG_TAB.DISPLAY, label: "Display" },
  { id: DEBUG_TAB.EVENT_LOG, label: "Event Log" },
] as const;

type TabId = (typeof TABS)[number]["id"];

export function DebugPanel() {
  const { state } = useGame();
  const [isOpen, setIsOpen] = useState(false);
  const [activeTab, setActiveTab] = useState<TabId>(DEBUG_TAB.CLIENT_STATE);

  if (!state) return null;

  if (!isOpen) {
    return (
      <button
        className="debug-panel__toggle"
        onClick={() => setIsOpen(true)}
        title="Open Debug Panel"
        type="button"
      >
        Debug
      </button>
    );
  }

  const renderTab = () => {
    switch (activeTab) {
      case DEBUG_TAB.CLIENT_STATE:
        return <ClientStateTab />;
      case DEBUG_TAB.AUDIO:
        return <AudioTab />;
      case DEBUG_TAB.DISPLAY:
        return <DisplayTab />;
      case DEBUG_TAB.EVENT_LOG:
        return <EventLogTab />;
    }
  };

  return (
    <div className="debug-panel" data-testid="debug-panel">
      <div className="debug-panel__header">
        <h3>Debug Panel</h3>
        <button
          type="button"
          onClick={() => setIsOpen(false)}
          aria-label="Close Debug Panel"
        >
          ×
        </button>
      </div>

      <div className="debug-panel__tabs" role="tablist" aria-label="Debug Panel Tabs">
        {TABS.map((tab) => {
          const isSelected = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={isSelected}
              className={`debug-panel__tab ${isSelected ? "debug-panel__tab--active" : ""}`}
              onClick={() => setActiveTab(tab.id)}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      <div className="debug-panel__content" role="tabpanel">
        {renderTab()}
      </div>
    </div>
  );
}
