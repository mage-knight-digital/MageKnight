/**
 * OfferView - the three offers, laid out on the table over the map.
 *
 * Q, W and E turn to units, spells and advanced actions. A card you can take
 * right now has a gold plate under it saying what it costs.
 *
 * When `isRewardMode` is true, OfferView is auto-opened above the corner plates
 * for a mandatory free Unit reward (direct recruit, command-limit disband +
 * replace, or forfeit-only). It is non-dismissible via Escape, backdrop click,
 * or hand hotkeys until a reward unit is chosen or forfeited, while Q/W/E tabs
 * remain inspectable with the reward banner and forfeit button always visible.
 */

import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { formatEntityName } from "@mage-knight/shared";
import { assetUrl } from "../../assets/assetPaths";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useHeldKeyboard } from "../../hooks/useHeldKeyboard";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { useViewport } from "../../hooks/useViewport";
import { playSound } from "../../utils/audioManager";
import { isEditableHotkeyTarget, isUnhandledEscapeKey, matchesHotkey } from "../../utils/hotkeys";
import { observeElementsResize } from "../../utils/observeResize";
import { loadWarmedSheetSource } from "../../utils/pixiTextureLoader";
import { getInsetSpriteSourceRect, type SpriteData } from "../../utils/cardAtlas";
import { requestCroppedSprite } from "../../utils/warmedSpriteCanvas";
import { shouldSkipSpeculativeAssetWarming } from "../../utils/webglCapabilities";
import type { ClientGameState } from "../../rust/types";
import {
  getPieceAspect,
  getPieceHeight,
  Piece,
  PIECE_CARD,
  PIECE_GAP,
  PIECE_UNIT,
  type PieceKind,
} from "../PiecePicker";
import { getPieceSpriteData } from "../PiecePicker/pieceFace";
import { ChoicePlates } from "../ChoicePlates";
import { TableGlyph, TABLE_GLYPH_MANA } from "../TableGlyph";
import { TableQuestion } from "../TableQuestion";
import {
  RecruitSlotDialog,
  type RecruitSlotSelection,
} from "./RecruitSlotDialog";
import {
  buildOfferPaneCards,
  buildUnitRewardViewModel,
  computeRecruitCalloutPosition,
  getUnitDisplayName,
  OFFER_PANE_ADVANCED_ACTIONS,
  OFFER_PANE_SPELLS,
  OFFER_PANE_UNITS,
  type OfferAcquireOption,
  type OfferCardData,
  type OfferPane,
  type RecruitCalloutAnchor,
} from "./offerViewModel";
import "./OfferView.css";

/**
 * Softly pre-warm sprite sheets (and optional pre-cropped thumbnails) for one offer
 * tab on hover/focus so opening OfferView or switching tabs blits immediately from
 * the tiny cropped ImageBitmap cache with zero main-thread Skia decode stall.
 */
export function warmOfferPaneSheets(
  pane: OfferPane,
  offers: ClientGameState["offers"] | null | undefined,
  displayHeight?: number,
): void {
  if (!offers) return;
  const spritesBySrc = new Map<string, SpriteData[]>();
  const collect = (kind: PieceKind, id: string) => {
    const sprite = getPieceSpriteData(kind, id);
    if (!sprite?.src) return;
    const list = spritesBySrc.get(sprite.src);
    if (list) list.push(sprite);
    else spritesBySrc.set(sprite.src, [sprite]);
  };
  if (pane === OFFER_PANE_UNITS) {
    for (const id of offers.units) collect(PIECE_UNIT, id);
    for (const id of offers.monasteryAdvancedActions) collect(PIECE_CARD, id);
  } else if (pane === OFFER_PANE_SPELLS) {
    for (const id of offers.spells) collect(PIECE_CARD, id);
  } else {
    for (const id of offers.advancedActions) collect(PIECE_CARD, id);
  }
  for (const [src, sprites] of spritesBySrc) {
    void loadWarmedSheetSource(src).then((source) => {
      if (!source || !displayHeight || displayHeight <= 0) return;
      for (const sprite of sprites) {
        const inset = getInsetSpriteSourceRect(sprite);
        const displayWidth = displayHeight * inset.aspectRatio;
        void requestCroppedSprite(
          source,
          inset.sx,
          inset.sy,
          inset.sw,
          inset.sh,
          displayWidth,
          displayHeight,
        );
      }
    });
  }
}

const OFFER_TOP_SAFE_MIN = 12;
const OFFER_EDGE_CLEARANCE = 10;
const OFFER_HEADER_FALLBACK_HEIGHT = 96;
export const OFFER_HOVER_AUDIO_THROTTLE_MS = 55;

let lastOfferHoverAudioAt = -Infinity;

/** Reset OfferView hover audio throttle clock (for deterministic unit tests). */
export function resetOfferHoverAudioThrottleForTests(): void {
  lastOfferHoverAudioAt = -Infinity;
}

function playThrottledOfferHoverSound(): void {
  const now = performance.now();
  if (now - lastOfferHoverAudioAt < OFFER_HOVER_AUDIO_THROTTLE_MS) return;
  lastOfferHoverAudioAt = now;
  playSound("cardHover");
}

export interface OfferViewProps {
  isVisible: boolean;
  onClose: () => void;
  /** Optional initial tab to show when opening. Defaults to "units". */
  initialTab?: OfferPane;
  /** Mandatory unit-reward mode: non-dismissible until selected or forfeited. */
  isRewardMode?: boolean;
}

const OFFER_EXIT_MS = 220;

interface OfferDescription {
  readonly pane: OfferPane;
  readonly name: string;
  readonly hotkey: string;
  readonly code: string;
  readonly note: string;
}

interface DisbandSelection {
  readonly unitInstanceId: string;
  readonly playerId: string;
  readonly epoch: number;
}

interface InspectedRecruitSlot {
  readonly key: string;
  readonly anchor: RecruitCalloutAnchor;
}

const OFFERS: readonly OfferDescription[] = [
  {
    pane: OFFER_PANE_UNITS,
    name: "Units",
    hotkey: "q",
    code: "KeyQ",
    note: "Hover a unit to see where you can recruit it.",
  },
  {
    pane: OFFER_PANE_SPELLS,
    name: "Spells",
    hotkey: "w",
    code: "KeyW",
    note: "Mage towers and the Blue city sell them for 7 Influence and one mana of the same color.",
  },
  {
    pane: OFFER_PANE_ADVANCED_ACTIONS,
    name: "Advanced actions",
    hotkey: "e",
    code: "KeyE",
    note: "You take one each time you gain a Skill. The Green city sells them for 6 Influence.",
  },
];

function OfferTable({
  onClose,
  initialTab = OFFER_PANE_UNITS,
  isRewardMode = false,
  isExiting = false,
  openSeq = 0,
}: Omit<OfferViewProps, "isVisible"> & {
  readonly isExiting?: boolean;
  readonly openSeq?: number;
}) {
  const { state, legalActions, sendAction, epoch } = useGame();
  const player = useMyPlayer();
  const viewport = useViewport();
  const hud = useTopHudGap(!isRewardMode);
  const headerRef = useRef<HTMLDivElement | null>(null);
  const tabRefs = useRef<Partial<Record<OfferPane, HTMLButtonElement | null>>>({});
  const [headerMetrics, setHeaderMetrics] = useState({
    height: OFFER_HEADER_FALLBACK_HEIGHT,
    bottom: OFFER_TOP_SAFE_MIN + OFFER_HEADER_FALLBACK_HEIGHT,
  });
  const [pane, setPane] = useState<OfferPane>(isRewardMode ? OFFER_PANE_UNITS : initialTab);
  const [selection, setSelection] = useState<DisbandSelection | null>(null);
  const [inspectedSlot, setInspectedSlot] = useState<InspectedRecruitSlot | null>(null);
  const [recruitSlotSelection, setRecruitSlotSelection] =
    useState<RecruitSlotSelection | null>(null);
  const [aaOptionSelection, setAaOptionSelection] = useState<{
    readonly cardId: string;
    readonly options: readonly OfferAcquireOption[];
    readonly epoch: number;
  } | null>(null);
  const [prevRewardEpoch, setPrevRewardEpoch] = useState<number | null>(
    isRewardMode ? epoch : null,
  );
  const [prevOpenSeq, setPrevOpenSeq] = useState(openSeq);
  if (prevOpenSeq !== openSeq) {
    setPrevOpenSeq(openSeq);
    setPane(isRewardMode ? OFFER_PANE_UNITS : initialTab);
    setSelection(null);
    setInspectedSlot(null);
    setRecruitSlotSelection(null);
    setAaOptionSelection(null);
  }
  useRegisterOverlay(!isExiting);
  const heldKeyboard = useHeldKeyboard(".offer-view__tab[aria-pressed=true]", !isExiting);

  const activeRecruitSlotChoice =
    !isExiting && !isRewardMode && recruitSlotSelection?.epoch === epoch
      ? recruitSlotSelection
      : null;
  const activeAaOptionChoice =
    !isExiting && !isRewardMode && aaOptionSelection?.epoch === epoch
      ? aaOptionSelection
      : null;

  // Warm the active offer tab immediately, then defer sibling tabs by one frame on
  // hardware GPUs so opening OfferView paints immediately without contending multi-MB
  // sheet decodes on frame 0. Skip speculative sibling sheet decodes on software WebGL
  // / Save-Data (tabs still warm on hover/focus or click).
  const offerHeightRef = useRef<number | undefined>(undefined);
  useEffect(() => {
    const offers = state?.offers;
    if (!offers) return;
    warmOfferPaneSheets(pane, offers, offerHeightRef.current);
    if (shouldSkipSpeculativeAssetWarming()) return;
    const otherPanes = (
      [OFFER_PANE_UNITS, OFFER_PANE_SPELLS, OFFER_PANE_ADVANCED_ACTIONS] as const
    ).filter((p) => p !== pane);
    let cancelled = false;
    const warmSiblings = () => {
      if (cancelled) return;
      for (const other of otherPanes) {
        warmOfferPaneSheets(other, offers, offerHeightRef.current);
      }
    };
    const rafId =
      typeof window !== "undefined" && typeof window.requestAnimationFrame === "function"
        ? window.requestAnimationFrame(warmSiblings)
        : null;
    if (rafId === null) {
      warmSiblings();
    }
    return () => {
      cancelled = true;
      if (rafId !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(rafId);
      }
    };
  }, [state?.offers, pane]);

  // Always land on Units when entering reward mode or advancing to a new reward epoch,
  // while preserving Q/W/E inspection within the same reward and across reconnects.
  const currentRewardEpoch = isRewardMode ? epoch : null;
  if (prevRewardEpoch !== currentRewardEpoch) {
    setPrevRewardEpoch(currentRewardEpoch);
    if (isRewardMode) setPane(OFFER_PANE_UNITS);
  }

  useEffect(() => {
    if (isExiting) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (isEditableHotkeyTarget(event.target)) return;
      if (activeRecruitSlotChoice || activeAaOptionChoice) {
        if (isUnhandledEscapeKey(event)) {
          event.preventDefault();
          event.stopPropagation();
          setRecruitSlotSelection(null);
          setAaOptionSelection(null);
        }
        return;
      }
      const offer = OFFERS.find(({ hotkey, code }) => matchesHotkey(event, [hotkey], [code]));
      if (offer) {
        playSound("uiClick");
        setPane(offer.pane);
        tabRefs.current[offer.pane]?.focus();
      } else if (!isRewardMode && isUnhandledEscapeKey(event)) {
        event.preventDefault();
        event.stopPropagation();
        playSound("uiClick");
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isExiting, onClose, isRewardMode, activeRecruitSlotChoice, activeAaOptionChoice]);

  useEffect(() => {
    if (isRewardMode) return;
    const el = headerRef.current;
    if (!el) return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      const h = Math.ceil(rect.height);
      const b = Math.ceil(rect.bottom);
      if (h > 0) {
        setHeaderMetrics((prev) => (prev.height === h && prev.bottom === b ? prev : { height: h, bottom: b }));
      }
    };
    update();
    return observeElementsResize([el], update);
  }, [isRewardMode, pane, viewport.width, viewport.height, hud.gap.width]);

  const rawSelectedDisbandUnitId =
    isRewardMode &&
    player &&
    selection &&
    selection.epoch === epoch &&
    selection.playerId === player.id
      ? selection.unitInstanceId
      : null;

  const rewardModel = useMemo(
    () =>
      isRewardMode
        ? buildUnitRewardViewModel(player, legalActions, rawSelectedDisbandUnitId)
        : null,
    [isRewardMode, player, legalActions, rawSelectedDisbandUnitId],
  );

  const effectiveDisbandUnitId = rewardModel?.effectiveDisbandUnitId ?? null;

  const cards = useMemo(
    () =>
      state
        ? buildOfferPaneCards(pane, state, legalActions, sendAction, effectiveDisbandUnitId)
        : [],
    [pane, state, legalActions, sendAction, effectiveDisbandUnitId],
  );

  // Back to the table once a normal offer card is bought; during reward mode the
  // server state update closes the overlay (or advances to the next reward).
  const takeCard = (card: OfferCardData) => {
    if (!isRewardMode && card.recruitSlotOptions && card.recruitSlotOptions.length > 1) {
      playSound("uiClick");
      setRecruitSlotSelection({
        unitId: card.id,
        options: card.recruitSlotOptions,
        epoch,
      });
      return;
    }
    if (!isRewardMode && card.acquireOptions && card.acquireOptions.length > 1) {
      playSound("uiClick");
      setAaOptionSelection({
        cardId: card.id,
        options: card.acquireOptions,
        epoch,
      });
      return;
    }
    if (isRewardMode) setSelection(null);
    if (card.onAcquire) {
      playSound("offerAcquire");
      card.onAcquire();
    }
    if (!isRewardMode) onClose();
  };

  const handleForfeit = () => {
    const forfeitAction = rewardModel?.forfeitAction;
    if (!forfeitAction) return;
    setSelection(null);
    sendAction(forfeitAction);
  };

  const showDisbandRow =
    isRewardMode &&
    pane === OFFER_PANE_UNITS &&
    rewardModel !== null &&
    rewardModel.disbandUnits.length > 0;

  // Non-reward offers sit under corner plates (z-index 155 vs 160), so constrain
  // the header into the top gap and size the card row against actual bottomPlatesTop - headerBottom - 24.
  const bottomSafeY = isRewardMode
    ? viewport.height
    : Math.max(OFFER_TOP_SAFE_MIN + OFFER_HEADER_FALLBACK_HEIGHT + 90, hud.bottomPlatesTop - OFFER_EDGE_CLEARANCE);
  const topCornerBottom = isRewardMode
    ? 0
    : Math.max(hud.plateBottom, hud.sourceBottom);
  const headerBottom = Math.max(OFFER_TOP_SAFE_MIN + headerMetrics.height, headerMetrics.bottom);
  const rowTopSafe = headerBottom + 4;
  const headerTopGap = isRewardMode ? 0 : Math.max(0, topCornerBottom + OFFER_EDGE_CLEARANCE - rowTopSafe);
  const availableSpreadHeight = isRewardMode
    ? undefined
    : Math.max(120, hud.bottomPlatesTop - (headerBottom + headerTopGap) - 24);
  const hasCardCaptions = cards.some(
    (card) => Boolean(card.acquireLabel || card.indecisiveColor || card.detail || card.isAction),
  );

  const rowCardCount = Math.max(
    cards.length,
    showDisbandRow && rewardModel ? rewardModel.disbandUnits.length : 0,
  );
  const slotPaddingBudget = rowCardCount * 26;
  const maxSpreadWidth = Math.max(240, viewport.width * 0.92 - slotPaddingBudget);

  const height = getPieceHeight(
    viewport,
    [
      ...(showDisbandRow && rewardModel
        ? [{ kind: PIECE_UNIT, count: rewardModel.disbandUnits.length, hasHeading: true }]
        : []),
      ...(cards.length > 0
        ? [{ kind: PIECE_CARD, count: cards.length, hasHeading: showDisbandRow }]
        : []),
    ],
    {
      maxSpreadWidth,
      ...(availableSpreadHeight !== undefined ? { maxSpreadHeight: availableSpreadHeight } : {}),
      captionHeight: hasCardCaptions ? 44 : 16,
    },
  );
  const cardWidth = Math.ceil(height * getPieceAspect(PIECE_CARD));
  const rowStyle = {
    gap: PIECE_GAP,
    "--offer-card-width": `${cardWidth}px`,
  } as CSSProperties;
  useLayoutEffect(() => {
    offerHeightRef.current = height;
  }, [height]);

  const monasteryAaCount = state?.offers.monasteryAdvancedActions.length ?? 0;
  const tabCounts: Record<OfferPane, number> = {
    [OFFER_PANE_UNITS]: state?.offers.units.length ?? 0,
    [OFFER_PANE_SPELLS]: state?.offers.spells.length ?? 0,
    [OFFER_PANE_ADVANCED_ACTIONS]: state?.offers.advancedActions.length ?? 0,
  };
  const current = OFFERS.find((offer) => offer.pane === pane);
  const noteText =
    cards.length === 0
      ? "Nothing left in this offer."
      : isRewardMode && pane === OFFER_PANE_UNITS
        ? null
        : pane === OFFER_PANE_UNITS && monasteryAaCount > 0
          ? `${current?.note ?? ""} Includes ${monasteryAaCount} Monastery ${monasteryAaCount === 1 ? "Advanced Action" : "Advanced Actions"} (6 Influence at a Monastery).`
          : current?.note ?? null;

  const showForfeit = isRewardMode && rewardModel?.forfeitAction !== undefined;
  const dialogLabel = isRewardMode && rewardModel ? rewardModel.banner.title : "Offers";

  const overlayStyle: CSSProperties | undefined = isRewardMode
    ? undefined
    : {
        paddingTop: `${OFFER_TOP_SAFE_MIN}px`,
        paddingBottom: `${Math.max(16, viewport.height - bottomSafeY)}px`,
      };
  const headerStyle: CSSProperties | undefined = isRewardMode
    ? undefined
    : {
        width: `${hud.gap.width}px`,
        marginLeft: `${hud.gap.left}px`,
        alignSelf: "flex-start",
        marginBottom: `${headerTopGap}px`,
      };

  let activeInspected: {
    readonly key: string;
    readonly card: OfferCardData;
    readonly sites: NonNullable<OfferCardData["recruitSiteDetails"]>;
    readonly placement: ReturnType<typeof computeRecruitCalloutPosition>;
  } | null = null;
  if (!isExiting && inspectedSlot && !activeRecruitSlotChoice && pane === OFFER_PANE_UNITS) {
    for (let index = 0; index < cards.length; index += 1) {
      const card = cards[index]!;
      const key = `${card.id}-${index}`;
      if (key === inspectedSlot.key && card.recruitSiteDetails && card.recruitSiteDetails.length > 0) {
        activeInspected = {
          key,
          card,
          sites: card.recruitSiteDetails,
          placement: computeRecruitCalloutPosition(
            inspectedSlot.anchor,
            viewport,
            card.recruitSiteDetails.length,
          ),
        };
        break;
      }
    }
  }

  const inspectUnitSlot = (key: string, element: HTMLElement) => {
    const rect = element.getBoundingClientRect();
    setInspectedSlot({
      key,
      anchor: {
        left: rect.left,
        right: rect.right,
        top: rect.top,
        bottom: rect.bottom,
        width: rect.width,
        height: rect.height,
      },
    });
  };

  const clearInspectedSlot = (key: string) => {
    setInspectedSlot((prev) => (prev?.key === key ? null : prev));
  };

  return (
    <>
      <div
        {...heldKeyboard}
        className={[
          "offer-view",
          isRewardMode && "offer-view--reward",
          isExiting ? "wt-exit-fade" : "wt-scrim-in",
        ]
          .filter(Boolean)
          .join(" ")}
        style={{
          ...overlayStyle,
          ...(isExiting ? { pointerEvents: "none" } : undefined),
        }}
        role="dialog"
        aria-label={dialogLabel}
        aria-modal={isRewardMode || undefined}
        aria-hidden={isExiting || undefined}
        data-exiting={isExiting ? "true" : undefined}
      >
      <button
        type="button"
        className="offer-view__away"
        onClick={
          isRewardMode
            ? (event) => {
                event.stopPropagation();
              }
            : onClose
        }
        aria-label={isRewardMode ? undefined : "Back to the map"}
        aria-hidden={isRewardMode || undefined}
        tabIndex={isRewardMode ? -1 : undefined}
        disabled={isRewardMode}
      />
      {isRewardMode && rewardModel && (
        <header className="offer-view__reward-banner">
          <h2 className="offer-view__reward-title">{rewardModel.banner.title}</h2>
          <p className="offer-view__reward-subtitle">{rewardModel.banner.subtitle}</p>
        </header>
      )}
      <div className="offer-view__header" ref={headerRef} style={headerStyle}>
        <div className="offer-view__header-row">
          <div className="offer-view__tabs" role="group" aria-label="Offer">
            {OFFERS.map((offer) => (
              <button
                key={offer.pane}
                ref={(el) => {
                  tabRefs.current[offer.pane] = el;
                }}
                type="button"
                className="offer-view__tab"
                data-offer-pane={offer.pane}
                aria-pressed={offer.pane === pane}
                onClick={() => {
                  playSound("uiClick");
                  setPane(offer.pane);
                }}
                onMouseEnter={() => warmOfferPaneSheets(offer.pane, state?.offers, height)}
                onFocus={() => warmOfferPaneSheets(offer.pane, state?.offers, height)}
              >
                <span>{offer.name}</span>
                <span
                  className="offer-view__tab-count"
                  data-testid={`offer-tab-count-${offer.pane}`}
                >
                  {tabCounts[offer.pane]}
                </span>
                {offer.pane === OFFER_PANE_UNITS && monasteryAaCount > 0 && (
                  <span className="offer-view__tab-badge" data-testid="offer-monastery-cue">
                    {`+${monasteryAaCount} Monastery`}
                  </span>
                )}
              </button>
            ))}
          </div>
          {!isRewardMode && (
            <button
              type="button"
              className="offer-view__close"
              data-testid="offer-view-close"
              aria-label="Close offers"
              title="Close offers (Esc)"
              onClick={() => {
                playSound("uiClick");
                onClose();
              }}
            >
              <span>Close</span>
              <kbd className="offer-view__close-key">Esc</kbd>
            </button>
          )}
        </div>
        {noteText && <p className="offer-view__note">{noteText}</p>}
      </div>
      {showDisbandRow && rewardModel && player && (
        <section className="offer-view__disband" aria-label="Your Units">
          <h3 className="offer-view__heading">
            {rewardModel.hasNoEligibleDisband
              ? "Your Units — None Eligible to Disband"
              : "Your Units — Choose 1 to Disband"}
          </h3>
          <ul className="offer-view__row piece-row" style={rowStyle}>
            {rewardModel.disbandUnits.map((unit, index) => {
              const name = getUnitDisplayName(unit.unitId);
              return (
                <li
                  key={unit.instanceId}
                  className={[
                    "offer-view__slot",
                    unit.isSelected && "offer-view__slot--disband-selected",
                  ]
                    .filter(Boolean)
                    .join(" ")}
                  style={{ "--deal-order": index } as CSSProperties}
                >
                  <Piece
                    kind={PIECE_UNIT}
                    artId={unit.unitId}
                    name={name}
                    height={height}
                    preferCanvasBlit
                    caption={
                      unit.isDisbandable
                        ? unit.isSelected
                          ? `${name} (Disband)`
                          : name
                        : unit.statusLabel
                    }
                    detail={unit.isDisbandable ? undefined : name}
                    hasGoldCaption={unit.isSelected}
                    isPicked={unit.isSelected}
                    testId={`disband-unit-${unit.instanceId}`}
                    onPick={
                      unit.isDisbandable
                        ? () =>
                            setSelection(
                              unit.isSelected
                                ? null
                                : {
                                    unitInstanceId: unit.instanceId,
                                    playerId: player.id,
                                    epoch,
                                  },
                            )
                        : undefined
                    }
                  />
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {showDisbandRow && cards.length > 0 && (
        <h3 className="offer-view__heading offer-view__heading--offer">Unit Offer</h3>
      )}
      {/* Keyed by pane so a fresh row is dealt when the offer changes (opacity-only, zero Y overshoot). */}
      <ul className="offer-view__row piece-row wt-tab-fade" key={pane} style={rowStyle}>
        {cards.map((card, index) => {
          const slotKey = `${card.id}-${index}`;
          const hasRecruitCallout =
            pane === OFFER_PANE_UNITS &&
            !card.isAction &&
            Boolean(card.recruitSiteDetails && card.recruitSiteDetails.length > 0);
          const isInspected = activeInspected?.key === slotKey;
          const isHoverResponsive = hasRecruitCallout || card.canAcquire;
          return (
            <li
              key={slotKey}
              className={[
                "offer-view__slot",
                card.canAcquire && "offer-view__slot--acquirable",
                card.isAction && "offer-view__slot--monastery",
                hasRecruitCallout && "offer-view__slot--inspectable",
                isInspected && "offer-view__slot--inspected",
              ]
                .filter(Boolean)
                .join(" ")}
              style={{ "--deal-order": index } as CSSProperties}
              tabIndex={hasRecruitCallout && !card.canAcquire ? 0 : undefined}
              aria-describedby={isInspected ? "offer-unit-recruit-callout" : undefined}
              onMouseEnter={
                isHoverResponsive
                  ? (event) => {
                      playThrottledOfferHoverSound();
                      if (hasRecruitCallout) {
                        inspectUnitSlot(slotKey, event.currentTarget);
                      }
                    }
                  : undefined
              }
              onMouseLeave={hasRecruitCallout ? () => clearInspectedSlot(slotKey) : undefined}
              onFocus={
                hasRecruitCallout ? (event) => inspectUnitSlot(slotKey, event.currentTarget) : undefined
              }
              onBlur={
                hasRecruitCallout
                  ? (event) => {
                      if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
                        clearInspectedSlot(slotKey);
                      }
                    }
                  : undefined
              }
            >
              <Piece
                kind={pane === OFFER_PANE_UNITS && !card.isAction ? PIECE_UNIT : PIECE_CARD}
                artId={card.id}
                name={formatEntityName(card.id)}
                height={height}
                preferCanvasBlit
                caption={
                  card.indecisiveColor
                    ? card.acquireLabel
                      ? `${card.acquireLabel} · ${state?.volkareQuest ? "Fearful" : "Indecisive"} (${formatEntityName(card.indecisiveColor)})`
                      : `${state?.volkareQuest ? "Fearful" : "Indecisive"} (${formatEntityName(card.indecisiveColor)})`
                    : card.acquireLabel || undefined
                }
                detail={
                  card.detail ??
                  (card.isAction
                    ? card.canAcquire
                      ? "Monastery offer"
                      : "6 Influence · Monastery"
                    : undefined)
                }
                hasGoldCaption={card.canAcquire}
                isPicked={
                  isRewardMode && pane === OFFER_PANE_UNITS && !card.isAction && !card.canAcquire
                    ? false
                    : undefined
                }
                onPick={card.canAcquire ? () => takeCard(card) : undefined}
              />
            </li>
          );
        })}
      </ul>
      {showForfeit && (
        <div className="offer-view__footer">
          <button
            type="button"
            className="offer-view__forfeit"
            onClick={handleForfeit}
            data-testid="forfeit-unit-reward-btn"
          >
            Forfeit Unit Reward
          </button>
        </div>
      )}
      </div>
      {activeInspected &&
        createPortal(
          <div
            id="offer-unit-recruit-callout"
            role="tooltip"
            data-testid="offer-unit-recruit-callout"
            data-placement={activeInspected.placement.placement}
            className={`offer-view__recruit-callout offer-view__recruit-callout--${activeInspected.placement.placement}`}
            style={
              {
                left: `${activeInspected.placement.left}px`,
                top: `${activeInspected.placement.top}px`,
                maxWidth: `${activeInspected.placement.maxWidth}px`,
                "--callout-caret-offset": `${activeInspected.placement.caretOffsetX}px`,
              } as CSSProperties
            }
          >
            <span className="offer-view__callout-caret" aria-hidden="true" />
            <div className="offer-view__callout-header">
              <span className="offer-view__callout-title">Recruit at</span>
              {activeInspected.card.canAcquire && !isRewardMode && (
                <span className="offer-view__callout-status">Available here</span>
              )}
            </div>
            <ul className="offer-view__callout-sites" data-testid="offer-unit-sites">
              {activeInspected.sites.map(({ site, label, artPath }) => (
                <li key={site} className="offer-view__callout-site">
                  {artPath ? (
                    <img
                      src={assetUrl(artPath)}
                      alt=""
                      aria-hidden="true"
                      className="offer-view__callout-icon"
                    />
                  ) : (
                    <span className="offer-view__callout-glade" aria-hidden="true">
                      <TableGlyph name={TABLE_GLYPH_MANA} />
                    </span>
                  )}
                  <span className="offer-view__callout-label">{label}</span>
                </li>
              ))}
            </ul>
          </div>,
          document.body,
        )}
      {activeRecruitSlotChoice && (
        <RecruitSlotDialog
          selection={activeRecruitSlotChoice}
          handleEscape={false}
          onPick={(option, selectionEpoch) => {
            setRecruitSlotSelection(null);
            playSound("offerAcquire");
            sendAction(option.action, selectionEpoch);
            onClose();
          }}
          onCancel={() => setRecruitSlotSelection(null)}
        />
      )}
      {activeAaOptionChoice && (
        <TableQuestion testId="aa-acquire-option-dialog">
          <ChoicePlates
            question={`Acquire ${formatEntityName(activeAaOptionChoice.cardId)}`}
            note="Choose how to gain this Advanced Action."
            plates={activeAaOptionChoice.options.map((opt) => ({
              id: opt.id,
              text: opt.label,
              testId: `aa-acquire-option-${opt.id}`,
            }))}
            onSelect={(id) => {
              const picked = activeAaOptionChoice.options.find((opt) => opt.id === id);
              const selectionEpoch = activeAaOptionChoice.epoch;
              setAaOptionSelection(null);
              if (picked) {
                playSound("offerAcquire");
                sendAction(picked.action, selectionEpoch);
                onClose();
              }
            }}
            onCancel={() => setAaOptionSelection(null)}
          />
        </TableQuestion>
      )}
    </>
  );
}

export const OfferView = memo(function OfferView({ isVisible, ...props }: OfferViewProps) {
  const [phase, setPhase] = useState<"closed" | "open" | "exiting">(() =>
    isVisible ? "open" : "closed",
  );
  const [prevVisible, setPrevVisible] = useState(isVisible);
  const [openSeq, setOpenSeq] = useState(0);
  const [latchedRewardMode, setLatchedRewardMode] = useState<boolean>(() =>
    Boolean(props.isRewardMode),
  );
  if (prevVisible !== isVisible) {
    setPrevVisible(isVisible);
    if (isVisible) {
      setPhase("open");
      setOpenSeq((seq) => seq + 1);
      setLatchedRewardMode(Boolean(props.isRewardMode));
    } else if (phase === "open") {
      // Dismiss mandatory reward mode immediately so follow-up rewards (e.g. Unit -> Spell) are never covered.
      if (latchedRewardMode) {
        setPhase("closed");
        setLatchedRewardMode(false);
      } else {
        setPhase("exiting");
      }
    }
  } else if (isVisible && latchedRewardMode !== Boolean(props.isRewardMode)) {
    setLatchedRewardMode(Boolean(props.isRewardMode));
  }
  useEffect(() => {
    if (phase === "open") {
      playSound("drawerOpen");
    } else if (phase === "exiting") {
      playSound("drawerClose");
      const timer = window.setTimeout(() => setPhase("closed"), OFFER_EXIT_MS);
      return () => window.clearTimeout(timer);
    }
  }, [phase]);
  if (phase === "closed") return null;
  return (
    <OfferTable
      {...props}
      isRewardMode={latchedRewardMode}
      openSeq={openSeq}
      isExiting={phase === "exiting"}
    />
  );
});
