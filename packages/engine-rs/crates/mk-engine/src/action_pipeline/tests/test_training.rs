use super::*;
use mk_data::cards::{
    CARD_BLOOD_RAGE, CARD_CONCENTRATION, CARD_DECOMPOSE, CARD_FIREBALL, CARD_ICE_BOLT,
    CARD_IN_NEED, CARD_MARCH, CARD_MAXIMAL_EFFECT, CARD_PATH_FINDING, CARD_RAGE,
    CARD_REFRESHING_WALK, CARD_STAMINA, CARD_STEADY_TEMPO, CARD_STOUT_RESOLVE, CARD_SWIFTNESS,
    CARD_TRAINING, CARD_TRANQUILITY, CARD_WOUND,
};

// =========================================================================
// Training card tests
// =========================================================================

#[test]
fn training_rejects_non_action_card_without_mutating_state() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH, CARD_WOUND]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let before = serde_json::to_value(&state).unwrap();
    let epoch = state.action_epoch;
    let result = apply_legal_action(&mut state, &mut undo, 0,
        &LegalAction::ResolveTraining { selection_index: 1 }, epoch);
    assert!(result.is_err());
    assert_eq!(serde_json::to_value(&state).unwrap(), before);
}

#[test]
fn training_creates_pending_select_card() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::Training(t)) => {
            assert_eq!(t.phase, BookOfWisdomPhase::SelectCard);
            assert_eq!(t.mode, EffectMode::Basic);
        }
        other => panic!("Expected Training pending, got {:?}", other),
    }
}

#[test]
fn training_phase1_throws_card_removes_from_hand() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    // No green AAs in offer so it clears pending after throw
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    // Resolve phase 1: throw march (index 0 in remaining hand)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
}

#[test]
fn training_phase1_matching_color_transitions_phase2() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    // march is green, put 2 green AAs in offer
    state.offers.advanced_actions = vec![
        CardId::from(CARD_REFRESHING_WALK),
        CardId::from(CARD_PATH_FINDING),
    ];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::Training(t)) => {
            assert_eq!(t.phase, BookOfWisdomPhase::SelectFromOffer);
            assert_eq!(t.available_offer_cards.len(), 2);
        }
        other => panic!("Expected Training SelectFromOffer, got {:?}", other),
    }
}

#[test]
fn training_phase1_single_match_auto_selects() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    // march is green; 1 green AA in offer → auto-select
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // Basic mode → AA goes to discard
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_REFRESHING_WALK));
    // Pending should be cleared
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn training_basic_phase2_aa_to_discard() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    state.offers.advanced_actions = vec![
        CardId::from(CARD_REFRESHING_WALK),
        CardId::from(CARD_PATH_FINDING),
    ];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    // Play training basic
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    // Throw march → 2 green AAs → SelectFromOffer
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // Select first AA from offer
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // Basic mode → discard
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_REFRESHING_WALK));
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_REFRESHING_WALK));
}

#[test]
fn training_powered_phase2_aa_to_hand() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    state.offers.advanced_actions = vec![
        CardId::from(CARD_REFRESHING_WALK),
        CardId::from(CARD_PATH_FINDING),
    ];
    state.decks.advanced_action_deck = vec![];
    state.source.dice.clear(); // Prevent mana source ambiguity
    // Give green mana to power training
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    // Play training powered
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardPowered {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING), mana_color: Some(BasicManaColor::Green),
    }, epoch).unwrap();
    // Throw march → 2 green AAs → SelectFromOffer
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // Select first AA
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // Powered mode → hand
    assert!(state.players[0].hand.iter().any(|c| c.as_str() == CARD_REFRESHING_WALK));
}

#[test]
fn training_excludes_wounds() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_WOUND, CARD_MARCH]);
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let training_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveTraining { .. }))
        .collect();
    // wound at index 0, march at index 1 (training moved to play area)
    // Only march should be eligible, not wound
    assert_eq!(training_actions.len(), 1);
    // The selection_index should be for march (index 1 in hand: [wound, march])
    assert!(matches!(training_actions[0], LegalAction::ResolveTraining { selection_index: 1 }));
}

#[test]
fn training_excludes_spells() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_FIREBALL, CARD_MARCH]);
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let training_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveTraining { .. }))
        .collect();
    // Only march should be eligible, not fireball (spell)
    assert_eq!(training_actions.len(), 1);
}

#[test]
fn training_card_permanently_removed() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_RAGE]);
    // rage is red; 0 red AAs in offer
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    // Throw rage (red)
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // rage should be in removed_cards (permanently removed), not in discard
    assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_RAGE));
    assert!(!state.players[0].discard.iter().any(|c| c.as_str() == CARD_RAGE));
}

#[test]
fn training_offer_replenished() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    // 1 green AA in offer → auto-select
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    // Deck has a card to replenish from
    state.decks.advanced_action_deck = vec![CardId::from(CARD_BLOOD_RAGE)];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // Offer should have been replenished with blood_rage
    assert!(state.offers.advanced_actions.iter().any(|c| c.as_str() == CARD_BLOOD_RAGE));
}

#[test]
fn training_no_matching_clears_pending() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_RAGE]);
    // rage is red, only green/blue AAs in offer → no match
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK), CardId::from(CARD_ICE_BOLT)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveTraining {
        selection_index: 0,
    }, epoch).unwrap();
    // No matching red AAs → pending cleared
    assert!(state.players[0].pending.active.is_none());
    // Card still thrown away
    assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_RAGE));
}

#[test]
fn training_legal_actions_phase1() {
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH, CARD_RAGE, CARD_WOUND]);
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let training_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveTraining { .. }))
        .collect();
    // march (idx 0), rage (idx 1) eligible; wound (idx 2) not eligible
    assert_eq!(training_actions.len(), 2);
}

#[test]
fn training_legal_actions_phase2() {
    use mk_types::pending::{PendingTraining, BookOfWisdomPhase, MAX_OFFER_CARDS};
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    // Manually set up SelectFromOffer pending
    let mut available = arrayvec::ArrayVec::<CardId, MAX_OFFER_CARDS>::new();
    available.push(CardId::from(CARD_REFRESHING_WALK));
    available.push(CardId::from(CARD_PATH_FINDING));
    state.players[0].pending.active = Some(ActivePending::Training(PendingTraining {
        source_card_id: CardId::from(CARD_TRAINING),
        mode: EffectMode::Basic,
        phase: BookOfWisdomPhase::SelectFromOffer,
        thrown_card_color: Some(BasicManaColor::Green),
        available_offer_cards: available,
    }));
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let training_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveTraining { .. }))
        .collect();
    assert_eq!(training_actions.len(), 2);
}

#[test]
fn training_both_action_types_eligible() {
    // Both BasicAction (march) and AdvancedAction (refreshing_walk) should be throwable
    let mut state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH, CARD_REFRESHING_WALK]);
    state.offers.advanced_actions = vec![CardId::from(CARD_IN_NEED)];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_TRAINING),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let training_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveTraining { .. }))
        .collect();
    // Both march (BasicAction) and refreshing_walk (AdvancedAction) are eligible
    assert_eq!(training_actions.len(), 2);
}

#[test]
fn training_resolvable() {
    // Training is resolvable when player has at least one non-wound action card
    let state = setup_playing_game(vec![CARD_TRAINING, CARD_MARCH]);
    let effect = CardEffect::Training { mode: EffectMode::Basic };
    assert!(crate::effect_queue::is_resolvable(&state, 0, &effect));
}

// =========================================================================
// Maximal Effect card tests
// =========================================================================

#[test]
fn maximal_basic_stout_resolve_resolves_all_three_copies() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_STOUT_RESOLVE]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MAXIMAL_EFFECT));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveMaximalEffect { hand_index: 0 }));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveDiscardForBonus { choice_index: 0, discard_count: 0 }));
    assert_eq!(state.players[0].move_points, 2);
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::Undo));
    assert_eq!(state.players[0].move_points, 0);
    for _ in 0..3 {
        apply_enumerated(&mut state, &mut undo, |action| matches!(action,
            LegalAction::ResolveDiscardForBonus { choice_index: 0, discard_count: 0 }));
    }
    assert_eq!(state.players[0].move_points, 6);
}

#[test]
fn maximal_basic_decompose_resolves_each_copy() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_DECOMPOSE, CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MAXIMAL_EFFECT));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveMaximalEffect { hand_index: 0 }));
    for _ in 0..3 {
        apply_enumerated(&mut state, &mut undo, |action| matches!(action,
            LegalAction::ResolveDecompose { hand_index: 0 }));
    }
    for id in [CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS] {
        assert!(state.players[0].removed_cards.iter().any(|card| card.as_str() == id));
    }
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn maximal_basic_training_refreshes_offer_between_copies() {
    // All three sacrificed actions are green.
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_TRAINING, CARD_MARCH, CARD_TRANQUILITY, CARD_CONCENTRATION]);
    state.offers.advanced_actions = vec![CardId::from(CARD_REFRESHING_WALK)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_PATH_FINDING), CardId::from(CARD_IN_NEED)];
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MAXIMAL_EFFECT));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveMaximalEffect { hand_index: 0 }));
    for _ in 0..3 {
        apply_enumerated(&mut state, &mut undo, |action| matches!(action,
            LegalAction::ResolveTraining { selection_index: 0 }));
    }
    for id in [CARD_REFRESHING_WALK, CARD_PATH_FINDING, CARD_IN_NEED] {
        assert!(state.players[0].discard.iter().any(|card| card.as_str() == id));
    }
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn maximal_basic_druidic_paths_resolves_all_three_hex_choices() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, mk_data::cards::CARD_BRAEVALAR_DRUIDIC_PATHS]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::PlayCardBasic { hand_index: 0, card_id } if card_id.as_str() == CARD_MAXIMAL_EFFECT));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveMaximalEffect { hand_index: 0 }));
    for expected_move in [2, 4, 6] {
        assert_eq!(state.players[0].move_points, expected_move);
        apply_enumerated(&mut state, &mut undo, |action| matches!(action,
            LegalAction::ResolveHexCostReduction { .. }));
    }
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn maximal_powered_stout_resolve_allows_independent_choices() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_STOUT_RESOLVE, CARD_WOUND]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::PlayCardPowered { hand_index: 0, card_id, mana_color: Some(BasicManaColor::Red) }
            if card_id.as_str() == CARD_MAXIMAL_EFFECT));
    apply_enumerated(&mut state, &mut undo, |action| matches!(action,
        LegalAction::ResolveMaximalEffect { hand_index: 0 }));
    for discard_count in [0, 1] {
        apply_enumerated(&mut state, &mut undo, |action| matches!(action,
            LegalAction::ResolveDiscardForBonus { choice_index: 0, discard_count: count } if *count == discard_count));
    }
    assert_eq!(state.players[0].move_points, 8);
    assert!(state.players[0].discard.iter().any(|card| card.as_str() == CARD_WOUND));
    assert!(state.players[0].pending.active.is_none());
}

#[test]
fn maximal_basic_creates_pending_multiplier_3() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::MaximalEffect(m)) => {
            assert_eq!(m.multiplier, 3);
            assert_eq!(m.effect_kind, EffectMode::Basic);
        }
        other => panic!("Expected MaximalEffect pending, got {:?}", other),
    }
}

#[test]
fn maximal_powered_creates_pending_multiplier_2() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    state.source.dice.clear(); // Prevent mana source ambiguity
    // Give red mana to power maximal_effect
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardPowered {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT), mana_color: Some(BasicManaColor::Red),
    }, epoch).unwrap();
    match &state.players[0].pending.active {
        Some(ActivePending::MaximalEffect(m)) => {
            assert_eq!(m.multiplier, 2);
            assert_eq!(m.effect_kind, EffectMode::Powered);
        }
        other => panic!("Expected MaximalEffect pending, got {:?}", other),
    }
}

#[test]
fn maximal_basic_march_triples_move() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    // march basic = GainMove(2), multiplied 3x = 6
    assert_eq!(state.players[0].move_points, 6);
}

#[test]
fn maximal_powered_march_doubles_powered() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardPowered {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT), mana_color: Some(BasicManaColor::Red),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    // march powered = GainMove(4), multiplied 2x = 8
    assert_eq!(state.players[0].move_points, 8);
}

#[test]
fn maximal_card_permanently_removed() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    // march consumed → in removed_cards
    assert!(state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(!state.players[0].hand.iter().any(|c| c.as_str() == CARD_MARCH));
}

#[test]
fn maximal_excludes_wounds() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_WOUND, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let maximal_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveMaximalEffect { .. }))
        .collect();
    // Only march (idx 1) eligible, wound (idx 0) excluded
    assert_eq!(maximal_actions.len(), 1);
    assert!(matches!(maximal_actions[0], LegalAction::ResolveMaximalEffect { hand_index: 1 }));
}

#[test]
fn maximal_excludes_spells() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_FIREBALL, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let maximal_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveMaximalEffect { .. }))
        .collect();
    // Only march eligible, fireball (spell) excluded
    assert_eq!(maximal_actions.len(), 1);
}

#[test]
fn maximal_not_resolvable_wounds_only() {
    let state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_WOUND]);
    let effect = CardEffect::MaximalEffect { mode: EffectMode::Basic };
    assert!(!crate::effect_queue::is_resolvable(&state, 0, &effect));
}

#[test]
fn maximal_legal_actions_enumerate() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let maximal_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveMaximalEffect { .. }))
        .collect();
    // march, rage, swiftness → 3 actions
    assert_eq!(maximal_actions.len(), 3);
}

#[test]
fn maximal_empty_hand_no_actions() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    // Manually set pending since we can't play with empty hand after removing maximal_effect
    state.players[0].pending.active = Some(ActivePending::MaximalEffect(
        mk_types::pending::PendingMaximalEffect {
            source_card_id: CardId::from(CARD_MAXIMAL_EFFECT),
            multiplier: 3,
            effect_kind: EffectMode::Basic,
        },
    ));
    state.players[0].hand.clear();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let maximal_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveMaximalEffect { .. }))
        .collect();
    assert_eq!(maximal_actions.len(), 0);
}

#[test]
fn maximal_basic_attack_triples() {
    // maximal_effect powered (mult=2, effect_kind=Powered) consumes swiftness
    // swiftness powered = GainAttack(3 Ranged Physical) × 2 = 6 ranged attack
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_SWIFTNESS]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    state.combat = Some(Box::new(CombatState::default()));
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardPowered {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT), mana_color: Some(BasicManaColor::Red),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    // swiftness powered = GainAttack(3 Ranged Physical) × 2 = 6
    assert_eq!(state.players[0].combat_accumulator.attack.ranged, 6);
}

#[test]
fn maximal_choice_card_creates_pending() {
    // rage basic = Choice(Attack 2 Melee / Block 2) → should create NeedsChoice pending
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_RAGE]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Attack,
        ..CombatState::default()
    }));
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    // rage basic is a Choice effect → should create a pending Choice
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(_))
    ));
}

#[test]
fn maximal_compound_triples_move() {
    // stamina basic = GainMove(2), ×3 = 6
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_STAMINA]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    assert_eq!(state.players[0].move_points, 6);
}

#[test]
fn maximal_basic_includes_basic_and_aa() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH, CARD_REFRESHING_WALK]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let actions = enumerate_legal_actions_with_undo(&state, 0, &UndoStack::new());
    let maximal_actions: Vec<_> = actions.actions.iter()
        .filter(|a| matches!(a, LegalAction::ResolveMaximalEffect { .. }))
        .collect();
    // march (BasicAction) + refreshing_walk (AdvancedAction) = 2
    assert_eq!(maximal_actions.len(), 2);
}

#[test]
fn maximal_pending_cleared_after_resolve() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_MARCH]);
    state.offers.advanced_actions = vec![];
    state.decks.advanced_action_deck = vec![];
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    assert!(state.players[0].pending.active.is_some());
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    // Pending should be cleared after successful resolution
    assert!(state.players[0].pending.active.is_none());
}


#[test]
fn maximal_steady_tempo_does_not_offer_removed_card_placement() {
    let mut state = setup_playing_game(vec![CARD_MAXIMAL_EFFECT, CARD_STEADY_TEMPO]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::PlayCardBasic {
        hand_index: 0, card_id: CardId::from(CARD_MAXIMAL_EFFECT),
    }, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMaximalEffect {
        hand_index: 0,
    }, epoch).unwrap();
    assert!(state.players[0].removed_cards.contains(&CardId::from(CARD_STEADY_TEMPO)));
    crate::end_turn::end_turn(&mut state, 0).unwrap();
    assert!(!matches!(state.players[0].pending.active, Some(ActivePending::CardEndTurnEffect(_))));
}

#[test]
fn training_preserves_internal_error_messages_on_invalid_phase_and_index() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
    let mut undo = UndoStack::new();

    // No active pending
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTraining { selection_index: 0 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError("ResolveTraining: no active Training pending".to_string())
    );

    // SelectCard: hand index out of range
    state.players[0].pending.active = Some(ActivePending::Training(
        mk_types::pending::PendingTraining {
            source_card_id: CardId::from(CARD_TRAINING),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectCard,
            thrown_card_color: None,
            available_offer_cards: Default::default(),
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTraining { selection_index: 99 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError("ResolveTraining: hand index out of range".to_string())
    );

    // SelectCard: non-action card (Wound)
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTraining { selection_index: 1 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError("ResolveTraining: hand card is not an action card".to_string())
    );

    // SelectFromOffer: out of range
    state.players[0].pending.active = Some(ActivePending::Training(
        mk_types::pending::PendingTraining {
            source_card_id: CardId::from(CARD_TRAINING),
            mode: EffectMode::Basic,
            phase: BookOfWisdomPhase::SelectFromOffer,
            thrown_card_color: Some(BasicManaColor::Green),
            available_offer_cards: [CardId::from(CARD_REFRESHING_WALK), CardId::from(CARD_PATH_FINDING)]
                .into_iter()
                .collect(),
        },
    ));
    let epoch = state.action_epoch;
    let err = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveTraining { selection_index: 5 },
        epoch,
    )
    .unwrap_err();
    assert_eq!(
        err,
        ApplyError::InternalError("ResolveTraining: offer selection index out of range".to_string())
    );
}
