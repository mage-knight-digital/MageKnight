// Example independent experiment. The two play areas are in different orders by
// design. Compare only resources and zones whose order should be unchanged.
use mk_data::tactics::TACTIC_GREAT_START;
use mk_engine::{
    action_pipeline::apply_checked_action,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::{create_solo_game, place_initial_tiles},
    undo::UndoStack,
};
use mk_types::{
    enums::{Hero, SidewaysAs},
    ids::CardId,
    legal_action::LegalAction as A,
    state::GameState,
};
fn play_pair(start: &GameState, history: &UndoStack, order: [&CardId; 2]) -> GameState {
    let mut s = start.clone();
    let mut u = history.clone();
    for id in order {
        let action=enumerate_legal_actions_with_undo(&s,0,&u).actions.into_iter().find(|a|matches!(a,A::PlayCardSideways{card_id,sideways_as:SidewaysAs::Move,..} if card_id==id)).unwrap();
        let epoch = s.action_epoch;
        apply_checked_action(&mut s, &mut u, 0, &action, epoch).unwrap();
    }
    assert_eq!(s.players[0].move_points, start.players[0].move_points + 2);
    assert_eq!(s.players[0].hand.len() + 2, start.players[0].hand.len());
    assert_eq!(
        s.players[0].play_area[start.players[0].play_area.len()..],
        order.map(|id| id.clone())
    );
    assert_eq!(s.rng, start.rng);
    s
}
#[test]
fn reverse_sideways_pair_preserves_move_and_hand() {
    for seed in 210..226 {
        let mut s = create_solo_game(seed, Hero::Tovak);
        place_initial_tiles(&mut s);
        let mut u = UndoStack::new();
        let epoch = s.action_epoch;
        apply_checked_action(
            &mut s,
            &mut u,
            0,
            &A::SelectTactic {
                tactic_id: TACTIC_GREAT_START.into(),
            },
            epoch,
        )
        .unwrap();
        let hand = &s.players[0].hand;
        let x = &hand[0];
        let y = hand.iter().find(|c| *c != x).unwrap();
        let first = play_pair(&s, &u, [x, y]);
        let second = play_pair(&s, &u, [y, x]);
        let a = &first.players[0];
        let b = &second.players[0];
        assert_eq!(
            (&a.hand, &a.deck, &a.discard, a.move_points),
            (&b.hand, &b.deck, &b.discard, b.move_points),
            "seed {seed}"
        );
    }
    println!("16 matched pairs, 32 branches");
}
