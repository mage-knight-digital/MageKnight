/**
 * Lays out an example map for a scenario from the real map tiles.
 *
 * Positions follow the engine's placement rules: a wedge opens north-east and
 * east from the starting coast (`generate_wedge_slots` in mk-engine), an open
 * map rings the starting tile. Which tiles land where is only illustrative;
 * the game shuffles them.
 */

import type { HexCoord } from "@mage-knight/shared";
import type { TileId } from "../../rust/generated/TileId";
import { hexToPixel } from "../GameBoard/pixi/hexMath";

export const MAP_LAYOUT_WEDGE = "wedge" as const;
export const MAP_LAYOUT_OPEN = "open" as const;

/** Tile counts dealt in addition to the starting tile. */
export interface ScenarioMapTiles {
  readonly layout: typeof MAP_LAYOUT_WEDGE | typeof MAP_LAYOUT_OPEN;
  readonly countryside: number;
  readonly core: number;
  readonly cities: number;
}

export interface PlacedMapTile {
  readonly tileId: TileId;
  /** Tile centre, in board pixels. */
  readonly x: number;
  readonly y: number;
}

interface MapSlot {
  readonly coord: HexCoord;
  /** Distance from the starting tile, in tiles. */
  readonly row: number;
  /** Coastline slots can only hold countryside. */
  readonly isCoast: boolean;
}

const STARTING_TILE: TileId = "starting_a";
const COUNTRYSIDE_TILES: readonly TileId[] = [
  "countryside_3",
  "countryside_1",
  "countryside_5",
  "countryside_2",
  "countryside_7",
  "countryside_4",
  "countryside_10",
  "countryside_6",
  "countryside_9",
  "countryside_8",
  "countryside_11",
];
const CORE_TILES: readonly TileId[] = ["core_1", "core_3", "core_2"];
const CITY_TILES: readonly TileId[] = [
  "core_8_red_city",
  "core_5_green_city",
  "core_7_white_city",
  "core_6_blue_city",
];

/** The wedge's two steps, as in `TILE_PLACEMENT_OFFSETS` in mk-types. */
const STEP_NE: HexCoord = { q: 1, r: -3 };
const STEP_E: HexCoord = { q: 3, r: -2 };
/** All six neighbours of a tile, clockwise, completing that same pattern without gaps. */
const RING_STEPS: readonly HexCoord[] = [
  STEP_NE,
  STEP_E,
  { q: 2, r: 1 },
  { q: -1, r: 3 },
  { q: -3, r: 2 },
  { q: -2, r: -1 },
];

function along(a: HexCoord, aSteps: number, b: HexCoord, bSteps: number): HexCoord {
  return { q: a.q * aSteps + b.q * bSteps, r: a.r * aSteps + b.r * bSteps };
}

/** Full rows from the start, with a short last row centred in the wedge. */
function wedgeSlots(count: number): MapSlot[] {
  const slots: MapSlot[] = [];
  for (let row = 1; slots.length < count; row++) {
    const inRow = Math.min(row + 1, count - slots.length);
    const firstColumn = Math.ceil((row + 1 - inRow) / 2);
    for (let column = firstColumn; column < firstColumn + inRow; column++) {
      slots.push({
        coord: along(STEP_NE, row - column, STEP_E, column),
        row,
        isCoast: column === 0 || column === row,
      });
    }
  }
  return slots;
}

/** Complete rings around the start. */
function openSlots(count: number): MapSlot[] {
  const slots: MapSlot[] = [];
  for (let ring = 1; slots.length < count; ring++) {
    for (let side = 0; side < RING_STEPS.length; side++) {
      const from = RING_STEPS[side]!;
      const to = RING_STEPS[(side + 1) % RING_STEPS.length]!;
      for (let step = 0; step < ring && slots.length < count; step++) {
        slots.push({ coord: along(from, ring - step, to, step), row: ring, isCoast: false });
      }
    }
  }
  return slots;
}

/** Picks `count` slots spread evenly over the candidates. */
function spread(candidates: readonly MapSlot[], count: number): MapSlot[] {
  return Array.from(
    { length: Math.min(count, candidates.length) },
    (_, index) => candidates[Math.floor((index * candidates.length) / count)]!
  );
}

export function layOutScenarioMap(tiles: ScenarioMapTiles): PlacedMapTile[] {
  const count = tiles.countryside + tiles.core + tiles.cities;
  const slots = tiles.layout === MAP_LAYOUT_WEDGE ? wedgeSlots(count) : openSlots(count);

  // Core tiles come out last, so they sit inland and furthest from the start.
  const inland = slots.filter((slot) => !slot.isCoast).sort((a, b) => b.row - a.row);
  const coreSlots = inland.slice(0, tiles.core + tiles.cities);
  const citySlots = spread(coreSlots, tiles.cities);

  const supply = {
    city: CITY_TILES.slice(0, tiles.cities),
    core: CORE_TILES.slice(0, tiles.core),
    countryside: COUNTRYSIDE_TILES.slice(0, tiles.countryside),
  };
  const placed: PlacedMapTile[] = [{ tileId: STARTING_TILE, ...hexToPixel({ q: 0, r: 0 }) }];
  for (const slot of slots) {
    const pile = citySlots.includes(slot)
      ? supply.city
      : coreSlots.includes(slot)
        ? supply.core
        : supply.countryside;
    const tileId = pile.shift();
    if (tileId) placed.push({ tileId, ...hexToPixel(slot.coord) });
  }
  return placed;
}
