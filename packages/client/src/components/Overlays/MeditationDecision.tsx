/** Meditation and Trance discard selection and deck placement. */
import { useMemo } from "react";
import type { CardId } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { CardSelectionOverlay } from "./CardSelectionOverlay";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { actionData } from "../../rust/types";

function cardName(id: string): string {
  return id.split("_").map((word) => word.charAt(0).toUpperCase() + word.slice(1)).join(" ");
}

export function MeditationDecision() {
  const { sendAction, legalActions } = useGame();
  const player = useMyPlayer();
  const isActive = player?.pending?.kind === "meditation";
  useRegisterOverlay(isActive);

  const cards = player?.pending?.cardIds ?? [];
  const actions = useMemo(() => legalActions.filter((action) =>
    typeof action !== "string" && "ResolveMeditation" in action
  ), [legalActions]);
  const selectActions = actions.filter((action) => actionData(action)?.["place_on_top"] === null);
  const placeActions = actions.filter((action) => actionData(action)?.["place_on_top"] !== null);
  const selectableCards = selectActions.map((action) => cards[actionData(action)?.["selection_index"] as number])
    .filter((card): card is CardId => !!card);

  const handleSelect = (selected: readonly CardId[]) => {
    const action = selectActions.find((candidate) =>
      cards[actionData(candidate)?.["selection_index"] as number] === selected[0]
    );
    if (action) sendAction(action);
  };

  if (!isActive) return null;
  if (selectActions.length > 0) {
    return <CardSelectionOverlay cards={selectableCards} instruction="Trance: Select a card from your discard pile"
      minSelect={1} maxSelect={1} onSelect={handleSelect} />;
  }
  if (placeActions.length === 0) return null;

  return (
    <div className="overlay overlay--meditation-placement">
      <div className="overlay__content">
        <h3>Place cards together in your deck</h3>
        <p>Choose the destination and which card is closer to the top.</p>
        <div className="overlay__buttons">
          {placeActions.map((action) => {
            const data = actionData(action);
            const index = data?.["selection_index"] as number;
            const onTop = data?.["place_on_top"] === true;
            const first = cards[index];
            const second = cards.find((_, cardIndex) => cardIndex !== index);
            return (
              <button className={onTop ? "btn btn--primary" : "btn btn--secondary"}
                key={`${onTop}-${index}`} onClick={() => sendAction(action)}>
                {onTop ? "Top" : "Bottom"}: {first ? cardName(first) : "Card"}
                {second ? `, then ${cardName(second)}` : ""}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
