use super::*;
use crate::end_turn::count_adjacent_site_hand_bonus;
use crate::faction_scenarios::{tile_zone, TileZone};
use crate::legal_actions::explore::eligible_explore_slots;
use crate::movement::{
    execute_explore_with_params, get_effective_site_type, is_safe_space, rotated_world_coord,
};
use crate::scoring::calculate_final_scores;
use crate::setup::{create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles};
use arrayvec::ArrayVec;
use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::faction_leaders::{get_faction_leader_level_stats, leader_id_for_faction};
use mk_data::scenarios::{
    effective_tactic_removal_mode, life_and_death_competitive_2p, life_and_death_competitive_3p,
    life_and_death_competitive_4p, life_and_death_coop_2p, life_and_death_coop_4p,
    life_and_death_solo, SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
    SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P, SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P,
    SCENARIO_LIFE_AND_DEATH_COOP_2P, SCENARIO_LIFE_AND_DEATH_COOP_4P, SCENARIO_LIFE_AND_DEATH_SOLO,
};
use mk_data::tiles::{get_tile_hexes, is_city_tile};
use mk_types::hex::HexCoord;
use mk_types::scoring::{
    AchievementMode, BaseScoreMode, ScoringModuleType, TITLE_DARK_CRUSADERS_GREATEST_ENEMY,
    TITLE_ELEMENTALIST_GREATEST_ENEMY,
};

fn empty_hex(coord: HexCoord, terrain: Terrain, tile_id: TileId, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id,
        site,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn count_countryside_glades(deck: &[TileId]) -> usize {
    deck.iter()
        .filter(|&&id| {
            get_tile_hexes(id).is_some_and(|hexes| {
                hexes
                    .iter()
                    .any(|h| h.site_type == Some(SiteType::MagicalGlade))
            })
        })
        .count()
}

fn reveal_tile_at(state: &mut GameState, tile_id: TileId, center: HexCoord, rotation: u8) {
    let tile_hexes = get_tile_hexes(tile_id).expect("tile hexes");
    let color = crate::movement::resolve_revealed_city_color(state, tile_id, tile_hexes);
    crate::movement::place_tile_on_map_with_city_color(
        &mut state.map,
        tile_id,
        center,
        tile_hexes,
        rotation,
        color,
    );
    crate::movement::register_revealed_cities_with_color(
        state, center, tile_hexes, rotation, color,
    );
    state.map.tiles.push(TilePlacement {
        tile_id,
        center_coord: center,
        revealed: true,
        rotation,
        revealed_by: Some(state.players[0].id.clone()),
    });
    if let Some(slot) = state.map.tile_slots.get_mut(&center.key()) {
        slot.filled = true;
    }
    crate::movement::draw_enemies_on_tile(
        state,
        tile_id,
        center,
        tile_hexes,
        rotation,
        Some(&state.players[0].id.clone()),
    );
    crate::faction_scenarios::apply_faction_tile_reveal_rules(
        state, tile_id, center, tile_hexes, rotation,
    );
}

#[test]
fn life_and_death_setup_partitions_glades_cities_levels_and_4p_coop_dummy() {
    // 4p competitive: Open4, 11 countryside (5 glades), 3 core + 3 cities (Green, Red + 1), leaders lvl 6.
    let comp4 = create_multiplayer_game(
        11,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        life_and_death_competitive_4p(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P,
    );
    assert_eq!(comp4.scenario_config.map_shape, MapShape::Open4);
    assert_eq!(comp4.map.tile_deck.countryside.len(), 11);
    assert_eq!(count_countryside_glades(&comp4.map.tile_deck.countryside), 5);
    let comp4_cities: Vec<TileId> = comp4
        .map
        .tile_deck
        .core
        .iter()
        .copied()
        .filter(|&t| is_city_tile(t))
        .collect();
    assert_eq!(comp4_cities.len(), 3);
    assert!(comp4_cities.contains(&TileId::Core5GreenCity));
    assert!(comp4_cities.contains(&TileId::Core8RedCity));
    assert_eq!(comp4.faction_leaders[&Faction::Elementalist].initial_level, 6);
    assert_eq!(comp4.faction_leaders[&Faction::DarkCrusaders].initial_level, 6);
    assert!(comp4.dummy_player.is_none());
    assert!(comp4.enemy_tokens.is_faction_sorted());

    // 4p coop: Open5, 5 heroes with Shades of Tezla -> spawns Dummy, VoteOne overridden to None.
    let coop4 = create_multiplayer_game(
        17,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        life_and_death_coop_4p(),
        SCENARIO_LIFE_AND_DEATH_COOP_4P,
    );
    assert_eq!(coop4.scenario_config.map_shape, MapShape::Open5);
    assert_eq!(count_countryside_glades(&coop4.map.tile_deck.countryside), 5);
    assert_eq!(coop4.faction_leaders[&Faction::Elementalist].initial_level, 12);
    assert_eq!(coop4.faction_leaders[&Faction::DarkCrusaders].initial_level, 12);
    assert!(coop4.dummy_player.is_some());
    assert_eq!(
        effective_tactic_removal_mode(4, &coop4.scenario_config),
        TacticRemovalMode::None
    );

    // Solo: Wedge, 6 countryside (3 glades), 2 core + 3 cities, leaders lvl 6, Dummy AfterHumans.
    let solo = create_solo_game_with_scenario(
        23,
        Hero::Arythea,
        life_and_death_solo(),
        SCENARIO_LIFE_AND_DEATH_SOLO,
    );
    assert_eq!(solo.scenario_config.map_shape, MapShape::Wedge);
    assert_eq!(solo.map.tile_deck.countryside.len(), 6);
    assert_eq!(count_countryside_glades(&solo.map.tile_deck.countryside), 3);
    assert_eq!(solo.faction_leaders[&Faction::Elementalist].initial_level, 6);
    assert_eq!(solo.faction_leaders[&Faction::DarkCrusaders].initial_level, 6);
    assert!(solo.dummy_player.is_some());

    // 3p competitive & 3p coop checks.
    let comp3 = create_multiplayer_game(
        29,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        life_and_death_competitive_3p(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P,
    );
    assert_eq!(comp3.scenario_config.map_shape, MapShape::Wedge);
    assert_eq!(comp3.map.tile_deck.countryside.len(), 9);
    assert_eq!(count_countryside_glades(&comp3.map.tile_deck.countryside), 4);
    assert_eq!(comp3.faction_leaders[&Faction::Elementalist].initial_level, 5);
    assert_eq!(comp3.faction_leaders[&Faction::DarkCrusaders].initial_level, 5);

    let coop3 = create_multiplayer_game(
        37,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
        mk_data::scenarios::life_and_death_coop_3p(),
        mk_data::scenarios::SCENARIO_LIFE_AND_DEATH_COOP_3P,
    );
    assert_eq!(coop3.scenario_config.map_shape, MapShape::Open5);
    assert_eq!(coop3.map.tile_deck.countryside.len(), 9);
    assert_eq!(count_countryside_glades(&coop3.map.tile_deck.countryside), 4);
    assert_eq!(coop3.faction_leaders[&Faction::Elementalist].initial_level, 10);
    assert_eq!(coop3.faction_leaders[&Faction::DarkCrusaders].initial_level, 10);
    assert!(coop3.dummy_player.is_some());
}

#[test]
fn tile_zone_classification_matches_wedge_open4_and_open5() {
    let slot = |row: u32, column: i32| TileSlot {
        coord: HexCoord::new(0, 0),
        row,
        column,
        filled: false,
        slot_tier: None,
    };

    assert_eq!(tile_zone(&slot(0, 0), MapShape::Wedge), TileZone::Intermediate);
    assert_eq!(tile_zone(&slot(3, 0), MapShape::Wedge), TileZone::North);
    assert_eq!(tile_zone(&slot(3, 1), MapShape::Wedge), TileZone::Intermediate);
    assert_eq!(tile_zone(&slot(3, 2), MapShape::Wedge), TileZone::Intermediate);
    assert_eq!(tile_zone(&slot(3, 3), MapShape::Wedge), TileZone::South);

    assert_eq!(tile_zone(&slot(2, -1), MapShape::Open4), TileZone::North);
    assert_eq!(tile_zone(&slot(2, 0), MapShape::Open4), TileZone::Intermediate);
    assert_eq!(tile_zone(&slot(2, 1), MapShape::Open4), TileZone::Intermediate);
    assert_eq!(tile_zone(&slot(2, 2), MapShape::Open4), TileZone::South);

    assert_eq!(tile_zone(&slot(2, -2), MapShape::Open5), TileZone::North);
    assert_eq!(tile_zone(&slot(2, -1), MapShape::Open5), TileZone::North);
    assert_eq!(tile_zone(&slot(2, 0), MapShape::Open5), TileZone::Intermediate);
    assert_eq!(tile_zone(&slot(2, 1), MapShape::Open5), TileZone::South);
    assert_eq!(tile_zone(&slot(2, 2), MapShape::Open5), TileZone::South);
}

#[test]
fn life_and_death_zones_strongholds_friendly_city_and_pile_exhaustion() {
    let mut state = create_multiplayer_game(
        31,
        &[Hero::Arythea, Hero::Tovak],
        life_and_death_coop_2p(),
        SCENARIO_LIFE_AND_DEATH_COOP_2P,
    );
    place_initial_tiles(&mut state);

    // Exhaust Dark Crusaders Red & Brown piles completely to verify neutral fallback.
    if let Some(fp) = state.enemy_tokens.faction_piles.get_mut(&Faction::DarkCrusaders) {
        fp.red_draw.clear();
        fp.red_discard.clear();
        fp.brown_draw.clear();
        fp.brown_discard.clear();
    }

    let north_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row >= 2 && tile_zone(s, MapShape::Open5) == TileZone::North)
        .unwrap()
        .coord;
    let south_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row >= 2 && tile_zone(s, MapShape::Open5) == TileZone::South)
        .unwrap()
        .coord;
    let mid_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row >= 2 && tile_zone(s, MapShape::Open5) == TileZone::Intermediate)
        .unwrap()
        .coord;

    // Reveal Red City (Necropolis + Dark Crusader lvl 8, 1G+1B+2R) on North slot with exhausted Red/Brown.
    reveal_tile_at(&mut state, TileId::Core8RedCity, north_slot, 0);
    assert_eq!(get_effective_site_type(&state, north_slot), Some(SiteType::Necropolis));
    assert!(!state.cities.contains_key(&north_slot.key()));
    assert_eq!(
        state.faction_leaders[&Faction::DarkCrusaders].position,
        Some(north_slot)
    );
    let dc_stats = get_faction_leader_level_stats(leader_id_for_faction(Faction::DarkCrusaders), 8)
        .unwrap();
    let expected_dc = (dc_stats.accompanying.green
        + dc_stats.accompanying.brown
        + dc_stats.accompanying.red) as usize;
    assert_eq!(state.map.hexes[&north_slot.key()].enemies.len(), expected_dc);
    for enemy in &state.map.hexes[&north_slot.key()].enemies {
        if matches!(enemy.color, EnemyColor::Red | EnemyColor::Brown) {
            let def = get_enemy(&enemy_id_from_token(&enemy.token_id)).unwrap();
            assert!(def.faction.is_none(), "exhausted faction pile must fall back to neutral token");
        }
    }
    assert!(crate::liberation::is_location_unliberated(&state, north_slot));

    // Reveal a Northern glade tile (Countryside1) and confirm Graveyard overlay conversion.
    let north_glade_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| {
            !s.filled
                && s.row >= 2
                && s.coord != north_slot
                && tile_zone(s, MapShape::Open5) == TileZone::North
        })
        .unwrap()
        .coord;
    reveal_tile_at(&mut state, TileId::Countryside1, north_glade_slot, 0);
    let glade_hex = get_tile_hexes(TileId::Countryside1)
        .unwrap()
        .iter()
        .find(|h| h.site_type == Some(SiteType::MagicalGlade))
        .unwrap();
    let north_glade_coord = rotated_world_coord(north_glade_slot, glade_hex.local, 0);
    assert_eq!(
        get_effective_site_type(&state, north_glade_coord),
        Some(SiteType::Graveyard)
    );
    assert!(crate::liberation::is_location_unliberated(&state, north_glade_coord));

    // random_cities must be ignored on Green/Red stronghold tiles.
    state.scenario_config.random_cities = true;
    // Reveal Green City (HiddenValley + Elementalist lvl 8 + NW Magical Glade) on South slot.
    reveal_tile_at(&mut state, TileId::Core5GreenCity, south_slot, 0);
    assert_eq!(get_effective_site_type(&state, south_slot), Some(SiteType::HiddenValley));
    assert!(!state.cities.contains_key(&south_slot.key()));
    assert_eq!(
        state.faction_leaders[&Faction::Elementalist].position,
        Some(south_slot)
    );
    let nw_glade = get_tile_hexes(TileId::Core5GreenCity)
        .unwrap()
        .iter()
        .find(|h| h.site_type == Some(SiteType::MagicalGlade))
        .unwrap();
    let nw_coord = rotated_world_coord(south_slot, nw_glade.local, 0);
    assert_eq!(
        get_effective_site_type(&state, nw_coord),
        Some(SiteType::MagicalGlade)
    );
    assert!(crate::liberation::is_location_unliberated(&state, nw_coord));
    for enemy in &state.map.hexes[&nw_coord.key()].enemies {
        let def = get_enemy(&enemy_id_from_token(&enemy.token_id)).unwrap();
        assert_eq!(def.faction, Some(Faction::Elementalist));
    }

    // Reveal Friendly Blue City on Intermediate slot: conquered, ownerless, human shields only, +1 hand limit.
    reveal_tile_at(&mut state, TileId::Core6BlueCity, mid_slot, 0);
    let blue_hex = &state.map.hexes[&mid_slot.key()];
    let blue_site = blue_hex.site.as_ref().unwrap();
    assert!(blue_site.is_conquered);
    assert_eq!(blue_site.owner, None);
    assert_eq!(blue_hex.shield_tokens.len(), state.players.len());
    assert!(blue_hex.enemies.is_empty());
    // Player 0 is first shield holder, yet Friendly City grants +1 (never +2).
    state.players[0].position = Some(mid_slot);
    assert_eq!(count_adjacent_site_hand_bonus(&state, 0), 1);

    let dummy_id = PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID);
    assert!(!blue_hex.shield_tokens.contains(&dummy_id));
}

#[test]
fn open4_southern_city_restriction_filters_slots_and_skips_city_on_execute() {
    let mut state = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        life_and_death_competitive_4p(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    place_initial_tiles(&mut state);
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = vec![TileId::Core6BlueCity, TileId::Core2];

    let south_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row == 2 && s.column == 2)
        .unwrap()
        .coord;
    let mid_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row == 3 && s.column == 1)
        .unwrap()
        .coord;
    // Place an adjacent Intermediate tile so south_slot (row=2, col=2) borders 2+ filled tiles.
    let support_slot = state
        .map
        .tile_slots
        .values()
        .find(|s| {
            !s.filled
                && s.coord != south_slot
                && s.coord != mid_slot
                && s.coord.distance(south_slot) == 3
        })
        .unwrap()
        .coord;
    reveal_tile_at(&mut state, TileId::Countryside2, support_slot, 0);

    // Place player on a revealed hex within distance 3 of both slots.
    let start_pos = state
        .map
        .hexes
        .keys()
        .filter_map(|k| state.map.hexes.get(k).map(|h| h.coord))
        .find(|&c| {
            mk_types::hex::TILE_HEX_OFFSETS
                .iter()
                .any(|o| c.distance(HexCoord::new(south_slot.q + o.q, south_slot.r + o.r)) <= 3)
                && mk_types::hex::TILE_HEX_OFFSETS
                    .iter()
                    .any(|o| c.distance(HexCoord::new(mid_slot.q + o.q, mid_slot.r + o.r)) <= 3)
        })
        .unwrap();
    state.players[0].position = Some(start_pos);
    state.players[0].move_points = 10;

    let eligible_with_non_city = eligible_explore_slots(&state, start_pos, true, 3);
    assert!(
        eligible_with_non_city.contains(&south_slot),
        "Southern slot stays eligible when a non-city core tile exists behind the top city tile"
    );
    assert!(eligible_with_non_city.contains(&mid_slot));

    // With only city tiles remaining, Southern slots are filtered out while mid_slot stays eligible.
    state.map.tile_deck.core = vec![TileId::Core6BlueCity];
    let eligible_city_only = eligible_explore_slots(&state, start_pos, true, 3);
    assert!(
        !eligible_city_only.contains(&south_slot),
        "Southern slot must be filtered when only city tiles remain"
    );
    assert!(eligible_city_only.contains(&mid_slot));

    // Executing directly onto the Southern slot with [City, NonCity] pulls Core2 instead of Core6BlueCity.
    state.map.tile_deck.core = vec![TileId::Core6BlueCity, TileId::Core2];
    let revealed = execute_explore_with_params(&mut state, 0, south_slot, Some(0), 3, 2).unwrap();
    assert_eq!(revealed, TileId::Core2);
    assert!(state.map.tile_deck.core.contains(&TileId::Core6BlueCity));
}

#[test]
fn move_assault_onto_faction_leader_is_unfortified_withdraws_and_triggers_end() {
    let mut state = create_multiplayer_game(
        41,
        &[Hero::Arythea, Hero::Tovak],
        life_and_death_competitive_2p(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    place_initial_tiles(&mut state);

    let center = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row >= 1)
        .unwrap()
        .coord;
    reveal_tile_at(&mut state, TileId::Core8RedCity, center, 0);
    state.map.hexes.get_mut(&center.key()).unwrap().enemies.clear();
    for neighbor in center.neighbors() {
        if let Some(hex) = state.map.hexes.get_mut(&neighbor.key()) {
            hex.rampaging_enemies.clear();
            hex.enemies.clear();
        }
    }

    let origin = center.neighbors()[0];
    state
        .map
        .hexes
        .entry(origin.key())
        .or_insert_with(|| empty_hex(origin, Terrain::Plains, TileId::StartingA, None));
    assert!(!is_safe_space(&state, 0, center));

    state
        .faction_leaders
        .get_mut(&Faction::Elementalist)
        .unwrap()
        .defeated = true;

    let mut undo = UndoStack::new();
    state.players[0].position = Some(origin);
    state.players[0].move_points = 5;
    state.players[0].reputation = 0;

    // 1. Move in with no attack -> leader survives -> 0 rep penalty, Night mana rules, withdraw to origin.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == center)
    });
    assert_eq!(state.players[0].reputation, 0, "Necropolis leader assault must be unfortified");
    assert!(state.combat.as_ref().unwrap().night_mana_rules);
    assert!(!state.combat.as_ref().unwrap().is_at_fortified_site);

    for _ in 0..4 {
        if state.combat.is_some() {
            apply_enumerated(&mut state, &mut undo, |a| {
                matches!(a, LegalAction::EndCombatPhase)
            });
        }
    }
    assert!(state.combat.is_none());
    assert_eq!(state.players[0].position, Some(origin), "must withdraw when leader survives");
    assert!(!state.scenario_end_triggered);

    // 2. Move in again and defeat the Dark Crusader completely -> liberates Necropolis and triggers final turns.
    // Unblocked Level 4 summons (including chained SummonGreen) can knock out the hero in Part 1,
    // clearing non-wound cards from hand, so reset knockout/hand alongside the turn action flags.
    state.players[0].flags.remove(
        PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN
            | PlayerFlags::HAS_COMBATTED_THIS_TURN
            | PlayerFlags::KNOCKED_OUT,
    );
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].move_points = 5;
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == center)
    });
    state.players[0].combat_accumulator.attack.siege = 100;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 100;
    execute_attack(&mut state, &mut undo, CombatType::Siege, 1);
    if state.combat.is_some() {
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
    }
    assert!(state.faction_leaders[&Faction::DarkCrusaders].defeated);
    assert!(crate::liberation::is_location_liberated(&state, center));
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(3)); // 2 players + 1
}

#[test]
fn greatest_enemy_scoring_excludes_friendly_city_and_breaks_ties_by_highest_level() {
    let mut state = create_multiplayer_game(
        53,
        &[Hero::Arythea, Hero::Tovak],
        life_and_death_competitive_2p(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
    );
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();

    let city_coord = HexCoord::new(50, 50);
    let mut city_hex = empty_hex(
        city_coord,
        Terrain::Plains,
        TileId::Core6BlueCity,
        Some(Site {
            site_type: SiteType::City,
            is_conquered: true,
            owner: None,
            is_burned: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
            is_secret: false,
        }),
    );
    city_hex.shield_tokens = vec![p0.clone(), p1.clone()];
    state.map.hexes.insert(city_coord.key(), city_hex);

    // P0: 2 glade shields + lvl 1 Elementalist mark (3 total, max lvl 1).
    // P1: 1 glade shield + lvl 5 & lvl 2 Elementalist marks (3 total, max lvl 5) -> wins +5!
    for (q, owner) in [(51, &p0), (52, &p0), (53, &p1)] {
        let c = HexCoord::new(q, 50);
        let mut hex = empty_hex(
            c,
            Terrain::Forest,
            TileId::Countryside1,
            Some(Site {
                site_type: SiteType::MagicalGlade,
                is_conquered: true,
                owner: Some(owner.clone()),
                is_burned: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
                is_secret: false,
            }),
        );
        hex.shield_tokens = vec![owner.clone()];
        state.map.hexes.insert(c.key(), hex);
    }
    let elem = state.faction_leaders.get_mut(&Faction::Elementalist).unwrap();
    elem.marked_levels.insert(1, p0.clone());
    elem.marked_levels.insert(5, p1.clone());
    elem.marked_levels.insert(2, p1.clone());

    // Dark Crusaders true tie: 1 graveyard shield each, no leader marks -> +2 each!
    for (q, owner) in [(54, &p0), (55, &p1)] {
        let c = HexCoord::new(q, 50);
        let mut hex = empty_hex(
            c,
            Terrain::Swamp,
            TileId::Countryside2,
            Some(Site {
                site_type: SiteType::Graveyard,
                is_conquered: true,
                owner: Some(owner.clone()),
                is_burned: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
                is_secret: false,
            }),
        );
        hex.shield_tokens = vec![owner.clone()];
        state.map.hexes.insert(c.key(), hex);
    }

    let result = calculate_final_scores(&state);
    assert_eq!(result.player_results[0].module_results[0].points, 0);
    assert_eq!(result.player_results[1].module_results[0].points, 5);
    assert_eq!(
        result.player_results[1].module_results[0]
            .title
            .as_ref()
            .unwrap()
            .name,
        TITLE_ELEMENTALIST_GREATEST_ENEMY
    );
    assert_eq!(result.player_results[0].module_results[1].points, 2);
    assert_eq!(result.player_results[1].module_results[1].points, 2);
    assert!(result.player_results[0].module_results[1].title.as_ref().unwrap().is_tied);
    assert!(result.player_results[1].module_results[1].title.as_ref().unwrap().is_tied);
    assert_eq!(
        result.player_results[0].module_results[0].module_type,
        ScoringModuleType::Faction
    );
    assert_eq!(
        result.player_results[0].module_results[1].title.as_ref().unwrap().name,
        TITLE_DARK_CRUSADERS_GREATEST_ENEMY
    );
}

#[test]
fn coop_and_solo_life_and_death_scoring_and_end_turn_game_end() {
    // Cooperative partial failure via real end_turn on final round.
    let mut coop = create_multiplayer_game(
        61,
        &[Hero::Arythea, Hero::Tovak],
        life_and_death_coop_2p(),
        SCENARIO_LIFE_AND_DEATH_COOP_2P,
    );
    coop.round_phase = RoundPhase::PlayerTurns;
    let p0 = coop.players[0].id.clone();
    let p1 = coop.players[1].id.clone();
    coop.players[0].fame = 10;
    coop.players[0].level = 3;
    coop.players[1].fame = 4;
    coop.players[1].level = 2;
    coop.faction_leaders.get_mut(&Faction::Elementalist).unwrap().defeated = true;
    coop.faction_leaders
        .get_mut(&Faction::Elementalist)
        .unwrap()
        .marked_levels
        .insert(8, p0.clone());
    coop.faction_leaders
        .get_mut(&Faction::Elementalist)
        .unwrap()
        .marked_levels
        .insert(7, p1.clone());
    coop.faction_leaders
        .get_mut(&Faction::DarkCrusaders)
        .unwrap()
        .marked_levels
        .insert(8, p1.clone());
    coop.round = 6;
    coop.scenario_end_triggered = true;
    coop.final_turns_remaining = Some(1);
    coop.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let coop_end = crate::end_turn::end_turn(&mut coop, 0).unwrap();
    assert!(matches!(coop_end, crate::end_turn::EndTurnResult::GameEnded));

    assert!(coop.game_ended);
    let coop_res = coop.final_score_result.as_ref().unwrap();
    assert_eq!(coop_res.objective_completed, Some(false));
    assert_eq!(coop.winning_player_id, None);
    assert_eq!(coop_res.config.base_score_mode, BaseScoreMode::LowestFame);
    assert_eq!(coop_res.config.achievements.mode, AchievementMode::CoopBestOnly);
    let obj = coop_res.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert_eq!(obj.points, 20); // +10 defeated + +10 every player participated
    assert!(obj.breakdown.iter().any(|b| b.description.contains("Faction Leader")));
    assert!(!obj.breakdown.iter().any(|b| b.description.contains("leads a city")));
    let time = coop_res.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    assert_eq!(time.points, 0);

    // Solo victory on round 5 via real end_turn with 2 dummy cards left and no EoR announced.
    let mut solo = create_solo_game_with_scenario(
        67,
        Hero::Arythea,
        life_and_death_solo(),
        SCENARIO_LIFE_AND_DEATH_SOLO,
    );
    solo.round_phase = RoundPhase::PlayerTurns;
    solo.faction_leaders.get_mut(&Faction::Elementalist).unwrap().defeated = true;
    solo.faction_leaders.get_mut(&Faction::DarkCrusaders).unwrap().defeated = true;
    solo.round = 5; // 1 early round -> +30
    solo.end_of_round_announced_by = None; // +5
    solo.dummy_player.as_mut().unwrap().deck.truncate(2); // +2
    solo.scenario_end_triggered = true;
    solo.final_turns_remaining = Some(1);
    solo.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let solo_end = crate::end_turn::end_turn(&mut solo, 0).unwrap();
    assert!(matches!(solo_end, crate::end_turn::EndTurnResult::GameEnded));

    assert!(solo.game_ended);
    let solo_res = solo.final_score_result.as_ref().unwrap();
    assert_eq!(solo_res.objective_completed, Some(true));
    assert_eq!(solo.winning_player_id, Some(solo.players[0].id.clone()));
    assert_eq!(
        solo_res.player_results[0]
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
            .unwrap()
            .points,
        35 // 2*10 + 15
    );
    assert_eq!(
        solo_res.player_results[0]
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
            .unwrap()
            .points,
        37 // 30 + 2 + 5
    );

    // Coop full victory with every player marking BOTH leaders -> +20 +15 +10 +10 = 55.
    let mut coop_win = create_multiplayer_game(
        71,
        &[Hero::Arythea, Hero::Tovak],
        life_and_death_coop_2p(),
        SCENARIO_LIFE_AND_DEATH_COOP_2P,
    );
    let wp0 = coop_win.players[0].id.clone();
    let wp1 = coop_win.players[1].id.clone();
    for faction in [Faction::Elementalist, Faction::DarkCrusaders] {
        let leader = coop_win.faction_leaders.get_mut(&faction).unwrap();
        leader.defeated = true;
        leader.marked_levels.insert(8, wp0.clone());
        leader.marked_levels.insert(7, wp1.clone());
    }
    let win_res = calculate_final_scores(&coop_win);
    assert_eq!(win_res.objective_completed, Some(true));
    let win_obj = win_res.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert_eq!(win_obj.points, 55);
}

#[test]
fn coop_assault_on_faction_leader_city_triggers_end_and_balanced_dev_scoring() {
    let mut cfg = life_and_death_coop_2p();
    cfg.scoring_config.as_mut().unwrap().achievements.mode = AchievementMode::CoopLowestOnly;
    let mut state = create_multiplayer_game(
        73,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_LIFE_AND_DEATH_COOP_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    place_initial_tiles(&mut state);

    let center = state
        .map
        .tile_slots
        .values()
        .find(|s| !s.filled && s.row >= 2)
        .unwrap()
        .coord;
    reveal_tile_at(&mut state, TileId::Core8RedCity, center, 0);
    state.map.hexes.get_mut(&center.key()).unwrap().enemies.clear();
    for neighbor in center.neighbors() {
        if let Some(hex) = state.map.hexes.get_mut(&neighbor.key()) {
            hex.rampaging_enemies.clear();
            hex.enemies.clear();
        }
    }
    let neighbors = center.neighbors();
    let origin0 = neighbors[0];
    let origin1 = neighbors[1];
    for origin in [origin0, origin1] {
        state
            .map
            .hexes
            .entry(origin.key())
            .or_insert_with(|| empty_hex(origin, Terrain::Plains, TileId::StartingB, None));
    }

    // Reduce to level 1 Dark Crusaders with Elementalist already defeated.
    state
        .faction_leaders
        .get_mut(&Faction::Elementalist)
        .unwrap()
        .defeated = true;
    {
        let dc = state.faction_leaders.get_mut(&Faction::DarkCrusaders).unwrap();
        dc.current_level = 1;
        dc.initial_level = 1;
    }

    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    state.turn_order = vec![
        PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID),
        p0_id,
        p1_id,
    ];
    state.current_player_index = 1;
    state.players[0].position = Some(origin0);
    state.players[1].position = Some(origin1);
    state.players[0].move_points = 10;
    state.players[1].move_points = 10;

    let mut undo = UndoStack::new();
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::ProposeCooperativeAssault { hex_coord, .. } if *hex_coord == center)
    });
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::RespondToCooperativeProposal { accept: true })
    });
    apply_enumerated_for(&mut state, &mut undo, 0, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == center)
    });
    state.players[0].combat_accumulator.attack.siege = 100;
    state.players[0].combat_accumulator.attack.siege_elements.physical = 100;
    execute_attack(&mut state, &mut undo, CombatType::Siege, 1);
    for _ in 0..8 {
        if state.combat.is_none() {
            break;
        }
        apply_enumerated_for(&mut state, &mut undo, 0, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
    }
    // Second participant enters and finishes combat against the defeated leader space.
    assert!(state.cooperative_assault.is_some());
    apply_enumerated_for(&mut state, &mut undo, 1, |a| {
        matches!(a, LegalAction::Move { target, .. } if *target == center)
    });
    for _ in 0..8 {
        if state.combat.is_none() {
            break;
        }
        apply_enumerated_for(&mut state, &mut undo, 1, |a| {
            matches!(a, LegalAction::EndCombatPhase)
        });
    }

    assert!(state.faction_leaders[&Faction::DarkCrusaders].defeated);
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(3)); // 2 humans + 1

    // Verify CoopLowestOnly uses the LOWER GreatestLoot score (0), while CoopBestOnly uses 1.
    state.players[0].crystals.red = 2;
    state.players[1].crystals.red = 0;
    let lowest_scores = calculate_final_scores(&state);
    assert_eq!(
        lowest_scores.config.achievements.mode,
        AchievementMode::CoopLowestOnly
    );
    for pr in &lowest_scores.player_results {
        let loot = pr
            .achievements
            .as_ref()
            .unwrap()
            .category_scores
            .iter()
            .find(|c| c.category == mk_types::scoring::AchievementCategory::GreatestLoot)
            .unwrap();
        assert_eq!(loot.total_points, 0);
    }
    state
        .scenario_config
        .scoring_config
        .as_mut()
        .unwrap()
        .achievements
        .mode = AchievementMode::CoopBestOnly;
    let best_scores = calculate_final_scores(&state);
    for pr in &best_scores.player_results {
        let loot = pr
            .achievements
            .as_ref()
            .unwrap()
            .category_scores
            .iter()
            .find(|c| c.category == mk_types::scoring::AchievementCategory::GreatestLoot)
            .unwrap();
        assert_eq!(loot.total_points, 1);
    }
}
