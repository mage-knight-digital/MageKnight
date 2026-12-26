//! Comprehensive behavioral tests for Scenario: Druid Nights (#463).

use super::*;
use crate::setup::create_multiplayer_game;
use mk_data::cards::{CARD_MARCH, CARD_RAGE, CARD_SWIFTNESS};
use mk_data::enemies::get_enemy;
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::scenarios::*;
use mk_data::tiles::{create_tile_deck, get_tile_hexes};
use mk_types::hex::HexCoord;
use mk_types::rng::RngState;
use mk_types::scoring::{AchievementMode, BaseScoreMode, ExpansionId};
use std::collections::BTreeSet;

fn druid_game(scenario_id: &str, player_count: usize, seed: u32) -> GameState {
    let heroes: Vec<Hero> = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas]
        .into_iter()
        .take(player_count)
        .collect();
    let config = get_scenario(scenario_id).expect("druid nights scenario");
    let mut state = create_multiplayer_game(seed, &heroes, config, scenario_id);
    state.round_phase = RoundPhase::PlayerTurns;
    for player in &mut state.players {
        player.selected_tactic = Some(TacticId::from(mk_data::tactics::TACTIC_EARLY_BIRD));
        player.hand = vec![
            CardId::from(CARD_MARCH),
            CardId::from(CARD_RAGE),
            CardId::from(CARD_SWIFTNESS),
        ];
    }
    state
}

fn find_site_hex(state: &GameState, site_type: SiteType) -> HexCoord {
    state
        .map
        .hexes
        .values()
        .find(|h| h.site.as_ref().is_some_and(|s| s.site_type == site_type))
        .expect("site hex should exist on map")
        .coord
}

fn place_site_hex(state: &mut GameState, coord: HexCoord, site_type: SiteType, tile_id: TileId) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id,
            site: Some(Site {
                site_type,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: (site_type == SiteType::City).then_some(BasicManaColor::Green),
                mine_color: (site_type == SiteType::Mine).then_some(BasicManaColor::Green),
                deep_mine_colors: None,
            }),
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn has_glade(tile_id: TileId) -> bool {
    get_tile_hexes(tile_id)
        .is_some_and(|hexes| hexes.iter().any(|h| h.site_type == Some(SiteType::MagicalGlade)))
}

// ---------------------------------------------------------------------------
// 1. Tile deck composition & Open4 / StartingB setup proofs
// ---------------------------------------------------------------------------

#[test]
fn druid_nights_decks_preserve_all_glades_and_fix_green_city() {
    let base_glades = [
        TileId::Countryside1,
        TileId::Countryside2,
        TileId::Countryside5,
        TileId::Countryside7,
        TileId::Countryside8,
    ];
    for (scenario_id, expected_cs, expected_core) in [
        (SCENARIO_DRUID_NIGHTS_2P, 8usize, 1usize),
        (SCENARIO_DRUID_NIGHTS_3P, 9, 2),
        (SCENARIO_DRUID_NIGHTS_4P, 11, 3),
    ] {
        let config = get_scenario(scenario_id).unwrap();
        let mut rng = RngState::new(77);
        let deck = create_tile_deck(&config, &mut rng);

        assert_eq!(deck.countryside.len(), expected_cs, "{scenario_id}");
        for glade in base_glades {
            assert!(
                deck.countryside.contains(&glade),
                "{scenario_id} missing glade tile {glade:?}"
            );
        }
        let non_glade_count = deck.countryside.iter().filter(|&&t| !has_glade(t)).count();
        assert_eq!(non_glade_count, expected_cs - base_glades.len());

        assert_eq!(deck.core.len(), expected_core + 1, "{scenario_id}");
        assert_eq!(
            deck.core.last().copied(),
            Some(TileId::Core5GreenCity),
            "{scenario_id} must place Core5GreenCity as sole city tile"
        );
        assert_eq!(
            deck.core
                .iter()
                .filter(|&&t| mk_data::tiles::is_city_tile(t))
                .count(),
            1
        );
    }

    // With Lost Legion enabled, Countryside13 (6th glade tile) must also be retained.
    let mut ll_config = get_scenario(SCENARIO_DRUID_NIGHTS_2P).unwrap();
    ll_config.enabled_expansions.push(ExpansionId::LostLegion);
    let mut rng = RngState::new(123);
    let ll_deck = create_tile_deck(&ll_config, &mut rng);
    assert_eq!(ll_deck.countryside.len(), 8);
    assert!(ll_deck.countryside.contains(&TileId::Countryside13));
    assert_eq!(ll_deck.countryside.iter().filter(|&&t| has_glade(t)).count(), 6);

    // Epic uses all available countryside and non-city core tiles (+ Core5GreenCity).
    let epic_base = get_scenario(SCENARIO_DRUID_NIGHTS_EPIC_2P).unwrap();
    let mut rng = RngState::new(9);
    let epic_deck = create_tile_deck(&epic_base, &mut rng);
    assert_eq!(epic_deck.countryside.len(), 11);
    assert_eq!(epic_deck.core.len(), 5); // 4 base non-city + Core5GreenCity
    assert_eq!(epic_deck.core.last().copied(), Some(TileId::Core5GreenCity));

    let mut epic_ll = epic_base;
    epic_ll.enabled_expansions.push(ExpansionId::LostLegion);
    let mut rng = RngState::new(9);
    let epic_ll_deck = create_tile_deck(&epic_ll, &mut rng);
    assert_eq!(epic_ll_deck.countryside.len(), 14);
    assert_eq!(epic_ll_deck.core.len(), 7); // 6 LL non-city + Core5GreenCity
}

#[test]
fn druid_nights_4p_uses_open4_starting_b_with_bounded_columns() {
    let state = druid_game(SCENARIO_DRUID_NIGHTS_4P, 4, 42);
    assert_eq!(state.scenario_config.map_shape, MapShape::Open4);
    assert_eq!(state.map.tiles[0].tile_id, TileId::StartingB);
    assert!(!state.map.tile_slots.is_empty());
    let cols: BTreeSet<i32> = state.map.tile_slots.values().map(|s| s.column).collect();
    assert_eq!(cols, BTreeSet::from([-1, 0, 1, 2]));
}

// ---------------------------------------------------------------------------
// 2. Friendly Green City & no-leader invariant
// ---------------------------------------------------------------------------

#[test]
fn druid_nights_green_city_is_friendly_with_no_leader_and_plus_one_hand_limit() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_3P, 3, 42);
    let center = HexCoord::new(3, -1);
    let tile_hexes = get_tile_hexes(TileId::Core5GreenCity).unwrap();
    crate::movement::place_tile_on_map(&mut state.map, TileId::Core5GreenCity, center, tile_hexes, 0);
    crate::movement::register_revealed_cities(
        &mut state,
        TileId::Core5GreenCity,
        center,
        tile_hexes,
        0,
    );
    crate::movement::draw_enemies_on_tile(
        &mut state,
        TileId::Core5GreenCity,
        center,
        tile_hexes,
        0,
        None,
    );
    let city_coord = find_site_hex(&state, SiteType::City);
    let city_hex = state.map.hexes.get(&city_coord.key()).unwrap();
    let city_site = city_hex.site.as_ref().unwrap();

    assert!(city_site.is_conquered);
    assert_eq!(city_site.owner, None);
    assert!(city_hex.enemies.is_empty());
    assert_eq!(
        city_hex.shield_tokens,
        vec![
            PlayerId::from("player_0"),
            PlayerId::from("player_1"),
            PlayerId::from("player_2"),
        ]
    );

    // Stepping into the friendly city never triggers assault.
    for idx in 0..3 {
        assert!(crate::movement::detect_assault(&state, idx, city_coord).is_none());
    }

    // All 3 players get +1 hand limit (never +2 for index-0 tie-break).
    for idx in 0..3 {
        state.players[idx].position = Some(city_coord);
        let bonus = crate::end_turn::count_adjacent_site_hand_bonus(&state, idx);
        assert_eq!(bonus, 1, "player_{idx} must receive +1 hand limit, not +2");
    }

    // Own shield grants +1 interaction influence bonus via commerce.
    state.players[0].reputation = 0;
    state.players[0].influence_points = 0;
    assert_eq!(crate::commerce::compute_effective_influence(&state, 0), 1);
}

// ---------------------------------------------------------------------------
// 3. Magical Glade activation, Competitive replacement, movement termination & clearing
// ---------------------------------------------------------------------------

#[test]
fn glade_activation_ends_movement_supports_undo_and_keeps_incantation_legal() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_2P, 2, 42);
    let mut undo = UndoStack::new();
    state.time_of_day = TimeOfDay::Night;
    state.round = 2;

    let glade = HexCoord::new(5, 0);
    let empty_neighbor = HexCoord::new(4, 0);
    let rampaging_neighbor = HexCoord::new(6, 0);
    place_site_hex(&mut state, glade, SiteType::MagicalGlade, TileId::Countryside1);
    state.map.hexes.insert(
        empty_neighbor.key(),
        HexState {
            coord: empty_neighbor,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.map.hexes.insert(
        rampaging_neighbor.key(),
        HexState {
            coord: rampaging_neighbor,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: arrayvec::ArrayVec::from_iter([RampagingEnemyType::OrcMarauder]),
            enemies: arrayvec::ArrayVec::from_iter([HexEnemy {
                token_id: EnemyTokenId::from(format!("{}_1", mk_data::enemies::ENEMY_DIGGERS)),
                color: EnemyColor::Green,
                is_revealed: true,
            }]),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.players[0].position = Some(glade);
    state.players[0].move_points = 4;

    let before = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(before
        .actions
        .contains(&LegalAction::ActivateMagicalGlade { replace_player: None }));
    assert!(before.actions.iter().any(|a| matches!(a, LegalAction::Move { .. })));

    // Activate glade: shield placed, move_points zeroed, Move/Explore blocked, Incantation legal.
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::ActivateMagicalGlade { replace_player: None })
    });
    assert_eq!(
        state.map.hexes[&glade.key()].shield_tokens,
        vec![PlayerId::from("player_0")]
    );
    assert_eq!(state.players[0].move_points, 0);
    assert!(state.players[0]
        .flags
        .contains(PlayerFlags::MOVEMENT_ENDED_THIS_TURN));

    let after = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(!after
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ActivateMagicalGlade { .. })));
    assert!(!after
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::Move { .. } | LegalAction::Explore { .. })));
    assert!(after
        .actions
        .iter()
        .any(|a| matches!(a, LegalAction::ChallengeRampaging { hex } if *hex == rampaging_neighbor)));
    assert!(after.actions.contains(&LegalAction::PerformIncantation));

    // Undo restores move_points, removes shield, and clears MOVEMENT_ENDED_THIS_TURN.
    let epoch = after.epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::Undo, epoch).unwrap();
    assert!(state.map.hexes[&glade.key()].shield_tokens.is_empty());
    assert_eq!(state.players[0].move_points, 4);
    assert!(!state.players[0]
        .flags
        .contains(PlayerFlags::MOVEMENT_ENDED_THIS_TURN));
}

#[test]
fn competitive_glade_cap_enforces_replacement_choice_and_end_of_night_clearing() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P, 3, 42);
    let mut undo = UndoStack::new();
    let glade = HexCoord::new(5, 0);
    place_site_hex(&mut state, glade, SiteType::MagicalGlade, TileId::Countryside1);
    state.map.hexes.get_mut(&glade.key()).unwrap().shield_tokens = vec![
        PlayerId::from("player_1"),
        PlayerId::from("player_2"),
    ];
    let city = HexCoord::new(6, 0);
    place_site_hex(&mut state, city, SiteType::City, TileId::Core5GreenCity);
    state.map.hexes.get_mut(&city.key()).unwrap().shield_tokens = vec![
        PlayerId::from("player_0"),
        PlayerId::from("player_1"),
        PlayerId::from("player_2"),
    ];

    state.players[0].position = Some(glade);
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::ActivateMagicalGlade {
        replace_player: Some(PlayerId::from("player_1")),
    }));
    assert!(legal.actions.contains(&LegalAction::ActivateMagicalGlade {
        replace_player: Some(PlayerId::from("player_2")),
    }));
    assert!(!legal
        .actions
        .contains(&LegalAction::ActivateMagicalGlade { replace_player: None }));

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(
            a,
            LegalAction::ActivateMagicalGlade {
                replace_player: Some(id)
            } if id.as_str() == "player_1"
        )
    });
    assert_eq!(
        state.map.hexes[&glade.key()].shield_tokens,
        vec![PlayerId::from("player_2"), PlayerId::from("player_0")]
    );

    // End of Night 1 clears glade shields while preserving city shields.
    state.round = 2;
    state.time_of_day = TimeOfDay::Night;
    state.night_incantation_players.insert(PlayerId::from("player_0"));
    crate::end_turn::end_round(&mut state);
    assert!(state.map.hexes[&glade.key()].shield_tokens.is_empty());
    assert_eq!(state.map.hexes[&city.key()].shield_tokens.len(), 3);
    assert!(state.night_incantation_players.is_empty());
}

// ---------------------------------------------------------------------------
// 4. Incantation combat, 2x fame, undefeated discard & crystal rolls
// ---------------------------------------------------------------------------

#[test]
fn incantation_gating_2x_fame_discard_and_knocked_out_crystal_rolls() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_2P, 2, 42);
    let mut undo = UndoStack::new();
    let glade = HexCoord::new(5, 0);
    let village = HexCoord::new(6, 0);
    let plains = HexCoord::new(7, 0);
    place_site_hex(&mut state, glade, SiteType::MagicalGlade, TileId::Countryside1);
    place_site_hex(&mut state, village, SiteType::Village, TileId::Countryside1);
    state.map.hexes.insert(
        plains.key(),
        HexState {
            coord: plains,
            terrain: Terrain::Plains,
            tile_id: TileId::Countryside1,
            site: None,
            rampaging_enemies: Default::default(),
            enemies: Default::default(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
    state.map.hexes.get_mut(&glade.key()).unwrap().shield_tokens =
        vec![PlayerId::from("player_0")];

    // Blocked during Day.
    state.round = 1;
    state.time_of_day = TimeOfDay::Day;
    state.players[0].position = Some(plains);
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::PerformIncantation));

    // Blocked on inhabited Village during Night.
    state.round = 2;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].position = Some(village);
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::PerformIncantation));

    // Legal on empty plains during Night 1 -> draws 1 Brown, fame_multiplier == 2.
    state.players[0].position = Some(plains);
    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PerformIncantation)
    });
    let combat = state.combat.as_deref().unwrap();
    assert_eq!(combat.combat_context, CombatContext::Incantation);
    assert_eq!(combat.fame_multiplier, 2);
    assert_eq!(combat.enemies.len(), 1);
    assert!(!combat.enemies[0].is_summoned());
    let (token_id, color) = match &combat.enemies[0].origin {
        CombatEnemyOrigin::Incantation { token_id, color } => (token_id.clone(), *color),
        other => panic!("expected Incantation origin, got {other:?}"),
    };
    assert_eq!(color, EnemyColor::Brown);
    let expected_double_fame = get_enemy(&enemy_id_from_token(&token_id)).unwrap().fame * 2;

    // Defeating the Incantation enemy awards 2x printed Fame.
    let pre_fame = state.players[0].fame;
    crate::combat::settle_defeated_enemies(&mut state, 0, &[0]).unwrap();
    assert_eq!(state.players[0].fame, pre_fame + expected_double_fame as i32);

    // End combat returns token to brown discard, queues 1 crystal roll, leaves plains empty.
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert!(state.enemy_tokens.brown_discard.contains(&token_id));
    assert!(state.map.hexes[&plains.key()].enemies.is_empty());
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 1);

    // Cannot perform a second Incantation during the same Night.
    state.players[0]
        .flags
        .remove(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);
    assert!(!enumerate_legal_actions_with_undo(&state, 0, &undo)
        .actions
        .contains(&LegalAction::PerformIncantation));

    // Even when KNOCKED_OUT, end_turn STILL processes queued crystal rolls.
    state.players[0].flags.insert(PlayerFlags::KNOCKED_OUT);
    state.players[0]
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[0].crystals = Crystals::default();
    state.players[0].fame = 0;
    let res = crate::end_turn::end_turn(&mut state, 0).unwrap();
    if matches!(res, crate::end_turn::EndTurnResult::AwaitingEndTurnChoice) {
        assert!(matches!(
            state.players[0].pending.active,
            Some(ActivePending::CrystalRollColorChoice { .. })
        ));
        apply_enumerated(&mut state, &mut undo, |a| {
            matches!(a, LegalAction::ResolveCrystalRollColor { color: BasicManaColor::Red })
        });
    }
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 0);
    let total_crystals = state.players[0].crystals.red as u32
        + state.players[0].crystals.blue as u32
        + state.players[0].crystals.green as u32
        + state.players[0].crystals.white as u32;
    assert!(
        total_crystals as i32 + state.players[0].fame >= 1,
        "KNOCKED_OUT player must still receive their Incantation crystal roll"
    );
}

#[test]
fn epic_night_3_draws_brown_and_red_pairs_and_queues_3_rolls_per_pair() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_EPIC_2P, 2, 77);
    let mut undo = UndoStack::new();
    let glade = HexCoord::new(5, 0);
    place_site_hex(&mut state, glade, SiteType::MagicalGlade, TileId::Countryside1);
    state.map.hexes.get_mut(&glade.key()).unwrap().shield_tokens =
        vec![PlayerId::from("player_0")];
    state.round = 6;
    state.time_of_day = TimeOfDay::Night;
    state.players[0].position = Some(glade);

    apply_enumerated(&mut state, &mut undo, |a| {
        matches!(a, LegalAction::PerformIncantation)
    });
    let combat = state.combat.as_deref().unwrap();
    assert_eq!(combat.enemies.len(), 2);
    let colors: Vec<EnemyColor> = combat
        .enemies
        .iter()
        .map(|e| match e.origin {
            CombatEnemyOrigin::Incantation { color, .. } => color,
            _ => panic!("expected Incantation origin"),
        })
        .collect();
    assert_eq!(colors, vec![EnemyColor::Brown, EnemyColor::Red]);

    // End combat without defeating either enemy: both return to discard, 3 rolls queued.
    crate::action_pipeline::combat_end::end_combat(&mut state, 0);
    assert_eq!(state.players[0].pending_incantation_crystal_rolls, 3);
    assert_eq!(state.enemy_tokens.brown_discard.len(), 1);
    assert_eq!(state.enemy_tokens.red_discard.len(), 1);
}

// ---------------------------------------------------------------------------
// 5. Trigger A (N + 1) & scoring integration
// ---------------------------------------------------------------------------

#[test]
fn trigger_a_gives_every_player_one_more_turn_after_final_night_incantation() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_3P, 3, 42);
    let mut undo = UndoStack::new();
    let glade = HexCoord::new(5, 0);
    place_site_hex(&mut state, glade, SiteType::MagicalGlade, TileId::Countryside1);
    state.map.hexes.get_mut(&glade.key()).unwrap().shield_tokens =
        vec![PlayerId::from("player_2")];

    state.round = 4; // Night 2 (final round)
    state.time_of_day = TimeOfDay::Night;
    state.current_player_index = 2;
    state.night_incantation_players.insert(PlayerId::from("player_0"));
    state.night_incantation_players.insert(PlayerId::from("player_1"));
    state.players[2].position = Some(glade);

    apply_enumerated_for(&mut state, &mut undo, 2, |a| {
        matches!(a, LegalAction::PerformIncantation)
    });
    crate::action_pipeline::combat_end::end_combat(&mut state, 2);

    assert!(state.scenario_end_triggered);
    assert_eq!(state.final_turns_remaining, Some(4)); // players.len() + 1

    // End player_2's triggering turn -> remaining becomes 3 (p0, p1, p2 each get 1 more turn).
    state.players[2].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    state.players[2].pending_incantation_crystal_rolls = 0;
    crate::end_turn::end_turn(&mut state, 2).unwrap();
    assert!(!state.game_ended);
    assert_eq!(state.final_turns_remaining, Some(3));

    for idx in [0, 1] {
        state.players[idx].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        crate::end_turn::end_turn(&mut state, idx).unwrap();
        assert!(!state.game_ended);
    }
    state.players[2].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    crate::end_turn::end_turn(&mut state, 2).unwrap();
    assert!(state.game_ended);

    let score = state.final_score_result.as_ref().expect("final score result");
    assert_eq!(score.config.base_score_mode, BaseScoreMode::IndividualFame);
    assert_eq!(score.config.achievements.mode, AchievementMode::Competitive);
    assert!(score.config.modules.is_empty());
    assert_eq!(score.objective_completed, None);
}

#[test]
fn incantation_draw_plan_follows_night_arrival_schedule() {
    let mut state = druid_game(SCENARIO_DRUID_NIGHTS_EPIC_2P, 2, 42);
    state.scenario_config.day_night_sequence = DayNightSequence::NightArrival {
        reroll_initial_mana: true,
    };

    state.round = 1; // Night 1
    assert_eq!(
        crate::legal_actions::sites::incantation_draw_plan(&state, 2),
        vec![EnemyColor::Brown, EnemyColor::Brown]
    );
    state.round = 3; // Night 2
    assert_eq!(
        crate::legal_actions::sites::incantation_draw_plan(&state, 2),
        vec![EnemyColor::Red, EnemyColor::Red]
    );
    state.round = 5; // Night 3 (Epic pairs)
    assert_eq!(
        crate::legal_actions::sites::incantation_draw_plan(&state, 1),
        vec![EnemyColor::Brown, EnemyColor::Red]
    );
}
