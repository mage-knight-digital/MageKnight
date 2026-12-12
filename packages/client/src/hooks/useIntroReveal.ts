import { useEffect, useRef, useState } from "react";
import { useGameIntro } from "../contexts/GameIntroContext";

export const REVEAL_HIDDEN = "hidden" as const;
export const REVEAL_REVEALING = "revealing" as const;
export const REVEAL_VISIBLE = "visible" as const;

export type RevealState = typeof REVEAL_HIDDEN | typeof REVEAL_REVEALING | typeof REVEAL_VISIBLE;

interface RevealTiming {
  readonly delay: number;
  readonly duration: number;
}

/**
 * When a piece of the table comes into play. Replays and reloads skip the
 * opening sequence, so everything starts out in place.
 */
export function useIntroReveal({ delay, duration }: RevealTiming): RevealState {
  const { shouldRevealUI, isIntroComplete } = useGameIntro();
  const [revealState, setRevealState] = useState<RevealState>(isIntroComplete ? REVEAL_VISIBLE : REVEAL_HIDDEN);
  const hasStartedRef = useRef(isIntroComplete);

  useEffect(() => {
    if (!shouldRevealUI || hasStartedRef.current) return;
    hasStartedRef.current = true;
    let completed = false;
    const revealTimer = setTimeout(() => setRevealState(REVEAL_REVEALING), delay);
    const visibleTimer = setTimeout(() => {
      completed = true;
      setRevealState(REVEAL_VISIBLE);
    }, delay + duration);
    return () => {
      clearTimeout(revealTimer);
      clearTimeout(visibleTimer);
      if (!completed) hasStartedRef.current = false;
    };
  }, [shouldRevealUI, delay, duration]);

  // The intro can be skipped after this mounted.
  if (isIntroComplete && revealState === REVEAL_HIDDEN) return REVEAL_VISIBLE;
  return revealState;
}
