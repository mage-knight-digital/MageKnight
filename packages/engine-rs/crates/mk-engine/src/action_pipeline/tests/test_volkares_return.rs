//! Integration tests for Volkare's Return (#506).

use super::*;
use arrayvec::ArrayVec;
use crate::commerce::{can_begin_interaction_at, can_use_city_commerce_at};
use crate::end_turn::{count_adjacent_site_hand_bonus, end_round, finalize_volkare_loss, finish_round_after_tactic_removal, process_level_ups_pub, EndTurnResult};
use crate::scoring::calculate_final_scores;
use crate::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use crate::volkare::{
    execute_volkare_turn, handle_volkare_coop_finished, on_volkare_attack_finished,
    refresh_indecisive_unit_marks, remove_volkare_from_map, VolkareTurnOutcome,
    INDECISIVE_UNIT_COLORS, VOLKARE_ACTOR_ID,
};
use mk_data::cards::{CARD_FIREBALL, CARD_MARCH, CARD_RAGE, CARD_SPACE_BENDING, CARD_WOUND};
use mk_data::city_garrison::get_scaled_city_garrison;
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::offers::COMPETITIVE_SPELL_IDS;
use mk_data::scenarios::{
    apply_volkare_difficulty, get_scenario, volkare_return_blitz_difficulty_params,
    volkare_return_difficulty_params, volkares_return_1p, volkares_return_4p,
    volkares_return_blitz_1p, volkares_return_blitz_2p, volkares_return_blitz_3p,
    volkares_return_blitz_4p, SCENARIO_VOLKARES_RETURN_1P, SCENARIO_VOLKARES_RETURN_2P,
    SCENARIO_VOLKARES_RETURN_3P, SCENARIO_VOLKARES_RETURN_4P, SCENARIO_VOLKARES_RETURN_BLITZ_1P,
    SCENARIO_VOLKARES_RETURN_BLITZ_2P, SCENARIO_VOLKARES_RETURN_BLITZ_3P,
    SCENARIO_VOLKARES_RETURN_BLITZ_4P,
};
use mk_data::skills::is_interactive_skill;
use mk_data::tiles::create_tile_deck;
use mk_data::units::UNIT_PEASANTS;
use mk_types::hex::{HexCoord, HexDirection};
use mk_types::pending::LevelUpRewardPhase;
use mk_types::pending::PendingLevelUpReward;
use mk_types::rng::RngState;
use mk_types::scoring::{ScoringModuleConfig, ScoringModuleType};

fn insert_plain_hex(state: &mut GameState, coord: HexCoord, site: Option<Site>) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain: Terrain::Plains,
            tile_id: TileId::StartingB,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

fn city_site(color: BasicManaColor, is_conquered: bool, is_burned: bool) -> Site {
    Site {
        site_type: SiteType::City,
        owner: is_conquered.then(|| PlayerId::from("player_0")),
        is_conquered,
        is_burned,
        is_secret: false,
        city_color: Some(color),
        mine_color: None,
        deep_mine_colors: None,
    }
}

fn setup_solo_return(seed: u32, difficulty: VolkareDifficultyConfig) -> GameState {
    let mut cfg = volkares_return_1p();
    apply_volkare_difficulty(&mut cfg, 1, difficulty);
    let mut state =
        create_solo_game_with_scenario(seed, Hero::Norowas, cfg, SCENARIO_VOLKARES_RETURN_1P);
    place_initial_tiles(&mut state);
    state
}

fn setup_coop_return(seed: u32, heroes: &[Hero], difficulty: VolkareDifficultyConfig) -> GameState {
    let id = match heroes.len() {
        2 => SCENARIO_VOLKARES_RETURN_2P,
        3 => SCENARIO_VOLKARES_RETURN_3P,
        4 => SCENARIO_VOLKARES_RETURN_4P,
        n => panic!("unexpected player count {n}"),
    };
    let mut cfg = get_scenario(id).expect("volkare scenario must exist");
    apply_volkare_difficulty(&mut cfg, heroes.len(), difficulty);
    let mut state = create_multiplayer_game(seed, heroes, cfg, id);
    place_initial_tiles(&mut state);
    state
}

fn make_volkare_attack_outcome(target_player_idx: usize, defeated: usize) -> VolkareAttackOutcome {
    let troops_defeated = (0..defeated)
        .map(|i| {
            (
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, i as u32 + 1)),
                EnemyColor::Green,
            )
        })
        .collect();
    VolkareAttackOutcome {
        target_player_idx,
        fled: false,
        took_full_turn: false,
        combat_outcome: Some(VolkareCombatOutcome {
            troops_defeated,
            volkare_army_defeated: false,
            all_troops_in_combat_defeated: defeated > 0,
        }),
    }
}

#[test]
fn volkares_return_difficulty_tables_and_scaled_city_garrison() {
    let expected_city = [
        (VolkareCombatLevel::Daring, [4, 6, 8, 10]),
        (VolkareCombatLevel::Heroic, [6, 9, 12, 16]),
        (VolkareCombatLevel::Legendary, [10, 14, 18, 22]),
    ];
    let expected_volkare = [
        (VolkareCombatLevel::Daring, [5, 10, 15, 20]),
        (VolkareCombatLevel::Heroic, [8, 16, 24, 32]),
        (VolkareCombatLevel::Legendary, [12, 24, 36, 48]),
    ];
    let expected_bonus = [
        (VolkareCombatLevel::Daring, 30),
        (VolkareCombatLevel::Heroic, 40),
        (VolkareCombatLevel::Legendary, 50),
    ];
    let expected_race = [
        (VolkareRaceLevel::Fair, 18, [1, 2, 3, 4], 1.0_f32),
        (VolkareRaceLevel::Tight, 15, [2, 3, 4, 5], 1.5_f32),
        (VolkareRaceLevel::Thrilling, 12, [3, 4, 5, 6], 2.0_f32),
    ];

    for (ci, (combat, cities)) in expected_city.into_iter().enumerate() {
        for (race, wounds, indecisive, mult) in expected_race {
            for p in 1..=4 {
                let params = volkare_return_difficulty_params(
                    p,
                    VolkareDifficultyConfig {
                        combat_level: combat,
                        race_level: race,
                    },
                );
                assert_eq!(params.city_level, cities[p - 1]);
                assert_eq!(params.volkare_level, expected_volkare[ci].1[p - 1]);
                assert_eq!(params.volkare_deck_wounds, wounds);
                assert_eq!(params.indecisive_unit_count, indecisive[p - 1]);
                assert_eq!(params.scoring.base_bonus, expected_bonus[ci].1);
                assert_eq!(params.scoring.points_per_card, 2);
                assert_eq!(params.scoring.race_multiplier, mult);
            }
        }
    }

    assert_eq!(VOLKARE_RETURN_DIRECTIONS.white, HexDirection::NE);
    assert_eq!(VOLKARE_RETURN_DIRECTIONS.blue, HexDirection::E);
    assert_eq!(VOLKARE_RETURN_DIRECTIONS.green, HexDirection::SE);

    // Scaled city garrison resolves levels 12, 14, 16, 18, 22 without panicking.
    for level in [12, 14, 16, 18, 22] {
        let garrison = get_scaled_city_garrison(BasicManaColor::Blue, level);
        let expected_len = get_scaled_city_garrison(BasicManaColor::Blue, level.div_ceil(2)).len()
            + get_scaled_city_garrison(BasicManaColor::Blue, level / 2).len();
        assert_eq!(garrison.len(), expected_len);
        assert!(garrison.len() <= MAX_HEX_ENEMIES);
    }
    assert_eq!(get_scaled_city_garrison(BasicManaColor::Blue, 22).len(), 10);

    // 4p deck draws 12 countryside and 4 non-city core + 1 city; initial placement leaves 10 countryside.
    let cfg4 = volkares_return_4p();
    let deck = create_tile_deck(&cfg4, &mut RngState::new(7));
    assert_eq!(deck.countryside.len(), 12);
    assert_eq!(deck.core.len(), 5);
    let state4 = setup_coop_return(
        7,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        VolkareDifficultyConfig::default(),
    );
    assert_eq!(state4.map.tile_deck.countryside.len(), 10);
    assert!(state4.map.hexes.contains_key(&HexCoord::new(1, -3).key()));
    assert!(state4.map.hexes.contains_key(&HexCoord::new(3, -2).key()));
    assert!(state4.map.hexes.contains_key(&HexCoord::new(2, 1).key()));
}

#[test]
fn volkares_return_setup_solo_and_coop_offers_and_skills() {
    let mut state = setup_solo_return(42, VolkareDifficultyConfig::default());
    assert!(state.dummy_player.is_none());
    assert_eq!(
        state.scenario_config.tactic_removal_mode,
        TacticRemovalMode::AllUsed
    );
    assert_eq!(state.scenario_config.extra_source_dice, 1);
    assert_eq!(state.scenario_config.extra_unit_offer_slots, 1);
    assert_eq!(state.source.dice.len(), 4);
    assert_eq!(state.offers.units.len(), 4);
    assert_eq!(
        state.turn_order,
        vec![PlayerId::from("player_0"), PlayerId::from(VOLKARE_ACTOR_ID)]
    );

    let volkare = state.volkare.as_ref().unwrap();
    assert_eq!(volkare.movement_mode, VolkareMovementMode::Moving);
    assert_eq!(volkare.position, Some(HexCoord::new(1, -3)));
    assert_eq!(
        volkare.deed_deck.len(),
        16 + COMPETITIVE_SPELL_IDS.len() + 18
    );
    assert!(COMPETITIVE_SPELL_IDS
        .iter()
        .all(|&id| volkare.deed_deck.iter().any(|c| c.as_str() == id)));
    assert!(COMPETITIVE_SPELL_IDS.iter().all(|&id| {
        !state.decks.spell_deck.iter().any(|c| c.as_str() == id)
            && !state.offers.spells.iter().any(|c| c.as_str() == id)
    }));
    // Interactive skills remain in player decks.
    assert!(state.players[0]
        .remaining_hero_skills
        .iter()
        .any(|s| is_interactive_skill(s.as_str())));

    // CoreVolkare placed at start does NOT unlock Elite units on Round 1 -> 2.
    assert!(state
        .map
        .tiles
        .iter()
        .any(|t| t.tile_id == TileId::CoreVolkare && t.revealed));
    let mut elite_ids = state.decks.elite_unit_deck.clone();
    elite_ids.sort();
    end_round(&mut state);
    assert_eq!(state.round, 2);
    assert_eq!(state.offers.units.len(), 4);
    assert!(
        state.offers.units.iter().all(|u| !elite_ids.contains(u)),
        "starting CoreVolkare must not trigger Elite unit dealing"
    );

    // Solo level-up Skill gain adds 1 skill from volkare.extra_hero_skills to offers.common_skills.
    let extra_before = state.volkare.as_ref().unwrap().extra_hero_skills.len();
    assert!(extra_before > 0);
    let common_before = state.offers.common_skills.len();
    let drawn_skill = state.players[0].remaining_hero_skills.remove(0);
    let mut drawn = ArrayVec::new();
    drawn.push(drawn_skill);
    state.players[0].pending.active = Some(ActivePending::LevelUpReward(PendingLevelUpReward {
        level: 2,
        drawn_skills: drawn,
        phase: LevelUpRewardPhase::SelectSkill,
    }));
    state.round_phase = RoundPhase::PlayerTurns;
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ChooseLevelUpSkill {
            skill_index: 0,
            from_common_pool: false,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(
        state.volkare.as_ref().unwrap().extra_hero_skills.len(),
        extra_before - 1
    );
    assert_eq!(state.offers.common_skills.len(), common_before + 1);

    // 2p coop has no tactic removal and no extra_hero_skills.
    let state2 = setup_coop_return(
        42,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    assert_eq!(
        state2.scenario_config.tactic_removal_mode,
        TacticRemovalMode::None
    );
    assert!(state2.volkare.as_ref().unwrap().extra_hero_skills.is_empty());
}

#[test]
fn indecisive_unit_marks_resist_midround_shifts_and_white_city_additions() {
    let mut state = setup_coop_return(
        17,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    // 2p Tight => 3 Indecisive slots: Red, Blue, Green.
    refresh_indecisive_unit_marks(&mut state);
    let marks = &state.volkare.as_ref().unwrap().indecisive_unit_marks;
    assert_eq!(marks[0], Some(INDECISIVE_UNIT_COLORS[0]));
    assert_eq!(marks[1], Some(INDECISIVE_UNIT_COLORS[1]));
    assert_eq!(marks[2], Some(INDECISIVE_UNIT_COLORS[2]));
    assert_eq!(marks[3], None);

    let slot1_unit_before = state.offers.units[1].clone();
    state.players[0].influence_points = 20;
    state.round_phase = RoundPhase::PlayerTurns;
    let elite_hex = HexCoord::new(5, 5);
    insert_plain_hex(
        &mut state,
        elite_hex,
        Some(city_site(BasicManaColor::White, true, false)),
    );
    state.players[0].position = Some(elite_hex);
    let v_before = state.offers.units.len();
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::AddEliteToOffer, epoch).unwrap();
    assert_eq!(state.offers.units.len(), v_before + 1);
    assert_eq!(
        *state
            .volkare
            .as_ref()
            .unwrap()
            .indecisive_unit_marks
            .last()
            .unwrap(),
        None
    );

    // Recruiting slot 0 removes slot 0's unit and mark, leaving slot 1's Blue mark intact.
    let peasant_id = UnitId::from(UNIT_PEASANTS);
    state.offers.units[0] = peasant_id.clone();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::RecruitUnit {
            unit_id: peasant_id,
            offer_index: 0,
            influence_cost: 4,
            use_bonds_of_loyalty: false,
            discount_reputation_penalty: 0,
            mana_color: None,
        },
        epoch,
    )
    .unwrap();
    assert_eq!(state.offers.units[0], slot1_unit_before);
    assert_eq!(
        state.volkare.as_ref().unwrap().indecisive_unit_marks[0],
        Some(ManaColor::Blue)
    );

    // Wound card rolling Blue removes slot1_unit_before from the game and adds 1 Gray token.
    let army_before = state
        .volkare
        .as_ref()
        .unwrap()
        .army
        .as_ref()
        .unwrap()
        .tokens
        .len();
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_WOUND)];
    let mut found_seed = 0u32;
    for s in 1..200 {
        let mut r = RngState::new(s);
        if ManaColor::roll(&mut r) == ManaColor::Blue {
            found_seed = s;
            break;
        }
    }
    state.rng = RngState::new(found_seed);
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert!(!state.offers.units.contains(&slot1_unit_before));
    let army_after = &state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens;
    assert_eq!(army_after.len(), army_before + 1);
    assert_eq!(army_after.last().unwrap().color, EnemyColor::Gray);

    // Round-end refresh preserves extra_unit_offer_slots (2p + 2 + 1 = 5) and re-marks first 3 slots.
    end_round(&mut state);
    assert_eq!(state.offers.units.len(), 5);
    let refreshed_marks = &state.volkare.as_ref().unwrap().indecisive_unit_marks;
    assert_eq!(refreshed_marks[0], Some(ManaColor::Red));
    assert_eq!(refreshed_marks[1], Some(ManaColor::Blue));
    assert_eq!(refreshed_marks[2], Some(ManaColor::Green));
    assert_eq!(refreshed_marks[3], None);
    assert_eq!(refreshed_marks[4], None);
}

#[test]
fn volkare_phase1_to_phase2_mid_spell_and_withdrawal_exception() {
    let mut state = setup_solo_return(99, VolkareDifficultyConfig::default());
    let start = HexCoord::new(0, 0);
    let step1 = start.neighbor(VOLKARE_RETURN_DIRECTIONS.blue); // E = (1, 0)
    state.map.hexes.clear();
    state.map.tiles.clear();
    state.map.tile_slots.clear();
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = vec![TileId::Core6BlueCity];
    insert_plain_hex(&mut state, start, None);
    let city_center = step1.neighbor(HexDirection::E); // (2, 0) -> distance 1 from step1
    state.map.tile_slots.insert(
        city_center.key(),
        TileSlot {
            coord: city_center,
            row: 1,
            column: 1,
            filled: false,
            slot_tier: None,
        },
    );
    state.volkare.as_mut().unwrap().position = Some(start);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_SPACE_BENDING)];
    state.players[0].position = Some(HexCoord::new(-5, -5));
    let fame_before = state.players[0].fame;
    let outcome = execute_volkare_turn(&mut state);
    assert_eq!(outcome, VolkareTurnOutcome::Completed);
    assert_eq!(
        state.players[0].fame, fame_before,
        "Volkare reveal gives 0 Fame"
    );
    // Step 1 revealed Core6BlueCity at (2, 0) -> Step 2 enters Phase 3 on unconquered City -> loss!
    assert!(state.game_ended);
    assert_eq!(state.winning_player_id, None);

    // Withdrawal exception: Step 1 attacks Hero P, Step 2 moves Volkare away -> P does NOT withdraw.
    let mut state2 = setup_solo_return(55, VolkareDifficultyConfig::default());
    let origin = HexCoord::new(0, 0);
    let h1 = origin.neighbor(HexDirection::E);
    let h2 = h1.neighbor(HexDirection::E);
    let safe_alt = h1.neighbor(HexDirection::NE);
    state2.map.hexes.clear();
    insert_plain_hex(&mut state2, origin, None);
    insert_plain_hex(&mut state2, h1, None);
    insert_plain_hex(&mut state2, h2, None);
    insert_plain_hex(&mut state2, safe_alt, None);
    state2.volkare.as_mut().unwrap().position = Some(origin);
    state2.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_SPACE_BENDING)];
    state2.players[0].position = Some(h1);
    assert_eq!(
        execute_volkare_turn(&mut state2),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state2, make_volkare_attack_outcome(0, 1));
    assert_eq!(state2.volkare.as_ref().unwrap().position, Some(h2));
    assert_eq!(state2.players[0].position, Some(h1));

    // Single-step Action ending on Hero P's hex withdraws P to a safe adjacent hex excluding came_from.
    let mut state3 = setup_solo_return(56, VolkareDifficultyConfig::default());
    state3.map.hexes.clear();
    insert_plain_hex(&mut state3, origin, None);
    state3.volkare.as_mut().unwrap().position = Some(origin);
    state3.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    let target = origin.neighbor(VOLKARE_RETURN_DIRECTIONS.green);
    let alt = target.neighbor(HexDirection::E);
    insert_plain_hex(&mut state3, target, None);
    insert_plain_hex(&mut state3, alt, None);
    state3.players[0].position = Some(target);
    assert_eq!(
        execute_volkare_turn(&mut state3),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state3, make_volkare_attack_outcome(0, 1));
    assert_eq!(state3.volkare.as_ref().unwrap().position, Some(target));
    assert_ne!(state3.players[0].position, Some(target));
    assert_ne!(state3.players[0].position, Some(origin));

    // Red Spell in Phase 1 checks distance 1 then distance 2 and returns to origin without withdrawal.
    let mut state4 = setup_solo_return(57, VolkareDifficultyConfig::default());
    state4.map.hexes.clear();
    insert_plain_hex(&mut state4, origin, None);
    insert_plain_hex(&mut state4, h1, None);
    insert_plain_hex(&mut state4, h2, None);
    state4.volkare.as_mut().unwrap().position = Some(origin);
    state4.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_FIREBALL)];
    state4.players[0].position = Some(h2);
    assert_eq!(
        execute_volkare_turn(&mut state4),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state4, make_volkare_attack_outcome(0, 0));
    assert_eq!(state4.volkare.as_ref().unwrap().position, Some(origin));
    assert_eq!(state4.players[0].position, Some(h2));
}

#[test]
fn volkare_phase3_plunder_fend_off_and_loss_conditions() {
    let mut state = setup_coop_return(
        10,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    let city = HexCoord::new(2, 0);
    let adj = HexCoord::new(1, 0);
    state.map.hexes.clear();
    insert_plain_hex(
        &mut state,
        city,
        Some(city_site(BasicManaColor::Blue, true, false)),
    );
    insert_plain_hex(&mut state, adj, None);
    state
        .map
        .hexes
        .get_mut(&city.key())
        .unwrap()
        .shield_tokens
        .push(PlayerId::from("player_0"));
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(0, 0));
    state.volkare.as_mut().unwrap().position = Some(adj);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    let burned = state.map.hexes[&city.key()].site.as_ref().unwrap();
    assert!(burned.is_burned);
    assert!(burned.is_conquered);
    assert!(!can_begin_interaction_at(
        &state,
        &state.players[0],
        city,
        Some(burned),
    ));
    assert!(!can_use_city_commerce_at(
        &state,
        city,
        burned,
        &state.players[0],
        BasicManaColor::Blue
    ));
    state.players[0].position = Some(city);
    assert_eq!(count_adjacent_site_hand_bonus(&state, 0), 0);

    // Same-turn Spell on undefended burned City -> Step 2 loses immediately.
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_SPACE_BENDING)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert!(state.game_ended);
    assert_eq!(state.winning_player_id, None);
    assert!(!state.final_score_result.as_ref().unwrap().is_tied);

    // Defended City with >= players.len() defeated tokens -> fended off to dist 2; Spell Step 2 returns to dist 1.
    let mut state2 = setup_coop_return(
        11,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state2.map.hexes.clear();
    insert_plain_hex(
        &mut state2,
        city,
        Some(city_site(BasicManaColor::Blue, true, false)),
    );
    insert_plain_hex(&mut state2, adj, None);
    insert_plain_hex(&mut state2, HexCoord::new(0, 0), None);
    state2.players[0].position = Some(city);
    state2.players[1].position = Some(city);
    state2.volkare.as_mut().unwrap().position = Some(adj);
    state2.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_SPACE_BENDING)];
    assert_eq!(
        execute_volkare_turn(&mut state2),
        VolkareTurnOutcome::PausedForInteraction
    );
    let coop_win = VolkareCoopOutcome {
        mode: VolkareCoopMode::Defense,
        agreement_reached: true,
        all_succeeded: true,
        volkare_army_defeated: false,
        troops_defeated: vec![
            (
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
                EnemyColor::Green,
            ),
            (
                EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2)),
                EnemyColor::Green,
            ),
        ],
        participants: Vec::new(),
    };
    state2.pending_volkare_coop = None;
    let step2 = handle_volkare_coop_finished(&mut state2, coop_win);
    assert_eq!(step2, VolkareTurnOutcome::Completed);
    assert!(!state2.game_ended);
    assert_eq!(
        state2.volkare.as_ref().unwrap().position.unwrap().distance(city),
        1
    );

    // Defended City with < players.len() defeated tokens -> immediate loss (winning_player_id = None, is_tied = false).
    state2.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    assert_eq!(
        execute_volkare_turn(&mut state2),
        VolkareTurnOutcome::PausedForInteraction
    );
    let coop_loss = VolkareCoopOutcome {
        mode: VolkareCoopMode::Defense,
        agreement_reached: true,
        all_succeeded: false,
        volkare_army_defeated: false,
        troops_defeated: vec![(
            EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            EnemyColor::Green,
        )],
        participants: Vec::new(),
    };
    state2.pending_volkare_coop = None;
    handle_volkare_coop_finished(&mut state2, coop_loss);
    assert!(state2.game_ended);
    assert_eq!(state2.winning_player_id, None);
    assert!(!state2.final_score_result.as_ref().unwrap().is_tied);
}

#[test]
fn volkare_frenzy_and_scoring_full_simulation() {
    let mut state = setup_coop_return(
        77,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Legendary,
            race_level: VolkareRaceLevel::Thrilling,
        },
    );
    assert_eq!(
        state.scenario_config.end_trigger,
        ScenarioEndTrigger::VolkareDefeated
    );

    // Frenzy: empty deed_deck executes 2 Blue Spell steps without reshuffle or Source reroll.
    state.map.hexes.clear();
    let start = HexCoord::new(0, 0);
    let s1 = start.neighbor(VOLKARE_RETURN_DIRECTIONS.blue);
    let s2 = s1.neighbor(VOLKARE_RETURN_DIRECTIONS.blue);
    insert_plain_hex(&mut state, start, None);
    insert_plain_hex(&mut state, s1, None);
    insert_plain_hex(&mut state, s2, None);
    state.players[0].position = Some(HexCoord::new(-5, -5));
    state.players[1].position = Some(HexCoord::new(-5, -5));
    let source_before: Vec<_> = state
        .source
        .dice
        .iter()
        .map(|d| (d.id.clone(), d.color, d.is_depleted))
        .collect();
    state.volkare.as_mut().unwrap().position = Some(start);
    state.volkare.as_mut().unwrap().deed_deck.clear();
    state.volkare.as_mut().unwrap().deed_discard = vec![CardId::from(CARD_MARCH)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert_eq!(state.volkare.as_ref().unwrap().position, Some(s2));
    assert_eq!(state.volkare.as_ref().unwrap().deed_deck.len(), 0);
    let source_after: Vec<_> = state
        .source
        .dice
        .iter()
        .map(|d| (d.id.clone(), d.color, d.is_depleted))
        .collect();
    assert_eq!(source_after, source_before, "Frenzy must not reroll Source dice");

    // Victory scoring: LowestFame + CoopBestOnly(0 titles) + 20 (city) + (50 + 2 * remaining_cards) * 2.0.
    state.players[0].fame = 12;
    state.players[1].fame = 25;
    let city = HexCoord::new(9, 9);
    insert_plain_hex(
        &mut state,
        city,
        Some(city_site(BasicManaColor::Red, true, false)),
    );
    state.volkare.as_mut().unwrap().deed_deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_RAGE),
    ];
    remove_volkare_from_map(&mut state);
    crate::volkare::record_volkare_combat_result(&mut state, 0, true, false, &[]);
    assert_eq!(state.final_turns_remaining, Some(3));

    state.scenario_end_triggered = false;
    state.final_turns_remaining = None;
    crate::volkare::record_volkare_combat_result(&mut state, 0, true, true, &[]);
    assert_eq!(state.final_turns_remaining, Some(2));

    let result = calculate_final_scores(&state);
    assert_eq!(result.objective_completed, Some(true));
    let p0 = result
        .player_results
        .iter()
        .find(|s| s.player_id == "player_0")
        .unwrap();
    assert_eq!(p0.base_score, 12);
    let volkare_mod = p0
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Volkare)
        .unwrap();
    assert_eq!(volkare_mod.points, 112);
    assert!(p0
        .module_results
        .iter()
        .any(|m| m.module_type == ScoringModuleType::ObjectiveCompletion && m.points == 20));
    assert!(p0
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .all(|c| !c.has_title && c.title_bonus == 0));

    // Defeat via finalize_volkare_loss clears winning_player_id even with 2 players.
    let mut lose_state = setup_coop_return(
        88,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    finalize_volkare_loss(&mut lose_state);
    assert!(lose_state.game_ended);
    assert_eq!(lose_state.winning_player_id, None);
    assert!(!lose_state.final_score_result.as_ref().unwrap().is_tied);
}

#[test]
fn volkare_adversarial_regressions_flipped_skip_loss_and_stuck_step2_withdraw() {
    // Regression 1: Flipped-token skip directly into Volkare Phase 3 loss returns GameEnded.
    let mut state = setup_coop_return(
        101,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    let city = HexCoord::new(2, 0);
    let adj = HexCoord::new(1, 0);
    state.map.hexes.clear();
    insert_plain_hex(
        &mut state,
        city,
        Some(city_site(BasicManaColor::Blue, false, false)),
    );
    insert_plain_hex(&mut state, adj, None);
    state.volkare.as_mut().unwrap().position = Some(adj);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    state.turn_order = vec![
        PlayerId::from("player_0"),
        PlayerId::from("player_1"),
        PlayerId::from(VOLKARE_ACTOR_ID),
    ];
    state.current_player_index = 0;
    state.players[1]
        .flags
        .insert(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED);
    let res = crate::end_turn::advance_turn_pub(&mut state, 0);
    assert!(matches!(res, crate::end_turn::EndTurnResult::GameEnded));
    assert!(state.game_ended);
    assert_eq!(state.winning_player_id, None);

    // Regression 2: Phase 1 Spell Step 1 ends on Hero's hex; Step 2 hits an overlapping
    // tile slot whose reveal_tile_at_slot returns Err -> Volkare stays put on target
    // and Hero still withdraws to safe_alt (excluding came_from).
    let mut state2 = setup_solo_return(102, VolkareDifficultyConfig::default());
    let origin = HexCoord::new(0, 0);
    let target = origin.neighbor(VOLKARE_RETURN_DIRECTIONS.blue); // (1, 0)
    let safe_alt = target.neighbor(HexDirection::NE); // (2, -1)
    let overlap_slot = target.neighbor(HexDirection::E); // (2, 0), distance 1 from safe_alt
    state2.map.hexes.clear();
    state2.map.tile_slots.clear();
    state2.map.tile_deck.countryside = vec![TileId::Countryside1];
    state2.map.tile_deck.core.clear();
    insert_plain_hex(&mut state2, origin, None);
    insert_plain_hex(&mut state2, target, None);
    insert_plain_hex(&mut state2, safe_alt, None);
    state2.map.tile_slots.insert(
        overlap_slot.key(),
        TileSlot {
            coord: overlap_slot,
            row: 1,
            column: 1,
            filled: false,
            slot_tier: None,
        },
    );
    state2.players[0].position = Some(target);
    state2.volkare.as_mut().unwrap().position = Some(origin);
    state2.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_SPACE_BENDING)];
    assert_eq!(
        execute_volkare_turn(&mut state2),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state2, make_volkare_attack_outcome(0, 1));
    assert_eq!(
        state2.volkare.as_ref().unwrap().position,
        Some(target),
        "failed tile reveal must not move Volkare off-map"
    );
    assert_eq!(
        state2.players[0].position,
        Some(safe_alt),
        "Hero must still withdraw when Step 2 does not move Volkare away"
    );
}

fn setup_solo_blitz(seed: u32, difficulty: VolkareDifficultyConfig) -> GameState {
    let mut cfg = volkares_return_blitz_1p();
    apply_volkare_difficulty(&mut cfg, 1, difficulty);
    let mut state =
        create_solo_game_with_scenario(seed, Hero::Norowas, cfg, SCENARIO_VOLKARES_RETURN_BLITZ_1P);
    place_initial_tiles(&mut state);
    state
}

fn setup_coop_blitz(seed: u32, heroes: &[Hero], difficulty: VolkareDifficultyConfig) -> GameState {
    let id = match heroes.len() {
        2 => SCENARIO_VOLKARES_RETURN_BLITZ_2P,
        3 => SCENARIO_VOLKARES_RETURN_BLITZ_3P,
        4 => SCENARIO_VOLKARES_RETURN_BLITZ_4P,
        n => panic!("unexpected player count {n}"),
    };
    let mut cfg = get_scenario(id).expect("volkare blitz scenario must exist");
    apply_volkare_difficulty(&mut cfg, heroes.len(), difficulty);
    let mut state = create_multiplayer_game(seed, heroes, cfg, id);
    place_initial_tiles(&mut state);
    state
}

#[test]
fn volkares_return_blitz_difficulty_tables_all_cells() {
    let expected_city = [
        (VolkareCombatLevel::Daring, [3, 4, 5, 6]),
        (VolkareCombatLevel::Heroic, [4, 6, 8, 10]),
        (VolkareCombatLevel::Legendary, [5, 8, 11, 14]),
    ];
    let expected_volkare = [
        (VolkareCombatLevel::Daring, [4, 8, 12, 16]),
        (VolkareCombatLevel::Heroic, [6, 12, 18, 26]),
        (VolkareCombatLevel::Legendary, [8, 16, 24, 32]),
    ];
    let expected_bonus = [
        (VolkareCombatLevel::Daring, 30),
        (VolkareCombatLevel::Heroic, 40),
        (VolkareCombatLevel::Legendary, 50),
    ];
    let expected_race = [
        (VolkareRaceLevel::Fair, 16, [1, 2, 3, 4], 1.0_f32),
        (VolkareRaceLevel::Tight, 13, [2, 3, 4, 5], 1.5_f32),
        (VolkareRaceLevel::Thrilling, 10, [3, 4, 5, 6], 2.0_f32),
    ];

    for (ci, (combat, cities)) in expected_city.into_iter().enumerate() {
        for (race, wounds, indecisive, mult) in expected_race {
            for p in 1..=4 {
                let difficulty = VolkareDifficultyConfig {
                    combat_level: combat,
                    race_level: race,
                };
                let params = volkare_return_blitz_difficulty_params(p, difficulty);
                assert_eq!(params.city_level, cities[p - 1], "city {combat:?}/{race:?}/{p}p");
                assert_eq!(
                    params.volkare_level, expected_volkare[ci].1[p - 1],
                    "volkare {combat:?}/{race:?}/{p}p"
                );
                assert_eq!(params.volkare_deck_wounds, wounds, "wounds {race:?}");
                assert_eq!(
                    params.indecisive_unit_count, indecisive[p - 1],
                    "indecisive {race:?}/{p}p"
                );
                assert_eq!(params.scoring.base_bonus, expected_bonus[ci].1);
                assert_eq!(params.scoring.points_per_card, 2);
                assert_eq!(params.scoring.race_multiplier, mult);
            }
        }
    }

    // Explicit non-linear Heroic 4p Volkare level and Legendary 4p City level > 11 split.
    let heroic_4p = volkare_return_blitz_difficulty_params(
        4,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Fair,
        },
    );
    assert_eq!(heroic_4p.volkare_level, 26);

    let legendary_4p = volkare_return_blitz_difficulty_params(
        4,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Legendary,
            race_level: VolkareRaceLevel::Thrilling,
        },
    );
    assert_eq!(legendary_4p.city_level, 14);
    let garrison_14 = get_scaled_city_garrison(BasicManaColor::Blue, 14);
    assert_eq!(
        garrison_14.len(),
        get_scaled_city_garrison(BasicManaColor::Blue, 7).len() * 2
    );
    assert!(garrison_14.len() <= MAX_HEX_ENEMIES);

    // apply_volkare_difficulty dispatches on vr.is_blitz (Blitz, not Epic).
    let mut blitz_cfg = volkares_return_blitz_4p();
    assert!(blitz_cfg.volkare_return.as_ref().unwrap().is_blitz);
    let target_diff = VolkareDifficultyConfig {
        combat_level: VolkareCombatLevel::Legendary,
        race_level: VolkareRaceLevel::Thrilling,
    };
    apply_volkare_difficulty(&mut blitz_cfg, 4, target_diff);
    let vr = blitz_cfg.volkare_return.as_ref().unwrap();
    assert!(vr.is_blitz);
    assert_eq!(blitz_cfg.default_city_level, 14);
    assert_eq!(vr.volkare_level, 32);
    assert_eq!(vr.volkare_deck_wounds, 10);
    assert_eq!(vr.indecisive_unit_count, 6);
    assert_eq!(vr.directions, VOLKARE_RETURN_DIRECTIONS);
    assert_eq!(vr.retreat_wounds_by_round, [2, 3, 4]);
    let volkare_mod = blitz_cfg
        .scoring_config
        .as_ref()
        .unwrap()
        .modules
        .iter()
        .find_map(|m| match m {
            ScoringModuleConfig::Volkare(v) => Some(*v),
            _ => None,
        })
        .unwrap();
    assert_eq!(volkare_mod, legendary_4p.scoring);

    // Legacy serialized JSON without `isBlitz` defaults to false (Epic).
    let mut json = serde_json::to_value(volkares_return_1p().volkare_return.unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("isBlitz");
    let decoded: VolkareReturnConfig = serde_json::from_value(json).unwrap();
    assert!(!decoded.is_blitz);
}

#[test]
fn volkares_return_blitz_setup_bonuses_and_offers() {
    let expected_countryside = [5u32, 6, 8, 10];
    let expected_core = [1u32, 1, 2, 3];
    let all_heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];

    for p in 1..=4 {
        let cfg = match p {
            1 => volkares_return_blitz_1p(),
            2 => volkares_return_blitz_2p(),
            3 => volkares_return_blitz_3p(),
            _ => volkares_return_blitz_4p(),
        };
        assert_eq!(cfg.day_rounds, 2);
        assert_eq!(cfg.night_rounds, 2);
        assert_eq!(cfg.total_rounds, 4);
        assert_eq!(cfg.countryside_tile_count, expected_countryside[p - 1]);
        assert_eq!(cfg.core_tile_count, expected_core[p - 1]);
        assert_eq!(cfg.city_tile_count, 1);
        assert_eq!(cfg.starting_fame, 1);
        assert_eq!(cfg.starting_reputation, 2);
        assert_eq!(cfg.fame_per_level_crossed, 1);
        assert_eq!(cfg.extra_source_dice, 2);
        assert_eq!(cfg.extra_unit_offer_slots, 2);
        assert_eq!(
            cfg.tactic_removal_mode,
            if p == 1 {
                TacticRemovalMode::AllUsed
            } else {
                TacticRemovalMode::None
            }
        );
        assert!(cfg.volkare_return.as_ref().unwrap().is_blitz);

        let deck = create_tile_deck(&cfg, &mut RngState::new(10 + p as u32));
        assert_eq!(deck.countryside.len() as u32, expected_countryside[p - 1]);
        assert_eq!(deck.core.len() as u32, expected_core[p - 1] + 1);

        let state = if p == 1 {
            setup_solo_blitz(20 + p as u32, VolkareDifficultyConfig::default())
        } else {
            setup_coop_blitz(20 + p as u32, &all_heroes[..p], VolkareDifficultyConfig::default())
        };
        assert_eq!(state.players[0].fame, 1);
        assert_eq!(state.players[0].level, 1);
        assert_eq!(state.players[0].reputation, 2);
        assert_eq!(state.source.dice.len(), p + 4);
        assert_eq!(state.offers.units.len(), p + 4);
        assert_eq!(
            state.volkare.as_ref().unwrap().deed_deck.len(),
            16 + COMPETITIVE_SPELL_IDS.len() + 16
        );
    }

    // 4p Blitz on Thrilling: exact MAX_SOURCE_DICE (8) ceiling, 8 unit slots, 6 Indecisive marks.
    let mut state4 = setup_coop_blitz(
        42,
        &all_heroes,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Thrilling,
        },
    );
    assert_eq!(state4.source.dice.len(), MAX_SOURCE_DICE);
    assert_eq!(state4.offers.units.len(), 8);
    let marks_before = &state4.volkare.as_ref().unwrap().indecisive_unit_marks;
    assert_eq!(marks_before.len(), 8);
    for (i, &color) in INDECISIVE_UNIT_COLORS.iter().enumerate() {
        assert_eq!(marks_before[i], Some(color));
    }
    assert_eq!(marks_before[6], None);
    assert_eq!(marks_before[7], None);

    // Round-end refreshes across Rounds 2..=4 preserve all 8 Source dice, 8 unit slots, and 6 Indecisive marks.
    for expected_round in 2..=4 {
        end_round(&mut state4);
        assert_eq!(state4.round, expected_round);
        assert_eq!(state4.source.dice.len(), MAX_SOURCE_DICE);
        assert_eq!(state4.offers.units.len(), 8);
        let marks_after = &state4.volkare.as_ref().unwrap().indecisive_unit_marks;
        assert_eq!(marks_after.len(), 8);
        for (i, &color) in INDECISIVE_UNIT_COLORS.iter().enumerate() {
            assert_eq!(marks_after[i], Some(color));
        }
        assert_eq!(marks_after[6], None);
        assert_eq!(marks_after[7], None);
    }
}

#[test]
fn volkares_return_blitz_level_up_fame_and_cascading() {
    let mut state = setup_solo_blitz(31, VolkareDifficultyConfig::default());
    // Starting Fame 1 does not trigger a false Level 1 -> 2 bonus at setup.
    assert_eq!(state.players[0].fame, 1);
    assert_eq!(state.players[0].level, 1);

    // Crossing Level 2 (threshold 3) grants +1 bonus Fame: 3 -> 4.
    state.players[0].fame = 3;
    process_level_ups_pub(&mut state, 0);
    assert_eq!(state.players[0].level, 2);
    assert_eq!(state.players[0].fame, 4);

    // Cascading: jumping 1 -> 13 crosses Level 2 (3) and Level 3 (8) (+2 -> 15),
    // which lands past Level 4 (14) (+1 -> 16, Level 4).
    let mut cascade = setup_solo_blitz(32, VolkareDifficultyConfig::default());
    cascade.players[0].fame = 13;
    process_level_ups_pub(&mut cascade, 0);
    assert_eq!(cascade.players[0].level, 4);
    assert_eq!(cascade.players[0].fame, 16);
}

#[test]
fn volkares_return_blitz_4round_completion_victory_and_timeout() {
    // 1. Retreat wounds: 2 in Rounds 1-2, 3 in Rounds 3-4.
    for (round, expected_wounds) in [(1u32, 2u32), (2, 2), (3, 3), (4, 3)] {
        let mut state = setup_solo_blitz(50 + round, VolkareDifficultyConfig::default());
        state.round = round;
        let origin = HexCoord::new(0, 0);
        let hero_hex = origin.neighbor(VOLKARE_RETURN_DIRECTIONS.blue);
        state.map.hexes.clear();
        insert_plain_hex(&mut state, origin, None);
        insert_plain_hex(&mut state, hero_hex, None);
        state.players[0].position = Some(hero_hex);
        state.volkare.as_mut().unwrap().position = Some(origin);
        state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
        assert_eq!(
            execute_volkare_turn(&mut state),
            VolkareTurnOutcome::PausedForInteraction
        );
        let attack = state
            .pending_volkare_attack
            .as_ref()
            .expect("expected pending_volkare_attack");
        assert_eq!(
            attack.flee_consequence,
            VolkareFleeConsequence::Penalty {
                wounds_to_hand: expected_wounds,
                reputation_delta: 0,
                fame_delta: 0,
            },
            "wrong retreat wounds in round {round}"
        );
    }

    // 2. Victory scoring in Blitz (Daring/Tight = (30 + 2 * 4) * 1.5 = 57 + 20 city + LowestFame).
    let mut win_state = setup_coop_blitz(
        77,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Daring,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    win_state.players[0].fame = 10;
    win_state.players[1].fame = 18;
    let city = HexCoord::new(9, 9);
    insert_plain_hex(
        &mut win_state,
        city,
        Some(city_site(BasicManaColor::Red, true, false)),
    );
    win_state.volkare.as_mut().unwrap().deed_deck = vec![
        CardId::from(CARD_MARCH),
        CardId::from(CARD_WOUND),
        CardId::from(CARD_RAGE),
        CardId::from(CARD_FIREBALL),
    ];
    remove_volkare_from_map(&mut win_state);
    crate::volkare::record_volkare_combat_result(&mut win_state, 0, true, false, &[]);
    assert_eq!(win_state.final_turns_remaining, Some(3));
    let result = calculate_final_scores(&win_state);
    assert_eq!(result.objective_completed, Some(true));
    let p0_id = win_state.players[0].id.clone();
    let p0 = result
        .player_results
        .iter()
        .find(|s| s.player_id == p0_id.as_str())
        .unwrap();
    assert_eq!(p0.base_score, 10);
    let volkare_mod = p0
        .module_results
        .iter()
        .find(|m| m.module_type == ScoringModuleType::Volkare)
        .unwrap();
    assert_eq!(volkare_mod.points, 57);
    assert!(p0
        .module_results
        .iter()
        .any(|m| m.module_type == ScoringModuleType::ObjectiveCompletion && m.points == 20));
    assert!(p0
        .achievements
        .as_ref()
        .unwrap()
        .category_scores
        .iter()
        .all(|c| !c.has_title && c.title_bonus == 0));

    // 3. Round 4 timeout without defeating Volkare ends the game in defeat.
    let mut timeout_state = setup_coop_blitz(
        88,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    assert_eq!(timeout_state.round, 1);
    end_round(&mut timeout_state);
    assert_eq!(timeout_state.round, 2);
    end_round(&mut timeout_state);
    assert_eq!(timeout_state.round, 3);
    end_round(&mut timeout_state);
    assert_eq!(timeout_state.round, 4);
    assert!(!timeout_state.game_ended);
    let end_res = finish_round_after_tactic_removal(&mut timeout_state);
    assert!(matches!(end_res, EndTurnResult::GameEnded));
    assert!(timeout_state.game_ended);
    assert_eq!(timeout_state.winning_player_id, None);
    let score = timeout_state.final_score_result.as_ref().unwrap();
    assert_eq!(score.objective_completed, Some(false));
    assert!(!score.is_tied);
}

fn insert_terrain_hex(
    state: &mut GameState,
    coord: HexCoord,
    terrain: Terrain,
    site: Option<Site>,
) {
    state.map.hexes.insert(
        coord.key(),
        HexState {
            coord,
            terrain,
            tile_id: TileId::StartingB,
            site,
            rampaging_enemies: ArrayVec::new(),
            enemies: ArrayVec::new(),
            ruins_token: None,
            shield_tokens: Vec::new(),
        },
    );
}

#[test]
fn volkare_withdrawal_prefers_safe_came_from_and_unoccupied_non_ocean_over_ally() {
    // Case A: all candidates_excl are Lakes or ally-occupied while came_from is safe
    // -> must withdraw to safe came_from instead of stacking onto ally.
    let mut state = setup_coop_return(
        150,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let target = origin.neighbor(VOLKARE_RETURN_DIRECTIONS.green); // SE: came_from is NW
    let ally_hex = target.neighbor(HexDirection::NE); // First in HexDirection::ALL
    insert_plain_hex(&mut state, origin, None);
    insert_plain_hex(&mut state, target, None);
    insert_plain_hex(&mut state, ally_hex, None);
    for dir in [HexDirection::E, HexDirection::SE, HexDirection::SW, HexDirection::W] {
        insert_terrain_hex(&mut state, target.neighbor(dir), Terrain::Lake, None);
    }
    state.players[0].position = Some(target);
    state.players[1].position = Some(ally_hex);
    state.volkare.as_mut().unwrap().position = Some(origin);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];

    assert_eq!(
        execute_volkare_turn(&mut state),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state, make_volkare_attack_outcome(0, 1));
    assert_eq!(
        state.players[0].position,
        Some(origin),
        "must withdraw to safe came_from instead of stacking onto ally"
    );

    // Case B: came_from is Lake; candidates_excl has [ally-occupied Plains (NE), Ocean (E),
    // unoccupied unconquered Keep (SE)] -> picks unoccupied non-Ocean hex over ally & Ocean.
    let mut state_b = setup_coop_return(
        151,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state_b.map.hexes.clear();
    let keep_hex = target.neighbor(HexDirection::SE);
    let ocean_hex = target.neighbor(HexDirection::E);
    insert_terrain_hex(&mut state_b, origin, Terrain::Lake, None);
    insert_plain_hex(&mut state_b, target, None);
    insert_plain_hex(&mut state_b, ally_hex, None);
    insert_terrain_hex(&mut state_b, ocean_hex, Terrain::Ocean, None);
    insert_plain_hex(
        &mut state_b,
        keep_hex,
        Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    for dir in [HexDirection::SW, HexDirection::W] {
        insert_terrain_hex(&mut state_b, target.neighbor(dir), Terrain::Lake, None);
    }
    state_b.players[0].position = Some(target);
    state_b.players[1].position = Some(ally_hex);
    state_b.volkare.as_mut().unwrap().position = Some(origin);
    state_b.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];

    assert_eq!(
        execute_volkare_turn(&mut state_b),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state_b, make_volkare_attack_outcome(0, 1));
    assert_eq!(
        state_b.players[0].position,
        Some(keep_hex),
        "must pick unoccupied passable non-Ocean hex over ally-occupied hex and Ocean"
    );

    // Case C (Tier 4): came_from is Lake; candidates_excl has [Ocean (NE), ally-occupied Plains (E)]
    // -> picks ally-occupied Plains rather than Ocean.
    let mut state_c = setup_coop_return(
        152,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state_c.map.hexes.clear();
    let ocean_ne = target.neighbor(HexDirection::NE);
    let ally_e = target.neighbor(HexDirection::E);
    insert_terrain_hex(&mut state_c, origin, Terrain::Lake, None);
    insert_plain_hex(&mut state_c, target, None);
    insert_terrain_hex(&mut state_c, ocean_ne, Terrain::Ocean, None);
    insert_plain_hex(&mut state_c, ally_e, None);
    for dir in [HexDirection::SE, HexDirection::SW, HexDirection::W] {
        insert_terrain_hex(&mut state_c, target.neighbor(dir), Terrain::Lake, None);
    }
    state_c.players[0].position = Some(target);
    state_c.players[1].position = Some(ally_e);
    state_c.volkare.as_mut().unwrap().position = Some(origin);
    state_c.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];

    assert_eq!(
        execute_volkare_turn(&mut state_c),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state_c, make_volkare_attack_outcome(0, 1));
    assert_eq!(
        state_c.players[0].position,
        Some(ally_e),
        "Tier 4 must pick ally-occupied passable hex over Ocean"
    );

    // Case D (Tier 4): candidates_excl has ally-occupied Plains (NE) + Ocean/Lakes, while
    // came_from is an unoccupied passable unconquered Keep -> picks unoccupied came_from
    // rather than stacking onto ally or dropping onto Ocean.
    let mut state_d = setup_coop_return(
        153,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state_d.map.hexes.clear();
    let ally_ne = target.neighbor(HexDirection::NE);
    insert_plain_hex(
        &mut state_d,
        origin,
        Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    insert_plain_hex(&mut state_d, target, None);
    insert_plain_hex(&mut state_d, ally_ne, None);
    insert_terrain_hex(&mut state_d, target.neighbor(HexDirection::E), Terrain::Ocean, None);
    for dir in [HexDirection::SE, HexDirection::SW, HexDirection::W] {
        insert_terrain_hex(&mut state_d, target.neighbor(dir), Terrain::Lake, None);
    }
    state_d.players[0].position = Some(target);
    state_d.players[1].position = Some(ally_ne);
    state_d.volkare.as_mut().unwrap().position = Some(origin);
    state_d.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];

    assert_eq!(
        execute_volkare_turn(&mut state_d),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state_d, make_volkare_attack_outcome(0, 1));
    assert_eq!(
        state_d.players[0].position,
        Some(origin),
        "must pick unoccupied passable came_from over ally-occupied candidates_excl and Ocean"
    );

    // Case E (Tier 6 passable all_candidates): all candidates_excl are Ocean/Lake and
    // came_from is ally-occupied Plains -> picks passable came_from rather than dropping
    // the hero onto impassable Ocean/Lake terrain.
    let mut state_e = setup_coop_return(
        154,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state_e.map.hexes.clear();
    insert_plain_hex(&mut state_e, origin, None);
    insert_plain_hex(&mut state_e, target, None);
    insert_terrain_hex(&mut state_e, target.neighbor(HexDirection::NE), Terrain::Ocean, None);
    for dir in [HexDirection::E, HexDirection::SE, HexDirection::SW, HexDirection::W] {
        insert_terrain_hex(&mut state_e, target.neighbor(dir), Terrain::Lake, None);
    }
    state_e.players[0].position = Some(target);
    state_e.players[1].position = Some(origin);
    state_e.volkare.as_mut().unwrap().position = Some(origin);
    state_e.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];

    assert_eq!(
        execute_volkare_turn(&mut state_e),
        VolkareTurnOutcome::PausedForInteraction
    );
    let _ = on_volkare_attack_finished(&mut state_e, make_volkare_attack_outcome(0, 1));
    assert_eq!(
        state_e.players[0].position,
        Some(origin),
        "must fall back to ally-occupied passable came_from instead of impassable Ocean/Lake"
    );
}

#[test]
fn repro2_boxed_in_coop_volkare_push_onto_ally_hex_recovers_via_declare_rest_and_forced_withdrawal()
{
    let mut state = setup_coop_return(
        160,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state.round_phase = RoundPhase::PlayerTurns;
    for p in &mut state.players {
        p.pending = Default::default();
    }

    // Box in Volkare's destination so all non-ally neighbors (including came_from) are Lakes.
    state.map.hexes.clear();
    let origin = HexCoord::new(0, 0);
    let target = origin.neighbor(VOLKARE_RETURN_DIRECTIONS.green);
    let ally_hex = target.neighbor(HexDirection::NE);
    let safe_escape = ally_hex.neighbor(HexDirection::E);
    insert_terrain_hex(&mut state, origin, Terrain::Lake, None);
    insert_plain_hex(&mut state, target, None);
    insert_plain_hex(&mut state, ally_hex, None);
    insert_plain_hex(&mut state, safe_escape, None);
    for dir in [HexDirection::E, HexDirection::SE, HexDirection::SW, HexDirection::W] {
        insert_terrain_hex(&mut state, target.neighbor(dir), Terrain::Lake, None);
    }

    state.players[0].position = Some(target);
    state.players[0].hand = vec![CardId::from(CARD_WOUND)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[1].position = Some(ally_hex);
    state.volkare.as_mut().unwrap().position = Some(origin);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == VOLKARE_ACTOR_ID)
        .unwrap() as u32;

    // Volkare advances onto Hero 0; Hero 0 flees -> withdraw_heroes_on_volkare_hex pushes
    // Hero 0 onto ally_hex (Tier 4 unavoidable fallback) with an all-Wounds hand.
    assert_eq!(
        execute_volkare_turn(&mut state),
        VolkareTurnOutcome::PausedForInteraction
    );
    let mut undo = UndoStack::new();
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::ResolveVolkareAttack {
            decision: mk_types::legal_action::VolkareAttackDecision::Flee,
        },
        epoch,
    )
    .unwrap();
    assert!(state.pending_volkare_attack.is_none());
    assert_eq!(state.players[0].position, Some(ally_hex));
    assert_eq!(state.players[1].position, Some(ally_hex));
    assert!(
        !state.players[0].hand.is_empty()
            && state.players[0]
                .hand
                .iter()
                .all(|c| c.as_str() == CARD_WOUND),
        "Hero 0 hand must be all Wounds after fleeing"
    );

    // Hero 0 begins turn with all-Wounds hand + non-empty deck on ally's non-exempt hex.
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id == &state.players[0].id)
        .unwrap() as u32;

    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::DeclareRest),
        "DeclareRest must be offered on ally hex when no eligible PvP target exists, got {:?}",
        legal.actions
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();

    let rest_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    let complete = LegalAction::CompleteRest {
        discard_hand_index: Some(0),
    };
    assert!(rest_legal.actions.contains(&complete));
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &complete, epoch).unwrap();

    let wounds_before_end_turn = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let post_rest_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(post_rest_legal.actions.contains(&LegalAction::EndTurn));
    let prev_turn_idx = state.current_player_index;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(
        state.players[0].position,
        Some(safe_escape),
        "EndTurn Forced Withdrawal must BFS-withdraw hero off ally's hex to safe_escape"
    );
    let wounds_after_end_turn = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(
        wounds_after_end_turn,
        wounds_before_end_turn + 1,
        "Forced Withdrawal must add 1 Wound to hand for withdrawing 1 step"
    );
    assert_ne!(
        state.current_player_index, prev_turn_idx,
        "turn must advance cleanly after Forced Withdrawal"
    );
    assert!(!state.game_ended);
}

#[test]
fn coop_standard_rest_on_shared_ally_hex_runs_forced_withdrawal_on_end_turn() {
    let mut state = setup_coop_return(
        161,
        &[Hero::Arythea, Hero::Tovak],
        VolkareDifficultyConfig::default(),
    );
    state.round_phase = RoundPhase::PlayerTurns;
    for p in &mut state.players {
        p.pending = Default::default();
    }

    state.map.hexes.clear();
    let ally_hex = HexCoord::new(1, 0);
    let safe_escape = ally_hex.neighbor(HexDirection::E);
    insert_plain_hex(&mut state, ally_hex, None);
    insert_plain_hex(&mut state, safe_escape, None);

    // Hero 0 shares ally_hex with Hero 1 (pvp_enabled == false) and holds [CARD_MARCH, CARD_WOUND].
    state.players[0].position = Some(ally_hex);
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
    state.players[0].deck = vec![CardId::from(CARD_RAGE)];
    state.players[1].position = Some(ally_hex);
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id == &state.players[0].id)
        .unwrap() as u32;

    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(
        legal.actions.contains(&LegalAction::DeclareRest),
        "Standard Rest must be offered on ally hex when no eligible PvP target exists, got {:?}",
        legal.actions
    );

    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::DeclareRest, epoch).unwrap();

    // Discard CARD_MARCH (index 0), then discard the wound during RestWoundDiscard subset selection.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::CompleteRest {
            discard_hand_index: Some(0),
        },
        epoch,
    )
    .unwrap();
    // Selecting the sole wound auto-confirms RestWoundDiscard and finishes rest.
    let epoch = state.action_epoch;
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::SubsetSelect { index: 0 },
        epoch,
    )
    .unwrap();
    assert!(state.players[0].pending.active.is_none());
    assert!(state.players[0].hand.is_empty());

    let post_rest_legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(post_rest_legal.actions.contains(&LegalAction::EndTurn));
    let prev_turn_idx = state.current_player_index;
    let epoch = state.action_epoch;
    apply_legal_action(&mut state, &mut undo, 0, &LegalAction::EndTurn, epoch).unwrap();

    assert_eq!(
        state.players[0].position,
        Some(safe_escape),
        "Forced Withdrawal must move hero off ally hex after Standard Rest + EndTurn"
    );
    assert!(
        state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND),
        "Forced Withdrawal must add 1 Wound to hand for withdrawing 1 step"
    );
    assert_ne!(state.current_player_index, prev_turn_idx);
}
