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

export interface MapPreviewConstraints {
  /** Columns where City tiles cannot be placed (e.g. Open 4 South col 2 in Life and Death). */
  readonly forbiddenCityColumns?: readonly number[];
}

/** Open 4 southern flank column where Life and Death forbids placing City tiles. */
export const OPEN4_LIFE_AND_DEATH_FORBIDDEN_CITY_COLUMNS: readonly number[] = [2];

export const TILE_STARTING_A: TileId = "starting_a";
const TILE_STARTING_B: TileId = "starting_b";
const TILE_CORE_VOLKARE: TileId = "core_volkare";
const TILE_PREFIX_STARTING = "starting_" as const;
const TILE_PREFIX_COUNTRYSIDE = "countryside_" as const;
const TILE_SUFFIX_CITY = "_city" as const;

/** Exact counter-clockwise rotation that aligns Wedge coastlines symmetrically at ±30° from North. */
export const WEDGE_UPRIGHT_ROTATION_RAD = -Math.atan(Math.sqrt(3) / 5);
export const WEDGE_UPRIGHT_ROTATION_DEG = (WEDGE_UPRIGHT_ROTATION_RAD * 180) / Math.PI;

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

const defaultSettingsCache = new WeakMap<ScenarioMapDefaults, ResolvedMapSettings>();

export function defaultSettingsFromScenario(
  defaults: ScenarioMapDefaults
): ResolvedMapSettings {
  const cached = defaultSettingsCache.get(defaults);
  if (cached) return cached;
  const resolved: ResolvedMapSettings = {
    mapShape: normalizeMapShapeId(defaults.mapShape) ?? MAP_SHAPE_WEDGE,
    countrysideTileCount: defaults.countrysideTileCount,
    coreTileCount: defaults.coreTileCount,
    cityTileCount: defaults.cityTileCount,
  };
  defaultSettingsCache.set(defaults, resolved);
  return resolved;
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
  isCity: boolean,
  slot: TileSlot,
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>,
  placed: readonly ScenarioMapTile[],
  constraints?: MapPreviewConstraints
): boolean {
  if (isCore && isCoastlineSlot(slot, shape, rowBounds)) {
    return false;
  }
  if (isCity && constraints?.forbiddenCityColumns?.includes(slot.column)) {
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

function sortSlotsForCountryside(
  slots: readonly TileSlot[],
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>
): TileSlot[] {
  const openBounds = openMapColBounds(shape);
  const openCenter2 = openBounds ? openBounds[0] + openBounds[1] : 0;

  return [...slots].sort((a, b) => {
    if (a.row !== b.row) return a.row - b.row;

    // On Wedge maps, secure both left & right coastline slots first on incomplete
    // countryside rows so core/city tiles fill the legal interior slots cleanly
    // without pinching Row 3 into an hourglass/chimney.
    if (shape === MAP_SHAPE_WEDGE) {
      const aCoast = isCoastlineSlot(a, shape, rowBounds) ? 0 : 1;
      const bCoast = isCoastlineSlot(b, shape, rowBounds) ? 0 : 1;
      if (aCoast !== bCoast) return aCoast - bCoast;
      const [aFirst, aLast] = rowBounds.get(a.row)!;
      const [bFirst, bLast] = rowBounds.get(b.row)!;
      const aDist = Math.abs(2 * a.column - aFirst - aLast);
      const bDist = Math.abs(2 * b.column - bFirst - bLast);
      if (aDist !== bDist) return aDist - bDist;
      return a.column - b.column;
    }

    const aOff = Math.abs(2 * a.column - openCenter2);
    const bOff = Math.abs(2 * b.column - openCenter2);
    if (aOff !== bOff) return aOff - bOff;
    return a.column - b.column;
  });
}

function sortSlotsForCore(
  slots: readonly TileSlot[],
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>
): TileSlot[] {
  const openBounds = openMapColBounds(shape);
  if (openBounds === null) {
    return [...slots].sort((a, b) => {
      if (a.row !== b.row) return a.row - b.row;
      const [aFirst, aLast] = rowBounds.get(a.row)!;
      const [bFirst, bLast] = rowBounds.get(b.row)!;
      const aDist = Math.abs(2 * a.column - aFirst - aLast);
      const bDist = Math.abs(2 * b.column - bFirst - bLast);
      if (aDist !== bDist) return aDist - bDist;
      return a.column - b.column;
    });
  }

  // On Open 3/4/5 maps, fill Core/City tiles compactly by corridor centerline
  // distance (2 * row + |2 * col - center2|) so frontier cities stay balanced
  // near the spine instead of stranding a lone Red City peninsula on an outer flank.
  const openCenter2 = openBounds[0] + openBounds[1];
  return [...slots].sort((a, b) => {
    const aOff = Math.abs(2 * a.column - openCenter2);
    const bOff = Math.abs(2 * b.column - openCenter2);
    const aDepth = 2 * a.row + aOff;
    const bDepth = 2 * b.row + bOff;
    if (aDepth !== bDepth) return aDepth - bDepth;
    if (aOff !== bOff) return aOff - bOff;
    if (a.row !== b.row) return a.row - b.row;
    return a.column - b.column;
  });
}

function pickNextSlotIndex(
  remaining: readonly TileSlot[],
  entry: { readonly tileId: TileId; readonly isCore: boolean; readonly isCity: boolean },
  remainingCoreCount: number,
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>,
  placed: readonly ScenarioMapTile[],
  constraints?: MapPreviewConstraints
): number {
  const ordered = entry.isCore
    ? sortSlotsForCore(remaining, shape, rowBounds)
    : sortSlotsForCountryside(remaining, shape, rowBounds);

  const legalSlots = ordered.filter((slot) =>
    isLegalExploreSlot(
      slot.coord,
      entry.isCore,
      entry.isCity,
      slot,
      shape,
      rowBounds,
      placed,
      constraints
    )
  );
  if (legalSlots.length === 0) return -1;

  let chosen = legalSlots[0]!;

  // On a Wedge summit row with 3 legal interior slots (e.g. Row 4 cols 1, 2, 3)
  // and exactly 2 Core/City tiles remaining, choose the symmetrical outer wing
  // pair (col 1 & col 3) so twin summit tiles balance symmetrically left-to-right.
  if (shape === MAP_SHAPE_WEDGE && entry.isCore && remainingCoreCount === 2) {
    const minRow = chosen.row;
    const rowLegal = legalSlots
      .filter((slot) => slot.row === minRow)
      .sort((a, b) => a.column - b.column);
    if (rowLegal.length === 3) {
      chosen = rowLegal[0]!;
    }
  } else if (shape === MAP_SHAPE_WEDGE && entry.isCore && remainingCoreCount === 1) {
    const minRow = chosen.row;
    const rowLegal = legalSlots
      .filter((slot) => slot.row === minRow)
      .sort((a, b) => a.column - b.column);
    // If the left wing (col 1) of a 3-slot interior row was just placed, pair it
    // with the matching right wing (col 3) for exact bilateral symmetry.
    const [rowFirst, rowLast] = rowBounds.get(minRow)!;
    if (rowLast - rowFirst === 4 && rowLegal.length === 2) {
      const hasRightWing = rowLegal.find((slot) => slot.column === rowLast - 1);
      const hasCenter = rowLegal.find((slot) => slot.column === rowFirst + 2);
      const leftWingPlaced = !remaining.some(
        (slot) => slot.row === minRow && slot.column === rowFirst + 1
      );
      if (leftWingPlaced && hasRightWing && hasCenter) {
        chosen = hasRightWing;
      }
    }
  }

  return remaining.findIndex((slot) => slot.key === chosen.key);
}

function tryGreedy(
  freeSlots: readonly TileSlot[],
  deck: readonly { readonly tileId: TileId; readonly isCore: boolean; readonly isCity: boolean }[],
  initial: readonly ScenarioMapTile[],
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>,
  constraints?: MapPreviewConstraints
): ScenarioMapTile[] | null {
  const remaining = [...freeSlots];
  const placed = [...initial];
  let remainingCoreCount = deck.filter((entry) => entry.isCore).length;

  for (const entry of deck) {
    const index = pickNextSlotIndex(
      remaining,
      entry,
      remainingCoreCount,
      shape,
      rowBounds,
      placed,
      constraints
    );
    if (index === -1) return null;
    const [slot] = remaining.splice(index, 1);
    placed.push({ tileId: entry.tileId, center: slot!.coord });
    if (entry.isCore) {
      remainingCoreCount -= 1;
    }
  }
  return placed;
}

function backtrack(
  countrysideSlots: readonly TileSlot[],
  coreSlots: readonly TileSlot[],
  slotIndexByKey: ReadonlyMap<string, number>,
  deck: readonly { readonly tileId: TileId; readonly isCore: boolean; readonly isCity: boolean }[],
  deckIdx: number,
  shape: MapShapeId,
  rowBounds: Map<number, readonly [number, number]>,
  used: boolean[],
  placed: ScenarioMapTile[],
  failed: Set<string>,
  constraints?: MapPreviewConstraints
): boolean {
  const entry = deck[deckIdx];
  if (!entry) return true;
  const key = `${deckIdx}:${used.map((u) => (u ? "1" : "0")).join("")}`;
  if (failed.has(key)) return false;

  const candidates = entry.isCore ? coreSlots : countrysideSlots;
  for (const slot of candidates) {
    const idx = slotIndexByKey.get(slot.key)!;
    if (
      used[idx] ||
      !isLegalExploreSlot(
        slot.coord,
        entry.isCore,
        entry.isCity,
        slot,
        shape,
        rowBounds,
        placed,
        constraints
      )
    ) {
      continue;
    }
    used[idx] = true;
    placed.push({ tileId: entry.tileId, center: slot.coord });
    if (
      backtrack(
        countrysideSlots,
        coreSlots,
        slotIndexByKey,
        deck,
        deckIdx + 1,
        shape,
        rowBounds,
        used,
        placed,
        failed,
        constraints
      )
    ) {
      return true;
    }
    placed.pop();
    used[idx] = false;
  }
  failed.add(key);
  return false;
}

export function isCityTileId(tileId: TileId): boolean {
  return tileId.includes(TILE_SUFFIX_CITY) || tileId === TILE_CORE_VOLKARE;
}

export function isStartingTileId(tileId: TileId): boolean {
  return tileId.startsWith(TILE_PREFIX_STARTING);
}

export function isCountrysideTileId(tileId: TileId): boolean {
  return tileId.startsWith(TILE_PREFIX_COUNTRYSIDE);
}

/**
 * Compute a symmetrical, explore-legal preview tile layout from explicit tile IDs.
 */
export function buildCanonicalMapPreview(
  shape: MapShapeId,
  countrysideTiles: readonly TileId[],
  coreTiles: readonly TileId[],
  startingTileOverride?: TileId,
  constraints?: MapPreviewConstraints
): ScenarioMapTile[] {
  const totalTiles = 1 + countrysideTiles.length + coreTiles.length;
  const allSlots = generateSlots(shape, totalTiles);
  const slotByKey = new Map(allSlots.map((slot) => [slot.key, slot]));
  const rowBounds = buildRowBounds(allSlots);

  const startingTile: TileId =
    startingTileOverride ?? (shape === MAP_SHAPE_WEDGE ? TILE_STARTING_A : TILE_STARTING_B);
  const initialDirs =
    shape === MAP_SHAPE_WEDGE ? [NE_OFFSET, E_OFFSET] : [NE_OFFSET, E_OFFSET, SE_OFFSET];

  const placed: ScenarioMapTile[] = [{ tileId: startingTile, center: { q: 0, r: 0 } }];
  let csIndex = 0;
  for (const offset of initialDirs) {
    if (csIndex >= countrysideTiles.length) break;
    const tileId = countrysideTiles[csIndex++]!;
    placed.push({ tileId, center: offset });
    const slot = slotByKey.get(coordKey(offset));
    if (slot) slot.filled = true;
  }

  const remainingDeck = [
    ...countrysideTiles.slice(csIndex).map((tileId) => ({
      tileId,
      isCore: false,
      isCity: false,
    })),
    ...coreTiles.map((tileId) => ({
      tileId,
      isCore: true,
      isCity: isCityTileId(tileId),
    })),
  ];

  const freeSlots = allSlots.filter((slot) => !slot.filled);
  const greedy = tryGreedy(freeSlots, remainingDeck, placed, shape, rowBounds, constraints);
  if (greedy) return greedy;

  const countrysideSlots = sortSlotsForCountryside(freeSlots, shape, rowBounds);
  const coreSlots = sortSlotsForCore(freeSlots, shape, rowBounds);
  const slotIndexByKey = new Map(freeSlots.map((slot, index) => [slot.key, index]));

  const btPlaced = [...placed];
  const used = freeSlots.map(() => false);
  const failed = new Set<string>();
  const solved = backtrack(
    countrysideSlots,
    coreSlots,
    slotIndexByKey,
    remainingDeck,
    0,
    shape,
    rowBounds,
    used,
    btPlaced,
    failed,
    constraints
  );
  if (!solved) {
    throw new Error(
      `No valid explore-ordered preview layout for ${shape} (countryside=${countrysideTiles.length}, core+city=${coreTiles.length}).`
    );
  }
  return btPlaced;
}

/**
 * Re-lay out an engine scenario's exact tile IDs onto canonical symmetrical Wedge
 * or compact Open preview slots while preserving scenario-specific city colors.
 */
export function buildCanonicalScenarioPreview(
  shape: MapShapeId,
  scenarioTiles: readonly ScenarioMapTile[],
  constraints?: MapPreviewConstraints
): ScenarioMapTile[] {
  const starting = scenarioTiles.find((t) => isStartingTileId(t.tileId))?.tileId;
  const countryside = scenarioTiles
    .filter((t) => isCountrysideTileId(t.tileId))
    .map((t) => t.tileId);
  const coreAndCities = scenarioTiles
    .filter((t) => !isStartingTileId(t.tileId) && !isCountrysideTileId(t.tileId))
    .map((t) => t.tileId);
  return buildCanonicalMapPreview(shape, countryside, coreAndCities, starting, constraints);
}

/**
 * Compute an explore-ordered preview tile layout for custom map settings.
 */
export function buildCustomMapPreview(
  shape: MapShapeId,
  countrysideCount: number,
  coreCount: number,
  cityCount: number,
  constraints?: MapPreviewConstraints
): ScenarioMapTile[] {
  const countryside = PREVIEW_COUNTRYSIDE_TILES.slice(0, countrysideCount);
  const core = [
    ...PREVIEW_CORE_TILES.slice(0, coreCount),
    ...PREVIEW_CITY_TILES.slice(0, cityCount),
  ];
  return buildCanonicalMapPreview(shape, countryside, core, undefined, constraints);
}

/**
 * Compute subtle unfilled terminal/boundary slots to draw as cartographic ghost
 * 7-hex silhouettes behind the placed preview tiles.
 */
export function getPreviewGhostSlots(
  shape: MapShapeId,
  placedTiles: readonly ScenarioMapTile[]
): readonly HexCoord[] {
  if (placedTiles.length === 0) return [];
  const allSlots = generateSlots(shape, placedTiles.length + 6);
  const rowBounds = buildRowBounds(allSlots);
  const placedKeys = new Set(placedTiles.map((tile) => coordKey(tile.center)));

  let maxPlacedRow = 0;
  for (const slot of allSlots) {
    if (placedKeys.has(slot.key) && slot.row > maxPlacedRow) {
      maxPlacedRow = slot.row;
    }
  }
  if (maxPlacedRow === 0) return [];

  if (shape === MAP_SHAPE_WEDGE) {
    const ghosts: HexCoord[] = [];
    for (const slot of allSlots) {
      if (slot.row === 0 || slot.row > maxPlacedRow || placedKeys.has(slot.key)) continue;
      // On the terminal row, show unfilled interior slots (never wider unplaced coastlines
      // that would artificially expand the framed Wedge width).
      if (slot.row === maxPlacedRow && isCoastlineSlot(slot, shape, rowBounds)) continue;
      if (placedTiles.some((tile) => isTouching(tile.center, slot.coord))) {
        ghosts.push(slot.coord);
      }
    }
    return ghosts;
  }

  // Open 3/4/5: show unfilled corridor slots on the frontier rows that touch placed tiles
  const minFrontierRow = Math.max(1, maxPlacedRow - 1);
  return allSlots
    .filter(
      (slot) =>
        slot.row >= minFrontierRow &&
        slot.row <= maxPlacedRow &&
        !placedKeys.has(slot.key) &&
        placedTiles.some((tile) => isTouching(tile.center, slot.coord))
    )
    .map((slot) => slot.coord);
}

/**
 * Compute start & end hex-coord rays for Wedge coastline rails or Open corridor rails.
 */
export function getPreviewBoundaryRays(
  shape: MapShapeId,
  placedTiles: readonly ScenarioMapTile[]
): readonly {
  readonly from: HexCoord;
  readonly to: HexCoord;
  readonly side: "left" | "right";
}[] {
  if (placedTiles.length === 0) return [];
  const allSlots = generateSlots(shape, placedTiles.length + 6);
  const placedKeys = new Set(placedTiles.map((tile) => coordKey(tile.center)));

  let maxPlacedRow = 1;
  for (const slot of allSlots) {
    if (placedKeys.has(slot.key) && slot.row > maxPlacedRow) {
      maxPlacedRow = slot.row;
    }
  }

  if (shape === MAP_SHAPE_WEDGE) {
    const reach = Math.max(2, maxPlacedRow);
    return [
      {
        from: { q: 0, r: 0 },
        to: { q: NE_OFFSET.q * reach, r: NE_OFFSET.r * reach },
        side: "left",
      },
      {
        from: { q: 0, r: 0 },
        to: { q: E_OFFSET.q * reach, r: E_OFFSET.r * reach },
        side: "right",
      },
    ];
  }

  const bounds = openMapColBounds(shape);
  if (!bounds) return [];
  const [minCol, maxCol] = bounds;

  const leftSlots = allSlots.filter((s) => s.column === minCol && s.row <= maxPlacedRow + 1);
  const rightSlots = allSlots.filter((s) => s.column === maxCol && s.row <= maxPlacedRow + 1);
  const rays: { readonly from: HexCoord; readonly to: HexCoord; readonly side: "left" | "right" }[] =
    [];

  if (leftSlots.length >= 2) {
    rays.push({
      from: leftSlots[0]!.coord,
      to: leftSlots[leftSlots.length - 1]!.coord,
      side: "left",
    });
  }
  if (rightSlots.length >= 2) {
    rays.push({
      from: rightSlots[0]!.coord,
      to: rightSlots[rightSlots.length - 1]!.coord,
      side: "right",
    });
  }
  return rays;
}
