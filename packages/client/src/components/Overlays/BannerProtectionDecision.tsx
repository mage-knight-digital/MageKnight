import { useCallback, useMemo } from "react";
import type { ClientPlayer } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractBannerProtectionOptions } from "../../rust/legalActionUtils";
import { PENDING_KIND_BANNER_PROTECTION, type LegalAction } from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";

export interface BannerProtectionViewModel {
  readonly isActive: boolean;
  readonly title: string;
  readonly removeAllLabel: string;
  readonly keepLabel: string;
  readonly removeAllAction?: LegalAction;
  readonly keepAction?: LegalAction;
  readonly undoAction?: LegalAction;
}

export function buildBannerProtectionModel(
  player: ClientPlayer | null,
  legalActions: LegalAction[]
): BannerProtectionViewModel {
  const options = extractBannerProtectionOptions(legalActions);
  const pending = player?.pending;
  const isActive =
    pending?.kind === PENDING_KIND_BANNER_PROTECTION &&
    (options.removeAllAction != null || options.keepAction != null);

  return {
    isActive,
    title: pending?.label || "Banner of Protection",
    removeAllLabel: pending?.options[0] || "Remove All Wounds (Destroy Banner)",
    keepLabel: pending?.options[1] || "Keep Wounds (Keep Banner)",
    removeAllAction: options.removeAllAction,
    keepAction: options.keepAction,
    undoAction: options.undoAction,
  };
}

export interface BannerProtectionViewProps {
  readonly model: BannerProtectionViewModel;
  readonly epoch: number;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function BannerProtectionView({
  model,
  epoch,
  onDispatch,
}: BannerProtectionViewProps) {
  if (!model.isActive) {
    return null;
  }

  const { removeAllAction, keepAction, undoAction } = model;
  const answers = [
    { id: "remove", text: model.removeAllLabel, testId: "banner-protection-remove-btn", action: removeAllAction },
    { id: "keep", text: model.keepLabel, testId: "banner-protection-keep-btn", action: keepAction },
  ];

  return (
    <TableQuestion testId="banner-protection-overlay">
      <ChoicePlates
        question={model.title}
        note="You can destroy the banner to throw away every Wound you took this turn."
        plates={answers.filter(({ action }) => action !== undefined)}
        onSelect={(id) => {
          const answer = answers.find((entry) => entry.id === id);
          if (answer?.action) onDispatch(answer.action, epoch);
        }}
        onUndo={undoAction ? () => onDispatch(undoAction, epoch) : undefined}
        undoTestId="banner-protection-undo-btn"
      />
    </TableQuestion>
  );
}

export function BannerProtectionDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const model = useMemo(
    () => buildBannerProtectionModel(player, legalActions),
    [player, legalActions]
  );

  const handleDispatch = useCallback(
    (action: LegalAction, actionEpoch: number) => {
      sendAction(action, actionEpoch);
    },
    [sendAction]
  );

  return (
    <BannerProtectionView
      model={model}
      epoch={epoch}
      onDispatch={handleDispatch}
    />
  );
}
