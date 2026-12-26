use super::*;
use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE_3P;
use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_MANA_STEAL, TACTIC_PLANNING, TACTIC_THE_RIGHT_MOMENT,
};

// =========================================================================
// Multiplayer tests
// =========================================================================

#[test]
fn multiplayer_tactic_selection_sequential() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    // Player 1 (index 1) selects first (reversed order)
    assert_eq!(state.current_tactic_selector.as_ref().unwrap().as_str(), "player_1");
    let player_1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, player_1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();

    // Still in TacticsSelection — player 0 hasn't picked yet
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(state.current_tactic_selector.as_ref().unwrap().as_str(), "player_0");
    assert_eq!(state.players[player_1_idx].selected_tactic.as_ref().unwrap().as_str(), TACTIC_EARLY_BIRD);

    // Player 0 selects
    let player_0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, player_0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();

    // Now transitions to PlayerTurns
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert!(state.current_tactic_selector.is_none());
}

#[test]
fn multiplayer_tactic_removal_two_player() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::RemoveTwo);

    // Both players select
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();

    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();

    // After both select: 6 original - 2 selected - 2 removed = 2 remaining
    assert_eq!(state.available_tactics.len(), 2);
    assert_eq!(state.removed_tactics.len(), 2);
}

#[test]
fn multiplayer_turn_order_sorted_by_tactic() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    // Player 1 picks early_bird (turn order = 1)
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();

    // Player 0 picks the_right_moment (turn order = 6)
    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_THE_RIGHT_MOMENT) },
        epoch,
    ).unwrap();

    // Turn order: early_bird (1) before the_right_moment (6)
    assert_eq!(state.turn_order[0].as_str(), "player_1");
    assert_eq!(state.turn_order[1].as_str(), "player_0");
}

#[test]
fn multiplayer_announce_end_of_round() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    // Select tactics to get to PlayerTurns
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();
    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();

    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    // Find which player goes first
    let first_player_id = state.turn_order[0].clone();
    let first_player_idx = state.players.iter().position(|p| p.id == first_player_id).unwrap();

    // Empty deck (rulebook: can only announce if deed deck is empty)
    state.players[first_player_idx].deck.clear();
    // Set flags so EndTurn would be available
    state.players[first_player_idx].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // Announce end of round
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, first_player_idx,
        &LegalAction::AnnounceEndOfRound,
        epoch,
    ).unwrap();

    assert!(state.end_of_round_announced_by.is_some());
    assert_eq!(state.players_with_final_turn.len(), 1); // Other player gets final turn
}

#[test]
fn multiplayer_announce_end_of_round_enumeration() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    // Get to PlayerTurns
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();
    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();

    let first_player_id = state.turn_order[0].clone();
    let first_player_idx = state.players.iter().position(|p| p.id == first_player_id).unwrap();

    // Deck must be empty for AnnounceEndOfRound to be available
    state.players[first_player_idx].deck.clear();

    // AnnounceEndOfRound should be in legal actions for multiplayer
    let legal = enumerate_legal_actions_with_undo(&state, first_player_idx, &undo);
    let has_announce = legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound));
    assert!(has_announce, "AnnounceEndOfRound should be available in 2P game with empty deck");
}

#[test]
fn solo_game_no_announce_end_of_round() {
    let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();

    // Select tactic to get to PlayerTurns
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();

    // Solo should NOT have AnnounceEndOfRound
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_announce = legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound));
    assert!(!has_announce, "AnnounceEndOfRound should NOT be available in solo game");
}

#[test]
fn multiplayer_check_round_end_auto_announce() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    // Get to PlayerTurns
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();
    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();

    // Empty first player's hand and deck to trigger auto-announce
    let first_player_id = state.turn_order[0].clone();
    let first_player_idx = state.players.iter().position(|p| p.id == first_player_id).unwrap();
    state.players[first_player_idx].hand.clear();
    state.players[first_player_idx].deck.clear();
    state.players[first_player_idx].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);

    // End turn triggers auto-announce
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, first_player_idx,
        &LegalAction::EndTurn,
        epoch,
    ).unwrap();

    // Should auto-announce and populate final turn list
    assert!(state.end_of_round_announced_by.is_some());
}

#[test]
fn multiplayer_mana_steal_from_source() {
    let mut state = crate::setup::create_two_player_game(100, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();

    // Player 1 selects mana_steal
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_MANA_STEAL) },
        epoch,
    ).unwrap();

    // Player 1 should have ManaSteal pending
    assert!(matches!(
        state.players[p1_idx].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));

    // Resolve: take first available basic die
    let die_idx = state.source.dice.iter().position(|d| !d.is_depleted && d.taken_by_player_id.is_none() && d.color.is_basic()).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::ResolveTacticDecision { data: TacticDecisionData::ManaSteal { die_index: die_idx } },
        epoch,
    ).unwrap();

    // Die should be claimed by player_1
    assert_eq!(state.source.dice[die_idx].taken_by_player_id.as_ref().unwrap().as_str(), "player_1");
    assert!(state.players[p1_idx].tactic_state.stored_mana_die.is_some());
}

#[test]
fn multiplayer_three_player_tactic_selection() {
    let config = mk_data::scenarios::first_reconnaissance_3p();
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        config,
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    let mut undo = UndoStack::new();

    // Selection order should be player_2, player_1, player_0
    assert_eq!(state.tactics_selection_order[0].as_str(), "player_2");
    assert_eq!(state.tactics_selection_order[1].as_str(), "player_1");
    assert_eq!(state.tactics_selection_order[2].as_str(), "player_0");

    // Player 2 selects
    let p2_idx = state.players.iter().position(|p| p.id.as_str() == "player_2").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p2_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);

    // Player 1 selects
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);

    // Player 0 selects → transitions to PlayerTurns
    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_MANA_STEAL) },
        epoch,
    ).unwrap();

    // 3P with RemoveOne: 6 - 3 selected - 1 removed = 2 remaining
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.available_tactics.len(), 2);
    assert_eq!(state.removed_tactics.len(), 1);
}

#[test]
fn multiplayer_no_dummy_player() {
    let state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);

    assert!(state.dummy_player.is_none());
    assert!(state.dummy_player_tactic.is_none());
}

// =========================================================================
// Step 1: AnnounceEndOfRound requires empty deck
// =========================================================================

#[test]
fn announce_requires_empty_deck() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);

    // With non-empty deck, AnnounceEndOfRound should NOT be available
    assert!(!state.players[first_idx].deck.is_empty());
    let legal = enumerate_legal_actions_with_undo(&state, first_idx, &UndoStack::new());
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound)),
        "AnnounceEndOfRound should NOT be available with non-empty deck"
    );

    // Empty deck → now available
    state.players[first_idx].deck.clear();
    let legal = enumerate_legal_actions_with_undo(&state, first_idx, &UndoStack::new());
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound)),
        "AnnounceEndOfRound should be available with empty deck"
    );
}

#[test]
fn announce_available_with_empty_deck_nonempty_hand() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    state.players[first_idx].deck.clear();
    // Hand is non-empty (default starting hand)
    assert!(!state.players[first_idx].hand.is_empty());

    let legal = enumerate_legal_actions_with_undo(&state, first_idx, &UndoStack::new());
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound)),
        "AnnounceEndOfRound available with empty deck + non-empty hand"
    );
}

#[test]
fn must_announce_when_hand_and_deck_empty() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    state.players[first_idx].hand.clear();
    state.players[first_idx].deck.clear();

    let legal = enumerate_legal_actions_with_undo(&state, first_idx, &UndoStack::new());
    // Should only have AnnounceEndOfRound (no other normal turn actions)
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound)),
        "Must have AnnounceEndOfRound when hand+deck empty"
    );
    // Should not have normal turn actions like card play, move, etc.
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { .. })),
        "Should not have card play when forced to announce"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::DeclareRest)),
        "Should not have DeclareRest when forced to announce"
    );
}

/// Helper: select tactics so both players are in PlayerTurns.
fn setup_player_turns(state: &mut GameState) {
    let mut undo = UndoStack::new();
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        state, &mut undo, p1_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_EARLY_BIRD) },
        epoch,
    ).unwrap();
    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        state, &mut undo, p0_idx,
        &LegalAction::SelectTactic { tactic_id: TacticId::from(TACTIC_PLANNING) },
        epoch,
    ).unwrap();
}

/// Helper: get the player index of whoever goes first in turn order.
fn first_player_idx(state: &GameState) -> usize {
    let first_id = &state.turn_order[0];
    state.players.iter().position(|p| &p.id == first_id).unwrap()
}

// =========================================================================
// Step 5: Flipped Round-Order Token Skips Turn
// =========================================================================

#[test]
fn flipped_token_auto_skips_turn_and_clears_flag() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    let second_idx = second_player_idx(&state);

    // Flip second player's round order token
    state.players[second_idx]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    // End first player's turn
    state.players[first_idx]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, first_idx,
        &LegalAction::EndTurn,
        epoch,
    ).unwrap();

    // Second player should have been skipped — turn goes back to first player
    let current_id = &state.turn_order[state.current_player_index as usize];
    assert_eq!(
        current_id.as_str(),
        state.players[first_idx].id.as_str(),
        "Flipped player should be skipped — turn wraps back to first player"
    );

    // Flag should be cleared
    assert!(
        !state.players[second_idx]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED),
        "ROUND_ORDER_TOKEN_FLIPPED should be cleared after skip"
    );
}

#[test]
fn flipped_token_expires_interactive_skills() {
    use mk_data::skills::{
        SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_BRAEVALAR_NATURES_VENGEANCE,
        SKILL_GOLDYX_SOURCE_OPENING, SKILL_KRANG_MANA_ENHANCEMENT, SKILL_TOVAK_MANA_OVERLOAD,
        SKILL_WOLFHAWK_WOLFS_HOWL,
    };
    use mk_types::modifier::*;

    // 3-player game so skipping player 1 advances to player 2 (not back to player 0),
    // letting us prove skip cleanup expires ONLY the skipped owner's placements.
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        mk_data::scenarios::first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    let mut undo = UndoStack::new();
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.current_player_index = 0;

    let first_idx = 0;
    let second_idx = 1;
    let first_id = state.players[first_idx].id.clone();
    let second_id = state.players[second_idx].id.clone();

    // Place center skills owned by first player — these MUST survive skipping second player.
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        first_idx,
        &SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        InteractiveSkillPayload::PrayerOfWeather,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        first_idx,
        &SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        InteractiveSkillPayload::NaturesVengeance,
    );

    // Place all 6 interactive skill payloads in center owned by the skipped second player.
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
        InteractiveSkillPayload::PrayerOfWeather,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN),
        InteractiveSkillPayload::RitualOfPain,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_BRAEVALAR_NATURES_VENGEANCE),
        InteractiveSkillPayload::NaturesVengeance,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_TOVAK_MANA_OVERLOAD),
        InteractiveSkillPayload::ManaOverload {
            marked_color: ManaColor::Red,
        },
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT),
        InteractiveSkillPayload::ManaEnhancement {
            marked_color: BasicManaColor::Blue,
        },
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
        InteractiveSkillPayload::SourceOpening,
    );
    crate::skills::skills_interactive::place_skill_in_center(
        &mut state,
        second_idx,
        &SkillId::from(SKILL_WOLFHAWK_WOLFS_HOWL),
        InteractiveSkillPayload::WolfsHowl,
    );
    // Also attach an unsettled Source Opening return for an unrelated player (third_id returning first_id)
    // and ensure second_id's placements expire without touching unrelated settlement tracking.
    let seeded_return = ReturnedSourceOpening {
        owner_id: first_id.clone(),
        returning_player_id: state.players[2].id.clone(),
        used_die_count_at_return: 0,
    };
    state
        .pending_source_opening_returns
        .push(seeded_return.clone());

    // Flip second player's token
    state.players[second_idx]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    // End first player's turn via enumerated EndTurn
    state.players[first_idx]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated_for(&mut state, &mut undo, first_idx, |a| {
        matches!(a, LegalAction::EndTurn)
    });

    assert_eq!(
        state.current_player_index, 2,
        "second player should be skipped so third player starts their turn"
    );

    // All 6 center placements owned by second player must be expired.
    assert!(
        !state
            .interactive_skill_center
            .iter()
            .any(|p| p.owner_id == second_id),
        "all interactive skill placements owned by skipped player should expire"
    );

    // First player's placements must survive skipping second player.
    let first_placements: Vec<_> = state
        .interactive_skill_center
        .iter()
        .filter(|p| p.owner_id == first_id)
        .collect();
    assert_eq!(
        first_placements.len(),
        2,
        "skipping second player must preserve first player's center placements"
    );
    assert!(first_placements
        .iter()
        .any(|p| p.payload == InteractiveSkillPayload::PrayerOfWeather));
    assert!(first_placements
        .iter()
        .any(|p| p.payload == InteractiveSkillPayload::NaturesVengeance));
    assert!(
        !state
            .active_modifiers
            .iter()
            .any(|m| matches!(m.scope, ModifierScope::OtherPlayers)),
        "co-op interactive skills must emit zero OtherPlayers modifiers"
    );

    // Skipping second_id's turn does not clobber unrelated pending Source Opening returns.
    assert_eq!(state.pending_source_opening_returns, vec![seeded_return]);
}

#[test]
fn coop_flipped_token_skip_returns_dice_and_expires_turn_modifiers() {
    use mk_data::cards::CARD_MANA_DRAW;
    use mk_types::ids::{ModifierId, SourceDieId};
    use mk_types::modifier::*;

    const DIE_USED: &str = "die_0";
    const DIE_MANA_DRAW: &str = "die_1";
    const DIE_STEAL: &str = "die_2";
    const DIE_P2_USED: &str = "die_3";
    const DIE_FREE: &str = "die_4";
    const MOD_P1_EXTRA: &str = "p1_extra_source_die";
    const MOD_P2_EXTRA: &str = "p2_extra_source_die";

    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        mk_data::scenarios::first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    let mut undo = UndoStack::new();
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Day;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.current_player_index = 0;

    let p1_id = state.players[1].id.clone();
    let p2_id = state.players[2].id.clone();

    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_USED),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: Some(p1_id.clone()),
        },
        SourceDie {
            id: SourceDieId::from(DIE_MANA_DRAW),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: Some(p1_id.clone()),
        },
        SourceDie {
            id: SourceDieId::from(DIE_STEAL),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: Some(p1_id.clone()),
        },
        SourceDie {
            id: SourceDieId::from(DIE_P2_USED),
            color: ManaColor::White,
            is_depleted: false,
            taken_by_player_id: Some(p2_id.clone()),
        },
        SourceDie {
            id: SourceDieId::from(DIE_FREE),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];

    // Player 1 holds a used die, a Mana Draw die, an unused Mana Steal die, and a Turn ExtraSourceDie.
    state.players[1].used_die_ids.push(SourceDieId::from(DIE_USED));
    state.players[1]
        .mana_draw_die_ids
        .push(SourceDieId::from(DIE_MANA_DRAW));
    state.players[1]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE | PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    state.players[1].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(DIE_STEAL),
        color: ManaColor::Green,
    });
    state.players[1].tactic_state.mana_steal_used_this_turn = false;
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_P1_EXTRA),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_DRAW),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        created_at_round: state.round,
        created_by_player_id: p1_id.clone(),
    });

    // Player 2 also holds a used die and a Turn ExtraSourceDie that must survive skipping Player 1.
    state.players[2]
        .used_die_ids
        .push(SourceDieId::from(DIE_P2_USED));
    state.players[2]
        .flags
        .insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_P2_EXTRA),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MANA_DRAW),
            player_id: p2_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::ExtraSourceDie,
        },
        created_at_round: state.round,
        created_by_player_id: p2_id.clone(),
    });

    // End Player 0's turn so advance_turn skips Player 1 and moves to Player 2.
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::EndTurn)
    });

    assert_eq!(state.current_player_index, 2);
    assert!(
        !state.players[1]
            .flags
            .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED)
    );
    assert!(state.players[1].used_die_ids.is_empty());
    assert!(state.players[1].mana_draw_die_ids.is_empty());
    assert!(
        !state.players[1]
            .flags
            .contains(PlayerFlags::USED_MANA_FROM_SOURCE)
    );

    // Used die returned & available in Source (taken_by_player_id cleared).
    let used_die = state
        .source
        .dice
        .iter()
        .find(|d| d.id.as_str() == DIE_USED)
        .unwrap();
    assert!(
        used_die.taken_by_player_id.is_none(),
        "skipped player's used die must clear taken_by_player_id"
    );
    assert!(crate::mana::is_in_source(&state, used_die));

    // Mana Draw die returned without reroll (color preserved, taken_by_player_id cleared).
    let draw_die = state
        .source
        .dice
        .iter()
        .find(|d| d.id.as_str() == DIE_MANA_DRAW)
        .unwrap();
    assert!(
        draw_die.taken_by_player_id.is_none(),
        "skipped player's Mana Draw die must clear taken_by_player_id"
    );
    assert_eq!(
        draw_die.color,
        ManaColor::Blue,
        "skipped player's Mana Draw die must keep its chosen color"
    );
    assert!(crate::mana::is_in_source(&state, draw_die));

    // Unused Mana Steal die stays reserved for Player 1.
    let steal_die = state
        .source
        .dice
        .iter()
        .find(|d| d.id.as_str() == DIE_STEAL)
        .unwrap();
    assert_eq!(steal_die.taken_by_player_id.as_ref(), Some(&p1_id));
    assert!(!crate::mana::is_in_source(&state, steal_die));
    assert!(state.players[1].tactic_state.stored_mana_die.is_some());

    // Player 1's Turn-duration ExtraSourceDie expired; allowance back to 1.
    assert_eq!(
        crate::mana::source_dice_allowance(&state, 1),
        1,
        "skipped player's Turn ExtraSourceDie modifier must expire"
    );

    // Player 2's held die and Turn-duration ExtraSourceDie remain untouched.
    let p2_die = state
        .source
        .dice
        .iter()
        .find(|d| d.id.as_str() == DIE_P2_USED)
        .unwrap();
    assert_eq!(p2_die.taken_by_player_id.as_ref(), Some(&p2_id));
    assert_eq!(crate::mana::source_dice_allowance(&state, 2), 2);
}

#[test]
fn coop_flipped_token_skip_returns_spent_mana_steal_and_expires_source_blocked() {
    use mk_data::skills::SKILL_TOVAK_WHO_NEEDS_MAGIC;
    use mk_types::ids::{ModifierId, SkillId, SourceDieId};
    use mk_types::modifier::*;

    const DIE_STEAL: &str = "die_0";
    const DIE_FREE: &str = "die_1";
    const MOD_P1_BLOCKED: &str = "p1_source_blocked";

    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    state.round_phase = RoundPhase::PlayerTurns;
    state.phase = GamePhase::Round;
    state.time_of_day = TimeOfDay::Day;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.current_player_index = 0;

    let p1_id = state.players[1].id.clone();

    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_STEAL),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: Some(p1_id.clone()),
        },
        SourceDie {
            id: SourceDieId::from(DIE_FREE),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];

    // Player 1 spent their Mana Steal die this turn, has Turn-scoped SourceBlocked,
    // and carries a Meditation hand-limit bonus that must survive a no-draw skip.
    state.players[1].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: SourceDieId::from(DIE_STEAL),
        color: ManaColor::Red,
    });
    state.players[1].tactic_state.mana_steal_used_this_turn = true;
    state.players[1].meditation_hand_limit_bonus = 2;
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from(MOD_P1_BLOCKED),
        source: ModifierSource::Skill {
            skill_id: SkillId::from(SKILL_TOVAK_WHO_NEEDS_MAGIC),
            player_id: p1_id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::SourceBlocked,
        },
        created_at_round: state.round,
        created_by_player_id: p1_id,
    });

    assert_eq!(crate::mana::source_dice_remaining(&state, 1), 0);

    // End Player 0's turn -> advance_turn skips Player 1 and wraps back to Player 0.
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::EndTurn)
    });

    assert_eq!(state.current_player_index, 0);
    assert!(state.players[1].tactic_state.stored_mana_die.is_none());
    assert!(!state.players[1].tactic_state.mana_steal_used_this_turn);
    let steal_die = state
        .source
        .dice
        .iter()
        .find(|d| d.id.as_str() == DIE_STEAL)
        .unwrap();
    assert!(
        steal_die.taken_by_player_id.is_none(),
        "spent Mana Steal die must be returned and cleared when player is skipped"
    );
    assert!(crate::mana::is_in_source(&state, steal_die));
    assert!(
        !crate::modifiers::is_rule_active(&state, 1, RuleOverride::SourceBlocked),
        "Turn-scoped SourceBlocked must expire when player is skipped"
    );
    assert_eq!(crate::mana::source_dice_remaining(&state, 1), 1);
    assert_eq!(
        state.players[1].meditation_hand_limit_bonus, 2,
        "skipped turn without draw must preserve meditation_hand_limit_bonus"
    );
}

#[test]
fn flipped_token_removes_from_final_turn_list() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    let second_idx = second_player_idx(&state);
    let first_id = state.players[first_idx].id.clone();
    let second_id = state.players[second_idx].id.clone();

    // Announce end of round, second player has final turn
    state.players[first_idx].deck.clear();
    state.end_of_round_announced_by = Some(first_id.clone());
    state.players_with_final_turn = vec![second_id.clone()];

    // Flip second player's token
    state.players[second_idx]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);

    // End first player's turn → second player should be skipped
    state.players[first_idx]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, first_idx,
        &LegalAction::EndTurn,
        epoch,
    ).unwrap();

    // Second player should have been removed from final turn list
    assert!(
        !state.players_with_final_turn.contains(&second_id),
        "Skipped player should be removed from final turn list"
    );
}

/// Helper: get the player index of whoever goes second in turn order.
fn second_player_idx(state: &GameState) -> usize {
    let second_id = &state.turn_order[1];
    state.players.iter().position(|p| &p.id == second_id).unwrap()
}

// =========================================================================
// Other Player's Keep Assault (Owner Absent)
// =========================================================================

use arrayvec::ArrayVec;
use mk_types::hex::HexCoord;

/// Helper: Set up a 2P game in PlayerTurns with player 0 at (0,0) and a
/// conquered Keep owned by player 1 at (1,0). No enemies pre-placed on Keep hex.
fn setup_other_player_keep(seed: u32) -> GameState {
    let mut state = crate::setup::create_two_player_game(seed, Hero::Arythea, Hero::Tovak);
    setup_player_turns(&mut state);

    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    let p1_id = state.players.iter().find(|p| p.id.as_str() == "player_1").unwrap().id.clone();

    // Ensure player 0 is the active player and has position (0,0)
    state.current_player_index = state.turn_order.iter().position(|id| id.as_str() == "player_0").unwrap() as u32;
    state.players[p0_idx].position = Some(HexCoord::new(0, 0));
    state.players[p0_idx].move_points = 10;

    // Place a conquered Keep owned by player 1 on hex (1,0)
    let keep_coord = HexCoord::new(1, 0);
    let hex = state.map.hexes.entry(keep_coord.key().to_string()).or_insert_with(|| HexState {
        coord: keep_coord,
        terrain: Terrain::Plains,
        tile_id: TileId::StartingA,
        site: None,
        enemies: ArrayVec::new(),
        rampaging_enemies: ArrayVec::new(),
        shield_tokens: Vec::new(),
        ruins_token: None,
    });
    hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: Some(p1_id.clone()),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.shield_tokens = vec![p1_id];
    hex.enemies.clear();

    state
}

#[test]
fn assault_other_player_keep_draws_grey_enemy() {
    let mut state = setup_other_player_keep(42);

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

    // Combat should be entered
    assert!(state.combat.is_some(), "Moving to other player's Keep should trigger combat");
    let combat = state.combat.as_ref().unwrap();
    assert_eq!(combat.combat_context, CombatContext::OtherPlayerFortifiedSite);
    assert_eq!(combat.enemies.len(), 1, "Should have exactly 1 grey enemy drawn");
    assert!(combat.is_at_fortified_site, "Combat should be fortified");
}

#[test]
fn assault_other_player_keep_rep_minus_1() {
    let mut state = setup_other_player_keep(42);
    let initial_rep = state.players[0].reputation;

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

    let p0_idx = state.players.iter().position(|p| p.id.as_str() == "player_0").unwrap();
    assert_eq!(
        state.players[p0_idx].reputation,
        initial_rep - 1,
        "Assault on other player's Keep should apply -1 reputation"
    );
}

#[test]
fn assault_other_player_keep_half_fame_on_victory() {
    let mut state = setup_other_player_keep(42);

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
    assert!(state.combat.is_some());

    // Get the enemy's fame value for verification
    let enemy_id = state.combat.as_ref().unwrap().enemies[0].enemy_id.clone();
    let enemy_def = mk_data::enemies::get_enemy(enemy_id.as_str()).unwrap();
    let full_fame = enemy_def.fame;

    // Simulate victory: mark all enemies as defeated and record fame
    let fame_before = state.players[0].fame;
    {
        let combat = state.combat.as_mut().unwrap();
        for enemy in &mut combat.enemies {
            enemy.is_defeated = true;
        }
        combat.fame_gained = full_fame;
    }
    state.players[0].fame += full_fame;

    // Call end_combat directly
    super::combat_end::end_combat(&mut state, 0);

    assert!(state.combat.is_none(), "Combat should have ended");

    // Fame should be half (rounded up)
    let expected_fame = (full_fame + 1) / 2;
    let actual_fame = state.players[0].fame - fame_before;
    assert_eq!(
        actual_fame, expected_fame,
        "Player should receive half fame (rounded up): full={}, expected={}, got={}",
        full_fame, expected_fame, actual_fame
    );
}

#[test]
fn assault_other_player_keep_shield_token_replaced() {
    let mut state = setup_other_player_keep(42);

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
    assert!(state.combat.is_some());

    // Simulate victory: mark all enemies as defeated
    {
        let combat = state.combat.as_mut().unwrap();
        for enemy in &mut combat.enemies {
            enemy.is_defeated = true;
        }
    }

    super::combat_end::end_combat(&mut state, 0);

    // Check shield tokens
    let hex = state.map.hexes.get(&HexCoord::new(1, 0).key()).unwrap();
    assert_eq!(hex.shield_tokens.len(), 1, "Should have exactly 1 shield token");
    assert_eq!(
        hex.shield_tokens[0].as_str(), "player_0",
        "Shield token should belong to attacker"
    );
}

#[test]
fn assault_other_player_keep_ownership_transferred() {
    let mut state = setup_other_player_keep(42);

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
    assert!(state.combat.is_some());

    // Simulate victory: mark all enemies as defeated
    {
        let combat = state.combat.as_mut().unwrap();
        for enemy in &mut combat.enemies {
            enemy.is_defeated = true;
        }
    }

    super::combat_end::end_combat(&mut state, 0);

    let hex = state.map.hexes.get(&HexCoord::new(1, 0).key()).unwrap();
    let site = hex.site.as_ref().unwrap();
    assert_eq!(
        site.owner.as_ref().unwrap().as_str(), "player_0",
        "Keep ownership should transfer to attacker"
    );
    assert!(site.is_conquered, "Keep should remain conquered");
}

#[test]
fn assault_own_keep_no_assault() {
    let mut state = setup_other_player_keep(42);

    // Change the Keep owner to player_0 (moving player)
    let p0_id = state.players.iter().find(|p| p.id.as_str() == "player_0").unwrap().id.clone();
    let hex = state.map.hexes.get_mut(&HexCoord::new(1, 0).key()).unwrap();
    hex.site.as_mut().unwrap().owner = Some(p0_id.clone());
    hex.shield_tokens = vec![p0_id];

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

    // No combat should trigger for own Keep
    assert!(state.combat.is_none(), "Moving to own conquered Keep should NOT trigger assault");
}

#[test]
fn assault_other_player_keep_retreat_discards_enemy() {
    let mut state = setup_other_player_keep(42);

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();
    assert!(state.combat.is_some());

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.discard_enemies_on_failure, "discard_enemies_on_failure should be set");

    // Verify grey enemy is on the hex
    let hex = state.map.hexes.get(&HexCoord::new(1, 0).key()).unwrap();
    assert_eq!(hex.enemies.len(), 1, "Hex should have the drawn grey enemy");
    assert_eq!(hex.enemies[0].color, EnemyColor::Gray);
}

#[test]
fn assault_other_player_keep_enemy_is_fortified() {
    let mut state = setup_other_player_keep(42);

    crate::movement::execute_move(&mut state, 0, HexCoord::new(1, 0)).unwrap();

    let combat = state.combat.as_ref().unwrap();
    assert!(combat.is_at_fortified_site, "Keep assault should be fortified");
    assert!(combat.assault_origin.is_some(), "Should have assault origin");
}

#[test]
fn pvp_blocked_when_owner_present() {
    let mut state = setup_other_player_keep(42);
    let target = HexCoord::new(1, 0);

    // Place player_1 (Keep owner) on the Keep hex
    let p1_idx = state.players.iter().position(|p| p.id.as_str() == "player_1").unwrap();
    state.players[p1_idx].position = Some(target);

    let start_pos = state.players[0].position;
    let start_move_points = state.players[0].move_points;
    let mut undo = UndoStack::new();
    undo.save(&state);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target)),
        "Move into owner-occupied Keep must not be enumerated while PvP is unsupported"
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target, cost: 2 },
        epoch,
    )
    .unwrap_err();
    assert!(matches!(err, ApplyError::InternalError(_)));
    assert_eq!(state.players[0].position, start_pos);
    assert_eq!(state.players[0].move_points, start_move_points);
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(undo.depth(), 1);
    assert!(!undo.is_checkpoint_active());

    let result = crate::movement::execute_move(&mut state, 0, target);
    assert!(
        matches!(
            result,
            Err(crate::movement::MoveError::PvpKeepBlocked(
                mk_types::enums::PvpBlockReason::PvpDisabledByScenario
            ))
        ),
        "Should return PvpKeepBlocked(PvpDisabledByScenario) when PvP is disabled and Keep owner is present"
    );
    assert_eq!(state.players[0].position, start_pos);
    assert_eq!(state.players[0].move_points, start_move_points);

    // Enabling PvP allows moving onto the owner-occupied Keep and immediately starts PvP
    // without drawing grey garrison tokens.
    state.scenario_config.pvp_enabled = true;
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target: t, .. } if *t == target)));
    let epoch = state.action_epoch;
    let res = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move { target, cost: 2 },
        epoch,
    )
    .unwrap();
    assert!(state.combat.is_none());
    let pvp = state.pvp_combat.as_ref().expect("PvP should start on owner-occupied Keep entry");
    assert_eq!(pvp.aggressor_id.as_str(), "player_0");
    assert_eq!(pvp.defender_id.as_str(), "player_1");
    assert!(pvp.is_at_fortified_site);
    assert_eq!(pvp.aggressor_origin, start_pos);
    assert_eq!(pvp.phase, mk_types::enums::PvpCombatPhase::DefenderAttendance);
    assert_eq!(state.players[0].move_points, 0);
    assert_eq!(state.players[0].reputation, -1);
    assert!(state.map.hexes[&target.key()].enemies.is_empty());
    assert!(undo.is_checkpoint_active());
    assert!(res.events.iter().any(|e| matches!(
        e,
        GameEvent::PvpCombatStarted { aggressor_id, defender_id, is_at_fortified_site: true, .. }
            if aggressor_id.as_str() == "player_0" && defender_id.as_str() == "player_1"
    )));
}

// =========================================================================
// Step 4: ForfeitTurn
// =========================================================================

#[test]
fn must_forfeit_when_round_announced_by_other_and_no_cards() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    let first_id = state.players[first_idx].id.clone();
    let second_idx = second_player_idx(&state);

    // Player 1 (first) announces end of round
    state.players[first_idx].deck.clear();
    state.end_of_round_announced_by = Some(first_id.clone());
    state.players_with_final_turn = vec![state.players[second_idx].id.clone()];

    // Switch to player 2's turn — empty hand+deck
    state.current_player_index = state.turn_order.iter().position(|id| *id == state.players[second_idx].id).unwrap() as u32;
    state.players[second_idx].hand.clear();
    state.players[second_idx].deck.clear();

    let legal = enumerate_legal_actions_with_undo(&state, second_idx, &UndoStack::new());
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::ForfeitTurn)),
        "Must have ForfeitTurn when round announced by other + no cards"
    );
    // Should not have normal turn options
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::PlayCardBasic { .. })),
        "Should not have card play when forfeiting"
    );
    assert!(
        !legal.actions.iter().any(|a| matches!(a, LegalAction::AnnounceEndOfRound)),
        "Should not have AnnounceEndOfRound when round already announced"
    );
}

#[test]
fn forfeit_advances_turn() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    let first_id = state.players[first_idx].id.clone();
    let second_idx = second_player_idx(&state);

    // First player announces end of round
    state.players[first_idx].deck.clear();
    state.end_of_round_announced_by = Some(first_id);
    state.players_with_final_turn = vec![state.players[second_idx].id.clone()];

    // Switch to second player's turn, empty hand+deck
    state.current_player_index = state.turn_order.iter().position(|id| *id == state.players[second_idx].id).unwrap() as u32;
    state.players[second_idx].hand.clear();
    state.players[second_idx].deck.clear();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, second_idx,
        &LegalAction::ForfeitTurn,
        epoch,
    ).unwrap();

    // Forfeiting should have ended the round (since second player was the only one in final turn list)
    // The round should have ended (check round advanced or game ended)
    // After forfeit, player is removed from final turn list
    assert!(state.players_with_final_turn.is_empty() || state.end_of_round_announced_by.is_none());
}

#[test]
fn forfeit_does_not_create_pending_state() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    let first_id = state.players[first_idx].id.clone();
    let second_idx = second_player_idx(&state);
    let second_id = state.players[second_idx].id.clone();

    // First player announces. Add both to final turn list so round doesn't end immediately.
    state.players[first_idx].deck.clear();
    state.end_of_round_announced_by = Some(first_id.clone());
    state.players_with_final_turn = vec![first_id, second_id.clone()];

    // Switch to second player's turn, empty hand+deck
    state.current_player_index = state.turn_order.iter().position(|id| *id == second_id).unwrap() as u32;
    state.players[second_idx].hand.clear();
    state.players[second_idx].deck.clear();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, second_idx,
        &LegalAction::ForfeitTurn,
        epoch,
    ).unwrap();

    // After forfeit, the player should have no pending state (no mine crystal, no glade, etc.)
    assert!(
        state.players[second_idx].pending.active.is_none(),
        "Forfeit should not create any pending state"
    );
}

#[test]
fn forfeit_removes_from_final_turn_list() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut undo = UndoStack::new();
    setup_player_turns(&mut state);

    let first_idx = first_player_idx(&state);
    let first_id = state.players[first_idx].id.clone();
    let second_idx = second_player_idx(&state);
    let second_id = state.players[second_idx].id.clone();

    // First player announces. Add BOTH players to final turn list so round doesn't end immediately.
    state.players[first_idx].deck.clear();
    state.end_of_round_announced_by = Some(first_id.clone());
    state.players_with_final_turn = vec![first_id.clone(), second_id.clone()];

    // Switch to second player's turn (forfeit)
    state.current_player_index = state.turn_order.iter().position(|id| *id == second_id).unwrap() as u32;
    state.players[second_idx].hand.clear();
    state.players[second_idx].deck.clear();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, second_idx,
        &LegalAction::ForfeitTurn,
        epoch,
    ).unwrap();

    // Second player should have been removed from final turn list
    assert!(
        !state.players_with_final_turn.contains(&second_id),
        "Forfeiting player should be removed from final turn list"
    );
}

#[test]
fn faq_s16_three_player_step8_and_multi_skip_clears_flags_skills_and_modifiers() {
    use mk_data::cards::CARD_MARCH;
    use mk_data::enemies::ENEMY_GUARDSMEN;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER;
    use mk_types::ids::{EnemyTokenId, ModifierId};
    use mk_types::modifier::*;

    const MOD_P0_UNTIL: &str = "s16_p0_until_next_turn";
    const MOD_P2_UNTIL: &str = "s16_p2_until_next_turn";

    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        mk_data::scenarios::first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    state.scenario_config.cities_can_be_entered = true;
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    let p2_id = state.players[2].id.clone();
    state.turn_order = vec![p0_id.clone(), p1_id.clone(), p2_id.clone()];
    state.current_player_index = 1;

    // Place a 3-enemy city at (2, 0) and place all 3 players adjacent to it.
    let city_pos = HexCoord::new(2, 0);
    let mut enemies = arrayvec::ArrayVec::new();
    for n in 1..=3 {
        enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, n)),
            color: EnemyColor::Gray,
            is_revealed: true,
        });
    }
    state.map.hexes.insert(
        city_pos.key(),
        HexState {
            coord: city_pos,
            terrain: Terrain::Plains,
            tile_id: TileId::Core5GreenCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Green),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    let neighbors = [
        HexCoord::new(1, 0),
        HexCoord::new(2, -1),
        HexCoord::new(3, -1),
    ];
    for (idx, pos) in neighbors.iter().enumerate() {
        state.players[idx].position = Some(*pos);
        state.players[idx].hand = vec![CardId::from(CARD_MARCH); 2];
        state.players[idx].deck = vec![CardId::from(CARD_MARCH); 6];
    }

    // Seed interactive skill placements and UntilNextTurn modifiers on both invitees (p0 and p2).
    for (idx, mod_id) in [(0usize, MOD_P0_UNTIL), (2usize, MOD_P2_UNTIL)] {
        let pid = state.players[idx].id.clone();
        crate::skills::skills_interactive::place_skill_in_center(
            &mut state,
            idx,
            &SkillId::from(SKILL_NOROWAS_PRAYER_OF_WEATHER),
            InteractiveSkillPayload::PrayerOfWeather,
        );
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(mod_id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::UntilNextTurn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::MoveCardsInCombat,
            },
            created_at_round: state.round,
            created_by_player_id: pid,
        });
    }

    // Proposer p1 initiates cooperative assault with both p0 and p2.
    crate::cooperative_assault::apply_propose(&mut state, 1, city_pos, &[0, 2], &[(1, 1), (0, 1), (2, 1)])
        .unwrap();
    crate::cooperative_assault::apply_respond(&mut state, 0, true).unwrap();
    crate::cooperative_assault::apply_respond(&mut state, 2, true).unwrap();

    // Sequential combat in cyclic Round Order: p1 -> p2 -> p0.
    let mut undo = UndoStack::new();
    for participant_idx in [1usize, 2, 0] {
        assert_eq!(
            crate::cooperative_assault::active_cooperative_participant_idx(&state),
            Some(participant_idx)
        );
        state.players[participant_idx].move_points = 2;
        apply_enumerated_for(&mut state, &mut undo, participant_idx, |a| {
            matches!(a, LegalAction::Move { target, cost: 2 } if *target == city_pos)
        });
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            for enemy in &mut combat.enemies {
                enemy.is_defeated = true;
            }
        }
        apply_enumerated_for(&mut state, &mut undo, participant_idx, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
    }

    // Step 8 runs in cyclic Round Order: p1 -> p2 -> p0.
    for participant_idx in [1usize, 2, 0] {
        assert_eq!(
            crate::cooperative_assault::cooperative_end_turn_participant(&state),
            Some(participant_idx)
        );
        apply_enumerated_for(&mut state, &mut undo, participant_idx, |a| {
            matches!(a, LegalAction::EndTurn)
        });
    }

    // After Step 8: p2 and p0 were both skipped in Round Order, their flags/skills/UntilNextTurn
    // modifiers cleared, and turn returned cleanly to p1 (index 1).
    assert!(state.pending_cooperative_assault_end_turn.is_none());
    assert_eq!(state.current_player_index, 1);
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(!state.players[2]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(state.interactive_skill_center.is_empty());
    assert!(!state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_P0_UNTIL));
    assert!(!state.active_modifiers.iter().any(|m| m.id.as_str() == MOD_P2_UNTIL));

    // Next normal turn for p1 advances cleanly to p2 without double-skipping!
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::EndTurn)
    });
    assert_eq!(state.current_player_index, 2);
}

#[test]
fn faq_s17_cooperative_city_conquest_skips_flipped_final_turns() {
    use mk_data::cards::CARD_MARCH;
    use mk_data::enemies::ENEMY_GUARDSMEN;
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_types::ids::EnemyTokenId;

    // 3P game where p0 proposes with p1 (flipped), leaving p2 unflipped.
    // Conquering the sole city sets final_turns_remaining = Some(3).
    // After Step 8 (p0 -> p1), advance_turn decrements 3 -> 2 (p0), skips p1 (2 -> 1),
    // and grants ONLY p2 their final turn (ending game when p2 finishes).
    let mut cfg = mk_data::scenarios::first_reconnaissance_2p();
    cfg.end_trigger = ScenarioEndTrigger::CityConquered;
    cfg.city_tile_count = 1;
    cfg.cities_can_be_entered = true;
    let mut state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FIRST_RECONNAISSANCE_3P,
    );
    state.phase = GamePhase::Round;
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
    state.current_player_index = 0;

    let city_pos = HexCoord::new(2, 0);
    let mut enemies = arrayvec::ArrayVec::new();
    for n in 1..=2 {
        enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_GUARDSMEN, n)),
            color: EnemyColor::Gray,
            is_revealed: true,
        });
    }
    state.map.hexes.insert(
        city_pos.key(),
        HexState {
            coord: city_pos,
            terrain: Terrain::Plains,
            tile_id: TileId::Core5GreenCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Green),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies,
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.players[1].position = Some(HexCoord::new(2, -1));
    state.players[2].position = Some(HexCoord::new(0, 0));
    for p in &mut state.players {
        p.hand = vec![CardId::from(CARD_MARCH); 2];
        p.deck = vec![CardId::from(CARD_MARCH); 6];
    }

    crate::cooperative_assault::apply_propose(&mut state, 0, city_pos, &[1], &[(0, 1), (1, 1)])
        .unwrap();
    crate::cooperative_assault::apply_respond(&mut state, 1, true).unwrap();

    let mut undo = UndoStack::new();
    for participant_idx in [0usize, 1] {
        state.players[participant_idx].move_points = 2;
        apply_enumerated_for(&mut state, &mut undo, participant_idx, |a| {
            matches!(a, LegalAction::Move { target, cost: 2 } if *target == city_pos)
        });
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Attack;
            for enemy in &mut combat.enemies {
                enemy.is_defeated = true;
            }
        }
        apply_enumerated_for(&mut state, &mut undo, participant_idx, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
    }

    assert!(state.scenario_end_triggered);
    // Conquering turn + 1 final turn per player = 3 + 1 = 4.
    assert_eq!(state.final_turns_remaining, Some(4));
    assert!(!state.game_ended);

    // Both participants complete Step 8 before final_turns_remaining counts down.
    apply_enumerated_for(&mut state, &mut undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert_eq!(state.final_turns_remaining, Some(4));
    assert_eq!(
        crate::cooperative_assault::cooperative_end_turn_participant(&state),
        Some(1)
    );

    apply_enumerated_for(&mut state, &mut undo, 1, |a| matches!(a, LegalAction::EndTurn));
    assert!(!state.game_ended);
    assert_eq!(state.current_player_index, 2);
    assert_eq!(
        state.final_turns_remaining,
        Some(2),
        "p0's conquering turn (4->3) and p1's skipped final turn (3->2) must both count down final_turns_remaining"
    );

    // p2 takes their final turn (2->1) -> advances to p0's final turn.
    state.players[2]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated_for(&mut state, &mut undo, 2, |a| matches!(a, LegalAction::EndTurn));
    assert!(!state.game_ended);
    assert_eq!(state.current_player_index, 0);
    assert_eq!(state.final_turns_remaining, Some(1));

    // p0 takes their final turn (1->0) -> game ends immediately (p1 does not get a turn after p0).
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    apply_enumerated_for(&mut state, &mut undo, 0, |a| matches!(a, LegalAction::EndTurn));
    assert!(state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(0));
}

fn select_tactics_for_all_players(
    state: &mut GameState,
    undo: &mut UndoStack,
    tactics: &[&str],
) {
    assert_eq!(tactics.len(), state.players.len());
    for &tactic_id in tactics {
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let selector_id = state
            .current_tactic_selector
            .clone()
            .expect("expected active tactic selector");
        let selector_idx = state
            .players
            .iter()
            .position(|p| p.id == selector_id)
            .expect("selector must exist in players");
        let epoch = state.action_epoch;
        apply_legal_action(
            state,
            undo,
            selector_idx,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(tactic_id),
            },
            epoch,
        )
        .unwrap();
    }
}

fn make_coop_test_config(
    tactic_removal_mode: TacticRemovalMode,
    dummy_tactic_order: DummyTacticOrder,
    use_coop_scoring: bool,
) -> ScenarioConfig {
    use mk_types::scoring::{
        AchievementMode, AchievementsConfig, BaseScoreMode, ScenarioScoringConfig,
    };
    let mut cfg = mk_data::scenarios::full_conquest_4p();
    cfg.pvp_enabled = false;
    cfg.tactic_removal_mode = tactic_removal_mode;
    cfg.dummy_tactic_order = dummy_tactic_order;
    cfg.scoring_config = use_coop_scoring.then(|| ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::LowestFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::CoopBestOnly,
            overrides: std::collections::BTreeMap::new(),
        },
        modules: vec![],
    });
    cfg
}

#[test]
fn four_player_cooperative_preserves_all_tactics_across_three_rounds() {
    use mk_data::scenarios::SCENARIO_FULL_CONQUEST_4P;
    use mk_data::tactics::{
        TACTIC_FROM_THE_DUSK, TACTIC_GREAT_START, TACTIC_LONG_NIGHT, TACTIC_MANA_SEARCH,
        TACTIC_MIDNIGHT_MEDITATION,
    };

    let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
    let configs = [
        make_coop_test_config(
            TacticRemovalMode::VoteOne,
            DummyTacticOrder::BeforeHumans,
            true,
        ),
        make_coop_test_config(
            TacticRemovalMode::RemoveOne,
            DummyTacticOrder::BeforeHumans,
            false,
        ),
        make_coop_test_config(
            TacticRemovalMode::AllUsed,
            DummyTacticOrder::None,
            true,
        ),
    ];

    let day_picks = [
        TACTIC_EARLY_BIRD,
        TACTIC_PLANNING,
        TACTIC_GREAT_START,
        TACTIC_THE_RIGHT_MOMENT,
    ];
    let night_picks = [
        TACTIC_FROM_THE_DUSK,
        TACTIC_LONG_NIGHT,
        TACTIC_MANA_SEARCH,
        TACTIC_MIDNIGHT_MEDITATION,
    ];

    for cfg in configs {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &four_heroes,
            cfg,
            SCENARIO_FULL_CONQUEST_4P,
        );
        let mut undo = UndoStack::new();

        assert_eq!(
            state.scenario_config.tactic_removal_mode,
            TacticRemovalMode::None
        );

        // Round 1 (Day 1) -> Round 2 (Night 1) -> Round 3 (Day 2)
        for (expected_round, expected_time, picks) in [
            (1, TimeOfDay::Day, day_picks),
            (2, TimeOfDay::Night, night_picks),
            (3, TimeOfDay::Day, day_picks),
        ] {
            assert_eq!(state.round, expected_round);
            assert_eq!(state.time_of_day, expected_time);
            assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
            assert_eq!(state.available_tactics.len(), 6);
            assert!(state.removed_tactics.is_empty());

            select_tactics_for_all_players(&mut state, &mut undo, &picks);

            assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
            assert!(state.current_tactic_selector.is_none());
            assert_eq!(state.available_tactics.len(), 2);
            assert!(state.removed_tactics.is_empty());

            if expected_round < 3 {
                crate::end_turn::end_round(&mut state);
            }
        }
    }
}

#[test]
fn three_player_cooperative_preserves_vote_one_mode() {
    use mk_data::scenarios::SCENARIO_FULL_CONQUEST_3P;

    let cfg = make_coop_test_config(
        TacticRemovalMode::VoteOne,
        DummyTacticOrder::BeforeHumans,
        true,
    );
    let state = crate::setup::create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        cfg,
        SCENARIO_FULL_CONQUEST_3P,
    );

    assert_eq!(
        state.scenario_config.tactic_removal_mode,
        TacticRemovalMode::VoteOne
    );
}

#[test]
fn four_player_competitive_removes_tactic_on_selection() {
    use mk_data::scenarios::{SCENARIO_BLITZ_CONQUEST_4P, SCENARIO_FULL_CONQUEST_4P};
    use mk_data::tactics::TACTIC_GREAT_START;
    use mk_types::scoring::{
        AchievementMode, AchievementsConfig, BaseScoreMode, ScenarioScoringConfig,
    };

    let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

    // Built-in 4p competitive scenarios retain their default mode (None).
    let full = crate::setup::create_multiplayer_game(
        42,
        &four_heroes,
        mk_data::scenarios::full_conquest_4p(),
        SCENARIO_FULL_CONQUEST_4P,
    );
    assert_eq!(
        full.scenario_config.tactic_removal_mode,
        TacticRemovalMode::None
    );

    let blitz = crate::setup::create_multiplayer_game(
        42,
        &four_heroes,
        mk_data::scenarios::blitz_conquest_4p(),
        SCENARIO_BLITZ_CONQUEST_4P,
    );
    assert_eq!(
        blitz.scenario_config.tactic_removal_mode,
        TacticRemovalMode::None
    );

    // Custom 4p competitive scenario requesting RemoveOne must preserve RemoveOne
    // and remove 1 unclaimed tactic after all 4 players select.
    let mut comp_cfg = mk_data::scenarios::full_conquest_4p();
    comp_cfg.pvp_enabled = true;
    comp_cfg.tactic_removal_mode = TacticRemovalMode::RemoveOne;
    comp_cfg.scoring_config = Some(ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        },
        modules: vec![],
    });

    let mut state = crate::setup::create_multiplayer_game(
        42,
        &four_heroes,
        comp_cfg,
        SCENARIO_FULL_CONQUEST_4P,
    );
    let mut undo = UndoStack::new();

    assert_eq!(
        state.scenario_config.tactic_removal_mode,
        TacticRemovalMode::RemoveOne
    );

    select_tactics_for_all_players(
        &mut state,
        &mut undo,
        &[
            TACTIC_EARLY_BIRD,
            TACTIC_PLANNING,
            TACTIC_GREAT_START,
            TACTIC_THE_RIGHT_MOMENT,
        ],
    );

    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.removed_tactics.len(), 1);
    assert_eq!(state.available_tactics.len(), 1);
}

// =============================================================================
// Full Cooperation (#462)
// =============================================================================

fn create_full_coop_2p(seed: u32) -> GameState {
    let mut state = crate::setup::create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        mk_data::scenarios::full_cooperation_2p(),
        mk_data::scenarios::SCENARIO_FULL_COOPERATION_2P,
    );
    crate::setup::place_initial_tiles(&mut state);
    state
}

#[test]
fn full_cooperation_setup_starting_b_removals_dummy_and_city_levels() {
    use mk_data::offers::COMPETITIVE_SPELL_IDS;
    use mk_data::scenarios::{
        full_cooperation_3p, SCENARIO_FULL_COOPERATION_3P,
    };

    let state_2p = create_full_coop_2p(42);
    // StartingB + 3 initial countryside tiles (NE, E, SE)
    assert_eq!(state_2p.map.tiles[0].tile_id, TileId::StartingB);
    assert_eq!(state_2p.map.tiles.len(), 4);
    assert_eq!(state_2p.map.hexes.len(), 28);

    // Dummy active with distinct unused hero
    let dummy = state_2p.dummy_player.as_ref().expect("2p coop must spawn dummy");
    assert_ne!(dummy.hero, Hero::Arythea);
    assert_ne!(dummy.hero, Hero::Tovak);
    assert!(state_2p
        .turn_order
        .iter()
        .any(|id| crate::dummy_player::is_dummy_player(id.as_str())));

    // BeforeHumans: Dummy already picked a Round 1 tactic before humans choose
    let dummy_r1 = state_2p
        .dummy_player_tactic
        .as_ref()
        .expect("dummy must pick tactic before humans in Round 1");
    assert_eq!(state_2p.available_tactics.len(), 5);
    assert!(!state_2p.available_tactics.contains(dummy_r1));

    // All 4 competitive spells removed
    for card in state_2p
        .decks
        .spell_deck
        .iter()
        .chain(state_2p.offers.spells.iter())
    {
        assert!(
            !COMPETITIVE_SPELL_IDS.contains(&card.as_str()),
            "competitive spell {} must be removed",
            card.as_str()
        );
    }

    // Interactive skills removed from each player's remaining skill deck
    for player in &state_2p.players {
        assert!(
            player
                .remaining_hero_skills
                .iter()
                .all(|s| !mk_data::skills::is_interactive_skill(s.as_str())),
            "interactive skills must be removed for {}",
            player.id.as_str()
        );
    }

    // 3p Wolfhawk has 1 interactive skill (wolfs_howl) removed; dummy distinct from all 3 humans
    let mut cfg_3p = full_cooperation_3p();
    cfg_3p.enabled_expansions = vec![mk_types::scoring::ExpansionId::LostLegion];
    let state_3p = crate::setup::create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak, Hero::Wolfhawk],
        cfg_3p,
        SCENARIO_FULL_COOPERATION_3P,
    );
    let wolfhawk = &state_3p.players[2];
    assert_eq!(wolfhawk.hero, Hero::Wolfhawk);
    let expected_wolfhawk_count = mk_data::skills::get_hero_skill_ids(Hero::Wolfhawk)
        .iter()
        .filter(|id| !mk_data::skills::is_interactive_skill(id))
        .count();
    assert_eq!(wolfhawk.remaining_hero_skills.len(), expected_wolfhawk_count);
    assert!(wolfhawk
        .remaining_hero_skills
        .iter()
        .all(|s| !mk_data::skills::is_interactive_skill(s.as_str())));
    let dummy_3p = state_3p.dummy_player.as_ref().expect("3p coop must spawn dummy");
    assert!(!matches!(
        dummy_3p.hero,
        Hero::Arythea | Hero::Tovak | Hero::Wolfhawk
    ));

    // City levels follow reveal order [5, 5, 8] (2p) and [5, 5, 5, 11] (3p)
    // regardless of which city tile is revealed last.
    let mut city_test_2p = create_full_coop_2p(7);
    let city_tiles = [
        TileId::Core8RedCity,
        TileId::Core6BlueCity,
        TileId::Core5GreenCity,
    ];
    for (i, &tile_id) in city_tiles.iter().enumerate() {
        let center = HexCoord::new(10 + i as i32 * 5, 0);
        let hexes = mk_data::tiles::get_tile_hexes(tile_id).unwrap();
        crate::movement::register_revealed_cities(&mut city_test_2p, tile_id, center, hexes, 0);
    }
    let levels_2p: Vec<u32> = city_tiles
        .iter()
        .enumerate()
        .map(|(i, _)| crate::movement::city_level_at(&city_test_2p, HexCoord::new(10 + i as i32 * 5, 0)))
        .collect();
    assert_eq!(levels_2p, vec![5, 5, 8]);

    let mut city_test_3p = crate::setup::create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        full_cooperation_3p(),
        SCENARIO_FULL_COOPERATION_3P,
    );
    let city_tiles_3p = [
        TileId::Core7WhiteCity,
        TileId::Core5GreenCity,
        TileId::Core6BlueCity,
        TileId::Core8RedCity,
    ];
    for (i, &tile_id) in city_tiles_3p.iter().enumerate() {
        let center = HexCoord::new(10 + i as i32 * 5, 0);
        let hexes = mk_data::tiles::get_tile_hexes(tile_id).unwrap();
        crate::movement::register_revealed_cities(&mut city_test_3p, tile_id, center, hexes, 0);
    }
    let levels_3p: Vec<u32> = city_tiles_3p
        .iter()
        .enumerate()
        .map(|(i, _)| crate::movement::city_level_at(&city_test_3p, HexCoord::new(10 + i as i32 * 5, 0)))
        .collect();
    assert_eq!(levels_3p, vec![5, 5, 5, 11]);
}

#[test]
fn full_cooperation_dummy_first_turn_auto_executes_when_lowest_tactic() {
    use mk_data::tactics::TACTIC_GREAT_START;

    let mut state = create_full_coop_2p(42);
    // Force Dummy to hold Early Bird (#1) so it acts before both humans.
    state.dummy_player_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.available_tactics = vec![
        TacticId::from(TACTIC_PLANNING),
        TacticId::from(TACTIC_GREAT_START),
        TacticId::from(TACTIC_THE_RIGHT_MOMENT),
    ];
    let dummy_deck_before = state.dummy_player.as_ref().unwrap().deck.len();
    let mut undo = UndoStack::new();

    // Tactic selector order is reversed in multiplayer (player_1 picks first, then player_0).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_GREAT_START),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: TacticId::from(TACTIC_PLANNING),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.turn_order[0].as_str(), crate::dummy_player::DUMMY_PLAYER_ID);
    assert_eq!(state.turn_order[1].as_str(), "player_0");
    // Dummy already auto-executed its first turn upon entering PlayerTurns!
    assert!(
        state.dummy_player.as_ref().unwrap().deck.len() < dummy_deck_before,
        "Dummy should have flipped cards on its leading turn"
    );
    assert_eq!(state.current_player_index, 1);
    assert_eq!(
        crate::legal_actions::active_player_id(&state).map(|id| id.as_str()),
        Some("player_0")
    );
}

#[test]
fn full_cooperation_dummy_empty_deck_does_not_overwrite_human_eor_announcement() {
    let mut state = create_full_coop_2p(42);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![
        PlayerId::from("player_0"),
        PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
        PlayerId::from("player_1"),
    ];
    state.current_player_index = 0;
    state.players[0].deck.clear();
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    // Empty Dummy deck and advance precomputed_turns so Dummy's next turn announces End of Round.
    let dummy = state.dummy_player.as_mut().unwrap();
    dummy.deck.clear();
    dummy.current_turn_index = dummy.precomputed_turns.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AnnounceEndOfRound, epoch).unwrap();
    assert_eq!(
        state.end_of_round_announced_by.as_ref().map(|id| id.as_str()),
        Some("player_0")
    );
    assert_eq!(state.players_with_final_turn, vec![PlayerId::from("player_1")]);

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    // Dummy ran and had an empty deck, but must NOT overwrite announcer or final turns.
    assert_eq!(
        state.end_of_round_announced_by.as_ref().map(|id| id.as_str()),
        Some("player_0")
    );
    assert_eq!(state.players_with_final_turn, vec![PlayerId::from("player_1")]);
    assert_eq!(
        crate::legal_actions::active_player_id(&state).map(|id| id.as_str()),
        Some("player_1")
    );
}

#[test]
fn full_cooperation_vote_one_rounds_1_to_4_and_skips_round_5() {
    let mut state = create_full_coop_2p(42);
    let mut undo = UndoStack::new();

    for round in 1..=4u32 {
        assert_eq!(state.round, round);
        let dummy_tactic = state
            .dummy_player_tactic
            .clone()
            .expect("BeforeHumans must set dummy tactic each round");
        assert!(!state.available_tactics.contains(&dummy_tactic));

        // Pick tactics for both humans directly from currently available tactics.
        let p0_tactic = state.available_tactics[0].clone();
        let p1_tactic = state.available_tactics[1].clone();
        state.players[0].selected_tactic = Some(p0_tactic.clone());
        state.players[1].selected_tactic = Some(p1_tactic.clone());
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![
            PlayerId::from("player_0"),
            PlayerId::from("player_1"),
            PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
        ];
        state.current_player_index = 0;

        // End round cleanly via human 0 announcing EoR and human 1 finishing final turn.
        state.end_of_round_announced_by = Some(PlayerId::from("player_0"));
        state.players_with_final_turn = vec![PlayerId::from("player_0")];
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.round_phase, RoundPhase::TacticRemoval);
        assert_eq!(
            crate::legal_actions::turn_owner_player_id(&state).map(|id| id.as_str()),
            Some("player_0")
        );
        // Non-host player 1 has no legal actions during TacticRemoval.
        assert!(crate::legal_actions::enumerate_legal_actions(&state, 1)
            .actions
            .is_empty());

        let legal_p0 = crate::legal_actions::enumerate_legal_actions(&state, 0);
        let removable: Vec<TacticId> = legal_p0
            .actions
            .iter()
            .filter_map(|a| match a {
                LegalAction::RemoveTactic { tactic_id } => Some(tactic_id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(removable.len(), legal_p0.actions.len());
        assert!(removable.contains(&p0_tactic));
        assert!(removable.contains(&p1_tactic));
        assert!(!removable.contains(&dummy_tactic));

        // Remove p0's tactic -> appended to removed_tactics, advances to round+1 BeforeHumans.
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::RemoveTactic {
                tactic_id: p0_tactic.clone(),
            },
            epoch,
        )
        .unwrap();

        assert!(state.removed_tactics.contains(&p0_tactic));
        assert_eq!(state.round, round + 1);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        assert!(state.dummy_player_tactic.is_some());
        assert!(!state.available_tactics.contains(&p0_tactic));
        assert!(!state
            .available_tactics
            .contains(state.dummy_player_tactic.as_ref().unwrap()));
    }

    // Round 5 (total_rounds - 1): skips TacticRemoval completely -> straight to Round 6!
    assert_eq!(state.round, 5);
    state.players[0].selected_tactic = Some(state.available_tactics[0].clone());
    state.players[1].selected_tactic = Some(state.available_tactics[1].clone());
    state.round_phase = RoundPhase::PlayerTurns;
    state.end_of_round_announced_by = Some(PlayerId::from("player_0"));
    state.players_with_final_turn = vec![PlayerId::from("player_0")];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.round, 6);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
}

#[test]
fn more_players_round_1_and_round_2_source_dice_and_unit_offer_counts() {
    use mk_data::scenarios::{
        blitz_conquest_5p, full_conquest_5p, full_cooperation_4p, SCENARIO_BLITZ_CONQUEST_5P,
        SCENARIO_FULL_CONQUEST_5P, SCENARIO_FULL_COOPERATION_4P,
    };

    let five_heroes = [
        Hero::Arythea,
        Hero::Tovak,
        Hero::Goldyx,
        Hero::Norowas,
        Hero::Wolfhawk,
    ];
    let four_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

    let cases: [(&str, ScenarioConfig, &[Hero], usize, usize); 3] = [
        (SCENARIO_FULL_CONQUEST_5P, full_conquest_5p(), &five_heroes, 7, 7),
        (SCENARIO_BLITZ_CONQUEST_5P, blitz_conquest_5p(), &five_heroes, 8, 8),
        (SCENARIO_FULL_COOPERATION_4P, full_cooperation_4p(), &four_heroes, 6, 6),
    ];

    const PLAYER_0_ID: &str = "player_0";
    for (scenario_id, config, heroes, expected_dice, expected_units) in cases {
        let mut state = crate::setup::create_multiplayer_game(42, heroes, config, scenario_id);
        crate::setup::place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();

        assert_eq!(
            state.source.dice.len(),
            expected_dice,
            "{scenario_id} Round 1 source dice count mismatch"
        );
        assert_eq!(
            state.offers.units.len(),
            expected_units,
            "{scenario_id} Round 1 unit offer count mismatch"
        );

        // Advance cleanly through Round 1 into Round 2.
        for (idx, player) in state.players.iter_mut().enumerate() {
            player.selected_tactic = Some(state.available_tactics[idx].clone());
        }
        state.round_phase = RoundPhase::PlayerTurns;
        state.current_player_index = 0;
        state.end_of_round_announced_by = Some(PlayerId::from(PLAYER_0_ID));
        state.players_with_final_turn = vec![PlayerId::from(PLAYER_0_ID)];
        state.players[0]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

        assert_eq!(state.round, 2, "{scenario_id} should advance to Round 2");
        assert_eq!(
            state.source.dice.len(),
            expected_dice,
            "{scenario_id} Round 2 source dice count mismatch"
        );
        assert_eq!(
            state.offers.units.len(),
            expected_units,
            "{scenario_id} Round 2 unit offer count mismatch"
        );
    }
}

#[test]
fn full_cooperation_4p_six_rounds_preserve_all_six_tactics() {
    use mk_data::scenarios::{full_cooperation_4p, SCENARIO_FULL_COOPERATION_4P};

    const PLAYER_0_ID: &str = "player_0";
    let humans = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
    let mut state = crate::setup::create_multiplayer_game(
        101,
        &humans,
        full_cooperation_4p(),
        SCENARIO_FULL_COOPERATION_4P,
    );
    crate::setup::place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();

    assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::None);
    assert_eq!(state.dummy_player.as_ref().unwrap().hero, Hero::Wolfhawk);

    for round in 1..=6u32 {
        assert_eq!(state.round, round);
        assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        let dummy_tactic = state
            .dummy_player_tactic
            .clone()
            .expect("BeforeHumans must assign Dummy a tactic each round");
        // Dummy picked 1 of 6 tactics; all 5 remaining must be available with zero removed.
        assert_eq!(state.removed_tactics.len(), 0, "round {round} must not remove tactics");
        assert_eq!(
            state.available_tactics.len(),
            5,
            "round {round} must preserve all 6 tactics (1 dummy + 5 available)"
        );
        assert!(!state.available_tactics.contains(&dummy_tactic));

        // All 4 humans select distinct tactics from the remaining 5 via the real pipeline.
        let picked: Vec<String> = state
            .available_tactics
            .iter()
            .take(4)
            .map(|t| t.as_str().to_string())
            .collect();
        let picked_refs: Vec<&str> = picked.iter().map(String::as_str).collect();
        select_tactics_for_all_players(&mut state, &mut undo, &picked_refs);
        assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

        if round < 6 {
            // Force EoR via player_0 announcing and finishing final turn -> must skip TacticRemoval.
            let p0_pos = state
                .turn_order
                .iter()
                .position(|id| id.as_str() == PLAYER_0_ID)
                .unwrap();
            state.current_player_index = p0_pos as u32;
            state.end_of_round_announced_by = Some(PlayerId::from(PLAYER_0_ID));
            state.players_with_final_turn = vec![PlayerId::from(PLAYER_0_ID)];
            state.players[0]
                .flags
                .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
            assert_eq!(state.round, round + 1);
            assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
        }
    }
}

#[test]
fn full_cooperation_team_rules_ally_keep_and_hex_sharing() {
    let mut state = create_full_coop_2p(42);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![
        PlayerId::from("player_0"),
        PlayerId::from("player_1"),
        PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
    ];
    state.current_player_index = 0;

    let origin = HexCoord::new(0, 0);
    let ally_keep = HexCoord::new(1, 0);
    let own_keep_a = HexCoord::new(5, 0);
    let own_keep_b = HexCoord::new(6, 0);
    let plain_hex = HexCoord::new(0, 1);

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // Ensure target hexes exist as plains
    for coord in [ally_keep, own_keep_a, own_keep_b, plain_hex] {
        state
            .map
            .hexes
            .entry(coord.key())
            .or_insert_with(|| HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::StartingB,
                site: None,
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            })
            .terrain = Terrain::Plains;
    }

    // Set up ally's empty conquered Keep
    if let Some(hex) = state.map.hexes.get_mut(&ally_keep.key()) {
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(p1_id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.shield_tokens = vec![p1_id.clone()];
        hex.enemies.clear();
        hex.rampaging_enemies.clear();
    }

    // Player 0 moves onto empty ally Keep: NO assault, NO rep penalty, CAN recruit.
    state.players[0].position = Some(origin);
    state.players[0].move_points = 5;
    state.players[1].position = Some(HexCoord::new(-1, 0));
    let initial_rep = state.players[0].reputation;
    crate::movement::execute_move(&mut state, 0, ally_keep).unwrap();
    assert!(state.combat.is_none(), "coop must not assault allied Keep");
    assert_eq!(state.players[0].reputation, initial_rep);

    let keep_site = state.map.hexes.get(&ally_keep.key()).unwrap().site.as_ref().unwrap();
    assert!(crate::commerce::site_accessible_for_recruitment(keep_site, &p0_id, true));

    // Hand limit bonus on ally Keep = K (Keeps owned by active player themselves):
    // 0 when player_0 owns none, 2 when player_0 owns two elsewhere.
    assert_eq!(crate::end_turn::count_adjacent_site_hand_bonus(&state, 0), 0);
    for coord in [own_keep_a, own_keep_b] {
        let hex = state.map.hexes.get_mut(&coord.key()).unwrap();
        hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: Some(p0_id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        hex.shield_tokens = vec![p0_id.clone()];
    }
    assert_eq!(crate::end_turn::count_adjacent_site_hand_bonus(&state, 0), 2);

    // Sharing a Portal is allowed for ending turn (no Forced Withdrawal, no Wound).
    state.players[0].position = Some(origin);
    state.players[1].position = Some(origin);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    assert!(!crate::movement::needs_forced_withdrawal_from_ally(&state, 0));
    assert!(crate::legal_actions::enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::EndTurn));

    // Sharing a non-City, non-Portal hex triggers Forced Withdrawal on EndTurn (never blocks).
    if let Some(hex) = state.map.hexes.get_mut(&plain_hex.key()) {
        hex.site = None;
    }
    state.players[0].position = Some(plain_hex);
    state.players[1].position = Some(plain_hex);
    assert!(crate::movement::needs_forced_withdrawal_from_ally(&state, 0));
    assert!(crate::legal_actions::enumerate_legal_actions(&state, 0)
        .actions
        .contains(&LegalAction::EndTurn));

    // Sharing a conquered City IS allowed for ending turn (no Forced Withdrawal).
    if let Some(hex) = state.map.hexes.get_mut(&plain_hex.key()) {
        hex.site = Some(Site {
            site_type: SiteType::City,
            owner: Some(p0_id),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        });
    }
    assert!(!crate::movement::needs_forced_withdrawal_from_ally(&state, 0));
}

#[test]
fn full_cooperation_forced_withdrawal_prevents_soft_lock_on_assault_retreat_and_zero_move() {
    // Path A: failed assault withdraws onto ally-occupied non-City/non-Portal hex with
    // move_points == 0, HAS_COMBATTED_THIS_TURN set, and empty undo stack.
    let mut state_a = create_full_coop_2p(42);
    state_a.round_phase = RoundPhase::PlayerTurns;
    state_a.turn_order = vec![
        PlayerId::from("player_0"),
        PlayerId::from("player_1"),
        PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
    ];
    state_a.current_player_index = 0;

    let ally_hex = HexCoord::new(1, 0);
    let safe_hex = HexCoord::new(0, 0);
    state_a.players[0].position = Some(ally_hex);
    state_a.players[1].position = Some(ally_hex);
    state_a.players[0].move_points = 0;
    state_a.players[0].flags.insert(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::HAS_COMBATTED_THIS_TURN
            | PlayerFlags::HAS_MOVED_THIS_TURN,
    );
    let wounds_before = state_a.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    let undo_a = UndoStack::new();
    assert!(!undo_a.can_undo());
    let legal_a = crate::legal_actions::enumerate_legal_actions_with_undo(&state_a, 0, &undo_a);
    assert!(legal_a.actions.contains(&LegalAction::EndTurn));

    let mut undo_a_mut = undo_a;
    let epoch = state_a.action_epoch;
    apply_legal_action(&mut state_a, &mut undo_a_mut, 0, &LegalAction::EndTurn, epoch).unwrap();
    let withdrawn_pos = state_a.players[0].position.expect("player must remain on map");
    assert_ne!(withdrawn_pos, ally_hex, "player must withdraw off ally hex");
    assert_eq!(withdrawn_pos.distance(ally_hex), 1);
    assert_eq!(state_a.players[1].position, Some(ally_hex), "ally stays put");
    // Forced Withdrawal adds 1 Wound per step backtracked (checked before card draw / EoR;
    // player_0 still owns at least wounds_before + 1 wounds across all zones).
    let wounds_after = state_a.players[0]
        .hand
        .iter()
        .chain(state_a.players[0].discard.iter())
        .chain(state_a.players[0].deck.iter())
        .filter(|c| c.as_str() == mk_data::cards::CARD_WOUND)
        .count();
    assert_eq!(wounds_after, wounds_before + 1);

    // Path B: normal move ends on ally hex with move_points == 0 after checkpoint clears undo.
    let mut state_b = create_full_coop_2p(7);
    state_b.round_phase = RoundPhase::PlayerTurns;
    state_b.turn_order = vec![
        PlayerId::from("player_0"),
        PlayerId::from("player_1"),
        PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
    ];
    state_b.current_player_index = 0;
    state_b.players[0].position = Some(safe_hex);
    state_b.players[1].position = Some(ally_hex);
    state_b.players[0].move_points = 0;
    state_b.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state_b.players[0].position = Some(ally_hex);
    let mut undo_b = UndoStack::new();
    undo_b.set_checkpoint();
    let legal_b = crate::legal_actions::enumerate_legal_actions_with_undo(&state_b, 0, &undo_b);
    assert!(legal_b.actions.contains(&LegalAction::EndTurn));
    let epoch_b = state_b.action_epoch;
    apply_legal_action(&mut state_b, &mut undo_b, 0, &LegalAction::EndTurn, epoch_b).unwrap();
    let pos_b = state_b.players[0].position.expect("player must remain on map");
    assert_ne!(pos_b, ally_hex);
    assert_eq!(state_b.players[1].position, Some(ally_hex));
    assert_eq!(
        crate::legal_actions::active_player_id(&state_b).map(|id| id.as_str()),
        Some("player_1")
    );
}

#[test]
fn full_cooperation_final_turns_skips_dummy_and_gives_both_humans_one_last_turn() {
    let mut state = create_full_coop_2p(42);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![
        PlayerId::from("player_0"),
        PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
        PlayerId::from("player_1"),
    ];
    state.current_player_index = 0;
    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(state.players.len() as u32 + 1); // 3
    let dummy_deck_before = state.dummy_player.as_ref().unwrap().deck.len();

    let mut undo = UndoStack::new();

    // 1. Conqueror (player_0) finishes conquering turn -> 2 remaining, Dummy skipped -> player_1.
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(!state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(2));
    assert_eq!(state.dummy_player.as_ref().unwrap().deck.len(), dummy_deck_before);
    assert_eq!(
        crate::legal_actions::active_player_id(&state).map(|id| id.as_str()),
        Some("player_1")
    );

    // 2. Ally (player_1) takes 1 final turn -> 1 remaining -> back to player_0.
    state.players[1]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();
    assert!(!state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(1));
    assert_eq!(
        crate::legal_actions::active_player_id(&state).map(|id| id.as_str()),
        Some("player_0")
    );

    // 3. Conqueror (player_0) takes 1 final turn -> game ends!
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.game_ended);
    assert_eq!(state.dummy_player.as_ref().unwrap().deck.len(), dummy_deck_before);
}

#[test]
fn full_cooperation_scoring_coop_best_only_city_leader_and_timeout() {
    use mk_types::scoring::AchievementCategory;

    let mut state = create_full_coop_2p(42);
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();

    // Base score: LowestFame (10 vs 40 -> 10)
    state.players[0].fame = 10;
    state.players[1].fame = 40;

    // Clear decks so achievements are deterministic:
    // p0: 1 spell (+2 knowledge), 2 wounds (-4 beating)
    // p1: 1 artifact (+2 loot), 0 wounds (0 beating)
    state.players[0].hand = vec![
        CardId::from(mk_data::cards::CARD_WOUND),
        CardId::from(mk_data::cards::CARD_WOUND),
        CardId::from(mk_data::cards::CARD_FIREBALL),
    ];
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0].play_area.clear();
    state.players[1].hand = vec![CardId::from(mk_data::cards::CARD_GOLDEN_GRAIL)];
    state.players[1].deck.clear();
    state.players[1].discard.clear();
    state.players[1].play_area.clear();

    // Add 1 conquered city with shields [p0, p0, p1] -> ONLY p0 leads!
    let c1 = HexCoord::new(10, 0);
    state.map.hexes.insert(
        c1.key(),
        HexState {
            coord: c1,
            terrain: Terrain::Plains,
            tile_id: TileId::Core6BlueCity,
            site: Some(Site {
                site_type: SiteType::City,
                owner: Some(p0_id.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: vec![p0_id.clone(), p0_id.clone(), p1_id.clone()],
        },
    );

    // Timeout at Round 6 with 1/3 cities conquered -> objective_completed = Some(false)
    state.round = 6;
    state.end_of_round_announced_by = None;
    let res_fail = crate::scoring::calculate_final_scores(&state);
    assert_eq!(res_fail.objective_completed, Some(false));
    assert!(!res_fail.is_tied, "coop team score must never be marked tied");
    assert_eq!(res_fail.player_results[0].base_score, 10);
    assert_eq!(res_fail.player_results[1].base_score, 10);
    assert_eq!(
        res_fail.player_results[0].total_score,
        res_fail.player_results[1].total_score
    );

    let ach = res_fail.player_results[0].achievements.as_ref().unwrap();
    for cat in &ach.category_scores {
        assert_eq!(cat.title_bonus, 0, "no titles in coop");
        assert!(!cat.has_title, "no titles in coop");
        match cat.category {
            AchievementCategory::GreatestKnowledge => assert_eq!(cat.base_points, 2),
            AchievementCategory::GreatestLoot => assert_eq!(cat.base_points, 2),
            // Rulebook: -2 per wound (no -3 title penalty in coop)
            AchievementCategory::GreatestBeating => assert_eq!(cat.base_points, -4),
            _ => assert_eq!(cat.base_points, 0),
        }
    }
    // 1 conquered city = +10; p1 does NOT lead any city so NO +10 bonus; NO +15; NO time bonuses.
    assert_eq!(res_fail.player_results[0].module_results[0].points, 10);
    assert_eq!(res_fail.player_results[0].module_results[1].points, 0);
    // base 10 + ach (2 + 2 - 4 = 0) + modules (10 + 0) = 20
    assert_eq!(res_fail.player_results[0].total_score, 20);

    // Conquering all 3 cities with p1 leading c2 -> +10*3 + 15 + 10 = 55, plus time efficiency!
    let c2 = HexCoord::new(15, 0);
    let c3 = HexCoord::new(20, 0);
    for (coord, leader) in [(c2, &p1_id), (c3, &p0_id)] {
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core8RedCity,
                site: Some(Site {
                    site_type: SiteType::City,
                    owner: Some(leader.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::Red),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: vec![leader.clone()],
            },
        );
    }
    state.round = 4; // 2 early rounds -> +60
    let dummy_cards = state.dummy_player.as_ref().unwrap().deck.len() as i32;
    let res_win = crate::scoring::calculate_final_scores(&state);
    assert_eq!(res_win.objective_completed, Some(true));
    assert!(!res_win.is_tied);
    assert_eq!(res_win.player_results[0].module_results[0].points, 55);
    assert_eq!(
        res_win.player_results[0].module_results[1].points,
        60 + dummy_cards + 5
    );
}

