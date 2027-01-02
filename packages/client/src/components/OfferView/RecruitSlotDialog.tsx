/**
 * Shared Bonds of Loyalty vs Normal Command slot recruitment picker.
 *
 * Reused by both `OfferView` and `SiteParleyTray` whenever a unit can be
 * recruited into either a normal Command slot or Norowas's Bonds of Loyalty slot.
 */

import { formatEntityName } from "@mage-knight/shared";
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

function recruitOptionKey(opt: RecruitActionInfo): string {
  const slot = opt.useBondsOfLoyalty ? "bonds" : "normal";
  const withRep =
    opt.discountReputationPenalty !== 0
      ? `${slot}-rep-${opt.discountReputationPenalty}`
      : slot;
  return opt.manaColor ? `${withRep}-mana-${opt.manaColor}` : withRep;
}

function recruitOptionLabel(
  opt: RecruitActionInfo,
  hasBondsChoice: boolean,
  hasManaChoice: boolean,
  hasRepChoice: boolean,
): string {
  const manaName = opt.manaColor ? formatEntityName(opt.manaColor) : null;
  const rep =
    opt.discountReputationPenalty !== 0 ? `, ${opt.discountReputationPenalty} Rep` : "";
  if (hasManaChoice && !hasBondsChoice && !hasRepChoice && manaName) {
    return `${manaName} mana (${opt.influenceCost} Influence)`;
  }
  const slot = hasBondsChoice
    ? opt.useBondsOfLoyalty
      ? "Bonds of Loyalty slot"
      : "Normal command slot"
    : opt.discountReputationPenalty !== 0
      ? "Use Reputation discount"
      : "Full price";
  const manaSuffix = manaName ? `, ${manaName} mana` : "";
  return `${slot}${manaSuffix} (${opt.influenceCost} Influence${rep})`;
}

function recruitOptionDetail(
  opt: RecruitActionInfo,
  hasBondsChoice: boolean,
  hasManaChoice: boolean,
): string {
  const parts: string[] = [];
  if (hasManaChoice && opt.manaColor) {
    parts.push(`Pay 1 ${formatEntityName(opt.manaColor)} mana to place its token on this unit`);
  }
  if (hasBondsChoice) {
    if (opt.useBondsOfLoyalty) {
      parts.push("−5 Influence discount, usable in dungeons, cannot be disbanded");
    } else {
      parts.push("Keeps Bonds of Loyalty open; can be disbanded later");
    }
  }
  if (opt.discountReputationPenalty !== 0) {
    const absPenalty = Math.abs(opt.discountReputationPenalty);
    parts.push(`Lose ${absPenalty} Reputation to reduce Influence cost`);
  } else if (!hasBondsChoice && !hasManaChoice) {
    parts.push("Pay full Influence cost with no Reputation change");
  }
  return parts.join(" · ");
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

  const hasBondsChoice =
    selection.options.some((opt) => opt.useBondsOfLoyalty) &&
    selection.options.some((opt) => !opt.useBondsOfLoyalty);
  const hasManaChoice = selection.options.some((opt) => opt.manaColor !== undefined);
  const hasRepChoice = selection.options.some((opt) => opt.discountReputationPenalty !== 0);

  let note: string;
  if (hasManaChoice && !hasBondsChoice && !hasRepChoice) {
    note = "Choose which basic mana color to pay and place on this unit.";
  } else if (hasManaChoice) {
    note = "Choose which Command token, pricing option, and basic mana color to use.";
  } else if (hasBondsChoice) {
    note = "Choose which Command token and pricing option to use.";
  } else {
    note = "Choose whether to take the Reputation loss for a lower Influence cost.";
  }

  return (
    <TableQuestion testId="bonds-recruit-slot-dialog">
      <ChoicePlates
        question={`Recruit ${getUnitDisplayName(selection.unitId)}`}
        note={note}
        plates={selection.options.map((opt) => ({
          id: recruitOptionKey(opt),
          text: recruitOptionLabel(opt, hasBondsChoice, hasManaChoice, hasRepChoice),
          detail: recruitOptionDetail(opt, hasBondsChoice, hasManaChoice),
          testId: `recruit-slot-${recruitOptionKey(opt)}`,
        }))}
        onSelect={(id) => {
          const picked = selection.options.find((opt) => recruitOptionKey(opt) === id);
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
