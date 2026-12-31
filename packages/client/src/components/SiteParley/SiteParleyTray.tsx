/**
 * SiteParleyTray - non-blocking diegetic tabletop strip showing the current site's
 * direct services (Row A) and site-filtered eligible offers (Row B).
 *
 * Sits cleanly in the upper-center tabletop band (`z-index: 155`) with a
 * `pointer-events: none` wrapper so the live map remains visible around it and
 * `PixiPlayArea` + `PixiFloatingHand` stay 100% live below it.
 */

import { memo, useContext, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { useOverlayFlags } from "../../contexts/OverlayContext";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { useViewport } from "../../hooks/useViewport";
import type { LegalAction } from "../../rust/types";
import { observeElementsResize } from "../../utils/observeResize";
import {
  publishSiteParleyBottom,
  useSiteParleyBarBottom,
} from "../../utils/parleyLayoutSync";
import { loadWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { CARD_ASPECT } from "../CardInteraction/cardStageGeometry";
import { CardInteractionContext } from "../CardInteraction/CardInteractionContext";
import { CARD_INTERACTION_STATE_IDLE } from "../CardInteraction/types";
import { getPlayedCardTrayTopY } from "../Hand/playedCards";
import { RecruitSlotDialog, type RecruitSlotSelection } from "../OfferView/RecruitSlotDialog";
import { Piece, PIECE_CARD, PIECE_UNIT } from "../PiecePicker";
import { getPieceSpriteData } from "../PiecePicker/pieceFace";
import { TableGlyph, TABLE_GLYPH_HEAL, TABLE_GLYPH_INFLUENCE } from "../TableGlyph";
import {
  PARLEY_OFFER_TAB_MONASTERY_AA,
  PARLEY_OFFER_TAB_UNITS,
  PARLEY_SERVICE_HEAL,
  type ParleyOfferCard,
  type ParleyOfferTabId,
  type ParleyServiceItem,
  type SiteParleyModel,
} from "./siteParleyModel";
import "./SiteParleyTray.css";

const TRAY_GAP_BELOW_BAR_PX = 8;
const TRAY_BOTTOM_MARGIN_PX = 10;
const SITE_PANEL_TUCK_WIDTH_PX = 1360;
const SITE_PANEL_DRAWER_WIDTH_PX = 404;
const MONASTERY_COMBINED_LIMIT = 5;
const MIN_PIECE_HEIGHT_PX = 112;
const COMPACT_MIN_PIECE_HEIGHT_PX = 92;
const COMPACT_VIEWPORT_HEIGHT_PX = 640;
const MAX_PIECE_HEIGHT_PX = 212;
const SLOT_PADDING_X_PX = 14;
const ROW_GAP_PX = 12;

export interface SiteParleyTrayProps {
  readonly model: SiteParleyModel;
  readonly epoch: number;
  readonly isYielding?: boolean;
  /** True during the 160ms collapse fade-out (sets pointer-events: none immediately). */
  readonly isExiting?: boolean;
  readonly onDispatch: (action: LegalAction, actionEpoch?: number) => void;
  readonly onOpenHealing: () => void;
}

function pickDefaultTab(model: SiteParleyModel): ParleyOfferTabId | null {
  if (model.categories.length === 0) return null;
  const firstAffordable = model.categories.find((c) => c.affordableCount > 0);
  if (firstAffordable) return firstAffordable.id;
  const firstNonEmpty = model.categories.find((c) => c.cards.length > 0);
  return firstNonEmpty?.id ?? model.categories[0]!.id;
}

function shouldCombineMonasteryCategories(model: SiteParleyModel): boolean {
  if (model.categories.length !== 2) return false;
  const ids = new Set(model.categories.map((c) => c.id));
  return (
    ids.has(PARLEY_OFFER_TAB_UNITS) &&
    ids.has(PARLEY_OFFER_TAB_MONASTERY_AA) &&
    model.totalOfferCount <= MONASTERY_COMBINED_LIMIT
  );
}

function ServicePlate({
  service,
  onClick,
}: {
  readonly service: ParleyServiceItem;
  readonly onClick: () => void;
}) {
  const glyph = service.kind === PARLEY_SERVICE_HEAL ? TABLE_GLYPH_HEAL : TABLE_GLYPH_INFLUENCE;
  const isHeal = service.kind === PARLEY_SERVICE_HEAL;
  return (
    <button
      type="button"
      className={
        service.isAvailable
          ? "parley-service parley-service--available"
          : "parley-service parley-service--unavailable"
      }
      disabled={!service.isAvailable}
      onClick={onClick}
      data-testid={`parley-service-${service.kind}`}
    >
      <span className="parley-service__icon" aria-hidden="true">
        <TableGlyph name={glyph} />
      </span>
      <span className="parley-service__copy">
        <span className="parley-service__title">{service.title}</span>
        <span className="parley-service__meta">
          {service.isAvailable && isHeal
            ? `${service.costText}, ${service.statusText}`
            : service.statusText}
        </span>
      </span>
    </button>
  );
}

export const SiteParleyTray = memo(function SiteParleyTray({
  model,
  epoch,
  isYielding = false,
  isExiting = false,
  onDispatch,
  onOpenHealing,
}: SiteParleyTrayProps) {
  const viewport = useViewport();
  const hud = useTopHudGap(true);
  const { hasDismissiblePanel } = useOverlayFlags();
  const cardInteraction = useContext(CardInteractionContext);
  const isCardStaged =
    cardInteraction !== null &&
    cardInteraction.state.type !== CARD_INTERACTION_STATE_IDLE;
  const barBottom = useSiteParleyBarBottom(true);
  const trayRef = useRef<HTMLDivElement | null>(null);

  const [selectedTab, setSelectedTab] = useState<ParleyOfferTabId | null>(() =>
    pickDefaultTab(model),
  );
  const [recruitSlotSelection, setRecruitSlotSelection] =
    useState<RecruitSlotSelection | null>(null);

  const activeRecruitSlotChoice =
    recruitSlotSelection?.epoch === epoch ? recruitSlotSelection : null;

  const isCombinedMonastery = shouldCombineMonasteryCategories(model);
  const showTabs = model.categories.length > 1 && !isCombinedMonastery;

  const activeTabId = useMemo<ParleyOfferTabId | null>(() => {
    if (!showTabs) return model.categories[0]?.id ?? null;
    if (selectedTab && model.categories.some((c) => c.id === selectedTab)) {
      return selectedTab;
    }
    return pickDefaultTab(model);
  }, [showTabs, selectedTab, model]);

  const visibleCards = useMemo<readonly ParleyOfferCard[]>(() => {
    if (isCombinedMonastery) {
      return model.categories.flatMap((c) => c.cards);
    }
    if (!activeTabId) return [];
    return model.categories.find((c) => c.id === activeTabId)?.cards ?? [];
  }, [isCombinedMonastery, model.categories, activeTabId]);

  // Warm visible sprite sheets off-main-thread so `<Piece preferCanvasBlit>` renders crisply.
  useEffect(() => {
    const srcs = new Set<string>();
    for (const card of visibleCards) {
      const sprite = getPieceSpriteData(card.kind === "unit" ? PIECE_UNIT : PIECE_CARD, card.id);
      if (sprite?.src) srcs.add(sprite.src);
    }
    for (const src of srcs) {
      void loadWarmedSheetSource(src);
    }
  }, [visibleCards]);

  // Collapse/tuck automatically when right-docked SitePanel is open on narrow screens (< 1360px).
  const isTuckedForSitePanel = hasDismissiblePanel && viewport.width < SITE_PANEL_TUCK_WIDTH_PX;
  const effectiveYielding = isYielding || isCardStaged || activeRecruitSlotChoice !== null;

  // Publish live tray bottom Y so PixiFloatingHand hover clears the tray cleanly.
  useEffect(() => {
    if (isTuckedForSitePanel) {
      publishSiteParleyBottom(null);
      return;
    }
    const el = trayRef.current;
    if (!el) return;
    const syncBottom = () => {
      const rect = el.getBoundingClientRect();
      publishSiteParleyBottom(rect.bottom > 0 ? rect.bottom : null);
    };
    syncBottom();
    const stop = observeElementsResize([el], syncBottom);
    return () => {
      stop();
      publishSiteParleyBottom(null);
    };
  }, [
    isTuckedForSitePanel,
    barBottom,
    viewport.width,
    viewport.height,
    visibleCards.length,
    model.services.length,
    showTabs,
  ]);

  if (isTuckedForSitePanel) {
    return null;
  }

  const fallbackBarBottom = viewport.height <= 760 ? 64 : 76;
  const trayTop = (barBottom ?? fallbackBarBottom) + TRAY_GAP_BELOW_BAR_PX;
  const playedTrayTopY = getPlayedCardTrayTopY(viewport, "ready");
  const bottomCeiling = Math.min(playedTrayTopY, hud.bottomPlatesTop);
  const trayMaxHeight = Math.max(150, bottomCeiling - trayTop - TRAY_BOTTOM_MARGIN_PX);

  const topCornerBottom = Math.max(hud.plateBottom, hud.sourceBottom);
  const sitsInTopCornerBand = !hasDismissiblePanel && topCornerBottom > 0 && trayTop < topCornerBottom;
  const baseTrayMaxWidth = hasDismissiblePanel
    ? Math.max(320, Math.min(980, viewport.width - SITE_PANEL_DRAWER_WIDTH_PX - 24))
    : Math.min(Math.round(viewport.width * 0.92), 980);
  const trayMaxWidth = sitsInTopCornerBand
    ? Math.min(baseTrayMaxWidth, Math.max(260, hud.gap.width))
    : baseTrayMaxWidth;

  const servicesRowAllowance = model.services.length > 0 ? 54 : 0;
  const tabsRowAllowance = showTabs ? 36 : 0;
  const captionAllowance = 66;
  const verticalBudgetForPiece = Math.floor(
    trayMaxHeight - servicesRowAllowance - tabsRowAllowance - captionAllowance - 14,
  );
  const cardCount = Math.max(1, visibleCards.length);
  const horizontalWidthPerCard = Math.floor(
    (trayMaxWidth - 28 - Math.max(0, cardCount - 1) * ROW_GAP_PX) / cardCount - SLOT_PADDING_X_PX,
  );
  const horizontalBudgetForPiece = Math.floor(horizontalWidthPerCard / CARD_ASPECT);
  const minPieceHeight =
    viewport.height <= COMPACT_VIEWPORT_HEIGHT_PX ? COMPACT_MIN_PIECE_HEIGHT_PX : MIN_PIECE_HEIGHT_PX;
  const pieceHeight = Math.max(
    minPieceHeight,
    Math.min(MAX_PIECE_HEIGHT_PX, verticalBudgetForPiece, horizontalBudgetForPiece),
  );

  // Align horizontally with SiteParleyBar's top-HUD gap axis so the tray clears RoundBoard & ManaSource.
  const estimatedRowWidth =
    visibleCards.length > 0
      ? visibleCards.length * (Math.round(pieceHeight * CARD_ASPECT) + SLOT_PADDING_X_PX) +
        Math.max(0, visibleCards.length - 1) * ROW_GAP_PX +
        12
      : 320;
  const clampedTrayHalf = Math.min(trayMaxWidth, Math.max(260, estimatedRowWidth)) / 2;
  const leftEdgeMin = sitsInTopCornerBand ? hud.gap.left + clampedTrayHalf : clampedTrayHalf + 12;
  const rightEdgeMax = sitsInTopCornerBand
    ? hud.gap.right - clampedTrayHalf
    : viewport.width - clampedTrayHalf - 12;
  const alignedCenterX = Math.round(
    leftEdgeMin <= rightEdgeMax
      ? Math.max(leftEdgeMin, Math.min(hud.gap.center, rightEdgeMax))
      : hud.gap.center,
  );
  const trayStyle: CSSProperties = {
    top: `${trayTop}px`,
    maxWidth: `${trayMaxWidth}px`,
    left: `${
      hasDismissiblePanel
        ? Math.round((viewport.width - SITE_PANEL_DRAWER_WIDTH_PX) / 2)
        : alignedCenterX
    }px`,
  };

  const handleServiceClick = (service: ParleyServiceItem) => {
    if (!service.isAvailable) return;
    if (service.kind === PARLEY_SERVICE_HEAL) {
      onOpenHealing();
      return;
    }
    if (service.action) {
      onDispatch(service.action, epoch);
    }
  };

  const handleOfferPick = (card: ParleyOfferCard) => {
    if (!card.canAcquire) return;
    if (card.recruitSlotOptions && card.recruitSlotOptions.length > 1) {
      setRecruitSlotSelection({
        unitId: card.id,
        options: card.recruitSlotOptions,
        epoch,
      });
      return;
    }
    if (card.action) {
      onDispatch(card.action, epoch);
    }
  };

  return (
    <>
      <div
        ref={trayRef}
        className={[
          "parley-tray",
          effectiveYielding && "parley-tray--yielding",
          isExiting && "parley-tray--exiting",
        ]
          .filter(Boolean)
          .join(" ")}
        style={isExiting ? { ...trayStyle, pointerEvents: "none" } : trayStyle}
        aria-hidden={effectiveYielding || isExiting || undefined}
        data-testid="site-parley-tray"
        data-yielding={effectiveYielding ? "true" : undefined}
        data-exiting={isExiting ? "true" : undefined}
      >
        {model.services.length > 0 && (
          <div className="parley-tray__services" role="group" aria-label="Site services">
            {model.services.map((service) => (
              <ServicePlate
                key={service.kind}
                service={service}
                onClick={() => handleServiceClick(service)}
              />
            ))}
          </div>
        )}

        {(visibleCards.length > 0 || showTabs || model.emptyOfferNote) && (
          <div className="parley-tray__offers">
            {showTabs && (
              <div className="parley-tray__tabs" role="tablist" aria-label="Site offer categories">
                {model.categories.map((category) => {
                  const isActive = category.id === activeTabId;
                  return (
                    <button
                      key={category.id}
                      type="button"
                      role="tab"
                      aria-selected={isActive}
                      className={
                        isActive ? "parley-tray__tab parley-tray__tab--active" : "parley-tray__tab"
                      }
                      data-testid={`parley-tab-${category.id}`}
                      onClick={() => setSelectedTab(category.id)}
                    >
                      <span>{`${category.label} (${category.cards.length})`}</span>
                      {category.affordableCount > 0 && (
                        <span className="parley-tray__tab-ready" aria-label={`${category.affordableCount} ready`}>
                          {category.affordableCount}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            )}

            {visibleCards.length > 0 ? (
              <ul
                key={activeTabId ?? "all"}
                className="parley-tray__row wt-tab-fade"
                data-testid="parley-offer-row"
              >
                {visibleCards.map((card) => (
                  <li
                    key={card.key}
                    className={[
                      "parley-tray__slot",
                      card.canAcquire && "parley-tray__slot--affordable",
                      card.isMonasteryAction && "parley-tray__slot--monastery",
                    ]
                      .filter(Boolean)
                      .join(" ")}
                    data-testid={`parley-offer-${card.id}`}
                    data-affordable={card.canAcquire ? "true" : "false"}
                  >
                    <Piece
                      kind={card.kind === "unit" ? PIECE_UNIT : PIECE_CARD}
                      artId={card.id}
                      name={card.name}
                      height={pieceHeight}
                      preferCanvasBlit
                      caption={card.caption}
                      detail={card.detail}
                      hasGoldCaption={card.canAcquire}
                      ariaLabel={card.canAcquire ? `${card.name}, ${card.caption}` : undefined}
                      onPick={card.canAcquire ? () => handleOfferPick(card) : undefined}
                    />
                  </li>
                ))}
              </ul>
            ) : (
              model.emptyOfferNote && (
                <p className="parley-tray__empty" data-testid="parley-empty-offers">
                  {model.emptyOfferNote}
                </p>
              )
            )}
          </div>
        )}
      </div>

      {activeRecruitSlotChoice && (
        <RecruitSlotDialog
          selection={activeRecruitSlotChoice}
          onPick={(option, selectionEpoch) => {
            setRecruitSlotSelection(null);
            onDispatch(option.action, selectionEpoch);
          }}
          onCancel={() => setRecruitSlotSelection(null)}
        />
      )}
    </>
  );
});
