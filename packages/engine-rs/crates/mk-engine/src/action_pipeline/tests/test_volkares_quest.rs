//! Integration tests for Volkare's Quest (#508).

use super::*;
use crate::end_turn::{end_round, finish_volkare_turn_and_advance};
use crate::movement::is_safe_space;
use crate::scoring::calculate_final_scores;
use crate::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use crate::volkare::{
    execute_volkare_turn, record_volkare_combat_result, remove_unit_offer_at,
    remove_volkare_from_map, VolkareTurnOutcome, INDECISIVE_UNIT_COLORS, VOLKARE_ACTOR_ID,
};
use mk_data::cards::{CARD_FIREBALL, CARD_MARCH, CARD_RAGE, CARD_WOUND};
use mk_data::offers::COMPETITIVE_SPELL_IDS;
use mk_data::scenarios::{
    apply_volkare_quest_difficulty, get_scenario, volkare_quest_difficulty_params,
    volkares_quest_1p, volkares_quest_4p, SCENARIO_VOLKARES_QUEST_1P,
    SCENARIO_VOLKARES_QUEST_2P, SCENARIO_VOLKARES_QUEST_3P, SCENARIO_VOLKARES_QUEST_4P,
};
use mk_data::skills::is_interactive_skill;
use mk_data::tiles::create_tile_deck;
use mk_types::hex::HexCoord;
use mk_types::rng::RngState;
use mk_types::scoring::ScoringModuleType;

fn setup_solo_quest(seed: u32, difficulty: VolkareDifficultyConfig) -> GameState {
    let mut cfg = volkares_quest_1p();
    apply_volkare_quest_difficulty(&mut cfg, 1, difficulty);
    let mut state =
        create_solo_game_with_scenario(seed, Hero::Norowas, cfg, SCENARIO_VOLKARES_QUEST_1P);
    place_initial_tiles(&mut state);
    state
}

fn setup_coop_quest(seed: u32, heroes: &[Hero], difficulty: VolkareDifficultyConfig) -> GameState {
    let id = match heroes.len() {
        2 => SCENARIO_VOLKARES_QUEST_2P,
        3 => SCENARIO_VOLKARES_QUEST_3P,
        4 => SCENARIO_VOLKARES_QUEST_4P,
        n => panic!("unexpected player count {n}"),
    };
    let mut cfg = get_scenario(id).expect("volkare quest scenario must exist");
    apply_volkare_quest_difficulty(&mut cfg, heroes.len(), difficulty);
    let mut state = create_multiplayer_game(seed, heroes, cfg, id);
    place_initial_tiles(&mut state);
    state
}

#[test]
fn volkares_quest_setup_and_difficulty_tables() {
    let expected_city = [
        [3, 4, 4, 5], // Daring
        [4, 4, 5, 5], // Heroic
        [4, 5, 5, 6], // Legendary
    ];
    let expected_volkare = [
        [8, 14, 20, 26],
        [10, 18, 26, 34],
        [14, 26, 38, 50],
    ];
    let expected_base = [30, 40, 50];
    let expected_wounds = [20, 16, 12];
    let expected_fearful = [
        [1, 2, 3, 4], // Fair
        [2, 3, 4, 5], // Tight
        [3, 4, 5, 6], // Thrilling
    ];
    let expected_mult = [1.0f32, 1.5, 2.0];

    for (ci, combat) in [
        VolkareCombatLevel::Daring,
        VolkareCombatLevel::Heroic,
        VolkareCombatLevel::Legendary,
    ]
    .into_iter()
    .enumerate()
    {
        for (ri, race) in [
            VolkareRaceLevel::Fair,
            VolkareRaceLevel::Tight,
            VolkareRaceLevel::Thrilling,
        ]
        .into_iter()
        .enumerate()
        {
            for players in 1..=4usize {
                let p = volkare_quest_difficulty_params(
                    players,
                    VolkareDifficultyConfig {
                        combat_level: combat,
                        race_level: race,
                    },
                );
                assert_eq!(p.city_level, expected_city[ci][players - 1]);
                assert_eq!(p.volkare_level, expected_volkare[ci][players - 1]);
                assert_eq!(p.volkare_deck_wounds, expected_wounds[ri]);
                assert_eq!(p.fearful_unit_count, expected_fearful[ri][players - 1]);
                assert_eq!(p.scoring.base_bonus, expected_base[ci]);
                assert_eq!(p.scoring.points_per_card, 2);
                assert!((p.scoring.race_multiplier - expected_mult[ri]).abs() < f32::EPSILON);
            }
        }
    }

    // Solo Heroic/Tight default setup
    let mut state = setup_solo_quest(42, VolkareDifficultyConfig {
        combat_level: VolkareCombatLevel::Heroic,
        race_level: VolkareRaceLevel::Tight,
    });
    assert!(state.dummy_player.is_none());
    assert_eq!(state.scenario_config.extra_source_dice, 1);
    assert_eq!(state.scenario_config.extra_unit_offer_slots, 1);
    assert_eq!(state.scenario_config.tactic_removal_mode, TacticRemovalMode::AllUsed);
    assert_eq!(state.source.dice.len(), 4); // 1 + 2 + 1
    assert_eq!(state.offers.units.len(), 4); // 1 + 2 + 1
    assert!(state.volkare_quest.is_some());
    assert_eq!(state.volkare_quest.as_ref().unwrap().portal_coord, HexCoord::new(0, 0));

    let volkare = state.volkare.as_ref().unwrap();
    assert_eq!(volkare.movement_mode, VolkareMovementMode::Moving);
    assert_eq!(volkare.position, Some(VOLKARE_QUEST_CAMP_COORD));
    assert_eq!(volkare.deed_deck.len(), 16 + COMPETITIVE_SPELL_IDS.len() + 16);
    assert_eq!(volkare.slowdown_kills, 0);
    assert_eq!(
        volkare.indecisive_unit_marks,
        vec![Some(ManaColor::Red), Some(ManaColor::Blue), None, None]
    );
    // Competitive spells removed from player deck/offer, interactive skills removed from hero.
    assert!(COMPETITIVE_SPELL_IDS.iter().all(|&id| {
        !state.decks.spell_deck.iter().any(|c| c.as_str() == id)
            && !state.offers.spells.iter().any(|c| c.as_str() == id)
    }));
    assert!(state.players[0]
        .remaining_hero_skills
        .iter()
        .all(|s| !is_interactive_skill(s.as_str())));

    // CoreVolkare placed at setup must NOT unlock Elite units on Round 1 -> 2.
    assert!(state
        .map
        .tiles
        .iter()
        .any(|t| t.tile_id == TileId::CoreVolkare && t.revealed));
    assert_eq!(state.map.tiles.len(), 5); // StartingB + 3 Countryside + CoreVolkare
    let elite_ids = state.decks.elite_unit_deck.clone();
    end_round(&mut state);
    assert_eq!(state.round, 2);
    assert_eq!(state.offers.units.len(), 4);
    assert!(
        state.offers.units.iter().all(|u| !elite_ids.contains(u)),
        "pre-placed CoreVolkare must not trigger Elite unit dealing on Round 1 -> 2"
    );

    // 4p Thrilling: 6 Fearful Unit slots fit inside the 7-slot offer after Round 1 -> 2 refresh,
    // and Lost Legion Countryside12 appears in the 4p tile pool.
    let mut state_4p = setup_coop_quest(
        7,
        &[Hero::Norowas, Hero::Tovak, Hero::Arythea, Hero::Goldyx],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Thrilling,
        },
    );
    assert_eq!(state_4p.scenario_config.tactic_removal_mode, TacticRemovalMode::None);
    assert_eq!(state_4p.offers.units.len(), 7);
    assert_eq!(
        state_4p.volkare.as_ref().unwrap().indecisive_unit_marks.len(),
        7
    );
    assert_eq!(
        state_4p
            .volkare
            .as_ref()
            .unwrap()
            .indecisive_unit_marks
            .iter()
            .filter(|m| m.is_some())
            .count(),
        6
    );
    end_round(&mut state_4p);
    assert_eq!(state_4p.offers.units.len(), 7);
    assert_eq!(
        state_4p
            .volkare
            .as_ref()
            .unwrap()
            .indecisive_unit_marks
            .iter()
            .filter_map(|m| *m)
            .collect::<Vec<_>>(),
        INDECISIVE_UNIT_COLORS.to_vec()
    );

    let cfg_4p = volkares_quest_4p();
    let saw_cs12 = (1..=64u32).any(|seed| {
        let deck = create_tile_deck(&cfg_4p, &mut RngState::new(seed));
        deck.countryside.contains(&TileId::Countryside12)
    });
    assert!(saw_cs12, "4p Volkare's Quest must draw from Lost Legion pool including Countryside12");

    // Predefined Quest tile_deck.core shuffles Cities together with non-city Core tiles.
    let saw_city_before_last = (1..=64u32).any(|seed| {
        let deck = create_tile_deck(&cfg_4p, &mut RngState::new(seed));
        deck.core
            .iter()
            .take(deck.core.len() - cfg_4p.city_tile_count as usize)
            .any(|&t| mk_data::tiles::is_city_tile(t))
    });
    assert!(
        saw_city_before_last,
        "Volkare's Quest must shuffle City tiles into the CoreAny pile instead of fixing them at the bottom"
    );
}

#[test]
fn volkares_quest_predefined_explore_and_volkare_over_unrevealed() {
    let mut state = setup_solo_quest(
        11,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let initial_hex_count = state.map.hexes.len();
    let initial_tile_count = state.map.tiles.len();

    // Green Action steps W from (15, -10) -> (14, -10), which is on an unrevealed slot.
    let v = state.volkare.as_mut().unwrap();
    v.deed_deck = vec![CardId::from(CARD_MARCH)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert_eq!(
        state.volkare.as_ref().unwrap().position,
        Some(HexCoord::new(14, -10))
    );
    assert_eq!(state.map.hexes.len(), initial_hex_count, "Volkare must not populate unrevealed hexes");
    assert_eq!(state.map.tiles.len(), initial_tile_count, "Volkare must not reveal predefined tiles");

    // Player standing at edge of revealed (1, -3) can Explore an adjacent unrevealed predefined slot.
    let target_slot = HexCoord::new(4, -5);
    assert!(!state.map.tile_slots[&target_slot.key()].filled);
    state.players[0].position = Some(HexCoord::new(2, -4));
    state.players[0].move_points = 2;
    let mut undo = UndoStack::new();
    let legal = enumerate_legal_actions_with_undo(&state, 0, &undo);
    assert!(legal.actions.contains(&LegalAction::Explore {
        target_center: target_slot
    }));
    apply_legal_action(
        &mut state,
        &mut undo,
        0,
        &LegalAction::Explore {
            target_center: target_slot,
        },
        legal.epoch,
    )
    .unwrap();
    assert!(state.map.tile_slots[&target_slot.key()].filled);
    assert_eq!(state.map.hexes.len(), initial_hex_count + 7);
    assert_eq!(state.map.tiles.len(), initial_tile_count + 1);
}

#[test]
fn volkares_quest_fearful_units_scare_off_without_army_growth() {
    let mut state = setup_solo_quest(
        21,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Thrilling, // 3 fearful slots: Red, Blue, Green
        },
    );
    let army_before = state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.len();
    let offer_before = state.offers.units.clone();
    let unit_deck_before = state.decks.unit_deck.clone();
    let elite_deck_before = state.decks.elite_unit_deck.clone();

    // Find a seed whose mana die roll matches Blue (index 1).
    let matching_seed = (1..1000u32)
        .find(|&seed| {
            let mut probe = RngState::new(seed);
            ManaColor::roll(&mut probe) == ManaColor::Blue
        })
        .unwrap();
    state.rng = RngState::new(matching_seed);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_WOUND)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);

    assert_eq!(
        state.volkare.as_ref().unwrap().army.as_ref().unwrap().tokens.len(),
        army_before,
        "Wound in Volkare's Quest must not add gray tokens to Volkare's army"
    );
    assert_eq!(state.offers.units.len(), offer_before.len() - 1);
    assert_eq!(state.decks.unit_deck, unit_deck_before);
    assert_eq!(state.decks.elite_unit_deck, elite_deck_before);

    // Recruiting / removing shifts remaining marks index-locked so Blue is now gone.
    assert_eq!(
        state.volkare.as_ref().unwrap().indecisive_unit_marks,
        vec![Some(ManaColor::Red), Some(ManaColor::Green), None]
    );
    let offer_len_after = state.offers.units.len();
    state.rng = RngState::new(matching_seed); // rolls Blue again — already removed!
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_WOUND)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert_eq!(state.offers.units.len(), offer_len_after);

    // Removing index 0 via remove_unit_offer_at removes Red without shifting Green onto slot 0.
    let _ = remove_unit_offer_at(&mut state, 0);
    assert_eq!(
        state.volkare.as_ref().unwrap().indecisive_unit_marks,
        vec![Some(ManaColor::Green), None]
    );
}

#[test]
fn volkares_quest_portal_closing_and_portal_win() {
    // 2p: player_0 on Portal gets eliminated at distance 3 while player_1 survives,
    // and current_player_index stays pinned to VOLKARE_ACTOR_ID.
    let mut state = setup_coop_quest(
        33,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let portal = HexCoord::new(0, 0);
    state.players[0].position = Some(portal);
    state.players[1].position = Some(HexCoord::new(1, 0));
    state.current_player_index = state
        .turn_order
        .iter()
        .position(|id| id.as_str() == VOLKARE_ACTOR_ID)
        .unwrap() as u32;
    assert_eq!(state.current_player_index, 2);

    // Place Volkare at (4, 0) (dist 4); Green Action steps W to (3, 0) (dist 3 -> closes Portal).
    state.volkare.as_mut().unwrap().position = Some(HexCoord::new(4, 0));
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert!(state.portal_closed);
    assert!(!state.game_ended);
    assert!(state.players[0].flags.contains(PlayerFlags::ELIMINATED));
    assert_eq!(state.players[0].position, None);
    assert_eq!(state.turn_order.len(), 2);
    assert_eq!(
        state.turn_order[state.current_player_index as usize].as_str(),
        VOLKARE_ACTOR_ID
    );
    // Closed Portal now enforces the 1-player limit.
    state.players[1].position = Some(portal);
    assert!(
        !is_safe_space(&state, 0, portal),
        "closed Portal occupied by another hero must no longer allow stacking"
    );

    // 1p instant loss when closing the Portal eliminates the sole player.
    let mut solo = setup_solo_quest(
        34,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    solo.players[0].position = Some(portal);
    solo.volkare.as_mut().unwrap().position = Some(HexCoord::new(4, 0));
    solo.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];
    execute_volkare_turn(&mut solo);
    assert!(solo.portal_closed);
    assert!(solo.game_ended);
    assert_eq!(solo.winning_player_id, None);
    assert_eq!(
        solo.final_score_result.as_ref().unwrap().objective_completed,
        Some(false)
    );

    // 2-step Spell (or empty-deck Frenzy) starting adjacent to Portal wins in a single turn.
    let mut frenzy = setup_coop_quest(
        35,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    frenzy.players[0].position = Some(HexCoord::new(1, 0));
    frenzy.players[1].position = Some(HexCoord::new(2, 0));
    frenzy.volkare.as_mut().unwrap().position = Some(HexCoord::new(1, -1));
    frenzy.volkare.as_mut().unwrap().deed_deck.clear();
    execute_volkare_turn(&mut frenzy);
    assert!(frenzy.game_ended);
    assert!(frenzy.volkare_quest.as_ref().unwrap().volkare_won);
    assert_eq!(frenzy.winning_player_id, None);
    assert_eq!(
        frenzy.final_score_result.as_ref().unwrap().objective_completed,
        Some(false)
    );
}

#[test]
fn volkares_quest_red_action_and_spell_targeting() {
    let mut state = setup_coop_quest(
        44,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.round = 3; // Round pair 3..=4 -> retreat penalty = 3 wounds.
    state.round_phase = RoundPhase::PlayerTurns;
    let volkare_pos = HexCoord::new(5, -2);
    state.volkare.as_mut().unwrap().position = Some(volkare_pos);
    state.players[0].position = Some(HexCoord::new(5, -1)); // dist 1
    state.players[0].fame = 10;
    state.players[1].position = Some(HexCoord::new(6, -2)); // dist 1
    state.players[1].fame = 25; // higher fame -> targeted!
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_RAGE)];

    assert_eq!(
        execute_volkare_turn(&mut state),
        VolkareTurnOutcome::PausedForInteraction
    );
    // Volkare does not move on Red Action/Spell.
    assert_eq!(state.volkare.as_ref().unwrap().position, Some(volkare_pos));
    let attack = state.pending_volkare_attack.as_ref().unwrap();
    assert_eq!(attack.target_player_idx, 1);
    assert!(attack.can_flee);
    assert_eq!(
        attack.flee_consequence,
        VolkareFleeConsequence::Penalty {
            wounds_to_hand: 3,
            reputation_delta: 0,
            fame_delta: 0,
        }
    );
    state.pending_volkare_attack = None;
    state.players[1].pending.active = None;

    // Red Spell falls back to distance 2 when no Hero is adjacent, triggering coop defense if 2 share the hex.
    let shared_dist2 = HexCoord::new(7, -2);
    state.players[0].position = Some(shared_dist2);
    state.players[1].position = Some(shared_dist2);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_FIREBALL)];
    assert_eq!(
        execute_volkare_turn(&mut state),
        VolkareTurnOutcome::PausedForInteraction
    );
    assert_eq!(state.volkare.as_ref().unwrap().position, Some(volkare_pos));
    assert!(state.pending_volkare_coop.is_some());
}

#[test]
fn volkares_quest_slowdown_accumulation_and_discard() {
    let mut state = setup_coop_quest(
        51,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    // 2p threshold = 4.
    record_volkare_combat_result(&mut state, 3, false, false, &[]);
    assert_eq!(state.volkare.as_ref().unwrap().slowdown_kills, 3);
    assert!(!state.volkare.as_ref().unwrap().round_order_token_flipped);

    // 2 more kills -> 5 >= 4 -> flips token and resets to 0 (no surplus carryover).
    record_volkare_combat_result(&mut state, 2, false, false, &[]);
    assert_eq!(state.volkare.as_ref().unwrap().slowdown_kills, 0);
    assert!(state.volkare.as_ref().unwrap().round_order_token_flipped);

    // Slowed Volkare turn flips token back without drawing a Deed card.
    let deck_len = state.volkare.as_ref().unwrap().deed_deck.len();
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert!(!state.volkare.as_ref().unwrap().round_order_token_flipped);
    assert_eq!(state.volkare.as_ref().unwrap().deed_deck.len(), deck_len);

    // Unspent kill expires at start of Volkare's next unflipped turn.
    record_volkare_combat_result(&mut state, 1, false, false, &[]);
    assert_eq!(state.volkare.as_ref().unwrap().slowdown_kills, 1);
    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::Completed);
    assert_eq!(state.volkare.as_ref().unwrap().slowdown_kills, 0);
    assert_eq!(state.volkare.as_ref().unwrap().deed_deck.len(), deck_len - 1);
}

#[test]
fn volkares_quest_defeat_final_turns_and_scoring() {
    // 1. Assault with 1 eliminated player in 2p -> surviving (1) + 1 = 2 final turns.
    let mut assault = setup_coop_quest(
        61,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    assault.players[1].flags.insert(PlayerFlags::ELIMINATED);
    remove_volkare_from_map(&mut assault);
    record_volkare_combat_result(&mut assault, 1, true, false, &[]);
    assert!(assault.scenario_end_triggered);
    assert_eq!(assault.final_turns_remaining, Some(2));

    // 2. Full-Turn Defense in 2p clears ROUND_ORDER_TOKEN_FLIPPED | TOOK_TURN_IN_ADVANCE
    //    and leaves surviving (2) final turns so the defender still takes a post-victory turn.
    let mut defense = setup_coop_quest(
        62,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    defense.players[0].flags.insert(
        PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED | PlayerFlags::TOOK_TURN_IN_ADVANCE,
    );
    defense.pending_volkare_attack = Some(PendingVolkareAttack {
        target_player_idx: 0,
        troop_token_ids: Vec::new(),
        phase: VolkareAttackPhase::InFullTurn,
        can_flee: true,
        flee_consequence: VolkareFleeConsequence::None,
        pre_rolled_die: None,
        combat_outcome: None,
    });
    remove_volkare_from_map(&mut defense);
    record_volkare_combat_result(&mut defense, 1, true, true, &[0]);
    assert_eq!(defense.final_turns_remaining, Some(2));
    assert!(!defense.players[0]
        .flags
        .contains(PlayerFlags::ROUND_ORDER_TOKEN_FLIPPED));
    assert!(!defense.players[0]
        .flags
        .contains(PlayerFlags::TOOK_TURN_IN_ADVANCE));
    let _ = finish_volkare_turn_and_advance(&mut defense);
    assert_eq!(defense.final_turns_remaining, Some(2));

    // 3. Scoring across race multipliers: LowestFame + CoopBestOnly (0 titles) + 5/city + Volkare module.
    for (race, mult, expected_volkare_pts) in [
        (VolkareRaceLevel::Fair, 1.0, 50),      // (40 + 2*5) * 1.0 = 50
        (VolkareRaceLevel::Tight, 1.5, 75),     // (40 + 2*5) * 1.5 = 75
        (VolkareRaceLevel::Thrilling, 2.0, 100), // (40 + 2*5) * 2.0 = 100
    ] {
        let mut s = setup_coop_quest(
            63,
            &[Hero::Norowas, Hero::Tovak],
            VolkareDifficultyConfig {
                combat_level: VolkareCombatLevel::Heroic,
                race_level: race,
            },
        );
        s.players[0].fame = 12;
        s.players[1].fame = 28;
        s.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH); 5];
        remove_volkare_from_map(&mut s);
        let city_coord = HexCoord::new(20, 0);
        s.map.hexes.insert(
            city_coord.key(),
            HexState {
                coord: city_coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core5GreenCity,
                site: Some(Site {
                    site_type: SiteType::City,
                    owner: Some(s.players[0].id.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::Green),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: arrayvec::ArrayVec::new(),
                enemies: arrayvec::ArrayVec::new(),
                ruins_token: None,
                shield_tokens: vec![s.players[0].id.clone()],
            },
        );

        let result = calculate_final_scores(&s);
        assert_eq!(result.objective_completed, Some(true));
        let p0 = &result.player_results[0];
        assert_eq!(p0.base_score, 12, "LowestFame must pick 12 over 28");
        assert!(
            p0.achievements
                .as_ref()
                .unwrap()
                .category_scores
                .iter()
                .all(|c| !c.has_title && c.title_bonus == 0),
            "CoopBestOnly must award 0 titles"
        );
        let obj = p0
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::ObjectiveCompletion)
            .unwrap();
        assert_eq!(obj.points, 5);
        let volk = p0
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::Volkare)
            .unwrap();
        assert_eq!(volk.points, expected_volkare_pts, "multiplier {mult}");
    }
}

#[test]
fn volkares_quest_client_state_mirrors_slowdown_and_portal_state() {
    let mut state = setup_solo_quest(
        71,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.volkare.as_mut().unwrap().slowdown_kills = 1;
    state.portal_closed = true;

    let client = crate::client_state::to_client_state(&state, &state.players[0].id);
    assert_eq!(client.volkare.as_ref().unwrap().slowdown_kills, 1);
    let cq = client.volkare_quest.as_ref().expect("volkare_quest client projection");
    assert_eq!(cq.portal_coord, HexCoord::new(0, 0));
    assert!(cq.portal_closed);
    assert_eq!(cq.fearful_unit_slots, vec![ManaColor::Red, ManaColor::Blue]);
    assert!(!cq.volkare_won);
}

#[test]
fn volkares_quest_portal_close_via_advance_past_non_player_turns_no_panic() {
    // Reproduces F1: turn_order = [P0, VOLKARE, P1]; P0 ends turn (current_player_index = 0,
    // next_turn_idx = 1). Volkare closes the Portal and eliminates P0, shrinking turn_order to
    // [VOLKARE, P1]. Must not panic on stale turn_order_len and must advance cleanly to P1.
    let mut state = setup_coop_quest(
        81,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    let p0_id = state.players[0].id.clone();
    let p1_id = state.players[1].id.clone();
    state.turn_order = vec![p0_id.clone(), PlayerId::from(VOLKARE_ACTOR_ID), p1_id.clone()];
    state.current_player_index = 0;
    state.players[0].position = Some(HexCoord::new(0, 0));
    state.players[1].position = Some(HexCoord::new(1, 0));
    state.volkare.as_mut().unwrap().position = Some(HexCoord::new(4, 0));
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH)];

    let mut next_turn_idx = 1;
    crate::end_turn::advance_past_non_player_turns(&mut state, &mut next_turn_idx, None);

    assert!(state.portal_closed);
    assert!(state.players[0].flags.contains(PlayerFlags::ELIMINATED));
    assert_eq!(
        state.turn_order,
        vec![PlayerId::from(VOLKARE_ACTOR_ID), p1_id.clone()]
    );
    assert_eq!(
        state.turn_order[next_turn_idx], p1_id,
        "next_turn_idx must advance cleanly to P1 after P0 is removed"
    );
}

#[test]
fn volkares_quest_red_tiebreak_uses_volkare_slot_not_stale_current_player_index() {
    // Reproduces F4: turn_order = [P0, P1, VOLKARE]; P1 ends turn (current_player_index = 1,
    // next_turn_idx = 2). Tied on distance (1) and fame (10), true cyclic order after VOLKARE (2)
    // must pick P0 (index 0), not P1 (index 1).
    let mut state = setup_coop_quest(
        82,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let volkare_pos = HexCoord::new(5, -2);
    state.volkare.as_mut().unwrap().position = Some(volkare_pos);
    state.players[0].position = Some(HexCoord::new(5, -1));
    state.players[0].fame = 10;
    state.players[1].position = Some(HexCoord::new(6, -2));
    state.players[1].fame = 10;
    state.current_player_index = 1; // stale previous player P1
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_RAGE)];

    let mut next_turn_idx = 2;
    crate::end_turn::advance_past_non_player_turns(&mut state, &mut next_turn_idx, None);

    let attack = state.pending_volkare_attack.as_ref().expect("Red attack must pause");
    assert_eq!(attack.target_player_idx, 0, "cyclic tie-break after VOLKARE must select P0");
}

#[test]
fn volkares_quest_coop_defense_decline_applies_retreat_wounds_to_all_defenders() {
    // Reproduces F2: declining a cooperative defense against Volkare's Red attack in Quest
    // applies the round's retreat wound penalty to every non-eliminated defender on the hex.
    let mut state = setup_coop_quest(
        83,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.round = 3; // Round pair 3..=4 -> retreat penalty = 3 wounds.
    state.wound_pile_count = Some(10);
    state.round_phase = RoundPhase::PlayerTurns;
    let volkare_pos = HexCoord::new(5, -2);
    let shared_hex = HexCoord::new(6, -2);
    state.volkare.as_mut().unwrap().position = Some(volkare_pos);
    state.players[0].position = Some(shared_hex);
    state.players[1].position = Some(shared_hex);
    state.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_RAGE)];

    assert_eq!(execute_volkare_turn(&mut state), VolkareTurnOutcome::PausedForInteraction);
    let coordinator_idx = state.pending_volkare_coop.as_ref().unwrap().proposer_idx;
    let wounds_before_0 = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let wounds_before_1 = state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();

    crate::volkare_coop::apply_decline_volkare_coop_defense(&mut state, coordinator_idx).unwrap();

    assert!(state.pending_volkare_coop.is_none());
    let wounds_after_0 = state.players[0]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    let wounds_after_1 = state.players[1]
        .hand
        .iter()
        .filter(|c| c.as_str() == CARD_WOUND)
        .count();
    assert_eq!(wounds_after_0, wounds_before_0 + 3);
    assert_eq!(wounds_after_1, wounds_before_1 + 3);
    assert_eq!(state.wound_pile_count, Some(4));
}

#[test]
fn volkares_quest_end_combat_records_slowdown_kills_end_to_end() {
    // Verifies real combat_end::end_combat wiring records Volkare troop kills in slowdown_kills
    // without calling record_volkare_combat_result directly.
    let mut state = setup_coop_quest(
        84,
        &[Hero::Norowas, Hero::Tovak],
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Heroic,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    state.round_phase = RoundPhase::PlayerTurns;
    let volkare_pos = state.volkare.as_ref().unwrap().position.unwrap();
    state.players[0].position = Some(volkare_pos);
    let first_troop_id = state
        .volkare
        .as_ref()
        .unwrap()
        .army
        .as_ref()
        .unwrap()
        .tokens[0]
        .token_id
        .clone();
    let second_troop_id = state
        .volkare
        .as_ref()
        .unwrap()
        .army
        .as_ref()
        .unwrap()
        .tokens[1]
        .token_id
        .clone();

    crate::combat::execute_enter_volkare_combat(
        &mut state,
        0,
        crate::combat::VolkareCombatOptions {
            troop_token_ids: vec![first_troop_id.clone(), second_troop_id],
            combat_hex_coord: Some(volkare_pos),
            ..Default::default()
        },
    )
    .unwrap();
    let enemy = state
        .combat
        .as_mut()
        .unwrap()
        .enemies
        .iter_mut()
        .find(|e| matches!(&e.origin, CombatEnemyOrigin::VolkareTroop { token_id } if *token_id == first_troop_id))
        .unwrap();
    enemy.is_defeated = true;

    super::super::combat_end::end_combat(&mut state, 0);

    assert_eq!(state.volkare.as_ref().unwrap().slowdown_kills, 1);
    assert!(!state.volkare.as_ref().unwrap().round_order_token_flipped);
}
