/**
 * DebugPanel - Development tools for testing the game
 *
 * Tabbed interface providing debug controls for:
 * - Client State: Log or download a snapshot
 * - Audio: Sound effects, ambient music
 * - Display and Event Log: Board and session diagnostics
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
        return <ClientStateTab state={state} />;
      case DEBUG_TAB.AUDIO:
        return <AudioTab />;
      case DEBUG_TAB.DISPLAY:
        return <DisplayTab />;
      case DEBUG_TAB.EVENT_LOG:
        return <EventLogTab />;
    }
  };

  return (
    <div className="debug-panel">
      <div className="debug-panel__header">
        <h3>Debug Panel</h3>
        <button type="button" onClick={() => setIsOpen(false)}>X</button>
      </div>

      <div className="debug-panel__tabs">
        {TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            className={`debug-panel__tab ${activeTab === tab.id ? "debug-panel__tab--active" : ""}`}
            onClick={() => setActiveTab(tab.id)}
          >
            {tab.label}
          </button>
        ))}
      </div>

      <div className="debug-panel__content">
        {renderTab()}
      </div>
    </div>
  );
}
