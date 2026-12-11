//! Broadcast choice narration must not fall back to owner-facing debug details.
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
    modifier::{ModifierDuration, ModifierEffect, ModifierScope, ShapeshiftTarget},
    pending::{ActivePending, ChoiceResolution, PendingChoice},
};
use mk_data::cards::{CARD_STAMINA, CARD_TRANQUILITY};
use mk_data::skills::SKILL_ARYTHEA_INVOCATION;

const PRIVATE_CARD: &str = CARD_STAMINA;

#[test]
fn undescribed_standard_effect_cannot_leak_its_private_debug_fields() {
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(PRIVATE_CARD)];
    let effect = CardEffect::ApplyModifier {
        effect: ModifierEffect::ShapeshiftActive {
            target_card_id: CardId::from(PRIVATE_CARD),
            target_type: ShapeshiftTarget::Attack,
            choice_index: None,
            combat_type: None,
            element: None,
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
    };
    assert!(effect.describe().is_none());
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: None,
        unit_instance_id: None,
        options: vec![effect],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let owner = to_client_state(&state, &state.players[0].id);
    let owner_label = &owner.players[0].pending.as_ref().unwrap().options[0];
    assert!(owner_label.contains(PRIVATE_CARD));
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
    let event = result
        .events
        .iter()
        .find(|event| matches!(event, GameEvent::ChoiceResolved { .. }))
        .expect("resolving the choice should emit a public event");
    let public_description = match event {
        GameEvent::ChoiceResolved {
            chosen_description, ..
        } => chosen_description.as_deref(),
        _ => unreachable!(),
    };
    assert!(
        !public_description
            .unwrap_or_default()
            .contains(PRIVATE_CARD),
        "public event leaked private owner label: {public_description:?}"
    );
}

#[test]
fn manual_choice_event_omits_private_card_and_skill_sources() {
    use mk_types::ids::SkillId;
    const PRIVATE_SKILL: &str = SKILL_ARYTHEA_INVOCATION;
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(PRIVATE_CARD)];
    state.players[0].skills.clear();
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(PRIVATE_CARD)),
        skill_id: Some(SkillId::from(PRIVATE_SKILL)),
        unit_instance_id: None,
        options: vec![CardEffect::GainMove { amount: 2 }],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let event = result
        .events
        .iter()
        .find(|event| matches!(event, GameEvent::ChoiceResolved { .. }))
        .unwrap();
    let serialized = serde_json::to_string(event).unwrap();
    assert!(
        !serialized.contains(PRIVATE_CARD),
        "private card source leaked: {serialized}"
    );
    assert!(
        !serialized.contains(PRIVATE_SKILL),
        "private skill source leaked: {serialized}"
    );
    assert!(serialized.contains("Move 2"));
}

#[test]
fn auto_resolved_event_omits_private_card_source() {
    use mk_engine::effect_queue::EffectQueue;
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = vec![CardId::from(PRIVATE_CARD)];
    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::Choice {
            options: vec![CardEffect::GainMove { amount: 2 }],
        },
        Some(CardId::from(PRIVATE_CARD)),
    );
    queue.drain(&mut state, 0);
    let event = state
        .event_buffer
        .iter()
        .find(|event| matches!(event, GameEvent::ChoiceResolved { .. }))
        .expect("auto-resolve should emit choice event");
    let serialized = serde_json::to_string(event).unwrap();
    assert!(
        !serialized.contains(PRIVATE_CARD),
        "private auto-resolution source leaked: {serialized}"
    );
    assert!(serialized.contains("Move 2"));
}

#[test]
fn auto_resolved_choice_emits_event_without_approved_description() {
    use mk_engine::effect_queue::EffectQueue;
    use mk_types::enums::Element;
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::Choice {
            options: vec![CardEffect::ApplyModifier {
                effect: ModifierEffect::HeroDamageReduction {
                    amount: 2,
                    elements: vec![Element::Physical],
                },
                duration: ModifierDuration::Combat,
                scope: ModifierScope::SelfScope,
            }],
        },
        None,
    );
    queue.drain(&mut state, 0);
    assert!(state.event_buffer.iter().any(|event| matches!(
        event,
        GameEvent::ChoiceResolved {
            chosen_description: None,
            ..
        }
    )));
}

#[test]
fn manual_choice_event_keeps_visible_card_and_skill_sources() {
    use mk_types::ids::SkillId;
    const PUBLIC_CARD: &str = CARD_TRANQUILITY;
    const PUBLIC_SKILL: &str = SKILL_ARYTHEA_INVOCATION;
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].play_area.push(CardId::from(PUBLIC_CARD));
    state.players[0].skills.push(SkillId::from(PUBLIC_SKILL));
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(PUBLIC_CARD)),
        skill_id: Some(SkillId::from(PUBLIC_SKILL)),
        unit_instance_id: None,
        options: vec![CardEffect::GainMove { amount: 2 }],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    let event = result
        .events
        .iter()
        .find(|event| matches!(event, GameEvent::ChoiceResolved { .. }))
        .unwrap();
    let serialized = serde_json::to_string(event).unwrap();
    assert!(serialized.contains(PUBLIC_CARD));
    assert!(serialized.contains(PUBLIC_SKILL));
    assert!(serialized.contains("Move 2"));
}

#[test]
fn manual_choice_event_keeps_public_skill_offer_source() {
    use mk_types::ids::SkillId;
    const OFFER_SKILL: &str = SKILL_ARYTHEA_INVOCATION;
    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].skills.clear();
    state.offers.common_skills.push(SkillId::from(OFFER_SKILL));
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: Some(SkillId::from(OFFER_SKILL)),
        unit_instance_id: None,
        options: vec![CardEffect::GainMove { amount: 2 }],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::Standard,
    }));
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert!(result.events.iter().any(|event| matches!(event,
        GameEvent::ChoiceResolved { skill_id: Some(id), .. } if id.as_str() == OFFER_SKILL
    )));
}
