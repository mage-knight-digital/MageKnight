/**
 * Pure history-state helpers so browser Back/Forward (`popstate`) navigates
 * cleanly between Main Menu and pre-game sub-views (Solo, Hotseat, Create,
 * Join) without altering `/game/:id` or `?mode=replay` URLs.
 */

export type MenuHistoryViewKind = "menu" | "solo" | "hotseat" | "create" | "join";

export const MENU_HISTORY_STATE_KEY = "mkView" as const;

/** Resolve a pre-game view from `window.history.state` (used for browser Back/Forward). */
export function resolveViewKindFromHistoryState(historyState: unknown): MenuHistoryViewKind {
  if (typeof historyState !== "object" || historyState === null) return "menu";
  const value = (historyState as Record<string, unknown>)[MENU_HISTORY_STATE_KEY];
  if (
    value === "solo" ||
    value === "hotseat" ||
    value === "create" ||
    value === "join" ||
    value === "menu"
  ) {
    return value;
  }
  return "menu";
}

/** Push a lightweight history entry when transitioning between Main Menu and a pre-game sub-view. */
export function pushMenuViewHistory(kind: MenuHistoryViewKind): void {
  if (typeof window === "undefined") return;
  if (resolveViewKindFromHistoryState(window.history.state) === kind) return;
  const currentUrl = `${window.location.pathname}${window.location.search}${window.location.hash}`;
  window.history.pushState({ [MENU_HISTORY_STATE_KEY]: kind }, "", currentUrl);
}
