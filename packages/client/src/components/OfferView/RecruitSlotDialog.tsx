/**
 * Shared Bonds of Loyalty vs Normal Command slot recruitment picker.
 *
 * Reused by both `OfferView` and `SiteParleyTray` whenever a unit can be
 * recruited into either a normal Command slot or Norowas's Bonds of Loyalty slot.
 */

import { memo, useEffect } from "react";
import type { RecruitActionInfo } from "../../rust/legalActionUtils";
import { isEditableHotkeyTarget, matchesHotkey } from "../../utils/hotkeys";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { getUnitDisplayName } from "./offerViewModel";

export interface RecruitSlotSelection {
  readonly unitId: string;
  readonly options: readonly RecruitActionInfo[];
  readonly epoch: number;
}

export interface RecruitSlotDialogProps {
  readonly selection: RecruitSlotSelection;
  readonly onPick: (option: RecruitActionInfo, selectionEpoch: number) => void;
  readonly onCancel: () => void;
  /** Set false if the parent already intercepts Escape for this dialog. */
  readonly handleEscape?: boolean;
}

export const RecruitSlotDialog = memo(function RecruitSlotDialog({
  selection,
  onPick,
  onCancel,
  handleEscape = true,
}: RecruitSlotDialogProps) {
  useEffect(() => {
    if (!handleEscape) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (isEditableHotkeyTarget(event.target)) return;
      if (matchesHotkey(event, ["escape"], ["Escape"])) {
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => window.removeEventListener("keydown", handleKeyDown, true);
  }, [handleEscape, onCancel]);

  return (
    <TableQuestion testId="bonds-recruit-slot-dialog">
      <ChoicePlates
        question={`Recruit ${getUnitDisplayName(selection.unitId)}`}
        note="Choose which Command token this Unit occupies."
        plates={selection.options.map((opt) => ({
          id: opt.useBondsOfLoyalty ? "bonds" : "normal",
          text: opt.useBondsOfLoyalty
            ? `Bonds of Loyalty slot (${opt.influenceCost} Influence)`
            : `Normal command slot (${opt.influenceCost} Influence)`,
          detail: opt.useBondsOfLoyalty
            ? "−5 Influence discount, usable in dungeons, cannot be disbanded"
            : "Keeps Bonds of Loyalty open; can be disbanded later",
          testId: opt.useBondsOfLoyalty ? "recruit-slot-bonds" : "recruit-slot-normal",
        }))}
        onSelect={(id) => {
          const picked = selection.options.find(
            (opt) => (opt.useBondsOfLoyalty ? "bonds" : "normal") === id,
          );
          if (picked) {
            onPick(picked, selection.epoch);
          } else {
            onCancel();
          }
        }}
        onCancel={onCancel}
      />
    </TableQuestion>
  );
});
