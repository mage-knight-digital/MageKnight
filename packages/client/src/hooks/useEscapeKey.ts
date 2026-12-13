import { useEffect } from "react";
import { isUnhandledEscapeKey } from "../utils/hotkeys";

/** Listen for a fresh, unhandled Escape keydown on window while `enabled` is true. */
export function useEscapeKey(enabled: boolean, onEscape: () => void): void {
  useEffect(() => {
    if (!enabled) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (isUnhandledEscapeKey(event)) {
        event.preventDefault();
        onEscape();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [enabled, onEscape]);
}
