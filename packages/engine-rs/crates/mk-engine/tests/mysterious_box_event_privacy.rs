//! Mysterious Box choice narration must not reveal the privately viewed artifact.
use mk_engine::{
    action_pipeline::apply_legal_action, client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_two_player_game,
    undo::UndoStack,
};
use mk_types::{
    enums::{Hero, RoundPhase},
    events::GameEvent,
    ids::CardId,
    legal_action::LegalAction,
    pending::ActivePending,
};
use mk_data::cards::{CARD_DRUIDIC_STAFF, CARD_MYSTERIOUS_BOX, CARD_RUBY_RING};


#[test]
fn mysterious_box_basic_choice_preserves_public_effect_without_revealing_artifact() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
    state.decks.artifact_deck_initialized = true;
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MYSTERIOUS_BOX),
    };
    assert!(legal.actions.contains(&play));
    apply_legal_action(&mut state, &mut undo, 0, &play, legal.epoch).unwrap();

    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected Mysterious Box choice")
    };
    let public_effect = choice.options[0]
        .describe()
        .expect("effect should have public narration");
    let owner_view = to_client_state(&state, &state.players[0].id);
    assert!(owner_view.players[0].pending.as_ref().unwrap().options[0].contains(CARD_RUBY_RING));
    let opponent_view = to_client_state(&state, &state.players[1].id);
    assert!(opponent_view.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let choose = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&choose));
    let result = apply_legal_action(&mut state, &mut undo, 0, &choose, legal.epoch).unwrap();
    let description = result
        .events
        .iter()
        .find_map(|event| match event {
            GameEvent::ChoiceResolved {
                chosen_description, ..
            } => chosen_description.as_ref(),
            _ => None,
        })
        .expect("expected choice narration");
    assert_eq!(
        description,
        &format!("Use artifact (basic) → {public_effect}")
    );
    assert!(!description.contains(CARD_RUBY_RING));
}

#[test]
fn mysterious_box_powered_and_skip_events_do_not_expose_the_artifact() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_RUBY_RING)];
    state.decks.artifact_deck_initialized = true;
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let play = LegalAction::PlayCardBasic {
        hand_index: 0,
        card_id: CardId::from(CARD_MYSTERIOUS_BOX),
    };
    apply_legal_action(&mut state, &mut undo, 0, &play, legal.epoch).unwrap();
    let Some(ActivePending::Choice(choice)) = state.players[0].pending.active.as_ref() else {
        panic!("expected Mysterious Box choice")
    };
    let powered_effect = choice.options[1]
        .describe()
        .expect("powered effect should have public narration");
    for (index, expected) in [
        (1, format!("Use artifact (powered) → {powered_effect}")),
        (2, "Skip revealed artifact".to_string()),
    ] {
        let mut selected = state.clone();
        let mut selected_undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&selected, 0, &selected_undo);
        let action = LegalAction::ResolveChoice {
            choice_index: index,
        };
        assert!(legal.actions.contains(&action));
        let result =
            apply_legal_action(&mut selected, &mut selected_undo, 0, &action, legal.epoch).unwrap();
        let description = result
            .events
            .iter()
            .find_map(|event| match event {
                GameEvent::ChoiceResolved {
                    chosen_description, ..
                } => chosen_description.as_deref(),
                _ => None,
            })
            .expect("expected choice narration");
        assert_eq!(description, expected);
        assert!(!description.contains(CARD_RUBY_RING));
    }
}

#[test]
fn mysterious_box_distinguishes_staff_modes_without_naming_the_artifact() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(CARD_MYSTERIOUS_BOX)];
    state.offers.artifacts.clear();
    state.decks.artifact_deck = vec![CardId::from(CARD_DRUIDIC_STAFF)];
    state.decks.artifact_deck_initialized = true;
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MYSTERIOUS_BOX),
        },
        legal.epoch,
    )
    .unwrap();
    for (index, mode) in [(0, "basic"), (1, "powered")] {
        let mut selected = state.clone();
        let mut selected_undo = UndoStack::new();
        let legal = enumerate_legal_actions_with_undo(&selected, 0, &selected_undo);
        let result = apply_legal_action(
            &mut selected,
            &mut selected_undo,
            0,
            &LegalAction::ResolveChoice {
                choice_index: index,
            },
            legal.epoch,
        )
        .unwrap();
        let desc = result
            .events
            .iter()
            .find_map(|event| match event {
                GameEvent::ChoiceResolved {
                    chosen_description, ..
                } => chosen_description.as_deref(),
                _ => None,
            })
            .unwrap();
        assert!(desc.contains(mode));
        assert!(!desc.contains("Druidic Staff"));
        assert!(!desc.contains(CARD_DRUIDIC_STAFF));
    }
}
