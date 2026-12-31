//! Game events emitted by the engine after each action.
//!
//! Events are used for:
//! - Replay artifact recording (messageLog entries include events)
//! - Activity feed in the client UI
//! - Debugging and tracing
//!
//! Events describe *what happened* — they are output-only and never consumed
//! by the engine. The state is the source of truth; events are a narration layer.

use serde::{Deserialize, Serialize};

use crate::enums::{
    BasicManaColor, CombatPhase, CombatType, Faction, Hero, ManaColor, PvpArtifactLocation,
    PvpCombatOutcome, PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase, SidewaysAs, SiteType,
    TileId, TimeOfDay,
};
use crate::hex::HexCoord;
use crate::ids::{CardId, EnemyId, FactionTokenId, PlayerId, SkillId, TacticId, UnitId};
use crate::state::ElementalValues;

/// A game event emitted by the engine.
///
/// Serializes with `{ "type": "variantName", ...fields }` using camelCase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GameEvent {
    /// A new game has started.
    GameStarted {
        seed: u32,
        hero: Hero,
    },

    /// A player's turn has started.
    TurnStarted {
        player_id: PlayerId,
        round: u32,
        time_of_day: TimeOfDay,
    },

    /// A player's turn has ended.
    TurnEnded {
        player_id: PlayerId,
    },

    /// A player selected their tactic for the round.
    TacticSelected {
        player_id: PlayerId,
        tactic_id: TacticId,
    },

    /// A card was played from hand.
    CardPlayed {
        player_id: PlayerId,
        card_id: CardId,
        mode: CardPlayMode,
        /// Human-readable effect description (e.g. "Attack 4 Fire").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        effect_description: Option<String>,
        /// Mana color used for powered plays.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        mana_color: Option<BasicManaColor>,
    },

    /// A player moved to a new hex.
    PlayerMoved {
        player_id: PlayerId,
        from: HexCoord,
        to: HexCoord,
    },

    /// A new map tile was explored and placed.
    TileExplored {
        player_id: PlayerId,
        tile_id: TileId,
        center: HexCoord,
    },

    /// Combat has started at a site.
    CombatStarted {
        player_id: PlayerId,
        hex: HexCoord,
        /// Enemy IDs in this combat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        enemy_ids: Option<Vec<EnemyId>>,
    },

    /// Combat has ended.
    CombatEnded {
        player_id: PlayerId,
        /// Whether all enemies were defeated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        victory: Option<bool>,
        /// Total fame earned during this combat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        total_fame_gained: Option<u32>,
        /// Number of enemies defeated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        enemies_defeated: Option<u32>,
    },

    /// A player entered a site (monastery, village, etc.).
    SiteEntered {
        player_id: PlayerId,
        hex: HexCoord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        site_type: Option<SiteType>,
    },

    /// A player began interacting with a site (spending influence).
    SiteInteractionStarted {
        player_id: PlayerId,
        site_type: SiteType,
    },

    /// A player completed a site interaction (commerce).
    SiteInteractionCompleted {
        player_id: PlayerId,
        site_type: SiteType,
        /// What was purchased/done (e.g. "BuySpell", "LearnAdvancedAction", "Heal").
        interaction: String,
        /// Card gained from this interaction, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        card_id: Option<CardId>,
        /// Number of wounds healed, if applicable.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        healing: Option<u32>,
    },

    /// A choice was resolved (generic — covers pending choices).
    ChoiceResolved {
        player_id: PlayerId,
        /// Zeroed for private Scout targets; action resolution uses the actual index.
        choice_index: usize,
        /// Source card that created this choice, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        card_id: Option<CardId>,
        /// Source skill that created this choice, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        skill_id: Option<SkillId>,
        /// Human-readable description of the chosen option.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        chosen_description: Option<String>,
    },

    /// A round has ended (day/night transition).
    RoundEnded {
        round: u32,
    },

    /// End-of-Day mana dice roll for the "Darkness is Coming" variant.
    DarknessCheck {
        round: u32,
        die_1: ManaColor,
        die_2: ManaColor,
        darkness_fallen: bool,
    },

    /// An enemy was defeated in combat.
    EnemyDefeated {
        player_id: PlayerId,
        enemy_id: EnemyId,
        /// Fame earned from defeating this enemy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        fame_gained: Option<u32>,
    },

    /// A player gained fame.
    FameGained {
        player_id: PlayerId,
        amount: u32,
    },

    /// A player took a wound.
    WoundTaken {
        player_id: PlayerId,
    },

    /// A player leveled up.
    LevelUp {
        player_id: PlayerId,
        new_level: u32,
    },

    /// A player gained a crystal.
    CrystalGained {
        player_id: PlayerId,
        color: BasicManaColor,
    },

    /// A unit was recruited.
    UnitRecruited {
        player_id: PlayerId,
        unit_id: UnitId,
    },

    /// A unit was activated (ability used).
    UnitActivated {
        player_id: PlayerId,
        unit_id: UnitId,
        /// Human-readable description of the ability effect (e.g. "Attack 3 Fire").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        effect_description: Option<String>,
    },

    /// A unit was wounded.
    UnitWounded {
        player_id: PlayerId,
        unit_id: UnitId,
    },

    /// A unit was destroyed.
    UnitDestroyed {
        player_id: PlayerId,
        unit_id: UnitId,
    },

    /// A skill was gained (from level up).
    SkillGained {
        player_id: PlayerId,
        skill_id: SkillId,
    },

    /// Reputation changed.
    ReputationChanged {
        player_id: PlayerId,
        old_value: i8,
        new_value: i8,
    },

    /// Combat phase changed.
    CombatPhaseChanged {
        phase: CombatPhase,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        summary: Option<String>,
    },

    /// A combat phase ended with an optional summary (e.g. skipped phase).
    CombatPhaseEnded {
        player_id: PlayerId,
        phase: CombatPhase,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        summary: Option<String>,
    },

    /// A player declared a block against an enemy attack.
    BlockDeclared {
        player_id: PlayerId,
        enemy_id: EnemyId,
        attack_index: usize,
        block_used: u32,
        required_block: u32,
        success: bool,
        enemy_fully_blocked: bool,
    },

    /// A player resolved an attack against one or more enemies.
    AttackResolved {
        player_id: PlayerId,
        attack_type: CombatType,
        enemy_ids: Vec<EnemyId>,
        effective_attack: u32,
        total_armor: u32,
        defeated: bool,
        fame_gained: u32,
    },

    /// Unblocked enemy attack damage was assigned to the hero or a unit.
    DamageAssigned {
        player_id: PlayerId,
        enemy_id: EnemyId,
        attack_index: usize,
        damage: u32,
        /// Unit that absorbed the damage, or None if assigned to the hero.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        target_unit_id: Option<UnitId>,
        wounds: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unit_destroyed: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        poison: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        paralyze: bool,
    },

    /// A site was conquered.
    SiteConquered {
        player_id: PlayerId,
        site_type: SiteType,
    },

    /// A reward was selected (spell, artifact, advanced action).
    RewardSelected {
        player_id: PlayerId,
        card_id: CardId,
    },

    /// A card was gained (from offer, reward, etc.).
    CardGained {
        player_id: PlayerId,
        card_id: CardId,
    },

    /// A player's hand was revealed to the table (e.g., Mind Read / Mind Steal with no matching card).
    HandRevealed {
        player_id: PlayerId,
        cards: Vec<CardId>,
    },

    /// A player declared rest.
    Rested {
        player_id: PlayerId,
    },

    /// A player completed rest (discarding a wound or non-wound card).
    RestCompleted {
        player_id: PlayerId,
    },

    /// A player used a skill.
    SkillUsed {
        player_id: PlayerId,
        skill_id: SkillId,
        /// Human-readable description of the skill's effect.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        effect_description: Option<String>,
    },

    /// A player returned an interactive skill to its owner.
    InteractiveSkillReturned {
        player_id: PlayerId,
        skill_id: SkillId,
    },

    /// A player drew a faction token from defeating a faction enemy.
    FactionTokenDrawn {
        player_id: PlayerId,
        token_id: FactionTokenId,
        faction: Faction,
    },

    /// A subset selection was started (Rethink, rest wound discard, mana search, etc.).
    SubsetSelectionStarted {
        player_id: PlayerId,
        kind: String,
    },

    /// A subset selection was confirmed.
    SubsetSelectionConfirmed {
        player_id: PlayerId,
        kind: String,
        count: usize,
    },

    /// Generic action event for actions without a specific event type.
    ActionTaken {
        player_id: PlayerId,
        action_type: String,
        /// Human-readable detail about the action (e.g. terrain type, hex coord, color).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        detail: Option<String>,
    },

    /// A player performed an undo.
    Undone {
        player_id: PlayerId,
    },

    /// A player was eliminated from the scenario (e.g., caught on the closing Portal).
    PlayerEliminated {
        player_id: PlayerId,
        reason: String,
    },

    /// Player vs. Player combat began.
    PvpCombatStarted {
        aggressor_id: PlayerId,
        defender_id: PlayerId,
        hex: HexCoord,
        is_at_fortified_site: bool,
    },

    /// A PvP defender chose Full or Partial attendance.
    PvpAttendanceChosen {
        player_id: PlayerId,
        attendance: PvpDefenderAttendance,
    },

    /// A PvP attacker committed an attack.
    PvpAttackDeclared {
        attacker_id: PlayerId,
        blocker_id: PlayerId,
        phase: PvpCombatPhase,
        total_attack: u32,
        attack_elements: ElementalValues,
    },

    /// A PvP attacker passed on attacking.
    PvpAttackPassed {
        player_id: PlayerId,
        phase: PvpCombatPhase,
        consecutive_passes: u8,
    },

    /// A PvP blocker finished blocking a committed attack.
    PvpBlockResolved {
        blocker_id: PlayerId,
        attacker_id: PlayerId,
        phase: PvpCombatPhase,
        effective_block: u32,
        damage_reduction: u32,
        remaining_damage: u32,
        swiftness_removed: bool,
    },

    /// PvP combat transitioned to a new phase, sub-phase, or active participant.
    PvpPhaseChanged {
        phase: PvpCombatPhase,
        sub_phase: PvpSubPhase,
        active_player_id: PlayerId,
    },

    /// A PvP attacker assigned damage to the blocker's Hero or Unit.
    PvpDamageAssigned {
        attacker_id: PlayerId,
        blocker_id: PlayerId,
        damage: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        target_unit_id: Option<UnitId>,
        wounds: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fortitude_negated: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        knocked_out: bool,
    },

    /// A PvP attacker spent 5 damage during Melee `AssignDamage` to steal an Artifact.
    PvpArtifactStolen {
        attacker_id: PlayerId,
        blocker_id: PlayerId,
        card_id: CardId,
        location: PvpArtifactLocation,
    },

    /// A PvP attacker forced the blocker to retreat to an adjacent safe hex during Melee `AssignDamage`.
    PvpForcedRetreat {
        attacker_id: PlayerId,
        blocker_id: PlayerId,
        destination: HexCoord,
        damage_spent: u32,
    },

    /// A PvP attack was cancelled by a phase-skip effect (Block and Damage skipped).
    PvpAttackCancelled {
        attacker_id: PlayerId,
        blocker_id: PlayerId,
        phase: PvpCombatPhase,
    },

    /// PvP combat has ended (by forced retreat or double-pass draw).
    PvpCombatEnded {
        aggressor_id: PlayerId,
        defender_id: PlayerId,
        outcome: PvpCombatOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        victor_id: Option<PlayerId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        loser_id: Option<PlayerId>,
        fame_gained: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        aggressor_withdrew_to: Option<HexCoord>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_transferred: bool,
    },

    /// A player permanently removed the lowest remaining Magical Seal (`#503`).
    MagicalSealRemoved {
        player_id: PlayerId,
        row: u32,
        mana_color: ManaColor,
    },

    /// The Auctioning the Heroes setup phase began (`#475`).
    HeroAuctionStarted {
        selection_order: Vec<PlayerId>,
    },

    /// A player nominated a Hero during the auction (`#475`).
    HeroAuctionPicked {
        player_id: PlayerId,
        hero: Hero,
    },

    /// A player challenged, matched, or raised a Hero auction bid (`#475`).
    HeroAuctionBid {
        player_id: PlayerId,
        hero: Hero,
        fame: u32,
    },

    /// A player agreed with a pick or passed during a Hero auction (`#475`).
    HeroAuctionPassed {
        player_id: PlayerId,
        hero: Hero,
    },

    /// A player won a Hero during the auction (`#475`).
    HeroAuctionWon {
        player_id: PlayerId,
        hero: Hero,
        fame_paid: u32,
    },

    /// Interactive Combat (`#488`): overseer secretly selected a spare mana die color (color redacted).
    InteractiveCombatDieSelected {
        overseer_id: PlayerId,
        fighting_player_id: PlayerId,
    },

    /// Interactive Combat (`#488`): phase-start die reveal or elimination announcement.
    InteractiveCombatDieRevealed {
        fighting_player_id: PlayerId,
        phase: CombatPhase,
        /// `None` for "It is not white" (`RangedSiege`) or "It is not red" (`Block`);
        /// `Some(color)` when the die color is revealed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        revealed_color: Option<ManaColor>,
    },

    /// The game has ended.
    GameEnded {
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        winning_player_id: Option<PlayerId>,
    },
}

/// Canonical `GameEvent::GameEnded::reason` value when a player concedes early.
pub const GAME_ENDED_REASON_CONCEDED: &str = "player_conceded";
/// Canonical `GameEvent::GameEnded::reason` value for standard game completion.
pub const GAME_ENDED_REASON_GAME_OVER: &str = "game_over";
/// Canonical `GameEvent::GameEnded::reason` value when a hero ends One to Return on the Portal.
pub const GAME_ENDED_REASON_PORTAL_RETURN_VICTORY: &str = "portal_return_victory";
/// Canonical `GameEvent::GameEnded::reason` value when nobody stands on the Portal at scenario end.
pub const GAME_ENDED_REASON_PORTAL_RETURN_NO_WINNER: &str = "portal_return_no_winner";
/// Canonical `GameEvent::GameEnded::reason` value when every player is eliminated.
pub const GAME_ENDED_REASON_ALL_PLAYERS_ELIMINATED: &str = "all_players_eliminated";
/// Canonical `GameEvent::PlayerEliminated::reason` value for Day 1 Portal closure.
pub const PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1: &str = "portal_closed_day_1";

/// How a card was played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum CardPlayMode {
    Basic,
    Powered,
    Sideways(SidewaysAs),
}
