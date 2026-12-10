import { useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { extractTomeOfAllSpellsOptions } from "../../rust/legalActionUtils";
import {
  PENDING_KIND_TOME_OF_ALL_SPELLS,
  PENDING_PHASE_SELECT_CARD,
  PENDING_PHASE_SELECT_SPELL,
  type LegalAction,
  type RustClientPlayer,
} from "../../rust/types";
import {
  IndexedCardChoiceView,
  buildIndexedCardChoiceModel,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

const TOME_ALLOWED_PHASES = [
  PENDING_PHASE_SELECT_CARD,
  PENDING_PHASE_SELECT_SPELL,
] as const;

export function buildTomeOfAllSpellsModel(
  player: RustClientPlayer | null,
  legalActions: LegalAction[],
): IndexedCardChoiceViewModel {
  return buildIndexedCardChoiceModel(
    player,
    PENDING_KIND_TOME_OF_ALL_SPELLS,
    "Tome of All Spells",
    extractTomeOfAllSpellsOptions(legalActions),
    legalActions,
    {
      idSource: "card_strict",
      allowedPhases: TOME_ALLOWED_PHASES,
      requireExplicitLabel: true,
    },
  );
}

export function TomeOfAllSpellsDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  // #1326: useMyPlayer still returns legacy ClientPlayer until GameContext migrates
  const player = useMyPlayer() as unknown as RustClientPlayer | null;

  const model = useMemo(
    () => buildTomeOfAllSpellsModel(player, legalActions),
    [player, legalActions],
  );

  useRegisterOverlay(model.isActive);

  return (
    <IndexedCardChoiceView
      model={model}
      epoch={epoch}
      testIdPrefix="tome-of-all-spells"
      accentColor="#4a306d"
      onDispatch={sendAction}
    />
  );
}
