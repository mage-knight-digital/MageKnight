//! Falsifiable behavioral proofs and edge-case tests for `mk-search`.

use mk_data::cards::{
    CARD_CONCENTRATION, CARD_CRYSTALLIZE, CARD_DETERMINATION, CARD_IMPROVISATION, CARD_MANA_DRAW,
    CARD_MARCH, CARD_PROMISE, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_THREATEN,
    CARD_TRANQUILITY, CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::combat::{execute_enter_combat, EnterCombatOptions};
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::scoring::calculate_solo_live_score;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_search::gumbel::qtransform_completed_by_mix_value;
use mk_search::{
    EvalWave, GumbelSearchConfig, SearchError, SearchResult, SearchRewardConfig, SearchRootInput,
    SearchSession,
};
use mk_types::enums::{GamePhase, Hero, RoundPhase};
use mk_types::ids::{CardId, EnemyTokenId};
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::rng::RngState;
use mk_types::state::GameState;
use proptest::prelude::*;

/// Advance a freshly created solo game past tactics selection into the first player turn.
fn create_player_turn_state(seed: u32, hero: Hero) -> (GameState, LegalActionSet) {
    let mut state = create_solo_game(seed, hero);
    let mut undo = UndoStack::new_checkpoint_tracker();
    for _ in 0..16 {
        let legal = enumerate_legal_actions(&state, 0);
        if state.round_phase == RoundPhase::PlayerTurns && state.phase == GamePhase::Round {
            return (state, legal);
        }
        assert!(!legal.actions.is_empty(), "expected tactic/setup action");
        let epoch = legal.epoch;
        apply_legal_action(&mut state, &mut undo, 0, &legal.actions[0], epoch)
            .expect("setup action must succeed");
    }
    panic!("failed to reach PlayerTurns within 16 steps");
}

/// Drive a `SearchSession` to completion with a deterministic evaluator closure.
/// Asserts no empty `EvalWave` is ever emitted.
fn drive_session(
    mut session: SearchSession,
    mut eval_fn: impl FnMut(&EvalWave) -> (Vec<f32>, usize, Vec<f32>),
) -> SearchResult {
    while let Some(wave) = session.next_eval_batch() {
        assert!(!wave.is_empty(), "next_eval_batch must never emit an empty EvalWave");
        let (logits, max_actions, values) = eval_fn(&wave);
        session
            .submit_eval_results(&logits, max_actions, &values)
            .expect("valid evaluation results must be accepted");
    }
    assert!(session.is_done());
    session.finish()
}

/// Constant dummy evaluator returning `0.0` logits on valid slots, `-inf` on padded slots,
/// and constant `value` for every leaf.
fn constant_eval(wave: &EvalWave, value: f32) -> (Vec<f32>, usize, Vec<f32>) {
    let max_a = wave.max_actions().max(1);
    let mut logits = vec![f32::NEG_INFINITY; wave.len() * max_a];
    for (i, &ac) in wave.action_counts.iter().enumerate() {
        for a in 0..ac {
            logits[i * max_a + a] = 0.0;
        }
    }
    (logits, max_a, vec![value; wave.len()])
}

#[test]
fn lazy_expansion_bounds_materialized_children_on_wide_root() {
    let (mut state, _) = create_player_turn_state(42, Hero::Arythea);
    // Give a rich hand + crystals + move points so the root has >= 30 legal actions
    // (basic + powered + sideways + moves + explores + rest).
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_TRANQUILITY),
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_THREATEN),
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_MANA_DRAW),
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_IMPROVISATION),
    ];
    state.players[0].crystals.red = 2;
    state.players[0].crystals.blue = 2;
    state.players[0].crystals.green = 2;
    state.players[0].crystals.white = 2;
    state.players[0].move_points = 6;
    let legal = enumerate_legal_actions(&state, 0);
    assert!(
        legal.actions.len() >= 30,
        "expected >= 30 legal actions, got {}",
        legal.actions.len()
    );

    let cfg = GumbelSearchConfig {
        num_simulations: 8,
        num_worlds: 2,
        max_considered_actions: 4,
        ..GumbelSearchConfig::default()
    };
    let root = SearchRootInput {
        state: &state,
        legal_actions: &legal,
        end_on_combat_exit: false,
    };
    let session = SearchSession::new(&[root], cfg, SearchRewardConfig::official_score(), 99);
    let res = drive_session(session, |w| constant_eval(w, 0.0));

    assert!(
        res.stats.lazy_expansions <= 8,
        "lazy expansion must materialize <= 8 children at 8 sims, got {}",
        res.stats.lazy_expansions
    );
    assert!(res.stats.lazy_expansions >= 4);
    let total_root_visits: u32 = res.root_visit_counts[0].iter().sum();
    assert_eq!(total_root_visits, 8);
}

#[test]
fn hidden_info_invariance_produces_bit_exact_identical_search_outputs() {
    let (state_a, legal_a) = create_player_turn_state(101, Hero::Goldyx);
    let mut state_b = state_a.clone();

    // Radically scramble every hidden zone while keeping observable state identical.
    state_b.rng = RngState::new(0xCAFE_BABE);
    state_b.players[0].deck.reverse();
    state_b.players[0].remaining_hero_skills.reverse();
    state_b.decks.spell_deck.reverse();
    state_b.decks.advanced_action_deck.reverse();
    state_b.decks.unit_deck.reverse();
    state_b.decks.elite_unit_deck.reverse();
    state_b.decks.artifact_deck.reverse();
    state_b.map.tile_deck.countryside.reverse();
    state_b.map.tile_deck.city_colors.reverse();
    if let Some(ref mut dummy) = state_b.dummy_player {
        dummy.deck.reverse();
    }
    state_b.enemy_tokens.green_draw.reverse();
    state_b.enemy_tokens.brown_draw.reverse();
    state_b.enemy_tokens.red_draw.reverse();
    state_b.enemy_tokens.violet_draw.reverse();
    state_b.enemy_tokens.gray_draw.reverse();
    state_b.enemy_tokens.white_draw.reverse();
    state_b.ruins_tokens.draw.reverse();

    let p0_id = state_a.players[0].id.clone();
    assert_eq!(
        to_client_state(&state_a, &p0_id),
        to_client_state(&state_b, &p0_id)
    );
    let legal_b = enumerate_legal_actions(&state_b, 0);
    assert_eq!(legal_a.actions, legal_b.actions);

    let cfg = GumbelSearchConfig {
        num_simulations: 24,
        num_worlds: 4,
        max_considered_actions: 8,
        ..GumbelSearchConfig::default()
    };

    let res_a = drive_session(
        SearchSession::new(
            &[SearchRootInput {
                state: &state_a,
                legal_actions: &legal_a,
                end_on_combat_exit: false,
            }],
            cfg,
            SearchRewardConfig::official_score(),
            777,
        ),
        |w| constant_eval(w, 1.5),
    );
    let res_b = drive_session(
        SearchSession::new(
            &[SearchRootInput {
                state: &state_b,
                legal_actions: &legal_b,
                end_on_combat_exit: false,
            }],
            cfg,
            SearchRewardConfig::official_score(),
            777,
        ),
        |w| constant_eval(w, 1.5),
    );

    assert_eq!(res_a.selected_actions, res_b.selected_actions);
    assert_eq!(res_a.root_visit_counts, res_b.root_visit_counts);
    assert_eq!(res_a.stats, res_b.stats);
    assert_eq!(res_a.root_values[0].to_bits(), res_b.root_values[0].to_bits());
    assert_eq!(
        res_a.root_q_selected[0].to_bits(),
        res_b.root_q_selected[0].to_bits()
    );
    let pi_a_bits: Vec<u32> = res_a.root_pi_improved[0].iter().map(|x| x.to_bits()).collect();
    let pi_b_bits: Vec<u32> = res_b.root_pi_improved[0].iter().map(|x| x.to_bits()).collect();
    assert_eq!(pi_a_bits, pi_b_bits);
}

#[test]
fn commutative_card_plays_hit_transposition_dag_and_preserve_legal_action_parity() {
    let (mut state, _) = create_player_turn_state(17, Hero::Tovak);
    // Two distinct basic movement cards -> Play(0) then Play(0) commutes with Play(1) then Play(0).
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_SWIFTNESS)];
    let legal = enumerate_legal_actions(&state, 0);

    let play_march = legal
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            )
        })
        .expect("expected PlayCardBasic(0, march)");
    let play_swift = legal
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 1, card_id } if card_id.as_str() == CARD_SWIFTNESS
            )
        })
        .expect("expected PlayCardBasic(1, swiftness)");

    // Verify both concrete paths independently enumerate the exact same LegalActionSet.
    let mut path_ab = state.clone();
    let mut undo_ab = UndoStack::new_checkpoint_tracker();
    apply_legal_action(&mut path_ab, &mut undo_ab, 0, &legal.actions[play_march], legal.epoch)
        .unwrap();
    let legal_after_a = enumerate_legal_actions(&path_ab, 0);
    let next_swift = legal_after_a
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_SWIFTNESS
            )
        })
        .expect("expected PlayCardBasic(0, swiftness) after march");
    apply_legal_action(
        &mut path_ab,
        &mut undo_ab,
        0,
        &legal_after_a.actions[next_swift],
        legal_after_a.epoch,
    )
    .unwrap();
    let merged_ab_actions = enumerate_legal_actions(&path_ab, 0).actions;

    let mut path_ba = state.clone();
    let mut undo_ba = UndoStack::new_checkpoint_tracker();
    apply_legal_action(&mut path_ba, &mut undo_ba, 0, &legal.actions[play_swift], legal.epoch)
        .unwrap();
    let legal_after_b = enumerate_legal_actions(&path_ba, 0);
    let next_march = legal_after_b
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            )
        })
        .expect("expected PlayCardBasic(0, march) after swiftness");
    apply_legal_action(
        &mut path_ba,
        &mut undo_ba,
        0,
        &legal_after_b.actions[next_march],
        legal_after_b.epoch,
    )
    .unwrap();
    let merged_ba_actions = enumerate_legal_actions(&path_ba, 0).actions;
    assert_eq!(merged_ab_actions, merged_ba_actions);

    // Drive MCTS with K=1 world and zero Gumbel noise, steering Wave 0 to pick play_march
    // and play_swift, and depth-1 children to play the remaining basic card (action index 0).
    let cfg = GumbelSearchConfig {
        num_simulations: 6,
        num_worlds: 1,
        max_considered_actions: 2,
        gumbel_scale: 0.0,
        ..GumbelSearchConfig::default()
    };
    let root = SearchRootInput {
        state: &state,
        legal_actions: &legal,
        end_on_combat_exit: false,
    };
    let mut wave_idx = 0usize;
    let res = drive_session(
        SearchSession::new(&[root], cfg, SearchRewardConfig::official_score(), 55),
        |wave| {
            let max_a = wave.max_actions().max(1);
            let mut logits = vec![f32::NEG_INFINITY; wave.len() * max_a];
            for (i, &ac) in wave.action_counts.iter().enumerate() {
                for a in 0..ac {
                    logits[i * max_a + a] = -10.0;
                }
                if wave_idx == 0 {
                    // Strongly favor the two commutative basic plays at root.
                    logits[i * max_a + play_march] = 10.0;
                    logits[i * max_a + play_swift] = 9.9;
                } else {
                    // At depth 1, action 0 is the remaining PlayCardBasic (hand_index 0).
                    logits[i * max_a] = 10.0;
                }
            }
            wave_idx += 1;
            (logits, max_a, vec![3.0; wave.len()])
        },
    );

    assert!(
        res.stats.transposition_hits >= 1,
        "expected transposition hit from Play(March)->Play(Swiftness) == Play(Swiftness)->Play(March), stats={:?}",
        res.stats
    );
    // 1 root eval + child evals; strictly fewer NN evals than (1 + lazy_expansions)
    assert!(
        res.stats.nn_evals < 1 + res.stats.lazy_expansions,
        "expected transposition cache to save NN evals: {:?}",
        res.stats
    );
}

#[test]
fn wave0_deduplication_and_forced_action_short_circuit() {
    let (state, legal_wide) = create_player_turn_state(23, Hero::Norowas);
    assert!(legal_wide.actions.len() >= 2);

    let forced_one = LegalActionSet {
        epoch: legal_wide.epoch,
        player_idx: 0,
        actions: vec![legal_wide.actions[0].clone()],
    };
    let forced_empty = LegalActionSet {
        epoch: legal_wide.epoch,
        player_idx: 0,
        actions: Vec::new(),
    };

    // Pure forced-action session completes in 0 waves and 0 NN evals.
    let forced_session = SearchSession::new(
        &[
            SearchRootInput {
                state: &state,
                legal_actions: &forced_one,
                end_on_combat_exit: false,
            },
            SearchRootInput {
                state: &state,
                legal_actions: &forced_empty,
                end_on_combat_exit: false,
            },
        ],
        GumbelSearchConfig::default(),
        SearchRewardConfig::official_score(),
        1,
    );
    let forced_res = drive_session(forced_session, |_| panic!("forced roots must never emit waves"));
    assert_eq!(forced_res.selected_actions, vec![0, -1]);
    assert_eq!(forced_res.root_pi_improved, vec![vec![1.0], vec![]]);
    assert_eq!(forced_res.root_values, vec![0.0, 0.0]);
    assert_eq!(forced_res.root_visit_counts, vec![vec![0], vec![]]);
    assert_eq!(forced_res.stats.waves, 0);
    assert_eq!(forced_res.stats.nn_evals, 0);

    // Mixed roots [forced, non-trivial, forced, non-trivial] with K=4 worlds -> Wave 0 has 2 leaves (NOT 8).
    let cfg = GumbelSearchConfig {
        num_simulations: 8,
        num_worlds: 4,
        max_considered_actions: 4,
        ..GumbelSearchConfig::default()
    };
    let mut wave0_len = None;
    let mixed_res = drive_session(
        SearchSession::new(
            &[
                SearchRootInput {
                    state: &state,
                    legal_actions: &forced_one,
                    end_on_combat_exit: false,
                },
                SearchRootInput {
                    state: &state,
                    legal_actions: &legal_wide,
                    end_on_combat_exit: false,
                },
                SearchRootInput {
                    state: &state,
                    legal_actions: &forced_one,
                    end_on_combat_exit: false,
                },
                SearchRootInput {
                    state: &state,
                    legal_actions: &legal_wide,
                    end_on_combat_exit: false,
                },
            ],
            cfg,
            SearchRewardConfig::official_score(),
            5,
        ),
        |wave| {
            if wave0_len.is_none() {
                wave0_len = Some(wave.len());
            }
            constant_eval(wave, 2.0)
        },
    );
    assert_eq!(wave0_len, Some(2), "Wave 0 must deduplicate K=4 worlds to 1 leaf per non-trivial root");
    assert_eq!(mixed_res.selected_actions[0], 0);
    assert_eq!(mixed_res.selected_actions[2], 0);
    assert_eq!(mixed_res.root_visit_counts[1].iter().sum::<u32>(), 8);
    assert_eq!(mixed_res.root_visit_counts[3].iter().sum::<u32>(), 8);
}

#[test]
fn bellman_backup_exact_for_intra_turn_and_turn_boundary_steps() {
    let (mut state, _) = create_player_turn_state(31, Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    let legal = enumerate_legal_actions(&state, 0);

    let play_march = legal
        .actions
        .iter()
        .position(|a| {
            matches!(
                a,
                LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MARCH
            )
        })
        .expect("expected PlayCardBasic(0, march)");

    // Compute exact child state & subsequent EndTurn state to verify 2-step Bellman backup.
    let mut after_march = state.clone();
    let mut undo = UndoStack::new_checkpoint_tracker();
    apply_legal_action(&mut after_march, &mut undo, 0, &legal.actions[play_march], legal.epoch)
        .unwrap();
    let legal_after_march = enumerate_legal_actions(&after_march, 0);
    let end_turn_idx = legal_after_march
        .actions
        .iter()
        .position(|a| matches!(a, LegalAction::EndTurn))
        .expect("expected EndTurn after playing March");

    let score0 = calculate_solo_live_score(&state).total_score as f32;
    let score1 = calculate_solo_live_score(&after_march).total_score as f32;
    let mut after_end_turn = after_march.clone();
    apply_legal_action(
        &mut after_end_turn,
        &mut undo,
        0,
        &legal_after_march.actions[end_turn_idx],
        legal_after_march.epoch,
    )
    .unwrap();
    let score2 = calculate_solo_live_score(&after_end_turn).total_score as f32;
    let is_tb2 = after_end_turn.turn_number != after_march.turn_number
        || after_end_turn.round != after_march.round
        || after_end_turn.game_ended;
    assert!(is_tb2, "EndTurn must cross a turn boundary");

    let r1 = score1 - score0;
    let r2 = score2 - score1;
    let gamma_intra = 0.95_f32;
    let gamma_turn = 0.80_f32;
    let v_leaf = 10.0_f32;
    let v_child1 = 4.0_f32;

    // 2 sims on 1 considered action (play_march):
    //   Sim 1: expands play_march -> backs up g1 = r1 + gamma_intra * v_child1
    //   Sim 2: descends play_march -> expands EndTurn -> backs up g2 = r1 + gamma_intra * (r2 + gamma_turn * v_leaf)
    // Expected mean Q(play_march) = (g1 + g2) / 2.
    let cfg = GumbelSearchConfig {
        num_simulations: 2,
        num_worlds: 1,
        max_considered_actions: 1,
        gumbel_scale: 0.0,
        gamma_turn,
        gamma_intra,
        ..GumbelSearchConfig::default()
    };

    let mut wave_num = 0usize;
    let res = drive_session(
        SearchSession::new(
            &[SearchRootInput {
                state: &state,
                legal_actions: &legal,
                end_on_combat_exit: false,
            }],
            cfg,
            SearchRewardConfig::official_score(),
            123,
        ),
        |wave| {
            let max_a = wave.max_actions().max(1);
            let mut logits = vec![f32::NEG_INFINITY; wave.len() * max_a];
            for (i, &ac) in wave.action_counts.iter().enumerate() {
                for a in 0..ac {
                    logits[i * max_a + a] = -10.0;
                }
                match wave_num {
                    0 => logits[i * max_a + play_march] = 10.0,
                    1 => logits[i * max_a + end_turn_idx] = 10.0,
                    _ => logits[i * max_a] = 0.0,
                }
            }
            let val = match wave_num {
                0 => 1.0,
                1 => v_child1,
                _ => v_leaf,
            };
            wave_num += 1;
            (logits, max_a, vec![val; wave.len()])
        },
    );

    let g1 = r1 + gamma_intra * v_child1;
    let g2 = r1 + gamma_intra * (r2 + gamma_turn * v_leaf);
    let expected_q = 0.5 * (g1 + g2);

    assert_eq!(res.selected_actions[0], play_march as i32);
    assert_eq!(res.root_visit_counts[0][play_march], 2);
    assert!(
        (res.root_q_selected[0] - expected_q).abs() < 1e-4,
        "Bellman Q mismatch: got {}, expected {expected_q} (r1={r1}, r2={r2}, g1={g1}, g2={g2})",
        res.root_q_selected[0]
    );
}

#[test]
fn combat_drill_terminates_cleanly_on_combat_exit_and_loops_over_all_terminal_waves() {
    let (mut state, _) = create_player_turn_state(7, Hero::Arythea);
    state.players[0].hand = vec![CardId::from(CARD_RAGE), CardId::from(CARD_MARCH)];
    let enemy_token = EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1"));
    execute_enter_combat(
        &mut state,
        0,
        &[enemy_token],
        false,
        None,
        EnterCombatOptions::default(),
    )
    .expect("enter combat must succeed");

    // Advance combat to Attack phase so a single EndCombatPhase or lethal attack exits combat.
    let mut undo = UndoStack::new_checkpoint_tracker();
    while let Some(ref c) = state.combat {
        if matches!(c.phase, mk_types::enums::CombatPhase::Attack) {
            break;
        }
        let legal = enumerate_legal_actions(&state, 0);
        let next = legal
            .actions
            .iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::EndCombatPhase | LegalAction::AssignDamageToHero { .. }
                )
            })
            .cloned()
            .unwrap_or_else(|| legal.actions[0].clone());
        apply_legal_action(&mut state, &mut undo, 0, &next, legal.epoch).unwrap();
    }
    assert!(state.combat.is_some(), "expected still in Attack phase");
    let legal = enumerate_legal_actions(&state, 0);
    let end_combat_idx = legal
        .actions
        .iter()
        .position(|a| matches!(a, LegalAction::EndCombatPhase))
        .expect("expected EndCombatPhase in Attack phase");

    // Reward config gives terminal_end_bonus = +5.0; terminal nodes MUST bootstrap 0.0 (no double-count).
    let reward_cfg = SearchRewardConfig {
        fame_delta_scale: 1.0,
        terminal_end_bonus: 5.0,
        ..SearchRewardConfig::zero()
    };
    // Force every simulation onto EndCombatPhase (1 step to combat exit) -> waves 2..N are all-terminal!
    let cfg = GumbelSearchConfig {
        num_simulations: 6,
        num_worlds: 2,
        max_considered_actions: 1,
        gumbel_scale: 0.0,
        ..GumbelSearchConfig::default()
    };

    let mut wave_count = 0usize;
    let res = drive_session(
        SearchSession::new(
            &[SearchRootInput {
                state: &state,
                legal_actions: &legal,
                end_on_combat_exit: true,
            }],
            cfg,
            reward_cfg,
            42,
        ),
        |wave| {
            wave_count += 1;
            let max_a = wave.max_actions().max(1);
            let mut logits = vec![f32::NEG_INFINITY; wave.len() * max_a];
            for (i, &ac) in wave.action_counts.iter().enumerate() {
                for a in 0..ac {
                    logits[i * max_a + a] = -10.0;
                }
                logits[i * max_a + end_combat_idx] = 10.0;
            }
            // Deliberately huge non-zero V_theta to prove terminal nodes bootstrap 0.0, NOT 999.0!
            (logits, max_a, vec![999.0; wave.len()])
        },
    );

    assert_eq!(wave_count, 1, "all tree steps hit CombatDrill exit -> only Wave 0 should run");
    assert_eq!(res.stats.waves, 1);
    assert!(
        res.stats.terminal_hits >= 6,
        "expected every sim to hit CombatDrill terminal, got {:?}",
        res.stats
    );
    assert_eq!(res.selected_actions[0], end_combat_idx as i32);
    // Exact terminal edge reward = +5.0 (fame delta 0 + terminal_end_bonus 5.0 + gamma * 0.0)
    assert!(
        (res.root_q_selected[0] - 5.0).abs() < 1e-4,
        "terminal node must bootstrap 0.0 (got Q={})",
        res.root_q_selected[0]
    );
    // Verify wound-aware CombatDrill rewards (`cards_remaining_bonus` ignores CARD_WOUND).
    state.players[0].hand.push(CardId::from(CARD_WOUND));
    let legal_with_wound = enumerate_legal_actions(&state, 0);
    let end_combat_wound_idx = legal_with_wound
        .actions
        .iter()
        .position(|a| matches!(a, LegalAction::EndCombatPhase))
        .expect("expected EndCombatPhase");
    let reward_with_cards = SearchRewardConfig {
        cards_remaining_bonus: 1.5,
        terminal_end_bonus: 5.0,
        ..SearchRewardConfig::zero()
    };
    let res_cards = drive_session(
        SearchSession::new(
            &[SearchRootInput {
                state: &state,
                legal_actions: &legal_with_wound,
                end_on_combat_exit: true,
            }],
            cfg,
            reward_with_cards,
            42,
        ),
        |wave| {
            let max_a = wave.max_actions().max(1);
            let mut logits = vec![f32::NEG_INFINITY; wave.len() * max_a];
            for (i, &ac) in wave.action_counts.iter().enumerate() {
                for a in 0..ac {
                    logits[i * max_a + a] = -10.0;
                }
                logits[i * max_a + end_combat_wound_idx] = 10.0;
            }
            (logits, max_a, vec![0.0; wave.len()])
        },
    );
    // 2 non-wound cards (Rage, March) * 1.5 + 5.0 terminal_end_bonus = 8.0 (Wound excluded).
    assert!(
        (res_cards.root_q_selected[0] - 8.0).abs() < 1e-4,
        "cards_remaining_bonus must exclude CARD_WOUND (got Q={})",
        res_cards.root_q_selected[0]
    );
}

#[test]
fn empty_roots_and_invalid_config_errors() {
    let mut empty = SearchSession::new(
        &[],
        GumbelSearchConfig::default(),
        SearchRewardConfig::official_score(),
        0,
    );
    assert!(empty.next_eval_batch().is_none());
    let res = empty.finish();
    assert!(res.selected_actions.is_empty());
    assert_eq!(res.stats.waves, 0);

    let bad_worlds = GumbelSearchConfig {
        num_worlds: 0,
        ..GumbelSearchConfig::default()
    };
    assert!(matches!(
        SearchSession::try_new(&[], bad_worlds, SearchRewardConfig::official_score(), 0),
        Err(SearchError::InvalidConfig {
            field: "num_worlds",
            ..
        })
    ));

    let bad_gamma = GumbelSearchConfig {
        gamma_turn: 1.5,
        ..GumbelSearchConfig::default()
    };
    assert!(matches!(
        SearchSession::try_new(&[], bad_gamma, SearchRewardConfig::official_score(), 0),
        Err(SearchError::InvalidConfig {
            field: "gamma_turn",
            ..
        })
    ));

    let bad_reward = SearchRewardConfig {
        game_score_delta_scale: f32::NAN,
        ..SearchRewardConfig::official_score()
    };
    assert!(matches!(
        SearchSession::try_new(&[], GumbelSearchConfig::default(), bad_reward, 0),
        Err(SearchError::InvalidRewardConfig {
            field: "game_score_delta_scale",
            ..
        })
    ));

    let (state, legal) = create_player_turn_state(13, Hero::Arythea);
    let mut nonzero_player_legal = legal.clone();
    nonzero_player_legal.player_idx = 1;
    assert!(matches!(
        SearchSession::try_new(
            &[SearchRootInput {
                state: &state,
                legal_actions: &nonzero_player_legal,
                end_on_combat_exit: false,
            }],
            GumbelSearchConfig::default(),
            SearchRewardConfig::official_score(),
            0,
        ),
        Err(SearchError::UnsupportedRoot { root_idx: 0, .. })
    ));

    let mut undo_legal = legal.clone();
    undo_legal.actions.push(LegalAction::Undo);
    assert!(matches!(
        SearchSession::try_new(
            &[SearchRootInput {
                state: &state,
                legal_actions: &undo_legal,
                end_on_combat_exit: false,
            }],
            GumbelSearchConfig::default(),
            SearchRewardConfig::official_score(),
            0,
        ),
        Err(SearchError::UnsupportedRoot { root_idx: 0, .. })
    ));

    let mut two_player_state = state.clone();
    let second_player = two_player_state.players[0].clone();
    two_player_state.players.push(second_player);
    assert!(matches!(
        SearchSession::try_new(
            &[SearchRootInput {
                state: &two_player_state,
                legal_actions: &legal,
                end_on_combat_exit: false,
            }],
            GumbelSearchConfig::default(),
            SearchRewardConfig::official_score(),
            0,
        ),
        Err(SearchError::UnsupportedRoot { root_idx: 0, .. })
    ));
}

#[test]
#[should_panic(expected = "cannot call finish() before next_eval_batch() returns None")]
fn finish_before_draining_waves_panics() {
    let (state, legal) = create_player_turn_state(14, Hero::Arythea);
    let session = SearchSession::new(
        &[SearchRootInput {
            state: &state,
            legal_actions: &legal,
            end_on_combat_exit: false,
        }],
        GumbelSearchConfig::default(),
        SearchRewardConfig::official_score(),
        0,
    );
    let _ = session.finish();
}

#[test]
fn submit_eval_results_rejects_shape_multiplication_overflow_without_consuming_wave() {
    let (state1, legal1) = create_player_turn_state(15, Hero::Arythea);
    let (state2, legal2) = create_player_turn_state(16, Hero::Tovak);
    let cfg = GumbelSearchConfig {
        num_simulations: 4,
        num_worlds: 1,
        max_considered_actions: 2,
        ..GumbelSearchConfig::default()
    };
    let mut session = SearchSession::new(
        &[
            SearchRootInput {
                state: &state1,
                legal_actions: &legal1,
                end_on_combat_exit: false,
            },
            SearchRootInput {
                state: &state2,
                legal_actions: &legal2,
                end_on_combat_exit: false,
            },
        ],
        cfg,
        SearchRewardConfig::official_score(),
        1,
    );

    let wave = session.next_eval_batch().expect("expected 2-leaf Wave 0");
    assert_eq!(wave.len(), 2);
    let overflow_max_actions = (usize::MAX / 2) + 1;
    assert_eq!(
        session.submit_eval_results(&[], overflow_max_actions, &[0.0, 0.0]),
        Err(SearchError::LogitsLengthOverflow {
            num_leaves: 2,
            max_actions: overflow_max_actions,
        })
    );

    // Pending wave must remain intact so caller can retry cleanly.
    let (logits, max_a, values) = constant_eval(&wave, 0.0);
    session
        .submit_eval_results(&logits, max_a, &values)
        .expect("retry after overflow error must succeed");
    let res = drive_session(session, |w| constant_eval(w, 0.0));
    assert_eq!(res.root_visit_counts[0].iter().sum::<u32>(), 4);
    assert_eq!(res.root_visit_counts[1].iter().sum::<u32>(), 4);
}

#[test]
fn rayon_thread_count_determinism_1_vs_8_threads() {
    let roots_data: Vec<_> = [11u32, 22, 33]
        .into_iter()
        .map(|seed| create_player_turn_state(seed, Hero::Arythea))
        .collect();
    let cfg = GumbelSearchConfig {
        num_simulations: 24,
        num_worlds: 4,
        max_considered_actions: 8,
        ..GumbelSearchConfig::default()
    };

    let run_with_threads = |threads: usize| -> SearchResult {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let inputs: Vec<SearchRootInput<'_>> = roots_data
                .iter()
                .map(|(state, legal)| SearchRootInput {
                    state,
                    legal_actions: legal,
                    end_on_combat_exit: false,
                })
                .collect();
            let session =
                SearchSession::new(&inputs, cfg, SearchRewardConfig::official_score(), 2026);
            drive_session(session, |wave| {
                // Non-trivial deterministic evaluator based on encoded fames & action counts.
                let max_a = wave.max_actions().max(1);
                let mut logits = vec![f32::NEG_INFINITY; wave.len() * max_a];
                let mut values = Vec::with_capacity(wave.len());
                for (i, &ac) in wave.action_counts.iter().enumerate() {
                    for a in 0..ac {
                        logits[i * max_a + a] = ((a as f32) * 0.13 - (ac as f32) * 0.05).sin();
                    }
                    values.push(wave.fames[i] as f32 * 0.5 + (ac as f32) * 0.01);
                }
                (logits, max_a, values)
            })
        })
    };

    let r1 = run_with_threads(1);
    let r8 = run_with_threads(8);

    assert_eq!(r1.selected_actions, r8.selected_actions);
    assert_eq!(r1.root_visit_counts, r8.root_visit_counts);
    assert_eq!(r1.stats, r8.stats);
    for i in 0..roots_data.len() {
        assert_eq!(r1.root_values[i].to_bits(), r8.root_values[i].to_bits());
        assert_eq!(
            r1.root_q_selected[i].to_bits(),
            r8.root_q_selected[i].to_bits()
        );
        let b1: Vec<u32> = r1.root_pi_improved[i].iter().map(|x| x.to_bits()).collect();
        let b8: Vec<u32> = r8.root_pi_improved[i].iter().map(|x| x.to_bits()).collect();
        assert_eq!(b1, b8);
    }
}

#[test]
fn submit_eval_results_validates_transactionally_and_accepts_neginf_padding() {
    let (state, legal) = create_player_turn_state(9, Hero::Krang);
    let cfg = GumbelSearchConfig {
        num_simulations: 4,
        num_worlds: 2,
        max_considered_actions: 2,
        ..GumbelSearchConfig::default()
    };
    let mut session = SearchSession::new(
        &[SearchRootInput {
            state: &state,
            legal_actions: &legal,
            end_on_combat_exit: false,
        }],
        cfg,
        SearchRewardConfig::official_score(),
        7,
    );

    // No pending wave yet -> NoPendingWave.
    assert_eq!(
        session.submit_eval_results(&[], 1, &[]),
        Err(SearchError::NoPendingWave)
    );

    let wave = session.next_eval_batch().expect("expected Wave 0");
    let ac = wave.action_counts[0];
    let padded_max = ac + 4;

    // Wrong values length -> error, pending wave stays intact.
    assert_eq!(
        session.submit_eval_results(&vec![0.0; padded_max], padded_max, &[]),
        Err(SearchError::ValuesLengthMismatch {
            expected: 1,
            actual: 0
        })
    );
    // max_actions too small -> error.
    assert_eq!(
        session.submit_eval_results(&vec![0.0; ac - 1], ac - 1, &[0.0]),
        Err(SearchError::MaxActionsTooSmall {
            required: ac,
            provided: ac - 1
        })
    );
    // Wrong logits length -> error.
    assert_eq!(
        session.submit_eval_results(&vec![0.0; ac], padded_max, &[0.0]),
        Err(SearchError::LogitsLengthMismatch {
            expected: padded_max,
            actual: ac
        })
    );
    // Non-finite value -> error (match NaN via is_nan since NaN != NaN).
    assert!(matches!(
        session.submit_eval_results(&vec![0.0; padded_max], padded_max, &[f32::NAN]),
        Err(SearchError::NonFiniteValue {
            leaf_index: 0,
            value
        }) if value.is_nan()
    ));
    // Non-finite valid logit -> error.
    let mut bad_logits = vec![0.0; padded_max];
    bad_logits[ac - 1] = f32::NEG_INFINITY;
    assert_eq!(
        session.submit_eval_results(&bad_logits, padded_max, &[0.0]),
        Err(SearchError::NonFiniteLogit {
            leaf_index: 0,
            action_index: ac - 1,
            value: f32::NEG_INFINITY
        })
    );

    // Valid finite logits with -inf on padded slots MUST succeed after prior rejections.
    let mut ok_logits = vec![f32::NEG_INFINITY; padded_max];
    for slot in ok_logits.iter_mut().take(ac) {
        *slot = 0.0;
    }
    session
        .submit_eval_results(&ok_logits, padded_max, &[1.0])
        .expect("padded -inf slots must be accepted");

    let res = drive_session(session, |w| constant_eval(w, 1.0));
    assert_eq!(res.root_visit_counts[0].iter().sum::<u32>(), 4);
}

#[test]
fn multi_step_solo_rollout_completes_cleanly_without_panics() {
    let (mut state, mut legal) = create_player_turn_state(55, Hero::Braevalar);
    let mut undo = UndoStack::new_checkpoint_tracker();
    let cfg = GumbelSearchConfig {
        num_simulations: 12,
        num_worlds: 2,
        max_considered_actions: 6,
        ..GumbelSearchConfig::default()
    };

    for step in 0..10u64 {
        if state.game_ended || legal.actions.is_empty() {
            break;
        }
        let session = SearchSession::new(
            &[SearchRootInput {
                state: &state,
                legal_actions: &legal,
                end_on_combat_exit: false,
            }],
            cfg,
            SearchRewardConfig::official_score(),
            1000 + step,
        );
        let res = drive_session(session, |w| constant_eval(w, 0.0));
        let chosen = res.selected_actions[0] as usize;
        assert!(chosen < legal.actions.len());
        let sum_pi: f32 = res.root_pi_improved[0].iter().sum();
        assert!((sum_pi - 1.0).abs() < 1e-4);
        assert!(res.root_values[0].is_finite());

        let epoch = legal.epoch;
        apply_legal_action(&mut state, &mut undo, 0, &legal.actions[chosen], epoch)
            .expect("selected search action must execute cleanly");
        legal = enumerate_legal_actions(&state, 0);
    }
}

proptest! {
    #[test]
    fn proptest_qtransform_always_produces_valid_finite_simplex(
        logits in prop::collection::vec(-50.0_f32..50.0_f32, 1..20),
        v_pi in -500.0_f32..500.0_f32,
        c_visit in 0.0_f32..200.0_f32,
        c_scale in 0.0_f32..5.0_f32,
        q_min_span in 0.0_f32..50.0_f32,
        visit_seed in any::<u64>(),
    ) {
        let n = logits.len();
        let mut rng = RngState::new(visit_seed as u32);
        let mut visits = Vec::with_capacity(n);
        let mut sums = Vec::with_capacity(n);
        for _ in 0..n {
            let cnt = rng.next_int(0, 16);
            visits.push(cnt);
            let mean_q = (rng.next_f64() * 800.0) - 400.0;
            sums.push(mean_q * f64::from(cnt));
        }

        let out = qtransform_completed_by_mix_value(
            &logits,
            &visits,
            &sums,
            v_pi,
            c_visit,
            c_scale,
            q_min_span,
        );
        prop_assert!(out.v_mix.is_finite());
        prop_assert_eq!(out.sigma.len(), n);
        prop_assert_eq!(out.pi_improved.len(), n);
        let sum_pi: f32 = out.pi_improved.iter().sum();
        prop_assert!((sum_pi - 1.0).abs() < 1e-4, "sum_pi={sum_pi}");
        for (&s, &p) in out.sigma.iter().zip(&out.pi_improved) {
            prop_assert!(s.is_finite());
            prop_assert!(p.is_finite() && (0.0..=1.0).contains(&p));
        }
    }
}
