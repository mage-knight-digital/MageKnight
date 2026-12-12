/**
 * Seats heroes in a honeycomb, the way hexes sit on a map tile. The full roster
 * of seven makes exactly one tile: two, three, two.
 */

export interface PlacedHeroHex {
  /** Left edge, in hex widths. */
  readonly x: number;
  /** Top edge, in hex heights. */
  readonly y: number;
}

export interface HeroTileLayout {
  readonly hexes: readonly PlacedHeroHex[];
  /** Overall size, in hex widths and hex heights. */
  readonly across: number;
  readonly down: number;
}

interface HexRow {
  readonly start: number;
  readonly size: number;
}

/** Pointy-top rows overlap by a quarter of a hex. */
const ROW_STEP = 0.75;

function rowsFor(count: number): readonly HexRow[] {
  if (count <= 2) return [{ start: 0, size: count }];
  if (count === 3) return [{ start: 0.5, size: 1 }, { start: 0, size: 2 }];
  if (count === 4) return [{ start: 0, size: 2 }, { start: 0.5, size: 2 }];

  const rows: HexRow[] = [];
  let left = count;
  while (left > 0) {
    const isWide = rows.length % 2 === 1;
    const size = Math.min(left, isWide ? 3 : 2);
    rows.push({ start: isWide ? 0 : 0.5, size });
    left -= size;
  }
  return rows;
}

export function layOutHeroTile(count: number): HeroTileLayout {
  const rows = rowsFor(count);
  const hexes = rows.flatMap(({ start, size }, row) =>
    Array.from({ length: size }, (_, index) => ({ x: start + index, y: row * ROW_STEP }))
  );
  return {
    hexes,
    across: Math.max(...rows.map(({ start, size }) => start + size)),
    down: (rows.length - 1) * ROW_STEP + 1,
  };
}
