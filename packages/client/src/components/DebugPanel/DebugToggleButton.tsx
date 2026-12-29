/**
 * Shared Debug toggle button & tab identifiers kept outside DebugPanel.tsx so
 * LazyDebugPanel stays lightweight while DebugPanel and LazyDebugPanel share
 * one toggle implementation with zero markup drift.
 */

import { createPortal } from "react-dom";
import "./DebugToggle.css";

export const DEBUG_TAB = {
  CLIENT_STATE: "client-state",
  AUDIO: "audio",
  DISPLAY: "display",
  EVENT_LOG: "eventlog",
  PLAYTEST: "playtest",
} as const;

export type DebugTabId = (typeof DEBUG_TAB)[keyof typeof DEBUG_TAB];

export interface DebugToggleButtonProps {
  readonly toggleHost?: HTMLElement | null;
  readonly onOpen: () => void;
  readonly onPreload?: () => void;
}

export function DebugToggleButton({
  toggleHost,
  onOpen,
  onPreload,
}: DebugToggleButtonProps) {
  if (toggleHost === null) return null;
  const toggleBtn = (
    <button
      className={
        toggleHost
          ? "debug-panel__toggle"
          : "debug-panel__toggle debug-panel__toggle--standalone"
      }
      onClick={onOpen}
      onMouseEnter={onPreload}
      onFocus={onPreload}
      title="Open Debug Panel"
      type="button"
    >
      Debug
    </button>
  );
  return toggleHost ? createPortal(toggleBtn, toggleHost) : toggleBtn;
}
