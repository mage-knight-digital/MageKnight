use super::*;
use crate::end_turn::count_adjacent_site_hand_bonus;
use crate::faction_scenarios::{
    all_graveyards_sealed_and_leader_defeated, apply_faction_tile_reveal_rules,
    check_faction_leader_scenario_end,
};
use crate::movement::{
    draw_enemies_on_tile, execute_explore_with_params, get_effective_site_type, rotated_world_coord,
};
use crate::scoring::calculate_final_scores;
use crate::setup::{create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles};
use mk_data::enemies::{get_enemy, ENEMY_PROWLERS};
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::offers::COMPETITIVE_SPELL_IDS;
use mk_data::scenarios::{
    realm_of_the_dead_comp_2p, realm_of_the_dead_comp_3p, realm_of_the_dead_comp_4p,
    realm_of_the_dead_coop_2p, realm_of_the_dead_coop_3p, realm_of_the_dead_coop_4p,
    realm_of_the_dead_solo, SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
    SCENARIO_REALM_OF_THE_DEAD_COMP_3P, SCENARIO_REALM_OF_THE_DEAD_COMP_4P,
    SCENARIO_REALM_OF_THE_DEAD_COOP_2P, SCENARIO_REALM_OF_THE_DEAD_COOP_3P,
    SCENARIO_REALM_OF_THE_DEAD_COOP_4P, SCENARIO_REALM_OF_THE_DEAD_SOLO,
};
use mk_data::tiles::{get_tile_hexes, is_city_tile};
use mk_types::hex::HexCoord;
use mk_types::legal_action::ManaSourceInfo;
use mk_types::scoring::{
    AchievementMode, BaseScoreMode, ScoringModuleType, OBJECTIVE_GRAVEYARDS_SEALED,
    TITLE_GREATEST_ENEMY,
};

const COUNTRYSIDE_TILES: &[TileId] = &[
    TileId::Countryside1,
    TileId::Countryside2,
    TileId::Countryside3,
    TileId::Countryside4,
    TileId::Countryside5,
    TileId::Countryside6,
    TileId::Countryside7,
    TileId::Countryside8,
    TileId::Countryside9,
    TileId::Countryside10,
    TileId::Countryside11,
    TileId::Countryside12,
    TileId::Countryside13,
    TileId::Countryside14,
];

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

fn reveal_tile_at(
    state: &mut GameState,
    tile_id: TileId,
    center: HexCoord,
    rotation: u8,
    revealed_by: Option<&PlayerId>,
) {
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
        revealed_by: revealed_by.cloned(),
    });
    if let Some(slot) = state.map.tile_slots.get_mut(&center.key()) {
        slot.filled = true;
    }
    draw_enemies_on_tile(state, tile_id, center, tile_hexes, rotation, revealed_by);
    apply_faction_tile_reveal_rules(state, tile_id, center, tile_hexes, rotation);
}

fn glade_world_coord(tile_id: TileId, center: HexCoord, rotation: u8) -> HexCoord {
    let hexes = get_tile_hexes(tile_id).expect("tile hexes");
    let glade = hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::MagicalGlade))
        .expect("glade hex on tile");
    rotated_world_coord(center, glade.local, rotation)
}

fn city_world_coord(tile_id: TileId, center: HexCoord, rotation: u8) -> HexCoord {
    let hexes = get_tile_hexes(tile_id).expect("tile hexes");
    let city = hexes
        .iter()
        .find(|h| h.site_type == Some(SiteType::City))
        .expect("city hex on tile");
    rotated_world_coord(center, city.local, rotation)
}

fn add_dummy_source_die(state: &mut GameState, id: &str, color: ManaColor, is_depleted: bool) {
    state.source.dice.push(SourceDie {
        id: mk_types::ids::SourceDieId::from(id),
        color,
        is_depleted,
        taken_by_player_id: None,
    });
}

#[test]
fn realm_of_the_dead_all_seven_variants_setup_and_blitz_persistence() {
    let comp_cases = [
        (
            2,
            vec![Hero::Arythea, Hero::Tovak],
            realm_of_the_dead_comp_2p(),
            SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
            5,
            2,
            2,
            MapShape::Wedge,
            5u8,
            TacticRemovalMode::RemoveTwo,
        ),
        (
            3,
            vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            realm_of_the_dead_comp_3p(),
            SCENARIO_REALM_OF_THE_DEAD_COMP_3P,
            7,
            3,
            3,
            MapShape::Wedge,
            6u8,
            TacticRemovalMode::RemoveOne,
        ),
        (
            4,
            vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            realm_of_the_dead_comp_4p(),
            SCENARIO_REALM_OF_THE_DEAD_COMP_4P,
            9,
            4,
            4,
            MapShape::Open4,
            7u8,
            TacticRemovalMode::None,
        ),
    ];

    for (count, heroes, cfg, id, cs, glades, core, shape, leader_lvl, removal) in comp_cases {
        let state = create_multiplayer_game(10 + count, &heroes, cfg, id);
        assert_eq!(state.scenario_config.map_shape, shape);
        assert_eq!(state.scenario_config.total_rounds, 4);
        assert_eq!(state.scenario_config.starting_fame, 1);
        assert_eq!(state.scenario_config.fame_per_level_crossed, 1);
        assert_eq!(state.scenario_config.starting_reputation, 2);
        assert_eq!(state.scenario_config.extra_source_dice, 1);
        assert_eq!(state.scenario_config.extra_unit_offer_slots, 1);
        assert!(state.scenario_config.pursuit_variant);
        assert_eq!(state.scenario_config.tactic_removal_mode, removal);
        assert_eq!(state.map.tile_deck.countryside.len(), cs);
        assert_eq!(count_countryside_glades(&state.map.tile_deck.countryside), glades);
        let cities: Vec<TileId> = state
            .map
            .tile_deck
            .core
            .iter()
            .copied()
            .filter(|&t| is_city_tile(t))
            .collect();
        assert_eq!(cities.len(), 2);
        assert!(cities.contains(&TileId::Core6BlueCity));
        assert!(cities.contains(&TileId::Core5GreenCity));
        assert_eq!(state.map.tile_deck.core.len(), core + 2);
        assert_eq!(state.faction_leaders[&Faction::DarkCrusaders].initial_level, leader_lvl);
        assert!(state.dummy_player.is_none());
        assert!(state.enemy_tokens.is_faction_sorted());
        assert_eq!(state.source.dice.len() as u32, count + 2 + 1);
        assert_eq!(state.offers.units.len() as u32, count + 2 + 1);
        assert!(!state.scenario_config.remove_competitive_spells);
        assert!(!state.scenario_config.remove_interactive_skills);
    }

    let coop_cases = [
        (
            2,
            vec![Hero::Arythea, Hero::Tovak],
            realm_of_the_dead_coop_2p(),
            SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
            6,
            3,
            2,
            8u8,
        ),
        (
            3,
            vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            realm_of_the_dead_coop_3p(),
            SCENARIO_REALM_OF_THE_DEAD_COOP_3P,
            8,
            4,
            3,
            10u8,
        ),
        (
            4,
            vec![Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            realm_of_the_dead_coop_4p(),
            SCENARIO_REALM_OF_THE_DEAD_COOP_4P,
            10,
            5,
            4,
            12u8,
        ),
    ];

    for (count, heroes, cfg, id, cs, glades, core, leader_lvl) in coop_cases {
        let state = create_multiplayer_game(20 + count, &heroes, cfg, id);
        assert_eq!(state.scenario_config.map_shape, MapShape::Open5);
        assert_eq!(state.map.tile_deck.countryside.len(), cs);
        assert_eq!(count_countryside_glades(&state.map.tile_deck.countryside), glades);
        assert_eq!(state.map.tile_deck.core.len(), core + 2);
        assert_eq!(state.faction_leaders[&Faction::DarkCrusaders].initial_level, leader_lvl);
        assert!(state.dummy_player.is_some());
        assert_eq!(state.scenario_config.dummy_tactic_order, DummyTacticOrder::BeforeHumans);
        let expected_removal = if count == 4 {
            TacticRemovalMode::None
        } else {
            TacticRemovalMode::VoteOne
        };
        assert_eq!(state.scenario_config.tactic_removal_mode, expected_removal);
        assert!(state.scenario_config.remove_competitive_spells);
        assert!(!state.scenario_config.remove_interactive_skills);
        for spell_id in COMPETITIVE_SPELL_IDS {
            assert!(!state.decks.spell_deck.iter().any(|c| c.as_str() == spell_id));
            assert!(!state.offers.spells.iter().any(|c| c.as_str() == spell_id));
        }
        assert_eq!(state.source.dice.len() as u32, count + 2 + 1);
        assert_eq!(state.offers.units.len() as u32, count + 2 + 1);
    }

    let solo = create_solo_game_with_scenario(
        33,
        Hero::Arythea,
        realm_of_the_dead_solo(),
        SCENARIO_REALM_OF_THE_DEAD_SOLO,
    );
    assert_eq!(solo.scenario_config.map_shape, MapShape::Wedge);
    assert_eq!(solo.map.tile_deck.countryside.len(), 5);
    assert_eq!(count_countryside_glades(&solo.map.tile_deck.countryside), 2);
    assert_eq!(solo.map.tile_deck.core.len(), 1 + 2);
    assert_eq!(solo.faction_leaders[&Faction::DarkCrusaders].initial_level, 4);
    assert!(solo.dummy_player.is_some());
    assert_eq!(solo.scenario_config.dummy_tactic_order, DummyTacticOrder::AfterHumans);
    assert_eq!(solo.scenario_config.tactic_removal_mode, TacticRemovalMode::AllUsed);
    assert!(solo.scenario_config.pursuit_variant);
    assert_eq!(solo.source.dice.len(), 1 + 2 + 1);
    assert_eq!(solo.offers.units.len(), 1 + 2 + 1);
    assert!(solo.scenario_config.remove_competitive_spells);
    assert!(!solo.scenario_config.remove_interactive_skills);
}

#[test]
fn progressive_face_down_graveyards_deficit_fallback_and_green_city_glade() {
    let mut state = create_multiplayer_game(
        42,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        realm_of_the_dead_coop_4p(),
        SCENARIO_REALM_OF_THE_DEAD_COOP_4P,
    );
    state.round_phase = RoundPhase::PlayerTurns;

    // Pick 5 countryside tiles that contain a Magical Glade.
    let glade_tiles: Vec<TileId> = COUNTRYSIDE_TILES
        .iter()
        .copied()
        .filter(|&id| {
            get_tile_hexes(id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
        })
        .take(5)
        .collect();
    assert_eq!(glade_tiles.len(), 5);

    let expected_specs: [(Vec<EnemyColor>, SiteReward); 5] = [
        (vec![EnemyColor::Green, EnemyColor::Green], SiteReward::AdvancedAction { count: 1 }),
        (vec![EnemyColor::Green, EnemyColor::Brown], SiteReward::Spell { count: 1 }),
        (vec![EnemyColor::Red], SiteReward::Unit),
        (vec![EnemyColor::Green, EnemyColor::Red], SiteReward::Artifact { count: 1 }),
        (
            vec![EnemyColor::Brown, EnemyColor::Red],
            SiteReward::Compound {
                rewards: vec![
                    SiteReward::Artifact { count: 1 },
                    SiteReward::AdvancedAction { count: 1 },
                ],
            },
        ),
    ];

    for (idx, (&tile_id, (expected_colors, expected_reward))) in
        glade_tiles.iter().zip(expected_specs.iter()).enumerate()
    {
        let center = HexCoord::new((idx as i32) * 5, 0);
        reveal_tile_at(&mut state, tile_id, center, 0, None);
        let coord = glade_world_coord(tile_id, center, 0);
        let key = coord.key();
        assert_eq!(get_effective_site_type(&state, coord), Some(SiteType::Graveyard));
        let lib = &state.map.liberation_sites[&key];
        assert!(lib.requires_sealing);
        assert!(lib.sealed_by.is_none());
        assert!(!lib.shield_on_liberate);
        assert_eq!(lib.reputation_bonus, 0);
        assert_eq!(lib.reward.as_ref(), Some(expected_reward));

        let hex = &state.map.hexes[&key];
        let colors: Vec<EnemyColor> = hex.enemies.iter().map(|e| e.color).collect();
        assert_eq!(&colors, expected_colors, "graveyard #{idx}");
        for enemy in &hex.enemies {
            assert!(!enemy.is_revealed, "graveyard #{idx} guards must start face-down");
            let eid = enemy_id_from_token(&enemy.token_id);
            let def = get_enemy(&eid).expect("enemy def");
            assert_eq!(def.faction, Some(Faction::DarkCrusaders));
        }
    }

    // Core5GreenCity: Friendly City (+1 hand limit, no owner, shields for all humans) & NW glade untouched.
    let green_center = HexCoord::new(0, 10);
    reveal_tile_at(&mut state, TileId::Core5GreenCity, green_center, 0, None);
    let green_city_coord = city_world_coord(TileId::Core5GreenCity, green_center, 0);
    let green_glade_coord = glade_world_coord(TileId::Core5GreenCity, green_center, 0);
    assert_eq!(
        get_effective_site_type(&state, green_glade_coord),
        Some(SiteType::MagicalGlade),
        "Core5GreenCity NW glade must stay a normal MagicalGlade"
    );
    assert!(!state.map.liberation_sites.contains_key(&green_glade_coord.key()));
    let green_hex = &state.map.hexes[&green_city_coord.key()];
    assert!(green_hex.site.as_ref().unwrap().is_conquered);
    assert!(green_hex.site.as_ref().unwrap().owner.is_none());
    assert_eq!(green_hex.shield_tokens.len(), 4);
    state.players[0].position = Some(green_city_coord);
    assert_eq!(count_adjacent_site_hand_bonus(&state, 0), 1);

    // Core6BlueCity: Necropolis overlay + Dark Crusaders leader stronghold.
    let blue_center = HexCoord::new(10, 10);
    reveal_tile_at(&mut state, TileId::Core6BlueCity, blue_center, 0, None);
    let blue_city_coord = city_world_coord(TileId::Core6BlueCity, blue_center, 0);
    assert_eq!(get_effective_site_type(&state, blue_city_coord), Some(SiteType::Necropolis));
    assert_eq!(state.faction_leaders[&Faction::DarkCrusaders].position, Some(blue_city_coord));
    let blue_lib = &state.map.liberation_sites[&blue_city_coord.key()];
    assert!(!blue_lib.requires_sealing);
    assert!(!blue_lib.shield_on_liberate);
    assert_eq!(blue_lib.reputation_bonus, 0);
    assert!(blue_lib.reward.is_none());

    // Exhaust Dark Crusaders & regular Green/Brown/Red piles -> deficit recorded with faction: None, is_revealed: false.
    let empty_center = HexCoord::new(20, 10);
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.green_discard.clear();
    state.enemy_tokens.brown_draw.clear();
    state.enemy_tokens.brown_discard.clear();
    state.enemy_tokens.red_draw.clear();
    state.enemy_tokens.red_discard.clear();
    if let Some(f) = state.enemy_tokens.faction_piles.get_mut(&Faction::DarkCrusaders) {
        f.green_draw.clear();
        f.green_discard.clear();
        f.brown_draw.clear();
        f.brown_discard.clear();
        f.red_draw.clear();
        f.red_discard.clear();
    }
    let deficit_tile = glade_tiles[0];
    reveal_tile_at(&mut state, deficit_tile, empty_center, 0, None);
    let deficit_coord = glade_world_coord(deficit_tile, empty_center, 0);
    let deficit_lib = &state.map.liberation_sites[&deficit_coord.key()];
    assert!(!deficit_lib.pending_spawns.is_empty());
    assert!(deficit_lib
        .pending_spawns
        .iter()
        .all(|s| s.faction.is_none() && !s.is_revealed));
}

#[test]
fn realm_of_the_dead_explorer_only_dark_crusaders_pursuit() {
    let mut state = create_multiplayer_game(
        77,
        &[Hero::Arythea, Hero::Tovak],
        realm_of_the_dead_comp_2p(),
        SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
    );
    place_initial_tiles(&mut state);
    assert!(
        state
            .map
            .hexes
            .values()
            .any(|h| !h.rampaging_enemies.is_empty()),
        "initial setup tiles must include rampaging enemies to avoid a vacuous check"
    );
    assert!(
        state.pursuing_enemies.is_empty(),
        "setup tiles must keep rampagers stationary (revealed_by = None)"
    );

    // Put a countryside tile with rampaging enemies on top of the deck and explore it.
    let rampaging_tile = COUNTRYSIDE_TILES
        .iter()
        .copied()
        .find(|&id| {
            get_tile_hexes(id)
                .is_some_and(|hexes| hexes.iter().any(|h| !h.rampaging.is_empty()))
        })
        .expect("countryside tile with rampaging");
    state.map.tile_deck.countryside.insert(0, rampaging_tile);
    state.round_phase = RoundPhase::PlayerTurns;
    let p0_id = state.players[0].id.clone();
    state.players[0].move_points = 10;
    let (edge_hex, target_slot) = state
        .map
        .hexes
        .values()
        .find_map(|h| {
            crate::legal_actions::explore::eligible_explore_slots(&state, h.coord, false, 1)
                .into_iter()
                .next()
                .map(|slot| (h.coord, slot))
        })
        .expect("eligible explore slot adjacent to map");
    state.players[0].position = Some(edge_hex);
    execute_explore_with_params(&mut state, 0, target_slot, None, 3, 2).unwrap();
    assert!(
        !state.pursuing_enemies.is_empty(),
        "explored rampaging tile must spawn Dark Crusaders pursuers"
    );
    for pursuer in &state.pursuing_enemies {
        assert_eq!(pursuer.target_player_id, p0_id);
        let def = get_enemy(pursuer.enemy_id.as_str()).expect("pursuer def");
        assert_eq!(def.faction, Some(Faction::DarkCrusaders));
    }
}

#[test]
fn seal_graveyard_night_mana_rep_minus_7_sole_hero_non_action_and_undo() {
    let mut state = create_multiplayer_game(
        51,
        &[Hero::Arythea, Hero::Tovak],
        realm_of_the_dead_comp_2p(),
        SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    state.time_of_day = TimeOfDay::Day;

    let tile_id = COUNTRYSIDE_TILES
        .iter()
        .copied()
        .find(|&id| {
            get_tile_hexes(id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
        })
        .expect("glade tile");
    let center = HexCoord::new(5, 0);
    reveal_tile_at(&mut state, tile_id, center, 0, None);
    let gy_coord = glade_world_coord(tile_id, center, 0);
    let gy_key = gy_coord.key();

    // Mark graveyard liberated (unsealed).
    {
        let lib = state.map.liberation_sites.get_mut(&gy_key).unwrap();
        lib.is_liberated = true;
        let hex = state.map.hexes.get_mut(&gy_key).unwrap();
        hex.enemies.clear();
        hex.site.as_mut().unwrap().is_conquered = true;
    }

    // Check client_state projection before sealing.
    let p0_id = state.players[0].id.clone();
    let client_unsealed = crate::client_state::to_client_state(&state, &p0_id);
    assert_eq!(client_unsealed.map.hexes[&gy_key].site.as_ref().unwrap().is_sealed, Some(false));

    state.players[0].position = Some(gy_coord);
    state.players[0].reputation = -7;
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    state.players[0].pure_mana = vec![
        ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
        ManaToken {
            color: ManaColor::Black,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        },
    ];
    state.source.dice.clear();
    add_dummy_source_die(&mut state, "die_gold", ManaColor::Gold, false);
    add_dummy_source_die(&mut state, "die_black", ManaColor::Black, false);

    // Blocked while another hero shares the hex.
    state.players[1].position = Some(gy_coord);
    let mut undo = UndoStack::new();
    let shared_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        !shared_actions
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::SealGraveyard { .. })),
        "must not enumerate SealGraveyard when another hero is on the hex"
    );
    state.players[1].position = Some(HexCoord::new(0, 0));

    // Blocked when KNOCKED_OUT.
    state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
    let ko_actions = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!ko_actions
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::SealGraveyard { .. })));
    state.players[0].flags.remove(PlayerFlags::KNOCKED_OUT);

    // Clear HAS_TAKEN_ACTION_THIS_TURN to verify sealing is a non-action; check Night mana rules during Day.
    state.players[0].flags.remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let seal_colors: Vec<(ManaSourceType, ManaColor)> = legal
        .actions
        .iter()
        .filter_map(|a| match a {
            LegalAction::SealGraveyard { mana_source } => {
                Some((mana_source.source_type, mana_source.color))
            }
            _ => None,
        })
        .collect();
    assert!(!seal_colors.iter().any(|(_, c)| *c == ManaColor::Gold), "Gold blocked on Graveyard");
    assert!(seal_colors.contains(&(ManaSourceType::Token, ManaColor::Black)));
    assert!(seal_colors.contains(&(ManaSourceType::Die, ManaColor::Black)));

    // Execute SealGraveyard with Black token while at Rep -7 and ensure no pursuit triggers and Undo works.
    let black_action = LegalAction::SealGraveyard {
        mana_source: ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Black,
            die_id: None,
        },
    };
    state.pursuing_enemies.push(PursuingEnemy {
        id: 99,
        token_id: EnemyTokenId::from(format!("{ENEMY_PROWLERS}_1")),
        enemy_id: mk_types::ids::EnemyId::from(ENEMY_PROWLERS),
        color: EnemyColor::Green,
        target_player_id: state.players[0].id.clone(),
        coord: HexCoord::new(5, 1),
        is_flipped: false,
        rampaging_type: Some(RampagingEnemyType::OrcMarauder),
        from_setup_tile: false,
    });

    apply_legal_action(&mut state, &mut undo, 0, &black_action, legal.epoch).unwrap();
    assert_eq!(state.map.liberation_sites[&gy_key].sealed_by, Some(state.players[0].id.clone()));
    assert_eq!(
        state.map.hexes[&gy_key].site.as_ref().unwrap().owner,
        Some(state.players[0].id.clone())
    );
    assert_eq!(state.map.hexes[&gy_key].shield_tokens, vec![state.players[0].id.clone()]);
    assert_eq!(state.players[0].reputation, -6);
    assert!(!state.players[0].flags.contains(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN));
    assert!(!state.players[0].flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    assert!(state.combat.is_none(), "SealGraveyard must not trigger Pursuit");
    let client_sealed = crate::client_state::to_client_state(&state, &p0_id);
    assert_eq!(client_sealed.map.hexes[&gy_key].site.as_ref().unwrap().is_sealed, Some(true));

    // Also verify sealing works when HAS_TAKEN_ACTION_THIS_TURN is already set after undo.
    let undo_epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, undo_epoch).unwrap();
    assert!(state.map.liberation_sites[&gy_key].sealed_by.is_none());
    assert_eq!(state.players[0].reputation, -7);
    assert!(state.players[0].pure_mana.iter().any(|t| t.color == ManaColor::Black));

    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    let post_action_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(post_action_legal.actions.contains(&black_action));
}

#[test]
fn end_trigger_guards_unrevealed_glades_and_handles_both_orders_and_scoring() {
    // 1. Competitive 4p: 4 graveyards expected; sealing 2 revealed + defeating leader does NOT end game.
    let mut comp = create_multiplayer_game(
        90,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        realm_of_the_dead_comp_4p(),
        SCENARIO_REALM_OF_THE_DEAD_COMP_4P,
    );
    let glade_tile = COUNTRYSIDE_TILES
        .iter()
        .copied()
        .find(|&id| {
            get_tile_hexes(id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
        })
        .unwrap();
    let gy0 = {
        let c = HexCoord::new(5, 0);
        reveal_tile_at(&mut comp, glade_tile, c, 0, None);
        glade_world_coord(glade_tile, c, 0)
    };
    let gy1 = {
        let c = HexCoord::new(10, 0);
        reveal_tile_at(&mut comp, glade_tile, c, 0, None);
        glade_world_coord(glade_tile, c, 0)
    };
    let green_city = {
        let c = HexCoord::new(0, 10);
        reveal_tile_at(&mut comp, TileId::Core5GreenCity, c, 0, None);
        city_world_coord(TileId::Core5GreenCity, c, 0)
    };

    comp.map.liberation_sites.get_mut(&gy0.key()).unwrap().is_liberated = true;
    comp.map.liberation_sites.get_mut(&gy0.key()).unwrap().sealed_by = Some(comp.players[0].id.clone());
    comp.map.hexes.get_mut(&gy0.key()).unwrap().shield_tokens = vec![comp.players[0].id.clone(), comp.players[0].id.clone()];
    comp.map.liberation_sites.get_mut(&gy1.key()).unwrap().is_liberated = true;
    comp.map.liberation_sites.get_mut(&gy1.key()).unwrap().sealed_by = Some(comp.players[1].id.clone());
    comp.map.hexes.get_mut(&gy1.key()).unwrap().shield_tokens = vec![comp.players[1].id.clone()];
    // Friendly Green City shield must be excluded from Greatest Enemy scoring.
    assert_eq!(comp.map.hexes[&green_city.key()].shield_tokens.len(), 4);

    {
        let leader = comp.faction_leaders.get_mut(&Faction::DarkCrusaders).unwrap();
        leader.defeated = true;
        // Tie total tokens: p0 has 2 gy + 1 lvl1 = 3; p1 has 1 gy + 2 (lvl6, lvl5) = 3 -> p1 wins via lvl6 > lvl1.
        leader.marked_levels.insert(1, comp.players[0].id.clone());
        leader.marked_levels.insert(5, comp.players[1].id.clone());
        leader.marked_levels.insert(6, comp.players[1].id.clone());
    }
    assert!(!all_graveyards_sealed_and_leader_defeated(&comp));
    check_faction_leader_scenario_end(&mut comp);
    assert!(!comp.scenario_end_triggered);

    let comp_scores = calculate_final_scores(&comp);
    let p0_mod = comp_scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Faction)
        .unwrap();
    let p1_mod = comp_scores.player_results[1]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Faction)
        .unwrap();
    assert_eq!(p0_mod.points, 0);
    assert_eq!(p1_mod.points, 5);
    assert_eq!(p1_mod.title.as_ref().unwrap().name, TITLE_GREATEST_ENEMY);

    // 2. Cooperative 2p: seal all 3 first, then defeat leader triggers final turns; Round 2 victory scoring.
    let mut coop = create_multiplayer_game(
        95,
        &[Hero::Arythea, Hero::Tovak],
        realm_of_the_dead_coop_2p(),
        SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
    );
    coop.round = 2;
    for i in 0..3 {
        let c = HexCoord::new(5 * (i + 1), 0);
        reveal_tile_at(&mut coop, glade_tile, c, 0, None);
        let gy = glade_world_coord(glade_tile, c, 0);
        let lib = coop.map.liberation_sites.get_mut(&gy.key()).unwrap();
        lib.is_liberated = true;
        lib.sealed_by = Some(coop.players[0].id.clone());
    }
    check_faction_leader_scenario_end(&mut coop);
    assert!(!coop.scenario_end_triggered, "leader still alive");
    {
        let leader = coop.faction_leaders.get_mut(&Faction::DarkCrusaders).unwrap();
        leader.defeated = true;
        leader.marked_levels.insert(8, coop.players[0].id.clone());
        leader.marked_levels.insert(7, coop.players[1].id.clone());
    }
    check_faction_leader_scenario_end(&mut coop);
    assert!(coop.scenario_end_triggered);
    assert_eq!(coop.final_turns_remaining, Some(3));

    let coop_scores = calculate_final_scores(&coop);
    assert_eq!(coop_scores.objective_completed, Some(true));
    assert_eq!(coop_scores.config.base_score_mode, BaseScoreMode::LowestFame);
    assert_eq!(coop_scores.config.achievements.mode, AchievementMode::CoopBestOnly);
    let obj_mod = coop_scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    // 3 * 5 (graveyards) + 10 (leader) + 20 (all players shield) + 10 (all_objectives_completed_bonus) = 55
    assert_eq!(obj_mod.points, 55);
    let time_mod = coop_scores.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    let dummy_len = coop.dummy_player.as_ref().unwrap().deck.len() as i32;
    assert_eq!(time_mod.points, 2 * 30 + dummy_len + 5);

    // 3. Solo: defeat leader first, then seal last graveyard; partial completion fails with 0 bonus & 0 time efficiency.
    let mut solo = create_solo_game_with_scenario(
        99,
        Hero::Arythea,
        realm_of_the_dead_solo(),
        SCENARIO_REALM_OF_THE_DEAD_SOLO,
    );
    solo.round = 4;
    let gy_a = {
        let c = HexCoord::new(5, 0);
        reveal_tile_at(&mut solo, glade_tile, c, 0, None);
        glade_world_coord(glade_tile, c, 0)
    };
    let gy_b = {
        let c = HexCoord::new(10, 0);
        reveal_tile_at(&mut solo, glade_tile, c, 0, None);
        glade_world_coord(glade_tile, c, 0)
    };
    solo.map.liberation_sites.get_mut(&gy_a.key()).unwrap().is_liberated = true;
    solo.map.liberation_sites.get_mut(&gy_a.key()).unwrap().sealed_by = Some(solo.players[0].id.clone());
    solo.map.liberation_sites.get_mut(&gy_b.key()).unwrap().is_liberated = true;
    solo.faction_leaders.get_mut(&Faction::DarkCrusaders).unwrap().defeated = true;

    let partial = calculate_final_scores(&solo);
    assert_eq!(partial.objective_completed, Some(false));
    let partial_obj = partial.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
        .unwrap();
    assert_eq!(partial_obj.points, 5 + 10, "no all_objectives_completed_bonus on partial");
    let partial_time = partial.player_results[0]
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .unwrap();
    assert_eq!(partial_time.points, 0);

    // Finalize solo failure via real end_turn on Round 4 -> winning_player_id is None.
    let mut failed_solo = solo.clone();
    failed_solo.round_phase = RoundPhase::PlayerTurns;
    failed_solo.end_of_round_announced_by = Some(failed_solo.players[0].id.clone());
    failed_solo.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let end_res = crate::end_turn::end_turn(&mut failed_solo, 0).unwrap();
    assert!(matches!(end_res, crate::end_turn::EndTurnResult::GameEnded));
    assert!(failed_solo.winning_player_id.is_none());

    // Seal second graveyard -> objective completes & triggers final turns.
    solo.map.liberation_sites.get_mut(&gy_b.key()).unwrap().sealed_by = Some(solo.players[0].id.clone());
    check_faction_leader_scenario_end(&mut solo);
    assert!(solo.scenario_end_triggered);
    assert_eq!(solo.final_turns_remaining, Some(2));
    assert_eq!(
        solo.scenario_config
            .scoring_config
            .as_ref()
            .unwrap()
            .modules
            .iter()
            .find_map(|m| match m {
                mk_types::scoring::ScoringModuleConfig::ObjectiveCompletion(c) => {
                    Some(c.objectives[0].id.as_str())
                }
                _ => None,
            }),
        Some(OBJECTIVE_GRAVEYARDS_SEALED)
    );
}

#[test]
fn seal_graveyard_rejections_die_crystal_rep_clamp_and_final_seal_trigger() {
    let mut state = create_multiplayer_game(
        101,
        &[Hero::Arythea, Hero::Tovak],
        realm_of_the_dead_comp_2p(),
        SCENARIO_REALM_OF_THE_DEAD_COMP_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let glade_tile = COUNTRYSIDE_TILES
        .iter()
        .copied()
        .find(|&id| {
            get_tile_hexes(id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
        })
        .unwrap();
    let gy_center = HexCoord::new(5, 0);
    reveal_tile_at(&mut state, glade_tile, gy_center, 0, None);
    let gy_coord = glade_world_coord(glade_tile, gy_center, 0);
    let gy_key = gy_coord.key();

    state.players[0].position = Some(gy_coord);
    state.players[1].position = Some(HexCoord::new(0, 0));
    state.players[0].reputation = 7;
    state.players[0].crystals.green = 1;
    state.players[0].pure_mana = vec![ManaToken {
        color: ManaColor::Gold,
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    }];
    state.source.dice.clear();
    add_dummy_source_die(&mut state, "die_black_day", ManaColor::Black, true);

    let mut undo = UndoStack::new();
    let token_gold = LegalAction::SealGraveyard {
        mana_source: ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Gold,
            die_id: None,
        },
    };
    let crystal_green = LegalAction::SealGraveyard {
        mana_source: ManaSourceInfo {
            source_type: ManaSourceType::Crystal,
            color: ManaColor::Green,
            die_id: None,
        },
    };
    let die_black = LegalAction::SealGraveyard {
        mana_source: ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Black,
            die_id: Some("die_black_day".to_string()),
        },
    };

    // Unliberated Graveyard rejects sealing directly.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).is_err());

    // Complete liberation via real helper: !shield_on_liberate keeps owner None & no shield.
    state.map.hexes.get_mut(&gy_key).unwrap().enemies.clear();
    crate::liberation::complete_liberation(&mut state, 0, gy_coord);
    state.players[0].pending.active = None;
    state.players[0].pending.deferred.clear();
    assert!(state.map.liberation_sites[&gy_key].is_liberated);
    assert!(state.map.hexes[&gy_key].site.as_ref().unwrap().owner.is_none());
    assert!(state.map.hexes[&gy_key].shield_tokens.is_empty());

    // Rejections on liberated Graveyard: Gold token (Night rules), combat, resting, KO, shared hex.
    assert!(apply_legal_action(&mut state, &mut undo, 0, &token_gold, epoch).is_err());
    state.combat = Some(Box::new(mk_types::state::CombatState::default()));
    assert!(apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).is_err());
    state.combat = None;
    state.players[0].flags.insert(PlayerFlags::IS_RESTING);
    assert!(apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).is_err());
    state.players[0].flags.remove(PlayerFlags::IS_RESTING);
    state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
    assert!(apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).is_err());
    state.players[0].flags.remove(PlayerFlags::KNOCKED_OUT);
    state.players[1].position = Some(gy_coord);
    assert!(apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).is_err());
    state.players[1].position = Some(HexCoord::new(0, 0));

    // Depleted Black die during Day seals cleanly even after HAS_TAKEN_ACTION_THIS_TURN, clamping rep at +7.
    state.players[0].flags.insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    apply_legal_action(&mut state, &mut undo, 0, &die_black, epoch).unwrap();
    assert_eq!(state.map.liberation_sites[&gy_key].sealed_by, Some(state.players[0].id.clone()));
    assert_eq!(state.players[0].reputation, 7);
    assert!(state.source.dice.iter().any(|d| {
        d.id.as_str() == "die_black_day" && d.taken_by_player_id == Some(state.players[0].id.clone())
    }));

    // Already-sealed Graveyard rejects sealing directly.
    let epoch = state.action_epoch;
    assert!(apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).is_err());

    // Second Graveyard sealed with Crystal after leader defeated triggers scenario end via apply_legal_action.
    let gy2_center = HexCoord::new(10, 0);
    reveal_tile_at(&mut state, glade_tile, gy2_center, 0, None);
    let gy2_coord = glade_world_coord(glade_tile, gy2_center, 0);
    state.map.hexes.get_mut(&gy2_coord.key()).unwrap().enemies.clear();
    crate::liberation::complete_liberation(&mut state, 0, gy2_coord);
    state.players[0].pending.active = None;
    state.players[0].pending.deferred.clear();
    state.faction_leaders.get_mut(&Faction::DarkCrusaders).unwrap().defeated = true;
    state.players[0].position = Some(gy2_coord);
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &crystal_green, epoch).unwrap();
    assert_eq!(state.players[0].crystals.green, 0);
    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(3));
}

#[test]
fn partial_graveyard_deficit_and_coop_defeat() {
    // Partial draw on 1st Graveyard (1 of 2 Green tokens available) leaves 1 neutral pending spawn.
    let mut state = create_multiplayer_game(
        111,
        &[Hero::Arythea, Hero::Tovak],
        realm_of_the_dead_coop_2p(),
        SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let glade_tile = COUNTRYSIDE_TILES
        .iter()
        .copied()
        .find(|&id| {
            get_tile_hexes(id)
                .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
        })
        .unwrap();
    let orc_count = get_tile_hexes(glade_tile)
        .unwrap()
        .iter()
        .flat_map(|h| h.rampaging.iter())
        .filter(|&&r| r == RampagingEnemyType::OrcMarauder)
        .count();
    let keep: Vec<_> = state
        .enemy_tokens
        .green_draw
        .drain(..orc_count + 1)
        .collect();
    state.enemy_tokens.green_draw.clear();
    state.enemy_tokens.green_discard.clear();
    if let Some(f) = state.enemy_tokens.faction_piles.get_mut(&Faction::DarkCrusaders) {
        f.green_draw.clear();
        f.green_discard.clear();
    }
    state.enemy_tokens.green_draw = keep;
    let gy_center = HexCoord::new(5, 0);
    reveal_tile_at(&mut state, glade_tile, gy_center, 0, None);
    let gy_coord = glade_world_coord(glade_tile, gy_center, 0);
    assert_eq!(state.map.hexes[&gy_coord.key()].enemies.len(), 1);
    assert_eq!(state.map.liberation_sites[&gy_coord.key()].pending_spawns.len(), 1);
    assert_eq!(state.map.liberation_sites[&gy_coord.key()].pending_spawns[0].count, 1);

    // Cooperative defeat at end of Round 4 sets winning_player_id = None.
    let mut coop_end = state;
    coop_end.round = 4;
    coop_end.turn_order = vec![coop_end.players[0].id.clone(), coop_end.players[1].id.clone()];
    coop_end.current_player_index = 0;
    coop_end.end_of_round_announced_by = Some(coop_end.players[0].id.clone());
    coop_end.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    coop_end.players[1].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    let res = crate::end_turn::end_turn(&mut coop_end, 0).unwrap();
    if matches!(res, crate::end_turn::EndTurnResult::NextPlayer { .. }) {
        let res2 = crate::end_turn::end_turn(&mut coop_end, 1).unwrap();
        assert!(matches!(res2, crate::end_turn::EndTurnResult::GameEnded));
    } else {
        assert!(matches!(res, crate::end_turn::EndTurnResult::GameEnded));
    }
    assert!(coop_end.winning_player_id.is_none());
}
