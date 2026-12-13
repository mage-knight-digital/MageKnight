/**
 * Overlay Context
 *
 * Tracks whether any modal overlay is active (card action menu, combat overlay, etc.)
 * Used to disable background interactions like hex tooltips when overlays are shown.
 */

import {
  createContext,
  useContext,
  useState,
  useCallback,
  useMemo,
  useEffect,
  type ReactNode,
} from "react";

interface OverlayContextValue {
  /** Whether any blocking modal overlay is currently active */
  isOverlayActive: boolean;
  /** Whether any non-blocking Escape-dismissible panel (e.g. SitePanel) is open */
  hasDismissiblePanel: boolean;
  /** Register an overlay as active (returns cleanup function) */
  registerOverlay: () => () => void;
  /** Register a non-blocking Escape-dismissible panel as open (returns cleanup function) */
  registerDismissiblePanel: () => () => void;
}

const OverlayContext = createContext<OverlayContextValue | null>(null);

export function OverlayProvider({ children }: { children: ReactNode }) {
  const [activeOverlays, setActiveOverlays] = useState(0);
  const [dismissiblePanels, setDismissiblePanels] = useState(0);

  const registerOverlay = useCallback(() => {
    setActiveOverlays((count) => count + 1);
    return () => {
      setActiveOverlays((count) => count - 1);
    };
  }, []);

  const registerDismissiblePanel = useCallback(() => {
    setDismissiblePanels((count) => count + 1);
    return () => {
      setDismissiblePanels((count) => count - 1);
    };
  }, []);

  const value = useMemo(
    () => ({
      isOverlayActive: activeOverlays > 0,
      hasDismissiblePanel: dismissiblePanels > 0,
      registerOverlay,
      registerDismissiblePanel,
    }),
    [activeOverlays, dismissiblePanels, registerOverlay, registerDismissiblePanel]
  );

  return (
    <OverlayContext.Provider value={value}>{children}</OverlayContext.Provider>
  );
}

export function useOverlay(): OverlayContextValue {
  const context = useContext(OverlayContext);
  if (!context) {
    throw new Error("useOverlay must be used within an OverlayProvider");
  }
  return context;
}

/** Read overlay state when an OverlayProvider may be absent (e.g. standalone panel tests). */
export function useOptionalOverlay(): OverlayContextValue | null {
  return useContext(OverlayContext);
}

/**
 * Hook to register a component as an overlay.
 * Call this in overlays that should disable background interactions.
 */
export function useRegisterOverlay(isActive: boolean): void {
  const { registerOverlay } = useOverlay();

  useEffect(() => {
    if (isActive) {
      const unregister = registerOverlay();
      return unregister;
    }
  }, [isActive, registerOverlay]);
}

/**
 * Register a non-blocking Escape-dismissible panel (such as SitePanel) so lower-priority
 * map prompts yield Escape to it without blocking map clicks or tooltips.
 * Safe no-op when rendered outside an OverlayProvider.
 */
export function useRegisterDismissiblePanel(isActive: boolean): void {
  const overlay = useOptionalOverlay();
  const registerDismissiblePanel = overlay?.registerDismissiblePanel;

  useEffect(() => {
    if (isActive && registerDismissiblePanel) {
      return registerDismissiblePanel();
    }
  }, [isActive, registerDismissiblePanel]);
}
