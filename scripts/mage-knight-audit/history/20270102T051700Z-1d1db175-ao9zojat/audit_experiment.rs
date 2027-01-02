use arrayvec::ArrayVec;

use mk_data::cards::{CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_MARCH, CARD_RAGE, CARD_WOUND};
use mk_data::enemies::ENEMY_PROWLERS;
use mk_data::enemy_piles::format_enemy_token_id;
use mk_data::scenarios::{
    dungeon_lords_2p, first_reconnaissance, first_reconnaissance_2p, full_conquest_2p,
    full_cooperation_2p, solo_conquest, SCENARIO_DUNGEON_LORDS_2P, SCENARIO_FIRST_RECONNAISSANCE,
    SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_COOPERATION_2P,
    SCENARIO_SOLO_CONQUEST,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_GREAT_START};
use mk_data::units::UNIT_GUARDIAN_GOLEMS;
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::scoring::{calculate_final_scores, calculate_solo_live_score};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, EnemyColor, Hero, RoundPhase, SiteType, Terrain, TileId, UnitState,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyTokenId, PlayerId, TacticId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalAction;
use mk_types::scoring::{AchievementCategory, FinalScoreResult, ScoringModuleType};
use mk_types::state::{Crystals, GameState, HexEnemy, HexState, PlayerFlags, PlayerUnit, Site};

const UNIT_INST_0: &str = "unit_inst_0";
const UNIT_INST_1: &str = "unit_inst_1";

fn checked(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} failed: {err:?}"));
}

fn plain_hex(coord: HexCoord, tile_id: TileId, site: Option<Site>) -> HexState {
    HexState {
        coord,
        terrain: Terrain::Plains,
        tile_id,
        site,
        rampaging_enemies: ArrayVec::new(),
        enemies: ArrayVec::new(),
        ruins_token: None,
        shield_tokens: Vec::new(),
    }
}

fn insert_conquered_city(state: &mut GameState, coord: HexCoord, shields: Vec<PlayerId>) {
    let leader = shields.first().cloned();
    let mut hex = plain_hex(
        coord,
        TileId::Core5GreenCity,
        Some(Site {
            site_type: SiteType::City,
            owner: leader,
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Green),
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    hex.shield_tokens = shields;
    state.map.hexes.insert(coord.key(), hex);
}

fn insert_site_with_shields(
    state: &mut GameState,
    coord: HexCoord,
    site_type: SiteType,
    shields: Vec<PlayerId>,
) {
    let mut hex = plain_hex(
        coord,
        TileId::Countryside1,
        Some(Site {
            site_type,
            owner: shields.first().cloned(),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    hex.shield_tokens = shields;
    state.map.hexes.insert(coord.key(), hex);
}

fn make_unit(instance_id: &str, unit_id: &str, level: u8) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn clear_player_scoring_zones(state: &mut GameState) {
    state.map.hexes.clear();
    for p in &mut state.players {
        p.fame = 0;
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        p.units.clear();
        p.attached_banners.clear();
        p.crystals = Crystals::default();
        p.faction_tokens.clear();
    }
}

fn cat_score(
    res: &FinalScoreResult,
    player_idx: usize,
    cat: AchievementCategory,
) -> (i32, i32, bool, bool) {
    let c = res.player_results[player_idx]
        .achievements
        .as_ref()
        .expect("achievements enabled")
        .category_scores
        .iter()
        .find(|s| s.category == cat)
        .expect("category present");
    (c.base_points, c.title_bonus, c.has_title, c.is_tied)
}

fn module_pts(res: &FinalScoreResult, player_idx: usize, kind: ScoringModuleType) -> i32 {
    res.player_results[player_idx]
        .module_results
        .iter()
        .find(|m| m.module_type == kind)
        .map_or(0, |m| m.points)
}

fn defeat_single_enemy_in_melee(state: &mut GameState, undo: &mut UndoStack, player_idx: usize) {
    // Advance RangedSiege -> Block -> AssignDamage -> Attack, then kill enemy_0 in Melee.
    checked(state, undo, player_idx, &LegalAction::EndCombatPhase); // -> Block
    checked(state, undo, player_idx, &LegalAction::EndCombatPhase); // -> AssignDamage
    checked(state, undo, player_idx, &LegalAction::EndCombatPhase); // -> Attack

    state.players[player_idx].combat_accumulator.attack.normal = 10;
    state.players[player_idx]
        .combat_accumulator
        .attack
        .normal_elements
        .physical = 10;
    checked(state, undo, player_idx, &LegalAction::SubsetSelect { index: 0 });
    if state.players[player_idx].pending.has_active() {
        checked(state, undo, player_idx, &LegalAction::SubsetConfirm);
    }
    checked(state, undo, player_idx, &LegalAction::ResolveAttack);
    checked(state, undo, player_idx, &LegalAction::EndCombatPhase); // finish combat
}

/// Control 1: Hand-score 2P Full Conquest city leadership tie-break (earliest shield wins),
/// incremental single-item pricing (+2 Spell, +2 Artifact, +2 Unit, -2 Wound), and exact
/// 2-player overall score tie (`is_tied == true`, `winning_player_id == None`).
#[test]
fn control_hand_scored_2p_city_tiebreak_incremental_pricing_and_overall_tie() {
    let mut state = create_multiplayer_game(
        101,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    clear_player_scoring_zones(&mut state);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();

    // City 1: 1 shield each, P0 placed earliest -> P0 leads (+7), P1 participates (+4).
    insert_conquered_city(&mut state, HexCoord::new(10, 0), vec![p0.clone(), p1.clone()]);
    // City 2: P1 solo -> P1 leads (+7). Total CityConquest: P0 = 7, P1 = 4+7 = 11 + 5 title = 16.
    insert_conquered_city(&mut state, HexCoord::new(20, 0), vec![p1.clone()]);

    // Give both players non-zero items in every non-wound category to isolate exact deltas.
    state.players[0].fame = 19; // 19 + 7 (city) = 26 base+city
    state.players[1].fame = 10; // 10 + 16 (city+title) = 26 base+city
    state.players[0].deck = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_HORN_OF_WRATH)];
    state.players[1].deck = vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_HORN_OF_WRATH)];
    state.players[0].units.push(make_unit(UNIT_INST_0, UNIT_GUARDIAN_GOLEMS, 2));
    state.players[1].units.push(make_unit(UNIT_INST_1, UNIT_GUARDIAN_GOLEMS, 2));
    insert_site_with_shields(&mut state, HexCoord::new(1, 0), SiteType::Keep, vec![p0.clone()]);
    insert_site_with_shields(&mut state, HexCoord::new(2, 0), SiteType::Keep, vec![p1.clone()]);
    insert_site_with_shields(&mut state, HexCoord::new(3, 0), SiteType::AncientRuins, vec![p0.clone()]);
    insert_site_with_shields(&mut state, HexCoord::new(4, 0), SiteType::AncientRuins, vec![p1.clone()]);

    let baseline = calculate_final_scores(&state);
    assert_eq!(module_pts(&baseline, 0, ScoringModuleType::CityConquest), 7);
    assert_eq!(module_pts(&baseline, 1, ScoringModuleType::CityConquest), 16);
    // Both players tied identically on all 5 positive categories (each 2 base + 1 tied title = 3)
    // and 0 wounds -> 5 * 3 = 15 achievement points each. Total: 26 + 15 = 41 each.
    assert_eq!(baseline.player_results[0].total_score, 41);
    assert_eq!(baseline.player_results[1].total_score, 41);
    assert!(baseline.is_tied, "equal 2P total scores must report is_tied");

    // Add 1 Spell to P0: P0 Knowledge goes 2+1=3 -> 4+3=7 (+4 delta); P1 goes 2+1=3 -> 2+0=2 (-1 delta).
    let mut plus_spell = state.clone();
    plus_spell.players[0].deck.push(CardId::from(CARD_FIREBALL));
    let res_spell = calculate_final_scores(&plus_spell);
    assert_eq!(cat_score(&res_spell, 0, AchievementCategory::GreatestKnowledge), (4, 3, true, false));
    assert_eq!(cat_score(&res_spell, 1, AchievementCategory::GreatestKnowledge), (2, 0, false, false));
    assert_eq!(res_spell.player_results[0].total_score, 45);
    assert_eq!(res_spell.player_results[1].total_score, 40);
    assert!(!res_spell.is_tied);

    // Add 1 Wound to P1: P1 Beating goes 0 -> -2 + -3 = -5.
    let mut plus_wound = state.clone();
    plus_wound.players[1].deck.push(CardId::from(CARD_WOUND));
    let res_wound = calculate_final_scores(&plus_wound);
    assert_eq!(cat_score(&res_wound, 0, AchievementCategory::GreatestBeating), (0, 0, false, false));
    assert_eq!(cat_score(&res_wound, 1, AchievementCategory::GreatestBeating), (-2, -3, true, false));
    assert_eq!(res_wound.player_results[1].total_score, 36);
}

/// Control 2: Non-zero ties award +1 in Loot/Leader/Conqueror/Adventurer, and zero ties
/// award 0 in GreatestKnowledge and GreatestBeating.
#[test]
fn control_nonzero_achievement_ties_and_knowledge_beating_zero_ties() {
    let mut state = create_multiplayer_game(
        102,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    clear_player_scoring_zones(&mut state);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();

    // Zero ties in Knowledge and Beating.
    let zero_res = calculate_final_scores(&state);
    assert_eq!(cat_score(&zero_res, 0, AchievementCategory::GreatestKnowledge), (0, 0, false, false));
    assert_eq!(cat_score(&zero_res, 1, AchievementCategory::GreatestKnowledge), (0, 0, false, false));
    assert_eq!(cat_score(&zero_res, 0, AchievementCategory::GreatestBeating), (0, 0, false, false));
    assert_eq!(cat_score(&zero_res, 1, AchievementCategory::GreatestBeating), (0, 0, false, false));

    // Non-zero ties in Loot, Leader, Conqueror, Adventurer.
    state.players[0].deck.push(CardId::from(CARD_HORN_OF_WRATH));
    state.players[1].deck.push(CardId::from(CARD_HORN_OF_WRATH));
    state.players[0].units.push(make_unit(UNIT_INST_0, UNIT_GUARDIAN_GOLEMS, 2));
    state.players[1].units.push(make_unit(UNIT_INST_1, UNIT_GUARDIAN_GOLEMS, 2));
    insert_site_with_shields(&mut state, HexCoord::new(1, 0), SiteType::Keep, vec![p0.clone()]);
    insert_site_with_shields(&mut state, HexCoord::new(2, 0), SiteType::Keep, vec![p1.clone()]);
    insert_site_with_shields(&mut state, HexCoord::new(3, 0), SiteType::AncientRuins, vec![p0]);
    insert_site_with_shields(&mut state, HexCoord::new(4, 0), SiteType::AncientRuins, vec![p1]);

    let nonzero_res = calculate_final_scores(&state);
    for cat in [
        AchievementCategory::GreatestLoot,
        AchievementCategory::GreatestLeader,
        AchievementCategory::GreatestConqueror,
        AchievementCategory::GreatestAdventurer,
    ] {
        assert_eq!(cat_score(&nonzero_res, 0, cat), (2, 1, true, true));
        assert_eq!(cat_score(&nonzero_res, 1, cat), (2, 1, true, true));
    }
}

/// Control 3: In 2P Full Conquest, a last-player capture of the final city:
/// (A) mid-round grants `players.len() + 1` countdown turns so both players (including the
/// capturing player) get 1 more turn; and
/// (B) on the final turn of an announced round ends immediately at the round boundary while
/// crediting the capturing player's City Conquest + Greatest City Conqueror points.
#[test]
fn control_full_conquest_last_player_capture_grants_final_turn_and_stops_at_round_end() {
    let build_capture_state = |round_announced: bool| {
        let mut state = create_multiplayer_game(
            103,
            &[Hero::Tovak, Hero::Arythea],
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        state.round_phase = RoundPhase::PlayerTurns;
        state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
        state.current_player_index = 1; // P1 is last in round order.
        state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
        state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
        state.map.walls.clear();
        state.map.hexes.clear();

        let p0_pos = HexCoord::new(0, 0);
        let p1_pos = HexCoord::new(1, 0);
        let city2_pos = HexCoord::new(2, 0);
        state.map.hexes.insert(p0_pos.key(), plain_hex(p0_pos, TileId::StartingA, None));
        state.map.hexes.insert(p1_pos.key(), plain_hex(p1_pos, TileId::StartingA, None));
        // City 1 already conquered by P0 (1 shield).
        let p0_id = state.players[0].id.clone();
        insert_conquered_city(&mut state, HexCoord::new(-2, 0), vec![p0_id]);
        // City 2 unconquered with 1 defender (Prowlers) adjacent to P1.
        let mut city2 = plain_hex(
            city2_pos,
            TileId::Core6BlueCity,
            Some(Site {
                site_type: SiteType::City,
                owner: None,
                is_conquered: false,
                is_burned: false,
                is_secret: false,
                city_color: Some(BasicManaColor::Blue),
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        city2.enemies.push(HexEnemy {
            token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1)),
            color: EnemyColor::Green,
            is_revealed: true,
        });
        state.map.hexes.insert(city2_pos.key(), city2);

        state.players[0].position = Some(p0_pos);
        state.players[1].position = Some(p1_pos);
        state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        state.players[0].deck = vec![CardId::from(CARD_MARCH)];
        state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
        state.players[1].deck = vec![CardId::from(CARD_MARCH)];
        state.players[1].move_points = 4;

        if round_announced {
            state.end_of_round_announced_by = Some(state.players[0].id.clone());
            state.players_with_final_turn = vec![state.players[1].id.clone()];
        }
        (state, city2_pos)
    };

    // Part A: Mid-round capture -> final_turns_remaining == Some(3), P0 then P1 each get 1 turn.
    let (mut mid, city2_pos) = build_capture_state(false);
    let mut undo = UndoStack::new();
    checked(&mut mid, &mut undo, 1, &LegalAction::Move { target: city2_pos, cost: 2 });
    defeat_single_enemy_in_melee(&mut mid, &mut undo, 1);
    assert!(mid.scenario_end_triggered);
    assert_eq!(mid.final_turns_remaining, Some(3));
    checked(&mut mid, &mut undo, 1, &LegalAction::EndTurn); // 3 -> 2, advances to P0
    assert!(!mid.game_ended);
    assert_eq!(mid.final_turns_remaining, Some(2));
    // P0 takes final turn
    checked(
        &mut mid,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_MARCH) },
    );
    checked(&mut mid, &mut undo, 0, &LegalAction::EndTurn); // 2 -> 1, advances to P1
    assert!(!mid.game_ended);
    assert_eq!(mid.final_turns_remaining, Some(1));
    // P1 (capturing player) takes their 1 final turn
    checked(
        &mut mid,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_MARCH) },
    );
    checked(&mut mid, &mut undo, 1, &LegalAction::EndTurn); // 1 -> 0 -> GameEnded
    assert!(mid.game_ended);
    let res_mid = mid.final_score_result.as_ref().expect("final score");
    assert_eq!(res_mid.objective_completed, Some(true));
    // P0 leads City 1 (7), P1 leads City 2 (7) -> tied Greatest City Conqueror (+2 each) = 9 each.
    assert_eq!(module_pts(res_mid, 0, ScoringModuleType::CityConquest), 9);
    assert_eq!(module_pts(res_mid, 1, ScoringModuleType::CityConquest), 9);

    // Part B: Last-player capture on final turn of an announced round ends immediately at round end.
    let (mut eor, city2_pos_b) = build_capture_state(true);
    let mut undo_b = UndoStack::new();
    checked(&mut eor, &mut undo_b, 1, &LegalAction::Move { target: city2_pos_b, cost: 2 });
    defeat_single_enemy_in_melee(&mut eor, &mut undo_b, 1);
    checked(&mut eor, &mut undo_b, 1, &LegalAction::EndTurn);
    assert!(eor.game_ended, "round end during final turns must end game immediately");
    let res_eor = eor.final_score_result.as_ref().expect("final score");
    assert_eq!(res_eor.objective_completed, Some(true));
    assert_eq!(module_pts(res_eor, 0, ScoringModuleType::CityConquest), 9);
    assert_eq!(module_pts(res_eor, 1, ScoringModuleType::CityConquest), 9);
}

/// Control 4: Solo Conquest final turn (`final_turns_remaining == Some(1)`) with empty hand &
/// empty deck uses `ForfeitTurn`, keeps `end_of_round_announced_by == None`, preserves the `+5`
/// Time Efficiency bonus, and matches `calculate_solo_live_score` before and after adding a Spell.
#[test]
fn control_solo_conquest_final_turn_forfeit_preserves_unannounced_time_efficiency_and_live_parity() {
    let mut state = create_solo_game_with_scenario(
        104,
        Hero::Tovak,
        solo_conquest(),
        SCENARIO_SOLO_CONQUEST,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.round = 4; // 2 early rounds -> +60
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].flags = PlayerFlags::empty();
    state.end_of_round_announced_by = None;
    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(1);
    let p0 = state.players[0].id.clone();
    insert_conquered_city(&mut state, HexCoord::new(50, 0), vec![p0.clone()]);
    insert_conquered_city(&mut state, HexCoord::new(60, 0), vec![p0]);
    let dummy_cards = state.dummy_player.as_ref().unwrap().deck.len() as i32;

    let live_before = calculate_solo_live_score(&state);
    state.players[0].discard.push(CardId::from(CARD_FIREBALL));
    let live_after = calculate_solo_live_score(&state);
    assert_eq!(live_after.total_score - live_before.total_score, 2);

    let mut undo = UndoStack::new();
    checked(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn);
    assert!(state.game_ended);
    assert!(state.end_of_round_announced_by.is_none());
    let final_res = state.final_score_result.as_ref().expect("final score");
    assert_eq!(final_res.player_results[0].total_score, live_after.total_score);
    assert_eq!(
        module_pts(final_res, 0, ScoringModuleType::TimeEfficiency),
        2 * 30 + dummy_cards + 5,
        "Solo Conquest final turn forfeit must preserve +5 unannounced Time Efficiency bonus"
    );
}

/// Control 5: Solo Conquest round-limit defeat (`objective_completed == Some(false)`) sets
/// `winning_player_id == None`.
#[test]
fn control_solo_conquest_round_limit_failure_sets_no_winner() {
    let mut state = create_solo_game_with_scenario(
        105,
        Hero::Tovak,
        solo_conquest(),
        SCENARIO_SOLO_CONQUEST,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.round = state.scenario_config.total_rounds;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].flags = PlayerFlags::empty();

    let mut undo = UndoStack::new();
    checked(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn);
    assert!(state.game_ended);
    let res = state.final_score_result.as_ref().expect("final score");
    assert_eq!(res.objective_completed, Some(false));
    assert_eq!(state.winning_player_id, None);
}

/// Bug 1 (High — Achievement 0-point tie bonuses):
/// In `scoring.rs:255, 261, 267, 273`, `zero_tie_exception` is `false` for `GreatestLoot`,
/// `GreatestLeader`, `GreatestConqueror`, and `GreatestAdventurer` (only `true` for
/// `GreatestKnowledge` and `GreatestBeating`). Two competitive players tied at `0` base points
/// receive free `+1` title bonuses in Full Conquest (and `+2` for Greatest Dungeon Crawler in
/// Dungeon Lords!), violating rulebook p.12 ("except if the tie is between players who scored no
/// Fame in this category").
#[test]
fn bug_zero_tie_achievements_award_free_title_bonus_in_loot_leader_conqueror_adventurer() {
    let mut fc = create_multiplayer_game(
        201,
        &[Hero::Tovak, Hero::Arythea],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    clear_player_scoring_zones(&mut fc);
    let fc_res = calculate_final_scores(&fc);
    for cat in [
        AchievementCategory::GreatestLoot,
        AchievementCategory::GreatestLeader,
        AchievementCategory::GreatestConqueror,
        AchievementCategory::GreatestAdventurer,
    ] {
        assert_eq!(
            cat_score(&fc_res, 0, cat),
            (0, 0, false, false),
            "Full Conquest 0-0 tie in {cat:?} must award 0 title bonus and no title"
        );
    }

    let mut dl = create_multiplayer_game(
        202,
        &[Hero::Tovak, Hero::Arythea],
        dungeon_lords_2p(),
        SCENARIO_DUNGEON_LORDS_2P,
    );
    clear_player_scoring_zones(&mut dl);
    let dl_res = calculate_final_scores(&dl);
    assert_eq!(
        cat_score(&dl_res, 0, AchievementCategory::GreatestAdventurer),
        (0, 0, false, false),
        "Dungeon Lords 0-0 tie in Greatest Dungeon Crawler must not award +2 free points"
    );
}

/// Bug 2 (High — First Reconnaissance `CityRevealed` robs the revealing player of their final turn):
/// Rulebook `First Reconnaissance` Scenario End: "When a player reveals a city, all players
/// (including themselves) have one last turn." `movement.rs:3065` sets
/// `final_turns_remaining = Some(state.players.len() as u32)` (2) instead of `players.len() + 1` (3),
/// ending the game after P1's turn and giving the revealing player P0 zero final turns!
#[test]
fn bug_first_reconnaissance_city_reveal_robs_revealing_player_of_final_turn() {
    let mut state = create_multiplayer_game(
        203,
        &[Hero::Tovak, Hero::Arythea],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state.players[0].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[0].deck = vec![CardId::from(CARD_MARCH)];
    state.players[1].hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_RAGE)];
    state.players[1].deck = vec![CardId::from(CARD_MARCH)];

    // Empty countryside deck so the next Explore reveals the City tile from core deck.
    state.map.tile_deck.countryside.clear();
    state.map.tile_deck.core = vec![TileId::Core5GreenCity];

    // Place P0 on a frontier hex adjacent to an unfilled tile slot with 4 Move points.
    let mut explore_action = None;
    let hex_coords: Vec<HexCoord> = state.map.hexes.values().map(|h| h.coord).collect();
    for coord in hex_coords {
        state.players[0].position = Some(coord);
        state.players[0].move_points = 4;
        if let Some(act) = enumerate_legal_actions(&state, 0)
            .actions
            .into_iter()
            .find(|a| matches!(a, LegalAction::Explore { .. }))
        {
            explore_action = Some(act);
            break;
        }
    }
    let explore = explore_action.expect("reachable Explore action on initial map");

    let mut undo = UndoStack::new();
    checked(&mut state, &mut undo, 0, &explore);
    assert!(state.scenario_end_triggered, "revealing city must trigger scenario end");

    // P0 finishes revealing turn (PlayCardBasic + EndTurn).
    checked(
        &mut state,
        &mut undo,
        0,
        &LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_MARCH) },
    );
    checked(&mut state, &mut undo, 0, &LegalAction::EndTurn);
    assert!(!state.game_ended);

    // P1 takes their 1 final turn (PlayCardBasic + EndTurn).
    checked(
        &mut state,
        &mut undo,
        1,
        &LegalAction::PlayCardBasic { hand_index: 0, card_id: CardId::from(CARD_MARCH) },
    );
    checked(&mut state, &mut undo, 1, &LegalAction::EndTurn);

    assert!(
        !state.game_ended,
        "First Reconnaissance must still grant the revealing player P0 their 1 final turn (final_turns_remaining={:?})",
        state.final_turns_remaining
    );
}

/// Bug 3 (Medium-High — Multiplayer `AnnounceEndOfRound` on final scenario turn strips `+5` Time Efficiency):
/// In 2P `Full Cooperation` on the final scenario turn (`scenario_end_triggered == true`,
/// `final_turns_remaining == Some(1)`), if the final player starts with empty hand & empty deck,
/// their only legal turn-end action is `AnnounceEndOfRound` (`turn_flow.rs:572`), which sets
/// `end_of_round_announced_by = Some(P0)` right before `consume_final_turn` ends the game —
/// stripping the `+5` "End of Round not announced" Time Efficiency bonus that Solo Conquest
/// explicitly preserves (`end_turn.rs:588`).
#[test]
fn bug_coop_final_turn_announce_end_of_round_strips_unannounced_time_efficiency_bonus() {
    let mut state = create_multiplayer_game(
        204,
        &[Hero::Tovak, Hero::Arythea],
        full_cooperation_2p(),
        SCENARIO_FULL_COOPERATION_2P,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.round = 4; // 2 early rounds -> +60
    state.turn_order = vec![state.players[0].id.clone(), state.players[1].id.clone()];
    state.current_player_index = 0;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.players[1].selected_tactic = Some(TacticId::from(TACTIC_GREAT_START));
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].flags = PlayerFlags::empty();
    state.end_of_round_announced_by = None;
    state.scenario_end_triggered = true;
    state.final_turns_remaining = Some(1);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();
    insert_conquered_city(&mut state, HexCoord::new(50, 0), vec![p0.clone()]);
    insert_conquered_city(&mut state, HexCoord::new(60, 0), vec![p1]);
    insert_conquered_city(&mut state, HexCoord::new(70, 0), vec![p0]);
    let dummy_cards = state.dummy_player.as_ref().unwrap().deck.len() as i32;

    let legal = enumerate_legal_actions(&state, 0).actions;
    assert!(
        legal.contains(&LegalAction::AnnounceEndOfRound)
            && !legal.contains(&LegalAction::ForfeitTurn)
            && !legal.contains(&LegalAction::EndTurn),
        "empty-hand/empty-deck multiplayer player on final turn is forced into AnnounceEndOfRound; got {legal:?}"
    );

    let mut undo = UndoStack::new();
    checked(&mut state, &mut undo, 0, &LegalAction::AnnounceEndOfRound);
    assert!(state.game_ended);
    let res = state.final_score_result.as_ref().expect("final score");
    assert_eq!(
        module_pts(res, 0, ScoringModuleType::TimeEfficiency),
        2 * 30 + dummy_cards + 5,
        "Full Cooperation final turn with empty hand & deck must preserve +5 unannounced Time Efficiency bonus (matching Solo Conquest)"
    );
}

/// Bug 4 (Medium — Solo First Reconnaissance round-limit defeat declares player winner):
/// In Solo First Reconnaissance (`ScenarioEndTrigger::CityRevealed`), running out of rounds
/// without revealing the City produces `objective_completed == Some(false)`, yet
/// `end_turn.rs:1915-1934` omits `CityRevealed` from `objective_failed`, setting
/// `winning_player_id = Some("player_0")`!
#[test]
fn bug_solo_first_reconnaissance_round_limit_defeat_declares_player_winner() {
    let mut state = create_solo_game_with_scenario(
        205,
        Hero::Tovak,
        first_reconnaissance(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    place_initial_tiles(&mut state);
    state.round_phase = RoundPhase::PlayerTurns;
    state.round = state.scenario_config.total_rounds;
    state.players[0].selected_tactic = Some(TacticId::from(TACTIC_EARLY_BIRD));
    state.turn_order = vec![state.players[0].id.clone()];
    state.current_player_index = 0;
    state.players[0].hand.clear();
    state.players[0].deck.clear();
    state.players[0].flags = PlayerFlags::empty();
    assert!(!state.scenario_end_triggered);

    let mut undo = UndoStack::new();
    checked(&mut state, &mut undo, 0, &LegalAction::ForfeitTurn);
    assert!(state.game_ended);
    let res = state.final_score_result.as_ref().expect("final score");
    assert_eq!(res.objective_completed, Some(false));
    assert_eq!(
        state.winning_player_id, None,
        "Solo First Reconnaissance defeat (objective_completed == Some(false)) must not declare player_0 the winner"
    );
}
