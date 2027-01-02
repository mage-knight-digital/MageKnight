//! Tome of All Spells' artifact effect and saved selection workflow.
//! Selected spells use the shared queue runtime so their choices can pause and resume.

use super::{ColoredHandCardScope, ResolveChoiceError, ResolveResult};
use crate::undo::UndoStack;
use mk_data::cards::{CARD_SPACE_BENDING, CARD_TOME_OF_ALL_SPELLS};
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, EffectMode, PendingTomeOfAllSpells};
use mk_types::state::GameState;

fn eligible_discard_indices(state: &GameState, player_idx: usize, mode: EffectMode) -> Vec<usize> {
    super::utils::hand_indices_matching_offer_spells(
        state,
        player_idx,
        ColoredHandCardScope::ActionCards,
        Some(CARD_TOME_OF_ALL_SPELLS),
        None,
        |_, spell_def| {
            super::magic_talent::is_offer_spell_mode_allowed(state, player_idx, spell_def, mode)
        },
    )
}

pub(super) fn apply_tome_of_all_spells(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    use mk_types::pending::{PendingTomeOfAllSpells, TomeOfAllSpellsPhase};

    // Eligible: non-self action card matching at least one allowed spell in the offer
    let has_eligible = !eligible_discard_indices(state, player_idx, mode).is_empty();

    if !has_eligible {
        return ResolveResult::Skipped;
    }

    let source_card = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned())
        .unwrap_or_else(|| CardId::from(CARD_TOME_OF_ALL_SPELLS));

    state.players[player_idx].pending.active =
        Some(ActivePending::TomeOfAllSpells(PendingTomeOfAllSpells {
            source_card_id: source_card,
            mode,
            phase: TomeOfAllSpellsPhase::SelectCard,
            discarded_color: None,
            available_spells: Vec::new(),
        }));
    ResolveResult::PendingSet
}

pub(crate) fn apply_resolve_tome_of_all_spells(
    state: &mut GameState,
    player_idx: usize,
    selection_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<(), ResolveChoiceError> {
    use mk_types::pending::{ActivePending, TomeOfAllSpellsPhase};

    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::TomeOfAllSpells(t)) => t,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ResolveChoiceError::InternalError(
                "ResolveTomeOfAllSpells: no active TomeOfAllSpells pending".to_string(),
            ));
        }
    };

    match pending.phase {
        TomeOfAllSpellsPhase::SelectCard => {
            // Validate pre-discard eligibility before mutating hand/discard
            if !eligible_discard_indices(state, player_idx, pending.mode).contains(&selection_index)
            {
                state.players[player_idx].pending.active =
                    Some(ActivePending::TomeOfAllSpells(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveTomeOfAllSpells: hand index is not an eligible card".to_string(),
                ));
            }
            // Discard the selected card from hand, determine all its colors
            let Some((discarded_card, card_color)) = super::select_colored_hand_card(
                &mut state.players[player_idx],
                selection_index,
                CARD_TOME_OF_ALL_SPELLS,
                super::ColoredHandCardScope::ActionCards,
                super::HandCardDestination::Discard,
            ) else {
                state.players[player_idx].pending.active =
                    Some(ActivePending::TomeOfAllSpells(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveTomeOfAllSpells: hand index is not an eligible card".to_string(),
                ));
            };
            let card_colors = mk_data::cards::action_card_colors(discarded_card.as_str());

            // Find matching-color spells in offer allowed in the current phase/context
            let available_spells: Vec<CardId> = super::utils::colored_card_offer_entries(
                &state.offers.spells,
                mk_data::cards::get_spell_color,
            )
            .into_iter()
            .filter(|(_, card_id, color)| {
                card_colors.contains(color)
                    && is_tome_offer_spell_allowed(state, player_idx, pending.mode, card_id)
            })
            .map(|(_, card_id, _)| card_id)
            .collect();

            if available_spells.is_empty() {
                // No matching spells — resolve without offer phase
                return Ok(());
            }

            // Transition to SelectSpell phase
            state.players[player_idx].pending.active = Some(ActivePending::TomeOfAllSpells(
                mk_types::pending::PendingTomeOfAllSpells {
                    source_card_id: pending.source_card_id,
                    mode: pending.mode,
                    phase: TomeOfAllSpellsPhase::SelectSpell,
                    discarded_color: Some(card_color),
                    available_spells,
                },
            ));
            Ok(())
        }
        TomeOfAllSpellsPhase::SelectSpell => {
            // Player selected a spell from the available list
            if selection_index >= pending.available_spells.len() {
                state.players[player_idx].pending.active = Some(ActivePending::TomeOfAllSpells(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveTomeOfAllSpells: spell selection_index out of range".to_string(),
                ));
            }
            let spell_id = &pending.available_spells[selection_index];
            if !is_tome_offer_spell_allowed(state, player_idx, pending.mode, spell_id) {
                state.players[player_idx].pending.active = Some(ActivePending::TomeOfAllSpells(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveTomeOfAllSpells: spell is not allowed in current phase".to_string(),
                ));
            }

            // Look up the spell and resolve its effect through the queue
            let spell_def = mk_data::cards::get_spell_card(spell_id.as_str());
            if let Some(def) = spell_def {
                let movement_bonus_applied =
                    std::mem::take(&mut state.players[player_idx].pending.movement_bonus_applied);
                let effect = crate::card_payment::card_mode_effect(&def, pending.mode).clone();
                // Resolve the spell's effect through the effect queue
                // The spell stays in the offer (not consumed)
                let modifier_source_card_id = if pending.mode == EffectMode::Powered
                    && spell_id.as_str() == CARD_SPACE_BENDING
                {
                    pending.source_card_id
                } else {
                    spell_id.clone()
                };
                super::continuation::run_effect(
                    state,
                    player_idx,
                    super::QueuedEffect {
                        effect,
                        source_card_id: Some(modifier_source_card_id),
                    },
                    Vec::new(),
                    super::continuation::PendingChoiceAttribution::card(spell_id.clone())
                        .with_movement_bonus_applied(movement_bonus_applied),
                    Some(undo_stack),
                );
            }

            Ok(())
        }
    }
}

pub(crate) fn enumerate_tome_choices(
    tome: &PendingTomeOfAllSpells,
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    use mk_types::pending::TomeOfAllSpellsPhase;
    match tome.phase {
        TomeOfAllSpellsPhase::SelectCard => {
            for idx in eligible_discard_indices(state, player_idx, tome.mode) {
                actions.push(LegalAction::ResolveTomeOfAllSpells {
                    selection_index: idx,
                });
            }
        }
        TomeOfAllSpellsPhase::SelectSpell => {
            for (i, spell_id) in tome.available_spells.iter().enumerate() {
                if is_tome_offer_spell_allowed(state, player_idx, tome.mode, spell_id) {
                    actions.push(LegalAction::ResolveTomeOfAllSpells { selection_index: i });
                }
            }
        }
    }
}

pub(super) fn is_tome_offer_spell_allowed(
    state: &GameState,
    player_idx: usize,
    mode: EffectMode,
    spell_id: &CardId,
) -> bool {
    let Some(spell_def) = mk_data::cards::get_spell_card(spell_id.as_str()) else {
        return false;
    };
    super::magic_talent::is_offer_spell_mode_allowed(state, player_idx, &spell_def, mode)
}

pub(super) fn is_resolvable(state: &GameState, player_idx: usize, mode: EffectMode) -> bool {
    !eligible_discard_indices(state, player_idx, mode).is_empty()
}
