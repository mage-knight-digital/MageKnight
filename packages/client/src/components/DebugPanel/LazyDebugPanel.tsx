/**
 * LazyDebugPanel - lightweight shell that renders only the Debug toggle button
 * in RoundBoard's top utility strip and dynamically loads the full 5-tab
 * DebugPanel + DebugPanel.css chunk only when opened.
 */

import { lazy, memo, Suspense, useCallback, useState } from "react";
import { useGame } from "../../hooks/useGame";
import { ChunkErrorBoundary } from "../ChunkErrorBoundary";
import {
  DEBUG_TAB,
  DebugToggleButton,
  type DebugTabId,
} from "./DebugToggleButton";

export const debugPanelLoader = {
  load: () => import("./DebugPanel").then((m) => ({ default: m.DebugPanel })),
};

const LazyDebugPanelBody = lazy(() => debugPanelLoader.load());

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
  const [activeTab, setActiveTab] = useState<DebugTabId>(DEBUG_TAB.CLIENT_STATE);

  const handleOpen = useCallback(() => {
    setIsOpen(true);
  }, []);

  const handleClose = useCallback(() => {
    setIsOpen(false);
  }, []);

  const handlePreload = useCallback(() => {
    void debugPanelLoader.load().catch(() => {});
  }, []);

  if (!state) return null;

  if (!isOpen) {
    return (
      <DebugToggleButton
        toggleHost={toggleHost}
        onOpen={handleOpen}
        onPreload={handlePreload}
      />
    );
  }

  return (
    <ChunkErrorBoundary surfaceLabel="debug panel" onDismiss={handleClose}>
      <Suspense fallback={null}>
        <LazyDebugPanelBody
          devEnabled={devEnabled}
          toggleHost={toggleHost}
          defaultOpen
          activeTab={activeTab}
          onActiveTabChange={setActiveTab}
          onClose={handleClose}
        />
      </Suspense>
    </ChunkErrorBoundary>
  );
});
