//! Pull/push wave driver for Determinized Gumbel AlphaZero MCTS ([`SearchSession`]).
//!
//! Coordinates K-world root determinization, Wave-0 deduplication, forced-action
//! short-circuiting, joint K-world Sequential Halving, Rayon parallel lazy stepping
//! and v2 leaf encoding, and single-path Bellman backups.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use mk_engine::determinize::determinize_state;
use mk_features::encode_step_v2;
use mk_types::legal_action::LegalAction;
use mk_types::rng::RngState;
use rayon::prelude::*;

use crate::config::{
    EvalWave, GumbelSearchConfig, SearchError, SearchResult, SearchRewardConfig, SearchRootInput,
    SearchStats,
};
use crate::gumbel::{
    derive_gumbel_seed, derive_world_seed, qtransform_completed_by_mix_value,
    rank_candidates_descending, sample_gumbel_noise, sequential_halving_schedule, HalvingPhase,
};
use crate::tree::{step_lazy_edge, AttachOutcome, NodeId, PathStep, WorldTree};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootStage {
    /// Forced-action (`A <= 1`), `num_simulations == 0`, or already completed all phases.
    Done,
    /// Non-trivial root awaiting Wave-0 deduplicated NN evaluation.
    AwaitingRootEval,
    /// Running joint K-world Sequential Halving phases.
    Searching,
}

/// One simulation waiting on a `PendingEval` node (or backed up immediately on hit/terminal).
struct SimBackup {
    world_idx: usize,
    root_action: usize,
    path: Vec<PathStep>,
}

/// Local leaf produced inside one root's sub-wave.
struct LocalPendingLeaf {
    world_idx: usize,
    node_id: NodeId,
    waiting_sims: Vec<SimBackup>,
}

/// Active wave entry tracked between `next_eval_batch` and `submit_eval_results`.
enum PendingWaveEntry {
    RootEval {
        root_idx: usize,
        action_count: usize,
    },
    TreeLeaf {
        root_idx: usize,
        world_idx: usize,
        node_id: NodeId,
        action_count: usize,
        waiting_sims: Vec<SimBackup>,
    },
}

impl PendingWaveEntry {
    fn action_count(&self) -> usize {
        match self {
            Self::RootEval { action_count, .. } | Self::TreeLeaf { action_count, .. } => {
                *action_count
            }
        }
    }
}

/// Per-root search state owning `K` isolated [`WorldTree`]s and one shared Gumbel root table.
struct RootSearchState {
    stage: RootStage,
    num_actions: usize,
    /// Empty for forced-action / already-terminal roots.
    worlds: Vec<WorldTree>,
    /// Shared Gumbel noise `g(a)` across all `K` worlds of this root.
    root_gumbel: Vec<f32>,
    /// Shared Wave-0 neural network root logits `l(a)`.
    root_logits: Vec<f32>,
    /// Shared Wave-0 neural network root value `v_pi`.
    root_v_pi: f32,
    /// Shared root visit counts `N_root[a]` summed across all `K` worlds.
    root_visit_counts: Vec<u32>,
    /// Shared root value sums `W_root[a]` summed across all `K` worlds.
    root_value_sums: Vec<f64>,
    /// Sequential Halving visit schedule summing to `config.num_simulations`.
    schedule: Vec<HalvingPhase>,
    phase_idx: usize,
    /// Surviving action indices for the active Sequential Halving phase.
    considered_actions: Vec<usize>,
    /// Remaining visits to launch in the active phase, parallel to `considered_actions`.
    phase_visits_remaining: Vec<usize>,
    /// Per-action round-robin world cursor modulo `worlds.len()`.
    next_world_cursor: Vec<usize>,
}

/// Output of one root advancing its sub-wave loop until it needs NN eval or finishes.
struct RootSubWaveOutput {
    leaves: Vec<LocalPendingLeaf>,
    lazy_expansions: u64,
    transposition_hits: u64,
    terminal_hits: u64,
}

enum SelectionEnd {
    LazyEdge {
        world_idx: usize,
        parent_id: NodeId,
        action_idx: usize,
        root_action: usize,
        path: Vec<PathStep>,
        ancestors: BTreeSet<NodeId>,
    },
    ImmediateBackup {
        sim: SimBackup,
        leaf_value: f32,
        is_terminal: bool,
    },
}

impl RootSearchState {
    fn new(
        root_idx: usize,
        input: &SearchRootInput<'_>,
        config: &GumbelSearchConfig,
        reward_config: &SearchRewardConfig,
        search_seed: u64,
    ) -> Self {
        let num_actions = input.legal_actions.actions.len();
        let already_terminal = input.state.game_ended
            || (input.end_on_combat_exit && input.state.combat.is_none());

        // Forced-action short-circuit: A <= 1, B == 0, or already-terminal roots complete
        // immediately with 0 simulations, 0 determinizations, and 0 NN evaluations.
        if num_actions <= 1 || config.num_simulations == 0 || already_terminal {
            return Self {
                stage: RootStage::Done,
                num_actions,
                worlds: Vec::new(),
                root_gumbel: Vec::new(),
                root_logits: Vec::new(),
                root_v_pi: 0.0,
                root_visit_counts: vec![0; num_actions],
                root_value_sums: vec![0.0; num_actions],
                schedule: Vec::new(),
                phase_idx: 0,
                considered_actions: Vec::new(),
                phase_visits_remaining: Vec::new(),
                next_world_cursor: Vec::new(),
            };
        }

        let k_worlds = config.num_worlds;
        let root_actions = &input.legal_actions.actions;
        let worlds: Vec<WorldTree> = (0..k_worlds)
            .into_par_iter()
            .map(|world_idx| {
                let seed = derive_world_seed(search_seed, root_idx, world_idx);
                let mut det_rng = RngState::new(seed);
                let det_state = determinize_state(input.state, 0, &mut det_rng);
                WorldTree::new(
                    det_state,
                    root_actions.clone(),
                    input.end_on_combat_exit,
                    reward_config,
                )
            })
            .collect();

        let gumbel_seed = derive_gumbel_seed(search_seed, root_idx);
        let root_gumbel = sample_gumbel_noise(num_actions, config.gumbel_scale, gumbel_seed);
        let schedule = sequential_halving_schedule(
            config.num_simulations,
            config.max_considered_actions,
            num_actions,
        );

        Self {
            stage: RootStage::AwaitingRootEval,
            num_actions,
            worlds,
            root_gumbel,
            root_logits: Vec::new(),
            root_v_pi: 0.0,
            root_visit_counts: vec![0; num_actions],
            root_value_sums: vec![0.0; num_actions],
            schedule,
            phase_idx: 0,
            considered_actions: Vec::new(),
            phase_visits_remaining: Vec::new(),
            next_world_cursor: vec![0; num_actions],
        }
    }

    fn apply_wave0_eval(&mut self, logits: Vec<f32>, v_pi: f32) {
        debug_assert_eq!(self.stage, RootStage::AwaitingRootEval);
        debug_assert_eq!(logits.len(), self.num_actions);

        self.root_logits = logits.clone();
        self.root_v_pi = v_pi;
        // Broadcast single Wave-0 evaluation to all K determinized worlds of this root.
        for world in &mut self.worlds {
            world.nodes[0].set_eval(logits.clone(), v_pi);
        }

        if self.schedule.is_empty() {
            self.stage = RootStage::Done;
            return;
        }

        let mut candidates: Vec<usize> = (0..self.num_actions).collect();
        let g = &self.root_gumbel;
        let l = &self.root_logits;
        rank_candidates_descending(&mut candidates, |a| f64::from(g[a]) + f64::from(l[a]));

        let phase0 = self.schedule[0];
        candidates.truncate(phase0.num_considered);
        self.phase_visits_remaining = (0..candidates.len())
            .map(|rank| phase0.visits_for_rank(rank))
            .collect();
        self.considered_actions = candidates;
        self.phase_idx = 0;
        self.stage = RootStage::Searching;
    }

    fn phase_complete(&self) -> bool {
        self.phase_visits_remaining.iter().all(|&rem| rem == 0)
    }

    fn advance_phase(&mut self, config: &GumbelSearchConfig) {
        debug_assert!(self.phase_complete());
        let next_idx = self.phase_idx + 1;
        if next_idx >= self.schedule.len() {
            self.stage = RootStage::Done;
            return;
        }

        let q = qtransform_completed_by_mix_value(
            &self.root_logits,
            &self.root_visit_counts,
            &self.root_value_sums,
            self.root_v_pi,
            config.c_visit,
            config.c_scale,
            config.q_min_span,
        );
        let g = &self.root_gumbel;
        let l = &self.root_logits;
        let sigma = &q.sigma;
        let visits = &self.root_visit_counts;

        self.considered_actions.sort_by(|&a, &b| {
            let sa = f64::from(g[a]) + f64::from(l[a]) + f64::from(sigma[a]);
            let sb = f64::from(g[b]) + f64::from(l[b]) + f64::from(sigma[b]);
            sb.total_cmp(&sa)
                .then_with(|| visits[b].cmp(&visits[a]))
                .then_with(|| a.cmp(&b))
        });

        let next_phase = self.schedule[next_idx];
        self.considered_actions
            .truncate(next_phase.num_considered);
        self.phase_visits_remaining = (0..self.considered_actions.len())
            .map(|rank| next_phase.visits_for_rank(rank))
            .collect();
        self.phase_idx = next_idx;
    }

    fn backup_sim(&mut self, sim: &SimBackup, leaf_value: f32, config: &GumbelSearchConfig) {
        let root_return = self.worlds[sim.world_idx].backup_path(&sim.path, leaf_value, config);
        self.root_visit_counts[sim.root_action] += 1;
        self.root_value_sums[sim.root_action] += root_return;
    }

    /// Run selection + Rayon lazy stepping for this root until either `>= 1` non-terminal
    /// leaf requires NN evaluation or this root completes all Sequential Halving phases.
    fn run_until_eval_or_done(
        &mut self,
        config: &GumbelSearchConfig,
        reward_config: &SearchRewardConfig,
    ) -> RootSubWaveOutput {
        let mut total_lazy = 0u64;
        let mut total_trans_hits = 0u64;
        let mut total_term_hits = 0u64;

        while self.stage == RootStage::Searching {
            let k_worlds = self.worlds.len();
            let mut selections: Vec<SelectionEnd> = Vec::new();

            // Launch up to `min(rem, K)` distinct-world visits per candidate (zero root virtual loss).
            for rank in 0..self.considered_actions.len() {
                let rem = self.phase_visits_remaining[rank];
                if rem == 0 {
                    continue;
                }
                let action_idx = self.considered_actions[rank];
                let batch = rem.min(k_worlds);
                self.phase_visits_remaining[rank] -= batch;

                let cursor = self.next_world_cursor[action_idx];
                self.next_world_cursor[action_idx] = (cursor + batch) % k_worlds;

                for j in 0..batch {
                    let world_idx = (cursor + j) % k_worlds;
                    let sel = self.select_in_world(world_idx, action_idx, config);
                    selections.push(sel);
                }
            }

            // Deduplicate lazy edges in deterministic first-seen order before Rayon stepping.
            let mut unique_edge_index: BTreeMap<(usize, NodeId, usize), usize> = BTreeMap::new();
            let mut unique_edges: Vec<(usize, NodeId, usize)> = Vec::new();
            for sel in &selections {
                if let SelectionEnd::LazyEdge {
                    world_idx,
                    parent_id,
                    action_idx,
                    ..
                } = *sel
                {
                    let key = (world_idx, parent_id, action_idx);
                    if let std::collections::btree_map::Entry::Vacant(e) =
                        unique_edge_index.entry(key)
                    {
                        let idx = unique_edges.len();
                        e.insert(idx);
                        unique_edges.push(key);
                    }
                }
            }

            // Step all unique lazy edges in parallel via Rayon (read-only borrow of `self.worlds`).
            let stepped_children: Vec<_> = unique_edges
                .par_iter()
                .map(|&(world_idx, parent_id, action_idx)| {
                    let world = &self.worlds[world_idx];
                    step_lazy_edge(
                        world.root_state(),
                        &world.nodes[parent_id],
                        action_idx,
                        world.end_on_combat_exit,
                        reward_config,
                        config.gamma_turn,
                        config.gamma_intra,
                    )
                })
                .collect();

            // Attach stepped children sequentially in deterministic order.
            let mut local_leaves: Vec<LocalPendingLeaf> = Vec::new();
            // Maps `(world_idx, pending_node_id)` -> index in `local_leaves` for in-wave DAG merges.
            let mut pending_node_to_leaf: BTreeMap<(usize, NodeId), usize> = BTreeMap::new();
            let mut edge_outcomes: Vec<AttachOutcome> = Vec::with_capacity(unique_edges.len());

            for (&(world_idx, parent_id, action_idx), stepped) in
                unique_edges.iter().zip(stepped_children)
            {
                let outcome =
                    self.worlds[world_idx].attach_stepped_child(parent_id, action_idx, stepped);
                total_lazy += 1;
                match outcome {
                    AttachOutcome::Terminal => {
                        total_term_hits += 1;
                    }
                    AttachOutcome::CachedHit { .. } => {
                        total_trans_hits += 1;
                    }
                    AttachOutcome::SharedPendingEval { .. } => {
                        total_trans_hits += 1;
                    }
                    AttachOutcome::NeedsEval { child_id } => {
                        let leaf_idx = local_leaves.len();
                        pending_node_to_leaf.insert((world_idx, child_id), leaf_idx);
                        local_leaves.push(LocalPendingLeaf {
                            world_idx,
                            node_id: child_id,
                            waiting_sims: Vec::new(),
                        });
                    }
                }
                edge_outcomes.push(outcome);
            }

            // Route each selected simulation to immediate backup or its pending NN leaf.
            for sel in selections {
                match sel {
                    SelectionEnd::ImmediateBackup {
                        sim,
                        leaf_value,
                        is_terminal,
                    } => {
                        if is_terminal {
                            total_term_hits += 1;
                        }
                        self.backup_sim(&sim, leaf_value, config);
                    }
                    SelectionEnd::LazyEdge {
                        world_idx,
                        parent_id,
                        action_idx,
                        root_action,
                        path,
                        ancestors,
                    } => {
                        let edge_idx = unique_edge_index[&(world_idx, parent_id, action_idx)];
                        let sim = SimBackup {
                            world_idx,
                            root_action,
                            path,
                        };
                        match edge_outcomes[edge_idx] {
                            AttachOutcome::Terminal => {
                                self.backup_sim(&sim, 0.0, config);
                            }
                            AttachOutcome::CachedHit { child_id } => {
                                let node = &self.worlds[world_idx].nodes[child_id];
                                // WHY: If a transposition hit closes a cycle back to an ancestor,
                                // bootstrap its prior `v_pi` rather than `v_mix` to avoid
                                // self-referential Q amplification around a loop.
                                let val = if ancestors.contains(&child_id) {
                                    node.v_pi
                                } else {
                                    node.value_estimate(config)
                                };
                                self.backup_sim(&sim, val, config);
                            }
                            AttachOutcome::NeedsEval { child_id }
                            | AttachOutcome::SharedPendingEval { child_id } => {
                                let leaf_idx = pending_node_to_leaf[&(world_idx, child_id)];
                                local_leaves[leaf_idx].waiting_sims.push(sim);
                            }
                        }
                    }
                }
            }

            if !local_leaves.is_empty() {
                return RootSubWaveOutput {
                    leaves: local_leaves,
                    lazy_expansions: total_lazy,
                    transposition_hits: total_trans_hits,
                    terminal_hits: total_term_hits,
                };
            }

            // All simulations in this sub-wave resolved immediately (terminal or cached DAG hits).
            if self.phase_complete() {
                self.advance_phase(config);
            }
        }

        RootSubWaveOutput {
            leaves: Vec::new(),
            lazy_expansions: total_lazy,
            transposition_hits: total_trans_hits,
            terminal_hits: total_term_hits,
        }
    }

    fn select_in_world(
        &mut self,
        world_idx: usize,
        root_action: usize,
        config: &GumbelSearchConfig,
    ) -> SelectionEnd {
        let world = &mut self.worlds[world_idx];
        let mut ancestors = BTreeSet::new();
        ancestors.insert(0);

        let mut path = vec![PathStep {
            node_id: 0,
            action_idx: root_action,
            had_virtual_visit: false,
        }];

        let Some(mut curr_id) = world.nodes[0].edges[root_action].child else {
            return SelectionEnd::LazyEdge {
                world_idx,
                parent_id: 0,
                action_idx: root_action,
                root_action,
                path,
                ancestors,
            };
        };

        loop {
            if ancestors.contains(&curr_id) {
                let v_pi = world.nodes[curr_id].v_pi;
                return SelectionEnd::ImmediateBackup {
                    sim: SimBackup {
                        world_idx,
                        root_action,
                        path,
                    },
                    leaf_value: v_pi,
                    is_terminal: false,
                };
            }
            ancestors.insert(curr_id);

            let status = world.nodes[curr_id].status;
            if status == crate::tree::NodeStatus::Terminal {
                return SelectionEnd::ImmediateBackup {
                    sim: SimBackup {
                        world_idx,
                        root_action,
                        path,
                    },
                    leaf_value: 0.0,
                    is_terminal: true,
                };
            }

            let Some(next_action) = world.nodes[curr_id].select_interior(config, &ancestors) else {
                let v_pi = world.nodes[curr_id].v_pi;
                return SelectionEnd::ImmediateBackup {
                    sim: SimBackup {
                        world_idx,
                        root_action,
                        path,
                    },
                    leaf_value: v_pi,
                    is_terminal: false,
                };
            };

            world.nodes[curr_id].edges[next_action].virtual_visits += 1;
            path.push(PathStep {
                node_id: curr_id,
                action_idx: next_action,
                had_virtual_visit: true,
            });

            match world.nodes[curr_id].edges[next_action].child {
                None => {
                    return SelectionEnd::LazyEdge {
                        world_idx,
                        parent_id: curr_id,
                        action_idx: next_action,
                        root_action,
                        path,
                        ancestors,
                    };
                }
                Some(next_id) => {
                    curr_id = next_id;
                }
            }
        }
    }

    fn finalize(self, config: &GumbelSearchConfig) -> (i32, Vec<f32>, f32, f32, Vec<u32>) {
        debug_assert!(
            self.worlds.iter().all(|w| w
                .nodes
                .iter()
                .all(|n| n.edges.iter().all(|e| e.virtual_visits == 0))),
            "virtual_visits must return to 0 on every edge before finalize()"
        );

        // Forced-action or zero-budget root.
        if self.root_logits.is_empty() {
            return match self.num_actions {
                0 => (-1, Vec::new(), 0.0, 0.0, Vec::new()),
                1 => (0, vec![1.0], 0.0, 0.0, vec![0]),
                n => {
                    let mut pi = vec![0.0; n];
                    pi[0] = 1.0;
                    (0, pi, 0.0, 0.0, self.root_visit_counts)
                }
            };
        }

        let q = qtransform_completed_by_mix_value(
            &self.root_logits,
            &self.root_visit_counts,
            &self.root_value_sums,
            self.root_v_pi,
            config.c_visit,
            config.c_scale,
            config.q_min_span,
        );

        let finalists: Vec<usize> = if self.considered_actions.is_empty() {
            (0..self.num_actions).collect()
        } else {
            self.considered_actions.clone()
        };

        let mut best_action = finalists[0];
        let mut best_score = f64::NEG_INFINITY;
        let mut best_visits = 0u32;
        for &a in &finalists {
            let score =
                f64::from(self.root_gumbel[a]) + f64::from(self.root_logits[a]) + f64::from(q.sigma[a]);
            let visits = self.root_visit_counts[a];
            let better = match score.total_cmp(&best_score) {
                Ordering::Greater => true,
                Ordering::Equal => match visits.cmp(&best_visits) {
                    Ordering::Greater => true,
                    Ordering::Equal => a < best_action,
                    Ordering::Less => false,
                },
                Ordering::Less => false,
            };
            if better {
                best_action = a;
                best_score = score;
                best_visits = visits;
            }
        }

        let q_selected = if self.root_visit_counts[best_action] > 0 {
            (self.root_value_sums[best_action] / f64::from(self.root_visit_counts[best_action]))
                as f32
        } else {
            q.v_mix
        };

        (
            best_action as i32,
            q.pi_improved,
            q.v_mix,
            q_selected,
            self.root_visit_counts,
        )
    }
}

/// Pull/push wave state machine for Determinized Gumbel AlphaZero MCTS.
///
/// Designed to run completely GIL-free when bound into Python (`#1678`):
/// 1. Construct with [`SearchSession::new`] (or [`SearchSession::try_new`]).
/// 2. Loop `while let Some(wave) = session.next_eval_batch()` -> evaluate `wave`
///    on GPU/CPU -> `session.submit_eval_results(&logits, max_actions, &values)?`.
/// 3. Extract results via [`SearchSession::finish`].
pub struct SearchSession {
    config: GumbelSearchConfig,
    reward_config: SearchRewardConfig,
    roots: Vec<RootSearchState>,
    pending_wave: Option<Vec<PendingWaveEntry>>,
    stats: SearchStats,
}

impl SearchSession {
    /// Create a new search session over `roots`, panicking if `config`, `reward_config`,
    /// or any `SearchRootInput` violates the single-player search contract.
    pub fn new(
        roots: &[SearchRootInput<'_>],
        config: GumbelSearchConfig,
        reward_config: SearchRewardConfig,
        search_seed: u64,
    ) -> Self {
        Self::try_new(roots, config, reward_config, search_seed)
            .expect("invalid input passed to SearchSession::new")
    }

    /// Fallible constructor validating `config`, `reward_config`, and solo root contracts
    /// before determinizing roots.
    ///
    /// Enforces:
    /// - Valid finite `GumbelSearchConfig` and `SearchRewardConfig`.
    /// - Non-empty `state.players` and solo `legal_actions.player_idx == 0`
    ///   (multi-player MaxN/Coop search is tracked in `#1679`).
    /// - `legal_actions.actions` excludes `LegalAction::Undo` (search uses a fresh
    ///   checkpoint tracker without caller undo history).
    pub fn try_new(
        roots: &[SearchRootInput<'_>],
        config: GumbelSearchConfig,
        reward_config: SearchRewardConfig,
        search_seed: u64,
    ) -> Result<Self, SearchError> {
        config.validate()?;
        reward_config.validate()?;
        for (root_idx, input) in roots.iter().enumerate() {
            if input.state.players.len() != 1 {
                return Err(SearchError::UnsupportedRoot {
                    root_idx,
                    reason: "mk-search v1 only supports single-player (players.len() == 1) roots",
                });
            }
            if input.legal_actions.player_idx != 0 {
                return Err(SearchError::UnsupportedRoot {
                    root_idx,
                    reason: "mk-search v1 only supports solo player_idx == 0 roots",
                });
            }
            if input
                .legal_actions
                .actions
                .iter()
                .any(|a| matches!(a, LegalAction::Undo))
            {
                return Err(SearchError::UnsupportedRoot {
                    root_idx,
                    reason: "root legal_actions must exclude LegalAction::Undo",
                });
            }
        }
        let root_states: Vec<RootSearchState> = roots
            .par_iter()
            .enumerate()
            .map(|(root_idx, input)| {
                RootSearchState::new(root_idx, input, &config, &reward_config, search_seed)
            })
            .collect();

        Ok(Self {
            config,
            reward_config,
            roots: root_states,
            pending_wave: None,
            stats: SearchStats::default(),
        })
    }

    /// Returns `true` when all roots have finished and no `EvalWave` is awaiting results.
    pub fn is_done(&self) -> bool {
        self.pending_wave.is_none()
            && self.roots.iter().all(|r| r.stage == RootStage::Done)
    }

    /// Advance search until `>= 1` non-terminal leaf requires neural network evaluation,
    /// or return `None` once every root has completed.
    ///
    /// Never emits an empty `EvalWave`: terminal-only and cached-transposition waves
    /// back up and loop internally.
    ///
    /// # Panics
    ///
    /// Panics if called while a previous `EvalWave` has not yet been submitted via
    /// [`Self::submit_eval_results`].
    pub fn next_eval_batch(&mut self) -> Option<EvalWave> {
        assert!(
            self.pending_wave.is_none(),
            "next_eval_batch called before previous EvalWave was submitted via submit_eval_results"
        );

        // Wave 0: deduplicated root evaluation (1 encoded step per non-trivial root,
        // broadcast to all K determinized worlds because #1677 guarantees bit-exact v2 invariance).
        let wave0_roots: Vec<usize> = self
            .roots
            .iter()
            .enumerate()
            .filter_map(|(idx, r)| (r.stage == RootStage::AwaitingRootEval).then_some(idx))
            .collect();

        if !wave0_roots.is_empty() {
            let roots_ref = &self.roots;
            let encoded: Vec<_> = wave0_roots
                .par_iter()
                .map(|&root_idx| {
                    let node = &roots_ref[root_idx].worlds[0].nodes[0];
                    let step = encode_step_v2(&node.state, 0, &node.legal_actions);
                    let fame = node.state.players.first().map_or(0, |p| p.fame);
                    (step, fame, node.legal_actions.len())
                })
                .collect();

            let mut encoded_steps = Vec::with_capacity(encoded.len());
            let mut fames = Vec::with_capacity(encoded.len());
            let mut action_counts = Vec::with_capacity(encoded.len());
            let mut pending = Vec::with_capacity(encoded.len());

            for (&root_idx, (step, fame, ac)) in wave0_roots.iter().zip(encoded) {
                encoded_steps.push(step);
                fames.push(fame);
                action_counts.push(ac);
                pending.push(PendingWaveEntry::RootEval {
                    root_idx,
                    action_count: ac,
                });
            }

            self.stats.waves += 1;
            self.stats.nn_evals += encoded_steps.len() as u64;
            self.pending_wave = Some(pending);

            return Some(EvalWave {
                encoded_steps,
                fames,
                action_counts,
            });
        }

        // Subsequent waves: advance all Searching roots in parallel via Rayon until each
        // either produces >= 1 NN leaf or completes all Sequential Halving phases.
        let config = &self.config;
        let reward_config = &self.reward_config;
        let per_root_outputs: Vec<RootSubWaveOutput> = self
            .roots
            .par_iter_mut()
            .map(|root| root.run_until_eval_or_done(config, reward_config))
            .collect();

        let mut leaf_refs: Vec<(usize, usize, NodeId)> = Vec::new();
        let mut pending: Vec<PendingWaveEntry> = Vec::new();

        for (root_idx, out) in per_root_outputs.into_iter().enumerate() {
            self.stats.lazy_expansions += out.lazy_expansions;
            self.stats.transposition_hits += out.transposition_hits;
            self.stats.terminal_hits += out.terminal_hits;
            for leaf in out.leaves {
                let ac = self.roots[root_idx].worlds[leaf.world_idx].nodes[leaf.node_id]
                    .legal_actions
                    .len();
                leaf_refs.push((root_idx, leaf.world_idx, leaf.node_id));
                pending.push(PendingWaveEntry::TreeLeaf {
                    root_idx,
                    world_idx: leaf.world_idx,
                    node_id: leaf.node_id,
                    action_count: ac,
                    waiting_sims: leaf.waiting_sims,
                });
            }
        }

        if pending.is_empty() {
            return None;
        }

        let roots_ref = &self.roots;
        let encoded: Vec<_> = leaf_refs
            .par_iter()
            .map(|&(root_idx, world_idx, node_id)| {
                let node = &roots_ref[root_idx].worlds[world_idx].nodes[node_id];
                let step = encode_step_v2(&node.state, 0, &node.legal_actions);
                let fame = node.state.players.first().map_or(0, |p| p.fame);
                (step, fame, node.legal_actions.len())
            })
            .collect();

        let mut encoded_steps = Vec::with_capacity(encoded.len());
        let mut fames = Vec::with_capacity(encoded.len());
        let mut action_counts = Vec::with_capacity(encoded.len());
        for (step, fame, ac) in encoded {
            encoded_steps.push(step);
            fames.push(fame);
            action_counts.push(ac);
        }

        self.stats.waves += 1;
        self.stats.nn_evals += encoded_steps.len() as u64;
        self.pending_wave = Some(pending);

        Some(EvalWave {
            encoded_steps,
            fames,
            action_counts,
        })
    }

    /// Submit neural network `(logits, values)` for the pending [`EvalWave`].
    ///
    /// Validates shapes and finiteness transactionally before mutating tree state:
    /// - `values` must have length `wave.len()` and contain finite `f32`s.
    /// - `max_actions` must be `>= wave.max_actions()`.
    /// - `logits` must have length `wave.len() * max_actions` (row-major).
    /// - Valid slots `0..action_counts[i]` must be finite; padded slots `>= action_counts[i]`
    ///   are ignored (allowing `-inf` masked logits from PyTorch directly).
    pub fn submit_eval_results(
        &mut self,
        logits: &[f32],
        max_actions: usize,
        values: &[f32],
    ) -> Result<(), SearchError> {
        let Some(pending) = self.pending_wave.as_ref() else {
            return Err(SearchError::NoPendingWave);
        };

        let num_leaves = pending.len();
        if values.len() != num_leaves {
            return Err(SearchError::ValuesLengthMismatch {
                expected: num_leaves,
                actual: values.len(),
            });
        }
        let required_max = pending
            .iter()
            .map(PendingWaveEntry::action_count)
            .max()
            .unwrap_or(0);
        if max_actions < required_max {
            return Err(SearchError::MaxActionsTooSmall {
                required: required_max,
                provided: max_actions,
            });
        }
        let expected_logits_len = num_leaves.checked_mul(max_actions).ok_or(
            SearchError::LogitsLengthOverflow {
                num_leaves,
                max_actions,
            },
        )?;
        if logits.len() != expected_logits_len {
            return Err(SearchError::LogitsLengthMismatch {
                expected: expected_logits_len,
                actual: logits.len(),
            });
        }

        for (i, entry) in pending.iter().enumerate() {
            let v = values[i];
            if !v.is_finite() {
                return Err(SearchError::NonFiniteValue {
                    leaf_index: i,
                    value: v,
                });
            }
            let ac = entry.action_count();
            let row_start = i * max_actions;
            for a in 0..ac {
                let l = logits[row_start + a];
                if !l.is_finite() {
                    return Err(SearchError::NonFiniteLogit {
                        leaf_index: i,
                        action_index: a,
                        value: l,
                    });
                }
            }
        }

        // Validation succeeded — consume pending wave and apply all evaluations + backups.
        let pending = self.pending_wave.take().expect("checked Some above");
        let config = self.config;
        let mut touched_searching_roots: BTreeSet<usize> = BTreeSet::new();

        for (i, entry) in pending.into_iter().enumerate() {
            let ac = entry.action_count();
            let row_start = i * max_actions;
            let leaf_logits = logits[row_start..row_start + ac].to_vec();
            let leaf_value = values[i];

            match entry {
                PendingWaveEntry::RootEval { root_idx, .. } => {
                    self.roots[root_idx].apply_wave0_eval(leaf_logits, leaf_value);
                }
                PendingWaveEntry::TreeLeaf {
                    root_idx,
                    world_idx,
                    node_id,
                    waiting_sims,
                    ..
                } => {
                    self.roots[root_idx].worlds[world_idx].nodes[node_id]
                        .set_eval(leaf_logits, leaf_value);
                    for sim in &waiting_sims {
                        self.roots[root_idx].backup_sim(sim, leaf_value, &config);
                    }
                    touched_searching_roots.insert(root_idx);
                }
            }
        }

        for root_idx in touched_searching_roots {
            let root = &mut self.roots[root_idx];
            if root.stage == RootStage::Searching && root.phase_complete() {
                root.advance_phase(&config);
            }
        }

        Ok(())
    }

    /// Consume the completed session and return per-root actions, improved policies,
    /// completed values, visit counts, and telemetry counters.
    ///
    /// # Panics
    ///
    /// Panics if an `EvalWave` is still awaiting [`Self::submit_eval_results`] or if
    /// [`Self::next_eval_batch`] has not yet returned `None`.
    pub fn finish(self) -> SearchResult {
        assert!(
            self.pending_wave.is_none(),
            "cannot call finish() while an EvalWave is still awaiting submit_eval_results()"
        );
        assert!(
            self.is_done(),
            "cannot call finish() before next_eval_batch() returns None"
        );

        let n = self.roots.len();
        let mut selected_actions = Vec::with_capacity(n);
        let mut root_pi_improved = Vec::with_capacity(n);
        let mut root_values = Vec::with_capacity(n);
        let mut root_q_selected = Vec::with_capacity(n);
        let mut root_visit_counts = Vec::with_capacity(n);

        for root in self.roots {
            let (act, pi, val, q_sel, visits) = root.finalize(&self.config);
            selected_actions.push(act);
            root_pi_improved.push(pi);
            root_values.push(val);
            root_q_selected.push(q_sel);
            root_visit_counts.push(visits);
        }

        SearchResult {
            selected_actions,
            root_pi_improved,
            root_values,
            root_q_selected,
            root_visit_counts,
            stats: self.stats,
        }
    }
}
