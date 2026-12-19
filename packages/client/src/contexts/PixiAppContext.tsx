/**
 * PixiAppContext - Shared PixiJS Application for all rendering
 *
 * Provides a single PixiJS Application instance that components can use
 * to add their own screen-space overlays. This avoids the WebGL context
 * conflicts that occur when multiple PixiJS Applications are created.
 *
 * Architecture:
 * - PixiHexGrid creates the Application and provides it via this context
 * - Screen-space overlay components (PixiFloatingHand, PixiPlayArea, combat overlays)
 *   attach Containers to overlayLayer via the usePixiOverlay hook
 */

import {
  createContext,
  useContext,
  useState,
  useCallback,
  useMemo,
  type ReactNode,
} from "react";
import type { Application, Container } from "pixi.js";

interface PixiAppContextValue {
  /** The shared PixiJS Application (null until initialized) */
  app: Application | null;
  /** Register the Application (called by PixiHexGrid) */
  setApp: (app: Application | null) => void;
  /** The screen-space overlay layer (added last to stage for topmost z-order) */
  overlayLayer: Container | null;
  /** Set the overlay layer (called by PixiHexGrid) */
  setOverlayLayer: (layer: Container | null) => void;
}

const PixiAppContext = createContext<PixiAppContextValue | null>(null);

interface PixiAppProviderProps {
  children: ReactNode;
}

export function PixiAppProvider({ children }: PixiAppProviderProps) {
  const [app, setAppState] = useState<Application | null>(null);
  const [overlayLayer, setOverlayLayerState] = useState<Container | null>(null);

  const setApp = useCallback((newApp: Application | null) => {
    setAppState(newApp);
  }, []);

  const setOverlayLayer = useCallback((layer: Container | null) => {
    setOverlayLayerState(layer);
  }, []);

  const value = useMemo<PixiAppContextValue>(
    () => ({
      app,
      setApp,
      overlayLayer,
      setOverlayLayer,
    }),
    [app, setApp, overlayLayer, setOverlayLayer]
  );

  return (
    <PixiAppContext.Provider value={value}>
      {children}
    </PixiAppContext.Provider>
  );
}

export function usePixiApp(): PixiAppContextValue {
  const context = useContext(PixiAppContext);
  if (!context) {
    throw new Error("usePixiApp must be used within PixiAppProvider");
  }
  return context;
}
