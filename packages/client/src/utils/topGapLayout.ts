/**
 * Pure geometry helpers for centering top-edge overlays (CombatPhaseTrack,
 * OfferView header) strictly inside the free horizontal band between the
 * RoundBoard (left) and ManaSourceOverlay (right).
 */

export const TOP_HUD_SIDE_GAP = 8;

export interface TopGapBounds {
  readonly left: number;
  readonly right: number;
  readonly width: number;
  readonly center: number;
}

export interface TopHudMetrics {
  readonly gap: TopGapBounds;
  readonly plateBottom: number;
  readonly utilsBottom: number;
  readonly sourceBottom: number;
  readonly bottomPlatesTop: number;
}

/** Inline positioning anchoring a fixed top-center banner strictly inside RoundBoard <-> ManaSource. */
export function getTopHudGapBannerStyle(hud: TopHudMetrics): {
  readonly left: string;
  readonly maxWidth: string;
} {
  return {
    left: `${hud.gap.center}px`,
    maxWidth: `${hud.gap.width}px`,
  };
}

export function computeTopGapBounds(
  viewportWidth: number,
  leftBarRight: number,
  rightBarLeft: number,
  gap: number = TOP_HUD_SIDE_GAP,
): TopGapBounds {
  const safeLeft = Math.max(gap, Math.ceil(leftBarRight) + gap);
  const safeRight = Math.min(viewportWidth - gap, Math.floor(rightBarLeft) - gap);
  if (safeRight <= safeLeft) {
    const width = Math.max(1, viewportWidth - gap * 2);
    return { left: gap, right: viewportWidth - gap, width, center: viewportWidth / 2 };
  }
  const width = safeRight - safeLeft;
  return { left: safeLeft, right: safeRight, width, center: safeLeft + width / 2 };
}

function getVisibleRect(selector: string): DOMRect | null {
  if (typeof document === "undefined") return null;
  const el = document.querySelector(selector);
  if (!el) return null;
  const style = window.getComputedStyle(el);
  if (style.display === "none" || style.visibility === "hidden" || parseFloat(style.opacity) === 0) {
    return null;
  }
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0 ? rect : null;
}

export function createFallbackTopHudMetrics(
  viewportWidth: number,
  viewportHeight: number,
  gap: number = TOP_HUD_SIDE_GAP,
): TopHudMetrics {
  return {
    gap: computeTopGapBounds(viewportWidth, 0, viewportWidth, gap),
    plateBottom: 0,
    utilsBottom: 0,
    sourceBottom: 0,
    bottomPlatesTop: Math.floor(viewportHeight),
  };
}

export function measureTopHudMetrics(
  viewportWidth: number,
  viewportHeight: number,
  gap: number = TOP_HUD_SIDE_GAP,
): TopHudMetrics {
  const plateRect = getVisibleRect(".round-board__plate");
  const utilsRect = getVisibleRect(".round-board__utils");
  const sourceRect = getVisibleRect(".mana-source-overlay");

  let leftBarRight = plateRect?.right ?? 0;
  // Include utils (Keys / Concede / Debug) whenever they sit in the top bar band.
  if (utilsRect && utilsRect.top < 120) {
    leftBarRight = Math.max(leftBarRight, utilsRect.right);
  }
  const rightBarLeft = sourceRect?.left ?? viewportWidth;

  let bottomPlatesTop = viewportHeight;
  for (const selector of [".hero-mat", ".hero-mat__tabs", ".turn-plate", ".activity-feed__toggle"]) {
    const rect = getVisibleRect(selector);
    if (rect && rect.top < viewportHeight) {
      bottomPlatesTop = Math.min(bottomPlatesTop, rect.top);
    }
  }

  return {
    gap: computeTopGapBounds(viewportWidth, leftBarRight, rightBarLeft, gap),
    plateBottom: plateRect ? Math.ceil(plateRect.bottom) : 0,
    utilsBottom: utilsRect ? Math.ceil(utilsRect.bottom) : 0,
    sourceBottom: sourceRect ? Math.ceil(sourceRect.bottom) : 0,
    bottomPlatesTop: Math.floor(bottomPlatesTop),
  };
}
