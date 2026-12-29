//! Training scenarios for curriculum learning.
//!
//! Each variant configures how a game state is set up for RL training.
//! `FullGame` is identical to the normal game; other variants create
//! focused sub-problems (e.g. combat drills) that are easier to learn.

use mk_data::cards::CARD_MARCH;
use mk_engine::action_pipeline::push_passive_skill_modifiers;
use mk_engine::combat::{
    execute_enter_combat_entries, CombatEnemyEntry, CombatError, EnterCombatOptions,
};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::setup::{
    create_solo_game_with_scenario, generate_tile_slots, place_initial_tiles,
};
use mk_engine::undo::UndoStack;
use mk_types::enums::{BasicManaColor, Hero, MapShape, RoundPhase, ScenarioEndTrigger, UnitState};
use mk_types::ids::{EnemyTokenId, SkillId, UnitId, UnitInstanceId};
use mk_types::legal_action::LegalActionSet;
use mk_types::pending::MAX_UNITS;
use mk_types::scoring::ExpansionId;
use mk_types::state::{Crystals, GameState, PlayerUnit, ScenarioConfig, TileDeck};
use serde::{Deserialize, Serialize};

use crate::filter_undo;

// =============================================================================
// TrainingScenario enum
// =============================================================================

/// Scenario configuration for RL training environments.
///
/// Each variant is a post-setup modifier on `GameState`.
/// `EncodedStep` dimensions are identical regardless of scenario.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TrainingScenario {
    /// Standard full game — identical to normal play.
    #[default]
    FullGame,

    /// Combat-only drill: player starts in combat with specified enemies.
    ///
    /// Skips tactic selection, enters combat immediately, 1-round limit.
    /// No tile deck (no exploration). Good for learning attack/block mechanics.
    CombatDrill {
        /// Enemy token IDs, e.g. `["diggers_1"]`. Format: `"{enemy_id}_{counter}"`.
        enemy_tokens: Vec<String>,
        /// Whether the combat site is fortified (requires siege before melee).
        is_fortified: bool,
        /// Override starting hand with specific card IDs (e.g. `["rage", "rage", "determination"]`).
        /// If None, uses the normal random 5-card deal.
        #[serde(default)]
        hand_override: Option<Vec<String>>,
        /// Extra card IDs added to the deck before hand draw (e.g. `["assault", "crystallize"]`).
        /// Creates per-episode variation: some hands will contain these cards, some won't.
        #[serde(default)]
        extra_cards: Option<Vec<String>>,
        /// Unit IDs to give the player (e.g. `["peasants", "herbalists"]`).
        /// Capped at MAX_UNITS.
        #[serde(default)]
        units: Option<Vec<String>>,
        /// Skill IDs to grant with passive modifiers (e.g. `["resistance"]`).
        #[serde(default)]
        skills: Option<Vec<String>>,
        /// Crystals to grant (additive, each color capped at 3).
        #[serde(default)]
        crystals: Option<Crystals>,
        /// Optional player level (1..=10) to apply `get_level_stats` and draw `hand_limit` cards (fame remains 0).
        #[serde(default)]
        player_level: Option<u32>,
        /// Optional city mana aura color (e.g. `"white"`, `"blue"`) passed into `EnterCombatOptions.city_color`.
        #[serde(default)]
        city_color: Option<BasicManaColor>,
    },

    /// Exploration-only drill: no enemies, agent reveals the city tile to end the episode.
    ///
    /// Uses `countryside_count` countryside tiles + 1 city tile in a wedge map.
    /// All enemy token piles are drained so no enemies ever appear.
    /// End trigger is CityRevealed.
    ExplorationDrill {
        /// Countryside tile count (default 4). City tile always appended.
        #[serde(default)]
        countryside_count: Option<u32>,
        /// Core (brown) tile count (default 0). Placed between countryside and city.
        #[serde(default)]
        core_tile_count: Option<u32>,
        /// Override starting hand with specific card IDs.
        #[serde(default)]
        hand_override: Option<Vec<String>>,
        /// Extra card IDs added to the deck before hand draw.
        #[serde(default)]
        extra_cards: Option<Vec<String>>,
        /// Grant this many move points at start of each turn (0 = normal card-based movement).
        #[serde(default)]
        starting_move_points: Option<u32>,
    },
}

/// Named drills the game client can launch.
pub const PRESET_EXPLORATION: &str = "exploration";
pub const PRESET_EXPLORATION_TINY: &str = "exploration_tiny";
pub const PRESET_RECON_EXPLORE: &str = "recon_explore";
pub const ALL_PRESET_IDS: &[&str] = &[
    PRESET_EXPLORATION,
    PRESET_EXPLORATION_TINY,
    PRESET_RECON_EXPLORE,
];

impl TrainingScenario {
    /// Look up a named drill.
    pub fn preset(id: &str) -> Option<Self> {
        match id {
            PRESET_EXPLORATION => Some(Self::ExplorationDrill {
                countryside_count: Some(4),
                core_tile_count: None,
                hand_override: None,
                extra_cards: None,
                starting_move_points: None,
            }),
            PRESET_EXPLORATION_TINY => Some(Self::ExplorationDrill {
                countryside_count: Some(2),
                core_tile_count: None,
                hand_override: None,
                extra_cards: None,
                starting_move_points: None,
            }),
            // First Recon layout (8 countryside + 2 core + 1 city), no enemies,
            // march deck for unlimited movement, 1000 starting move points.
            PRESET_RECON_EXPLORE => Some(Self::ExplorationDrill {
                countryside_count: Some(8),
                core_tile_count: Some(2),
                hand_override: Some(vec![CARD_MARCH.into(); 5]),
                extra_cards: Some(vec![CARD_MARCH.into(); 20]),
                starting_move_points: Some(1000),
            }),
            _ => None,
        }
    }
}

// =============================================================================
// Setup result
// =============================================================================

/// Result from `create_training_game()` — everything needed to initialize a `SingleEnv`.
pub struct ScenarioSetupResult {
    pub state: GameState,
    pub undo_stack: UndoStack,
    pub action_set: LegalActionSet,
}

// =============================================================================
// Game creation
// =============================================================================

/// Create a game state configured for the given training scenario (base game).
pub fn create_training_game(
    seed: u32,
    hero: Hero,
    scenario: &TrainingScenario,
) -> ScenarioSetupResult {
    create_training_game_with_options(seed, hero, scenario, &[], false)
}

/// Create a game state configured for the given training scenario, enabled expansions,
/// and optional Shades of Tezla "Just Fame" variant.
///
/// Panics if the scenario configuration is invalid. Use
/// [`try_create_training_game_with_options`] for untrusted or user-supplied inputs.
pub fn create_training_game_with_options(
    seed: u32,
    hero: Hero,
    scenario: &TrainingScenario,
    enabled_expansions: &[ExpansionId],
    just_fame_variant: bool,
) -> ScenarioSetupResult {
    try_create_training_game_with_options(
        seed,
        hero,
        scenario,
        enabled_expansions,
        just_fame_variant,
        false,
    )
    .expect("invalid training scenario")
}

/// Fallible variant of [`create_training_game_with_options`] that returns
/// an error string instead of panicking on invalid drill inputs.
pub fn try_create_training_game_with_options(
    seed: u32,
    hero: Hero,
    scenario: &TrainingScenario,
    enabled_expansions: &[ExpansionId],
    just_fame_variant: bool,
    random_tile_orientation: bool,
) -> Result<ScenarioSetupResult, String> {
    try_create_training_game_for_scenario(
        seed,
        hero,
        mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE,
        scenario,
        enabled_expansions,
        just_fame_variant,
        random_tile_orientation,
    )
}

fn merge_enabled_expansions(target: &mut Vec<ExpansionId>, extra: &[ExpansionId]) {
    for &exp in extra {
        if !target.contains(&exp) {
            target.push(exp);
        }
    }
}

/// Validate a named scenario ID for solo play and return its resolved `ScenarioConfig`
/// with `enabled_expansions` merged onto the scenario's required expansions.
pub fn validate_solo_scenario_config(
    scenario_id: &str,
    enabled_expansions: &[ExpansionId],
) -> Result<ScenarioConfig, String> {
    let mut config = mk_data::scenarios::get_scenario(scenario_id)
        .ok_or_else(|| format!("Unknown scenario_id '{scenario_id}'."))?;
    if config.min_players > 1 {
        return Err(format!(
            "Scenario '{scenario_id}' requires {}-{} players, got 1.",
            config.min_players, config.max_players
        ));
    }
    merge_enabled_expansions(&mut config.enabled_expansions, enabled_expansions);
    Ok(config)
}

/// Fallible training game creation for an arbitrary solo scenario ID.
///
/// Validates `scenario_id` via `mk_data::scenarios::get_scenario`, rejects multiplayer-only
/// scenarios (`min_players > 1`), merges `enabled_expansions` onto the scenario's defaults,
/// and validates `TrainingScenario` drill parameters.
pub fn try_create_training_game_for_scenario(
    seed: u32,
    hero: Hero,
    scenario_id: &str,
    scenario: &TrainingScenario,
    enabled_expansions: &[ExpansionId],
    just_fame_variant: bool,
    random_tile_orientation: bool,
) -> Result<ScenarioSetupResult, String> {
    let mut scenario_config = validate_solo_scenario_config(scenario_id, enabled_expansions)?;
    scenario_config.just_fame_variant = just_fame_variant;
    scenario_config.random_tile_orientation = random_tile_orientation;

    match scenario {
        TrainingScenario::FullGame => Ok(setup_full_game(
            seed,
            hero,
            scenario_id,
            scenario_config,
        )),
        TrainingScenario::CombatDrill {
            enemy_tokens,
            is_fortified,
            hand_override,
            extra_cards,
            units,
            skills,
            crystals,
            player_level,
            city_color,
        } => {
            if scenario_config.starting_level > 1
                || scenario_config.volkare_return.is_some()
                || scenario_config.volkare_quest.is_some()
            {
                return Err(format!(
                    "CombatDrill is not supported with scenario '{scenario_id}' (requires level-1 non-Volkare scenario)."
                ));
            }
            let config = CombatDrillConfig {
                enemy_tokens,
                is_fortified: *is_fortified,
                hand_override: hand_override.as_deref(),
                extra_cards: extra_cards.as_deref(),
                units: units.as_deref(),
                skills: skills.as_deref(),
                crystals: crystals.as_ref(),
                player_level: *player_level,
                city_color: *city_color,
            };
            try_setup_combat_drill(seed, hero, scenario_id, scenario_config, &config)
        }
        TrainingScenario::ExplorationDrill {
            countryside_count,
            core_tile_count,
            hand_override,
            extra_cards,
            starting_move_points,
        } => {
            if scenario_config.map_shape == MapShape::Predefined
                || scenario_config.starting_level > 1
                || scenario_config.volkare_return.is_some()
                || scenario_config.volkare_quest.is_some()
                || !scenario_config.initial_faction_leader_levels.is_empty()
            {
                return Err(format!(
                    "ExplorationDrill is not supported with scenario '{scenario_id}' (requires level-1 non-predefined scenario without Volkare or faction leaders)."
                ));
            }
            let config = ExplorationDrillConfig {
                countryside_count: countryside_count.unwrap_or(4),
                core_tile_count: core_tile_count.unwrap_or(0),
                hand_override: hand_override.as_deref(),
                extra_cards: extra_cards.as_deref(),
                starting_move_points: *starting_move_points,
            };
            try_setup_exploration_drill(seed, hero, scenario_id, scenario_config, &config)
        }
    }
}

fn format_combat_error(err: CombatError) -> String {
    match err {
        CombatError::InvalidLeaderLevel { faction, level } =>
            format!("Invalid {faction:?} leader level {level}."),
        CombatError::MissingEnemyToken => "Combat entry has no enemy token.".to_string(),
        CombatError::UnknownEnemy(enemy_id) => format!("Unknown enemy '{enemy_id}'."),
        CombatError::NoEnemies => "CombatDrill requires at least one enemy token.".to_string(),
        CombatError::VolkareNotActive => "Volkare is not active.".to_string(),
        CombatError::InvalidVolkareTroop(token_id) => {
            format!("Invalid Volkare troop token '{}'.", token_id.as_str())
        }
    }
}

fn setup_full_game(
    seed: u32,
    hero: Hero,
    scenario_id: &str,
    scenario_config: ScenarioConfig,
) -> ScenarioSetupResult {
    let mut state = create_solo_game_with_scenario(seed, hero, scenario_config, scenario_id);
    place_initial_tiles(&mut state);
    let undo_stack = UndoStack::new();
    let action_set = filter_undo(enumerate_legal_actions_with_undo(&state, 0, &undo_stack));
    ScenarioSetupResult {
        state,
        undo_stack,
        action_set,
    }
}

struct CombatDrillConfig<'a> {
    enemy_tokens: &'a [String],
    is_fortified: bool,
    hand_override: Option<&'a [String]>,
    extra_cards: Option<&'a [String]>,
    units: Option<&'a [String]>,
    skills: Option<&'a [String]>,
    crystals: Option<&'a Crystals>,
    player_level: Option<u32>,
    city_color: Option<BasicManaColor>,
}

fn try_setup_combat_drill(
    seed: u32,
    hero: Hero,
    scenario_id: &str,
    scenario_config: ScenarioConfig,
    config: &CombatDrillConfig<'_>,
) -> Result<ScenarioSetupResult, String> {
    if let Some(level) = config.player_level {
        if !(1..=mk_data::levels::MAX_LEVEL).contains(&level) {
            return Err(format!(
                "CombatDrill player_level must be in 1..={}, got {level}.",
                mk_data::levels::MAX_LEVEL
            ));
        }
    }

    let mut state = create_solo_game_with_scenario(seed, hero, scenario_config, scenario_id);
    // Don't place initial tiles — no exploration in combat drills.

    if let Some(level) = config.player_level {
        let stats = mk_data::levels::get_level_stats(level);
        let player = &mut state.players[0];
        player.level = level;
        player.armor = stats.armor;
        player.hand_limit = stats.hand_limit;
        player.command_tokens = stats.command_slots;
    }

    // Extra cards: return hand to deck, add extras, reshuffle, redraw up to hand_limit.
    if let Some(card_names) = config.extra_cards {
        let player = &mut state.players[0];
        // Return current hand to deck
        player.deck.append(&mut player.hand);
        // Add extra cards to deck
        for name in card_names {
            player.deck.push(mk_types::ids::CardId::from(name.as_str()));
        }
        // Reshuffle the deck
        state.rng.shuffle(&mut state.players[0].deck);
        // Redraw hand_limit cards (or fewer if deck is smaller)
        let draw_count = state.players[0]
            .deck
            .len()
            .min(state.players[0].hand_limit as usize);
        for _ in 0..draw_count {
            if let Some(card) = state.players[0].deck.pop() {
                state.players[0].hand.push(card);
            }
        }
    } else if config.hand_override.is_none() {
        let player = &mut state.players[0];
        let needed = (player.hand_limit as usize).saturating_sub(player.hand.len());
        let draw_count = player.deck.len().min(needed);
        for _ in 0..draw_count {
            if let Some(card) = player.deck.pop() {
                player.hand.push(card);
            }
        }
    }

    // Crystals: additive, cap each color at 3.
    if let Some(c) = config.crystals {
        let player = &mut state.players[0];
        player.crystals.red = (player.crystals.red + c.red).min(3);
        player.crystals.blue = (player.crystals.blue + c.blue).min(3);
        player.crystals.green = (player.crystals.green + c.green).min(3);
        player.crystals.white = (player.crystals.white + c.white).min(3);
    }

    // Skip tactic selection → go straight to player turns.
    state.round_phase = RoundPhase::PlayerTurns;

    // 1-round game with RoundLimit end trigger.
    state.scenario_config.total_rounds = 1;
    state.scenario_config.end_trigger = ScenarioEndTrigger::RoundLimit;

    // Clear tile deck so exploration isn't possible.
    state.map.tile_deck = TileDeck::default();

    // Skills: grant skill IDs + push passive modifiers (before combat so passives are active).
    if let Some(skill_names) = config.skills {
        for name in skill_names {
            let skill_id = SkillId::from(name.as_str());
            state.players[0].skills.push(skill_id.clone());
            push_passive_skill_modifiers(&mut state, 0, &skill_id);
        }
    }

    // Units: create PlayerUnit for each, cap at MAX_UNITS.
    if let Some(unit_names) = config.units {
        for name in unit_names {
            if state.players[0].units.len() >= MAX_UNITS {
                eprintln!("[CombatDrill] units: MAX_UNITS ({MAX_UNITS}) reached, skipping {name:?}");
                break;
            }
            let unit_id = UnitId::from(name.as_str());
            let level = mk_data::units::get_unit(name.as_str())
                .map(|u| u.level)
                .unwrap_or(1);
            let instance_id =
                UnitInstanceId::from(format!("unit_{}", state.next_instance_counter));
            state.next_instance_counter += 1;
            let unit = PlayerUnit {
                instance_id,
                unit_id,
                level,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            };
            state.players[0].units.push(unit);
        }
    }

    // Convert token strings to CombatEnemyEntry and enter combat.
    // When `city_color` is set, mark drill enemies `is_required_for_conquest = true`
    // so `effective_city_colors_for_enemy()` applies authentic city bonuses.
    let is_city_garrison = config.city_color.is_some();
    let entries: Vec<CombatEnemyEntry> = config
        .enemy_tokens
        .iter()
        .map(|s| CombatEnemyEntry::encounter_only(EnemyTokenId::from(s.as_str()), is_city_garrison))
        .collect();

    let combat_hex = state.players[0].position;
    execute_enter_combat_entries(
        &mut state,
        0,
        &entries,
        config.is_fortified,
        combat_hex,
        EnterCombatOptions {
            city_color: config.city_color,
            ..EnterCombatOptions::default()
        },
    )
    .map_err(format_combat_error)?;

    // Apply hand override: move current hand back to deck, then pull specific cards.
    if let Some(card_names) = config.hand_override {
        let player = &mut state.players[0];
        // Return current hand to deck
        player.deck.append(&mut player.hand);
        // Pull requested cards from deck
        for name in card_names {
            if let Some(pos) = player.deck.iter().position(|c| c.as_str() == name.as_str()) {
                let card = player.deck.remove(pos);
                player.hand.push(card);
            } else {
                eprintln!("[CombatDrill] hand_override: card {name:?} not found in deck, skipping");
            }
        }
    }

    let undo_stack = UndoStack::new();
    let action_set = filter_undo(enumerate_legal_actions_with_undo(&state, 0, &undo_stack));
    Ok(ScenarioSetupResult {
        state,
        undo_stack,
        action_set,
    })
}

// =============================================================================
// Exploration drill
// =============================================================================

struct ExplorationDrillConfig<'a> {
    countryside_count: u32,
    core_tile_count: u32,
    hand_override: Option<&'a [String]>,
    extra_cards: Option<&'a [String]>,
    starting_move_points: Option<u32>,
}

fn try_setup_exploration_drill(
    seed: u32,
    hero: Hero,
    scenario_id: &str,
    scenario_config: ScenarioConfig,
    config: &ExplorationDrillConfig<'_>,
) -> Result<ScenarioSetupResult, String> {
    let max_countryside = mk_data::tiles::all_countryside_tiles().len() as u32;
    if config.countryside_count < 2 || config.countryside_count > max_countryside {
        return Err(format!(
            "ExplorationDrill countryside_count must be in 2..={max_countryside}, got {}.",
            config.countryside_count
        ));
    }
    let max_core = mk_data::tiles::all_non_city_core_tiles().len() as u32;
    if config.core_tile_count > max_core {
        return Err(format!(
            "ExplorationDrill core_tile_count must be in 0..={max_core}, got {}.",
            config.core_tile_count
        ));
    }

    let mut state = create_solo_game_with_scenario(seed, hero, scenario_config, scenario_id);

    // Override scenario config for a smaller exploration-only map.
    state.scenario_config.countryside_tile_count = config.countryside_count;
    state.scenario_config.core_tile_count = config.core_tile_count;
    state.scenario_config.city_tile_count = 1;
    state.scenario_config.end_trigger = ScenarioEndTrigger::CityRevealed;

    // Rebuild tile deck + slots for the reduced map.
    state.map.tile_deck =
        mk_data::tiles::create_tile_deck(&state.scenario_config, &mut state.rng);
    let total_tiles =
        1 + config.countryside_count + config.core_tile_count + 1; // starting + countryside + core + city
    state.map.tile_slots =
        generate_tile_slots(state.scenario_config.map_shape, total_tiles);

    // Skip tactic selection — auto-select a tactic so the UI shows end-turn.
    state.round_phase = RoundPhase::PlayerTurns;
    state.players[0].selected_tactic =
        Some(mk_types::ids::TacticId::from(mk_data::tactics::DAY_TACTIC_IDS[0]));

    // Grant starting move points if configured.
    if let Some(mp) = config.starting_move_points {
        state.players[0].move_points = mp;
    }

    // Drain all enemy token piles — no enemies will appear on revealed tiles.
    state.enemy_tokens.clear();

    // Place initial tiles (with empty enemy piles, no enemies are drawn).
    place_initial_tiles(&mut state);

    // Extra cards: return hand → add extras → reshuffle → redraw 5.
    if let Some(card_names) = config.extra_cards {
        let player = &mut state.players[0];
        player.deck.append(&mut player.hand);
        for name in card_names {
            player.deck.push(mk_types::ids::CardId::from(name.as_str()));
        }
        state.rng.shuffle(&mut state.players[0].deck);
        let draw_count = state.players[0].deck.len().min(5);
        for _ in 0..draw_count {
            if let Some(card) = state.players[0].deck.pop() {
                state.players[0].hand.push(card);
            }
        }
    }

    // Hand override: pull specific cards from deck into hand.
    if let Some(card_names) = config.hand_override {
        let player = &mut state.players[0];
        player.deck.append(&mut player.hand);
        for name in card_names {
            if let Some(pos) = player.deck.iter().position(|c| c.as_str() == name.as_str()) {
                let card = player.deck.remove(pos);
                player.hand.push(card);
            } else {
                eprintln!(
                    "[ExplorationDrill] hand_override: {name:?} not in deck, skipping"
                );
            }
        }
    }

    let undo_stack = UndoStack::new();
    let action_set = filter_undo(enumerate_legal_actions_with_undo(&state, 0, &undo_stack));
    Ok(ScenarioSetupResult {
        state,
        undo_stack,
        action_set,
    })
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_CRYSTALLIZE, CARD_DETERMINATION, CARD_FIREBALL, CARD_IMPROVISATION, CARD_RAGE,
        CARD_STAMINA,
    };
    use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_GUARDSMEN};
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::units::UNIT_PEASANTS;

    #[test]
    fn full_game_scenario_produces_valid_state() {
        let result = create_training_game(42, Hero::Arythea, &TrainingScenario::FullGame);
        assert!(!result.state.game_ended);
        assert!(!result.action_set.actions.is_empty());
    }

    #[test]
    fn combat_drill_starts_in_combat() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert!(result.state.combat.is_some(), "Should be in combat");
        assert_eq!(result.state.round_phase, RoundPhase::PlayerTurns);
        assert!(!result.action_set.actions.is_empty(), "Should have legal actions");
    }

    #[test]
    fn combat_drill_has_no_tile_deck() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert!(result.state.map.tile_deck.countryside.is_empty());
        assert!(result.state.map.tile_deck.core.is_empty());
    }

    #[test]
    fn combat_drill_fortified() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: true,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        let combat = result.state.combat.as_ref().unwrap();
        assert!(combat.is_at_fortified_site);
    }

    #[test]
    fn combat_drill_round_limit() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(result.state.scenario_config.total_rounds, 1);
        assert_eq!(
            result.state.scenario_config.end_trigger,
            ScenarioEndTrigger::RoundLimit
        );
    }

    #[test]
    fn combat_drill_hand_override() {
        // Arythea has 1 rage, 1 determination, 2 stamina in her deck
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: Some(vec![
                CARD_RAGE.to_string(),
                CARD_DETERMINATION.to_string(),
                CARD_STAMINA.to_string(),
            ]),
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        let hand: Vec<&str> = result.state.players[0].hand.iter().map(|c| c.as_str()).collect();
        assert_eq!(hand.len(), 3);
        assert_eq!(hand.iter().filter(|&&c| c == CARD_RAGE).count(), 1);
        assert_eq!(hand.iter().filter(|&&c| c == CARD_DETERMINATION).count(), 1);
        assert_eq!(hand.iter().filter(|&&c| c == CARD_STAMINA).count(), 1);
    }

    #[test]
    fn combat_drill_hand_override_missing_card_skipped() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: Some(vec![
                CARD_RAGE.to_string(),
                "nonexistent_card".to_string(),
            ]),
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        let hand: Vec<&str> = result.state.players[0].hand.iter().map(|c| c.as_str()).collect();
        // Only "rage" should be in hand, "nonexistent_card" skipped
        assert_eq!(hand.len(), 1);
        assert_eq!(hand[0], CARD_RAGE);
    }

    #[test]
    fn scenario_deserializes_from_json() {
        let json = r#"{"type":"CombatDrill","enemy_tokens":["diggers_1"],"is_fortified":false}"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        match scenario {
            TrainingScenario::CombatDrill {
                enemy_tokens,
                is_fortified,
                hand_override,
                ..
            } => {
                assert_eq!(enemy_tokens, vec![format_enemy_token_id(ENEMY_DIGGERS, 1)]);
                assert!(!is_fortified);
                assert!(hand_override.is_none());
            }
            _ => panic!("Expected CombatDrill"),
        }
    }

    #[test]
    fn scenario_deserializes_with_hand_override() {
        let json = r#"{"type":"CombatDrill","enemy_tokens":["diggers_1"],"is_fortified":false,"hand_override":["rage","rage","determination"]}"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        match scenario {
            TrainingScenario::CombatDrill {
                hand_override,
                ..
            } => {
                assert_eq!(
                    hand_override,
                    Some(vec![CARD_RAGE.to_string(), CARD_RAGE.to_string(), CARD_DETERMINATION.to_string()])
                );
            }
            _ => panic!("Expected CombatDrill"),
        }
    }

    #[test]
    fn full_game_deserializes_from_json() {
        let json = r#"{"type":"FullGame"}"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        assert!(matches!(scenario, TrainingScenario::FullGame));
    }

    #[test]
    fn combat_drill_extra_cards_in_deck() {
        // Arythea has 16 cards. Adding 3 extra cards should result in 19 total.
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: Some(vec![
                "assault".to_string(),
                CARD_CRYSTALLIZE.to_string(),
                CARD_IMPROVISATION.to_string(),
            ]),
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        let total = result.state.players[0].hand.len() + result.state.players[0].deck.len();
        // 16 base + 3 extra = 19 total cards
        assert_eq!(total, 19);
    }

    #[test]
    fn combat_drill_extra_cards_with_hand_override() {
        // Extra cards added to deck, then hand_override pulls specific cards.
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: Some(vec!["assault".to_string()]),
            extra_cards: Some(vec!["assault".to_string()]),
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        let hand: Vec<&str> = result.state.players[0].hand.iter().map(|c| c.as_str()).collect();
        assert_eq!(hand.len(), 1);
        assert_eq!(hand[0], "assault");
    }

    #[test]
    fn combat_drill_with_units() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: Some(vec![UNIT_PEASANTS.to_string()]),
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(result.state.players[0].units.len(), 1);
        assert_eq!(result.state.players[0].units[0].unit_id.as_str(), UNIT_PEASANTS);
        assert_eq!(result.state.players[0].units[0].state, mk_types::enums::UnitState::Ready);
    }

    #[test]
    fn combat_drill_with_skills() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: Some(vec!["resistance".to_string()]),
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert!(
            result.state.players[0].skills.iter().any(|s| s.as_str() == "resistance"),
            "Player should have the 'resistance' skill"
        );
    }

    #[test]
    fn combat_drill_with_crystals() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: Some(mk_types::state::Crystals {
                red: 1,
                blue: 2,
                green: 0,
                white: 1,
            }),
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(result.state.players[0].crystals.red, 1);
        assert_eq!(result.state.players[0].crystals.blue, 2);
        assert_eq!(result.state.players[0].crystals.green, 0);
        assert_eq!(result.state.players[0].crystals.white, 1);
    }

    #[test]
    fn combat_drill_crystals_capped_at_3() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: Some(mk_types::state::Crystals {
                red: 5,
                blue: 10,
                green: 3,
                white: 0,
            }),
            player_level: None,
            city_color: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(result.state.players[0].crystals.red, 3);
        assert_eq!(result.state.players[0].crystals.blue, 3);
        assert_eq!(result.state.players[0].crystals.green, 3);
        assert_eq!(result.state.players[0].crystals.white, 0);
    }

    // =========================================================================
    // ExplorationDrill tests
    // =========================================================================

    #[test]
    fn presets_set_up_their_own_maps() {
        // Countryside and core tiles still to explore; two countryside tiles
        // are already placed, and the core pile ends with the city.
        let cases = [
            (PRESET_EXPLORATION, 2, 1),
            (PRESET_EXPLORATION_TINY, 0, 1),
            (PRESET_RECON_EXPLORE, 6, 3),
        ];
        assert_eq!(cases.map(|(id, ..)| id), ALL_PRESET_IDS);
        for (id, countryside, core) in cases {
            let drill = TrainingScenario::preset(id).unwrap();
            let deck = create_training_game(42, Hero::Arythea, &drill).state.map.tile_deck;
            assert_eq!(
                (deck.countryside.len(), deck.core.len()),
                (countryside, core),
                "{id}"
            );
        }
        assert!(TrainingScenario::preset("no_such_drill").is_none());
    }

    #[test]
    fn recon_explore_preset_supplies_marches_and_movement() {
        let drill = TrainingScenario::preset(PRESET_RECON_EXPLORE).unwrap();
        let game = create_training_game(42, Hero::Arythea, &drill);
        let player = &game.state.players[0];
        assert_eq!(player.move_points, 1000);
        assert_eq!(player.hand.len(), 5);
        assert!(player.hand.iter().all(|card| card.as_str() == CARD_MARCH));
        let marches_in_deck = player
            .deck
            .iter()
            .filter(|card| card.as_str() == CARD_MARCH)
            .count();
        // The 20 extras and the hero's own two, less the five in hand.
        assert_eq!(marches_in_deck, 17);
    }

    #[test]
    fn exploration_drill_produces_valid_state() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert!(!result.state.game_ended);
        assert!(!result.action_set.actions.is_empty());
    }

    #[test]
    fn exploration_drill_no_combat() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert!(result.state.combat.is_none(), "Should not be in combat");
    }

    #[test]
    fn exploration_drill_empty_enemy_piles() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        let t = &result.state.enemy_tokens;
        assert!(t.green_draw.is_empty());
        assert!(t.green_discard.is_empty());
        assert!(t.red_draw.is_empty());
        assert!(t.red_discard.is_empty());
        assert!(t.brown_draw.is_empty());
        assert!(t.brown_discard.is_empty());
        assert!(t.violet_draw.is_empty());
        assert!(t.violet_discard.is_empty());
        assert!(t.gray_draw.is_empty());
        assert!(t.gray_discard.is_empty());
        assert!(t.white_draw.is_empty());
        assert!(t.white_discard.is_empty());
        assert!(t.faction_piles.is_empty());
    }

    #[test]
    fn exploration_drill_city_revealed_trigger() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(
            result.state.scenario_config.end_trigger,
            ScenarioEndTrigger::CityRevealed
        );
    }

    #[test]
    fn exploration_drill_tile_deck_size() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(2),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        // 2 countryside + 1 city in deck, minus whatever was placed as initial tiles
        let total_deck = result.state.map.tile_deck.countryside.len()
            + result.state.map.tile_deck.core.len();
        // Starting tile is pre-placed, so deck should have the remaining tiles
        assert!(total_deck <= 3, "Deck should be small: got {total_deck}");
    }

    #[test]
    fn exploration_drill_default_countryside_count() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: None, // defaults to 4
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(result.state.scenario_config.countryside_tile_count, 4);
    }

    #[test]
    fn exploration_drill_deserializes_from_json() {
        let json = r#"{"type":"ExplorationDrill"}"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        match scenario {
            TrainingScenario::ExplorationDrill {
                countryside_count,
                hand_override,
                extra_cards,
                ..
            } => {
                assert!(countryside_count.is_none());
                assert!(hand_override.is_none());
                assert!(extra_cards.is_none());
            }
            _ => panic!("Expected ExplorationDrill"),
        }
    }

    #[test]
    fn exploration_drill_deserializes_with_params() {
        let json = r#"{"type":"ExplorationDrill","countryside_count":2,"hand_override":["rage","stamina"]}"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        match scenario {
            TrainingScenario::ExplorationDrill {
                countryside_count,
                hand_override,
                ..
            } => {
                assert_eq!(countryside_count, Some(2));
                assert_eq!(
                    hand_override,
                    Some(vec![CARD_RAGE.to_string(), CARD_STAMINA.to_string()])
                );
            }
            _ => panic!("Expected ExplorationDrill"),
        }
    }

    #[test]
    fn exploration_drill_skips_tactic_selection() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let result = create_training_game(42, Hero::Arythea, &scenario);
        assert_eq!(result.state.round_phase, RoundPhase::PlayerTurns);
    }

    // =========================================================================
    // Backward compatibility tests
    // =========================================================================

    #[test]
    fn scenario_backward_compat_no_new_fields() {
        // Existing JSON without new fields should still deserialize.
        let json = r#"{"type":"CombatDrill","enemy_tokens":["diggers_1"],"is_fortified":false}"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        match scenario {
            TrainingScenario::CombatDrill {
                extra_cards,
                units,
                skills,
                crystals,
                ..
            } => {
                assert!(extra_cards.is_none());
                assert!(units.is_none());
                assert!(skills.is_none());
                assert!(crystals.is_none());
            }
            _ => panic!("Expected CombatDrill"),
        }
    }

    #[test]
    fn scenario_deserializes_with_all_new_fields() {
        let json = r#"{
            "type": "CombatDrill",
            "enemy_tokens": ["diggers_1"],
            "is_fortified": false,
            "extra_cards": ["assault"],
            "units": ["peasants"],
            "skills": ["resistance"],
            "crystals": {"red": 1, "blue": 0, "green": 2, "white": 0}
        }"#;
        let scenario: TrainingScenario = serde_json::from_str(json).unwrap();
        match scenario {
            TrainingScenario::CombatDrill {
                extra_cards,
                units,
                skills,
                crystals,
                ..
            } => {
                assert_eq!(extra_cards, Some(vec!["assault".to_string()]));
                assert_eq!(units, Some(vec![UNIT_PEASANTS.to_string()]));
                assert_eq!(skills, Some(vec!["resistance".to_string()]));
                let c = crystals.unwrap();
                assert_eq!(c.red, 1);
                assert_eq!(c.blue, 0);
                assert_eq!(c.green, 2);
                assert_eq!(c.white, 0);
            }
            _ => panic!("Expected CombatDrill"),
        }
    }

    // =========================================================================
    // Fallible setup validation tests (#1353)
    // =========================================================================

    #[test]
    fn try_combat_drill_rejects_empty_enemy_tokens() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: Vec::new(),
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let err = match try_create_training_game_with_options(
            42,
            Hero::Arythea,
            &scenario,
            &[],
            false,
            false,
        ) {
            Ok(_) => panic!("empty enemy_tokens must return Err"),
            Err(err) => err,
        };
        assert!(
            err.contains("at least one enemy token"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn try_combat_drill_rejects_unknown_enemy_token() {
        let scenario = TrainingScenario::CombatDrill {
            enemy_tokens: vec!["bogus_1".to_string()],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };
        let err = match try_create_training_game_with_options(
            42,
            Hero::Arythea,
            &scenario,
            &[],
            false,
            false,
        ) {
            Ok(_) => panic!("unknown enemy token must return Err"),
            Err(err) => err,
        };
        assert!(err.contains("bogus"), "unexpected error: {err}");
    }

    #[test]
    fn try_exploration_drill_rejects_out_of_bounds_tile_counts() {
        let max_countryside = mk_data::tiles::all_countryside_tiles().len() as u32;
        let max_core = mk_data::tiles::all_non_city_core_tiles().len() as u32;

        for bad_countryside in [0, 1, max_countryside + 1, 99] {
            let scenario = TrainingScenario::ExplorationDrill {
                countryside_count: Some(bad_countryside),
                core_tile_count: None,
                hand_override: None,
                extra_cards: None,
                starting_move_points: None,
            };
            let err = match try_create_training_game_with_options(
                42,
                Hero::Arythea,
                &scenario,
                &[],
                false,
                false,
            ) {
                Ok(_) => panic!("countryside_count={bad_countryside} must return Err"),
                Err(err) => err,
            };
            assert!(
                err.contains("countryside_count"),
                "unexpected error for {bad_countryside}: {err}"
            );
        }

        let bad_core_scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(2),
            core_tile_count: Some(max_core + 1),
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let err = match try_create_training_game_with_options(
            42,
            Hero::Arythea,
            &bad_core_scenario,
            &[],
            false,
            false,
        ) {
            Ok(_) => panic!("core_tile_count above max must return Err"),
            Err(err) => err,
        };
        assert!(err.contains("core_tile_count"), "unexpected error: {err}");
    }

    #[test]
    fn try_exploration_drill_accepts_boundary_tile_counts() {
        let max_countryside = mk_data::tiles::all_countryside_tiles().len() as u32;
        let max_core = mk_data::tiles::all_non_city_core_tiles().len() as u32;

        for (countryside, core) in [(2, 0), (max_countryside, max_core)] {
            let scenario = TrainingScenario::ExplorationDrill {
                countryside_count: Some(countryside),
                core_tile_count: Some(core),
                hand_override: None,
                extra_cards: None,
                starting_move_points: None,
            };
            let result = try_create_training_game_with_options(
                42,
                Hero::Arythea,
                &scenario,
                &[],
                false,
                false,
            )
            .expect("boundary tile counts should succeed");
            assert_eq!(result.state.scenario_config.countryside_tile_count, countryside);
            assert_eq!(result.state.scenario_config.core_tile_count, core);
        }
    }

    #[test]
    fn try_exploration_drill_applies_random_tile_orientation_before_initial_placement() {
        let scenario = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: Some(0),
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let mut saw_nonzero = false;
        for seed in 1..20u32 {
            let disabled = try_create_training_game_with_options(
                seed,
                Hero::Arythea,
                &scenario,
                &[],
                false,
                false,
            )
            .unwrap();
            assert!(!disabled.state.scenario_config.random_tile_orientation);
            assert!(disabled.state.map.tiles.iter().all(|t| t.rotation == 0));

            let enabled = try_create_training_game_with_options(
                seed,
                Hero::Arythea,
                &scenario,
                &[],
                false,
                true,
            )
            .unwrap();
            assert!(enabled.state.scenario_config.random_tile_orientation);
            assert_eq!(enabled.state.map.tiles[0].rotation, 0);
            if enabled.state.map.tiles[1..].iter().any(|t| t.rotation != 0) {
                saw_nonzero = true;
            }
        }
        assert!(
            saw_nonzero,
            "expected ExplorationDrill initial tiles to rotate when random_tile_orientation is true"
        );
    }

    // =========================================================================
    // Multi-scenario & expansion validation tests (#1672)
    // =========================================================================

    #[test]
    fn try_create_training_game_for_scenario_supports_solo_conquest() {
        let result = try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            &TrainingScenario::FullGame,
            &[],
            false,
            false,
        )
        .expect("solo_conquest should succeed");
        assert_eq!(result.state.scenario_config.total_rounds, 6);
        assert_eq!(result.state.scenario_config.city_tile_count, 2);
        assert!(result.state.scenario_config.skills_enabled);
        assert!(result.state.scenario_config.elite_units_enabled);
        assert!(!result.action_set.actions.is_empty());
    }

    #[test]
    fn try_create_training_game_for_scenario_rejects_unknown_and_multiplayer() {
        let unknown_err = try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            "nonexistent_scenario",
            &TrainingScenario::FullGame,
            &[],
            false,
            false,
        )
        .err()
        .expect("unknown scenario_id must return Err");
        assert!(unknown_err.contains("Unknown scenario_id"), "{unknown_err}");

        let mp_err = try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_FULL_CONQUEST_2P,
            &TrainingScenario::FullGame,
            &[],
            false,
            false,
        )
        .err()
        .expect("multiplayer scenario must return Err");
        assert!(mp_err.contains("requires 2-2 players"), "{mp_err}");
    }

    #[test]
    fn validate_solo_scenario_config_merges_expansions_without_dropping_defaults() {
        let base = validate_solo_scenario_config(
            mk_data::scenarios::SCENARIO_VOLKARES_RETURN_1P,
            &[],
        )
        .expect("volkares_return_1p should succeed");
        assert!(base.enabled_expansions.contains(&ExpansionId::LostLegion));

        let merged = validate_solo_scenario_config(
            mk_data::scenarios::SCENARIO_VOLKARES_RETURN_1P,
            &[ExpansionId::LostLegion, ExpansionId::Krang],
        )
        .expect("merging expansions should succeed");
        assert_eq!(
            merged.enabled_expansions,
            vec![ExpansionId::LostLegion, ExpansionId::Krang]
        );
    }

    #[test]
    fn all_solo_scenarios_initialize_with_legal_actions() {
        for &scenario_id in mk_data::scenarios::ALL_SCENARIO_IDS {
            let cfg = mk_data::scenarios::get_scenario(scenario_id).unwrap();
            if cfg.min_players > 1 {
                continue;
            }
            let result = try_create_training_game_for_scenario(
                42,
                Hero::Wolfhawk,
                scenario_id,
                &TrainingScenario::FullGame,
                &[],
                false,
                false,
            )
            .unwrap_or_else(|e| panic!("solo scenario {scenario_id} failed: {e}"));
            assert!(
                !result.action_set.actions.is_empty(),
                "solo scenario {scenario_id} has no legal actions"
            );
        }
    }

    #[test]
    fn drills_reject_incompatible_scenarios_and_allow_solo_conquest() {
        let explore = TrainingScenario::ExplorationDrill {
            countryside_count: Some(4),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let combat = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: false,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: None,
            city_color: None,
        };

        // Solo Conquest works cleanly with both drills.
        assert!(try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            &explore,
            &[],
            false,
            false,
        )
        .is_ok());
        assert!(try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            &combat,
            &[],
            false,
            false,
        )
        .is_ok());

        // Incompatible scenarios return Err instead of producing broken state.
        for bad_explore_id in [
            mk_data::scenarios::SCENARIO_VOLKARES_QUEST_1P,
            mk_data::scenarios::SCENARIO_VOLKARES_RETURN_1P,
            mk_data::scenarios::SCENARIO_LOST_RELIC_SOLO,
            mk_data::scenarios::SCENARIO_LIFE_AND_DEATH_SOLO,
        ] {
            assert!(
                try_create_training_game_for_scenario(
                    42,
                    Hero::Arythea,
                    bad_explore_id,
                    &explore,
                    &[],
                    false,
                    false,
                )
                .is_err(),
                "ExplorationDrill should reject incompatible scenario {bad_explore_id}"
            );
        }
        for bad_combat_id in [
            mk_data::scenarios::SCENARIO_LOST_RELIC_SOLO,
            mk_data::scenarios::SCENARIO_VOLKARES_RETURN_1P,
            mk_data::scenarios::SCENARIO_VOLKARES_QUEST_1P,
        ] {
            assert!(
                try_create_training_game_for_scenario(
                    42,
                    Hero::Arythea,
                    bad_combat_id,
                    &combat,
                    &[],
                    false,
                    false,
                )
                .is_err(),
                "CombatDrill should reject incompatible scenario {bad_combat_id}"
            );
        }

        // Unknown scenario_id fails before drill param validation.
        let invalid_explore = TrainingScenario::ExplorationDrill {
            countryside_count: Some(0),
            core_tile_count: None,
            hand_override: None,
            extra_cards: None,
            starting_move_points: None,
        };
        let err = try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            "bogus_scenario",
            &invalid_explore,
            &[],
            false,
            false,
        )
        .err()
        .expect("unknown scenario must fail");
        assert!(err.contains("Unknown scenario_id"), "{err}");
    }

    #[test]
    fn combat_drill_applies_player_level_hand_limit_and_city_color() {
        let payload = serde_json::json!({
            "type": "CombatDrill",
            "enemy_tokens": [format_enemy_token_id(ENEMY_GUARDSMEN, 1)],
            "is_fortified": true,
            "extra_cards": [CARD_FIREBALL],
            "player_level": 8,
            "city_color": BasicManaColor::Blue
        });
        let scenario: TrainingScenario = serde_json::from_value(payload).unwrap();
        let result = try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            &scenario,
            &[],
            false,
            false,
        )
        .expect("level 8 blue city drill should succeed");

        let player = &result.state.players[0];
        assert_eq!(player.level, 8);
        assert_eq!(player.fame, 0);
        assert_eq!(player.armor, 4);
        assert_eq!(player.hand_limit, 6);
        assert_eq!(player.command_tokens, 4);
        assert_eq!(player.hand.len(), 6);
        assert_eq!(
            result.state.combat.as_ref().unwrap().city_color,
            Some(BasicManaColor::Blue)
        );
    }

    #[test]
    fn combat_drill_applies_player_level_without_extra_cards_and_rejects_invalid_level() {
        let lvl5 = TrainingScenario::CombatDrill {
            enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
            is_fortified: true,
            hand_override: None,
            extra_cards: None,
            units: None,
            skills: None,
            crystals: None,
            player_level: Some(5),
            city_color: Some(BasicManaColor::White),
        };
        let res = try_create_training_game_for_scenario(
            42,
            Hero::Arythea,
            mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
            &lvl5,
            &[],
            false,
            false,
        )
        .expect("level 5 white city drill should succeed");
        let p = &res.state.players[0];
        assert_eq!((p.level, p.fame, p.armor, p.hand_limit, p.command_tokens), (5, 0, 3, 6, 3));
        assert_eq!(p.hand.len(), 6);
        assert_eq!(
            res.state.combat.as_ref().unwrap().city_color,
            Some(BasicManaColor::White)
        );

        for bad_level in [0, 11] {
            let invalid = TrainingScenario::CombatDrill {
                enemy_tokens: vec![format_enemy_token_id(ENEMY_DIGGERS, 1)],
                is_fortified: false,
                hand_override: None,
                extra_cards: None,
                units: None,
                skills: None,
                crystals: None,
                player_level: Some(bad_level),
                city_color: None,
            };
            let err = try_create_training_game_for_scenario(
                42,
                Hero::Arythea,
                mk_data::scenarios::SCENARIO_SOLO_CONQUEST,
                &invalid,
                &[],
                false,
                false,
            )
            .err()
            .expect("out-of-range player_level must fail");
            assert!(err.contains("player_level"), "{err}");
        }
    }
}
