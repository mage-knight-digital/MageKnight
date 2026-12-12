import { useCallback, useMemo } from "react";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { ChoicePlates } from "../ChoicePlates";
import { TableQuestion } from "../TableQuestion";
import { actionData, isAction } from "../../rust/types";
import { findAction } from "../../rust/legalActionUtils";

const PENDING_KIND_TERRAIN_COST_REDUCTION = "terrain_cost_reduction";
const ACTION_RESOLVE_TERRAIN_COST_REDUCTION = "ResolveTerrainCostReduction";
const ACTION_UNDO = "Undo";

const TERRAIN_LABELS: Record<string, string> = {
  plains: "Plains",
  hills: "Hills",
  forest: "Forest",
  wasteland: "Wasteland",
  desert: "Desert",
  swamp: "Swamp",
  lake: "Lake",
  mountain: "Mountain",
};

export function TerrainCostReductionOverlay() {
  const { sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();

  const isActive = player?.pending?.kind === PENDING_KIND_TERRAIN_COST_REDUCTION;

  const terrainActions = useMemo(
    () =>
      isActive
        ? legalActions
            .filter((action) => isAction(action, ACTION_RESOLVE_TERRAIN_COST_REDUCTION))
            .map((action) => ({ action, terrain: String(actionData(action)?.["terrain"]) }))
        : [],
    [isActive, legalActions]
  );
  const undoAction = findAction(legalActions, ACTION_UNDO);

  const handleSelect = useCallback(
    (terrain: string) => {
      const option = terrainActions.find((entry) => entry.terrain === terrain);
      if (option) sendAction(option.action, epoch);
    },
    [sendAction, terrainActions, epoch]
  );

  if (terrainActions.length === 0) return null;

  return (
    <TableQuestion>
      <ChoicePlates
        question="Which terrain costs less this turn?"
        plates={terrainActions.map(({ terrain }) => ({ id: terrain, text: TERRAIN_LABELS[terrain] ?? terrain }))}
        onSelect={handleSelect}
        onUndo={undoAction ? () => sendAction(undoAction, epoch) : undefined}
      />
    </TableQuestion>
  );
}
