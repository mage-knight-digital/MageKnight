//! Scoring calculations — achievements, base scores, and final results.
//!
//! Matches the TypeScript scoring system in:
//! - `core/src/engine/scoring/achievementCalculators.ts`
//! - `core/src/engine/scoring/standardAchievements.ts`
//! - `core/src/engine/scoring/baseScore.ts`

use mk_data::cards::{CARD_MYSTERIOUS_BOX, CARD_WOUND};
use mk_types::enums::{DeedCardType, ScenarioEndTrigger, SiteType, Team};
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
pub(crate) fn calculate_greatest_knowledge(player: &PlayerState) -> i32 {
    let (spells, advanced_actions, _) = count_player_deed_card_types(player);

    spells * POINTS_PER_SPELL + advanced_actions * POINTS_PER_ADVANCED_ACTION
}

/// Greatest Loot: +2 per Artifact, +1 per 2 crystals.
pub(crate) fn calculate_greatest_loot(player: &PlayerState) -> i32 {
    let (_, _, artifacts) = count_player_deed_card_types(player);

    let total_crystals =
        player.crystals.red as u32
        + player.crystals.blue as u32
        + player.crystals.green as u32
        + player.crystals.white as u32;
    let crystal_points = (total_crystals / CRYSTALS_PER_POINT) as i32;

    artifacts * POINTS_PER_ARTIFACT + crystal_points
}

/// Greatest Leader: +1 per unit level (wounded = half, floor).
pub(crate) fn calculate_greatest_leader(player: &PlayerState) -> i32 {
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

/// Greatest Conqueror: +2 per shield on keep/mage tower/monastery, plus +1 per
/// Volkare's Camp Hunting Stragglers pursuit shield (#499).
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
    let pursuit_shields = state.volkare_camp.as_ref().map_or(0, |camp| {
        camp.pursued_hexes
            .values()
            .filter(|id| **id == player.id)
            .count() as i32
    });
    count * POINTS_PER_FORTIFIED_SHIELD + pursuit_shields
}

/// Greatest Adventurer: +2 per shield on adventure site (or per-site-type override
/// for Dungeon/Tomb when configured via `AchievementCategoryOverride`).
fn calculate_greatest_adventurer(player: &PlayerState, state: &GameState) -> i32 {
    let dungeon_tomb_pts = state
        .scenario_config
        .scoring_config
        .as_ref()
        .and_then(|sc| sc.achievements.overrides.get(&AchievementCategory::GreatestAdventurer))
        .and_then(|o| o.dungeon_tomb_points_per_shield)
        .map(|p| p as i32)
        .unwrap_or(POINTS_PER_ADVENTURE_SHIELD);
    let mut total = 0i32;
    for hex in state.map.hexes.values() {
        if let Some(ref site) = hex.site {
            if is_adventure_site(site.site_type) {
                let shields = hex
                    .shield_tokens
                    .iter()
                    .filter(|id| **id == player.id)
                    .count() as i32;
                let pts_per_shield = if matches!(site.site_type, SiteType::Dungeon | SiteType::Tomb)
                {
                    dungeon_tomb_pts
                } else {
                    POINTS_PER_ADVENTURE_SHIELD
                };
                total += shields * pts_per_shield;
            }
        }
    }
    total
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

/// Iterate all cards a player owns across deck zones, live banner attachments,
/// and tactic/spell holding zones (`sparing_power_stored`, `time_bending_set_aside_cards`).
/// Temporary Mysterious Box banner attachments are excluded because the physical
/// `mysterious_box` card already lives in `play_area`.
pub fn owned_player_cards(player: &PlayerState) -> impl Iterator<Item = &mk_types::ids::CardId> {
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
        .chain(player.tactic_state.sparing_power_stored.iter())
        .chain(player.time_bending_set_aside_cards.iter())
}

/// Count owned deed card types `(spells, advanced_actions, artifacts, wounds)`
/// across all zones in a single zero-allocation pass.
fn count_owned_deed_card_types_and_wounds(player: &PlayerState) -> (i32, i32, i32, i32) {
    let mut spells = 0i32;
    let mut advanced_actions = 0i32;
    let mut artifacts = 0i32;
    let mut wounds = 0i32;

    for card_id in owned_player_cards(player) {
        if card_id.as_str() == CARD_WOUND {
            wounds += 1;
        } else if let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) {
            match card_def.card_type {
                DeedCardType::Spell => spells += 1,
                DeedCardType::AdvancedAction => advanced_actions += 1,
                DeedCardType::Artifact => artifacts += 1,
                _ => {}
            }
        }
    }

    (spells, advanced_actions, artifacts, wounds)
}

/// Count owned deed card types `(spells, advanced_actions, artifacts)` across all zones
/// (deck zones, live banner attachments, and tactic/spell holding zones).
pub fn count_player_deed_card_types(player: &PlayerState) -> (i32, i32, i32) {
    let (spells, advanced_actions, artifacts, _) = count_owned_deed_card_types_and_wounds(player);
    (spells, advanced_actions, artifacts)
}

/// Count wound cards owned by a player across all owned card zones.
pub fn count_player_wounds(player: &PlayerState) -> usize {
    owned_player_cards(player)
        .filter(|c| c.as_str() == CARD_WOUND)
        .count()
}

/// Count `(total_cards, wounds)` owned by a player across all owned card zones
/// in a single zero-allocation pass.
pub fn count_player_cards_and_wounds(player: &PlayerState) -> (usize, usize) {
    let mut total_cards = 0usize;
    let mut wounds = 0usize;
    for card_id in owned_player_cards(player) {
        total_cards += 1;
        if card_id.as_str() == CARD_WOUND {
            wounds += 1;
        }
    }
    (total_cards, wounds)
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
            zero_tie_exception: true,
            is_negative: false,
        },
        AchievementCategory::GreatestLeader => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: true,
            is_negative: false,
        },
        AchievementCategory::GreatestConqueror => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: true,
            is_negative: false,
        },
        AchievementCategory::GreatestAdventurer => CategoryTitleConfig {
            winner_bonus: TITLE_BONUS_WINNER,
            tied_bonus: TITLE_BONUS_TIED,
            zero_tie_exception: true,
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

/// Count controlled Keeps and Mage Towers for each player (Conquer and Hold VP scoring).
fn count_owned_keeps_and_towers(state: &GameState) -> Vec<(u32, u32)> {
    let mut counts = vec![(0u32, 0u32); state.players.len()];
    for hex in state.map.hexes.values() {
        let Some(site) = hex.site.as_ref() else {
            continue;
        };
        if !site.is_conquered {
            continue;
        }
        let Some(owner) = site.owner.as_ref() else {
            continue;
        };
        let Some(player_idx) = state.players.iter().position(|p| &p.id == owner) else {
            continue;
        };
        match site.site_type {
            SiteType::Keep => counts[player_idx].0 += 1,
            SiteType::MageTower => counts[player_idx].1 += 1,
            _ => {}
        }
    }
    counts
}

/// Effective Fame score for a player (Fame + faction tokens).
fn effective_fame(player: &PlayerState) -> i32 {
    player.fame + player.faction_tokens.len() as i32
}

/// Calculate base scores for each player group (singletons for solo/FFA/coop, teams for 2v2).
fn calculate_base_scores_for_groups(
    state: &GameState,
    groups: &[Vec<usize>],
    mode: BaseScoreMode,
    has_vp_module: bool,
) -> Vec<i32> {
    match mode {
        BaseScoreMode::IndividualFame => groups
            .iter()
            .map(|members| members.iter().map(|&i| effective_fame(&state.players[i])).sum())
            .collect(),
        BaseScoreMode::LowestFame => {
            if state.scenario_config.teams_enabled {
                groups
                    .iter()
                    .map(|members| {
                        members
                            .iter()
                            .map(|&i| effective_fame(&state.players[i]))
                            .min()
                            .unwrap_or(0)
                    })
                    .collect()
            } else {
                let lowest = state.players.iter().map(effective_fame).min().unwrap_or(0);
                vec![lowest; groups.len()]
            }
        }
        BaseScoreMode::VictoryPoints if !has_vp_module => {
            let vp_counts = count_owned_keeps_and_towers(state);
            groups
                .iter()
                .map(|members| {
                    members
                        .iter()
                        .map(|&i| vp_counts[i].0 as i32 * 3 + vp_counts[i].1 as i32 * 2)
                        .sum()
                })
                .collect()
        }
        BaseScoreMode::VictoryPoints | BaseScoreMode::None => vec![0; groups.len()],
    }
}

/// Calculate base scores for all players based on the scoring mode.
#[cfg(test)]
fn calculate_base_scores(
    state: &GameState,
    mode: BaseScoreMode,
    has_vp_module: bool,
) -> Vec<i32> {
    let groups: Vec<Vec<usize>> = (0..state.players.len()).map(|i| vec![i]).collect();
    calculate_base_scores_for_groups(state, &groups, mode, has_vp_module)
}

// =============================================================================
// Achievement scoring
// =============================================================================

/// Calculate full achievement results for each player group (singletons for
/// solo/FFA/coop, teams for 2v2). Within a group, picks the best teammate's
/// score per category (most negative for `GreatestBeating`).
fn calculate_achievements_for_groups(
    state: &GameState,
    groups: &[Vec<usize>],
    config: &AchievementsConfig,
) -> Vec<AchievementScoreResult> {
    let mut results: Vec<AchievementScoreResult> = groups
        .iter()
        .map(|_| AchievementScoreResult {
            category_scores: Vec::new(),
            total_achievement_points: 0,
        })
        .collect();

    for &category in &ALL_ACHIEVEMENT_CATEGORIES {
        let per_player: Vec<i32> = state
            .players
            .iter()
            .map(|p| calculate_category_base_points(category, p, state))
            .collect();
        let is_negative = get_title_config(category).is_negative;
        let base_points: Vec<i32> = groups
            .iter()
            .map(|members| {
                let iter = members.iter().map(|&i| per_player[i]);
                if is_negative {
                    iter.min().unwrap_or(0)
                } else {
                    iter.max().unwrap_or(0)
                }
            })
            .collect();

        let title_name = config
            .overrides
            .get(&category)
            .and_then(|ovr| ovr.title_name.clone());

        // Determine effective points and title bonuses based on mode
        match config.mode {
            AchievementMode::Competitive => {
                let title_bonuses = determine_title_bonuses(category, &base_points, config);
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
                        title_name: title_name.clone(),
                    });
                    results[i].total_achievement_points += total;
                }
            }
            AchievementMode::Solo => {
                // No titles in solo mode
                for (i, base) in base_points.iter().enumerate() {
                    results[i].category_scores.push(AchievementCategoryScore {
                        category,
                        base_points: *base,
                        title_bonus: 0,
                        total_points: *base,
                        has_title: false,
                        is_tied: false,
                        title_name: title_name.clone(),
                    });
                    results[i].total_achievement_points += *base;
                }
            }
            AchievementMode::CoopBestOnly | AchievementMode::CoopLowestOnly => {
                // Full Cooperation: award one shared team score across all humans per
                // category with zero Titles.
                // - CoopBestOnly: best score (most negative for Greatest Beating).
                // - CoopLowestOnly (Balanced Development): lowest score across all
                //   6 categories (min yields the biggest penalty for Greatest Beating).
                let use_min = config.mode == AchievementMode::CoopLowestOnly || is_negative;
                let team_score = if use_min {
                    base_points.iter().copied().min().unwrap_or(0)
                } else {
                    base_points.iter().copied().max().unwrap_or(0)
                };
                for result in &mut results {
                    result.category_scores.push(AchievementCategoryScore {
                        category,
                        base_points: team_score,
                        title_bonus: 0,
                        total_points: team_score,
                        has_title: false,
                        is_tied: false,
                        title_name: title_name.clone(),
                    });
                    result.total_achievement_points += team_score;
                }
            }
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

/// Whether `site` is a conquered City, or a conquered Volkare's Camp in a
/// city-replacement variant (#499).
fn is_conquered_city_or_camp(state: &GameState, site: &mk_types::state::Site) -> bool {
    site.is_conquered
        && (site.site_type == SiteType::City
            || (site.site_type == SiteType::VolkaresCamp
                && state.scenario_config.uses_volkare_camp_city_replacement()))
}

/// Returns `true` when `coord` is the canonical city anchor (not a Megapolis partner hex),
/// without allocating a `HexCoord::key()` string.
fn is_city_anchor(state: &GameState, coord: mk_types::hex::HexCoord) -> bool {
    !state.cities.iter().any(|(left_key, city)| {
        city.partner_coord == Some(coord)
            && state.map.hexes.get(left_key).is_some_and(|h| h.coord != coord)
    })
}

/// Number of conquered cities on the map (each Megapolis counts once via its anchor hex,
/// plus conquered Volkare's Camp in city-replacement variants).
pub fn conquered_city_count(state: &GameState) -> u32 {
    let cities = state
        .map
        .hexes
        .values()
        .filter(|hex| {
            hex.site
                .as_ref()
                .is_some_and(|s| s.site_type == SiteType::City && s.is_conquered)
                && is_city_anchor(state, hex.coord)
        })
        .count() as u32;
    let camp = u32::from(
        state.scenario_config.uses_volkare_camp_city_replacement()
            && state.volkare_camp.as_ref().is_some_and(|c| c.is_conquered),
    );
    cities + camp
}

pub(crate) fn city_objective_completed(state: &GameState) -> bool {
    let config = &state.scenario_config;
    let collected = if config.destroyed_cities {
        state.players.iter().map(|p| p.relic_pieces).sum()
    } else {
        conquered_city_count(state)
    };
    config.city_tile_count > 0 && collected >= config.city_tile_count
}

/// Returns true when both tile decks are empty and all mines on the map are conquered.
pub(crate) fn are_all_tiles_revealed_and_mines_liberated(state: &GameState) -> bool {
    let all_tiles_revealed =
        state.map.tile_deck.countryside.is_empty() && state.map.tile_deck.core.is_empty();
    let all_mines_conquered = state
        .map
        .hexes
        .values()
        .filter_map(|h| h.site.as_ref())
        .filter(|s| s.site_type == SiteType::Mine)
        .all(|s| s.is_conquered);
    all_tiles_revealed && all_mines_conquered
}

/// Whether the scenario objective was achieved (victory vs. failure).
///
/// `None` for scenarios that only end on the round limit (no pass/fail objective).
fn scenario_objective_completed(state: &GameState) -> Option<bool> {
    match state.scenario_config.end_trigger {
        ScenarioEndTrigger::RoundLimit | ScenarioEndTrigger::PortalReturn => None,
        ScenarioEndTrigger::CityRevealed => Some(state.scenario_end_triggered),
        ScenarioEndTrigger::CityConquered => Some(city_objective_completed(state)),
        ScenarioEndTrigger::TilesRevealedAndMinesLiberated => {
            Some(are_all_tiles_revealed_and_mines_liberated(state))
        }
        ScenarioEndTrigger::DruidNights => None,
        ScenarioEndTrigger::AllDungeonsConqueredAndMapRevealed => {
            Some(crate::dungeon_lords::are_all_dungeons_conquered_and_map_revealed(state))
        }
        ScenarioEndTrigger::VolkareDefeated => Some(
            !state.volkare_quest.as_ref().is_some_and(|vq| vq.volkare_won)
                && state.volkare.as_ref().is_some_and(|v| v.is_defeated),
        ),
        ScenarioEndTrigger::FactionLeadersDefeated => Some(
            !state.faction_leaders.is_empty()
                && state.faction_leaders.values().all(|l| l.defeated),
        ),
        ScenarioEndTrigger::GraveyardsSealedAndLeaderDefeated => Some(
            crate::faction_scenarios::all_graveyards_sealed_and_leader_defeated(state),
        ),
    }
}

// =============================================================================
// Scoring modules
// =============================================================================

/// Score all configured modules for each player group (singletons for
/// solo/FFA/coop, teams for 2v2).
///
/// Shared modules (`ObjectiveCompletion`, `TimeEfficiency`) produce identical
/// results for all groups; competitive counted modules (`CityConquest`, `Mine`,
/// `Relic`) pick the best member per group and award cross-group titles;
/// `VictoryPoints` sums keeps and towers across each group.
fn calculate_module_results_for_groups(
    state: &GameState,
    groups: &[Vec<usize>],
    modules: &[ScoringModuleConfig],
    objective_completed: Option<bool>,
) -> Vec<Vec<ModuleScoreResult>> {
    let mut per_group: Vec<Vec<ModuleScoreResult>> = vec![Vec::new(); groups.len()];
    let mut cached_vp_counts: Option<Vec<(u32, u32)>> = None;

    for module in modules {
        match module {
            ScoringModuleConfig::ObjectiveCompletion(config) => {
                let shared = score_objective_completion(state, config);
                for results in &mut per_group {
                    results.push(shared.clone());
                }
            }
            ScoringModuleConfig::TimeEfficiency(config) => {
                let shared =
                    score_time_efficiency(state, config, objective_completed == Some(true));
                for results in &mut per_group {
                    results.push(shared.clone());
                }
            }
            ScoringModuleConfig::CityConquest(config) => {
                let (led, participated) = count_city_conquest_per_player(state);
                let (group_led, group_participated): (Vec<u32>, Vec<u32>) = groups
                    .iter()
                    .map(|members| {
                        pick_best_team_pair(
                            members,
                            &led,
                            &participated,
                            config.leader_points,
                            config.participant_points,
                        )
                    })
                    .unzip();
                let scores = score_competitive_counted_module(
                    ScoringModuleType::CityConquest,
                    [
                        ("City leader", &group_led, config.leader_points),
                        (
                            "City participant",
                            &group_participated,
                            config.participant_points,
                        ),
                    ],
                    "No cities conquered",
                    CompetitiveTitleSpec {
                        name: Some(&config.title_name),
                        bonus: config.title_bonus,
                        tied_bonus: config.title_tied_bonus,
                    },
                );
                for (results, score) in per_group.iter_mut().zip(scores) {
                    results.push(score);
                }
            }
            ScoringModuleConfig::Mine(config) => {
                let (countryside, core) = count_mines_per_player(state);
                let (group_countryside, group_core): (Vec<u32>, Vec<u32>) = groups
                    .iter()
                    .map(|members| {
                        pick_best_team_pair(
                            members,
                            &countryside,
                            &core,
                            config.countryside_points,
                            config.core_points,
                        )
                    })
                    .unzip();
                let scores = score_competitive_counted_module(
                    ScoringModuleType::Mine,
                    [
                        (
                            "Countryside mines",
                            &group_countryside,
                            config.countryside_points,
                        ),
                        ("Core mines", &group_core, config.core_points),
                    ],
                    "No mines liberated",
                    CompetitiveTitleSpec {
                        name: Some(&config.title_name),
                        bonus: config.title_bonus,
                        tied_bonus: config.title_tied_bonus,
                    },
                );
                for (results, score) in per_group.iter_mut().zip(scores) {
                    results.push(score);
                }
            }
            ScoringModuleConfig::VictoryPoints(config) => {
                let vp_counts =
                    cached_vp_counts.get_or_insert_with(|| count_owned_keeps_and_towers(state));
                for (results, members) in per_group.iter_mut().zip(groups) {
                    let keeps: u32 = members.iter().map(|&i| vp_counts[i].0).sum();
                    let towers: u32 = members.iter().map(|&i| vp_counts[i].1).sum();
                    results.push(build_victory_points_module_result(keeps, towers, config));
                }
            }
            ScoringModuleConfig::Relic(config) => {
                if config.title_name.is_none() {
                    let shared = score_relic_shared(state, config);
                    for results in &mut per_group {
                        results.push(shared.clone());
                    }
                } else {
                    let counts: Vec<u32> = groups
                        .iter()
                        .map(|members| {
                            members
                                .iter()
                                .map(|&i| state.players[i].relic_pieces)
                                .max()
                                .unwrap_or(0)
                        })
                        .collect();
                    let scores = score_competitive_counted_module(
                        ScoringModuleType::Relic,
                        [("Relic pieces", &counts, config.points_per_piece)],
                        "No relic pieces found",
                        CompetitiveTitleSpec {
                            name: config.title_name.as_deref(),
                            bonus: config.title_bonus.unwrap_or_default(),
                            tied_bonus: config.title_tied_bonus.unwrap_or_default(),
                        },
                    );
                    for (results, score) in per_group.iter_mut().zip(scores) {
                        results.push(score);
                    }
                }
            }
            ScoringModuleConfig::Volkare(config) => {
                let (remaining_cards, points) =
                    volkare_module_points(state, config, objective_completed == Some(true));
                let result = if objective_completed == Some(true) {
                    ModuleScoreResult {
                        module_type: ScoringModuleType::Volkare,
                        points,
                        breakdown: vec![
                            ModuleScoreBreakdown {
                                description: format!(
                                    "Defeated Volkare ({} + {}×{}) × {:.1}",
                                    config.base_bonus,
                                    remaining_cards,
                                    config.points_per_card,
                                    config.race_multiplier
                                ),
                                points,
                                quantity: Some(remaining_cards.max(0) as u32),
                            },
                        ],
                        title: None,
                    }
                } else {
                    ModuleScoreResult {
                        module_type: ScoringModuleType::Volkare,
                        points: 0,
                        breakdown: vec![ModuleScoreBreakdown {
                            description: "Volkare not defeated".to_string(),
                            points: 0,
                            quantity: None,
                        }],
                        title: None,
                    }
                };
                for results in &mut per_group {
                    results.push(result.clone());
                }
            }
            ScoringModuleConfig::Faction(config) => {
                if let Some(scores) = score_faction_module(state, groups, config) {
                    for (results, score) in per_group.iter_mut().zip(scores) {
                        results.push(score);
                    }
                }
            }
        }
    }

    per_group
}

struct CompetitiveTitleSpec<'a> {
    name: Option<&'a str>,
    bonus: i32,
    tied_bonus: i32,
}

/// Shared scoring assembly for competitive counted modules (`CityConquest`, `Mine`, `Relic`):
/// computes per-player base points, emits non-zero category rows, awards the
/// competitive title (single winner or non-zero tie), applies empty fallback, and
/// constructs each player's `ModuleScoreResult`.
fn score_competitive_counted_module<const N: usize>(
    module_type: ScoringModuleType,
    categories: [(&str, &[u32], i32); N],
    empty_fallback: &str,
    title_spec: CompetitiveTitleSpec<'_>,
) -> Vec<ModuleScoreResult> {
    let player_count = categories[0].1.len();
    let base_points: Vec<i32> = (0..player_count)
        .map(|i| {
            categories
                .iter()
                .map(|(_, counts, pts)| counts[i] as i32 * pts)
                .sum()
        })
        .collect();
    let max_base = base_points.iter().copied().max().unwrap_or(0);
    let max_count = base_points.iter().filter(|&&pts| pts == max_base).count();

    (0..player_count)
        .map(|i| {
            let mut breakdown = Vec::new();
            for &(label, counts, pts) in &categories {
                if counts[i] > 0 {
                    breakdown.push(ModuleScoreBreakdown {
                        description: label.to_string(),
                        points: counts[i] as i32 * pts,
                        quantity: Some(counts[i]),
                    });
                }
            }

            let winning_title = title_spec.name.filter(|_| max_base > 0 && base_points[i] == max_base);
            let title = winning_title.map(|name| {
                let is_tied = max_count > 1;
                let bonus = if is_tied {
                    title_spec.tied_bonus
                } else {
                    title_spec.bonus
                };
                let description = if is_tied {
                    format!("{name} (tied)")
                } else {
                    name.to_string()
                };
                breakdown.push(ModuleScoreBreakdown {
                    description,
                    points: bonus,
                    quantity: None,
                });
                ModuleTitle {
                    name: name.to_string(),
                    bonus,
                    is_tied,
                }
            });

            if breakdown.is_empty() {
                breakdown.push(ModuleScoreBreakdown {
                    description: empty_fallback.to_string(),
                    points: 0,
                    quantity: Some(0),
                });
            }

            let points = base_points[i] + title.as_ref().map_or(0, |t| t.bonus);
            ModuleScoreResult {
                module_type,
                points,
                breakdown,
                title,
            }
        })
        .collect()
}

struct ObjectiveProgress {
    completed: u32,
    total: u32,
    every_player_participated: bool,
    every_player_completed_all: bool,
    participation_label: &'static str,
    completed_all_label: &'static str,
}

/// Count `(site_shields, leader_shields, highest_marked_level)` for one player and faction
/// without heap allocations.
fn player_faction_token_counts(
    state: &GameState,
    player_id: &mk_types::ids::PlayerId,
    faction: mk_types::enums::Faction,
) -> (u32, u32, u8) {
    use mk_types::enums::Faction;

    let mut site_shields = 0u32;
    for hex in state.map.hexes.values() {
        if hex.shield_tokens.is_empty() {
            continue;
        }
        let player_shields = hex
            .shield_tokens
            .iter()
            .filter(|id| *id == player_id)
            .count() as u32;
        if player_shields == 0 {
            continue;
        }
        let effective_site = state
            .map
            .overlay_tiles
            .values()
            .find(|o| o.coord == hex.coord)
            .map(|o| mk_data::sites::get_overlay_properties(o.overlay_type).site_type)
            .or_else(|| hex.site.as_ref().map(|s| s.site_type));
        let matches_faction = effective_site.is_some_and(|st| match faction {
            Faction::Elementalist => {
                matches!(st, SiteType::MagicalGlade | SiteType::HiddenValley)
            }
            Faction::DarkCrusaders => {
                matches!(st, SiteType::Graveyard | SiteType::Necropolis)
            }
        });
        if matches_faction {
            site_shields += player_shields;
        }
    }

    let mut leader_shields = 0u32;
    let mut highest_level = 0u8;
    if let Some(leader) = state.faction_leaders.get(&faction) {
        for (&lvl, owner) in &leader.marked_levels {
            if owner == player_id {
                leader_shields += 1;
                highest_level = highest_level.max(lvl);
            }
        }
    }
    (site_shields, leader_shields, highest_level)
}

/// Score a Shades of Tezla competitive faction module ("Greatest Enemy").
///
/// Counts each player's shields on faction-affiliated sites (Glade/HiddenValley for
/// Elementalist, Graveyard/Necropolis for Dark Crusaders — never Friendly Cities) plus
/// their shields on that faction leader's dial. Ties break by highest marked leader level;
/// remaining non-zero ties split `title_tied_bonus`.
fn score_faction_module(
    state: &GameState,
    groups: &[Vec<usize>],
    config: &FactionModuleConfig,
) -> Option<Vec<ModuleScoreResult>> {
    use mk_types::enums::Faction;

    let faction = match config.faction_name.as_str() {
        FACTION_ELEMENTALIST_SCORING_ID => Faction::Elementalist,
        FACTION_DARK_CRUSADERS_SCORING_ID => Faction::DarkCrusaders,
        _ => return None,
    };

    let per_player: Vec<(u32, u32, u8)> = state
        .players
        .iter()
        .map(|player| player_faction_token_counts(state, &player.id, faction))
        .collect();

    let per_group: Vec<(u32, u32, u8)> = groups
        .iter()
        .map(|members| {
            members
                .iter()
                .map(|&idx| per_player[idx])
                .max_by_key(|&(site, leader, lvl)| (site + leader, lvl))
                .unwrap_or((0, 0, 0))
        })
        .collect();

    let max_total = per_group
        .iter()
        .map(|&(site, leader, _)| site + leader)
        .max()
        .unwrap_or(0);
    let max_level_among_top = per_group
        .iter()
        .filter(|&&(site, leader, _)| site + leader == max_total)
        .map(|&(_, _, lvl)| lvl)
        .max()
        .unwrap_or(0);
    let winner_count = per_group
        .iter()
        .filter(|&&(site, leader, lvl)| {
            max_total > 0 && site + leader == max_total && lvl == max_level_among_top
        })
        .count();

    let results = per_group
        .into_iter()
        .map(|(site_shields, leader_shields, highest_level)| {
            let total = site_shields + leader_shields;
            let mut breakdown = Vec::new();
            if total > 0 {
                breakdown.push(ModuleScoreBreakdown {
                    description: format!("{} tokens", config.title_name),
                    points: 0,
                    quantity: Some(total),
                });
            }
            let is_winner = max_total > 0 && total == max_total && highest_level == max_level_among_top;
            let title = is_winner.then(|| {
                let is_tied = winner_count > 1;
                let bonus = if is_tied {
                    config.title_tied_bonus
                } else {
                    config.title_bonus
                };
                let description = if is_tied {
                    format!("{} (tied)", config.title_name)
                } else {
                    config.title_name.clone()
                };
                breakdown.push(ModuleScoreBreakdown {
                    description,
                    points: bonus,
                    quantity: None,
                });
                ModuleTitle {
                    name: config.title_name.clone(),
                    bonus,
                    is_tied,
                }
            });
            if breakdown.is_empty() {
                breakdown.push(ModuleScoreBreakdown {
                    description: "No faction tokens".to_string(),
                    points: 0,
                    quantity: Some(0),
                });
            }
            let points = title.as_ref().map_or(0, |t| t.bonus);
            ModuleScoreResult {
                module_type: ScoringModuleType::Faction,
                points,
                breakdown,
                title,
            }
        })
        .collect();
    Some(results)
}

/// Progress and participation flags for a known objective ID. Returns `None` for unknown objectives.
fn objective_progress(state: &GameState, objective_id: &str) -> Option<ObjectiveProgress> {
    match objective_id {
        OBJECTIVE_CITIES_CONQUERED => {
            let completed = conquered_city_count(state);
            let total = state.scenario_config.city_tile_count;
            // Every player must be the leader of at least one conquered city (or Camp).
            let every_player_participated = state.players.iter().all(|player| {
                state.map.hexes.values().any(|hex| {
                    hex.site
                        .as_ref()
                        .is_some_and(|s| is_conquered_city_or_camp(state, s))
                        && is_city_anchor(state, hex.coord)
                        && crate::end_turn::resolve_city_leader(&hex.shield_tokens)
                            == Some(&player.id)
                })
            });
            Some(ObjectiveProgress {
                completed,
                total,
                every_player_participated,
                every_player_completed_all: false,
                participation_label: "every player leads a city",
                completed_all_label: "every player completed all",
            })
        }
        OBJECTIVE_FACTION_LEADERS_DEFEATED => {
            let completed = state.faction_leaders.values().filter(|l| l.defeated).count() as u32;
            let total = state.faction_leaders.len() as u32;
            let has_actors = !state.players.is_empty() && !state.faction_leaders.is_empty();
            let every_player_participated = has_actors
                && state.players.iter().all(|player| {
                    state
                        .faction_leaders
                        .values()
                        .any(|leader| leader.marked_levels.values().any(|owner| owner == &player.id))
                });
            let every_player_completed_all = has_actors
                && state.players.iter().all(|player| {
                    state
                        .faction_leaders
                        .values()
                        .all(|leader| leader.marked_levels.values().any(|owner| owner == &player.id))
                });
            Some(ObjectiveProgress {
                completed,
                total,
                every_player_participated,
                every_player_completed_all,
                participation_label: "every player has a Shield on a Faction Leader",
                completed_all_label: "every player has a Shield on all Faction Leaders",
            })
        }
        OBJECTIVE_GRAVEYARDS_SEALED => {
            let completed = crate::faction_scenarios::sealed_graveyard_count(state);
            let total = crate::faction_scenarios::expected_graveyard_count(state);
            Some(ObjectiveProgress {
                completed,
                total,
                every_player_participated: false,
                every_player_completed_all: false,
                participation_label: "",
                completed_all_label: "every player completed all",
            })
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
    let mut all_completed = !config.objectives.is_empty();
    for objective in &config.objectives {
        let Some(progress) = objective_progress(state, &objective.id) else {
            all_completed = false;
            continue;
        };
        if !(progress.total > 0 && progress.completed >= progress.total) {
            all_completed = false;
        }
        breakdown.push(ModuleScoreBreakdown {
            description: objective.description.clone(),
            points: progress.completed as i32 * objective.points_each,
            quantity: Some(progress.completed),
        });
        if let Some(bonus) = objective.all_completed_bonus {
            if progress.total > 0 && progress.completed >= progress.total {
                breakdown.push(ModuleScoreBreakdown {
                    description: format!("{}: all completed", objective.description),
                    points: bonus,
                    quantity: None,
                });
            }
        }
        if let Some(bonus) = objective.every_player_participated_bonus {
            if progress.every_player_participated {
                breakdown.push(ModuleScoreBreakdown {
                    description: format!(
                        "{}: {}",
                        objective.description, progress.participation_label
                    ),
                    points: bonus,
                    quantity: None,
                });
            }
        }
        if let Some(bonus) = objective.every_player_completed_all_bonus {
            if progress.every_player_completed_all {
                breakdown.push(ModuleScoreBreakdown {
                    description: format!(
                        "{}: {}",
                        objective.description, progress.completed_all_label
                    ),
                    points: bonus,
                    quantity: None,
                });
            }
        }
    }
    if all_completed {
        if let Some(bonus) = config.all_objectives_completed_bonus {
            breakdown.push(ModuleScoreBreakdown {
                description: "All objectives completed".to_string(),
                points: bonus,
                quantity: None,
            });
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

/// Shared Relic scoring for solo and cooperative scenarios.
fn score_relic_shared(state: &GameState, config: &RelicModuleConfig) -> ModuleScoreResult {
    let total_pieces: u32 = state.players.iter().map(|p| p.relic_pieces).sum();
    let mut breakdown = vec![ModuleScoreBreakdown {
        description: "Relic pieces".to_string(),
        points: total_pieces as i32 * config.points_per_piece,
        quantity: Some(total_pieces),
    }];
    if let Some(bonus) = config.every_player_found_bonus {
        if !state.players.is_empty() && state.players.iter().all(|p| p.relic_pieces >= 1) {
            breakdown.push(ModuleScoreBreakdown {
                description: "Relic pieces: every player found at least one".to_string(),
                points: bonus,
                quantity: None,
            });
        }
    }
    if let Some(bonus) = config.all_pieces_found_bonus {
        if city_objective_completed(state) {
            breakdown.push(ModuleScoreBreakdown {
                description: "Relic pieces: all found".to_string(),
                points: bonus,
                quantity: None,
            });
        }
    }
    let points = breakdown.iter().map(|b| b.points).sum();
    ModuleScoreResult {
        module_type: ScoringModuleType::Relic,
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
        if config.points_per_early_round != 0 {
            let early_rounds = state.scenario_config.total_rounds.saturating_sub(state.round);
            breakdown.push(ModuleScoreBreakdown {
                description: "Rounds finished early".to_string(),
                points: early_rounds as i32 * config.points_per_early_round,
                quantity: Some(early_rounds),
            });
        }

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

fn volkare_module_points(
    state: &GameState,
    config: &VolkareModuleConfig,
    objective_completed: bool,
) -> (i32, i32) {
    let remaining_cards = state
        .volkare
        .as_ref()
        .map_or(0, |v| v.deed_deck.len() as i32);
    if objective_completed {
        let subtotal = config.base_bonus + (remaining_cards * config.points_per_card);
        let points = (subtotal as f32 * config.race_multiplier).round() as i32;
        (remaining_cards, points)
    } else {
        (remaining_cards, 0)
    }
}

fn objective_completion_points(
    state: &GameState,
    config: &ObjectiveCompletionModuleConfig,
) -> i32 {
    let mut total = 0i32;
    let mut all_completed = !config.objectives.is_empty();
    for objective in &config.objectives {
        let Some(progress) = objective_progress(state, &objective.id) else {
            all_completed = false;
            continue;
        };
        let is_complete = progress.total > 0 && progress.completed >= progress.total;
        if !is_complete {
            all_completed = false;
        }
        total += progress.completed as i32 * objective.points_each;
        if let Some(bonus) = objective.all_completed_bonus {
            if is_complete {
                total += bonus;
            }
        }
        if let Some(bonus) = objective.every_player_participated_bonus {
            if progress.every_player_participated {
                total += bonus;
            }
        }
        if let Some(bonus) = objective.every_player_completed_all_bonus {
            if progress.every_player_completed_all {
                total += bonus;
            }
        }
    }
    if all_completed {
        if let Some(bonus) = config.all_objectives_completed_bonus {
            total += bonus;
        }
    }
    total
}

fn time_efficiency_points(
    state: &GameState,
    config: &TimeEfficiencyModuleConfig,
    objective_completed: bool,
) -> i32 {
    if !objective_completed {
        return 0;
    }
    let mut total = 0i32;
    if config.points_per_early_round != 0 {
        let early_rounds = state.scenario_config.total_rounds.saturating_sub(state.round);
        total += early_rounds as i32 * config.points_per_early_round;
    }
    let dummy_cards = state
        .dummy_player
        .as_ref()
        .map_or(0, |dummy| dummy.deck.len() as u32);
    total += dummy_cards as i32 * config.points_per_dummy_card;
    if state.end_of_round_announced_by.is_none() {
        total += config.bonus_if_round_not_announced;
    }
    total
}

fn count_player_owned_keeps_and_towers(
    state: &GameState,
    player_id: &mk_types::ids::PlayerId,
) -> (u32, u32) {
    let mut keeps = 0u32;
    let mut towers = 0u32;
    for hex in state.map.hexes.values() {
        let Some(site) = hex.site.as_ref() else {
            continue;
        };
        if !site.is_conquered || site.owner.as_ref() != Some(player_id) {
            continue;
        }
        match site.site_type {
            SiteType::Keep => keeps += 1,
            SiteType::MageTower => towers += 1,
            _ => {}
        }
    }
    (keeps, towers)
}

// =============================================================================
// Zero-allocation live solo score
// =============================================================================

/// Live score breakdown for a solo (1-player) game without heap allocations.
///
/// Mirrors `calculate_final_scores(state).player_results[0]` so vectorized RL
/// environments can compute exact per-step `objective_score_deltas` and
/// `game_score_deltas` without constructing breakdown strings or vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoloLiveScore {
    pub base_score: i32,
    pub achievement_points: i32,
    /// Sum of the 5 non-wound base achievement categories (excluding `GreatestBeating`).
    pub achievement_points_no_wounds: i32,
    /// Non-time scenario objective modules (e.g. `ObjectiveCompletion`, `Relic`,
    /// `Volkare`, `VictoryPoints`, etc.).
    pub objective_points: i32,
    /// `TimeEfficiency` module points (only awarded when the scenario objective is completed).
    pub time_efficiency_points: i32,
    pub total_score: i32,
}

/// Compute `(non_wound_base_achievements, greatest_beating)` in a single pass over
/// the player's owned cards and map hexes with zero heap allocations.
fn solo_base_achievement_points(player: &PlayerState, state: &GameState) -> (i32, i32) {
    let (spells, advanced_actions, artifacts, wounds) =
        count_owned_deed_card_types_and_wounds(player);

    let knowledge = spells * POINTS_PER_SPELL + advanced_actions * POINTS_PER_ADVANCED_ACTION;
    let total_crystals = player.crystals.red as u32
        + player.crystals.blue as u32
        + player.crystals.green as u32
        + player.crystals.white as u32;
    let loot = artifacts * POINTS_PER_ARTIFACT + (total_crystals / CRYSTALS_PER_POINT) as i32;
    let leader = calculate_greatest_leader(player);
    let beating = wounds * POINTS_PER_WOUND;

    let dungeon_tomb_pts = state
        .scenario_config
        .scoring_config
        .as_ref()
        .and_then(|sc| sc.achievements.overrides.get(&AchievementCategory::GreatestAdventurer))
        .and_then(|o| o.dungeon_tomb_points_per_shield)
        .map(|p| p as i32)
        .unwrap_or(POINTS_PER_ADVENTURE_SHIELD);
    let mut fortified_shields = 0i32;
    let mut adventurer = 0i32;
    for hex in state.map.hexes.values() {
        if hex.shield_tokens.is_empty() {
            continue;
        }
        let Some(ref site) = hex.site else {
            continue;
        };
        let shields = hex
            .shield_tokens
            .iter()
            .filter(|id| **id == player.id)
            .count() as i32;
        if shields == 0 {
            continue;
        }
        if is_fortified_site(site.site_type) {
            fortified_shields += shields;
        } else if is_adventure_site(site.site_type) {
            let pts_per_shield = if matches!(site.site_type, SiteType::Dungeon | SiteType::Tomb) {
                dungeon_tomb_pts
            } else {
                POINTS_PER_ADVENTURE_SHIELD
            };
            adventurer += shields * pts_per_shield;
        }
    }
    let pursuit_shields = state.volkare_camp.as_ref().map_or(0, |camp| {
        camp.pursued_hexes
            .values()
            .filter(|id| **id == player.id)
            .count() as i32
    });
    let conqueror = fortified_shields * POINTS_PER_FORTIFIED_SHIELD + pursuit_shields;

    (knowledge + loot + leader + conqueror + adventurer, beating)
}

/// Compute the live official score for a solo (1-player) game with zero heap allocations.
pub fn calculate_solo_live_score(state: &GameState) -> SoloLiveScore {
    let Some(player) = state.players.first() else {
        return SoloLiveScore::default();
    };
    let (achievement_points_no_wounds, greatest_beating) =
        solo_base_achievement_points(player, state);

    let Some(scoring_config) = state.scenario_config.scoring_config.as_ref() else {
        let base_score = effective_fame(player);
        return SoloLiveScore {
            base_score,
            achievement_points: 0,
            achievement_points_no_wounds,
            objective_points: 0,
            time_efficiency_points: 0,
            total_score: base_score,
        };
    };

    let has_vp_module = scoring_config
        .modules
        .iter()
        .any(|m| matches!(m, ScoringModuleConfig::VictoryPoints(_)));

    let base_score = match scoring_config.base_score_mode {
        BaseScoreMode::IndividualFame | BaseScoreMode::LowestFame => effective_fame(player),
        BaseScoreMode::VictoryPoints if !has_vp_module => {
            let (keeps, towers) = count_player_owned_keeps_and_towers(state, &player.id);
            keeps as i32 * 3 + towers as i32 * 2
        }
        BaseScoreMode::VictoryPoints | BaseScoreMode::None => 0,
    };

    let achievement_points = if scoring_config.achievements.enabled {
        let mut total = achievement_points_no_wounds + greatest_beating;
        if scoring_config.achievements.mode == AchievementMode::Competitive {
            for &category in &ALL_ACHIEVEMENT_CATEGORIES {
                let default_bonus = get_title_config(category).winner_bonus;
                total += scoring_config
                    .achievements
                    .overrides
                    .get(&category)
                    .and_then(|ovr| ovr.title_bonus)
                    .unwrap_or(default_bonus);
            }
        }
        total
    } else {
        0
    };

    let objective_completed = scenario_objective_completed(state) == Some(true);
    let mut objective_points = 0i32;
    let mut time_efficiency = 0i32;

    for module in &scoring_config.modules {
        match module {
            ScoringModuleConfig::ObjectiveCompletion(config) => {
                objective_points += objective_completion_points(state, config);
            }
            ScoringModuleConfig::TimeEfficiency(config) => {
                time_efficiency += time_efficiency_points(state, config, objective_completed);
            }
            ScoringModuleConfig::Relic(config) => {
                if config.title_name.is_none() {
                    let total_pieces: u32 = state.players.iter().map(|p| p.relic_pieces).sum();
                    objective_points += total_pieces as i32 * config.points_per_piece;
                    if let Some(bonus) = config.every_player_found_bonus {
                        if state.players.iter().all(|p| p.relic_pieces >= 1) {
                            objective_points += bonus;
                        }
                    }
                    if let Some(bonus) = config.all_pieces_found_bonus {
                        if city_objective_completed(state) {
                            objective_points += bonus;
                        }
                    }
                } else {
                    let base = player.relic_pieces as i32 * config.points_per_piece;
                    let title = if base > 0 {
                        config.title_bonus.unwrap_or_default()
                    } else {
                        0
                    };
                    objective_points += base + title;
                }
            }
            ScoringModuleConfig::Volkare(config) => {
                let (_, pts) = volkare_module_points(state, config, objective_completed);
                objective_points += pts;
            }
            ScoringModuleConfig::VictoryPoints(config) => {
                let (keeps, towers) = count_player_owned_keeps_and_towers(state, &player.id);
                objective_points +=
                    keeps as i32 * config.keep_points + towers as i32 * config.mage_tower_points;
            }
            ScoringModuleConfig::CityConquest(config) => {
                let mut led = 0u32;
                let mut participated = 0u32;
                for hex in state.map.hexes.values() {
                    if hex.shield_tokens.is_empty() {
                        continue;
                    }
                    let is_conquered_city = hex
                        .site
                        .as_ref()
                        .is_some_and(|s| is_conquered_city_or_camp(state, s));
                    if !is_conquered_city || !is_city_anchor(state, hex.coord) {
                        continue;
                    }
                    let leader = crate::end_turn::resolve_city_leader(&hex.shield_tokens);
                    if leader == Some(&player.id) {
                        led += 1;
                    } else if hex.shield_tokens.contains(&player.id) {
                        participated += 1;
                    }
                }
                let base =
                    led as i32 * config.leader_points + participated as i32 * config.participant_points;
                let title = if base > 0 { config.title_bonus } else { 0 };
                objective_points += base + title;
            }
            ScoringModuleConfig::Mine(config) => {
                let mut countryside = 0u32;
                let mut core = 0u32;
                for hex in state.map.hexes.values() {
                    let Some(site) = hex.site.as_ref() else {
                        continue;
                    };
                    if site.site_type != SiteType::Mine
                        || !site.is_conquered
                        || site.owner.as_ref() != Some(&player.id)
                    {
                        continue;
                    }
                    if mk_data::tiles::is_core_tile(hex.tile_id) {
                        core += 1;
                    } else {
                        countryside += 1;
                    }
                }
                let base = countryside as i32 * config.countryside_points
                    + core as i32 * config.core_points;
                let title = if base > 0 { config.title_bonus } else { 0 };
                objective_points += base + title;
            }
            ScoringModuleConfig::Faction(config) => {
                use mk_types::enums::Faction;
                let faction = match config.faction_name.as_str() {
                    FACTION_ELEMENTALIST_SCORING_ID => Some(Faction::Elementalist),
                    FACTION_DARK_CRUSADERS_SCORING_ID => Some(Faction::DarkCrusaders),
                    _ => None,
                };
                if let Some(faction) = faction {
                    let (site_shields, leader_shields, _) =
                        player_faction_token_counts(state, &player.id, faction);
                    if site_shields + leader_shields > 0 {
                        objective_points += config.title_bonus;
                    }
                }
            }
        }
    }

    SoloLiveScore {
        base_score,
        achievement_points,
        achievement_points_no_wounds,
        objective_points,
        time_efficiency_points: time_efficiency,
        total_score: base_score + achievement_points + objective_points + time_efficiency,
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

    let objective_completed = scenario_objective_completed(state);
    let has_vp_module = scoring_config
        .modules
        .iter()
        .any(|m| matches!(m, ScoringModuleConfig::VictoryPoints(_)));

    if state.scenario_config.teams_enabled {
        return calculate_team_final_scores(
            state,
            scoring_config,
            objective_completed,
            has_vp_module,
        );
    }

    let players = &state.players;
    let singleton_groups: Vec<Vec<usize>> = (0..players.len()).map(|i| vec![i]).collect();

    // Step 1: Base scores
    let base_scores = calculate_base_scores_for_groups(
        state,
        &singleton_groups,
        scoring_config.base_score_mode,
        has_vp_module,
    );

    // Step 2: Achievement scores
    let achievement_results = if scoring_config.achievements.enabled {
        Some(calculate_achievements_for_groups(
            state,
            &singleton_groups,
            &scoring_config.achievements,
        ))
    } else {
        None
    };

    // Step 3: Calculate module scores across all players
    let per_player_modules = calculate_module_results_for_groups(
        state,
        &singleton_groups,
        &scoring_config.modules,
        objective_completed,
    );

    // Step 4: Build player results
    let mut player_results: Vec<PlayerScoreResult> = Vec::with_capacity(players.len());
    for ((i, player), module_results) in players.iter().enumerate().zip(per_player_modules) {
        let base_score = base_scores[i];
        let achievements = achievement_results.as_ref().map(|r| r[i].clone());
        let achievement_points = achievements
            .as_ref()
            .map(|a| a.total_achievement_points)
            .unwrap_or(0);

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

    // Step 5: Check for tie (never a tie in cooperative team scoring)
    let is_cooperative = scoring_config.achievements.mode.is_coop()
        || mk_data::scenarios::is_cooperative_scenario(&state.scenario_config);
    let is_tied = !is_cooperative
        && player_results.len() > 1
        && player_results
            .iter()
            .filter(|r| {
                r.total_score == player_results.iter().map(|r| r.total_score).max().unwrap_or(0)
            })
            .count()
            > 1;

    FinalScoreResult {
        config: scoring_config,
        player_results,
        rankings,
        is_tied,
        objective_completed,
        conceded_by_player_id: None,
        team_results: None,
        winning_team: None,
    }
}

fn count_city_conquest_per_player(state: &GameState) -> (Vec<u32>, Vec<u32>) {
    let player_count = state.players.len();
    let mut cities_led = vec![0u32; player_count];
    let mut cities_participated = vec![0u32; player_count];
    for hex in state.map.hexes.values() {
        if crate::movement::city_anchor_coord(state, hex.coord) != hex.coord {
            continue;
        }
        let is_conquered_city = hex
            .site
            .as_ref()
            .is_some_and(|s| is_conquered_city_or_camp(state, s));
        if !is_conquered_city || hex.shield_tokens.is_empty() {
            continue;
        }
        let leader = crate::end_turn::resolve_city_leader(&hex.shield_tokens);
        for (i, player) in state.players.iter().enumerate() {
            if leader == Some(&player.id) {
                cities_led[i] += 1;
            } else if hex.shield_tokens.contains(&player.id) {
                cities_participated[i] += 1;
            }
        }
    }
    (cities_led, cities_participated)
}

fn count_mines_per_player(state: &GameState) -> (Vec<u32>, Vec<u32>) {
    let player_count = state.players.len();
    let mut countryside_mines = vec![0u32; player_count];
    let mut core_mines = vec![0u32; player_count];
    for hex in state.map.hexes.values() {
        let Some(site) = hex.site.as_ref() else {
            continue;
        };
        if site.site_type != SiteType::Mine || !site.is_conquered {
            continue;
        }
        let Some(owner) = site.owner.as_ref() else {
            continue;
        };
        if let Some(player_idx) = state.players.iter().position(|p| &p.id == owner) {
            if mk_data::tiles::is_core_tile(hex.tile_id) {
                core_mines[player_idx] += 1;
            } else {
                countryside_mines[player_idx] += 1;
            }
        }
    }
    (countryside_mines, core_mines)
}

fn build_victory_points_module_result(
    keeps: u32,
    towers: u32,
    config: &VictoryPointsModuleConfig,
) -> ModuleScoreResult {
    let keep_total = keeps as i32 * config.keep_points;
    let tower_total = towers as i32 * config.mage_tower_points;
    let mut breakdown = Vec::new();
    if keeps > 0 {
        breakdown.push(ModuleScoreBreakdown {
            description: "Controlled Keeps".to_string(),
            points: keep_total,
            quantity: Some(keeps),
        });
    }
    if towers > 0 {
        breakdown.push(ModuleScoreBreakdown {
            description: "Controlled Mage Towers".to_string(),
            points: tower_total,
            quantity: Some(towers),
        });
    }
    if breakdown.is_empty() {
        breakdown.push(ModuleScoreBreakdown {
            description: "No controlled Keeps or Mage Towers".to_string(),
            points: 0,
            quantity: None,
        });
    }
    ModuleScoreResult {
        module_type: ScoringModuleType::VictoryPoints,
        points: keep_total + tower_total,
        breakdown,
        title: None,
    }
}

fn pick_best_team_pair(
    members: &[usize],
    primary: &[u32],
    secondary: &[u32],
    primary_pts: i32,
    secondary_pts: i32,
) -> (u32, u32) {
    members
        .iter()
        .copied()
        .max_by_key(|&idx| {
            let total = primary[idx] as i32 * primary_pts + secondary[idx] as i32 * secondary_pts;
            (total, primary[idx], std::cmp::Reverse(idx))
        })
        .map_or((0, 0), |idx| (primary[idx], secondary[idx]))
}

fn calculate_team_final_scores(
    state: &GameState,
    scoring_config: ScenarioScoringConfig,
    objective_completed: Option<bool>,
    has_vp_module: bool,
) -> FinalScoreResult {
    let teams = [Team::TeamA, Team::TeamB];
    let mut team_indices: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
    for (idx, player) in state.players.iter().enumerate() {
        team_indices[crate::teams::team_slot(player, idx)].push(idx);
    }

    // Step 1: Team base scores
    let team_base_scores = calculate_base_scores_for_groups(
        state,
        &team_indices,
        scoring_config.base_score_mode,
        has_vp_module,
    );

    // Step 2: Team achievements (best teammate per category; most negative for Greatest Beating)
    let team_achievements = if scoring_config.achievements.enabled {
        Some(calculate_achievements_for_groups(
            state,
            &team_indices,
            &scoring_config.achievements,
        ))
    } else {
        None
    };

    // Step 3: Team modules
    let team_modules = calculate_module_results_for_groups(
        state,
        &team_indices,
        &scoring_config.modules,
        objective_completed,
    );

    // Step 4: Assemble TeamScoreResult + mirrored PlayerScoreResult entries
    let team_results_vec: Vec<TeamScoreResult> = (0..2)
        .map(|t| {
            let achievements = team_achievements.as_ref().map(|a| a[t].clone());
            let achievement_pts = achievements
                .as_ref()
                .map_or(0, |a| a.total_achievement_points);
            let module_pts: i32 = team_modules[t].iter().map(|m| m.points).sum();
            let base_score = team_base_scores[t];
            TeamScoreResult {
                team: teams[t],
                player_ids: team_indices[t]
                    .iter()
                    .map(|&i| state.players[i].id.as_str().to_string())
                    .collect(),
                base_score,
                achievements,
                module_results: team_modules[t].clone(),
                total_score: base_score + achievement_pts + module_pts,
            }
        })
        .collect();

    let mut player_results = Vec::with_capacity(state.players.len());
    for (idx, player) in state.players.iter().enumerate() {
        let tr = &team_results_vec[crate::teams::team_slot(player, idx)];
        player_results.push(PlayerScoreResult {
            player_id: player.id.as_str().to_string(),
            base_score: tr.base_score,
            achievements: tr.achievements.clone(),
            module_results: tr.module_results.clone(),
            total_score: tr.total_score,
        });
    }

    let team_order = if team_results_vec[1].total_score > team_results_vec[0].total_score {
        [1, 0]
    } else {
        [0, 1]
    };
    let rankings: Vec<String> = team_order
        .into_iter()
        .flat_map(|t| {
            team_indices[t]
                .iter()
                .map(|&i| state.players[i].id.as_str().to_string())
        })
        .collect();

    let is_tied = team_results_vec[0].total_score == team_results_vec[1].total_score;
    let winning_team = if is_tied {
        None
    } else if team_results_vec[0].total_score > team_results_vec[1].total_score {
        Some(Team::TeamA)
    } else {
        Some(Team::TeamB)
    };

    FinalScoreResult {
        config: scoring_config,
        player_results,
        rankings,
        is_tied,
        objective_completed,
        conceded_by_player_id: None,
        team_results: Some(team_results_vec),
        winning_team,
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
        let scores = calculate_base_scores(&state, BaseScoreMode::IndividualFame, false);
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
        for &category in &ALL_ACHIEVEMENT_CATEGORIES {
            let bonuses = determine_title_bonuses(category, &base_points, &config);
            assert_eq!(
                bonuses,
                vec![(0, false, false), (0, false, false)],
                "expected no tied title bonus on 0-0 tie for {category:?}"
            );
        }
    }

    #[test]
    fn full_conquest_zero_tie_awards_no_title_bonus_and_nonzero_tie_awards_one() {
        use mk_data::cards::{CARD_FIREBALL, CARD_HORN_OF_WRATH};
        use mk_data::units::UNIT_GUARDIAN_GOLEMS;

        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.scenario_config = mk_data::scenarios::full_conquest_2p();
        state.map.hexes.clear();
        for p in &mut state.players {
            p.hand.clear();
            p.deck.clear();
            p.discard.clear();
            p.play_area.clear();
            p.units.clear();
            p.attached_banners.clear();
            p.crystals = mk_types::state::Crystals::default();
        }

        // 0-0 tie across all 6 categories: no title bonuses or ties awarded.
        let zero_res = calculate_final_scores(&state);
        for (idx, pr) in zero_res.player_results.iter().enumerate() {
            let ach = pr.achievements.as_ref().unwrap();
            assert_eq!(ach.total_achievement_points, 0, "player {idx} total");
            for cat in &ach.category_scores {
                assert_eq!(cat.base_points, 0, "p{idx} {:?}", cat.category);
                assert_eq!(cat.title_bonus, 0, "p{idx} {:?}", cat.category);
                assert_eq!(cat.total_points, 0, "p{idx} {:?}", cat.category);
                assert!(!cat.has_title, "p{idx} {:?}", cat.category);
                assert!(!cat.is_tied, "p{idx} {:?}", cat.category);
            }
        }

        // Non-zero ties: 2 vs 2 on positive categories -> +1 each; -2 vs -2 on Beating -> -1 each.
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        for (idx, p) in state.players.iter_mut().enumerate() {
            p.deck = vec![
                mk_types::ids::CardId::from(CARD_FIREBALL),
                mk_types::ids::CardId::from(CARD_HORN_OF_WRATH),
                mk_types::ids::CardId::from(CARD_WOUND),
            ];
            p.units.push(mk_types::state::PlayerUnit {
                instance_id: mk_types::ids::UnitInstanceId::from(format!("u{idx}")),
                unit_id: mk_types::ids::UnitId::from(UNIT_GUARDIAN_GOLEMS),
                level: 2,
                state: mk_types::enums::UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
        }
        for (q, site_type) in [(10, SiteType::Keep), (11, SiteType::AncientRuins)] {
            let coord = HexCoord::new(q, 0);
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::Countryside1,
                    site: Some(Site {
                        site_type,
                        owner: Some(p0.clone()),
                        is_conquered: true,
                        is_burned: false,
                        is_secret: false,
                        city_color: None,
                        mine_color: None,
                        deep_mine_colors: None,
                    }),
                    rampaging_enemies: ArrayVec::new(),
                    enemies: ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: vec![p0.clone(), p1.clone()],
                },
            );
        }

        let tied_res = calculate_final_scores(&state);
        for (idx, pr) in tied_res.player_results.iter().enumerate() {
            let ach = pr.achievements.as_ref().unwrap();
            assert_eq!(ach.total_achievement_points, 12, "player {idx} total");
            for cat in &ach.category_scores {
                let (exp_base, exp_bonus) = if cat.category == AchievementCategory::GreatestBeating
                {
                    (-2, TITLE_PENALTY_MOST_WOUNDS_TIED)
                } else {
                    (2, TITLE_BONUS_TIED)
                };
                assert_eq!(cat.base_points, exp_base, "p{idx} {:?}", cat.category);
                assert_eq!(cat.title_bonus, exp_bonus, "p{idx} {:?}", cat.category);
                assert_eq!(
                    cat.total_points,
                    exp_base + exp_bonus,
                    "p{idx} {:?}",
                    cat.category
                );
                assert!(cat.has_title, "p{idx} {:?}", cat.category);
                assert!(cat.is_tied, "p{idx} {:?}", cat.category);
            }
        }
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
                    is_secret: false,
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
    fn volkare_module_contributes_zero_when_not_defeated() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let mut cfg = mk_data::scenarios::full_conquest_2p();
        if let Some(ref mut scoring) = cfg.scoring_config {
            scoring.modules = vec![ScoringModuleConfig::Volkare(VolkareModuleConfig {
                base_bonus: 10,
                points_per_card: 2,
                race_multiplier: 1.0,
            })];
        }
        state.scenario_config = cfg;
        let result = calculate_final_scores(&state);
        assert!(result.player_results.iter().all(|r| {
            r.module_results.len() == 1
                && r.module_results[0].module_type == ScoringModuleType::Volkare
                && r.module_results[0].points == 0
        }));
        assert_eq!(result.objective_completed, Some(false));
    }

    fn add_city_with_shields(
        state: &mut GameState,
        q: i32,
        conquered: bool,
        shields: Vec<PlayerId>,
    ) {
        let coord = HexCoord::new(q, 50);
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core5GreenCity,
                site: Some(Site {
                    site_type: SiteType::City,
                    owner: conquered
                        .then(|| shields.first().cloned())
                        .flatten(),
                    is_conquered: conquered,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::Green),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: shields,
            },
        );
    }

    #[test]
    fn city_conquest_scores_leader_participant_tiebreak_and_title() {
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.scenario_config = mk_data::scenarios::full_conquest_2p();
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();

        // City 1: P0 and P1 tied at 2 shields, P0 placed first => P0 leader (+7), P1 participant (+4)
        add_city_with_shields(
            &mut state,
            50,
            true,
            vec![p0.clone(), p1.clone(), p1.clone(), p0.clone()],
        );
        // City 2: P1 sole leader (+7)
        add_city_with_shields(&mut state, 60, true, vec![p1.clone()]);
        // Unconquered city with partial assault shields must be ignored
        add_city_with_shields(&mut state, 70, false, vec![p0.clone(), p0.clone()]);

        let result = calculate_final_scores(&state);
        assert_eq!(result.objective_completed, Some(true));

        let p0_mod = result.player_results[0]
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::CityConquest)
            .expect("P0 should have CityConquest module result");
        let p1_mod = result.player_results[1]
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::CityConquest)
            .expect("P1 should have CityConquest module result");

        // P0: 1 led (7) + 0 participated = 7, no title
        assert_eq!(p0_mod.points, 7);
        assert!(p0_mod.title.is_none());

        // P1: 1 led (7) + 1 participated (4) = 11 base + 5 sole title = 16
        assert_eq!(p1_mod.points, 16);
        let title = p1_mod.title.as_ref().expect("P1 should hold Greatest City Conqueror");
        assert_eq!(title.name, "Greatest City Conqueror");
        assert_eq!(title.bonus, 5);
        assert!(!title.is_tied);
    }

    #[test]
    fn owned_player_cards_includes_sparing_power_and_time_bending_zones() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let p = &mut state.players[0];
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area.clear();
        // Spell (+2) and Artifact (+2) stored in Sparing Power
        p.tactic_state.sparing_power_stored = vec![
            mk_types::ids::CardId::from(mk_data::cards::CARD_FIREBALL),
            mk_types::ids::CardId::from(mk_data::cards::CARD_RUBY_RING),
        ];
        // Advanced Action (+1) and Wound (-2) set aside by Time Bending
        p.time_bending_set_aside_cards = vec![
            mk_types::ids::CardId::from(mk_data::cards::CARD_BLOOD_RAGE),
            mk_types::ids::CardId::from(CARD_WOUND),
        ];

        assert_eq!(calculate_greatest_knowledge(&state.players[0]), 3);
        assert_eq!(calculate_greatest_loot(&state.players[0]), 2);
        assert_eq!(calculate_greatest_beating(&state.players[0]), -2);
    }

    fn add_mine(
        state: &mut GameState,
        q: i32,
        tile_id: TileId,
        is_conquered: bool,
        owner: Option<PlayerId>,
    ) {
        let coord = HexCoord::new(q, 0);
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain: Terrain::Hills,
                tile_id,
                site: Some(Site {
                    site_type: SiteType::Mine,
                    owner,
                    is_conquered,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: Some(BasicManaColor::Red),
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
    }

    #[test]
    fn mine_scoring_clear_winner_tie_zero_and_incomplete_objective() {
        // 1. Clear winner: P0 has 1 Core (7), P1 has 1 Countryside (4) + 1 Core (7) = 11 -> +5 bonus = 16
        let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        state.scenario_config = mk_data::scenarios::mine_liberation_2p();
        state.map.tile_deck.countryside.clear();
        state.map.tile_deck.core.clear();
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        add_mine(&mut state, 50, TileId::Core2, true, Some(p0.clone()));
        add_mine(&mut state, 51, TileId::Countryside2, true, Some(p1.clone()));
        add_mine(&mut state, 52, TileId::Core8RedCity, true, Some(p1.clone()));

        let res = calculate_final_scores(&state);
        assert_eq!(res.objective_completed, Some(true));
        let p0_mod = res.player_results[0]
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::Mine)
            .unwrap();
        let p1_mod = res.player_results[1]
            .module_results
            .iter()
            .find(|m| m.module_type == ScoringModuleType::Mine)
            .unwrap();
        assert_eq!(p0_mod.points, 7);
        assert!(p0_mod.title.is_none());
        assert_eq!(p1_mod.points, 16);
        let title = p1_mod.title.as_ref().unwrap();
        assert_eq!(title.name, "Greatest Liberator");
        assert_eq!(title.bonus, 5);
        assert!(!title.is_tied);

        // 2. Non-zero tie: P0 has 1 Core (7), P1 has 1 Core (7) -> each gets +2 tied bonus = 9
        let mut tied = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        tied.scenario_config = mk_data::scenarios::mine_liberation_2p();
        tied.map.tile_deck.countryside.clear();
        tied.map.tile_deck.core.clear();
        add_mine(&mut tied, 50, TileId::Core2, true, Some(p0.clone()));
        add_mine(&mut tied, 51, TileId::Core3, true, Some(p1.clone()));
        let tied_res = calculate_final_scores(&tied);
        for pr in &tied_res.player_results {
            let m = pr
                .module_results
                .iter()
                .find(|m| m.module_type == ScoringModuleType::Mine)
                .unwrap();
            assert_eq!(m.points, 9);
            let t = m.title.as_ref().unwrap();
            assert_eq!(t.bonus, 2);
            assert!(t.is_tied);
        }

        // 3. Zero mines liberated + incomplete objective -> 0 bonus, highest total fame still wins.
        let mut zero = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        zero.scenario_config = mk_data::scenarios::mine_liberation_2p();
        zero.players[0].fame = 25;
        zero.players[1].fame = 10;
        add_mine(&mut zero, 50, TileId::Countryside2, false, None);
        let zero_res = calculate_final_scores(&zero);
        assert_eq!(zero_res.objective_completed, Some(false));
        for pr in &zero_res.player_results {
            let m = pr
                .module_results
                .iter()
                .find(|m| m.module_type == ScoringModuleType::Mine)
                .unwrap();
            assert_eq!(m.points, 0);
            assert!(m.title.is_none());
        }
        assert_eq!(zero_res.rankings[0], p0.as_str());
    }

    #[test]
    fn city_conquest_tied_title_and_zero_conquered_guard() {
        // Case 1: Zero cities conquered -> no title awarded, "No cities conquered" entry present
        let mut zero_state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        zero_state.scenario_config = mk_data::scenarios::full_conquest_2p();
        let zero_result = calculate_final_scores(&zero_state);
        assert_eq!(zero_result.objective_completed, Some(false));
        for pr in &zero_result.player_results {
            let m = pr
                .module_results
                .iter()
                .find(|m| m.module_type == ScoringModuleType::CityConquest)
                .expect("CityConquest module result should be present");
            assert_eq!(m.points, 0);
            assert!(m.title.is_none());
            assert_eq!(m.breakdown.len(), 1);
            assert_eq!(m.breakdown[0].description, "No cities conquered");
        }

        // Case 2: Two players tied on CityConquest base points -> each gets +2 tied title
        let mut tied_state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        tied_state.scenario_config = mk_data::scenarios::full_conquest_2p();
        let p0 = tied_state.players[0].id.clone();
        let p1 = tied_state.players[1].id.clone();
        add_city_with_shields(&mut tied_state, 50, true, vec![p0.clone()]);
        add_city_with_shields(&mut tied_state, 60, true, vec![p1.clone()]);
        // Conquered city with 0 shields must be skipped without panicking
        add_city_with_shields(&mut tied_state, 70, true, vec![]);

        let tied_result = calculate_final_scores(&tied_state);
        for pr in &tied_result.player_results {
            let m = pr
                .module_results
                .iter()
                .find(|m| m.module_type == ScoringModuleType::CityConquest)
                .unwrap();
            assert_eq!(m.points, 9);
            let title = m.title.as_ref().expect("tied leader should receive title");
            assert_eq!(title.name, "Greatest City Conqueror");
            assert_eq!(title.bonus, 2);
            assert!(title.is_tied);
        }
    }

    #[test]
    fn city_conquest_two_participations_outscore_one_leadership_and_blitz_uses_module() {
        let mut state = crate::setup::create_multiplayer_game(
            42,
            &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            mk_data::scenarios::blitz_conquest_3p(),
            mk_data::scenarios::SCENARIO_BLITZ_CONQUEST_3P,
        );
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        let p2 = state.players[2].id.clone();

        // City 1: P0 leads (2 shields), P1 participates (1 shield)
        add_city_with_shields(&mut state, 50, true, vec![p0.clone(), p0.clone(), p1.clone()]);
        // City 2: P2 leads (2 shields), P1 participates (1 shield)
        add_city_with_shields(&mut state, 60, true, vec![p2.clone(), p2.clone(), p1.clone()]);

        let result = calculate_final_scores(&state);
        let p0_mod = &result.player_results[0].module_results[0];
        let p1_mod = &result.player_results[1].module_results[0];
        let p2_mod = &result.player_results[2].module_results[0];

        // P0: 7, P2: 7, P1: 2 * 4 = 8 -> P1 wins Greatest City Conqueror (+5) => 13
        assert_eq!(p0_mod.points, 7);
        assert!(p0_mod.title.is_none());
        assert_eq!(p1_mod.points, 13);
        assert_eq!(p1_mod.title.as_ref().map(|t| (t.bonus, t.is_tied)), Some((5, false)));
        assert_eq!(p2_mod.points, 7);
        assert!(p2_mod.title.is_none());
    }

    #[test]
    fn attached_artifact_banner_counts_for_greatest_loot_and_mysterious_box_not_double_counted() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let p = &mut state.players[0];
        p.hand.clear();
        p.deck.clear();
        p.discard.clear();
        p.play_area = vec![mk_types::ids::CardId::from(CARD_MYSTERIOUS_BOX)];
        p.crystals = mk_types::state::Crystals::default();
        p.attached_banners.push(mk_types::state::BannerAttachment {
            banner_id: mk_types::ids::CardId::from(mk_data::cards::CARD_BANNER_OF_GLORY),
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_0"),
            is_used_this_round: false,
        });
        p.attached_banners.push(mk_types::state::BannerAttachment {
            banner_id: mk_types::ids::CardId::from(CARD_MYSTERIOUS_BOX),
            unit_instance_id: mk_types::ids::UnitInstanceId::from("unit_1"),
            is_used_this_round: false,
        });

        // 2 artifacts total: Banner of Glory (+2) + Mysterious Box in play_area (+2) = 4
        assert_eq!(calculate_greatest_loot(&state.players[0]), 4);
    }

    #[test]
    fn first_reconnaissance_objective_tracks_city_reveal() {
        let mut state = create_solo_game(42, Hero::Arythea);
        assert_eq!(calculate_final_scores(&state).objective_completed, Some(false));
        state.scenario_end_triggered = true;
        assert_eq!(calculate_final_scores(&state).objective_completed, Some(true));
    }

    #[test]
    fn coop_lowest_only_picks_min_across_all_six_categories_with_no_titles_or_ties() {
        use mk_data::cards::{CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_SNOWSTORM, CARD_WOUND};
        use mk_data::units::UNIT_PEASANTS;

        let build_state = |mode: AchievementMode| {
            let mut state = crate::setup::create_two_player_game(42, Hero::Arythea, Hero::Tovak);
            // Deliberately use a non-coop base scenario config so calculate_final_scores
            // proves `scoring_config.achievements.mode.is_coop()` suppresses `is_tied`.
            state.scenario_config = mk_data::scenarios::full_conquest_2p();
            state.scenario_config.scoring_config = Some(ScenarioScoringConfig {
                base_score_mode: BaseScoreMode::LowestFame,
                achievements: AchievementsConfig {
                    enabled: true,
                    mode,
                    overrides: std::collections::BTreeMap::new(),
                },
                modules: Vec::new(),
            });

            // Clear player cards, crystals, units, and map hexes for exact category math.
            state.map.hexes.clear();
            for p in &mut state.players {
                p.hand.clear();
                p.deck.clear();
                p.discard.clear();
                p.play_area.clear();
                p.units.clear();
                p.attached_banners.clear();
                p.crystals = mk_types::state::Crystals::default();
            }

            let p0_id = state.players[0].id.clone();
            let p1_id = state.players[1].id.clone();

            // P0: Fame 20, Knowledge 8 (4 spells), Loot 4 (2 artifacts), Leader 2 (level-2 unit),
            // Conqueror 4 (2 keep shields), Adventurer 2 (1 ruin shield), Beating 0 (0 wounds).
            state.players[0].fame = 20;
            state.players[0].deck = vec![
                mk_types::ids::CardId::from(CARD_FIREBALL),
                mk_types::ids::CardId::from(CARD_FIREBALL),
                mk_types::ids::CardId::from(CARD_SNOWSTORM),
                mk_types::ids::CardId::from(CARD_SNOWSTORM),
                mk_types::ids::CardId::from(CARD_HORN_OF_WRATH),
                mk_types::ids::CardId::from(CARD_HORN_OF_WRATH),
            ];
            state.players[0].units.push(mk_types::state::PlayerUnit {
                instance_id: mk_types::ids::UnitInstanceId::from("u0"),
                unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_GUARDIAN_GOLEMS),
                level: 2,
                state: mk_types::enums::UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
            // P1: Fame 12, Knowledge 2 (1 spell), Loot 0, Leader 1 (1 level-1 unit),
            // Conqueror 2 (1 keep shield), Adventurer 0, Beating -6 (3 wounds).
            state.players[1].fame = 12;
            state.players[1].deck = vec![
                mk_types::ids::CardId::from(CARD_FIREBALL),
                mk_types::ids::CardId::from(CARD_WOUND),
                mk_types::ids::CardId::from(CARD_WOUND),
                mk_types::ids::CardId::from(CARD_WOUND),
            ];
            state.players[1].units.push(mk_types::state::PlayerUnit {
                instance_id: mk_types::ids::UnitInstanceId::from("u1"),
                unit_id: mk_types::ids::UnitId::from(UNIT_PEASANTS),
                level: 1,
                state: mk_types::enums::UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });

            // Keep shields: P0 = 2 (4 pts), P1 = 1 (2 pts)
            let mut add_site = |q: i32, site_type: SiteType, shields: Vec<mk_types::ids::PlayerId>| {
                let coord = HexCoord::new(q, 0);
                state.map.hexes.insert(
                    coord.key(),
                    HexState {
                        coord,
                        terrain: Terrain::Plains,
                        tile_id: TileId::Countryside1,
                        site: Some(Site {
                            site_type,
                            owner: shields.first().cloned(),
                            is_conquered: true,
                            is_burned: false,
                            is_secret: false,
                            city_color: None,
                            mine_color: None,
                            deep_mine_colors: None,
                        }),
                        rampaging_enemies: ArrayVec::new(),
                        enemies: ArrayVec::new(),
                        ruins_token: None,
                        shield_tokens: shields,
                    },
                );
            };
            add_site(10, SiteType::Keep, vec![p0_id.clone(), p0_id.clone(), p1_id]);
            add_site(11, SiteType::AncientRuins, vec![p0_id]);
            state
        };

        // Sanity-check CoopBestOnly: max for positive categories, min (-6) for Greatest Beating.
        let best_res = calculate_final_scores(&build_state(AchievementMode::CoopBestOnly));
        assert_eq!(best_res.config.achievements.mode, AchievementMode::CoopBestOnly);
        assert!(!best_res.is_tied);
        let best_cats: Vec<(AchievementCategory, i32)> = best_res.player_results[0]
            .achievements
            .as_ref()
            .unwrap()
            .category_scores
            .iter()
            .map(|c| (c.category, c.total_points))
            .collect();
        assert_eq!(
            best_cats,
            vec![
                (AchievementCategory::GreatestKnowledge, 8),
                (AchievementCategory::GreatestLoot, 4),
                (AchievementCategory::GreatestLeader, 2),
                (AchievementCategory::GreatestConqueror, 4),
                (AchievementCategory::GreatestAdventurer, 2),
                (AchievementCategory::GreatestBeating, -6),
            ]
        );

        // CoopLowestOnly: min for ALL 6 categories (including GreatestBeating = -6, NOT 0).
        let lowest_res = calculate_final_scores(&build_state(AchievementMode::CoopLowestOnly));
        assert_eq!(lowest_res.config.achievements.mode, AchievementMode::CoopLowestOnly);
        assert!(!lowest_res.is_tied);

        let expected_cats = vec![
            (AchievementCategory::GreatestKnowledge, 2),
            (AchievementCategory::GreatestLoot, 0),
            (AchievementCategory::GreatestLeader, 1),
            (AchievementCategory::GreatestConqueror, 2),
            (AchievementCategory::GreatestAdventurer, 0),
            (AchievementCategory::GreatestBeating, -6),
        ];
        // Lowest fame (12) + sum(2, 0, 1, 2, 0, -6) = 12 + (-1) = 11 for both humans.
        for player_res in &lowest_res.player_results {
            assert_eq!(player_res.base_score, 12);
            let ach = player_res.achievements.as_ref().unwrap();
            assert_eq!(ach.total_achievement_points, -1);
            assert_eq!(player_res.total_score, 11);
            let actual: Vec<(AchievementCategory, i32)> = ach
                .category_scores
                .iter()
                .map(|c| {
                    assert_eq!(c.title_bonus, 0);
                    assert!(!c.has_title);
                    assert!(!c.is_tied);
                    assert_eq!(c.base_points, c.total_points);
                    (c.category, c.total_points)
                })
                .collect();
            assert_eq!(actual, expected_cats);
        }
    }

    // =========================================================================
    // SoloLiveScore parity with calculate_final_scores
    // =========================================================================

    fn assert_solo_live_score_matches_final(state: &GameState, label: &str) {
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
        assert_eq!(
            live.achievement_points, expected_ach,
            "{label}: achievement_points"
        );
        let expected_no_wounds: i32 = [
            AchievementCategory::GreatestKnowledge,
            AchievementCategory::GreatestLoot,
            AchievementCategory::GreatestLeader,
            AchievementCategory::GreatestConqueror,
            AchievementCategory::GreatestAdventurer,
        ]
        .into_iter()
        .map(|cat| calculate_category_base_points(cat, &state.players[0], state))
        .sum();
        assert_eq!(
            live.achievement_points_no_wounds, expected_no_wounds,
            "{label}: achievement_points_no_wounds"
        );
        assert_eq!(
            live.objective_points, expected_obj,
            "{label}: objective_points"
        );
        assert_eq!(
            live.time_efficiency_points, expected_time,
            "{label}: time_efficiency_points"
        );
        assert_eq!(live.total_score, pr.total_score, "{label}: total_score");
    }

    #[test]
    fn solo_live_score_parity_solo_conquest_progression() {
        let mut state = solo_conquest_state();
        state.players[0].fame = 18;
        state.players[0].deck.push(mk_types::ids::CardId::from(mk_data::cards::CARD_FIREBALL));
        state.players[0].deck.push(mk_types::ids::CardId::from(CARD_WOUND));
        state.players[0].crystals.red = 2;
        state.round = 4;

        // 0 cities conquered
        assert_eq!(conquered_city_count(&state), 0);
        let s0 = calculate_solo_live_score(&state);
        assert_eq!(s0.objective_points, 0);
        assert_eq!(s0.time_efficiency_points, 0);
        assert_solo_live_score_matches_final(&state, "solo_conquest_0_cities");

        // 1st city conquered (+10 objective delta)
        add_city(&mut state, 50, true);
        assert_eq!(conquered_city_count(&state), 1);
        let s1 = calculate_solo_live_score(&state);
        assert_eq!(s1.objective_points - s0.objective_points, 10);
        assert_eq!(s1.time_efficiency_points, 0);
        assert_solo_live_score_matches_final(&state, "solo_conquest_1_city");

        // 2nd city conquered (+25 objective delta: +10 city + 15 all-completed bonus + TimeEfficiency)
        add_city(&mut state, 60, true);
        assert_eq!(conquered_city_count(&state), 2);
        let s2 = calculate_solo_live_score(&state);
        assert_eq!(s2.objective_points - s1.objective_points, 25);
        assert_eq!(s2.objective_points, 35);
        assert!(s2.time_efficiency_points > 0);
        assert_solo_live_score_matches_final(&state, "solo_conquest_2_cities_early");

        // Last round, EOR announced, empty dummy deck -> TimeEfficiency drops to 0
        state.round = 6;
        state.end_of_round_announced_by =
            Some(PlayerId::from(crate::dummy_player::DUMMY_PLAYER_ID));
        state.dummy_player.as_mut().unwrap().deck.clear();
        let s3 = calculate_solo_live_score(&state);
        assert_eq!(s3.objective_points, 35);
        assert_eq!(s3.time_efficiency_points, 0);
        assert_solo_live_score_matches_final(&state, "solo_conquest_2_cities_final_round");
    }

    #[test]
    fn solo_live_score_parity_across_all_solo_scenarios() {
        for &scenario_id in mk_data::scenarios::ALL_SCENARIO_IDS {
            let cfg = mk_data::scenarios::get_scenario(scenario_id).unwrap();
            if cfg.min_players > 1 {
                continue;
            }
            let mut state = crate::setup::create_solo_game_with_scenario(
                42,
                Hero::Arythea,
                cfg,
                scenario_id,
            );
            state.players[0].fame = 15;
            state.players[0].deck.push(mk_types::ids::CardId::from(mk_data::cards::CARD_FIREBALL));
            state.players[0].deck.push(mk_types::ids::CardId::from(CARD_WOUND));
            assert_solo_live_score_matches_final(&state, scenario_id);
        }
    }

    #[test]
    fn solo_live_score_parity_relic_volkare_faction_and_no_scoring_config() {
        // Lost Relic solo: 0 -> 1 -> 2 relic pieces
        let mut relic_state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::lost_relic_solo(),
            mk_data::scenarios::SCENARIO_LOST_RELIC_SOLO,
        );
        assert_solo_live_score_matches_final(&relic_state, "lost_relic_0");
        relic_state.players[0].relic_pieces = 1;
        assert_eq!(calculate_solo_live_score(&relic_state).objective_points, 5);
        assert_solo_live_score_matches_final(&relic_state, "lost_relic_1");
        relic_state.players[0].relic_pieces = 2;
        assert_eq!(calculate_solo_live_score(&relic_state).objective_points, 20);
        assert_solo_live_score_matches_final(&relic_state, "lost_relic_2");

        // Volkare's Return 1p: undefeated vs defeated with city conquered
        let mut volkare_state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::volkares_return_1p(),
            mk_data::scenarios::SCENARIO_VOLKARES_RETURN_1P,
        );
        add_city(&mut volkare_state, 50, true);
        assert_solo_live_score_matches_final(&volkare_state, "volkare_undefeated");
        volkare_state.volkare.as_mut().unwrap().is_defeated = true;
        assert!(calculate_solo_live_score(&volkare_state).objective_points > 20);
        assert_solo_live_score_matches_final(&volkare_state, "volkare_defeated");

        // Life and Death solo: 1 leader defeated -> both leaders defeated
        let mut lad_state = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::life_and_death_solo(),
            mk_data::scenarios::SCENARIO_LIFE_AND_DEATH_SOLO,
        );
        assert_solo_live_score_matches_final(&lad_state, "life_and_death_0");
        lad_state
            .faction_leaders
            .get_mut(&mk_types::enums::Faction::Elementalist)
            .unwrap()
            .defeated = true;
        assert_eq!(calculate_solo_live_score(&lad_state).objective_points, 10);
        assert_solo_live_score_matches_final(&lad_state, "life_and_death_1");
        lad_state
            .faction_leaders
            .get_mut(&mk_types::enums::Faction::DarkCrusaders)
            .unwrap()
            .defeated = true;
        assert_eq!(calculate_solo_live_score(&lad_state).objective_points, 35);
        assert_solo_live_score_matches_final(&lad_state, "life_and_death_2");

        // Default scoring config fallback (scoring_config: None)
        let mut bare_state = create_solo_game(42, Hero::Arythea);
        bare_state.players[0].fame = 7;
        bare_state.scenario_config.scoring_config = None;
        let bare_live = calculate_solo_live_score(&bare_state);
        assert_eq!(bare_live.base_score, 7);
        assert_eq!(bare_live.total_score, 7);
        assert_solo_live_score_matches_final(&bare_state, "no_scoring_config");
    }

    #[test]
    fn solo_live_score_parity_synthetic_modules_and_modes() {
        // Cover VictoryPoints (base mode & module), CityConquest, Mine, Faction,
        // competitive Relic, Competitive achievements, and empty-players guard.
        let mut state = create_solo_game(42, Hero::Arythea);
        let p0 = state.players[0].id.clone();

        // Add conquered Keep, MageTower, countryside & core mines, conquered city, and glade shield.
        let mut insert_site = |q: i32, tile_id: TileId, site_type: SiteType, shields: Vec<PlayerId>| {
            let coord = HexCoord::new(q, 40);
            state.map.hexes.insert(
                coord.key(),
                HexState {
                    coord,
                    terrain: Terrain::Plains,
                    tile_id,
                    site: Some(Site {
                        site_type,
                        owner: Some(p0.clone()),
                        is_conquered: true,
                        is_burned: false,
                        is_secret: false,
                        city_color: (site_type == SiteType::City).then_some(BasicManaColor::Green),
                        mine_color: (site_type == SiteType::Mine).then_some(BasicManaColor::Red),
                        deep_mine_colors: None,
                    }),
                    rampaging_enemies: ArrayVec::new(),
                    enemies: ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: shields,
                },
            );
        };
        insert_site(10, TileId::Countryside1, SiteType::Keep, vec![p0.clone()]);
        insert_site(11, TileId::Countryside2, SiteType::MageTower, vec![p0.clone()]);
        insert_site(12, TileId::Countryside3, SiteType::MagicalGlade, vec![p0.clone()]);
        add_city(&mut state, 50, true);
        add_mine(&mut state, 60, TileId::Countryside2, true, Some(p0.clone()));
        add_mine(&mut state, 61, TileId::Core2, true, Some(p0.clone()));
        state.players[0].relic_pieces = 2;

        // 1. BaseScoreMode::VictoryPoints without VictoryPoints module
        state.scenario_config.scoring_config = Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::VictoryPoints,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::Competitive,
                overrides: std::collections::BTreeMap::new(),
            },
            modules: vec![
                ScoringModuleConfig::CityConquest(CityConquestModuleConfig {
                    leader_points: 7,
                    participant_points: 4,
                    title_name: "Greatest City Conqueror".to_string(),
                    title_bonus: 5,
                    title_tied_bonus: 2,
                }),
                ScoringModuleConfig::Mine(MineModuleConfig {
                    countryside_points: 4,
                    core_points: 7,
                    title_name: "Greatest Liberator".to_string(),
                    title_bonus: 5,
                    title_tied_bonus: 2,
                }),
                ScoringModuleConfig::Relic(RelicModuleConfig {
                    points_per_piece: 4,
                    every_player_found_bonus: None,
                    all_pieces_found_bonus: None,
                    title_name: Some("Greatest Relic Hunter".to_string()),
                    title_bonus: Some(4),
                    title_tied_bonus: Some(2),
                }),
                ScoringModuleConfig::Faction(FactionModuleConfig {
                    faction_name: FACTION_ELEMENTALIST_SCORING_ID.to_string(),
                    title_name: TITLE_GREATEST_ENEMY.to_string(),
                    title_bonus: 5,
                    title_tied_bonus: 2,
                }),
            ],
        });
        assert_solo_live_score_matches_final(&state, "synthetic_vp_base_and_competitive_modules");

        // 2. VictoryPoints module overrides base VP score (base_score = 0)
        state.scenario_config.scoring_config = Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::VictoryPoints,
            achievements: AchievementsConfig {
                enabled: false,
                mode: AchievementMode::Solo,
                overrides: std::collections::BTreeMap::new(),
            },
            modules: vec![ScoringModuleConfig::VictoryPoints(VictoryPointsModuleConfig {
                keep_points: 3,
                mage_tower_points: 2,
            })],
        });
        assert_solo_live_score_matches_final(&state, "synthetic_vp_module");

        // 3. Realm of the Dead solo with sealed graveyards & defeated leader
        let mut rotd = crate::setup::create_solo_game_with_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::realm_of_the_dead_solo(),
            mk_data::scenarios::SCENARIO_REALM_OF_THE_DEAD_SOLO,
        );
        rotd.faction_leaders
            .get_mut(&mk_types::enums::Faction::DarkCrusaders)
            .unwrap()
            .defeated = true;
        assert_solo_live_score_matches_final(&rotd, "realm_of_the_dead_leader_defeated");

        // 4. Empty players guard
        state.players.clear();
        assert_eq!(calculate_solo_live_score(&state), SoloLiveScore::default());
    }

    #[test]
    fn count_player_deed_card_types_counts_all_zones_and_attached_banners() {
        use mk_data::cards::{
            CARD_BANNER_OF_COURAGE, CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_INTIMIDATE,
            CARD_MARCH, CARD_MYSTERIOUS_BOX, CARD_SNOWSTORM, CARD_WOUND,
        };
        use mk_types::ids::{CardId, UnitInstanceId};
        use mk_types::state::BannerAttachment;

        let mut state = create_solo_game(42, Hero::Arythea);
        let player = &mut state.players[0];
        player.hand = vec![
            CardId::from(CARD_FIREBALL),   // spell
            CardId::from(CARD_MARCH),      // basic action (ignored)
            CardId::from(CARD_WOUND),      // wound (ignored)
        ];
        player.deck = vec![CardId::from(CARD_INTIMIDATE)]; // advanced action
        player.discard = vec![CardId::from(CARD_HORN_OF_WRATH)]; // artifact
        player.play_area = vec![CardId::from(CARD_MYSTERIOUS_BOX)]; // artifact
        player.attached_banners.push(BannerAttachment {
            unit_instance_id: UnitInstanceId::from("unit_0"),
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE), // artifact banner
            is_used_this_round: false,
        });
        // Mysterious Box duplicate attachment must not double-count.
        player.attached_banners.push(BannerAttachment {
            unit_instance_id: UnitInstanceId::from("unit_1"),
            banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
            is_used_this_round: false,
        });
        player
            .time_bending_set_aside_cards
            .push(CardId::from(CARD_SNOWSTORM)); // spell

        assert_eq!(count_player_deed_card_types(player), (2, 1, 3));
    }

    #[test]
    fn count_player_cards_and_wounds_covers_all_seven_zones_and_excludes_non_owned() {
        use mk_data::cards::{
            CARD_BANNER_OF_COURAGE, CARD_FIREBALL, CARD_INTIMIDATE, CARD_MARCH,
            CARD_MYSTERIOUS_BOX, CARD_RAGE, CARD_SNOWSTORM, CARD_SWIFTNESS, CARD_WOUND,
        };
        use mk_types::ids::{CardId, UnitInstanceId};
        use mk_types::state::BannerAttachment;

        const FIXTURE_UNIT_BANNER: &str = "unit_0";
        const FIXTURE_UNIT_BOX: &str = "unit_1";

        let mut state = create_solo_game(42, Hero::Arythea);
        let player = &mut state.players[0];
        player.hand = vec![CardId::from(CARD_MARCH), CardId::from(CARD_WOUND)];
        player.deck = vec![CardId::from(CARD_RAGE)];
        player.discard = vec![CardId::from(CARD_SWIFTNESS)];
        player.play_area = vec![
            CardId::from(CARD_WOUND),
            CardId::from(CARD_MYSTERIOUS_BOX),
        ];
        player.attached_banners.clear();
        player.attached_banners.push(BannerAttachment {
            unit_instance_id: UnitInstanceId::from(FIXTURE_UNIT_BANNER),
            banner_id: CardId::from(CARD_BANNER_OF_COURAGE),
            is_used_this_round: false,
        });
        // Temporary Mysterious Box copy must not double-count.
        player.attached_banners.push(BannerAttachment {
            unit_instance_id: UnitInstanceId::from(FIXTURE_UNIT_BOX),
            banner_id: CardId::from(CARD_MYSTERIOUS_BOX),
            is_used_this_round: false,
        });
        player.tactic_state.sparing_power_stored =
            vec![CardId::from(CARD_FIREBALL), CardId::from(CARD_WOUND)];
        player.time_bending_set_aside_cards =
            vec![CardId::from(CARD_SNOWSTORM), CardId::from(CARD_WOUND)];
        // Excluded non-active zones.
        player.removed_cards = vec![CardId::from(CARD_WOUND), CardId::from(CARD_INTIMIDATE)];
        player.drafted_aa_cards = vec![CardId::from(CARD_INTIMIDATE)];

        // 7 zones: hand(2) + deck(1) + discard(1) + play_area(2) + banners(1)
        //        + sparing_power_stored(2) + time_bending_set_aside_cards(2) = 11 cards, 4 wounds.
        let (total_cards, wounds) = count_player_cards_and_wounds(player);
        assert_eq!(total_cards, 11);
        assert_eq!(wounds, 4);
        assert_eq!(wounds, count_player_wounds(player));
    }

    #[test]
    fn first_reconnaissance_multiplayer_populates_standard_achievements_at_legal_game_end() {
        use crate::action_pipeline::apply_checked_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::setup::{create_multiplayer_game, place_initial_tiles};
        use crate::undo::UndoStack;
        use mk_data::scenarios::{
            first_reconnaissance_2p, SCENARIO_FIRST_RECONNAISSANCE_2P,
        };
        use mk_types::enums::RoundPhase;
        use mk_types::legal_action::LegalAction;

        let mut state = create_multiplayer_game(
            502,
            &[Hero::Arythea, Hero::Tovak],
            first_reconnaissance_2p(),
            SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        place_initial_tiles(&mut state);
        let mut undo = UndoStack::new();

        for step in 0..800 {
            if state.game_ended {
                break;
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

            let actions = enumerate_legal_actions(&state, active_idx).actions;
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
            .unwrap_or_else(|| panic!("no legal action for p{active_idx} at step {step}"));

            let epoch = state.action_epoch;
            apply_checked_action(&mut state, &mut undo, active_idx, &pick, epoch)
                .unwrap_or_else(|err| panic!("checked action {pick:?} failed: {err:?}"));
        }

        assert!(state.game_ended, "2p First Reconnaissance must reach game end");
        let final_res = state
            .final_score_result
            .as_ref()
            .expect("final_score_result populated");
        assert_eq!(
            final_res.config.base_score_mode,
            BaseScoreMode::IndividualFame
        );
        assert!(
            final_res.config.achievements.enabled,
            "multiplayer First Reconnaissance must enable Standard Achievements"
        );
        assert_eq!(
            final_res.config.achievements.mode,
            AchievementMode::Competitive
        );
        assert!(final_res.config.modules.is_empty());
        for pr in &final_res.player_results {
            let ach = pr
                .achievements
                .as_ref()
                .expect("every player must receive Standard Achievements breakdown");
            assert_eq!(ach.category_scores.len(), ALL_ACHIEVEMENT_CATEGORIES.len());
        }
    }

    #[test]
    fn first_reconnaissance_multiplayer_awards_all_six_categories_and_titles_across_2p_to_5p() {
        use mk_data::cards::{CARD_FIREBALL, CARD_INTIMIDATE, CARD_RUBY_RING, CARD_WOUND};
        use mk_data::scenarios::{
            first_reconnaissance, first_reconnaissance_2p, first_reconnaissance_3p,
            first_reconnaissance_4p, first_reconnaissance_5p, SCENARIO_FIRST_RECONNAISSANCE,
            SCENARIO_FIRST_RECONNAISSANCE_2P, SCENARIO_FIRST_RECONNAISSANCE_3P,
            SCENARIO_FIRST_RECONNAISSANCE_4P, SCENARIO_FIRST_RECONNAISSANCE_5P,
        };
        use mk_data::units::{UNIT_FIRE_MAGES, UNIT_GUARDIAN_GOLEMS, UNIT_PEASANTS};
        use mk_types::enums::UnitState;
        use mk_types::ids::{CardId, UnitId, UnitInstanceId};
        use mk_types::state::{Crystals, PlayerUnit, ScenarioConfig};

        const FIXTURE_UNIT_0: &str = "unit_0";
        const FIXTURE_UNIT_1: &str = "unit_1";

        let clear_scoring_state = |state: &mut GameState| {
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
            }
        };

        let make_unit = |instance_id: &str, unit_id: &str, level: u8, wounded: bool| PlayerUnit {
            instance_id: UnitInstanceId::from(instance_id),
            unit_id: UnitId::from(unit_id),
            level,
            state: UnitState::Ready,
            wounded,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        };

        let cat = |res: &FinalScoreResult, player_idx: usize, category: AchievementCategory| {
            let entry = res.player_results[player_idx]
                .achievements
                .as_ref()
                .expect("achievements enabled")
                .category_scores
                .iter()
                .find(|s| s.category == category)
                .expect("category present");
            (
                entry.base_points,
                entry.title_bonus,
                entry.total_points,
                entry.has_title,
                entry.is_tied,
            )
        };

        // 1. 2p First Reconnaissance: full 6-category check with sole titles, tied title,
        //    0-0 zero-tie exception, and achievements + titles flipping the Fame-only leader.
        let mut state = crate::setup::create_multiplayer_game(
            502,
            &[Hero::Arythea, Hero::Tovak],
            first_reconnaissance_2p(),
            SCENARIO_FIRST_RECONNAISSANCE_2P,
        );
        clear_scoring_state(&mut state);
        let p0_id = state.players[0].id.clone();
        let p1_id = state.players[1].id.clone();

        // P0 leads raw Fame (18 vs 10) but P1 dominates Knowledge, Leader, and Conqueror
        // and avoids Wounds, flipping the final winner via Standard Achievements + titles.
        state.players[0].fame = 18;
        state.players[1].fame = 10;

        // Knowledge: P0 = 1 AA (+1), P1 = 1 Spell + 1 AA (+3) -> P1 wins title (+3)
        state.players[0].deck.push(CardId::from(CARD_INTIMIDATE));
        state.players[1].deck.push(CardId::from(CARD_FIREBALL));
        state.players[1].deck.push(CardId::from(CARD_INTIMIDATE));

        // Loot: P0 = 1 Artifact (+2), P1 = 4 crystals (+2) -> non-zero tie (+1 each)
        state.players[0].deck.push(CardId::from(CARD_RUBY_RING));
        state.players[1].crystals = Crystals {
            red: 2,
            blue: 2,
            green: 0,
            white: 0,
        };

        // Leader: P0 = wounded level-1 unit (0), P1 = level-2 + wounded level-3 (2 + 1 = 3) -> P1 title (+3)
        state.players[0]
            .units
            .push(make_unit(FIXTURE_UNIT_0, UNIT_PEASANTS, 1, true));
        state.players[1]
            .units
            .push(make_unit(FIXTURE_UNIT_0, UNIT_GUARDIAN_GOLEMS, 2, false));
        state.players[1]
            .units
            .push(make_unit(FIXTURE_UNIT_1, UNIT_FIRE_MAGES, 3, true));

        // Conqueror: P1 owns 1 Keep (+2) -> P1 title (+3)
        let keep_coord = HexCoord::new(10, 0);
        state.map.hexes.insert(
            keep_coord.key(),
            HexState {
                coord: keep_coord,
                terrain: Terrain::Hills,
                tile_id: TileId::Countryside1,
                site: Some(Site {
                    site_type: SiteType::Keep,
                    owner: Some(p1_id.clone()),
                    is_conquered: true,
                    is_burned: false,
                    is_secret: false,
                    city_color: None,
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: ArrayVec::new(),
                enemies: ArrayVec::new(),
                ruins_token: None,
                shield_tokens: vec![p1_id.clone()],
            },
        );

        // Adventurer: 0-0 tie -> zero-tie exception (no title bonus)
        // Beating: P0 has 2 Wounds (-4) -> sole Greatest Beating penalty (-3); P1 has 0
        state.players[0].deck.push(CardId::from(CARD_WOUND));
        state.players[0].deck.push(CardId::from(CARD_WOUND));

        let res = calculate_final_scores(&state);
        assert!(res.config.achievements.enabled);
        assert_eq!(res.config.achievements.mode, AchievementMode::Competitive);
        assert!(res.config.modules.is_empty());

        // P0: Knowledge (1,0,1), Loot (2,+1,3), Leader (0,0,0), Conqueror (0,0,0),
        //     Adventurer (0,0,0), Beating (-4,-3,-7) => achievement total = -3, final = 15
        assert_eq!(cat(&res, 0, AchievementCategory::GreatestKnowledge), (1, 0, 1, false, false));
        assert_eq!(cat(&res, 0, AchievementCategory::GreatestLoot), (2, 1, 3, true, true));
        assert_eq!(cat(&res, 0, AchievementCategory::GreatestLeader), (0, 0, 0, false, false));
        assert_eq!(cat(&res, 0, AchievementCategory::GreatestConqueror), (0, 0, 0, false, false));
        assert_eq!(cat(&res, 0, AchievementCategory::GreatestAdventurer), (0, 0, 0, false, false));
        assert_eq!(cat(&res, 0, AchievementCategory::GreatestBeating), (-4, -3, -7, true, false));
        assert_eq!(res.player_results[0].total_score, 18 - 3);

        // P1: Knowledge (3,+3,6), Loot (2,+1,3), Leader (3,+3,6), Conqueror (2,+3,5),
        //     Adventurer (0,0,0), Beating (0,0,0) => achievement total = 20, final = 30
        assert_eq!(cat(&res, 1, AchievementCategory::GreatestKnowledge), (3, 3, 6, true, false));
        assert_eq!(cat(&res, 1, AchievementCategory::GreatestLoot), (2, 1, 3, true, true));
        assert_eq!(cat(&res, 1, AchievementCategory::GreatestLeader), (3, 3, 6, true, false));
        assert_eq!(cat(&res, 1, AchievementCategory::GreatestConqueror), (2, 3, 5, true, false));
        assert_eq!(cat(&res, 1, AchievementCategory::GreatestAdventurer), (0, 0, 0, false, false));
        assert_eq!(cat(&res, 1, AchievementCategory::GreatestBeating), (0, 0, 0, false, false));
        assert_eq!(res.player_results[1].total_score, 10 + 20);
        assert_eq!(res.rankings, vec![p1_id.as_str(), p0_id.as_str()]);
        assert!(!res.is_tied);

        // Equal final totals share victory (is_tied == true).
        state.players[0].fame = 33; // 33 - 3 = 30 == P1's 30
        let tied = calculate_final_scores(&state);
        assert!(tied.is_tied, "tied First Reconnaissance players share the victory");

        // 2. 3p, 4p, and 5p variants all score all 6 categories with Competitive titles.
        let multiplayer_variants: &[(&str, ScenarioConfig, &[Hero])] = &[
            (
                SCENARIO_FIRST_RECONNAISSANCE_3P,
                first_reconnaissance_3p(),
                &[Hero::Arythea, Hero::Tovak, Hero::Goldyx],
            ),
            (
                SCENARIO_FIRST_RECONNAISSANCE_4P,
                first_reconnaissance_4p(),
                &[Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas],
            ),
            (
                SCENARIO_FIRST_RECONNAISSANCE_5P,
                first_reconnaissance_5p(),
                &[
                    Hero::Arythea,
                    Hero::Tovak,
                    Hero::Goldyx,
                    Hero::Norowas,
                    Hero::Wolfhawk,
                ],
            ),
        ];

        for &(scenario_id, ref cfg, heroes) in multiplayer_variants {
            let mut mp = crate::setup::create_multiplayer_game(503, heroes, cfg.clone(), scenario_id);
            clear_scoring_state(&mut mp);
            let p2_id = mp.players[2].id.clone();

            // P0 leads Knowledge (+2 Spell -> +3 title = +5), P1 & P2 tie on Loot (+2 each -> +1 each),
            // P2 has Adventurer shield (+2 -> +3 title = +5) and 1 Wound (-2 -> -3 title = -5).
            mp.players[0].deck.push(CardId::from(CARD_FIREBALL));
            mp.players[1].deck.push(CardId::from(CARD_RUBY_RING));
            mp.players[2].deck.push(CardId::from(CARD_RUBY_RING));
            mp.players[2].deck.push(CardId::from(CARD_WOUND));
            let ruin_coord = HexCoord::new(12, 0);
            mp.map.hexes.insert(
                ruin_coord.key(),
                HexState {
                    coord: ruin_coord,
                    terrain: Terrain::Plains,
                    tile_id: TileId::Countryside2,
                    site: Some(Site {
                        site_type: SiteType::AncientRuins,
                        owner: Some(p2_id.clone()),
                        is_conquered: true,
                        is_burned: false,
                        is_secret: false,
                        city_color: None,
                        mine_color: None,
                        deep_mine_colors: None,
                    }),
                    rampaging_enemies: ArrayVec::new(),
                    enemies: ArrayVec::new(),
                    ruins_token: None,
                    shield_tokens: vec![p2_id],
                },
            );

            let mp_res = calculate_final_scores(&mp);
            assert!(mp_res.config.achievements.enabled, "{scenario_id}");
            assert_eq!(
                mp_res.config.achievements.mode,
                AchievementMode::Competitive,
                "{scenario_id}"
            );
            assert_eq!(
                cat(&mp_res, 0, AchievementCategory::GreatestKnowledge),
                (2, 3, 5, true, false),
                "{scenario_id}: P0 Knowledge sole title"
            );
            assert_eq!(
                cat(&mp_res, 1, AchievementCategory::GreatestLoot),
                (2, 1, 3, true, true),
                "{scenario_id}: P1 Loot tied title"
            );
            assert_eq!(
                cat(&mp_res, 2, AchievementCategory::GreatestLoot),
                (2, 1, 3, true, true),
                "{scenario_id}: P2 Loot tied title"
            );
            assert_eq!(
                cat(&mp_res, 2, AchievementCategory::GreatestAdventurer),
                (2, 3, 5, true, false),
                "{scenario_id}: P2 Adventurer sole title"
            );
            assert_eq!(
                cat(&mp_res, 2, AchievementCategory::GreatestBeating),
                (-2, -3, -5, true, false),
                "{scenario_id}: P2 Beating sole penalty"
            );
        }

        // 3. Matched control: Solo First Reconnaissance scores all 6 categories with NO titles
        //    and stays in exact parity with calculate_solo_live_score.
        let mut solo = crate::setup::create_solo_game_with_scenario(
            504,
            Hero::Tovak,
            first_reconnaissance(),
            SCENARIO_FIRST_RECONNAISSANCE,
        );
        clear_scoring_state(&mut solo);
        solo.players[0].fame = 10;
        solo.players[0].deck = vec![
            CardId::from(CARD_FIREBALL),
            CardId::from(CARD_INTIMIDATE),
            CardId::from(CARD_RUBY_RING),
            CardId::from(CARD_WOUND),
        ];
        solo.players[0].crystals.red = 3;
        solo.players[0]
            .units
            .push(make_unit(FIXTURE_UNIT_0, UNIT_GUARDIAN_GOLEMS, 2, false));

        let solo_res = calculate_final_scores(&solo);
        assert_eq!(solo_res.config.achievements.mode, AchievementMode::Solo);
        let solo_ach = solo_res.player_results[0]
            .achievements
            .as_ref()
            .expect("solo achievements enabled");
        assert_eq!(solo_ach.category_scores.len(), ALL_ACHIEVEMENT_CATEGORIES.len());
        assert!(
            solo_ach
                .category_scores
                .iter()
                .all(|c| c.title_bonus == 0 && !c.has_title && !c.is_tied),
            "Solo First Reconnaissance must award no titles"
        );
        assert_eq!(cat(&solo_res, 0, AchievementCategory::GreatestKnowledge), (3, 0, 3, false, false));
        assert_eq!(cat(&solo_res, 0, AchievementCategory::GreatestLoot), (3, 0, 3, false, false));
        assert_eq!(cat(&solo_res, 0, AchievementCategory::GreatestLeader), (2, 0, 2, false, false));
        assert_eq!(cat(&solo_res, 0, AchievementCategory::GreatestBeating), (-2, 0, -2, false, false));
        assert_eq!(solo_res.player_results[0].total_score, 10 + 3 + 3 + 2 - 2);
        assert_solo_live_score_matches_final(&solo, SCENARIO_FIRST_RECONNAISSANCE);
    }
}
