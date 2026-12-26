//! Integration tests for the Megapolis (Double City) and Two Megapolis variants (#497).

use std::collections::BTreeSet;

use mk_data::city_garrison::{get_city_garrison, get_scaled_city_garrison};
use mk_data::enemies::{
    ENEMY_DIGGERS, ENEMY_FIRE_MAGES, ENEMY_GUARDSMEN, ENEMY_ICE_MAGES,
};
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    apply_megapolis_config, get_scenario, SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST,
};
use mk_data::tiles::get_tile_hexes;
use mk_data::units::{UNIT_FORESTERS, UNIT_HERBALIST, UNIT_PEASANTS};
use crate::action_pipeline::apply_legal_action;
use crate::client_state::to_client_state;
use crate::combat::execute_enter_combat_entries;
use crate::combat::CombatEnemyEntry;
use crate::combat_resolution::{
    city_armor_bonus_multi, city_attack_bonus_multi, effective_city_colors_for_enemy,
    effective_enemy_armor_for_phase, effective_enemy_attack, has_ability_with_cities,
};
use crate::cooperative_assault::{apply_city_entry, apply_propose, apply_respond};
use crate::legal_actions::{enumerate_legal_actions, enumerate_legal_actions_with_undo};
use crate::movement::{evaluate_move_entry, execute_explore, execute_move};
use crate::scoring::calculate_final_scores;
use crate::setup::{create_multiplayer_game, create_solo_game_with_scenario};
use crate::undo::UndoStack;
use mk_types::enums::*;
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::ids::{EnemyTokenId, UnitId};
use mk_types::legal_action::LegalAction;
use mk_types::state::{
    CombatEnemyOrigin, GameState, HexEnemy, MegapolisConfig, PlayerFlags, MAX_HEX_ENEMIES,
};

fn solo_megapolis_state(seed: u32, cfg: MegapolisConfig, tiles: Vec<TileId>) -> GameState {
    let mut scenario = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
    apply_megapolis_config(&mut scenario, cfg).unwrap();
    let mut state = create_solo_game_with_scenario(seed, Hero::Arythea, scenario, SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    state.map = crate::setup::place_starting_tile(TileId::StartingA);
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = tiles;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 50;
    state
}

fn mp_megapolis_state(seed: u32, cfg: MegapolisConfig, tiles: Vec<TileId>, player_count: usize) -> GameState {
    let mut scenario = get_scenario(SCENARIO_FULL_CONQUEST_2P).unwrap();
    apply_megapolis_config(&mut scenario, cfg).unwrap();
    let heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
    let mut state = create_multiplayer_game(
        seed,
        &heroes[..player_count],
        scenario,
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.map = crate::setup::place_starting_tile(TileId::StartingA);
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = tiles;
    for p in &mut state.players {
        p.move_points = 50;
    }
    state
}

fn tile_centers_pair() -> (HexCoord, HexCoord) {
    let c1 = crate::movement::calculate_tile_placement(HexCoord::new(0, 0), HexDirection::NE);
    let c2 = crate::movement::calculate_tile_placement(c1, HexDirection::NE);
    (c1, c2)
}

fn reveal_tile_at(state: &mut GameState, target_center: HexCoord) -> TileId {
    let player_pos = state
        .map
        .hexes
        .values()
        .map(|h| h.coord)
        .find(|&pos| {
            mk_types::hex::TILE_HEX_OFFSETS.iter().any(|off| {
                pos.distance(HexCoord::new(
                    target_center.q + off.q,
                    target_center.r + off.r,
                )) <= 1
            })
        })
        .expect("must have a revealed hex adjacent to target tile");
    state.players[0].position = Some(player_pos);
    state.players[0].move_points = 50;
    execute_explore(state, 0, target_center).expect("explore must succeed")
}

fn clear_to_conquered_megapolis(state: &mut GameState, left: HexCoord, right: HexCoord) {
    let p0 = state.players[0].id.clone();
    let left_hex = state.map.hexes.get_mut(&left.key()).unwrap();
    left_hex.enemies.clear();
    left_hex.shield_tokens = vec![p0.clone(), p0.clone()];
    left_hex.site.as_mut().unwrap().is_conquered = true;
    left_hex.site.as_mut().unwrap().owner = Some(p0.clone());

    let right_hex = state.map.hexes.get_mut(&right.key()).unwrap();
    right_hex.enemies.clear();
    right_hex.site.as_mut().unwrap().is_conquered = true;
    right_hex.site.as_mut().unwrap().owner = Some(p0);
}

#[test]
fn megapolis_level_split_and_garrison_through_24() {
    for (combined, expected_left, expected_right) in [
        (2u32, 1u32, 1u32),
        (3, 2, 1),
        (23, 12, 11),
        (24, 12, 12),
    ] {
        assert_eq!(combined.div_ceil(2), expected_left);
        assert_eq!(combined / 2, expected_right);
    }

    // Level 12 splits into 6 + 6 and produces 8 tokens for Green/Red/White.
    let green_12 = get_scaled_city_garrison(BasicManaColor::Green, 12);
    let mut expected_green_12 = get_city_garrison(BasicManaColor::Green, 6).to_vec();
    expected_green_12.extend_from_slice(get_city_garrison(BasicManaColor::Green, 6));
    assert_eq!(green_12, expected_green_12);
    assert_eq!(green_12.len(), 8);

    // Combined level 24 Megapolis (e.g. Green + Red or Green + White) holds 16 tokens in MAX_HEX_ENEMIES = 16.
    assert_eq!(MAX_HEX_ENEMIES, 16);
    let mut state = solo_megapolis_state(
        11,
        MegapolisConfig {
            count: 1,
            level: 24,
            second_level: None,
        },
        vec![TileId::Core6BlueCity, TileId::Core5GreenCity],
    );
    let (first_center, second_center) = tile_centers_pair();
    reveal_tile_at(&mut state, first_center);
    reveal_tile_at(&mut state, second_center);

    let city = state.cities.get(&second_center.key()).expect("megapolis registered");
    assert_eq!(city.level, 24);
    let right_color = city.secondary_color.expect("secondary color set");
    let expected_len = get_scaled_city_garrison(city.color, 12).len()
        + get_scaled_city_garrison(right_color, 12).len();
    assert!(
        expected_len <= MAX_HEX_ENEMIES,
        "combined level 24 garrison ({expected_len}) must fit in MAX_HEX_ENEMIES ({MAX_HEX_ENEMIES})"
    );
    let drawn = &state.map.hexes[&second_center.key()].enemies;
    assert_eq!(drawn.len(), expected_len);
    assert!(drawn.iter().all(|e| !e.is_revealed));
}

#[test]
fn megapolis_reveal_ignores_e_terrain_and_green_orc() {
    // 1. Core5GreenCity as Megapolis removes OrcMarauder from E (1,0).
    let mut green_state = solo_megapolis_state(
        5,
        MegapolisConfig {
            count: 1,
            level: 6,
            second_level: None,
        },
        vec![TileId::Core8RedCity, TileId::Core5GreenCity],
    );
    let (c1, c2) = tile_centers_pair();
    reveal_tile_at(&mut green_state, c1);
    reveal_tile_at(&mut green_state, c2);

    let green_e = c2.neighbor(HexDirection::E);
    let green_e_hex = &green_state.map.hexes[&green_e.key()];
    assert_eq!(green_e_hex.terrain, Terrain::Plains);
    assert!(green_e_hex.rampaging_enemies.is_empty());
    assert!(green_e_hex.enemies.is_empty());
    assert_eq!(
        green_e_hex.site.as_ref().map(|s| s.site_type),
        Some(SiteType::City)
    );
    assert!(green_e_hex.site.as_ref().and_then(|s| s.city_color).is_some());

    // 2. Core6BlueCity as Megapolis turns E (Lake) into passable City with move cost 2.
    let mut blue_state = solo_megapolis_state(
        9,
        MegapolisConfig {
            count: 1,
            level: 6,
            second_level: None,
        },
        vec![TileId::Core8RedCity, TileId::Core6BlueCity],
    );
    let blue_tile_hexes = get_tile_hexes(TileId::Core6BlueCity).unwrap();
    assert_eq!(
        blue_tile_hexes
            .iter()
            .find(|h| h.local == HexCoord::new(1, 0))
            .unwrap()
            .terrain,
        Terrain::Lake
    );
    reveal_tile_at(&mut blue_state, c1);
    reveal_tile_at(&mut blue_state, c2);

    let blue_e = c2.neighbor(HexDirection::E);
    let blue_e_hex = &blue_state.map.hexes[&blue_e.key()];
    assert_eq!(blue_e_hex.terrain, Terrain::Plains);
    assert_eq!(
        blue_e_hex.site.as_ref().map(|s| s.site_type),
        Some(SiteType::City)
    );
    let entry_day = evaluate_move_entry(&blue_state, 0, blue_e);
    assert_eq!(entry_day.cost, Some(2));
    blue_state.time_of_day = TimeOfDay::Night;
    let entry_night = evaluate_move_entry(&blue_state, 0, blue_e);
    assert_eq!(entry_night.cost, Some(2));
}

#[test]
fn two_megapolis_color_collision_uses_other_two_cities() {
    // Search deterministic seeds until the 1st Megapolis (Green) randomly picks Blue as its right color,
    // colliding with the 2nd revealed city tile (Core6BlueCity).
    let mut found_collision = false;
    for seed in 1..100 {
        let mut state = mp_megapolis_state(
            seed,
            MegapolisConfig {
                count: 2,
                level: 6,
                second_level: Some(8),
            },
            vec![TileId::Core5GreenCity, TileId::Core6BlueCity],
            2,
        );
        let (c1, c2) = tile_centers_pair();
        reveal_tile_at(&mut state, c1);
        reveal_tile_at(&mut state, c2);

        let first = state.cities.get(&c1.key()).unwrap();
        let second = state.cities.get(&c2.key()).unwrap();
        assert_eq!(first.level, 6);
        assert_eq!(second.level, 8);

        let all_colors: BTreeSet<BasicManaColor> = [
            Some(first.color),
            first.secondary_color,
            Some(second.color),
            second.secondary_color,
        ]
        .into_iter()
        .flatten()
        .collect();
        assert_eq!(all_colors.len(), 4, "all 4 city colors must appear once");

        if first.secondary_color == Some(BasicManaColor::Blue) {
            found_collision = true;
            assert_eq!(first.color, BasicManaColor::Green);
            // 2nd tile's printed Blue must be replaced by Red/White in some order.
            let second_pair: BTreeSet<BasicManaColor> =
                [second.color, second.secondary_color.unwrap()]
                    .into_iter()
                    .collect();
            assert_eq!(
                second_pair,
                [BasicManaColor::Red, BasicManaColor::White]
                    .into_iter()
                    .collect()
            );
            assert_eq!(
                state.map.hexes[&c2.key()].site.as_ref().unwrap().city_color,
                Some(second.color)
            );
            assert_eq!(
                state.map.hexes[&c2.neighbor(HexDirection::E).key()]
                    .site
                    .as_ref()
                    .unwrap()
                    .city_color,
                second.secondary_color
            );
            break;
        }
    }
    assert!(found_collision, "expected a deterministic seed where 1st Megapolis picks Blue");
}

#[test]
fn megapolis_adjacent_reveal_assault_and_coop_across_both_parts() {
    let mut state = mp_megapolis_state(
        42,
        MegapolisConfig {
            count: 1,
            level: 4,
            second_level: None,
        },
        vec![TileId::Core8RedCity, TileId::Core5GreenCity],
        2,
    );
    let (c1, left) = tile_centers_pair();
    let right = left.neighbor(HexDirection::E);
    reveal_tile_at(&mut state, c1);
    reveal_tile_at(&mut state, left);

    // Force Red + Green Megapolis so simultaneous Brutal + Poison can be verified deterministically.
    {
        let city = state.cities.get_mut(&left.key()).unwrap();
        city.color = BasicManaColor::Red;
        city.secondary_color = Some(BasicManaColor::Green);
        city.partner_coord = Some(right);
        state.map.hexes.get_mut(&left.key()).unwrap().site.as_mut().unwrap().city_color =
            Some(BasicManaColor::Red);
        state.map.hexes.get_mut(&right.key()).unwrap().site.as_mut().unwrap().city_color =
            Some(BasicManaColor::Green);
        // Ensure all defenders are face-down before testing adjacent reveal from right-only.
        for e in &mut state.map.hexes.get_mut(&left.key()).unwrap().enemies {
            e.is_revealed = false;
        }
    }

    // Move adjacent ONLY to right_coord: (right.q + 2, right.r) -> (right.q + 1, right.r).
    let far_right = HexCoord::new(right.q + 2, right.r);
    let right_only = HexCoord::new(right.q + 1, right.r);
    assert_eq!(right_only.distance(right), 1);
    assert!(right_only.distance(left) > 1);
    for coord in [far_right, right_only] {
        state.map.hexes.entry(coord.key()).or_insert(mk_types::state::HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::Core5GreenCity,
            site: None,
            rampaging_enemies: arrayvec::ArrayVec::new(),
            enemies: arrayvec::ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        });
    }
    state.players[0].position = Some(far_right);
    state.players[0].move_points = 10;
    state.time_of_day = TimeOfDay::Night;
    let mv = execute_move(&mut state, 0, right_only).unwrap();
    assert!(mv.revealed_information);
    assert!(
        state.map.hexes[&left.key()].enemies.iter().all(|e| e.is_revealed),
        "moving adjacent to right_coord only must reveal the entire Megapolis garrison even at Night"
    );

    // Cooperative Assault: P0 adjacent only to left (W), P1 adjacent only to right (right_only).
    let left_only = left.neighbor(HexDirection::W);
    state.map.hexes.entry(left_only.key()).or_insert(mk_types::state::HexState {
        coord: left_only,
        terrain: Terrain::Plains,
        tile_id: TileId::Core5GreenCity,
        site: None,
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });
    state.players[0].position = Some(left_only);
    state.players[1].position = Some(right_only);
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[1].flags.remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    let garrison_count = state.map.hexes[&left.key()].enemies.len() as u32;
    assert!(garrison_count >= 2);

    // Partner hex must be rejected directly by apply_propose.
    assert!(apply_propose(&mut state, 0, right, &[1], &[(0, 1), (1, garrison_count - 1)]).is_err());

    // Proposal deduplication: standing on NE (distance 1 from BOTH left and right) emits each split once per anchor.
    let ne_both = left.neighbor(HexDirection::NE);
    assert_eq!(ne_both.distance(left), 1);
    assert_eq!(ne_both.distance(right), 1);
    state.players[0].position = Some(ne_both);
    let ne_actions = enumerate_legal_actions(&state, 0);
    let prop_coords: Vec<HexCoord> = ne_actions
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ProposeCooperativeAssault { hex_coord, .. } => Some(*hex_coord),
            _ => None,
        })
        .collect();
    assert!(!prop_coords.is_empty());
    assert!(prop_coords.iter().all(|&c| c == left));
    let distinct_proposals: BTreeSet<String> = ne_actions
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::ProposeCooperativeAssault {
                hex_coord,
                distribution,
                ..
            } => Some(format!("{hex_coord:?}:{distribution:?}")),
            _ => None,
        })
        .collect();
    assert_eq!(distinct_proposals.len(), prop_coords.len());

    // Client proposal carries secondary_city_color.
    state.players[0].position = Some(left_only);
    apply_propose(&mut state, 0, left, &[1], &[(0, 1), (1, garrison_count - 1)]).unwrap();
    let client = to_client_state(&state, &state.players[0].id);
    let proposal = client.pending_cooperative_assault.expect("client proposal");
    assert_eq!(proposal.city_color, Some(BasicManaColor::Red));
    assert_eq!(proposal.secondary_city_color, Some(BasicManaColor::Green));

    // Accept & enter as P1 (adjacent only to right_coord).
    apply_respond(&mut state, 1, true).unwrap();
    let mut undo = UndoStack::new();
    state.players[0].move_points = 10;
    apply_city_entry(&mut state, 0, left, &mut undo).unwrap();
    let p0_combat = state.combat.as_ref().unwrap();
    assert_eq!(p0_combat.city_color, Some(BasicManaColor::Red));
    assert_eq!(p0_combat.secondary_city_color, Some(BasicManaColor::Green));
    assert_eq!(
        p0_combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest)
            .count(),
        1
    );
    for orc in p0_combat.enemies.iter().filter(|e| !e.is_required_for_conquest) {
        assert_eq!(
            effective_city_colors_for_enemy(p0_combat, orc),
            [None, None],
            "provoked rampaging enemy must not receive Megapolis bonuses"
        );
    }
    assert_eq!(state.players[0].position, Some(left));

    // Advance P0 out of combat via real pipeline and verify P1 enters right_coord (adjacent only to right).
    state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();
    state.players[1].move_points = 10;
    apply_city_entry(&mut state, 1, left, &mut undo).unwrap();
    let p1_combat = state.combat.as_ref().unwrap();
    assert_eq!(p1_combat.city_color, Some(BasicManaColor::Red));
    assert_eq!(p1_combat.secondary_city_color, Some(BasicManaColor::Green));
    assert_eq!(
        p1_combat
            .enemies
            .iter()
            .filter(|e| e.is_required_for_conquest)
            .count() as u32,
        garrison_count - 1
    );
    assert_eq!(state.players[1].position, Some(right));

    // Check dual-city bonuses simultaneously on a Physical defender: Brutal (Red) + Poison (Green).
    let def_guardsmen = mk_data::enemies::get_enemy(ENEMY_GUARDSMEN).unwrap();
    assert!(has_ability_with_cities(
        def_guardsmen,
        EnemyAbilityType::Brutal,
        [Some(BasicManaColor::Red), Some(BasicManaColor::Green)]
    ));
    assert!(has_ability_with_cities(
        def_guardsmen,
        EnemyAbilityType::Poison,
        [Some(BasicManaColor::Red), Some(BasicManaColor::Green)]
    ));
    assert_eq!(
        city_armor_bonus_multi([Some(BasicManaColor::White), Some(BasicManaColor::Blue)]),
        1
    );
    assert_eq!(
        city_attack_bonus_multi(
            [Some(BasicManaColor::White), Some(BasicManaColor::Blue)],
            Element::Fire
        ),
        2
    );
    assert_eq!(
        city_attack_bonus_multi(
            [Some(BasicManaColor::White), Some(BasicManaColor::Blue)],
            Element::ColdFire
        ),
        1
    );

    // Also verify solo assault from right_coord keeps hero on right_coord and fights with White + Blue bonuses.
    let mut solo_state = mp_megapolis_state(
        77,
        MegapolisConfig {
            count: 1,
            level: 4,
            second_level: None,
        },
        vec![TileId::Core8RedCity, TileId::Core7WhiteCity],
        2,
    );
    reveal_tile_at(&mut solo_state, c1);
    reveal_tile_at(&mut solo_state, left);
    {
        let city = solo_state.cities.get_mut(&left.key()).unwrap();
        city.color = BasicManaColor::White;
        city.secondary_color = Some(BasicManaColor::Blue);
        city.partner_coord = Some(right);
        solo_state.map.hexes.get_mut(&left.key()).unwrap().site.as_mut().unwrap().city_color =
            Some(BasicManaColor::White);
        solo_state.map.hexes.get_mut(&right.key()).unwrap().site.as_mut().unwrap().city_color =
            Some(BasicManaColor::Blue);
        let left_hex = solo_state.map.hexes.get_mut(&left.key()).unwrap();
        left_hex.enemies.clear();
        left_hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_FIRE_MAGES, 1)),
            color: EnemyColor::Violet,
            is_revealed: true,
        });
    }
    solo_state.map.hexes.entry(right_only.key()).or_insert(mk_types::state::HexState {
        coord: right_only,
        terrain: Terrain::Plains,
        tile_id: TileId::Core7WhiteCity,
        site: None,
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });
    solo_state.players[0].position = Some(right_only);
    solo_state.players[0].move_points = 10;
    let assault = execute_move(&mut solo_state, 0, right).unwrap();
    assert!(assault.assault);
    assert_eq!(solo_state.players[0].position, Some(right));
    // Core7WhiteCity has a Draconum on SE (adjacent to right), so assault pauses in
    // ChallengeRampagingSelection and must preserve secondary_city_color on resume.
    assert!(matches!(
        solo_state.players[0].pending.active,
        Some(mk_types::pending::ActivePending::ChallengeRampagingSelection(ref p))
            if matches!(
                p.origin,
                mk_types::pending::RampagingChallengeOrigin::Assault {
                    secondary_city_color: Some(BasicManaColor::Blue),
                    ..
                }
            )
    ));
    let mut solo_undo = UndoStack::new();
    let solo_epoch = solo_state.action_epoch;
    apply_legal_action(
        &mut solo_state,
        &mut solo_undo,
        0,
        &LegalAction::ConfirmRampagingChallenge,
        solo_epoch,
    )
    .unwrap();
    let combat = solo_state.combat.as_ref().unwrap();
    assert_eq!(combat.combat_hex_coord, Some(left));
    assert_eq!(combat.city_color, Some(BasicManaColor::White));
    assert_eq!(combat.secondary_city_color, Some(BasicManaColor::Blue));
    let fm_enemy = &combat.enemies[0];
    let fm_def = mk_data::enemies::get_enemy(ENEMY_FIRE_MAGES).unwrap();
    assert_eq!(
        effective_city_colors_for_enemy(combat, fm_enemy),
        [Some(BasicManaColor::White), Some(BasicManaColor::Blue)]
    );
    assert_eq!(
        effective_enemy_armor_for_phase(
            combat,
            fm_enemy,
            fm_def,
            &solo_state.active_modifiers,
            &solo_state.players[0].id,
            0,
            None,
        ),
        fm_def.armor + 1
    );
    let fm_attack = effective_enemy_attack(
        combat,
        fm_enemy,
        fm_def,
        0,
        &solo_state.active_modifiers,
        &solo_state.players[0].id,
    );
    assert_eq!(fm_attack.damage, fm_def.attack + 2);
}

#[test]
fn conquered_megapolis_movement_challenge_commerce_and_scoring() {
    let mut state = mp_megapolis_state(
        19,
        MegapolisConfig {
            count: 1,
            level: 4,
            second_level: None,
        },
        vec![TileId::Core8RedCity, TileId::Core6BlueCity],
        2,
    );
    let (c1, left) = tile_centers_pair();
    let right = left.neighbor(HexDirection::E);
    reveal_tile_at(&mut state, c1);
    reveal_tile_at(&mut state, left);

    // Configure Blue (left) + White (right) Megapolis and conquer via combat_end sync.
    {
        let city = state.cities.get_mut(&left.key()).unwrap();
        city.color = BasicManaColor::Blue;
        city.secondary_color = Some(BasicManaColor::White);
        city.partner_coord = Some(right);
        state.map.hexes.get_mut(&left.key()).unwrap().site.as_mut().unwrap().city_color =
            Some(BasicManaColor::Blue);
        state.map.hexes.get_mut(&right.key()).unwrap().site.as_mut().unwrap().city_color =
            Some(BasicManaColor::White);
        let left_hex = state.map.hexes.get_mut(&left.key()).unwrap();
        left_hex.enemies.clear();
        left_hex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_ICE_MAGES, 1)),
            color: EnemyColor::Violet,
            is_revealed: true,
        });
    }

    // Conquer the single Megapolis through real combat entry + end_combat in a 2-city game.
    let entries = vec![CombatEnemyEntry::map_token(
        left,
        EnemyTokenId::from(format_enemy_token_id(ENEMY_ICE_MAGES, 1)),
        true,
    )];
    execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        true,
        Some(left),
        crate::combat::EnterCombatOptions {
            city_color: Some(BasicManaColor::Blue),
            secondary_city_color: Some(BasicManaColor::White),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(state.combat.as_ref().unwrap().enemies[0].origin, CombatEnemyOrigin::MapToken {
        hex_coord: left,
        token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_ICE_MAGES, 1)),
    });
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch).unwrap();

    // Conquered partner hex is synced, game must NOT end early (only 1 of 2 cities conquered), and scores as 1 city.
    assert!(state.map.hexes[&left.key()].site.as_ref().unwrap().is_conquered);
    assert!(state.map.hexes[&right.key()].site.as_ref().unwrap().is_conquered);
    assert_eq!(
        state.map.hexes[&right.key()].site.as_ref().unwrap().owner,
        Some(state.players[0].id.clone())
    );
    assert!(
        !state.scenario_end_triggered,
        "1 conquered Megapolis in a 2-city game must NOT trigger CityConquered end"
    );
    let score = calculate_final_scores(&state);
    let city_mod = score.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == mk_types::scoring::ScoringModuleType::CityConquest)
        .unwrap();
    let led_pts = city_mod
        .breakdown
        .iter()
        .find(|b| b.description.to_lowercase().contains("lead"))
        .map(|b| b.points);
    assert_eq!(led_pts, Some(7), "1 led Megapolis must score exactly 7 base CityConquest points: {:?}", city_mod.breakdown);

    // Moving left <-> right costs 2 during both Day and Night.
    state.players[0].position = Some(left);
    state.players[0].move_points = 10;
    state.time_of_day = TimeOfDay::Day;
    assert_eq!(execute_move(&mut state, 0, right).unwrap().cost, 2);
    state.time_of_day = TimeOfDay::Night;
    assert_eq!(execute_move(&mut state, 0, left).unwrap().cost, 2);

    // Exiting from left cannot reach right-only neighbors.
    let right_only = HexCoord::new(right.q + 1, right.r);
    state.map.hexes.entry(right_only.key()).or_insert(mk_types::state::HexState {
        coord: right_only,
        terrain: Terrain::Plains,
        tile_id: TileId::Core6BlueCity,
        site: None,
        rampaging_enemies: arrayvec::ArrayVec::new(),
        enemies: arrayvec::ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    });
    assert!(execute_move(&mut state, 0, right_only).is_err());

    // ChallengeRampaging on a neighbor of right is legal ONLY when standing on right (not left).
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    {
        let rhex = state.map.hexes.get_mut(&right_only.key()).unwrap();
        rhex.rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
        rhex.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
    }
    state.players[0].position = Some(left);
    let left_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!left_actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ChallengeRampaging { hex } if *hex == right_only)));
    state.players[0].position = Some(right);
    let right_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(right_actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ChallengeRampaging { hex } if *hex == right_only)));

    // Remove rampaging enemy so interaction tests run cleanly.
    state.map.hexes.get_mut(&right_only.key()).unwrap().enemies.clear();
    state.map.hexes.get_mut(&right_only.key()).unwrap().rampaging_enemies.clear();

    // Interacting from the Blue part of a Blue+White Megapolis grants BOTH BuySpell AND White-city
    // AddEliteToOffer + Village/Keep/MageTower/Monastery unit recruitment (and vice versa).
    state.players[0].flags.remove(PlayerFlags::HAS_COMBATTED_THIS_TURN);
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[0].influence_points = 20;
    state.players[0].reputation = 0;
    state.players[0].crystals = mk_types::state::Crystals {
        red: 3,
        blue: 3,
        green: 3,
        white: 3,
    };
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_HERBALIST),
        UnitId::from(UNIT_FORESTERS),
    ];
    for pos in [left, right] {
        state.players[0].position = Some(pos);
        let actions = enumerate_legal_actions(&state, 0);
        assert!(
            actions.actions.iter().any(|a| matches!(a, LegalAction::BuySpell { .. })),
            "Blue+White Megapolis at {pos:?} must expose BuySpell"
        );
        assert!(
            actions.actions.iter().any(|a| matches!(a, LegalAction::AddEliteToOffer)),
            "Blue+White Megapolis at {pos:?} must expose AddEliteToOffer"
        );
        assert!(
            actions
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS)),
            "Blue+White Megapolis at {pos:?} must allow recruiting non-city units via White access"
        );
    }

    // Shield tokens on anchor apply when interacting from right_coord (1 shield on left => +1 Inf).
    state.players[0].position = Some(right);
    state.players[0].influence_points = 1; // White AddEliteToOffer costs 2; +1 shield makes it affordable!
    state.players[0]
        .flags
        .remove(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    let shielded_actions = enumerate_legal_actions(&state, 0);
    assert!(
        shielded_actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::AddEliteToOffer)),
        "anchor shield bonus must apply while interacting on right_coord"
    );

    // Standing on NE (adjacent to BOTH left and right) grants +2 hand limit bonus, NOT +4.
    clear_to_conquered_megapolis(&mut state, left, right);
    let ne_both = left.neighbor(HexDirection::NE);
    state.players[0].position = Some(ne_both);
    state.players[0].hand_limit = 5;
    assert_eq!(
        crate::end_turn::count_adjacent_site_hand_bonus(&state, 0),
        2,
        "NE adjacent to both parts of a led Megapolis must grant +2, not +4"
    );
    // Standing on right_coord grants the same +2 from anchor shields.
    state.players[0].position = Some(right);
    assert_eq!(
        crate::end_turn::count_adjacent_site_hand_bonus(&state, 0),
        2,
        "standing on right_coord of a led Megapolis must grant +2 from anchor shields"
    );
}

#[test]
fn megapolis_client_state_exposes_partner_fields() {
    let mut state = solo_megapolis_state(
        13,
        MegapolisConfig {
            count: 1,
            level: 6,
            second_level: None,
        },
        vec![TileId::Core8RedCity, TileId::Core5GreenCity],
    );
    let (c1, left) = tile_centers_pair();
    let right = left.neighbor(HexDirection::E);
    reveal_tile_at(&mut state, c1);
    reveal_tile_at(&mut state, left);

    let city = state.cities.get(&left.key()).unwrap();
    let client = to_client_state(&state, &state.players[0].id);
    let left_site = client.map.hexes[&left.key()].site.as_ref().unwrap();
    let right_site = client.map.hexes[&right.key()].site.as_ref().unwrap();

    assert_eq!(left_site.city_color, Some(city.color));
    assert_eq!(left_site.partner_city_color, city.secondary_color);
    assert_eq!(left_site.partner_coord, Some(right));
    assert_eq!(left_site.city_level, Some(6));

    assert_eq!(right_site.city_color, city.secondary_color);
    assert_eq!(right_site.partner_city_color, Some(city.color));
    assert_eq!(right_site.partner_coord, Some(left));
    assert_eq!(right_site.city_level, Some(6));
}
