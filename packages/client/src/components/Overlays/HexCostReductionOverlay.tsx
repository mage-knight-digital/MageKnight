/**
 * HexCostReductionOverlay - asks you to point at a space on the map. The map
 * itself lights the spaces up and takes the click.
 */

import { useCallback, useEffect } from "react";
import { useGame } from "../../hooks/useGame";
import { findAction } from "../../rust/legalActionUtils";
import { isAction } from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import "./HexCostReductionOverlay.css";

const ACTION_RESOLVE_HEX_COST_REDUCTION = "ResolveHexCostReduction";
const ACTION_UNDO = "Undo";

export function HexCostReductionOverlay() {
  const { sendAction, legalActions } = useGame();
  const isActive = legalActions.some((action) => isAction(action, ACTION_RESOLVE_HEX_COST_REDUCTION));
  const undoAction = findAction(legalActions, ACTION_UNDO);

  const handleUndo = useCallback(() => {
    if (undoAction) sendAction(undoAction);
  }, [sendAction, undoAction]);

  useEffect(() => {
    if (!isActive) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") handleUndo();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isActive, handleUndo]);

  if (!isActive) return null;

  return (
    <div className="map-prompt" role="status">
      <h2 className="map-prompt__title">Pick a space on the map</h2>
      <p className="map-prompt__note">Moving into it costs less this turn.</p>
      {undoAction && (
        <button type="button" className="map-prompt__undo" onClick={handleUndo}>
          <TableGlyph name={TABLE_GLYPH_UNDO} />
          Undo
        </button>
      )}
    </div>
  );
}
