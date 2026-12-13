//! DiscardForBonus card-local effect, resolution, and legal-action workflow.
//! Legacy pending state, discard counting semantics, and action boundaries remain unchanged.

use super::conditions::is_resolvable;
use super::utils::scale_effect;
use super::{QueuedEffect, ResolveChoiceError, ResolveResult};
use crate::legal_actions::cards::{is_pending_option_dominated, CombatPlayabilityContext};
use crate::undo::UndoStack;
use mk_data::cards::CARD_WOUND;
use mk_types::effect::CardEffect;
use mk_types::enums::DiscardForBonusFilter;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, PendingDiscardForBonus};
use mk_types::state::{GameState, PlayerFlags};

pub(super) fn apply_discard_for_bonus(
    state: &mut GameState,
    player_idx: usize,
    choice_options: &[CardEffect],
    bonus_per_card: u32,
    max_discards: u32,
    discard_filter: DiscardForBonusFilter,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    // Filter to resolvable options only
    let resolvable: Vec<CardEffect> = choice_options
        .iter()
        .filter(|opt| is_resolvable(state, player_idx, opt))
        .cloned()
        .collect();

    if resolvable.is_empty() {
        return ResolveResult::Skipped;
    }

    // Prefer the queued source; older callers may only have a card in play.
    let source_card_id = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned())
        .unwrap_or_else(|| CardId::from(super::UNKNOWN_SOURCE_CARD_ID));

    // Set ActivePending::DiscardForBonus directly
    let pending = PendingDiscardForBonus {
        source_card_id,
        choice_options: resolvable,
        bonus_per_card,
        max_discards,
        discard_filter,
    };
    state.players[player_idx].pending.active = Some(ActivePending::DiscardForBonus(pending));

    // Return PendingSet to pause the queue
    ResolveResult::PendingSet
}

/// Resolve a pending discard-for-bonus by picking a base effect and discard count.
///
/// The chosen base effect is scaled by `bonus_per_card * discard_count`, then
/// eligible cards are discarded from hand. The result is drained through the
/// effect queue.
pub fn resolve_discard_for_bonus(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    discard_count: usize,
) -> Result<(), ResolveChoiceError> {
    resolve_discard_for_bonus_with_undo(state, player_idx, choice_index, discard_count, None)?;
    super::continuation::resume_custom_pending(state, player_idx, None);
    Ok(())
}

pub(crate) fn resolve_discard_for_bonus_with_undo(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    discard_count: usize,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    // Extract the pending
    let pending = state.players[player_idx]
        .pending
        .active
        .take()
        .ok_or(ResolveChoiceError::NoPendingChoice)?;

    let dfb = match pending {
        ActivePending::DiscardForBonus(d) => d,
        other => {
            state.players[player_idx].pending.active = Some(other);
            return Err(ResolveChoiceError::NoPendingChoice);
        }
    };

    if choice_index >= dfb.choice_options.len() {
        state.players[player_idx].pending.active = Some(ActivePending::DiscardForBonus(dfb));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    let chosen_base = dfb.choice_options[choice_index].clone();
    let bonus = dfb.bonus_per_card * discard_count as u32;

    // Discard eligible cards from hand
    discard_eligible_cards(state, player_idx, discard_count, dfb.discard_filter);

    // Scale the chosen effect by the bonus
    let final_effect = if bonus > 0 {
        scale_effect(&chosen_base, bonus)
    } else {
        chosen_base
    };

    // Drain through the effect queue
    let source_card_id = Some(dfb.source_card_id);
    super::continuation::run_effect(
        state,
        player_idx,
        QueuedEffect {
            effect: final_effect,
            source_card_id: source_card_id.clone(),
        },
        Vec::new(),
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
        undo,
    );
    Ok(())
}

pub(crate) fn enumerate_discard_for_bonus_choices(
    dfb: &PendingDiscardForBonus,
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    // Count eligible cards for discard
    let player = &state.players[player_idx];
    let is_interacting = player.flags.contains(PlayerFlags::IS_INTERACTING);
    let combat_ctx = state
        .combat
        .as_ref()
        .map(|c| CombatPlayabilityContext::from_state(state, player_idx, c.phase));
    let eligible_count = count_eligible_for_discard(&player.hand, dfb.discard_filter);
    let actual_max = (dfb.max_discards as usize).min(eligible_count);
    let pre_filter_len = actions.len();

    // Enumerate: for each resolvable choice option × each discard count (0..=actual_max)
    for (ci, opt) in dfb.choice_options.iter().enumerate() {
        if !is_resolvable(state, player_idx, opt) {
            continue;
        }
        if is_pending_option_dominated(opt, is_interacting, combat_ctx.as_ref()) {
            continue;
        }
        for dc in 0..=actual_max {
            actions.push(LegalAction::ResolveDiscardForBonus {
                choice_index: ci,
                discard_count: dc,
            });
        }
    }

    // Safety: if ALL options were filtered, emit them all (don't deadlock).
    if !actions[pre_filter_len..]
        .iter()
        .any(|a| matches!(a, LegalAction::ResolveDiscardForBonus { .. }))
    {
        for (ci, opt) in dfb.choice_options.iter().enumerate() {
            if !is_resolvable(state, player_idx, opt) {
                continue;
            }
            for dc in 0..=actual_max {
                actions.push(LegalAction::ResolveDiscardForBonus {
                    choice_index: ci,
                    discard_count: dc,
                });
            }
        }
    }
}

fn discard_eligible_cards(
    state: &mut GameState,
    player_idx: usize,
    discard_count: usize,
    filter: DiscardForBonusFilter,
) {
    let player = &mut state.players[player_idx];
    let initial_hand_size = player.hand.len();
    let mut remaining = discard_count;

    match filter {
        DiscardForBonusFilter::WoundOnly => {
            // Discard wounds only
            let mut i = 0;
            while i < player.hand.len() && remaining > 0 {
                if player.hand[i].as_str() == CARD_WOUND {
                    let discarded = player.hand.remove(i);
                    player.discard.push(discarded);
                    remaining -= 1;
                } else {
                    i += 1;
                }
            }
        }
        DiscardForBonusFilter::AnyMaxOneWound => {
            // Discard any cards (up to 1 wound). Prefer non-wounds first.
            // First pass: discard non-wound cards
            let mut i = 0;
            while i < player.hand.len() && remaining > 0 {
                if player.hand[i].as_str() != CARD_WOUND {
                    let discarded = player.hand.remove(i);
                    player.discard.push(discarded);
                    remaining -= 1;
                } else {
                    i += 1;
                }
            }
            // Second pass: discard one wound if still needed
            if remaining > 0 {
                if let Some(wound_idx) = player
                    .hand
                    .iter()
                    .position(|c| c.as_str() == CARD_WOUND)
                {
                    let discarded = player.hand.remove(wound_idx);
                    player.discard.push(discarded);
                }
            }
        }
    }

    if player.hand.len() < initial_hand_size {
        player
            .flags
            .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
    }
}

fn count_eligible_for_discard(hand: &[CardId], filter: DiscardForBonusFilter) -> usize {
    match filter {
        DiscardForBonusFilter::WoundOnly => {
            hand.iter().filter(|c| c.as_str() == CARD_WOUND).count()
        }
        DiscardForBonusFilter::AnyMaxOneWound => hand.len(),
    }
}
