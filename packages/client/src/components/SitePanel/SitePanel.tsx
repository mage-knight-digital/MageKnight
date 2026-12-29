/**
 * SitePanel - Detailed site information panel
 *
 * Shows comprehensive site info in a slide-in panel on the right side.
 * Used for:
 * - Scouting: Click into tooltip to see full details
 * - Arrival: Auto-opens when landing on an interactive site
 */

import { memo, useEffect, useRef, useState } from "react";
import type { SiteOptions, TimeOfDay } from "@mage-knight/shared";
import {
  CITY_COLOR_WHITE,
  getSitePanelInfo,
  getSiteStatus,
  isConquerAndHoldScenario,
  isStartingTile,
} from "@mage-knight/shared";
import type { ClientHexState } from "../../rust";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { computeEffectiveUnitRecruitCost } from "../OfferView";
import {
  useIsOverlayActive,
  useRegisterDismissiblePanel,
} from "../../contexts/OverlayContext";
import { CityShieldSummary } from "../CityShieldSummary/CityShieldSummary";
import { SiteIcon, GameIcon } from "../Icons";
import {
  formatSiteName,
  getRecruitSiteFromType,
  getSiteIconType,
  getUnitsRecruitableAtSite,
  resolveMegapolisAnchorHex,
} from "./sitePresentation";
import {
  computeFortificationInfo,
  FortificationSummary,
} from "./SiteFortificationSummary";
import { SiteScoutingSections } from "./SiteScoutingSections";
import { SiteArrivalSections } from "./SiteArrivalSections";
import { observeElementsResize } from "../../utils/observeResize";
import "./SitePanel.css";

export { getRecruitSiteFromType, getUnitsRecruitableAtSite };

export interface SitePanelProps {
  /** Whether the panel is open */
  isOpen: boolean;
  /** The site options data */
  siteOptions: SiteOptions | null;
  /** The hex state (for enemy info) */
  hex: ClientHexState | null;
  /** Callback when panel is closed */
  onClose: () => void;
  /** Whether this is arrival mode (shows action buttons) vs scouting mode */
  isArrivalMode?: boolean;
  /** Current time of day (for enemy reveal info) */
  timeOfDay?: TimeOfDay;
  /** Callback to navigate to unit offer panel */
  onNavigateToUnitOffer?: () => void;
  /** Whether the player can currently heal at this site */
  canHealNow?: boolean;
  /** Callback to open the healing allocation overlay */
  onOpenHealing?: () => void;
  /** Whether the hero is standing on this inspected hex right now */
  isPlayerHere?: boolean;
  /** Whether the hero is actively parleying at this inspected hex right now */
  isInteractingHere?: boolean;
  /** Explanation shown when the player is on this site and blocked by reputation `-7` (`X`) */
  blockedInteractionReason?: string | null;
}

export const SitePanel = memo(function SitePanel({
  isOpen,
  siteOptions: arrivalOptions,
  hex,
  onClose,
  isArrivalMode = false,
  timeOfDay,
  onNavigateToUnitOffer,
  canHealNow = false,
  onOpenHealing,
  isPlayerHere = false,
  isInteractingHere = false,
  blockedInteractionReason = null,
}: SitePanelProps) {
  const [isAnimating, setIsAnimating] = useState(false);
  const [shouldRender, setShouldRender] = useState(false);
  const [canScrollDown, setCanScrollDown] = useState(false);
  const contentRef = useRef<HTMLDivElement | null>(null);

  if (isOpen && !shouldRender) {
    setShouldRender(true);
  }
  if (!isOpen && isAnimating) {
    setIsAnimating(false);
  }

  const { state } = useGame();
  const viewerPlayer = useMyPlayer();

  useEffect(() => {
    if (isOpen) {
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          setIsAnimating(true);
        });
      });
    } else {
      const timer = setTimeout(() => {
        setShouldRender(false);
      }, 300);
      return () => clearTimeout(timer);
    }
  }, [isOpen]);

  useEffect(() => {
    if (!shouldRender) return;
    const el = contentRef.current;
    if (!el) return;
    const syncScroll = () => {
      const hasMore = el.scrollHeight - el.clientHeight - el.scrollTop > 8;
      setCanScrollDown((prev) => (prev === hasMore ? prev : hasMore));
    };
    syncScroll();
    const rafId = typeof window !== "undefined" ? window.requestAnimationFrame(syncScroll) : null;
    el.addEventListener("scroll", syncScroll, { passive: true });
    const stopObserving = observeElementsResize([el], syncScroll);
    return () => {
      if (rafId !== null && typeof window !== "undefined") window.cancelAnimationFrame(rafId);
      el.removeEventListener("scroll", syncScroll);
      stopObserving();
    };
  }, [shouldRender, isOpen, hex?.site?.siteType, arrivalOptions?.siteType, blockedInteractionReason]);

  const site = hex?.site;
  const isUnliberated = site?.requiresLiberation && !site.isConquered;
  const siteOptions = isUnliberated || site?.isDestroyed ? null : arrivalOptions;
  const isEffectivelyOpen = isOpen && Boolean(siteOptions || site);
  const isBlockedByOverlay = useIsOverlayActive();

  useRegisterDismissiblePanel(isEffectivelyOpen);
  useEscapeKey(isEffectivelyOpen && !isBlockedByOverlay, onClose);

  if (!shouldRender || (!siteOptions && !site)) {
    return null;
  }

  const siteType = siteOptions?.siteType ?? site?.siteType ?? "unknown";
  const siteName = siteOptions?.siteName ?? formatSiteName(siteType, site);
  const isConquered = site?.requiresLiberation
    ? site.isConquered
    : siteOptions?.isConquered ?? site?.isConquered ?? false;
  const status = getSiteStatus({
    isConquered,
    requiresLiberation: site?.requiresLiberation,
    isSealed: site?.isSealed,
    isDestroyed: site?.isDestroyed,
  });
  const siteIconType = site?.isDestroyed ? "ancient_ruins" : getSiteIconType(siteType, site?.cityColor);
  const isConquerAndHold = isConquerAndHoldScenario(state?.scenarioId);
  const hasVariantAmbush = Boolean(
    hex?.hasAmbush ||
      (state?.ambushVariant &&
        hex &&
        hex.rampagingEnemies.length > 0 &&
        !isStartingTile(hex.tileId))
  );

  const effectiveHex =
    hex && state ? resolveMegapolisAnchorHex(hex, state.map.hexes) : hex;

  const sharedPanelInfo = site
    ? getSitePanelInfo({
        siteType: site.siteType,
        isConquered: site.isConquered,
        isDestroyed: site.isDestroyed,
        requiresLiberation: site.requiresLiberation,
        isSealed: site.isSealed,
        isBurned: site.isBurned,
        timeOfDay,
        hasUnrevealedEnemies: effectiveHex?.enemies?.some((e) => !e.isRevealed) ?? false,
        hasEnemies: (effectiveHex?.enemies?.length ?? 0) > 0,
        mineColor: site.mineColor ?? undefined,
        cityColor: site.cityColor ?? undefined,
        partnerCityColor: site.partnerCityColor ?? undefined,
        cityLevel: site.cityLevel ?? undefined,
        isConquerAndHold,
        portalClosed: state?.portalClosed,
      })
    : null;
  const effectiveShieldTokens = effectiveHex?.shieldTokens;

  const scoutingInfo = site && !siteOptions ? sharedPanelInfo : null;
  const panelSections = scoutingInfo?.sections ?? sharedPanelInfo?.sections ?? null;
  const shouldShowSpecial = !panelSections || panelSections.length === 0;

  const fortificationInfo = computeFortificationInfo(
    siteType,
    effectiveHex?.enemies,
    isConquered,
    site?.isDestroyed
  );

  const recruitSite = site?.isDestroyed ? null : getRecruitSiteFromType(siteType);
  const isWhiteCity =
    site?.cityColor === CITY_COLOR_WHITE || site?.partnerCityColor === CITY_COLOR_WHITE;
  const rawRecruitableUnits =
    !isUnliberated && recruitSite && state?.offers.units
      ? getUnitsRecruitableAtSite(state.offers.units, recruitSite, isConquerAndHold, isWhiteCity)
      : null;
  const playerReputation = viewerPlayer?.reputation ?? 0;
  const recruitableUnits = rawRecruitableUnits
    ? rawRecruitableUnits.map((unit) => {
        const costInfo = computeEffectiveUnitRecruitCost(unit.id, playerReputation);
        if (!costInfo) return unit;
        const costLabel = costInfo.isBlockedByXSpace
          ? `${costInfo.baseCost} Influence, rep X`
          : `${costInfo.effectiveCost} Influence`;
        return { ...unit, costLabel };
      })
    : null;

  return (
    <div className={`site-panel ${isOpen && isAnimating ? "site-panel--open" : ""}`}>
      <div className="site-panel__header">
        <div className="site-panel__title">
          {siteIconType ? (
            <SiteIcon site={siteIconType} size={32} className="site-panel__icon" />
          ) : (
            <span className="site-panel__icon">📍</span>
          )}
          <span className="site-panel__name">{siteName}</span>
          {status && <span className="site-panel__status">{status}</span>}
        </div>
        <button className="site-panel__close" onClick={onClose} aria-label="Close panel">
          ✕
        </button>
      </div>

      <div className="site-panel__body">
      <div
        className="site-panel__content"
        ref={contentRef}
        data-can-scroll-down={canScrollDown ? "true" : undefined}
      >
        {siteIconType && (
          <div className="site-panel__artwork">
            <SiteIcon site={siteIconType} size={160} className="site-panel__artwork-sprite" />
          </div>
        )}

        {fortificationInfo && <FortificationSummary info={fortificationInfo} />}

        <CityShieldSummary
          site={site ? { ...site, isConquered } : null}
          shieldTokens={effectiveShieldTokens}
          players={state?.players}
          variant="panel"
        />

        {hex && state?.volkareCamp?.pursuedHexes[`${hex.coord.q},${hex.coord.r}`] && (
          <div className="site-panel__pursuit-badge" data-testid="site-panel-pursuit-badge">
            Stragglers Pursued
          </div>
        )}

        {blockedInteractionReason && (
          <div className="site-panel__restriction" role="status" data-testid="site-panel-blocked-reason">
            <GameIcon type="block" size={24} className="site-panel__restriction-icon" />
            <div className="site-panel__restriction-text">
              <strong>Interaction unavailable</strong>
              <span>{blockedInteractionReason}</span>
            </div>
          </div>
        )}

        {scoutingInfo && (
          <SiteScoutingSections
            info={scoutingInfo}
            site={hex?.site}
            players={state?.players}
            enemies={effectiveHex?.enemies}
            hasVariantAmbush={hasVariantAmbush}
            shouldShowSpecial={shouldShowSpecial}
            recruitableUnits={recruitableUnits}
            onNavigateToUnitOffer={onNavigateToUnitOffer}
            canHealNow={canHealNow}
            onOpenHealing={onOpenHealing}
            onClose={onClose}
          />
        )}

        {siteOptions && (
          <SiteArrivalSections
            siteOptions={siteOptions}
            siteType={siteType}
            enemies={effectiveHex?.enemies}
            hasVariantAmbush={hasVariantAmbush}
            recruitableUnits={recruitableUnits}
            onNavigateToUnitOffer={onNavigateToUnitOffer}
            canHealNow={canHealNow}
            onOpenHealing={onOpenHealing}
            onClose={onClose}
          />
        )}

        {(siteOptions?.endOfTurnEffect || siteOptions?.startOfTurnEffect) && (
          <section className="site-panel__section">
            <h3 className="site-panel__section-title">
              <GameIcon type="spell" size={20} className="site-panel__section-icon" />
              Effects
            </h3>
            <div className="site-panel__section-content">
              {siteOptions.startOfTurnEffect && (
                <div className="site-panel__effect">
                  <span className="site-panel__effect-timing">Start of turn:</span>
                  <span>{siteOptions.startOfTurnEffect}</span>
                </div>
              )}
              {siteOptions.endOfTurnEffect && (
                <div className="site-panel__effect">
                  <span className="site-panel__effect-timing">End of turn:</span>
                  <span>{siteOptions.endOfTurnEffect}</span>
                </div>
              )}
            </div>
          </section>
        )}

        {panelSections &&
          panelSections.map((section, idx) => (
            <section key={idx} className="site-panel__section">
              <h3 className="site-panel__section-title">{section.title}</h3>
              <div className="site-panel__section-content">
                {section.body.map((line, lineIdx) => (
                  <p key={lineIdx} className="site-panel__description">
                    {line}
                  </p>
                ))}
              </div>
            </section>
          ))}
      </div>
      {canScrollDown && (
        <div className="site-panel__scroll-cue" aria-hidden="true">
          <span>More details below</span>
        </div>
      )}
      </div>

      {!site?.isDestroyed && <div className="site-panel__footer">
        {blockedInteractionReason ? (
          <div className="site-panel__mode-indicator">Interaction unavailable at current reputation</div>
        ) : isInteractingHere ? (
          <div className="site-panel__mode-indicator">Parley in progress at this site</div>
        ) : isPlayerHere || isArrivalMode ? (
          <div className="site-panel__mode-indicator">
            You are standing here. Use your turn plate or press Space to act.
          </div>
        ) : (
          <div className="site-panel__mode-indicator">Scouting mode. Move here to interact.</div>
        )}
      </div>}
    </div>
  );
});
