import { useEffect, useState } from "react";
import { useViewport } from "./useViewport";
import { measureTopHudMetrics, type TopHudMetrics } from "../utils/topGapLayout";

const OBSERVED_SELECTORS = [
  ".round-board",
  ".round-board__plate",
  ".round-board__utils",
  ".mana-source-overlay",
  ".hero-mat",
  ".hero-mat__tabs",
  ".turn-plate",
  ".activity-feed__toggle",
] as const;

function metricsEqual(a: TopHudMetrics, b: TopHudMetrics): boolean {
  return (
    a.gap.left === b.gap.left &&
    a.gap.right === b.gap.right &&
    a.gap.width === b.gap.width &&
    a.gap.center === b.gap.center &&
    a.plateBottom === b.plateBottom &&
    a.utilsBottom === b.utilsBottom &&
    a.sourceBottom === b.sourceBottom &&
    a.bottomPlatesTop === b.bottomPlatesTop
  );
}

/**
 * Live-measures the top HUD horizontal gap (RoundBoard <-> ManaSource) and
 * vertical bounds (top/bottom corner plates) so centered overlays never collide
 * with corner plates at any viewport size or when Debug/Concede toggles mount.
 */
export function useTopHudGap(enabled = true): TopHudMetrics {
  const viewport = useViewport();
  const [metrics, setMetrics] = useState<TopHudMetrics>(() =>
    measureTopHudMetrics(viewport.width, viewport.height),
  );

  useEffect(() => {
    if (!enabled || typeof document === "undefined") return;

    const update = () => {
      const next = measureTopHudMetrics(viewport.width, viewport.height);
      setMetrics((prev) => (metricsEqual(prev, next) ? prev : next));
    };

    update();
    const rafId = window.requestAnimationFrame(update);

    let resizeObserver: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(update);
      for (const selector of OBSERVED_SELECTORS) {
        const el = document.querySelector(selector);
        if (el) resizeObserver.observe(el);
      }
    }

    // DebugPanel portals its toggle into .round-board__utils after initial mount.
    let mutationObserver: MutationObserver | null = null;
    const utilsEl = document.querySelector(".round-board__utils");
    if (utilsEl && typeof MutationObserver !== "undefined") {
      mutationObserver = new MutationObserver(update);
      mutationObserver.observe(utilsEl, { childList: true, subtree: true });
    }

    return () => {
      window.cancelAnimationFrame(rafId);
      resizeObserver?.disconnect();
      mutationObserver?.disconnect();
    };
  }, [enabled, viewport.width, viewport.height]);

  return metrics;
}
