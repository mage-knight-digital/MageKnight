use super::test_sites::place_player_on_site;
use super::*;
use crate::client_state::to_client_state;
use crate::commerce;
use mk_data::enemies::ENEMY_SWAMP_DRAGON;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{lost_relic_competitive_3p, SCENARIO_LOST_RELIC_COMPETITIVE_3P};
use mk_types::effect::EffectCondition;
use mk_types::hex::HexCoord;
use mk_types::scoring::ScoringModuleType;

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
