//! Book of Wisdom's artifact effect and saved selection workflow.
//! The existing pending types, option ordering, and action boundaries remain unchanged.

use super::{eligible_colored_hand_cards, ColoredHandCardScope, ResolveChoiceError, ResolveResult};
use crate::mana;
use crate::undo::UndoStack;
use mk_data::cards::CARD_BOOK_OF_WISDOM;
use mk_types::enums::BasicManaColor;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, EffectMode, PendingBookOfWisdom};
use mk_types::state::GameState;

pub(super) fn apply_book_of_wisdom(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    use mk_types::pending::{BookOfWisdomPhase, PendingBookOfWisdom};

    // Find eligible hand cards: non-wound, non-self action cards with a color
    let eligible = eligible_colored_hand_cards(
        &state.players[player_idx].hand,
        Some(CARD_BOOK_OF_WISDOM),
        None,
        ColoredHandCardScope::ActionCards,
    );

    if eligible.is_empty() {
        return ResolveResult::Skipped;
    }

    // Set pending for card selection
    let source_card = source_card_id
        .cloned()
        .or_else(|| state.players[player_idx].play_area.last().cloned())
        .unwrap_or_else(|| CardId::from(CARD_BOOK_OF_WISDOM));
    state.players[player_idx].pending.active =
        Some(ActivePending::BookOfWisdom(PendingBookOfWisdom {
            source_card_id: source_card,
            mode,
            phase: BookOfWisdomPhase::SelectCard,
            thrown_card_color: None,
            available_offer_cards: arrayvec::ArrayVec::new(),
        }));
    ResolveResult::PendingSet
}

pub(crate) fn apply_resolve_book_of_wisdom(
    state: &mut GameState,
    player_idx: usize,
    selection_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<(), ResolveChoiceError> {
    use mk_types::pending::{ActivePending, BookOfWisdomPhase, PendingBookOfWisdom};

    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::BookOfWisdom(b)) => b,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ResolveChoiceError::InternalError(
                "ResolveBookOfWisdom: no active BookOfWisdom pending".to_string(),
            ));
        }
    };

    match pending.phase {
        BookOfWisdomPhase::SelectCard => {
            let Some((removed_card, card_color)) = super::select_colored_hand_card(
                &mut state.players[player_idx],
                selection_index,
                CARD_BOOK_OF_WISDOM,
                super::ColoredHandCardScope::ActionCards,
                super::HandCardDestination::Removed,
            ) else {
                state.players[player_idx].pending.active =
                    Some(ActivePending::BookOfWisdom(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveBookOfWisdom: hand index is not an eligible card".to_string(),
                ));
            };
            let card_colors = mk_data::cards::action_card_colors(removed_card.as_str());
            let is_dual_color = card_colors.len() > 1;

            // Basic mode: deduplicated union of matching-color AAs from offer
            // Powered mode: deduplicated union of matching-color spells from offer
            let mut available: arrayvec::ArrayVec<CardId, { mk_types::pending::MAX_OFFER_CARDS }> =
                arrayvec::ArrayVec::new();
            let offer = match pending.mode {
                EffectMode::Basic => &state.offers.advanced_actions,
                EffectMode::Powered => &state.offers.spells,
            };
            for (_, offer_card_id) in
                super::utils::offer_entries_matching_any_color(offer, &card_colors)
            {
                if available.try_push(offer_card_id).is_err() {
                    break;
                }
            }

            if available.is_empty() {
                // Single-color powered still grants its crystal (#1754).
                // Dual-color powered with 0 matching spells grants no crystal (#1780).
                if pending.mode == EffectMode::Powered && !is_dual_color {
                    mana::gain_crystal(&mut state.players[player_idx], card_color);
                }
                Ok(())
            } else if available.len() == 1 {
                // Auto-select the only option; for dual-color powered, grant the chosen spell's color.
                let selected_id = available[0].clone();
                let crystal_color = if pending.mode == EffectMode::Powered && is_dual_color {
                    mk_data::cards::get_spell_color(selected_id.as_str()).unwrap_or(card_color)
                } else {
                    card_color
                };
                resolve_book_of_wisdom_selection(
                    state,
                    player_idx,
                    pending.mode,
                    crystal_color,
                    &selected_id,
                    undo_stack,
                );
                Ok(())
            } else {
                // For dual-color cards, leave thrown_card_color None so SelectFromOffer derives
                // the granted crystal color from the chosen spell's single color (#1754 / #1780).
                let thrown_card_color = (!is_dual_color).then_some(card_color);
                state.players[player_idx].pending.active =
                    Some(ActivePending::BookOfWisdom(PendingBookOfWisdom {
                        phase: BookOfWisdomPhase::SelectFromOffer,
                        thrown_card_color,
                        available_offer_cards: available,
                        ..pending
                    }));
                Ok(())
            }
        }
        BookOfWisdomPhase::SelectFromOffer => {
            if selection_index >= pending.available_offer_cards.len() {
                state.players[player_idx].pending.active =
                    Some(ActivePending::BookOfWisdom(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveBookOfWisdom: offer selection index out of range".to_string(),
                ));
            }

            let selected_id = pending.available_offer_cards[selection_index].clone();
            let Some(thrown_card_color) = pending.thrown_card_color.or_else(|| match pending.mode {
                EffectMode::Basic => mk_data::cards::get_card_color(selected_id.as_str()),
                EffectMode::Powered => mk_data::cards::get_spell_color(selected_id.as_str()),
            }) else {
                state.players[player_idx].pending.active =
                    Some(ActivePending::BookOfWisdom(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveBookOfWisdom: missing thrown card color".to_string(),
                ));
            };
            resolve_book_of_wisdom_selection(
                state,
                player_idx,
                pending.mode,
                thrown_card_color,
                &selected_id,
                undo_stack,
            );
            Ok(())
        }
    }
}

fn resolve_book_of_wisdom_selection(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    thrown_card_color: BasicManaColor,
    selected_id: &CardId,
    undo_stack: &mut UndoStack,
) {
    match mode {
        EffectMode::Basic => {
            // Remove AA from offer, add to player's hand
            if let Some(idx) = state
                .offers
                .advanced_actions
                .iter()
                .position(|id| id == selected_id)
            {
                state.offers.advanced_actions.remove(idx);
                if super::replenish_aa_offer(state) {
                    undo_stack.set_checkpoint();
                }
            }
            state.players[player_idx].hand.push(selected_id.clone());
        }
        EffectMode::Powered => {
            // Remove spell from offer, add to player's hand
            if let Some(idx) = state.offers.spells.iter().position(|id| id == selected_id) {
                state.offers.spells.remove(idx);
                if super::replenish_spell_offer(state) {
                    undo_stack.set_checkpoint();
                }
            }
            state.players[player_idx].hand.push(selected_id.clone());
            // Powered mode also grants a crystal of the thrown card's color
            mana::gain_crystal(&mut state.players[player_idx], thrown_card_color);
        }
    }
}

pub(crate) fn enumerate_book_of_wisdom_choices(
    bow: &PendingBookOfWisdom,
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    use mk_types::pending::BookOfWisdomPhase;
    let player = &state.players[player_idx];
    match bow.phase {
        BookOfWisdomPhase::SelectCard => {
            for (idx, _) in eligible_colored_hand_cards(
                &player.hand,
                Some(CARD_BOOK_OF_WISDOM),
                None,
                ColoredHandCardScope::ActionCards,
            ) {
                actions.push(LegalAction::ResolveBookOfWisdom {
                    selection_index: idx,
                });
            }
        }
        BookOfWisdomPhase::SelectFromOffer => {
            for i in 0..bow.available_offer_cards.len() {
                actions.push(LegalAction::ResolveBookOfWisdom { selection_index: i });
            }
        }
    }
}

pub(super) fn is_resolvable(state: &GameState, player_idx: usize) -> bool {
    !eligible_colored_hand_cards(
        &state.players[player_idx].hand,
        Some(CARD_BOOK_OF_WISDOM),
        None,
        ColoredHandCardScope::ActionCards,
    )
    .is_empty()
}
