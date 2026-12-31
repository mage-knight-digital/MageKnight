use super::*;
use mk_data::cards::{CARD_MARCH, CARD_WOUND};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;

// =========================================================================
// Normal turn: moves
// =========================================================================

#[test]
fn move_targets_with_points() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].move_points = 5;
    let legal = enumerate_legal_actions(&state, 0);

    let moves: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::Move { .. }))
        .collect();
    assert!(
        !moves.is_empty(),
        "should have move targets with 5 move points"
    );
}

#[test]
fn no_move_targets_without_points() {
    let state = setup_game(vec![CARD_MARCH]);
    assert_eq!(state.players[0].move_points, 0);
    let legal = enumerate_legal_actions(&state, 0);

    let moves: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::Move { .. }))
        .collect();
    assert!(moves.is_empty());
}

#[test]
fn moves_sorted_by_coord() {
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0].move_points = 10;
    let legal = enumerate_legal_actions(&state, 0);

    let coords: Vec<(i32, i32)> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::Move { target, .. } => Some((target.q, target.r)),
            _ => None,
        })
        .collect();
    let mut sorted = coords.clone();
    sorted.sort();
    assert_eq!(coords, sorted, "move targets should be sorted by (q, r)");
}

// =========================================================================
// ChallengeRampaging
// =========================================================================

#[test]
fn challenge_rampaging_enumerated_for_adjacent_hex() {
    use mk_types::ids::EnemyTokenId;
    let mut state = setup_game(vec![CARD_MARCH]);
    // Place rampaging enemy with drawn token on adjacent hex (1,0)
    let hex = state.map.hexes.get_mut("1,0").unwrap();
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let challenges: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ChallengeRampaging { .. }))
        .collect();
    assert_eq!(challenges.len(), 1, "should enumerate 1 challenge");
    assert!(matches!(
        challenges[0],
        LegalAction::ChallengeRampaging {
            hex: HexCoord { q: 1, r: 0 }
        }
    ));
}

#[test]
fn no_challenge_without_drawn_enemies() {
    let mut state = setup_game(vec![CARD_MARCH]);
    // Rampaging type but no drawn enemy tokens
    let hex = state.map.hexes.get_mut("1,0").unwrap();
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);

    let legal = enumerate_legal_actions(&state, 0);
    let challenges: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ChallengeRampaging { .. }))
        .collect();
    assert!(challenges.is_empty(), "no challenge without drawn enemies");
}

#[test]
fn no_challenge_after_action() {
    use mk_types::ids::EnemyTokenId;
    let mut state = setup_game(vec![CARD_MARCH]);
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let hex = state.map.hexes.get_mut("1,0").unwrap();
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    let legal = enumerate_legal_actions(&state, 0);
    let challenges: Vec<_> = legal
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ChallengeRampaging { .. }))
        .collect();
    assert!(
        challenges.is_empty(),
        "no challenge after action this turn"
    );
}

#[test]
fn contract_challenge_rampaging_executable() {
    use mk_types::ids::EnemyTokenId;
    let mut state = setup_game(vec![CARD_MARCH]);
    let hex = state.map.hexes.get_mut("1,0").unwrap();
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    let undo = UndoStack::new();
    assert_all_executable(&state, &undo, 0);
}

#[test]
fn challenge_rampaging_only_adjacent_not_distance_2() {
    use crate::movement::tests::{grant_ambush_modifier, place_test_rampaging};
    let mut state = setup_game(vec![CARD_MARCH]);
    // Grant Ambush globally via real modifier; distance-2 enemy must still NOT be challengeable.
    grant_ambush_modifier(&mut state, ModifierScope::AllEnemies);
    place_test_rampaging(&mut state, HexCoord::new(2, 0), ENEMY_PROWLERS, 1);

    let legal_d2_only = enumerate_legal_actions(&state, 0);
    let challenges_d2: Vec<_> = legal_d2_only
        .actions
        .iter()
        .filter(|a| matches!(a, LegalAction::ChallengeRampaging { .. }))
        .collect();
    assert!(
        challenges_d2.is_empty(),
        "Rampaging Ambush enemy at distance 2 must not be challengeable"
    );

    // Place rampaging enemy at distance 1 (1,0) — only distance 1 is challengeable.
    place_test_rampaging(&mut state, HexCoord::new(1, 0), ENEMY_PROWLERS, 2);

    let legal_both = enumerate_legal_actions(&state, 0);
    let challenges_both: Vec<_> = legal_both
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ChallengeRampaging { hex } => Some(*hex),
            _ => None,
        })
        .collect();
    assert_eq!(challenges_both, vec![HexCoord::new(1, 0)]);
}

#[test]
fn move_allowed_after_playing_last_non_wound_card_with_empty_deck() {
    let mut state = setup_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].deck.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    crate::action_pipeline::apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 1,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
    assert!(state.players[0].deck.is_empty());
    assert_eq!(state.players[0].move_points, 2);

    let target = HexCoord::new(1, 0);
    let move_action = LegalAction::Move { target, cost: 2 };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&move_action),
        "Move must remain legal after playing the last non-wound card when only wounds remain in hand and deck is empty; got {:?}",
        legal.actions
    );

    let epoch = state.action_epoch;
    crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &move_action, epoch)
        .unwrap();
    assert_eq!(state.players[0].position, Some(target));
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn explore_allowed_after_playing_last_non_wound_card_with_empty_deck() {
    let mut state = setup_game(vec![CARD_WOUND, CARD_MARCH]);
    state.players[0].deck.clear();
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.map.tile_deck.countryside = vec![TileId::Countryside1];

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    crate::action_pipeline::apply_checked_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic {
            hand_index: 1,
            card_id: CardId::from(CARD_MARCH),
        },
        epoch,
    )
    .unwrap();

    assert_eq!(state.players[0].hand, vec![CardId::from(CARD_WOUND)]);
    assert!(state.players[0].deck.is_empty());
    assert_eq!(state.players[0].move_points, 2);

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let explore_action = legal
        .actions
        .iter()
        .find(|a| matches!(a, LegalAction::Explore { .. }))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "Explore must remain legal after playing the last non-wound card when only wounds remain in hand and deck is empty; got {:?}",
                legal.actions
            )
        });

    let tiles_before = state.map.tiles.len();
    let epoch = state.action_epoch;
    crate::action_pipeline::apply_checked_action(&mut state, &mut undo, 0, &explore_action, epoch)
        .unwrap();
    assert_eq!(state.map.tiles.len(), tiles_before + 1);
    assert_eq!(state.players[0].move_points, 0);
}

#[test]
fn move_and_explore_blocked_when_all_wounds_before_turn_requirement_met() {
    for empty_deck in [true, false] {
        let mut state = setup_game(vec![CARD_WOUND]);
        if empty_deck {
            state.players[0].deck.clear();
        } else {
            state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        }
        state.players[0].position = Some(HexCoord::new(1, 0));
        state.players[0].move_points = 4;
        state.map.tile_deck.countryside = vec![TileId::Countryside1];

        let legal = enumerate_legal_actions(&state, 0);
        assert!(
            !legal
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::Move { .. } | LegalAction::Explore { .. })),
            "Move and Explore must stay blocked before turn requirement is met (empty_deck={empty_deck}); got {:?}",
            legal.actions
        );
    }
}
