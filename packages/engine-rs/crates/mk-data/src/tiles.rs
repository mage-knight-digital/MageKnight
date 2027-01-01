//! Tile definitions — hex layouts for each tile.
//!
//! Each tile is a 7-hex "flower" cluster with local coordinates:
//!   NW(0,-1) NE(1,-1)
//! W(-1,0) C(0,0) E(1,0)
//!   SW(-1,1) SE(0,1)

use mk_types::enums::{BasicManaColor, RampagingEnemyType, SiteType, Terrain, TileId, VolkareCampTileMode};
use mk_types::hex::{HexCoord, HexDirection};

/// A hex within a tile definition (local coordinates + terrain + optional site).
pub struct TileHex {
    pub local: HexCoord,
    pub terrain: Terrain,
    pub site_type: Option<SiteType>,
    /// Rampaging enemy types that spawn on this hex when the tile is revealed.
    pub rampaging: &'static [RampagingEnemyType],
    /// Mine color (for Mine sites).
    pub mine_color: Option<BasicManaColor>,
    /// Deep mine colors (for DeepMine sites — multiple crystal colors available).
    pub deep_mine_colors: &'static [BasicManaColor],
}

/// A tile definition — 7 hexes with their terrains and sites.
pub struct TileDefinition {
    pub id: TileId,
    pub hexes: &'static [TileHex],
}

// Local hex position constants (matching TS `LOCAL_HEX`)
const CENTER: HexCoord = HexCoord::new(0, 0);
const NE: HexCoord = HexCoord::new(1, -1);
const E: HexCoord = HexCoord::new(1, 0);
const SE: HexCoord = HexCoord::new(0, 1);
const SW: HexCoord = HexCoord::new(-1, 1);
const W: HexCoord = HexCoord::new(-1, 0);
const NW: HexCoord = HexCoord::new(0, -1);

/// Shorthand: no rampaging enemies on this hex.
const NONE: &[RampagingEnemyType] = &[];
/// Shorthand: no deep mine colors.
const NO_DM: &[BasicManaColor] = &[];

// =============================================================================
// Starting Tiles
// =============================================================================

/// Starting Tile A hex layout.
pub static STARTING_TILE_A: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::Portal), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Ocean, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Ocean, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Ocean, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Starting Tile B hex layout.
pub static STARTING_TILE_B: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::Portal), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Ocean, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Ocean, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

// =============================================================================
// Countryside Tiles — Base Game (1-11)
// =============================================================================

/// Countryside 1: Magical Glade, Village, Orc Marauder
pub static COUNTRYSIDE_1: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Forest, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 2: Magical Glade, Village, Mine (green), Orc Marauder
pub static COUNTRYSIDE_2: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::Green), deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Hills, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 3: Keep, Village, Mine (white)
pub static COUNTRYSIDE_3: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Hills, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::White), deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 4: Mage Tower, Village, Orc Marauder
pub static COUNTRYSIDE_4: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Desert, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Plains, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Hills, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 5: Monastery, Mine (blue), Magical Glade, Orc Marauder
pub static COUNTRYSIDE_5: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Plains, site_type: Some(SiteType::Monastery), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::Blue), deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Forest, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 6: Mine (red), Monster Den, Orc Marauder
pub static COUNTRYSIDE_6: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::Red), deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Forest, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Hills, site_type: Some(SiteType::MonsterDen), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 7: Monastery, Dungeon, Magical Glade, Orc Marauder
pub static COUNTRYSIDE_7: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Swamp, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Forest, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Plains, site_type: Some(SiteType::Dungeon), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Plains, site_type: Some(SiteType::Monastery), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 8: Ancient Ruins, Village, Magical Glade, Orc Marauder
pub static COUNTRYSIDE_8: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Swamp, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Swamp, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Swamp, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 9: Keep, Mage Tower, Dungeon
pub static COUNTRYSIDE_9: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Wasteland, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Wasteland, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Wasteland, site_type: Some(SiteType::Dungeon), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 10: Keep, Ancient Ruins, Monster Den
pub static COUNTRYSIDE_10: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Hills, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Hills, site_type: Some(SiteType::MonsterDen), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 11: Mage Tower, Ancient Ruins, Orc Marauder
pub static COUNTRYSIDE_11: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Hills, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Plains, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

// =============================================================================
// Countryside Tiles — Lost Legion Expansion (12-14)
// =============================================================================

/// Countryside 12: Monastery, Maze, Refugee Camp, Orc Marauder
pub static COUNTRYSIDE_12: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Swamp, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Hills, site_type: Some(SiteType::Monastery), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: Some(SiteType::Maze), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Hills, site_type: Some(SiteType::RefugeeCamp), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 13: Mage Tower, Deep Mine (green/blue), Magical Glade, Orc Marauder
pub static COUNTRYSIDE_13: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Forest, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Hills, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Forest, site_type: Some(SiteType::DeepMine), rampaging: NONE, mine_color: None, deep_mine_colors: &[BasicManaColor::Green, BasicManaColor::Blue] },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Swamp, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Countryside 14: Keep, Maze, Village, Deep Mine (red/white)
pub static COUNTRYSIDE_14: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Plains, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Wasteland, site_type: Some(SiteType::Maze), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Hills, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Desert, site_type: Some(SiteType::DeepMine), rampaging: NONE, mine_color: None, deep_mine_colors: &[BasicManaColor::Red, BasicManaColor::White] },
    TileHex { local: NW, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

// =============================================================================
// Core Tiles — Non-City (1-4)
// =============================================================================

/// Core 1: Monastery, Tomb, Spawning Grounds
pub static CORE_1: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Desert, site_type: Some(SiteType::Monastery), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Desert, site_type: Some(SiteType::Tomb), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Hills, site_type: Some(SiteType::SpawningGrounds), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 2: Mage Tower, Ancient Ruins, Mine (green), Draconum
pub static CORE_2: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Swamp, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::Green), deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Swamp, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Swamp, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 3: Mage Tower, Ancient Ruins, Tomb, Mine (white)
pub static CORE_3: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Wasteland, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Wasteland, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Hills, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Wasteland, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::White), deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Wasteland, site_type: Some(SiteType::Tomb), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 4: Keep, Ancient Ruins, Mine (blue), Draconum
pub static CORE_4: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Mountain, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Wasteland, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Wasteland, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Wasteland, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Wasteland, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::Blue), deep_mine_colors: NO_DM },
];

// =============================================================================
// Core Tiles — City (5-8)
// =============================================================================

/// Core 5: Green City
pub static CORE_5_GREEN_CITY: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::City), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Swamp, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Swamp, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Swamp, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Forest, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: Some(SiteType::MagicalGlade), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 6: Blue City
pub static CORE_6_BLUE_CITY: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::City), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Plains, site_type: Some(SiteType::Monastery), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Mountain, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 7: White City
pub static CORE_7_WHITE_CITY: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::City), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Plains, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Forest, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Lake, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Wasteland, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Wasteland, site_type: Some(SiteType::SpawningGrounds), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 8: Red City
pub static CORE_8_RED_CITY: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Wasteland, site_type: Some(SiteType::City), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Hills, site_type: Some(SiteType::Mine), rampaging: NONE, mine_color: Some(BasicManaColor::Red), deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Desert, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Wasteland, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Wasteland, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Desert, site_type: Some(SiteType::AncientRuins), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

// =============================================================================
// Core Tiles — Lost Legion Expansion (9-10, Volkare)
// =============================================================================

/// Core 9: Mage Tower, Labyrinth, Refugee Camp, Draconum
pub static CORE_9: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Hills, site_type: Some(SiteType::MageTower), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Desert, site_type: Some(SiteType::RefugeeCamp), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Desert, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Wasteland, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Hills, site_type: Some(SiteType::Labyrinth), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
];

/// Core 10: Deep Mine (all 4 colors), Labyrinth, Keep, Orc Marauders
pub static CORE_10: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Swamp, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Forest, site_type: Some(SiteType::Labyrinth), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Hills, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Forest, site_type: Some(SiteType::Keep), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Swamp, site_type: Some(SiteType::DeepMine), rampaging: NONE, mine_color: None, deep_mine_colors: &[BasicManaColor::Red, BasicManaColor::Blue, BasicManaColor::Green, BasicManaColor::White] },
];

/// Volkare's Camp tile
pub static CORE_VOLKARE: &[TileHex] = &[
    TileHex { local: CENTER, terrain: Terrain::Plains, site_type: Some(SiteType::VolkaresCamp), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NE, terrain: Terrain::Mountain, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: E, terrain: Terrain::Wasteland, site_type: None, rampaging: &[RampagingEnemyType::Draconum], mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SE, terrain: Terrain::Desert, site_type: Some(SiteType::Village), rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: SW, terrain: Terrain::Hills, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: W, terrain: Terrain::Lake, site_type: None, rampaging: NONE, mine_color: None, deep_mine_colors: NO_DM },
    TileHex { local: NW, terrain: Terrain::Forest, site_type: None, rampaging: &[RampagingEnemyType::OrcMarauder], mine_color: None, deep_mine_colors: NO_DM },
];

// =============================================================================
// Tile pool helpers
// =============================================================================

/// Base-game countryside tile pool size (Countryside1-11).
pub const MAX_COUNTRYSIDE_TILES: u32 = 11;
/// Base-game non-city core tile pool size (Core1-Core4).
pub const MAX_NON_CITY_CORE_TILES: u32 = 4;
/// Base-game city core tile pool size (Core5GreenCity-Core8RedCity).
pub const MAX_CITY_TILES: u32 = 4;

/// Effective tile-count bounds supported by `create_tile_deck` for a scenario config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileCountBounds {
    pub max_countryside: u32,
    pub min_core: u32,
    pub max_core: u32,
    pub max_city: u32,
}

/// Derive tile-count limits directly from the pools `create_tile_deck` builds for `config`.
pub fn tile_count_bounds_for_config(config: &mk_types::state::ScenarioConfig) -> TileCountBounds {
    let max_countryside =
        countryside_tiles_for_expansions(&config.enabled_expansions).len() as u32;
    let mut non_city_pool = non_city_core_tiles_for_expansions(&config.enabled_expansions);
    if config.mines_require_liberation {
        non_city_pool.retain(|&tile_id| tile_id != TileId::Core1);
    }
    let required_non_city = config
        .required_core_tiles
        .iter()
        .copied()
        .filter(|&tile_id| !is_city_tile(tile_id))
        .count();
    let required_volkare =
        usize::from(config.volkare_camp_tile == VolkareCampTileMode::RequiredInCoreDeck);
    let min_core = (required_non_city + required_volkare) as u32;
    let max_core = (non_city_pool.len() + required_volkare) as u32;

    let max_city = match config.volkare_camp_tile {
        VolkareCampTileMode::CityReplacementRandom
        | VolkareCampTileMode::CityReplacementGuaranteed
        | VolkareCampTileMode::CityReplacementFinalChallenge => {
            (all_city_core_tiles().len() + 1) as u32
        }
        VolkareCampTileMode::Excluded | VolkareCampTileMode::RequiredInCoreDeck => {
            if !config.fixed_city_tiles.is_empty() {
                config.fixed_city_tiles.len() as u32
            } else {
                all_city_core_tiles().len() as u32
            }
        }
    };

    TileCountBounds {
        max_countryside,
        min_core,
        max_core,
        max_city,
    }
}

/// All base-game countryside tile IDs (11 tiles: Countryside1-11).
pub fn all_countryside_tiles() -> Vec<TileId> {
    vec![
        TileId::Countryside1,
        TileId::Countryside2,
        TileId::Countryside3,
        TileId::Countryside4,
        TileId::Countryside5,
        TileId::Countryside6,
        TileId::Countryside7,
        TileId::Countryside8,
        TileId::Countryside9,
        TileId::Countryside10,
        TileId::Countryside11,
    ]
}

/// All non-city core tile IDs (Core1-Core4).
pub fn all_non_city_core_tiles() -> Vec<TileId> {
    vec![TileId::Core1, TileId::Core2, TileId::Core3, TileId::Core4]
}

/// Canonical countryside tile order for the enabled expansions.
///
/// Base game: Countryside1-11. With `ExpansionId::LostLegion`: adds Countryside12-14.
pub fn countryside_tiles_for_expansions(expansions: &[mk_types::scoring::ExpansionId]) -> Vec<TileId> {
    let mut tiles = all_countryside_tiles();
    if expansions.contains(&mk_types::scoring::ExpansionId::LostLegion) {
        tiles.extend([
            TileId::Countryside12,
            TileId::Countryside13,
            TileId::Countryside14,
        ]);
    }
    tiles
}

/// Non-city core tile pool for the enabled expansions.
///
/// Base game: Core1-Core4. With `ExpansionId::LostLegion`: adds Core9-Core10.
pub fn non_city_core_tiles_for_expansions(expansions: &[mk_types::scoring::ExpansionId]) -> Vec<TileId> {
    let mut tiles = all_non_city_core_tiles();
    if expansions.contains(&mk_types::scoring::ExpansionId::LostLegion) {
        tiles.extend([TileId::Core9, TileId::Core10]);
    }
    tiles
}

fn countryside_tile_number(tile_id: TileId) -> u8 {
    match tile_id {
        TileId::Countryside1 => 1,
        TileId::Countryside2 => 2,
        TileId::Countryside3 => 3,
        TileId::Countryside4 => 4,
        TileId::Countryside5 => 5,
        TileId::Countryside6 => 6,
        TileId::Countryside7 => 7,
        TileId::Countryside8 => 8,
        TileId::Countryside9 => 9,
        TileId::Countryside10 => 10,
        TileId::Countryside11 => 11,
        TileId::Countryside12 => 12,
        TileId::Countryside13 => 13,
        TileId::Countryside14 => 14,
        _ => u8::MAX,
    }
}

/// All city core tile IDs (Core5GreenCity-Core8RedCity).
pub fn all_city_core_tiles() -> Vec<TileId> {
    vec![
        TileId::Core5GreenCity,
        TileId::Core6BlueCity,
        TileId::Core7WhiteCity,
        TileId::Core8RedCity,
    ]
}

/// Returns the city color for a city tile, or None for non-city tiles.
pub fn city_color_for_tile(tile_id: TileId) -> Option<BasicManaColor> {
    match tile_id {
        TileId::Core5GreenCity => Some(BasicManaColor::Green),
        TileId::Core6BlueCity => Some(BasicManaColor::Blue),
        TileId::Core7WhiteCity => Some(BasicManaColor::White),
        TileId::Core8RedCity => Some(BasicManaColor::Red),
        _ => None,
    }
}

/// Returns true if this tile contains a City hex.
pub fn is_city_tile(tile_id: TileId) -> bool {
    matches!(
        tile_id,
        TileId::Core5GreenCity
            | TileId::Core6BlueCity
            | TileId::Core7WhiteCity
            | TileId::Core8RedCity
    )
}

/// Returns true if this tile is a Core tile (brown-backed, non-countryside).
pub fn is_core_tile(tile_id: TileId) -> bool {
    matches!(
        tile_id,
        TileId::Core1
            | TileId::Core2
            | TileId::Core3
            | TileId::Core4
            | TileId::Core5GreenCity
            | TileId::Core6BlueCity
            | TileId::Core7WhiteCity
            | TileId::Core8RedCity
            | TileId::Core9
            | TileId::Core10
            | TileId::CoreVolkare
    )
}

/// Build the shuffled city color draw pool when `config.random_cities` is enabled.
/// Returns an empty `Vec` without touching `rng` in standard mode.
pub fn build_city_colors_pool(
    config: &mk_types::state::ScenarioConfig,
    rng: &mut mk_types::rng::RngState,
) -> Vec<BasicManaColor> {
    if !config.random_cities {
        return Vec::new();
    }
    let mut city_colors = vec![
        BasicManaColor::Green,
        BasicManaColor::Blue,
        BasicManaColor::White,
        BasicManaColor::Red,
    ];
    rng.shuffle(&mut city_colors);
    city_colors
}

/// Create a tile deck from scenario config.
///
/// Countryside tiles are taken in numerical order (sorted by number per rules).
/// Core and city pools are shuffled to randomize which tiles appear.
/// City tiles go at the bottom of the core deck (drawn last).
pub fn create_tile_deck(
    config: &mk_types::state::ScenarioConfig,
    rng: &mut mk_types::rng::RngState,
) -> mk_types::state::TileDeck {
    // Explicit predefined tile pools (e.g. Conquer and Hold): shuffle each tier directly.
    if !config.predefined_countryside_tiles.is_empty() || !config.predefined_core_tiles.is_empty() {
        let mut countryside = config.predefined_countryside_tiles.clone();
        rng.shuffle(&mut countryside);
        let mut core = config.predefined_core_tiles.clone();
        core.extend_from_slice(&config.fixed_city_tiles);
        rng.shuffle(&mut core);
        let city_colors = build_city_colors_pool(config, rng);
        return mk_types::state::TileDeck {
            countryside,
            core,
            city_colors,
        };
    }

    let has_lost_legion = config
        .enabled_expansions
        .contains(&mk_types::scoring::ExpansionId::LostLegion);
    let mut countryside_pool = countryside_tiles_for_expansions(&config.enabled_expansions);
    let countryside = if config.use_all_available_tiles {
        rng.shuffle(&mut countryside_pool);
        countryside_pool
    } else if let Some(glade_count) = config.countryside_glade_tile_count {
        let target_count = config.countryside_tile_count as usize;
        let glade_target = (glade_count as usize).min(target_count);
        let (mut glades, mut non_glades): (Vec<TileId>, Vec<TileId>) = countryside_pool
            .into_iter()
            .partition(|&id| {
                get_tile_hexes(id).is_some_and(|hexes| {
                    hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade))
                })
            });
        rng.shuffle(&mut glades);
        rng.shuffle(&mut non_glades);
        let mut selected: Vec<TileId> = glades.into_iter().take(glade_target).collect();
        selected.extend(
            non_glades
                .into_iter()
                .take(target_count.saturating_sub(selected.len())),
        );
        rng.shuffle(&mut selected);
        selected
    } else if let Some(site_type) = config.preserve_site_tiles {
        let target_count = config.countryside_tile_count as usize;
        let (mut preserved, mut others): (Vec<TileId>, Vec<TileId>) = countryside_pool
            .into_iter()
            .partition(|&id| {
                get_tile_hexes(id)
                    .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(site_type)))
            });
        if target_count < preserved.len() {
            rng.shuffle(&mut preserved);
            preserved.truncate(target_count);
        } else {
            rng.shuffle(&mut others);
            preserved.extend(others.into_iter().take(target_count - preserved.len()));
            rng.shuffle(&mut preserved);
        }
        preserved
    } else if has_lost_legion {
        // Lost Legion shuffles all 14 and takes N; Quest keeps them shuffled for face-down dealing,
        // while standard/open scenarios sort selected tiles by number.
        rng.shuffle(&mut countryside_pool);
        let count = (config.countryside_tile_count as usize).min(countryside_pool.len());
        let mut selected = countryside_pool[..count].to_vec();
        if config.volkare_quest.is_none() {
            selected.sort_by_key(|&tile_id| countryside_tile_number(tile_id));
        }
        selected
    } else {
        // Base game takes 1..=N deterministically.
        let count = (config.countryside_tile_count as usize).min(countryside_pool.len());
        countryside_pool[..count].to_vec()
    };

    let mut non_city_pool = non_city_core_tiles_for_expansions(&config.enabled_expansions);
    if config.mines_require_liberation {
        non_city_pool.retain(|&tile_id| tile_id != TileId::Core1);
    }
    let required_non_city: Vec<TileId> = config
        .required_core_tiles
        .iter()
        .copied()
        .filter(|&tile_id| !is_city_tile(tile_id))
        .collect();
    if !required_non_city.is_empty() {
        non_city_pool.retain(|tile_id| !required_non_city.contains(tile_id));
    }
    rng.shuffle(&mut non_city_pool);
    let required_volkare = config.volkare_camp_tile == VolkareCampTileMode::RequiredInCoreDeck;
    let non_city_count = if config.use_all_available_tiles {
        non_city_pool.len() + required_non_city.len() + usize::from(required_volkare)
    } else {
        config.core_tile_count as usize
    };
    let reserved = required_non_city.len() + usize::from(required_volkare);
    let mut non_city: Vec<_> = non_city_pool
        .into_iter()
        .take(non_city_count.saturating_sub(reserved))
        .collect();
    if !required_non_city.is_empty() || required_volkare {
        non_city.extend(required_non_city);
        if required_volkare {
            non_city.push(TileId::CoreVolkare);
        }
        rng.shuffle(&mut non_city);
    }

    let mode = config.volkare_camp_tile;
    let city_count = config.city_tile_count as usize;
    let use_required_cities = !config.required_city_tiles.is_empty()
        && matches!(
            mode,
            VolkareCampTileMode::Excluded | VolkareCampTileMode::RequiredInCoreDeck
        );
    let replacement = matches!(
        mode,
        VolkareCampTileMode::CityReplacementGuaranteed
            | VolkareCampTileMode::CityReplacementFinalChallenge
    ) && city_count > 0;
    let mut cities: Vec<_> = if use_required_cities {
        let mut required = Vec::new();
        for &tile_id in &config.required_city_tiles {
            if is_city_tile(tile_id) && !required.contains(&tile_id) {
                required.push(tile_id);
            }
        }
        let mut remaining: Vec<_> = all_city_core_tiles()
            .into_iter()
            .filter(|tile_id| !required.contains(tile_id))
            .collect();
        rng.shuffle(&mut remaining);
        let mut selected: Vec<_> = required.into_iter().take(city_count).collect();
        selected.extend(
            remaining
                .into_iter()
                .take(city_count.saturating_sub(selected.len())),
        );
        rng.shuffle(&mut selected);
        selected
    } else {
        let mut city_pool = if !config.fixed_city_tiles.is_empty()
            && matches!(mode, VolkareCampTileMode::Excluded | VolkareCampTileMode::RequiredInCoreDeck)
        {
            config.fixed_city_tiles.clone()
        } else {
            all_city_core_tiles()
        };
        if mode == VolkareCampTileMode::CityReplacementRandom {
            city_pool = all_city_core_tiles();
            city_pool.push(TileId::CoreVolkare);
            rng.shuffle(&mut city_pool);
        } else if config.fixed_city_tiles.is_empty()
            || matches!(
                mode,
                VolkareCampTileMode::CityReplacementGuaranteed
                    | VolkareCampTileMode::CityReplacementFinalChallenge
            )
        {
            rng.shuffle(&mut city_pool);
        }
        city_pool
            .into_iter()
            .take(city_count.saturating_sub(usize::from(replacement)))
            .collect()
    };
    if replacement {
        cities.push(TileId::CoreVolkare);
        if mode == VolkareCampTileMode::CityReplacementGuaranteed {
            rng.shuffle(&mut cities);
        }
    }

    // Core deck: non-city tiles on top, city tiles at bottom (drawn last),
    // except Volkare's Quest where all brown-backed Core/City tiles are shuffled together.
    let mut core = non_city;
    core.extend(cities);
    if config.volkare_quest.is_some() {
        rng.shuffle(&mut core);
    }
    let city_colors = build_city_colors_pool(config, rng);

    mk_types::state::TileDeck {
        countryside,
        core,
        city_colors,
    }
}

// =============================================================================
// Lookup functions
// =============================================================================

/// Get the hex layout for any tile by ID.
pub fn get_tile_hexes(tile_id: TileId) -> Option<&'static [TileHex]> {
    match tile_id {
        // Starting
        TileId::StartingA => Some(STARTING_TILE_A),
        TileId::StartingB => Some(STARTING_TILE_B),
        // Countryside — Base
        TileId::Countryside1 => Some(COUNTRYSIDE_1),
        TileId::Countryside2 => Some(COUNTRYSIDE_2),
        TileId::Countryside3 => Some(COUNTRYSIDE_3),
        TileId::Countryside4 => Some(COUNTRYSIDE_4),
        TileId::Countryside5 => Some(COUNTRYSIDE_5),
        TileId::Countryside6 => Some(COUNTRYSIDE_6),
        TileId::Countryside7 => Some(COUNTRYSIDE_7),
        TileId::Countryside8 => Some(COUNTRYSIDE_8),
        TileId::Countryside9 => Some(COUNTRYSIDE_9),
        TileId::Countryside10 => Some(COUNTRYSIDE_10),
        TileId::Countryside11 => Some(COUNTRYSIDE_11),
        // Countryside — Lost Legion
        TileId::Countryside12 => Some(COUNTRYSIDE_12),
        TileId::Countryside13 => Some(COUNTRYSIDE_13),
        TileId::Countryside14 => Some(COUNTRYSIDE_14),
        // Core — Non-city
        TileId::Core1 => Some(CORE_1),
        TileId::Core2 => Some(CORE_2),
        TileId::Core3 => Some(CORE_3),
        TileId::Core4 => Some(CORE_4),
        // Core — City
        TileId::Core5GreenCity => Some(CORE_5_GREEN_CITY),
        TileId::Core6BlueCity => Some(CORE_6_BLUE_CITY),
        TileId::Core7WhiteCity => Some(CORE_7_WHITE_CITY),
        TileId::Core8RedCity => Some(CORE_8_RED_CITY),
        // Core — Lost Legion
        TileId::Core9 => Some(CORE_9),
        TileId::Core10 => Some(CORE_10),
        TileId::CoreVolkare => Some(CORE_VOLKARE),
    }
}

/// Returns the static interior wall edges for a tile in local unrotated coordinates.
///
/// Each entry `(local, dir)` denotes an undirected wall between `local` and `local.neighbor(dir)`.
/// All official Lost Legion walls lie strictly on interior edges within a 7-hex tile.
pub fn get_tile_walls(tile_id: TileId) -> &'static [(HexCoord, HexDirection)] {
    match tile_id {
        TileId::Countryside12 => &[
            (CENTER, HexDirection::W),
            (CENTER, HexDirection::SW),
            (CENTER, HexDirection::E),
        ],
        TileId::Countryside13 => &[
            (CENTER, HexDirection::NE),
            (NW, HexDirection::E),
        ],
        TileId::Countryside14 => &[
            (CENTER, HexDirection::NE),
        ],
        TileId::Core9 => &[
            (NW, HexDirection::SW),
            (CENTER, HexDirection::W),
            (CENTER, HexDirection::SW),
            (CENTER, HexDirection::SE),
            (E, HexDirection::SW),
        ],
        TileId::CoreVolkare => &[
            (CENTER, HexDirection::SW),
            (CENTER, HexDirection::SE),
            (E, HexDirection::SW),
        ],
        _ => &[],
    }
}

/// Returns true if this tile is a starting tile (Starting A or Starting B).
pub fn is_starting_tile(tile_id: TileId) -> bool {
    matches!(tile_id, TileId::StartingA | TileId::StartingB)
}

/// Get the hex layout for a starting tile (backward compatibility).
pub fn starting_tile_hexes(tile_id: TileId) -> Option<&'static [TileHex]> {
    if is_starting_tile(tile_id) {
        get_tile_hexes(tile_id)
    } else {
        None
    }
}

/// Find the portal hex in a tile (starting position for players).
pub fn find_portal(hexes: &[TileHex]) -> Option<HexCoord> {
    hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::Portal))
        .map(|h| h.local)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All tile IDs that should have definitions.
    const ALL_TILE_IDS: &[TileId] = &[
        TileId::StartingA,
        TileId::StartingB,
        TileId::Countryside1,
        TileId::Countryside2,
        TileId::Countryside3,
        TileId::Countryside4,
        TileId::Countryside5,
        TileId::Countryside6,
        TileId::Countryside7,
        TileId::Countryside8,
        TileId::Countryside9,
        TileId::Countryside10,
        TileId::Countryside11,
        TileId::Countryside12,
        TileId::Countryside13,
        TileId::Countryside14,
        TileId::Core1,
        TileId::Core2,
        TileId::Core3,
        TileId::Core4,
        TileId::Core5GreenCity,
        TileId::Core6BlueCity,
        TileId::Core7WhiteCity,
        TileId::Core8RedCity,
        TileId::Core9,
        TileId::Core10,
        TileId::CoreVolkare,
    ];

    #[test]
    fn all_tiles_have_definitions() {
        for &tile_id in ALL_TILE_IDS {
            assert!(
                get_tile_hexes(tile_id).is_some(),
                "Tile {:?} should have a definition",
                tile_id
            );
        }
    }

    #[test]
    fn all_tiles_have_7_hexes() {
        for &tile_id in ALL_TILE_IDS {
            let hexes = get_tile_hexes(tile_id).unwrap();
            assert_eq!(hexes.len(), 7, "Tile {:?} should have 7 hexes", tile_id);
        }
    }

    #[test]
    fn starting_tile_a_has_portal_at_center() {
        let portal = find_portal(STARTING_TILE_A).unwrap();
        assert_eq!(portal, CENTER);
    }

    #[test]
    fn starting_tile_b_has_portal_at_center() {
        let portal = find_portal(STARTING_TILE_B).unwrap();
        assert_eq!(portal, CENTER);
    }

    #[test]
    fn starting_tiles_have_no_rampaging() {
        for tile_id in [TileId::StartingA, TileId::StartingB] {
            let hexes = get_tile_hexes(tile_id).unwrap();
            for hex in hexes {
                assert!(
                    hex.rampaging.is_empty(),
                    "Starting tile hex at {:?} should not have rampaging enemies",
                    hex.local
                );
            }
        }
    }

    #[test]
    fn countryside_1_has_rampaging_orc() {
        let hexes = get_tile_hexes(TileId::Countryside1).unwrap();
        let rampaging_hex = hexes.iter().find(|h| !h.rampaging.is_empty()).unwrap();
        assert_eq!(rampaging_hex.local, NW);
        assert_eq!(rampaging_hex.rampaging[0], RampagingEnemyType::OrcMarauder);
    }

    #[test]
    fn countryside_2_has_green_mine() {
        let hexes = get_tile_hexes(TileId::Countryside2).unwrap();
        let mine_hex = hexes
            .iter()
            .find(|h| h.site_type == Some(SiteType::Mine))
            .unwrap();
        assert_eq!(mine_hex.local, SW);
        assert_eq!(mine_hex.mine_color, Some(BasicManaColor::Green));
    }

    #[test]
    fn countryside_3_has_keep() {
        let hexes = get_tile_hexes(TileId::Countryside3).unwrap();
        let keep_hex = hexes
            .iter()
            .find(|h| h.site_type == Some(SiteType::Keep))
            .unwrap();
        assert_eq!(keep_hex.local, NE);
    }

    #[test]
    fn countryside_6_has_red_mine() {
        let hexes = get_tile_hexes(TileId::Countryside6).unwrap();
        let mine_hex = hexes
            .iter()
            .find(|h| h.site_type == Some(SiteType::Mine))
            .unwrap();
        assert_eq!(mine_hex.local, CENTER);
        assert_eq!(mine_hex.mine_color, Some(BasicManaColor::Red));
    }

    #[test]
    fn starting_tile_a_coastline_is_ocean() {
        let hexes = get_tile_hexes(TileId::StartingA).unwrap();
        let terrain_at = |local: HexCoord| {
            hexes.iter().find(|h| h.local == local).unwrap().terrain
        };
        assert_eq!(terrain_at(W), Terrain::Ocean);
        assert_eq!(terrain_at(SW), Terrain::Ocean);
        assert_eq!(terrain_at(SE), Terrain::Ocean);
        assert_eq!(terrain_at(NW), Terrain::Plains);
        assert_eq!(terrain_at(CENTER), Terrain::Plains);
        assert_eq!(terrain_at(E), Terrain::Plains);
        assert_eq!(terrain_at(NE), Terrain::Forest);
    }

    #[test]
    fn starting_tile_b_coastline_is_ocean() {
        let hexes = get_tile_hexes(TileId::StartingB).unwrap();
        let terrain_at = |local: HexCoord| {
            hexes.iter().find(|h| h.local == local).unwrap().terrain
        };
        assert_eq!(terrain_at(W), Terrain::Ocean);
        assert_eq!(terrain_at(SW), Terrain::Ocean);
        assert_eq!(terrain_at(NW), Terrain::Plains);
        assert_eq!(terrain_at(CENTER), Terrain::Plains);
        assert_eq!(terrain_at(E), Terrain::Plains);
        assert_eq!(terrain_at(SE), Terrain::Plains);
        assert_eq!(terrain_at(NE), Terrain::Forest);
    }

    #[test]
    fn countryside_12_and_13_have_swamp_terrains() {
        let cs12 = get_tile_hexes(TileId::Countryside12).unwrap();
        let cs12_ne = cs12.iter().find(|h| h.local == NE).unwrap();
        assert_eq!(cs12_ne.terrain, Terrain::Swamp);

        let cs13 = get_tile_hexes(TileId::Countryside13).unwrap();
        let cs13_w = cs13.iter().find(|h| h.local == W).unwrap();
        assert_eq!(cs13_w.terrain, Terrain::Swamp);
        assert_eq!(cs13_w.site_type, Some(SiteType::MagicalGlade));
    }

    #[test]
    fn core_2_4_10_have_corrected_terrains() {
        let core2 = get_tile_hexes(TileId::Core2).unwrap();
        let core2_ne = core2.iter().find(|h| h.local == NE).unwrap();
        assert_eq!(core2_ne.terrain, Terrain::Swamp);
        assert_eq!(core2_ne.site_type, Some(SiteType::AncientRuins));

        let core4 = get_tile_hexes(TileId::Core4).unwrap();
        let core4_nw = core4.iter().find(|h| h.local == NW).unwrap();
        assert_eq!(core4_nw.terrain, Terrain::Hills);
        assert_eq!(core4_nw.site_type, Some(SiteType::Mine));
        assert_eq!(core4_nw.mine_color, Some(BasicManaColor::Blue));
        let core4_e = core4.iter().find(|h| h.local == E).unwrap();
        assert_eq!(core4_e.terrain, Terrain::Wasteland);
        assert_eq!(core4_e.site_type, Some(SiteType::Keep));

        let core10 = get_tile_hexes(TileId::Core10).unwrap();
        let core10_nw = core10.iter().find(|h| h.local == NW).unwrap();
        assert_eq!(core10_nw.terrain, Terrain::Swamp);
        assert_eq!(core10_nw.site_type, Some(SiteType::DeepMine));
        let core10_center = core10.iter().find(|h| h.local == CENTER).unwrap();
        assert_eq!(core10_center.terrain, Terrain::Swamp);
    }

    #[test]
    fn countryside_7_has_dungeon_at_se() {
        let hexes = get_tile_hexes(TileId::Countryside7).unwrap();
        let center = hexes.iter().find(|h| h.local == CENTER).unwrap();
        assert_eq!(center.terrain, Terrain::Swamp);
        assert_eq!(center.site_type, None);

        let ne = hexes.iter().find(|h| h.local == NE).unwrap();
        assert_eq!(ne.terrain, Terrain::Forest);
        assert_eq!(ne.rampaging, &[RampagingEnemyType::OrcMarauder]);

        let e = hexes.iter().find(|h| h.local == E).unwrap();
        assert_eq!(e.terrain, Terrain::Forest);
        assert_eq!(e.site_type, Some(SiteType::MagicalGlade));

        let se = hexes.iter().find(|h| h.local == SE).unwrap();
        assert_eq!(se.terrain, Terrain::Plains);
        assert_eq!(se.site_type, Some(SiteType::Dungeon));

        let sw = hexes.iter().find(|h| h.local == SW).unwrap();
        assert_eq!(sw.terrain, Terrain::Plains);
        assert_eq!(sw.site_type, None);

        let w = hexes.iter().find(|h| h.local == W).unwrap();
        assert_eq!(w.terrain, Terrain::Plains);
        assert_eq!(w.site_type, Some(SiteType::Monastery));

        let nw = hexes.iter().find(|h| h.local == NW).unwrap();
        assert_eq!(nw.terrain, Terrain::Lake);
        assert_eq!(nw.site_type, None);
    }

    #[test]
    fn countryside_9_has_dungeon_at_nw() {
        let hexes = get_tile_hexes(TileId::Countryside9).unwrap();
        let nw = hexes.iter().find(|h| h.local == NW).unwrap();
        assert_eq!(nw.site_type, Some(SiteType::Dungeon));
    }

    #[test]
    fn countryside_13_has_deep_mine_green_blue() {
        let hexes = get_tile_hexes(TileId::Countryside13).unwrap();
        let dm = hexes
            .iter()
            .find(|h| h.site_type == Some(SiteType::DeepMine))
            .unwrap();
        assert_eq!(dm.local, SE);
        assert_eq!(dm.deep_mine_colors, &[BasicManaColor::Green, BasicManaColor::Blue]);
    }

    #[test]
    fn core_2_has_draconum() {
        let hexes = get_tile_hexes(TileId::Core2).unwrap();
        let rampaging_hex = hexes.iter().find(|h| !h.rampaging.is_empty()).unwrap();
        assert_eq!(rampaging_hex.rampaging[0], RampagingEnemyType::Draconum);
    }

    #[test]
    fn core_5_is_city() {
        let hexes = get_tile_hexes(TileId::Core5GreenCity).unwrap();
        assert!(hexes
            .iter()
            .any(|h| h.site_type == Some(SiteType::City)));
    }

    #[test]
    fn core_8_red_city_has_mine_and_draconum() {
        let hexes = get_tile_hexes(TileId::Core8RedCity).unwrap();
        let mine = hexes.iter().find(|h| h.site_type == Some(SiteType::Mine)).unwrap();
        assert_eq!(mine.mine_color, Some(BasicManaColor::Red));
        let draconum_count = hexes.iter().filter(|h| h.rampaging.contains(&RampagingEnemyType::Draconum)).count();
        assert_eq!(draconum_count, 2);
    }

    #[test]
    fn core_10_has_deep_mine_all_colors() {
        let hexes = get_tile_hexes(TileId::Core10).unwrap();
        let dm = hexes
            .iter()
            .find(|h| h.site_type == Some(SiteType::DeepMine))
            .unwrap();
        assert_eq!(dm.deep_mine_colors.len(), 4);
    }

    #[test]
    fn volkare_has_camp() {
        let hexes = get_tile_hexes(TileId::CoreVolkare).unwrap();
        assert!(hexes
            .iter()
            .any(|h| h.site_type == Some(SiteType::VolkaresCamp)));
    }

    #[test]
    fn total_tile_count() {
        assert_eq!(ALL_TILE_IDS.len(), 27, "Should have 27 total tiles");
    }

    // ---- Tile pool / deck tests ----

    #[test]
    fn all_countryside_tiles_count() {
        assert_eq!(all_countryside_tiles().len(), 11, "11 base-game countryside tiles");
    }

    #[test]
    fn all_city_core_tiles_count() {
        assert_eq!(all_city_core_tiles().len(), 4, "4 city core tiles");
    }

    #[test]
    fn is_city_tile_positive() {
        assert!(is_city_tile(TileId::Core5GreenCity));
        assert!(is_city_tile(TileId::Core6BlueCity));
        assert!(is_city_tile(TileId::Core7WhiteCity));
        assert!(is_city_tile(TileId::Core8RedCity));
    }

    #[test]
    fn is_city_tile_negative() {
        assert!(!is_city_tile(TileId::Core1));
        assert!(!is_city_tile(TileId::Core4));
        assert!(!is_city_tile(TileId::Countryside1));
        assert!(!is_city_tile(TileId::StartingA));
    }

    #[test]
    fn volkare_camp_deck_modes() {
        use VolkareCampTileMode::*;
        let mut config = crate::scenarios::first_reconnaissance();
        config.core_tile_count = 2;
        config.city_tile_count = 3;
        for mode in [Excluded, RequiredInCoreDeck, CityReplacementGuaranteed, CityReplacementFinalChallenge] {
            config.volkare_camp_tile = mode;
            let deck = create_tile_deck(&config, &mut mk_types::rng::RngState::new(42));
            assert_eq!(deck.core.len(), 5);
            assert_eq!(deck.core.iter().filter(|&&t| t == TileId::CoreVolkare).count(), usize::from(mode != Excluded));
            if mode == RequiredInCoreDeck { assert!(deck.core[..2].contains(&TileId::CoreVolkare)); }
            if mode == CityReplacementFinalChallenge { assert_eq!(deck.core.last(), Some(&TileId::CoreVolkare)); }
        }
        config.core_tile_count = 0;
        config.city_tile_count = 0;
        for mode in [CityReplacementGuaranteed, CityReplacementFinalChallenge, CityReplacementRandom] {
            config.volkare_camp_tile = mode;
            assert!(create_tile_deck(&config, &mut mk_types::rng::RngState::new(42)).core.is_empty());
        }
        config.volkare_camp_tile = RequiredInCoreDeck;
        assert_eq!(create_tile_deck(&config, &mut mk_types::rng::RngState::new(42)).core, vec![TileId::CoreVolkare]);
        config.volkare_camp_tile = CityReplacementRandom;
        config.city_tile_count = 2;
        let decks: Vec<_> = (0..100).map(|seed| create_tile_deck(&config, &mut mk_types::rng::RngState::new(seed)).core).collect();
        assert!(decks.iter().any(|d| d.contains(&TileId::CoreVolkare)));
        assert!(decks.iter().any(|d| !d.contains(&TileId::CoreVolkare)));
        assert!(decks.iter().all(|d| d.len() == 2 && d[0] != d[1]));
        config.city_tile_count = 5;
        let deck = create_tile_deck(&config, &mut mk_types::rng::RngState::new(42));
        assert_eq!(deck.core.len(), 5);
        assert_eq!(deck.core.iter().filter(|&&t| t == TileId::CoreVolkare).count(), 1);
        config.city_tile_count = 3;
        config.fixed_city_tiles = vec![TileId::Core8RedCity];
        for mode in [CityReplacementGuaranteed, CityReplacementFinalChallenge] {
            config.volkare_camp_tile = mode;
            let deck = create_tile_deck(&config, &mut mk_types::rng::RngState::new(42));
            assert_eq!(deck.core.len(), 3);
            assert_eq!(deck.core.iter().filter(|&&t| is_city_tile(t)).count(), 2);
        }
    }

    #[test]
    fn create_tile_deck_correct_counts() {
        let config = crate::scenarios::first_reconnaissance();
        let mut rng = mk_types::rng::RngState::new(42);
        let deck = create_tile_deck(&config, &mut rng);

        assert_eq!(deck.countryside.len(), 8, "8 countryside tiles");
        assert_eq!(deck.core.len(), 3, "2 non-city + 1 city = 3 core tiles");
    }

    #[test]
    fn create_tile_deck_countryside_sorted_by_number() {
        let config = crate::scenarios::first_reconnaissance();
        let mut rng = mk_types::rng::RngState::new(42);
        let deck = create_tile_deck(&config, &mut rng);

        // Countryside tiles should be in numerical order (rules: "sorted by numbers")
        let expected = vec![
            TileId::Countryside1, TileId::Countryside2, TileId::Countryside3,
            TileId::Countryside4, TileId::Countryside5, TileId::Countryside6,
            TileId::Countryside7, TileId::Countryside8,
        ];
        assert_eq!(deck.countryside, expected);
    }

    #[test]
    fn create_tile_deck_city_at_bottom() {
        let config = crate::scenarios::first_reconnaissance();
        let mut rng = mk_types::rng::RngState::new(42);
        let deck = create_tile_deck(&config, &mut rng);

        // Last core entry should be a city tile
        let last = *deck.core.last().unwrap();
        assert!(is_city_tile(last), "Last core tile should be a city tile, got {:?}", last);
    }

    #[test]
    fn create_tile_deck_mine_liberation_invariants() {
        let cases = [
            (crate::scenarios::mine_liberation_2p(), 8, 2),
            (crate::scenarios::mine_liberation_3p(), 9, 3),
            (crate::scenarios::mine_liberation_4p(), 11, 4),
        ];
        let required_countryside_mines = [
            TileId::Countryside2,
            TileId::Countryside3,
            TileId::Countryside5,
            TileId::Countryside6,
        ];

        for (config, expected_countryside, expected_core) in cases {
            for seed in [1u32, 42, 999] {
                let mut rng = mk_types::rng::RngState::new(seed);
                let deck = create_tile_deck(&config, &mut rng);

                assert_eq!(deck.countryside.len(), expected_countryside);
                assert_eq!(deck.core.len(), expected_core);

                for mine_tile in required_countryside_mines {
                    assert!(
                        deck.countryside.contains(&mine_tile),
                        "countryside deck must preserve {mine_tile:?}"
                    );
                }

                assert!(
                    !deck.core.contains(&TileId::Core1),
                    "Core1 (no mine) must be excluded in Mine Liberation"
                );
                assert_eq!(
                    deck.core.last().copied(),
                    Some(TileId::Core8RedCity),
                    "Core8RedCity must be the fixed city tile at the bottom of core deck"
                );
            }
        }
    }

    #[test]
    fn create_tile_deck_lost_legion_includes_expansion_tiles_and_sorts_countryside() {
        use mk_types::scoring::ExpansionId;

        let mut config = crate::scenarios::first_reconnaissance();
        config.enabled_expansions = vec![ExpansionId::LostLegion];
        config.countryside_tile_count = 8;
        config.core_tile_count = 3;
        config.city_tile_count = 1;

        assert_eq!(countryside_tiles_for_expansions(&config.enabled_expansions).len(), 14);
        assert_eq!(non_city_core_tiles_for_expansions(&config.enabled_expansions).len(), 6);

        let mut saw_ll_cs = false;
        let mut saw_ll_core = false;
        for seed in 1u32..50 {
            let mut rng = mk_types::rng::RngState::new(seed);
            let deck = create_tile_deck(&config, &mut rng);
            assert_eq!(deck.countryside.len(), 8);
            assert_eq!(deck.core.len(), 4);
            let numbers: Vec<u8> = deck
                .countryside
                .iter()
                .map(|&t| countryside_tile_number(t))
                .collect();
            let mut sorted = numbers.clone();
            sorted.sort_unstable();
            assert_eq!(numbers, sorted, "Lost Legion countryside deck must be sorted by tile number");
            if deck
                .countryside
                .iter()
                .any(|t| matches!(t, TileId::Countryside12 | TileId::Countryside13 | TileId::Countryside14))
            {
                saw_ll_cs = true;
            }
            if deck
                .core
                .iter()
                .any(|t| matches!(t, TileId::Core9 | TileId::Core10))
            {
                saw_ll_core = true;
            }
        }
        assert!(saw_ll_cs, "Lost Legion countryside tiles 12..=14 should enter the deck");
        assert!(saw_ll_core, "Lost Legion core tiles 9..=10 should enter the deck");
    }

    #[test]
    fn create_tile_deck_random_cities_pool_and_rng_parity() {
        let std_cfg = crate::scenarios::full_conquest_4p();
        let mut std_rng = mk_types::rng::RngState::new(12345);
        let std_deck = create_tile_deck(&std_cfg, &mut std_rng);
        assert!(std_deck.city_colors.is_empty());

        let mut rand_cfg = std_cfg.clone();
        rand_cfg.random_cities = true;
        let mut rand_rng = mk_types::rng::RngState::new(12345);
        let rand_deck = create_tile_deck(&rand_cfg, &mut rand_rng);
        assert_eq!(rand_deck.countryside, std_deck.countryside);
        assert_eq!(rand_deck.core, std_deck.core);
        assert_eq!(rand_deck.city_colors.len(), 4);
        assert_ne!(
            std_rng.counter, rand_rng.counter,
            "random_cities shuffles city_colors only when enabled"
        );
        for color in [
            BasicManaColor::Green,
            BasicManaColor::Blue,
            BasicManaColor::White,
            BasicManaColor::Red,
        ] {
            assert!(rand_deck.city_colors.contains(&color));
        }

        // Predefined tile pools (e.g. Conquer and Hold) also populate city_colors.
        let mut ch_cfg = crate::scenarios::conquer_and_hold_2p_revealed();
        ch_cfg.random_cities = true;
        let mut ch_rng = mk_types::rng::RngState::new(99);
        let ch_deck = create_tile_deck(&ch_cfg, &mut ch_rng);
        assert_eq!(ch_deck.city_colors.len(), 4);
        for color in [
            BasicManaColor::Green,
            BasicManaColor::Blue,
            BasicManaColor::White,
            BasicManaColor::Red,
        ] {
            assert!(ch_deck.city_colors.contains(&color));
        }
    }

    #[test]
    fn is_starting_tile_matches_only_starting_a_and_b() {
        for &tile_id in ALL_TILE_IDS {
            let expected = matches!(tile_id, TileId::StartingA | TileId::StartingB);
            assert_eq!(is_starting_tile(tile_id), expected, "{tile_id:?}");
            assert_eq!(starting_tile_hexes(tile_id).is_some(), expected, "{tile_id:?}");
        }
    }

    #[test]
    fn create_tile_deck_dungeon_lords_invariants() {
        let cases = [
            (crate::scenarios::dungeon_lords_2p(), 8, 2),
            (crate::scenarios::dungeon_lords_3p(), 9, 3),
            (crate::scenarios::dungeon_lords_4p(), 11, 4),
        ];

        for (config, expected_countryside, expected_core) in cases {
            for seed in [1u32, 42, 777, 2026] {
                let mut rng = mk_types::rng::RngState::new(seed);
                let deck = create_tile_deck(&config, &mut rng);

                assert_eq!(deck.countryside.len(), expected_countryside);
                assert_eq!(deck.core.len(), expected_core);
                assert!(
                    deck.countryside.contains(&TileId::Countryside7),
                    "Dungeon Lords countryside deck must contain Countryside7"
                );
                assert!(
                    deck.countryside.contains(&TileId::Countryside9),
                    "Dungeon Lords countryside deck must contain Countryside9"
                );
                assert!(
                    deck.core[..deck.core.len() - 1].contains(&TileId::Core1),
                    "Dungeon Lords non-city core deck must contain Core1"
                );
                assert_eq!(
                    deck.core.last().copied(),
                    Some(TileId::Core6BlueCity),
                    "Core6BlueCity must be at the bottom of the core deck"
                );
            }
        }
        let blue_city = get_tile_hexes(TileId::Core6BlueCity).unwrap();
        assert!(blue_city.iter().any(|h| h.local == NE && h.site_type == Some(SiteType::Monastery)));
    }

    #[test]
    fn get_tile_walls_matches_lost_legion_table_and_interior_invariants() {
        use std::collections::BTreeSet;
        use mk_types::hex::HexEdge;

        let expected_tables: &[(TileId, &[HexEdge])] = &[
            (
                TileId::Countryside12,
                &[
                    HexEdge::new(CENTER, W),
                    HexEdge::new(CENTER, SW),
                    HexEdge::new(CENTER, E),
                ],
            ),
            (
                TileId::Countryside13,
                &[HexEdge::new(CENTER, NE), HexEdge::new(NW, NE)],
            ),
            (TileId::Countryside14, &[HexEdge::new(CENTER, NE)]),
            (
                TileId::Core9,
                &[
                    HexEdge::new(NW, W),
                    HexEdge::new(CENTER, W),
                    HexEdge::new(CENTER, SW),
                    HexEdge::new(CENTER, SE),
                    HexEdge::new(E, SE),
                ],
            ),
            (
                TileId::CoreVolkare,
                &[
                    HexEdge::new(CENTER, SW),
                    HexEdge::new(CENTER, SE),
                    HexEdge::new(E, SE),
                ],
            ),
        ];

        for &(tile_id, expected_edges) in expected_tables {
            let actual: BTreeSet<HexEdge> = get_tile_walls(tile_id)
                .iter()
                .map(|&(local, dir)| HexEdge::new(local, local.neighbor(dir)))
                .collect();
            let expected: BTreeSet<HexEdge> = expected_edges.iter().copied().collect();
            assert_eq!(actual, expected, "Exact wall edge mismatch for {tile_id:?}");
        }
        assert!(get_tile_walls(TileId::Core10).is_empty());

        for &tile_id in ALL_TILE_IDS {
            let walls = get_tile_walls(tile_id);
            let is_walled_ll_tile = matches!(
                tile_id,
                TileId::Countryside12
                    | TileId::Countryside13
                    | TileId::Countryside14
                    | TileId::Core9
                    | TileId::CoreVolkare
            );
            assert_eq!(
                !walls.is_empty(),
                is_walled_ll_tile,
                "Unexpected wall presence on {tile_id:?}"
            );

            let tile_hexes: BTreeSet<HexCoord> = get_tile_hexes(tile_id)
                .unwrap()
                .iter()
                .map(|h| h.local)
                .collect();
            let mut seen_edges = BTreeSet::new();
            for &(local, dir) in walls {
                let neighbor = local.neighbor(dir);
                assert!(
                    tile_hexes.contains(&local) && tile_hexes.contains(&neighbor),
                    "Wall ({local:?}, {dir:?}) on {tile_id:?} must connect two interior tile hexes"
                );
                assert!(
                    seen_edges.insert(HexEdge::new(local, neighbor)),
                    "Duplicate undirected wall edge on {tile_id:?}: ({local:?}, {dir:?})"
                );
            }
        }
    }

    #[test]
    fn max_tile_constants_match_base_pools_and_deck_clamps_overflow() {
        assert_eq!(MAX_COUNTRYSIDE_TILES as usize, all_countryside_tiles().len());
        assert_eq!(MAX_NON_CITY_CORE_TILES as usize, all_non_city_core_tiles().len());
        assert_eq!(MAX_CITY_TILES as usize, all_city_core_tiles().len());

        let mut cfg = crate::scenarios::first_reconnaissance();
        cfg.countryside_tile_count = 99;
        cfg.core_tile_count = 99;
        cfg.city_tile_count = 99;
        let deck = create_tile_deck(&cfg, &mut mk_types::rng::RngState::new(7));
        assert_eq!(deck.countryside.len(), MAX_COUNTRYSIDE_TILES as usize);
        assert_eq!(
            deck.core.len(),
            (MAX_NON_CITY_CORE_TILES + MAX_CITY_TILES) as usize
        );

        let ll_bounds = tile_count_bounds_for_config(&crate::scenarios::lost_relic_coop_4p());
        assert_eq!(
            ll_bounds,
            TileCountBounds {
                max_countryside: 14,
                min_core: 0,
                max_core: 6,
                max_city: 5,
            }
        );

        let mine_bounds = tile_count_bounds_for_config(&crate::scenarios::mine_liberation_2p());
        assert_eq!(
            mine_bounds,
            TileCountBounds {
                max_countryside: 11,
                min_core: 0,
                max_core: 3,
                max_city: 1,
            }
        );

        let dl_bounds = tile_count_bounds_for_config(&crate::scenarios::dungeon_lords_2p());
        assert_eq!(
            dl_bounds,
            TileCountBounds {
                max_countryside: 11,
                min_core: 1,
                max_core: 4,
                max_city: 1,
            }
        );
    }

    #[test]
    fn preserve_site_tiles_truncates_when_target_count_is_below_preserved_pool() {
        use mk_types::enums::SiteType;
        use mk_types::scoring::ExpansionId;

        let mut base_cfg = crate::scenarios::druid_nights_2p();
        base_cfg.countryside_tile_count = 3;
        let base_deck = create_tile_deck(&base_cfg, &mut mk_types::rng::RngState::new(42));
        assert_eq!(base_deck.countryside.len(), 3);
        for &tile_id in &base_deck.countryside {
            assert!(get_tile_hexes(tile_id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade))));
        }

        let mut ll_cfg = crate::scenarios::druid_nights_2p();
        ll_cfg.enabled_expansions = vec![ExpansionId::LostLegion];
        ll_cfg.countryside_tile_count = 5;
        let ll_deck = create_tile_deck(&ll_cfg, &mut mk_types::rng::RngState::new(42));
        assert_eq!(ll_deck.countryside.len(), 5);
        for &tile_id in &ll_deck.countryside {
            assert!(get_tile_hexes(tile_id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade))));
        }

        // Verify target_count >= preserved.len() remains valid and keeps every glade tile.
        let mut default_cfg = crate::scenarios::druid_nights_2p();
        default_cfg.countryside_tile_count = 8;
        let default_deck = create_tile_deck(&default_cfg, &mut mk_types::rng::RngState::new(42));
        assert_eq!(default_deck.countryside.len(), 8);
        let preserved_count = default_deck
            .countryside
            .iter()
            .filter(|&&tile_id| {
                get_tile_hexes(tile_id)
                    .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
            })
            .count();
        assert_eq!(preserved_count, 5);
    }
}
