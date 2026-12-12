//! Hex coordinate types using axial coordinates (q, r).

use serde::{Deserialize, Serialize};

/// Axial hex coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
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

impl std::fmt::Display for HexCoord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({},{})", self.q, self.r)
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
/// These position tile centers so they connect with exactly 3 adjacent hex pairs.
///
/// A 7-hex tile can be repeated across the plane in two mirror-image ways. All six
/// offsets must come from the same one, the one printed on the physical tiles:
/// opposite directions are negatives of each other, and each offset is the sum of
/// the two beside it (NE + SE = E). Mixing the two leaves holes and overlaps.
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

    /// The 7 hexes of a tile centered at `center`.
    fn tile_hexes(center: HexCoord) -> [HexCoord; 7] {
        TILE_HEX_OFFSETS.map(|off| HexCoord::new(center.q + off.q, center.r + off.r))
    }

    /// A tile and its six placement neighbors must fit together like the physical
    /// tiles: no hex covered twice, and no hole left against the middle tile.
    #[test]
    fn six_placement_neighbors_surround_a_tile_without_gaps_or_overlaps() {
        let origin = HexCoord::new(0, 0);
        let mut covered = std::collections::HashSet::from(tile_hexes(origin));

        for dir in HexDirection::ALL {
            let (_, center) = TILE_PLACEMENT_OFFSETS
                .into_iter()
                .find(|(d, _)| *d == dir)
                .expect("every direction has a placement offset");
            for hex in tile_hexes(center) {
                assert!(
                    covered.insert(hex),
                    "the {dir:?} tile overlaps another tile at {hex}"
                );
            }
        }

        for hex in tile_hexes(origin) {
            for neighbor in hex.neighbors() {
                assert!(
                    covered.contains(&neighbor),
                    "{neighbor} borders the middle tile but no neighboring tile covers it"
                );
            }
        }
    }
}
