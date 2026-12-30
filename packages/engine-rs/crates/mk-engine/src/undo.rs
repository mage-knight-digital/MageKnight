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
    /// When `false`, `save()` skips cloning snapshots while `checkpoint_active`
    /// tracking remains identical to a full undo stack.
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

    /// Create a lightweight checkpoint tracker that skips `GameState::clone()` on `save()`.
    ///
    /// Preserves engine-authoritative [`Self::is_checkpoint_active`] parity with
    /// [`Self::new`] for hidden-information and RNG boundary detection during tree
    /// search, while keeping [`Self::can_undo`] `false` and [`Self::depth`] `0`.
    pub fn new_checkpoint_tracker() -> Self {
        Self {
            snapshots: Vec::new(),
            checkpoint_active: false,
            track_snapshots: false,
        }
    }

    /// Save a snapshot of the current state before a reversible action.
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
    fn checkpoint_tracker_skips_snapshots_and_tracks_checkpoints() {
        let mut tracker = UndoStack::new_checkpoint_tracker();
        let mut state = create_solo_game(42, Hero::Arythea);
        state.action_epoch = 5;
        state.players[0].fame = 11;

        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);
        assert!(!tracker.is_checkpoint_active());
        assert!(tracker.peek_snapshot().is_none());

        // Reversible save() must not store snapshots.
        tracker.save(&state);
        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);
        assert!(tracker.peek_snapshot().is_none());
        assert!(!tracker.is_checkpoint_active());

        // Restore helpers remain no-ops without mutating state or epoch.
        assert!(!tracker.restore_preserving_epoch(&mut state));
        assert!(!tracker.restore_next_epoch(&mut state));
        assert_eq!(state.action_epoch, 5);
        assert_eq!(state.players[0].fame, 11);

        // Speculative rollback is a safe no-op and preserves checkpoint_active.
        tracker.set_checkpoint();
        assert!(tracker.is_checkpoint_active());
        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);
        tracker.rollback_speculative_save(0);
        assert!(tracker.is_checkpoint_active());

        // clear() resets checkpoint_active while keeping snapshot tracking disabled.
        tracker.clear();
        assert!(!tracker.is_checkpoint_active());
        tracker.save(&state);
        assert!(!tracker.can_undo());
        assert_eq!(tracker.depth(), 0);
    }

    #[test]
    fn checkpoint_tracker_matches_dynamic_escalation_on_save_policy_actions() {
        use crate::action_pipeline::apply_legal_action;
        use crate::setup::place_initial_tiles;
        use mk_data::cards::CARD_MARCH;
        use mk_data::tactics::TACTIC_EARLY_BIRD;
        use mk_types::enums::{EnemyColor, SiteType, TimeOfDay};
        use mk_types::hex::HexCoord;
        use mk_types::ids::{CardId, TacticId};
        use mk_types::legal_action::LegalAction;
        use mk_types::state::{HexEnemy, Site};

        // Build a deterministic PlayerTurns state on Starting A.
        let mut base = create_solo_game(17, Hero::Arythea);
        place_initial_tiles(&mut base);
        let mut setup_undo = UndoStack::new();
        let setup_epoch = base.action_epoch;
        apply_legal_action(
            &mut base,
            &mut setup_undo,
            0,
            &LegalAction::SelectTactic {
                tactic_id: TacticId::from(TACTIC_EARLY_BIRD),
            },
            setup_epoch,
        )
        .expect("tactic selection must succeed");

        // 1. Reversible UndoPolicy::Save action (PlayCardBasic March): neither triggers checkpoint.
        base.players[0].hand = vec![CardId::from(CARD_MARCH)];
        let mut rev_full_state = base.clone();
        let mut rev_tracker_state = base.clone();
        let mut rev_full = UndoStack::new();
        let mut rev_tracker = UndoStack::new_checkpoint_tracker();

        let play_march = LegalAction::PlayCardBasic {
            hand_index: 0,
            card_id: CardId::from(CARD_MARCH),
        };
        let rev_epoch = rev_full_state.action_epoch;
        apply_legal_action(
            &mut rev_full_state,
            &mut rev_full,
            0,
            &play_march,
            rev_epoch,
        )
        .expect("playing March must succeed");
        apply_legal_action(
            &mut rev_tracker_state,
            &mut rev_tracker,
            0,
            &play_march,
            rev_epoch,
        )
        .expect("playing March with tracker must succeed");

        assert!(rev_full.can_undo());
        assert!(!rev_full.is_checkpoint_active());
        assert!(!rev_tracker.can_undo());
        assert_eq!(rev_tracker.depth(), 0);
        assert!(!rev_tracker.is_checkpoint_active());

        // 2. Dynamically escalating UndoPolicy::Save action: Move adjacent to an unrevealed Keep.
        let origin = base.players[0].position.expect("player has position");
        let target = origin
            .neighbors()
            .into_iter()
            .find(|c| {
                base.map.hexes.get(&c.key()).is_some_and(|h| {
                    h.terrain.day_cost().is_some() && h.enemies.is_empty() && h.site.is_none()
                })
            })
            .expect("starting tile has a passable empty neighbor");
        let adjacent_reveal_hex = target
            .neighbors()
            .into_iter()
            .find(|c| {
                *c != origin
                    && c.distance(origin) > 1
                    && base.map.hexes.contains_key(&c.key())
            })
            .expect("target hex has a map neighbor not adjacent to origin");

        let mut esc_base = base.clone();
        esc_base.time_of_day = TimeOfDay::Day;
        esc_base.players[0].move_points = 10;
        let reveal_token = esc_base
            .enemy_tokens
            .gray_draw
            .pop()
            .expect("solo game initializes gray enemy draw pile");
        let reveal_hex = esc_base
            .map
            .hexes
            .get_mut(&adjacent_reveal_hex.key())
            .unwrap();
        reveal_hex.site = Some(Site {
            site_type: SiteType::Keep,
            owner: None,
            is_conquered: false,
            is_burned: false,
            is_secret: false,
            city_color: None,
            mine_color: None,
            deep_mine_colors: None,
        });
        reveal_hex.enemies.push(HexEnemy {
            token_id: reveal_token,
            color: EnemyColor::Gray,
            is_revealed: false,
        });

        let mut esc_full_state = esc_base.clone();
        let mut esc_tracker_state = esc_base;
        let mut esc_full = UndoStack::new();
        let mut esc_tracker = UndoStack::new_checkpoint_tracker();

        let move_action = LegalAction::Move {
            target: HexCoord::new(target.q, target.r),
            cost: 2,
        };
        let esc_epoch = esc_full_state.action_epoch;
        apply_legal_action(
            &mut esc_full_state,
            &mut esc_full,
            0,
            &move_action,
            esc_epoch,
        )
        .expect("move with adjacent reveal must succeed");
        apply_legal_action(
            &mut esc_tracker_state,
            &mut esc_tracker,
            0,
            &move_action,
            esc_epoch,
        )
        .expect("move with tracker must succeed");

        assert!(esc_full.is_checkpoint_active());
        assert!(!esc_full.can_undo());
        assert!(esc_tracker.is_checkpoint_active());
        assert!(!esc_tracker.can_undo());
        assert_eq!(esc_tracker.depth(), 0);
    }

    #[test]
    fn checkpoint_tracker_matches_full_undo_stack_across_seeded_play() {
        use crate::action_pipeline::apply_legal_action;
        use crate::legal_actions::enumerate_legal_actions_with_undo;
        use crate::setup::place_initial_tiles;
        use mk_types::legal_action::LegalAction;

        let mut total_steps = 0usize;
        let mut checkpoint_steps = 0usize;
        let mut reversible_steps = 0usize;
        let mut saw_move = false;
        let mut saw_explore = false;
        let mut saw_card_play = false;
        let mut saw_combat_or_site = false;

        // Deterministic priority selector so seeded rollouts build Move points, march toward
        // the nearest unfilled tile slot, explore tiles, enter sites, and fight combats.
        let pick_action = |state: &GameState, actions: &[LegalAction], step_rng: u64| -> usize {
            let player = &state.players[0];
            let need_move = player.move_points < 6 && state.combat.is_none();
            let nearest_open_slot = player.position.and_then(|pos| {
                state
                    .map
                    .tile_slots
                    .values()
                    .filter(|slot| !slot.filled)
                    .min_by_key(|slot| (slot.row, slot.coord.distance(pos)))
                    .map(|slot| slot.coord)
            });
            let priority = |a: &LegalAction| -> u8 {
                match a {
                    LegalAction::Undo => 255,
                    LegalAction::Explore { .. } => 0,
                    LegalAction::DeclareBlock { .. }
                    | LegalAction::ResolveAttack
                    | LegalAction::AssignDamageToHero { .. }
                    | LegalAction::AssignDamageToUnit { .. }
                    | LegalAction::EndCombatPhase
                    | LegalAction::ConfirmRampagingChallenge => 1,
                    LegalAction::PlayCardBasic { card_id, .. }
                    | LegalAction::PlayCardPowered { card_id, .. }
                        if need_move
                            && matches!(
                                card_id.as_str(),
                                mk_data::cards::CARD_MARCH | mk_data::cards::CARD_STAMINA
                            ) =>
                    {
                        2
                    }
                    LegalAction::PlayCardSideways {
                        sideways_as: mk_types::enums::SidewaysAs::Move,
                        ..
                    } if need_move => 3,
                    LegalAction::Move { target, .. }
                        if nearest_open_slot.is_some_and(|goal| {
                            player
                                .position
                                .is_some_and(|pos| target.distance(goal) < pos.distance(goal))
                        }) =>
                    {
                        4
                    }
                    LegalAction::EnterSite | LegalAction::ChallengeRampaging { .. } => 5,
                    LegalAction::Move { .. } => 6,
                    LegalAction::SelectTactic { .. }
                    | LegalAction::ResolveChoice { .. }
                    | LegalAction::SubsetSelect { .. }
                    | LegalAction::SubsetConfirm => 7,
                    LegalAction::PlayCardBasic { .. }
                    | LegalAction::PlayCardPowered { .. }
                    | LegalAction::PlayCardSideways { .. } => 8,
                    LegalAction::EndTurn | LegalAction::AnnounceEndOfRound => 10,
                    _ => 9,
                }
            };
            let best_prio = actions.iter().map(priority).min().unwrap_or(255);
            let candidates: Vec<usize> = actions
                .iter()
                .enumerate()
                .filter(|(_, a)| priority(a) == best_prio)
                .map(|(i, _)| i)
                .collect();
            if best_prio == 4 || best_prio == 6 {
                if let Some(goal) = nearest_open_slot {
                    return *candidates
                        .iter()
                        .min_by_key(|&&i| match actions[i] {
                            LegalAction::Move { target, .. } => {
                                let backtrack = usize::from(player.last_move_from == Some(target));
                                (backtrack, target.distance(goal))
                            }
                            _ => (2, u32::MAX),
                        })
                        .unwrap();
                }
            }
            candidates[(step_rng as usize) % candidates.len()]
        };

        for seed in [11u32, 42, 99, 2025] {
            let mut full_state = create_solo_game(seed, Hero::Arythea);
            place_initial_tiles(&mut full_state);
            let mut tracker_state = full_state.clone();

            let mut full_turn = UndoStack::new();
            let mut tracker_turn = UndoStack::new_checkpoint_tracker();

            for step in 0..80u64 {
                if full_state.game_ended {
                    break;
                }
                // Enumerate without Undo so both stacks execute identical non-Undo actions.
                let legal = enumerate_legal_actions_with_undo(
                    &full_state,
                    0,
                    &UndoStack::new_checkpoint_tracker(),
                );
                if legal.actions.is_empty() {
                    break;
                }
                let chosen =
                    legal.actions[pick_action(&full_state, &legal.actions, seed as u64 + step)]
                        .clone();
                match &chosen {
                    LegalAction::Move { .. } => saw_move = true,
                    LegalAction::Explore { .. } => saw_explore = true,
                    LegalAction::PlayCardBasic { .. }
                    | LegalAction::PlayCardPowered { .. }
                    | LegalAction::PlayCardSideways { .. } => saw_card_play = true,
                    LegalAction::EnterSite
                    | LegalAction::ChallengeRampaging { .. }
                    | LegalAction::DeclareBlock { .. }
                    | LegalAction::EndCombatPhase => saw_combat_or_site = true,
                    _ => {}
                }

                // 1. Per-step fresh parity (models MCTS single-step hidden-info detection).
                let mut step_full_state = full_state.clone();
                let mut step_tracker_state = full_state.clone();
                let mut step_full = UndoStack::new();
                let mut step_tracker = UndoStack::new_checkpoint_tracker();

                let epoch = full_state.action_epoch;
                apply_legal_action(&mut step_full_state, &mut step_full, 0, &chosen, epoch)
                    .expect("step full action must succeed");
                apply_legal_action(&mut step_tracker_state, &mut step_tracker, 0, &chosen, epoch)
                    .expect("step tracker action must succeed");

                assert_eq!(
                    step_tracker.is_checkpoint_active(),
                    step_full.is_checkpoint_active(),
                    "per-step checkpoint parity mismatch on seed={seed} step={step} action={chosen:?}"
                );
                assert!(!step_tracker.can_undo());
                assert_eq!(step_tracker.depth(), 0);
                assert!(step_tracker.peek_snapshot().is_none());

                if step_full.is_checkpoint_active() {
                    checkpoint_steps += 1;
                } else {
                    reversible_steps += 1;
                }

                // 2. Turn-scoped persistent parity (cleared across turn/round boundaries).
                let turn_before = full_state.turn_number;
                let round_before = full_state.round;
                apply_legal_action(&mut full_state, &mut full_turn, 0, &chosen, epoch)
                    .expect("turn full action must succeed");
                apply_legal_action(&mut tracker_state, &mut tracker_turn, 0, &chosen, epoch)
                    .expect("turn tracker action must succeed");

                assert_eq!(
                    tracker_turn.is_checkpoint_active(),
                    full_turn.is_checkpoint_active(),
                    "turn-scoped checkpoint parity mismatch on seed={seed} step={step} action={chosen:?}"
                );
                assert!(!tracker_turn.can_undo());
                assert_eq!(tracker_turn.depth(), 0);
                assert!(tracker_turn.peek_snapshot().is_none());

                if full_state.turn_number != turn_before || full_state.round != round_before {
                    full_turn.clear();
                    tracker_turn.clear();
                }

                total_steps += 1;
            }
        }

        assert!(
            total_steps >= 200,
            "expected >= 200 seeded steps, ran {total_steps}"
        );
        assert!(checkpoint_steps > 0, "must exercise checkpoint steps");
        assert!(reversible_steps > 0, "must exercise reversible steps");
        assert!(saw_move, "seeded rollout must exercise Move");
        assert!(saw_explore, "seeded rollout must exercise Explore");
        assert!(saw_card_play, "seeded rollout must exercise card play");
        assert!(
            saw_combat_or_site,
            "seeded rollout must exercise combat or site entry"
        );
    }
}
