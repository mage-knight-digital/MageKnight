//! Baselines for Magic Talent basic (discard + color match + spell mana payment)
//! and powered (any legal mana source -> gain spell to discard) workflows (#1315).
use mk_engine::{
    action_pipeline::apply_legal_action, effect_queue::EffectQueue,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_solo_game, undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{BasicManaColor, Hero, ManaColor, RoundPhase},
    ids::CardId,
    legal_action::LegalAction,
    pending::{
        ActivePending, ChoiceResolution, ContinuationEntry, EffectMode, MagicTalentSpellEntry,
        PendingChoice,
    },
    state::{GameState, ManaToken, ManaTokenSource},
};
use serde_json::{json, Value};
use mk_data::cards::{
    CARD_FIREBALL, CARD_MAGIC_TALENT, CARD_MARCH, CARD_MIND_READ, CARD_PROMISE, CARD_RESTORATION,
    CARD_TREMOR, CARD_UNDERGROUND_TRAVEL, CARD_WINGS_OF_WIND,
};


const SCENARIO_BASIC_ZERO: &str = "basic_zero";
const SCENARIO_POWERED_ZERO: &str = "powered_zero";
const SCENARIO_BASIC_ONE_NESTED: &str = "basic_one_nested";
const SCENARIO_BASIC_MULTIPLE_NESTED: &str = "basic_multiple_nested";
const SCENARIO_BASIC_MULTIPLE_DISCARDS: &str = "basic_multiple_discards";
const SCENARIO_POWERED_ONE: &str = "powered_one";
const SCENARIO_POWERED_MULTIPLE: &str = "powered_multiple";
const SCENARIO_NESTED_CONTINUATION: &str = "nested_continuation";
const SCENARIO_BASIC_MULTIPLE_SECOND: &str = "basic_multiple_second";
const SCENARIO_POWERED_MULTIPLE_SECOND: &str = "powered_multiple_second";

fn token(color: ManaColor) -> ManaToken {
    ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }
}

fn setup(spells: &[&str], powered: bool) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    state.players[0].hand = [CARD_MAGIC_TALENT, CARD_PROMISE]
        .into_iter()
        .map(CardId::from)
        .collect();
    state.offers.spells = spells.iter().map(|id| CardId::from(*id)).collect();
    state.decks.spell_deck = vec![CardId::from(CARD_RESTORATION)];
    if powered {
        state.players[0].pure_mana.push(token(ManaColor::Blue));
        state.players[0].pure_mana.push(token(ManaColor::Red));
    } else {
        state.players[0].pure_mana.push(token(ManaColor::White));
    }
    state
}

fn setup_multi_discard(spells: &[&str]) -> GameState {
    let mut state = setup(spells, false);
    state.players[0].hand.push(CardId::from(CARD_MARCH));
    state.players[0].pure_mana.push(token(ManaColor::Green));
    state
}

fn snapshot(state: &GameState, undo: &UndoStack, events: Value) -> Value {
    json!({ "state": state, "legal": enumerate_legal_actions_with_undo(state, 0, undo),
      "events": events, "undo_depth": undo.depth(), "checkpoint": undo.is_checkpoint_active(), "undo_state": undo.peek_snapshot() })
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
        let bytes = serde_json::to_vec(state).unwrap();
        let restored: GameState = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            serde_json::to_value(&*state).unwrap()
        );
        *state = restored;
    }
}

fn run_trace(mut state: GameState, powered: bool, first_choice: usize) -> Vec<Value> {
    let mut undo = UndoStack::new();
    let mut trace = vec![snapshot(&state, &undo, json!([]))];
    let id = CardId::from(CARD_MAGIC_TALENT);
    let action = if powered {
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: id,
            mana_color: Some(BasicManaColor::Blue),
        }
    } else {
        LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: id,
        }
    };
    step(&mut state, &mut undo, action, &mut trace);
    let mut choice_index = first_choice;
    while state.players[0].pending.has_active() {
        step(
            &mut state,
            &mut undo,
            LegalAction::ResolveChoice { choice_index },
            &mut trace,
        );
        choice_index = 0;
    }
    trace
}

fn play_trace(spells: &[&str], powered: bool, first_choice: usize) -> Vec<Value> {
    run_trace(setup(spells, powered), powered, first_choice)
}

fn zero_trace(powered: bool) -> Value {
    let mut state = setup(&[], powered);
    let mut queue = EffectQueue::new();
    queue.push(
        if powered {
            CardEffect::MagicTalentPowered
        } else {
            CardEffect::MagicTalentBasic
        },
        Some(CardId::from(CARD_MAGIC_TALENT)),
    );
    let result = format!("{:?}", queue.drain(&mut state, 0));
    json!({"result": result, "snapshot": snapshot(&state, &UndoStack::new(), json!([]))})
}

fn continuation_trace() -> Vec<Value> {
    let mut state = setup(&[CARD_MIND_READ, CARD_WINGS_OF_WIND], false);
    state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: Some(CardId::from(CARD_MAGIC_TALENT)),
        skill_id: None,
        unit_instance_id: None,
        options: vec![CardEffect::Noop; 2],
        continuation: vec![ContinuationEntry {
            effect: CardEffect::GainMove { amount: 2 },
            source_card_id: Some(CardId::from(CARD_MARCH)),
        }],
        movement_bonus_applied: false,
        resolution: ChoiceResolution::MagicTalentSpellSelect {
            spell_entries: vec![
                MagicTalentSpellEntry {
                    offer_index: 0,
                    spell_id: CardId::from(CARD_MIND_READ),
                    spell_color: BasicManaColor::White,
                    mode: EffectMode::Basic,
                },
                MagicTalentSpellEntry {
                    offer_index: 1,
                    spell_id: CardId::from(CARD_WINGS_OF_WIND),
                    spell_color: BasicManaColor::White,
                    mode: EffectMode::Basic,
                },
            ],
        },
    }));
    let mut undo = UndoStack::new();
    let mut trace = vec![snapshot(&state, &undo, json!([]))];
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
    trace
}

fn current_traces() -> Value {
    json!({
        SCENARIO_BASIC_ZERO: zero_trace(false),
        SCENARIO_POWERED_ZERO: zero_trace(true),
        SCENARIO_BASIC_ONE_NESTED: play_trace(&[CARD_MIND_READ], false, 0),
        SCENARIO_BASIC_MULTIPLE_NESTED: play_trace(&[CARD_MIND_READ, CARD_WINGS_OF_WIND], false, 0),
        SCENARIO_BASIC_MULTIPLE_DISCARDS: run_trace(
            setup_multi_discard(&[CARD_MIND_READ, CARD_UNDERGROUND_TRAVEL]),
            false,
            0,
        ),
        SCENARIO_POWERED_ONE: play_trace(&[CARD_FIREBALL], true, 0),
        SCENARIO_NESTED_CONTINUATION: continuation_trace(),
        SCENARIO_BASIC_MULTIPLE_SECOND: play_trace(&[CARD_MIND_READ, CARD_WINGS_OF_WIND], false, 1)
    })
}

#[test]
fn magic_talent_matches_main_baseline() {
    let actual = current_traces();
    let mut expected: Value =
        serde_json::from_str(include_str!("fixtures/magic_talent_main.json")).unwrap();
    // Legacy baseline assumed Tremor was Red; Tremor is Green per official card scans.
    // Corrected multi-Red and Green-Tremor behavior is asserted independently below.
    for key in [SCENARIO_POWERED_MULTIPLE, SCENARIO_POWERED_MULTIPLE_SECOND] {
        expected.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(actual, expected);
}

#[test]
fn powered_magic_talent_multiple_red_spells_and_green_tremor() {
    use mk_data::cards::CARD_FLAME_WALL;
    // Two Red spells (Fireball, Flame Wall) with Red mana -> pauses to choose which spell to gain.
    let mut state = setup(&[CARD_FIREBALL, CARD_FLAME_WALL], true);
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
        &mut trace,
    );
    assert!(state.players[0].pending.has_active());
    step(&mut state, &mut undo, LegalAction::ResolveChoice { choice_index: 1 }, &mut trace);
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].discard.contains(&CardId::from(CARD_FLAME_WALL)));

    // Red Fireball + Green Tremor with only Red mana -> auto-gains Fireball (Tremor is Green).
    let mut state = setup(&[CARD_FIREBALL, CARD_TREMOR], true);
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
        &mut trace,
    );
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].discard.contains(&CardId::from(CARD_FIREBALL)));
}

#[test]
fn powered_magic_talent_multiple_red_pause_resume_replenishes_top_from_deck_top() {
    use mk_data::cards::{CARD_FLAME_WALL, CARD_MANA_BOLT};
    let mut state = setup(&[CARD_FIREBALL, CARD_FLAME_WALL], true);
    state.decks.spell_deck = vec![CardId::from(CARD_MANA_BOLT), CardId::from(CARD_RESTORATION)];
    let mut undo = UndoStack::new();
    let mut trace = Vec::new();
    step(
        &mut state,
        &mut undo,
        LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_MAGIC_TALENT),
            mana_color: Some(BasicManaColor::Blue),
        },
        &mut trace,
    );
    assert!(state.players[0].pending.has_active());

    let bytes = serde_json::to_vec(&state).unwrap();
    let paused: GameState = serde_json::from_slice(&bytes).unwrap();

    for (choice_index, expected_gained, expected_remaining) in [
        (0, CARD_FIREBALL, CARD_FLAME_WALL),
        (1, CARD_FLAME_WALL, CARD_FIREBALL),
    ] {
        let mut resumed = paused.clone();
        let mut resumed_undo = undo.clone();
        let legal = enumerate_legal_actions_with_undo(&resumed, 0, &resumed_undo);
        let action = LegalAction::ResolveChoice { choice_index };
        assert!(legal.actions.contains(&action), "{action:?} not in {:?}", legal.actions);
        apply_legal_action(&mut resumed, &mut resumed_undo, 0, &action, legal.epoch).unwrap();

        assert!(!resumed.players[0].pending.has_active());
        assert!(resumed.players[0].discard.contains(&CardId::from(expected_gained)));
        assert_eq!(
            resumed.offers.spells,
            vec![CardId::from(CARD_MANA_BOLT), CardId::from(expected_remaining)]
        );
        assert_eq!(resumed.decks.spell_deck, vec![CardId::from(CARD_RESTORATION)]);
        assert!(!resumed_undo.can_undo());
    }
}

#[test]
fn baseline_pauses_resume_with_the_same_results() {
    let baseline: Value =
        serde_json::from_str(include_str!("fixtures/magic_talent_main.json")).unwrap();
    // Exclude SCENARIO_POWERED_MULTIPLE / SCENARIO_POWERED_MULTIPLE_SECOND: both assumed Red
    // Tremor (excluded in magic_talent_matches_main_baseline) and recorded the pre-fix
    // bottom-append spell order; covered explicitly above.
    for scenario in [
        SCENARIO_BASIC_ONE_NESTED,
        SCENARIO_BASIC_MULTIPLE_NESTED,
        SCENARIO_BASIC_MULTIPLE_DISCARDS,
        SCENARIO_NESTED_CONTINUATION,
        SCENARIO_BASIC_MULTIPLE_SECOND,
    ] {
        let trace = baseline[scenario].as_array().unwrap();
        for index in 0..trace.len() - 1 {
            let mut state: GameState =
                serde_json::from_value(trace[index]["state"].clone()).unwrap();
            if !state.players[0].pending.has_active() {
                continue;
            }
            let mut undo = UndoStack::new();
            let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            let choice_index = usize::from(scenario.ends_with("_second") && index == 1);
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
