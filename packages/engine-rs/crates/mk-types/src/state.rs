//! Game state structures — GameState, PlayerState, CombatState, MapState.
//!
//! These are struct shells for Phase 1. Fields use the consolidated pending
//! state design (PendingQueue) instead of 20+ separate Option fields.

use std::collections::{BTreeMap, BTreeSet};

use arrayvec::ArrayVec;
use bitflags::bitflags;
use serde::{Deserialize, Serialize};

use crate::enums::*;
use crate::hex::{HexCoord, HexEdge};
use crate::ids::*;
use crate::modifier::ActiveModifier;
use crate::pending::*;
use crate::rng::RngState;

// =============================================================================
// Capacity constants
// =============================================================================

/// Max players in a game.
pub const MAX_PLAYERS: usize = 5;
/// Max enemies in a single combat.
pub const MAX_COMBAT_ENEMIES: usize = 12;
/// Max cards in hand.
pub const MAX_HAND: usize = 20;
/// Max cards in deck.
pub const MAX_DECK: usize = 40;
/// Max cards in discard pile.
pub const MAX_DISCARD: usize = 40;
/// Max cards in play area.
pub const MAX_PLAY_AREA: usize = 20;
/// Max skills per player.
pub const MAX_SKILLS: usize = 12;
/// Max mana tokens in play.
pub const MAX_MANA_TOKENS: usize = 16;
/// Max dice in source.
pub const MAX_SOURCE_DICE: usize = 8;
/// Max tiles placed on map.
pub const MAX_TILES: usize = 24;
/// Maximum enemies on a single map hex (supports scaled city levels up to 22 and level 24 Megapolis with 16 tokens).
pub const MAX_HEX_ENEMIES: usize = 16;
/// Max rampaging enemies on a hex.
pub const MAX_RAMPAGING_PER_HEX: usize = 4;
/// Max attached banners (matches MAX_UNITS; covers all 6 banners plus temporary Mysterious Box).
pub const MAX_BANNERS: usize = 8;
/// Max removed cards per player.
pub const MAX_REMOVED_CARDS: usize = 8;
/// Max time-bending set-aside cards.
pub const MAX_SET_ASIDE_CARDS: usize = 8;
/// Max units recruited this interaction.
pub const MAX_RECRUITED_THIS_INTERACTION: usize = 4;
/// Max available tactics.
pub const MAX_TACTICS: usize = 12;

// =============================================================================
// PlayerFlags — packed boolean fields
// =============================================================================

bitflags! {
    /// Boolean player state packed into a u32 bitfield.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct PlayerFlags: u32 {
        const KNOCKED_OUT                       = 1 << 0;
        const USED_MANA_FROM_SOURCE             = 1 << 1;
        const HAS_MOVED_THIS_TURN               = 1 << 2;
        const HAS_TAKEN_ACTION_THIS_TURN        = 1 << 3;
        const HAS_COMBATTED_THIS_TURN           = 1 << 4;
        const PLAYED_CARD_FROM_HAND_THIS_TURN   = 1 << 5;
        const HAS_PLUNDERED_THIS_TURN           = 1 << 6;
        const HAS_RECRUITED_UNIT_THIS_TURN      = 1 << 7;
        const IS_RESTING                        = 1 << 8;
        const HAS_RESTED_THIS_TURN              = 1 << 9;
        const WOUND_IMMUNITY_ACTIVE             = 1 << 10;
        const ROUND_ORDER_TOKEN_FLIPPED         = 1 << 11;
        const IS_TIME_BENT_TURN                 = 1 << 12;
        const BANNER_OF_PROTECTION_ACTIVE       = 1 << 13;
        const CRYSTAL_MASTERY_POWERED_ACTIVE    = 1 << 14;
        const TACTIC_FLIPPED                    = 1 << 15;
        const BEFORE_TURN_TACTIC_PENDING        = 1 << 16;
        const REPUTATION_BONUS_APPLIED_THIS_TURN = 1 << 17;
        const IS_INTERACTING                   = 1 << 18;
        const DISCARDED_CARD_THIS_TURN         = 1 << 19;
        const IS_PEACEFUL_MOMENT_HEALING       = 1 << 20;
        const PEACEFUL_MOMENT_ALLOW_REFRESH    = 1 << 21;
        const IS_OUT_OF_TURN_LIMITED_COMBAT     = 1 << 22;
        const TOOK_TURN_IN_ADVANCE              = 1 << 23;
        const PURSUIT_RESOLVED_THIS_TURN        = 1 << 24;
        /// Druid Nights: player ended movement (e.g. by marking a Magical Glade), blocking
        /// further Move/Explore/ChallengeRampaging this turn while keeping Actions legal.
        const MOVEMENT_ENDED_THIS_TURN          = 1 << 25;
        const ELIMINATED                        = 1 << 26;
        /// Set when Sparing Power is used (stash or take) during the current turn or pre-attendance window.
        const SPARING_POWER_USED_THIS_TURN      = 1 << 27;
        /// Set once the player executes a turn-committing action after start-of-turn (§1e) effects.
        const HAS_LEFT_TURN_START               = 1 << 28;
        /// Set while a `CardBoost` (*Concentration* / *Will Focus*) target card is resolving so
        /// *Fire Gem*, *Ice Shard*, and *Ghostly Elixir* reject combo effects even after
        /// `source_card_id` is attributed to the boosted card.
        const CARD_BOOST_COMBO_ACTIVE           = 1 << 29;
    }
}

// Manual serde for PlayerFlags as a u32 value.
impl Serialize for PlayerFlags {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.bits().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PlayerFlags {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bits = u32::deserialize(deserializer)?;
        Ok(PlayerFlags::from_bits_truncate(bits))
    }
}

// =============================================================================
// Sub-types
// =============================================================================

/// Mana token in play area.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ManaToken {
    pub color: ManaColor,
    pub source: ManaTokenSource,
    pub cannot_power_spells: bool,
}

impl ManaToken {
    /// Whether this token was created by an immediate-spend effect (e.g. Arythea's Invocation)
    /// and must be spent before unrelated turn actions.
    pub fn is_immediate_spend(&self) -> bool {
        self.source == ManaTokenSource::Immediate
    }
}

/// Mana token source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManaTokenSource {
    Die,
    Crystal,
    Effect,
    /// Ephemeral mana token (e.g. Arythea's Invocation) that must be spent immediately.
    Immediate,
}

/// Crystal inventory (max 3 each).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Crystals {
    pub red: u8,
    pub blue: u8,
    pub green: u8,
    pub white: u8,
}

/// Elemental attack values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ElementalValues {
    pub physical: u32,
    pub fire: u32,
    pub ice: u32,
    pub cold_fire: u32,
}

impl ElementalValues {
    pub fn total(&self) -> u32 {
        self.physical + self.fire + self.ice + self.cold_fire
    }
}

/// Accumulated attack by type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AccumulatedAttack {
    pub normal: u32,
    pub ranged: u32,
    pub siege: u32,
    pub normal_elements: ElementalValues,
    pub ranged_elements: ElementalValues,
    pub siege_elements: ElementalValues,
}

/// Combat accumulator — tracks attack/block values from played cards.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CombatAccumulator {
    pub attack: AccumulatedAttack,
    pub assigned_attack: AccumulatedAttack,
    pub block: u32,
    pub block_elements: ElementalValues,
    pub swift_block_elements: ElementalValues,
    pub assigned_block: u32,
    pub assigned_block_elements: ElementalValues,
}

/// Skill cooldown tracking.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SkillCooldowns {
    pub used_this_round: Vec<SkillId>,
    pub used_this_turn: Vec<SkillId>,
    pub used_this_combat: Vec<SkillId>,
    pub active_until_next_turn: Vec<SkillId>,
}

/// Skill flip state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SkillFlipState {
    pub flipped_skills: Vec<SkillId>,
}

/// Master of Chaos state (Krang).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MasterOfChaosState {
    pub position: ManaColor,
    pub free_rotate_available: bool,
}

/// Banner attachment.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct BannerAttachment {
    pub banner_id: CardId,
    pub unit_instance_id: UnitInstanceId,
    pub is_used_this_round: bool,
}

/// Kept enemy token (Puppet Master).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct KeptEnemyToken {
    pub enemy_id: EnemyId,
    /// Underlying pile token ID for `MapToken` / `VolkareTroop` enemies (`None` for `EncounterOnly`).
    #[serde(default)]
    pub token_id: Option<EnemyTokenId>,
    pub name: String,
    pub attack: u32,
    pub attack_element: Element,
    pub armor: u32,
}

/// Tactic-specific persistent state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TacticState {
    pub stored_mana_die: Option<StoredManaDie>,
    pub mana_steal_used_this_turn: bool,
    pub sparing_power_stored: Vec<CardId>,
    pub extra_turn_pending: bool,
    pub mana_search_used_this_turn: bool,
}

/// Stored mana die for Mana Steal tactic.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StoredManaDie {
    pub die_id: SourceDieId,
    pub color: ManaColor,
}

/// Mysterious Box per-turn tracking.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MysteriousBoxState {
    pub revealed_artifact_id: CardId,
    pub used_as: MysteriousBoxUsage,
    pub played_card_from_hand_before_play: bool,
}

/// Mysterious Box usage mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MysteriousBoxUsage {
    Unused,
    Basic,
    Powered,
    Banner,
}

/// Wounds received this turn tracking (Banner of Protection).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WoundsReceived {
    pub hand: u32,
    pub discard: u32,
}

/// Player unit instance.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlayerUnit {
    pub instance_id: UnitInstanceId,
    pub unit_id: UnitId,
    pub level: u8,
    pub state: UnitState,
    pub wounded: bool,
    /// True when the unit has a second wound card from a Poison attack (needs healing twice).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub poisoned: bool,
    pub used_resistance_this_combat: bool,
    pub used_ability_indices: Vec<u32>,
    pub mana_token: Option<ManaToken>,
}

impl PlayerUnit {
    /// Number of Wound cards currently on this unit (0 = healthy, 1 = wounded, 2 = poisoned).
    pub fn wound_count(&self) -> u8 {
        if !self.wounded {
            0
        } else if self.poisoned {
            2
        } else {
            1
        }
    }

    /// Remove a single Wound card from this unit.
    /// A poisoned unit (2 wounds) becomes normally wounded (1 wound remaining).
    /// Returns true if a wound was removed.
    pub fn heal_one_wound(&mut self) -> bool {
        if !self.wounded {
            return false;
        }
        if self.poisoned {
            self.poisoned = false;
        } else {
            self.wounded = false;
        }
        true
    }

    /// Remove all Wound cards from this unit (e.g., Banner of Fortitude powered).
    pub fn heal_completely(&mut self) {
        self.wounded = false;
        self.poisoned = false;
    }

    /// Apply a Poison attack wound (places 2 Wound cards on the unit).
    pub fn apply_poison_wound(&mut self) {
        self.wounded = true;
        self.poisoned = true;
    }
}

// =============================================================================
// PlayerState
// =============================================================================

/// Next stage of an end turn that may pause for a choice.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "SerializedEndTurnStage", into = "SerializedEndTurnStage")]
pub enum EndTurnStage {
    #[default]
    Start,
    ScheduledEffects,
    BannerProtection,
    SourceOpening,
    /// Druid Nights: resolve queued end-of-turn crystal rolls from Incantation before level-ups.
    IncantationCrystalRolls,
    PrepareLevelUps,
    /// Resolve deferred combat rewards after level-ups grant new Command tokens and before card draw-up.
    CombatRewards,
    LevelUpRewards,
    AfterLongNight,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SerializedEndTurnStage {
    LegacyStep(u8),
    Continuation(EndTurnContinuation),
}

// Older readers accept any byte. A named continuation requires a reader that supports it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EndTurnContinuation {
    IncantationCrystalRolls,
    CombatRewards,
    LevelUpRewards,
    AfterLongNight,
}

impl From<EndTurnStage> for SerializedEndTurnStage {
    fn from(stage: EndTurnStage) -> Self {
        match stage {
            EndTurnStage::Start => Self::LegacyStep(0),
            EndTurnStage::ScheduledEffects => Self::LegacyStep(1),
            EndTurnStage::BannerProtection => Self::LegacyStep(2),
            EndTurnStage::SourceOpening => Self::LegacyStep(3),
            EndTurnStage::IncantationCrystalRolls => {
                Self::Continuation(EndTurnContinuation::IncantationCrystalRolls)
            }
            EndTurnStage::PrepareLevelUps => Self::LegacyStep(4),
            EndTurnStage::CombatRewards => Self::Continuation(EndTurnContinuation::CombatRewards),
            EndTurnStage::LevelUpRewards => Self::Continuation(EndTurnContinuation::LevelUpRewards),
            EndTurnStage::AfterLongNight => Self::Continuation(EndTurnContinuation::AfterLongNight),
        }
    }
}

impl TryFrom<SerializedEndTurnStage> for EndTurnStage {
    type Error = &'static str;

    fn try_from(stage: SerializedEndTurnStage) -> Result<Self, Self::Error> {
        match stage {
            SerializedEndTurnStage::LegacyStep(0) => Ok(Self::Start),
            SerializedEndTurnStage::LegacyStep(1) => Ok(Self::ScheduledEffects),
            SerializedEndTurnStage::LegacyStep(2) => Ok(Self::BannerProtection),
            SerializedEndTurnStage::LegacyStep(3) => Ok(Self::SourceOpening),
            SerializedEndTurnStage::LegacyStep(4) => Ok(Self::PrepareLevelUps),
            SerializedEndTurnStage::LegacyStep(_) => Err("invalid end-turn stage"),
            SerializedEndTurnStage::Continuation(EndTurnContinuation::IncantationCrystalRolls) => {
                Ok(Self::IncantationCrystalRolls)
            }
            SerializedEndTurnStage::Continuation(EndTurnContinuation::CombatRewards) => {
                Ok(Self::CombatRewards)
            }
            SerializedEndTurnStage::Continuation(EndTurnContinuation::LevelUpRewards) => {
                Ok(Self::LevelUpRewards)
            }
            SerializedEndTurnStage::Continuation(EndTurnContinuation::AfterLongNight) => {
                Ok(Self::AfterLongNight)
            }
        }
    }
}

/// Pre-combat Move-spending state after announcing entry to a Maze or Labyrinth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MazeEntryState {
    pub hex_coord: HexCoord,
    pub site_type: SiteType,
    pub chosen_unit_instance_id: Option<UnitInstanceId>,
    pub baseline_move_points: u32,
}

fn default_fame_multiplier() -> u32 {
    1
}

pub(crate) fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// Full player state. Uses `PendingQueue` instead of 20+ separate Option fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    pub hero: Hero,
    /// Team assignment in 4-player 2v2 Team Game mode (`None` in solo/free-for-all/coop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<Team>,

    // Position
    pub position: Option<HexCoord>,
    /// Ordered sequence of hexes visited during the current turn (starting from the
    /// pre-move origin on the first move), used by Forced Withdrawal at EndTurn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turn_move_history: Vec<HexCoord>,

    // Fame & Level
    pub fame: i32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub relic_pieces: u32,
    pub level: u32,
    /// Highest level whose Blitz `fame_per_level_crossed` bonus has already been processed
    /// when ahead of `level`. Kept `0` whenever caught up with `level` so serde omits it
    /// via `skip_serializing_if = "is_zero_u32"`.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub blitz_bonus_level: u32,
    pub reputation: i8,

    // Combat stats (derived from level, cached)
    pub armor: u32,
    pub hand_limit: u32,
    pub command_tokens: u32,

    // Cards
    pub hand: Vec<CardId>,
    pub deck: Vec<CardId>,
    pub discard: Vec<CardId>,
    pub play_area: Vec<CardId>,
    pub removed_cards: Vec<CardId>,
    /// Secret set-aside Advanced Action cards drafted at the start of the game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drafted_aa_cards: Vec<CardId>,
    /// Set when `PityWoundChoice` defers a Day-round `DraftedAaDeckInsert` until resolved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending_drafted_aa_insert: bool,

    // Units
    pub units: ArrayVec<PlayerUnit, MAX_UNITS>,
    pub bonds_of_loyalty_unit_instance_id: Option<UnitInstanceId>,
    pub attached_banners: ArrayVec<BannerAttachment, MAX_BANNERS>,

    // Skills
    pub skills: Vec<SkillId>,
    pub skill_cooldowns: SkillCooldowns,
    pub skill_flip_state: SkillFlipState,
    pub remaining_hero_skills: Vec<SkillId>,
    pub master_of_chaos_state: Option<MasterOfChaosState>,

    // Puppet Master
    pub kept_enemy_tokens: Vec<KeptEnemyToken>,
    /// Non-summoned enemies defeated by this player this turn, eligible to be kept via Puppet Master.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keepable_enemy_tokens: Vec<KeptEnemyToken>,

    // Faction Tokens (Shades of Tezla)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faction_tokens: Vec<OwnedFactionToken>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_faction_tokens_this_turn: Vec<FactionTokenId>,

    // Crystals
    pub crystals: Crystals,
    pub spent_crystals_this_turn: Crystals,

    // Tactics
    pub selected_tactic: Option<TacticId>,
    pub tactic_state: TacticState,

    // Mana
    pub pure_mana: Vec<ManaToken>,
    pub used_die_ids: Vec<SourceDieId>,
    pub mana_draw_die_ids: Vec<SourceDieId>,
    pub mana_used_this_turn: Vec<ManaColor>,

    // Combat accumulator
    pub combat_accumulator: CombatAccumulator,

    // Turn tracking
    pub move_points: u32,
    pub influence_points: u32,
    pub healing_points: u32,
    pub enemies_defeated_this_turn: u32,
    pub cards_played_this_turn: u8,
    pub wounds_healed_from_hand_this_turn: u32,
    pub units_healed_this_turn: Vec<UnitInstanceId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units_attacked_or_blocked_this_turn: Vec<UnitInstanceId>,
    pub units_recruited_this_interaction: Vec<UnitId>,
    /// Instance IDs of units recruited during the current turn (via RecruitUnit or FreeRecruit).
    /// Cleared at turn end alongside `HAS_RECRUITED_UNIT_THIS_TURN`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units_recruited_this_turn: Vec<UnitInstanceId>,
    pub spell_colors_cast_this_turn: Vec<ManaColor>,
    pub spells_cast_by_color_this_turn: BTreeMap<ManaColor, u32>,
    pub meditation_hand_limit_bonus: u32,

    // Wounds
    pub wounds_received_this_turn: WoundsReceived,

    // Time Bending
    pub time_bending_set_aside_cards: Vec<CardId>,

    // Mysterious Box
    pub mysterious_box_state: Option<MysteriousBoxState>,

    // Maze / Labyrinth pre-combat Move-spending state
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maze_entry: Option<MazeEntryState>,

    /// Origin hex of the player's most recent move this turn (used for PvP draw withdrawal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move_from: Option<HexCoord>,

    // End-turn artifact tracking
    pub end_turn_step: EndTurnStage,
    pub scheduled_card_effects: Vec<crate::effect::ScheduledCardEffect>,
    /// Queued crystal die rolls from Druid Nights Incantation, resolved at end of turn.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub pending_incantation_crystal_rolls: u32,

    // Packed boolean flags
    pub flags: PlayerFlags,

    // === Consolidated pending state ===
    pub pending: PendingQueue,
}

impl PlayerState {
    /// Whether the player holds an immediate-spend mana token that must be spent now.
    pub fn has_immediate_spend_mana(&self) -> bool {
        self.pure_mana.iter().any(ManaToken::is_immediate_spend)
    }

    /// Draw and return the top card of the player's deed deck (index 0).
    pub fn draw_top(&mut self) -> Option<CardId> {
        if self.deck.is_empty() {
            None
        } else {
            Some(self.deck.remove(0))
        }
    }

    /// Place a card on the top of the player's deed deck (index 0).
    pub fn put_on_deck_top(&mut self, card: CardId) {
        self.deck.insert(0, card);
    }

    /// Place a card on the bottom of the player's deed deck (back).
    pub fn put_on_deck_bottom(&mut self, card: CardId) {
        self.deck.push(card);
    }
}

// =============================================================================
// Combat Types
// =============================================================================

/// Canonical combat instance ID for General Volkare's personal attack participant.
pub const VOLKARE_COMBAT_INSTANCE_ID: &str = "volkare_0";

pub const MAX_FACTION_LEADER_LEVEL: u8 = 12;

fn leader_level_at_least<'de, D: serde::Deserializer<'de>>(d: D, min: u8) -> Result<u8, D::Error> {
    let level = u8::deserialize(d)?;
    if !(min..=MAX_FACTION_LEADER_LEVEL).contains(&level) {
        return Err(serde::de::Error::custom(format!("invalid faction leader level {level}")));
    }
    Ok(level)
}

fn deserialize_leader_level<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    leader_level_at_least(d, 1)
}

/// A defeated leader has no level marker, so the current level alone may be 0.
fn deserialize_current_leader_level<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    leader_level_at_least(d, 0)
}

/// Persistent scenario marker. Combat snapshots its starting level in the origin.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FactionLeaderState {
    pub faction: Faction,
    #[serde(deserialize_with = "deserialize_leader_level")]
    pub initial_level: u8,
    /// Level marker position; `0` once the leader is defeated and the marker removed.
    #[serde(deserialize_with = "deserialize_current_leader_level")]
    pub current_level: u8,
    pub marked_levels: BTreeMap<u8, PlayerId>,
    pub position: Option<HexCoord>,
    pub defeated: bool,
}

impl FactionLeaderState {
    /// Levels a new attack may still mark, highest first (reduction order).
    /// Empty once the leader is defeated.
    pub fn remaining_unmarked_levels(&self) -> Vec<u8> {
        if self.defeated || self.current_level == 0 {
            return Vec::new();
        }
        (1..=self.current_level)
            .rev()
            .filter(|level| !self.marked_levels.contains_key(level))
            .collect()
    }

    /// Highest unmarked level at or below `current_level`: where the marker lands
    /// when combat ends. `None` once level 1 is marked.
    pub fn next_unmarked_level(&self) -> Option<u8> {
        if self.defeated || self.current_level == 0 {
            return None;
        }
        (1..=self.current_level)
            .rev()
            .find(|level| !self.marked_levels.contains_key(level))
    }
}

/// Provenance of a combat enemy — keeps map-linked tokens, summoned tokens,
/// Volkare troops/personal attack, and encounter-only enemies distinct during combat cleanup.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CombatEnemyOrigin {
    /// Linked to a specific enemy token on a specific map hex.
    MapToken {
        hex_coord: HexCoord,
        token_id: EnemyTokenId,
    },
    /// Summoned during combat from the enemy token piles (never placed on a map hex).
    Summoned {
        token_id: EnemyTokenId,
        color: EnemyColor,
    },
    /// Defeated summoned enemy whose token has already been returned to its discard pile.
    SummonedReturned,
    /// Encounter-only enemy not linked to any map hex (e.g., synthetic/training combat).
    EncounterOnly {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token_id: Option<EnemyTokenId>,
    },
    /// Large scenario dial, never drawn from an enemy pile.
    FactionLeader {
        faction: Faction,
        #[serde(deserialize_with = "deserialize_leader_level")]
        level: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hex_coord: Option<HexCoord>,
    },
    /// Enemy token drawn from `VolkareState.army`.
    VolkareTroop { token_id: EnemyTokenId },
    /// General Volkare's personal attack participant (untargetable, immune to special effects).
    VolkarePersonal { die_color: ManaColor },
    /// Pursuing enemy token tracked in `GameState::pursuing_enemies` (Shades of Tezla).
    Pursuer {
        pursuer_id: u64,
        token_id: EnemyTokenId,
        color: EnemyColor,
    },
    /// Enemy drawn for a Druid Nights Incantation (not summoned; always returns to discard).
    Incantation {
        token_id: EnemyTokenId,
        color: EnemyColor,
    },
}

impl CombatEnemyOrigin {
    /// Underlying enemy token identity, if this combat enemy originated from a concrete token.
    pub fn token_id(&self) -> Option<&EnemyTokenId> {
        match self {
            CombatEnemyOrigin::MapToken { token_id, .. }
            | CombatEnemyOrigin::Summoned { token_id, .. }
            | CombatEnemyOrigin::VolkareTroop { token_id }
            | CombatEnemyOrigin::Pursuer { token_id, .. }
            | CombatEnemyOrigin::Incantation { token_id, .. } => Some(token_id),
            CombatEnemyOrigin::EncounterOnly { token_id } => token_id.as_ref(),
            CombatEnemyOrigin::SummonedReturned
            | CombatEnemyOrigin::FactionLeader { .. }
            | CombatEnemyOrigin::VolkarePersonal { .. } => None,
        }
    }
}

impl Default for CombatEnemyOrigin {
    fn default() -> Self {
        Self::EncounterOnly { token_id: None }
    }
}

/// Enemy instance in combat.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CombatEnemy {
    pub instance_id: CombatInstanceId,
    pub enemy_id: EnemyId,
    pub is_blocked: bool,
    pub is_defeated: bool,
    pub damage_assigned: bool,
    pub is_required_for_conquest: bool,
    pub summoned_by_instance_id: Option<CombatInstanceId>,
    pub is_summoner_hidden: bool,
    pub attacks_blocked: Vec<bool>,
    pub attacks_damage_assigned: Vec<bool>,
    pub attacks_cancelled: Vec<bool>,
    #[serde(default)]
    pub origin: CombatEnemyOrigin,
}

impl CombatEnemy {
    pub fn is_faction_leader(&self) -> bool {
        matches!(self.origin, CombatEnemyOrigin::FactionLeader { .. })
    }

    /// Whether this enemy was summoned during combat rather than originating on a hex/encounter.
    pub fn is_summoned(&self) -> bool {
        self.summoned_by_instance_id.is_some()
            || matches!(
                self.origin,
                CombatEnemyOrigin::Summoned { .. } | CombatEnemyOrigin::SummonedReturned
            )
    }

    /// Whether this participant is General Volkare's personal attack.
    pub fn is_volkare(&self) -> bool {
        matches!(self.origin, CombatEnemyOrigin::VolkarePersonal { .. })
    }

    /// Whether this enemy is one of General Volkare's army troops.
    pub fn is_volkare_troop(&self) -> bool {
        matches!(self.origin, CombatEnemyOrigin::VolkareTroop { .. })
    }

    pub fn token_id(&self) -> Option<&EnemyTokenId> {
        self.origin.token_id()
    }

    /// Whether `attack_index` has been prevented (blocked or cancelled).
    pub fn attack_is_prevented(&self, index: usize) -> bool {
        self.attacks_blocked.get(index).copied().unwrap_or(false)
            || self.attacks_cancelled.get(index).copied().unwrap_or(false)
    }

    /// Whether `attack_index` still needs damage assigned (not blocked, cancelled, or assigned).
    pub fn attack_awaits_assignment(&self, attack_index: usize) -> bool {
        !self.attack_is_prevented(attack_index)
            && !self
                .attacks_damage_assigned
                .get(attack_index)
                .copied()
                .unwrap_or(true)
    }
}

/// Full combat state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatState {
    pub phase: CombatPhase,
    pub enemies: Vec<CombatEnemy>,
    pub wounds_this_combat: u32,
    pub wounds_added_to_hand_this_combat: bool,
    pub fame_gained: u32,
    pub is_at_fortified_site: bool,
    #[serde(default)]
    pub is_wall_fortified: bool,
    /// When non-empty, scopes wall fortification to these specific enemy instances
    /// (used when a combat mixes walled and unwalled enemies, e.g. multi-rampaging
    /// challenges or an unwalled assault with an optionally added walled rampager).
    /// When empty, `is_wall_fortified` applies at combat scope.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub wall_fortified_enemy_ids: BTreeSet<CombatInstanceId>,
    pub units_allowed: bool,
    /// When set (Maze/Labyrinth with a chosen unit), only this unit instance may participate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_unit_instance_id: Option<UnitInstanceId>,
    /// Chosen path when fighting inside a Maze or Labyrinth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maze_path: Option<MazePath>,
    pub night_mana_rules: bool,
    pub assault_origin: Option<HexCoord>,
    pub combat_hex_coord: Option<HexCoord>,
    pub all_damage_blocked_this_phase: bool,
    pub discard_enemies_on_failure: bool,
    pub combat_context: CombatContext,
    /// Per-enemy defeat Fame multiplier (`1` default, `2` for Druid Nights Incantation).
    #[serde(default = "default_fame_multiplier")]
    pub fame_multiplier: u32,

    // Per-enemy attack bonuses (Forked Lightning, Sorcerers bundled ranged, Dueling).
    // Attack in these entries only counts when the keyed enemy is in the declared target set.
    pub per_enemy_attack: BTreeMap<String, AccumulatedAttack>,

    // Maps keyed by enemy instance ID
    /// Legacy saves recorded a total reduction for each enemy.
    pub cumbersome_reductions: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cumbersome_attack_reductions: BTreeMap<String, BTreeMap<usize, u32>>,
    /// Per-attack damage already absorbed by units during AssignDamage
    /// (`enemy_instance_id -> attack_index -> absorbed`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attack_damage_absorbed: BTreeMap<String, BTreeMap<usize, u32>>,
    pub used_defend: BTreeMap<String, String>,
    pub defend_bonuses: BTreeMap<String, u32>,
    pub vampiric_armor_bonus: BTreeMap<String, u32>,
    /// Legacy saves recorded Thugs payment by unit instance ID only.
    #[serde(default)]
    pub paid_thugs_damage_influence: BTreeMap<String, bool>,
    /// Per-player Thugs unit instances whose 2-Influence damage absorption fee has been paid this combat.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub paid_thugs_damage_influence_by_player: BTreeMap<PlayerId, BTreeSet<UnitInstanceId>>,
    pub damage_redirects: BTreeMap<String, String>,

    // Cooperative assault
    pub enemy_assignments: Option<BTreeMap<String, Vec<String>>>,
    /// Cooperative assault participants in cyclic Round Order starting with the proposer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cooperative_participants: Vec<PlayerId>,
    /// Index into `cooperative_participants` for the currently active fighter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_cooperative_participant_idx: Option<usize>,
    /// Single unconsumed 2-Influence Heroes assault activation credit for the active player,
    /// consumed when a Heroes unit is activated during an assault.
    pub paid_heroes_assault_influence: bool,

    // Target declarations
    pub declared_attack_targets: Option<Vec<CombatInstanceId>>,
    pub declared_attack_type: Option<CombatType>,

    // Damage assignment tracking
    pub has_paralyze_damage_to_hero: bool,
    /// Wounds taken to hand by each player during this combat (used for knockout threshold).
    /// Poison discard wounds are excluded per Mage Knight rules.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wounds_to_hand_by_player: BTreeMap<PlayerId, u32>,
    /// Players who added a non-enemy wound to their hand during pre-Attack combat phases
    /// (`RangedSiege`, `Block`, `AssignDamage`). Tracked separately from
    /// `wounds_to_hand_by_player` so self-inflicted card wounds suppress *Dodge and Weave*
    /// without counting toward enemy-attack Knockout.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub non_enemy_wounds_to_hand_pre_attack: BTreeSet<PlayerId>,

    /// Per-phase non-summoned enemy defeat count for `BowPhaseFameTracking`.
    /// Cleared at every combat phase transition.
    pub phase_defeats: u32,

    // City defender bonuses (based on city color; secondary set for Megapolis)
    pub city_color: Option<BasicManaColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_city_color: Option<BasicManaColor>,

    /// Chronological enemy defeat log (`(enemy_instance_id, defeating_player_id)`),
    /// used to attribute city shields and tie-break City Leadership accurately.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defeat_order: Vec<(CombatInstanceId, PlayerId)>,

    /// `(leader instance, player)` pairs that already made their one attack on that
    /// Faction Leader this combat phase. Cleared when a new attack phase opens.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub faction_leader_attacked_in_phase: BTreeSet<(CombatInstanceId, PlayerId)>,

    /// Faction Leaders in this combat whose levels were all marked by an earlier
    /// cooperative participant. They still fight (and attack) but cannot be targeted.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub exhausted_leader_ids: BTreeSet<CombatInstanceId>,

    /// Optional Interactive Combat variant state (single-enemy non-cooperative, non-PvP, non-Volkare fights).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactive_combat: Option<InteractiveCombatState>,
}

/// Reveal progression for the Interactive Combat variant's hidden spare mana die.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum InteractiveCombatRevealStatus {
    AwaitingSelection,
    RuledOutWhite,
    RuledOutRed,
    Revealed,
}

/// State for the Interactive Combat variant (`#488`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InteractiveCombatState {
    pub overseer_id: PlayerId,
    pub target_enemy_instance_id: CombatInstanceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_color: Option<ManaColor>,
    pub reveal_status: InteractiveCombatRevealStatus,
    #[serde(default)]
    pub bonus_fame_settled: bool,
}

impl InteractiveCombatState {
    /// Whether the chosen spare mana die grants `+1` Fame on defeating the target enemy.
    pub fn grants_fame_bonus(&self) -> bool {
        matches!(
            self.selected_color,
            Some(ManaColor::White | ManaColor::Red | ManaColor::Blue)
        )
    }
}

impl Default for CombatState {
    fn default() -> Self {
        Self {
            phase: CombatPhase::RangedSiege,
            enemies: Vec::new(),
            wounds_this_combat: 0,
            wounds_added_to_hand_this_combat: false,
            fame_gained: 0,
            is_at_fortified_site: false,
            is_wall_fortified: false,
            wall_fortified_enemy_ids: BTreeSet::new(),
            units_allowed: true,
            allowed_unit_instance_id: None,
            maze_path: None,
            night_mana_rules: false,
            assault_origin: None,
            combat_hex_coord: None,
            all_damage_blocked_this_phase: false,
            discard_enemies_on_failure: false,
            combat_context: CombatContext::Standard,
            fame_multiplier: 1,
            per_enemy_attack: BTreeMap::new(),
            cumbersome_reductions: BTreeMap::new(),
            cumbersome_attack_reductions: BTreeMap::new(),
            attack_damage_absorbed: BTreeMap::new(),
            used_defend: BTreeMap::new(),
            defend_bonuses: BTreeMap::new(),
            vampiric_armor_bonus: BTreeMap::new(),
            paid_thugs_damage_influence: BTreeMap::new(),
            paid_thugs_damage_influence_by_player: BTreeMap::new(),
            damage_redirects: BTreeMap::new(),
            enemy_assignments: None,
            cooperative_participants: Vec::new(),
            active_cooperative_participant_idx: None,
            paid_heroes_assault_influence: false,
            declared_attack_targets: None,
            declared_attack_type: None,
            has_paralyze_damage_to_hero: false,
            wounds_to_hand_by_player: BTreeMap::new(),
            non_enemy_wounds_to_hand_pre_attack: BTreeSet::new(),
            phase_defeats: 0,
            city_color: None,
            secondary_city_color: None,
            defeat_order: Vec::new(),
            faction_leader_attacked_in_phase: BTreeSet::new(),
            exhausted_leader_ids: BTreeSet::new(),
            interactive_combat: None,
        }
    }
}

impl CombatState {
    pub fn has_attacked_faction_leader_in_phase(
        &self,
        instance_id: &CombatInstanceId,
        player_id: &PlayerId,
    ) -> bool {
        self.faction_leader_attacked_in_phase
            .contains(&(instance_id.clone(), player_id.clone()))
    }

    /// Returns true if `unit_instance_id` is allowed under this combat's unit restriction.
    pub fn is_unit_allowed(&self, unit_instance_id: &UnitInstanceId) -> bool {
        if !self.units_allowed {
            return false;
        }
        match &self.allowed_unit_instance_id {
            Some(allowed) => allowed == unit_instance_id,
            None => true,
        }
    }

    /// Returns true if this combat is against General Volkare's army.
    pub fn is_volkare_combat(&self) -> bool {
        self.combat_context == CombatContext::Volkare
    }

    /// Returns true iff at least one `VolkareTroop` exists in `self.enemies`
    /// and every `VolkareTroop` has been defeated.
    pub fn all_volkare_troops_defeated(&self) -> bool {
        let mut saw_troop = false;
        for enemy in &self.enemies {
            if enemy.is_volkare_troop() {
                saw_troop = true;
                if !enemy.is_defeated {
                    return false;
                }
            }
        }
        saw_troop
    }

    /// Returns true when ending `CombatPhase::RangedSiege` immediately concludes
    /// a Volkare combat: Volkare combat with all `VolkareTroop`s defeated and no
    /// surviving non-Volkare enemies (such as provoked rampagers).
    pub fn volkare_wipeout_ends_combat(&self) -> bool {
        self.is_volkare_combat()
            && self.all_volkare_troops_defeated()
            && self.enemies.iter().all(|e| e.is_volkare() || e.is_defeated)
    }

    /// Returns true once no non-Volkare enemy remains undefeated AND, in Volkare
    /// combat, General Volkare's personal attack has no remaining work in the
    /// current phase (`RangedSiege` wipeout, `Attack`, blocked/cancelled in `Block`,
    /// or blocked/cancelled/assigned in `AssignDamage`).
    pub fn is_won(&self) -> bool {
        if !self.enemies.iter().any(|e| !e.is_volkare())
            || !self.enemies.iter().all(|e| e.is_volkare() || e.is_defeated)
        {
            return false;
        }
        if !self.is_volkare_combat() {
            return true;
        }
        match self.phase {
            CombatPhase::RangedSiege => self.volkare_wipeout_ends_combat(),
            CombatPhase::Attack => true,
            CombatPhase::Block => self.enemies.iter().filter(|e| e.is_volkare()).all(|e| {
                (0..e.attacks_blocked.len()).all(|i| e.attack_is_prevented(i))
            }),
            CombatPhase::AssignDamage => self.enemies.iter().filter(|e| e.is_volkare()).all(|e| {
                (0..e.attacks_damage_assigned.len()).all(|i| !e.attack_awaits_assignment(i))
            }),
        }
    }

    /// Wounds taken to hand by `player_id` during this combat.
    pub fn wounds_to_hand_for_player(&self, player_id: &PlayerId) -> u32 {
        self.wounds_to_hand_by_player
            .get(player_id)
            .copied()
            .unwrap_or(0)
    }

    /// Whether `player_id` added any wound (enemy or non-enemy) to hand before Attack phase.
    pub fn took_hand_wound_before_attack(&self, player_id: &PlayerId) -> bool {
        self.wounds_to_hand_for_player(player_id) > 0
            || self.non_enemy_wounds_to_hand_pre_attack.contains(player_id)
    }

    /// Returns true if `player_id` has paid the damage absorption influence cost
    /// for `unit_instance_id` during this combat.
    pub fn has_paid_thugs_damage_influence(
        &self,
        player_id: &PlayerId,
        unit_instance_id: &UnitInstanceId,
    ) -> bool {
        self.paid_thugs_damage_influence_by_player
            .get(player_id)
            .is_some_and(|units| units.contains(unit_instance_id))
            || (self.enemy_assignments.is_none()
                && self
                    .paid_thugs_damage_influence
                    .get(unit_instance_id.as_str())
                    .copied()
                    .unwrap_or(false))
    }

    /// Record that `player_id` has paid the damage absorption influence cost
    /// for `unit_instance_id` during this combat.
    pub fn record_thugs_damage_influence_payment(
        &mut self,
        player_id: &PlayerId,
        unit_instance_id: &UnitInstanceId,
    ) {
        self.paid_thugs_damage_influence_by_player
            .entry(player_id.clone())
            .or_default()
            .insert(unit_instance_id.clone());
    }
}

// =============================================================================
// Map Types
// =============================================================================

/// Enemy token on a hex with visibility tracking.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HexEnemy {
    pub token_id: EnemyTokenId,
    pub color: EnemyColor,
    pub is_revealed: bool,
}

/// Ruins token on a hex.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuinsToken {
    pub token_id: RuinsTokenId,
    pub is_revealed: bool,
}

/// Site on a hex.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub site_type: SiteType,
    pub owner: Option<PlayerId>,
    pub is_conquered: bool,
    pub is_burned: bool,
    /// True for Secret Dungeon Entrances / Secret Tombs spawned adjacent to Villages/Monasteries.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_secret: bool,
    pub city_color: Option<BasicManaColor>,
    pub mine_color: Option<BasicManaColor>,
    pub deep_mine_colors: Option<ArrayVec<BasicManaColor, 4>>,
}

/// State of a single hex on the map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HexState {
    pub coord: HexCoord,
    pub terrain: Terrain,
    pub tile_id: TileId,
    pub site: Option<Site>,
    pub rampaging_enemies: ArrayVec<RampagingEnemyType, MAX_RAMPAGING_PER_HEX>,
    pub enemies: ArrayVec<HexEnemy, MAX_HEX_ENEMIES>,
    pub ruins_token: Option<RuinsToken>,
    pub shield_tokens: Vec<PlayerId>,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// Where a tile was placed on the map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TilePlacement {
    pub tile_id: TileId,
    pub center_coord: HexCoord,
    pub revealed: bool,
    /// Clockwise 60° rotation steps (`0..=5`, normalized mod 6).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub rotation: u8,
    /// Player who revealed this tile during exploration (`None` for starting/setup tiles).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revealed_by: Option<PlayerId>,
}

/// Tile slot for constrained map shapes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TileSlot {
    pub coord: HexCoord,
    pub row: u32,
    pub column: i32,
    pub filled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_tier: Option<PredefinedTileTier>,
}

/// Slot specification for `MapShape::Predefined` layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredefinedSlotSpec {
    pub coord: HexCoord,
    pub tier: PredefinedTileTier,
    pub revealed_at_setup: bool,
}

/// Tile draw piles.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TileDeck {
    pub countryside: Vec<TileId>,
    pub core: Vec<TileId>,
    /// Shuffled city color draw pool when `ScenarioConfig::random_cities` is enabled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub city_colors: Vec<BasicManaColor>,
}

/// Enemy batch to draw when marking a location for liberation or on first entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiberationEnemySpawn {
    pub color: EnemyColor,
    /// Optional Shades of Tezla faction filter (via #513/#529).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction: Option<Faction>,
    pub count: u8,
    #[serde(default = "default_true_bool")]
    pub is_revealed: bool,
}

/// Scenario-level automatic liberation rule applied on initial tile setup and explore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiberationLocationRule {
    pub site_type: SiteType,
    pub spawns: Vec<LiberationEnemySpawn>,
    /// Missing uses the site default. Explicit null suppresses the reward.
    #[serde(default, deserialize_with = "deserialize_reward_override", skip_serializing_if = "Option::is_none")]
    pub reward_override: Option<Option<SiteReward>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reputation_bonus_override: Option<i8>,
    #[serde(default = "default_true_bool")]
    pub shield_on_liberate: bool,
}

/// Per-hex liberation state stored in `MapState::liberation_sites` (keyed by `HexCoord::key()`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiberationSite {
    pub coord: HexCoord,
    pub site_type: SiteType,
    pub is_liberated: bool,
    pub liberated_by: Option<PlayerId>,
    /// Remaining lazy spawns (if enemies were not pre-placed at reveal/setup).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_spawns: Vec<LiberationEnemySpawn>,
    /// Reward granted on liberating the last guarding enemy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward: Option<SiteReward>,
    pub reputation_bonus: i8,
    pub shield_on_liberate: bool,
    /// True when the liberated location requires a separate 1-mana Seal step (Realm of the Dead Graveyards).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_sealing: bool,
    /// Player who sealed this Graveyard (if `requires_sealing` is true and sealed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_by: Option<PlayerId>,
}

fn default_true_bool() -> bool {
    true
}

fn deserialize_reward_override<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<SiteReward>>, D::Error> {
    Option::<SiteReward>::deserialize(deserializer).map(Some)
}

/// Full map state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MapState {
    /// Key is `HexCoord::key()` format.
    pub hexes: BTreeMap<String, HexState>,
    pub tiles: Vec<TilePlacement>,
    pub tile_deck: TileDeck,
    pub tile_slots: BTreeMap<String, TileSlot>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub walls: BTreeSet<HexEdge>,
    /// Placed single-hex location overlay tiles, keyed by `HexCoord::key()`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overlay_tiles: BTreeMap<String, OverlayTile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub liberation_sites: BTreeMap<String, LiberationSite>,
    /// Per-path conquered shield ownership for Maze/Labyrinth hexes, keyed by `HexCoord::key()`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub maze_path_shields: BTreeMap<String, BTreeMap<MazePath, PlayerId>>,
    /// Cleared rampaging hexes awaiting end-of-round respawn rolls under Rampage! variants,
    /// keyed by `HexCoord::key()` and storing the hex's original `RampagingEnemyType` slot(s).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub defeated_rampaging_hexes: BTreeMap<String, ArrayVec<RampagingEnemyType, MAX_RAMPAGING_PER_HEX>>,
    /// Tile IDs placed during initial setup (excluded from non-setup scenario Ambush rules).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub setup_tile_ids: BTreeSet<TileId>,
}

/// A single-hex location overlay tile placed over a revealed map hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayTile {
    pub overlay_type: OverlayTileType,
    pub coord: HexCoord,
}

/// Scenario-configured initial placement of a location overlay tile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioOverlayPlacement {
    pub overlay_type: OverlayTileType,
    pub coord: HexCoord,
}

// =============================================================================
// Source die
// =============================================================================

/// A die in the mana source pool.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceDie {
    pub id: SourceDieId,
    pub color: ManaColor,
    pub is_depleted: bool,
    pub taken_by_player_id: Option<PlayerId>,
}

/// The mana source (dice pool).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ManaSource {
    pub dice: Vec<SourceDie>,
}

// =============================================================================
// Game-level types
// =============================================================================

/// Per-faction enemy token piles (draw + discard for Green, Brown, and Red).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FactionEnemyPiles {
    pub green_draw: Vec<EnemyTokenId>,
    pub green_discard: Vec<EnemyTokenId>,
    pub brown_draw: Vec<EnemyTokenId>,
    pub brown_discard: Vec<EnemyTokenId>,
    pub red_draw: Vec<EnemyTokenId>,
    pub red_discard: Vec<EnemyTokenId>,
}

/// Enemy token piles (draw + discard per color).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EnemyTokenPiles {
    pub green_draw: Vec<EnemyTokenId>,
    pub green_discard: Vec<EnemyTokenId>,
    pub red_draw: Vec<EnemyTokenId>,
    pub red_discard: Vec<EnemyTokenId>,
    pub brown_draw: Vec<EnemyTokenId>,
    pub brown_discard: Vec<EnemyTokenId>,
    pub violet_draw: Vec<EnemyTokenId>,
    pub violet_discard: Vec<EnemyTokenId>,
    pub gray_draw: Vec<EnemyTokenId>,
    pub gray_discard: Vec<EnemyTokenId>,
    pub white_draw: Vec<EnemyTokenId>,
    pub white_discard: Vec<EnemyTokenId>,
    /// Separated per-faction enemy piles when `ScenarioConfig::sort_enemies_by_faction` is true.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub faction_piles: BTreeMap<Faction, FactionEnemyPiles>,
}

impl EnemyTokenPiles {
    /// Clear all standard color piles and any separated faction piles.
    pub fn clear(&mut self) {
        self.green_draw.clear();
        self.green_discard.clear();
        self.red_draw.clear();
        self.red_discard.clear();
        self.brown_draw.clear();
        self.brown_discard.clear();
        self.violet_draw.clear();
        self.violet_discard.clear();
        self.gray_draw.clear();
        self.gray_discard.clear();
        self.white_draw.clear();
        self.white_discard.clear();
        self.faction_piles.clear();
    }

    /// Returns `true` when enemies are separated into per-faction piles.
    pub fn is_faction_sorted(&self) -> bool {
        !self.faction_piles.is_empty()
    }
}

/// Ruins token piles.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuinsTokenPiles {
    pub draw: Vec<RuinsTokenId>,
    pub discard: Vec<RuinsTokenId>,
}

/// Faction token piles (draw + discard per Shades of Tezla faction).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactionTokenPiles {
    #[serde(default)]
    pub elementalist_draw: Vec<FactionTokenId>,
    #[serde(default)]
    pub elementalist_discard: Vec<FactionTokenId>,
    #[serde(default)]
    pub dark_crusaders_draw: Vec<FactionTokenId>,
    #[serde(default)]
    pub dark_crusaders_discard: Vec<FactionTokenId>,
}

impl FactionTokenPiles {
    /// Returns `true` when all draw and discard piles for both factions are empty.
    pub fn is_empty(&self) -> bool {
        self.elementalist_draw.is_empty()
            && self.elementalist_discard.is_empty()
            && self.dark_crusaders_draw.is_empty()
            && self.dark_crusaders_discard.is_empty()
    }
}

/// A faction token held face-up in a player's play area.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OwnedFactionToken {
    pub token_id: FactionTokenId,
    /// Tokens drawn during combat cannot be used until the player's next turn.
    pub acquired_this_turn: bool,
}

/// Game offers (spell/AA/unit/artifact).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GameOffers {
    pub spells: Vec<CardId>,
    pub advanced_actions: Vec<CardId>,
    pub units: Vec<UnitId>,
    pub artifacts: Vec<CardId>,
    /// Common skill pool — unchosen skills from level-up rewards.
    pub common_skills: Vec<SkillId>,
    /// Per-monastery AA offers — drawn when monastery hexes are explored.
    pub monastery_advanced_actions: Vec<CardId>,
}

/// Card draw decks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GameDecks {
    pub spell_deck: Vec<CardId>,
    pub advanced_action_deck: Vec<CardId>,
    pub artifact_deck: Vec<CardId>,
    /// An empty deck after initialization is exhausted, even if all marked sites are replaced.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub artifact_deck_initialized: bool,
    pub unit_deck: Vec<UnitId>,
    pub elite_unit_deck: Vec<UnitId>,
}

/// City state (for revealed cities).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CityState {
    pub color: BasicManaColor,
    pub garrison: Vec<EnemyId>,
    /// Garrison level, fixed when the city tile is revealed.
    #[serde(default)]
    pub level: u32,
    /// Second city color when this anchor hex is a Megapolis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_color: Option<BasicManaColor>,
    /// Partner (`E` extension) hex coordinate when this anchor hex is a Megapolis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner_coord: Option<HexCoord>,
}

/// Cooperative assault proposal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CooperativeAssaultProposal {
    /// What the group is assaulting (a city, or a Faction Leader's space).
    #[serde(default)]
    pub target: CooperativeAssaultTarget,
    /// Player index of the initiator.
    pub proposer_idx: usize,
    /// Hex being targeted (city or Faction Leader space).
    pub hex_coord: HexCoord,
    /// Invited player indices.
    pub invited_player_idxs: Vec<usize>,
    /// Enemy distribution: (player_idx, enemy_count) pairs for all participants.
    pub distribution: Vec<(usize, u32)>,
    /// Player indices that have accepted so far.
    pub accepted_player_idxs: Vec<usize>,
}

/// What a cooperative assault targets. A Faction Leader assault follows the city
/// assault rules (#471) but the leader fights every participant and its level
/// marker only moves once the last participant finishes (#531).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CooperativeAssaultTarget {
    #[default]
    City,
    FactionLeader {
        faction: Faction,
    },
}

/// Active participant state during sequential cooperative city assault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CooperativeAssaultParticipant {
    pub player_id: PlayerId,
    pub player_idx: usize,
    pub assault_origin: HexCoord,
    pub assigned_garrison_tokens: Vec<EnemyTokenId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub challenged_rampaging_hexes: Vec<HexCoord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defeated_garrison_tokens: Vec<EnemyTokenId>,
    /// True once this participant moved into the target hex and entered combat
    /// (false if they skipped via the Pre-Move exhaustion `EndTurn`).
    #[serde(default)]
    pub entered: bool,
    #[serde(default)]
    pub completed: bool,
}

/// Active sequential cooperative city assault state across all participants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CooperativeAssaultState {
    #[serde(default)]
    pub target: CooperativeAssaultTarget,
    pub proposer_idx: usize,
    pub city_coord: HexCoord,
    pub city_color: Option<BasicManaColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_city_color: Option<BasicManaColor>,
    pub participants: Vec<CooperativeAssaultParticipant>,
    pub active_participant_idx: usize,
}

/// Post-assault Step 8 end-of-turn sequence across cooperative assault participants.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CooperativeAssaultEndTurn {
    /// Player index of the proposer (who owns `state.current_player_index`).
    pub proposer_idx: usize,
    /// Remaining participants in cyclic Round Order starting with the proposer.
    /// `participant_order[0]` is currently taking their Step 8 window.
    pub participant_order: Vec<PlayerId>,
    /// Participants that have already completed Step 8 in cyclic Round Order,
    /// preserved for deferred end-of-round evaluation after all participants draw.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completed_participants: Vec<PlayerId>,
    /// Whether the proposer finished Step 8 with Time Bending (`Space Bending` powered) active.
    #[serde(default)]
    pub proposer_time_bending: bool,
    /// When `Some`, this Step 8 sequence finishes a Volkare Cooperative Defense turn and
    /// delivers the outcome via `volkare_coop::on_volkare_coop_finished` on completion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volkare_defense_outcome: Option<VolkareCoopOutcome>,
}

/// Skill-specific payload for an unreturned interactive skill placed in the center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum InteractiveSkillPayload {
    PrayerOfWeather,
    RitualOfPain,
    NaturesVengeance,
    ManaOverload { marked_color: ManaColor },
    ManaEnhancement { marked_color: BasicManaColor },
    SourceOpening,
    WolfsHowl,
}

impl InteractiveSkillPayload {
    /// Whether this placement can be returned manually via `ReturnInteractiveSkill`.
    /// Mana Overload auto-triggers on an eligible matching powered play and cannot be returned manually.
    pub fn is_manually_returnable(&self) -> bool {
        !matches!(self, Self::ManaOverload { .. })
    }

    /// Whether returning this placement requires active combat.
    pub fn requires_combat_to_return(&self) -> bool {
        matches!(self, Self::NaturesVengeance | Self::WolfsHowl)
    }
}

/// An unreturned interactive skill currently sitting in the center.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InteractiveSkillPlacement {
    pub skill_id: SkillId,
    pub owner_id: PlayerId,
    pub placement_turn: u32,
    pub payload: InteractiveSkillPayload,
}

/// Post-return end-of-turn settlement tracking for Goldyx's Source Opening.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReturnedSourceOpening {
    pub owner_id: PlayerId,
    pub returning_player_id: PlayerId,
    pub used_die_count_at_return: u32,
}

/// A single pre-computed dummy turn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrecomputedDummyTurn {
    pub cards_flipped: u32,
    pub bonus_flipped: u32,
    pub matched_color: Option<BasicManaColor>,
    pub deck_remaining_after: usize,
}

/// Volkare's actor ID in `turn_order`.
pub const VOLKARE_ACTOR_ID: &str = "__volkare__";

/// Volkare figure movement mode across Lost Legion scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareMovementMode {
    Static,
    Moving,
}

/// General Volkare's army tokens and configured Clix Base level.
///
/// Uses `Vec<HexEnemy>` instead of `ArrayVec<HexEnemy, MAX_HEX_ENEMIES>` because
/// scaled Volkare levels (`> 15`) can exceed `MAX_HEX_ENEMIES` (`16`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareArmyState {
    pub level: u32,
    pub tokens: Vec<HexEnemy>,
}

impl VolkareArmyState {
    /// Returns `true` when all enemy tokens protecting Volkare have been eliminated.
    pub fn is_defeated(&self) -> bool {
        self.tokens.is_empty()
    }

    /// Number of enemy tokens still remaining in Volkare's army.
    pub fn remaining_count(&self) -> usize {
        self.tokens.len()
    }

    /// Number of face-down (unrevealed) enemy tokens in Volkare's army.
    pub fn unrevealed_count(&self) -> usize {
        self.tokens.iter().filter(|t| !t.is_revealed).count()
    }
}

/// A pursuing enemy token marked with a Hero's shield (Shades of Tezla).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PursuingEnemy {
    pub id: u64,
    pub token_id: EnemyTokenId,
    pub enemy_id: EnemyId,
    pub color: EnemyColor,
    pub target_player_id: PlayerId,
    pub coord: HexCoord,
    /// True after surviving combat undefeated (flips back on the next turn it would move or attack).
    pub is_flipped: bool,
    /// Rampaging encounter type when spawned via the Pursuit Variant (`None` for non-rampaging pursuers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rampaging_type: Option<RampagingEnemyType>,
    /// True when spawned from a setup tile (excluded from non-setup scenario Ambush rules).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_setup_tile: bool,
}

/// Independent difficulty parameters for Volkare's Return (#506) and Blitz (#507).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VolkareDifficultyConfig {
    pub combat_level: VolkareCombatLevel,
    pub race_level: VolkareRaceLevel,
}

/// Scenario card movement directions for Volkare in Phase 1 (and Phase 2 tie-breaks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolkareDirectionTable {
    pub green: crate::hex::HexDirection,
    pub blue: crate::hex::HexDirection,
    pub white: crate::hex::HexDirection,
}

/// Verified from official Lost Legion Rulebook p. 12–13 + Scenario Card `334/377`
/// in the engine's `StartingB` / `Open4` lattice frame (`StartingB=(0, 0)`, forward = `NE/E/SE`):
/// - `white: NE` `(1,-1)` exits Camp through Mountain along the `col = -1` left border
/// - `blue:  E`  `(1, 0)` exits Camp through Wasteland/Draconum straight forward (also `Red` Phase 2 tie-breaker & `Frenzy`)
/// - `green: SE` `(0, 1)` exits Camp through Desert/Village toward the right border
pub const VOLKARE_RETURN_DIRECTIONS: VolkareDirectionTable = VolkareDirectionTable {
    green: crate::hex::HexDirection::SE,
    blue: crate::hex::HexDirection::E,
    white: crate::hex::HexDirection::NE,
};

/// Resolved configuration for Volkare's Return (#506) and Blitz Variant (#507).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolkareReturnConfig {
    pub difficulty: VolkareDifficultyConfig,
    pub volkare_level: u32,
    pub volkare_deck_wounds: u32,
    pub indecisive_unit_count: u32,
    pub directions: VolkareDirectionTable,
    /// Retreat wounds for Rounds `[1-2, 3-4, 5-6]`.
    pub retreat_wounds_by_round: [u32; 3],
    /// True in #506/#507 (Phase 3 fend-off/plunder).
    pub allow_city_plunder_and_fend_off: bool,
    /// True for Blitz Variant (#507); false for Epic (#506).
    #[serde(default)]
    pub is_blitz: bool,
}

/// Verified from official Lost Legion Rulebook pp. 15–16 + Scenario Card `335/377`
/// in the engine's `StartingB` / Chiral-A lattice frame (`StartingB=(0, 0)`, `CoreVolkare=(15, -10)`):
/// `5 * W + 10 * SW` maps `(15, -10)` directly to `(0, 0)`.
pub const VOLKARE_QUEST_DIRECTIONS: VolkareDirectionTable = VolkareDirectionTable {
    green: crate::hex::HexDirection::W,
    blue: crate::hex::HexDirection::SW,
    white: crate::hex::HexDirection::SW,
};

/// Center coordinate of Volkare's Camp (`CoreVolkare`) in Volkare's Quest (`row=10, col=0`).
pub const VOLKARE_QUEST_CAMP_COORD: HexCoord = HexCoord::new(15, -10);

/// Resolved configuration for Volkare's Quest (#508).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolkareQuestConfig {
    pub difficulty: VolkareDifficultyConfig,
    pub volkare_level: u32,
    pub volkare_deck_wounds: u32,
    pub fearful_unit_count: u32,
    pub directions: VolkareDirectionTable,
    /// Retreat wounds for Rounds `[1-2, 3-4, 5-6]`.
    pub retreat_wounds_by_round: [u32; 3],
}

/// Dynamic scenario state for Volkare's Quest (#508).
///
/// Portal closing reuses `GameState::portal_closed`, and Fearful Unit crystal markers
/// reuse `VolkareState::indecisive_unit_marks` so there is no duplicated mutable state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareQuestState {
    pub portal_coord: HexCoord,
    pub volkare_won: bool,
}

/// Action kind driving a multi-step Volkare turn across combat pauses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolkareTurnStepKind {
    Move { color: BasicManaColor },
    RedAction,
    RedSpell,
}

/// Continuation state for a multi-step Volkare turn (Spell/Frenzy Step 2 or post-combat withdrawal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingVolkareTurn {
    pub card_action: VolkareTurnStepKind,
    pub steps_remaining: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_from: Option<HexCoord>,
    #[serde(default)]
    pub ended_on_target_hex: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_to_origin_after_combat: Option<HexCoord>,
    #[serde(default)]
    pub is_phase3_city_defense: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_player_idx: Option<usize>,
}

/// Volkare entity state (Lost Legion antagonist).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareState {
    pub position: Option<HexCoord>,
    pub movement_mode: VolkareMovementMode,
    pub mana_die: ManaColor,
    pub selected_tactic: Option<TacticId>,
    pub round_order_token_flipped: bool,
    pub is_defeated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub army: Option<VolkareArmyState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deed_deck: Vec<CardId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deed_discard: Vec<CardId>,
    /// Crystal color marking each slot in `offers.units` (`None` = unmarked / mid-round addition).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indecisive_unit_marks: Vec<Option<ManaColor>>,
    /// Unused non-interactive skills from Volkare's Hero for solo Common Skill additions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_hero_skills: Vec<SkillId>,
    /// Accumulated troop kills toward slowing Volkare down (`>= 2 * player_count`, #508).
    #[serde(default)]
    pub slowdown_kills: u32,
    /// Multi-step turn continuation (Spell/Frenzy Step 2 or post-combat Hero withdrawal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_turn: Option<PendingVolkareTurn>,
}

/// Dummy player for solo mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DummyPlayer {
    pub hero: Hero,
    pub deck: Vec<CardId>,
    pub discard: Vec<CardId>,
    pub crystals: BTreeMap<BasicManaColor, u32>,
    pub precomputed_turns: Vec<PrecomputedDummyTurn>,
    pub current_turn_index: usize,
}

/// Default Influence budget per starting level for the Higher-Level Start variant.
pub const DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL: u32 = 6;
/// Maximum allowed Influence budget per starting level for the Higher-Level Start variant.
pub const MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL: u32 = 20;

/// Shared configuration for competitive catch-up variants (`#503`, `#504`, `#505`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CompetitiveVariantsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub magical_seals: Option<MagicalSealsVariant>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ghostly_attacks: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub envy_and_pity: Option<EnvyAndPityVariant>,
}

impl CompetitiveVariantsConfig {
    pub fn is_empty(&self) -> bool {
        self.magical_seals.is_none() && !self.ghostly_attacks && self.envy_and_pity.is_none()
    }
}

/// Highest Ghostly Attack trigger earned by a player during a turn (`#505`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GhostlyAttackTrigger {
    Brown,
    Red,
    Both,
}

/// Persistent state for the Lost Legion Ghostly Attacks catch-up variant (`#505`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GhostlyAttacksState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brown_token: Option<EnemyTokenId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red_token: Option<EnemyTokenId>,
    /// Highest trigger earned during the turn per `player_idx`, revealed at End of Turn.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending_turn_triggers: BTreeMap<usize, GhostlyAttackTrigger>,
    /// Revealed enemy tokens waiting to attack each player before their next turn.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub queued_attacks: BTreeMap<usize, Vec<EnemyTokenId>>,
}

/// Lifecycle phase of an active Ghostly Attack interruption (`#505`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GhostlyAttackPhase {
    AwaitingResponse,
    InLimitedCombat,
    InFullTurn,
}

/// Active Ghostly Attack awaiting response or resolving before/during a player's turn (`#505`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingGhostlyAttack {
    pub target_player_idx: usize,
    pub token_ids: Vec<EnemyTokenId>,
    pub phase: GhostlyAttackPhase,
    /// True when triggered directly from `TacticsSelection -> PlayerTurns` or an extra turn.
    pub turn_slot_initialized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stashed_turn_start_pending: Option<crate::pending::ActivePending>,
}

/// A Magical Seal token placed on the first space of a Fame track row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MagicalSeal {
    pub row: u32,
    pub threshold: u32,
    pub color: ManaColor,
}

/// Megapolis (Double City) variant configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MegapolisConfig {
    /// Number of Megapolis cities: 1 (last city revealed) or 2 (Two Megapolis; requires 2 cities).
    pub count: u8,
    /// Combined Megapolis level (`2..=24`). Left gets `level.div_ceil(2)`, right gets `level / 2`.
    pub level: u32,
    /// Optional combined level (`2..=24`) for the second Megapolis when `count == 2` (defaults to `level`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub second_level: Option<u32>,
}

/// Optional overrides for a scenario's map shape and per-type tile counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CustomMapConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub map_shape: Option<MapShape>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub countryside_tile_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub core_tile_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional = nullable))]
    pub city_tile_count: Option<u32>,
}

/// Scenario configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioConfig {
    // Map setup
    pub countryside_tile_count: u32,
    pub core_tile_count: u32,
    pub city_tile_count: u32,
    pub map_shape: MapShape,

    // Round limits
    pub day_rounds: u32,
    pub night_rounds: u32,
    pub total_rounds: u32,
    #[serde(default, skip_serializing_if = "DayNightSequence::is_standard")]
    pub day_night_sequence: DayNightSequence,

    // Player setup
    pub min_players: u32,
    pub max_players: u32,
    pub starting_fame: u32,
    #[serde(default = "default_starting_level", skip_serializing_if = "is_default_starting_level")]
    pub starting_level: u32,
    /// Enable the Shades of Tezla "Starting at a Higher Level" pre-game draft.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub higher_level_draft: bool,
    /// Influence granted per starting level during the Higher-Level Start draft.
    #[serde(
        default = "default_higher_level_influence_per_level",
        skip_serializing_if = "is_default_higher_level_influence_per_level"
    )]
    pub higher_level_influence_per_level: u32,
    /// Variant: Action Upgrades (end-of-Night deck building, #492).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub action_upgrades_enabled: bool,
    pub starting_reputation: i8,

    // Special rules
    pub skills_enabled: bool,
    pub elite_units_enabled: bool,
    pub guarantee_village_unit_in_offer: bool,
    pub pvp_enabled: bool,
    /// Enable the Interactive Combat multiplayer variant (`#488`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interactive_combat_enabled: bool,
    pub spells_available: bool,
    pub advanced_actions_available: bool,
    pub enabled_expansions: Vec<crate::scoring::ExpansionId>,
    pub fame_per_tile_explored: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub fame_per_city_tile_explored: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destroyed_cities: bool,
    pub cities_can_be_entered: bool,
    pub default_city_level: u32,
    /// Extra fame granted each time the player crosses a fame track line (Blitz scenarios).
    pub fame_per_level_crossed: u32,
    /// Extra dice added to the Mana Source beyond the standard player_count + 2 (Blitz scenarios).
    pub extra_source_dice: u32,
    /// Extra slots added to the Unit offer beyond the standard player_count + 2 (Blitz scenarios).
    pub extra_unit_offer_slots: u32,
    /// Garrison level for each city, indexed by reveal order (first revealed city uses
    /// index 0). Cities revealed beyond the end of this list use `default_city_level`.
    /// Empty means every city uses `default_city_level`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub city_levels: Vec<u32>,
    /// Optional Megapolis (Double City) variant configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub megapolis: Option<MegapolisConfig>,
    /// Remove the competitive (player-interactive) spells from the Spell deck (solo scenarios).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_competitive_spells: bool,
    /// Remove interactive skills from each player's Skill deck (solo scenarios).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_interactive_skills: bool,
    /// Friendly Mana variant: during Day, Gold Source dice cannot stand in for a basic
    /// color that has an unused die in the Source, nor be rerolled/reset while any
    /// non-gold die remains in the Source.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub friendly_mana: bool,
    /// Mines are guarded by enemies and must be liberated before producing crystals.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mines_require_liberation: bool,
    /// Revealed cities are friendly to all players (1 shield each, no leader).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cities_friendly_no_leader: bool,
    /// Fixed city tiles placed in deck order instead of shuffling all city core tiles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixed_city_tiles: Vec<TileId>,
    /// Non-city core tiles guaranteed to appear in the core deck, shuffled with randomly
    /// drawn remaining non-city core tiles above city tiles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_core_tiles: Vec<TileId>,
    /// Spawn Secret Dungeons (by Villages) and Secret Tombs (by Monasteries) on tile reveal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret_dungeons_enabled: bool,
    /// Prevent re-entering conquered Dungeons and Tombs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forbid_conquered_dungeon_reentry: bool,
    /// Allow Underground Travel between conquered Dungeons and Tombs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underground_travel_enabled: bool,
    /// Location overlay tiles placed onto revealed hexes during initial map setup.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub initial_overlays: Vec<ScenarioOverlayPlacement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub liberation_rules: Vec<LiberationLocationRule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub initial_faction_leader_levels: BTreeMap<Faction, u8>,
    /// Controls how Volkare's Camp enters the tile deck.
    #[serde(default, skip_serializing_if = "VolkareCampTileMode::is_excluded")]
    pub volkare_camp_tile: VolkareCampTileMode,
    /// Separate Elementalist and Dark Crusaders enemies into per-faction piles at setup.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sort_enemies_by_faction: bool,
    /// Optional explicit starting tile override (falls back to shape default when `None`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starting_tile: Option<TileId>,
    /// Explicit tile slots for `MapShape::Predefined` scenarios.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub predefined_layout: Vec<PredefinedSlotSpec>,
    /// Explicit Countryside tile pool for scenarios that fix exact tiles (e.g. Conquer and Hold).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub predefined_countryside_tiles: Vec<TileId>,
    /// Explicit Core tile pool (shuffled together with `fixed_city_tiles`) for fixed-pool scenarios.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub predefined_core_tiles: Vec<TileId>,
    /// Reveal every slot in `predefined_layout` during initial setup (Revealed Map variant).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reveal_all_tiles_at_setup: bool,
    /// Exclude level 4 (city-only) units from the Elite unit deck at setup.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_level_4_units: bool,
    /// Round number at which Elite units begin alternating into the offer (overrides core reveal check).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elite_unlock_round: Option<u32>,
    /// Skip the -1 Reputation penalty when assaulting Keeps or Mage Towers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_rep_loss_for_keeps_and_towers: bool,
    /// Suppress the Spell reward when conquering an unconquered Mage Tower.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mage_tower_no_conquest_spell: bool,
    /// Treat conquered Mage Towers as ownable fortified sites (assaultable by rivals).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mage_towers_are_ownable: bool,
    /// Starting turn on/adjacent to a self-owned Mage Tower grants 1 Gold/Black mana per owned Mage Tower.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mage_tower_turn_start_mana: bool,
    /// Allow recruiting Village units at Keeps and Monastery units at Mage Towers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cross_recruit_keep_village_and_tower_monastery: bool,
    /// Scale garrison draw count on rival-owned Keeps/Mage Towers by round (`ceil(round / 2)`, max 3).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scale_owned_site_garrison_by_round: bool,
    /// Shades of Tezla "Just Fame" variant: play without faction tokens and grant +1 Fame
    /// when defeating a non-summoned faction enemy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub just_fame_variant: bool,
    /// Random Cities variant: draw a random city color from `TileDeck::city_colors`
    /// whenever a city tile is revealed, regardless of the printed tile color.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random_cities: bool,
    /// Shades of Tezla Ambush Variant: all non-starting-tile rampaging enemies gain Ambush.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambush_variant: bool,
    /// Random Tile Orientation variant: roll a uniform 60° clockwise rotation (`0..=5`)
    /// whenever revealing a new tile during initial setup or exploration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub random_tile_orientation: bool,
    /// Pursuit Variant (Shades of Tezla): all rampaging enemies on newly revealed
    /// tiles gain Pursuit targeting the player who revealed that tile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pursuit_variant: bool,
    /// Optional Rampage! / More Rampage! side-quest variant.
    #[serde(default, skip_serializing_if = "RampageVariant::is_none")]
    pub rampage_variant: RampageVariant,
    /// Lost Legion solo variant: allow removing the middle card of Spell/AA offers at round end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub control_over_offers: bool,
    /// Allow two-sided competitive early concession via out-of-band `ClientMessage::Concede`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allows_concede: bool,
    /// Retain every countryside tile containing this `SiteType` when building a reduced
    /// countryside deck, filling remaining slots randomly from other countryside tiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserve_site_tiles: Option<SiteType>,
    /// Include every available countryside and non-city core tile for the enabled expansions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_all_available_tiles: bool,
    /// Allow players to end movement on a Magical Glade to place a Shield token on it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub glade_activation_enabled: bool,
    /// Maximum total Shield tokens allowed on a single Magical Glade (Competitive Druid Nights).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glade_token_limit: Option<u32>,
    /// Allow players to perform an Incantation during Night rounds (Druid Nights).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incantation_enabled: bool,
    /// Epic Druid Nights Night 3: summon 1 Brown + 1 Red enemy pair per marked glade (3 crystal rolls/pair).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub epic_third_night_pair_incantation: bool,
    /// Enable 4-player 2v2 Team Game rules (rulebook p. 14).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub teams_enabled: bool,
    /// Volkare's Return (#506) / Blitz (#507) scenario configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volkare_return: Option<VolkareReturnConfig>,
    /// Shared configuration for competitive catch-up variants (`#503`, `#504`, `#505`).
    #[serde(default, skip_serializing_if = "CompetitiveVariantsConfig::is_empty")]
    pub variants: CompetitiveVariantsConfig,
    /// Volkare's Quest (#508) scenario configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volkare_quest: Option<VolkareQuestConfig>,
    /// Auctioning the Heroes variant (#475): resolve hero selection via bidding in `GamePhase::Setup`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auction_heroes: bool,
    /// Exact number of countryside tiles containing a Magical Glade to include in the deck.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub countryside_glade_tile_count: Option<u32>,
    /// City tiles guaranteed to be included in the city deck (shuffled with any remaining slots).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_city_tiles: Vec<TileId>,
    /// Scenario-specific faction tile placement and reveal rules (Shades of Tezla).
    #[serde(default, skip_serializing_if = "FactionTileRules::is_none")]
    pub faction_tile_rules: FactionTileRules,
    /// Multiplier applied to explore move cost after ExploreCostReduction (default 1; 3 in Hidden Valley).
    #[serde(default = "default_one_u32", skip_serializing_if = "is_one_u32")]
    pub explore_cost_multiplier: u32,
    /// Allow Influence points to be spent as Move points for exploring (Hidden Valley).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_influence_for_explore: bool,
    /// Rampaging Elementalist enemies on tiles revealed after setup gain Ambush (Hidden Valley).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambush_non_setup_rampaging: bool,
    /// Defeating a rampaging Elementalist token grants a free non-adjacent Explore (Hidden Valley).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_explore_on_elementalist_defeat: bool,
    /// Drafting at the Start (Deck Building) variant: pre-game AA pick-and-pass draft.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft_at_start: bool,
    // Tactic handling
    pub tactic_removal_mode: TacticRemovalMode,
    pub dummy_tactic_order: DummyTacticOrder,

    // End condition
    pub end_trigger: ScenarioEndTrigger,

    // Scoring
    pub scoring_config: Option<crate::scoring::ScenarioScoringConfig>,
}

fn default_one_u32() -> u32 {
    1
}

fn is_one_u32(value: &u32) -> bool {
    *value == 1
}

fn default_starting_level() -> u32 {
    1
}

fn is_default_starting_level(level: &u32) -> bool {
    *level == default_starting_level()
}

fn default_higher_level_influence_per_level() -> u32 {
    DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL
}

fn is_default_higher_level_influence_per_level(value: &u32) -> bool {
    *value == DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL
}

impl ScenarioConfig {
    pub fn is_destroyed_city(&self, site_type: SiteType) -> bool {
        self.destroyed_cities && matches!(site_type, SiteType::City | SiteType::VolkaresCamp)
    }

    /// Whether `CoreVolkare` activates the "Volkare's Camp in Place of a City" variant (#499)
    /// rather than a destroyed-city relic guard (Lost Relic).
    pub const fn uses_volkare_camp_city_replacement(&self) -> bool {
        self.volkare_camp_tile.is_city_replacement()
            && !self.destroyed_cities
            && self.cities_can_be_entered
            && !self.cities_friendly_no_leader
    }
}

/// Independent Friendly Game variant toggles (Rulebook p. 14 / #483).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FriendlyGameVariants {
    #[serde(default)]
    pub no_interactive_spells: bool,
    #[serde(default)]
    pub no_interactive_skills: bool,
    #[serde(default)]
    pub no_pvp_combat: bool,
    #[serde(default)]
    pub friendly_mana: bool,
}

impl FriendlyGameVariants {
    pub fn is_empty(&self) -> bool {
        !self.no_interactive_spells
            && !self.no_interactive_skills
            && !self.no_pvp_combat
            && !self.friendly_mana
    }
}

// =============================================================================
// GameState — the root
// =============================================================================

/// Tracks the revealed Volkare's Camp state in city-replacement variants (#499).
///
/// Camp assault shields live chronologically in `camp_hex.shield_tokens` (reusing
/// `resolve_city_leader` and CityConquest scoring), while Hunting Stragglers marks
/// live in `pursued_hexes` so pursuit shields on `camp_coord` never collide with
/// assault shields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareCampState {
    pub coord: HexCoord,
    pub level: u32,
    pub is_conquered: bool,
    /// Hex keys (`"q,r"`) marked by a player's Shield after defeating >= 1
    /// straggler token via `PursueStragglers`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pursued_hexes: BTreeMap<String, PlayerId>,
}

/// Strength score breakdown for one player during Action Upgrades (#492).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ActionUpgradePlayerScore {
    pub player_id: PlayerId,
    pub score: i32,
    pub fame: i32,
    pub level: u32,
    pub level_bonus: i32,
}

/// Shared state while players resolve the end-of-Night Action Upgrades variant (#492).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionUpgradesState {
    pub displayed_aas: Vec<CardId>,
    pub remaining_pick_order: Vec<PlayerId>,
    pub scores: Vec<ActionUpgradePlayerScore>,
}

/// Pre-game pick-and-pass state for the Drafting at the Start variant (#493).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialAaDraftState {
    /// Current draft hands held per human player (indexed by `player_idx`).
    pub hands: Vec<Vec<CardId>>,
    /// Current pick-and-pass round (`0..3`).
    pub round: u8,
    /// Index of the player currently picking in this round (`0..players.len()`).
    pub current_drafter_idx: usize,
    /// Set when `place_initial_tiles()` is called before initial draft completes.
    #[serde(default)]
    pub place_initial_tiles_on_finish: bool,
}

/// Sub-phase within `GamePhase::Setup` when Auctioning the Heroes (#475) is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum HeroAuctionSubPhase {
    Picking,
    ChallengeCheck,
    Bidding,
}

/// Persistent state for the Auctioning the Heroes variant (#475) during `GamePhase::Setup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeroAuctionState {
    pub selection_order: Vec<PlayerId>,
    pub available_heroes: Vec<Hero>,
    pub assigned_heroes: BTreeMap<PlayerId, Hero>,
    pub bids_paid: BTreeMap<PlayerId, u32>,
    pub sub_phase: HeroAuctionSubPhase,
    pub picker_id: PlayerId,
    pub nominated_hero: Option<Hero>,
    pub highest_bidder: Option<PlayerId>,
    pub highest_bid: u32,
    pub folded: Vec<PlayerId>,
    /// Front element is the sole active responder during `ChallengeCheck` / `Bidding`.
    pub awaiting_response: Vec<PlayerId>,
    /// Set when `place_initial_tiles()` is called during an auction that precedes an initial AA draft.
    #[serde(default)]
    pub place_initial_tiles_on_finish: bool,
}

impl HeroAuctionState {
    /// Player ID that must act next during the auction.
    pub fn current_actor_id(&self) -> Option<&PlayerId> {
        match self.sub_phase {
            HeroAuctionSubPhase::Picking => Some(&self.picker_id),
            HeroAuctionSubPhase::ChallengeCheck | HeroAuctionSubPhase::Bidding => {
                self.awaiting_response.first()
            }
        }
    }
}

/// Full game state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub phase: GamePhase,
    pub time_of_day: TimeOfDay,
    /// True once "Darkness is Coming" has triggered permanent Night for the rest of the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub darkness_fallen: bool,
    /// True once the starting Portal has closed at the end of Day 1 (One to Return).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub portal_closed: bool,
    pub round: u32,
    pub turn_order: Vec<PlayerId>,
    pub current_player_index: u32,
    pub end_of_round_announced_by: Option<PlayerId>,
    pub players_with_final_turn: Vec<PlayerId>,
    pub players: Vec<PlayerState>,
    pub map: MapState,
    pub combat: Option<Box<CombatState>>,
    /// Active Player vs. Player combat state (mutually exclusive with `combat`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pvp_combat: Option<Box<PvpCombatState>>,

    // Tactics selection
    pub round_phase: RoundPhase,
    pub available_tactics: Vec<TacticId>,
    pub removed_tactics: Vec<TacticId>,
    pub dummy_player_tactic: Option<TacticId>,
    pub tactics_selection_order: Vec<PlayerId>,
    pub current_tactic_selector: Option<PlayerId>,

    // Resources
    pub source: ManaSource,
    pub offers: GameOffers,
    pub enemy_tokens: EnemyTokenPiles,
    pub ruins_tokens: RuinsTokenPiles,
    #[serde(default, skip_serializing_if = "FactionTokenPiles::is_empty")]
    pub faction_tokens: FactionTokenPiles,
    pub decks: GameDecks,

    // City
    pub city_level: u32,
    pub cities: BTreeMap<String, CityState>,

    // Modifiers
    pub active_modifiers: Vec<ActiveModifier>,

    // Action epoch — incremented after every action for stale-detection
    pub action_epoch: u64,

    // Instance counter for generating unique unit instance IDs
    pub next_instance_counter: u64,

    // RNG
    pub rng: RngState,

    // Wound pile
    /// Tracked Wound pile card count when `Some(n)`, or `None` for the default unlimited
    /// supply initialized at setup. Not all wound gain/heal paths maintain `Some(n)`.
    pub wound_pile_count: Option<u32>,

    // Scenario
    pub scenario_id: ScenarioId,
    pub scenario_config: ScenarioConfig,
    pub scenario_end_triggered: bool,
    pub final_turns_remaining: Option<u32>,
    pub game_ended: bool,
    pub winning_player_id: Option<PlayerId>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_volkare_attack: Option<PendingVolkareAttack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_volkare_attack_outcome: Option<VolkareAttackOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_volkare_coop: Option<PendingVolkareCoopState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_volkare_coop_outcome: Option<VolkareCoopOutcome>,

    // Cooperative
    pub pending_cooperative_assault: Option<CooperativeAssaultProposal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cooperative_assault: Option<CooperativeAssaultState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_cooperative_assault_end_turn: Option<CooperativeAssaultEndTurn>,
    pub final_score_result: Option<crate::scoring::FinalScoreResult>,

    // Interactive skill center
    pub interactive_skill_center: Vec<InteractiveSkillPlacement>,
    pub pending_source_opening_returns: Vec<ReturnedSourceOpening>,

    // Solo mode
    pub dummy_player: Option<DummyPlayer>,

    // Lost Legion antagonist
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volkare: Option<VolkareState>,
    /// Dynamic state for Volkare's Quest (#508).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volkare_quest: Option<VolkareQuestState>,

    // Lost Legion variant: Volkare's Camp in place of a city (#499)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volkare_camp: Option<VolkareCampState>,

    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub faction_leaders: BTreeMap<Faction, FactionLeaderState>,

    // Shades of Tezla pursuing enemies
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pursuing_enemies: Vec<PursuingEnemy>,

    /// Monotonically increasing turn counter (incremented each time a real player starts a turn).
    /// Used for solo interactive skill self-return window tracking.
    pub turn_number: u32,

    /// Players who have already performed an Incantation during the current Night round.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub night_incantation_players: BTreeSet<PlayerId>,

    /// Active Magical Seals on the Fame track, strictly ascending by `row`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub magical_seals: Vec<MagicalSeal>,

    /// Persistent Ghostly Attacks variant state (`#505`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ghostly_attacks: Option<GhostlyAttacksState>,

    /// Active Ghostly Attack awaiting response or currently resolving (`#505`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_ghostly_attack: Option<PendingGhostlyAttack>,

    /// Active end-of-Night Action Upgrades deck-building state (`#492`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_action_upgrades: Option<ActionUpgradesState>,

    /// Actual post-cap Fame awarded from defeating required garrison enemies in the
    /// active combat (used by `OtherPlayerFortifiedSite` Keep half-fame settlement).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub combat_garrison_fame_gained: u32,

    /// Active pre-game AA draft state for the Drafting at the Start variant (#493).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_aa_draft: Option<InitialAaDraftState>,

    /// Active Auctioning the Heroes state during `GamePhase::Setup` (#475).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero_auction: Option<HeroAuctionState>,

    /// Transient buffer for events emitted during effect queue resolution (e.g. auto-resolved choices).
    /// Drained by the action pipeline after each action. Not persisted or serialized.
    #[serde(skip)]
    pub event_buffer: Vec<crate::events::GameEvent>,

    /// Transient outcome recorded when the most recent combat ended, read by the
    /// action pipeline to synthesize `CombatEnded` and retained for post-combat
    /// scenario/assault/coop hooks until cleared on the next combat entry. Not persisted or serialized.
    #[serde(skip)]
    pub completed_combat: Option<CompletedCombat>,
}

/// Per-unit elemental attack contribution committed during a PvP exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PvpUnitContribution {
    pub unit_instance_id: UnitInstanceId,
    pub elements: ElementalValues,
    #[serde(default)]
    pub prevented: bool,
}

/// Snapshot of a committed PvP attack awaiting blocking and/or damage assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PvpPendingAttack {
    pub elements: ElementalValues,
    pub total_attack: u32,
    pub remaining_damage: u32,
    #[serde(default)]
    pub block_applied: u32,
    #[serde(default)]
    pub is_melee: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attacking_unit_ids: Vec<UnitInstanceId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributions: Vec<PvpUnitContribution>,
    #[serde(default)]
    pub hero_contributed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub taunt_redirect_unit_id: Option<UnitInstanceId>,
    #[serde(default)]
    pub mana_spent: u32,
}

/// Active Player vs. Player combat state (mutually exclusive with `GameState::combat`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PvpCombatState {
    pub aggressor_id: PlayerId,
    pub aggressor_idx: usize,
    pub defender_id: PlayerId,
    pub defender_idx: usize,
    pub combat_hex_coord: HexCoord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggressor_origin: Option<HexCoord>,
    pub is_at_fortified_site: bool,
    pub phase: PvpCombatPhase,
    pub sub_phase: PvpSubPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_attacker_id: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defender_attendance: Option<PvpDefenderAttendance>,
    #[serde(default)]
    pub consecutive_passes: u8,
    #[serde(default)]
    pub pre_attendance_plunder_checked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_attack: Option<PvpPendingAttack>,
    #[serde(default)]
    pub swiftness_removed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub current_attack_unit_ids: Vec<UnitInstanceId>,
    /// Per-unit accumulated attack deltas during the current `PvpSubPhase::Attack`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub current_attack_unit_pools: BTreeMap<UnitInstanceId, AccumulatedAttack>,
    /// Units that contributed to the current `PvpSubPhase::Block` (for `PerEnemy`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub current_block_unit_ids: Vec<UnitInstanceId>,
    /// Mana spent by `current_attacker_id` during the current `PvpSubPhase::Attack` (#135).
    #[serde(default)]
    pub current_attack_mana_spent: u32,
    /// Player who reduced the most recent PvP attack to 0 damage (for `BlockedSuccessfully`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_block_reduced_to_zero_by: Option<PlayerId>,
    /// Unprevented opponent units from attacks reduced to 0 by each player (for `Disease`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocked_units_by_player: BTreeMap<PlayerId, Vec<UnitInstanceId>>,
    /// Cumulative blocked enemy count per player across successful blocks (for `PerEnemyBlocked`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocked_enemy_counts_by_player: BTreeMap<PlayerId, u32>,
    /// Deferred Melee elemental attacks granted by `PossessEnemy` (#459).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub possessed_attacks: BTreeMap<PlayerId, ElementalValues>,
    /// Deferred Melee elemental attacks granted by `Burning Shield` Attack mode in `RangedSiege`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deferred_melee_attacks: BTreeMap<PlayerId, ElementalValues>,
    /// Cumulative Hero wounds added to hand per player during this PvP combat (for knockout).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub wounds_to_hand_by_player: BTreeMap<PlayerId, u32>,
    /// Players who added a non-enemy wound to their hand during pre-Melee-Attack PvP phases.
    /// Tracked separately from `wounds_to_hand_by_player` so self-inflicted card wounds
    /// suppress *Dodge and Weave* without counting toward enemy-attack Knockout.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub non_enemy_wounds_to_hand_pre_attack: BTreeSet<PlayerId>,
}

impl PvpCombatState {
    /// Whether `player_id` added any wound (enemy or non-enemy) to hand before Attack phase.
    pub fn took_hand_wound_before_attack(&self, player_id: &PlayerId) -> bool {
        self.wounds_to_hand_by_player
            .get(player_id)
            .copied()
            .unwrap_or(0)
            > 0
            || self.non_enemy_wounds_to_hand_pre_attack.contains(player_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VolkareFleeConsequence {
    None,
    Penalty {
        #[serde(default)]
        wounds_to_hand: u32,
        #[serde(default)]
        reputation_delta: i8,
        #[serde(default)]
        fame_delta: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolkareAttackPhase {
    AwaitingResponse,
    InLimitedCombat,
    InFullTurn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingVolkareAttack {
    pub target_player_idx: usize,
    pub troop_token_ids: Vec<EnemyTokenId>,
    pub phase: VolkareAttackPhase,
    pub can_flee: bool,
    pub flee_consequence: VolkareFleeConsequence,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_rolled_die: Option<ManaColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat_outcome: Option<VolkareCombatOutcome>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareAttackOutcome {
    pub target_player_idx: usize,
    pub fled: bool,
    pub took_full_turn: bool,
    pub combat_outcome: Option<VolkareCombatOutcome>,
}

/// Volkare-specific outcome recorded on `CompletedCombat` for downstream
/// scenario/assault/coop handling (`#489`, `#490`, `#491`, `#499`, `#506`, `#508`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareCombatOutcome {
    pub troops_defeated: Vec<(EnemyTokenId, EnemyColor)>,
    pub all_troops_in_combat_defeated: bool,
    pub volkare_army_defeated: bool,
}

// =============================================================================
// Volkare Cooperative Combat (Assault & Defense, #491)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareCoopMode {
    Assault,
    Defense,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareCoopPhase {
    /// Defense only: coordinator (earliest defender after Volkare) selects split or declines.
    Proposing,
    /// Invited/assigned participants accept or decline the proposed split.
    AwaitingResponses,
    /// Defense only: current active participant chooses Full Turn vs Limited Combat.
    AwaitingAttention,
    /// Assault only: current active participant prepares and moves onto Volkare's hex.
    PreMove,
    /// Active participant is resolving their sequential Volkare combat leg.
    InCombat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VolkareCoopDistributionEntry {
    pub player_idx: usize,
    pub elite_count: u32,
    pub common_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolkareCoopParticipant {
    pub player_id: PlayerId,
    pub player_idx: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assault_origin: Option<HexCoord>,
    pub elite_count: u32,
    pub common_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assigned_troop_ids: Vec<EnemyTokenId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took_full_turn: Option<bool>,
    #[serde(default)]
    pub entered: bool,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub succeeded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat_outcome: Option<VolkareCombatOutcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingVolkareCoopState {
    pub mode: VolkareCoopMode,
    pub phase: VolkareCoopPhase,
    pub volkare_coord: HexCoord,
    pub proposer_idx: usize,
    /// Defense only: ordered candidate defenders in cyclic Round Order after Volkare.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eligible_defender_idxs: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invited_player_idxs: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distribution: Vec<VolkareCoopDistributionEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_player_idxs: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_die_color: Option<ManaColor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<VolkareCoopParticipant>,
    #[serde(default)]
    pub active_participant_idx: usize,
    /// Assault only: rampaging hexes already provoked by an earlier participant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claimed_provoked_hexes: Vec<HexCoord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareCoopParticipantOutcome {
    pub player_idx: usize,
    pub took_full_turn: bool,
    pub combat_outcome: Option<VolkareCombatOutcome>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolkareCoopOutcome {
    pub mode: VolkareCoopMode,
    pub agreement_reached: bool,
    pub all_succeeded: bool,
    pub volkare_army_defeated: bool,
    pub troops_defeated: Vec<(EnemyTokenId, EnemyColor)>,
    pub participants: Vec<VolkareCoopParticipantOutcome>,
}

/// Outcome of a combat as it actually finished (recorded at combat end).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedCombat {
    /// Every enemy in the combat was defeated (or all Volkare troops in Volkare combat).
    pub victory: bool,
    /// Number of defeated enemies remaining in combat at its end.
    pub enemies_defeated: u32,
    /// Fame accumulated by the combat's attacks before end-of-combat adjustments.
    pub fame_gained: u32,
    /// Damage for the acting hero before out-of-turn cleanup resets the turn counters.
    pub wounds_taken: u32,
    pub knocked_out: bool,
    /// Volkare-specific defeat details when `combat_context == CombatContext::Volkare`.
    pub volkare_outcome: Option<VolkareCombatOutcome>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn older_combat_and_city_snapshots_ignore_unused_fields() {
        let combat = serde_json::to_value(CombatState {
            phase: CombatPhase::Block,
            wounds_this_combat: 2,
            ..CombatState::default()
        })
        .unwrap();
        let city = serde_json::to_value(CityState {
            color: BasicManaColor::Red,
            garrison: Vec::new(),
            level: 3,
            secondary_color: None,
            partner_coord: None,
        })
        .unwrap();
        let mut old_combat = combat.as_object().unwrap().clone();
        old_combat.extend(
            json!({
                "attacks_this_phase": 1,
                "pending_damage": {},
                "pending_block": {},
                "pending_swift_block": {},
                "declared_block_target": null,
                "declared_block_attack_index": 0,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        let mut old_city = city.clone();
        old_city["leader_enemy_id"] = Value::Null;

        let restored_combat: CombatState =
            serde_json::from_value(Value::Object(old_combat)).unwrap();
        let restored_city: CityState = serde_json::from_value(old_city).unwrap();
        assert_eq!(serde_json::to_value(restored_combat).unwrap(), combat);
        assert_eq!(serde_json::to_value(restored_city).unwrap(), city);
    }

    #[test]
    fn paused_level_up_requires_a_reader_that_can_finish_turn_cleanup() {
        let serialized = serde_json::to_value(EndTurnStage::LevelUpRewards).unwrap();
        assert!(serde_json::from_value::<u8>(serialized.clone()).is_err());
        assert_eq!(
            serde_json::from_value::<EndTurnStage>(serialized).unwrap(),
            EndTurnStage::LevelUpRewards,
        );
    }

    #[test]
    fn paused_combat_rewards_uses_continuation_serde_encoding() {
        let serialized = serde_json::to_value(EndTurnStage::CombatRewards).unwrap();
        assert!(serde_json::from_value::<u8>(serialized.clone()).is_err());
        assert_eq!(serialized, serde_json::json!("combat_rewards"));
        assert_eq!(
            serde_json::from_value::<EndTurnStage>(serialized).unwrap(),
            EndTurnStage::CombatRewards,
        );
    }

    #[test]
    fn player_flags_bitfield() {
        let mut flags = PlayerFlags::empty();
        assert!(!flags.contains(PlayerFlags::KNOCKED_OUT));

        flags.insert(PlayerFlags::KNOCKED_OUT);
        assert!(flags.contains(PlayerFlags::KNOCKED_OUT));

        flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);
        assert!(flags.contains(PlayerFlags::KNOCKED_OUT));
        assert!(flags.contains(PlayerFlags::HAS_MOVED_THIS_TURN));
        assert!(!flags.contains(PlayerFlags::IS_RESTING));
    }

    #[test]
    fn crystals_default() {
        let c = Crystals::default();
        assert_eq!(c.red, 0);
        assert_eq!(c.blue, 0);
        assert_eq!(c.green, 0);
        assert_eq!(c.white, 0);
    }

    #[test]
    fn elemental_values_total() {
        let ev = ElementalValues {
            physical: 3,
            fire: 2,
            ice: 1,
            cold_fire: 0,
        };
        assert_eq!(ev.total(), 6);
    }

    #[test]
    fn map_state_default() {
        let map = MapState::default();
        assert!(map.hexes.is_empty());
        assert!(map.tiles.is_empty());
    }

    #[test]
    fn tile_placement_rotation_serde_default_and_roundtrip() {
        let legacy_json = json!({
            "tile_id": "starting_a",
            "center_coord": { "q": 0, "r": 0 },
            "revealed": true
        });
        let legacy: TilePlacement = serde_json::from_value(legacy_json.clone()).unwrap();
        assert_eq!(legacy.rotation, 0);
        assert_eq!(legacy.revealed_by, None);
        // rotation == 0 and revealed_by == None omit fields for baseline GameState snapshot compatibility
        assert_eq!(serde_json::to_value(&legacy).unwrap(), legacy_json);

        for r in 1..=5u8 {
            let placement = TilePlacement {
                tile_id: TileId::Countryside1,
                center_coord: HexCoord::new(1, -3),
                revealed: true,
                rotation: r,
                revealed_by: Some(PlayerId::from("player_0")),
            };
            let serialized = serde_json::to_value(&placement).unwrap();
            let restored: TilePlacement = serde_json::from_value(serialized).unwrap();
            assert_eq!(restored.rotation, r);
            assert_eq!(restored.revealed_by, Some(PlayerId::from("player_0")));
            assert_eq!(restored.tile_id, TileId::Countryside1);
            assert_eq!(restored.center_coord, HexCoord::new(1, -3));
        }
    }

    #[test]
    fn pending_queue_in_player_state_default() {
        let q = PendingQueue::new();
        assert!(q.is_empty());
    }

    #[test]
    fn combat_state_is_boxed() {
        // Verify the Option<Box<CombatState>> is small on the stack
        assert_eq!(
            std::mem::size_of::<Option<Box<CombatState>>>(),
            std::mem::size_of::<usize>()
        );
    }

    #[test]
    fn legacy_paid_thugs_damage_influence_deserializes_and_scopes_safely() {
        let mut raw = serde_json::to_value(CombatState::default()).unwrap();
        let obj = raw.as_object_mut().unwrap();
        obj.remove("paid_thugs_damage_influence_by_player");
        obj.insert(
            "paid_thugs_damage_influence".to_string(),
            serde_json::json!({ "unit_thug": true }),
        );

        let mut restored: CombatState = serde_json::from_value(raw).unwrap();
        let p0 = PlayerId::from("player_0");
        let p1 = PlayerId::from("player_1");
        let thug = UnitInstanceId::from("unit_thug");

        // Non-cooperative combat honors legacy flat entry.
        assert!(restored.has_paid_thugs_damage_influence(&p0, &thug));

        // Cooperative combat ignores legacy flat entry so payments stay player-scoped.
        restored.enemy_assignments = Some(BTreeMap::new());
        assert!(!restored.has_paid_thugs_damage_influence(&p0, &thug));
        restored.record_thugs_damage_influence_payment(&p0, &thug);
        assert!(restored.has_paid_thugs_damage_influence(&p0, &thug));
        assert!(!restored.has_paid_thugs_damage_influence(&p1, &thug));
    }

    #[test]
    fn map_state_walls_serde_defaults_and_skips_empty() {
        let empty_map = MapState::default();
        let mut serialized = serde_json::to_value(&empty_map).unwrap();
        assert!(
            serialized.get("walls").is_none(),
            "empty walls should be omitted from serialized MapState"
        );
        let obj = serialized.as_object_mut().unwrap();
        obj.remove("walls");
        let restored: MapState = serde_json::from_value(serialized).unwrap();
        assert!(restored.walls.is_empty());

        let mut walled_map = MapState::default();
        walled_map.walls.insert(HexEdge::new(HexCoord::new(0, 0), HexCoord::new(1, 0)));
        let walled_json = serde_json::to_value(&walled_map).unwrap();
        assert!(walled_json.get("walls").is_some());
        let restored_walled: MapState = serde_json::from_value(walled_json).unwrap();
        assert_eq!(restored_walled.walls, walled_map.walls);
    }
}
