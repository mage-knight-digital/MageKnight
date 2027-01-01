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
  useLayoutEffect,
  useRef,
  type ReactNode,
  type RefObject,
} from "react";

interface OverlayFlagsContextValue {
  /** Whether any blocking modal overlay is currently active */
  isOverlayActive: boolean;
  /** Whether any non-blocking Escape-dismissible panel (e.g. SitePanel) is open */
  hasDismissiblePanel: boolean;
}

interface OverlayStateContextValue extends OverlayFlagsContextValue {
  /** Number of active overlay registrations (combat baseline is 1; modals above combat raise >= 2) */
  overlayCount: number;
}

interface OverlayActionsContextValue {
  /** Register an overlay as active (returns cleanup function) */
  registerOverlay: () => () => void;
  /** Register a non-blocking Escape-dismissible panel as open (returns cleanup function) */
  registerDismissiblePanel: () => () => void;
}

interface OverlayContextValue extends OverlayStateContextValue, OverlayActionsContextValue {}

interface OverlayLiveCounts {
  overlayCount: number;
  hasDismissiblePanel: boolean;
}

export interface BoardHoverSuppressionStore {
  readonly setSuppressed: (source: string, active: boolean) => void;
  readonly isSuppressed: () => boolean;
  readonly subscribe: (listener: (suppressed: boolean) => void) => () => void;
}

export function createBoardHoverSuppressionStore(): BoardHoverSuppressionStore {
  const activeSources = new Set<string>();
  const listeners = new Set<(suppressed: boolean) => void>();

  return {
    setSuppressed(source, active) {
      const wasSuppressed = activeSources.size > 0;
      if (active) {
        activeSources.add(source);
      } else {
        activeSources.delete(source);
      }
      const nextSuppressed = activeSources.size > 0;
      if (wasSuppressed === nextSuppressed) return;
      for (const listener of listeners) {
        listener(nextSuppressed);
      }
    },
    isSuppressed() {
      return activeSources.size > 0;
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

const OverlayContext = createContext<OverlayContextValue | null>(null);
const OverlayActionsContext = createContext<OverlayActionsContextValue | null>(null);
const OverlayActiveContext = createContext<boolean | null>(null);
const OverlayFlagsContext = createContext<OverlayFlagsContextValue | null>(null);
const OverlayLiveCountsRefContext = createContext<RefObject<OverlayLiveCounts> | null>(null);
const BoardHoverSuppressionContext = createContext<BoardHoverSuppressionStore | null>(null);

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
  const [boardHoverSuppression] = useState<BoardHoverSuppressionStore>(
    createBoardHoverSuppressionStore,
  );
  const isOverlayActive = overlayCount > 0;
  const hasDismissiblePanel = dismissiblePanelCount > 0;
  const liveCountsRef = useRef<OverlayLiveCounts>({
    overlayCount,
    hasDismissiblePanel,
  });
  useLayoutEffect(() => {
    liveCountsRef.current.overlayCount = overlayCount;
    liveCountsRef.current.hasDismissiblePanel = hasDismissiblePanel;
  }, [overlayCount, hasDismissiblePanel]);

  const actionsValue = useMemo<OverlayActionsContextValue>(
    () => ({
      registerOverlay,
      registerDismissiblePanel,
    }),
    [registerOverlay, registerDismissiblePanel]
  );

  const flagsValue = useMemo<OverlayFlagsContextValue>(
    () => ({
      isOverlayActive,
      hasDismissiblePanel,
    }),
    [isOverlayActive, hasDismissiblePanel]
  );

  const value = useMemo<OverlayContextValue>(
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
    <BoardHoverSuppressionContext.Provider value={boardHoverSuppression}>
      <OverlayActionsContext.Provider value={actionsValue}>
        <OverlayLiveCountsRefContext.Provider value={liveCountsRef}>
          <OverlayActiveContext.Provider value={isOverlayActive}>
            <OverlayFlagsContext.Provider value={flagsValue}>
              <OverlayContext.Provider value={value}>{children}</OverlayContext.Provider>
            </OverlayFlagsContext.Provider>
          </OverlayActiveContext.Provider>
        </OverlayLiveCountsRefContext.Provider>
      </OverlayActionsContext.Provider>
    </BoardHoverSuppressionContext.Provider>
  );
}

export function useOptionalBoardHoverSuppression(): BoardHoverSuppressionStore | null {
  return useContext(BoardHoverSuppressionContext);
}

/**
 * Read live overlay counts via a stable ref without subscribing to re-renders
 * when sibling modals open/close (ideal for event listeners like Escape / hotkeys).
 */
export function useOptionalOverlayCountsRef(): RefObject<OverlayLiveCounts> | null {
  return useContext(OverlayLiveCountsRefContext);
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
 * Subscribe strictly to whether any overlay is active (`overlayCount > 0`).
 * Does NOT re-render when `overlayCount` changes between positive counts (e.g. 1 -> 2 -> 1
 * when opening CardStage/OfferView on top of Combat) or when dismissible panels toggle.
 */
export function useIsOverlayActive(): boolean {
  const value = useContext(OverlayActiveContext);
  if (value === null) {
    throw new Error("useOverlay must be used within an OverlayProvider");
  }
  return value;
}

/**
 * Subscribe strictly to the boolean `isOverlayActive` and `hasDismissiblePanel` flags,
 * avoiding re-renders when `overlayCount` changes between positive values (1 <-> 2).
 */
export function useOverlayFlags(): OverlayFlagsContextValue {
  const context = useContext(OverlayFlagsContext);
  if (!context) {
    throw new Error("useOverlay must be used within an OverlayProvider");
  }
  return context;
}

function useOverlayActions(): OverlayActionsContextValue {
  const context = useContext(OverlayActionsContext);
  if (!context) {
    throw new Error("useOverlay must be used within an OverlayProvider");
  }
  return context;
}

/**
 * Hook to register a component as an overlay.
 * Subscribes only to stable registration actions so toggling another overlay never
 * forces this component to re-render.
 */
export function useRegisterOverlay(isActive: boolean): void {
  const { registerOverlay } = useOverlayActions();
  useRegisterChannel(isActive, registerOverlay);
}

/**
 * Optional variant of `useRegisterOverlay` for dialogs that may also render in
 * isolated unit tests without an `OverlayProvider` ancestor.
 */
export function useOptionalRegisterOverlay(isActive: boolean): void {
  const actions = useContext(OverlayActionsContext);
  useEffect(() => {
    if (isActive && actions) {
      return actions.registerOverlay();
    }
  }, [isActive, actions]);
}

/**
 * Register a non-blocking Escape-dismissible panel (such as SitePanel) so lower-priority
 * map prompts yield Escape to it without blocking map clicks or tooltips.
 */
export function useRegisterDismissiblePanel(isActive: boolean): void {
  const { registerDismissiblePanel } = useOverlayActions();
  useRegisterChannel(isActive, registerDismissiblePanel);
}
