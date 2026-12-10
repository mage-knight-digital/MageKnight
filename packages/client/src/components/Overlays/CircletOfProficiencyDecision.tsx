import { useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { extractCircletOfProficiencyOptions } from "../../rust/legalActionUtils";
import {
  PENDING_KIND_CIRCLET_OF_PROFICIENCY,
  type LegalAction,
  type RustClientPlayer,
} from "../../rust/types";
import {
  IndexedCardChoiceView,
  buildIndexedCardChoiceModel,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

export function buildCircletOfProficiencyModel(
  player: RustClientPlayer | null,
  legalActions: LegalAction[],
): IndexedCardChoiceViewModel {
  return buildIndexedCardChoiceModel(
    player,
    PENDING_KIND_CIRCLET_OF_PROFICIENCY,
    "Circlet of Proficiency",
    extractCircletOfProficiencyOptions(legalActions),
    legalActions,
    {
      idSource: "skill_strict",
      requireExplicitLabel: true,
    },
  );
}

export function CircletOfProficiencyDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  // #1326: useMyPlayer still returns legacy ClientPlayer until GameContext migrates
  const player = useMyPlayer() as unknown as RustClientPlayer | null;

  const model = useMemo(
    () => buildCircletOfProficiencyModel(player, legalActions),
    [player, legalActions],
  );

  useRegisterOverlay(model.isActive);

  return (
    <IndexedCardChoiceView
      model={model}
      epoch={epoch}
      testIdPrefix="circlet-of-proficiency"
      accentColor="#6b4f1d"
      onDispatch={sendAction}
    />
  );
}
