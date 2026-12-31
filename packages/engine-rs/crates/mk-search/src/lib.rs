//! Pure-Rust Determinized Gumbel AlphaZero MCTS engine (`mk-search`).
//!
//! Sibling crate to `mk-env` (depending only on `mk-types`, `mk-data`,
//! `mk-engine`, `mk-features`, and `rayon`) implementing K-world root
//! determinization, lazy child stepping with `UndoStack::new_checkpoint_tracker`,
//! intra-turn transposition DAG sharing, Bellman reward + turn-boundary
//! discounting, and pull/push wave evaluation.

pub mod config;
pub mod gumbel;
pub mod reward;
mod session;
mod tree;

pub use config::{
    EvalWave, GumbelSearchConfig, SearchError, SearchResult, SearchRootInput, SearchRewardConfig,
    SearchStats,
};
pub use session::SearchSession;
