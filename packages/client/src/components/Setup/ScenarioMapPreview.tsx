/** The engine's example map for a scenario, drawn from the real map tiles. */

import { useMemo, type ReactNode } from "react";
import { getTileImageUrl } from "../../assets/assetPaths";
import { UI_ART } from "../../assets/ui";
import type { ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import { hexToPixel } from "../GameBoard/pixi/hexMath";
import { TILE_HEIGHT, TILE_WIDTH } from "../GameBoard/pixi/types";

/** Small maps stay small: the frame never zooms in past a full solo map. */
const MIN_FRAME_WIDTH = TILE_WIDTH * 3.1;
const MIN_FRAME_HEIGHT = TILE_HEIGHT * 4.6;

export function ScenarioMapPreview({
  tiles,
  children,
}: {
  readonly tiles: readonly ScenarioMapTile[];
  readonly children?: ReactNode;
}) {
  const placed = useMemo(
    () => tiles.map(({ tileId, center }) => ({ tileId, ...hexToPixel(center) })),
    [tiles]
  );

  const left = Math.min(...placed.map((tile) => tile.x)) - TILE_WIDTH / 2;
  const right = Math.max(...placed.map((tile) => tile.x)) + TILE_WIDTH / 2;
  const top = Math.min(...placed.map((tile) => tile.y)) - TILE_HEIGHT / 2;
  const bottom = Math.max(...placed.map((tile) => tile.y)) + TILE_HEIGHT / 2;
  const width = Math.max(right - left, MIN_FRAME_WIDTH);
  const height = Math.max(bottom - top, MIN_FRAME_HEIGHT);

  return (
    <div className="setup-adventure__map-frame">
      <img
        className="setup-adventure__compass"
        src={UI_ART.brassCompassRose}
        alt=""
        aria-hidden="true"
      />
      <svg
        className="setup-adventure__map"
        viewBox={`${left} ${bottom - height} ${width} ${height}`}
        preserveAspectRatio="xMidYMid meet"
        aria-hidden="true"
      >
        {placed.map((tile) => (
          <image
            key={tile.tileId}
            href={getTileImageUrl(tile.tileId)}
            x={tile.x - TILE_WIDTH / 2}
            y={tile.y - TILE_HEIGHT / 2}
            width={TILE_WIDTH}
            height={TILE_HEIGHT}
          />
        ))}
      </svg>
      {children}
    </div>
  );
}
