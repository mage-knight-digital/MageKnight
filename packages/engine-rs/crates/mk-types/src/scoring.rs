//! Scoring and achievement types — configuration and results.
//!
//! Canonical scoring wire source exported via `ts-rs` to `packages/client/src/rust/generated/`,
//! paired with runtime string constants in `packages/shared/src/scoring/constants.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

// =============================================================================
// Base Score Mode
// =============================================================================

/// How the base score (before achievements/modules) is determined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum BaseScoreMode {
    /// Each player's own Fame.
    IndividualFame,
    /// Lowest Fame of all players (co-op).
    LowestFame,
    /// Alternative point-based system.
    VictoryPoints,
    /// No scoring — victory by position/condition.
    None,
}

// =============================================================================
// Achievement Mode
// =============================================================================

/// How achievements are compared between players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AchievementMode {
    /// Compare players, award titles (+3/-3 for winner, +1/-1 for ties).
    Competitive,
    /// No titles (no comparison) — used for solo scenarios.
    Solo,
    /// No titles, score only best player per category (co-op).
    CoopBestOnly,
    /// No titles, score only lowest player per category (co-op Balanced Development).
    CoopLowestOnly,
}

impl AchievementMode {
    /// Returns `true` for cooperative team-achievement modes.
    pub const fn is_coop(self) -> bool {
        matches!(self, Self::CoopBestOnly | Self::CoopLowestOnly)
    }
}

// =============================================================================
// Achievement Category
// =============================================================================

/// The six standard achievement categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AchievementCategory {
    /// +2 per Spell, +1 per Advanced Action.
    GreatestKnowledge,
    /// +2 per Artifact, +1 per 2 crystals.
    GreatestLoot,
    /// +1 per unit level (wounded = half, floor).
    GreatestLeader,
    /// +2 per shield on keep/mage tower/monastery.
    GreatestConqueror,
    /// +2 per shield on adventure site.
    GreatestAdventurer,
    /// -2 per wound in deck (penalty).
    GreatestBeating,
}

/// All achievement categories in standard order.
pub const ALL_ACHIEVEMENT_CATEGORIES: [AchievementCategory; 6] = [
    AchievementCategory::GreatestKnowledge,
    AchievementCategory::GreatestLoot,
    AchievementCategory::GreatestLeader,
    AchievementCategory::GreatestConqueror,
    AchievementCategory::GreatestAdventurer,
    AchievementCategory::GreatestBeating,
];

// =============================================================================
// Scoring Module Types
// =============================================================================

/// Types of optional scoring modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ScoringModuleType {
    CityConquest,
    TimeEfficiency,
    ObjectiveCompletion,
    Mine,
    Relic,
    Faction,
    Volkare,
    VictoryPoints,
}

// =============================================================================
// Expansion ID
// =============================================================================

/// Expansion identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ExpansionId {
    LostLegion,
    Krang,
    ShadesOfTezla,
}

// =============================================================================
// Achievement Configuration
// =============================================================================

/// Override scoring parameters for a specific achievement category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AchievementCategoryOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub points_per_item: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub dungeon_tomb_points_per_shield: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_bonus: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_tied_bonus: Option<i32>,
}

/// Configuration for the achievement system within a scenario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AchievementsConfig {
    pub enabled: bool,
    pub mode: AchievementMode,
    #[serde(default)]
    pub overrides: BTreeMap<AchievementCategory, AchievementCategoryOverride>,
}

// =============================================================================
// Scoring Module Configs
// =============================================================================

/// City conquest scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CityConquestModuleConfig {
    pub leader_points: i32,
    pub participant_points: i32,
    pub title_name: String,
    pub title_bonus: i32,
    pub title_tied_bonus: i32,
}

/// Time efficiency scoring module (solo / co-op time bonuses).
///
/// Only awarded when the scenario objective was achieved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TimeEfficiencyModuleConfig {
    /// Points for each full Round left unplayed when the game ended.
    pub points_per_early_round: i32,
    /// Points for each card still in the Dummy player's (unflipped) Deed deck.
    pub points_per_dummy_card: i32,
    /// Bonus if End of Round had not been announced in the final Round.
    pub bonus_if_round_not_announced: i32,
}

/// Objective ID: number of conquered cities (out of the scenario's city count).
pub const OBJECTIVE_CITIES_CONQUERED: &str = "cities_conquered";
/// Objective ID: number of defeated Faction Leaders (Shades of Tezla).
pub const OBJECTIVE_FACTION_LEADERS_DEFEATED: &str = "faction_leaders_defeated";
/// Objective ID: number of sealed Graveyards (Realm of the Dead).
pub const OBJECTIVE_GRAVEYARDS_SEALED: &str = "graveyards_sealed";

/// Faction scoring module identifier for Elementalists.
pub const FACTION_ELEMENTALIST_SCORING_ID: &str = "elementalist";
/// Faction scoring module identifier for Dark Crusaders.
pub const FACTION_DARK_CRUSADERS_SCORING_ID: &str = "dark_crusaders";
/// Shared competitive title name for single-faction Shades of Tezla scenarios.
pub const TITLE_GREATEST_ENEMY: &str = "Greatest Enemy";
/// Competitive title name for Elementalist faction scoring in Life and Death.
pub const TITLE_ELEMENTALIST_GREATEST_ENEMY: &str = "Elementalist's Greatest Enemy";
/// Competitive title name for Dark Crusaders faction scoring in Life and Death.
pub const TITLE_DARK_CRUSADERS_GREATEST_ENEMY: &str = "Dark Crusader's Greatest Enemy";

/// Objective configuration within a scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveConfig {
    pub id: String,
    pub description: String,
    pub points_each: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub all_completed_bonus: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub every_player_participated_bonus: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub every_player_completed_all_bonus: Option<i32>,
}

/// Objective completion scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveCompletionModuleConfig {
    pub objectives: Vec<ObjectiveConfig>,
    /// Optional bonus awarded when every objective in `objectives` has `completed >= total`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub all_objectives_completed_bonus: Option<i32>,
}

/// Mine scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MineModuleConfig {
    pub countryside_points: i32,
    pub core_points: i32,
    pub title_name: String,
    pub title_bonus: i32,
    pub title_tied_bonus: i32,
}

/// Relic scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RelicModuleConfig {
    pub points_per_piece: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub every_player_found_bonus: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub all_pieces_found_bonus: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_bonus: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_tied_bonus: Option<i32>,
}

/// Faction scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FactionModuleConfig {
    pub faction_name: String,
    pub title_name: String,
    pub title_bonus: i32,
    pub title_tied_bonus: i32,
}

/// Volkare scoring module.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VolkareModuleConfig {
    pub base_bonus: i32,
    pub points_per_card: i32,
    pub race_multiplier: f32,
}

/// Victory Points scoring module (Conquer and Hold controlled Keeps/Mage Towers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VictoryPointsModuleConfig {
    pub keep_points: i32,
    pub mage_tower_points: i32,
}

/// Tagged union of all scoring module configurations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScoringModuleConfig {
    CityConquest(CityConquestModuleConfig),
    TimeEfficiency(TimeEfficiencyModuleConfig),
    ObjectiveCompletion(ObjectiveCompletionModuleConfig),
    Mine(MineModuleConfig),
    Relic(RelicModuleConfig),
    Faction(FactionModuleConfig),
    Volkare(VolkareModuleConfig),
    VictoryPoints(VictoryPointsModuleConfig),
}

// =============================================================================
// Scenario Scoring Config
// =============================================================================

/// Full scoring configuration for a scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ScenarioScoringConfig {
    pub base_score_mode: BaseScoreMode,
    pub achievements: AchievementsConfig,
    #[serde(default)]
    pub modules: Vec<ScoringModuleConfig>,
}

// =============================================================================
// Scoring Constants
// =============================================================================

/// Title bonus for sole winner of a category.
pub const TITLE_BONUS_WINNER: i32 = 3;
/// Title bonus when tied for a category.
pub const TITLE_BONUS_TIED: i32 = 1;
/// Penalty for having most wounds (sole).
pub const TITLE_PENALTY_MOST_WOUNDS: i32 = -3;
/// Penalty for having most wounds (tied).
pub const TITLE_PENALTY_MOST_WOUNDS_TIED: i32 = -1;

/// Points per Spell for Greatest Knowledge.
pub const POINTS_PER_SPELL: i32 = 2;
/// Points per Advanced Action for Greatest Knowledge.
pub const POINTS_PER_ADVANCED_ACTION: i32 = 1;
/// Points per Artifact for Greatest Loot.
pub const POINTS_PER_ARTIFACT: i32 = 2;
/// Crystals needed per point for Greatest Loot.
pub const CRYSTALS_PER_POINT: u32 = 2;
/// Points per shield on fortified site for Greatest Conqueror.
pub const POINTS_PER_FORTIFIED_SHIELD: i32 = 2;
/// Points per shield on adventure site for Greatest Adventurer.
pub const POINTS_PER_ADVENTURE_SHIELD: i32 = 2;
/// Points per wound for Greatest Beating (negative).
pub const POINTS_PER_WOUND: i32 = -2;

// =============================================================================
// Scoring Results
// =============================================================================

/// Score breakdown for a single achievement category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AchievementCategoryScore {
    pub category: AchievementCategory,
    /// Base points before title bonus.
    pub base_points: i32,
    /// Title bonus/penalty (0 if no title).
    pub title_bonus: i32,
    /// base_points + title_bonus.
    pub total_points: i32,
    pub has_title: bool,
    pub is_tied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title_name: Option<String>,
}

/// Achievement scoring result for one player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AchievementScoreResult {
    pub category_scores: Vec<AchievementCategoryScore>,
    pub total_achievement_points: i32,
}

/// Breakdown line for a scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ModuleScoreBreakdown {
    pub description: String,
    pub points: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub quantity: Option<u32>,
}

/// Title info for a scoring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ModuleTitle {
    pub name: String,
    pub bonus: i32,
    pub is_tied: bool,
}

/// Module scoring result for one player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ModuleScoreResult {
    pub module_type: ScoringModuleType,
    pub points: i32,
    pub breakdown: Vec<ModuleScoreBreakdown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title: Option<ModuleTitle>,
}

/// Full scoring result for one player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlayerScoreResult {
    pub player_id: String,
    pub base_score: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub achievements: Option<AchievementScoreResult>,
    pub module_results: Vec<ModuleScoreResult>,
    pub total_score: i32,
}

/// Full scoring result for one team in 2v2 Team Game mode (`#445`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamScoreResult {
    pub team: crate::enums::Team,
    pub player_ids: Vec<String>,
    pub base_score: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub achievements: Option<AchievementScoreResult>,
    pub module_results: Vec<ModuleScoreResult>,
    pub total_score: i32,
}

/// Complete final scoring result for the game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FinalScoreResult {
    pub config: ScenarioScoringConfig,
    pub player_results: Vec<PlayerScoreResult>,
    /// Player IDs sorted by score (highest first).
    pub rankings: Vec<String>,
    pub is_tied: bool,
    /// Whether the scenario objective was achieved (e.g. all cities conquered).
    /// `None` for scenarios without a pass/fail objective (round limit only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub objective_completed: Option<bool>,
    /// Player ID that conceded the match early, if the game ended by concession.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub conceded_by_player_id: Option<String>,
    /// Team-level aggregated score results in 2v2 Team Game mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub team_results: Option<Vec<TeamScoreResult>>,
    /// Winning team in 2v2 Team Game mode (`None` when tied or non-team game).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub winning_team: Option<crate::enums::Team>,
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_achievement_categories_count() {
        assert_eq!(ALL_ACHIEVEMENT_CATEGORIES.len(), 6);
    }

    #[test]
    fn serde_roundtrip_scoring_config() {
        let config = ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::IndividualFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::Solo,
                overrides: BTreeMap::new(),
            },
            modules: vec![],
        };
        let json = serde_json::to_string(&config).unwrap();
        let parsed: ScenarioScoringConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.base_score_mode, BaseScoreMode::IndividualFame);
        assert!(parsed.achievements.enabled);
        assert_eq!(parsed.achievements.mode, AchievementMode::Solo);
    }

    #[test]
    fn serde_roundtrip_city_conquest_module() {
        let module = ScoringModuleConfig::CityConquest(CityConquestModuleConfig {
            leader_points: 7,
            participant_points: 4,
            title_name: "Greatest City Conqueror".to_string(),
            title_bonus: 5,
            title_tied_bonus: 2,
        });
        let json = serde_json::to_string(&module).unwrap();
        assert!(json.contains("city_conquest"));
        let parsed: ScoringModuleConfig = serde_json::from_str(&json).unwrap();
        match parsed {
            ScoringModuleConfig::CityConquest(c) => {
                assert_eq!(c.leader_points, 7);
                assert_eq!(c.participant_points, 4);
            }
            _ => panic!("Expected CityConquest"),
        }
    }

    #[test]
    fn achievement_mode_is_coop_and_coop_lowest_only_serde() {
        assert!(!AchievementMode::Competitive.is_coop());
        assert!(!AchievementMode::Solo.is_coop());
        assert!(AchievementMode::CoopBestOnly.is_coop());
        assert!(AchievementMode::CoopLowestOnly.is_coop());

        let json = serde_json::to_string(&AchievementMode::CoopLowestOnly).unwrap();
        assert_eq!(json, "\"coop_lowest_only\"");
        let parsed: AchievementMode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, AchievementMode::CoopLowestOnly);
    }
}
