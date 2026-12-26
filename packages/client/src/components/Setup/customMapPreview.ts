/**
 * Pure custom map validation and synchronous explore-ordered preview builder.
 *
 * Mirrors `mk-engine/src/setup.rs` (`validate_and_apply_custom_map`,
 * `generate_tile_slots`) and `mk-engine/src/example_map.rs` so Beat I updates
 * map previews immediately without an HTTP round-trip.
 */

import {
  MAP_SHAPE_OPEN,
  MAP_SHAPE_OPEN3,
  MAP_SHAPE_OPEN4,
  MAP_SHAPE_OPEN5,
  MAP_SHAPE_PREDEFINED,
  MAP_SHAPE_WEDGE,
  type CustomMapConfig,
  type MapShapeId,
} from "@mage-knight/shared";
import type { HexCoord } from "../../rust/generated/HexCoord";
import type { MapShape } from "../../rust/generated/MapShape";
import type { ScenarioMapDefaults, ScenarioMapTile } from "../../rust/generated/scenarioMaps";
import type { TileId } from "../../rust/generated/TileId";

export interface ResolvedMapSettings {
  readonly mapShape: MapShapeId;
  readonly countrysideTileCount: number;
  readonly coreTileCount: number;
  readonly cityTileCount: number;
}

const NE_OFFSET: HexCoord = { q: 1, r: -3 };
const E_OFFSET: HexCoord = { q: 3, r: -2 };
const SE_OFFSET: HexCoord = { q: 2, r: 1 };
const TOUCHING_TILE_DISTANCE = 3;

const PREVIEW_COUNTRYSIDE_TILES: readonly TileId[] = [
  "countryside_1",
  "countryside_2",
  "countryside_3",
  "countryside_4",
  "countryside_5",
  "countryside_6",
  "countryside_7",
  "countryside_8",
  "countryside_9",
  "countryside_10",
  "countryside_11",
  "countryside_12",
  "countryside_13",
  "countryside_14",
];

const PREVIEW_CORE_TILES: readonly TileId[] = [
  "core_1",
  "core_2",
  "core_3",
  "core_4",
  "core_9",
  "core_10",
];

const PREVIEW_CITY_TILES: readonly TileId[] = [
  "core_8_red_city",
  "core_5_green_city",
  "core_6_blue_city",
  "core_7_white_city",
  "core_volkare",
];

export const CUSTOM_MAP_SHAPE_BUTTON_LABELS: Readonly<Record<MapShapeId, string>> = {
  [MAP_SHAPE_WEDGE]: "Wedge",
  [MAP_SHAPE_OPEN3]: "Open 3",
  [MAP_SHAPE_OPEN4]: "Open 4",
  [MAP_SHAPE_OPEN5]: "Open 5",
};

interface TileSlot {
  readonly key: string;
  readonly coord: HexCoord;
  readonly row: number;
  readonly column: number;
  filled: boolean;
}

export function normalizeMapShapeId(shape: MapShape): MapShapeId | null {
  switch (shape) {
    case MAP_SHAPE_WEDGE:
      return MAP_SHAPE_WEDGE;
    case MAP_SHAPE_OPEN3:
      return MAP_SHAPE_OPEN3;
    case MAP_SHAPE_OPEN4:
      return MAP_SHAPE_OPEN4;
    case MAP_SHAPE_OPEN5:
    case MAP_SHAPE_OPEN:
      return MAP_SHAPE_OPEN5;
    case MAP_SHAPE_PREDEFINED:
      return null;
  }
}

export function defaultSettingsFromScenario(
  defaults: ScenarioMapDefaults
): ResolvedMapSettings {
  return {
    mapShape: normalizeMapShapeId(defaults.mapShape) ?? MAP_SHAPE_WEDGE,
    countrysideTileCount: defaults.countrysideTileCount,
    coreTileCount: defaults.coreTileCount,
    cityTileCount: defaults.cityTileCount,
  };
}

export function minCountrysideForShape(shape: MapShapeId): number {
  return shape === MAP_SHAPE_WEDGE ? 2 : 3;
}

/** Mirror of `mk_engine::setup::max_wedge_core_tiles`. */
export function maxWedgeCoreTiles(countryside: number, maxCoreAndCity: number): number {
  switch (countryside) {
    case 0:
    case 1:
      return 0;
    case 2:
      return 1;
    case 3:
      return 2;
    case 4:
      return 4;
    case 5:
      return 3;
    case 6:
      return 5;
    default:
      return maxCoreAndCity;
  }
}

/** Validate resolved map settings against `SCENARIO_MAP_DEFAULTS` (returns error text or `null`). */
export function validateCustomMapConfig(
  settings: ResolvedMapSettings,
  defaults: ScenarioMapDefaults
): string | null {
  if (!defaults.allowsCustomMap) {
    return "Custom map overrides are not supported for predefined or Volkare scenarios.";
  }
  const { mapShape, countrysideTileCount, coreTileCount, cityTileCount } = settings;
  if (
    !defaults.allowsTileCounts &&
    (countrysideTileCount !== defaults.countrysideTileCount ||
      coreTileCount !== defaults.coreTileCount ||
      cityTileCount !== defaults.cityTileCount)
  ) {
    return "This scenario uses all available tiles; tile counts cannot be changed.";
  }

  const minCountryside = minCountrysideForShape(mapShape);
  if (
    !Number.isInteger(countrysideTileCount) ||
    countrysideTileCount < minCountryside ||
    countrysideTileCount > defaults.maxCountrysideTileCount
  ) {
    return `Countryside tile count must be between ${minCountryside} and ${defaults.maxCountrysideTileCount}.`;
  }
  if (
    !Number.isInteger(coreTileCount) ||
    coreTileCount < defaults.minCoreTileCount ||
    coreTileCount > defaults.maxCoreTileCount
  ) {
    return `Core tile count must be between ${defaults.minCoreTileCount} and ${defaults.maxCoreTileCount}.`;
  }
  if (
    !Number.isInteger(cityTileCount) ||
    cityTileCount < 0 ||
    cityTileCount > defaults.maxCityTileCount
  ) {
    return `City tile count must be between 0 and ${defaults.maxCityTileCount}.`;
  }
  if (defaults.requiresCity && cityTileCount === 0) {
    return "This scenario requires at least 1 city tile.";
  }
  if (mapShape === MAP_SHAPE_WEDGE) {
    const maxCoreAndCity = maxWedgeCoreTiles(
      countrysideTileCount,
      defaults.maxCoreTileCount + defaults.maxCityTileCount
    );
    const total = coreTileCount + cityTileCount;
    if (total > maxCoreAndCity) {
      return `Wedge map with ${countrysideTileCount} countryside tiles supports at most ${maxCoreAndCity} core+city tiles (got ${total}).`;
    }
  }
  return null;
}

/** Emit only the fields differing from scenario defaults, or `undefined` if unmodified. */
export function diffCustomMapConfig(
  settings: ResolvedMapSettings,
  defaults: ScenarioMapDefaults
): CustomMapConfig | undefined {
  const defaultShape = normalizeMapShapeId(defaults.mapShape);
  const mapShape = settings.mapShape !== defaultShape ? settings.mapShape : undefined;
  const countrysideTileCount =
    settings.countrysideTileCount !== defaults.countrysideTileCount
      ? settings.countrysideTileCount
      : undefined;
  const coreTileCount =
    settings.coreTileCount !== defaults.coreTileCount ? settings.coreTileCount : undefined;
  const cityTileCount =
    settings.cityTileCount !== defaults.cityTileCount ? settings.cityTileCount : undefined;

  if (
    mapShape === undefined &&
    countrysideTileCount === undefined &&
    coreTileCount === undefined &&
    cityTileCount === undefined
  ) {
    return undefined;
  }
  return {
    ...(mapShape !== undefined ? { mapShape } : {}),
    ...(countrysideTileCount !== undefined ? { countrysideTileCount } : {}),
    ...(coreTileCount !== undefined ? { coreTileCount } : {}),
    ...(cityTileCount !== undefined ? { cityTileCount } : {}),
  };
}

function coordKey(coord: HexCoord): string {
  return `${coord.q},${coord.r}`;
}

function hexDistance(a: HexCoord, b: HexCoord): number {
  const dq = a.q - b.q;
  const dr = a.r - b.r;
  return Math.max(Math.abs(dq), Math.abs(dr), Math.abs(dq + dr));
}

function isTouching(a: HexCoord, b: HexCoord): boolean {
  return hexDistance(a, b) === TOUCHING_TILE_DISTANCE;
}

function openMapColBounds(shape: MapShapeId): readonly [number, number] | null {
  switch (shape) {
    case MAP_SHAPE_WEDGE:
      return null;
    case MAP_SHAPE_OPEN3:
      return [-1, 1];
    case MAP_SHAPE_OPEN4:
      return [-1, 2];
    case MAP_SHAPE_OPEN5:
      return [-2, 2];
  }
}

function openRowCols(minCol: number, maxCol: number, row: number): number[] {
  const cols: number[] = [];
  for (let col = minCol; col <= maxCol; col++) {
    if (col >= -row && col <= row && (((row + col) % 2) + 2) % 2 === 0) {
      cols.push(col);
    }
  }
  return cols;
}

function generateSlots(shape: MapShapeId, totalTiles: number): TileSlot[] {
  const bounds = openMapColBounds(shape);
  const slots: TileSlot[] = [];

  if (bounds === null) {
    slots.push({ key: "0,0", coord: { q: 0, r: 0 }, row: 0, column: 0, filled: true });
    let maxRow = 0;
    let cumulative = 1;
    while (cumulative < totalTiles) {
      maxRow += 1;
      cumulative += maxRow + 1;
    }
    maxRow += 2;
    for (let row = 1; row <= maxRow; row++) {
      for (let col = 0; col <= row; col++) {
        const neSteps = row - col;
        const eSteps = col;
        const coord: HexCoord = {
          q: NE_OFFSET.q * neSteps + E_OFFSET.q * eSteps,
          r: NE_OFFSET.r * neSteps + E_OFFSET.r * eSteps,
        };
        slots.push({ key: coordKey(coord), coord, row, column: col, filled: false });
      }
    }
    return slots;
  }

  const [minCol, maxCol] = bounds;
  let maxRow = 0;
  let cumulative = openRowCols(minCol, maxCol, 0).length;
  while (cumulative < totalTiles) {
    maxRow += 1;
    cumulative += openRowCols(minCol, maxCol, maxRow).length;
  }
  maxRow += 4;

  for (let row = 0; row <= maxRow; row++) {
    for (const col of openRowCols(minCol, maxCol, row)) {
      const i = -col;
      const j = (row + col) / 2;
      const coord: HexCoord = {
        q: NE_OFFSET.q * i + E_OFFSET.q * j,
        r: NE_OFFSET.r * i + E_OFFSET.r * j,
      };
      slots.push({
        key: coordKey(coord),
        coord,
        row,
        column: col,
        filled: row === 0 && col === 0,
      });
    }
  }
  return slots;
}

function buildRowBounds(slots: readonly TileSlot[]): Map<number, readonly [number, number]> {
  const bounds = new Map<number, [number, number]>();
  for (const slot of slots) {
    const existing = bounds.get(slot.row);
    if (!existing) {
      bounds.set(slot.row, [slot.column, slot.column]);
    } else {
      existing[0] = Math.min(existing[0], slot.column);
      existing[1] = Math.max(existing[1], slot.column);
    }
  }
  return bounds;
}

function isCoastlineSlot(
  slot: TileSlot,
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>
): boolean {
  if (slot.row === 0 || shape !== MAP_SHAPE_WEDGE) {
    return false;
  }
  const [minCol, maxCol] = rowBounds.get(slot.row)!;
  return slot.column === minCol || slot.column === maxCol;
}

function isLegalExploreSlot(
  coord: HexCoord,
  isCore: boolean,
  slot: TileSlot,
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>,
  placed: readonly ScenarioMapTile[]
): boolean {
  if (isCore && isCoastlineSlot(slot, shape, rowBounds)) {
    return false;
  }
  let adjCount = 0;
  for (const other of placed) {
    if (isTouching(other.center, coord)) {
      adjCount += 1;
    }
  }
  if (adjCount === 0) return false;
  if (adjCount >= 2) return true;
  if (isCore) return false;
  if (placed.length === 1) return true;

  for (const adj of placed) {
    if (!isTouching(adj.center, coord)) continue;
    let neighbors = 0;
    for (const other of placed) {
      if (
        (other.center.q !== adj.center.q || other.center.r !== adj.center.r) &&
        isTouching(other.center, adj.center)
      ) {
        neighbors += 1;
        if (neighbors >= 2) return true;
      }
    }
  }
  return false;
}

function tryGreedy(
  freeSlots: readonly TileSlot[],
  deck: readonly { readonly tileId: TileId; readonly isCore: boolean }[],
  initial: readonly ScenarioMapTile[],
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>
): ScenarioMapTile[] | null {
  const remaining = [...freeSlots];
  const placed = [...initial];
  for (const entry of deck) {
    const index = remaining.findIndex((slot) =>
      isLegalExploreSlot(slot.coord, entry.isCore, slot, shape, rowBounds, placed)
    );
    if (index === -1) return null;
    const [slot] = remaining.splice(index, 1);
    placed.push({ tileId: entry.tileId, center: slot!.coord });
  }
  return placed;
}

function backtrack(
  freeSlots: readonly TileSlot[],
  deck: readonly { readonly tileId: TileId; readonly isCore: boolean }[],
  deckIdx: number,
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>,
  used: boolean[],
  placed: ScenarioMapTile[],
  failed: Set<string>
): boolean {
  const entry = deck[deckIdx];
  if (!entry) return true;
  const key = `${deckIdx}:${used.map((u) => (u ? "1" : "0")).join("")}`;
  if (failed.has(key)) return false;

  for (let i = 0; i < freeSlots.length; i++) {
    const slot = freeSlots[i]!;
    if (
      used[i] ||
      !isLegalExploreSlot(slot.coord, entry.isCore, slot, shape, rowBounds, placed)
    ) {
      continue;
    }
    used[i] = true;
    placed.push({ tileId: entry.tileId, center: slot.coord });
    if (backtrack(freeSlots, deck, deckIdx + 1, shape, rowBounds, used, placed, failed)) {
      return true;
    }
    placed.pop();
    used[i] = false;
  }
  failed.add(key);
  return false;
}

/**
 * Compute an explore-ordered preview tile layout matching Rust `example_map`.
 */
export function buildCustomMapPreview(
  shape: MapShapeId,
  countrysideCount: number,
  coreCount: number,
  cityCount: number
): ScenarioMapTile[] {
  const totalTiles = 1 + countrysideCount + coreCount + cityCount;
  const allSlots = generateSlots(shape, totalTiles);
  const slotByKey = new Map(allSlots.map((slot) => [slot.key, slot]));
  const rowBounds = buildRowBounds(allSlots);

  const startingTile: TileId = shape === MAP_SHAPE_WEDGE ? "starting_a" : "starting_b";
  const initialDirs = shape === MAP_SHAPE_WEDGE ? [NE_OFFSET, E_OFFSET] : [NE_OFFSET, E_OFFSET, SE_OFFSET];

  const countryside = PREVIEW_COUNTRYSIDE_TILES.slice(0, countrysideCount);
  const core = [
    ...PREVIEW_CORE_TILES.slice(0, coreCount),
    ...PREVIEW_CITY_TILES.slice(0, cityCount),
  ];

  const placed: ScenarioMapTile[] = [{ tileId: startingTile, center: { q: 0, r: 0 } }];
  let csIndex = 0;
  for (const offset of initialDirs) {
    if (csIndex >= countryside.length) break;
    const tileId = countryside[csIndex++]!;
    placed.push({ tileId, center: offset });
    const slot = slotByKey.get(coordKey(offset));
    if (slot) slot.filled = true;
  }

  const remainingDeck = [
    ...countryside.slice(csIndex).map((tileId) => ({ tileId, isCore: false })),
    ...core.map((tileId) => ({ tileId, isCore: true })),
  ];

  const freeSlots = allSlots
    .filter((slot) => !slot.filled)
    .sort((a, b) => {
      if (a.row !== b.row) return a.row - b.row;
      const [aFirst, aLast] = rowBounds.get(a.row)!;
      const [bFirst, bLast] = rowBounds.get(b.row)!;
      const aDist = Math.abs(2 * a.column - aFirst - aLast);
      const bDist = Math.abs(2 * b.column - bFirst - bLast);
      if (aDist !== bDist) return aDist - bDist;
      return a.column - b.column;
    });

  const greedy = tryGreedy(freeSlots, remainingDeck, placed, shape, rowBounds);
  if (greedy) return greedy;

  const btPlaced = [...placed];
  const used = freeSlots.map(() => false);
  const failed = new Set<string>();
  const solved = backtrack(freeSlots, remainingDeck, 0, shape, rowBounds, used, btPlaced, failed);
  if (!solved) {
    throw new Error(
      `No valid explore-ordered preview layout for ${shape} (countryside=${countrysideCount}, core=${coreCount}, city=${cityCount}).`
    );
  }
  return btPlaced;
}
