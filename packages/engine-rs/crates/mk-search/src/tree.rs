//! Lazy-expansion arena tree and scoped intra-turn transposition DAG.
//!
//! Each determinized world owns an isolated [`WorldTree`] whose transposition
//! map is strictly scoped by `(round, turn_number)`. Child `GameState`s are
//! cloned and stepped lazily only on first edge selection using
//! `UndoStack::new_checkpoint_tracker()` (zero snapshot cloning on reversible steps).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mk_engine::action_pipeline::apply_legal_action;
use mk_engine::legal_actions::enumerate_legal_actions_with_undo;
use mk_engine::state_key::{turn_transposition_key_with_root, TurnTranspositionKey};
use mk_engine::undo::UndoStack;
use mk_types::legal_action::LegalAction;
use mk_types::state::GameState;

use crate::config::{GumbelSearchConfig, SearchRewardConfig};
use crate::gumbel::{qtransform_completed_by_mix_value, select_interior_action};
use crate::reward::{compute_edge_transition, EdgeTransition, RewardSnapshot};

pub(crate) type NodeId = usize;

/// Directed edge from a parent [`TreeNode`] for action `action_idx` (its index in `TreeNode::edges`).
#[derive(Debug, Clone)]
pub(crate) struct Edge {
    pub visit_count: u32,
    pub value_sum: f64,
    pub virtual_visits: u32,
    pub reward: f32,
    pub is_turn_boundary: bool,
    pub child: Option<NodeId>,
}

impl Edge {
    fn unmaterialized() -> Self {
        Self {
            visit_count: 0,
            value_sum: 0.0,
            virtual_visits: 0,
            reward: 0.0,
            is_turn_boundary: false,
            child: None,
        }
    }
}

/// Lifecycle state of an arena node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeStatus {
    /// Materialized non-terminal leaf awaiting neural network evaluation.
    PendingEval,
    /// Non-terminal node evaluated by neural network (`logits` and `v_pi` populated).
    Evaluated,
    /// Terminal state (`game_ended`, `CombatDrill` exit, or 0 legal actions); always bootstraps `0.0`.
    Terminal,
}

/// One node in a [`WorldTree`] arena.
#[derive(Debug)]
pub(crate) struct TreeNode {
    pub state: GameState,
    pub legal_actions: Vec<LegalAction>,
    pub snapshot: RewardSnapshot,
    pub status: NodeStatus,
    pub logits: Vec<f32>,
    pub v_pi: f32,
    pub edges: Vec<Edge>,
}

impl TreeNode {
    fn new_pending(
        state: GameState,
        legal_actions: Vec<LegalAction>,
        snapshot: RewardSnapshot,
    ) -> Self {
        let edges = (0..legal_actions.len())
            .map(|_| Edge::unmaterialized())
            .collect();
        Self {
            state,
            legal_actions,
            snapshot,
            status: NodeStatus::PendingEval,
            logits: Vec::new(),
            v_pi: 0.0,
            edges,
        }
    }

    fn new_terminal(state: GameState, snapshot: RewardSnapshot) -> Self {
        Self {
            state,
            legal_actions: Vec::new(),
            snapshot,
            status: NodeStatus::Terminal,
            logits: Vec::new(),
            v_pi: 0.0,
            edges: Vec::new(),
        }
    }

    pub(crate) fn set_eval(&mut self, logits: Vec<f32>, v_pi: f32) {
        debug_assert_eq!(logits.len(), self.edges.len());
        self.logits = logits;
        self.v_pi = v_pi;
        self.status = NodeStatus::Evaluated;
    }

    /// Completed value estimate for cached transposition hits (`0.0` for terminal,
    /// `v_pi` when unvisited, or MCTX `v_mix` when outgoing edges have visits).
    pub(crate) fn value_estimate(&self, config: &GumbelSearchConfig) -> f32 {
        match self.status {
            NodeStatus::Terminal => 0.0,
            NodeStatus::PendingEval => 0.0,
            NodeStatus::Evaluated => {
                if self.edges.iter().all(|e| e.visit_count == 0) {
                    return self.v_pi;
                }
                let visits: Vec<u32> = self.edges.iter().map(|e| e.visit_count).collect();
                let sums: Vec<f64> = self.edges.iter().map(|e| e.value_sum).collect();
                qtransform_completed_by_mix_value(
                    &self.logits,
                    &visits,
                    &sums,
                    self.v_pi,
                    config.c_visit,
                    config.c_scale,
                    config.q_min_span,
                )
                .v_mix
            }
        }
    }

    /// Select an interior action using Danihelka et al. Eq. 11, excluding edges whose
    /// materialized child is already an ancestor on the current simulation path.
    pub(crate) fn select_interior(
        &self,
        config: &GumbelSearchConfig,
        ancestors: &BTreeSet<NodeId>,
    ) -> Option<usize> {
        if self.edges.is_empty() {
            return None;
        }
        if self.edges.len() == 1 {
            return (!self.edges[0]
                .child
                .is_some_and(|cid| ancestors.contains(&cid)))
            .then_some(0);
        }

        let visits: Vec<u32> = self.edges.iter().map(|e| e.visit_count).collect();
        let sums: Vec<f64> = self.edges.iter().map(|e| e.value_sum).collect();
        let virtuals: Vec<u32> = self.edges.iter().map(|e| e.virtual_visits).collect();
        let q = qtransform_completed_by_mix_value(
            &self.logits,
            &visits,
            &sums,
            self.v_pi,
            config.c_visit,
            config.c_scale,
            config.q_min_span,
        );
        select_interior_action(&q.pi_improved, &visits, &virtuals, |a| {
            self.edges[a]
                .child
                .is_some_and(|cid| ancestors.contains(&cid))
        })
    }
}

/// One traversed edge along a simulation path (for single-path Bellman backup).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PathStep {
    pub node_id: NodeId,
    pub action_idx: usize,
    pub had_virtual_visit: bool,
}

/// Result of stepping a single lazy edge off-tree (safe to run in parallel via Rayon).
pub(crate) struct SteppedChild {
    pub state: GameState,
    pub legal_actions: Vec<LegalAction>,
    pub snapshot: RewardSnapshot,
    pub transition: EdgeTransition,
    pub is_terminal: bool,
    pub transposition_key: Option<TurnTranspositionKey>,
}

/// Outcome of attaching a [`SteppedChild`] into a [`WorldTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttachOutcome {
    /// Edge reached a terminal state (always bootstraps `0.0`).
    Terminal,
    /// Edge hit an already-evaluated transposition node (zero NN eval).
    CachedHit { child_id: NodeId },
    /// Edge hit a transposition node already queued for NN evaluation in the current wave.
    SharedPendingEval { child_id: NodeId },
    /// Edge allocated a brand-new non-terminal leaf needing NN evaluation.
    NeedsEval { child_id: NodeId },
}

/// Isolated arena tree and intra-turn transposition table for one determinized world.
pub(crate) struct WorldTree {
    pub nodes: Vec<TreeNode>,
    pub end_on_combat_exit: bool,
    /// Scoped strictly per `(round, turn_number)` within this isolated world.
    ///
    /// Lookup-only (`get`/`insert`, never iterated), so `HashMap` preserves
    /// 100% deterministic behavior while giving O(1) transposition checks.
    transposition_tables: BTreeMap<(u32, u32), HashMap<TurnTranspositionKey, NodeId>>,
}

impl WorldTree {
    pub(crate) fn new(
        root_state: GameState,
        root_actions: Vec<LegalAction>,
        end_on_combat_exit: bool,
        reward_config: &SearchRewardConfig,
    ) -> Self {
        let scope = (root_state.round, root_state.turn_number);
        let root_key = turn_transposition_key_with_root(&root_state, &root_state);
        let snapshot = RewardSnapshot::capture(&root_state, reward_config, false);
        let root_node = TreeNode::new_pending(root_state, root_actions, snapshot);

        let mut transposition_tables: BTreeMap<(u32, u32), HashMap<TurnTranspositionKey, NodeId>> =
            BTreeMap::new();
        let mut root_scope_map = HashMap::new();
        root_scope_map.insert(root_key, 0);
        transposition_tables.insert(scope, root_scope_map);

        Self {
            nodes: vec![root_node],
            end_on_combat_exit,
            transposition_tables,
        }
    }

    pub(crate) fn root_state(&self) -> &GameState {
        &self.nodes[0].state
    }

    /// Attach a Rayon-stepped child to `(parent_id, action_idx)` and reconcile with
    /// this world's `(round, turn_number)` transposition table.
    pub(crate) fn attach_stepped_child(
        &mut self,
        parent_id: NodeId,
        action_idx: usize,
        stepped: SteppedChild,
    ) -> AttachOutcome {
        self.nodes[parent_id].edges[action_idx].reward = stepped.transition.reward;
        self.nodes[parent_id].edges[action_idx].is_turn_boundary =
            stepped.transition.is_turn_boundary;

        if stepped.is_terminal {
            let child_id = self.nodes.len();
            self.nodes
                .push(TreeNode::new_terminal(stepped.state, stepped.snapshot));
            self.nodes[parent_id].edges[action_idx].child = Some(child_id);
            return AttachOutcome::Terminal;
        }

        let scope = (stepped.state.round, stepped.state.turn_number);
        let key = stepped
            .transposition_key
            .expect("non-terminal stepped child must have transposition key");

        if let Some(&existing_id) = self
            .transposition_tables
            .get(&scope)
            .and_then(|map| map.get(&key))
        {
            debug_assert_eq!(
                self.nodes[existing_id].legal_actions, stepped.legal_actions,
                "TurnTranspositionKey collision: merged DAG node has mismatched LegalActionSet"
            );
            self.nodes[parent_id].edges[action_idx].child = Some(existing_id);
            return match self.nodes[existing_id].status {
                NodeStatus::Evaluated => AttachOutcome::CachedHit {
                    child_id: existing_id,
                },
                NodeStatus::PendingEval => AttachOutcome::SharedPendingEval {
                    child_id: existing_id,
                },
                NodeStatus::Terminal => AttachOutcome::Terminal,
            };
        }

        let new_id = self.nodes.len();
        self.nodes.push(TreeNode::new_pending(
            stepped.state,
            stepped.legal_actions,
            stepped.snapshot,
        ));
        self.transposition_tables
            .entry(scope)
            .or_default()
            .insert(key, new_id);
        self.nodes[parent_id].edges[action_idx].child = Some(new_id);
        AttachOutcome::NeedsEval { child_id: new_id }
    }

    /// Back up `leaf_value` along a single traversed simulation path (preventing DAG double-counting).
    ///
    /// Returns the backed-up value at the root edge (`path[0]`) for aggregation into shared root stats.
    pub(crate) fn backup_path(
        &mut self,
        path: &[PathStep],
        leaf_value: f32,
        config: &GumbelSearchConfig,
    ) -> f64 {
        let mut g = f64::from(leaf_value);
        for step in path.iter().rev() {
            let edge = &mut self.nodes[step.node_id].edges[step.action_idx];
            let gamma = if edge.is_turn_boundary {
                f64::from(config.gamma_turn)
            } else {
                f64::from(config.gamma_intra)
            };
            g = f64::from(edge.reward) + gamma * g;
            edge.visit_count += 1;
            edge.value_sum += g;
            if step.had_virtual_visit {
                debug_assert!(edge.virtual_visits > 0);
                edge.virtual_visits -= 1;
            }
        }
        g
    }
}

/// Clone and step a single lazy edge without mutating the arena (safe for Rayon `par_iter`).
pub(crate) fn step_lazy_edge(
    root_state: &GameState,
    parent: &TreeNode,
    action_idx: usize,
    end_on_combat_exit: bool,
    reward_config: &SearchRewardConfig,
    gamma_turn: f32,
    gamma_intra: f32,
) -> SteppedChild {
    let mut child_state = parent.state.clone();
    let mut undo = UndoStack::new_checkpoint_tracker();
    let action = &parent.legal_actions[action_idx];
    let epoch = child_state.action_epoch;

    let (is_terminal, natural_terminal, apply_failed, child_actions) =
        match apply_legal_action(&mut child_state, &mut undo, 0, action, epoch) {
            Ok(apply_res) => {
                // Mirror `mk-env` SingleEnv::step: CombatDrill terminates on combat exit.
                let combat_drill_done = end_on_combat_exit && child_state.combat.is_none();
                if combat_drill_done {
                    child_state.game_ended = true;
                }
                if apply_res.game_ended || child_state.game_ended {
                    (true, true, false, Vec::new())
                } else {
                    // WHY: `undo` is a checkpoint tracker (`can_undo() == false`), so
                    // `enumerate_legal_actions_with_undo` never emits `LegalAction::Undo`.
                    let legal = enumerate_legal_actions_with_undo(&child_state, 0, &undo);
                    if legal.actions.is_empty() {
                        // Deadlock stops tree expansion without awarding natural-end bonuses.
                        (true, false, false, Vec::new())
                    } else {
                        (false, false, false, legal.actions)
                    }
                }
            }
            Err(_) => (true, false, true, Vec::new()),
        };

    // WHY: On `apply_legal_action` error, `UndoTransaction::rollback_err` does not roll
    // back partial `GameState` mutations; emit a neutral zero-reward non-boundary edge
    // instead of computing spurious delta or natural-terminal bonuses.
    let (child_snapshot, transition) = if apply_failed {
        (
            parent.snapshot,
            EdgeTransition {
                reward: 0.0,
                is_turn_boundary: false,
            },
        )
    } else {
        let child_snapshot =
            RewardSnapshot::capture(&child_state, reward_config, natural_terminal);
        let transition = compute_edge_transition(
            &parent.snapshot,
            &child_snapshot,
            &child_state,
            reward_config,
            gamma_turn,
            gamma_intra,
        );
        (child_snapshot, transition)
    };
    // WHY: `turn_transposition_key_with_root` encodes exact `rng`, `player.deck`, shared
    // `decks`, `tile_deck`, `enemy_tokens`, and `ruins_tokens` relative to this world's
    // immutable `root_state`, so differing post-draw/reveal continuations never alias.
    let transposition_key = (!is_terminal)
        .then(|| turn_transposition_key_with_root(&child_state, root_state));

    SteppedChild {
        state: child_state,
        legal_actions: child_actions,
        snapshot: child_snapshot,
        transition,
        is_terminal,
        transposition_key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_engine::legal_actions::enumerate_legal_actions;
    use mk_engine::setup::create_solo_game;
    use mk_types::enums::Hero;

    #[test]
    fn cycle_guard_excludes_ancestor_edges_and_returns_none_when_all_cycle() {
        let state = create_solo_game(42, Hero::Arythea);
        let legal = enumerate_legal_actions(&state, 0);
        assert!(legal.actions.len() >= 2);

        let reward_cfg = SearchRewardConfig::official_score();
        let search_cfg = GumbelSearchConfig::default();
        let mut tree = WorldTree::new(state, legal.actions, false, &reward_cfg);
        let n = tree.nodes[0].edges.len();
        tree.nodes[0].set_eval(vec![0.0; n], 5.0);

        // Point action 0 back to NodeId(0) (self-loop / ancestor cycle).
        tree.nodes[0].edges[0].child = Some(0);
        let mut ancestors = BTreeSet::new();
        ancestors.insert(0);

        let chosen = tree.nodes[0].select_interior(&search_cfg, &ancestors);
        assert_eq!(chosen, Some(1), "cycle guard must skip back-edge to ancestor 0");

        // Point every edge back to ancestor 0 -> returns None cleanly instead of looping.
        for edge in &mut tree.nodes[0].edges {
            edge.child = Some(0);
        }
        assert_eq!(tree.nodes[0].select_interior(&search_cfg, &ancestors), None);
    }

    #[test]
    fn failed_action_edge_does_not_award_natural_terminal_bonuses() {
        let state = create_solo_game(42, Hero::Arythea);
        let reward_cfg = SearchRewardConfig {
            terminal_end_bonus: 10.0,
            terminal_fame_scale: 1.0,
            cards_remaining_bonus: 2.0,
            ..SearchRewardConfig::zero()
        };
        // Synthetic invalid action (`Undo` on empty checkpoint tracker) triggers `Err(_)`.
        let tree = WorldTree::new(
            state,
            vec![LegalAction::Undo],
            false,
            &reward_cfg,
        );
        let stepped = step_lazy_edge(
            tree.root_state(),
            &tree.nodes[0],
            0,
            false,
            &reward_cfg,
            0.99,
            1.0,
        );
        assert!(stepped.is_terminal);
        assert_eq!(stepped.transition.reward, 0.0);
        assert!(!stepped.transition.is_turn_boundary);
    }

    #[test]
    fn transposition_key_distinguishes_differing_rng_and_hidden_deck_within_same_turn() {
        let state_a = create_solo_game(42, Hero::Arythea);
        let mut state_b = state_a.clone();
        state_b.rng = mk_types::rng::RngState::new(999);
        let mut state_c = state_a.clone();
        state_c.players[0].deck.reverse();

        let key_a = turn_transposition_key_with_root(&state_a, &state_a);
        let key_b = turn_transposition_key_with_root(&state_b, &state_a);
        let key_c = turn_transposition_key_with_root(&state_c, &state_a);
        assert_ne!(key_a, key_b, "differing RNG must not alias in intra-turn transposition table");
        assert_ne!(key_a, key_c, "differing remaining deck order must not alias");
    }

    #[test]
    fn backup_path_updates_only_traversed_dag_edges() {
        let state = create_solo_game(42, Hero::Arythea);
        let legal = enumerate_legal_actions(&state, 0);
        assert!(legal.actions.len() >= 2);
        let reward_cfg = SearchRewardConfig::official_score();
        let snap = RewardSnapshot::capture(&state, &reward_cfg, false);

        let mut tree = WorldTree::new(state.clone(), legal.actions.clone(), false, &reward_cfg);
        // Build a diamond DAG: Root(0) --0--> ParentA(1) --0--> SharedLeaf(3)
        //                      Root(0) --1--> ParentB(2) --0--> SharedLeaf(3)
        tree.nodes
            .push(TreeNode::new_pending(state.clone(), vec![legal.actions[0].clone()], snap));
        tree.nodes
            .push(TreeNode::new_pending(state.clone(), vec![legal.actions[0].clone()], snap));
        tree.nodes.push(TreeNode::new_terminal(state, snap));

        tree.nodes[0].edges[0].child = Some(1);
        tree.nodes[0].edges[0].reward = 2.0;
        tree.nodes[0].edges[0].is_turn_boundary = false;

        tree.nodes[0].edges[1].child = Some(2);
        tree.nodes[0].edges[1].reward = 99.0;
        tree.nodes[0].edges[1].is_turn_boundary = false;

        tree.nodes[1].edges[0].child = Some(3);
        tree.nodes[1].edges[0].reward = 3.0;
        tree.nodes[1].edges[0].is_turn_boundary = true;
        tree.nodes[1].edges[0].virtual_visits = 1;

        tree.nodes[2].edges[0].child = Some(3);
        tree.nodes[2].edges[0].reward = -50.0;
        tree.nodes[2].edges[0].is_turn_boundary = false;

        let search_cfg = GumbelSearchConfig {
            gamma_turn: 0.5,
            gamma_intra: 0.9,
            ..GumbelSearchConfig::default()
        };
        let path = [
            PathStep {
                node_id: 0,
                action_idx: 0,
                had_virtual_visit: false,
            },
            PathStep {
                node_id: 1,
                action_idx: 0,
                had_virtual_visit: true,
            },
        ];

        // Leaf value 10.0 -> edge(1,0) gets 3.0 + 0.5 * 10.0 = 8.0
        //                 -> edge(0,0) gets 2.0 + 0.9 * 8.0 = 9.2
        let root_return = tree.backup_path(&path, 10.0, &search_cfg);
        assert!((root_return - 9.2).abs() < 1e-6);

        assert_eq!(tree.nodes[1].edges[0].visit_count, 1);
        assert!((tree.nodes[1].edges[0].value_sum - 8.0).abs() < 1e-6);
        assert_eq!(tree.nodes[1].edges[0].virtual_visits, 0);

        assert_eq!(tree.nodes[0].edges[0].visit_count, 1);
        assert!((tree.nodes[0].edges[0].value_sum - 9.2).abs() < 1e-6);

        // Untraversed sibling parent (ParentB) sharing SharedLeaf must remain untouched.
        assert_eq!(tree.nodes[0].edges[1].visit_count, 0);
        assert_eq!(tree.nodes[0].edges[1].value_sum, 0.0);
        assert_eq!(tree.nodes[2].edges[0].visit_count, 0);
        assert_eq!(tree.nodes[2].edges[0].value_sum, 0.0);
    }
}
