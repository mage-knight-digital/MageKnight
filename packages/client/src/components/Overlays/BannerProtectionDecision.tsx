import { useCallback, useMemo } from "react";
import type { ClientPlayer } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { extractBannerProtectionOptions } from "../../rust/legalActionUtils";
import { PENDING_KIND_BANNER_PROTECTION, type LegalAction } from "../../rust/types";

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

  return (
    <div className="overlay" data-testid="banner-protection-overlay">
      <div className="overlay__content choice-selection">
        <h2 className="choice-selection__title">{model.title}</h2>
        <p style={{ color: "#999", marginBottom: "1rem", textAlign: "center" }}>
          Choose whether to destroy Banner of Protection to remove all wounds
          received this turn.
        </p>
        <div
          className="choice-selection__options"
          style={{
            display: "flex",
            gap: "1rem",
            justifyContent: "center",
            flexWrap: "wrap",
          }}
        >
          {model.removeAllAction && (
            <button
              className="choice-selection__option"
              type="button"
              data-testid="banner-protection-remove-btn"
              onClick={() => {
                if (model.removeAllAction) {
                  onDispatch(model.removeAllAction, epoch);
                }
              }}
              style={{
                padding: "1.25rem 1.75rem",
                borderRadius: "8px",
                background: "#2e7d32",
                color: "#fff",
                fontWeight: 700,
                fontSize: "0.95rem",
                border: "2px solid transparent",
                cursor: "pointer",
              }}
            >
              {model.removeAllLabel}
            </button>
          )}
          {model.keepAction && (
            <button
              className="choice-selection__option"
              type="button"
              data-testid="banner-protection-keep-btn"
              onClick={() => {
                if (model.keepAction) {
                  onDispatch(model.keepAction, epoch);
                }
              }}
              style={{
                padding: "1.25rem 1.75rem",
                borderRadius: "8px",
                background: "#555",
                color: "#fff",
                fontWeight: 700,
                fontSize: "0.95rem",
                border: "2px solid transparent",
                cursor: "pointer",
              }}
            >
              {model.keepLabel}
            </button>
          )}
          {model.undoAction && (
            <button
              className="choice-selection__option"
              type="button"
              data-testid="banner-protection-undo-btn"
              onClick={() => {
                if (model.undoAction) {
                  onDispatch(model.undoAction, epoch);
                }
              }}
              style={{
                padding: "1.25rem 1.5rem",
                borderRadius: "8px",
                background: "#3c3732",
                color: "#fff",
                fontWeight: 600,
                fontSize: "0.95rem",
                border: "2px solid transparent",
                cursor: "pointer",
              }}
            >
              Undo
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

export function BannerProtectionDecision() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const model = useMemo(
    () => buildBannerProtectionModel(player, legalActions),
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
    <BannerProtectionView
      model={model}
      epoch={epoch}
      onDispatch={handleDispatch}
    />
  );
}
