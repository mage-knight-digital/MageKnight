//! Public v2 feature types, dimension constants, and entity index map.

use std::collections::BTreeMap;

use mk_types::enums::Hero;
use mk_types::hex::HexCoord;

use crate::types::{ACTION_ID_COUNT, ACTION_SCALAR_DIM};

/// Number of global scalar features per v2 state observation.
pub const STATE_SCALAR_DIM_V2: usize = 188;

/// Number of categorical IDs in `StateFeaturesV2.ids`.
pub const STATE_ID_COUNT_V2: usize = 5;

/// Number of categorical IDs per `EntityTokenV2.vocab_ids`.
pub const ENTITY_ID_COUNT_V2: usize = 3;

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
    pub vocab_ids: [u16; ENTITY_ID_COUNT_V2],
    pub scalars: [f32; ENTITY_SCALAR_DIM_V2],
}

/// Complete v2 state observation for one decision perspective.
#[derive(Debug, Clone, PartialEq)]
pub struct StateFeaturesV2 {
    pub scalars: Vec<f32>,
    /// `[mode_id, current_terrain_id, current_site_type_id, hero_id (1..=7), active_tactic_card_id]`
    pub ids: [u16; STATE_ID_COUNT_V2],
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

/// Zero-allocation borrowed entity index map used on the hot `encode_step_v2` path.
///
/// Avoids all heap `String` and `BTreeMap` node allocations per env per step:
/// - `hex_by_coord` and `frontier_by_coord` are pushed in sorted `(q, r)` order for O(log n) lookup.
/// - Small string/offer tables (typically 0–15 entries) use contiguous `Vec`s in L1 cache.
#[derive(Debug, Default)]
pub(crate) struct BorrowedEntityIndexMap<'a> {
    pub hex_by_coord: Vec<(HexCoord, usize)>,
    pub frontier_by_coord: Vec<(HexCoord, usize)>,
    pub hand_by_index: Vec<usize>,
    pub deck_by_card_id: Vec<(&'a str, usize)>,
    pub discard_by_card_id: Vec<(&'a str, usize)>,
    pub play_area_by_index: Vec<usize>,
    pub modifier_by_id: Vec<(&'a str, usize)>,
    pub faction_token_by_index: Vec<usize>,
    pub kept_enemy_by_index: Vec<usize>,
    pub unit_by_instance_id: Vec<(&'a str, usize)>,
    pub own_skill_by_id: Vec<(&'a str, usize)>,
    pub interactive_skill_by_owner_and_id: Vec<((&'a str, &'a str), usize)>,
    pub skill_by_id: Vec<(&'a str, usize)>,
    pub offer_by_kind_and_index: Vec<((OfferKind, usize), usize)>,
    pub combat_enemy_by_raw_idx: Vec<Option<usize>>,
    pub combat_enemy_by_instance_id: Vec<(&'a str, usize)>,
    pub other_player_by_id: Vec<(&'a str, usize)>,
}

impl<'a> BorrowedEntityIndexMap<'a> {
    #[inline]
    pub fn insert_skill_if_absent(&mut self, skill_id: &'a str, idx: usize) {
        if !self.skill_by_id.iter().any(|(k, _)| *k == skill_id) {
            self.skill_by_id.push((skill_id, idx));
        }
    }

    pub fn into_owned(self) -> EntityIndexMap {
        EntityIndexMap {
            hex_by_coord: self.hex_by_coord.into_iter().collect(),
            frontier_by_coord: self.frontier_by_coord.into_iter().collect(),
            hand_by_index: self.hand_by_index,
            deck_by_card_id: self
                .deck_by_card_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            discard_by_card_id: self
                .discard_by_card_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            play_area_by_index: self.play_area_by_index,
            modifier_by_id: self
                .modifier_by_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            faction_token_by_index: self.faction_token_by_index,
            kept_enemy_by_index: self.kept_enemy_by_index,
            unit_by_instance_id: self
                .unit_by_instance_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            own_skill_by_id: self
                .own_skill_by_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            interactive_skill_by_owner_and_id: self
                .interactive_skill_by_owner_and_id
                .into_iter()
                .map(|((o, s), v)| ((o.to_string(), s.to_string()), v))
                .collect(),
            skill_by_id: self
                .skill_by_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            offer_by_kind_and_index: self.offer_by_kind_and_index.into_iter().collect(),
            combat_enemy_by_raw_idx: self.combat_enemy_by_raw_idx,
            combat_enemy_by_instance_id: self
                .combat_enemy_by_instance_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            other_player_by_id: self
                .other_player_by_id
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        }
    }
}

/// Read-only entity index lookup shared by the public owned `EntityIndexMap` API
/// (`encode_state_v2` / `resolve_action_entity_pointers`) and the zero-allocation
/// `BorrowedEntityIndexMap` hot path (`encode_step_v2`).
pub(crate) trait EntityLookup {
    fn hex(&self, coord: &HexCoord) -> Option<usize>;
    fn frontier(&self, coord: &HexCoord) -> Option<usize>;
    fn hand(&self, idx: usize) -> Option<usize>;
    fn deck_card(&self, card_id: &str) -> Option<usize>;
    fn discard_card(&self, card_id: &str) -> Option<usize>;
    fn play_area(&self, idx: usize) -> Option<usize>;
    fn faction_token(&self, idx: usize) -> Option<usize>;
    fn kept_enemy(&self, idx: usize) -> Option<usize>;
    fn unit(&self, instance_id: &str) -> Option<usize>;
    fn own_skill(&self, skill_id: &str) -> Option<usize>;
    fn interactive_skill(&self, owner_id: &str, skill_id: &str) -> Option<usize>;
    fn skill(&self, skill_id: &str) -> Option<usize>;
    fn offer(&self, kind: OfferKind, idx: usize) -> Option<usize>;
    fn combat_enemy_raw(&self, raw_idx: usize) -> Option<usize>;
    fn combat_enemy(&self, instance_id: &str) -> Option<usize>;
    fn other_player(&self, player_id: &str) -> Option<usize>;
}

impl EntityLookup for EntityIndexMap {
    #[inline]
    fn hex(&self, coord: &HexCoord) -> Option<usize> {
        self.hex_by_coord.get(coord).copied()
    }
    #[inline]
    fn frontier(&self, coord: &HexCoord) -> Option<usize> {
        self.frontier_by_coord.get(coord).copied()
    }
    #[inline]
    fn hand(&self, idx: usize) -> Option<usize> {
        self.hand_by_index.get(idx).copied()
    }
    #[inline]
    fn deck_card(&self, card_id: &str) -> Option<usize> {
        self.deck_by_card_id.get(card_id).copied()
    }
    #[inline]
    fn discard_card(&self, card_id: &str) -> Option<usize> {
        self.discard_by_card_id.get(card_id).copied()
    }
    #[inline]
    fn play_area(&self, idx: usize) -> Option<usize> {
        self.play_area_by_index.get(idx).copied()
    }
    #[inline]
    fn faction_token(&self, idx: usize) -> Option<usize> {
        self.faction_token_by_index.get(idx).copied()
    }
    #[inline]
    fn kept_enemy(&self, idx: usize) -> Option<usize> {
        self.kept_enemy_by_index.get(idx).copied()
    }
    #[inline]
    fn unit(&self, instance_id: &str) -> Option<usize> {
        self.unit_by_instance_id.get(instance_id).copied()
    }
    #[inline]
    fn own_skill(&self, skill_id: &str) -> Option<usize> {
        self.own_skill_by_id.get(skill_id).copied()
    }
    #[inline]
    fn interactive_skill(&self, owner_id: &str, skill_id: &str) -> Option<usize> {
        self.interactive_skill_by_owner_and_id
            .iter()
            .find(|((o, s), _)| o.as_str() == owner_id && s.as_str() == skill_id)
            .map(|(_, &v)| v)
    }
    #[inline]
    fn skill(&self, skill_id: &str) -> Option<usize> {
        self.skill_by_id.get(skill_id).copied()
    }
    #[inline]
    fn offer(&self, kind: OfferKind, idx: usize) -> Option<usize> {
        self.offer_by_kind_and_index.get(&(kind, idx)).copied()
    }
    #[inline]
    fn combat_enemy_raw(&self, raw_idx: usize) -> Option<usize> {
        self.combat_enemy_by_raw_idx.get(raw_idx).copied().flatten()
    }
    #[inline]
    fn combat_enemy(&self, instance_id: &str) -> Option<usize> {
        self.combat_enemy_by_instance_id.get(instance_id).copied()
    }
    #[inline]
    fn other_player(&self, player_id: &str) -> Option<usize> {
        self.other_player_by_id.get(player_id).copied()
    }
}

impl EntityLookup for BorrowedEntityIndexMap<'_> {
    #[inline]
    fn hex(&self, coord: &HexCoord) -> Option<usize> {
        self.hex_by_coord
            .binary_search_by_key(&(coord.q, coord.r), |(c, _)| (c.q, c.r))
            .ok()
            .map(|i| self.hex_by_coord[i].1)
    }
    #[inline]
    fn frontier(&self, coord: &HexCoord) -> Option<usize> {
        self.frontier_by_coord
            .binary_search_by_key(&(coord.q, coord.r), |(c, _)| (c.q, c.r))
            .ok()
            .map(|i| self.frontier_by_coord[i].1)
    }
    #[inline]
    fn hand(&self, idx: usize) -> Option<usize> {
        self.hand_by_index.get(idx).copied()
    }
    #[inline]
    fn deck_card(&self, card_id: &str) -> Option<usize> {
        self.deck_by_card_id
            .iter()
            .rev()
            .find(|(k, _)| *k == card_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn discard_card(&self, card_id: &str) -> Option<usize> {
        self.discard_by_card_id
            .iter()
            .rev()
            .find(|(k, _)| *k == card_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn play_area(&self, idx: usize) -> Option<usize> {
        self.play_area_by_index.get(idx).copied()
    }
    #[inline]
    fn faction_token(&self, idx: usize) -> Option<usize> {
        self.faction_token_by_index.get(idx).copied()
    }
    #[inline]
    fn kept_enemy(&self, idx: usize) -> Option<usize> {
        self.kept_enemy_by_index.get(idx).copied()
    }
    #[inline]
    fn unit(&self, instance_id: &str) -> Option<usize> {
        self.unit_by_instance_id
            .iter()
            .rev()
            .find(|(k, _)| *k == instance_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn own_skill(&self, skill_id: &str) -> Option<usize> {
        self.own_skill_by_id
            .iter()
            .rev()
            .find(|(k, _)| *k == skill_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn interactive_skill(&self, owner_id: &str, skill_id: &str) -> Option<usize> {
        self.interactive_skill_by_owner_and_id
            .iter()
            .rev()
            .find(|((o, s), _)| *o == owner_id && *s == skill_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn skill(&self, skill_id: &str) -> Option<usize> {
        self.skill_by_id
            .iter()
            .rev()
            .find(|(k, _)| *k == skill_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn offer(&self, kind: OfferKind, idx: usize) -> Option<usize> {
        self.offer_by_kind_and_index
            .iter()
            .rev()
            .find(|((k, i), _)| *k == kind && *i == idx)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn combat_enemy_raw(&self, raw_idx: usize) -> Option<usize> {
        self.combat_enemy_by_raw_idx.get(raw_idx).copied().flatten()
    }
    #[inline]
    fn combat_enemy(&self, instance_id: &str) -> Option<usize> {
        self.combat_enemy_by_instance_id
            .iter()
            .rev()
            .find(|(k, _)| *k == instance_id)
            .map(|(_, v)| *v)
    }
    #[inline]
    fn other_player(&self, player_id: &str) -> Option<usize> {
        self.other_player_by_id
            .iter()
            .rev()
            .find(|(k, _)| *k == player_id)
            .map(|(_, v)| *v)
    }
}

/// Encoded action features and entity pointers for v2 observations (#1702).
#[derive(Debug, Clone, PartialEq)]
pub struct ActionFeaturesV2 {
    /// `[action_type_id, source_id, card_id, unit_id, enemy_id, skill_id]` per action.
    pub action_ids: Vec<[u16; ACTION_ID_COUNT]>,
    /// `ACTION_SCALAR_DIM` (34) scalars per action.
    pub action_scalars: Vec<[f32; ACTION_SCALAR_DIM]>,
    /// CSR offsets (length `num_actions + 1`) into `action_target_ids`.
    pub action_target_offsets: Vec<u32>,
    /// Flat `ENEMY_VOCAB` target IDs for multi-target actions.
    pub action_target_ids: Vec<u16>,
    /// Primary target entity index in `0..E_i`, or `-1` if none.
    pub target_entity_idx: Vec<i32>,
    /// Secondary target entity index in `0..E_i` for paired actions, or `-1` if none.
    pub secondary_entity_idx: Vec<i32>,
    /// CSR offsets (length `num_actions + 1`) into `target_entity_indices`.
    pub target_entity_offsets: Vec<u32>,
    /// Flat CSR list of `0..E_i` entity pointers for multi-target actions.
    pub target_entity_indices: Vec<i32>,
}

impl Default for ActionFeaturesV2 {
    fn default() -> Self {
        Self {
            action_ids: Vec::new(),
            action_scalars: Vec::new(),
            action_target_offsets: vec![0],
            action_target_ids: Vec::new(),
            target_entity_idx: Vec::new(),
            secondary_entity_idx: Vec::new(),
            target_entity_offsets: vec![0],
            target_entity_indices: Vec::new(),
        }
    }
}

/// Complete v2 decision step: state observation + encoded legal actions.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedStepV2 {
    pub state: StateFeaturesV2,
    pub actions: ActionFeaturesV2,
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
