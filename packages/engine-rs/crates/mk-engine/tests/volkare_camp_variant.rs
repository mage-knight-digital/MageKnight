//! Integration tests for Lost Legion variant: Volkare's Camp in Place of a City (#499).

use std::collections::BTreeMap;

use mk_data::{
    cards::{CARD_MARCH, CARD_RAGE, CARD_WOUND},
    enemies::{
        ENEMY_DIGGERS, ENEMY_FIRE_DRAGON, ENEMY_GUARDSMEN, ENEMY_ORC_TRACKER, ENEMY_PROWLERS,
    },
    enemy_piles::format_enemy_token_id,
    scenarios::{
        blitz_conquest_2p, full_conquest_2p, solo_conquest, SCENARIO_BLITZ_CONQUEST_2P,
        SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST,
    },
    units::{
        UNIT_ALTEM_MAGES, UNIT_HEROES, UNIT_PEASANTS, UNIT_RED_CAPE_MONKS, UNIT_UTEM_SWORDSMEN,
    },
};
use mk_engine::{
    action_pipeline::apply_legal_action,
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions,
    movement::{evaluate_move_step, execute_explore, execute_move},
    scoring::calculate_final_scores,
    setup::{create_multiplayer_game, create_solo_game_with_scenario},
    undo::UndoStack,
    volkare::spawn_volkare,
    volkare_army::create_volkare_army,
    volkare_coop::apply_propose_volkare_coop,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatContext, CombatPhase, EnemyColor, Hero, PursuitTarget, RoundPhase,
        SidewaysAs, SiteType, Terrain, TileId, TimeOfDay, VolkareCampTileMode,
    },
    hex::{HexCoord, HexEdge},
    ids::{CardId, EnemyTokenId, PlayerId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    scoring::{AchievementCategory, ScoringModuleType},
    state::{
        GameState, HexEnemy, HexState, PlayerFlags, PlayerUnit, Site, VolkareArmyState,
        VolkareCampState, VolkareCoopDistributionEntry, VolkareMovementMode,
    },
};

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>, tile_id: TileId) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id,
        site,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn make_site(site_type: SiteType, is_conquered: bool, owner: Option<PlayerId>) -> Site {
    Site {
        site_type,
        owner,
        is_conquered,
        is_burned: false,
        is_secret: false,
        city_color: (site_type == SiteType::City).then_some(BasicManaColor::Blue),
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn hex_enemy(enemy_id: &str, copy: u32, color: EnemyColor, is_revealed: bool) -> HexEnemy {
    HexEnemy {
        token_id: EnemyTokenId::from(format_enemy_token_id(enemy_id, copy)),
        color,
        is_revealed,
    }
}

fn make_army(tokens: Vec<HexEnemy>) -> VolkareArmyState {
    VolkareArmyState { level: 4, tokens }
}

fn make_unit(inst_id: &str, unit_id: &str) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(inst_id),
        unit_id: UnitId::from(unit_id),
        level: mk_data::units::get_unit(unit_id).unwrap().level,
        state: mk_types::enums::UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn setup_solo_conquest_with_camp(mode: VolkareCampTileMode) -> (GameState, UndoStack) {
    let mut config = solo_conquest();
    config.volkare_camp_tile = mode;
    let mut state = create_solo_game_with_scenario(42, Hero::Arythea, config, SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    state.dummy_player = None;
    (state, UndoStack::new())
}

fn setup_full_conquest_2p_with_camp(camp_coord: HexCoord) -> (GameState, UndoStack) {
    let mut config = full_conquest_2p();
    config.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
    let mut state = create_multiplayer_game(
        77,
        &[Hero::Arythea, Hero::Tovak],
        config,
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.dummy_player = None;
    state.map.hexes.clear();
    state.map.walls.clear();
    state.cities.clear();
    state.players[0].hand.clear();
    state.players[1].hand.clear();
    state.players[0].reputation = 0;
    state.players[1].reputation = 0;

    // Place CoreVolkare-like cluster centered on camp_coord:
    // center = camp, SE = Village, SW = Hills (site: None), W = Plains, E = Plains.
    state.map.hexes.insert(
        camp_coord.key(),
        make_hex(
            camp_coord,
            Terrain::Plains,
            Some(make_site(SiteType::VolkaresCamp, false, None)),
            TileId::CoreVolkare,
        ),
    );
    let se = HexCoord::new(camp_coord.q, camp_coord.r + 1);
    state.map.hexes.insert(
        se.key(),
        make_hex(
            se,
            Terrain::Desert,
            Some(make_site(SiteType::Village, false, None)),
            TileId::CoreVolkare,
        ),
    );
    let sw = HexCoord::new(camp_coord.q - 1, camp_coord.r + 1);
    state.map.hexes.insert(
        sw.key(),
        make_hex(sw, Terrain::Hills, None, TileId::CoreVolkare),
    );
    let w = HexCoord::new(camp_coord.q - 1, camp_coord.r);
    state.map.hexes.insert(
        w.key(),
        make_hex(w, Terrain::Plains, None, TileId::CoreVolkare),
    );
    let e = HexCoord::new(camp_coord.q + 1, camp_coord.r);
    state.map.hexes.insert(
        e.key(),
        make_hex(e, Terrain::Plains, None, TileId::CoreVolkare),
    );
    let ne = HexCoord::new(camp_coord.q + 1, camp_coord.r - 1);
    state.map.hexes.insert(
        ne.key(),
        make_hex(ne, Terrain::Plains, None, TileId::CoreVolkare),
    );
    let nw = HexCoord::new(camp_coord.q, camp_coord.r - 1);
    state.map.hexes.insert(
        nw.key(),
        make_hex(nw, Terrain::Forest, None, TileId::CoreVolkare),
    );

    state.volkare_camp = Some(VolkareCampState {
        coord: camp_coord,
        level: 5,
        is_conquered: false,
        pursued_hexes: BTreeMap::new(),
    });
    state.players[0].position = Some(w);
    state.players[1].position = Some(e);

    (state, UndoStack::new())
}

fn defeat_all_enemies_and_end_combat(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    if let Some(combat) = state.combat.as_mut() {
        for enemy in &mut combat.enemies {
            if !enemy.is_volkare() {
                enemy.is_defeated = true;
            }
        }
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(state, undo, player_idx, &LegalAction::EndCombatPhase, epoch)
        .expect("end combat phase should succeed");
}

#[test]
fn camp_reveal_sets_city_level_clamps_blitz_and_reveals_day_and_night() {
    // Order 1: Camp revealed first, then City -> Solo Conquest [5, 8] gives Camp=5, City=8.
    let (mut state1, _) = setup_solo_conquest_with_camp(VolkareCampTileMode::CityReplacementGuaranteed);
    state1.map.hexes.clear();
    state1.cities.clear();
    state1.volkare_camp = None;
    state1.volkare = None;
    state1.map.tile_slots.clear();
    state1.players[0].position = Some(HexCoord::new(0, 0));
    state1.map.hexes.insert(
        HexCoord::new(0, 0).key(),
        make_hex(HexCoord::new(0, 0), Terrain::Plains, None, TileId::StartingA),
    );
    state1.players[0].move_points = 10;
    state1.map.tile_deck.countryside.clear();
    state1.map.tile_deck.core = vec![TileId::CoreVolkare, TileId::Core6BlueCity];

    let camp_center = HexCoord::new(2, -1);
    let explored_first = execute_explore(&mut state1, 0, camp_center)
        .expect("explore CoreVolkare");
    assert_eq!(explored_first, TileId::CoreVolkare);
    let camp = state1.volkare_camp.as_ref().expect("camp state initialized");
    assert_eq!(camp.coord, camp_center);
    assert_eq!(camp.level, 5);
    let volkare = state1.volkare.as_ref().expect("volkare spawned");
    assert_eq!(volkare.movement_mode, VolkareMovementMode::Static);
    assert_eq!(volkare.position, Some(camp_center));
    let army = volkare.army.as_ref().expect("volkare army attached");
    assert!(army.unrevealed_count() > 0, "army starts face-down");

    let city_center = HexCoord::new(-2, 1);
    let explored_second = execute_explore(&mut state1, 0, city_center)
        .expect("explore Core6BlueCity");
    assert_eq!(explored_second, TileId::Core6BlueCity);
    let city = state1.cities.get(&city_center.key()).expect("city registered");
    assert_eq!(city.level, 8, "Camp-first must advance city reveal index to level 8");

    // Night reveal & entry cost 2 (+1 wall surcharge across CoreVolkare wall).
    state1.time_of_day = TimeOfDay::Night;
    let start_far = HexCoord::new(0, -1);
    state1.map.hexes.insert(
        start_far.key(),
        make_hex(start_far, Terrain::Plains, None, TileId::StartingA),
    );
    let adj = HexCoord::new(1, -1);
    state1.map.hexes.insert(
        adj.key(),
        make_hex(adj, Terrain::Plains, None, TileId::StartingA),
    );
    state1.players[0].position = Some(start_far);
    state1.players[0].move_points = 10;
    let move_res = execute_move(&mut state1, 0, adj).expect("move adjacent at night");
    assert!(move_res.revealed_information, "moving adjacent to Camp at Night must reveal army");
    assert_eq!(
        state1.volkare.as_ref().unwrap().army.as_ref().unwrap().unrevealed_count(),
        0
    );

    let step_no_wall = evaluate_move_step(&state1, 0, adj, camp_center);
    assert_eq!(step_no_wall.cost, Some(2), "VolkaresCamp costs 2 Move at Night");
    state1.map.walls.insert(HexEdge::new(adj, camp_center));
    let step_wall = evaluate_move_step(&state1, 0, adj, camp_center);
    assert_eq!(step_wall.cost, Some(3), "VolkaresCamp across wall costs 2 + 1 at Night");

    // Order 2: City revealed first, then Camp -> City=5, Camp=8.
    let (mut state2, _) = setup_solo_conquest_with_camp(VolkareCampTileMode::CityReplacementGuaranteed);
    state2.map.hexes.clear();
    state2.cities.clear();
    state2.volkare_camp = None;
    state2.volkare = None;
    state2.map.tile_slots.clear();
    state2.players[0].position = Some(HexCoord::new(0, 0));
    state2.map.hexes.insert(
        HexCoord::new(0, 0).key(),
        make_hex(HexCoord::new(0, 0), Terrain::Plains, None, TileId::StartingA),
    );
    state2.players[0].move_points = 10;
    state2.map.tile_deck.countryside.clear();
    state2.map.tile_deck.core = vec![TileId::Core6BlueCity, TileId::CoreVolkare];
    execute_explore(&mut state2, 0, city_center).expect("explore city first");
    execute_explore(&mut state2, 0, camp_center).expect("explore camp second");
    assert_eq!(state2.cities.get(&city_center.key()).unwrap().level, 5);
    assert_eq!(state2.volkare_camp.as_ref().unwrap().level, 8);

    // Blitz Conquest (default_city_level = 3) clamps Camp Clix level to VOLKARE_MIN_LEVEL (4).
    let mut blitz = blitz_conquest_2p();
    blitz.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
    let mut blitz_state = create_multiplayer_game(
        9,
        &[Hero::Tovak, Hero::Arythea],
        blitz,
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    blitz_state.map.hexes.clear();
    blitz_state.cities.clear();
    blitz_state.volkare_camp = None;
    blitz_state.volkare = None;
    blitz_state.map.tile_slots.clear();
    blitz_state.players[0].position = Some(HexCoord::new(0, 0));
    blitz_state.map.hexes.insert(
        HexCoord::new(0, 0).key(),
        make_hex(HexCoord::new(0, 0), Terrain::Plains, None, TileId::StartingA),
    );
    blitz_state.players[0].move_points = 10;
    blitz_state.map.tile_deck.countryside.clear();
    blitz_state.map.tile_deck.core = vec![TileId::CoreVolkare];
    execute_explore(&mut blitz_state, 0, camp_center).expect("explore camp in blitz");
    assert_eq!(blitz_state.volkare_camp.as_ref().unwrap().level, 4);
}

#[test]
fn camp_shield_calculation_and_partial_then_full_conquest() {
    let camp_coord = HexCoord::new(3, 0);
    let (mut state, mut undo) = setup_full_conquest_2p_with_camp(camp_coord);
    // City already conquered so conquering Camp triggers CityConquered end trigger.
    let city_coord = HexCoord::new(10, 0);
    state.map.hexes.insert(
        city_coord.key(),
        make_hex(
            city_coord,
            Terrain::Plains,
            Some(make_site(SiteType::City, true, Some(state.players[0].id.clone()))),
            TileId::Core6BlueCity,
        ),
    );
    state
        .map
        .hexes
        .get_mut(&city_coord.key())
        .unwrap()
        .shield_tokens
        .push(state.players[0].id.clone());

    // Army: 1 Red + 3 Green + 1 Gray -> defeating 3 Green + 1 Gray = 4 common -> 2 shields.
    // Leaving 1 Red alive means partial assault withdraws to origin with is_conquered=false.
    spawn_volkare(&mut state, Some(camp_coord), VolkareMovementMode::Static);
    let p_id_0 = state.players[0].id.clone();
    let p_id_1 = state.players[1].id.clone();
    let army = make_army(vec![
        hex_enemy(ENEMY_FIRE_DRAGON, 0, EnemyColor::Red, true),
        hex_enemy(ENEMY_PROWLERS, 0, EnemyColor::Green, true),
        hex_enemy(ENEMY_DIGGERS, 0, EnemyColor::Green, true),
        hex_enemy(ENEMY_ORC_TRACKER, 0, EnemyColor::Green, true),
        hex_enemy(ENEMY_GUARDSMEN, 0, EnemyColor::Gray, true),
    ]);
    state.volkare.as_mut().unwrap().army = Some(army);

    let origin_p0 = state.players[0].position.unwrap();
    state.players[0].move_points = 4;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: camp_coord,
            cost: 2,
        },
        epoch,
    )
    .expect("p0 assaults camp");

    // Defeat the 3 Green + 1 Gray (leave Red alive) -> 4 common / 2 = 2 shields.
    if let Some(combat) = state.combat.as_mut() {
        for enemy in &mut combat.enemies {
            if !enemy.is_volkare() && enemy.enemy_id.as_str() != ENEMY_FIRE_DRAGON {
                enemy.is_defeated = true;
            }
        }
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndCombatPhase, epoch)
        .expect("end partial assault");

    assert_eq!(state.players[0].position, Some(origin_p0), "partial assault withdraws to origin");
    assert!(!state.volkare_camp.as_ref().unwrap().is_conquered);
    assert_eq!(
        state.map.hexes.get(&camp_coord.key()).unwrap().shield_tokens,
        vec![p_id_0.clone(), p_id_0.clone()]
    );
    assert_eq!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.len(), 1);
    assert!(!state.scenario_end_triggered);

    // Second wave: p1 defeats the final Red -> 1 shield, p0 still leads (2 vs 1), Camp conquered!
    state.current_player_index = 1;
    state.players[1].move_points = 4;
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: camp_coord,
            cost: 2,
        },
        epoch,
    )
    .expect("p1 finishes camp");
    defeat_all_enemies_and_end_combat(&mut state, &mut undo, 1);

    assert_eq!(state.players[1].position, Some(camp_coord), "conquering player stays on Camp");
    assert!(state.volkare_camp.as_ref().unwrap().is_conquered);
    assert!(state.volkare.as_ref().unwrap().is_defeated);
    let camp_hex = state.map.hexes.get(&camp_coord.key()).unwrap();
    assert_eq!(camp_hex.shield_tokens, vec![p_id_0.clone(), p_id_0.clone(), p_id_1]);
    assert_eq!(camp_hex.site.as_ref().unwrap().owner, Some(p_id_0));
    assert!(state.scenario_end_triggered, "conquering final city-replacement Camp triggers end");
}

#[test]
fn camp_hand_limit_bonus_with_keeps_and_leader_via_end_turn() {
    let camp_coord = HexCoord::new(3, 0);
    let (mut state, mut undo) = setup_full_conquest_2p_with_camp(camp_coord);
    state.volkare_camp.as_mut().unwrap().is_conquered = true;
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    state
        .map
        .hexes
        .get_mut(&camp_coord.key())
        .unwrap()
        .site
        .as_mut()
        .unwrap()
        .is_conquered = true;
    state
        .map
        .hexes
        .get_mut(&camp_coord.key())
        .unwrap()
        .shield_tokens = vec![p0.clone(), p0.clone(), p1.clone()];

    // Give both players 2 owned Keeps, placing one adjacent to p0/p1 on camp_coord.
    let keep_adj = HexCoord::new(camp_coord.q + 1, camp_coord.r);
    let keep_far = HexCoord::new(10, 10);
    for coord in [keep_adj, keep_far] {
        let mut h = make_hex(
            coord,
            Terrain::Hills,
            Some(make_site(SiteType::Keep, true, Some(p0.clone()))),
            TileId::Countryside1,
        );
        h.shield_tokens.push(p0.clone());
        state.map.hexes.insert(coord.key(), h);
    }
    for coord in [HexCoord::new(11, 10), HexCoord::new(12, 10)] {
        let mut h = make_hex(
            coord,
            Terrain::Hills,
            Some(make_site(SiteType::Keep, true, Some(p1.clone()))),
            TileId::Countryside1,
        );
        h.shield_tokens.push(p1.clone());
        state.map.hexes.insert(coord.key(), h);
    }

    // EndTurn draws up to base_hand_limit (5) + site bonus.
    state.players[0].position = Some(camp_coord);
    state.players[1].position = Some(camp_coord);
    state.players[0].hand.clear();
    state.players[1].hand.clear();
    state.players[0].deck = (0..10).map(|_| CardId::from(CARD_MARCH)).collect();
    state.players[1].deck = (0..10).map(|_| CardId::from(CARD_MARCH)).collect();
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[1].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    // p0 (Camp Leader, 2 owned keeps, one adjacent): 5 + 2 + 1 = 8 (no double-count!).
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch)
        .expect("p0 end turn");
    assert_eq!(state.players[0].hand.len(), 8);

    // p1 (non-leader with 1 shield, 2 owned keeps): 5 + 2 = 7.
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch)
        .expect("p1 end turn");
    assert_eq!(state.players[1].hand.len(), 7);
}

#[test]
fn camp_recruiting_on_camp_adjacent_village_and_empty_hex() {
    let camp_coord = HexCoord::new(3, 0);
    let se_village = HexCoord::new(3, 1);
    let sw_hills = HexCoord::new(2, 1);
    let (mut state, mut undo) = setup_full_conquest_2p_with_camp(camp_coord);
    state.volkare_camp.as_mut().unwrap().is_conquered = true;
    let p0 = state.players[0].id.clone();
    {
        let camp_hex = state.map.hexes.get_mut(&camp_coord.key()).unwrap();
        camp_hex.site.as_mut().unwrap().is_conquered = true;
        camp_hex.shield_tokens = vec![p0.clone(), p0.clone()]; // +2 Influence bonus!
    }
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),       // Village-only
        UnitId::from(UNIT_UTEM_SWORDSMEN), // Keep-only
        UnitId::from(UNIT_RED_CAPE_MONKS), // Monastery-only (rejected)
        UnitId::from(UNIT_ALTEM_MAGES),    // City-only (rejected)
    ];
    state.decks.unit_deck = vec![UnitId::from(UNIT_PEASANTS), UnitId::from(UNIT_UTEM_SWORDSMEN)];

    // 1. Empty SW Hills (site: None): BeginInteraction, sideways Inf, Keep+Village recruiting,
    //    AddRegularUnitToOffer, City/Monastery rejected.
    state.players[0].position = Some(sw_hills);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)]
        .into_iter()
        .collect();
    state.players[0].influence_points = 5;

    let legal = enumerate_legal_actions(&state, 0).actions;
    assert!(legal.contains(&LegalAction::BeginInteraction));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::BeginInteraction, epoch)
        .expect("BeginInteraction on SW Hills adjacent to conquered Camp");

    let legal = enumerate_legal_actions(&state, 0).actions;
    assert!(legal.contains(&LegalAction::AddRegularUnitToOffer));
    assert!(legal.iter().any(|a| matches!(
        a,
        LegalAction::PlayCardSideways {
            sideways_as: SidewaysAs::Influence,
            ..
        }
    )));
    assert!(legal.iter().any(|a| matches!(
        a,
        LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS
    )));
    assert!(legal.iter().any(|a| matches!(
        a,
        LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_UTEM_SWORDSMEN
    )));
    assert!(!legal.iter().any(|a| matches!(
        a,
        LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_RED_CAPE_MONKS
    )));
    assert!(!legal.iter().any(|a| matches!(
        a,
        LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_ALTEM_MAGES
    )));

    // AddRegularUnitToOffer spends 1 Influence (5 + 2 Camp shield bonus - 1 = 6) and checkpoints.
    let offer_len_before = state.offers.units.len();
    undo.save(&state);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AddRegularUnitToOffer, epoch)
        .expect("AddRegularUnitToOffer succeeds");
    assert_eq!(state.players[0].influence_points, 6);
    assert_eq!(state.offers.units.len(), offer_len_before + 1);
    assert_eq!(
        state.offers.units.last().map(UnitId::as_str),
        Some(UNIT_PEASANTS),
        "AddRegularUnitToOffer must draw from top (index 0) of unit_deck"
    );
    assert_eq!(state.decks.unit_deck.len(), 1);
    assert!(!undo.can_undo(), "AddRegularUnitToOffer must checkpoint undo");

    // 2. SE Village: combines Village 3-Inf/HP healing + Keep recruiting + shield Inf bonus.
    state.players[0].position = Some(se_village);
    state.players[0]
        .flags
        .remove(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    state.players[0].influence_points = 1; // +2 Camp shields = 3 effective Inf -> heals 1 wound!
    let legal = enumerate_legal_actions(&state, 0).actions;
    assert!(legal
        .iter()
        .any(|a| matches!(a, LegalAction::InteractSite { healing: 1 })));
    state.players[0].influence_points = 4; // +2 Camp shields = 6 effective Inf -> Keep-only unit affordable!
    let legal = enumerate_legal_actions(&state, 0).actions;
    assert!(legal.iter().any(|a| matches!(
        a,
        LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_UTEM_SWORDSMEN
    )));

    // 3. Empty unit_deck hides and rejects AddRegularUnitToOffer.
    state.players[0].influence_points = 5;
    state.decks.unit_deck.clear();
    assert!(
        !enumerate_legal_actions(&state, 0)
            .actions
            .contains(&LegalAction::AddRegularUnitToOffer),
        "AddRegularUnitToOffer must be hidden when unit_deck is empty"
    );
    let epoch = state.action_epoch;
    assert!(
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AddRegularUnitToOffer, epoch)
            .is_err(),
        "AddRegularUnitToOffer must be rejected when unit_deck is empty"
    );

    // 4. X-space rep (-7) blocks interaction, recruiting, and AddRegularUnitToOffer.
    state.players[0].reputation = -7;
    state.players[0]
        .flags
        .remove(PlayerFlags::IS_INTERACTING | PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let legal = enumerate_legal_actions(&state, 0).actions;
    assert!(!legal.contains(&LegalAction::BeginInteraction));
    assert!(!legal.contains(&LegalAction::AddRegularUnitToOffer));
}

#[test]
fn camp_pursuing_stragglers_collision_and_scoring() {
    let camp_coord = HexCoord::new(3, 0);
    let (mut state, mut undo) = setup_full_conquest_2p_with_camp(camp_coord);
    state.volkare_camp.as_mut().unwrap().is_conquered = true;
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    {
        let camp_hex = state.map.hexes.get_mut(&camp_coord.key()).unwrap();
        camp_hex.site.as_mut().unwrap().is_conquered = true;
        camp_hex.shield_tokens = vec![p0.clone()]; // Only p0 has assault shield!
    }

    // p1 has 0 assault shields and rep -7 (X-space) — PursueStragglers must STILL be legal!
    state.current_player_index = 1;
    state.players[1].position = Some(camp_coord);
    state.players[1].reputation = -7;
    state.players[1].units.push(make_unit("heroes_0", UNIT_HEROES));

    let legal = enumerate_legal_actions(&state, 1).actions;
    assert!(legal.contains(&LegalAction::PursueStragglers {
        target: PursuitTarget::Green
    }));
    assert!(legal.contains(&LegalAction::PursueStragglers {
        target: PursuitTarget::Red
    }));
    assert!(legal.contains(&LegalAction::PursueStragglers {
        target: PursuitTarget::Both
    }));

    // Enter unfortified VolkarePursuit combat (Heroes free, no rep change).
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PursueStragglers {
            target: PursuitTarget::Green,
        },
        epoch,
    )
    .expect("p1 pursues stragglers on camp_coord");
    let combat = state.combat.as_ref().expect("pursuit combat started");
    assert_eq!(combat.combat_context, CombatContext::VolkarePursuit);
    assert!(!combat.is_at_fortified_site);
    let combat_legal = enumerate_legal_actions(&state, 1).actions;
    assert!(!combat_legal.contains(&LegalAction::PayHeroesAssaultInfluence));

    // Defeat 0 tokens -> discarded, hex NOT marked.
    let green_discard_before = state.enemy_tokens.green_discard.len();
    if let Some(combat) = state.combat.as_mut() {
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch)
        .expect("end failed pursuit");
    assert_eq!(
        state.enemy_tokens.green_discard.len(),
        green_discard_before + 1,
        "0-defeated Green pursuit token must return to green_discard"
    );
    assert!(!state
        .volkare_camp
        .as_ref()
        .unwrap()
        .pursued_hexes
        .contains_key(&camp_coord.key()));
    assert_eq!(state.players[1].reputation, -7);

    // Both target with 0 defeated -> both Green and Red tokens returned without marking hex.
    let red_discard_before = state.enemy_tokens.red_discard.len();
    let green_discard_before = state.enemy_tokens.green_discard.len();
    state.players[1]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PursueStragglers {
            target: PursuitTarget::Both,
        },
        epoch,
    )
    .expect("p1 pursues both stragglers");
    if let Some(combat) = state.combat.as_mut() {
        combat.phase = CombatPhase::Attack;
    }
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndCombatPhase, epoch)
        .expect("end failed both pursuit");
    assert_eq!(state.enemy_tokens.green_discard.len(), green_discard_before + 1);
    assert_eq!(state.enemy_tokens.red_discard.len(), red_discard_before + 1);
    assert!(!state
        .volkare_camp
        .as_ref()
        .unwrap()
        .pursued_hexes
        .contains_key(&camp_coord.key()));

    // Retry and defeat >= 1 token -> marks pursued_hexes WITHOUT touching camp_hex.shield_tokens.
    state.players[1]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PursueStragglers {
            target: PursuitTarget::Green,
        },
        epoch,
    )
    .expect("p1 retries pursuit");
    defeat_all_enemies_and_end_combat(&mut state, &mut undo, 1);

    assert_eq!(
        state
            .volkare_camp
            .as_ref()
            .unwrap()
            .pursued_hexes
            .get(&camp_coord.key()),
        Some(&p1)
    );
    assert_eq!(
        state.map.hexes.get(&camp_coord.key()).unwrap().shield_tokens,
        vec![p0.clone()],
        "pursuit on camp_coord must NOT touch camp assault shields"
    );
    assert_eq!(state.players[1].reputation, -7, "pursuit grants 0 rep");

    // Repeat pursuit is blocked for ALL players on camp_coord.
    state.players[0].position = Some(camp_coord);
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN | PlayerFlags::HAS_COMBATTED_THIS_TURN);
    let p0_legal = enumerate_legal_actions(&state, 0).actions;
    assert!(!p0_legal
        .iter()
        .any(|a| matches!(a, LegalAction::PursueStragglers { .. })));

    // Client state projects pursuedHexes cleanly.
    let client = to_client_state(&state, &p1);
    assert_eq!(
        client
            .volkare_camp
            .as_ref()
            .unwrap()
            .pursued_hexes
            .get(&camp_coord.key()),
        Some(&p1)
    );

    // p1 still gets 0 Hand Limit bonus (even owning 2 Keeps!) and 0 Camp Influence bonus on camp_coord.
    for coord in [HexCoord::new(11, 10), HexCoord::new(12, 10)] {
        let mut h = make_hex(
            coord,
            Terrain::Hills,
            Some(make_site(SiteType::Keep, true, Some(p1.clone()))),
            TileId::Countryside1,
        );
        h.shield_tokens.push(p1.clone());
        state.map.hexes.insert(coord.key(), h);
    }
    state.players[1].hand.clear();
    state.players[1].deck = (0..10).map(|_| CardId::from(CARD_MARCH)).collect();
    state.players[1].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 1, &LegalAction::EndTurn, epoch)
        .expect("p1 end turn after pursuit on camp_coord");
    assert_eq!(
        state.players[1].hand.len(),
        5,
        "pursuit shield on camp_coord must NOT grant Camp Hand Limit bonus"
    );

    state.players[1].reputation = 0;
    state.players[1].influence_points = 0;
    state.players[1].flags.insert(PlayerFlags::IS_INTERACTING);
    state.players[1]
        .flags
        .remove(PlayerFlags::REPUTATION_BONUS_APPLIED_THIS_TURN);
    let p1_interact_legal = enumerate_legal_actions(&state, 1).actions;
    assert!(
        !p1_interact_legal.contains(&LegalAction::AddRegularUnitToOffer),
        "pursuit shield on camp_coord must NOT grant Camp Influence bonus"
    );

    // Scoring: p1 gets +1 (NOT +2) in GreatestConqueror and 0 CityConquest points.
    // p0 (Camp Leader) gets +7 base CityConquest + 5 Greatest City Conqueror title = 12.
    let scores = calculate_final_scores(&state);
    let p0_res = scores
        .player_results
        .iter()
        .find(|r| r.player_id == p0.as_str())
        .unwrap();
    let p1_res = scores
        .player_results
        .iter()
        .find(|r| r.player_id == p1.as_str())
        .unwrap();
    let p1_conq = p1_res
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|a| a.category == AchievementCategory::GreatestConqueror)
        .unwrap();
    assert_eq!(
        p1_conq.base_points, 5,
        "2 Keeps (+4) + 1 pursuit shield (+1, not +2) = 5 in GreatestConqueror"
    );
    let p0_city = p0_res
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest)
        .unwrap();
    let p1_city = p1_res
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest)
        .unwrap();
    assert_eq!(p0_city.title.as_ref().map(|t| t.bonus), Some(5));
    assert_eq!(p0_city.points, 7 + 5);
    assert_eq!(p1_city.points, 0);
}

#[test]
fn camp_city_conquest_scoring_and_coop_camp_assault() {
    let camp_coord = HexCoord::new(3, 0);
    let (mut state, mut undo) = setup_full_conquest_2p_with_camp(camp_coord);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    let w = HexCoord::new(camp_coord.q - 1, camp_coord.r);
    let e = HexCoord::new(camp_coord.q + 1, camp_coord.r);
    state.players[0].position = Some(w);
    state.players[1].position = Some(e);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
        .into_iter()
        .collect();
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)]
        .into_iter()
        .collect();
    state.players[0].move_points = 4;
    state.players[1].move_points = 4;

    spawn_volkare(&mut state, Some(camp_coord), VolkareMovementMode::Static);
    state.volkare.as_mut().unwrap().army = Some(create_volkare_army(
        4,
        false,
        &mut state.enemy_tokens,
        &mut state.rng,
    ));
    let total_tokens = state
        .volkare
        .as_ref()
        .unwrap()
        .army
        .as_ref()
        .unwrap()
        .tokens
        .clone();
    let (elites, commons): (Vec<_>, Vec<_>) = total_tokens
        .iter()
        .partition(|t| matches!(t.color, EnemyColor::White | EnemyColor::Red));
    assert!(!elites.is_empty() && !commons.is_empty());

    // Cooperative assault: p0 takes all elites, p1 takes all commons.
    let dist = vec![
        VolkareCoopDistributionEntry {
            player_idx: 0,
            elite_count: elites.len() as u32,
            common_count: 0,
        },
        VolkareCoopDistributionEntry {
            player_idx: 1,
            elite_count: 0,
            common_count: commons.len() as u32,
        },
    ];
    apply_propose_volkare_coop(&mut state, 0, &[1], &dist, &mut undo).expect("propose coop");
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::RespondToVolkareCoop { accept: true },
        epoch,
    )
    .expect("p1 accepts coop");

    // Leg 0 (p0): move in and defeat elites -> 1 shield per elite.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Move {
            target: camp_coord,
            cost: 2,
        },
        epoch,
    )
    .expect("p0 pre-move onto camp");
    defeat_all_enemies_and_end_combat(&mut state, &mut undo, 0);
    assert!(
        !state.volkare_camp.as_ref().unwrap().is_conquered,
        "deferred until final leg"
    );

    // Leg 1 (p1): move in and defeat commons -> 1 shield per 2 commons, finalizes conquest!
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        1,
        &LegalAction::Move {
            target: camp_coord,
            cost: 2,
        },
        epoch,
    )
    .expect("p1 pre-move onto camp");
    defeat_all_enemies_and_end_combat(&mut state, &mut undo, 1);

    assert!(state.volkare_camp.as_ref().unwrap().is_conquered);
    assert_eq!(
        state.players[0].position,
        Some(camp_coord),
        "proposer stays on conquered Camp"
    );
    assert_eq!(state.players[1].position, Some(e), "invitee returns to origin");
    let camp_hex = state.map.hexes.get(&camp_coord.key()).unwrap();
    let expected_p0 = elites.len();
    let expected_p1 = commons.len() / 2;
    assert_eq!(
        camp_hex.shield_tokens.iter().filter(|id| **id == p0).count(),
        expected_p0
    );
    assert_eq!(
        camp_hex.shield_tokens.iter().filter(|id| **id == p1).count(),
        expected_p1
    );

    let scores = calculate_final_scores(&state);
    let p0_city = scores
        .player_results
        .iter()
        .find(|r| r.player_id == p0.as_str())
        .unwrap()
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest)
        .unwrap();
    let p1_city = scores
        .player_results
        .iter()
        .find(|r| r.player_id == p1.as_str())
        .unwrap()
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest)
        .unwrap();
    assert_eq!(p0_city.title.as_ref().map(|t| t.bonus), Some(5));
    assert_eq!(p0_city.points, 7 + 5);
    assert_eq!(p1_city.points, if expected_p1 > 0 { 4 } else { 0 });
}
