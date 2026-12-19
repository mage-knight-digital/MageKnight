/**
 * usePixiOverlay - Shared lifecycle hook for screen-space PixiJS overlay containers.
 *
 * Owns root Container creation, overlayLayer z-index registration, AnimationManager
 * ticker attachment, tracked timeouts, resize callbacks, and safe teardown that
 * destroys child display objects without disposing shared textures.
 */

import { useCallback, useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { Container, type Application } from "pixi.js";
import { AnimationManager } from "../components/GameBoard/pixi/animations";
import { usePixiApp } from "../contexts/PixiAppContext";
import { addToOverlayLayer, type PixiZIndex } from "../utils/pixiLayers";

export interface PixiOverlayResizeContext {
  readonly app: Application;
  readonly rootContainer: Container;
  readonly animManager: AnimationManager;
}

export interface UsePixiOverlayOptions {
  readonly label: string;
  readonly zIndex?: PixiZIndex;
  readonly sortableChildren?: boolean;
  /** Default true; sets eventMode="none" and interactiveChildren=false when false. */
  readonly interactive?: boolean;
  /** Initial visibility of the root container before consumer layout effects run. */
  readonly initialVisible?: boolean;
  readonly onResize?: (ctx: PixiOverlayResizeContext) => void;
  readonly onTeardown?: () => void;
}

export interface PixiOverlayHandle {
  readonly app: Application | null;
  readonly overlayLayer: Container | null;
  readonly isReady: boolean;
  readonly rootContainerRef: RefObject<Container | null>;
  readonly animManagerRef: RefObject<AnimationManager | null>;
  readonly isDestroyedRef: RefObject<boolean>;
  readonly scheduleTimeout: (fn: () => void, delayMs: number) => ReturnType<typeof setTimeout>;
  readonly clearScheduledTimeouts: () => void;
}

export function usePixiOverlay({
  label,
  zIndex,
  sortableChildren,
  interactive = true,
  initialVisible,
  onResize,
  onTeardown,
}: UsePixiOverlayOptions): PixiOverlayHandle {
  const { app, overlayLayer } = usePixiApp();

  const rootContainerRef = useRef<Container | null>(null);
  const animManagerRef = useRef<AnimationManager | null>(null);
  const isDestroyedRef = useRef(true);
  const timersRef = useRef<Set<ReturnType<typeof setTimeout>>>(new Set());
  const onResizeRef = useRef(onResize);
  const onTeardownRef = useRef(onTeardown);
  const hasOnResize = onResize !== undefined;

  useEffect(() => {
    onResizeRef.current = onResize;
    onTeardownRef.current = onTeardown;
  });

  const clearScheduledTimeouts = useCallback(() => {
    for (const timerId of timersRef.current) {
      clearTimeout(timerId);
    }
    timersRef.current.clear();
  }, []);

  const scheduleTimeout = useCallback(
    (fn: () => void, delayMs: number): ReturnType<typeof setTimeout> => {
      const timerId = setTimeout(() => {
        timersRef.current.delete(timerId);
        if (isDestroyedRef.current) return;
        fn();
      }, delayMs);
      timersRef.current.add(timerId);
      return timerId;
    },
    []
  );

  useLayoutEffect(() => {
    if (!app || !overlayLayer) {
      isDestroyedRef.current = true;
      return;
    }

    isDestroyedRef.current = false;

    const rootContainer = new Container();
    rootContainer.label = label;
    if (sortableChildren !== undefined) {
      rootContainer.sortableChildren = sortableChildren;
    }
    if (initialVisible !== undefined) {
      rootContainer.visible = initialVisible;
    }
    if (!interactive) {
      rootContainer.eventMode = "none";
      rootContainer.interactiveChildren = false;
    }

    if (zIndex !== undefined) {
      addToOverlayLayer(overlayLayer, rootContainer, zIndex);
    } else {
      overlayLayer.addChild(rootContainer);
    }

    const animManager = new AnimationManager();
    animManager.attach(app.ticker);

    rootContainerRef.current = rootContainer;
    animManagerRef.current = animManager;

    const handleResize = () => {
      if (isDestroyedRef.current || rootContainer.destroyed || !rootContainer.parent) return;
      onResizeRef.current?.({ app, rootContainer, animManager });
    };

    const shouldListenResize = hasOnResize && typeof window !== "undefined";
    if (shouldListenResize) {
      window.addEventListener("resize", handleResize);
    }

    return () => {
      isDestroyedRef.current = true;
      if (shouldListenResize) {
        window.removeEventListener("resize", handleResize);
      }
      onTeardownRef.current?.();
      clearScheduledTimeouts();
      animManager.cancelAll();
      animManager.detach();
      animManagerRef.current = null;
      rootContainer.parent?.removeChild(rootContainer);
      if (!rootContainer.destroyed) {
        rootContainer.destroy({ children: true });
      }
      rootContainerRef.current = null;
    };
  }, [
    app,
    overlayLayer,
    label,
    zIndex,
    sortableChildren,
    interactive,
    initialVisible,
    hasOnResize,
    clearScheduledTimeouts,
  ]);

  return {
    app,
    overlayLayer,
    isReady: app !== null && overlayLayer !== null,
    rootContainerRef,
    animManagerRef,
    isDestroyedRef,
    scheduleTimeout,
    clearScheduledTimeouts,
  };
}
