//! Call to Arms behavior captured before extraction and updated for spell payment.
use mk_engine::{
    action_pipeline::apply_legal_action, effect_queue::EffectQueue,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_solo_game, undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{BasicManaColor, Hero, ManaColor, RoundPhase, TimeOfDay, UnitState},
    ids::{CardId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    state::{GameState, ManaToken, ManaTokenSource, PlayerUnit},
};
use serde_json::{json, Value};
use mk_data::cards::{CARD_CALL_TO_ARMS, CARD_MARCH};
use mk_data::units::{
    UNIT_FORESTERS, UNIT_HERBALIST, UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_RED_CAPE_MONKS,
};
fn setup(units: &[&str], powered: bool, room: bool) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].hand = [CARD_CALL_TO_ARMS, CARD_MARCH].into_iter().map(CardId::from).collect();
    state.offers.units = units.iter().map(|id| UnitId::from(*id)).collect();
    state.decks.unit_deck = vec![UnitId::from(UNIT_RED_CAPE_MONKS)];
    if !room {
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from("unit_0"),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
    }
    state.source.dice.clear();
    state.players[0].pure_mana.push(ManaToken {
        color: ManaColor::White,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
    if powered {
        state.time_of_day = TimeOfDay::Night;
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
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
fn play_trace(units: &[&str], powered: bool, selections: &[usize]) -> Vec<Value> {
    let mut state = setup(units, powered, true);
    let mut undo = UndoStack::new();
    let mut trace = vec![snapshot(&state, &undo, json!([]))];
    let action = if powered {
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
            mana_color: Some(BasicManaColor::White),
        }
    } else {
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_CALL_TO_ARMS),
        }
    };
    step(&mut state, &mut undo, action, &mut trace);
    for &choice_index in selections {
        step(
            &mut state,
            &mut undo,
            LegalAction::ResolveChoice { choice_index },
            &mut trace,
        );
    }
    trace
}
fn no_eligible(powered: bool, room: bool, units: &[&str]) -> Value {
    let mut state = setup(units, powered, room);
    let mut queue = EffectQueue::new();
    queue.push(
        if powered {
            CardEffect::FreeRecruit
        } else {
            CardEffect::CallToArms
        },
        Some(CardId::from(CARD_CALL_TO_ARMS)),
    );
    json!({"result": format!("{:?}", queue.drain(&mut state, 0)), "snapshot": snapshot(&state, &UndoStack::new(), json!([]))})
}

const BASELINE_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/call_to_arms_main.json"
);
/// Set to rewrite the baseline from the current engine after an intended behavior change.
const UPDATE_BASELINE_ENV: &str = "MK_UPDATE_CALL_TO_ARMS_BASELINE";

fn baseline() -> Value {
    serde_json::from_str(include_str!("fixtures/call_to_arms_main.json")).unwrap()
}
#[test]
fn call_matches_main_baseline() {
    let actual = json!({"basic_none": no_eligible(false, true, &[UNIT_MAGIC_FAMILIARS]),
      "basic_single_ability": play_trace(&[UNIT_FORESTERS], false, &[0]),
      "basic_no_converted_ability": play_trace(&[UNIT_HERBALIST], false, &[0]),
      "basic_multiple_ability_first": play_trace(&[UNIT_PEASANTS], false, &[0, 0]),
      "basic_multiple_ability_last": play_trace(&[UNIT_PEASANTS], false, &[0, 1]),
      "basic_offer_second": play_trace(&[UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_FORESTERS], false, &[1]),
      "powered_none": no_eligible(true, false, &[UNIT_PEASANTS]),
      "powered_single": play_trace(&[UNIT_PEASANTS], true, &[]),
      "powered_multiple": play_trace(&[UNIT_MAGIC_FAMILIARS, UNIT_PEASANTS, UNIT_FORESTERS], true, &[1])
    });
    if std::env::var_os(UPDATE_BASELINE_ENV).is_some() {
        std::fs::write(BASELINE_PATH, serde_json::to_string(&actual).unwrap()).unwrap();
        return;
    }
    assert_eq!(actual, baseline());
}

#[test]
fn baseline_pauses_resume_with_the_same_results() {
    let baseline = baseline();
    for (scenario, choices) in [
        ("basic_single_ability", vec![(1, 0)]),
        ("basic_no_converted_ability", vec![(1, 0)]),
        ("basic_multiple_ability_first", vec![(1, 0), (2, 0)]),
        ("basic_multiple_ability_last", vec![(1, 0), (2, 1)]),
        ("basic_offer_second", vec![(1, 1)]),
        ("powered_multiple", vec![(1, 1)]),
    ] {
        let trace = baseline[scenario].as_array().unwrap();
        for (index, choice_index) in choices {
            let mut state: GameState =
                serde_json::from_value(trace[index]["state"].clone()).unwrap();
            let mut undo = UndoStack::new();
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let action = LegalAction::ResolveChoice { choice_index };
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
fn unit_and_ability_choices_preserve_attributed_continuation() {
    use mk_types::pending::{ActivePending, ContinuationEntry};
    let baseline = baseline();
    let mut state: GameState =
        serde_json::from_value(baseline["basic_multiple_ability_first"][1]["state"].clone())
            .unwrap();
    let Some(ActivePending::Choice(pending)) = state.players[0].pending.active.as_mut() else {
        panic!("expected choice")
    };
    pending.continuation.push(ContinuationEntry {
        effect: CardEffect::GainMove { amount: 2 },
        source_card_id: Some(CardId::from(CARD_MARCH)),
    });
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveChoice { choice_index: 0 },
        &mut trace,
    );
    let Some(ActivePending::Choice(pending)) = &state.players[0].pending.active else {
        panic!("expected ability choice")
    };
    assert_eq!(
        pending.continuation[0]
            .source_card_id
            .as_ref()
            .map(CardId::as_str),
        Some(CARD_MARCH)
    );
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveChoice { choice_index: 0 },
        &mut trace,
    );
    assert_eq!(state.players[0].move_points, 2);
}

#[test]
fn borrowed_ability_resumes_into_nested_continuation_choice() {
    use mk_types::pending::{ActivePending, ContinuationEntry};
    let baseline = baseline();
    let mut state: GameState =
        serde_json::from_value(baseline["basic_multiple_ability_first"][1]["state"].clone())
            .unwrap();
    let Some(ActivePending::Choice(pending)) = state.players[0].pending.active.as_mut() else {
        panic!("expected choice")
    };
    pending.continuation.push(ContinuationEntry {
        effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMana {
                    color: ManaColor::Red,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::Blue,
                    amount: 1,
                },
            ],
        },
        source_card_id: Some(CardId::from(CARD_MARCH)),
    });
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveChoice { choice_index: 0 },
        &mut trace,
    );
    step(
        &mut state,
        &mut undo,
        LegalAction::ResolveChoice { choice_index: 0 },
        &mut trace,
    );
    let Some(ActivePending::Choice(pending)) = &state.players[0].pending.active else {
        panic!("expected nested choice")
    };
    assert_eq!(pending.options.len(), 2);
    assert_eq!(pending.card_id.as_ref().map(CardId::as_str), Some(CARD_CALL_TO_ARMS));
}
