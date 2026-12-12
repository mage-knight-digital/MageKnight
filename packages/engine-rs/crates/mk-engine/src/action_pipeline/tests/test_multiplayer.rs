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
    // Also attach an unsettled Source Opening return owned by first_id (returned by second_id)
    // and ensure second_id's placements expire without touching first_id's settlement tracking.
    let seeded_return = ReturnedSourceOpening {
        owner_id: first_id.clone(),
        returning_player_id: second_id.clone(),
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

    // All 6 center placements and OtherPlayers modifiers owned by second player must be expired.
    assert!(
        !state
            .interactive_skill_center
            .iter()
            .any(|p| p.owner_id == second_id),
        "all interactive skill placements owned by skipped player should expire"
    );
    let has_second_skill_mod = state.active_modifiers.iter().any(|m| {
        matches!(
            &m.source,
            ModifierSource::Skill { player_id, .. }
            if *player_id == second_id
        ) && matches!(m.scope, ModifierScope::OtherPlayers)
    });
    assert!(
        !has_second_skill_mod,
        "Interactive skill OtherPlayers modifiers should be expired when turn is skipped"
    );

    // First player's placements and OtherPlayers modifier must survive skipping second player.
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
        state.active_modifiers.iter().any(|m| {
            matches!(
                &m.source,
                ModifierSource::Skill { player_id, .. } if *player_id == first_id
            ) && matches!(m.scope, ModifierScope::OtherPlayers)
                && matches!(m.effect, ModifierEffect::NaturesVengeanceAttackBonus { amount: 1 })
        }),
        "skipping second player must preserve first player's OtherPlayers modifier"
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
        crate::mana::source_dice_allowance(&state, 1, false),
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
    assert_eq!(crate::mana::source_dice_allowance(&state, 2, false), 2);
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

    assert_eq!(crate::mana::source_dice_remaining(&state, 1, false), 0);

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
    assert_eq!(crate::mana::source_dice_remaining(&state, 1, false), 1);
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
    assert_eq!(combat.combat_context, CombatContext::OtherPlayerKeep);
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
        matches!(result, Err(crate::movement::MoveError::PvPNotSupported)),
        "Should return PvPNotSupported when Keep owner is present on hex"
    );
    assert_eq!(state.players[0].position, start_pos);
    assert_eq!(state.players[0].move_points, start_move_points);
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

    // Win combat cleanly via pipeline.
    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        for enemy in &mut combat.enemies {
            enemy.is_defeated = true;
        }
    }
    let mut undo = UndoStack::new();
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::EndCombatPhase)
    });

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

    {
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        for enemy in &mut combat.enemies {
            enemy.is_defeated = true;
        }
    }
    let mut undo = UndoStack::new();
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::EndCombatPhase)
    });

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

