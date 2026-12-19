/**
 * Builds the 3-step exploration camera cinematic sequence.
 *
 * Ownership invariant: pure sequence factory; delegates camera motion to
 * `centerAndApplyCamera` and post-pan flip scheduling to `onComplete`.
 */

import type { CinematicSequence } from "../../../contexts/CinematicContext";
import {
  HEX_OUTLINE_DURATION_MS,
  TILE_RISE_DURATION_MS,
  TILE_SLAM_DURATION_MS,
} from "../pixi/particles";
import type { PixelPosition } from "../pixi/types";

const CAMERA_PAN_DURATION_MS = 600;
const ENEMY_DROP_ESTIMATE_MS = 400;
const TRACER_DURATION_MS = HEX_OUTLINE_DURATION_MS + 240 + 100;
const TILE_DROP_DURATION_MS = TILE_RISE_DURATION_MS + TILE_SLAM_DURATION_MS + 200;
const EXPLORATION_TOTAL_DURATION_MS =
  TRACER_DURATION_MS + TILE_DROP_DURATION_MS + ENEMY_DROP_ESTIMATE_MS;

export const EXPLORATION_FLIP_DELAY_MS = 200;

export interface CreateExplorationCinematicParams {
  tileId: string | null | undefined;
  newTilePosition: PixelPosition | null;
  heroPixelPosition: PixelPosition | null;
  centerAndApplyCamera: (worldPos: PixelPosition, instant?: boolean) => void;
  onComplete: () => void;
}

export function createExplorationCinematic({
  tileId,
  newTilePosition,
  heroPixelPosition,
  centerAndApplyCamera,
  onComplete,
}: CreateExplorationCinematicParams): CinematicSequence {
  return {
    id: "exploration",
    name: `Explore tile ${tileId}`,
    steps: [
      {
        id: "pan-to-tile",
        description: "Pan camera to new tile",
        duration: newTilePosition ? CAMERA_PAN_DURATION_MS : 0,
        execute: () => {
          if (newTilePosition) {
            centerAndApplyCamera(newTilePosition, false);
          }
        },
      },
      {
        id: "tile-animation",
        description: "Tile reveal animation (tracer + drop + enemies)",
        duration: EXPLORATION_TOTAL_DURATION_MS,
        execute: () => {},
      },
      {
        id: "pan-to-hero",
        description: "Pan camera back to hero",
        duration: heroPixelPosition ? CAMERA_PAN_DURATION_MS : 0,
        execute: () => {
          if (heroPixelPosition) {
            centerAndApplyCamera(heroPixelPosition, false);
          }
        },
      },
    ],
    onComplete,
  };
}
