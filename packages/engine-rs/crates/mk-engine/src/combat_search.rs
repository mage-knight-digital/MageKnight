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

use mk_data::cards::{CARD_STOUT_RESOLVE, CARD_WOUND};
use mk_types::enums::{CombatPhase, CombatType, Element, ResistanceElement, SidewaysAs};
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::state::{CombatEnemy, CombatEnemyOrigin, ElementalValues, GameState};

use crate::action_pipeline::{apply_legal_action, ApplyResult};
use crate::legal_actions::enumerate_legal_actions;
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
        CombatPhase::Attack => elems.melee.total(),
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
            scaled && matches!(
                (phase, combat_type),
                (CombatPhase::Attack, CombatType::Melee)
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
            CombatPhase::RangedSiege if c.is_volkare_combat() => !state
                .active_modifiers
                .iter()
                .any(|m| matches!(m.effect, mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. })),
            CombatPhase::AssignDamage if c.is_volkare_combat() => !c.has_paralyze_damage_to_hero,
            _ => true,
        }
    })
}

fn step(state: &GameState, action: &LegalAction) -> Option<(GameState, LegalActionSet)> {
    let mut child = state.clone();
    let mut undo = UndoStack::new();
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
    let mut undo = UndoStack::new();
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

/// Sound, compact, equality-checked transposition key for single-player (`players[0]`) DFS.
///
/// Unlike [`combat_resolution_cache_hash`], which hashes the complete serialized
/// `GameState` for exact action-replay caching, `CombatTranspositionKey` packs the
/// canonical combat-relevant state into a single compact `Box<[u8]>` buffer and
/// canonicalizes only field orderings that preserve all legal future actions,
/// scoring, and replay legality. Comparing keys checks exact byte equality (`Eq`)
/// rather than trusting a 64-bit hash alone.
///
/// Note: single-player `players[0]` scope matches `search_combat`; nonzero-player
/// and cooperative search are out of scope here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CombatTranspositionKey(Box<[u8]>);

impl CombatTranspositionKey {
    /// Byte length of the packed canonical key (useful for memory diagnostics).
    pub fn encoded_len(&self) -> usize {
        self.0.len()
    }
}

struct KeyEncoder {
    buf: Vec<u8>,
}

impl KeyEncoder {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
        }
    }

    fn finish(self) -> CombatTranspositionKey {
        CombatTranspositionKey(self.buf.into_boxed_slice())
    }

    fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    fn write_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    fn write_i8(&mut self, v: i8) {
        self.buf.push(v as u8);
    }

    fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn write_u32(&mut self, v: u32) {
        self.write_u64(u64::from(v));
    }

    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    fn write_u64(&mut self, mut v: u64) {
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.buf.push(byte);
                break;
            }
            self.buf.push(byte | 0x80);
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        self.write_usize(bytes.len());
        self.buf.extend_from_slice(bytes);
    }

    fn write_str(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    fn write_option<T, F>(&mut self, opt: &Option<T>, f: F)
    where
        F: FnOnce(&mut Self, &T),
    {
        match opt {
            None => self.write_u8(0),
            Some(val) => {
                self.write_u8(1);
                f(self, val);
            }
        }
    }

    fn write_slice<T, F>(&mut self, items: &[T], mut f: F)
    where
        F: FnMut(&mut Self, &T),
    {
        self.write_usize(items.len());
        for item in items {
            f(self, item);
        }
    }

    fn write_if_changed<F>(&mut self, same_as_root: bool, f: F)
    where
        F: FnOnce(&mut Self),
    {
        if same_as_root {
            self.write_u8(0);
        } else {
            self.write_u8(1);
            f(self);
        }
    }

    fn write_mana_color(&mut self, c: mk_types::enums::ManaColor) {
        use mk_types::enums::ManaColor;
        self.write_u8(match c {
            ManaColor::Red => 0,
            ManaColor::Blue => 1,
            ManaColor::Green => 2,
            ManaColor::White => 3,
            ManaColor::Gold => 4,
            ManaColor::Black => 5,
        });
    }

    fn write_basic_mana_color(&mut self, c: mk_types::enums::BasicManaColor) {
        use mk_types::enums::BasicManaColor;
        self.write_u8(match c {
            BasicManaColor::Red => 0,
            BasicManaColor::Blue => 1,
            BasicManaColor::Green => 2,
            BasicManaColor::White => 3,
        });
    }

    fn write_element(&mut self, e: Element) {
        self.write_u8(match e {
            Element::Physical => 0,
            Element::Fire => 1,
            Element::Ice => 2,
            Element::ColdFire => 3,
        });
    }

    fn write_hex_coord(&mut self, h: mk_types::hex::HexCoord) {
        self.write_i32(h.q);
        self.write_i32(h.r);
    }

    fn write_crystals(&mut self, c: mk_types::state::Crystals) {
        let mk_types::state::Crystals {
            red,
            blue,
            green,
            white,
        } = c;
        self.write_u8(red);
        self.write_u8(blue);
        self.write_u8(green);
        self.write_u8(white);
    }

    fn write_elemental_values(&mut self, ev: &ElementalValues) {
        let ElementalValues {
            physical,
            fire,
            ice,
            cold_fire,
        } = *ev;
        self.write_u32(physical);
        self.write_u32(fire);
        self.write_u32(ice);
        self.write_u32(cold_fire);
    }

    fn write_accumulated_attack(&mut self, atk: &mk_types::state::AccumulatedAttack) {
        let mk_types::state::AccumulatedAttack {
            normal,
            ranged,
            siege,
            normal_elements,
            ranged_elements,
            siege_elements,
        } = atk;
        self.write_u32(*normal);
        self.write_u32(*ranged);
        self.write_u32(*siege);
        self.write_elemental_values(normal_elements);
        self.write_elemental_values(ranged_elements);
        self.write_elemental_values(siege_elements);
    }

    fn write_mana_token(&mut self, token: &mk_types::state::ManaToken) {
        let mk_types::state::ManaToken {
            color,
            source,
            cannot_power_spells,
        } = *token;
        self.write_mana_color(color);
        self.write_u8(match source {
            mk_types::state::ManaTokenSource::Die => 0,
            mk_types::state::ManaTokenSource::Crystal => 1,
            mk_types::state::ManaTokenSource::Effect => 2,
            mk_types::state::ManaTokenSource::Immediate => 3,
        });
        self.write_bool(cannot_power_spells);
    }

    fn write_unit(&mut self, unit: &mk_types::state::PlayerUnit) {
        use mk_types::enums::UnitState;
        let mk_types::state::PlayerUnit {
            instance_id,
            unit_id,
            level,
            state,
            wounded,
            poisoned,
            used_resistance_this_combat,
            used_ability_indices,
            mana_token,
        } = unit;
        self.write_str(instance_id.as_str());
        self.write_str(unit_id.as_str());
        self.write_u8(*level);
        self.write_u8(match state {
            UnitState::Ready => 0,
            UnitState::Spent => 1,
        });
        self.write_bool(*wounded);
        self.write_bool(*poisoned);
        self.write_bool(*used_resistance_this_combat);
        let sorted_abilities = sorted_unstable_copy(used_ability_indices);
        self.write_slice(&sorted_abilities, |e, idx| e.write_u32(*idx));
        self.write_option(mana_token, |e, tok| e.write_mana_token(tok));
    }

    fn write_enemy(&mut self, enemy: &mk_types::state::CombatEnemy) {
        use mk_types::enums::EnemyColor;
        use mk_types::state::CombatEnemyOrigin;
        let mk_types::state::CombatEnemy {
            instance_id,
            enemy_id,
            is_blocked,
            is_defeated,
            damage_assigned,
            is_required_for_conquest,
            summoned_by_instance_id,
            is_summoner_hidden,
            attacks_blocked,
            attacks_damage_assigned,
            attacks_cancelled,
            origin,
        } = enemy;
        self.write_str(instance_id.as_str());
        self.write_str(enemy_id.as_str());
        self.write_bool(*is_blocked);
        self.write_bool(*is_defeated);
        self.write_bool(*damage_assigned);
        self.write_bool(*is_required_for_conquest);
        self.write_option(summoned_by_instance_id, |e, id| e.write_str(id.as_str()));
        self.write_bool(*is_summoner_hidden);
        self.write_slice(attacks_blocked, |e, b| e.write_bool(*b));
        self.write_slice(attacks_damage_assigned, |e, b| e.write_bool(*b));
        self.write_slice(attacks_cancelled, |e, b| e.write_bool(*b));
        match origin {
            CombatEnemyOrigin::MapToken {
                hex_coord,
                token_id,
            } => {
                self.write_u8(0);
                self.write_hex_coord(*hex_coord);
                self.write_str(token_id.as_str());
            }
            CombatEnemyOrigin::Summoned { token_id, color } => {
                self.write_u8(1);
                self.write_str(token_id.as_str());
                self.write_u8(match color {
                    EnemyColor::Green => 0,
                    EnemyColor::Red => 1,
                    EnemyColor::Brown => 2,
                    EnemyColor::Violet => 3,
                    EnemyColor::Gray => 4,
                    EnemyColor::White => 5,
                });
            }
            CombatEnemyOrigin::SummonedReturned => self.write_u8(2),
            CombatEnemyOrigin::EncounterOnly { token_id } => {
                self.write_u8(3);
                self.write_option(token_id, |e, id| e.write_str(id.as_str()));
            }
            CombatEnemyOrigin::VolkareTroop { token_id } => {
                self.write_u8(4);
                self.write_str(token_id.as_str());
            }
            CombatEnemyOrigin::VolkarePersonal { die_color } => {
                self.write_u8(5);
                self.write_mana_color(*die_color);
            }
            CombatEnemyOrigin::FactionLeader { faction, level, hex_coord } => {
                self.write_u8(7);
                self.write_str(mk_data::faction_leaders::leader_id_for_faction(*faction));
                self.write_u8(*level);
                self.write_option(hex_coord, |e, coord| e.write_hex_coord(*coord));
            }
            CombatEnemyOrigin::Pursuer {
                pursuer_id,
                token_id,
                color,
            } => {
                self.write_u8(6);
                self.write_u64(*pursuer_id);
                self.write_str(token_id.as_str());
                self.write_u8(match color {
                    EnemyColor::Green => 0,
                    EnemyColor::Red => 1,
                    EnemyColor::Brown => 2,
                    EnemyColor::Violet => 3,
                    EnemyColor::Gray => 4,
                    EnemyColor::White => 5,
                });
            }
            CombatEnemyOrigin::Incantation { token_id, color } => {
                self.write_u8(7);
                self.write_str(token_id.as_str());
                self.write_u8(match color {
                    EnemyColor::Green => 0,
                    EnemyColor::Red => 1,
                    EnemyColor::Brown => 2,
                    EnemyColor::Violet => 3,
                    EnemyColor::Gray => 4,
                    EnemyColor::White => 5,
                });
            }
        }
    }

    fn write_source_die(&mut self, die: &mk_types::state::SourceDie) {
        let mk_types::state::SourceDie {
            id,
            color,
            is_depleted,
            taken_by_player_id,
        } = die;
        self.write_str(id.as_str());
        self.write_mana_color(*color);
        self.write_bool(*is_depleted);
        self.write_option(taken_by_player_id, |e, pid| e.write_str(pid.as_str()));
    }

    fn write_enemy_token_piles(&mut self, piles: &mk_types::state::EnemyTokenPiles) {
        let mk_types::state::EnemyTokenPiles {
            green_draw,
            green_discard,
            red_draw,
            red_discard,
            brown_draw,
            brown_discard,
            violet_draw,
            violet_discard,
            gray_draw,
            gray_discard,
            white_draw,
            white_discard,
            faction_piles,
        } = piles;
        for list in [
            green_draw,
            green_discard,
            red_draw,
            red_discard,
            brown_draw,
            brown_discard,
            violet_draw,
            violet_discard,
            gray_draw,
            gray_discard,
            white_draw,
            white_discard,
        ] {
            self.write_slice(list, |e, id| e.write_str(id.as_str()));
        }
        self.write_usize(faction_piles.len());
        for (&faction, fp) in faction_piles {
            self.write_u8(match faction {
                mk_types::enums::Faction::Elementalist => 0,
                mk_types::enums::Faction::DarkCrusaders => 1,
            });
            let mk_types::state::FactionEnemyPiles {
                green_draw,
                green_discard,
                brown_draw,
                brown_discard,
                red_draw,
                red_discard,
            } = fp;
            for list in [
                green_draw,
                green_discard,
                brown_draw,
                brown_discard,
                red_draw,
                red_discard,
            ] {
                self.write_slice(list, |e, id| e.write_str(id.as_str()));
            }
        }
    }

    fn write_faction_token_piles(&mut self, piles: &mk_types::state::FactionTokenPiles) {
        let mk_types::state::FactionTokenPiles {
            elementalist_draw,
            elementalist_discard,
            dark_crusaders_draw,
            dark_crusaders_discard,
        } = piles;
        for list in [
            elementalist_draw,
            elementalist_discard,
            dark_crusaders_draw,
            dark_crusaders_discard,
        ] {
            self.write_slice(list, |e, id| e.write_str(id.as_str()));
        }
    }

    fn write_game_decks(&mut self, decks: &mk_types::state::GameDecks) {
        let mk_types::state::GameDecks {
            spell_deck,
            advanced_action_deck,
            artifact_deck,
            artifact_deck_initialized,
            unit_deck,
            elite_unit_deck,
        } = decks;
        self.write_slice(spell_deck, |e, id| e.write_str(id.as_str()));
        self.write_slice(advanced_action_deck, |e, id| e.write_str(id.as_str()));
        self.write_bool(*artifact_deck_initialized);
        self.write_slice(artifact_deck, |e, id| e.write_str(id.as_str()));
        self.write_slice(unit_deck, |e, id| e.write_str(id.as_str()));
        self.write_slice(elite_unit_deck, |e, id| e.write_str(id.as_str()));
    }

    fn write_game_offers(&mut self, offers: &mk_types::state::GameOffers) {
        let mk_types::state::GameOffers {
            spells,
            advanced_actions,
            units,
            artifacts,
            common_skills,
            monastery_advanced_actions,
        } = offers;
        self.write_slice(spells, |e, id| e.write_str(id.as_str()));
        self.write_slice(advanced_actions, |e, id| e.write_str(id.as_str()));
        self.write_slice(units, |e, id| e.write_str(id.as_str()));
        self.write_slice(artifacts, |e, id| e.write_str(id.as_str()));
        self.write_slice(common_skills, |e, id| e.write_str(id.as_str()));
        self.write_slice(monastery_advanced_actions, |e, id| e.write_str(id.as_str()));
    }
}

#[derive(serde::Serialize)]
struct CanonicalModifierPayload<'a> {
    source: &'a mk_types::modifier::ModifierSource,
    duration: mk_types::modifier::ModifierDuration,
    scope: &'a mk_types::modifier::ModifierScope,
    effect: &'a mk_types::modifier::ModifierEffect,
    created_at_round: u32,
    created_by_player_id: &'a mk_types::ids::PlayerId,
}

fn sorted_clone<T: Clone + Ord>(items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    out.sort();
    out
}

fn sorted_unstable_copy<T: Copy + Ord>(items: &[T]) -> Vec<T> {
    let mut out = items.to_vec();
    out.sort_unstable();
    out
}

fn encode_modifiers(enc: &mut KeyEncoder, modifiers: &[mk_types::modifier::ActiveModifier]) {
    use mk_types::modifier::{ActiveModifier, ModifierEffect};

    if modifiers.is_empty() {
        enc.write_usize(0);
        return;
    }

    let mut movement_bonus_count = 0usize;
    let mut attack_block_bonus_count = 0usize;
    let mut soul_harvester_count = 0usize;
    let mut burning_shield_count = 0usize;
    let mut dueling_count = 0usize;
    let mut attack_conversion_count = 0usize;
    let mut hero_damage_reduction_count = 0usize;
    let mut faction_token_mod_count = 0usize;
    let mut shapeshift_count = 0usize;
    let mut encoded = Vec::with_capacity(modifiers.len());

    for modifier in modifiers {
        let ActiveModifier {
            // Synthetic monotonic ID minted from `next_instance_counter`; stripped so
            // permutation-equivalent modifier creation orders share a transposition key.
            id: _,
            source,
            duration,
            scope,
            effect,
            created_at_round,
            created_by_player_id,
        } = modifier;

        match effect {
            ModifierEffect::MovementCardBonus { .. } => movement_bonus_count += 1,
            ModifierEffect::AttackBlockCardBonus { .. } => attack_block_bonus_count += 1,
            ModifierEffect::SoulHarvesterCrystalTracking { .. } => soul_harvester_count += 1,
            ModifierEffect::BurningShieldActive { .. } => burning_shield_count += 1,
            ModifierEffect::DuelingTarget { .. } => dueling_count += 1,
            ModifierEffect::ConvertAttackElement { .. } => attack_conversion_count += 1,
            ModifierEffect::HeroDamageReduction { .. } => hero_damage_reduction_count += 1,
            ModifierEffect::ShapeshiftActive { .. } => shapeshift_count += 1,
            ModifierEffect::SingleCardElement { .. }
            | ModifierEffect::SingleCardRanged
            | ModifierEffect::PhysicalAttackSourceBonus { .. }
            | ModifierEffect::IgnoreNextWound => faction_token_mod_count += 1,
            _ => {}
        }

        let payload = CanonicalModifierPayload {
            source,
            duration: *duration,
            scope,
            effect,
            created_at_round: *created_at_round,
            created_by_player_id,
        };
        encoded.push(
            serde_json::to_vec(&payload)
                .expect("ActiveModifier payload serialization must be infallible"),
        );
    }

    // One-shot/tracking modifiers and sequential element conversions can be
    // order-sensitive when multiple modifiers of the same kind coexist.
    if movement_bonus_count <= 1
        && attack_block_bonus_count <= 1
        && soul_harvester_count <= 1
        && burning_shield_count <= 1
        && dueling_count <= 1
        && attack_conversion_count <= 1
        && hero_damage_reduction_count <= 1
        && faction_token_mod_count <= 1
        && shapeshift_count <= 1
    {
        encoded.sort_unstable();
    }

    enc.write_slice(&encoded, |e, bytes| e.write_bytes(bytes));
}

fn hex_tokens_match(
    left: &mk_types::state::MapState,
    right: &mk_types::state::MapState,
) -> bool {
    if left.hexes.len() != right.hexes.len() {
        return false;
    }
    left.hexes.iter().zip(right.hexes.iter()).all(|((k1, h1), (k2, h2))| {
        k1 == k2
            && h1.enemies == h2.enemies
            && h1
                .ruins_token
                .as_ref()
                .map(|r| (&r.token_id, r.is_revealed))
                == h2
                    .ruins_token
                    .as_ref()
                    .map(|r| (&r.token_id, r.is_revealed))
    })
}

fn build_combat_transposition_key(
    state: &GameState,
    root: Option<&GameState>,
) -> CombatTranspositionKey {
    let mut enc = KeyEncoder::new();

    let GameState {
        // Constant single-player-combat metadata (explicitly omitted).
        phase: _,
        darkness_fallen: _,
        portal_closed: _,
        round: _,
        turn_order: _,
        current_player_index: _,
        end_of_round_announced_by,
        players_with_final_turn,
        round_phase: _,
        available_tactics: _,
        removed_tactics: _,
        dummy_player_tactic: _,
        tactics_selection_order: _,
        current_tactic_selector: _,
        city_level: _,
        cities: _,
        scenario_id: _,
        scenario_config: _,
        scenario_end_triggered: _,
        final_turns_remaining: _,
        winning_player_id: _,
        pending_cooperative_assault: _,
        cooperative_assault: _,
        pending_cooperative_assault_end_turn: _,
        faction_leaders,
        pursuing_enemies: _,
        pending_volkare_attack: _,
        last_volkare_attack_outcome: _,
        pending_volkare_coop: _,
        last_volkare_coop_outcome: _,
        final_score_result: _,
        dummy_player,
        volkare: _,
        volkare_camp: _,
        // Monotonic counters/transient buffers (explicitly omitted).
        action_epoch: _,
        next_instance_counter: _,
        event_buffer: _,
        completed_combat: _,
        // Combat-relevant state.
        turn_number,
        time_of_day,
        players,
        map,
        combat,
        pvp_combat: _,
        source,
        offers,
        enemy_tokens,
        ruins_tokens: _,
        faction_tokens: faction_token_piles,
        decks,
        active_modifiers,
        rng,
        wound_pile_count,
        game_ended,
        interactive_skill_center,
        pending_source_opening_returns,
        night_incantation_players: _,
        magical_seals,
        ghostly_attacks: _,
        pending_ghostly_attack,
        pending_action_upgrades: _,
        combat_garrison_fame_gained,
        hero_auction: _,
        volkare_quest: _,
        initial_aa_draft: _,
    } = state;

    let player = &players[0];
    let root_player = root.map(|r| &r.players[0]);
    let mk_types::state::PlayerState {
        id,
        hero: _,
        team: _,
        position: _,
        turn_move_history: _,
        fame,
        relic_pieces,
        level,
        reputation,
        armor,
        hand_limit,
        command_tokens,
        hand,
        deck,
        discard,
        play_area,
        removed_cards,
        drafted_aa_cards: _,
        pending_drafted_aa_insert: _,
        units,
        bonds_of_loyalty_unit_instance_id,
        attached_banners,
        skills,
        skill_cooldowns,
        skill_flip_state,
        remaining_hero_skills,
        master_of_chaos_state,
        kept_enemy_tokens,
        keepable_enemy_tokens,
        faction_tokens,
        used_faction_tokens_this_turn,
        crystals,
        spent_crystals_this_turn,
        selected_tactic,
        tactic_state,
        pure_mana,
        used_die_ids,
        mana_draw_die_ids,
        mana_used_this_turn,
        combat_accumulator,
        move_points,
        influence_points,
        healing_points,
        enemies_defeated_this_turn,
        cards_played_this_turn,
        wounds_healed_from_hand_this_turn,
        units_healed_this_turn,
        units_attacked_or_blocked_this_turn,
        units_recruited_this_interaction,
        spell_colors_cast_this_turn,
        spells_cast_by_color_this_turn,
        meditation_hand_limit_bonus,
        wounds_received_this_turn,
        time_bending_set_aside_cards,
        mysterious_box_state,
        maze_entry,
        last_move_from: _,
        end_turn_step,
        scheduled_card_effects,
        pending_incantation_crystal_rolls: _,
        flags,
        pending,
    } = player;

    let mk_types::pending::PendingQueue {
        active: pending_active_opt,
        deferred: pending_deferred_arr,
        continuation: pending_continuation,
        stashed_turn_start_pending,
        mana_overload: pending_mana_overload,
    } = pending;

    // Hand/play_area/pure_mana order is only permutation-invariant when no active
    // pending choice exists; pending choices can store hand indices (`DiscardThenContinue`,
    // `BoostTarget`), read `play_area.last()`, or store `token_index` (`PolarizationConvert`).
    // Standalone keys (`root.is_none()`) and hands containing `stout_resolve` also keep `hand`
    // order distinct because powered Stout Resolve discards non-Wound cards by hand position.
    // Restricted (`cannot_power_spells`) or immediate-spend tokens also make `pure_mana`
    // order significant because token consumers select matching tokens by priority/order.
    let has_active_pending = pending_active_opt.is_some();
    let has_restricted_mana = pure_mana
        .iter()
        .any(|token| token.cannot_power_spells || token.is_immediate_spend());
    let preserve_hand_order = root.is_none()
        || has_active_pending
        || hand.iter().any(|card| card.as_str() == CARD_STOUT_RESOLVE);

    enc.write_if_changed(
        root.is_some_and(|r| {
            *end_of_round_announced_by == r.end_of_round_announced_by
                && *players_with_final_turn == r.players_with_final_turn
                && dummy_player.is_some() == r.dummy_player.is_some()
        }),
        |e| {
            e.write_option(end_of_round_announced_by, |e, pid| e.write_str(pid.as_str()));
            e.write_slice(players_with_final_turn, |e, pid| e.write_str(pid.as_str()));
            e.write_bool(dummy_player.is_some());
        },
    );
    enc.write_if_changed(root.is_some_and(|r| *turn_number == r.turn_number), |e| {
        e.write_u32(*turn_number);
    });
    enc.write_if_changed(root.is_some_and(|r| *time_of_day == r.time_of_day), |e| {
        e.write_u8(match time_of_day {
            mk_types::enums::TimeOfDay::Day => 0,
            mk_types::enums::TimeOfDay::Night => 1,
        });
    });
    enc.write_if_changed(
        root.is_some_and(|r| {
            magical_seals == &r.magical_seals
                && *combat_garrison_fame_gained == r.combat_garrison_fame_gained
                && pending_ghostly_attack.as_ref().map(|p| (p.target_player_idx, p.phase))
                    == r.pending_ghostly_attack
                        .as_ref()
                        .map(|p| (p.target_player_idx, p.phase))
        }),
        |e| {
            e.write_slice(magical_seals, |e, seal| {
                e.write_u32(seal.row);
                e.write_u32(seal.threshold);
                e.write_mana_color(seal.color);
            });
            e.write_u32(*combat_garrison_fame_gained);
            e.write_bool(pending_ghostly_attack.is_some());
            if let Some(pending) = pending_ghostly_attack {
                e.write_usize(pending.target_player_idx);
                e.write_u8(match pending.phase {
                    mk_types::state::GhostlyAttackPhase::AwaitingResponse => 0,
                    mk_types::state::GhostlyAttackPhase::InLimitedCombat => 1,
                    mk_types::state::GhostlyAttackPhase::InFullTurn => 2,
                });
            }
        },
    );

    enc.write_if_changed(root_player.is_some_and(|rp| *id == rp.id), |e| {
        e.write_str(id.as_str());
    });
    enc.write_u32(((*fame << 1) ^ (*fame >> 31)) as u32);
    enc.write_u32(*relic_pieces);
    enc.write_u32(*level);
    enc.write_i8(*reputation);
    enc.write_u32(*armor);
    enc.write_u32(*hand_limit);
    enc.write_u32(*command_tokens);

    if preserve_hand_order {
        enc.write_slice(hand, |e, c| e.write_str(c.as_str()));
    } else {
        let sorted_hand = sorted_clone(hand);
        enc.write_slice(&sorted_hand, |e, c| e.write_str(c.as_str()));
    }
    if has_active_pending {
        enc.write_slice(play_area, |e, c| e.write_str(c.as_str()));
    } else {
        let sorted_play = sorted_clone(play_area);
        enc.write_slice(&sorted_play, |e, c| e.write_str(c.as_str()));
    }

    if has_active_pending || has_restricted_mana {
        enc.write_slice(pure_mana, |e, t| e.write_mana_token(t));
    } else {
        let sorted_mana = sorted_clone(pure_mana);
        enc.write_slice(&sorted_mana, |e, t| e.write_mana_token(t));
    }

    // Rarely-mutated player fields are elided to a 1-byte tag when equal to `root`.
    enc.write_if_changed(root_player.is_some_and(|rp| *deck == rp.deck), |e| {
        e.write_slice(deck, |e, c| e.write_str(c.as_str()));
    });
    enc.write_if_changed(root_player.is_some_and(|rp| *discard == rp.discard), |e| {
        e.write_slice(discard, |e, c| e.write_str(c.as_str()));
    });
    let sorted_removed = sorted_clone(removed_cards);
    enc.write_slice(&sorted_removed, |e, c| e.write_str(c.as_str()));

    enc.write_slice(units, |e, u| e.write_unit(u));
    enc.write_if_changed(
        root_player.is_some_and(|rp| {
            *bonds_of_loyalty_unit_instance_id == rp.bonds_of_loyalty_unit_instance_id
        }),
        |e| e.write_option(bonds_of_loyalty_unit_instance_id, |e, id| e.write_str(id.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *attached_banners == rp.attached_banners),
        |e| {
            e.write_slice(attached_banners, |e, b| {
                let mk_types::state::BannerAttachment {
                    banner_id,
                    unit_instance_id,
                    is_used_this_round,
                } = b;
                e.write_str(banner_id.as_str());
                e.write_str(unit_instance_id.as_str());
                e.write_bool(*is_used_this_round);
            });
        },
    );
    enc.write_if_changed(root_player.is_some_and(|rp| *skills == rp.skills), |e| {
        e.write_slice(skills, |e, s| e.write_str(s.as_str()));
    });

    let mk_types::state::SkillCooldowns {
        used_this_round,
        used_this_turn,
        used_this_combat,
        active_until_next_turn,
    } = skill_cooldowns;
    for list in [
        used_this_round,
        used_this_turn,
        used_this_combat,
        active_until_next_turn,
    ] {
        let sorted = sorted_clone(list);
        enc.write_slice(&sorted, |e, s| e.write_str(s.as_str()));
    }

    let mk_types::state::SkillFlipState { flipped_skills } = skill_flip_state;
    let sorted_flipped = sorted_clone(flipped_skills);
    enc.write_slice(&sorted_flipped, |e, s| e.write_str(s.as_str()));

    enc.write_if_changed(
        root_player.is_some_and(|rp| *remaining_hero_skills == rp.remaining_hero_skills),
        |e| e.write_slice(remaining_hero_skills, |e, s| e.write_str(s.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *master_of_chaos_state == rp.master_of_chaos_state),
        |e| {
            e.write_option(master_of_chaos_state, |e, m| {
                let mk_types::state::MasterOfChaosState {
                    position,
                    free_rotate_available,
                } = m;
                e.write_mana_color(*position);
                e.write_bool(*free_rotate_available);
            });
        },
    );
    let write_kept_token = |e: &mut KeyEncoder, k: &mk_types::state::KeptEnemyToken| {
        let mk_types::state::KeptEnemyToken {
            enemy_id,
            token_id,
            name,
            attack,
            attack_element,
            armor,
        } = k;
        e.write_str(enemy_id.as_str());
        e.write_option(token_id, |e, tid| e.write_str(tid.as_str()));
        e.write_str(name);
        e.write_u32(*attack);
        e.write_element(*attack_element);
        e.write_u32(*armor);
    };
    enc.write_if_changed(
        root_player.is_some_and(|rp| *kept_enemy_tokens == rp.kept_enemy_tokens),
        |e| e.write_slice(kept_enemy_tokens, write_kept_token),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *keepable_enemy_tokens == rp.keepable_enemy_tokens),
        |e| e.write_slice(keepable_enemy_tokens, write_kept_token),
    );

    enc.write_crystals(*crystals);
    enc.write_if_changed(
        root_player.is_some_and(|rp| *faction_tokens == rp.faction_tokens),
        |e| {
            let mut sorted_tokens: Vec<_> = faction_tokens.iter().collect();
            sorted_tokens.sort_by(|a, b| {
                a.token_id
                    .cmp(&b.token_id)
                    .then(a.acquired_this_turn.cmp(&b.acquired_this_turn))
            });
            e.write_slice(&sorted_tokens, |e, t| {
                e.write_str(t.token_id.as_str());
                e.write_bool(t.acquired_this_turn);
            });
        },
    );
    let sorted_used_faction_tokens = sorted_clone(used_faction_tokens_this_turn);
    enc.write_slice(&sorted_used_faction_tokens, |e, id| e.write_str(id.as_str()));
    enc.write_crystals(*spent_crystals_this_turn);
    enc.write_if_changed(
        root_player.is_some_and(|rp| *selected_tactic == rp.selected_tactic),
        |e| e.write_option(selected_tactic, |e, t| e.write_str(t.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *tactic_state == rp.tactic_state),
        |e| {
            let mk_types::state::TacticState {
                stored_mana_die,
                mana_steal_used_this_turn,
                sparing_power_stored,
                extra_turn_pending,
                mana_search_used_this_turn,
            } = tactic_state;
            e.write_option(stored_mana_die, |e, d| {
                e.write_str(d.die_id.as_str());
                e.write_mana_color(d.color);
            });
            e.write_bool(*mana_steal_used_this_turn);
            e.write_slice(sparing_power_stored, |e, c| e.write_str(c.as_str()));
            e.write_bool(*extra_turn_pending);
            e.write_bool(*mana_search_used_this_turn);
        },
    );

    let sorted_used_dice = sorted_clone(used_die_ids);
    enc.write_slice(&sorted_used_dice, |e, id| e.write_str(id.as_str()));
    let sorted_draw_dice = sorted_clone(mana_draw_die_ids);
    enc.write_slice(&sorted_draw_dice, |e, id| e.write_str(id.as_str()));
    let sorted_mana_used = sorted_unstable_copy(mana_used_this_turn);
    enc.write_slice(&sorted_mana_used, |e, c| e.write_mana_color(*c));

    let mk_types::state::CombatAccumulator {
        attack,
        assigned_attack,
        block,
        block_elements,
        swift_block_elements,
        assigned_block,
        assigned_block_elements,
    } = combat_accumulator;
    enc.write_accumulated_attack(attack);
    enc.write_accumulated_attack(assigned_attack);
    enc.write_u32(*block);
    enc.write_elemental_values(block_elements);
    enc.write_elemental_values(swift_block_elements);
    enc.write_u32(*assigned_block);
    enc.write_elemental_values(assigned_block_elements);

    enc.write_u32(*move_points);
    enc.write_u32(*influence_points);
    enc.write_u32(*healing_points);
    enc.write_u32(*enemies_defeated_this_turn);
    enc.write_u8(*cards_played_this_turn);
    enc.write_u32(*wounds_healed_from_hand_this_turn);

    let sorted_units_healed = sorted_clone(units_healed_this_turn);
    enc.write_slice(&sorted_units_healed, |e, id| e.write_str(id.as_str()));
    let sorted_units_attacked_or_blocked = sorted_clone(units_attacked_or_blocked_this_turn);
    enc.write_slice(&sorted_units_attacked_or_blocked, |e, id| {
        e.write_str(id.as_str())
    });
    let sorted_units_recruited = sorted_clone(units_recruited_this_interaction);
    enc.write_slice(&sorted_units_recruited, |e, id| e.write_str(id.as_str()));
    let sorted_spell_colors = sorted_unstable_copy(spell_colors_cast_this_turn);
    enc.write_slice(&sorted_spell_colors, |e, c| e.write_mana_color(*c));
    enc.write_usize(spells_cast_by_color_this_turn.len());
    for (color, count) in spells_cast_by_color_this_turn {
        enc.write_mana_color(*color);
        enc.write_u32(*count);
    }
    enc.write_u32(*meditation_hand_limit_bonus);

    let mk_types::state::WoundsReceived { hand: wh, discard: wd } = *wounds_received_this_turn;
    enc.write_u32(wh);
    enc.write_u32(wd);

    enc.write_if_changed(
        root_player.is_some_and(|rp| *time_bending_set_aside_cards == rp.time_bending_set_aside_cards),
        |e| e.write_slice(time_bending_set_aside_cards, |e, c| e.write_str(c.as_str())),
    );
    enc.write_if_changed(
        root_player.is_some_and(|rp| *mysterious_box_state == rp.mysterious_box_state),
        |e| {
            e.write_option(mysterious_box_state, |e, mb| {
                use mk_types::state::MysteriousBoxUsage;
                let mk_types::state::MysteriousBoxState {
                    revealed_artifact_id,
                    used_as,
                    played_card_from_hand_before_play,
                } = mb;
                e.write_str(revealed_artifact_id.as_str());
                e.write_u8(match used_as {
                    MysteriousBoxUsage::Unused => 0,
                    MysteriousBoxUsage::Basic => 1,
                    MysteriousBoxUsage::Powered => 2,
                    MysteriousBoxUsage::Banner => 3,
                });
                e.write_bool(*played_card_from_hand_before_play);
            });
        },
    );

    enc.write_u8({
        use mk_types::state::EndTurnStage;
        match end_turn_step {
            EndTurnStage::Start => 0,
            EndTurnStage::ScheduledEffects => 1,
            EndTurnStage::BannerProtection => 2,
            EndTurnStage::SourceOpening => 3,
            EndTurnStage::PrepareLevelUps => 4,
            EndTurnStage::LevelUpRewards => 5,
            EndTurnStage::AfterLongNight => 6,
            EndTurnStage::IncantationCrystalRolls => 7,
        }
    });

    if scheduled_card_effects.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        let bytes = serde_json::to_vec(scheduled_card_effects)
            .expect("ScheduledCardEffect serialization must be infallible");
        enc.write_bytes(&bytes);
    }

    enc.write_u32(flags.bits());

    match pending_active_opt {
        None => enc.write_u8(0),
        Some(active) => {
            enc.write_u8(1);
            let bytes =
                serde_json::to_vec(active).expect("ActivePending serialization must be infallible");
            enc.write_bytes(&bytes);
        }
    }
    if pending_deferred_arr.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        let bytes = serde_json::to_vec(pending_deferred_arr)
            .expect("DeferredPending serialization must be infallible");
        enc.write_bytes(&bytes);
    }
    if pending_continuation.is_empty() {
        enc.write_u8(0);
    } else {
        enc.write_u8(1);
        let bytes = serde_json::to_vec(pending_continuation)
            .expect("pending continuation serialization must be infallible");
        enc.write_bytes(&bytes);
    }
    match stashed_turn_start_pending {
        None => enc.write_u8(0),
        Some(stashed) => {
            enc.write_u8(1);
            let bytes = serde_json::to_vec(stashed)
                .expect("stashed_turn_start_pending serialization must be infallible");
            enc.write_bytes(&bytes);
        }
    }
    match pending_mana_overload {
        None => enc.write_u8(0),
        Some(mo) => {
            enc.write_u8(1);
            let bytes = serde_json::to_vec(mo)
                .expect("pending mana overload serialization must be infallible");
            enc.write_bytes(&bytes);
        }
    }

    enc.write_option(maze_entry, |e, entry| {
        e.write_hex_coord(entry.hex_coord);
        e.write_str(entry.site_type.as_str());
        e.write_option(&entry.chosen_unit_instance_id, |e, id| {
            e.write_str(id.as_str());
        });
        e.write_u32(entry.baseline_move_points);
    });
    // Shield marks change mid-combat (the level marker itself only moves afterwards).
    enc.write_usize(faction_leaders.len());
    for (faction, leader) in faction_leaders {
        let mk_types::state::FactionLeaderState {
            faction: _,
            initial_level: _,
            current_level,
            marked_levels,
            position: _,
            defeated,
        } = leader;
        enc.write_str(mk_data::faction_leaders::leader_id_for_faction(*faction));
        enc.write_u8(*current_level);
        enc.write_bool(*defeated);
        enc.write_usize(marked_levels.len());
        for (level, owner) in marked_levels {
            enc.write_u8(*level);
            enc.write_str(owner.as_str());
        }
    }
    enc.write_option(combat, |e, combat_state| {
        use mk_types::enums::CombatContext;
        let mk_types::state::CombatState {
            phase,
            enemies,
            wounds_this_combat,
            wounds_added_to_hand_this_combat,
            fame_gained,
            is_at_fortified_site,
            is_wall_fortified,
            wall_fortified_enemy_ids,
            units_allowed,
            allowed_unit_instance_id,
            maze_path,
            night_mana_rules,
            assault_origin,
            combat_hex_coord,
            all_damage_blocked_this_phase,
            discard_enemies_on_failure,
            combat_context,
            fame_multiplier,
            per_enemy_attack,
            cumbersome_reductions,
            cumbersome_attack_reductions,
            attack_damage_absorbed,
            used_defend,
            defend_bonuses,
            vampiric_armor_bonus,
            paid_thugs_damage_influence,
            paid_thugs_damage_influence_by_player,
            damage_redirects,
            enemy_assignments,
            cooperative_participants: _,
            active_cooperative_participant_idx: _,
            paid_heroes_assault_influence,
            declared_attack_targets,
            declared_attack_type,
            has_paralyze_damage_to_hero,
            wounds_to_hand_by_player,
            ranged_siege_defeats,
            city_color,
            secondary_city_color,
            defeat_order: _,
            faction_leader_attacked_in_phase,
            exhausted_leader_ids,
            interactive_combat,
        } = combat_state.as_ref();

        e.write_u8(match phase {
            CombatPhase::RangedSiege => 0,
            CombatPhase::Block => 1,
            CombatPhase::AssignDamage => 2,
            CombatPhase::Attack => 3,
        });
        e.write_slice(enemies, |e, enemy| e.write_enemy(enemy));
        e.write_u32(*wounds_this_combat);
        e.write_bool(*wounds_added_to_hand_this_combat);
        e.write_u32(*fame_gained);
        e.write_bool(*is_at_fortified_site);
        e.write_bool(*is_wall_fortified);
        e.write_usize(wall_fortified_enemy_ids.len());
        for id in wall_fortified_enemy_ids {
            e.write_str(id.as_str());
        }
        e.write_bool(*units_allowed);
        e.write_option(allowed_unit_instance_id, |e, id| e.write_str(id.as_str()));
        e.write_option(maze_path, |e, p| {
            e.write_u8(match p {
                mk_types::enums::MazePath::Short => 0,
                mk_types::enums::MazePath::Medium => 1,
                mk_types::enums::MazePath::Long => 2,
            });
        });
        e.write_bool(*night_mana_rules);
        e.write_option(assault_origin, |e, h| e.write_hex_coord(*h));
        e.write_option(combat_hex_coord, |e, h| e.write_hex_coord(*h));
        e.write_bool(*all_damage_blocked_this_phase);
        e.write_bool(*discard_enemies_on_failure);
        e.write_u8(match combat_context {
            CombatContext::Standard => 0,
            CombatContext::BurnMonastery => 1,
            CombatContext::CooperativeAssault => 2,
            CombatContext::AncientRuins => 3,
            CombatContext::OtherPlayerFortifiedSite => 4,
            CombatContext::Volkare => 5,
            CombatContext::MazeOrLabyrinth => 6,
            CombatContext::Pursuit => 7,
            CombatContext::LiberateLocation => 8,
            CombatContext::Incantation => 9,
            CombatContext::DestroyedCity => 10,
            CombatContext::VolkarePursuit => 11,
            CombatContext::GhostlyAttack => 12,
        });
        e.write_u32(*fame_multiplier);

        e.write_usize(per_enemy_attack.len());
        for (k, v) in per_enemy_attack {
            e.write_str(k);
            e.write_accumulated_attack(v);
        }
        for map_u32 in [cumbersome_reductions, defend_bonuses, vampiric_armor_bonus] {
            e.write_usize(map_u32.len());
            for (k, v) in map_u32 {
                e.write_str(k);
                e.write_u32(*v);
            }
        }
        for map_per_attack in [cumbersome_attack_reductions, attack_damage_absorbed] {
            e.write_usize(map_per_attack.len());
            for (enemy_id, per_attack) in map_per_attack {
                e.write_str(enemy_id);
                e.write_usize(per_attack.len());
                for (&attack_idx, &amount) in per_attack {
                    e.write_usize(attack_idx);
                    e.write_u32(amount);
                }
            }
        }
        for map_str in [used_defend, damage_redirects] {
            e.write_usize(map_str.len());
            for (k, v) in map_str {
                e.write_str(k);
                e.write_str(v);
            }
        }
        e.write_usize(paid_thugs_damage_influence.len());
        for (k, v) in paid_thugs_damage_influence {
            e.write_str(k);
            e.write_bool(*v);
        }
        e.write_usize(paid_thugs_damage_influence_by_player.len());
        for (player_id, unit_ids) in paid_thugs_damage_influence_by_player {
            e.write_str(player_id.as_str());
            e.write_usize(unit_ids.len());
            for unit_id in unit_ids {
                e.write_str(unit_id.as_str());
            }
        }
        e.write_option(enemy_assignments, |e, assignments| {
            e.write_usize(assignments.len());
            for (k, list) in assignments {
                e.write_str(k);
                e.write_slice(list, |e, s| e.write_str(s));
            }
        });
        e.write_bool(*paid_heroes_assault_influence);
        // Preserve declared target order: `auto_assign_defend` assigns Defend bonuses
        // greedily in the declared target slice's order.
        e.write_option(declared_attack_targets, |e, targets| {
            e.write_slice(targets, |e, id| e.write_str(id.as_str()));
        });
        e.write_option(declared_attack_type, |e, at| {
            e.write_u8(match at {
                CombatType::Melee => 0,
                CombatType::Ranged => 1,
                CombatType::Siege => 2,
            });
        });
        e.write_bool(*has_paralyze_damage_to_hero);
        e.write_usize(wounds_to_hand_by_player.len());
        for (player_id, count) in wounds_to_hand_by_player {
            e.write_str(player_id.as_str());
            e.write_u32(*count);
        }
        e.write_u32(*ranged_siege_defeats);
        e.write_usize(faction_leader_attacked_in_phase.len());
        for (instance_id, player_id) in faction_leader_attacked_in_phase {
            e.write_str(instance_id.as_str());
            e.write_str(player_id.as_str());
        }
        e.write_usize(exhausted_leader_ids.len());
        for instance_id in exhausted_leader_ids {
            e.write_str(instance_id.as_str());
        }
        let encode_opt_color = |color: Option<mk_types::enums::BasicManaColor>| match color {
            None => 0u8,
            Some(mk_types::enums::BasicManaColor::Red) => 1,
            Some(mk_types::enums::BasicManaColor::Blue) => 2,
            Some(mk_types::enums::BasicManaColor::Green) => 3,
            Some(mk_types::enums::BasicManaColor::White) => 4,
        };
        e.write_u8(encode_opt_color(*city_color) + 5 * encode_opt_color(*secondary_city_color));
        // Encode only the chronological player sequence for city-shield-eligible defeats via the
        // canonical `combat::collect_city_shield_owners` helper so transposition keys and city
        // shield attribution share one single source of truth.
        let eligible_defeat_players = crate::combat::collect_city_shield_owners(combat_state);
        e.write_slice(&eligible_defeat_players, |e, pid| e.write_str(pid.as_str()));
        e.write_option(interactive_combat, |e, ic| {
            e.write_str(ic.overseer_id.as_str());
            e.write_str(ic.target_enemy_instance_id.as_str());
            e.write_option(&ic.selected_color, |e, color| e.write_mana_color(*color));
            e.write_u8(match ic.reveal_status {
                mk_types::state::InteractiveCombatRevealStatus::AwaitingSelection => 0,
                mk_types::state::InteractiveCombatRevealStatus::RuledOutWhite => 1,
                mk_types::state::InteractiveCombatRevealStatus::RuledOutRed => 2,
                mk_types::state::InteractiveCombatRevealStatus::Revealed => 3,
            });
            e.write_bool(ic.bonus_fame_settled);
        });
    });

    enc.write_slice(&source.dice, |e, die| e.write_source_die(die));
    encode_modifiers(&mut enc, active_modifiers);
    enc.write_u32(rng.seed);
    enc.write_u32(rng.counter);
    enc.write_option(wound_pile_count, |e, c| e.write_u32(*c));
    enc.write_bool(*game_ended);

    let sorted_center = sorted_clone(interactive_skill_center);
    enc.write_slice(&sorted_center, |e, placement| {
        let mk_types::state::InteractiveSkillPlacement {
            skill_id,
            owner_id,
            placement_turn,
            payload,
        } = placement;
        e.write_str(skill_id.as_str());
        e.write_str(owner_id.as_str());
        e.write_u32(*placement_turn);
        match payload {
            mk_types::state::InteractiveSkillPayload::PrayerOfWeather => e.write_u8(0),
            mk_types::state::InteractiveSkillPayload::RitualOfPain => e.write_u8(1),
            mk_types::state::InteractiveSkillPayload::NaturesVengeance => e.write_u8(2),
            mk_types::state::InteractiveSkillPayload::ManaOverload { marked_color } => {
                e.write_u8(3);
                e.write_mana_color(*marked_color);
            }
            mk_types::state::InteractiveSkillPayload::ManaEnhancement { marked_color } => {
                e.write_u8(4);
                e.write_basic_mana_color(*marked_color);
            }
            mk_types::state::InteractiveSkillPayload::SourceOpening => e.write_u8(5),
            mk_types::state::InteractiveSkillPayload::WolfsHowl => e.write_u8(6),
        }
    });
    let sorted_source_opening_returns = sorted_clone(pending_source_opening_returns);
    enc.write_slice(&sorted_source_opening_returns, |e, returned| {
        let mk_types::state::ReturnedSourceOpening {
            owner_id,
            returning_player_id,
            used_die_count_at_return,
        } = returned;
        e.write_str(owner_id.as_str());
        e.write_str(returning_player_id.as_str());
        e.write_u32(*used_die_count_at_return);
    });

    enc.write_if_changed(root.is_some_and(|r| *enemy_tokens == r.enemy_tokens), |e| {
        e.write_enemy_token_piles(enemy_tokens);
    });
    enc.write_if_changed(
        root.is_some_and(|r| *faction_token_piles == r.faction_tokens),
        |e| {
            e.write_faction_token_piles(faction_token_piles);
        },
    );
    enc.write_if_changed(root.is_some_and(|r| *decks == r.decks), |e| {
        e.write_game_decks(decks);
    });
    enc.write_if_changed(root.is_some_and(|r| *offers == r.offers), |e| {
        e.write_game_offers(offers);
    });
    enc.write_if_changed(root.is_some_and(|r| hex_tokens_match(map, &r.map)), |e| {
        e.write_usize(map.hexes.len());
        for (coord_key, hex) in &map.hexes {
            e.write_str(coord_key);
            e.write_slice(&hex.enemies, |e, he| {
                use mk_types::enums::EnemyColor;
                let mk_types::state::HexEnemy {
                    token_id,
                    color,
                    is_revealed,
                } = he;
                e.write_str(token_id.as_str());
                e.write_u8(match color {
                    EnemyColor::Green => 0,
                    EnemyColor::Red => 1,
                    EnemyColor::Brown => 2,
                    EnemyColor::Violet => 3,
                    EnemyColor::Gray => 4,
                    EnemyColor::White => 5,
                });
                e.write_bool(*is_revealed);
            });
            e.write_option(&hex.ruins_token, |e, r| {
                e.write_str(r.token_id.as_str());
                e.write_bool(r.is_revealed);
            });
        }
    });

    enc.finish()
}

/// Build a standalone sound DFS transposition key for a single-player combat `GameState`.
///
/// Unlike [`combat_transposition_key_with_root`], this encodes all shared piles
/// and rarely-mutated player fields directly, so keys produced from different states
/// or roots can be compared arbitrarily.
pub fn combat_transposition_key(state: &GameState) -> CombatTranspositionKey {
    build_combat_transposition_key(state, None)
}

/// Build a compact sound DFS transposition key relative to a fixed search `root`.
///
/// Shared piles (`enemy_tokens`, `decks`, `offers`, hex tokens) and rarely-mutated
/// player fields that still match `root` are elided to a 1-byte tag.
///
/// **Important:** Root-relative keys are comparable **only** when generated against
/// the same `root`. Callers comparing states across different roots (such as shared
/// enemy piles or decks) must use [`combat_transposition_key`] instead.
pub fn combat_transposition_key_with_root(
    state: &GameState,
    root: &GameState,
) -> CombatTranspositionKey {
    build_combat_transposition_key(state, Some(root))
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

fn extract_max_melee_attack(effect: &mk_types::effect::CardEffect) -> Option<u32> {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::GainAttack {
            amount,
            combat_type: CombatType::Melee,
            ..
        } => Some(*amount),
        CardEffect::Choice { options } => options.iter().filter_map(extract_max_melee_attack).max(),
        CardEffect::Compound { effects } => {
            let total: u32 = effects.iter().filter_map(extract_max_melee_attack).sum();
            (total > 0).then_some(total)
        }
        CardEffect::DiscardCost { then_effect, .. } => extract_max_melee_attack(then_effect),
        CardEffect::Conditional { then_effect, .. } => extract_max_melee_attack(then_effect),
        CardEffect::Scaling { base_effect, .. } => extract_max_melee_attack(base_effect),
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
    use mk_types::enums::{ALL_BASIC_MANA_COLORS, DeedCardType};
    use mk_types::pending::EffectMode;

    // Bounds must include a spell that can become affordable after a mana-generating play.
    if card.card_type == DeedCardType::Spell {
        return true;
    }

    let can_pay = |color| crate::card_payment::can_pay(state, 0, card, EffectMode::Powered, color);
    if card.powered_by == PoweredBy::AnyBasic {
        return ALL_BASIC_MANA_COLORS.into_iter().any(|color| can_pay(Some(color)));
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
    let accumulator = &player.combat_accumulator;
    let current = crate::combat_resolution::subtract_elements(
        &accumulator.attack.normal_elements,
        &accumulator.assigned_attack.normal_elements,
    )
    .total();
    let from_hand = player
        .hand
        .iter()
        .filter(|card_id| card_id.as_str() != CARD_WOUND)
        .filter_map(|card_id| mk_data::cards::get_card(card_id.as_str()))
        .map(|definition| {
            let powered_attack = if can_afford_card_powered(state, &definition) {
                extract_max_melee_attack(&definition.powered_effect).unwrap_or(0)
            } else {
                0
            };
            extract_max_melee_attack(&definition.basic_effect)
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
            .filter_map(|u| mk_data::units::get_unit(u.unit_id.as_str()))
            .map(|def| {
                let base_max = def
                    .abilities
                    .iter()
                    .map(|slot| slot.ability.stat_effect().max_attack())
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
        | CardEffect::AttackWithDefeatBonus { .. }
        | CardEffect::MaximalEffect { .. }
        | CardEffect::CardBoost { .. }
        | CardEffect::ReadyUnit { .. }
        | CardEffect::ReadyUnitsBudget { .. }
        | CardEffect::ReadyAllUnits
        | CardEffect::EnergyFlow { .. }
        | CardEffect::ChooseBonusWithRisk { .. }
        | CardEffect::CallToArms
        | CardEffect::DruidicStaffBasic
        | CardEffect::DruidicStaffPowered
        | CardEffect::MysteriousBox
        | CardEffect::TomeOfAllSpells { .. }
        | CardEffect::BloodOfAncientsPowered
        | CardEffect::MagicTalentBasic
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
    if player.pending.active.is_some() {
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
        | CardEffect::Other { .. } => true,
        _ => false,
    }
}

fn state_can_exceed_score_bound(state: &GameState) -> bool {
    use mk_types::enums::UnitState;
    use mk_types::modifier::ModifierEffect;

    let player = &state.players[0];
    if player.pending.active.is_some() || !player.attached_banners.is_empty() {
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
        // Peasants absorbs Diggers 3 (-40), then Hero takes Prowlers 4 under wound immunity (0 hero wounds, -40)
        // instead of burning wound immunity on Diggers and taking carryover/wounds on Prowlers (-120).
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
        assert_eq!(immune_res.wounds_taken, 0);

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
}
