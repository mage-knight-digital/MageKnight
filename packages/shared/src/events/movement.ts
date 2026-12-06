/**
 * Movement Events
 *
 * Events related to player movement and map exploration. Movement is a core
 * mechanic that drives exploration and triggers combat.
 *
 * @module events/movement
 *
 * @example Movement Flow
 * ```
 * PLAYER_MOVED (to new hex)
 *   └─► If hex at edge of revealed map:
 *         └─► TILE_REVEALED (sees enemy tokens on fortified sites)
 *         └─► TILE_EXPLORED (new tile placed, hexes added)
 *   └─► If hex has rampaging enemies:
 *         └─► COMBAT_TRIGGERED
 *   └─► If moving onto fortified site:
 *         └─► ENEMIES_REVEALED
 *         └─► COMBAT_TRIGGERED
 * ```
 */

import type { HexCoord } from "../hex.js";

// ============================================================================
// PLAYER_MOVED
// ============================================================================

/**
 * Event type constant for player movement.
 * @see PlayerMovedEvent
 */
export const PLAYER_MOVED = "PLAYER_MOVED" as const;

/**
 * Emitted when a player moves to a new hex.
 *
 * Movement costs move points based on terrain and may trigger exploration
 * or combat.
 *
 * @remarks
 * - Movement requires sufficient move points
 * - Terrain affects movement cost (e.g., forest costs 3, plains costs 2)
 * - Moving onto certain hexes triggers mandatory combat
 * - Can be undone if no irreversible action occurred after
 * - Triggers: MOVE_ACTION
 *
 * @example
 * ```typescript
 * if (event.type === PLAYER_MOVED) {
 *   animatePlayerMove(event.playerId, event.from, event.to);
 *   revealAdjacentHexes(event.to);
 * }
 * ```
 */
export interface PlayerMovedEvent {
  readonly type: typeof PLAYER_MOVED;
  /** ID of the moving player */
  readonly playerId: string;
  /** Starting hex coordinate */
  readonly from: HexCoord;
  /** Destination hex coordinate */
  readonly to: HexCoord;
}

// ============================================================================
// TILE_REVEALED
// ============================================================================

/**
 * Event type constant for tile revelation.
 * @see TileRevealedEvent
 */
export const TILE_REVEALED = "TILE_REVEALED" as const;

/**
 * Emitted when a map tile is revealed but not yet placed.
 *
 * This occurs when a player moves adjacent to an unexplored tile.
 * The tile becomes visible but its exact orientation is not yet determined.
 *
 * @remarks
 * - Reveals enemy tokens on fortified sites within the tile
 * - Tile is not yet placed on the map
 * - Player may choose whether to explore (place the tile)
 * - Creates an undo checkpoint (irreversible)
 *
 * @example
 * ```typescript
 * if (event.type === TILE_REVEALED) {
 *   showTilePreview(event.tileId, event.position);
 *   promptForExploration();
 * }
 * ```
 */
export interface TileRevealedEvent {
  readonly type: typeof TILE_REVEALED;
  /** ID of the player who revealed the tile */
  readonly playerId: string;
  /** Position where the tile was revealed */
  readonly position: HexCoord;
  /** ID of the tile that was revealed */
  readonly tileId: string;
}

// ============================================================================
// TILE_EXPLORED
// ============================================================================

/**
 * Event type constant for tile exploration.
 * @see TileExploredEvent
 */
export const TILE_EXPLORED = "TILE_EXPLORED" as const;

/**
 * Emitted when a tile is placed on the map during exploration.
 *
 * The tile is now part of the game board and its hexes can be entered.
 *
 * @remarks
 * - Tile is placed with a specific rotation (0-5)
 * - newHexes lists all hex coordinates added to the map
 * - Creates an undo checkpoint (irreversible - RNG involved)
 * - May trigger combat if player ends on rampaging enemy
 *
 * @example
 * ```typescript
 * if (event.type === TILE_EXPLORED) {
 *   placeTileOnMap(event.tileId, event.position, event.rotation);
 *   addNewHexesToMap(event.newHexes);
 *   setUndoCheckpoint();
 * }
 * ```
 */
export interface TileExploredEvent {
  readonly type: typeof TILE_EXPLORED;
  /** ID of the exploring player */
  readonly playerId: string;
  /** ID of the placed tile */
  readonly tileId: string;
  /** Position where the tile was placed */
  readonly position: HexCoord;
  /** Rotation of the tile (0-5, representing 60-degree increments) */
  readonly rotation: number;
  /** All hex coordinates added to the map by this tile */
  readonly newHexes: readonly HexCoord[];
}

// ============================================================================
// TYPE GUARDS
// ============================================================================
