/**
 * useHexHover - Hook for managing hex hover state with configurable delay
 *
 * Designed to be settings-ready:
 * - delay: time before tooltip appears (experienced players want faster/none)
 * - Future: can inject settings to control behavior per content type
 */

import { useState, useCallback, useRef, useEffect } from "react";
import type { HexCoord } from "@mage-knight/shared";

export interface UseHexHoverOptions {
  /** Delay in ms before tooltip appears (default 300) */
  delay?: number;
  /** Optional per-hex delay override (e.g. faster 220ms hover for risky legal move targets). */
  getDelay?: (coord: HexCoord) => number;
  /** Callback when hover state changes */
  onHoverChange?: (coord: HexCoord | null) => void;
  /** If true, tooltip stays at initial position instead of following cursor (default true) */
  static?: boolean;
}

export interface HexHoverState {
  /** Currently hovered hex coordinate (null if none) */
  hoveredHex: HexCoord | null;
  /** Screen position for tooltip (hex center in screen coords) */
  tooltipPosition: { x: number; y: number } | null;
  /** Hex radius in screen pixels (accounts for zoom) */
  screenHexRadius: number | null;
  /** Whether tooltip should be visible (after delay) */
  isTooltipVisible: boolean;
  /** Handler to attach to hex elements */
  handleHexMouseEnter: (coord: HexCoord, screenPos: { x: number; y: number }, screenHexRadius: number) => void;
  /** Handler for mouse leave */
  handleHexMouseLeave: () => void;
  /** Handler for mouse move (updates tooltip position) */
  handleHexMouseMove: (screenPos: { x: number; y: number }) => void;
  /** Handler for when mouse enters the tooltip itself */
  handleTooltipMouseEnter: () => void;
  /** Handler for when mouse leaves the tooltip */
  handleTooltipMouseLeave: () => void;
  /** Immediately cancel pending hover timers and close any visible tooltip */
  dismissTooltip: () => void;
}

export function useHexHover(options: UseHexHoverOptions = {}): HexHoverState {
  const { delay = 300, getDelay, onHoverChange, static: isStatic = true } = options;

  const [hoveredHex, setHoveredHex] = useState<HexCoord | null>(null);
  const [tooltipPosition, setTooltipPosition] = useState<{ x: number; y: number } | null>(null);
  const [screenHexRadius, setScreenHexRadius] = useState<number | null>(null);
  const [isTooltipVisible, setIsTooltipVisible] = useState(false);

  const delayTimerRef = useRef<number | null>(null);
  const closeTimerRef = useRef<number | null>(null);
  const currentHexRef = useRef<HexCoord | null>(null);
  const pendingPositionRef = useRef<{ x: number; y: number } | null>(null);
  const pendingRadiusRef = useRef<number | null>(null);
  const isTooltipVisibleRef = useRef(false);
  const hasCommittedStateRef = useRef(false);
  const isOverTooltipRef = useRef<boolean>(false);
  const onHoverChangeRef = useRef(onHoverChange);
  const getDelayRef = useRef(getDelay);
  useEffect(() => {
    onHoverChangeRef.current = onHoverChange;
  }, [onHoverChange]);
  useEffect(() => {
    getDelayRef.current = getDelay;
  }, [getDelay]);

  // Clear any pending timer
  const clearDelayTimer = useCallback(() => {
    if (delayTimerRef.current !== null) {
      window.clearTimeout(delayTimerRef.current);
      delayTimerRef.current = null;
    }
  }, []);

  // Clear close timer
  const clearCloseTimer = useCallback(() => {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }, []);

  // Cleanup on unmount
  useEffect(() => {
    return () => {
      clearDelayTimer();
      clearCloseTimer();
    };
  }, [clearDelayTimer, clearCloseTimer]);

  const handleHexMouseEnter = useCallback(
    (coord: HexCoord, screenPos: { x: number; y: number }, hexRadius: number) => {
      // If mouse is over the tooltip, ignore hex hover events entirely
      // (The tooltip DOM is on top, but PixiJS canvas underneath still fires events)
      if (isOverTooltipRef.current) {
        return;
      }

      // Cancel any pending close - we're on a hex
      clearCloseTimer();

      // If same hex, nothing more to do
      if (
        currentHexRef.current &&
        currentHexRef.current.q === coord.q &&
        currentHexRef.current.r === coord.r
      ) {
        return;
      }

      currentHexRef.current = coord;
      pendingPositionRef.current = screenPos;
      pendingRadiusRef.current = hexRadius;
      onHoverChangeRef.current?.(coord);

      // If tooltip is already visible, update immediately so moving across hexes stays fluid.
      if (isTooltipVisibleRef.current) {
        hasCommittedStateRef.current = true;
        setHoveredHex(coord);
        setTooltipPosition(screenPos);
        setScreenHexRadius(hexRadius);
        return;
      }

      // Defer committing React tooltip state until the hover delay actually elapses so
      // rapid pointer sweeps across the hex grid trigger zero React re-renders.
      clearDelayTimer();
      const effectiveDelay = getDelayRef.current ? getDelayRef.current(coord) : delay;
      if (effectiveDelay > 0) {
        delayTimerRef.current = window.setTimeout(() => {
          delayTimerRef.current = null;
          if (!currentHexRef.current) return;
          isTooltipVisibleRef.current = true;
          hasCommittedStateRef.current = true;
          setHoveredHex(currentHexRef.current);
          setTooltipPosition(pendingPositionRef.current);
          setScreenHexRadius(pendingRadiusRef.current);
          setIsTooltipVisible(true);
        }, effectiveDelay);
      } else {
        isTooltipVisibleRef.current = true;
        hasCommittedStateRef.current = true;
        setHoveredHex(coord);
        setTooltipPosition(screenPos);
        setScreenHexRadius(hexRadius);
        setIsTooltipVisible(true);
      }
    },
    [delay, clearDelayTimer, clearCloseTimer]
  );

  // Actually close the tooltip (called after delay or immediately)
  const doClose = useCallback(() => {
    const hadHex = currentHexRef.current !== null;
    currentHexRef.current = null;
    pendingPositionRef.current = null;
    pendingRadiusRef.current = null;
    isTooltipVisibleRef.current = false;
    if (hasCommittedStateRef.current) {
      hasCommittedStateRef.current = false;
      setHoveredHex(null);
      setTooltipPosition(null);
      setScreenHexRadius(null);
      setIsTooltipVisible(false);
    }
    if (hadHex) {
      onHoverChangeRef.current?.(null);
    }
  }, []);

  const handleHexMouseLeave = useCallback(() => {
    clearDelayTimer();

    // If no tooltip is visible yet, clear pending refs immediately without scheduling a timer or state update.
    if (!isTooltipVisibleRef.current && !hasCommittedStateRef.current) {
      if (currentHexRef.current !== null) {
        currentHexRef.current = null;
        pendingPositionRef.current = null;
        pendingRadiusRef.current = null;
        onHoverChangeRef.current?.(null);
      }
      return;
    }

    // Give time to move cursor onto an already-visible tooltip
    clearCloseTimer();
    closeTimerRef.current = window.setTimeout(() => {
      if (!isOverTooltipRef.current) {
        doClose();
      }
    }, 100);
  }, [clearDelayTimer, clearCloseTimer, doClose]);

  const handleHexMouseMove = useCallback((screenPos: { x: number; y: number }) => {
    // Only update position if not in static mode
    if (!isStatic) {
      pendingPositionRef.current = screenPos;
      if (isTooltipVisibleRef.current) {
        setTooltipPosition(screenPos);
      }
    }
  }, [isStatic]);

  // When mouse enters the tooltip, keep it open
  const handleTooltipMouseEnter = useCallback(() => {
    isOverTooltipRef.current = true;
    clearCloseTimer(); // Cancel any pending close
  }, [clearCloseTimer]);

  // When mouse leaves the tooltip, close it
  const handleTooltipMouseLeave = useCallback(() => {
    isOverTooltipRef.current = false;
    doClose();
  }, [doClose]);

  // Immediately cancel pending hover/close timers and dismiss any visible tooltip
  const dismissTooltip = useCallback(() => {
    clearDelayTimer();
    clearCloseTimer();
    isOverTooltipRef.current = false;
    doClose();
  }, [clearDelayTimer, clearCloseTimer, doClose]);

  return {
    hoveredHex,
    tooltipPosition,
    screenHexRadius,
    isTooltipVisible,
    handleHexMouseEnter,
    handleHexMouseLeave,
    handleHexMouseMove,
    handleTooltipMouseEnter,
    handleTooltipMouseLeave,
    dismissTooltip,
  };
}
