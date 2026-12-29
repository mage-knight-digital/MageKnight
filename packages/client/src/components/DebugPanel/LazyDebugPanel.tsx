/**
 * LazyDebugPanel - lightweight shell that renders only the Debug toggle button
 * in RoundBoard's top utility strip and dynamically loads the full 5-tab
 * DebugPanel + DebugPanel.css chunk only when opened.
 */

import { lazy, memo, Suspense, useCallback, useState } from "react";
import { createPortal } from "react-dom";
import { useGame } from "../../hooks/useGame";
import "./DebugToggle.css";

const loadDebugPanel = () =>
  import("./DebugPanel").then((m) => ({ default: m.DebugPanel }));

const LazyDebugPanelBody = lazy(loadDebugPanel);

export interface LazyDebugPanelProps {
  readonly devEnabled?: boolean;
  readonly toggleHost?: HTMLElement | null;
}

export const LazyDebugPanel = memo(function LazyDebugPanel({
  devEnabled,
  toggleHost,
}: LazyDebugPanelProps = {}) {
  const { state } = useGame();
  const [isOpen, setIsOpen] = useState(false);

  const handleOpen = useCallback(() => {
    setIsOpen(true);
  }, []);

  const handleClose = useCallback(() => {
    setIsOpen(false);
  }, []);

  if (!state) return null;

  if (!isOpen) {
    if (toggleHost === null) return null;
    const toggleBtn = (
      <button
        className={
          toggleHost
            ? "debug-panel__toggle"
            : "debug-panel__toggle debug-panel__toggle--standalone"
        }
        onClick={handleOpen}
        onMouseEnter={() => {
          void loadDebugPanel();
        }}
        title="Open Debug Panel"
        type="button"
      >
        Debug
      </button>
    );
    return toggleHost ? createPortal(toggleBtn, toggleHost) : toggleBtn;
  }

  return (
    <Suspense fallback={null}>
      <LazyDebugPanelBody
        devEnabled={devEnabled}
        toggleHost={toggleHost}
        defaultOpen
        onClose={handleClose}
      />
    </Suspense>
  );
});
