//! Public v2 feature types, dimension constants, and entity index map.

use std::collections::BTreeMap;

use mk_types::enums::Hero;
use mk_types::hex::HexCoord;

/// Number of global scalar features per v2 state observation.
pub const STATE_SCALAR_DIM_V2: usize = 188;

/// Fixed scalar width per pre-unified entity token in v2.
pub const ENTITY_SCALAR_DIM_V2: usize = 64;

/// Number of distinct entity types in v2.
pub const NUM_ENTITY_TYPES_V2: usize = 11;

/// Number of canonical entity pools in `pool_offsets`.
pub const NUM_POOLS_V2: usize = NUM_ENTITY_TYPES_V2;

/// Canonical entity pool discriminator for pre-unified entity tokens.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityType {
    Hex = 0,
    Frontier = 1,
    HandCard = 2,
    DeckCard = 3,
    DiscardCard = 4,
    PlayAreaOrModifier = 5,
    Unit = 6,
    Skill = 7,
    Offer = 8,
    CombatEnemy = 9,
    OtherPlayer = 10,
}

impl EntityType {
    pub const ALL: [Self; NUM_ENTITY_TYPES_V2] = [
        Self::Hex,
        Self::Frontier,
        Self::HandCard,
        Self::DeckCard,
        Self::DiscardCard,
        Self::PlayAreaOrModifier,
        Self::Unit,
        Self::Skill,
        Self::Offer,
        Self::CombatEnemy,
        Self::OtherPlayer,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Sub-kind of an entry in the `Offer` entity pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OfferKind {
    Unit,
    Spell,
    AdvancedAction,
    MonasteryAdvancedAction,
    CommonSkill,
    Artifact,
}

/// Pre-unified entity token emitted by `encode_state_v2`.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityTokenV2 {
    pub entity_type: EntityType,
    pub vocab_ids: [u16; 3],
    pub scalars: [f32; ENTITY_SCALAR_DIM_V2],
}

/// Complete v2 state observation for one decision perspective.
#[derive(Debug, Clone, PartialEq)]
pub struct StateFeaturesV2 {
    pub scalars: Vec<f32>,
    /// `[mode_id, current_terrain_id, current_site_type_id, hero_id (1..=7), active_tactic_card_id]`
    pub ids: [u16; 5],
    pub entities: Vec<EntityTokenV2>,
    /// Exclusive prefix-sum offsets into `entities` for each of the 11 canonical pools.
    pub pool_offsets: [u32; NUM_POOLS_V2 + 1],
}

/// Exact flat `0..E_i` entity index lookups produced alongside `StateFeaturesV2`
/// so action encoders (#1702) can resolve entity pointers in O(log n).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityIndexMap {
    pub hex_by_coord: BTreeMap<HexCoord, usize>,
    pub frontier_by_coord: BTreeMap<HexCoord, usize>,
    pub hand_by_index: Vec<usize>,
    pub deck_by_card_id: BTreeMap<String, usize>,
    pub discard_by_card_id: BTreeMap<String, usize>,
    pub play_area_by_index: Vec<usize>,
    pub modifier_by_id: BTreeMap<String, usize>,
    pub faction_token_by_index: Vec<usize>,
    pub kept_enemy_by_index: Vec<usize>,
    pub unit_by_instance_id: BTreeMap<String, usize>,
    pub own_skill_by_id: BTreeMap<String, usize>,
    pub interactive_skill_by_owner_and_id: BTreeMap<(String, String), usize>,
    pub skill_by_id: BTreeMap<String, usize>,
    pub offer_by_kind_and_index: BTreeMap<(OfferKind, usize), usize>,
    /// Maps raw index in `combat.enemies` to visible token index, or `None` when
    /// `is_summoner_hidden == true`.
    pub combat_enemy_by_raw_idx: Vec<Option<usize>>,
    pub combat_enemy_by_instance_id: BTreeMap<String, usize>,
    pub other_player_by_id: BTreeMap<String, usize>,
}

/// Encode a `Hero` variant into its canonical `1..=7` ID matching `mk_data::heroes::ALL_HEROES`.
#[inline]
pub const fn encode_hero(hero: Hero) -> u16 {
    match hero {
        Hero::Arythea => 1,
        Hero::Tovak => 2,
        Hero::Goldyx => 3,
        Hero::Norowas => 4,
        Hero::Wolfhawk => 5,
        Hero::Krang => 6,
        Hero::Braevalar => 7,
    }
}

const _: () = {
    assert!(EntityType::Hex.index() == 0);
    assert!(EntityType::OtherPlayer.index() == NUM_ENTITY_TYPES_V2 - 1);
};
