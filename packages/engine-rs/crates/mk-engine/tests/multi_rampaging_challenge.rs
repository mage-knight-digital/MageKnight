//! Integration tests for challenging multiple adjacent rampaging enemy groups (#1027).
//!
//! Exercises the public checked action pipeline (`apply_checked_action`,
//! `enumerate_legal_actions_with_undo`, `to_client_state`, and `enemy_fortification`
//! indirectly via combat attack legality) without bypassing pipeline invariants.

use mk_data::{
    cards::{CARD_MARCH, CARD_RAGE},
    enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS, ENEMY_SWORDSMEN},
    enemy_piles::format_enemy_token_id,
    scenarios::{solo_conquest, SCENARIO_SOLO_CONQUEST},
};
use mk_engine::{
    action_pipeline::apply_checked_action,
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo,
    setup::create_solo_game_with_scenario,
    undo::UndoStack,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatPhase, EnemyColor, Hero, RampagingEnemyType, RoundPhase, SiteType,
        Terrain, TileId,
    },
    hex::HexCoord,
    ids::{CardId, EnemyTokenId, PlayerId},
    legal_action::LegalAction,
    modifier::{ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride},
    pending::{ActivePending, RampagingChallengeOrigin},
    state::{CityState, GameState, HexEnemy, HexState, PlayerFlags, Site},
};

const PLAYER_ID: &str = "player_0";
const KIND_CHALLENGE_RAMPAGING_SELECTION: &str = "challenge_rampaging_selection";

fn base_state() -> (GameState, UndoStack) {
    let mut state = create_solo_game_with_scenario(42, Hero::Arythea, solo_conquest(), SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    let origin = HexCoord::new(0, 0);
    state.players[0].position = Some(origin);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].deck.clear();
    state.players[0].discard.clear();
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].move_points = 0;
    state.combat = None;

    // Ensure a predictable flat plains neighborhood around (0, 0).
    for coord in [
        origin,
        HexCoord::new(1, 0),
        HexCoord::new(1, -1),
        HexCoord::new(0, -1),
        HexCoord::new(-1, 0),
        HexCoord::new(-1, 1),
        HexCoord::new(0, 1),
        HexCoord::new(2, 0),
        HexCoord::new(2, -1),
    ] {
        set_plains(&mut state, coord);
    }

    (state, UndoStack::new())
}

fn set_plains(state: &mut GameState, coord: HexCoord) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingA,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn place_rampaging(
    state: &mut GameState,
    coord: HexCoord,
    rampaging_type: RampagingEnemyType,
    enemy_id: &str,
    copy: u32,
    color: EnemyColor,
) {
    let hex = state.map.hexes.get_mut(&coord.key()).expect("hex exists");
    hex.rampaging_enemies.push(rampaging_type);
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
        color,
        is_revealed: true,
    });
}

fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    assert!(
        legal.actions.contains(&action),
        "expected action {:?} to be legal in {:?}",
        action,
        legal.actions
    );
    apply_checked_action(state, undo, 0, &action, epoch)
        .expect("checked action should succeed");
}

fn defeat_enemy_by_index_in_attack(state: &mut GameState, undo: &mut UndoStack, target_idx: usize) {
    while state.combat.as_ref().is_some_and(|c| c.phase != CombatPhase::Attack) {
        apply(state, undo, LegalAction::EndCombatPhase);
    }
    state.players[0].combat_accumulator.attack.normal += 50;
    state.players[0].combat_accumulator.attack.normal_elements.physical += 50;
    let legal = enumerate_legal_actions_with_undo(state, 0, undo);
    if legal.actions.contains(&LegalAction::SubsetSelect { index: target_idx }) {
        apply(state, undo, LegalAction::SubsetSelect { index: target_idx });
        if state.players[0].pending.has_active() {
            apply(state, undo, LegalAction::SubsetConfirm);
        }
    }
    apply(state, undo, LegalAction::ResolveAttack);
}

#[test]
fn single_adjacent_rampaging_enters_combat_immediately() {
    let (mut state, mut undo) = base_state();
    let hex_a = HexCoord::new(1, 0);
    place_rampaging(
        &mut state,
        hex_a,
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        1,
        EnemyColor::Green,
    );

    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: hex_a });

    assert!(state.players[0].pending.active.is_none());
    let combat = state.combat.as_ref().expect("single hex challenge enters combat directly");
    assert_eq!(combat.enemies.len(), 1);
    assert!(!combat.is_at_fortified_site);
    assert_eq!(combat.combat_hex_coord, Some(hex_a));
    assert!(!combat.enemies[0].is_required_for_conquest);
}

#[test]
fn two_hex_voluntary_challenge_confirm_fights_only_selected_hex() {
    let (mut state, mut undo) = base_state();
    let hex_a = HexCoord::new(0, -1);
    let hex_b = HexCoord::new(1, 0);
    place_rampaging(
        &mut state,
        hex_a,
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        1,
        EnemyColor::Green,
    );
    place_rampaging(
        &mut state,
        hex_b,
        RampagingEnemyType::OrcMarauder,
        ENEMY_DIGGERS,
        1,
        EnemyColor::Green,
    );

    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: hex_a });

    assert!(state.combat.is_none());
    let client = to_client_state(&state, &PlayerId::from(PLAYER_ID));
    let pending = client.players[0].pending.as_ref().expect("client pending info");
    assert_eq!(pending.kind, KIND_CHALLENGE_RAMPAGING_SELECTION);
    assert_eq!(pending.label, "Select additional rampaging enemies");

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal.actions,
        vec![
            LegalAction::AddRampagingHex { hex: hex_b },
            LegalAction::ConfirmRampagingChallenge,
            LegalAction::Undo,
        ]
    );

    apply(&mut state, &mut undo, LegalAction::ConfirmRampagingChallenge);
    assert!(state.players[0].pending.active.is_none());
    let combat = state.combat.as_ref().expect("combat started after confirm");
    assert_eq!(combat.enemies.len(), 1);
    assert_eq!(combat.enemies[0].enemy_id.as_str(), ENEMY_PROWLERS);
    // Unselected hex_b stays untouched on the map.
    assert_eq!(state.map.hexes[&hex_b.key()].enemies.len(), 1);
}

#[test]
fn two_hex_voluntary_challenge_add_last_hex_auto_confirms_and_grants_rep_for_both() {
    let (mut state, mut undo) = base_state();
    let hex_a = HexCoord::new(0, -1);
    let hex_b = HexCoord::new(1, 0);
    place_rampaging(
        &mut state,
        hex_a,
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        1,
        EnemyColor::Green,
    );
    place_rampaging(
        &mut state,
        hex_b,
        RampagingEnemyType::OrcMarauder,
        ENEMY_DIGGERS,
        1,
        EnemyColor::Green,
    );
    let initial_rep = state.players[0].reputation;

    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: hex_a });
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: hex_b });

    // Adding the last available hex auto-confirms immediately into combined combat.
    assert!(state.players[0].pending.active.is_none());
    let combat = state.combat.as_ref().expect("auto-confirmed combat");
    assert_eq!(combat.enemies.len(), 2);

    // Undo after auto-confirm rolls back to pending selection with hex_b available again.
    apply(&mut state, &mut undo, LegalAction::Undo);
    assert!(state.combat.is_none());
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.selected_hexes == vec![hex_a] && p.available_hexes == vec![hex_b]
    ));

    // Re-add hex_b, defeat both enemies (each defeat compacts the eligible target list),
    // and verify both hexes clear with +2 rep total.
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: hex_b });
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    if state.combat.is_some() {
        apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    }

    assert!(state.map.hexes[&hex_a.key()].enemies.is_empty());
    assert!(state.map.hexes[&hex_b.key()].enemies.is_empty());
    assert_eq!(state.players[0].reputation, initial_rep + 2);
}

#[test]
fn three_hex_voluntary_challenge_fights_subset_and_supports_per_step_undo() {
    let (mut state, mut undo) = base_state();
    let hex_a = HexCoord::new(-1, 0);
    let hex_b = HexCoord::new(0, -1);
    let hex_c = HexCoord::new(1, 0);
    place_rampaging(&mut state, hex_a, RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    place_rampaging(&mut state, hex_b, RampagingEnemyType::OrcMarauder, ENEMY_DIGGERS, 1, EnemyColor::Green);
    place_rampaging(&mut state, hex_c, RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 2, EnemyColor::Green);

    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: hex_a });
    // Sorted by (q, r): hex_b (0,-1) before hex_c (1,0).
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert_eq!(
        legal.actions,
        vec![
            LegalAction::AddRampagingHex { hex: hex_b },
            LegalAction::AddRampagingHex { hex: hex_c },
            LegalAction::ConfirmRampagingChallenge,
            LegalAction::Undo,
        ]
    );

    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: hex_b });
    assert!(state.combat.is_none());
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.selected_hexes == vec![hex_a, hex_b] && p.available_hexes == vec![hex_c]
    ));

    // Step 1 undo reverts AddRampagingHex(hex_b).
    apply(&mut state, &mut undo, LegalAction::Undo);
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.selected_hexes == vec![hex_a] && p.available_hexes == vec![hex_b, hex_c]
    ));

    // Step 2 undo reverts ChallengeRampaging(hex_a).
    apply(&mut state, &mut undo, LegalAction::Undo);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.combat.is_none());

    // Re-run and fight 2 of 3 (hex_a + hex_c).
    apply(&mut state, &mut undo, LegalAction::ChallengeRampaging { hex: hex_a });
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: hex_c });
    apply(&mut state, &mut undo, LegalAction::ConfirmRampagingChallenge);

    let combat = state.combat.as_ref().expect("combined 2-of-3 combat");
    assert_eq!(combat.enemies.len(), 2);
}

#[test]
fn provocation_with_optional_adjacent_rampaging_defers_combat_and_zeroes_move_points() {
    let (mut state, mut undo) = base_state();
    // Move (0,0) -> (1,0): common neighbor (1,-1) is provoked; (2,0) is unprovoked optional.
    let target = HexCoord::new(1, 0);
    let provoked = HexCoord::new(1, -1);
    let optional = HexCoord::new(2, 0);
    place_rampaging(&mut state, provoked, RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    place_rampaging(&mut state, optional, RampagingEnemyType::OrcMarauder, ENEMY_DIGGERS, 1, EnemyColor::Green);
    state.players[0].move_points = 5;

    apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });

    assert_eq!(state.players[0].position, Some(target));
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.combat.is_none());
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.selected_hexes == vec![provoked]
                && p.available_hexes == vec![optional]
                && p.origin == RampagingChallengeOrigin::Provocation
    ));

    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: optional });
    let combat = state.combat.as_ref().expect("provocation + optional combat");
    assert_eq!(combat.enemies.len(), 2);
}

#[test]
fn assault_with_optional_rampaging_keeps_garrison_fortified_and_rampaging_unfortified_for_conquest() {
    let (mut state, mut undo) = base_state();
    let keep_hex = HexCoord::new(1, 0);
    let optional_hex = HexCoord::new(2, 0);

    let hex = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    place_rampaging(&mut state, optional_hex, RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    state.players[0].move_points = 4;

    apply(&mut state, &mut undo, LegalAction::Move { target: keep_hex, cost: 2 });
    assert_eq!(state.players[0].move_points, 0);
    let client = to_client_state(&state, &PlayerId::from(PLAYER_ID));
    assert_eq!(
        client.players[0].pending.as_ref().unwrap().label,
        "Challenge rampaging enemies adjacent to assault"
    );

    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: optional_hex });
    let combat = state.combat.as_ref().expect("assault + rampaging combat");
    assert!(combat.is_at_fortified_site);
    assert_eq!(combat.enemies.len(), 2);
    assert!(combat.enemies[0].is_required_for_conquest);
    assert!(!combat.enemies[1].is_required_for_conquest);

    // Pure Ranged attack in RangedSiege phase can defeat the unfortified rampaging enemy
    // (index 1) but NOT the site-fortified garrison (index 0).
    state.players[0].combat_accumulator.attack.ranged = 10;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 10;
    apply(&mut state, &mut undo, LegalAction::SubsetSelect { index: 0 });
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, LegalAction::SubsetConfirm);
    }
    let legal_garrison = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !legal_garrison.actions.contains(&LegalAction::ResolveAttack),
        "Pure Ranged attack must not resolve against site-fortified garrison"
    );
    while state.combat.as_ref().is_some_and(|c| c.declared_attack_targets.is_some())
        || state.players[0].pending.has_active()
    {
        apply(&mut state, &mut undo, LegalAction::Undo);
    }

    apply(&mut state, &mut undo, LegalAction::SubsetSelect { index: 1 });
    if state.players[0].pending.has_active() {
        apply(&mut state, &mut undo, LegalAction::SubsetConfirm);
    }
    let legal_rampaging = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal_rampaging.actions.contains(&LegalAction::ResolveAttack),
        "Pure Ranged attack must resolve against unfortified voluntary rampaging enemy"
    );
    while state.combat.as_ref().is_some_and(|c| c.declared_attack_targets.is_some())
        || state.players[0].pending.has_active()
    {
        apply(&mut state, &mut undo, LegalAction::Undo);
    }
    state.players[0].combat_accumulator.attack.ranged = 0;
    state.players[0].combat_accumulator.attack.ranged_elements.physical = 0;

    // Defeat ONLY garrison -> Keep conquered while optional rampaging remains on map.
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 0);
    if state.combat.is_some() {
        apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    }
    assert!(
        state.map.hexes[&keep_hex.key()].site.as_ref().unwrap().is_conquered,
        "Keep should be conquered even though optional rampaging survived"
    );
    assert_eq!(state.map.hexes[&optional_hex.key()].enemies.len(), 1);
}

#[test]
fn assault_defeating_only_optional_rampaging_grants_rep_and_clears_hex_on_withdrawal() {
    let (mut state, mut undo) = base_state();
    let keep_hex = HexCoord::new(1, 0);
    let optional_hex = HexCoord::new(2, 0);

    let hex = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    place_rampaging(&mut state, optional_hex, RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    state.players[0].reputation = 0;
    state.players[0].move_points = 4;

    // Move into keep costs -1 rep (0 -> -1).
    apply(&mut state, &mut undo, LegalAction::Move { target: keep_hex, cost: 2 });
    let rep_after_assault = state.players[0].reputation;
    assert_eq!(rep_after_assault, -1);

    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: optional_hex });
    defeat_enemy_by_index_in_attack(&mut state, &mut undo, 1);
    if state.combat.is_some() {
        apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    }

    assert!(!state.map.hexes[&keep_hex.key()].site.as_ref().unwrap().is_conquered);
    assert!(state.map.hexes[&optional_hex.key()].enemies.is_empty());
    assert_eq!(state.players[0].reputation, rep_after_assault + 1);
}

#[test]
fn city_assault_reveal_checkpoint_blocks_undo_past_reveal_but_allows_undo_of_optional_rampaging() {
    let (mut state, mut undo) = base_state();
    let city_hex = HexCoord::new(1, 0);
    let opt_a = HexCoord::new(2, 0);
    let opt_b = HexCoord::new(2, -1);

    let hex = state.map.hexes.get_mut(&city_hex.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::City,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: Some(BasicManaColor::Blue),
        mine_color: None,
        deep_mine_colors: None,
    });
    state.cities.insert(
        city_hex.key(),
        CityState {
            color: BasicManaColor::Blue,
            garrison: Vec::new(),
            level: 5,
            secondary_color: None,
            partner_coord: None,
        },
    );
    place_rampaging(&mut state, opt_a, RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    place_rampaging(&mut state, opt_b, RampagingEnemyType::OrcMarauder, ENEMY_DIGGERS, 1, EnemyColor::Green);
    state.players[0].move_points = 4;

    apply(&mut state, &mut undo, LegalAction::Move { target: city_hex, cost: 2 });

    // City defender reveal sets checkpoint — cannot undo back past the city move.
    let legal_after_move = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_after_move.actions.contains(&LegalAction::Undo));
    // All drawn city defenders must already be revealed before deciding on optional rampaging hexes.
    let city_enemies = &state.map.hexes[&city_hex.key()].enemies;
    assert!(!city_enemies.is_empty());
    assert!(city_enemies.iter().all(|e| e.is_revealed));
    let client_after_move = to_client_state(&state, &PlayerId::from(PLAYER_ID));
    let client_city_enemies = &client_after_move.map.hexes[&city_hex.key()].enemies;
    assert_eq!(client_city_enemies.len(), city_enemies.len());
    assert!(client_city_enemies.iter().all(|e| e.is_revealed && e.token_id.is_some()));
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.available_hexes == vec![opt_b, opt_a]
    ));

    // Adding an optional rampaging hex is reversible back to ChallengeRampagingSelection.
    apply(&mut state, &mut undo, LegalAction::AddRampagingHex { hex: opt_a });
    let legal_after_add = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal_after_add.actions.contains(&LegalAction::Undo));

    apply(&mut state, &mut undo, LegalAction::Undo);
    let legal_after_undo = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_after_undo.actions.contains(&LegalAction::Undo));
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.available_hexes == vec![opt_b, opt_a]
    ));
}

#[test]
fn unrevealed_keep_assault_reveals_garrison_before_rampaging_selection() {
    let (mut state, mut undo) = base_state();
    let keep_hex = HexCoord::new(1, 0);
    let optional_hex = HexCoord::new(2, 0);

    let hex = state.map.hexes.get_mut(&keep_hex.key()).unwrap();
    hex.site = Some(Site {
        site_type: SiteType::Keep,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_SWORDSMEN, 1)),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    place_rampaging(
        &mut state,
        optional_hex,
        RampagingEnemyType::OrcMarauder,
        ENEMY_PROWLERS,
        1,
        EnemyColor::Green,
    );
    state.players[0].move_points = 4;

    apply(&mut state, &mut undo, LegalAction::Move { target: keep_hex, cost: 2 });

    // Moving onto an unrevealed Keep sets a reveal checkpoint, so defenders must be visible
    // while choosing whether to add optional adjacent rampaging enemies.
    let legal_after_move = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_after_move.actions.contains(&LegalAction::Undo));
    assert!(matches!(
        &state.players[0].pending.active,
        Some(ActivePending::ChallengeRampagingSelection(p))
            if p.available_hexes == vec![optional_hex]
    ));
    let keep_enemies = &state.map.hexes[&keep_hex.key()].enemies;
    assert_eq!(keep_enemies.len(), 1);
    assert!(keep_enemies[0].is_revealed);
    let client = to_client_state(&state, &PlayerId::from(PLAYER_ID));
    let client_keep_enemies = &client.map.hexes[&keep_hex.key()].enemies;
    assert_eq!(client_keep_enemies.len(), 1);
    assert!(client_keep_enemies[0].is_revealed);
    assert!(client_keep_enemies[0].token_id.is_some());
}

#[test]
fn adventure_site_entry_and_ignore_rampaging_provoke_do_not_trigger_selection() {
    // Part 1: Entering a Dungeon with 2 adjacent rampaging hexes skips ChallengeRampagingSelection.
    let (mut state, mut undo) = base_state();
    let dungeon_hex = HexCoord::new(0, 0);
    state.map.hexes.get_mut(&dungeon_hex.key()).unwrap().site = Some(Site {
        site_type: SiteType::Dungeon,
        owner: None,
        is_conquered: false,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    place_rampaging(&mut state, HexCoord::new(1, 0), RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    place_rampaging(&mut state, HexCoord::new(0, -1), RampagingEnemyType::OrcMarauder, ENEMY_DIGGERS, 1, EnemyColor::Green);

    apply(&mut state, &mut undo, LegalAction::EnterSite);
    assert!(state.players[0].pending.active.is_none());
    assert!(state.combat.is_some());

    // Part 2: Moving adjacent to rampaging hexes with IgnoreRampagingProvoke does not trigger selection.
    let (mut state, mut undo) = base_state();
    let target = HexCoord::new(1, 0);
    place_rampaging(&mut state, HexCoord::new(1, -1), RampagingEnemyType::OrcMarauder, ENEMY_PROWLERS, 1, EnemyColor::Green);
    place_rampaging(&mut state, HexCoord::new(2, 0), RampagingEnemyType::OrcMarauder, ENEMY_DIGGERS, 1, EnemyColor::Green);
    state.players[0].move_points = 4;
    state.active_modifiers.push(ActiveModifier {
        id: mk_types::ids::ModifierId::from("test_ignore_provoke"),
        source: ModifierSource::Card {
            card_id: CardId::from(CARD_MARCH),
            player_id: PlayerId::from(PLAYER_ID),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::IgnoreRampagingProvoke,
        },
        created_at_round: state.round,
        created_by_player_id: PlayerId::from(PLAYER_ID),
    });

    apply(&mut state, &mut undo, LegalAction::Move { target, cost: 2 });
    assert!(state.players[0].pending.active.is_none());
    assert!(state.combat.is_none());
}
