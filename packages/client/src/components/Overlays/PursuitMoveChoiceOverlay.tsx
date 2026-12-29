/**
 * PursuitMoveChoiceOverlay - prompts the pursued player to click one of the
 * highlighted tied closest hexes for a pursuing enemy to step into.
 */

import { useCallback, useMemo } from "react";
import type { HexCoord } from "@mage-knight/shared";
import { useOverlay } from "../../contexts/OverlayContext";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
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
  readonly targets: readonly { readonly target: HexCoord; readonly action: LegalAction }[];
  readonly undoAction?: LegalAction;
}

export function buildPursuitMoveChoiceModel(
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): PursuitMoveChoiceViewModel {
  const pending = player?.pending;
  const isPursuitChoice = pending?.kind === PENDING_KIND_PURSUIT_MOVE_CHOICE;
  const targets = isPursuitChoice ? extractPursuitMoveTargets(legalActions) : [];
  const isActive = targets.length > 0;

  return {
    isActive,
    description: pending?.label ?? "Choose a space for the pursuing enemy to move into.",
    targets,
    undoAction: isActive ? findAction(legalActions, ACTION_UNDO) : undefined,
  };
}

export function PursuitMoveChoiceOverlay() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { isOverlayActive, hasDismissiblePanel } = useOverlay();
  const isOverCombat = state?.combat != null;

  const { isActive, description, targets, undoAction } = useMemo(
    () => buildPursuitMoveChoiceModel(player, legalActions),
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
      className={isOverCombat ? "map-prompt map-prompt--over-combat" : "map-prompt"}
      style={getTopHudGapBannerStyle(hud)}
      role="status"
      data-testid="pursuit-move-choice-overlay"
    >
      <h2 className="map-prompt__title">Move pursuing enemy</h2>
      <p className="map-prompt__note">{description}</p>
      <div className="map-prompt__actions">
        {targets.map(({ target, action }) => (
          <button
            key={`${target.q},${target.r}`}
            type="button"
            className="map-prompt__undo"
            onClick={() => sendAction(action, epoch)}
            data-testid={`pursuit-move-target-${target.q}-${target.r}`}
          >
            ({target.q}, {target.r})
          </button>
        ))}
      </div>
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
