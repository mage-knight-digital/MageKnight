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
    /// When `false`, `save()` skips cloning `GameState` snapshots while still
    /// tracking `checkpoint_active` transitions identically.
    track_snapshots: bool,
}

impl UndoStack {
    /// Create an empty undo stack.
    pub fn new() -> Self {
        Self {
            snapshots: Vec::new(),
            checkpoint_active: false,
            track_snapshots: true,
        }
    }

    /// Create a lightweight checkpoint tracker that never clones `GameState`
    /// snapshots on `save()`, while preserving `set_checkpoint()` and
    /// `is_checkpoint_active()` transitions identically to [`Self::new`].
    ///
    /// Intended for search engines (e.g. MCTS) that already own node state clones
    /// and only need engine-authoritative hidden-information / irreversibility
    /// boundary detection.
    pub fn new_checkpoint_tracker() -> Self {
        Self {
            snapshots: Vec::new(),
            checkpoint_active: false,
            track_snapshots: false,
        }
    }

    /// Save a snapshot of the current state before a reversible action.
    ///
    /// No-op when constructed via [`Self::new_checkpoint_tracker`].
    pub fn save(&mut self, state: &GameState) {
        if self.track_snapshots {
            self.snapshots.push(state.clone());
        }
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

    #[test]
    fn checkpoint_tracker_skips_snapshots_and_preserves_checkpoint_flag() {
        let mut tracker = UndoStack::new_checkpoint_tracker();
        let mut state = create_solo_game(42, Hero::Arythea);
        state.action_epoch = 7;

        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);
        assert!(tracker.peek_snapshot().is_none());
        assert!(!tracker.is_checkpoint_active());

        tracker.save(&state);
        tracker.save(&state);
        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);
        assert!(tracker.peek_snapshot().is_none());
        assert!(!tracker.is_checkpoint_active());

        // Restore calls are no-ops and leave state untouched.
        let saved_fame = state.players[0].fame;
        assert!(!tracker.restore_preserving_epoch(&mut state));
        assert!(!tracker.restore_next_epoch(&mut state));
        assert_eq!(state.action_epoch, 7);
        assert_eq!(state.players[0].fame, saved_fame);

        // set_checkpoint / clear toggle checkpoint_active while keeping tracker mode intact.
        tracker.set_checkpoint();
        assert!(tracker.is_checkpoint_active());
        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);

        // Subsequent saves leave checkpoint_active sticky (matching UndoStack::new()).
        let mut full = UndoStack::new();
        full.set_checkpoint();
        full.save(&state);
        tracker.save(&state);
        assert_eq!(tracker.is_checkpoint_active(), full.is_checkpoint_active());
        assert!(tracker.is_checkpoint_active());
        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);

        tracker.rollback_speculative_save(0);
        assert!(tracker.is_checkpoint_active());
        assert_eq!(tracker.depth(), 0);

        tracker.clear();
        assert!(!tracker.is_checkpoint_active());
        tracker.save(&state);
        assert!(!tracker.can_undo(), "clear() must preserve checkpoint-tracker mode");
        assert_eq!(tracker.depth(), 0);
    }

    #[test]
    fn checkpoint_tracker_matches_dynamic_checkpoint_and_error_rollback() {
        use crate::action_pipeline::apply_legal_action;
        use crate::setup::place_initial_tiles;
        use mk_data::cards::{
            CARD_CRYSTALLIZE, CARD_MARCH, CARD_SWIFTNESS, CARD_TRANQUILITY, CARD_WOUND,
        };
        use mk_types::enums::{BasicManaColor, RoundPhase};
        use mk_types::hex::HexCoord;
        use mk_types::ids::CardId;
        use mk_types::legal_action::LegalAction;

        let mut full_state = create_solo_game(11, Hero::Arythea);
        place_initial_tiles(&mut full_state);
        full_state.round_phase = RoundPhase::PlayerTurns;
        full_state.players[0].hand = vec![
            CardId::from(CARD_TRANQUILITY),
            CardId::from(CARD_MARCH),
            CardId::from(CARD_CRYSTALLIZE),
        ];
        full_state.players[0].deck = vec![CardId::from(CARD_SWIFTNESS), CardId::from(CARD_MARCH)];
        full_state.players[0].crystals.green = 1;
        let mut tracker_state = full_state.clone();

        let mut full_undo = UndoStack::new();
        let mut tracker_undo = UndoStack::new_checkpoint_tracker();

        // 1. Reversible card play (March basic): full saves snapshot; tracker skips snapshot; neither checkpoints.
        let play_march = LegalAction::PlayCardBasic {
            hand_index: 1,
            card_id: CardId::from(CARD_MARCH),
        };
        let epoch = full_state.action_epoch;
        apply_legal_action(&mut full_state, &mut full_undo, 0, &play_march, epoch).unwrap();
        apply_legal_action(&mut tracker_state, &mut tracker_undo, 0, &play_march, epoch).unwrap();
        assert!(full_undo.can_undo());
        assert!(!tracker_undo.can_undo());
        assert_eq!(tracker_undo.depth(), 0);
        assert!(!full_undo.is_checkpoint_active());
        assert!(!tracker_undo.is_checkpoint_active());

        // 2a. Rejected UndoPolicy::Save action must not set checkpoint on either stack.
        let bad_play = LegalAction::PlayCardPowered {
            hand_index: 99,
            card_id: CardId::from(CARD_TRANQUILITY),
            mana_color: Some(BasicManaColor::Green),
        };
        let epoch = full_state.action_epoch;
        assert!(apply_legal_action(&mut full_state, &mut full_undo, 0, &bad_play, epoch).is_err());
        assert!(
            apply_legal_action(&mut tracker_state, &mut tracker_undo, 0, &bad_play, epoch).is_err()
        );
        assert_eq!(
            tracker_undo.is_checkpoint_active(),
            full_undo.is_checkpoint_active()
        );
        assert!(!tracker_undo.is_checkpoint_active());
        assert!(!tracker_undo.can_undo());

        // 2b. Rejected UndoPolicy::Checkpoint action must not commit DeferredCheckpoint on either stack.
        let bad_explore = LegalAction::Explore {
            target_center: HexCoord::new(99, 99),
        };
        let epoch = full_state.action_epoch;
        assert!(
            apply_legal_action(&mut full_state, &mut full_undo, 0, &bad_explore, epoch).is_err()
        );
        assert!(
            apply_legal_action(&mut tracker_state, &mut tracker_undo, 0, &bad_explore, epoch)
                .is_err()
        );
        assert_eq!(
            tracker_undo.is_checkpoint_active(),
            full_undo.is_checkpoint_active()
        );
        assert!(!tracker_undo.is_checkpoint_active());
        assert!(!tracker_undo.can_undo());

        // 3. Dynamic checkpoint inside Save-policy action (Tranquility powered with a Wound in hand
        //    so both Heal and Draw choices remain open; choosing Draw 2 sets a dynamic checkpoint).
        full_state.players[0].hand.push(CardId::from(CARD_WOUND));
        tracker_state.players[0].hand.push(CardId::from(CARD_WOUND));

        let play_tranquility = LegalAction::PlayCardPowered {
            hand_index: 0,
            card_id: CardId::from(CARD_TRANQUILITY),
            mana_color: Some(BasicManaColor::Green),
        };
        let epoch = full_state.action_epoch;
        apply_legal_action(&mut full_state, &mut full_undo, 0, &play_tranquility, epoch).unwrap();
        apply_legal_action(&mut tracker_state, &mut tracker_undo, 0, &play_tranquility, epoch)
            .unwrap();
        assert!(!full_undo.is_checkpoint_active());
        assert!(!tracker_undo.is_checkpoint_active());
        assert!(!tracker_undo.can_undo());

        // Option 1 on Tranquility powered is Draw 2 cards (triggers dynamic set_checkpoint()).
        let draw_choice = LegalAction::ResolveChoice { choice_index: 1 };
        let epoch = full_state.action_epoch;
        apply_legal_action(&mut full_state, &mut full_undo, 0, &draw_choice, epoch).unwrap();
        apply_legal_action(&mut tracker_state, &mut tracker_undo, 0, &draw_choice, epoch).unwrap();
        assert!(
            full_undo.is_checkpoint_active(),
            "Tranquility powered Draw 2 must trigger dynamic checkpoint"
        );
        assert!(
            tracker_undo.is_checkpoint_active(),
            "checkpoint tracker must match dynamic checkpoint"
        );
        assert!(!tracker_undo.can_undo());
        assert_eq!(tracker_undo.depth(), 0);
    }

    #[test]
    fn checkpoint_tracker_parity_across_seeded_steps() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions;
        use crate::setup::place_initial_tiles;
        use mk_types::hex::HexCoord;
        use mk_types::legal_action::LegalAction;

        let heroes = [Hero::Arythea, Hero::Tovak, Hero::Goldyx, Hero::Norowas];
        let mut total_steps = 0usize;
        let mut reversible_steps = 0usize;
        let mut checkpoint_steps = 0usize;
        let mut saw_move = false;
        let mut saw_explore = false;
        let mut saw_card_play = false;
        let mut saw_site_or_combat = false;

        for (seed_idx, &hero) in heroes.iter().enumerate() {
            let seed = 100 + seed_idx as u32 * 37;
            let mut full_state = create_solo_game(seed, hero);
            place_initial_tiles(&mut full_state);
            let mut tracker_state = full_state.clone();

            let mut full_undo = UndoStack::new();
            let mut tracker_undo = UndoStack::new_checkpoint_tracker();
            let mut pick_state: u64 = u64::from(seed) ^ 0x9e37_79b9_7f4a_7c15;

            for _ in 0..80 {
                if full_state.game_ended {
                    break;
                }
                let legal = enumerate_legal_actions(&full_state, 0);
                let forward_actions: Vec<LegalAction> = legal
                    .actions
                    .into_iter()
                    .filter(|a| !matches!(a, LegalAction::Undo))
                    .collect();
                if forward_actions.is_empty() {
                    break;
                }

                // Prefer Explore, then site/combat actions, then advancing away from origin so the
                // trajectory reliably exercises moves, explores, card plays, site enters, and combat.
                let explores: Vec<&LegalAction> = forward_actions
                    .iter()
                    .filter(|a| matches!(a, LegalAction::Explore { .. }))
                    .collect();
                let site_or_combat: Vec<&LegalAction> = forward_actions
                    .iter()
                    .filter(|a| {
                        matches!(
                            a,
                            LegalAction::EnterSite
                                | LegalAction::ChallengeRampaging { .. }
                                | LegalAction::DeclareBlock { .. }
                                | LegalAction::ResolveAttack
                                | LegalAction::EndCombatPhase
                                | LegalAction::AssignDamageToHero { .. }
                                | LegalAction::AssignDamageToUnit { .. }
                        )
                    })
                    .collect();
                let outward_moves: Vec<&LegalAction> = {
                    let cur_dist = full_state.players[0]
                        .position
                        .map_or(0, |p| p.distance(HexCoord::new(0, 0)));
                    forward_actions
                        .iter()
                        .filter(|a| {
                            matches!(
                                a,
                                LegalAction::Move { target, .. }
                                    if target.distance(HexCoord::new(0, 0)) > cur_dist
                            )
                        })
                        .collect()
                };
                let non_end_turn: Vec<&LegalAction> = forward_actions
                    .iter()
                    .filter(|a| {
                        !matches!(
                            a,
                            LegalAction::EndTurn
                                | LegalAction::AnnounceEndOfRound
                                | LegalAction::ForfeitTurn
                        )
                    })
                    .collect();

                pick_state = pick_state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let idx = (pick_state >> 33) as usize;
                let action = if !explores.is_empty() {
                    explores[idx % explores.len()].clone()
                } else if !outward_moves.is_empty() {
                    outward_moves[idx % outward_moves.len()].clone()
                } else if !site_or_combat.is_empty() {
                    site_or_combat[idx % site_or_combat.len()].clone()
                } else if !non_end_turn.is_empty() {
                    non_end_turn[idx % non_end_turn.len()].clone()
                } else {
                    forward_actions[idx % forward_actions.len()].clone()
                };

                match &action {
                    LegalAction::Move { .. } => saw_move = true,
                    LegalAction::Explore { .. } => saw_explore = true,
                    LegalAction::PlayCardBasic { .. }
                    | LegalAction::PlayCardPowered { .. }
                    | LegalAction::PlayCardSideways { .. } => saw_card_play = true,
                    LegalAction::EnterSite
                    | LegalAction::ChallengeRampaging { .. }
                    | LegalAction::EndCombatPhase
                    | LegalAction::ResolveAttack
                    | LegalAction::DeclareBlock { .. } => saw_site_or_combat = true,
                    _ => {}
                }

                // Clear both stacks before each step so per-step checkpoint detection is checked
                // independently on every transition AND `clear()` is exercised across steps.
                full_undo.clear();
                tracker_undo.clear();

                let epoch = full_state.action_epoch;
                apply_legal_action(&mut full_state, &mut full_undo, 0, &action, epoch)
                    .expect("full_state step must succeed");
                apply_legal_action(&mut tracker_state, &mut tracker_undo, 0, &action, epoch)
                    .expect("tracker_state step must succeed");

                assert_eq!(
                    tracker_undo.is_checkpoint_active(),
                    full_undo.is_checkpoint_active(),
                    "checkpoint mismatch at seed={seed} step={total_steps} action={action:?}"
                );
                assert!(!tracker_undo.can_undo());
                assert_eq!(tracker_undo.depth(), 0);
                assert!(tracker_undo.peek_snapshot().is_none());
                assert_eq!(tracker_state.action_epoch, full_state.action_epoch);

                if full_undo.is_checkpoint_active() {
                    checkpoint_steps += 1;
                } else if full_undo.can_undo() {
                    reversible_steps += 1;
                }
                total_steps += 1;
            }
        }

        assert!(
            total_steps >= 200,
            "expected >= 200 seeded steps, ran {total_steps}"
        );
        assert!(
            reversible_steps > 0,
            "expected reversible steps where full UndoStack saved snapshots"
        );
        assert!(
            checkpoint_steps > 0,
            "expected checkpoint steps across seeded trajectory"
        );
        assert!(saw_card_play, "trajectory should exercise card plays");
        assert!(saw_move, "trajectory should exercise movement");
        assert!(saw_explore, "trajectory should exercise exploration");
        assert!(
            saw_site_or_combat,
            "trajectory should exercise site entry or combat"
        );
    }
}
