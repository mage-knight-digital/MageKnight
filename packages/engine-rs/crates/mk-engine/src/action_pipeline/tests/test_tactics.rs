use super::*;
use mk_data::cards::{
    CARD_CONCENTRATION, CARD_CRYSTALLIZE, CARD_DETERMINATION, CARD_IMPROVISATION, CARD_MARCH,
    CARD_PROMISE, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS, CARD_THREATEN, CARD_TRANQUILITY,
    CARD_WOUND,
};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::tactics::{
    TACTIC_EARLY_BIRD, TACTIC_FROM_THE_DUSK, TACTIC_GREAT_START, TACTIC_LONG_NIGHT,
    TACTIC_MANA_SEARCH, TACTIC_MANA_STEAL, TACTIC_MIDNIGHT_MEDITATION, TACTIC_PLANNING,
    TACTIC_PREPARATION, TACTIC_RETHINK, TACTIC_SPARING_POWER, TACTIC_THE_RIGHT_MOMENT,
};

// =========================================================================
// Tactic effects — integration tests
// =========================================================================

#[test]
fn select_great_start_draws_two_cards() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let initial_hand = state.players[0].hand.len();
    let initial_deck = state.players[0].deck.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_GREAT_START),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), initial_hand + 2);
    assert_eq!(state.players[0].deck.len(), initial_deck - 2);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
}

#[test]
fn select_great_start_empty_deck_draws_nothing() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].deck.clear();
    let initial_hand = state.players[0].hand.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_GREAT_START),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), initial_hand);
}

#[test]
fn select_rethink_creates_pending() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.has_active());
    match &state.players[0].pending.active {
        Some(ActivePending::SubsetSelection(ss)) => {
            assert_eq!(ss.kind, mk_types::pending::SubsetSelectionKind::Rethink);
            assert_eq!(ss.max_selections, 3);
            assert_eq!(ss.min_selections, 0);
            assert!(ss.selected.is_empty());
        }
        other => panic!("Expected SubsetSelection, got {:?}", other),
    }
}

#[test]
fn rethink_resolution_swaps_cards() {
    let mut state = create_solo_game(42, Hero::Arythea);
    // Set up known hand
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
    ];
    state.players[0].deck = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_CONCENTRATION),
    ];
    state.players[0].discard.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Select rethink
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    // Resolve: select indices 0 and 2 (march and rage), then confirm
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 0 }, epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 2 }, epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch,
    ).unwrap();

    // Should still have 3 cards in hand (stamina stayed + 2 drawn)
    assert_eq!(state.players[0].hand.len(), 3);
    // Pending should be cleared
    assert!(!state.players[0].pending.has_active());
    // march and rage were removed; stamina should still be there
    assert!(state.players[0].hand.contains(&CardId::from(CARD_STAMINA)));
}

#[test]
fn rethink_empty_set_keeps_hand_unchanged() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    let hand_before = state.players[0].hand.clone();

    // Confirm immediately (empty selection)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch,
    ).unwrap();

    // No cards swapped, hand unchanged
    assert_eq!(state.players[0].hand, hand_before);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn select_mana_steal_creates_pending() {
    let mut state = create_solo_game(42, Hero::Arythea);
    // Ensure at least one basic die is available
    assert!(state.source.dice.iter().any(|d| !d.is_depleted && d.taken_by_player_id.is_none() && d.color.is_basic()));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_MANA_STEAL),
        },
        epoch,
    )
    .unwrap();

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::ManaSteal))
    ));
}

#[test]
fn mana_steal_resolution_marks_die() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Select mana_steal
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_MANA_STEAL),
        },
        epoch,
    )
    .unwrap();

    // Find first available basic die index
    let die_idx = state
        .source
        .dice
        .iter()
        .position(|d| !d.is_depleted && d.taken_by_player_id.is_none() && d.color.is_basic())
        .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::ManaSteal { die_index: die_idx },
        },
        epoch,
    )
    .unwrap();

    // Die should be marked as taken
    assert!(state.source.dice[die_idx].taken_by_player_id.is_some());
    // Stored mana die should be set
    assert!(state.players[0].tactic_state.stored_mana_die.is_some());
    // Pending cleared
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn mana_steal_die_counts_as_mana_source_for_card_playability() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let undo = UndoStack::new();

    // Advance past tactics selection to player turns
    state.round_phase = RoundPhase::PlayerTurns;

    // Clear all mana tokens and crystals so the only mana source is the stolen die
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();

    // Ensure march (green-powered, GainMove) is in hand
    let march_id = CardId::from(CARD_MARCH);
    if !state.players[0].hand.iter().any(|c| *c == march_id) {
        state.players[0].hand.push(march_id.clone());
    }

    // Find a die, set it to green, and steal it
    let die_idx = state
        .source
        .dice
        .iter()
        .position(|d| !d.is_depleted && d.taken_by_player_id.is_none())
        .unwrap();
    state.source.dice[die_idx].color = ManaColor::Green;
    state.source.dice[die_idx].taken_by_player_id =
        Some(state.players[0].id.clone());
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: state.source.dice[die_idx].id.clone(),
        color: ManaColor::Green,
    });

    // Deplete all other dice so stolen die is the only source
    for (i, die) in state.source.dice.iter_mut().enumerate() {
        if i != die_idx {
            die.is_depleted = true;
        }
    }

    let action_set = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_powered_march = action_set.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardPowered { card_id, .. } if *card_id == march_id
    ));
    assert!(
        has_powered_march,
        "Stolen green die should make PlayCardPowered available for march",
    );
}

#[test]
fn mana_steal_die_can_pay_for_a_card() {
    let mut state = create_solo_game(42, Hero::Arythea);

    // Clear all mana tokens and crystals
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Crystals::default();

    // Find a red die and steal it
    let die_idx = state
        .source
        .dice
        .iter()
        .position(|d| !d.is_depleted && d.color == ManaColor::Red && d.taken_by_player_id.is_none())
        .or_else(|| {
            // If no red die available, make one
            state.source.dice.iter().position(|d| !d.is_depleted && d.taken_by_player_id.is_none())
        })
        .unwrap();

    state.source.dice[die_idx].color = ManaColor::Red;
    state.source.dice[die_idx].taken_by_player_id = Some(state.players[0].id.clone());
    state.players[0].tactic_state.stored_mana_die = Some(StoredManaDie {
        die_id: state.source.dice[die_idx].id.clone(),
        color: ManaColor::Red,
    });

    // Deplete all other dice
    for (i, die) in state.source.dice.iter_mut().enumerate() {
        if i != die_idx {
            die.is_depleted = true;
        }
    }

    let has_die_source = crate::card_payment::payments(
        &state,
        0,
        crate::card_payment::CardManaCost::Color(BasicManaColor::Red),
    ).any(|payment| matches!(
        payment.colored_source(),
        mk_types::pending::CardManaSource::Spend(source) if source.source_type == ManaSourceType::Die
    ));
    assert!(has_die_source, "the stolen mana die should be available as a payment");
}

#[test]
fn select_preparation_creates_pending_with_deck_snapshot() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let deck_len = state.players[0].deck.len();
    assert!(deck_len > 0);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_PREPARATION),
        },
        epoch,
    )
    .unwrap();

    match &state.players[0].pending.active {
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation { deck_snapshot })) => {
            assert_eq!(deck_snapshot.len(), deck_len);
        }
        other => panic!("Expected Preparation pending, got {:?}", other),
    }
}

#[test]
fn preparation_resolution_moves_card_to_hand() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_PREPARATION),
        },
        epoch,
    )
    .unwrap();

    // Get the first card from the deck snapshot
    let target_card = match &state.players[0].pending.active {
        Some(ActivePending::TacticDecision(PendingTacticDecision::Preparation { deck_snapshot })) => {
            deck_snapshot[0].clone()
        }
        _ => panic!("Expected Preparation pending"),
    };

    let initial_hand = state.players[0].hand.len();
    let initial_deck = state.players[0].deck.len();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::Preparation { deck_card_index: 0 },
        },
        epoch,
    )
    .unwrap();

    // Card moved from deck to hand
    assert_eq!(state.players[0].hand.len(), initial_hand + 1);
    assert_eq!(state.players[0].deck.len(), initial_deck - 1);
    assert!(state.players[0].hand.contains(&target_card));
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn activate_the_right_moment_sets_extra_turn() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_THE_RIGHT_MOMENT));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateTactic,
        epoch,
    )
    .unwrap();

    assert!(state.players[0].tactic_state.extra_turn_pending);
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
}

#[test]
fn activate_long_night_moves_discard_to_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_LONG_NIGHT));
    state.players[0].deck.clear();
    state.players[0].discard = vec![
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_CONCENTRATION),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateTactic,
        epoch,
    )
    .unwrap();

    // 3 cards moved from discard to deck
    assert_eq!(state.players[0].deck.len(), 3);
    assert_eq!(state.players[0].discard.len(), 1);
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
}

#[test]
fn activate_midnight_meditation_creates_pending() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_STAMINA, CARD_RAGE]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateTactic,
        epoch,
    )
    .unwrap();

    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    match &state.players[0].pending.active {
        Some(ActivePending::SubsetSelection(ss)) => {
            assert_eq!(ss.kind, mk_types::pending::SubsetSelectionKind::MidnightMeditation);
            assert_eq!(ss.max_selections, 3);
            assert_eq!(ss.min_selections, 0);
            assert!(ss.selected.is_empty());
        }
        other => panic!("Expected SubsetSelection, got {:?}", other),
    }
}

#[test]
fn midnight_meditation_resolution_swaps_cards() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_STAMINA, CARD_RAGE]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_CONCENTRATION)];
    state.players[0].discard.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Activate
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateTactic,
        epoch,
    )
    .unwrap();

    // Resolve: select indices 0 and 1, then confirm
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 0 }, epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch,
    ).unwrap();

    // 3 cards: rage (kept) + 2 drawn
    assert_eq!(state.players[0].hand.len(), 3);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn mana_search_single_die_via_subset() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));

    let mut undo = UndoStack::new();

    // Initiate
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch, epoch).unwrap();
    assert!(state.players[0].pending.has_active());

    // Select first die, then confirm
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();

    assert!(state.players[0].tactic_state.mana_search_used_this_turn);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn mana_search_two_dice_auto_confirm() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));

    let available_count = state
        .source
        .dice
        .iter()
        .filter(|d| d.taken_by_player_id.is_none())
        .count();
    assert!(available_count >= 2, "Need at least 2 available dice");

    let mut undo = UndoStack::new();

    // Initiate
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch, epoch).unwrap();

    // Select two dice — should auto-confirm at max (2)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();

    assert!(state.players[0].tactic_state.mana_search_used_this_turn);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn sparing_power_stash_moves_deck_top_to_storage() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_SPARING_POWER));
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_CONCENTRATION)];
    state.players[0].flags.insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::SparingPower,
    ));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerStash,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].tactic_state.sparing_power_stored.len(), 1);
    assert_eq!(
        state.players[0].tactic_state.sparing_power_stored[0],
        CardId::from(CARD_SWIFTNESS)
    );
    assert_eq!(state.players[0].deck.len(), 1);
    assert!(!state.players[0].pending.has_active());
    assert!(!state.players[0].flags.contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));
}

#[test]
fn sparing_power_take_moves_stored_to_hand() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_SPARING_POWER));
    state.players[0].tactic_state.sparing_power_stored = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_CONCENTRATION),
    ];
    state.players[0].flags.insert(PlayerFlags::BEFORE_TURN_TACTIC_PENDING);
    state.players[0].pending.active = Some(ActivePending::TacticDecision(
        PendingTacticDecision::SparingPower,
    ));

    let initial_hand = state.players[0].hand.len();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::SparingPowerTake,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), initial_hand + 2);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_SWIFTNESS)));
    assert!(state.players[0].hand.contains(&CardId::from(CARD_CONCENTRATION)));
    assert!(state.players[0].tactic_state.sparing_power_stored.is_empty());
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert!(!state.players[0].flags.contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));
}

#[test]
fn turn_order_sorted_by_tactic_number() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Select tactic — solo has human + dummy in turn_order
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_PLANNING),
        },
        epoch,
    )
    .unwrap();

    // Turn order has 2 entries: human + dummy
    assert_eq!(state.turn_order.len(), 2);
    // Dummy also selected a tactic
    assert!(state.dummy_player_tactic.is_some());
    // current_player_index should point to the human's position
    let human_id = state.players[0].id.clone();
    assert_eq!(state.turn_order[state.current_player_index as usize], human_id);
}

#[test]
fn rethink_pending_enumeration() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Select rethink (max_selections will be min(3, 2) = 2)
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    // Enumerate legal actions — should see SubsetSelect per hand card + SubsetConfirm
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let selects: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::SubsetSelect { .. }))
        .collect();
    let confirms: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::SubsetConfirm))
        .collect();

    // 2 hand cards → 2 SubsetSelect + 1 SubsetConfirm (min_selections=0)
    assert_eq!(selects.len(), 2);
    assert_eq!(confirms.len(), 1);
}

#[test]
fn mana_steal_pending_enumeration() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_MANA_STEAL),
        },
        epoch,
    )
    .unwrap();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let tactic_decisions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveTacticDecision { .. }))
        .collect();

    // Each available basic die → one action
    let available_basic = state
        .source
        .dice
        .iter()
        .filter(|d| !d.is_depleted && d.taken_by_player_id.is_none() && d.color.is_basic())
        .count();
    assert_eq!(tactic_decisions.len(), available_basic);
    assert!(available_basic > 0);
}

#[test]
fn activate_tactic_enumerated_for_trm() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_THE_RIGHT_MOMENT));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        legal.actions.contains(&LegalAction::ActivateTactic),
        "ActivateTactic should be available for The Right Moment"
    );
}

#[test]
fn activate_tactic_not_enumerated_after_flip() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.players[0].flags.insert(PlayerFlags::TACTIC_FLIPPED);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "ActivateTactic should NOT be available after flip"
    );
}

#[test]
fn mana_search_enumerated_for_mana_search_tactic() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        legal.actions.contains(&LegalAction::InitiateManaSearch),
        "Should have InitiateManaSearch for mana_search tactic"
    );
}

#[test]
fn mana_search_not_enumerated_after_use() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
    state.players[0].tactic_state.mana_search_used_this_turn = true;

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::InitiateManaSearch),
        "Should NOT have InitiateManaSearch after use"
    );
}

#[test]
fn activate_trm_during_combat() {
    let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_THE_RIGHT_MOMENT));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        legal.actions.contains(&LegalAction::ActivateTactic),
        "The Right Moment should be available during combat"
    );
}

#[test]
fn long_night_enumerated_when_deck_empty() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_LONG_NIGHT));
    state.players[0].deck.clear();
    state.players[0].discard = vec![CardId::from(CARD_STAMINA)];

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        legal.actions.contains(&LegalAction::ActivateTactic),
        "Long Night should be available when deck empty and discard not empty"
    );
}

#[test]
fn long_night_not_enumerated_when_deck_not_empty() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_LONG_NIGHT));
    // deck is not empty (default from setup)
    state.players[0].discard = vec![CardId::from(CARD_STAMINA)];

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "Long Night should NOT be available when deck not empty"
    );
}

// =========================================================================
// Tactic validation — enumeration gates
// =========================================================================

#[test]
fn tactic_selection_not_enumerated_during_player_turns() {
    let state = setup_playing_game(vec![CARD_MARCH]);
    // Already in PlayerTurns phase
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    let select_tactics: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::SelectTactic { .. }))
        .collect();
    assert!(
        select_tactics.is_empty(),
        "SelectTactic should NOT appear during PlayerTurns phase"
    );
}

#[test]
fn normal_actions_not_enumerated_during_tactics_phase() {
    let state = create_solo_game(42, Hero::Arythea);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    // Should only have SelectTactic actions
    for action in &legal.actions {
        assert!(
            matches!(action, LegalAction::SelectTactic { .. }),
            "Only SelectTactic should appear during TacticsSelection, got {:?}",
            action
        );
    }
    assert!(!legal.actions.is_empty(), "Should have at least one tactic to select");
}

#[test]
fn selected_tactic_removed_from_available() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let tactic = state.available_tactics[0].clone();
    assert_eq!(state.available_tactics.len(), 6);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: tactic.clone(),
        },
        epoch,
    )
    .unwrap();

    assert!(!state.available_tactics.contains(&tactic));
    // Human tactic + dummy auto-selected tactic = 2 removed from 6
    assert_eq!(state.available_tactics.len(), 4);
}

#[test]
fn night_tactics_available_after_round_end() {
    use crate::card_play::play_card;
    use crate::end_turn::end_turn;

    let mut state = create_solo_game(42, Hero::Arythea);

    // Select a day tactic
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let tactic = state.available_tactics[0].clone();
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: tactic,
        },
        epoch,
    )
    .unwrap();

    // Empty deck AND reduce hand to 1 card so round ends after playing it
    state.players[0].deck.clear();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];

    // Play the last card and end turn; start-of-turn forfeit announces EoR and ends the round
    play_card(&mut state, 0, 0, false, None).unwrap();
    end_turn(&mut state, 0).unwrap();
    assert_eq!(state.time_of_day, TimeOfDay::Day);
    crate::end_turn::forfeit_turn(&mut state, 0).unwrap();

    // Should now be night → night tactics available
    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);

    // Verify night tactics are enumerated
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    let tactic_ids: Vec<&str> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::SelectTactic { tactic_id } => Some(tactic_id.as_str()),
            _ => None,
        })
        .collect();

    assert!(tactic_ids.contains(&TACTIC_FROM_THE_DUSK), "Night tactic should be available");
    assert!(
        !tactic_ids.contains(&TACTIC_EARLY_BIRD),
        "Day tactic should NOT be available at night"
    );
}

#[test]
fn pending_rethink_blocks_all_normal_actions() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.has_active());

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    // Only SubsetSelect/SubsetConfirm/Undo should be available
    for action in &legal.actions {
        assert!(
            matches!(
                action,
                LegalAction::SubsetSelect { .. }
                    | LegalAction::SubsetConfirm
                    | LegalAction::Undo
            ),
            "Only SubsetSelect/SubsetConfirm/Undo allowed with pending, got {:?}",
            action
        );
    }
    // Should have at least SubsetConfirm (empty-set confirm)
    assert!(!legal.actions.is_empty());
}

#[test]
fn pending_mana_steal_blocks_normal_actions() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_MANA_STEAL),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.has_active());

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    for action in &legal.actions {
        assert!(
            matches!(
                action,
                LegalAction::ResolveTacticDecision { .. } | LegalAction::Undo
            ),
            "Only ResolveTacticDecision/Undo allowed with ManaSteal pending, got {:?}",
            action
        );
    }
}

#[test]
fn pending_preparation_blocks_normal_actions() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_PREPARATION),
        },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].pending.has_active());

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    for action in &legal.actions {
        assert!(
            matches!(
                action,
                LegalAction::ResolveTacticDecision { .. } | LegalAction::Undo
            ),
            "Only ResolveTacticDecision/Undo allowed with Preparation pending, got {:?}",
            action
        );
    }
}

#[test]
fn midnight_meditation_not_activatable_after_move() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[0].flags.insert(PlayerFlags::HAS_MOVED_THIS_TURN);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "MM should NOT be activatable after moving"
    );
}

#[test]
fn midnight_meditation_not_activatable_after_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "MM should NOT be activatable after taking an action"
    );
}

#[test]
fn midnight_meditation_not_activatable_with_empty_hand() {
    let mut state = setup_playing_game(vec![]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "MM should NOT be activatable with empty hand"
    );
}

#[test]
fn the_right_moment_not_activatable_after_round_announced() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_THE_RIGHT_MOMENT));
    state.end_of_round_announced_by = Some(state.players[0].id.clone());

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "TRM should NOT be activatable after round end announced"
    );
}

#[test]
fn long_night_not_activatable_with_nonempty_deck() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_LONG_NIGHT));
    state.players[0].discard = vec![CardId::from(CARD_STAMINA)];
    // deck is not empty by default

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "Long Night should NOT be activatable when deck is not empty"
    );
}

#[test]
fn long_night_not_activatable_with_empty_discard() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_LONG_NIGHT));
    state.players[0].deck.clear();
    state.players[0].discard.clear();

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::ActivateTactic),
        "Long Night should NOT be activatable when discard is empty"
    );
}

#[test]
fn mana_search_not_enumerated_when_tactic_flipped() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
    state.players[0].flags.insert(PlayerFlags::TACTIC_FLIPPED);

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    assert!(
        !legal.actions.contains(&LegalAction::InitiateManaSearch),
        "Mana Search should NOT work when tactic is flipped"
    );
}

#[test]
fn rethink_skips_pending_with_empty_hand() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].hand.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    // With empty hand, Rethink should NOT create a pending
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn mana_steal_skips_pending_when_no_basic_dice() {
    let mut state = create_solo_game(42, Hero::Arythea);
    // Mark all dice as depleted
    for die in &mut state.source.dice {
        die.is_depleted = true;
    }

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_MANA_STEAL),
        },
        epoch,
    )
    .unwrap();

    // No basic dice available → no pending
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn preparation_skips_pending_with_empty_deck() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].deck.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_PREPARATION),
        },
        epoch,
    )
    .unwrap();

    // Empty deck → no pending
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn midnight_meditation_duplicate_cards_in_hand() {
    // Test swapping duplicate cards from hand
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_RAGE]);
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_SWIFTNESS)];
    state.players[0].discard.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Activate MM
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateTactic,
        epoch,
    )
    .unwrap();

    // Resolve: select indices 0 and 1 (2 of the 3 marches), then confirm
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 0 }, epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetSelect { index: 1 }, epoch,
    ).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SubsetConfirm, epoch,
    ).unwrap();

    // Should still have 4 cards in hand (rage + 1 march kept + 2 drawn)
    assert_eq!(state.players[0].hand.len(), 4);
    // Rage should still be in hand (index 3 was not swapped)
    assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
    // At least 1 march should remain (index 2 was kept)
    let march_count = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_MARCH)
        .count();
    assert!(march_count >= 1, "At least 1 march should remain (unswapped)");
    // Deck should have remaining pool cards
    // Pool was: 2 marches + 2 deck cards = 4, drew 2 back, so deck has 2
    assert_eq!(state.players[0].deck.len(), 2);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn subset_select_auto_confirms_at_max() {
    // With 3-card hand and max_selections=3, selecting 3 cards should auto-confirm
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
    ];
    state.players[0].deck = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_CONCENTRATION),
        CardId::from(CARD_TRANQUILITY),
    ];
    state.players[0].discard.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Select rethink (max_selections = min(3,3) = 3)
    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    ).unwrap();

    // Select all 3 — third should auto-confirm (no explicit SubsetConfirm needed)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 2 }, epoch).unwrap();

    // Pending should be cleared (auto-confirmed)
    assert!(!state.players[0].pending.has_active());
    // All 3 were swapped, so hand should have 3 new cards
    assert_eq!(state.players[0].hand.len(), 3);
}

#[test]
fn subset_select_excludes_already_selected() {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_RAGE),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    ).unwrap();

    // Select index 1
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 1 }, epoch).unwrap();

    // Enumerate — should have SubsetSelect for 0 and 2 (not 1) + SubsetConfirm
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let selects: Vec<usize> = legal.actions.iter().filter_map(|a| match a {
        LegalAction::SubsetSelect { index } => Some(*index),
        _ => None,
    }).collect();
    assert_eq!(selects, vec![0, 2]);
    assert!(legal.actions.contains(&LegalAction::SubsetConfirm));
}

#[test]
fn subset_select_no_confirm_below_min() {
    // If min_selections > 0, SubsetConfirm should not appear until met.
    // Currently Rethink/MM have min_selections=0, so this tests the state directly.
    use mk_types::pending::{SubsetSelectionState, SubsetSelectionKind};
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_STAMINA]);

    // Manually set a SubsetSelection with min_selections=1
    state.players[0].pending.active = Some(ActivePending::SubsetSelection(SubsetSelectionState {
        kind: SubsetSelectionKind::Rethink,
        pool_size: 2,
        max_selections: 2,
        min_selections: 1,
        selected: Vec::new(),
    }));

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);

    // No confirm yet (0 < 1)
    assert!(!legal.actions.contains(&LegalAction::SubsetConfirm));
    // But SubsetSelect is available
    assert!(legal.actions.iter().any(|a| matches!(a, LegalAction::SubsetSelect { .. })));
}

#[test]
fn non_active_player_gets_no_actions() {
    // In solo, during TacticsSelection, only the selector gets actions
    let state = create_solo_game(42, Hero::Arythea);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);

    // Player 0 is the selector — try enumerating for an out-of-range player
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(legal.actions.is_empty(), "Non-existent player should get no actions");
}

#[test]
fn game_ended_returns_no_actions() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.game_ended = true;

    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.is_empty(), "No actions when game has ended");
}

#[test]
fn stale_epoch_rejected_for_tactic_selection() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let stale_epoch = state.action_epoch + 100;
    let tactic = state.available_tactics[0].clone();

    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: tactic,
        },
        stale_epoch,
    );
    assert!(matches!(result, Err(ApplyError::StaleActionSet { .. })));
}

#[test]
fn long_night_mid_draw_offers_activation_and_resumes_draw() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_SWIFTNESS)];
    state.players[0].discard = vec![
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_THREATEN),
        CardId::from(CARD_CRYSTALLIZE),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    // Hand had 1 card ("rage") + drew 2 from deck = 3 cards (< hand_limit 5).
    assert_eq!(state.players[0].hand.len(), 3);
    assert!(state.players[0].deck.is_empty());
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TacticDecision(PendingTacticDecision::LongNight {
                draw_limit: 5,
            }))
        ),
        "End-of-turn draw should pause to offer Long Night when deck empties mid-draw"
    );

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::LongNightActivate,
    }));
    assert!(legal.actions.contains(&LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::LongNightSkip,
    }));

    // Activate Long Night: 5 discard cards (4 + played "march") → 3 shuffled into deck,
    // then 2 drawn to reach hand_limit 5 (leaving 1 in deck, 2 in discard).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightActivate,
        },
        epoch,
    )
    .unwrap();

    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert_eq!(state.players[0].hand.len(), 5);
    assert_eq!(state.players[0].deck.len(), 1);
    assert_eq!(state.players[0].discard.len(), 2);
}

#[test]
fn long_night_mid_draw_skip_preserves_tactic_and_stops_draw() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].deck = vec![CardId::from(CARD_STAMINA), CardId::from(CARD_SWIFTNESS)];
    state.players[0].discard = vec![
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_PROMISE),
        CardId::from(CARD_THREATEN),
        CardId::from(CARD_CRYSTALLIZE),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].pending.has_active());

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightSkip,
        },
        epoch,
    )
    .unwrap();

    assert!(!state.players[0].pending.has_active());
    assert!(
        !state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED),
        "Declining Long Night mid-draw must leave tactic unflipped for later use"
    );
    assert_eq!(state.players[0].hand.len(), 3);
    assert!(state.players[0].deck.is_empty());
    assert_eq!(state.players[0].discard.len(), 5);
}

#[test]
fn long_night_mid_draw_prevents_premature_round_end_when_activated() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].deck.clear();
    state.players[0].discard = vec![
        CardId::from(CARD_STAMINA),
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    // Hand and deck are both empty when ending turn, but Long Night can be used mid-draw!
    let start_round = state.round;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].pending.has_active());
    assert_eq!(state.round, start_round);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightActivate,
        },
        epoch,
    )
    .unwrap();

    // 3 cards moved to deck and immediately drawn into hand → round continues!
    assert_eq!(state.round, start_round);
    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert_eq!(state.players[0].hand.len(), 3);
    assert!(state.players[0].deck.is_empty());
    assert_eq!(state.players[0].discard.len(), 1);
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
}

#[test]
fn long_night_mid_draw_skip_with_empty_hand_ends_round() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].deck.clear();
    state.players[0].discard = vec![CardId::from(CARD_STAMINA)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    let start_round = state.round;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(state.players[0].pending.has_active());

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightSkip,
        },
        epoch,
    )
    .unwrap();

    // Hand + deck are both empty after declining Long Night; round ends on start-of-turn ForfeitTurn.
    assert_eq!(state.round, start_round);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, epoch).unwrap();
    assert_eq!(state.round, start_round + 1);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
}

#[test]
fn long_night_no_mid_draw_prompt_when_deck_satisfies_hand_limit() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    // Hand will have 3 cards after playing 1; deck has exactly 2 cards to reach hand_limit 5.
    state.players[0].deck = vec![CardId::from(CARD_DETERMINATION), CardId::from(CARD_PROMISE)];
    state.players[0].discard = vec![CardId::from(CARD_THREATEN)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(
        !state.players[0].pending.has_active(),
        "Should not prompt mid-draw when deck had enough cards to reach hand limit"
    );
    assert_eq!(state.players[0].hand.len(), 5);
    assert!(state.players[0].deck.is_empty());
    assert!(!state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
}

#[test]
fn long_night_no_mid_draw_prompt_when_already_flipped() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].flags.insert(PlayerFlags::TACTIC_FLIPPED);
    state.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    state.players[0].discard = vec![CardId::from(CARD_DETERMINATION), CardId::from(CARD_PROMISE)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].hand.len(), 2);
}

#[test]
fn long_night_mid_draw_respects_hand_limit_bonuses() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].meditation_hand_limit_bonus = 2; // effective draw_limit = 5 + 2 = 7
    state.players[0].deck = vec![CardId::from(CARD_DETERMINATION), CardId::from(CARD_PROMISE)];
    state.players[0].discard = vec![
        CardId::from(CARD_THREATEN),
        CardId::from(CARD_CRYSTALLIZE),
        CardId::from(CARD_IMPROVISATION),
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    // Hand has 3 + 2 drawn = 5, which equals base hand_limit (5) but is < draw_limit (7).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::TacticDecision(PendingTacticDecision::LongNight {
            draw_limit: 7,
        }))
    ));

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTacticDecision {
            data: TacticDecisionData::LongNightActivate,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), 7);
    assert_eq!(state.players[0].deck.len(), 1);
}

#[test]
fn long_night_mid_draw_after_scheduled_effect_and_level_up() {
    use mk_types::effect::{CardEndTurnEffect, ScheduledCardEffect};
    use mk_types::legal_action::CardEndTurnDecision;

    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_STAMINA]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
    state.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    state.players[0].discard = vec![
        CardId::from(CARD_SWIFTNESS),
        CardId::from(CARD_RAGE),
    ];
    state.players[0]
        .play_area
        .push(CardId::from(mk_data::cards::CARD_GOLDYX_CRYSTAL_JOY));
    state.players[0]
        .scheduled_card_effects
        .push(ScheduledCardEffect {
            source_card_id: CardId::from(mk_data::cards::CARD_GOLDYX_CRYSTAL_JOY),
            effect: CardEndTurnEffect::OfferDiscardReclaim { allow_wounds: true },
        });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { .. })
    });
    assert!(undo.can_undo());

    let end_turn = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    assert!(matches!(
        end_turn.events.as_slice(),
        [GameEvent::TurnEnded { .. }]
    ));
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());

    let reclaim = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ResolveCardEndTurnEffect {
                decision: CardEndTurnDecision::SelectDiscard {
                    discard_index: Some(0)
                }
            }
        )
    });
    assert!(matches!(
        reclaim.events.as_slice(),
        [GameEvent::LevelUp { .. }]
    ));
    assert_eq!(
        state.players[0].hand,
        [CardId::from(mk_data::cards::CARD_GOLDYX_CRYSTAL_JOY)]
    );
    assert!(state.players[0].scheduled_card_effects.is_empty());

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ChooseLevelUpSkill {
                from_common_pool: false,
                ..
            }
        )
    });
    let reward = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });
    assert!(matches!(
        reward.events.as_slice(),
        [GameEvent::CardGained { .. }]
    ));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::TacticDecision(
            PendingTacticDecision::LongNight { draw_limit: 5 }
        ))
    ));
    assert_eq!(state.players[0].hand.len(), 3);

    let long_night = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightActivate,
            }
        )
    });
    assert!(matches!(
        long_night.events.as_slice(),
        [GameEvent::TurnStarted { .. }]
    ));
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].hand.len(), 5);
    assert_eq!(state.players[0].discard.len(), 1);
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
}

// =========================================================================
// Regression tests — CAND-T1, CAND-T2, CAND-T6
// =========================================================================

const DIE_GREEN_ID: &str = "die_green";
const DIE_RED_ID: &str = "die_red";
const DIE_BLUE_ID: &str = "die_blue";
const DIE_GOLD_ID: &str = "die_gold";
const DIE_GOLD_A_ID: &str = "die_gold_a";
const DIE_GOLD_B_ID: &str = "die_gold_b";

#[test]
fn midnight_meditation_leaves_discard_untouched() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];
    let expected_discard = vec![
        CardId::from(CARD_RAGE),
        CardId::from(CARD_DETERMINATION),
        CardId::from(CARD_TRANQUILITY),
    ];
    state.players[0].discard = expected_discard.clone();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateTactic, epoch).unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();

    assert_eq!(
        state.players[0].discard, expected_discard,
        "Midnight Meditation must leave the discard pile completely untouched"
    );
    assert_eq!(state.players[0].hand.len(), 2);
    assert!(state.players[0].hand.contains(&CardId::from(CARD_MARCH)));
    assert_eq!(state.players[0].deck.len(), 1);
    for card in &expected_discard {
        assert!(
            !state.players[0].hand.contains(card) && !state.players[0].deck.contains(card),
            "Discard card {card:?} must not leak into hand or deck"
        );
    }
}

#[test]
fn midnight_meditation_zero_selection_leaves_discard_and_deck_untouched() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_STAMINA]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_MIDNIGHT_MEDITATION));
    let expected_deck = vec![CardId::from(CARD_SWIFTNESS)];
    let expected_discard = vec![CardId::from(CARD_RAGE), CardId::from(CARD_DETERMINATION)];
    state.players[0].deck = expected_deck.clone();
    state.players[0].discard = expected_discard.clone();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ActivateTactic, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetConfirm, epoch).unwrap();

    assert_eq!(state.players[0].discard, expected_discard);
    assert_eq!(state.players[0].deck, expected_deck);
    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)]
    );
    assert!(state.players[0].flags.contains(PlayerFlags::TACTIC_FLIPPED));
}

#[test]
fn rethink_draws_from_deck_before_shuffling_discard() {
    for seed in 1..=10 {
        let mut state = create_solo_game(seed, Hero::Arythea);
        state.players[0].hand = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
            CardId::from(CARD_WOUND),
        ];
        state.players[0].deck = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_STAMINA),
            CardId::from(CARD_SWIFTNESS),
        ];
        state.players[0].discard.clear();

        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
            },
            epoch,
        )
        .unwrap();

        for idx in 0..3 {
            let epoch = state.action_epoch;
            apply_legal_action(
                &mut state,
                &mut undo,
                0,
                &LegalAction::SubsetSelect { index: idx },
                epoch,
            )
            .unwrap();
        }

        assert_eq!(
            state.players[0].hand,
            vec![
                CardId::from(CARD_MARCH),
                CardId::from(CARD_STAMINA),
                CardId::from(CARD_SWIFTNESS),
            ],
            "Rethink (seed {seed}) must draw from deck before shuffling discarded Wounds back in"
        );
        assert!(
            state.players[0].discard.is_empty(),
            "Rethink must shuffle discard pile back into deck"
        );
        assert_eq!(state.players[0].deck.len(), 3);
        assert!(
            state.players[0]
                .deck
                .iter()
                .all(|c| c.as_str() == CARD_WOUND),
            "All 3 discarded Wounds must be in deck after Rethink"
        );
    }
}

#[test]
fn rethink_with_short_deck_shuffles_discard_only_after_drawing() {
    let mut state = create_solo_game(1, Hero::Arythea);
    state.players[0].hand = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_WOUND),
    ];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[0].discard = vec![CardId::from(CARD_RAGE)];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_RETHINK),
        },
        epoch,
    )
    .unwrap();

    for idx in 0..3 {
        let epoch = state.action_epoch;
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SubsetSelect { index: idx },
            epoch,
        )
        .unwrap();
    }

    assert_eq!(
        state.players[0].hand,
        vec![CardId::from(CARD_MARCH)],
        "Rethink draws only from existing deck before shuffling discard into deck"
    );
    assert!(state.players[0].discard.is_empty());
    assert_eq!(state.players[0].deck.len(), 4);
}

#[test]
fn mana_search_blocked_after_using_source_mana() {
    use mk_types::ids::SourceDieId;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_GREEN_ID),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_RED_ID),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE_ID),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];

    let mut undo = UndoStack::new();
    let legal_before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_before.actions.contains(&LegalAction::InitiateManaSearch),
        "Mana Search should be legal before spending Source mana"
    );

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::USED_MANA_FROM_SOURCE));

    let legal_after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_after.actions.contains(&LegalAction::InitiateManaSearch),
        "Mana Search must NOT be enumerated after spending Source mana this turn"
    );

    let epoch = state.action_epoch;
    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch, epoch);
    assert!(
        err.is_err(),
        "Direct InitiateManaSearch execution must fail after spending Source mana"
    );
}

#[test]
fn mana_search_must_pick_gold_depleted_dice_first() {
    use mk_types::ids::SourceDieId;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_RED_ID),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_GOLD_ID),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE_ID),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch, epoch).unwrap();

    // First pick: only the gold (depleted) die at index 1 may be selected.
    let legal_step1 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let step1_indices: Vec<usize> = legal_step1
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::SubsetSelect { index } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(
        step1_indices,
        vec![1],
        "Must only offer gold (depleted) die first before non-gold dice"
    );

    // Direct execution picking non-gold die first must fail.
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::SubsetSelect { index: 0 },
            epoch,
        )
        .is_err(),
        "Picking a non-gold die while a gold/depleted die is unselected must fail"
    );

    // Pick gold die first.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap();

    // Second pick: now all gold/depleted dice are selected, so Red (0) and Blue (2) plus Confirm are legal.
    let legal_step2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let step2_indices: Vec<usize> = legal_step2
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::SubsetSelect { index } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(step2_indices, vec![0, 2]);
    assert!(legal_step2.actions.contains(&LegalAction::SubsetConfirm));

    // Picking a second (non-gold) die auto-confirms cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 2 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].tactic_state.mana_search_used_this_turn);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn mana_search_two_gold_dice_blocks_non_gold_for_both_picks() {
    use mk_types::ids::SourceDieId;

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_MANA_SEARCH));
    state.source.dice = vec![
        SourceDie {
            id: SourceDieId::from(DIE_RED_ID),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_GOLD_A_ID),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_BLUE_ID),
            color: ManaColor::Blue,
            is_depleted: false,
            taken_by_player_id: None,
        },
        SourceDie {
            id: SourceDieId::from(DIE_GOLD_B_ID),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        },
    ];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::InitiateManaSearch, epoch).unwrap();

    // First pick: only the two gold dice (indices 1 and 3).
    let legal_step1 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let step1_indices: Vec<usize> = legal_step1
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::SubsetSelect { index } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(step1_indices, vec![1, 3]);

    // Pick first gold die (index 1).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 1 },
        epoch,
    )
    .unwrap();

    // Second pick: only the remaining gold die (index 3) and SubsetConfirm (rerolling 1 gold die).
    let legal_step2 = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let step2_indices: Vec<usize> = legal_step2
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::SubsetSelect { index } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(step2_indices, vec![3]);
    assert!(legal_step2.actions.contains(&LegalAction::SubsetConfirm));

    // Direct non-gold pick must still fail.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .is_err());

    // Pick second gold die -> auto-confirms.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 3 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].tactic_state.mana_search_used_this_turn);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn sparing_power_offered_on_turn_one_after_tactics_selection() {
    use crate::card_play::play_card;
    use crate::end_turn::end_turn;

    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let day_tactic = state.available_tactics[0].clone();
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: day_tactic,
        },
        epoch,
    )
    .unwrap();

    // End Round 1 to enter Night TacticsSelection (move deck to discard so Round 2 has cards).
    let rest_of_deck = std::mem::take(&mut state.players[0].deck);
    state.players[0].discard.extend(rest_of_deck);
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    play_card(&mut state, 0, 0, false, None).unwrap();
    end_turn(&mut state, 0).unwrap();
    crate::end_turn::forfeit_turn(&mut state, 0).unwrap();

    assert_eq!(state.time_of_day, TimeOfDay::Night);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectTactic {
            tactic_id: mk_types::ids::TacticId::from(TACTIC_SPARING_POWER),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TacticDecision(
                PendingTacticDecision::SparingPower
            ))
        ),
        "First human player selecting Sparing Power must be offered Sparing Power on Turn 1"
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerStash,
    }));
    assert!(legal.actions.contains(&LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerTake,
    }));
}

#[test]
fn sparing_power_offered_after_turn_one_ghostly_attack() {
    use crate::end_turn::finish_ghostly_limited_combat;
    use mk_types::ids::EnemyTokenId;

    // 1. After LimitedCombat on an already-initialized turn slot (e.g. Turn 1 after tactics).
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.players[0].selected_tactic = Some(mk_types::ids::TacticId::from(TACTIC_SPARING_POWER));
    state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];

    finish_ghostly_limited_combat(&mut state, 0, true);
    assert!(
        matches!(
            state.players[0].pending.active,
            Some(ActivePending::TacticDecision(
                PendingTacticDecision::SparingPower
            ))
        ),
        "Sparing Power must be offered after Turn 1 Ghostly Attack LimitedCombat"
    );
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::BEFORE_TURN_TACTIC_PENDING));

    // 2. When choosing FullTurn on a Turn 1 Ghostly Attack.
    let mut state_ft = setup_playing_game(vec![CARD_MARCH]);
    state_ft.time_of_day = TimeOfDay::Night;
    state_ft.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(TACTIC_SPARING_POWER));
    state_ft.players[0].deck = vec![CardId::from(CARD_SWIFTNESS)];
    let token_id = EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
        ENEMY_PROWLERS,
        1,
    ));
    state_ft.pending_ghostly_attack = Some(PendingGhostlyAttack {
        target_player_idx: 0,
        token_ids: vec![token_id.clone()],
        phase: GhostlyAttackPhase::AwaitingResponse,
        turn_slot_initialized: true,
        stashed_turn_start_pending: None,
    });
    state_ft.players[0].pending.active = Some(ActivePending::GhostlyAttack(
        mk_types::pending::PendingGhostlyAttackChoice {
            token_ids: vec![token_id],
            token_already_flipped: false,
        },
    ));

    let mut undo = UndoStack::new();
    let epoch = state_ft.action_epoch;
    apply_legal_action(
        &mut state_ft,
        &mut undo,
        0,
        &LegalAction::ResolveGhostlyAttack {
            decision: mk_types::legal_action::GhostlyAttackDecision::FullTurn,
        },
        epoch,
    )
    .unwrap();
    assert!(
        matches!(
            state_ft.players[0].pending.active,
            Some(ActivePending::TacticDecision(
                PendingTacticDecision::SparingPower
            ))
        ),
        "Sparing Power must be offered when starting a FullTurn Ghostly Attack"
    );
    let legal = enumerate_legal_actions_with_undo(&state_ft, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ResolveTacticDecision {
        data: TacticDecisionData::SparingPowerStash,
    }));
}

