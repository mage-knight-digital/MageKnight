//! Exhaustive combat tree search with transposition table.
//!
//! Given a `GameState` in combat, finds the optimal sequence of actions
//! by exhaustive DFS with three key optimizations:
//!
//! 1. **Transposition table** — hashes combat-relevant state to skip
//!    permutation-equivalent orderings (e.g., playing card A then B vs B then A).
//! 2. **Upper-bound pruning** — computes max achievable fame given remaining
//!    attack potential, prunes branches that can't beat the current best.
//! 3. **Greedy seeding** — runs fast heuristic rollouts first to establish
//!    a good initial lower bound, making pruning effective from the start.
//!
//! # Usage
//!
//! ```ignore
//! use mk_engine::combat_search::{search_combat, CombatSearchConfig};
//!
//! let result = search_combat(&state, &CombatSearchConfig::default());
//! println!("Optimal score: {}, actions: {}", result.score, result.actions.len());
//! ```

use std::collections::HashSet;
use std::fmt;
use std::hash::{Hash, Hasher};

#[cfg(test)]
use mk_data::cards::CARD_STOUT_RESOLVE;
use mk_data::cards::CARD_WOUND;
use mk_types::enums::{CombatPhase, CombatType, Element, ResistanceElement, SidewaysAs};
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::state::{CombatEnemy, CombatEnemyOrigin, ElementalValues, GameState};

use crate::action_pipeline::{apply_legal_action, ApplyResult};
use crate::legal_actions::enumerate_legal_actions;
#[cfg(test)]
use crate::state_key::build_combat_transposition_key;
pub use crate::state_key::{
    combat_transposition_key, combat_transposition_key_with_root, CombatTranspositionKey,
};
use crate::undo::UndoStack;

// =============================================================================
// Public API
// =============================================================================

/// Configuration for the combat search.
pub struct CombatSearchConfig {
    /// Maximum number of nodes to visit before stopping.
    pub node_limit: u64,
    /// Number of greedy rollouts to seed the search with a lower bound.
    pub seed_rollouts: u32,
    /// Eval weights for the combat score function.
    pub eval_weights: CombatEvalWeights,
}

/// Default work cap for the beam-width-one combat resolver.
pub const DEFAULT_GREEDY_COMBAT_NODE_LIMIT: u64 = 1_000;
/// Absolute safety ceiling for cheap combat resolution.
pub const MAX_GREEDY_COMBAT_NODE_LIMIT: u64 = 2_000;
/// Per-action cap for the narrow Block/Assign Damage macro evaluation.
const GREEDY_BLOCK_MACRO_NODE_LIMIT: u64 = 16;
/// Aggregate macro cap per real greedy decision.
const GREEDY_BLOCK_MACRO_DECISION_NODE_LIMIT: u64 = 192;
/// A block macro may combine at most two elective block-producing actions.
const GREEDY_BLOCK_MACRO_MAX_CONTRIBUTIONS: u8 = 2;
/// Defensive depth cap for mandatory choices and damage assignment chains.
const GREEDY_BLOCK_MACRO_MAX_DEPTH: u8 = 16;

/// Configuration for cheap, non-recursive combat resolution.
#[derive(Debug, Clone, Copy)]
pub struct GreedyCombatConfig {
    /// Maximum immediate child states that may be evaluated.
    pub node_limit: u64,
    /// Eval weights shared with the production Oracle.
    pub eval_weights: CombatEvalWeights,
}

impl Default for GreedyCombatConfig {
    fn default() -> Self {
        Self {
            node_limit: DEFAULT_GREEDY_COMBAT_NODE_LIMIT,
            eval_weights: CombatEvalWeights::default(),
        }
    }
}

/// Loud failure modes for cheap combat resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GreedyCombatError {
    NotInCombat,
    InvalidNodeLimit { requested: u64, maximum: u64 },
    NodeBudgetExceeded { limit: u64, actions_applied: usize },
    NoLegalActions { phase: CombatPhase },
    UnknownEnemy { enemy_id: String },
    ActionFailed { action: String, message: String },
    StateHashFailed { message: String },
    RepeatedState { state_hash: u64 },
}

impl fmt::Display for GreedyCombatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInCombat => write!(f, "greedy combat resolver requires an active combat"),
            Self::InvalidNodeLimit { requested, maximum } => write!(
                f,
                "greedy combat node limit {requested} is invalid; expected 1..={maximum}"
            ),
            Self::NodeBudgetExceeded { limit, actions_applied } => write!(
                f,
                "greedy combat exhausted its {limit}-node budget after applying {actions_applied} actions"
            ),
            Self::NoLegalActions { phase } => write!(
                f,
                "greedy combat reached {phase:?} with no legal actions before combat resolved"
            ),
            Self::UnknownEnemy { enemy_id } => {
                write!(f, "greedy combat cannot score unknown enemy {enemy_id:?}")
            }
            Self::ActionFailed { action, message } => {
                write!(f, "greedy combat failed to apply {action}: {message}")
            }
            Self::StateHashFailed { message } => {
                write!(f, "greedy combat could not hash its state: {message}")
            }
            Self::RepeatedState { state_hash } => write!(
                f,
                "greedy combat selected an action that repeated state hash {state_hash}"
            ),
        }
    }
}

impl std::error::Error for GreedyCombatError {}

/// Tunable weights for the combat evaluation function.
///
/// The oracle maximizes: fame × fame_weight - wounds × wound_weight
///   + cards_remaining × cards_remaining_weight - crystals × crystal_weight
///   - units_wounded × unit_wounded_weight - knocked_out_penalty (if KO'd)
#[derive(Debug, Clone, Copy)]
pub struct CombatEvalWeights {
    pub fame: f64,
    pub wound: f64,
    pub cards_remaining: f64,
    pub crystal_spent: f64,
    pub unit_wounded: f64,
    pub knocked_out_penalty: f64,
}

impl Default for CombatEvalWeights {
    fn default() -> Self {
        Self {
            fame: 100.0,
            wound: 80.0,
            cards_remaining: 15.0,
            crystal_spent: 25.0,
            unit_wounded: 40.0,
            knocked_out_penalty: 500.0,
        }
    }
}

impl Default for CombatSearchConfig {
    fn default() -> Self {
        Self {
            node_limit: 10_000_000,
            seed_rollouts: 1000,
            eval_weights: CombatEvalWeights::default(),
        }
    }
}

/// Result of the combat search.
#[derive(Debug, Clone)]
pub struct CombatSearchResult {
    /// Composite score (higher = better).
    pub score: f64,
    /// Fame gained during combat.
    pub fame_gained: u32,
    /// Wounds taken during combat.
    pub wounds_taken: u32,
    /// Non-wound cards remaining in hand after combat.
    pub cards_remaining: usize,
    /// Crystals spent during combat.
    pub crystals_spent: i32,
    /// Units newly wounded during combat.
    pub units_newly_wounded: i32,
    /// Whether the player would be knocked out.
    pub knocked_out: bool,
    /// Optimal action sequence from the search.
    pub actions: Vec<LegalAction>,
    /// Number of nodes visited during the search.
    pub nodes_visited: u64,
    /// Number of nodes pruned by upper-bound.
    pub nodes_pruned: u64,
    /// Number of transposition hits (permutation duplicates skipped).
    pub transpositions: u64,
    /// Number of transposition keys retained in the bounded table.
    pub retained_transpositions: usize,
    /// Whether the transposition table reached its entry capacity during search.
    pub transposition_table_capped: bool,
    /// Whether the search exhausted the full tree (vs hitting node limit).
    pub complete: bool,
}

/// Search for the optimal combat play from the current state.
///
/// The state must be in combat (`state.combat.is_some()`).
/// Returns the best action sequence found within the node budget.
pub fn search_combat(state: &GameState, config: &CombatSearchConfig) -> CombatSearchResult {
    search_combat_impl(state, config, true, true, None)
}

/// Additional DFS measurements used by the combat-search benchmark.
#[derive(Debug, Default)]
pub struct CombatSearchBenchmark {
    pub seed_score: Option<f64>,
    pub seed_time: std::time::Duration,
    pub dfs_time: std::time::Duration,
    pub leaves: u64,
    pub branching_sum: u64,
    pub non_leaf_count: u64,
}

/// Run the same search as `search_combat` while collecting benchmark measurements.
pub fn benchmark_combat_search(
    state: &GameState,
    config: &CombatSearchConfig,
) -> (CombatSearchResult, CombatSearchBenchmark) {
    let mut benchmark = CombatSearchBenchmark::default();
    let result = search_combat_impl(state, config, true, true, Some(&mut benchmark));
    (result, benchmark)
}

#[cfg(test)]
fn search_combat_unpruned_reference(
    state: &GameState,
    config: &CombatSearchConfig,
) -> CombatSearchResult {
    search_combat_impl(state, config, false, false, None)
}

struct DfsContext<'a> {
    root: &'a GameState,
    node_limit: u64,
    pre: &'a PreCombatSnapshot,
    weights: &'a CombatEvalWeights,
}

fn search_combat_impl(
    state: &GameState,
    config: &CombatSearchConfig,
    use_transpositions: bool,
    use_upper_bound: bool,
    mut benchmark: Option<&mut CombatSearchBenchmark>,
) -> CombatSearchResult {
    let pre = PreCombatSnapshot::from_state(state);
    let action_set = enumerate_legal_actions(state, 0);

    let total_possible_fame: u32 = state
        .combat
        .as_ref()
        .map(|c| {
            c.enemies
                .iter()
                .map(|e| {
                    crate::combat_resolution::enemy_definition(e)
                        .map(|d| {
                            crate::combat::combat_enemy_defeat_fame(
                                e,
                                d,
                                &state.scenario_config,
                                c.fame_multiplier,
                            )
                        })
                        .unwrap_or(0)
                })
                .sum()
        })
        .unwrap_or(0);

    let mut stats = DfsStats::new(
        total_possible_fame,
        use_transpositions,
        use_upper_bound,
        DEFAULT_MAX_TRANSPOSITION_ENTRIES,
    );

    let weights = &config.eval_weights;

    let seed_start = benchmark.as_ref().map(|_| std::time::Instant::now());
    // Seed with greedy rollouts.
    if config.seed_rollouts > 0 {
        if let Some((seed_score, seed_path)) =
            greedy_seed(state, &action_set, &pre, config.seed_rollouts, weights)
        {
            stats.best_score = Some(seed_score);
            stats.best_path = seed_path;
        }
    }

    if let Some(metrics) = benchmark.as_deref_mut() {
        metrics.seed_score = stats.best_score.map(|score| score.total);
        metrics.seed_time = seed_start.expect("benchmark start time").elapsed();
    }
    let dfs_start = benchmark.as_ref().map(|_| std::time::Instant::now());
    // Run exhaustive DFS.
    let ctx = DfsContext {
        root: state,
        node_limit: config.node_limit,
        pre: &pre,
        weights,
    };
    let mut path = Vec::new();
    dfs(state, &action_set, &ctx, &mut stats, &mut path);

    if let Some(metrics) = benchmark {
        metrics.dfs_time = dfs_start.expect("benchmark start time").elapsed();
        metrics.leaves = stats.leaves;
        metrics.branching_sum = stats.branching_sum;
        metrics.non_leaf_count = stats.non_leaf_count;
    }
    let complete = stats.nodes_visited < config.node_limit;

    match stats.best_score {
        Some(score) => CombatSearchResult {
            score: score.total,
            fame_gained: score.fame_gained,
            wounds_taken: score.wounds_taken,
            cards_remaining: score.cards_remaining,
            crystals_spent: score.crystals_spent,
            units_newly_wounded: score.units_newly_wounded,
            knocked_out: score.knocked_out,
            actions: stats.best_path,
            nodes_visited: stats.nodes_visited,
            nodes_pruned: stats.nodes_pruned,
            transpositions: stats.transpositions,
            retained_transpositions: stats.seen.len(),
            transposition_table_capped: stats.seen.reached_capacity(),
            complete,
        },
        None => CombatSearchResult {
            score: f64::NEG_INFINITY,
            fame_gained: 0,
            wounds_taken: 0,
            cards_remaining: 0,
            crystals_spent: 0,
            units_newly_wounded: 0,
            knocked_out: false,
            actions: Vec::new(),
            nodes_visited: stats.nodes_visited,
            nodes_pruned: stats.nodes_pruned,
            transpositions: stats.transpositions,
            retained_transpositions: stats.seen.len(),
            transposition_table_capped: stats.seen.reached_capacity(),
            complete,
        },
    }
}

/// Resolve combat with a deterministic beam-width-one policy.
///
/// At each decision, every immediate legal child is evaluated once. Block-phase
/// children receive a tiny, fixed-width macro evaluation through damage assignment
/// so two contributions can complete a block. Every speculative child counts
/// against `GreedyCombatConfig::node_limit`; the resolver remains strictly bounded.
/// Terminal values use the exact Oracle objective, while non-terminal values add
/// phase-local projections using the same fame and wound weights.
///
/// # Known systematic bias (MCTS safety requirement)
///
/// This deterministic approximation does **not** have zero-mean error. The broad
/// 40-fixture Oracle diagnostic found a positive mean signed error (Oracle minus
/// greedy), with the resolver specifically undervaluing multi-action and multi-phase
/// synergies such as preserving a card for a later phase and combining several card
/// or unit contributions before a block becomes valuable. Repeating an MCTS rollout
/// cannot average away this deterministic error; uncorrected leaf values will bias
/// tree search against long-horizon combat lines.
///
/// MCTS results that traverse this resolver must not be treated as trustworthy until
/// they include mitigation such as occasional full-Oracle calibration or a validated
/// leaf-value correction. Calibration work is tracked by
/// <https://github.com/mage-knight-digital/MageKnight/issues/1123>.
pub fn search_combat_greedy(
    state: &GameState,
    config: &GreedyCombatConfig,
) -> Result<CombatSearchResult, GreedyCombatError> {
    if state.combat.is_none() {
        return Err(GreedyCombatError::NotInCombat);
    }
    if config.node_limit == 0 || config.node_limit > MAX_GREEDY_COMBAT_NODE_LIMIT {
        return Err(GreedyCombatError::InvalidNodeLimit {
            requested: config.node_limit,
            maximum: MAX_GREEDY_COMBAT_NODE_LIMIT,
        });
    }

    let pre = PreCombatSnapshot::from_state(state);
    let mut current_state = state.clone();
    let mut current_actions = enumerate_legal_actions(&current_state, 0);
    let mut path = Vec::new();
    let mut nodes_visited = 0u64;
    let mut seen = HashSet::new();
    seen.insert(combat_resolution_cache_hash(&current_state)?);

    while current_state.combat.is_some() && !current_state.game_ended {
        if current_actions.actions.is_empty() {
            let phase = current_state.combat.as_ref().unwrap().phase;
            return Err(GreedyCombatError::NoLegalActions { phase });
        }

        let remaining = config.node_limit.saturating_sub(nodes_visited);
        if current_actions.actions.len() as u64 > remaining {
            return Err(GreedyCombatError::NodeBudgetExceeded {
                limit: config.node_limit,
                actions_applied: path.len(),
            });
        }

        let mut best: Option<(f64, u32, LegalAction, GameState, LegalActionSet)> = None;
        let mut block_macro_nodes_this_decision = 0;
        for (action_index, action) in current_actions.actions.iter().enumerate() {
            nodes_visited += 1;
            let (child_state, child_actions) = step_checked(&current_state, action)?;
            let remaining_immediate = current_actions.actions.len() - action_index - 1;
            let macro_slots_remaining = (remaining_immediate + 1) as u64;
            let fair_macro_share = GREEDY_BLOCK_MACRO_DECISION_NODE_LIMIT
                .saturating_sub(block_macro_nodes_this_decision)
                / macro_slots_remaining;
            let available_for_macro = config
                .node_limit
                .saturating_sub(nodes_visited)
                .saturating_sub(remaining_immediate as u64)
                .min(fair_macro_share)
                .min(GREEDY_BLOCK_MACRO_NODE_LIMIT);
            let (block_macro_value, macro_nodes) = if current_state
                .combat
                .as_ref()
                .is_some_and(|combat| combat.phase == CombatPhase::Block)
                && current_state.players[0]
                    .combat_accumulator
                    .block_elements
                    .total()
                    == 0
                && crate::combat_resolution::cold_toughness_block_modifier_count(
                    &current_state.active_modifiers,
                    &current_state.players[0].id,
                ) == 0
                && available_for_macro > 0
            {
                evaluate_block_macro(
                    &pre,
                    action,
                    &child_state,
                    &child_actions,
                    &config.eval_weights,
                    available_for_macro,
                )?
            } else {
                (None, 0)
            };
            nodes_visited += macro_nodes;
            block_macro_nodes_this_decision += macro_nodes;

            let value = if selects_infeasible_attack_targets(action, &child_state) {
                f64::NEG_INFINITY
            } else if let Some(value) = block_macro_value {
                value
            } else {
                greedy_state_value(&pre, &child_state, &config.eval_weights)?
                    + pending_card_projection(&pre, action, &child_state, &config.eval_weights)?
            };
            let priority = action_priority(action);
            let replace = best.as_ref().is_none_or(|(best_value, best_priority, ..)| {
                value.total_cmp(best_value).is_gt()
                    || (value.total_cmp(best_value).is_eq() && priority < *best_priority)
            });
            if replace {
                best = Some((value, priority, action.clone(), child_state, child_actions));
            }
        }

        let (_, _, action, next_state, next_actions) = best.expect("non-empty action set");
        let next_hash = combat_resolution_cache_hash(&next_state)?;
        if !seen.insert(next_hash) {
            return Err(GreedyCombatError::RepeatedState {
                state_hash: next_hash,
            });
        }
        path.push(action);
        current_state = next_state;
        current_actions = next_actions;
    }

    let score = CombatScore::evaluate(&pre, &current_state, &config.eval_weights);
    Ok(CombatSearchResult {
        score: score.total,
        fame_gained: score.fame_gained,
        wounds_taken: score.wounds_taken,
        cards_remaining: score.cards_remaining,
        crystals_spent: score.crystals_spent,
        units_newly_wounded: score.units_newly_wounded,
        knocked_out: score.knocked_out,
        actions: path,
        nodes_visited,
        nodes_pruned: 0,
        transpositions: 0,
        retained_transpositions: 0,
        transposition_table_capped: false,
        complete: true,
    })
}

// =============================================================================
// Evaluation
// =============================================================================

#[derive(Clone)]
struct PreCombatSnapshot {
    fame: i32,
    crystals_total: u8,
    units_wounded: usize,
}

impl PreCombatSnapshot {
    fn from_state(state: &GameState) -> Self {
        let player = &state.players[0];
        Self {
            fame: player.fame,
            crystals_total: player.crystals.red
                + player.crystals.blue
                + player.crystals.green
                + player.crystals.white,
            units_wounded: player.units.iter().filter(|u| u.wounded).count(),
        }
    }
}

/// Upper bound for combat scores relative to one search root.
///
/// Use nonnegative scoring weights and evaluate only states descended from the
/// root. The bound may be infinite when effects make a tighter estimate unsafe.
pub struct CombatScoreUpperBound {
    pre: PreCombatSnapshot,
    weights: CombatEvalWeights,
}

impl CombatScoreUpperBound {
    pub fn new(root: &GameState, weights: CombatEvalWeights) -> Self {
        Self {
            pre: PreCombatSnapshot::from_state(root),
            weights,
        }
    }

    pub fn estimate(&self, state: &GameState) -> f64 {
        upper_bound(state, &self.pre, 0, &self.weights)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CombatScore {
    fame_gained: u32,
    wounds_taken: u32,
    cards_remaining: usize,
    crystals_spent: i32,
    units_newly_wounded: i32,
    knocked_out: bool,
    total: f64,
}

impl CombatScore {
    fn evaluate(pre: &PreCombatSnapshot, state: &GameState, w: &CombatEvalWeights) -> Self {
        let player = &state.players[0];
        let fame_gained = player.fame.saturating_sub(pre.fame).max(0) as u32;
        let wounds = player.wounds_received_this_turn;
        let wounds_taken = state.completed_combat.as_ref()
            .map_or(wounds.hand + wounds.discard, |end| end.wounds_taken);
        let cards_remaining = player.hand.iter().filter(|c| c.as_str() != CARD_WOUND).count();
        let crystals_now = player.crystals.red
            + player.crystals.blue
            + player.crystals.green
            + player.crystals.white;
        let crystals_spent = pre.crystals_total as i32 - crystals_now as i32;
        let units_wounded_now = player.units.iter().filter(|u| u.wounded).count();
        let units_newly_wounded = units_wounded_now as i32 - pre.units_wounded as i32;

        let combat_wounds_to_hand = state
            .combat
            .as_ref()
            .map_or(0, |c| c.wounds_to_hand_for_player(&player.id));
        let knocked_out = state.completed_combat.as_ref().is_some_and(|end| end.knocked_out)
            || player.flags.contains(mk_types::state::PlayerFlags::KNOCKED_OUT)
            || crate::combat_resolution::is_knockout_triggered(
                combat_wounds_to_hand,
                crate::combat_resolution::printed_hand_limit(player),
            );

        let total = if knocked_out {
            fame_gained as f64 * w.fame
                - wounds_taken as f64 * w.wound
                - w.knocked_out_penalty
                - crystals_spent.max(0) as f64 * w.crystal_spent
                - units_newly_wounded.max(0) as f64 * w.unit_wounded
        } else {
            fame_gained as f64 * w.fame - wounds_taken as f64 * w.wound
                + cards_remaining as f64 * w.cards_remaining
                - crystals_spent.max(0) as f64 * w.crystal_spent
                - units_newly_wounded.max(0) as f64 * w.unit_wounded
        };

        Self {
            fame_gained,
            wounds_taken,
            cards_remaining,
            crystals_spent,
            units_newly_wounded,
            knocked_out,
            total,
        }
    }
}

fn greedy_state_value(
    pre: &PreCombatSnapshot,
    state: &GameState,
    weights: &CombatEvalWeights,
) -> Result<f64, GreedyCombatError> {
    let base = CombatScore::evaluate(pre, state, weights).total;
    let Some(combat) = state.combat.as_ref() else {
        return Ok(base);
    };

    let projection = match combat.phase {
        CombatPhase::RangedSiege => {
            (projected_attack_fame(state)? + projected_future_attack_fame(state)?) * weights.fame
        }
        CombatPhase::Attack => projected_attack_fame(state)? * weights.fame,
        CombatPhase::Block => {
            projected_future_attack_fame(state)? * weights.fame
                - (projected_incoming_damage_cost(state, weights)
                    - projected_avoided_damage_cost(state, weights))
        }
        CombatPhase::AssignDamage => {
            projected_future_attack_fame(state)? * weights.fame
                - projected_incoming_damage_cost(state, weights)
        }
    };
    Ok(base + projection)
}

#[derive(Clone)]
struct BlockMacroNode {
    state: GameState,
    actions: LegalActionSet,
    contributions: u8,
    declared_block: bool,
    depth: u8,
}

/// Evaluate one Block-phase child with a deliberately tiny local search.
///
/// This is the only lookahead in the cheap resolver. It may combine at most two
/// elective block-producing actions, then follows declarations and damage
/// assignment until Attack begins. All applied children are returned to the
/// caller and charged to the resolver's global node budget.
fn evaluate_block_macro(
    pre: &PreCombatSnapshot,
    initial_action: &LegalAction,
    initial_state: &GameState,
    initial_actions: &LegalActionSet,
    weights: &CombatEvalWeights,
    node_limit: u64,
) -> Result<(Option<f64>, u64), GreedyCombatError> {
    let mut stack = vec![BlockMacroNode {
        state: initial_state.clone(),
        actions: initial_actions.clone(),
        contributions: u8::from(is_block_contribution(initial_action)),
        declared_block: matches!(initial_action, LegalAction::DeclareBlock { .. }),
        depth: 0,
    }];
    let mut seen = HashSet::new();
    seen.insert(combat_resolution_cache_hash(initial_state)?);
    let mut nodes_visited = 0;
    let mut best_value: Option<f64> = None;

    while let Some(node) = stack.pop() {
        let phase = node.state.combat.as_ref().map(|combat| combat.phase);
        if node.state.game_ended
            || phase.is_none()
            || phase.is_some_and(|phase| phase == CombatPhase::Attack)
        {
            let value = block_macro_endpoint_value(pre, &node.state, weights)?;
            if best_value.is_none_or(|best| value.total_cmp(&best).is_gt()) {
                best_value = Some(value);
            }
            continue;
        }
        if node.depth >= GREEDY_BLOCK_MACRO_MAX_DEPTH || nodes_visited >= node_limit {
            continue;
        }

        let has_active_pending = node.state.players[0].pending.has_active();
        let mut candidates: Vec<&LegalAction> = node
            .actions
            .actions
            .iter()
            .filter(|action| {
                is_block_macro_action(
                    action,
                    phase.expect("active combat has a phase"),
                    has_active_pending,
                    node.contributions,
                )
            })
            .collect();
        candidates.sort_by_key(|action| block_macro_priority(action, node.declared_block));

        for action in candidates.into_iter().rev() {
            if nodes_visited >= node_limit {
                break;
            }
            let (child_state, child_actions) = step_checked(&node.state, action)?;
            nodes_visited += 1;
            let contributions = node
                .contributions
                .saturating_add(u8::from(is_block_contribution(action)));
            let state_hash = combat_resolution_cache_hash(&child_state)?;
            if !seen.insert(state_hash) {
                continue;
            }
            stack.push(BlockMacroNode {
                state: child_state,
                actions: child_actions,
                contributions,
                declared_block: node.declared_block
                    || matches!(action, LegalAction::DeclareBlock { .. }),
                depth: node.depth + 1,
            });
        }
    }

    Ok((best_value, nodes_visited))
}

fn block_macro_endpoint_value(
    pre: &PreCombatSnapshot,
    state: &GameState,
    weights: &CombatEvalWeights,
) -> Result<f64, GreedyCombatError> {
    let base = CombatScore::evaluate(pre, state, weights).total;
    if state
        .combat
        .as_ref()
        .is_some_and(|combat| combat.phase == CombatPhase::Attack)
    {
        Ok(base + projected_future_attack_fame(state)? * weights.fame)
    } else {
        Ok(base)
    }
}

fn is_block_macro_action(
    action: &LegalAction,
    phase: CombatPhase,
    has_active_pending: bool,
    contributions: u8,
) -> bool {
    if matches!(action, LegalAction::Undo) {
        return false;
    }
    if has_active_pending || phase == CombatPhase::AssignDamage {
        return true;
    }
    phase == CombatPhase::Block
        && (matches!(
            action,
            LegalAction::DeclareBlock { .. } | LegalAction::EndCombatPhase
        ) || (contributions < GREEDY_BLOCK_MACRO_MAX_CONTRIBUTIONS
            && is_block_contribution(action)))
}

fn is_block_contribution(action: &LegalAction) -> bool {
    matches!(
        action,
        LegalAction::PlayCardBasic { .. }
            | LegalAction::PlayCardPowered { .. }
            | LegalAction::PlayCardSideways {
                sideways_as: SidewaysAs::Block,
                ..
            }
            | LegalAction::ActivateUnit { .. }
            | LegalAction::UseSkill { .. }
            | LegalAction::UseBannerFear { .. }
            | LegalAction::ConvertInfluenceToBlock { .. }
            | LegalAction::ApplyBlockBoost { .. }
    )
}

fn block_macro_priority(action: &LegalAction, declared_block: bool) -> u32 {
    match action {
        LegalAction::DeclareBlock { .. } => 0,
        LegalAction::EndCombatPhase if declared_block => 1,
        action if is_block_contribution(action) => 2,
        LegalAction::AssignDamageToUnit { .. } => 3,
        LegalAction::AssignDamageToHero { .. } => 4,
        LegalAction::EndCombatPhase => 5,
        _ => action_priority(action) + 5,
    }
}

/// Reject a target selection that cannot be defeated even if every remaining
/// hand card contributes its optimistic maximum attack for the current phase.
///
/// The final feasibility decision deliberately goes through the production
/// attack checker so enemy resistances, fortification, armor modifiers, and
/// ranged-versus-siege pool rules stay identical to normal combat resolution.
fn selects_infeasible_attack_targets(action: &LegalAction, state: &GameState) -> bool {
    if !matches!(
        action,
        LegalAction::SubsetSelect { .. } | LegalAction::SubsetConfirm
    ) {
        return false;
    }

    let Some(combat) = state.combat.as_ref() else {
        return false;
    };
    if !matches!(combat.phase, CombatPhase::RangedSiege | CombatPhase::Attack) {
        return false;
    }

    // Scaling, or a ShapeshiftActive charge that actually adds phase-relevant attack from hand,
    // can change reachable attack values dynamically. Unrelated leftover modifiers (e.g.,
    // March -> Block with empty hand) must keep feasibility pruning active.
    if hand_has_transforming_attack_for_phase(state, combat.phase)
        || has_active_or_owned_attack_faction_token(state)
        || state.players[0]
            .hand
            .iter()
            .filter_map(|id| mk_data::cards::get_card(id.as_str()))
            .any(|card| {
                contains_scaled_attack(&card.basic_effect, combat.phase, false)
                    || contains_scaled_attack(&card.powered_effect, combat.phase, false)
            })
    {
        return false;
    }

    let selection = selected_attack_targets(state);
    let Some((target_ids, attack_type)) = selection else {
        return false;
    };
    if target_ids.is_empty() {
        return false;
    }

    let mut optimistic = state.clone();
    let future_from_hand = max_future_attack_elements(state);
    let attack = &mut optimistic.players[0].combat_accumulator.attack;
    match combat.phase {
        CombatPhase::RangedSiege => {
            attack.ranged_elements = crate::combat_resolution::add_elements(
                &attack.ranged_elements,
                &future_from_hand.ranged,
            );
            attack.siege_elements = crate::combat_resolution::add_elements(
                &attack.siege_elements,
                &future_from_hand.siege,
            );
        }
        CombatPhase::Attack => {
            attack.normal_elements = crate::combat_resolution::add_elements(
                &attack.normal_elements,
                &future_from_hand.melee,
            );
            attack.ranged_elements = crate::combat_resolution::add_elements(
                &attack.ranged_elements,
                &future_from_hand.ranged,
            );
            attack.siege_elements = crate::combat_resolution::add_elements(
                &attack.siege_elements,
                &future_from_hand.siege,
            );
        }
        _ => return false,
    }

    !crate::legal_actions::combat::is_declared_attack_sufficient(
        &optimistic,
        0,
        &target_ids,
        attack_type,
    )
}

fn phase_attack_total(
    effect: &mk_types::effect::CardEffect,
    phase: CombatPhase,
    melee_counts_in_rs: bool,
) -> u32 {
    let elems = extract_max_attack_elements(effect);
    match phase {
        CombatPhase::Attack => elems.melee.total() + elems.ranged.total() + elems.siege.total(),
        CombatPhase::RangedSiege => {
            elems.ranged.total()
                + elems.siege.total()
                + if melee_counts_in_rs {
                    elems.melee.total()
                } else {
                    0
                }
        }
        _ => 0,
    }
}

fn hand_has_transforming_attack_for_phase(state: &GameState, phase: CombatPhase) -> bool {
    let player_id = &state.players[0].id;
    let has_any_shapeshift = state.active_modifiers.iter().any(|m| {
        crate::modifiers::modifier_applies_to_player(m, player_id)
            && matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::ShapeshiftActive { .. }
            )
    });
    if !has_any_shapeshift {
        return false;
    }
    let melee_counts_in_rs = phase == CombatPhase::RangedSiege
        && state.active_modifiers.iter().any(|m| {
            crate::modifiers::modifier_applies_to_player(m, player_id)
                && matches!(
                    m.effect,
                    mk_types::modifier::ModifierEffect::TransformAttacksColdFire
                        | mk_types::modifier::ModifierEffect::AddSiegeToAttacks
                )
        });
    state.players[0]
        .hand
        .iter()
        .filter(|card_id| card_id.as_str() != CARD_WOUND)
        .filter_map(|card_id| mk_data::cards::get_card(card_id.as_str()))
        .any(|def| {
            let basic = crate::skills::skills_complex::apply_shapeshift_for_card(
                state,
                0,
                def.id,
                &def.basic_effect,
            );
            if matches!(basic, std::borrow::Cow::Owned(_))
                && phase_attack_total(&basic, phase, melee_counts_in_rs)
                    > phase_attack_total(&def.basic_effect, phase, melee_counts_in_rs)
            {
                return true;
            }
            if !can_afford_card_powered(state, &def) {
                return false;
            }
            let powered = crate::skills::skills_complex::apply_shapeshift_for_card(
                state,
                0,
                def.id,
                &def.powered_effect,
            );
            matches!(powered, std::borrow::Cow::Owned(_))
                && phase_attack_total(&powered, phase, melee_counts_in_rs)
                    > phase_attack_total(&def.powered_effect, phase, melee_counts_in_rs)
        })
}

fn contains_scaled_attack(
    effect: &mk_types::effect::CardEffect,
    phase: CombatPhase,
    scaled: bool,
) -> bool {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::Scaling { base_effect, .. } => {
            contains_scaled_attack(base_effect, phase, true)
        }
        CardEffect::GainAttack { combat_type, .. }
        | CardEffect::AttackWithDefeatBonus { combat_type, .. } => {
            scaled
                && matches!(
                    (phase, combat_type),
                    (CombatPhase::Attack, _)
                        | (CombatPhase::RangedSiege, CombatType::Ranged | CombatType::Siege)
                )
        }
        CardEffect::Compound { effects } | CardEffect::Choice { options: effects } => {
            effects.iter().any(|effect| contains_scaled_attack(effect, phase, scaled))
        }
        CardEffect::DiscardCost { then_effect, .. } => {
            contains_scaled_attack(then_effect, phase, scaled)
        }
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            contains_scaled_attack(then_effect, phase, scaled)
                || else_effect.as_deref().is_some_and(|effect| {
                    contains_scaled_attack(effect, phase, scaled)
                })
        }
        _ => false,
    }
}

fn selected_attack_targets(
    state: &GameState,
) -> Option<(Vec<mk_types::ids::CombatInstanceId>, CombatType)> {
    let combat = state.combat.as_ref()?;
    if let (Some(target_ids), Some(attack_type)) =
        (&combat.declared_attack_targets, combat.declared_attack_type)
    {
        return Some((target_ids.clone(), attack_type));
    }

    let mk_types::pending::ActivePending::SubsetSelection(selection) =
        state.players[0].pending.active.as_ref()?
    else {
        return None;
    };
    let mk_types::pending::SubsetSelectionKind::AttackTargets {
        attack_type,
        eligible_instance_ids,
    } = &selection.kind
    else {
        return None;
    };
    let target_ids = selection
        .selected
        .iter()
        .map(|&index| eligible_instance_ids[index].clone())
        .collect();
    Some((target_ids, *attack_type))
}

/// Printed Fame for each level of a live Faction Leader that an attack may still mark.
fn remaining_leader_level_fames(state: &GameState, enemy: &CombatEnemy) -> Vec<u32> {
    let CombatEnemyOrigin::FactionLeader { faction, level, .. } = enemy.origin else {
        return Vec::new();
    };
    crate::combat_resolution::leader_unmarked_levels(state, faction, level)
        .into_iter()
        .map(|lvl| crate::combat_resolution::leader_level_fame(faction, lvl))
        .collect()
}

/// Estimate the best Attack-phase fame still enabled by cards in hand.
///
/// This opportunity-cost term prevents a myopic block decision from consuming
/// every attack-capable card merely to avoid one wound.
fn projected_future_attack_fame(state: &GameState) -> Result<f64, GreedyCombatError> {
    let combat = state.combat.as_ref().unwrap();
    let mut remaining_attack = f64::from(max_future_melee_attack(state));
    let mut candidates = Vec::new();
    for enemy in combat
        .enemies
        .iter()
        .filter(|enemy| {
            !enemy.is_defeated && crate::combat_resolution::is_targetable_by_player_effects(enemy)
        })
    {
        let definition = crate::combat_resolution::enemy_definition(enemy).ok_or_else(|| {
            GreedyCombatError::UnknownEnemy {
                enemy_id: enemy.enemy_id.as_str().to_owned(),
            }
        })?;
        let Some(evaluation) = crate::combat_resolution::evaluate_attack(
            state,
            &state.players[0],
            std::slice::from_ref(&enemy.instance_id),
            CombatType::Melee,
        ) else {
            continue;
        };
        let armor = evaluation.result.total_armor;
        let physical_cost = if evaluation
            .resistances
            .contains(&ResistanceElement::Physical)
        {
            armor.saturating_mul(2)
        } else {
            armor
        };
        if enemy.is_faction_leader() {
            // Each further level costs the leader's armor again.
            for level_fame in remaining_leader_level_fames(state, enemy) {
                candidates.push((f64::from(physical_cost.max(1)), f64::from(level_fame)));
            }
            continue;
        }
        let enemy_fame = crate::combat::combat_enemy_defeat_fame(
            enemy,
            definition,
            &state.scenario_config,
            combat.fame_multiplier,
        );
        candidates.push((f64::from(physical_cost.max(1)), f64::from(enemy_fame)));
    }
    candidates.sort_by(|(left_cost, left_fame), (right_cost, right_fame)| {
        (right_fame / right_cost).total_cmp(&(left_fame / left_cost))
    });

    let mut projected_fame = 0.0;
    for (cost, fame) in candidates {
        if remaining_attack >= cost {
            projected_fame += fame;
            remaining_attack -= cost;
        }
    }
    Ok(projected_fame)
}

/// Estimate fame already supported by the currently accumulated attack.
///
/// This is only an intermediate-state projection. Once an attack resolves, the
/// real fame delta in `CombatScore::evaluate` replaces it exactly.
fn projected_attack_fame(state: &GameState) -> Result<f64, GreedyCombatError> {
    let combat = state.combat.as_ref().unwrap();
    let player = &state.players[0];
    let attack_type = match combat.phase {
        CombatPhase::RangedSiege => CombatType::Siege,
        CombatPhase::Attack => CombatType::Melee,
        _ => return Ok(0.0),
    };

    let candidate_ids = combat.declared_attack_targets.clone().unwrap_or_else(|| {
        crate::legal_actions::combat::eligible_attack_targets(
            combat,
            attack_type,
            &state.active_modifiers,
            Some(player.id.as_str()),
        )
    });
    if candidate_ids.is_empty() {
        return Ok(0.0);
    }

    if combat.declared_attack_targets.is_some()
        && crate::legal_actions::combat::is_declared_attack_sufficient(
            state,
            0,
            &candidate_ids,
            attack_type,
        )
    {
        let leader_fame = crate::combat_resolution::evaluate_attack(
            state,
            player,
            &candidate_ids,
            attack_type,
        )
        .map_or(0, |evaluation| {
            evaluation
                .leader_outcomes
                .iter()
                .map(|outcome| outcome.fame_gained)
                .sum::<u32>()
        });
        return candidate_ids.iter().try_fold(f64::from(leader_fame), |total, instance_id| {
            let enemy = combat
                .enemies
                .iter()
                .find(|enemy| enemy.instance_id == *instance_id)
                .expect("declared attack target must exist");
            let definition = crate::combat_resolution::enemy_definition(enemy).ok_or_else(|| {
                GreedyCombatError::UnknownEnemy {
                    enemy_id: enemy.enemy_id.as_str().to_owned(),
                }
            })?;
            let enemy_fame = crate::combat::combat_enemy_defeat_fame(
                enemy,
                definition,
                &state.scenario_config,
                combat.fame_multiplier,
            );
            Ok(total + f64::from(enemy_fame))
        });
    }

    let mut best = 0.0f64;
    for instance_id in candidate_ids {
        let enemy = combat
            .enemies
            .iter()
            .find(|enemy| enemy.instance_id == instance_id)
            .expect("eligible attack target must exist");
        let definition = crate::combat_resolution::enemy_definition(enemy).ok_or_else(|| {
            GreedyCombatError::UnknownEnemy {
                enemy_id: enemy.enemy_id.as_str().to_owned(),
            }
        })?;
        let Some(evaluation) = crate::combat_resolution::evaluate_attack(
            state,
            player,
            std::slice::from_ref(&enemy.instance_id),
            attack_type,
        ) else {
            continue;
        };
        let effective_attack = evaluation.result.effective_attack;
        let armor = evaluation.result.total_armor;
        let progress = if armor == 0 {
            1.0
        } else {
            (f64::from(effective_attack) / f64::from(armor)).min(1.0)
        };
        if enemy.is_faction_leader() {
            let level_fame = remaining_leader_level_fames(state, enemy)
                .first()
                .copied()
                .unwrap_or(0);
            let fame = evaluation
                .leader_outcomes
                .first()
                .map_or(progress * f64::from(level_fame), |o| f64::from(o.fame_gained));
            best = best.max(fame);
            continue;
        }
        let enemy_fame = crate::combat::combat_enemy_defeat_fame(
            enemy,
            definition,
            &state.scenario_config,
            combat.fame_multiplier,
        );
        best = best.max(progress * f64::from(enemy_fame));
    }
    Ok(best)
}

fn has_hero_damage_mitigation_or_redirect(state: &GameState) -> bool {
    state.players[0]
        .flags
        .contains(mk_types::state::PlayerFlags::WOUND_IMMUNITY_ACTIVE)
        || !state.combat.as_ref().unwrap().damage_redirects.is_empty()
        || state.active_modifiers.iter().any(|m| {
            matches!(
                m.effect,
                mk_types::modifier::ModifierEffect::HeroDamageReduction { .. }
                    | mk_types::modifier::ModifierEffect::IgnoreNextWound
            )
        })
}

#[derive(Debug, Clone, Copy, Default)]
struct ProjectedDamage {
    hero_wounds: u32,
    forced_unit_wounds: u32,
}

impl ProjectedDamage {
    fn cost(self, weights: &CombatEvalWeights) -> f64 {
        f64::from(self.hero_wounds) * weights.wound
            + f64::from(self.forced_unit_wounds) * weights.unit_wounded
    }
}

fn projected_incoming_damage_skipping(
    state: &GameState,
    skip: Option<(usize, usize)>,
) -> ProjectedDamage {
    let combat = state.combat.as_ref().unwrap();
    let player = &state.players[0];
    if !has_hero_damage_mitigation_or_redirect(state) {
        let hero_wounds = crate::combat_resolution::unassigned_attacks(
            combat,
            &player.id,
            &state.active_modifiers,
        )
        .filter(|&(enemy_idx, attack_idx, _)| skip != Some((enemy_idx, attack_idx)))
        .map(|(_, _, attack)| {
            crate::combat_resolution::evaluate_hero_damage(&attack, player, 0, &[]).total_wounds
        })
        .sum();
        return ProjectedDamage {
            hero_wounds,
            forced_unit_wounds: 0,
        };
    }

    let mut remaining_modifiers = state.active_modifiers.clone();
    let mut simulated_player = player.clone();
    let mut prior_wounds_to_hand = combat.wounds_to_hand_for_player(&player.id);
    let mut projected = ProjectedDamage::default();

    for (enemy_idx, attack_idx, mut attack) in crate::combat_resolution::unassigned_attacks(
        combat,
        &player.id,
        &state.active_modifiers,
    ) {
        if skip == Some((enemy_idx, attack_idx)) {
            continue;
        }
        // Apply forced unit redirect (e.g. Shocktroops Taunt) via the shared unit-damage
        // evaluator before estimating hero damage or consuming hero-only mitigation.
        if let Some(forced_unit_id) = crate::combat_resolution::damage_assignment_options(
            combat,
            &simulated_player,
            &combat.enemies[enemy_idx],
            &attack,
            &remaining_modifiers,
        )
        .forced_unit_id
        {
            if let Some(unit_idx) = simulated_player
                .units
                .iter()
                .position(|u| u.instance_id == forced_unit_id)
            {
                let unit_id = simulated_player.units[unit_idx].unit_id.clone();
                if let Some(unit_def) = mk_data::units::get_unit(unit_id.as_str()) {
                    let outcome = crate::combat_resolution::evaluate_unit_damage(
                        &attack,
                        &simulated_player,
                        unit_idx,
                        unit_def,
                        &remaining_modifiers,
                    );
                    if outcome.fortitude_negated {
                        crate::action_pipeline::try_negate_wound_with_fortitude_for_player(
                            &mut simulated_player,
                            &forced_unit_id,
                        );
                    }
                    let sim_unit = &mut simulated_player.units[unit_idx];
                    if outcome.unit_poisoned {
                        sim_unit.apply_poison_wound();
                    } else if outcome.took_wound() {
                        // Mark wounded (preserving unit indices for OneUnit modifiers) so later
                        // redirected attacks see this unit as no longer eligible.
                        sim_unit.wounded = true;
                    }
                    if outcome.sets_used_resistance {
                        sim_unit.used_resistance_this_combat = true;
                    }
                    if outcome.took_wound() {
                        projected.forced_unit_wounds += 1;
                    }
                    attack.absorbed_damage += outcome.damage_absorbed;
                    if outcome.remaining_damage == 0 {
                        continue;
                    }
                }
            }
        }
        let res = crate::combat_resolution::evaluate_hero_damage(
            &attack,
            &simulated_player,
            prior_wounds_to_hand,
            &remaining_modifiers,
        );
        if let Some(mod_id) = res.consumed_damage_reduction_id {
            remaining_modifiers.retain(|m| m.id != mod_id);
        }
        if let Some(mod_id) = res.consumed_ignore_next_wound_id {
            remaining_modifiers.retain(|m| m.id != mod_id);
        }
        if res.wound_immunity_consumed {
            simulated_player
                .flags
                .remove(mk_types::state::PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        }
        prior_wounds_to_hand += res.hand_wounds;
        projected.hero_wounds += res.total_wounds;
    }
    projected
}

/// Estimate damage cost avoided by block already accumulated or committed.
fn projected_avoided_damage_cost(state: &GameState, weights: &CombatEvalWeights) -> f64 {
    let combat = state.combat.as_ref().unwrap();
    let player = &state.players[0];
    let has_mitigation = has_hero_damage_mitigation_or_redirect(state);
    let baseline = if has_mitigation {
        let total = projected_incoming_damage_skipping(state, None).cost(weights);
        if total <= 0.0 {
            return 0.0;
        }
        total
    } else {
        0.0
    };

    let mut best_avoided = 0.0f64;
    for (enemy_idx, attack_idx, attack) in crate::combat_resolution::unassigned_attacks(
        combat,
        &player.id,
        &state.active_modifiers,
    ) {
        let Some(def) = crate::combat_resolution::enemy_definition(&combat.enemies[enemy_idx])
        else {
            continue;
        };
        let effective_block = crate::combat_resolution::effective_block_elements_for_enemy(
            &player.combat_accumulator.block_elements,
            def,
            &state.active_modifiers,
            &player.id,
        );
        let block = crate::combat_resolution::evaluate_block(
            &effective_block,
            attack.damage,
            attack.element,
            attack.is_swift,
        );
        if block.success {
            let avoided = if has_mitigation {
                (baseline
                    - projected_incoming_damage_skipping(state, Some((enemy_idx, attack_idx)))
                        .cost(weights))
                .max(0.0)
            } else {
                f64::from(
                    crate::combat_resolution::evaluate_hero_damage(&attack, player, 0, &[])
                        .total_wounds,
                ) * weights.wound
            };
            best_avoided = best_avoided.max(avoided);
        }
    }
    best_avoided
}

fn projected_incoming_damage_cost(state: &GameState, weights: &CombatEvalWeights) -> f64 {
    projected_incoming_damage_skipping(state, None).cost(weights)
}

/// Estimate the best branch of a just-created card choice. Card play and its
/// mandatory `ResolveChoice` are one semantic decision, but two engine actions;
/// without this bridge, immediate sideways effects always beat stronger basics.
fn pending_card_projection(
    pre: &PreCombatSnapshot,
    action: &LegalAction,
    child: &GameState,
    weights: &CombatEvalWeights,
) -> Result<f64, GreedyCombatError> {
    if !child.players[0].pending.has_active() {
        return Ok(0.0);
    }
    let (card_id, mode) = match action {
        LegalAction::PlayCardBasic { card_id, .. } => {
            (card_id.as_str(), mk_types::pending::EffectMode::Basic)
        }
        LegalAction::PlayCardPowered { card_id, .. } => {
            (card_id.as_str(), mk_types::pending::EffectMode::Powered)
        }
        _ => return Ok(0.0),
    };
    let Some(definition) = mk_data::cards::get_card(card_id) else {
        return Ok(0.0);
    };
    let raw_effect = crate::card_payment::card_mode_effect(&definition, mode);
    let effect = match &child.players[0].pending.active {
        Some(mk_types::pending::ActivePending::Choice(choice))
            if matches!(
                choice.resolution,
                mk_types::pending::ChoiceResolution::ManaSourceSelect { .. }
            ) =>
        {
            crate::skills::skills_complex::apply_shapeshift_for_card(child, 0, card_id, raw_effect)
        }
        _ => std::borrow::Cow::Borrowed(raw_effect),
    };
    let current_value = greedy_state_value(pre, child, weights)?;
    let mut best_value = current_value;

    if let Some(attack) = extract_max_attack(&effect) {
        let mut projected = child.clone();
        projected.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .physical += attack;
        best_value = best_value.max(greedy_state_value(pre, &projected, weights)?);
    }
    if let Some(block) = extract_max_block(&effect) {
        let mut projected = child.clone();
        projected.players[0]
            .combat_accumulator
            .block_elements
            .physical += block;
        best_value = best_value.max(greedy_state_value(pre, &projected, weights)?);
    }

    Ok(best_value - current_value)
}

// =============================================================================
// State helpers
// =============================================================================

fn is_combat_terminal(state: &GameState, num_actions: usize) -> bool {
    if num_actions == 0 || state.game_ended || state.combat.is_none() {
        return true;
    }
    state.combat.as_ref().is_some_and(|c| {
        if c.enemies.is_empty() {
            return true;
        }
        if !c.is_won() {
            return false;
        }
        match c.phase {
            CombatPhase::RangedSiege if c.is_volkare_combat() => !(c.phase_defeats > 0
                && state
                    .active_modifiers
                    .iter()
                    .any(|m| matches!(m.effect, mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. }))),
            CombatPhase::Attack => !(c.phase_defeats > 0
                && state
                    .active_modifiers
                    .iter()
                    .any(|m| matches!(m.effect, mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. }))),
            CombatPhase::AssignDamage if c.is_volkare_combat() => !c.has_paralyze_damage_to_hero,
            _ => true,
        }
    })
}

fn step(state: &GameState, action: &LegalAction) -> Option<(GameState, LegalActionSet)> {
    let mut child = state.clone();
    let mut undo = UndoStack::new_checkpoint_tracker();
    let epoch = child.action_epoch;
    match apply_legal_action(&mut child, &mut undo, 0, action, epoch) {
        Ok(ApplyResult { .. }) => {
            let actions = enumerate_legal_actions(&child, 0);
            Some((child, actions))
        }
        Err(_) => None,
    }
}

fn step_checked(
    state: &GameState,
    action: &LegalAction,
) -> Result<(GameState, LegalActionSet), GreedyCombatError> {
    let mut child = state.clone();
    let mut undo = UndoStack::new_checkpoint_tracker();
    let epoch = child.action_epoch;
    apply_legal_action(&mut child, &mut undo, 0, action, epoch).map_err(|error| {
        GreedyCombatError::ActionFailed {
            action: format!("{action:?}"),
            message: format!("{error:?}"),
        }
    })?;
    let actions = enumerate_legal_actions(&child, 0);
    Ok((child, actions))
}

/// Exact deterministic hash used for replay-safe resolution caching.
///
/// The DFS transposition hash below intentionally canonicalizes some fields. A
/// cached action sequence cannot do that safely because actions contain indices,
/// so batch resolution caches hash the complete serialized state instead.
pub fn combat_resolution_cache_hash(state: &GameState) -> Result<u64, GreedyCombatError> {
    let encoded =
        serde_json::to_vec(state).map_err(|error| GreedyCombatError::StateHashFailed {
            message: error.to_string(),
        })?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    encoded.hash(&mut hasher);
    Ok(hasher.finish())
}

// =============================================================================
// Transposition table
// =============================================================================

/// Default cap on stored transposition entries so DFS memory stays bounded
/// regardless of `node_limit` (e.g., 10M-node searches).
pub const DEFAULT_MAX_TRANSPOSITION_ENTRIES: usize = 500_000;

/// Bounded, exact-equality transposition table for combat DFS.
pub struct TranspositionTable {
    seen: HashSet<CombatTranspositionKey>,
    max_entries: usize,
    hit_capacity: bool,
}

impl TranspositionTable {
    /// Create a bounded transposition table holding at most `max_entries` keys.
    pub fn new(max_entries: usize) -> Self {
        Self {
            seen: HashSet::new(),
            max_entries,
            hit_capacity: false,
        }
    }

    /// Record a visited state. Returns `true` if the caller should explore it
    /// (not previously seen), or `false` if an equal canonical state was already seen.
    ///
    /// Once `max_entries` is reached, new distinct keys are no longer inserted so
    /// memory stays bounded, while existing entries continue to be hit via `contains`.
    pub fn record_visit(&mut self, key: CombatTranspositionKey) -> bool {
        if self.seen.len() < self.max_entries {
            self.seen.insert(key)
        } else if self.seen.contains(&key) {
            false
        } else {
            self.hit_capacity = true;
            true
        }
    }

    /// Number of transposition keys currently retained in the table.
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    /// Whether the table is empty.
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    /// Whether the table is full, including immediately after its last slot is filled.
    pub fn reached_capacity(&self) -> bool {
        self.hit_capacity || self.seen.len() >= self.max_entries
    }
}

// =============================================================================
// Upper bound pruning
// =============================================================================

/// Extract the maximum attack value from a CardEffect (recursively).
fn extract_max_attack(effect: &mk_types::effect::CardEffect) -> Option<u32> {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::GainAttack { amount, .. } => Some(*amount),
        CardEffect::Choice { options } => options.iter().filter_map(extract_max_attack).max(),
        CardEffect::Compound { effects } => {
            let total: u32 = effects.iter().filter_map(extract_max_attack).sum();
            if total > 0 {
                Some(total)
            } else {
                None
            }
        }
        CardEffect::DiscardCost { then_effect, .. } => extract_max_attack(then_effect),
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            let then_atk = extract_max_attack(then_effect).unwrap_or(0);
            let else_atk = else_effect
                .as_deref()
                .and_then(extract_max_attack)
                .unwrap_or(0);
            let best = then_atk.max(else_atk);
            (best > 0).then_some(best)
        }
        CardEffect::Scaling {
            base_effect,
            maximum,
            ..
        } => extract_max_attack(base_effect).map(|base| base.saturating_add(maximum.unwrap_or(0))),
        CardEffect::AttackWithDefeatBonus { amount, .. }
        | CardEffect::GainAttackBowResolved { amount, .. } => Some(*amount),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct AttackElementsByType {
    melee: ElementalValues,
    ranged: ElementalValues,
    siege: ElementalValues,
}

impl AttackElementsByType {
    fn add(self, other: Self) -> Self {
        Self {
            melee: crate::combat_resolution::add_elements(&self.melee, &other.melee),
            ranged: crate::combat_resolution::add_elements(&self.ranged, &other.ranged),
            siege: crate::combat_resolution::add_elements(&self.siege, &other.siege),
        }
    }

    fn component_max(self, other: Self) -> Self {
        Self {
            melee: component_max_elements(self.melee, other.melee),
            ranged: component_max_elements(self.ranged, other.ranged),
            siege: component_max_elements(self.siege, other.siege),
        }
    }
}

fn component_max_elements(left: ElementalValues, right: ElementalValues) -> ElementalValues {
    ElementalValues {
        physical: left.physical.max(right.physical),
        fire: left.fire.max(right.fire),
        ice: left.ice.max(right.ice),
        cold_fire: left.cold_fire.max(right.cold_fire),
    }
}

fn attack_elements(amount: u32, combat_type: CombatType, element: Element) -> AttackElementsByType {
    let mut values = ElementalValues::default();
    match element {
        Element::Physical => values.physical = amount,
        Element::Fire => values.fire = amount,
        Element::Ice => values.ice = amount,
        Element::ColdFire => values.cold_fire = amount,
    }

    match combat_type {
        CombatType::Melee => AttackElementsByType {
            melee: values,
            ..AttackElementsByType::default()
        },
        CombatType::Ranged => AttackElementsByType {
            ranged: values,
            ..AttackElementsByType::default()
        },
        CombatType::Siege => AttackElementsByType {
            siege: values,
            ..AttackElementsByType::default()
        },
    }
}

/// Extract an optimistic per-element attack contribution from a card effect.
///
/// Component-wise maxima intentionally overestimate mutually exclusive choices.
/// This guard must never reject a target set merely because it chose the wrong
/// branch while estimating what the remaining hand could still contribute.
fn extract_max_attack_elements(effect: &mk_types::effect::CardEffect) -> AttackElementsByType {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        } => attack_elements(*amount, *combat_type, *element),
        CardEffect::Choice { options } => options
            .iter()
            .fold(AttackElementsByType::default(), |maximum, option| {
                maximum.component_max(extract_max_attack_elements(option))
            }),
        CardEffect::Compound { effects } => effects
            .iter()
            .fold(AttackElementsByType::default(), |total, effect| {
                total.add(extract_max_attack_elements(effect))
            }),
        CardEffect::DiscardCost { then_effect, .. }
        | CardEffect::Conditional { then_effect, .. } => extract_max_attack_elements(then_effect),
        CardEffect::Scaling { base_effect, .. } => extract_max_attack_elements(base_effect),
        _ => AttackElementsByType::default(),
    }
}

fn can_afford_card_powered(state: &GameState, card: &mk_data::cards::CardDefinition) -> bool {
    use mk_data::cards::PoweredBy;
    use mk_types::enums::DeedCardType;
    use mk_types::pending::EffectMode;

    // Bounds must include a spell that can become affordable after a mana-generating play.
    if card.card_type == DeedCardType::Spell {
        return true;
    }

    let can_pay = |color| crate::card_payment::can_pay(state, 0, card, EffectMode::Powered, color);
    if matches!(card.powered_by, PoweredBy::AnyBasic | PoweredBy::Either(..)) {
        return card.powered_by.allowed_colors().any(|color| can_pay(Some(color)));
    }
    can_pay(None)
}

fn max_future_attack_elements(state: &GameState) -> AttackElementsByType {
    state.players[0]
        .hand
        .iter()
        .filter(|card_id| card_id.as_str() != CARD_WOUND)
        .filter_map(|card_id| mk_data::cards::get_card(card_id.as_str()))
        .fold(AttackElementsByType::default(), |total, definition| {
            let mut card_max = extract_max_attack_elements(&definition.basic_effect);
            if can_afford_card_powered(state, &definition) {
                card_max =
                    card_max.component_max(extract_max_attack_elements(&definition.powered_effect));
            }
            card_max.melee.physical = card_max.melee.physical.max(definition.sideways_value);
            total.add(card_max)
        })
}

fn extract_max_block(effect: &mk_types::effect::CardEffect) -> Option<u32> {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::GainBlock { amount, .. } => Some(*amount),
        CardEffect::Choice { options } => options.iter().filter_map(extract_max_block).max(),
        CardEffect::Compound { effects } => {
            let total: u32 = effects.iter().filter_map(extract_max_block).sum();
            (total > 0).then_some(total)
        }
        CardEffect::DiscardCost { then_effect, .. } => extract_max_block(then_effect),
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => extract_max_block(then_effect).max(else_effect.as_deref().and_then(extract_max_block)),
        CardEffect::Scaling { base_effect, .. } => extract_max_block(base_effect),
        _ => None,
    }
}

fn max_future_melee_attack(state: &GameState) -> u32 {
    let player = &state.players[0];
    let unspent = crate::combat_resolution::unspent_attack(&player.combat_accumulator);
    let current = unspent.normal_elements.total()
        + unspent.ranged_elements.total()
        + unspent.siege_elements.total();
    let from_hand = player
        .hand
        .iter()
        .filter(|card_id| card_id.as_str() != CARD_WOUND)
        .filter_map(|card_id| mk_data::cards::get_card(card_id.as_str()))
        .map(|definition| {
            let powered_attack = if can_afford_card_powered(state, &definition) {
                extract_max_attack(&definition.powered_effect).unwrap_or(0)
            } else {
                0
            };
            extract_max_attack(&definition.basic_effect)
                .unwrap_or(0)
                .max(powered_attack)
                .max(definition.sideways_value)
        })
        .sum::<u32>();
    current + from_hand
}

fn max_remaining_attack(state: &GameState) -> u32 {
    use mk_types::enums::UnitState;
    use mk_types::modifier::{LeadershipBonusType, ModifierEffect};

    let player = &state.players[0];
    let acc = &player.combat_accumulator.attack;
    let current_attack = acc.normal
        + acc.ranged
        + acc.siege
        + acc.normal_elements.total()
        + acc.ranged_elements.total()
        + acc.siege_elements.total();

    let mut max_from_hand = 0u32;
    for card_id in &player.hand {
        let card_str = card_id.as_str();
        if card_str == CARD_WOUND {
            continue;
        }
        if let Some(def) = mk_data::cards::get_card(card_str) {
            let basic_atk = extract_max_attack(&def.basic_effect).unwrap_or(0);
            let powered_atk = extract_max_attack(&def.powered_effect).unwrap_or(0);
            let sideways = def.sideways_value;
            max_from_hand += basic_atk.max(powered_atk).max(sideways);
        }
    }

    // Include attack available from ready, unwounded units allowed in this combat.
    let max_from_units = if let Some(combat) = state.combat.as_ref() {
        let mut active_unit_bonus = 0u32;
        for modifier in &state.active_modifiers {
            match &modifier.effect {
                ModifierEffect::UnitAttackBonus { amount, .. } if *amount > 0 => {
                    active_unit_bonus += *amount as u32;
                }
                ModifierEffect::UnitCombatBonus { attack_bonus, .. } if *attack_bonus > 0 => {
                    active_unit_bonus += *attack_bonus as u32;
                }
                ModifierEffect::LeadershipBonus {
                    bonus_type: LeadershipBonusType::Attack | LeadershipBonusType::RangedAttack,
                    amount,
                } if *amount > 0 => {
                    active_unit_bonus += *amount as u32;
                }
                _ => {}
            }
        }
        let coordinated_fire_bonus: u32 = player
            .units
            .iter()
            .filter(|u| {
                !u.wounded
                    && u.state == UnitState::Ready
                    && crate::combat_resolution::is_unit_allowed_in_combat(
                        combat,
                        player,
                        u.instance_id.as_str(),
                    )
            })
            .filter_map(|u| mk_data::units::get_unit(u.unit_id.as_str()))
            .flat_map(|def| def.abilities.iter())
            .filter_map(|slot| match slot.ability {
                mk_data::units::UnitAbility::CoordinatedFire {
                    unit_attack_bonus, ..
                } if unit_attack_bonus > 0 => Some(unit_attack_bonus as u32),
                _ => None,
            })
            .sum();

        player
            .units
            .iter()
            .filter(|u| {
                !u.wounded
                    && u.state == UnitState::Ready
                    && crate::combat_resolution::is_unit_allowed_in_combat(
                        combat,
                        player,
                        u.instance_id.as_str(),
                    )
            })
            .filter_map(|u| {
                mk_data::units::get_unit(u.unit_id.as_str()).map(|def| (u, def))
            })
            .map(|(u, def)| {
                let token_color = u.mana_token.as_ref().map(|t| t.color);
                let base_max = def
                    .abilities
                    .iter()
                    .map(|slot| slot.effective_ability(token_color).stat_effect().max_attack())
                    .max()
                    .unwrap_or(0);
                if base_max > 0 {
                    base_max + active_unit_bonus + coordinated_fire_bonus
                } else {
                    0
                }
            })
            .sum::<u32>()
    } else {
        0
    };

    // Include per-enemy attack bonuses (optimistic: assume all can be used)
    let per_enemy_total = state
        .combat
        .as_ref()
        .map(|c| {
            c.per_enemy_attack
                .values()
                .map(|a| {
                    a.normal_elements.total() + a.ranged_elements.total() + a.siege_elements.total()
                })
                .sum::<u32>()
        })
        .unwrap_or(0);

    current_attack + max_from_hand + max_from_units + per_enemy_total
}

fn effect_has_special_defeat_or_armor_reduction(effect: &mk_types::effect::CardEffect) -> bool {
    use mk_types::effect::CardEffect;
    use mk_types::modifier::ModifierEffect;

    match effect {
        CardEffect::SelectCombatEnemy { template } => {
            template.defeat
                || template.defeat_if_blocked
                || template.armor_change < 0
                || template.fortified_armor_change.is_some_and(|v| v < 0)
                || template.armor_per_resistance
                || template.bundled_ranged_attack > 0
        }
        CardEffect::ApplyModifier { effect, .. } => matches!(
            effect,
            ModifierEffect::EnemyStat {
                stat: mk_types::modifier::EnemyStat::Armor,
                ..
            } | ModifierEffect::DiseaseArmor { .. }
                | ModifierEffect::BurningShieldActive { .. }
                | ModifierEffect::MoveToAttackConversion { .. }
                | ModifierEffect::AttackBlockCardBonus { .. }
                | ModifierEffect::DodgeAndWeaveAttackBonus { .. }
                | ModifierEffect::UnitAttackBonus { .. }
                | ModifierEffect::UnitCombatBonus { .. }
                | ModifierEffect::LeadershipBonus { .. }
                | ModifierEffect::ShieldBashArmorReduction
                | ModifierEffect::BowAttackTransformation
                | ModifierEffect::DoublePhysicalAttacks
                | ModifierEffect::TransformAttacksColdFire
                | ModifierEffect::ConvertAttackElement { .. }
        ),
        CardEffect::Compound { effects } | CardEffect::Choice { options: effects } => {
            effects.iter().any(effect_has_special_defeat_or_armor_reduction)
        }
        CardEffect::DiscardCost { then_effect, .. } => {
            effect_has_special_defeat_or_armor_reduction(then_effect)
        }
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            effect_has_special_defeat_or_armor_reduction(then_effect)
                || else_effect
                    .as_deref()
                    .is_some_and(effect_has_special_defeat_or_armor_reduction)
        }
        CardEffect::Scaling { base_effect, .. } => {
            effect_has_special_defeat_or_armor_reduction(base_effect)
                || extract_max_attack(base_effect).is_some()
        }
        CardEffect::Disease
        | CardEffect::PossessEnemy
        | CardEffect::ManaBolt { .. }
        | CardEffect::PureMagic { .. }
        | CardEffect::Sacrifice
        | CardEffect::DiscardForBonus { .. }
        | CardEffect::DiscardForAttack { .. }
        | CardEffect::DiscardCardsForAttack { .. }
        | CardEffect::AttackWithDefeatBonus { .. }
        | CardEffect::MaximalEffect { .. }
        | CardEffect::CardBoost { .. }
        | CardEffect::ReadyUnit { .. }
        | CardEffect::ReadyUnitsBudget { .. }
        | CardEffect::ReadyUnitsForInfluence { .. }
        | CardEffect::ReadyAllUnits
        | CardEffect::EnergyFlow { .. }
        | CardEffect::CallToArms
        | CardEffect::DruidicStaffBasic
        | CardEffect::DruidicStaffPowered
        | CardEffect::MysteriousBox
        | CardEffect::TomeOfAllSpells { .. }
        | CardEffect::BloodOfAncientsPowered
        | CardEffect::MagicTalentBasic
        | CardEffect::RushOfAdrenaline { .. }
        | CardEffect::DodgeAndWeave { .. }
        | CardEffect::Other { .. } => true,
        _ => false,
    }
}

fn state_has_special_defeat_or_armor_reduction(state: &GameState) -> bool {
    use mk_types::enums::UnitState;
    use mk_types::modifier::ModifierEffect;

    let player = &state.players[0];

    // Any hand card with armor reduction, instant defeat, unit ready, or unmodeled attack
    let hand_has_special = player
        .hand
        .iter()
        .filter(|card_id| card_id.as_str() != CARD_WOUND)
        .filter_map(|card_id| mk_data::cards::get_card(card_id.as_str()))
        .any(|def| {
            effect_has_special_defeat_or_armor_reduction(&def.basic_effect)
                || effect_has_special_defeat_or_armor_reduction(&def.powered_effect)
        });
    if hand_has_special {
        return true;
    }

    // Any active pending resolution may grant attack (e.g., ManaSourceSelect for a played
    // attack card already removed from hand), reduce armor, or directly defeat an enemy.
    if player.pending.active.is_some()
        || player.pending.deferred.iter().any(|d| {
            matches!(
                d,
                mk_types::pending::DeferredPending::AttackDefeatFame(trackers)
                    if trackers
                        .iter()
                        .any(|t| t.armor_reduction_per_defeat.is_some_and(|v| v > 0))
            )
        })
    {
        return true;
    }

    // Active modifiers that can defeat enemies or turn non-hand actions into extra attack
    if has_active_or_owned_attack_faction_token(state)
        || state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::BurningShieldActive { .. }
                    | ModifierEffect::DefeatIfBlocked
                    | ModifierEffect::DiseaseArmor { .. }
                    | ModifierEffect::MoveToAttackConversion { .. }
                    | ModifierEffect::AttackBlockCardBonus { .. }
                    | ModifierEffect::DodgeAndWeaveAttackBonus { .. }
                    | ModifierEffect::ShieldBashArmorReduction
                    | ModifierEffect::AddSiegeToAttacks
                    | ModifierEffect::BowAttackTransformation
                    | ModifierEffect::DoublePhysicalAttacks
                    | ModifierEffect::TransformAttacksColdFire
                    | ModifierEffect::ConvertAttackElement { .. }
                    | ModifierEffect::SidewaysValue { .. }
                    | ModifierEffect::ShapeshiftActive { .. }
                    | ModifierEffect::PossessPendingAttack { .. }
                    | ModifierEffect::RuleOverride { .. }
                    | ModifierEffect::IgnoreNextWound
                    | ModifierEffect::RushOfAdrenalineActive { .. }
            )
        })
    {
        return true;
    }

    // Usable Cloak of Shielding token can prevent a wound in combat.
    if player.faction_tokens.iter().any(|t| {
        !t.acquired_this_turn
            && !player.used_faction_tokens_this_turn.contains(&t.token_id)
            && mk_data::faction_tokens::get_faction_token(t.token_id.as_str()).is_some_and(|def| {
                def.timing == mk_data::faction_tokens::FactionTokenTiming::AnyCombatPhase
            })
    }) {
        return true;
    }

    // Ready units with armor-reduction, instant-defeat, or unit-ready abilities
    if let Some(combat) = state.combat.as_ref() {
        let unit_special = player
            .units
            .iter()
            .filter(|u| {
                !u.wounded
                    && u.state == UnitState::Ready
                    && crate::combat_resolution::is_unit_allowed_in_combat(
                        combat,
                        player,
                        u.instance_id.as_str(),
                    )
            })
            .filter_map(|u| mk_data::units::get_unit(u.unit_id.as_str()))
            .flat_map(|def| def.abilities.iter())
            .any(|slot| match &slot.ability {
                mk_data::units::UnitAbility::SelectCombatEnemy(t) => {
                    t.defeat
                        || t.defeat_if_blocked
                        || t.armor_change < 0
                        || t.fortified_armor_change.is_some_and(|v| v < 0)
                        || t.armor_per_resistance
                        || t.bundled_ranged_attack > 0
                }
                mk_data::units::UnitAbility::ReadyUnit { .. }
                | mk_data::units::UnitAbility::AltemMagesAttackModifier => true,
                _ => false,
            });
        if unit_special {
            return true;
        }
    }

    // Any unused skill can also supply attack or armor reduction
    if player.skills.iter().any(|skill_id| {
        !player.skill_cooldowns.used_this_round.contains(skill_id)
            && !player.skill_cooldowns.used_this_turn.contains(skill_id)
            && !player.skill_cooldowns.used_this_combat.contains(skill_id)
            && !player.skill_flip_state.flipped_skills.contains(skill_id)
    }) {
        return true;
    }

    // Eligible center interactive skills can supply attack not counted by max_remaining_attack
    // (RitualOfPain sideways wounds, ManaOverload +4 powered attack) without active_modifiers.
    state.interactive_skill_center.iter().any(|placement| {
        match placement.payload {
            mk_types::state::InteractiveSkillPayload::RitualOfPain
            | mk_types::state::InteractiveSkillPayload::WolfsHowl => {
                crate::skills::skills_interactive::is_center_placement_returnable_by(
                    state,
                    placement,
                    &player.id,
                )
            }
            mk_types::state::InteractiveSkillPayload::ManaOverload { .. } => {
                crate::skills::skills_interactive::is_center_placement_usable_by(
                    state,
                    placement,
                    &player.id,
                )
            }
            mk_types::state::InteractiveSkillPayload::PrayerOfWeather
            | mk_types::state::InteractiveSkillPayload::NaturesVengeance
            | mk_types::state::InteractiveSkillPayload::ManaEnhancement { .. }
            | mk_types::state::InteractiveSkillPayload::SourceOpening => false,
        }
    })
}

fn effect_can_exceed_score_bound(effect: &mk_types::effect::CardEffect) -> bool {
    use mk_types::effect::CardEffect;
    use mk_types::modifier::ModifierEffect;

    match effect {
        CardEffect::GainFame { amount } => *amount > 0,
        CardEffect::FamePerEnemyDefeated { amount, .. } => *amount > 0,
        CardEffect::AttackWithDefeatBonus {
            fame_per_defeat, ..
        } => *fame_per_defeat > 0,
        CardEffect::ApplyModifier { effect, .. } => matches!(
            effect,
            ModifierEffect::FamePerEnemyDefeated { .. }
                | ModifierEffect::BowPhaseFameTracking { .. }
                | ModifierEffect::BannerGloryFameTracking { .. }
                | ModifierEffect::GoldenGrailFameTracking { .. }
                | ModifierEffect::ScoutFameBonus { .. }
                | ModifierEffect::GoldenGrailDrawOnHeal
                | ModifierEffect::SoulHarvesterCrystalTracking { .. }
                | ModifierEffect::RushOfAdrenalineActive { .. }
                | ModifierEffect::DuelingTarget { .. }
        ),
        CardEffect::Compound { effects } | CardEffect::Choice { options: effects } => {
            effects.iter().any(effect_can_exceed_score_bound)
        }
        CardEffect::DiscardCost { then_effect, .. } => {
            effect_can_exceed_score_bound(then_effect)
        }
        CardEffect::Conditional {
            then_effect,
            else_effect,
            ..
        } => {
            effect_can_exceed_score_bound(then_effect)
                || else_effect
                    .as_deref()
                    .is_some_and(effect_can_exceed_score_bound)
        }
        CardEffect::Scaling { base_effect, .. } => effect_can_exceed_score_bound(base_effect),
        CardEffect::DrawCards { .. }
        | CardEffect::Cure { .. }
        | CardEffect::GainCrystal { .. }
        | CardEffect::DiscardForCrystal { .. }
        | CardEffect::GainHealing { .. }
        | CardEffect::HealUnit { .. }
        | CardEffect::HealAllUnits
        | CardEffect::EnergyFlow { heal: true }
        | CardEffect::Sacrifice
        | CardEffect::RollForCrystals { .. }
        | CardEffect::CircletOfProficiencyBasic
        | CardEffect::ResolveCircletBasicSkill { .. }
        | CardEffect::MysteriousBox
        | CardEffect::DruidicStaffBasic
        | CardEffect::DruidicStaffPowered
        | CardEffect::TomeOfAllSpells { .. }
        | CardEffect::BloodOfAncientsPowered
        | CardEffect::MagicTalentBasic
        | CardEffect::MaximalEffect { .. }
        | CardEffect::Meditation { .. }
        | CardEffect::RushOfAdrenaline { .. }
        | CardEffect::DodgeAndWeave { .. }
        | CardEffect::Other { .. } => true,
        _ => false,
    }
}

fn state_can_exceed_score_bound(state: &GameState) -> bool {
    use mk_types::enums::UnitState;
    use mk_types::modifier::ModifierEffect;

    let player = &state.players[0];
    if player.pending.active.is_some()
        || !player.attached_banners.is_empty()
        || player.pending.deferred.iter().any(|d| {
            matches!(
                d,
                mk_types::pending::DeferredPending::AttackDefeatFame(trackers)
                    if trackers
                        .iter()
                        .any(|t| t.fame_per_defeat.is_some_and(|v| v > 0))
            )
        })
    {
        return true;
    }
    if state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            ModifierEffect::FamePerEnemyDefeated { .. }
                | ModifierEffect::BowPhaseFameTracking { .. }
                | ModifierEffect::BannerGloryFameTracking { .. }
                | ModifierEffect::GoldenGrailFameTracking { .. }
                | ModifierEffect::ScoutFameBonus { .. }
                | ModifierEffect::GoldenGrailDrawOnHeal
                | ModifierEffect::SoulHarvesterCrystalTracking { .. }
                | ModifierEffect::RushOfAdrenalineActive { .. }
                | ModifierEffect::DuelingTarget { .. }
        )
    }) {
        return true;
    }
    if player
        .hand
        .iter()
        .filter(|card_id| card_id.as_str() != CARD_WOUND)
        .filter_map(|card_id| mk_data::cards::get_card(card_id.as_str()))
        .any(|def| {
            effect_can_exceed_score_bound(&def.basic_effect)
                || effect_can_exceed_score_bound(&def.powered_effect)
        })
    {
        return true;
    }
    if state.combat.as_ref().is_some_and(|combat| {
        player
            .units
            .iter()
            .filter(|u| {
                !u.wounded
                    && u.state == UnitState::Ready
                    && crate::combat_resolution::is_unit_allowed_in_combat(
                        combat,
                        player,
                        u.instance_id.as_str(),
                    )
            })
            .filter_map(|u| mk_data::units::get_unit(u.unit_id.as_str()))
            .flat_map(|def| def.abilities.iter())
            .any(|slot| {
                matches!(
                    slot.ability,
                    mk_data::units::UnitAbility::Heal { .. }
                        | mk_data::units::UnitAbility::GainCrystal { .. }
                        | mk_data::units::UnitAbility::GainManaAndCrystal { .. }
                        | mk_data::units::UnitAbility::ScoutPeek { .. }
                )
            })
    }) {
        return true;
    }
    player.skills.iter().any(|skill_id| {
        !player.skill_cooldowns.used_this_round.contains(skill_id)
            && !player.skill_cooldowns.used_this_turn.contains(skill_id)
            && !player.skill_cooldowns.used_this_combat.contains(skill_id)
            && !player.skill_flip_state.flipped_skills.contains(skill_id)
    })
}

fn upper_bound(
    state: &GameState,
    pre: &PreCombatSnapshot,
    _total_possible_fame: u32,
    w: &CombatEvalWeights,
) -> f64 {
    if state_can_exceed_score_bound(state) {
        return f64::INFINITY;
    }

    let player = &state.players[0];
    let wounds_so_far =
        player.wounds_received_this_turn.hand + player.wounds_received_this_turn.discard;
    let cards_remaining = player.hand.len();
    let crystals_now =
        player.crystals.red + player.crystals.blue + player.crystals.green + player.crystals.white;
    let crystals_spent = (pre.crystals_total as i32 - crystals_now as i32).max(0);
    let units_wounded_now = player.units.iter().filter(|u| u.wounded).count();
    let units_newly_wounded = (units_wounded_now as i32 - pre.units_wounded as i32).max(0);

    let max_attack = max_remaining_attack(state);

    let fame_gained_so_far = player.fame.saturating_sub(pre.fame).max(0) as u32;
    let max_fame = if let Some(ref combat) = state.combat {
        let remaining: Vec<(u32, u32)> = combat
            .enemies
            .iter()
            .filter(|e| {
                !e.is_defeated && crate::combat_resolution::is_targetable_by_player_effects(e)
            })
            .filter_map(|e| {
                let def = crate::combat_resolution::enemy_definition(e)?;
                let current_armor = crate::combat_resolution::effective_enemy_armor(
                    combat,
                    e,
                    def,
                    &state.active_modifiers,
                    &player.id,
                    0,
                );
                let min_armor = if combat.phase != CombatPhase::Attack {
                    let attack_blocked = e.is_blocked
                        || matches!(combat.phase, CombatPhase::RangedSiege | CombatPhase::Block);
                    let attack_armor = crate::combat_resolution::effective_enemy_armor_for_phase(
                        combat,
                        e,
                        def,
                        &state.active_modifiers,
                        &player.id,
                        0,
                        Some((CombatPhase::Attack, attack_blocked)),
                    );
                    current_armor.min(attack_armor)
                } else {
                    current_armor
                };
                if e.is_faction_leader() {
                    // One item per unmarked level: each costs the leader's armor again.
                    return Some(
                        remaining_leader_level_fames(state, e)
                            .into_iter()
                            .map(|level_fame| (min_armor, level_fame))
                            .collect::<Vec<_>>(),
                    );
                }
                let enemy_fame = crate::combat::combat_enemy_defeat_fame(
                    e,
                    def,
                    &state.scenario_config,
                    combat.fame_multiplier,
                );
                Some(vec![(min_armor, enemy_fame)])
            })
            .flatten()
            .collect();

        // Try all subsets of remaining enemies for small combats (N ≤ 12, max 4,096 subsets).
        // If any card, unit, modifier, pending effect, or skill can reduce armor,
        // defeat enemies directly, or generate unmodeled attack — or when a large Volkare
        // army exceeds the exact enumeration cap — fall back to summing all remaining fame
        // so the upper bound stays strictly sound and O(N).
        const EXACT_SUBSET_BOUND_MAX_ENEMIES: usize = 12;
        let best_remaining_fame = if state_has_special_defeat_or_armor_reduction(state)
            || remaining.len() > EXACT_SUBSET_BOUND_MAX_ENEMIES
        {
            remaining.iter().map(|&(_, fame)| fame).sum()
        } else {
            let n = remaining.len();
            let mut best = 0u32;
            for mask in 0..(1u32 << n) {
                let mut total_armor = 0u32;
                let mut total_fame = 0u32;
                for (i, &(armor, fame)) in remaining.iter().enumerate() {
                    if mask & (1 << i) != 0 {
                        total_armor += armor;
                        total_fame += fame;
                    }
                }
                if max_attack >= total_armor && total_fame > best {
                    best = total_fame;
                }
            }
            best
        };

        fame_gained_so_far + best_remaining_fame
    } else {
        fame_gained_so_far
    };

    max_fame as f64 * w.fame - wounds_so_far as f64 * w.wound
        + cards_remaining as f64 * w.cards_remaining
        - crystals_spent as f64 * w.crystal_spent
        - units_newly_wounded as f64 * w.unit_wounded
}

// =============================================================================
// Action ordering
// =============================================================================

fn has_active_or_owned_attack_faction_token(state: &GameState) -> bool {
    let player = &state.players[0];
    let has_active_mod = state.active_modifiers.iter().any(|m| {
        matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::SingleCardElement { .. }
                | mk_types::modifier::ModifierEffect::SingleCardRanged
                | mk_types::modifier::ModifierEffect::PhysicalAttackSourceBonus { .. }
        )
    });
    if has_active_mod {
        return true;
    }
    player.faction_tokens.iter().any(|t| {
        !t.acquired_this_turn
            && !player.used_faction_tokens_this_turn.contains(&t.token_id)
            && mk_data::faction_tokens::get_faction_token(t.token_id.as_str()).is_some_and(|def| {
                matches!(
                    def.timing,
                    mk_data::faction_tokens::FactionTokenTiming::CombatAction
                        | mk_data::faction_tokens::FactionTokenTiming::CombatAttack
                )
            })
    })
}

fn action_priority(action: &LegalAction) -> u32 {
    match action {
        LegalAction::UseFactionToken { .. } => 0,
        LegalAction::PlayCardPowered { .. } => 0,
        LegalAction::PlayCardBasic { .. } => 1,
        LegalAction::PlayCardSideways { .. } => 2,
        LegalAction::ActivateUnit { .. } => 3,
        LegalAction::DeclareBlock { .. } => 4,
        LegalAction::ResolveAttack => 5,
        LegalAction::ResolveChoice { .. } => 6,
        LegalAction::SubsetSelect { .. } => 7,
        LegalAction::SubsetConfirm => 8,
        LegalAction::AssignDamageToUnit { .. } => 9,
        LegalAction::AssignDamageToHero { .. } => 10,
        LegalAction::EndCombatPhase => 20,
        LegalAction::Undo => 30,
        _ => 15,
    }
}

// =============================================================================
// Greedy seeding (heuristic rollouts)
// =============================================================================

fn action_weight(action: &LegalAction) -> u32 {
    match action {
        LegalAction::PlayCardBasic { .. } => 10,
        LegalAction::PlayCardPowered { .. } => 12,
        LegalAction::PlayCardSideways { .. } => 8,
        LegalAction::DeclareBlock { .. } => 15,
        LegalAction::ResolveAttack => 15,
        LegalAction::SubsetSelect { .. } => 10,
        LegalAction::SubsetConfirm => 10,
        LegalAction::ResolveChoice { .. } => 10,
        LegalAction::ActivateUnit { .. } => 8,
        LegalAction::AssignDamageToHero { .. } => 3,
        LegalAction::AssignDamageToUnit { .. } => 5,
        LegalAction::EndCombatPhase => 2,
        LegalAction::EndTurn => 1,
        _ => 5,
    }
}

fn heuristic_pick<'a>(actions: &'a LegalActionSet, rng: &mut u32) -> &'a LegalAction {
    let weights: Vec<u32> = actions.actions.iter().map(action_weight).collect();
    let total: u32 = weights.iter().sum();

    *rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
    let roll = (*rng >> 8) % total;

    let mut cumulative = 0;
    for (i, &w) in weights.iter().enumerate() {
        cumulative += w;
        if roll < cumulative {
            return &actions.actions[i];
        }
    }

    actions.actions.last().unwrap()
}

fn rollout(
    state: &GameState,
    actions: &LegalActionSet,
    pre: &PreCombatSnapshot,
    rng: &mut u32,
    weights: &CombatEvalWeights,
) -> (CombatScore, Vec<LegalAction>) {
    let mut current_state = state.clone();
    let mut current_actions = actions.clone();
    let mut path = Vec::new();

    loop {
        if is_combat_terminal(&current_state, current_actions.actions.len()) {
            break;
        }
        let action = heuristic_pick(&current_actions, rng);
        path.push(action.clone());
        if let Some((next_state, next_actions)) = step(&current_state, action) {
            current_state = next_state;
            current_actions = next_actions;
        } else {
            break;
        }
    }

    (CombatScore::evaluate(pre, &current_state, weights), path)
}

fn greedy_seed(
    state: &GameState,
    actions: &LegalActionSet,
    pre: &PreCombatSnapshot,
    num_rollouts: u32,
    weights: &CombatEvalWeights,
) -> Option<(CombatScore, Vec<LegalAction>)> {
    let mut best: Option<(CombatScore, Vec<LegalAction>)> = None;
    let mut rng = 12345u32;

    for _ in 0..num_rollouts {
        let (score, path) = rollout(state, actions, pre, &mut rng, weights);
        if best.as_ref().is_none_or(|(b, _)| score.total > b.total) {
            best = Some((score, path));
        }
    }
    best
}

// =============================================================================
// DFS
// =============================================================================

struct DfsStats {
    nodes_visited: u64,
    nodes_pruned: u64,
    transpositions: u64,
    leaves: u64,
    branching_sum: u64,
    non_leaf_count: u64,
    best_score: Option<CombatScore>,
    best_path: Vec<LegalAction>,
    total_possible_fame: u32,
    use_transpositions: bool,
    use_upper_bound: bool,
    seen: TranspositionTable,
}

impl DfsStats {
    fn new(
        total_possible_fame: u32,
        use_transpositions: bool,
        use_upper_bound: bool,
        max_transpositions: usize,
    ) -> Self {
        Self {
            nodes_visited: 0,
            nodes_pruned: 0,
            transpositions: 0,
            leaves: 0,
            branching_sum: 0,
            non_leaf_count: 0,
            best_score: None,
            best_path: Vec::new(),
            total_possible_fame,
            use_transpositions,
            use_upper_bound,
            seen: TranspositionTable::new(max_transpositions),
        }
    }
}

fn dfs(
    state: &GameState,
    action_set: &LegalActionSet,
    ctx: &DfsContext<'_>,
    stats: &mut DfsStats,
    path: &mut Vec<LegalAction>,
) {
    if stats.nodes_visited >= ctx.node_limit {
        return;
    }
    stats.nodes_visited += 1;

    let num_actions = action_set.actions.len();

    if is_combat_terminal(state, num_actions) {
        stats.leaves += 1;
        let score = CombatScore::evaluate(ctx.pre, state, ctx.weights);
        let is_best = stats
            .best_score
            .map(|b| score.total > b.total)
            .unwrap_or(true);
        if is_best {
            stats.best_score = Some(score);
            stats.best_path = path.clone();
        }
        return;
    }

    // Upper-bound pruning.
    if stats.use_upper_bound {
        if let Some(ref best) = stats.best_score {
            let ub = upper_bound(state, ctx.pre, stats.total_possible_fame, ctx.weights);
            if ub <= best.total {
                stats.nodes_pruned += 1;
                return;
            }
        }
    }

    // Transposition check.
    if stats.use_transpositions {
        let key = combat_transposition_key_with_root(state, ctx.root);
        if !stats.seen.record_visit(key) {
            stats.transpositions += 1;
            return;
        }
    }

    stats.non_leaf_count += 1;
    stats.branching_sum += num_actions as u64;

    // Sort actions: card plays first, EndCombatPhase last.
    let mut sorted_actions: Vec<&LegalAction> = action_set.actions.iter().collect();
    sorted_actions.sort_by_key(|a| action_priority(a));

    for action in sorted_actions {
        if stats.nodes_visited >= ctx.node_limit {
            return;
        }
        if let Some((child_state, child_actions)) = step(state, action) {
            path.push(action.clone());
            dfs(&child_state, &child_actions, ctx, stats, path);
            path.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_BURNING_SHIELD, CARD_CHILL, CARD_COUNTERATTACK, CARD_DETERMINATION, CARD_EXPOSE,
        CARD_ICE_BOLT, CARD_IMPROVISATION, CARD_IN_NEED, CARD_MARCH, CARD_RAGE, CARD_STAMINA,
        CARD_SWIFTNESS, CARD_SWORD_OF_JUSTICE, CARD_TREMOR,
    };
    use mk_data::enemies::{
        ENEMY_CLOUD_GRIFFONS, ENEMY_CRYSTAL_SPRITES, ENEMY_CURSED_HAGS, ENEMY_DIGGERS,
        ENEMY_FIRE_ELEMENTAL, ENEMY_ORC_SKIRMISHERS, ENEMY_PROWLERS, ENEMY_WOLF_RIDERS,
    };
    use mk_data::enemy_piles::format_enemy_token_id;
    use mk_data::skills::{
        SKILL_ARYTHEA_DARK_NEGOTIATION, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE,
        SKILL_BRAEVALAR_SHAPESHIFT, SKILL_KRANG_BATTLE_HARDENED,
    };
    use mk_data::units::{UNIT_PEASANTS, UNIT_RED_CAPE_MONKS};
    use crate::setup::create_solo_game;
    use mk_types::enums::{Hero, RoundPhase};
    use mk_types::ids::{CardId, EnemyId, EnemyTokenId};
    use std::time::Instant;

    const TEST_UNIT_INSTANCE: &str = "unit_0";
    const TEST_ENEMY_ZERO: &str = "enemy_0";
    const TEST_ENEMY_ONE: &str = "enemy_1";
    const TEST_MOD_ONE: &str = "mod_1";
    const TEST_MOD_TWO: &str = "mod_2";

    fn setup_combat_state(enemy_ids: &[&str], hand: Vec<&str>) -> GameState {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.players[0].hand = hand.into_iter().map(CardId::from).collect();
        // Ensure deterministic mana dice (red + blue available) so tests
        // don't depend on RNG sequence from tile deck creation.
        state.source.dice = vec![
            mk_types::state::SourceDie {
                id: mk_types::ids::SourceDieId::from("die_0"),
                color: mk_types::enums::ManaColor::Red,
                is_depleted: false,
                taken_by_player_id: None,
            },
            mk_types::state::SourceDie {
                id: mk_types::ids::SourceDieId::from("die_1"),
                color: mk_types::enums::ManaColor::Blue,
                is_depleted: false,
                taken_by_player_id: None,
            },
            mk_types::state::SourceDie {
                id: mk_types::ids::SourceDieId::from("die_2"),
                color: mk_types::enums::ManaColor::Green,
                is_depleted: false,
                taken_by_player_id: None,
            },
        ];
        let tokens: Vec<EnemyTokenId> =
            enemy_ids.iter().map(|id| EnemyTokenId::from(*id)).collect();
        crate::combat::execute_enter_combat(
            &mut state,
            0,
            &tokens,
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state
    }

    fn replay_combat(state: &GameState, actions: &[LegalAction]) -> GameState {
        let mut replay = state.clone();
        let mut undo = UndoStack::new();
        for action in actions {
            let epoch = replay.action_epoch;
            apply_legal_action(&mut replay, &mut undo, 0, action, epoch).unwrap();
        }
        replay
    }

    fn advance_to_block(mut state: GameState) -> GameState {
        let action = enumerate_legal_actions(&state, 0)
            .actions
            .into_iter()
            .find(|action| matches!(action, LegalAction::EndCombatPhase))
            .unwrap();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut UndoStack::new(), 0, &action, epoch).unwrap();
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::Block);
        state
    }

    #[test]
    fn search_finds_optimal_for_simple_combat() {
        let state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA]);

        let result = search_combat(&state, &CombatSearchConfig::default());

        assert!(result.complete, "search should complete for simple combat");
        assert_eq!(result.fame_gained, 2, "should kill diggers (fame=2)");
        assert_eq!(result.wounds_taken, 0, "should block all damage");
        assert!(result.score > 0.0);
    }

    #[test]
    fn search_handles_no_combat() {
        let mut state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA]);
        state.combat = None;

        let result = search_combat(&state, &CombatSearchConfig::default());

        assert!(result.complete);
        assert_eq!(result.nodes_visited, 1);
    }

    #[test]
    fn search_completes_multi_enemy() {
        let state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_DIGGERS, 2)],
            vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA, CARD_MARCH, CARD_SWIFTNESS],
        );

        let config = CombatSearchConfig {
            node_limit: 100_000,
            seed_rollouts: 500,
            ..CombatSearchConfig::default()
        };
        let result = search_combat(&state, &config);

        assert!(result.complete, "2x diggers with 5 cards should complete");
        assert!(
            result.fame_gained > 0,
            "should be able to kill at least one"
        );
    }

    #[test]
    fn greedy_search_resolves_combat_within_budget() {
        let state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA]);
        let config = GreedyCombatConfig {
            node_limit: 500,
            ..GreedyCombatConfig::default()
        };

        let result = search_combat_greedy(&state, &config).unwrap();
        let replay = replay_combat(&state, &result.actions);

        assert_eq!(result.retained_transpositions, 0);
        assert!(!result.transposition_table_capped);
        assert!(result.nodes_visited <= config.node_limit);
        assert!(replay.combat.is_none(), "greedy path must finish combat");
        assert!(
            result.fame_gained > 0,
            "greedy path should not trivially concede: score={}, actions={:?}",
            result.score,
            result.actions,
        );
    }

    #[test]
    fn greedy_search_ends_ranged_siege_lethal_with_single_end_combat_phase() {
        let mut state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_PROWLERS, 1)],
            vec![],
        );
        state.players[0].combat_accumulator.attack.ranged = 5;
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 5;

        let result = search_combat_greedy(&state, &GreedyCombatConfig::default()).unwrap();
        let replay = replay_combat(&state, &result.actions);
        assert!(replay.combat.is_none(), "greedy path must exit combat");
        let end_phase_count = result
            .actions
            .iter()
            .filter(|a| matches!(a, LegalAction::EndCombatPhase))
            .count();
        assert_eq!(
            end_phase_count, 1,
            "RangedSiege full clear must end combat with a single EndCombatPhase: {:?}",
            result.actions
        );
        assert!(matches!(result.actions.last(), Some(LegalAction::EndCombatPhase)));
    }

    #[test]
    fn greedy_search_rejects_unsafe_or_exhausted_budgets() {
        let state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA]);
        let unsafe_limit = GreedyCombatConfig {
            node_limit: MAX_GREEDY_COMBAT_NODE_LIMIT + 1,
            ..GreedyCombatConfig::default()
        };
        assert_eq!(
            search_combat_greedy(&state, &unsafe_limit).unwrap_err(),
            GreedyCombatError::InvalidNodeLimit {
                requested: MAX_GREEDY_COMBAT_NODE_LIMIT + 1,
                maximum: MAX_GREEDY_COMBAT_NODE_LIMIT,
            }
        );

        let exhausted = GreedyCombatConfig {
            node_limit: 1,
            ..GreedyCombatConfig::default()
        };
        assert!(matches!(
            search_combat_greedy(&state, &exhausted),
            Err(GreedyCombatError::NodeBudgetExceeded { limit: 1, .. })
        ));
    }

    #[test]
    fn greedy_search_fails_loudly_for_unknown_enemy() {
        let mut state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA]);
        state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from("unknown_enemy");

        assert!(matches!(
            search_combat_greedy(&state, &GreedyCombatConfig::default()),
            Err(GreedyCombatError::UnknownEnemy { .. })
        ));
    }

    #[test]
    fn poison_projection_counts_each_discard_wound() {
        let mut state = advance_to_block(setup_combat_state(&[&format_enemy_token_id(ENEMY_CURSED_HAGS, 1)], Vec::new()));
        state.players[0].armor = 2;
        state.players[0].combat_accumulator.block_elements.physical = 3;

        let resolved = replay_combat(&state, &[LegalAction::EndCombatPhase]);
        let wounds = &resolved.players[0].wounds_received_this_turn;
        let weights = CombatEvalWeights::default();
        let total = f64::from(wounds.hand + wounds.discard);
        assert_eq!(total, 4.0);
        assert_eq!(projected_incoming_damage_cost(&state, &weights), total * weights.wound);
        assert_eq!(projected_avoided_damage_cost(&state, &weights), total * weights.wound);
    }

    #[test]
    fn greedy_combines_two_actions_for_a_complete_block() {
        let state = advance_to_block(setup_combat_state(
            &[&format_enemy_token_id(ENEMY_WOLF_RIDERS, 1)],
            vec![
                CARD_RAGE,
                CARD_DETERMINATION,
                CARD_STAMINA,
                CARD_MARCH,
                CARD_SWIFTNESS,
                CARD_IMPROVISATION,
            ],
        ));

        let result = search_combat_greedy(&state, &GreedyCombatConfig::default()).unwrap();

        assert!(
            result
                .actions
                .iter()
                .any(|action| matches!(action, LegalAction::DeclareBlock { .. })),
            "greedy should combine powered Determination with a sideways block contribution: {:?}",
            result.actions,
        );
        assert_eq!(result.wounds_taken, 0);
    }

    #[test]
    fn greedy_avoids_infeasible_multi_enemy_attack_set() {
        let state = advance_to_block(setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_WOLF_RIDERS, 1), &format_enemy_token_id(ENEMY_ORC_SKIRMISHERS, 1)],
            vec![
                CARD_RAGE,
                CARD_DETERMINATION,
                CARD_STAMINA,
                CARD_MARCH,
                CARD_SWIFTNESS,
                CARD_IMPROVISATION,
            ],
        ));

        let result = search_combat_greedy(&state, &GreedyCombatConfig::default()).unwrap();

        assert!(
            result.fame_gained > 0,
            "greedy should defeat a feasible subset instead of selecting every target: {:?}",
            result.actions,
        );
    }

    #[test]
    fn greedy_avoids_infeasible_ranged_target_set() {
        let mut state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)],
            vec![
                CARD_SWIFTNESS,
                CARD_RAGE,
                CARD_DETERMINATION,
                CARD_STAMINA,
                CARD_MARCH,
            ],
        );
        state.source.dice[2].color = mk_types::enums::ManaColor::White;

        let result = search_combat_greedy(&state, &GreedyCombatConfig::default()).unwrap();
        let first_resolution = result
            .actions
            .iter()
            .position(|action| matches!(action, LegalAction::ResolveAttack));
        let first_phase_end = result
            .actions
            .iter()
            .position(|action| matches!(action, LegalAction::EndCombatPhase));

        assert!(
            first_resolution.zip(first_phase_end).is_some_and(
                |(resolution_index, phase_end_index)| resolution_index < phase_end_index
            ),
            "greedy should resolve a feasible ranged subset before ending the phase: {:?}",
            result.actions,
        );
        assert_eq!(result.wounds_taken, 0);
    }

    #[test]
    fn ranged_target_guard_respects_elemental_resistance() {
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_FIRE_ELEMENTAL, 1)], vec![CARD_ICE_BOLT]);
        state.players[0]
            .combat_accumulator
            .attack
            .ranged_elements
            .fire = 5;
        let action = LegalAction::SubsetSelect { index: 0 };
        let (selected_state, _) = step(&state, &action).unwrap();

        assert!(
            selects_infeasible_attack_targets(&action, &selected_state),
            "Fire 5 plus a possible Ice 3 has raw attack 8, but only 5 effective attack against the Fire-resistant armor-6 target"
        );
    }

    #[test]
    fn greedy_target_guard_rejects_infeasible_attack_with_influence_scaling() {
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 2)], vec![CARD_IN_NEED]);
        state.players[0].combat_accumulator.attack.ranged_elements.physical = 3;
        let combat = state.combat.as_mut().unwrap();
        combat.declared_attack_targets = Some(vec![TEST_ENEMY_ZERO.into(), TEST_ENEMY_ONE.into()]);
        combat.declared_attack_type = Some(CombatType::Ranged);
        assert!(selects_infeasible_attack_targets(&LegalAction::SubsetConfirm, &state));
    }

    #[test]
    fn greedy_target_guard_allows_counterattack_scaled_by_blocked_enemy() {
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_COUNTERATTACK]);
        for die in &mut state.source.dice {
            die.is_depleted = true;
        }
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        combat.enemies[0].is_blocked = true;
        combat.declared_attack_targets = Some(vec![TEST_ENEMY_ZERO.into()]);
        combat.declared_attack_type = Some(CombatType::Melee);
        assert!(!selects_infeasible_attack_targets(&LegalAction::SubsetConfirm, &state));
    }

    #[test]
    fn ranged_target_guard_requires_siege_against_fortified_targets() {
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_SWIFTNESS]);
        state.players[0]
            .combat_accumulator
            .attack
            .ranged_elements
            .physical = 3;
        let action = LegalAction::SubsetSelect { index: 0 };
        let (selected_state, _) = step(&state, &action).unwrap();

        assert!(
            selects_infeasible_attack_targets(&action, &selected_state),
            "ranged attack cannot defeat a fortified target even when its raw value meets armor"
        );
    }

    /// Manual, intentionally ignored accuracy/speed smoke comparison.
    #[test]
    #[ignore = "manual greedy-vs-Oracle comparison"]
    fn greedy_vs_oracle_accuracy_speed_report() {
        let cases = [
            advance_to_block(setup_combat_state(
                &[&format_enemy_token_id(ENEMY_DIGGERS, 1)],
                vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA],
            )),
            advance_to_block(setup_combat_state(
                &[&format_enemy_token_id(ENEMY_PROWLERS, 1)],
                vec![CARD_SWIFTNESS, CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA],
            )),
            advance_to_block(setup_combat_state(
                &[&format_enemy_token_id(ENEMY_CRYSTAL_SPRITES, 1)],
                vec![CARD_SWIFTNESS, CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA],
            )),
            advance_to_block(setup_combat_state(
                &[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_DIGGERS, 2)],
                vec![CARD_RAGE, CARD_DETERMINATION, CARD_STAMINA, CARD_MARCH, CARD_SWIFTNESS],
            )),
        ];
        let oracle_config = CombatSearchConfig {
            node_limit: 1_000_000,
            seed_rollouts: 500,
            ..CombatSearchConfig::default()
        };
        let greedy_config = GreedyCombatConfig::default();

        let oracle_start = Instant::now();
        let oracle_results: Vec<_> = cases
            .iter()
            .map(|state| search_combat(state, &oracle_config))
            .collect();
        let oracle_elapsed = oracle_start.elapsed();

        let greedy_start = Instant::now();
        let greedy_results: Vec<_> = cases
            .iter()
            .map(|state| search_combat_greedy(state, &greedy_config).unwrap())
            .collect();
        let greedy_elapsed = greedy_start.elapsed();

        let action_matches = oracle_results
            .iter()
            .zip(&greedy_results)
            .filter(|(oracle, greedy)| oracle.actions.first() == greedy.actions.first())
            .count();
        let mean_absolute_score_error = oracle_results
            .iter()
            .zip(&greedy_results)
            .map(|(oracle, greedy)| (oracle.score - greedy.score).abs())
            .sum::<f64>()
            / cases.len() as f64;
        let speed_ratio = oracle_elapsed.as_secs_f64() / greedy_elapsed.as_secs_f64();

        for (index, (oracle, greedy)) in oracle_results.iter().zip(&greedy_results).enumerate() {
            eprintln!(
                "case={index}: oracle_first={:?}, greedy_first={:?}, oracle_score={:.0}, greedy_score={:.0}, greedy_nodes={}",
                oracle.actions.first(),
                greedy.actions.first(),
                oracle.score,
                greedy.score,
                greedy.nodes_visited,
            );
        }

        eprintln!(
            "greedy-vs-oracle: action_matches={action_matches}/{}, mean_absolute_terminal_score_error={mean_absolute_score_error:.2}, oracle_elapsed={oracle_elapsed:?}, greedy_elapsed={greedy_elapsed:?}, speed_ratio={speed_ratio:.1}x",
            cases.len(),
        );
    }

    #[test]
    fn transposition_key_distinguishes_equal_sized_target_subsets() {
        let mut s1 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_RAGE]);
        let mut s2 = s1.clone();
        s1.combat.as_mut().unwrap().declared_attack_targets =
            Some(vec![mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ZERO)]);
        s2.combat.as_mut().unwrap().declared_attack_targets =
            Some(vec![mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ONE)]);

        assert_ne!(
            combat_transposition_key(&s1),
            combat_transposition_key(&s2),
            "equal-sized target subsets targeting different enemies must have distinct keys"
        );
    }

    #[test]
    fn transposition_key_distinguishes_equal_sized_modifier_lists() {
        use mk_types::ids::ModifierId;
        use mk_types::modifier::{
            ActiveModifier, EnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
            ModifierSource,
        };

        let mut s1 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_RAGE]);
        let mut s2 = s1.clone();
        let player_id = s1.players[0].id.clone();

        s1.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_ONE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RAGE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ZERO.to_string(),
            },
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Armor,
                amount: -1,
                minimum: 1,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        });
        s2.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_TWO),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RAGE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ONE.to_string(),
            },
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Armor,
                amount: -2,
                minimum: 1,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });

        assert_ne!(
            combat_transposition_key(&s1),
            combat_transposition_key(&s2),
            "equal-sized modifier lists with different scopes/effects must have distinct keys"
        );
    }

    #[test]
    fn transposition_key_distinguishes_pending_choices_and_hand_order() {
        use mk_types::effect::CardEffect;
        use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};

        let mut s1 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_MARCH]);
        let mut s2 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_MARCH, CARD_RAGE]);

        s1.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_IMPROVISATION)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::GainBlock {
                amount: 3,
                element: mk_types::enums::Element::Physical,
            }],
            continuation: Vec::new(),
            resolution: ChoiceResolution::DiscardThenContinue {
                eligible_indices: vec![0],
                destination: mk_types::enums::HandCardDestination::Discard,
            },
            movement_bonus_applied: false,
        }));
        s2.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_IMPROVISATION)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::GainBlock {
                amount: 3,
                element: mk_types::enums::Element::Physical,
            }],
            continuation: Vec::new(),
            resolution: ChoiceResolution::DiscardThenContinue {
                eligible_indices: vec![0],
                destination: mk_types::enums::HandCardDestination::Discard,
            },
            movement_bonus_applied: false,
        }));

        assert_ne!(
            combat_transposition_key(&s1),
            combat_transposition_key(&s2),
            "pending choice referencing hand_index 0 must preserve hand order"
        );
        assert_ne!(
            combat_transposition_key_with_root(&s1, &s1),
            combat_transposition_key_with_root(&s2, &s1),
            "root-relative keys must preserve hand order for positional discards"
        );

        let mut s3 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_MARCH]);
        let mut s4 = s3.clone();
        s3.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_RAGE)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::GainAttack {
                amount: 2,
                combat_type: CombatType::Melee,
                element: mk_types::enums::Element::Physical,
            }],
            continuation: Vec::new(),
            resolution: ChoiceResolution::Standard,
            movement_bonus_applied: false,
        }));
        s4.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(CARD_DETERMINATION)),
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::GainBlock {
                amount: 2,
                element: mk_types::enums::Element::Physical,
            }],
            continuation: Vec::new(),
            resolution: ChoiceResolution::Standard,
            movement_bonus_applied: false,
        }));

        assert_ne!(
            combat_transposition_key(&s3),
            combat_transposition_key(&s4),
            "different pending choices must have distinct keys"
        );
    }

    #[test]
    fn transposition_key_distinguishes_unit_readiness() {
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        let mut s1 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE]);
        s1.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        let mut s2 = s1.clone();
        s2.players[0].units[0].state = UnitState::Spent;

        assert_ne!(
            combat_transposition_key(&s1),
            combat_transposition_key(&s2),
            "unit readiness (Ready vs Spent) must produce distinct keys"
        );
    }

    #[test]
    fn transposition_key_distinguishes_combat_pools_resources_and_cooldowns() {
        let base = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE]);

        let mut with_phys_attack = base.clone();
        with_phys_attack.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .physical = 3;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_phys_attack)
        );

        let mut with_ranged_phys = base.clone();
        with_ranged_phys.players[0]
            .combat_accumulator
            .attack
            .ranged_elements
            .physical = 2;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_ranged_phys)
        );

        let mut with_siege_cf = base.clone();
        with_siege_cf.players[0]
            .combat_accumulator
            .attack
            .siege_elements
            .cold_fire = 2;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_siege_cf)
        );

        let mut with_block_phys = base.clone();
        with_block_phys.players[0]
            .combat_accumulator
            .block_elements
            .physical = 2;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_block_phys)
        );

        let mut with_swift_block = base.clone();
        with_swift_block.players[0]
            .combat_accumulator
            .swift_block_elements
            .ice = 2;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_swift_block)
        );

        let mut with_move = base.clone();
        with_move.players[0].move_points = 2;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_move)
        );

        let mut with_influence = base.clone();
        with_influence.players[0].influence_points = 2;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_influence)
        );

        let mut with_healing = base.clone();
        with_healing.players[0].healing_points = 1;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_healing)
        );

        let mut with_cumbersome = base.clone();
        with_cumbersome
            .combat
            .as_mut()
            .unwrap()
            .cumbersome_reductions
            .insert(TEST_ENEMY_ZERO.to_string(), 1);
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_cumbersome)
        );

        let mut with_cumbersome_per_attack = base.clone();
        with_cumbersome_per_attack
            .combat
            .as_mut()
            .unwrap()
            .cumbersome_attack_reductions
            .entry(TEST_ENEMY_ZERO.to_string())
            .or_default()
            .insert(0, 1);
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_cumbersome_per_attack)
        );

        let mut with_cooldown = base.clone();
        with_cooldown.players[0]
            .skill_cooldowns
            .used_this_combat
            .push(mk_types::ids::SkillId::from(SKILL_ARYTHEA_DARK_NEGOTIATION));
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_cooldown)
        );

        let mut with_die_color = base.clone();
        with_die_color.source.dice[0].color = mk_types::enums::ManaColor::White;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_die_color)
        );

        let mut with_token_restriction = base.clone();
        with_token_restriction.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: mk_types::enums::ManaColor::Blue,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let mut with_token_restricted = with_token_restriction.clone();
        with_token_restricted.players[0].pure_mana[0].cannot_power_spells = true;
        assert_ne!(
            combat_transposition_key(&with_token_restriction),
            combat_transposition_key(&with_token_restricted)
        );

        let unrestricted_blue = mk_types::state::ManaToken {
            color: mk_types::enums::ManaColor::Blue,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        };
        let restricted_blue = mk_types::state::ManaToken {
            color: mk_types::enums::ManaColor::Blue,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: true,
        };
        let mut restricted_first = base.clone();
        restricted_first.players[0].pure_mana =
            vec![restricted_blue.clone(), unrestricted_blue.clone()];
        let mut unrestricted_first = base.clone();
        unrestricted_first.players[0].pure_mana = vec![unrestricted_blue, restricted_blue];
        assert_ne!(
            combat_transposition_key(&restricted_first),
            combat_transposition_key(&unrestricted_first),
            "restricted token order affects which token a non-spell payment consumes first"
        );

        let mut with_rng = base.clone();
        with_rng.rng.counter += 1;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_rng)
        );

        let mut at_night = base.clone();
        at_night.time_of_day = mk_types::enums::TimeOfDay::Night;
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&at_night),
            "standalone transposition key must distinguish Day vs Night mana rules"
        );

        let mut with_tokens_mutated = base.clone();
        with_tokens_mutated
            .enemy_tokens
            .green_draw
            .push(EnemyTokenId::from(format_enemy_token_id(ENEMY_ORC_SKIRMISHERS, 1)));
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_tokens_mutated)
        );
        assert_ne!(
            combat_transposition_key_with_root(&base, &base),
            combat_transposition_key_with_root(&with_tokens_mutated, &base)
        );
    }

    #[test]
    fn transposition_key_preserves_target_order_and_canonicalizes_independent_modifiers() {
        use mk_types::ids::ModifierId;
        use mk_types::modifier::{
            ActiveModifier, EnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
            ModifierSource,
        };

        let mut t1 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_RAGE]);
        let mut t2 = t1.clone();
        t1.combat.as_mut().unwrap().declared_attack_targets = Some(vec![
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ZERO),
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ONE),
        ]);
        t2.combat.as_mut().unwrap().declared_attack_targets = Some(vec![
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ONE),
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ZERO),
        ]);
        assert_ne!(
            combat_transposition_key(&t1),
            combat_transposition_key(&t2),
            "declared target order must be preserved because auto_assign_defend is order-sensitive"
        );

        let base = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_RAGE]);
        let player_id = base.players[0].id.clone();
        let mod_a = ActiveModifier {
            id: ModifierId::from(TEST_MOD_ONE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_CHILL),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ZERO.to_string(),
            },
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Armor,
                amount: -1,
                minimum: 1,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        let mod_b = ActiveModifier {
            id: ModifierId::from(TEST_MOD_TWO),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_EXPOSE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ONE.to_string(),
            },
            effect: ModifierEffect::RemoveFireResistance,
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        let mut m1 = base.clone();
        m1.active_modifiers.push(mod_a.clone());
        m1.active_modifiers.push(mod_b.clone());
        let mut m2 = base.clone();
        m2.active_modifiers.push(mod_b);
        m2.active_modifiers.push(mod_a);
        assert_eq!(
            combat_transposition_key(&m1),
            combat_transposition_key(&m2),
            "independent modifiers pushed in different order must share a transposition key"
        );

        let bonus_a = ActiveModifier {
            id: ModifierId::from(TEST_MOD_ONE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RAGE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AttackBlockCardBonus {
                attack_bonus: 2,
                block_bonus: 0,
                ranged_siege_attack_bonus: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        let bonus_b = ActiveModifier {
            id: ModifierId::from(TEST_MOD_TWO),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_DETERMINATION),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AttackBlockCardBonus {
                attack_bonus: 4,
                block_bonus: 0,
                ranged_siege_attack_bonus: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        let mut c1 = base.clone();
        c1.active_modifiers.push(bonus_a.clone());
        c1.active_modifiers.push(bonus_b.clone());
        let mut c2 = base.clone();
        c2.active_modifiers.push(bonus_b);
        c2.active_modifiers.push(bonus_a);
        assert_ne!(
            combat_transposition_key(&c1),
            combat_transposition_key(&c2),
            "multiple consumable AttackBlockCardBonus modifiers depend on order"
        );

        let bs_attack = ActiveModifier {
            id: ModifierId::from(TEST_MOD_ONE),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BURNING_SHIELD),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::BurningShieldActive {
                mode: mk_types::modifier::BurningShieldMode::Attack,
                block_value: 4,
                attack_value: 4,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        let bs_destroy = ActiveModifier {
            id: ModifierId::from(TEST_MOD_TWO),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_BURNING_SHIELD),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::BurningShieldActive {
                mode: mk_types::modifier::BurningShieldMode::Destroy,
                block_value: 4,
                attack_value: 4,
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        };
        let mut b1 = base.clone();
        b1.active_modifiers.push(bs_attack.clone());
        b1.active_modifiers.push(bs_destroy.clone());
        let mut b2 = base;
        b2.active_modifiers.push(bs_destroy);
        b2.active_modifiers.push(bs_attack);
        assert_ne!(
            combat_transposition_key(&b1),
            combat_transposition_key(&b2),
            "competing BurningShieldActive modifiers depend on order"
        );
    }

    #[test]
    fn transposition_key_and_replay_cache_hash_serve_distinct_roles() {
        let state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1)],
            vec![CARD_RAGE, CARD_DETERMINATION, CARD_MARCH],
        );
        let rage_first = replay_combat(
            &state,
            &[
                LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: CardId::from(CARD_RAGE),
                    sideways_as: SidewaysAs::Attack,
                },
                LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: CardId::from(CARD_DETERMINATION),
                    sideways_as: SidewaysAs::Attack,
                },
            ],
        );
        let det_first = replay_combat(
            &state,
            &[
                LegalAction::PlayCardSideways {
                    hand_index: 1,
                    card_id: CardId::from(CARD_DETERMINATION),
                    sideways_as: SidewaysAs::Attack,
                },
                LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: CardId::from(CARD_RAGE),
                    sideways_as: SidewaysAs::Attack,
                },
            ],
        );

        assert!(!rage_first.players[0].pending.has_active());
        assert!(!det_first.players[0].pending.has_active());
        assert_eq!(
            combat_transposition_key_with_root(&rage_first, &state),
            combat_transposition_key_with_root(&det_first, &state),
            "permutation-equivalent card plays should collapse in the DFS transposition key"
        );
        assert_ne!(
            combat_resolution_cache_hash(&rage_first).unwrap(),
            combat_resolution_cache_hash(&det_first).unwrap(),
            "replay-safe resolution cache hash must stay distinct when play_area order differs"
        );

        let reordered_hand = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1)],
            vec![CARD_DETERMINATION, CARD_RAGE, CARD_MARCH],
        );
        assert_ne!(
            combat_transposition_key(&state),
            combat_transposition_key(&reordered_hand),
            "standalone transposition keys must preserve hand order for positional discards like powered Stout Resolve"
        );
        assert_eq!(
            combat_transposition_key_with_root(&state, &state),
            combat_transposition_key_with_root(&reordered_hand, &state),
            "root-relative DFS key canonicalizes hand order when no positional discard card or active pending exists"
        );

        let stout_a = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1)],
            vec![CARD_STOUT_RESOLVE, CARD_MARCH, CARD_RAGE],
        );
        let stout_b = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1)],
            vec![CARD_STOUT_RESOLVE, CARD_RAGE, CARD_MARCH],
        );
        assert_ne!(
            combat_transposition_key(&stout_a),
            combat_transposition_key(&stout_b),
            "standalone key must preserve hand order when stout_resolve is present"
        );
        assert_ne!(
            combat_transposition_key_with_root(&stout_a, &stout_a),
            combat_transposition_key_with_root(&stout_b, &stout_a),
            "root-relative key must also preserve hand order when stout_resolve is in hand"
        );

        let mut next_turn = state.clone();
        next_turn.turn_number += 1;
        assert_ne!(
            combat_transposition_key(&state),
            combat_transposition_key(&next_turn),
            "standalone key must distinguish turn_number for solo interactive skill return window"
        );

        let mut announced_round_end = state.clone();
        announced_round_end.end_of_round_announced_by = Some(state.players[0].id.clone());
        assert_ne!(
            combat_transposition_key(&state),
            combat_transposition_key(&announced_round_end),
            "standalone key must distinguish end_of_round_announced_by for ReturnInteractiveSkill legality"
        );

        let prayer_turn_0 = mk_types::state::InteractiveSkillPlacement {
            skill_id: mk_types::ids::SkillId::from(mk_data::skills::SKILL_NOROWAS_PRAYER_OF_WEATHER),
            owner_id: state.players[0].id.clone(),
            placement_turn: 0,
            payload: mk_types::state::InteractiveSkillPayload::PrayerOfWeather,
        };
        let prayer_turn_1 = mk_types::state::InteractiveSkillPlacement {
            placement_turn: 1,
            ..prayer_turn_0.clone()
        };
        let overload_red = mk_types::state::InteractiveSkillPlacement {
            skill_id: mk_types::ids::SkillId::from(mk_data::skills::SKILL_TOVAK_MANA_OVERLOAD),
            owner_id: state.players[0].id.clone(),
            placement_turn: 0,
            payload: mk_types::state::InteractiveSkillPayload::ManaOverload {
                marked_color: mk_types::enums::ManaColor::Red,
            },
        };
        let overload_blue = mk_types::state::InteractiveSkillPlacement {
            payload: mk_types::state::InteractiveSkillPayload::ManaOverload {
                marked_color: mk_types::enums::ManaColor::Blue,
            },
            ..overload_red.clone()
        };

        let mut with_prayer_t0 = state.clone();
        with_prayer_t0.interactive_skill_center.push(prayer_turn_0.clone());
        let mut with_prayer_t1 = state.clone();
        with_prayer_t1.interactive_skill_center.push(prayer_turn_1);
        assert_ne!(
            combat_transposition_key(&state),
            combat_transposition_key(&with_prayer_t0),
            "key must distinguish empty vs populated interactive_skill_center"
        );
        assert_ne!(
            combat_transposition_key(&with_prayer_t0),
            combat_transposition_key(&with_prayer_t1),
            "key must distinguish interactive skill placement_turn"
        );
        assert_ne!(
            combat_transposition_key_with_root(&with_prayer_t0, &state),
            combat_transposition_key_with_root(&with_prayer_t1, &state),
            "root-relative key must distinguish interactive skill placement_turn"
        );

        let mut with_overload_red = state.clone();
        with_overload_red.interactive_skill_center.push(overload_red.clone());
        let mut with_overload_blue = state.clone();
        with_overload_blue.interactive_skill_center.push(overload_blue);
        assert_ne!(
            combat_transposition_key(&with_overload_red),
            combat_transposition_key(&with_overload_blue),
            "key must distinguish interactive skill payload values"
        );

        let mut order_ab = state.clone();
        order_ab.interactive_skill_center = vec![prayer_turn_0.clone(), overload_red.clone()];
        let mut order_ba = state.clone();
        order_ba.interactive_skill_center = vec![overload_red, prayer_turn_0];
        assert_eq!(
            combat_transposition_key(&order_ab),
            combat_transposition_key(&order_ba),
            "key must canonicalize interactive_skill_center order"
        );
        assert_eq!(
            combat_transposition_key_with_root(&order_ab, &order_ab),
            combat_transposition_key_with_root(&order_ba, &order_ab),
            "root-relative key must canonicalize interactive_skill_center order"
        );

        let mut with_wolfs_howl = with_prayer_t0.clone();
        with_wolfs_howl.interactive_skill_center[0].payload =
            mk_types::state::InteractiveSkillPayload::WolfsHowl;
        assert_ne!(
            combat_transposition_key(&with_prayer_t0),
            combat_transposition_key(&with_wolfs_howl),
            "key must distinguish WolfsHowl payload tag independently of skill_id"
        );

        let mut with_source_return_0 = state.clone();
        with_source_return_0
            .pending_source_opening_returns
            .push(mk_types::state::ReturnedSourceOpening {
                owner_id: state.players[0].id.clone(),
                returning_player_id: state.players[0].id.clone(),
                used_die_count_at_return: 0,
            });
        let mut with_source_return_1 = state.clone();
        with_source_return_1
            .pending_source_opening_returns
            .push(mk_types::state::ReturnedSourceOpening {
                owner_id: state.players[0].id.clone(),
                returning_player_id: state.players[0].id.clone(),
                used_die_count_at_return: 1,
            });
        assert_ne!(
            combat_transposition_key(&state),
            combat_transposition_key(&with_source_return_0),
            "key must distinguish empty vs populated pending_source_opening_returns"
        );
        assert_ne!(
            combat_transposition_key(&with_source_return_0),
            combat_transposition_key(&with_source_return_1),
            "key must distinguish used_die_count_at_return in pending_source_opening_returns"
        );
    }

    #[test]
    fn oracle_scores_every_level_a_leader_attack_marks_and_keys_on_shield_marks() {
        use crate::combat::{execute_enter_combat_entries, CombatEnemyEntry};
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_types::enums::{CombatPhase, Faction};
        use mk_types::ids::PlayerId;
        use mk_types::state::FactionLeaderState;

        // Dark Crusader level 5: Armor 4 per level, 3 Fame per level, no resistances.
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        state.combat = None;
        execute_enter_combat_entries(
            &mut state,
            0,
            &[CombatEnemyEntry::faction_leader(Faction::DarkCrusaders, 5, None, true)],
            false,
            None,
            Default::default(),
        )
        .unwrap();
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let attack = &mut state.players[0].combat_accumulator.attack;
        attack.normal = 8;
        attack.normal_elements.physical = 8;

        let weights = CombatEvalWeights::default();
        let config = CombatSearchConfig {
            node_limit: 50_000,
            seed_rollouts: 0,
            ..CombatSearchConfig::default()
        };
        let pre = PreCombatSnapshot::from_state(&state);
        let bound = upper_bound(&state, &pre, 0, &weights);
        let result = search_combat(&state, &config);
        assert_eq!(result.fame_gained, 6, "8 Attack marks two Armor-4 levels");
        assert!(bound >= result.score, "bound {bound} must cover score {}", result.score);

        // Same dial in every state; only the marks differ, and equal-sized mark maps with
        // different levels or owners must not collide.
        let keyed_by_marks = |level: u8, owner: &str| {
            let mut variant = state.clone();
            variant.faction_leaders.insert(
                Faction::DarkCrusaders,
                FactionLeaderState {
                    faction: Faction::DarkCrusaders,
                    initial_level: 5,
                    current_level: 5,
                    marked_levels: [(level, PlayerId::from(owner))].into(),
                    position: None,
                    defeated: false,
                },
            );
            combat_transposition_key(&variant)
        };
        let base = keyed_by_marks(5, "player_0");
        assert_eq!(base, keyed_by_marks(5, "player_0"));
        assert_ne!(base, keyed_by_marks(4, "player_0"), "mark level must be keyed");
        assert_ne!(base, keyed_by_marks(5, "player_1"), "mark owner must be keyed");

        let mut locked = state.clone();
        locked
            .combat
            .as_mut()
            .unwrap()
            .faction_leader_attacked_in_phase
            .insert(("enemy_0".into(), PlayerId::from("player_0")));
        assert_ne!(combat_transposition_key(&state), combat_transposition_key(&locked));
    }

    #[test]
    fn upper_bound_accounts_for_eligible_ritual_of_pain_and_mana_overload_in_center() {
        use mk_data::cards::CARD_WOUND;
        use mk_data::enemies::ENEMY_CURSED_HAGS;
        use mk_data::skills::{SKILL_ARYTHEA_RITUAL_OF_PAIN, SKILL_TOVAK_MANA_OVERLOAD};
        use mk_types::enums::{CombatPhase, ManaColor};
        use mk_types::ids::SkillId;
        use mk_types::state::{
            InteractiveSkillPayload, InteractiveSkillPlacement, ManaToken, ManaTokenSource,
        };

        let weights = CombatEvalWeights::default();
        let config = CombatSearchConfig {
            node_limit: 50_000,
            seed_rollouts: 0,
            ..CombatSearchConfig::default()
        };

        // 1. Solo Turn 1 Attack phase: Ritual of Pain in center (placed Turn 0), only a Wound in hand
        //    vs Prowlers (armor 3, fame 2). Returning Ritual of Pain lets the Wound play sideways for +3 Attack.
        let mut ritual_state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_WOUND]);
        ritual_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        ritual_state.turn_number = 1;
        let ritual_id = SkillId::from(SKILL_ARYTHEA_RITUAL_OF_PAIN);
        ritual_state.players[0].skills = vec![ritual_id.clone()];
        ritual_state.players[0]
            .skill_cooldowns
            .used_this_round
            .push(ritual_id.clone());
        ritual_state.players[0]
            .skill_flip_state
            .flipped_skills
            .push(ritual_id.clone());
        ritual_state
            .interactive_skill_center
            .push(InteractiveSkillPlacement {
                skill_id: ritual_id,
                owner_id: ritual_state.players[0].id.clone(),
                placement_turn: 0,
                payload: InteractiveSkillPayload::RitualOfPain,
            });
        let ritual_pre = PreCombatSnapshot::from_state(&ritual_state);
        let ritual_ub = upper_bound(&ritual_state, &ritual_pre, 2, &weights);
        let ritual_res = search_combat(&ritual_state, &config);
        assert!(
            ritual_ub >= ritual_res.score,
            "upper_bound ({ritual_ub}) must be >= achievable score ({}) with RitualOfPain in center",
            ritual_res.score
        );
        assert_eq!(ritual_res.fame_gained, 2);

        // 2. Solo Turn 1 Attack phase: Mana Overload (Red) in center (placed Turn 0) + Rage + Red mana
        //    vs Cursed Hags (armor 5, fame 3). Powered Rage (4) + Mana Overload (+4) = 8 >= 5.
        let mut overload_state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_CURSED_HAGS, 1)],
            vec![CARD_RAGE],
        );
        overload_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        overload_state.turn_number = 1;
        overload_state.source.dice.clear();
        overload_state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let overload_id = SkillId::from(SKILL_TOVAK_MANA_OVERLOAD);
        overload_state.players[0].skills = vec![overload_id.clone()];
        overload_state.players[0]
            .skill_cooldowns
            .used_this_round
            .push(overload_id.clone());
        overload_state.players[0]
            .skill_flip_state
            .flipped_skills
            .push(overload_id.clone());
        overload_state
            .interactive_skill_center
            .push(InteractiveSkillPlacement {
                skill_id: overload_id,
                owner_id: overload_state.players[0].id.clone(),
                placement_turn: 0,
                payload: InteractiveSkillPayload::ManaOverload {
                    marked_color: ManaColor::Red,
                },
            });
        let overload_pre = PreCombatSnapshot::from_state(&overload_state);
        let overload_ub = upper_bound(&overload_state, &overload_pre, 3, &weights);
        let overload_res = search_combat(&overload_state, &config);
        assert!(
            overload_ub >= overload_res.score,
            "upper_bound ({overload_ub}) must be >= achievable score ({}) with ManaOverload in center",
            overload_res.score
        );
        assert_eq!(overload_res.fame_gained, 3);

        // 3. Solo Turn 1 Attack phase: WolfsHowl in center (placed Turn 0) + 2 sideways Attack-1
        //    cards (max_attack = 2 < 3) vs Prowlers (armor 3, fame 2).
        //    Returning WolfsHowl reduces Prowlers armor 3 -> 2 so the 2 sideways plays defeat it.
        let mut howl_state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_PROWLERS, 1)],
            vec![CARD_MARCH, CARD_MARCH],
        );
        howl_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        howl_state.turn_number = 1;
        howl_state.source.dice.clear();
        let howl_id = SkillId::from(mk_data::skills::SKILL_WOLFHAWK_WOLFS_HOWL);
        howl_state.players[0].skills = vec![howl_id.clone()];
        howl_state.players[0]
            .skill_cooldowns
            .used_this_round
            .push(howl_id.clone());
        howl_state.players[0]
            .skill_flip_state
            .flipped_skills
            .push(howl_id.clone());
        howl_state
            .interactive_skill_center
            .push(InteractiveSkillPlacement {
                skill_id: howl_id,
                owner_id: howl_state.players[0].id.clone(),
                placement_turn: 0,
                payload: InteractiveSkillPayload::WolfsHowl,
            });
        let howl_pre = PreCombatSnapshot::from_state(&howl_state);
        let howl_ub = upper_bound(&howl_state, &howl_pre, 2, &weights);
        let howl_res = search_combat(&howl_state, &config);
        assert!(
            howl_ub >= howl_res.score,
            "upper_bound ({howl_ub}) must be >= achievable score ({}) with WolfsHowl in center",
            howl_res.score
        );
        assert_eq!(howl_res.fame_gained, 2);

        // 4. Solo Turn 1 AssignDamage phase with a blocked enemy and 2 sideways Attack-1 cards (max_attack=2 < 3):
        //    EndCombatPhase advances to Attack, where WolfsHowl becomes returnable and reduces Prowlers armor 3 -> 2.
        let mut howl_assign_state = howl_state.clone();
        {
            let combat = howl_assign_state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            combat.enemies[0].is_blocked = true;
        }
        let howl_assign_pre = PreCombatSnapshot::from_state(&howl_assign_state);
        let howl_assign_ub = upper_bound(&howl_assign_state, &howl_assign_pre, 2, &weights);
        let howl_assign_res = search_combat(&howl_assign_state, &config);
        assert!(
            howl_assign_ub >= howl_assign_res.score,
            "upper_bound ({howl_assign_ub}) in AssignDamage must be >= achievable Attack-phase score ({}) with WolfsHowl in center",
            howl_assign_res.score
        );
        assert_eq!(howl_assign_res.fame_gained, 2);
    }

    #[test]
    fn complete_search_with_transpositions_matches_no_transposition_baseline() {
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        let config = CombatSearchConfig {
            node_limit: 200_000,
            seed_rollouts: 0,
            ..CombatSearchConfig::default()
        };

        let simple = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION]);

        let multi_enemy = advance_to_block(setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)],
            vec![CARD_RAGE, CARD_DETERMINATION, CARD_SWIFTNESS],
        ));

        let with_modifiers = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1), &format_enemy_token_id(ENEMY_PROWLERS, 1)],
            vec![CARD_CHILL, CARD_TREMOR, CARD_RAGE],
        );

        let with_pending_choices = advance_to_block(setup_combat_state(
            &[&format_enemy_token_id(ENEMY_DIGGERS, 1)],
            vec![CARD_IMPROVISATION, CARD_RAGE, CARD_DETERMINATION],
        ));

        let mut with_unit =
            advance_to_block(setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_MARCH]));
        with_unit.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let mut with_lethal_unit = advance_to_block(setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![]));
        with_lethal_unit.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
            unit_id: UnitId::from(UNIT_RED_CAPE_MONKS),
            level: 2,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let cases = [
            ("simple", simple, true),
            ("multi_enemy_target_subsets", multi_enemy, true),
            ("modifier_cards", with_modifiers, true),
            ("pending_choices", with_pending_choices, true),
            ("unit_readiness", with_unit, true),
            ("unit_lethal_attack_bound", with_lethal_unit, false),
        ];

        for (name, state, expect_transpositions) in &cases {
            let pre = PreCombatSnapshot::from_state(state);

            let base_start = Instant::now();
            let base = search_combat_unpruned_reference(state, &config);
            let base_elapsed = base_start.elapsed();

            let opt_start = Instant::now();
            let opt = search_combat(state, &config);
            let opt_elapsed = opt_start.elapsed();

            assert!(base.complete, "{name}: baseline search did not complete");
            assert!(opt.complete, "{name}: transposition search did not complete");
            assert_eq!(
                opt.score, base.score,
                "{name}: transposition score {} != baseline score {}",
                opt.score, base.score
            );
            assert_eq!(opt.fame_gained, base.fame_gained, "{name}: fame mismatch");
            assert_eq!(
                opt.wounds_taken, base.wounds_taken,
                "{name}: wounds mismatch"
            );
            if *expect_transpositions {
                assert!(
                    opt.transpositions > 0,
                    "{name}: expected transposition hits > 0"
                );
            }
            assert!(
                opt.nodes_visited <= base.nodes_visited,
                "{name}: transposition visited {} > baseline {}",
                opt.nodes_visited,
                base.nodes_visited
            );

            let replayed = replay_combat(state, &opt.actions);
            let replay_score =
                CombatScore::evaluate(&pre, &replayed, &config.eval_weights);
            assert_eq!(
                replay_score.total, opt.score,
                "{name}: replayed optimal action sequence score mismatch"
            );

            eprintln!(
                "[{name}] score={:.0} | base_nodes={} ({base_elapsed:?}) | trans_nodes={} (hits={}, retained={}, capped={}, {opt_elapsed:?})",
                opt.score,
                base.nodes_visited,
                opt.nodes_visited,
                opt.transpositions,
                opt.retained_transpositions,
                opt.transposition_table_capped,
            );
        }
    }

    #[test]
    fn transposition_table_bounds_memory_while_preserving_exact_equality() {
        let s1 = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE, CARD_DETERMINATION]);
        let mut s2 = s1.clone();
        s2.players[0].move_points = 1;
        let mut s3 = s1.clone();
        s3.players[0].move_points = 2;

        let k1 = combat_transposition_key_with_root(&s1, &s1);
        assert!(
            k1.encoded_len() <= 264,
            "root-relative key should be compact, got {} bytes",
            k1.encoded_len()
        );

        let mut table = TranspositionTable::new(1);
        assert!(table.record_visit(k1.clone()));
        assert_eq!(table.len(), 1);
        assert!(table.reached_capacity());
        // Existing entry still hits even at capacity.
        assert!(!table.record_visit(k1));
        // New entry is explored without growing past max_entries.
        assert!(table.record_visit(combat_transposition_key_with_root(&s2, &s1)));
        assert_eq!(table.len(), 1);
        assert!(table.reached_capacity());
        assert!(table.record_visit(combat_transposition_key_with_root(&s3, &s1)));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn transposition_keys_distinguish_player_identity() {
        const OTHER_PLAYER: &str = "other_player";
        let state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![]);
        let mut other = state.clone();
        other.players[0].id = OTHER_PLAYER.into();
        assert_ne!(combat_transposition_key(&state), combat_transposition_key(&other));
        assert_ne!(
            combat_transposition_key_with_root(&state, &state),
            combat_transposition_key_with_root(&other, &state)
        );
    }

    #[test]
    fn transposition_key_preserves_order_of_attack_element_conversions() {
        use mk_types::ids::ModifierId;
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
        };

        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![]);
        let player_id = state.players[0].id.clone();
        let conversion = |id, from_element, to_element| ActiveModifier {
            id: ModifierId::from(id),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_RAGE),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ZERO.to_string(),
            },
            effect: ModifierEffect::ConvertAttackElement {
                from_element,
                to_element,
                attack_index: None,
            },
            created_at_round: 1,
            created_by_player_id: player_id.clone(),
        };
        state.active_modifiers = vec![
            conversion(TEST_MOD_ONE, Element::Physical, Element::Fire),
            conversion(TEST_MOD_TWO, Element::Fire, Element::Ice),
        ];
        let mut reversed = state.clone();
        reversed.active_modifiers.reverse();
        let element = |s: &GameState| {
            let combat = s.combat.as_ref().unwrap();
            let enemy = &combat.enemies[0];
            let def = mk_data::enemies::get_enemy(enemy.enemy_id.as_str()).unwrap();
            crate::combat_resolution::effective_enemy_attack(
                combat, enemy, def, 0, &s.active_modifiers, &player_id,
            ).element
        };
        assert_eq!(element(&state), Element::Ice);
        assert_eq!(element(&reversed), Element::Fire);
        assert_ne!(
            combat_transposition_key_with_root(&state, &state),
            combat_transposition_key_with_root(&reversed, &state)
        );
    }

    #[test]
    fn combat_score_bound_preserves_fame_after_combat_ends() {
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![]);
        let bound = CombatScoreUpperBound::new(&state, CombatEvalWeights::default());
        state.players[0].fame += 2;
        state.combat = None;
        assert!(bound.estimate(&state) >= 200.0);
    }

    #[test]
    fn scaled_attack_card_keeps_upper_bound_conservative() {
        // Prowlers have armor 3; Counterattack basic has base attack 2
        // (+2 per blocked enemy), so upper_bound must still credit full enemy fame.
        let state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![CARD_COUNTERATTACK]);
        assert!(state_has_special_defeat_or_armor_reduction(&state));
        let enemy_id = state.combat.as_ref().unwrap().enemies[0].enemy_id.as_str();
        let enemy_fame = mk_data::enemies::get_enemy(enemy_id).unwrap().fame;
        let pre = PreCombatSnapshot::from_state(&state);
        let weights = CombatEvalWeights::default();
        let bound = upper_bound(&state, &pre, enemy_fame, &weights);
        assert!(
            bound >= enemy_fame as f64 * weights.fame,
            "expected upper_bound to credit prowlers fame (got {bound})"
        );
    }

    #[test]
    fn sword_of_justice_and_bow_transformation_keep_upper_bound_sound() {
        const TEST_BOW_MOD: &str = "bow_mod";

        // Sword of Justice adds +1/+2 fame per defeated enemy on top of base enemy fame,
        // so upper_bound must not prune using base enemy fame alone.
        let sword_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_SWORD_OF_JUSTICE]);
        let pre_sword = PreCombatSnapshot::from_state(&sword_state);
        let weights = CombatEvalWeights::default();
        assert!(
            upper_bound(&sword_state, &pre_sword, 3, &weights).is_infinite(),
            "upper_bound must skip score pruning when FamePerEnemyDefeated is available"
        );

        // BowAttackTransformation can double Swiftness's Ranged Attack 3 to 6.
        let mut bow_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_CURSED_HAGS, 1)], vec![CARD_SWIFTNESS]);
        bow_state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(TEST_BOW_MOD),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(CARD_SWORD_OF_JUSTICE),
                player_id: bow_state.players[0].id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::BowAttackTransformation,
            created_at_round: 1,
            created_by_player_id: bow_state.players[0].id.clone(),
        });
        assert!(state_has_special_defeat_or_armor_reduction(&bow_state));
        let enemy_id = bow_state.combat.as_ref().unwrap().enemies[0].enemy_id.as_str();
        let enemy = mk_data::enemies::get_enemy(enemy_id).unwrap();
        assert!((4..=6).contains(&enemy.armor));
        let enemy_fame = enemy.fame;
        let pre_bow = PreCombatSnapshot::from_state(&bow_state);
        assert!(
            upper_bound(&bow_state, &pre_bow, enemy_fame, &weights)
                >= enemy_fame as f64 * weights.fame
        );
    }

    #[test]
    fn defeat_if_blocked_dueling_and_phase_armor_keep_upper_bound_sound() {
        const TEST_MOD_DEFEAT: &str = "mod_defeat";
        const TEST_MOD_DUEL: &str = "mod_duel";
        const TEST_MOD_WEAKEN: &str = "mod_weaken";

        let weights = CombatEvalWeights::default();

        // 1. DefeatIfBlocked with empty hand still credits full enemy fame.
        let mut defeat_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        let defeat_pid = defeat_state.players[0].id.clone();
        defeat_state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(TEST_MOD_DEFEAT),
            source: mk_types::modifier::ModifierSource::Unit {
                unit_index: 0,
                player_id: defeat_pid.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ZERO.to_string(),
            },
            effect: mk_types::modifier::ModifierEffect::DefeatIfBlocked,
            created_at_round: 1,
            created_by_player_id: defeat_pid,
        });
        assert!(state_has_special_defeat_or_armor_reduction(&defeat_state));
        let prowler_id = defeat_state.combat.as_ref().unwrap().enemies[0]
            .enemy_id
            .as_str();
        let prowler_fame = mk_data::enemies::get_enemy(prowler_id).unwrap().fame;
        let pre_defeat = PreCombatSnapshot::from_state(&defeat_state);
        assert!(
            upper_bound(&defeat_state, &pre_defeat, prowler_fame, &weights)
                >= prowler_fame as f64 * weights.fame
        );

        // 2. DuelingTarget grants +1 fame when defeated without unit involvement, so
        // upper_bound skips score pruning while the modifier is active.
        let mut duel_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_RAGE]);
        let duel_pid = duel_state.players[0].id.clone();
        duel_state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(TEST_MOD_DUEL),
            source: mk_types::modifier::ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(CARD_RAGE),
                player_id: duel_pid.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: mk_types::modifier::ModifierEffect::DuelingTarget {
                enemy_instance_id: TEST_ENEMY_ZERO.to_string(),
                attack_applied: false,
                unit_involved: false,
            },
            created_at_round: 1,
            created_by_player_id: duel_pid,
        });
        let pre_duel = PreCombatSnapshot::from_state(&duel_state);
        assert!(upper_bound(&duel_state, &pre_duel, 1, &weights).is_infinite());

        // 3. Elusive enemy in Block phase with -5 armor modifier (min 1) and 1 Attack
        // credits Attack-phase armor (1) rather than Block-phase armor (8 - 5 = 3).
        let mut elusive_state = advance_to_block(setup_combat_state(&[&format_enemy_token_id(ENEMY_CLOUD_GRIFFONS, 1)], vec![]));
        let elusive_pid = elusive_state.players[0].id.clone();
        elusive_state.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .physical = 1;
        elusive_state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from(TEST_MOD_WEAKEN),
            source: mk_types::modifier::ModifierSource::Unit {
                unit_index: 0,
                player_id: elusive_pid.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Combat,
            scope: mk_types::modifier::ModifierScope::OneEnemy {
                enemy_id: TEST_ENEMY_ZERO.to_string(),
            },
            effect: mk_types::modifier::ModifierEffect::EnemyStat {
                stat: mk_types::modifier::EnemyStat::Armor,
                amount: -5,
                minimum: 1,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: elusive_pid,
        });
        let griffon_id = elusive_state.combat.as_ref().unwrap().enemies[0]
            .enemy_id
            .as_str();
        let griffon_fame = mk_data::enemies::get_enemy(griffon_id).unwrap().fame;
        let pre_elusive = PreCombatSnapshot::from_state(&elusive_state);
        assert!(
            upper_bound(&elusive_state, &pre_elusive, griffon_fame, &weights)
                >= griffon_fame as f64 * weights.fame,
            "upper_bound must consider reachable Attack-phase armor for Elusive enemies"
        );
    }

    #[test]
    fn shapeshift_combat_search_soundness_and_fifo_order() {
        let make_mod = |id: &str, player_id: &mk_types::ids::PlayerId, target_type: mk_types::modifier::ShapeshiftTarget| {
            let (combat_type, element) = match target_type {
                mk_types::modifier::ShapeshiftTarget::Move => (None, None),
                mk_types::modifier::ShapeshiftTarget::Attack => (Some(CombatType::Melee), Some(Element::Physical)),
                mk_types::modifier::ShapeshiftTarget::Block => (None, Some(Element::Physical)),
            };
            mk_types::modifier::ActiveModifier {
                id: mk_types::ids::ModifierId::from(id),
                source: mk_types::modifier::ModifierSource::Skill {
                    skill_id: mk_types::ids::SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT),
                    player_id: player_id.clone(),
                },
                duration: mk_types::modifier::ModifierDuration::Turn,
                scope: mk_types::modifier::ModifierScope::SelfScope,
                effect: mk_types::modifier::ModifierEffect::ShapeshiftActive {
                    target_card_id: CardId::from(CARD_MARCH),
                    target_type,
                    choice_index: None,
                    combat_type,
                    element,
                },
                created_at_round: 1,
                created_by_player_id: player_id.clone(),
            }
        };

        // ShapeshiftActive can convert non-attack cards into Attack, so upper_bound stays
        // conservative and search finds lethal via March powered -> Attack 4 vs Diggers (armor 3).
        let mut ss_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_MARCH]);
        ss_state.source.dice.clear();
        ss_state.players[0].crystals.green = 1;
        ss_state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let ss_pid = ss_state.players[0].id.clone();
        ss_state.active_modifiers.push(make_mod(
            TEST_MOD_ONE,
            &ss_pid,
            mk_types::modifier::ShapeshiftTarget::Attack,
        ));
        assert!(state_has_special_defeat_or_armor_reduction(&ss_state));
        let diggers_fame = mk_data::enemies::get_enemy(ENEMY_DIGGERS).unwrap().fame;
        let result = search_combat(&ss_state, &CombatSearchConfig::default());
        assert_eq!(
            result.fame_gained, diggers_fame,
            "expected combat_search to defeat Diggers via Shapeshift March -> Attack"
        );

        // Multiple ShapeshiftActive modifiers are order-sensitive for FIFO consumption.
        let mut ss_order_a = setup_combat_state(&[&format_enemy_token_id(ENEMY_DIGGERS, 1)], vec![CARD_MARCH]);
        let mut ss_order_b = ss_order_a.clone();
        let pid = ss_order_a.players[0].id.clone();
        let mod_attack = make_mod(TEST_MOD_ONE, &pid, mk_types::modifier::ShapeshiftTarget::Attack);
        let mod_block = make_mod(TEST_MOD_TWO, &pid, mk_types::modifier::ShapeshiftTarget::Block);
        ss_order_a.active_modifiers.push(mod_attack.clone());
        ss_order_a.active_modifiers.push(mod_block.clone());
        ss_order_b.active_modifiers.push(mod_block);
        ss_order_b.active_modifiers.push(mod_attack);
        assert_ne!(
            combat_transposition_key(&ss_order_a),
            combat_transposition_key(&ss_order_b),
            "multiple ShapeshiftActive modifiers depend on FIFO order"
        );

        // Greedy search must not prune valid attack declarations while ShapeshiftActive adds
        // phase-relevant attack from hand, yet must keep pruning when only an unrelated leftover
        // modifier (e.g. March -> Block with empty hand) remains.
        ss_state.combat.as_mut().unwrap().declared_attack_targets = Some(vec![TEST_ENEMY_ZERO.into()]);
        ss_state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
        assert!(
            !selects_infeasible_attack_targets(&LegalAction::SubsetConfirm, &ss_state),
            "applicable ShapeshiftActive must disable premature infeasible-attack pruning"
        );

        let mut leftover = setup_combat_state(
            &[
                &format_enemy_token_id(ENEMY_DIGGERS, 1),
                &format_enemy_token_id(ENEMY_DIGGERS, 2),
            ],
            vec![],
        );
        leftover.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        leftover.players[0].combat_accumulator.attack.normal = 4;
        leftover.players[0].combat_accumulator.attack.normal_elements.physical = 4;
        let leftover_pid = leftover.players[0].id.clone();
        leftover
            .active_modifiers
            .push(make_mod(TEST_MOD_ONE, &leftover_pid, mk_types::modifier::ShapeshiftTarget::Block));
        leftover.combat.as_mut().unwrap().declared_attack_targets =
            Some(vec![TEST_ENEMY_ZERO.into(), TEST_ENEMY_ONE.into()]);
        leftover.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
        assert!(
            selects_infeasible_attack_targets(&LegalAction::SubsetConfirm, &leftover),
            "unrelated leftover March->Block modifier must keep infeasible combined-attack pruning active"
        );
    }

    #[test]
    fn transposition_keys_distinguish_heroes_and_thugs_payments() {
        let mut base = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        let mut with_heroes_paid = base.clone();
        with_heroes_paid
            .combat
            .as_mut()
            .unwrap()
            .paid_heroes_assault_influence = true;

        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_heroes_paid),
            "paid_heroes_assault_influence must distinguish transposition keys"
        );
        assert_ne!(
            combat_transposition_key_with_root(&base, &base),
            combat_transposition_key_with_root(&with_heroes_paid, &base),
        );

        let mut with_thugs_paid = base.clone();
        let p0 = with_thugs_paid.players[0].id.clone();
        with_thugs_paid
            .combat
            .as_mut()
            .unwrap()
            .record_thugs_damage_influence_payment(&p0, &mk_types::ids::UnitInstanceId::from("unit_thug_0"));

        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_thugs_paid),
            "paid_thugs_damage_influence must distinguish transposition keys"
        );
        assert_ne!(
            combat_transposition_key_with_root(&base, &base),
            combat_transposition_key_with_root(&with_thugs_paid, &base),
        );

        base.combat.as_mut().unwrap().record_thugs_damage_influence_payment(
            &p0,
            &mk_types::ids::UnitInstanceId::from("unit_thug_1"),
        );
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_thugs_paid),
            "distinct Thugs unit instances must produce distinct transposition keys"
        );
    }

    #[test]
    fn transposition_keys_preserve_multiple_hero_damage_reduction_order() {
        use mk_types::ids::{ModifierId, SkillId};
        use mk_types::modifier::*;

        const MOD_A: &str = "mod_bh";
        const MOD_B: &str = "mod_er";

        let mut state_ab = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        let pid = state_ab.players[0].id.clone();

        let make_reduction = |mod_id: &str, skill_id: &str, amount: i32| ActiveModifier {
            id: ModifierId::from(mod_id),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(skill_id),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::HeroDamageReduction {
                amount,
                elements: vec![Element::Physical],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        };

        let mod_bh = make_reduction(MOD_A, SKILL_KRANG_BATTLE_HARDENED, 2);
        let mod_er = make_reduction(MOD_B, SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, 1);

        let mut state_ba = state_ab.clone();
        state_ab.active_modifiers.push(mod_bh.clone());
        state_ab.active_modifiers.push(mod_er.clone());
        state_ba.active_modifiers.push(mod_er);
        state_ba.active_modifiers.push(mod_bh);

        assert_ne!(
            combat_transposition_key(&state_ab),
            combat_transposition_key(&state_ba),
            "multiple HeroDamageReduction modifiers must keep creation order in transposition keys"
        );
    }

    #[test]
    fn combat_score_uses_combat_local_wounds_and_printed_limit() {
        let mut state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        let pid = state.players[0].id.clone();
        let weights = CombatEvalWeights::default();

        // Pre-existing 3 Wounds in hand + raised hand_limit (6 vs printed 5).
        let wound = mk_types::ids::CardId::from(CARD_WOUND);
        state.players[0].hand = vec![wound.clone(), wound.clone(), wound.clone()];
        state.players[0].hand_limit = 6;

        // 2 wounds added this combat => 5 total in hand, but only 2 combat wounds (< printed 5):
        // must NOT report knockout.
        state
            .combat
            .as_mut()
            .unwrap()
            .wounds_to_hand_by_player
            .insert(pid.clone(), 2);
        let pre = PreCombatSnapshot::from_state(&state);
        let score_no_ko = CombatScore::evaluate(&pre, &state, &weights);
        assert!(
            !score_no_ko.knocked_out,
            "pre-existing Wounds in hand must not trigger combat knockout"
        );

        // 5 wounds added this combat (== printed 5, still < raised hand_limit 6):
        // must report knockout even without KNOCKED_OUT flag.
        state
            .combat
            .as_mut()
            .unwrap()
            .wounds_to_hand_by_player
            .insert(pid, 5);
        let score_ko = CombatScore::evaluate(&pre, &state, &weights);
        assert!(
            score_ko.knocked_out,
            "combat-local hand wounds reaching printed hand limit must report knockout"
        );
    }

    #[test]
    fn transposition_key_tracks_units_attacked_or_blocked_order_invariantly() {
        const UNIT_A: &str = "unit_a";
        const UNIT_B: &str = "unit_b";

        let base = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        let mut with_a = base.clone();
        with_a
            .players[0]
            .units_attacked_or_blocked_this_turn
            .push(mk_types::ids::UnitInstanceId::from(UNIT_A));
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_a),
            "transposition key must distinguish units_attacked_or_blocked_this_turn"
        );

        let mut ab = with_a;
        ab.players[0]
            .units_attacked_or_blocked_this_turn
            .push(mk_types::ids::UnitInstanceId::from(UNIT_B));

        let mut ba = base;
        ba.players[0]
            .units_attacked_or_blocked_this_turn
            .push(mk_types::ids::UnitInstanceId::from(UNIT_B));
        ba.players[0]
            .units_attacked_or_blocked_this_turn
            .push(mk_types::ids::UnitInstanceId::from(UNIT_A));

        assert_eq!(
            combat_transposition_key(&ab),
            combat_transposition_key(&ba),
            "transposition key must be permutation-invariant over units_attacked_or_blocked_this_turn"
        );
    }

    #[test]
    fn transposition_key_distinguishes_multiplayer_defeat_order_and_preserves_solo_permutations() {
        use mk_types::ids::{CombatInstanceId, PlayerId};

        const INSTANCE_0: &str = "enemy_0";
        const INSTANCE_1: &str = "enemy_1";
        const PLAYER_0: &str = "player_0";
        const PLAYER_1: &str = "player_1";

        let mut base = setup_combat_state(&[ENEMY_PROWLERS, ENEMY_PROWLERS], vec![]);
        {
            let combat = base.combat.as_mut().unwrap();
            for enemy in &mut combat.enemies {
                enemy.is_required_for_conquest = true;
                enemy.is_defeated = true;
            }
        }

        // Different chronological player order for city-shield-eligible defeats must produce distinct keys.
        let mut p0_then_p1 = base.clone();
        p0_then_p1.combat.as_mut().unwrap().defeat_order = vec![
            (CombatInstanceId::from(INSTANCE_0), PlayerId::from(PLAYER_0)),
            (CombatInstanceId::from(INSTANCE_1), PlayerId::from(PLAYER_1)),
        ];
        let mut p1_then_p0 = base.clone();
        p1_then_p0.combat.as_mut().unwrap().defeat_order = vec![
            (CombatInstanceId::from(INSTANCE_1), PlayerId::from(PLAYER_1)),
            (CombatInstanceId::from(INSTANCE_0), PlayerId::from(PLAYER_0)),
        ];
        assert_ne!(
            combat_transposition_key(&p0_then_p1),
            combat_transposition_key(&p1_then_p0),
            "transposition key must distinguish different chronological multiplayer defeat orders"
        );

        // Solo permutation with identical player sequence must produce the exact same key.
        let mut solo_01 = base.clone();
        solo_01.combat.as_mut().unwrap().defeat_order = vec![
            (CombatInstanceId::from(INSTANCE_0), PlayerId::from(PLAYER_0)),
            (CombatInstanceId::from(INSTANCE_1), PlayerId::from(PLAYER_0)),
        ];
        let mut solo_10 = base;
        solo_10.combat.as_mut().unwrap().defeat_order = vec![
            (CombatInstanceId::from(INSTANCE_1), PlayerId::from(PLAYER_0)),
            (CombatInstanceId::from(INSTANCE_0), PlayerId::from(PLAYER_0)),
        ];
        assert_eq!(
            combat_transposition_key(&solo_01),
            combat_transposition_key(&solo_10),
            "transposition key must preserve solo defeat permutation invariance"
        );
    }

    #[test]
    fn transposition_key_distinguishes_encounter_only_token_identities() {
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::ids::EnemyTokenId;
        use mk_types::state::CombatEnemyOrigin;

        let mut token_1_state = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
        token_1_state.combat.as_mut().unwrap().enemies[0].origin =
            CombatEnemyOrigin::EncounterOnly {
                token_id: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1))),
            };

        let mut token_2_state = token_1_state.clone();
        token_2_state.combat.as_mut().unwrap().enemies[0].origin =
            CombatEnemyOrigin::EncounterOnly {
                token_id: Some(EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2))),
            };

        let mut untagged_state = token_1_state.clone();
        untagged_state.combat.as_mut().unwrap().enemies[0].origin = CombatEnemyOrigin::default();

        assert_ne!(
            combat_transposition_key(&token_1_state),
            combat_transposition_key(&token_2_state),
            "EncounterOnly enemies with different token IDs must produce distinct transposition keys"
        );
        assert_ne!(
            combat_transposition_key(&token_1_state),
            combat_transposition_key(&untagged_state),
            "EncounterOnly enemy with a token ID must differ from an untagged EncounterOnly enemy"
        );
    }

    #[test]
    fn transposition_key_distinguishes_kept_token_id_and_keepable_tokens() {
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_types::ids::{EnemyId, EnemyTokenId};
        use mk_types::state::KeptEnemyToken;

        let make_token = |token_id: Option<EnemyTokenId>| KeptEnemyToken {
            enemy_id: EnemyId::from(ENEMY_PROWLERS),
            token_id,
            name: "Prowlers".to_string(),
            attack: 4,
            attack_element: Element::Physical,
            armor: 3,
        };
        let t1 = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 1));
        let t2 = EnemyTokenId::from(format_enemy_token_id(ENEMY_PROWLERS, 2));

        let mut kept_none = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
        kept_none.players[0].kept_enemy_tokens.push(make_token(None));

        let mut kept_t1 = kept_none.clone();
        kept_t1.players[0].kept_enemy_tokens[0].token_id = Some(t1.clone());

        let mut kept_t2 = kept_none.clone();
        kept_t2.players[0].kept_enemy_tokens[0].token_id = Some(t2);

        assert_ne!(
            combat_transposition_key(&kept_none),
            combat_transposition_key(&kept_t1)
        );
        assert_ne!(
            combat_transposition_key(&kept_t1),
            combat_transposition_key(&kept_t2)
        );

        let mut with_keepable = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
        let empty_keepable = with_keepable.clone();
        with_keepable.players[0]
            .keepable_enemy_tokens
            .push(make_token(Some(t1)));
        assert_ne!(
            combat_transposition_key(&empty_keepable),
            combat_transposition_key(&with_keepable)
        );
    }

    #[test]
    fn transposition_key_distinguishes_partial_attack_damage_absorbed() {
        use mk_data::enemies::ENEMY_IRONCLADS;
        use mk_data::enemy_piles::format_enemy_token_id;
        const ENEMY_INST: &str = "enemy_0";

        let base = setup_combat_state(&[&format_enemy_token_id(ENEMY_IRONCLADS, 1)], vec![]);
        let mut absorbed_3 = base.clone();
        absorbed_3
            .combat
            .as_mut()
            .unwrap()
            .attack_damage_absorbed
            .entry(ENEMY_INST.to_string())
            .or_default()
            .insert(0, 3);
        let mut absorbed_6 = base.clone();
        absorbed_6
            .combat
            .as_mut()
            .unwrap()
            .attack_damage_absorbed
            .entry(ENEMY_INST.to_string())
            .or_default()
            .insert(0, 6);

        assert_ne!(combat_transposition_key(&base), combat_transposition_key(&absorbed_3));
        assert_ne!(combat_transposition_key(&absorbed_3), combat_transposition_key(&absorbed_6));
    }

    #[test]
    fn search_combat_matches_unpruned_reference_with_split_damage_and_resistant_units() {
        use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_IRONCLADS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_data::units::{UNIT_GUARDIAN_GOLEMS, UNIT_HERBALIST, UNIT_PEASANTS};
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        const UNIT_GOLEMS: &str = "unit_golems";
        const UNIT_PEAS: &str = "unit_peasants";
        const UNIT_HERB: &str = "unit_herbalist";

        // Ironclads (4 Physical Brutal = 8 damage) + Diggers (3 Physical).
        // Units: Guardian Golems (Armor 3, Physical resist -> 2x3 = 6 or 0-wound 3 + lockout),
        // Peasants (Armor 3), Herbalist (Armor 2). Start directly in AssignDamage with empty hand
        // so both optimal and unpruned reference explore the full split-damage + lockout tree.
        let mut state = setup_combat_state(
            &[
                &format_enemy_token_id(ENEMY_IRONCLADS, 1),
                &format_enemy_token_id(ENEMY_DIGGERS, 1),
            ],
            vec![],
        );
        state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        state.players[0].armor = 2;
        for (inst, uid, level) in [
            (UNIT_GOLEMS, UNIT_GUARDIAN_GOLEMS, 2),
            (UNIT_PEAS, UNIT_PEASANTS, 1),
            (UNIT_HERB, UNIT_HERBALIST, 1),
        ] {
            state.players[0].units.push(PlayerUnit {
                instance_id: UnitInstanceId::from(inst),
                unit_id: UnitId::from(uid),
                level,
                state: UnitState::Spent,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
        }

        let config = CombatSearchConfig {
            node_limit: 50_000,
            seed_rollouts: 0,
            ..Default::default()
        };
        let pre = PreCombatSnapshot::from_state(&state);
        let reference = search_combat_unpruned_reference(&state, &config);
        let optimized = search_combat(&state, &config);

        assert!(reference.complete, "unpruned reference search must complete");
        assert!(optimized.complete, "optimized search must complete");
        assert!(
            optimized.transpositions > 0,
            "split-damage search should exercise transposition table lookups"
        );
        assert!(
            optimized.nodes_visited <= reference.nodes_visited,
            "optimized search visited {} > reference {}",
            optimized.nodes_visited,
            reference.nodes_visited
        );
        assert_eq!(
            optimized.score, reference.score,
            "search_combat score {} != unpruned reference score {}",
            optimized.score, reference.score
        );
        assert_eq!(optimized.wounds_taken, reference.wounds_taken);
        assert_eq!(optimized.units_newly_wounded, reference.units_newly_wounded);

        let replayed = replay_combat(&state, &optimized.actions);
        let replayed_score = CombatScore::evaluate(&pre, &replayed, &config.eval_weights);
        assert_eq!(replayed_score.total, optimized.score);
    }

    #[test]
    fn greedy_does_not_wastefully_wound_low_armor_unit_with_carryover() {
        use mk_data::enemies::{ENEMY_CRYPT_WORM, ENEMY_WEREWOLF};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_data::units::UNIT_HERBALIST;
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        const UNIT_HERB: &str = "unit_herbalist";

        // Case 1: Werewolf deals 7 Physical; Hero Armor 4.
        // - Hero alone: ceil(7/4) = 2 wounds, 0 units wounded.
        // - Herbalist (Armor 2) first: Herbalist wounded + 5 carryover -> ceil(5/4) = 2 hero wounds!
        // Greedy must NOT wastefully wound Herbalist when carryover still yields 2 hero wounds.
        let mut wasteful_state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_WEREWOLF, 1)], vec![]);
        wasteful_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        wasteful_state.players[0].armor = 4;
        wasteful_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_HERB),
            unit_id: UnitId::from(UNIT_HERBALIST),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let greedy_cfg = GreedyCombatConfig::default();
        let wasteful_res = search_combat_greedy(&wasteful_state, &greedy_cfg).unwrap();
        let wasteful_end = replay_combat(&wasteful_state, &wasteful_res.actions);
        assert!(
            !wasteful_end.players[0].units[0].wounded,
            "Greedy must not wastefully wound Herbalist (Armor 2) on 7 dmg vs Hero Armor 4"
        );
        assert_eq!(wasteful_res.wounds_taken, 2);

        // Case 2 (contrast): Crypt Worm deals 6 Physical; Hero Armor 4.
        // - Hero alone: ceil(6/4) = 2 wounds.
        // - Herbalist (Armor 2) first: Herbalist wounded (-40) + 4 carryover -> ceil(4/4) = 1 wound (-100)
        //   saves 100 - 40 = +60 net score, so greedy SHOULD use Herbalist.
        let mut helpful_state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_CRYPT_WORM, 1)], vec![]);
        helpful_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        helpful_state.players[0].armor = 4;
        helpful_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_HERB),
            unit_id: UnitId::from(UNIT_HERBALIST),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let helpful_res = search_combat_greedy(&helpful_state, &greedy_cfg).unwrap();
        let helpful_end = replay_combat(&helpful_state, &helpful_res.actions);
        assert!(
            helpful_end.players[0].units[0].wounded,
            "Greedy should wound Herbalist when carryover actually reduces hero wounds (6 -> 4 = 1 wound)"
        );
        assert_eq!(helpful_res.wounds_taken, 1);
    }

    #[test]
    fn greedy_assign_damage_respects_hero_damage_reduction_and_wound_immunity() {
        use mk_data::enemies::{ENEMY_DIGGERS, ENEMY_PROWLERS};
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_data::units::{UNIT_HERBALIST, UNIT_PEASANTS};
        use mk_types::enums::{Element, UnitState};
        use mk_types::ids::{CardId, ModifierId, UnitId, UnitInstanceId};
        use mk_types::modifier::*;
        use mk_types::state::{PlayerFlags, PlayerUnit};

        const UNIT_HERB: &str = "unit_herbalist";
        const UNIT_PEAS: &str = "unit_peasants";
        const MOD_REDUCE_2: &str = "test_hero_reduce_2";

        let greedy_cfg = GreedyCombatConfig::default();

        // 1. HeroDamageReduction(2, Physical): Prowlers 4 Physical, Herbalist Armor 2, Hero Armor 2.
        // Herbalist absorbs 2 (-40), then HeroDamageReduction reduces leftover 2 -> 0 (0 hero wounds, total -40)
        // vs assigning directly to Hero (4 - 2 = 2 -> 1 hero wound, -80).
        let mut reduce_state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        reduce_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        reduce_state.players[0].armor = 2;
        reduce_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_HERB),
            unit_id: UnitId::from(UNIT_HERBALIST),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        let pid = reduce_state.players[0].id.clone();
        reduce_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_REDUCE_2),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::HeroDamageReduction {
                amount: 2,
                elements: vec![Element::Physical],
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let reduce_res = search_combat_greedy(&reduce_state, &greedy_cfg).unwrap();
        let reduce_end = replay_combat(&reduce_state, &reduce_res.actions);
        assert!(
            reduce_end.players[0].units[0].wounded,
            "Greedy should assign 2 to Herbalist so HeroDamageReduction(2) zeroes the remaining 2"
        );
        assert_eq!(reduce_res.wounds_taken, 0);

        // 2. WOUND_IMMUNITY_ACTIVE: Diggers (3 Physical) + Prowlers (4 Physical), Peasants (Armor 3), Hero (Armor 2).
        // Peasants absorbs Diggers 3 (0 leftover), then Hero takes Prowlers 4 (2 raw - 1 Veil = 1 hero wound)
        // instead of absorbing Prowlers (1 leftover ignored + Diggers 2 hero wounds = 2 hero wounds).
        let mut immune_state = setup_combat_state(
            &[
                &format_enemy_token_id(ENEMY_DIGGERS, 1),
                &format_enemy_token_id(ENEMY_PROWLERS, 1),
            ],
            vec![],
        );
        immune_state.combat.as_mut().unwrap().phase = CombatPhase::AssignDamage;
        immune_state.players[0].armor = 2;
        immune_state.players[0]
            .flags
            .insert(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        immune_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_PEAS),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let immune_res = search_combat_greedy(&immune_state, &greedy_cfg).unwrap();
        let immune_end = replay_combat(&immune_state, &immune_res.actions);
        assert!(
            immune_end.players[0].units[0].wounded,
            "Greedy should absorb Diggers with Peasants and save wound immunity for Prowlers"
        );
        assert_eq!(immune_res.wounds_taken, 1);

        // 3. Forced redirect (Taunt) + HeroDamageReduction(2):
        // Hydra (attack 0 = 2 Physical pending; attacks 1 & 2 blocked) + Taunted Prowlers
        // (4 - 3 = 1 Physical redirected to Shocktroops). Spent Peasants listed before spent Shocktroops.
        // Greedy must assign Hydra (2) to Hero (zeroed by HeroDamageReduction(2)) and let Taunted Prowlers
        // wound only Shocktroops (1 unit wounded total, not both Peasants and Shocktroops).
        use mk_data::enemies::ENEMY_HYDRA;
        use mk_data::units::UNIT_SHOCKTROOPS;

        const UNIT_SHOCK: &str = "unit_shocktroops";
        const ENEMY_INST_1: &str = "enemy_1";
        const MOD_TAUNT_REDUCE: &str = "test_taunt_minus_3";

        let mut redirect_state = setup_combat_state(
            &[
                &format_enemy_token_id(ENEMY_HYDRA, 1),
                &format_enemy_token_id(ENEMY_PROWLERS, 1),
            ],
            vec![],
        );
        {
            let combat = redirect_state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            combat.enemies[0].attacks_blocked[1] = true;
            combat.enemies[0].attacks_blocked[2] = true;
            combat
                .damage_redirects
                .insert(ENEMY_INST_1.to_string(), UNIT_SHOCK.to_string());
        }
        redirect_state.players[0].armor = 2;
        redirect_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_PEAS),
            unit_id: UnitId::from(UNIT_PEASANTS),
            level: 1,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        redirect_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_SHOCK),
            unit_id: UnitId::from(UNIT_SHOCKTROOPS),
            level: 2,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        let pid = redirect_state.players[0].id.clone();
        redirect_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_REDUCE_2),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_MARCH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::HeroDamageReduction {
                amount: 2,
                elements: vec![Element::Physical],
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });
        redirect_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_TAUNT_REDUCE),
            source: ModifierSource::Unit {
                unit_index: 1,
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_INST_1.to_string(),
            },
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: -3,
                minimum: 0,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let redirect_res = search_combat_greedy(&redirect_state, &greedy_cfg).unwrap();
        let redirect_end = replay_combat(&redirect_state, &redirect_res.actions);
        let wounded_units = redirect_end
            .players[0]
            .units
            .iter()
            .filter(|u| u.wounded)
            .count();
        assert_eq!(
            wounded_units, 1,
            "Greedy must assign Hydra to Hero under HeroDamageReduction(2) and wound only Shocktroops, not both units"
        );
        assert!(!redirect_end.players[0].units[0].wounded, "Peasants should remain unwounded");
        assert!(redirect_end.players[0].units[1].wounded, "Shocktroops should absorb the Taunted Prowlers");
        assert_eq!(redirect_res.wounds_taken, 0);
    }

    #[test]
    fn projected_incoming_damage_falls_back_to_hero_when_units_cannot_absorb_damage() {
        use mk_data::cards::CARD_INTO_THE_HEAT;
        use mk_data::units::UNIT_SHOCKTROOPS;
        use mk_types::enums::UnitState;
        use mk_types::ids::{ModifierId, UnitId, UnitInstanceId};
        use mk_types::modifier::{
            ActiveModifier, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            RuleOverride,
        };
        use mk_types::state::PlayerUnit;

        const UNIT_SHOCK: &str = "unit_shocktroops";
        const ENEMY_INST_0: &str = "enemy_0";
        const MOD_NO_ABSORB: &str = "mod_into_the_heat_search";

        let mut state =
            setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        {
            let combat = state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::AssignDamage;
            combat
                .damage_redirects
                .insert(ENEMY_INST_0.to_string(), UNIT_SHOCK.to_string());
        }
        state.players[0].armor = 2;
        state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_SHOCK),
            unit_id: UnitId::from(UNIT_SHOCKTROOPS),
            level: 2,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_NO_ABSORB),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_INTO_THE_HEAT),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::UnitsCannotAbsorbDamage,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let projected = projected_incoming_damage_skipping(&state, None);
        assert_eq!(
            projected.forced_unit_wounds, 0,
            "Taunt redirect must not project unit wounds when UnitsCannotAbsorbDamage is active"
        );
        assert!(
            projected.hero_wounds > 0,
            "unblocked damage must fall back to projected hero wounds"
        );
    }

    #[test]
    fn greedy_block_accounts_for_forced_taunt_unit_wound_cost() {
        use mk_data::cards::{
            CARD_BANNER_OF_FORTITUDE, CARD_DETERMINATION, CARD_FORCE_OF_NATURE,
        };
        use mk_data::enemies::ENEMY_SWORDSMEN;
        use mk_data::enemy_piles::format_enemy_token_id;
        use mk_data::units::UNIT_SHOCKTROOPS;
        use mk_types::enums::{ResistanceElement, UnitState};
        use mk_types::ids::{CardId, ModifierId, UnitId, UnitInstanceId};
        use mk_types::modifier::*;
        use mk_types::state::{BannerAttachment, PlayerUnit};

        const UNIT_SHOCK: &str = "unit_shocktroops";
        const ENEMY_INST_0: &str = "enemy_0";
        const MOD_TAUNT_REDUCE: &str = "test_taunt_minus_3";
        const MOD_GRANT_PHYS_RES: &str = "test_grant_phys_res";

        let greedy_cfg = GreedyCombatConfig::default();

        // Block phase already has Physical Block 1 (so greedy uses phase-local projection
        // rather than block-macro lookahead). Spent Shocktroops Taunts Swordsmen (6 - 3 = 3
        // Physical redirected to Shocktroops, Armor 3). Only Determination (Block 2) is in hand.
        // Spending Determination (-15) to block avoids a forced unit wound (-40), netting +25.
        let mut base_state = setup_combat_state(
            &[&format_enemy_token_id(ENEMY_SWORDSMEN, 1)],
            vec![CARD_DETERMINATION],
        );
        {
            let combat = base_state.combat.as_mut().unwrap();
            combat.phase = CombatPhase::Block;
            combat
                .damage_redirects
                .insert(ENEMY_INST_0.to_string(), UNIT_SHOCK.to_string());
        }
        base_state.players[0].combat_accumulator.block_elements.physical = 1;
        base_state.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(UNIT_SHOCK),
            unit_id: UnitId::from(UNIT_SHOCKTROOPS),
            level: 2,
            state: UnitState::Spent,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });
        let pid = base_state.players[0].id.clone();
        base_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_TAUNT_REDUCE),
            source: ModifierSource::Unit {
                unit_index: 0,
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneEnemy {
                enemy_id: ENEMY_INST_0.to_string(),
            },
            effect: ModifierEffect::EnemyStat {
                stat: EnemyStat::Attack,
                amount: -3,
                minimum: 0,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
            created_at_round: 1,
            created_by_player_id: pid.clone(),
        });

        // 1. Unprotected Shocktroops: greedy blocks with Determination to avoid the -40 unit wound.
        let res = search_combat_greedy(&base_state, &greedy_cfg).unwrap();
        let end = replay_combat(&base_state, &res.actions);
        assert!(
            res.actions
                .iter()
                .any(|a| matches!(a, LegalAction::DeclareBlock { .. })),
            "Greedy must spend Determination to block Swordsmen instead of taking the forced Taunt wound"
        );
        assert!(
            !end.players[0].units[0].wounded,
            "Greedy must spend Determination to block and avoid the forced Taunt wound on Shocktroops"
        );
        assert_eq!(res.units_newly_wounded, 0);
        assert_eq!(res.wounds_taken, 0);

        // 2. Contrast — Banner of Fortitude prevents the wound: projection charges 0, so greedy
        // ends Block immediately without spending Determination and lets Fortitude negate the wound.
        let mut fortitude_state = base_state.clone();
        fortitude_state.players[0].attached_banners.push(BannerAttachment {
            banner_id: CardId::from(CARD_BANNER_OF_FORTITUDE),
            unit_instance_id: UnitInstanceId::from(UNIT_SHOCK),
            is_used_this_round: false,
        });
        assert_eq!(
            projected_incoming_damage_cost(&fortitude_state, &greedy_cfg.eval_weights),
            0.0,
            "Banner of Fortitude wound negation must not be charged in projected damage cost"
        );
        let fort_res = search_combat_greedy(&fortitude_state, &greedy_cfg).unwrap();
        let fort_end = replay_combat(&fortitude_state, &fort_res.actions);
        assert_eq!(
            fort_res.actions.first(),
            Some(&LegalAction::EndCombatPhase),
            "Greedy should end Block immediately when Banner of Fortitude prevents the forced wound"
        );
        assert!(!fort_res
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })));
        assert!(!fort_end.players[0].units[0].wounded);
        assert!(fort_end.players[0].attached_banners[0].is_used_this_round);
        assert_eq!(fort_res.wounds_taken, 0);

        // 3. Contrast — Physical Resistance absorbs all 3 damage wound-free: projection charges 0,
        // so greedy ends Block immediately without spending Determination and lets resistance absorb it.
        let mut resist_state = base_state;
        resist_state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_GRANT_PHYS_RES),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_FORCE_OF_NATURE),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Combat,
            scope: ModifierScope::OneUnit { unit_index: 0 },
            effect: ModifierEffect::GrantResistances {
                resistances: vec![ResistanceElement::Physical],
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        assert_eq!(
            projected_incoming_damage_cost(&resist_state, &greedy_cfg.eval_weights),
            0.0,
            "Wound-free resistance absorption must not be charged in projected damage cost"
        );
        let resist_res = search_combat_greedy(&resist_state, &greedy_cfg).unwrap();
        let resist_end = replay_combat(&resist_state, &resist_res.actions);
        assert_eq!(
            resist_res.actions.first(),
            Some(&LegalAction::EndCombatPhase),
            "Greedy should end Block immediately when Physical Resistance prevents the forced wound"
        );
        assert!(!resist_res
            .actions
            .iter()
            .any(|a| matches!(a, LegalAction::DeclareBlock { .. })));
        assert!(
            resist_res.actions.iter().any(|a| matches!(
                a,
                LegalAction::AssignDamageToUnit { unit_instance_id, .. }
                    if unit_instance_id.as_str() == UNIT_SHOCK
            )),
            "Forced Taunt assignment should resolve onto Shocktroops"
        );
        assert!(!resist_end.players[0].units[0].wounded);
        assert_eq!(resist_res.wounds_taken, 0);
    }

    #[test]
    fn transposition_key_distinguishes_faction_tokens_and_used_cooldowns() {
        use mk_data::faction_tokens::{FIRE_GEM, ICE_SHARD};
        use mk_types::ids::FactionTokenId;
        use mk_types::state::OwnedFactionToken;

        let base = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
        let fire_gem = FactionTokenId::from(FIRE_GEM);
        let ice_shard = FactionTokenId::from(ICE_SHARD);

        let mut with_usable = base.clone();
        with_usable.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: fire_gem.clone(),
            acquired_this_turn: false,
        });

        let mut with_acquired = base.clone();
        with_acquired.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: fire_gem.clone(),
            acquired_this_turn: true,
        });

        let mut with_other_token = base.clone();
        with_other_token.players[0].faction_tokens.push(OwnedFactionToken {
            token_id: ice_shard.clone(),
            acquired_this_turn: false,
        });

        let mut with_used_cooldown = base.clone();
        with_used_cooldown
            .players[0]
            .used_faction_tokens_this_turn
            .push(fire_gem.clone());

        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_usable),
            "faction_tokens must distinguish transposition keys"
        );
        assert_ne!(
            combat_transposition_key(&with_usable),
            combat_transposition_key(&with_acquired),
            "acquired_this_turn must distinguish transposition keys"
        );
        assert_ne!(
            combat_transposition_key(&with_usable),
            combat_transposition_key(&with_other_token),
            "distinct faction token_id must distinguish transposition keys"
        );
        assert_ne!(
            combat_transposition_key(&base),
            combat_transposition_key(&with_used_cooldown),
            "used_faction_tokens_this_turn must distinguish transposition keys"
        );
        assert_ne!(
            combat_transposition_key_with_root(&base, &base),
            combat_transposition_key_with_root(&with_usable, &base),
            "with_root must distinguish changed faction_tokens from root"
        );
        assert_ne!(
            combat_transposition_key_with_root(&base, &base),
            combat_transposition_key_with_root(&with_used_cooldown, &base),
            "with_root must distinguish used_faction_tokens_this_turn"
        );

        let mut order_ab = base.clone();
        order_ab.players[0].faction_tokens = vec![
            OwnedFactionToken {
                token_id: fire_gem.clone(),
                acquired_this_turn: false,
            },
            OwnedFactionToken {
                token_id: ice_shard.clone(),
                acquired_this_turn: true,
            },
        ];
        let mut order_ba = base.clone();
        order_ba.players[0].faction_tokens = vec![
            OwnedFactionToken {
                token_id: ice_shard,
                acquired_this_turn: true,
            },
            OwnedFactionToken {
                token_id: fire_gem,
                acquired_this_turn: false,
            },
        ];
        assert_eq!(
            combat_transposition_key(&order_ab),
            combat_transposition_key(&order_ba),
            "transposition key must be permutation-invariant over faction_tokens order"
        );
    }

    #[test]
    fn transposition_key_distinguishes_shared_faction_pile_orders() {
        use mk_data::faction_tokens::{FIRE_GEM, ICE_SHARD, VAMPIRIC_CHALICE, VIAL_OF_TOXIN};
        use mk_types::ids::FactionTokenId;

        let fire_gem = FactionTokenId::from(FIRE_GEM);
        let ice_shard = FactionTokenId::from(ICE_SHARD);
        let chalice = FactionTokenId::from(VAMPIRIC_CHALICE);
        let vial = FactionTokenId::from(VIAL_OF_TOXIN);

        let mut root = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
        root.faction_tokens.elementalist_draw = vec![fire_gem.clone()];
        root.faction_tokens.dark_crusaders_discard = vec![chalice.clone()];

        let mut order_ab = root.clone();
        order_ab.faction_tokens.elementalist_draw = vec![fire_gem.clone(), ice_shard.clone()];
        order_ab.faction_tokens.dark_crusaders_discard = vec![chalice.clone(), vial.clone()];

        let mut order_ba = order_ab.clone();
        order_ba.faction_tokens.elementalist_draw = vec![ice_shard, fire_gem];

        let mut discard_ba = order_ab.clone();
        discard_ba.faction_tokens.dark_crusaders_discard = vec![vial, chalice];

        assert_ne!(
            combat_transposition_key(&order_ab),
            combat_transposition_key(&order_ba),
            "Elementalist draw pile order must produce distinct standalone transposition keys"
        );
        assert_ne!(
            combat_transposition_key(&order_ab),
            combat_transposition_key(&discard_ba),
            "Dark Crusaders discard pile order must produce distinct standalone transposition keys"
        );
        assert_ne!(
            combat_transposition_key_with_root(&order_ab, &root),
            combat_transposition_key_with_root(&order_ba, &root),
            "with_root must distinguish changed shared draw pile orders relative to a third root"
        );
        assert_ne!(
            combat_transposition_key_with_root(&order_ab, &root),
            combat_transposition_key_with_root(&discard_ba, &root),
            "with_root must distinguish changed shared discard pile orders relative to a third root"
        );
    }

    #[test]
    fn max_remaining_attack_includes_optimistic_unit_abilities_and_excludes_utility() {
        use mk_data::units::{
            UNIT_ALTEM_MAGES, UNIT_ILLUSIONISTS, UNIT_SHOCKTROOPS, UNIT_SORCERERS,
            UNIT_UTEM_SWORDSMEN,
        };
        use mk_types::enums::UnitState;
        use mk_types::ids::{UnitId, UnitInstanceId};
        use mk_types::state::PlayerUnit;

        const TEST_UNIT_0: &str = "unit_0";

        let with_unit = |unit_id: &str| {
            let mut state = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
            state.players[0].units.push(PlayerUnit {
                instance_id: UnitInstanceId::from(TEST_UNIT_0),
                unit_id: UnitId::from(unit_id),
                level: mk_data::units::get_unit(unit_id).unwrap().level,
                state: UnitState::Ready,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
            state
        };

        assert_eq!(max_remaining_attack(&with_unit(UNIT_SORCERERS)), 3);
        assert_eq!(max_remaining_attack(&with_unit(UNIT_UTEM_SWORDSMEN)), 6);
        assert_eq!(max_remaining_attack(&with_unit(UNIT_ALTEM_MAGES)), 9);
        assert_eq!(max_remaining_attack(&with_unit(UNIT_ILLUSIONISTS)), 0);
        // Shocktroops: CoordinatedFire base 1 + own coordinated_fire_bonus upper bound 1 = 2
        assert_eq!(max_remaining_attack(&with_unit(UNIT_SHOCKTROOPS)), 2);
    }

    #[test]
    fn max_attack_bounds_credit_sideways_1_for_rings_and_banners() {
        use mk_data::cards::{
            CARD_BANNER_OF_FEAR, CARD_BANNER_OF_GLORY, CARD_BANNER_OF_PROTECTION,
            CARD_DIAMOND_RING, CARD_EMERALD_RING, CARD_ENDLESS_BAG_OF_GOLD, CARD_RUBY_RING,
            CARD_SAPPHIRE_RING,
        };

        for card_id in [
            CARD_RUBY_RING,
            CARD_SAPPHIRE_RING,
            CARD_DIAMOND_RING,
            CARD_EMERALD_RING,
            CARD_ENDLESS_BAG_OF_GOLD,
            CARD_BANNER_OF_PROTECTION,
            CARD_BANNER_OF_FEAR,
            CARD_BANNER_OF_GLORY,
        ] {
            let state = setup_combat_state(&[ENEMY_PROWLERS], vec![card_id]);
            assert_eq!(
                max_future_attack_elements(&state).melee.physical,
                1,
                "max_future_attack_elements should credit sideways 1 for {card_id}"
            );
            assert_eq!(
                max_future_melee_attack(&state),
                1,
                "max_future_melee_attack should credit sideways 1 for {card_id}"
            );
            assert_eq!(
                max_remaining_attack(&state),
                1,
                "max_remaining_attack should credit sideways 1 for {card_id}"
            );
        }
    }

    #[test]
    fn transposition_key_distinguishes_faction_enemy_piles() {
        use mk_data::enemies::ENEMY_SKELETAL_WARRIORS;
        use mk_types::enums::Faction;
        use mk_types::ids::EnemyTokenId;
        use mk_types::state::FactionEnemyPiles;

        let root = setup_combat_state(&[ENEMY_PROWLERS], vec![]);
        let mut with_dc = root.clone();
        with_dc.enemy_tokens.faction_piles.insert(
            Faction::DarkCrusaders,
            FactionEnemyPiles {
                green_draw: vec![EnemyTokenId::from(format!("{ENEMY_SKELETAL_WARRIORS}_1"))],
                ..Default::default()
            },
        );
        let mut with_dc_empty = root.clone();
        with_dc_empty
            .enemy_tokens
            .faction_piles
            .insert(Faction::DarkCrusaders, FactionEnemyPiles::default());

        assert_ne!(
            combat_transposition_key_with_root(&root, &root),
            combat_transposition_key_with_root(&with_dc, &root),
            "transposition key must include faction_piles"
        );
        assert_ne!(
            combat_transposition_key_with_root(&with_dc, &root),
            combat_transposition_key_with_root(&with_dc_empty, &root),
            "transposition key must distinguish remaining DarkCrusaders green tokens"
        );
    }

    #[test]
    fn combat_oracle_handles_just_fame_variant_soundly() {
        use mk_data::cards::CARD_RAGE;
        use mk_data::enemies::ENEMY_CENTAUR_OUTRIDERS;
        use mk_types::scoring::ExpansionId;

        let token_id = format!("{ENEMY_CENTAUR_OUTRIDERS}_1");
        let mut state = setup_combat_state(
            &[token_id.as_str()],
            vec![CARD_RAGE, CARD_RAGE, CARD_RAGE],
        );
        state.scenario_config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
        state.scenario_config.just_fame_variant = true;

        let base_fame = mk_data::enemies::get_enemy(ENEMY_CENTAUR_OUTRIDERS)
            .unwrap()
            .fame;
        let expected_fame = base_fame + 1;
        let pre = PreCombatSnapshot::from_state(&state);
        let weights = CombatEvalWeights::default();

        let bound = upper_bound(&state, &pre, 0, &weights);
        assert!(
            bound >= expected_fame as f64 * weights.fame,
            "upper bound {bound} must cover Just Fame defeat value {expected_fame}"
        );

        let result = search_combat(
            &state,
            &CombatSearchConfig {
                node_limit: 5_000,
                seed_rollouts: 4,
                ..Default::default()
            },
        );
        assert_eq!(result.fame_gained, expected_fame);
    }

    #[test]
    fn combat_search_fame_estimates_exclude_summoned_faction_enemies() {
        use mk_data::cards::CARD_RAGE;
        use mk_data::enemies::ENEMY_CENTAUR_OUTRIDERS;
        use mk_types::enums::EnemyColor;
        use mk_types::scoring::ExpansionId;
        use mk_types::state::CombatEnemyOrigin;

        let token_id = format!("{ENEMY_CENTAUR_OUTRIDERS}_1");
        let mut state = setup_combat_state(&[token_id.as_str()], vec![CARD_RAGE, CARD_RAGE]);
        state.scenario_config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
        state.scenario_config.just_fame_variant = true;
        {
            let combat = state.combat.as_mut().unwrap();
            combat.enemies[0].origin = CombatEnemyOrigin::Summoned {
                token_id: EnemyTokenId::from(token_id.as_str()),
                color: EnemyColor::Green,
            };
        }

        // projected_future_attack_fame (Block/RangedSiege) must ignore summoned enemy.
        assert_eq!(projected_future_attack_fame(&state).unwrap(), 0.0);

        // upper_bound must assign 0 fame to the summoned enemy.
        let pre = PreCombatSnapshot::from_state(&state);
        let weights = CombatEvalWeights::default();
        let expected_cards_only = state.players[0].hand.len() as f64 * weights.cards_remaining;
        assert_eq!(
            upper_bound(&state, &pre, 0, &weights),
            expected_cards_only,
            "upper_bound must exclude summoned enemy fame"
        );

        // projected_attack_fame progress branch (Attack phase, no declared targets).
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.players[0].combat_accumulator.attack.normal = 1;
        state.players[0].combat_accumulator.attack.normal_elements.physical = 1;
        assert_eq!(projected_attack_fame(&state).unwrap(), 0.0);

        // projected_attack_fame declared-sufficient branch.
        let inst = state.combat.as_ref().unwrap().enemies[0].instance_id.clone();
        state.combat.as_mut().unwrap().declared_attack_targets = Some(vec![inst]);
        state.combat.as_mut().unwrap().declared_attack_type = Some(CombatType::Melee);
        state.players[0].combat_accumulator.attack.normal = 20;
        state.players[0].combat_accumulator.attack.normal_elements.physical = 20;
        assert_eq!(projected_attack_fame(&state).unwrap(), 0.0);

        // Full oracle search yields 0 fame.
        let mut fresh = setup_combat_state(&[token_id.as_str()], vec![CARD_RAGE, CARD_RAGE]);
        fresh.scenario_config.enabled_expansions = vec![ExpansionId::ShadesOfTezla];
        fresh.scenario_config.just_fame_variant = true;
        fresh.combat.as_mut().unwrap().enemies[0].origin = CombatEnemyOrigin::Summoned {
            token_id: EnemyTokenId::from(token_id.as_str()),
            color: EnemyColor::Green,
        };
        let result = search_combat(
            &fresh,
            &CombatSearchConfig {
                node_limit: 5_000,
                seed_rollouts: 2,
                ..Default::default()
            },
        );
        assert_eq!(result.fame_gained, 0);
    }

    #[test]
    fn extract_max_block_handles_conditional_cold_toughness() {
        let ct = mk_data::cards::get_card(mk_data::cards::CARD_TOVAK_COLD_TOUGHNESS).unwrap();
        assert_eq!(extract_max_block(&ct.powered_effect), Some(5));
    }

    #[test]
    fn transposition_key_distinguishes_combat_garrison_fame_gained() {
        let mut s1 = setup_combat_state(&["prowlers_1"], vec![CARD_RAGE]);
        let mut s2 = s1.clone();
        s1.combat_garrison_fame_gained = 4;
        s2.combat_garrison_fame_gained = 2;
        assert_ne!(
            build_combat_transposition_key(&s1, None),
            build_combat_transposition_key(&s2, None),
        );
        // Delta encoding against a root with a different value must also differ.
        let root = s1.clone();
        assert_ne!(
            build_combat_transposition_key(&s1, Some(&root)),
            build_combat_transposition_key(&s2, Some(&root)),
        );
    }

    #[test]
    fn attack_with_defeat_bonus_deferred_tracker_keeps_combat_search_bounds_sound() {
        use mk_types::enums::AttackElement;
        use mk_types::pending::{AttackDefeatFameTracker, DeferredPending};

        let base_tracker = AttackDefeatFameTracker {
            source_card_id: None,
            attack_type: CombatType::Ranged,
            element: AttackElement::Physical,
            amount: 3,
            remaining: 3,
            fame: 0,
            reputation_per_defeat: None,
            fame_per_defeat: None,
            armor_reduction_per_defeat: None,
        };

        // Card already left hand; only deferred armor-reduction tracker remains.
        let mut armor_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        assert!(!state_has_special_defeat_or_armor_reduction(&armor_state));
        let mut armor_trackers = arrayvec::ArrayVec::new();
        armor_trackers.push(AttackDefeatFameTracker {
            armor_reduction_per_defeat: Some(1),
            ..base_tracker.clone()
        });
        armor_state.players[0]
            .pending
            .deferred
            .push(DeferredPending::AttackDefeatFame(armor_trackers));
        assert!(state_has_special_defeat_or_armor_reduction(&armor_state));

        // Card already left hand; only deferred fame-per-defeat tracker remains.
        let mut fame_state = setup_combat_state(&[&format_enemy_token_id(ENEMY_PROWLERS, 1)], vec![]);
        assert!(!state_can_exceed_score_bound(&fame_state));
        let mut fame_trackers = arrayvec::ArrayVec::new();
        fame_trackers.push(AttackDefeatFameTracker {
            fame_per_defeat: Some(1),
            ..base_tracker
        });
        fame_state.players[0]
            .pending
            .deferred
            .push(DeferredPending::AttackDefeatFame(fame_trackers));
        assert!(state_can_exceed_score_bound(&fame_state));
    }

    #[test]
    fn rush_of_adrenaline_prevents_unsound_bound_pruning() {
        use mk_data::cards::CARD_RUSH_OF_ADRENALINE;
        use mk_types::modifier::{
            ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RushOfAdrenalineMode,
        };

        let rush_def = mk_data::cards::get_card(CARD_RUSH_OF_ADRENALINE).unwrap();
        assert!(effect_can_exceed_score_bound(&rush_def.basic_effect));
        assert!(effect_can_exceed_score_bound(&rush_def.powered_effect));
        assert!(effect_has_special_defeat_or_armor_reduction(
            &rush_def.basic_effect
        ));
        assert!(effect_has_special_defeat_or_armor_reduction(
            &rush_def.powered_effect
        ));

        let prowlers = mk_data::enemy_piles::format_enemy_token_id(
            mk_data::enemies::ENEMY_PROWLERS,
            1,
        );
        let mut state = setup_combat_state(&[prowlers.as_str()], vec![CARD_RUSH_OF_ADRENALINE]);
        assert!(state_can_exceed_score_bound(&state));
        assert!(state_has_special_defeat_or_armor_reduction(&state));

        // Also when card is no longer in hand and only the active modifier remains
        state.players[0].hand.clear();
        let pid = state.players[0].id.clone();
        crate::modifiers::push_modifier(
            &mut state,
            0,
            CARD_RUSH_OF_ADRENALINE,
            ModifierSource::Card {
                card_id: CardId::from(CARD_RUSH_OF_ADRENALINE),
                player_id: pid,
            },
            ModifierDuration::Turn,
            ModifierScope::SelfScope,
            ModifierEffect::RushOfAdrenalineActive {
                mode: RushOfAdrenalineMode::Basic,
                remaining_draws: 3,
                thrown_first_wound: false,
            },
        );
        assert!(state_can_exceed_score_bound(&state));
        assert!(state_has_special_defeat_or_armor_reduction(&state));
    }

    #[test]
    fn search_combat_handles_flame_wave_per_enemy_scaling() {
        let def = mk_data::cards::get_card(mk_data::cards::CARD_FLAME_WALL).unwrap();
        assert!(contains_scaled_attack(
            &def.powered_effect,
            CombatPhase::Attack,
            false
        ));
        assert!(!contains_scaled_attack(
            &def.powered_effect,
            CombatPhase::RangedSiege,
            false
        ));
        assert!(effect_has_special_defeat_or_armor_reduction(&def.powered_effect));

        let dragon = mk_data::enemy_piles::format_enemy_token_id(
            mk_data::enemies::ENEMY_SWAMP_DRAGON,
            1,
        );
        let prowlers_1 = mk_data::enemy_piles::format_enemy_token_id(
            mk_data::enemies::ENEMY_PROWLERS,
            1,
        );
        let prowlers_2 = mk_data::enemy_piles::format_enemy_token_id(
            mk_data::enemies::ENEMY_PROWLERS,
            2,
        );
        let mut state = setup_combat_state(
            &[dragon.as_str(), prowlers_1.as_str(), prowlers_2.as_str()],
            vec![mk_data::cards::CARD_FLAME_WALL],
        );
        state.time_of_day = mk_types::enums::TimeOfDay::Night;
        state.source.dice.clear();
        state.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: mk_types::enums::ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        state.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: mk_types::enums::ManaColor::Black,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let combat = state.combat.as_mut().unwrap();
        combat.phase = CombatPhase::Attack;
        for enemy in &mut combat.enemies {
            enemy.is_blocked = true;
            enemy.damage_assigned = true;
        }
        assert!(state_has_special_defeat_or_armor_reduction(&state));

        let result = search_combat(
            &state,
            &CombatSearchConfig {
                node_limit: 5_000,
                seed_rollouts: 0,
                ..Default::default()
            },
        );
        // Swamp Dragon (armor 9, fame 7) requires Flame Wave's 5 + 2*3 = 11 Fire Attack.
        // Base 5 or hardcoded 7 can only defeat the two Prowlers (fame 4).
        assert_eq!(result.fame_gained, 7);
    }

    #[test]
    fn attack_phase_ranged_and_siege_not_pruned_or_dropped_by_search_helpers() {
        use mk_data::cards::{CARD_FIREBALL, CARD_SWIFTNESS};
        use mk_data::enemies::ENEMY_PROWLERS;
        use mk_types::enums::{CombatPhase, ManaColor};
        use mk_types::legal_action::LegalAction;
        use mk_types::state::{ManaToken, ManaTokenSource};

        // Swiftness powered (Ranged 3) defeats Prowlers (armor 3) in Attack phase;
        // selects_infeasible_attack_targets must NOT prune SubsetConfirm.
        let mut state = setup_combat_state(&[ENEMY_PROWLERS], vec![CARD_SWIFTNESS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        state.source.dice.clear();
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::White,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let mut undo = UndoStack::new();
        let epoch = state.action_epoch;
        apply_legal_action(&mut state, &mut undo, 0, &LegalAction::SubsetSelect { index: 0 }, epoch)
            .unwrap();
        assert!(
            !selects_infeasible_attack_targets(&LegalAction::SubsetConfirm, &state),
            "Attack-phase pruning must include Ranged 3 from Swiftness powered"
        );

        let swiftness = mk_data::cards::get_card(CARD_SWIFTNESS).unwrap();
        assert_eq!(
            phase_attack_total(&swiftness.powered_effect, CombatPhase::Attack, false),
            3
        );
        assert_eq!(max_future_melee_attack(&state), 3);

        // Fireball (Ranged Fire 5 / Siege Fire 8) counts in Attack-phase projection.
        let fb_state = setup_combat_state(&[ENEMY_PROWLERS], vec![CARD_FIREBALL]);
        assert_eq!(max_future_melee_attack(&fb_state), 8);
        let scaled_ranged = mk_types::effect::CardEffect::Scaling {
            factor: mk_types::effect::ScalingFactor::PerEnemy,
            base_effect: Box::new(mk_types::effect::CardEffect::GainAttack {
                amount: 1,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            }),
            bonus_per_count: Some(1),
            maximum: None,
        };
        assert!(contains_scaled_attack(&scaled_ranged, CombatPhase::Attack, false));
    }
}
