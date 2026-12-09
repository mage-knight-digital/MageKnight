import { useMemo } from "react";
import type { ClientPlayer } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import {
  extractTomeOfAllSpellsOptions,
  findAction,
} from "../../rust/legalActionUtils";
import {
  PENDING_KIND_TOME_OF_ALL_SPELLS,
  PENDING_PHASE_SELECT_CARD,
  PENDING_PHASE_SELECT_SPELL,
  type LegalAction,
  type RustClientPendingInfo,
} from "../../rust/types";
import {
  IndexedCardChoiceView,
  type IndexedCardChoiceItem,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

const DEFAULT_TITLE = "Tome of All Spells";

export function buildTomeOfAllSpellsModel(
  player: ClientPlayer | null,
  legalActions: LegalAction[],
): IndexedCardChoiceViewModel {
  const pending = player?.pending as RustClientPendingInfo | null | undefined;
  const options = extractTomeOfAllSpellsOptions(legalActions);
  if (
    !pending ||
    pending.kind !== PENDING_KIND_TOME_OF_ALL_SPELLS ||
    options.length === 0
  ) {
    return { isActive: false, title: DEFAULT_TITLE, items: [] };
  }

  const phase = pending.phase;
  if (
    phase !== PENDING_PHASE_SELECT_CARD &&
    phase !== PENDING_PHASE_SELECT_SPELL
  ) {
    return { isActive: false, title: DEFAULT_TITLE, items: [] };
  }

  const cardIds = pending.cardIds ?? [];
  const items: IndexedCardChoiceItem[] = [];
  for (const opt of options) {
    const cardId = cardIds[opt.selectionIndex];
    const label = pending.options[opt.selectionIndex];
    if (!cardId || !label) {
      return { isActive: false, title: DEFAULT_TITLE, items: [] };
    }
    items.push({
      selectionIndex: opt.selectionIndex,
      cardId,
      label,
      action: opt.action,
    });
  }

  return {
    isActive: true,
    title: pending.label || DEFAULT_TITLE,
    phase,
    items,
    undoAction: findAction(legalActions, "Undo"),
  };
}

export function TomeOfAllSpellsDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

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
