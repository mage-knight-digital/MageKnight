//! Queue-based iterative effect resolution.
//!
//! Replaces the TS recursive `resolveEffect()` with a `VecDeque` that
//! processes effects one at a time. This avoids stack overflow risk and
//! makes the control flow explicit.
//!
//! ## Key concepts
//!
//! - **Atomic effects** (GainMove, GainAttack, etc.) directly mutate `GameState`.
//! - **Structural effects** (Compound, Conditional, Scaling) decompose into
//!   sub-effects that are pushed to the front of the queue.
//! - **Choice effects** pause the queue and return the options to the caller.
//!   The remaining queue entries become the "continuation" stored alongside
//!   the pending choice in player state.
//! - A combat enemy selection owns its continuation. Other custom pendings
//!   retain their remaining queue in `PendingQueue::continuation` until their
//!   final resolution; a custom-installed Choice owns it like any other choice.
//!   No effect implicitly terminates the remaining queue.
//!
//! ## Flow
//!
//! ```text
//! PLAY_CARD → push card effect → drain queue
//!   → if NeedsChoice: store options + continuation in player.pending
//!   → if Complete: done
//!
//! RESOLVE_CHOICE → push chosen option + continuation → drain queue
//!   → repeat until complete
//! ```

mod advanced_actions;
mod artifacts;
mod atomic;
mod blood_of_ancients;
mod book_of_wisdom;
mod choice_resolution;
pub(crate) mod call_to_arms;
pub(crate) mod card_queries;
mod conditions;
#[cfg(test)]
pub(crate) use conditions::{
    evaluate_condition as evaluate_condition_pub, evaluate_scaling as evaluate_scaling_pub,
};
pub(crate) use conditions::{evaluate_condition, is_resolvable_with_context};
pub(crate) use atomic::{
    add_wounds_to_hand, apply_golden_grail_draw_on_heal_direct, apply_golden_grail_fame,
    apply_non_enemy_spell_wound, bow_transformation_options, change_reputation,
    remove_wounds_from_hand,
};
pub(crate) use advanced_actions::process_rush_of_adrenaline_on_wound;
pub(crate) mod continuation;
mod decompose;
mod discard_for_bonus;
pub(crate) mod dodge_and_weave;
pub(crate) use dodge_and_weave::{
    apply_dodge_and_weave_attack_bonus, record_non_enemy_combat_hand_wound,
};
mod magic_talent;
mod mana_claim;
mod mana_storm;
mod meditation;
mod multi_step;
mod peaceful_moment;
mod resolve;
mod spells;
pub(crate) use spells::{
    apply_pending_possess_attacks, promote_deferred_savage_harvesting, trigger_savage_harvesting,
};
#[cfg(test)]
pub(crate) use spells::skip_enemy_attack_eligible_enemies as skip_enemy_attack_eligible_enemies_pub;
mod spell_forge;
mod training;
mod tome_of_all_spells;
mod utils;
pub(crate) use utils::consume_blue_lake_mana;

#[cfg(test)]
mod tests;

use std::collections::VecDeque;

use mk_types::effect::*;
use mk_types::ids::{CardId, SkillId};
use mk_types::pending::{
    ActivePending, ChoiceResolution, ContinuationEntry,
};
use mk_types::state::*;

use crate::undo::UndoStack;

pub use self::choice_resolution::{resolve_pending_choice, ResolveChoiceError};
pub(crate) use self::choice_resolution::resolve_pending_choice_with_undo;
pub(crate) use self::decompose::{enumerate_decompose_choices, resolve_decompose_with_undo};
pub(crate) use self::discard_for_bonus::{
    enumerate_discard_for_bonus_choices, resolve_discard_for_bonus_with_undo,
};
#[cfg(test)]
pub(crate) use self::conditions::is_resolvable;
pub(crate) use self::conditions::{
    free_effect_consumes_immediate_mana, is_resolvable_excluding_hand_index,
    payment_preserves_effect_resources, post_payment_resource_check,
};
pub(crate) use self::call_to_arms::describe_call_to_arms_ability;
pub(crate) use self::mana_storm::describe_mana_storm_die;
pub(crate) use self::spell_forge::describe_spell_forge_crystal;
pub(crate) use self::training::{apply_resolve_training, enumerate_training_choices};
pub use self::peaceful_moment::enter_peaceful_moment_conversion;
pub(crate) use self::peaceful_moment::enter_peaceful_moment_conversion_with_undo;
pub(crate) use self::utils::{
    eligible_action_hand_indices,
    eligible_colored_hand_cards, eligible_crystal_gain_colors, eligible_hand_card_indices,
    free_recruit_unit_indices, hand_card_effect_choices, has_eligible_discard_for_attack_card,
    select_colored_hand_card, ColoredHandCardScope, CrystalGainEligibility, HandCardDestination,
};
pub(crate) use self::utils::{
    can_pay_blue_lake_mana, gain_crystal_color, replenish_aa_offer, replenish_spell_offer,
};

// =============================================================================
// Constants
// =============================================================================

pub(crate) use self::book_of_wisdom::{apply_resolve_book_of_wisdom, enumerate_book_of_wisdom_choices};
pub(crate) use self::meditation::{
    apply_meditation_done_selecting, apply_resolve_meditation, enumerate_meditation_choices,
};
pub(crate) use self::tome_of_all_spells::{apply_resolve_tome_of_all_spells, enumerate_tome_choices};

use mk_data::sites::{MAX_REPUTATION, MIN_REPUTATION};

/// Maximum crystals per color.
const MAX_CRYSTALS_PER_COLOR: u8 = 3;

/// Fallback source card ID when a queued effect has no attributed card or play-area entry.
pub(super) const UNKNOWN_SOURCE_CARD_ID: &str = "unknown";

// =============================================================================
// Queue types
// =============================================================================

/// A single effect waiting to be resolved, with source metadata.
#[derive(Debug, Clone)]
pub struct QueuedEffect {
    pub effect: CardEffect,
    pub source_card_id: Option<CardId>,
}

/// Result of draining the effect queue.
#[derive(Debug)]
pub enum DrainResult {
    /// All effects resolved successfully, queue is empty.
    Complete,
    /// Player must choose from options before resolution can continue.
    /// `continuation` holds the remaining effects to process after the choice.
    NeedsChoice {
        options: Vec<CardEffect>,
        continuation: Vec<QueuedEffect>,
        resolution: ChoiceResolution,
    },
    /// A custom pending (not Choice) was set directly on the player.
    /// The player must resolve this pending before continuing.
    PendingSet,
}

/// Internal result from resolving a single effect.
enum ResolveResult {
    /// Effect applied directly to state.
    Applied,
    /// Effect applied directly and spent a mana color whose Mana Enhancement
    /// trigger should run after any outer card-powering payment trigger.
    AppliedWithManaSpent(mk_types::enums::ManaColor),
    /// Effect decomposed into sub-effects to push to queue front.
    Decomposed(Vec<CardEffect>),
    /// Effect decomposed into sub-effects and spent a mana color whose Mana Enhancement
    /// trigger should run after any outer card-powering payment trigger.
    DecomposedWithManaSpent(Vec<CardEffect>, mk_types::enums::ManaColor),
    /// Effect decomposed into sub-effects with explicit per-effect source attribution.
    DecomposedWithSource(Vec<QueuedEffect>),
    /// Player must choose. Options are the available choices.
    NeedsChoice(Vec<CardEffect>),
    /// Player must choose, with a specific resolution strategy.
    NeedsChoiceWith(Vec<CardEffect>, ChoiceResolution),
    /// Effect was not applicable (e.g., no-op, unresolvable).
    Skipped,
    /// A custom pending was set directly on the player. Queue should stop.
    PendingSet,
    /// SelectCombatEnemy needs player to choose a target. Queue should stop + save continuation.
    NeedsSelectCombatEnemy {
        card_id: Option<CardId>,
        eligible_enemy_ids: Vec<String>,
        template: mk_types::pending::SelectEnemyTemplate,
    },
}

/// Internal queue entry retaining transient skill attribution across decompositions.
#[derive(Debug, Clone)]
struct QueueItem {
    queued: QueuedEffect,
    source_skill_id: Option<SkillId>,
    /// When `true`, `queued.source_card_id` came from `ResolveResult::DecomposedWithSource`
    /// and should override outer `PendingChoiceSource::Card` attribution if resolution pauses.
    overrides_card_attribution: bool,
}

/// The effect queue. Created per-action, not persisted in game state.
#[derive(Debug, Default)]
pub struct EffectQueue {
    queue: VecDeque<QueueItem>,
    paused_source: Option<CardId>,
    paused_skill_id: Option<SkillId>,
    pub(super) paused_overrides_card_attribution: bool,
    deferred_mana_enhancement_colors: Vec<mk_types::enums::ManaColor>,
    movement_bonus_applied: bool,
}

impl EffectQueue {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            paused_source: None,
            paused_skill_id: None,
            paused_overrides_card_attribution: false,
            deferred_mana_enhancement_colors: Vec::new(),
            movement_bonus_applied: false,
        }
    }

    pub(super) fn set_movement_bonus_applied(&mut self, applied: bool) {
        self.movement_bonus_applied = applied;
    }

    pub(super) fn movement_bonus_applied(&self) -> bool {
        self.movement_bonus_applied
    }

    /// Push a single effect to the back of the queue.
    pub fn push(&mut self, effect: CardEffect, source_card_id: Option<CardId>) {
        self.queue.push_back(QueueItem {
            queued: QueuedEffect {
                effect,
                source_card_id,
            },
            source_skill_id: None,
            overrides_card_attribution: false,
        });
    }

    /// Push multiple effects to the back of the queue.
    pub fn push_all(
        &mut self,
        effects: impl IntoIterator<Item = CardEffect>,
        source_card_id: Option<CardId>,
    ) {
        for effect in effects {
            self.queue.push_back(QueueItem {
                queued: QueuedEffect {
                    effect,
                    source_card_id: source_card_id.clone(),
                },
                source_skill_id: None,
                overrides_card_attribution: false,
            });
        }
    }

    /// Push a continuation (previously saved remaining effects) to the back.
    pub fn push_continuation(&mut self, continuation: Vec<QueuedEffect>) {
        for entry in continuation {
            self.queue.push_back(QueueItem {
                queued: entry,
                source_skill_id: None,
                overrides_card_attribution: false,
            });
        }
    }

    /// Drain the queue, resolving effects until it's empty or a choice is needed.
    pub fn drain(&mut self, state: &mut GameState, player_idx: usize) -> DrainResult {
        self.drain_with_undo(state, player_idx, None)
    }

    /// Like [`Self::drain`], plus optional undo stack integration: drawing from the
    /// deed deck calls [`crate::undo::UndoStack::set_checkpoint`].
    pub fn drain_with_undo(
        &mut self,
        state: &mut GameState,
        player_idx: usize,
        undo: Option<&mut UndoStack>,
    ) -> DrainResult {
        self.drain_with_undo_internal(state, player_idx, undo, false)
    }

    /// Like [`Self::drain_with_undo`], but collects nested Mana Enhancement colors
    /// in `deferred_mana_enhancement_colors` instead of triggering them inline so
    /// an outer card-powering payment triggers Mana Enhancement first.
    pub(super) fn drain_with_undo_deferring_mana_enhancement(
        &mut self,
        state: &mut GameState,
        player_idx: usize,
        undo: Option<&mut UndoStack>,
    ) -> DrainResult {
        self.drain_with_undo_internal(state, player_idx, undo, true)
    }

    pub(super) fn take_deferred_mana_enhancement_colors(
        &mut self,
    ) -> Vec<mk_types::enums::ManaColor> {
        std::mem::take(&mut self.deferred_mana_enhancement_colors)
    }

    fn drain_with_undo_internal(
        &mut self,
        state: &mut GameState,
        player_idx: usize,
        undo: Option<&mut UndoStack>,
        defer_mana_enhancement: bool,
    ) -> DrainResult {
        let mut undo_holder = undo;
        self.paused_source = None;
        self.paused_skill_id = None;
        self.paused_overrides_card_attribution = false;
        self.deferred_mana_enhancement_colors.clear();
        while let Some(item) = self.queue.pop_front() {
            let queued = item.queued;
            let source = queued.source_card_id.clone();
            let skill_source = match &queued.effect {
                CardEffect::ResolveCircletBasicSkill { skill_id } => Some(skill_id.clone()),
                _ => item.source_skill_id,
            };
            let overrides_card_attribution = item.overrides_card_attribution;
            let had_mana_overload = state.players[player_idx].pending.mana_overload.is_some();
            match resolve::resolve_one(
                state,
                player_idx,
                &queued.effect,
                queued.source_card_id.as_ref(),
                &mut self.movement_bonus_applied,
                &mut undo_holder,
            ) {
                ResolveResult::Applied => continue,
                ResolveResult::AppliedWithManaSpent(color) => {
                    if defer_mana_enhancement {
                        self.deferred_mana_enhancement_colors.push(color);
                    } else {
                        crate::card_play::check_mana_enhancement_trigger(state, player_idx, color);
                    }
                    continue;
                }
                ResolveResult::Skipped => continue,
                result @ (ResolveResult::Decomposed(_)
                | ResolveResult::DecomposedWithManaSpent(_, _)) => {
                    let (sub_effects, spent_color) = match result {
                        ResolveResult::Decomposed(sub_effects) => (sub_effects, None),
                        ResolveResult::DecomposedWithManaSpent(sub_effects, color) => {
                            (sub_effects, Some(color))
                        }
                        _ => unreachable!("matched only Decomposed variants"),
                    };
                    if let Some(color) = spent_color {
                        if defer_mana_enhancement {
                            self.deferred_mana_enhancement_colors.push(color);
                        } else {
                            crate::card_play::check_mana_enhancement_trigger(
                                state, player_idx, color,
                            );
                        }
                    }
                    // Emit event when a Choice/PureMagic/ManaBolt auto-resolves to a single option.
                    if matches!(&queued.effect, CardEffect::Choice { .. } | CardEffect::PureMagic { .. } | CardEffect::ManaBolt { .. }) && sub_effects.len() == 1 {
                        use mk_types::events::GameEvent;
                        state.event_buffer.push(GameEvent::ChoiceResolved {
                            player_id: state.players[player_idx].id.clone(),
                            choice_index: 0,
                            card_id: crate::public_choice_event::public_card_source(state, source.as_ref()),
                            skill_id: crate::public_choice_event::public_skill_source(state, skill_source.as_ref()),
                            chosen_description: crate::public_choice_event::public_effect_description(&sub_effects[0]),
                        });
                    }
                    // Push sub-effects to FRONT of queue (they should resolve next).
                    for effect in sub_effects.into_iter().rev() {
                        self.queue.push_front(QueueItem {
                            queued: QueuedEffect {
                                effect,
                                source_card_id: source.clone(),
                            },
                            source_skill_id: skill_source.clone(),
                            overrides_card_attribution,
                        });
                    }
                }
                ResolveResult::DecomposedWithSource(sub_effects) => {
                    for queued in sub_effects.into_iter().rev() {
                        self.queue.push_front(QueueItem {
                            queued,
                            source_skill_id: None,
                            overrides_card_attribution: true,
                        });
                    }
                }
                ResolveResult::NeedsChoice(options) => {
                    // Remaining queue entries become the continuation.
                    self.paused_source = source;
                    self.paused_skill_id = skill_source;
                    self.paused_overrides_card_attribution = overrides_card_attribution;
                    let continuation: Vec<QueuedEffect> =
                        self.queue.drain(..).map(|entry| entry.queued).collect();
                    return DrainResult::NeedsChoice {
                        options,
                        continuation,
                        resolution: ChoiceResolution::Standard,
                    };
                }
                ResolveResult::NeedsChoiceWith(options, resolution) => {
                    self.paused_source = source;
                    self.paused_skill_id = skill_source;
                    self.paused_overrides_card_attribution = overrides_card_attribution;
                    let continuation: Vec<QueuedEffect> =
                        self.queue.drain(..).map(|entry| entry.queued).collect();
                    return DrainResult::NeedsChoice {
                        options,
                        continuation,
                        resolution,
                    };
                }
                ResolveResult::PendingSet => {
                    let continuation: Vec<ContinuationEntry> = self
                        .queue
                        .drain(..)
                        .map(|entry| ContinuationEntry {
                            effect: entry.queued.effect,
                            source_card_id: entry.queued.source_card_id,
                        })
                        .collect();
                    let pending = &mut state.players[player_idx].pending;
                    if had_mana_overload {
                        continuation::park_continuation_with_movement_bonus(
                            pending,
                            continuation,
                            self.movement_bonus_applied,
                        );
                    } else {
                        continuation::park_outer_continuation(
                            pending,
                            continuation,
                            self.movement_bonus_applied,
                        );
                    }
                    return DrainResult::PendingSet;
                }
                ResolveResult::NeedsSelectCombatEnemy { card_id, eligible_enemy_ids, template } => {
                    // Save remaining queue as continuation before setting pending.
                    let continuation: Vec<ContinuationEntry> = self
                        .queue
                        .drain(..)
                        .map(|entry| ContinuationEntry {
                            effect: entry.queued.effect,
                            source_card_id: entry.queued.source_card_id,
                        })
                        .collect();
                    state.players[player_idx].pending.active =
                        Some(ActivePending::SelectCombatEnemy {
                            unit_instance_id: None,
                            card_id,
                            unit_mana_cost: None,
                            eligible_enemy_ids,
                            template,
                            continuation,
                        });
                    return DrainResult::PendingSet;
                }
            }
        }
        if state.players[player_idx].pending.active.is_none() {
            state.players[player_idx]
                .flags
                .remove(PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
        }
        DrainResult::Complete
    }

    /// Returns true if the queue has no pending effects.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}
