//! Action encoder — produces per-action features (6 vocab IDs + 34 scalars).
//!
//! Each legal action is encoded with vocabulary indices for embedding layers
//! and scalar features for the scoring network.

use mk_data::cards::get_card;
use mk_data::enemies::attack_count;
use mk_data::faction_tokens::{
    ALL_FACTION_TOKENS, FACTION_TOKEN_INTERACTION_FAME, FACTION_TOKEN_INTERACTION_INFLUENCE,
};
use mk_data::ruins_tokens::{get_ruins_token, RuinsTokenDef};
use mk_data::sites::{
    CITY_AA_PURCHASE_COST, CITY_ARTIFACT_PURCHASE_COST, CITY_ELITE_UNIT_COST,
    MONASTERY_AA_PURCHASE_COST, SPELL_PURCHASE_COST, VOLKARE_CAMP_REGULAR_UNIT_COST,
};
use mk_data::units::{
    UnitAbility, HEROES_ASSAULT_INFLUENCE_COST, THUGS_DAMAGE_INFLUENCE_COST,
};
use mk_engine::choice_description::{
    describe_pending_choice_option_semantics, ChoiceCardTargetKind, ChoiceManaColorKind,
    ChoiceResolutionOptionSemantics, MysteriousBoxOptionMode, PendingChoiceOptionSemantics,
};
use mk_engine::combat_resolution::{
    effective_enemy_armor, effective_enemy_attack, enemy_definition, evaluate_block,
    EffectiveEnemyAttack,
};
use mk_engine::modifiers::{effective_influence_to_block_cost, effective_move_to_attack_cost};
use mk_engine::movement::{get_effective_explore_cost_for_state, get_terrain_cost};
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, Element, FactionTokenDiscardBonus, Hero, ManaColor,
    ManaSourceType, MazePath, ResistanceElement, SidewaysAs,
};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::{CombatValueType, ShapeshiftTarget};
use mk_types::pending::{
    ActivePending, AltemMagesManaScaling, BookOfWisdomPhase, KnowYourPreyApplyOption,
    SubsetSelectionKind, TomeOfAllSpellsPhase, UnitAbilityChoiceOption,
};
use mk_types::state::{CombatEnemy, CombatState, ElementalValues, GameState, PlayerState};

use crate::source_derivation::derive_source;
use crate::types::{scale, terrain_difficulty, ActionFeatures, ACTION_SCALAR_DIM};
use crate::vocab::{
    encode_terrain, ACTION_ABANDON_MAZE_ENTRY, ACTION_ACTIVATE_MAGICAL_GLADE,
    ACTION_ADD_REGULAR_UNIT_TO_OFFER, ACTION_CANCEL_VOLKARE_COOP,
    ACTION_DECLINE_VOLKARE_COOP_DEFENSE, ACTION_ENTER_MAZE_PATH, ACTION_FLIP_SKILL_BACK,
    ACTION_PERFORM_INCANTATION, ACTION_PROPOSE_VOLKARE_COOP, ACTION_PURSUE_STRAGGLERS,
    ACTION_RESOLVE_GHOSTLY_ATTACK, ACTION_RESOLVE_VOLKARE_ATTACK, ACTION_RESPOND_TO_VOLKARE_COOP,
    ACTION_ROTATE_MASTER_OF_CHAOS_FREE, ACTION_SEAL_GRAVEYARD, ACTION_SKIP_FREE_EXPLORE,
    ACTION_TYPE_VOCAB, CARD_VOCAB, ENEMY_VOCAB, SKILL_VOCAB, UNIT_VOCAB,
};

// =============================================================================
// Action scalar slot layout (ACTION_SCALAR_DIM = 34)
// =============================================================================
//
// Preserves the 34-slot v2 wire layout while bumping encoding semantics
// to v6 (`FEATURE_ENCODING_VERSION = 6`).
//
// Disjoint slot reuse (`24..=26`):
// - Spatial hex/terrain actions (`Move`, `ForcePvpRetreat`, `ResolveHexCostReduction`,
//   `ResolveTerrainCostReduction`) write hex/terrain context to slots 24–26
//   (`SLOT_MOVE_TERRAIN_DIFFICULTY`, `SLOT_MOVE_HAS_SITE`, `SLOT_MOVE_HAS_ENEMIES`).
// - Combat, card, and choice actions write the 4-element one-hot to slots 23–26
//   (`SLOT_ELEMENT_PHYSICAL` ..= `SLOT_ELEMENT_COLD_FIRE`).
// These action branches never overlap and `action_type_id` separates them.

/// Primary scaled amount, card headline value, or binary decision flag.
pub const SLOT_AMOUNT: usize = 0;
/// `1.0` for `PlayCardPowered`, Mysterious Box powered, or Magic Talent powered spell option.
pub const SLOT_IS_POWERED: usize = 1;
/// `1.0` for `PlayCardBasic`, Mysterious Box basic, or Magic Talent basic spell option.
pub const SLOT_IS_BASIC: usize = 2;
/// `1.0` for `PlayCardSideways`.
pub const SLOT_IS_SIDEWAYS: usize = 3;
/// Relative target `dq / 10` (`Move`, `Explore`, `ChallengeRampaging`, `ScoutPeekHex`, etc.).
pub const SLOT_TARGET_DQ: usize = 4;
/// Relative target `dr / 10` (`Move`, `Explore`, `ChallengeRampaging`, `ScoutPeekHex`, etc.).
pub const SLOT_TARGET_DR: usize = 5;
/// Mana count spent (`1 / 5` for `PlayCardPowered` with a mana color).
pub const SLOT_NUM_MANA: usize = 6;
/// `1.0` when targeting an enemy.
pub const SLOT_HAS_ENEMY_TARGET: usize = 7;
/// `1.0` when playing or targeting a card.
pub const SLOT_HAS_CARD: usize = 8;
/// `1.0` when activating, recruiting, or targeting a unit.
pub const SLOT_HAS_UNIT: usize = 9;
/// Movement or influence cost (`/ 10`).
pub const SLOT_COST: usize = 10;
/// `1.0` for end/confirm/done actions (`EndTurn`, `EndCombatPhase`, `SubsetConfirm`, choice `Done`).
pub const SLOT_IS_END: usize = 11;
/// Base slot for 6-color mana one-hot (`12..=17`: Red, Blue, Green, White, Gold, Black).
pub const SLOT_MANA_COLOR_BASE: usize = 12;
pub const SLOT_MANA_COLOR_RED: usize = SLOT_MANA_COLOR_BASE;
pub const SLOT_MANA_COLOR_BLUE: usize = SLOT_MANA_COLOR_BASE + 1;
pub const SLOT_MANA_COLOR_GREEN: usize = SLOT_MANA_COLOR_BASE + 2;
pub const SLOT_MANA_COLOR_WHITE: usize = SLOT_MANA_COLOR_BASE + 3;
pub const SLOT_MANA_COLOR_GOLD: usize = SLOT_MANA_COLOR_BASE + 4;
pub const SLOT_MANA_COLOR_BLACK: usize = SLOT_MANA_COLOR_BASE + 5;
/// Move value (`/ 10`).
pub const SLOT_MOVE_VALUE: usize = 18;
/// Choice, selection, or discard index (`/ 5`, or `/ 20` for `CardEndTurnDecision::SelectDiscard`).
pub const SLOT_CHOICE_INDEX: usize = 19;
/// `1.0` for Melee combat type.
pub const SLOT_COMBAT_TYPE_MELEE: usize = 20;
/// `1.0` for Ranged combat type.
pub const SLOT_COMBAT_TYPE_RANGED: usize = 21;
/// `1.0` for Siege combat type.
pub const SLOT_COMBAT_TYPE_SIEGE: usize = 22;
/// Base slot for 4-element one-hot (`23..=26`: Physical, Fire, Ice, ColdFire).
pub const SLOT_ELEMENT_BASE: usize = 23;
pub const SLOT_ELEMENT_PHYSICAL: usize = SLOT_ELEMENT_BASE;
pub const SLOT_ELEMENT_FIRE: usize = SLOT_ELEMENT_BASE + 1;
pub const SLOT_ELEMENT_ICE: usize = SLOT_ELEMENT_BASE + 2;
pub const SLOT_ELEMENT_COLD_FIRE: usize = SLOT_ELEMENT_BASE + 3;
/// Target hex terrain difficulty for `Move` (disjoint reuse of `SLOT_ELEMENT_FIRE`).
pub const SLOT_MOVE_TERRAIN_DIFFICULTY: usize = 24;
/// `1.0` if target hex has a site for `Move` (disjoint reuse of `SLOT_ELEMENT_ICE`).
pub const SLOT_MOVE_HAS_SITE: usize = 25;
/// `1.0` if target hex has enemies for `Move` (disjoint reuse of `SLOT_ELEMENT_COLD_FIRE`).
pub const SLOT_MOVE_HAS_ENEMIES: usize = 26;
/// `1.0` if `Move` provokes adjacent rampaging enemies.
pub const SLOT_MOVE_PROVOKES_RAMPAGING: usize = 27;
/// Attack value (`/ 10`).
pub const SLOT_ATTACK_VALUE: usize = 28;
/// Required block (`/ 20`) for `DeclareBlock`.
pub const SLOT_REQUIRED_BLOCK: usize = 29;
/// Enemy attack damage (`/ 10`).
pub const SLOT_ENEMY_ATTACK: usize = 30;
/// `1.0` if target enemy has Swift (`DeclareBlock`).
pub const SLOT_ENEMY_SWIFT: usize = 31;
/// `1.0` if target enemy has Brutal (`DeclareBlock`).
pub const SLOT_ENEMY_BRUTAL: usize = 32;
/// Target enemy armor or armor reduction (`/ 20`).
pub const SLOT_ENEMY_ARMOR: usize = 33;

const _: () = {
    assert!(SLOT_MANA_COLOR_BLACK + 1 == SLOT_MOVE_VALUE);
    assert!(SLOT_ELEMENT_COLD_FIRE + 1 == SLOT_MOVE_PROVOKES_RAMPAGING);
    assert!(SLOT_MOVE_TERRAIN_DIFFICULTY == SLOT_ELEMENT_FIRE);
    assert!(SLOT_MOVE_HAS_SITE == SLOT_ELEMENT_ICE);
    assert!(SLOT_MOVE_HAS_ENEMIES == SLOT_ELEMENT_COLD_FIRE);
    assert!(SLOT_ENEMY_ARMOR + 1 == ACTION_SCALAR_DIM);
};

#[derive(Default)]
struct ActionEntityIds {
    card_id: u16,
    unit_id: u16,
    enemy_id: u16,
    skill_id: u16,
    target_enemy_ids: Vec<u16>,
}

/// Encode all legal actions into ActionFeatures.
pub fn encode_actions(
    state: &GameState,
    player_idx: usize,
    actions: &[LegalAction],
) -> Vec<ActionFeatures> {
    actions
        .iter()
        .map(|action| encode_single_action(state, player_idx, action))
        .collect()
}

pub(crate) fn encode_single_action(
    state: &GameState,
    player_idx: usize,
    action: &LegalAction,
) -> ActionFeatures {
    let action_type_id = derive_action_type(action);
    let source_id = derive_source(action, state, player_idx);
    let mut entities = ActionEntityIds::default();
    let mut scalars = vec![0.0f32; ACTION_SCALAR_DIM];
    populate_action_features(action, state, player_idx, &mut entities, &mut scalars);

    ActionFeatures {
        action_type_id,
        source_id,
        card_id: entities.card_id,
        unit_id: entities.unit_id,
        enemy_id: entities.enemy_id,
        skill_id: entities.skill_id,
        target_enemy_ids: entities.target_enemy_ids,
        scalars,
    }
}

// =============================================================================
// Action type derivation
// =============================================================================

fn derive_action_type(action: &LegalAction) -> u16 {
    let type_str = match action {
        // RemoveTactic only occurs in multiplayer cooperative VoteOne; reuse
        // SELECT_TACTIC to avoid shifting FEATURE_VOCABULARY_VERSION.
        LegalAction::SelectTactic { .. } | LegalAction::RemoveTactic { .. } => "SELECT_TACTIC",
        LegalAction::PlayCardBasic { .. } | LegalAction::PlayCardPowered { .. } => "PLAY_CARD",
        LegalAction::PlayCardSideways { .. } => "PLAY_CARD_SIDEWAYS",
        LegalAction::Move { .. } => "MOVE",
        LegalAction::Explore { .. } => "EXPLORE",
        LegalAction::ResolveChoice { .. } => "RESOLVE_CHOICE",
        LegalAction::ResolveDiscardForBonus { .. } => "RESOLVE_DISCARD_FOR_BONUS",
        LegalAction::ResolveDecompose { .. } => "RESOLVE_DECOMPOSE",
        LegalAction::ChallengeRampaging { .. } => "CHALLENGE_RAMPAGING",
        LegalAction::AddRampagingHex { .. } => crate::vocab::ACTION_ADD_RAMPAGING_HEX,
        LegalAction::ConfirmRampagingChallenge => crate::vocab::ACTION_CONFIRM_RAMPAGING_CHALLENGE,
        LegalAction::DeclareBlock { .. } => "DECLARE_BLOCK",
        LegalAction::ResolveAttack => "RESOLVE_ATTACK",
        LegalAction::SpendMoveOnCumbersome { .. } => "SPEND_MOVE_ON_CUMBERSOME",
        LegalAction::ResolveTacticDecision { .. } => "RESOLVE_TACTIC_DECISION",
        LegalAction::ActivateTactic => "ACTIVATE_TACTIC",
        LegalAction::InitiateManaSearch => "REROLL_SOURCE_DICE",
        LegalAction::BeginInteraction => "BEGIN_INTERACTION",
        LegalAction::BeginPeacefulMomentHealing => "BEGIN_PEACEFUL_MOMENT_HEALING",
        LegalAction::EnterSite => "ENTER_SITE",
        LegalAction::EnterMazePath { .. } => ACTION_ENTER_MAZE_PATH,
        LegalAction::AbandonMazeEntry => ACTION_ABANDON_MAZE_ENTRY,
        LegalAction::InteractSite { .. }
        | LegalAction::HealUnitAtSite { .. } => "INTERACT",
        LegalAction::SpendHealingOnHero => crate::vocab::ACTION_SPEND_HEALING_ON_HERO,
        LegalAction::SpendHealingOnUnit { .. } => crate::vocab::ACTION_SPEND_HEALING_ON_UNIT,
        LegalAction::PlunderSite => "PLUNDER_VILLAGE",
        LegalAction::EndMovement => crate::vocab::ACTION_END_MOVEMENT,
        LegalAction::ResolvePursuitMove { .. } => crate::vocab::ACTION_RESOLVE_PURSUIT_MOVE,
        LegalAction::UndergroundTravel { .. } => crate::vocab::ACTION_UNDERGROUND_TRAVEL,
        LegalAction::SelectSecretSiteHex { .. } => crate::vocab::ACTION_SELECT_SECRET_SITE_HEX,
        LegalAction::ResolveControlOverOffers { .. } => {
            crate::vocab::ACTION_RESOLVE_CONTROL_OVER_OFFERS
        }
        LegalAction::ResolveHigherLevelDraft { .. } => {
            crate::vocab::ACTION_RESOLVE_HIGHER_LEVEL_DRAFT
        }
        LegalAction::ResolveActionUpgrades { .. } => {
            crate::vocab::ACTION_RESOLVE_ACTION_UPGRADES
        }
        LegalAction::ResolveInitialAaDraft { .. } => {
            crate::vocab::ACTION_RESOLVE_INITIAL_AA_DRAFT
        }
        LegalAction::ResolveDraftedAaInsert { .. } => {
            crate::vocab::ACTION_RESOLVE_DRAFTED_AA_INSERT
        }
        LegalAction::ResolveVolkareAttack { .. } => ACTION_RESOLVE_VOLKARE_ATTACK,
        LegalAction::ResolveGhostlyAttack { .. } => ACTION_RESOLVE_GHOSTLY_ATTACK,
        LegalAction::DeclinePlunder => "DECLINE_PLUNDER",
        LegalAction::ResolveGladeWound { .. } => "RESOLVE_GLADE_WOUND",
        LegalAction::ResolvePityWound { .. } => crate::vocab::ACTION_RESOLVE_PITY_WOUND,
        LegalAction::PickAuctionHero { .. } => crate::vocab::ACTION_PICK_AUCTION_HERO,
        LegalAction::BidHeroAuction { .. } => crate::vocab::ACTION_BID_HERO_AUCTION,
        LegalAction::PassHeroAuction => crate::vocab::ACTION_PASS_HERO_AUCTION,
        LegalAction::SelectInteractiveCombatColor { .. } => {
            crate::vocab::ACTION_SELECT_INTERACTIVE_COMBAT_COLOR
        }
        LegalAction::RecruitUnit { .. } => "RECRUIT_UNIT",
        LegalAction::ActivateUnit { .. } => "ACTIVATE_UNIT",
        LegalAction::AssignDamageToHero { .. } | LegalAction::AssignDamageToUnit { .. } => "ASSIGN_DAMAGE",
        LegalAction::ChooseLevelUpSkill { .. } => "CHOOSE_LEVEL_UP_SKILL",
        LegalAction::ChooseLevelUpAdvancedAction { .. } => "CHOOSE_LEVEL_UP_AA",
        LegalAction::SubsetSelect { .. } => "DECLARE_ATTACK_TARGETS",
        LegalAction::SubsetConfirm => "DECLARE_ATTACK_TARGETS",
        LegalAction::ResolveCardEndTurnEffect { .. } => "RESOLVE_CARD_END_TURN_EFFECT",
        LegalAction::ResolveBannerProtection { .. } => "RESOLVE_BANNER_PROTECTION",
        LegalAction::EndTurn => "END_TURN",
        LegalAction::DeclareRest => "DECLARE_REST",
        LegalAction::CompleteRest { .. } => "COMPLETE_REST",
        LegalAction::UseSkill { .. } => "USE_SKILL",
        LegalAction::RotateMasterOfChaosFree => ACTION_ROTATE_MASTER_OF_CHAOS_FREE,
        LegalAction::ReturnInteractiveSkill { .. } => "RETURN_INTERACTIVE_SKILL",
        LegalAction::FlipSkillBack { .. } => ACTION_FLIP_SKILL_BACK,
        LegalAction::ResolveSourceOpeningReroll { .. } => "RESOLVE_SOURCE_OPENING_REROLL",
        LegalAction::ResolveTraining { .. } => "RESOLVE_TRAINING",
        LegalAction::ResolveMaximalEffect { .. } => "RESOLVE_MAXIMAL_EFFECT",
        LegalAction::ResolveMeditation { .. } => "RESOLVE_MEDITATION",
        LegalAction::MeditationDoneSelecting => "RESOLVE_MEDITATION",
        LegalAction::EndCombatPhase => "END_COMBAT_PHASE",
        LegalAction::AnnounceEndOfRound => "ANNOUNCE_END_OF_ROUND",
        LegalAction::ProposeCooperativeAssault { .. } => "PROPOSE_COOPERATIVE_ASSAULT",
        LegalAction::RespondToCooperativeProposal { .. } => "RESPOND_TO_COOPERATIVE_PROPOSAL",
        LegalAction::CancelCooperativeProposal => "CANCEL_COOPERATIVE_PROPOSAL",
        LegalAction::ProposeVolkareCoop { .. } => ACTION_PROPOSE_VOLKARE_COOP,
        LegalAction::RespondToVolkareCoop { .. } => ACTION_RESPOND_TO_VOLKARE_COOP,
        LegalAction::CancelVolkareCoop => ACTION_CANCEL_VOLKARE_COOP,
        LegalAction::DeclineVolkareCoopDefense => ACTION_DECLINE_VOLKARE_COOP_DEFENSE,
        LegalAction::BuySpell { .. } => "BUY_SPELL",
        LegalAction::LearnAdvancedAction { .. } => "LEARN_ADVANCED_ACTION",
        LegalAction::BuyArtifact => "BUY_ARTIFACT",
        LegalAction::BuyCityAdvancedAction { .. } => "BUY_CITY_ADVANCED_ACTION",
        // WHY: Reuse existing ACTION_TYPE_VOCAB entry to keep FEATURE_VOCABULARY_VERSION = 30
        // (same pattern as RemoveTactic above). Destination and cost are encoded in scalars.
        LegalAction::BuyLearningAdvancedAction { .. } => "BUY_CITY_ADVANCED_ACTION",
        LegalAction::BuyCityAdvancedActionFromDeck => "BUY_CITY_ADVANCED_ACTION_FROM_DECK",
        LegalAction::AddEliteToOffer => "ADD_ELITE_TO_OFFER",
        LegalAction::AddRegularUnitToOffer => ACTION_ADD_REGULAR_UNIT_TO_OFFER,
        LegalAction::PursueStragglers { .. } => ACTION_PURSUE_STRAGGLERS,
        LegalAction::SelectArtifact { .. } => "SELECT_ARTIFACT",
        LegalAction::BurnMonastery => "BURN_MONASTERY",
        LegalAction::ActivateMagicalGlade { .. } => ACTION_ACTIVATE_MAGICAL_GLADE,
        LegalAction::PerformIncantation => ACTION_PERFORM_INCANTATION,
        LegalAction::AltarTribute { .. } => "ALTAR_TRIBUTE",
        LegalAction::SealGraveyard { .. } => ACTION_SEAL_GRAVEYARD,
        LegalAction::SkipFreeExplore => ACTION_SKIP_FREE_EXPLORE,
        LegalAction::SelectReward { .. } => "SELECT_REWARD",
        LegalAction::ResolveBookOfWisdom { .. } => "RESOLVE_BOOK_OF_WISDOM",
        LegalAction::ResolveTomeOfAllSpells { .. } => "RESOLVE_TOME_OF_ALL_SPELLS",
        LegalAction::ResolveCircletOfProficiency { .. } => "RESOLVE_CIRCLET_OF_PROFICIENCY",
        LegalAction::AssignBanner { .. } => "ASSIGN_BANNER",
        LegalAction::UseBannerCourage { .. } => "USE_BANNER_COURAGE",
        LegalAction::UseBannerFear { .. } => "USE_BANNER_FEAR",
        LegalAction::ConvertMoveToAttack { .. } => "CONVERT_MOVE_TO_ATTACK",
        LegalAction::ConvertInfluenceToBlock { .. } => "CONVERT_INFLUENCE_TO_BLOCK",
        LegalAction::ApplyBlockBoost { .. } => "APPLY_BLOCK_BOOST",
        LegalAction::PayHeroesAssaultInfluence => "PAY_HEROES_ASSAULT_INFLUENCE",
        LegalAction::PayThugsDamageInfluence { .. } => "PAY_THUGS_DAMAGE_INFLUENCE",
        LegalAction::ResolveUnitMaintenance { .. } => "RESOLVE_UNIT_MAINTENANCE",
        LegalAction::ResolveHexCostReduction { .. } => "RESOLVE_HEX_COST_REDUCTION",
        LegalAction::ResolveTerrainCostReduction { .. } => "RESOLVE_TERRAIN_COST_REDUCTION",
        LegalAction::ResolveCrystalRollColor { .. } => "RESOLVE_CRYSTAL_ROLL_COLOR",
        LegalAction::ForfeitUnitReward => "FORFEIT_UNIT_REWARD",
        LegalAction::DisbandUnitForReward { .. } => "DISBAND_UNIT_FOR_REWARD",
        LegalAction::ForfeitTurn => "FORFEIT_TURN",
        LegalAction::UseFactionToken { .. } => "USE_FACTION_TOKEN",
        LegalAction::DiscardFactionTokenForBonus { .. } => "DISCARD_FACTION_TOKEN_FOR_BONUS",
        LegalAction::InitiatePvp { .. } => crate::vocab::ACTION_INITIATE_PVP,
        LegalAction::ChoosePvpAttendance { .. } => crate::vocab::ACTION_CHOOSE_PVP_ATTENDANCE,
        LegalAction::AssignPvpDamageToHero | LegalAction::AssignPvpDamageToUnit { .. } => {
            "ASSIGN_DAMAGE"
        }
        LegalAction::StealPvpArtifact { .. } => crate::vocab::ACTION_STEAL_PVP_ARTIFACT,
        LegalAction::ForcePvpRetreat { .. } => crate::vocab::ACTION_FORCE_PVP_RETREAT,
        LegalAction::RemoveMagicalSeal { .. } => crate::vocab::ACTION_REMOVE_MAGICAL_SEAL,
        LegalAction::Undo => "UNDO",
    };
    ACTION_TYPE_VOCAB.encode(type_str)
}

// =============================================================================
// Entity ID & scalar extraction
// =============================================================================

fn populate_action_features(
    action: &LegalAction,
    state: &GameState,
    player_idx: usize,
    entities: &mut ActionEntityIds,
    scalars: &mut [f32],
) {
    let player = &state.players[player_idx];

    match action {
        LegalAction::PlayCardBasic { card_id, .. } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_IS_BASIC] = 1.0;
            scalars[SLOT_HAS_CARD] = 1.0;
            if let Some(card_def) = get_card(card_id.as_str()) {
                let h = extract_headline_values(&card_def.basic_effect);
                apply_headline_scalars(scalars, &h);
            }
        }
        LegalAction::PlayCardPowered {
            card_id,
            mana_color,
            ..
        } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_IS_POWERED] = 1.0;
            scalars[SLOT_HAS_CARD] = 1.0;
            if let Some(color) = mana_color {
                scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
                set_mana_color_one_hot(scalars, ManaColor::from(*color));
            }
            if let Some(card_def) = get_card(card_id.as_str()) {
                let h = extract_headline_values(&card_def.powered_effect);
                apply_headline_scalars(scalars, &h);
            }
        }
        LegalAction::PlayCardSideways {
            card_id,
            sideways_as,
            ..
        } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_IS_SIDEWAYS] = 1.0;
            scalars[SLOT_HAS_CARD] = 1.0;
            let sw_val = get_card(card_id.as_str())
                .map(|c| c.sideways_value)
                .unwrap_or(1);
            match sideways_as {
                SidewaysAs::Move => {
                    scalars[SLOT_MOVE_VALUE] = scale(sw_val as f32, 10.0);
                    scalars[SLOT_AMOUNT] = scale(sw_val as f32, 10.0);
                }
                SidewaysAs::Influence => {
                    scalars[SLOT_AMOUNT] = scale(sw_val as f32, 10.0);
                }
                SidewaysAs::Attack => {
                    scalars[SLOT_ATTACK_VALUE] = scale(sw_val as f32, 10.0);
                    scalars[SLOT_AMOUNT] = scale(sw_val as f32, 10.0);
                }
                SidewaysAs::Block => {
                    scalars[SLOT_AMOUNT] = scale(sw_val as f32, 10.0);
                }
            }
        }
        LegalAction::SelectTactic { tactic_id } | LegalAction::RemoveTactic { tactic_id } => {
            entities.card_id = CARD_VOCAB.encode(tactic_id.as_str());
        }
        LegalAction::Move { target, cost } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((target.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((target.r - pos.r) as f32, 10.0);
            scalars[SLOT_COST] = scale(*cost as f32, 10.0);
            if let Some(hex) = state.map.hexes.get(&target.key()) {
                scalars[SLOT_MOVE_TERRAIN_DIFFICULTY] = terrain_difficulty(hex.terrain);
                scalars[SLOT_MOVE_HAS_SITE] = if hex.site.is_some() { 1.0 } else { 0.0 };
                scalars[SLOT_MOVE_HAS_ENEMIES] = if !hex.enemies.is_empty() { 1.0 } else { 0.0 };
            }
            let provoked =
                mk_engine::movement::find_provoked_rampaging_enemies(state, player_idx, pos, *target);
            scalars[SLOT_MOVE_PROVOKES_RAMPAGING] = if provoked.is_empty() { 0.0 } else { 1.0 };
        }
        LegalAction::Explore { target_center } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((target_center.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((target_center.r - pos.r) as f32, 10.0);
            let cost = if matches!(player.pending.active, Some(ActivePending::FreeExplore { .. })) {
                0.0
            } else {
                get_effective_explore_cost_for_state(state, player_idx) as f32
            };
            scalars[SLOT_COST] = scale(cost, 10.0);
        }
        LegalAction::ResolveChoice { choice_index } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*choice_index as f32, 5.0);
            enrich_resolve_choice(state, player_idx, *choice_index, entities, scalars);
        }
        LegalAction::ResolveDiscardForBonus {
            choice_index,
            discard_count,
        } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*choice_index as f32, 5.0);
            scalars[SLOT_AMOUNT] = scale(*discard_count as f32, 10.0);
        }
        LegalAction::DeclareBlock {
            enemy_instance_id,
            attack_index,
        } => {
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*attack_index as f32, 5.0);
            if let Some(ref combat) = state.combat {
                if let Some(e) = combat
                    .enemies
                    .iter()
                    .find(|e| e.instance_id == *enemy_instance_id)
                {
                    if let Some(atk) = populate_combat_enemy_attack_features(
                        state,
                        combat,
                        player,
                        e,
                        *attack_index,
                        entities,
                        scalars,
                    ) {
                        let block_res = evaluate_block(
                            &ElementalValues::default(),
                            atk.damage,
                            atk.element,
                            atk.is_swift,
                        );
                        scalars[SLOT_REQUIRED_BLOCK] = scale(block_res.required as f32, 20.0);
                    }
                }
            }
        }
        LegalAction::ResolveAttack => {
            if let Some(ref combat) = state.combat {
                if let Some(attack_type) = combat.declared_attack_type {
                    set_combat_type_one_hot(scalars, attack_type);
                }
            }
        }
        LegalAction::EndTurn | LegalAction::EndCombatPhase => {
            scalars[SLOT_IS_END] = 1.0;
        }
        LegalAction::RecruitUnit {
            unit_id,
            influence_cost,
            use_bonds_of_loyalty,
            mana_color,
            ..
        } => {
            entities.unit_id = UNIT_VOCAB.encode(unit_id.as_str());
            scalars[SLOT_COST] = scale(*influence_cost as f32, 10.0);
            scalars[SLOT_HAS_UNIT] = 1.0;
            scalars[SLOT_AMOUNT] = if *use_bonds_of_loyalty { 1.0 } else { 0.0 };
            if let Some(color) = mana_color {
                scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
                set_mana_color_one_hot(scalars, ManaColor::from(*color));
            }
        }
        LegalAction::ActivateUnit {
            unit_instance_id,
            ability_index,
        } => {
            scalars[SLOT_HAS_UNIT] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*ability_index as f32, 5.0);
            if let Some(u) = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                if let Some(slot) = mk_data::units::get_unit(u.unit_id.as_str())
                    .and_then(|def| def.abilities.get(*ability_index))
                {
                    let effective =
                        slot.effective_ability(u.mana_token.as_ref().map(|t| t.color));
                    apply_headline_scalars(scalars, &unit_ability_headline_values(&effective));
                    if let Some(color) = slot.mana_cost {
                        scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
                        set_mana_color_one_hot(scalars, ManaColor::from(color));
                    }
                    match slot.ability {
                        UnitAbility::GainMana { color } | UnitAbility::GainCrystal { color } => {
                            set_mana_color_one_hot(scalars, ManaColor::from(color));
                            scalars[SLOT_AMOUNT] = scale(1.0, 10.0);
                        }
                        UnitAbility::GainManaAndCrystal { color } => {
                            set_mana_color_one_hot(scalars, ManaColor::from(color));
                            scalars[SLOT_AMOUNT] = scale(2.0, 10.0);
                        }
                        UnitAbility::GainManaChoose { count } => {
                            scalars[SLOT_AMOUNT] = scale(count as f32, 10.0);
                        }
                        _ => {}
                    }
                }
            }
        }
        LegalAction::ResolvePursuitMove { target } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((target.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((target.r - pos.r) as f32, 10.0);
        }
        LegalAction::UndergroundTravel { target, cost } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((target.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((target.r - pos.r) as f32, 10.0);
            scalars[SLOT_COST] = scale(*cost as f32, 10.0);
        }
        LegalAction::SelectSecretSiteHex { coord } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((coord.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((coord.r - pos.r) as f32, 10.0);
        }
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa,
            remove_middle_spell,
        } => {
            scalars[SLOT_IS_END] = if !remove_middle_aa && !remove_middle_spell {
                1.0
            } else {
                0.0
            };
            scalars[SLOT_AMOUNT] =
                ((*remove_middle_aa as u8 + *remove_middle_spell as u8) as f32) / 2.0;
            scalars[SLOT_CHOICE_INDEX] =
                ((*remove_middle_aa as usize) + (*remove_middle_spell as usize) * 2) as f32 / 5.0;
        }
        LegalAction::ChallengeRampaging { hex } | LegalAction::AddRampagingHex { hex } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((hex.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((hex.r - pos.r) as f32, 10.0);
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
        }
        LegalAction::AssignDamageToHero {
            enemy_index,
            attack_index,
        } => {
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*attack_index as f32, 5.0);
            if let Some(ref combat) = state.combat {
                if let Some(e) = combat.enemies.get(*enemy_index) {
                    if let Some(atk) = populate_combat_enemy_attack_features(
                        state,
                        combat,
                        player,
                        e,
                        *attack_index,
                        entities,
                        scalars,
                    ) {
                        scalars[SLOT_AMOUNT] = scale(atk.remaining_damage() as f32, 10.0);
                    }
                }
            }
        }
        LegalAction::AssignDamageToUnit {
            enemy_index,
            attack_index,
            unit_instance_id,
        } => {
            if let Some(u) = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
            }
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            scalars[SLOT_HAS_UNIT] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*attack_index as f32, 5.0);
            if let Some(ref combat) = state.combat {
                if let Some(e) = combat.enemies.get(*enemy_index) {
                    if let Some(atk) = populate_combat_enemy_attack_features(
                        state,
                        combat,
                        player,
                        e,
                        *attack_index,
                        entities,
                        scalars,
                    ) {
                        scalars[SLOT_AMOUNT] = scale(atk.remaining_damage() as f32, 10.0);
                    }
                }
            }
        }
        LegalAction::InteractSite { healing } => {
            scalars[SLOT_AMOUNT] = scale(*healing as f32, 10.0);
        }
        LegalAction::SpendHealingOnHero => {
            scalars[SLOT_AMOUNT] = scale(1.0, 10.0);
        }
        LegalAction::HealUnitAtSite { unit_instance_id }
        | LegalAction::SpendHealingOnUnit { unit_instance_id } => {
            scalars[SLOT_HAS_UNIT] = 1.0;
            if let Some(u) = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                scalars[SLOT_AMOUNT] = scale(u.level as f32, 10.0);
            }
        }
        LegalAction::SpendMoveOnCumbersome {
            enemy_instance_id, ..
        } => {
            if let Some(ref combat) = state.combat {
                if let Some(e) = combat
                    .enemies
                    .iter()
                    .find(|e| e.instance_id == *enemy_instance_id)
                {
                    entities.enemy_id = ENEMY_VOCAB.encode(e.enemy_id.as_str());
                }
            }
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
        }
        LegalAction::UseSkill { skill_id }
        | LegalAction::ReturnInteractiveSkill { skill_id }
        | LegalAction::FlipSkillBack { skill_id } => {
            entities.skill_id = SKILL_VOCAB.encode(skill_id.as_str());
        }
        LegalAction::RotateMasterOfChaosFree => {
            entities.skill_id = SKILL_VOCAB.encode(mk_data::skills::SKILL_KRANG_MASTER_OF_CHAOS);
        }
        LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id } => {
            entities.card_id = CARD_VOCAB.encode(advanced_action_id.as_str());
        }
        LegalAction::ResolveHigherLevelDraft { action } => {
            use mk_types::legal_action::HigherLevelDraftAction;
            let draft = match player.pending.active {
                Some(ActivePending::HigherLevelDraft(ref d)) => Some(d),
                _ => None,
            };
            match action {
                HigherLevelDraftAction::ClaimFreeAdvancedAction { index } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 12.0);
                    scalars[SLOT_COST] = 0.0;
                    if let Some(cid) = draft.and_then(|d| d.drawn_aas.get(*index)) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                        scalars[SLOT_HAS_CARD] = 1.0;
                    }
                }
                HigherLevelDraftAction::BuyAdvancedAction { index } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 12.0);
                    scalars[SLOT_COST] =
                        scale(mk_engine::higher_level_draft::AA_INFLUENCE_COST as f32, 12.0);
                    if let Some(cid) = draft.and_then(|d| d.drawn_aas.get(*index)) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                        scalars[SLOT_HAS_CARD] = 1.0;
                    }
                }
                HigherLevelDraftAction::BuyUnit { index, mana_color } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 12.0);
                    if let Some(uid) = draft.and_then(|d| d.drawn_units.get(*index)) {
                        entities.unit_id = UNIT_VOCAB.encode(uid.as_str());
                        scalars[SLOT_HAS_UNIT] = 1.0;
                        if let Some(def) = mk_data::units::get_unit(uid.as_str()) {
                            scalars[SLOT_COST] = scale(def.influence_cost as f32, 12.0);
                        }
                    }
                    if let Some(color) = mana_color {
                        scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
                        set_mana_color_one_hot(scalars, ManaColor::from(*color));
                    }
                }
                HigherLevelDraftAction::BuySpell { index, use_crystal } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 12.0);
                    let cost = if *use_crystal {
                        mk_engine::higher_level_draft::SPELL_CRYSTAL_INFLUENCE_COST
                    } else {
                        mk_engine::higher_level_draft::SPELL_INFLUENCE_COST
                    };
                    scalars[SLOT_COST] = scale(cost as f32, 12.0);
                    if let Some(cid) = draft.and_then(|d| d.drawn_spells.get(*index)) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                        scalars[SLOT_HAS_CARD] = 1.0;
                        if *use_crystal {
                            if let Some(color) = mk_data::cards::get_spell_color(cid.as_str()) {
                                set_mana_color_one_hot(scalars, color.into());
                            }
                        }
                    }
                }
                HigherLevelDraftAction::BuyArtifact { index } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 12.0);
                    scalars[SLOT_COST] =
                        scale(mk_engine::higher_level_draft::ARTIFACT_INFLUENCE_COST as f32, 12.0);
                    if let Some(cid) = draft.and_then(|d| d.drawn_artifacts.get(*index)) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                        scalars[SLOT_HAS_CARD] = 1.0;
                    }
                }
                HigherLevelDraftAction::BuyCrystal { color } => {
                    scalars[SLOT_COST] =
                        scale(mk_engine::higher_level_draft::CRYSTAL_INFLUENCE_COST as f32, 12.0);
                    set_mana_color_one_hot(scalars, (*color).into());
                }
                HigherLevelDraftAction::Finish => {
                    scalars[SLOT_IS_END] = 1.0;
                }
            }
        }
        LegalAction::ResolveActionUpgrades { action } => {
            use mk_types::legal_action::ActionUpgradesAction;
            match action {
                ActionUpgradesAction::PickAdvancedAction { aa_index } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*aa_index as f32, 5.0);
                    if let Some(cid) = state
                        .pending_action_upgrades
                        .as_ref()
                        .and_then(|au| au.displayed_aas.get(*aa_index))
                    {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                        scalars[SLOT_HAS_CARD] = 1.0;
                    }
                }
                ActionUpgradesAction::ThrowAwayCard { card_index } => {
                    scalars[SLOT_CHOICE_INDEX] = scale(*card_index as f32, 20.0);
                    if let Some(ActivePending::ActionUpgrades(ref pending)) = player.pending.active
                    {
                        if let Some(cid) = pending.throwable_cards.get(*card_index) {
                            entities.card_id = CARD_VOCAB.encode(cid.as_str());
                            scalars[SLOT_HAS_CARD] = 1.0;
                        }
                    }
                }
                ActionUpgradesAction::Skip => {
                    scalars[SLOT_IS_END] = 1.0;
                }
            }
        }
        LegalAction::ResolveInitialAaDraft { selection_index } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
            if let Some(cid) = state
                .initial_aa_draft
                .as_ref()
                .and_then(|d| d.hands.get(player_idx))
                .and_then(|h| h.get(*selection_index))
            {
                entities.card_id = CARD_VOCAB.encode(cid.as_str());
                scalars[SLOT_HAS_CARD] = 1.0;
            }
        }
        LegalAction::ResolveDraftedAaInsert { selection_index } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
            if let Some(cid) = player.drafted_aa_cards.get(*selection_index) {
                entities.card_id = CARD_VOCAB.encode(cid.as_str());
                scalars[SLOT_HAS_CARD] = 1.0;
            }
        }
        LegalAction::ChooseLevelUpSkill {
            skill_index,
            from_common_pool,
        } => {
            if let Some(ActivePending::LevelUpReward(ref reward)) = player.pending.active {
                let sid = if *from_common_pool {
                    state.offers.common_skills.get(*skill_index)
                } else {
                    reward.drawn_skills.get(*skill_index)
                };
                if let Some(sid) = sid {
                    entities.skill_id = SKILL_VOCAB.encode(sid.as_str());
                }
            }
        }
        LegalAction::CompleteRest {
            discard_hand_index: Some(idx),
        } => {
            if let Some(cid) = player.hand.get(*idx) {
                entities.card_id = CARD_VOCAB.encode(cid.as_str());
            }
        }
        LegalAction::ResolveDecompose { hand_index }
        | LegalAction::ResolveMaximalEffect { hand_index } => {
            if let Some(cid) = player.hand.get(*hand_index) {
                entities.card_id = CARD_VOCAB.encode(cid.as_str());
            }
            scalars[SLOT_HAS_CARD] = 1.0;
        }
        LegalAction::ResolveMeditation {
            selection_index,
            place_on_top,
        } => {
            if place_on_top.is_some() {
                if let Some(ActivePending::Meditation(ref med)) = player.pending.active {
                    if let Some(cid) = med.selected_card_ids.get(*selection_index) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                    }
                }
            } else if let Some(cid) = player.discard.get(*selection_index) {
                entities.card_id = CARD_VOCAB.encode(cid.as_str());
            }
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
        }
        LegalAction::ResolveBannerProtection { remove_all } => {
            scalars[SLOT_AMOUNT] = if *remove_all { 1.0 } else { 0.0 };
        }
        LegalAction::ResolveCardEndTurnEffect { decision } => match decision {
            mk_types::legal_action::CardEndTurnDecision::Accept => scalars[SLOT_AMOUNT] = 1.0,
            mk_types::legal_action::CardEndTurnDecision::Skip => scalars[SLOT_AMOUNT] = 0.0,
            mk_types::legal_action::CardEndTurnDecision::SelectDiscard { discard_index } => {
                scalars[SLOT_AMOUNT] = 0.5;
                if let Some(index) = discard_index {
                    if let Some(cid) = player.hand.get(*index) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                    }
                    scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 20.0);
                }
            }
        },
        LegalAction::ResolveSourceOpeningReroll { reroll } => {
            scalars[SLOT_AMOUNT] = if *reroll { 1.0 } else { 0.0 };
        }
        LegalAction::ChoosePvpAttendance { attendance } => {
            scalars[SLOT_AMOUNT] = match attendance {
                mk_types::enums::PvpDefenderAttendance::Full => 1.0,
                mk_types::enums::PvpDefenderAttendance::Partial => 0.0,
            };
        }
        LegalAction::ResolveTacticDecision { data } => match data {
            mk_types::legal_action::TacticDecisionData::ManaSteal { die_index } => {
                if let Some(die) = state.source.dice.get(*die_index) {
                    set_mana_color_one_hot(scalars, die.color);
                }
                scalars[SLOT_CHOICE_INDEX] = scale(*die_index as f32, 5.0);
            }
            mk_types::legal_action::TacticDecisionData::Preparation { deck_card_index } => {
                if let Some(ActivePending::TacticDecision(
                    mk_types::pending::PendingTacticDecision::Preparation { deck_snapshot },
                )) = &player.pending.active
                {
                    if let Some(cid) = deck_snapshot.get(*deck_card_index) {
                        entities.card_id = CARD_VOCAB.encode(cid.as_str());
                    }
                }
                scalars[SLOT_CHOICE_INDEX] = scale(*deck_card_index as f32, 5.0);
            }
            mk_types::legal_action::TacticDecisionData::LongNightActivate => {
                scalars[SLOT_AMOUNT] = 1.0;
            }
            mk_types::legal_action::TacticDecisionData::LongNightSkip => {
                scalars[SLOT_AMOUNT] = 0.0;
            }
            mk_types::legal_action::TacticDecisionData::SparingPowerStash
            | mk_types::legal_action::TacticDecisionData::SparingPowerTake => {}
        },
        LegalAction::SubsetSelect { index } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*index as f32, 5.0);
            if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
                match &ss.kind {
                    SubsetSelectionKind::AttackTargets {
                        attack_type,
                        eligible_instance_ids,
                    } => {
                        scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
                        set_combat_type_one_hot(scalars, *attack_type);
                        if let (Some(iid), Some(ref combat)) =
                            (eligible_instance_ids.get(*index), &state.combat)
                        {
                            populate_subset_attack_target_enemy(
                                state, combat, player, iid, entities, scalars,
                            );
                        }
                    }
                    SubsetSelectionKind::Rethink | SubsetSelectionKind::MidnightMeditation => {
                        scalars[SLOT_HAS_CARD] = 1.0;
                        if let Some(cid) = player.hand.get(*index) {
                            entities.card_id = CARD_VOCAB.encode(cid.as_str());
                        }
                    }
                    SubsetSelectionKind::RestWoundDiscard {
                        wound_hand_indices: hand_indices,
                    }
                    | SubsetSelectionKind::DiscardCardsForAttack {
                        eligible_hand_indices: hand_indices,
                        ..
                    } => {
                        scalars[SLOT_HAS_CARD] = 1.0;
                        if let Some(&hand_idx) = hand_indices.get(*index) {
                            if let Some(cid) = player.hand.get(hand_idx) {
                                entities.card_id = CARD_VOCAB.encode(cid.as_str());
                            }
                        }
                    }
                    SubsetSelectionKind::ManaSearch {
                        rerollable_die_indices,
                    } => {
                        if let Some(&die_idx) = rerollable_die_indices.get(*index) {
                            if let Some(die) = state.source.dice.get(die_idx) {
                                set_mana_color_one_hot(scalars, die.color);
                            }
                        }
                    }
                }
            } else if let Some(ref combat) = state.combat {
                let attack_type = match combat.phase {
                    CombatPhase::RangedSiege => CombatType::Siege,
                    CombatPhase::Attack => CombatType::Melee,
                    _ => CombatType::Melee,
                };
                scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
                set_combat_type_one_hot(scalars, attack_type);
                let eligible = mk_engine::legal_actions::combat::eligible_attack_targets(
                    combat,
                    attack_type,
                    &state.active_modifiers,
                    Some(player.id.as_str()),
                );
                if let Some(iid) = eligible.get(*index) {
                    populate_subset_attack_target_enemy(
                        state, combat, player, iid, entities, scalars,
                    );
                }
            }
        }
        LegalAction::SubsetConfirm => {
            scalars[SLOT_IS_END] = 1.0;
            if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
                scalars[SLOT_AMOUNT] = scale(ss.selected.len() as f32, 5.0);
                if let SubsetSelectionKind::AttackTargets {
                    ref eligible_instance_ids,
                    ..
                } = ss.kind
                {
                    if let Some(ref combat) = state.combat {
                        for &sel_idx in &ss.selected {
                            if let Some(iid) = eligible_instance_ids.get(sel_idx) {
                                if let Some(e) =
                                    combat.enemies.iter().find(|e| e.instance_id == *iid)
                                {
                                    entities
                                        .target_enemy_ids
                                        .push(ENEMY_VOCAB.encode(e.enemy_id.as_str()));
                                }
                            }
                        }
                    }
                }
            }
        }
        LegalAction::BuySpell {
            card_id,
            mana_color,
            ..
        } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_COST] = scale(SPELL_PURCHASE_COST as f32, 10.0);
            scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
            set_mana_color_one_hot(scalars, ManaColor::from(*mana_color));
        }
        LegalAction::LearnAdvancedAction { card_id, .. } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_COST] = scale(MONASTERY_AA_PURCHASE_COST as f32, 10.0);
        }
        LegalAction::BuyCityAdvancedAction { card_id, .. } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_COST] = scale(CITY_AA_PURCHASE_COST as f32, 10.0);
        }
        LegalAction::BuyLearningAdvancedAction {
            card_id,
            destination,
            ..
        } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            let (default_cost, dest_flag) = match destination {
                mk_types::modifier::LearningDestination::Discard => (CITY_AA_PURCHASE_COST, 0.0),
                mk_types::modifier::LearningDestination::Hand => (9, 1.0),
            };
            let cost = mk_engine::modifiers::find_learning_discount_modifier(
                state,
                player_idx,
                *destination,
                None,
            )
            .map_or(default_cost, |(_, c)| c);
            scalars[SLOT_COST] = scale(cost as f32, 10.0);
            // Separate Discard (is_basic=1, choice=0.2) and Hand (is_powered=1, choice=0.4)
            // from Green City BuyCityAdvancedAction (all 0).
            scalars[SLOT_IS_BASIC] = 1.0 - dest_flag;
            scalars[SLOT_IS_POWERED] = dest_flag;
            scalars[SLOT_CHOICE_INDEX] = scale(1.0 + dest_flag, 5.0);
        }
        LegalAction::BuyArtifact => {
            scalars[SLOT_COST] = scale(CITY_ARTIFACT_PURCHASE_COST as f32, 10.0);
        }
        LegalAction::BuyCityAdvancedActionFromDeck => {
            scalars[SLOT_COST] = scale(CITY_AA_PURCHASE_COST as f32, 10.0);
        }
        LegalAction::AddEliteToOffer => {
            scalars[SLOT_COST] = scale(CITY_ELITE_UNIT_COST as f32, 10.0);
        }
        LegalAction::AddRegularUnitToOffer => {
            scalars[SLOT_COST] = scale(VOLKARE_CAMP_REGULAR_UNIT_COST as f32, 10.0);
        }
        LegalAction::PursueStragglers { target } => {
            let (amount, idx) = match target {
                mk_types::enums::PursuitTarget::Green => (1.0, 0.0),
                mk_types::enums::PursuitTarget::Red => (1.0, 1.0),
                mk_types::enums::PursuitTarget::Both => (2.0, 2.0),
            };
            scalars[SLOT_AMOUNT] = scale(amount, 5.0);
            scalars[SLOT_CHOICE_INDEX] = scale(idx, 5.0);
        }
        LegalAction::SelectArtifact { card_id } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
        }
        LegalAction::SelectReward {
            card_id,
            reward_index,
            unit_id,
        } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*reward_index as f32, 5.0);
            if let Some(uid) = unit_id {
                entities.unit_id = UNIT_VOCAB.encode(uid.as_str());
                scalars[SLOT_HAS_UNIT] = 1.0;
            } else {
                entities.card_id = CARD_VOCAB.encode(card_id.as_str());
                scalars[SLOT_HAS_CARD] = 1.0;
            }
        }
        LegalAction::AssignBanner {
            card_id,
            unit_instance_id,
            ..
        } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_HAS_UNIT] = 1.0;
            if let Some((unit_idx, u)) = player
                .units
                .iter()
                .enumerate()
                .find(|(_, u)| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                scalars[SLOT_CHOICE_INDEX] = scale(unit_idx as f32, 5.0);
            }
        }
        LegalAction::ApplyBlockBoost { element } => {
            set_element_one_hot(scalars, *element);
            scalars[SLOT_AMOUNT] = scale(1.0, 10.0);
        }
        LegalAction::SelectInteractiveCombatColor { color } => {
            set_mana_color_one_hot(scalars, *color);
        }

        LegalAction::EnterMazePath { path } => {
            scalars[SLOT_COST] = scale(path.move_cost() as f32, 10.0);
            scalars[SLOT_CHOICE_INDEX] = scale(maze_path_ordinal(*path) as f32, 5.0);
        }
        LegalAction::ResolveTraining { selection_index } => {
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
            if let Some(ActivePending::Training(ref tr)) = player.pending.active {
                let cid = match tr.phase {
                    BookOfWisdomPhase::SelectCard => player.hand.get(*selection_index),
                    BookOfWisdomPhase::SelectFromOffer => {
                        tr.available_offer_cards.get(*selection_index)
                    }
                };
                if let Some(cid) = cid {
                    entities.card_id = CARD_VOCAB.encode(cid.as_str());
                }
            }
        }
        LegalAction::ResolveBookOfWisdom { selection_index } => {
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
            if let Some(ActivePending::BookOfWisdom(ref bow)) = player.pending.active {
                let cid = match bow.phase {
                    BookOfWisdomPhase::SelectCard => player.hand.get(*selection_index),
                    BookOfWisdomPhase::SelectFromOffer => {
                        bow.available_offer_cards.get(*selection_index)
                    }
                };
                if let Some(cid) = cid {
                    entities.card_id = CARD_VOCAB.encode(cid.as_str());
                }
            }
        }
        LegalAction::ResolveTomeOfAllSpells { selection_index } => {
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
            if let Some(ActivePending::TomeOfAllSpells(ref tome)) = player.pending.active {
                let cid = match tome.phase {
                    TomeOfAllSpellsPhase::SelectCard => player.hand.get(*selection_index),
                    TomeOfAllSpellsPhase::SelectSpell => tome.available_spells.get(*selection_index),
                };
                if let Some(cid) = cid {
                    entities.card_id = CARD_VOCAB.encode(cid.as_str());
                }
            }
        }
        LegalAction::ResolveCircletOfProficiency { selection_index } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*selection_index as f32, 5.0);
            if let Some(ActivePending::CircletOfProficiency(ref circlet)) = player.pending.active {
                if let Some(sid) = circlet.available_skills.get(*selection_index) {
                    entities.skill_id = SKILL_VOCAB.encode(sid.as_str());
                }
            }
        }
        LegalAction::ResolveCrystalRollColor { color } => {
            set_mana_color_one_hot(scalars, ManaColor::from(*color));
        }
        LegalAction::ResolveHexCostReduction { coordinate } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((coordinate.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((coordinate.r - pos.r) as f32, 10.0);
            if let Some(hex) = state.map.hexes.get(&coordinate.key()) {
                scalars[SLOT_MOVE_TERRAIN_DIFFICULTY] = terrain_difficulty(hex.terrain);
                scalars[SLOT_MOVE_HAS_SITE] = f32::from(hex.site.is_some());
                scalars[SLOT_MOVE_HAS_ENEMIES] = f32::from(!hex.enemies.is_empty());
            }
        }
        LegalAction::ResolveTerrainCostReduction { terrain } => {
            scalars[SLOT_CHOICE_INDEX] = scale(encode_terrain(*terrain) as f32, 10.0);
            scalars[SLOT_MOVE_TERRAIN_DIFFICULTY] = terrain_difficulty(*terrain);
            if let Some(cost) = get_terrain_cost(*terrain, state.time_of_day) {
                scalars[SLOT_COST] = scale(cost as f32, 10.0);
            }
        }
        LegalAction::ConvertMoveToAttack {
            move_points,
            attack_type,
        } => {
            scalars[SLOT_COST] = scale(*move_points as f32, 10.0);
            let cost_per_point = effective_move_to_attack_cost(
                &state.active_modifiers,
                &player.id,
                *attack_type,
                Some(*move_points),
            )
            .unwrap_or(1);
            let atk = *move_points / cost_per_point;
            scalars[SLOT_AMOUNT] = scale(atk as f32, 10.0);
            scalars[SLOT_ATTACK_VALUE] = scale(atk as f32, 10.0);
            match attack_type {
                CombatValueType::Attack => set_combat_type_one_hot(scalars, CombatType::Melee),
                CombatValueType::Ranged => set_combat_type_one_hot(scalars, CombatType::Ranged),
                CombatValueType::Siege => set_combat_type_one_hot(scalars, CombatType::Siege),
                CombatValueType::Block => {}
            }
        }
        LegalAction::ConvertInfluenceToBlock {
            influence_points,
            element,
        } => {
            scalars[SLOT_COST] = scale(*influence_points as f32, 10.0);
            let cost_per_point = effective_influence_to_block_cost(
                &state.active_modifiers,
                &player.id,
                *element,
                Some(*influence_points),
            )
            .unwrap_or(1);
            let blk = *influence_points / cost_per_point;
            scalars[SLOT_AMOUNT] = scale(blk as f32, 10.0);
            set_element_one_hot(scalars, element.unwrap_or(Element::Physical));
        }
        LegalAction::AltarTribute { mana_sources } => {
            scalars[SLOT_NUM_MANA] = scale(mana_sources.len() as f32, 5.0);
            for src in mana_sources {
                set_mana_color_one_hot(scalars, src.color);
            }
            if let Some(pos) = player.position {
                if let Some(hex) = state.map.hexes.get(&pos.key()) {
                    if let Some(ref rt) = hex.ruins_token {
                        if rt.is_revealed {
                            if let Some(RuinsTokenDef::Altar(altar)) =
                                get_ruins_token(rt.token_id.as_str())
                            {
                                scalars[SLOT_AMOUNT] = scale(altar.fame as f32, 10.0);
                            }
                        }
                    }
                }
            }
        }
        LegalAction::UseBannerCourage { unit_instance_id } => {
            scalars[SLOT_HAS_UNIT] = 1.0;
            if let Some((unit_idx, u)) = player
                .units
                .iter()
                .enumerate()
                .find(|(_, u)| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                scalars[SLOT_CHOICE_INDEX] = scale(unit_idx as f32, 5.0);
            }
        }
        LegalAction::UseBannerFear {
            unit_instance_id,
            enemy_instance_id,
            attack_index,
        } => {
            scalars[SLOT_HAS_UNIT] = 1.0;
            if let Some(u) = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
            }
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            if let Some(ref combat) = state.combat {
                scalars[SLOT_CHOICE_INDEX] = scale(*attack_index as f32, 5.0);
                if let Some(e) = combat
                    .enemies
                    .iter()
                    .find(|e| e.instance_id == *enemy_instance_id)
                {
                    populate_combat_enemy_attack_features(
                        state,
                        combat,
                        player,
                        e,
                        *attack_index,
                        entities,
                        scalars,
                    );
                }
            } else if let Some(pvp) = state.pvp_combat.as_deref() {
                if let Some(opp_idx) = mk_engine::pvp::pvp_opponent_idx(pvp, player_idx) {
                    if let Some(opp_unit_idx) = state.players.get(opp_idx).and_then(|opp| {
                        opp.units
                            .iter()
                            .position(|u| u.instance_id.as_str() == enemy_instance_id.as_str())
                    }) {
                        scalars[SLOT_CHOICE_INDEX] = scale(opp_unit_idx as f32, 5.0);
                    }
                }
            }
        }
        LegalAction::PayThugsDamageInfluence { unit_instance_id } => {
            scalars[SLOT_HAS_UNIT] = 1.0;
            scalars[SLOT_COST] = scale(THUGS_DAMAGE_INFLUENCE_COST as f32, 10.0);
            if let Some((unit_idx, u)) = player
                .units
                .iter()
                .enumerate()
                .find(|(_, u)| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                scalars[SLOT_CHOICE_INDEX] = scale(unit_idx as f32, 5.0);
            }
        }
        LegalAction::PayHeroesAssaultInfluence => {
            scalars[SLOT_COST] = scale(HEROES_ASSAULT_INFLUENCE_COST as f32, 10.0);
        }
        // WHY: Pack dual-parameter variants into existing 34-slot layout via SLOT_CHOICE_INDEX +
        // existing entity IDs to keep v5 compatible with existing model heads until Encoder v2 (#1673).
        LegalAction::ResolveUnitMaintenance {
            unit_instance_id,
            keep_unit,
            crystal_color,
            new_mana_token_color,
        } => {
            scalars[SLOT_HAS_UNIT] = 1.0;
            scalars[SLOT_AMOUNT] = f32::from(*keep_unit);
            if let Some(u) = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
            {
                entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
            }
            if let Some(color) = crystal_color {
                set_mana_color_one_hot(scalars, ManaColor::from(*color));
            }
            if let Some(color) = new_mana_token_color {
                scalars[SLOT_CHOICE_INDEX] = scale(basic_mana_color_ordinal(*color) as f32, 5.0);
            }
        }
        LegalAction::DisbandUnitForReward {
            unit_instance_id,
            reward_unit_id,
        } => {
            entities.unit_id = UNIT_VOCAB.encode(reward_unit_id.as_str());
            scalars[SLOT_HAS_UNIT] = 1.0;
            if let Some((disbanded_idx, u)) = player
                .units
                .iter()
                .enumerate()
                .find(|(_, u)| u.instance_id == *unit_instance_id)
            {
                scalars[SLOT_CHOICE_INDEX] = scale(disbanded_idx as f32, 5.0);
                scalars[SLOT_AMOUNT] = scale(u.level as f32, 5.0);
            }
        }
        LegalAction::UseFactionToken { token_id } => {
            if let Some(idx_val) = faction_token_choice_index(token_id.as_str()) {
                scalars[SLOT_CHOICE_INDEX] = idx_val;
            }
        }
        LegalAction::PickAuctionHero { hero } => {
            scalars[SLOT_CHOICE_INDEX] = scale(hero_ordinal(*hero) as f32, 10.0);
        }
        LegalAction::BidHeroAuction { fame } => {
            scalars[SLOT_AMOUNT] = scale(*fame as f32, 10.0);
            scalars[SLOT_COST] = scale(*fame as f32, 10.0);
        }
        LegalAction::RespondToCooperativeProposal { accept }
        | LegalAction::RespondToVolkareCoop { accept } => {
            scalars[SLOT_AMOUNT] = f32::from(*accept);
        }
        LegalAction::ProposeCooperativeAssault {
            hex_coord,
            invited_player_idxs,
            distribution,
        } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((hex_coord.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((hex_coord.r - pos.r) as f32, 10.0);
            let self_total: u32 = distribution
                .iter()
                .filter(|&&(idx, _)| idx == player_idx)
                .map(|&(_, count)| count)
                .sum();
            scalars[SLOT_AMOUNT] = scale(self_total as f32, 10.0);
            scalars[SLOT_COST] = scale(invited_player_idxs.len() as f32, 5.0);
            scalars[SLOT_CHOICE_INDEX] = coop_city_split_choice_index(
                player_idx,
                invited_player_idxs,
                distribution,
            );
        }
        LegalAction::ProposeVolkareCoop {
            invited_player_idxs,
            distribution,
        } => {
            let pos = player
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            if let Some(target) = state
                .pending_volkare_coop
                .as_ref()
                .map(|c| c.volkare_coord)
                .or_else(|| state.volkare.as_ref().and_then(|v| v.position))
            {
                scalars[SLOT_TARGET_DQ] = scale((target.q - pos.q) as f32, 10.0);
                scalars[SLOT_TARGET_DR] = scale((target.r - pos.r) as f32, 10.0);
            }
            let self_total: u32 = distribution
                .iter()
                .filter(|e| e.player_idx == player_idx)
                .map(|e| e.elite_count + e.common_count)
                .sum();
            scalars[SLOT_AMOUNT] = scale(self_total as f32, 10.0);
            scalars[SLOT_COST] = scale(invited_player_idxs.len() as f32, 5.0);
            scalars[SLOT_CHOICE_INDEX] = coop_volkare_split_choice_index(
                player_idx,
                invited_player_idxs,
                distribution,
            );
        }

        // Parameterless actions + 4 source-distinguished variants fully characterized
        // by `action_type_id` and `source_id` with no extra entity or scalar features.
        LegalAction::ActivateTactic
        | LegalAction::InitiateManaSearch
        | LegalAction::BeginInteraction
        | LegalAction::BeginPeacefulMomentHealing
        | LegalAction::EnterSite
        | LegalAction::AbandonMazeEntry
        | LegalAction::PlunderSite
        | LegalAction::DeclinePlunder
        | LegalAction::ResolveVolkareAttack { .. }
        | LegalAction::ResolveGhostlyAttack { .. }
        | LegalAction::ResolveGladeWound { .. }
        | LegalAction::ResolvePityWound { .. }
        | LegalAction::PassHeroAuction
        | LegalAction::DeclareRest
        | LegalAction::CompleteRest {
            discard_hand_index: None,
        }
        | LegalAction::MeditationDoneSelecting
        | LegalAction::AnnounceEndOfRound
        | LegalAction::CancelCooperativeProposal
        | LegalAction::CancelVolkareCoop
        | LegalAction::DeclineVolkareCoopDefense
        | LegalAction::BurnMonastery
        | LegalAction::PerformIncantation
        | LegalAction::ForfeitUnitReward
        | LegalAction::ConfirmRampagingChallenge
        | LegalAction::EndMovement
        | LegalAction::ForfeitTurn
        | LegalAction::SkipFreeExplore
        | LegalAction::Undo => {}
        LegalAction::SealGraveyard { mana_source } => {
            scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
            set_mana_color_one_hot(scalars, mana_source.color);
            let source_idx = match mana_source.source_type {
                ManaSourceType::Token => 0.0,
                ManaSourceType::Die => 1.0,
                ManaSourceType::Crystal => 2.0,
            };
            scalars[SLOT_CHOICE_INDEX] = scale(source_idx, 5.0);
        }
        LegalAction::ActivateMagicalGlade { replace_player } => {
            if let Some(target_id) = replace_player {
                scalars[SLOT_AMOUNT] = 1.0;
                if let Some(target_idx) = state.players.iter().position(|p| p.id == *target_id) {
                    scalars[SLOT_CHOICE_INDEX] = scale(target_idx as f32, 5.0);
                }
            }
        }
        LegalAction::DiscardFactionTokenForBonus { token_id, bonus } => {
            let amount = match bonus {
                FactionTokenDiscardBonus::Fame => FACTION_TOKEN_INTERACTION_FAME as f32,
                FactionTokenDiscardBonus::Influence => FACTION_TOKEN_INTERACTION_INFLUENCE as f32,
            };
            scalars[SLOT_AMOUNT] = scale(amount, 10.0);
            if let Some(idx_val) = faction_token_choice_index(token_id.as_str()) {
                scalars[SLOT_CHOICE_INDEX] = idx_val;
            }
        }
        LegalAction::InitiatePvp { target_player_id } => {
            if let Some(target_idx) = state.players.iter().position(|p| p.id == *target_player_id) {
                scalars[SLOT_CHOICE_INDEX] = scale(target_idx as f32, 5.0);
            }
        }
        LegalAction::AssignPvpDamageToHero => {
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
        }
        LegalAction::AssignPvpDamageToUnit { unit_instance_id } => {
            if let Some(pvp) = state.pvp_combat.as_deref() {
                let (_, blocker_idx) = mk_engine::pvp::pvp_attacker_and_blocker_idx(pvp);
                if let Some(u) = state
                    .players
                    .get(blocker_idx)
                    .and_then(|p| p.units.iter().find(|u| u.instance_id == *unit_instance_id))
                {
                    entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                }
            }
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            scalars[SLOT_HAS_UNIT] = 1.0;
        }
        LegalAction::StealPvpArtifact {
            card_id,
            location,
            unit_instance_id,
        } => {
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            scalars[SLOT_COST] = scale(mk_engine::pvp::PVP_ARTIFACT_STEAL_COST as f32, 10.0);
            if *location == mk_types::enums::PvpArtifactLocation::WoundedUnit {
                if let (Some(uid), Some(pvp)) = (unit_instance_id.as_ref(), state.pvp_combat.as_deref()) {
                    let (_, blocker_idx) = mk_engine::pvp::pvp_attacker_and_blocker_idx(pvp);
                    if let Some(u) = state
                        .players
                        .get(blocker_idx)
                        .and_then(|p| p.units.iter().find(|u| u.instance_id == *uid))
                    {
                        entities.unit_id = UNIT_VOCAB.encode(u.unit_id.as_str());
                    }
                }
                scalars[SLOT_HAS_UNIT] = 1.0;
            }
        }
        LegalAction::ForcePvpRetreat { destination, cost } => {
            let origin = state
                .pvp_combat
                .as_deref()
                .map(|pvp| pvp.combat_hex_coord)
                .or(player.position)
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((destination.q - origin.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((destination.r - origin.r) as f32, 10.0);
            scalars[SLOT_COST] = scale(*cost as f32, 10.0);
            if let Some(hex) = state.map.hexes.get(&destination.key()) {
                scalars[SLOT_MOVE_TERRAIN_DIFFICULTY] = terrain_difficulty(hex.terrain);
                scalars[SLOT_MOVE_HAS_SITE] = if hex.site.is_some() { 1.0 } else { 0.0 };
            }
        }
        LegalAction::RemoveMagicalSeal { row, mana_color } => {
            scalars[SLOT_CHOICE_INDEX] = scale(*row as f32, 10.0);
            scalars[SLOT_COST] = scale(1.0, 10.0);
            set_mana_color_one_hot(scalars, *mana_color);
        }
    }
}

fn populate_combat_enemy_attack_features(
    state: &GameState,
    combat: &CombatState,
    player: &PlayerState,
    enemy: &CombatEnemy,
    attack_index: usize,
    entities: &mut ActionEntityIds,
    scalars: &mut [f32],
) -> Option<EffectiveEnemyAttack> {
    entities.enemy_id = ENEMY_VOCAB.encode(enemy.enemy_id.as_str());
    scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
    scalars[SLOT_CHOICE_INDEX] = scale(attack_index as f32, 5.0);
    let def = enemy_definition(enemy)?;
    let eff_armor = effective_enemy_armor(combat, enemy, def, &state.active_modifiers, &player.id, 0);
    scalars[SLOT_ENEMY_ARMOR] = scale(eff_armor as f32, 20.0);
    if attack_index < attack_count(def) {
        let atk = effective_enemy_attack(
            combat,
            enemy,
            def,
            attack_index,
            &state.active_modifiers,
            &player.id,
        );
        set_element_one_hot(scalars, atk.element);
        scalars[SLOT_ENEMY_ATTACK] = scale(atk.damage as f32, 10.0);
        scalars[SLOT_ENEMY_SWIFT] = f32::from(atk.is_swift);
        scalars[SLOT_ENEMY_BRUTAL] = f32::from(atk.is_brutal);
        Some(atk)
    } else {
        None
    }
}

fn populate_subset_attack_target_enemy(
    state: &GameState,
    combat: &CombatState,
    player: &PlayerState,
    instance_id: &mk_types::ids::CombatInstanceId,
    entities: &mut ActionEntityIds,
    scalars: &mut [f32],
) {
    if let Some(e) = combat.enemies.iter().find(|e| e.instance_id == *instance_id) {
        let eid = ENEMY_VOCAB.encode(e.enemy_id.as_str());
        entities.enemy_id = eid;
        entities.target_enemy_ids.push(eid);
        if let Some(def) = enemy_definition(e) {
            let eff_armor =
                effective_enemy_armor(combat, e, def, &state.active_modifiers, &player.id, 0);
            scalars[SLOT_ENEMY_ARMOR] = scale(eff_armor as f32, 20.0);
        }
    }
}

fn basic_mana_color_ordinal(color: BasicManaColor) -> usize {
    match color {
        BasicManaColor::Red => 0,
        BasicManaColor::Blue => 1,
        BasicManaColor::Green => 2,
        BasicManaColor::White => 3,
    }
}

fn hero_ordinal(hero: Hero) -> usize {
    match hero {
        Hero::Arythea => 0,
        Hero::Tovak => 1,
        Hero::Goldyx => 2,
        Hero::Norowas => 3,
        Hero::Wolfhawk => 4,
        Hero::Krang => 5,
        Hero::Braevalar => 6,
    }
}

fn maze_path_ordinal(path: MazePath) -> usize {
    match path {
        MazePath::Short => 0,
        MazePath::Medium => 1,
        MazePath::Long => 2,
    }
}

fn faction_token_choice_index(token_id: &str) -> Option<f32> {
    ALL_FACTION_TOKENS
        .iter()
        .position(|def| def.id == token_id)
        .map(|idx| scale(idx as f32, ALL_FACTION_TOKENS.len() as f32))
}

/// Map invited player indices (`!= proposer_idx`) into a compact 3-bit mask for up to 4 players.
fn coop_invited_mask_3bit(proposer_idx: usize, invited: &[usize]) -> Option<u32> {
    let mut mask = 0u32;
    for &idx in invited {
        if idx == proposer_idx {
            continue;
        }
        let slot = if idx < proposer_idx { idx } else { idx - 1 };
        if slot >= 3 {
            return None;
        }
        mask |= 1u32 << slot;
    }
    Some(mask)
}

fn coop_hash_fallback(
    invited: &[usize],
    split: impl IntoIterator<Item = (usize, u32, u32)>,
) -> f32 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u32| {
        for b in v.to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(invited.len() as u32);
    for &idx in invited {
        mix(idx as u32);
    }
    mix(0xff_ff_ff_ff);
    for (p_idx, a, b) in split {
        mix(p_idx as u32);
        mix(a);
        mix(b);
    }
    (hash % 49_999) as f32 / 10_000.0
}

/// Bijective split key for city `ProposeCooperativeAssault` (given `self_total` in `SLOT_AMOUNT`
/// and `invited.len()` in `SLOT_COST`). Covers all 2P–4P cities up to 15 enemies with zero collisions.
fn coop_city_split_choice_index(
    proposer_idx: usize,
    invited: &[usize],
    distribution: &[(usize, u32)],
) -> f32 {
    if let Some(mask) = coop_invited_mask_3bit(proposer_idx, invited) {
        let count_for = |p_idx: usize| -> u32 {
            distribution
                .iter()
                .filter(|&&(idx, _)| idx == p_idx)
                .map(|&(_, c)| c)
                .sum()
        };
        let key = match invited {
            [] | [_] => Some(mask),
            [p0, _] => {
                let c0 = count_for(*p0);
                (c0 < 16).then_some(mask * 16 + c0)
            }
            [p0, p1, _] => {
                let c0 = count_for(*p0);
                let c1 = count_for(*p1);
                (c0 < 16 && c1 < 16).then_some((mask * 16 + c0) * 16 + c1)
            }
            _ => None,
        };
        if let Some(k) = key {
            return k as f32 / 10_000.0;
        }
    }
    coop_hash_fallback(
        invited,
        distribution.iter().map(|&(idx, count)| (idx, count, 0)),
    )
}

/// Bijective split key for `ProposeVolkareCoop` (given `self_total` in `SLOT_AMOUNT` and
/// `invited.len()` in `SLOT_COST`). Covers all 2P and 3P Volkare dial levels (1..=15) with
/// guaranteed zero collisions (`<= 32_767 / 10_000.0`).
fn coop_volkare_split_choice_index(
    proposer_idx: usize,
    invited: &[usize],
    distribution: &[mk_types::state::VolkareCoopDistributionEntry],
) -> f32 {
    if let Some(mask) = coop_invited_mask_3bit(proposer_idx, invited) {
        let counts_for = |p_idx: usize| -> (u32, u32) {
            distribution
                .iter()
                .filter(|e| e.player_idx == p_idx)
                .fold((0, 0), |(e_acc, c_acc), e| {
                    (e_acc + e.elite_count, c_acc + e.common_count)
                })
        };
        let (self_e, _) = counts_for(proposer_idx);
        let key = match invited {
            [] | [_] => (self_e < 16).then_some(mask * 16 + self_e),
            [p0, _] => {
                let (e0, c0) = counts_for(*p0);
                (self_e < 16 && e0 < 16 && c0 < 16)
                    .then_some(((mask * 16 + self_e) * 16 + e0) * 16 + c0)
            }
            _ => None,
        };
        if let Some(k) = key {
            return k as f32 / 10_000.0;
        }
    }
    coop_hash_fallback(
        invited,
        distribution
            .iter()
            .map(|e| (e.player_idx, e.elite_count, e.common_count)),
    )
}

fn set_mana_color_one_hot(scalars: &mut [f32], color: ManaColor) {
    match color {
        ManaColor::Red => scalars[SLOT_MANA_COLOR_RED] = 1.0,
        ManaColor::Blue => scalars[SLOT_MANA_COLOR_BLUE] = 1.0,
        ManaColor::Green => scalars[SLOT_MANA_COLOR_GREEN] = 1.0,
        ManaColor::White => scalars[SLOT_MANA_COLOR_WHITE] = 1.0,
        ManaColor::Gold => scalars[SLOT_MANA_COLOR_GOLD] = 1.0,
        ManaColor::Black => scalars[SLOT_MANA_COLOR_BLACK] = 1.0,
    }
}

fn set_combat_type_one_hot(scalars: &mut [f32], combat_type: CombatType) {
    match combat_type {
        CombatType::Melee => scalars[SLOT_COMBAT_TYPE_MELEE] = 1.0,
        CombatType::Ranged => scalars[SLOT_COMBAT_TYPE_RANGED] = 1.0,
        CombatType::Siege => scalars[SLOT_COMBAT_TYPE_SIEGE] = 1.0,
    }
}

fn set_element_one_hot(scalars: &mut [f32], element: Element) {
    match element {
        Element::Physical => scalars[SLOT_ELEMENT_PHYSICAL] = 1.0,
        Element::Fire => scalars[SLOT_ELEMENT_FIRE] = 1.0,
        Element::Ice => scalars[SLOT_ELEMENT_ICE] = 1.0,
        Element::ColdFire => scalars[SLOT_ELEMENT_COLD_FIRE] = 1.0,
    }
}

// =============================================================================
// Headline value extraction for card plays (delegated to shared crate::headline)
// =============================================================================

use crate::headline::{
    extract_headline_values, unit_ability_headline_values, HeadlineValues,
};

/// Apply headline values to the scalar array for card play actions.
fn apply_headline_scalars(scalars: &mut [f32], h: &HeadlineValues) {
    let max_val = h
        .move_val
        .max(h.attack_val)
        .max(h.block_val)
        .max(h.influence_val)
        .max(h.heal_val)
        .max(h.draw_val)
        .max(h.other_val);
    if max_val > 0 {
        scalars[SLOT_AMOUNT] = scale(max_val as f32, 10.0);
    }
    if h.move_val > 0 {
        scalars[SLOT_MOVE_VALUE] = scale(h.move_val as f32, 10.0);
    }
    if h.attack_val > 0 {
        scalars[SLOT_ATTACK_VALUE] = scale(h.attack_val as f32, 10.0);
    }
    if let Some(ct) = h.combat_type {
        set_combat_type_one_hot(scalars, ct);
    }
    if let Some(elem) = h.element {
        set_element_one_hot(scalars, elem);
    }
}

/// Enrich entity IDs and scalars for `LegalAction::ResolveChoice` by consuming
/// the shared typed choice descriptor from `mk_engine::choice_description`.
///
/// Exhaustive across both `PendingChoiceOptionSemantics` and
/// `ChoiceResolutionOptionSemantics` so new choice kinds cannot be silently dropped.
fn enrich_resolve_choice(
    state: &GameState,
    player_idx: usize,
    choice_index: usize,
    entities: &mut ActionEntityIds,
    scalars: &mut [f32],
) {
    let player = &state.players[player_idx];
    let Some(ref active) = player.pending.active else {
        return;
    };

    // For `ActivePending::Choice`, first extract any direct CardEffect parameters
    // from `choice.options[choice_index]`.
    if let ActivePending::Choice(ref choice) = active {
        if let Some(option) = choice.options.get(choice_index) {
            enrich_choice_effect_scalars(scalars, option);
        }
    }

    let Some(semantics) =
        describe_pending_choice_option_semantics(active, state, player_idx, choice_index)
    else {
        return;
    };

    match semantics {
        PendingChoiceOptionSemantics::ChoiceResolution(resolution_semantics) => {
            enrich_choice_resolution_semantics(resolution_semantics, entities, scalars);
        }
        PendingChoiceOptionSemantics::DeepMineCrystal(color)
        | PendingChoiceOptionSemantics::SourceOpeningDie(color) => {
            set_mana_color_one_hot(scalars, ManaColor::from(color));
        }
        PendingChoiceOptionSemantics::CombatEnemy { enemy_id, .. } => {
            if let Some(eid) = enemy_id {
                entities.enemy_id = ENEMY_VOCAB.encode(eid.as_str());
            }
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
        }
        PendingChoiceOptionSemantics::UnitAbility { unit_id, option } => {
            if let Some(uid) = unit_id {
                entities.unit_id = UNIT_VOCAB.encode(uid.as_str());
            }
            scalars[SLOT_HAS_UNIT] = 1.0;
            enrich_unit_ability_choice_option(state, player_idx, &option, scalars);
        }
    }
}

/// Enrich scalars from a direct `CardEffect` option in `PendingChoice::options`.
fn enrich_choice_effect_scalars(scalars: &mut [f32], effect: &CardEffect) {
    match effect {
        CardEffect::GainMana { color, amount } => {
            set_mana_color_one_hot(scalars, *color);
            scalars[SLOT_AMOUNT] = scale(*amount as f32, 10.0);
        }
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        }
        | CardEffect::AttackWithDefeatBonus {
            amount,
            combat_type,
            element,
            ..
        } => {
            scalars[SLOT_AMOUNT] = scale(*amount as f32, 10.0);
            set_combat_type_one_hot(scalars, *combat_type);
            set_element_one_hot(scalars, *element);
        }
        CardEffect::GainBlock { amount, element } => {
            scalars[SLOT_AMOUNT] = scale(*amount as f32, 10.0);
            set_element_one_hot(scalars, *element);
        }
        CardEffect::GainMove { amount }
        | CardEffect::GainInfluence { amount }
        | CardEffect::GainHealing { amount }
        | CardEffect::GainFame { amount } => {
            scalars[SLOT_AMOUNT] = scale(*amount as f32, 10.0);
        }
        CardEffect::DrawCards { count } => {
            scalars[SLOT_AMOUNT] = scale(*count as f32, 10.0);
        }
        CardEffect::GainCrystal {
            color: Some(basic_color),
        } => {
            set_mana_color_one_hot(scalars, ManaColor::from(*basic_color));
        }
        CardEffect::Compound { effects } => {
            // Unpack inner effects so compound choice options (e.g., Horn of Wrath powered)
            // expose their attack/block/mana scalars while preserving the first non-zero amount.
            for sub in effects {
                let prev_amount = scalars[SLOT_AMOUNT];
                enrich_choice_effect_scalars(scalars, sub);
                if prev_amount != 0.0 {
                    scalars[SLOT_AMOUNT] = prev_amount;
                }
            }
        }
        _ => {}
    }
}

/// Exhaustively map shared `ChoiceResolutionOptionSemantics` to RL entity IDs and scalars.
fn enrich_choice_resolution_semantics(
    semantics: ChoiceResolutionOptionSemantics,
    entities: &mut ActionEntityIds,
    scalars: &mut [f32],
) {
    use ChoiceResolutionOptionSemantics as Sem;
    match semantics {
        Sem::Done => {
            scalars[SLOT_IS_END] = 1.0;
        }
        Sem::Skip => {
            // Explicit omission: declining an optional choice sets no target or color flags.
        }
        Sem::UnitTarget { unit_id, .. } => {
            entities.unit_id = UNIT_VOCAB.encode(unit_id.as_str());
            scalars[SLOT_HAS_UNIT] = 1.0;
        }
        Sem::PeacefulMomentUnit { unit_id, is_heal } => {
            if let Some(uid) = unit_id {
                entities.unit_id = UNIT_VOCAB.encode(uid.as_str());
            }
            scalars[SLOT_HAS_UNIT] = 1.0;
            if is_heal {
                scalars[SLOT_AMOUNT] = scale(1.0, 10.0);
            }
        }
        Sem::PeacefulMomentHealWound => {
            scalars[SLOT_AMOUNT] = scale(1.0, 10.0);
        }
        Sem::EnemyTarget { enemy_id, .. } => {
            if let Some(eid) = enemy_id {
                entities.enemy_id = ENEMY_VOCAB.encode(eid.as_str());
            }
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
        }
        Sem::CardTarget { card_id, kind } => {
            if matches!(
                kind,
                ChoiceCardTargetKind::MysteriousBox {
                    mode: MysteriousBoxOptionMode::Skip
                }
            ) {
                scalars[SLOT_IS_END] = 1.0;
                return;
            }
            entities.card_id = CARD_VOCAB.encode(card_id.as_str());
            scalars[SLOT_HAS_CARD] = 1.0;
            match kind {
                ChoiceCardTargetKind::InvocationDiscard { mana_color, .. } => {
                    set_mana_color_one_hot(scalars, mana_color);
                }
                ChoiceCardTargetKind::MagicTalentDiscard { color }
                | ChoiceCardTargetKind::MagicTalentGain { color } => {
                    set_mana_color_one_hot(scalars, ManaColor::from(color));
                }
                ChoiceCardTargetKind::MagicTalentSpell { color, mode } => {
                    set_mana_color_one_hot(scalars, ManaColor::from(color));
                    match mode {
                        mk_types::pending::EffectMode::Basic => scalars[SLOT_IS_BASIC] = 1.0,
                        mk_types::pending::EffectMode::Powered => scalars[SLOT_IS_POWERED] = 1.0,
                    }
                }
                ChoiceCardTargetKind::MysteriousBox { mode } => match mode {
                    MysteriousBoxOptionMode::Basic => scalars[SLOT_IS_BASIC] = 1.0,
                    MysteriousBoxOptionMode::Powered => scalars[SLOT_IS_POWERED] = 1.0,
                    MysteriousBoxOptionMode::Skip => unreachable!("handled above"),
                },
                ChoiceCardTargetKind::Boost
                | ChoiceCardTargetKind::DiscardThenContinue { .. }
                | ChoiceCardTargetKind::ShapeshiftTransform
                | ChoiceCardTargetKind::DiscardForCrystal
                | ChoiceCardTargetKind::BloodBasicAa
                | ChoiceCardTargetKind::BloodPoweredAa
                | ChoiceCardTargetKind::MindReadDiscard
                | ChoiceCardTargetKind::MindSteal => {
                    // Explicit omission: card identity and `SLOT_HAS_CARD` fully capture the target.
                }
            }
        }
        Sem::ManaColorOption { color, kind } => {
            set_mana_color_one_hot(scalars, color);
            match kind {
                ChoiceManaColorKind::ManaClaimMode { is_burst } => {
                    scalars[SLOT_AMOUNT] = if is_burst {
                        scale(3.0, 10.0)
                    } else {
                        scale(1.0, 10.0)
                    };
                }
                ChoiceManaColorKind::GainCrystal
                | ChoiceManaColorKind::ManaRadianceColor
                | ChoiceManaColorKind::SpendBasicMana
                | ChoiceManaColorKind::ManaStormDie(_)
                | ChoiceManaColorKind::ManaClaimDie
                | ChoiceManaColorKind::ManaDrawDie
                | ChoiceManaColorKind::SpellForgeCrystal(_)
                | ChoiceManaColorKind::PureMagicConsume
                | ChoiceManaColorKind::ManaBoltToken { .. }
                | ChoiceManaColorKind::SacrificePair { .. }
                | ChoiceManaColorKind::RegenerateSource(_)
                | ChoiceManaColorKind::ManaSourcePayment(_)
                | ChoiceManaColorKind::Polarization { .. }
                | ChoiceManaColorKind::BloodBasicMana(_)
                | ChoiceManaColorKind::PayBlueForLake
                | ChoiceManaColorKind::RerollSourceDie
                | ChoiceManaColorKind::OrbOfTwilightFlip => {
                    // Explicit omission: color one-hot (plus direct option effect scalars when present)
                    // carries the full choice signal.
                }
            }
        }
        Sem::RitualOfPainDiscard { wound_count } => {
            scalars[SLOT_AMOUNT] = scale(wound_count as f32, 5.0);
        }
        Sem::BloodPoweredWoundDestination { to_discard } => {
            scalars[SLOT_AMOUNT] = scale(if to_discard { 1.0 } else { 0.0 }, 2.0);
        }
        Sem::CurseMode { reduce_attack } => {
            if reduce_attack {
                scalars[SLOT_ATTACK_VALUE] =
                    scale(mk_data::skills::CURSE_ATTACK_REDUCTION as f32, 10.0);
            } else {
                scalars[SLOT_ENEMY_ARMOR] =
                    scale(mk_data::skills::CURSE_ARMOR_REDUCTION as f32, 20.0);
            }
        }
        Sem::EnemyAttackIndex {
            enemy_id,
            damage,
            element,
            ..
        }
        | Sem::DodgeAndWeaveTarget {
            enemy_id,
            damage,
            element,
            ..
        } => {
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            if let Some(eid) = enemy_id {
                entities.enemy_id = ENEMY_VOCAB.encode(eid.as_str());
            }
            if let Some(dmg) = damage {
                scalars[SLOT_ENEMY_ATTACK] = scale(dmg as f32, 10.0);
            }
            if let Some(elem) = element {
                set_element_one_hot(scalars, elem);
            }
        }
        Sem::PuppetMasterMode { is_keep } => {
            if is_keep {
                scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            }
        }
        Sem::PuppetMasterToken {
            enemy_id,
            attack,
            armor,
            ..
        } => {
            entities.enemy_id = ENEMY_VOCAB.encode(enemy_id.as_str());
            scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            scalars[SLOT_ENEMY_ATTACK] = scale(attack as f32, 10.0);
            scalars[SLOT_ENEMY_ARMOR] = scale(armor as f32, 20.0);
        }
        Sem::PuppetMasterUseMode {
            is_attack,
            elements,
        } => {
            let total = elements.total();
            if is_attack {
                scalars[SLOT_ATTACK_VALUE] = scale(total as f32, 10.0);
            } else {
                scalars[SLOT_AMOUNT] = scale(total as f32, 10.0);
            }
            if elements.physical > 0 {
                scalars[SLOT_ELEMENT_PHYSICAL] = 1.0;
            }
            if elements.fire > 0 {
                scalars[SLOT_ELEMENT_FIRE] = 1.0;
            }
            if elements.ice > 0 {
                scalars[SLOT_ELEMENT_ICE] = 1.0;
            }
            if elements.cold_fire > 0 {
                scalars[SLOT_ELEMENT_COLD_FIRE] = 1.0;
            }
        }
        Sem::ShapeshiftType {
            target,
            max_amount,
            element,
            ..
        } => {
            let scaled = scale(max_amount as f32, 10.0);
            match target {
                ShapeshiftTarget::Move => scalars[SLOT_MOVE_VALUE] = scaled,
                ShapeshiftTarget::Attack => scalars[SLOT_ATTACK_VALUE] = scaled,
                ShapeshiftTarget::Block => scalars[SLOT_AMOUNT] = scaled,
            }
            scalars[SLOT_AMOUNT] = scalars[SLOT_AMOUNT].max(scaled);
            if let Some(elem) = element {
                set_element_one_hot(scalars, elem);
            }
        }
        Sem::KnowYourPrey(opt) => match opt {
            KnowYourPreyApplyOption::NullifyAbility { .. } => {
                scalars[SLOT_HAS_ENEMY_TARGET] = 1.0;
            }
            KnowYourPreyApplyOption::RemoveResistance { element } => match element {
                ResistanceElement::Physical => scalars[SLOT_ELEMENT_PHYSICAL] = 1.0,
                ResistanceElement::Fire => scalars[SLOT_ELEMENT_FIRE] = 1.0,
                ResistanceElement::Ice => scalars[SLOT_ELEMENT_ICE] = 1.0,
            },
            KnowYourPreyApplyOption::ConvertElement { to, .. } => {
                set_element_one_hot(scalars, to);
            }
        },
        Sem::CallToArmsAbility {
            unit_id,
            ability_index,
        } => {
            entities.unit_id = UNIT_VOCAB.encode(unit_id.as_str());
            scalars[SLOT_HAS_UNIT] = 1.0;
            if let Some(slot) = mk_data::units::get_unit(unit_id.as_str())
                .and_then(|unit| unit.abilities.get(ability_index))
            {
                apply_headline_scalars(scalars, &unit_ability_headline_values(&slot.ability));
                if slot.mana_cost.is_some() {
                    scalars[SLOT_COST] = scale(1.0, 10.0);
                }
            }
        }
        Sem::FlightDestination {
            dq,
            dr,
            move_cost,
            ..
        } => {
            scalars[SLOT_TARGET_DQ] = scale(dq as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale(dr as f32, 10.0);
            scalars[SLOT_COST] = scale(move_cost as f32, 10.0);
        }
        Sem::MysticalMapSlot { dq, dr, .. } => {
            scalars[SLOT_TARGET_DQ] = scale(dq as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale(dr as f32, 10.0);
        }
        Sem::SkillTarget { skill_id, .. } => {
            entities.skill_id = SKILL_VOCAB.encode(skill_id.as_str());
        }
        Sem::EffectDriven => {
            // Explicit omission: Standard, CrystallizeConsume, ManaDrawTakeDie,
            // ManaOverloadColorSelect, ManaOverloadBonusSelect, and MasterOfChaosGoldChoice carry their
            // full option parameters in `PendingChoice::options[choice_index]`.
        }
    }
}

/// Exhaustively enrich scalars for `ActivePending::UnitAbilityChoice` options.
fn enrich_unit_ability_choice_option(
    state: &GameState,
    player_idx: usize,
    option: &UnitAbilityChoiceOption,
    scalars: &mut [f32],
) {
    match option {
        UnitAbilityChoiceOption::GainMove { value } => {
            scalars[SLOT_AMOUNT] = scale(*value as f32, 10.0);
            scalars[SLOT_MOVE_VALUE] = scale(*value as f32, 10.0);
        }
        UnitAbilityChoiceOption::GainInfluence { value } => {
            scalars[SLOT_AMOUNT] = scale(*value as f32, 10.0);
        }
        UnitAbilityChoiceOption::GainAttack { value, element } => {
            scalars[SLOT_AMOUNT] = scale(*value as f32, 10.0);
            scalars[SLOT_ATTACK_VALUE] = scale(*value as f32, 10.0);
            scalars[SLOT_COMBAT_TYPE_MELEE] = 1.0;
            set_element_one_hot(scalars, *element);
        }
        UnitAbilityChoiceOption::GainBlock { value, element } => {
            scalars[SLOT_AMOUNT] = scale(*value as f32, 10.0);
            set_element_one_hot(scalars, *element);
        }
        UnitAbilityChoiceOption::GainManaToken { color } => {
            set_mana_color_one_hot(scalars, ManaColor::from(*color));
            scalars[SLOT_AMOUNT] = scale(1.0, 10.0);
        }
        UnitAbilityChoiceOption::GainColdFireAttack { value, mana_cost } => {
            scalars[SLOT_AMOUNT] = scale(*value as f32, 10.0);
            scalars[SLOT_ATTACK_VALUE] = scale(*value as f32, 10.0);
            scalars[SLOT_COMBAT_TYPE_MELEE] = 1.0;
            set_element_one_hot(scalars, Element::ColdFire);
            apply_altem_mages_mana_cost(scalars, *mana_cost);
        }
        UnitAbilityChoiceOption::GainColdFireBlock { value, mana_cost } => {
            scalars[SLOT_AMOUNT] = scale(*value as f32, 10.0);
            set_element_one_hot(scalars, Element::ColdFire);
            apply_altem_mages_mana_cost(scalars, *mana_cost);
        }
        UnitAbilityChoiceOption::TransformAttacksToColdFire => {
            set_element_one_hot(scalars, Element::ColdFire);
        }
        UnitAbilityChoiceOption::AddSiegeToAllAttacks => {
            scalars[SLOT_COMBAT_TYPE_SIEGE] = 1.0;
        }
        UnitAbilityChoiceOption::ScoutPeekHex { coord, .. } => {
            let pos = state.players[player_idx]
                .position
                .unwrap_or(mk_types::hex::HexCoord::new(0, 0));
            scalars[SLOT_TARGET_DQ] = scale((coord.q - pos.q) as f32, 10.0);
            scalars[SLOT_TARGET_DR] = scale((coord.r - pos.r) as f32, 10.0);
        }
        UnitAbilityChoiceOption::ScoutPeekPile { .. } => {
            // Explicit omission: `source_id` (`pending_choice.scout_peek_pile`) and
            // `SLOT_CHOICE_INDEX` distinguish draw-pile scout options.
        }
    }
}

fn apply_altem_mages_mana_cost(scalars: &mut [f32], mana_cost: AltemMagesManaScaling) {
    match mana_cost {
        AltemMagesManaScaling::Free => {}
        AltemMagesManaScaling::Blue => {
            scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
            set_mana_color_one_hot(scalars, ManaColor::Blue);
        }
        AltemMagesManaScaling::Red => {
            scalars[SLOT_NUM_MANA] = scale(1.0, 5.0);
            set_mana_color_one_hot(scalars, ManaColor::Red);
        }
        AltemMagesManaScaling::Both => {
            scalars[SLOT_NUM_MANA] = scale(2.0, 5.0);
            scalars[SLOT_MANA_COLOR_BLUE] = 1.0;
            scalars[SLOT_MANA_COLOR_RED] = 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS, CARD_THREATEN};
    use mk_data::skills::SKILL_ARYTHEA_DARK_PATHS;
    use mk_data::tactics::TACTIC_EARLY_BIRD;
    use mk_data::units::UNIT_PEASANTS;
    use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
    use mk_engine::setup::{create_solo_game, place_initial_tiles};
    use mk_engine::undo::UndoStack;
    use mk_types::enums::Hero;

    #[test]
    fn encode_actions_produces_correct_dimensions() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let undo = UndoStack::new();
        let action_set = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let features = encode_actions(&state, 0, &action_set.actions);

        assert!(!features.is_empty(), "Should have at least one action");
        for (i, af) in features.iter().enumerate() {
            assert_eq!(
                af.scalars.len(),
                ACTION_SCALAR_DIM,
                "Action {} has wrong scalar dim",
                i
            );
        }
    }

    #[test]
    fn encode_actions_no_nan() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        let undo = UndoStack::new();
        let action_set = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let features = encode_actions(&state, 0, &action_set.actions);

        for (i, af) in features.iter().enumerate() {
            for (j, &s) in af.scalars.iter().enumerate() {
                assert!(!s.is_nan(), "Action {} scalar {} is NaN", i, j);
            }
        }
    }

    #[test]
    fn derived_action_types_match_action_type_vocab_exactly() {
        use std::collections::BTreeSet;
        use mk_data::faction_tokens::FIRE_GEM;
        use mk_types::enums::{FactionTokenDiscardBonus, GladeWoundChoice, Terrain};
        use mk_types::hex::HexCoord;
        use mk_types::ids::{
            CombatInstanceId, FactionTokenId, SkillId, TacticId, UnitId, UnitInstanceId,
        };
        use mk_types::legal_action::{CardEndTurnDecision, TacticDecisionData, VolkareAttackDecision};
        use mk_types::modifier::CombatValueType;

        const TEST_UNIT_INST: &str = "unit_0";
        const TEST_ENEMY_INST: &str = "enemy_0";

        let card = CardId::from(CARD_MARCH);
        let unit = UnitId::from(UNIT_PEASANTS);
        let unit_inst = UnitInstanceId::from(TEST_UNIT_INST);
        let enemy_inst = CombatInstanceId::from(TEST_ENEMY_INST);
        let skill = SkillId::from(SKILL_ARYTHEA_DARK_PATHS);
        let tactic = TacticId::from(TACTIC_EARLY_BIRD);
        let hex = HexCoord::new(0, 0);

        let all_variants = [
            LegalAction::SelectTactic { tactic_id: tactic },
            LegalAction::PlayCardBasic { hand_index: 0, card_id: card.clone() },
            LegalAction::PlayCardPowered { hand_index: 0, card_id: card.clone(), mana_color: None },
            LegalAction::PlayCardSideways { hand_index: 0, card_id: card.clone(), sideways_as: SidewaysAs::Move },
            LegalAction::Move { target: hex, cost: 2 },
            LegalAction::UndergroundTravel { target: hex, cost: 2 },
            LegalAction::SelectSecretSiteHex { coord: hex },
            LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::Finish,
            },
            LegalAction::ResolveActionUpgrades {
                action: mk_types::legal_action::ActionUpgradesAction::Skip,
            },
            LegalAction::ResolveInitialAaDraft { selection_index: 0 },
            LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
            LegalAction::Explore { target_center: hex },
            LegalAction::ResolveChoice { choice_index: 0 },
            LegalAction::ResolveDiscardForBonus { choice_index: 0, discard_count: 1 },
            LegalAction::ResolveDecompose { hand_index: 0 },
            LegalAction::ChallengeRampaging { hex },
            LegalAction::AddRampagingHex { hex },
            LegalAction::ConfirmRampagingChallenge,
            LegalAction::EndMovement,
            LegalAction::ResolvePursuitMove { target: hex },
            LegalAction::ResolveControlOverOffers {
                remove_middle_aa: true,
                remove_middle_spell: false,
            },
            LegalAction::DeclareBlock { enemy_instance_id: enemy_inst.clone(), attack_index: 0 },
            LegalAction::ResolveAttack,
            LegalAction::SpendMoveOnCumbersome { enemy_instance_id: enemy_inst.clone() },
            LegalAction::ResolveTacticDecision { data: TacticDecisionData::SparingPowerStash },
            LegalAction::ActivateTactic,
            LegalAction::InitiateManaSearch,
            LegalAction::BeginInteraction,
            LegalAction::BeginPeacefulMomentHealing,
            LegalAction::EnterSite,
            LegalAction::EnterMazePath { path: mk_types::enums::MazePath::Short },
            LegalAction::AbandonMazeEntry,
            LegalAction::InteractSite { healing: 1 },
            LegalAction::HealUnitAtSite { unit_instance_id: unit_inst.clone() },
            LegalAction::SpendHealingOnHero,
            LegalAction::SpendHealingOnUnit { unit_instance_id: unit_inst.clone() },
            LegalAction::PlunderSite,
            LegalAction::DeclinePlunder,
            LegalAction::ResolveVolkareAttack { decision: VolkareAttackDecision::Flee },
            LegalAction::ResolveGhostlyAttack { decision: mk_types::legal_action::GhostlyAttackDecision::LimitedCombat },
            LegalAction::ResolveGladeWound { choice: GladeWoundChoice::Skip },
            LegalAction::ResolvePityWound { remove_wound: true },
            LegalAction::ResolvePityWound { remove_wound: false },
            LegalAction::PickAuctionHero { hero: Hero::Arythea },
            LegalAction::BidHeroAuction { fame: 2 },
            LegalAction::PassHeroAuction,
            LegalAction::SelectInteractiveCombatColor { color: ManaColor::Red },
            LegalAction::RecruitUnit { unit_id: unit.clone(), offer_index: 0, influence_cost: 3, use_bonds_of_loyalty: false, discount_reputation_penalty: 0, mana_color: None },
            LegalAction::RecruitUnit { unit_id: unit.clone(), offer_index: 0, influence_cost: 0, use_bonds_of_loyalty: true, discount_reputation_penalty: 0, mana_color: None },
            LegalAction::ActivateUnit { unit_instance_id: unit_inst.clone(), ability_index: 0 },
            LegalAction::AssignDamageToHero { enemy_index: 0, attack_index: 0 },
            LegalAction::AssignDamageToUnit { enemy_index: 0, attack_index: 0, unit_instance_id: unit_inst.clone() },
            LegalAction::ChooseLevelUpSkill { skill_index: 0, from_common_pool: false },
            LegalAction::ChooseLevelUpAdvancedAction { advanced_action_id: card.clone() },
            LegalAction::SubsetSelect { index: 0 },
            LegalAction::SubsetConfirm,
            LegalAction::ResolveCardEndTurnEffect { decision: CardEndTurnDecision::Accept },
            LegalAction::ResolveBannerProtection { remove_all: false },
            LegalAction::EndTurn,
            LegalAction::DeclareRest,
            LegalAction::CompleteRest { discard_hand_index: None },
            LegalAction::UseSkill { skill_id: skill.clone() },
            LegalAction::RotateMasterOfChaosFree,
            LegalAction::ReturnInteractiveSkill { skill_id: skill.clone() },
            LegalAction::FlipSkillBack { skill_id: skill },
            LegalAction::ResolveSourceOpeningReroll { reroll: false },
            LegalAction::ResolveTraining { selection_index: 0 },
            LegalAction::ResolveMaximalEffect { hand_index: 0 },
            LegalAction::ResolveMeditation { selection_index: 0, place_on_top: None },
            LegalAction::MeditationDoneSelecting,
            LegalAction::EndCombatPhase,
            LegalAction::AnnounceEndOfRound,
            LegalAction::ProposeCooperativeAssault { hex_coord: hex, invited_player_idxs: vec![], distribution: vec![] },
            LegalAction::RespondToCooperativeProposal { accept: true },
            LegalAction::CancelCooperativeProposal,
            LegalAction::ProposeVolkareCoop { invited_player_idxs: vec![], distribution: vec![] },
            LegalAction::RespondToVolkareCoop { accept: true },
            LegalAction::CancelVolkareCoop,
            LegalAction::DeclineVolkareCoopDefense,
            LegalAction::BuySpell { card_id: card.clone(), offer_index: 0, mana_color: BasicManaColor::Red },
            LegalAction::LearnAdvancedAction { card_id: card.clone(), offer_index: 0 },
            LegalAction::BuyArtifact,
            LegalAction::BuyCityAdvancedAction { card_id: card.clone(), offer_index: 0 },
            LegalAction::BuyCityAdvancedActionFromDeck,
            LegalAction::BuyLearningAdvancedAction {
                card_id: card.clone(),
                offer_index: 0,
                destination: mk_types::modifier::LearningDestination::Discard,
            },
            LegalAction::BuyLearningAdvancedAction {
                card_id: card.clone(),
                offer_index: 0,
                destination: mk_types::modifier::LearningDestination::Hand,
            },
            LegalAction::AddEliteToOffer,
            LegalAction::AddRegularUnitToOffer,
            LegalAction::PursueStragglers {
                target: mk_types::enums::PursuitTarget::Green,
            },
            LegalAction::SelectArtifact { card_id: card.clone() },
            LegalAction::BurnMonastery,
            LegalAction::ActivateMagicalGlade { replace_player: None },
            LegalAction::PerformIncantation,
            LegalAction::AltarTribute { mana_sources: vec![] },
            LegalAction::SealGraveyard {
                mana_source: mk_types::legal_action::ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Black,
                    die_id: None,
                },
            },
            LegalAction::SkipFreeExplore,
            LegalAction::SelectReward { card_id: card.clone(), reward_index: 0, unit_id: None },
            LegalAction::ResolveBookOfWisdom { selection_index: 0 },
            LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
            LegalAction::AssignBanner { hand_index: 0, card_id: card.clone(), unit_instance_id: unit_inst.clone() },
            LegalAction::UseBannerCourage { unit_instance_id: unit_inst.clone() },
            LegalAction::UseBannerFear { unit_instance_id: unit_inst.clone(), enemy_instance_id: enemy_inst, attack_index: 0 },
            LegalAction::ConvertMoveToAttack { move_points: 1, attack_type: CombatValueType::Attack },
            LegalAction::ConvertInfluenceToBlock { influence_points: 1, element: None },
            LegalAction::ApplyBlockBoost { element: Element::Physical },
            LegalAction::PayHeroesAssaultInfluence,
            LegalAction::PayThugsDamageInfluence { unit_instance_id: unit_inst.clone() },
            LegalAction::ResolveUnitMaintenance { unit_instance_id: unit_inst.clone(), keep_unit: true, crystal_color: None, new_mana_token_color: None },
            LegalAction::ResolveHexCostReduction { coordinate: hex },
            LegalAction::ResolveTerrainCostReduction { terrain: Terrain::Plains },
            LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Red },
            LegalAction::ForfeitUnitReward,
            LegalAction::DisbandUnitForReward { unit_instance_id: unit_inst.clone(), reward_unit_id: unit },
            LegalAction::ForfeitTurn,
            LegalAction::UseFactionToken { token_id: FactionTokenId::from(FIRE_GEM) },
            LegalAction::DiscardFactionTokenForBonus {
                token_id: FactionTokenId::from(FIRE_GEM),
                bonus: FactionTokenDiscardBonus::Fame,
            },
            LegalAction::InitiatePvp {
                target_player_id: mk_types::ids::PlayerId::from("player_1"),
            },
            LegalAction::ChoosePvpAttendance {
                attendance: mk_types::enums::PvpDefenderAttendance::Full,
            },
            LegalAction::AssignPvpDamageToHero,
            LegalAction::AssignPvpDamageToUnit {
                unit_instance_id: unit_inst.clone(),
            },
            LegalAction::StealPvpArtifact {
                card_id: card.clone(),
                location: mk_types::enums::PvpArtifactLocation::WoundedUnit,
                unit_instance_id: Some(unit_inst.clone()),
            },
            LegalAction::ForcePvpRetreat {
                destination: hex,
                cost: 2,
            },
            LegalAction::RemoveMagicalSeal {
                row: 3,
                mana_color: ManaColor::Red,
            },
            LegalAction::Undo,
        ];

        let mut derived = BTreeSet::new();
        for action in &all_variants {
            let id = derive_action_type(action);
            assert!(id > 0, "derive_action_type({action:?}) mapped to <UNK>");
            derived.insert(ACTION_TYPE_VOCAB.decode(id).unwrap());
        }

        let vocab_entries: BTreeSet<&str> = ACTION_TYPE_VOCAB.values().iter().copied().collect();
        assert_eq!(derived, vocab_entries);
    }

    #[test]
    fn card_end_turn_decision_encodes_choice_and_discard_index() {
        let mut state = mk_engine::setup::create_solo_game(1, Hero::Goldyx);
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_THREATEN),
            CardId::from(CARD_SWIFTNESS),
        ];
        let action = LegalAction::ResolveCardEndTurnEffect {
            decision: mk_types::legal_action::CardEndTurnDecision::SelectDiscard {
                discard_index: Some(3),
            },
        };
        let encoded = encode_single_action(&state, 0, &action);
        assert_eq!(encoded.scalars[0], 0.5, "select-discard decision marker");
        assert_eq!(encoded.scalars[19], scale(3.0, 20.0), "hand card index");
        assert_eq!(
            encoded.card_id,
            CARD_VOCAB.encode(CARD_SWIFTNESS),
            "encodes hand card being discarded"
        );
    }

    #[test]
    fn pvp_actions_encode_attendance_and_target_index() {
        let mut state = mk_engine::setup::create_multiplayer_game(
            1,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        );
        mk_engine::setup::place_initial_tiles(&mut state);
        let target_id = state.players[1].id.clone();

        let full = encode_single_action(
            &state,
            1,
            &LegalAction::ChoosePvpAttendance {
                attendance: mk_types::enums::PvpDefenderAttendance::Full,
            },
        )
        .scalars;
        assert_eq!(full[SLOT_AMOUNT], 1.0, "full attendance encodes 1.0");

        let partial = encode_single_action(
            &state,
            1,
            &LegalAction::ChoosePvpAttendance {
                attendance: mk_types::enums::PvpDefenderAttendance::Partial,
            },
        )
        .scalars;
        assert_eq!(partial[SLOT_AMOUNT], 0.0, "partial attendance encodes 0.0");

        let initiate = encode_single_action(
            &state,
            0,
            &LegalAction::InitiatePvp {
                target_player_id: target_id,
            },
        )
        .scalars;
        assert_eq!(
            initiate[SLOT_CHOICE_INDEX],
            scale(1.0, 5.0),
            "initiate pvp encodes target player index"
        );

        // Set up active PvP Melee AssignDamage state to verify blocker unit & retreat encoding.
        let origin = mk_types::hex::HexCoord::new(1, 0);
        let dest = mk_types::hex::HexCoord::new(2, 0);
        state.map.hexes.insert(
            dest.key(),
            mk_types::state::HexState {
                coord: dest,
                terrain: mk_types::enums::Terrain::Plains,
                tile_id: mk_types::enums::TileId::StartingA,
                site: None,
                enemies: Default::default(),
                rampaging_enemies: Default::default(),
                shield_tokens: Vec::new(),
                ruins_token: None,
            },
        );
        state.players[1].units.push(mk_types::state::PlayerUnit {
            instance_id: mk_types::ids::UnitInstanceId::from("u_blk_0"),
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_PEASANTS),
            level: 1,
            state: mk_types::enums::UnitState::Ready,
            wounded: true,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
            poisoned: false,
        });
        state.pvp_combat = Some(Box::new(mk_types::state::PvpCombatState {
            aggressor_id: state.players[0].id.clone(),
            aggressor_idx: 0,
            defender_id: state.players[1].id.clone(),
            defender_idx: 1,
            combat_hex_coord: origin,
            aggressor_origin: Some(mk_types::hex::HexCoord::new(0, 0)),
            is_at_fortified_site: false,
            phase: mk_types::enums::PvpCombatPhase::Melee,
            sub_phase: mk_types::enums::PvpSubPhase::AssignDamage,
            current_attacker_id: Some(state.players[0].id.clone()),
            defender_attendance: Some(mk_types::enums::PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: Some(mk_types::state::PvpPendingAttack {
                elements: mk_types::state::ElementalValues {
                    physical: 5,
                    ..Default::default()
                },
                total_attack: 5,
                remaining_damage: 5,
                block_applied: 0,
                is_melee: true,
                attacking_unit_ids: Vec::new(),
                contributions: Vec::new(),
                hero_contributed: false,
                taunt_redirect_unit_id: None,
                mana_spent: 0,
            }),
            swiftness_removed: false,
            current_attack_unit_ids: Vec::new(),
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: Vec::new(),
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));

        let hero_dmg = encode_single_action(&state, 0, &LegalAction::AssignPvpDamageToHero);
        assert_eq!(hero_dmg.scalars[SLOT_HAS_ENEMY_TARGET], 1.0);

        let unit_dmg = encode_single_action(
            &state,
            0,
            &LegalAction::AssignPvpDamageToUnit {
                unit_instance_id: mk_types::ids::UnitInstanceId::from("u_blk_0"),
            },
        );
        assert_eq!(
            unit_dmg.unit_id,
            UNIT_VOCAB.encode(mk_data::units::UNIT_PEASANTS)
        );
        assert_eq!(unit_dmg.scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
        assert_eq!(unit_dmg.scalars[SLOT_HAS_UNIT], 1.0);

        let steal = encode_single_action(
            &state,
            0,
            &LegalAction::StealPvpArtifact {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_RUBY_RING),
                location: mk_types::enums::PvpArtifactLocation::WoundedUnit,
                unit_instance_id: Some(mk_types::ids::UnitInstanceId::from("u_blk_0")),
            },
        );
        assert_eq!(steal.card_id, CARD_VOCAB.encode(mk_data::cards::CARD_RUBY_RING));
        assert_eq!(steal.unit_id, UNIT_VOCAB.encode(mk_data::units::UNIT_PEASANTS));
        assert_eq!(steal.scalars[SLOT_HAS_CARD], 1.0);
        assert_eq!(steal.scalars[SLOT_HAS_UNIT], 1.0);
        assert!((steal.scalars[SLOT_COST] - scale(5.0, 10.0)).abs() < 1e-6);

        let retreat = encode_single_action(
            &state,
            0,
            &LegalAction::ForcePvpRetreat {
                destination: dest,
                cost: 2,
            },
        );
        assert!((retreat.scalars[SLOT_TARGET_DQ] - scale(1.0, 10.0)).abs() < 1e-6);
        assert!((retreat.scalars[SLOT_TARGET_DR] - scale(0.0, 10.0)).abs() < 1e-6);
        assert!((retreat.scalars[SLOT_COST] - scale(2.0, 10.0)).abs() < 1e-6);
        assert_eq!(retreat.scalars[SLOT_MOVE_HAS_SITE], 0.0);
        assert_eq!(
            retreat.scalars[SLOT_MOVE_TERRAIN_DIFFICULTY],
            terrain_difficulty(mk_types::enums::Terrain::Plains)
        );

        let site_dest = mk_types::hex::HexCoord::new(1, 1);
        state.map.hexes.insert(
            site_dest.key(),
            mk_types::state::HexState {
                coord: site_dest,
                terrain: mk_types::enums::Terrain::Hills,
                tile_id: mk_types::enums::TileId::StartingA,
                site: Some(mk_types::state::Site {
                    site_type: mk_types::enums::SiteType::Village,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    city_color: None,
                    mine_color: None,
                    is_secret: false,
                    deep_mine_colors: None,
                }),
                enemies: Default::default(),
                rampaging_enemies: Default::default(),
                shield_tokens: Vec::new(),
                ruins_token: None,
            },
        );
        let site_retreat = encode_single_action(
            &state,
            0,
            &LegalAction::ForcePvpRetreat {
                destination: site_dest,
                cost: 3,
            },
        );
        assert_eq!(site_retreat.scalars[SLOT_MOVE_HAS_SITE], 1.0);
        assert_eq!(
            site_retreat.scalars[SLOT_MOVE_TERRAIN_DIFFICULTY],
            terrain_difficulty(mk_types::enums::Terrain::Hills)
        );
    }

    // =========================================================================
    // Headline value encoding tests
    // =========================================================================

    use mk_types::enums::BasicManaColor;
    use mk_types::ids::CardId;

    /// Helper: extract scalars for a single action without needing game state.
    fn scalars_for(action: &LegalAction) -> Vec<f32> {
        let state = {
            let mut s = mk_engine::setup::create_solo_game(1, Hero::Arythea);
            mk_engine::setup::place_initial_tiles(&mut s);
            s
        };
        encode_single_action(&state, 0, action).scalars
    }

    #[test]
    fn march_basic_encodes_move_2() {
        let action = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        };
        let s = scalars_for(&action);
        assert_eq!(s[2], 1.0, "is_basic flag");
        assert_eq!(s[18], scale(2.0, 10.0), "move_value");
        assert_eq!(s[0], scale(2.0, 10.0), "headline amount");
        // No attack
        assert_eq!(s[28], 0.0, "attack_value should be 0");
    }

    #[test]
    fn march_powered_encodes_move_4() {
        let action = LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        };
        let s = scalars_for(&action);
        assert_eq!(s[1], 1.0, "is_powered flag");
        assert_eq!(s[18], scale(4.0, 10.0), "move_value");
        assert_eq!(s[0], scale(4.0, 10.0), "headline amount");
    }

    #[test]
    fn march_sideways_move_encodes_move_1() {
        let action = LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        };
        let s = scalars_for(&action);
        assert_eq!(s[3], 1.0, "is_sideways flag");
        assert_eq!(s[18], scale(1.0, 10.0), "move_value");
        assert_eq!(s[0], scale(1.0, 10.0), "headline amount");
    }

    #[test]
    fn rage_basic_encodes_choice_max() {
        // Rage basic = Choice { Attack 2 Melee Physical, Block 2 Physical }
        // Max attack=2, max block=2 → headline=2
        let action = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
        };
        let s = scalars_for(&action);
        assert_eq!(s[0], scale(2.0, 10.0), "headline amount (max of attack/block)");
        assert_eq!(s[28], scale(2.0, 10.0), "attack_value from choice max");
        // Combat type melee from attack option
        assert_eq!(s[20], 1.0, "combat_type melee");
        // Element physical
        assert_eq!(s[23], 1.0, "element physical");
    }

    #[test]
    fn rage_powered_encodes_attack_4() {
        let action = LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_RAGE),
            mana_color: Some(BasicManaColor::Red),
        };
        let s = scalars_for(&action);
        assert_eq!(s[28], scale(4.0, 10.0), "attack_value");
        assert_eq!(s[0], scale(4.0, 10.0), "headline amount");
        assert_eq!(s[20], 1.0, "combat_type melee");
    }

    #[test]
    fn swiftness_powered_encodes_ranged_attack_3() {
        let action = LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SWIFTNESS),
            mana_color: Some(BasicManaColor::White),
        };
        let s = scalars_for(&action);
        assert_eq!(s[28], scale(3.0, 10.0), "attack_value");
        assert_eq!(s[0], scale(3.0, 10.0), "headline amount");
        assert_eq!(s[21], 1.0, "combat_type ranged");
        assert_eq!(s[23], 1.0, "element physical");
    }

    #[test]
    fn threaten_powered_encodes_compound_influence() {
        // Threaten powered = Compound { Influence 5, RepChange -1 }
        let action = LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_THREATEN),
            mana_color: Some(BasicManaColor::Red),
        };
        let s = scalars_for(&action);
        assert_eq!(s[0], scale(5.0, 10.0), "headline amount = influence 5");
        // No move or attack
        assert_eq!(s[18], 0.0, "no move");
        assert_eq!(s[28], 0.0, "no attack");
    }

    #[test]
    fn sideways_attack_encodes_attack_channel() {
        let action = LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Attack,
        };
        let s = scalars_for(&action);
        assert_eq!(s[28], scale(1.0, 10.0), "attack_value for sideways attack");
        assert_eq!(s[0], scale(1.0, 10.0), "headline amount");
        assert_eq!(s[18], 0.0, "no move for sideways attack");
    }

    #[test]
    fn headline_dimension_unchanged() {
        assert_eq!(ACTION_SCALAR_DIM, 34);
    }

    #[test]
    fn extract_headline_simple_move() {
        let effect = CardEffect::GainMove { amount: 3 };
        let h = extract_headline_values(&effect);
        assert_eq!(h.move_val, 3);
        assert_eq!(h.attack_val, 0);
        assert!(h.combat_type.is_none());
    }

    #[test]
    fn extract_headline_compound_sums() {
        let effect = CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainInfluence { amount: 4 },
            ],
        };
        let h = extract_headline_values(&effect);
        assert_eq!(h.move_val, 2);
        assert_eq!(h.influence_val, 4);
    }

    #[test]
    fn extract_headline_choice_takes_max() {
        let effect = CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
            ],
        };
        let h = extract_headline_values(&effect);
        assert_eq!(h.move_val, 2);
        assert_eq!(h.attack_val, 3);
    }

    #[test]
    fn resolve_meditation_encodes_card_and_selection_index() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;
        state.players[0].discard = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
        ];

        // SelectCards phase: card_id comes from discard[selection_index]
        state.players[0].pending.active = Some(ActivePending::Meditation(
            mk_types::pending::PendingMeditation {
                version: mk_types::pending::EffectMode::Powered,
                phase: mk_types::pending::MeditationPhase::SelectCards,
                selected_card_ids: vec![],
                selected_discard_indices: vec![],
            },
        ));
        let select_action = LegalAction::ResolveMeditation {
            selection_index: 1,
            place_on_top: None,
        };
        let encoded_select = encode_actions(&state, 0, &[select_action]);
        assert_eq!(encoded_select[0].card_id, CARD_VOCAB.encode(CARD_RAGE));
        assert_eq!(encoded_select[0].scalars[8], 1.0);
        assert_eq!(encoded_select[0].scalars[19], scale(1.0, 5.0));

        // PlaceCards phase: card_id comes from selected_card_ids[selection_index]
        state.players[0].pending.active = Some(ActivePending::Meditation(
            mk_types::pending::PendingMeditation {
                version: mk_types::pending::EffectMode::Powered,
                phase: mk_types::pending::MeditationPhase::PlaceCards,
                selected_card_ids: vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_MARCH)],
                selected_discard_indices: vec![2, 0],
            },
        ));
        let place_action = LegalAction::ResolveMeditation {
            selection_index: 1,
            place_on_top: Some(false),
        };
        let encoded_place = encode_actions(&state, 0, &[place_action]);
        assert_eq!(encoded_place[0].card_id, CARD_VOCAB.encode(CARD_MARCH));
        assert_eq!(encoded_place[0].scalars[8], 1.0);
        assert_eq!(encoded_place[0].scalars[19], scale(1.0, 5.0));
    }

    #[test]
    fn faction_token_actions_encode_type_source_and_amount() {
        use crate::vocab::SOURCE_VOCAB;
        use mk_data::faction_tokens::FIRE_GEM;
        use mk_types::ids::FactionTokenId;

        let token_id = FactionTokenId::from(FIRE_GEM);
        let normal_state = {
            let mut s = create_solo_game(42, Hero::Arythea);
            mk_engine::setup::place_initial_tiles(&mut s);
            s
        };
        let mut combat_state = normal_state.clone();
        combat_state.combat = Some(Box::default());

        let cases = [
            (
                "normal use",
                &normal_state,
                LegalAction::UseFactionToken {
                    token_id: token_id.clone(),
                },
                "USE_FACTION_TOKEN",
                "normal.faction_tokens.activate",
                0.0,
            ),
            (
                "combat use",
                &combat_state,
                LegalAction::UseFactionToken {
                    token_id: token_id.clone(),
                },
                "USE_FACTION_TOKEN",
                "combat.faction_tokens.activate",
                0.0,
            ),
            (
                "discard fame",
                &normal_state,
                LegalAction::DiscardFactionTokenForBonus {
                    token_id: token_id.clone(),
                    bonus: FactionTokenDiscardBonus::Fame,
                },
                "DISCARD_FACTION_TOKEN_FOR_BONUS",
                "normal.faction_tokens.discard_fame",
                scale(1.0, 10.0),
            ),
            (
                "discard influence",
                &normal_state,
                LegalAction::DiscardFactionTokenForBonus {
                    token_id,
                    bonus: FactionTokenDiscardBonus::Influence,
                },
                "DISCARD_FACTION_TOKEN_FOR_BONUS",
                "normal.faction_tokens.discard_influence",
                scale(3.0, 10.0),
            ),
        ];

        for (label, state, action, expected_type, expected_source, expected_amount) in cases {
            let encoded = encode_actions(state, 0, &[action]);
            let feat = &encoded[0];
            assert_eq!(
                ACTION_TYPE_VOCAB.decode(feat.action_type_id),
                Some(expected_type),
                "{label}: action_type_id"
            );
            assert_eq!(
                SOURCE_VOCAB.decode(feat.source_id),
                Some(expected_source),
                "{label}: source_id"
            );
            assert_eq!(feat.scalars[SLOT_AMOUNT], expected_amount, "{label}: SLOT_AMOUNT");
        }
    }

    #[test]
    fn action_encoder_hydrates_declare_block_against_volkare() {
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::combat::{execute_enter_volkare_combat, VolkareCombatOptions};
        use mk_engine::setup::create_solo_game;
        use mk_engine::volkare::spawn_volkare;
        use mk_types::enums::{CombatPhase, EnemyColor, Hero, ManaColor};
        use mk_types::ids::{CombatInstanceId, EnemyTokenId};
        use mk_types::state::{
            HexEnemy, VolkareArmyState, VolkareMovementMode, VOLKARE_COMBAT_INSTANCE_ID,
        };

        let mut state = create_solo_game(7, Hero::Arythea);
        spawn_volkare(&mut state, None, VolkareMovementMode::Moving);
        let tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        state.volkare.as_mut().unwrap().army = Some(VolkareArmyState {
            level: 4,
            tokens: vec![HexEnemy {
                token_id: tok.clone(),
                color: EnemyColor::Green,
                is_revealed: true,
            }],
        });
        // White die = 3 Physical + Swift + Brutal
        execute_enter_volkare_combat(
            &mut state,
            0,
            VolkareCombatOptions {
                troop_token_ids: vec![tok],
                pre_rolled_die: Some(ManaColor::White),
                units_allowed: true,
                ..VolkareCombatOptions::default()
            },
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;

        let encoded = encode_actions(
            &state,
            0,
            &[LegalAction::DeclareBlock {
                enemy_instance_id: CombatInstanceId::from(VOLKARE_COMBAT_INSTANCE_ID),
                attack_index: 0,
            }],
        );
        let feat = &encoded[0];
        // White die = 3 Physical + Swift + Brutal -> Swift 2x required block = 6.
        assert!((feat.scalars[SLOT_REQUIRED_BLOCK] - scale(6.0, 20.0)).abs() < 1e-6);
        assert!((feat.scalars[SLOT_ENEMY_ATTACK] - scale(3.0, 10.0)).abs() < 1e-6);
        assert_eq!(feat.scalars[SLOT_ELEMENT_PHYSICAL], 1.0);
        assert_eq!(feat.scalars[SLOT_ENEMY_SWIFT], 1.0);
        assert_eq!(feat.scalars[SLOT_ENEMY_BRUTAL], 1.0);
        assert_eq!(feat.scalars[SLOT_ENEMY_ARMOR], 0.0);
    }

    #[test]
    fn action_encoder_encodes_flip_skill_back_skill_ids() {
        use mk_data::skills::{SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_SHAMANIC_RITUAL};
        use mk_engine::setup::create_solo_game;
        use mk_types::enums::Hero;
        use mk_types::ids::SkillId;

        let state = create_solo_game(42, Hero::Krang);
        for skill_name in [SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_SHAMANIC_RITUAL] {
            let encoded = encode_actions(
                &state,
                0,
                &[LegalAction::FlipSkillBack {
                    skill_id: SkillId::from(skill_name),
                }],
            );
            let feat = &encoded[0];
            assert_eq!(
                ACTION_TYPE_VOCAB.decode(feat.action_type_id),
                Some(ACTION_FLIP_SKILL_BACK)
            );
            let expected_skill_id = SKILL_VOCAB.encode(skill_name);
            assert_ne!(expected_skill_id, 0);
            assert_eq!(feat.skill_id, expected_skill_id);
        }
    }

    #[test]
    fn activate_magical_glade_encodes_distinct_replacement_targets() {
        let mut state = mk_engine::setup::create_multiplayer_game(
            42,
            &[
                mk_types::enums::Hero::Arythea,
                mk_types::enums::Hero::Tovak,
                mk_types::enums::Hero::Goldyx,
            ],
            mk_data::scenarios::druid_nights_competitive_3p(),
            mk_data::scenarios::SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P,
        );
        state.round_phase = mk_types::enums::RoundPhase::PlayerTurns;
        let encoded = encode_actions(
            &state,
            0,
            &[
                LegalAction::ActivateMagicalGlade {
                    replace_player: None,
                },
                LegalAction::ActivateMagicalGlade {
                    replace_player: Some(state.players[1].id.clone()),
                },
                LegalAction::ActivateMagicalGlade {
                    replace_player: Some(state.players[2].id.clone()),
                },
            ],
        );
        assert_eq!(encoded[0].scalars[SLOT_AMOUNT], 0.0);
        assert_eq!(encoded[1].scalars[SLOT_AMOUNT], 1.0);
        assert_eq!(encoded[2].scalars[SLOT_AMOUNT], 1.0);
        assert_ne!(
            encoded[1].scalars[SLOT_CHOICE_INDEX], encoded[2].scalars[SLOT_CHOICE_INDEX],
            "distinct replacement targets must produce distinct action features"
        );
        assert!((encoded[1].scalars[SLOT_CHOICE_INDEX] - scale(1.0, 5.0)).abs() < 1e-6);
        assert!((encoded[2].scalars[SLOT_CHOICE_INDEX] - scale(2.0, 5.0)).abs() < 1e-6);
    }

    #[test]
    fn higher_level_draft_buy_unit_sets_has_unit_flag() {
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.players[0].pending.active = Some(ActivePending::HigherLevelDraft(
            mk_types::pending::PendingHigherLevelDraft {
                starting_level: 2,
                influence_remaining: 12,
                free_aas_remaining: 0,
                drawn_aas: vec![],
                drawn_units: vec![mk_types::ids::UnitId::from(UNIT_PEASANTS)],
                drawn_spells: vec![],
                drawn_artifacts: vec![],
                purchased_cards: vec![],
            },
        ));

        let valid = encode_single_action(
            &state,
            0,
            &LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuyUnit {
                    index: 0,
                    mana_color: None,
                },
            },
        );
        assert_eq!(valid.unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
        assert_eq!(valid.scalars[SLOT_HAS_UNIT], 1.0);

        let missing = encode_single_action(
            &state,
            0,
            &LegalAction::ResolveHigherLevelDraft {
                action: mk_types::legal_action::HigherLevelDraftAction::BuyUnit {
                    index: 1,
                    mana_color: None,
                },
            },
        );
        assert_eq!(missing.unit_id, 0);
        assert_eq!(missing.scalars[SLOT_HAS_UNIT], 0.0);
    }

    #[test]
    fn recruit_unit_encodes_bonds_slot_distinctly_even_at_equal_zero_cost() {
        let mut state = create_solo_game(42, Hero::Norowas);
        place_initial_tiles(&mut state);
        let unit = mk_types::ids::UnitId::from(UNIT_PEASANTS);
        let encoded = encode_actions(
            &state,
            0,
            &[
                LegalAction::RecruitUnit {
                    unit_id: unit.clone(),
                    offer_index: 0,
                    influence_cost: 0,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
                LegalAction::RecruitUnit {
                    unit_id: unit,
                    offer_index: 0,
                    influence_cost: 0,
                    use_bonds_of_loyalty: true,
                    discount_reputation_penalty: 0,
                    mana_color: None,
                },
            ],
        );
        assert_eq!(encoded[0].unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
        assert_eq!(encoded[1].unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
        assert_eq!(encoded[0].scalars[SLOT_COST], 0.0);
        assert_eq!(encoded[1].scalars[SLOT_COST], 0.0);
        assert_eq!(encoded[0].scalars[SLOT_HAS_UNIT], 1.0);
        assert_eq!(encoded[1].scalars[SLOT_HAS_UNIT], 1.0);
        assert_eq!(encoded[0].scalars[SLOT_AMOUNT], 0.0);
        assert_eq!(encoded[1].scalars[SLOT_AMOUNT], 1.0);
        assert_ne!(encoded[0].scalars, encoded[1].scalars);
    }

    #[test]
    fn magic_familiars_recruit_draft_and_activate_encode_mana_color_and_token_bonus() {
        use mk_data::units::UNIT_MAGIC_FAMILIARS;
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::{ManaToken, ManaTokenSource, PlayerUnit};

        const MF_INST: &str = "mf_enc_0";

        let mut state = create_solo_game(42, Hero::Norowas);
        place_initial_tiles(&mut state);
        let mf_id = UnitId::from(UNIT_MAGIC_FAMILIARS);

        // 1. RecruitUnit encodes Red vs Blue mana_color distinctly.
        let recruit_enc = encode_actions(
            &state,
            0,
            &[
                LegalAction::RecruitUnit {
                    unit_id: mf_id.clone(),
                    offer_index: 0,
                    influence_cost: 6,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: Some(BasicManaColor::Red),
                },
                LegalAction::RecruitUnit {
                    unit_id: mf_id.clone(),
                    offer_index: 0,
                    influence_cost: 6,
                    use_bonds_of_loyalty: false,
                    discount_reputation_penalty: 0,
                    mana_color: Some(BasicManaColor::Blue),
                },
            ],
        );
        assert_eq!(recruit_enc[0].scalars[SLOT_NUM_MANA], scale(1.0, 5.0));
        assert_ne!(recruit_enc[0].scalars, recruit_enc[1].scalars);

        // 2. HigherLevelDraft BuyUnit encodes Red vs Blue mana_color distinctly.
        state.players[0].pending.active = Some(ActivePending::HigherLevelDraft(
            mk_types::pending::PendingHigherLevelDraft {
                starting_level: 2,
                influence_remaining: 12,
                free_aas_remaining: 0,
                drawn_aas: Vec::new(),
                drawn_units: vec![mf_id.clone()],
                drawn_spells: Vec::new(),
                drawn_artifacts: Vec::new(),
                purchased_cards: Vec::new(),
            },
        ));
        let draft_enc = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveHigherLevelDraft {
                    action: mk_types::legal_action::HigherLevelDraftAction::BuyUnit {
                        index: 0,
                        mana_color: Some(BasicManaColor::Red),
                    },
                },
                LegalAction::ResolveHigherLevelDraft {
                    action: mk_types::legal_action::HigherLevelDraftAction::BuyUnit {
                        index: 0,
                        mana_color: Some(BasicManaColor::Blue),
                    },
                },
            ],
        );
        assert_eq!(draft_enc[0].scalars[SLOT_NUM_MANA], scale(1.0, 5.0));
        assert_ne!(draft_enc[0].scalars, draft_enc[1].scalars);

        // 3. ActivateUnit Attack headline reflects Red token bonus (5) vs Blue token base (3).
        state.players[0].pending.active = None;
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(MF_INST),
            unit_id: mf_id,
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: Some(ManaToken {
                color: ManaColor::Red,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            }),
        });
        let act = LegalAction::ActivateUnit {
            unit_instance_id: UnitInstanceId::from(MF_INST),
            ability_index: 0,
        };
        let red_enc = encode_single_action(&state, 0, &act);
        state.players[0].units[0].mana_token.as_mut().unwrap().color = ManaColor::Blue;
        let blue_enc = encode_single_action(&state, 0, &act);
        assert_eq!(red_enc.scalars[SLOT_ATTACK_VALUE], scale(5.0, 10.0));
        assert_eq!(blue_enc.scalars[SLOT_ATTACK_VALUE], scale(3.0, 10.0));
    }

    #[test]
    fn activate_unit_encodes_ability_index_headline_stats_and_mana() {
        use mk_data::units::{
            UNIT_ALTEM_MAGES, UNIT_FIRE_MAGES, UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST,
            UNIT_ILLUSIONISTS, UNIT_PEASANTS,
        };
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        const U0: &str = "u_peasants";
        const U1: &str = "u_golems";
        const U2: &str = "u_herbalist";
        const U3: &str = "u_illusionists";
        const U4: &str = "u_fire_mages";
        const U5: &str = "u_altem_mages";

        let make_u = |inst: &str, uid: &str, lvl: u8| PlayerUnit {
            instance_id: UnitInstanceId::from(inst),
            unit_id: UnitId::from(uid),
            level: lvl,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        };

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.players[0].units.extend([
            make_u(U0, UNIT_PEASANTS, 1),
            make_u(U1, UNIT_GUARDIAN_GOLEMS, 2),
            make_u(U2, UNIT_HERBALIST, 1),
            make_u(U3, UNIT_ILLUSIONISTS, 2),
            make_u(U4, UNIT_FIRE_MAGES, 3),
            make_u(U5, UNIT_ALTEM_MAGES, 4),
        ]);

        // Peasants: 4 distinct abilities (Attack 2, Block 2, Influence 2, Move 2)
        let peasant_acts: Vec<_> = (0..4)
            .map(|ability_index| {
                encode_single_action(
                    &state,
                    0,
                    &LegalAction::ActivateUnit {
                        unit_instance_id: UnitInstanceId::from(U0),
                        ability_index,
                    },
                )
            })
            .collect();
        for i in 0..4 {
            assert_eq!(peasant_acts[i].unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
            assert_eq!(peasant_acts[i].scalars[SLOT_HAS_UNIT], 1.0);
            assert!((peasant_acts[i].scalars[SLOT_CHOICE_INDEX] - scale(i as f32, 5.0)).abs() < 1e-6);
            for j in (i + 1)..4 {
                assert_ne!(peasant_acts[i].scalars, peasant_acts[j].scalars, "Peasants abilities {i} vs {j} collided");
            }
        }
        assert_eq!(peasant_acts[0].scalars[SLOT_ATTACK_VALUE], scale(2.0, 10.0));
        assert_eq!(peasant_acts[0].scalars[SLOT_COMBAT_TYPE_MELEE], 1.0);
        assert_eq!(peasant_acts[3].scalars[SLOT_MOVE_VALUE], scale(2.0, 10.0));

        // Guardian Golems ability 2 (Block 4 Fire, Red mana) vs ability 3 (Block 4 Ice, Blue mana)
        let golem_red = encode_single_action(
            &state,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from(U1),
                ability_index: 2,
            },
        );
        let golem_blue = encode_single_action(
            &state,
            0,
            &LegalAction::ActivateUnit {
                unit_instance_id: UnitInstanceId::from(U1),
                ability_index: 3,
            },
        );
        assert_eq!(golem_red.scalars[SLOT_NUM_MANA], scale(1.0, 5.0));
        assert_eq!(golem_red.scalars[SLOT_MANA_COLOR_RED], 1.0);
        assert_eq!(golem_red.scalars[SLOT_ELEMENT_FIRE], 1.0);
        assert_eq!(golem_red.scalars[SLOT_AMOUNT], scale(4.0, 10.0));
        assert_eq!(golem_blue.scalars[SLOT_MANA_COLOR_BLUE], 1.0);
        assert_eq!(golem_blue.scalars[SLOT_ELEMENT_ICE], 1.0);

        // GainMana (Herbalist idx 2), GainCrystal (Illusionists idx 2), GainManaAndCrystal (Fire Mages idx 3), GainManaChoose (Altem Mages idx 0)
        let herb = encode_single_action(&state, 0, &LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U2), ability_index: 2 });
        assert_eq!(herb.scalars[SLOT_MANA_COLOR_GREEN], 1.0);
        assert_eq!(herb.scalars[SLOT_AMOUNT], scale(1.0, 10.0));

        let ill = encode_single_action(&state, 0, &LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U3), ability_index: 2 });
        assert_eq!(ill.scalars[SLOT_MANA_COLOR_WHITE], 1.0);
        assert_eq!(ill.scalars[SLOT_AMOUNT], scale(1.0, 10.0));

        let fm = encode_single_action(&state, 0, &LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U4), ability_index: 3 });
        assert_eq!(fm.scalars[SLOT_MANA_COLOR_RED], 1.0);
        assert_eq!(fm.scalars[SLOT_AMOUNT], scale(2.0, 10.0));

        let am = encode_single_action(&state, 0, &LegalAction::ActivateUnit { unit_instance_id: UnitInstanceId::from(U5), ability_index: 0 });
        assert_eq!(am.scalars[SLOT_AMOUNT], scale(2.0, 10.0));
    }

    #[test]
    fn declare_block_and_assign_damage_encode_effective_combat_attack_and_multi_attack() {
        use mk_data::enemies::{ENEMY_FREEZERS, ENEMY_ORC_STONETHROWERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_types::enums::{CombatPhase, Faction, RoundPhase, UnitState};
        use mk_types::ids::{EnemyTokenId, UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        const U_INST: &str = "unit_blk_0";

        // 1. Multi-attack Elementalist Leader level 9: [Ice 4, Fire 4, ColdFire 4] + Elusive (3/6) + Swift
        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        execute_enter_combat_entries(
            &mut state,
            0,
            &[CombatEnemyEntry::faction_leader(Faction::Elementalist, 9, None, true)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let leader_iid = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();

        let blk0 = encode_single_action(
            &state,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: leader_iid.clone(),
                attack_index: 0,
            },
        );
        let blk1 = encode_single_action(
            &state,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: leader_iid,
                attack_index: 1,
            },
        );
        assert_ne!(blk0.scalars, blk1.scalars, "DeclareBlock must distinguish attack_index 0 vs 1");
        assert_eq!(blk0.scalars[SLOT_CHOICE_INDEX], 0.0);
        assert_eq!(blk1.scalars[SLOT_CHOICE_INDEX], scale(1.0, 5.0));
        assert_eq!(blk0.scalars[SLOT_ELEMENT_ICE], 1.0);
        assert_eq!(blk1.scalars[SLOT_ELEMENT_FIRE], 1.0);
        assert_eq!(blk0.scalars[SLOT_REQUIRED_BLOCK], scale(8.0, 20.0), "Swift 2x required block = 8");
        assert_eq!(blk0.scalars[SLOT_ENEMY_ARMOR], scale(6.0, 20.0), "Elusive effective armor = 6");

        // 2. Blue City + Cumbersome modifiers in DeclareBlock and AssignDamageToHero/Unit.
        let mut mod_state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut mod_state);
        mod_state.round_phase = RoundPhase::PlayerTurns;
        mod_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(U_INST),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        let frz_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_FREEZERS, 1));
        let st_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_STONETHROWERS, 1));
        execute_enter_combat_entries(
            &mut mod_state,
            0,
            &[
                CombatEnemyEntry::encounter_only(frz_tok, true),
                CombatEnemyEntry::encounter_only(st_tok, true),
            ],
            false,
            None,
            EnterCombatOptions {
                city_color: Some(BasicManaColor::Blue),
                ..EnterCombatOptions::default()
            },
        )
        .unwrap();
        let combat = mod_state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Block;
        let frz_iid = combat.enemies[0].instance_id.clone();
        let st_iid = combat.enemies[1].instance_id.clone();
        combat
            .cumbersome_attack_reductions
            .entry(st_iid.as_str().to_string())
            .or_default()
            .insert(0, 2);

        // Blue city: Freezers Ice attack 3 -> 5, Swift -> req_block = 10.
        let blk_frz = encode_single_action(
            &mod_state,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: frz_iid,
                attack_index: 0,
            },
        );
        assert_eq!(blk_frz.scalars[SLOT_ENEMY_ATTACK], scale(5.0, 10.0));
        assert_eq!(blk_frz.scalars[SLOT_REQUIRED_BLOCK], scale(10.0, 20.0));
        assert_eq!(blk_frz.scalars[SLOT_ELEMENT_ICE], 1.0);

        // Cumbersome -2 on Orc Stonethrowers (7 -> 5).
        let blk_st = encode_single_action(
            &mod_state,
            0,
            &LegalAction::DeclareBlock {
                enemy_instance_id: st_iid,
                attack_index: 0,
            },
        );
        assert_eq!(blk_st.scalars[SLOT_ENEMY_ATTACK], scale(5.0, 10.0));
        assert_eq!(blk_st.scalars[SLOT_REQUIRED_BLOCK], scale(5.0, 20.0));

        // AssignDamageToHero / AssignDamageToUnit encode enemy_id, element, remaining_damage, armor, unit_id.
        let dmg_hero_0 = encode_single_action(
            &mod_state,
            0,
            &LegalAction::AssignDamageToHero {
                enemy_index: 0,
                attack_index: 0,
            },
        );
        let dmg_hero_1 = encode_single_action(
            &mod_state,
            0,
            &LegalAction::AssignDamageToHero {
                enemy_index: 1,
                attack_index: 0,
            },
        );
        let dmg_unit_0 = encode_single_action(
            &mod_state,
            0,
            &LegalAction::AssignDamageToUnit {
                enemy_index: 0,
                attack_index: 0,
                unit_instance_id: UnitInstanceId::from(U_INST),
            },
        );
        assert_eq!(dmg_hero_0.enemy_id, ENEMY_VOCAB.encode(ENEMY_FREEZERS));
        assert_eq!(dmg_hero_0.scalars[SLOT_ELEMENT_ICE], 1.0);
        assert_eq!(dmg_hero_0.scalars[SLOT_AMOUNT], scale(5.0, 10.0));
        assert_eq!(dmg_hero_0.scalars[SLOT_ENEMY_ARMOR], scale(7.0, 20.0));
        assert_eq!(dmg_hero_1.enemy_id, ENEMY_VOCAB.encode(ENEMY_ORC_STONETHROWERS));
        assert_ne!(dmg_hero_0.enemy_id, dmg_hero_1.enemy_id);
        assert_eq!(dmg_unit_0.enemy_id, ENEMY_VOCAB.encode(ENEMY_FREEZERS));
        assert_eq!(dmg_unit_0.unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
        assert_eq!(dmg_unit_0.scalars[SLOT_HAS_UNIT], 1.0);
        assert_eq!(dmg_unit_0.scalars[SLOT_AMOUNT], scale(5.0, 10.0));
    }

    #[test]
    fn explore_encodes_relative_coords_and_effective_cost() {
        use mk_types::hex::HexCoord;

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.players[0].position = Some(HexCoord::new(3, -2));

        let exp = encode_single_action(
            &state,
            0,
            &LegalAction::Explore {
                target_center: HexCoord::new(5, -3),
            },
        );
        assert!((exp.scalars[SLOT_TARGET_DQ] - scale(2.0, 10.0)).abs() < 1e-6);
        assert!((exp.scalars[SLOT_TARGET_DR] - scale(-1.0, 10.0)).abs() < 1e-6);
        assert!((exp.scalars[SLOT_COST] - scale(2.0, 10.0)).abs() < 1e-6);

        // FreeExplore pending sets SLOT_COST = 0.0
        state.players[0].pending.active = Some(ActivePending::FreeExplore { remaining: 1 });
        let free_exp = encode_single_action(
            &state,
            0,
            &LegalAction::Explore {
                target_center: HexCoord::new(5, -3),
            },
        );
        assert_eq!(free_exp.scalars[SLOT_COST], 0.0);
    }

    #[test]
    fn subset_select_and_confirm_cover_all_five_kinds() {
        use mk_data::cards::CARD_WOUND;
        use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_MINOTAUR};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_types::enums::{CombatPhase, RoundPhase};
        use mk_types::ids::{EnemyTokenId, SourceDieId};
        use mk_types::pending::{SubsetSelectionKind, SubsetSelectionState};
        use mk_types::state::SourceDie;

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_RAGE),
        ];

        // 1. Rethink
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::Rethink,
            pool_size: 3,
            max_selections: 3,
            min_selections: 0,
            selected: vec![0, 2],
        }));
        let r0 = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 0 });
        let r2 = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 2 });
        assert_eq!(r0.card_id, CARD_VOCAB.encode(CARD_MARCH));
        assert_eq!(r2.card_id, CARD_VOCAB.encode(CARD_RAGE));
        assert_eq!(r0.scalars[SLOT_HAS_CARD], 1.0);
        let confirm = encode_single_action(&state, 0, &LegalAction::SubsetConfirm);
        assert_eq!(confirm.scalars[SLOT_IS_END], 1.0);
        assert_eq!(confirm.scalars[SLOT_AMOUNT], scale(2.0, 5.0));

        // 2. MidnightMeditation
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::MidnightMeditation,
            pool_size: 3,
            max_selections: 5,
            min_selections: 0,
            selected: vec![],
        }));
        let mm = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 2 });
        assert_eq!(mm.card_id, CARD_VOCAB.encode(CARD_RAGE));
        assert_eq!(mm.scalars[SLOT_HAS_CARD], 1.0);

        // 3. RestWoundDiscard
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::RestWoundDiscard {
                wound_hand_indices: vec![1],
            },
            pool_size: 1,
            max_selections: 1,
            min_selections: 0,
            selected: vec![],
        }));
        let rw = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 0 });
        assert_eq!(rw.card_id, CARD_VOCAB.encode(CARD_WOUND));
        assert_eq!(rw.scalars[SLOT_HAS_CARD], 1.0);

        // 3b. DiscardCardsForAttack
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::DiscardCardsForAttack {
                eligible_hand_indices: vec![0, 2],
                attack_per_card: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
                source_card_id: None,
            },
            pool_size: 2,
            max_selections: 2,
            min_selections: 0,
            selected: vec![],
        }));
        let dc = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 1 });
        assert_eq!(dc.card_id, CARD_VOCAB.encode(CARD_RAGE));
        assert_eq!(dc.scalars[SLOT_HAS_CARD], 1.0);

        // 4. ManaSearch
        const D0: &str = "ms_die_0";
        const D1: &str = "ms_die_1";
        state.source.dice = vec![
            SourceDie { id: SourceDieId::from(D0), color: ManaColor::Red, is_depleted: false, taken_by_player_id: None },
            SourceDie { id: SourceDieId::from(D1), color: ManaColor::Blue, is_depleted: false, taken_by_player_id: None },
        ];
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::ManaSearch {
                rerollable_die_indices: vec![0, 1],
            },
            pool_size: 2,
            max_selections: 2,
            min_selections: 1,
            selected: vec![],
        }));
        let ms0 = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 0 });
        let ms1 = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 1 });
        assert_eq!(ms0.scalars[SLOT_MANA_COLOR_RED], 1.0);
        assert_eq!(ms1.scalars[SLOT_MANA_COLOR_BLUE], 1.0);

        // 5. AttackTargets (pending + lazy combat)
        state.players[0].pending.active = None;
        let d_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
        let m_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1));
        execute_enter_combat_entries(
            &mut state,
            0,
            &[
                CombatEnemyEntry::encounter_only(d_tok, false),
                CombatEnemyEntry::encounter_only(m_tok, false),
            ],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let lazy0 = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 0 });
        assert_eq!(lazy0.enemy_id, ENEMY_VOCAB.encode(ENEMY_DIGGERS));
        assert_eq!(lazy0.target_enemy_ids, vec![ENEMY_VOCAB.encode(ENEMY_DIGGERS)]);
        assert_eq!(lazy0.scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
        assert_eq!(lazy0.scalars[SLOT_COMBAT_TYPE_MELEE], 1.0);
        assert_eq!(lazy0.scalars[SLOT_ENEMY_ARMOR], scale(3.0, 20.0));

        let eligible_iids = state
            .combat
            .as_ref()
            .unwrap()
            .enemies
            .iter()
            .map(|e| e.instance_id.clone())
            .collect();
        state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
            kind: SubsetSelectionKind::AttackTargets {
                attack_type: CombatType::Melee,
                eligible_instance_ids: eligible_iids,
            },
            pool_size: 2,
            max_selections: 2,
            min_selections: 1,
            selected: vec![1],
        }));
        let pending1 = encode_single_action(&state, 0, &LegalAction::SubsetSelect { index: 1 });
        assert_eq!(pending1.enemy_id, ENEMY_VOCAB.encode(ENEMY_MINOTAUR));
        assert_eq!(pending1.scalars[SLOT_HAS_ENEMY_TARGET], 1.0);
        assert_eq!(pending1.scalars[SLOT_COMBAT_TYPE_MELEE], 1.0);
        assert_eq!(pending1.scalars[SLOT_ENEMY_ARMOR], scale(5.0, 20.0));
    }

    #[test]
    fn buy_spell_select_reward_and_assign_banner_encode_full_payloads() {
        use mk_data::cards::{CARD_BANNER_OF_GLORY, CARD_FIREBALL};
        use mk_data::units::{UNIT_FORESTERS, UNIT_PEASANTS};
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        const U0: &str = "b_unit_0";
        const U1: &str = "b_unit_1";

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.players[0].units.extend([
            PlayerUnit {
                instance_id: UnitInstanceId::from(U0),
                unit_id: UnitId::from(UNIT_PEASANTS),
                level: 1,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            },
            PlayerUnit {
                instance_id: UnitInstanceId::from(U1),
                unit_id: UnitId::from(UNIT_FORESTERS),
                level: 1,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            },
        ]);

        // BuySpell encodes mana_color + SPELL_PURCHASE_COST
        let buy_red = encode_single_action(
            &state,
            0,
            &LegalAction::BuySpell {
                card_id: CardId::from(CARD_FIREBALL),
                offer_index: 0,
                mana_color: BasicManaColor::Red,
            },
        );
        assert_eq!(buy_red.scalars[SLOT_NUM_MANA], scale(1.0, 5.0));
        assert_eq!(buy_red.scalars[SLOT_MANA_COLOR_RED], 1.0);
        assert_eq!(buy_red.scalars[SLOT_COST], scale(mk_data::sites::SPELL_PURCHASE_COST as f32, 10.0));

        // SelectReward with SiteReward::Unit uses unit_id + SLOT_HAS_UNIT (not <UNK> card_id)
        let rew_unit = encode_single_action(
            &state,
            0,
            &LegalAction::SelectReward {
                card_id: CardId::from(UNIT_PEASANTS),
                reward_index: 1,
                unit_id: Some(UnitId::from(UNIT_PEASANTS)),
            },
        );
        assert_eq!(rew_unit.unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
        assert_eq!(rew_unit.card_id, 0);
        assert_eq!(rew_unit.scalars[SLOT_HAS_UNIT], 1.0);
        assert_eq!(rew_unit.scalars[SLOT_HAS_CARD], 0.0);
        assert_eq!(rew_unit.scalars[SLOT_CHOICE_INDEX], scale(1.0, 5.0));

        // AssignBanner encodes unit_id + SLOT_HAS_UNIT + unit_idx
        let b0 = encode_single_action(
            &state,
            0,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_GLORY),
                unit_instance_id: UnitInstanceId::from(U0),
            },
        );
        let b1 = encode_single_action(
            &state,
            0,
            &LegalAction::AssignBanner {
                hand_index: 0,
                card_id: CardId::from(CARD_BANNER_OF_GLORY),
                unit_instance_id: UnitInstanceId::from(U1),
            },
        );
        assert_eq!(b0.unit_id, UNIT_VOCAB.encode(UNIT_PEASANTS));
        assert_eq!(b1.unit_id, UNIT_VOCAB.encode(UNIT_FORESTERS));
        assert_eq!(b0.scalars[SLOT_HAS_UNIT], 1.0);
        assert_eq!(b0.scalars[SLOT_CHOICE_INDEX], 0.0);
        assert_eq!(b1.scalars[SLOT_CHOICE_INDEX], scale(1.0, 5.0));
    }

    #[test]
    fn extract_headline_values_routes_fame_card_boost_and_pure_magic_to_other_val() {
        use mk_data::cards::{CARD_CONCENTRATION, CARD_PURE_MAGIC};

        // Concentration powered = CardBoost { bonus: 2 }
        let conc_s = scalars_for(&LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        });
        assert_eq!(conc_s[SLOT_AMOUNT], scale(2.0, 10.0), "CardBoost sets SLOT_AMOUNT");
        assert_eq!(conc_s[SLOT_ATTACK_VALUE], 0.0, "CardBoost must NOT write SLOT_ATTACK_VALUE");

        // Pure Magic basic = PureMagic { amount: 4 }, powered = PureMagic { amount: 7 }
        let pm_basic = scalars_for(&LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
        });
        assert_eq!(pm_basic[SLOT_AMOUNT], scale(4.0, 10.0), "PureMagic basic sets SLOT_AMOUNT=4/10");
        assert_eq!(pm_basic[SLOT_MOVE_VALUE], 0.0, "PureMagic basic must NOT write SLOT_MOVE_VALUE");

        let pm_powered = scalars_for(&LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_PURE_MAGIC),
            mana_color: Some(BasicManaColor::Blue),
        });
        assert_eq!(pm_powered[SLOT_AMOUNT], scale(7.0, 10.0), "PureMagic powered sets SLOT_AMOUNT=7/10");
        assert_eq!(pm_powered[SLOT_MOVE_VALUE], 0.0, "PureMagic powered must NOT write SLOT_MOVE_VALUE");

        // GainFame routes to other_val, NOT heal_val
        let fame_h = extract_headline_values(&CardEffect::GainFame { amount: 3 });
        assert_eq!(fame_h.heal_val, 0, "GainFame must NOT pollute heal_val");
        let mut s = vec![0.0f32; ACTION_SCALAR_DIM];
        apply_headline_scalars(&mut s, &fame_h);
        assert_eq!(s[SLOT_AMOUNT], scale(3.0, 10.0));
        assert_eq!(s[SLOT_ATTACK_VALUE], 0.0);
        assert_eq!(s[SLOT_MOVE_VALUE], 0.0);
    }

    /// Quantized signature matching `audit_encodings.py` (`round(x, 4)` on scalars).
    fn action_sig(af: &ActionFeatures) -> (u16, u16, u16, u16, u16, u16, Vec<i32>) {
        (
            af.action_type_id,
            af.source_id,
            af.card_id,
            af.unit_id,
            af.enemy_id,
            af.skill_id,
            af.scalars.iter().map(|&x| (x * 10_000.0).round() as i32).collect(),
        )
    }

    fn assert_all_distinct(label: &str, encoded: &[ActionFeatures]) {
        for i in 0..encoded.len() {
            for j in (i + 1)..encoded.len() {
                assert_ne!(
                    action_sig(&encoded[i]),
                    action_sig(&encoded[j]),
                    "{label}: actions {i} and {j} produced identical encodings"
                );
            }
        }
    }

    #[test]
    fn zero_collision_across_all_catch_all_variants_and_dual_parameter_actions() {
        use mk_data::cards::{CARD_FIREBALL, CARD_ICE_BOLT, CARD_SWIFTNESS};
        use mk_data::faction_tokens::ALL_FACTION_TOKENS;
        use mk_data::skills::{SKILL_ARYTHEA_DARK_PATHS, SKILL_TOVAK_RESISTANCE_BREAK};
        use mk_data::units::{
            HEROES_ASSAULT_INFLUENCE_COST, THUGS_DAMAGE_INFLUENCE_COST, UNIT_FORESTERS,
            UNIT_PEASANTS, UNIT_THUGS,
        };
        use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
        use mk_types::enums::{
            CombatPhase, Faction, MazePath, PvpCombatPhase, PvpDefenderAttendance, PvpSubPhase,
            RoundPhase, SiteType, Terrain, TileId, UnitState,
        };
        use mk_types::hex::HexCoord;
        use mk_types::ids::{
            CombatInstanceId, FactionTokenId, ModifierId, RuinsTokenId, SkillId, UnitId,
            UnitInstanceId,
        };
        use mk_types::legal_action::ManaSourceInfo;
        use mk_types::modifier::{
            ActiveModifier, CombatValueType, ModifierDuration, ModifierEffect, ModifierScope,
            ModifierSource,
        };
        use mk_types::pending::{
            BookOfWisdomPhase, EffectMode, PendingBookOfWisdom, PendingCircletOfProficiency,
            PendingTomeOfAllSpells, PendingTraining, TomeOfAllSpellsPhase,
        };
        use mk_types::state::{
            HexState, PlayerUnit, PvpCombatState, RuinsToken, Site,
            VolkareCoopDistributionEntry, VolkareMovementMode,
        };

        const U0: &str = "ca_u0";
        const U1: &str = "ca_u1";
        const OPP_U0: &str = "opp_u0";
        const OPP_U1: &str = "opp_u1";
        const ALTAR_RED: &str = "altar_red";
        const MOD_M2A: &str = "mod_m2a";
        const MOD_M2R: &str = "mod_m2r";
        const MOD_I2B: &str = "mod_i2b";
        const MOD_I2BF: &str = "mod_i2bf";

        let make_u = |inst: &str, uid: &str, lvl: u8| PlayerUnit {
            instance_id: UnitInstanceId::from(inst),
            unit_id: UnitId::from(uid),
            level: lvl,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        };

        let mut state = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut state);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        state.players[0].units.extend([
            make_u(U0, UNIT_THUGS, 1),
            make_u(U1, UNIT_THUGS, 2),
        ]);

        // 1. EnterMazePath
        let maze = encode_actions(
            &state,
            0,
            &[
                LegalAction::EnterMazePath { path: MazePath::Short },
                LegalAction::EnterMazePath { path: MazePath::Medium },
                LegalAction::EnterMazePath { path: MazePath::Long },
            ],
        );
        assert_all_distinct("EnterMazePath", &maze);
        assert_eq!(maze[0].scalars[SLOT_COST], scale(2.0, 10.0));
        assert_eq!(maze[2].scalars[SLOT_COST], scale(6.0, 10.0));

        // 2. ResolveTraining (SelectCard + SelectFromOffer)
        state.players[0].pending.active = Some(ActivePending::Training(PendingTraining {
            source_card_id: CardId::from(CARD_MARCH),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectCard,
            thrown_card_color: None,
            available_offer_cards: [CardId::from(CARD_ICE_BOLT), CardId::from(CARD_SWIFTNESS)]
                .into_iter()
                .collect(),
        }));
        let tr_hand = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveTraining { selection_index: 0 },
                LegalAction::ResolveTraining { selection_index: 1 },
            ],
        );
        assert_all_distinct("ResolveTraining SelectCard", &tr_hand);
        assert_eq!(tr_hand[0].card_id, CARD_VOCAB.encode(CARD_MARCH));
        assert_eq!(tr_hand[1].card_id, CARD_VOCAB.encode(CARD_RAGE));

        state.players[0].pending.active = Some(ActivePending::Training(PendingTraining {
            source_card_id: CardId::from(CARD_MARCH),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectFromOffer,
            thrown_card_color: None,
            available_offer_cards: [CardId::from(CARD_ICE_BOLT), CardId::from(CARD_SWIFTNESS)]
                .into_iter()
                .collect(),
        }));
        let tr_offer = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveTraining { selection_index: 0 },
                LegalAction::ResolveTraining { selection_index: 1 },
            ],
        );
        assert_all_distinct("ResolveTraining SelectFromOffer", &tr_offer);
        assert_eq!(tr_offer[0].card_id, CARD_VOCAB.encode(CARD_ICE_BOLT));
        assert_eq!(tr_offer[1].card_id, CARD_VOCAB.encode(CARD_SWIFTNESS));

        // 3. ResolveBookOfWisdom
        state.players[0].pending.active = Some(ActivePending::BookOfWisdom(PendingBookOfWisdom {
            source_card_id: CardId::from(CARD_MARCH),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectFromOffer,
            thrown_card_color: None,
            available_offer_cards: [CardId::from(CARD_ICE_BOLT), CardId::from(CARD_SWIFTNESS)]
                .into_iter()
                .collect(),
        }));
        let bow = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveBookOfWisdom { selection_index: 0 },
                LegalAction::ResolveBookOfWisdom { selection_index: 1 },
            ],
        );
        assert_all_distinct("ResolveBookOfWisdom", &bow);
        assert_eq!(bow[0].card_id, CARD_VOCAB.encode(CARD_ICE_BOLT));

        // 4. ResolveTomeOfAllSpells
        state.players[0].pending.active =
            Some(ActivePending::TomeOfAllSpells(PendingTomeOfAllSpells {
                source_card_id: CardId::from(CARD_MARCH),
                mode: EffectMode::Basic,
                phase: TomeOfAllSpellsPhase::SelectSpell,
                discarded_color: None,
                available_spells: vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_ICE_BOLT)],
            }));
        let tome = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
                LegalAction::ResolveTomeOfAllSpells { selection_index: 1 },
            ],
        );
        assert_all_distinct("ResolveTomeOfAllSpells", &tome);
        assert_eq!(tome[0].card_id, CARD_VOCAB.encode(CARD_FIREBALL));

        // 5. ResolveCircletOfProficiency
        state.players[0].pending.active =
            Some(ActivePending::CircletOfProficiency(PendingCircletOfProficiency {
                mode: EffectMode::Basic,
                available_skills: vec![
                    SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
                    SkillId::from(SKILL_TOVAK_RESISTANCE_BREAK),
                ],
            }));
        let circlet = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
                LegalAction::ResolveCircletOfProficiency { selection_index: 1 },
            ],
        );
        assert_all_distinct("ResolveCircletOfProficiency", &circlet);
        assert_eq!(circlet[0].skill_id, SKILL_VOCAB.encode(SKILL_ARYTHEA_DARK_PATHS));
        assert_eq!(circlet[1].skill_id, SKILL_VOCAB.encode(SKILL_TOVAK_RESISTANCE_BREAK));

        // 6. ResolveCrystalRollColor
        let crys = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Red },
                LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Blue },
                LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Green },
                LegalAction::ResolveCrystalRollColor { color: BasicManaColor::White },
            ],
        );
        assert_all_distinct("ResolveCrystalRollColor", &crys);

        // 7. ResolveHexCostReduction
        let h1 = HexCoord::new(1, 0);
        let h2 = HexCoord::new(0, -1);
        let hex_red = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveHexCostReduction { coordinate: h1 },
                LegalAction::ResolveHexCostReduction { coordinate: h2 },
            ],
        );
        assert_all_distinct("ResolveHexCostReduction", &hex_red);
        assert_eq!(hex_red[0].scalars[SLOT_TARGET_DQ], scale(1.0, 10.0));

        // 8. ResolveTerrainCostReduction (Desert vs Wasteland — same terrain_difficulty 0.5!)
        let terr = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveTerrainCostReduction { terrain: Terrain::Desert },
                LegalAction::ResolveTerrainCostReduction { terrain: Terrain::Wasteland },
            ],
        );
        assert_all_distinct("ResolveTerrainCostReduction Desert vs Wasteland", &terr);
        assert_eq!(terr[0].scalars[SLOT_MOVE_TERRAIN_DIFFICULTY], 0.5);
        assert_eq!(terr[1].scalars[SLOT_MOVE_TERRAIN_DIFFICULTY], 0.5);

        // 9. ConvertMoveToAttack & ConvertInfluenceToBlock
        let pid = state.players[0].id.clone();
        state.active_modifiers.extend([
            ActiveModifier {
                id: ModifierId::from(MOD_M2A),
                source: ModifierSource::Card { card_id: CardId::from(CARD_MARCH), player_id: pid.clone() },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::MoveToAttackConversion { cost_per_point: 1, attack_type: CombatValueType::Attack },
                created_at_round: 1,
                created_by_player_id: pid.clone(),
            },
            ActiveModifier {
                id: ModifierId::from(MOD_M2R),
                source: ModifierSource::Card { card_id: CardId::from(CARD_MARCH), player_id: pid.clone() },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::MoveToAttackConversion { cost_per_point: 2, attack_type: CombatValueType::Ranged },
                created_at_round: 1,
                created_by_player_id: pid.clone(),
            },
            ActiveModifier {
                id: ModifierId::from(MOD_I2B),
                source: ModifierSource::Card { card_id: CardId::from(CARD_MARCH), player_id: pid.clone() },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::InfluenceToBlockConversion { cost_per_point: 2, element: None },
                created_at_round: 1,
                created_by_player_id: pid.clone(),
            },
            ActiveModifier {
                id: ModifierId::from(MOD_I2BF),
                source: ModifierSource::Card { card_id: CardId::from(CARD_MARCH), player_id: pid.clone() },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
                effect: ModifierEffect::InfluenceToBlockConversion { cost_per_point: 1, element: Some(Element::Fire) },
                created_at_round: 1,
                created_by_player_id: pid,
            },
        ]);
        let m2a = encode_actions(
            &state,
            0,
            &[
                LegalAction::ConvertMoveToAttack { move_points: 2, attack_type: CombatValueType::Attack },
                LegalAction::ConvertMoveToAttack { move_points: 2, attack_type: CombatValueType::Ranged },
                LegalAction::ConvertMoveToAttack { move_points: 4, attack_type: CombatValueType::Ranged },
            ],
        );
        assert_all_distinct("ConvertMoveToAttack", &m2a);
        assert_eq!(m2a[0].scalars[SLOT_ATTACK_VALUE], scale(2.0, 10.0));
        assert_eq!(m2a[1].scalars[SLOT_ATTACK_VALUE], scale(1.0, 10.0));
        assert_eq!(m2a[1].scalars[SLOT_COMBAT_TYPE_RANGED], 1.0);

        let i2b = encode_actions(
            &state,
            0,
            &[
                LegalAction::ConvertInfluenceToBlock { influence_points: 2, element: None },
                LegalAction::ConvertInfluenceToBlock { influence_points: 2, element: Some(Element::Fire) },
                LegalAction::ConvertInfluenceToBlock { influence_points: 4, element: None },
            ],
        );
        assert_all_distinct("ConvertInfluenceToBlock", &i2b);
        assert_eq!(i2b[0].scalars[SLOT_AMOUNT], scale(1.0, 10.0));
        assert_eq!(i2b[0].scalars[SLOT_ELEMENT_PHYSICAL], 1.0);
        assert_eq!(i2b[1].scalars[SLOT_AMOUNT], scale(2.0, 10.0));
        assert_eq!(i2b[1].scalars[SLOT_ELEMENT_FIRE], 1.0);

        // 10. AltarTribute
        let pos = state.players[0].position.unwrap();
        let hex = state.map.hexes.get_mut(&pos.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::AncientRuins,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.ruins_token = Some(RuinsToken {
            token_id: RuinsTokenId::from(ALTAR_RED),
            is_revealed: true,
        });
        let altar_act = encode_single_action(
            &state,
            0,
            &LegalAction::AltarTribute {
                mana_sources: vec![
                    ManaSourceInfo { source_type: ManaSourceType::Token, color: ManaColor::Red, die_id: None },
                    ManaSourceInfo { source_type: ManaSourceType::Crystal, color: ManaColor::Red, die_id: None },
                    ManaSourceInfo { source_type: ManaSourceType::Die, color: ManaColor::Gold, die_id: None },
                ],
            },
        );
        assert_eq!(altar_act.scalars[SLOT_NUM_MANA], scale(3.0, 5.0));
        assert_eq!(altar_act.scalars[SLOT_MANA_COLOR_RED], 1.0);
        assert_eq!(altar_act.scalars[SLOT_MANA_COLOR_GOLD], 1.0);
        assert_eq!(altar_act.scalars[SLOT_AMOUNT], scale(7.0, 10.0));

        // 11. UseBannerCourage & PayThugsDamageInfluence & PayHeroesAssaultInfluence
        let courage = encode_actions(
            &state,
            0,
            &[
                LegalAction::UseBannerCourage { unit_instance_id: UnitInstanceId::from(U0) },
                LegalAction::UseBannerCourage { unit_instance_id: UnitInstanceId::from(U1) },
            ],
        );
        assert_all_distinct("UseBannerCourage", &courage);
        let thugs = encode_actions(
            &state,
            0,
            &[
                LegalAction::PayThugsDamageInfluence { unit_instance_id: UnitInstanceId::from(U0) },
                LegalAction::PayThugsDamageInfluence { unit_instance_id: UnitInstanceId::from(U1) },
            ],
        );
        assert_all_distinct("PayThugsDamageInfluence", &thugs);
        assert_eq!(thugs[0].scalars[SLOT_COST], scale(THUGS_DAMAGE_INFLUENCE_COST as f32, 10.0));
        let heroes_pay = encode_single_action(&state, 0, &LegalAction::PayHeroesAssaultInfluence);
        assert_eq!(heroes_pay.scalars[SLOT_COST], scale(HEROES_ASSAULT_INFLUENCE_COST as f32, 10.0));

        // 12. UseBannerFear PvE multi-attack (attack_index 0 vs 1) AND PvP fallback
        let mut pve_fear = create_solo_game(42, Hero::Arythea);
        place_initial_tiles(&mut pve_fear);
        pve_fear.round_phase = RoundPhase::PlayerTurns;
        pve_fear.players[0].units.push(make_u(U0, UNIT_PEASANTS, 1));
        execute_enter_combat_entries(
            &mut pve_fear,
            0,
            &[CombatEnemyEntry::faction_leader(Faction::Elementalist, 9, None, true)],
            false,
            None,
            EnterCombatOptions::default(),
        )
        .unwrap();
        pve_fear.combat.as_mut().unwrap().phase = CombatPhase::Block;
        let ldr_iid = pve_fear.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        let fear_pve = encode_actions(
            &pve_fear,
            0,
            &[
                LegalAction::UseBannerFear {
                    unit_instance_id: UnitInstanceId::from(U0),
                    enemy_instance_id: ldr_iid.clone(),
                    attack_index: 0,
                },
                LegalAction::UseBannerFear {
                    unit_instance_id: UnitInstanceId::from(U0),
                    enemy_instance_id: ldr_iid,
                    attack_index: 1,
                },
            ],
        );
        assert_all_distinct("UseBannerFear PvE multi-attack", &fear_pve);
        assert_eq!(fear_pve[0].scalars[SLOT_ELEMENT_ICE], 1.0);
        assert_eq!(fear_pve[1].scalars[SLOT_ELEMENT_FIRE], 1.0);

        // PvP UseBannerFear distinguishes opponent unit 0 vs 1
        let mut pvp_fear = mk_engine::setup::create_multiplayer_game(
            1,
            &[Hero::Arythea, Hero::Tovak],
            mk_data::scenarios::full_conquest_2p(),
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut pvp_fear);
        pvp_fear.players[0].units.push(make_u(U0, UNIT_PEASANTS, 1));
        pvp_fear.players[1].units.extend([
            make_u(OPP_U0, UNIT_PEASANTS, 1),
            make_u(OPP_U1, UNIT_PEASANTS, 1),
        ]);
        pvp_fear.pvp_combat = Some(Box::new(PvpCombatState {
            aggressor_id: pvp_fear.players[1].id.clone(),
            aggressor_idx: 1,
            defender_id: pvp_fear.players[0].id.clone(),
            defender_idx: 0,
            combat_hex_coord: HexCoord::new(0, 0),
            aggressor_origin: Some(HexCoord::new(1, 0)),
            is_at_fortified_site: false,
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Block,
            current_attacker_id: Some(pvp_fear.players[1].id.clone()),
            defender_attendance: Some(PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: vec![],
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: vec![],
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));
        let fear_pvp = encode_actions(
            &pvp_fear,
            0,
            &[
                LegalAction::UseBannerFear {
                    unit_instance_id: UnitInstanceId::from(U0),
                    enemy_instance_id: CombatInstanceId::from(OPP_U0),
                    attack_index: 0,
                },
                LegalAction::UseBannerFear {
                    unit_instance_id: UnitInstanceId::from(U0),
                    enemy_instance_id: CombatInstanceId::from(OPP_U1),
                    attack_index: 0,
                },
            ],
        );
        assert_all_distinct("UseBannerFear PvP opponent units", &fear_pvp);

        // 13. ResolveUnitMaintenance: (Red, Blue) vs (Blue, Red) vs disband
        let maint = encode_actions(
            &state,
            0,
            &[
                LegalAction::ResolveUnitMaintenance {
                    unit_instance_id: UnitInstanceId::from(U0),
                    keep_unit: false,
                    crystal_color: None,
                    new_mana_token_color: None,
                },
                LegalAction::ResolveUnitMaintenance {
                    unit_instance_id: UnitInstanceId::from(U0),
                    keep_unit: true,
                    crystal_color: Some(BasicManaColor::Red),
                    new_mana_token_color: Some(BasicManaColor::Blue),
                },
                LegalAction::ResolveUnitMaintenance {
                    unit_instance_id: UnitInstanceId::from(U0),
                    keep_unit: true,
                    crystal_color: Some(BasicManaColor::Blue),
                    new_mana_token_color: Some(BasicManaColor::Red),
                },
            ],
        );
        assert_all_distinct("ResolveUnitMaintenance", &maint);

        // 14. DisbandUnitForReward (2x2 matrix)
        let disband = encode_actions(
            &state,
            0,
            &[
                LegalAction::DisbandUnitForReward {
                    unit_instance_id: UnitInstanceId::from(U0),
                    reward_unit_id: UnitId::from(UNIT_PEASANTS),
                },
                LegalAction::DisbandUnitForReward {
                    unit_instance_id: UnitInstanceId::from(U0),
                    reward_unit_id: UnitId::from(UNIT_FORESTERS),
                },
                LegalAction::DisbandUnitForReward {
                    unit_instance_id: UnitInstanceId::from(U1),
                    reward_unit_id: UnitId::from(UNIT_PEASANTS),
                },
                LegalAction::DisbandUnitForReward {
                    unit_instance_id: UnitInstanceId::from(U1),
                    reward_unit_id: UnitId::from(UNIT_FORESTERS),
                },
            ],
        );
        assert_all_distinct("DisbandUnitForReward 2x2", &disband);

        // 15. UseFactionToken & DiscardFactionTokenForBonus (all 12 tokens distinct)
        let use_tokens: Vec<_> = ALL_FACTION_TOKENS
            .iter()
            .map(|def| LegalAction::UseFactionToken { token_id: FactionTokenId::from(def.id) })
            .collect();
        assert_all_distinct("UseFactionToken all 12", &encode_actions(&state, 0, &use_tokens));

        let discard_tokens: Vec<_> = ALL_FACTION_TOKENS
            .iter()
            .map(|def| LegalAction::DiscardFactionTokenForBonus {
                token_id: FactionTokenId::from(def.id),
                bonus: FactionTokenDiscardBonus::Fame,
            })
            .collect();
        assert_all_distinct("DiscardFactionTokenForBonus all 12", &encode_actions(&state, 0, &discard_tokens));

        // 16. PickAuctionHero (all 7 distinct) & BidHeroAuction
        let heroes = encode_actions(
            &state,
            0,
            &[
                LegalAction::PickAuctionHero { hero: Hero::Arythea },
                LegalAction::PickAuctionHero { hero: Hero::Tovak },
                LegalAction::PickAuctionHero { hero: Hero::Goldyx },
                LegalAction::PickAuctionHero { hero: Hero::Norowas },
                LegalAction::PickAuctionHero { hero: Hero::Wolfhawk },
                LegalAction::PickAuctionHero { hero: Hero::Krang },
                LegalAction::PickAuctionHero { hero: Hero::Braevalar },
            ],
        );
        assert_all_distinct("PickAuctionHero all 7", &heroes);

        let bids = encode_actions(
            &state,
            0,
            &[
                LegalAction::BidHeroAuction { fame: 1 },
                LegalAction::BidHeroAuction { fame: 3 },
            ],
        );
        assert_all_distinct("BidHeroAuction", &bids);

        // 17. Cooperative proposal & response (City + Volkare)
        let resp_city = encode_actions(
            &state,
            0,
            &[
                LegalAction::RespondToCooperativeProposal { accept: true },
                LegalAction::RespondToCooperativeProposal { accept: false },
            ],
        );
        assert_all_distinct("RespondToCooperativeProposal", &resp_city);

        let resp_volk = encode_actions(
            &state,
            0,
            &[
                LegalAction::RespondToVolkareCoop { accept: true },
                LegalAction::RespondToVolkareCoop { accept: false },
            ],
        );
        assert_all_distinct("RespondToVolkareCoop", &resp_volk);

        let city_hex = HexCoord::new(2, -1);
        state.map.hexes.entry(city_hex.key()).or_insert_with(|| HexState {
            coord: city_hex,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            enemies: Default::default(),
            rampaging_enemies: Default::default(),
            shield_tokens: Vec::new(),
            ruins_token: None,
        });
        let prop_city = encode_actions(
            &state,
            0,
            &[
                LegalAction::ProposeCooperativeAssault {
                    hex_coord: city_hex,
                    invited_player_idxs: vec![1],
                    distribution: vec![(0, 2), (1, 1)],
                },
                LegalAction::ProposeCooperativeAssault {
                    hex_coord: city_hex,
                    invited_player_idxs: vec![1],
                    distribution: vec![(0, 1), (1, 2)],
                },
                LegalAction::ProposeCooperativeAssault {
                    hex_coord: city_hex,
                    invited_player_idxs: vec![1, 2],
                    distribution: vec![(0, 1), (1, 1), (2, 1)],
                },
            ],
        );
        assert_all_distinct("ProposeCooperativeAssault", &prop_city);

        mk_engine::volkare::spawn_volkare(&mut state, Some(HexCoord::new(1, -1)), VolkareMovementMode::Moving);
        // Pin all Volkare dial level 8 (elite=3, common=3) and level 15 (elite=5, common=7) 2P splits
        // plus representative 3P splits for strict zero collisions (including equal self_total pairs).
        let mut volk_lvl8 = Vec::new();
        for e0 in 0..=3u32 {
            for c0 in 0..=3u32 {
                let s0 = e0 + c0;
                let s1 = 6 - s0;
                if s0 > 0 && s1 > 0 {
                    volk_lvl8.push(LegalAction::ProposeVolkareCoop {
                        invited_player_idxs: vec![1],
                        distribution: vec![
                            VolkareCoopDistributionEntry { player_idx: 0, elite_count: e0, common_count: c0 },
                            VolkareCoopDistributionEntry { player_idx: 1, elite_count: 3 - e0, common_count: 3 - c0 },
                        ],
                    });
                }
            }
        }
        assert_all_distinct("ProposeVolkareCoop level 8 all 2P splits", &encode_actions(&state, 0, &volk_lvl8));

        let mut volk_lvl15 = Vec::new();
        for e0 in 0..=5u32 {
            for c0 in 0..=7u32 {
                let s0 = e0 + c0;
                let s1 = 12 - s0;
                if s0 > 0 && s1 > 0 {
                    volk_lvl15.push(LegalAction::ProposeVolkareCoop {
                        invited_player_idxs: vec![1],
                        distribution: vec![
                            VolkareCoopDistributionEntry { player_idx: 0, elite_count: e0, common_count: c0 },
                            VolkareCoopDistributionEntry { player_idx: 1, elite_count: 5 - e0, common_count: 7 - c0 },
                        ],
                    });
                }
            }
        }
        assert_all_distinct("ProposeVolkareCoop level 15 all 2P splits", &encode_actions(&state, 0, &volk_lvl15));

        let volk_3p = encode_actions(
            &state,
            0,
            &[
                LegalAction::ProposeVolkareCoop {
                    invited_player_idxs: vec![1, 2],
                    distribution: vec![
                        VolkareCoopDistributionEntry { player_idx: 0, elite_count: 1, common_count: 1 },
                        VolkareCoopDistributionEntry { player_idx: 1, elite_count: 1, common_count: 1 },
                        VolkareCoopDistributionEntry { player_idx: 2, elite_count: 1, common_count: 1 },
                    ],
                },
                LegalAction::ProposeVolkareCoop {
                    invited_player_idxs: vec![1, 2],
                    distribution: vec![
                        VolkareCoopDistributionEntry { player_idx: 0, elite_count: 1, common_count: 1 },
                        VolkareCoopDistributionEntry { player_idx: 1, elite_count: 2, common_count: 0 },
                        VolkareCoopDistributionEntry { player_idx: 2, elite_count: 0, common_count: 2 },
                    ],
                },
                LegalAction::ProposeVolkareCoop {
                    invited_player_idxs: vec![1, 2],
                    distribution: vec![
                        VolkareCoopDistributionEntry { player_idx: 0, elite_count: 2, common_count: 0 },
                        VolkareCoopDistributionEntry { player_idx: 1, elite_count: 1, common_count: 1 },
                        VolkareCoopDistributionEntry { player_idx: 2, elite_count: 0, common_count: 2 },
                    ],
                },
            ],
        );
        assert_all_distinct("ProposeVolkareCoop 3P splits", &volk_3p);
    }

    /// True ONLY when two legal actions are duplicate copies of the exact same card/unit
    /// differing solely in hand/offer/discard index (never waives distinct mana colors,
    /// targets, or other payload fields).
    fn actions_are_benign_duplicate_copies(
        state: &GameState,
        player_idx: usize,
        a: &LegalAction,
        b: &LegalAction,
    ) -> bool {
        let player = &state.players[player_idx];
        match (a, b) {
            (
                LegalAction::PlayCardBasic { card_id: c1, .. },
                LegalAction::PlayCardBasic { card_id: c2, .. },
            ) => c1 == c2,
            (
                LegalAction::PlayCardPowered { card_id: c1, mana_color: m1, .. },
                LegalAction::PlayCardPowered { card_id: c2, mana_color: m2, .. },
            ) => c1 == c2 && m1 == m2,
            (
                LegalAction::PlayCardSideways { card_id: c1, sideways_as: s1, .. },
                LegalAction::PlayCardSideways { card_id: c2, sideways_as: s2, .. },
            ) => c1 == c2 && s1 == s2,
            (
                LegalAction::CompleteRest { discard_hand_index: Some(i1) },
                LegalAction::CompleteRest { discard_hand_index: Some(i2) },
            ) => player.hand.get(*i1).is_some() && player.hand.get(*i1) == player.hand.get(*i2),
            (
                LegalAction::ResolveDecompose { hand_index: i1 },
                LegalAction::ResolveDecompose { hand_index: i2 },
            )
            | (
                LegalAction::ResolveMaximalEffect { hand_index: i1 },
                LegalAction::ResolveMaximalEffect { hand_index: i2 },
            ) => player.hand.get(*i1).is_some() && player.hand.get(*i1) == player.hand.get(*i2),
            (
                LegalAction::BuySpell { card_id: c1, mana_color: m1, .. },
                LegalAction::BuySpell { card_id: c2, mana_color: m2, .. },
            ) => c1 == c2 && m1 == m2,
            (
                LegalAction::LearnAdvancedAction { card_id: c1, .. },
                LegalAction::LearnAdvancedAction { card_id: c2, .. },
            )
            | (
                LegalAction::BuyCityAdvancedAction { card_id: c1, .. },
                LegalAction::BuyCityAdvancedAction { card_id: c2, .. },
            ) => c1 == c2,
            (
                LegalAction::BuyLearningAdvancedAction {
                    card_id: c1,
                    destination: d1,
                    ..
                },
                LegalAction::BuyLearningAdvancedAction {
                    card_id: c2,
                    destination: d2,
                    ..
                },
            ) => c1 == c2 && d1 == d2,
            (
                LegalAction::RecruitUnit { unit_id: u1, influence_cost: c1, use_bonds_of_loyalty: b1, mana_color: m1, .. },
                LegalAction::RecruitUnit { unit_id: u2, influence_cost: c2, use_bonds_of_loyalty: b2, mana_color: m2, .. },
            ) => u1 == u2 && c1 == c2 && b1 == b2 && m1 == m2,
            _ => false,
        }
    }

    #[test]
    fn enrich_choice_effect_scalars_unpacks_horn_of_wrath_powered_compounds() {
        let CardEffect::Choice { options } =
            mk_data::cards::get_card(mk_data::cards::CARD_HORN_OF_WRATH)
                .unwrap()
                .powered_effect
        else {
            panic!("expected Choice for Horn of Wrath powered");
        };
        assert_eq!(options.len(), 6);
        for (extra, option) in options.iter().enumerate() {
            let mut scalars = [0.0f32; ACTION_SCALAR_DIM];
            enrich_choice_effect_scalars(&mut scalars, option);
            assert!(
                (scalars[SLOT_AMOUNT] - scale((5 + extra) as f32, 10.0)).abs() < 1e-6,
                "option {extra}: expected amount {}, got {}",
                5 + extra,
                scalars[SLOT_AMOUNT]
            );
            assert_eq!(scalars[SLOT_COMBAT_TYPE_SIEGE], 1.0);
            assert_eq!(scalars[SLOT_ELEMENT_PHYSICAL], 1.0);
        }

        // Verify trailing unequal amount writes (e.g. Mysterious Box GainFame(1)) do not
        // overwrite an earlier primary non-zero amount.
        let compound_with_trailing_fame = CardEffect::Compound {
            effects: vec![
                CardEffect::GainAttack {
                    amount: 5,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
                CardEffect::GainFame { amount: 1 },
            ],
        };
        let mut scalars = [0.0f32; ACTION_SCALAR_DIM];
        enrich_choice_effect_scalars(&mut scalars, &compound_with_trailing_fame);
        assert!((scalars[SLOT_AMOUNT] - scale(5.0, 10.0)).abs() < 1e-6);
        assert_eq!(scalars[SLOT_COMBAT_TYPE_SIEGE], 1.0);
        assert_eq!(scalars[SLOT_ELEMENT_PHYSICAL], 1.0);
    }

    #[test]
    fn multi_seed_rollout_has_zero_bug_action_encoding_collisions() {
        use std::collections::BTreeMap;
        use mk_engine::action_pipeline::apply_legal_action;

        for seed in 1u32..=20 {
            let mut state = create_solo_game(seed, Hero::Arythea);
            place_initial_tiles(&mut state);
            let mut undo = UndoStack::new();

            for step in 0..100 {
                if state.game_ended {
                    break;
                }
                let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
                if legal.actions.is_empty() {
                    break;
                }
                let encoded = encode_actions(&state, 0, &legal.actions);
                let mut groups: BTreeMap<_, Vec<usize>> = BTreeMap::new();
                for (i, af) in encoded.iter().enumerate() {
                    groups.entry(action_sig(af)).or_default().push(i);
                }
                for indices in groups.values() {
                    if indices.len() > 1 {
                        let first = &legal.actions[indices[0]];
                        let benign = indices[1..].iter().all(|&i| {
                            actions_are_benign_duplicate_copies(&state, 0, first, &legal.actions[i])
                        });
                        assert!(
                            benign,
                            "Collision bug on seed={seed} step={step}: {:?}",
                            indices.iter().map(|&i| &legal.actions[i]).collect::<Vec<_>>()
                        );
                    }
                }
                let action = legal.actions[0].clone();
                apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch)
                    .unwrap_or_else(|err| {
                        panic!("apply_legal_action failed on seed={seed} step={step} action={action:?}: {err:?}")
                    });
            }
        }
    }

    #[test]
    fn buy_learning_aa_reuses_city_vocab_with_distinct_scalars() {
        use mk_data::cards::CARD_AGILITY;
        use mk_types::ids::CardId;
        use mk_types::modifier::LearningDestination;

        let state = mk_engine::setup::create_solo_game(42, Hero::Arythea);
        let card = CardId::from(CARD_AGILITY);
        let city = LegalAction::BuyCityAdvancedAction {
            card_id: card.clone(),
            offer_index: 0,
        };
        let discard = LegalAction::BuyLearningAdvancedAction {
            card_id: card.clone(),
            offer_index: 0,
            destination: LearningDestination::Discard,
        };
        let hand = LegalAction::BuyLearningAdvancedAction {
            card_id: card,
            offer_index: 0,
            destination: LearningDestination::Hand,
        };
        let encoded = encode_actions(&state, 0, &[city, discard, hand]);
        assert_eq!(encoded[0].action_type_id, encoded[1].action_type_id);
        assert_eq!(encoded[1].action_type_id, encoded[2].action_type_id);
        assert_eq!(encoded[0].source_id, encoded[1].source_id);
        assert_eq!(encoded[1].source_id, encoded[2].source_id);
        assert!((encoded[0].scalars[SLOT_COST] - 0.6).abs() < 1e-6);
        assert!((encoded[1].scalars[SLOT_COST] - 0.6).abs() < 1e-6);
        assert!((encoded[2].scalars[SLOT_COST] - 0.9).abs() < 1e-6);
        assert_ne!(encoded[0].scalars[SLOT_CHOICE_INDEX], encoded[1].scalars[SLOT_CHOICE_INDEX]);
        assert_ne!(encoded[1].scalars[SLOT_CHOICE_INDEX], encoded[2].scalars[SLOT_CHOICE_INDEX]);
        assert_ne!(encoded[0].scalars[SLOT_IS_BASIC], encoded[1].scalars[SLOT_IS_BASIC]);
        assert_ne!(encoded[1].scalars[SLOT_IS_POWERED], encoded[2].scalars[SLOT_IS_POWERED]);
    }
}
