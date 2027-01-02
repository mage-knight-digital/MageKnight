//! Scenario definitions — static configuration for each game scenario.

use mk_types::enums::*;
use mk_types::hex::HexCoord;
use mk_types::scoring::*;
use mk_types::state::{
    MegapolisConfig, PredefinedSlotSpec, ScenarioConfig, VolkareDifficultyConfig,
    VolkareQuestConfig, VolkareReturnConfig, DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
    MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL, VOLKARE_QUEST_CAMP_COORD, VOLKARE_QUEST_DIRECTIONS,
    VOLKARE_RETURN_DIRECTIONS,
};
use std::collections::BTreeMap;

/// Defines canonical `pub const SCENARIO_*` wire IDs, `ALL_SCENARIO_IDS`,
/// and `get_scenario` from a single table so each wire string is declared once.
macro_rules! define_scenarios {
    ($($const_name:ident => ($id:literal, $builder:ident)),* $(,)?) => {
        $(pub const $const_name: &str = $id;)*

        /// All scenario IDs in canonical order.
        pub const ALL_SCENARIO_IDS: &[&str] = &[$($const_name),*];

        /// Look up a scenario by ID string.
        pub fn get_scenario(id: &str) -> Option<ScenarioConfig> {
            match id {
                $($const_name => Some($builder()),)*
                _ => None,
            }
        }
    };
}

define_scenarios!(
    SCENARIO_FIRST_RECONNAISSANCE => ("first_reconnaissance", first_reconnaissance),
    SCENARIO_SOLO_CONQUEST => ("solo_conquest", solo_conquest),
    SCENARIO_FIRST_RECONNAISSANCE_2P => ("first_reconnaissance_2p", first_reconnaissance_2p),
    SCENARIO_FIRST_RECONNAISSANCE_3P => ("first_reconnaissance_3p", first_reconnaissance_3p),
    SCENARIO_FIRST_RECONNAISSANCE_4P => ("first_reconnaissance_4p", first_reconnaissance_4p),
    SCENARIO_FIRST_RECONNAISSANCE_5P => ("first_reconnaissance_5p", first_reconnaissance_5p),
    SCENARIO_FULL_CONQUEST_2P => ("full_conquest_2p", full_conquest_2p),
    SCENARIO_FULL_CONQUEST_3P => ("full_conquest_3p", full_conquest_3p),
    SCENARIO_FULL_CONQUEST_4P => ("full_conquest_4p", full_conquest_4p),
    SCENARIO_FULL_CONQUEST_5P => ("full_conquest_5p", full_conquest_5p),
    SCENARIO_FULL_CONQUEST_4P_TEAMS => ("full_conquest_4p_teams", full_conquest_4p_teams),
    SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES => ("full_conquest_4p_teams_2cities", full_conquest_4p_teams_2cities),
    SCENARIO_BLITZ_CONQUEST_2P => ("blitz_conquest_2p", blitz_conquest_2p),
    SCENARIO_BLITZ_CONQUEST_3P => ("blitz_conquest_3p", blitz_conquest_3p),
    SCENARIO_BLITZ_CONQUEST_4P => ("blitz_conquest_4p", blitz_conquest_4p),
    SCENARIO_BLITZ_CONQUEST_5P => ("blitz_conquest_5p", blitz_conquest_5p),
    SCENARIO_MINE_LIBERATION_2P => ("mine_liberation_2p", mine_liberation_2p),
    SCENARIO_MINE_LIBERATION_3P => ("mine_liberation_3p", mine_liberation_3p),
    SCENARIO_MINE_LIBERATION_4P => ("mine_liberation_4p", mine_liberation_4p),
    SCENARIO_FULL_COOPERATION_2P => ("full_cooperation_2p", full_cooperation_2p),
    SCENARIO_FULL_COOPERATION_3P => ("full_cooperation_3p", full_cooperation_3p),
    SCENARIO_FULL_COOPERATION_4P => ("full_cooperation_4p", full_cooperation_4p),
    SCENARIO_CONQUER_AND_HOLD_2P => ("conquer_and_hold_2p", conquer_and_hold_2p),
    SCENARIO_CONQUER_AND_HOLD_3P => ("conquer_and_hold_3p", conquer_and_hold_3p),
    SCENARIO_CONQUER_AND_HOLD_4P => ("conquer_and_hold_4p", conquer_and_hold_4p),
    SCENARIO_CONQUER_AND_HOLD_2P_REVEALED => ("conquer_and_hold_2p_revealed", conquer_and_hold_2p_revealed),
    SCENARIO_CONQUER_AND_HOLD_3P_REVEALED => ("conquer_and_hold_3p_revealed", conquer_and_hold_3p_revealed),
    SCENARIO_CONQUER_AND_HOLD_4P_REVEALED => ("conquer_and_hold_4p_revealed", conquer_and_hold_4p_revealed),
    SCENARIO_DRUID_NIGHTS_2P => ("druid_nights_2p", druid_nights_2p),
    SCENARIO_DRUID_NIGHTS_3P => ("druid_nights_3p", druid_nights_3p),
    SCENARIO_DRUID_NIGHTS_4P => ("druid_nights_4p", druid_nights_4p),
    SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P => ("druid_nights_competitive_2p", druid_nights_competitive_2p),
    SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P => ("druid_nights_competitive_3p", druid_nights_competitive_3p),
    SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P => ("druid_nights_competitive_4p", druid_nights_competitive_4p),
    SCENARIO_DRUID_NIGHTS_EPIC_2P => ("druid_nights_epic_2p", druid_nights_epic_2p),
    SCENARIO_DRUID_NIGHTS_EPIC_3P => ("druid_nights_epic_3p", druid_nights_epic_3p),
    SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P => ("druid_nights_epic_competitive_2p", druid_nights_epic_competitive_2p),
    SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P => ("druid_nights_epic_competitive_3p", druid_nights_epic_competitive_3p),
    SCENARIO_ONE_TO_RETURN_2P => ("one_to_return_2p", one_to_return_2p),
    SCENARIO_ONE_TO_RETURN_3P => ("one_to_return_3p", one_to_return_3p),
    SCENARIO_ONE_TO_RETURN_4P => ("one_to_return_4p", one_to_return_4p),
    SCENARIO_ONE_TO_RETURN_EPIC_2P => ("one_to_return_epic_2p", one_to_return_epic_2p),
    SCENARIO_ONE_TO_RETURN_EPIC_3P => ("one_to_return_epic_3p", one_to_return_epic_3p),
    SCENARIO_ONE_TO_RETURN_EPIC_4P => ("one_to_return_epic_4p", one_to_return_epic_4p),
    SCENARIO_DUNGEON_LORDS_2P => ("dungeon_lords_2p", dungeon_lords_2p),
    SCENARIO_DUNGEON_LORDS_3P => ("dungeon_lords_3p", dungeon_lords_3p),
    SCENARIO_DUNGEON_LORDS_4P => ("dungeon_lords_4p", dungeon_lords_4p),
    SCENARIO_LOST_RELIC_COMPETITIVE_2P => ("lost_relic_competitive_2p", lost_relic_competitive_2p),
    SCENARIO_LOST_RELIC_COMPETITIVE_3P => ("lost_relic_competitive_3p", lost_relic_competitive_3p),
    SCENARIO_LOST_RELIC_COMPETITIVE_4P => ("lost_relic_competitive_4p", lost_relic_competitive_4p),
    SCENARIO_LOST_RELIC_COOP_2P => ("lost_relic_coop_2p", lost_relic_coop_2p),
    SCENARIO_LOST_RELIC_COOP_3P => ("lost_relic_coop_3p", lost_relic_coop_3p),
    SCENARIO_LOST_RELIC_COOP_4P => ("lost_relic_coop_4p", lost_relic_coop_4p),
    SCENARIO_LOST_RELIC_SOLO => ("lost_relic_solo", lost_relic_solo),
    SCENARIO_VOLKARES_RETURN_1P => ("volkares_return_1p", volkares_return_1p),
    SCENARIO_VOLKARES_RETURN_2P => ("volkares_return_2p", volkares_return_2p),
    SCENARIO_VOLKARES_RETURN_3P => ("volkares_return_3p", volkares_return_3p),
    SCENARIO_VOLKARES_RETURN_4P => ("volkares_return_4p", volkares_return_4p),
    SCENARIO_VOLKARES_RETURN_BLITZ_1P => ("volkares_return_blitz_1p", volkares_return_blitz_1p),
    SCENARIO_VOLKARES_RETURN_BLITZ_2P => ("volkares_return_blitz_2p", volkares_return_blitz_2p),
    SCENARIO_VOLKARES_RETURN_BLITZ_3P => ("volkares_return_blitz_3p", volkares_return_blitz_3p),
    SCENARIO_VOLKARES_RETURN_BLITZ_4P => ("volkares_return_blitz_4p", volkares_return_blitz_4p),
    SCENARIO_VOLKARES_QUEST_1P => ("volkares_quest_1p", volkares_quest_1p),
    SCENARIO_VOLKARES_QUEST_2P => ("volkares_quest_2p", volkares_quest_2p),
    SCENARIO_VOLKARES_QUEST_3P => ("volkares_quest_3p", volkares_quest_3p),
    SCENARIO_VOLKARES_QUEST_4P => ("volkares_quest_4p", volkares_quest_4p),
    SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P => ("life_and_death_competitive_2p", life_and_death_competitive_2p),
    SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P => ("life_and_death_competitive_3p", life_and_death_competitive_3p),
    SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P => ("life_and_death_competitive_4p", life_and_death_competitive_4p),
    SCENARIO_LIFE_AND_DEATH_COOP_2P => ("life_and_death_coop_2p", life_and_death_coop_2p),
    SCENARIO_LIFE_AND_DEATH_COOP_3P => ("life_and_death_coop_3p", life_and_death_coop_3p),
    SCENARIO_LIFE_AND_DEATH_COOP_4P => ("life_and_death_coop_4p", life_and_death_coop_4p),
    SCENARIO_LIFE_AND_DEATH_SOLO => ("life_and_death_solo", life_and_death_solo),
    SCENARIO_REALM_OF_THE_DEAD_COMP_2P => ("realm_of_the_dead_comp_2p", realm_of_the_dead_comp_2p),
    SCENARIO_REALM_OF_THE_DEAD_COMP_3P => ("realm_of_the_dead_comp_3p", realm_of_the_dead_comp_3p),
    SCENARIO_REALM_OF_THE_DEAD_COMP_4P => ("realm_of_the_dead_comp_4p", realm_of_the_dead_comp_4p),
    SCENARIO_REALM_OF_THE_DEAD_COOP_2P => ("realm_of_the_dead_coop_2p", realm_of_the_dead_coop_2p),
    SCENARIO_REALM_OF_THE_DEAD_COOP_3P => ("realm_of_the_dead_coop_3p", realm_of_the_dead_coop_3p),
    SCENARIO_REALM_OF_THE_DEAD_COOP_4P => ("realm_of_the_dead_coop_4p", realm_of_the_dead_coop_4p),
    SCENARIO_REALM_OF_THE_DEAD_SOLO => ("realm_of_the_dead_solo", realm_of_the_dead_solo),
    SCENARIO_HIDDEN_VALLEY_COMP_2P => ("hidden_valley_comp_2p", hidden_valley_comp_2p),
    SCENARIO_HIDDEN_VALLEY_COMP_3P => ("hidden_valley_comp_3p", hidden_valley_comp_3p),
    SCENARIO_HIDDEN_VALLEY_COMP_4P => ("hidden_valley_comp_4p", hidden_valley_comp_4p),
    SCENARIO_HIDDEN_VALLEY_COOP_2P => ("hidden_valley_coop_2p", hidden_valley_coop_2p),
    SCENARIO_HIDDEN_VALLEY_COOP_3P => ("hidden_valley_coop_3p", hidden_valley_coop_3p),
    SCENARIO_HIDDEN_VALLEY_COOP_4P => ("hidden_valley_coop_4p", hidden_valley_coop_4p),
    SCENARIO_HIDDEN_VALLEY_SOLO => ("hidden_valley_solo", hidden_valley_solo),
);

/// Solo Conquest garrison level for the first revealed city.
pub const SOLO_CONQUEST_FIRST_CITY_LEVEL: u32 = 5;
/// Solo Conquest garrison level for the second revealed city.
pub const SOLO_CONQUEST_SECOND_CITY_LEVEL: u32 = 8;

/// Returns `true` if `config` represents a cooperative scenario.
///
/// Cooperative scenarios never enable PvP and identify themselves via at least
/// one cooperative rule: dummy picks before humans, vote-one tactic removal,
/// co-op achievement mode, or lowest-fame base scoring.
pub fn is_cooperative_scenario(config: &ScenarioConfig) -> bool {
    !config.pvp_enabled
        && !config.teams_enabled
        && (config.dummy_tactic_order == DummyTacticOrder::BeforeHumans
            || config.tactic_removal_mode == TacticRemovalMode::VoteOne
            || config.scoring_config.as_ref().is_some_and(|s| {
                s.achievements.mode.is_coop()
                    || s.base_score_mode == BaseScoreMode::LowestFame
            }))
}

/// Returns the effective tactic removal mode for `player_count` players.
///
/// In a 4-player cooperative scenario, all 6 Tactics remain in play every
/// round (`TacticRemovalMode::None`) rather than removing or voting out tactics.
pub fn effective_tactic_removal_mode(
    player_count: usize,
    config: &ScenarioConfig,
) -> TacticRemovalMode {
    if player_count == 4 && is_cooperative_scenario(config) {
        TacticRemovalMode::None
    } else {
        config.tactic_removal_mode
    }
}

/// Configure a scenario for the Shades of Tezla "Starting at a Higher Level" variant.
///
/// Validates `starting_level` (`2..=MAX_LEVEL`) and `influence_per_level`
/// (`0..=MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL`, defaulting to
/// `DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL`), raises `starting_fame` to at least
/// the threshold for `starting_level`, enables skills, and enables the pre-game draft.
pub fn apply_higher_level_variant(
    config: &mut ScenarioConfig,
    starting_level: u32,
    influence_per_level: Option<u32>,
) -> Result<(), String> {
    if !(2..=crate::levels::MAX_LEVEL).contains(&starting_level) {
        return Err(format!(
            "starting_level must be between 2 and {} (got {starting_level})",
            crate::levels::MAX_LEVEL
        ));
    }
    let inf_per_level = influence_per_level.unwrap_or(DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL);
    if inf_per_level > MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL {
        return Err(format!(
            "higher_level_influence_per_level must be between 0 and {MAX_HIGHER_LEVEL_INFLUENCE_PER_LEVEL} (got {inf_per_level})"
        ));
    }
    config.starting_level = starting_level;
    if crate::levels::get_level_from_fame(config.starting_fame as i32) != starting_level {
        config.starting_fame = crate::levels::LEVEL_THRESHOLDS[(starting_level - 1) as usize];
    }
    config.higher_level_draft = true;
    config.higher_level_influence_per_level = inf_per_level;
    config.skills_enabled = true;
    Ok(())
}

/// Enable the Action Upgrades end-of-Night deck-building variant (#492).
pub fn apply_action_upgrades_variant(config: &mut ScenarioConfig) {
    config.action_upgrades_enabled = true;
}

/// Enable the "Drafting at the Start" (Deck Building) variant on a scenario.
pub fn apply_draft_at_start_variant(config: &mut ScenarioConfig) {
    config.draft_at_start = true;
}

/// Configure a scenario for the Megapolis (Double City) or Two Megapolis variant.
///
/// Validates that the scenario has `1..=3` enterable, non-destroyed, non-friendly cities
/// (without Volkare's Camp), that `count == 2` only applies to 2-city scenarios, that
/// combined levels lie in `2..=24`, and that `second_level` is only provided when `count == 2`.
pub fn apply_megapolis_config(
    config: &mut ScenarioConfig,
    megapolis: MegapolisConfig,
) -> Result<(), String> {
    if !config.cities_can_be_entered {
        return Err("Megapolis variant requires a scenario where cities can be entered.".into());
    }
    if config.destroyed_cities {
        return Err("Megapolis variant is not supported with destroyed cities.".into());
    }
    if config.cities_friendly_no_leader {
        return Err("Megapolis variant is not supported with friendly safe-haven cities.".into());
    }
    if config.volkare_camp_tile != VolkareCampTileMode::Excluded
        || config.volkare_return.is_some()
        || config.volkare_quest.is_some()
    {
        return Err("Megapolis variant is not supported in Volkare scenarios.".into());
    }
    if !(1..=3).contains(&config.city_tile_count) {
        return Err(format!(
            "Megapolis variant requires 1 to 3 cities (got {}).",
            config.city_tile_count
        ));
    }
    if !(megapolis.count == 1 || (megapolis.count == 2 && config.city_tile_count == 2)) {
        return Err(format!(
            "Invalid Megapolis count {} for a {}-city scenario.",
            megapolis.count, config.city_tile_count
        ));
    }
    if megapolis.count != 2 && megapolis.second_level.is_some() {
        return Err("Megapolis secondLevel requires count == 2.".into());
    }
    if !crate::city_garrison::is_valid_megapolis_level(megapolis.level) {
        return Err(format!(
            "Megapolis level must be between {} and {} (got {}).",
            crate::city_garrison::MIN_MEGAPOLIS_LEVEL,
            crate::city_garrison::MAX_MEGAPOLIS_LEVEL,
            megapolis.level
        ));
    }
    if let Some(second_level) = megapolis.second_level {
        if !crate::city_garrison::is_valid_megapolis_level(second_level) {
            return Err(format!(
                "Megapolis secondLevel must be between {} and {} (got {}).",
                crate::city_garrison::MIN_MEGAPOLIS_LEVEL,
                crate::city_garrison::MAX_MEGAPOLIS_LEVEL,
                second_level
            ));
        }
    }
    config.megapolis = Some(megapolis);
    Ok(())
}

/// First Reconnaissance — solo introductory scenario.
///
/// Map: Wedge shape, 8 countryside + 2 non-city core + 1 city tile.
/// 4 rounds (2 day + 2 night). Game ends when a city tile is revealed.
/// Skills disabled, elite units disabled.
pub fn first_reconnaissance() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 8,
        core_tile_count: 2,
        city_tile_count: 1,
        map_shape: MapShape::Wedge,
        day_rounds: 2,
        night_rounds: 2,
        total_rounds: 4,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 1,
        max_players: 1,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: false,
        elite_units_enabled: false,
        guarantee_village_unit_in_offer: true,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 1,
        cities_can_be_entered: false,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::AllUsed,
        dummy_tactic_order: DummyTacticOrder::AfterHumans,
        end_trigger: ScenarioEndTrigger::CityRevealed,
        scoring_config: Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::IndividualFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::Solo,
                overrides: BTreeMap::new(),
            },
            modules: vec![],
        }),
    }
}

fn first_reconnaissance_competitive_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![],
    }
}

/// First Reconnaissance — 2-player variant.
///
/// Map: Open 3 shape, 8 countryside + 2 core + 1 city tile.
/// 3 rounds (2 day + 1 night). No dummy player.
pub fn first_reconnaissance_2p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 8,
        core_tile_count: 2,
        city_tile_count: 1,
        map_shape: MapShape::Open3,
        day_rounds: 2,
        night_rounds: 1,
        total_rounds: 3,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 2,
        max_players: 2,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: false,
        elite_units_enabled: false,
        guarantee_village_unit_in_offer: true,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 1,
        cities_can_be_entered: false,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::RemoveTwo,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityRevealed,
        scoring_config: Some(first_reconnaissance_competitive_scoring()),
    }
}

/// First Reconnaissance — 3-player variant.
///
/// Map: Open 4 shape, 9 countryside + 2 core + 1 city tile.
/// 3 rounds (2 day + 1 night). No dummy player.
pub fn first_reconnaissance_3p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 9,
        core_tile_count: 2,
        city_tile_count: 1,
        map_shape: MapShape::Open4,
        day_rounds: 2,
        night_rounds: 1,
        total_rounds: 3,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 3,
        max_players: 3,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: false,
        elite_units_enabled: false,
        guarantee_village_unit_in_offer: true,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 1,
        cities_can_be_entered: false,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::RemoveOne,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityRevealed,
        scoring_config: Some(first_reconnaissance_competitive_scoring()),
    }
}

/// First Reconnaissance — 4-player variant.
///
/// Map: Open 5 shape, 11 countryside + 2 core + 1 city tile.
/// 3 rounds (2 day + 1 night). No dummy player.
pub fn first_reconnaissance_4p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 11,
        core_tile_count: 2,
        city_tile_count: 1,
        map_shape: MapShape::Open5,
        day_rounds: 2,
        night_rounds: 1,
        total_rounds: 3,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 4,
        max_players: 4,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: false,
        elite_units_enabled: false,
        guarantee_village_unit_in_offer: true,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 1,
        cities_can_be_entered: false,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::None,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityRevealed,
        scoring_config: Some(first_reconnaissance_competitive_scoring()),
    }
}

/// First Reconnaissance — 5-player Lost Legion "More Players" variant.
///
/// Scales 4p settings by +2 countryside, +1 non-city core, unchanged city count (1).
/// Requires Lost Legion for Wolfhawk and expansion tiles (Countryside 12-14, Core 9-10).
pub fn first_reconnaissance_5p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 13,
        core_tile_count: 3,
        min_players: 5,
        max_players: 5,
        enabled_expansions: vec![ExpansionId::LostLegion],
        ..first_reconnaissance_4p()
    }
}

fn portal_return_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::None,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![],
    }
}

fn build_one_to_return(
    players: u32,
    countryside_tile_count: u32,
    core_tile_count: u32,
    city_tile_count: u32,
    rounds_per_phase: u32,
    default_city_level: u32,
    tactic_removal_mode: TacticRemovalMode,
) -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count,
        map_shape: MapShape::Wedge,
        day_rounds: rounds_per_phase,
        night_rounds: rounds_per_phase,
        total_rounds: rounds_per_phase * 2,
        day_night_sequence: DayNightSequence::Standard,
        min_players: players,
        max_players: players,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::PortalReturn,
        scoring_config: Some(portal_return_scoring()),
    }
}

/// One to Return — 2-player standard competitive scenario (2D/2N, Wedge 7/1/1, city lvl 3).
pub fn one_to_return_2p() -> ScenarioConfig {
    build_one_to_return(2, 7, 1, 1, 2, 3, TacticRemovalMode::RemoveTwo)
}

/// One to Return — 3-player standard competitive scenario (2D/2N, Wedge 8/2/2, city lvl 3).
pub fn one_to_return_3p() -> ScenarioConfig {
    build_one_to_return(3, 8, 2, 2, 2, 3, TacticRemovalMode::RemoveOne)
}

/// One to Return — 4-player standard competitive scenario (2D/2N, Wedge 10/3/3, city lvl 3).
pub fn one_to_return_4p() -> ScenarioConfig {
    build_one_to_return(4, 10, 3, 3, 2, 3, TacticRemovalMode::None)
}

/// One to Return (Epic) — 2-player competitive scenario (3D/3N, Wedge 8/2/2, city lvl 4).
pub fn one_to_return_epic_2p() -> ScenarioConfig {
    build_one_to_return(2, 8, 2, 2, 3, 4, TacticRemovalMode::RemoveTwo)
}

/// One to Return (Epic) — 3-player competitive scenario (3D/3N, Wedge 9/3/3, city lvl 4).
pub fn one_to_return_epic_3p() -> ScenarioConfig {
    build_one_to_return(3, 9, 3, 3, 3, 4, TacticRemovalMode::RemoveOne)
}

/// One to Return (Epic) — 4-player competitive scenario (3D/3N, Wedge 11/4/4, city lvl 4).
pub fn one_to_return_epic_4p() -> ScenarioConfig {
    build_one_to_return(4, 11, 4, 4, 3, 4, TacticRemovalMode::None)
}

fn full_conquest_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::CityConquest(
            CityConquestModuleConfig {
                leader_points: 7,
                participant_points: 4,
                title_name: "Greatest City Conqueror".to_string(),
                title_bonus: 5,
                title_tied_bonus: 2,
            },
        )],
    }
}

/// Full Conquest — 2-player variant.
///
/// Map: Wedge, 8 countryside + 1 non-city core + 2 city tiles. 6 rounds (3 day + 3 night).
/// Cities are level 4. Game ends when all cities are conquered.
pub fn full_conquest_2p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 8,
        core_tile_count: 1,
        city_tile_count: 2,
        map_shape: MapShape::Wedge,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 2,
        max_players: 2,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 4,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: true,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::RemoveTwo,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(full_conquest_scoring()),
    }
}

/// Full Conquest — 3-player variant.
///
/// Map: Wedge, 9 countryside + 2 non-city core + 3 city tiles. 6 rounds (3 day + 3 night).
/// Cities are level 4. Game ends when all cities are conquered.
pub fn full_conquest_3p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 9,
        core_tile_count: 2,
        city_tile_count: 3,
        map_shape: MapShape::Wedge,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 3,
        max_players: 3,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 4,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::RemoveOne,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(full_conquest_scoring()),
    }
}

/// Full Conquest — 4-player variant.
///
/// Map: Fully Open, 11 countryside + 3 non-city core + 4 city tiles. 6 rounds (3 day + 3 night).
/// Cities are level 4. Game ends when all cities are conquered.
pub fn full_conquest_4p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 11,
        core_tile_count: 3,
        city_tile_count: 4,
        map_shape: MapShape::Open5,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 4,
        max_players: 4,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 4,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::None,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(full_conquest_scoring()),
    }
}

/// Full Conquest — 5-player Lost Legion "More Players" variant.
///
/// Scales 4p settings by +2 countryside, +1 non-city core, and +1 city slot filled by
/// Volkare's Camp (`CityReplacementGuaranteed`) alongside the 4 base City tiles.
pub fn full_conquest_5p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 13,
        core_tile_count: 4,
        city_tile_count: 5,
        min_players: 5,
        max_players: 5,
        enabled_expansions: vec![ExpansionId::LostLegion],
        volkare_camp_tile: VolkareCampTileMode::CityReplacementGuaranteed,
        ..full_conquest_4p()
    }
}

fn full_conquest_team_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::LowestFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::CityConquest(
            CityConquestModuleConfig {
                leader_points: 7,
                participant_points: 4,
                title_name: "Greatest City Conqueror".to_string(),
                title_bonus: 5,
                title_tied_bonus: 2,
            },
        )],
    }
}

/// Full Conquest — 4-player 2v2 Team Game variant (4 cities, level 4).
pub fn full_conquest_4p_teams() -> ScenarioConfig {
    ScenarioConfig {
        teams_enabled: true,
        allows_concede: true,
        scoring_config: Some(full_conquest_team_scoring()),
        ..full_conquest_4p()
    }
}

/// Full Conquest — 4-player 2v2 Team Game variant (2 cities, level 10).
pub fn full_conquest_4p_teams_2cities() -> ScenarioConfig {
    ScenarioConfig {
        city_tile_count: 2,
        default_city_level: 10,
        city_levels: vec![10, 10],
        ..full_conquest_4p_teams()
    }
}

fn blitz_conquest_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::CityConquest(
            CityConquestModuleConfig {
                leader_points: 7,
                participant_points: 4,
                title_name: "Greatest City Conqueror".to_string(),
                title_bonus: 5,
                title_tied_bonus: 2,
            },
        )],
    }
}

/// Blitz Conquest — 2-player variant.
///
/// Map: Wedge, 6 countryside + 1 non-city core + 2 city tiles. 4 rounds (2 day + 2 night).
/// Cities are level 3. Starts with 1 Fame, +2 Reputation, extra Source die and Unit offer slot.
pub fn blitz_conquest_2p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 6,
        core_tile_count: 1,
        city_tile_count: 2,
        map_shape: MapShape::Wedge,
        day_rounds: 2,
        night_rounds: 2,
        total_rounds: 4,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 2,
        max_players: 2,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 1,
        starting_reputation: 2,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 3,
        fame_per_level_crossed: 1,
        extra_source_dice: 1,
        extra_unit_offer_slots: 1,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: true,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::RemoveTwo,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(blitz_conquest_scoring()),
    }
}

/// Blitz Conquest — 3-player variant.
///
/// Map: Wedge, 7 countryside + 2 non-city core + 3 city tiles. 4 rounds (2 day + 2 night).
/// Cities are level 3. Starts with 1 Fame, +2 Reputation, extra Source die and Unit offer slot.
pub fn blitz_conquest_3p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 7,
        core_tile_count: 2,
        city_tile_count: 3,
        map_shape: MapShape::Wedge,
        day_rounds: 2,
        night_rounds: 2,
        total_rounds: 4,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 3,
        max_players: 3,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 1,
        starting_reputation: 2,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 3,
        fame_per_level_crossed: 1,
        extra_source_dice: 1,
        extra_unit_offer_slots: 1,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::RemoveOne,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(blitz_conquest_scoring()),
    }
}

/// Blitz Conquest — 4-player variant.
///
/// Map: Open4 (limited to 4 columns), 9 countryside + 3 non-city core + 4 city tiles.
/// 4 rounds (2 day + 2 night). Cities are level 3. Starts with 1 Fame, +2 Reputation,
/// extra Source die and Unit offer slot.
pub fn blitz_conquest_4p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 9,
        core_tile_count: 3,
        city_tile_count: 4,
        map_shape: MapShape::Open4,
        day_rounds: 2,
        night_rounds: 2,
        total_rounds: 4,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 4,
        max_players: 4,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 1,
        starting_reputation: 2,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 3,
        fame_per_level_crossed: 1,
        extra_source_dice: 1,
        extra_unit_offer_slots: 1,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::None,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(blitz_conquest_scoring()),
    }
}

/// Blitz Conquest — 5-player Lost Legion "More Players" variant.
///
/// Keeps Blitz's `Open4` shape, 1 extra Source die (8 total), and 1 extra Unit offer slot
/// (8 total), scaling 4p tiles by +2 countryside, +1 non-city core, and +1 city slot
/// filled by Volkare's Camp (`CityReplacementGuaranteed`).
pub fn blitz_conquest_5p() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 11,
        core_tile_count: 4,
        city_tile_count: 5,
        min_players: 5,
        max_players: 5,
        enabled_expansions: vec![ExpansionId::LostLegion],
        volkare_camp_tile: VolkareCampTileMode::CityReplacementGuaranteed,
        ..blitz_conquest_4p()
    }
}

/// Lost Relic shares Blitz's competitive deck, extra die, offer slot,
/// Fame-track bonus and player-count-specific tactic removal.
fn lost_relic_competitive(blitz: ScenarioConfig, map_shape: MapShape) -> ScenarioConfig {
    let players = blitz.min_players;
    ScenarioConfig {
        countryside_tile_count: players + 4,
        core_tile_count: players - 1,
        city_tile_count: players,
        map_shape,
        day_rounds: 1,
        night_rounds: 1,
        total_rounds: 2,
        starting_level: 3,
        starting_fame: 9,
        starting_reputation: 0,
        enabled_expansions: vec![ExpansionId::ShadesOfTezla],
        fame_per_tile_explored: 1,
        fame_per_city_tile_explored: 1,
        destroyed_cities: true,
        scoring_config: Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::IndividualFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::Competitive,
                overrides: BTreeMap::new(),
            },
            modules: vec![ScoringModuleConfig::Relic(RelicModuleConfig {
                points_per_piece: 4,
                every_player_found_bonus: None,
                all_pieces_found_bonus: None,
                title_name: Some("Greatest Relic Hunter".to_string()),
                title_bonus: Some(4),
                title_tied_bonus: Some(2),
            })],
        }),
        ..blitz
    }
}

pub fn lost_relic_competitive_2p() -> ScenarioConfig {
    lost_relic_competitive(blitz_conquest_2p(), MapShape::Open3)
}

pub fn lost_relic_competitive_3p() -> ScenarioConfig {
    lost_relic_competitive(blitz_conquest_3p(), MapShape::Open4)
}

pub fn lost_relic_competitive_4p() -> ScenarioConfig {
    lost_relic_competitive(blitz_conquest_4p(), MapShape::Open5)
}

fn lost_relic_coop_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::LowestFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::CoopBestOnly,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::Relic(RelicModuleConfig {
                points_per_piece: 5,
                every_player_found_bonus: Some(5),
                all_pieces_found_bonus: Some(10),
                title_name: None,
                title_bonus: None,
                title_tied_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 0,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

fn lost_relic_coop(
    players: u32,
    map_shape: MapShape,
    enabled_expansions: Vec<ExpansionId>,
    volkare_camp_tile: VolkareCampTileMode,
) -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: players + 5,
        core_tile_count: players,
        city_tile_count: players + 1,
        map_shape,
        day_rounds: 1,
        night_rounds: 1,
        total_rounds: 2,
        min_players: players,
        max_players: players,
        starting_level: 3,
        starting_fame: 9,
        starting_reputation: 0,
        fame_per_level_crossed: 1,
        extra_source_dice: 1,
        extra_unit_offer_slots: 1,
        city_levels: Vec::new(),
        destroyed_cities: true,
        fame_per_tile_explored: 1,
        fame_per_city_tile_explored: 1,
        remove_competitive_spells: true,
        remove_interactive_skills: false,
        friendly_mana: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        enabled_expansions,
        volkare_camp_tile,
        dummy_tactic_order: DummyTacticOrder::BeforeHumans,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::VoteOne,
        allows_concede: false,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(lost_relic_coop_scoring()),
        ..full_cooperation_2p()
    }
}

/// The Lost Relic (Cooperative) — 2-player variant.
pub fn lost_relic_coop_2p() -> ScenarioConfig {
    lost_relic_coop(
        2,
        MapShape::Open4,
        vec![ExpansionId::ShadesOfTezla],
        VolkareCampTileMode::Excluded,
    )
}

/// The Lost Relic (Cooperative) — 3-player variant.
pub fn lost_relic_coop_3p() -> ScenarioConfig {
    lost_relic_coop(
        3,
        MapShape::Open5,
        vec![ExpansionId::ShadesOfTezla],
        VolkareCampTileMode::Excluded,
    )
}

/// The Lost Relic (Cooperative) — 4-player variant (adds Lost Legion + Volkare's Camp ruin).
pub fn lost_relic_coop_4p() -> ScenarioConfig {
    lost_relic_coop(
        4,
        MapShape::Open5,
        vec![ExpansionId::ShadesOfTezla, ExpansionId::LostLegion],
        VolkareCampTileMode::CityReplacementGuaranteed,
    )
}

fn lost_relic_solo_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Solo,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::Relic(RelicModuleConfig {
                points_per_piece: 5,
                every_player_found_bonus: None,
                all_pieces_found_bonus: Some(10),
                title_name: None,
                title_bonus: None,
                title_tied_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

/// The Lost Relic (Solo) — 1-player variant.
pub fn lost_relic_solo() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 6,
        core_tile_count: 1,
        city_tile_count: 2,
        map_shape: MapShape::Open3,
        day_rounds: 1,
        night_rounds: 1,
        total_rounds: 2,
        starting_level: 3,
        starting_fame: 9,
        starting_reputation: 0,
        fame_per_level_crossed: 1,
        extra_source_dice: 1,
        extra_unit_offer_slots: 1,
        city_levels: Vec::new(),
        destroyed_cities: true,
        fame_per_tile_explored: 1,
        fame_per_city_tile_explored: 1,
        remove_competitive_spells: true,
        remove_interactive_skills: false,
        friendly_mana: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        enabled_expansions: vec![ExpansionId::ShadesOfTezla],
        dummy_tactic_order: DummyTacticOrder::AfterHumans,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::AllUsed,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(lost_relic_solo_scoring()),
        ..solo_conquest()
    }
}

fn solo_conquest_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            // Standard achievements, but no titles are awarded in solo.
            mode: AchievementMode::Solo,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                objectives: vec![ObjectiveConfig {
                    id: OBJECTIVE_CITIES_CONQUERED.to_string(),
                    description: "Cities conquered".to_string(),
                    points_each: 10,
                    all_completed_bonus: Some(15),
                    every_player_participated_bonus: None,
                    every_player_completed_all_bonus: None,
                }],
                all_objectives_completed_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

/// Solo Conquest — the standard solitaire scenario.
///
/// Map: Wedge, 7 countryside + 2 non-city core + 2 city tiles. 6 rounds (3 day + 3 night).
/// First revealed city is level 5, second is level 8. Competitive spells and the
/// interactive skill are removed. The Dummy player picks a random tactic after the
/// player, and all used tactics are removed from the game at the end of each round.
/// The game ends when all cities are conquered (the player gets one last turn, the
/// Dummy does not).
pub fn solo_conquest() -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count: 7,
        core_tile_count: 2,
        city_tile_count: 2,
        map_shape: MapShape::Wedge,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: 1,
        max_players: 1,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: SOLO_CONQUEST_FIRST_CITY_LEVEL,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![SOLO_CONQUEST_FIRST_CITY_LEVEL, SOLO_CONQUEST_SECOND_CITY_LEVEL],
        megapolis: None,
        remove_competitive_spells: true,
        remove_interactive_skills: true,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::AllUsed,
        dummy_tactic_order: DummyTacticOrder::AfterHumans,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(solo_conquest_scoring()),
    }
}

fn mine_liberation_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::Mine(MineModuleConfig {
            countryside_points: 4,
            core_points: 7,
            title_name: "Greatest Liberator".to_string(),
            title_bonus: 5,
            title_tied_bonus: 2,
        })],
    }
}

fn mine_liberation_base(
    player_count: u32,
    countryside_tile_count: u32,
    core_tile_count: u32,
    map_shape: MapShape,
    tactic_removal_mode: TacticRemovalMode,
) -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count: 1,
        map_shape,
        day_rounds: 2,
        night_rounds: 2,
        total_rounds: 4,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count,
        max_players: player_count,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 4,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: true,
        cities_friendly_no_leader: true,
        fixed_city_tiles: vec![TileId::Core8RedCity],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::TilesRevealedAndMinesLiberated,
        scoring_config: Some(mine_liberation_scoring()),
    }
}

/// Mine Liberation — 2-player variant.
///
/// Map: Wedge, 8 countryside + 1 non-city core + 1 city tile (Red City). 4 rounds (2 day + 2 night).
/// Red City is friendly to all players; mines are guarded and must be liberated.
pub fn mine_liberation_2p() -> ScenarioConfig {
    mine_liberation_base(2, 8, 1, MapShape::Wedge, TacticRemovalMode::RemoveTwo)
}

/// Mine Liberation — 3-player variant.
///
/// Map: Wedge, 9 countryside + 2 non-city core + 1 city tile (Red City). 4 rounds (2 day + 2 night).
/// Red City is friendly to all players; mines are guarded and must be liberated.
pub fn mine_liberation_3p() -> ScenarioConfig {
    mine_liberation_base(3, 9, 2, MapShape::Wedge, TacticRemovalMode::RemoveOne)
}

/// Mine Liberation — 4-player variant.
///
/// Map: Open4 (limited to 4 columns), 11 countryside + 3 non-city core + 1 city tile (Red City).
/// 4 rounds (2 day + 2 night). Red City is friendly to all players; mines are guarded and must be liberated.
pub fn mine_liberation_4p() -> ScenarioConfig {
    mine_liberation_base(4, 11, 3, MapShape::Open4, TacticRemovalMode::None)
}

fn full_cooperation_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::LowestFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::CoopBestOnly,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                objectives: vec![ObjectiveConfig {
                    id: OBJECTIVE_CITIES_CONQUERED.to_string(),
                    description: "Cities conquered".to_string(),
                    points_each: 10,
                    all_completed_bonus: Some(15),
                    every_player_participated_bonus: Some(10),
                    every_player_completed_all_bonus: None,
                }],
                all_objectives_completed_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

fn full_cooperation_base(
    player_count: u32,
    countryside_tile_count: u32,
    core_tile_count: u32,
    city_tile_count: u32,
    city_levels: Vec<u32>,
) -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count,
        map_shape: MapShape::Open5,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count,
        max_players: player_count,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: SOLO_CONQUEST_FIRST_CITY_LEVEL,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels,
        megapolis: None,
        remove_competitive_spells: true,
        remove_interactive_skills: true,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::VoteOne,
        dummy_tactic_order: DummyTacticOrder::BeforeHumans,
        end_trigger: ScenarioEndTrigger::CityConquered,
        scoring_config: Some(full_cooperation_scoring()),
    }
}

/// Full Cooperation — 2-player cooperative scenario.
///
/// Map: Fully Open (StartingB, max 5 parallel columns), 8 countryside + 2 non-city core + 3 city tiles.
/// 6 rounds (3 day + 3 night). City levels: 5, 5, 8 (final revealed city is level 8).
/// Dummy Player active (picks tactic before humans). Competitive spells and interactive skills removed.
pub fn full_cooperation_2p() -> ScenarioConfig {
    full_cooperation_base(2, 8, 2, 3, vec![5, 5, 8])
}

/// Full Cooperation — 3-player cooperative scenario.
///
/// Map: Fully Open (StartingB, max 5 parallel columns), 10 countryside + 3 non-city core + 4 city tiles.
/// 6 rounds (3 day + 3 night). City levels: 5, 5, 5, 11 (final revealed city is level 11).
/// Dummy Player active (picks tactic before humans). Competitive spells and interactive skills removed.
pub fn full_cooperation_3p() -> ScenarioConfig {
    full_cooperation_base(3, 10, 3, 4, vec![5, 5, 5, 11])
}

/// Full Cooperation — 4-player Lost Legion "More Players" variant.
///
/// Scales 3p settings by +2 countryside, +1 non-city core, and +1 city slot filled by
/// Volkare's Camp (`CityReplacementGuaranteed`). Declares `VoteOne` like `lost_relic_coop_4p`,
/// which `effective_tactic_removal_mode(4, config)` overrides to `None` per Lost Legion rules
/// so all 6 Tactics remain available every round for 4 humans + Dummy.
pub fn full_cooperation_4p() -> ScenarioConfig {
    ScenarioConfig {
        enabled_expansions: vec![ExpansionId::LostLegion],
        volkare_camp_tile: VolkareCampTileMode::CityReplacementGuaranteed,
        ..full_cooperation_base(4, 12, 4, 5, vec![5, 5, 5, 5, 14])
    }
}

/// Predefined Conquer and Hold map layout on Chiral-A flower lattice around `StartingB` at `(0,0)`.
/// 3 revealed Countryside + 2 hidden Countryside + 4 hidden Core (70 distinct hexes, 0 holes/overlaps).
fn conquer_and_hold_layout() -> Vec<PredefinedSlotSpec> {
    vec![
        PredefinedSlotSpec { coord: HexCoord::new(1, -3), tier: PredefinedTileTier::Countryside, revealed_at_setup: true },
        PredefinedSlotSpec { coord: HexCoord::new(3, -2), tier: PredefinedTileTier::Countryside, revealed_at_setup: true },
        PredefinedSlotSpec { coord: HexCoord::new(2, 1), tier: PredefinedTileTier::Countryside, revealed_at_setup: true },
        PredefinedSlotSpec { coord: HexCoord::new(4, -5), tier: PredefinedTileTier::Countryside, revealed_at_setup: false },
        PredefinedSlotSpec { coord: HexCoord::new(5, -1), tier: PredefinedTileTier::Countryside, revealed_at_setup: false },
        PredefinedSlotSpec { coord: HexCoord::new(6, -4), tier: PredefinedTileTier::Core, revealed_at_setup: false },
        PredefinedSlotSpec { coord: HexCoord::new(7, -7), tier: PredefinedTileTier::Core, revealed_at_setup: false },
        PredefinedSlotSpec { coord: HexCoord::new(8, -3), tier: PredefinedTileTier::Core, revealed_at_setup: false },
        PredefinedSlotSpec { coord: HexCoord::new(9, -6), tier: PredefinedTileTier::Core, revealed_at_setup: false },
    ]
}

fn conquer_and_hold_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::VictoryPoints,
        achievements: AchievementsConfig {
            enabled: false,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::VictoryPoints(
            VictoryPointsModuleConfig {
                keep_points: 3,
                mage_tower_points: 2,
            },
        )],
    }
}

fn conquer_and_hold_base(
    player_count: u32,
    day_rounds: u32,
    night_rounds: u32,
    tactic_removal_mode: TacticRemovalMode,
    elite_unlock_round: u32,
    reveal_all_tiles_at_setup: bool,
) -> ScenarioConfig {
    let teams_enabled = player_count == 4;
    ScenarioConfig {
        countryside_tile_count: 5,
        core_tile_count: 3,
        city_tile_count: 1,
        map_shape: MapShape::Predefined,
        day_rounds,
        night_rounds,
        total_rounds: day_rounds + night_rounds,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count,
        max_players: player_count,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: false,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![TileId::Core7WhiteCity],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: player_count == 2 || teams_enabled,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: Some(TileId::StartingB),
        predefined_layout: conquer_and_hold_layout(),
        predefined_countryside_tiles: vec![
            TileId::Countryside3,
            TileId::Countryside4,
            TileId::Countryside9,
            TileId::Countryside10,
            TileId::Countryside11,
        ],
        predefined_core_tiles: vec![TileId::Core2, TileId::Core3, TileId::Core4],
        reveal_all_tiles_at_setup,
        remove_level_4_units: true,
        elite_unlock_round: Some(elite_unlock_round),
        no_rep_loss_for_keeps_and_towers: true,
        mage_tower_no_conquest_spell: true,
        mage_towers_are_ownable: true,
        mage_tower_turn_start_mana: true,
        cross_recruit_keep_village_and_tower_monastery: true,
        scale_owned_site_garrison_by_round: true,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::RoundLimit,
        scoring_config: Some(conquer_and_hold_scoring()),
    }
}

/// Conquer and Hold — 2-player competitive scenario (6 rounds, Elite from Round 4).
pub fn conquer_and_hold_2p() -> ScenarioConfig {
    conquer_and_hold_base(2, 3, 3, TacticRemovalMode::RemoveTwo, 4, false)
}

/// Conquer and Hold — 3-player competitive scenario (4 rounds, Elite from Round 3).
pub fn conquer_and_hold_3p() -> ScenarioConfig {
    conquer_and_hold_base(3, 2, 2, TacticRemovalMode::RemoveOne, 3, false)
}

/// Conquer and Hold — 4-player 2v2 Team Game scenario (4 rounds, Elite from Round 3).
pub fn conquer_and_hold_4p() -> ScenarioConfig {
    conquer_and_hold_base(4, 2, 2, TacticRemovalMode::None, 3, false)
}

/// Conquer and Hold — 2-player Revealed Map variant.
pub fn conquer_and_hold_2p_revealed() -> ScenarioConfig {
    conquer_and_hold_base(2, 3, 3, TacticRemovalMode::RemoveTwo, 4, true)
}

/// Conquer and Hold — 3-player Revealed Map variant.
pub fn conquer_and_hold_3p_revealed() -> ScenarioConfig {
    conquer_and_hold_base(3, 2, 2, TacticRemovalMode::RemoveOne, 3, true)
}

/// Conquer and Hold — 4-player 2v2 Team Game Revealed Map variant.
pub fn conquer_and_hold_4p_revealed() -> ScenarioConfig {
    conquer_and_hold_base(4, 2, 2, TacticRemovalMode::None, 3, true)
}

fn druid_nights_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: Vec::new(),
    }
}

fn druid_nights_base(
    player_count: u32,
    countryside_tile_count: u32,
    core_tile_count: u32,
    map_shape: MapShape,
    tactic_removal_mode: TacticRemovalMode,
    competitive: bool,
    epic: bool,
) -> ScenarioConfig {
    let (day_rounds, night_rounds) = if epic { (3, 3) } else { (2, 2) };
    let glade_token_limit = if competitive {
        Some(if player_count == 2 { 1 } else { 2 })
    } else {
        None
    };
    let starting_tile = if map_shape == MapShape::Open4 {
        Some(TileId::StartingB)
    } else {
        None
    };

    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count: 1,
        map_shape,
        day_rounds,
        night_rounds,
        total_rounds: day_rounds + night_rounds,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count,
        max_players: player_count,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: true,
        fixed_city_tiles: vec![TileId::Core5GreenCity],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: player_count == 2,
        preserve_site_tiles: Some(SiteType::MagicalGlade),
        use_all_available_tiles: epic,
        glade_activation_enabled: true,
        auction_heroes: false,
        glade_token_limit,
        incantation_enabled: true,
        epic_third_night_pair_incantation: epic,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::DruidNights,
        scoring_config: Some(druid_nights_scoring()),
    }
}

/// Druid Nights — 2-player competitive scenario (4 rounds, Wedge, friendly green city).
pub fn druid_nights_2p() -> ScenarioConfig {
    druid_nights_base(2, 8, 1, MapShape::Wedge, TacticRemovalMode::RemoveTwo, false, false)
}

/// Druid Nights — 3-player competitive scenario (4 rounds, Wedge, friendly green city).
pub fn druid_nights_3p() -> ScenarioConfig {
    druid_nights_base(3, 9, 2, MapShape::Wedge, TacticRemovalMode::RemoveOne, false, false)
}

/// Druid Nights — 4-player competitive scenario (4 rounds, Open4, Starting B, friendly green city).
pub fn druid_nights_4p() -> ScenarioConfig {
    druid_nights_base(4, 11, 3, MapShape::Open4, TacticRemovalMode::None, false, false)
}

/// Druid Nights — 2-player Competitive glade-cap variant (max 1 token per glade).
pub fn druid_nights_competitive_2p() -> ScenarioConfig {
    druid_nights_base(2, 8, 1, MapShape::Wedge, TacticRemovalMode::RemoveTwo, true, false)
}

/// Druid Nights — 3-player Competitive glade-cap variant (max 2 tokens per glade).
pub fn druid_nights_competitive_3p() -> ScenarioConfig {
    druid_nights_base(3, 9, 2, MapShape::Wedge, TacticRemovalMode::RemoveOne, true, false)
}

/// Druid Nights — 4-player Competitive glade-cap variant (max 2 tokens per glade).
pub fn druid_nights_competitive_4p() -> ScenarioConfig {
    druid_nights_base(4, 11, 3, MapShape::Open4, TacticRemovalMode::None, true, false)
}

/// Druid Nights — 2-player Epic variant (6 rounds, all available tiles, Night 3 pairs).
pub fn druid_nights_epic_2p() -> ScenarioConfig {
    druid_nights_base(2, 11, 4, MapShape::Wedge, TacticRemovalMode::RemoveTwo, false, true)
}

/// Druid Nights — 3-player Epic variant (6 rounds, all available tiles, Night 3 pairs).
pub fn druid_nights_epic_3p() -> ScenarioConfig {
    druid_nights_base(3, 11, 4, MapShape::Wedge, TacticRemovalMode::RemoveOne, false, true)
}

/// Druid Nights — 2-player Epic + Competitive glade-cap variant.
pub fn druid_nights_epic_competitive_2p() -> ScenarioConfig {
    druid_nights_base(2, 11, 4, MapShape::Wedge, TacticRemovalMode::RemoveTwo, true, true)
}

/// Druid Nights — 3-player Epic + Competitive glade-cap variant.
pub fn druid_nights_epic_competitive_3p() -> ScenarioConfig {
    druid_nights_base(3, 11, 4, MapShape::Wedge, TacticRemovalMode::RemoveOne, true, true)
}

fn dungeon_lords_scoring() -> ScenarioScoringConfig {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        AchievementCategory::GreatestAdventurer,
        AchievementCategoryOverride {
            points_per_item: None,
            dungeon_tomb_points_per_shield: Some(4),
            title_name: Some("Greatest Dungeon Crawler".to_string()),
            title_bonus: Some(5),
            title_tied_bonus: Some(2),
        },
    );
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides,
        },
        modules: vec![],
    }
}

fn dungeon_lords_base(
    player_count: u32,
    countryside_tile_count: u32,
    core_tile_count: u32,
    map_shape: MapShape,
    starting_tile: TileId,
) -> ScenarioConfig {
    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count: 1,
        map_shape,
        day_rounds: 3,
        night_rounds: 2,
        total_rounds: 5,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count,
        max_players: player_count,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: true,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![],
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        megapolis: None,
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: true,
        fixed_city_tiles: vec![TileId::Core6BlueCity],
        preserve_site_tiles: Some(SiteType::Dungeon),
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        required_core_tiles: vec![TileId::Core1],
        secret_dungeons_enabled: true,
        forbid_conquered_dungeon_reentry: true,
        underground_travel_enabled: true,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: Some(starting_tile),
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::None,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::AllDungeonsConqueredAndMapRevealed,
        scoring_config: Some(dungeon_lords_scoring()),
    }
}

/// Dungeon Lords — 2-player competitive scenario.
pub fn dungeon_lords_2p() -> ScenarioConfig {
    dungeon_lords_base(2, 8, 1, MapShape::Wedge, TileId::StartingA)
}

/// Dungeon Lords — 3-player competitive scenario.
pub fn dungeon_lords_3p() -> ScenarioConfig {
    dungeon_lords_base(3, 9, 2, MapShape::Wedge, TileId::StartingA)
}

/// Dungeon Lords — 4-player competitive scenario.
pub fn dungeon_lords_4p() -> ScenarioConfig {
    dungeon_lords_base(4, 11, 3, MapShape::Open4, TileId::StartingB)
}

/// Resolved difficulty parameters for Volkare's Return (#506) and Blitz Variant (#507).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolkareReturnDifficultyParams {
    pub city_level: u32,
    pub volkare_level: u32,
    pub volkare_deck_wounds: u32,
    pub indecisive_unit_count: u32,
    pub scoring: VolkareModuleConfig,
}

/// Canonical 3×3 × 1p..4p difficulty table for Volkare's Return (#506 Epic and #507 Blitz).
///
/// Clamps `player_count` to `1..=4` so lookup indices stay in bounds.
pub fn volkare_return_difficulty_params_for_variant(
    player_count: usize,
    difficulty: VolkareDifficultyConfig,
    is_blitz: bool,
) -> VolkareReturnDifficultyParams {
    let idx = player_count.clamp(1, 4) - 1;
    let (city_level, volkare_level, base_bonus) = if is_blitz {
        match difficulty.combat_level {
            VolkareCombatLevel::Daring => ([3, 4, 5, 6][idx], [4, 8, 12, 16][idx], 30),
            VolkareCombatLevel::Heroic => ([4, 6, 8, 10][idx], [6, 12, 18, 26][idx], 40),
            VolkareCombatLevel::Legendary => ([5, 8, 11, 14][idx], [8, 16, 24, 32][idx], 50),
        }
    } else {
        match difficulty.combat_level {
            VolkareCombatLevel::Daring => ([4, 6, 8, 10][idx], [5, 10, 15, 20][idx], 30),
            VolkareCombatLevel::Heroic => ([6, 9, 12, 16][idx], [8, 16, 24, 32][idx], 40),
            VolkareCombatLevel::Legendary => ([10, 14, 18, 22][idx], [12, 24, 36, 48][idx], 50),
        }
    };
    let (volkare_deck_wounds, indecisive_unit_count, race_multiplier) = match difficulty.race_level {
        VolkareRaceLevel::Fair => (if is_blitz { 16 } else { 18 }, [1, 2, 3, 4][idx], 1.0),
        VolkareRaceLevel::Tight => (if is_blitz { 13 } else { 15 }, [2, 3, 4, 5][idx], 1.5),
        VolkareRaceLevel::Thrilling => (if is_blitz { 10 } else { 12 }, [3, 4, 5, 6][idx], 2.0),
    };
    VolkareReturnDifficultyParams {
        city_level,
        volkare_level,
        volkare_deck_wounds,
        indecisive_unit_count,
        scoring: VolkareModuleConfig {
            base_bonus,
            points_per_card: 2,
            race_multiplier,
        },
    }
}

/// Canonical 3×3 × 1p..4p difficulty table for Volkare's Return Epic (#506).
pub fn volkare_return_difficulty_params(
    player_count: usize,
    difficulty: VolkareDifficultyConfig,
) -> VolkareReturnDifficultyParams {
    volkare_return_difficulty_params_for_variant(player_count, difficulty, false)
}

/// Canonical 3×3 × 1p..4p difficulty table for Volkare's Return Blitz (#507).
pub fn volkare_return_blitz_difficulty_params(
    player_count: usize,
    difficulty: VolkareDifficultyConfig,
) -> VolkareReturnDifficultyParams {
    volkare_return_difficulty_params_for_variant(player_count, difficulty, true)
}

/// Apply a `VolkareDifficultyConfig` to a Volkare's Return (Epic or Blitz) `ScenarioConfig`,
/// updating `default_city_level`, `volkare_return`, and the `ScoringModuleConfig::Volkare` module.
///
/// Dispatches Epic vs. Blitz tables using `existing.is_blitz` and preserves existing
/// `directions`, `retreat_wounds_by_round`, and `allow_city_plunder_and_fend_off`.
pub fn apply_volkare_difficulty(
    config: &mut ScenarioConfig,
    player_count: usize,
    difficulty: VolkareDifficultyConfig,
) {
    let (directions, retreat_wounds_by_round, allow_city_plunder_and_fend_off, is_blitz) = config
        .volkare_return
        .as_ref()
        .map(|existing| {
            (
                existing.directions,
                existing.retreat_wounds_by_round,
                existing.allow_city_plunder_and_fend_off,
                existing.is_blitz,
            )
        })
        .unwrap_or((VOLKARE_RETURN_DIRECTIONS, [2, 3, 4], true, false));
    let params = volkare_return_difficulty_params_for_variant(player_count, difficulty, is_blitz);
    config.default_city_level = params.city_level;
    config.volkare_return = Some(VolkareReturnConfig {
        difficulty,
        volkare_level: params.volkare_level,
        volkare_deck_wounds: params.volkare_deck_wounds,
        indecisive_unit_count: params.indecisive_unit_count,
        directions,
        retreat_wounds_by_round,
        allow_city_plunder_and_fend_off,
        is_blitz,
    });
    if let Some(ref mut scoring) = config.scoring_config {
        if let Some(module) = scoring
            .modules
            .iter_mut()
            .find_map(|m| match m {
                ScoringModuleConfig::Volkare(v) => Some(v),
                _ => None,
            })
        {
            *module = params.scoring;
        } else {
            scoring.modules.push(ScoringModuleConfig::Volkare(params.scoring));
        }
    }
}

fn volkares_return_base(player_count: usize, is_blitz: bool) -> ScenarioConfig {
    let idx = player_count - 1;
    let (countryside_tile_count, core_tile_count, half_rounds, starting_fame, starting_reputation, fame_per_level_crossed, extra_slots) =
        if is_blitz {
            ([5, 6, 8, 10][idx], [1, 1, 2, 3][idx], 2, 1, 2, 1, 2)
        } else {
            ([7, 8, 10, 12][idx], [1, 2, 3, 4][idx], 3, 0, 0, 0, 1)
        };
    let tactic_removal_mode = if player_count == 1 {
        TacticRemovalMode::AllUsed
    } else {
        TacticRemovalMode::None
    };
    let difficulty = VolkareDifficultyConfig::default();
    let params = volkare_return_difficulty_params_for_variant(player_count, difficulty, is_blitz);

    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count: 1,
        map_shape: MapShape::Open4,
        day_rounds: half_rounds,
        night_rounds: half_rounds,
        total_rounds: half_rounds * 2,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count as u32,
        max_players: player_count as u32,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame,
        starting_reputation,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![ExpansionId::LostLegion],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: params.city_level,
        megapolis: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        fame_per_level_crossed,
        extra_source_dice: extra_slots,
        extra_unit_offer_slots: extra_slots,
        city_levels: vec![],
        remove_competitive_spells: true,
        remove_interactive_skills: false,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: Some(TileId::StartingB),
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: Some(VolkareReturnConfig {
            difficulty,
            volkare_level: params.volkare_level,
            volkare_deck_wounds: params.volkare_deck_wounds,
            indecisive_unit_count: params.indecisive_unit_count,
            directions: VOLKARE_RETURN_DIRECTIONS,
            retreat_wounds_by_round: [2, 3, 4],
            allow_city_plunder_and_fend_off: true,
            is_blitz,
        }),
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::VolkareDefeated,
        scoring_config: Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::LowestFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::CoopBestOnly,
                overrides: BTreeMap::new(),
            },
            modules: vec![
                ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                    objectives: vec![ObjectiveConfig {
                        id: OBJECTIVE_CITIES_CONQUERED.to_string(),
                        description: "City conquered".to_string(),
                        points_each: 20,
                        all_completed_bonus: None,
                        every_player_participated_bonus: None,
                        every_player_completed_all_bonus: None,
                    }],
                    all_objectives_completed_bonus: None,
                }),
                ScoringModuleConfig::Volkare(params.scoring),
            ],
        }),
    }
}

/// Volkare's Return — 1-player solo scenario (Lost Legion).
pub fn volkares_return_1p() -> ScenarioConfig {
    volkares_return_base(1, false)
}

/// Volkare's Return — 2-player cooperative scenario (Lost Legion).
pub fn volkares_return_2p() -> ScenarioConfig {
    volkares_return_base(2, false)
}

/// Volkare's Return — 3-player cooperative scenario (Lost Legion).
pub fn volkares_return_3p() -> ScenarioConfig {
    volkares_return_base(3, false)
}

/// Volkare's Return — 4-player cooperative scenario (Lost Legion).
pub fn volkares_return_4p() -> ScenarioConfig {
    volkares_return_base(4, false)
}

/// Volkare's Return (Blitz) — 1-player solo scenario (Lost Legion).
pub fn volkares_return_blitz_1p() -> ScenarioConfig {
    volkares_return_base(1, true)
}

/// Volkare's Return (Blitz) — 2-player cooperative scenario (Lost Legion).
pub fn volkares_return_blitz_2p() -> ScenarioConfig {
    volkares_return_base(2, true)
}

/// Volkare's Return (Blitz) — 3-player cooperative scenario (Lost Legion).
pub fn volkares_return_blitz_3p() -> ScenarioConfig {
    volkares_return_base(3, true)
}

/// Volkare's Return (Blitz) — 4-player cooperative scenario (Lost Legion).
pub fn volkares_return_blitz_4p() -> ScenarioConfig {
    volkares_return_base(4, true)
}

/// Resolved difficulty parameters for Volkare's Quest (#508).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolkareQuestDifficultyParams {
    pub city_level: u32,
    pub volkare_level: u32,
    pub volkare_deck_wounds: u32,
    pub fearful_unit_count: u32,
    pub scoring: VolkareModuleConfig,
}

/// Canonical 3×3 × 1p..4p difficulty table for Volkare's Quest (#508).
///
/// Verified against official Lost Legion Rulebook pp. 15–16 and Scenario Card 335/377.
/// Clamps `player_count` to `1..=4` so lookup indices stay in bounds.
pub fn volkare_quest_difficulty_params(
    player_count: usize,
    difficulty: VolkareDifficultyConfig,
) -> VolkareQuestDifficultyParams {
    let idx = player_count.clamp(1, 4) - 1;
    let (city_level, volkare_level, base_bonus) = match difficulty.combat_level {
        VolkareCombatLevel::Daring => ([3, 4, 4, 5][idx], [8, 14, 20, 26][idx], 30),
        VolkareCombatLevel::Heroic => ([4, 4, 5, 5][idx], [10, 18, 26, 34][idx], 40),
        VolkareCombatLevel::Legendary => ([4, 5, 5, 6][idx], [14, 26, 38, 50][idx], 50),
    };
    let (volkare_deck_wounds, fearful_unit_count, race_multiplier) = match difficulty.race_level {
        VolkareRaceLevel::Fair => (20, [1, 2, 3, 4][idx], 1.0),
        VolkareRaceLevel::Tight => (16, [2, 3, 4, 5][idx], 1.5),
        VolkareRaceLevel::Thrilling => (12, [3, 4, 5, 6][idx], 2.0),
    };
    VolkareQuestDifficultyParams {
        city_level,
        volkare_level,
        volkare_deck_wounds,
        fearful_unit_count,
        scoring: VolkareModuleConfig {
            base_bonus,
            points_per_card: 2,
            race_multiplier,
        },
    }
}

/// Apply a `VolkareDifficultyConfig` to a Volkare's Quest `ScenarioConfig`,
/// updating `default_city_level`, `volkare_quest`, and the `ScoringModuleConfig::Volkare` module.
pub fn apply_volkare_quest_difficulty(
    config: &mut ScenarioConfig,
    player_count: usize,
    difficulty: VolkareDifficultyConfig,
) {
    let params = volkare_quest_difficulty_params(player_count, difficulty);
    config.default_city_level = params.city_level;
    config.volkare_quest = Some(VolkareQuestConfig {
        difficulty,
        volkare_level: params.volkare_level,
        volkare_deck_wounds: params.volkare_deck_wounds,
        fearful_unit_count: params.fearful_unit_count,
        directions: VOLKARE_QUEST_DIRECTIONS,
        retreat_wounds_by_round: [2, 3, 4],
    });
    if let Some(ref mut scoring) = config.scoring_config {
        if let Some(module) = scoring
            .modules
            .iter_mut()
            .find_map(|m| match m {
                ScoringModuleConfig::Volkare(v) => Some(v),
                _ => None,
            })
        {
            *module = params.scoring;
        } else {
            scoring.modules.push(ScoringModuleConfig::Volkare(params.scoring));
        }
    }
}

/// Predefined Chiral-A tile layout for Volkare's Quest (`player_count` clamped to `1..=4`).
///
/// Excludes `StartingB` at `(0, 0)` (placed by `place_starting_tile`). Includes
/// `CoreVolkare` at `VOLKARE_QUEST_CAMP_COORD` `(15, -10)` and the 3 revealed
/// Countryside tiles adjacent to the Portal.
pub fn volkare_quest_layout(player_count: usize) -> Vec<PredefinedSlotSpec> {
    let slot = |q: i32, r: i32, tier: PredefinedTileTier, revealed_at_setup: bool| {
        PredefinedSlotSpec {
            coord: HexCoord::new(q, r),
            tier,
            revealed_at_setup,
        }
    };
    let mut layout = vec![
        // 3 revealed Countryside tiles adjacent to StartingB (0, 0)
        slot(1, -3, PredefinedTileTier::Countryside, true),
        slot(3, -2, PredefinedTileTier::Countryside, true),
        slot(2, 1, PredefinedTileTier::Countryside, true),
        // Revealed Volkare's Camp at (row=10, col=0)
        slot(
            VOLKARE_QUEST_CAMP_COORD.q,
            VOLKARE_QUEST_CAMP_COORD.r,
            PredefinedTileTier::Core,
            true,
        ),
        // Common face-down Countryside slots (cols -1..=1)
        slot(4, -5, PredefinedTileTier::Countryside, false),
        slot(7, -7, PredefinedTileTier::Countryside, false),
        slot(6, -4, PredefinedTileTier::Countryside, false),
        slot(5, -1, PredefinedTileTier::Countryside, false),
        slot(8, -3, PredefinedTileTier::Countryside, false),
        // Common face-down CoreAny slots (cols -1..=1)
        slot(13, -11, PredefinedTileTier::Core, false),
        slot(12, -8, PredefinedTileTier::Core, false),
        slot(10, -9, PredefinedTileTier::Core, false),
        slot(14, -7, PredefinedTileTier::Core, false),
        slot(11, -5, PredefinedTileTier::Core, false),
    ];
    // (row=6, col=0) = (9, -6): CoreAny in 1p, Countryside in 2p-4p.
    let row6_col0_tier = if player_count <= 1 {
        PredefinedTileTier::Core
    } else {
        PredefinedTileTier::Countryside
    };
    layout.push(slot(9, -6, row6_col0_tier, false));

    if player_count >= 3 {
        // col = +2 extension
        layout.push(slot(4, 2, PredefinedTileTier::Countryside, false));
        layout.push(slot(7, 0, PredefinedTileTier::Countryside, false));
        layout.push(slot(13, -4, PredefinedTileTier::Core, false));
        // (row=6, col=2) = (10, -2): CoreAny in 3p, Countryside in 4p.
        let row6_col2_tier = if player_count == 3 {
            PredefinedTileTier::Core
        } else {
            PredefinedTileTier::Countryside
        };
        layout.push(slot(10, -2, row6_col2_tier, false));
    }
    layout
}

fn volkares_quest_base(player_count: usize) -> ScenarioConfig {
    let idx = player_count - 1;
    let countryside_tile_count = [8, 9, 11, 12][idx];
    let core_tile_count = [4, 3, 4, 3][idx];
    let city_tile_count = [2, 2, 3, 3][idx];
    let tactic_removal_mode = if player_count == 1 {
        TacticRemovalMode::AllUsed
    } else {
        TacticRemovalMode::None
    };
    let difficulty = VolkareDifficultyConfig {
        combat_level: VolkareCombatLevel::Heroic,
        race_level: VolkareRaceLevel::Tight,
    };
    let params = volkare_quest_difficulty_params(player_count, difficulty);

    let mut config = ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count,
        map_shape: MapShape::Predefined,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count as u32,
        max_players: player_count as u32,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![ExpansionId::LostLegion],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: params.city_level,
        megapolis: None,
        fame_per_level_crossed: 0,
        extra_source_dice: 1,
        extra_unit_offer_slots: 1,
        city_levels: vec![],
        remove_competitive_spells: true,
        remove_interactive_skills: true,
        friendly_mana: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: false,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        auction_heroes: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels: BTreeMap::new(),
        starting_tile: Some(TileId::StartingB),
        predefined_layout: volkare_quest_layout(player_count),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        volkare_quest: None,
        countryside_glade_tile_count: None,
        required_city_tiles: Vec::new(),
        faction_tile_rules: FactionTileRules::None,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        tactic_removal_mode,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::VolkareDefeated,
        scoring_config: Some(ScenarioScoringConfig {
            base_score_mode: BaseScoreMode::LowestFame,
            achievements: AchievementsConfig {
                enabled: true,
                mode: AchievementMode::CoopBestOnly,
                overrides: BTreeMap::new(),
            },
            modules: vec![
                ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                    objectives: vec![ObjectiveConfig {
                        id: OBJECTIVE_CITIES_CONQUERED.to_string(),
                        description: "City conquered".to_string(),
                        points_each: 5,
                        all_completed_bonus: None,
                        every_player_participated_bonus: None,
                        every_player_completed_all_bonus: None,
                    }],
                    all_objectives_completed_bonus: None,
                }),
                ScoringModuleConfig::Volkare(params.scoring),
            ],
        }),
    };
    apply_volkare_quest_difficulty(&mut config, player_count, difficulty);
    config
}

/// Volkare's Quest — 1-player solo scenario (Lost Legion).
pub fn volkares_quest_1p() -> ScenarioConfig {
    volkares_quest_base(1)
}

/// Volkare's Quest — 2-player cooperative scenario (Lost Legion).
pub fn volkares_quest_2p() -> ScenarioConfig {
    volkares_quest_base(2)
}

/// Volkare's Quest — 3-player cooperative scenario (Lost Legion).
pub fn volkares_quest_3p() -> ScenarioConfig {
    volkares_quest_base(3)
}

/// Volkare's Quest — 4-player cooperative scenario (Lost Legion).
pub fn volkares_quest_4p() -> ScenarioConfig {
    volkares_quest_base(4)
}


// =============================================================================
// Life and Death (Shades of Tezla)
// =============================================================================

fn life_and_death_competitive_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::Faction(FactionModuleConfig {
                faction_name: FACTION_ELEMENTALIST_SCORING_ID.to_string(),
                title_name: TITLE_ELEMENTALIST_GREATEST_ENEMY.to_string(),
                title_bonus: 5,
                title_tied_bonus: 2,
            }),
            ScoringModuleConfig::Faction(FactionModuleConfig {
                faction_name: FACTION_DARK_CRUSADERS_SCORING_ID.to_string(),
                title_name: TITLE_DARK_CRUSADERS_GREATEST_ENEMY.to_string(),
                title_bonus: 5,
                title_tied_bonus: 2,
            }),
        ],
    }
}

fn life_and_death_coop_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::LowestFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::CoopBestOnly,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                objectives: vec![ObjectiveConfig {
                    id: OBJECTIVE_FACTION_LEADERS_DEFEATED.to_string(),
                    description: "Avatars of Tezla defeated".to_string(),
                    points_each: 10,
                    all_completed_bonus: Some(15),
                    every_player_participated_bonus: Some(10),
                    every_player_completed_all_bonus: Some(10),
                }],
                all_objectives_completed_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

fn life_and_death_solo_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Solo,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                objectives: vec![ObjectiveConfig {
                    id: OBJECTIVE_FACTION_LEADERS_DEFEATED.to_string(),
                    description: "Avatars of Tezla defeated".to_string(),
                    points_each: 10,
                    all_completed_bonus: Some(15),
                    every_player_participated_bonus: None,
                    every_player_completed_all_bonus: None,
                }],
                all_objectives_completed_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

fn life_and_death_base(
    player_count: u32,
    countryside_tile_count: u32,
    glade_count: u32,
    core_tile_count: u32,
    map_shape: MapShape,
    leader_level: u8,
) -> ScenarioConfig {
    let mut initial_faction_leader_levels = BTreeMap::new();
    initial_faction_leader_levels.insert(Faction::Elementalist, leader_level);
    initial_faction_leader_levels.insert(Faction::DarkCrusaders, leader_level);
    ScenarioConfig {
        countryside_tile_count,
        core_tile_count,
        city_tile_count: 3,
        map_shape,
        day_rounds: 3,
        night_rounds: 3,
        total_rounds: 6,
        day_night_sequence: DayNightSequence::Standard,
        min_players: player_count,
        max_players: player_count,
        starting_level: 1,
        higher_level_draft: false,
        action_upgrades_enabled: false,
        higher_level_influence_per_level: DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
        starting_fame: 0,
        starting_reputation: 0,
        skills_enabled: true,
        elite_units_enabled: true,
        guarantee_village_unit_in_offer: false,
        pvp_enabled: false,
        interactive_combat_enabled: false,
        spells_available: true,
        advanced_actions_available: true,
        enabled_expansions: vec![ExpansionId::ShadesOfTezla],
        destroyed_cities: false,
        fame_per_city_tile_explored: 0,
        fame_per_tile_explored: 0,
        cities_can_be_entered: true,
        default_city_level: 1,
        fame_per_level_crossed: 0,
        extra_source_dice: 0,
        extra_unit_offer_slots: 0,
        city_levels: vec![],
        remove_competitive_spells: false,
        remove_interactive_skills: false,
        mines_require_liberation: false,
        cities_friendly_no_leader: false,
        fixed_city_tiles: vec![],
        required_core_tiles: vec![],
        secret_dungeons_enabled: false,
        forbid_conquered_dungeon_reentry: false,
        underground_travel_enabled: false,
        volkare_camp_tile: VolkareCampTileMode::Excluded,
        sort_enemies_by_faction: true,
        just_fame_variant: false,
        random_cities: false,
        ambush_variant: false,
        random_tile_orientation: false,
        pursuit_variant: false,
        rampage_variant: RampageVariant::None,
        control_over_offers: false,
        auction_heroes: false,
        friendly_mana: false,
        allows_concede: false,
        preserve_site_tiles: None,
        use_all_available_tiles: false,
        glade_activation_enabled: false,
        glade_token_limit: None,
        incantation_enabled: false,
        epic_third_night_pair_incantation: false,
        teams_enabled: false,
        initial_overlays: Vec::new(),
        liberation_rules: Vec::new(),
        initial_faction_leader_levels,
        starting_tile: None,
        predefined_layout: Vec::new(),
        predefined_countryside_tiles: Vec::new(),
        predefined_core_tiles: Vec::new(),
        reveal_all_tiles_at_setup: false,
        remove_level_4_units: false,
        elite_unlock_round: None,
        no_rep_loss_for_keeps_and_towers: false,
        mage_tower_no_conquest_spell: false,
        mage_towers_are_ownable: false,
        mage_tower_turn_start_mana: false,
        cross_recruit_keep_village_and_tower_monastery: false,
        scale_owned_site_garrison_by_round: false,
        volkare_return: None,
        variants: mk_types::state::CompetitiveVariantsConfig::default(),
        megapolis: None,
        volkare_quest: None,
        countryside_glade_tile_count: Some(glade_count),
        required_city_tiles: vec![TileId::Core5GreenCity, TileId::Core8RedCity],
        faction_tile_rules: FactionTileRules::LifeAndDeath,
        explore_cost_multiplier: 1,
        allow_influence_for_explore: false,
        ambush_non_setup_rampaging: false,
        free_explore_on_elementalist_defeat: false,
        draft_at_start: false,
        tactic_removal_mode: TacticRemovalMode::None,
        dummy_tactic_order: DummyTacticOrder::None,
        end_trigger: ScenarioEndTrigger::FactionLeadersDefeated,
        scoring_config: None,
    }
}

fn life_and_death_competitive(
    player_count: u32,
    countryside: u32,
    glades: u32,
    core: u32,
    map_shape: MapShape,
    tactic_removal_mode: TacticRemovalMode,
) -> ScenarioConfig {
    let mut cfg = life_and_death_base(
        player_count,
        countryside,
        glades,
        core,
        map_shape,
        (player_count + 2) as u8,
    );
    cfg.pvp_enabled = true;
    cfg.allows_concede = player_count == 2;
    cfg.tactic_removal_mode = tactic_removal_mode;
    cfg.scoring_config = Some(life_and_death_competitive_scoring());
    cfg
}

/// Life and Death — 2-player competitive scenario.
pub fn life_and_death_competitive_2p() -> ScenarioConfig {
    life_and_death_competitive(2, 7, 3, 1, MapShape::Wedge, TacticRemovalMode::RemoveTwo)
}

/// Life and Death — 3-player competitive scenario.
pub fn life_and_death_competitive_3p() -> ScenarioConfig {
    life_and_death_competitive(3, 9, 4, 2, MapShape::Wedge, TacticRemovalMode::RemoveOne)
}

/// Life and Death — 4-player competitive scenario.
pub fn life_and_death_competitive_4p() -> ScenarioConfig {
    life_and_death_competitive(4, 11, 5, 3, MapShape::Open4, TacticRemovalMode::None)
}

fn life_and_death_coop(
    player_count: u32,
    countryside: u32,
    glades: u32,
    core: u32,
) -> ScenarioConfig {
    let mut cfg = life_and_death_base(
        player_count,
        countryside,
        glades,
        core,
        MapShape::Open5,
        (2 * player_count + 4) as u8,
    );
    cfg.dummy_tactic_order = DummyTacticOrder::BeforeHumans;
    cfg.tactic_removal_mode = TacticRemovalMode::VoteOne;
    cfg.remove_competitive_spells = true;
    cfg.scoring_config = Some(life_and_death_coop_scoring());
    cfg
}

/// Life and Death — 2-player cooperative scenario.
pub fn life_and_death_coop_2p() -> ScenarioConfig {
    life_and_death_coop(2, 7, 3, 2)
}

/// Life and Death — 3-player cooperative scenario.
pub fn life_and_death_coop_3p() -> ScenarioConfig {
    life_and_death_coop(3, 9, 4, 3)
}

/// Life and Death — 4-player cooperative scenario.
pub fn life_and_death_coop_4p() -> ScenarioConfig {
    life_and_death_coop(4, 11, 5, 4)
}

/// Life and Death — solo scenario.
pub fn life_and_death_solo() -> ScenarioConfig {
    let mut cfg = life_and_death_base(1, 6, 3, 2, MapShape::Wedge, 6);
    cfg.dummy_tactic_order = DummyTacticOrder::AfterHumans;
    cfg.tactic_removal_mode = TacticRemovalMode::AllUsed;
    cfg.remove_competitive_spells = true;
    cfg.scoring_config = Some(life_and_death_solo_scoring());
    cfg
}

// =============================================================================
// Shades of Tezla — Realm of the Dead (Competitive, Cooperative, Solo)
// =============================================================================

fn realm_of_the_dead_comp_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::Faction(FactionModuleConfig {
            faction_name: FACTION_DARK_CRUSADERS_SCORING_ID.to_string(),
            title_name: TITLE_GREATEST_ENEMY.to_string(),
            title_bonus: 5,
            title_tied_bonus: 2,
        })],
    }
}

fn realm_of_the_dead_objective_scoring(
    base_score_mode: BaseScoreMode,
    achievement_mode: AchievementMode,
    every_player_participated_bonus: Option<i32>,
) -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode,
        achievements: AchievementsConfig {
            enabled: true,
            mode: achievement_mode,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                objectives: vec![
                    ObjectiveConfig {
                        id: OBJECTIVE_GRAVEYARDS_SEALED.to_string(),
                        description: "Graveyards sealed".to_string(),
                        points_each: 5,
                        all_completed_bonus: None,
                        every_player_participated_bonus: None,
                        every_player_completed_all_bonus: None,
                    },
                    ObjectiveConfig {
                        id: OBJECTIVE_FACTION_LEADERS_DEFEATED.to_string(),
                        description: "Necromancer defeated".to_string(),
                        points_each: 10,
                        all_completed_bonus: None,
                        every_player_participated_bonus,
                        every_player_completed_all_bonus: None,
                    },
                ],
                all_objectives_completed_bonus: Some(10),
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

fn realm_of_the_dead_base(
    player_count: u32,
    countryside_tile_count: u32,
    glade_count: u32,
    core_tile_count: u32,
    map_shape: MapShape,
    leader_level: u8,
) -> ScenarioConfig {
    let mut cfg = life_and_death_base(
        player_count,
        countryside_tile_count,
        glade_count,
        core_tile_count,
        map_shape,
        leader_level,
    );
    cfg.initial_faction_leader_levels.clear();
    cfg.initial_faction_leader_levels
        .insert(Faction::DarkCrusaders, leader_level);
    cfg.city_tile_count = 2;
    cfg.required_city_tiles = vec![TileId::Core6BlueCity, TileId::Core5GreenCity];
    cfg.faction_tile_rules = FactionTileRules::RealmOfTheDead;
    cfg.day_rounds = 2;
    cfg.night_rounds = 2;
    cfg.total_rounds = 4;
    cfg.starting_fame = 1;
    cfg.fame_per_level_crossed = 1;
    cfg.starting_reputation = 2;
    cfg.extra_source_dice = 1;
    cfg.extra_unit_offer_slots = 1;
    cfg.pursuit_variant = true;
    cfg.end_trigger = ScenarioEndTrigger::GraveyardsSealedAndLeaderDefeated;
    cfg
}

fn realm_of_the_dead_comp(
    player_count: u32,
    countryside: u32,
    glades: u32,
    core: u32,
    map_shape: MapShape,
    tactic_removal_mode: TacticRemovalMode,
) -> ScenarioConfig {
    let mut cfg = realm_of_the_dead_base(
        player_count,
        countryside,
        glades,
        core,
        map_shape,
        (player_count + 3) as u8,
    );
    cfg.pvp_enabled = true;
    cfg.allows_concede = player_count == 2;
    cfg.tactic_removal_mode = tactic_removal_mode;
    cfg.scoring_config = Some(realm_of_the_dead_comp_scoring());
    cfg
}

/// Realm of the Dead — 2-player competitive scenario.
pub fn realm_of_the_dead_comp_2p() -> ScenarioConfig {
    realm_of_the_dead_comp(2, 5, 2, 2, MapShape::Wedge, TacticRemovalMode::RemoveTwo)
}

/// Realm of the Dead — 3-player competitive scenario.
pub fn realm_of_the_dead_comp_3p() -> ScenarioConfig {
    realm_of_the_dead_comp(3, 7, 3, 3, MapShape::Wedge, TacticRemovalMode::RemoveOne)
}

/// Realm of the Dead — 4-player competitive scenario.
pub fn realm_of_the_dead_comp_4p() -> ScenarioConfig {
    realm_of_the_dead_comp(4, 9, 4, 4, MapShape::Open4, TacticRemovalMode::None)
}

fn realm_of_the_dead_coop(
    player_count: u32,
    countryside: u32,
    glades: u32,
    core: u32,
) -> ScenarioConfig {
    let mut cfg = realm_of_the_dead_base(
        player_count,
        countryside,
        glades,
        core,
        MapShape::Open5,
        (2 * player_count + 4) as u8,
    );
    cfg.dummy_tactic_order = DummyTacticOrder::BeforeHumans;
    cfg.tactic_removal_mode = TacticRemovalMode::VoteOne;
    cfg.remove_competitive_spells = true;
    cfg.scoring_config = Some(realm_of_the_dead_objective_scoring(
        BaseScoreMode::LowestFame,
        AchievementMode::CoopBestOnly,
        Some(20),
    ));
    cfg
}

/// Realm of the Dead — 2-player cooperative scenario.
pub fn realm_of_the_dead_coop_2p() -> ScenarioConfig {
    realm_of_the_dead_coop(2, 6, 3, 2)
}

/// Realm of the Dead — 3-player cooperative scenario.
pub fn realm_of_the_dead_coop_3p() -> ScenarioConfig {
    realm_of_the_dead_coop(3, 8, 4, 3)
}

/// Realm of the Dead — 4-player cooperative scenario.
pub fn realm_of_the_dead_coop_4p() -> ScenarioConfig {
    realm_of_the_dead_coop(4, 10, 5, 4)
}

/// Realm of the Dead — solo scenario.
pub fn realm_of_the_dead_solo() -> ScenarioConfig {
    let mut cfg = realm_of_the_dead_base(1, 5, 2, 1, MapShape::Wedge, 4);
    cfg.dummy_tactic_order = DummyTacticOrder::AfterHumans;
    cfg.tactic_removal_mode = TacticRemovalMode::AllUsed;
    cfg.remove_competitive_spells = true;
    cfg.scoring_config = Some(realm_of_the_dead_objective_scoring(
        BaseScoreMode::IndividualFame,
        AchievementMode::Solo,
        None,
    ));
    cfg
}

// =============================================================================
// Shades of Tezla — The Hidden Valley (Competitive, Cooperative, Solo)
// =============================================================================

fn hidden_valley_comp_scoring() -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode: BaseScoreMode::IndividualFame,
        achievements: AchievementsConfig {
            enabled: true,
            mode: AchievementMode::Competitive,
            overrides: BTreeMap::new(),
        },
        modules: vec![ScoringModuleConfig::Faction(FactionModuleConfig {
            faction_name: FACTION_ELEMENTALIST_SCORING_ID.to_string(),
            title_name: TITLE_GREATEST_ENEMY.to_string(),
            title_bonus: 5,
            title_tied_bonus: 2,
        })],
    }
}

fn hidden_valley_objective_scoring(
    base_score_mode: BaseScoreMode,
    achievement_mode: AchievementMode,
    every_player_participated_bonus: Option<i32>,
) -> ScenarioScoringConfig {
    ScenarioScoringConfig {
        base_score_mode,
        achievements: AchievementsConfig {
            enabled: true,
            mode: achievement_mode,
            overrides: BTreeMap::new(),
        },
        modules: vec![
            ScoringModuleConfig::ObjectiveCompletion(ObjectiveCompletionModuleConfig {
                objectives: vec![ObjectiveConfig {
                    id: OBJECTIVE_FACTION_LEADERS_DEFEATED.to_string(),
                    description: "High Priestess defeated".to_string(),
                    points_each: 20,
                    all_completed_bonus: None,
                    every_player_participated_bonus,
                    every_player_completed_all_bonus: None,
                }],
                all_objectives_completed_bonus: None,
            }),
            ScoringModuleConfig::TimeEfficiency(TimeEfficiencyModuleConfig {
                points_per_early_round: 30,
                points_per_dummy_card: 1,
                bonus_if_round_not_announced: 5,
            }),
        ],
    }
}

fn hidden_valley_base(
    player_count: u32,
    countryside: u32,
    core: u32,
    map_shape: MapShape,
    leader_level: u8,
) -> ScenarioConfig {
    let mut cfg = life_and_death_base(player_count, countryside, 0, core, map_shape, leader_level);
    cfg.city_tile_count = 2;
    cfg.countryside_glade_tile_count = None;
    cfg.required_city_tiles = vec![TileId::Core7WhiteCity, TileId::Core5GreenCity];
    cfg.faction_tile_rules = FactionTileRules::HiddenValley;
    cfg.initial_faction_leader_levels = BTreeMap::from([(Faction::Elementalist, leader_level)]);
    cfg.day_rounds = 2;
    cfg.night_rounds = 2;
    cfg.total_rounds = 4;
    cfg.starting_fame = 1;
    cfg.fame_per_level_crossed = 1;
    cfg.starting_reputation = 2;
    cfg.extra_source_dice = 1;
    cfg.extra_unit_offer_slots = 1;
    cfg.explore_cost_multiplier = 3;
    cfg.allow_influence_for_explore = true;
    cfg.ambush_non_setup_rampaging = true;
    cfg.free_explore_on_elementalist_defeat = true;
    cfg.end_trigger = ScenarioEndTrigger::FactionLeadersDefeated;
    cfg
}

fn hidden_valley_comp(
    player_count: u32,
    countryside: u32,
    core: u32,
    map_shape: MapShape,
    tactic_removal_mode: TacticRemovalMode,
) -> ScenarioConfig {
    let mut cfg = hidden_valley_base(
        player_count,
        countryside,
        core,
        map_shape,
        (player_count + 3) as u8,
    );
    cfg.pvp_enabled = true;
    cfg.allows_concede = player_count == 2;
    cfg.tactic_removal_mode = tactic_removal_mode;
    cfg.scoring_config = Some(hidden_valley_comp_scoring());
    cfg
}

/// The Hidden Valley — 2-player competitive scenario.
pub fn hidden_valley_comp_2p() -> ScenarioConfig {
    hidden_valley_comp(2, 5, 2, MapShape::Wedge, TacticRemovalMode::RemoveTwo)
}

/// The Hidden Valley — 3-player competitive scenario.
pub fn hidden_valley_comp_3p() -> ScenarioConfig {
    hidden_valley_comp(3, 7, 3, MapShape::Wedge, TacticRemovalMode::RemoveOne)
}

/// The Hidden Valley — 4-player competitive scenario.
pub fn hidden_valley_comp_4p() -> ScenarioConfig {
    hidden_valley_comp(4, 9, 4, MapShape::Open4, TacticRemovalMode::None)
}

fn hidden_valley_coop(player_count: u32, countryside: u32, core: u32) -> ScenarioConfig {
    let mut cfg = hidden_valley_base(
        player_count,
        countryside,
        core,
        MapShape::Open5,
        (2 * player_count + 4) as u8,
    );
    cfg.dummy_tactic_order = DummyTacticOrder::BeforeHumans;
    cfg.tactic_removal_mode = TacticRemovalMode::VoteOne;
    cfg.remove_competitive_spells = true;
    cfg.scoring_config = Some(hidden_valley_objective_scoring(
        BaseScoreMode::LowestFame,
        AchievementMode::CoopBestOnly,
        Some(20),
    ));
    cfg
}

/// The Hidden Valley — 2-player cooperative scenario.
pub fn hidden_valley_coop_2p() -> ScenarioConfig {
    hidden_valley_coop(2, 6, 2)
}

/// The Hidden Valley — 3-player cooperative scenario.
pub fn hidden_valley_coop_3p() -> ScenarioConfig {
    hidden_valley_coop(3, 8, 3)
}

/// The Hidden Valley — 4-player cooperative scenario.
pub fn hidden_valley_coop_4p() -> ScenarioConfig {
    hidden_valley_coop(4, 10, 4)
}

/// The Hidden Valley — solo scenario.
pub fn hidden_valley_solo() -> ScenarioConfig {
    let mut cfg = hidden_valley_base(1, 5, 1, MapShape::Wedge, 4);
    cfg.dummy_tactic_order = DummyTacticOrder::AfterHumans;
    cfg.tactic_removal_mode = TacticRemovalMode::AllUsed;
    cfg.remove_competitive_spells = true;
    cfg.scoring_config = Some(hidden_valley_objective_scoring(
        BaseScoreMode::IndividualFame,
        AchievementMode::Solo,
        None,
    ));
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_recon_config_values() {
        let config = first_reconnaissance();
        assert_eq!(config.countryside_tile_count, 8);
        assert_eq!(config.core_tile_count, 2);
        assert_eq!(config.city_tile_count, 1);
        assert_eq!(config.map_shape, MapShape::Wedge);
        assert_eq!(config.total_rounds, 4);
        assert_eq!(config.day_rounds, 2);
        assert_eq!(config.night_rounds, 2);
        assert_eq!(config.min_players, 1);
        assert_eq!(config.max_players, 1);
        assert_eq!(config.starting_fame, 0);
        assert_eq!(config.starting_reputation, 0);
        assert!(!config.skills_enabled);
        assert!(!config.elite_units_enabled);
        assert!(config.guarantee_village_unit_in_offer);
        assert!(!config.pvp_enabled);
        assert!(config.spells_available);
        assert!(config.advanced_actions_available);
        assert!(config.enabled_expansions.is_empty());
        assert_eq!(config.fame_per_tile_explored, 1);
        assert!(!config.cities_can_be_entered);
        assert_eq!(config.default_city_level, 1);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::AllUsed);
        assert_eq!(config.dummy_tactic_order, DummyTacticOrder::AfterHumans);
        assert_eq!(config.end_trigger, ScenarioEndTrigger::CityRevealed);

        let scoring = config.scoring_config.as_ref().unwrap();
        assert_eq!(scoring.base_score_mode, BaseScoreMode::IndividualFame);
        assert!(scoring.achievements.enabled);
        assert_eq!(scoring.achievements.mode, AchievementMode::Solo);
        assert!(scoring.modules.is_empty());
    }

    #[test]
    fn first_recon_2p_config() {
        let config = first_reconnaissance_2p();
        assert_eq!(config.map_shape, MapShape::Open3);
        assert_eq!(config.min_players, 2);
        assert_eq!(config.max_players, 2);
        assert_eq!(config.total_rounds, 3);
        assert_eq!(config.dummy_tactic_order, DummyTacticOrder::None);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::RemoveTwo);

        let scoring = config
            .scoring_config
            .as_ref()
            .expect("2p First Reconnaissance must enable Standard Achievements scoring");
        assert_eq!(scoring.base_score_mode, BaseScoreMode::IndividualFame);
        assert!(scoring.achievements.enabled);
        assert_eq!(scoring.achievements.mode, AchievementMode::Competitive);
        assert!(scoring.achievements.overrides.is_empty());
        assert!(scoring.modules.is_empty());
    }

    #[test]
    fn first_recon_multiplayer_configs_enable_competitive_standard_achievements() {
        for (id, expected_players) in [
            (SCENARIO_FIRST_RECONNAISSANCE_2P, 2),
            (SCENARIO_FIRST_RECONNAISSANCE_3P, 3),
            (SCENARIO_FIRST_RECONNAISSANCE_4P, 4),
            (SCENARIO_FIRST_RECONNAISSANCE_5P, 5),
        ] {
            let config = get_scenario(id).expect("First Reconnaissance scenario must resolve");
            assert_eq!(config.min_players, expected_players, "{id}: min_players");
            assert_eq!(config.max_players, expected_players, "{id}: max_players");
            assert!(!is_cooperative_scenario(&config), "{id}: must not be classified as coop");

            let scoring = config
                .scoring_config
                .as_ref()
                .unwrap_or_else(|| panic!("{id}: scoring_config must be Some"));
            assert_eq!(scoring.base_score_mode, BaseScoreMode::IndividualFame, "{id}");
            assert!(scoring.achievements.enabled, "{id}");
            assert_eq!(scoring.achievements.mode, AchievementMode::Competitive, "{id}");
            assert!(scoring.achievements.overrides.is_empty(), "{id}");
            assert!(scoring.modules.is_empty(), "{id}");
        }
    }

    #[test]
    fn full_conquest_2p_config() {
        let config = full_conquest_2p();
        assert_eq!(config.map_shape, MapShape::Wedge);
        assert_eq!(config.countryside_tile_count, 8);
        assert_eq!(config.core_tile_count, 1);
        assert_eq!(config.city_tile_count, 2);
        assert_eq!(config.total_rounds, 6);
        assert_eq!(config.default_city_level, 4);
        assert_eq!(config.min_players, 2);
        assert_eq!(config.max_players, 2);
        assert!(config.skills_enabled);
        assert!(config.elite_units_enabled);
        assert!(config.pvp_enabled);
        assert!(config.cities_can_be_entered);
        assert_eq!(config.end_trigger, ScenarioEndTrigger::CityConquered);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::RemoveTwo);
        assert_eq!(config.dummy_tactic_order, DummyTacticOrder::None);
        let scoring = config.scoring_config.as_ref().unwrap();
        assert_eq!(scoring.achievements.mode, AchievementMode::Competitive);
        assert_eq!(scoring.modules.len(), 1);
    }

    #[test]
    fn full_conquest_3p_config() {
        let config = full_conquest_3p();
        assert_eq!(config.map_shape, MapShape::Wedge);
        assert_eq!(config.countryside_tile_count, 9);
        assert_eq!(config.core_tile_count, 2);
        assert_eq!(config.city_tile_count, 3);
        assert_eq!(config.default_city_level, 4);
        assert_eq!(config.min_players, 3);
        assert_eq!(config.max_players, 3);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::RemoveOne);
    }

    #[test]
    fn full_conquest_4p_config() {
        let config = full_conquest_4p();
        assert_eq!(config.map_shape, MapShape::Open5);
        assert_eq!(config.countryside_tile_count, 11);
        assert_eq!(config.core_tile_count, 3);
        assert_eq!(config.city_tile_count, 4);
        assert_eq!(config.default_city_level, 4);
        assert_eq!(config.min_players, 4);
        assert_eq!(config.max_players, 4);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::None);
    }

    #[test]
    fn solo_conquest_config() {
        let config = solo_conquest();
        assert_eq!(config.map_shape, MapShape::Wedge);
        assert_eq!(config.countryside_tile_count, 7);
        assert_eq!(config.core_tile_count, 2);
        assert_eq!(config.city_tile_count, 2);
        assert_eq!(config.day_rounds, 3);
        assert_eq!(config.night_rounds, 3);
        assert_eq!(config.total_rounds, 6);
        assert_eq!(config.min_players, 1);
        assert_eq!(config.max_players, 1);
        assert_eq!(config.city_levels, vec![5, 8]);
        assert!(config.cities_can_be_entered);
        assert!(config.remove_competitive_spells);
        assert!(config.remove_interactive_skills);
        assert!(!config.pvp_enabled);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::AllUsed);
        assert_eq!(config.dummy_tactic_order, DummyTacticOrder::AfterHumans);
        assert_eq!(config.end_trigger, ScenarioEndTrigger::CityConquered);
    }

    #[test]
    fn solo_conquest_scoring_modules() {
        let config = solo_conquest();
        let scoring = config.scoring_config.as_ref().unwrap();
        assert_eq!(scoring.base_score_mode, BaseScoreMode::IndividualFame);
        assert!(scoring.achievements.enabled);
        assert_eq!(scoring.achievements.mode, AchievementMode::Solo);
        assert_eq!(scoring.modules.len(), 2);
        match &scoring.modules[0] {
            ScoringModuleConfig::ObjectiveCompletion(m) => {
                assert_eq!(m.objectives.len(), 1);
                assert_eq!(m.objectives[0].id, OBJECTIVE_CITIES_CONQUERED);
                assert_eq!(m.objectives[0].points_each, 10);
                assert_eq!(m.objectives[0].all_completed_bonus, Some(15));
            }
            other => panic!("expected ObjectiveCompletion, got {other:?}"),
        }
        match &scoring.modules[1] {
            ScoringModuleConfig::TimeEfficiency(m) => {
                assert_eq!(m.points_per_early_round, 30);
                assert_eq!(m.points_per_dummy_card, 1);
                assert_eq!(m.bonus_if_round_not_announced, 5);
            }
            other => panic!("expected TimeEfficiency, got {other:?}"),
        }
    }

    #[test]
    fn existing_scenarios_keep_default_solo_conquest_fields() {
        for id in [
            SCENARIO_FIRST_RECONNAISSANCE,
            SCENARIO_FULL_CONQUEST_2P,
            SCENARIO_BLITZ_CONQUEST_3P,
        ] {
            let config = get_scenario(id).unwrap();
            assert!(config.city_levels.is_empty(), "{id}: city_levels should be empty");
            assert!(!config.remove_competitive_spells, "{id}");
            assert!(!config.remove_interactive_skills, "{id}");
            assert!(!config.just_fame_variant, "{id}");
        }
        for &id in ALL_SCENARIO_IDS {
            let config = get_scenario(id).unwrap();
            assert!(!config.just_fame_variant, "{id}: just_fame_variant should default false");
            assert!(!config.random_cities, "{id}: random_cities should default false");
            assert!(!config.ambush_variant, "{id}: ambush_variant should default false");
            assert!(
                !config.random_tile_orientation,
                "{id}: random_tile_orientation should default false"
            );
            let expected_pursuit = config.faction_tile_rules == FactionTileRules::RealmOfTheDead;
            assert_eq!(
                config.pursuit_variant, expected_pursuit,
                "{id}: pursuit_variant mismatch (expected {expected_pursuit})"
            );
            assert_eq!(
                config.rampage_variant,
                RampageVariant::None,
                "{id}: rampage_variant should default to None"
            );
            let is_hv = config.faction_tile_rules == FactionTileRules::HiddenValley;
            assert_eq!(
                config.explore_cost_multiplier,
                if is_hv { 3 } else { 1 },
                "{id}: explore_cost_multiplier mismatch"
            );
            assert_eq!(config.allow_influence_for_explore, is_hv, "{id}: allow_influence_for_explore");
            assert_eq!(config.ambush_non_setup_rampaging, is_hv, "{id}: ambush_non_setup_rampaging");
            assert_eq!(
                config.free_explore_on_elementalist_defeat, is_hv,
                "{id}: free_explore_on_elementalist_defeat"
            );
            assert!(
                !config.control_over_offers,
                "{id}: control_over_offers should default false"
            );
            assert!(
                !config.higher_level_draft,
                "{id}: higher_level_draft should default false"
            );
            assert!(
                !config.action_upgrades_enabled,
                "{id}: action_upgrades_enabled should default false"
            );
            assert_eq!(
                config.higher_level_influence_per_level,
                DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL,
                "{id}: higher_level_influence_per_level should default to {DEFAULT_HIGHER_LEVEL_INFLUENCE_PER_LEVEL}"
            );
        }
    }

    #[test]
    fn get_scenario_lookup() {
        for &id in ALL_SCENARIO_IDS {
            assert!(get_scenario(id).is_some(), "scenario '{id}' should resolve");
        }
        assert!(get_scenario("nonexistent_scenario").is_none());
    }

    #[test]
    fn exported_scenario_id_constants_resolve_and_match_wire_strings() {
        let cases: &[(&str, &str, fn() -> ScenarioConfig)] = &[
            (SCENARIO_FIRST_RECONNAISSANCE, "first_reconnaissance", first_reconnaissance),
            (SCENARIO_SOLO_CONQUEST, "solo_conquest", solo_conquest),
            (SCENARIO_FIRST_RECONNAISSANCE_2P, "first_reconnaissance_2p", first_reconnaissance_2p),
            (SCENARIO_FIRST_RECONNAISSANCE_3P, "first_reconnaissance_3p", first_reconnaissance_3p),
            (SCENARIO_FIRST_RECONNAISSANCE_4P, "first_reconnaissance_4p", first_reconnaissance_4p),
            (SCENARIO_FIRST_RECONNAISSANCE_5P, "first_reconnaissance_5p", first_reconnaissance_5p),
            (SCENARIO_FULL_CONQUEST_2P, "full_conquest_2p", full_conquest_2p),
            (SCENARIO_FULL_CONQUEST_3P, "full_conquest_3p", full_conquest_3p),
            (SCENARIO_FULL_CONQUEST_4P, "full_conquest_4p", full_conquest_4p),
            (SCENARIO_FULL_CONQUEST_5P, "full_conquest_5p", full_conquest_5p),
            (SCENARIO_FULL_CONQUEST_4P_TEAMS, "full_conquest_4p_teams", full_conquest_4p_teams),
            (SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES, "full_conquest_4p_teams_2cities", full_conquest_4p_teams_2cities),
            (SCENARIO_BLITZ_CONQUEST_2P, "blitz_conquest_2p", blitz_conquest_2p),
            (SCENARIO_BLITZ_CONQUEST_3P, "blitz_conquest_3p", blitz_conquest_3p),
            (SCENARIO_BLITZ_CONQUEST_4P, "blitz_conquest_4p", blitz_conquest_4p),
            (SCENARIO_BLITZ_CONQUEST_5P, "blitz_conquest_5p", blitz_conquest_5p),
            (SCENARIO_MINE_LIBERATION_2P, "mine_liberation_2p", mine_liberation_2p),
            (SCENARIO_MINE_LIBERATION_3P, "mine_liberation_3p", mine_liberation_3p),
            (SCENARIO_MINE_LIBERATION_4P, "mine_liberation_4p", mine_liberation_4p),
            (SCENARIO_FULL_COOPERATION_2P, "full_cooperation_2p", full_cooperation_2p),
            (SCENARIO_FULL_COOPERATION_3P, "full_cooperation_3p", full_cooperation_3p),
            (SCENARIO_FULL_COOPERATION_4P, "full_cooperation_4p", full_cooperation_4p),
            (SCENARIO_CONQUER_AND_HOLD_2P, "conquer_and_hold_2p", conquer_and_hold_2p),
            (SCENARIO_CONQUER_AND_HOLD_3P, "conquer_and_hold_3p", conquer_and_hold_3p),
            (SCENARIO_CONQUER_AND_HOLD_4P, "conquer_and_hold_4p", conquer_and_hold_4p),
            (SCENARIO_CONQUER_AND_HOLD_2P_REVEALED, "conquer_and_hold_2p_revealed", conquer_and_hold_2p_revealed),
            (SCENARIO_CONQUER_AND_HOLD_3P_REVEALED, "conquer_and_hold_3p_revealed", conquer_and_hold_3p_revealed),
            (SCENARIO_CONQUER_AND_HOLD_4P_REVEALED, "conquer_and_hold_4p_revealed", conquer_and_hold_4p_revealed),
            (SCENARIO_DRUID_NIGHTS_2P, "druid_nights_2p", druid_nights_2p),
            (SCENARIO_DRUID_NIGHTS_3P, "druid_nights_3p", druid_nights_3p),
            (SCENARIO_DRUID_NIGHTS_4P, "druid_nights_4p", druid_nights_4p),
            (SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P, "druid_nights_competitive_2p", druid_nights_competitive_2p),
            (SCENARIO_DRUID_NIGHTS_COMPETITIVE_3P, "druid_nights_competitive_3p", druid_nights_competitive_3p),
            (SCENARIO_DRUID_NIGHTS_COMPETITIVE_4P, "druid_nights_competitive_4p", druid_nights_competitive_4p),
            (SCENARIO_DRUID_NIGHTS_EPIC_2P, "druid_nights_epic_2p", druid_nights_epic_2p),
            (SCENARIO_DRUID_NIGHTS_EPIC_3P, "druid_nights_epic_3p", druid_nights_epic_3p),
            (SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P, "druid_nights_epic_competitive_2p", druid_nights_epic_competitive_2p),
            (SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_3P, "druid_nights_epic_competitive_3p", druid_nights_epic_competitive_3p),
            (SCENARIO_ONE_TO_RETURN_2P, "one_to_return_2p", one_to_return_2p),
            (SCENARIO_ONE_TO_RETURN_3P, "one_to_return_3p", one_to_return_3p),
            (SCENARIO_ONE_TO_RETURN_4P, "one_to_return_4p", one_to_return_4p),
            (SCENARIO_ONE_TO_RETURN_EPIC_2P, "one_to_return_epic_2p", one_to_return_epic_2p),
            (SCENARIO_ONE_TO_RETURN_EPIC_3P, "one_to_return_epic_3p", one_to_return_epic_3p),
            (SCENARIO_ONE_TO_RETURN_EPIC_4P, "one_to_return_epic_4p", one_to_return_epic_4p),
            (SCENARIO_DUNGEON_LORDS_2P, "dungeon_lords_2p", dungeon_lords_2p),
            (SCENARIO_DUNGEON_LORDS_3P, "dungeon_lords_3p", dungeon_lords_3p),
            (SCENARIO_DUNGEON_LORDS_4P, "dungeon_lords_4p", dungeon_lords_4p),
            (SCENARIO_LOST_RELIC_COMPETITIVE_2P, "lost_relic_competitive_2p", lost_relic_competitive_2p),
            (SCENARIO_LOST_RELIC_COMPETITIVE_3P, "lost_relic_competitive_3p", lost_relic_competitive_3p),
            (SCENARIO_LOST_RELIC_COMPETITIVE_4P, "lost_relic_competitive_4p", lost_relic_competitive_4p),
            (SCENARIO_LOST_RELIC_COOP_2P, "lost_relic_coop_2p", lost_relic_coop_2p),
            (SCENARIO_LOST_RELIC_COOP_3P, "lost_relic_coop_3p", lost_relic_coop_3p),
            (SCENARIO_LOST_RELIC_COOP_4P, "lost_relic_coop_4p", lost_relic_coop_4p),
            (SCENARIO_LOST_RELIC_SOLO, "lost_relic_solo", lost_relic_solo),
            (SCENARIO_VOLKARES_RETURN_1P, "volkares_return_1p", volkares_return_1p),
            (SCENARIO_VOLKARES_RETURN_2P, "volkares_return_2p", volkares_return_2p),
            (SCENARIO_VOLKARES_RETURN_3P, "volkares_return_3p", volkares_return_3p),
            (SCENARIO_VOLKARES_RETURN_4P, "volkares_return_4p", volkares_return_4p),
            (SCENARIO_VOLKARES_RETURN_BLITZ_1P, "volkares_return_blitz_1p", volkares_return_blitz_1p),
            (SCENARIO_VOLKARES_RETURN_BLITZ_2P, "volkares_return_blitz_2p", volkares_return_blitz_2p),
            (SCENARIO_VOLKARES_RETURN_BLITZ_3P, "volkares_return_blitz_3p", volkares_return_blitz_3p),
            (SCENARIO_VOLKARES_RETURN_BLITZ_4P, "volkares_return_blitz_4p", volkares_return_blitz_4p),
            (SCENARIO_VOLKARES_QUEST_1P, "volkares_quest_1p", volkares_quest_1p),
            (SCENARIO_VOLKARES_QUEST_2P, "volkares_quest_2p", volkares_quest_2p),
            (SCENARIO_VOLKARES_QUEST_3P, "volkares_quest_3p", volkares_quest_3p),
            (SCENARIO_VOLKARES_QUEST_4P, "volkares_quest_4p", volkares_quest_4p),
            (SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P, "life_and_death_competitive_2p", life_and_death_competitive_2p),
            (SCENARIO_LIFE_AND_DEATH_COMPETITIVE_3P, "life_and_death_competitive_3p", life_and_death_competitive_3p),
            (SCENARIO_LIFE_AND_DEATH_COMPETITIVE_4P, "life_and_death_competitive_4p", life_and_death_competitive_4p),
            (SCENARIO_LIFE_AND_DEATH_COOP_2P, "life_and_death_coop_2p", life_and_death_coop_2p),
            (SCENARIO_LIFE_AND_DEATH_COOP_3P, "life_and_death_coop_3p", life_and_death_coop_3p),
            (SCENARIO_LIFE_AND_DEATH_COOP_4P, "life_and_death_coop_4p", life_and_death_coop_4p),
            (SCENARIO_LIFE_AND_DEATH_SOLO, "life_and_death_solo", life_and_death_solo),
            (SCENARIO_REALM_OF_THE_DEAD_COMP_2P, "realm_of_the_dead_comp_2p", realm_of_the_dead_comp_2p),
            (SCENARIO_REALM_OF_THE_DEAD_COMP_3P, "realm_of_the_dead_comp_3p", realm_of_the_dead_comp_3p),
            (SCENARIO_REALM_OF_THE_DEAD_COMP_4P, "realm_of_the_dead_comp_4p", realm_of_the_dead_comp_4p),
            (SCENARIO_REALM_OF_THE_DEAD_COOP_2P, "realm_of_the_dead_coop_2p", realm_of_the_dead_coop_2p),
            (SCENARIO_REALM_OF_THE_DEAD_COOP_3P, "realm_of_the_dead_coop_3p", realm_of_the_dead_coop_3p),
            (SCENARIO_REALM_OF_THE_DEAD_COOP_4P, "realm_of_the_dead_coop_4p", realm_of_the_dead_coop_4p),
            (SCENARIO_REALM_OF_THE_DEAD_SOLO, "realm_of_the_dead_solo", realm_of_the_dead_solo),
            (SCENARIO_HIDDEN_VALLEY_COMP_2P, "hidden_valley_comp_2p", hidden_valley_comp_2p),
            (SCENARIO_HIDDEN_VALLEY_COMP_3P, "hidden_valley_comp_3p", hidden_valley_comp_3p),
            (SCENARIO_HIDDEN_VALLEY_COMP_4P, "hidden_valley_comp_4p", hidden_valley_comp_4p),
            (SCENARIO_HIDDEN_VALLEY_COOP_2P, "hidden_valley_coop_2p", hidden_valley_coop_2p),
            (SCENARIO_HIDDEN_VALLEY_COOP_3P, "hidden_valley_coop_3p", hidden_valley_coop_3p),
            (SCENARIO_HIDDEN_VALLEY_COOP_4P, "hidden_valley_coop_4p", hidden_valley_coop_4p),
            (SCENARIO_HIDDEN_VALLEY_SOLO, "hidden_valley_solo", hidden_valley_solo),
        ];
        assert_eq!(ALL_SCENARIO_IDS.len(), cases.len());
        for (idx, &(constant, expected_wire, expected_builder)) in cases.iter().enumerate() {
            assert_eq!(constant, expected_wire);
            assert_eq!(ALL_SCENARIO_IDS[idx], expected_wire);
            let resolved = get_scenario(constant)
                .unwrap_or_else(|| panic!("exported scenario constant '{constant}' did not resolve"));
            assert_eq!(
                serde_json::to_value(&resolved).unwrap(),
                serde_json::to_value(expected_builder()).unwrap(),
                "scenario '{constant}' resolved to mismatched builder config"
            );
        }
    }

    #[test]
    fn blitz_conquest_2p_config() {
        let config = blitz_conquest_2p();
        assert_eq!(config.map_shape, MapShape::Wedge);
        assert_eq!(config.countryside_tile_count, 6);
        assert_eq!(config.core_tile_count, 1);
        assert_eq!(config.city_tile_count, 2);
        assert_eq!(config.total_rounds, 4);
        assert_eq!(config.default_city_level, 3);
        assert_eq!(config.min_players, 2);
        assert_eq!(config.max_players, 2);
        assert_eq!(config.starting_fame, 1);
        assert_eq!(config.starting_reputation, 2);
        assert_eq!(config.fame_per_level_crossed, 1);
        assert_eq!(config.extra_source_dice, 1);
        assert_eq!(config.extra_unit_offer_slots, 1);
        assert_eq!(config.end_trigger, ScenarioEndTrigger::CityConquered);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::RemoveTwo);
    }

    #[test]
    fn blitz_conquest_3p_config() {
        let config = blitz_conquest_3p();
        assert_eq!(config.map_shape, MapShape::Wedge);
        assert_eq!(config.countryside_tile_count, 7);
        assert_eq!(config.core_tile_count, 2);
        assert_eq!(config.city_tile_count, 3);
        assert_eq!(config.default_city_level, 3);
        assert_eq!(config.min_players, 3);
        assert_eq!(config.max_players, 3);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::RemoveOne);
        assert_eq!(config.fame_per_level_crossed, 1);
    }

    #[test]
    fn blitz_conquest_4p_config() {
        let config = blitz_conquest_4p();
        assert_eq!(config.map_shape, MapShape::Open4);
        assert_eq!(config.countryside_tile_count, 9);
        assert_eq!(config.core_tile_count, 3);
        assert_eq!(config.city_tile_count, 4);
        assert_eq!(config.default_city_level, 3);
        assert_eq!(config.min_players, 4);
        assert_eq!(config.max_players, 4);
        assert_eq!(config.tactic_removal_mode, TacticRemovalMode::None);
        assert_eq!(config.fame_per_level_crossed, 1);
    }

    #[test]
    fn blitz_conquest_scoring_module_present() {
        let config = blitz_conquest_2p();
        let scoring = config.scoring_config.as_ref().unwrap();
        assert_eq!(scoring.achievements.mode, AchievementMode::Competitive);
        assert_eq!(scoring.modules.len(), 1);
        if let ScoringModuleConfig::CityConquest(ref m) = scoring.modules[0] {
            assert_eq!(m.leader_points, 7);
            assert_eq!(m.participant_points, 4);
            assert_eq!(m.title_bonus, 5);
        } else {
            panic!("expected CityConquest scoring module");
        }
    }

    #[test]
    fn existing_scenarios_have_zero_blitz_fields() {
        for id in [
            SCENARIO_FIRST_RECONNAISSANCE,
            SCENARIO_FIRST_RECONNAISSANCE_2P,
            SCENARIO_FULL_CONQUEST_2P,
        ] {
            let config = get_scenario(id).unwrap();
            assert_eq!(config.fame_per_level_crossed, 0, "{id}: fame_per_level_crossed should be 0");
            assert_eq!(config.extra_source_dice, 0, "{id}: extra_source_dice should be 0");
            assert_eq!(config.extra_unit_offer_slots, 0, "{id}: extra_unit_offer_slots should be 0");
        }
    }

    fn coop_scoring(
        base_score_mode: BaseScoreMode,
        achievement_mode: AchievementMode,
    ) -> ScenarioScoringConfig {
        ScenarioScoringConfig {
            base_score_mode,
            achievements: AchievementsConfig {
                enabled: true,
                mode: achievement_mode,
                overrides: BTreeMap::new(),
            },
            modules: vec![],
        }
    }

    fn custom_scenario_config(
        pvp_enabled: bool,
        dummy_tactic_order: DummyTacticOrder,
        tactic_removal_mode: TacticRemovalMode,
        scoring_config: Option<ScenarioScoringConfig>,
    ) -> ScenarioConfig {
        let mut cfg = first_reconnaissance_4p();
        cfg.pvp_enabled = pvp_enabled;
        cfg.dummy_tactic_order = dummy_tactic_order;
        cfg.tactic_removal_mode = tactic_removal_mode;
        cfg.scoring_config = scoring_config;
        cfg
    }

    #[test]
    fn is_cooperative_scenario_matrix() {
        // 1. Positive cooperative signals (when pvp_enabled == false)
        assert!(is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::BeforeHumans,
            TacticRemovalMode::RemoveOne,
            None,
        )));
        assert!(is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::VoteOne,
            None,
        )));
        assert!(is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::RemoveOne,
            Some(coop_scoring(
                BaseScoreMode::IndividualFame,
                AchievementMode::CoopBestOnly,
            )),
        )));
        assert!(is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::RemoveOne,
            Some(coop_scoring(
                BaseScoreMode::IndividualFame,
                AchievementMode::CoopLowestOnly,
            )),
        )));
        assert!(is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::RemoveOne,
            Some(coop_scoring(
                BaseScoreMode::LowestFame,
                AchievementMode::Competitive,
            )),
        )));

        // 2. PvP enabled always yields false, even if cooperative flags/modes appear
        for (dummy_order, removal_mode, scoring) in [
            (DummyTacticOrder::BeforeHumans, TacticRemovalMode::RemoveOne, None),
            (DummyTacticOrder::None, TacticRemovalMode::VoteOne, None),
            (
                DummyTacticOrder::None,
                TacticRemovalMode::None,
                Some(coop_scoring(
                    BaseScoreMode::LowestFame,
                    AchievementMode::CoopBestOnly,
                )),
            ),
        ] {
            assert!(!is_cooperative_scenario(&custom_scenario_config(
                true,
                dummy_order,
                removal_mode,
                scoring,
            )));
        }

        // 3. Non-PvP competitive 4p (no BeforeHumans, no VoteOne, no coop scoring)
        assert!(!is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::RemoveOne,
            None,
        )));
        assert!(!is_cooperative_scenario(&custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::RemoveOne,
            Some(coop_scoring(
                BaseScoreMode::IndividualFame,
                AchievementMode::Competitive,
            )),
        )));

        // 4. Built-in scenarios classify accurately as cooperative vs non-cooperative
        for &id in ALL_SCENARIO_IDS {
            let cfg = get_scenario(id).unwrap();
            let expected_coop = matches!(
                id,
                SCENARIO_FULL_COOPERATION_2P
                    | SCENARIO_FULL_COOPERATION_3P
                    | SCENARIO_FULL_COOPERATION_4P
                    | SCENARIO_LOST_RELIC_COOP_2P
                    | SCENARIO_LOST_RELIC_COOP_3P
                    | SCENARIO_LOST_RELIC_COOP_4P
                    | SCENARIO_VOLKARES_RETURN_1P
                    | SCENARIO_VOLKARES_RETURN_2P
                    | SCENARIO_VOLKARES_RETURN_3P
                    | SCENARIO_VOLKARES_RETURN_4P
                    | SCENARIO_VOLKARES_RETURN_BLITZ_1P
                    | SCENARIO_VOLKARES_RETURN_BLITZ_2P
                    | SCENARIO_VOLKARES_RETURN_BLITZ_3P
                    | SCENARIO_VOLKARES_RETURN_BLITZ_4P
                    | SCENARIO_VOLKARES_QUEST_1P
                    | SCENARIO_VOLKARES_QUEST_2P
                    | SCENARIO_VOLKARES_QUEST_3P
                    | SCENARIO_VOLKARES_QUEST_4P
                    | SCENARIO_LIFE_AND_DEATH_COOP_2P
                    | SCENARIO_LIFE_AND_DEATH_COOP_3P
                    | SCENARIO_LIFE_AND_DEATH_COOP_4P
                    | SCENARIO_REALM_OF_THE_DEAD_COOP_2P
                    | SCENARIO_REALM_OF_THE_DEAD_COOP_3P
                    | SCENARIO_REALM_OF_THE_DEAD_COOP_4P
                    | SCENARIO_HIDDEN_VALLEY_COOP_2P
                    | SCENARIO_HIDDEN_VALLEY_COOP_3P
                    | SCENARIO_HIDDEN_VALLEY_COOP_4P
            );
            assert_eq!(
                is_cooperative_scenario(&cfg),
                expected_coop,
                "built-in scenario '{id}' cooperative classification mismatch"
            );
        }
    }

    #[test]
    fn effective_tactic_removal_mode_matrix() {
        // 4p cooperative overrides VoteOne / RemoveOne / AllUsed / RemoveTwo / None to None
        // across all cooperative signals.
        let coop_signals = [
            (DummyTacticOrder::BeforeHumans, None),
            (
                DummyTacticOrder::None,
                Some(coop_scoring(
                    BaseScoreMode::IndividualFame,
                    AchievementMode::CoopBestOnly,
                )),
            ),
            (
                DummyTacticOrder::None,
                Some(coop_scoring(
                    BaseScoreMode::LowestFame,
                    AchievementMode::Competitive,
                )),
            ),
        ];
        for (dummy_order, scoring) in &coop_signals {
            for mode in [
                TacticRemovalMode::VoteOne,
                TacticRemovalMode::RemoveOne,
                TacticRemovalMode::RemoveTwo,
                TacticRemovalMode::AllUsed,
                TacticRemovalMode::None,
            ] {
                let cfg = custom_scenario_config(false, *dummy_order, mode, scoring.clone());
                assert_eq!(
                    effective_tactic_removal_mode(4, &cfg),
                    TacticRemovalMode::None,
                    "4p coop with {dummy_order:?} and {mode:?} must resolve to None"
                );
            }
        }
        // VoteOne alone also identifies cooperative and overrides to None at 4p.
        let vote_only_cfg = custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::VoteOne,
            None,
        );
        assert_eq!(
            effective_tactic_removal_mode(4, &vote_only_cfg),
            TacticRemovalMode::None
        );

        // 2p and 3p cooperative preserve VoteOne (and other modes).
        for count in [2, 3] {
            let cfg_vote = custom_scenario_config(
                false,
                DummyTacticOrder::BeforeHumans,
                TacticRemovalMode::VoteOne,
                Some(coop_scoring(
                    BaseScoreMode::LowestFame,
                    AchievementMode::CoopBestOnly,
                )),
            );
            assert_eq!(
                effective_tactic_removal_mode(count, &cfg_vote),
                TacticRemovalMode::VoteOne,
                "{count}p coop must preserve VoteOne"
            );

            let cfg_remove_one = custom_scenario_config(
                false,
                DummyTacticOrder::BeforeHumans,
                TacticRemovalMode::RemoveOne,
                None,
            );
            assert_eq!(
                effective_tactic_removal_mode(count, &cfg_remove_one),
                TacticRemovalMode::RemoveOne,
                "{count}p coop must preserve RemoveOne"
            );
        }

        // Non-PvP competitive 4p preserves RemoveOne.
        let non_pvp_competitive_4p = custom_scenario_config(
            false,
            DummyTacticOrder::None,
            TacticRemovalMode::RemoveOne,
            None,
        );
        assert_eq!(
            effective_tactic_removal_mode(4, &non_pvp_competitive_4p),
            TacticRemovalMode::RemoveOne
        );

        // Built-in 4p scenarios preserve their configured mode.
        assert_eq!(
            effective_tactic_removal_mode(4, &first_reconnaissance_4p()),
            TacticRemovalMode::None
        );
        assert_eq!(
            effective_tactic_removal_mode(4, &full_conquest_4p()),
            TacticRemovalMode::None
        );
        assert_eq!(
            effective_tactic_removal_mode(4, &blitz_conquest_4p()),
            TacticRemovalMode::None
        );

        // 1p scenarios preserve AllUsed.
        assert_eq!(
            effective_tactic_removal_mode(1, &first_reconnaissance()),
            TacticRemovalMode::AllUsed
        );
        assert_eq!(
            effective_tactic_removal_mode(1, &solo_conquest()),
            TacticRemovalMode::AllUsed
        );
    }

    #[test]
    fn mine_liberation_configs_and_scoring() {
        let cases = [
            (mine_liberation_2p(), 2, 8, 1, MapShape::Wedge, TacticRemovalMode::RemoveTwo),
            (mine_liberation_3p(), 3, 9, 2, MapShape::Wedge, TacticRemovalMode::RemoveOne),
            (mine_liberation_4p(), 4, 11, 3, MapShape::Open4, TacticRemovalMode::None),
        ];
        for (config, players, countryside, core, shape, tactic_mode) in cases {
            assert_eq!(config.min_players, players);
            assert_eq!(config.max_players, players);
            assert_eq!(config.countryside_tile_count, countryside);
            assert_eq!(config.core_tile_count, core);
            assert_eq!(config.city_tile_count, 1);
            assert_eq!(config.map_shape, shape);
            assert_eq!(config.day_rounds, 2);
            assert_eq!(config.night_rounds, 2);
            assert_eq!(config.total_rounds, 4);
            assert_eq!(config.tactic_removal_mode, tactic_mode);
            assert_eq!(config.dummy_tactic_order, DummyTacticOrder::None);
            assert!(config.mines_require_liberation);
            assert!(config.cities_friendly_no_leader);
            assert_eq!(config.fixed_city_tiles, vec![TileId::Core8RedCity]);
            assert_eq!(
                config.end_trigger,
                ScenarioEndTrigger::TilesRevealedAndMinesLiberated
            );
            let scoring = config.scoring_config.as_ref().unwrap();
            assert_eq!(scoring.achievements.mode, AchievementMode::Competitive);
            assert_eq!(scoring.modules.len(), 1);
            match &scoring.modules[0] {
                ScoringModuleConfig::Mine(m) => {
                    assert_eq!(m.countryside_points, 4);
                    assert_eq!(m.core_points, 7);
                    assert_eq!(m.title_name, "Greatest Liberator");
                    assert_eq!(m.title_bonus, 5);
                    assert_eq!(m.title_tied_bonus, 2);
                }
                other => panic!("expected Mine scoring module, got {other:?}"),
            }
        }
    }

    #[test]
    fn all_scenarios_default_to_standard_day_night_and_deserialize_legacy_json() {
        for &id in ALL_SCENARIO_IDS {
            let config = get_scenario(id).expect("scenario must exist");
            assert_eq!(
                config.day_night_sequence,
                DayNightSequence::Standard,
                "scenario {id} should default to Standard"
            );
        }

        // Standard day_night_sequence is omitted on serialization, and legacy JSON without
        // `day_night_sequence` deserializes as Standard.
        let standard_value = serde_json::to_value(solo_conquest()).unwrap();
        assert!(
            standard_value.get("day_night_sequence").is_none(),
            "Standard day_night_sequence must be omitted from serialized ScenarioConfig JSON"
        );
        let parsed_standard: ScenarioConfig = serde_json::from_value(standard_value).unwrap();
        assert_eq!(parsed_standard.day_night_sequence, DayNightSequence::Standard);

        // Non-standard sequence is serialized; stripping it simulates a legacy fixture.
        let mut custom_config = solo_conquest();
        custom_config.day_night_sequence = DayNightSequence::AllNight;
        let mut custom_value = serde_json::to_value(custom_config).unwrap();
        assert!(
            custom_value
                .as_object_mut()
                .unwrap()
                .remove("day_night_sequence")
                .is_some(),
            "non-standard day_night_sequence must be serialized"
        );
        let parsed_legacy: ScenarioConfig = serde_json::from_value(custom_value).unwrap();
        assert_eq!(parsed_legacy.day_night_sequence, DayNightSequence::Standard);
    }

    #[test]
    fn full_cooperation_2p_and_3p_config_values() {
        assert!(ALL_SCENARIO_IDS.contains(&SCENARIO_FULL_COOPERATION_2P));
        assert!(ALL_SCENARIO_IDS.contains(&SCENARIO_FULL_COOPERATION_3P));
        assert!(ALL_SCENARIO_IDS.contains(&SCENARIO_FULL_COOPERATION_4P));

        for (id, players, countryside, core, cities, levels, expected_eff_removal, expected_expansions, expected_camp_mode) in [
            (
                SCENARIO_FULL_COOPERATION_2P,
                2,
                8,
                2,
                3,
                vec![5, 5, 8],
                TacticRemovalMode::VoteOne,
                &[][..],
                VolkareCampTileMode::Excluded,
            ),
            (
                SCENARIO_FULL_COOPERATION_3P,
                3,
                10,
                3,
                4,
                vec![5, 5, 5, 11],
                TacticRemovalMode::VoteOne,
                &[][..],
                VolkareCampTileMode::Excluded,
            ),
            (
                SCENARIO_FULL_COOPERATION_4P,
                4,
                12,
                4,
                5,
                vec![5, 5, 5, 5, 14],
                TacticRemovalMode::None,
                &[ExpansionId::LostLegion][..],
                VolkareCampTileMode::CityReplacementGuaranteed,
            ),
        ] {
            let config = get_scenario(id).expect("full cooperation scenario must exist");
            assert_eq!(config.min_players, players);
            assert_eq!(config.max_players, players);
            assert_eq!(config.countryside_tile_count, countryside);
            assert_eq!(config.core_tile_count, core);
            assert_eq!(config.city_tile_count, cities);
            assert_eq!(config.city_levels, levels);
            assert_eq!(config.enabled_expansions, expected_expansions);
            assert_eq!(config.volkare_camp_tile, expected_camp_mode);
            assert_eq!(config.map_shape, MapShape::Open5);
            assert_eq!(config.day_rounds, 3);
            assert_eq!(config.night_rounds, 3);
            assert_eq!(config.total_rounds, 6);
            assert!(!config.pvp_enabled);
            assert!(config.skills_enabled);
            assert!(config.elite_units_enabled);
            assert!(config.cities_can_be_entered);
            assert!(config.remove_competitive_spells);
            assert!(config.remove_interactive_skills);
            assert_eq!(config.tactic_removal_mode, TacticRemovalMode::VoteOne);
            assert_eq!(config.dummy_tactic_order, DummyTacticOrder::BeforeHumans);
            assert_eq!(config.end_trigger, ScenarioEndTrigger::CityConquered);
            assert!(is_cooperative_scenario(&config));
            assert_eq!(
                effective_tactic_removal_mode(players as usize, &config),
                expected_eff_removal
            );

            let scoring = config.scoring_config.expect("must have scoring config");
            assert_eq!(scoring.base_score_mode, BaseScoreMode::LowestFame);
            assert!(scoring.achievements.enabled);
            assert_eq!(scoring.achievements.mode, AchievementMode::CoopBestOnly);
            assert_eq!(scoring.modules.len(), 2);
            match &scoring.modules[0] {
                ScoringModuleConfig::ObjectiveCompletion(obj) => {
                    assert_eq!(obj.objectives.len(), 1);
                    let o = &obj.objectives[0];
                    assert_eq!(o.id, OBJECTIVE_CITIES_CONQUERED);
                    assert_eq!(o.points_each, 10);
                    assert_eq!(o.all_completed_bonus, Some(15));
                    assert_eq!(o.every_player_participated_bonus, Some(10));
                }
                other => panic!("expected ObjectiveCompletion, got {other:?}"),
            }
            match &scoring.modules[1] {
                ScoringModuleConfig::TimeEfficiency(te) => {
                    assert_eq!(te.points_per_early_round, 30);
                    assert_eq!(te.points_per_dummy_card, 1);
                    assert_eq!(te.bonus_if_round_not_announced, 5);
                }
                other => panic!("expected TimeEfficiency, got {other:?}"),
            }
        }
    }

    #[test]
    fn full_conquest_4p_teams_config_values() {
        assert!(ALL_SCENARIO_IDS.contains(&SCENARIO_FULL_CONQUEST_4P_TEAMS));
        assert!(ALL_SCENARIO_IDS.contains(&SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES));

        let teams_4 = get_scenario(SCENARIO_FULL_CONQUEST_4P_TEAMS).unwrap();
        assert!(teams_4.teams_enabled);
        assert!(teams_4.pvp_enabled);
        assert!(!is_cooperative_scenario(&teams_4));
        assert_eq!(teams_4.min_players, 4);
        assert_eq!(teams_4.max_players, 4);
        assert_eq!(teams_4.city_tile_count, 4);
        assert_eq!(teams_4.default_city_level, 4);
        assert!(teams_4.city_levels.is_empty());
        assert_eq!(teams_4.tactic_removal_mode, TacticRemovalMode::None);
        let scoring = teams_4.scoring_config.expect("team scoring config");
        assert_eq!(scoring.base_score_mode, BaseScoreMode::LowestFame);
        assert!(scoring.achievements.enabled);
        assert_eq!(scoring.achievements.mode, AchievementMode::Competitive);

        let teams_2 = get_scenario(SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES).unwrap();
        assert!(teams_2.teams_enabled);
        assert!(teams_2.pvp_enabled);
        assert!(!is_cooperative_scenario(&teams_2));
        assert_eq!(teams_2.city_tile_count, 2);
        assert_eq!(teams_2.default_city_level, 10);
        assert_eq!(teams_2.city_levels, vec![10, 10]);
    }

    #[test]
    fn conquer_and_hold_teams_and_concede_matrix() {
        for (
            id,
            expected_players,
            expected_rounds,
            expected_teams,
            expected_concede,
            expected_revealed,
        ) in [
            (SCENARIO_CONQUER_AND_HOLD_2P, 2, 6, false, true, false),
            (SCENARIO_CONQUER_AND_HOLD_3P, 3, 4, false, false, false),
            (SCENARIO_CONQUER_AND_HOLD_4P, 4, 4, true, true, false),
            (SCENARIO_CONQUER_AND_HOLD_2P_REVEALED, 2, 6, false, true, true),
            (SCENARIO_CONQUER_AND_HOLD_3P_REVEALED, 3, 4, false, false, true),
            (SCENARIO_CONQUER_AND_HOLD_4P_REVEALED, 4, 4, true, true, true),
        ] {
            let cfg = get_scenario(id).expect("conquer and hold scenario must exist");
            assert_eq!(cfg.min_players, expected_players, "{id}: min_players");
            assert_eq!(cfg.max_players, expected_players, "{id}: max_players");
            assert_eq!(cfg.total_rounds, expected_rounds, "{id}: total_rounds");
            assert_eq!(cfg.teams_enabled, expected_teams, "{id}: teams_enabled");
            assert_eq!(cfg.allows_concede, expected_concede, "{id}: allows_concede");
            assert_eq!(
                cfg.reveal_all_tiles_at_setup, expected_revealed,
                "{id}: reveal_all_tiles_at_setup"
            );
            assert!(cfg.pvp_enabled, "{id}: pvp_enabled");
            assert!(!is_cooperative_scenario(&cfg), "{id}: must not be cooperative");
            let scoring = cfg.scoring_config.expect("VP scoring config");
            assert_eq!(scoring.base_score_mode, BaseScoreMode::VictoryPoints);
            assert!(!scoring.achievements.enabled);
            assert_eq!(
                scoring.modules,
                vec![ScoringModuleConfig::VictoryPoints(
                    VictoryPointsModuleConfig {
                        keep_points: 3,
                        mage_tower_points: 2,
                    }
                )]
            );
        }
    }

    #[test]
    fn allows_concede_enabled_only_for_two_sided_competitive_scenarios() {
        for &id in ALL_SCENARIO_IDS {
            let cfg = get_scenario(id).expect("scenario must exist");
            let expected = matches!(
                id,
                SCENARIO_FULL_CONQUEST_2P
                    | SCENARIO_FULL_CONQUEST_4P_TEAMS
                    | SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES
                    | SCENARIO_BLITZ_CONQUEST_2P
                    | SCENARIO_LOST_RELIC_COMPETITIVE_2P
                    | SCENARIO_LIFE_AND_DEATH_COMPETITIVE_2P
                    | SCENARIO_REALM_OF_THE_DEAD_COMP_2P
                    | SCENARIO_HIDDEN_VALLEY_COMP_2P
                    | SCENARIO_CONQUER_AND_HOLD_2P
                    | SCENARIO_CONQUER_AND_HOLD_4P
                    | SCENARIO_CONQUER_AND_HOLD_2P_REVEALED
                    | SCENARIO_CONQUER_AND_HOLD_4P_REVEALED
                    | SCENARIO_DRUID_NIGHTS_2P
                    | SCENARIO_DRUID_NIGHTS_COMPETITIVE_2P
                    | SCENARIO_DRUID_NIGHTS_EPIC_2P
                    | SCENARIO_DRUID_NIGHTS_EPIC_COMPETITIVE_2P
            );
            assert_eq!(
                cfg.allows_concede, expected,
                "scenario '{id}' allows_concede mismatch"
            );
        }
    }

    #[test]
    fn apply_megapolis_config_validates_scenarios_and_bounds() {
        let mut solo = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
        assert!(apply_megapolis_config(
            &mut solo,
            MegapolisConfig {
                count: 1,
                level: 2,
                second_level: None,
            }
        )
        .is_ok());
        assert!(apply_megapolis_config(
            &mut solo,
            MegapolisConfig {
                count: 2,
                level: 24,
                second_level: Some(15),
            }
        )
        .is_ok());
        assert_eq!(
            solo.megapolis,
            Some(MegapolisConfig {
                count: 2,
                level: 24,
                second_level: Some(15),
            })
        );

        // Bounds and mismatched count/second_level rejected.
        for bad in [
            MegapolisConfig { count: 0, level: 12, second_level: None },
            MegapolisConfig { count: 3, level: 12, second_level: None },
            MegapolisConfig { count: 1, level: 1, second_level: None },
            MegapolisConfig { count: 1, level: 25, second_level: None },
            MegapolisConfig { count: 1, level: 12, second_level: Some(10) },
            MegapolisConfig { count: 2, level: 12, second_level: Some(1) },
            MegapolisConfig { count: 2, level: 12, second_level: Some(25) },
        ] {
            let mut cfg = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
            assert!(apply_megapolis_config(&mut cfg, bad).is_err(), "expected error for {bad:?}");
        }

        // 3-city scenario allows count=1, rejects count=2.
        let mut full_3p = get_scenario(SCENARIO_FULL_CONQUEST_3P).unwrap();
        assert!(apply_megapolis_config(
            &mut full_3p,
            MegapolisConfig { count: 1, level: 12, second_level: None }
        )
        .is_ok());
        assert!(apply_megapolis_config(
            &mut full_3p,
            MegapolisConfig { count: 2, level: 12, second_level: None }
        )
        .is_err());

        // 2-city 2v2 teams scenario explicitly allows Two Megapolises (rulebook p.1491).
        let mut teams_2 = get_scenario(SCENARIO_FULL_CONQUEST_4P_TEAMS_2CITIES).unwrap();
        assert!(apply_megapolis_config(
            &mut teams_2,
            MegapolisConfig { count: 2, level: 18, second_level: None }
        )
        .is_ok());

        // 1-city enterable scenario allows count=1, rejects count=2.
        let mut one_to_return = get_scenario(SCENARIO_ONE_TO_RETURN_2P).unwrap();
        assert!(apply_megapolis_config(
            &mut one_to_return,
            MegapolisConfig { count: 1, level: 12, second_level: None }
        )
        .is_ok());
        assert!(apply_megapolis_config(
            &mut one_to_return,
            MegapolisConfig { count: 2, level: 12, second_level: None }
        )
        .is_err());

        // Ineligible scenarios rejected.
        for id in [
            SCENARIO_FIRST_RECONNAISSANCE,
            SCENARIO_FIRST_RECONNAISSANCE_5P,
            SCENARIO_FULL_CONQUEST_4P,
            SCENARIO_FULL_CONQUEST_5P,
            SCENARIO_BLITZ_CONQUEST_4P,
            SCENARIO_BLITZ_CONQUEST_5P,
            SCENARIO_FULL_COOPERATION_3P,
            SCENARIO_FULL_COOPERATION_4P,
            SCENARIO_LOST_RELIC_SOLO,
            SCENARIO_LOST_RELIC_COOP_4P,
            SCENARIO_MINE_LIBERATION_2P,
            SCENARIO_DRUID_NIGHTS_2P,
            SCENARIO_DUNGEON_LORDS_2P,
            SCENARIO_CONQUER_AND_HOLD_2P,
            SCENARIO_VOLKARES_RETURN_1P,
            SCENARIO_VOLKARES_RETURN_BLITZ_2P,
            SCENARIO_VOLKARES_QUEST_1P,
        ] {
            let mut cfg = get_scenario(id).unwrap();
            assert!(
                apply_megapolis_config(
                    &mut cfg,
                    MegapolisConfig { count: 1, level: 12, second_level: None }
                )
                .is_err(),
                "expected scenario {id} to reject Megapolis"
            );
        }

        // Volkare scenario rejected even with 2 enterable cities.
        let mut volkare = get_scenario(SCENARIO_SOLO_CONQUEST).unwrap();
        volkare.volkare_camp_tile = VolkareCampTileMode::CityReplacementGuaranteed;
        assert!(apply_megapolis_config(
            &mut volkare,
            MegapolisConfig { count: 1, level: 12, second_level: None }
        )
        .is_err());
    }
}
