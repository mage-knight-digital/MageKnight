use mk_engine::{
    action_pipeline::apply_legal_action, client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_two_player_game,
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, RoundPhase},
    events::GameEvent,
    ids::CardId,
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution, PendingChoice},
};
use mk_data::cards::CARD_STAMINA;

const PRIVATE_CARD: &str = CARD_STAMINA;

#[test]
fn discard_choice_public_event_describes_effect_without_revealing_card() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(PRIVATE_CARD)];
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::GainHealing { amount: 3 }],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::DiscardThenContinue {
            eligible_indices: vec![0],
            destination: mk_types::enums::HandCardDestination::Discard,
        },
    }));
    let owner = to_client_state(&state, &state.players[0].id);
    let label = &owner.players[0].pending.as_ref().unwrap().options[0];
    assert!(label.contains("Stamina") && label.contains("Heal"));
    let opponent = to_client_state(&state, &state.players[1].id);
    assert!(opponent.players[0]
        .pending
        .as_ref()
        .unwrap()
        .options
        .is_empty());
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let description = result
        .events
        .iter()
        .find_map(|event| match event {
            GameEvent::ChoiceResolved {
                chosen_description, ..
            } => chosen_description.as_deref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        description,
        CardEffect::GainHealing { amount: 3 }.describe().unwrap()
    );
    assert!(!description.contains("Stamina"));
}
