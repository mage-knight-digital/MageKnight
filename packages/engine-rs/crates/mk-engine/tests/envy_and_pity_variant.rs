//! Integration tests for Issue #504: Slowing Down the Leader - Envy and Pity.

use mk_data::cards::CARD_WOUND;
use mk_data::scenarios::{
    full_conquest_2p, full_conquest_3p, full_cooperation_2p, solo_conquest,
    SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_CONQUEST_3P, SCENARIO_FULL_COOPERATION_2P,
    SCENARIO_SOLO_CONQUEST,
};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::units::UNIT_MAGIC_FAMILIARS;
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::{to_client_state, PENDING_KIND_PITY_WOUND};
use mk_engine::legal_actions::{
    enumerate_legal_actions, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{EnvyAndPityVariant, Hero, ManaColor, RoundPhase, TimeOfDay, UnitState};
use mk_types::events::GameEvent;
use mk_types::ids::{CardId, PlayerId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::ActivePending;
use mk_types::state::{
    GameState, ManaToken, ManaTokenSource, PlayerFlags, PlayerState, PlayerUnit,
};

const PLAYER_0: &str = "player_0";
const PLAYER_1: &str = "player_1";
const MAGIC_FAMILIARS_INSTANCE_ID: &str = "mf_1";

fn count_player_wounds(player: &PlayerState) -> usize {
    player
        .hand
        .iter()
        .chain(player.discard.iter())
        .chain(player.play_area.iter())
        .chain(player.deck.iter())
        .chain(player.time_bending_set_aside_cards.iter())
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

fn make_2p_state(variant: EnvyAndPityVariant, time_of_day: TimeOfDay) -> GameState {
    let mut cfg = full_conquest_2p();
    cfg.envy_and_pity = variant;
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.round = if time_of_day == TimeOfDay::Day { 1 } else { 2 };
    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        p.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    }
    state
}

fn make_3p_state(variant: EnvyAndPityVariant, time_of_day: TimeOfDay) -> GameState {
    let mut cfg = full_conquest_3p();
    cfg.envy_and_pity = variant;
    let mut state = create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_3P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = time_of_day;
    state.round = if time_of_day == TimeOfDay::Day { 1 } else { 2 };
    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        p.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    }
    state
}

/// Seed non-wound cards in a player's deck so draw counts are easy to assert.
fn seed_cards(state: &mut GameState, player_idx: usize, count: usize, wounds: usize) {
    let p = &mut state.players[player_idx];
    p.hand.clear();
    p.deck.clear();
    p.discard.clear();
    p.play_area.clear();
    for _ in 0..count {
        p.deck.push(CardId::from(mk_data::cards::CARD_MARCH));
    }
    for _ in 0..wounds {
        p.deck.push(CardId::from(CARD_WOUND));
    }
}

/// Trigger round end by having the final player forfeit with end-of-round already announced.
fn trigger_round_end_by_player(
    state: &mut GameState,
    undo: &mut UndoStack,
    ending_player_idx: usize,
) -> Vec<GameEvent> {
    let announcer_idx = (ending_player_idx + 1) % state.players.len();
    state.end_of_round_announced_by = Some(state.players[announcer_idx].id.clone());
    state.current_player_index = ending_player_idx as u32;
    let epoch = state.action_epoch;
    let result = apply_legal_action(
        state,
        undo,
        ending_player_idx,
        &LegalAction::ForfeitTurn,
        epoch,
    )
    .expect("ForfeitTurn should end the round");
    result.events
}

#[test]
fn normal_day_applies_envy_only_and_emits_wound_taken_for_non_ending_leader() {
    let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Day);
    state.wound_pile_count = Some(10);
    state.players[0].fame = 12;
    state.players[1].fame = 3;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 2);

    let mut undo = UndoStack::new();
    let events = trigger_round_end_by_player(&mut state, &mut undo, 1);

    // Envy wound entered leader's shuffle pool (hand + deck), pile decremented.
    assert_eq!(count_player_wounds(&state.players[0]), 1);
    assert_eq!(state.wound_pile_count, Some(9));
    assert_eq!(
        state.players[0].hand.len() + state.players[0].deck.len(),
        7
    );
    // Normal Day does NOT trigger Pity for player_1 even with 2 wounds.
    assert_eq!(count_player_wounds(&state.players[1]), 2);
    assert!(state.players[1].pending.active.is_none());
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(!state.players[1].hand.is_empty());

    // Event synthesis emits WoundTaken for non-ending leader player_0 exactly once.
    let p0_wounds = events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id } if player_id.as_str() == PLAYER_0))
        .count();
    assert_eq!(p0_wounds, 1);
    let p1_wounds = events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id } if player_id.as_str() == PLAYER_1))
        .count();
    assert_eq!(p1_wounds, 0);
}

#[test]
fn normal_day_envy_does_not_double_emit_when_leader_ends_round() {
    let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Day);
    state.players[0].fame = 15;
    state.players[1].fame = 4;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 0);

    let mut undo = UndoStack::new();
    let events = trigger_round_end_by_player(&mut state, &mut undo, 0);

    assert_eq!(count_player_wounds(&state.players[0]), 1);
    let p0_wounds = events
        .iter()
        .filter(|e| matches!(e, GameEvent::WoundTaken { player_id } if player_id.as_str() == PLAYER_0))
        .count();
    assert_eq!(p0_wounds, 1);
}

#[test]
fn normal_night_applies_pity_only_and_gates_tactics_selection_pre_draw() {
    let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Night);
    state.wound_pile_count = Some(10);
    state.players[0].fame = 12;
    state.players[1].fame = 3;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 1);

    let mut undo = UndoStack::new();
    let _events = trigger_round_end_by_player(&mut state, &mut undo, 0);

    // No Envy wound at Night under Normal.
    assert_eq!(count_player_wounds(&state.players[0]), 0);
    assert_eq!(state.wound_pile_count, Some(10));

    // Pity pauses player_1 before draw during TacticsSelection.
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert!(state.players[1].hand.is_empty());
    assert_eq!(state.players[1].deck.len(), 7);
    assert_eq!(
        interactive_player_id(&state).map(PlayerId::as_str),
        Some(PLAYER_1)
    );
    let p1_client = to_client_state(&state, &PlayerId::from(PLAYER_1));
    assert_eq!(p1_client.current_player_id.as_str(), PLAYER_1);
    assert_eq!(p1_client.envy_and_pity, EnvyAndPityVariant::Normal);
    assert_eq!(
        p1_client.players[1]
            .pending
            .as_ref()
            .map(|p| p.kind.as_str()),
        Some(PENDING_KIND_PITY_WOUND)
    );

    // Legal actions go ONLY to player_1.
    assert!(enumerate_legal_actions(&state, 0).actions.is_empty());
    let p1_actions = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
    assert_eq!(
        p1_actions,
        vec![
            LegalAction::ResolvePityWound { remove_wound: true },
            LegalAction::ResolvePityWound { remove_wound: false },
        ]
    );

    // Resolving remove_wound: true removes 1 wound, increments pile, draws hand, sets Checkpoint.
    let epoch = state.action_epoch;
    let resolve_result = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    )
    .expect("ResolvePityWound should succeed");

    assert!(
        resolve_result
            .events
            .iter()
            .all(|e| !matches!(e, GameEvent::WoundTaken { .. })),
        "removing a wound via Pity must not emit WoundTaken: {:?}",
        resolve_result.events
    );
    assert!(state.players[1].pending.active.is_none());
    assert_eq!(count_player_wounds(&state.players[1]), 0);
    assert_eq!(state.wound_pile_count, Some(11));
    assert_eq!(state.players[1].hand.len(), state.players[1].hand_limit as usize);
    assert_eq!(
        state.players[1].hand.len() + state.players[1].deck.len(),
        6
    );
    assert!(!undo.can_undo(), "ResolvePityWound must set Checkpoint");
    let post_actions = enumerate_legal_actions_with_undo(&state, 1, &undo).actions;
    assert!(!post_actions.contains(&LegalAction::Undo));
    // Tactics selection is now open for the first selector.
    let selector_idx = state
        .players
        .iter()
        .position(|p| Some(&p.id) == state.current_tactic_selector.as_ref())
        .unwrap();
    assert!(enumerate_legal_actions(&state, selector_idx)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::SelectTactic { .. })));
}

#[test]
fn intense_applies_both_envy_and_pity_on_day_and_night() {
    for time in [TimeOfDay::Day, TimeOfDay::Night] {
        let mut state = make_2p_state(EnvyAndPityVariant::Intense, time);
        state.players[0].fame = 10;
        state.players[1].fame = 2;
        seed_cards(&mut state, 0, 6, 0);
        seed_cards(&mut state, 1, 6, 1);

        let mut undo = UndoStack::new();
        trigger_round_end_by_player(&mut state, &mut undo, 0);

        assert_eq!(count_player_wounds(&state.players[0]), 1, "time={time:?}");
        assert!(
            matches!(
                state.players[1].pending.active,
                Some(ActivePending::PityWoundChoice)
            ),
            "time={time:?}"
        );
    }
}

#[test]
fn envy_adds_zero_wounds_on_tie_for_most_fame() {
    let mut state = make_2p_state(EnvyAndPityVariant::Intense, TimeOfDay::Day);
    state.wound_pile_count = Some(8);
    state.players[0].fame = 10;
    state.players[1].fame = 10;
    seed_cards(&mut state, 0, 6, 1);
    seed_cards(&mut state, 1, 6, 1);

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    // Tied leaders take 0 Envy wounds, AND both are tied for least Fame so both get Pity!
    assert_eq!(count_player_wounds(&state.players[0]), 1);
    assert_eq!(count_player_wounds(&state.players[1]), 1);
    assert_eq!(state.wound_pile_count, Some(8));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));

    // Sequential routing: player_0 first, then player_1.
    assert!(!enumerate_legal_actions(&state, 0).actions.is_empty());
    assert!(enumerate_legal_actions(&state, 1).actions.is_empty());

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolvePityWound { remove_wound: false },
        epoch,
    )
    .unwrap();
    assert_eq!(count_player_wounds(&state.players[0]), 1);
    assert!(enumerate_legal_actions(&state, 0).actions.is_empty());
    assert!(!enumerate_legal_actions(&state, 1).actions.is_empty());
}

#[test]
fn eliminated_players_excluded_from_envy_and_pity_fame_bounds() {
    // 3P game where player_2 is eliminated with both extreme values tested.
    let mut state = make_3p_state(EnvyAndPityVariant::Intense, TimeOfDay::Day);
    state.players[0].fame = 10;
    state.players[1].fame = 4;
    state.players[2].fame = 99;
    state.players[2].flags.insert(PlayerFlags::ELIMINATED);
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 1);
    seed_cards(&mut state, 2, 6, 2);

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    // player_0 is sole active leader -> takes Envy wound; player_2 untouched.
    assert_eq!(count_player_wounds(&state.players[0]), 1);
    assert_eq!(count_player_wounds(&state.players[2]), 2);
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));

    // Now test eliminated player with lowest fame.
    let mut state2 = make_3p_state(EnvyAndPityVariant::Intense, TimeOfDay::Night);
    state2.players[0].fame = 10;
    state2.players[1].fame = 4;
    state2.players[2].fame = 0;
    state2.players[2].flags.insert(PlayerFlags::ELIMINATED);
    seed_cards(&mut state2, 0, 6, 0);
    seed_cards(&mut state2, 1, 6, 1);
    seed_cards(&mut state2, 2, 6, 2);

    let mut undo2 = UndoStack::new();
    trigger_round_end_by_player(&mut state2, &mut undo2, 0);

    assert!(state2.players[2].pending.active.is_none());
    assert!(matches!(
        state2.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));

    // If only 1 active player remains, neither Envy nor Pity runs.
    let mut state3 = make_2p_state(EnvyAndPityVariant::Intense, TimeOfDay::Day);
    state3.players[0].fame = 10;
    state3.players[1].flags.insert(PlayerFlags::ELIMINATED);
    seed_cards(&mut state3, 0, 6, 1);
    state3.end_of_round_announced_by = Some(PlayerId::from(PLAYER_1));
    state3.current_player_index = 0;
    let mut undo3 = UndoStack::new();
    let epoch = state3.action_epoch;
    apply_legal_action(&mut state3, &mut undo3, 0, &LegalAction::ForfeitTurn, epoch).unwrap();
    assert_eq!(count_player_wounds(&state3.players[0]), 1);
    assert!(state3.players[0].pending.active.is_none());
}

#[test]
fn tied_last_place_partial_wounds_preserves_meditation_hand_limit_bonus() {
    let mut state = make_3p_state(EnvyAndPityVariant::Normal, TimeOfDay::Night);
    state.players[0].fame = 10;
    state.players[1].fame = 2;
    state.players[2].fame = 2;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 8, 1);
    seed_cards(&mut state, 2, 8, 0);
    state.players[1].meditation_hand_limit_bonus = 1;
    let expected_hand = state.players[1].hand_limit as usize + 1;

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    // P2 has 0 wounds -> auto-skips Pity and draws immediately.
    assert!(state.players[2].pending.active.is_none());
    assert!(!state.players[2].hand.is_empty());

    // P1 has 1 wound -> gets PityWoundChoice and keeps meditation_hand_limit_bonus until draw.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert!(state.players[1].hand.is_empty());
    assert_eq!(state.players[1].meditation_hand_limit_bonus, 1);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[1].meditation_hand_limit_bonus, 0);
    assert_eq!(state.players[1].hand.len(), expected_hand);
    assert_eq!(count_player_wounds(&state.players[1]), 0);
}

#[test]
fn pity_defers_magic_familiars_unit_maintenance_without_collision() {
    let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Night);
    state.players[0].fame = 10;
    state.players[1].fame = 2;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 1);
    state.players[1].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(MAGIC_FAMILIARS_INSTANCE_ID),
        unit_id: UnitId::from(UNIT_MAGIC_FAMILIARS),
        level: 2,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: Some(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Crystal,
            cannot_power_spells: false,
        }),
    });
    state.players[1].crystals.red = 1;

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    // PityWoundChoice is active (NOT overwritten by UnitMaintenance).
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    )
    .unwrap();

    // After resolving Pity, UnitMaintenance is set and opening hand is drawn.
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::UnitMaintenance(_))
    ));
    assert_eq!(state.players[1].hand.len(), state.players[1].hand_limit as usize);
    assert_eq!(count_player_wounds(&state.players[1]), 0);
}

#[test]
fn pity_auto_skips_when_last_place_has_zero_wounds() {
    let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Night);
    state.players[0].fame = 10;
    state.players[1].fame = 2;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 0);

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    assert!(state.players[1].pending.active.is_none());
    assert_eq!(state.players[1].hand.len(), state.players[1].hand_limit as usize);
}

#[test]
fn final_round_skips_envy_and_pity_and_finalizes_game_end() {
    let mut state = make_2p_state(EnvyAndPityVariant::Intense, TimeOfDay::Night);
    state.round = state.scenario_config.total_rounds;
    state.players[0].fame = 15;
    state.players[1].fame = 2;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 2);

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    assert!(state.game_ended);
    assert_eq!(count_player_wounds(&state.players[0]), 0);
    assert_eq!(count_player_wounds(&state.players[1]), 2);
    assert!(state.players[1].pending.active.is_none());
}

#[test]
fn defensive_guard_ignores_envy_and_pity_in_solo_and_cooperative_games() {
    // Cooperative 2P
    let mut coop_cfg = full_cooperation_2p();
    coop_cfg.envy_and_pity = EnvyAndPityVariant::Intense;
    let mut coop = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak],
        coop_cfg,
        SCENARIO_FULL_COOPERATION_2P,
    );
    place_initial_tiles(&mut coop);
    coop.round_phase = RoundPhase::PlayerTurns;
    coop.time_of_day = TimeOfDay::Day;
    coop.round = 1;
    coop.players[0].fame = 10;
    coop.players[1].fame = 1;
    seed_cards(&mut coop, 0, 6, 0);
    seed_cards(&mut coop, 1, 6, 1);
    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut coop, &mut undo, 0);
    assert_eq!(count_player_wounds(&coop.players[0]), 0);
    assert!(coop.players[1].pending.active.is_none());

    // Solo
    let mut solo_cfg = solo_conquest();
    solo_cfg.envy_and_pity = EnvyAndPityVariant::Intense;
    let mut solo = create_solo_game_with_scenario(9, Hero::Arythea, solo_cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut solo);
    solo.round_phase = RoundPhase::PlayerTurns;
    solo.time_of_day = TimeOfDay::Day;
    solo.round = 1;
    seed_cards(&mut solo, 0, 6, 1);
    solo.current_player_index = 0;
    let mut solo_undo = UndoStack::new();
    let epoch = solo.action_epoch;
    apply_legal_action(&mut solo, &mut solo_undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();
    assert_eq!(count_player_wounds(&solo.players[0]), 1);
    assert!(solo.players[0].pending.active.is_none());
}

#[test]
fn invalid_resolve_pity_wound_returns_error_without_mutating_pending() {
    let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Night);
    state.round_phase = RoundPhase::TacticsSelection;
    seed_cards(&mut state, 1, 6, 0);
    state.players[1].pending.active = Some(ActivePending::PityWoundChoice);
    let mut undo = UndoStack::new();

    // Only keep_wounds is legal when deck contains no wounds.
    let actions = enumerate_legal_actions(&state, 1).actions;
    assert_eq!(
        actions,
        vec![LegalAction::ResolvePityWound { remove_wound: false }]
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    );
    assert!(err.is_err());
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert_eq!(state.action_epoch, epoch);

    // Wrong RoundPhase also rejects without mutation.
    state.round_phase = RoundPhase::PlayerTurns;
    let err_phase = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: false },
        epoch,
    );
    assert!(err_phase.is_err());
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert_eq!(state.action_epoch, epoch);
}

#[test]
fn final_turns_round_end_skips_envy_and_pity_directly_to_game_end() {
    let mut state = make_2p_state(EnvyAndPityVariant::Intense, TimeOfDay::Day);
    state.round = 1;
    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(1);
    state.players[0].fame = 18;
    state.players[1].fame = 1;
    seed_cards(&mut state, 0, 6, 0);
    seed_cards(&mut state, 1, 6, 2);

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    assert!(state.game_ended);
    assert_eq!(count_player_wounds(&state.players[0]), 0);
    assert_eq!(count_player_wounds(&state.players[1]), 2);
    assert!(state.players[1].pending.active.is_none());
}

#[test]
fn pity_detects_sole_wound_in_non_deck_zones() {
    for zone in ["hand", "discard", "play_area", "time_bending_set_aside_cards"] {
        let mut state = make_2p_state(EnvyAndPityVariant::Normal, TimeOfDay::Night);
        state.wound_pile_count = Some(10);
        state.players[0].fame = 12;
        state.players[1].fame = 2;
        seed_cards(&mut state, 0, 6, 0);
        seed_cards(&mut state, 1, 6, 0);

        let wound = CardId::from(CARD_WOUND);
        match zone {
            "hand" => state.players[1].hand.push(wound),
            "discard" => state.players[1].discard.push(wound),
            "play_area" => state.players[1].play_area.push(wound),
            "time_bending_set_aside_cards" => {
                state.players[1].time_bending_set_aside_cards.push(wound);
            }
            _ => unreachable!(),
        }

        let mut undo = UndoStack::new();
        trigger_round_end_by_player(&mut state, &mut undo, 0);

        assert!(
            matches!(
                state.players[1].pending.active,
                Some(ActivePending::PityWoundChoice)
            ),
            "expected PityWoundChoice when sole wound is in {zone}"
        );
        assert!(state.players[1].hand.is_empty(), "zone={zone}");
        assert!(state.players[1].discard.is_empty(), "zone={zone}");
        assert!(state.players[1].play_area.is_empty(), "zone={zone}");
        assert!(
            state.players[1].time_bending_set_aside_cards.is_empty(),
            "zone={zone}"
        );
        assert_eq!(state.players[1].deck.len(), 7, "zone={zone}");

        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            1,
            &LegalAction::ResolvePityWound { remove_wound: true },
            epoch,
        )
        .expect("ResolvePityWound should remove wound moved from non-deck zone");
        assert_eq!(count_player_wounds(&state.players[1]), 0, "zone={zone}");
        assert_eq!(state.wound_pile_count, Some(11), "zone={zone}");
    }
}

#[test]
fn out_of_order_resolve_pity_wound_rejects_without_mutating_pending() {
    let mut state = make_2p_state(EnvyAndPityVariant::Intense, TimeOfDay::Night);
    state.players[0].fame = 5;
    state.players[1].fame = 5;
    seed_cards(&mut state, 0, 6, 1);
    seed_cards(&mut state, 1, 6, 1);

    let mut undo = UndoStack::new();
    trigger_round_end_by_player(&mut state, &mut undo, 0);

    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::ResolvePityWound { remove_wound: true },
        epoch,
    );
    assert!(err.is_err());
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert!(matches!(
        state.players[1].pending.active,
        Some(ActivePending::PityWoundChoice)
    ));
    assert_eq!(count_player_wounds(&state.players[1]), 1);
    assert_eq!(state.action_epoch, epoch);
}
