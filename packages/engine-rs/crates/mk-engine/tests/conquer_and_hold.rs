//! Integration tests for GitHub issue #465: Scenario — Conquer and Hold.

use arrayvec::ArrayVec;
use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::scenarios::{
    conquer_and_hold_2p, conquer_and_hold_3p, conquer_and_hold_4p, conquer_and_hold_4p_revealed,
    get_scenario, SCENARIO_CONQUER_AND_HOLD_2P, SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
    SCENARIO_CONQUER_AND_HOLD_3P, SCENARIO_CONQUER_AND_HOLD_4P,
    SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
};
use mk_data::tactics::TACTIC_EARLY_BIRD;
use mk_data::tiles::{get_tile_hexes, is_core_tile};
use mk_data::units::{
    is_elite_unit, UNIT_ALTEM_GUARDIANS, UNIT_ALTEM_MAGES, UNIT_DELPHANA_MASTERS,
    UNIT_HERBALIST, UNIT_PEASANTS,
};
use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::client_state::to_client_state;
use mk_engine::cooperative_assault::apply_propose;
use mk_engine::end_turn::end_turn;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::movement::{evaluate_move_entry, execute_move, MoveBlockReason, MoveError};
use mk_engine::scoring::calculate_final_scores;
use mk_engine::setup::{create_multiplayer_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::*;
use mk_types::hex::{HexCoord, HexDirection, TILE_HEX_OFFSETS};
use mk_types::ids::{EnemyTokenId, PlayerId, TacticId, UnitId};
use mk_types::legal_action::LegalAction;
use mk_types::scoring::{BaseScoreMode, ScoringModuleType};
use mk_types::state::*;
use std::collections::BTreeSet;

fn setup_ch_game(seed: u32, scenario_id: &str, heroes: &[Hero]) -> GameState {
    let config = get_scenario(scenario_id).expect("scenario must exist");
    let mut state = create_multiplayer_game(seed, heroes, config, scenario_id);
    place_initial_tiles(&mut state);
    state
}

fn enter_player_turns(state: &mut GameState) {
    state.round_phase = RoundPhase::PlayerTurns;
    state.tactics_selection_order.clear();
    state.current_tactic_selector = None;
    state.current_player_index = 0;
    for (i, player) in state.players.iter_mut().enumerate() {
        player.selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        player.id = PlayerId::from(format!("player_{i}"));
    }
    state.turn_order = state.players.iter().map(|p| p.id.clone()).collect();
}

fn set_site_hex(
    state: &mut GameState,
    coord: HexCoord,
    site_type: SiteType,
    owner: Option<&str>,
    is_conquered: bool,
) {
    let owner_id = owner.map(PlayerId::from);
    let hex = state
        .map
        .hexes
        .entry(coord.key())
        .or_insert_with(|| HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingB,
            site: None,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        });
    hex.terrain = Terrain::Plains;
    hex.rampaging_enemies.clear();
    hex.enemies.clear();
    hex.site = Some(Site {
        site_type,
        owner: owner_id.clone(),
        is_conquered,
        is_burned: false,
        is_secret: false,
        city_color: None,
        mine_color: None,
        deep_mine_colors: None,
    });
    hex.shield_tokens.clear();
    if let Some(id) = owner_id {
        hex.shield_tokens.push(id);
    }
}

fn end_round_via_end_turn(state: &mut GameState) {
    let player_count = state.players.len();
    for p in &mut state.players {
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        p.flags.remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
        p.end_turn_step = EndTurnStage::Start;
        p.pending.active = None;
        p.pending.deferred.clear();
    }
    let first_id = state.turn_order[0].clone();
    state.end_of_round_announced_by = Some(first_id.clone());
    state.players_with_final_turn = state
        .players
        .iter()
        .filter(|p| !p.flags.contains(PlayerFlags::ELIMINATED) && p.id != first_id)
        .map(|p| p.id.clone())
        .collect();
    state.round_phase = RoundPhase::PlayerTurns;
    state.current_player_index = 0;

    let starting_round = state.round;
    for step in 0..player_count {
        let active_id = state.turn_order[state.current_player_index as usize].clone();
        let active_idx = state
            .players
            .iter()
            .position(|p| p.id == active_id)
            .expect("active player");
        state.players[active_idx]
            .flags
            .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let _ = end_turn(state, active_idx).expect("end_turn should succeed");
        if state.game_ended || state.round > starting_round {
            break;
        }
        assert!(step < player_count, "round should finish within one pass");
    }
}

#[test]
fn predefined_setup_invariants_and_25_vp_total() {
    let state = setup_ch_game(
        42,
        SCENARIO_CONQUER_AND_HOLD_2P,
        &[Hero::Arythea, Hero::Tovak],
    );

    assert_eq!(state.map.tile_slots.len(), 10);
    assert_eq!(state.map.tiles.len(), 4); // StartingB + 3 revealed Countryside
    assert_eq!(state.map.tiles[0].tile_id, TileId::StartingB);
    assert_eq!(state.map.tiles[0].center_coord, HexCoord::new(0, 0));
    assert_eq!(state.map.tile_deck.countryside.len(), 2);
    assert_eq!(state.map.tile_deck.core.len(), 4);
    assert_eq!(
        state
            .map
            .tile_slots
            .values()
            .filter(|s| !s.filled && s.slot_tier == Some(PredefinedTileTier::Countryside))
            .count(),
        2
    );
    assert_eq!(
        state
            .map
            .tile_slots
            .values()
            .filter(|s| !s.filled && s.slot_tier == Some(PredefinedTileTier::Core))
            .count(),
        4
    );

    // Revealed variant puts all 10 tiles (70 distinct hexes) on the map with 25 total VP.
    let revealed = setup_ch_game(
        42,
        SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
        &[Hero::Arythea, Hero::Tovak],
    );
    assert_eq!(revealed.map.tiles.len(), 10);
    assert_eq!(revealed.map.hexes.len(), 70);
    assert!(revealed.map.tile_deck.countryside.is_empty());
    assert!(revealed.map.tile_deck.core.is_empty());

    let mut keeps = 0;
    let mut towers = 0;
    let mut cities = 0;
    let mut distinct = BTreeSet::new();
    for tile in &revealed.map.tiles {
        for off in &TILE_HEX_OFFSETS {
            let c = HexCoord::new(tile.center_coord.q + off.q, tile.center_coord.r + off.r);
            assert!(distinct.insert((c.q, c.r)), "overlapping hex at {c:?}");
        }
    }
    for hex in revealed.map.hexes.values() {
        if let Some(site) = &hex.site {
            match site.site_type {
                SiteType::Keep => keeps += 1,
                SiteType::MageTower => towers += 1,
                SiteType::City => {
                    cities += 1;
                    assert_eq!(site.city_color, Some(BasicManaColor::White));
                }
                _ => {}
            }
        }
    }
    assert_eq!(cities, 1);
    assert_eq!(keeps, 5);
    assert_eq!(towers, 5);
    assert_eq!(keeps * 3 + towers * 2, 25);
}

#[test]
fn white_city_blocked_for_move_and_coop_while_city_keep_remains_enterable() {
    let mut state = setup_ch_game(
        7,
        SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
        &[Hero::Arythea, Hero::Tovak],
    );
    enter_player_turns(&mut state);

    let (city_coord, city_tile_center) = state
        .map
        .tiles
        .iter()
        .find(|t| t.tile_id == TileId::Core7WhiteCity)
        .map(|t| (t.center_coord, t.center_coord))
        .expect("White City tile must exist");
    let keep_local = get_tile_hexes(TileId::Core7WhiteCity)
        .unwrap()
        .iter()
        .find(|h| h.site_type == Some(SiteType::Keep))
        .unwrap()
        .local;
    let keep_coord = HexCoord::new(
        city_tile_center.q + keep_local.q,
        city_tile_center.r + keep_local.r,
    );

    // Adjacent to White City CENTER; place a city defender so only cities_can_be_entered blocks coop.
    let adj_hex = city_coord.neighbor(HexDirection::E);
    let adj_hex2 = city_coord.neighbor(HexDirection::NE);
    state.players[0].position = Some(adj_hex);
    state.players[1].position = Some(adj_hex2);
    state.players[0].move_points = 10;
    state.map.hexes.get_mut(&city_coord.key()).unwrap().enemies.push(HexEnemy {
        token_id: EnemyTokenId::from("guard_1"),
        color: EnemyColor::White,
        is_revealed: true,
    });

    assert_eq!(
        evaluate_move_entry(&state, 0, city_coord).block_reason,
        Some(MoveBlockReason::CityEntryBlocked)
    );
    assert!(matches!(
        execute_move(&mut state, 0, city_coord),
        Err(MoveError::Blocked(MoveBlockReason::CityEntryBlocked))
    ));
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == city_coord)));
    assert!(apply_propose(&mut state, 0, city_coord, &[1], &[(0, 1)]).is_err());

    // Keep on Core7WhiteCity (W) remains passable and assaultable.
    state.players[0].position = Some(keep_coord.neighbor(HexDirection::W));
    let keep_entry = evaluate_move_entry(&state, 0, keep_coord);
    assert!(keep_entry.is_passable(), "White City Keep must remain enterable");
    assert!(execute_move(&mut state, 0, keep_coord).is_ok());
    assert!(state.combat.is_some());
}

#[test]
fn predefined_explore_offers_and_places_core_slot_while_countryside_remains() {
    let mut state = setup_ch_game(
        11,
        SCENARIO_CONQUER_AND_HOLD_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    enter_player_turns(&mut state);

    // Move player onto edge hex of E tile (3, -2), adjacent to Core slot (6, -4), while
    // both hidden Countryside slots (4, -5) and (5, -1) remain unfilled.
    assert_eq!(state.map.tile_deck.countryside.len(), 2);
    let edge_hex = HexCoord::new(4, -2); // E tile (3,-2) + E(1,0) -> distance 1 from (5,-3) on Core (6,-4)
    state.players[0].position = Some(edge_hex);
    state.players[0].move_points = 5;

    let core_slot_center = HexCoord::new(6, -4);
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| {
            matches!(a, LegalAction::Explore { target_center } if *target_center == core_slot_center)
        }),
        "Core slot (6,-4) must be explorable even while Countryside slots remain hidden"
    );

    let mut undo = undo;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Explore {
            target_center: core_slot_center,
        },
        legal.epoch,
    )
    .expect("exploring core slot must succeed");

    let placed = state
        .map
        .tiles
        .iter()
        .find(|t| t.center_coord == core_slot_center)
        .expect("core tile placed at (6,-4)");
    assert!(is_core_tile(placed.tile_id), "must draw a Core tile for Core slot");
    assert_eq!(state.map.tile_deck.countryside.len(), 2);
    assert_eq!(state.map.tile_deck.core.len(), 3);
}

#[test]
fn level_4_units_removed_and_elite_refresh_is_round_gated_even_when_revealed() {
    // Verify level 4 exclusion on all variants.
    for (id, heroes) in [
        (SCENARIO_CONQUER_AND_HOLD_2P, &[Hero::Arythea, Hero::Tovak][..]),
        (SCENARIO_CONQUER_AND_HOLD_3P, &[Hero::Arythea, Hero::Tovak, Hero::Goldyx][..]),
        (SCENARIO_CONQUER_AND_HOLD_4P, &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas][..]),
    ] {
        let state = setup_ch_game(19, id, heroes);
        for excluded in [UNIT_ALTEM_MAGES, UNIT_ALTEM_GUARDIANS, UNIT_DELPHANA_MASTERS] {
            assert!(
                !state.decks.elite_unit_deck.iter().any(|u| u.as_str() == excluded),
                "{id}: elite deck must exclude {excluded}"
            );
        }
        assert!(!state.decks.elite_unit_deck.is_empty());
    }

    // 4p Revealed: Core tiles already revealed at setup, yet Round 2 offer is Regular-only
    // and Round 3 offer includes Elite units.
    let mut state_4p = setup_ch_game(
        23,
        SCENARIO_CONQUER_AND_HOLD_4P_REVEALED,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
    );
    assert!(state_4p.offers.units.iter().all(|u| !is_elite_unit(u.as_str())));
    end_round_via_end_turn(&mut state_4p);
    assert_eq!(state_4p.round, 2);
    assert!(
        state_4p.offers.units.iter().all(|u| !is_elite_unit(u.as_str())),
        "4p Round 2 must still deal Regular-only even with Core tiles revealed"
    );
    end_round_via_end_turn(&mut state_4p);
    assert_eq!(state_4p.round, 3);
    assert!(
        state_4p.offers.units.iter().any(|u| is_elite_unit(u.as_str())),
        "4p Round 3 must deal Elite units"
    );

    // 2p Revealed: Regular-only through Round 3; Elite unlocks at Round 4.
    let mut state_2p = setup_ch_game(
        29,
        SCENARIO_CONQUER_AND_HOLD_2P_REVEALED,
        &[Hero::Arythea, Hero::Tovak],
    );
    end_round_via_end_turn(&mut state_2p);
    assert_eq!(state_2p.round, 2);
    assert!(state_2p.offers.units.iter().all(|u| !is_elite_unit(u.as_str())));
    end_round_via_end_turn(&mut state_2p);
    assert_eq!(state_2p.round, 3);
    assert!(
        state_2p.offers.units.iter().all(|u| !is_elite_unit(u.as_str())),
        "2p Round 3 must still deal Regular-only even with Core tiles revealed"
    );
    end_round_via_end_turn(&mut state_2p);
    assert_eq!(state_2p.round, 4);
    assert!(
        state_2p.offers.units.iter().any(|u| is_elite_unit(u.as_str())),
        "2p Round 4 must deal Elite units"
    );
}

#[test]
fn turn_start_mage_tower_mana_on_tactic_start_mid_round_and_forfeit_guard() {
    let mut state = setup_ch_game(
        31,
        SCENARIO_CONQUER_AND_HOLD_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    let tower_a = HexCoord::new(1, 0);
    let tower_b = HexCoord::new(5, -1); // distant second owned Mage Tower
    let keep_a = HexCoord::new(0, 1);
    let rival_tower = HexCoord::new(-1, 0);

    set_site_hex(&mut state, tower_a, SiteType::MageTower, Some("player_0"), true);
    set_site_hex(&mut state, tower_b, SiteType::MageTower, Some("player_0"), true);
    set_site_hex(&mut state, keep_a, SiteType::Keep, Some("player_0"), true);
    set_site_hex(&mut state, rival_tower, SiteType::MageTower, Some("player_1"), true);

    // 1. Round Turn 1 via SelectTactic: player_0 stands adjacent to tower_a AND keep_a.
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.players[0].pure_mana.clear();
    let mut undo = UndoStack::new();
    // Reverse order: player_1 selects first, player_0 selects second (triggers transition -> PlayerTurns).
    let epoch = state.action_epoch;
    let t1 = state.available_tactics[0].clone();
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::SelectTactic { tactic_id: t1 }, epoch)
        .unwrap();
    let epoch = state.action_epoch;
    let t0 = state.available_tactics[0].clone();
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SelectTactic { tactic_id: t0 }, epoch)
        .unwrap();

    // First active player is player_1 (earlier tactic order), so check player_0 mid-round via end_turn.
    let active_id = state.turn_order[state.current_player_index as usize].clone();
    if active_id.as_str() == "player_0" {
        assert_eq!(
            state.players[0]
                .pure_mana
                .iter()
                .filter(|t| t.color == ManaColor::Gold)
                .count(),
            2,
            "Round Turn 1 must grant 2 Gold tokens (Day) for 2 owned Mage Towers"
        );
    } else {
        // player_1 is NOT near their own Mage Tower (rival_tower is at (-1,0), distance 3 from (2,0)).
        assert_eq!(state.players[1].pure_mana.len(), 0);
        state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        let _ = end_turn(&mut state, 1).expect("end_turn for player_1");
        assert_eq!(
            state.players[0]
                .pure_mana
                .iter()
                .filter(|t| t.color == ManaColor::Gold)
                .count(),
            2,
            "Mid-round turn start must grant 2 Gold tokens (Day) for 2 owned Mage Towers"
        );
    }

    // Keep hand-limit bonus stacks independently with Mage Tower mana: ending turn next to own Keep
    // draws up to hand_limit + 1 (6 cards instead of 5).
    state.players[0].hand.clear();
    state.players[0].hand_limit = 5;
    state.players[0].deck = vec![mk_types::ids::CardId::from(mk_data::cards::CARD_MARCH); 8];
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].end_turn_step = EndTurnStage::Start;
    let _ = end_turn(&mut state, 0).expect("end_turn for player_0");
    assert_eq!(state.players[0].hand.len(), 6, "Keep +1 hand limit must apply alongside Mage Tower mana");

    // 2. Night grants Black tokens when player_0 starts their turn near own Mage Tower.
    state.players[0].pure_mana.clear();
    state.time_of_day = TimeOfDay::Night;
    state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1].end_turn_step = EndTurnStage::Start;
    let _ = end_turn(&mut state, 1).expect("advance to player_0 at Night");
    assert_eq!(
        state.players[0]
            .pure_mana
            .iter()
            .filter(|t| t.color == ManaColor::Black)
            .count(),
        2
    );

    // 3. Standing next to rival Mage Tower grants 0.
    state.players[0].pure_mana.clear();
    state.players[0].position = Some(rival_tower.neighbor(HexDirection::W));
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].end_turn_step = EndTurnStage::Start;
    let _ = end_turn(&mut state, 0).expect("end_turn for player_0");
    state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1].end_turn_step = EndTurnStage::Start;
    let _ = end_turn(&mut state, 1).expect("advance to player_0 next to rival tower");
    assert!(state.players[0].pure_mana.is_empty());

    // 4. ForfeitTurn does NOT grant Mage Tower start-of-turn mana when advancing into player_0's turn.
    state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].end_turn_step = EndTurnStage::Start;
    let _ = end_turn(&mut state, 0).expect("end_turn for player_0 before forfeit check");
    state.players[0].position = Some(tower_a);
    state.players[0].pure_mana.clear();
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].pending.active = None;
    state.players[0].flags = PlayerFlags::empty();
    state.end_of_round_announced_by = Some(PlayerId::from("player_1"));
    state.players_with_final_turn = vec![PlayerId::from("player_0")];
    state.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[1].end_turn_step = EndTurnStage::Start;
    let _ = end_turn(&mut state, 1).expect("advance into player_0's forfeit turn");
    assert_eq!(
        state.turn_order[state.current_player_index as usize].as_str(),
        "player_0"
    );
    assert!(
        state.players[0].pure_mana.is_empty(),
        "turn start requiring ForfeitTurn must not grant Mage Tower mana"
    );
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ForfeitTurn));
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn, legal.epoch).unwrap();
    assert!(state.players[0].pure_mana.is_empty());
}

#[test]
fn conquer_and_hold_no_rep_loss_no_spell_cross_recruit_and_scaled_assault_fame() {
    let mut state = setup_ch_game(
        37,
        SCENARIO_CONQUER_AND_HOLD_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    enter_player_turns(&mut state);

    // 1. Assaulting unconquered Mage Tower: 0 rep loss, no Spell reward on conquest.
    let tower_coord = HexCoord::new(1, 0);
    set_site_hex(&mut state, tower_coord, SiteType::MageTower, None, false);
    // Clear any random rampaging neighbors so assault enters combat immediately.
    for dir in HexDirection::ALL {
        let nb = tower_coord.neighbor(dir);
        if let Some(h) = state.map.hexes.get_mut(&nb.key()) {
            h.rampaging_enemies.clear();
            h.enemies.clear();
        }
    }
    let violet_token = state.enemy_tokens.violet_draw.remove(0);
    state.map.hexes.get_mut(&tower_coord.key()).unwrap().enemies.push(HexEnemy {
        token_id: violet_token,
        color: EnemyColor::Violet,
        is_revealed: false,
    });
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 10;
    let rep_before = state.players[0].reputation;
    execute_move(&mut state, 0, tower_coord).unwrap();
    assert_eq!(state.players[0].reputation, rep_before, "no rep loss for Mage Tower assault");

    // Defeat the enemy and end combat phase cleanly.
    {
        let combat = state.combat.as_mut().unwrap();
        for e in &mut combat.enemies {
            e.is_defeated = true;
        }
        combat.phase = CombatPhase::Attack;
    }
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, legal.epoch).unwrap();
    assert!(state.combat.is_none());
    assert!(state.players[0].pending.deferred.is_empty(), "no Spell reward on Mage Tower conquest");
    let tower_site = state.map.hexes.get(&tower_coord.key()).unwrap().site.as_ref().unwrap();
    assert!(tower_site.is_conquered);
    assert_eq!(tower_site.owner.as_ref().map(|p| p.as_str()), Some("player_0"));

    // 2. Cross-recruitment at owned Mage Tower (Monastery unit) and owned Keep (Village unit).
    state.offers.units = vec![UnitId::from(UNIT_HERBALIST), UnitId::from(UNIT_PEASANTS)];
    state.players[0].influence_points = 20;
    state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_HERBALIST)),
        "Monastery unit must be recruitable at owned Mage Tower in Conquer & Hold"
    );

    let keep_coord = HexCoord::new(0, 1);
    set_site_hex(&mut state, keep_coord, SiteType::Keep, Some("player_0"), true);
    state.players[0].position = Some(keep_coord);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS)),
        "Village unit must be recruitable at owned Keep in Conquer & Hold"
    );

    // 3. Rival assault on unoccupied owned Mage Tower scales 1 (R1-2), 2 (R3-4), 3 (R5-6) Violet tokens,
    //    incurs 0 rep loss, and halves defeated garrison fame rounded up on partial-defeat retreat.
    for (round, expected_draws) in [(1, 1), (3, 2), (5, 3)] {
        let mut s = setup_ch_game(
            41 + round,
            SCENARIO_CONQUER_AND_HOLD_2P,
            &[Hero::Arythea, Hero::Tovak],
        );
        enter_player_turns(&mut s);
        s.round = round;
        let t_coord = HexCoord::new(1, 0);
        set_site_hex(&mut s, t_coord, SiteType::MageTower, Some("player_1"), true);
        for dir in HexDirection::ALL {
            let nb = t_coord.neighbor(dir);
            if let Some(h) = s.map.hexes.get_mut(&nb.key()) {
                h.rampaging_enemies.clear();
                h.enemies.clear();
            }
        }
        s.players[0].position = Some(HexCoord::new(0, 0));
        s.players[0].move_points = 10;
        let rep0 = s.players[0].reputation;
        execute_move(&mut s, 0, t_coord).unwrap();
        let combat = s.combat.as_ref().unwrap();
        assert_eq!(combat.combat_context, CombatContext::OtherPlayerFortifiedSite);
        assert_eq!(combat.enemies.len(), expected_draws, "round {round} draw count");
        assert!(combat.enemies.iter().all(|e| {
            let eid = enemy_id_from_token(e.token_id().as_ref().unwrap());
            get_enemy(&eid).is_some_and(|d| d.color == EnemyColor::Violet)
        }));
        assert_eq!(s.players[0].reputation, rep0, "round {round}: 0 rep loss");

        if round == 1 {
            // Full victory on rival-owned Mage Tower: halves fame rounded up, transfers ownership,
            // replaces shield token, and queues no Spell reward.
            let eid = s.combat.as_ref().unwrap().enemies[0].enemy_id.clone();
            let target_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
            let full_fame = get_enemy(eid.as_str()).unwrap().fame;
            s.players[0].fame = 0;
            s.players[0].combat_accumulator.attack.normal = 40;
            s.players[0].combat_accumulator.attack.normal_elements.physical = 40;
            {
                let combat = s.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                combat.declared_attack_targets = Some(vec![target_id]);
                combat.declared_attack_type = Some(CombatType::Melee);
            }
            let mut u = UndoStack::new();
            let l = enumerate_legal_actions_with_undo(&s, 0, &u);
            apply_legal_action(&mut s, &mut u, 0, &LegalAction::ResolveAttack, l.epoch).unwrap();
            assert_eq!(s.players[0].fame, full_fame.div_ceil(2) as i32);
            let l = enumerate_legal_actions_with_undo(&s, 0, &u);
            apply_legal_action(&mut s, &mut u, 0, &LegalAction::EndCombatPhase, l.epoch).unwrap();
            assert_eq!(s.players[0].fame, full_fame.div_ceil(2) as i32);
            let hex = s.map.hexes.get(&t_coord.key()).unwrap();
            assert_eq!(hex.site.as_ref().unwrap().owner.as_ref().map(|p| p.as_str()), Some("player_0"));
            assert_eq!(hex.shield_tokens, vec![PlayerId::from("player_0")]);
            assert!(s.players[0].pending.deferred.is_empty());
        } else if round == 3 {
            // Partial defeat: defeat 1 of 2 garrison tokens, leave 1 alive, then end combat (retreat).
            let defeated_eid = s.combat.as_ref().unwrap().enemies[0].enemy_id.clone();
            let target_id = s.combat.as_ref().unwrap().enemies[0].instance_id.clone();
            let defeated_fame = get_enemy(defeated_eid.as_str()).unwrap().fame;
            s.players[0].fame = 0;
            s.players[0].combat_accumulator.attack.normal = 40;
            s.players[0].combat_accumulator.attack.normal_elements.physical = 40;
            {
                let combat = s.combat.as_mut().unwrap();
                combat.phase = CombatPhase::Attack;
                combat.declared_attack_targets = Some(vec![target_id]);
                combat.declared_attack_type = Some(CombatType::Melee);
            }
            let mut u = UndoStack::new();
            let l = enumerate_legal_actions_with_undo(&s, 0, &u);
            apply_legal_action(&mut s, &mut u, 0, &LegalAction::ResolveAttack, l.epoch).unwrap();
            assert_eq!(
                s.players[0].fame,
                defeated_fame.div_ceil(2) as i32,
                "partial defeat must award halved garrison fame rounded up"
            );
            let l = enumerate_legal_actions_with_undo(&s, 0, &u);
            apply_legal_action(&mut s, &mut u, 0, &LegalAction::EndCombatPhase, l.epoch).unwrap();
            assert_eq!(
                s.players[0].fame,
                defeated_fame.div_ceil(2) as i32,
                "partial-defeat retreat must halve defeated garrison fame rounded up"
            );
            // Ownership stays with player_1 and hero retreats to (0,0).
            assert_eq!(
                s.map.hexes.get(&t_coord.key()).unwrap().site.as_ref().unwrap().owner.as_ref().map(|p| p.as_str()),
                Some("player_1")
            );
            assert_eq!(s.players[0].position, Some(HexCoord::new(0, 0)));
        }
    }
}

#[test]
fn pvp_occupied_and_empty_garrison_pile_guards_match_evaluate_and_execute() {
    let mut state = setup_ch_game(
        53,
        SCENARIO_CONQUER_AND_HOLD_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    enter_player_turns(&mut state);
    let tower_coord = HexCoord::new(1, 0);
    set_site_hex(&mut state, tower_coord, SiteType::MageTower, Some("player_1"), true);
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 10;

    // Owner present with flipped token (PvP disallowed) -> PvPOccupied / PvpKeepBlocked and omitted.
    state.players[1].position = Some(tower_coord);
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    assert_eq!(
        evaluate_move_entry(&state, 0, tower_coord).block_reason,
        Some(MoveBlockReason::PvPOccupied)
    );
    assert!(matches!(
        execute_move(&mut state, 0, tower_coord),
        Err(MoveError::PvpKeepBlocked(
            mk_types::enums::PvpBlockReason::DefenderTokenFlipped
        ))
    ));
    let undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == tower_coord)));

    // Owner present with face-up token and empty Violet pile -> PvP allowed without drawing tokens.
    state.players[1]
        .flags
        .remove(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    let mut pvp_state = state.clone();
    pvp_state.enemy_tokens.violet_draw.clear();
    pvp_state.enemy_tokens.violet_discard.clear();
    assert!(evaluate_move_entry(&pvp_state, 0, tower_coord).is_passable());
    let rep_before = pvp_state.players[0].reputation;
    execute_move(&mut pvp_state, 0, tower_coord).unwrap();
    assert!(pvp_state.pvp_combat.is_some());
    assert!(pvp_state.combat.is_none());
    assert!(pvp_state.pvp_combat.as_ref().unwrap().is_at_fortified_site);
    assert_eq!(pvp_state.players[0].reputation, rep_before);

    // Owner leaves, but Violet pile is completely empty -> NoGarrisonTokens and omitted from legal actions.
    state.players[1].position = Some(HexCoord::new(2, 0));
    state.enemy_tokens.violet_draw.clear();
    state.enemy_tokens.violet_discard.clear();
    assert_eq!(
        evaluate_move_entry(&state, 0, tower_coord).block_reason,
        Some(MoveBlockReason::NoGarrisonTokens)
    );
    assert!(matches!(
        execute_move(&mut state, 0, tower_coord),
        Err(MoveError::Blocked(MoveBlockReason::NoGarrisonTokens))
    ));
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { target, .. } if *target == tower_coord)));
}

#[test]
fn victory_points_scoring_round_limits_ties_and_client_state() {
    // 1. Sole winner: player_0 owns 2 Keeps (6 VP) + 2 Mage Towers (4 VP) = 10; player_1 owns 1 Keep (3 VP).
    let mut state = setup_ch_game(
        61,
        SCENARIO_CONQUER_AND_HOLD_2P,
        &[Hero::Arythea, Hero::Tovak],
    );
    enter_player_turns(&mut state);
    state.round = 6;
    set_site_hex(&mut state, HexCoord::new(1, 0), SiteType::Keep, Some("player_0"), true);
    set_site_hex(&mut state, HexCoord::new(2, 0), SiteType::Keep, Some("player_0"), true);
    set_site_hex(&mut state, HexCoord::new(0, 1), SiteType::MageTower, Some("player_0"), true);
    set_site_hex(&mut state, HexCoord::new(-1, 0), SiteType::MageTower, Some("player_0"), true);
    set_site_hex(&mut state, HexCoord::new(1, -1), SiteType::Keep, Some("player_1"), true);

    end_round_via_end_turn(&mut state);
    assert!(state.game_ended, "2p Conquer and Hold must end after Round 6");
    assert_eq!(state.winning_player_id.as_ref().map(|p| p.as_str()), Some("player_0"));
    let score = state.final_score_result.as_ref().unwrap();
    assert_eq!(score.config.base_score_mode, BaseScoreMode::VictoryPoints);
    assert!(!score.is_tied);
    assert_eq!(score.player_results[0].total_score, 10);
    assert_eq!(score.player_results[1].total_score, 3);
    assert!(score.player_results[0].achievements.is_none());
    assert_eq!(score.player_results[0].module_results[0].module_type, ScoringModuleType::VictoryPoints);

    let client = to_client_state(&state, &PlayerId::from("player_0"));
    assert_eq!(client.scenario_id.as_ref().map(|s| s.as_str()), Some(SCENARIO_CONQUER_AND_HOLD_2P));
    assert_eq!(client.winning_player_id.as_ref().map(|p| p.as_str()), Some("player_0"));
    assert!(client.final_score_result.is_some());

    // 2. Tie (12-12 with 1 VP unconquered): winning_player_id == None, is_tied == true.
    let mut tie = setup_ch_game(
        67,
        SCENARIO_CONQUER_AND_HOLD_3P,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
    );
    enter_player_turns(&mut tie);
    tie.round = 4;
    // player_0: 2 Keeps + 3 Mage Towers = 6 + 6 = 12 VP
    for c in [(1, 0), (2, 0)] {
        set_site_hex(&mut tie, HexCoord::new(c.0, c.1), SiteType::Keep, Some("player_0"), true);
    }
    for c in [(0, 1), (-1, 0), (1, -1)] {
        set_site_hex(&mut tie, HexCoord::new(c.0, c.1), SiteType::MageTower, Some("player_0"), true);
    }
    // player_1: 2 Keeps + 3 Mage Towers = 6 + 6 = 12 VP
    for c in [(3, -2), (4, -2)] {
        set_site_hex(&mut tie, HexCoord::new(c.0, c.1), SiteType::Keep, Some("player_1"), true);
    }
    for c in [(2, 1), (3, 0), (4, -1)] {
        set_site_hex(&mut tie, HexCoord::new(c.0, c.1), SiteType::MageTower, Some("player_1"), true);
    }
    // Clear any other keeps/towers so only exact counts above exist.
    for hex in tie.map.hexes.values_mut() {
        if let Some(site) = &mut hex.site {
            if matches!(site.site_type, SiteType::Keep | SiteType::MageTower) && !site.is_conquered {
                hex.site = None;
            }
        }
    }
    end_round_via_end_turn(&mut tie);
    assert!(tie.game_ended, "3p Conquer and Hold must end after Round 4");
    assert!(tie.winning_player_id.is_none());
    let tie_score = tie.final_score_result.as_ref().unwrap();
    assert!(tie_score.is_tied);
    assert_eq!(tie_score.player_results[0].total_score, 12);
    assert_eq!(tie_score.player_results[1].total_score, 12);

    // 3. Legacy CombatContext serde alias & BaseScoreMode::VictoryPoints without module fallback.
    let ctx: CombatContext = serde_json::from_str("\"other_player_keep\"").unwrap();
    assert_eq!(ctx, CombatContext::OtherPlayerFortifiedSite);

    let mut fallback = conquer_and_hold_4p();
    fallback.scoring_config.as_mut().unwrap().modules.clear();
    let mut fb_state = create_multiplayer_game(
        71,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        fallback,
        SCENARIO_CONQUER_AND_HOLD_4P,
    );
    set_site_hex(&mut fb_state, HexCoord::new(1, 0), SiteType::Keep, Some("player_0"), true);
    set_site_hex(&mut fb_state, HexCoord::new(0, 1), SiteType::MageTower, Some("player_0"), true);
    let fb_score = calculate_final_scores(&fb_state);
    assert_eq!(fb_score.player_results[0].base_score, 5);
    assert_eq!(fb_score.player_results[0].total_score, 5);
    assert!(conquer_and_hold_2p().elite_unlock_round == Some(4));
    assert!(conquer_and_hold_3p().elite_unlock_round == Some(3));
    assert!(conquer_and_hold_4p_revealed().reveal_all_tiles_at_setup);
}
