import { useCallback, useMemo } from "react";
import type { ClientPlayer } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractTrainingOptions } from "../../rust/legalActionUtils";
import { PENDING_KIND_TRAINING, type LegalAction } from "../../rust/types";
import {
  IndexedCardChoiceView,
  buildIndexedCardChoiceModel,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

export function buildTrainingModel(
  player: ClientPlayer | null,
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
  const player = useMyPlayer();

  const model = useMemo(
    () => buildTrainingModel(player, legalActions),
    [player, legalActions]
  );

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
      onDispatch={handleDispatch}
    />
  );
}
