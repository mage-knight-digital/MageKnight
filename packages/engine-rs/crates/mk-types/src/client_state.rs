//! Client-visible state — the filtered view sent to players.
//!
//! These types mirror `GameState` but hide private information:
//! - Other players' hand cards (count only)
//! - Deck/discard contents (count only)
//! - Unrevealed enemy/ruins token identities
//! - Unrevealed tile identities
//! - Internal engine state (rng, modifiers, etc.)

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::enums::*;
use crate::hex::{HexCoord, HexEdge};
use crate::ids::*;
use crate::state::{
    AccumulatedAttack, BannerAttachment, Crystals, ElementalValues, HeroAuctionSubPhase,
    InteractiveCombatRevealStatus,
    KeptEnemyToken, MagicalSeal, MazeEntryState, PvpPendingAttack, VolkareCoopDistributionEntry,
    VolkareCoopMode, VolkareCoopPhase, VolkareMovementMode,
};

fn default_true() -> bool {
    true
}

// =============================================================================
// Top-level client state
// =============================================================================

/// Client-visible state of Volkare's Camp in city-replacement variants (#499).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientVolkareCampState {
    pub coord: HexCoord,
    pub level: u32,
    pub is_conquered: bool,
    pub pursued_hexes: BTreeMap<String, PlayerId>,
}

/// Top-level filtered game state sent to a specific player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientGameState {
    pub phase: GamePhase,
    pub round_phase: RoundPhase,
    pub time_of_day: TimeOfDay,
    pub round: u32,
    pub current_player_id: PlayerId,
    /// The player whose private view this filtered snapshot was built for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub viewer_player_id: Option<PlayerId>,
    pub turn_order: Vec<PlayerId>,
    pub end_of_round_announced_by: Option<PlayerId>,

    pub players: Vec<ClientPlayer>,
    pub map: ClientMapState,
    pub source: ClientManaSource,
    pub offers: ClientOffers,
    pub deck_counts: ClientDeckCounts,
    pub combat: Option<ClientCombatState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pvp_combat: Option<ClientPvpCombatState>,

    pub wound_pile_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub scenario_id: Option<ScenarioId>,
    pub scenario_end_triggered: bool,
    pub game_ended: bool,
    /// True when the viewer is currently permitted to concede the match.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub concede_allowed: bool,
    pub winning_player_id: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub final_score_result: Option<crate::scoring::FinalScoreResult>,
    pub total_rounds: u32,
    /// Shades of Tezla Ambush Variant: all non-starting-tile rampaging enemies gain Ambush.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambush_variant: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub day_night_sequence: Option<DayNightSequence>,
    /// Resolved `TimeOfDay` for each round `1..=total_rounds`, projected from `scenario_config`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub round_schedule: Option<Vec<TimeOfDay>>,
    /// True once "Darkness is Coming" has triggered permanent Night for the rest of the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub darkness_fallen: bool,
    /// True once the starting Portal has closed at the end of Day 1 (One to Return).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub portal_closed: bool,
    pub dummy_player: Option<ClientDummyPlayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub volkare: Option<ClientVolkareState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub volkare_camp: Option<ClientVolkareCampState>,
    /// Dynamic client-visible state for Volkare's Quest (#508).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub volkare_quest: Option<ClientVolkareQuestState>,
    /// Pending cooperative city assault proposal visible to participants and table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pending_cooperative_assault: Option<ClientCooperativeAssaultProposal>,
    /// Active sequential cooperative city assault state (Pre-Move and Combat).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub cooperative_assault: Option<ClientCooperativeAssaultState>,
    /// Active Volkare cooperative assault or defense state (#491).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pending_volkare_coop: Option<ClientVolkareCoopState>,
    /// Active pursuing enemies on the map (Shades of Tezla).
    #[serde(default)]
    pub pursuing_enemies: Vec<ClientPursuingEnemy>,
    /// True when the Shades of Tezla Pursuit Variant is enabled for this game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pursuit_variant: bool,
    /// True when the Shades of Tezla "Starting at a Higher Level" draft is enabled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub higher_level_draft: bool,
    /// True when the "Drafting at the Start" (Deck Building) variant is enabled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft_at_start: bool,
    /// Active Rampage! / More Rampage! side-quest variant (omitted when `none`).
    #[serde(default, skip_serializing_if = "RampageVariant::is_none")]
    pub rampage_variant: RampageVariant,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faction_leaders: Vec<ClientFactionLeaderState>,
    /// Active Magical Seals on the Fame track, strictly ascending by `row`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub magical_seals: Vec<MagicalSeal>,
    /// Client-visible Ghostly Attacks variant state (`#505`); hides face-down token IDs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub ghostly_attacks: Option<ClientGhostlyAttacksState>,
    /// Active Envy & Pity competitive catch-up variant (`#504`), if enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub envy_and_pity: Option<EnvyAndPityVariant>,
    /// Active end-of-Night Action Upgrades variant state (`#492`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub action_upgrades: Option<ClientActionUpgradesState>,
    /// Client-visible Auctioning the Heroes state during `GamePhase::Setup` (`#475`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub hero_auction: Option<ClientHeroAuctionState>,
}

/// Table-visible Action Upgrades state (#492).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientActionUpgradesState {
    pub displayed_aas: Vec<CardId>,
    pub remaining_pick_order: Vec<PlayerId>,
    pub scores: Vec<crate::state::ActionUpgradePlayerScore>,
}

/// Finalized hero assignment entry inside `ClientHeroAuctionState`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientHeroAuctionAssignment {
    pub player_id: PlayerId,
    pub hero: Hero,
    pub fame_paid: u32,
}

/// Client-visible state for the Auctioning the Heroes variant (`#475`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientHeroAuctionState {
    pub selection_order: Vec<PlayerId>,
    pub available_heroes: Vec<Hero>,
    pub assignments: Vec<ClientHeroAuctionAssignment>,
    pub sub_phase: HeroAuctionSubPhase,
    pub picker_id: PlayerId,
    pub nominated_hero: Option<Hero>,
    pub highest_bidder: Option<PlayerId>,
    pub highest_bid: u32,
    pub current_actor_id: Option<PlayerId>,
    pub min_bid: Option<u32>,
    pub can_match: bool,
}

/// Client-visible state for the Ghostly Attacks catch-up variant (`#505`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientGhostlyAttacksState {
    pub has_brown_token: bool,
    pub has_red_token: bool,
    pub queued_attacks: Vec<ClientQueuedGhostlyAttack>,
    /// Revealed ghostly enemy tokens currently awaiting a `FullTurn` vs `LimitedCombat` response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pending_attack: Option<ClientQueuedGhostlyAttack>,
}

/// Revealed ghostly enemy tokens waiting to attack a specific player before their next turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientQueuedGhostlyAttack {
    pub player_id: PlayerId,
    pub enemy_ids: Vec<EnemyId>,
    pub token_ids: Vec<EnemyTokenId>,
}

/// Client-visible pursuing enemy token marked with a Hero's shield.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPursuingEnemy {
    #[cfg_attr(feature = "ts-export", ts(type = "number"))]
    pub id: u64,
    pub token_id: EnemyTokenId,
    pub enemy_id: EnemyId,
    pub color: EnemyColor,
    pub target_player_id: PlayerId,
    pub coord: HexCoord,
    pub is_flipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub rampaging_type: Option<RampagingEnemyType>,
}

/// Filtered cooperative city assault proposal visible to all players.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientCooperativeAssaultProposal {
    pub initiator_id: PlayerId,
    pub initiator_idx: usize,
    pub hex_coord: HexCoord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub city_color: Option<BasicManaColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub secondary_city_color: Option<BasicManaColor>,
    pub invited_player_ids: Vec<PlayerId>,
    pub invited_player_idxs: Vec<usize>,
    pub distribution: Vec<ClientCooperativeDistributionEntry>,
    pub accepted_player_ids: Vec<PlayerId>,
    pub accepted_player_idxs: Vec<usize>,
}

/// Filtered active sequential cooperative city assault state visible to all players.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientCooperativeAssaultState {
    pub city_coord: HexCoord,
    pub participants: Vec<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub active_participant_id: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub challenged_rampaging_hexes: Option<Vec<HexCoord>>,
}

/// Single participant's enemy count in a cooperative assault proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientCooperativeDistributionEntry {
    pub player_id: PlayerId,
    pub player_idx: usize,
    pub enemy_count: u32,
}

// =============================================================================
// Player
// =============================================================================

/// Filtered player state. Other players' hands show count only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPlayer {
    pub id: PlayerId,
    pub hero: Hero,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub team: Option<Team>,
    pub position: Option<HexCoord>,

    // Fame & level
    pub fame: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub relic_pieces: Option<u32>,
    pub level: u32,
    pub reputation: i8,
    pub armor: u32,
    pub hand_limit: u32,
    pub command_tokens: u32,

    // Cards — hand is visible for self, hidden for others
    /// Full card list for self, empty for other players.
    pub hand: Vec<CardId>,
    /// Always set — card count (use this for other players).
    pub hand_count: usize,
    pub deck_count: usize,
    pub discard_count: usize,
    pub play_area: Vec<CardId>,
    /// Secret drafted Advanced Action cards (full list for self, empty for other players).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drafted_aa_cards: Vec<CardId>,
    /// Always set — count of secret drafted Advanced Action cards remaining.
    #[serde(default)]
    pub drafted_aa_count: usize,

    // Units
    pub units: Vec<ClientPlayerUnit>,
    pub attached_banners: Vec<BannerAttachment>,
    /// Instance ID of the unit bound to Norowas's Bonds of Loyalty slot, if occupied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub bonds_of_loyalty_unit_instance_id: Option<UnitInstanceId>,

    // Skills
    pub skills: Vec<SkillId>,

    // Resources
    pub crystals: Crystals,
    pub mana_tokens: Vec<ClientManaToken>,
    pub kept_enemy_tokens: Vec<KeptEnemyToken>,
    #[serde(default)]
    pub faction_tokens: Vec<ClientFactionToken>,

    // Turn tracking
    pub move_points: u32,
    pub influence_points: u32,
    pub healing_points: u32,

    // Combat accumulator (filtered — no assignment internals)
    pub combat_accumulator: ClientCombatAccumulator,

    // Tactic
    pub selected_tactic: Option<TacticId>,
    pub tactic_flipped: bool,
    pub stolen_mana_die: Option<ClientStolenDie>,

    // Flags (subset visible to client)
    pub has_moved_this_turn: bool,
    pub has_taken_action_this_turn: bool,
    pub has_combatted_this_turn: bool,
    pub used_mana_from_source: bool,
    pub played_card_from_hand_this_turn: bool,
    pub is_resting: bool,
    pub knocked_out: bool,
    #[serde(default)]
    pub is_interacting: bool,
    #[serde(default)]
    pub reputation_bonus_applied_this_turn: bool,
    /// True when this player is currently blocked from site or conquered-camp interaction specifically by X-space reputation (`-7`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub site_interaction_blocked_by_reputation: bool,
    /// Active `RecruitDiscount` modifiers (`discount > 0`) for this player (at most first non-penalizing + first penalizing).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recruit_discounts: Vec<ClientRecruitDiscount>,
    #[serde(default)]
    pub round_order_token_flipped: bool,
    #[serde(default)]
    pub eliminated: bool,

    // Pending state description (for UI display)
    pub pending: Option<ClientPendingInfo>,
    /// Pre-combat Move-spending state when entering a Maze or Labyrinth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub maze_entry: Option<MazeEntryState>,
}

/// Active unit recruitment discount modifier visible to client pricing displays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientRecruitDiscount {
    pub discount: u32,
    pub reputation_change: i32,
}

/// Minimal mana token info for client display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct ClientManaToken {
    pub color: ManaColor,
}

/// Face-up faction token in a player's play area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientFactionToken {
    pub token_id: FactionTokenId,
    pub acquired_this_turn: bool,
}

/// Filtered combat accumulator — only surface-level totals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientCombatAccumulator {
    pub attack: AccumulatedAttack,
    pub block: u32,
    pub block_elements: ElementalValues,
}

/// Stolen mana die info.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientStolenDie {
    pub die_id: SourceDieId,
    pub color: ManaColor,
    /// True after the player has already spent their Mana Steal die this turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub is_used: Option<bool>,
}

/// Client-visible unit info.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPlayerUnit {
    pub instance_id: UnitInstanceId,
    pub unit_id: UnitId,
    pub level: u8,
    pub state: UnitState,
    pub wounded: bool,
    /// Number of wounds currently on this unit (0 = healthy, 1 = wounded, 2 = poisoned).
    #[serde(default)]
    pub wound_count: u8,
    /// Persistent mana token on the unit card (Magic Familiars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub mana_token: Option<ManaColor>,
}

/// Description of pending state for UI display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPendingInfo {
    /// Machine-readable kind, e.g. "rethink", "midnight_meditation", "choice".
    /// Allows the client to show the correct overlay without string-matching `label`.
    pub kind: String,
    /// Human-readable label, e.g. "Choose an option".
    pub label: String,
    /// For choice-type pendings, descriptions of each option.
    pub options: Vec<String>,
    /// For subset-selection pendings, the currently selected indices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<usize>,
    /// Extra data for level-up reward selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub level_up_data: Option<ClientLevelUpData>,
    /// Owner-only data for the Higher-Level Start pre-game draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub higher_level_draft_data: Option<ClientHigherLevelDraftData>,
    /// Owner-only data for the Action Upgrades end-of-Night choice (#492).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub action_upgrades_data: Option<ClientActionUpgradesData>,
    /// Card IDs for pendings that need to display cards (meditation, crystal joy reclaim, preparation).
    /// For meditation: discard pile card IDs. For crystal joy reclaim: owner-only hand card IDs.
    /// For preparation: deck card IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_ids: Vec<CardId>,
    /// Skill IDs for pendings that select a skill by index (Circlet of Proficiency).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skill_ids: Vec<SkillId>,
    /// Owner-visible phase for multi-phase pendings (e.g., Tome of All Spells).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub phase: Option<String>,
    /// Owner-only structured metadata for PvP combat target pickers (#1578).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pvp_target_picker: Option<ClientPvpTargetPickerData>,
    /// Number of cards remaining to keep for multi-pick selections (e.g. Artifact draft).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub keep_count: Option<usize>,
}

/// Level-up reward data sent to the client for the selection UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientLevelUpData {
    pub level: u8,
    pub drawn_skills: Vec<SkillId>,
    pub common_pool_skills: Vec<SkillId>,
}

/// Owner-only drafting pool and budget for the Higher-Level Start variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientHigherLevelDraftData {
    pub starting_level: u32,
    pub influence_remaining: u32,
    pub free_aas_remaining: u32,
    pub drawn_aas: Vec<CardId>,
    pub drawn_units: Vec<UnitId>,
    /// Influence cost for each unit in `drawn_units` (same index order).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawn_unit_costs: Vec<u32>,
    pub drawn_spells: Vec<CardId>,
    pub drawn_artifacts: Vec<CardId>,
}

/// Owner-only prompt data for the Action Upgrades variant (#492).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientActionUpgradesData {
    pub phase: crate::pending::ActionUpgradesPhase,
    pub throwable_cards: Vec<CardId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub selected_aa_index: Option<usize>,
}

// =============================================================================
// Map
// =============================================================================

/// Filtered map state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientMapState {
    pub hexes: std::collections::BTreeMap<String, ClientHexState>,
    pub tiles: Vec<ClientTilePlacement>,
    /// Available tile slot positions (wedge shape ghost outlines), keyed by hex coord string.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tile_slots: std::collections::BTreeMap<String, ClientTileSlot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walls: Vec<HexEdge>,
}

/// A tile slot position for rendering ghost outlines on the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientTileSlot {
    pub coord: HexCoord,
    pub row: u32,
    pub filled: bool,
}

/// Filtered hex state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientHexState {
    pub coord: HexCoord,
    pub terrain: Terrain,
    pub tile_id: TileId,
    pub site: Option<ClientSite>,
    pub rampaging_enemies: Vec<RampagingEnemyType>,
    pub enemies: Vec<ClientHexEnemy>,
    pub ruins_token: Option<ClientRuinsToken>,
    pub shield_tokens: Vec<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub overlay_tile: Option<OverlayTileType>,
    /// True when rampaging enemies on this hex have scenario-granted Ambush (Hidden Valley / Ambush Variant).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub has_ambush: Option<bool>,
}

/// Filtered ruins token — token_id hidden when unrevealed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientRuinsToken {
    pub is_revealed: bool,
    /// Only present when `is_revealed` is true.
    pub token_id: Option<RuinsTokenId>,
}

/// Filtered hex enemy — token_id hidden when unrevealed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientHexEnemy {
    pub color: EnemyColor,
    pub is_revealed: bool,
    /// Only present when `is_revealed` is true.
    pub token_id: Option<EnemyTokenId>,
}

/// Filtered site — no deep mine colors (communicated via pending).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientSite {
    pub site_type: SiteType,
    pub owner: Option<PlayerId>,
    pub is_conquered: bool,
    pub is_burned: bool,
    /// True for Secret Dungeon Entrances / Secret Tombs spawned adjacent to Villages/Monasteries.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_secret: bool,
    pub city_color: Option<BasicManaColor>,
    /// Partner city color when this hex belongs to a Megapolis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub partner_city_color: Option<BasicManaColor>,
    /// Partner hex coordinate when this hex belongs to a Megapolis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub partner_coord: Option<HexCoord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub is_destroyed: Option<bool>,
    /// Effective city level (reveal-order or scenario default). Only set for cities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub city_level: Option<u32>,
    pub mine_color: Option<BasicManaColor>,
    /// Per-path shield ownership for Maze/Labyrinth sites.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub maze_paths: std::collections::BTreeMap<MazePath, PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub requires_liberation: Option<bool>,
    /// Sealing state for Graveyards requiring sealing (`Some(false)` = liberated unsealed, `Some(true)` = sealed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub is_sealed: Option<bool>,
}

/// Filtered tile placement — tile_id hidden when unrevealed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientTilePlacement {
    pub center_coord: HexCoord,
    pub revealed: bool,
    /// Only present when `revealed` is true.
    pub tile_id: Option<TileId>,
    /// Clockwise 60° rotation steps (`0..=5`). Redacted to `0` when unrevealed.
    #[serde(default)]
    pub rotation: u8,
}

// =============================================================================
// Mana source
// =============================================================================

/// Filtered mana source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct ClientManaSource {
    pub dice: Vec<ClientSourceDie>,
}

/// Filtered source die with computed stolen flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientSourceDie {
    pub id: SourceDieId,
    pub color: ManaColor,
    pub is_depleted: bool,
    pub taken_by_player_id: Option<PlayerId>,
    /// True if a player stole this die via Mana Steal tactic.
    pub is_stolen_by_tactic: bool,
}

// =============================================================================
// Combat
// =============================================================================

/// Filtered combat state — enemy definitions hydrated, internals stripped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientCombatState {
    pub phase: CombatPhase,
    pub enemies: Vec<ClientCombatEnemy>,
    pub wounds_this_combat: u32,
    pub fame_gained: u32,
    pub is_at_fortified_site: bool,
    #[serde(default)]
    pub is_wall_fortified: bool,
    /// Instance IDs of enemies targeted by the current attack declaration.
    pub declared_attack_targets: Option<Vec<CombatInstanceId>>,
    /// The attack type (Melee/Ranged/Siege) of the current declaration.
    pub declared_attack_type: Option<CombatType>,
    /// Total armor the player needs to overcome for the declared targets.
    pub declared_attack_armor_needed: Option<u32>,
    /// Faction Leader levels the declared attack would mark, when it targets a leader
    /// and is strong enough to reduce it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub declared_attack_levels_reduced: Option<u8>,
    /// Instance ID of the enemy whose unassigned attack is next to assign in AssignDamage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pending_damage_enemy_id: Option<CombatInstanceId>,
    /// Ordered eligible enemy instance IDs matching `SubsetSelect { index }` during RangedSiege/Attack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub eligible_attack_targets: Option<Vec<CombatInstanceId>>,
    /// True once all non-Volkare enemies are defeated and (in Volkare combat)
    /// Volkare's personal attack has no remaining work in the current phase.
    #[serde(default)]
    pub is_combat_won: bool,
    /// True during a Ghostly Attack combat (`#505`): Ranged/Siege -> Block -> AssignDamage only.
    #[serde(default)]
    pub is_ghostly_attack: bool,
    /// Whether units are generally allowed in this combat (`false` in Dungeons, Tombs,
    /// Burn Monastery, and 0-unit Maze/Labyrinth combats).
    #[serde(default = "default_true")]
    pub units_allowed: bool,
    /// When set (Maze/Labyrinth), only this chosen unit instance may participate in combat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub allowed_unit_instance_id: Option<UnitInstanceId>,
    /// Fighting player's unit instance IDs barred from participating in this combat
    /// (computed via `combat_resolution::is_unit_allowed_in_combat`; omitted when empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub disallowed_unit_instance_ids: Option<Vec<UnitInstanceId>>,
    /// Participants in cyclic Round Order during sequential cooperative city assault.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub cooperative_participants: Option<Vec<PlayerId>>,
    /// Currently fighting participant during sequential cooperative city assault.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub active_cooperative_participant_id: Option<PlayerId>,
    /// Per-player enemy instance ID assignments during cooperative combat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub enemy_assignments: Option<BTreeMap<String, Vec<String>>>,
    /// Interactive Combat variant state (`#488`), with `selected_color` redacted per viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub interactive_combat: Option<ClientInteractiveCombatState>,
}

/// Client-visible state for the Interactive Combat variant (`#488`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientInteractiveCombatState {
    pub overseer_id: PlayerId,
    pub target_enemy_instance_id: CombatInstanceId,
    pub reveal_status: InteractiveCombatRevealStatus,
    /// Visible only to the overseer until `reveal_status == Revealed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub selected_color: Option<ManaColor>,
}

/// Scenario marker and printed profile at its current level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientFactionLeaderState {
    pub leader_id: EnemyId,
    pub faction: Faction,
    pub initial_level: u8,
    pub current_level: u8,
    pub marked_levels: BTreeMap<u8, PlayerId>,
    pub position: Option<HexCoord>,
    pub defeated: bool,
    pub armor: u32,
    pub armor_elusive: Option<u32>,
    pub fame_per_level: u32,
    // Printed accompaniment at the scenario's initial level, before any draws.
    pub accompanying_enemies: Vec<EnemyColor>,
    pub resistances: Vec<ResistanceElement>,
    pub abilities: Vec<EnemyAbilityType>,
    pub attacks: Vec<ClientEnemyAttack>,
    pub summons: Vec<EnemyColor>,
}

/// Combat enemy with hydrated definition fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientCombatEnemy {
    pub instance_id: CombatInstanceId,
    pub enemy_id: EnemyId,
    /// Zero-based index of this enemy in `CombatState.enemies` (matches `enemy_index` in
    /// `LegalAction::AssignDamageToHero` / `AssignDamageToUnit`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub engine_index: Option<usize>,

    // Hydrated from EnemyDefinition
    pub name: String,
    pub color: EnemyColor,
    /// Optional Shades of Tezla faction association.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub faction: Option<Faction>,
    pub attack: u32,
    pub attack_element: Element,
    pub armor: u32,
    /// Effective armor after active combat modifiers, city bonuses, Defend, Vampiric, and Elusive rules.
    #[serde(default)]
    pub effective_armor: u32,
    pub fame: u32,
    pub resistances: Vec<ResistanceElement>,
    /// Effective resistances after active resistance-removal modifiers (e.g. Expose, Know Your Prey).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub effective_resistances: Option<Vec<ResistanceElement>>,
    pub abilities: Vec<EnemyAbilityType>,
    /// Multi-attack info (None for single-attack enemies).
    pub attacks: Option<Vec<ClientEnemyAttack>>,
    /// Per-attack incoming/remaining damage during `CombatPhase::AssignDamage`, indexed by
    /// `attack_index` (omitted outside AssignDamage).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attacks_damage_remaining: Vec<ClientEnemyAttackDamage>,

    // Per-enemy combat state
    pub is_blocked: bool,
    pub is_defeated: bool,
    /// True when this combat participant is General Volkare's personal attack.
    #[serde(default)]
    pub is_volkare: bool,
    #[serde(default)]
    pub is_faction_leader: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub leader_level: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summons: Vec<EnemyColor>,
}

/// Per-attack damage assignment state exposed during `CombatPhase::AssignDamage`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientEnemyAttackDamage {
    /// Total incoming damage for this attack (after modifiers, Cumbersome, city bonuses, and Brutal).
    pub total_damage: u32,
    /// Unassigned damage remaining on this attack (0 when blocked, cancelled, defeated, skipped, or assigned).
    pub remaining_damage: u32,
    /// Effective attack element (after `ConvertAttackElement` modifiers).
    pub element: Element,
    /// Whether Brutal is currently active on this attack (includes Red City bonus; respects nullifiers).
    pub is_brutal: bool,
    /// Whether Poison is currently active on this attack (includes Green City bonus; respects nullifiers).
    pub is_poison: bool,
    /// Whether Paralyze is currently active on this attack (respects nullifiers).
    pub is_paralyze: bool,
}

/// Individual attack entry for multi-attack enemies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct ClientEnemyAttack {
    pub damage: u32,
    pub element: Element,
    pub ability: Option<EnemyAbilityType>,
}

// =============================================================================
// Offers & decks
// =============================================================================

/// Offers visible to all players, including Advanced Actions placed in the Units offer by monasteries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientOffers {
    pub units: Vec<UnitId>,
    pub advanced_actions: Vec<CardId>,
    pub spells: Vec<CardId>,
    pub monastery_advanced_actions: Vec<CardId>,
}

/// Deck counts (contents never revealed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientDeckCounts {
    pub spells: usize,
    pub advanced_actions: usize,
    pub artifacts: usize,
    pub units: usize,
}

// =============================================================================
// Dummy player
// =============================================================================

/// Minimal dummy player info for solo mode display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientDummyPlayer {
    pub hero: Hero,
    pub deck_count: usize,
    pub discard_count: usize,
    pub tactic_id: Option<TacticId>,
}

// =============================================================================
// Volkare
// =============================================================================

/// Client-visible Volkare army — unrevealed tokens redact `token_id` to `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientVolkareArmy {
    pub level: u32,
    pub tokens: Vec<ClientHexEnemy>,
    pub is_defeated: bool,
}

/// Client-visible Volkare state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientVolkareState {
    pub position: Option<HexCoord>,
    pub movement_mode: VolkareMovementMode,
    pub mana_die: ManaColor,
    pub selected_tactic: Option<TacticId>,
    pub round_order_token_flipped: bool,
    pub is_defeated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub army: Option<ClientVolkareArmy>,
    #[serde(default)]
    pub deed_deck_count: usize,
    #[serde(default)]
    pub deed_discard: Vec<CardId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indecisive_unit_marks: Vec<Option<ManaColor>>,
    #[serde(default)]
    pub slowdown_kills: u32,
}

/// Client-visible Volkare's Quest state (#508).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientVolkareQuestState {
    pub portal_coord: HexCoord,
    pub portal_closed: bool,
    pub fearful_unit_slots: Vec<ManaColor>,
    pub volkare_won: bool,
}

/// Client-visible participant status in a Volkare cooperative combat (#491).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientVolkareCoopParticipant {
    pub player_id: PlayerId,
    pub player_idx: usize,
    pub elite_count: u32,
    pub common_count: u32,
    #[serde(default)]
    pub assigned_troop_token_ids: Vec<EnemyTokenId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub took_full_turn: Option<bool>,
    pub completed: bool,
    pub succeeded: bool,
}

/// Client-visible Volkare cooperative assault/defense state (#491).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientVolkareCoopState {
    pub mode: VolkareCoopMode,
    pub phase: VolkareCoopPhase,
    pub volkare_coord: HexCoord,
    pub proposer_id: PlayerId,
    pub proposer_idx: usize,
    #[serde(default)]
    pub eligible_defender_ids: Vec<PlayerId>,
    #[serde(default)]
    pub invited_player_ids: Vec<PlayerId>,
    #[serde(default)]
    pub distribution: Vec<VolkareCoopDistributionEntry>,
    #[serde(default)]
    pub accepted_player_ids: Vec<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub shared_die_color: Option<ManaColor>,
    #[serde(default)]
    pub participants: Vec<ClientVolkareCoopParticipant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub active_participant_id: Option<PlayerId>,
}

/// Effective PvP combat stats for a participant's unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPvpUnitStats {
    pub effective_armor: u32,
    #[serde(default)]
    pub effective_resistances: Vec<ResistanceElement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub damage_cost: Option<u32>,
}

/// Which PvP interactive target picker is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ClientPvpTargetPickerKind {
    SelectCombatEnemy,
    KnowYourPreyTarget,
    BurningShieldWound,
    ShieldBashArmor,
    WingsOfNightTarget,
    BannerOfFearTarget,
    PossessEnemyTarget,
}

/// Selectable option inside a PvP interactive target picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPvpTargetOption {
    pub choice_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub unit_instance_id: Option<UnitInstanceId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_opponent_attack: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_done: bool,
    pub label: String,
}

/// Owner-only metadata for PvP interactive target pickers (#1578).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPvpTargetPickerData {
    pub kind: ClientPvpTargetPickerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub excluded_resistance: Option<ResistanceElement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_unit_ids: Vec<UnitInstanceId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub armor_reduction: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub targets_so_far: Option<u32>,
    pub options: Vec<ClientPvpTargetOption>,
}

/// Filtered Player vs. Player combat state sent to clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ClientPvpCombatState {
    pub aggressor_id: PlayerId,
    pub defender_id: PlayerId,
    pub combat_hex_coord: HexCoord,
    pub is_at_fortified_site: bool,
    pub phase: PvpCombatPhase,
    pub sub_phase: PvpSubPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub current_attacker_id: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub defender_attendance: Option<PvpDefenderAttendance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub pending_attack: Option<PvpPendingAttack>,
    #[serde(default)]
    pub swiftness_removed: bool,
    #[serde(default)]
    pub consecutive_passes: u8,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unit_stats: BTreeMap<UnitInstanceId, ClientPvpUnitStats>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn client_tile_placement_rotation_serde_default_and_roundtrip() {
        let legacy_json = json!({
            "centerCoord": { "q": 0, "r": 0 },
            "revealed": true,
            "tileId": "starting_a"
        });
        let legacy: ClientTilePlacement = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(legacy.rotation, 0);

        for r in 1..=5u8 {
            let placement = ClientTilePlacement {
                center_coord: HexCoord::new(3, -2),
                revealed: true,
                tile_id: Some(TileId::Countryside2),
                rotation: r,
            };
            let serialized = serde_json::to_value(&placement).unwrap();
            let restored: ClientTilePlacement = serde_json::from_value(serialized).unwrap();
            assert_eq!(restored.rotation, r);
            assert_eq!(restored.tile_id, Some(TileId::Countryside2));
            assert_eq!(restored.center_coord, HexCoord::new(3, -2));
        }
    }
}
