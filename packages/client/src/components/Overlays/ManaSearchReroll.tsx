import { useCallback, useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { extractManaSearchOptions } from "../../rust/legalActionUtils";
import {
  PENDING_KIND_MANA_SEARCH,
  type ClientGameState,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import "./ManaSearchReroll.css";

const MAX_MANA_SEARCH_DICE = 2;

export interface ManaSearchDieItem {
  readonly index: number;
  readonly label: string;
  readonly isSelected: boolean;
  readonly action?: LegalAction;
}

export interface ManaSearchViewModel {
  readonly mode: "hidden" | "initiate" | "selecting";
  readonly title: string;
  readonly maxSelectable: number;
  readonly selectedCount: number;
  readonly dice: readonly ManaSearchDieItem[];
  readonly initiateAction?: LegalAction;
  readonly confirmAction?: LegalAction;
  readonly undoAction?: LegalAction;
}

function formatDieFallback(state: ClientGameState | null, index: number): string {
  const sourceDice = state?.source?.dice ?? [];
  const availableDice = sourceDice.filter(
    (die) => die.takenByPlayerId == null && !die.isStolenByTactic
  );
  const die = availableDice[index];
  if (!die) return `Die ${index + 1}`;
  const color = die.color.charAt(0).toUpperCase() + die.color.slice(1);
  return die.isDepleted ? `${color} die (depleted)` : `${color} die`;
}

export function buildManaSearchModel(
  state: ClientGameState | null,
  player: ClientPlayer | null,
  legalActions: LegalAction[]
): ManaSearchViewModel {
  const options = extractManaSearchOptions(legalActions);
  const pending = player?.pending;
  const isOwnerSelecting =
    pending?.kind === PENDING_KIND_MANA_SEARCH &&
    (options.selectOptions.length > 0 || options.confirmAction != null);

  if (isOwnerSelecting && pending) {
    const selectedSet = new Set(pending.selected ?? []);
    const actionByIndex = new Map<number, LegalAction>();
    for (const opt of options.selectOptions) {
      actionByIndex.set(opt.index, opt.action);
    }

    let poolSize = pending.options.length;
    for (const opt of options.selectOptions) {
      if (opt.index + 1 > poolSize) poolSize = opt.index + 1;
    }
    for (const idx of selectedSet) {
      if (idx + 1 > poolSize) poolSize = idx + 1;
    }

    const dice: ManaSearchDieItem[] = [];
    for (let index = 0; index < poolSize; index++) {
      dice.push({
        index,
        label: pending.options[index] ?? formatDieFallback(state, index),
        isSelected: selectedSet.has(index),
        action: actionByIndex.get(index),
      });
    }

    return {
      mode: "selecting",
      title: pending.label || "Select dice to reroll",
      maxSelectable: Math.min(MAX_MANA_SEARCH_DICE, poolSize),
      selectedCount: selectedSet.size,
      dice,
      confirmAction: options.confirmAction,
      undoAction: options.undoAction,
    };
  }

  if (options.initiateAction != null && pending == null) {
    return {
      mode: "initiate",
      title: "Mana Search",
      maxSelectable: MAX_MANA_SEARCH_DICE,
      selectedCount: 0,
      dice: [],
      initiateAction: options.initiateAction,
    };
  }

  return {
    mode: "hidden",
    title: "Mana Search",
    maxSelectable: MAX_MANA_SEARCH_DICE,
    selectedCount: 0,
    dice: [],
  };
}

export interface ManaSearchViewProps {
  readonly model: ManaSearchViewModel;
  readonly epoch: number;
  readonly onDispatch: (action: LegalAction, actionEpoch: number) => void;
}

export function ManaSearchView({ model, epoch, onDispatch }: ManaSearchViewProps) {
  const hud = useTopHudGap(model.mode === "initiate");

  if (model.mode === "hidden") {
    return null;
  }

  if (model.mode === "initiate" && model.initiateAction) {
    const initiateAction = model.initiateAction;
    return (
      <button
        type="button"
        className="mana-search"
        style={hud.sourceBottom > 0 ? { top: `${hud.sourceBottom + 6}px` } : undefined}
        data-testid="mana-search-initiate-btn"
        onClick={() => onDispatch(initiateAction, epoch)}
      >
        Reroll with Mana Search
      </button>
    );
  }

  const { confirmAction, undoAction } = model;
  return (
    <TableQuestion testId="mana-search-overlay">
      <ChoicePlates
        question={model.title}
        note={model.maxSelectable === 1 ? "The Source has one die to reroll." : "You can reroll one die or two."}
        plates={model.dice.map((die) => ({
          id: String(die.index),
          text: die.label,
          isPicked: die.isSelected,
          isDisabled: die.action === undefined,
          testId: `mana-search-die-${die.index}`,
        }))}
        onSelect={(id) => {
          const action = model.dice.find((die) => String(die.index) === id)?.action;
          if (action) onDispatch(action, epoch);
        }}
        confirm={
          confirmAction && {
            label: model.selectedCount === 1 ? "Reroll this die" : `Reroll ${model.selectedCount} dice`,
            onConfirm: () => onDispatch(confirmAction, epoch),
            testId: "mana-search-confirm-btn",
          }
        }
        onUndo={undoAction ? () => onDispatch(undoAction, epoch) : undefined}
        undoTestId="mana-search-undo-btn"
      />
    </TableQuestion>
  );
}

export function ManaSearchReroll() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const model = useMemo(
    () => buildManaSearchModel(state, player, legalActions),
    [state, player, legalActions]
  );

  const handleDispatch = useCallback(
    (action: LegalAction, actionEpoch: number) => {
      sendAction(action, actionEpoch);
    },
    [sendAction]
  );

  return (
    <ManaSearchView model={model} epoch={epoch} onDispatch={handleDispatch} />
  );
}
