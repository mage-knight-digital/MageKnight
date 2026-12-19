/**
 * PursuitMoveChoiceOverlay - prompts the pursued player to click one of the
 * highlighted tied closest hexes for a pursuing enemy to step into.
 */

import { useCallback, useMemo } from "react";
import { useOverlay } from "../../contexts/OverlayContext";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { extractPursuitMoveTargets, findAction } from "../../rust/legalActionUtils";
import {
  ACTION_UNDO,
  PENDING_KIND_PURSUIT_MOVE_CHOICE,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import "./HexCostReductionOverlay.css";

export interface PursuitMoveChoiceViewModel {
  readonly isActive: boolean;
  readonly description: string;
  readonly undoAction?: LegalAction;
}

export function buildPursuitMoveChoiceModel(
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): PursuitMoveChoiceViewModel {
  const pending = player?.pending;
  const isPursuitChoice = pending?.kind === PENDING_KIND_PURSUIT_MOVE_CHOICE;
  const isActive = isPursuitChoice && extractPursuitMoveTargets(legalActions).length > 0;

  return {
    isActive,
    description: pending?.label ?? "Choose a space for the pursuing enemy to move into.",
    undoAction: isActive ? findAction(legalActions, ACTION_UNDO) : undefined,
  };
}

export function PursuitMoveChoiceOverlay() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { isOverlayActive, hasDismissiblePanel } = useOverlay();

  const { isActive, description, undoAction } = useMemo(
    () => buildPursuitMoveChoiceModel(player, legalActions),
    [player, legalActions],
  );

  const handleUndo = useCallback(() => {
    if (undoAction) sendAction(undoAction, epoch);
  }, [sendAction, undoAction, epoch]);

  useEscapeKey(
    isActive && Boolean(undoAction) && !isOverlayActive && !hasDismissiblePanel,
    handleUndo,
  );

  if (!isActive) return null;

  return (
    <div className="map-prompt" role="status" data-testid="pursuit-move-choice-overlay">
      <h2 className="map-prompt__title">Move pursuing enemy</h2>
      <p className="map-prompt__note">{description}</p>
      {undoAction && (
        <button
          type="button"
          className="map-prompt__undo"
          onClick={handleUndo}
          data-testid="pursuit-move-choice-undo-btn"
        >
          <TableGlyph name={TABLE_GLYPH_UNDO} />
          Undo
        </button>
      )}
    </div>
  );
}
