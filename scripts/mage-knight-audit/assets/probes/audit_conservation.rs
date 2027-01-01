// Rulebook 206 and 453. On a fresh Tovak turn, one sideways Move transfers
// one non-Wound to the play area. The undo contract lives in engine-rs/AGENTS.md.
use mk_data::{cards::CARD_WOUND, tactics::TACTIC_GREAT_START};
use mk_engine::{
    action_pipeline::{apply_checked_action, CheckedApplyError},
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{Hero, SidewaysAs},
    legal_action::LegalAction as A,
    state::GameState,
};

fn start(seed: u32) -> (GameState, UndoStack) {
    let mut s = create_solo_game(seed, Hero::Tovak);
    place_initial_tiles(&mut s);
    let mut u = UndoStack::new();
    let e = s.action_epoch;
    apply_checked_action(
        &mut s,
        &mut u,
        0,
        &A::SelectTactic {
            tactic_id: TACTIC_GREAT_START.into(),
        },
        e,
    )
    .unwrap();
    (s, u)
}

#[test]
fn sideways_move_conserves_cards_and_undo_replays() {
    let mut checked = 0;
    for seed in 110..126 {
        let (original, stack) = start(seed);
        let menu = enumerate_legal_actions_with_undo(&original, 0, &stack).actions;
        let p = &original.players[0];
        for (hand_index, card_id) in p.hand.iter().enumerate() {
            assert_ne!(card_id.as_str(), CARD_WOUND);
            let action = A::PlayCardSideways {
                hand_index,
                card_id: card_id.clone(),
                sideways_as: SidewaysAs::Move,
            };
            if !menu.contains(&action) {
                // A shared representative must actually point at another copy.
                assert!(
                    menu.iter().any(|other| matches!(other,
                        A::PlayCardSideways { hand_index: i, card_id: id, sideways_as: SidewaysAs::Move }
                        if *i != hand_index && id == card_id && p.hand.get(*i) == Some(card_id)
                    )),
                    "seed {seed} missing {action:?}"
                );
                continue;
            }
            let (mut s, mut u) = (original.clone(), stack.clone());
            let e = original.action_epoch;
            apply_checked_action(&mut s, &mut u, 0, &action, e).unwrap();
            let after = &s.players[0];
            let mut hand = p.hand.clone();
            hand.remove(hand_index);
            let mut played = p.play_area.clone();
            played.push(card_id.clone());
            assert_eq!(
                (&after.hand, &after.play_area, &after.deck, &after.discard),
                (&hand, &played, &p.deck, &p.discard),
                "seed {seed} {action:?}"
            );
            assert_eq!(after.move_points, p.move_points + 1);
            assert_eq!(s.rng, original.rng);
            assert_eq!(s.action_epoch, e + 1);
            let mut first = s.clone();
            apply_checked_action(&mut s, &mut u, 0, &A::Undo, e + 1).unwrap();
            assert_eq!(s.action_epoch, e + 2);
            let mut expected = original.clone();
            expected.action_epoch = e + 2;
            assert_eq!(u.depth(), stack.depth());
            assert!(
                serde_json::to_vec(&s).unwrap() == serde_json::to_vec(&expected).unwrap(),
                "undo drift seed {seed} {action:?}"
            );
            apply_checked_action(&mut s, &mut u, 0, &action, e + 2).unwrap();
            first.action_epoch = e + 3;
            assert!(
                serde_json::to_vec(&s).unwrap() == serde_json::to_vec(&first).unwrap(),
                "replay drift seed {seed} {action:?}"
            );
            checked += 1;
        }
    }
    assert!(checked >= 16);
    println!("{checked} independent play, undo and replay branches");
}
#[test]
fn wrong_card_same_epoch_is_atomic() {
    for seed in 110..126 {
        let (mut s, mut u) = start(seed);
        let depth = u.depth();
        let e = s.action_epoch;
        let invalid = A::PlayCardSideways {
            hand_index: 0,
            card_id: CARD_WOUND.into(),
            sideways_as: SidewaysAs::Move,
        };
        assert_ne!(s.players[0].hand[0].as_str(), CARD_WOUND);
        // First isolate the ID mismatch, then exercise the Wound rule with a matching ID.
        for wound_in_hand in [false, true] {
            if wound_in_hand {
                s.players[0].hand[0] = CARD_WOUND.into();
            }
            let before = serde_json::to_vec(&s).unwrap();
            let result = apply_checked_action(&mut s, &mut u, 0, &invalid, e);
            assert!(
                matches!(result, Err(CheckedApplyError::ActionNotLegal)),
                "expected ActionNotLegal, seed {seed}, wound_in_hand={wound_in_hand}, got {result:?}"
            );
            assert_eq!(depth, u.depth());
            assert!(
                before == serde_json::to_vec(&s).unwrap(),
                "rejection mutated state, seed {seed}, wound_in_hand={wound_in_hand}"
            );
        }
    }
}
