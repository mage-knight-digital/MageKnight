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
  /** Number of active overlay registrations (combat baseline is 1; modals above combat raise >= 2) */
  overlayCount: number;
  /** Whether any non-blocking Escape-dismissible panel (e.g. SitePanel) is open */
  hasDismissiblePanel: boolean;
  /** Register an overlay as active (returns cleanup function) */
  registerOverlay: () => () => void;
  /** Register a non-blocking Escape-dismissible panel as open (returns cleanup function) */
  registerDismissiblePanel: () => () => void;
}

const OverlayContext = createContext<OverlayContextValue | null>(null);

function useOverlayChannel(): readonly [number, () => () => void] {
  const [count, setCount] = useState(0);

  const register = useCallback(() => {
    setCount((current) => current + 1);
    return () => {
      setCount((current) => current - 1);
    };
  }, []);

  return [count, register] as const;
}

function useRegisterChannel(isActive: boolean, register: () => () => void): void {
  useEffect(() => {
    if (isActive) {
      return register();
    }
  }, [isActive, register]);
}

export function OverlayProvider({ children }: { children: ReactNode }) {
  const [overlayCount, registerOverlay] = useOverlayChannel();
  const [dismissiblePanelCount, registerDismissiblePanel] = useOverlayChannel();
  const isOverlayActive = overlayCount > 0;
  const hasDismissiblePanel = dismissiblePanelCount > 0;

  const value = useMemo(
    () => ({
      isOverlayActive,
      overlayCount,
      hasDismissiblePanel,
      registerOverlay,
      registerDismissiblePanel,
    }),
    [isOverlayActive, overlayCount, hasDismissiblePanel, registerOverlay, registerDismissiblePanel]
  );

  return (
    <OverlayContext.Provider value={value}>{children}</OverlayContext.Provider>
  );
}

export function useOptionalOverlay(): OverlayContextValue | null {
  return useContext(OverlayContext);
}

export function useOverlay(): OverlayContextValue {
  const context = useContext(OverlayContext);
  if (!context) {
    throw new Error("useOverlay must be used within an OverlayProvider");
  }
  return context;
}

/**
 * Hook to register a component as an overlay.
 * Call this in overlays that should disable background interactions.
 */
export function useRegisterOverlay(isActive: boolean): void {
  const { registerOverlay } = useOverlay();
  useRegisterChannel(isActive, registerOverlay);
}

/**
 * Register a non-blocking Escape-dismissible panel (such as SitePanel) so lower-priority
 * map prompts yield Escape to it without blocking map clicks or tooltips.
 */
export function useRegisterDismissiblePanel(isActive: boolean): void {
  const { registerDismissiblePanel } = useOverlay();
  useRegisterChannel(isActive, registerDismissiblePanel);
}
