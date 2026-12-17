//! Choices involving a private hand must not expose card IDs in broadcast events.
use mk_engine::{
    action_pipeline::apply_legal_action, client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_two_player_game,
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor, RoundPhase},
    events::GameEvent,
    ids::CardId,
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution, InvocationOption, PendingChoice},
    state::GameState,
};
use mk_data::cards::{CARD_STAMINA, CARD_WOUND};

const PRIVATE_CARD: &str = CARD_STAMINA;

fn state_with_choice(resolution: ChoiceResolution, count: usize) -> GameState {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Braevalar);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(PRIVATE_CARD)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; count],
        continuation: Vec::new(),
        movement_bonus_applied: false,
        resolution,
    }));
    state
}

fn resolve_private_choice(mut state: GameState, index: usize, expected: &str) -> GameState {
    let owner = to_client_state(&state, &state.players[0].id);
    let label = &owner.players[0].pending.as_ref().unwrap().options[index];
    assert!(label.contains(PRIVATE_CARD), "owner label: {label}");
    let opponent = to_client_state(&state, &state.players[1].id);
    assert!(opponent.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice {
        choice_index: index,
    };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let public_description = result
        .events
        .iter()
        .find_map(|event| match event {
            GameEvent::ChoiceResolved {
                chosen_description, ..
            } => chosen_description.as_deref(),
            _ => None,
        })
        .expect("choice event with description");
    assert_eq!(public_description, expected);
    assert!(!public_description.contains(PRIVATE_CARD));
    state
}

#[test]
fn invocation_discard_keeps_card_identity_private() {
    let state = state_with_choice(
        ChoiceResolution::InvocationDiscard {
            options: vec![InvocationOption {
                card_id: CardId::from(PRIVATE_CARD),
                is_wound: false,
                mana_color: ManaColor::Green,
            }],
        },
        1,
    );
    let resolved = resolve_private_choice(state, 0, "Discard a card for Green mana");
    assert_eq!(
        resolved.players[0].discard,
        vec![CardId::from(PRIVATE_CARD)]
    );
    assert!(resolved.players[0]
        .pure_mana
        .iter()
        .any(|mana| mana.color == ManaColor::Green));
}

#[test]
fn boost_choice_event_does_not_include_hand_card_name() {
    let state = state_with_choice(
        ChoiceResolution::BoostTarget {
            eligible_hand_indices: vec![0],
        },
        1,
    );
    let resolved = resolve_private_choice(state, 0, "Boost a card");
    assert!(resolved.players[0]
        .play_area
        .contains(&CardId::from(PRIVATE_CARD)));
}

#[test]
fn discard_for_crystal_keeps_card_identity_private() {
    let state = state_with_choice(
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: vec![CardId::from(PRIVATE_CARD)],
            optional: true,
        },
        2,
    );
    let resolved = resolve_private_choice(state, 1, "Discard a card for a crystal");
    assert_eq!(
        resolved.players[0].discard,
        vec![CardId::from(PRIVATE_CARD)]
    );
    assert!(resolved.players[0].hand.is_empty());
}

#[test]
fn shapeshift_selection_keeps_card_identity_private() {
    use mk_types::{modifier::ShapeshiftTarget, pending::ShapeshiftCardOption};
    let state = state_with_choice(
        ChoiceResolution::ShapeshiftCardSelect {
            options: vec![ShapeshiftCardOption {
                hand_index: 0,
                card_id: CardId::from(PRIVATE_CARD),
                original_type: ShapeshiftTarget::Move,
                amount: 2,
                element: None,
            }],
        },
        1,
    );
    let resolved = resolve_private_choice(state, 0, "Select a card to transform");
    assert_eq!(resolved.players[0].hand, vec![CardId::from(PRIVATE_CARD)]);
    assert!(matches!(
        resolved.players[0].pending.active,
        Some(ActivePending::Choice(PendingChoice {
            resolution: ChoiceResolution::ShapeshiftTypeSelect { .. },
            ..
        }))
    ));
}

#[test]
fn discard_for_crystal_optional_skip_does_not_discard() {
    let mut state = state_with_choice(
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids: vec![CardId::from(PRIVATE_CARD)],
            optional: true,
        },
        2,
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert!(result.events.iter().any(|event| matches!(event,
        GameEvent::ChoiceResolved { chosen_description: Some(description), .. } if description == "Skip")));
    assert_eq!(state.players[0].hand, vec![CardId::from(PRIVATE_CARD)]);
    assert!(state.players[0].discard.is_empty());
}

#[test]
fn invocation_wound_choice_keeps_card_identity_private_and_discards_wound() {
    let mut state = state_with_choice(
        ChoiceResolution::InvocationDiscard {
            options: vec![InvocationOption {
                card_id: CardId::from(CARD_WOUND),
                is_wound: true,
                mana_color: ManaColor::Black,
            }],
        },
        1,
    );
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    let owner = to_client_state(&state, &state.players[0].id);
    assert_eq!(
        owner.players[0].pending.as_ref().unwrap().options[0],
        "Discard wound for Black mana"
    );
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert!(result.events.iter().any(|event| matches!(event,
        GameEvent::ChoiceResolved { chosen_description: Some(description), .. } if description == "Discard a card for Black mana")));
    assert!(state.players[0].hand.is_empty());
    assert_eq!(state.players[0].discard, vec![CardId::from(CARD_WOUND)]);
    assert_eq!(state.wound_pile_count, None);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .any(|mana| mana.color == ManaColor::Black));
}
