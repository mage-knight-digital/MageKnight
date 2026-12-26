//! Integration tests for Issue #499: Variant — Volkare's Camp in Place of a City.

use std::collections::BTreeMap;

use mk_data::{
    cards::CARD_MARCH,
    enemies::{ENEMY_ALTEM_GUARDSMEN, ENEMY_FIRE_DRAGON, ENEMY_GUARDSMEN, ENEMY_PROWLERS},
    enemy_piles::format_enemy_token_id,
    scenarios::{
        blitz_conquest_2p, full_conquest_2p, full_cooperation_2p, lost_relic_coop_4p,
        solo_conquest, SCENARIO_BLITZ_CONQUEST_2P, SCENARIO_FULL_CONQUEST_2P,
        SCENARIO_FULL_COOPERATION_2P, SCENARIO_LOST_RELIC_COOP_4P, SCENARIO_SOLO_CONQUEST,
    },
    tiles::CORE_VOLKARE,
    units::{
        UNIT_DELPHANA_MASTERS, UNIT_GUARDIAN_GOLEMS, UNIT_HEROES, UNIT_PEASANTS,
        UNIT_UTEM_GUARDSMEN,
    },
};
use mk_engine::{
    action_pipeline::apply_checked_action,
    client_state::to_client_state,
    legal_actions::enumerate_legal_actions_with_undo,
    movement::execute_explore,
    scoring::calculate_final_scores,
    setup::{create_multiplayer_game, create_solo_game_with_scenario},
    undo::UndoStack,
    volkare::spawn_volkare,
};
use mk_types::{
    enums::{
        BasicManaColor, CombatContext, CombatPhase, EnemyColor, Hero, PursuitTarget, RoundPhase,
        SiteType, Terrain, TileId, TimeOfDay, UnitState, VolkareCampTileMode,
    },
    hex::{rotate_hex_offset, HexCoord, HexDirection, HexEdge},
    ids::{CardId, CombatInstanceId, EnemyTokenId, UnitId, UnitInstanceId},
    legal_action::LegalAction,
    modifier::{
        ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        RuleOverride,
    },
    scoring::{AchievementCategory, ScoringModuleType, OBJECTIVE_CITIES_CONQUERED},
    state::{
        GameState, HexEnemy, HexState, PlayerFlags, PlayerUnit, Site, VolkareArmyState,
        VolkareCampState, VolkareMovementMode,
    },
};

const UNIT_INSTANCE_HEROES: &str = "unit_heroes_0";
const TEST_MODIFIER_DIST2: &str = "test_dist2";
const TEST_SKILL_DIST2: &str = "test_skill";
const TEST_SUMMONED_INSTANCE: &str = "summoned_test_0";

fn rotated_world_coord(center: HexCoord, local: HexCoord, rotation: u8) -> HexCoord {
    let offset = rotate_hex_offset(local, rotation);
    HexCoord::new(center.q + offset.q, center.r + offset.r)
}

fn make_hex(coord: HexCoord, terrain: Terrain, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain,
        tile_id: TileId::StartingA,
        site,
        rampaging_enemies: Default::default(),
        enemies: Default::default(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn make_site(site_type: SiteType, is_conquered: bool) -> Site {
    Site {
        site_type,
        owner: None,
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

fn setup_solo_camp_state(mode: VolkareCampTileMode) -> (GameState, UndoStack) {
    let mut cfg = solo_conquest();
    cfg.volkare_camp_tile = mode;
    let mut state = create_solo_game_with_scenario(42, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
    state.round_phase = RoundPhase::PlayerTurns;
    state.dummy_player = None;
    state.dummy_player_tactic = None;
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;
    state.source.dice.clear();
    state.combat = None;
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 10];
    state.players[0].discard.clear();
    state.players[0].move_points = 0;
    state.players[0].influence_points = 0;
    state.players[0].reputation = 0;
    state.players[0].flags = PlayerFlags::empty();
    (state, UndoStack::new())
}

fn setup_flat_camp_map(state: &mut GameState, camp_coord: HexCoord, is_conquered: bool) {
    state.map.walls.clear();
    state.map.hexes.clear();
    for q in -3..=4 {
        for r in -3..=3 {
            let coord = HexCoord::new(q, r);
            state
                .map
                .hexes
                .insert(coord.key(), make_hex(coord, Terrain::Plains, None));
        }
    }
    let mut camp_site = make_site(SiteType::VolkaresCamp, is_conquered);
    if is_conquered {
        camp_site.owner = Some(state.players[0].id.clone());
    }
    state
        .map
        .hexes
        .get_mut(&camp_coord.key())
        .unwrap()
        .site = Some(camp_site);
    state.volkare_camp = Some(VolkareCampState {
        coord: camp_coord,
        level: 5,
        is_conquered,
        pursued_hexes: BTreeMap::new(),
    });
}

fn place_volkare(state: &mut GameState, coord: HexCoord, level: u32, tokens: Vec<HexEnemy>) {
    spawn_volkare(state, Some(coord), VolkareMovementMode::Static);
    state.volkare.as_mut().unwrap().army = Some(VolkareArmyState { level, tokens });
}

fn apply_for(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: LegalAction) {
    let epoch = state.action_epoch;
    let legal = enumerate_legal_actions_with_undo(state, player_idx, undo);
    assert!(
        legal.actions.contains(&action),
        "expected {action:?} in legal actions: {:?}",
        legal.actions
    );
    apply_checked_action(state, undo, player_idx, &action, epoch)
        .expect("checked action should succeed");
}

fn apply(state: &mut GameState, undo: &mut UndoStack, action: LegalAction) {
    apply_for(state, undo, 0, action);
}

fn move_cost_for(state: &GameState, undo: &UndoStack, target: HexCoord) -> Option<u32> {
    enumerate_legal_actions_with_undo(state, 0, undo)
        .actions
        .into_iter()
        .find_map(|action| match action {
            LegalAction::Move { target: t, cost } if t == target => Some(cost),
            _ => None,
        })
}

fn attack_and_defeat_indices(state: &mut GameState, undo: &mut UndoStack, count: usize) {
    // Add ample siege attack each wave so fortified/unfortified troops are eliminated deterministically.
    for _ in 0..count {
        let acc = &mut state.players[0].combat_accumulator.attack;
        acc.siege += 50;
        acc.siege_elements.physical += 50;
        let legal = enumerate_legal_actions_with_undo(state, 0, undo);
        let select = legal
            .actions
            .iter()
            .find(|a| matches!(a, LegalAction::SubsetSelect { .. }))
            .cloned()
            .expect("expected selectable enemy target");
        apply(state, undo, select);
        let after = enumerate_legal_actions_with_undo(state, 0, undo);
        if after.actions.contains(&LegalAction::SubsetConfirm) {
            apply(state, undo, LegalAction::SubsetConfirm);
        }
        apply(state, undo, LegalAction::ResolveAttack);
        if state.combat.is_none() {
            break;
        }
    }
}

fn finish_combat_surviving(state: &mut GameState, undo: &mut UndoStack) {
    while let Some(phase) = state.combat.as_ref().map(|c| c.phase) {
        if phase == CombatPhase::AssignDamage {
            let legal = enumerate_legal_actions_with_undo(state, 0, undo);
            if let Some(assign) = legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
                .cloned()
            {
                apply(state, undo, assign);
                continue;
            }
        }
        apply(state, undo, LegalAction::EndCombatPhase);
    }
}

fn find_empty_explore_target(state: &GameState, player_pos: HexCoord) -> HexCoord {
    for q in -6..=6 {
        for r in -6..=6 {
            let center = HexCoord::new(q, r);
            if center.distance(player_pos) == 2
                && !state.map.hexes.contains_key(&center.key())
                && center
                    .neighbors()
                    .iter()
                    .all(|n| !state.map.hexes.contains_key(&n.key()))
            {
                return center;
            }
        }
    }
    panic!("no valid empty explore target adjacent to {player_pos:?}");
}

#[test]
fn solo_conquest_camp_and_city_share_city_levels_in_both_reveal_orders() {
    // Order 1: Camp revealed first (gets 5), then City revealed second (gets 8).
    let (mut state1, _) = setup_solo_camp_state(VolkareCampTileMode::CityReplacementGuaranteed);
    state1.map.hexes.clear();
    state1
        .map
        .hexes
        .insert(HexCoord::new(0, 0).key(), make_hex(HexCoord::new(0, 0), Terrain::Plains, None));
    state1.players[0].position = Some(HexCoord::new(0, 0));
    state1.players[0].move_points = 10;
    state1.map.tile_deck.countryside.clear();
    state1.map.tile_deck.core = vec![TileId::CoreVolkare, TileId::Core5GreenCity];
    let t1 = find_empty_explore_target(&state1, HexCoord::new(0, 0));
    let revealed1 = execute_explore(&mut state1, 0, t1).expect("reveal camp");
    assert_eq!(revealed1, TileId::CoreVolkare);
    let camp = state1.volkare_camp.as_ref().expect("volkare_camp spawned");
    assert_eq!(camp.level, 5);
    assert_eq!(camp.coord, t1);
    let volkare = state1.volkare.as_ref().expect("volkare spawned");
    assert_eq!(volkare.position, Some(t1));
    assert_eq!(volkare.movement_mode, VolkareMovementMode::Static);
    let army = volkare.army.as_ref().expect("army populated");
    assert_eq!(army.level, 5);
    assert!(army.tokens.iter().all(|t| !t.is_revealed));

    // Reveal City second -> level 8.
    let edge_hex = HexCoord::new(t1.q - 1, t1.r);
    state1.players[0].position = Some(edge_hex);
    let t2 = find_empty_explore_target(&state1, edge_hex);
    let revealed2 = execute_explore(&mut state1, 0, t2).expect("reveal city");
    assert_eq!(revealed2, TileId::Core5GreenCity);
    assert_eq!(state1.cities.values().next().unwrap().level, 8);

    // Order 2: City revealed first (gets 5), then Camp revealed second (gets 8).
    let (mut state2, _) = setup_solo_camp_state(VolkareCampTileMode::CityReplacementGuaranteed);
    state2.map.hexes.clear();
    state2
        .map
        .hexes
        .insert(HexCoord::new(0, 0).key(), make_hex(HexCoord::new(0, 0), Terrain::Plains, None));
    state2.players[0].position = Some(HexCoord::new(0, 0));
    state2.players[0].move_points = 10;
    state2.map.tile_deck.countryside.clear();
    state2.map.tile_deck.core = vec![TileId::Core5GreenCity, TileId::CoreVolkare];
    let c_target = find_empty_explore_target(&state2, HexCoord::new(0, 0));
    assert_eq!(
        execute_explore(&mut state2, 0, c_target).unwrap(),
        TileId::Core5GreenCity
    );
    assert_eq!(state2.cities.values().next().unwrap().level, 5);
    let c_edge = HexCoord::new(c_target.q - 1, c_target.r);
    state2.players[0].position = Some(c_edge);
    let v_target = find_empty_explore_target(&state2, c_edge);
    assert_eq!(
        execute_explore(&mut state2, 0, v_target).unwrap(),
        TileId::CoreVolkare
    );
    assert_eq!(state2.volkare_camp.as_ref().unwrap().level, 8);
    assert_eq!(state2.volkare.as_ref().unwrap().army.as_ref().unwrap().level, 8);
}

#[test]
fn blitz_conquest_clamps_camp_level_to_volkare_min_level_4() {
    let mut cfg = blitz_conquest_2p();
    cfg.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
    assert_eq!(cfg.default_city_level, 3);
    let mut state = create_multiplayer_game(
        1,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_BLITZ_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.map.hexes.clear();
    state
        .map
        .hexes
        .insert(HexCoord::new(0, 0).key(), make_hex(HexCoord::new(0, 0), Terrain::Plains, None));
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 10;
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = vec![TileId::CoreVolkare];
    let target = find_empty_explore_target(&state, HexCoord::new(0, 0));
    assert_eq!(
        execute_explore(&mut state, 0, target).unwrap(),
        TileId::CoreVolkare
    );
    assert_eq!(state.volkare_camp.as_ref().unwrap().level, 4);
    assert_eq!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().level, 4);
}

#[test]
fn rotated_core_volkare_reveal_places_camp_and_volkare_at_world_coord() {
    let mut found_rotated = false;
    for seed in 1u32..50 {
        let mut cfg = solo_conquest();
        cfg.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
        cfg.random_tile_orientation = true;
        let mut state = create_solo_game_with_scenario(seed, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
        state.round_phase = RoundPhase::PlayerTurns;
        state.map.hexes.clear();
        state.map.tiles.clear();
        state
            .map
            .hexes
            .insert(HexCoord::new(0, 0).key(), make_hex(HexCoord::new(0, 0), Terrain::Plains, None));
        state.players[0].position = Some(HexCoord::new(0, 0));
        state.players[0].move_points = 10;
        state.map.tile_deck.countryside.clear();
        state.map.tile_deck.core = vec![TileId::CoreVolkare];

        let target = find_empty_explore_target(&state, HexCoord::new(0, 0));
        execute_explore(&mut state, 0, target).expect("reveal rotated volkare tile");
        let placed = state
            .map
            .tiles
            .iter()
            .find(|t| t.tile_id == TileId::CoreVolkare)
            .expect("CoreVolkare placed");
        if placed.rotation != 0 {
            let local_camp = CORE_VOLKARE
                .iter()
                .find(|h| h.site_type == Some(SiteType::VolkaresCamp))
                .unwrap()
                .local;
            let expected = rotated_world_coord(target, local_camp, placed.rotation);
            assert_eq!(state.volkare_camp.as_ref().unwrap().coord, expected);
            assert_eq!(state.volkare.as_ref().unwrap().position, Some(expected));
            found_rotated = true;
            break;
        }
    }
    assert!(found_rotated, "expected at least one seed to roll non-zero rotation");
}

#[test]
fn move_cost_is_2_day_and_night_plus_1_for_wall_and_reveals_army_at_night() {
    let (mut state, undo) = setup_solo_camp_state(VolkareCampTileMode::CityReplacementGuaranteed);
    let camp = HexCoord::new(2, 0);
    let adj = HexCoord::new(1, 0);
    setup_flat_camp_map(&mut state, camp, false);
    // Keep a wall between adj and camp to test wall surcharge (2 + 1 = 3).
    state.map.walls.insert(HexEdge::new(adj, camp));
    state.players[0].position = Some(adj);
    state.players[0].move_points = 10;
    place_volkare(
        &mut state,
        camp,
        5,
        vec![hex_enemy(ENEMY_PROWLERS, 0, EnemyColor::Green, false)],
    );

    // Day move cost across wall into live camp: 2 + 1 = 3.
    state.time_of_day = TimeOfDay::Day;
    assert_eq!(move_cost_for(&state, &undo, camp), Some(3));
    // Night move cost across wall into live camp: still 2 + 1 = 3.
    state.time_of_day = TimeOfDay::Night;
    assert_eq!(move_cost_for(&state, &undo, camp), Some(3));
    // Without wall, Night move cost is 2.
    state.map.walls.clear();
    assert_eq!(move_cost_for(&state, &undo, camp), Some(2));

    // Moving adjacent at Night via LegalAction::Move reveals Volkare's army tokens.
    let from = HexCoord::new(0, 0);
    state.players[0].position = Some(from);
    state.players[0].move_points = 10;
    let mut undo = undo;
    apply(&mut state, &mut undo, LegalAction::Move { target: adj, cost: 3 });
    assert!(
        state
            .volkare
            .as_ref()
            .unwrap()
            .army
            .as_ref()
            .unwrap()
            .tokens
            .iter()
            .all(|t| t.is_revealed),
        "camp army tokens must reveal at Night when entering range"
    );

    // Also test GarrisonRevealDistance2 and !already_in_range.
    state.volkare.as_mut().unwrap().army.as_mut().unwrap().tokens[0].is_revealed = false;
    state.active_modifiers.push(ActiveModifier {
        id: TEST_MODIFIER_DIST2.into(),
        source: ModifierSource::Skill {
            skill_id: TEST_SKILL_DIST2.into(),
            player_id: state.players[0].id.clone(),
        },
        duration: ModifierDuration::Turn,
        scope: ModifierScope::SelfScope,
        effect: ModifierEffect::RuleOverride {
            rule: RuleOverride::GarrisonRevealDistance2,
        },
        created_at_round: 1,
        created_by_player_id: state.players[0].id.clone(),
    });
    // Moving from dist 3 (-1, 0) to dist 2 (0, 0) reveals.
    state.players[0].position = Some(HexCoord::new(-1, 0));
    state.players[0].move_points = 10;
    apply(&mut state, &mut undo, LegalAction::Move { target: HexCoord::new(0, 0), cost: 3 });
    assert!(state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed);
    // Already in range (dist 2 -> dist 1) does not re-reveal.
    state.volkare.as_mut().unwrap().army.as_mut().unwrap().tokens[0].is_revealed = false;
    apply(&mut state, &mut undo, LegalAction::Move { target: adj, cost: 3 });
    assert!(!state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens[0].is_revealed);
}

#[test]
fn camp_assault_shield_formula_partial_withdrawal_and_conquest_finalization() {
    let (mut state, mut undo) = setup_solo_camp_state(VolkareCampTileMode::CityReplacementGuaranteed);
    let origin = HexCoord::new(1, 0);
    let camp = HexCoord::new(2, 0);
    setup_flat_camp_map(&mut state, camp, false);
    state.players[0].position = Some(origin);
    state.players[0].move_points = 5;

    // Troops: 1 red (1) + 1 white (1) + 1 gray + 3 green ((1+3)/2 = 2) -> total 4 shields if all die.
    // Partial wave: defeat 3 green -> floor(3/2) = 1 shield.
    place_volkare(
        &mut state,
        camp,
        8,
        vec![
            hex_enemy(ENEMY_PROWLERS, 0, EnemyColor::Green, true),
            hex_enemy(ENEMY_PROWLERS, 1, EnemyColor::Green, true),
            hex_enemy(ENEMY_PROWLERS, 2, EnemyColor::Green, true),
            hex_enemy(ENEMY_GUARDSMEN, 0, EnemyColor::Gray, true),
            hex_enemy(ENEMY_ALTEM_GUARDSMEN, 0, EnemyColor::White, true),
            hex_enemy(ENEMY_FIRE_DRAGON, 0, EnemyColor::Red, true),
        ],
    );

    apply(&mut state, &mut undo, LegalAction::Move { target: camp, cost: 2 });
    assert_eq!(state.combat.as_ref().unwrap().combat_context, CombatContext::Volkare);
    // Skip RangedSiege -> Block -> AssignDamage -> Attack.
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    apply(&mut state, &mut undo, LegalAction::EndCombatPhase);
    finish_block_and_damage_skip(&mut state, &mut undo);
    // Defeat the 3 green tokens (wait: enemy order may vary; specifically target green).
    defeat_matching_colors(&mut state, &mut undo, &[EnemyColor::Green, EnemyColor::Green, EnemyColor::Green]);
    finish_combat_surviving(&mut state, &mut undo);

    let pid = state.players[0].id.clone();
    assert_eq!(state.players[0].position, Some(origin), "partial assault withdraws to origin");
    assert!(!state.volkare_camp.as_ref().unwrap().is_conquered);
    assert_eq!(state.map.hexes[&camp.key()].shield_tokens, vec![pid.clone()]);

    // Wave 2: defeat 1 gray + 1 red + 1 white -> 1 white (1) + 1 red (1) + floor(1/2) (0) = +2 shields.
    state.players[0].move_points = 5;
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    apply(&mut state, &mut undo, LegalAction::Move { target: camp, cost: 2 });
    attack_and_defeat_indices(&mut state, &mut undo, 3);
    finish_combat_surviving(&mut state, &mut undo);

    assert!(state.volkare_camp.as_ref().unwrap().is_conquered);
    assert!(state.volkare.as_ref().unwrap().is_defeated);
    assert_eq!(state.volkare.as_ref().unwrap().position, None);
    let camp_hex = &state.map.hexes[&camp.key()];
    assert!(camp_hex.site.as_ref().unwrap().is_conquered);
    assert_eq!(camp_hex.site.as_ref().unwrap().owner, Some(pid.clone()));
    assert_eq!(camp_hex.shield_tokens.len(), 3);
    // Verify city_conquered end trigger checks camp conquest too (add 1 conquered city -> final turn!).
    assert!(!state.game_ended);
    let city_coord = HexCoord::new(4, 0);
    let mut city_site = make_site(SiteType::City, false);
    city_site.city_color = Some(BasicManaColor::Blue);
    state.map.hexes.get_mut(&city_coord.key()).unwrap().site = Some(city_site);
    state.map.hexes.get_mut(&city_coord.key()).unwrap().enemies.push(hex_enemy(
        ENEMY_GUARDSMEN,
        1,
        EnemyColor::Gray,
        true,
    ));
    state.players[0].position = Some(HexCoord::new(3, 0));
    state.players[0].move_points = 5;
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    apply(&mut state, &mut undo, LegalAction::Move { target: city_coord, cost: 2 });
    finish_block_and_damage_skip(&mut state, &mut undo);
    defeat_matching_colors(&mut state, &mut undo, &[EnemyColor::Gray]);
    finish_combat_surviving(&mut state, &mut undo);
    assert!(
        state.final_turns_remaining.is_some() || state.end_of_round_announced_by.is_some(),
        "conquering the remaining city after camp must trigger CityConquered end-of-game"
    );
}

fn finish_block_and_damage_skip(state: &mut GameState, undo: &mut UndoStack) {
    while let Some(phase) = state.combat.as_ref().map(|c| c.phase) {
        if phase == CombatPhase::Attack {
            break;
        }
        if phase == CombatPhase::AssignDamage {
            let legal = enumerate_legal_actions_with_undo(state, 0, undo);
            if let Some(assign) = legal
                .actions
                .iter()
                .find(|a| matches!(a, LegalAction::AssignDamageToHero { .. }))
                .cloned()
            {
                apply(state, undo, assign);
                continue;
            }
        }
        apply(state, undo, LegalAction::EndCombatPhase);
    }
}

fn defeat_matching_colors(state: &mut GameState, undo: &mut UndoStack, colors: &[EnemyColor]) {
    for &wanted in colors {
        let acc = &mut state.players[0].combat_accumulator.attack;
        acc.normal += 50;
        acc.normal_elements.physical += 50;
        let client = to_client_state(state, &state.players[0].id);
        let combat = client.combat.as_ref().unwrap();
        let target_idx = combat
            .eligible_attack_targets
            .as_ref()
            .unwrap()
            .iter()
            .position(|id| {
                combat
                    .enemies
                    .iter()
                    .find(|e| &e.instance_id == id)
                    .is_some_and(|e| e.color == wanted && !e.is_defeated)
            })
            .expect("expected enemy of requested color");
        apply(state, undo, LegalAction::SubsetSelect { index: target_idx });
        let after = enumerate_legal_actions_with_undo(state, 0, undo);
        if after.actions.contains(&LegalAction::SubsetConfirm) {
            apply(state, undo, LegalAction::SubsetConfirm);
        }
        apply(state, undo, LegalAction::ResolveAttack);
    }
}

#[test]
fn hand_limit_counts_owned_keeps_plus_leader_without_double_counting_adjacent_keep() {
    let mut cfg = full_conquest_2p();
    cfg.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
    let mut state = create_multiplayer_game(
        7,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    let camp = HexCoord::new(0, 0);
    let adj_keep = HexCoord::new(1, 0);
    let far_keep = HexCoord::new(3, 0);
    setup_flat_camp_map(&mut state, camp, true);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();

    // Player 0 owns 2 keeps (one adjacent to camp). Player 1 is camp leader (2 shields vs 1).
    for k in [adj_keep, far_keep] {
        let mut s = make_site(SiteType::Keep, true);
        s.owner = Some(p0.clone());
        let h = state.map.hexes.get_mut(&k.key()).unwrap();
        h.site = Some(s);
        h.shield_tokens.push(p0.clone());
    }
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens = vec![p1.clone(), p1.clone(), p0.clone()];
    state.map.hexes.get_mut(&camp.key()).unwrap().site.as_mut().unwrap().owner = Some(p1.clone());

    // Non-leader with shield & 2 owned keeps (1 adjacent): base 5 + 2 = 7 (NO double count to 8).
    state.players[0].position = Some(camp);
    state.players[1].position = Some(HexCoord::new(4, 3));
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];
    state.players[0].discard.clear();
    state.players[0].flags = PlayerFlags::empty();
    let mut undo = UndoStack::new();
    apply_for(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert_eq!(state.players[0].hand.len(), 7);

    // Make p0 camp leader: base 5 + 2 keeps + 1 leader = 8.
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens = vec![p0.clone(), p0.clone(), p1.clone()];
    state.map.hexes.get_mut(&camp.key()).unwrap().site.as_mut().unwrap().owner = Some(p0.clone());
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];
    state.current_player_index = 0;
    state.players[0].flags = PlayerFlags::empty();
    apply_for(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert_eq!(state.players[0].hand.len(), 8);

    // Player with 0 camp shields still gets +1 from adjacent owned keep (not camp bonus).
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens = vec![p1.clone()];
    state.map.hexes.get_mut(&camp.key()).unwrap().site.as_mut().unwrap().owner = Some(p1.clone());
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];
    state.current_player_index = 0;
    state.players[0].flags = PlayerFlags::empty();
    apply_for(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert_eq!(state.players[0].hand.len(), 6);
}

#[test]
fn recruiting_and_add_regular_unit_to_offer_work_on_camp_village_and_empty_adjacent_hex() {
    let (mut state, mut undo) = setup_solo_camp_state(VolkareCampTileMode::CityReplacementGuaranteed);
    let camp = HexCoord::new(0, 0);
    let se_village = HexCoord::new(0, 1);
    let sw_empty = HexCoord::new(-1, 1);
    setup_flat_camp_map(&mut state, camp, true);
    state.map.hexes.get_mut(&se_village.key()).unwrap().site = Some(make_site(SiteType::Village, false));
    state.map.hexes.get_mut(&sw_empty.key()).unwrap().terrain = Terrain::Hills;

    let pid = state.players[0].id.clone();
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens = vec![pid.clone(), pid.clone()];
    state.offers.units = vec![
        UnitId::from(UNIT_PEASANTS),           // Village
        UnitId::from(UNIT_UTEM_GUARDSMEN),     // Keep
        UnitId::from(UNIT_GUARDIAN_GOLEMS),    // MageTower / Keep
        UnitId::from(UNIT_DELPHANA_MASTERS),   // City only (not recruitable at Camp)
    ];
    state.decks.unit_deck = vec![
        UnitId::from(UNIT_PEASANTS),
        UnitId::from(UNIT_UTEM_GUARDSMEN),
    ];

    for hex in [camp, se_village, sw_empty] {
        state.players[0].position = Some(hex);
        state.players[0].influence_points = 0;
        state.players[0].reputation = 0;
        state.players[0].flags = PlayerFlags::empty();
        apply(&mut state, &mut undo, LegalAction::BeginInteraction);
        let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(
            legal.actions.contains(&LegalAction::AddRegularUnitToOffer),
            "AddRegularUnitToOffer should be legal at {hex:?} using +2 camp shield Influence"
        );
        // Village healing remains available on SE Village (3 Influence per wound).
        if hex == se_village {
            state.players[0].hand.push(CardId::from(mk_data::cards::CARD_WOUND));
            state.players[0].influence_points = 3;
            let heal_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
            assert!(
                heal_legal
                    .actions
                    .iter()
                    .any(|a| matches!(a, LegalAction::InteractSite { healing } if *healing >= 1)),
                "Village healing should remain available on SE Village"
            );
            state.players[0].influence_points = 0;
            state.players[0].hand.pop();
        }
        // Keep and Village units recruitable; City-only Delphana Masters excluded.
        state.players[0].influence_points = 10;
        let recruit_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
        assert!(recruit_legal.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_PEASANTS)));
        assert!(recruit_legal.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_UTEM_GUARDSMEN)));
        assert!(!recruit_legal.actions.iter().any(|a| matches!(a, LegalAction::RecruitUnit { unit_id, .. } if unit_id.as_str() == UNIT_DELPHANA_MASTERS)));
    }

    // Execute AddRegularUnitToOffer: spends 1 Influence, pops unit_deck.remove(0), does NOT consume action.
    state.players[0].position = Some(sw_empty);
    state.players[0].influence_points = 0;
    state.players[0].flags = PlayerFlags::empty();
    let deck_top = state.decks.unit_deck[0].clone();
    apply(&mut state, &mut undo, LegalAction::BeginInteraction);
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    apply(&mut state, &mut undo, LegalAction::AddRegularUnitToOffer);
    assert_eq!(state.players[0].influence_points, 1, "0 + 2 camp shields - 1 cost = 1");
    assert_eq!(state.offers.units.last(), Some(&deck_top));
    assert_eq!(state.decks.unit_deck.len(), 1);
    assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));

    // At rep -7, BeginInteraction and AddRegularUnitToOffer are blocked.
    state.players[0].reputation = -7;
    state.players[0].flags = PlayerFlags::empty();
    let legal_x = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!legal_x.actions.contains(&LegalAction::BeginInteraction));
}

#[test]
fn pursue_stragglers_works_at_rep_minus_7_and_separates_pursuit_marks_from_camp_shields() {
    let mut cfg = full_conquest_2p();
    cfg.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
    let mut state = create_multiplayer_game(
        11,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_CONQUEST_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let camp = HexCoord::new(0, 0);
    setup_flat_camp_map(&mut state, camp, true);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    // P1 conquered the camp; P0 has NO shields and rep -7.
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens = vec![p1.clone()];
    state.map.hexes.get_mut(&camp.key()).unwrap().site.as_mut().unwrap().owner = Some(p1.clone());

    state.players[0].position = Some(camp);
    state.players[1].position = Some(HexCoord::new(4, 3));
    state.players[0].reputation = -7;
    state.players[0].flags = PlayerFlags::empty();
    state.players[0].units.push(PlayerUnit {
        instance_id: UnitInstanceId::from(UNIT_INSTANCE_HEROES),
        unit_id: UnitId::from(UNIT_HEROES),
        level: 3,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    });
    let mut undo = UndoStack::new();

    // Legal even at rep -7.
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::PursueStragglers { target: PursuitTarget::Green }));
    assert!(legal.actions.contains(&LegalAction::PursueStragglers { target: PursuitTarget::Red }));
    assert!(legal.actions.contains(&LegalAction::PursueStragglers { target: PursuitTarget::Both }));

    // Case 1: defeat 0 enemies -> discarded, hex NOT marked pursued.
    // Also verify UNIT_HEROES requires no Influence / no PayHeroesAssaultInfluence in pursuit combat.
    state.players[0].influence_points = 0;
    apply(&mut state, &mut undo, LegalAction::PursueStragglers { target: PursuitTarget::Green });
    assert_eq!(state.combat.as_ref().unwrap().combat_context, CombatContext::VolkarePursuit);
    finish_block_and_damage_skip(&mut state, &mut undo);
    assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Attack);
    let combat_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !combat_legal.actions.contains(&LegalAction::PayHeroesAssaultInfluence),
        "PursueStragglers must not gate UNIT_HEROES behind PayHeroesAssaultInfluence"
    );
    assert!(
        combat_legal.actions.iter().any(|a| matches!(
            a,
            LegalAction::ActivateUnit { unit_instance_id, ability_index: 0 }
                if unit_instance_id.as_str() == UNIT_INSTANCE_HEROES
        )),
        "UNIT_HEROES Attack ability must be activatable for free during PursueStragglers"
    );
    finish_combat_surviving(&mut state, &mut undo);
    assert!(state.volkare_camp.as_ref().unwrap().pursued_hexes.is_empty());
    assert_eq!(state.players[0].reputation, -7, "pursuit never changes reputation");
    assert_eq!(state.map.hexes[&camp.key()].shield_tokens, vec![p1.clone()]);

    // Case 2: defeat enemy on camp_coord -> marks pursued_hexes, never touches shield_tokens.
    state.players[0].flags = PlayerFlags::empty();
    apply(&mut state, &mut undo, LegalAction::PursueStragglers { target: PursuitTarget::Green });
    attack_and_defeat_indices(&mut state, &mut undo, 1);
    finish_combat_surviving(&mut state, &mut undo);
    assert_eq!(
        state.volkare_camp.as_ref().unwrap().pursued_hexes.get(&camp.key()),
        Some(&p0)
    );
    assert_eq!(
        state.map.hexes[&camp.key()].shield_tokens,
        vec![p1.clone()],
        "pursuit must never touch camp_hex.shield_tokens"
    );

    // Repeat pursuit blocked for all players on camp_coord.
    state.players[0].flags = PlayerFlags::empty();
    state.players[1].position = Some(camp);
    state.players[1].flags = PlayerFlags::empty();
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PursueStragglers { .. })));
    assert!(!enumerate_legal_actions_with_undo(&state, 1, &undo)
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::PursueStragglers { .. })));

    // Pursuit mark grants +1 (not +2) GreatestConqueror, 0 CityConquest credit, 0 hand limit bonus.
    state.players[1].position = Some(HexCoord::new(4, 3));
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 10];
    state.players[0]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    apply_for(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert_eq!(state.players[0].hand.len(), 5, "pursuit mark gives 0 hand limit bonus");

    let scores = calculate_final_scores(&state);
    let p0_score = scores.player_results.iter().find(|s| s.player_id == p0.as_str()).unwrap();
    let p1_score = scores.player_results.iter().find(|s| s.player_id == p1.as_str()).unwrap();
    let p0_conq = p0_score
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .find(|a| a.category == AchievementCategory::GreatestConqueror)
        .unwrap();
    assert_eq!(p0_conq.base_points, 1, "pursuit mark scores +1 GreatestConqueror");
    let p0_city = p0_score
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest);
    let p1_city = p1_score
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest);
    let p1_city = p1_city.expect("camp leader should have CityConquest module result");
    assert_eq!(p0_city.map_or(0, |m| m.points), 0);
    assert_eq!(p1_city.points, 12, "camp leader scores +7 base +5 title bonus");
    assert_eq!(p1_city.title.as_ref().map(|t| t.bonus), Some(5));
    // Check non-leader shield holder (+4) too.
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens.push(p0.clone());
    let scores2 = calculate_final_scores(&state);
    let p0_score2 = scores2.player_results.iter().find(|s| s.player_id == p0.as_str()).unwrap();
    let p0_city2 = p0_score2
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::CityConquest)
        .unwrap();
    assert_eq!(p0_city2.points, 4, "non-leader camp shield holder scores +4 CityConquest");
}

#[test]
fn pursuit_both_empty_pile_suppression_and_summoned_only_defeat() {
    let (mut state, mut undo) = setup_solo_camp_state(VolkareCampTileMode::CityReplacementGuaranteed);
    let camp = HexCoord::new(0, 0);
    let adj = HexCoord::new(1, 0);
    setup_flat_camp_map(&mut state, camp, true);
    state.players[0].position = Some(adj);
    state.players[0].flags = PlayerFlags::empty();

    // PursuitTarget::Both draws 2 tokens (Green + Red) and discards both at combat end.
    let green_before = state.enemy_tokens.green_draw.len() + state.enemy_tokens.green_discard.len();
    let red_before = state.enemy_tokens.red_draw.len() + state.enemy_tokens.red_discard.len();
    apply(&mut state, &mut undo, LegalAction::PursueStragglers { target: PursuitTarget::Both });
    assert_eq!(state.combat.as_ref().unwrap().enemies.len(), 2);
    // Inject a defeated summoned enemy; surviving real pursuit tokens must prevent marking pursued.
    let real_id = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
    state.combat.as_mut().unwrap().enemies.push(mk_types::state::CombatEnemy {
        instance_id: CombatInstanceId::from(TEST_SUMMONED_INSTANCE),
        enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
        is_blocked: false,
        is_defeated: true,
        damage_assigned: true,
        is_required_for_conquest: false,
        summoned_by_instance_id: Some(real_id),
        is_summoner_hidden: false,
        attacks_blocked: vec![false],
        attacks_damage_assigned: vec![true],
        attacks_cancelled: vec![false],
        origin: mk_types::state::CombatEnemyOrigin::SummonedReturned,
    });
    finish_combat_surviving(&mut state, &mut undo);
    assert_eq!(
        state.enemy_tokens.green_draw.len() + state.enemy_tokens.green_discard.len(),
        green_before
    );
    assert_eq!(
        state.enemy_tokens.red_draw.len() + state.enemy_tokens.red_discard.len(),
        red_before
    );
    assert!(
        !state.volkare_camp.as_ref().unwrap().pursued_hexes.contains_key(&adj.key()),
        "summoned-only defeat must not mark hex pursued"
    );

    // Empty Red pile suppresses Red and Both, leaving only Green.
    state.players[0].flags = PlayerFlags::empty();
    state.players[0].pending = Default::default();
    state.players[0].wounds_received_this_turn = Default::default();
    state.players[0].hand = vec![CardId::from(CARD_MARCH)];
    state.enemy_tokens.red_draw.clear();
    state.enemy_tokens.red_discard.clear();
    let only_green = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        only_green.actions.contains(&LegalAction::PursueStragglers { target: PursuitTarget::Green }),
        "expected Green pursuit when Red empty; got {:?}",
        only_green.actions
    );
    assert!(!only_green.actions.contains(&LegalAction::PursueStragglers { target: PursuitTarget::Red }));
    assert!(!only_green.actions.contains(&LegalAction::PursueStragglers { target: PursuitTarget::Both }));

    // Empty Green pile too suppresses all pursuit actions.
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.green_discard.clear();
    let none_left = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!none_left.actions.iter().any(|a| matches!(a, LegalAction::PursueStragglers { .. })));
}

#[test]
fn coop_objective_cities_conquered_and_hand_limit_max_include_live_camp() {
    let mut cfg = full_cooperation_2p();
    cfg.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
    // Ensure Full Cooperation's objective config actually uses OBJECTIVE_CITIES_CONQUERED.
    let has_city_obj = cfg
        .scoring_config
        .as_ref()
        .unwrap()
        .modules
        .iter()
        .any(|m| match m {
            mk_types::scoring::ScoringModuleConfig::ObjectiveCompletion(obj) => {
                obj.objectives.iter().any(|o| o.id == OBJECTIVE_CITIES_CONQUERED)
            }
            _ => false,
        });
    assert!(has_city_obj);

    let mut state = create_multiplayer_game(
        17,
        &[Hero::Arythea, Hero::Tovak],
        cfg,
        SCENARIO_FULL_COOPERATION_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.source.dice.clear();
    let camp = HexCoord::new(0, 0);
    let city = HexCoord::new(1, 0);
    let keep1 = HexCoord::new(0, 1);
    let keep2 = HexCoord::new(3, 0);
    setup_flat_camp_map(&mut state, camp, true);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();

    // Conquered City led by p0, conquered live Camp led by p1.
    let mut city_site = make_site(SiteType::City, true);
    city_site.owner = Some(p0.clone());
    let city_hex = state.map.hexes.get_mut(&city.key()).unwrap();
    city_hex.site = Some(city_site);
    city_hex.shield_tokens = vec![p0.clone(), p0.clone()];

    let camp_hex = state.map.hexes.get_mut(&camp.key()).unwrap();
    camp_hex.site.as_mut().unwrap().owner = Some(p1.clone());
    camp_hex.shield_tokens = vec![p1.clone(), p1.clone(), p0.clone()];

    let scores = calculate_final_scores(&state);
    let obj = scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert_eq!(obj.breakdown[0].quantity, Some(2), "conquered city + live camp = 2");
    assert!(
        obj.breakdown.iter().any(|b| b.description.contains("every player leads a city")),
        "p0 leading City and p1 leading live Camp must satisfy every_player_participated"
    );

    // If p0 leads BOTH, every_player_participated bonus is not awarded.
    state.map.hexes.get_mut(&camp.key()).unwrap().site.as_mut().unwrap().owner = Some(p0.clone());
    state.map.hexes.get_mut(&camp.key()).unwrap().shield_tokens = vec![p0.clone(), p0.clone(), p1.clone()];
    let scores_one_leader = calculate_final_scores(&state);
    let obj_one = scores_one_leader.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert!(
        !obj_one.breakdown.iter().any(|b| b.description.contains("every player leads a city")),
        "p1 not leading any city or camp must not satisfy every_player_participated"
    );

    // Co-op hand limit uses max(keep_bonus, max_city_bonus, camp_bonus):
    // p0 owns 2 keeps (1 adjacent -> keep_bonus 2), leads camp (+3), and has 1 shield at adjacent city (city_bonus 1) => 5 + 3 = 8.
    for k in [keep1, keep2] {
        let mut s = make_site(SiteType::Keep, true);
        s.owner = Some(p0.clone());
        let h = state.map.hexes.get_mut(&k.key()).unwrap();
        h.site = Some(s);
        h.shield_tokens.push(p0.clone());
    }
    state.map.hexes.get_mut(&city.key()).unwrap().shield_tokens = vec![p1.clone(), p1.clone(), p0.clone()];
    state.map.hexes.get_mut(&city.key()).unwrap().site.as_mut().unwrap().owner = Some(p1.clone());
    state.players[0].position = Some(camp);
    state.players[1].position = Some(HexCoord::new(4, 3));
    state.players[0].hand.clear();
    state.players[0].deck = vec![CardId::from(CARD_MARCH); 12];
    state.players[0].discard.clear();
    state.players[0].flags = PlayerFlags::empty();
    let mut undo = UndoStack::new();
    apply_for(&mut state, &mut undo, 0, LegalAction::EndTurn);
    assert_eq!(state.players[0].hand.len(), 8);
}

#[test]
fn lost_relic_coop_4p_destroyed_camp_never_spawns_live_volkare_or_scores_camp() {
    let cfg = lost_relic_coop_4p();
    assert_eq!(cfg.volkare_camp_tile, VolkareCampTileMode::CityReplacementGuaranteed);
    assert!(cfg.destroyed_cities);
    assert!(!cfg.is_live_volkare_camp_city_replacement());

    let mut state = create_multiplayer_game(
        99,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        cfg,
        SCENARIO_LOST_RELIC_COOP_4P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.map.hexes.clear();
    state
        .map
        .hexes
        .insert(HexCoord::new(0, 0).key(), make_hex(HexCoord::new(0, 0), Terrain::Plains, None));
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[0].move_points = 10;
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = vec![TileId::CoreVolkare];
    let target = find_empty_explore_target(&state, HexCoord::new(0, 0));
    assert_eq!(
        execute_explore(&mut state, 0, target).unwrap(),
        TileId::CoreVolkare
    );
    assert!(state.volkare_camp.is_none());
    assert!(state.volkare.is_none());

    // Ruined camp move cost across interior wall remains 2 (no wall surcharge on destroyed city).
    let sw = target.neighbor(HexDirection::SW);
    state.current_player_index = 0;
    state.players[0].pending = Default::default();
    state.players[0].flags = PlayerFlags::empty();
    state.players[0].position = Some(sw);
    state.players[0].move_points = 5;
    let undo = UndoStack::new();
    assert_eq!(move_cost_for(&state, &undo, target), Some(2));
}
