/**
 * FreeExploreOverlay - non-blocking prompt for Hidden Valley Free Explore.
 *
 * Intentionally does NOT call `useRegisterOverlay` so PixiJS ghost explore
 * hexes remain clickable while the player chooses a tile slot or skips.
 */

import { useCallback, useMemo } from "react";
import { useOverlay } from "../../contexts/OverlayContext";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
import {
  extractExploreTargets,
  findAction,
} from "../../rust/legalActionUtils";
import {
  ACTION_SKIP_FREE_EXPLORE,
  ACTION_UNDO,
  PENDING_KIND_FREE_EXPLORE,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import "./HexCostReductionOverlay.css";

export interface FreeExploreViewModel {
  readonly isActive: boolean;
  readonly label: string;
  readonly skipAction?: LegalAction;
  readonly undoAction?: LegalAction;
}

export function buildFreeExploreModel(
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): FreeExploreViewModel {
  const isFreeExplorePending = player?.pending?.kind === PENDING_KIND_FREE_EXPLORE;
  const skipAction = isFreeExplorePending
    ? findAction(legalActions, ACTION_SKIP_FREE_EXPLORE)
    : undefined;
  const exploreCount = isFreeExplorePending
    ? extractExploreTargets([...legalActions]).length
    : 0;
  const isActive = isFreeExplorePending && (Boolean(skipAction) || exploreCount > 0);

  return {
    isActive,
    label: player?.pending?.label ?? "Place a map tile anywhere or skip.",
    skipAction,
    undoAction: isActive ? findAction(legalActions, ACTION_UNDO) : undefined,
  };
}

export function FreeExploreOverlay() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const { isOverlayActive, hasDismissiblePanel } = useOverlay();

  const { isActive, label, skipAction, undoAction } = useMemo(
    () => buildFreeExploreModel(player, legalActions),
    [player, legalActions],
  );
  const hud = useTopHudGap(isActive);

  const handleSkip = useCallback(() => {
    if (skipAction) sendAction(skipAction, epoch);
  }, [sendAction, skipAction, epoch]);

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
      data-testid="free-explore-overlay"
    >
      <h2 className="map-prompt__title">Free Explore</h2>
      <p className="map-prompt__note">{label}</p>
      {skipAction && (
        <button
          type="button"
          className="map-prompt__undo"
          onClick={handleSkip}
          data-testid="free-explore-skip-btn"
        >
          Skip Free Explore
        </button>
      )}
      {undoAction && (
        <button
          type="button"
          className="map-prompt__undo"
          onClick={handleUndo}
          data-testid="free-explore-undo-btn"
        >
          <TableGlyph name={TABLE_GLYPH_UNDO} />
          Undo
        </button>
      )}
    </div>
  );
}
