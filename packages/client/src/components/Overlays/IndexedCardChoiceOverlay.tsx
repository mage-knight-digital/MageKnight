import type { ClientPlayer, SkillId } from "@mage-knight/shared";
import type { IndexedSelectionOption } from "../../rust/legalActionUtils";
import { findAction } from "../../rust/legalActionUtils";
import type { LegalAction } from "../../rust/types";
import { skillImagePath } from "../../utils/skillImagePath";

export interface IndexedCardChoiceItem {
  readonly selectionIndex: number;
  readonly cardId?: string;
  readonly skillId?: SkillId;
  readonly label: string;
  readonly action: LegalAction;
}

export interface IndexedCardChoiceViewModel {
  readonly isActive: boolean;
  readonly title: string;
  readonly phase?: string;
  readonly items: readonly IndexedCardChoiceItem[];
  readonly undoAction?: LegalAction;
}

function formatCardName(cardId: string): string {
  return cardId
    .split("_")
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ");
}

export function buildIndexedCardChoiceModel(
  player: ClientPlayer | null,
  expectedKind: string,
  defaultTitle: string,
  options: readonly IndexedSelectionOption[],
  legalActions: LegalAction[]
): IndexedCardChoiceViewModel {
  const pending = player?.pending;
  const isActive = pending?.kind === expectedKind && options.length > 0;
  if (!isActive || !pending) {
    return {
      isActive: false,
      title: defaultTitle,
      items: [],
    };
  }

  const hand = Array.isArray(player?.hand) ? player.hand : [];
  const cardIds = pending.cardIds ?? [];

  const items: IndexedCardChoiceItem[] = options.map((opt) => {
    const cardId = cardIds[opt.selectionIndex] ?? hand[opt.selectionIndex];
    const explicitLabel = pending.options[opt.selectionIndex];
    const label =
      explicitLabel && explicitLabel.length > 0
        ? explicitLabel
        : cardId
          ? formatCardName(cardId)
          : `Option ${opt.selectionIndex + 1}`;
    return {
      selectionIndex: opt.selectionIndex,
      cardId,
      label,
      action: opt.action,
    };
  });

  return {
    isActive: true,
    title: pending.label || defaultTitle,
    items,
    undoAction: findAction(legalActions, "Undo"),
  };
}

export interface IndexedCardChoiceViewProps {
  readonly model: IndexedCardChoiceViewModel;
  readonly epoch: number;
  readonly testIdPrefix: string;
  readonly accentColor: string;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function IndexedCardChoiceView({
  model,
  epoch,
  testIdPrefix,
  accentColor,
  onDispatch,
}: IndexedCardChoiceViewProps) {
  if (!model.isActive) {
    return null;
  }

  return (
    <div
      className="overlay"
      data-testid={`${testIdPrefix}-overlay`}
      data-phase={model.phase}
    >
      <div className="overlay__content choice-selection">
        <h2 className="choice-selection__title">{model.title}</h2>
        <div
          className="choice-selection__options"
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "0.75rem",
            justifyContent: "center",
            marginBottom: "1rem",
            maxWidth: "600px",
          }}
        >
          {model.items.map((item) => (
            <button
              key={item.selectionIndex}
              type="button"
              data-testid={`${testIdPrefix}-option-${item.selectionIndex}`}
              data-card-id={item.cardId}
              data-skill-id={item.skillId}
              onClick={() => onDispatch(item.action, epoch)}
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: "0.6rem",
                padding: "0.9rem 1.4rem",
                borderRadius: "8px",
                background: accentColor,
                color: "#fff",
                border: "2px solid transparent",
                cursor: "pointer",
                fontSize: "0.95rem",
                fontWeight: 600,
              }}
            >
              {item.skillId && (
                <img
                  src={skillImagePath(item.skillId)}
                  alt=""
                  style={{
                    width: "32px",
                    height: "32px",
                    borderRadius: "50%",
                    objectFit: "cover",
                  }}
                />
              )}
              <span>{item.label}</span>
            </button>
          ))}
        </div>
        {model.undoAction && (
          <div style={{ display: "flex", justifyContent: "center" }}>
            <button
              type="button"
              data-testid={`${testIdPrefix}-undo-btn`}
              onClick={() => {
                if (model.undoAction) {
                  onDispatch(model.undoAction, epoch);
                }
              }}
              style={{
                padding: "0.65rem 1.25rem",
                borderRadius: "6px",
                background: "#555",
                color: "#fff",
                border: "none",
                cursor: "pointer",
                fontSize: "0.9rem",
                fontWeight: 500,
              }}
            >
              Undo
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
