//! Hex coordinate types using axial coordinates (q, r).

use serde::{Deserialize, Serialize};

/// Axial hex coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct HexCoord {
    pub q: i32,
    pub r: i32,
}

impl HexCoord {
    pub const fn new(q: i32, r: i32) -> Self {
        Self { q, r }
    }

    /// Cube coordinate `s` (derived: s = -q - r).
    pub const fn s(self) -> i32 {
        -self.q - self.r
    }

    /// Hex distance between two coordinates.
    pub fn distance(self, other: Self) -> u32 {
        let dq = (self.q - other.q).unsigned_abs();
        let dr = (self.r - other.r).unsigned_abs();
        let ds = (self.s() - other.s()).unsigned_abs();
        dq.max(dr).max(ds)
    }

    /// Get the neighbor in a given direction.
    pub fn neighbor(self, dir: HexDirection) -> Self {
        let (dq, dr) = dir.offset();
        Self {
            q: self.q + dq,
            r: self.r + dr,
        }
    }

    /// Get all 6 neighbors.
    pub fn neighbors(self) -> [Self; 6] {
        HexDirection::ALL.map(|dir| self.neighbor(dir))
    }

    /// Get all hexes within distance 2 (neighbors + neighbors-of-neighbors), deduplicated.
    /// Returns up to 18 hexes (excludes self).
    pub fn hexes_within_distance_2(self) -> Vec<Self> {
        let mut result = Vec::with_capacity(18);
        let mut seen = std::collections::HashSet::with_capacity(19);
        seen.insert((self.q, self.r));

        for n1 in &self.neighbors() {
            if seen.insert((n1.q, n1.r)) {
                result.push(*n1);
            }
            for n2 in &n1.neighbors() {
                if seen.insert((n2.q, n2.r)) {
                    result.push(*n2);
                }
            }
        }
        result
    }

    /// String key for use in hash maps (matches TS `hexKey`).
    pub fn key(self) -> String {
        format!("{},{}", self.q, self.r)
    }
}

/// Rotate a local hex offset clockwise by `rotation` 60° steps (`rotation % 6`),
/// matching `HexDirection::ALL` (`[NE, E, SE, SW, W, NW]`) and PixiJS y-down coordinates.
pub const fn rotate_hex_offset(offset: HexCoord, rotation: u8) -> HexCoord {
    match rotation % 6 {
        0 => offset,
        1 => HexCoord::new(-offset.r, offset.q + offset.r),
        2 => HexCoord::new(-offset.q - offset.r, offset.q),
        3 => HexCoord::new(-offset.q, -offset.r),
        4 => HexCoord::new(offset.r, -offset.q - offset.r),
        5 => HexCoord::new(offset.q + offset.r, -offset.q),
        _ => unreachable!(),
    }
}

impl std::fmt::Display for HexCoord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({},{})", self.q, self.r)
    }
}

/// Undirected edge between two hex coordinates, canonicalized so `a <= b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct HexEdge {
    pub a: HexCoord,
    pub b: HexCoord,
}

impl HexEdge {
    /// Construct a canonicalized edge with `a <= b` so `(A, B)` and `(B, A)` are equal.
    pub fn new(c1: HexCoord, c2: HexCoord) -> Self {
        if c1 <= c2 {
            Self { a: c1, b: c2 }
        } else {
            Self { a: c2, b: c1 }
        }
    }
}

/// Hex direction (flat-top orientation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HexDirection {
    NE,
    E,
    SE,
    SW,
    W,
    NW,
}

impl HexDirection {
    pub const ALL: [Self; 6] = [Self::NE, Self::E, Self::SE, Self::SW, Self::W, Self::NW];

    /// Axial offset (dq, dr) for this direction.
    pub const fn offset(self) -> (i32, i32) {
        match self {
            Self::NE => (1, -1),
            Self::E => (1, 0),
            Self::SE => (0, 1),
            Self::SW => (-1, 1),
            Self::W => (-1, 0),
            Self::NW => (0, -1),
        }
    }
}

/// Direction-specific offsets for tile placement.
/// These position tile centers on the consistent `(1, -3)` / `(3, -2)` flower lattice
/// so adjacent tiles connect with exactly 3 hex pairs and tile the plane with no holes.
pub const TILE_PLACEMENT_OFFSETS: [(HexDirection, HexCoord); 6] = [
    (HexDirection::E, HexCoord::new(3, -2)),
    (HexDirection::NE, HexCoord::new(1, -3)),
    (HexDirection::NW, HexCoord::new(-2, -1)),
    (HexDirection::W, HexCoord::new(-3, 2)),
    (HexDirection::SW, HexCoord::new(-1, 3)),
    (HexDirection::SE, HexCoord::new(2, 1)),
];

/// Offsets for the 7 hexes that make up a tile (flower pattern).
pub const TILE_HEX_OFFSETS: [HexCoord; 7] = [
    HexCoord::new(0, 0), // center
    HexCoord::new(1, -1),
    HexCoord::new(1, 0),
    HexCoord::new(0, 1),
    HexCoord::new(-1, 1),
    HexCoord::new(-1, 0),
    HexCoord::new(0, -1),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_distance() {
        let a = HexCoord::new(0, 0);
        let b = HexCoord::new(2, -1);
        assert_eq!(a.distance(b), 2);
    }

    #[test]
    fn hex_neighbor() {
        let origin = HexCoord::new(0, 0);
        assert_eq!(origin.neighbor(HexDirection::E), HexCoord::new(1, 0));
        assert_eq!(origin.neighbor(HexDirection::NE), HexCoord::new(1, -1));
        assert_eq!(origin.neighbor(HexDirection::SW), HexCoord::new(-1, 1));
    }

    #[test]
    fn hex_key_format() {
        assert_eq!(HexCoord::new(3, -2).key(), "3,-2");
    }

    #[test]
    fn all_neighbors_count() {
        let origin = HexCoord::new(0, 0);
        let neighbors = origin.neighbors();
        assert_eq!(neighbors.len(), 6);
        // All should be distance 1
        for n in &neighbors {
            assert_eq!(origin.distance(*n), 1);
        }
    }

    #[test]
    fn hexes_within_distance_2_count_and_range() {
        let origin = HexCoord::new(0, 0);
        let hexes = origin.hexes_within_distance_2();
        // Distance 1: 6 hexes, Distance 2: 12 hexes = 18 total (excluding self)
        assert_eq!(hexes.len(), 18);
        // All should be within distance 2
        for h in &hexes {
            let d = origin.distance(*h);
            assert!(d >= 1 && d <= 2, "Hex {:?} has distance {}", h, d);
        }
        // Self should not be included
        assert!(!hexes.contains(&origin));
    }

    #[test]
    fn tile_placement_offsets_tile_plane_without_overlaps_or_holes() {
        use std::collections::BTreeSet;

        let mut all_hexes: BTreeSet<(i32, i32)> = BTreeSet::new();
        // Origin tile (7 hexes)
        for off in TILE_HEX_OFFSETS {
            assert!(all_hexes.insert((off.q, off.r)));
        }

        // All 6 neighbors around origin must add 6 * 7 = 42 non-overlapping hexes
        for (dir, center) in TILE_PLACEMENT_OFFSETS {
            for off in TILE_HEX_OFFSETS {
                let h = (center.q + off.q, center.r + off.r);
                assert!(
                    all_hexes.insert(h),
                    "Direction {dir:?} center {center} overlaps existing hex ({}, {})",
                    h.0,
                    h.1
                );
            }
        }
        assert_eq!(all_hexes.len(), 7 * 7);

        // No 1-hex holes: every neighbor of any hex in the origin tile must be in all_hexes,
        // and consecutive neighbor tiles around origin must share 3 adjacent hex pairs.
        let ordered = [
            HexDirection::NE,
            HexDirection::E,
            HexDirection::SE,
            HexDirection::SW,
            HexDirection::W,
            HexDirection::NW,
        ];
        let offset_for = |d: HexDirection| {
            TILE_PLACEMENT_OFFSETS
                .iter()
                .find(|(dir, _)| *dir == d)
                .unwrap()
                .1
        };
        for i in 0..ordered.len() {
            let c1 = offset_for(ordered[i]);
            let c2 = offset_for(ordered[(i + 1) % ordered.len()]);
            let mut adj_pairs = 0;
            for o1 in TILE_HEX_OFFSETS {
                let h1 = HexCoord::new(c1.q + o1.q, c1.r + o1.r);
                for o2 in TILE_HEX_OFFSETS {
                    let h2 = HexCoord::new(c2.q + o2.q, c2.r + o2.r);
                    if h1.distance(h2) == 1 {
                        adj_pairs += 1;
                    }
                }
            }
            assert_eq!(
                adj_pairs, 3,
                "Consecutive neighbors {:?} and {:?} must touch in 3 hex pairs (no holes)",
                ordered[i],
                ordered[(i + 1) % ordered.len()]
            );
        }
    }

    #[test]
    fn rotate_hex_offset_preserves_origin_and_steps_clockwise() {
        let origin = HexCoord::new(0, 0);
        for r in 0..12 {
            assert_eq!(rotate_hex_offset(origin, r), origin);
        }

        // TILE_HEX_OFFSETS[1..=6] matches HexDirection::ALL clockwise ring [NE, E, SE, SW, W, NW]
        for (start_idx, &start_offset) in TILE_HEX_OFFSETS[1..].iter().enumerate() {
            let (dq, dr) = HexDirection::ALL[start_idx].offset();
            assert_eq!(start_offset, HexCoord::new(dq, dr));

            for step in 0..=5u8 {
                let expected_idx = (start_idx + step as usize) % 6;
                let (eq, er) = HexDirection::ALL[expected_idx].offset();
                let expected = HexCoord::new(eq, er);
                assert_eq!(rotate_hex_offset(start_offset, step), expected);
                // Normalization for rotation >= 6
                assert_eq!(rotate_hex_offset(start_offset, step + 6), expected);
                assert_eq!(rotate_hex_offset(start_offset, step + 12), expected);
            }
        }
    }

    #[test]
    fn hex_edge_canonicalizes_order() {
        let a = HexCoord::new(1, -2);
        let b = HexCoord::new(1, -1);
        let e1 = HexEdge::new(a, b);
        let e2 = HexEdge::new(b, a);
        assert_eq!(e1, e2);
        assert_eq!(e1.a, a);
        assert_eq!(e1.b, b);

        let c = HexCoord::new(2, -2);
        let e3 = HexEdge::new(c, b);
        assert_eq!(e3, HexEdge::new(b, c));
        assert!(e3.a <= e3.b);
    }
}
