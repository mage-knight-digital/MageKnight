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

function restoreFocusIfLost(container: HTMLDivElement): void {
  if (!container.isConnected) return;
  const active = container.ownerDocument.activeElement;
  const isLostToDocument =
    !active ||
    active === container.ownerDocument.body ||
    active === container.ownerDocument.documentElement ||
    !active.isConnected;
  const isDisabledInside =
    active instanceof HTMLElement && active.hasAttribute("disabled") && container.contains(active);
  if (isLostToDocument || isDisabledInside) {
    container.focus({ preventScroll: true });
  }
}

/** Spread the result on the outermost element. */
export function useHeldKeyboard(initialFocusSelector?: string, enabled: boolean = true): HeldKeyboard {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!enabled) return;
    const container = ref.current;
    const before = document.activeElement;
    // Focus the requested control if provided; otherwise the whole container,
    // so that a key pressed too soon picks nothing.
    const initialTarget = initialFocusSelector
      ? container?.querySelector<HTMLElement>(initialFocusSelector)
      : null;
    (initialTarget ?? container)?.focus({ preventScroll: true });

    if (!container) return;

    const ObserverCtor =
      container.ownerDocument.defaultView?.MutationObserver ??
      (typeof MutationObserver === "function" ? MutationObserver : null);
    let observer: MutationObserver | null = null;
    if (ObserverCtor) {
      observer = new ObserverCtor(() => restoreFocusIfLost(container));
      observer.observe(container, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ["disabled"],
      });
    }

    return () => {
      observer?.disconnect();
      if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
    };
  }, [initialFocusSelector, enabled]);

  useEffect(() => {
    if (enabled && ref.current) restoreFocusIfLost(ref.current);
  });

  return {
    ref,
    tabIndex: -1,
    onKeyDown: (event) => {
      if (!enabled) return;
      keepTabInside(event);
    },
  };
}
