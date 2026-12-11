use mk_engine::{
    action_pipeline::apply_legal_action,
    effect_queue::{DrainResult, EffectQueue},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game,
    undo::UndoStack,
};
use mk_types::{
    effect::CardEffect,
    enums::{Hero, ManaColor, RoundPhase},
    ids::{CardId, SourceDieId},
    legal_action::LegalAction,
    pending::{ActivePending, ChoiceResolution, ContinuationEntry, PendingChoice},
    state::{GameState, SourceDie},
};
use mk_data::cards::{CARD_MANA_CLAIM, CARD_MARCH};

const TRAILING_SOURCE: &str = CARD_MARCH;
const BLUE_DIE: &str = "claim_blue";
const RED_DIE: &str = "claim_red";

fn source_die(id: &str, color: ManaColor) -> SourceDie {
    SourceDie {
        id: SourceDieId::from(id),
        color,
        is_depleted: false,
        taken_by_player_id: None,
    }
}

fn start(dice: Vec<SourceDie>) -> GameState {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice = dice;
    state.players[0].play_area = vec![CardId::from(TRAILING_SOURCE)];

    // Run an attributed sequence so the saved effect has a distinct source.
    // When a multi-die selection returns NeedsChoice, install it exactly as a
    // queue caller does; the remaining choices use enumerated actions below.
    let mut queue = EffectQueue::new();
    queue.push(
        CardEffect::ManaClaim { with_curse: false },
        Some(CardId::from(CARD_MANA_CLAIM)),
    );
    queue.push(
        CardEffect::GainMove { amount: 2 },
        Some(CardId::from(TRAILING_SOURCE)),
    );
    match queue.drain(&mut state, 0) {
        DrainResult::PendingSet => {}
        DrainResult::NeedsChoice {
            options,
            continuation,
            resolution,
        } => {
            state.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id: Some(CardId::from(CARD_MANA_CLAIM)),
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: continuation
                    .into_iter()
                    .map(|entry| ContinuationEntry {
                        effect: entry.effect,
                        source_card_id: entry.source_card_id,
                    })
                    .collect(),
                movement_bonus_applied: false,
                resolution,
            }));
        }
        DrainResult::Complete => panic!("Mana Claim must pause for a selection"),
    }
    state
}

fn assert_pending(state: &GameState, expect_mode: bool) {
    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected Mana Claim choice");
    };
    assert_eq!(choice.card_id.as_ref().map(CardId::as_str), Some(CARD_MANA_CLAIM));
    assert_eq!(choice.continuation.len(), 1);
    assert!(matches!(
        choice.continuation[0].effect,
        CardEffect::GainMove { amount: 2 }
    ));
    assert_eq!(
        choice.continuation[0]
            .source_card_id
            .as_ref()
            .map(CardId::as_str),
        Some(TRAILING_SOURCE)
    );
    assert!(if expect_mode {
        matches!(
            choice.resolution,
            ChoiceResolution::ManaClaimModeSelect { .. }
        )
    } else {
        matches!(
            choice.resolution,
            ChoiceResolution::ManaClaimDieSelect { .. }
        )
    });
    assert_eq!(state.players[0].move_points, 0);
}

fn resolve(state: &mut GameState, undo: &mut UndoStack, index: usize) {
    let action = LegalAction::ResolveChoice {
        choice_index: index,
    };
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "missing {action:?} in {:?}",
        legal.actions
    );
    apply_legal_action(state, undo, 0, &action, legal.epoch).unwrap();
}

#[test]
fn single_die_keeps_source_and_runs_continuation_after_mode() {
    let mut state = start(vec![source_die(BLUE_DIE, ManaColor::Blue)]);
    let mut undo = UndoStack::new();
    assert_pending(&state, true);
    resolve(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].move_points, 2);
    assert_eq!(state.players[0].pure_mana.len(), 3);
    assert!(!state.players[0].pending.has_active());
}

#[test]
fn choice_after_mana_claim_uses_its_own_card_source() {
    let mut state = start(vec![source_die(BLUE_DIE, ManaColor::Blue)]);
    let mut undo = UndoStack::new();
    let Some(ActivePending::Choice(choice)) = &mut state.players[0].pending.active else {
        panic!("expected Mana Claim mode choice");
    };
    choice.continuation[0].effect = CardEffect::Choice {
        options: vec![
            CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
            CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
        ],
    };

    resolve(&mut state, &mut undo, 0);
    let Some(ActivePending::Choice(choice)) = &state.players[0].pending.active else {
        panic!("expected the following card's choice");
    };
    assert_eq!(choice.card_id.as_ref().map(CardId::as_str), Some(TRAILING_SOURCE));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let action = LegalAction::ResolveChoice { choice_index: 0 };
    assert!(legal.actions.contains(&action));
    let result = apply_legal_action(&mut state, &mut undo, 0, &action, legal.epoch).unwrap();
    assert!(result.events.iter().any(|event| matches!(event,
        mk_types::events::GameEvent::ChoiceResolved { card_id: Some(card_id), .. }
            if card_id.as_str() == TRAILING_SOURCE)));
}

#[test]
fn multiple_dice_preserve_source_and_continuation_through_both_choices() {
    let mut state = start(vec![
        source_die(BLUE_DIE, ManaColor::Blue),
        source_die(RED_DIE, ManaColor::Red),
    ]);
    let mut undo = UndoStack::new();
    assert_pending(&state, false);
    resolve(&mut state, &mut undo, 1);
    assert_pending(&state, true);
    // Save/load between the two choices should preserve the continuation.
    state = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert_pending(&state, true);
    resolve(&mut state, &mut undo, 0);
    assert_eq!(state.players[0].move_points, 2);
    assert_eq!(state.players[0].pure_mana.len(), 3);
    assert!(state.players[0]
        .pure_mana
        .iter()
        .all(|token| token.color == ManaColor::Red));
    assert!(!state.players[0].pending.has_active());
}
