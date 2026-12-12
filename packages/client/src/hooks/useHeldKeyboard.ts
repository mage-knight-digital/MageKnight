/**
 * Keeps the keyboard inside whatever lies over the table, for as long as it
 * does, and then gives it back to where it was.
 */

import { useEffect, useRef, type KeyboardEvent, type RefObject } from "react";

const ANSWER_SELECTOR = "button:not(:disabled)";

interface HeldKeyboard {
  readonly ref: RefObject<HTMLDivElement | null>;
  readonly tabIndex: -1;
  readonly onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => void;
}

/** Keeps Tab going around the buttons inside. */
function keepTabInside(event: KeyboardEvent<HTMLDivElement>) {
  if (event.key !== "Tab") return;
  const answers = [...event.currentTarget.querySelectorAll<HTMLElement>(ANSWER_SELECTOR)];
  const from = event.shiftKey ? answers.at(0) : answers.at(-1);
  const to = event.shiftKey ? answers.at(-1) : answers.at(0);
  const active = document.activeElement;
  if (active !== from && active !== event.currentTarget) return;
  event.preventDefault();
  to?.focus();
}

/** Spread the result on the outermost element. */
export function useHeldKeyboard(): HeldKeyboard {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const before = document.activeElement;
    // The whole, not an answer, so that a key pressed too soon picks nothing.
    ref.current?.focus({ preventScroll: true });
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
    };
  }, []);

  return { ref, tabIndex: -1, onKeyDown: keepTabInside };
}
