//! Regression and matched-control tests for Issue #1951:
//! Single-defender `VolkareAttack` must forbid `FaceVolkareFullTurn` when the defender
//! holds no non-Wound cards in hand (all-Wounds or empty hand), matching PvP Full Attendance
//! and Cooperative Volkare Defense.

use mk_data::cards::{CARD_MARCH, CARD_WOUND};
use mk_data::scenarios::{
    volkares_return_1p, volkares_return_2p, SCENARIO_VOLKARES_RETURN_1P,
    SCENARIO_VOLKARES_RETURN_2P,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::legal_actions::{enumerate_legal_actions_with_undo, interactive_player_id};
use mk_engine::setup::{create_multiplayer_game, create_solo_game_with_scenario};
use mk_engine::undo::UndoStack;
use mk_engine::volkare::{initiate_volkare_attack, VolkareAttackOptions, VOLKARE_ACTOR_ID};
use mk_engine::volkare_coop::{initiate_volkare_cooperative_defense, VolkareCoopDefenseOptions};
use mk_types::enums::{Hero, RoundPhase};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, TacticId};
use mk_types::legal_action::{LegalAction, VolkareAttackDecision};
use mk_types::pending::ActivePending;
use mk_types::state::{
    GameState, PlayerFlags, VolkareAttackPhase, VolkareCoopDistributionEntry, VolkareCoopPhase,
    VolkareFleeConsequence,
};

const FULL_TURN: LegalAction = LegalAction::ResolveVolkareAttack {
    decision: VolkareAttackDecision::FaceVolkareFullTurn,
};
const LIMITED: LegalAction = LegalAction::ResolveVolkareAttack {
    decision: VolkareAttackDecision::FaceVolkareLimited,
};
const FLEE: LegalAction = LegalAction::ResolveVolkareAttack {
    decision: VolkareAttackDecision::Flee,
};

fn apply_ok(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    action: &LegalAction,
) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch).unwrap_or_else(|err| {
        let avail = enumerate_legal_actions_with_undo(state, player_idx, undo).actions;
        panic!(
            "expected legal action {action:?} for seat {player_idx} to succeed, got {err:?}; available={avail:?}"
        )
    });
}

fn active_seat(state: &GameState) -> usize {
    let id = interactive_player_id(state).expect("interactive player id");
    state
        .players
        .iter()
        .position(|p| p.id == *id)
        .expect("interactive player in players")
}

fn select_2p_tactics(state: &mut GameState, undo: &mut UndoStack) {
    for _ in 0..2 {
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let selector_id = state
            .current_tactic_selector
            .clone()
            .expect("current tactic selector");
        let sel_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .expect("selector in players");
        let tactic_id = if sel_idx == 0 {
            TACTIC_EARLY_BIRD
        } else {
            TACTIC_GREAT_START
        };
        apply_ok(
            state,
            undo,
            sel_idx,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(tactic_id),
            },
        );
    }
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

fn setup_single_defender_volkare_attack(
    hand: Vec<CardId>,
    can_flee: bool,
    token_flipped: bool,
) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak],
        volkares_return_2p(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    let mut undo = UndoStack::new();
    select_2p_tactics(&mut state, &mut undo);

    let combat_hex = HexCoord::new(0, 0);
    state.players[1].position = Some(combat_hex);
    state.players[1].hand = hand;
    if token_flipped {
        state.players[1]
            .flags
            .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    } else {
        state.players[1]
            .flags
            .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    }

    let volkare_slot = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == VOLKARE_ACTOR_ID)
        .expect("Volkare in turn_order");
    state.current_player_index = volkare_slot as u32;

    let mut opts = VolkareAttackOptions::standard(&state, 1, VolkareFleeConsequence::None)
        .expect("valid Volkare attack options");
    opts.can_flee = can_flee;
    initiate_volkare_attack(&mut state, opts).expect("initiate single-defender Volkare attack");
    (state, undo)
}

fn setup_coop_volkare_defense_for_p1(hand: Vec<CardId>) -> (GameState, UndoStack) {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Goldyx, Hero::Tovak],
        volkares_return_2p(),
        SCENARIO_VOLKARES_RETURN_2P,
    );
    let mut undo = UndoStack::new();
    select_2p_tactics(&mut state, &mut undo);

    let combat_hex = HexCoord::new(0, 0);
    state.players[0].position = Some(combat_hex);
    state.players[1].position = Some(combat_hex);
    state.players[1].hand = hand;
    state.players[1]
        .flags
        .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    let volkare_slot = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == VOLKARE_ACTOR_ID)
        .expect("Volkare in turn_order");
    state.current_player_index = volkare_slot as u32;

    initiate_volkare_cooperative_defense(
        &mut state,
        VolkareCoopDefenseOptions {
            defender_player_idxs: vec![0, 1],
            combat_hex_coord: combat_hex,
        },
    )
    .expect("initiate cooperative Volkare defense");

    let coord_idx = active_seat(&state);
    let prop = enumerate_legal_actions_with_undo(&state, coord_idx, &undo)
        .actions
        .into_iter()
        .find(|a| {
            matches!(
                a,
                LegalAction::ProposeVolkareCoop { distribution, .. }
                    if distribution.iter().any(|e: &VolkareCoopDistributionEntry| {
                        e.player_idx == 1 && e.elite_count + e.common_count > 0
                    })
                    && distribution.iter().any(|e: &VolkareCoopDistributionEntry| {
                        e.player_idx == 0 && e.elite_count + e.common_count == 0
                    })
            )
        })
        .expect("proposal assigning all troops to P1");
    apply_ok(&mut state, &mut undo, coord_idx, &prop);

    if state
        .pending_volkare_coop
        .as_ref()
        .is_some_and(|c| c.phase == VolkareCoopPhase::AwaitingResponses)
    {
        let responder = active_seat(&state);
        apply_ok(
            &mut state,
            &mut undo,
            responder,
            &LegalAction::RespondToVolkareCoop { accept: true },
        );
    }

    assert_eq!(
        state.pending_volkare_coop.as_ref().map(|c| c.phase),
        Some(VolkareCoopPhase::AwaitingAttention)
    );
    assert_eq!(active_seat(&state), 1);
    (state, undo)
}

fn assert_full_turn_rejected_without_mutation(
    state: &mut GameState,
    undo: &mut UndoStack,
    player_idx: usize,
    can_flee: bool,
) {
    // Reset any prior checkpoint from setup tactics and save a single reversible snapshot so we
    // verify rejection rolls back without setting a checkpoint or altering the undo stack.
    undo.clear();
    undo.save(state);
    assert!(!undo.is_checkpoint_active());
    assert_eq!(undo.depth(), 1);
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        !legal.actions.contains(&FULL_TURN),
        "FaceVolkareFullTurn must not be enumerated; got {:?}",
        legal.actions
    );
    assert!(
        legal.actions.contains(&LIMITED),
        "FaceVolkareLimited must remain legal; got {:?}",
        legal.actions
    );
    assert_eq!(
        legal.actions.contains(&FLEE),
        can_flee,
        "Flee legality must match can_flee={can_flee}; got {:?}",
        legal.actions
    );

    let rng_before = state.rng;
    let epoch_before = state.action_epoch;
    let flags_before = state.players[player_idx].flags;

    let err = apply_legal_action(state, undo, player_idx, &FULL_TURN, legal.epoch)
        .expect_err("direct apply_legal_action(FaceVolkareFullTurn) must fail");
    assert!(
        matches!(err, mk_engine::action_pipeline::ApplyError::InternalError(_)),
        "expected InternalError rejecting illegal FaceVolkareFullTurn, got {err:?}"
    );
    assert_eq!(state.rng, rng_before, "rejected Full Turn must not advance RNG");
    assert_eq!(
        state.action_epoch, epoch_before,
        "rejected Full Turn must not advance action_epoch"
    );
    assert_eq!(
        state.players[player_idx].flags, flags_before,
        "rejected Full Turn must not mutate player flags"
    );
    assert!(state.combat.is_none(), "rejected Full Turn must not enter combat");
    assert!(
        matches!(
            state.players[player_idx].pending.active,
            Some(ActivePending::VolkareAttack(_))
        ),
        "rejected Full Turn must preserve ActivePending::VolkareAttack"
    );
    assert_eq!(
        state.pending_volkare_attack.as_ref().map(|a| a.phase),
        Some(VolkareAttackPhase::AwaitingResponse),
        "rejected Full Turn must keep VolkareAttackPhase::AwaitingResponse"
    );
    assert!(
        !undo.is_checkpoint_active(),
        "rejected Full Turn must not activate an undo checkpoint"
    );
    assert_eq!(
        undo.depth(),
        1,
        "rejected Full Turn must preserve the saved undo snapshot depth"
    );
    assert!(
        undo.can_undo(),
        "rejected Full Turn must keep undo available"
    );
    assert_eq!(
        enumerate_legal_actions_with_undo(state, player_idx, undo).actions,
        legal.actions,
        "legal action menu must remain identical after rejected Full Turn"
    );
}

#[test]
fn single_defender_all_wounds_hand_forbids_full_turn_and_allows_limited_or_flee() {
    for can_flee in [false, true] {
        let (mut state, mut undo) = setup_single_defender_volkare_attack(
            vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
            can_flee,
            false,
        );
        // Ensure flipped-token guard is NOT masking the non-Wound hand check.
        assert!(!state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

        assert_full_turn_rejected_without_mutation(&mut state, &mut undo, 1, can_flee);

        // Verify FaceVolkareLimited executes cleanly on a clone.
        let mut limited_state = state.clone();
        let mut limited_undo = UndoStack::new();
        apply_ok(&mut limited_state, &mut limited_undo, 1, &LIMITED);
        assert!(limited_state.combat.is_some());
        assert!(limited_state.players[1]
            .flags
            .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT));
        assert!(!limited_state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
        assert_eq!(
            limited_state.pending_volkare_attack.as_ref().map(|a| a.phase),
            Some(VolkareAttackPhase::InLimitedCombat)
        );

        // Verify Flee executes cleanly when can_flee is true.
        if can_flee {
            let mut flee_state = state;
            let mut flee_undo = UndoStack::new();
            apply_ok(&mut flee_state, &mut flee_undo, 1, &FLEE);
            assert!(flee_state.combat.is_none());
            assert!(flee_state.pending_volkare_attack.is_none());
            assert!(flee_state
                .last_volkare_attack_outcome
                .as_ref()
                .is_some_and(|o| o.fled && !o.took_full_turn));
        }
    }
}

#[test]
fn single_defender_empty_hand_forbids_full_turn_and_allows_limited_or_flee() {
    for can_flee in [false, true] {
        let (mut state, mut undo) = setup_single_defender_volkare_attack(Vec::new(), can_flee, false);
        assert!(!state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));

        assert_full_turn_rejected_without_mutation(&mut state, &mut undo, 1, can_flee);

        apply_ok(&mut state, &mut undo, 1, &LIMITED);
        assert!(state.combat.is_some());
        assert_eq!(
            state.pending_volkare_attack.as_ref().map(|a| a.phase),
            Some(VolkareAttackPhase::InLimitedCombat)
        );
    }
}

#[test]
fn single_defender_mixed_wounds_and_non_wound_allows_full_turn() {
    let (mut state, mut undo) = setup_single_defender_volkare_attack(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)],
        true,
        false,
    );
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        legal.actions.contains(&FULL_TURN),
        "1 non-Wound card alongside Wounds must allow FaceVolkareFullTurn; got {:?}",
        legal.actions
    );
    assert!(legal.actions.contains(&LIMITED));
    assert!(legal.actions.contains(&FLEE));

    apply_ok(&mut state, &mut undo, 1, &FULL_TURN);
    assert!(state.combat.is_some());
    assert!(state.players[1].pending.active.is_none());
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE));
    assert_eq!(
        state.pending_volkare_attack.as_ref().map(|a| a.phase),
        Some(VolkareAttackPhase::InFullTurn)
    );
}

#[test]
fn single_defender_flipped_round_order_token_blocks_full_turn_even_with_non_wound_hand() {
    // 1. Token already flipped when VolkareAttack is initiated (choice.token_already_flipped == true).
    let (mut state, mut undo) = setup_single_defender_volkare_attack(
        vec![CardId::from(CARD_MARCH)],
        true,
        true,
    );
    assert!(state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert_full_turn_rejected_without_mutation(&mut state, &mut undo, 1, true);

    // 2. Token flipped after initiation (choice.token_already_flipped == false): enumeration and
    //    execution must still stay in parity via live validate_volkare_full_turn.
    let (mut live_state, mut live_undo) = setup_single_defender_volkare_attack(
        vec![CardId::from(CARD_MARCH)],
        true,
        false,
    );
    live_state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    assert_full_turn_rejected_without_mutation(&mut live_state, &mut live_undo, 1, true);
}

#[test]
fn single_defender_full_turn_reevaluates_dynamically_when_hand_gains_non_wound() {
    let (mut state, mut undo) = setup_single_defender_volkare_attack(
        vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)],
        false,
        false,
    );
    assert_full_turn_rejected_without_mutation(&mut state, &mut undo, 1, false);

    // If a non-Wound card enters hand while ActivePending::VolkareAttack is active,
    // FaceVolkareFullTurn must dynamically become legal and executable.
    state.players[1].hand.push(CardId::from(CARD_MARCH));
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(
        legal.actions.contains(&FULL_TURN),
        "gaining a non-Wound card while VolkareAttack is active must unlock FaceVolkareFullTurn; got {:?}",
        legal.actions
    );
    apply_ok(&mut state, &mut undo, 1, &FULL_TURN);
    assert_eq!(
        state.pending_volkare_attack.as_ref().map(|a| a.phase),
        Some(VolkareAttackPhase::InFullTurn)
    );
}

#[test]
fn solo_volkare_attack_forbids_full_turn_with_only_wounds() {
    let mut state = create_solo_game_with_scenario(
        18,
        Hero::Tovak,
        volkares_return_1p(),
        SCENARIO_VOLKARES_RETURN_1P,
    );
    let mut undo = UndoStack::new();
    apply_ok(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
        },
    );
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_WOUND)];
    state.players[0]
        .flags
        .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    let volkare_slot = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == VOLKARE_ACTOR_ID)
        .expect("Volkare in turn_order");
    state.current_player_index = volkare_slot as u32;

    let opts = VolkareAttackOptions::standard(&state, 0, VolkareFleeConsequence::None)
        .expect("valid solo Volkare attack options");
    initiate_volkare_attack(&mut state, opts).expect("initiate solo Volkare attack");

    assert_full_turn_rejected_without_mutation(&mut state, &mut undo, 0, true);
}

#[test]
fn control_coop_volkare_defense_matches_single_defender_wound_gating() {
    // All-Wounds defender in Cooperative Volkare Defense: Full Turn blocked & rejected.
    let (mut wounds_state, mut wounds_undo) = setup_coop_volkare_defense_for_p1(vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ]);
    let legal = enumerate_legal_actions_with_undo(&wounds_state, 1, &wounds_undo);
    assert!(!legal.actions.contains(&FULL_TURN));
    assert!(legal.actions.contains(&LIMITED));
    assert!(
        apply_legal_action(&mut wounds_state, &mut wounds_undo, 1, &FULL_TURN, legal.epoch)
            .is_err()
    );
    assert!(wounds_state.combat.is_none());

    // Mixed Wound + non-Wound defender in Cooperative Volkare Defense: Full Turn allowed & succeeds.
    let (mut mixed_state, mut mixed_undo) = setup_coop_volkare_defense_for_p1(vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_MARCH),
    ]);
    let mixed_legal = enumerate_legal_actions_with_undo(&mixed_state, 1, &mixed_undo);
    assert!(mixed_legal.actions.contains(&FULL_TURN));
    assert!(mixed_legal.actions.contains(&LIMITED));
    apply_ok(&mut mixed_state, &mut mixed_undo, 1, &FULL_TURN);
    assert!(mixed_state.combat.is_some());
    assert!(mixed_state.players[1]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE));
}
