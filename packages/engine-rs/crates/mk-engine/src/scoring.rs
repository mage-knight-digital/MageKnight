//! Scoring calculations — achievements, base scores, and final results.
//!
//! Matches the TypeScript scoring system in:
//! - `core/src/engine/scoring/achievementCalculators.ts`
//! - `core/src/engine/scoring/standardAchievements.ts`
//! - `core/src/engine/scoring/baseScore.ts`

use mk_data::cards::{CARD_MYSTERIOUS_BOX, CARD_WOUND};
use mk_types::enums::{DeedCardType, ScenarioEndTrigger, SiteType};
use mk_types::scoring::*;
use mk_types::state::{GameState, PlayerState};

// =============================================================================
// Achievement calculators
// =============================================================================

/// Calculate base points for a single achievement category for one player.
pub fn calculate_category_base_points(
    category: AchievementCategory,
    player: &PlayerState,
    state: &GameState,
) -> i32 {
    match category {
        AchievementCategory::GreatestKnowledge => calculate_greatest_knowledge(player),
        AchievementCategory::GreatestLoot => calculate_greatest_loot(player),
        AchievementCategory::GreatestLeader => calculate_greatest_leader(player),
        AchievementCategory::GreatestConqueror => calculate_greatest_conqueror(player, state),
        AchievementCategory::GreatestAdventurer => calculate_greatest_adventurer(player, state),
        AchievementCategory::GreatestBeating => calculate_greatest_beating(player),
    }
}

/// Greatest Knowledge: +2 per Spell, +1 per Advanced Action.
fn calculate_greatest_knowledge(player: &PlayerState) -> i32 {
    let mut spells = 0i32;
    let mut advanced_actions = 0i32;

    for card_id in owned_player_cards(player) {
        if let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) {
            match card_def.card_type {
                DeedCardType::Spell => spells += 1,
                DeedCardType::AdvancedAction => advanced_actions += 1,
                _ => {}
            }
        }
    }

    spells * POINTS_PER_SPELL + advanced_actions * POINTS_PER_ADVANCED_ACTION
}

/// Greatest Loot: +2 per Artifact, +1 per 2 crystals.
fn calculate_greatest_loot(player: &PlayerState) -> i32 {
    let mut artifacts = 0i32;

    for card_id in owned_player_cards(player) {
        if let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) {
            if card_def.card_type == DeedCardType::Artifact {
                artifacts += 1;
            }
        }
    }

    let total_crystals =
        player.crystals.red as u32
        + player.crystals.blue as u32
        + player.crystals.green as u32
        + player.crystals.white as u32;
    let crystal_points = (total_crystals / CRYSTALS_PER_POINT) as i32;

    artifacts * POINTS_PER_ARTIFACT + crystal_points
}

/// Greatest Leader: +1 per unit level (wounded = half, floor).
fn calculate_greatest_leader(player: &PlayerState) -> i32 {
    let mut total = 0i32;
    for unit in &player.units {
        let level = unit.level as i32;
        if unit.wounded {
            total += level / 2;
        } else {
            total += level;
        }
    }
    total
}

/// Greatest Conqueror: +2 per shield on keep/mage tower/monastery.
fn calculate_greatest_conqueror(player: &PlayerState, state: &GameState) -> i32 {
    let mut count = 0i32;
    for hex in state.map.hexes.values() {
        if let Some(ref site) = hex.site {
            if is_fortified_site(site.site_type) {
                count += hex
                    .shield_tokens
                    .iter()
                    .filter(|id| **id == player.id)
                    .count() as i32;
            }
        }
    }
    count * POINTS_PER_FORTIFIED_SHIELD
}

/// Greatest Adventurer: +2 per shield on adventure site.
fn calculate_greatest_adventurer(player: &PlayerState, state: &GameState) -> i32 {
    let mut count = 0i32;
    for hex in state.map.hexes.values() {
        if let Some(ref site) = hex.site {
            if is_adventure_site(site.site_type) {
                count += hex
                    .shield_tokens
                    .iter()
                    .filter(|id| **id == player.id)
                    .count() as i32;
            }
        }
    }
    count * POINTS_PER_ADVENTURE_SHIELD
}

/// Greatest Beating: -2 per wound in deck (penalty).
fn calculate_greatest_beating(player: &PlayerState) -> i32 {
    let wound_count = count_player_wounds(player) as i32;
    wound_count * POINTS_PER_WOUND
}

// =============================================================================
// Site type helpers
// =============================================================================

fn is_fortified_site(site_type: SiteType) -> bool {
    matches!(
        site_type,
        SiteType::Keep | SiteType::MageTower | SiteType::Monastery
    )
}

fn is_adventure_site(site_type: SiteType) -> bool {
    matches!(
        site_type,
        SiteType::AncientRuins
            | SiteType::Dungeon
            | SiteType::Tomb
            | SiteType::MonsterDen
            | SiteType::SpawningGrounds
            | SiteType::Maze
            | SiteType::Labyrinth
    )
}

// =============================================================================
// Card collection helper
// =============================================================================

/// Iterate all cards a player owns across deck zones and live banner attachments.
/// Temporary Mysterious Box banner attachments are excluded because the physical
/// `mysterious_box` card already lives in `play_area`.
pub(crate) fn owned_player_cards(player: &PlayerState) -> impl Iterator<Item = &mk_types::ids::CardId> {
    player
        .hand
        .iter()
        .chain(player.deck.iter())
        .chain(player.discard.iter())
        .chain(player.play_area.iter())
        .chain(
            player
                .attached_banners
                .iter()
                .filter(|b| b.banner_id.as_str() != CARD_MYSTERIOUS_BOX)
                .map(|b| &b.banner_id),
        )
}

/// Count wound cards owned by a player across all deck zones.
pub(crate) fn count_player_wounds(player: &PlayerState) -> usize {
    owned_player_cards(player)
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

// =============================================================================
// Title configuration
// =============================================================================

struct CategoryTitleConfig {
    winner_bonus: i32,
    tied_bonus: i32,
    zero_tie_exception: bool,
    is_negative: bool,
}

fn get_title_config(category: AchievementCategory) -> CategoryTitleConfig {
    match category {
        AchievementCategory::GreatestKnowledge => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: true,
            is_negative: false,
        },
        AchievementCategory::GreatestLoot => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: false,
            is_negative: false,
        },
        AchievementCategory::GreatestLeader => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: false,
            is_negative: false,
        },
        AchievementCategory::GreatestConqueror => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: false,
            is_negative: false,
        },
        AchievementCategory::GreatestAdventurer => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: false,
            is_negative: false,
        },
        AchievementCategory::GreatestBeating => CategoryTitleConfig {
            winner_bonus: TITLE_PENALTY_MOST_WOUNDS,
            tied_bonus: TITLE_PENALTY_MOST_WOUNDS_TIED,
            zero_tie_exception: true,
            is_negative: true,
        },
    }
}

// =============================================================================
// Base score calculation
// =============================================================================

/// Calculate base scores for all players based on the scoring mode.
fn calculate_base_scores(players: &[PlayerState], mode: BaseScoreMode) -> Vec<i32> {
    match mode {
        BaseScoreMode::IndividualFame => players.iter().map(|p| p.fame as i32).collect(),
        BaseScoreMode::LowestFame => {
            let lowest = players.iter().map(|p| p.fame).min().unwrap_or(0) as i32;
            vec![lowest; players.len()]
        }
        BaseScoreMode::VictoryPoints | BaseScoreMode::None => vec![0; players.len()],
    }
}

// =============================================================================
// Achievement scoring
// =============================================================================

/// Calculate full achievement results for all players.
fn calculate_achievements(
    state: &GameState,
    config: &AchievementsConfig,
) -> Vec<AchievementScoreResult> {
    let players = &state.players;
    let mut results: Vec<AchievementScoreResult> = players
        .iter()
        .map(|_| AchievementScoreResult {
            category_scores: Vec::new(),
            total_achievement_points: 0,
        })
        .collect();

    for &category in &ALL_ACHIEVEMENT_CATEGORIES {
        // Calculate base points for each player
        let base_points: Vec<i32> = players
            .iter()
            .map(|p| calculate_category_base_points(category, p, state))
            .collect();

        // Determine title bonuses based on mode
        let title_bonuses = match config.mode {
            AchievementMode::Competitive => {
                determine_title_bonuses(category, &base_points, config)
            }
            AchievementMode::Solo | AchievementMode::CoopBestOnly => {
                // No titles in solo/coop mode
                vec![(0, false, false); players.len()]
            }
        };

        // Build category scores for each player
        for (i, (base, (bonus, has_title, is_tied))) in
            base_points.iter().zip(title_bonuses.iter()).enumerate()
        {
            let total = base + bonus;
            results[i].category_scores.push(AchievementCategoryScore {
                category,
                base_points: *base,
                title_bonus: *bonus,
                total_points: total,
                has_title: *has_title,
                is_tied: *is_tied,
            });
            results[i].total_achievement_points += total;
        }
    }

    results
}

/// Determine title bonuses for a category in competitive mode.
/// Returns (bonus, has_title, is_tied) for each player.
fn determine_title_bonuses(
    category: AchievementCategory,
    base_points: &[i32],
    config: &AchievementsConfig,
) -> Vec<(i32, bool, bool)> {
    let title_config = get_title_config(category);

    // Apply overrides if present
    let (winner_bonus, tied_bonus) = if let Some(ovr) = config.overrides.get(&category) {
        (
            ovr.title_bonus.unwrap_or(title_config.winner_bonus),
            ovr.title_tied_bonus.unwrap_or(title_config.tied_bonus),
        )
    } else {
        (title_config.winner_bonus, title_config.tied_bonus)
    };

    // Find best score
    let best_score = if title_config.is_negative {
        // For negative categories (beating), the "winner" has the most negative score
        base_points.iter().copied().min().unwrap_or(0)
    } else {
        base_points.iter().copied().max().unwrap_or(0)
    };

    // Find winners
    let winner_count = base_points.iter().filter(|&&s| s == best_score).count();
    let is_tied = winner_count > 1;

    // Check zero-tie exception
    if title_config.zero_tie_exception && is_tied && best_score == 0 {
        return vec![(0, false, false); base_points.len()];
    }

    // Build results
    let bonus = if is_tied { tied_bonus } else { winner_bonus };
    base_points
        .iter()
        .map(|&score| {
            if score == best_score {
                (bonus, true, is_tied)
            } else {
                (0, false, false)
            }
        })
        .collect()
}

// =============================================================================
// Scenario objective
// =============================================================================

/// Number of conquered cities on the map.
fn conquered_city_count(state: &GameState) -> u32 {
    state
        .map
        .hexes
        .values()
        .filter(|hex| {
            hex.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::City && s.is_conquered)
        })
        .count() as u32
}

/// Whether the scenario objective was achieved (victory vs. failure).
///
/// `None` for scenarios that only end on the round limit (no pass/fail objective).
fn scenario_objective_completed(state: &GameState) -> Option<bool> {
    match state.scenario_config.end_trigger {
        ScenarioEndTrigger::RoundLimit => None,
        ScenarioEndTrigger::CityRevealed => Some(state.scenario_end_triggered),
        ScenarioEndTrigger::CityConquered => {
            let total = state.scenario_config.city_tile_count;
            Some(total > 0 && conquered_city_count(state) >= total)
        }
    }
}

// =============================================================================
// Scoring modules
// =============================================================================

/// Score all configured modules. Modules are shared by every player (solo / co-op
/// objectives), so the same results apply to each player.
fn calculate_module_results(
    state: &GameState,
    modules: &[ScoringModuleConfig],
    objective_completed: Option<bool>,
) -> Vec<ModuleScoreResult> {
    modules
        .iter()
        .filter_map(|module| match module {
            ScoringModuleConfig::ObjectiveCompletion(config) => {
                Some(score_objective_completion(state, config))
            }
            ScoringModuleConfig::TimeEfficiency(config) => Some(score_time_efficiency(
                state,
                config,
                objective_completed == Some(true),
            )),
            // Not yet implemented — contribute no points.
            ScoringModuleConfig::CityConquest(_)
            | ScoringModuleConfig::Mine(_)
            | ScoringModuleConfig::Relic(_)
            | ScoringModuleConfig::Faction(_)
            | ScoringModuleConfig::Volkare(_) => None,
        })
        .collect()
}

/// Progress `(completed, total)` and whether every player participated, for a
/// known objective ID. Returns `None` for unknown objectives.
fn objective_progress(state: &GameState, objective_id: &str) -> Option<(u32, u32, bool)> {
    match objective_id {
        OBJECTIVE_CITIES_CONQUERED => {
            let completed = conquered_city_count(state);
            let total = state.scenario_config.city_tile_count;
            // A player participated if they have a shield on any conquered city.
            let every_player_participated = state.players.iter().all(|player| {
                state.map.hexes.values().any(|hex| {
                    hex.site
                        .as_ref()
                        .is_some_and(|s| s.site_type == SiteType::City && s.is_conquered)
                        && hex.shield_tokens.contains(&player.id)
                })
            });
            Some((completed, total, every_player_participated))
        }
        _ => None,
    }
}

/// Objective completion: points per completed objective + optional bonuses.
fn score_objective_completion(
    state: &GameState,
    config: &ObjectiveCompletionModuleConfig,
) -> ModuleScoreResult {
    let mut breakdown = Vec::new();
    for objective in &config.objectives {
        let Some((completed, total, every_player_participated)) =
            objective_progress(state, &objective.id)
        else {
            continue;
        };
        breakdown.push(ModuleScoreBreakdown {
            description: objective.description.clone(),
            points: completed as i32 * objective.points_each,
            quantity: Some(completed),
        });
        if let Some(bonus) = objective.all_completed_bonus {
            if total > 0 && completed >= total {
                breakdown.push(ModuleScoreBreakdown {
                    description: format!("{}: all completed", objective.description),
                    points: bonus,
                    quantity: None,
                });
            }
        }
        if let Some(bonus) = objective.every_player_participated_bonus {
            if every_player_participated {
                breakdown.push(ModuleScoreBreakdown {
                    description: format!("{}: every player participated", objective.description),
                    points: bonus,
                    quantity: None,
                });
            }
        }
    }
    let points = breakdown.iter().map(|b| b.points).sum();
    ModuleScoreResult {
        module_type: ScoringModuleType::ObjectiveCompletion,
        points,
        breakdown,
        title: None,
    }
}

/// Time efficiency: bonuses for finishing early. Only awarded when the scenario
/// objective was achieved.
fn score_time_efficiency(
    state: &GameState,
    config: &TimeEfficiencyModuleConfig,
    objective_completed: bool,
) -> ModuleScoreResult {
    let mut breakdown = Vec::new();
    if objective_completed {
        let early_rounds = state.scenario_config.total_rounds.saturating_sub(state.round);
        breakdown.push(ModuleScoreBreakdown {
            description: "Rounds finished early".to_string(),
            points: early_rounds as i32 * config.points_per_early_round,
            quantity: Some(early_rounds),
        });

        let dummy_cards = state
            .dummy_player
            .as_ref()
            .map(|dummy| dummy.deck.len() as u32)
            .unwrap_or(0);
        breakdown.push(ModuleScoreBreakdown {
            description: "Cards left in Dummy player's Deed deck".to_string(),
            points: dummy_cards as i32 * config.points_per_dummy_card,
            quantity: Some(dummy_cards),
        });

        if state.end_of_round_announced_by.is_none() {
            breakdown.push(ModuleScoreBreakdown {
                description: "End of Round not announced".to_string(),
                points: config.bonus_if_round_not_announced,
                quantity: None,
            });
        }
    }
    let points = breakdown.iter().map(|b| b.points).sum();
    ModuleScoreResult {
        module_type: ScoringModuleType::TimeEfficiency,
        points,
        breakdown,
        title: None,
    }
}

// =============================================================================
// Final score calculation
// =============================================================================

/// Calculate complete final scores for the game.
pub fn calculate_final_scores(state: &GameState) -> FinalScoreResult {
    let scoring_config = state
        .scenario_config
        .scoring_config
        .clone()
        .unwrap_or_else(default_scoring_config);

    let players = &state.players;
    let objective_completed = scenario_objective_completed(state);

    // Step 1: Base scores
    let base_scores = calculate_base_scores(players, scoring_config.base_score_mode);

    // Step 2: Achievement scores
    let achievement_results = if scoring_config.achievements.enabled {
        Some(calculate_achievements(state, &scoring_config.achievements))
    } else {
        None
    };

    // Step 3: Build player results
    let mut player_results: Vec<PlayerScoreResult> = Vec::with_capacity(players.len());
    for (i, player) in players.iter().enumerate() {
        let base_score = base_scores[i];
        let achievements = achievement_results.as_ref().map(|r| r[i].clone());
        let achievement_points = achievements
            .as_ref()
            .map(|a| a.total_achievement_points)
            .unwrap_or(0);

        let module_results =
            calculate_module_results(state, &scoring_config.modules, objective_completed);
        let module_points: i32 = module_results.iter().map(|m| m.points).sum();

        let total_score = base_score + achievement_points + module_points;

        player_results.push(PlayerScoreResult {
            player_id: player.id.as_str().to_string(),
            base_score,
            achievements,
            module_results,
            total_score,
        });
    }

    // Step 4: Rankings (highest score first)
    let mut ranked: Vec<(usize, i32)> = player_results
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r.total_score))
        .collect();
    ranked.sort_by_key(|b| std::cmp::Reverse(b.1));
    let rankings: Vec<String> = ranked
        .iter()
        .map(|(i, _)| players[*i].id.as_str().to_string())
        .collect();

    // Step 5: Check for tie
    let is_tied = player_results.len() > 1
        && player_results
            .iter()
            .filter(|r| r.total_score == player_results.iter().map(|r| r.total_score).max().unwrap_or(0))
            .count()
            > 1;

    FinalScoreResult {
        config: scoring_config,
        player_results,
        rankings,
        is_tied,
        objective_completed,
    }
}

/// Default scoring config when scenario doesn't specify one (fame-only).
fn default_scoring_config() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::Solo,
            overrides: std::collections::BTreeMap::new(),
        },
        modules: vec![],
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::create_solo_game;
    use mk_types::enums::Hero;

    #[test]
    fn base_score_individual_fame() {
        let state = create_solo_game(42, Hero::Arythea);
        let scores = calculate_base_scores(&state.players, BaseScoreMode::IndividualFame);
        assert_eq!(scores.len(), 1);
        assert_eq!(scores[0], state.players[0].fame as i32);
    }

    #[test]
    fn greatest_knowledge_empty_deck() {
        let state = create_solo_game(42, Hero::Arythea);
        // Starting deck has basic actions only, no spells or advanced actions
        let pts = calculate_greatest_knowledge(&state.players[0]);
        assert_eq!(pts, 0);
    }

    #[test]
    fn greatest_beating_no_wounds() {
        let state = create_solo_game(42, Hero::Arythea);
        let pts = calculate_greatest_beating(&state.players[0]);
        assert_eq!(pts, 0);
    }

    #[test]
    fn greatest_leader_no_units() {
        let state = create_solo_game(42, Hero::Arythea);
        let pts = calculate_greatest_leader(&state.players[0]);
        assert_eq!(pts, 0);
    }

    #[test]
    fn calculate_final_scores_solo() {
        let state = create_solo_game(42, Hero::Arythea);
        let result = calculate_final_scores(&state);
        assert_eq!(result.player_results.len(), 1);
        assert_eq!(result.rankings.len(), 1);

        // Solo with achievements enabled — should have 6 category scores
        let pr = &result.player_results[0];
        if let Some(ref achievements) = pr.achievements {
            assert_eq!(achievements.category_scores.len(), 6);
        }
    }

    #[test]
    fn title_bonus_competitive_clear_winner() {
        let base_points = vec![5, 3, 1];
        let config = AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        };
        let bonuses =
            determine_title_bonuses(AchievementCategory::GreatestKnowledge, &base_points, &config);
        // Player 0 wins with 5 points
        assert_eq!(bonuses[0], (TITLE_BONUS_WINNER, true, false));
        assert_eq!(bonuses[1], (0, false, false));
        assert_eq!(bonuses[2], (0, false, false));
    }

    #[test]
    fn title_bonus_competitive_tied() {
        let base_points = vec![5, 5, 1];
        let config = AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        };
        let bonuses =
            determine_title_bonuses(AchievementCategory::GreatestLoot, &base_points, &config);
        // Players 0 and 1 tied
        assert_eq!(bonuses[0], (TITLE_BONUS_TIED, true, true));
        assert_eq!(bonuses[1], (TITLE_BONUS_TIED, true, true));
        assert_eq!(bonuses[2], (0, false, false));
    }

    #[test]
    fn title_bonus_zero_tie_exception() {
        let base_points = vec![0, 0];
        let config = AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        };
        // Greatest Knowledge has zero_tie_exception = true
        let bonuses =
            determine_title_bonuses(AchievementCategory::GreatestKnowledge, &base_points, &config);
        assert_eq!(bonuses[0], (0, false, false));
        assert_eq!(bonuses[1], (0, false, false));
    }

    #[test]
    fn greatest_beating_penalty_competitive() {
        let base_points = vec![-4, -2, 0];
        let config = AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: std::collections::BTreeMap::new(),
        };
        let bonuses =
            determine_title_bonuses(AchievementCategory::GreatestBeating, &base_points, &config);
        // Player 0 has most wounds (most negative), gets the penalty
        assert_eq!(bonuses[0], (TITLE_PENALTY_MOST_WOUNDS, true, false));
        assert_eq!(bonuses[1], (0, false, false));
        assert_eq!(bonuses[2], (0, false, false));
    }

    // =========================================================================
    // Solo Conquest scoring
    // =========================================================================

    use arrayvec::ArrayVec;
    use mk_types::enums::{BasicManaColor, Terrain, TileId};
    use mk_types::hex::HexCoord;
    use mk_types::ids::PlayerId;
    use mk_types::state::{HexState, Site};

    fn solo_conquest_state() -> GameState {
        crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::solo_conquest(),
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
        )
    }

    fn add_city(state: &mut GameState, q: i32, conquered: bool) {
        let owner: PlayerId = state.players[0].id.clone();
        let coord = HexCoord::new(q, 50);
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core5GreenCity,
                site: Some(Site {
                    site_type: SiteType::City,
                    owner: conquered.then(|| owner.clone()),
                    is_conquered: conquered,
                    is_burned: false,
                    city_color: Some(BasicManaColor::Green),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: if conquered { vec![owner] } else { Vec::new() },
            },
        );
    }

    fn module_points(result: &FinalScoreResult, module_type: ScoringModuleType) -> i32 {
        result.player_results[0]
            .module_results
            .iter()
            .find(|m| m.module_type == module_type)
            .map(|m| m.points)
            .unwrap_or_else(|| panic!("missing module {module_type:?}"))
    }

    #[test]
    fn solo_conquest_victory_awards_all_bonuses() {
        let mut state = solo_conquest_state();
        add_city(&mut state, 50, true);
        add_city(&mut state, 60, true);
        state.round = 4;
        state.end_of_round_announced_by = None;
        state.players[0].fame = 12;
        let dummy_cards = state.dummy_player.as_ref().unwrap().deck.len() as i32;
        assert!(dummy_cards > 0);

        let result = calculate_final_scores(&state);

        assert_eq!(result.objective_completed, Some(true));
        // +10 per city (2) + 15 all cities
        assert_eq!(module_points(&result, ScoringModuleType::ObjectiveCompletion), 35);
        // 2 rounds early (+60) + dummy deck cards + 5 (End of Round not announced)
        assert_eq!(
            module_points(&result, ScoringModuleType::TimeEfficiency),
            60 + dummy_cards + 5
        );

        let pr = &result.player_results[0];
        assert_eq!(pr.base_score, 12);
        let achievements = pr.achievements.as_ref().unwrap();
        assert!(
            achievements.category_scores.iter().all(|c| c.title_bonus == 0 && !c.has_title),
            "no titles in solo"
        );
        assert_eq!(
            pr.total_score,
            12 + achievements.total_achievement_points + 35 + 60 + dummy_cards + 5
        );
    }

    #[test]
    fn solo_conquest_failure_awards_city_points_only() {
        let mut state = solo_conquest_state();
        add_city(&mut state, 50, true);
        add_city(&mut state, 60, false);
        state.round = 6;

        let result = calculate_final_scores(&state);

        assert_eq!(result.objective_completed, Some(false));
        assert_eq!(module_points(&result, ScoringModuleType::ObjectiveCompletion), 10);
        assert_eq!(module_points(&result, ScoringModuleType::TimeEfficiency), 0);
    }

    #[test]
    fn solo_conquest_last_round_with_end_of_round_announced() {
        let mut state = solo_conquest_state();
        add_city(&mut state, 50, true);
        add_city(&mut state, 60, true);
        state.round = 6;
        state.end_of_round_announced_by =
            Some(PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID));
        state.dummy_player.as_mut().unwrap().deck.clear();

        let result = calculate_final_scores(&state);

        assert_eq!(result.objective_completed, Some(true));
        assert_eq!(module_points(&result, ScoringModuleType::ObjectiveCompletion), 35);
        assert_eq!(module_points(&result, ScoringModuleType::TimeEfficiency), 0);
    }

    #[test]
    fn unimplemented_modules_contribute_nothing() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.scenario_config = mk_data::scenarios::full_conquest_2p();
        let result = calculate_final_scores(&state);
        assert!(result.player_results.iter().all(|r| r.module_results.is_empty()));
        assert_eq!(result.objective_completed, Some(false));
    }

    #[test]
    fn first_reconnaissance_objective_tracks_city_reveal() {
        let mut state = create_solo_game(42, Hero::Arythea);
        assert_eq!(calculate_final_scores(&state).objective_completed, Some(false));
        state.scenario_end_triggered = true;
        assert_eq!(calculate_final_scores(&state).objective_completed, Some(true));
    }
}
