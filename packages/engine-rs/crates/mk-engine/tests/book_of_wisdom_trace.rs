//! Book of Wisdom action-card behavior captured from main before the spell eligibility fix.
use mk_engine::{
    action_pipeline::apply_legal_action, effect_queue::EffectQueue,
    legal_actions::enumerate_legal_actions_with_undo, setup::create_solo_game, undo::UndoStack,
};
use mk_data::cards::{
    CARD_BLOOD_RAGE, CARD_BOOK_OF_WISDOM, CARD_FIREBALL, CARD_FLAME_WALL, CARD_ICE_BOLT,
    CARD_INTIMIDATE, CARD_MARCH, CARD_RAGE, CARD_RESTORATION, CARD_SNOWSTORM, CARD_TREMOR,
    CARD_WOUND,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor, RoundPhase},
    ids::CardId,
    legal_action::LegalAction,
    pending::EffectMode,
    state::{GameState, ManaTokenSource},
};
use serde_json::{json, Value};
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
const BASELINE_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/book_of_wisdom_main.json"
);
/// Set to rewrite the baseline from the current engine after an intended behavior change.
const UPDATE_BASELINE_ENV: &str = "MK_UPDATE_BOOK_OF_WISDOM_BASELINE";

#[test]
fn book_matches_main_baseline() {
    let mut actual = json!({"no_eligible": no_eligible(), "basic_no_match": play_trace(&[CARD_ICE_BOLT], false, None), "basic_one": play_trace(&[CARD_BLOOD_RAGE], false, None), "basic_multiple_first": play_trace(&[CARD_BLOOD_RAGE, CARD_INTIMIDATE], false, Some(0)), "basic_multiple_second": play_trace(&[CARD_BLOOD_RAGE, CARD_INTIMIDATE], false, Some(1)), "powered_one": play_trace(&[CARD_FIREBALL], true, None)});
    if std::env::var_os(UPDATE_BASELINE_ENV).is_some() {
        std::fs::write(BASELINE_PATH, serde_json::to_string(&actual).unwrap()).unwrap();
        return;
    }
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
    // Two Red spells (Fireball, Flame Wall) -> discarding Red Rage prompts selection, picking index 1 gains Flame Wall to hand.
    let mut state = setup(&[CARD_FIREBALL, CARD_FLAME_WALL], true);
    let deck_top_before = state.players[0].deck.first().cloned();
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
    assert!(state.players[0].hand.contains(&CardId::from(CARD_FLAME_WALL)));
    assert_eq!(state.players[0].deck.first().cloned(), deck_top_before);
    assert_eq!(state.players[0].crystals.red, 1);

    // Red Fireball + Green Tremor -> discarding Red Rage auto-selects Fireball to hand and grants red crystal (Tremor is Green, not Red).
    let mut state = setup(&[CARD_FIREBALL, CARD_TREMOR], true);
    let deck_top_before = state.players[0].deck.first().cloned();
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
    assert!(state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
    assert_eq!(state.players[0].deck.first().cloned(), deck_top_before);
    assert_eq!(state.players[0].crystals.red, 1);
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

#[test]
fn basic_book_of_wisdom_gains_aa_to_hand_and_is_playable_same_turn() {
    // Single-match: only CARD_INTIMIDATE matches Red CARD_RAGE (playable basic outside combat).
    {
        let mut state = setup(&[CARD_ICE_BOLT, CARD_INTIMIDATE], false);
        let deck_top_before = state.players[0].deck.first().cloned();
        let mut undo = UndoStack::new();
        let mut trace = Vec::new();
        step(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BOOK_OF_WISDOM),
            },
            &mut trace,
        );
        step(
            &mut state,
            &mut undo,
            LegalAction::ResolveBookOfWisdom { selection_index: 2 },
            &mut trace,
        );
        assert!(!state.players[0].pending.has_active());
        assert!(state.players[0].hand.contains(&CardId::from(CARD_INTIMIDATE)));
        assert!(!state.players[0].discard.contains(&CardId::from(CARD_INTIMIDATE)));
        assert_eq!(state.players[0].deck.first().cloned(), deck_top_before);
        assert!(state.players[0].removed_cards.contains(&CardId::from(CARD_RAGE)));
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let gained_idx = state.players[0]
            .hand
            .iter()
            .position(|id| id.as_str() == CARD_INTIMIDATE)
            .unwrap();
        assert!(
            legal.actions.contains(&LegalAction::PlayCardBasic {
                hand_index: gained_idx,
                card_id: CardId::from(CARD_INTIMIDATE),
            }),
            "expected gained AA to be immediately playable: {:?}",
            legal.actions
        );
    }

    // Multi-match: choose index 1 (CARD_INTIMIDATE) among [CARD_BLOOD_RAGE, CARD_INTIMIDATE].
    {
        let mut state = setup(&[CARD_BLOOD_RAGE, CARD_INTIMIDATE], false);
        let deck_top_before = state.players[0].deck.first().cloned();
        let mut undo = UndoStack::new();
        let mut trace = Vec::new();
        step(
            &mut state,
            &mut undo,
            LegalAction::PlayCardBasic {
                hand_index: 0,
                card_id: CardId::from(CARD_BOOK_OF_WISDOM),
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
        assert!(state.players[0].hand.contains(&CardId::from(CARD_INTIMIDATE)));
        assert!(!state.players[0].discard.contains(&CardId::from(CARD_INTIMIDATE)));
        assert_eq!(state.players[0].deck.first().cloned(), deck_top_before);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        let gained_idx = state.players[0]
            .hand
            .iter()
            .position(|id| id.as_str() == CARD_INTIMIDATE)
            .unwrap();
        assert!(
            legal.actions.contains(&LegalAction::PlayCardBasic {
                hand_index: gained_idx,
                card_id: CardId::from(CARD_INTIMIDATE),
            }),
            "expected gained AA to be immediately playable: {:?}",
            legal.actions
        );
    }
}

#[test]
fn powered_book_of_wisdom_single_match_gains_spell_to_hand_and_crystal() {
    let mut state = setup(&[CARD_SNOWSTORM, CARD_FIREBALL, CARD_TREMOR], true);
    let deck_top_before = state.players[0].deck.first().cloned();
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
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
    assert_eq!(state.players[0].deck.first().cloned(), deck_top_before);
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(
        state.offers.spells,
        vec![
            CardId::from(CARD_RESTORATION),
            CardId::from(CARD_SNOWSTORM),
            CardId::from(CARD_TREMOR),
        ]
    );
    assert!(state.decks.spell_deck.is_empty());
    assert!(undo.is_checkpoint_active());
}

#[test]
fn powered_book_of_wisdom_multi_match_gains_spell_to_hand_and_crystal() {
    let mut state = setup(&[CARD_FIREBALL, CARD_FLAME_WALL], true);
    let deck_top_before = state.players[0].deck.first().cloned();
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
    assert!(state.players[0].hand.contains(&CardId::from(CARD_FLAME_WALL)));
    assert_eq!(state.players[0].deck.first().cloned(), deck_top_before);
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(
        state.offers.spells,
        vec![CardId::from(CARD_RESTORATION), CardId::from(CARD_FIREBALL)]
    );
    assert!(undo.is_checkpoint_active());
}

#[test]
fn powered_book_of_wisdom_single_match_crystal_overflow_grants_token() {
    let mut state = setup(&[CARD_SNOWSTORM, CARD_FIREBALL, CARD_TREMOR], true);
    state.players[0].crystals.red = 3;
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
    assert_eq!(state.players[0].crystals.red, 3);
    assert!(
        state.players[0].pure_mana.iter().any(|t| {
            t.color == ManaColor::Red && t.source == ManaTokenSource::Crystal
        }),
        "expected red Crystal overflow mana token, got {:?}",
        state.players[0].pure_mana
    );
}

#[test]
fn powered_book_of_wisdom_empty_deck_undo_round_trip() {
    // Single-match auto-select undo round-trip (two Undo steps unwind Resolve + PlayCardPowered).
    {
        let mut state = setup(&[CARD_SNOWSTORM, CARD_FIREBALL, CARD_TREMOR], true);
        state.decks.spell_deck.clear();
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
        assert!(state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
        assert_eq!(state.players[0].crystals.red, 1);
        assert!(undo.can_undo());

        // First Undo reverts ResolveBookOfWisdom auto-select back to SelectCard.
        step(&mut state, &mut undo, LegalAction::Undo, &mut trace);
        assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
        assert!(!state.players[0].hand.contains(&CardId::from(CARD_FIREBALL)));
        assert!(!state.players[0].removed_cards.contains(&CardId::from(CARD_RAGE)));
        assert_eq!(
            state.offers.spells,
            vec![
                CardId::from(CARD_SNOWSTORM),
                CardId::from(CARD_FIREBALL),
                CardId::from(CARD_TREMOR),
            ]
        );
        assert_eq!(state.players[0].crystals.red, 0);

        // Second Undo reverts PlayCardPowered and restores Book of Wisdom to hand.
        step(&mut state, &mut undo, LegalAction::Undo, &mut trace);
        assert!(state.players[0].hand.contains(&CardId::from(CARD_BOOK_OF_WISDOM)));
        assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
        assert!(!state.players[0].pending.has_active());
    }

    // Multi-match selection undo round-trip (three Undo steps unwind SelectFromOffer + SelectCard + PlayCardPowered).
    {
        let mut state = setup(&[CARD_FIREBALL, CARD_FLAME_WALL], true);
        state.decks.spell_deck.clear();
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
        step(
            &mut state,
            &mut undo,
            LegalAction::ResolveBookOfWisdom { selection_index: 1 },
            &mut trace,
        );
        assert!(state.players[0].hand.contains(&CardId::from(CARD_FLAME_WALL)));
        assert_eq!(state.players[0].crystals.red, 1);
        assert!(undo.can_undo());

        step(&mut state, &mut undo, LegalAction::Undo, &mut trace);
        assert!(!state.players[0].hand.contains(&CardId::from(CARD_FLAME_WALL)));
        assert_eq!(
            state.offers.spells,
            vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_FLAME_WALL)]
        );
        assert_eq!(state.players[0].crystals.red, 0);

        step(&mut state, &mut undo, LegalAction::Undo, &mut trace);
        assert!(state.players[0].hand.contains(&CardId::from(CARD_RAGE)));
        assert!(!state.players[0].removed_cards.contains(&CardId::from(CARD_RAGE)));

        step(&mut state, &mut undo, LegalAction::Undo, &mut trace);
        assert!(state.players[0].hand.contains(&CardId::from(CARD_BOOK_OF_WISDOM)));
        assert!(!state.players[0].pending.has_active());
    }
}

#[test]
fn powered_book_of_wisdom_no_matching_spell_still_grants_crystal() {
    let mut state = setup(&[CARD_SNOWSTORM, CARD_TREMOR], true);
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
    assert!(!state.players[0].pending.has_active());
    assert!(state.players[0].removed_cards.contains(&CardId::from(CARD_RAGE)));
    assert_eq!(state.players[0].crystals.red, 1);
    assert_eq!(
        state.offers.spells,
        vec![CardId::from(CARD_SNOWSTORM), CardId::from(CARD_TREMOR)]
    );
}
