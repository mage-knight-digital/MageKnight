import { useCallback, useMemo } from "react";
import type { ClientGameState, ClientPlayer } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useRegisterOverlay } from "../../contexts/OverlayContext";
import { extractManaSearchOptions } from "../../rust/legalActionUtils";
import { PENDING_KIND_MANA_SEARCH, type LegalAction } from "../../rust/types";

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
  if (model.mode === "hidden") {
    return null;
  }

  if (model.mode === "initiate" && model.initiateAction) {
    const initiateAction = model.initiateAction;
    return (
      <button
        type="button"
        data-testid="mana-search-initiate-btn"
        onClick={() => onDispatch(initiateAction, epoch)}
        style={{
          position: "fixed",
          bottom: "80px",
          right: "20px",
          padding: "0.75rem 1.5rem",
          borderRadius: "6px",
          background: "#8e44ad",
          color: "#fff",
          border: "none",
          cursor: "pointer",
          fontSize: "0.9rem",
          fontWeight: 600,
          boxShadow: "0 2px 8px rgba(0,0,0,0.3)",
          zIndex: 100,
        }}
        title="Reroll up to 2 source dice (Mana Search)"
      >
        Mana Search
      </button>
    );
  }

  return (
    <div className="overlay" data-testid="mana-search-overlay">
      <div className="overlay__content choice-selection">
        <h2 className="choice-selection__title">{model.title}</h2>
        <p style={{ color: "#999", marginBottom: "0.75rem", textAlign: "center" }}>
          Select up to {model.maxSelectable} source{" "}
          {model.maxSelectable === 1 ? "die" : "dice"} to reroll.
        </p>
        <p style={{ color: "#bb86fc", marginBottom: "1rem", textAlign: "center" }}>
          Selected: {model.selectedCount} / {model.maxSelectable}
        </p>

        <div
          className="choice-selection__options"
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "0.75rem",
            justifyContent: "center",
            marginBottom: "1.25rem",
            maxWidth: "560px",
          }}
        >
          {model.dice.map((die) => {
            const isSelectable = die.action != null;
            return (
              <button
                key={die.index}
                type="button"
                data-testid={`mana-search-die-${die.index}`}
                aria-pressed={die.isSelected}
                disabled={!isSelectable}
                onClick={() => {
                  if (die.action) onDispatch(die.action, epoch);
                }}
                style={{
                  padding: "0.85rem 1.25rem",
                  borderRadius: "8px",
                  background: die.isSelected ? "#6a1b9a" : "#2c3e50",
                  color: "#fff",
                  border: die.isSelected
                    ? "2px solid #fff"
                    : "2px solid transparent",
                  cursor: isSelectable ? "pointer" : "not-allowed",
                  opacity: isSelectable || die.isSelected ? 1 : 0.5,
                  fontSize: "0.95rem",
                  fontWeight: die.isSelected ? 700 : 500,
                }}
              >
                {die.label}
                {die.isSelected ? " (Selected)" : ""}
              </button>
            );
          })}
        </div>

        <div style={{ display: "flex", gap: "0.75rem", justifyContent: "center" }}>
          {model.confirmAction && (
            <button
              type="button"
              data-testid="mana-search-confirm-btn"
              onClick={() => {
                if (model.confirmAction) onDispatch(model.confirmAction, epoch);
              }}
              style={{
                padding: "0.75rem 1.75rem",
                borderRadius: "6px",
                background: "#8e44ad",
                color: "#fff",
                border: "none",
                cursor: "pointer",
                fontSize: "1rem",
                fontWeight: 600,
              }}
            >
              Reroll {model.selectedCount}{" "}
              {model.selectedCount === 1 ? "Die" : "Dice"}
            </button>
          )}
          {model.undoAction && (
            <button
              type="button"
              data-testid="mana-search-undo-btn"
              onClick={() => {
                if (model.undoAction) onDispatch(model.undoAction, epoch);
              }}
              style={{
                padding: "0.75rem 1.25rem",
                borderRadius: "6px",
                background: "#555",
                color: "#fff",
                border: "none",
                cursor: "pointer",
                fontSize: "0.95rem",
                fontWeight: 500,
              }}
            >
              Cancel
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

export function ManaSearchReroll() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const model = useMemo(
    () => buildManaSearchModel(state, player, legalActions),
    [state, player, legalActions]
  );

  useRegisterOverlay(model.mode === "selecting");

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
