use mk_data::enemies::{ENEMY_CENTAUR_OUTRIDERS, ENEMY_DIGGERS, ENEMY_PROWLERS};
use mk_data::enemy_piles::{draw_faction_enemy_or_substitute, format_enemy_token_id};
use mk_engine::{setup::create_solo_game, undo::UndoStack};
use mk_types::enums::{EnemyColor, Faction, Hero};
use mk_types::ids::EnemyTokenId;
use mk_types::state::GameState;

#[test]
fn restoring_a_snapshot_replays_regular_substitution_and_discard_shuffle() {
    let token = |id, index| EnemyTokenId::from(format_enemy_token_id(id, index));
    let other = token(ENEMY_CENTAUR_OUTRIDERS, 1);
    let regular = [token(ENEMY_DIGGERS, 2), token(ENEMY_PROWLERS, 3)];
    let draw = |state: &mut GameState| {
        draw_faction_enemy_or_substitute(
            &mut state.enemy_tokens,
            EnemyColor::Green,
            Faction::DarkCrusaders,
            &mut state.rng,
        )
        .unwrap()
    };

    let mut state = create_solo_game(42, Hero::Arythea);
    state.enemy_tokens.clear();
    state.enemy_tokens.green_discard = vec![regular[0].clone(), other.clone(), regular[1].clone()];
    let mut undo = UndoStack::new();
    undo.save(&state);
    let initial_rng = state.rng;
    let result = draw(&mut state);
    assert_eq!(result.printed_faction, None);
    assert!(regular.contains(&result.token_id));
    assert_eq!(state.enemy_tokens.green_discard, [other]);
    assert_eq!(state.rng.counter, initial_rng.counter + 1);
    let after = state.enemy_tokens.clone();
    let after_rng = state.rng;

    assert!(undo.restore_preserving_epoch(&mut state));
    assert_eq!(state.rng, initial_rng);
    assert_eq!(draw(&mut state), result);
    assert_eq!(state.rng, after_rng);
    assert_eq!(state.enemy_tokens, after);
}
