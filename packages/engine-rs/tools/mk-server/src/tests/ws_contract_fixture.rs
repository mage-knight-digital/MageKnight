use super::{
    build_router, ws_recv_json, ws_send_json, LocalSessionRegistry, RoomRegistry, ERR_STALE_EPOCH,
};
use mk_data::cards::{CARD_BANNER_OF_COMMAND, CARD_FIREBALL, CARD_MARCH};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::faction_tokens::FIRE_GEM;
use mk_data::scenarios::{SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST};
use mk_data::skills::SKILL_ARYTHEA_DARK_PATHS;
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_RETHINK};
use mk_data::units::UNIT_PEASANTS;
use mk_server::protocol::{
    ClientMessage, CreateGameRequest, HttpErrorResponse, JoinGameRequest, LobbySlot, LobbyState,
    LobbyStatus, RoomBootstrapResponse, RoomStateResponse, ERR_DEBUG_UNAVAILABLE,
    ERR_INVALID_MAP_CONFIG, ERR_INVALID_PAYLOAD, PROTOCOL_VERSION, PROTOCOL_VERSION_QUERY_PARAM,
};
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, DayNightSequence, Element, EnemyColor, Faction,
    FactionTokenDiscardBonus, GladeWoundChoice, Hero, ManaColor, ManaSourceType, MapShape,
    RampageVariant,
    RoundPhase, SidewaysAs, SiteType, Terrain, TileId, TimeOfDay,
};
use mk_types::events::{CardPlayMode, GameEvent};
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, FactionTokenId, PlayerId, SkillId,
    TacticId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{
    CardEndTurnDecision, LegalAction, ManaSourceInfo, TacticDecisionData, VolkareAttackDecision,
};
use mk_types::modifier::CombatValueType;
use mk_types::state::{CustomMapConfig, HexEnemy, HexState, PlayerFlags, Site};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::{net::TcpListener, sync::Mutex};
use tokio_tungstenite::connect_async;

const FIXTURE_PATH_ENV: &str = "MK_WS_CONTRACT_FIXTURE";
const FIXTURE_ROOM_ID: &str = "FIXTURE";
const FIXTURE_SESSION_ID: &str = "fixture-session";
const FIXTURE_SESSION_TOKEN: &str = "fixture-token";
const MSG_STATE_UPDATE: &str = "state_update";
const SUBSET_CONFIRM: &str = "SubsetConfirm";

const SAMPLE_PLAYER_ID: &str = "player_0";
const SAMPLE_PLAYER_1_ID: &str = "player_1";
const SAMPLE_GUARDSMEN_TOKEN: &str = "guardsmen_1";
const SAMPLE_PROWLERS_TOKEN: &str = "prowlers_1";
const SAMPLE_CARD_ID: &str = CARD_MARCH;
const SAMPLE_SPELL_ID: &str = CARD_FIREBALL;
const SAMPLE_ARTIFACT_ID: &str = CARD_BANNER_OF_COMMAND;
const SAMPLE_SKILL_ID: &str = SKILL_ARYTHEA_DARK_PATHS;
const SAMPLE_UNIT_ID: &str = UNIT_PEASANTS;
const SAMPLE_UNIT_INSTANCE_ID: &str = "unit_0";
const SAMPLE_ENEMY_ID: &str = ENEMY_PROWLERS;
const SAMPLE_COMBAT_INSTANCE_ID: &str = "enemy_0";
const SAMPLE_DIE_ID: &str = "die_0";
const SAMPLE_INTERACTION: &str = "BuySpell";
const SAMPLE_SUBSET_KIND: &str = "rethink";
const SAMPLE_ACTION_TYPE: &str = "Explore";
const SAMPLE_REASON: &str = "round_limit";
const SAMPLE_DESCRIPTION: &str = "Move 2";
const SAMPLE_SUMMARY: &str = "Skipped";

fn replace_generated_id(value: &mut Value, replacement: &str) {
    assert!(value.as_str().is_some_and(|id| !id.is_empty()));
    *value = json!(replacement);
}

/// Exhaustive discriminant tag for `LegalAction` so adding a variant forces updating the fixture.
fn legal_action_tag(action: &LegalAction) -> &'static str {
    match action {
        LegalAction::SelectTactic { .. } => "SelectTactic",
        LegalAction::RemoveTactic { .. } => "RemoveTactic",
        LegalAction::PlayCardBasic { .. } => "PlayCardBasic",
        LegalAction::PlayCardPowered { .. } => "PlayCardPowered",
        LegalAction::PlayCardSideways { .. } => "PlayCardSideways",
        LegalAction::Move { .. } => "Move",
        LegalAction::Explore { .. } => "Explore",
        LegalAction::ResolveChoice { .. } => "ResolveChoice",
        LegalAction::ResolveDiscardForBonus { .. } => "ResolveDiscardForBonus",
        LegalAction::ResolveDecompose { .. } => "ResolveDecompose",
        LegalAction::ChallengeRampaging { .. } => "ChallengeRampaging",
        LegalAction::AddRampagingHex { .. } => "AddRampagingHex",
        LegalAction::ConfirmRampagingChallenge => "ConfirmRampagingChallenge",
        LegalAction::DeclareBlock { .. } => "DeclareBlock",
        LegalAction::SpendMoveOnCumbersome { .. } => "SpendMoveOnCumbersome",
        LegalAction::ResolveTacticDecision { .. } => "ResolveTacticDecision",
        LegalAction::ActivateTactic => "ActivateTactic",
        LegalAction::InitiateManaSearch => "InitiateManaSearch",
        LegalAction::BeginInteraction => "BeginInteraction",
        LegalAction::BeginPeacefulMomentHealing => "BeginPeacefulMomentHealing",
        LegalAction::EnterSite => "EnterSite",
        LegalAction::EnterMazePath { .. } => "EnterMazePath",
        LegalAction::AbandonMazeEntry => "AbandonMazeEntry",
        LegalAction::InteractSite { .. } => "InteractSite",
        LegalAction::HealUnitAtSite { .. } => "HealUnitAtSite",
        LegalAction::SpendHealingOnHero => "SpendHealingOnHero",
        LegalAction::SpendHealingOnUnit { .. } => "SpendHealingOnUnit",
        LegalAction::PlunderSite => "PlunderSite",
        LegalAction::DeclinePlunder => "DeclinePlunder",
        LegalAction::ResolveVolkareAttack { .. } => "ResolveVolkareAttack",
        LegalAction::ResolveGladeWound { .. } => "ResolveGladeWound",
        LegalAction::ResolvePityWound { .. } => "ResolvePityWound",
        LegalAction::SelectInteractiveCombatColor { .. } => "SelectInteractiveCombatColor",
        LegalAction::RecruitUnit { .. } => "RecruitUnit",
        LegalAction::ActivateUnit { .. } => "ActivateUnit",
        LegalAction::AssignDamageToHero { .. } => "AssignDamageToHero",
        LegalAction::AssignDamageToUnit { .. } => "AssignDamageToUnit",
        LegalAction::ChooseLevelUpSkill { .. } => "ChooseLevelUpSkill",
        LegalAction::ChooseLevelUpAdvancedAction { .. } => "ChooseLevelUpAdvancedAction",
        LegalAction::SubsetSelect { .. } => "SubsetSelect",
        LegalAction::SubsetConfirm => "SubsetConfirm",
        LegalAction::ResolveCardEndTurnEffect { .. } => "ResolveCardEndTurnEffect",
        LegalAction::ResolveBannerProtection { .. } => "ResolveBannerProtection",
        LegalAction::EndTurn => "EndTurn",
        LegalAction::DeclareRest => "DeclareRest",
        LegalAction::CompleteRest { .. } => "CompleteRest",
        LegalAction::UseSkill { .. } => "UseSkill",
        LegalAction::RotateMasterOfChaosFree => "RotateMasterOfChaosFree",
        LegalAction::ReturnInteractiveSkill { .. } => "ReturnInteractiveSkill",
        LegalAction::FlipSkillBack { .. } => "FlipSkillBack",
        LegalAction::ResolveSourceOpeningReroll { .. } => "ResolveSourceOpeningReroll",
        LegalAction::ResolveTraining { .. } => "ResolveTraining",
        LegalAction::ResolveBookOfWisdom { .. } => "ResolveBookOfWisdom",
        LegalAction::ResolveTomeOfAllSpells { .. } => "ResolveTomeOfAllSpells",
        LegalAction::ResolveCircletOfProficiency { .. } => "ResolveCircletOfProficiency",
        LegalAction::ResolveMaximalEffect { .. } => "ResolveMaximalEffect",
        LegalAction::ResolveMeditation { .. } => "ResolveMeditation",
        LegalAction::MeditationDoneSelecting => "MeditationDoneSelecting",
        LegalAction::ResolveAttack => "ResolveAttack",
        LegalAction::EndCombatPhase => "EndCombatPhase",
        LegalAction::AnnounceEndOfRound => "AnnounceEndOfRound",
        LegalAction::ProposeCooperativeAssault { .. } => "ProposeCooperativeAssault",
        LegalAction::RespondToCooperativeProposal { .. } => "RespondToCooperativeProposal",
        LegalAction::CancelCooperativeProposal => "CancelCooperativeProposal",
        LegalAction::BuySpell { .. } => "BuySpell",
        LegalAction::LearnAdvancedAction { .. } => "LearnAdvancedAction",
        LegalAction::BurnMonastery => "BurnMonastery",
        LegalAction::SelectReward { .. } => "SelectReward",
        LegalAction::AltarTribute { .. } => "AltarTribute",
        LegalAction::SealGraveyard { .. } => "SealGraveyard",
        LegalAction::SkipFreeExplore => "SkipFreeExplore",
        LegalAction::AssignBanner { .. } => "AssignBanner",
        LegalAction::UseBannerCourage { .. } => "UseBannerCourage",
        LegalAction::UseBannerFear { .. } => "UseBannerFear",
        LegalAction::BuyArtifact => "BuyArtifact",
        LegalAction::BuyCityAdvancedAction { .. } => "BuyCityAdvancedAction",
        LegalAction::BuyCityAdvancedActionFromDeck => "BuyCityAdvancedActionFromDeck",
        LegalAction::BuyLearningAdvancedAction { .. } => "BuyLearningAdvancedAction",
        LegalAction::AddEliteToOffer => "AddEliteToOffer",
        LegalAction::AddRegularUnitToOffer => "AddRegularUnitToOffer",
        LegalAction::PursueStragglers { .. } => "PursueStragglers",
        LegalAction::ConvertMoveToAttack { .. } => "ConvertMoveToAttack",
        LegalAction::ConvertInfluenceToBlock { .. } => "ConvertInfluenceToBlock",
        LegalAction::ApplyBlockBoost { .. } => "ApplyBlockBoost",
        LegalAction::PayHeroesAssaultInfluence => "PayHeroesAssaultInfluence",
        LegalAction::PayThugsDamageInfluence { .. } => "PayThugsDamageInfluence",
        LegalAction::ResolveUnitMaintenance { .. } => "ResolveUnitMaintenance",
        LegalAction::EndMovement => "EndMovement",
        LegalAction::ResolvePursuitMove { .. } => "ResolvePursuitMove",
        LegalAction::UndergroundTravel { .. } => "UndergroundTravel",
        LegalAction::SelectSecretSiteHex { .. } => "SelectSecretSiteHex",
        LegalAction::ResolveControlOverOffers { .. } => "ResolveControlOverOffers",
        LegalAction::ResolveHexCostReduction { .. } => "ResolveHexCostReduction",
        LegalAction::ResolveTerrainCostReduction { .. } => "ResolveTerrainCostReduction",
        LegalAction::ResolveCrystalRollColor { .. } => "ResolveCrystalRollColor",
        LegalAction::SelectArtifact { .. } => "SelectArtifact",
        LegalAction::ForfeitUnitReward => "ForfeitUnitReward",
        LegalAction::DisbandUnitForReward { .. } => "DisbandUnitForReward",
        LegalAction::ForfeitTurn => "ForfeitTurn",
        LegalAction::UseFactionToken { .. } => "UseFactionToken",
        LegalAction::DiscardFactionTokenForBonus { .. } => "DiscardFactionTokenForBonus",
        LegalAction::ActivateMagicalGlade { .. } => "ActivateMagicalGlade",
        LegalAction::PerformIncantation => "PerformIncantation",
        LegalAction::InitiatePvp { .. } => "InitiatePvp",
        LegalAction::ChoosePvpAttendance { .. } => "ChoosePvpAttendance",
        LegalAction::AssignPvpDamageToHero => "AssignPvpDamageToHero",
        LegalAction::AssignPvpDamageToUnit { .. } => "AssignPvpDamageToUnit",
        LegalAction::StealPvpArtifact { .. } => "StealPvpArtifact",
        LegalAction::ForcePvpRetreat { .. } => "ForcePvpRetreat",
        LegalAction::RemoveMagicalSeal { .. } => "RemoveMagicalSeal",
        LegalAction::ResolveGhostlyAttack { .. } => "ResolveGhostlyAttack",
        LegalAction::ResolveHigherLevelDraft { .. } => "ResolveHigherLevelDraft",
        LegalAction::ResolveActionUpgrades { .. } => "ResolveActionUpgrades",
        LegalAction::ResolveInitialAaDraft { .. } => "ResolveInitialAaDraft",
        LegalAction::ResolveDraftedAaInsert { .. } => "ResolveDraftedAaInsert",
        LegalAction::ProposeVolkareCoop { .. } => "ProposeVolkareCoop",
        LegalAction::RespondToVolkareCoop { .. } => "RespondToVolkareCoop",
        LegalAction::CancelVolkareCoop => "CancelVolkareCoop",
        LegalAction::DeclineVolkareCoopDefense => "DeclineVolkareCoopDefense",
        LegalAction::PickAuctionHero { .. } => "PickAuctionHero",
        LegalAction::BidHeroAuction { .. } => "BidHeroAuction",
        LegalAction::PassHeroAuction => "PassHeroAuction",
        LegalAction::Undo => "Undo",
    }
}

fn all_legal_action_samples() -> Vec<LegalAction> {
    let coord = HexCoord::new(1, -1);
    let card_id = CardId::from(SAMPLE_CARD_ID);
    let spell_id = CardId::from(SAMPLE_SPELL_ID);
    let artifact_id = CardId::from(SAMPLE_ARTIFACT_ID);
    let skill_id = SkillId::from(SAMPLE_SKILL_ID);
    let unit_id = UnitId::from(SAMPLE_UNIT_ID);
    let unit_instance_id = UnitInstanceId::from(SAMPLE_UNIT_INSTANCE_ID);
    let enemy_instance_id = CombatInstanceId::from(SAMPLE_COMBAT_INSTANCE_ID);
    let faction_token_id = FactionTokenId::from(FIRE_GEM);
    let tactic_id = TacticId::from(TACTIC_RETHINK);

    let samples = vec![
        LegalAction::SelectTactic { tactic_id },
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: card_id.clone(),
        },
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: card_id.clone(),
            mana_color: Some(BasicManaColor::Red),
        },
        LegalAction::PlayCardPowered {
            hand_index: 1,
            card_id: artifact_id.clone(),
            mana_color: None,
        },
        LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: card_id.clone(),
            sideways_as: SidewaysAs::Move,
        },
        LegalAction::Move {
            target: coord,
            cost: 2,
        },
        LegalAction::Explore {
            target_center: coord,
        },
        LegalAction::ResolveChoice { choice_index: 0 },
        LegalAction::ResolveDiscardForBonus {
            choice_index: 0,
            discard_count: 1,
        },
        LegalAction::ResolveDecompose { hand_index: 0 },
        LegalAction::ChallengeRampaging { hex: coord },
        LegalAction::AddRampagingHex { hex: coord },
        LegalAction::ConfirmRampagingChallenge,
        LegalAction::DeclareBlock {
            enemy_instance_id: enemy_instance_id.clone(),
            attack_index: 0,
        },
        LegalAction::SpendMoveOnCumbersome {
            enemy_instance_id: enemy_instance_id.clone(),
        },
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::ManaSteal { die_index: 0 },
        },
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::Preparation { deck_card_index: 0 },
        },
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerStash,
        },
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerTake,
        },
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightActivate,
        },
        LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightSkip,
        },
        LegalAction::ActivateTactic,
        LegalAction::InitiateManaSearch,
        LegalAction::BeginInteraction,
        LegalAction::BeginPeacefulMomentHealing,
        LegalAction::EnterSite,
        LegalAction::ActivateMagicalGlade {
            replace_player: None,
        },
        LegalAction::PerformIncantation,
        LegalAction::InitiatePvp {
            target_player_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
        },
        LegalAction::ChoosePvpAttendance {
            attendance: mk_types::enums::PvpDefenderAttendance::Full,
        },
        LegalAction::ChoosePvpAttendance {
            attendance: mk_types::enums::PvpDefenderAttendance::Partial,
        },
        LegalAction::AssignPvpDamageToHero,
        LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::StealPvpArtifact {
            card_id: artifact_id.clone(),
            location: mk_types::enums::PvpArtifactLocation::WoundedUnit,
            unit_instance_id: Some(unit_instance_id.clone()),
        },
        LegalAction::ForcePvpRetreat {
            destination: coord,
            cost: 2,
        },
        LegalAction::RemoveMagicalSeal {
            row: 3,
            mana_color: ManaColor::Red,
        },
        LegalAction::ResolveHigherLevelDraft {
            action: mk_types::legal_action::HigherLevelDraftAction::BuyUnit {
                index: 0,
                mana_color: Some(BasicManaColor::Red),
            },
        },
        LegalAction::ResolveHigherLevelDraft {
            action: mk_types::legal_action::HigherLevelDraftAction::Finish,
        },
        LegalAction::ResolveActionUpgrades {
            action: mk_types::legal_action::ActionUpgradesAction::Skip,
        },
        LegalAction::ResolveInitialAaDraft { selection_index: 0 },
        LegalAction::ResolveDraftedAaInsert { selection_index: 0 },
        LegalAction::InteractSite { healing: 1 },
        LegalAction::HealUnitAtSite {
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::SpendHealingOnHero,
        LegalAction::SpendHealingOnUnit {
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::PlunderSite,
        LegalAction::DeclinePlunder,
        LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareLimited,
        },
        LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::FaceVolkareFullTurn,
        },
        LegalAction::ResolveVolkareAttack {
            decision: VolkareAttackDecision::Flee,
        },
        LegalAction::ProposeVolkareCoop {
            invited_player_idxs: vec![1],
            distribution: vec![mk_types::state::VolkareCoopDistributionEntry {
                player_idx: 0,
                elite_count: 1,
                common_count: 1,
            }],
        },
        LegalAction::RespondToVolkareCoop { accept: true },
        LegalAction::CancelVolkareCoop,
        LegalAction::DeclineVolkareCoopDefense,
        LegalAction::ResolveGladeWound {
            choice: GladeWoundChoice::Hand,
        },
        LegalAction::ResolvePityWound { remove_wound: true },
        LegalAction::ResolvePityWound { remove_wound: false },
        LegalAction::SelectInteractiveCombatColor {
            color: ManaColor::Red,
        },
        LegalAction::RecruitUnit {
            unit_id: unit_id.clone(),
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        LegalAction::RecruitUnit {
            unit_id: unit_id.clone(),
            offer_index: 0,
            influence_cost: 0,
            use_bonds_of_loyalty: true,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        LegalAction::RecruitUnit {
            unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_MAGIC_FAMILIARS),
            offer_index: 1,
            influence_cost: 6,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: Some(BasicManaColor::Red),
        },
        LegalAction::ActivateUnit {
            unit_instance_id: unit_instance_id.clone(),
            ability_index: 0,
        },
        LegalAction::AssignDamageToHero {
            enemy_index: 0,
            attack_index: 0,
        },
        LegalAction::AssignDamageToUnit {
            enemy_index: 0,
            attack_index: 0,
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        LegalAction::ChooseLevelUpAdvancedAction {
            advanced_action_id: card_id.clone(),
        },
        LegalAction::SubsetSelect { index: 0 },
        LegalAction::SubsetConfirm,
        LegalAction::ResolveCardEndTurnEffect {
            decision: CardEndTurnDecision::Accept,
        },
        LegalAction::ResolveCardEndTurnEffect {
            decision: CardEndTurnDecision::Skip,
        },
        LegalAction::ResolveCardEndTurnEffect {
            decision: CardEndTurnDecision::SelectDiscard {
                discard_index: Some(0),
            },
        },
        LegalAction::ResolveCardEndTurnEffect {
            decision: CardEndTurnDecision::SelectDiscard {
                discard_index: None,
            },
        },
        LegalAction::ResolveBannerProtection { remove_all: true },
        LegalAction::EndTurn,
        LegalAction::DeclareRest,
        LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        LegalAction::CompleteRest {
            discard_hand_index: None,
        },
        LegalAction::UseSkill {
            skill_id: skill_id.clone(),
        },
        LegalAction::RotateMasterOfChaosFree,
        LegalAction::ReturnInteractiveSkill { skill_id: skill_id.clone() },
        LegalAction::FlipSkillBack { skill_id },
        LegalAction::ResolveSourceOpeningReroll { reroll: true },
        LegalAction::ResolveTraining { selection_index: 0 },
        LegalAction::ResolveBookOfWisdom { selection_index: 0 },
        LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
        LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
        LegalAction::ResolveMaximalEffect { hand_index: 0 },
        LegalAction::ResolveMeditation {
            selection_index: 0,
            place_on_top: Some(true),
        },
        LegalAction::ResolveMeditation {
            selection_index: 0,
            place_on_top: None,
        },
        LegalAction::MeditationDoneSelecting,
        LegalAction::ResolveAttack,
        LegalAction::EndCombatPhase,
        LegalAction::AnnounceEndOfRound,
        LegalAction::ProposeCooperativeAssault {
            hex_coord: coord,
            invited_player_idxs: vec![1],
            distribution: vec![(0, 1), (1, 1)],
        },
        LegalAction::RespondToCooperativeProposal { accept: true },
        LegalAction::CancelCooperativeProposal,
        LegalAction::BuySpell {
            card_id: spell_id,
            offer_index: 0,
            mana_color: BasicManaColor::Red,
        },
        LegalAction::LearnAdvancedAction {
            card_id: card_id.clone(),
            offer_index: 0,
        },
        LegalAction::BurnMonastery,
        LegalAction::SelectReward {
            card_id: card_id.clone(),
            reward_index: 0,
            unit_id: Some(unit_id.clone()),
        },
        LegalAction::SelectReward {
            card_id: card_id.clone(),
            reward_index: 1,
            unit_id: None,
        },
        LegalAction::AltarTribute {
            mana_sources: vec![
                ManaSourceInfo {
                    source_type: ManaSourceType::Crystal,
                    color: ManaColor::Red,
                    die_id: None,
                },
                ManaSourceInfo {
                    source_type: ManaSourceType::Die,
                    color: ManaColor::Blue,
                    die_id: Some(SAMPLE_DIE_ID.to_string()),
                },
            ],
        },
        LegalAction::SealGraveyard {
            mana_source: ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: ManaColor::Black,
                die_id: None,
            },
        },
        LegalAction::SkipFreeExplore,
        LegalAction::AssignBanner {
            hand_index: 0,
            card_id: artifact_id.clone(),
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::UseBannerCourage {
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::UseBannerFear {
            unit_instance_id: unit_instance_id.clone(),
            enemy_instance_id,
            attack_index: 0,
        },
        LegalAction::BuyArtifact,
        LegalAction::BuyCityAdvancedAction {
            card_id: card_id.clone(),
            offer_index: 0,
        },
        LegalAction::BuyCityAdvancedActionFromDeck,
        LegalAction::BuyLearningAdvancedAction {
            card_id: card_id.clone(),
            offer_index: 0,
            destination: mk_types::modifier::LearningDestination::Discard,
        },
        LegalAction::BuyLearningAdvancedAction {
            card_id,
            offer_index: 0,
            destination: mk_types::modifier::LearningDestination::Hand,
        },
        LegalAction::AddEliteToOffer,
        LegalAction::AddRegularUnitToOffer,
        LegalAction::PursueStragglers {
            target: mk_types::enums::PursuitTarget::Green,
        },
        LegalAction::PursueStragglers {
            target: mk_types::enums::PursuitTarget::Red,
        },
        LegalAction::PursueStragglers {
            target: mk_types::enums::PursuitTarget::Both,
        },
        LegalAction::ConvertMoveToAttack {
            move_points: 2,
            attack_type: CombatValueType::Attack,
        },
        LegalAction::ConvertInfluenceToBlock {
            influence_points: 2,
            element: Some(Element::Fire),
        },
        LegalAction::ConvertInfluenceToBlock {
            influence_points: 2,
            element: None,
        },
        LegalAction::ApplyBlockBoost {
            element: Element::Ice,
        },
        LegalAction::PayHeroesAssaultInfluence,
        LegalAction::PayThugsDamageInfluence {
            unit_instance_id: unit_instance_id.clone(),
        },
        LegalAction::ResolveUnitMaintenance {
            unit_instance_id: unit_instance_id.clone(),
            keep_unit: true,
            crystal_color: Some(BasicManaColor::Blue),
            new_mana_token_color: None,
        },
        LegalAction::EndMovement,
        LegalAction::ResolvePursuitMove { target: coord },
        LegalAction::UndergroundTravel { target: coord, cost: 2 },
        LegalAction::SelectSecretSiteHex { coord },
        LegalAction::ResolveControlOverOffers {
            remove_middle_aa: true,
            remove_middle_spell: false,
        },
        LegalAction::ResolveHexCostReduction { coordinate: coord },
        LegalAction::ResolveTerrainCostReduction {
            terrain: Terrain::Forest,
        },
        LegalAction::ResolveCrystalRollColor {
            color: BasicManaColor::Green,
        },
        LegalAction::SelectArtifact {
            card_id: artifact_id,
        },
        LegalAction::ForfeitUnitReward,
        LegalAction::DisbandUnitForReward {
            unit_instance_id,
            reward_unit_id: unit_id,
        },
        LegalAction::ForfeitTurn,
        LegalAction::UseFactionToken {
            token_id: faction_token_id.clone(),
        },
        LegalAction::DiscardFactionTokenForBonus {
            token_id: faction_token_id,
            bonus: FactionTokenDiscardBonus::Fame,
        },
        LegalAction::PickAuctionHero {
            hero: Hero::Arythea,
        },
        LegalAction::BidHeroAuction { fame: 2 },
        LegalAction::PassHeroAuction,
        LegalAction::Undo,
    ];

    let unique_tags: BTreeSet<&str> = samples.iter().map(legal_action_tag).collect();
    assert_eq!(unique_tags.len(), 119);

    for action in &samples {
        let serialized = serde_json::to_value(action).unwrap();
        let round_tripped: LegalAction = serde_json::from_value(serialized).unwrap();
        assert_eq!(&round_tripped, action);
    }

    samples
}

/// Exhaustive discriminant tag for `GameEvent` so adding a variant forces updating the fixture.
fn game_event_tag(event: &GameEvent) -> &'static str {
    match event {
        GameEvent::GameStarted { .. } => "gameStarted",
        GameEvent::TurnStarted { .. } => "turnStarted",
        GameEvent::TurnEnded { .. } => "turnEnded",
        GameEvent::TacticSelected { .. } => "tacticSelected",
        GameEvent::CardPlayed { .. } => "cardPlayed",
        GameEvent::PlayerMoved { .. } => "playerMoved",
        GameEvent::TileExplored { .. } => "tileExplored",
        GameEvent::CombatStarted { .. } => "combatStarted",
        GameEvent::CombatEnded { .. } => "combatEnded",
        GameEvent::SiteEntered { .. } => "siteEntered",
        GameEvent::SiteInteractionStarted { .. } => "siteInteractionStarted",
        GameEvent::SiteInteractionCompleted { .. } => "siteInteractionCompleted",
        GameEvent::ChoiceResolved { .. } => "choiceResolved",
        GameEvent::RoundEnded { .. } => "roundEnded",
        GameEvent::DarknessCheck { .. } => "darknessCheck",
        GameEvent::EnemyDefeated { .. } => "enemyDefeated",
        GameEvent::FameGained { .. } => "fameGained",
        GameEvent::WoundTaken { .. } => "woundTaken",
        GameEvent::LevelUp { .. } => "levelUp",
        GameEvent::CrystalGained { .. } => "crystalGained",
        GameEvent::UnitRecruited { .. } => "unitRecruited",
        GameEvent::UnitActivated { .. } => "unitActivated",
        GameEvent::UnitWounded { .. } => "unitWounded",
        GameEvent::UnitDestroyed { .. } => "unitDestroyed",
        GameEvent::SkillGained { .. } => "skillGained",
        GameEvent::ReputationChanged { .. } => "reputationChanged",
        GameEvent::CombatPhaseChanged { .. } => "combatPhaseChanged",
        GameEvent::CombatPhaseEnded { .. } => "combatPhaseEnded",
        GameEvent::BlockDeclared { .. } => "blockDeclared",
        GameEvent::AttackResolved { .. } => "attackResolved",
        GameEvent::DamageAssigned { .. } => "damageAssigned",
        GameEvent::SiteConquered { .. } => "siteConquered",
        GameEvent::RewardSelected { .. } => "rewardSelected",
        GameEvent::CardGained { .. } => "cardGained",
        GameEvent::HandRevealed { .. } => "handRevealed",
        GameEvent::Rested { .. } => "rested",
        GameEvent::RestCompleted { .. } => "restCompleted",
        GameEvent::SkillUsed { .. } => "skillUsed",
        GameEvent::InteractiveSkillReturned { .. } => "interactiveSkillReturned",
        GameEvent::FactionTokenDrawn { .. } => "factionTokenDrawn",
        GameEvent::SubsetSelectionStarted { .. } => "subsetSelectionStarted",
        GameEvent::SubsetSelectionConfirmed { .. } => "subsetSelectionConfirmed",
        GameEvent::ActionTaken { .. } => "actionTaken",
        GameEvent::Undone { .. } => "undone",
        GameEvent::PlayerEliminated { .. } => "playerEliminated",
        GameEvent::PvpCombatStarted { .. } => "pvpCombatStarted",
        GameEvent::PvpAttendanceChosen { .. } => "pvpAttendanceChosen",
        GameEvent::PvpAttackDeclared { .. } => "pvpAttackDeclared",
        GameEvent::PvpAttackPassed { .. } => "pvpAttackPassed",
        GameEvent::PvpBlockResolved { .. } => "pvpBlockResolved",
        GameEvent::PvpPhaseChanged { .. } => "pvpPhaseChanged",
        GameEvent::PvpDamageAssigned { .. } => "pvpDamageAssigned",
        GameEvent::PvpArtifactStolen { .. } => "pvpArtifactStolen",
        GameEvent::PvpForcedRetreat { .. } => "pvpForcedRetreat",
        GameEvent::PvpAttackCancelled { .. } => "pvpAttackCancelled",
        GameEvent::PvpCombatEnded { .. } => "pvpCombatEnded",
        GameEvent::MagicalSealRemoved { .. } => "magicalSealRemoved",
        GameEvent::HeroAuctionStarted { .. } => "heroAuctionStarted",
        GameEvent::HeroAuctionPicked { .. } => "heroAuctionPicked",
        GameEvent::HeroAuctionBid { .. } => "heroAuctionBid",
        GameEvent::HeroAuctionPassed { .. } => "heroAuctionPassed",
        GameEvent::HeroAuctionWon { .. } => "heroAuctionWon",
        GameEvent::InteractiveCombatDieSelected { .. } => "interactiveCombatDieSelected",
        GameEvent::InteractiveCombatDieRevealed { .. } => "interactiveCombatDieRevealed",
        GameEvent::GameEnded { .. } => "gameEnded",
    }
}

fn all_game_event_samples() -> Vec<GameEvent> {
    let player_id = PlayerId::from(SAMPLE_PLAYER_ID);
    let card_id = CardId::from(SAMPLE_CARD_ID);
    let skill_id = SkillId::from(SAMPLE_SKILL_ID);
    let unit_id = UnitId::from(SAMPLE_UNIT_ID);
    let enemy_id = EnemyId::from(SAMPLE_ENEMY_ID);
    let tactic_id = TacticId::from(TACTIC_RETHINK);
    let from = HexCoord::new(0, 0);
    let to = HexCoord::new(1, -1);

    let samples = vec![
        GameEvent::GameStarted {
            seed: 42,
            hero: Hero::Arythea,
        },
        GameEvent::TurnStarted {
            player_id: player_id.clone(),
            round: 1,
            time_of_day: TimeOfDay::Day,
        },
        GameEvent::TurnEnded {
            player_id: player_id.clone(),
        },
        GameEvent::TacticSelected {
            player_id: player_id.clone(),
            tactic_id,
        },
        // Optional skipped fields omitted
        GameEvent::CardPlayed {
            player_id: player_id.clone(),
            card_id: card_id.clone(),
            mode: CardPlayMode::Basic,
            effect_description: None,
            mana_color: None,
        },
        // Optional skipped fields populated + sideways tuple mode
        GameEvent::CardPlayed {
            player_id: player_id.clone(),
            card_id: card_id.clone(),
            mode: CardPlayMode::Sideways(SidewaysAs::Move),
            effect_description: Some(SAMPLE_DESCRIPTION.to_string()),
            mana_color: Some(BasicManaColor::Green),
        },
        GameEvent::PlayerMoved {
            player_id: player_id.clone(),
            from,
            to,
        },
        GameEvent::TileExplored {
            player_id: player_id.clone(),
            tile_id: TileId::Countryside1,
            center: to,
        },
        GameEvent::CombatStarted {
            player_id: player_id.clone(),
            hex: to,
            enemy_ids: None,
        },
        GameEvent::CombatStarted {
            player_id: player_id.clone(),
            hex: to,
            enemy_ids: Some(vec![enemy_id.clone()]),
        },
        GameEvent::CombatEnded {
            player_id: player_id.clone(),
            victory: None,
            total_fame_gained: None,
            enemies_defeated: None,
        },
        GameEvent::CombatEnded {
            player_id: player_id.clone(),
            victory: Some(true),
            total_fame_gained: Some(3),
            enemies_defeated: Some(1),
        },
        GameEvent::SiteEntered {
            player_id: player_id.clone(),
            hex: to,
            site_type: None,
        },
        GameEvent::SiteEntered {
            player_id: player_id.clone(),
            hex: to,
            site_type: Some(SiteType::Village),
        },
        GameEvent::SiteInteractionStarted {
            player_id: player_id.clone(),
            site_type: SiteType::MageTower,
        },
        GameEvent::SiteInteractionCompleted {
            player_id: player_id.clone(),
            site_type: SiteType::MageTower,
            interaction: SAMPLE_INTERACTION.to_string(),
            card_id: None,
            healing: None,
        },
        GameEvent::SiteInteractionCompleted {
            player_id: player_id.clone(),
            site_type: SiteType::Village,
            interaction: SAMPLE_INTERACTION.to_string(),
            card_id: Some(card_id.clone()),
            healing: Some(1),
        },
        GameEvent::ChoiceResolved {
            player_id: player_id.clone(),
            choice_index: 0,
            card_id: None,
            skill_id: None,
            chosen_description: None,
        },
        GameEvent::ChoiceResolved {
            player_id: player_id.clone(),
            choice_index: 1,
            card_id: Some(card_id.clone()),
            skill_id: Some(skill_id.clone()),
            chosen_description: Some(SAMPLE_DESCRIPTION.to_string()),
        },
        GameEvent::RoundEnded { round: 1 },
        GameEvent::DarknessCheck {
            round: 1,
            die_1: ManaColor::Red,
            die_2: ManaColor::Blue,
            darkness_fallen: false,
        },
        GameEvent::DarknessCheck {
            round: 2,
            die_1: ManaColor::Gold,
            die_2: ManaColor::Black,
            darkness_fallen: true,
        },
        GameEvent::EnemyDefeated {
            player_id: player_id.clone(),
            enemy_id: enemy_id.clone(),
            fame_gained: None,
        },
        GameEvent::EnemyDefeated {
            player_id: player_id.clone(),
            enemy_id: enemy_id.clone(),
            fame_gained: Some(3),
        },
        GameEvent::FameGained {
            player_id: player_id.clone(),
            amount: 2,
        },
        GameEvent::WoundTaken {
            player_id: player_id.clone(),
        },
        GameEvent::LevelUp {
            player_id: player_id.clone(),
            new_level: 2,
        },
        GameEvent::CrystalGained {
            player_id: player_id.clone(),
            color: BasicManaColor::Red,
        },
        GameEvent::UnitRecruited {
            player_id: player_id.clone(),
            unit_id: unit_id.clone(),
        },
        GameEvent::UnitActivated {
            player_id: player_id.clone(),
            unit_id: unit_id.clone(),
            effect_description: None,
        },
        GameEvent::UnitActivated {
            player_id: player_id.clone(),
            unit_id: unit_id.clone(),
            effect_description: Some(SAMPLE_DESCRIPTION.to_string()),
        },
        GameEvent::UnitWounded {
            player_id: player_id.clone(),
            unit_id: unit_id.clone(),
        },
        GameEvent::UnitDestroyed {
            player_id: player_id.clone(),
            unit_id: unit_id.clone(),
        },
        GameEvent::SkillGained {
            player_id: player_id.clone(),
            skill_id: skill_id.clone(),
        },
        GameEvent::ReputationChanged {
            player_id: player_id.clone(),
            old_value: 0,
            new_value: 1,
        },
        GameEvent::CombatPhaseChanged {
            phase: CombatPhase::Block,
            summary: None,
        },
        GameEvent::CombatPhaseChanged {
            phase: CombatPhase::Attack,
            summary: Some(SAMPLE_SUMMARY.to_string()),
        },
        GameEvent::CombatPhaseEnded {
            player_id: player_id.clone(),
            phase: CombatPhase::RangedSiege,
            summary: None,
        },
        GameEvent::BlockDeclared {
            player_id: player_id.clone(),
            enemy_id: enemy_id.clone(),
            attack_index: 0,
            block_used: 3,
            required_block: 3,
            success: true,
            enemy_fully_blocked: true,
        },
        GameEvent::AttackResolved {
            player_id: player_id.clone(),
            attack_type: CombatType::Melee,
            enemy_ids: vec![enemy_id.clone()],
            effective_attack: 4,
            total_armor: 3,
            defeated: true,
            fame_gained: 2,
        },
        GameEvent::DamageAssigned {
            player_id: player_id.clone(),
            enemy_id: enemy_id.clone(),
            attack_index: 0,
            damage: 3,
            target_unit_id: None,
            wounds: 1,
            unit_destroyed: false,
            poison: false,
            paralyze: false,
        },
        GameEvent::DamageAssigned {
            player_id: player_id.clone(),
            enemy_id,
            attack_index: 0,
            damage: 4,
            target_unit_id: Some(unit_id.clone()),
            wounds: 2,
            unit_destroyed: true,
            poison: true,
            paralyze: true,
        },
        GameEvent::SiteConquered {
            player_id: player_id.clone(),
            site_type: SiteType::Keep,
        },
        GameEvent::RewardSelected {
            player_id: player_id.clone(),
            card_id: card_id.clone(),
        },
        GameEvent::CardGained {
            player_id: player_id.clone(),
            card_id: card_id.clone(),
        },
        GameEvent::Rested {
            player_id: player_id.clone(),
        },
        GameEvent::RestCompleted {
            player_id: player_id.clone(),
        },
        GameEvent::SkillUsed {
            player_id: player_id.clone(),
            skill_id: skill_id.clone(),
            effect_description: None,
        },
        GameEvent::SkillUsed {
            player_id: player_id.clone(),
            skill_id: skill_id.clone(),
            effect_description: Some(SAMPLE_DESCRIPTION.to_string()),
        },
        GameEvent::InteractiveSkillReturned {
            player_id: player_id.clone(),
            skill_id,
        },
        GameEvent::FactionTokenDrawn {
            player_id: player_id.clone(),
            token_id: FactionTokenId::from(FIRE_GEM),
            faction: Faction::Elementalist,
        },
        GameEvent::SubsetSelectionStarted {
            player_id: player_id.clone(),
            kind: SAMPLE_SUBSET_KIND.to_string(),
        },
        GameEvent::SubsetSelectionConfirmed {
            player_id: player_id.clone(),
            kind: SAMPLE_SUBSET_KIND.to_string(),
            count: 2,
        },
        GameEvent::ActionTaken {
            player_id: player_id.clone(),
            action_type: SAMPLE_ACTION_TYPE.to_string(),
            detail: None,
        },
        GameEvent::ActionTaken {
            player_id: player_id.clone(),
            action_type: SAMPLE_ACTION_TYPE.to_string(),
            detail: Some(SAMPLE_DESCRIPTION.to_string()),
        },
        GameEvent::Undone {
            player_id: player_id.clone(),
        },
        GameEvent::PlayerEliminated {
            player_id: player_id.clone(),
            reason: mk_types::events::PLAYER_ELIMINATED_REASON_PORTAL_CLOSED_DAY_1.to_string(),
        },
        GameEvent::PvpCombatStarted {
            aggressor_id: player_id.clone(),
            defender_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            hex: to,
            is_at_fortified_site: true,
        },
        GameEvent::PvpAttendanceChosen {
            player_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            attendance: mk_types::enums::PvpDefenderAttendance::Full,
        },
        GameEvent::PvpAttendanceChosen {
            player_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            attendance: mk_types::enums::PvpDefenderAttendance::Partial,
        },
        GameEvent::PvpAttackDeclared {
            attacker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            blocker_id: player_id.clone(),
            phase: mk_types::enums::PvpCombatPhase::RangedSiege,
            total_attack: 4,
            attack_elements: mk_types::state::ElementalValues {
                fire: 4,
                ..Default::default()
            },
        },
        GameEvent::PvpAttackPassed {
            player_id: player_id.clone(),
            phase: mk_types::enums::PvpCombatPhase::RangedSiege,
            consecutive_passes: 1,
        },
        GameEvent::PvpBlockResolved {
            blocker_id: player_id.clone(),
            attacker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            phase: mk_types::enums::PvpCombatPhase::RangedSiege,
            effective_block: 4,
            damage_reduction: 2,
            remaining_damage: 2,
            swiftness_removed: false,
        },
        GameEvent::PvpPhaseChanged {
            phase: mk_types::enums::PvpCombatPhase::Melee,
            sub_phase: mk_types::enums::PvpSubPhase::Attack,
            active_player_id: player_id.clone(),
        },
        GameEvent::PvpDamageAssigned {
            attacker_id: player_id.clone(),
            blocker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            damage: 3,
            target_unit_id: Some(unit_id.clone()),
            wounds: 0,
            fortitude_negated: true,
            knocked_out: false,
        },
        GameEvent::PvpDamageAssigned {
            attacker_id: player_id.clone(),
            blocker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            damage: 2,
            target_unit_id: None,
            wounds: 1,
            fortitude_negated: false,
            knocked_out: true,
        },
        GameEvent::PvpArtifactStolen {
            attacker_id: player_id.clone(),
            blocker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            card_id,
            location: mk_types::enums::PvpArtifactLocation::Discard,
        },
        GameEvent::PvpForcedRetreat {
            attacker_id: player_id.clone(),
            blocker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            destination: to,
            damage_spent: 2,
        },
        GameEvent::PvpAttackCancelled {
            attacker_id: player_id.clone(),
            blocker_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            phase: mk_types::enums::PvpCombatPhase::Melee,
        },
        GameEvent::PvpCombatEnded {
            aggressor_id: player_id.clone(),
            defender_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            outcome: mk_types::enums::PvpCombatOutcome::VictoryByRetreat,
            victor_id: Some(player_id.clone()),
            loser_id: Some(PlayerId::from(SAMPLE_PLAYER_1_ID)),
            fame_gained: 3,
            aggressor_withdrew_to: None,
            keep_transferred: true,
        },
        GameEvent::PvpCombatEnded {
            aggressor_id: player_id.clone(),
            defender_id: PlayerId::from(SAMPLE_PLAYER_1_ID),
            outcome: mk_types::enums::PvpCombatOutcome::Draw,
            victor_id: None,
            loser_id: None,
            fame_gained: 0,
            aggressor_withdrew_to: Some(from),
            keep_transferred: false,
        },
        GameEvent::GameEnded {
            reason: SAMPLE_REASON.to_string(),
            winning_player_id: Some(player_id.clone()),
        },
        GameEvent::MagicalSealRemoved {
            player_id: player_id.clone(),
            row: 3,
            mana_color: ManaColor::Red,
        },
        GameEvent::HeroAuctionStarted {
            selection_order: vec![player_id.clone(), PlayerId::from(SAMPLE_PLAYER_1_ID)],
        },
        GameEvent::HeroAuctionPicked {
            player_id: player_id.clone(),
            hero: Hero::Arythea,
        },
        GameEvent::HeroAuctionBid {
            player_id: player_id.clone(),
            hero: Hero::Arythea,
            fame: 2,
        },
        GameEvent::HeroAuctionPassed {
            player_id: player_id.clone(),
            hero: Hero::Arythea,
        },
        GameEvent::HeroAuctionWon {
            player_id: player_id.clone(),
            hero: Hero::Arythea,
            fame_paid: 2,
        },
        GameEvent::InteractiveCombatDieSelected {
            overseer_id: player_id.clone(),
            fighting_player_id: player_id.clone(),
        },
        GameEvent::InteractiveCombatDieRevealed {
            fighting_player_id: player_id.clone(),
            phase: CombatPhase::RangedSiege,
            revealed_color: Some(ManaColor::White),
        },
        GameEvent::InteractiveCombatDieRevealed {
            fighting_player_id: player_id,
            phase: CombatPhase::Block,
            revealed_color: None,
        },
    ];

    let unique_tags: BTreeSet<&str> = samples.iter().map(game_event_tag).collect();
    assert_eq!(unique_tags.len(), 64);

    for event in &samples {
        let serialized = serde_json::to_value(event).unwrap();
        let round_tripped: GameEvent = serde_json::from_value(serialized).unwrap();
        assert_eq!(&round_tripped, event);
    }

    samples
}

fn verify_inbound_omission_and_null_deserialization() {
    // Inbound DTOs with `#[serde(default)]` must accept both omitted keys and explicit null.
    let create_omitted: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2
    }))
    .unwrap();
    assert_eq!(create_omitted.player_count, 2);
    assert!(create_omitted.scenario_id.is_none());
    assert!(create_omitted.seed.is_none());
    assert!(create_omitted.hero_id.is_none());
    assert!(create_omitted.day_night_sequence.is_none());

    let create_null: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2,
        "scenarioId": null,
        "seed": null,
        "heroId": null,
        "dayNightSequence": null,
        "customMap": null
    }))
    .unwrap();
    assert_eq!(create_null.player_count, 2);
    assert!(create_null.hero_id.is_none());
    assert!(create_null.day_night_sequence.is_none());
    assert!(create_null.custom_map.is_none());

    let create_custom_map: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2,
        "customMap": {
            "mapShape": "open3",
            "countrysideTileCount": null,
            "coreTileCount": 2,
            "cityTileCount": 1
        }
    }))
    .unwrap();
    assert_eq!(
        create_custom_map.custom_map,
        Some(CustomMapConfig {
            map_shape: Some(MapShape::Open3),
            countryside_tile_count: None,
            core_tile_count: Some(2),
            city_tile_count: Some(1),
        })
    );

    let create_custom: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2,
        "dayNightSequence": { "mode": "custom", "pattern": ["day", "day", "night"] }
    }))
    .unwrap();
    assert_eq!(
        create_custom.day_night_sequence,
        Some(DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day, TimeOfDay::Day, TimeOfDay::Night],
        })
    );

    let create_night_arrival_default: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2,
        "dayNightSequence": { "mode": "night_arrival" }
    }))
    .unwrap();
    assert_eq!(
        create_night_arrival_default.day_night_sequence,
        Some(DayNightSequence::NightArrival {
            reroll_initial_mana: true,
        })
    );

    let create_night_arrival_no_reroll: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2,
        "dayNightSequence": { "mode": "night_arrival", "rerollInitialMana": false }
    }))
    .unwrap();
    assert_eq!(
        create_night_arrival_no_reroll.day_night_sequence,
        Some(DayNightSequence::NightArrival {
            reroll_initial_mana: false,
        })
    );

    let create_darkness_is_coming: CreateGameRequest = serde_json::from_value(json!({
        "playerCount": 2,
        "dayNightSequence": { "mode": "darkness_is_coming" }
    }))
    .unwrap();
    assert_eq!(
        create_darkness_is_coming.day_night_sequence,
        Some(DayNightSequence::DarknessIsComing)
    );

    let join_omitted: JoinGameRequest = serde_json::from_value(json!({})).unwrap();
    assert!(join_omitted.session_token.is_none());
    let join_null: JoinGameRequest = serde_json::from_value(json!({
        "sessionToken": null
    }))
    .unwrap();
    assert!(join_null.session_token.is_none());

    let new_game_omitted: ClientMessage = serde_json::from_value(json!({
        "type": "new_game"
    }))
    .unwrap();
    assert!(matches!(new_game_omitted, ClientMessage::NewGame { .. }));

    let new_game_null: ClientMessage = serde_json::from_value(json!({
        "type": "new_game",
        "hero": null,
        "seed": null,
        "scenario": null,
        "launchMode": null,
        "scenarioId": null,
        "players": null,
        "enabledExpansions": null,
        "dayNightSequence": null,
        "justFameVariant": null,
        "randomCities": null,
        "pursuitVariant": null,
        "customMap": null,
        "abandonSessionId": null,
        "abandonSessionToken": null
    }))
    .unwrap();
    assert!(matches!(
        new_game_null,
        ClientMessage::NewGame {
            custom_map: None,
            ..
        }
    ));

    let create_room_null_map: ClientMessage = serde_json::from_value(json!({
        "type": "create_room",
        "playerCount": 2,
        "customMap": null
    }))
    .unwrap();
    assert!(matches!(
        create_room_null_map,
        ClientMessage::CreateRoom {
            custom_map: None,
            ..
        }
    ));

    let create_room_omitted_map: ClientMessage = serde_json::from_value(json!({
        "type": "create_room",
        "playerCount": 2
    }))
    .unwrap();
    assert!(matches!(
        create_room_omitted_map,
        ClientMessage::CreateRoom {
            custom_map: None,
            ..
        }
    ));

    let create_room_custom: ClientMessage = serde_json::from_value(json!({
        "type": "create_room",
        "playerCount": 2,
        "dayNightSequence": { "mode": "all_night" }
    }))
    .unwrap();
    assert!(matches!(
        create_room_custom,
        ClientMessage::CreateRoom {
            day_night_sequence: Some(DayNightSequence::AllNight),
            ..
        }
    ));

    let new_game_night_arrival: ClientMessage = serde_json::from_value(json!({
        "type": "new_game",
        "dayNightSequence": { "mode": "night_arrival", "rerollInitialMana": false }
    }))
    .unwrap();
    assert!(matches!(
        new_game_night_arrival,
        ClientMessage::NewGame {
            day_night_sequence: Some(DayNightSequence::NightArrival {
                reroll_initial_mana: false,
            }),
            ..
        }
    ));

    let create_room_night_arrival_default: ClientMessage = serde_json::from_value(json!({
        "type": "create_room",
        "playerCount": 2,
        "dayNightSequence": { "mode": "night_arrival" }
    }))
    .unwrap();
    assert!(matches!(
        create_room_night_arrival_default,
        ClientMessage::CreateRoom {
            day_night_sequence: Some(DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            }),
            ..
        }
    ));

    let new_game_darkness_is_coming: ClientMessage = serde_json::from_value(json!({
        "type": "new_game",
        "dayNightSequence": { "mode": "darkness_is_coming" }
    }))
    .unwrap();
    assert!(matches!(
        new_game_darkness_is_coming,
        ClientMessage::NewGame {
            day_night_sequence: Some(DayNightSequence::DarknessIsComing),
            ..
        }
    ));

    let create_room_darkness_is_coming: ClientMessage = serde_json::from_value(json!({
        "type": "create_room",
        "playerCount": 2,
        "dayNightSequence": { "mode": "darkness_is_coming" }
    }))
    .unwrap();
    assert!(matches!(
        create_room_darkness_is_coming,
        ClientMessage::CreateRoom {
            day_night_sequence: Some(DayNightSequence::DarknessIsComing),
            ..
        }
    ));

    let pay_heroes: ClientMessage = serde_json::from_value(json!({
        "type": "action",
        "action": "PayHeroesAssaultInfluence",
        "epoch": 0
    }))
    .unwrap();
    assert!(matches!(
        pay_heroes,
        ClientMessage::Action {
            action: LegalAction::PayHeroesAssaultInfluence,
            epoch: 0
        }
    ));

    let dev_fixture_empty: ClientMessage =
        serde_json::from_value(json!({ "type": "dev_launch_fixture" })).unwrap();
    assert!(matches!(
        dev_fixture_empty,
        ClientMessage::DevLaunchFixture { .. }
    ));

    let dev_fixture_null: ClientMessage = serde_json::from_value(json!({
        "type": "dev_launch_fixture",
        "hero": null,
        "seed": null,
        "scenario": null,
        "launchMode": null,
        "scenarioId": null,
        "players": null,
        "enabledExpansions": null,
        "dayNightSequence": null,
        "balancedDevelopment": null,
        "abandonSessionId": null,
        "abandonSessionToken": null
    }))
    .unwrap();
    assert!(matches!(
        dev_fixture_null,
        ClientMessage::DevLaunchFixture { .. }
    ));

    let dev_fixture_restart_opts: ClientMessage = serde_json::from_value(json!({
        "type": "dev_launch_fixture",
        "launchMode": "hotseat",
        "scenarioId": "full_cooperation_2p",
        "dayNightSequence": { "mode": "all_night" },
        "balancedDevelopment": true
    }))
    .unwrap();
    assert!(matches!(
        dev_fixture_restart_opts,
        ClientMessage::DevLaunchFixture {
            day_night_sequence: Some(DayNightSequence::AllNight),
            balanced_development: Some(true),
            ..
        }
    ));
}

#[tokio::test]
async fn websocket_contract_fixture() {
    verify_inbound_omission_and_null_deserialization();
    let legal_actions = all_legal_action_samples();
    let events = all_game_event_samples();

    let rooms = Arc::new(Mutex::new(RoomRegistry::new()));
    let app = build_router(
        Arc::clone(&rooms),
        Arc::new(Mutex::new(LocalSessionRegistry::new())),
        None,
        false,
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "ws://{}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let (mut solo, _) = connect_async(&url).await.unwrap();
    let hello = ws_recv_json(&mut solo).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["protocolVersion"], PROTOCOL_VERSION);
    ws_send_json(
        &mut solo,
        json!({ "type": "new_game", "hero": "arythea", "seed": 42 }),
    )
    .await;
    let mut local_session = ws_recv_json(&mut solo).await;
    assert_eq!(local_session["type"], "local_session_created");
    replace_generated_id(&mut local_session["sessionId"], FIXTURE_SESSION_ID);
    replace_generated_id(&mut local_session["sessionToken"], FIXTURE_SESSION_TOKEN);

    let initial = ws_recv_json(&mut solo).await;
    assert_eq!(initial["type"], MSG_STATE_UPDATE);
    let select_rethink = json!({ "SelectTactic": { "tactic_id": TACTIC_RETHINK } });
    let select_tactic = initial["legal_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| **action == select_rethink)
        .expect("initial snapshot must offer Rethink");
    let action_frame =
        json!({ "type": "action", "epoch": initial["epoch"], "action": select_tactic });
    ws_send_json(&mut solo, action_frame.clone()).await;
    let pending = ws_recv_json(&mut solo).await;
    assert_eq!(pending["type"], MSG_STATE_UPDATE);
    assert_eq!(
        pending["epoch"].as_u64().unwrap(),
        initial["epoch"].as_u64().unwrap() + 1
    );
    assert_eq!(
        pending["state"]["players"][0]["pending"]["kind"],
        TACTIC_RETHINK
    );

    ws_send_json(&mut solo, action_frame.clone()).await;
    let stale_error = ws_recv_json(&mut solo).await;
    assert_eq!(stale_error["errorCode"], ERR_STALE_EPOCH);

    let confirm = pending["legal_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action.as_str() == Some(SUBSET_CONFIRM))
        .expect("Rethink must offer a confirm action");
    let confirm_frame = json!({ "type": "action", "epoch": pending["epoch"], "action": confirm });
    ws_send_json(&mut solo, confirm_frame.clone()).await;
    let resolved = ws_recv_json(&mut solo).await;
    assert_eq!(resolved["type"], MSG_STATE_UPDATE);
    assert!(resolved["state"]["players"][0]["pending"].is_null());

    ws_send_json(&mut solo, json!({ "type": "ping" })).await;
    let pong = ws_recv_json(&mut solo).await;
    assert_eq!(pong["type"], "pong");

    let dev_launch_fixture = json!({
        "type": "dev_launch_fixture",
        "hero": "arythea",
        "seed": 99
    });
    ws_send_json(&mut solo, dev_launch_fixture.clone()).await;
    let debug_unavailable_error = ws_recv_json(&mut solo).await;
    assert_eq!(debug_unavailable_error["type"], "error");
    assert_eq!(debug_unavailable_error["errorCode"], ERR_DEBUG_UNAVAILABLE);

    let (mut online, _) = connect_async(&url).await.unwrap();
    assert_eq!(ws_recv_json(&mut online).await["type"], "hello");
    ws_send_json(
        &mut online,
        json!({ "type": "create_room", "playerCount": 2, "seed": 42 }),
    )
    .await;
    let mut joined = ws_recv_json(&mut online).await;
    let mut lobby_update = ws_recv_json(&mut online).await;
    assert_eq!(joined["type"], "session_joined");
    assert_eq!(lobby_update["type"], "lobby_update");
    assert_eq!(joined["gameId"], joined["lobby"]["gameId"]);
    assert_eq!(joined["lobby"], lobby_update["lobby"]);
    let actual_room_id = joined["gameId"].as_str().unwrap().to_string();

    // Complete 2-player online startup to capture `game_started` and a redacted opponent snapshot.
    ws_send_json(&mut online, json!({ "type": "select_hero", "heroId": "arythea" })).await;
    let p0_lobby_after_hero = ws_recv_json(&mut online).await;
    assert_eq!(p0_lobby_after_hero["type"], "lobby_update");

    let (mut online_p2, _) = connect_async(&url).await.unwrap();
    assert_eq!(ws_recv_json(&mut online_p2).await["type"], "hello");
    ws_send_json(
        &mut online_p2,
        json!({ "type": "join_game", "gameId": actual_room_id }),
    )
    .await;
    let p2_joined = ws_recv_json(&mut online_p2).await;
    let p2_lobby = ws_recv_json(&mut online_p2).await;
    assert_eq!(p2_joined["type"], "session_joined");
    assert_eq!(p2_lobby["type"], "lobby_update");
    let p0_lobby_after_p2_join = ws_recv_json(&mut online).await;
    assert_eq!(p0_lobby_after_p2_join["type"], "lobby_update");

    ws_send_json(&mut online_p2, json!({ "type": "select_hero", "heroId": "tovak" })).await;
    let p0_lobby_started = ws_recv_json(&mut online).await;
    assert_eq!(p0_lobby_started["type"], "lobby_update");
    let mut game_started = ws_recv_json(&mut online).await;
    assert_eq!(game_started["type"], "game_started");
    let redacted_state_update = ws_recv_json(&mut online).await;
    assert_eq!(redacted_state_update["type"], MSG_STATE_UPDATE);
    assert_eq!(redacted_state_update["state"]["viewerPlayerId"], SAMPLE_PLAYER_ID);
    assert!(
        !redacted_state_update["state"]["players"][0]["hand"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(redacted_state_update["state"]["players"][1]["hand"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(
        redacted_state_update["state"]["players"][1]["handCount"]
            .as_u64()
            .unwrap()
            > 0
    );

    // Drain online_p2's lobby_update, game_started, and initial state_update, then drive a live cooperative
    // assault proposal/cancel round-trip to capture authoritative pendingCooperativeAssault wire frames.
    let p2_lobby_started = ws_recv_json(&mut online_p2).await;
    assert_eq!(p2_lobby_started["type"], "lobby_update");
    let p2_game_started = ws_recv_json(&mut online_p2).await;
    assert_eq!(p2_game_started["type"], "game_started");
    let p2_initial_update = ws_recv_json(&mut online_p2).await;
    assert_eq!(p2_initial_update["type"], MSG_STATE_UPDATE);

    let city_coord = HexCoord::new(2, 0);
    {
        let mut registry = rooms.lock().await;
        registry.mutate_room_game_and_broadcast(&actual_room_id, |state, _undo| {
            state.round_phase = RoundPhase::PlayerTurns;
            state.current_player_index = 0;
            for player in &mut state.players {
                player.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
                player.flags.insert(PlayerFlags::TACTIC_FLIPPED);
            }
            let neighbors = city_coord.neighbors();
            state.players[0].position = Some(neighbors[0]);
            state.players[1].position = Some(neighbors[1]);

            let enemies = [
                HexEnemy {
                    token_id: EnemyTokenId::from(SAMPLE_GUARDSMEN_TOKEN),
                    color: EnemyColor::Gray,
                    is_revealed: true,
                },
                HexEnemy {
                    token_id: EnemyTokenId::from(SAMPLE_PROWLERS_TOKEN),
                    color: EnemyColor::Gray,
                    is_revealed: true,
                },
            ]
            .into_iter()
            .collect();
            state.map.hexes.insert(
                city_coord.key(),
                HexState {
                    coord: city_coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::Core6BlueCity,
                    site: Some(Site {
                        site_type: SiteType::City,
                        owner: None,
                        is_conquered: false,
                        is_burned: false,
                        is_secret: false,
                        city_color: Some(BasicManaColor::Blue),
                        mine_color: None,
                        deep_mine_colors: None,
                    }),
                    rampaging_enemies: Default::default(),
                    enemies,
                    ruins_token: None,
                    shield_tokens: Vec::new(),
                },
            );
        });
    }

    let p0_ready = ws_recv_json(&mut online).await;
    let _p1_ready = ws_recv_json(&mut online_p2).await;
    let propose_action = p0_ready["legal_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a.get("ProposeCooperativeAssault").is_some())
        .cloned()
        .expect("player_0 must be offered ProposeCooperativeAssault");
    ws_send_json(
        &mut online,
        json!({ "type": "action", "epoch": p0_ready["epoch"], "action": propose_action }),
    )
    .await;

    let cooperative_proposer_pending = ws_recv_json(&mut online).await;
    let cooperative_responder_pending = ws_recv_json(&mut online_p2).await;
    assert_eq!(cooperative_proposer_pending["state"]["viewerPlayerId"], SAMPLE_PLAYER_ID);
    assert_eq!(cooperative_responder_pending["state"]["viewerPlayerId"], SAMPLE_PLAYER_1_ID);
    assert_eq!(
        cooperative_proposer_pending["state"]["pendingCooperativeAssault"]["initiatorId"],
        SAMPLE_PLAYER_ID,
        "unexpected proposer frame: {cooperative_proposer_pending}"
    );
    assert_eq!(
        cooperative_responder_pending["state"]["pendingCooperativeAssault"]["cityColor"],
        "blue",
        "unexpected responder frame: {cooperative_responder_pending}"
    );
    assert!(cooperative_responder_pending["state"]["players"][0]["hand"]
        .as_array()
        .unwrap()
        .is_empty());

    // Cancel from proposer and verify proposal clears
    let cancel_action = cooperative_proposer_pending["legal_actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a.as_str() == Some("CancelCooperativeProposal"))
        .cloned()
        .expect("proposer must be offered CancelCooperativeProposal");
    ws_send_json(
        &mut online,
        json!({ "type": "action", "epoch": cooperative_proposer_pending["epoch"], "action": cancel_action }),
    )
    .await;
    let p0_after_cancel = ws_recv_json(&mut online).await;
    let p1_after_cancel = ws_recv_json(&mut online_p2).await;
    assert_eq!(p0_after_cancel["type"], MSG_STATE_UPDATE);
    assert_eq!(p0_after_cancel["state"]["viewerPlayerId"], SAMPLE_PLAYER_ID);
    assert!(p0_after_cancel["state"].get("pendingCooperativeAssault").is_none());
    assert_eq!(p1_after_cancel["type"], MSG_STATE_UPDATE);
    assert_eq!(p1_after_cancel["state"]["viewerPlayerId"], SAMPLE_PLAYER_1_ID);
    assert!(p1_after_cancel["state"].get("pendingCooperativeAssault").is_none());
    assert!(
        !p1_after_cancel["legal_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|action| action.get("RespondToCooperativeProposal").is_some()),
        "cancelled proposal must remove responder actions: {p1_after_cancel}"
    );

    replace_generated_id(&mut joined["gameId"], FIXTURE_ROOM_ID);
    replace_generated_id(&mut joined["sessionToken"], FIXTURE_SESSION_TOKEN);
    replace_generated_id(&mut joined["lobby"]["gameId"], FIXTURE_ROOM_ID);
    replace_generated_id(&mut lobby_update["lobby"]["gameId"], FIXTURE_ROOM_ID);
    replace_generated_id(&mut game_started["gameId"], FIXTURE_ROOM_ID);

    let (mut idle, _) = connect_async(&url).await.unwrap();
    assert_eq!(ws_recv_json(&mut idle).await["type"], "hello");
    ws_send_json(&mut idle, action_frame.clone()).await;
    let plain_error = ws_recv_json(&mut idle).await;
    assert_eq!(plain_error["type"], "error");
    assert!(plain_error.get("errorCode").is_none());

    // Verify WS rejects out-of-range customMap counts and training drills with ERR_INVALID_MAP_CONFIG.
    ws_send_json(
        &mut idle,
        json!({
            "type": "new_game",
            "hero": "arythea",
            "scenarioId": SCENARIO_SOLO_CONQUEST,
            "customMap": { "countrysideTileCount": 12 }
        }),
    )
    .await;
    let err_cs = ws_recv_json(&mut idle).await;
    assert_eq!(err_cs["type"], "error");
    assert_eq!(err_cs["errorCode"], ERR_INVALID_MAP_CONFIG);

    for bad_map in [
        json!({ "coreTileCount": 5 }),
        json!({ "cityTileCount": 5 }),
    ] {
        ws_send_json(
            &mut idle,
            json!({
                "type": "new_game",
                "hero": "arythea",
                "scenarioId": SCENARIO_SOLO_CONQUEST,
                "customMap": bad_map
            }),
        )
        .await;
        let err_msg = ws_recv_json(&mut idle).await;
        assert_eq!(err_msg["type"], "error");
        assert_eq!(err_msg["errorCode"], ERR_INVALID_MAP_CONFIG);
    }

    ws_send_json(
        &mut idle,
        json!({
            "type": "new_game",
            "hero": "arythea",
            "scenario": mk_env::training_scenario::PRESET_EXPLORATION_TINY,
            "customMap": { "mapShape": "open3" }
        }),
    )
    .await;
    let err_drill = ws_recv_json(&mut idle).await;
    assert_eq!(err_drill["type"], "error");
    assert_eq!(err_drill["errorCode"], ERR_INVALID_MAP_CONFIG);

    server.abort();

    let sample_lobby = LobbyState {
        game_id: FIXTURE_ROOM_ID.to_string(),
        scenario_id: SCENARIO_FULL_CONQUEST_2P.to_string(),
        player_count: 2,
        status: LobbyStatus::Lobby,
        slots: vec![
            LobbySlot {
                player_id: Some(SAMPLE_PLAYER_ID.to_string()),
                hero_id: Some(Hero::Arythea),
                team: None,
                team_confirmed: None,
                ready: true,
            },
            LobbySlot {
                player_id: None,
                hero_id: None,
                team: None,
                team_confirmed: None,
                ready: false,
            },
        ],
        day_night_sequence: Some(DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day, TimeOfDay::Day, TimeOfDay::Night],
        }),
        balanced_development: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        action_upgrades: false,
        rampage_variant: RampageVariant::None,
        draft_at_start: false,
        interactive_combat_enabled: false,
        volkare_camp_tile: None,
        city_level: None,
        starting_level: None,
        higher_level_influence_per_level: None,
        volkare_combat_level: None,
        volkare_race_level: None,
        variants: None,
        megapolis: None,
        enabled_expansions: Vec::new(),
        auction_heroes: false,
        friendly_variants: None,
        custom_map: None,
    };
    let http_bootstrap = RoomBootstrapResponse {
        protocol_version: PROTOCOL_VERSION,
        game_id: FIXTURE_ROOM_ID.to_string(),
        player_id: SAMPLE_PLAYER_ID.to_string(),
        session_token: FIXTURE_SESSION_TOKEN.to_string(),
        lobby: sample_lobby.clone(),
    };
    let http_room_state = RoomStateResponse {
        lobby: sample_lobby,
    };
    let http_error = HttpErrorResponse {
        error: ERR_INVALID_PAYLOAD.to_string(),
        message: "invalid payload".to_string(),
    };

    // Real ended 2-player Full Conquest ClientGameState with populated FinalScoreResult
    let mut ended_game = mk_engine::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    ended_game.players[0].fame = 24;
    ended_game.players[1].fame = 18;
    let p0_id = ended_game.players[0].id.clone();
    let score_result = mk_engine::scoring::calculate_final_scores(&ended_game);
    ended_game.game_ended = true;
    ended_game.phase = mk_types::enums::GamePhase::End;
    ended_game.winning_player_id = Some(p0_id.clone());
    ended_game.final_score_result = Some(score_result);
    let ended_state = mk_engine::client_state::to_client_state(&ended_game, &p0_id);

    // Real Solo Conquest ClientGameState with a Custom [Day, Day, Night] sequence,
    // locking the client's setup preview helper to Rust's authoritative roundSchedule.
    let mut custom_day_night_cfg = mk_data::scenarios::solo_conquest();
    custom_day_night_cfg.day_night_sequence = DayNightSequence::Custom {
        pattern: vec![TimeOfDay::Day, TimeOfDay::Day, TimeOfDay::Night],
    };
    let custom_day_night_game = mk_engine::setup::create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        custom_day_night_cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    let custom_p0_id = custom_day_night_game.players[0].id.clone();
    let custom_day_night_state =
        mk_engine::client_state::to_client_state(&custom_day_night_game, &custom_p0_id);

    // Real Solo Conquest ClientGameState with Night Arrival (rerollInitialMana: true),
    // locking the client's setup preview & wire decoder to Rust's authoritative output.
    let mut night_arrival_cfg = mk_data::scenarios::solo_conquest();
    night_arrival_cfg.day_night_sequence = DayNightSequence::NightArrival {
        reroll_initial_mana: true,
    };
    let night_arrival_game = mk_engine::setup::create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        night_arrival_cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    let night_arrival_p0_id = night_arrival_game.players[0].id.clone();
    let night_arrival_state =
        mk_engine::client_state::to_client_state(&night_arrival_game, &night_arrival_p0_id);
    assert_eq!(night_arrival_state.time_of_day, TimeOfDay::Night);
    assert_eq!(
        night_arrival_state.day_night_sequence,
        Some(DayNightSequence::NightArrival {
            reroll_initial_mana: true,
        })
    );
    assert_eq!(
        night_arrival_state.round_schedule,
        Some(vec![
            TimeOfDay::Night,
            TimeOfDay::Day,
            TimeOfDay::Night,
            TimeOfDay::Day,
            TimeOfDay::Night,
            TimeOfDay::Day,
        ])
    );
    assert!(night_arrival_state
        .source
        .dice
        .iter()
        .all(|d| d.color.is_basic() && !d.is_depleted));

    // Real Solo Conquest ClientGameState with Darkness is Coming (before and after nightfall),
    // verifying roundSchedule is omitted and darknessFallen serializes only once Night falls.
    let mut darkness_cfg = mk_data::scenarios::solo_conquest();
    darkness_cfg.day_night_sequence = DayNightSequence::DarknessIsComing;
    let mut darkness_game = mk_engine::setup::create_solo_game_with_scenario(
        42,
        Hero::Arythea,
        darkness_cfg,
        mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
    );
    let darkness_p0_id = darkness_game.players[0].id.clone();
    let darkness_is_coming_state =
        mk_engine::client_state::to_client_state(&darkness_game, &darkness_p0_id);
    assert_eq!(darkness_is_coming_state.time_of_day, TimeOfDay::Day);
    assert_eq!(
        darkness_is_coming_state.day_night_sequence,
        Some(DayNightSequence::DarknessIsComing)
    );
    assert_eq!(darkness_is_coming_state.round_schedule, None);
    assert!(!darkness_is_coming_state.darkness_fallen);
    let darkness_day_json = serde_json::to_value(&darkness_is_coming_state).unwrap();
    assert!(darkness_day_json.get("roundSchedule").is_none());
    assert!(darkness_day_json.get("darknessFallen").is_none());

    darkness_game.round = 2;
    darkness_game.time_of_day = TimeOfDay::Night;
    darkness_game.darkness_fallen = true;
    let darkness_is_coming_fallen_state =
        mk_engine::client_state::to_client_state(&darkness_game, &darkness_p0_id);
    assert_eq!(darkness_is_coming_fallen_state.time_of_day, TimeOfDay::Night);
    assert_eq!(darkness_is_coming_fallen_state.round_schedule, None);
    assert!(darkness_is_coming_fallen_state.darkness_fallen);
    let darkness_night_json = serde_json::to_value(&darkness_is_coming_fallen_state).unwrap();
    assert!(darkness_night_json.get("roundSchedule").is_none());
    assert_eq!(darkness_night_json["darknessFallen"], json!(true));

    if let Some(path) = std::env::var_os(FIXTURE_PATH_ENV) {
        let fixture = json!({
            "hello": hello,
            "localSession": local_session,
            "initial": initial,
            "action": action_frame,
            "staleError": stale_error,
            "devLaunchFixture": dev_launch_fixture,
            "debugUnavailableError": debug_unavailable_error,
            "pending": pending,
            "confirm": confirm_frame,
            "resolved": resolved,
            "pong": pong,
            "joined": joined,
            "lobbyUpdate": lobby_update,
            "gameStarted": game_started,
            "redactedStateUpdate": redacted_state_update,
            "cooperativeProposerPending": cooperative_proposer_pending,
            "cooperativeResponderPending": cooperative_responder_pending,
            "plainError": plain_error,
            "contractSamples": {
                "legalActions": legal_actions,
                "events": events,
                "httpBootstrap": http_bootstrap,
                "httpRoomState": http_room_state,
                "httpError": http_error,
                "endedState": ended_state,
                "customDayNightState": custom_day_night_state,
                "nightArrivalState": night_arrival_state,
                "darknessIsComingState": darkness_is_coming_state,
                "darknessIsComingFallenState": darkness_is_coming_fallen_state
            }
        });
        std::fs::write(path, fixture.to_string()).expect("write Rust WebSocket fixture");
    }
}

#[tokio::test]
async fn darkness_is_coming_propagates_over_http_and_websocket() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use mk_server::protocol::PROTOCOL_VERSION_HEADER;
    use tower::ServiceExt;

    let registry = Arc::new(Mutex::new(RoomRegistry::new()));
    let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
    let app = build_router(registry.clone(), local_sessions.clone(), None, false);

    // 1. HTTP POST /games propagates darkness_is_coming in LobbyState.
    let req = Request::builder()
        .method("POST")
        .uri("/games")
        .header("content-type", "application/json")
        .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
        .body(Body::from(
            json!({
                "playerCount": 2,
                "heroId": "arythea",
                "dayNightSequence": { "mode": "darkness_is_coming" }
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        body["lobby"]["dayNightSequence"],
        json!({ "mode": "darkness_is_coming" })
    );

    // 2. WebSocket NewGame initializes Round 1 Day, Day tactics, omits roundSchedule & darknessFallen.
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let ws_url = format!(
        "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
    );
    let (mut ws, _) = connect_async(&ws_url).await.expect("connect ws");
    let _hello = ws_recv_json(&mut ws).await;

    ws_send_json(
        &mut ws,
        json!({
            "type": "new_game",
            "hero": "arythea",
            "seed": 42,
            "scenarioId": mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            "dayNightSequence": { "mode": "darkness_is_coming" }
        }),
    )
    .await;

    let _local_session = ws_recv_json(&mut ws).await;
    let snap = ws_recv_json(&mut ws).await;
    assert_eq!(snap["type"], MSG_STATE_UPDATE);
    assert_eq!(snap["state"]["timeOfDay"], "day");
    assert_eq!(
        snap["state"]["dayNightSequence"],
        json!({ "mode": "darkness_is_coming" })
    );
    assert!(
        snap["state"].get("roundSchedule").is_none(),
        "Darkness is Coming must omit roundSchedule on the wire"
    );
    assert!(
        snap["state"].get("darknessFallen").is_none(),
        "Darkness is Coming must omit darknessFallen before nightfall"
    );
    let actions = snap["legal_actions"].as_array().unwrap();
    assert!(
        actions
            .iter()
            .any(|a| a["SelectTactic"]["tactic_id"] == TACTIC_EARLY_BIRD),
        "Round 1 Darkness is Coming must offer Day tactics"
    );

    server_task.abort();
}

#[tokio::test]
async fn night_arrival_propagates_over_http_and_websocket() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use mk_data::tactics::TACTIC_FROM_THE_DUSK;
    use mk_server::protocol::PROTOCOL_VERSION_HEADER;
    use tower::ServiceExt;

    let registry = Arc::new(Mutex::new(RoomRegistry::new()));
    let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
    let app = build_router(registry.clone(), local_sessions.clone(), None, false);

    // 1. HTTP POST /games with omitted rerollInitialMana defaults to true in LobbyState.
    let default_req = Request::builder()
        .method("POST")
        .uri("/games")
        .header("content-type", "application/json")
        .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
        .body(Body::from(
            json!({
                "playerCount": 2,
                "heroId": "arythea",
                "dayNightSequence": { "mode": "night_arrival" }
            })
            .to_string(),
        ))
        .unwrap();
    let default_resp = app.clone().oneshot(default_req).await.unwrap();
    assert_eq!(default_resp.status(), StatusCode::CREATED);
    let default_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(default_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        default_body["lobby"]["dayNightSequence"],
        json!({ "mode": "night_arrival", "rerollInitialMana": true })
    );

    // 2. HTTP POST /games preserves rerollInitialMana: false.
    let false_req = Request::builder()
        .method("POST")
        .uri("/games")
        .header("content-type", "application/json")
        .header(PROTOCOL_VERSION_HEADER, PROTOCOL_VERSION.to_string())
        .body(Body::from(
            json!({
                "playerCount": 2,
                "heroId": "arythea",
                "dayNightSequence": { "mode": "night_arrival", "rerollInitialMana": false }
            })
            .to_string(),
        ))
        .unwrap();
    let false_resp = app.clone().oneshot(false_req).await.unwrap();
    assert_eq!(false_resp.status(), StatusCode::CREATED);
    let false_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(false_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        false_body["lobby"]["dayNightSequence"],
        json!({ "mode": "night_arrival", "rerollInitialMana": false })
    );

    // 3. WebSocket NewGame initializes Round 1 Night, Night tactics, all-basic dice, and [night, day, ...] schedule.
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let ws_url = format!(
        "ws://{addr}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}"
    );
    let (mut ws, _) = connect_async(&ws_url).await.expect("connect ws");
    let _hello = ws_recv_json(&mut ws).await;

    ws_send_json(
        &mut ws,
        json!({
            "type": "new_game",
            "hero": "arythea",
            "seed": 42,
            "scenarioId": mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            "dayNightSequence": { "mode": "night_arrival" }
        }),
    )
    .await;

    let _local_session = ws_recv_json(&mut ws).await;
    let snap = ws_recv_json(&mut ws).await;
    assert_eq!(snap["type"], MSG_STATE_UPDATE);
    assert_eq!(snap["state"]["timeOfDay"], "night");
    assert_eq!(
        snap["state"]["dayNightSequence"],
        json!({ "mode": "night_arrival", "rerollInitialMana": true })
    );
    assert_eq!(
        snap["state"]["roundSchedule"],
        json!(["night", "day", "night", "day", "night", "day"])
    );
    let dice = snap["state"]["source"]["dice"].as_array().unwrap();
    assert!(
        dice.iter()
            .all(|d| d["color"] != "gold" && d["color"] != "black" && d["isDepleted"] == false),
        "Night Arrival with default rerollInitialMana=true must emit only basic active dice: {dice:?}"
    );
    let actions = snap["legal_actions"].as_array().unwrap();
    assert!(
        actions
            .iter()
            .any(|a| a["SelectTactic"]["tactic_id"] == TACTIC_FROM_THE_DUSK),
        "Round 1 Night Arrival must offer Night tactics"
    );

    server_task.abort();
}

#[tokio::test]
async fn dev_launch_fixture_and_raw_scenario_gating() {
    use mk_env::training_scenario::PRESET_EXPLORATION;

    let combat_json =
        r#"{"type":"CombatDrill","enemy_tokens":["diggers_1"],"is_fortified":false}"#;
    let exploration_json = r#"{"type":"ExplorationDrill","countryside_count":3,"core_tile_count":1,"starting_move_points":10}"#;

    // 1. Disabled server (dev_debug_enabled = false):
    //    - Rejects DevLaunchFixture and raw-JSON NewGame with ERR_DEBUG_UNAVAILABLE, preserving session.
    //    - Still accepts public named presets (e.g. "exploration").
    let disabled_app = build_router(
        Arc::new(Mutex::new(RoomRegistry::new())),
        Arc::new(Mutex::new(LocalSessionRegistry::new())),
        None,
        false,
    );
    let disabled_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let disabled_url = format!(
        "ws://{}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
        disabled_listener.local_addr().unwrap()
    );
    let disabled_server =
        tokio::spawn(async move { axum::serve(disabled_listener, disabled_app).await.unwrap() });

    let (mut disabled_ws, _) = connect_async(&disabled_url).await.unwrap();
    let _ = ws_recv_json(&mut disabled_ws).await;
    ws_send_json(
        &mut disabled_ws,
        json!({ "type": "new_game", "hero": "arythea", "seed": 42 }),
    )
    .await;
    let _ = ws_recv_json(&mut disabled_ws).await;
    let initial = ws_recv_json(&mut disabled_ws).await;
    assert_eq!(initial["type"], MSG_STATE_UPDATE);
    let initial_epoch = initial["epoch"].as_u64().unwrap();

    ws_send_json(
        &mut disabled_ws,
        json!({ "type": "dev_launch_fixture", "hero": "arythea", "seed": 123 }),
    )
    .await;
    let err = ws_recv_json(&mut disabled_ws).await;
    assert_eq!(err["type"], "error");
    assert_eq!(err["errorCode"], ERR_DEBUG_UNAVAILABLE);

    ws_send_json(
        &mut disabled_ws,
        json!({ "type": "new_game", "hero": "arythea", "seed": 123, "scenario": combat_json }),
    )
    .await;
    let err = ws_recv_json(&mut disabled_ws).await;
    assert_eq!(err["type"], "error");
    assert_eq!(err["errorCode"], ERR_DEBUG_UNAVAILABLE);

    // Existing local session and epoch must remain intact.
    let select_rethink = json!({ "SelectTactic": { "tactic_id": TACTIC_RETHINK } });
    ws_send_json(
        &mut disabled_ws,
        json!({ "type": "action", "epoch": initial_epoch, "action": select_rethink }),
    )
    .await;
    let after_action = ws_recv_json(&mut disabled_ws).await;
    assert_eq!(after_action["type"], MSG_STATE_UPDATE);
    assert_eq!(after_action["epoch"].as_u64().unwrap(), initial_epoch + 1);

    // Public named presets still work when dev debug is disabled.
    ws_send_json(
        &mut disabled_ws,
        json!({ "type": "new_game", "hero": "arythea", "seed": 7, "scenario": PRESET_EXPLORATION }),
    )
    .await;
    let preset_session = ws_recv_json(&mut disabled_ws).await;
    assert_eq!(preset_session["type"], "local_session_created");
    let preset_state = ws_recv_json(&mut disabled_ws).await;
    assert_eq!(preset_state["type"], MSG_STATE_UPDATE);
    assert_eq!(preset_state["epoch"].as_u64().unwrap(), 0);
    disabled_server.abort();

    // 2. Enabled server (dev_debug_enabled = true):
    let enabled_rooms = Arc::new(Mutex::new(RoomRegistry::new()));
    let enabled_app = build_router(
        Arc::clone(&enabled_rooms),
        Arc::new(Mutex::new(LocalSessionRegistry::new())),
        None,
        true,
    );
    let enabled_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let enabled_url = format!(
        "ws://{}/ws?{PROTOCOL_VERSION_QUERY_PARAM}={PROTOCOL_VERSION}",
        enabled_listener.local_addr().unwrap()
    );
    let enabled_server =
        tokio::spawn(async move { axum::serve(enabled_listener, enabled_app).await.unwrap() });

    // 2a. Fresh socket with no local_binding rejects DevLaunchFixture.
    let (mut fresh_ws, _) = connect_async(&enabled_url).await.unwrap();
    let _ = ws_recv_json(&mut fresh_ws).await;
    ws_send_json(
        &mut fresh_ws,
        json!({ "type": "dev_launch_fixture", "hero": "arythea", "seed": 42 }),
    )
    .await;
    let err = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(err["errorCode"], ERR_DEBUG_UNAVAILABLE);

    // 2b. Online room session rejects DevLaunchFixture and raw-JSON NewGame.
    let (mut room_ws, _) = connect_async(&enabled_url).await.unwrap();
    let _ = ws_recv_json(&mut room_ws).await;
    ws_send_json(
        &mut room_ws,
        json!({
            "type": "create_room",
            "playerCount": 2,
            "heroId": "arythea",
            "seed": 55
        }),
    )
    .await;
    let joined = ws_recv_json(&mut room_ws).await;
    assert_eq!(joined["type"], "session_joined");
    let lobby_update = ws_recv_json(&mut room_ws).await;
    assert_eq!(lobby_update["type"], "lobby_update");
    let room_id = joined["gameId"].as_str().unwrap().to_string();

    ws_send_json(
        &mut room_ws,
        json!({ "type": "dev_launch_fixture", "hero": "arythea", "seed": 99 }),
    )
    .await;
    let err = ws_recv_json(&mut room_ws).await;
    assert_eq!(err["errorCode"], ERR_DEBUG_UNAVAILABLE);

    ws_send_json(
        &mut room_ws,
        json!({ "type": "new_game", "hero": "arythea", "seed": 99, "scenario": combat_json }),
    )
    .await;
    let err = ws_recv_json(&mut room_ws).await;
    assert_eq!(err["errorCode"], ERR_DEBUG_UNAVAILABLE);
    assert!(enabled_rooms.lock().await.get_lobby(&room_id).is_ok());

    // 2c. Enabled local session launches CombatDrill, ExplorationDrill, and custom-seed restart,
    //     and returns ERR_INVALID_PAYLOAD on malformed inputs without dropping the active session.
    ws_send_json(
        &mut fresh_ws,
        json!({ "type": "new_game", "hero": "arythea", "seed": 11 }),
    )
    .await;
    let _ = ws_recv_json(&mut fresh_ws).await;
    let base_snap = ws_recv_json(&mut fresh_ws).await;
    let base_epoch = base_snap["epoch"].as_u64().unwrap();

    // LaunchMode::Online rejected.
    ws_send_json(
        &mut fresh_ws,
        json!({ "type": "dev_launch_fixture", "hero": "arythea", "launchMode": "online" }),
    )
    .await;
    let err = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(err["errorCode"], ERR_INVALID_PAYLOAD);

    // Malformed CombatDrill (empty enemy_tokens, bogus enemy_tokens) & out-of-bounds ExplorationDrill.
    for bad_scenario in [
        r#"{"type":"CombatDrill","enemy_tokens":[],"is_fortified":false}"#,
        r#"{"type":"CombatDrill","enemy_tokens":["bogus_1"],"is_fortified":false}"#,
        r#"{"type":"ExplorationDrill","countryside_count":99}"#,
    ] {
        ws_send_json(
            &mut fresh_ws,
            json!({
                "type": "dev_launch_fixture",
                "hero": "arythea",
                "seed": 123,
                "scenario": bad_scenario
            }),
        )
        .await;
        let err = ws_recv_json(&mut fresh_ws).await;
        assert_eq!(err["type"], "error");
        assert_eq!(err["errorCode"], ERR_INVALID_PAYLOAD);
    }

    // Prior local session must still be live and accept actions at base_epoch.
    ws_send_json(
        &mut fresh_ws,
        json!({
            "type": "action",
            "epoch": base_epoch,
            "action": { "SelectTactic": { "tactic_id": TACTIC_EARLY_BIRD } }
        }),
    )
    .await;
    let still_alive = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(still_alive["type"], MSG_STATE_UPDATE);
    assert_eq!(still_alive["epoch"].as_u64().unwrap(), base_epoch + 1);

    // Valid CombatDrill.
    ws_send_json(
        &mut fresh_ws,
        json!({
            "type": "dev_launch_fixture",
            "hero": "arythea",
            "seed": 321,
            "scenario": combat_json
        }),
    )
    .await;
    let created = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(created["type"], "local_session_created");
    let combat_snap = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(combat_snap["type"], MSG_STATE_UPDATE);
    assert_eq!(combat_snap["epoch"].as_u64().unwrap(), 0);
    assert!(combat_snap["state"]["combat"].is_object());
    assert!(!combat_snap["legal_actions"].as_array().unwrap().is_empty());

    // Valid ExplorationDrill.
    ws_send_json(
        &mut fresh_ws,
        json!({
            "type": "dev_launch_fixture",
            "hero": "arythea",
            "seed": 456,
            "scenario": exploration_json
        }),
    )
    .await;
    let created = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(created["type"], "local_session_created");
    let explore_snap = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(explore_snap["type"], MSG_STATE_UPDATE);
    assert_eq!(explore_snap["epoch"].as_u64().unwrap(), 0);
    assert!(explore_snap["state"]["combat"].is_null());
    assert_eq!(explore_snap["state"]["players"][0]["movePoints"], 10);

    // Valid custom-seed restart.
    ws_send_json(
        &mut fresh_ws,
        json!({ "type": "dev_launch_fixture", "hero": "arythea", "seed": 7777 }),
    )
    .await;
    let created = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(created["type"], "local_session_created");
    let restart_snap = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(restart_snap["type"], MSG_STATE_UPDATE);
    assert_eq!(restart_snap["epoch"].as_u64().unwrap(), 0);
    let has_seed_event = restart_snap["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|ev| ev["type"] == "gameStarted" && ev["seed"] == 7777);
    assert!(has_seed_event, "expected gameStarted event with seed 7777");

    // Hotseat new_game and dev_launch_fixture reject non-empty training scenario overrides (F6).
    for msg_type in ["new_game", "dev_launch_fixture"] {
        ws_send_json(
            &mut fresh_ws,
            json!({
                "type": msg_type,
                "launchMode": "hotseat",
                "scenarioId": SCENARIO_FULL_CONQUEST_2P,
                "players": [
                    { "playerId": "player_0", "hero": "arythea" },
                    { "playerId": "player_1", "hero": "tovak" }
                ],
                "scenario": combat_json
            }),
        )
        .await;
        let err = ws_recv_json(&mut fresh_ws).await;
        assert_eq!(err["type"], "error");
        assert_eq!(err["errorCode"], ERR_INVALID_PAYLOAD);
    }

    // Custom-seed restart forwards dayNightSequence (F1).
    ws_send_json(
        &mut fresh_ws,
        json!({
            "type": "dev_launch_fixture",
            "hero": "arythea",
            "seed": 8888,
            "dayNightSequence": { "mode": "all_night" }
        }),
    )
    .await;
    let created = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(created["type"], "local_session_created");
    let night_snap = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(night_snap["type"], MSG_STATE_UPDATE);
    assert_eq!(night_snap["state"]["timeOfDay"], "night");
    assert_eq!(
        night_snap["state"]["dayNightSequence"],
        json!({ "mode": "all_night" })
    );

    // Hotseat custom-seed restart forwards balancedDevelopment (F1).
    ws_send_json(
        &mut fresh_ws,
        json!({
            "type": "dev_launch_fixture",
            "launchMode": "hotseat",
            "scenarioId": mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P,
            "players": [
                { "playerId": "player_0", "hero": "arythea" },
                { "playerId": "player_1", "hero": "tovak" }
            ],
            "seed": 9999,
            "balancedDevelopment": true
        }),
    )
    .await;
    let created = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(created["type"], "local_session_created");
    let coop_snap = ws_recv_json(&mut fresh_ws).await;
    assert_eq!(coop_snap["type"], MSG_STATE_UPDATE);
    assert_eq!(coop_snap["state"]["players"].as_array().unwrap().len(), 2);

    enabled_server.abort();
}

#[tokio::test]
async fn new_game_preserves_pending_room_close_reasons() {
    use super::{handle_ws_text_frame, ConnectionCloseReason, SocketSessionSlot};
    use mk_server::protocol::{ERR_SESSION_SUPERSEDED, ERR_SLOW_CLIENT};
    use tokio::sync::oneshot;

    let registry = Arc::new(Mutex::new(RoomRegistry::new()));
    let local_sessions = Arc::new(Mutex::new(LocalSessionRegistry::new()));
    let new_game_json = json!({ "type": "new_game", "hero": "arythea", "seed": 42 }).to_string();
    let raw_scenario_new_game_json = json!({
        "type": "new_game",
        "hero": "arythea",
        "seed": 42,
        "scenario": r#"{"type":"CombatDrill","enemy_tokens":["diggers_1"],"is_fortified":false}"#
    })
    .to_string();
    let dev_fixture_json =
        json!({ "type": "dev_launch_fixture", "hero": "arythea", "seed": 42 }).to_string();

    for payload in [&new_game_json, &raw_scenario_new_game_json, &dev_fixture_json] {
        for (reason, expected_code) in [
            (ConnectionCloseReason::Superseded, ERR_SESSION_SUPERSEDED),
            (ConnectionCloseReason::SlowClient, ERR_SLOW_CLIENT),
        ] {
            let (close_tx, close_rx) = oneshot::channel();
            close_tx.send(reason).unwrap();
            let mut slot = SocketSessionSlot::new("caller-close-test".to_string());
            slot.room_close_rx = Some(close_rx);

            let outcome =
                handle_ws_text_frame(payload, &registry, &local_sessions, &mut slot, false).await;
            assert_eq!(outcome.close_after_error, Some(reason));
            assert_eq!(outcome.direct_responses.len(), 1);
            let resp = serde_json::to_value(&outcome.direct_responses[0]).unwrap();
            assert_eq!(resp["type"], "error");
            assert_eq!(resp["errorCode"], expected_code);
            assert!(slot.local_binding.is_none());
        }
    }

    // Without a pending close, room-to-local transition succeeds.
    let (_close_tx, close_rx) = oneshot::channel::<ConnectionCloseReason>();
    let mut slot = SocketSessionSlot::new("caller-ok-test".to_string());
    slot.room_close_rx = Some(close_rx);
    let outcome =
        handle_ws_text_frame(&new_game_json, &registry, &local_sessions, &mut slot, false).await;
    assert_eq!(outcome.close_after_error, None);
    assert_eq!(outcome.direct_responses.len(), 2);
    let created = serde_json::to_value(&outcome.direct_responses[0]).unwrap();
    assert_eq!(created["type"], "local_session_created");
    assert!(slot.local_binding.is_some());
}
