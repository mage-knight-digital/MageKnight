/**
 * SiteParleyBar - top-center tabletop status bar active during Site Parley Mode.
 *
 * Spatial twin of `CombatPhaseTrack`: anchored cleanly inside the top HUD gap
 * between `RoundBoard` and `ManaSourceOverlay` via `useTopHudGap(true)` (`z-index: 160`).
 */

import { memo, useEffect, useRef, useState, type CSSProperties } from "react";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { observeElementsResize } from "../../utils/observeResize";
import { publishSiteParleyBarBottom } from "../../utils/parleyLayoutSync";
import { SiteIcon } from "../Icons";
import { OFFER_PANE_UNITS, type OfferPane } from "../OfferView";
import { TableGlyph, TABLE_GLYPH_INFLUENCE } from "../TableGlyph";
import type { SiteParleyModel } from "./siteParleyModel";
import "./SiteParleyBar.css";

const COMPACT_BAR_THRESHOLD_PX = 680;

export interface SiteParleyBarProps {
  readonly model: SiteParleyModel;
  readonly isTrayCollapsed: boolean;
  readonly onToggleTray: () => void;
  readonly onOpenOffer: (pane: OfferPane) => void;
}

export const SiteParleyBar = memo(function SiteParleyBar({
  model,
  isTrayCollapsed,
  onToggleTray,
  onOpenOffer,
}: SiteParleyBarProps) {
  const { gap } = useTopHudGap(true);
  const barRef = useRef<HTMLElement | null>(null);

  // Track effectiveInfluence increments so the counter lands softly on each Influence play.
  const [pulseState, setPulseState] = useState({
    value: model.influence.effectiveInfluence,
    count: 0,
  });
  if (pulseState.value !== model.influence.effectiveInfluence) {
    setPulseState({
      value: model.influence.effectiveInfluence,
      count:
        model.influence.effectiveInfluence > pulseState.value
          ? pulseState.count + 1
          : pulseState.count,
    });
  }

  useEffect(() => {
    const el = barRef.current;
    if (!el) return;
    const syncBottom = () => {
      // Bar is fixed at top: 0, so offsetHeight gives its exact resting bottom
      // immune to the slide-in translateY(-100%) entrance animation.
      const height = Math.max(el.offsetHeight, Math.ceil(el.getBoundingClientRect().height));
      publishSiteParleyBarBottom(height > 0 ? height : null);
    };
    syncBottom();
    const stop = observeElementsResize([el], syncBottom);
    return () => {
      stop();
      publishSiteParleyBarBottom(null);
    };
  }, [gap.width, model.title, model.influence.breakdownText, model.instruction, isTrayCollapsed]);

  const isCompact = gap.width < COMPACT_BAR_THRESHOLD_PX;
  const barStyle: CSSProperties = {
    left: `${gap.center}px`,
    maxWidth: `${gap.width}px`,
  };

  return (
    <section
      ref={barRef}
      className={isCompact ? "parley-bar parley-bar--compact" : "parley-bar"}
      style={barStyle}
      aria-label={model.title}
      data-testid="site-parley-bar"
    >
      <div className="parley-bar__row">
        <div className="parley-bar__identity">
          {model.siteIconType && (
            <SiteIcon site={model.siteIconType} size={isCompact ? 22 : 26} className="parley-bar__icon" />
          )}
          <h2 className="parley-bar__title">{model.title}</h2>
        </div>

        <div
          className="parley-bar__influence"
          data-testid="parley-effective-influence"
          aria-live="polite"
        >
          <TableGlyph name={TABLE_GLYPH_INFLUENCE} className="parley-bar__influence-glyph" />
          <span
            key={pulseState.count}
            className={
              pulseState.count > 0
                ? "parley-bar__influence-value parley-bar__influence-value--changed"
                : "parley-bar__influence-value"
            }
          >
            {`${model.influence.effectiveInfluence} Influence`}
          </span>
          {model.influence.breakdownText && (
            <span className="parley-bar__breakdown" data-testid="parley-influence-breakdown">
              {model.influence.breakdownText}
            </span>
          )}
        </div>

        <div className="parley-bar__controls">
          <button
            type="button"
            className="parley-bar__btn"
            aria-expanded={!isTrayCollapsed}
            data-testid="parley-toggle-tray-btn"
            onClick={onToggleTray}
            title={
              isTrayCollapsed
                ? "Show site services and offers"
                : "Hide the offer strip to inspect the map"
            }
          >
            {isTrayCollapsed ? "Show offers" : "Map view"}
          </button>
          <button
            type="button"
            className="parley-bar__link"
            data-testid="parley-all-offers-btn"
            onClick={() => onOpenOffer(OFFER_PANE_UNITS)}
            title="Inspect all offers across the table (4)"
          >
            All offers
          </button>
        </div>
      </div>

      <p className="parley-bar__instruction" data-testid="parley-instruction" aria-live="polite">
        {model.instruction}
      </p>
    </section>
  );
});
