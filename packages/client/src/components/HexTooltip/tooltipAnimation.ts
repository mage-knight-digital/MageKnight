import type { CSSProperties } from "react";

const TOOLTIP_LINE_DELAY_SECONDS = 0.08;

/**
 * Compute staggered entrance animation delay style for hex tooltip lines.
 */
export function getTooltipLineStyle(index: number, isAnimating = true): CSSProperties {
  return {
    animationDelay: isAnimating ? `${index * TOOLTIP_LINE_DELAY_SECONDS}s` : "0s",
  };
}
