//! Book of Wisdom action-card behavior captured from main before the spell eligibility fix.
use mk_engine::{
    action_pipeline::apply_legal_action, effect_queue::EffectQueue,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_solo_game, undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, RoundPhase},
    ids::CardId,
    legal_action::LegalAction,
    pending::EffectMode,
    state::GameState,
};
use serde_json::{json, Value};
use mk_data::cards::{
    CARD_BLOOD_RAGE, CARD_BOOK_OF_WISDOM, CARD_FIREBALL, CARD_ICE_BOLT, CARD_INTIMIDATE,
    CARD_MARCH, CARD_RAGE, CARD_RESTORATION, CARD_TREMOR, CARD_WOUND,
};
fn setup(offer: &[&str], powered: bool) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = [CARD_BOOK_OF_WISDOM, CARD_WOUND, CARD_MARCH, CARD_RAGE]
        .into_iter()
        .map(CardId::from)
        .collect();
    if powered {
        state.offers.spells = offer.iter().map(|id| CardId::from(*id)).collect();
    } else {
        state.offers.advanced_actions = offer.iter().map(|id| CardId::from(*id)).collect();
    }
    state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)];
    state.decks.advanced_action_deck = vec![CardId::from(CARD_ICE_BOLT)];
    state.source.dice.clear();

    state
}
fn snapshot(state: &GameState, undo: &UndoStack, events: Value) -> Value {
    json!({"state": state, "legal": enumerate_legal_actions_with_undo(state, 0, undo), "events": events, "undo_depth": undo.depth(), "checkpoint": undo.is_checkpoint_active(), "undo_state": undo.peek_snapshot()})
}
fn step(state: &mut GameState, undo: &mut UndoStack, action: LegalAction, trace: &mut Vec<Value>) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "{action:?} not in {:?}",
        legal.actions
    );
    let result = apply_legal_action(state, undo, 0, &action, legal.epoch).unwrap();
    trace.push(snapshot(
        state,
        undo,
        serde_json::to_value(result.events).unwrap(),
    ));
    if state.players[0].pending.has_active() {
        let restored: GameState =
            serde_json::from_slice(&serde_json::to_vec(state).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            serde_json::to_value(&*state).unwrap()
        );
        *state = restored;
    }
}
fn play_trace(offer: &[&str], powered: bool, offer_choice: Option<usize>) -> Vec<Value> {
    let mut state = setup(offer, powered);
    let mut undo = UndoStack::new();
    let mut trace = vec![snapshot(&state, &undo, json!([]))];
    let action = if powered {
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mana_color: None,
        }
    } else {
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
        }
    };
    step(&mut state, &mut undo, action, &mut trace);
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveBookOfWisdom { selection_index: 2 },
        &mut trace,
    );
    if let Some(selection_index) = offer_choice {
        step(
            &mut state,
            &mut undo,
            LegalAction::ResolveBookOfWisdom { selection_index },
            &mut trace,
        );
    }
    trace
}
fn no_eligible() -> Value {
    let mut state = setup(&[CARD_BLOOD_RAGE], false);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::BookOfWisdom {
            mode: EffectMode::Basic,
        },
        Some(CardId::from(CARD_BOOK_OF_WISDOM)),
    );
    json!({"result": format!("{:?}", queue.drain(&mut state, 0)), "snapshot": snapshot(&state, &UndoStack::new(), json!([]))})
}
#[test]
fn book_matches_main_baseline() {
    let mut actual = json!({"no_eligible": no_eligible(), "basic_no_match": play_trace(&[CARD_ICE_BOLT], false, None), "basic_one": play_trace(&[CARD_BLOOD_RAGE], false, None), "basic_multiple_first": play_trace(&[CARD_BLOOD_RAGE, CARD_INTIMIDATE], false, Some(0)), "basic_multiple_second": play_trace(&[CARD_BLOOD_RAGE, CARD_INTIMIDATE], false, Some(1)), "powered_one": play_trace(&[CARD_FIREBALL], true, None)});
    let mut expected: Value =
        serde_json::from_str(include_str!("fixtures/book_of_wisdom_main.json")).unwrap();
    // Legacy baseline assumed Tremor was Red; Tremor is Green per official card scans.
    // Corrected multi-Red and Green-Tremor behavior is asserted independently below.
    expected.as_object_mut().unwrap().remove("powered_multiple_second");
    actual.as_object_mut().unwrap().remove("powered_multiple_second");
    assert_eq!(actual, expected);
}

#[test]
fn powered_book_of_wisdom_multiple_red_spells_and_green_tremor() {
    use mk_data::cards::CARD_FLAME_WALL;
    // Two Red spells (Fireball, Flame Wall) -> discarding Red Rage prompts selection, picking index 1 gains Flame Wall.
    let mut state = setup(&[CARD_FIREBALL, CARD_FLAME_WALL], true);
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mana_color: None,
        },
        &mut trace,
    );
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveBookOfWisdom { selection_index: 2 },
        &mut trace,
    );
    assert!(state.players[0].pending.has_active());
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveBookOfWisdom { selection_index: 1 },
        &mut trace,
    );
    assert!(!state.players[0].pending.has_active());
    assert_eq!(state.players[0].deck[0], CardId::from(CARD_FLAME_WALL));
    assert_eq!(state.players[0].crystals.red, 1);

    // Red Fireball + Green Tremor -> discarding Red Rage auto-selects Fireball (Tremor is Green, not Red).
    let mut state = setup(&[CARD_FIREBALL, CARD_TREMOR], true);
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            mana_color: None,
        },
        &mut trace,
    );
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveBookOfWisdom { selection_index: 2 },
        &mut trace,
    );
    assert!(
        !state.players[0].pending.has_active(),
        "unexpected pending: {:?}",
        state.players[0].pending.active
    );
    assert_eq!(state.players[0].deck[0], CardId::from(CARD_FIREBALL));
}

#[test]
fn baseline_pauses_resume_with_the_same_results() {
    let baseline: Value =
        serde_json::from_str(include_str!("fixtures/book_of_wisdom_main.json")).unwrap();
    for (scenario, choices) in [
        ("basic_no_match", vec![(1, 2)]),
        ("basic_one", vec![(1, 2)]),
        ("basic_multiple_first", vec![(1, 2), (2, 0)]),
        ("basic_multiple_second", vec![(1, 2), (2, 1)]),
        ("powered_one", vec![(1, 2)]),
    ] {
        let trace = baseline[scenario].as_array().unwrap();
        for (index, selection_index) in choices {
            let mut state: GameState =
                serde_json::from_value(trace[index]["state"].clone()).unwrap();
            let mut undo = UndoStack::new();
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let action = LegalAction::ResolveBookOfWisdom { selection_index };
            assert!(legal.actions.contains(&action), "{scenario} {index}");
            let result =
                apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
            assert_eq!(
                serde_json::to_value(&state).unwrap(),
                trace[index + 1]["state"],
                "{scenario} {index}"
            );
            assert_eq!(
                serde_json::to_value(result.events).unwrap(),
                trace[index + 1]["events"],
                "{scenario} {index}"
            );
        }
    }
}

#[test]
fn invalid_selection_restores_pending() {
    let baseline: Value =
        serde_json::from_str(include_str!("fixtures/book_of_wisdom_main.json")).unwrap();
    let trace = baseline["basic_multiple_first"].as_array().unwrap();
    for index in [1, 2] {
        let mut state: GameState = serde_json::from_value(trace[index]["state"].clone()).unwrap();
        let before = serde_json::to_value(&state).unwrap();
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let result = apply_legal_action(
            &mut state,
            &mut undo,
            0,
            &LegalAction::ResolveBookOfWisdom {
                selection_index: usize::MAX,
            },
            epoch,
        );
        assert!(result.is_err());
        assert_eq!(serde_json::to_value(&state).unwrap(), before);
    }
}
