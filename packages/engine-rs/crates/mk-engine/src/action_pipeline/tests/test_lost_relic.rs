use super::test_sites::place_player_on_site;
use super::*;
use crate::client_state::to_client_state;
use crate::commerce;
use mk_data::enemies::ENEMY_SWAMP_DRAGON;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{lost_relic_competitive_3p, SCENARIO_LOST_RELIC_COMPETITIVE_3P};
use mk_types::effect::EffectCondition;
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::scoring::{ExpansionId, ScoringModuleType};

fn relic_game() -> GameState {
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        lost_relic_competitive_3p(),
        SCENARIO_LOST_RELIC_COMPETITIVE_3P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    for player in &mut state.players {
        player.pending = Default::default();
    }
    state
}

fn guarded_city(state: &mut GameState) -> HexCoord {
    let pos = place_player_on_site(state, SiteType::City);
    state
        .map
        .hexes
        .get_mut(&pos.key())
        .unwrap()
        .enemies
        .push(HexEnemy {
            color: EnemyColor::Red,
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SWAMP_DRAGON, 1)),
            is_revealed: false,
        });
    state.players[0].position = Some(pos.neighbors()[0]);
    state.players[0].move_points = 2;
    pos
}

fn end_phase(state: &mut GameState, undo: &mut UndoStack) -> ApplyResult {
    apply_enumerated(state, undo, |a| matches!(a, LegalAction::EndCombatPhase))
}

#[test]
fn failed_assault_leaves_the_same_revealed_dragon_and_no_claim() {
    let mut state = relic_game();
    let city = guarded_city(&mut state);
    let origin = state.players[0].position;
    let token = state.map.hexes[&city.key()].enemies[0].token_id.clone();
    let view = to_client_state(&state, &state.players[1].id);
    let hex = &view.map.hexes[&city.key()];
    let site = hex.site.as_ref().unwrap();
    assert_eq!(site.is_destroyed, Some(true));
    assert_eq!((site.city_level, site.city_color), (None, None));
    assert_eq!(hex.enemies[0].token_id, None);

    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        |a| matches!(a, LegalAction::Move { target, .. } if *target == city),
    );
    assert!(!undo.can_undo());
    end_phase(&mut state, &mut undo);
    state.players[0].combat_accumulator.block_elements.physical = 10;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::DeclareBlock { .. })
    });
    for _ in 0..3 {
        end_phase(&mut state, &mut undo);
    }
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].position, origin);
    assert_eq!(state.players[0].relic_pieces, 0);
    assert_eq!(state.players[0].reputation, 0);
    let view = to_client_state(&state, &state.players[1].id);
    let hex = &view.map.hexes[&city.key()];
    assert_eq!(hex.enemies[0].token_id.as_ref(), Some(&token));
    assert!(hex.shield_tokens.is_empty());
    assert!(!hex.site.as_ref().unwrap().is_conquered);
    assert!(!state.scenario_end_triggered);

    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    state.players[1].position = Some(city.neighbors()[1]);
    state.players[1].move_points = 2;
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == city)
    });
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.enemies.len(), 1);
    assert!(matches!(&combat.enemies[0].origin,
        CombatEnemyOrigin::MapToken { token_id, .. } if token_id == &token
    ));
}

#[test]
fn last_guard_grants_one_shield_and_piece_and_everyone_gets_a_turn() {
    let mut state = relic_game();
    let city = guarded_city(&mut state);
    state.players[0].relic_pieces = 1;
    state.players[1].relic_pieces = 1;
    let mut undo = UndoStack::new();
    apply_enumerated(
        &mut state,
        &mut undo,
        |a| matches!(a, LegalAction::Move { target, .. } if *target == city),
    );
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.ranged = 9;
    attack.ranged_elements.physical = 9;
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    let result = end_phase(&mut state, &mut undo);
    let hero = &state.players[0];
    assert_eq!(hero.position, Some(city));
    assert_eq!((hero.relic_pieces, hero.reputation), (2, 0));
    assert_eq!(result.events.iter().filter(|e| matches!(e,
        GameEvent::SiteConquered { player_id, site_type: SiteType::City } if player_id == &hero.id
    )).count(), 1);
    let view = to_client_state(&state, &state.players[1].id);
    assert_eq!(view.players[0].relic_pieces, Some(2));
    let hex = &state.map.hexes[&city.key()];
    assert!(hex.enemies.is_empty());
    assert_eq!(hex.shield_tokens, std::slice::from_ref(&hero.id));
    let site = hex.site.as_ref().unwrap();
    assert!(site.is_conquered);
    assert_eq!(site.owner.as_ref(), Some(&hero.id));
    assert!(!commerce::site_accessible_for_interaction(
        &state, &hero.id, site
    ));
    assert!(!commerce::site_accessible_for_recruitment_at(
        &state, city, site, &hero.id
    ));
    assert_eq!(
        commerce::compute_effective_influence(&state, 0),
        hero.influence_points
    );
    assert_eq!(
        crate::end_turn::count_adjacent_site_hand_bonus(&state, 0),
        0
    );
    assert!(!crate::effect_queue::evaluate_condition_pub(
        &state,
        0,
        &EffectCondition::AtFortifiedSite
    ));
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(4));
    let mut day = state.clone();
    crate::end_turn::end_round(&mut day);
    assert!(day.game_ended && day.round == 1);

    for (idx, remaining) in [(0, 3), (1, 2), (2, 1), (0, 0)] {
        assert_eq!(
            crate::legal_actions::active_player_id(&state),
            Some(&state.players[idx].id)
        );
        state.players[idx]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        apply_enumerated_for(&mut state, &mut undo, idx, |a| {
            matches!(a, LegalAction::EndTurn)
        });
        if state.players[idx].pending.has_active() {
            apply_enumerated_for(&mut state, &mut undo, idx, |a| {
                matches!(
                    a,
                    LegalAction::ChooseLevelUpSkill {
                        from_common_pool: false,
                        ..
                    }
                )
            });
            apply_enumerated_for(&mut state, &mut undo, idx, |a| {
                matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
            });
        }
        assert_eq!(state.final_turns_remaining, Some(remaining));
        assert_eq!(state.game_ended, remaining == 0);
    }
    assert_eq!(
        state.final_score_result.unwrap().objective_completed,
        Some(true)
    );
}

#[test]
fn relic_titles_and_mission_success_are_independent_of_overall_rank() {
    for (counts, scores, complete) in [
        ([2, 1, 0], [12, 4, 0], true),
        ([1, 1, 0], [6, 6, 0], false),
        ([0; 3], [0; 3], false),
    ] {
        let mut state = relic_game();
        for (p, count) in state.players.iter_mut().zip(counts) {
            p.relic_pieces = count;
        }
        state.players[2].fame = 50;
        state.round = 2;
        state.time_of_day = TimeOfDay::Night;
        crate::end_turn::end_round(&mut state);
        assert_eq!(state.winning_player_id.as_ref(), Some(&state.players[2].id));
        let result = state.final_score_result.unwrap();
        assert_eq!(result.objective_completed, Some(complete));
        for (i, player) in result.player_results.iter().enumerate() {
            let [module] = &player.module_results[..] else {
                panic!("expected relic scoring alone")
            };
            assert_eq!(module.module_type, ScoringModuleType::Relic);
            assert_eq!(module.points, scores[i]);
            assert_eq!(module.breakdown[0].quantity, Some(counts[i]));
            assert_eq!(
                module.title.as_ref().map(|t| (t.bonus, t.is_tied)),
                match scores[i] {
                    12 => Some((4, false)),
                    6 => Some((2, true)),
                    _ => None,
                }
            );
        }
    }
}

#[test]
fn lost_relic_coop_setup_and_quick_start_all_counts() {
    use mk_data::scenarios::{
        effective_tactic_removal_mode, get_scenario, is_cooperative_scenario,
        SCENARIO_LOST_RELIC_COOP_2P, SCENARIO_LOST_RELIC_COOP_3P, SCENARIO_LOST_RELIC_COOP_4P,
    };

    let heroes = [Hero::Arythea, Hero::Braevalar, Hero::Tovak, Hero::Goldyx];
    for (n, id, shape, expected_eff_removal, expected_expansions) in [
        (
            2,
            SCENARIO_LOST_RELIC_COOP_2P,
            MapShape::Open4,
            TacticRemovalMode::VoteOne,
            &[ExpansionId::ShadesOfTezla][..],
        ),
        (
            3,
            SCENARIO_LOST_RELIC_COOP_3P,
            MapShape::Open5,
            TacticRemovalMode::VoteOne,
            &[ExpansionId::ShadesOfTezla][..],
        ),
        (
            4,
            SCENARIO_LOST_RELIC_COOP_4P,
            MapShape::Open5,
            TacticRemovalMode::None,
            &[ExpansionId::ShadesOfTezla, ExpansionId::LostLegion][..],
        ),
    ] {
        let config = get_scenario(id).unwrap();
        assert_eq!((config.min_players, config.max_players), (n as u32, n as u32));
        assert_eq!(config.map_shape, shape);
        assert_eq!(config.enabled_expansions, expected_expansions);
        assert!(is_cooperative_scenario(&config));
        assert!(config.destroyed_cities);
        assert!(!config.pvp_enabled);
        assert!(!config.allows_concede);
        assert!(config.remove_competitive_spells);
        assert!(!config.remove_interactive_skills);
        assert_eq!(config.dummy_tactic_order, DummyTacticOrder::BeforeHumans);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::VoteOne);
        assert_eq!(effective_tactic_removal_mode(n, &config), expected_eff_removal);
        assert_eq!(config.total_rounds, 2);
        assert_eq!(
            (config.countryside_tile_count, config.core_tile_count, config.city_tile_count),
            ((n + 5) as u32, n as u32, (n + 1) as u32)
        );
        assert_eq!(
            config.volkare_camp_tile,
            if n == 4 {
                VolkareCampTileMode::CityReplacementGuaranteed
            } else {
                VolkareCampTileMode::Excluded
            }
        );

        let mut state = crate::setup::try_create_multiplayer_game(42, &heroes[..n], config, id).unwrap();
        crate::setup::place_initial_tiles(&mut state);
        assert!(state.dummy_player.is_some(), "{id} must spawn Dummy player");
        assert!(state.dummy_player_tactic.is_some(), "{id} Dummy picks before humans");
        assert_eq!(state.source.dice.len(), n + 3);
        assert_eq!(state.offers.units.len(), n + 3);
        assert_eq!(state.map.tile_deck.countryside.len(), n + 2);
        assert_eq!(state.map.tile_deck.core.len(), 2 * n + 1);
        if n == 4 {
            let bottom = &state.map.tile_deck.core[state.map.tile_deck.core.len() - 5..];
            assert!(bottom.contains(&TileId::CoreVolkare));
            assert_eq!(
                bottom.iter().filter(|&&t| mk_data::tiles::is_city_tile(t)).count(),
                4
            );
        } else {
            assert!(!state.map.tile_deck.core.contains(&TileId::CoreVolkare));
        }

        let mut undo = UndoStack::new();
        for idx in 0..n {
            assert_eq!(state.players[idx].level, 3);
            assert_eq!(state.players[idx].fame, 9);
            assert_eq!(state.players[idx].reputation, 0);
            assert_eq!(
                crate::legal_actions::interactive_player_id(&state),
                Some(&state.players[idx].id)
            );
            apply_enumerated_for(&mut state, &mut undo, idx, |a| {
                matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. })
            });
            apply_enumerated_for(&mut state, &mut undo, idx, |a| {
                matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
            });
        }
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    }
}

#[test]
fn lost_relic_coop_4p_core_volkare_explore_and_unfortified_assault() {
    use mk_data::scenarios::{lost_relic_coop_4p, SCENARIO_LOST_RELIC_COOP_4P};
    use mk_data::units::UNIT_HEROES;

    let mut state = crate::setup::create_multiplayer_game(
        77,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        lost_relic_coop_4p(),
        SCENARIO_LOST_RELIC_COOP_4P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    for player in &mut state.players {
        player.pending = Default::default();
    }
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = vec![TileId::CoreVolkare];
    // Guarantee an inland slot for Core exploration.
    let target_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && !crate::legal_actions::explore::is_coastline_slot(s, state.scenario_config.map_shape, &state.map.tile_slots))
        .map(|s| s.coord)
        .unwrap();
    let camp_coord = target_slot;
    let fame_before = state.players[0].fame;
    let explorer_pos = camp_coord.neighbor(HexDirection::SW).neighbor(HexDirection::SW);
    state.map.hexes.insert(
        explorer_pos.key(),
        HexState {
            coord: explorer_pos,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingB,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Default::default(),
        },
    );
    state.players[0].position = Some(explorer_pos);
    state.players[0].move_points = 2;
    let explored_tile = crate::movement::execute_explore_with_params(
        &mut state,
        0,
        target_slot,
        Some(0),
        2,
        0,
    )
    .unwrap();
    assert_eq!(explored_tile, TileId::CoreVolkare);
    // +1 tile explored + +1 destroyed city tile explored = +2 Fame.
    assert_eq!(state.players[0].fame, fame_before + 2);

    // Core Draconum on E replaced with green Orc Marauder; NW Orc Marauder preserved.
    let east_coord = camp_coord.neighbor(HexDirection::E);
    let east_hex = &state.map.hexes[&east_coord.key()];
    assert_eq!(east_hex.rampaging_enemies.as_slice(), &[RampagingEnemyType::OrcMarauder]);
    assert_eq!(east_hex.enemies[0].color, EnemyColor::Green);
    let nw_coord = camp_coord.neighbor(HexDirection::NW);
    let nw_hex = &state.map.hexes[&nw_coord.key()];
    assert_eq!(nw_hex.rampaging_enemies.as_slice(), &[RampagingEnemyType::OrcMarauder]);
    assert_eq!(nw_hex.enemies[0].color, EnemyColor::Green);

    // Camp guard is a hidden Red token; moving across SW interior wall costs 2 (not 3).
    let sw_coord = camp_coord.neighbor(HexDirection::SW);
    assert!(crate::movement::has_wall_between(&state.map, sw_coord, camp_coord));
    assert_eq!(state.map.hexes[&camp_coord.key()].enemies[0].color, EnemyColor::Red);
    let step = crate::movement::evaluate_move_step(&state, 0, sw_coord, camp_coord);
    assert_eq!(step.cost, Some(2));

    state.players[0].position = Some(sw_coord);
    state.players[0].move_points = 2;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == camp_coord)
    });
    // Adjacent rampaging Orc Marauders on CoreVolkare prompt optional challenge selection first.
    if matches!(
        state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::ChallengeRampagingSelection(_))
    ) {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ConfirmRampagingChallenge)
        });
    }
    let combat = state.combat.as_ref().expect("entering ruined VolkaresCamp triggers combat");
    assert_eq!(combat.combat_context, CombatContext::DestroyedCity);
    assert!(!combat.is_wall_fortified);
    assert!(!combat.is_at_fortified_site);
    assert!(!crate::combat_resolution::is_assault_combat(combat));
    assert!(!crate::combat_resolution::unit_requires_heroes_assault_payment(combat, UNIT_HEROES));

    // Defeat the guard -> gain 1 relic piece + shield.
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.ranged = 30;
    attack.ranged_elements.physical = 30;
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    end_phase(&mut state, &mut undo);
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].relic_pieces, 1);
    assert_eq!(state.map.hexes[&camp_coord.key()].shield_tokens, vec![state.players[0].id.clone()]);
}

#[test]
fn lost_relic_coop_final_turns_defeat_and_scoring_matrix() {
    use mk_data::scenarios::{lost_relic_coop_2p, SCENARIO_LOST_RELIC_COOP_2P};

    // Victory with final turns skipping Dummy + immediate end on round end.
    let mut state = crate::setup::create_multiplayer_game(
        10,
        &[Hero::Arythea, Hero::Tovak],
        lost_relic_coop_2p(),
        SCENARIO_LOST_RELIC_COOP_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    for p in &mut state.players {
        p.pending = Default::default();
        p.fame = 12;
    }
    state.players[0].fame = 10;
    state.players[0].relic_pieces = 1;
    state.players[1].relic_pieces = 1;
    let city = guarded_city(&mut state);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == city)
    });
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.ranged = 30;
    attack.ranged_elements.physical = 30;
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    end_phase(&mut state, &mut undo);
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(3));
    let dummy_idx_before = state.dummy_player.as_ref().unwrap().current_turn_index;
    let dummy_cards = state.dummy_player.as_ref().unwrap().deck.len() as i32;

    // Immediate end if round finishes during final turns.
    let mut round_ended = state.clone();
    crate::end_turn::end_round(&mut round_ended);
    assert!(round_ended.game_ended);
    assert_eq!(round_ended.winning_player_id, Some(state.players[0].id.clone()));

    // Normal final turns: P0 -> P1 -> Dummy skipped -> P0 -> game end.
    for (idx, rem) in [(0, 2), (1, 1), (0, 0)] {
        assert_eq!(crate::legal_actions::active_player_id(&state), Some(&state.players[idx].id));
        state.players[idx].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        apply_enumerated_for(&mut state, &mut undo, idx, |a| matches!(a, LegalAction::EndTurn));
        while state.players[idx].pending.has_active() {
            apply_enumerated_for(&mut state, &mut undo, idx, |a| {
                matches!(
                    a,
                    LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. }
                        | LegalAction::ChooseLevelUpAdvancedAction { .. }
                )
            });
        }
        assert_eq!(state.final_turns_remaining, Some(rem));
        assert_eq!(state.dummy_player.as_ref().unwrap().current_turn_index, dummy_idx_before);
    }
    assert!(state.game_ended);
    let score = state.final_score_result.unwrap();
    assert_eq!(score.objective_completed, Some(true));
    // P0 gained dragon Fame above P1 (12), so LowestFame uses P1's 12.
    assert!(state.players[0].fame > state.players[1].fame);
    assert_eq!(score.player_results[0].base_score, 12);
    assert_eq!(score.player_results[1].base_score, 12);
    let relic = score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Relic)
        .unwrap();
    // 3 pieces * 5 = 15 + 5 (every player >= 1) + 10 (all found) = 30
    assert_eq!(relic.points, 30);
    assert!(relic.title.is_none());
    let time = score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    assert!(!time.breakdown.iter().any(|b| b.description == "Rounds finished early"));
    assert_eq!(time.points, dummy_cards + 5);

    // Defeat matrix: incomplete without every_player_found_bonus.
    let mut defeat = crate::setup::create_multiplayer_game(
        11,
        &[Hero::Arythea, Hero::Tovak],
        lost_relic_coop_2p(),
        SCENARIO_LOST_RELIC_COOP_2P,
    );
    defeat.round_phase = RoundPhase::PlayerTurns;
    defeat.players[0].relic_pieces = 2;
    defeat.players[1].relic_pieces = 0;
    defeat.round = 2;
    defeat.time_of_day = TimeOfDay::Night;
    crate::end_turn::end_round(&mut defeat);
    assert!(defeat.game_ended);
    assert_eq!(defeat.winning_player_id, None);
    let defeat_score = defeat.final_score_result.unwrap();
    assert_eq!(defeat_score.objective_completed, Some(false));
    let defeat_relic = defeat_score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Relic)
        .unwrap();
    assert_eq!(defeat_relic.points, 10);
    let defeat_time = defeat_score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    assert_eq!(defeat_time.points, 0);
}

#[test]
fn lost_relic_solo_setup_movement_final_turns_and_scoring() {
    use mk_data::scenarios::{is_cooperative_scenario, lost_relic_solo, SCENARIO_LOST_RELIC_SOLO};
    use mk_data::units::UNIT_HEROES;

    let config = lost_relic_solo();
    assert!(!is_cooperative_scenario(&config));
    assert_eq!(config.map_shape, MapShape::Open3);
    assert_eq!(
        (config.countryside_tile_count, config.core_tile_count, config.city_tile_count),
        (6, 1, 2)
    );
    assert_eq!(config.dummy_tactic_order, DummyTacticOrder::AfterHumans);
    assert_eq!(config.tactic_removal_mode, TacticRemovalMode::AllUsed);

    let mut state = crate::setup::create_solo_game_with_scenario(
        99,
        Hero::Arythea,
        config,
        SCENARIO_LOST_RELIC_SOLO,
    );
    crate::setup::place_initial_tiles(&mut state);
    assert!(state.dummy_player.is_some());
    assert!(state.dummy_player_tactic.is_none());
    assert_eq!(state.map.tile_deck.countryside.len(), 3);
    assert_eq!(state.map.tile_deck.core.len(), 3);

    // Quick-start Level 3 rewards during TacticsSelection resolve before picking a tactic.
    state.round_phase = RoundPhase::TacticsSelection;
    assert!(matches!(
        state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::LevelUpReward(_))
    ));

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. })
    });
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });
    assert!(!state.players[0].pending.has_active());

    // Red City Wasteland costs 2 Move and Heroes pays no assault fee.
    state.round_phase = RoundPhase::PlayerTurns;
    let city = HexCoord::new(5, 0);
    state.map.hexes.insert(
        city.key(),
        HexState {
            coord: city,
            terrain: Terrain::Wasteland,
            tile_id: TileId::Core8RedCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: arrayvec::ArrayVec::from_iter([HexEnemy {
                color: EnemyColor::Red,
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SWAMP_DRAGON, 1)),
                is_revealed: false,
            }]),
            ruins_token: None,
            shield_tokens: Default::default(),
        },
    );
    let adj = city.neighbors()[0];
    state.map.hexes.insert(
        adj.key(),
        HexState {
            coord: adj,
            terrain: Terrain::Plains,
            tile_id: TileId::Core8RedCity,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Default::default(),
        },
    );
    state.players[0].position = Some(adj);
    state.players[0].move_points = 2;
    state.players[0].relic_pieces = 1;
    assert_eq!(crate::movement::evaluate_move_step(&state, 0, adj, city).cost, Some(2));
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == city)
    });
    assert!(!crate::combat_resolution::unit_requires_heroes_assault_payment(
        state.combat.as_ref().unwrap(),
        UNIT_HEROES
    ));
    let attack = &mut state.players[0].combat_accumulator.attack;
    attack.ranged = 30;
    attack.ranged_elements.physical = 30;
    execute_attack(&mut state, &mut undo, CombatType::Ranged, 1);
    end_phase(&mut state, &mut undo);
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(2));
    let dummy_cards = state.dummy_player.as_ref().unwrap().deck.len() as i32;
    let dummy_idx = state.dummy_player.as_ref().unwrap().current_turn_index;
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    while state.players[0].pending.has_active() {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(
                a,
                LegalAction::ChooseLevelUpSkill { from_common_pool: false, .. }
                    | LegalAction::ChooseLevelUpAdvancedAction { .. }
            )
        });
    }
    assert_eq!(state.final_turns_remaining, Some(1));
    assert_eq!(state.dummy_player.as_ref().unwrap().current_turn_index, dummy_idx);
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated(&mut state, &mut undo, |a| matches!(a, LegalAction::EndTurn));
    assert!(state.game_ended);
    assert_eq!(state.winning_player_id, Some(state.players[0].id.clone()));
    let score = state.final_score_result.unwrap();
    let relic = score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Relic)
        .unwrap();
    // 2 * 5 + 10 = 20
    assert_eq!(relic.points, 20);
    let time = score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    // Round 1 early finish: +30 + dummy_cards + 5
    assert_eq!(time.points, 30 + dummy_cards + 5);

    // Round 2 defeat sets winning_player_id = None.
    let mut defeat = crate::setup::create_solo_game_with_scenario(
        100,
        Hero::Arythea,
        lost_relic_solo(),
        SCENARIO_LOST_RELIC_SOLO,
    );
    defeat.round = 2;
    defeat.time_of_day = TimeOfDay::Night;
    defeat.players[0].relic_pieces = 1;
    crate::end_turn::end_round(&mut defeat);
    assert!(defeat.game_ended);
    assert_eq!(defeat.winning_player_id, None);
}
