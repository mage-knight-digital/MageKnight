/**
 * OfferView - the three offers, laid out on the table over the map.
 *
 * Q, W and E turn to units, spells and advanced actions. A card you can take
 * right now has a gold plate under it saying what it costs.
 */

import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { formatEntityName } from "@mage-knight/shared";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { useGame } from "../../hooks/useGame";
import { useViewport } from "../../hooks/useViewport";
import { isEditableHotkeyTarget, matchesHotkey } from "../../utils/hotkeys";
import { getPieceHeight, Piece, PIECE_CARD, PIECE_GAP, PIECE_UNIT } from "../PiecePicker";
import {
  buildOfferPaneCards,
  OFFER_PANE_ADVANCED_ACTIONS,
  OFFER_PANE_SPELLS,
  OFFER_PANE_UNITS,
  type OfferCardData,
  type OfferPane,
} from "./offerCards";
import "./OfferView.css";

export interface OfferViewProps {
  isVisible: boolean;
  onClose: () => void;
  /** Optional initial tab to show when opening. Defaults to "units". */
  initialTab?: OfferPane;
}

interface OfferDescription {
  readonly pane: OfferPane;
  readonly name: string;
  readonly hotkey: string;
  readonly code: string;
  readonly note: string;
}

const OFFERS: readonly OfferDescription[] = [
  {
    pane: OFFER_PANE_UNITS,
    name: "Units",
    hotkey: "q",
    code: "KeyQ",
    note: "Each card shows what it costs and where you can recruit it.",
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

function OfferTable({ onClose, initialTab = OFFER_PANE_UNITS }: Omit<OfferViewProps, "isVisible">) {
  const { state, legalActions, sendAction } = useGame();
  const viewport = useViewport();
  const [pane, setPane] = useState<OfferPane>(initialTab);
  useRegisterOverlay(true);

  // The keyboard goes to the open tab, and back to where it was when the offers are put away.
  const tabsRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    tabsRef.current?.querySelector<HTMLElement>("[aria-pressed=true]")?.focus({ preventScroll: true });
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
    };
  }, []);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (isEditableHotkeyTarget(event.target)) return;
      const offer = OFFERS.find(({ hotkey, code }) => matchesHotkey(event, [hotkey], [code]));
      if (offer) setPane(offer.pane);
      else if (matchesHotkey(event, ["escape"], ["Escape"])) onClose();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onClose]);

  const cards = useMemo(
    () => (state ? buildOfferPaneCards(pane, state, legalActions, sendAction) : []),
    [pane, state, legalActions, sendAction],
  );
  // Back to the table, where the new piece now lies.
  const takeCard = (card: OfferCardData) => {
    card.onAcquire?.();
    onClose();
  };
  const height = getPieceHeight(viewport, [{ kind: PIECE_CARD, count: cards.length, hasHeading: false }]);
  const current = OFFERS.find((offer) => offer.pane === pane);

  return (
    <div className="offer-view" role="dialog" aria-label="Offers">
      <button type="button" className="offer-view__away" onClick={onClose} aria-label="Back to the map" />
      <div ref={tabsRef} className="offer-view__tabs" role="group" aria-label="Offer">
        {OFFERS.map((offer) => (
          <button
            key={offer.pane}
            type="button"
            className="offer-view__tab"
            aria-pressed={offer.pane === pane}
            onClick={() => setPane(offer.pane)}
          >
            {offer.name}
          </button>
        ))}
      </div>
      <p className="offer-view__note">{cards.length > 0 ? current?.note : "Nothing left in this offer."}</p>
      {/* Keyed by pane so a fresh row is dealt when the offer changes. */}
      <ul className="offer-view__row piece-row" key={pane} style={{ gap: PIECE_GAP }}>
        {cards.map((card, index) => (
          <li key={`${card.id}-${index}`} style={{ "--deal-order": index } as CSSProperties}>
            <Piece
              kind={pane === OFFER_PANE_UNITS && !card.isAction ? PIECE_UNIT : PIECE_CARD}
              artId={card.id}
              name={formatEntityName(card.id)}
              height={height}
              caption={card.acquireLabel || undefined}
              hasGoldCaption={card.canAcquire}
              onPick={card.canAcquire ? () => takeCard(card) : undefined}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

export function OfferView({ isVisible, ...props }: OfferViewProps) {
  return isVisible ? <OfferTable {...props} /> : null;
}
