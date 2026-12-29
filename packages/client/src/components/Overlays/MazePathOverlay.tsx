/**
 * MazePathOverlay - non-blocking top banner shown during Maze/Labyrinth
 * pre-combat Move spending so the player can keep playing Move cards from hand.
 */

import { useMemo } from "react";
import { formatEntityName, hexKey } from "@mage-knight/shared";
import { useGame } from "../../hooks/useGame";
import { useMyPlayer } from "../../hooks/useMyPlayer";
import { useTopHudGap } from "../../hooks/useTopHudGap";
import { getTopHudGapBannerStyle } from "../../utils/topGapLayout";
import { extractMazeEntryActions, findAction } from "../../rust/legalActionUtils";
import { ACTION_UNDO } from "../../rust/types";
import { formatMazePathReward, MAZE_PATHS } from "../MazePathSummary";
import { TableGlyph, TABLE_GLYPH_UNDO } from "../TableGlyph";
import "./MazePathOverlay.css";

export function MazePathOverlay() {
  const { state, sendAction, legalActions, epoch } = useGame();
  const player = useMyPlayer();
  const entry = player?.mazeEntry;

  const { pathOptions, abandonAction } = useMemo(
    () => extractMazeEntryActions(legalActions),
    [legalActions],
  );
  const undoAction = findAction(legalActions, ACTION_UNDO);
  const isActive = Boolean(player && entry);
  const hud = useTopHudGap(isActive);

  if (!player || !entry) {
    return null;
  }

  const freshMove = Math.max(0, player.movePoints - entry.baselineMovePoints);
  const siteName = entry.siteType === "labyrinth" ? "Labyrinth" : "Maze";
  const site = state?.map.hexes[hexKey(entry.hexCoord)]?.site;
  const chosenUnit = entry.chosenUnitInstanceId
    ? player.units.find((u) => u.instanceId === entry.chosenUnitInstanceId)
    : undefined;
  const unitNote = chosenUnit
    ? `Unit: ${formatEntityName(chosenUnit.unitId)}`
    : "Entering alone (no unit)";

  return (
    <div className="maze-path-shell">
      <div
        className="map-prompt maze-path-banner"
        style={getTopHudGapBannerStyle(hud)}
        role="region"
        aria-label={`${siteName} path selection`}
      >
        <h2 className="map-prompt__title">
          {siteName}: Spend Move to Choose a Path
        </h2>
        <div className="maze-path__meta">
          Fresh Move: <strong>{freshMove}</strong> • {unitNote}
        </div>
        <div className="maze-path__buttons">
          {MAZE_PATHS.map(({ path, label, cost, baseReward }) => {
            const option = pathOptions.find((opt) => opt.path === path);
            const conquered = Boolean(site?.mazePaths?.[path]);
            const reward = formatMazePathReward(entry.siteType, baseReward);
            return (
              <button
                key={path}
                type="button"
                className={`maze-path__btn${option ? " maze-path__btn--ready" : ""}`}
                disabled={!option}
                onClick={() => option && sendAction(option.action, epoch)}
              >
                <span>{label} ({cost})</span>
                <span>— {conquered ? "Conquered" : reward}</span>
              </button>
            );
          })}
        </div>
        <div className="maze-path__actions">
          {abandonAction && (
            <button
              type="button"
              className="maze-path__btn"
              onClick={() => sendAction(abandonAction, epoch)}
            >
              Abandon Entry
            </button>
          )}
          {undoAction && (
            <button
              type="button"
              className="maze-path__btn"
              onClick={() => sendAction(undoAction, epoch)}
            >
              <TableGlyph name={TABLE_GLYPH_UNDO} /> Undo
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
