import { useCallback, useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { extractBookOfWisdomOptions } from "../../rust/legalActionUtils";
import {
  PENDING_KIND_BOOK_OF_WISDOM,
  type LegalAction,
  type RustClientPlayer,
} from "../../rust/types";
import {
  IndexedCardChoiceView,
  buildIndexedCardChoiceModel,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

export function buildBookOfWisdomModel(
  player: RustClientPlayer | null,
  legalActions: LegalAction[]
): IndexedCardChoiceViewModel {
  return buildIndexedCardChoiceModel(
    player,
    PENDING_KIND_BOOK_OF_WISDOM,
    "Book of Wisdom",
    extractBookOfWisdomOptions(legalActions),
    legalActions
  );
}

export function BookOfWisdomDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  // #1326: useMyPlayer still returns legacy ClientPlayer until GameContext migrates
  const player = useMyPlayer() as unknown as RustClientPlayer | null;

  const model = useMemo(
    () => buildBookOfWisdomModel(player, legalActions),
    [player, legalActions]
  );

  useRegisterOverlay(model.isActive);

  const handleDispatch = useCallback(
    (action: LegalAction, actionEpoch: number) => {
      sendAction(action, actionEpoch);
    },
    [sendAction]
  );

  return (
    <IndexedCardChoiceView
      model={model}
      epoch={epoch}
      testIdPrefix="book-of-wisdom"
      accentColor="#284164"
      onDispatch={handleDispatch}
    />
  );
}
