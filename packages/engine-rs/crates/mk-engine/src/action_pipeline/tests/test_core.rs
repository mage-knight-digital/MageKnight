use super::*;

#[test]
fn stale_epoch_rejected() {
    let mut state = setup_playing_game(vec!["march"]);
    let mut undo = UndoStack::new();
    let result = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, 999);
    assert!(matches!(result, Err(ApplyError::StaleActionSet { .. })));
}

#[test]
fn epoch_increments_after_action() {
    let mut state = setup_playing_game(vec!["march"]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from("march"),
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
    let mut state = setup_playing_game(vec!["march"]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    let result = apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from("march"),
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
    const OFFERING: &str = "offering";
    const MARCH: &str = "march";
    let mut state = setup_playing_game(vec![OFFERING, MARCH]);
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::Red,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    let mut undo = UndoStack::new();
    apply_enumerated(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == OFFERING)
    });

    let self_id = state.players[0].id.clone();
    let client = crate::client_state::to_client_state(&state, &self_id);
    let pending = client.players[0].pending.as_ref().unwrap();
    assert_eq!(
        pending.options,
        ["Skip".to_owned(), format!("Discard {MARCH}")]
    );

    apply_enumerated(&mut state, &mut undo, |action| {
        *action == LegalAction::ResolveChoice { choice_index: 1 }
    });
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, [CardId::from(MARCH)]);
    assert_eq!(state.players[0].crystals.green, 1);
}

#[test]
fn play_card_powered_works() {
    let mut state = setup_playing_game(vec!["march"]);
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
            card_id: CardId::from("march"),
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
    let mut state = setup_playing_game(vec!["march"]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardSideways {
            hand_index: 0,
            card_id: CardId::from("march"),
            sideways_as: SidewaysAs::Move,
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].move_points, 1);
}

#[test]
fn move_works() {
    let mut state = setup_playing_game(vec!["march"]);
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
    let mut state = setup_playing_game(vec!["march"]);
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
    let mut state = setup_playing_game(vec!["march"]);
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
        .any(|c| c.as_str() == "march"));
}

#[test]
fn complete_rest_standard_enters_wound_discard_selection() {
    // Hand: march, wound → standard rest discarding march (index 0)
    // should enter SubsetSelection for wound discard.
    let mut state = setup_playing_game(vec!["march", "wound"]);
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
    assert_eq!(state.players[0].hand[0].as_str(), "wound");
    assert!(state.players[0].discard.iter().any(|c| c.as_str() == "march"));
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
    let mut state = setup_playing_game(vec!["march", "wound"]);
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
    assert_eq!(state.players[0].hand[0].as_str(), "wound");
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(state.players[0].flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN));
}

#[test]
fn complete_rest_slow_recovery_discards_one_wound() {
    // Hand: wound, wound → slow recovery discarding index 0
    // should remove only that wound.
    let mut state = setup_playing_game(vec!["wound", "wound"]);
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
    assert_eq!(state.players[0].hand[0].as_str(), "wound");
    assert_eq!(state.players[0].discard.len(), 1);
    assert_eq!(state.players[0].discard[0].as_str(), "wound");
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
    let mut state = setup_playing_game(vec!["march", "wound"]);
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
    state = undo.undo().expect("should have undo snapshot");
    assert!(state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert_eq!(state.players[0].hand, original_hand);

    // Undo DeclareRest
    state = undo.undo().expect("should have undo snapshot");
    assert!(!state.players[0].flags.contains(PlayerFlags::IS_RESTING));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
}

#[test]
fn full_rest_flow_declare_complete_end() {
    let mut state = setup_playing_game(vec!["march"]);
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
    let mut state = setup_playing_game(vec!["march"]);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;

    // Play a card first
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from("march"),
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
    let mut state = setup_playing_game(vec!["march", "rage"]);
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
            card_id: CardId::from("march"),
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
    let mut state = setup_playing_game(vec!["tranquility"]);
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
            card_id: CardId::from("tranquility"),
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

    let mut state = setup_playing_game(vec!["march"]);
    let mut undo = UndoStack::new();
    // Set up the offer with a known AA
    state.offers.advanced_actions = vec![CardId::from("blood_rage")];
    // Set up the pending choice for wound destination
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from("blood_of_ancients")),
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
fn trance_enters_placement_after_two_selections() {
    const MARCH: &str = "march";
    const RAGE: &str = "rage";
    const STAMINA: &str = "stamina";
    const SWIFTNESS: &str = "swiftness";
    let mut state = setup_playing_game(vec![MARCH]);
    state.players[0].discard = vec![CardId::from(RAGE), CardId::from(STAMINA), CardId::from(SWIFTNESS)];
    state.players[0].pending.active = Some(ActivePending::Meditation(
        mk_types::pending::PendingMeditation {
            version: EffectMode::Powered,
            phase: mk_types::pending::MeditationPhase::SelectCards,
            selected_card_ids: Vec::new(),
        },
    ));
    let mut undo = UndoStack::new();
    for selection_index in [0, 1] {
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMeditation {
            selection_index,
            place_on_top: None,
        }, epoch).unwrap();
    }
    assert!(matches!(state.players[0].pending.active,
        Some(ActivePending::Meditation(ref pending))
            if pending.phase == mk_types::pending::MeditationPhase::PlaceCards));
}

#[test]
fn meditation_places_both_cards_together_in_chosen_order() {
    const MARCH: &str = "march";
    const RAGE: &str = "rage";
    const SWIFTNESS: &str = "swiftness";
    const STAMINA: &str = "stamina";
    for on_top in [true, false] {
        for first in 0..2 {
            let mut state = setup_playing_game(vec![MARCH]);
            state.players[0].deck = vec![CardId::from(STAMINA)];
            state.players[0].discard = vec![CardId::from(RAGE), CardId::from(SWIFTNESS)];
            state.players[0].pending.active = Some(ActivePending::Meditation(
                mk_types::pending::PendingMeditation {
                    version: EffectMode::Powered,
                    phase: mk_types::pending::MeditationPhase::PlaceCards,
                    selected_card_ids: vec![CardId::from(RAGE), CardId::from(SWIFTNESS)],
                },
            ));
            let mut undo = UndoStack::new();
            let epoch = state.action_epoch;
            apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ResolveMeditation {
                selection_index: first, place_on_top: Some(on_top),
            }, epoch).unwrap();
            let (a, b) = if first == 0 { (RAGE, SWIFTNESS) } else { (SWIFTNESS, RAGE) };
            let expected = if on_top { vec![a, b, STAMINA] } else { vec![STAMINA, a, b] };
            assert_eq!(state.players[0].deck, expected.into_iter().map(CardId::from).collect::<Vec<_>>());
            assert!(state.players[0].discard.is_empty());
            assert!(state.players[0].pending.active.is_none());
        }
    }
}

#[test]
fn time_bending_extra_turn_survives_end_turn_level_up() {
    const SPACE_BENDING: &str = "space_bending";
    const MARCH: &str = "march";
    let mut initial = setup_playing_game(vec![MARCH, SPACE_BENDING]);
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
            state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1];
        }
        apply_enumerated(
            &mut state,
            &mut undo,
            |action| matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == MARCH),
        );
        apply_enumerated(
            &mut state,
            &mut undo,
            |action| matches!(action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == SPACE_BENDING),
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
        assert_eq!(player.hand, [CardId::from(MARCH)]);
        assert_eq!(
            player.time_bending_set_aside_cards,
            [CardId::from(SPACE_BENDING)]
        );
        assert_eq!(events.iter().filter(|event| matches!(event, GameEvent::TurnStarted { player_id, .. } if player_id == &player.id)).count(), 1);
    }
}

#[test]
fn mountain_lore_draw_bonus_survives_end_turn_level_up() {
    const MOUNTAIN_LORE: &str = "mountain_lore";
    let mut initial = setup_playing_game(vec![MOUNTAIN_LORE]);
    let coord = initial.players[0].position.unwrap();
    initial.map.hexes.get_mut(&coord.key()).unwrap().terrain = Terrain::Hills;

    for level_up in [false, true] {
        let mut state = initial.clone();
        let mut undo = UndoStack::new();
        if level_up {
            state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1];
        }
        apply_enumerated(
            &mut state,
            &mut undo,
            |action| matches!(action, LegalAction::PlayCardBasic { card_id, .. } if card_id.as_str() == MOUNTAIN_LORE),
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
    const MARCH: &str = "march";
    const DARK_PATHS: &str = "arythea_dark_paths";
    let mut state = setup_playing_game(vec![MARCH]);
    let player_id = state.players[0].id.clone();
    let round = state.round;
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[3];
    state.offers.common_skills.push(SkillId::from(DARK_PATHS));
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
    const MARCH: &str = "march";
    const MASTER_OF_CHAOS: &str = "krang_master_of_chaos";
    let mut state = setup_playing_game(vec![MARCH]);
    state.players[0].fame = mk_data::levels::LEVEL_THRESHOLDS[1];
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
        .push(SkillId::from(MASTER_OF_CHAOS));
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
