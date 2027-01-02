//! Behavioral proofs, edge-case regressions, hidden-info invariance, and
//! multi-seed playout fuzz contract for `mk_features::v2::action_encoder`.

use std::collections::BTreeMap;

use mk_data::cards::{
    CARD_AGILITY, CARD_AMBUSH, CARD_BANNER_OF_COURAGE, CARD_BANNER_OF_FEAR, CARD_CRYSTALLIZE,
    CARD_DETERMINATION, CARD_FIREBALL, CARD_IMPROVISATION, CARD_MANA_BOLT, CARD_MARCH,
    CARD_PROMISE, CARD_RAGE, CARD_RUBY_RING, CARD_STAMINA, CARD_SWIFTNESS, CARD_TRANQUILITY,
    CARD_WOUND,
};
use mk_data::enemies::{
    ENEMY_CENTAUR_OUTRIDERS, ENEMY_CORRUPTED_PRIESTS, ENEMY_DIGGERS, ENEMY_FIRE_MAGES,
    ENEMY_MINOTAUR, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_TRACKER, ENEMY_PROWLERS,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::faction_tokens::{FIRE_GEM, HEALING_HERBS};
use mk_data::ruins_tokens::{all_ruins_token_ids, is_altar_token, is_enemy_token};
use mk_data::scenarios::{
    get_scenario, SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_FULL_CONQUEST_2P,
    SCENARIO_FULL_CONQUEST_4P, SCENARIO_FULL_COOPERATION_2P, SCENARIO_SOLO_CONQUEST,
};
use mk_data::skills::{
    SKILL_ARYTHEA_DARK_PATHS, SKILL_GOLDYX_FLIGHT, SKILL_GOLDYX_SOURCE_OPENING,
    SKILL_KRANG_MASTER_OF_CHAOS, SKILL_TOVAK_MANA_OVERLOAD,
};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::units::{
    UNIT_FORESTERS, UNIT_ILLUSIONISTS, UNIT_PEASANTS, UNIT_UTEM_GUARDSMEN,
};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::combat::{execute_enter_combat_entries, CombatEnemyEntry, EnterCombatOptions};
use mk_engine::legal_actions::{enumerate_legal_actions_with_undo, interactive_player_id};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_features::v2::{
    encode_actions_v2, encode_state_v2, encode_step_v2, resolve_action_entity_pointers,
    ActionFeaturesV2, EncodedStepV2, EntityType, OfferKind, StateFeaturesV2,
};
use mk_features::{CARD_VOCAB, ENEMY_VOCAB};
use mk_types::effect::CardEffect;
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, Element, EnemyColor, FactionTokenDiscardBonus,
    GladeWoundChoice, Hero, ManaColor, PvpArtifactLocation, PvpCombatPhase,
    PvpDefenderAttendance, PvpSubPhase, RampagingEnemyType, RoundPhase, SidewaysAs, TileId,
    UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{
    CardId, CombatInstanceId, EnemyId, EnemyTokenId, FactionTokenId, ModifierId, SkillId,
    TacticId, UnitId, UnitInstanceId,
};
use mk_types::legal_action::{
    ActionUpgradesAction, CardEndTurnDecision, LegalAction, TacticDecisionData,
};
use mk_types::modifier::{
    ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
};
use mk_types::pending::{
    ActionUpgradesPhase, ActivePending, BookOfWisdomPhase, ChoiceResolution, EffectMode,
    FlightOption, InvocationOption, MagicTalentSpellEntry, PendingActionUpgrades,
    PendingBookOfWisdom, PendingChoice, PendingCircletOfProficiency, PendingMeditation,
    PendingRampagingChallenge, PendingTacticDecision, PendingTomeOfAllSpells, PendingTraining,
    RampagingChallengeOrigin, ShapeshiftCardOption, SiteReward, SubsetSelectionKind,
    SubsetSelectionState, TomeOfAllSpellsPhase,
};
use mk_types::rng::RngState;
use mk_types::state::{
    ActionUpgradesState, BannerAttachment, CombatEnemy, CombatEnemyOrigin, CombatState, DummyPlayer,
    GameState, GhostlyAttackTrigger, GhostlyAttacksState, HexEnemy, InteractiveCombatRevealStatus,
    InteractiveCombatState, InteractiveSkillPayload, InteractiveSkillPlacement, KeptEnemyToken,
    OwnedFactionToken, PendingVolkareCoopState, PlayerUnit, PrecomputedDummyTurn, PvpCombatState,
    RuinsToken, VolkareArmyState, VolkareCampState, VolkareCoopDistributionEntry,
    VolkareCoopMode, VolkareCoopPhase, VolkareMovementMode, VolkareState,
};

const TEST_UNIT_0: &str = "u_0";
const TEST_UNIT_1: &str = "u_1";
const TEST_OPP_UNIT_0: &str = "opp_u0";
const TEST_HIDDEN_ENEMY_0: &str = "e_hid_0";
const TEST_VIS_ENEMY_1: &str = "e_vis_1";
const TEST_VIS_ENEMY_2: &str = "e_vis_2";
const TEST_MOD_SCOUT_OTHER: &str = "mod_scout_other";
const LABEL_2P_COOP: &str = "2p_coop";
const LABEL_2P_PVP: &str = "2p_pvp";

fn assert_step_v2_valid(
    step: &EncodedStepV2,
    state: &GameState,
    player_idx: usize,
    actions: &[LegalAction],
    ctx: &str,
) {
    // 1. State scalar and entity scalar bounds
    for (i, &v) in step.state.scalars.iter().enumerate() {
        assert!(v.is_finite(), "{ctx}: state scalar[{i}] not finite: {v}");
        assert!(
            (-5.0..=5.0).contains(&v),
            "{ctx}: state scalar[{i}] out of [-5,5]: {v}"
        );
    }
    for (ei, ent) in step.state.entities.iter().enumerate() {
        for (si, &v) in ent.scalars.iter().enumerate() {
            assert!(
                v.is_finite(),
                "{ctx}: entity[{ei}] ({:?}) scalar[{si}] not finite: {v}",
                ent.entity_type
            );
            assert!(
                (-5.0..=5.0).contains(&v),
                "{ctx}: entity[{ei}] ({:?}) scalar[{si}] out of [-5,5]: {v}",
                ent.entity_type
            );
        }
    }

    // 2. Action feature array lengths & CSR invariants
    let n = actions.len();
    let af = &step.actions;
    assert_eq!(af.action_ids.len(), n, "{ctx}: action_ids len");
    assert_eq!(af.action_scalars.len(), n, "{ctx}: action_scalars len");
    assert_eq!(af.target_entity_idx.len(), n, "{ctx}: target_entity_idx len");
    assert_eq!(
        af.secondary_entity_idx.len(),
        n,
        "{ctx}: secondary_entity_idx len"
    );
    assert_eq!(
        af.action_target_offsets.len(),
        n + 1,
        "{ctx}: action_target_offsets len"
    );
    assert_eq!(
        af.target_entity_offsets.len(),
        n + 1,
        "{ctx}: target_entity_offsets len"
    );
    assert_eq!(af.action_target_offsets[0], 0);
    assert_eq!(af.target_entity_offsets[0], 0);
    assert_eq!(
        *af.action_target_offsets.last().unwrap() as usize,
        af.action_target_ids.len(),
        "{ctx}: action_target_offsets final != action_target_ids.len()"
    );
    assert_eq!(
        *af.target_entity_offsets.last().unwrap() as usize,
        af.target_entity_indices.len(),
        "{ctx}: target_entity_offsets final != target_entity_indices.len()"
    );

    for (ai, row) in af.action_scalars.iter().enumerate() {
        for (si, &v) in row.iter().enumerate() {
            assert!(
                v.is_finite(),
                "{ctx}: action[{ai}] scalar[{si}] not finite: {v}"
            );
            assert!(
                (-5.0..=5.0).contains(&v),
                "{ctx}: action[{ai}] scalar[{si}] out of [-5,5]: {v}"
            );
        }
    }

    let num_entities = step.state.entities.len() as i32;
    for i in 0..n {
        assert!(
            af.action_target_offsets[i] <= af.action_target_offsets[i + 1],
            "{ctx}: action_target_offsets not monotonic at {i}"
        );
        assert!(
            af.target_entity_offsets[i] <= af.target_entity_offsets[i + 1],
            "{ctx}: target_entity_offsets not monotonic at {i}"
        );

        let p = af.target_entity_idx[i];
        let s = af.secondary_entity_idx[i];
        assert!(
            p == -1 || (0 <= p && p < num_entities),
            "{ctx}: action[{i}] ({:?}) target_entity_idx={p} out of 0..{num_entities}",
            actions[i]
        );
        assert!(
            s == -1 || (0 <= s && s < num_entities),
            "{ctx}: action[{i}] ({:?}) secondary_entity_idx={s} out of 0..{num_entities}",
            actions[i]
        );

        let start = af.target_entity_offsets[i] as usize;
        let end = af.target_entity_offsets[i + 1] as usize;
        for &t in &af.target_entity_indices[start..end] {
            assert!(
                0 <= t && t < num_entities,
                "{ctx}: action[{i}] ({:?}) CSR target={t} out of 0..{num_entities}",
                actions[i]
            );
        }

        // 3. Semantic EntityType & identity/coord check for every non--1 pointer
        let entities = &step.state.entities;
        let player = &state.players[player_idx];
        let (_, check_map) = encode_state_v2(state, player_idx);
        let assert_primary_type = |expected: EntityType| {
            assert!(
                p >= 0,
                "{ctx}: action[{i}] ({:?}) expected {expected:?}, got -1",
                actions[i]
            );
            assert_eq!(
                entities[p as usize].entity_type, expected,
                "{ctx}: action[{i}] ({:?}) primary EntityType mismatch",
                actions[i]
            );
        };
        let assert_primary_if_present = |expected: EntityType| {
            if p >= 0 {
                assert_eq!(
                    entities[p as usize].entity_type, expected,
                    "{ctx}: action[{i}] ({:?}) primary EntityType mismatch",
                    actions[i]
                );
            }
        };

        match &actions[i] {
            LegalAction::PlayCardBasic { hand_index, card_id }
            | LegalAction::PlayCardPowered { hand_index, card_id, .. }
            | LegalAction::PlayCardSideways { hand_index, card_id, .. } => {
                assert_primary_type(EntityType::HandCard);
                assert_eq!(
                    p as usize, check_map.hand_by_index[*hand_index],
                    "{ctx}: HandCard index mismatch"
                );
                assert_eq!(
                    entities[p as usize].vocab_ids[0],
                    CARD_VOCAB.encode(card_id.as_str()),
                    "{ctx}: HandCard vocab mismatch"
                );
            }
            LegalAction::ResolveDecompose { hand_index }
            | LegalAction::ResolveMaximalEffect { hand_index } => {
                assert_primary_type(EntityType::HandCard);
                assert_eq!(p as usize, check_map.hand_by_index[*hand_index]);
            }
            LegalAction::CompleteRest {
                discard_hand_index: Some(hand_index),
            } => {
                assert_primary_type(EntityType::HandCard);
                assert_eq!(p as usize, check_map.hand_by_index[*hand_index]);
            }
            LegalAction::Move { target, .. }
            | LegalAction::UndergroundTravel { target, .. }
            | LegalAction::ResolvePursuitMove { target } => {
                assert_primary_type(EntityType::Hex);
                assert_eq!(p as usize, check_map.hex_by_coord[target]);
            }
            LegalAction::SelectSecretSiteHex { coord }
            | LegalAction::ResolveHexCostReduction { coordinate: coord } => {
                assert_primary_type(EntityType::Hex);
                assert_eq!(p as usize, check_map.hex_by_coord[coord]);
            }
            LegalAction::ChallengeRampaging { hex } | LegalAction::AddRampagingHex { hex } => {
                assert_primary_type(EntityType::Hex);
                assert_eq!(p as usize, check_map.hex_by_coord[hex]);
            }
            LegalAction::Explore { target_center } => {
                assert_primary_type(EntityType::Frontier);
                assert_eq!(p as usize, check_map.frontier_by_coord[target_center]);
            }
            LegalAction::EnterSite
            | LegalAction::BeginInteraction
            | LegalAction::EnterMazePath { .. }
            | LegalAction::InteractSite { .. }
            | LegalAction::PlunderSite
            | LegalAction::BurnMonastery
            | LegalAction::AltarTribute { .. }
            | LegalAction::SealGraveyard { .. }
            | LegalAction::PerformIncantation
            | LegalAction::PursueStragglers { .. } => {
                if let Some(pos) = player.position {
                    assert_primary_type(EntityType::Hex);
                    assert_eq!(p as usize, check_map.hex_by_coord[&pos]);
                }
            }
            LegalAction::ActivateMagicalGlade { replace_player } => {
                if let Some(pos) = player.position {
                    assert_primary_type(EntityType::Hex);
                    assert_eq!(p as usize, check_map.hex_by_coord[&pos]);
                }
                if let Some(pid) = replace_player {
                    assert!(s >= 0);
                    assert_eq!(entities[s as usize].entity_type, EntityType::OtherPlayer);
                    assert_eq!(s as usize, check_map.other_player_by_id[pid.as_str()]);
                }
            }
            LegalAction::ActivateUnit { unit_instance_id, .. }
            | LegalAction::HealUnitAtSite { unit_instance_id }
            | LegalAction::SpendHealingOnUnit { unit_instance_id }
            | LegalAction::UseBannerCourage { unit_instance_id }
            | LegalAction::PayThugsDamageInfluence { unit_instance_id }
            | LegalAction::ResolveUnitMaintenance {
                unit_instance_id, ..
            } => {
                assert_primary_type(EntityType::Unit);
                assert_eq!(
                    p as usize,
                    check_map.unit_by_instance_id[unit_instance_id.as_str()]
                );
            }
            LegalAction::AssignBanner {
                hand_index,
                unit_instance_id,
                ..
            } => {
                assert_primary_type(EntityType::HandCard);
                assert_eq!(p as usize, check_map.hand_by_index[*hand_index]);
                assert!(s >= 0);
                assert_eq!(entities[s as usize].entity_type, EntityType::Unit);
                assert_eq!(
                    s as usize,
                    check_map.unit_by_instance_id[unit_instance_id.as_str()]
                );
            }
            LegalAction::UseBannerFear {
                unit_instance_id,
                enemy_instance_id,
                ..
            } => {
                assert_primary_type(EntityType::Unit);
                assert_eq!(
                    p as usize,
                    check_map.unit_by_instance_id[unit_instance_id.as_str()]
                );
                assert!(s >= 0);
                if state.combat.is_some() {
                    assert_eq!(entities[s as usize].entity_type, EntityType::CombatEnemy);
                    assert_eq!(
                        s as usize,
                        check_map.combat_enemy_by_instance_id[enemy_instance_id.as_str()]
                    );
                } else {
                    assert_eq!(entities[s as usize].entity_type, EntityType::OtherPlayer);
                }
            }
            LegalAction::DisbandUnitForReward {
                unit_instance_id, ..
            } => {
                assert_primary_type(EntityType::Unit);
                assert_eq!(
                    p as usize,
                    check_map.unit_by_instance_id[unit_instance_id.as_str()]
                );
                assert!(s >= 0);
                assert_eq!(entities[s as usize].entity_type, EntityType::Offer);
            }
            LegalAction::UseSkill { .. }
            | LegalAction::FlipSkillBack { .. }
            | LegalAction::RotateMasterOfChaosFree
            | LegalAction::ReturnInteractiveSkill { .. } => {
                assert_primary_type(EntityType::Skill);
            }
            LegalAction::RecruitUnit { offer_index, .. } => {
                assert_primary_type(EntityType::Offer);
                assert_eq!(
                    p as usize,
                    check_map.offer_by_kind_and_index[&(OfferKind::Unit, *offer_index)]
                );
            }
            LegalAction::BuySpell { offer_index, .. } => {
                assert_primary_type(EntityType::Offer);
                assert_eq!(
                    p as usize,
                    check_map.offer_by_kind_and_index[&(OfferKind::Spell, *offer_index)]
                );
            }
            LegalAction::LearnAdvancedAction { offer_index, .. } => {
                assert_primary_type(EntityType::Offer);
                assert_eq!(
                    p as usize,
                    check_map.offer_by_kind_and_index
                        [&(OfferKind::MonasteryAdvancedAction, *offer_index)]
                );
            }
            LegalAction::BuyCityAdvancedAction { offer_index, .. }
            | LegalAction::BuyLearningAdvancedAction { offer_index, .. } => {
                assert_primary_type(EntityType::Offer);
                assert_eq!(
                    p as usize,
                    check_map.offer_by_kind_and_index[&(OfferKind::AdvancedAction, *offer_index)]
                );
            }
            LegalAction::ChooseLevelUpAdvancedAction { .. }
            | LegalAction::SelectReward { .. } => {
                assert_primary_type(EntityType::Offer);
            }
            LegalAction::ChooseLevelUpSkill {
                skill_index,
                from_common_pool,
            } => {
                if *from_common_pool {
                    assert_primary_type(EntityType::Offer);
                    assert_eq!(
                        p as usize,
                        check_map.offer_by_kind_and_index[&(OfferKind::CommonSkill, *skill_index)]
                    );
                } else {
                    assert_eq!(p, -1);
                }
            }
            LegalAction::DeclareBlock {
                enemy_instance_id, ..
            }
            | LegalAction::SpendMoveOnCumbersome { enemy_instance_id } => {
                assert_primary_type(EntityType::CombatEnemy);
                assert_eq!(
                    p as usize,
                    check_map.combat_enemy_by_instance_id[enemy_instance_id.as_str()]
                );
            }
            LegalAction::AssignDamageToHero { enemy_index, .. } => {
                let is_hidden = state
                    .combat
                    .as_deref()
                    .and_then(|c| c.enemies.get(*enemy_index))
                    .is_some_and(|e| e.is_summoner_hidden);
                if !is_hidden {
                    assert_primary_type(EntityType::CombatEnemy);
                    assert_eq!(
                        p as usize,
                        check_map.combat_enemy_by_raw_idx[*enemy_index].unwrap()
                    );
                } else {
                    assert_eq!(p, -1);
                }
            }
            LegalAction::AssignDamageToUnit {
                enemy_index,
                unit_instance_id,
                ..
            } => {
                let is_hidden = state
                    .combat
                    .as_deref()
                    .and_then(|c| c.enemies.get(*enemy_index))
                    .is_some_and(|e| e.is_summoner_hidden);
                if !is_hidden {
                    assert_primary_type(EntityType::CombatEnemy);
                    assert_eq!(
                        p as usize,
                        check_map.combat_enemy_by_raw_idx[*enemy_index].unwrap()
                    );
                } else {
                    assert_eq!(p, -1);
                }
                assert!(s >= 0);
                assert_eq!(entities[s as usize].entity_type, EntityType::Unit);
                assert_eq!(
                    s as usize,
                    check_map.unit_by_instance_id[unit_instance_id.as_str()]
                );
            }
            LegalAction::SubsetConfirm => {
                if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
                    match &ss.kind {
                        SubsetSelectionKind::AttackTargets { .. } => {
                            assert_eq!(end - start, ss.selected.len());
                            for &t in &af.target_entity_indices[start..end] {
                                assert_eq!(entities[t as usize].entity_type, EntityType::CombatEnemy);
                            }
                            assert_primary_if_present(EntityType::CombatEnemy);
                        }
                        SubsetSelectionKind::Rethink
                        | SubsetSelectionKind::MidnightMeditation
                        | SubsetSelectionKind::RestWoundDiscard { .. }
                        | SubsetSelectionKind::DiscardCardsForAttack { .. } => {
                            assert_eq!(end - start, ss.selected.len());
                            for &t in &af.target_entity_indices[start..end] {
                                assert_eq!(entities[t as usize].entity_type, EntityType::HandCard);
                            }
                            assert_primary_if_present(EntityType::HandCard);
                        }
                        SubsetSelectionKind::ManaSearch { .. } => {
                            assert_eq!(p, -1);
                            assert_eq!(start, end);
                        }
                    }
                }
            }
            LegalAction::UseFactionToken { .. }
            | LegalAction::DiscardFactionTokenForBonus { .. } => {
                assert_primary_type(EntityType::PlayAreaOrModifier);
            }
            LegalAction::InitiatePvp { target_player_id } => {
                assert_primary_type(EntityType::OtherPlayer);
                assert_eq!(
                    p as usize,
                    check_map.other_player_by_id[target_player_id.as_str()]
                );
            }
            LegalAction::ChoosePvpAttendance { .. }
            | LegalAction::AssignPvpDamageToHero
            | LegalAction::AssignPvpDamageToUnit { .. }
            | LegalAction::StealPvpArtifact { .. } => {
                assert_primary_type(EntityType::OtherPlayer);
            }
            LegalAction::ForcePvpRetreat { destination, .. } => {
                assert_primary_type(EntityType::Hex);
                assert_eq!(p as usize, check_map.hex_by_coord[destination]);
                assert!(s >= 0);
                assert_eq!(entities[s as usize].entity_type, EntityType::OtherPlayer);
            }
            LegalAction::ProposeCooperativeAssault {
                hex_coord,
                invited_player_idxs,
                ..
            } => {
                assert_primary_type(EntityType::Hex);
                assert_eq!(p as usize, check_map.hex_by_coord[hex_coord]);
                let expected_targets: Vec<i32> = invited_player_idxs
                    .iter()
                    .map(|&idx| check_map.other_player_by_id[state.players[idx].id.as_str()] as i32)
                    .collect();
                assert_eq!(
                    s,
                    expected_targets.first().copied().unwrap_or(-1),
                    "{ctx}: ProposeCooperativeAssault secondary mismatch"
                );
                assert_eq!(&af.target_entity_indices[start..end], expected_targets.as_slice());
            }
            LegalAction::ProposeVolkareCoop {
                invited_player_idxs,
                ..
            } => {
                let volkare_coord = state
                    .pending_volkare_coop
                    .as_ref()
                    .map(|c| c.volkare_coord)
                    .or_else(|| state.volkare.as_ref().and_then(|v| v.position));
                if let Some(coord) = volkare_coord {
                    assert_primary_type(EntityType::Hex);
                    assert_eq!(p as usize, check_map.hex_by_coord[&coord]);
                } else {
                    assert_eq!(p, -1);
                }
                let expected_targets: Vec<i32> = invited_player_idxs
                    .iter()
                    .map(|&idx| check_map.other_player_by_id[state.players[idx].id.as_str()] as i32)
                    .collect();
                assert_eq!(
                    s,
                    expected_targets.first().copied().unwrap_or(-1),
                    "{ctx}: ProposeVolkareCoop secondary mismatch"
                );
                assert_eq!(&af.target_entity_indices[start..end], expected_targets.as_slice());
            }
            LegalAction::ResolveActionUpgrades { action: upgrade } => match upgrade {
                ActionUpgradesAction::ThrowAwayCard { .. } => {
                    assert!(p >= 0, "{ctx}: ThrowAwayCard must resolve to owned card pool entity");
                    assert!(
                        matches!(
                            entities[p as usize].entity_type,
                            EntityType::HandCard
                                | EntityType::PlayAreaOrModifier
                                | EntityType::DiscardCard
                                | EntityType::DeckCard
                        ),
                        "{ctx}: unexpected EntityType for ThrowAwayCard"
                    );
                }
                ActionUpgradesAction::PickAdvancedAction { .. } | ActionUpgradesAction::Skip => {
                    assert_eq!(p, -1);
                    assert_eq!(s, -1);
                }
            },
            LegalAction::ResolveChoice { choice_index } => {
                if let Some(ref active) = player.pending.active {
                    match active {
                        ActivePending::Choice(ref choice) => match &choice.resolution {
                            ChoiceResolution::ReadyUnitTarget {
                                eligible_unit_indices,
                            }
                            | ChoiceResolution::HealUnitTarget {
                                eligible_unit_indices,
                            }
                            | ChoiceResolution::EnergyFlowTarget {
                                eligible_unit_indices,
                                ..
                            }
                            | ChoiceResolution::SelectUnitModifier {
                                eligible_unit_indices,
                            }
                            | ChoiceResolution::FreeRecruitDisband {
                                eligible_unit_indices,
                            } => {
                                let unit_idx = eligible_unit_indices[*choice_index];
                                let expected = check_map.unit_by_instance_id
                                    [player.units[unit_idx].instance_id.as_str()];
                                assert_primary_type(EntityType::Unit);
                                assert_eq!(p as usize, expected);
                            }
                            ChoiceResolution::EnergyFlowSpendRivalUnit {
                                rival_player_id, ..
                            } => {
                                if *choice_index == 0 {
                                    assert_eq!(p, -1);
                                    assert_eq!(s, -1);
                                } else {
                                    assert_primary_type(EntityType::OtherPlayer);
                                    assert_eq!(
                                        p as usize,
                                        check_map.other_player_by_id[rival_player_id.as_str()]
                                    );
                                    assert_eq!(s, -1);
                                }
                            }
                            ChoiceResolution::MazeUnitSelect {
                                hex_coord,
                                eligible_unit_indices,
                                ..
                            } => {
                                assert!(s >= 0);
                                assert_eq!(entities[s as usize].entity_type, EntityType::Hex);
                                assert_eq!(s as usize, check_map.hex_by_coord[hex_coord]);
                                match eligible_unit_indices[*choice_index] {
                                    Some(unit_idx) => {
                                        assert_primary_type(EntityType::Unit);
                                        assert_eq!(
                                            p as usize,
                                            check_map.unit_by_instance_id
                                                [player.units[unit_idx].instance_id.as_str()]
                                        );
                                    }
                                    None => assert_eq!(p, -1),
                                }
                            }
                            ChoiceResolution::DiscardThenContinue { .. }
                            | ChoiceResolution::BoostTarget { .. }
                            | ChoiceResolution::MagicTalentDiscardSelect { .. }
                            | ChoiceResolution::MindReadRivalDiscard { .. }
                            | ChoiceResolution::ShapeshiftCardSelect { .. }
                            | ChoiceResolution::ShapeshiftTypeSelect { .. }
                            | ChoiceResolution::InvocationDiscard { .. }
                            | ChoiceResolution::DiscardForCrystalSelect { .. } => {
                                assert_primary_if_present(EntityType::HandCard);
                            }
                            ChoiceResolution::ReadyUnitsBudgetSelect { .. }
                            | ChoiceResolution::ReadyUnitsForInfluenceSelect { .. }
                            | ChoiceResolution::PeacefulMomentConversion { .. }
                            | ChoiceResolution::BannerOfCommandAssign { .. }
                            | ChoiceResolution::MysteriousBoxBannerTarget { .. } => {
                                assert_primary_if_present(EntityType::Unit);
                            }
                            ChoiceResolution::CallToArmsUnitSelect { .. }
                            | ChoiceResolution::FreeRecruitTarget { .. }
                            | ChoiceResolution::CallToArmsAbilitySelect { .. }
                            | ChoiceResolution::BloodBasicAaSelect { .. }
                            | ChoiceResolution::BloodPoweredAaSelect
                            | ChoiceResolution::MagicTalentSpellSelect { .. }
                            | ChoiceResolution::MagicTalentGainSelect { .. }
                            | ChoiceResolution::SpellForgeCrystal { .. }
                            | ChoiceResolution::TomeOfRelearningTakeSkill { .. } => {
                                assert_primary_if_present(EntityType::Offer);
                            }
                            ChoiceResolution::TomeOfRelearningGiveSkill { .. } => {
                                assert_primary_if_present(EntityType::Skill);
                            }
                            ChoiceResolution::DuelingTarget { .. }
                            | ChoiceResolution::CurseTarget { .. }
                            | ChoiceResolution::KnowYourPreyTarget { .. }
                            | ChoiceResolution::NaturesVengeanceTarget { .. }
                            | ChoiceResolution::WolfsHowlArmorTarget { .. }
                            | ChoiceResolution::WolfsHowlAttackTarget { .. }
                            | ChoiceResolution::PossessEnemyTarget { .. }
                            | ChoiceResolution::WingsOfNightTarget { .. }
                            | ChoiceResolution::BannerOfFearTarget { .. }
                            | ChoiceResolution::DodgeAndWeaveAttackTarget { .. }
                            | ChoiceResolution::ForkedLightningTarget { .. }
                            | ChoiceResolution::CurseMode { .. }
                            | ChoiceResolution::KnowYourPreyOption { .. }
                            | ChoiceResolution::EnemyAttackIndex { .. } => {
                                assert_primary_if_present(EntityType::CombatEnemy);
                            }
                            ChoiceResolution::PuppetMasterSelectToken { .. }
                            | ChoiceResolution::PuppetMasterUseMode { .. } => {
                                assert_primary_if_present(EntityType::PlayAreaOrModifier);
                            }
                            ChoiceResolution::FlightDestination { .. } => {
                                assert_primary_if_present(EntityType::Hex);
                            }
                            ChoiceResolution::MysticalMapSlot { .. } => {
                                assert_primary_if_present(EntityType::Frontier);
                            }
                            ChoiceResolution::PvpBlockEffectTarget { .. } => {
                                assert_primary_if_present(EntityType::OtherPlayer);
                            }
                            ChoiceResolution::Standard
                            | ChoiceResolution::BorrowedSkill
                            | ChoiceResolution::CrystallizeConsume
                            | ChoiceResolution::ManaDrawDieSelect { .. }
                            | ChoiceResolution::ManaDrawTakeDie { .. }
                            | ChoiceResolution::PureMagicConsume { .. }
                            | ChoiceResolution::UniversalPowerMana { .. }
                            | ChoiceResolution::SecretWaysLake
                            | ChoiceResolution::RegenerateMana { .. }
                            | ChoiceResolution::PolarizationConvert { .. }
                            | ChoiceResolution::PuppetMasterMode
                            | ChoiceResolution::PuppetMasterKeepSelect { .. }
                            | ChoiceResolution::RitualOfPainDiscard { .. }
                            | ChoiceResolution::ManaOverloadColorSelect
                            | ChoiceResolution::ManaOverloadBonusSelect { .. }
                            | ChoiceResolution::SourceOpeningDieSelect { .. }
                            | ChoiceResolution::MasterOfChaosGoldChoice
                            | ChoiceResolution::ManaBoltTokenSelect { .. }
                            | ChoiceResolution::SacrificePairSelect { .. }
                            | ChoiceResolution::ManaClaimDieSelect { .. }
                            | ChoiceResolution::ManaClaimModeSelect { .. }
                            | ChoiceResolution::ManaSourceSelect { .. }
                            | ChoiceResolution::SongOfWindLake
                            | ChoiceResolution::PowerOfCrystalsGainColor { .. }
                            | ChoiceResolution::CrystalMasteryGainColor { .. }
                            | ChoiceResolution::ManaStormDieSelect { .. }
                            | ChoiceResolution::BloodBasicManaSelect { .. }
                            | ChoiceResolution::BloodPoweredWoundSelect
                            | ChoiceResolution::ManaMeltdownGainCrystal { .. }
                            | ChoiceResolution::ManaMeltdownColorSelect { .. }
                            | ChoiceResolution::MindReadColorSelect { .. }
                            | ChoiceResolution::MindStealSelect { .. }
                            | ChoiceResolution::MysteriousBoxUse { .. }
                            | ChoiceResolution::OrbOfTwilightColor { .. } => {
                                assert_eq!(p, -1);
                                assert_eq!(s, -1);
                            }
                        },
                        ActivePending::UnitAbilityChoice { .. } => {
                            if p >= 0 {
                                assert!(
                                    matches!(
                                        entities[p as usize].entity_type,
                                        EntityType::Unit | EntityType::Hex
                                    ),
                                    "{ctx}: UnitAbilityChoice unexpected EntityType"
                                );
                            }
                        }
                        ActivePending::SelectCombatEnemy { .. } => {
                            if state.combat.is_some() {
                                assert_primary_if_present(EntityType::CombatEnemy);
                            } else if state.pvp_combat.is_some() {
                                assert_primary_if_present(EntityType::OtherPlayer);
                            }
                        }
                        _ => {
                            assert_eq!(p, -1);
                            assert_eq!(s, -1);
                        }
                    }
                }
            }
            LegalAction::ConfirmRampagingChallenge => {
                if let Some(ActivePending::ChallengeRampagingSelection(ref pending)) =
                    player.pending.active
                {
                    assert_eq!(end - start, pending.selected_hexes.len());
                    for &t in &af.target_entity_indices[start..end] {
                        assert_eq!(entities[t as usize].entity_type, EntityType::Hex);
                    }
                }
            }
            LegalAction::ResolveAttack => {
                if let Some(targets) = state
                    .combat
                    .as_deref()
                    .and_then(|c| c.declared_attack_targets.as_ref())
                {
                    assert_eq!(end - start, targets.len());
                    for &t in &af.target_entity_indices[start..end] {
                        assert_eq!(entities[t as usize].entity_type, EntityType::CombatEnemy);
                    }
                }
            }
            LegalAction::SubsetSelect { .. } => {
                if let Some(ActivePending::SubsetSelection(ref ss)) = player.pending.active {
                    match &ss.kind {
                        SubsetSelectionKind::AttackTargets { .. } => {
                            assert_primary_if_present(EntityType::CombatEnemy);
                        }
                        SubsetSelectionKind::Rethink
                        | SubsetSelectionKind::MidnightMeditation
                        | SubsetSelectionKind::RestWoundDiscard { .. }
                        | SubsetSelectionKind::DiscardCardsForAttack { .. } => {
                            assert_primary_type(EntityType::HandCard);
                        }
                        SubsetSelectionKind::ManaSearch { .. } => assert_eq!(p, -1),
                    }
                } else if state.combat.is_some() {
                    assert_primary_if_present(EntityType::CombatEnemy);
                }
            }
            LegalAction::SelectArtifact { .. } => {
                assert_primary_if_present(EntityType::Offer);
            }
            LegalAction::ResolveTacticDecision { data } => match data {
                TacticDecisionData::Preparation { .. } => {
                    assert_primary_if_present(EntityType::DeckCard);
                }
                TacticDecisionData::ManaSteal { .. }
                | TacticDecisionData::SparingPowerStash
                | TacticDecisionData::SparingPowerTake
                | TacticDecisionData::LongNightActivate
                | TacticDecisionData::LongNightSkip => assert_eq!(p, -1),
            },
            LegalAction::ResolveGladeWound { choice } => match choice {
                GladeWoundChoice::Hand => assert_primary_if_present(EntityType::HandCard),
                GladeWoundChoice::Discard => assert_primary_if_present(EntityType::DiscardCard),
                GladeWoundChoice::Skip => assert_eq!(p, -1),
            },
            LegalAction::ResolvePityWound { remove_wound } => {
                if *remove_wound {
                    assert_primary_if_present(EntityType::DeckCard);
                } else {
                    assert_eq!(p, -1);
                }
            }
            LegalAction::ResolveTraining { .. }
            | LegalAction::ResolveBookOfWisdom { .. }
            | LegalAction::ResolveTomeOfAllSpells { .. } => {
                if p >= 0 {
                    assert!(
                        matches!(
                            entities[p as usize].entity_type,
                            EntityType::HandCard | EntityType::Offer
                        ),
                        "{ctx}: training/book/tome unexpected EntityType"
                    );
                }
            }
            LegalAction::ResolveCircletOfProficiency { .. } => {
                if p >= 0 {
                    assert!(
                        matches!(
                            entities[p as usize].entity_type,
                            EntityType::Offer | EntityType::Skill
                        ),
                        "{ctx}: Circlet unexpected EntityType"
                    );
                }
            }
            LegalAction::ResolveMeditation { .. } => {
                assert_primary_type(EntityType::DiscardCard);
            }
            LegalAction::ResolveCardEndTurnEffect { decision } => match decision {
                CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(_),
                } => assert_primary_type(EntityType::HandCard),
                CardEndTurnDecision::Accept
                | CardEndTurnDecision::Skip
                | CardEndTurnDecision::SelectDiscard {
                    discard_index: None,
                } => assert_eq!(p, -1),
            }
            LegalAction::EndTurn
            | LegalAction::DeclareRest
            | LegalAction::CompleteRest {
                discard_hand_index: None,
            }
            | LegalAction::SelectTactic { .. }
            | LegalAction::RemoveTactic { .. }
            | LegalAction::ResolveDiscardForBonus { .. }
            | LegalAction::ActivateTactic
            | LegalAction::InitiateManaSearch
            | LegalAction::BeginPeacefulMomentHealing
            | LegalAction::SpendHealingOnHero
            | LegalAction::AbandonMazeEntry
            | LegalAction::DeclinePlunder
            | LegalAction::SkipFreeExplore
            | LegalAction::ResolveBannerProtection { .. }
            | LegalAction::ResolveSourceOpeningReroll { .. }
            | LegalAction::MeditationDoneSelecting
            | LegalAction::EndCombatPhase
            | LegalAction::AnnounceEndOfRound
            | LegalAction::RespondToCooperativeProposal { .. }
            | LegalAction::CancelCooperativeProposal
            | LegalAction::RespondToVolkareCoop { .. }
            | LegalAction::CancelVolkareCoop
            | LegalAction::DeclineVolkareCoopDefense
            | LegalAction::BuyArtifact
            | LegalAction::BuyCityAdvancedActionFromDeck
            | LegalAction::AddEliteToOffer
            | LegalAction::AddRegularUnitToOffer
            | LegalAction::ConvertMoveToAttack { .. }
            | LegalAction::ConvertInfluenceToBlock { .. }
            | LegalAction::ApplyBlockBoost { .. }
            | LegalAction::PayHeroesAssaultInfluence
            | LegalAction::ResolveTerrainCostReduction { .. }
            | LegalAction::ResolveCrystalRollColor { .. }
            | LegalAction::ForfeitUnitReward
            | LegalAction::ForfeitTurn
            | LegalAction::EndMovement
            | LegalAction::ResolveVolkareAttack { .. }
            | LegalAction::ResolveGhostlyAttack { .. }
            | LegalAction::ResolveControlOverOffers { .. }
            | LegalAction::ResolveHigherLevelDraft { .. }
            | LegalAction::ResolveInitialAaDraft { .. }
            | LegalAction::ResolveDraftedAaInsert { .. }
            | LegalAction::PickAuctionHero { .. }
            | LegalAction::BidHeroAuction { .. }
            | LegalAction::PassHeroAuction
            | LegalAction::SelectInteractiveCombatColor { .. }
            | LegalAction::RemoveMagicalSeal { .. }
            | LegalAction::Undo => {
                assert_eq!(p, -1);
                assert_eq!(s, -1);
                assert_eq!(start, end);
            }
        }
    }
}

#[test]
fn hand_deck_discard_duplicate_cards_and_degenerate_empty_edge_cases() {
    let mut state = create_solo_game(101, Hero::Arythea);
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    // Duplicate CARD_MARCH at indices 0 and 3
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ];
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_WOUND)];
    state.players[0].discard = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_WOUND)];

    let (state_f, idx_map) = encode_state_v2(&state, 0);

    // 1. Duplicate hand cards resolve to distinct HandCard tokens (not collapsed by card_id)
    let play0 = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
    };
    let play3 = LegalAction::PlayCardSideways {
        hand_index: 3,
        card_id: CardId::from(CARD_MARCH),
        sideways_as: SidewaysAs::Move,
    };
    let rest_w = LegalAction::CompleteRest {
        discard_hand_index: Some(1),
    };
    let decomp = LegalAction::ResolveDecompose { hand_index: 3 };
    let max_eff = LegalAction::ResolveMaximalEffect { hand_index: 0 };
    let glade_hand = LegalAction::ResolveGladeWound {
        choice: GladeWoundChoice::Hand,
    };
    let glade_disc = LegalAction::ResolveGladeWound {
        choice: GladeWoundChoice::Discard,
    };
    let glade_skip = LegalAction::ResolveGladeWound {
        choice: GladeWoundChoice::Skip,
    };
    let pity_yes = LegalAction::ResolvePityWound { remove_wound: true };
    let pity_no = LegalAction::ResolvePityWound {
        remove_wound: false,
    };
    let reclaim_discard = LegalAction::ResolveCardEndTurnEffect {
        decision: CardEndTurnDecision::SelectDiscard {
            discard_index: Some(0),
        },
    };

    let actions = vec![
        play0,
        play3,
        rest_w,
        decomp,
        max_eff,
        glade_hand,
        glade_disc,
        glade_skip,
        pity_yes,
        pity_no,
        reclaim_discard,
    ];
    let step = encode_step_v2(&state, 0, &actions);
    assert_step_v2_valid(&step, &state, 0, &actions, "hand/deck/discard");

    let ptr0 = step.actions.target_entity_idx[0];
    let ptr3 = step.actions.target_entity_idx[1];
    assert_ne!(ptr0, ptr3, "duplicate hand cards must have distinct tokens");
    assert_eq!(ptr0 as usize, idx_map.hand_by_index[0]);
    assert_eq!(ptr3 as usize, idx_map.hand_by_index[3]);
    assert_eq!(
        step.actions.target_entity_idx[2] as usize,
        idx_map.hand_by_index[1]
    );
    assert_eq!(
        step.actions.target_entity_idx[3] as usize,
        idx_map.hand_by_index[3]
    );
    assert_eq!(
        step.actions.target_entity_idx[4] as usize,
        idx_map.hand_by_index[0]
    );
    // Glade hand -> hand index 2 (CARD_WOUND)
    assert_eq!(
        step.actions.target_entity_idx[5] as usize,
        idx_map.hand_by_index[2]
    );
    assert_eq!(
        step.actions.target_entity_idx[6] as usize,
        idx_map.discard_by_card_id[CARD_WOUND]
    );
    assert_eq!(step.actions.target_entity_idx[7], -1);
    assert_eq!(
        step.actions.target_entity_idx[8] as usize,
        idx_map.deck_by_card_id[CARD_WOUND]
    );
    assert_eq!(step.actions.target_entity_idx[9], -1);
    assert_eq!(
        step.actions.target_entity_idx[10] as usize,
        idx_map.hand_by_index[0]
    );

    // 2. Meditation (SelectCards & PlaceCards) + Preparation
    state.players[0].pending.active = Some(ActivePending::Meditation(PendingMeditation {
        version: EffectMode::Powered,
        phase: mk_types::pending::MeditationPhase::SelectCards,
        selected_card_ids: Vec::new(),
        selected_discard_indices: Vec::new(),
    }));
    let med_sel = LegalAction::ResolveMeditation {
        selection_index: 0,
        place_on_top: None,
    };
    let med_ptrs = resolve_action_entity_pointers(&med_sel, &state, 0, &idx_map);
    assert_eq!(
        med_ptrs.primary as usize,
        idx_map.discard_by_card_id[CARD_SWIFTNESS]
    );

    state.players[0].pending.active = Some(ActivePending::Meditation(PendingMeditation {
        version: EffectMode::Powered,
        phase: mk_types::pending::MeditationPhase::PlaceCards,
        selected_card_ids: vec![CardId::from(CARD_SWIFTNESS)],
        selected_discard_indices: vec![0],
    }));
    let med_place = LegalAction::ResolveMeditation {
        selection_index: 0,
        place_on_top: Some(true),
    };
    let med_place_ptrs = resolve_action_entity_pointers(&med_place, &state, 0, &idx_map);
    assert_eq!(
        med_place_ptrs.primary as usize,
        idx_map.discard_by_card_id[CARD_SWIFTNESS]
    );

    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::Preparation {
            deck_snapshot: vec![CardId::from(CARD_STAMINA), CardId::from(CARD_WOUND)],
        },
    ));
    let prep = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::Preparation { deck_card_index: 0 },
    };
    let prep_ptrs = resolve_action_entity_pointers(&prep, &state, 0, &idx_map);
    assert_eq!(
        prep_ptrs.primary as usize,
        idx_map.deck_by_card_id[CARD_STAMINA]
    );
    assert_eq!(
        state_f.entities[prep_ptrs.primary as usize].entity_type,
        EntityType::DeckCard
    );

    // 3. Hand-targeting ResolveChoice variants & SubsetSelection hand variants
    for (resolution, expected_hand_idx) in [
        (
            ChoiceResolution::BoostTarget {
                eligible_hand_indices: vec![3],
            },
            3,
        ),
        (
            ChoiceResolution::DiscardThenContinue {
                eligible_indices: vec![1],
                destination: mk_types::enums::HandCardDestination::Discard,
            },
            1,
        ),
        (
            ChoiceResolution::MagicTalentDiscardSelect {
                eligible_hand_indices: vec![0],
            },
            0,
        ),
        (
            ChoiceResolution::ShapeshiftCardSelect {
                options: vec![ShapeshiftCardOption {
                    hand_index: 3,
                    card_id: CardId::from(CARD_MARCH),
                }],
            },
            3,
        ),
        (
            ChoiceResolution::ShapeshiftTypeSelect {
                card_id: CardId::from(CARD_MARCH),
                hand_index: 3,
            },
            3,
        ),
        (
            ChoiceResolution::InvocationDiscard {
                options: vec![InvocationOption {
                    card_id: CardId::from(CARD_WOUND),
                    is_wound: true,
                    mana_color: ManaColor::Red,
                }],
            },
            2,
        ),
    ] {
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution,
        }));
        let ptrs = resolve_action_entity_pointers(
            &LegalAction::ResolveChoice { choice_index: 0 },
            &state,
            0,
            &idx_map,
        );
        assert_eq!(ptrs.primary as usize, idx_map.hand_by_index[expected_hand_idx]);
    }

    // DiscardForCrystalSelect with optional=true: 0 -> Skip (-1), 1 -> HandCard
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop, CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: vec![CardId::from(CARD_RAGE)],
            optional: true,
            consume_savage_harvesting: false,
        },
    }));
    assert_eq!(
        resolve_action_entity_pointers(&LegalAction::ResolveChoice { choice_index: 0 }, &state, 0, &idx_map)
            .primary,
        -1
    );
    assert_eq!(
        resolve_action_entity_pointers(&LegalAction::ResolveChoice { choice_index: 1 }, &state, 0, &idx_map)
            .primary as usize,
        idx_map.hand_by_index[1]
    );

    // RestWoundDiscard SubsetSelect + SubsetConfirm
    state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
        kind: SubsetSelectionKind::RestWoundDiscard {
            wound_hand_indices: vec![2],
        },
        pool_size: 1,
        max_selections: 1,
        min_selections: 0,
        selected: vec![0],
    }));
    let sub_sel = resolve_action_entity_pointers(
        &LegalAction::SubsetSelect { index: 0 },
        &state,
        0,
        &idx_map,
    );
    assert_eq!(sub_sel.primary as usize, idx_map.hand_by_index[2]);
    let sub_conf = resolve_action_entity_pointers(&LegalAction::SubsetConfirm, &state, 0, &idx_map);
    assert_eq!(sub_conf.primary as usize, idx_map.hand_by_index[2]);
    assert_eq!(sub_conf.targets, vec![idx_map.hand_by_index[2] as i32]);

    // DiscardCardsForAttack SubsetSelect + SubsetConfirm
    state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
        kind: SubsetSelectionKind::DiscardCardsForAttack {
            eligible_hand_indices: vec![0, 1],
            attack_per_card: 2,
            combat_type: CombatType::Ranged,
            element: Element::Physical,
            source_card_id: None,
        },
        pool_size: 2,
        max_selections: 2,
        min_selections: 0,
        selected: vec![1],
    }));
    let dc_sel = resolve_action_entity_pointers(
        &LegalAction::SubsetSelect { index: 1 },
        &state,
        0,
        &idx_map,
    );
    assert_eq!(dc_sel.primary as usize, idx_map.hand_by_index[1]);
    let dc_conf = resolve_action_entity_pointers(&LegalAction::SubsetConfirm, &state, 0, &idx_map);
    assert_eq!(dc_conf.primary as usize, idx_map.hand_by_index[1]);
    assert_eq!(dc_conf.targets, vec![idx_map.hand_by_index[1] as i32]);

    // 4. Degenerate empty actions -> CSR length 1 ([0])
    let empty_step = encode_step_v2(&state, 0, &[]);
    assert!(empty_step.actions.action_ids.is_empty());
    assert!(empty_step.actions.action_scalars.is_empty());
    assert!(empty_step.actions.target_entity_idx.is_empty());
    assert!(empty_step.actions.secondary_entity_idx.is_empty());
    assert_eq!(empty_step.actions.action_target_offsets, vec![0]);
    assert_eq!(empty_step.actions.target_entity_offsets, vec![0]);
    assert!(empty_step.actions.action_target_ids.is_empty());
    assert!(empty_step.actions.target_entity_indices.is_empty());
    assert_eq!(empty_step.actions, ActionFeaturesV2::default());

    // 5. Degenerate empty EntityIndexMap / empty entities -> all -1, no panics
    let empty_map = mk_features::v2::EntityIndexMap::default();
    let empty_act = encode_actions_v2(&state, 0, &actions, &empty_map);
    assert_eq!(empty_act.target_entity_idx, vec![-1; actions.len()]);
    assert_eq!(empty_act.secondary_entity_idx, vec![-1; actions.len()]);
    assert_eq!(empty_act.target_entity_offsets.len(), actions.len() + 1);
    assert!(empty_act.target_entity_indices.is_empty());
}

#[test]
fn map_frontier_skills_modifiers_and_all_six_offer_pools() {
    let mut state = create_multiplayer_game(
        202,
        &[Hero::Krang, Hero::Braevalar],
        get_scenario(SCENARIO_FULL_COOPERATION_2P).unwrap(),
        SCENARIO_FULL_COOPERATION_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].skills = vec![
        SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS),
        SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
    ];
    state.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: FactionTokenId::from(FIRE_GEM),
        acquired_this_turn: false,
    });
    state.players[0].kept_enemy_tokens.push(KeptEnemyToken {
        enemy_id: EnemyId::from(ENEMY_DIGGERS),
        token_id: None,
        name: ENEMY_DIGGERS.to_string(),
        attack: 3,
        attack_element: Element::Physical,
        armor: 3,
    });
    state.interactive_skill_center.push(InteractiveSkillPlacement {
        skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        owner_id: state.players[1].id.clone(),
        placement_turn: 1,
        payload: InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red,
        },
    });

    // Populate all 6 offer pools explicitly
    state.offers.units = vec![UnitId::from(UNIT_FORESTERS), UnitId::from(UNIT_PEASANTS)];
    state.offers.spells = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_MANA_BOLT)];
    state.offers.advanced_actions = vec![CardId::from(CARD_AGILITY), CardId::from(CARD_AMBUSH)];
    state.offers.monastery_advanced_actions = vec![CardId::from(CARD_DETERMINATION)];
    state.offers.common_skills = vec![
        SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        SkillId::from(SKILL_GOLDYX_FLIGHT),
    ];
    state.offers.artifacts = vec![CardId::from(CARD_RUBY_RING)];
    state.volkare_camp = Some(VolkareCampState {
        coord: HexCoord::new(1, 0),
        level: 3,
        is_conquered: true,
        pursued_hexes: BTreeMap::new(),
    });

    let (state_f, idx_map) = encode_state_v2(&state, 0);
    let frontier_coord = *idx_map.frontier_by_coord.keys().next().unwrap();
    let move_coord = HexCoord::new(1, 0);
    let p1_id = state.players[1].id.clone();

    let batch = vec![
        LegalAction::Move {
            target: move_coord,
            cost: 2,
        },
        LegalAction::Explore {
            target_center: frontier_coord,
        },
        LegalAction::EnterSite,
        LegalAction::ActivateMagicalGlade {
            replace_player: Some(p1_id.clone()),
        },
        LegalAction::PursueStragglers {
            target: mk_types::enums::PursuitTarget::Green,
        },
        LegalAction::UseSkill {
            skill_id: SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        },
        LegalAction::FlipSkillBack {
            skill_id: SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
        },
        LegalAction::RotateMasterOfChaosFree,
        LegalAction::ReturnInteractiveSkill {
            skill_id: SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        },
        LegalAction::UseFactionToken {
            token_id: FactionTokenId::from(FIRE_GEM),
        },
        LegalAction::DiscardFactionTokenForBonus {
            token_id: FactionTokenId::from(FIRE_GEM),
            bonus: FactionTokenDiscardBonus::Fame,
        },
        // Offers: Unit, Spell, AA, MonasteryAA, CommonSkill, Artifact
        LegalAction::RecruitUnit {
            unit_id: UnitId::from(UNIT_PEASANTS),
            offer_index: 1,
            influence_cost: 2,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        LegalAction::BuySpell {
            card_id: CardId::from(CARD_MANA_BOLT),
            offer_index: 1,
            mana_color: BasicManaColor::Blue,
        },
        LegalAction::BuyCityAdvancedAction {
            card_id: CardId::from(CARD_AMBUSH),
            offer_index: 1,
        },
        LegalAction::LearnAdvancedAction {
            card_id: CardId::from(CARD_DETERMINATION),
            offer_index: 0,
        },
        LegalAction::ChooseLevelUpSkill {
            skill_index: 1,
            from_common_pool: true,
        },
        LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        LegalAction::ChooseLevelUpAdvancedAction {
            advanced_action_id: CardId::from(CARD_AMBUSH),
        },
        LegalAction::SelectArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
        },
    ];

    let step = encode_step_v2(&state, 0, &batch);
    assert_step_v2_valid(&step, &state, 0, &batch, "map/frontier/skills/offers");

    assert_eq!(
        step.actions.target_entity_idx[0] as usize,
        idx_map.hex_by_coord[&move_coord]
    );
    assert_eq!(
        step.actions.target_entity_idx[1] as usize,
        idx_map.frontier_by_coord[&frontier_coord]
    );
    assert_eq!(
        step.actions.target_entity_idx[2] as usize,
        idx_map.hex_by_coord[&HexCoord::new(0, 0)]
    );
    assert_eq!(
        step.actions.target_entity_idx[3] as usize,
        idx_map.hex_by_coord[&HexCoord::new(0, 0)]
    );
    assert_eq!(
        step.actions.secondary_entity_idx[3] as usize,
        idx_map.other_player_by_id[p1_id.as_str()]
    );
    assert_eq!(
        step.actions.target_entity_idx[4] as usize,
        idx_map.hex_by_coord[&HexCoord::new(0, 0)]
    );
    assert_eq!(
        step.actions.target_entity_idx[5] as usize,
        idx_map.own_skill_by_id[SKILL_ARYTHEA_DARK_PATHS]
    );
    assert_eq!(
        step.actions.target_entity_idx[6] as usize,
        idx_map.own_skill_by_id[SKILL_ARYTHEA_DARK_PATHS]
    );
    assert_eq!(
        step.actions.target_entity_idx[7] as usize,
        idx_map.own_skill_by_id[SKILL_KRANG_MASTER_OF_CHAOS]
    );
    assert_eq!(
        step.actions.target_entity_idx[8] as usize,
        idx_map.interactive_skill_by_owner_and_id
            [&(p1_id.as_str().to_string(), SKILL_TOVAK_MANA_OVERLOAD.to_string())]
    );
    assert_eq!(
        step.actions.target_entity_idx[9] as usize,
        idx_map.faction_token_by_index[0]
    );
    assert_eq!(
        step.actions.target_entity_idx[10] as usize,
        idx_map.faction_token_by_index[0]
    );
    assert_eq!(
        step.actions.target_entity_idx[11] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Unit, 1)]
    );
    assert_eq!(
        step.actions.target_entity_idx[12] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 1)]
    );
    assert_eq!(
        step.actions.target_entity_idx[13] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::AdvancedAction, 1)]
    );
    assert_eq!(
        step.actions.target_entity_idx[14] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::MonasteryAdvancedAction, 0)]
    );
    assert_eq!(
        step.actions.target_entity_idx[15] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::CommonSkill, 1)]
    );
    assert_eq!(step.actions.target_entity_idx[16], -1);
    assert_eq!(
        step.actions.target_entity_idx[17] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::AdvancedAction, 1)]
    );
    assert_eq!(
        step.actions.target_entity_idx[18] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Artifact, 0)]
    );

    // Also test SelectReward across Spell, AA, Unit; Training/BookOfWisdom/Tome/Circlet;
    // ChallengeRampagingSelection; FlightDestination; MysticalMapSlot; PuppetMaster; TomeOfRelearning
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Spell { count: 1 },
        reward_index: 1,
    });
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::SelectReward {
                card_id: CardId::from(CARD_MANA_BOLT),
                reward_index: 1,
                unit_id: None
            },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 1)]
    );
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::AdvancedAction { count: 1 },
        reward_index: 0,
    });
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::SelectReward {
                card_id: CardId::from(CARD_AGILITY),
                reward_index: 0,
                unit_id: None
            },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::AdvancedAction, 0)]
    );
    state.players[0].pending.active = Some(ActivePending::SiteRewardChoice {
        reward: SiteReward::Unit,
        reward_index: 0,
    });
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::SelectReward {
                card_id: CardId::from(UNIT_FORESTERS),
                reward_index: 0,
                unit_id: Some(UnitId::from(UNIT_FORESTERS))
            },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Unit, 0)]
    );

    // Training / BookOfWisdom / TomeOfAllSpells / CircletOfProficiency
    state.players[0].pending.active = Some(ActivePending::Training(PendingTraining {
        source_card_id: CardId::from(CARD_MARCH),
        mode: EffectMode::Basic,
        phase: BookOfWisdomPhase::SelectFromOffer,
        thrown_card_color: None,
        available_offer_cards: [CardId::from(CARD_AMBUSH)].into_iter().collect(),
    }));
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::ResolveTraining { selection_index: 0 },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::AdvancedAction, 1)]
    );

    state.players[0].pending.active = Some(ActivePending::BookOfWisdom(PendingBookOfWisdom {
        source_card_id: CardId::from(CARD_MARCH),
        mode: EffectMode::Powered,
        phase: BookOfWisdomPhase::SelectFromOffer,
        thrown_card_color: None,
        available_offer_cards: [CardId::from(CARD_MANA_BOLT)].into_iter().collect(),
    }));
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::ResolveBookOfWisdom { selection_index: 0 },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 1)]
    );

    state.players[0].pending.active = Some(ActivePending::TomeOfAllSpells(PendingTomeOfAllSpells {
        source_card_id: CardId::from(CARD_MARCH),
        mode: EffectMode::Basic,
        phase: TomeOfAllSpellsPhase::SelectSpell,
        discarded_color: None,
        available_spells: vec![CardId::from(CARD_FIREBALL)],
    }));
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::ResolveTomeOfAllSpells { selection_index: 0 },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 0)]
    );

    state.players[0].pending.active =
        Some(ActivePending::CircletOfProficiency(PendingCircletOfProficiency {
            mode: EffectMode::Basic,
            available_skills: vec![
                SkillId::from(SKILL_GOLDYX_FLIGHT),
                SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
            ],
        }));
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::ResolveCircletOfProficiency { selection_index: 0 },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::CommonSkill, 1)]
    );
    assert_eq!(
        resolve_action_entity_pointers(
            &LegalAction::ResolveCircletOfProficiency { selection_index: 1 },
            &state,
            0,
            &idx_map
        )
        .primary as usize,
        idx_map.own_skill_by_id[SKILL_ARYTHEA_DARK_PATHS]
    );

    // ConfirmRampagingChallenge multi-target Hex CSR
    state.players[0].pending.active = Some(ActivePending::ChallengeRampagingSelection(
        PendingRampagingChallenge {
            selected_hexes: vec![HexCoord::new(0, 0), move_coord],
            available_hexes: Vec::new(),
            origin: RampagingChallengeOrigin::Voluntary,
        },
    ));
    let ramp_conf = resolve_action_entity_pointers(
        &LegalAction::ConfirmRampagingChallenge,
        &state,
        0,
        &idx_map,
    );
    assert_eq!(
        ramp_conf.targets,
        vec![
            idx_map.hex_by_coord[&HexCoord::new(0, 0)] as i32,
            idx_map.hex_by_coord[&move_coord] as i32,
        ]
    );

    // ChoiceResolutions: FlightDestination, MysticalMapSlot, SpellForgeCrystal, MagicTalentSpellSelect,
    // MagicTalentGainSelect, CallToArmsUnitSelect, PuppetMasterSelectToken, TomeOfRelearning*
    for (res, expected_idx) in [
        (
            ChoiceResolution::FlightDestination {
                options: vec![FlightOption {
                    coord: move_coord,
                    move_cost: 0,
                }],
            },
            idx_map.hex_by_coord[&move_coord],
        ),
        (
            ChoiceResolution::MysticalMapSlot {
                slots: vec![frontier_coord],
            },
            idx_map.frontier_by_coord[&frontier_coord],
        ),
        (
            ChoiceResolution::SpellForgeCrystal {
                spell_entries: vec![(1, BasicManaColor::Blue)],
                is_second: false,
                allow_second_choice: false,
                first_spell_index: None,
            },
            idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 1)],
        ),
        (
            ChoiceResolution::MagicTalentSpellSelect {
                spell_entries: vec![MagicTalentSpellEntry {
                    offer_index: 0,
                    spell_id: CardId::from(CARD_FIREBALL),
                    spell_color: BasicManaColor::Red,
                    mode: EffectMode::Basic,
                }],
            },
            idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 0)],
        ),
        (
            ChoiceResolution::MagicTalentGainSelect {
                gain_entries: vec![(1, CardId::from(CARD_MANA_BOLT), BasicManaColor::Blue)],
            },
            idx_map.offer_by_kind_and_index[&(OfferKind::Spell, 1)],
        ),
        (
            ChoiceResolution::CallToArmsUnitSelect {
                eligible_unit_indices: vec![1],
            },
            idx_map.offer_by_kind_and_index[&(OfferKind::Unit, 1)],
        ),
        (
            ChoiceResolution::PuppetMasterSelectToken {
                token_indices: vec![0],
            },
            idx_map.kept_enemy_by_index[0],
        ),
        (
            ChoiceResolution::TomeOfRelearningGiveSkill {
                eligible_skill_ids: vec![SkillId::from(SKILL_ARYTHEA_DARK_PATHS)],
            },
            idx_map.own_skill_by_id[SKILL_ARYTHEA_DARK_PATHS],
        ),
        (
            ChoiceResolution::TomeOfRelearningTakeSkill {
                give_skill_id: SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
                offer_skill_ids: vec![SkillId::from(SKILL_GOLDYX_FLIGHT)],
            },
            idx_map.offer_by_kind_and_index[&(OfferKind::CommonSkill, 1)],
        ),
    ] {
        state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution: res,
        }));
        let ptrs = resolve_action_entity_pointers(
            &LegalAction::ResolveChoice { choice_index: 0 },
            &state,
            0,
            &idx_map,
        );
        assert_eq!(ptrs.primary as usize, expected_idx);
        assert!(ptrs.primary < state_f.entities.len() as i32);
    }
}

#[test]
fn combat_paired_actions_hidden_summoner_shift_multi_target_and_pvp_other_player() {
    let mut state = create_multiplayer_game(
        303,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(0, 0));
    state.players[0].hand = vec![CardId::from(CARD_BANNER_OF_FEAR)];
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT_0),
        unit_id: UnitId::from(UNIT_UTEM_GUARDSMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].attached_banners.push(BannerAttachment {
        banner_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
        is_used_this_round: false,
    });
    state.offers.units = vec![UnitId::from(UNIT_FORESTERS)];

    // Hidden summoner at raw index 0, visible enemies at raw indices 1 and 2
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::AssignDamage,
        declared_attack_targets: Some(vec![
            CombatInstanceId::from(TEST_VIS_ENEMY_1),
            CombatInstanceId::from(TEST_VIS_ENEMY_2),
        ]),
        declared_attack_type: Some(CombatType::Melee),
        enemies: vec![
            CombatEnemy {
                instance_id: CombatInstanceId::from(TEST_HIDDEN_ENEMY_0),
                enemy_id: EnemyId::from(ENEMY_FIRE_MAGES),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: true,
                summoned_by_instance_id: None,
                is_summoner_hidden: true,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
            },
            CombatEnemy {
                instance_id: CombatInstanceId::from(TEST_VIS_ENEMY_1),
                enemy_id: EnemyId::from(ENEMY_DIGGERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: Some(CombatInstanceId::from(TEST_HIDDEN_ENEMY_0)),
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
            },
            CombatEnemy {
                instance_id: CombatInstanceId::from(TEST_VIS_ENEMY_2),
                enemy_id: EnemyId::from(ENEMY_PROWLERS),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: true,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::EncounterOnly { token_id: None },
            },
        ],
        ..Default::default()
    }));

    let (state_f, idx_map) = encode_state_v2(&state, 0);
    assert_eq!(idx_map.combat_enemy_by_raw_idx[0], None);
    let vis1 = idx_map.combat_enemy_by_raw_idx[1].expect("raw 1 visible");
    let vis2 = idx_map.combat_enemy_by_raw_idx[2].expect("raw 2 visible");
    assert_eq!(vis2, vis1 + 1);
    let u0 = idx_map.unit_by_instance_id[TEST_UNIT_0];

    // Paired & CombatEnemy actions
    let assign_hero_vis1 = LegalAction::AssignDamageToHero {
        enemy_index: 1,
        attack_index: 0,
    };
    let assign_hero_hid0 = LegalAction::AssignDamageToHero {
        enemy_index: 0,
        attack_index: 0,
    };
    let assign_unit_vis2 = LegalAction::AssignDamageToUnit {
        enemy_index: 2,
        attack_index: 0,
        unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
    };
    let assign_banner = LegalAction::AssignBanner {
        hand_index: 0,
        card_id: CardId::from(CARD_BANNER_OF_FEAR),
        unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
    };
    let use_fear = LegalAction::UseBannerFear {
        unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
        enemy_instance_id: CombatInstanceId::from(TEST_VIS_ENEMY_1),
        attack_index: 0,
    };
    let decl_block = LegalAction::DeclareBlock {
        enemy_instance_id: CombatInstanceId::from(TEST_VIS_ENEMY_2),
        attack_index: 0,
    };
    let disband = LegalAction::DisbandUnitForReward {
        unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
        reward_unit_id: UnitId::from(UNIT_FORESTERS),
    };
    let resolve_atk = LegalAction::ResolveAttack;
    let end_turn = LegalAction::EndTurn;
    let init_pvp = LegalAction::InitiatePvp {
        target_player_id: state.players[1].id.clone(),
    };
    let propose_coop = LegalAction::ProposeCooperativeAssault {
        hex_coord: HexCoord::new(0, 0),
        invited_player_idxs: vec![1],
        distribution: vec![(0, 1), (1, 1)],
    };

    let actions = vec![
        assign_hero_vis1,
        assign_hero_hid0,
        assign_unit_vis2,
        assign_banner,
        use_fear,
        decl_block,
        disband,
        resolve_atk,
        end_turn,
        init_pvp,
        propose_coop,
    ];
    let step = encode_step_v2(&state, 0, &actions);
    assert_step_v2_valid(&step, &state, 0, &actions, "combat/paired/pvp");

    // Verify hidden summoner raw_idx shift
    assert_eq!(step.actions.target_entity_idx[0] as usize, vis1);
    assert_eq!(step.actions.target_entity_idx[1], -1);
    // AssignDamageToUnit: primary=vis2, secondary=u0
    assert_eq!(step.actions.target_entity_idx[2] as usize, vis2);
    assert_eq!(step.actions.secondary_entity_idx[2] as usize, u0);
    // AssignBanner: primary=HandCard[0], secondary=u0
    assert_eq!(
        step.actions.target_entity_idx[3] as usize,
        idx_map.hand_by_index[0]
    );
    assert_eq!(step.actions.secondary_entity_idx[3] as usize, u0);
    // UseBannerFear (PvE): primary=u0, secondary=vis1
    assert_eq!(step.actions.target_entity_idx[4] as usize, u0);
    assert_eq!(step.actions.secondary_entity_idx[4] as usize, vis1);
    // DeclareBlock: vis2
    assert_eq!(step.actions.target_entity_idx[5] as usize, vis2);
    // DisbandUnitForReward: primary=u0, secondary=Offer(Unit, 0)
    assert_eq!(step.actions.target_entity_idx[6] as usize, u0);
    assert_eq!(
        step.actions.secondary_entity_idx[6] as usize,
        idx_map.offer_by_kind_and_index[&(OfferKind::Unit, 0)]
    );
    // ResolveAttack: CSR targets = [vis1, vis2]
    let r_start = step.actions.target_entity_offsets[7] as usize;
    let r_end = step.actions.target_entity_offsets[8] as usize;
    assert_eq!(
        &step.actions.target_entity_indices[r_start..r_end],
        &[vis1 as i32, vis2 as i32]
    );
    // EndTurn: -1, -1, []
    assert_eq!(step.actions.target_entity_idx[8], -1);
    assert_eq!(step.actions.secondary_entity_idx[8], -1);
    // InitiatePvp: OtherPlayer
    let p1_tok = idx_map.other_player_by_id[state.players[1].id.as_str()];
    assert_eq!(step.actions.target_entity_idx[9] as usize, p1_tok);
    // ProposeCooperativeAssault: primary=Hex, secondary=OtherPlayer, CSR=[p1_tok]
    assert_eq!(
        step.actions.target_entity_idx[10] as usize,
        idx_map.hex_by_coord[&HexCoord::new(0, 0)]
    );
    assert_eq!(step.actions.secondary_entity_idx[10] as usize, p1_tok);
    let c_start = step.actions.target_entity_offsets[10] as usize;
    let c_end = step.actions.target_entity_offsets[11] as usize;
    assert_eq!(
        &step.actions.target_entity_indices[c_start..c_end],
        &[p1_tok as i32]
    );

    // Multi-target SubsetConfirm (AttackTargets)
    state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
        kind: SubsetSelectionKind::AttackTargets {
            attack_type: CombatType::Melee,
            eligible_instance_ids: vec![
                CombatInstanceId::from(TEST_VIS_ENEMY_1),
                CombatInstanceId::from(TEST_VIS_ENEMY_2),
            ],
        },
        pool_size: 2,
        max_selections: 2,
        min_selections: 1,
        selected: vec![0, 1],
    }));
    let sub_actions = vec![
        LegalAction::SubsetSelect { index: 0 },
        LegalAction::SubsetConfirm,
    ];
    let sub_step = encode_step_v2(&state, 0, &sub_actions);
    assert_step_v2_valid(&sub_step, &state, 0, &sub_actions, "subset attack targets");
    assert_eq!(sub_step.actions.target_entity_idx[0] as usize, vis1);
    assert_eq!(sub_step.actions.target_entity_idx[1] as usize, vis1);
    assert_eq!(
        &sub_step.actions.target_entity_indices[0..2],
        &[vis1 as i32, vis2 as i32]
    );
    assert_eq!(
        &sub_step.actions.action_target_ids[..],
        &[
            ENEMY_VOCAB.encode(ENEMY_DIGGERS),
            ENEMY_VOCAB.encode(ENEMY_DIGGERS),
            ENEMY_VOCAB.encode(ENEMY_PROWLERS),
        ]
    );

    // Single-enemy combat choices (SelectCombatEnemy, ForkedLightningTarget, WingsOfNightTarget, etc.)
    state.players[0].pending.active = Some(ActivePending::SelectCombatEnemy {
        unit_instance_id: Some(UnitInstanceId::from(TEST_UNIT_0)),
        card_id: None,
        unit_mana_cost: None,
        eligible_enemy_ids: vec![TEST_VIS_ENEMY_2.to_string()],
        template: Default::default(),
        continuation: Vec::new(),
    });
    let sce_ptrs = resolve_action_entity_pointers(
        &LegalAction::ResolveChoice { choice_index: 0 },
        &state,
        0,
        &idx_map,
    );
    assert_eq!(sce_ptrs.primary as usize, vis2);
    assert_eq!(sce_ptrs.secondary as usize, u0);

    // PvP Combat: UseBannerFear (OtherPlayer secondary), AssignPvpDamage*, StealPvpArtifact, ForcePvpRetreat
    state.combat = None;
    state.players[0].pending.active = None;
    state.pvp_combat = Some(Box::new(PvpCombatState {
        aggressor_idx: 0,
        defender_idx: 1,
        aggressor_id: state.players[0].id.clone(),
        defender_id: state.players[1].id.clone(),
        combat_hex_coord: HexCoord::new(0, 0),
        aggressor_origin: None,
        is_at_fortified_site: false,
        phase: PvpCombatPhase::Melee,
        sub_phase: PvpSubPhase::AssignDamage,
        current_attacker_id: Some(state.players[0].id.clone()),
        defender_attendance: Some(PvpDefenderAttendance::Full),
        consecutive_passes: 0,
        pre_attendance_plunder_checked: false,
        pending_attack: None,
        swiftness_removed: false,
        current_attack_unit_ids: Vec::new(),
        current_attack_unit_pools: BTreeMap::new(),
        current_block_unit_ids: Vec::new(),
        current_attack_mana_spent: 0,
        last_block_reduced_to_zero_by: None,
        blocked_units_by_player: BTreeMap::new(),
        blocked_enemy_counts_by_player: BTreeMap::new(),
        possessed_attacks: BTreeMap::new(),
        deferred_melee_attacks: BTreeMap::new(),
        wounds_to_hand_by_player: BTreeMap::new(),
        non_enemy_wounds_to_hand_pre_attack: Default::default(),
    }));
    let pvp_actions = vec![
        LegalAction::UseBannerFear {
            unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
            enemy_instance_id: CombatInstanceId::from(TEST_OPP_UNIT_0),
            attack_index: 0,
        },
        LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
        LegalAction::AssignPvpDamageToHero,
        LegalAction::AssignPvpDamageToUnit {
            unit_instance_id: UnitInstanceId::from(TEST_OPP_UNIT_0),
        },
        LegalAction::StealPvpArtifact {
            card_id: CardId::from(CARD_RUBY_RING),
            location: PvpArtifactLocation::Discard,
            unit_instance_id: None,
        },
        LegalAction::ForcePvpRetreat {
            destination: HexCoord::new(1, 0),
            cost: 2,
        },
    ];
    let pvp_step = encode_step_v2(&state, 0, &pvp_actions);
    assert_step_v2_valid(&pvp_step, &state, 0, &pvp_actions, "pvp combat");
    let (pvp_state_f, pvp_idx_map) = encode_state_v2(&state, 0);
    let opp_idx = pvp_idx_map.other_player_by_id[state.players[1].id.as_str()];
    assert_eq!(
        pvp_step.actions.target_entity_idx[0] as usize,
        pvp_idx_map.unit_by_instance_id[TEST_UNIT_0]
    );
    assert_eq!(pvp_step.actions.secondary_entity_idx[0] as usize, opp_idx);
    assert_eq!(pvp_step.actions.target_entity_idx[1] as usize, opp_idx);
    assert_eq!(pvp_step.actions.target_entity_idx[2] as usize, opp_idx);
    assert_eq!(pvp_step.actions.target_entity_idx[3] as usize, opp_idx);
    assert_eq!(pvp_step.actions.target_entity_idx[4] as usize, opp_idx);
    assert_eq!(
        pvp_step.actions.target_entity_idx[5] as usize,
        pvp_idx_map.hex_by_coord[&HexCoord::new(1, 0)]
    );
    assert_eq!(pvp_step.actions.secondary_entity_idx[5] as usize, opp_idx);
    assert_eq!(
        pvp_state_f.entities[opp_idx].entity_type,
        EntityType::OtherPlayer
    );
    let _ = state_f;
}

fn assert_state_bit_exact(a: &StateFeaturesV2, b: &StateFeaturesV2, ctx: &str) {
    assert_eq!(a.ids, b.ids, "{ctx}: state ids");
    assert_eq!(a.pool_offsets, b.pool_offsets, "{ctx}: pool_offsets");
    assert_eq!(
        a.scalars.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        b.scalars.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
        "{ctx}: state scalars"
    );
    assert_eq!(a.entities.len(), b.entities.len(), "{ctx}: entity len");
    for (i, (ea, eb)) in a.entities.iter().zip(b.entities.iter()).enumerate() {
        assert_eq!(ea.entity_type, eb.entity_type, "{ctx}: entity[{i}] type");
        assert_eq!(ea.vocab_ids, eb.vocab_ids, "{ctx}: entity[{i}] vocab_ids");
        assert_eq!(
            ea.scalars.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            eb.scalars.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "{ctx}: entity[{i}] scalars"
        );
    }
}

fn assert_actions_bit_exact(a: &ActionFeaturesV2, b: &ActionFeaturesV2, ctx: &str) {
    assert_eq!(a.action_ids, b.action_ids, "{ctx}: action_ids");
    assert_eq!(
        a.action_target_offsets, b.action_target_offsets,
        "{ctx}: action_target_offsets"
    );
    assert_eq!(
        a.action_target_ids, b.action_target_ids,
        "{ctx}: action_target_ids"
    );
    assert_eq!(
        a.target_entity_idx, b.target_entity_idx,
        "{ctx}: target_entity_idx"
    );
    assert_eq!(
        a.secondary_entity_idx, b.secondary_entity_idx,
        "{ctx}: secondary_entity_idx"
    );
    assert_eq!(
        a.target_entity_offsets, b.target_entity_offsets,
        "{ctx}: target_entity_offsets"
    );
    assert_eq!(
        a.target_entity_indices, b.target_entity_indices,
        "{ctx}: target_entity_indices"
    );
    assert_eq!(
        a.action_scalars.len(),
        b.action_scalars.len(),
        "{ctx}: action_scalars len"
    );
    for (i, (ra, rb)) in a
        .action_scalars
        .iter()
        .zip(b.action_scalars.iter())
        .enumerate()
    {
        assert_eq!(
            ra.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            rb.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            "{ctx}: action[{i}] scalars"
        );
    }
}

#[test]
fn encode_step_v2_13_category_hidden_info_invariance() {
    let altar_ruins = all_ruins_token_ids()
        .into_iter()
        .find(|id| is_altar_token(id.as_str()))
        .unwrap();
    let enemy_ruins = all_ruins_token_ids()
        .into_iter()
        .find(|id| is_enemy_token(id.as_str()))
        .unwrap();

    let mut mp = create_multiplayer_game(
        777,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        get_scenario(SCENARIO_FULL_CONQUEST_4P).unwrap(),
        SCENARIO_FULL_CONQUEST_4P,
    );
    place_initial_tiles(&mut mp);
    mp.round_phase = RoundPhase::PlayerTurns;
    mp.scenario_config.ambush_variant = true;
    mp.scenario_config.ambush_non_setup_rampaging = true;
    mp.players[0].move_points = 10;
    mp.players[0].discard = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
    ];
    mp.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(TEST_UNIT_0),
        unit_id: UnitId::from(UNIT_FORESTERS),
        level: 1,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    mp.players[1].position = Some(HexCoord::new(0, -1));
    mp.players[1].drafted_aa_cards = vec![CardId::from(CARD_FIREBALL)];
    mp.players[1].discard = vec![CardId::from(CARD_IMPROVISATION), CardId::from(CARD_PROMISE)];
    mp.players[1].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MARCH)),
        skill_id: None,
        unit_instance_id: None,
        options: Vec::new(),
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));

    // Unrevealed rampaging enemy + unrevealed ruins on (1, -1)
    let unrev_coord = HexCoord::new(1, -1);
    if let Some(h) = mp.map.hexes.get_mut(&unrev_coord.key()) {
        h.tile_id = TileId::Countryside1;
        h.rampaging_enemies.clear();
        h.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        h.enemies.clear();
        h.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: false,
        });
        h.ruins_token = Some(RuinsToken {
            token_id: altar_ruins.clone(),
            is_revealed: false,
        });
    }

    // Combat with hidden summoner at raw index 0 and visible enemy at raw index 1
    let summoner_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1));
    let diggers_tok = EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1));
    execute_enter_combat_entries(
        &mut mp,
        0,
        &[
            CombatEnemyEntry::encounter_only(summoner_tok, true),
            CombatEnemyEntry::encounter_only(diggers_tok, false),
        ],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .unwrap();
    if let Some(combat) = mp.combat.as_deref_mut() {
        let sum_id = combat.enemies[0].instance_id.clone();
        combat.enemies[0].is_summoner_hidden = true;
        combat.enemies[1].summoned_by_instance_id = Some(sum_id);
        combat.interactive_combat = Some(InteractiveCombatState {
            overseer_id: mp.players[1].id.clone(),
            target_enemy_instance_id: combat.enemies[1].instance_id.clone(),
            selected_color: Some(ManaColor::Red),
            reveal_status: InteractiveCombatRevealStatus::AwaitingSelection,
            bonus_fame_settled: false,
        });
    }

    mp.dummy_player = Some(DummyPlayer {
        hero: Hero::Tovak,
        deck: vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)],
        discard: vec![CardId::from(CARD_DETERMINATION)],
        crystals: BTreeMap::from([(BasicManaColor::Blue, 1)]),
        precomputed_turns: Vec::new(),
        current_turn_index: 0,
    });
    mp.volkare = Some(VolkareState {
        position: Some(HexCoord::new(0, 0)),
        movement_mode: VolkareMovementMode::Moving,
        mana_die: ManaColor::Red,
        selected_tactic: Some(TacticId::from(TACTIC_EARLY_BIRD)),
        round_order_token_flipped: false,
        is_defeated: false,
        army: Some(VolkareArmyState {
            level: 3,
            tokens: vec![HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 2)),
                color: EnemyColor::Green,
                is_revealed: false,
            }],
        }),
        deed_deck: vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)],
        deed_discard: vec![CardId::from(CARD_SWIFTNESS)],
        indecisive_unit_marks: vec![Some(ManaColor::Blue)],
        extra_hero_skills: Vec::new(),
        slowdown_kills: 0,
        pending_turn: None,
    });
    mp.ghostly_attacks = Some(GhostlyAttacksState {
        brown_token: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_MINOTAUR, 1))),
        red_token: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1))),
        pending_turn_triggers: BTreeMap::from([(0, GhostlyAttackTrigger::Brown)]),
        queued_attacks: BTreeMap::new(),
    });

    // Include enumerated legal actions PLUS synthetic combat/move/assign/block/pvp actions
    let undo = UndoStack::new();
    let mut actions = enumerate_legal_actions_with_undo(&mp, 0, &undo).actions;
    let vis1_id = mp.combat.as_ref().unwrap().enemies[1].instance_id.clone();
    actions.extend([
        LegalAction::Move {
            target: unrev_coord,
            cost: 2,
        },
        LegalAction::DeclareBlock {
            enemy_instance_id: vis1_id,
            attack_index: 0,
        },
        LegalAction::AssignDamageToHero {
            enemy_index: 1,
            attack_index: 0,
        },
        LegalAction::AssignDamageToUnit {
            enemy_index: 1,
            attack_index: 0,
            unit_instance_id: UnitInstanceId::from(TEST_UNIT_0),
        },
    ]);

    let before = encode_step_v2(&mp, 0, &actions);
    assert_step_v2_valid(&before, &mp, 0, &actions, "hidden-info before");

    // Mutate all 13 hidden categories
    let mut mutated = mp.clone();
    mutated.rng = RngState::new(999_999);
    mutated.rng.counter = 777;
    mutated.players[0].deck.reverse();
    mutated.players[0].discard.reverse();
    if let Some(ref mut d) = mutated.dummy_player {
        d.deck.reverse();
        d.precomputed_turns = vec![PrecomputedDummyTurn {
            cards_flipped: 3,
            bonus_flipped: 1,
            matched_color: Some(BasicManaColor::Red),
            deck_remaining_after: 0,
        }];
    }
    let cs_len = mutated.map.tile_deck.countryside.len();
    mutated.map.tile_deck.countryside = [TileId::Countryside2, TileId::Countryside3]
        .into_iter()
        .cycle()
        .take(cs_len)
        .collect();
    mutated.map.tile_deck.city_colors.reverse();
    for c in &mut mutated.decks.spell_deck {
        *c = CardId::from(CARD_MANA_BOLT);
    }
    for c in &mut mutated.decks.advanced_action_deck {
        *c = CardId::from(CARD_AGILITY);
    }
    for c in &mut mutated.decks.artifact_deck {
        *c = CardId::from(CARD_BANNER_OF_COURAGE);
    }
    for u in &mut mutated.decks.unit_deck {
        *u = UnitId::from(UNIT_UTEM_GUARDSMEN);
    }
    for u in &mut mutated.decks.elite_unit_deck {
        *u = UnitId::from(UNIT_ILLUSIONISTS);
    }
    mutated.enemy_tokens.green_draw =
        vec![EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_TRACKER, 2))];
    mutated.ruins_tokens.draw = vec![enemy_ruins.clone()];
    mutated.faction_tokens.elementalist_draw = vec![FactionTokenId::from(HEALING_HERBS)];
    mutated.faction_tokens.dark_crusaders_draw = vec![FactionTokenId::from(FIRE_GEM)];

    for hex in mutated.map.hexes.values_mut() {
        for e in &mut hex.enemies {
            if !e.is_revealed {
                e.token_id =
                    EnemyTokenId::from(format_enemy_token_id(ENEMY_CENTAUR_OUTRIDERS, 1));
            }
        }
        if let Some(ref mut rt) = hex.ruins_token {
            if !rt.is_revealed {
                rt.token_id = enemy_ruins.clone();
            }
        }
    }
    if let Some(combat) = mutated.combat.as_deref_mut() {
        combat.enemies[0].enemy_id = EnemyId::from(ENEMY_ORC_STONETHROWERS);
        combat.enemies[0].is_blocked = true;
        if let Some(ref mut ic) = combat.interactive_combat {
            ic.selected_color = Some(ManaColor::Green);
        }
    }
    let mut other_ids = Vec::new();
    for p in mutated.players.iter_mut().skip(1) {
        other_ids.push(p.id.clone());
        for c in &mut p.hand {
            *c = CardId::from(CARD_WOUND);
        }
        for c in &mut p.deck {
            *c = CardId::from(CARD_CRYSTALLIZE);
        }
        for c in &mut p.discard {
            *c = CardId::from(CARD_TRANQUILITY);
        }
        for c in &mut p.drafted_aa_cards {
            *c = CardId::from(CARD_AMBUSH);
        }
    }
    for oid in other_ids {
        mutated.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_SCOUT_OTHER),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: oid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::ScoutFameBonus {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_TRACKER, 1)),
                fame: 5,
            },
            created_at_round: 1,
            created_by_player_id: oid,
        });
    }
    mutated.players[0].remaining_hero_skills.reverse();
    if let Some(ref mut v) = mutated.volkare {
        for c in &mut v.deed_deck {
            *c = CardId::from(CARD_PROMISE);
        }
        if let Some(ref mut army) = v.army {
            for t in &mut army.tokens {
                if !t.is_revealed {
                    t.token_id = EnemyTokenId::from(format_enemy_token_id(
                        ENEMY_CORRUPTED_PRIESTS,
                        1,
                    ));
                }
            }
        }
    }
    if let Some(ref mut ga) = mutated.ghostly_attacks {
        ga.brown_token =
            Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_CORRUPTED_PRIESTS, 2)));
        ga.pending_turn_triggers
            .insert(0, GhostlyAttackTrigger::Both);
    }

    let after = encode_step_v2(&mutated, 0, &actions);
    assert_state_bit_exact(&before.state, &after.state, "13-category state invariance");
    assert_actions_bit_exact(
        &before.actions,
        &after.actions,
        "13-category action invariance",
    );
}

fn run_fuzz_playout(mut state: GameState, mut policy_rng: RngState, max_steps: usize, label: &str) {
    let mut undo = UndoStack::new();
    for step_num in 0..max_steps {
        if state.game_ended {
            break;
        }
        let actor_idx = interactive_player_id(&state)
            .and_then(|pid| state.players.iter().position(|p| p.id == *pid))
            .unwrap_or(state.current_player_index as usize);
        let mut legal = enumerate_legal_actions_with_undo(&state, actor_idx, &undo);
        legal.actions.retain(|a| !matches!(a, LegalAction::Undo));
        if legal.actions.is_empty() {
            break;
        }

        let encoded = encode_step_v2(&state, actor_idx, &legal.actions);
        assert_step_v2_valid(
            &encoded,
            &state,
            actor_idx,
            &legal.actions,
            &format!("{label} step={step_num}"),
        );

        let choice_idx = policy_rng
            .random_index(legal.actions.len())
            .expect("non-empty legal actions");
        let chosen = legal.actions[choice_idx].clone();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, actor_idx, &chosen, epoch).unwrap_or_else(
            |err| panic!("{label} step={step_num} actor={actor_idx} action={chosen:?} failed: {err:?}"),
        );
    }
}

#[test]
fn pursue_stragglers_maze_unit_select_volkare_coop_action_upgrades_and_ready_unit_target() {
    let mut state = create_multiplayer_game(
        404,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FULL_COOPERATION_2P).unwrap(),
        SCENARIO_FULL_COOPERATION_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    let player_pos = HexCoord::new(0, 0);
    let camp_pos = HexCoord::new(1, 0);
    let volkare_pos = HexCoord::new(1, -1);
    state.players[0].position = Some(player_pos);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].discard = vec![CardId::from(CARD_RAGE)];
    state.players[0].units = [
        PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_0),
            unit_id: UnitId::from(UNIT_FORESTERS),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        },
        PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_1),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        },
    ]
    .into_iter()
    .collect();
    state.volkare_camp = Some(VolkareCampState {
        coord: camp_pos,
        level: 3,
        is_conquered: true,
        pursued_hexes: BTreeMap::new(),
    });
    state.pending_volkare_coop = Some(PendingVolkareCoopState {
        mode: VolkareCoopMode::Assault,
        phase: VolkareCoopPhase::Proposing,
        volkare_coord: volkare_pos,
        proposer_idx: 0,
        eligible_defender_idxs: Vec::new(),
        invited_player_idxs: vec![1],
        distribution: vec![VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 0,
        }],
        accepted_player_idxs: Vec::new(),
        shared_die_color: None,
        participants: Vec::new(),
        active_participant_idx: 0,
        claimed_provoked_hexes: Vec::new(),
    });
    state.pending_action_upgrades = Some(ActionUpgradesState {
        displayed_aas: vec![CardId::from(CARD_AGILITY)],
        remaining_pick_order: vec![state.players[0].id.clone()],
        scores: Vec::new(),
    });

    let (_, idx_map) = encode_state_v2(&state, 0);
    let p1_tok = idx_map.other_player_by_id[state.players[1].id.as_str()];

    // 1. PursueStragglers with player.position != volkare_camp.coord -> resolves to player_pos
    let pursue = vec![LegalAction::PursueStragglers {
        target: mk_types::enums::PursuitTarget::Green,
    }];
    let pursue_step = encode_step_v2(&state, 0, &pursue);
    assert_step_v2_valid(&pursue_step, &state, 0, &pursue, "pursue_stragglers");
    assert_eq!(
        pursue_step.actions.target_entity_idx[0] as usize,
        idx_map.hex_by_coord[&player_pos]
    );
    assert_ne!(
        pursue_step.actions.target_entity_idx[0] as usize,
        idx_map.hex_by_coord[&camp_pos]
    );

    // 2. ProposeVolkareCoop -> primary = volkare_coord Hex, secondary = OtherPlayer(1), CSR = [OtherPlayer(1)]
    let vcoop = vec![LegalAction::ProposeVolkareCoop {
        invited_player_idxs: vec![1],
        distribution: vec![VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: 1,
            common_count: 0,
        }],
    }];
    let vcoop_step = encode_step_v2(&state, 0, &vcoop);
    assert_step_v2_valid(&vcoop_step, &state, 0, &vcoop, "propose_volkare_coop");
    assert_eq!(
        vcoop_step.actions.target_entity_idx[0] as usize,
        idx_map.hex_by_coord[&volkare_pos]
    );
    assert_eq!(vcoop_step.actions.secondary_entity_idx[0] as usize, p1_tok);
    assert_eq!(vcoop_step.actions.target_entity_indices, vec![p1_tok as i32]);

    // 3. ReadyUnitTarget { eligible_unit_indices: vec![1] } with 2 owned units -> selects TEST_UNIT_1
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::ReadyUnitTarget {
            eligible_unit_indices: vec![1],
        },
    }));
    let ready_actions = vec![LegalAction::ResolveChoice { choice_index: 0 }];
    let ready_step = encode_step_v2(&state, 0, &ready_actions);
    assert_step_v2_valid(&ready_step, &state, 0, &ready_actions, "ready_unit_target");
    assert_eq!(
        ready_step.actions.target_entity_idx[0] as usize,
        idx_map.unit_by_instance_id[TEST_UNIT_1]
    );

    // 4. MazeUnitSelect with Some(1) -> (TEST_UNIT_1, hex), and None -> (-1, hex)
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop, CardEffect::Noop],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MazeUnitSelect {
            hex_coord: camp_pos,
            site_type: mk_types::enums::SiteType::Maze,
            eligible_unit_indices: vec![Some(1), None],
        },
    }));
    let maze_actions = vec![
        LegalAction::ResolveChoice { choice_index: 0 },
        LegalAction::ResolveChoice { choice_index: 1 },
    ];
    let maze_step = encode_step_v2(&state, 0, &maze_actions);
    assert_step_v2_valid(&maze_step, &state, 0, &maze_actions, "maze_unit_select");
    assert_eq!(
        maze_step.actions.target_entity_idx[0] as usize,
        idx_map.unit_by_instance_id[TEST_UNIT_1]
    );
    assert_eq!(
        maze_step.actions.secondary_entity_idx[0] as usize,
        idx_map.hex_by_coord[&camp_pos]
    );
    assert_eq!(maze_step.actions.target_entity_idx[1], -1);
    assert_eq!(
        maze_step.actions.secondary_entity_idx[1] as usize,
        idx_map.hex_by_coord[&camp_pos]
    );

    // 5. ResolveActionUpgrades: ThrowAwayCard -> owned HandCard/DiscardCard, PickAdvancedAction/Skip -> -1
    state.players[0].pending.active = Some(ActivePending::ActionUpgrades(PendingActionUpgrades {
        phase: ActionUpgradesPhase::SelectThrowAwayCard,
        throwable_cards: vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)],
        selected_aa_index: Some(0),
    }));
    let upgrade_actions = vec![
        LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::ThrowAwayCard { card_index: 0 },
        },
        LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::ThrowAwayCard { card_index: 1 },
        },
        LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::PickAdvancedAction { aa_index: 0 },
        },
        LegalAction::ResolveActionUpgrades {
            action: ActionUpgradesAction::Skip,
        },
    ];
    let up_step = encode_step_v2(&state, 0, &upgrade_actions);
    assert_step_v2_valid(&up_step, &state, 0, &upgrade_actions, "action_upgrades");
    assert_eq!(
        up_step.actions.target_entity_idx[0] as usize,
        idx_map.hand_by_index[0]
    );
    assert_eq!(
        up_step.actions.target_entity_idx[1] as usize,
        idx_map.discard_by_card_id[CARD_RAGE]
    );
    assert_eq!(up_step.actions.target_entity_idx[2], -1);
    assert_eq!(up_step.actions.target_entity_idx[3], -1);
}

#[test]
fn multi_seed_playout_fuzz_solo_first_recon_2p_coop_and_pvp() {
    let mut total_scenarios_run = 0u32;

    // 1. Solo Conquest
    for (seed, hero) in [
        (11, Hero::Arythea),
        (22, Hero::Tovak),
        (33, Hero::Goldyx),
        (44, Hero::Norowas),
    ] {
        let mut state = create_solo_game_with_scenario(
            seed,
            hero,
            get_scenario(SCENARIO_SOLO_CONQUEST).unwrap(),
            SCENARIO_SOLO_CONQUEST,
        );
        place_initial_tiles(&mut state);
        run_fuzz_playout(
            state,
            RngState::new(seed + 1000),
            160,
            SCENARIO_SOLO_CONQUEST,
        );
        total_scenarios_run += 1;
    }

    // 2. First Reconnaissance
    for (seed, hero) in [(55, Hero::Wolfhawk), (66, Hero::Krang)] {
        let mut state = create_solo_game_with_scenario(
            seed,
            hero,
            get_scenario(SCENARIO_FIRST_RECONNAISSANCE).unwrap(),
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        place_initial_tiles(&mut state);
        run_fuzz_playout(
            state,
            RngState::new(seed + 2000),
            160,
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        total_scenarios_run += 1;
    }

    // 3. 2p Cooperative (Full Cooperation 2p)
    for seed in [77, 88] {
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Arythea, Hero::Norowas],
            get_scenario(SCENARIO_FULL_COOPERATION_2P).unwrap(),
            SCENARIO_FULL_COOPERATION_2P,
        );
        place_initial_tiles(&mut state);
        run_fuzz_playout(state, RngState::new(seed + 3000), 160, LABEL_2P_COOP);
        total_scenarios_run += 1;
    }

    // 4. 2p PvP (Full Conquest 2p)
    for seed in [99, 111] {
        let mut state = create_multiplayer_game(
            seed,
            &[Hero::Braevalar, Hero::Tovak],
            get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        place_initial_tiles(&mut state);
        run_fuzz_playout(state, RngState::new(seed + 4000), 160, LABEL_2P_PVP);
        total_scenarios_run += 1;
    }

    assert_eq!(total_scenarios_run, 10);
}

#[test]
fn energy_flow_spend_rival_unit_points_to_other_player_or_none_on_skip() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    let rival_id = state.players[1].id.clone();
    state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from("rival_u0"),
        unit_id: UnitId::from(UNIT_UTEM_GUARDSMEN),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution: ChoiceResolution::EnergyFlowSpendRivalUnit {
            rival_player_id: rival_id.clone(),
            eligible_unit_indices: vec![0],
            remaining_rival_ids: Vec::new(),
            max_level: 2,
        },
    }));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let (_obs, map) = mk_features::v2::state_encoder::encode_state_v2(&state, 0);
    let act_feats =
        mk_features::v2::action_encoder::encode_actions_v2(&state, 0, &legal.actions, &map);

    let skip_idx = legal
        .actions
        .iter()
        .position(|a| *a == LegalAction::ResolveChoice { choice_index: 0 })
        .unwrap();
    let spend_idx = legal
        .actions
        .iter()
        .position(|a| *a == LegalAction::ResolveChoice { choice_index: 1 })
        .unwrap();

    assert_eq!(act_feats.target_entity_idx[skip_idx], -1);
    assert_eq!(act_feats.secondary_entity_idx[skip_idx], -1);
    assert_eq!(
        act_feats.target_entity_idx[spend_idx],
        map.other_player_by_id[rival_id.as_str()] as i32
    );
    assert_eq!(act_feats.secondary_entity_idx[spend_idx], -1);
}
