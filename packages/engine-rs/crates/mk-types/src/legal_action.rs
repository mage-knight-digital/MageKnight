//! Fully parameterized, executable actions — the LegalAction enum.
//!
//! Every variant carries all data needed for execution. This lives in mk-types
//! (zero engine deps) so it can be used across crate boundaries.

use serde::{Deserialize, Serialize};

fn is_zero_i32(value: &i32) -> bool {
    *value == 0
}

use crate::enums::{
    BasicManaColor, Element, FactionTokenDiscardBonus, GladeWoundChoice, Hero, ManaColor,
    ManaSourceType, MazePath, PvpArtifactLocation, PvpDefenderAttendance, SidewaysAs, Terrain,
};
use crate::hex::HexCoord;
use crate::ids::{
    CardId, CombatInstanceId, FactionTokenId, PlayerId, SkillId, TacticId, UnitId, UnitInstanceId,
};
use crate::modifier::CombatValueType;

/// Info about a mana source used to power a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub struct ManaSourceInfo {
    #[serde(rename = "type")]
    pub source_type: ManaSourceType,
    pub color: ManaColor,
    /// Required when source_type is `Die`.
    #[serde(default, rename = "dieId", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub die_id: Option<String>,
}

/// Data for a tactic decision resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TacticDecisionData {
    /// Mana Steal: take this die from the source.
    ManaSteal { die_index: usize },
    /// Preparation: take this card from deck to hand.
    Preparation { deck_card_index: usize },
    /// Sparing Power: stash top deck card.
    SparingPowerStash,
    /// Sparing Power: take all stashed cards to hand.
    SparingPowerTake,
    /// Long Night (mid-draw): shuffle discard, put up to 3 cards into deck, and continue drawing.
    LongNightActivate,
    /// Long Night (mid-draw): decline activation and finish ending the turn.
    LongNightSkip,
}

/// Player decision for a scheduled card end-turn effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CardEndTurnDecision {
    Accept,
    Skip,
    /// Discard a card from hand (indexed by `discard_index` into `player.hand`)
    /// to reclaim the source card from `play_area`.
    /// Field/variant name is retained for wire and RL vocabulary compatibility (#1774).
    SelectDiscard { discard_index: Option<usize> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareAttackDecision {
    Flee,
    FaceVolkareFullTurn,
    FaceVolkareLimited,
}

/// Player decision for resolving a revealed Ghostly Attack before their turn (`#505`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum GhostlyAttackDecision {
    FullTurn,
    LimitedCombat,
}

/// Sub-action for the Shades of Tezla "Starting at a Higher Level" pre-game draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HigherLevelDraftAction {
    ClaimFreeAdvancedAction { index: usize },
    BuyAdvancedAction { index: usize },
    BuyUnit {
        index: usize,
        /// Basic mana color paid via 1 crystal when drafting `UNIT_MAGIC_FAMILIARS`
        /// (placed as a persistent mana token on the drafted unit; `None` for all other units).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        mana_color: Option<BasicManaColor>,
    },
    BuySpell { index: usize, use_crystal: bool },
    BuyArtifact { index: usize },
    BuyCrystal { color: BasicManaColor },
    Finish,
}

/// Sub-action for the Action Upgrades end-of-Night deck-building variant (#492).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionUpgradesAction {
    PickAdvancedAction { aa_index: usize },
    ThrowAwayCard { card_index: usize },
    Skip,
}

/// A fully parameterized, executable action.
///
/// Every variant carries all data needed for execution — no further
/// lookups or validation required. Enumerated by `enumerate_legal_actions()`
/// in mk-engine, consumed by `apply_legal_action()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub enum LegalAction {
    SelectTactic {
        tactic_id: TacticId,
    },
    RemoveTactic {
        tactic_id: TacticId,
    },
    PlayCardBasic {
        hand_index: usize,
        card_id: CardId,
    },
    PlayCardPowered {
        hand_index: usize,
        card_id: CardId,
        /// Mana color used to power. `None` for free-powered artifacts.
        mana_color: Option<BasicManaColor>,
    },
    PlayCardSideways {
        hand_index: usize,
        card_id: CardId,
        sideways_as: SidewaysAs,
    },
    Move {
        target: HexCoord,
        cost: u32,
    },
    /// Dungeon Lords: move directly between conquered Dungeons/Tombs via underground passages.
    UndergroundTravel {
        target: HexCoord,
        cost: u32,
    },
    /// Dungeon Lords: choose an adjacent hex to place a Secret Dungeon or Secret Tomb.
    SelectSecretSiteHex {
        coord: HexCoord,
    },
    Explore {
        #[serde(default)]
        target_center: HexCoord,
    },
    ResolveChoice {
        choice_index: usize,
    },
    ResolveDiscardForBonus {
        choice_index: usize,
        discard_count: usize,
    },
    ResolveDecompose {
        /// Index of the hand card to decompose (must be BasicAction or AdvancedAction).
        hand_index: usize,
    },
    ChallengeRampaging {
        hex: HexCoord,
    },
    /// Add one remaining adjacent rampaging hex during `ChallengeRampagingSelection`.
    AddRampagingHex {
        hex: HexCoord,
    },
    /// Confirm the current rampaging challenge selection and enter combined combat.
    ConfirmRampagingChallenge,
    DeclareBlock {
        enemy_instance_id: CombatInstanceId,
        attack_index: usize,
    },
    SpendMoveOnCumbersome {
        enemy_instance_id: CombatInstanceId,
    },
    ResolveTacticDecision {
        data: TacticDecisionData,
    },
    ActivateTactic,
    /// Initiate mana search — enters SubsetSelection for rerollable dice.
    InitiateManaSearch,
    /// Begin interaction with an inhabited site (village, monastery, keep, tower, city).
    /// Gates commerce actions and influence sideways behind IS_INTERACTING flag.
    BeginInteraction,
    /// Enter Peaceful Moment's healing conversion loop.
    /// Transitions from the IS_PEACEFUL_MOMENT_HEALING accumulation window
    /// into the PeacefulMomentConversion pending choice.
    BeginPeacefulMomentHealing,
    EnterSite,
    /// Commit to a Maze/Labyrinth path during the pre-combat Move-spending sub-phase.
    EnterMazePath {
        path: MazePath,
    },
    /// Abandon Maze/Labyrinth entry without drawing an enemy or entering combat.
    AbandonMazeEntry,
    InteractSite {
        healing: u32,
    },
    /// Heal 1 wound on a unit at a healing site (Village: 3 Inf/HP, Monastery: 2 Inf/HP).
    /// Combines any accumulated healing_points with site-purchased healing points.
    HealUnitAtSite {
        unit_instance_id: UnitInstanceId,
    },
    /// Spend 1 accumulated healing_point to remove 1 Wound from the hero's hand.
    /// Usable anytime outside combat, including while Resting.
    SpendHealingOnHero,
    /// Spend accumulated healing_points (equal to unit level) to heal 1 wound on a unit.
    /// Usable anytime outside combat, including while Resting.
    SpendHealingOnUnit {
        unit_instance_id: UnitInstanceId,
    },
    PlunderSite,
    DeclinePlunder,
    /// Decline an optional post-combat Free Explore (Hidden Valley).
    SkipFreeExplore,
    ResolveGladeWound {
        choice: GladeWoundChoice,
    },
    RecruitUnit {
        unit_id: UnitId,
        offer_index: usize,
        influence_cost: u32,
        /// When `true`, recruit into Norowas's `Bonds of Loyalty` command slot
        /// (-5 Influence, dungeon-usable, cannot be disbanded).
        // WHY: Parameterized inline instead of a follow-up ChoiceResolution so each
        // action carries its real Influence cost up front, Undo stays single-step,
        // and RL/commerce_search need no extra pending ply.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        use_bonds_of_loyalty: bool,
        /// Non-zero reputation delta incurred by opting into a penalizing
        /// `RecruitDiscount` modifier (e.g. `-1` for Krang's *Ruthless Coercion*).
        #[serde(default, skip_serializing_if = "is_zero_i32")]
        discount_reputation_penalty: i32,
        /// Basic mana color paid to recruit `UNIT_MAGIC_FAMILIARS` (placed as a
        /// persistent mana token on the recruited unit; `None` for all other units).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        mana_color: Option<BasicManaColor>,
    },
    ActivateUnit {
        unit_instance_id: UnitInstanceId,
        ability_index: usize,
    },
    AssignDamageToHero {
        enemy_index: usize,
        attack_index: usize,
    },
    AssignDamageToUnit {
        enemy_index: usize,
        attack_index: usize,
        unit_instance_id: UnitInstanceId,
    },
    /// Step 1 of level-up: pick a skill from drawn pair or common pool.
    ChooseLevelUpSkill {
        /// Index into drawn_skills (if from_common_pool=false) or common_skills (if true).
        skill_index: usize,
        /// True if picking from common_skills instead of the drawn pair.
        from_common_pool: bool,
    },
    /// Step 2 of level-up: pick an AA from the offer (only when skill was from drawn pair).
    ChooseLevelUpAdvancedAction {
        advanced_action_id: CardId,
    },
    /// Pick one item in an ongoing subset selection.
    SubsetSelect { index: usize },
    /// Confirm the current subset selection (execute it).
    SubsetConfirm,
    ResolveCardEndTurnEffect {
        decision: CardEndTurnDecision,
    },
    ResolveBannerProtection {
        /// true = remove all wounds received this turn, false = keep them
        remove_all: bool,
    },
    EndTurn,
    DeclareRest,
    CompleteRest {
        discard_hand_index: Option<usize>,
    },
    UseSkill {
        skill_id: SkillId,
    },
    /// Advance Krang's Master of Chaos wheel 1 step clockwise for free (no bonus effect)
    /// at the start of turn when not used on the previous turn.
    RotateMasterOfChaosFree,
    ReturnInteractiveSkill {
        skill_id: SkillId,
    },
    /// Flip a special skill token back face-up (Shamanic Ritual as the turn action,
    /// or Arcane Disguise by paying 1 green mana).
    FlipSkillBack {
        skill_id: SkillId,
    },
    ResolveSourceOpeningReroll {
        reroll: bool,
    },
    /// Training: select a card from hand to throw away, or select AA from offer.
    ResolveTraining {
        /// In SelectCard phase: hand index of the card to throw away.
        /// In SelectFromOffer phase: index into available_offer_cards.
        selection_index: usize,
    },
    /// Book of Wisdom: select a card from hand to discard, or select from offer.
    ResolveBookOfWisdom {
        /// In SelectCard phase: hand index of the card to throw away.
        /// In SelectFromOffer phase: index into available_offer_cards.
        selection_index: usize,
    },
    /// Tome of All Spells: select a card from hand to discard, or select spell from offer.
    ResolveTomeOfAllSpells {
        /// In SelectCard phase: hand index of the card to throw away.
        /// In SelectSpell phase: index into available_spells.
        selection_index: usize,
    },
    /// Circlet of Proficiency: select a skill to use (basic) or acquire (powered).
    ResolveCircletOfProficiency {
        selection_index: usize,
    },
    /// Maximal Effect: select an action card from hand whose effect will be multiplied.
    ResolveMaximalEffect {
        /// Hand index of the card to consume.
        hand_index: usize,
    },
    /// Meditation: select a card from discard, or place selected cards together on top/bottom of deck.
    ResolveMeditation {
        /// In SelectCards phase: discard index of the card to select.
        /// In PlaceCards phase: index into selected_card_ids of the card placed closer to the top of the deck.
        selection_index: usize,
        /// In PlaceCards phase: true = all selected cards on top of deck, false = all on bottom of deck.
        /// None in SelectCards phase.
        place_on_top: Option<bool>,
    },
    /// Meditation: done selecting cards (transition to PlaceCards phase).
    MeditationDoneSelecting,
    /// Resolve a declared attack — applies accumulated attack against declared targets.
    ResolveAttack,
    EndCombatPhase,
    /// Voluntarily announce end of round (multiplayer). Other players get one final turn each.
    AnnounceEndOfRound,
    /// Propose a cooperative assault on a city.
    ProposeCooperativeAssault {
        hex_coord: HexCoord,
        invited_player_idxs: Vec<usize>,
        distribution: Vec<(usize, u32)>,
    },
    /// Respond to a cooperative assault proposal (accept or decline).
    RespondToCooperativeProposal {
        accept: bool,
    },
    /// Cancel a cooperative assault proposal (initiator only).
    CancelCooperativeProposal,
    /// Buy a spell from the offer at a conquered Mage Tower or Blue City (7 influence + matching mana).
    BuySpell {
        card_id: CardId,
        offer_index: usize,
        mana_color: BasicManaColor,
    },
    /// Learn an AA from the monastery offer (6 influence).
    LearnAdvancedAction {
        card_id: CardId,
        offer_index: usize,
    },
    /// Burn a monastery — enter combat with a violet enemy.
    BurnMonastery,
    /// Druid Nights: end movement on a Magical Glade to place the player's Shield token.
    /// When `replace_player` is `Some(id)`, removes that opponent's Shield first (Competitive cap).
    ActivateMagicalGlade {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        replace_player: Option<crate::ids::PlayerId>,
    },
    /// Druid Nights: spend turn Action during a Night round on a non-inhabited hex to fight
    /// enemies scaled to the player's marked Magical Glades for 2x Fame and end-of-turn crystals.
    PerformIncantation,
    /// Select a reward card/unit from the offer after site conquest.
    SelectReward {
        card_id: CardId,
        reward_index: usize,
        unit_id: Option<UnitId>,
    },
    /// Pay mana tribute at an Ancient Ruins altar for fame.
    AltarTribute {
        mana_sources: Vec<ManaSourceInfo>,
    },
    /// Seal a liberated Graveyard by paying 1 mana (free non-action; +1 Rep + Shield).
    SealGraveyard {
        mana_source: ManaSourceInfo,
    },
    /// Assign a banner artifact card to a unit (free action).
    AssignBanner {
        hand_index: usize,
        card_id: CardId,
        unit_instance_id: UnitInstanceId,
    },
    /// Use Banner of Courage to ready a spent unit (once per round).
    UseBannerCourage {
        unit_instance_id: UnitInstanceId,
    },
    /// Use Banner of Fear to cancel an enemy attack in Block phase.
    UseBannerFear {
        unit_instance_id: UnitInstanceId,
        enemy_instance_id: CombatInstanceId,
        attack_index: usize,
    },
    /// Buy an artifact at a conquered red city (drawn blind from deck top).
    BuyArtifact,
    /// Buy an Advanced Action at a conquered green city (from main AA offer, replenished).
    BuyCityAdvancedAction {
        card_id: CardId,
        offer_index: usize,
    },
    /// Blind draw from AA deck at a conquered green city (6 influence).
    BuyCityAdvancedActionFromDeck,
    /// Gain an Advanced Action from the main AA offer using an active `LearningDiscount` modifier.
    BuyLearningAdvancedAction {
        card_id: CardId,
        offer_index: usize,
        destination: crate::modifier::LearningDestination,
    },
    /// Pay 2 Influence to add an elite unit from the unit deck to the offer (white city).
    AddEliteToOffer,
    /// Pay 1 Influence to add a regular (silver) unit from the unit deck to the offer
    /// at or adjacent to a conquered Volkare's Camp (#499).
    AddRegularUnitToOffer,
    /// Hunt Stragglers at or adjacent to a conquered Volkare's Camp (#499).
    PursueStragglers {
        target: crate::enums::PursuitTarget,
    },
    /// Convert accumulated move points to attack during combat (Agility card).
    ConvertMoveToAttack {
        move_points: u32,
        attack_type: CombatValueType,
    },
    /// Convert accumulated influence points to block during combat (Diplomacy card).
    ConvertInfluenceToBlock {
        influence_points: u32,
        element: Option<Element>,
    },
    /// Apply a +1 block boost to a chosen element (Spirit Guides / CombatValue::Block modifier).
    /// Available during Block phase when a CombatValue::Block modifier is active.
    ApplyBlockBoost {
        element: Element,
    },
    /// Pay 2 influence to allow Heroes unit to participate in fortified assault.
    PayHeroesAssaultInfluence,
    /// Pay 2 influence to allow Thugs unit to absorb unblocked damage.
    PayThugsDamageInfluence {
        unit_instance_id: UnitInstanceId,
    },
    /// Resolve Magic Familiars unit maintenance at round reset.
    ResolveUnitMaintenance {
        unit_instance_id: UnitInstanceId,
        keep_unit: bool,
        crystal_color: Option<BasicManaColor>,
        new_mana_token_color: Option<BasicManaColor>,
    },
    /// Select a hex for terrain cost reduction (Druidic Paths basic).
    ResolveHexCostReduction {
        coordinate: HexCoord,
    },
    /// Select a terrain type for cost reduction (Druidic Paths powered).
    ResolveTerrainCostReduction {
        terrain: Terrain,
    },
    /// Crystal roll came up gold — player chooses which color crystal to gain.
    ResolveCrystalRollColor {
        color: BasicManaColor,
    },
    /// Select one artifact to keep from a draw-N+1 selection.
    SelectArtifact {
        card_id: CardId,
    },
    /// Forfeit a unit reward (no command slots and player declines to disband).
    ForfeitUnitReward,
    /// Disband an existing unit to make room for a reward unit.
    DisbandUnitForReward {
        unit_instance_id: UnitInstanceId,
        reward_unit_id: UnitId,
    },
    /// Forfeit turn when hand+deck empty and end of round already announced by another player.
    ForfeitTurn,
    /// Activate a face-up faction token in the player's play area.
    UseFactionToken {
        token_id: FactionTokenId,
    },
    /// Discard a face-up faction token while interacting for +1 Fame or +3 Influence.
    DiscardFactionTokenForBonus {
        token_id: FactionTokenId,
        bonus: FactionTokenDiscardBonus,
    },
    /// Explicitly end the movement phase when pursued (allows combat-only hands to trigger Pursuit).
    EndMovement,
    /// Choose the tied closest hex for a pursuing enemy token to move into.
    ResolvePursuitMove {
        target: HexCoord,
    },
    ResolveVolkareAttack {
        decision: VolkareAttackDecision,
    },
    /// Choose Full Turn or Limited Combat when facing a revealed Ghostly Attack (`#505`).
    ResolveGhostlyAttack {
        decision: GhostlyAttackDecision,
    },
    /// Propose a Cooperative Assault or Cooperative Defense split against Volkare (#491).
    ProposeVolkareCoop {
        invited_player_idxs: Vec<usize>,
        distribution: Vec<crate::state::VolkareCoopDistributionEntry>,
    },
    /// Accept or decline a pending Volkare Cooperative Combat proposal (#491).
    RespondToVolkareCoop {
        accept: bool,
    },
    /// Cancel a pending Volkare Cooperative Assault proposal (proposer only, #491).
    CancelVolkareCoop,
    /// Decline Cooperative Defense during the coordinator's proposing phase (#491).
    DeclineVolkareCoopDefense,
    /// Resolve the Control Over the Offers round-end choice (solo variant).
    ResolveControlOverOffers {
        remove_middle_aa: bool,
        remove_middle_spell: bool,
    },
    /// Shades of Tezla: take one action in the Higher-Level Start pre-game draft.
    ResolveHigherLevelDraft {
        action: HigherLevelDraftAction,
    },
    /// Variant: take one action in the end-of-Night Action Upgrades choice (#492).
    ResolveActionUpgrades {
        action: ActionUpgradesAction,
    },
    /// Initiate Player vs. Player combat against a rival sharing the same non-exempt hex.
    InitiatePvp {
        target_player_id: PlayerId,
    },
    /// Choose Full or Partial attendance as the Defender in PvP combat.
    ChoosePvpAttendance {
        attendance: PvpDefenderAttendance,
    },
    /// Assign full blocker-Hero Armor damage to deal 1 Wound to the PvP blocker's Hero.
    AssignPvpDamageToHero,
    /// Assign full effective (possibly resistance-doubled) Unit Armor damage to wound a PvP blocker's Unit.
    AssignPvpDamageToUnit {
        unit_instance_id: UnitInstanceId,
    },
    /// Spend 5 damage during PvP Melee `AssignDamage` to steal an Artifact from the blocker.
    StealPvpArtifact {
        card_id: CardId,
        location: PvpArtifactLocation,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts-export", ts(optional))]
        unit_instance_id: Option<UnitInstanceId>,
    },
    /// Spend unmodified Move cost damage during PvP Melee `AssignDamage` to force the blocker to retreat.
    ForcePvpRetreat {
        destination: HexCoord,
        cost: u32,
    },
    /// Pay 1 mana to permanently remove the lowest remaining Magical Seal (`#503`).
    RemoveMagicalSeal {
        row: u32,
        mana_color: ManaColor,
    },
    /// Resolve the Lost Legion Envy & Pity optional wound removal before round draw (`#504`).
    ResolvePityWound {
        remove_wound: bool,
    },
    /// Drafting at the Start: pick one Advanced Action card from the current draft hand (`#493`).
    ResolveInitialAaDraft {
        selection_index: usize,
    },
    /// Drafting at the Start: pick one set-aside drafted AA to shuffle into deck at Day end (`#493`).
    ResolveDraftedAaInsert {
        selection_index: usize,
    },
    /// Nominate an available Hero during the Auctioning the Heroes setup phase (`#475`).
    PickAuctionHero {
        hero: Hero,
    },
    /// Challenge or raise/match during Auctioning the Heroes (`#475`).
    BidHeroAuction {
        fame: u32,
    },
    /// Agree with the pick or fold from the current Hero auction (`#475`).
    PassHeroAuction,
    /// Interactive Combat (`#488`): overseer secretly selects a spare mana die color.
    SelectInteractiveCombatColor {
        color: ManaColor,
    },
    Undo,
}

/// A set of legal actions for a specific player at a specific epoch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegalActionSet {
    /// The epoch at which these actions were computed.
    pub epoch: u64,
    /// The player these actions are for.
    pub player_idx: usize,
    /// The legal actions, in deterministic order.
    pub actions: Vec<LegalAction>,
}

#[cfg(test)]
mod tests {
    use super::{CardEndTurnDecision, LegalAction};

    #[test]
    fn card_end_turn_decisions_have_stable_wire_shape() {
        let accept = serde_json::to_value(LegalAction::ResolveCardEndTurnEffect {
            decision: CardEndTurnDecision::Accept,
        })
        .unwrap();
        assert_eq!(accept, serde_json::json!({
            "ResolveCardEndTurnEffect": { "decision": { "type": "accept" } }
        }));

        let select_discard = serde_json::to_value(LegalAction::ResolveCardEndTurnEffect {
            decision: CardEndTurnDecision::SelectDiscard {
                discard_index: Some(2),
            },
        })
        .unwrap();
        assert_eq!(select_discard, serde_json::json!({
            "ResolveCardEndTurnEffect": {
                "decision": { "type": "select_discard", "discard_index": 2 }
            }
        }));
    }
}
