import { useCallback, useEffect, useMemo } from "react";
import { formatEntityName } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import {
  ACTION_UNDO,
  PENDING_KIND_TERRAIN_COST_REDUCTION,
  PENDING_PHASE_TERRAIN_COST_REDUCTION,
  type ClientPlayer,
  type LegalAction,
} from "../../rust/types";
import {
  extractTerrainCostReductionOptions,
  findAction,
  type TerrainCostReductionOption,
} from "../../rust/legalActionUtils";
import { isUnhandledEscapeKey } from "../../utils/hotkeys";

export interface TerrainCostReductionViewModel {
  readonly isActive: boolean;
  readonly options: readonly TerrainCostReductionOption[];
  readonly undoAction?: LegalAction;
}

export function buildTerrainCostReductionModel(
  player: ClientPlayer | null,
  legalActions: readonly LegalAction[],
): TerrainCostReductionViewModel {
  const pending = player?.pending;
  const isTerrainPhase =
    pending?.kind === PENDING_KIND_TERRAIN_COST_REDUCTION &&
    pending.phase === PENDING_PHASE_TERRAIN_COST_REDUCTION;
  const options = isTerrainPhase ? extractTerrainCostReductionOptions(legalActions) : [];
  const isActive = isTerrainPhase && options.length > 0;

  return {
    isActive,
    options,
    undoAction: isActive ? findAction(legalActions, ACTION_UNDO) : undefined,
  };
}

export function TerrainCostReductionOverlay() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const { isActive, options, undoAction } = useMemo(
    () => buildTerrainCostReductionModel(player, legalActions),
    [player, legalActions],
  );

  const handleSelect = useCallback(
    (terrain: string) => {
      const option = options.find((entry) => entry.terrain === terrain);
      if (option) sendAction(option.action, epoch);
    },
    [sendAction, options, epoch],
  );

  const handleUndo = useCallback(() => {
    if (undoAction) sendAction(undoAction, epoch);
  }, [sendAction, undoAction, epoch]);

  useEffect(() => {
    if (!isActive || !undoAction) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (isUnhandledEscapeKey(event)) {
        event.preventDefault();
        handleUndo();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isActive, undoAction, handleUndo]);

  if (!isActive) return null;

  return (
    <TableQuestion
      testId="terrain-cost-reduction-overlay"
      phase={PENDING_PHASE_TERRAIN_COST_REDUCTION}
    >
      <ChoicePlates
        question="Which terrain costs less this turn?"
        plates={options.map(({ terrain }) => ({
          id: terrain,
          text: formatEntityName(terrain),
          testId: `terrain-cost-reduction-option-${terrain}`,
        }))}
        onSelect={handleSelect}
        onUndo={undoAction ? handleUndo : undefined}
        undoTestId="terrain-cost-reduction-undo-btn"
      />
    </TableQuestion>
  );
}
