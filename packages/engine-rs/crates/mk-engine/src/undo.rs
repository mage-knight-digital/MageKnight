//! Snapshot-based undo — `state.clone()` before reversible actions.
//!
//! Replaces the TS closure-based undo mechanism with a simpler snapshot approach.
//! Before each reversible action, the full game state is cloned and pushed onto
//! a stack. Undo pops the stack and replaces the current state.
//!
//! Irreversible actions (tile reveal, RNG-consuming operations, hidden-information
//! reveals, combat completion) set a checkpoint that clears the stack, preventing
//! undo past that point.

use mk_types::state::GameState;

/// Snapshot-based undo stack.
#[derive(Debug, Clone)]
pub struct UndoStack {
    /// Stack of saved game states (most recent on top).
    snapshots: Vec<GameState>,
    /// Whether a checkpoint has been set (irreversible action occurred).
    checkpoint_active: bool,
}

impl UndoStack {
    /// Create an empty undo stack.
    pub fn new() -> Self {
        Self {
            snapshots: Vec::new(),
            checkpoint_active: false,
        }
    }

    /// Save a snapshot of the current state before a reversible action.
    pub fn save(&mut self, state: &GameState) {
        self.snapshots.push(state.clone());
    }

    /// Whether undo is available (at least one snapshot, no checkpoint blocking).
    pub fn can_undo(&self) -> bool {
        !self.snapshots.is_empty()
    }

    /// How many undo steps are available.
    pub fn depth(&self) -> usize {
        self.snapshots.len()
    }

    /// Inspect the most recent saved snapshot without popping it.
    pub fn peek_snapshot(&self) -> Option<&GameState> {
        self.snapshots.last()
    }

    /// Pop the most recent snapshot into `state`, preserving `state.action_epoch`.
    ///
    /// Returns `true` if a snapshot was restored, or `false` if the stack was empty
    /// (leaving `state` untouched).
    pub fn restore_preserving_epoch(&mut self, state: &mut GameState) -> bool {
        let Some(restored) = self.snapshots.pop() else {
            return false;
        };
        let current_epoch = state.action_epoch;
        *state = restored;
        state.action_epoch = current_epoch;
        true
    }

    /// Pop the most recent snapshot into `state` and advance `state.action_epoch` by 1.
    ///
    /// Use this when restoring outside `apply_legal_action` (e.g. `mk-python`) so
    /// epochs remain strictly monotonic across undo.
    pub fn restore_next_epoch(&mut self, state: &mut GameState) -> bool {
        if !self.restore_preserving_epoch(state) {
            return false;
        }
        state.action_epoch += 1;
        true
    }

    /// Discard a speculative snapshot pushed at `saved_depth` when an action fails.
    pub(crate) fn rollback_speculative_save(&mut self, saved_depth: usize) {
        if self.snapshots.len() > saved_depth {
            self.snapshots.truncate(saved_depth);
        }
    }

    /// Set a checkpoint — clears the entire stack.
    /// Used after irreversible actions (tile reveal, RNG-consuming operations,
    /// hidden-information reveals, combat completion, etc.).
    pub fn set_checkpoint(&mut self) {
        self.snapshots.clear();
        self.checkpoint_active = true;
    }

    /// Whether a checkpoint has been set since the last clear.
    pub fn is_checkpoint_active(&self) -> bool {
        self.checkpoint_active
    }

    /// Clear the stack and reset checkpoint flag (e.g., at start of new turn).
    pub fn clear(&mut self) {
        self.snapshots.clear();
        self.checkpoint_active = false;
    }
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::create_solo_game;
    use mk_types::enums::Hero;

    #[test]
    fn new_stack_is_empty() {
        let stack = UndoStack::new();
        assert!(!stack.can_undo());
        assert_eq!(stack.depth(), 0);
    }

    #[test]
    fn save_and_restore_restores_state() {
        let mut stack = UndoStack::new();
        let mut state = create_solo_game(42, Hero::Arythea);
        let original_hand = state.players[0].hand.clone();

        // Save state
        stack.save(&state);
        assert!(stack.can_undo());
        assert_eq!(stack.depth(), 1);

        // Mutate state (simulating a reversible action)
        state.players[0].hand.clear();

        // Restore
        assert!(stack.restore_preserving_epoch(&mut state));
        assert_eq!(state.players[0].hand, original_hand);
        assert!(!stack.can_undo());
    }

    #[test]
    fn multiple_saves_and_restores() {
        let mut stack = UndoStack::new();
        let state1 = create_solo_game(42, Hero::Arythea);
        let state2 = create_solo_game(99, Hero::Tovak);
        let mut current = create_solo_game(7, Hero::Goldyx);

        stack.save(&state1);
        stack.save(&state2);
        assert_eq!(stack.depth(), 2);

        // Peek observes latest snapshot without popping
        assert_eq!(
            stack.peek_snapshot().map(|s| s.players[0].hero),
            Some(Hero::Tovak)
        );
        assert_eq!(stack.depth(), 2);

        // Restore in reverse order (LIFO)
        assert!(stack.restore_preserving_epoch(&mut current));
        assert_eq!(current.players[0].hero, Hero::Tovak);
        assert_eq!(
            stack.peek_snapshot().map(|s| s.players[0].hero),
            Some(Hero::Arythea)
        );

        assert!(stack.restore_preserving_epoch(&mut current));
        assert_eq!(current.players[0].hero, Hero::Arythea);
        assert!(stack.peek_snapshot().is_none());

        assert!(!stack.can_undo());
    }

    #[test]
    fn checkpoint_clears_stack() {
        let mut stack = UndoStack::new();
        let state = create_solo_game(42, Hero::Arythea);

        stack.save(&state);
        stack.save(&state);
        assert_eq!(stack.depth(), 2);

        stack.set_checkpoint();
        assert!(!stack.can_undo());
        assert_eq!(stack.depth(), 0);
        assert!(stack.is_checkpoint_active());
    }

    #[test]
    fn clear_resets_everything() {
        let mut stack = UndoStack::new();
        let state = create_solo_game(42, Hero::Arythea);

        stack.save(&state);
        stack.set_checkpoint();
        assert!(stack.is_checkpoint_active());

        stack.clear();
        assert!(!stack.can_undo());
        assert!(!stack.is_checkpoint_active());
    }

    #[test]
    fn restore_empty_returns_false_and_peek_returns_none() {
        let mut stack = UndoStack::new();
        let mut state = create_solo_game(42, Hero::Arythea);
        assert!(stack.peek_snapshot().is_none());
        assert!(!stack.restore_preserving_epoch(&mut state));
    }

    #[test]
    fn save_after_checkpoint_works() {
        let mut stack = UndoStack::new();
        let state = create_solo_game(42, Hero::Arythea);

        stack.set_checkpoint();
        assert!(!stack.can_undo());

        stack.save(&state);
        assert!(stack.can_undo());
        assert_eq!(stack.depth(), 1);
    }

    #[test]
    fn restore_preserving_epoch_keeps_current_epoch_and_restores_state() {
        let mut stack = UndoStack::new();
        let mut state = create_solo_game(42, Hero::Arythea);
        state.action_epoch = 5;
        let saved_fame = state.players[0].fame;

        stack.save(&state);
        state.players[0].fame += 10;
        state.action_epoch = 8;

        assert!(stack.restore_preserving_epoch(&mut state));
        assert_eq!(state.players[0].fame, saved_fame);
        assert_eq!(state.action_epoch, 8);
        assert!(!stack.can_undo());
    }

    #[test]
    fn restore_next_epoch_advances_epoch_monotonically() {
        let mut stack = UndoStack::new();
        let mut state = create_solo_game(42, Hero::Arythea);
        state.action_epoch = 3;
        let saved_fame = state.players[0].fame;

        stack.save(&state);
        state.players[0].fame += 7;
        state.action_epoch = 6;

        assert!(stack.restore_next_epoch(&mut state));
        assert_eq!(state.players[0].fame, saved_fame);
        assert_eq!(state.action_epoch, 7);
        assert!(!stack.can_undo());
    }

    #[test]
    fn restore_helpers_return_false_without_mutating_when_empty() {
        let mut stack = UndoStack::new();
        let mut state = create_solo_game(42, Hero::Arythea);
        state.action_epoch = 4;
        state.players[0].fame = 12;

        assert!(!stack.restore_preserving_epoch(&mut state));
        assert_eq!(state.action_epoch, 4);
        assert_eq!(state.players[0].fame, 12);

        assert!(!stack.restore_next_epoch(&mut state));
        assert_eq!(state.action_epoch, 4);
        assert_eq!(state.players[0].fame, 12);
    }

    #[test]
    fn rollback_speculative_save_truncates_and_preserves_checkpoint_flag() {
        let mut stack = UndoStack::new();
        let state = create_solo_game(42, Hero::Arythea);

        stack.set_checkpoint();
        assert!(stack.is_checkpoint_active());
        let saved_depth = stack.depth();
        assert_eq!(saved_depth, 0);

        stack.save(&state);
        assert_eq!(stack.depth(), 1);

        stack.rollback_speculative_save(saved_depth);
        assert_eq!(stack.depth(), 0);
        assert!(!stack.can_undo());
        assert!(stack.is_checkpoint_active());
    }
}
