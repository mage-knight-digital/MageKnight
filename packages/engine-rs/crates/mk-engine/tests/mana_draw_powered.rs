//! Mana Draw / Mana Pull powered: take Source dice, set their colors, gain tokens.
//!
//! Rules: Mana Pull O2 (two dice, one is enough), Mana Draw S6 (black allowed, gold not),
//! S7 (depleted dice may be taken), S8 (changed dice return at End of Turn unrerolled).

use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::create_solo_game;
use mk_engine::undo::UndoStack;
use mk_types::effect::CardEffect;
use mk_types::enums::{Hero, ManaColor, RoundPhase, TimeOfDay};
use mk_types::ids::{CardId, SourceDieId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};
use mk_types::state::{GameState, ManaToken, ManaTokenSource, SourceDie};
use mk_data::cards::{CARD_ARYTHEA_MANA_PULL, CARD_MANA_DRAW};

const RED_DIE: &str = "test_red_die";
const SECOND_RED_DIE: &str = "test_second_red_die";
const GREEN_DIE: &str = "test_green_die";
const BLUE_DIE: &str = "test_blue_die";
const WHITE_DIE: &str = "test_white_die";
const BLACK_DIE: &str = "test_black_die";

/// Color step option order: basic colors, then black (never gold).
const COLOR_RED: usize = 0;
const COLOR_BLUE: usize = 1;
const COLOR_GREEN: usize = 2;
const COLOR_WHITE: usize = 3;
const COLOR_BLACK: usize = 4;

fn setup(cards: &[&str]) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].hand = cards.iter().map(|card| CardId::from(*card)).collect();
    state.players[0].pure_mana.clear();
    state.players[0].crystals = Default::default();
    state.source.dice.clear();
    state
}

fn source_die(id: &str, color: ManaColor, is_depleted: bool) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted,
        taken_by_player_id: None,
    }
}

fn give_token(state: &mut GameState, color: ManaColor) {
    state.players[0].pure_mana.push(ManaToken {
        color,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });
}

fn legal_actions(state: &GameState, undo: &UndoStack) -> Vec<LegalAction> {
    enumerate_legal_actions_with_undo(state, 0, undo).actions
}

fn apply(state: &mut GameState, undo: &mut UndoStack, predicate: impl Fn(&LegalAction) -> bool) {
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    let action = legal
        .actions
        .iter()
        .find(|action| predicate(action))
        .unwrap_or_else(|| panic!("expected legal action, got {:?}", legal.actions));
    apply_legal_action(state, undo, 0, action, legal.epoch).unwrap();
}

fn play_powered(state: &mut GameState, undo: &mut UndoStack, card: &str) {
    apply(state, undo, |action| {
        matches!(
            action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == card
        )
    });
}

fn resolve_choice(state: &mut GameState, undo: &mut UndoStack, index: usize) {
    apply(
        state,
        undo,
        |action| matches!(action, LegalAction::ResolveChoice { choice_index } if *choice_index == index),
    );
}

fn has_pending(state: &GameState) -> bool {
    state.players[0].pending.has_active()
}

fn pending_choice(state: &GameState) -> &PendingChoice {
    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::Choice(choice)) => choice,
        other => panic!("expected a pending choice, got {other:?}"),
    }
}

fn can_play_powered(state: &GameState, undo: &UndoStack, card: &str) -> bool {
    legal_actions(state, undo).iter().any(|action| {
        matches!(
            action, LegalAction::PlayCardPowered { card_id, .. } if card_id.as_str() == card
        )
    })
}

fn die<'a>(state: &'a GameState, id: &str) -> &'a SourceDie {
    state
        .source
        .dice
        .iter()
        .find(|die| die.id.as_str() == id)
        .unwrap_or_else(|| panic!("die {id} missing"))
}

fn client_choice_labels(state: &GameState) -> Vec<String> {
    let view = to_client_state(state, &state.players[0].id);
    view.players[0]
        .pending
        .as_ref()
        .expect("pending choice")
        .options
        .clone()
}

fn token_colors(state: &GameState) -> Vec<ManaColor> {
    state.players[0]
        .pure_mana
        .iter()
        .map(|token| token.color)
        .collect()
}

#[test]
fn mana_pull_powered_takes_two_dice_with_one_token_each() {
    let mut state = setup(&[CARD_ARYTHEA_MANA_PULL]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(RED_DIE, ManaColor::Red, false),
        source_die(GREEN_DIE, ManaColor::Green, false),
        source_die(BLUE_DIE, ManaColor::Blue, false),
    ];
    give_token(&mut state, ManaColor::White);

    play_powered(&mut state, &mut undo, CARD_ARYTHEA_MANA_PULL);
    let mut steps = 0;
    while has_pending(&state) {
        resolve_choice(&mut state, &mut undo, 0);
        steps += 1;
        assert!(steps < 10, "Mana Pull choices did not terminate");
    }

    let player = &state.players[0];
    assert_eq!(
        player.pure_mana.len(),
        2,
        "one token per die: {:?}",
        player.pure_mana
    );
    assert_eq!(player.mana_draw_die_ids.len(), 2);
    assert_ne!(player.mana_draw_die_ids[0], player.mana_draw_die_ids[1]);
}

#[test]
fn mana_pull_powered_sets_each_die_to_its_own_chosen_color() {
    let mut state = setup(&[CARD_ARYTHEA_MANA_PULL]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(RED_DIE, ManaColor::Red, false),
        source_die(GREEN_DIE, ManaColor::Green, false),
        source_die(BLUE_DIE, ManaColor::Blue, false),
    ];
    give_token(&mut state, ManaColor::White);

    play_powered(&mut state, &mut undo, CARD_ARYTHEA_MANA_PULL);
    resolve_choice(&mut state, &mut undo, 1); // green die
    resolve_choice(&mut state, &mut undo, COLOR_WHITE);
    // The green die is gone from the second pick: red and blue remain.
    match &pending_choice(&state).resolution {
        ChoiceResolution::ManaDrawDieSelect { die_ids, .. } => {
            let ids: Vec<&str> = die_ids.iter().map(|id| id.as_str()).collect();
            assert_eq!(ids, vec![RED_DIE, BLUE_DIE]);
        }
        other => panic!("expected second die selection, got {other:?}"),
    }
    resolve_choice(&mut state, &mut undo, 1); // blue die
    resolve_choice(&mut state, &mut undo, COLOR_RED);

    assert!(!has_pending(&state));
    assert_eq!(token_colors(&state), vec![ManaColor::White, ManaColor::Red]);
    assert_eq!(die(&state, GREEN_DIE).color, ManaColor::White);
    assert_eq!(die(&state, BLUE_DIE).color, ManaColor::Red);
    assert_eq!(die(&state, RED_DIE).color, ManaColor::Red);
    assert!(die(&state, RED_DIE).taken_by_player_id.is_none());
}

#[test]
fn mana_pull_powered_resolves_with_only_one_die() {
    let mut state = setup(&[CARD_ARYTHEA_MANA_PULL]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![source_die(GREEN_DIE, ManaColor::Green, false)];
    give_token(&mut state, ManaColor::White);

    assert!(can_play_powered(&state, &undo, CARD_ARYTHEA_MANA_PULL));
    play_powered(&mut state, &mut undo, CARD_ARYTHEA_MANA_PULL);
    // A single die skips the die step and goes straight to its color.
    assert!(matches!(
        pending_choice(&state).resolution,
        ChoiceResolution::ManaDrawTakeDie { .. }
    ));
    resolve_choice(&mut state, &mut undo, COLOR_BLUE);

    assert!(!has_pending(&state));
    assert_eq!(token_colors(&state), vec![ManaColor::Blue]);
    assert_eq!(state.players[0].mana_draw_die_ids.len(), 1);
}

#[test]
fn mana_draw_powered_lets_the_player_take_a_depleted_die() {
    let mut state = setup(&[CARD_MANA_DRAW]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(RED_DIE, ManaColor::Red, false),
        source_die(BLACK_DIE, ManaColor::Black, true),
    ];
    give_token(&mut state, ManaColor::White);

    play_powered(&mut state, &mut undo, CARD_MANA_DRAW);
    match &pending_choice(&state).resolution {
        ChoiceResolution::ManaDrawDieSelect { die_colors, .. } => {
            assert_eq!(die_colors, &vec![ManaColor::Red, ManaColor::Black]);
        }
        other => panic!("expected die selection, got {other:?}"),
    }
    assert_eq!(
        client_choice_labels(&state),
        ["Take Red die", "Take Black die"]
    );
    resolve_choice(&mut state, &mut undo, 1); // depleted black die
    assert_eq!(client_choice_labels(&state).len(), 5);
    resolve_choice(&mut state, &mut undo, COLOR_GREEN);

    assert_eq!(
        token_colors(&state),
        vec![ManaColor::Green, ManaColor::Green]
    );
    let taken = die(&state, BLACK_DIE);
    assert_eq!(taken.color, ManaColor::Green);
    assert!(!taken.is_depleted);
    assert_eq!(
        taken.taken_by_player_id.as_ref(),
        Some(&state.players[0].id)
    );
    assert!(die(&state, RED_DIE).taken_by_player_id.is_none());
}

#[test]
fn mana_draw_powered_offers_black_but_not_gold() {
    let mut state = setup(&[CARD_MANA_DRAW]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![source_die(RED_DIE, ManaColor::Red, false)];
    give_token(&mut state, ManaColor::White);

    play_powered(&mut state, &mut undo, CARD_MANA_DRAW);
    let colors: Vec<ManaColor> = pending_choice(&state)
        .options
        .iter()
        .map(|option| match option {
            CardEffect::GainMana { color, amount } => {
                assert_eq!(*amount, 2);
                *color
            }
            other => panic!("expected GainMana option, got {other:?}"),
        })
        .collect();
    assert_eq!(
        colors,
        vec![
            ManaColor::Red,
            ManaColor::Blue,
            ManaColor::Green,
            ManaColor::White,
            ManaColor::Black
        ]
    );

    resolve_choice(&mut state, &mut undo, COLOR_BLACK);
    assert_eq!(
        token_colors(&state),
        vec![ManaColor::Black, ManaColor::Black]
    );
    // Black is depleted by day, so the die returns to the Source depleted.
    assert!(die(&state, RED_DIE).is_depleted);
}

#[test]
fn mana_draw_powered_offers_interchangeable_dice_once() {
    let mut state = setup(&[CARD_MANA_DRAW]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(RED_DIE, ManaColor::Red, false),
        source_die(SECOND_RED_DIE, ManaColor::Red, false),
        source_die(GREEN_DIE, ManaColor::Green, false),
    ];
    give_token(&mut state, ManaColor::White);

    play_powered(&mut state, &mut undo, CARD_MANA_DRAW);
    match &pending_choice(&state).resolution {
        ChoiceResolution::ManaDrawDieSelect { die_ids, .. } => {
            let ids: Vec<&str> = die_ids.iter().map(|id| id.as_str()).collect();
            assert_eq!(ids, vec![RED_DIE, GREEN_DIE]);
        }
        other => panic!("expected die selection, got {other:?}"),
    }
}

#[test]
fn mana_draw_powered_is_not_playable_without_a_die_to_take() {
    let mut state = setup(&[CARD_MANA_DRAW, CARD_ARYTHEA_MANA_PULL]);
    let undo = UndoStack::new();
    give_token(&mut state, ManaColor::White);

    assert!(!can_play_powered(&state, &undo, CARD_MANA_DRAW));
    assert!(!can_play_powered(&state, &undo, CARD_ARYTHEA_MANA_PULL));

    // A die already taken by another effect isn't in the Source either.
    let mut taken = source_die(RED_DIE, ManaColor::Red, false);
    taken.taken_by_player_id = Some(state.players[0].id.clone());
    state.source.dice = vec![taken];
    assert!(!can_play_powered(&state, &undo, CARD_MANA_DRAW));
}

#[test]
fn mana_draw_powered_cannot_take_the_die_that_paid_for_it() {
    let mut state = setup(&[CARD_MANA_DRAW]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![source_die(WHITE_DIE, ManaColor::White, false)];

    // The white die is the only way to power the card, and then nothing is left to take.
    assert!(!can_play_powered(&state, &undo, CARD_MANA_DRAW));

    state
        .source
        .dice
        .push(source_die(RED_DIE, ManaColor::Red, false));
    assert!(can_play_powered(&state, &undo, CARD_MANA_DRAW));
    play_powered(&mut state, &mut undo, CARD_MANA_DRAW);
    // The red die is the only one left, so the color step comes straight away.
    match &pending_choice(&state).resolution {
        ChoiceResolution::ManaDrawTakeDie { die_id, .. } => assert_eq!(die_id.as_str(), RED_DIE),
        other => panic!("expected the red die's color step, got {other:?}"),
    }
}

#[test]
fn mana_pull_powered_dice_keep_their_colors_through_end_of_turn() {
    let mut state = setup(&[CARD_ARYTHEA_MANA_PULL]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(RED_DIE, ManaColor::Red, false),
        source_die(GREEN_DIE, ManaColor::Green, false),
        source_die(BLUE_DIE, ManaColor::Blue, false),
    ];
    give_token(&mut state, ManaColor::White);

    play_powered(&mut state, &mut undo, CARD_ARYTHEA_MANA_PULL);
    resolve_choice(&mut state, &mut undo, 0); // red die
    resolve_choice(&mut state, &mut undo, COLOR_BLUE);
    resolve_choice(&mut state, &mut undo, 0); // green die
    resolve_choice(&mut state, &mut undo, COLOR_WHITE);
    let rng_before = state.rng;

    apply(&mut state, &mut undo, |action| {
        matches!(action, LegalAction::EndTurn)
    });

    for (id, color) in [(RED_DIE, ManaColor::Blue), (GREEN_DIE, ManaColor::White)] {
        let returned = die(&state, id);
        assert_eq!(returned.color, color, "{id} was rerolled");
        assert!(returned.taken_by_player_id.is_none(), "{id} not returned");
    }
    assert_eq!(die(&state, BLUE_DIE).color, ManaColor::Blue);
    assert!(state.players[0].mana_draw_die_ids.is_empty());
    assert_eq!(
        state.rng.counter, rng_before.counter,
        "no die reroll should consume RNG"
    );
}

#[test]
fn mana_pull_powered_choices_stay_undoable() {
    let mut state = setup(&[CARD_ARYTHEA_MANA_PULL]);
    let mut undo = UndoStack::new();
    state.source.dice = vec![
        source_die(RED_DIE, ManaColor::Red, false),
        source_die(GREEN_DIE, ManaColor::Green, false),
    ];
    give_token(&mut state, ManaColor::White);
    let before = state.clone();

    play_powered(&mut state, &mut undo, CARD_ARYTHEA_MANA_PULL);
    resolve_choice(&mut state, &mut undo, 0);
    resolve_choice(&mut state, &mut undo, COLOR_BLUE);
    resolve_choice(&mut state, &mut undo, COLOR_WHITE); // last die: color step only

    assert!(!has_pending(&state));
    assert!(!undo.is_checkpoint_active());
    while legal_actions(&state, &undo)
        .iter()
        .any(|a| matches!(a, LegalAction::Undo))
    {
        apply(&mut state, &mut undo, |action| {
            matches!(action, LegalAction::Undo)
        });
    }
    assert_eq!(state.players[0].hand, before.players[0].hand);
    assert_eq!(token_colors(&state), vec![ManaColor::White]);
    assert!(state.players[0].mana_draw_die_ids.is_empty());
    assert!(state
        .source
        .dice
        .iter()
        .all(|d| d.taken_by_player_id.is_none()));
}
