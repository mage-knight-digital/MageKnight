/**
 * HexCostReductionOverlay - asks you to point at a space on the map. The map
 * itself lights the spaces up and takes the click.
 */

import { useCallback, useMemo } from "react";
import { useOverlay } from "../../contexts/OverlayContext";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
import {
  extractHexCostReductionTargets,
  findAction,
} from "../../rust/legalActionUtils";
import {
  ACTION_UNDO,
  PENDING_KIND_TERRAIN_COST_REDUCTION,
  PENDING_PHASE_HEX_COST_REDUCTION,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import "./HexCostReductionOverlay.css";

export interface HexCostReductionViewModel {
  readonly isActive: boolean;
  readonly undoAction?: LegalAction;
}

export function buildHexCostReductionModel(
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): HexCostReductionViewModel {
  const pending = player?.pending;
  const isHexPhase =
    pending?.kind === PENDING_KIND_TERRAIN_COST_REDUCTION &&
    pending.phase === PENDING_PHASE_HEX_COST_REDUCTION;
  const isActive = isHexPhase && extractHexCostReductionTargets(legalActions).length > 0;

  return {
    isActive,
    undoAction: isActive ? findAction(legalActions, ACTION_UNDO) : undefined,
  };
}

export function HexCostReductionOverlay() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { isOverlayActive, hasDismissiblePanel } = useOverlay();

  const { isActive, undoAction } = useMemo(
    () => buildHexCostReductionModel(player, legalActions),
    [player, legalActions],
  );
  const hud = useTopHudGap(isActive);

  const handleUndo = useCallback(() => {
    if (undoAction) sendAction(undoAction, epoch);
  }, [sendAction, undoAction, epoch]);

  useEscapeKey(
    isActive && Boolean(undoAction) && !isOverlayActive && !hasDismissiblePanel,
    handleUndo,
  );

  if (!isActive) return null;

  return (
    <div
      className="map-prompt"
      style={getTopHudGapBannerStyle(hud)}
      role="status"
      data-testid="hex-cost-reduction-overlay"
    >
      <h2 className="map-prompt__title">Pick a space on the map</h2>
      <p className="map-prompt__note">Moving into it costs less this turn.</p>
      {undoAction && (
        <button
          type="button"
          className="map-prompt__undo"
          onClick={handleUndo}
          data-testid="hex-cost-reduction-undo-btn"
        >
          <TableGlyph name={TABLE_GLYPH_UNDO} />
          Undo
        </button>
      )}
    </div>
  );
}
