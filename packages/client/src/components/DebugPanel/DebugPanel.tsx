/**
 * DebugPanel - Read-only Rust diagnostics, event log, display, audio, and dev-local playtest controls.
 *
 * Tabbed interface providing controls for:
 * - Client State: Live Rust snapshot summary, filterable legal actions, and bug-report export
 * - Audio: Sound effects, ambient music
 * - Display: Map debug display toggles
 * - Event Log: Chronological action and event-batch diagnostics
 * - Playtest (dev + local session only): TrainingScenario fixture launcher (custom seed, exploration/combat drills)
 */

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useOptionalRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { SESSION_MODE_LOCAL } from "../../rust";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";
import { AudioTab } from "./AudioTab";
import { ClientStateTab } from "./ClientStateTab";
import {
  DEBUG_TAB,
  DebugToggleButton,
  type DebugTabId,
} from "./DebugToggleButton";
import { DisplayTab } from "./DisplayTab";
import { EventLogTab } from "./EventLogTab";
import { PlaytestTab } from "./PlaytestTab";
import "./DebugPanel.css";

const BASE_TABS = [
  { id: DEBUG_TAB.CLIENT_STATE, label: "Client State" },
  { id: DEBUG_TAB.AUDIO, label: "Audio" },
  { id: DEBUG_TAB.DISPLAY, label: "Display" },
  { id: DEBUG_TAB.EVENT_LOG, label: "Event Log" },
] as const;

const PLAYTEST_TAB_ENTRY = { id: DEBUG_TAB.PLAYTEST, label: "Playtest" } as const;

export interface DebugPanelProps {
  readonly devEnabled?: boolean;
  /** Slot inside RoundBoard's top utility strip; pass null while RoundBoard is hidden. */
  readonly toggleHost?: HTMLElement | null;
  /** Start opened immediately (used by LazyDebugPanel after toggle click). */
  readonly defaultOpen?: boolean;
  /** Controlled active tab (used by LazyDebugPanel to preserve tab across close/reopen). */
  readonly activeTab?: DebugTabId;
  /** Controlled active-tab change handler. */
  readonly onActiveTabChange?: (tab: DebugTabId) => void;
  /** Optional callback invoked when the panel closes. */
  readonly onClose?: () => void;
}

export function DebugPanel({
  devEnabled = Boolean(import.meta.env.DEV),
  toggleHost,
  defaultOpen = false,
  activeTab: controlledTab,
  onActiveTabChange,
  onClose,
}: DebugPanelProps = {}) {
  const { state, sessionMode } = useGame();
  const [isOpen, setIsOpen] = useState(defaultOpen);
  const [uncontrolledTab, setUncontrolledTab] = useState<DebugTabId>(DEBUG_TAB.CLIENT_STATE);
  const activeTab = controlledTab ?? uncontrolledTab;
  const setActiveTab = (tab: DebugTabId) => {
    setUncontrolledTab(tab);
    onActiveTabChange?.(tab);
  };
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  useOptionalRegisterOverlay(Boolean(state) && isOpen);

  const closePanel = () => {
    setIsOpen(false);
    onClose?.();
  };

  useEffect(() => {
    if (!isOpen) return;
    const handleEscape = (event: globalThis.KeyboardEvent) => {
      if (isUnhandledEscapeKey(event)) {
        event.preventDefault();
        event.stopPropagation();
        setIsOpen(false);
        onClose?.();
      }
    };
    window.addEventListener("keydown", handleEscape, true);
    return () => window.removeEventListener("keydown", handleEscape, true);
  }, [isOpen, onClose]);

  if (!state) return null;

  const showPlaytestTab = devEnabled && sessionMode === SESSION_MODE_LOCAL;
  const visibleTabs = showPlaytestTab ? [...BASE_TABS, PLAYTEST_TAB_ENTRY] : BASE_TABS;
  const effectiveTab: DebugTabId =
    activeTab === DEBUG_TAB.PLAYTEST && !showPlaytestTab ? DEBUG_TAB.CLIENT_STATE : activeTab;

  if (!isOpen) {
    return (
      <DebugToggleButton
        toggleHost={toggleHost}
        onOpen={() => setIsOpen(true)}
      />
    );
  }

  const handleTabKeyDown = (index: number, event: KeyboardEvent<HTMLButtonElement>) => {
    let nextIndex: number | null = null;
    if (event.key === "ArrowRight") {
      nextIndex = (index + 1) % visibleTabs.length;
    } else if (event.key === "ArrowLeft") {
      nextIndex = (index - 1 + visibleTabs.length) % visibleTabs.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = visibleTabs.length - 1;
    }

    if (nextIndex === null) return;
    event.preventDefault();
    const nextTab = visibleTabs[nextIndex]!;
    setActiveTab(nextTab.id);
    tabRefs.current[nextIndex]?.focus();
  };

  const renderTab = () => {
    switch (effectiveTab) {
      case DEBUG_TAB.CLIENT_STATE:
        return <ClientStateTab />;
      case DEBUG_TAB.AUDIO:
        return <AudioTab />;
      case DEBUG_TAB.DISPLAY:
        return <DisplayTab />;
      case DEBUG_TAB.EVENT_LOG:
        return <EventLogTab />;
      case DEBUG_TAB.PLAYTEST:
        return showPlaytestTab ? <PlaytestTab /> : <ClientStateTab />;
    }
  };

  return (
    <div className="debug-panel" data-testid="debug-panel">
      <div className="debug-panel__header">
        <h3>Debug Panel</h3>
        <button
          type="button"
          onClick={closePanel}
          aria-label="Close Debug Panel"
        >
          ×
        </button>
      </div>

      <div className="debug-panel__tabs" role="tablist" aria-label="Debug Panel Tabs">
        {visibleTabs.map((tab, index) => {
          const isSelected = effectiveTab === tab.id;
          return (
            <button
              key={tab.id}
              ref={(el) => {
                tabRefs.current[index] = el;
              }}
              id={`debug-tab-${tab.id}`}
              type="button"
              role="tab"
              tabIndex={isSelected ? 0 : -1}
              aria-selected={isSelected}
              aria-controls={`debug-tabpanel-${tab.id}`}
              className={`debug-panel__tab ${isSelected ? "debug-panel__tab--active" : ""}`}
              onClick={() => setActiveTab(tab.id)}
              onKeyDown={(e) => handleTabKeyDown(index, e)}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      <div
        id={`debug-tabpanel-${effectiveTab}`}
        className="debug-panel__content"
        role="tabpanel"
        aria-labelledby={`debug-tab-${effectiveTab}`}
      >
        {renderTab()}
      </div>
    </div>
  );
}
