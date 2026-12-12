use super::*;
use mk_data::cards::CARD_MARCH;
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

fn place_rampaging_at(state: &mut GameState, coord: HexCoord, counter: u32) {
    let hex = state
        .map
        .hexes
        .entry(coord.key())
        .or_insert_with(|| HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: arrayvec::ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        });
    hex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, counter)),
        color: EnemyColor::Green,
        is_revealed: true,
    });
}

#[test]
fn challenge_rampaging_only_adjacent_not_distance_2() {
    use mk_types::ids::ModifierId;
    use mk_types::modifier::*;
    let mut state = setup_game(vec![CARD_MARCH]);
    // Grant Ambush globally via real modifier; distance-2 enemy must still NOT be challengeable.
    state.active_modifiers.push(ActiveModifier {
        id: ModifierId::from("test_ambush"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::AllEnemies,
        effect: ModifierEffect::GrantEnemyAbility {
            ability: EnemyAbilityType::Ambush,
        },
        created_at_round: 0,
        created_by_player_id: state.players[0].id.clone(),
    });

    place_rampaging_at(&mut state, HexCoord::new(2, 0), 1);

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
    place_rampaging_at(&mut state, HexCoord::new(1, 0), 2);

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
