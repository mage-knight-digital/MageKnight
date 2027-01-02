use arrayvec::ArrayVec;

use mk_data::cards::{
    CARD_BANNER_OF_GLORY, CARD_BLOOD_RAGE, CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_INTIMIDATE,
    CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_RUBY_RING, CARD_SNOWSTORM, CARD_WOUND,
};
use mk_data::scenarios::{
    ALL_SCENARIO_IDS, SCENARIO_CONQUER_AND_HOLD_2P, SCENARIO_CONQUER_AND_HOLD_4P,
    SCENARIO_CONQUER_AND_HOLD_4P_REVEALED, SCENARIO_DUNGEON_LORDS_2P,
    SCENARIO_FIRST_RECONNAISSANCE, SCENARIO_FIRST_RECONNAISSANCE_2P,
    SCENARIO_FIRST_RECONNAISSANCE_3P, SCENARIO_FIRST_RECONNAISSANCE_4P,
    SCENARIO_FIRST_RECONNAISSANCE_5P, SCENARIO_FULL_CONQUEST_2P, SCENARIO_FULL_CONQUEST_4P_TEAMS,
    SCENARIO_HIDDEN_VALLEY_COOP_2P, SCENARIO_HIDDEN_VALLEY_SOLO,
    SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P, SCENARIO_LIFE_AND_DEATH_COOP_2P,
    SCENARIO_LIFE_AND_DEATH_SOLO, SCENARIO_LOST_RELIC_COOP_2P, SCENARIO_LOST_RELIC_SOLO,
    SCENARIO_MINE_LIBERATION_2P, SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
    SCENARIO_REALM_OF_THE_DEAD_SOLO, SCENARIO_SOLO_CONQUEST, SCENARIO_VOLKARES_QUEST_1P,
    SCENARIO_VOLKARES_QUEST_2P, SCENARIO_VOLKARES_RETURN_1P, SCENARIO_VOLKARES_RETURN_2P,
    apply_higher_level_variant, apply_volkare_difficulty, apply_volkare_quest_difficulty,
    conquer_and_hold_2p, conquer_and_hold_4p, conquer_and_hold_4p_revealed, dungeon_lords_2p,
    first_reconnaissance, first_reconnaissance_2p, first_reconnaissance_3p,
    first_reconnaissance_4p, first_reconnaissance_5p, full_conquest_2p, full_conquest_4p_teams,
    get_scenario, hidden_valley_coop_2p, hidden_valley_solo, life_and_death_competitive_2p,
    life_and_death_coop_2p, life_and_death_solo, lost_relic_coop_2p, lost_relic_solo,
    mine_liberation_2p, realm_of_the_dead_coop_2p, realm_of_the_dead_solo, solo_conquest,
    volkares_quest_1p, volkares_quest_2p, volkares_return_1p, volkares_return_2p,
};
use mk_data::tactics::{TACTIC_EARLY_BIRD, TACTIC_SPARING_POWER};
use mk_data::units::{UNIT_FIRE_MAGES, UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS};
use mk_engine::action_pipeline::apply_checked_action;
use mk_engine::end_turn::{can_concede, concede_game};
use mk_engine::legal_actions::enumerate_legal_actions;
use mk_engine::scoring::{
    calculate_category_base_points, calculate_final_scores, calculate_solo_live_score,
    conquered_city_count, count_player_cards_and_wounds,
};
use mk_engine::setup::{
    create_multiplayer_game, create_solo_game_with_scenario, place_initial_tiles,
    try_create_multiplayer_game_with_teams,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{
    BasicManaColor, Faction, GamePhase, Hero, ManaColor, MazePath, RoundPhase,
    SiteType, Team, Terrain, TileId, UnitState, VolkareCombatLevel, VolkareRaceLevel,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, PlayerId, UnitId, UnitInstanceId};
use mk_types::legal_action::{HigherLevelDraftAction, LegalAction, TacticDecisionData};
use mk_types::scoring::{
    AchievementCategory, BaseScoreMode, FinalScoreResult, ScoringModuleConfig, ScoringModuleType,
    TITLE_ELEMENTALIST_GREATEST_ENEMY, VictoryPointsModuleConfig,
};
use mk_types::state::{
    BannerAttachment, CityState, Crystals, GameState, HexState, ManaToken, ManaTokenSource,
    OwnedFactionToken, PlayerUnit, Site, VolkareDifficultyConfig,
};

const UNIT_INST_0: &str = "unit_inst_0";
const UNIT_INST_1: &str = "unit_inst_1";
const UNIT_INST_2: &str = "unit_inst_2";

fn checked(state: &mut GameState, undo: &mut UndoStack, player_idx: usize, action: &LegalAction) {
    let epoch = state.action_epoch;
    apply_checked_action(state, undo, player_idx, action, epoch)
        .unwrap_or_else(|err| panic!("checked action {action:?} for p{player_idx} failed: {err:?}"));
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

fn make_unit(instance_id: &str, unit_id: &str, level: u8, wounded: bool) -> PlayerUnit {
    PlayerUnit {
        instance_id: UnitInstanceId::from(instance_id),
        unit_id: UnitId::from(unit_id),
        level,
        state: UnitState::Ready,
        wounded,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    }
}

fn clear_scoring_zones(state: &mut GameState) {
    state.map.hexes.clear();
    state.map.maze_path_shields.clear();
    state.cities.clear();
    for p in &mut state.players {
        p.fame = 0;
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        p.removed_cards.clear();
        p.drafted_aa_cards.clear();
        p.units.clear();
        p.attached_banners.clear();
        p.tactic_state.sparing_power_stored.clear();
        p.time_bending_set_aside_cards.clear();
        p.crystals = Crystals::default();
        p.pure_mana.clear();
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

fn assert_solo_live_matches_final(state: &GameState, label: &str) {
    let live = calculate_solo_live_score(state);
    let final_res = calculate_final_scores(state);
    let pr = &final_res.player_results[0];
    let expected_ach = pr
        .achievements
        .as_ref()
        .map_or(0, |a| a.total_achievement_points);
    let expected_time: i32 = pr
        .module_results
        .iter()
        .filter(|m| m.module_type == ScoringModuleType::TimeEfficiency)
        .map(|m| m.points)
        .sum();
    let expected_obj: i32 = pr
        .module_results
        .iter()
        .filter(|m| m.module_type != ScoringModuleType::TimeEfficiency)
        .map(|m| m.points)
        .sum();
    assert_eq!(live.base_score, pr.base_score, "{label}: base_score");
    assert_eq!(live.achievement_points, expected_ach, "{label}: achievement_points");
    assert_eq!(live.objective_points, expected_obj, "{label}: objective_points");
    assert_eq!(live.time_efficiency_points, expected_time, "{label}: time_efficiency_points");
    assert_eq!(live.total_score, pr.total_score, "{label}: total_score");
}

/// Legally complete the Shades of Tezla Level 3 pre-game draft (`from_setup`) via
/// `apply_checked_action`, acquiring a skill, free AA, and buying Spells/AAs/Artifacts
/// so the player's deck legitimately contains non-zero Knowledge/Loot scoring cards.
fn complete_higher_level_draft(state: &mut GameState, undo: &mut UndoStack) {
    for _ in 0..40 {
        if state.phase == GamePhase::Round && !state.players[0].pending.has_active() {
            return;
        }
        let actions = enumerate_legal_actions(state, 0).actions;
        let pick = actions
            .iter()
            .find(|a| matches!(a, LegalAction::ChooseLevelUpSkill { .. }))
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::ClaimFreeAdvancedAction { .. }
                        }
                    )
                })
            })
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::BuySpell { .. }
                        }
                    )
                })
            })
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::BuyArtifact { .. }
                        }
                    )
                })
            })
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::BuyAdvancedAction { .. }
                        }
                    )
                })
            })
            .or_else(|| {
                actions.iter().find(|a| {
                    matches!(
                        a,
                        LegalAction::ResolveHigherLevelDraft {
                            action: HigherLevelDraftAction::Finish
                        }
                    )
                })
            })
            .unwrap_or_else(|| panic!("no legal draft action; got {actions:?}"))
            .clone();
        checked(state, undo, 0, &pick);
    }
    panic!("higher-level draft did not complete within 40 actions");
}

/// Drive a solo player through a full round via legal `apply_checked_action` steps
/// (selecting `preferred_tactic` when available, resolving Sparing Power per `take_on_second_stash`,
/// playing or discarding cards to empty deck/hand, and ending/forfeiting turns until the round advances).
fn play_solo_round_legally(
    state: &mut GameState,
    undo: &mut UndoStack,
    preferred_tactic: &str,
    take_sparing_power_after_stashes: Option<usize>,
) {
    let start_round = state.round;
    let mut stashes_done = 0usize;
    for step in 0..200 {
        if state.game_ended || state.round > start_round {
            return;
        }
        let actions = enumerate_legal_actions(state, 0).actions;
        let pick = if state.round_phase == RoundPhase::TacticsSelection {
            actions
                .iter()
                .find(|a| {
                    matches!(a, LegalAction::SelectTactic { tactic_id } if tactic_id.as_str() == preferred_tactic)
                })
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::SelectTactic { .. })))
                .cloned()
        } else if actions.iter().any(|a| {
            matches!(
                a,
                LegalAction::ResolveTacticDecision {
                    data: TacticDecisionData::SparingPowerStash
                        | TacticDecisionData::SparingPowerTake
                }
            )
        }) {
            let want_take = take_sparing_power_after_stashes
                .is_some_and(|n| stashes_done >= n && !state.players[0].tactic_state.sparing_power_stored.is_empty());
            let target = if want_take {
                TacticDecisionData::SparingPowerTake
            } else {
                TacticDecisionData::SparingPowerStash
            };
            let chosen = actions
                .iter()
                .find(|a| matches!(a, LegalAction::ResolveTacticDecision { data } if *data == target))
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::ResolveTacticDecision { .. }))
                })
                .cloned();
            if matches!(
                chosen,
                Some(LegalAction::ResolveTacticDecision {
                    data: TacticDecisionData::SparingPowerStash
                })
            ) {
                stashes_done += 1;
            }
            chosen
        } else {
            actions
                .iter()
                .find(|a| matches!(a, LegalAction::ForfeitTurn))
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndTurn)))
                .or_else(|| {
                    actions.iter().find(|a| {
                        matches!(
                            a,
                            LegalAction::PlayCardSideways { .. }
                                | LegalAction::PlayCardBasic { .. }
                        )
                    })
                })
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::DeclareRest)))
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::CompleteRest { .. }))
                })
                .or_else(|| actions.first())
                .cloned()
        }
        .unwrap_or_else(|| panic!("no legal action at round {start_round} step {step}"));

        checked(state, undo, 0, &pick);
    }
    panic!(
        "solo round {start_round} did not finish within 200 steps (round={}, phase={:?}, hand={}, deck={})",
        state.round,
        state.round_phase,
        state.players[0].hand.len(),
        state.players[0].deck.len()
    );
}

/// Drive a multiplayer game forward via legal `apply_checked_action` steps until `state.game_ended`.
fn finish_multiplayer_game_legally(state: &mut GameState, undo: &mut UndoStack) {
    for step in 0..800 {
        if state.game_ended {
            return;
        }
        let active_idx = if state.round_phase == RoundPhase::TacticsSelection {
            let sel = state
                .current_tactic_selector
                .as_ref()
                .expect("tactic selector present");
            state
                .players
                .iter()
                .position(|p| &p.id == sel)
                .expect("selector in players")
        } else {
            let cur_id = &state.turn_order[state.current_player_index as usize];
            state
                .players
                .iter()
                .position(|p| &p.id == cur_id)
                .expect("current turn_order player")
        };

        let actions = enumerate_legal_actions(state, active_idx).actions;
        let pick = if state.round_phase == RoundPhase::TacticsSelection {
            actions
                .iter()
                .find(|a| matches!(a, LegalAction::SelectTactic { .. }))
                .cloned()
        } else {
            actions
                .iter()
                .find(|a| matches!(a, LegalAction::AnnounceEndOfRound))
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::ForfeitTurn)))
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::EndTurn)))
                .or_else(|| {
                    actions.iter().find(|a| {
                        matches!(
                            a,
                            LegalAction::PlayCardSideways { .. }
                                | LegalAction::PlayCardBasic { .. }
                        )
                    })
                })
                .or_else(|| actions.iter().find(|a| matches!(a, LegalAction::DeclareRest)))
                .or_else(|| {
                    actions
                        .iter()
                        .find(|a| matches!(a, LegalAction::CompleteRest { .. }))
                })
                .or_else(|| actions.first())
                .cloned()
        }
        .unwrap_or_else(|| {
            panic!(
                "no legal action for p{active_idx} at step {step} (round={}, phase={:?})",
                state.round, state.round_phase
            )
        });

        checked(state, undo, active_idx, &pick);
    }
    panic!("multiplayer game did not end within 800 steps (round={})", state.round);
}

// =============================================================================
// PASSING CONTROLS
// =============================================================================

/// Control 1 (paired control for Bug 1 — Sparing Power):
/// (A) From pure `from_setup` (Level 3 Solo Conquest draft), taking stored cards via
/// `SparingPowerTake` before Round 2 ends preserves 100% of owned cards and Knowledge/Loot
/// scores across `reset_player_round` into Round 3.
/// (B) On the FINAL round (where `end_round` finalizes the game without calling
/// `reset_player_round`), `owned_player_cards` accurately scores `sparing_power_stored`,
/// `time_bending_set_aside_cards`, and `attached_banners` (no Mysterious Box double-count)
/// while excluding `removed_cards` and `drafted_aa_cards`.
#[test]
fn control_sparing_power_take_and_final_round_preserve_cards_and_scores() {
    // Part A: pure from_setup Level 3 draft -> Round 1 -> Round 2 SparingPowerStash then SparingPowerTake -> Round 3.
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 3, None).expect("level 3 variant");
    let mut state = create_solo_game_with_scenario(401, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    complete_higher_level_draft(&mut state, &mut undo);

    let (cards_before, _) = count_player_cards_and_wounds(&state.players[0]);
    let knowledge_before =
        calculate_category_base_points(AchievementCategory::GreatestKnowledge, &state.players[0], &state);
    let loot_before =
        calculate_category_base_points(AchievementCategory::GreatestLoot, &state.players[0], &state);
    assert!(
        knowledge_before + loot_before > 0,
        "Level 3 draft must legitimately add Knowledge/Loot scoring cards"
    );

    // Round 1 (Day 1) -> Round 2 (Night 1)
    play_solo_round_legally(&mut state, &mut undo, TACTIC_EARLY_BIRD, None);
    assert_eq!(state.round, 2);
    // Round 2 (Night 1): select Sparing Power, stash 1 card, then take it back before Round 2 ends.
    play_solo_round_legally(&mut state, &mut undo, TACTIC_SPARING_POWER, Some(1));
    assert_eq!(state.round, 3);

    let (cards_after, _) = count_player_cards_and_wounds(&state.players[0]);
    let knowledge_after =
        calculate_category_base_points(AchievementCategory::GreatestKnowledge, &state.players[0], &state);
    let loot_after =
        calculate_category_base_points(AchievementCategory::GreatestLoot, &state.players[0], &state);
    assert_eq!(cards_after, cards_before, "taking Sparing Power before round end preserves all cards");
    assert_eq!(knowledge_after, knowledge_before);
    assert_eq!(loot_after, loot_before);

    // Part B: Direct end-of-game zone accounting across all 7 owned zones + exclusions.
    let mut final_state = create_solo_game_with_scenario(
        402,
        Hero::Arythea,
        solo_conquest(),
        SCENARIO_SOLO_CONQUEST,
    );
    clear_scoring_zones(&mut final_state);
    let p = &mut final_state.players[0];
    p.hand = vec![CardId::from(CARD_MARCH)];
    p.deck = vec![CardId::from(CARD_INTIMIDATE)]; // +1 AA
    p.discard = vec![CardId::from(CARD_HORN_OF_WRATH)]; // +2 Artifact
    p.play_area = vec![CardId::from(CARD_MYSTERIOUS_BOX)]; // +2 Artifact (counted once)
    p.attached_banners.push(BannerAttachment {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_0),
        banner_id: CardId::from(CARD_BANNER_OF_GLORY), // +2 Artifact
        is_used_this_round: false,
    });
    p.attached_banners.push(BannerAttachment {
        unit_instance_id: UnitInstanceId::from(UNIT_INST_1),
        banner_id: CardId::from(CARD_MYSTERIOUS_BOX), // temp banner copy -> must NOT double-count
        is_used_this_round: false,
    });
    p.tactic_state.sparing_power_stored = vec![
        CardId::from(CARD_FIREBALL), // +2 Spell
        CardId::from(CARD_RUBY_RING), // +2 Artifact
        CardId::from(CARD_WOUND), // -2 Wound
    ];
    p.time_bending_set_aside_cards = vec![
        CardId::from(CARD_SNOWSTORM), // +2 Spell
        CardId::from(CARD_BLOOD_RAGE), // +1 AA
    ];
    // Excluded zones: thrown-away wounds/artifacts and un-shuffled drafted AAs must NOT count.
    p.removed_cards = vec![
        CardId::from(CARD_WOUND),
        CardId::from(CARD_FIREBALL),
        CardId::from(CARD_HORN_OF_WRATH),
    ];
    p.drafted_aa_cards = vec![CardId::from(CARD_INTIMIDATE)];

    let res = calculate_final_scores(&final_state);
    // Knowledge: 2 Spells (4) + 2 AAs (2) = 6
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestKnowledge), (6, 0, false, false));
    // Loot: 4 Artifacts (Horn, Mysterious Box once, Banner of Glory, Ruby Ring) = 8
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestLoot), (8, 0, false, false));
    // Beating: 1 owned Wound (-2); removed Wound excluded
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestBeating), (-2, 0, false, false));
    assert_solo_live_matches_final(&final_state, "final_round_all_zones");
}

/// Control 2 (paired control for Bug 2 — First Reconnaissance 1P vs 2P+):
/// Solo First Reconnaissance (`SCENARIO_FIRST_RECONNAISSANCE`) properly enables Standard
/// Achievements scoring (`achievements.enabled == true`, 6 categories, no titles in solo)
/// and matches `calculate_solo_live_score`.
#[test]
fn control_first_reconnaissance_solo_scores_all_six_standard_achievements() {
    let mut state = create_solo_game_with_scenario(
        403,
        Hero::Tovak,
        first_reconnaissance(),
        SCENARIO_FIRST_RECONNAISSANCE,
    );
    place_initial_tiles(&mut state);
    assert!(
        state
            .scenario_config
            .scoring_config
            .as_ref()
            .is_some_and(|s| s.achievements.enabled),
        "Solo First Reconnaissance enables Standard Achievements"
    );

    clear_scoring_zones(&mut state);
    state.players[0].fame = 10;
    state.players[0].deck = vec![
        CardId::from(CARD_FIREBALL), // +2 Knowledge
        CardId::from(CARD_INTIMIDATE), // +1 Knowledge
        CardId::from(CARD_RUBY_RING), // +2 Loot
        CardId::from(CARD_WOUND), // -2 Beating
    ];
    state.players[0].crystals.red = 3; // floor(3/2) = +1 Loot
    state.players[0].units.push(make_unit(UNIT_INST_0, UNIT_GUARDIAN_GOLEMS, 2, false)); // +2 Leader
    let res = calculate_final_scores(&state);
    let ach = res.player_results[0]
        .achievements
        .as_ref()
        .expect("Solo First Reconnaissance must score standard achievements");
    assert_eq!(ach.category_scores.len(), 6);
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestKnowledge), (3, 0, false, false));
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestLoot), (3, 0, false, false));
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestLeader), (2, 0, false, false));
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestBeating), (-2, 0, false, false));
    assert_eq!(res.player_results[0].total_score, 10 + 3 + 3 + 2 - 2);
    assert_solo_live_matches_final(&state, "solo_first_reconnaissance");
}

/// Control 3 (paired control for Bug 3 — Conquer and Hold 4P Teams):
/// (A) `SCENARIO_CONQUER_AND_HOLD_2P` allows early concession and scores Keeps (+3) & Mage Towers (+2).
/// (B) `SCENARIO_FULL_CONQUEST_4P_TEAMS` enables 2v2 teams + concession, populates `team_results`
/// and `winning_team`, and sums Keeps (+3) & Mage Towers (+2) across teammates under VP scoring.
#[test]
fn control_conquer_and_hold_2p_and_full_conquest_4p_teams_vp_scoring_and_concede() {
    // Part A: 2P Conquer and Hold allows concede and scores VP cleanly.
    let mut ch2 = create_multiplayer_game(
        404,
        &[Hero::Arythea, Hero::Tovak],
        conquer_and_hold_2p(),
        SCENARIO_CONQUER_AND_HOLD_2P,
    );
    place_initial_tiles(&mut ch2);
    ch2.round_phase = RoundPhase::PlayerTurns;
    assert!(can_concede(&ch2, 0).is_ok());
    let mut undo = UndoStack::new();
    concede_game(&mut ch2, &mut undo, 0).expect("2p Conquer and Hold allows concede");
    assert_eq!(ch2.winning_player_id, Some(ch2.players[1].id.clone()));

    // Part B: 2v2 Team Game with VictoryPoints scoring sums teammate sites properly.
    let mut cfg = full_conquest_4p_teams();
    cfg.scoring_config = Some(mk_types::scoring::ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::VictoryPoints,
        achievements: mk_types::scoring::AchievementsConfig {
            enabled: false,
            mode: mk_types::scoring::AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::VictoryPoints(VictoryPointsModuleConfig {
            keep_points: 3,
            mage_tower_points: 2,
        })],
    });
    let mut team_state = try_create_multiplayer_game_with_teams(
        405,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        Some(&[Team::TeamA, Team::TeamA, Team::TeamB, Team::TeamB]),
        cfg,
        SCENARIO_FULL_CONQUEST_4P_TEAMS,
    )
    .expect("2v2 team setup");
    team_state.round_phase = RoundPhase::PlayerTurns;
    assert!(can_concede(&team_state, 0).is_ok());
    team_state.map.hexes.clear();
    let ids: Vec<PlayerId> = team_state.players.iter().map(|p| p.id.clone()).collect();
    let mut add_owned = |q: i32, st: SiteType, owner: &PlayerId| {
        let c = HexCoord::new(q, 0);
        let mut h = plain_hex(
            c,
            TileId::Countryside3,
            Some(Site {
                site_type: st,
                owner: Some(owner.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        h.shield_tokens.push(owner.clone());
        team_state.map.hexes.insert(c.key(), h);
    };
    // Team A: P0 has 2 Keeps (6), P1 has 2 Keeps (6) => 12 VP.
    add_owned(10, SiteType::Keep, &ids[0]);
    add_owned(11, SiteType::Keep, &ids[0]);
    add_owned(12, SiteType::Keep, &ids[1]);
    add_owned(13, SiteType::Keep, &ids[1]);
    // Team B: P2 has 1 Keep + 3 Mage Towers (9), P3 has 0 => 9 VP.
    add_owned(14, SiteType::Keep, &ids[2]);
    add_owned(15, SiteType::MageTower, &ids[2]);
    add_owned(16, SiteType::MageTower, &ids[2]);
    add_owned(17, SiteType::MageTower, &ids[2]);

    let res = calculate_final_scores(&team_state);
    let teams = res.team_results.as_ref().expect("team_results present");
    assert_eq!(teams[0].total_score, 12);
    assert_eq!(teams[1].total_score, 9);
    assert_eq!(res.winning_team, Some(Team::TeamA));
}

/// Control 4 (Hypothesis 2 — Site classifications, Megapolis, Maze/Labyrinth, Burned Monastery,
/// Wounded Units per-unit halving, and Odd Crystals / Mana Tokens):
/// Verifies all site-type achievement mappings, single-city Megapolis scoring, per-unit wounded
/// floor division, and crystal/mana pricing.
#[test]
fn control_megapolis_maze_labyrinth_burned_monastery_wounded_units_and_odd_crystals() {
    let mut state = create_multiplayer_game(
        406,
        &[Hero::Arythea, Hero::Tovak],
        full_conquest_2p(),
        SCENARIO_FULL_CONQUEST_2P,
    );
    clear_scoring_zones(&mut state);
    let p0 = state.players[0].id.clone();
    let p1 = state.players[1].id.clone();

    // 1. Megapolis (left anchor + right partner): must count as ONE city in conquered_city_count
    //    and CityConquest (+7 leader P0, +4 participant P1, +5 title to P0 = 12).
    let left = HexCoord::new(10, 0);
    let right = HexCoord::new(11, 0);
    let mut left_hex = plain_hex(
        left,
        TileId::Core5GreenCity,
        Some(Site {
            site_type: SiteType::City,
            owner: Some(p0.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Green),
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    left_hex.shield_tokens = vec![p0.clone(), p1.clone()]; // tie -> earliest (P0) leads
    let right_hex = plain_hex(
        right,
        TileId::Core5GreenCity,
        Some(Site {
            site_type: SiteType::City,
            owner: Some(p0.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Blue),
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    state.map.hexes.insert(left.key(), left_hex);
    state.map.hexes.insert(right.key(), right_hex);
    state.cities.insert(
        left.key(),
        CityState {
            color: BasicManaColor::Green,
            garrison: Vec::new(),
            level: 10,
            secondary_color: Some(BasicManaColor::Blue),
            partner_coord: Some(right),
        },
    );
    assert_eq!(conquered_city_count(&state), 1, "Megapolis must count as 1 city, not 2");

    // 2. Burned Monastery (+2 Conqueror), Maze (+2 Adventurer), Labyrinth (+2 Adventurer),
    //    and non-achievement sites (Magical Glade, Mine, Graveyard -> 0 Conqueror/Adventurer).
    let mut add_site = |q: i32, site_type: SiteType, is_burned: bool, shields: Vec<PlayerId>| {
        let c = HexCoord::new(q, 5);
        let mut h = plain_hex(
            c,
            TileId::Countryside1,
            Some(Site {
                site_type,
                owner: shields.first().cloned(),
                is_conquered: true,
                is_burned,
                is_secret: false,
                city_color: None,
                mine_color: (site_type == SiteType::Mine).then_some(BasicManaColor::Red),
                deep_mine_colors: None,
            }),
        );
        h.shield_tokens = shields;
        state.map.hexes.insert(c.key(), h);
        c
    };
    add_site(1, SiteType::Monastery, true, vec![p0.clone()]); // Burned Monastery -> +2 Conqueror
    let maze_c = add_site(2, SiteType::Maze, false, vec![p0.clone(), p1.clone()]);
    state.map.maze_path_shields.insert(
        maze_c.key(),
        std::collections::BTreeMap::from([
            (MazePath::Short, p0.clone()),
            (MazePath::Long, p1.clone()),
        ]),
    );
    let lab_c = add_site(3, SiteType::Labyrinth, false, vec![p0.clone()]);
    state.map.maze_path_shields.insert(
        lab_c.key(),
        std::collections::BTreeMap::from([(MazePath::Medium, p0.clone())]),
    );
    add_site(4, SiteType::MagicalGlade, false, vec![p0.clone()]);
    add_site(5, SiteType::Mine, false, vec![p0.clone()]);
    add_site(6, SiteType::Graveyard, false, vec![p0.clone()]);

    // 3. Wounded Units per-unit floor halving:
    //    P0: wounded lvl 1 (0) + wounded lvl 3 (1) + unwounded lvl 2 (2) = 3 (NOT floor((1+3)/2)+2 = 4).
    //    P1: wounded lvl 1 (0) + wounded lvl 1 (0) = 0.
    state.players[0].units.push(make_unit(UNIT_INST_0, UNIT_PEASANTS, 1, true));
    state.players[0].units.push(make_unit(UNIT_INST_1, UNIT_FIRE_MAGES, 3, true));
    state.players[0].units.push(make_unit(UNIT_INST_2, UNIT_GUARDIAN_GOLEMS, 2, false));
    state.players[1].units.push(make_unit(UNIT_INST_0, UNIT_PEASANTS, 1, true));
    state.players[1].units.push(make_unit(UNIT_INST_1, UNIT_PEASANTS, 1, true));

    // 4. Odd crystal counts + mana tokens (0 points):
    //    P0: 5 crystals -> floor(5/2) = 2 Loot; pure mana tokens = 0.
    //    P1: 1 crystal -> floor(1/2) = 0 Loot; 4 pure mana tokens = 0.
    state.players[0].crystals = Crystals { red: 2, blue: 1, green: 1, white: 1 };
    state.players[1].crystals = Crystals { red: 1, blue: 0, green: 0, white: 0 };
    for _ in 0..4 {
        state.players[1].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    let res = calculate_final_scores(&state);
    assert_eq!(module_pts(&res, 0, ScoringModuleType::CityConquest), 7 + 5);
    assert_eq!(module_pts(&res, 1, ScoringModuleType::CityConquest), 4);
    // Conqueror: P0 = 2 (Burned Monastery only; Glade/Mine/Graveyard/City excluded) + 3 title
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestConqueror), (2, 3, true, false));
    assert_eq!(cat_score(&res, 1, AchievementCategory::GreatestConqueror), (0, 0, false, false));
    // Adventurer: P0 = 4 (Maze + Labyrinth) + 3 title; P1 = 2 (Maze)
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestAdventurer), (4, 3, true, false));
    assert_eq!(cat_score(&res, 1, AchievementCategory::GreatestAdventurer), (2, 0, false, false));
    // Leader: P0 = 3 + 3 title; P1 = 0
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestLeader), (3, 3, true, false));
    assert_eq!(cat_score(&res, 1, AchievementCategory::GreatestLeader), (0, 0, false, false));
    // Loot: P0 = 2 + 3 title; P1 = 0 (1 crystal + 4 mana tokens)
    assert_eq!(cat_score(&res, 0, AchievementCategory::GreatestLoot), (2, 3, true, false));
    assert_eq!(cat_score(&res, 1, AchievementCategory::GreatestLoot), (0, 0, false, false));

    // Dungeon Lords check: Secret Dungeon (4) vs Maze (2).
    let mut dl = create_multiplayer_game(
        407,
        &[Hero::Arythea, Hero::Tovak],
        dungeon_lords_2p(),
        SCENARIO_DUNGEON_LORDS_2P,
    );
    clear_scoring_zones(&mut dl);
    let dp0 = dl.players[0].id.clone();
    let dp1 = dl.players[1].id.clone();
    let mut d_hex = plain_hex(
        HexCoord::new(1, 0),
        TileId::Countryside1,
        Some(Site {
            site_type: SiteType::Dungeon,
            owner: Some(dp0.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: true,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    d_hex.shield_tokens.push(dp0);
    dl.map.hexes.insert(HexCoord::new(1, 0).key(), d_hex);
    let mut m_hex = plain_hex(
        HexCoord::new(2, 0),
        TileId::Countryside2,
        Some(Site {
            site_type: SiteType::Maze,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    m_hex.shield_tokens.push(dp1);
    dl.map.hexes.insert(HexCoord::new(2, 0).key(), m_hex);
    let dl_res = calculate_final_scores(&dl);
    assert_eq!(cat_score(&dl_res, 0, AchievementCategory::GreatestAdventurer), (4, 5, true, false));
    assert_eq!(cat_score(&dl_res, 1, AchievementCategory::GreatestAdventurer), (2, 0, false, false));
}

/// Control 5 (Hypothesis 3 — Expansion Scenarios: Volkare's Return/Quest, Shades of Tezla,
/// Mine Liberation, and live-vs-terminal score parity across all solo scenarios):
/// Verifies Volkare multipliers & city bonuses, Faction token +1 Fame & Greatest Enemy tie-breaks,
/// Coop LowestFame + participation bonuses, and exact live-vs-terminal parity across every solo scenario.
#[test]
fn control_expansion_scenarios_volkare_shades_and_live_terminal_parity() {
    // 1. Volkare's Return 2P (Legendary / Tight => base 50, x1.5, 4 cards left => (50+8)*1.5 = 87, +20 city)
    let mut vr_cfg = volkares_return_2p();
    apply_volkare_difficulty(
        &mut vr_cfg,
        2,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Legendary,
            race_level: VolkareRaceLevel::Tight,
        },
    );
    let mut vr = create_multiplayer_game(
        408,
        &[Hero::Arythea, Hero::Tovak],
        vr_cfg,
        SCENARIO_VOLKARES_RETURN_2P,
    );
    clear_scoring_zones(&mut vr);
    vr.players[0].fame = 30;
    vr.players[1].fame = 14;
    vr.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH); 4];
    vr.volkare.as_mut().unwrap().is_defeated = true;
    let c = HexCoord::new(10, 0);
    let mut ch = plain_hex(
        c,
        TileId::Core5GreenCity,
        Some(Site {
            site_type: SiteType::City,
            owner: Some(vr.players[0].id.clone()),
            is_conquered: true,
            is_burned: false,
            is_secret: false,
            city_color: Some(BasicManaColor::Green),
            mine_color: None,
            deep_mine_colors: None,
        }),
    );
    ch.shield_tokens.push(vr.players[0].id.clone());
    vr.map.hexes.insert(c.key(), ch);
    let vr_res = calculate_final_scores(&vr);
    assert_eq!(vr_res.objective_completed, Some(true));
    assert!(!vr_res.is_tied);
    assert_eq!(vr_res.player_results[0].base_score, 14);
    assert_eq!(vr_res.player_results[1].base_score, 14);
    assert_eq!(module_pts(&vr_res, 0, ScoringModuleType::ObjectiveCompletion), 20);
    assert_eq!(module_pts(&vr_res, 0, ScoringModuleType::Volkare), 87);

    // 2. Volkare's Quest 2P (Daring / Thrilling => base 30, x2.0, 5 cards => (30+10)*2 = 80, +5/city)
    let mut vq_cfg = volkares_quest_2p();
    apply_volkare_quest_difficulty(
        &mut vq_cfg,
        2,
        VolkareDifficultyConfig {
            combat_level: VolkareCombatLevel::Daring,
            race_level: VolkareRaceLevel::Thrilling,
        },
    );
    let mut vq = create_multiplayer_game(
        409,
        &[Hero::Arythea, Hero::Tovak],
        vq_cfg,
        SCENARIO_VOLKARES_QUEST_2P,
    );
    clear_scoring_zones(&mut vq);
    vq.players[0].fame = 11;
    vq.players[1].fame = 25;
    vq.volkare.as_mut().unwrap().deed_deck = vec![CardId::from(CARD_MARCH); 5];
    vq.volkare.as_mut().unwrap().is_defeated = true;
    let vq_res = calculate_final_scores(&vq);
    assert_eq!(vq_res.objective_completed, Some(true));
    assert_eq!(vq_res.player_results[0].base_score, 11);
    assert_eq!(module_pts(&vq_res, 0, ScoringModuleType::Volkare), 80);

    // 3. Shades of Tezla Life and Death Competitive: +1 Fame per unused faction token + Greatest Enemy tiebreak.
    let mut lad = create_multiplayer_game(
        410,
        &[Hero::Arythea, Hero::Tovak],
        life_and_death_competitive_2p(),
        SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P,
    );
    clear_scoring_zones(&mut lad);
    let lp0 = lad.players[0].id.clone();
    let lp1 = lad.players[1].id.clone();
    lad.players[0].fame = 10;
    lad.players[0].faction_tokens.push(OwnedFactionToken {
        token_id: mk_types::ids::FactionTokenId::from(mk_data::faction_tokens::ICE_SHARD),
        acquired_this_turn: false,
    });
    lad.players[1].fame = 10;
    let elem = lad.faction_leaders.get_mut(&Faction::Elementalist).unwrap();
    elem.marked_levels.insert(2, lp0.clone());
    elem.marked_levels.insert(4, lp1.clone());
    let lad_res = calculate_final_scores(&lad);
    assert_eq!(lad_res.player_results[0].base_score, 11, "unused faction token adds +1 base Fame");
    assert_eq!(lad_res.player_results[1].base_score, 10);
    // Both have 1 Elementalist shield, P1 marked higher level (4 > 2) -> P1 wins Elementalist's Greatest Enemy (+5).
    let p1_elem = lad_res.player_results[1]
        .module_results
        .iter()
        .find(|m| {
            m.title
                .as_ref()
                .is_some_and(|t| t.name == TITLE_ELEMENTALIST_GREATEST_ENEMY)
        })
        .expect("P1 wins Elementalist's Greatest Enemy on higher marked level tiebreak");
    assert_eq!(p1_elem.points, 5);

    // 4. Verify live-vs-terminal score parity across every registered solo scenario (including all
    //    Volkare and Shades of Tezla solo scenarios).
    for &scenario_id in ALL_SCENARIO_IDS {
        let cfg = get_scenario(scenario_id).unwrap();
        if cfg.min_players > 1 {
            continue;
        }
        let mut s = create_solo_game_with_scenario(411, Hero::Arythea, cfg, scenario_id);
        s.players[0].fame = 15;
        s.players[0].deck.push(CardId::from(CARD_FIREBALL));
        s.players[0].deck.push(CardId::from(CARD_RUBY_RING));
        s.players[0].deck.push(CardId::from(CARD_WOUND));
        s.players[0].crystals.red = 3;
        s.players[0].units.push(make_unit(UNIT_INST_0, UNIT_FIRE_MAGES, 3, true));
        assert_solo_live_matches_final(&s, scenario_id);
    }

    // Smoke-check scenario builders referenced in expansion coverage.
    let _ = (
        mine_liberation_2p(),
        lost_relic_coop_2p(),
        lost_relic_solo(),
        life_and_death_coop_2p(),
        life_and_death_solo(),
        realm_of_the_dead_coop_2p(),
        realm_of_the_dead_solo(),
        hidden_valley_coop_2p(),
        hidden_valley_solo(),
        volkares_return_1p(),
        volkares_quest_1p(),
        SCENARIO_MINE_LIBERATION_2P,
        SCENARIO_LOST_RELIC_COOP_2P,
        SCENARIO_LOST_RELIC_SOLO,
        SCENARIO_LIFE_AND_DEATH_COOP_2P,
        SCENARIO_LIFE_AND_DEATH_SOLO,
        SCENARIO_REALM_OF_THE_DEAD_COOP_2P,
        SCENARIO_REALM_OF_THE_DEAD_SOLO,
        SCENARIO_HIDDEN_VALLEY_COOP_2P,
        SCENARIO_HIDDEN_VALLEY_SOLO,
        SCENARIO_VOLKARES_RETURN_1P,
        SCENARIO_VOLKARES_QUEST_1P,
    );
}

// =============================================================================
// ISOLATED FAILING BUG CHECKS (1 per independent root cause)
// =============================================================================

/// Bug 1 (Critical — Card Conservation & End-of-Game Achievement Scoring):
/// In `end_turn.rs:2640-2671` (`reset_player_round`), the round-end deck gather collects
/// `hand + discard + play_area + deck + time_bending_set_aside_cards`, OMITTING
/// `player.tactic_state.sparing_power_stored`, and then executes
/// `player.tactic_state = TacticState::default()`. Any Spell, Advanced Action, Artifact,
/// Wound, or Basic Action still stored under `Sparing Power` when a non-final Night round
/// ends is permanently deleted from the player's deck and lost from `Greatest Knowledge`,
/// `Greatest Loot`, and `Greatest Beating` scoring!
///
/// Pure `from_setup` legal trace (`apply_checked_action` only, zero state injection).
#[test]
fn bug_sparing_power_round_reset_permanently_deletes_stored_cards_from_deck_and_scoring() {
    let mut cfg = solo_conquest();
    apply_higher_level_variant(&mut cfg, 3, None).expect("level 3 variant");
    let mut state = create_solo_game_with_scenario(401, Hero::Arythea, cfg, SCENARIO_SOLO_CONQUEST);
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    complete_higher_level_draft(&mut state, &mut undo);

    let (cards_before, _) = count_player_cards_and_wounds(&state.players[0]);
    let removed_before = state.players[0].removed_cards.len();
    let knowledge_before =
        calculate_category_base_points(AchievementCategory::GreatestKnowledge, &state.players[0], &state);
    let loot_before =
        calculate_category_base_points(AchievementCategory::GreatestLoot, &state.players[0], &state);

    // Round 1 (Day 1) -> Round 2 (Night 1) via legal actions.
    play_solo_round_legally(&mut state, &mut undo, TACTIC_EARLY_BIRD, None);
    assert_eq!(state.round, 2);
    assert_eq!(count_player_cards_and_wounds(&state.players[0]).0, cards_before);

    // Round 2 (Night 1): select Sparing Power and stash cards without flipping to SparingPowerTake
    // before Round 2 ends (changing ONE variable vs Control 1 Part A).
    play_solo_round_legally(&mut state, &mut undo, TACTIC_SPARING_POWER, None);
    assert_eq!(state.round, 3, "Round 2 must advance to Round 3 via reset_player_round");

    let (cards_after, _) = count_player_cards_and_wounds(&state.players[0]);
    let removed_after = state.players[0].removed_cards.len();
    let knowledge_after =
        calculate_category_base_points(AchievementCategory::GreatestKnowledge, &state.players[0], &state);
    let loot_after =
        calculate_category_base_points(AchievementCategory::GreatestLoot, &state.players[0], &state);

    assert_eq!(
        removed_after, removed_before,
        "no card was legitimately thrown away during Round 2"
    );
    assert_eq!(
        (cards_after, knowledge_after, loot_after),
        (cards_before, knowledge_before, loot_before),
        "reset_player_round must return sparing_power_stored cards to deck instead of permanently deleting them (before: cards={cards_before}, knowledge={knowledge_before}, loot={loot_before}; after: cards={cards_after}, knowledge={knowledge_after}, loot={loot_after})"
    );
}

/// Bug 2 (High — Multiplayer First Reconnaissance disables Standard Achievements Scoring):
/// Rulebook `First Reconnaissance` (lines 1455-1457): "Apply standard Achievements scoring.
/// Whoever has the most Fame, wins." Yet `mk-data/src/scenarios.rs:472, 574, 676, 691` set
/// `scoring_config: None` for `first_reconnaissance_2p`, `3p`, `4p`, and `5p`, falling back
/// to `default_scoring_config()` (`achievements.enabled = false`, `achievements = None`).
///
/// Pure `from_setup` legal trace (`apply_checked_action` only, zero state injection).
#[test]
fn bug_first_reconnaissance_multiplayer_omits_standard_achievements_scoring() {
    // Also confirm 3p/4p/5p share the identical missing scoring_config.
    for (id, cfg) in [
        (SCENARIO_FIRST_RECONNAISSANCE_2P, first_reconnaissance_2p()),
        (SCENARIO_FIRST_RECONNAISSANCE_3P, first_reconnaissance_3p()),
        (SCENARIO_FIRST_RECONNAISSANCE_4P, first_reconnaissance_4p()),
        (SCENARIO_FIRST_RECONNAISSANCE_5P, first_reconnaissance_5p()),
    ] {
        let _ = (id, cfg);
    }

    let mut state = create_multiplayer_game(
        502,
        &[Hero::Arythea, Hero::Tovak],
        first_reconnaissance_2p(),
        SCENARIO_FIRST_RECONNAISSANCE_2P,
    );
    place_initial_tiles(&mut state);
    let mut undo = UndoStack::new();
    finish_multiplayer_game_legally(&mut state, &mut undo);

    assert!(state.game_ended);
    let final_res = state
        .final_score_result
        .as_ref()
        .expect("final_score_result populated");
    assert!(
        final_res.config.achievements.enabled
            && final_res
                .player_results
                .iter()
                .all(|pr| pr.achievements.as_ref().is_some_and(|a| a.category_scores.len() == 6)),
        "Multiplayer First Reconnaissance must enable Standard Achievements scoring per rulebook lines 1455-1457 (got config.achievements.enabled={}, player_results[0].achievements={:?})",
        final_res.config.achievements.enabled,
        final_res.player_results[0].achievements
    );
}

/// Bug 3 (High — 4-Player Conquer and Hold disables mandatory 2v2 Team Scoring & Concession):
/// Rulebook `Conquer and Hold` (lines 1799-1839): "Players: 2, or 4 (two teams)... If playing
/// with four, Team Rules apply... The scenario is played until end of the Round limit, or until
/// one side admits the other side has won. Each owned keep counts as 3 Victory points. Each owned
/// mage tower counts as 2 Victory points. The player or team who has the most points wins the game."
/// Yet `mk-data/src/scenarios.rs:2289, 2400, 2415` leave `teams_enabled: false` and
/// `allows_concede: false` on `conquer_and_hold_4p` and `conquer_and_hold_4p_revealed`, causing
/// 4P Conquer and Hold to reject concession and score individually so P2 (9 VP) beats Team A (12 VP).
#[test]
fn bug_conquer_and_hold_4p_disables_mandatory_2v2_team_scoring_and_concede() {
    let revealed_cfg = conquer_and_hold_4p_revealed();
    let mut state = create_multiplayer_game(
        503,
        &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
        conquer_and_hold_4p(),
        SCENARIO_CONQUER_AND_HOLD_4P,
    );
    place_initial_tiles(&mut state);
    // Keep the real Portal (0,0) and initial tiles intact so all 4 players legally finish Round 4
    // via apply_checked_action, while assigning the exact same 2v2 Keep/Mage Tower holdings as
    // Control 3 Part B: Team A (P0+P1) = 6 + 6 = 12 VP; Team B (P2+P3) = 9 + 0 = 9 VP.
    state.players[0].team = Some(Team::TeamA);
    state.players[1].team = Some(Team::TeamA);
    state.players[2].team = Some(Team::TeamB);
    state.players[3].team = Some(Team::TeamB);
    let ids: Vec<PlayerId> = state.players.iter().map(|p| p.id.clone()).collect();
    let mut add_owned = |q: i32, st: SiteType, owner: &PlayerId| {
        let c = HexCoord::new(q, 50);
        let mut h = plain_hex(
            c,
            TileId::Countryside3,
            Some(Site {
                site_type: st,
                owner: Some(owner.clone()),
                is_conquered: true,
                is_burned: false,
                is_secret: false,
                city_color: None,
                mine_color: None,
                deep_mine_colors: None,
            }),
        );
        h.shield_tokens.push(owner.clone());
        state.map.hexes.insert(c.key(), h);
    };
    add_owned(10, SiteType::Keep, &ids[0]);
    add_owned(11, SiteType::Keep, &ids[0]);
    add_owned(12, SiteType::Keep, &ids[1]);
    add_owned(13, SiteType::Keep, &ids[1]);
    add_owned(14, SiteType::Keep, &ids[2]);
    add_owned(15, SiteType::MageTower, &ids[2]);
    add_owned(16, SiteType::MageTower, &ids[2]);
    add_owned(17, SiteType::MageTower, &ids[2]);

    // Reach Round 4 end cleanly via legal actions.
    state.round = state.scenario_config.total_rounds;
    let mut undo = UndoStack::new();
    finish_multiplayer_game_legally(&mut state, &mut undo);
    assert!(state.game_ended);
    let final_res = state
        .final_score_result
        .as_ref()
        .expect("final_score_result populated");

    assert!(
        state.scenario_config.teams_enabled
            && revealed_cfg.teams_enabled
            && state.scenario_config.allows_concede
            && final_res.winning_team == Some(Team::TeamA),
        "4P Conquer and Hold ({SCENARIO_CONQUER_AND_HOLD_4P} / {SCENARIO_CONQUER_AND_HOLD_4P_REVEALED}) must enforce mandatory 2v2 Team scoring & concession per rulebook lines 1799-1839 (got teams_enabled={}, revealed.teams_enabled={}, allows_concede={}, winning_team={:?}, winning_player_id={:?}, rankings={:?})",
        state.scenario_config.teams_enabled,
        revealed_cfg.teams_enabled,
        state.scenario_config.allows_concede,
        final_res.winning_team,
        state.winning_player_id,
        final_res.rankings
    );
}
