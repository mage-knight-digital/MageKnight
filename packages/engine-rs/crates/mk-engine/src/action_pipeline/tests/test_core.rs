use super::*;
use mk_data::cards::{
    CARD_BLOOD_OF_ANCIENTS, CARD_BLOOD_RAGE, CARD_BRAEVALAR_ONE_WITH_THE_LAND, CARD_CONCENTRATION,
    CARD_IMPROVISATION, CARD_MARCH, CARD_MEDITATION, CARD_MOUNTAIN_LORE, CARD_OFFERING,
    CARD_POWER_OF_CRYSTALS, CARD_RAGE, CARD_SONG_OF_WIND, CARD_SPACE_BENDING, CARD_STAMINA,
    CARD_SWIFTNESS, CARD_TEMPORAL_PORTAL, CARD_TOVAK_INSTINCT, CARD_TRANQUILITY,
    CARD_WOLFHAWK_TIRELESSNESS, CARD_WOUND,
};
use mk_data::skills::{SKILL_ARYTHEA_DARK_PATHS, SKILL_KRANG_MASTER_OF_CHAOS};
use mk_data::units::UNIT_FORESTERS;

#[test]
fn stale_epoch_rejected() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let result = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, 999);
    assert!(matches!(result, Err(ApplyError::StaleActionSet { .. })));
}

#[test]
fn epoch_increments_after_action() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.action_epoch, epoch + 1);
}

#[test]
fn select_tactic_transitions_to_player_turns() {
    let mut state = create_solo_game(42, Hero::Arythea);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let tactic = state.available_tactics[0].clone();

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

    assert_eq!(state.round_phase, RoundPhase::PlayerTurns);
    assert!(state.players[0].selected_tactic.is_some());
    assert!(!state.available_tactics.contains(&tactic));
}

#[test]
fn play_card_basic_works() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    assert!(result.needs_reenumeration);
    assert!(!result.game_ended);
    assert_eq!(state.players[0].move_points, 2);
    assert!(undo.can_undo());
}

#[test]
fn offering_discards_for_a_crystal_through_the_legal_choice() {
    let mut state = setup_playing_game(vec![CARD_OFFERING, CARD_MARCH]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_OFFERING)
    });

    let self_id = state.players[0].id.clone();
    let client = crate::client_state::to_client_state(&state, &self_id);
    let pending = client.players[0].pending.as_ref().unwrap();
    assert_eq!(
        pending.options,
        ["Skip".to_owned(), format!("Discard {CARD_MARCH}")]
    );

    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::ResolveChoice { choice_index: 1 }
    });
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, [CardId::from(CARD_MARCH)]);
    assert_eq!(state.players[0].crystals.green, 1);
}

#[test]
fn play_card_powered_works() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.source.dice.clear(); // control mana sources explicitly
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    let result = apply_legal_action(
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

    assert!(result.needs_reenumeration);
    assert_eq!(state.players[0].move_points, 4);
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn play_card_sideways_works() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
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

    assert_eq!(state.players[0].move_points, 1);
}

#[test]
fn move_works() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].move_points = 5;
    let mut undo = UndoStack::new();

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let move_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Move { .. }));
    if let Some(action) = move_action {
        let result = apply_legal_action(&mut state, &mut undo, 0, action, legal.epoch).unwrap();
        assert!(result.needs_reenumeration);
    }
}

#[test]
fn declare_rest_sets_flag() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();

    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(undo.can_undo());
}

#[test]
fn complete_rest_sets_flag() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();

    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_RESTED_THIS_TURN));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    // march (non-wound) discarded + no wounds → hand empty, discard has march
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0]
        .discard
        .iter()
        .any(|c| c.as_str() == CARD_MARCH));
}

#[test]
fn complete_rest_standard_enters_wound_discard_selection() {
    // Hand: march, wound → standard rest discarding march (index 0)
    // should enter SubsetSelection for wound discard.
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();

    // march discarded, wound remains in hand, SubsetSelection active.
    assert_eq!(state.players[0].hand.len(), 1);
    assert_eq!(state.players[0].hand[0].as_str(), CARD_WOUND);
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == CARD_MARCH));
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::SubsetSelection(_))
    ));

    // Select the wound (pool index 0) → auto-confirms (max=1).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();

    // Rest complete: wound discarded, flags set.
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard.len(), 2);
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN));
}

#[test]
fn complete_rest_standard_skip_wound_discard() {
    // Hand: march, wound → standard rest discarding march, then confirm with 0 wounds.
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();

    // Confirm with no wounds selected.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetConfirm,
        epoch,
    )
    .unwrap();

    // Rest complete: wound still in hand, march discarded.
    assert_eq!(state.players[0].hand.len(), 1);
    assert_eq!(state.players[0].hand[0].as_str(), CARD_WOUND);
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN));
}

#[test]
fn complete_rest_slow_recovery_discards_one_wound() {
    // Hand: wound, wound → slow recovery discarding index 0
    // should remove only that wound.
    let mut state = setup_playing_game(vec![CARD_WOUND, CARD_WOUND]);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), 1); // one wound remains
    assert_eq!(state.players[0].hand[0].as_str(), CARD_WOUND);
    assert_eq!(state.players[0].discard.len(), 1);
    assert_eq!(state.players[0].discard[0].as_str(), CARD_WOUND);
}

#[test]
fn complete_rest_empty_hand_sets_flags() {
    let mut state = setup_playing_game(vec![]);
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: None,
        },
        epoch,
    )
    .unwrap();

    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_RESTED_THIS_TURN));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert!(state.players[0].hand.is_empty());
    assert!(state.players[0].discard.is_empty());
}

#[test]
fn undo_complete_rest_restores_hand() {
    // DeclareRest + CompleteRest + SubsetSelect (wound), then undo all.
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_WOUND]);
    let original_hand = state.players[0].hand.clone();
    let mut undo = UndoStack::new();

    // DeclareRest
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();

    // CompleteRest — enters SubsetSelection for wound discard
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();

    // Select wound (auto-confirms at max=1)
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();

    assert!(state.players[0].hand.is_empty());

    // Undo SubsetSelect+CompleteRest (snapshot restores to IS_RESTING with original hand)
    assert!(
        undo.restore_preserving_epoch(&mut state),
        "should have undo snapshot"
    );
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert_eq!(state.players[0].hand, original_hand);

    // Undo DeclareRest
    assert!(
        undo.restore_preserving_epoch(&mut state),
        "should have undo snapshot"
    );
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

#[test]
fn full_rest_flow_declare_complete_end() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();

    // DeclareRest
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));

    // CompleteRest
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::HAS_RESTED_THIS_TURN));

    // EndTurn should now be available via legal actions
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let has_end = legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::EndTurn));
    assert!(has_end, "EndTurn should be available after resting");
}

#[test]
fn end_turn_after_card_play() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Play a card first
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    let epoch = state.action_epoch;
    let result =
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert!(result.needs_reenumeration);
}

#[test]
fn undo_restores_state() {
    let mut state = setup_playing_game(vec![CARD_MARCH, CARD_RAGE]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    let original_hand_len = state.players[0].hand.len();

    // Play a card (saves snapshot)
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), original_hand_len - 1);

    // Undo
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();

    assert_eq!(state.players[0].hand.len(), original_hand_len);
}

#[test]
fn tranquility_draw_after_basic_play_clears_undo_stack() {
    // Tranquility basic: heal vs draw. With no wounds, only draw resolves and
    // reveals a card from the deck — undo must not rewind past hidden info.
    let mut state = setup_playing_game(vec![CARD_TRANQUILITY]);
    assert!(
        !state.players[0].deck.is_empty(),
        "test requires a non-empty deck so tranquility resolves to draw",
    );
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand.len(), 1, "expected one drawn card in hand");
    assert!(
        !undo.can_undo(),
        "undo stack should be cleared after drawing from the deck",
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::Undo)),
        "Undo must not be offered after a hidden-information draw",
    );
}

#[test]
fn blood_powered_choice_events_have_descriptions() {
    use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    // Set up the offer with a known AA
    state.offers.advanced_actions = vec![CardId::from(CARD_BLOOD_RAGE)];
    // Set up the pending choice for wound destination
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_BLOOD_OF_ANCIENTS)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: vec![],
        resolution: ChoiceResolution::BloodPoweredWoundSelect,
        movement_bonus_applied: false,
    }));

    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    // Check that the ChoiceResolved event has a description
    let choice_event = result.events.iter().find(|e| {
        matches!(e, GameEvent::ChoiceResolved { .. })
    });
    assert!(choice_event.is_some(), "Should have a ChoiceResolved event");
    match choice_event.unwrap() {
        GameEvent::ChoiceResolved { chosen_description, .. } => {
            assert_eq!(
                chosen_description.as_deref(),
                Some("Wound to hand"),
                "BloodPoweredWoundSelect should describe wound destination"
            );
        }
        _ => unreachable!(),
    }

    // Now the pending should be BloodPoweredAaSelect — resolve it
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Choice(pc)) if matches!(&pc.resolution, ChoiceResolution::BloodPoweredAaSelect)
    ));

    let epoch = state.action_epoch;
    let result = apply_legal_action(
        &mut state, &mut undo, 0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    ).unwrap();

    let choice_event = result.events.iter().find(|e| {
        matches!(e, GameEvent::ChoiceResolved { .. })
    });
    assert!(choice_event.is_some(), "Should have a ChoiceResolved event for AA select");
    if let Some(GameEvent::ChoiceResolved { chosen_description, .. }) = choice_event {
        assert_eq!(
            chosen_description.as_deref(),
            Some("Use Blood Rage's powered effect"),
            "BloodPoweredAaSelect should describe the AA being used"
        );
    }
}

#[test]
fn issue_1210_meditation_places_cards_on_top_and_bottom_of_deck() {

    // Case 1: place both selected cards together on TOP of deck, choosing order [rage, swiftness]
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    state.players[0].discard = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.players[0].pending.active = Some(ActivePending::Meditation(
        mk_types::pending::PendingMeditation {
            version: EffectMode::Powered,
            phase: mk_types::pending::MeditationPhase::PlaceCards,
            selected_card_ids: vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)],
            selected_discard_indices: vec![0, 1],
        },
    ));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveMeditation {
            selection_index: 0,
            place_on_top: Some(true),
        },
        epoch,
    )
    .unwrap();
    let deck_strs: Vec<&str> = state.players[0].deck.iter().map(|c| c.as_str()).collect();
    assert_eq!(deck_strs, vec![CARD_RAGE, CARD_SWIFTNESS, CARD_STAMINA]);
    assert!(state.players[0].discard.is_empty());
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // Case 2: place both selected cards together on BOTTOM of deck, choosing reversed order [swiftness, rage]
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    state.players[0].discard = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.players[0].pending.active = Some(ActivePending::Meditation(
        mk_types::pending::PendingMeditation {
            version: EffectMode::Powered,
            phase: mk_types::pending::MeditationPhase::PlaceCards,
            selected_card_ids: vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)],
            selected_discard_indices: vec![0, 1],
        },
    ));

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveMeditation {
            selection_index: 1,
            place_on_top: Some(false),
        },
        epoch,
    )
    .unwrap();
    let deck_strs: Vec<&str> = state.players[0].deck.iter().map(|c| c.as_str()).collect();
    assert_eq!(deck_strs, vec![CARD_STAMINA, CARD_SWIFTNESS, CARD_RAGE]);
    assert!(state.players[0].discard.is_empty());
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
}

#[test]
fn time_bending_extra_turn_survives_end_turn_level_up() {
    let mut initial = setup_playing_game(vec![CARD_MARCH, CARD_SPACE_BENDING]);
    initial.time_of_day = TimeOfDay::Night;
    initial.source.dice.clear();
    initial.players[0].crystals.blue = 1;
    initial.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    for level_up in [false, true] {
        let mut state = initial.clone();
        let mut undo = UndoStack::new();
        if level_up {
            state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
        }
        apply_enumerated(
            &mut state,
            &mut undo,
            |action| matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH),
        );
        apply_enumerated(
            &mut state,
            &mut undo,
            |action| matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING),
        );
        let mut events = apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::EndTurn)
        })
        .events;
        if level_up {
            assert!(matches!(
                state.players[0].pending.active,
                Some(ActivePending::LevelUpReward(_))
            ));
            let saved = serde_json::to_value(&state).unwrap();
            state = serde_json::from_value(saved).unwrap();
            events.extend(choose_drawn_level_up_skill(&mut state, &mut undo).events);
            events.extend(
                apply_enumerated(&mut state, &mut undo, |action| {
                    matches!(action, LegalAction::ChooseLevelUpAdvancedAction { .. })
                })
                .events,
            );
        }

        let player = &state.players[0];
        assert!(
            player.flags.contains(PlayerFlags::IS_TIME_BENT_TURN),
            "level_up={level_up}"
        );
        assert_eq!(player.hand, [CardId::from(CARD_MARCH)]);
        assert_eq!(
            player.time_bending_set_aside_cards,
            [CardId::from(CARD_SPACE_BENDING)]
        );
        assert_eq!(events.iter().filter(|event| matches!(event, GameEvent::TurnStarted { player_id, .. } if player_id == &player.id)).count(), 1);
    }
}

#[test]
fn mountain_lore_draw_bonus_survives_end_turn_level_up() {
    let mut initial = setup_playing_game(vec![CARD_MOUNTAIN_LORE]);
    let coord = initial.players[0].position.unwrap();
    initial.map.hexes.get_mut(&coord.key()).unwrap().terrain = Terrain::Hills;

    for level_up in [false, true] {
        let mut state = initial.clone();
        let mut undo = UndoStack::new();
        if level_up {
            state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
        }
        apply_enumerated(
            &mut state,
            &mut undo,
            |action| matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MOUNTAIN_LORE),
        );
        let end_turn = apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::EndTurn)
        });
        let completed = if level_up {
            assert!(matches!(
                end_turn.events.as_slice(),
                [GameEvent::TurnEnded { .. }, GameEvent::LevelUp { .. }]
            ));
            choose_drawn_level_up_skill(&mut state, &mut undo);
            apply_enumerated(&mut state, &mut undo, |action| {
                matches!(action, LegalAction::ChooseLevelUpAdvancedAction { .. })
            })
        } else {
            end_turn
        };

        assert_eq!(state.players[0].hand.len(), 6, "level_up={level_up}");
        assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
        assert!(matches!(
            completed.events.last(),
            Some(GameEvent::TurnStarted { .. })
        ));
    }
}

fn choose_drawn_level_up_skill(state: &mut GameState, undo: &mut UndoStack) -> ApplyResult {
    apply_enumerated(state, undo, |action| {
        matches!(
            action,
            LegalAction::ChooseLevelUpSkill {
                from_common_pool: false,
                ..
            }
        )
    })
}

#[test]
fn final_level_up_reward_precedes_round_transition_events() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let player_id = state.players[0].id.clone();
    let round = state.round;
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[3] as i32;
    state.offers.common_skills.push(SkillId::from(SKILL_ARYTHEA_DARK_PATHS));
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { .. })
    });
    state.end_of_round_announced_by = Some(player_id.clone());

    let end_turn = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndTurn)
    });
    assert!(matches!(
        end_turn.events.as_slice(),
        [GameEvent::TurnEnded { .. }, GameEvent::LevelUp { .. }]
    ));
    choose_drawn_level_up_skill(&mut state, &mut undo);
    let first_reward = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });
    assert!(matches!(
        first_reward.events.as_slice(),
        [GameEvent::CardGained { .. }]
    ));
    assert_eq!(state.round, round);
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());

    let last_reward = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ChooseLevelUpSkill {
                from_common_pool: true,
                ..
            }
        )
    });
    assert!(matches!(last_reward.events.as_slice(), [
        GameEvent::CardGained { .. },
        GameEvent::SkillGained { .. },
        GameEvent::RoundEnded { round: ended_round },
        GameEvent::TurnStarted { player_id: starting_player, round: new_round, .. },
    ] if *ended_round == round && starting_player == &player_id && *new_round == round + 1));
    assert_eq!(state.round, round + 1);
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert!(undo.is_checkpoint_active());
    assert!(!undo.can_undo());
}

#[test]
fn resuming_a_legacy_level_up_does_not_reset_the_turn_twice() {
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1] as i32;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { .. })
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndTurn)
    });

    // Older engines reset before pausing, clearing the used skill record.
    let player = &mut state.players[0];
    player.master_of_chaos_state = Some(MasterOfChaosState {
        position: ManaColor::Green,
        free_rotate_available: false,
    });
    player
        .skill_cooldowns
        .used_this_turn
        .push(SkillId::from(SKILL_KRANG_MASTER_OF_CHAOS));
    crate::end_turn::reset_player_turn(&mut state, 0);
    let saved = serde_json::to_value(&state).unwrap();
    state = serde_json::from_value(saved).unwrap();

    choose_drawn_level_up_skill(&mut state, &mut undo);
    let completed = apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ChooseLevelUpAdvancedAction { .. })
    });
    assert!(matches!(
        completed.events.last(),
        Some(GameEvent::TurnStarted { .. })
    ));
    assert!(
        !state.players[0]
            .master_of_chaos_state
            .as_ref()
            .unwrap()
            .free_rotate_available
    );
}

#[test]
fn trance_selects_two_cards_and_enters_place_cards_phase() {

    let mut state = setup_playing_game(vec![CARD_MEDITATION]);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].discard = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_SWIFTNESS),
    ];
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MEDITATION
        )
    });

    // Select first card
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ResolveMeditation {
                selection_index: 0,
                place_on_top: None,
            }
        )
    });

    // Select second card
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ResolveMeditation {
                selection_index: 1,
                place_on_top: None,
            }
        )
    });

    match &state.players[0].pending.active {
        Some(ActivePending::Meditation(med)) => {
            assert_eq!(
                med.phase,
                mk_types::pending::MeditationPhase::PlaceCards,
                "Trance must move to PlaceCards immediately after selecting 2 cards"
            );
            assert_eq!(med.selected_card_ids.len(), 2);
        }
        other => panic!("Expected ActivePending::Meditation, got {:?}", other),
    }

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().all(|a| matches!(
            a,
            LegalAction::ResolveMeditation {
                place_on_top: Some(_),
                ..
            } | LegalAction::Undo
        )),
        "Expected placement actions after 2 selections, got {:?}",
        legal.actions
    );
    assert!(legal.actions.iter().any(|a| matches!(
        a,
        LegalAction::ResolveMeditation {
            place_on_top: Some(_),
            ..
        }
    )));
}

fn setup_meditation_test_state(hand: Vec<&str>, discard: Vec<&str>, deck: Vec<&str>) -> GameState {
    let mut state = setup_playing_game(hand);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    state.players[0].discard = discard.into_iter().map(CardId::from).collect();
    state.players[0].deck = deck.into_iter().map(CardId::from).collect();
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Green,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state
}

#[test]
fn meditation_basic_with_zero_one_two_and_three_discards() {

    // 0 discards (Compendium S4): playable, grants +2 hand limit immediately, undo allowed.
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION], vec![], vec![CARD_STAMINA]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
    assert!(undo.can_undo());

    // 1 discard: enters PlaceCards directly (2 placement options), no undo checkpoint, +2 bonus.
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION], vec![CARD_MARCH], vec![CARD_STAMINA]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert!(undo.can_undo());
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let place_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveMeditation { place_on_top: Some(_), .. }))
        .collect();
    assert_eq!(place_actions.len(), 2);
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: Some(true) })
    });
    assert_eq!(
        state.players[0].deck.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
        vec![CARD_MARCH, CARD_STAMINA]
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // 2 distinct discards: deterministic PlaceCards directly (4 placement options), undo allowed.
    let mut state =
        setup_meditation_test_state(vec![CARD_MEDITATION], vec![CARD_MARCH, CARD_RAGE], vec![CARD_STAMINA]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert!(undo.can_undo());
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let place_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveMeditation { place_on_top: Some(_), .. }))
        .collect();
    assert_eq!(place_actions.len(), 4);
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 1, place_on_top: Some(false) })
    });
    assert_eq!(
        state.players[0].deck.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
        vec![CARD_STAMINA, CARD_RAGE, CARD_MARCH]
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // 3+ discards: random pick sets undo checkpoint, places both selected cards together, +2 bonus.
    let mut state = setup_meditation_test_state(
        vec![CARD_MEDITATION],
        vec![CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS],
        vec![CARD_STAMINA],
    );
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert!(!undo.can_undo());
    let picked = match &state.players[0].pending.active {
        Some(ActivePending::Meditation(m)) => {
            assert_eq!(m.phase, mk_types::pending::MeditationPhase::PlaceCards);
            assert_eq!(m.selected_card_ids.len(), 2);
            m.selected_card_ids.clone()
        }
        other => panic!("Expected PlaceCards pending, got {:?}", other),
    };
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: Some(true) })
    });
    assert_eq!(state.players[0].discard.len(), 1);
    assert_eq!(
        state.players[0].deck,
        vec![picked[0].clone(), picked[1].clone(), CardId::from(CARD_STAMINA)]
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
}

#[test]
fn trance_handles_zero_one_duplicate_and_wound_discards_and_all_orders() {

    // 0 discards: immediate +2 hand limit.
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION], vec![], vec![CARD_STAMINA]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // 1 discard: directly enters PlaceCards.
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION], vec![CARD_MARCH], vec![CARD_STAMINA]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::Meditation(m))
            if m.phase == mk_types::pending::MeditationPhase::PlaceCards
            && m.selected_card_ids == vec![CardId::from(CARD_MARCH)]
    ));

    // 2 identical discards: directly enters PlaceCards with only 2 placement options (top/bottom).
    let mut state =
        setup_meditation_test_state(vec![CARD_MEDITATION], vec![CARD_MARCH, CARD_MARCH], vec![CARD_STAMINA]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let place_actions: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ResolveMeditation { place_on_top: Some(_), .. }))
        .collect();
    assert_eq!(place_actions.len(), 2);
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: Some(true) })
    });
    assert!(state.players[0].discard.is_empty());
    assert_eq!(
        state.players[0].deck.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
        vec![CARD_MARCH, CARD_MARCH, CARD_STAMINA]
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // 3+ discards including wounds and duplicates: wounds are selectable, duplicates tracked by index,
    // no MeditationDoneSelecting, and all 4 order choices produce [A,B,D], [B,A,D], [D,A,B], [D,B,A].
    let base = setup_meditation_test_state(
        vec![CARD_MEDITATION],
        vec![CARD_MARCH, CARD_WOUND, CARD_MARCH, CARD_RAGE],
        vec![CARD_STAMINA],
    );
    let cases = [
        (0, true, vec![CARD_MARCH, CARD_WOUND, CARD_STAMINA]),
        (1, true, vec![CARD_WOUND, CARD_MARCH, CARD_STAMINA]),
        (0, false, vec![CARD_STAMINA, CARD_MARCH, CARD_WOUND]),
        (1, false, vec![CARD_STAMINA, CARD_WOUND, CARD_MARCH]),
    ];
    for (order_idx, on_top, expected_deck) in cases {
        let mut s = base.clone();
        let mut u = UndoStack::new();
        apply_enumerated(&mut s, &mut u, |action| {
            matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
        });
        let legal_before = enumerate_legal_actions_with_undo(&s, 0, &u);
        assert!(
            !legal_before
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::MeditationDoneSelecting))
        );
        // Select discard[0] ("march")
        apply_enumerated(&mut s, &mut u, |action| {
            matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: None })
        });
        // Duplicate at discard[2] ("march") remains selectable, and wound at discard[1] is selectable;
        // MeditationDoneSelecting is still not emitted.
        let legal_mid = enumerate_legal_actions_with_undo(&s, 0, &u);
        assert!(legal_mid.actions.iter().any(|a| matches!(
            a,
            LegalAction::ResolveMeditation { selection_index: 2, place_on_top: None }
        )));
        assert!(
            !legal_mid
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::MeditationDoneSelecting))
        );
        // Select discard[1] ("wound")
        apply_enumerated(&mut s, &mut u, |action| {
            matches!(action, LegalAction::ResolveMeditation { selection_index: 1, place_on_top: None })
        });
        apply_enumerated(&mut s, &mut u, |action| {
            matches!(
                action,
                LegalAction::ResolveMeditation { selection_index, place_on_top: Some(top) }
                    if *selection_index == order_idx && *top == on_top
            )
        });
        assert_eq!(
            s.players[0].deck.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
            expected_deck
        );
        assert_eq!(
            s.players[0].discard.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
            vec![CARD_MARCH, CARD_RAGE]
        );
        assert_eq!(s.players[0].meditation_hand_limit_bonus, 2);
    }
}

#[test]
fn two_meditations_in_same_turn_stack_to_plus_four_hand_limit() {

    let mut state = setup_meditation_test_state(
        vec![CARD_MEDITATION, CARD_MEDITATION],
        vec![],
        vec![CARD_MARCH; 10],
    );
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let base_hand_limit = state.players[0].hand_limit as usize;
    assert_eq!(base_hand_limit, 5);

    let mut undo = UndoStack::new();
    for _ in 0..2 {
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
        });
    }
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 4);

    // Put a card in discard so dummy doesn't run out before round/turn check; end turn draws 5 + 4 = 9.
    state.players[0].discard = vec![CardId::from(CARD_RAGE)];
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), base_hand_limit + 4);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
}

#[test]
fn meditation_hand_limit_bonus_carries_over_on_last_turn_into_next_round() {

    // Case 1: Solo last turn (end_of_round_announced_by set), even with cards placed onto deck.
    let mut state = setup_meditation_test_state(
        vec![CARD_MEDITATION],
        vec![CARD_MARCH, CARD_RAGE],
        vec![CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_MARCH, CARD_MARCH],
    );
    state.end_of_round_announced_by = Some(PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID));
    let base_hand_limit = state.players[0].hand_limit as usize;
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: Some(true) })
    });
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    let start_round = state.round;
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.round, start_round + 1);
    assert_eq!(state.players[0].hand.len(), base_hand_limit + 2);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);

    // Case 2: Solo empty hand & deck after Meditation with empty discard (EndTurn does not
    // auto-announce; start-of-turn ForfeitTurn announces EoR and ends the round, carrying +2 over).
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION], vec![], vec![]);
    // Put 7 cards in play_area so next round's reshuffle has enough cards for 5 + 2 draw.
    state.players[0].play_area = vec![CardId::from(CARD_MARCH); 7];
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    let start_round = state.round;
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.round, start_round);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::ForfeitTurn));
    assert_eq!(state.round, start_round + 1);
    assert_eq!(state.players[0].hand.len(), base_hand_limit + 2);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);

    // Case 3: Multiplayer final turn carryover (only the player who played Meditation gets +2).
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.source.dice.clear();
    state.end_of_round_announced_by = Some(state.players[1].id.clone());
    state.players_with_final_turn = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.players[0].hand = vec![CardId::from(CARD_MEDITATION)];
    state.players[0].play_area = vec![CardId::from(CARD_MARCH); 8];
    state.players[0].discard.clear();
    state.players[0].deck = vec![CardId::from(CARD_RAGE); 4];
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].deck = vec![CardId::from(CARD_RAGE); 8];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MEDITATION),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert_eq!(state.round, 1);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // Player 1 plays a card and ends their final turn -> triggers round end.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(state.round, 2);
    assert_eq!(state.players[0].hand.len(), base_hand_limit + 2);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
    assert_eq!(state.players[1].hand.len(), state.players[1].hand_limit as usize);
}

#[test]
fn pending_meditation_legacy_deserialization_without_discard_indices() {

    let legacy_json = serde_json::json!({
        "version": "powered",
        "phase": "place_cards",
        "selected_card_ids": [CARD_RAGE, CARD_SWIFTNESS]
    });
    let pending: mk_types::pending::PendingMeditation = serde_json::from_value(legacy_json).unwrap();
    assert!(pending.selected_discard_indices.is_empty());

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    state.players[0].discard = vec![CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.players[0].pending.active = Some(ActivePending::Meditation(pending));

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::ResolveMeditation { place_on_top: Some(_), .. }))
            .count(),
        4
    );
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: Some(true) })
    });
    assert!(state.players[0].discard.is_empty());
    assert_eq!(
        state.players[0].deck.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
        vec![CARD_RAGE, CARD_SWIFTNESS, CARD_STAMINA]
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
}

#[test]
fn meditation_bonus_preserved_when_deck_empty_with_card_in_hand_including_long_night_skip() {

    // EndTurn with empty deck and a Wound remaining in hand draws 0 cards, so bonus persists.
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION, CARD_WOUND], vec![], vec![]);
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), 1);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // LongNightSkip when 0 cards were drawn before the prompt also preserves the bonus.
    let mut state = setup_meditation_test_state(vec![CARD_MEDITATION, CARD_WOUND], vec![], vec![]);
    state.players[0].selected_tactic =
        Some(TacticId::from(mk_data::tactics::TACTIC_LONG_NIGHT));
    state.players[0].play_area = vec![CardId::from(CARD_MARCH); 7];
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(
            action,
            LegalAction::ResolveTacticDecision {
                data: TacticDecisionData::LongNightSkip
            }
        )
    });
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);

    // Next round's draw consumes the preserved bonus (base 5 + 2 = 7).
    state.end_of_round_announced_by = Some(state.players[0].id.clone());
    let start_round = state.round;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::DeclareRest)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::CompleteRest { .. })
    });
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.round, start_round + 1);
    assert_eq!(
        state.players[0].hand.len(),
        state.players[0].hand_limit as usize + 2
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
}

#[test]
fn legacy_select_cards_with_two_selected_completes_cleanly() {

    let legacy_json = serde_json::json!({
        "version": "powered",
        "phase": "select_cards",
        "selected_card_ids": [CARD_RAGE, CARD_SWIFTNESS]
    });
    let pending: mk_types::pending::PendingMeditation = serde_json::from_value(legacy_json).unwrap();

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    state.players[0].deck = vec![CardId::from(CARD_STAMINA)];
    state.players[0].discard = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE), CardId::from(CARD_SWIFTNESS)];
    state.players[0].pending.active = Some(ActivePending::Meditation(pending));

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::MeditationDoneSelecting)
    });
    assert!(matches!(
        state.players[0].pending.active,
        Some(ActivePending::Meditation(ref m))
            if m.phase == mk_types::pending::MeditationPhase::PlaceCards
    ));
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveMeditation { selection_index: 0, place_on_top: Some(true) })
    });
    assert_eq!(
        state.players[0].deck.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
        vec![CARD_RAGE, CARD_SWIFTNESS, CARD_STAMINA]
    );
    assert_eq!(
        state.players[0].discard.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
        vec![CARD_MARCH]
    );
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 2);
}

#[test]
fn mountain_lore_bonus_does_not_persist_across_time_bending_or_zero_draw_turns() {

    let mut state = setup_playing_game(vec![CARD_MOUNTAIN_LORE, CARD_SPACE_BENDING, CARD_MARCH]);
    state.time_of_day = TimeOfDay::Night;
    state.source.dice.clear();
    let coord = state.players[0].position.unwrap();
    state.map.hexes.get_mut(&coord.key()).unwrap().terrain = Terrain::Hills;
    state.players[0].crystals.blue = 1;
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Black,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MOUNTAIN_LORE)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_SPACE_BENDING)
    });
    // End turn on Time Bending: no draw occurs, and Mountain Lore's turn modifier expires cleanly.
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);

    // Move off Hills or stay on Hills on the extra turn without re-playing Mountain Lore:
    // hand_limit draw stays at base 5 (no leaked +1 from Turn 1's Mountain Lore).
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), state.players[0].hand_limit as usize);
}

#[test]
fn temporal_portal_basic_hand_limit_bonus_applies_once_on_next_draw() {
    let mut state = setup_playing_game(vec![CARD_TEMPORAL_PORTAL]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 16];
    let base_hand_limit = state.players[0].hand_limit;
    assert_eq!(base_hand_limit, 5);

    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TEMPORAL_PORTAL)
    });
    assert_eq!(state.players[0].hand_limit, base_hand_limit);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 1);

    // Turn 1 draw-up consumes the +1 bonus (draws 6) and clears it to 0.
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), 6);
    assert_eq!(state.players[0].hand_limit, base_hand_limit);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);

    // Turn 2: play two cards so hand drops to 4, then draw-up stops at base hand limit (5).
    for _ in 0..2 {
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
    }
    assert_eq!(state.players[0].hand.len(), 4);
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), 5);
    assert_eq!(state.players[0].hand_limit, base_hand_limit);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
}

#[test]
fn temporal_portal_powered_choices_apply_once_on_next_draw() {
    for (choice_index, expected_bonus) in [(0usize, 1u32), (1usize, 2u32)] {
        let mut state = setup_playing_game(vec![CARD_TEMPORAL_PORTAL]);
        state.players[0].deck = vec![CardId::from(CARD_MARCH); 20];
        state.source.dice.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Blue,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let base_hand_limit = state.players[0].hand_limit;
        assert_eq!(base_hand_limit, 5);

        let mut undo = UndoStack::new();
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_TEMPORAL_PORTAL)
        });
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::ResolveChoice { choice_index: idx } if *idx == choice_index)
        });
        assert_eq!(state.players[0].hand_limit, base_hand_limit);
        assert_eq!(state.players[0].meditation_hand_limit_bonus, expected_bonus);

        // Turn 1 draw-up consumes the bonus and resets it to 0.
        apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
        assert_eq!(
            state.players[0].hand.len(),
            (base_hand_limit + expected_bonus) as usize
        );
        assert_eq!(state.players[0].hand_limit, base_hand_limit);
        assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);

        // Turn 2: drop hand below base (to 4), then draw-up stops at base 5.
        let cards_to_play = state.players[0].hand.len() - 4;
        for _ in 0..cards_to_play {
            apply_enumerated(&mut state, &mut undo, |action| {
                matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
            });
        }
        apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
        assert_eq!(state.players[0].hand.len(), base_hand_limit as usize);
        assert_eq!(state.players[0].hand_limit, base_hand_limit);
        assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
    }
}

#[test]
fn temporal_portal_stacks_with_meditation_and_keep_bonus_then_returns_to_keep_bonus() {
    let mut state = setup_playing_game(vec![CARD_MEDITATION, CARD_TEMPORAL_PORTAL]);
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 25];
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Green,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Blue,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let coord = state.players[0].position.unwrap();
    let player_id = state.players[0].id.clone();
    state.map.hexes.get_mut(&coord.key()).unwrap().site = Some(Site {
        site_type: SiteType::Keep,
        owner: Some(player_id),
        is_conquered: true,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    let base_hand_limit = state.players[0].hand_limit;
    assert_eq!(base_hand_limit, 5);

    let mut undo = UndoStack::new();
    // Play Meditation Basic (+2) and Temporal Portal Powered choice 1 (+2).
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MEDITATION)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == CARD_TEMPORAL_PORTAL)
    });
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 1 })
    });
    assert_eq!(state.players[0].hand_limit, base_hand_limit);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 4);

    // Turn 1 draw-up: 5 base + 2 Meditation + 2 Temporal Portal + 1 Keep = 10.
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), 10);
    assert_eq!(state.players[0].hand_limit, base_hand_limit);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);

    // Turn 2: play 5 cards (hand drops to 5), then draw-up stops at 5 base + 1 Keep = 6.
    for _ in 0..5 {
        apply_enumerated(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
        });
    }
    assert_eq!(state.players[0].hand.len(), 5);
    apply_enumerated(&mut state, &mut undo, |action| matches!(action, LegalAction::EndTurn));
    assert_eq!(state.players[0].hand.len(), 6);
    assert_eq!(state.players[0].hand_limit, base_hand_limit);
    assert_eq!(state.players[0].meditation_hand_limit_bonus, 0);
}

#[test]
fn undo_reversible_move_and_heal_emit_only_undone_event() {

    // 1. Undoing a reversible Move must not synthesize a spurious PlayerMoved event.
    let mut state = setup_playing_game(vec![CARD_MARCH]);
    crate::setup::place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    let player_id = state.players[0].id.clone();

    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_MARCH)
    });
    let pre_move_pos = state.players[0].position;
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::Move { .. })
    });
    assert_ne!(state.players[0].position, pre_move_pos, "move should change position");
    assert!(undo.can_undo(), "plain tile move must be reversible");

    let pre_undo_epoch = state.action_epoch;
    let undo_result = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, pre_undo_epoch)
        .expect("undoing reversible move should succeed");
    assert_eq!(state.players[0].position, pre_move_pos);
    assert_eq!(state.action_epoch, pre_undo_epoch + 1);
    assert_eq!(
        undo_result.events,
        vec![GameEvent::Undone {
            player_id: player_id.clone(),
        }]
    );

    // 2. Undoing a reversible wound-healing action must not synthesize a spurious WoundTaken event.
    let mut heal_state = setup_playing_game(vec![CARD_TRANQUILITY, CARD_WOUND]);
    let mut heal_undo = UndoStack::new();
    let heal_player_id = heal_state.players[0].id.clone();

    apply_enumerated(&mut heal_state, &mut heal_undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == CARD_TRANQUILITY)
    });
    // Choice index 0 on Tranquility basic is GainHealing { amount: 1 }.
    apply_enumerated(&mut heal_state, &mut heal_undo, |action| {
        matches!(action, LegalAction::ResolveChoice { choice_index: 0 })
    });
    assert!(
        !heal_state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "healing should remove wound from hand"
    );
    assert!(heal_undo.can_undo(), "healing wound must be reversible");

    let pre_heal_undo_epoch = heal_state.action_epoch;
    let heal_undo_result = apply_legal_action(
        &mut heal_state,
        &mut heal_undo,
        0,
        &LegalAction::Undo,
        pre_heal_undo_epoch,
    )
    .expect("undoing reversible heal should succeed");
    assert!(
        heal_state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "undo should restore wound to hand"
    );
    assert_eq!(heal_state.action_epoch, pre_heal_undo_epoch + 1);
    assert_eq!(
        heal_undo_result.events,
        vec![GameEvent::Undone {
            player_id: heal_player_id,
        }]
    );
}

#[test]
fn apply_checked_action_enforces_epoch_legality_and_no_mutation_on_error() {

    let mut state = setup_playing_game(vec![CARD_MARCH]);
    let mut undo = UndoStack::new();
    let player_id = state.players[0].id.clone();

    let initial_snapshot = serde_json::to_value(&state).unwrap();
    let initial_epoch = state.action_epoch;

    // 1. Epoch check runs before legality check: an illegal action with a stale epoch
    // must report StaleActionSet and leave state/undo untouched.
    let stale_err = apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Undo,
        initial_epoch + 7,
    )
    .unwrap_err();
    assert_eq!(
        stale_err,
        CheckedApplyError::StaleActionSet {
            expected: initial_epoch,
            got: initial_epoch + 7,
        }
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), initial_snapshot);
    assert!(!undo.can_undo());

    // 2. Illegal actions at current epoch (empty undo, EndTurn before playing a card,
    // out-of-bounds player_idx) return ActionNotLegal without mutating state.
    assert_eq!(
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::Undo, initial_epoch)
            .unwrap_err(),
        CheckedApplyError::ActionNotLegal
    );
    assert_eq!(
        apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::EndTurn,
            initial_epoch,
        )
        .unwrap_err(),
        CheckedApplyError::ActionNotLegal
    );
    assert_eq!(
        apply_checked_action(
            &mut state,
            &mut undo,
            99,
            &LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_MARCH),
            },
            initial_epoch,
        )
        .unwrap_err(),
        CheckedApplyError::ActionNotLegal
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), initial_snapshot);
    assert!(!undo.can_undo());

    // 3. Legal reversible action succeeds, then Undo succeeds through apply_checked_action,
    // advancing epoch monotonically and emitting only GameEvent::Undone.
    let play_march = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
    };
    apply_checked_action(&mut state, &mut undo, 0, &play_march, initial_epoch).unwrap();
    let post_play_epoch = state.action_epoch;
    assert_eq!(post_play_epoch, initial_epoch + 1);
    assert!(undo.can_undo());

    let undo_res =
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::Undo, post_play_epoch)
            .unwrap();
    assert_eq!(state.action_epoch, post_play_epoch + 1);
    assert_eq!(
        undo_res.events,
        vec![GameEvent::Undone {
            player_id: player_id.clone(),
        }]
    );
    assert!(!undo.can_undo());
    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_MARCH)]);

    // 4. Second Undo when stack is now empty returns ActionNotLegal without mutating state.
    let post_undo_snapshot = serde_json::to_value(&state).unwrap();
    let post_undo_epoch = state.action_epoch;
    assert_eq!(
        apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::Undo,
            post_undo_epoch,
        )
        .unwrap_err(),
        CheckedApplyError::ActionNotLegal
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), post_undo_snapshot);
}

#[test]
fn apply_checked_action_rejects_out_of_turn_actions_and_undo_without_mutation() {

    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[1].hand = vec![CardId::from(CARD_MARCH)];
    let mut undo = UndoStack::new();

    // Player 0 plays a reversible card so undo_stack is non-empty.
    let epoch0 = state.action_epoch;
    let play_march = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MARCH),
    };
    apply_checked_action(&mut state, &mut undo, 0, &play_march, epoch0).unwrap();
    assert!(undo.can_undo());

    let post_play_snapshot = serde_json::to_value(&state).unwrap();
    let epoch1 = state.action_epoch;

    // Inactive player (player 1) cannot act or undo even when undo_stack is non-empty.
    assert_eq!(
        apply_checked_action(&mut state, &mut undo, 1, &play_march, epoch1).unwrap_err(),
        CheckedApplyError::ActionNotLegal
    );
    assert_eq!(
        apply_checked_action(&mut state, &mut undo, 1, &LegalAction::Undo, epoch1).unwrap_err(),
        CheckedApplyError::ActionNotLegal
    );
    assert_eq!(serde_json::to_value(&state).unwrap(), post_play_snapshot);
    assert!(undo.can_undo());

    // Active player (player 0) can still undo at epoch1.
    let p0_id = state.players[0].id.clone();
    let undo_res =
        apply_checked_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch1).unwrap();
    assert_eq!(state.action_epoch, epoch1 + 1);
    assert_eq!(undo_res.events, vec![GameEvent::Undone { player_id: p0_id }]);
    assert!(!undo.can_undo());
}

#[test]
fn tirelessness_powered_buffs_normal_song_of_wind_sideways_and_improvisation_move() {
    let mut state = setup_playing_game(vec![
        CARD_WOLFHAWK_TIRELESSNESS,
        CARD_MARCH,
        CARD_SONG_OF_WIND,
        CARD_STAMINA,
        CARD_IMPROVISATION,
        CARD_SWIFTNESS,
    ]);
    let mut undo = UndoStack::new();
    state.source.dice.clear();
    state.players[0].crystals.blue = 1;
    state.players[0].crystals.white = 1;

    // 1. Tirelessness Powered: Move 4 (does NOT buff itself) + MovementCardBonus { 1, None }.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);

    // 2. March Basic: 2 + 1 = 3 (total 7).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 7);

    // 3. Song of Wind Powered: 2 + 1 = 3 (total 10).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_SONG_OF_WIND),
            mana_color: Some(BasicManaColor::White),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 10);

    // 4. Sideways Move (Stamina): 1 + 1 = 2 (total 12).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_STAMINA),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 12);

    // 5. Improvisation Basic (discard non-wound Swiftness, choose Move 3): 3 + 1 = 4 (total 16).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_IMPROVISATION),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 16);

    // Unlimited Turn modifier still active.
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::MovementCardBonus {
            amount: 1,
            remaining: None,
        }
    )));
}

#[test]
fn tirelessness_basic_not_consumed_by_non_move_choices_sideways_or_unit_move() {
    let mut state = setup_playing_game(vec![
        CARD_WOLFHAWK_TIRELESSNESS,
        CARD_BRAEVALAR_ONE_WITH_THE_LAND,
        CARD_TOVAK_INSTINCT,
        CARD_STAMINA,
        CARD_MARCH,
    ]);
    let mut undo = UndoStack::new();
    // Give 1 wound so Healing option in One With The Land is resolvable outside combat.
    state.players[0].hand.push(CardId::from(CARD_WOUND));
    state.players[0].units.push(make_unit("foresters_1", UNIT_FORESTERS, 1, false));

    // Play Tirelessness Basic -> Move 2 + MovementCardBonus { amount: 1, remaining: Some(1) }.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 2);

    // Unit Move (Foresters ability index 1): +2 only (total 4), bonus NOT consumed.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ActivateUnit {
            unit_instance_id: mk_types::ids::UnitInstanceId::from("foresters_1"),
            ability_index: 1,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);

    // Sideways Influence: +1 only, bonus NOT consumed.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 2,
            card_id: CardId::from(CARD_STAMINA),
            sideways_as: SidewaysAs::Influence,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].influence_points, 1);

    // One With The Land Basic choosing Heal (non-Move): bonus NOT consumed.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BRAEVALAR_ONE_WITH_THE_LAND),
        },
        epoch,
    )
    .unwrap();
    let heal_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => choice
            .options
            .iter()
            .position(|o| matches!(o, CardEffect::GainHealing { .. }))
            .expect("Healing option should be present"),
        other => panic!("Expected Choice pending, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: heal_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);

    // Instinct Basic choosing Influence (non-Move): bonus NOT consumed.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_TOVAK_INSTINCT),
        },
        epoch,
    )
    .unwrap();
    let influence_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => choice
            .options
            .iter()
            .position(|o| matches!(o, CardEffect::GainInfluence { .. }))
            .expect("Influence option should be present"),
        other => panic!("Expected Choice pending, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: influence_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::MovementCardBonus {
            amount: 1,
            remaining: Some(1),
        }
    )));

    // Finally, March Basic consumes the preserved +1 bonus: 2 + 1 = 3 (total 7).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 7);
    assert!(!state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::MovementCardBonus { .. }
    )));
}

#[test]
fn tirelessness_basic_not_consumed_by_sideways_attack_or_block() {
    let mut state = setup_playing_game(vec![
        CARD_WOLFHAWK_TIRELESSNESS,
        CARD_MARCH,
        CARD_STAMINA,
    ]);
    let mut undo = UndoStack::new();
    // Apply Tirelessness Basic outside combat to grant MovementCardBonus { amount: 1, remaining: Some(1) }.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 2);

    // Enter combat Block phase: sideways Block must neither receive nor consume the Move bonus.
    state.combat = Some(Box::new(CombatState {
        phase: CombatPhase::Block,
        ..CombatState::default()
    }));
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
            sideways_as: SidewaysAs::Block,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.block, 1);

    // Attack phase: sideways Attack must neither receive nor consume the Move bonus.
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from(CARD_STAMINA),
            sideways_as: SidewaysAs::Attack,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].combat_accumulator.attack.normal, 1);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::MovementCardBonus {
            amount: 1,
            remaining: Some(1),
        }
    )));
}

#[test]
fn concentration_boosts_tirelessness_powered_and_preserves_move_card_bonus() {
    let mut state = setup_playing_game(vec![
        CARD_CONCENTRATION,
        CARD_WOLFHAWK_TIRELESSNESS,
        CARD_MARCH,
    ]);
    let mut undo = UndoStack::new();
    state.source.dice.clear();
    state.players[0].crystals.green = 1;

    // Concentration Powered (+2 to chosen Action card's powered effect, no blue mana needed).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CONCENTRATION),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();

    // Pick Tirelessness from the CardBoost choice.
    let tirelessness_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => match &choice.resolution {
            mk_types::pending::ChoiceResolution::BoostTarget {
                eligible_hand_indices,
            } => eligible_hand_indices
                .iter()
                .position(|&hi| state.players[0].hand[hi].as_str() == CARD_WOLFHAWK_TIRELESSNESS)
                .expect("Tirelessness should be eligible for CardBoost"),
            other => panic!("Expected CardBoostSelect, got {other:?}"),
        },
        other => panic!("Expected Choice pending, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: tirelessness_idx,
        },
        epoch,
    )
    .unwrap();

    // Tirelessness Powered with Concentration boost: Move 6 (4 + 2), plus MovementCardBonus { 1, None }.
    assert_eq!(state.players[0].move_points, 6);
    assert!(state.active_modifiers.iter().any(|m| matches!(
        &m.effect,
        mk_types::modifier::ModifierEffect::MovementCardBonus {
            amount: 1,
            remaining: None,
        }
    )));

    // Next March Basic: 2 + 1 = 3 (total 9).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 9);
}

#[test]
fn power_of_crystals_powered_applies_movement_bonus_once_across_choices() {
    let mut state = setup_playing_game(vec![
        CARD_WOLFHAWK_TIRELESSNESS,
        CARD_POWER_OF_CRYSTALS,
        CARD_MARCH,
    ]);
    let mut undo = UndoStack::new();
    state.source.dice.clear();
    // Blue powers Tirelessness; Green powers Power of Crystals; 1 complete R/G/B/W set remains.
    state.players[0].crystals.red = 1;
    state.players[0].crystals.green = 2;
    state.players[0].crystals.blue = 2;
    state.players[0].crystals.white = 1;

    // 1. Tirelessness Powered: Move 4 + MovementCardBonus { amount: 1, remaining: None }.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);

    // 2. Power of Crystals Powered: choose Move for both choices (4 and 2).
    //    Bonus applies ONCE per card play: 4 + 1 + 2 = 7 (total 11), NOT 8 (total 12).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 9);

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 11);

    // 3. A later Move card play (March Basic) still receives its own +1 bonus (2 + 1 = 3 -> 14).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 14);
}

#[test]
fn power_of_crystals_powered_applies_bonus_to_later_move_choice_when_earlier_is_non_move() {
    let mut state = setup_playing_game(vec![
        CARD_WOLFHAWK_TIRELESSNESS,
        CARD_POWER_OF_CRYSTALS,
        CARD_WOUND,
    ]);
    let mut undo = UndoStack::new();
    state.source.dice.clear();
    state.players[0].crystals.red = 1;
    state.players[0].crystals.green = 2;
    state.players[0].crystals.blue = 2;
    state.players[0].crystals.white = 1;

    // Tirelessness Powered: Move 4 + MovementCardBonus { amount: 1, remaining: None }.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
            mana_color: Some(BasicManaColor::Blue),
        },
        epoch,
    )
    .unwrap();

    // Power of Crystals Powered: choose Healing on step 1 (non-Move), Move 2 on step 2.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_POWER_OF_CRYSTALS),
            mana_color: Some(BasicManaColor::Green),
        },
        epoch,
    )
    .unwrap();
    let heal_idx = match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => choice
            .options
            .iter()
            .position(|o| matches!(o, CardEffect::GainHealing { .. }))
            .expect("Healing option should be present"),
        other => panic!("Expected Choice pending, got {other:?}"),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice {
            choice_index: heal_idx,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 4);

    // Step 2 chooses Move 2 -> receives the +1 bonus (2 + 1 = 3 -> total 7).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveChoice { choice_index: 0 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].move_points, 7);
}
