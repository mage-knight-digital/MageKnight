//! PyO3 bindings for Python interop.
//!
//! Exposes the Rust game engine to Python via a `GameEngine` class.
//! This eliminates the need for a WebSocket server — Python drives
//! the engine directly in-process.

// PyO3 #[pymethods] macro generates unnecessary `.into()` on PyErr in PyResult return types.
// See: https://github.com/PyO3/pyo3/issues/4828
#![allow(clippy::useless_conversion)]

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use mk_data::cards::CARD_WOUND;
use mk_data::scenarios::SCENARIO_FIRST_RECONNAISSANCE;
use mk_engine::action_pipeline::{apply_legal_action, initial_events, ApplyError};
use mk_engine::client_state::to_client_state;
use mk_engine::combat_search::{search_combat, CombatSearchConfig};
use mk_engine::commerce_search::{search_commerce, CommerceSearchConfig};
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::scoring::{
    calculate_final_scores, count_player_cards_and_wounds, count_player_wounds,
};
use mk_engine::setup::{create_solo_game_with_scenario, place_initial_tiles};
use mk_engine::undo::UndoStack;
use mk_env::training_scenario::validate_solo_scenario_config;
use mk_env::batch_output_v2::BatchOutputV2;
use mk_env::{EncoderVersion, HeroSelection, SearchCombatMode, SearchHandle, TrainingScenario, VecEnv};
use mk_features::EncodedStep;
use mk_types::enums::Hero;
use mk_types::events::GameEvent;
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::scoring::ExpansionId;
use mk_types::state::GameState;

// =============================================================================
// Hero, hero selection & expansion parsing (reusing serde snake_case enums)
// =============================================================================

const HERO_SELECTION_RANDOM: &str = "random";

fn parse_hero(name: &str) -> PyResult<Hero> {
    let normalized = name.to_lowercase();
    serde_json::from_value(serde_json::Value::String(normalized))
        .map_err(|_| PyValueError::new_err(format!("Unknown hero: {name}")))
}

fn parse_hero_selection(name: &str) -> PyResult<HeroSelection> {
    if name.eq_ignore_ascii_case(HERO_SELECTION_RANDOM) {
        Ok(HeroSelection::RandomAll)
    } else {
        parse_hero(name).map(HeroSelection::Fixed)
    }
}

fn hero_to_snake_case(hero: Hero) -> String {
    match serde_json::to_value(hero).expect("Hero serializes to a snake_case string") {
        serde_json::Value::String(name) => name,
        other => unreachable!("expected Hero string, got {other:?}"),
    }
}

fn parse_expansions(expansions: Option<Vec<String>>) -> PyResult<Vec<ExpansionId>> {
    let Some(raw) = expansions else {
        return Ok(Vec::new());
    };
    raw.into_iter()
        .map(|name| {
            let normalized = name.to_lowercase();
            serde_json::from_value(serde_json::Value::String(normalized))
                .map_err(|_| PyValueError::new_err(format!("Unknown expansion: {name}")))
        })
        .collect()
}

fn parse_scenario(scenario: Option<&str>) -> PyResult<TrainingScenario> {
    match scenario {
        None | Some("full_game") => Ok(TrainingScenario::full_game()),
        Some(json) => serde_json::from_str(json).map_err(|e| {
            PyValueError::new_err(format!("Invalid scenario JSON: {e}"))
        }),
    }
}

// =============================================================================
// PyEncodedStep — RL feature encoding exposed to Python
// =============================================================================

/// Encoded RL features for one decision step.
///
/// Contains state features (shared across actions) and per-action features.
/// Use accessor methods to extract data for tensor construction.
///
///     encoded = engine.encode_step()
///     scalars = encoded.state_scalars()       # 99 floats
///     mode = encoded.mode_id()                # u16
///     action_types = encoded.action_type_ids() # list[u16]
#[pyclass]
struct PyEncodedStep {
    inner: EncodedStep,
}

#[pymethods]
impl PyEncodedStep {
    // ── State features ──────────────────────────────────────────────

    /// STATE_SCALAR_DIM state scalar features.
    fn state_scalars(&self) -> Vec<f32> {
        self.inner.state.scalars.clone()
    }

    /// MODE_VOCAB index for the current game mode.
    fn mode_id(&self) -> u16 {
        self.inner.state.mode_id
    }

    /// CARD_VOCAB indices for cards in the player's hand.
    fn hand_card_ids(&self) -> Vec<u16> {
        self.inner.state.hand_card_ids.clone()
    }

    /// CARD_VOCAB indices for cards in the draw pile.
    fn deck_card_ids(&self) -> Vec<u16> {
        self.inner.state.deck_card_ids.clone()
    }

    /// CARD_VOCAB indices for cards in the discard pile.
    fn discard_card_ids(&self) -> Vec<u16> {
        self.inner.state.discard_card_ids.clone()
    }

    /// UNIT_VOCAB indices for the player's units.
    fn unit_ids(&self) -> Vec<u16> {
        self.inner.state.unit_ids.clone()
    }

    /// UNIT_SCALAR_DIM floats per unit [is_ready, is_wounded] (list of lists).
    fn unit_scalars(&self) -> Vec<Vec<f32>> {
        self.inner.state.unit_scalars.clone()
    }

    /// SKILL_VOCAB indices for the player's skills.
    fn skill_ids(&self) -> Vec<u16> {
        self.inner.state.skill_ids.clone()
    }

    /// TERRAIN_VOCAB index for the current hex terrain.
    fn current_terrain_id(&self) -> u16 {
        self.inner.state.current_terrain_id
    }

    /// SITE_VOCAB index for the current hex site type.
    fn current_site_type_id(&self) -> u16 {
        self.inner.state.current_site_type_id
    }

    /// ENEMY_VOCAB indices for combat enemies.
    fn combat_enemy_ids(&self) -> Vec<u16> {
        self.inner.state.combat_enemy_ids.clone()
    }

    /// COMBAT_ENEMY_SCALAR_DIM floats per combat enemy (list of lists).
    fn combat_enemy_scalars(&self) -> Vec<Vec<f32>> {
        self.inner.state.combat_enemy_scalars.clone()
    }

    /// SITE_VOCAB indices for all visible sites on the map.
    fn visible_site_ids(&self) -> Vec<u16> {
        self.inner.state.visible_site_ids.clone()
    }

    /// SITE_SCALAR_DIM floats per visible site (list of lists).
    fn visible_site_scalars(&self) -> Vec<Vec<f32>> {
        self.inner.state.visible_site_scalars.clone()
    }

    /// ENEMY_VOCAB indices for all map enemies (not in active combat).
    fn map_enemy_ids(&self) -> Vec<u16> {
        self.inner.state.map_enemy_ids.clone()
    }

    /// MAP_ENEMY_SCALAR_DIM floats per map enemy (list of lists).
    fn map_enemy_scalars(&self) -> Vec<Vec<f32>> {
        self.inner.state.map_enemy_scalars.clone()
    }

    /// TERRAIN_VOCAB indices for all revealed hexes on the map.
    fn revealed_hex_terrain_ids(&self) -> Vec<u16> {
        self.inner.state.revealed_hex_terrain_ids.clone()
    }

    /// HEX_SCALAR_DIM floats per revealed hex (list of lists).
    fn revealed_hex_scalars(&self) -> Vec<Vec<f32>> {
        self.inner.state.revealed_hex_scalars.clone()
    }

    // ── Action features ─────────────────────────────────────────────

    /// Number of legal actions.
    fn action_count(&self) -> usize {
        self.inner.actions.len()
    }

    /// ACTION_TYPE_VOCAB indices for all actions.
    fn action_type_ids(&self) -> Vec<u16> {
        self.inner.actions.iter().map(|a| a.action_type_id).collect()
    }

    /// SOURCE_VOCAB indices for all actions.
    fn action_source_ids(&self) -> Vec<u16> {
        self.inner.actions.iter().map(|a| a.source_id).collect()
    }

    /// CARD_VOCAB indices for all actions.
    fn action_card_ids(&self) -> Vec<u16> {
        self.inner.actions.iter().map(|a| a.card_id).collect()
    }

    /// UNIT_VOCAB indices for all actions.
    fn action_unit_ids(&self) -> Vec<u16> {
        self.inner.actions.iter().map(|a| a.unit_id).collect()
    }

    /// ENEMY_VOCAB indices for all actions.
    fn action_enemy_ids(&self) -> Vec<u16> {
        self.inner.actions.iter().map(|a| a.enemy_id).collect()
    }

    /// SKILL_VOCAB indices for all actions.
    fn action_skill_ids(&self) -> Vec<u16> {
        self.inner.actions.iter().map(|a| a.skill_id).collect()
    }

    /// ACTION_SCALAR_DIM floats per action (M x 34 list of lists).
    fn action_scalars(&self) -> Vec<Vec<f32>> {
        self.inner.actions.iter().map(|a| a.scalars.clone()).collect()
    }

    /// ENEMY_VOCAB indices for multi-target attacks at the given action index.
    fn action_target_enemy_ids(&self, index: usize) -> PyResult<Vec<u16>> {
        self.inner
            .actions
            .get(index)
            .map(|a| a.target_enemy_ids.clone())
            .ok_or_else(|| {
                PyValueError::new_err(format!(
                    "Action index {} out of range (0..{})",
                    index,
                    self.inner.actions.len()
                ))
            })
    }
}

// =============================================================================
// PyEncodedStepV2 — v2 RL feature encoding exposed to Python
// =============================================================================

/// Encoded v2 RL features for one decision step.
///
/// Mirrors `BatchOutputV2` field names and dtypes, returning writable C-contiguous
/// NumPy arrays (without the batch axis) for array fields.
#[pyclass]
struct PyEncodedStepV2 {
    batch: BatchOutputV2,
    numpy: NumpyFfi,
}

#[pymethods]
impl PyEncodedStepV2 {
    fn state_scalars(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_f32_to_numpy(py, &self.numpy, &self.batch.state_scalars, &[mk_features::STATE_SCALAR_DIM_V2])
    }

    fn state_ids(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(py, &self.numpy, &self.batch.state_ids, &[mk_features::STATE_ID_COUNT_V2])
    }

    fn entity_types(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(py, &self.numpy, &self.batch.entity_types, &[self.batch.max_entities])
    }

    fn entity_ids(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(
            py,
            &self.numpy,
            &self.batch.entity_ids,
            &[self.batch.max_entities, mk_features::ENTITY_ID_COUNT_V2],
        )
    }

    fn entity_scalars(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_f32_to_numpy(
            py,
            &self.numpy,
            &self.batch.entity_scalars,
            &[self.batch.max_entities, mk_features::ENTITY_SCALAR_DIM_V2],
        )
    }

    fn entity_count(&self) -> usize {
        self.batch.max_entities
    }

    fn pool_offsets(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(py, &self.numpy, &self.batch.pool_offsets, &[mk_features::NUM_POOLS_V2 + 1])
    }

    fn action_ids(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(
            py,
            &self.numpy,
            &self.batch.action_ids,
            &[self.batch.max_actions, mk_features::ACTION_ID_COUNT],
        )
    }

    fn action_scalars(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_f32_to_numpy(
            py,
            &self.numpy,
            &self.batch.action_scalars,
            &[self.batch.max_actions, mk_features::ACTION_SCALAR_DIM],
        )
    }

    fn action_target_entity_idx(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(py, &self.numpy, &self.batch.action_target_entity_idx, &[self.batch.max_actions])
    }

    fn action_secondary_entity_idx(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(py, &self.numpy, &self.batch.action_secondary_entity_idx, &[self.batch.max_actions])
    }

    fn action_count(&self) -> usize {
        self.batch.max_actions
    }

    fn action_target_offsets(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(py, &self.numpy, &self.batch.action_target_offsets, &[self.batch.max_actions + 1])
    }

    fn action_target_ids(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(
            py,
            &self.numpy,
            &self.batch.action_target_ids,
            &[self.batch.action_target_ids.len()],
        )
    }

    fn action_target_entity_offsets(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(
            py,
            &self.numpy,
            &self.batch.action_target_entity_offsets,
            &[self.batch.max_actions + 1],
        )
    }

    fn action_target_entity_indices(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        vec_i32_to_numpy(
            py,
            &self.numpy,
            &self.batch.action_target_entity_indices,
            &[self.batch.action_target_entity_indices.len()],
        )
    }

    fn fame(&self) -> i32 {
        self.batch.fames[0]
    }
}

// =============================================================================
// GameEngine — the main Python-facing class
// =============================================================================

/// A self-contained Mage Knight game engine.
///
/// Wraps the Rust game state, undo stack, and cached legal action set.
/// All game logic runs in-process — no network, no WebSocket.
///
/// Usage from Python:
///
///     from mk_python import GameEngine
///     engine = GameEngine(seed=42, hero="arythea")
///     while not engine.is_game_ended():
///         n = engine.legal_action_count()
///         engine.apply_action(random.randint(0, n - 1))
///     print(engine.fame())
#[pyclass]
struct GameEngine {
    state: GameState,
    undo_stack: UndoStack,
    action_set: LegalActionSet,
    player_idx: usize,
    step_count: u64,
    /// Events from the last action (or initial events on new game).
    last_events: Vec<GameEvent>,
    /// When true, Undo actions are filtered from the legal action set.
    rl_mode: bool,
}

impl GameEngine {
    fn refresh_action_set(&mut self) {
        self.action_set = enumerate_legal_actions_with_undo(
            &self.state,
            self.player_idx,
            &self.undo_stack,
        );
        if self.rl_mode {
            self.action_set
                .actions
                .retain(|a| !matches!(a, LegalAction::Undo));
        }
    }
}

#[pymethods]
impl GameEngine {
    /// Create a new solo game.
    ///
    /// Args:
    ///     seed: RNG seed for deterministic game generation.
    ///     hero: Hero name (e.g. "arythea", "tovak", "goldyx").
    ///     scenario_id: Solo scenario ID (default "first_reconnaissance").
    ///     enabled_expansions: Optional list of expansion names to merge on top of scenario defaults.
    #[new]
    #[pyo3(signature = (seed=42, hero="arythea", scenario_id=SCENARIO_FIRST_RECONNAISSANCE, enabled_expansions=None))]
    fn new(
        seed: u32,
        hero: &str,
        scenario_id: &str,
        enabled_expansions: Option<Vec<String>>,
    ) -> PyResult<Self> {
        let hero_enum = parse_hero(hero)?;
        let expansions = parse_expansions(enabled_expansions)?;
        let config = validate_solo_scenario_config(scenario_id, &expansions)
            .map_err(PyValueError::new_err)?;
        let mut state = create_solo_game_with_scenario(seed, hero_enum, config, scenario_id);
        place_initial_tiles(&mut state);
        let undo_stack = UndoStack::new();
        let player_idx = 0;
        let action_set = enumerate_legal_actions_with_undo(&state, player_idx, &undo_stack);
        let events = initial_events(&state, seed, hero_enum);

        Ok(Self {
            state,
            undo_stack,
            action_set,
            player_idx,
            step_count: 0,
            last_events: events,
            rl_mode: false,
        })
    }

    /// Enable RL mode: filters Undo from legal actions.
    fn set_rl_mode(&mut self, enabled: bool) {
        self.rl_mode = enabled;
        self.refresh_action_set();
    }

    /// Number of legal actions available in the current state.
    fn legal_action_count(&self) -> usize {
        self.action_set.actions.len()
    }

    /// The epoch (monotonic counter) of the current action set.
    fn epoch(&self) -> u64 {
        self.action_set.epoch
    }

    /// Apply the legal action at the given index.
    ///
    /// Args:
    ///     action_index: Index into the legal actions list (0-based).
    ///
    /// Returns:
    ///     True if the game ended after this action, False otherwise.
    ///
    /// Raises:
    ///     ValueError: If the index is out of range or the action fails.
    fn apply_action(&mut self, action_index: usize) -> PyResult<bool> {
        if action_index >= self.action_set.actions.len() {
            let diag = self.debug_empty_actions();
            return Err(PyValueError::new_err(format!(
                "Action index {} out of range (0..{}) | {}",
                action_index,
                self.action_set.actions.len(),
                diag,
            )));
        }

        let action = self.action_set.actions[action_index].clone();
        let epoch = self.action_set.epoch;

        // Wrap in catch_unwind to convert panics into Python exceptions
        // instead of aborting the process.
        let result = catch_unwind(AssertUnwindSafe(|| {
            apply_legal_action(
                &mut self.state,
                &mut self.undo_stack,
                self.player_idx,
                &action,
                epoch,
            )
        }));

        match result {
            Ok(Ok(apply_result)) => {
                self.step_count += 1;
                self.last_events = apply_result.events;
                // Re-enumerate legal actions after state change.
                self.refresh_action_set();
                Ok(apply_result.game_ended)
            }
            Ok(Err(ApplyError::StaleActionSet { expected, got })) => {
                Err(PyValueError::new_err(format!(
                    "Stale epoch: state at {expected}, action set at {got}"
                )))
            }
            Ok(Err(ApplyError::InternalError(msg))) => {
                Err(PyValueError::new_err(format!("Internal error: {msg}")))
            }
            Err(panic_info) => {
                let msg = if let Some(s) = panic_info.downcast_ref::<String>() {
                    s.clone()
                } else if let Some(s) = panic_info.downcast_ref::<&str>() {
                    s.to_string()
                } else {
                    "Unknown panic in engine".to_string()
                };
                Err(PyRuntimeError::new_err(format!("Engine panic: {msg}")))
            }
        }
    }

    /// Whether the game has ended.
    fn is_game_ended(&self) -> bool {
        self.state.game_ended
    }

    /// Current player fame.
    fn fame(&self) -> i32 {
        self.state.players[self.player_idx].fame
    }

    /// Current player level.
    fn level(&self) -> u32 {
        self.state.players[self.player_idx].level
    }

    /// Current player reputation.
    fn reputation(&self) -> i8 {
        self.state.players[self.player_idx].reputation
    }

    /// Number of wound cards in hand.
    fn wound_count(&self) -> i32 {
        self.state.players[self.player_idx]
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count() as i32
    }

    /// Total wound cards across all owned card zones.
    fn full_deck_wound_count(&self) -> i32 {
        count_player_wounds(&self.state.players[self.player_idx]) as i32
    }

    /// Total cards across all owned card zones.
    fn full_deck_card_count(&self) -> i32 {
        count_player_cards_and_wounds(&self.state.players[self.player_idx]).0 as i32
    }

    /// Current round number.
    fn round(&self) -> u32 {
        self.state.round
    }

    /// Whether the scenario end condition has been triggered (e.g. city revealed).
    fn scenario_end_triggered(&self) -> bool {
        self.state.scenario_end_triggered
    }

    /// Current player position as (q, r) hex coordinates, or None if not on the map.
    fn player_position(&self) -> Option<(i32, i32)> {
        self.state.players[self.player_idx]
            .position
            .map(|p| (p.q, p.r))
    }

    /// Total steps applied so far.
    fn step_count(&self) -> u64 {
        self.step_count
    }

    /// Undo the last reversible action.
    ///
    /// Returns True if undo succeeded, False if nothing to undo.
    fn undo(&mut self) -> bool {
        if self.undo_stack.restore_next_epoch(&mut self.state) {
            self.last_events = vec![GameEvent::Undone {
                player_id: self.state.players[self.player_idx].id.clone(),
            }];
            self.refresh_action_set();
            true
        } else {
            false
        }
    }

    /// Auto-resolve combat using the exhaustive search oracle.
    ///
    /// If the engine is currently in combat, runs the combat search to find
    /// the optimal action sequence, then replays those actions. Returns the
    /// list of action indices that were applied (for recording in replays).
    ///
    /// Returns an empty list if not in combat.
    fn auto_resolve_combat(&mut self) -> PyResult<Vec<i32>> {
        if self.state.combat.is_none() {
            return Ok(vec![]);
        }

        let config = CombatSearchConfig {
            node_limit: 1_000_000,
            seed_rollouts: 500,
            ..CombatSearchConfig::default()
        };
        let result = search_combat(&self.state, &config);

        let mut action_indices = Vec::new();

        // Replay optimal actions from the search result
        for action in &result.actions {
            if self.state.combat.is_none() || self.state.game_ended {
                break;
            }
            // Find the action index in the current legal action set
            let idx = self.action_set.actions.iter().position(|a| a == action);
            if let Some(idx) = idx {
                action_indices.push(idx as i32);
                // Apply it through the normal path to keep events/epoch in sync
                let epoch = self.action_set.epoch;
                match apply_legal_action(
                    &mut self.state,
                    &mut self.undo_stack,
                    self.player_idx,
                    action,
                    epoch,
                ) {
                    Ok(apply_result) => {
                        self.step_count += 1;
                        self.last_events = apply_result.events;
                        self.refresh_action_set();
                    }
                    Err(_) => break,
                }
            } else {
                break; // Action not found — fall through to fallback
            }
        }

        // Fallback: if combat didn't fully resolve, pick EndCombatPhase or EndTurn
        // to cleanly exit. Avoid picking card plays after all enemies are defeated.
        while self.state.combat.is_some() && !self.state.game_ended {
            if self.action_set.actions.is_empty() {
                break;
            }
            // Prefer EndCombatPhase > EndTurn > action 0
            let fallback_idx = self
                .action_set
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::EndCombatPhase))
                .or_else(|| {
                    self.action_set
                        .actions
                        .iter()
                        .position(|a| matches!(a, LegalAction::EndTurn))
                })
                .unwrap_or(0);
            action_indices.push(fallback_idx as i32);
            let action = self.action_set.actions[fallback_idx].clone();
            let epoch = self.action_set.epoch;
            match apply_legal_action(
                &mut self.state,
                &mut self.undo_stack,
                self.player_idx,
                &action,
                epoch,
            ) {
                Ok(apply_result) => {
                    self.step_count += 1;
                    self.last_events = apply_result.events;
                    self.refresh_action_set();
                }
                Err(_) => break,
            }
        }

        Ok(action_indices)
    }

    /// Whether the engine is currently in combat.
    fn in_combat(&self) -> bool {
        self.state.combat.is_some()
    }

    /// Get the oracle's recommended action index for the current combat state.
    ///
    /// Runs the combat search and returns the index of the first action
    /// in the optimal sequence (within the current legal action set).
    /// Returns None if not in combat or no action found.
    ///
    /// Does NOT apply the action — call apply_action() with the result.
    fn combat_oracle_action(&self) -> Option<usize> {
        self.state.combat.as_ref()?;

        let config = CombatSearchConfig {
            node_limit: 1_000_000,
            seed_rollouts: 500,
            ..CombatSearchConfig::default()
        };
        let result = search_combat(&self.state, &config);

        // Find the first action from the optimal sequence in the current action set
        if let Some(action) = result.actions.first() {
            self.action_set
                .actions
                .iter()
                .position(|a| a == action)
        } else {
            // Search returned no actions — all enemies defeated or no viable path.
            // Find EndCombatPhase to cleanly exit; return None if not available.
            self.action_set
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::EndCombatPhase))
        }
    }

    /// Whether the player is currently interacting at a site (commerce mode).
    fn is_interacting(&self) -> bool {
        self.state.players[self.player_idx]
            .flags
            .contains(mk_types::state::PlayerFlags::IS_INTERACTING)
    }

    /// Auto-resolve commerce interaction using the search oracle.
    /// Plays cards for influence and makes optimal purchases.
    /// Returns the list of action indices applied.
    fn auto_resolve_commerce(&mut self) -> PyResult<Vec<i32>> {
        if !self.is_interacting() {
            return Ok(vec![]);
        }

        let config = CommerceSearchConfig {
            node_limit: 500_000,
            seed_rollouts: 200,
            ..CommerceSearchConfig::default()
        };
        let result = search_commerce(&self.state, &config);

        let mut action_indices = Vec::new();

        for action in &result.actions {
            if !self.is_interacting()
                || self.state.game_ended
                || self.state.combat.is_some()
            {
                break;
            }
            if let Some(idx) = self.action_set.actions.iter().position(|a| a == action) {
                let epoch = self.action_set.epoch;
                match apply_legal_action(
                    &mut self.state,
                    &mut self.undo_stack,
                    self.player_idx,
                    action,
                    epoch,
                ) {
                    Ok(apply_result) => {
                        action_indices.push(idx as i32);
                        self.step_count += 1;
                        self.last_events = apply_result.events;
                        self.refresh_action_set();
                    }
                    Err(_) => break,
                }
            } else {
                break;
            }
        }

        // Fallback: EndTurn if still interacting
        if self.is_interacting() && !self.state.game_ended {
            if let Some(end_idx) = self
                .action_set
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::EndTurn))
            {
                let action = self.action_set.actions[end_idx].clone();
                let epoch = self.action_set.epoch;
                if let Ok(apply_result) = apply_legal_action(
                    &mut self.state,
                    &mut self.undo_stack,
                    self.player_idx,
                    &action,
                    epoch,
                ) {
                    action_indices.push(end_idx as i32);
                    self.step_count += 1;
                    self.last_events = apply_result.events;
                    self.refresh_action_set();
                }
            }
        }

        Ok(action_indices)
    }

    /// Get the commerce oracle's recommended action index for the current state.
    /// Returns None if not interacting or no action found.
    fn commerce_oracle_action(&self) -> Option<usize> {
        if !self.is_interacting() {
            return None;
        }

        let config = CommerceSearchConfig {
            node_limit: 500_000,
            seed_rollouts: 200,
            ..CommerceSearchConfig::default()
        };
        let result = search_commerce(&self.state, &config);

        if let Some(action) = result.actions.first() {
            self.action_set.actions.iter().position(|a| a == action)
        } else {
            // No useful commerce — EndTurn
            self.action_set
                .actions
                .iter()
                .position(|a| matches!(a, LegalAction::EndTurn))
        }
    }

    /// Get the legal actions as a JSON string.
    ///
    /// Returns a JSON array of LegalAction objects. Useful for debugging
    /// or when Python code needs to inspect action details.
    fn legal_actions_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.action_set.actions)
            .map_err(|e| PyValueError::new_err(format!("Serialization error: {e}")))
    }

    /// Get a single legal action as a JSON string by index.
    ///
    /// Args:
    ///     action_index: Index into the legal actions list (0-based).
    ///
    /// Returns a JSON string of the LegalAction at the given index.
    fn legal_action_json(&self, action_index: usize) -> PyResult<String> {
        let action = self.action_set.actions.get(action_index).ok_or_else(|| {
            PyValueError::new_err(format!(
                "Action index {} out of range (0..{})",
                action_index,
                self.action_set.actions.len()
            ))
        })?;
        serde_json::to_string(action)
            .map_err(|e| PyValueError::new_err(format!("Serialization error: {e}")))
    }

    /// Get the events from the last action as a JSON string.
    ///
    /// Returns a JSON array of GameEvent objects. After `new()`, returns
    /// the initial events (GameStarted, TurnStarted). After each
    /// `apply_action()`, returns events from that action.
    fn events_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.last_events)
            .map_err(|e| PyValueError::new_err(format!("Serialization error: {e}")))
    }

    /// Get the client-visible game state as a JSON string.
    ///
    /// Returns the same filtered state shape that the WebSocket server
    /// would send. Useful for compatibility with existing Python code
    /// that parses ClientGameState JSON.
    fn client_state_json(&self) -> PyResult<String> {
        let player_id = &self.state.players[self.player_idx].id;
        let client_state = to_client_state(&self.state, player_id);
        serde_json::to_string(&client_state)
            .map_err(|e| PyValueError::new_err(format!("Serialization error: {e}")))
    }

    /// Compute and return final scores as a JSON string.
    ///
    /// Can be called at any point but is most meaningful after game_ended.
    fn final_scores_json(&self) -> PyResult<String> {
        let scores = calculate_final_scores(&self.state);
        serde_json::to_string(&scores)
            .map_err(|e| PyValueError::new_err(format!("Serialization error: {e}")))
    }

    /// Encode the current state + legal actions into RL features.
    ///
    /// Returns a PyEncodedStep containing:
    /// - State features (99 scalars, mode, entity pools with unit scalars)
    /// - Per-action features (6 vocab IDs + 34 scalars each)
    ///
    /// This replaces the Python-side feature extraction pipeline,
    /// eliminating JSON serialization and dict-crawling overhead.
    fn encode_step(&self) -> PyEncodedStep {
        let encoded = mk_features::encode_step(
            &self.state,
            self.player_idx,
            &self.action_set,
        );
        PyEncodedStep { inner: encoded }
    }

    /// Encode the current state + legal actions into v2 RL features.
    fn encode_step_v2(&self, py: Python<'_>) -> PyResult<PyEncodedStepV2> {
        let numpy = NumpyFfi::import(py)?;
        let encoded = mk_features::encode_step_v2(
            &self.state,
            self.player_idx,
            &self.action_set.actions,
        );
        let fame = self.state.players[self.player_idx].fame;
        let batch = BatchOutputV2::pack(&[encoded], &[fame]);
        Ok(PyEncodedStepV2 { batch, numpy })
    }

    /// String representation for debugging.
    fn __repr__(&self) -> String {
        format!(
            "GameEngine(round={}, fame={}, steps={}, actions={}, ended={})",
            self.state.round,
            self.state.players[self.player_idx].fame,
            self.step_count,
            self.action_set.actions.len(),
            self.state.game_ended,
        )
    }

    /// Dump internal state for debugging zero-action situations.
    fn debug_state(&self) -> String {
        let s = &self.state;
        let p = &s.players[self.player_idx];
        format!(
            "round={} phase={:?} round_phase={:?} game_ended={}\n\
             current_player_index={} turn_order={:?}\n\
             tactics_selection_order={:?} current_tactic_selector={:?}\n\
             end_of_round_announced_by={:?} scenario_end_triggered={}\n\
             final_turns_remaining={:?} players_with_final_turn={:?}\n\
             player.id={} player.selected_tactic={:?}\n\
             player.flags={:?} player.pending.active={:?}\n\
             player.pending.deferred={}\n\
             combat={} dummy_player={:?}\n\
             available_tactics={:?}\n\
             player.hand={:?}\n\
             player.position={:?}\n\
             player.units={}\n\
             player.move_points={} player.influence_points={}",
            s.round, s.phase, s.round_phase, s.game_ended,
            s.current_player_index, s.turn_order,
            s.tactics_selection_order, s.current_tactic_selector,
            s.end_of_round_announced_by, s.scenario_end_triggered,
            s.final_turns_remaining, s.players_with_final_turn,
            p.id, p.selected_tactic,
            p.flags, p.pending.active,
            p.pending.deferred.len(),
            s.combat.is_some(), s.dummy_player.is_some(),
            s.available_tactics,
            p.hand, p.position,
            p.units.len(),
            p.move_points, p.influence_points,
        )
    }
}

impl GameEngine {
    /// Diagnostic string for empty-action-set errors.
    fn debug_empty_actions(&self) -> String {
        let s = &self.state;
        let p = &s.players[self.player_idx];
        let combat_info = match s.combat.as_ref() {
            Some(c) => format!(
                "combat(phase={:?} enemies={} declared_targets={:?} declared_type={:?})",
                c.phase,
                c.enemies.iter().filter(|e| !e.is_defeated).count(),
                c.declared_attack_targets.as_ref().map(|t| t.len()),
                c.declared_attack_type,
            ),
            None => "no_combat".to_string(),
        };
        format!(
            "phase={:?} round_phase={:?} ended={} pending={:?} deferred={} flags={:?} hand={} {} undo={}",
            s.phase, s.round_phase, s.game_ended,
            p.pending.active, p.pending.deferred.len(),
            p.flags, p.hand.len(),
            combat_info,
            self.undo_stack.can_undo(),
        )
    }
}

// =============================================================================
// PyVecEnv — vectorized environment for batched RL training
// =============================================================================

/// Cached NumPy callables/dtypes for fast zero-copy `PyByteArray` -> `ndarray` export.
struct NumpyFfi {
    frombuffer: Py<PyAny>,
    dtype_f32: Py<PyAny>,
    dtype_i32: Py<PyAny>,
    dtype_bool: Py<PyAny>,
}

impl NumpyFfi {
    fn import(py: Python<'_>) -> PyResult<Self> {
        let np = py.import("numpy")?;
        Ok(Self {
            frombuffer: np.getattr("frombuffer")?.unbind(),
            dtype_f32: np.getattr("float32")?.unbind(),
            dtype_i32: np.getattr("int32")?.unbind(),
            dtype_bool: np.getattr("bool_")?.unbind(),
        })
    }
}

/// Vectorized environment running N parallel Mage Knight games.
///
/// Uses Rayon for parallel stepping and encoding. Returns numpy arrays
/// via Python dicts for efficient batched neural network forward passes.
///
///     from mk_python import PyVecEnv
///     env = PyVecEnv(num_envs=16, base_seed=42)
///     batch = env.encode_batch()        # dict of numpy arrays
///     result = env.step_batch(actions)   # dict of numpy arrays
#[pyclass]
struct PyVecEnv {
    inner: VecEnv,
    numpy: NumpyFfi,
}

/// Convert raw native-endian bytes to a writable, C-contiguous NumPy ndarray.
///
/// WHY: `PyByteArray::new` + `np.frombuffer().reshape()` replaces per-element `PyList`
/// boxing with a single memcpy while returning writable C-contiguous views (avoiding
/// `torch.from_numpy` non-writable warnings) and staying compatible with Python `abi3`
/// without external crate dependencies.
fn bytes_to_numpy<'py>(
    py: Python<'py>,
    frombuffer: &Bound<'py, PyAny>,
    bytes: &[u8],
    dtype: &Bound<'py, PyAny>,
    shape: &[usize],
) -> PyResult<Py<PyAny>> {
    let buf = pyo3::types::PyByteArray::new(py, bytes);
    let arr = frombuffer.call1((buf, dtype))?;
    let shape_tuple = pyo3::types::PyTuple::new(py, shape)?;
    Ok(arr.call_method1("reshape", (shape_tuple,))?.unbind())
}

/// Helper: convert a flat `&[f32]` to a writable, C-contiguous `float32` NumPy array.
fn vec_f32_to_numpy<'py>(
    py: Python<'py>,
    numpy: &NumpyFfi,
    data: &[f32],
    shape: &[usize],
) -> PyResult<Py<PyAny>> {
    let bytes = if data.is_empty() {
        &[]
    } else {
        // SAFETY: `f32` has no padding bytes, `data` is non-empty and initialized for
        // `size_of_val(data)` contiguous bytes, and `u8` has alignment 1.
        unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data))
        }
    };
    bytes_to_numpy(
        py,
        numpy.frombuffer.bind(py),
        bytes,
        numpy.dtype_f32.bind(py),
        shape,
    )
}

/// Helper: convert a flat `&[i32]` to a writable, C-contiguous `int32` NumPy array.
fn vec_i32_to_numpy<'py>(
    py: Python<'py>,
    numpy: &NumpyFfi,
    data: &[i32],
    shape: &[usize],
) -> PyResult<Py<PyAny>> {
    let bytes = if data.is_empty() {
        &[]
    } else {
        // SAFETY: `i32` has no padding bytes, `data` is non-empty and initialized for
        // `size_of_val(data)` contiguous bytes, and `u8` has alignment 1.
        unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data))
        }
    };
    bytes_to_numpy(
        py,
        numpy.frombuffer.bind(py),
        bytes,
        numpy.dtype_i32.bind(py),
        shape,
    )
}

/// Helper: convert a `&[bool]` to a writable, C-contiguous `bool` NumPy array.
fn vec_bool_to_numpy<'py>(
    py: Python<'py>,
    numpy: &NumpyFfi,
    data: &[bool],
) -> PyResult<Py<PyAny>> {
    let bytes = if data.is_empty() {
        &[]
    } else {
        // SAFETY: Rust guarantees `bool` is 1 byte (`0x00` or `0x01`) with no padding,
        // matching NumPy's `bool` dtype (`|b1`); `data` is non-empty and initialized.
        unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(data))
        }
    };
    bytes_to_numpy(
        py,
        numpy.frombuffer.bind(py),
        bytes,
        numpy.dtype_bool.bind(py),
        &[data.len()],
    )
}

fn set_f32_array(
    py: Python<'_>,
    dict: &Bound<'_, pyo3::types::PyDict>,
    numpy: &NumpyFfi,
    key: &str,
    data: &[f32],
    shape: &[usize],
) -> PyResult<()> {
    dict.set_item(key, vec_f32_to_numpy(py, numpy, data, shape)?)
}

fn set_i32_array(
    py: Python<'_>,
    dict: &Bound<'_, pyo3::types::PyDict>,
    numpy: &NumpyFfi,
    key: &str,
    data: &[i32],
    shape: &[usize],
) -> PyResult<()> {
    dict.set_item(key, vec_i32_to_numpy(py, numpy, data, shape)?)
}

struct CommonBatchArrays<'a> {
    num_envs: usize,
    max_actions: usize,
    action_ids: &'a [i32],
    action_scalars: &'a [f32],
    action_counts: &'a [i32],
    action_target_offsets: &'a [i32],
    action_target_ids: &'a [i32],
    fames: &'a [i32],
}

fn set_common_action_and_fame_arrays(
    py: Python<'_>,
    dict: &Bound<'_, pyo3::types::PyDict>,
    numpy: &NumpyFfi,
    common: CommonBatchArrays<'_>,
) -> PyResult<()> {
    let n = common.num_envs;
    let total_actions = n * common.max_actions;
    set_i32_array(
        py,
        dict,
        numpy,
        "action_ids",
        common.action_ids,
        &[total_actions, mk_features::ACTION_ID_COUNT],
    )?;
    set_f32_array(
        py,
        dict,
        numpy,
        "action_scalars",
        common.action_scalars,
        &[total_actions, mk_features::ACTION_SCALAR_DIM],
    )?;
    set_i32_array(py, dict, numpy, "action_counts", common.action_counts, &[n])?;
    set_i32_array(
        py,
        dict,
        numpy,
        "action_target_offsets",
        common.action_target_offsets,
        &[n * (common.max_actions + 1)],
    )?;
    set_i32_array(
        py,
        dict,
        numpy,
        "action_target_ids",
        common.action_target_ids,
        &[common.action_target_ids.len()],
    )?;
    set_i32_array(py, dict, numpy, "fames", common.fames, &[n])?;
    dict.set_item("max_actions", common.max_actions)?;
    Ok(())
}

enum EncodedBatchOutput {
    V1(Box<mk_env::batch_output::BatchOutput>),
    V2(Box<BatchOutputV2>),
}

impl EncodedBatchOutput {
    fn into_py_dict(self, py: Python<'_>, numpy: &NumpyFfi) -> PyResult<Py<PyAny>> {
        match self {
            Self::V1(batch) => batch_output_to_python(py, numpy, &batch),
            Self::V2(batch) => batch_output_v2_to_python(py, numpy, &batch),
        }
    }
}

fn parse_encoder_version(raw: Option<&Bound<'_, PyAny>>) -> PyResult<EncoderVersion> {
    let Some(obj) = raw else {
        return Ok(EncoderVersion::V1);
    };
    if obj.is_instance_of::<pyo3::types::PyBool>() {
        return Err(PyValueError::new_err(format!(
            "Invalid encoder_version {obj}; expected 1 or 2"
        )));
    }
    match obj.extract::<i64>() {
        Ok(1) => Ok(EncoderVersion::V1),
        Ok(2) => Ok(EncoderVersion::V2),
        Ok(_) | Err(_) => Err(PyValueError::new_err(format!(
            "Invalid encoder_version {obj}; expected 1 or 2"
        ))),
    }
}

/// Convert a `BatchOutput` (live env, search batch, or bootstrap batch) to a Python dict
/// of writable, C-contiguous NumPy arrays.
fn batch_output_to_python(
    py: Python<'_>,
    numpy: &NumpyFfi,
    batch: &mk_env::batch_output::BatchOutput,
) -> PyResult<Py<PyAny>> {
    let dict = pyo3::types::PyDict::new(py);
    let n = batch.num_envs;
    let state_scalar_dim = batch
        .state_scalars
        .len()
        .checked_div(n)
        .unwrap_or(mk_features::STATE_SCALAR_DIM);

    set_f32_array(py, &dict, numpy, "state_scalars", &batch.state_scalars, &[n, state_scalar_dim])?;
    set_i32_array(py, &dict, numpy, "state_ids", &batch.state_ids, &[n, mk_features::STATE_ID_COUNT])?;
    for (key, ids, max_len) in [
        ("hand_card_ids", &batch.hand_card_ids, batch.max_hand),
        ("deck_card_ids", &batch.deck_card_ids, batch.max_deck),
        ("discard_card_ids", &batch.discard_card_ids, batch.max_discard),
        ("unit_ids", &batch.unit_ids, batch.max_units),
        ("combat_enemy_ids", &batch.combat_enemy_ids, batch.max_combat_enemies),
        ("skill_ids", &batch.skill_ids, batch.max_skills),
        ("visible_site_ids", &batch.visible_site_ids, batch.max_visible_sites),
        ("map_enemy_ids", &batch.map_enemy_ids, batch.max_map_enemies),
        ("revealed_hex_terrain_ids", &batch.revealed_hex_terrain_ids, batch.max_revealed_hexes),
    ] {
        set_i32_array(py, &dict, numpy, key, ids, &[n, max_len])?;
    }
    for (key, counts) in [
        ("hand_counts", &batch.hand_counts),
        ("deck_counts", &batch.deck_counts),
        ("discard_counts", &batch.discard_counts),
        ("unit_counts", &batch.unit_counts),
        ("combat_enemy_counts", &batch.combat_enemy_counts),
        ("skill_counts", &batch.skill_counts),
        ("visible_site_counts", &batch.visible_site_counts),
        ("map_enemy_counts", &batch.map_enemy_counts),
        ("revealed_hex_counts", &batch.revealed_hex_counts),
    ] {
        set_i32_array(py, &dict, numpy, key, counts, &[n])?;
    }
    for (key, scalars, max_len, dim) in [
        ("unit_scalars", &batch.unit_scalars, batch.max_units, mk_features::UNIT_SCALAR_DIM),
        ("combat_enemy_scalars", &batch.combat_enemy_scalars, batch.max_combat_enemies, mk_features::COMBAT_ENEMY_SCALAR_DIM),
        ("visible_site_scalars", &batch.visible_site_scalars, batch.max_visible_sites, mk_features::SITE_SCALAR_DIM),
        ("map_enemy_scalars", &batch.map_enemy_scalars, batch.max_map_enemies, mk_features::MAP_ENEMY_SCALAR_DIM),
        ("revealed_hex_scalars", &batch.revealed_hex_scalars, batch.max_revealed_hexes, mk_features::HEX_SCALAR_DIM),
    ] {
        set_f32_array(py, &dict, numpy, key, scalars, &[n * max_len, dim])?;
    }
    set_common_action_and_fame_arrays(
        py,
        &dict,
        numpy,
        CommonBatchArrays {
            num_envs: n,
            max_actions: batch.max_actions,
            action_ids: &batch.action_ids,
            action_scalars: &batch.action_scalars,
            action_counts: &batch.action_counts,
            action_target_offsets: &batch.action_target_offsets,
            action_target_ids: &batch.action_target_ids,
            fames: &batch.fames,
        },
    )?;
    Ok(dict.into_any().unbind())
}

/// Convert a `BatchOutputV2` (live env, search batch, or bootstrap batch) to a Python dict
/// of writable, C-contiguous NumPy arrays.
fn batch_output_v2_to_python(
    py: Python<'_>,
    numpy: &NumpyFfi,
    batch: &BatchOutputV2,
) -> PyResult<Py<PyAny>> {
    let dict = pyo3::types::PyDict::new(py);
    let n = batch.num_envs;
    let total_actions = n * batch.max_actions;

    set_f32_array(py, &dict, numpy, "state_scalars", &batch.state_scalars, &[n, mk_features::STATE_SCALAR_DIM_V2])?;
    set_i32_array(py, &dict, numpy, "state_ids", &batch.state_ids, &[n, mk_features::STATE_ID_COUNT_V2])?;
    set_i32_array(py, &dict, numpy, "entity_types", &batch.entity_types, &[n, batch.max_entities])?;
    set_i32_array(
        py,
        &dict,
        numpy,
        "entity_ids",
        &batch.entity_ids,
        &[n, batch.max_entities, mk_features::ENTITY_ID_COUNT_V2],
    )?;
    set_f32_array(
        py,
        &dict,
        numpy,
        "entity_scalars",
        &batch.entity_scalars,
        &[n, batch.max_entities, mk_features::ENTITY_SCALAR_DIM_V2],
    )?;
    set_i32_array(py, &dict, numpy, "entity_counts", &batch.entity_counts, &[n])?;
    set_i32_array(py, &dict, numpy, "pool_offsets", &batch.pool_offsets, &[n, mk_features::NUM_POOLS_V2 + 1])?;
    set_i32_array(
        py,
        &dict,
        numpy,
        "action_target_entity_idx",
        &batch.action_target_entity_idx,
        &[total_actions],
    )?;
    set_i32_array(
        py,
        &dict,
        numpy,
        "action_secondary_entity_idx",
        &batch.action_secondary_entity_idx,
        &[total_actions],
    )?;
    set_i32_array(
        py,
        &dict,
        numpy,
        "action_target_entity_offsets",
        &batch.action_target_entity_offsets,
        &[n * (batch.max_actions + 1)],
    )?;
    set_i32_array(
        py,
        &dict,
        numpy,
        "action_target_entity_indices",
        &batch.action_target_entity_indices,
        &[batch.action_target_entity_indices.len()],
    )?;
    dict.set_item("max_entities", batch.max_entities)?;
    set_common_action_and_fame_arrays(
        py,
        &dict,
        numpy,
        CommonBatchArrays {
            num_envs: n,
            max_actions: batch.max_actions,
            action_ids: &batch.action_ids,
            action_scalars: &batch.action_scalars,
            action_counts: &batch.action_counts,
            action_target_offsets: &batch.action_target_offsets,
            action_target_ids: &batch.action_target_ids,
            fames: &batch.fames,
        },
    )?;
    Ok(dict.into_any().unbind())
}

impl PyVecEnv {
    fn detach_and_encode_batch<E>(
        &self,
        py: Python<'_>,
        encode_v1: impl FnOnce() -> Result<mk_env::batch_output::BatchOutput, E> + Send,
        encode_v2: impl FnOnce() -> Result<BatchOutputV2, E> + Send,
    ) -> PyResult<Py<PyAny>>
    where
        E: std::fmt::Display + Send,
    {
        let batch = py
            .detach(|| match self.inner.encoder_version() {
                EncoderVersion::V1 => encode_v1().map(|b| EncodedBatchOutput::V1(Box::new(b))),
                EncoderVersion::V2 => encode_v2().map(|b| EncodedBatchOutput::V2(Box::new(b))),
            })
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        batch.into_py_dict(py, &self.numpy)
    }
}

#[pymethods]
impl PyVecEnv {
    /// Create a vectorized environment.
    ///
    /// Args:
    ///     num_envs: Number of parallel environments.
    ///     base_seed: Starting seed (incremented per env).
    ///     hero: Hero name or "random" (case-insensitive, deterministically rotates all 7 heroes).
    ///     max_steps: Max steps per episode before truncation.
    ///     scenario: Optional JSON string for TrainingScenario.
    ///         None or "full_game" → FullGame (default).
    ///         Otherwise parsed as JSON, e.g. '{"type":"CombatDrill","enemy_tokens":["diggers_1"],"is_fortified":false}'.
    ///     combat_oracle: Auto-resolve combat via search oracle.
    ///     commerce_oracle: Auto-resolve commerce via search oracle.
    ///     early_term_fame_step: Terminate early if fame == 0 after this many steps (0 = disabled).
    ///     scenario_id: Solo scenario ID (default "first_reconnaissance").
    ///     enabled_expansions: Optional list of expansion names to merge on top of scenario defaults.
    ///     encoder_version: Feature encoder version (1 or 2, default 1).
    #[new]
    #[pyo3(signature = (
        num_envs=16,
        base_seed=42,
        hero="arythea",
        max_steps=2000,
        scenario=None,
        combat_oracle=false,
        commerce_oracle=false,
        early_term_fame_step=0,
        scenario_id=SCENARIO_FIRST_RECONNAISSANCE,
        enabled_expansions=None,
        encoder_version=None,
    ))]
    // PyO3 requires individual parameters for Python constructor kwargs
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        num_envs: usize,
        base_seed: u32,
        hero: &str,
        max_steps: u64,
        scenario: Option<&str>,
        combat_oracle: bool,
        commerce_oracle: bool,
        early_term_fame_step: u64,
        scenario_id: &str,
        enabled_expansions: Option<Vec<String>>,
        encoder_version: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let hero_selection = parse_hero_selection(hero)?;
        let training_scenario = parse_scenario(scenario)?;
        let expansions = parse_expansions(enabled_expansions)?;
        let encoder_version = parse_encoder_version(encoder_version)?;
        let config = mk_env::VecEnvConfig {
            num_envs,
            base_seed,
            hero_selection,
            max_steps,
            scenario_id: scenario_id.to_string(),
            enabled_expansions: expansions,
            scenario: training_scenario,
            combat_oracle,
            commerce_oracle,
            early_term_fame_step,
            encoder_version,
        };
        let numpy = NumpyFfi::import(py)?;
        let inner = py
            .detach(|| VecEnv::try_new(config))
            .map_err(PyValueError::new_err)?;
        Ok(Self { inner, numpy })
    }

    fn num_envs(&self) -> usize {
        self.inner.num_envs()
    }

    fn encoder_version(&self) -> u8 {
        match self.inner.encoder_version() {
            EncoderVersion::V1 => 1,
            EncoderVersion::V2 => 2,
        }
    }

    fn seeds(&self) -> Vec<u32> {
        self.inner.seeds()
    }

    /// Active snake_case hero names for each environment, parallel to `seeds()`.
    fn heroes(&self) -> Vec<String> {
        self.inner
            .heroes()
            .into_iter()
            .map(hero_to_snake_case)
            .collect()
    }

    /// Clone real environments into independently owned hypothetical roots.
    ///
    /// Warning: roots contain the true RNG, deck order, and token piles. Search is
    /// omniscient until a future determinization/masking hook is implemented.
    fn fork_roots(&mut self, py: Python<'_>, env_indices: Vec<usize>) -> PyResult<Vec<u64>> {
        py.detach(|| self.inner.fork_roots(&env_indices))
            .map(|handles| handles.into_iter().map(SearchHandle::as_u64).collect())
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Step hypothetical parents and return new child handles. Parents remain unchanged.
    /// `combat_mode` is "full_oracle", "cheap", or "cheap:<node_limit>". Cheap mode
    /// resolves combat greedily; its node limit must be within the exported hard cap.
    fn step_search_batch(
        &mut self,
        py: Python<'_>,
        handles: Vec<u64>,
        action_indices: Vec<usize>,
        combat_mode: &str,
    ) -> PyResult<Vec<u64>> {
        let combat_mode = combat_mode.parse::<SearchCombatMode>()
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let handles: Vec<SearchHandle> = handles.into_iter()
            .map(SearchHandle::from_u64)
            .collect();
        py.detach(|| self.inner.step_search_batch(&handles, &action_indices, combat_mode))
            .map(|children| children.into_iter().map(SearchHandle::as_u64).collect())
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Encode hypothetical states with the same schema as `encode_batch()`.
    fn encode_search_batch(
        &self,
        py: Python<'_>,
        handles: Vec<u64>,
    ) -> PyResult<Py<PyAny>> {
        let handles: Vec<SearchHandle> = handles.into_iter()
            .map(SearchHandle::from_u64)
            .collect();
        self.detach_and_encode_batch(
            py,
            || self.inner.encode_search_batch(&handles),
            || self.inner.encode_search_batch_v2(&handles),
        )
    }

    /// Explicitly release hypothetical states. Cleanup is idempotent.
    fn drop_search_states(&mut self, handles: Vec<u64>) -> usize {
        let handles: Vec<SearchHandle> = handles.into_iter()
            .map(SearchHandle::from_u64)
            .collect();
        self.inner.drop_search_states(&handles)
    }

    fn search_state_count(&self) -> usize {
        self.inner.search_state_count()
    }

    /// Encode all envs into a dict of numpy arrays.
    fn encode_batch(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        self.detach_and_encode_batch(
            py,
            || Ok::<_, std::convert::Infallible>(self.inner.encode_batch()),
            || Ok::<_, std::convert::Infallible>(self.inner.encode_batch_v2()),
        )
    }

    /// Step all envs with the given action indices.
    ///
    /// Args:
    ///     actions: numpy array or list of i32 action indices, one per env.
    ///
    /// Returns outcomes, distinct termination causes, and pre-reset bootstrap
    /// observations for artificial truncations, plus per-step reward signals.
    ///
    /// Pass `include_eval_stats=False` during RL rollouts to skip exporting ~15
    /// evaluation-only snapshot arrays (and defer `achievement_categories` to
    /// steps where at least one environment terminates).
    #[pyo3(signature = (actions, include_eval_stats = true))]
    fn step_batch(
        &mut self,
        py: Python<'_>,
        actions: Vec<i32>,
        include_eval_stats: bool,
    ) -> PyResult<Py<PyAny>> {
        if actions.len() != self.inner.num_envs() {
            return Err(PyValueError::new_err(format!(
                "actions length {} does not match num_envs {}",
                actions.len(),
                self.inner.num_envs()
            )));
        }
        let result = py.detach(|| self.inner.step_batch(&actions));
        let numpy = &self.numpy;
        let dict = pyo3::types::PyDict::new(py);
        let n = result.fame_deltas.len();
        let any_done = result.dones.iter().any(|&d| d);

        dict.set_item("fame_deltas", vec_i32_to_numpy(py, numpy, &result.fame_deltas, &[n])?)?;
        dict.set_item("dones", vec_bool_to_numpy(py, numpy, &result.dones)?)?;
        dict.set_item("fames", vec_i32_to_numpy(py, numpy, &result.fames, &[n])?)?;
        dict.set_item("panicked", vec_bool_to_numpy(py, numpy, &result.panicked)?)?;
        dict.set_item("truncated", vec_bool_to_numpy(py, numpy, &result.truncated)?)?;
        dict.set_item("termination_causes", vec_i32_to_numpy(py, numpy, &result.termination_causes, &[n])?)?;
        dict.set_item(
            "bootstrap_indices",
            vec_i32_to_numpy(
                py,
                numpy,
                &result.bootstrap_indices,
                &[result.bootstrap_indices.len()],
            )?,
        )?;
        let bootstrap_obj = match (&result.bootstrap_batch, &result.bootstrap_batch_v2) {
            (Some(batch), _) => batch_output_to_python(py, numpy, batch)?,
            (_, Some(batch)) => batch_output_v2_to_python(py, numpy, batch)?,
            (None, None) => py.None(),
        };
        dict.set_item("bootstrap_batch", bootstrap_obj)?;
        dict.set_item("scenario_end_triggered", vec_bool_to_numpy(py, numpy, &result.scenario_end_triggered)?)?;
        dict.set_item("new_hexes", vec_i32_to_numpy(py, numpy, &result.new_hexes, &[n])?)?;
        dict.set_item("wound_deltas", vec_i32_to_numpy(py, numpy, &result.wound_deltas, &[n])?)?;
        dict.set_item("non_wound_hand_sizes", vec_i32_to_numpy(py, numpy, &result.non_wound_hand_sizes, &[n])?)?;
        dict.set_item("new_tiles", vec_i32_to_numpy(py, numpy, &result.new_tiles, &[n])?)?;
        dict.set_item("wasted_move_points", vec_i32_to_numpy(py, numpy, &result.wasted_move_points, &[n])?)?;
        dict.set_item("backtrack_moves", vec_i32_to_numpy(py, numpy, &result.backtrack_moves, &[n])?)?;
        dict.set_item("wound_counts", vec_i32_to_numpy(py, numpy, &result.wound_counts, &[n])?)?;
        dict.set_item("total_card_counts", vec_i32_to_numpy(py, numpy, &result.total_card_counts, &[n])?)?;
        dict.set_item("in_combat", vec_bool_to_numpy(py, numpy, &result.in_combat)?)?;
        dict.set_item("rested_turns", vec_i32_to_numpy(py, numpy, &result.rested_turns, &[n])?)?;
        dict.set_item("achievement_deltas", vec_i32_to_numpy(py, numpy, &result.achievement_deltas, &[n])?)?;
        dict.set_item("game_scores", vec_i32_to_numpy(py, numpy, &result.game_scores, &[n])?)?;
        if include_eval_stats || any_done {
            // Flatten [i32; 6] per env into a contiguous Vec<i32> for (N, 6) numpy array
            let ach_flat: Vec<i32> = result
                .achievement_categories
                .iter()
                .flat_map(|a| a.iter().copied())
                .collect();
            dict.set_item(
                "achievement_categories",
                vec_i32_to_numpy(py, numpy, &ach_flat, &[n, 6])?,
            )?;
        } else {
            dict.set_item("achievement_categories", py.None())?;
        }
        dict.set_item("applied_actions", vec_i32_to_numpy(py, numpy, &result.applied_actions, &[n])?)?;

        // Turn boundary, objective, and live-score signals
        dict.set_item("is_turn_boundary", vec_bool_to_numpy(py, numpy, &result.is_turn_boundary)?)?;
        dict.set_item("cities_conquered", vec_i32_to_numpy(py, numpy, &result.cities_conquered, &[n])?)?;
        dict.set_item("objective_score_deltas", vec_i32_to_numpy(py, numpy, &result.objective_score_deltas, &[n])?)?;
        dict.set_item("game_score_deltas", vec_i32_to_numpy(py, numpy, &result.game_score_deltas, &[n])?)?;

        if include_eval_stats {
            // Evaluation terminal/resource snapshot signals, captured before auto-reset.
            dict.set_item("player_levels", vec_i32_to_numpy(py, numpy, &result.player_levels, &[n])?)?;
            dict.set_item("reputations", vec_i32_to_numpy(py, numpy, &result.reputations, &[n])?)?;
            dict.set_item("rounds", vec_i32_to_numpy(py, numpy, &result.rounds, &[n])?)?;
            dict.set_item("hand_sizes", vec_i32_to_numpy(py, numpy, &result.hand_sizes, &[n])?)?;
            dict.set_item("deck_sizes", vec_i32_to_numpy(py, numpy, &result.deck_sizes, &[n])?)?;
            dict.set_item("discard_sizes", vec_i32_to_numpy(py, numpy, &result.discard_sizes, &[n])?)?;
            let crystals_flat: Vec<i32> = result
                .crystal_counts
                .iter()
                .flat_map(|counts| counts.iter().copied())
                .collect();
            dict.set_item("crystal_counts", vec_i32_to_numpy(py, numpy, &crystals_flat, &[n, 4])?)?;
            dict.set_item("unit_counts", vec_i32_to_numpy(py, numpy, &result.unit_counts, &[n])?)?;
            dict.set_item("ready_unit_counts", vec_i32_to_numpy(py, numpy, &result.ready_unit_counts, &[n])?)?;
            dict.set_item("wounded_unit_counts", vec_i32_to_numpy(py, numpy, &result.wounded_unit_counts, &[n])?)?;
            dict.set_item("skill_counts", vec_i32_to_numpy(py, numpy, &result.skill_counts, &[n])?)?;
            dict.set_item("spell_counts", vec_i32_to_numpy(py, numpy, &result.spell_counts, &[n])?)?;
            dict.set_item("advanced_action_counts", vec_i32_to_numpy(py, numpy, &result.advanced_action_counts, &[n])?)?;
            dict.set_item("artifact_counts", vec_i32_to_numpy(py, numpy, &result.artifact_counts, &[n])?)?;
            dict.set_item("total_rounds", vec_i32_to_numpy(py, numpy, &result.total_rounds, &[n])?)?;
        }

        Ok(dict.into_any().unbind())
    }

    fn __repr__(&self) -> String {
        format!("PyVecEnv(num_envs={})", self.inner.num_envs())
    }
}

// =============================================================================
// Module registration
// =============================================================================

/// Return a dict of vocab name → size for all 9 vocabularies.
///
/// Used by Python tests to verify vocab sync without hardcoding sizes.
#[pyfunction]
fn get_vocab_sizes() -> BTreeMap<String, usize> {
    use mk_features::vocab::*;
    [
        (CARD_VOCAB_NAME, CARD_VOCAB.size()),
        (UNIT_VOCAB_NAME, UNIT_VOCAB.size()),
        (ENEMY_VOCAB_NAME, ENEMY_VOCAB.size()),
        (ACTION_TYPE_VOCAB_NAME, ACTION_TYPE_VOCAB.size()),
        (MODE_VOCAB_NAME, MODE_VOCAB.size()),
        (SOURCE_VOCAB_NAME, SOURCE_VOCAB.size()),
        (SITE_VOCAB_NAME, SITE_VOCAB.size()),
        (TERRAIN_VOCAB_NAME, TERRAIN_VOCAB.size()),
        (SKILL_VOCAB_NAME, SKILL_VOCAB.size()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

/// Return the ordered values for all vocabularies, keyed by vocabulary name.
/// Each vector is in encoded index order, with `<UNK>` implicitly at index 0.
#[pyfunction]
fn get_vocabularies() -> BTreeMap<String, Vec<String>> {
    use mk_features::vocab::*;
    [
        (CARD_VOCAB_NAME, CARD_VOCAB.values()),
        (UNIT_VOCAB_NAME, UNIT_VOCAB.values()),
        (ENEMY_VOCAB_NAME, ENEMY_VOCAB.values()),
        (ACTION_TYPE_VOCAB_NAME, ACTION_TYPE_VOCAB.values()),
        (MODE_VOCAB_NAME, MODE_VOCAB.values()),
        (SOURCE_VOCAB_NAME, SOURCE_VOCAB.values()),
        (SITE_VOCAB_NAME, SITE_VOCAB.values()),
        (TERRAIN_VOCAB_NAME, TERRAIN_VOCAB.values()),
        (SKILL_VOCAB_NAME, SKILL_VOCAB.values()),
    ]
    .into_iter()
    .map(|(name, values)| {
        (
            name.to_string(),
            values.iter().map(|value| (*value).to_string()).collect(),
        )
    })
    .collect()
}

/// Return feature scalar dimensions keyed by the feature pool name.
#[pyfunction]
fn get_feature_dimensions() -> BTreeMap<String, usize> {
    [
        ("state", mk_features::STATE_SCALAR_DIM),
        ("action", mk_features::ACTION_SCALAR_DIM),
        ("unit", mk_features::UNIT_SCALAR_DIM),
        ("combat_enemy", mk_features::COMBAT_ENEMY_SCALAR_DIM),
        ("site", mk_features::SITE_SCALAR_DIM),
        ("map_enemy", mk_features::MAP_ENEMY_SCALAR_DIM),
        ("hex", mk_features::HEX_SCALAR_DIM),
    ]
    .into_iter()
    .map(|(name, dimension)| (name.to_string(), dimension))
    .collect()
}

/// Return v2 feature schema dimensions and version metadata.
#[pyfunction]
fn get_feature_dimensions_v2() -> BTreeMap<String, usize> {
    [
        ("action_id_count", mk_features::ACTION_ID_COUNT),
        ("action_scalar_dim", mk_features::ACTION_SCALAR_DIM),
        ("encoding_version", mk_features::FEATURE_ENCODING_VERSION_V2 as usize),
        ("entity_id_count", mk_features::ENTITY_ID_COUNT_V2),
        ("entity_scalar_dim", mk_features::ENTITY_SCALAR_DIM_V2),
        ("num_entity_types", mk_features::NUM_ENTITY_TYPES_V2),
        ("num_pools", mk_features::NUM_POOLS_V2),
        ("state_id_count", mk_features::STATE_ID_COUNT_V2),
        ("state_scalar_dim", mk_features::STATE_SCALAR_DIM_V2),
        ("vocabulary_version", mk_features::FEATURE_VOCABULARY_VERSION as usize),
    ]
    .into_iter()
    .map(|(name, dimension)| (name.to_string(), dimension))
    .collect()
}

#[pymodule]
fn mk_python(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", "0.1.0")?;
    m.add("FEATURE_ENCODING_VERSION", mk_features::FEATURE_ENCODING_VERSION)?;
    m.add("FEATURE_ENCODING_VERSION_V2", mk_features::FEATURE_ENCODING_VERSION_V2)?;
    m.add("FEATURE_VOCABULARY_VERSION", mk_features::FEATURE_VOCABULARY_VERSION)?;
    m.add("SEARCH_COMBAT_MODE_FULL_ORACLE", mk_env::SEARCH_COMBAT_MODE_FULL_ORACLE)?;
    m.add("SEARCH_COMBAT_MODE_CHEAP", mk_env::SEARCH_COMBAT_MODE_CHEAP)?;
    m.add("TERMINATION_CAUSE_ONGOING", mk_env::TERMINATION_CAUSE_ONGOING)?;
    m.add("TERMINATION_CAUSE_NATURAL_END", mk_env::TERMINATION_CAUSE_NATURAL_END)?;
    m.add("TERMINATION_CAUSE_EARLY_ZERO_FAME", mk_env::TERMINATION_CAUSE_EARLY_ZERO_FAME)?;
    m.add("TERMINATION_CAUSE_HARD_LIMIT", mk_env::TERMINATION_CAUSE_HARD_LIMIT)?;
    m.add("TERMINATION_CAUSE_ENGINE_FAILURE", mk_env::TERMINATION_CAUSE_ENGINE_FAILURE)?;
    m.add(
        "SEARCH_COMBAT_CHEAP_DEFAULT_NODE_LIMIT",
        mk_env::SEARCH_COMBAT_CHEAP_DEFAULT_NODE_LIMIT,
    )?;
    m.add(
        "SEARCH_COMBAT_CHEAP_MAX_NODE_LIMIT",
        mk_env::SEARCH_COMBAT_CHEAP_MAX_NODE_LIMIT,
    )?;
    m.add_class::<GameEngine>()?;
    m.add_class::<PyEncodedStep>()?;
    m.add_class::<PyEncodedStepV2>()?;
    m.add_class::<PyVecEnv>()?;
    m.add_function(wrap_pyfunction!(get_vocab_sizes, m)?)?;
    m.add_function(wrap_pyfunction!(get_vocabularies, m)?)?;
    m.add_function(wrap_pyfunction!(get_feature_dimensions, m)?)?;
    m.add_function(wrap_pyfunction!(get_feature_dimensions_v2, m)?)?;
    Ok(())
}
