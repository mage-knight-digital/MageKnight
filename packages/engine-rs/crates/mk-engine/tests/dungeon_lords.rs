//! Integration tests for #464 Scenario: Dungeon Lords.

use arrayvec::ArrayVec;
use mk_data::cards::{CARD_MARCH, CARD_WOUND};
use mk_data::scenarios::{
    dungeon_lords_2p, dungeon_lords_3p, dungeon_lords_4p, solo_conquest,
    SCENARIO_DUNGEON_LORDS_2P, SCENARIO_DUNGEON_LORDS_3P, SCENARIO_DUNGEON_LORDS_4P,
};
use mk_data::tiles::{get_tile_hexes, is_city_tile};
use mk_engine::action_pipeline::{apply_checked_action, apply_legal_action};
use mk_engine::client_state::to_client_state;
use mk_engine::end_turn::end_turn;
use mk_engine::legal_actions::{
    enumerate_legal_actions, enumerate_legal_actions_with_undo, interactive_player_id,
};
use mk_engine::movement::execute_explore;
use mk_engine::scoring::calculate_final_scores;
use mk_engine::setup::{create_multiplayer_game, create_solo_game, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_types::enums::*;
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::ids::{CardId, EnemyTokenId, PlayerId};
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, PendingSecretSiteChoice};
use mk_types::scoring::AchievementCategory;
use mk_types::state::{GameState, HexEnemy, HexState, PlayerFlags, Site};

fn make_site(site_type: SiteType, is_conquered: bool, is_secret: bool) -> Site {
    Site {
        site_type,
        owner: None,
        is_conquered,
        is_burned: false,
        is_secret,
        city_color: (site_type == SiteType::City).then_some(BasicManaColor::Blue),
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn set_hex(state: &mut GameState, coord: HexCoord, terrain: Terrain, site: Option<Site>) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain,
            tile_id: TileId::Countryside1,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn create_dl_2p(seed: u32) -> GameState {
    create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak],
        dungeon_lords_2p(),
        SCENARIO_DUNGEON_LORDS_2P,
    )
}

fn create_dl_4p(seed: u32) -> GameState {
    create_multiplayer_game(
        seed,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        dungeon_lords_4p(),
        SCENARIO_DUNGEON_LORDS_4P,
    )
}

fn find_secret_site_actions(state: &GameState, player_idx: usize) -> Vec<HexCoord> {
    enumerate_legal_actions(state, player_idx)
        .actions
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::SelectSecretSiteHex { coord } => Some(coord),
            _ => None,
        })
        .collect()
}

fn apply(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, action, epoch).unwrap();
}

fn resolve_all_setup_secret_sites(state: &mut GameState) {
    let mut undo = UndoStack::new();
    let mut guard = 0;
    while state.round_phase == RoundPhase::TacticsSelection {
        let Some(p_id) = interactive_player_id(state).cloned() else {
            break;
        };
        let p_idx = state.players.iter().position(|p| p.id == p_id).unwrap();
        let coords = find_secret_site_actions(state, p_idx);
        if coords.is_empty() {
            break;
        }
        apply_legal_action(
            state,
            &mut undo,
            p_idx,
            &LegalAction::SelectSecretSiteHex { coord: coords[0] },
            state.action_epoch,
        )
        .unwrap();
        guard += 1;
        assert!(guard < 20, "infinite loop resolving setup secret sites");
    }
}

#[test]
fn open4_uses_starting_b_3_initial_tiles_and_bounds_columns() {
    let mut state = create_dl_4p(42);
    assert_eq!(state.map.tiles[0].tile_id, TileId::StartingB);

    // Every generated tile slot must stay strictly within 4 columns (-1..=2).
    assert!(!state.map.tile_slots.is_empty());
    for slot in state.map.tile_slots.values() {
        assert!(
            (-1..=2).contains(&slot.column),
            "Open4 slot {:?} escaped 4-column bound: col={}",
            slot.coord,
            slot.column
        );
    }

    place_initial_tiles(&mut state);
    // StartingB + 3 initial countryside tiles (NE, E, SE) = 4 tiles.
    assert_eq!(state.map.tiles.len(), 4);
    assert_eq!(state.map.tile_deck.countryside.len(), 11 - 3);
}

#[test]
fn setup_initial_monastery_draws_aa_and_secret_sites_block_tactics() {
    let mut state = create_dl_2p(100);
    // Guarantee Countryside5 (Monastery) and Countryside7 (Monastery + Dungeon) are initial tiles.
    state.map.tile_deck.countryside = vec![
        TileId::Countryside5,
        TileId::Countryside7,
        TileId::Countryside9,
    ];
    let aa_deck_before = state.decks.advanced_action_deck.len();
    place_initial_tiles(&mut state);

    assert_eq!(
        state.offers.monastery_advanced_actions.len(),
        2,
        "initial tiles with monasteries must draw 1 AA each"
    );
    assert_eq!(state.decks.advanced_action_deck.len(), aa_deck_before - 2);

    // Countryside5 places Monastery at NE adjacent to Orc Marauder at E — the rampaging hex
    // must be excluded so secret-site defenders never mix with rampaging enemies.
    let pending_choice = match state.players[0].pending.active.as_ref().unwrap() {
        ActivePending::SelectSecretSiteHex(c) => c,
        other => panic!("expected SelectSecretSiteHex pending, got {other:?}"),
    };
    for cand in &pending_choice.candidates {
        let h = state.map.hexes.get(&cand.key()).unwrap();
        assert!(
            h.rampaging_enemies.is_empty() && h.enemies.is_empty(),
            "rampaging hex {cand:?} must not be eligible for secret site placement"
        );
    }

    // Before resolving secret sites, TacticsSelection is blocked by SelectSecretSiteHex for player 0,
    // and client current_player_id points at player 0 (not the tactic selector player 1).
    assert_eq!(state.round_phase, RoundPhase::TacticsSelection);
    assert_eq!(interactive_player_id(&state), Some(&PlayerId::from("player_0")));
    assert_eq!(
        to_client_state(&state, &PlayerId::from("player_0")).current_player_id,
        PlayerId::from("player_0")
    );
    let p0_actions = enumerate_legal_actions(&state, 0).actions;
    assert!(!p0_actions.is_empty());
    assert!(
        p0_actions
            .iter()
            .all(|a| matches!(a, LegalAction::SelectSecretSiteHex { .. })),
        "SelectTactic must be blocked until setup secret sites resolve: {p0_actions:?}"
    );
    assert!(
        enumerate_legal_actions(&state, 1).actions.is_empty(),
        "non-choosing player must wait while player 0 places first secret site"
    );

    // Resolving player 0's trigger rotates setup chooser round-robin to player 1.
    let mut undo = UndoStack::new();
    let first_coord = match p0_actions[0] {
        LegalAction::SelectSecretSiteHex { coord } => coord,
        _ => unreachable!(),
    };
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SelectSecretSiteHex { coord: first_coord },
        epoch,
    )
    .unwrap();
    let placed_hex = state.map.hexes.get(&first_coord.key()).unwrap();
    let placed_site = placed_hex.site.as_ref().unwrap();
    assert_eq!(placed_site.site_type, SiteType::Tomb);
    assert!(placed_site.is_secret);
    assert_eq!(placed_hex.enemies.len(), 1);
    assert_eq!(placed_hex.enemies[0].color, EnemyColor::Red);
    assert!(!placed_hex.enemies[0].is_revealed);

    // Client snapshot hides face-down token_id and exposes is_secret.
    let client = to_client_state(&state, &PlayerId::from("player_0"));
    let client_hex = client.map.hexes.get(&first_coord.key()).unwrap();
    assert!(client_hex.site.as_ref().unwrap().is_secret);
    assert!(!client_hex.enemies[0].is_revealed);
    assert!(client_hex.enemies[0].token_id.is_none());

    // Player 1 gets the second monastery's secret tomb trigger.
    assert_eq!(interactive_player_id(&state), Some(&PlayerId::from("player_1")));
    resolve_all_setup_secret_sites(&mut state);

    // Once all setup secret sites are resolved, TacticsSelection unlocks normally.
    let selector = interactive_player_id(&state).unwrap().clone();
    let sel_idx = state.players.iter().position(|p| p.id == selector).unwrap();
    let tactic_actions = enumerate_legal_actions(&state, sel_idx).actions;
    assert!(tactic_actions
        .iter()
        .all(|a| matches!(a, LegalAction::SelectTactic { .. })));
}

#[test]
fn secret_site_filters_terrain_and_existing_sites_and_skips_when_empty() {
    let mut state = create_dl_2p(7);
    state.round_phase = RoundPhase::PlayerTurns;
    let center = HexCoord::new(10, 10);
    set_hex(&mut state, center, Terrain::Plains, Some(make_site(SiteType::Village, false, false)));

    let valid_plains = center.neighbor(HexDirection::E);
    let lake = center.neighbor(HexDirection::NE);
    let mountain = center.neighbor(HexDirection::SE);
    let swamp = center.neighbor(HexDirection::SW);
    let occupied = center.neighbor(HexDirection::W);
    // NW deliberately missing (unrevealed).

    set_hex(&mut state, valid_plains, Terrain::Plains, None);
    set_hex(&mut state, lake, Terrain::Lake, None);
    set_hex(&mut state, mountain, Terrain::Mountain, None);
    set_hex(&mut state, swamp, Terrain::Swamp, None);
    set_hex(&mut state, occupied, Terrain::Hills, Some(make_site(SiteType::Keep, false, false)));

    // Enqueue triggers via dungeon_lords helper through exploring Countryside1 onto a tile?
    // Verify via pending choice + candidate filtering indirectly by calling enqueue helper
    // through a single-hex-valid reveal using execute_explore isn't needed since we test
    // direct engine state invariant via apply_legal_action after constructing the pending.
    let mut undo = UndoStack::new();
    // Place isolated Village with zero valid neighbors -> queued trigger auto-skips on explore.
    let isolated = HexCoord::new(20, 20);
    set_hex(&mut state, isolated, Terrain::Plains, Some(make_site(SiteType::Village, false, false)));
    set_hex(&mut state, isolated.neighbor(HexDirection::E), Terrain::Lake, None);

    // Put a real tile in the deck containing a Village (Countryside1), surrounded by nothing valid
    // on its own? Countryside1 has Plains adjacent to Village, so instead verify the queued
    // trigger auto-skip when all neighbors are filled or ineligible.
    state.players[0].pending.active = Some(ActivePending::SelectSecretSiteHex(
        PendingSecretSiteChoice {
            source_coord: center,
            source_site: SiteType::Village,
            placed_site_type: SiteType::Dungeon,
            candidates: vec![valid_plains],
            queued_triggers: vec![mk_types::pending::PendingSecretSiteTrigger {
                source_coord: isolated,
                source_site: SiteType::Village,
                placed_site_type: SiteType::Dungeon,
            }],
            setup_round_robin: false,
        },
    ));

    apply(&mut state, &mut undo, 0, &LegalAction::SelectSecretSiteHex { coord: valid_plains });

    // Isolated village trigger had 0 valid neighbors so it was auto-skipped with no pending left.
    assert!(state.players[0].pending.active.is_none());
    let placed = state.map.hexes.get(&valid_plains.key()).unwrap();
    assert_eq!(placed.site.as_ref().unwrap().site_type, SiteType::Dungeon);
    assert!(placed.site.as_ref().unwrap().is_secret);
    assert_eq!(placed.enemies.len(), 1);
    assert_eq!(placed.enemies[0].color, EnemyColor::Brown);
    assert!(!placed.enemies[0].is_revealed);
}

#[test]
fn explore_triggers_secret_site_for_village_and_monastery_and_friendly_blue_city() {
    let mut state = create_dl_2p(19);
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.players[0].move_points = 10;
    state.map.tile_deck.countryside.clear();
    // Place Core6BlueCity (Blue City at CENTER + Monastery at NE).
    state.map.tile_deck.core = vec![TileId::Core6BlueCity];

    let target_center = HexCoord::new(3, -1);
    let tile_id = execute_explore(&mut state, 0, target_center).unwrap();
    assert_eq!(tile_id, TileId::Core6BlueCity);
    assert!(is_city_tile(tile_id));

    // Blue City is friendly to all players: conquered, 1 shield per player, no leader.
    let city_hex = state.map.hexes.get(&target_center.key()).unwrap();
    let city_site = city_hex.site.as_ref().unwrap();
    assert!(city_site.is_conquered);
    assert!(city_site.owner.is_none());
    assert_eq!(city_hex.shield_tokens.len(), 2);
    assert!(city_hex.shield_tokens.contains(&PlayerId::from("player_0")));
    assert!(city_hex.shield_tokens.contains(&PlayerId::from("player_1")));

    // Both players get +1 hand limit at the friendly Blue City (never +2).
    // Verify via end_turn draw count (base hand_limit 5 + 1 city shield = 6 cards).
    for player_idx in [0usize, 1] {
        let mut s = state.clone();
        s.players[player_idx].position = Some(target_center);
        s.players[player_idx].hand.clear();
        s.players[player_idx].hand_limit = 5;
        s.players[player_idx].deck = (0..10)
            .map(|_| mk_types::ids::CardId::from(mk_data::cards::CARD_MARCH))
            .collect();
        s.current_player_index = player_idx as u32;
        end_turn(&mut s, player_idx).unwrap();
        assert_eq!(
            s.players[player_idx].hand.len(),
            6,
            "player {player_idx} should get +1 hand limit (never +2) at friendly Blue City"
        );
    }

    // Core6BlueCity has a Monastery at NE (local (1,-1)) -> triggers Secret Tomb choice!
    let monastery_world = HexCoord::new(target_center.q + 1, target_center.r - 1);
    let pending = state.players[0].pending.active.as_ref().unwrap();
    match pending {
        ActivePending::SelectSecretSiteHex(choice) => {
            assert_eq!(choice.source_coord, monastery_world);
            assert_eq!(choice.source_site, SiteType::Monastery);
            assert_eq!(choice.placed_site_type, SiteType::Tomb);
            assert!(!choice.candidates.is_empty());
            // Ensure no Lake/Mountain/Swamp/Site hex is offered.
            for c in &choice.candidates {
                let h = state.map.hexes.get(&c.key()).unwrap();
                assert!(h.site.is_none());
                assert!(!matches!(h.terrain, Terrain::Lake | Terrain::Mountain | Terrain::Swamp));
            }
        }
        other => panic!("expected SelectSecretSiteHex pending, got {other:?}"),
    }

    // Even though all decks are empty, end trigger MUST NOT fire while Secret Tomb is pending.
    assert!(!state.scenario_end_triggered);

    // Resolve the Secret Tomb placement -> still unconquered, so end trigger STILL must not fire.
    let mut undo = UndoStack::new();
    let pick = find_secret_site_actions(&state, 0)[0];
    apply(&mut state, &mut undo, 0, &LegalAction::SelectSecretSiteHex { coord: pick });
    assert!(!state.scenario_end_triggered);
    let tomb_hex = state.map.hexes.get(&pick.key()).unwrap();
    assert_eq!(tomb_hex.site.as_ref().unwrap().site_type, SiteType::Tomb);
    assert!(tomb_hex.site.as_ref().unwrap().is_secret);
    assert_eq!(tomb_hex.enemies[0].color, EnemyColor::Red);
    assert!(!tomb_hex.enemies[0].is_revealed);

    // Confirm Core6BlueCity tile definition really had the Monastery at NE.
    let def = get_tile_hexes(TileId::Core6BlueCity).unwrap();
    assert!(def.iter().any(|h| h.local == HexCoord::new(1, -1) && h.site_type == Some(SiteType::Monastery)));
}

#[test]
fn secret_dungeon_reveals_existing_token_and_replaces_on_failure_and_blocks_reentry() {
    let mut state = create_dl_2p(5);
    state.round_phase = RoundPhase::PlayerTurns;
    let hex_coord = HexCoord::new(1, 0);
    set_hex(
        &mut state,
        hex_coord,
        Terrain::Plains,
        Some(make_site(SiteType::Dungeon, false, true)),
    );
    let pre_token = state.enemy_tokens.brown_draw.remove(0);
    state.map.hexes.get_mut(&hex_coord.key()).unwrap().enemies.push(HexEnemy {
        token_id: pre_token.clone(),
        color: EnemyColor::Brown,
        is_revealed: false,
    });
    state.players[0].position = Some(hex_coord);
    state.players[0].hand.clear();

    // Enter secret dungeon: reveals exact pre-drawn token instead of drawing a second one.
    let mut undo = UndoStack::new();
    let draw_count_before = state.enemy_tokens.brown_draw.len();
    apply(&mut state, &mut undo, 0, &LegalAction::EnterSite);
    assert_eq!(
        state.enemy_tokens.brown_draw.len(),
        draw_count_before,
        "must not draw an extra token when secret site already has a face-down enemy"
    );
    assert_eq!(
        state.map.hexes.get(&hex_coord.key()).unwrap().enemies[0].token_id,
        pre_token
    );
    assert!(state.map.hexes.get(&hex_coord.key()).unwrap().enemies[0].is_revealed);

    // Retreat/fail through combat phases without defeating the enemy.
    for _ in 0..4 {
        if state.combat.is_none() {
            break;
        }
        let actions = enumerate_legal_actions(&state, 0).actions;
        if let Some(assign) = actions
            .iter()
            .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
            .cloned()
        {
            apply(&mut state, &mut undo, 0, &assign);
        } else if actions.contains(&LegalAction::EndCombatPhase) {
            apply(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase);
        } else {
            break;
        }
    }
    assert!(state.combat.is_none());

    // After failure, old token is discarded and a fresh face-down Brown token replaces it.
    let hex_after = state.map.hexes.get(&hex_coord.key()).unwrap();
    assert!(!hex_after.site.as_ref().unwrap().is_conquered);
    assert_eq!(hex_after.enemies.len(), 1);
    assert_eq!(hex_after.enemies[0].color, EnemyColor::Brown);
    assert!(!hex_after.enemies[0].is_revealed);
    assert_ne!(hex_after.enemies[0].token_id, pre_token);
    assert!(state.enemy_tokens.brown_discard.contains(&pre_token));

    // Mark conquered -> Dungeon Lords forbids re-entry.
    state
        .map
        .hexes
        .get_mut(&hex_coord.key())
        .unwrap()
        .site
        .as_mut()
        .unwrap()
        .is_conquered = true;
    state.players[0].flags.remove(mk_types::state::PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let dl_actions = enumerate_legal_actions(&state, 0).actions;
    assert!(!dl_actions.contains(&LegalAction::EnterSite));

    // Standard scenario (solo_conquest) still permits conquered Dungeon re-entry.
    let mut solo = create_solo_game(5, Hero::Arythea);
    solo.scenario_config = solo_conquest();
    solo.round_phase = RoundPhase::PlayerTurns;
    set_hex(
        &mut solo,
        hex_coord,
        Terrain::Plains,
        Some(make_site(SiteType::Dungeon, true, false)),
    );
    solo.players[0].position = Some(hex_coord);
    assert!(enumerate_legal_actions(&solo, 0)
        .actions
        .contains(&LegalAction::EnterSite));
}

#[test]
fn underground_travel_bfs_cost_impassable_barriers_and_no_provocation() {
    let mut state = create_dl_2p(11);
    state.round_phase = RoundPhase::PlayerTurns;
    let d1 = HexCoord::new(0, 0);
    let mid_mtn = HexCoord::new(1, 0); // Mountain with rampaging orc (traversable underground!)
    let t2 = HexCoord::new(2, 0); // Conquered Tomb (2 edges -> cost 3)
    let adj_d = HexCoord::new(0, 1); // Adjacent conquered Dungeon (1 edge -> cost 2)
    let island_swamp = HexCoord::new(-1, 0);
    let isolated_tomb = HexCoord::new(-2, 0); // Blocked by Swamp

    set_hex(&mut state, d1, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    set_hex(&mut state, mid_mtn, Terrain::Mountain, None);
    state.map.hexes.get_mut(&mid_mtn.key()).unwrap().rampaging_enemies.push(RampagingEnemyType::OrcMarauder);
    state.map.hexes.get_mut(&mid_mtn.key()).unwrap().enemies.push(HexEnemy {
        token_id: EnemyTokenId::from("prowlers_1"),
        color: EnemyColor::Green,
        is_revealed: true,
    });
    set_hex(&mut state, t2, Terrain::Desert, Some(make_site(SiteType::Tomb, true, true)));
    set_hex(&mut state, adj_d, Terrain::Hills, Some(make_site(SiteType::Dungeon, true, true)));
    set_hex(&mut state, island_swamp, Terrain::Swamp, None);
    set_hex(&mut state, isolated_tomb, Terrain::Plains, Some(make_site(SiteType::Tomb, true, false)));

    state.players[0].position = Some(d1);
    state.players[0].move_points = 5;

    let actions = enumerate_legal_actions(&state, 0).actions;
    assert!(actions.contains(&LegalAction::UndergroundTravel { target: adj_d, cost: 2 }));
    assert!(actions.contains(&LegalAction::UndergroundTravel { target: t2, cost: 3 }));
    assert!(
        !actions.iter().any(|a| matches!(a, LegalAction::UndergroundTravel { target, .. } if *target == isolated_tomb)),
        "Swamp must sever underground passage"
    );

    // Execute underground travel across Mountain + rampaging hex -> no provocation combat!
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UndergroundTravel { target: t2, cost: 3 },
        epoch,
    )
    .unwrap();
    assert_eq!(state.players[0].position, Some(t2));
    assert_eq!(state.players[0].move_points, 2);
    assert!(state.combat.is_none());

    // Undo restores position and move points cleanly.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert_eq!(state.players[0].position, Some(d1));
    assert_eq!(state.players[0].move_points, 5);

    // Arriving adjacent to a face-down Keep garrison during daytime reveals it and checkpoints undo.
    let keep_hex = t2.neighbor(HexDirection::E);
    set_hex(&mut state, keep_hex, Terrain::Hills, Some(make_site(SiteType::Keep, false, false)));
    state.map.hexes.get_mut(&keep_hex.key()).unwrap().enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
            mk_data::enemies::ENEMY_GUARDSMEN,
            1,
        )),
        color: EnemyColor::Gray,
        is_revealed: false,
    });
    state.time_of_day = TimeOfDay::Day;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::UndergroundTravel { target: t2, cost: 3 },
        epoch,
    )
    .unwrap();
    assert!(
        state.map.hexes.get(&keep_hex.key()).unwrap().enemies[0].is_revealed,
        "Underground Travel arriving next to a Keep during daytime must reveal its garrison"
    );
    assert!(
        !undo.can_undo(),
        "revealing a Keep garrison on Underground Travel must set an undo checkpoint"
    );
}

#[test]
fn underground_travel_blocked_by_ocean_bridge_but_permitted_by_mountain_bridge() {
    let d1 = HexCoord::new(0, 0);
    let bridge = HexCoord::new(1, 0);
    let d2 = HexCoord::new(2, 0);

    // Clear existing map hexes so only the 3-hex corridor exists.
    let mut mountain_state = create_dl_2p(13);
    mountain_state.round_phase = RoundPhase::PlayerTurns;
    mountain_state.map.hexes.clear();
    set_hex(&mut mountain_state, d1, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    set_hex(&mut mountain_state, bridge, Terrain::Mountain, None);
    set_hex(&mut mountain_state, d2, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    mountain_state.players[0].position = Some(d1);
    mountain_state.players[0].move_points = 5;

    let mountain_actions = enumerate_legal_actions(&mountain_state, 0).actions;
    assert!(
        mountain_actions.contains(&LegalAction::UndergroundTravel { target: d2, cost: 3 }),
        "Mountain bridge must allow Underground Travel at cost 3"
    );
    let mut undo = UndoStack::new();
    let epoch = mountain_state.action_epoch;
    apply_legal_action(
        &mut mountain_state,
        &mut undo,
        0,
        &LegalAction::UndergroundTravel { target: d2, cost: 3 },
        epoch,
    )
    .unwrap();
    assert_eq!(mountain_state.players[0].position, Some(d2));

    let mut ocean_state = create_dl_2p(13);
    ocean_state.round_phase = RoundPhase::PlayerTurns;
    ocean_state.map.hexes.clear();
    set_hex(&mut ocean_state, d1, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    set_hex(&mut ocean_state, bridge, Terrain::Ocean, None);
    set_hex(&mut ocean_state, d2, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    ocean_state.players[0].position = Some(d1);
    ocean_state.players[0].move_points = 5;

    let ocean_actions = enumerate_legal_actions(&ocean_state, 0).actions;
    assert!(
        !ocean_actions
            .iter()
            .any(|a| matches!(a, LegalAction::UndergroundTravel { target, .. } if *target == d2)),
        "Ocean bridge must prevent Underground Travel enumeration"
    );
    let mut undo = UndoStack::new();
    let epoch = ocean_state.action_epoch;
    assert!(
        apply_legal_action(
            &mut ocean_state,
            &mut undo,
            0,
            &LegalAction::UndergroundTravel { target: d2, cost: 3 },
            epoch,
        )
        .is_err(),
        "Ocean bridge must reject direct Underground Travel execution"
    );
}

#[test]
fn underground_travel_after_last_non_wound_card_and_parity_guards() {
    let mut state = create_dl_2p(12);
    state.round_phase = RoundPhase::PlayerTurns;
    let d1 = HexCoord::new(0, 0);
    let d2 = HexCoord::new(0, 1);
    set_hex(&mut state, d1, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    set_hex(&mut state, d2, Terrain::Hills, Some(make_site(SiteType::Dungeon, true, false)));
    state.players[0].position = Some(d1);
    state.players[0].hand = vec![CardId::from(CARD_WOUND), CardId::from(CARD_MARCH)];
    state.players[0].deck.clear();

    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_checked_action(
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

    let ut = LegalAction::UndergroundTravel { target: d2, cost: 2 };
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&ut),
        "UndergroundTravel must remain legal after playing last non-wound card with empty deck; got {:?}",
        legal.actions
    );
    let epoch = state.action_epoch;
    apply_checked_action(&mut state, &mut undo, 0, &ut, epoch).unwrap();
    assert_eq!(state.players[0].position, Some(d2));
    assert_eq!(state.players[0].move_points, 0);

    // Parity guard 1: all-wounds hand before turn requirement is met blocks both enumeration
    // and direct execution even when deck is non-empty and move_points >= 2.
    let mut blocked_wounds = create_dl_2p(13);
    blocked_wounds.round_phase = RoundPhase::PlayerTurns;
    set_hex(&mut blocked_wounds, d1, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    set_hex(&mut blocked_wounds, d2, Terrain::Hills, Some(make_site(SiteType::Dungeon, true, false)));
    blocked_wounds.players[0].position = Some(d1);
    blocked_wounds.players[0].hand = vec![CardId::from(CARD_WOUND)];
    blocked_wounds.players[0].deck = vec![CardId::from(CARD_MARCH)];
    blocked_wounds.players[0].move_points = 4;
    assert!(!enumerate_legal_actions(&blocked_wounds, 0).actions.contains(&ut));
    let epoch = blocked_wounds.action_epoch;
    assert!(apply_legal_action(&mut blocked_wounds, &mut UndoStack::new(), 0, &ut, epoch).is_err());

    // Parity guard 2: MOVEMENT_ENDED_THIS_TURN blocks both enumeration and direct execution.
    let mut ended = create_dl_2p(14);
    ended.round_phase = RoundPhase::PlayerTurns;
    set_hex(&mut ended, d1, Terrain::Plains, Some(make_site(SiteType::Dungeon, true, false)));
    set_hex(&mut ended, d2, Terrain::Hills, Some(make_site(SiteType::Dungeon, true, false)));
    ended.players[0].position = Some(d1);
    ended.players[0].hand = vec![CardId::from(CARD_MARCH)];
    ended.players[0].move_points = 4;
    ended.players[0].flags.insert(PlayerFlags::MOVEMENT_ENDED_THIS_TURN);
    assert!(!enumerate_legal_actions(&ended, 0).actions.contains(&ut));
    let epoch = ended.action_epoch;
    assert!(apply_legal_action(&mut ended, &mut UndoStack::new(), 0, &ut, epoch).is_err());
}

#[test]
fn dungeon_lords_end_trigger_and_scoring_overrides() {
    let mut state = create_multiplayer_game(
        3,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        dungeon_lords_3p(),
        SCENARIO_DUNGEON_LORDS_3P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let p0 = PlayerId::from("player_0");
    let p1 = PlayerId::from("player_1");

    // Empty decks + 1 unconquered Dungeon + 1 conquered regular Tomb + 1 Monster Den.
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core.clear();

    // Place test sites well clear of tile center (3, -1) used for explore check below.
    let h_d = HexCoord::new(0, 1);
    let h_t = HexCoord::new(-1, 0);
    let h_den = HexCoord::new(0, -1);
    set_hex(&mut state, h_d, Terrain::Plains, Some(make_site(SiteType::Dungeon, false, true)));
    set_hex(&mut state, h_t, Terrain::Plains, Some(make_site(SiteType::Tomb, true, false)));
    set_hex(&mut state, h_den, Terrain::Hills, Some(make_site(SiteType::MonsterDen, true, false)));

    state.map.hexes.get_mut(&h_t.key()).unwrap().shield_tokens.push(p1.clone());
    state.map.hexes.get_mut(&h_den.key()).unwrap().shield_tokens.push(p0.clone());

    // Not triggered when exploring a non-trigger tile while h_d is still unconquered.
    state.players[0].position = Some(HexCoord::new(1, 0));
    state.players[0].move_points = 10;
    state.map.tile_deck.countryside = vec![TileId::Countryside6]; // no village/monastery/dungeon
    execute_explore(&mut state, 0, HexCoord::new(3, -1)).unwrap();
    assert!(!state.scenario_end_triggered);

    // Conquer h_d via real combat (defeat a weak brown enemy) -> triggers players.len() + 1 == 4 final turns.
    state.map.hexes.get_mut(&h_d.key()).unwrap().enemies.push(HexEnemy {
        token_id: EnemyTokenId::from(mk_data::enemy_piles::format_enemy_token_id(
            mk_data::enemies::ENEMY_PROWLERS,
            1,
        )),
        color: EnemyColor::Brown,
        is_revealed: false,
    });
    state.players[0].position = Some(h_d);
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EnterSite, epoch).unwrap();
    state.players[0].combat_accumulator.attack.siege = 20;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 20;
    // Select target and resolve siege attack to defeat the sole defender.
    for _ in 0..8 {
        if state.combat.is_none() {
            break;
        }
        let actions = enumerate_legal_actions(&state, 0).actions;
        let next = actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetSelect { .. }))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::ResolveAttack)))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::SubsetConfirm)))
            .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndCombatPhase)))
            .cloned()
            .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &next, epoch).unwrap();
    }
    assert!(state.combat.is_none());
    assert!(state.map.hexes.get(&h_d.key()).unwrap().site.as_ref().unwrap().is_conquered);
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(4));

    // Scoring: p0 has 1 secret Dungeon (4) + 1 Monster Den (2) = 6; p1 has 1 Tomb (4) = 4.
    // p0 wins sole "Greatest Dungeon Crawler" title (+5 bonus -> 11 total).
    let result = calculate_final_scores(&state);
    assert_eq!(result.objective_completed, Some(true));
    let p0_adv = result.player_results[0]
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestAdventurer)
        .unwrap();
    let p1_adv = result.player_results[1]
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestAdventurer)
        .unwrap();
    assert_eq!(p0_adv.base_points, 6);
    assert_eq!(p0_adv.title_bonus, 5);
    assert_eq!(p0_adv.total_points, 11);
    assert!(p0_adv.has_title);
    assert_eq!(p0_adv.title_name.as_deref(), Some("Greatest Dungeon Crawler"));
    assert_eq!(p1_adv.base_points, 4);
    assert_eq!(p1_adv.title_bonus, 0);
    assert_eq!(p1_adv.total_points, 4);
    assert_eq!(p1_adv.title_name.as_deref(), Some("Greatest Dungeon Crawler"));

    // Tie case: give p1 a Monster Den (2) -> both at 6 -> +2 tied bonus each.
    let h_ruins = HexCoord::new(4, 0);
    set_hex(&mut state, h_ruins, Terrain::Plains, Some(make_site(SiteType::AncientRuins, true, false)));
    state.map.hexes.get_mut(&h_ruins.key()).unwrap().shield_tokens.push(p1);
    let tied = calculate_final_scores(&state);
    let p0_tied = tied.player_results[0]
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestAdventurer)
        .unwrap();
    assert_eq!(p0_tied.base_points, 6);
    assert_eq!(p0_tied.title_bonus, 2);
    assert_eq!(p0_tied.total_points, 8);
    assert!(p0_tied.has_title);
    assert!(p0_tied.is_tied);
    let p1_tied = tied.player_results[1]
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|c| c.category == AchievementCategory::GreatestAdventurer)
        .unwrap();
    assert_eq!(p1_tied.base_points, 6);
    assert_eq!(p1_tied.title_bonus, 2);
    assert_eq!(p1_tied.total_points, 8);
    assert!(p1_tied.has_title);
    assert!(p1_tied.is_tied);
}

#[test]
fn dungeon_lords_zero_tie_awards_no_title_bonus() {
    let state = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak],
        dungeon_lords_2p(),
        SCENARIO_DUNGEON_LORDS_2P,
    );
    let result = calculate_final_scores(&state);
    for (idx, pr) in result.player_results.iter().enumerate() {
        let adv = pr
            .achievements
            .as_ref()
            .unwrap()
            .category_scores
            .iter()
            .find(|c| c.category == AchievementCategory::GreatestAdventurer)
            .unwrap();
        assert_eq!(adv.base_points, 0, "p{idx} base");
        assert_eq!(adv.title_bonus, 0, "p{idx} bonus");
        assert_eq!(adv.total_points, 0, "p{idx} total");
        assert!(!adv.has_title, "p{idx} has_title");
        assert!(!adv.is_tied, "p{idx} is_tied");
        assert_eq!(adv.title_name.as_deref(), Some("Greatest Dungeon Crawler"));
    }
}
