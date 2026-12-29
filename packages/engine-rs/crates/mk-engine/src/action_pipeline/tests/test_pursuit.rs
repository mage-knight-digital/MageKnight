//! Tests for Shades of Tezla `Pursuit` enemy ability (`#515`).

use mk_data::sites::is_fortified;
use mk_types::enums::*;
use mk_types::hex::HexCoord;
use mk_types::ids::*;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, PendingPursuitMoveChoice};
use mk_types::state::*;

use crate::action_pipeline::apply_legal_action;
use crate::legal_actions::enumerate_legal_actions_with_undo;
use crate::pursuit::{
    assign_pursuer, compute_pursuit_best_moves, has_pursuit_ability, has_pursuers_for_player,
    is_pursuit_attackable_location,
};
use crate::setup::create_solo_game;
use crate::undo::UndoStack;

const ORC_PROWLERS_TOKEN: &str = "prowlers_1";
const ORC_DIGGERS_TOKEN: &str = "diggers_1";
const FIRE_DRAGON_TOKEN: &str = "fire_dragon_1";

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id: TileId::StartingA,
        site,
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn make_site(site_type: SiteType, is_conquered: bool, is_burned: bool) -> Site {
    Site {
        site_type,
        owner: None,
        is_conquered,
        is_burned,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn setup_pursuit_game() -> (GameState, UndoStack) {
    let mut state = create_solo_game(42, Hero::Arythea);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from("early_bird"));
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 0;
    state.players[0].flags = PlayerFlags::empty();
    state.players[0].hand = vec![CardId::from("swiftness"), CardId::from("rage")];
    state.players[0].deck = vec![CardId::from("march"), CardId::from("determination")];
    state.players[0].discard.clear();
    state.pursuing_enemies.clear();
    let undo = UndoStack::new();
    (state, undo)
}

#[test]
fn bfs_concave_map_uses_revealed_path_mountain_and_skips_keep() {
    let (mut state, _undo) = setup_pursuit_game();
    state.map.hexes.clear();

    // Hero at (0, 0), pursuer at (0, 2).
    // Axial distance is 2, but (0, 1) is an unrevealed gap!
    // Left route (mountain shortcut, path length 3):
    //   (0, 2) -> (-1, 2) [Mountain, dist 2] -> (-1, 1) [Lake, dist 1] -> (0, 0) [dist 0]
    // Right route (keep on neighbor (1, 1), blocked as destination):
    //   (0, 2) -> (1, 1) [Keep - fortified, cannot enter] -> (1, 0) [Plains] -> (0, 0)
    // Longer open route (path length 5):
    //   (0, 2) -> (1, 2) [dist 4] -> (2, 1) [dist 3] -> (2, 0) [dist 2] -> (1, 0) [dist 1] -> (0, 0)
    let layout = [
        (HexCoord::new(0, 0), Terrain::Plains, None),
        (HexCoord::new(0, 2), Terrain::Plains, None),
        (HexCoord::new(-1, 2), Terrain::Mountain, None),
        (HexCoord::new(-1, 1), Terrain::Lake, None),
        (
            HexCoord::new(1, 1),
            Terrain::Hills,
            Some(make_site(SiteType::Keep, false, false)),
        ),
        (HexCoord::new(1, 2), Terrain::Plains, None),
        (HexCoord::new(2, 1), Terrain::Plains, None),
        (HexCoord::new(2, 0), Terrain::Plains, None),
        (HexCoord::new(1, 0), Terrain::Plains, None),
    ];
    for (coord, terrain, site) in layout {
        state
            .map
            .hexes
            .insert(coord.key(), make_hex(coord, terrain, site));
    }

    let pid = state.players[0].id.clone();
    let best = compute_pursuit_best_moves(&state, HexCoord::new(0, 2), HexCoord::new(0, 0), &pid);

    assert_eq!(best, vec![HexCoord::new(-1, 2)]);
    assert!(!best.contains(&HexCoord::new(0, 1)));
    assert!(!best.contains(&HexCoord::new(1, 1)));
    assert!(is_fortified(SiteType::Keep));
    assert!(!has_pursuit_ability("prowlers"));
}

#[test]
fn bfs_skips_hex_containing_other_hero_and_ocean() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.map.hexes.clear();

    let hero0 = HexCoord::new(0, 0);
    let from = HexCoord::new(1, 1);
    let blocked_by_hero = HexCoord::new(1, 0);
    let ocean = HexCoord::new(0, 2);
    let open = HexCoord::new(0, 1);
    for (c, t) in [
        (hero0, Terrain::Plains),
        (from, Terrain::Plains),
        (blocked_by_hero, Terrain::Plains),
        (ocean, Terrain::Ocean),
        (open, Terrain::Plains),
    ] {
        state.map.hexes.insert(c.key(), make_hex(c, t, None));
    }
    state.players[0].position = Some(hero0);
    state.players[1].position = Some(blocked_by_hero);

    let p0_id = state.players[0].id.clone();
    let best = compute_pursuit_best_moves(&state, from, hero0, &p0_id);
    assert_eq!(best, vec![open]);
}

#[test]
fn already_adjacent_attacks_while_moved_adjacent_does_not() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    for c in [
        HexCoord::new(0, 0),
        HexCoord::new(0, 1),
        HexCoord::new(0, 2),
    ] {
        state
            .map
            .hexes
            .insert(c.key(), make_hex(c, Terrain::Plains, None));
    }

    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(0, 2),
        pid,
    )
    .unwrap();
    assert!(has_pursuers_for_player(&state, 0));

    // Distance 2 -> moves to (0, 1) (distance 1) and does NOT attack this turn.
    state.players[0].move_points = 5;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    assert_eq!(state.pursuing_enemies[0].coord, HexCoord::new(0, 1));
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN));
    let post_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!post_actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { .. } | LegalAction::Explore { .. })));

    // Undo restores reversibly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.pursuing_enemies[0].coord, HexCoord::new(0, 2));
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN));

    // Next turn with pursuer already at (0, 1) -> attacks without moving.
    state.pursuing_enemies[0].coord = HexCoord::new(0, 1);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    let combat = state.combat.as_ref().expect("expected Pursuit combat");
    assert_eq!(combat.combat_context, CombatContext::Pursuit);
    assert!(!combat.is_at_fortified_site);
    assert_eq!(combat.enemies.len(), 1);
    assert!(!combat.enemies[0].is_required_for_conquest);
    assert_eq!(state.pursuing_enemies[0].coord, HexCoord::new(0, 1));
}

#[test]
fn safe_location_rules_and_stunned_recovery() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    let hero_pos = HexCoord::new(0, 0);
    let adj = HexCoord::new(0, 1);
    state
        .map
        .hexes
        .insert(adj.key(), make_hex(adj, Terrain::Plains, None));

    // Magical Glade -> attackable.
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Forest, Some(make_site(SiteType::MagicalGlade, false, false))),
    );
    assert!(is_pursuit_attackable_location(&state, 0, false));

    // Burned Monastery -> attackable.
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Hills, Some(make_site(SiteType::Monastery, false, true))),
    );
    assert!(is_pursuit_attackable_location(&state, 0, false));

    // Unburned Monastery -> safe.
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Hills, Some(make_site(SiteType::Monastery, false, false))),
    );
    assert!(!is_pursuit_attackable_location(&state, 0, false));

    // Unassaulted Keep -> safe; assaulted Keep -> attackable.
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Hills, Some(make_site(SiteType::Keep, false, false))),
    );
    assert!(!is_pursuit_attackable_location(&state, 0, false));
    assert!(is_pursuit_attackable_location(&state, 0, true));

    // Village -> safe, so adjacent pursuer moves onto Village (dist 0) instead of attacking.
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Plains, Some(make_site(SiteType::Village, false, false))),
    );
    assert!(!is_pursuit_attackable_location(&state, 0, false));
    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        adj,
        pid.clone(),
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    assert!(state.combat.is_none());
    assert_eq!(state.pursuing_enemies[0].coord, hero_pos);

    // Flipped pursuer outside an unassaulted Keep stays flipped (cannot move or attack).
    state.pursuing_enemies[0].coord = adj;
    state.pursuing_enemies[0].is_flipped = true;
    state.players[0]
        .flags
        .remove(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Hills, Some(make_site(SiteType::Keep, false, false))),
    );
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    assert!(state.pursuing_enemies[0].is_flipped);
    assert!(state.combat.is_none());

    // Multiple adjacent pursuers: 1 stunned + 1 face-up -> face-up attacks while stunned flips back.
    state.map.hexes.insert(hero_pos.key(), make_hex(hero_pos, Terrain::Plains, None));
    state.players[0]
        .flags
        .remove(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_DIGGERS_TOKEN),
        adj,
        pid,
    )
    .unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    assert!(!state.pursuing_enemies[0].is_flipped);
    let combat = state.combat.as_ref().expect("face-up pursuer should attack");
    assert_eq!(combat.enemies.len(), 1);
    assert!(matches!(
        &combat.enemies[0].origin,
        CombatEnemyOrigin::Pursuer { token_id, .. } if token_id.as_str() == ORC_DIGGERS_TOKEN
    ));
}

#[test]
fn fortified_assault_joins_pursuer_and_partial_defeat_still_conquers() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let keep_coord = HexCoord::new(1, 0);
    let pursuer_coord = HexCoord::new(1, 1);

    state
        .map
        .hexes
        .insert(origin.key(), make_hex(origin, Terrain::Plains, None));
    state
        .map
        .hexes
        .insert(pursuer_coord.key(), make_hex(pursuer_coord, Terrain::Plains, None));

    let mut keep_hex = make_hex(
        keep_coord,
        Terrain::Hills,
        Some(make_site(SiteType::Keep, false, false)),
    );
    keep_hex.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from("guardsmen_1"),
        color: EnemyColor::Gray,
        is_revealed: true,
    });
    state.map.hexes.insert(keep_coord.key(), keep_hex);

    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        pursuer_coord,
        pid,
    )
    .unwrap();

    state.players[0].move_points = 5;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: keep_coord,
            cost: 3,
        },
        epoch,
    )
    .unwrap();

    let combat = state.combat.as_mut().expect("expected assault combat");
    assert!(combat.is_at_fortified_site);
    assert_eq!(combat.enemies.len(), 2);
    assert!(combat.enemies[0].is_required_for_conquest);
    assert!(!combat.enemies[1].is_required_for_conquest);

    // Defeat Keep garrison while leaving pursuer undefeated -> Keep still conquers, pursuer flips.
    combat.enemies[0].is_defeated = true;
    combat.phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    assert!(state.combat.is_none());
    assert!(state.map.hexes[&keep_coord.key()]
        .site
        .as_ref()
        .unwrap()
        .is_conquered);
    assert_eq!(state.pursuing_enemies.len(), 1);
    assert!(state.pursuing_enemies[0].is_flipped);
    assert_eq!(state.pursuing_enemies[0].coord, pursuer_coord);
}

#[test]
fn combat_only_hand_and_unpursued_no_end_movement_noise() {
    let (mut state, undo) = setup_pursuit_game();
    // Unpursued turns must NOT expose EndMovement.
    let unpursued = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!unpursued.actions.contains(&LegalAction::EndMovement));

    // Pursued with combat-only hand and 0 move points exposes EndMovement.
    state.players[0].hand = vec![CardId::from("rage"), CardId::from("determination")];
    state.players[0].move_points = 0;
    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(0, 1),
        pid,
    )
    .unwrap();
    let pursued = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(pursued.actions.contains(&LegalAction::EndMovement));
}

#[test]
fn multi_pursuer_tie_break_chains_and_resumes_deferred_action() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    // Hero on a Village at (0, 0).
    let hero_pos = HexCoord::new(0, 0);
    state.map.hexes.insert(
        hero_pos.key(),
        make_hex(hero_pos, Terrain::Plains, Some(make_site(SiteType::Village, false, false))),
    );
    // Pursuer 1 at (1, 1) tied between (0, 1) and (1, 0).
    // Pursuer 2 at (-1, -1) tied between (-1, 0) and (0, -1).
    for c in [
        HexCoord::new(1, 1),
        HexCoord::new(0, 1),
        HexCoord::new(1, 0),
        HexCoord::new(-1, -1),
        HexCoord::new(-1, 0),
        HexCoord::new(0, -1),
    ] {
        state
            .map
            .hexes
            .insert(c.key(), make_hex(c, Terrain::Plains, None));
    }

    let pid = state.players[0].id.clone();
    let id1 = assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(1, 1),
        pid.clone(),
    )
    .unwrap();
    let id2 = assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_DIGGERS_TOKEN),
        HexCoord::new(-1, -1),
        pid,
    )
    .unwrap();

    // Voluntary BeginInteraction is intercepted and deferred until both ties resolve.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::BeginInteraction,
        epoch,
    )
    .unwrap();

    match state.players[0].pending.active.as_ref() {
        Some(ActivePending::PursuitMoveChoice(PendingPursuitMoveChoice {
            pursuer_id,
            candidate_hexes,
            remaining_pursuer_ids,
            ..
        })) => {
            assert_eq!(*pursuer_id, id1);
            assert_eq!(candidate_hexes.len(), 2);
            assert_eq!(remaining_pursuer_ids, &vec![id2]);
        }
        other => panic!("expected PursuitMoveChoice for first pursuer, got {:?}", other.is_some()),
    }

    // Resolve first pursuer -> chains immediately to second pursuer.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolvePursuitMove {
            target: HexCoord::new(0, 1),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.pursuing_enemies[0].coord, HexCoord::new(0, 1));
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::PursuitMoveChoice(p)) if p.pursuer_id == id2
    ));

    // Resolve second pursuer -> resumes deferred BeginInteraction.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolvePursuitMove {
            target: HexCoord::new(-1, 0),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.pursuing_enemies[1].coord, HexCoord::new(-1, 0));
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN));
}

#[test]
fn bfs_detours_around_keep_and_other_hero_and_unflips_stunned_pursuer() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.map.hexes.clear();

    // Hero 0 at (0, 0), Keep at (0, 1) (shortest axial path length 2 is blocked!).
    // Legal detour: (0, 2) -> (1, 1) -> (1, 0) -> (0, 0) (length 3).
    let hero0 = HexCoord::new(0, 0);
    let keep = HexCoord::new(0, 1);
    let pursuer_pos = HexCoord::new(0, 2);
    let detour_1 = HexCoord::new(1, 1);
    let detour_2 = HexCoord::new(1, 0);
    for (c, t, site) in [
        (hero0, Terrain::Plains, None),
        (keep, Terrain::Hills, Some(make_site(SiteType::Keep, false, false))),
        (pursuer_pos, Terrain::Plains, None),
        (detour_1, Terrain::Plains, None),
        (detour_2, Terrain::Plains, None),
    ] {
        state.map.hexes.insert(c.key(), make_hex(c, t, site));
    }
    state.players[0].position = Some(hero0);
    state.players[1].position = Some(HexCoord::new(-3, 0));
    state.players[0].selected_tactic = Some(TacticId::from("early_bird"));
    state.players[0].flags = PlayerFlags::empty();

    let p0_id = state.players[0].id.clone();
    let best = compute_pursuit_best_moves(&state, pursuer_pos, hero0, &p0_id);
    assert_eq!(best, vec![detour_1]);

    // Flipped pursuer in the same geometry must unflip because a legal detour exists.
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        pursuer_pos,
        p0_id.clone(),
    )
    .unwrap();
    state.pursuing_enemies[0].is_flipped = true;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    assert!(!state.pursuing_enemies[0].is_flipped);
    assert_eq!(state.pursuing_enemies[0].coord, pursuer_pos);

    // Same detour when the blocking hex contains another player's Hero instead of a Keep.
    state.map.hexes.insert(keep.key(), make_hex(keep, Terrain::Plains, None));
    state.players[1].position = Some(keep);
    let best_around_hero = compute_pursuit_best_moves(&state, pursuer_pos, hero0, &p0_id);
    assert_eq!(best_around_hero, vec![detour_1]);
}

#[test]
fn defeating_pursuer_removes_and_discards_respecting_kept_token() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    let hero_pos = HexCoord::new(0, 0);
    let adj = HexCoord::new(0, 1);
    for c in [hero_pos, adj] {
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }

    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        adj,
        pid.clone(),
    )
    .unwrap();
    state.enemy_tokens.green_discard.clear();

    // Enter Pursuit combat, mark defeated, end combat -> removed & discarded once.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    let combat = state.combat.as_mut().unwrap();
    combat.enemies[0].is_defeated = true;
    combat.phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.pursuing_enemies.is_empty());
    assert_eq!(
        state
            .enemy_tokens
            .green_discard
            .iter()
            .filter(|t| t.as_str() == ORC_PROWLERS_TOKEN)
            .count(),
        1
    );

    // Repeat with kept_enemy_tokens holding the same token (Puppet Master) -> NOT discarded.
    state.players[0]
        .flags
        .remove(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    state.enemy_tokens.green_discard.clear();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        adj,
        pid,
    )
    .unwrap();
    state.players[0].kept_enemy_tokens.push(KeptEnemyToken {
        enemy_id: EnemyId::from("prowlers"),
        token_id: Some(EnemyTokenId::from(ORC_PROWLERS_TOKEN)),
        name: "Prowlers".to_string(),
        attack: 4,
        attack_element: Element::Physical,
        armor: 3,
    });
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    let combat = state.combat.as_mut().unwrap();
    combat.enemies[0].is_defeated = true;
    combat.phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    assert!(state.pursuing_enemies.is_empty());
    assert!(state.enemy_tokens.green_discard.is_empty());
}

#[test]
fn end_turn_triggers_pursuit_before_glade_wound_and_resumes_after_tie_break() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    let glade = HexCoord::new(0, 0);
    state.map.hexes.insert(
        glade.key(),
        make_hex(
            glade,
            Terrain::Forest,
            Some(make_site(SiteType::MagicalGlade, false, false)),
        ),
    );
    // Pursuer tied between (0, 1) and (1, 0) -> triggers PursuitMoveChoice with resume_end_turn.
    for c in [HexCoord::new(1, 1), HexCoord::new(0, 1), HexCoord::new(1, 0)] {
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    state.players[0].hand = vec![CardId::from("wound"), CardId::from("rage")];
    state.players[0].discard = vec![CardId::from("wound")];
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(1, 1),
        pid.clone(),
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::PursuitMoveChoice(p)) if p.resume_end_turn
    ));
    assert_eq!(state.players[0].end_turn_step, EndTurnStage::Start);

    // Resolving the tie-break resumes EndTurn, which then opens GladeWoundChoice.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolvePursuitMove {
            target: HexCoord::new(0, 1),
        },
        epoch,
    )
    .unwrap();
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::GladeWoundChoice)
    ));
    assert_eq!(state.pursuing_enemies[0].coord, HexCoord::new(0, 1));

    // When an adjacent pursuer attacks during EndTurn on a Magical Glade, combat supersedes GladeWoundChoice.
    let (mut state2, mut undo2) = setup_pursuit_game();
    state2.map.hexes.clear();
    state2.map.hexes.insert(
        glade.key(),
        make_hex(
            glade,
            Terrain::Forest,
            Some(make_site(SiteType::MagicalGlade, false, false)),
        ),
    );
    state2
        .map
        .hexes
        .insert(HexCoord::new(0, 1).key(), make_hex(HexCoord::new(0, 1), Terrain::Plains, None));
    state2.players[0].hand = vec![CardId::from("wound"), CardId::from("rage")];
    state2.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    assign_pursuer(
        &mut state2,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(0, 1),
        pid,
    )
    .unwrap();
    let epoch = state2.action_epoch;
    apply_legal_action(&mut state2, &mut undo2, 0, &LegalAction::EndTurn, epoch).unwrap();
    assert!(matches!(
        state2.combat.as_ref().map(|c| c.combat_context),
        Some(CombatContext::Pursuit)
    ));
    assert!(state2.players[0].pending.active.is_none());
    assert_eq!(state2.players[0].end_turn_step, EndTurnStage::Start);
}

#[test]
fn multiplayer_pursuit_is_isolated_per_target_player() {
    let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;
    state.map.hexes.clear();
    for c in [
        HexCoord::new(0, 0),
        HexCoord::new(0, 1),
        HexCoord::new(0, 2),
        HexCoord::new(3, 0),
        HexCoord::new(3, 1),
    ] {
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(3, 0));
    state.players[0].selected_tactic = Some(TacticId::from("early_bird"));
    state.players[1].selected_tactic = Some(TacticId::from("planning"));
    state.players[0].flags = PlayerFlags::empty();
    state.players[1].flags = PlayerFlags::empty();

    let p1_id = state.players[1].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(3, 1),
        p1_id,
    )
    .unwrap();

    let undo = UndoStack::new();
    let p0_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!p0_actions.actions.contains(&LegalAction::EndMovement));

    // Even when player 0 also gets their own pursuer and resolves EndMovement, player 1's pursuer is untouched.
    let p0_id = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_DIGGERS_TOKEN),
        HexCoord::new(0, 2),
        p0_id,
    )
    .unwrap();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndMovement, epoch).unwrap();
    assert!(state.combat.is_none());
    assert_eq!(state.pursuing_enemies[0].coord, HexCoord::new(3, 1));
    assert_eq!(state.pursuing_enemies[1].coord, HexCoord::new(0, 1));
}

#[test]
fn challenge_rampaging_single_hex_joins_adjacent_pursuer_and_coincides_with_tie_break() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    let hero_pos = HexCoord::new(0, 0);
    let ramp_hex = HexCoord::new(1, 0);
    let adj_pursuer_hex = HexCoord::new(0, 1);
    let tied_pursuer_hex = HexCoord::new(-1, -1);
    for c in [
        hero_pos,
        ramp_hex,
        adj_pursuer_hex,
        tied_pursuer_hex,
        HexCoord::new(-1, 0),
        HexCoord::new(0, -1),
    ] {
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }

    let ramp_entry = state.map.hexes.get_mut(&ramp_hex.key()).unwrap();
    ramp_entry.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    ramp_entry.enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(ORC_DIGGERS_TOKEN),
        color: EnemyColor::Green,
        is_revealed: true,
    });

    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        adj_pursuer_hex,
        pid.clone(),
    )
    .unwrap();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from("wolf_riders_1"),
        tied_pursuer_hex,
        pid,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: ramp_hex },
        epoch,
    )
    .unwrap();

    // Both the rampaging enemy and adjacent pursuer joined combat (NOT dropped!),
    // while the non-adjacent tied pursuer opened PursuitMoveChoice concurrently.
    let combat = state.combat.as_ref().expect("rampaging + pursuer combat must start");
    assert_eq!(combat.enemies.len(), 2);
    assert!(combat
        .enemies
        .iter()
        .any(|e| matches!(e.origin, CombatEnemyOrigin::MapToken { .. })));
    assert!(combat
        .enemies
        .iter()
        .any(|e| matches!(e.origin, CombatEnemyOrigin::Pursuer { .. })));
    assert!(matches!(
        state.players[0].pending.active.as_ref(),
        Some(ActivePending::PursuitMoveChoice(_))
    ));
}

#[test]
fn sideways_move_blocked_after_end_movement_and_undo_checkpoint_semantics() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.map.hexes.clear();
    let monastery = HexCoord::new(0, 0);
    state.map.hexes.insert(
        monastery.key(),
        make_hex(
            monastery,
            Terrain::Hills,
            Some(make_site(SiteType::Monastery, false, false)),
        ),
    );
    for c in [HexCoord::new(1, 1), HexCoord::new(0, 1), HexCoord::new(1, 0)] {
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(1, 1),
        pid,
    )
    .unwrap();

    // Before EndMovement, sideways Move is enumerated.
    let pre = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(pre.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardSideways {
            sideways_as: SidewaysAs::Move,
            ..
        }
    )));

    // Trigger tie-break via reversible BeginInteraction -> ResolvePursuitMove stays undoable.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch).unwrap();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolvePursuitMove {
            target: HexCoord::new(0, 1),
        },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].flags.contains(PlayerFlags::IS_INTERACTING));
    assert!(undo.can_undo());

    // After Pursuit resolves (outside interaction/maze), sideways Move must NOT be emitted.
    state.players[0].flags.remove(PlayerFlags::IS_INTERACTING);
    let post = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!post.actions.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardSideways {
            sideways_as: SidewaysAs::Move,
            ..
        }
    )));

    // Irreversible deferred action (BurnMonastery) escalates to checkpoint only after Ok.
    let (mut state2, mut undo2) = setup_pursuit_game();
    state2.map.hexes.clear();
    state2.map.hexes.insert(
        monastery.key(),
        make_hex(
            monastery,
            Terrain::Hills,
            Some(make_site(SiteType::Monastery, false, false)),
        ),
    );
    for c in [HexCoord::new(1, 1), HexCoord::new(0, 1), HexCoord::new(1, 0)] {
        state2.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    state2.enemy_tokens.violet_draw.push(EnemyTokenId::from("cultists_1"));
    let pid2 = state2.players[0].id.clone();
    assign_pursuer(
        &mut state2,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        HexCoord::new(1, 1),
        pid2,
    )
    .unwrap();
    let epoch = state2.action_epoch;
    apply_legal_action(&mut state2, &mut undo2, 0, &LegalAction::BurnMonastery, epoch).unwrap();
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::ResolvePursuitMove {
            target: HexCoord::new(0, 1),
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state2.combat.as_ref().map(|c| c.combat_context),
        Some(CombatContext::BurnMonastery)
    );
    assert!(!undo2.can_undo());
}

// =============================================================================
// Pursuit Variant (#518) tests
// =============================================================================

#[test]
fn pursuit_variant_setup_excludes_initial_tiles_and_explore_converts_rampaging_only() {
    use crate::client_state::to_client_state;
    use crate::movement::execute_explore;
    use crate::setup::{create_two_player_game, place_initial_tiles};

    let mut state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
    state.scenario_config.pursuit_variant = true;
    place_initial_tiles(&mut state);

    // Setup tiles (starting + initial countryside) must remain stationary with revealed_by == None.
    assert!(
        state.pursuing_enemies.is_empty(),
        "initial setup tiles must not spawn pursuing enemies"
    );
    for placement in &state.map.tiles {
        assert_eq!(
            placement.revealed_by, None,
            "setup tile {:?} must have revealed_by = None",
            placement.tile_id
        );
    }
    let has_stationary_initial_rampaging = state
        .map
        .hexes
        .values()
        .any(|h| !h.rampaging_enemies.is_empty() && !h.enemies.is_empty());
    assert!(
        has_stationary_initial_rampaging,
        "initial countryside tiles should retain stationary rampaging enemies"
    );

    // Prepare player_1 to explore Countryside1 (Orc Marauder) and Countryside11 (Mage Tower + Orc).
    let explorer_id = state.players[1].id.clone();
    state.current_player_index = 1;
    state.players[1].move_points = 10;

    // Pick two unfilled tile slots adjacent to existing hexes and position player_1 near each.
    let slot_coords: Vec<HexCoord> = state
        .map
        .tile_slots
        .values()
        .filter(|s| !s.filled)
        .map(|s| s.coord)
        .collect();
    let (slot1, slot11) = {
        let find_reachable = |exclude: Option<HexCoord>| {
            slot_coords
                .iter()
                .copied()
                .filter(|&c| Some(c) != exclude)
                .find_map(|center| {
                    let adj = state.map.hexes.values().find(|h| {
                        mk_types::hex::TILE_HEX_OFFSETS.iter().any(|off| {
                            let th = HexCoord::new(center.q + off.q, center.r + off.r);
                            h.coord.distance(th) == 1
                        })
                    })?;
                    Some((center, adj.coord))
                })
                .expect("reachable explore slot")
        };
        let first = find_reachable(None);
        let second = find_reachable(Some(first.0));
        (first, second)
    };

    state.map.tile_deck.countryside = vec![TileId::Countryside1, TileId::Countryside11];
    state.players[1].position = Some(slot1.1);
    let revealed1 = execute_explore(&mut state, 1, slot1.0).expect("explore Countryside1");
    assert_eq!(revealed1, TileId::Countryside1);

    let tile1_placement = state
        .map
        .tiles
        .iter()
        .find(|t| t.center_coord == slot1.0)
        .unwrap();
    assert_eq!(tile1_placement.revealed_by.as_ref(), Some(&explorer_id));

    // Countryside1 has 1 Orc Marauder rampaging hex -> converted to PursuingEnemy, hex cleared.
    assert_eq!(state.pursuing_enemies.len(), 1);
    let orc1 = &state.pursuing_enemies[0];
    assert_eq!(orc1.target_player_id, explorer_id);
    assert_eq!(orc1.rampaging_type, Some(RampagingEnemyType::OrcMarauder));
    assert!(!orc1.is_flipped);
    let orc1_hex = state.map.hexes.get(&orc1.coord.key()).unwrap();
    assert!(orc1_hex.rampaging_enemies.is_empty());
    assert!(orc1_hex.enemies.is_empty());

    // Now explore Countryside11 (Mage Tower at center + Orc Marauder at SE).
    state.players[1].position = Some(slot11.1);
    let revealed11 = execute_explore(&mut state, 1, slot11.0).expect("explore Countryside11");
    assert_eq!(revealed11, TileId::Countryside11);

    assert_eq!(state.pursuing_enemies.len(), 2);
    let orc11 = &state.pursuing_enemies[1];
    assert_eq!(orc11.target_player_id, explorer_id);
    assert_eq!(orc11.rampaging_type, Some(RampagingEnemyType::OrcMarauder));
    let orc11_hex = state.map.hexes.get(&orc11.coord.key()).unwrap();
    assert!(orc11_hex.rampaging_enemies.is_empty());

    // Mage Tower defender stays a face-down stationary HexEnemy (not a pursuer).
    let tower_hex = state.map.hexes.get(&slot11.0.key()).unwrap();
    assert_eq!(
        tower_hex.site.as_ref().map(|s| s.site_type),
        Some(SiteType::MageTower)
    );
    assert_eq!(tower_hex.enemies.len(), 1);
    assert!(!tower_hex.enemies[0].is_revealed);
    assert_eq!(tower_hex.enemies[0].color, EnemyColor::Violet);

    // ClientGameState projection exposes pursuit_variant and rampaging_type.
    let client = to_client_state(&state, &explorer_id);
    assert!(client.pursuit_variant);
    assert_eq!(client.pursuing_enemies.len(), 2);
    assert_eq!(
        client.pursuing_enemies[0].rampaging_type,
        Some(RampagingEnemyType::OrcMarauder)
    );
}

#[test]
fn pursuit_variant_multiplayer_rampaging_semantics_dedup_rep_and_flip() {
    use crate::movement::{evaluate_move_step, find_provoked_rampaging_enemies, is_safe_space, MoveBlockReason};
    use crate::pursuit::assign_rampaging_pursuer;
    use crate::setup::create_two_player_game;

    let mut state = create_two_player_game(7, Hero::Arythea, Hero::Tovak);
    state.scenario_config.pursuit_variant = true;
    state.round_phase = RoundPhase::PlayerTurns;
    state.map.hexes.clear();
    let p0_id = state.players[0].id.clone();

    // Small hex cluster around (0, 0):
    // p0_orc at (1, 0), p0_drac at (0, -2), player_1 skirts from (0, 0) to (1, -1).
    let orc_coord = HexCoord::new(1, 0);
    let drac_coord = HexCoord::new(0, -2);
    for c in [
        HexCoord::new(0, 0),
        orc_coord,
        HexCoord::new(1, -1),
        HexCoord::new(0, -1),
        drac_coord,
        HexCoord::new(-1, 0),
    ] {
        // Place a Portal at (0, 0) matching real starting-tile setup so both heroes may share it.
        let site = (c == HexCoord::new(0, 0)).then_some(Site {
            site_type: SiteType::Portal,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, site));
    }

    let p0_orc_id = assign_rampaging_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        orc_coord,
        p0_id.clone(),
        RampagingEnemyType::OrcMarauder,
    )
    .unwrap();
    let p0_drac_id = assign_rampaging_pursuer(
        &mut state,
        EnemyTokenId::from(FIRE_DRAGON_TOKEN),
        drac_coord,
        p0_id.clone(),
        RampagingEnemyType::Draconum,
    )
    .unwrap();

    // Non-pursued player_1: blocked from entering p0_orc.coord, not a safe space, provokes on skirt, can challenge.
    state.players[1].position = Some(HexCoord::new(0, 0));
    state.players[1].move_points = 10;
    state.current_player_index = 1;
    let entry = evaluate_move_step(&state, 1, HexCoord::new(0, 0), orc_coord);
    assert_eq!(entry.block_reason, Some(MoveBlockReason::Rampaging));
    assert!(!is_safe_space(&state, 1, orc_coord));

    let provoked_p1 = find_provoked_rampaging_enemies(
        &state,
        1,
        HexCoord::new(0, 0),
        HexCoord::new(1, -1),
    );
    assert_eq!(provoked_p1, vec![orc_coord]);

    let undo = UndoStack::new();
    let p1_legal = enumerate_legal_actions_with_undo(&state, 1, &undo);
    assert!(p1_legal
        .actions
        .contains(&LegalAction::ChallengeRampaging { hex: orc_coord }));

    // player_1 challenges p0_orc and defeats it -> +1 Reputation.
    let rep_before = state.players[1].reputation;
    let mut undo1 = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo1,
        1,
        &LegalAction::ChallengeRampaging { hex: orc_coord },
        epoch,
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 1);
    assert_eq!(
        state.combat.as_ref().unwrap().enemies[0].origin,
        CombatEnemyOrigin::Pursuer {
            pursuer_id: p0_orc_id,
            token_id: EnemyTokenId::from(ORC_PROWLERS_TOKEN),
            color: EnemyColor::Green,
        }
    );
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    crate::action_pipeline::combat_end::end_combat(&mut state, 1);
    assert_eq!(state.players[1].reputation, rep_before + 1);
    assert!(!state.pursuing_enemies.iter().any(|p| p.id == p0_orc_id));

    // player_1 challenges p0_drac from (0, -1) and defeats it -> +2 Reputation.
    state.players[1].position = Some(HexCoord::new(0, -1));
    state.players[1].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[1].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let rep_before_drac = state.players[1].reputation;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo1,
        1,
        &LegalAction::ChallengeRampaging { hex: drac_coord },
        epoch,
    )
    .unwrap();
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    crate::action_pipeline::combat_end::end_combat(&mut state, 1);
    assert_eq!(state.players[1].reputation, rep_before_drac + 2);
    assert!(!state.pursuing_enemies.iter().any(|p| p.id == p0_drac_id));

    // Deduplication: player_0 skirts their own active pursuing Orc Marauder -> combat contains it ONCE.
    let p0_orc2_id = assign_rampaging_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_DIGGERS_TOKEN),
        orc_coord,
        p0_id.clone(),
        RampagingEnemyType::OrcMarauder,
    )
    .unwrap();
    state.current_player_index = 0;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 10;
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    let mut undo0 = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo0,
        0,
        &LegalAction::Move {
            target: HexCoord::new(1, -1),
            cost: 2,
        },
        epoch,
    )
    .unwrap();
    let combat = state.combat.as_ref().expect("provocation enters combat");
    let matching_count = combat
        .enemies
        .iter()
        .filter(|e| matches!(e.origin, CombatEnemyOrigin::Pursuer { pursuer_id, .. } if pursuer_id == p0_orc2_id))
        .count();
    assert_eq!(matching_count, 1, "pursuing rampager must not be duplicated");

    // Surviving combat flips the pursuer -> no longer blocks Move, provokes, safe-space, or ChallengeRampaging.
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    let flipped = state
        .pursuing_enemies
        .iter()
        .find(|p| p.id == p0_orc2_id)
        .unwrap();
    assert!(flipped.is_flipped);

    state.players[1].position = Some(HexCoord::new(0, 0));
    state.players[1].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let entry_flipped = evaluate_move_step(&state, 1, HexCoord::new(0, 0), orc_coord);
    assert_eq!(entry_flipped.block_reason, None);
    assert!(is_safe_space(&state, 1, orc_coord));
    assert!(find_provoked_rampaging_enemies(
        &state,
        1,
        HexCoord::new(0, 0),
        HexCoord::new(1, -1),
    )
    .is_empty());
    let p1_legal_flipped = enumerate_legal_actions_with_undo(&state, 1, &undo1);
    assert!(!p1_legal_flipped
        .actions
        .contains(&LegalAction::ChallengeRampaging { hex: orc_coord }));

    // Deduplication on ChallengeRampaging for target player as well.
    state.pursuing_enemies.iter_mut().find(|p| p.id == p0_orc2_id).unwrap().is_flipped = false;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo0,
        0,
        &LegalAction::ChallengeRampaging { hex: orc_coord },
        epoch,
    )
    .unwrap();
    let combat = state.combat.as_ref().expect("challenge enters combat");
    let matching_count = combat
        .enemies
        .iter()
        .filter(|e| matches!(e.origin, CombatEnemyOrigin::Pursuer { pursuer_id, .. } if pursuer_id == p0_orc2_id))
        .count();
    assert_eq!(matching_count, 1, "challenged pursuing rampager must not be duplicated");
}

#[test]
fn pursuit_variant_non_rampaging_pursuer_does_not_block_or_grant_rep() {
    use crate::movement::{evaluate_move_step, is_safe_space};

    let (mut state, _undo) = setup_pursuit_game();
    state.scenario_config.pursuit_variant = true;
    let orc_coord = HexCoord::new(1, 0);
    state.map.hexes.insert(orc_coord.key(), make_hex(orc_coord, Terrain::Plains, None));
    let p0_id = state.players[0].id.clone();

    let id = assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        orc_coord,
        p0_id,
    )
    .unwrap();
    assert_eq!(
        state.pursuing_enemies.iter().find(|p| p.id == id).unwrap().rampaging_type,
        None
    );

    let entry = evaluate_move_step(&state, 0, HexCoord::new(0, 0), orc_coord);
    assert_eq!(entry.block_reason, None);
    assert!(is_safe_space(&state, 0, orc_coord));

    let rep_before = state.players[0].reputation;
    crate::combat::execute_enter_combat_entries(
        &mut state,
        0,
        &[crate::combat::CombatEnemyEntry::pursuer(
            id,
            EnemyTokenId::from(ORC_PROWLERS_TOKEN),
            EnemyColor::Green,
        )],
        false,
        None,
        crate::combat::EnterCombatOptions {
            combat_context: CombatContext::Pursuit,
            ..Default::default()
        },
    )
    .unwrap();
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].reputation, rep_before);
}

#[test]
fn pursuit_variant_defeating_pursuer_on_tomb_or_mine_does_not_conquer_site() {
    use crate::pursuit::assign_rampaging_pursuer;

    // 1. Unconquered Tomb: challenging and defeating only a pursuing rampager must NOT conquer it.
    let (mut state, mut undo) = setup_pursuit_game();
    state.scenario_config.pursuit_variant = true;
    let tomb_coord = HexCoord::new(1, 0);
    state.map.hexes.insert(
        tomb_coord.key(),
        make_hex(
            tomb_coord,
            Terrain::Hills,
            Some(make_site(SiteType::Tomb, false, false)),
        ),
    );
    let p0_id = state.players[0].id.clone();
    let orc_id = assign_rampaging_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        tomb_coord,
        p0_id.clone(),
        RampagingEnemyType::OrcMarauder,
    )
    .unwrap();

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChallengeRampaging { hex: tomb_coord },
        epoch,
    )
    .unwrap();
    state.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);

    let tomb_hex = state.map.hexes.get(&tomb_coord.key()).unwrap();
    let tomb_site = tomb_hex.site.as_ref().unwrap();
    assert!(!tomb_site.is_conquered, "pure-pursuer combat must not conquer Tomb");
    assert!(tomb_site.owner.is_none());
    assert!(tomb_hex.shield_tokens.is_empty());
    assert!(
        state.players[0].pending.deferred.is_empty(),
        "must not queue Tomb spell/artifact reward"
    );
    assert!(!state.pursuing_enemies.iter().any(|p| p.id == orc_id));

    // 2. Unconquered Mine under mines_require_liberation: must NOT liberate Mine, grant Mine rep, or trigger end.
    let (mut state2, mut undo2) = setup_pursuit_game();
    state2.scenario_config.pursuit_variant = true;
    state2.scenario_config.mines_require_liberation = true;
    state2.scenario_config.end_trigger = ScenarioEndTrigger::TilesRevealedAndMinesLiberated;
    state2.map.tile_deck.countryside.clear();
    state2.map.tile_deck.core.clear();
    let mine_coord = HexCoord::new(1, 0);
    let mut mine_site = make_site(SiteType::Mine, false, false);
    mine_site.mine_color = Some(BasicManaColor::Red);
    let mut mine_hex = make_hex(mine_coord, Terrain::Hills, Some(mine_site));
    mine_hex.tile_id = TileId::Countryside2;
    state2.map.hexes.insert(mine_coord.key(), mine_hex);
    let p0_id2 = state2.players[0].id.clone();
    assign_rampaging_pursuer(
        &mut state2,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        mine_coord,
        p0_id2,
        RampagingEnemyType::OrcMarauder,
    )
    .unwrap();

    let rep_before = state2.players[0].reputation;
    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::ChallengeRampaging { hex: mine_coord },
        epoch,
    )
    .unwrap();
    state2.combat.as_mut().unwrap().enemies[0].is_defeated = true;
    crate::action_pipeline::combat_end::end_combat(&mut state2, 0);

    let mine_hex_after = state2.map.hexes.get(&mine_coord.key()).unwrap();
    let mine_site_after = mine_hex_after.site.as_ref().unwrap();
    assert!(!mine_site_after.is_conquered, "pure-pursuer combat must not liberate Mine");
    assert!(mine_site_after.owner.is_none());
    assert!(mine_hex_after.shield_tokens.is_empty());
    assert_eq!(
        state2.players[0].reputation,
        rep_before + 1,
        "only Orc Marauder +1 rampaging bonus should apply, not Mine liberation rep"
    );
    assert!(!state2.scenario_end_triggered);
}

#[test]
fn pursuit_variant_fighting_pursuer_not_moved_on_safe_hex_or_ambush_provocation() {
    use crate::pursuit::assign_rampaging_pursuer;

    // 1. Safe-location provocation: skirting adjacent pursuing rampager onto a Village.
    let (mut state, mut undo) = setup_pursuit_game();
    state.scenario_config.pursuit_variant = true;
    let start = HexCoord::new(0, 0);
    let orc_coord = HexCoord::new(1, 0);
    let village_coord = HexCoord::new(1, -1);
    for c in [start, orc_coord] {
        state.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    state.map.hexes.insert(
        village_coord.key(),
        make_hex(
            village_coord,
            Terrain::Plains,
            Some(make_site(SiteType::Village, false, false)),
        ),
    );
    let p0_id = state.players[0].id.clone();
    let orc_id = assign_rampaging_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        orc_coord,
        p0_id,
        RampagingEnemyType::OrcMarauder,
    )
    .unwrap();
    state.players[0].position = Some(start);
    state.players[0].move_points = 10;

    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: village_coord,
            cost: 2,
        },
        epoch,
    )
    .unwrap();

    assert!(state.combat.is_some(), "provocation onto Village still enters combat");
    assert!(
        state.players[0].pending.active.is_none(),
        "fighting pursuer must not trigger PursuitMoveChoice mid-combat"
    );
    let orc_after = state.pursuing_enemies.iter().find(|p| p.id == orc_id).unwrap();
    assert_eq!(
        orc_after.coord, orc_coord,
        "fighting pursuer must not move onto the safe Village hex mid-combat"
    );

    // 2. Distance-2 Ambush provocation: pursuing rampager granted Ambush provokes from distance 2
    //    and must stay put rather than stepping closer via advance_pursuit_movers.
    let (mut state2, mut undo2) = setup_pursuit_game();
    state2.scenario_config.pursuit_variant = true;
    let move_from = HexCoord::new(1, 0);
    let move_to = HexCoord::new(1, -1);
    let mid_coord = HexCoord::new(2, -1);
    let ambush_coord = HexCoord::new(3, -1);
    for c in [move_from, move_to, mid_coord, ambush_coord] {
        state2.map.hexes.insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    let p0_id2 = state2.players[0].id.clone();
    let ambush_token = EnemyTokenId::from(ORC_PROWLERS_TOKEN);
    let ambush_id = assign_rampaging_pursuer(
        &mut state2,
        ambush_token.clone(),
        ambush_coord,
        p0_id2.clone(),
        RampagingEnemyType::OrcMarauder,
    )
    .unwrap();
    state2.active_modifiers.push(mk_types::modifier::ActiveModifier {
        id: ModifierId::from("test_ambush"),
        source: mk_types::modifier::ModifierSource::Card {
            card_id: CardId::from("test_card"),
            player_id: p0_id2.clone(),
        },
        duration: mk_types::modifier::ModifierDuration::Turn,
        scope: mk_types::modifier::ModifierScope::OneEnemy {
            enemy_id: ambush_token.as_str().to_string(),
        },
        effect: mk_types::modifier::ModifierEffect::GrantEnemyAbility {
            ability: EnemyAbilityType::Ambush,
        },
        created_at_round: 0,
        created_by_player_id: p0_id2,
    });
    state2.players[0].position = Some(move_from);
    state2.players[0].move_points = 10;

    let epoch = state2.action_epoch;
    apply_legal_action(
        &mut state2,
        &mut undo2,
        0,
        &LegalAction::Move {
            target: move_to,
            cost: 2,
        },
        epoch,
    )
    .unwrap();

    assert!(state2.combat.is_some(), "distance-2 Ambush provocation enters combat");
    assert!(
        state2.players[0].pending.active.is_none(),
        "ambushing pursuer must not trigger PursuitMoveChoice mid-combat"
    );
    let ambush_after = state2
        .pursuing_enemies
        .iter()
        .find(|p| p.id == ambush_id)
        .unwrap();
    assert_eq!(
        ambush_after.coord, ambush_coord,
        "ambushing pursuer already in combat must not advance mid-combat"
    );
}

#[test]
fn declare_rest_rejects_after_move_before_pursuit_mutates_state() {
    let (mut state, mut undo) = setup_pursuit_game();
    state.scenario_config.pvp_enabled = false;
    state.map.hexes.clear();
    let hero_pos = HexCoord::new(0, 0);
    let pursuer_pos = HexCoord::new(2, 0);
    let mid_pos = HexCoord::new(1, 0);
    for c in [hero_pos, mid_pos, pursuer_pos] {
        state
            .map
            .hexes
            .insert(c.key(), make_hex(c, Terrain::Plains, None));
    }
    state.players[0].position = Some(hero_pos);
    state.players[0].move_points = 4;
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_MOVED_THIS_TURN);

    let pid = state.players[0].id.clone();
    assign_pursuer(
        &mut state,
        EnemyTokenId::from(ORC_PROWLERS_TOKEN),
        pursuer_pos,
        pid,
    )
    .unwrap();
    undo.save(&state);
    let depth_before = undo.depth();
    let pursuers_before = state.pursuing_enemies.clone();
    let epoch = state.action_epoch;

    let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
        .unwrap_err();
    assert!(
        matches!(err, crate::action_result::ApplyError::InternalError(ref msg) if msg.contains("DeclareRest")),
        "expected DeclareRest rejection error, got {err:?}"
    );
    assert_eq!(
        state.players[0].move_points, 4,
        "rejected DeclareRest must not let Pursuit zero move_points"
    );
    assert!(
        !state.players[0]
            .flags
            .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN),
        "rejected DeclareRest must not set PURSUIT_RESOLVED_THIS_TURN"
    );
    assert_eq!(
        state.pursuing_enemies, pursuers_before,
        "rejected DeclareRest must not advance pursuing enemies"
    );
    assert_eq!(state.action_epoch, epoch);
    assert_eq!(undo.depth(), depth_before);
    assert!(!undo.is_checkpoint_active());
}

#[test]
fn declare_rest_execution_enforces_resting_combat_empty_hand_and_action_guards() {
    use super::{setup_combat_game, setup_playing_game};
    use mk_data::cards::CARD_MARCH;
    use mk_data::enemies::ENEMY_PROWLERS;

    // 1. Already resting
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].flags.insert(PlayerFlags::IS_RESTING);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
            .unwrap_err();
        assert!(matches!(
            err,
            crate::action_result::ApplyError::InternalError(ref msg)
                if msg.contains("DeclareRest") && msg.contains("already resting")
        ));
        assert_eq!(state.action_epoch, epoch);
        assert!(!undo.can_undo());
    }
    // 2. Active combat
    {
        let mut state = setup_combat_game(&[ENEMY_PROWLERS]);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
            .unwrap_err();
        assert!(matches!(
            err,
            crate::action_result::ApplyError::InternalError(ref msg)
                if msg.contains("DeclareRest") && msg.contains("combat")
        ));
        assert_eq!(state.action_epoch, epoch);
    }
    // 3. Empty hand
    {
        let mut state = setup_playing_game(vec![]);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
            .unwrap_err();
        assert!(matches!(
            err,
            crate::action_result::ApplyError::InternalError(ref msg)
                if msg.contains("DeclareRest") && msg.contains("empty hand")
        ));
        assert_eq!(state.action_epoch, epoch);
    }
    // 4. Already took an action this turn
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
            .unwrap_err();
        assert!(matches!(
            err,
            crate::action_result::ApplyError::InternalError(ref msg)
                if msg.contains("DeclareRest") && msg.contains("action")
        ));
        assert_eq!(state.action_epoch, epoch);
    }
    // 5. Active pending choice
    {
        let mut state = setup_playing_game(vec![CARD_MARCH]);
        state.players[0].pending.active = Some(ActivePending::PlunderDecision);
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        let err = apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch)
            .unwrap_err();
        assert!(matches!(
            err,
            crate::action_result::ApplyError::InternalError(ref msg)
                if msg.contains("DeclareRest") && msg.contains("pending")
        ));
        assert_eq!(state.action_epoch, epoch);
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::PlunderDecision)
        ));
    }
}
