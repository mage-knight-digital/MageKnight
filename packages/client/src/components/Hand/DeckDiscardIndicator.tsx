import { assetUrl } from "../../assets/assetPaths";
import { UI_REVEAL_TIMING } from "../../contexts/GameIntroContext";
import { REVEAL_HIDDEN, REVEAL_REVEALING, useIntroReveal } from "../../hooks/useIntroReveal";
import "./DeckDiscardIndicator.css";

const CARD_BACK_URL = assetUrl("atlas/cards/card_back.jpg");

interface DeckDiscardIndicatorProps {
  deckCount: number;
  discardCount: number;
}

/** The player's deed deck and discard pile, with how many cards are in each. */
export function DeckDiscardIndicator({ deckCount, discardCount }: DeckDiscardIndicatorProps) {
  const revealState = useIntroReveal(UI_REVEAL_TIMING.deckDiscard);
  if (revealState === REVEAL_HIDDEN) return null;

  return (
    <div className={revealState === REVEAL_REVEALING ? "deed-piles deed-piles--arriving" : "deed-piles"}>
      <div className="deed-piles__pile" title={`${deckCount} cards in your deck`}>
        {deckCount > 0 ? (
          <img src={CARD_BACK_URL} alt="" className="deed-piles__card" />
        ) : (
          <span className="deed-piles__empty" />
        )}
        <span className="deed-piles__count">Deck {deckCount}</span>
      </div>
      <div className="deed-piles__pile" title={`${discardCount} cards in your discard pile`}>
        {discardCount > 0 ? (
          <img src={CARD_BACK_URL} alt="" className="deed-piles__card deed-piles__card--discard" />
        ) : (
          <span className="deed-piles__empty" />
        )}
        <span className="deed-piles__count">Used {discardCount}</span>
      </div>
    </div>
  );
}
