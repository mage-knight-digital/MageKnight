/**
 * DraftAtStartOverlay — Drafting at the Start (Deck Building, #493).
 *
 * Handles both pre-game pick-and-pass (`initial_aa_draft`) and end-of-Day-round
 * deck insertion (`drafted_aa_deck_insert`) using owner-only `pending.cardIds`.
 */

import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import {
  extractDraftedAaInsertOptions,
  extractInitialAaDraftOptions,
} from "../../rust/legalActionUtils";
import {
  PENDING_KIND_DRAFTED_AA_DECK_INSERT,
  PENDING_KIND_INITIAL_AA_DRAFT,
  type CardId,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { getCardSpriteStyle } from "../../utils/cardAtlas";
import { TableQuestion } from "../TableQuestion";
import "./DraftAtStartOverlay.css";

const DRAFT_CARD_HEIGHT = 168;
const SAVED_CARD_HEIGHT = 112;
const INITIAL_PICKS_TOTAL = 3;

export interface DraftAtStartPanelProps {
  readonly mode: typeof PENDING_KIND_INITIAL_AA_DRAFT | typeof PENDING_KIND_DRAFTED_AA_DECK_INSERT;
  readonly cardIds: readonly CardId[];
  readonly player: ClientPlayer;
  readonly legalActions: readonly LegalAction[];
  readonly onAction: (action: LegalAction) => void;
}

function DraftCardFace({ cardId, height }: { readonly cardId: CardId; readonly height: number }) {
  const spriteStyle = getCardSpriteStyle(cardId, height);
  const label = formatEntityName(cardId);
  if (!spriteStyle) {
    return <span className="draft-at-start__name">{label}</span>;
  }
  return (
    <div
      className="draft-at-start__face"
      role="img"
      aria-label={label}
      title={label}
      style={spriteStyle}
    />
  );
}

export function DraftAtStartPanel({
  mode,
  cardIds,
  player,
  legalActions,
  onAction,
}: DraftAtStartPanelProps) {
  const isInitial = mode === PENDING_KIND_INITIAL_AA_DRAFT;
  const options = isInitial
    ? extractInitialAaDraftOptions([...legalActions])
    : extractDraftedAaInsertOptions([...legalActions]);
  const optionByIndex = new Map(options.map((opt) => [opt.selectionIndex, opt.action]));

  const savedCards = player.draftedAaCards ?? [];
  const pickNumber = Math.min(player.draftedAaCount + 1, INITIAL_PICKS_TOTAL);

  return (
    <TableQuestion testId="draft-at-start-overlay" isSpread>
      <div className="draft-at-start">
        <div className="draft-at-start__header">
          <h2 className="draft-at-start__title">
            {isInitial
              ? "Drafting at the Start"
              : "Shuffle a Drafted Advanced Action Into Your Deck"}
          </h2>
          <span className="draft-at-start__meta">
            {isInitial
              ? `Pick ${pickNumber} of ${INITIAL_PICKS_TOTAL} · Remaining cards pass clockwise`
              : `${savedCards.length} drafted card${savedCards.length === 1 ? "" : "s"} remaining`}
          </span>
        </div>

        <div className="draft-at-start__cards">
          {cardIds.map((cardId, index) => {
            const action = optionByIndex.get(index);
            if (!action) return null;
            const label = formatEntityName(cardId);
            return (
              <button
                key={`${cardId}-${index}`}
                type="button"
                className="draft-at-start__card-btn"
                data-testid={`draft-card-option-${index}`}
                onClick={() => onAction(action)}
                aria-label={
                  isInitial ? `Draft ${label}` : `Shuffle ${label} into your deck`
                }
              >
                <DraftCardFace cardId={cardId} height={DRAFT_CARD_HEIGHT} />
                <span className="draft-at-start__name">{label}</span>
              </button>
            );
          })}
        </div>

        {isInitial && savedCards.length > 0 && (
          <div className="draft-at-start__saved">
            <span className="draft-at-start__saved-label">
              Your Secret Set-Aside Cards ({savedCards.length})
            </span>
            <div className="draft-at-start__saved-row">
              {savedCards.map((cardId, index) => (
                <DraftCardFace key={`saved-${cardId}-${index}`} cardId={cardId} height={SAVED_CARD_HEIGHT} />
              ))}
            </div>
          </div>
        )}
      </div>
    </TableQuestion>
  );
}

export function DraftAtStartOverlay() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();
  const pending = player?.pending;

  if (
    !player ||
    !pending ||
    (pending.kind !== PENDING_KIND_INITIAL_AA_DRAFT &&
      pending.kind !== PENDING_KIND_DRAFTED_AA_DECK_INSERT)
  ) {
    return null;
  }

  return (
    <DraftAtStartPanel
      mode={pending.kind}
      cardIds={pending.cardIds ?? []}
      player={player}
      legalActions={legalActions}
      onAction={sendAction}
    />
  );
}
