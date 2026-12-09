import { useMemo } from "react";
import type { ClientPlayer } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import {
  extractCircletOfProficiencyOptions,
  findAction,
} from "../../rust/legalActionUtils";
import {
  PENDING_KIND_CIRCLET_OF_PROFICIENCY,
  type LegalAction,
  type RustClientPendingInfo,
} from "../../rust/types";
import {
  IndexedCardChoiceView,
  type IndexedCardChoiceItem,
  type IndexedCardChoiceViewModel,
} from "./IndexedCardChoiceOverlay";

const DEFAULT_TITLE = "Circlet of Proficiency";

export function buildCircletOfProficiencyModel(
  player: ClientPlayer | null,
  legalActions: LegalAction[],
): IndexedCardChoiceViewModel {
  const pending = player?.pending as RustClientPendingInfo | null | undefined;
  const options = extractCircletOfProficiencyOptions(legalActions);
  if (
    !pending ||
    pending.kind !== PENDING_KIND_CIRCLET_OF_PROFICIENCY ||
    options.length === 0
  ) {
    return { isActive: false, title: DEFAULT_TITLE, items: [] };
  }

  const skillIds = pending.skillIds ?? [];
  const items: IndexedCardChoiceItem[] = [];
  for (const opt of options) {
    const skillId = skillIds[opt.selectionIndex];
    const label = pending.options[opt.selectionIndex];
    if (!skillId || !label) {
      return { isActive: false, title: DEFAULT_TITLE, items: [] };
    }
    items.push({
      selectionIndex: opt.selectionIndex,
      skillId,
      label,
      action: opt.action,
    });
  }

  return {
    isActive: true,
    title: pending.label || DEFAULT_TITLE,
    items,
    undoAction: findAction(legalActions, "Undo"),
  };
}

export function CircletOfProficiencyDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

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
