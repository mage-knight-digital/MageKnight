/**
 * MeditationDecision - Card selection and placement UI for Meditation/Trance spell
 *
 * Shown when player.pending.kind === "meditation".
 *
 * Phase 1 (select_cards): Each ResolveMeditation with place_on_top=null represents a selectable
 * discard card.
 * Phase 2 (place_cards): ResolveMeditation with place_on_top=true/false and selection_index
 * choosing deck placement (all selected cards together) and order.
 */

import { useCallback, useMemo } from "react";
import type { CardId } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { CardSelectionOverlay } from "./CardSelectionOverlay";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { findAction } from "../../rust/legalActionUtils";
import { actionData, type LegalAction } from "../../rust/types";

function formatCardName(cardId: string): string {
  return cardId
    .split("_")
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ");
}

function placementLabel(
  action: LegalAction,
  onTop: boolean,
  selectedCardIds: readonly CardId[]
): string {
  const idx = (actionData(action)?.["selection_index"] as number | undefined) ?? 0;
  if (selectedCardIds.length === 2 && selectedCardIds[0] !== selectedCardIds[1]) {
    const first = formatCardName(selectedCardIds[idx] ?? "");
    const second = formatCardName(selectedCardIds[1 - idx] ?? "");
    const dest = onTop ? "Top" : "Bottom";
    return `${dest}: ${first} then ${second}`;
  }
  return onTop ? "Top of Deck" : "Bottom of Deck";
}

export function MeditationDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();

  const isActive = player?.pending?.kind === "meditation";

  // Register overlay to block background interactions
  useRegisterOverlay(isActive);

  // Separate legal actions by phase
  const { selectActions, doneSelectingAction, placeTopActions, placeBottomActions } = useMemo(() => {
    const selectActions = legalActions.filter((a) => {
      if (typeof a === "string") return false;
      const d = actionData(a);
      return "ResolveMeditation" in a && d?.["place_on_top"] === null;
    });
    const doneSelectingAction = findAction(legalActions, "MeditationDoneSelecting");
    const placeTopActions = legalActions.filter((a) => {
      if (typeof a === "string") return false;
      const d = actionData(a);
      return "ResolveMeditation" in a && d?.["place_on_top"] === true;
    });
    const placeBottomActions = legalActions.filter((a) => {
      if (typeof a === "string") return false;
      const d = actionData(a);
      return "ResolveMeditation" in a && d?.["place_on_top"] === false;
    });
    return { selectActions, doneSelectingAction, placeTopActions, placeBottomActions };
  }, [legalActions]);

  // Phase detection: if we have place actions, we're in phase 2
  const isPlacePhase = placeTopActions.length > 0 || placeBottomActions.length > 0;
  const isSelectPhase = selectActions.length > 0 || !!doneSelectingAction;

  // Card IDs from pending info (discard pile in select phase, selected cards in place phase)
  const pendingCardIds = player?.pending?.cardIds;
  const cardIds = useMemo(() => pendingCardIds ?? [], [pendingCardIds]);

  const handleSelectCard = useCallback(
    (selectedCards: readonly CardId[]) => {
      const cardId = selectedCards[0];
      if (!cardId) return;
      const action = selectActions.find((a) => {
        const idx = actionData(a)?.["selection_index"] as number | undefined;
        return idx !== undefined && cardIds[idx] === cardId;
      });
      if (action) sendAction(action);
    },
    [sendAction, selectActions, cardIds]
  );

  if (!isActive) {
    return null;
  }

  // Phase 1: Select cards from discard (one at a time)
  if (isSelectPhase && !isPlacePhase) {
    // Build list of selectable card IDs based on legal action indices
    const selectableCardIds = selectActions
      .map((a) => {
        const idx = actionData(a)?.["selection_index"] as number;
        return cardIds[idx];
      })
      .filter((id): id is CardId => !!id);

    if (selectableCardIds.length > 0) {
      return (
        <CardSelectionOverlay
          cards={selectableCardIds}
          instruction="Meditation: Select a card from discard to place in deck"
          minSelect={1}
          maxSelect={1}
          onSelect={handleSelectCard}
        />
      );
    }

    if (doneSelectingAction) {
      return (
        <div className="overlay overlay--meditation-placement">
          <div className="overlay__content">
            <h3>Meditation selection complete</h3>
            <div className="overlay__buttons">
              <button
                className="btn btn--primary"
                onClick={() => sendAction(doneSelectingAction)}
              >
                Continue to Placement
              </button>
            </div>
          </div>
        </div>
      );
    }
  }

  // Phase 2: Choose top or bottom placement (all selected cards together) and order
  if (isPlacePhase) {
    return (
      <div className="overlay overlay--meditation-placement">
        <div className="overlay__content">
          <h3>Place cards on top or bottom of deck?</h3>
          <div className="overlay__buttons">
            {placeTopActions.map((action, i) => (
              <button
                key={`top-${i}`}
                className="btn btn--primary"
                onClick={() => sendAction(action)}
              >
                {placementLabel(action, true, cardIds)}
              </button>
            ))}
            {placeBottomActions.map((action, i) => (
              <button
                key={`bottom-${i}`}
                className="btn btn--secondary"
                onClick={() => sendAction(action)}
              >
                {placementLabel(action, false, cardIds)}
              </button>
            ))}
          </div>
        </div>
      </div>
    );
  }

  return null;
}
