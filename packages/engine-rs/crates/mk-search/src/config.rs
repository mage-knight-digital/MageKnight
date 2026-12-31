//! Public configuration, wave I/O, telemetry, and error types for `mk-search`.

use std::fmt;

use mk_features::EncodedStepV2;
use mk_types::legal_action::LegalActionSet;
use mk_types::state::GameState;

/// Configuration for Determinized Gumbel AlphaZero MCTS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GumbelSearchConfig {
    /// Total simulation budget `B` per non-trivial root.
    pub num_simulations: usize,
    /// Number of determinized root worlds `K` sharing one Sequential Halving schedule.
    pub num_worlds: usize,
    /// Maximum number of root actions considered in Sequential Halving (`m`).
    pub max_considered_actions: usize,
    /// Visit offset `c_visit` in MCTX Q-transformation (`sigma = (c_visit + max_N) * c_scale * q_norm`).
    pub c_visit: f32,
    /// Scale factor `c_scale` in MCTX Q-transformation.
    pub c_scale: f32,
    /// Scale applied to root Gumbel noise (`0.0` disables Gumbel noise).
    pub gumbel_scale: f32,
    /// Discount factor applied across turn/round/terminal boundaries.
    pub gamma_turn: f32,
    /// Discount factor applied across intra-turn micro-steps.
    pub gamma_intra: f32,
    /// Minimum denominator span for Q-normalization (`0.0` uses exact `max_q - min_q`).
    pub q_min_span: f32,
}

impl Default for GumbelSearchConfig {
    fn default() -> Self {
        Self {
            num_simulations: 32,
            num_worlds: 4,
            max_considered_actions: 16,
            c_visit: 50.0,
            c_scale: 1.0,
            gumbel_scale: 1.0,
            gamma_turn: 0.99,
            gamma_intra: 1.0,
            q_min_span: 0.0,
        }
    }
}

impl GumbelSearchConfig {
    /// Validate that numeric hyperparameters are finite and within valid ranges.
    pub fn validate(&self) -> Result<(), SearchError> {
        if self.num_worlds == 0 {
            return Err(SearchError::InvalidConfig {
                field: "num_worlds",
                reason: "must be >= 1",
            });
        }
        if self.max_considered_actions == 0 {
            return Err(SearchError::InvalidConfig {
                field: "max_considered_actions",
                reason: "must be >= 1",
            });
        }
        for (field, val) in [
            ("c_visit", self.c_visit),
            ("c_scale", self.c_scale),
            ("gumbel_scale", self.gumbel_scale),
            ("gamma_turn", self.gamma_turn),
            ("gamma_intra", self.gamma_intra),
            ("q_min_span", self.q_min_span),
        ] {
            if !val.is_finite() {
                return Err(SearchError::InvalidConfig {
                    field,
                    reason: "must be finite",
                });
            }
        }
        if self.c_visit < 0.0 {
            return Err(SearchError::InvalidConfig {
                field: "c_visit",
                reason: "must be >= 0.0",
            });
        }
        if self.c_scale < 0.0 {
            return Err(SearchError::InvalidConfig {
                field: "c_scale",
                reason: "must be >= 0.0",
            });
        }
        if self.gumbel_scale < 0.0 {
            return Err(SearchError::InvalidConfig {
                field: "gumbel_scale",
                reason: "must be >= 0.0",
            });
        }
        if !(0.0..=1.0).contains(&self.gamma_turn) {
            return Err(SearchError::InvalidConfig {
                field: "gamma_turn",
                reason: "must be in [0.0, 1.0]",
            });
        }
        if !(0.0..=1.0).contains(&self.gamma_intra) {
            return Err(SearchError::InvalidConfig {
                field: "gamma_intra",
                reason: "must be in [0.0, 1.0]",
            });
        }
        if self.q_min_span < 0.0 {
            return Err(SearchError::InvalidConfig {
                field: "q_min_span",
                reason: "must be >= 0.0",
            });
        }
        Ok(())
    }
}

/// Per-edge reward weights used during MCTS backup.
///
/// Mirrors Python `RewardConfig` so search edge rewards match any checkpoint's
/// critic value scale (both Solo Conquest official-score runs and custom
/// CombatDrill shaping runs).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchRewardConfig {
    /// Multiplier for `Δ(SoloLiveScore.total_score)`.
    pub game_score_delta_scale: f32,
    /// Multiplier for `Δ(player.fame)`.
    pub fame_delta_scale: f32,
    /// Multiplier for `Δ(SoloLiveScore.achievement_points_no_wounds)`.
    pub achievement_delta_scale: f32,
    /// Multiplier for `Δ(SoloLiveScore.objective_points)`.
    pub objective_delta_scale: f32,
    /// Multiplier for `Δ(hand_wound_count)` (negative penalizes gaining wounds, matching Python `RewardConfig.wound_penalty`).
    pub wound_delta_penalty: f32,
    /// Constant per-step penalty/bonus added to every edge.
    pub step_penalty: f32,
    /// One-time bonus on the transition where `scenario_end_triggered` flips `false -> true`.
    pub scenario_trigger_bonus: f32,
    /// Terminal bonus per non-wound card remaining in hand when an episode ends naturally.
    pub cards_remaining_bonus: f32,
    /// Terminal constant bonus when an episode ends naturally (including `CombatDrill` exit).
    pub terminal_end_bonus: f32,
    /// Terminal multiplier on final `player.fame` when an episode ends naturally.
    pub terminal_fame_scale: f32,
    /// Potential-based full-deck wound shaping weight `k` (`phi(s) = -k * (wounds / cards)^2`).
    pub wound_shaping_k: f32,
}

impl SearchRewardConfig {
    /// Zeroed reward config (convenient base for custom CombatDrill configurations).
    pub const fn zero() -> Self {
        Self {
            game_score_delta_scale: 0.0,
            fame_delta_scale: 0.0,
            achievement_delta_scale: 0.0,
            objective_delta_scale: 0.0,
            wound_delta_penalty: 0.0,
            step_penalty: 0.0,
            scenario_trigger_bonus: 0.0,
            cards_remaining_bonus: 0.0,
            terminal_end_bonus: 0.0,
            terminal_fame_scale: 0.0,
            wound_shaping_k: 0.0,
        }
    }

    /// Official solo live-score delta reward (`Δ(SoloLiveScore.total_score)` with zero double-counting).
    pub const fn official_score() -> Self {
        Self {
            game_score_delta_scale: 1.0,
            ..Self::zero()
        }
    }

    /// Validate that all reward weights are finite so edge rewards never poison backups.
    pub fn validate(&self) -> Result<(), SearchError> {
        for (field, val) in [
            ("game_score_delta_scale", self.game_score_delta_scale),
            ("fame_delta_scale", self.fame_delta_scale),
            ("achievement_delta_scale", self.achievement_delta_scale),
            ("objective_delta_scale", self.objective_delta_scale),
            ("wound_delta_penalty", self.wound_delta_penalty),
            ("step_penalty", self.step_penalty),
            ("scenario_trigger_bonus", self.scenario_trigger_bonus),
            ("cards_remaining_bonus", self.cards_remaining_bonus),
            ("terminal_end_bonus", self.terminal_end_bonus),
            ("terminal_fame_scale", self.terminal_fame_scale),
            ("wound_shaping_k", self.wound_shaping_k),
        ] {
            if !val.is_finite() {
                return Err(SearchError::InvalidRewardConfig {
                    field,
                    reason: "must be finite",
                });
            }
        }
        Ok(())
    }

    /// Returns `true` when any weight needs `calculate_solo_live_score()`.
    pub(crate) fn needs_live_score(&self) -> bool {
        self.game_score_delta_scale != 0.0
            || self.achievement_delta_scale != 0.0
            || self.objective_delta_scale != 0.0
    }
}

impl Default for SearchRewardConfig {
    fn default() -> Self {
        Self::official_score()
    }
}

/// Borrowed input describing one root position to search.
#[derive(Debug, Clone, Copy)]
pub struct SearchRootInput<'a> {
    pub state: &'a GameState,
    pub legal_actions: &'a LegalActionSet,
    /// When `true` (e.g. `TrainingScenario::CombatDrill`), exiting combat (`combat.is_none()`) terminates the branch.
    pub end_on_combat_exit: bool,
}

/// Batch of encoded non-terminal leaves awaiting neural network evaluation.
///
/// Guaranteed non-empty whenever returned as `Some(wave)` by `SearchSession::next_eval_batch`.
#[derive(Debug, Clone)]
pub struct EvalWave {
    pub encoded_steps: Vec<EncodedStepV2>,
    pub fames: Vec<i32>,
    pub action_counts: Vec<usize>,
}

impl EvalWave {
    /// Number of leaves in this wave.
    pub fn len(&self) -> usize {
        self.encoded_steps.len()
    }

    /// Whether this wave contains zero leaves (never true for waves returned by `next_eval_batch`).
    pub fn is_empty(&self) -> bool {
        self.encoded_steps.is_empty()
    }

    /// Maximum legal action count across all leaves in this wave.
    pub fn max_actions(&self) -> usize {
        self.action_counts.iter().copied().max().unwrap_or(0)
    }
}

/// Telemetry counters accumulated across an entire `SearchSession`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchStats {
    pub waves: u64,
    pub nn_evals: u64,
    pub lazy_expansions: u64,
    pub transposition_hits: u64,
    pub terminal_hits: u64,
}

/// Final outputs returned by `SearchSession::finish`.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// Selected action index per root (`-1` only if a root had 0 legal actions).
    pub selected_actions: Vec<i32>,
    /// Improved Gumbel policy `pi_improved = softmax(l + sigma)` per root (export hook for Expert Iteration).
    pub root_pi_improved: Vec<Vec<f32>>,
    /// Completed root value estimate `v_mix` per root (`0.0` for forced-action roots).
    pub root_values: Vec<f32>,
    /// Mean Q-value of the selected root action (`v_mix` if unvisited; `0.0` for forced-action roots).
    pub root_q_selected: Vec<f32>,
    /// Shared visit counts `N_root[a]` per root action.
    pub root_visit_counts: Vec<Vec<u32>>,
    /// Session-wide telemetry counters.
    pub stats: SearchStats,
}

/// Errors returned by `SearchSession::submit_eval_results` or config validation.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchError {
    InvalidConfig {
        field: &'static str,
        reason: &'static str,
    },
    InvalidRewardConfig {
        field: &'static str,
        reason: &'static str,
    },
    UnsupportedRoot {
        root_idx: usize,
        reason: &'static str,
    },
    NoPendingWave,
    ValuesLengthMismatch {
        expected: usize,
        actual: usize,
    },
    LogitsLengthMismatch {
        expected: usize,
        actual: usize,
    },
    LogitsLengthOverflow {
        num_leaves: usize,
        max_actions: usize,
    },
    MaxActionsTooSmall {
        required: usize,
        provided: usize,
    },
    NonFiniteValue {
        leaf_index: usize,
        value: f32,
    },
    NonFiniteLogit {
        leaf_index: usize,
        action_index: usize,
        value: f32,
    },
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig { field, reason } => {
                write!(f, "invalid GumbelSearchConfig.{field}: {reason}")
            }
            Self::InvalidRewardConfig { field, reason } => {
                write!(f, "invalid SearchRewardConfig.{field}: {reason}")
            }
            Self::UnsupportedRoot { root_idx, reason } => {
                write!(f, "unsupported SearchRootInput[{root_idx}]: {reason}")
            }
            Self::NoPendingWave => write!(f, "submit_eval_results called with no pending EvalWave"),
            Self::ValuesLengthMismatch { expected, actual } => {
                write!(f, "values length mismatch: expected {expected}, got {actual}")
            }
            Self::LogitsLengthMismatch { expected, actual } => {
                write!(f, "logits length mismatch: expected {expected}, got {actual}")
            }
            Self::LogitsLengthOverflow {
                num_leaves,
                max_actions,
            } => {
                write!(
                    f,
                    "logits shape overflow: {num_leaves} * {max_actions} exceeds usize::MAX"
                )
            }
            Self::MaxActionsTooSmall { required, provided } => {
                write!(
                    f,
                    "max_actions too small for EvalWave: required >= {required}, got {provided}"
                )
            }
            Self::NonFiniteValue { leaf_index, value } => {
                write!(f, "non-finite value at leaf {leaf_index}: {value}")
            }
            Self::NonFiniteLogit {
                leaf_index,
                action_index,
                value,
            } => {
                write!(
                    f,
                    "non-finite logit at leaf {leaf_index}, valid action {action_index}: {value}"
                )
            }
        }
    }
}

impl std::error::Error for SearchError {}
