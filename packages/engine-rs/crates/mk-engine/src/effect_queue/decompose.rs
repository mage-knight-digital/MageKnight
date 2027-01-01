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
    if !is_action_card(card_id) {
        state.players[player_idx].pending.active = Some(ActivePending::Decompose(decompose));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    let card_colors = mk_data::cards::action_card_colors(card_id.as_str());

    // Remove card from hand to removed_cards (permanent removal)
    let removed_card = state.players[player_idx].hand.remove(hand_index);
    state.players[player_idx].removed_cards.push(removed_card);

    let crystal_effects_for_color = |color| match decompose.mode {
        EffectMode::Basic => vec![
            CardEffect::GainCrystal { color: Some(color) },
            CardEffect::GainCrystal { color: Some(color) },
        ],
        EffectMode::Powered => ALL_BASIC_MANA_COLORS
            .into_iter()
            .filter(|&c| c != color)
            .map(|c| CardEffect::GainCrystal { color: Some(c) })
            .collect(),
    };

    // Build crystal gain effects based on mode + color (2-option Choice for dual-color AAs)
    let effects: Vec<CardEffect> = match card_colors.as_slice() {
        [] => Vec::new(),
        [only] => crystal_effects_for_color(*only),
        multi => vec![CardEffect::Choice {
            options: multi
                .iter()
                .map(|&color| CardEffect::Compound {
                    effects: crystal_effects_for_color(color),
                })
                .collect(),
        }],
    };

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
