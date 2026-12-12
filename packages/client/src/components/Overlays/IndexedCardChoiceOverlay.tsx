import type { ClientPlayer } from "@mage-knight/shared";
import type { IndexedSelectionOption } from "../../rust/legalActionUtils";
import { findAction } from "../../rust/legalActionUtils";
import type { LegalAction, RustClientPendingInfo, SkillId } from "../../rust/types";
import { formatCardName } from "../../utils/formatCardName";
import { ChoicePlates } from "../ChoicePlates";
import { PIECE_CARD, PIECE_SKILL, PiecePicker, type PieceOption } from "../PiecePicker";
import { TableQuestion } from "../TableQuestion";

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

export interface IndexedCardChoiceConfig {
  readonly idSource?: "card_or_hand" | "card_strict" | "skill_strict";
  readonly allowedPhases?: readonly string[];
  readonly requireExplicitLabel?: boolean;
}

function inactiveModel(defaultTitle: string): IndexedCardChoiceViewModel {
  return {
    isActive: false,
    title: defaultTitle,
    items: [],
  };
}

export function buildIndexedCardChoiceModel(
  player: ClientPlayer | null,
  expectedKind: string,
  defaultTitle: string,
  options: readonly IndexedSelectionOption[],
  legalActions: LegalAction[],
  config: IndexedCardChoiceConfig = {},
): IndexedCardChoiceViewModel {
  const pending = player?.pending as RustClientPendingInfo | null | undefined;
  const isActive = pending?.kind === expectedKind && options.length > 0;
  if (!isActive || !pending) {
    return inactiveModel(defaultTitle);
  }

  let phase: string | undefined;
  if (config.allowedPhases) {
    if (!pending.phase || !config.allowedPhases.includes(pending.phase)) {
      return inactiveModel(defaultTitle);
    }
    phase = pending.phase;
  }

  const idSource = config.idSource ?? "card_or_hand";
  const hand = Array.isArray(player?.hand) ? player.hand : [];
  const cardIds = pending.cardIds ?? [];
  const skillIds = pending.skillIds ?? [];

  const items: IndexedCardChoiceItem[] = [];
  for (const opt of options) {
    const explicitLabel = pending.options[opt.selectionIndex];
    if (config.requireExplicitLabel && (!explicitLabel || explicitLabel.length === 0)) {
      return inactiveModel(defaultTitle);
    }

    let cardId: string | undefined;
    let skillId: SkillId | undefined;
    if (idSource === "skill_strict") {
      skillId = skillIds[opt.selectionIndex];
      if (!skillId) {
        return inactiveModel(defaultTitle);
      }
    } else {
      cardId =
        idSource === "card_strict"
          ? cardIds[opt.selectionIndex]
          : (cardIds[opt.selectionIndex] ?? hand[opt.selectionIndex]);
      if (idSource === "card_strict" && !cardId) {
        return inactiveModel(defaultTitle);
      }
    }

    const fallbackId = skillId ?? cardId;
    const label =
      explicitLabel && explicitLabel.length > 0
        ? explicitLabel
        : fallbackId
          ? formatCardName(fallbackId)
          : `Option ${opt.selectionIndex + 1}`;
    items.push({
      selectionIndex: opt.selectionIndex,
      cardId,
      skillId,
      label,
      action: opt.action,
    });
  }

  return {
    isActive: true,
    title: pending.label || defaultTitle,
    phase,
    items,
    undoAction: findAction(legalActions, "Undo"),
  };
}

export interface IndexedCardChoiceViewProps {
  readonly model: IndexedCardChoiceViewModel;
  readonly epoch: number;
  readonly testIdPrefix: string;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function IndexedCardChoiceView({ model, epoch, testIdPrefix, onDispatch }: IndexedCardChoiceViewProps) {
  if (!model.isActive) {
    return null;
  }

  const { undoAction } = model;
  const testId = `${testIdPrefix}-overlay`;
  const undoTestId = `${testIdPrefix}-undo-btn`;
  const handleUndo = undoAction ? () => onDispatch(undoAction, epoch) : undefined;

  const pieces = model.items.flatMap((item): PieceOption[] => {
    const artId = item.skillId ?? item.cardId;
    if (!artId) return [];
    return [{
      id: String(item.selectionIndex),
      kind: item.skillId ? PIECE_SKILL : PIECE_CARD,
      artId,
      name: formatCardName(artId),
      caption: item.label,
      onPick: () => onDispatch(item.action, epoch),
      testId: `${testIdPrefix}-option-${item.selectionIndex}`,
    }];
  });

  // Without the id of every card there is nothing to draw, so ask in words.
  if (pieces.length < model.items.length) {
    return (
      <TableQuestion testId={testId} phase={model.phase}>
        <ChoicePlates
          question={model.title}
          plates={model.items.map((item) => ({
            id: String(item.selectionIndex),
            text: item.label,
            testId: `${testIdPrefix}-option-${item.selectionIndex}`,
          }))}
          onSelect={(id) => {
            const item = model.items.find(({ selectionIndex }) => String(selectionIndex) === id);
            if (item) onDispatch(item.action, epoch);
          }}
          onUndo={handleUndo}
          undoTestId={undoTestId}
        />
      </TableQuestion>
    );
  }

  return (
    <PiecePicker
      question={model.title}
      groups={[{ id: testIdPrefix, pieces }]}
      undo={handleUndo ? { label: "Undo", onClick: handleUndo, testId: undoTestId } : undefined}
      testId={testId}
      phase={model.phase}
    />
  );
}
