//! Decompose's card-local effect, resolution, and legal-action workflow.
//! Legacy pending state, selection indices, and action boundaries remain unchanged.

use super::card_queries::{eligible_action_hand_indices, is_action_card};
use super::{QueuedEffect, ResolveChoiceError, ResolveResult};
use crate::undo::UndoStack;
use mk_types::effect::CardEffect;
use mk_types::enums::ALL_BASIC_MANA_COLORS;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, EffectMode, PendingDecompose};
use mk_types::state::GameState;

/// Apply Decompose effect — set pending so player can select which card to decompose.
///
/// Finds eligible hand cards (BasicAction or AdvancedAction), presents as pending.
/// 0 eligible → skip. 1 eligible → auto-select (the player still sees pending).
/// N eligible → pending with all options.
pub(super) fn apply_decompose(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    let player = &state.players[player_idx];

    // Find eligible hand cards: BasicAction or AdvancedAction (not wounds, spells, artifacts)
    let has_eligible = !eligible_action_hand_indices(&player.hand).is_empty();

    if !has_eligible {
        return ResolveResult::Skipped;
    }

    // Prefer the queued source; older callers may only have a card in play.
    let source_card_id = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned())
        .unwrap_or_else(|| CardId::from(super::UNKNOWN_SOURCE_CARD_ID));

    // Set ActivePending::Decompose
    state.players[player_idx].pending.active = Some(ActivePending::Decompose(PendingDecompose {
        source_card_id,
        mode,
    }));

    ResolveResult::PendingSet
}

/// Resolve a pending decompose by picking which hand card to decompose.
///
/// The selected card is removed from hand to `removed_cards` (permanent removal).
/// Based on mode + card color:
/// - Basic: gain 2 crystals of matching color
/// - Powered: gain 1 crystal of each non-matching color
pub fn resolve_decompose(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
) -> Result<(), ResolveChoiceError> {
    resolve_decompose_with_undo(state, player_idx, hand_index, None)?;
    super::continuation::resume_custom_pending(state, player_idx, None);
    Ok(())
}

pub(crate) fn resolve_decompose_with_undo(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    // Extract the pending
    let pending = state.players[player_idx]
        .pending
        .active
        .take()
        .ok_or(ResolveChoiceError::NoPendingChoice)?;

    let decompose = match pending {
        ActivePending::Decompose(d) => d,
        other => {
            state.players[player_idx].pending.active = Some(other);
            return Err(ResolveChoiceError::NoPendingChoice);
        }
    };

    // Validate hand_index
    let player = &state.players[player_idx];
    if hand_index >= player.hand.len() {
        state.players[player_idx].pending.active = Some(ActivePending::Decompose(decompose));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    // Validate the card is an action card
    let card_id = &player.hand[hand_index];
    let card_def = mk_data::cards::get_card(card_id.as_str());
    let card_color = card_def.as_ref().and_then(|d| d.color.to_basic_mana_color());

    if !is_action_card(card_id) {
        state.players[player_idx].pending.active = Some(ActivePending::Decompose(decompose));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    // Remove card from hand to removed_cards (permanent removal)
    let removed_card = state.players[player_idx].hand.remove(hand_index);
    state.players[player_idx].removed_cards.push(removed_card);

    // Build crystal gain effects based on mode + color
    let mut effects: Vec<CardEffect> = Vec::new();
    if let Some(color) = card_color {
        match decompose.mode {
            EffectMode::Basic => {
                // Gain 2 crystals of matching color
                effects.push(CardEffect::GainCrystal { color: Some(color) });
                effects.push(CardEffect::GainCrystal { color: Some(color) });
            }
            EffectMode::Powered => {
                // Gain 1 crystal of each non-matching basic color
                for &c in &ALL_BASIC_MANA_COLORS {
                    if c != color {
                        effects.push(CardEffect::GainCrystal { color: Some(c) });
                    }
                }
            }
        }
    }

    // Drain the crystal effects through the queue
    if effects.is_empty() {
        return Ok(());
    }

    let source_card_id = Some(decompose.source_card_id);
    super::continuation::run_effects(
        state,
        player_idx,
        effects
            .into_iter()
            .map(|effect| QueuedEffect {
                effect,
                source_card_id: source_card_id.clone(),
            })
            .collect(),
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
        undo,
    );
    Ok(())
}

pub(crate) fn enumerate_decompose_choices(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    // Enumerate eligible hand cards (BasicAction or AdvancedAction)
    for idx in eligible_action_hand_indices(&state.players[player_idx].hand) {
        actions.push(LegalAction::ResolveDecompose { hand_index: idx });
    }
}
