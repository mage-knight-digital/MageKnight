//! Hidden-draw tactic resolutions (`Preparation`, `SparingPowerTake`) must not expose moved card IDs in public events.

use arrayvec::ArrayVec;
use mk_data::cards::{
    CARD_FIREBALL, CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_WOUND,
};
use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
use mk_data::tactics::{TACTIC_PREPARATION, TACTIC_SPARING_POWER};
use mk_engine::{
    action_pipeline::apply_legal_action,
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_multiplayer_game, create_two_player_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{Hero, PvpCombatPhase, PvpDefenderAttendance, RoundPhase, Terrain, TileId},
    events::GameEvent,
    hex::HexCoord,
    ids::{CardId, TacticId},
    legal_action::{LegalAction, TacticDecisionData},
    pending::{ActivePending, PendingTacticDecision},
    state::{GameState, HexState, PlayerFlags},
};

const ACTION_PREPARATION_SELECT: &str = "PreparationSelect";
const ACTION_SPARING_POWER_TAKE: &str = "SparingPowerTake";

fn setup_pvp_hex_2p(seed: u32) -> GameState {
    let mut state = create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id == &state.players[0].id)
        .unwrap() as u32;
    for p in &mut state.players {
        p.pending = Default::default();
    }
    let hex = HexCoord::new(1, 0);
    let entry = state.map.hexes.entry(hex.key()).or_insert_with(|| HexState {
        coord: hex,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        enemies: ArrayVec::new(),
        rampaging_enemies: ArrayVec::new(),
        shield_tokens: Vec::new(),
        ruins_token: None,
    });
    entry.terrain = Terrain::Plains;
    entry.enemies.clear();
    entry.rampaging_enemies.clear();
    entry.site = None;
    state.players[0].position = Some(hex);
    state.players[1].position = Some(hex);
    state
}

#[test]
fn preparation_select_emits_public_action_taken_without_leaking_card_id() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let owner_id = state.players[0].id.clone();
    let opp_id = state.players[1].id.clone();
    let deck_snapshot = vec![
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
    ];

    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = deck_snapshot.clone();
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::Preparation {
            deck_snapshot: deck_snapshot.clone(),
        },
    ));

    let pre_owner = to_client_state(&state, &owner_id);
    assert_eq!(
        pre_owner.players[0].pending.as_ref().unwrap().card_ids,
        deck_snapshot
    );
    let pre_opp = to_client_state(&state, &opp_id);
    assert!(pre_opp.players[0].hand.is_empty());
    assert!(pre_opp.players[0]
        .pending
        .as_ref()
        .unwrap()
        .card_ids
        .is_empty());

    let rng_before = state.rng;
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::Preparation { deck_card_index: 1 },
    };
    assert!(legal.actions.contains(&action));

    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert_eq!(
        result.events,
        vec![GameEvent::ActionTaken {
            player_id: owner_id.clone(),
            action_type: ACTION_PREPARATION_SELECT.to_string(),
            detail: None,
        }]
    );
    assert!(!result
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::CardGained { .. })));

    let events_json = serde_json::to_value(&result.events).unwrap();
    assert_eq!(
        events_json,
        serde_json::json!([{
            "type": "actionTaken",
            "player_id": owner_id.as_str(),
            "action_type": ACTION_PREPARATION_SELECT,
        }])
    );
    let events_str = serde_json::to_string(&result.events).unwrap();
    assert!(!events_str.contains(CARD_FIREBALL));
    assert!(!events_str.contains("deck_card_index"));
    assert!(!events_str.contains('1'));

    assert_eq!(state.players[0].hand.len(), 2);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
    assert_eq!(state.players[0].deck.len(), 3);
    assert!(!state.players[0].deck.contains(&CardId::from(CARD_FIREBALL)));
    assert_ne!(state.rng, rng_before);
    assert!(!state.players[0].pending.has_active());

    let post_owner = to_client_state(&state, &owner_id);
    assert!(post_owner.players[0]
        .hand
        .contains(&CardId::from(CARD_FIREBALL)));
    assert_eq!(post_owner.players[0].hand_count, 2);
    assert_eq!(post_owner.players[0].deck_count, 3);
    assert!(post_owner.players[0].pending.is_none());

    let post_opp = to_client_state(&state, &opp_id);
    assert!(post_opp.players[0].hand.is_empty());
    assert_eq!(post_opp.players[0].hand_count, 2);
    assert_eq!(post_opp.players[0].deck_count, 3);
    assert!(post_opp.players[0].pending.is_none());
}

#[test]
fn sparing_power_take_emits_public_action_taken_without_leaking_card_ids() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let owner_id = state.players[0].id.clone();
    let opp_id = state.players[1].id.clone();

    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].tactic_state.sparing_power_stored =
        vec![CardId::from(CARD_RAGE), CardId::from(CARD_FIREBALL)];
    state.players[0]
        .flags
        .insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::SparingPower,
    ));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerTake,
    };
    assert!(legal.actions.contains(&action));

    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert_eq!(
        result.events,
        vec![GameEvent::ActionTaken {
            player_id: owner_id.clone(),
            action_type: ACTION_SPARING_POWER_TAKE.to_string(),
            detail: None,
        }]
    );
    assert!(!result
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::CardGained { .. })));

    let events_json = serde_json::to_value(&result.events).unwrap();
    assert_eq!(
        events_json,
        serde_json::json!([{
            "type": "actionTaken",
            "player_id": owner_id.as_str(),
            "action_type": ACTION_SPARING_POWER_TAKE,
        }])
    );
    let events_str = serde_json::to_string(&result.events).unwrap();
    assert!(!events_str.contains(CARD_RAGE));
    assert!(!events_str.contains(CARD_FIREBALL));

    assert_eq!(state.players[0].hand.len(), 3);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
    assert!(state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
    assert!(state.players[0]
        .tactic_state
        .sparing_power_stored
        .is_empty());
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));
    assert!(!state.players[0].pending.has_active());

    let post_owner = to_client_state(&state, &owner_id);
    assert!(post_owner.players[0].hand.contains(&CardId::from(CARD_RAGE)));
    assert!(post_owner.players[0]
        .hand
        .contains(&CardId::from(CARD_FIREBALL)));
    assert_eq!(post_owner.players[0].hand_count, 3);

    let post_opp = to_client_state(&state, &opp_id);
    assert!(post_opp.players[0].hand.is_empty());
    assert_eq!(post_opp.players[0].hand_count, 3);
}

#[test]
fn sparing_power_take_with_zero_stored_cards_emits_single_action_taken() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    let owner_id = state.players[0].id.clone();

    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].tactic_state.sparing_power_stored = Vec::new();
    state.players[0]
        .flags
        .insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::SparingPower,
    ));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerTake,
    };
    assert!(legal.actions.contains(&action));

    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();

    assert_eq!(
        result.events,
        vec![GameEvent::ActionTaken {
            player_id: owner_id,
            action_type: ACTION_SPARING_POWER_TAKE.to_string(),
            detail: None,
        }]
    );
    assert!(!result
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::CardGained { .. })));
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);
}

#[test]
fn moving_wound_via_preparation_or_sparing_power_emits_no_card_gained_or_wound_taken() {
    // Subcase A: Preparation moving CARD_WOUND from deck to hand.
    let mut prep_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    prep_state.round_phase = RoundPhase::PlayerTurns;
    let prep_owner = prep_state.players[0].id.clone();
    let deck_snapshot = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_WOUND)];
    prep_state.players[0].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
    prep_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    prep_state.players[0].deck = deck_snapshot.clone();
    prep_state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::Preparation { deck_snapshot },
    ));

    let mut prep_undo = UndoStack::new();
    let prep_legal = enumerate_legal_actions_with_undo(&prep_state, 0, &prep_undo);
    let prep_action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::Preparation { deck_card_index: 1 },
    };
    assert!(prep_legal.actions.contains(&prep_action));
    let prep_result =
        apply_legal_action(&mut prep_state, &mut prep_undo, 0, &prep_action, prep_legal.epoch)
            .unwrap();

    assert_eq!(
        prep_result.events,
        vec![GameEvent::ActionTaken {
            player_id: prep_owner,
            action_type: ACTION_PREPARATION_SELECT.to_string(),
            detail: None,
        }]
    );
    assert!(!prep_result
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::CardGained { .. } | GameEvent::WoundTaken { .. })));
    assert!(!serde_json::to_string(&prep_result.events)
        .unwrap()
        .contains(CARD_WOUND));
    assert!(prep_state.players[0]
        .hand
        .contains(&CardId::from(CARD_WOUND)));
    assert!(!prep_state.players[0]
        .deck
        .contains(&CardId::from(CARD_WOUND)));

    // Subcase B: SparingPowerTake moving CARD_WOUND from sparing_power_stored to hand.
    let mut sp_state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    sp_state.round_phase = RoundPhase::PlayerTurns;
    let sp_owner = sp_state.players[0].id.clone();
    sp_state.players[0].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    sp_state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    sp_state.players[0].tactic_state.sparing_power_stored = vec![CardId::from(CARD_WOUND)];
    sp_state.players[0]
        .flags
        .insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
    sp_state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::SparingPower,
    ));

    let mut sp_undo = UndoStack::new();
    let sp_legal = enumerate_legal_actions_with_undo(&sp_state, 0, &sp_undo);
    let sp_action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerTake,
    };
    assert!(sp_legal.actions.contains(&sp_action));
    let sp_result =
        apply_legal_action(&mut sp_state, &mut sp_undo, 0, &sp_action, sp_legal.epoch).unwrap();

    assert_eq!(
        sp_result.events,
        vec![GameEvent::ActionTaken {
            player_id: sp_owner,
            action_type: ACTION_SPARING_POWER_TAKE.to_string(),
            detail: None,
        }]
    );
    assert!(!sp_result
        .events
        .iter()
        .any(|e| matches!(e, GameEvent::CardGained { .. } | GameEvent::WoundTaken { .. })));
    assert!(!serde_json::to_string(&sp_result.events)
        .unwrap()
        .contains(CARD_WOUND));
    assert!(sp_state.players[0]
        .hand
        .contains(&CardId::from(CARD_WOUND)));
    assert!(sp_state.players[0]
        .tactic_state
        .sparing_power_stored
        .is_empty());
}

#[test]
fn pvp_defender_attendance_tactics_do_not_leak_card_ids_to_aggressor() {
    // Subcase A: SparingPowerTake during PvpCombatPhase::DefenderAttendance.
    let mut sp_state = setup_pvp_hex_2p(11);
    let aggressor_id = sp_state.players[0].id.clone();
    let defender_id = sp_state.players[1].id.clone();
    sp_state.players[1].selected_tactic = Some(TacticId::from(TACTIC_SPARING_POWER));
    sp_state.players[1].hand = vec![CardId::from(CARD_WOUND)];
    sp_state.players[1].tactic_state.sparing_power_stored = vec![CardId::from(CARD_FIREBALL)];

    let mut sp_undo = UndoStack::new();
    let epoch = sp_state.action_epoch;
    apply_legal_action(
        &mut sp_state,
        &mut sp_undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: defender_id.clone(),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        sp_state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );

    let sp_legal = enumerate_legal_actions_with_undo(&sp_state, 1, &sp_undo);
    let sp_action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerTake,
    };
    assert!(sp_legal.actions.contains(&sp_action));
    let sp_result =
        apply_legal_action(&mut sp_state, &mut sp_undo, 1, &sp_action, sp_legal.epoch).unwrap();

    assert_eq!(
        sp_result.events,
        vec![GameEvent::ActionTaken {
            player_id: defender_id.clone(),
            action_type: ACTION_SPARING_POWER_TAKE.to_string(),
            detail: None,
        }]
    );
    assert!(!serde_json::to_string(&sp_result.events)
        .unwrap()
        .contains(CARD_FIREBALL));
    assert!(to_client_state(&sp_state, &aggressor_id).players[1]
        .hand
        .is_empty());
    assert!(to_client_state(&sp_state, &defender_id).players[1]
        .hand
        .contains(&CardId::from(CARD_FIREBALL)));

    // Subcase B: Preparation during PvpCombatPhase::DefenderAttendance.
    let mut prep_state = setup_pvp_hex_2p(12);
    let aggressor_id = prep_state.players[0].id.clone();
    let defender_id = prep_state.players[1].id.clone();
    let deck_snapshot = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_FIREBALL)];
    prep_state.players[1].selected_tactic = Some(TacticId::from(TACTIC_PREPARATION));
    prep_state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    prep_state.players[1].deck = deck_snapshot.clone();
    prep_state.players[1].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::Preparation { deck_snapshot },
    ));

    let mut prep_undo = UndoStack::new();
    let epoch = prep_state.action_epoch;
    apply_legal_action(
        &mut prep_state,
        &mut prep_undo,
        0,
        &LegalAction::InitiatePvp {
            target_player_id: defender_id.clone(),
        },
        epoch,
    )
    .unwrap();
    let epoch = prep_state.action_epoch;
    apply_legal_action(
        &mut prep_state,
        &mut prep_undo,
        1,
        &LegalAction::ChoosePvpAttendance {
            attendance: PvpDefenderAttendance::Full,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        prep_state.pvp_combat.as_ref().unwrap().phase,
        PvpCombatPhase::DefenderAttendance
    );

    let prep_legal = enumerate_legal_actions_with_undo(&prep_state, 1, &prep_undo);
    let prep_action = LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::Preparation { deck_card_index: 1 },
    };
    assert!(prep_legal.actions.contains(&prep_action));
    let prep_result =
        apply_legal_action(&mut prep_state, &mut prep_undo, 1, &prep_action, prep_legal.epoch)
            .unwrap();

    assert_eq!(
        prep_result.events,
        vec![GameEvent::ActionTaken {
            player_id: defender_id.clone(),
            action_type: ACTION_PREPARATION_SELECT.to_string(),
            detail: None,
        }]
    );
    assert!(!serde_json::to_string(&prep_result.events)
        .unwrap()
        .contains(CARD_FIREBALL));
    assert!(to_client_state(&prep_state, &aggressor_id).players[1]
        .hand
        .is_empty());
    assert!(to_client_state(&prep_state, &defender_id).players[1]
        .hand
        .contains(&CardId::from(CARD_FIREBALL)));
}
