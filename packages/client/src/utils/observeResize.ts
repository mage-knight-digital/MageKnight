/**
 * Coalesced ResizeObserver subscription that defers notifications into
 * `requestAnimationFrame` (and cancels pending frames on cleanup) so DOM or
 * React state mutations triggered by a resize never re-enter the same
 * ResizeObserver delivery cycle ("ResizeObserver loop completed with undelivered notifications").
 */
export function observeElementsResize(
  elements: readonly (Element | null | undefined)[],
  callback: () => void,
): () => void {
  if (typeof ResizeObserver === "undefined") return () => {};
  const targets = elements.filter((el): el is Element => el != null);
  if (targets.length === 0) return () => {};

  let rafId: number | null = null;
  let disconnected = false;
  const schedule = () => {
    if (disconnected || rafId !== null) return;
    if (typeof window !== "undefined" && typeof window.requestAnimationFrame === "function") {
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        if (!disconnected) callback();
      });
    } else {
      callback();
    }
  };

  const observer = new ResizeObserver(schedule);
  for (const el of targets) {
    observer.observe(el);
  }

  return () => {
    disconnected = true;
    if (
      rafId !== null &&
      typeof window !== "undefined" &&
      typeof window.cancelAnimationFrame === "function"
    ) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    observer.disconnect();
  };
}
