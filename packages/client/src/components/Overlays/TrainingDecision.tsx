import { useCallback, useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { extractTrainingOptions } from "../../rust/legalActionUtils";
import {
  PENDING_KIND_TRAINING,
  type LegalAction,
  type RustClientPlayer,
} from "../../rust/types";
import {
  IndexedCardChoiceView,
  buildIndexedCardChoiceModel,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

export function buildTrainingModel(
  player: RustClientPlayer | null,
  legalActions: LegalAction[]
): IndexedCardChoiceViewModel {
  return buildIndexedCardChoiceModel(
    player,
    PENDING_KIND_TRAINING,
    "Training",
    extractTrainingOptions(legalActions),
    legalActions
  );
}

export function TrainingDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  // #1326: useMyPlayer still returns legacy ClientPlayer until GameContext migrates
  const player = useMyPlayer() as unknown as RustClientPlayer | null;

  const model = useMemo(
    () => buildTrainingModel(player, legalActions),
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
      testIdPrefix="training"
      accentColor="#2e5a4b"
      onDispatch={handleDispatch}
    />
  );
}
