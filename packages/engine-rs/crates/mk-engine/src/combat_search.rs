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

use mk_data::enemies::{attack_count, get_enemy};
use mk_types::enums::{CombatPhase, CombatType, Element, ResistanceElement, SidewaysAs};
use mk_types::legal_action::{LegalAction, LegalActionSet};
use mk_types::state::{ElementalValues, GameState};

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
    /// Number of unique states explored.
    pub unique_states: usize,
    /// Whether the search exhausted the full tree (vs hitting node limit).
    pub complete: bool,
}

/// Search for the optimal combat play from the current state.
///
/// The state must be in combat (`state.combat.is_some()`).
/// Returns the best action sequence found within the node budget.
pub fn search_combat(state: &GameState, config: &CombatSearchConfig) -> CombatSearchResult {
    search_combat_impl(state, config, true)
}

#[cfg(test)]
fn search_combat_without_transpositions(
    state: &GameState,
    config: &CombatSearchConfig,
) -> CombatSearchResult {
    search_combat_impl(state, config, false)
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
                    mk_data::enemies::get_enemy(e.enemy_id.as_str())
                        .map(|d| d.fame)
                        .unwrap_or(0)
                })
                .sum()
        })
        .unwrap_or(0);

    let mut stats = DfsStats::new(total_possible_fame, use_transpositions);

    let weights = &config.eval_weights;

    // Seed with greedy rollouts.
    if config.seed_rollouts > 0 {
        if let Some((seed_score, seed_path)) =
            greedy_seed(state, &action_set, &pre, config.seed_rollouts, weights)
        {
            stats.best_score = Some(seed_score);
            stats.best_path = seed_path;
        }
    }

    // Run exhaustive DFS.
    let ctx = DfsContext {
        root: state,
        node_limit: config.node_limit,
        pre: &pre,
        weights,
    };
    let mut path = Vec::new();
    dfs(state, &action_set, &ctx, &mut stats, &mut path);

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
            unique_states: stats.seen.len(),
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
            unique_states: stats.seen.len(),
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
        unique_states: seen.len(),
        complete: true,
    })
}

// =============================================================================
// Evaluation
// =============================================================================

#[derive(Clone)]
struct PreCombatSnapshot {
    fame: u32,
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
        let fame_gained = player.fame.saturating_sub(pre.fame);
        let wounds_taken =
            player.wounds_received_this_turn.hand + player.wounds_received_this_turn.discard;
        let cards_remaining = player.hand.iter().filter(|c| c.as_str() != "wound").count();
        let crystals_now = player.crystals.red
            + player.crystals.blue
            + player.crystals.green
            + player.crystals.white;
        let crystals_spent = pre.crystals_total as i32 - crystals_now as i32;
        let units_wounded_now = player.units.iter().filter(|u| u.wounded).count();
        let units_newly_wounded = units_wounded_now as i32 - pre.units_wounded as i32;

        let wounds_in_hand = player.hand.iter().filter(|c| c.as_str() == "wound").count() as u32;
        let knocked_out = wounds_in_hand >= player.hand_limit;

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
                - (projected_incoming_wounds(state)? - projected_avoided_wounds(state)?)
                    * weights.wound
        }
        CombatPhase::AssignDamage => projected_future_attack_fame(state)? * weights.fame,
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

/// Estimate the best Attack-phase fame still enabled by cards in hand.
///
/// This opportunity-cost term prevents a myopic block decision from consuming
/// every attack-capable card merely to avoid one wound.
fn projected_future_attack_fame(state: &GameState) -> Result<f64, GreedyCombatError> {
    let combat = state.combat.as_ref().unwrap();
    let mut remaining_attack = f64::from(max_future_melee_attack(state));
    let mut candidates = Vec::new();
    for enemy in combat.enemies.iter().filter(|enemy| !enemy.is_defeated) {
        let definition =
            get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| GreedyCombatError::UnknownEnemy {
                enemy_id: enemy.enemy_id.as_str().to_owned(),
            })?;
        let target_ids = vec![enemy.instance_id.clone()];
        let defend = crate::combat_resolution::auto_assign_defend(
            &combat.enemies,
            &target_ids,
            &combat.used_defend,
            &combat.defend_bonuses,
        );
        let armor = crate::legal_actions::combat::compute_total_target_armor(
            combat,
            &target_ids,
            &state.active_modifiers,
            Some(&defend),
        );
        let physical_cost = if definition
            .resistances
            .contains(&ResistanceElement::Physical)
        {
            armor.saturating_mul(2)
        } else {
            armor
        };
        candidates.push((f64::from(physical_cost.max(1)), f64::from(definition.fame)));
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
        return candidate_ids.iter().try_fold(0.0, |total, instance_id| {
            let enemy = combat
                .enemies
                .iter()
                .find(|enemy| enemy.instance_id == *instance_id)
                .expect("declared attack target must exist");
            let definition = get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| {
                GreedyCombatError::UnknownEnemy {
                    enemy_id: enemy.enemy_id.as_str().to_owned(),
                }
            })?;
            Ok(total + f64::from(definition.fame))
        });
    }

    let accumulator = &player.combat_accumulator;
    let mut best = 0.0f64;
    for instance_id in candidate_ids {
        let enemy = combat
            .enemies
            .iter()
            .find(|enemy| enemy.instance_id == instance_id)
            .expect("eligible attack target must exist");
        let definition =
            get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| GreedyCombatError::UnknownEnemy {
                enemy_id: enemy.enemy_id.as_str().to_owned(),
            })?;
        let fortified = crate::combat_resolution::is_effectively_fortified(
            definition,
            enemy.instance_id.as_str(),
            combat.is_at_fortified_site,
            &state.active_modifiers,
        );
        let available = match combat.phase {
            CombatPhase::RangedSiege => {
                let siege = crate::combat_resolution::subtract_elements(
                    &accumulator.attack.siege_elements,
                    &accumulator.assigned_attack.siege_elements,
                );
                if fortified {
                    siege
                } else {
                    let ranged = crate::combat_resolution::subtract_elements(
                        &accumulator.attack.ranged_elements,
                        &accumulator.assigned_attack.ranged_elements,
                    );
                    crate::combat_resolution::add_elements(&siege, &ranged)
                }
            }
            CombatPhase::Attack => crate::combat_resolution::subtract_elements(
                &accumulator.attack.normal_elements,
                &accumulator.assigned_attack.normal_elements,
            ),
            _ => unreachable!(),
        };
        let effective_attack = crate::combat_resolution::calculate_effective_attack(
            &available,
            definition.resistances,
        );
        let armor = crate::legal_actions::combat::compute_total_target_armor(
            combat,
            std::slice::from_ref(&enemy.instance_id),
            &state.active_modifiers,
            None,
        );
        let progress = if armor == 0 {
            1.0
        } else {
            (f64::from(effective_attack) / f64::from(armor)).min(1.0)
        };
        best = best.max(progress * f64::from(definition.fame));
    }
    Ok(best)
}

/// Estimate wounds avoided by block already accumulated or committed.
fn projected_avoided_wounds(state: &GameState) -> Result<f64, GreedyCombatError> {
    let combat = state.combat.as_ref().unwrap();
    let player = &state.players[0];
    let mut best_avoided = 0.0f64;

    for enemy in combat.enemies.iter().filter(|enemy| !enemy.is_defeated) {
        let definition =
            get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| GreedyCombatError::UnknownEnemy {
                enemy_id: enemy.enemy_id.as_str().to_owned(),
            })?;
        let city_color = crate::combat_resolution::effective_city_color_for_enemy(combat, enemy);
        for attack_index in 0..attack_count(definition) {
            if enemy
                .attacks_cancelled
                .get(attack_index)
                .copied()
                .unwrap_or(false)
            {
                continue;
            }
            let (damage, element, is_swift) =
                crate::combat_resolution::get_enemy_attack_info_with_city(
                    definition,
                    attack_index,
                    city_color,
                );
            if damage == 0 {
                continue;
            }
            let (wounds, is_poison) =
                crate::combat_resolution::calculate_hero_wounds_with_damage_and_city(
                    definition,
                    attack_index,
                    player.armor,
                    damage,
                    city_color,
                );
            let wounds_if_unblocked = wounds + u32::from(is_poison);
            let already_blocked = enemy
                .attacks_blocked
                .get(attack_index)
                .copied()
                .unwrap_or(false);
            if already_blocked {
                continue;
            }
            let required = if is_swift {
                damage.saturating_mul(2)
            } else {
                damage
            };
            let effective = crate::combat_resolution::calculate_effective_block(
                &player.combat_accumulator.block_elements,
                element,
            );
            let progress = if effective >= required { 1.0 } else { 0.0 };
            best_avoided = best_avoided.max(progress * f64::from(wounds_if_unblocked));
        }
    }
    Ok(best_avoided)
}

fn projected_incoming_wounds(state: &GameState) -> Result<f64, GreedyCombatError> {
    let combat = state.combat.as_ref().unwrap();
    let player = &state.players[0];
    let mut incoming = 0u32;
    for enemy in combat.enemies.iter().filter(|enemy| !enemy.is_defeated) {
        let definition =
            get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| GreedyCombatError::UnknownEnemy {
                enemy_id: enemy.enemy_id.as_str().to_owned(),
            })?;
        let city_color = crate::combat_resolution::effective_city_color_for_enemy(combat, enemy);
        for attack_index in 0..attack_count(definition) {
            let prevented = enemy
                .attacks_blocked
                .get(attack_index)
                .copied()
                .unwrap_or(false)
                || enemy
                    .attacks_cancelled
                    .get(attack_index)
                    .copied()
                    .unwrap_or(false);
            if prevented {
                continue;
            }
            let (damage, _, _) = crate::combat_resolution::get_enemy_attack_info_with_city(
                definition,
                attack_index,
                city_color,
            );
            let (wounds, is_poison) =
                crate::combat_resolution::calculate_hero_wounds_with_damage_and_city(
                    definition,
                    attack_index,
                    player.armor,
                    damage,
                    city_color,
                );
            incoming += wounds + u32::from(is_poison);
        }
    }
    Ok(f64::from(incoming))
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
    let (card_id, powered) = match action {
        LegalAction::PlayCardBasic { card_id, .. } => (card_id.as_str(), false),
        LegalAction::PlayCardPowered { card_id, .. } => (card_id.as_str(), true),
        _ => return Ok(0.0),
    };
    let Some(definition) = mk_data::cards::get_card(card_id) else {
        return Ok(0.0);
    };
    let effect = if powered {
        &definition.powered_effect
    } else {
        &definition.basic_effect
    };
    let current_value = greedy_state_value(pre, child, weights)?;
    let mut best_value = current_value;

    if let Some(attack) = extract_max_attack(effect) {
        let mut projected = child.clone();
        projected.players[0]
            .combat_accumulator
            .attack
            .normal_elements
            .physical += attack;
        best_value = best_value.max(greedy_state_value(pre, &projected, weights)?);
    }
    if let Some(block) = extract_max_block(effect) {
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
    state
        .combat
        .as_ref()
        .map(|c| c.enemies.iter().all(|e| e.is_defeated))
        .unwrap_or(false)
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

/// Sound, equality-checked transposition key for single-player (`players[0]`) DFS.
///
/// Unlike [`combat_resolution_cache_hash`], which hashes the complete serialized
/// `GameState` for exact action-replay caching, `CombatTranspositionKey` canonicalizes
/// only field orderings that preserve all legal future actions, scoring, and replay
/// legality. Using a typed key inside `HashSet<CombatTranspositionKey>` also enforces
/// full `Eq` equality on hash collisions rather than trusting a 64-bit hash alone.
///
/// Note: single-player `players[0]` scope matches `search_combat`; nonzero-player
/// and cooperative search are out of scope here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CombatTranspositionKey {
    player: CanonicalPlayerKey,
    combat: Option<Box<CanonicalCombatKey>>,
    source_dice: Vec<mk_types::state::SourceDie>,
    active_modifiers: Vec<Vec<u8>>,
    rng: mk_types::rng::RngState,
    wound_pile_count: Option<u32>,
    game_ended: bool,
    mana_overload_center: Option<mk_types::state::ManaOverloadCenter>,
    mana_enhancement_center: Option<mk_types::state::ManaEnhancementCenter>,
    source_opening_center: Option<mk_types::state::SourceOpeningCenter>,
    shared_resources: Option<Box<SharedCombatResourcesKey>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct HexTokensKey {
    coord_key: String,
    enemies: arrayvec::ArrayVec<mk_types::state::HexEnemy, { mk_types::state::MAX_HEX_ENEMIES }>,
    ruins_token: Option<(mk_types::ids::RuinsTokenId, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SharedCombatResourcesKey {
    enemy_tokens: mk_types::state::EnemyTokenPiles,
    decks: mk_types::state::GameDecks,
    offers: mk_types::state::GameOffers,
    hex_tokens: Vec<HexTokensKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalPlayerKey {
    fame: u32,
    level: u32,
    reputation: i8,
    armor: u32,
    hand_limit: u32,
    command_tokens: u32,
    hand: Vec<mk_types::ids::CardId>,
    deck: Vec<mk_types::ids::CardId>,
    discard: Vec<mk_types::ids::CardId>,
    play_area: Vec<mk_types::ids::CardId>,
    removed_cards: Vec<mk_types::ids::CardId>,
    units: Vec<mk_types::state::PlayerUnit>,
    bonds_of_loyalty_unit_instance_id: Option<mk_types::ids::UnitInstanceId>,
    attached_banners: arrayvec::ArrayVec<
        mk_types::state::BannerAttachment,
        { mk_types::state::MAX_BANNERS },
    >,
    skills: Vec<mk_types::ids::SkillId>,
    skill_cooldowns: CanonicalSkillCooldownsKey,
    skill_flip_state: CanonicalSkillFlipKey,
    remaining_hero_skills: Vec<mk_types::ids::SkillId>,
    master_of_chaos_state: Option<mk_types::state::MasterOfChaosState>,
    kept_enemy_tokens: arrayvec::ArrayVec<
        mk_types::state::KeptEnemyToken,
        { mk_types::state::MAX_KEPT_ENEMIES },
    >,
    crystals: mk_types::state::Crystals,
    spent_crystals_this_turn: mk_types::state::Crystals,
    selected_tactic: Option<mk_types::ids::TacticId>,
    tactic_state: mk_types::state::TacticState,
    pure_mana: Vec<mk_types::state::ManaToken>,
    used_die_ids: Vec<mk_types::ids::SourceDieId>,
    mana_draw_die_ids: Vec<mk_types::ids::SourceDieId>,
    mana_used_this_turn: Vec<mk_types::enums::ManaColor>,
    combat_accumulator: mk_types::state::CombatAccumulator,
    move_points: u32,
    influence_points: u32,
    healing_points: u32,
    enemies_defeated_this_turn: u32,
    cards_played_this_turn: u8,
    wounds_healed_from_hand_this_turn: u32,
    units_healed_this_turn: Vec<mk_types::ids::UnitInstanceId>,
    units_recruited_this_interaction: Vec<mk_types::ids::UnitId>,
    spell_colors_cast_this_turn: Vec<mk_types::enums::ManaColor>,
    spells_cast_by_color_this_turn: std::collections::BTreeMap<mk_types::enums::ManaColor, u32>,
    meditation_hand_limit_bonus: u32,
    wounds_received_this_turn: mk_types::state::WoundsReceived,
    time_bending_set_aside_cards: Vec<mk_types::ids::CardId>,
    mysterious_box_state: Option<mk_types::state::MysteriousBoxState>,
    end_turn_step: mk_types::state::EndTurnStage,
    scheduled_card_effects: Vec<u8>,
    flags: mk_types::state::PlayerFlags,
    pending_active: Vec<u8>,
    pending_deferred: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalSkillCooldownsKey {
    used_this_round: Vec<mk_types::ids::SkillId>,
    used_this_turn: Vec<mk_types::ids::SkillId>,
    used_this_combat: Vec<mk_types::ids::SkillId>,
    active_until_next_turn: Vec<mk_types::ids::SkillId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalSkillFlipKey {
    flipped_skills: Vec<mk_types::ids::SkillId>,
    placement_turn: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalCombatKey {
    phase: CombatPhase,
    enemies: Vec<mk_types::state::CombatEnemy>,
    wounds_this_combat: u32,
    wounds_added_to_hand_this_combat: bool,
    fame_gained: u32,
    is_at_fortified_site: bool,
    units_allowed: bool,
    night_mana_rules: bool,
    assault_origin: Option<mk_types::hex::HexCoord>,
    combat_hex_coord: Option<mk_types::hex::HexCoord>,
    all_damage_blocked_this_phase: bool,
    discard_enemies_on_failure: bool,
    combat_context: mk_types::enums::CombatContext,
    per_enemy_attack: std::collections::BTreeMap<String, mk_types::state::AccumulatedAttack>,
    cumbersome_reductions: std::collections::BTreeMap<String, u32>,
    used_defend: std::collections::BTreeMap<String, String>,
    defend_bonuses: std::collections::BTreeMap<String, u32>,
    vampiric_armor_bonus: std::collections::BTreeMap<String, u32>,
    paid_thugs_damage_influence: std::collections::BTreeMap<String, bool>,
    damage_redirects: std::collections::BTreeMap<String, String>,
    enemy_assignments: Option<std::collections::BTreeMap<String, Vec<String>>>,
    paid_heroes_assault_influence: bool,
    declared_attack_targets: Option<Vec<mk_types::ids::CombatInstanceId>>,
    declared_attack_type: Option<CombatType>,
    has_paralyze_damage_to_hero: bool,
    ranged_siege_defeats: u32,
    city_color: Option<mk_types::enums::BasicManaColor>,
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

fn canonicalize_units(units: &[mk_types::state::PlayerUnit]) -> Vec<mk_types::state::PlayerUnit> {
    units
        .iter()
        .map(|unit| {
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
            mk_types::state::PlayerUnit {
                instance_id: instance_id.clone(),
                unit_id: unit_id.clone(),
                level: *level,
                state: *state,
                wounded: *wounded,
                poisoned: *poisoned,
                used_resistance_this_combat: *used_resistance_this_combat,
                used_ability_indices: sorted_unstable_copy(used_ability_indices),
                mana_token: mana_token.clone(),
            }
        })
        .collect()
}

fn canonicalize_enemies(
    enemies: &[mk_types::state::CombatEnemy],
) -> Vec<mk_types::state::CombatEnemy> {
    enemies
        .iter()
        .map(|enemy| {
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
            mk_types::state::CombatEnemy {
                instance_id: instance_id.clone(),
                enemy_id: enemy_id.clone(),
                is_blocked: *is_blocked,
                is_defeated: *is_defeated,
                damage_assigned: *damage_assigned,
                is_required_for_conquest: *is_required_for_conquest,
                summoned_by_instance_id: summoned_by_instance_id.clone(),
                is_summoner_hidden: *is_summoner_hidden,
                attacks_blocked: attacks_blocked.clone(),
                attacks_damage_assigned: attacks_damage_assigned.clone(),
                attacks_cancelled: attacks_cancelled.clone(),
                origin: origin.clone(),
            }
        })
        .collect()
}

fn canonicalize_source_dice(dice: &[mk_types::state::SourceDie]) -> Vec<mk_types::state::SourceDie> {
    dice.iter()
        .map(|die| {
            let mk_types::state::SourceDie {
                id,
                color,
                is_depleted,
                taken_by_player_id,
            } = die;
            mk_types::state::SourceDie {
                id: id.clone(),
                color: *color,
                is_depleted: *is_depleted,
                taken_by_player_id: taken_by_player_id.clone(),
            }
        })
        .collect()
}

fn canonicalize_modifiers(modifiers: &[mk_types::modifier::ActiveModifier]) -> Vec<Vec<u8>> {
    use mk_types::modifier::{ActiveModifier, ModifierEffect};

    if modifiers.is_empty() {
        return Vec::new();
    }

    let mut movement_bonus_count = 0usize;
    let mut attack_block_bonus_count = 0usize;
    let mut soul_harvester_count = 0usize;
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

    // One-shot/tracking modifiers are consumed via `.iter().position(...)`, so order
    // matters whenever multiple consumable modifiers of the same kind coexist.
    if movement_bonus_count <= 1 && attack_block_bonus_count <= 1 && soul_harvester_count <= 1 {
        encoded.sort_unstable();
    }

    encoded
}

fn map_hex_tokens(map: &mk_types::state::MapState) -> Vec<HexTokensKey> {
    map.hexes
        .iter()
        .map(|(coord_key, hex)| HexTokensKey {
            coord_key: coord_key.clone(),
            enemies: hex.enemies.clone(),
            ruins_token: hex
                .ruins_token
                .as_ref()
                .map(|ruins| (ruins.token_id.clone(), ruins.is_revealed)),
        })
        .collect()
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
    let GameState {
        // Constant single-player-combat metadata (explicitly omitted).
        phase: _,
        time_of_day: _,
        round: _,
        turn_order: _,
        current_player_index: _,
        end_of_round_announced_by: _,
        players_with_final_turn: _,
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
        final_score_result: _,
        dummy_player: _,
        turn_number: _,
        // Monotonic counters/transient buffers (explicitly omitted).
        action_epoch: _,
        next_instance_counter: _,
        event_buffer: _,
        // Combat-relevant state.
        players,
        map,
        combat,
        source,
        offers,
        enemy_tokens,
        ruins_tokens: _,
        decks,
        active_modifiers,
        rng,
        wound_pile_count,
        game_ended,
        mana_overload_center,
        mana_enhancement_center,
        source_opening_center,
    } = state;

    let player = &players[0];
    let mk_types::state::PlayerState {
        id: _,
        hero: _,
        position: _,
        fame,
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
        units,
        bonds_of_loyalty_unit_instance_id,
        attached_banners,
        skills,
        skill_cooldowns,
        skill_flip_state,
        remaining_hero_skills,
        master_of_chaos_state,
        kept_enemy_tokens,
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
        units_recruited_this_interaction,
        spell_colors_cast_this_turn,
        spells_cast_by_color_this_turn,
        meditation_hand_limit_bonus,
        wounds_received_this_turn,
        time_bending_set_aside_cards,
        mysterious_box_state,
        end_turn_step,
        scheduled_card_effects,
        flags,
        pending,
    } = player;

    let mk_types::pending::PendingQueue {
        active: pending_active_opt,
        deferred: pending_deferred_arr,
    } = pending;

    // Hand/play_area/pure_mana order is only permutation-invariant when no active
    // pending choice exists; pending choices can store hand indices (`DiscardThenContinue`,
    // `BoostTarget`), read `play_area.last()`, or store `token_index` (`PolarizationConvert`).
    // Restricted mana tokens (`cannot_power_spells`) also make `pure_mana` order significant
    // because non-spell payments consume the first matching-color token via `.position(...)`.
    let has_active_pending = pending_active_opt.is_some();
    let has_restricted_mana = pure_mana.iter().any(|token| token.cannot_power_spells);
    let canonical_hand = if has_active_pending {
        hand.clone()
    } else {
        sorted_clone(hand)
    };
    let canonical_play_area = if has_active_pending {
        play_area.clone()
    } else {
        sorted_clone(play_area)
    };
    let canonical_pure_mana = if has_active_pending || has_restricted_mana {
        pure_mana.clone()
    } else {
        sorted_clone(pure_mana)
    };

    let pending_active = match pending_active_opt {
        Some(active) => serde_json::to_vec(active)
            .expect("ActivePending serialization must be infallible"),
        None => Vec::new(),
    };
    let pending_deferred = if pending_deferred_arr.is_empty() {
        Vec::new()
    } else {
        serde_json::to_vec(pending_deferred_arr)
            .expect("DeferredPending serialization must be infallible")
    };
    let canonical_scheduled = if scheduled_card_effects.is_empty() {
        Vec::new()
    } else {
        serde_json::to_vec(scheduled_card_effects)
            .expect("ScheduledCardEffect serialization must be infallible")
    };

    let mk_types::state::SkillCooldowns {
        used_this_round,
        used_this_turn,
        used_this_combat,
        active_until_next_turn,
    } = skill_cooldowns;

    let mk_types::state::SkillFlipState {
        flipped_skills,
        placement_turn,
    } = skill_flip_state;

    let player_key = CanonicalPlayerKey {
        fame: *fame,
        level: *level,
        reputation: *reputation,
        armor: *armor,
        hand_limit: *hand_limit,
        command_tokens: *command_tokens,
        hand: canonical_hand,
        deck: deck.clone(),
        discard: discard.clone(),
        play_area: canonical_play_area,
        removed_cards: sorted_clone(removed_cards),
        units: canonicalize_units(units),
        bonds_of_loyalty_unit_instance_id: bonds_of_loyalty_unit_instance_id.clone(),
        attached_banners: attached_banners.clone(),
        skills: skills.clone(),
        skill_cooldowns: CanonicalSkillCooldownsKey {
            used_this_round: sorted_clone(used_this_round),
            used_this_turn: sorted_clone(used_this_turn),
            used_this_combat: sorted_clone(used_this_combat),
            active_until_next_turn: sorted_clone(active_until_next_turn),
        },
        skill_flip_state: CanonicalSkillFlipKey {
            flipped_skills: sorted_clone(flipped_skills),
            placement_turn: *placement_turn,
        },
        remaining_hero_skills: remaining_hero_skills.clone(),
        master_of_chaos_state: master_of_chaos_state.clone(),
        kept_enemy_tokens: kept_enemy_tokens.clone(),
        crystals: *crystals,
        spent_crystals_this_turn: *spent_crystals_this_turn,
        selected_tactic: selected_tactic.clone(),
        tactic_state: tactic_state.clone(),
        pure_mana: canonical_pure_mana,
        used_die_ids: sorted_clone(used_die_ids),
        mana_draw_die_ids: sorted_clone(mana_draw_die_ids),
        mana_used_this_turn: sorted_unstable_copy(mana_used_this_turn),
        combat_accumulator: combat_accumulator.clone(),
        move_points: *move_points,
        influence_points: *influence_points,
        healing_points: *healing_points,
        enemies_defeated_this_turn: *enemies_defeated_this_turn,
        cards_played_this_turn: *cards_played_this_turn,
        wounds_healed_from_hand_this_turn: *wounds_healed_from_hand_this_turn,
        units_healed_this_turn: sorted_clone(units_healed_this_turn),
        units_recruited_this_interaction: sorted_clone(units_recruited_this_interaction),
        spell_colors_cast_this_turn: sorted_unstable_copy(spell_colors_cast_this_turn),
        spells_cast_by_color_this_turn: spells_cast_by_color_this_turn.clone(),
        meditation_hand_limit_bonus: *meditation_hand_limit_bonus,
        wounds_received_this_turn: *wounds_received_this_turn,
        time_bending_set_aside_cards: time_bending_set_aside_cards.clone(),
        mysterious_box_state: mysterious_box_state.clone(),
        end_turn_step: *end_turn_step,
        scheduled_card_effects: canonical_scheduled,
        flags: *flags,
        pending_active,
        pending_deferred,
    };

    let combat_key = combat.as_deref().map(|combat_state| {
        let mk_types::state::CombatState {
            phase,
            enemies,
            wounds_this_combat,
            wounds_added_to_hand_this_combat,
            fame_gained,
            is_at_fortified_site,
            units_allowed,
            night_mana_rules,
            assault_origin,
            combat_hex_coord,
            all_damage_blocked_this_phase,
            discard_enemies_on_failure,
            combat_context,
            per_enemy_attack,
            cumbersome_reductions,
            used_defend,
            defend_bonuses,
            vampiric_armor_bonus,
            paid_thugs_damage_influence,
            damage_redirects,
            enemy_assignments,
            paid_heroes_assault_influence,
            declared_attack_targets,
            declared_attack_type,
            has_paralyze_damage_to_hero,
            ranged_siege_defeats,
            city_color,
        } = combat_state;

        Box::new(CanonicalCombatKey {
            phase: *phase,
            enemies: canonicalize_enemies(enemies),
            wounds_this_combat: *wounds_this_combat,
            wounds_added_to_hand_this_combat: *wounds_added_to_hand_this_combat,
            fame_gained: *fame_gained,
            is_at_fortified_site: *is_at_fortified_site,
            units_allowed: *units_allowed,
            night_mana_rules: *night_mana_rules,
            assault_origin: *assault_origin,
            combat_hex_coord: *combat_hex_coord,
            all_damage_blocked_this_phase: *all_damage_blocked_this_phase,
            discard_enemies_on_failure: *discard_enemies_on_failure,
            combat_context: *combat_context,
            per_enemy_attack: per_enemy_attack.clone(),
            cumbersome_reductions: cumbersome_reductions.clone(),
            used_defend: used_defend.clone(),
            defend_bonuses: defend_bonuses.clone(),
            vampiric_armor_bonus: vampiric_armor_bonus.clone(),
            paid_thugs_damage_influence: paid_thugs_damage_influence.clone(),
            damage_redirects: damage_redirects.clone(),
            enemy_assignments: enemy_assignments.clone(),
            paid_heroes_assault_influence: *paid_heroes_assault_influence,
            declared_attack_targets: declared_attack_targets
                .as_ref()
                .map(|targets| sorted_clone(targets)),
            declared_attack_type: *declared_attack_type,
            has_paralyze_damage_to_hero: *has_paralyze_damage_to_hero,
            ranged_siege_defeats: *ranged_siege_defeats,
            city_color: *city_color,
        })
    });

    let shared_resources = match root {
        Some(root_state)
            if *enemy_tokens == root_state.enemy_tokens
                && *decks == root_state.decks
                && *offers == root_state.offers
                && hex_tokens_match(map, &root_state.map) =>
        {
            None
        }
        _ => Some(Box::new(SharedCombatResourcesKey {
            enemy_tokens: enemy_tokens.clone(),
            decks: decks.clone(),
            offers: offers.clone(),
            hex_tokens: map_hex_tokens(map),
        })),
    };

    CombatTranspositionKey {
        player: player_key,
        combat: combat_key,
        source_dice: canonicalize_source_dice(&source.dice),
        active_modifiers: canonicalize_modifiers(active_modifiers),
        rng: *rng,
        wound_pile_count: *wound_pile_count,
        game_ended: *game_ended,
        mana_overload_center: mana_overload_center.clone(),
        mana_enhancement_center: mana_enhancement_center.clone(),
        source_opening_center: source_opening_center.clone(),
        shared_resources,
    }
}

/// Build a sound DFS transposition key for a single-player combat `GameState`.
pub fn combat_transposition_key(state: &GameState) -> CombatTranspositionKey {
    build_combat_transposition_key(state, None)
}

/// Build a sound DFS transposition key, omitting large unchanged shared piles
/// (`enemy_tokens`, `decks`, `offers`, hex tokens) relative to the search `root`.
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
        CardEffect::Conditional { then_effect, .. } => extract_max_attack(then_effect),
        CardEffect::Scaling { base_effect, .. } => extract_max_attack(base_effect),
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
        .filter(|card_id| card_id.as_str() != crate::effect_queue::WOUND_CARD_ID)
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
        CardEffect::GainBlock { amount, .. } | CardEffect::GainBlockElement { amount, .. } => {
            Some(*amount)
        }
        CardEffect::Choice { options } => options.iter().filter_map(extract_max_block).max(),
        CardEffect::Compound { effects } => {
            let total: u32 = effects.iter().filter_map(extract_max_block).sum();
            (total > 0).then_some(total)
        }
        CardEffect::DiscardCost { then_effect, .. } => extract_max_block(then_effect),
        CardEffect::Conditional { then_effect, .. } => extract_max_block(then_effect),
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
        .filter(|card_id| card_id.as_str() != crate::effect_queue::WOUND_CARD_ID)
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
        if card_str == "wound" {
            continue;
        }
        if let Some(def) = mk_data::cards::get_card(card_str) {
            let basic_atk = extract_max_attack(&def.basic_effect).unwrap_or(0);
            let powered_atk = extract_max_attack(&def.powered_effect).unwrap_or(0);
            let sideways = def.sideways_value;
            max_from_hand += basic_atk.max(powered_atk).max(sideways);
        }
    }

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

    current_attack + max_from_hand + per_enemy_total
}

fn upper_bound(
    state: &GameState,
    pre: &PreCombatSnapshot,
    _total_possible_fame: u32,
    w: &CombatEvalWeights,
) -> f64 {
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

    let max_fame = if let Some(ref combat) = state.combat {
        let remaining: Vec<(u32, u32)> = combat
            .enemies
            .iter()
            .filter(|e| !e.is_defeated)
            .map(|e| {
                let def = mk_data::enemies::get_enemy(e.enemy_id.as_str()).unwrap();
                (def.armor, def.fame)
            })
            .collect();

        let fame_gained_so_far = player.fame.saturating_sub(pre.fame);

        // Try all subsets of remaining enemies (max 2^N, N ≤ ~8)
        let n = remaining.len();
        let mut best_remaining_fame = 0u32;
        for mask in 0..(1u32 << n) {
            let mut total_armor = 0u32;
            let mut total_fame = 0u32;
            for (i, &(armor, fame)) in remaining.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    total_armor += armor;
                    total_fame += fame;
                }
            }
            if max_attack >= total_armor && total_fame > best_remaining_fame {
                best_remaining_fame = total_fame;
            }
        }

        fame_gained_so_far + best_remaining_fame
    } else {
        0
    };

    max_fame as f64 * w.fame - wounds_so_far as f64 * w.wound
        + cards_remaining as f64 * w.cards_remaining
        - crystals_spent as f64 * w.crystal_spent
        - units_newly_wounded as f64 * w.unit_wounded
}

// =============================================================================
// Action ordering
// =============================================================================

fn action_priority(action: &LegalAction) -> u32 {
    match action {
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
    best_score: Option<CombatScore>,
    best_path: Vec<LegalAction>,
    total_possible_fame: u32,
    use_transpositions: bool,
    seen: HashSet<CombatTranspositionKey>,
}

impl DfsStats {
    fn new(total_possible_fame: u32, use_transpositions: bool) -> Self {
        Self {
            nodes_visited: 0,
            nodes_pruned: 0,
            transpositions: 0,
            best_score: None,
            best_path: Vec::new(),
            total_possible_fame,
            use_transpositions,
            seen: HashSet::new(),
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
    if let Some(ref best) = stats.best_score {
        let ub = upper_bound(state, ctx.pre, stats.total_possible_fame, ctx.weights);
        if ub <= best.total {
            stats.nodes_pruned += 1;
            return;
        }
    }

    // Transposition check.
    if stats.use_transpositions {
        let key = combat_transposition_key_with_root(state, ctx.root);
        if !stats.seen.insert(key) {
            stats.transpositions += 1;
            return;
        }
    }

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
    use crate::setup::create_solo_game;
    use mk_types::enums::{Hero, RoundPhase};
    use mk_types::ids::{CardId, EnemyId, EnemyTokenId};
    use std::time::Instant;

    const TEST_CHILL: &str = "chill";
    const TEST_DIGGERS: &str = "diggers_1";
    const TEST_EXPOSE: &str = "expose";
    const TEST_FIRE_ELEMENTAL: &str = "fire_elemental_1";
    const TEST_PROWLERS: &str = "prowlers_1";
    const TEST_TREMOR: &str = "tremor";
    const TEST_DETERMINATION: &str = "determination";
    const TEST_ICE_BOLT: &str = "ice_bolt";
    const TEST_IMPROVISATION: &str = "improvisation";
    const TEST_MARCH: &str = "march";
    const TEST_RAGE: &str = "rage";
    const TEST_STAMINA: &str = "stamina";
    const TEST_SWIFTNESS: &str = "swiftness";
    const TEST_PEASANTS: &str = "peasants";
    const TEST_UNIT_INSTANCE: &str = "unit_0";
    const TEST_ENEMY_ZERO: &str = "enemy_0";
    const TEST_ENEMY_ONE: &str = "enemy_1";
    const TEST_MOD_ONE: &str = "mod_1";
    const TEST_MOD_TWO: &str = "mod_2";
    const TEST_SKILL_SWIFT: &str = "arythea_dark_negotiation";
    const TEST_SUMMONED_ORC: &str = "orc_skirmishers_1";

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
        let state = setup_combat_state(&["diggers_1"], vec!["rage", "determination", "stamina"]);

        let result = search_combat(&state, &CombatSearchConfig::default());

        assert!(result.complete, "search should complete for simple combat");
        assert_eq!(result.fame_gained, 2, "should kill diggers (fame=2)");
        assert_eq!(result.wounds_taken, 0, "should block all damage");
        assert!(result.score > 0.0);
    }

    #[test]
    fn search_handles_no_combat() {
        let mut state =
            setup_combat_state(&["diggers_1"], vec!["rage", "determination", "stamina"]);
        state.combat = None;

        let result = search_combat(&state, &CombatSearchConfig::default());

        assert!(result.complete);
        assert_eq!(result.nodes_visited, 1);
    }

    #[test]
    fn search_completes_multi_enemy() {
        let state = setup_combat_state(
            &["diggers_1", "diggers_2"],
            vec!["rage", "determination", "stamina", "march", "swiftness"],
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
        let state = setup_combat_state(&["diggers_1"], vec!["rage", "determination", "stamina"]);
        let config = GreedyCombatConfig {
            node_limit: 500,
            ..GreedyCombatConfig::default()
        };

        let result = search_combat_greedy(&state, &config).unwrap();
        let replay = replay_combat(&state, &result.actions);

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
    fn greedy_search_rejects_unsafe_or_exhausted_budgets() {
        let state = setup_combat_state(&["diggers_1"], vec!["rage", "determination", "stamina"]);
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
            setup_combat_state(&["diggers_1"], vec!["rage", "determination", "stamina"]);
        state.combat.as_mut().unwrap().enemies[0].enemy_id = EnemyId::from("unknown_enemy");

        assert!(matches!(
            search_combat_greedy(&state, &GreedyCombatConfig::default()),
            Err(GreedyCombatError::UnknownEnemy { .. })
        ));
    }

    #[test]
    fn greedy_combines_two_actions_for_a_complete_block() {
        let state = advance_to_block(setup_combat_state(
            &["wolf_riders_1"],
            vec![
                "rage",
                "determination",
                "stamina",
                "march",
                "swiftness",
                "improvisation",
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
            &["diggers_1", "wolf_riders_1", "orc_skirmishers_1"],
            vec![
                "rage",
                "determination",
                "stamina",
                "march",
                "swiftness",
                "improvisation",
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
            &[TEST_DIGGERS, TEST_PROWLERS],
            vec![
                TEST_SWIFTNESS,
                TEST_RAGE,
                TEST_DETERMINATION,
                TEST_STAMINA,
                TEST_MARCH,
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
        let mut state = setup_combat_state(&[TEST_FIRE_ELEMENTAL], vec![TEST_ICE_BOLT]);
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
    fn ranged_target_guard_requires_siege_against_fortified_targets() {
        let mut state = setup_combat_state(&[TEST_DIGGERS], vec![TEST_SWIFTNESS]);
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
                &["diggers_1"],
                vec!["rage", "determination", "stamina"],
            )),
            advance_to_block(setup_combat_state(
                &["prowlers_1"],
                vec!["swiftness", "rage", "determination", "stamina"],
            )),
            advance_to_block(setup_combat_state(
                &["crystal_sprites_1"],
                vec!["swiftness", "rage", "determination", "stamina"],
            )),
            advance_to_block(setup_combat_state(
                &["diggers_1", "diggers_2"],
                vec!["rage", "determination", "stamina", "march", "swiftness"],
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
        let mut s1 = setup_combat_state(&[TEST_DIGGERS, TEST_PROWLERS], vec![TEST_RAGE]);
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

        let mut s1 = setup_combat_state(&[TEST_DIGGERS, TEST_PROWLERS], vec![TEST_RAGE]);
        let mut s2 = s1.clone();
        let player_id = s1.players[0].id.clone();

        s1.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(TEST_MOD_ONE),
            source: ModifierSource::Card {
                card_id: CardId::from(TEST_RAGE),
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
                card_id: CardId::from(TEST_RAGE),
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

        let mut s1 = setup_combat_state(&[TEST_DIGGERS], vec![TEST_RAGE, TEST_MARCH]);
        let mut s2 = setup_combat_state(&[TEST_DIGGERS], vec![TEST_MARCH, TEST_RAGE]);

        s1.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(TEST_IMPROVISATION)),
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
            card_id: Some(CardId::from(TEST_IMPROVISATION)),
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

        let mut s3 = setup_combat_state(&[TEST_DIGGERS], vec![TEST_RAGE, TEST_MARCH]);
        let mut s4 = s3.clone();
        s3.players[0].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(CardId::from(TEST_RAGE)),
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
            card_id: Some(CardId::from(TEST_DETERMINATION)),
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

        let mut s1 = setup_combat_state(&[TEST_DIGGERS], vec![TEST_RAGE]);
        s1.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
            unit_id: UnitId::from(TEST_PEASANTS),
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
        let base = setup_combat_state(&[TEST_DIGGERS], vec![TEST_RAGE]);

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

        let mut with_cooldown = base.clone();
        with_cooldown.players[0]
            .skill_cooldowns
            .used_this_combat
            .push(mk_types::ids::SkillId::from(TEST_SKILL_SWIFT));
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

        let mut with_tokens_mutated = base.clone();
        with_tokens_mutated
            .enemy_tokens
            .green_draw
            .push(EnemyTokenId::from(TEST_SUMMONED_ORC));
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
    fn transposition_key_canonicalizes_target_sets_and_independent_modifiers() {
        use mk_types::ids::ModifierId;
        use mk_types::modifier::{
            ActiveModifier, EnemyStat, ModifierDuration, ModifierEffect, ModifierScope,
            ModifierSource,
        };

        let mut t1 = setup_combat_state(&[TEST_DIGGERS, TEST_PROWLERS], vec![TEST_RAGE]);
        let mut t2 = t1.clone();
        t1.combat.as_mut().unwrap().declared_attack_targets = Some(vec![
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ZERO),
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ONE),
        ]);
        t2.combat.as_mut().unwrap().declared_attack_targets = Some(vec![
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ONE),
            mk_types::ids::CombatInstanceId::from(TEST_ENEMY_ZERO),
        ]);
        assert_eq!(
            combat_transposition_key(&t1),
            combat_transposition_key(&t2),
            "target subset ordering must canonicalize"
        );

        let base = setup_combat_state(&[TEST_DIGGERS, TEST_PROWLERS], vec![TEST_RAGE]);
        let player_id = base.players[0].id.clone();
        let mod_a = ActiveModifier {
            id: ModifierId::from(TEST_MOD_ONE),
            source: ModifierSource::Card {
                card_id: CardId::from(TEST_CHILL),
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
                card_id: CardId::from(TEST_EXPOSE),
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
                card_id: CardId::from(TEST_RAGE),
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
                card_id: CardId::from(TEST_DETERMINATION),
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
            created_by_player_id: player_id,
        };
        let mut c1 = base.clone();
        c1.active_modifiers.push(bonus_a.clone());
        c1.active_modifiers.push(bonus_b.clone());
        let mut c2 = base;
        c2.active_modifiers.push(bonus_b);
        c2.active_modifiers.push(bonus_a);
        assert_ne!(
            combat_transposition_key(&c1),
            combat_transposition_key(&c2),
            "multiple consumable AttackBlockCardBonus modifiers depend on order"
        );
    }

    #[test]
    fn transposition_key_and_replay_cache_hash_serve_distinct_roles() {
        let state = setup_combat_state(
            &[TEST_DIGGERS],
            vec![TEST_RAGE, TEST_DETERMINATION, TEST_MARCH],
        );
        let rage_first = replay_combat(
            &state,
            &[
                LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: CardId::from(TEST_RAGE),
                    sideways_as: SidewaysAs::Attack,
                },
                LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: CardId::from(TEST_DETERMINATION),
                    sideways_as: SidewaysAs::Attack,
                },
            ],
        );
        let det_first = replay_combat(
            &state,
            &[
                LegalAction::PlayCardSideways {
                    hand_index: 1,
                    card_id: CardId::from(TEST_DETERMINATION),
                    sideways_as: SidewaysAs::Attack,
                },
                LegalAction::PlayCardSideways {
                    hand_index: 0,
                    card_id: CardId::from(TEST_RAGE),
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
            &[TEST_DIGGERS],
            vec![TEST_DETERMINATION, TEST_RAGE, TEST_MARCH],
        );
        assert_eq!(
            combat_transposition_key(&state),
            combat_transposition_key(&reordered_hand),
            "hand order should canonicalize when no active pending choice exists"
        );
        assert_ne!(
            combat_resolution_cache_hash(&state).unwrap(),
            combat_resolution_cache_hash(&reordered_hand).unwrap(),
            "replay-safe resolution cache hash must preserve hand index order"
        );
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

        let simple = setup_combat_state(&[TEST_DIGGERS], vec![TEST_RAGE, TEST_DETERMINATION]);

        let multi_enemy = advance_to_block(setup_combat_state(
            &[TEST_DIGGERS, TEST_PROWLERS],
            vec![TEST_RAGE, TEST_DETERMINATION, TEST_SWIFTNESS],
        ));

        let with_modifiers = setup_combat_state(
            &[TEST_DIGGERS, TEST_PROWLERS],
            vec![TEST_CHILL, TEST_TREMOR, TEST_RAGE],
        );

        let with_pending_choices = advance_to_block(setup_combat_state(
            &[TEST_DIGGERS],
            vec![TEST_IMPROVISATION, TEST_RAGE, TEST_DETERMINATION],
        ));

        let mut with_unit =
            advance_to_block(setup_combat_state(&[TEST_DIGGERS], vec![TEST_RAGE, TEST_MARCH]));
        with_unit.players[0].units.push(PlayerUnit {
            instance_id: UnitInstanceId::from(TEST_UNIT_INSTANCE),
            unit_id: UnitId::from(TEST_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: Vec::new(),
            mana_token: None,
        });

        let cases = [
            ("simple", simple),
            ("multi_enemy_target_subsets", multi_enemy),
            ("modifier_cards", with_modifiers),
            ("pending_choices", with_pending_choices),
            ("unit_readiness", with_unit),
        ];

        for (name, state) in &cases {
            let pre = PreCombatSnapshot::from_state(state);

            let base_start = Instant::now();
            let base = search_combat_without_transpositions(state, &config);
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
            assert!(
                opt.transpositions > 0,
                "{name}: expected transposition hits > 0"
            );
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
                "[{name}] score={:.0} | base_nodes={} ({base_elapsed:?}) | trans_nodes={} (hits={}, unique={}, {opt_elapsed:?})",
                opt.score,
                base.nodes_visited,
                opt.nodes_visited,
                opt.transpositions,
                opt.unique_states,
            );
        }
    }
}
