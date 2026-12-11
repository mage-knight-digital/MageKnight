//! Result types shared by action handlers.

use mk_types::events::GameEvent;

/// Error from applying a legal action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// The action set was computed at a different epoch than the current state.
    StaleActionSet { expected: u64, got: u64 },
    /// Internal error — should never happen for properly enumerated actions.
    InternalError(String),
}

/// Error from validating and applying an untrusted action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckedApplyError {
    /// The action set was computed at a different epoch than the current state.
    StaleActionSet { expected: u64, got: u64 },
    /// The action is not currently legal for the acting player.
    ActionNotLegal,
    /// Internal error — should never happen for an enumerated legal action.
    InternalError(String),
}

/// Result of applying a legal action.
#[derive(Debug, Clone)]
pub struct ApplyResult {
    /// Whether the caller should re-enumerate legal actions.
    pub needs_reenumeration: bool,
    /// Whether the game has ended.
    pub game_ended: bool,
    /// Events emitted by this action (for replay recording / activity feed).
    pub events: Vec<GameEvent>,
}
