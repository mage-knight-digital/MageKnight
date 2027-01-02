//! Vectorized environment for RL training with Rayon parallelism.
//!
//! Runs N independent game environments in parallel, batching their
//! observations for efficient neural network forward passes.

pub mod batch_output;
pub mod batch_output_v2;
pub mod training_scenario;

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rayon::prelude::*;

use mk_data::cards::CARD_WOUND;
use mk_data::heroes::ALL_HEROES;
use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
use mk_engine::action_pipeline::{apply_legal_action, ApplyError};
use mk_engine::combat_search::{
    combat_resolution_cache_hash, search_combat, search_combat_greedy,
    CombatSearchConfig, GreedyCombatConfig, GreedyCombatError,
    DEFAULT_GREEDY_COMBAT_NODE_LIMIT, MAX_GREEDY_COMBAT_NODE_LIMIT,
};
use mk_engine::commerce_search::{search_commerce, CommerceSearchConfig};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::scoring::{
    calculate_final_scores, calculate_solo_live_score, conquered_city_count,
    count_player_cards_and_wounds, count_player_deed_card_types, count_player_wounds,
    SoloLiveScore,
};
use mk_engine::undo::UndoStack;
use mk_features::{EncodedStep, EncodedStepV2};
use mk_types::enums::{Hero, UnitState};
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::scoring::{AchievementCategory, ExpansionId};
use mk_types::state::{GameState, PlayerFlags};

pub use training_scenario::TrainingScenario;
use training_scenario::{
    try_create_training_game_for_scenario, validate_solo_scenario_config,
};

/// Remove Undo from an action set — RL agents should not use undo.
fn filter_undo(mut action_set: LegalActionSet) -> LegalActionSet {
    action_set.actions.retain(|a| !matches!(a, LegalAction::Undo));
    action_set
}

use batch_output::BatchOutput;
use batch_output_v2::BatchOutputV2;

/// Feature encoder version emitted by [`VecEnv`] batching and truncation bootstraps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncoderVersion {
    /// Legacy v1 per-pool feature layout (`FEATURE_ENCODING_VERSION`).
    #[default]
    V1,
    /// Pre-unified flat entity sequence + entity-pointer layout (`FEATURE_ENCODING_VERSION_V2`).
    V2,
}

/// Episode is still active after the step.
pub const TERMINATION_CAUSE_ONGOING: i32 = 0;
/// Episode reached a real game ending.
pub const TERMINATION_CAUSE_NATURAL_END: i32 = 1;
/// Episode was cut because it still had zero fame at the configured early threshold.
pub const TERMINATION_CAUSE_EARLY_ZERO_FAME: i32 = 2;
/// Episode reached the environment's hard maximum step count.
pub const TERMINATION_CAUSE_HARD_LIMIT: i32 = 3;
/// The engine returned an error or panicked while applying the action.
pub const TERMINATION_CAUSE_ENGINE_FAILURE: i32 = 4;

// =============================================================================
// Search states — isolated hypothetical futures for planning clients
// =============================================================================

/// Language-binding name for production-Oracle search stepping.
pub const SEARCH_COMBAT_MODE_FULL_ORACLE: &str = "full_oracle";
/// Language-binding name for greedy cheap-combat search stepping.
pub const SEARCH_COMBAT_MODE_CHEAP: &str = "cheap";
/// Separator used by the tunable `cheap:<node_limit>` language-binding form.
pub const SEARCH_COMBAT_MODE_PARAMETER_SEPARATOR: char = ':';
/// Default node budget used by the plain `cheap` mode.
pub const SEARCH_COMBAT_CHEAP_DEFAULT_NODE_LIMIT: u64 = DEFAULT_GREEDY_COMBAT_NODE_LIMIT;
/// Hard safety ceiling accepted by `cheap:<node_limit>`.
pub const SEARCH_COMBAT_CHEAP_MAX_NODE_LIMIT: u64 = MAX_GREEDY_COMBAT_NODE_LIMIT;

/// Controls how a hypothetical search step handles combat entered by that step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchCombatMode {
    /// Resolve combat with the same bounded DFS configuration as the real environment.
    FullOracle,
    /// Greedy resolver using the default strict node budget.
    Cheap,
    /// Greedy resolver with a caller-selected strict node budget.
    CheapWithNodeLimit(u64),
}

impl SearchCombatMode {
    fn cheap_node_limit(self) -> Option<u64> {
        match self {
            Self::FullOracle => None,
            Self::Cheap => Some(DEFAULT_GREEDY_COMBAT_NODE_LIMIT),
            Self::CheapWithNodeLimit(node_limit) => Some(node_limit),
        }
    }
}

impl std::str::FromStr for SearchCombatMode {
    type Err = SearchStateError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            SEARCH_COMBAT_MODE_FULL_ORACLE => Ok(Self::FullOracle),
            SEARCH_COMBAT_MODE_CHEAP => Ok(Self::Cheap),
            _ => {
                let prefix = format!(
                    "{SEARCH_COMBAT_MODE_CHEAP}{SEARCH_COMBAT_MODE_PARAMETER_SEPARATOR}"
                );
                let Some(raw_limit) = value.strip_prefix(&prefix) else {
                    return Err(SearchStateError::InvalidCombatMode(value.to_owned()));
                };
                let node_limit = raw_limit.parse::<u64>().map_err(|_| {
                    SearchStateError::InvalidCombatMode(value.to_owned())
                })?;
                if node_limit == 0 || node_limit > MAX_GREEDY_COMBAT_NODE_LIMIT {
                    return Err(SearchStateError::InvalidCheapCombatNodeLimit {
                        requested: node_limit,
                        maximum: MAX_GREEDY_COMBAT_NODE_LIMIT,
                    });
                }
                Ok(Self::CheapWithNodeLimit(node_limit))
            }
        }
    }
}

/// Process-unique opaque identifier for a standalone hypothetical state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SearchHandle(u64);

impl SearchHandle {
    /// Convert this opaque handle to its language-binding transport representation.
    pub fn as_u64(self) -> u64 {
        self.0
    }

    /// Reconstruct a handle received through a language binding.
    pub fn from_u64(raw: u64) -> Self {
        Self(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStateError {
    InvalidEnvironmentIndex { index: usize, num_envs: usize },
    EmptyBatch,
    UnknownHandle(SearchHandle),
    LengthMismatch { handles: usize, actions: usize },
    InvalidActionIndex {
        handle: SearchHandle,
        index: usize,
        action_count: usize,
    },
    ApplyFailed {
        handle: SearchHandle,
        message: String,
    },
    EnginePanicked {
        handle: SearchHandle,
        message: String,
    },
    CombatResolutionFailed {
        handle: SearchHandle,
        message: String,
    },
    InvalidCombatMode(String),
    InvalidCheapCombatNodeLimit { requested: u64, maximum: u64 },
}

impl fmt::Display for SearchStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEnvironmentIndex { index, num_envs } => write!(
                f, "environment index {index} is out of range for {num_envs} environments"
            ),
            Self::EmptyBatch => write!(f, "search handle batch must not be empty"),
            Self::UnknownHandle(handle) => write!(
                f, "unknown or dropped search handle {}", handle.as_u64()
            ),
            Self::LengthMismatch { handles, actions } => write!(
                f, "handles length {handles} does not match actions length {actions}"
            ),
            Self::InvalidActionIndex { handle, index, action_count } => write!(
                f,
                "action index {index} is out of range for search handle {} with {action_count} actions",
                handle.as_u64(),
            ),
            Self::ApplyFailed { handle, message } => write!(
                f, "search step failed for handle {}: {message}", handle.as_u64()
            ),
            Self::EnginePanicked { handle, message } => write!(
                f, "search step panicked for handle {}: {message}", handle.as_u64()
            ),
            Self::CombatResolutionFailed { handle, message } => write!(
                f,
                "cheap combat resolution failed for handle {}: {message}",
                handle.as_u64()
            ),
            Self::InvalidCombatMode(mode) => write!(
                f,
                "invalid search combat mode {mode:?}; expected {SEARCH_COMBAT_MODE_FULL_ORACLE:?}, {SEARCH_COMBAT_MODE_CHEAP:?}, or {SEARCH_COMBAT_MODE_CHEAP:?}:<node_limit>",
            ),
            Self::InvalidCheapCombatNodeLimit { requested, maximum } => write!(
                f,
                "cheap combat node limit {requested} is invalid; expected 1..={maximum}"
            ),
        }
    }
}

impl std::error::Error for SearchStateError {}

#[derive(Debug)]
struct SearchState {
    state: GameState,
    action_set: LegalActionSet,
}

static NEXT_SEARCH_HANDLE: AtomicU64 = AtomicU64::new(1);

fn next_search_handle() -> SearchHandle {
    SearchHandle(NEXT_SEARCH_HANDLE.fetch_add(1, Ordering::Relaxed))
}

/// Clone a true engine state into an independently owned search state.
///
/// # Hidden-information warning
///
/// This clones the complete `GameState`, including true RNG state, deck order, token
/// piles, and other information hidden from the policy observation. A planner using
/// these roots can therefore exploit hidden future information.
///
/// TODO(search-determinization): add a caller-selected determinization/masking transform
/// here before the clone enters the search registry. Until then, search is omniscient.
fn clone_true_state_for_search(state: &GameState) -> GameState {
    state.clone()
}

/// Dump a game state + action history to `training/crashes/` for reproduction.
///
/// Writes two files:
/// - `crash_{seed}_{step}_state.json` — full game state at the point of failure
/// - `crash_{seed}_{step}_actions.json` — seed, hero, scenario_id, and the exact
///   LegalAction sequence applied (for replaying in a Rust test)
fn dump_crash_replay(
    state: &GameState,
    seed: u32,
    hero: Hero,
    scenario_id: &str,
    step: u64,
    action_history: &[LegalAction],
) {
    let dir = PathBuf::from("training/crashes");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("[VecEnv] failed to create crash dir: {e}");
        return;
    }

    // Dump game state
    let state_path = dir.join(format!("crash_{seed}_{step}_state.json"));
    match serde_json::to_string(state) {
        Ok(json) => match std::fs::write(&state_path, &json) {
            Ok(()) => eprintln!("[VecEnv] state dumped to {}", state_path.display()),
            Err(e) => eprintln!("[VecEnv] failed to write state dump: {e}"),
        },
        Err(e) => eprintln!("[VecEnv] failed to serialize state: {e}"),
    }

    // Dump action replay (seed + hero + scenario_id + action history as JSON)
    let replay_path = dir.join(format!("crash_{seed}_{step}_actions.json"));
    let replay = serde_json::json!({
        "seed": seed,
        "hero": hero,
        "scenario_id": scenario_id,
        "step": step,
        "action_count": action_history.len(),
        "actions": action_history,
    });
    match serde_json::to_string_pretty(&replay) {
        Ok(json) => match std::fs::write(&replay_path, &json) {
            Ok(()) => eprintln!("[VecEnv] action replay dumped to {}", replay_path.display()),
            Err(e) => eprintln!("[VecEnv] failed to write replay dump: {e}"),
        },
        Err(e) => eprintln!("[VecEnv] failed to serialize replay: {e}"),
    }
}

// =============================================================================
// HeroSelection — deterministic per-env hero selection
// =============================================================================

/// Strategy for choosing each environment's hero on creation and reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroSelection {
    /// Use the same fixed hero for every environment and reset.
    Fixed(Hero),
    /// Deterministically rotate across all 7 heroes in `ALL_HEROES` by seed.
    ///
    /// WHY: Always rotating across all 7 heroes even on base-game scenarios
    /// matches historical RL training and gives a single policy broad hero
    /// generalization across Solo Conquest without requiring expansion flags.
    RandomAll,
}

impl HeroSelection {
    /// Deterministically resolve the hero for `seed`.
    pub fn hero_for_seed(self, seed: u32) -> Hero {
        match self {
            Self::Fixed(hero) => hero,
            Self::RandomAll => ALL_HEROES[(seed as usize) % ALL_HEROES.len()],
        }
    }
}

// =============================================================================
// SingleEnv — one game instance
// =============================================================================

struct SingleEnv {
    state: GameState,
    undo_stack: UndoStack,
    action_set: LegalActionSet,
    step_count: u64,
    seed: u32,
    hero_selection: HeroSelection,
    hero: Hero,
    max_steps: u64,
    scenario_id: String,
    enabled_expansions: Vec<ExpansionId>,
    scenario: TrainingScenario,
    /// Set of hex coordinates the player has visited (for exploration bonus).
    visited_hexes: std::collections::BTreeSet<(i32, i32)>,
    /// Hex coordinates visited this turn (for backtracking penalty).
    turn_hexes: std::collections::BTreeSet<(i32, i32)>,
    /// When true, auto-resolve combat via exhaustive search oracle.
    combat_oracle: bool,
    /// When true, auto-resolve commerce interactions via search oracle.
    commerce_oracle: bool,
    /// If > 0, terminate early when fame == 0 after this many steps.
    early_term_fame_step: u64,
    /// History of actual LegalActions applied (for crash reproduction).
    action_history: Vec<LegalAction>,
    /// Cached post-step live score so `step_batch` computes `calculate_solo_live_score` once per step.
    last_live_score: SoloLiveScore,
}

impl SingleEnv {
    fn try_new(seed: u32, config: &VecEnvConfig) -> Result<Self, String> {
        let hero = config.hero_selection.hero_for_seed(seed);
        let result = try_create_training_game_for_scenario(
            seed,
            hero,
            &config.scenario_id,
            &config.scenario,
            &config.enabled_expansions,
            false,
            false,
        )?;
        // Seed visited_hexes and turn_hexes with starting position
        let mut visited_hexes = std::collections::BTreeSet::new();
        let mut turn_hexes = std::collections::BTreeSet::new();
        if let Some(pos) = result.state.players[0].position {
            visited_hexes.insert((pos.q, pos.r));
            turn_hexes.insert((pos.q, pos.r));
        }
        let last_live_score = calculate_solo_live_score(&result.state);
        Ok(Self {
            state: result.state,
            // RL strips LegalAction::Undo; use checkpoint-only tracking to avoid full
            // GameState::clone() snapshots on every reversible step while leaving
            // `training_scenario` helpers snapshot-backed for interactive mk-server drills.
            undo_stack: UndoStack::new_checkpoint_tracker(),
            action_set: result.action_set,
            step_count: 0,
            seed,
            hero_selection: config.hero_selection,
            hero,
            max_steps: config.max_steps,
            scenario_id: config.scenario_id.clone(),
            enabled_expansions: config.enabled_expansions.clone(),
            scenario: config.scenario.clone(),
            visited_hexes,
            turn_hexes,
            combat_oracle: config.combat_oracle,
            commerce_oracle: config.commerce_oracle,
            early_term_fame_step: config.early_term_fame_step,
            action_history: Vec::new(),
            last_live_score,
        })
    }

    fn reset(&mut self, new_seed: u32) {
        self.seed = new_seed;
        self.hero = self.hero_selection.hero_for_seed(new_seed);
        let result = try_create_training_game_for_scenario(
            new_seed,
            self.hero,
            &self.scenario_id,
            &self.scenario,
            &self.enabled_expansions,
            false,
            false,
        )
        .expect("previously validated scenario must remain valid on reset");
        self.state = result.state;
        self.undo_stack = UndoStack::new_checkpoint_tracker();
        self.action_set = result.action_set;
        self.step_count = 0;
        self.visited_hexes.clear();
        self.turn_hexes.clear();
        if let Some(pos) = self.state.players[0].position {
            self.visited_hexes.insert((pos.q, pos.r));
            self.turn_hexes.insert((pos.q, pos.r));
        }
        self.action_history.clear();
        self.refresh_live_score();
    }

    fn refresh_live_score(&mut self) {
        self.last_live_score = calculate_solo_live_score(&self.state);
    }

    fn fame(&self) -> i32 {
        self.state.players[0].fame
    }

    fn wound_count(&self) -> i32 {
        self.state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count() as i32
    }

    fn non_wound_hand_size(&self) -> i32 {
        self.state.players[0]
            .hand
            .iter()
            .filter(|c| c.as_str() != CARD_WOUND)
            .count() as i32
    }

    /// Total wound cards across all owned card zones.
    fn full_deck_wound_count(&self) -> i32 {
        count_player_wounds(&self.state.players[0]) as i32
    }

    /// Total cards across all owned card zones.
    fn full_deck_card_count(&self) -> i32 {
        count_player_cards_and_wounds(&self.state.players[0]).0 as i32
    }

    /// Check if the player is on a hex they haven't visited before.
    /// If so, record it and return true.
    fn check_new_hex(&mut self) -> bool {
        if let Some(pos) = self.state.players[0].position {
            self.visited_hexes.insert((pos.q, pos.r))
        } else {
            false
        }
    }

    /// Check if the player backtracked (moved to a hex already visited this turn).
    /// Updates turn_hexes. On EndTurn, clears for the new turn.
    fn check_backtrack(&mut self, position_before: Option<(i32, i32)>, was_end_turn: bool) -> bool {
        if let Some(pos) = self.state.players[0].position {
            let coords = (pos.q, pos.r);
            if was_end_turn {
                self.turn_hexes.clear();
                self.turn_hexes.insert(coords);
                return false;
            }
            let moved = position_before != Some(coords);
            let backtracked = moved && self.turn_hexes.contains(&coords);
            self.turn_hexes.insert(coords);
            backtracked
        } else {
            false
        }
    }

    fn is_done(&self) -> bool {
        if self.state.game_ended || self.step_count >= self.max_steps {
            return true;
        }
        // Early termination: if fame == 0 after N steps, episode is going nowhere
        if self.early_term_fame_step > 0
            && self.step_count >= self.early_term_fame_step
            && self.state.players[0].fame == 0
        {
            return true;
        }
        false
    }

    fn termination_cause(&self, panicked: bool) -> i32 {
        if panicked {
            TERMINATION_CAUSE_ENGINE_FAILURE
        } else if self.state.game_ended {
            TERMINATION_CAUSE_NATURAL_END
        } else if self.step_count >= self.max_steps {
            TERMINATION_CAUSE_HARD_LIMIT
        } else if self.early_term_fame_step > 0
            && self.step_count >= self.early_term_fame_step
            && self.state.players[0].fame == 0
        {
            TERMINATION_CAUSE_EARLY_ZERO_FAME
        } else {
            TERMINATION_CAUSE_ONGOING
        }
    }

    /// Auto-resolve combat using the exhaustive search oracle.
    /// Replays the optimal action sequence, falling back to action[0] if needed.
    fn resolve_combat_oracle(&mut self) {
        let config = CombatSearchConfig {
            node_limit: 1_000_000,
            seed_rollouts: 500,
            ..CombatSearchConfig::default()
        };
        let result = search_combat(&self.state, &config);

        // Replay optimal actions from the search result
        for action in &result.actions {
            if self.state.combat.is_none() || self.state.game_ended {
                break;
            }
            let epoch = self.state.action_epoch;
            let _ = apply_legal_action(&mut self.state, &mut self.undo_stack, 0, action, epoch);
        }

        // Fallback: if combat didn't fully resolve, pick EndCombatPhase or EndTurn
        // to cleanly exit. Avoid picking card plays after all enemies are defeated.
        while self.state.combat.is_some() && !self.state.game_ended {
            let actions = mk_engine::legal_actions::enumerate_legal_actions_with_undo(
                &self.state,
                0,
                &self.undo_stack,
            );
            if actions.actions.is_empty() {
                break;
            }
            let epoch = actions.epoch;
            let fallback_idx = actions
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::EndCombatPhase))
                .or_else(|| {
                    actions
                        .actions
                        .iter()
                        .position(|a| matches!(a, LegalAction::EndTurn))
                })
                .unwrap_or(0);
            let action = actions.actions[fallback_idx].clone();
            let _ = apply_legal_action(&mut self.state, &mut self.undo_stack, 0, &action, epoch);
        }

        // Re-enumerate legal actions after combat resolution
        let new_actions =
            enumerate_legal_actions_with_undo(&self.state, 0, &self.undo_stack);
        self.action_set = filter_undo(new_actions);
    }

    /// Auto-resolve commerce interaction using search oracle.
    /// Replays the optimal card play + purchase sequence, falling back to EndTurn if needed.
    fn resolve_commerce_oracle(&mut self) {
        let config = CommerceSearchConfig {
            node_limit: 500_000,
            seed_rollouts: 200,
            ..CommerceSearchConfig::default()
        };
        let result = search_commerce(&self.state, &config);

        // Replay optimal actions from the search result
        for action in &result.actions {
            if !self.state.players[0]
                .flags
                .contains(PlayerFlags::IS_INTERACTING)
                || self.state.game_ended
                || self.state.combat.is_some()
            {
                break;
            }
            let epoch = self.state.action_epoch;
            let _ = apply_legal_action(&mut self.state, &mut self.undo_stack, 0, action, epoch);
        }

        // Fallback: if interaction didn't end, EndTurn to exit
        if self.state.players[0]
            .flags
            .contains(PlayerFlags::IS_INTERACTING)
            && !self.state.game_ended
        {
            let actions =
                enumerate_legal_actions_with_undo(&self.state, 0, &self.undo_stack);
            if let Some(end_turn_idx) = actions
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::EndTurn))
            {
                let action = actions.actions[end_turn_idx].clone();
                let epoch = actions.epoch;
                let _ = apply_legal_action(
                    &mut self.state,
                    &mut self.undo_stack,
                    0,
                    &action,
                    epoch,
                );
            }
        }

        // Re-enumerate legal actions after commerce resolution
        let new_actions =
            enumerate_legal_actions_with_undo(&self.state, 0, &self.undo_stack);
        self.action_set = filter_undo(new_actions);
    }

    fn action_count(&self) -> usize {
        self.action_set.actions.len()
    }

    fn encode(&self) -> EncodedStep {
        mk_features::encode_step(&self.state, 0, &self.action_set)
    }

    fn encode_v2(&self) -> EncodedStepV2 {
        mk_features::encode_step_v2(&self.state, 0, &self.action_set.actions)
    }

    fn ends_on_combat_exit(&self) -> bool {
        matches!(self.scenario, TrainingScenario::CombatDrill { .. })
    }

    /// Apply an action by index. Returns (game_ended, panicked, clamped_index).
    fn step(&mut self, action_index: usize) -> (bool, bool, usize) {
        let idx = action_index.min(self.action_set.actions.len().saturating_sub(1));
        let action = self.action_set.actions[idx].clone();
        self.action_history.push(action.clone());
        let epoch = self.action_set.epoch;

        let result = catch_unwind(AssertUnwindSafe(|| {
            let apply_result =
                apply_legal_action(&mut self.state, &mut self.undo_stack, 0, &action, epoch)?;
            let new_actions =
                enumerate_legal_actions_with_undo(&self.state, 0, &self.undo_stack);
            Ok::<_, ApplyError>((apply_result, new_actions))
        }));

        match result {
            Ok(Ok((apply_result, new_actions))) => {
                self.step_count += 1;
                self.action_set = filter_undo(new_actions);

                // Auto-resolve combat with oracle if enabled
                if self.combat_oracle && self.state.combat.is_some() {
                    self.resolve_combat_oracle();
                }

                // Auto-resolve commerce with oracle if enabled
                if self.commerce_oracle
                    && self.state.players[0]
                        .flags
                        .contains(PlayerFlags::IS_INTERACTING)
                {
                    self.resolve_commerce_oracle();
                }

                // In CombatDrill, end episode when combat resolves
                let combat_drill_done =
                    self.ends_on_combat_exit() && self.state.combat.is_none();
                if combat_drill_done {
                    self.state.game_ended = true;
                }

                // Detect 0 legal actions (engine bug) and dump for reproduction
                if self.action_set.actions.is_empty()
                    && !apply_result.game_ended
                    && !self.state.game_ended
                    && !combat_drill_done
                {
                    dump_crash_replay(
                        &self.state,
                        self.seed,
                        self.hero,
                        &self.scenario_id,
                        self.step_count,
                        &self.action_history,
                    );
                }

                (apply_result.game_ended || self.state.game_ended || combat_drill_done, false, idx)
            }
            Ok(Err(e)) => {
                eprintln!(
                    "[VecEnv] error at seed={} hero={:?} scenario={} step={} action={:?}: {:?}",
                    self.seed, self.hero, self.scenario_id, self.step_count, action, e
                );
                dump_crash_replay(
                    &self.state,
                    self.seed,
                    self.hero,
                    &self.scenario_id,
                    self.step_count,
                    &self.action_history,
                );
                self.state.game_ended = true;
                self.action_set = LegalActionSet {
                    actions: vec![],
                    epoch: self.action_set.epoch + 1,
                    player_idx: 0,
                };
                (true, true, idx)
            }
            Err(panic_info) => {
                let msg = if let Some(s) = panic_info.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = panic_info.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic".to_string()
                };
                eprintln!(
                    "[VecEnv] panic at seed={} hero={:?} scenario={} step={} action={:?}: {}",
                    self.seed, self.hero, self.scenario_id, self.step_count, action, msg
                );
                dump_crash_replay(
                    &self.state,
                    self.seed,
                    self.hero,
                    &self.scenario_id,
                    self.step_count,
                    &self.action_history,
                );
                self.state.game_ended = true;
                self.action_set = LegalActionSet {
                    actions: vec![],
                    epoch: self.action_set.epoch + 1,
                    player_idx: 0,
                };
                (true, true, idx)
            }
        }
    }
}

/// Resolve hypothetical combat with the real environment's production Oracle budget.
fn resolve_search_combat_full(state: &mut GameState, undo_stack: &mut UndoStack) {
    let config = CombatSearchConfig {
        node_limit: 1_000_000,
        seed_rollouts: 500,
        ..CombatSearchConfig::default()
    };
    let result = search_combat(state, &config);

    for action in &result.actions {
        if state.combat.is_none() || state.game_ended {
            break;
        }
        let epoch = state.action_epoch;
        let _ = apply_legal_action(state, undo_stack, 0, action, epoch);
    }

    while state.combat.is_some() && !state.game_ended {
        let actions = enumerate_legal_actions_with_undo(state, 0, undo_stack);
        if actions.actions.is_empty() {
            break;
        }
        let epoch = actions.epoch;
        let fallback_idx = actions.actions.iter()
            .position(|a| matches!(a, LegalAction::EndCombatPhase))
            .or_else(|| actions.actions.iter().position(|a| matches!(a, LegalAction::EndTurn)))
            .unwrap_or(0);
        let action = actions.actions[fallback_idx].clone();
        let _ = apply_legal_action(state, undo_stack, 0, &action, epoch);
    }
}

type CachedCheapResolution = Result<Vec<LegalAction>, GreedyCombatError>;

/// Per-`step_search_batch` cache. `OnceLock` ensures duplicate combat states
/// racing on Rayon compute one greedy path and all other workers reuse it.
#[derive(Default)]
struct CheapCombatBatchCache {
    entries: Mutex<BTreeMap<u64, Arc<OnceLock<CachedCheapResolution>>>>,
    computations: AtomicU64,
}

impl CheapCombatBatchCache {
    fn resolution_actions(
        &self,
        state: &GameState,
        node_limit: u64,
    ) -> Result<Vec<LegalAction>, GreedyCombatError> {
        let state_hash = combat_resolution_cache_hash(state)?;
        let cell = {
            let mut entries = self.entries.lock().expect("cheap combat cache mutex poisoned");
            entries
                .entry(state_hash)
                .or_insert_with(|| Arc::new(OnceLock::new()))
                .clone()
        };
        cell.get_or_init(|| {
            self.computations.fetch_add(1, Ordering::Relaxed);
            let config = GreedyCombatConfig {
                node_limit,
                ..GreedyCombatConfig::default()
            };
            search_combat_greedy(state, &config).map(|result| result.actions)
        })
        .clone()
    }
}

fn resolve_search_combat_cheap(
    handle: SearchHandle,
    state: &mut GameState,
    undo_stack: &mut UndoStack,
    node_limit: u64,
    cache: &CheapCombatBatchCache,
) -> Result<(), SearchStateError> {
    let actions = cache
        .resolution_actions(state, node_limit)
        .map_err(|error| SearchStateError::CombatResolutionFailed {
            handle,
            message: error.to_string(),
        })?;

    for action in &actions {
        let epoch = state.action_epoch;
        apply_legal_action(state, undo_stack, 0, action, epoch).map_err(|error| {
            SearchStateError::CombatResolutionFailed {
                handle,
                message: format!("cached action {action:?} failed during replay: {error:?}"),
            }
        })?;
    }
    if state.combat.is_some() && !state.game_ended {
        return Err(SearchStateError::CombatResolutionFailed {
            handle,
            message: "greedy action sequence ended before combat resolved".to_owned(),
        });
    }
    Ok(())
}

fn step_search_state(
    handle: SearchHandle,
    parent: &SearchState,
    action_index: usize,
    combat_mode: SearchCombatMode,
    cheap_cache: &CheapCombatBatchCache,
) -> Result<SearchState, SearchStateError> {
    let action_count = parent.action_set.actions.len();
    let action = parent.action_set.actions.get(action_index)
        .ok_or(SearchStateError::InvalidActionIndex {
            handle, index: action_index, action_count,
        })?
        .clone();
    let mut child_state = clone_true_state_for_search(&parent.state);
    let epoch = parent.action_set.epoch;

    let result = catch_unwind(AssertUnwindSafe(|| {
        // Match combat_search.rs branching: clone state once, then track checkpoints without redundant snapshots.
        let mut undo_stack = UndoStack::new_checkpoint_tracker();
        apply_legal_action(&mut child_state, &mut undo_stack, 0, &action, epoch)
            .map_err(|error| SearchStateError::ApplyFailed {
                handle, message: format!("{error:?}"),
            })?;

        if child_state.combat.is_some() {
            match combat_mode {
                SearchCombatMode::FullOracle => {
                    resolve_search_combat_full(&mut child_state, &mut undo_stack);
                }
                SearchCombatMode::Cheap | SearchCombatMode::CheapWithNodeLimit(_) => {
                    resolve_search_combat_cheap(
                        handle,
                        &mut child_state,
                        &mut undo_stack,
                        combat_mode.cheap_node_limit().unwrap(),
                        cheap_cache,
                    )?;
                }
            }
        }

        let action_set = filter_undo(enumerate_legal_actions_with_undo(
            &child_state, 0, &undo_stack,
        ));
        Ok(SearchState { state: child_state, action_set })
    }));

    match result {
        Ok(result) => result,
        Err(panic_info) => {
            let message = if let Some(value) = panic_info.downcast_ref::<&str>() {
                (*value).to_owned()
            } else if let Some(value) = panic_info.downcast_ref::<String>() {
                value.clone()
            } else {
                "unknown engine panic".to_owned()
            };
            Err(SearchStateError::EnginePanicked { handle, message })
        }
    }
}

// =============================================================================
// StepResult — per-env results from step_batch
// =============================================================================

/// Results from a vectorized step.
pub struct StepResult {
    /// (N,) — per-env reward (fame delta + shaping done in Python)
    pub fame_deltas: Vec<i32>,
    /// (N,) — whether each env's episode is done
    pub dones: Vec<bool>,
    /// (N,) — current fame after stepping
    pub fames: Vec<i32>,
    /// (N,) — whether each env panicked (subset of dones)
    pub panicked: Vec<bool>,
    /// (N,) — whether an episode ended through any artificial cutoff.
    pub truncated: Vec<bool>,
    /// (N,) — stable termination-cause code; zero while the episode remains active.
    pub termination_causes: Vec<i32>,
    /// Pre-reset v1 observations for artificially truncated environments only.
    pub bootstrap_batch: Option<BatchOutput>,
    /// Pre-reset v2 observations for artificially truncated environments when `encoder_version == V2`.
    pub bootstrap_batch_v2: Option<BatchOutputV2>,
    /// Original environment index for each row in `bootstrap_batch`.
    pub bootstrap_indices: Vec<i32>,
    /// (N,) — whether scenario end condition was triggered
    pub scenario_end_triggered: Vec<bool>,
    /// (N,) — number of new hexes visited this step (0 or 1)
    pub new_hexes: Vec<i32>,
    /// (N,) — change in wound count this step (positive = gained wounds)
    pub wound_deltas: Vec<i32>,
    /// (N,) — number of non-wound cards in hand (captured before auto-reset)
    pub non_wound_hand_sizes: Vec<i32>,
    /// (N,) — number of new tiles explored this step (0 or 1)
    pub new_tiles: Vec<i32>,
    /// (N,) — move points wasted on EndTurn (captured before reset zeroes them)
    pub wasted_move_points: Vec<i32>,
    /// (N,) — whether the player backtracked to a hex already visited this turn (0 or 1)
    pub backtrack_moves: Vec<i32>,
    /// (N,) — total wound cards across all owned card zones after stepping
    pub wound_counts: Vec<i32>,
    /// (N,) — total cards across all owned card zones after stepping
    pub total_card_counts: Vec<i32>,
    /// (N,) — whether each env is currently in combat after stepping
    pub in_combat: Vec<bool>,
    /// (N,) — whether the player ended a rest turn this step (0 or 1)
    pub rested_turns: Vec<i32>,
    /// (N,) — change in achievement score (excluding wounds) this step
    pub achievement_deltas: Vec<i32>,
    /// (N,) — official Mage Knight game score (fame + achievements); 0 for non-done envs
    pub game_scores: Vec<i32>,
    /// (N, 6) — per-category achievement base_points for done envs; all zeros for non-done.
    /// Order: [knowledge, loot, leader, conqueror, adventurer, beating]
    pub achievement_categories: Vec<[i32; 6]>,
    /// (N,) — actual action indices applied (post-clamping), for faithful replay logging
    pub applied_actions: Vec<i32>,
    // ── Evaluation terminal/resource snapshot signals ───────────────
    /// (N,) — player level after stepping, captured before auto-reset.
    pub player_levels: Vec<i32>,
    /// (N,) — reputation after stepping, captured before auto-reset.
    pub reputations: Vec<i32>,
    /// (N,) — current round after stepping, captured before auto-reset.
    pub rounds: Vec<i32>,
    /// (N,) — cards in hand after stepping.
    pub hand_sizes: Vec<i32>,
    /// (N,) — cards remaining in draw deck after stepping.
    pub deck_sizes: Vec<i32>,
    /// (N,) — cards in discard after stepping.
    pub discard_sizes: Vec<i32>,
    /// (N, 4) — red, blue, green, white crystals after stepping.
    pub crystal_counts: Vec<[i32; 4]>,
    /// (N,) — total units the player has after stepping, captured before auto-reset.
    pub unit_counts: Vec<i32>,
    /// (N,) — ready units after stepping.
    pub ready_unit_counts: Vec<i32>,
    /// (N,) — wounded units after stepping.
    pub wounded_unit_counts: Vec<i32>,
    /// (N,) — acquired skills after stepping.
    pub skill_counts: Vec<i32>,
    // ── Turn boundary, objective, and live-score signals ────────────
    /// (N,) — true when a turn/round completed or the game naturally ended on this step.
    pub is_turn_boundary: Vec<bool>,
    /// (N,) — number of conquered cities on the map after stepping, captured before auto-reset.
    pub cities_conquered: Vec<i32>,
    /// (N,) — step delta of `SoloLiveScore.objective_points` (non-time scenario objectives).
    pub objective_score_deltas: Vec<i32>,
    /// (N,) — step delta of `SoloLiveScore.total_score` (official live score).
    pub game_score_deltas: Vec<i32>,
    /// (N,) — Spell cards owned at episode end (`0` while non-done or panicked).
    pub spell_counts: Vec<i32>,
    /// (N,) — Advanced Action cards owned at episode end (`0` while non-done or panicked).
    pub advanced_action_counts: Vec<i32>,
    /// (N,) — Artifact cards owned at episode end (`0` while non-done or panicked).
    pub artifact_counts: Vec<i32>,
    /// (N,) — configured `scenario_config.total_rounds` at episode end (`0` while non-done or panicked).
    pub total_rounds: Vec<i32>,
}

// =============================================================================
// VecEnv — N parallel game environments
// =============================================================================

/// Configuration for creating a VecEnv.
#[derive(Clone)]
pub struct VecEnvConfig {
    pub num_envs: usize,
    pub base_seed: u32,
    pub hero_selection: HeroSelection,
    pub max_steps: u64,
    pub scenario_id: String,
    pub enabled_expansions: Vec<ExpansionId>,
    pub scenario: TrainingScenario,
    pub combat_oracle: bool,
    pub commerce_oracle: bool,
    pub early_term_fame_step: u64,
    pub encoder_version: EncoderVersion,
}

impl Default for VecEnvConfig {
    fn default() -> Self {
        Self {
            num_envs: 1,
            base_seed: 42,
            hero_selection: HeroSelection::Fixed(Hero::Arythea),
            max_steps: 2000,
            scenario_id: SCENARIO_FIRST_RECONNAISSANCE.to_string(),
            enabled_expansions: Vec::new(),
            scenario: TrainingScenario::default(),
            combat_oracle: false,
            commerce_oracle: false,
            early_term_fame_step: 0,
            encoder_version: EncoderVersion::V1,
        }
    }
}

struct ParallelStepOutcome {
    game_ended: bool,
    did_panic: bool,
    clamped_idx: usize,
    fame_delta: i32,
    fame_after: i32,
    new_hex: bool,
    wound_delta: i32,
    non_wound_hand_size: i32,
    new_tile: bool,
    wasted_move_points: i32,
    backtrack: bool,
    wound_count: i32,
    total_card_count: i32,
    in_combat: bool,
    rested_turn: bool,
    achievement_delta: i32,
    player_level: i32,
    reputation: i32,
    round: i32,
    hand_size: i32,
    deck_size: i32,
    discard_size: i32,
    crystals: [i32; 4],
    unit_count: i32,
    ready_unit_count: i32,
    wounded_unit_count: i32,
    skill_count: i32,
    is_turn_boundary: bool,
    cities_conquered: i32,
    objective_score_delta: i32,
    game_score_delta: i32,
}

/// Vectorized environment running N games in parallel via Rayon.
pub struct VecEnv {
    envs: Vec<SingleEnv>,
    next_seed: u32,
    encoder_version: EncoderVersion,
    /// Standalone hypothetical states. These never alias or mutate `envs`.
    search_states: BTreeMap<SearchHandle, SearchState>,
}

impl VecEnv {
    /// Fallible constructor that validates `scenario_id`, solo player count,
    /// expansion merging, and `TrainingScenario` drill parameters.
    pub fn try_new(config: VecEnvConfig) -> Result<Self, String> {
        if config.num_envs == 0 {
            return Err("num_envs must be at least 1.".to_string());
        }
        validate_solo_scenario_config(&config.scenario_id, &config.enabled_expansions)?;

        let envs: Vec<SingleEnv> = (0..config.num_envs)
            .into_par_iter()
            .map(|i| SingleEnv::try_new(config.base_seed.wrapping_add(i as u32), &config))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            envs,
            next_seed: config.base_seed.wrapping_add(config.num_envs as u32),
            encoder_version: config.encoder_version,
            search_states: BTreeMap::new(),
        })
    }

    /// Create N parallel environments with incrementing seeds.
    ///
    /// Panics if the configuration is invalid. Use [`Self::try_new`] for untrusted inputs.
    pub fn new(config: VecEnvConfig) -> Self {
        Self::try_new(config).expect("invalid VecEnvConfig")
    }

    pub fn num_envs(&self) -> usize {
        self.envs.len()
    }

    pub fn encoder_version(&self) -> EncoderVersion {
        self.encoder_version
    }

    /// Get the current seed for each environment.
    pub fn seeds(&self) -> Vec<u32> {
        self.envs.iter().map(|e| e.seed).collect()
    }

    /// Get the active hero for each environment (parallel to `seeds()`).
    pub fn heroes(&self) -> Vec<Hero> {
        self.envs.iter().map(|e| e.hero).collect()
    }

    /// Borrow the live state, current legal actions, and combat-exit termination flag
    /// for environment `index` as a read-only search root.
    ///
    /// Returns `None` if `index >= self.envs.len()`. The 3rd element (`end_on_combat_exit`)
    /// is `true` for [`TrainingScenario::CombatDrill`], where episodes terminate as soon
    /// as `state.combat.is_none()`.
    pub fn env_search_root(&self, index: usize) -> Option<(&GameState, &LegalActionSet, bool)> {
        let env = self.envs.get(index)?;
        Some((&env.state, &env.action_set, env.ends_on_combat_exit()))
    }

    /// Fork independently owned hypothetical roots from current real environments.
    ///
    /// Repeated indices produce distinct roots. Cloning is parallelized with Rayon.
    ///
    /// # Hidden-information warning
    ///
    /// Roots clone the true `GameState`, including real RNG and deck/token order. Search
    /// is omniscient until the TODO hook in `clone_true_state_for_search` is implemented.
    pub fn fork_roots(
        &mut self,
        env_indices: &[usize],
    ) -> Result<Vec<SearchHandle>, SearchStateError> {
        let num_envs = self.envs.len();
        let roots: Vec<Result<SearchState, SearchStateError>> = env_indices.par_iter()
            .map(|&index| {
                let env = self.envs.get(index).ok_or(
                    SearchStateError::InvalidEnvironmentIndex { index, num_envs },
                )?;
                Ok(SearchState {
                    state: clone_true_state_for_search(&env.state),
                    action_set: env.action_set.clone(),
                })
            })
            .collect();
        let roots: Vec<SearchState> = roots.into_iter().collect::<Result<_, _>>()?;

        let mut handles = Vec::with_capacity(roots.len());
        for root in roots {
            let handle = next_search_handle();
            self.search_states.insert(handle, root);
            handles.push(handle);
        }
        Ok(handles)
    }

    /// Step hypothetical parents in parallel and register independently owned children.
    ///
    /// Parents remain valid and unchanged, so repeated handles can create sibling branches.
    /// Every child gets a cloned `GameState` and a fresh `UndoStack`.
    pub fn step_search_batch(
        &mut self,
        handles: &[SearchHandle],
        action_indices: &[usize],
        combat_mode: SearchCombatMode,
    ) -> Result<Vec<SearchHandle>, SearchStateError> {
        if handles.len() != action_indices.len() {
            return Err(SearchStateError::LengthMismatch {
                handles: handles.len(), actions: action_indices.len(),
            });
        }

        let search_states = &self.search_states;
        let cheap_cache = CheapCombatBatchCache::default();
        let children: Vec<Result<SearchState, SearchStateError>> = handles.par_iter()
            .zip(action_indices.par_iter())
            .map(|(&handle, &action_index)| {
                let parent = search_states.get(&handle)
                    .ok_or(SearchStateError::UnknownHandle(handle))?;
                step_search_state(
                    handle,
                    parent,
                    action_index,
                    combat_mode,
                    &cheap_cache,
                )
            })
            .collect();
        let children: Vec<SearchState> = children.into_iter().collect::<Result<_, _>>()?;

        let mut child_handles = Vec::with_capacity(children.len());
        for child in children {
            let handle = next_search_handle();
            self.search_states.insert(handle, child);
            child_handles.push(handle);
        }
        Ok(child_handles)
    }

    /// Encode hypothetical states in handle order with normal v1 feature/padding semantics.
    pub fn encode_search_batch(
        &self,
        handles: &[SearchHandle],
    ) -> Result<BatchOutput, SearchStateError> {
        if handles.is_empty() {
            return Err(SearchStateError::EmptyBatch);
        }
        let encoded: Vec<Result<(EncodedStep, i32), SearchStateError>> = handles.par_iter()
            .map(|&handle| {
                let search_state = self.search_states.get(&handle)
                    .ok_or(SearchStateError::UnknownHandle(handle))?;
                let step = mk_features::encode_step(
                    &search_state.state, 0, &search_state.action_set,
                );
                Ok((step, search_state.state.players[0].fame))
            })
            .collect();
        let encoded: Vec<(EncodedStep, i32)> = encoded.into_iter().collect::<Result<_, _>>()?;
        let (steps, fames): (Vec<EncodedStep>, Vec<i32>) = encoded.into_iter().unzip();
        Ok(BatchOutput::pack(&steps, &fames))
    }

    /// Encode hypothetical states in handle order with v2 feature/tail-padding semantics.
    pub fn encode_search_batch_v2(
        &self,
        handles: &[SearchHandle],
    ) -> Result<BatchOutputV2, SearchStateError> {
        if handles.is_empty() {
            return Err(SearchStateError::EmptyBatch);
        }
        let encoded: Vec<Result<(EncodedStepV2, i32), SearchStateError>> = handles.par_iter()
            .map(|&handle| {
                let search_state = self.search_states.get(&handle)
                    .ok_or(SearchStateError::UnknownHandle(handle))?;
                let step = mk_features::encode_step_v2(
                    &search_state.state, 0, &search_state.action_set.actions,
                );
                Ok((step, search_state.state.players[0].fame))
            })
            .collect();
        let encoded: Vec<(EncodedStepV2, i32)> = encoded.into_iter().collect::<Result<_, _>>()?;
        let (steps, fames): (Vec<EncodedStepV2>, Vec<i32>) = encoded.into_iter().unzip();
        Ok(BatchOutputV2::pack(&steps, &fames))
    }

    /// Release hypothetical states. Unknown/already-dropped handles are ignored.
    pub fn drop_search_states(&mut self, handles: &[SearchHandle]) -> usize {
        handles.iter()
            .filter(|handle| self.search_states.remove(handle).is_some())
            .count()
    }

    /// Number of hypothetical states currently retained by this environment.
    pub fn search_state_count(&self) -> usize {
        self.search_states.len()
    }

    /// Encode all environments in parallel, returning v1 padded batch output.
    pub fn encode_batch(&self) -> BatchOutput {
        let (steps, fames): (Vec<EncodedStep>, Vec<i32>) = self
            .envs
            .par_iter()
            .map(|env| (env.encode(), env.fame()))
            .unzip();

        BatchOutput::pack(&steps, &fames)
    }

    /// Encode all environments in parallel, returning v2 tail-padded batch output.
    pub fn encode_batch_v2(&self) -> BatchOutputV2 {
        let (steps, fames): (Vec<EncodedStepV2>, Vec<i32>) = self
            .envs
            .par_iter()
            .map(|env| (env.encode_v2(), env.fame()))
            .unzip();

        BatchOutputV2::pack(&steps, &fames)
    }

    /// Step all environments in parallel with the given action indices.
    ///
    /// Auto-resets finished environments with incrementing seeds.
    pub fn step_batch(&mut self, actions: &[i32]) -> StepResult {
        let n = self.envs.len();
        assert_eq!(actions.len(), n, "actions length must match num_envs");

        // Step all envs and compute per-env deltas/snapshots in a single parallel pass
        let results: Vec<ParallelStepOutcome> = self
            .envs
            .par_iter_mut()
            .zip(actions.par_iter())
            .map(|(env, &action)| {
                let fame_before = env.fame();
                let wounds_before = env.wound_count();
                let hexes_before = env.state.map.hexes.len();
                let move_points_before = env.state.players[0].move_points as i32;
                let position_before = env.state.players[0].position.map(|p| (p.q, p.r));
                let already_done = env.is_done();
                let is_end_turn = if already_done {
                    false
                } else {
                    let idx = (action as usize).min(env.action_set.actions.len().saturating_sub(1));
                    matches!(env.action_set.actions.get(idx), Some(LegalAction::EndTurn))
                };
                let was_resting = env.state.players[0]
                    .flags
                    .contains(PlayerFlags::IS_RESTING)
                    || env.state.players[0]
                        .flags
                        .contains(PlayerFlags::HAS_RESTED_THIS_TURN);

                let (
                    game_ended,
                    did_panic,
                    clamped_idx,
                    is_turn_boundary,
                    achievement_delta,
                    objective_score_delta,
                    game_score_delta,
                ) = if already_done {
                    (true, false, action as usize, false, 0, 0, 0)
                } else {
                    let turn_before = env.state.turn_number;
                    let round_before = env.state.round;
                    let ended_before = env.state.game_ended;
                    let live_before = env.last_live_score;
                    debug_assert_eq!(
                        live_before,
                        calculate_solo_live_score(&env.state),
                        "SingleEnv.last_live_score drifted from env.state (refresh after direct state mutation in tests)"
                    );
                    let (game_ended, did_panic, clamped_idx) = env.step(action as usize);
                    // WHY: Derive turn boundaries from post-step state deltas rather than matching
                    // `LegalAction::EndTurn` pre-step, because turns also conclude via ForfeitTurn,
                    // multi-step end-turn choices (level-up/Deep Mine/Banner Protection), or oracle
                    // fallbacks, while `EndTurn` itself can pause mid-turn on a pending prompt.
                    let is_turn_boundary = !did_panic
                        && (env.state.turn_number != turn_before
                            || env.state.round != round_before
                            || (env.state.game_ended && !ended_before));
                    let (achievement_delta, objective_score_delta, game_score_delta) = if did_panic {
                        (0, 0, 0)
                    } else {
                        let live_after = calculate_solo_live_score(&env.state);
                        env.last_live_score = live_after;
                        (
                            live_after.achievement_points_no_wounds
                                - live_before.achievement_points_no_wounds,
                            live_after.objective_points - live_before.objective_points,
                            live_after.total_score - live_before.total_score,
                        )
                    };
                    (
                        game_ended,
                        did_panic,
                        clamped_idx,
                        is_turn_boundary,
                        achievement_delta,
                        objective_score_delta,
                        game_score_delta,
                    )
                };

                let new_hex = env.check_new_hex();
                let backtrack = env.check_backtrack(position_before, is_end_turn);
                let fame_after = env.fame();
                let player = &env.state.players[0];

                ParallelStepOutcome {
                    game_ended,
                    did_panic,
                    clamped_idx,
                    fame_delta: fame_after - fame_before,
                    fame_after,
                    new_hex,
                    wound_delta: env.wound_count() - wounds_before,
                    non_wound_hand_size: env.non_wound_hand_size(),
                    new_tile: env.state.map.hexes.len() > hexes_before,
                    wasted_move_points: if is_end_turn { move_points_before } else { 0 },
                    backtrack,
                    wound_count: env.full_deck_wound_count(),
                    total_card_count: env.full_deck_card_count(),
                    in_combat: env.state.combat.is_some(),
                    rested_turn: is_end_turn && was_resting,
                    achievement_delta,
                    player_level: player.level as i32,
                    reputation: player.reputation as i32,
                    round: env.state.round as i32,
                    hand_size: player.hand.len() as i32,
                    deck_size: player.deck.len() as i32,
                    discard_size: player.discard.len() as i32,
                    crystals: [
                        player.crystals.red as i32,
                        player.crystals.blue as i32,
                        player.crystals.green as i32,
                        player.crystals.white as i32,
                    ],
                    unit_count: player.units.len() as i32,
                    ready_unit_count: player
                        .units
                        .iter()
                        .filter(|unit| unit.state == UnitState::Ready)
                        .count() as i32,
                    wounded_unit_count: player.units.iter().filter(|unit| unit.wounded).count()
                        as i32,
                    skill_count: player.skills.len() as i32,
                    is_turn_boundary,
                    cities_conquered: conquered_city_count(&env.state) as i32,
                    objective_score_delta,
                    game_score_delta,
                }
            })
            .collect();

        // Unpack parallel outcomes into columnar StepResult vectors
        let mut fame_deltas = Vec::with_capacity(n);
        let mut dones = Vec::with_capacity(n);
        let mut fames_after = Vec::with_capacity(n);
        let mut panicked = Vec::with_capacity(n);
        let mut truncated = Vec::with_capacity(n);
        let mut termination_causes = Vec::with_capacity(n);
        let mut scenario_end_triggered = Vec::with_capacity(n);
        let mut new_hexes = Vec::with_capacity(n);
        let mut wound_deltas = Vec::with_capacity(n);
        let mut non_wound_hand_sizes = Vec::with_capacity(n);
        let mut new_tiles = Vec::with_capacity(n);
        let mut wasted_move_points = Vec::with_capacity(n);
        let mut backtrack_moves = Vec::with_capacity(n);
        let mut wound_counts = Vec::with_capacity(n);
        let mut total_card_counts = Vec::with_capacity(n);
        let mut in_combat = Vec::with_capacity(n);
        let mut rested_turns = Vec::with_capacity(n);
        let mut achievement_deltas = Vec::with_capacity(n);
        let mut applied_actions = Vec::with_capacity(n);
        let mut player_levels = Vec::with_capacity(n);
        let mut reputations = Vec::with_capacity(n);
        let mut rounds = Vec::with_capacity(n);
        let mut hand_sizes = Vec::with_capacity(n);
        let mut deck_sizes = Vec::with_capacity(n);
        let mut discard_sizes = Vec::with_capacity(n);
        let mut crystal_counts = Vec::with_capacity(n);
        let mut unit_counts = Vec::with_capacity(n);
        let mut ready_unit_counts = Vec::with_capacity(n);
        let mut wounded_unit_counts = Vec::with_capacity(n);
        let mut skill_counts = Vec::with_capacity(n);
        let mut is_turn_boundary = Vec::with_capacity(n);
        let mut cities_conquered = Vec::with_capacity(n);
        let mut objective_score_deltas = Vec::with_capacity(n);
        let mut game_score_deltas = Vec::with_capacity(n);

        for (i, outcome) in results.iter().enumerate() {
            applied_actions.push(outcome.clamped_idx as i32);
            let env = &self.envs[i];
            let done = outcome.game_ended || env.is_done();
            fame_deltas.push(outcome.fame_delta);
            dones.push(done);
            fames_after.push(outcome.fame_after);
            panicked.push(outcome.did_panic);
            // Truncated means any artificial cutoff (early-zero-fame or hard limit).
            truncated.push(done && !env.state.game_ended);
            termination_causes.push(if done {
                env.termination_cause(outcome.did_panic)
            } else {
                TERMINATION_CAUSE_ONGOING
            });
            scenario_end_triggered.push(env.state.scenario_end_triggered);
            new_hexes.push(i32::from(outcome.new_hex));
            wound_deltas.push(outcome.wound_delta);
            non_wound_hand_sizes.push(outcome.non_wound_hand_size);
            new_tiles.push(i32::from(outcome.new_tile));
            wasted_move_points.push(outcome.wasted_move_points);
            backtrack_moves.push(i32::from(outcome.backtrack));
            wound_counts.push(outcome.wound_count);
            total_card_counts.push(outcome.total_card_count);
            in_combat.push(outcome.in_combat);
            rested_turns.push(i32::from(outcome.rested_turn));
            achievement_deltas.push(outcome.achievement_delta);
            player_levels.push(outcome.player_level);
            reputations.push(outcome.reputation);
            rounds.push(outcome.round);
            hand_sizes.push(outcome.hand_size);
            deck_sizes.push(outcome.deck_size);
            discard_sizes.push(outcome.discard_size);
            crystal_counts.push(outcome.crystals);
            unit_counts.push(outcome.unit_count);
            ready_unit_counts.push(outcome.ready_unit_count);
            wounded_unit_counts.push(outcome.wounded_unit_count);
            skill_counts.push(outcome.skill_count);
            is_turn_boundary.push(outcome.is_turn_boundary);
            cities_conquered.push(outcome.cities_conquered);
            objective_score_deltas.push(outcome.objective_score_delta);
            game_score_deltas.push(outcome.game_score_delta);
        }

        // Compute official game scores, deed card breakdown, and total rounds for done envs (before reset wipes state)
        let mut game_scores = vec![0i32; n];
        let mut achievement_categories = vec![[0i32; 6]; n];
        let mut spell_counts = vec![0i32; n];
        let mut advanced_action_counts = vec![0i32; n];
        let mut artifact_counts = vec![0i32; n];
        let mut total_rounds = vec![0i32; n];
        for (i, &done) in dones.iter().enumerate() {
            if done && !panicked[i] {
                let state = &self.envs[i].state;
                let (spells, aas, artifacts) = count_player_deed_card_types(&state.players[0]);
                spell_counts[i] = spells;
                advanced_action_counts[i] = aas;
                artifact_counts[i] = artifacts;
                total_rounds[i] = state.scenario_config.total_rounds as i32;
                let result = calculate_final_scores(state);
                if let Some(pr) = result.player_results.first() {
                    game_scores[i] = pr.total_score;
                    if let Some(ref ach) = pr.achievements {
                        for cs in &ach.category_scores {
                            let idx = match cs.category {
                                AchievementCategory::GreatestKnowledge => 0,
                                AchievementCategory::GreatestLoot => 1,
                                AchievementCategory::GreatestLeader => 2,
                                AchievementCategory::GreatestConqueror => 3,
                                AchievementCategory::GreatestAdventurer => 4,
                                AchievementCategory::GreatestBeating => 5,
                            };
                            achievement_categories[i][idx] = cs.base_points;
                        }
                    }
                }
            }
        }

        // Preserve the real post-step state for time-limit value bootstrapping before reset.
        let bootstrap_indices: Vec<usize> = termination_causes
            .iter()
            .enumerate()
            .filter_map(|(index, cause)| {
                matches!(
                    *cause,
                    TERMINATION_CAUSE_EARLY_ZERO_FAME | TERMINATION_CAUSE_HARD_LIMIT
                )
                .then_some(index)
            })
            .collect();
        let (bootstrap_batch, bootstrap_batch_v2) = if bootstrap_indices.is_empty() {
            (None, None)
        } else {
            match self.encoder_version {
                EncoderVersion::V1 => {
                    let (steps, fames): (Vec<EncodedStep>, Vec<i32>) = bootstrap_indices
                        .par_iter()
                        .map(|&index| {
                            let env = &self.envs[index];
                            (env.encode(), env.fame())
                        })
                        .unzip();
                    (Some(BatchOutput::pack(&steps, &fames)), None)
                }
                EncoderVersion::V2 => {
                    let (steps, fames): (Vec<EncodedStepV2>, Vec<i32>) = bootstrap_indices
                        .par_iter()
                        .map(|&index| {
                            let env = &self.envs[index];
                            (env.encode_v2(), env.fame())
                        })
                        .unzip();
                    (None, Some(BatchOutputV2::pack(&steps, &fames)))
                }
            }
        };
        let bootstrap_indices = bootstrap_indices
            .into_iter()
            .map(|index| index as i32)
            .collect();

        // Auto-reset finished environments
        for (i, &done) in dones.iter().enumerate() {
            if done {
                let new_seed = self.next_seed;
                self.next_seed = self.next_seed.wrapping_add(1);
                self.envs[i].reset(new_seed);
            }
        }

        StepResult {
            fame_deltas,
            dones,
            fames: fames_after,
            panicked,
            truncated,
            termination_causes,
            bootstrap_batch,
            bootstrap_batch_v2,
            bootstrap_indices,
            scenario_end_triggered,
            new_hexes,
            wound_deltas,
            non_wound_hand_sizes,
            new_tiles,
            wasted_move_points,
            backtrack_moves,
            wound_counts,
            total_card_counts,
            in_combat,
            rested_turns,
            achievement_deltas,
            game_scores,
            achievement_categories,
            applied_actions,
            player_levels,
            reputations,
            rounds,
            hand_sizes,
            deck_sizes,
            discard_sizes,
            crystal_counts,
            unit_counts,
            ready_unit_counts,
            wounded_unit_counts,
            skill_counts,
            is_turn_boundary,
            cities_conquered,
            objective_score_deltas,
            game_score_deltas,
            spell_counts,
            advanced_action_counts,
            artifact_counts,
            total_rounds,
        }
    }

    /// Get current action counts for all environments.
    pub fn action_counts(&self) -> Vec<i32> {
        self.envs.iter().map(|e| e.action_count() as i32).collect()
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{CARD_DETERMINATION, CARD_RAGE, CARD_STAMINA};
    use mk_data::enemies::ENEMY_DIGGERS;
    use mk_data::enemy_piles::format_enemy_token_id;
    use std::time::Instant;

    fn test_config(num_envs: usize, base_seed: u32, max_steps: u64) -> VecEnvConfig {
        VecEnvConfig {
            num_envs,
            base_seed,
            max_steps,
            ..VecEnvConfig::default()
        }
    }

    fn test_single_env(
        seed: u32,
        hero: Hero,
        max_steps: u64,
        scenario: TrainingScenario,
        combat_oracle: bool,
        commerce_oracle: bool,
        early_term_fame_step: u64,
    ) -> SingleEnv {
        let config = VecEnvConfig {
            base_seed: seed,
            hero_selection: HeroSelection::Fixed(hero),
            max_steps,
            scenario,
            combat_oracle,
            commerce_oracle,
            early_term_fame_step,
            ..VecEnvConfig::default()
        };
        SingleEnv::try_new(seed, &config).expect("valid test SingleEnv")
    }

    fn assert_encoded_batches_equal(left: &BatchOutput, right: &BatchOutput) {
        assert_eq!(left.num_envs, right.num_envs);
        assert_eq!(left.state_scalars, right.state_scalars);
        assert_eq!(left.state_ids, right.state_ids);
        assert_eq!(left.hand_card_ids, right.hand_card_ids);
        assert_eq!(left.hand_counts, right.hand_counts);
        assert_eq!(left.deck_card_ids, right.deck_card_ids);
        assert_eq!(left.deck_counts, right.deck_counts);
        assert_eq!(left.discard_card_ids, right.discard_card_ids);
        assert_eq!(left.discard_counts, right.discard_counts);
        assert_eq!(left.unit_ids, right.unit_ids);
        assert_eq!(left.unit_counts, right.unit_counts);
        assert_eq!(left.unit_scalars, right.unit_scalars);
        assert_eq!(left.combat_enemy_ids, right.combat_enemy_ids);
        assert_eq!(left.combat_enemy_counts, right.combat_enemy_counts);
        assert_eq!(left.combat_enemy_scalars, right.combat_enemy_scalars);
        assert_eq!(left.skill_ids, right.skill_ids);
        assert_eq!(left.skill_counts, right.skill_counts);
        assert_eq!(left.visible_site_ids, right.visible_site_ids);
        assert_eq!(left.visible_site_counts, right.visible_site_counts);
        assert_eq!(left.visible_site_scalars, right.visible_site_scalars);
        assert_eq!(left.map_enemy_ids, right.map_enemy_ids);
        assert_eq!(left.map_enemy_counts, right.map_enemy_counts);
        assert_eq!(left.map_enemy_scalars, right.map_enemy_scalars);
        assert_eq!(left.revealed_hex_terrain_ids, right.revealed_hex_terrain_ids);
        assert_eq!(left.revealed_hex_counts, right.revealed_hex_counts);
        assert_eq!(left.revealed_hex_scalars, right.revealed_hex_scalars);
        assert_eq!(left.action_ids, right.action_ids);
        assert_eq!(left.action_scalars, right.action_scalars);
        assert_eq!(left.action_counts, right.action_counts);
        assert_eq!(left.action_target_offsets, right.action_target_offsets);
        assert_eq!(left.action_target_ids, right.action_target_ids);
        assert_eq!(left.fames, right.fames);
    }

    #[test]
    fn search_steps_are_isolated_from_real_environment() {
        let config = test_config(1, 9_001, 500);
        let mut env = VecEnv::new(config.clone());
        let mut control = VecEnv::new(config);
        let state_before = serde_json::to_vec(&env.envs[0].state).unwrap();
        let encoding_before = env.encode_batch();
        let mut handles = env.fork_roots(&[0]).unwrap();
        assert_encoded_batches_equal(
            &encoding_before,
            &env.encode_search_batch(&handles).unwrap(),
        );

        for step in 0..8usize {
            let batch = env.encode_search_batch(&handles).unwrap();
            let count = batch.action_counts[0] as usize;
            assert!(count > 0, "search state has no actions at step {step}");
            let children = env.step_search_batch(
                &handles, &[(step * 3 + 1) % count], SearchCombatMode::Cheap,
            ).unwrap();
            assert_eq!(env.drop_search_states(&handles), 1);
            handles = children;
        }

        assert_eq!(state_before, serde_json::to_vec(&env.envs[0].state).unwrap());
        let encoding_after = env.encode_batch();
        assert_encoded_batches_equal(&encoding_before, &encoding_after);

        // Normal stepping must still match an untouched control after search branching.
        let real_action = encoding_after.action_counts[0] - 1;
        let stepped = env.step_batch(&[real_action]);
        let control_stepped = control.step_batch(&[real_action]);
        assert_eq!(stepped.dones, control_stepped.dones);
        assert_eq!(stepped.fames, control_stepped.fames);
        assert_eq!(stepped.applied_actions, control_stepped.applied_actions);
        assert_encoded_batches_equal(&env.encode_batch(), &control.encode_batch());

        assert_eq!(env.drop_search_states(&handles), 1);
        assert_eq!(env.search_state_count(), 0);
    }

    #[test]
    fn search_parent_is_immutable_and_can_create_siblings() {
        let mut env = VecEnv::new(test_config(1, 42, 500));
        let parent = env.fork_roots(&[0]).unwrap()[0];
        let parent_before = env.encode_search_batch(&[parent]).unwrap();
        let count = parent_before.action_counts[0] as usize;
        assert!(count >= 2);

        let children = env.step_search_batch(
            &[parent, parent], &[0, count - 1], SearchCombatMode::Cheap,
        ).unwrap();
        assert_ne!(children[0], children[1]);
        assert_eq!(env.search_state_count(), 3);
        assert_encoded_batches_equal(
            &parent_before, &env.encode_search_batch(&[parent]).unwrap(),
        );

        assert_eq!(env.drop_search_states(&[parent, children[0], children[1]]), 3);
        assert_eq!(env.drop_search_states(&[parent]), 0);
    }

    #[test]
    fn search_combat_modes_both_resolve_real_outcomes() {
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
            crystals: Some(mk_types::state::Crystals {
                red: 3,
                blue: 3,
                ..Default::default()
            }),
            player_level: None,
            city_color: None,
        };
        let mut env = VecEnv::new(VecEnvConfig {
            scenario,
            ..test_config(1, 42, 500)
        });
        let parent = env.fork_roots(&[0]).unwrap()[0];
        let action_index = env.search_states.get(&parent).unwrap().action_set.actions.iter()
            .position(|action| !matches!(action, LegalAction::EndCombatPhase))
            .unwrap();

        let cheap = env.step_search_batch(
            &[parent], &[action_index], SearchCombatMode::CheapWithNodeLimit(500),
        ).unwrap()[0];
        let cheap_state = &env.search_states.get(&cheap).unwrap().state;
        assert!(cheap_state.combat.is_none());
        assert!(cheap_state.players[0].fame > 0);

        let full = env.step_search_batch(
            &[parent], &[action_index], SearchCombatMode::FullOracle,
        ).unwrap()[0];
        assert!(env.search_states.get(&full).unwrap().state.combat.is_none());
    }

    #[test]
    fn cheap_combat_batch_cache_computes_identical_state_once() {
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
        let mut env = VecEnv::new(VecEnvConfig {
            scenario,
            ..test_config(1, 42, 500)
        });
        let parent = env.fork_roots(&[0]).unwrap()[0];
        let state = &env.search_states.get(&parent).unwrap().state;
        let cache = CheapCombatBatchCache::default();

        let paths: Vec<Vec<LegalAction>> = (0..32)
            .into_par_iter()
            .map(|_| cache.resolution_actions(state, 500).unwrap())
            .collect();

        assert!(paths.windows(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(cache.computations.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn cheap_combat_mode_parses_tunable_budget() {
        let mode: SearchCombatMode = "cheap:500".parse().unwrap();
        assert_eq!(mode, SearchCombatMode::CheapWithNodeLimit(500));
        assert!(matches!(
            "cheap:0".parse::<SearchCombatMode>(),
            Err(SearchStateError::InvalidCheapCombatNodeLimit { .. })
        ));
        assert!(matches!(
            "cheap:2001".parse::<SearchCombatMode>(),
            Err(SearchStateError::InvalidCheapCombatNodeLimit { .. })
        ));
    }

    /// Run manually with:
    /// `cargo test -p mk-env search_state_clone_step_perf_sanity -- --ignored --nocapture`
    #[test]
    #[ignore = "manual performance sanity check"]
    fn search_state_clone_step_perf_sanity() {
        const ROOTS: usize = 64;
        const STEPS: usize = 50;
        let mut env = VecEnv::new(test_config(ROOTS, 70_000, 500));
        let started = Instant::now();
        let mut handles = env.fork_roots(&(0..ROOTS).collect::<Vec<_>>()).unwrap();
        let mut all_handles = handles.clone();

        for step in 0..STEPS {
            let batch = env.encode_search_batch(&handles).unwrap();
            let actions: Vec<usize> = batch.action_counts.iter().enumerate()
                .map(|(index, &count)| {
                    assert!(count > 0, "root {index} has no actions at search step {step}");
                    (step + index) % count as usize
                })
                .collect();
            let children = env.step_search_batch(
                &handles, &actions, SearchCombatMode::Cheap,
            ).unwrap();
            all_handles.extend_from_slice(&children);
            handles = children;
        }
        let step_elapsed = started.elapsed();

        // Serialized size is a stable rough proxy, not allocator/RSS measurement.
        let serialized_bytes: usize = all_handles.iter().map(|handle| {
            let node = env.search_states.get(handle).unwrap();
            serde_json::to_vec(&node.state).unwrap().len()
                + serde_json::to_vec(&node.action_set).unwrap().len()
        }).sum();
        eprintln!(
            "search-state baseline: roots={ROOTS}, steps_per_root={STEPS}, total_steps={}, retained_states={}, step_elapsed={step_elapsed:?}, serialized_memory_proxy={} bytes ({:.2} MiB)",
            ROOTS * STEPS, all_handles.len(), serialized_bytes,
            serialized_bytes as f64 / (1024.0 * 1024.0),
        );
        assert!(serialized_bytes > 0);
        assert_eq!(env.search_state_count(), ROOTS * (STEPS + 1));
        assert_eq!(env.drop_search_states(&all_handles), ROOTS * (STEPS + 1));
        assert_eq!(env.search_state_count(), 0);
    }

    /// Reproduce: seed=15604 with 156 action indices yields 0 legal actions.
    #[test]
    fn replay_seed_15604_zero_actions() {
        let actions: Vec<usize> = vec![
            5, 7, 4, 3, 3, 4, 2, 2, 0, 0, 4, 2, 6, 7, 4, 5, 6, 7, 4, 6, 1, 4, 1, 7, 7, 4,
            0, 0, 4, 2, 2, 0, 1, 0, 0, 3, 3, 8, 7, 7, 5, 4, 6, 2, 7, 5, 0, 3, 3, 1, 2, 0,
            6, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 4, 4, 5, 2, 2, 2, 2, 0, 2, 1, 0, 0, 0, 0, 0,
            0, 2, 2, 3, 2, 1, 5, 4, 3, 3, 4, 0, 3, 3, 1, 2, 6, 4, 1, 3, 0, 1, 10, 1, 1, 3,
            0, 2, 4, 1, 3, 2, 10, 3, 1, 0, 4, 1, 1, 4, 1, 3, 0, 10, 11, 2, 3, 5, 3, 9, 7,
            4, 4, 0, 3, 3, 5, 0, 2, 4, 3, 3, 1, 2, 0, 4, 4, 1, 3, 3, 5, 2, 1, 0, 2, 1, 0, 0,
        ];

        let mut env = test_single_env(15604, Hero::Arythea, 500, TrainingScenario::default(), false, false, 0);
        for (i, &action_idx) in actions.iter().enumerate() {
            assert!(
                !env.action_set.actions.is_empty(),
                "0 legal actions at step {i} (before applying action index {action_idx})"
            );
            let action = &env.action_set.actions[action_idx.min(env.action_set.actions.len() - 1)];
            let p = &env.state.players[0];
            eprintln!(
                "step {i:>3}: idx={action_idx:<3} action={action:?}  hand={} flags={:?}",
                p.hand.len(), p.flags
            );
            let (game_ended, panicked, _) = env.step(action_idx);
            assert!(!panicked, "Engine panicked at step {i}");
            if game_ended {
                return; // Game ended normally, no bug
            }
        }
        // After all actions, should still have legal actions
        if env.action_set.actions.is_empty() {
            let s = &env.state;
            let p = &s.players[0];
            eprintln!("=== 0 legal actions after step {} ===", actions.len());
            eprintln!("phase: {:?}, round_phase: {:?}", s.phase, s.round_phase);
            eprintln!("combat: {:?}", s.combat.as_ref().map(|c| &c.phase));
            eprintln!("pending active: {:?}", p.pending.active);
            eprintln!("pending deferred: {:?}", p.pending.deferred);
            eprintln!("flags: {:?}", p.flags);
            eprintln!("position: {:?}", p.position);
            eprintln!("hand: {} cards, deck: {}, discard: {}", p.hand.len(), p.deck.len(), p.discard.len());
            eprintln!("game_ended: {}, scenario_end_triggered: {}", s.game_ended, s.scenario_end_triggered);
            panic!("0 legal actions after replaying all {} actions", actions.len());
        }
    }

    /// Reproduce: seed=9424 with 120 action indices yields 0 legal actions.
    #[test]
    fn replay_seed_9424_zero_actions() {
        let actions: Vec<usize> = vec![
            2, 0, 4, 0, 3, 1, 3, 2, 6, 1, 11, 2, 1, 5, 1, 4, 0, 15, 8, 11, 1, 4, 1, 0, 0, 2,
            2, 1, 7, 4, 0, 6, 5, 1, 3, 0, 0, 5, 6, 1, 6, 2, 0, 2, 7, 0, 7, 0, 0, 9, 5, 0, 5,
            0, 10, 4, 4, 4, 2, 1, 1, 0, 4, 7, 2, 4, 2, 1, 2, 1, 2, 2, 2, 0, 0, 0, 7, 5, 1, 1,
            3, 1, 1, 4, 2, 10, 4, 5, 4, 2, 2, 1, 1, 0, 2, 7, 0, 4, 0, 0, 2, 0, 0, 1, 1, 0, 0,
            1, 2, 2, 5, 1, 5, 3, 0, 0, 0, 3, 0, 2,
        ];

        let mut env = test_single_env(9424, Hero::Arythea, 500, TrainingScenario::default(), false, false, 0);
        for (i, &action_idx) in actions.iter().enumerate() {
            assert!(
                !env.action_set.actions.is_empty(),
                "0 legal actions at step {i} (before applying action index {action_idx})"
            );
            let action = &env.action_set.actions[action_idx.min(env.action_set.actions.len() - 1)];
            let p = &env.state.players[0];
            eprintln!(
                "step {i:>3}: idx={action_idx:<3} action={action:?}  hand={} flags={:?}",
                p.hand.len(), p.flags
            );
            let (game_ended, panicked, _) = env.step(action_idx);
            assert!(!panicked, "Engine panicked at step {i}");
            if game_ended {
                return;
            }
        }
        if env.action_set.actions.is_empty() {
            let s = &env.state;
            let p = &s.players[0];
            eprintln!("=== 0 legal actions after step {} ===", actions.len());
            eprintln!("phase: {:?}, round_phase: {:?}", s.phase, s.round_phase);
            eprintln!("combat: {:?}", s.combat.as_ref().map(|c| &c.phase));
            eprintln!("pending active: {:?}", p.pending.active);
            eprintln!("pending deferred: {:?}", p.pending.deferred);
            eprintln!("flags: {:?}", p.flags);
            eprintln!("position: {:?}", p.position);
            eprintln!("hand: {:?}", p.hand);
            eprintln!("play_area: {:?}", p.play_area);
            eprintln!("influence: {}, healing: {}", p.influence_points, p.healing_points);
            eprintln!("game_ended: {}, scenario_end_triggered: {}", s.game_ended, s.scenario_end_triggered);
            panic!("0 legal actions after replaying all {} actions", actions.len());
        }
    }

    /// Reproduce: seed=5473 with 135 action indices yields 0 legal actions.
    #[test]
    fn replay_seed_5473_zero_actions() {
        let actions: Vec<usize> = vec![
            2, 0, 10, 5, 2, 6, 2, 7, 1, 4, 1, 1, 4, 1, 0, 3, 0, 9, 8, 2, 1, 1, 1, 1, 0, 0,
            0, 0, 0, 2, 4, 1, 0, 9, 1, 2, 6, 0, 1, 2, 0, 2, 1, 0, 0, 1, 0, 0, 2, 1, 6, 0, 0,
            1, 2, 1, 0, 1, 0, 7, 1, 0, 0, 0, 0, 0, 2, 1, 11, 10, 9, 10, 4, 2, 3, 0, 3, 2, 0,
            0, 1, 1, 7, 3, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 2, 1, 3, 1, 1, 0, 1, 2, 1, 1, 2, 4, 0, 1, 1, 1, 1, 2, 1, 0, 0, 2, 3, 0, 1, 0,
            0, 0,
        ];

        let mut env = test_single_env(5473, Hero::Arythea, 500, TrainingScenario::default(), false, false, 0);
        for (i, &action_idx) in actions.iter().enumerate() {
            assert!(
                !env.action_set.actions.is_empty(),
                "0 legal actions at step {i} (before applying action index {action_idx})"
            );
            let action = &env.action_set.actions[action_idx.min(env.action_set.actions.len() - 1)];
            let p = &env.state.players[0];
            eprintln!(
                "step {i:>3}: idx={action_idx:<3} action={action:?}  hand={} flags={:?}",
                p.hand.len(), p.flags
            );
            let (game_ended, panicked, _) = env.step(action_idx);
            assert!(!panicked, "Engine panicked at step {i}");
            if game_ended {
                return;
            }
        }
        if env.action_set.actions.is_empty() {
            let s = &env.state;
            let p = &s.players[0];
            eprintln!("=== 0 legal actions after step {} ===", actions.len());
            eprintln!("phase: {:?}, round_phase: {:?}", s.phase, s.round_phase);
            eprintln!("combat: {:?}", s.combat.as_ref().map(|c| &c.phase));
            eprintln!("pending active: {:?}", p.pending.active);
            eprintln!("pending deferred: {:?}", p.pending.deferred);
            eprintln!("flags: {:?}", p.flags);
            eprintln!("position: {:?}", p.position);
            eprintln!("hand: {:?}", p.hand);
            eprintln!("deck: {}, discard: {}", p.deck.len(), p.discard.len());
            eprintln!("play_area: {:?}", p.play_area);
            eprintln!("influence: {}, healing: {}", p.influence_points, p.healing_points);
            eprintln!("skills: {:?}", p.skills);
            eprintln!("game_ended: {}, scenario_end_triggered: {}", s.game_ended, s.scenario_end_triggered);
            panic!("0 legal actions after replaying all {} actions", actions.len());
        }
    }

    /// Regression: seed=11669 with 38 action indices previously yielded 0 legal actions
    /// (FullGame scenario, no combat oracle).
    #[test]
    fn replay_seed_11669_zero_actions() {
        let actions: Vec<usize> = vec![
            3, 5, 7, 7, 10, 3, 12, 14, 0, 1, 2, 4, 0, 0, 1, 3, 7, 0, 0, 0, 1, 2, 3, 4, 2, 3, 4,
            3, 4, 3, 4, 4, 1, 0, 0, 0, 0, 0,
        ];

        let mut env = test_single_env(11669, Hero::Arythea, 500, TrainingScenario::default(), false, false, 0);
        for (i, &action_idx) in actions.iter().enumerate() {
            assert!(
                !env.action_set.actions.is_empty(),
                "0 legal actions at step {i} (before applying action index {action_idx})"
            );
            let action = &env.action_set.actions[action_idx.min(env.action_set.actions.len() - 1)];
            let p = &env.state.players[0];
            eprintln!(
                "step {i:>3}: idx={action_idx:<3} action={action:?}  hand={} flags={:?}",
                p.hand.len(), p.flags
            );
            let (game_ended, panicked, _) = env.step(action_idx);
            assert!(!panicked, "Engine panicked at step {i}");
            if game_ended {
                return;
            }
        }
        if env.action_set.actions.is_empty() {
            let s = &env.state;
            let p = &s.players[0];
            eprintln!("=== 0 legal actions after step {} ===", actions.len());
            eprintln!("phase: {:?}, round_phase: {:?}", s.phase, s.round_phase);
            eprintln!("combat: {:?}", s.combat.as_ref().map(|c| &c.phase));
            eprintln!("pending active: {:?}", p.pending.active);
            eprintln!("pending deferred: {:?}", p.pending.deferred);
            eprintln!("flags: {:?}", p.flags);
            eprintln!("position: {:?}", p.position);
            eprintln!("hand: {:?}", p.hand);
            eprintln!("deck: {}, discard: {}", p.deck.len(), p.discard.len());
            eprintln!("play_area: {:?}", p.play_area);
            eprintln!("influence: {}, healing: {}", p.influence_points, p.healing_points);
            eprintln!("skills: {:?}", p.skills);
            eprintln!("game_ended: {}, scenario_end_triggered: {}", s.game_ended, s.scenario_end_triggered);
            panic!("0 legal actions after replaying all {} actions", actions.len());
        }
    }

    /// Reproduce: seed=5305 with 114 action indices yields 0 legal actions.
    #[test]
    fn replay_seed_5305_zero_actions() {
        let actions: Vec<usize> = vec![
            0, 4, 1, 10, 3, 3, 3, 1, 6, 1, 6, 0, 5, 2, 3, 2, 0, 8, 5, 8, 2, 1, 5, 8, 6, 0,
            5, 1, 2, 2, 0, 3, 0, 0, 1, 4, 1, 7, 3, 4, 7, 3, 2, 1, 1, 3, 4, 3, 0, 0, 0, 0,
            1, 5, 4, 6, 0, 0, 4, 2, 8, 6, 6, 4, 6, 3, 2, 4, 4, 1, 3, 1, 1, 5, 3, 0, 0, 0,
            3, 4, 1, 2, 3, 0, 0, 1, 1, 3, 3, 0, 0, 3, 7, 2, 0, 6, 0, 4, 0, 2, 1, 4, 4, 5,
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];

        let mut env = test_single_env(5305, Hero::Arythea, 500, TrainingScenario::default(), false, false, 0);
        for (i, &action_idx) in actions.iter().enumerate() {
            assert!(
                !env.action_set.actions.is_empty(),
                "0 legal actions at step {i} (before applying action index {action_idx})"
            );
            let action = &env.action_set.actions[action_idx.min(env.action_set.actions.len() - 1)];
            let p = &env.state.players[0];
            eprintln!(
                "step {i:>3}: idx={action_idx:<3} action={action:?}  hand={} flags={:?}",
                p.hand.len(), p.flags
            );
            let (game_ended, panicked, _) = env.step(action_idx);
            assert!(!panicked, "Engine panicked at step {i}");
            if game_ended {
                return;
            }
        }
        if env.action_set.actions.is_empty() {
            let s = &env.state;
            let p = &s.players[0];
            eprintln!("=== 0 legal actions after step {} ===", actions.len());
            eprintln!("phase: {:?}, round_phase: {:?}", s.phase, s.round_phase);
            eprintln!("combat: {:?}", s.combat.as_ref().map(|c| &c.phase));
            eprintln!("pending active: {:?}", p.pending.active);
            eprintln!("pending deferred: {:?}", p.pending.deferred);
            eprintln!("flags: {:?}", p.flags);
            eprintln!("position: {:?}", p.position);
            eprintln!("hand: {:?}", p.hand);
            eprintln!("deck: {}, discard: {}", p.deck.len(), p.discard.len());
            eprintln!("play_area: {:?}", p.play_area);
            eprintln!("influence: {}, healing: {}", p.influence_points, p.healing_points);
            eprintln!("skills: {:?}", p.skills);
            eprintln!("game_ended: {}, scenario_end_triggered: {}", s.game_ended, s.scenario_end_triggered);
            panic!("0 legal actions after replaying all {} actions", actions.len());
        }
    }

    #[test]
    fn vec_env_creation() {
        let env = VecEnv::new(test_config(4, 42, 100));
        assert_eq!(env.num_envs(), 4);
    }

    #[test]
    fn encode_batch_shapes() {
        let env = VecEnv::new(test_config(4, 42, 100));
        let batch = env.encode_batch();
        assert_eq!(batch.num_envs, 4);
        assert_eq!(batch.state_scalars.len(), 4 * mk_features::STATE_SCALAR_DIM);
        assert_eq!(batch.state_ids.len(), 4 * 3);
        assert_eq!(batch.action_counts.len(), 4);
        assert_eq!(batch.hand_counts.len(), 4);
        assert_eq!(batch.fames.len(), 4);

        // All action counts should be > 0 at start
        for &c in &batch.action_counts {
            assert!(c > 0, "Expected legal actions at game start");
        }
    }

    #[test]
    fn step_batch_random_actions() {
        let mut env = VecEnv::new(test_config(4, 42, 100));

        for _ in 0..10 {
            let batch = env.encode_batch();
            let actions: Vec<i32> = batch
                .action_counts
                .iter()
                .map(|_| 0)
                .collect();
            let result = env.step_batch(&actions);
            assert_eq!(result.dones.len(), 4);
            assert_eq!(result.fame_deltas.len(), 4);
            assert_eq!(result.fames.len(), 4);
        }
    }

    #[test]
    fn auto_reset_on_max_steps() {
        let mut env = VecEnv::new(test_config(1, 42, 5));

        // Step until the env is done
        let mut found_done = false;
        for _ in 0..20 {
            let _batch = env.encode_batch();
            let actions = vec![0i32; 1];
            let result = env.step_batch(&actions);
            if result.dones[0] {
                found_done = true;
                // After done, the env should auto-reset, next encode should work
                let batch2 = env.encode_batch();
                assert!(batch2.action_counts[0] > 0, "Reset env should have actions");
                break;
            }
        }
        assert!(found_done, "Expected env to reach done within 20 steps with max_steps=5");
    }

    #[test]
    fn padding_consistency() {
        let env = VecEnv::new(test_config(8, 1, 100));
        let batch = env.encode_batch();

        // action_ids should be (N * max_actions * 6)
        assert_eq!(
            batch.action_ids.len(),
            8 * batch.max_actions * 6,
            "action_ids flat size mismatch"
        );
        // action_scalars should be (N * max_actions * ACTION_SCALAR_DIM)
        assert_eq!(
            batch.action_scalars.len(),
            8 * batch.max_actions * 34,
            "action_scalars flat size mismatch"
        );
    }

    #[test]
    fn combat_drill_vec_env_runs() {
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
        let mut env = VecEnv::new(VecEnvConfig { scenario, ..test_config(4, 42, 50) });
        let batch = env.encode_batch();
        assert_eq!(batch.num_envs, 4);

        // All envs should start in combat with legal actions
        for &c in &batch.action_counts {
            assert!(c > 0, "Combat drill should have legal actions");
        }

        // Step a few times — should not panic
        for _ in 0..20 {
            let batch = env.encode_batch();
            let actions: Vec<i32> = batch.action_counts.iter().map(|_| 0).collect();
            let _result = env.step_batch(&actions);
        }
    }

    #[test]
    fn combat_drill_auto_resets() {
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
        let mut env = VecEnv::new(VecEnvConfig { scenario, ..test_config(1, 42, 10) });

        let mut found_done = false;
        for _ in 0..50 {
            let _batch = env.encode_batch();
            let actions = vec![0i32; 1];
            let result = env.step_batch(&actions);
            if result.dones[0] {
                found_done = true;
                // Should auto-reset and still work
                let batch2 = env.encode_batch();
                assert!(batch2.action_counts[0] > 0, "Reset combat drill should have actions");
                break;
            }
        }
        assert!(found_done, "Combat drill should finish within 50 steps with max_steps=10");
    }

    #[test]
    fn combat_drill_ends_when_combat_resolves() {
        // Use a high max_steps so truncation isn't the cause of ending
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
        let mut env = VecEnv::new(VecEnvConfig { scenario, ..test_config(1, 42, 500) });

        let mut done_step = None;
        for step in 0..200 {
            let _batch = env.encode_batch();
            let actions = vec![0i32; 1];
            let result = env.step_batch(&actions);
            if result.dones[0] {
                done_step = Some(step);
                // Should NOT be truncated — combat ended naturally
                assert!(
                    !result.truncated[0],
                    "Combat drill end should not be truncated (should be natural game end)"
                );
                break;
            }
        }
        let step = done_step.expect("Combat drill should end within 200 steps");
        // With action-0 policy, combat typically ends in 15-40 steps.
        // It should NOT run to 500 (max_steps).
        assert!(
            step < 100,
            "Combat drill ended at step {step} — expected < 100 (combat should resolve, not hit max_steps)"
        );
    }

    #[test]
    fn combat_oracle_auto_resolves() {
        // Use CombatDrill with oracle=true — combat should resolve in a single step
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
        let mut env = test_single_env(42, Hero::Arythea, 500, scenario, true, false, 0);

        // The env starts in combat; the first step should trigger oracle resolution
        assert!(
            env.state.combat.is_some(),
            "CombatDrill should start in combat"
        );

        // Step once — oracle should auto-resolve the entire combat
        let (game_ended, panicked, _) = env.step(0);
        assert!(!panicked, "Oracle step should not panic");

        // After oracle resolution, combat should be gone
        // (game_ended is true because CombatDrill ends when combat resolves)
        assert!(game_ended, "CombatDrill + oracle should end after one step");
        assert!(
            env.state.combat.is_none(),
            "Combat should be fully resolved by oracle"
        );
    }

    #[test]
    fn early_termination_no_fame() {
        // With early_term_fame_step=10, if the agent has 0 fame after 10 steps, episode ends
        let mut env = test_single_env(42, Hero::Arythea, 500, TrainingScenario::default(), false, false, 10);

        // Step 10 times (action 0 = first legal action, likely movement/end turn)
        for _ in 0..10 {
            if env.is_done() {
                break;
            }
            env.step(0);
        }

        // After 10 steps with action 0, fame should be 0 (no combat = no fame)
        // and is_done() should return true due to early termination
        assert_eq!(env.state.players[0].fame, 0, "Expected 0 fame after 10 random steps");
        assert!(env.is_done(), "Expected early termination when fame == 0 after 10 steps");
        assert!(!env.state.game_ended, "Game should not have ended naturally");
    }

    /// Rule 5a regression for seed 42048. Replay the village and combat prefix,
    /// then set up the empty hand directly so the assertion survives dice rerolls.
    #[test]
    fn replay_seed_42048_zero_actions() {
        let actions_json = r#"[
            {"SelectTactic":{"tactic_id":"great_start"}},
            {"PlayCardPowered":{"card_id":"march","hand_index":5,"mana_color":"green"}},
            {"Move":{"cost":3,"target":{"q":1,"r":-1}}},
            {"PlayCardSideways":{"card_id":"mana_draw","hand_index":4,"sideways_as":"move"}},
            {"Move":{"cost":2,"target":{"q":1,"r":-2}}},
            {"PlayCardSideways":{"card_id":"tranquility","hand_index":3,"sideways_as":"move"}},
            {"PlayCardBasic":{"card_id":"stamina","hand_index":0}},
            {"Move":{"cost":3,"target":{"q":1,"r":-3}}},
            {"PlayCardBasic":{"card_id":"swiftness","hand_index":1}},
            {"Move":{"cost":2,"target":{"q":2,"r":-3}}},
            "EndTurn",
            "PlunderSite",
            {"ChallengeRampaging":{"hex":{"q":3,"r":-3}}},
            "EndTurn",
            "DeclinePlunder"
        ]"#;

        let actions: Vec<LegalAction> = serde_json::from_str(actions_json).unwrap();

        let mut env = test_single_env(42048, Hero::Arythea, 500, TrainingScenario::default(), true, false, 0);
        for (i, action) in actions.iter().enumerate() {
            assert!(
                !env.action_set.actions.is_empty(),
                "0 legal actions at step {i} (before applying {action:?})"
            );
            // Find this action in the legal action set.
            let idx = env.action_set.actions.iter().position(|a| a == action)
                .unwrap_or_else(|| panic!(
                    "Action {action:?} not found in legal actions at step {i}. \
                     Available: {:?}", env.action_set.actions
                ));
            let (game_ended, panicked, _) = env.step(idx);
            assert!(!panicked, "Engine panicked at step {i}");
            assert!(!game_ended, "Game ended during the replay prefix at step {i}");
        }

        assert!(!env.state.players[0].deck.is_empty());
        assert!(!env.state.players[0].flags.contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
        env.state.players[0].hand.clear();
        env.action_set = filter_undo(enumerate_legal_actions_with_undo(&env.state, 0, &env.undo_stack));
        let end_turn = env.action_set.actions.iter().position(|action| matches!(action, LegalAction::EndTurn))
            .expect("Rule 5a should offer EndTurn with an empty hand and cards left to draw");
        let (game_ended, panicked, _) = env.step(end_turn);
        assert!(!panicked && !game_ended);
        assert!(!env.action_set.actions.is_empty());
    }

    #[test]
    fn early_termination_disabled_by_default() {
        // With early_term_fame_step=0, no early termination
        let mut env = test_single_env(42, Hero::Arythea, 500, TrainingScenario::default(), false, false, 0);

        for _ in 0..15 {
            if env.is_done() {
                break;
            }
            env.step(0);
        }

        // Even with 0 fame, is_done should be false (disabled)
        if env.state.players[0].fame == 0 && !env.state.game_ended {
            assert!(!env.is_done(), "Early termination should be disabled when early_term_fame_step=0");
        }
    }

    // =========================================================================
    // Multi-scenario, multi-hero, turn boundary & live score signal tests (#1672)
    // =========================================================================

    #[test]
    fn vec_env_try_new_validates_scenarios_expansions_and_drills() {
        use mk_data::scenarios::{
            SCENARIO_FULL_CONQUEST_2P, SCENARIO_SOLO_CONQUEST, SCENARIO_VOLKARES_RETURN_1P,
        };

        // Zero envs rejected
        assert!(VecEnv::try_new(VecEnvConfig {
            num_envs: 0,
            ..VecEnvConfig::default()
        })
        .is_err());

        // Unknown scenario_id rejected
        assert!(VecEnv::try_new(VecEnvConfig {
            scenario_id: "unknown_scenario".to_string(),
            ..VecEnvConfig::default()
        })
        .is_err());

        // Multiplayer-only scenario rejected
        assert!(VecEnv::try_new(VecEnvConfig {
            scenario_id: SCENARIO_FULL_CONQUEST_2P.to_string(),
            ..VecEnvConfig::default()
        })
        .is_err());

        // Invalid drill parameters rejected
        assert!(VecEnv::try_new(VecEnvConfig {
            scenario: TrainingScenario::CombatDrill {
                enemy_tokens: Vec::new(),
                is_fortified: false,
                hand_override: None,
                extra_cards: None,
                units: None,
                skills: None,
                crystals: None,
                player_level: None,
                city_color: None,
            },
            ..VecEnvConfig::default()
        })
        .is_err());

        // Solo Conquest loads cleanly
        let solo = VecEnv::try_new(VecEnvConfig {
            num_envs: 2,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            ..VecEnvConfig::default()
        })
        .expect("solo_conquest should succeed");
        assert_eq!(solo.envs[0].state.scenario_config.total_rounds, 6);
        assert_eq!(solo.envs[0].state.scenario_config.city_tile_count, 2);
        assert!(solo.envs[0].state.scenario_config.skills_enabled);

        // Expansion merge preserves scenario defaults (LostLegion) and appends requested (Krang)
        let volkare = VecEnv::try_new(VecEnvConfig {
            num_envs: 1,
            scenario_id: SCENARIO_VOLKARES_RETURN_1P.to_string(),
            enabled_expansions: vec![ExpansionId::Krang],
            ..VecEnvConfig::default()
        })
        .expect("volkares_return_1p with extra expansion should succeed");
        assert_eq!(
            volkare.envs[0].state.scenario_config.enabled_expansions,
            vec![ExpansionId::LostLegion, ExpansionId::Krang]
        );
    }

    #[test]
    fn vec_env_random_all_deterministically_rotates_all_seven_heroes_on_create_and_reset() {
        use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;

        let mut env = VecEnv::try_new(VecEnvConfig {
            num_envs: ALL_HEROES.len(),
            base_seed: 3,
            hero_selection: HeroSelection::RandomAll,
            max_steps: 1,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            ..VecEnvConfig::default()
        })
        .expect("RandomAll on solo_conquest should succeed");

        let expected_initial: Vec<Hero> = (3..3 + ALL_HEROES.len() as u32)
            .map(|seed| ALL_HEROES[(seed as usize) % ALL_HEROES.len()])
            .collect();
        assert_eq!(env.heroes(), expected_initial);
        for (i, &expected_hero) in expected_initial.iter().enumerate() {
            assert_eq!(env.envs[i].state.players[0].hero, expected_hero);
        }

        // Step once: all 7 envs reach max_steps=1 and auto-reset with seeds 10..17
        let actions = vec![0i32; ALL_HEROES.len()];
        let step = env.step_batch(&actions);
        assert!(step.dones.iter().all(|&d| d));

        let expected_seeds: Vec<u32> = (10..10 + ALL_HEROES.len() as u32).collect();
        assert_eq!(env.seeds(), expected_seeds);
        let expected_after_reset: Vec<Hero> = expected_seeds
            .iter()
            .map(|&seed| ALL_HEROES[(seed as usize) % ALL_HEROES.len()])
            .collect();
        assert_eq!(env.heroes(), expected_after_reset);
        for (i, &expected_hero) in expected_after_reset.iter().enumerate() {
            assert_eq!(env.envs[i].state.players[0].hero, expected_hero);
        }
    }

    #[test]
    fn is_turn_boundary_false_on_level_up_pause_and_true_on_completing_choice() {
        use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;
        use mk_types::pending::ActivePending;

        let mut env = VecEnv::try_new(VecEnvConfig {
            num_envs: 1,
            base_seed: 42,
            hero_selection: HeroSelection::Fixed(Hero::Arythea),
            max_steps: 200,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            ..VecEnvConfig::default()
        })
        .expect("solo_conquest env should initialize");

        // 1. Select a tactic (Early Bird so human acts first cleanly)
        let tactic_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| {
                matches!(
                    a,
                    LegalAction::SelectTactic { tactic_id }
                        if tactic_id.as_str() == mk_data::tactics::TACTIC_EARLY_BIRD
                )
            })
            .expect("Early Bird tactic should be available");
        let r_tactic = env.step_batch(&[tactic_idx as i32]);
        assert!(!r_tactic.is_turn_boundary[0], "SelectTactic is not a turn boundary");

        // 2. Play one card sideways so EndTurn is legal, and set fame to level-2 threshold (3)
        let play_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
            .expect("a sideways play should be legal");
        let r_play = env.step_batch(&[play_idx as i32]);
        assert!(!r_play.is_turn_boundary[0], "mid-turn card play is not a turn boundary");

        // Grant enough fame to cross into level 2 so EndTurn pauses on AwaitingLevelUpRewards.
        env.envs[0].state.players[0].fame = 3;
        env.envs[0].refresh_live_score();
        let end_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::EndTurn))
            .expect("EndTurn should be legal after playing a card");

        // 3. EndTurn pauses on LevelUpReward -> is_turn_boundary MUST be false
        let r_pause = env.step_batch(&[end_idx as i32]);
        assert!(
            matches!(
                env.envs[0].state.players[0].pending.active,
                Some(ActivePending::LevelUpReward(_))
            ),
            "expected LevelUpReward pending after EndTurn at fame=3, got {:?}",
            env.envs[0].state.players[0].pending.active
        );
        assert!(
            !r_pause.is_turn_boundary[0],
            "EndTurn pausing on AwaitingLevelUpRewards must yield is_turn_boundary=false"
        );

        // 4. Resolve level-up reward choices until pending clears; final choice MUST yield true
        let mut saw_boundary = false;
        for _ in 0..8 {
            let had_pending = env.envs[0].state.players[0].pending.active.is_some();
            assert!(had_pending, "should still be resolving level-up reward");
            let r_choice = env.step_batch(&[0]);
            if env.envs[0].state.players[0].pending.active.is_none() {
                assert!(
                    r_choice.is_turn_boundary[0],
                    "completing level-up reward choice must yield is_turn_boundary=true"
                );
                saw_boundary = true;
                break;
            }
            assert!(
                !r_choice.is_turn_boundary[0],
                "intermediate level-up choice must not yield is_turn_boundary=true"
            );
        }
        assert!(saw_boundary, "level-up reward should complete within a few choices");
    }

    #[test]
    fn step_batch_reports_cities_objective_game_score_deltas_and_unit_counts() {
        use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;
        use mk_data::units::UNIT_PEASANTS;
        use mk_types::enums::{BasicManaColor, EnemyColor, Terrain, TileId};
        use mk_types::hex::HexCoord;
        use mk_types::ids::{EnemyTokenId, UnitId, UnitInstanceId};
        use mk_types::state::{HexEnemy, HexState, PlayerUnit, Site};

        let mut env = VecEnv::try_new(VecEnvConfig {
            num_envs: 1,
            base_seed: 42,
            hero_selection: HeroSelection::Fixed(Hero::Arythea),
            max_steps: 200,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            combat_oracle: true,
            ..VecEnvConfig::default()
        })
        .expect("solo_conquest env should initialize");

        // Select Early Bird so human enters PlayerTurns immediately.
        let tactic_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| {
                matches!(
                    a,
                    LegalAction::SelectTactic { tactic_id }
                        if tactic_id.as_str() == mk_data::tactics::TACTIC_EARLY_BIRD
                )
            })
            .expect("Early Bird tactic should be available");
        let r0 = env.step_batch(&[tactic_idx as i32]);
        assert_eq!(r0.cities_conquered, vec![0]);
        assert_eq!(r0.objective_score_deltas, vec![0]);
        assert_eq!(r0.game_score_deltas, vec![0]);
        assert_eq!(r0.unit_counts, vec![0]);

        // Add a recruited unit to verify unit_counts preservation alongside city conquest.
        env.envs[0].state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from("unit_test_0"),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let setup_city_and_assault = |env: &mut VecEnv, coord: HexCoord, token_num: u32| {
            let mut hex = HexState {
                coord,
                terrain: Terrain::Plains,
                tile_id: TileId::Core7WhiteCity,
                site: Some(Site {
                    site_type: mk_types::enums::SiteType::City,
                    owner: None,
                    is_conquered: false,
                    is_burned: false,
                    is_secret: false,
                    city_color: Some(BasicManaColor::White),
                    mine_color: None,
                    deep_mine_colors: None,
                }),
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            };
            hex.enemies.push(HexEnemy {
                token_id: EnemyTokenId::from(format_enemy_token_id(ENEMY_DIGGERS, token_num)),
                color: EnemyColor::Green,
                is_revealed: true,
            });
            env.envs[0].state.map.hexes.insert(coord.key(), hex);
            let player = &mut env.envs[0].state.players[0];
            player.move_points = 10;
            player.crystals.red = 3;
            player.crystals.blue = 3;
            player.hand = vec![
                mk_types::ids::CardId::from(CARD_RAGE),
                mk_types::ids::CardId::from(CARD_RAGE),
                mk_types::ids::CardId::from(CARD_DETERMINATION),
            ];
            env.envs[0].action_set = filter_undo(enumerate_legal_actions_with_undo(
                &env.envs[0].state,
                0,
                &env.envs[0].undo_stack,
            ));
            env.envs[0].refresh_live_score();
            let move_idx = env.envs[0]
                .action_set
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::Move { target, .. } if *target == coord))
                .expect("Move onto adjacent city hex should be legal");
            let score_before = calculate_solo_live_score(&env.envs[0].state).total_score;
            let res = env.step_batch(&[move_idx as i32]);
            (res, score_before)
        };

        let origin = env.envs[0].state.players[0].position.expect("player has position");
        let city1_coord = HexCoord::new(origin.q + 1, origin.r);
        let (r1, score_before_1) = setup_city_and_assault(&mut env, city1_coord, 1);
        assert_eq!(r1.cities_conquered, vec![1], "first city conquered");
        assert_eq!(
            r1.objective_score_deltas,
            vec![10],
            "City 1 in Solo Conquest must yield +10 objective_score_delta"
        );
        assert_eq!(
            r1.game_score_deltas[0],
            calculate_solo_live_score(&env.envs[0].state).total_score - score_before_1
        );
        assert_eq!(r1.unit_counts, vec![1]);

        // Finish turn 1 (plus any level-up choices) so turn 2 can assault City 2 cleanly.
        let end_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::EndTurn))
            .expect("EndTurn should be legal after city assault");
        let _ = env.step_batch(&[end_idx as i32]);
        while env.envs[0].state.players[0].pending.active.is_some() {
            let _ = env.step_batch(&[0]);
        }

        // Assault City 2 adjacent to player's new position -> +25 objective delta (+10 + 15 all-completed)
        let pos2 = env.envs[0].state.players[0].position.expect("player has position");
        let city2_coord = HexCoord::new(pos2.q + 1, pos2.r);
        let (r2, score_before_2) = setup_city_and_assault(&mut env, city2_coord, 2);
        assert_eq!(r2.cities_conquered, vec![2], "second city conquered");
        assert_eq!(
            r2.objective_score_deltas,
            vec![25],
            "City 2 in Solo Conquest must yield +25 objective_score_delta (+10 city + 15 all-cities bonus)"
        );
        assert!(
            r2.game_score_deltas[0] > 25,
            "expected game_score_delta > 25 with TimeEfficiency bonus, got {}",
            r2.game_score_deltas[0]
        );
        assert_eq!(
            r2.game_score_deltas[0],
            calculate_solo_live_score(&env.envs[0].state).total_score - score_before_2
        );
    }

    #[test]
    fn step_batch_populates_terminal_deed_counts_and_total_rounds_only_when_done() {
        use mk_data::cards::{CARD_FIREBALL, CARD_HORN_OF_WRATH, CARD_INTIMIDATE};
        use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;

        let mut env = VecEnv::try_new(VecEnvConfig {
            num_envs: 1,
            base_seed: 42,
            hero_selection: HeroSelection::Fixed(Hero::Arythea),
            max_steps: 2,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            ..VecEnvConfig::default()
        })
        .expect("solo_conquest env should initialize");

        env.envs[0].state.players[0].hand.push(mk_types::ids::CardId::from(CARD_FIREBALL));
        env.envs[0].state.players[0].deck.push(mk_types::ids::CardId::from(CARD_INTIMIDATE));
        env.envs[0].state.players[0].discard.push(mk_types::ids::CardId::from(CARD_HORN_OF_WRATH));
        env.envs[0].refresh_live_score();

        let step1 = env.step_batch(&[0]);
        assert!(!step1.dones[0]);
        assert_eq!(step1.spell_counts, vec![0]);
        assert_eq!(step1.advanced_action_counts, vec![0]);
        assert_eq!(step1.artifact_counts, vec![0]);
        assert_eq!(step1.total_rounds, vec![0]);

        let step2 = env.step_batch(&[0]);
        assert!(step2.dones[0]);
        assert!(!step2.panicked[0]);
        assert_eq!(step2.spell_counts, vec![1]);
        assert_eq!(step2.advanced_action_counts, vec![1]);
        assert_eq!(step2.artifact_counts, vec![1]);
        assert_eq!(step2.total_rounds, vec![6]);
    }

    // =========================================================================
    // BatchOutputV2 & EncoderVersion tests (#1703)
    // =========================================================================

    #[test]
    fn batch_output_v2_pack_handles_zero_entities_and_zero_actions() {
        use mk_features::{
            ActionFeaturesV2, EncodedStepV2, StateFeaturesV2, ENTITY_SCALAR_DIM_V2,
            NUM_POOLS_V2, STATE_SCALAR_DIM_V2,
        };

        let empty_step = EncodedStepV2 {
            state: StateFeaturesV2 {
                scalars: vec![0.25; STATE_SCALAR_DIM_V2],
                ids: [1, 2, 3, 4, 5],
                entities: Vec::new(),
                pool_offsets: [0; NUM_POOLS_V2 + 1],
            },
            actions: ActionFeaturesV2::default(),
        };

        let batch = BatchOutputV2::pack(&[empty_step.clone(), empty_step], &[10, 20]);
        assert_eq!(batch.num_envs, 2);
        assert_eq!(batch.max_entities, 0);
        assert_eq!(batch.max_actions, 0);
        assert_eq!(batch.state_scalars.len(), 2 * STATE_SCALAR_DIM_V2);
        assert_eq!(batch.state_ids, vec![1, 2, 3, 4, 5, 1, 2, 3, 4, 5]);
        assert!(batch.entity_types.is_empty());
        assert!(batch.entity_ids.is_empty());
        assert!(batch.entity_scalars.is_empty());
        assert_eq!(batch.entity_counts, vec![0, 0]);
        assert_eq!(batch.pool_offsets, vec![0; 2 * (NUM_POOLS_V2 + 1)]);
        assert!(batch.action_ids.is_empty());
        assert!(batch.action_scalars.is_empty());
        assert!(batch.action_target_entity_idx.is_empty());
        assert!(batch.action_secondary_entity_idx.is_empty());
        assert_eq!(batch.action_counts, vec![0, 0]);
        assert_eq!(batch.action_target_offsets, vec![0, 0]);
        assert!(batch.action_target_ids.is_empty());
        assert_eq!(batch.action_target_entity_offsets, vec![0, 0]);
        assert!(batch.action_target_entity_indices.is_empty());
        assert_eq!(batch.fames, vec![10, 20]);
        let _ = ENTITY_SCALAR_DIM_V2;
    }

    #[test]
    fn batch_output_v2_pack_tail_pads_entities_actions_and_csr_offsets() {
        use mk_features::{
            ActionFeaturesV2, EncodedStepV2, EntityTokenV2, EntityType, StateFeaturesV2,
            ACTION_SCALAR_DIM, ENTITY_SCALAR_DIM_V2, NUM_POOLS_V2, STATE_SCALAR_DIM_V2,
        };

        let step0 = EncodedStepV2 {
            state: StateFeaturesV2 {
                scalars: vec![1.0; STATE_SCALAR_DIM_V2],
                ids: [10, 20, 30, 1, 40],
                entities: vec![
                    EntityTokenV2 {
                        entity_type: EntityType::HandCard,
                        vocab_ids: [7, 8, 9],
                        scalars: [0.5; ENTITY_SCALAR_DIM_V2],
                    },
                    EntityTokenV2 {
                        entity_type: EntityType::CombatEnemy,
                        vocab_ids: [11, 12, 13],
                        scalars: [1.5; ENTITY_SCALAR_DIM_V2],
                    },
                ],
                pool_offsets: [0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 2, 2],
            },
            actions: ActionFeaturesV2 {
                action_ids: vec![[1, 2, 3, 4, 5, 6], [7, 8, 9, 10, 11, 12]],
                action_scalars: vec![[0.25; ACTION_SCALAR_DIM], [0.75; ACTION_SCALAR_DIM]],
                action_target_offsets: vec![0, 2, 3],
                action_target_ids: vec![100, 101, 102],
                target_entity_idx: vec![0, 1],
                secondary_entity_idx: vec![-1, 0],
                target_entity_offsets: vec![0, 1, 3],
                target_entity_indices: vec![1, 0, 1],
            },
        };

        let step1 = EncodedStepV2 {
            state: StateFeaturesV2 {
                scalars: vec![2.0; STATE_SCALAR_DIM_V2],
                ids: [15, 25, 35, 2, 45],
                entities: vec![EntityTokenV2 {
                    entity_type: EntityType::Hex,
                    vocab_ids: [5, 0, 0],
                    scalars: [2.5; ENTITY_SCALAR_DIM_V2],
                }],
                pool_offsets: [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
            },
            actions: ActionFeaturesV2 {
                action_ids: vec![[21, 22, 23, 24, 25, 26]],
                action_scalars: vec![[0.5; ACTION_SCALAR_DIM]],
                action_target_offsets: vec![0, 1],
                action_target_ids: vec![200],
                target_entity_idx: vec![0],
                secondary_entity_idx: vec![-1],
                target_entity_offsets: vec![0, 1],
                target_entity_indices: vec![0],
            },
        };

        let batch = BatchOutputV2::pack(&[step0, step1], &[4, 9]);
        assert_eq!(batch.max_entities, 2);
        assert_eq!(batch.max_actions, 2);
        assert_eq!(batch.entity_counts, vec![2, 1]);
        assert_eq!(batch.action_counts, vec![2, 1]);

        // Env 1 entity tail at slot 1 is 0-padded
        assert_eq!(
            batch.entity_types,
            vec![
                EntityType::HandCard.as_i32(),
                EntityType::CombatEnemy.as_i32(),
                EntityType::Hex.as_i32(),
                0,
            ]
        );
        assert_eq!(&batch.entity_ids[9..12], &[0, 0, 0]);
        assert_eq!(
            &batch.entity_scalars[3 * ENTITY_SCALAR_DIM_V2..4 * ENTITY_SCALAR_DIM_V2],
            &vec![0.0; ENTITY_SCALAR_DIM_V2][..]
        );

        // Env 1 action tail at slot 1 is -1-padded for entity pointers, 0-padded for ids/scalars
        assert_eq!(batch.action_target_entity_idx, vec![0, 1, 0, -1]);
        assert_eq!(batch.action_secondary_entity_idx, vec![-1, 0, -1, -1]);
        assert_eq!(&batch.action_ids[3 * 6..4 * 6], &[0, 0, 0, 0, 0, 0]);
        assert_eq!(
            &batch.action_scalars[3 * ACTION_SCALAR_DIM..4 * ACTION_SCALAR_DIM],
            &vec![0.0; ACTION_SCALAR_DIM][..]
        );

        // Per-env CSR offsets match v1 layout: env 0 [0, 2, 3], env 1 [3, 4, 4]
        assert_eq!(batch.action_target_offsets, vec![0, 2, 3, 3, 4, 4]);
        assert_eq!(batch.action_target_ids, vec![100, 101, 102, 200]);
        assert_eq!(batch.action_target_entity_offsets, vec![0, 1, 3, 3, 4, 4]);
        assert_eq!(batch.action_target_entity_indices, vec![1, 0, 1, 0]);
        assert_eq!(batch.pool_offsets.len(), 2 * (NUM_POOLS_V2 + 1));
    }

    #[test]
    fn vec_env_v2_encode_search_and_truncation_bootstrap() {
        use mk_data::scenarios::SCENARIO_SOLO_CONQUEST;

        let mut env_v2 = VecEnv::try_new(VecEnvConfig {
            num_envs: 2,
            base_seed: 100,
            max_steps: 1,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            encoder_version: EncoderVersion::V2,
            ..VecEnvConfig::default()
        })
        .expect("v2 VecEnv should initialize");
        assert_eq!(env_v2.encoder_version(), EncoderVersion::V2);

        // 1. Live batch matches single-env encode_step_v2 and preserves pointer bounds.
        let batch_v2 = env_v2.encode_batch_v2();
        assert_eq!(batch_v2.num_envs, 2);
        for (i, single) in env_v2.envs.iter().enumerate() {
            let expected = mk_features::encode_step_v2(&single.state, 0, &single.action_set.actions);
            let ec = expected.state.entities.len();
            let mc = expected.actions.action_ids.len();
            assert_eq!(batch_v2.entity_counts[i] as usize, ec);
            assert_eq!(batch_v2.action_counts[i] as usize, mc);
            for j in 0..mc {
                let p = batch_v2.action_target_entity_idx[i * batch_v2.max_actions + j];
                assert!(p == -1 || (0..ec as i32).contains(&p));
                let s = batch_v2.action_secondary_entity_idx[i * batch_v2.max_actions + j];
                assert!(s == -1 || (0..ec as i32).contains(&s));
            }
        }

        // 2. Search batch v2 matches live batch v2 on forked roots.
        let roots = env_v2.fork_roots(&[0, 1]).unwrap();
        let search_v2 = env_v2.encode_search_batch_v2(&roots).unwrap();
        assert_eq!(search_v2, batch_v2);
        assert_eq!(env_v2.drop_search_states(&roots), 2);

        // 3. Truncation step emits pre-reset bootstrap_batch_v2 and leaves bootstrap_batch None.
        let mut control = VecEnv::try_new(VecEnvConfig {
            num_envs: 2,
            base_seed: 100,
            max_steps: 10,
            scenario_id: SCENARIO_SOLO_CONQUEST.to_string(),
            encoder_version: EncoderVersion::V2,
            ..VecEnvConfig::default()
        })
        .unwrap();
        let _ = control.step_batch(&[0, 0]);
        let expected_pre_reset = control.encode_batch_v2();

        let step_res = env_v2.step_batch(&[0, 0]);
        assert!(step_res.truncated.iter().all(|&t| t));
        assert!(step_res.bootstrap_batch.is_none());
        let boot_v2 = step_res
            .bootstrap_batch_v2
            .expect("v2 VecEnv must populate bootstrap_batch_v2 on truncation");
        assert_eq!(boot_v2, expected_pre_reset);

        // Post-reset live encoding differs from pre-reset bootstrap (new seeds 102, 103).
        assert_ne!(env_v2.encode_batch_v2(), boot_v2);

        // 4. Default EncoderVersion::V1 continues populating bootstrap_batch (not v2).
        let mut env_v1 = VecEnv::try_new(VecEnvConfig {
            num_envs: 1,
            base_seed: 100,
            max_steps: 1,
            ..VecEnvConfig::default()
        })
        .unwrap();
        assert_eq!(env_v1.encoder_version(), EncoderVersion::V1);
        let step_v1 = env_v1.step_batch(&[0]);
        assert!(step_v1.bootstrap_batch.is_some());
        assert!(step_v1.bootstrap_batch_v2.is_none());
    }

    #[test]
    fn env_search_root_exposes_state_actions_and_combat_drill_flag() {
        let mut full_env = VecEnv::new(test_config(2, 42, 50));
        assert!(full_env.env_search_root(2).is_none());
        assert!(full_env.env_search_root(99).is_none());

        let (state0, actions0, end_on_combat_exit0) = full_env
            .env_search_root(0)
            .expect("index 0 must return Some");
        assert!(!end_on_combat_exit0);
        assert!(state0.combat.is_none());
        assert!(!actions0.actions.is_empty());
        assert_eq!(actions0.epoch, state0.action_epoch);
        assert_eq!(actions0.actions.len() as i32, full_env.action_counts()[0]);

        // Stepping updates the borrowed root cleanly.
        let prev_epoch = state0.action_epoch;
        let _ = full_env.step_batch(&[0, 0]);
        let (state0_after, actions0_after, _) = full_env.env_search_root(0).unwrap();
        assert!(state0_after.action_epoch > prev_epoch);
        assert_eq!(actions0_after.epoch, state0_after.action_epoch);

        // CombatDrill reports end_on_combat_exit == true and starts in combat.
        let drill_scenario = TrainingScenario::CombatDrill {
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
        let drill_env = VecEnv::new(VecEnvConfig {
            scenario: drill_scenario,
            ..test_config(2, 77, 50)
        });
        assert!(drill_env.env_search_root(2).is_none());

        let (drill_state, drill_actions, drill_end_on_combat_exit) = drill_env
            .env_search_root(1)
            .expect("index 1 must return Some");
        assert!(drill_end_on_combat_exit);
        assert!(drill_state.combat.is_some());
        assert!(!drill_actions.actions.is_empty());
        assert_eq!(drill_actions.epoch, drill_state.action_epoch);
        assert_eq!(
            drill_actions.actions.len() as i32,
            drill_env.action_counts()[1]
        );
    }

    #[test]
    fn step_batch_total_cards_and_wounds_stay_conserved_across_play_area_and_combat_drill_exit() {
        use mk_types::scoring::POINTS_PER_WOUND;

        let mut env = VecEnv::new(test_config(1, 42, 50));
        // Select a tactic to enter PlayerTurns.
        let tactic_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::SelectTactic { .. }))
            .expect("SelectTactic should be legal at round start");
        let r_tactic = env.step_batch(&[tactic_idx as i32]);
        let initial_total = r_tactic.total_card_counts[0];
        assert_eq!(initial_total, 16);

        // Seed a wound in hand so wound_counts is non-zero before playing a card.
        env.envs[0]
            .state
            .players[0]
            .hand
            .push(mk_types::ids::CardId::from(CARD_WOUND));
        env.envs[0].refresh_live_score();
        let expected_total = initial_total + 1;
        let expected_wounds = 1;

        let play_idx = env.envs[0]
            .action_set
            .actions
            .iter()
            .position(|a| matches!(a, LegalAction::PlayCardSideways { .. }))
            .expect("a sideways play should be legal");
        let r_play = env.step_batch(&[play_idx as i32]);
        assert!(!env.envs[0].state.players[0].play_area.is_empty());
        assert_eq!(
            r_play.total_card_counts[0], expected_total,
            "playing a card into play_area must not shrink total_card_counts"
        );
        assert_eq!(r_play.wound_counts[0], expected_wounds);
        assert_eq!(
            r_play.wound_counts[0],
            count_player_wounds(&env.envs[0].state.players[0]) as i32
        );

        // CombatDrill ends immediately on combat exit while played cards are still in play_area.
        let drill_scenario = TrainingScenario::CombatDrill {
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
        let mut drill_env = VecEnv::new(VecEnvConfig {
            scenario: drill_scenario,
            ..test_config(1, 42, 500)
        });
        let drill_initial_total = drill_env.envs[0].full_deck_card_count();
        let mut saw_play_area_on_done = false;
        let mut done_res = None;
        for _ in 0..200 {
            let play_action = drill_env.envs[0]
                .action_set
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::PlayCardSideways { .. } | LegalAction::PlayCardBasic { .. } | LegalAction::PlayCardPowered { .. }))
                .unwrap_or(0);
            // Capture whether play_area was non-empty before stepping if it finishes on this step.
            let had_play_area = !drill_env.envs[0].state.players[0].play_area.is_empty();
            let res = drill_env.step_batch(&[play_action as i32]);
            if res.dones[0] {
                saw_play_area_on_done = had_play_area;
                done_res = Some(res);
                break;
            }
        }
        let done = done_res.expect("CombatDrill should finish within 200 steps");
        assert!(
            !done.panicked[0],
            "CombatDrill must finish cleanly without an engine panic"
        );
        assert_eq!(
            done.termination_causes[0], TERMINATION_CAUSE_NATURAL_END,
            "CombatDrill must terminate naturally before checking terminal counts"
        );
        assert!(
            saw_play_area_on_done,
            "test must finish CombatDrill with cards in play_area"
        );
        assert_eq!(
            done.total_card_counts[0], drill_initial_total,
            "terminal CombatDrill total_card_counts must include play_area cards"
        );
        assert_eq!(
            done.wound_counts[0] * POINTS_PER_WOUND,
            done.achievement_categories[0][5],
            "terminal wound_counts must match GreatestBeating achievement category"
        );
    }

    #[test]
    fn vec_env_higher_level_ramp_telescoping_and_multi_episode_auto_reset() {
        let num_envs = ALL_HEROES.len();
        let scenario = TrainingScenario::FullGame {
            starting_level: Some(4),
            higher_level_influence_per_level: None,
            city_levels: Some(vec![2, 4]),
        };
        let mut env = VecEnv::try_new(VecEnvConfig {
            num_envs,
            base_seed: 1,
            hero_selection: HeroSelection::RandomAll,
            max_steps: 5,
            scenario,
            scenario_id: mk_data::scenarios::SCENARIO_SOLO_CONQUEST.to_string(),
            combat_oracle: false,
            commerce_oracle: false,
            early_term_fame_step: 0,
            encoder_version: EncoderVersion::V2,
            ..test_config(num_envs, 1, 5)
        })
        .expect("higher-level solo_conquest VecEnv should initialize cleanly");

        let initial_heroes: std::collections::HashSet<Hero> =
            env.envs.iter().map(|e| e.hero).collect();
        assert_eq!(initial_heroes.len(), ALL_HEROES.len());

        let mut ep_start_scores: Vec<i32> = env
            .envs
            .iter()
            .map(|e| calculate_solo_live_score(&e.state).total_score)
            .collect();
        let mut ep_start_fames: Vec<i32> = env
            .envs
            .iter()
            .map(|e| e.state.players[0].fame)
            .collect();
        let mut score_delta_sums = vec![0i32; num_envs];
        let mut fame_delta_sums = vec![0i32; num_envs];
        let mut completed_episodes = vec![0usize; num_envs];

        // Verify Step 0 starts cleanly post-draft with L4 and [2, 4] cities.
        for e in &env.envs {
            assert_eq!(e.state.players[0].level, 4);
            assert_eq!(e.state.scenario_config.city_levels, vec![2, 4]);
            assert!(e.state.players[0].pending.active.is_none());
            assert!(e.state.players[0].pending.deferred.is_empty());
            assert_eq!(e.state.round_phase, mk_types::enums::RoundPhase::TacticsSelection);
        }

        // Run 15 steps (= 3 full 5-step episodes across 2 auto-resets per env).
        let actions = vec![0i32; num_envs];
        for step in 0..15 {
            let res = env.step_batch(&actions);
            for i in 0..num_envs {
                assert!(!res.panicked[i], "env {i} panicked on step {step}");
                score_delta_sums[i] += res.game_score_deltas[i];
                fame_delta_sums[i] += res.fame_deltas[i];

                if res.dones[i] {
                    completed_episodes[i] += 1;
                    // Exact telescoping with zero Turn-0 draft leakage:
                    assert_eq!(
                        ep_start_scores[i] + score_delta_sums[i],
                        res.game_scores[i],
                        "env {i} ep {} game_score_deltas must telescope from post-draft baseline",
                        completed_episodes[i]
                    );
                    assert_eq!(
                        ep_start_fames[i] + fame_delta_sums[i],
                        res.fames[i],
                        "env {i} ep {} fame_deltas must exclude starting L4 fame",
                        completed_episodes[i]
                    );
                    assert_eq!(res.player_levels[i], 4);

                    // Auto-reset must preserve L4 auto-draft and [2, 4] city_levels.
                    let reset_env = &env.envs[i];
                    assert_eq!(reset_env.state.players[0].level, 4);
                    assert_eq!(reset_env.state.scenario_config.city_levels, vec![2, 4]);
                    assert!(reset_env.state.players[0].pending.active.is_none());
                    assert!(reset_env.state.players[0].pending.deferred.is_empty());
                    assert_eq!(
                        reset_env.state.round_phase,
                        mk_types::enums::RoundPhase::TacticsSelection
                    );

                    ep_start_scores[i] = calculate_solo_live_score(&reset_env.state).total_score;
                    ep_start_fames[i] = reset_env.state.players[0].fame;
                    score_delta_sums[i] = 0;
                    fame_delta_sums[i] = 0;
                }
            }
        }

        assert!(
            completed_episodes.iter().all(|&c| c >= 3),
            "expected >= 3 completed episodes per env, got {completed_episodes:?}"
        );
    }

    #[test]
    fn batch_output_v2_pack_parallel_matches_per_env_slices() {
        use mk_features::{
            ActionFeaturesV2, EncodedStepV2, EntityTokenV2, EntityType, StateFeaturesV2,
            ACTION_ID_COUNT, ACTION_SCALAR_DIM, ENTITY_ID_COUNT_V2, ENTITY_SCALAR_DIM_V2,
            NUM_POOLS_V2, STATE_SCALAR_DIM_V2,
        };

        // 16 envs (>= PARALLEL_PACK_THRESHOLD=8) with varying entity/action counts, non-zero
        // entity types, valid secondary pointers, and CSR spans so omitted writes cannot pass.
        let n = 16usize;
        let non_zero_types = [
            EntityType::Frontier,
            EntityType::HandCard,
            EntityType::Unit,
            EntityType::CombatEnemy,
            EntityType::Offer,
        ];
        let mut steps = Vec::with_capacity(n);
        let mut fames = Vec::with_capacity(n);
        for i in 0..n {
            let ec = (i % 5) + 1;
            let ac = (i % 4) + 1;
            let mut entities = Vec::with_capacity(ec);
            for j in 0..ec {
                let mut sc = [0.0f32; ENTITY_SCALAR_DIM_V2];
                sc[0] = (i * 10 + j) as f32;
                entities.push(EntityTokenV2 {
                    entity_type: non_zero_types[(i + j) % non_zero_types.len()],
                    vocab_ids: [(i + j) as u16, j as u16, 0],
                    scalars: sc,
                });
            }
            let mut action_ids = Vec::with_capacity(ac);
            let mut action_scalars = Vec::with_capacity(ac);
            let mut target_entity_idx = Vec::with_capacity(ac);
            let mut secondary_entity_idx = Vec::with_capacity(ac);
            let mut v_off = vec![0u32];
            let mut v_ids = Vec::new();
            let mut e_off = vec![0u32];
            let mut e_ids = Vec::new();
            for j in 0..ac {
                action_ids.push([(i + j) as u16, 1, 2, 3, 4, 5]);
                let mut asc = [0.0f32; ACTION_SCALAR_DIM];
                asc[0] = (i * 100 + j) as f32;
                action_scalars.push(asc);
                target_entity_idx.push((j % ec) as i32);
                secondary_entity_idx.push(if (i + j) % 2 == 0 {
                    ((j + 1) % ec) as i32
                } else {
                    -1
                });
                if (i + j) % 3 == 0 {
                    v_ids.push((i + j + 1) as u16);
                    e_ids.push((j % ec) as i32);
                }
                v_off.push(v_ids.len() as u32);
                e_off.push(e_ids.len() as u32);
            }
            steps.push(EncodedStepV2 {
                state: StateFeaturesV2 {
                    scalars: vec![i as f32; STATE_SCALAR_DIM_V2],
                    ids: [1, 2, 3, 4, i as u16],
                    entities,
                    pool_offsets: [0; NUM_POOLS_V2 + 1],
                },
                actions: ActionFeaturesV2 {
                    action_ids,
                    action_scalars,
                    action_target_offsets: v_off,
                    action_target_ids: v_ids,
                    target_entity_idx,
                    secondary_entity_idx,
                    target_entity_offsets: e_off,
                    target_entity_indices: e_ids,
                },
            });
            fames.push(i as i32 * 3);
        }

        let batch = BatchOutputV2::pack(&steps, &fames);
        let batch_serial = BatchOutputV2::pack_with_threshold(&steps, &fames, usize::MAX);
        assert_eq!(
            batch, batch_serial,
            "parallel BatchOutputV2::pack must be bit-identical to serial pack across all fields"
        );
        assert_eq!(batch.num_envs, n);
        assert_eq!(batch.max_entities, 5);
        assert_eq!(batch.max_actions, 4);

        // Also cover max_actions == 0 (all-empty action lists) at N = 16 parallel vs serial.
        let zero_action_steps: Vec<EncodedStepV2> = steps
            .iter()
            .map(|s| EncodedStepV2 {
                state: s.state.clone(),
                actions: ActionFeaturesV2::default(),
            })
            .collect();
        let batch_zero_par = BatchOutputV2::pack(&zero_action_steps, &fames);
        let batch_zero_ser =
            BatchOutputV2::pack_with_threshold(&zero_action_steps, &fames, usize::MAX);
        assert_eq!(batch_zero_par, batch_zero_ser);
        assert_eq!(batch_zero_par.max_actions, 0);
        assert_eq!(batch_zero_par.action_target_offsets, vec![0; n]);
        assert_eq!(batch_zero_par.action_target_entity_offsets, vec![0; n]);

        let mut expected_v_base = 0i32;
        let mut expected_e_base = 0i32;
        for (i, step) in steps.iter().enumerate() {
            let ec = step.state.entities.len();
            let ac = step.actions.action_ids.len();
            assert_eq!(batch.entity_counts[i], ec as i32);
            assert_eq!(batch.action_counts[i], ac as i32);
            assert_eq!(batch.fames[i], fames[i]);

            for j in 0..ec {
                assert_eq!(
                    batch.entity_types[i * batch.max_entities + j],
                    non_zero_types[(i + j) % non_zero_types.len()].as_i32()
                );
                let id_off = (i * batch.max_entities + j) * ENTITY_ID_COUNT_V2;
                assert_eq!(
                    &batch.entity_ids[id_off..id_off + ENTITY_ID_COUNT_V2],
                    &[(i + j) as i32, j as i32, 0]
                );
                let sc_off = (i * batch.max_entities + j) * ENTITY_SCALAR_DIM_V2;
                assert_eq!(
                    &batch.entity_scalars[sc_off..sc_off + ENTITY_SCALAR_DIM_V2],
                    &step.state.entities[j].scalars
                );
            }
            for j in ec..batch.max_entities {
                assert_eq!(batch.entity_types[i * batch.max_entities + j], 0);
            }

            for j in 0..ac {
                let aid_off = (i * batch.max_actions + j) * ACTION_ID_COUNT;
                assert_eq!(
                    &batch.action_ids[aid_off..aid_off + ACTION_ID_COUNT],
                    &[(i + j) as i32, 1, 2, 3, 4, 5]
                );
                let asc_off = (i * batch.max_actions + j) * ACTION_SCALAR_DIM;
                assert_eq!(
                    &batch.action_scalars[asc_off..asc_off + ACTION_SCALAR_DIM],
                    &step.actions.action_scalars[j]
                );
                assert_eq!(
                    batch.action_target_entity_idx[i * batch.max_actions + j],
                    (j % ec) as i32
                );
                let expected_secondary = if (i + j) % 2 == 0 {
                    ((j + 1) % ec) as i32
                } else {
                    -1
                };
                assert_eq!(
                    batch.action_secondary_entity_idx[i * batch.max_actions + j],
                    expected_secondary
                );
            }
            for j in ac..batch.max_actions {
                assert_eq!(
                    batch.action_target_entity_idx[i * batch.max_actions + j],
                    -1
                );
                assert_eq!(
                    batch.action_secondary_entity_idx[i * batch.max_actions + j],
                    -1
                );
            }

            let csr_off = i * (batch.max_actions + 1);
            assert_eq!(batch.action_target_offsets[csr_off], expected_v_base);
            let v_len = step.actions.action_target_ids.len() as i32;
            assert_eq!(
                batch.action_target_offsets[csr_off + batch.max_actions],
                expected_v_base + v_len
            );
            expected_v_base += v_len;

            assert_eq!(batch.action_target_entity_offsets[csr_off], expected_e_base);
            let e_len = step.actions.target_entity_indices.len() as i32;
            assert_eq!(
                batch.action_target_entity_offsets[csr_off + batch.max_actions],
                expected_e_base + e_len
            );
            expected_e_base += e_len;
        }
        assert_eq!(batch.action_target_ids.len() as i32, expected_v_base);
        assert_eq!(batch.action_target_entity_indices.len() as i32, expected_e_base);
    }
}
