/**
 * Session-scoped timer tracking for asynchronous board rendering stages.
 *
 * Ownership invariant: every timer scheduled through `scheduleTimer` is tracked
 * and cleared on `clearAllTimers()`, `bumpSession()`, or hook unmount. Incrementing
 * `sessionIdRef` invalidates in-flight async callbacks from prior sessions.
 */

import { useCallback, useEffect, useRef, type MutableRefObject } from "react";

export interface UseBoardTimersReturn {
  sessionIdRef: MutableRefObject<number>;
  scheduleTimer: (fn: () => void, delayMs: number) => ReturnType<typeof setTimeout>;
  cancelTimer: (timerId: ReturnType<typeof setTimeout>) => void;
  clearAllTimers: () => void;
  bumpSession: () => number;
}

export function useBoardTimers(): UseBoardTimersReturn {
  const sessionIdRef = useRef(0);
  const activeTimersRef = useRef<Set<ReturnType<typeof setTimeout>>>(new Set());

  const clearAllTimers = useCallback(() => {
    for (const timerId of activeTimersRef.current) {
      clearTimeout(timerId);
    }
    activeTimersRef.current.clear();
  }, []);

  const cancelTimer = useCallback((timerId: ReturnType<typeof setTimeout>) => {
    clearTimeout(timerId);
    activeTimersRef.current.delete(timerId);
  }, []);

  const scheduleTimer = useCallback((fn: () => void, delayMs: number) => {
    const timerId = setTimeout(() => {
      activeTimersRef.current.delete(timerId);
      fn();
    }, delayMs);
    activeTimersRef.current.add(timerId);
    return timerId;
  }, []);

  const bumpSession = useCallback(() => {
    sessionIdRef.current += 1;
    clearAllTimers();
    return sessionIdRef.current;
  }, [clearAllTimers]);

  useEffect(() => {
    return () => {
      sessionIdRef.current += 1;
      clearAllTimers();
    };
  }, [clearAllTimers]);

  return {
    sessionIdRef,
    scheduleTimer,
    cancelTimer,
    clearAllTimers,
    bumpSession,
  };
}
