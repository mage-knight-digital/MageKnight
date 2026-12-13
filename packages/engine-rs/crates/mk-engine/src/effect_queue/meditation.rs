//! Meditation's card-local effect, resolution, and legal-action workflow.
//! Legacy pending state, selection indices, and exact error messages remain unchanged.

use super::{ResolveChoiceError, ResolveResult};
use crate::undo::UndoStack;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, EffectMode, MeditationPhase, PendingMeditation};
use mk_types::state::{GameState, PlayerState};

/// Resolve the discard pile indices corresponding to `med.selected_card_ids`.
///
/// Uses `med.selected_discard_indices` when populated and valid; falls back to
/// matching `med.selected_card_ids` against `player.discard` for legacy states.
fn resolve_meditation_discard_indices(player: &PlayerState, med: &PendingMeditation) -> Vec<usize> {
    if med.selected_discard_indices.len() == med.selected_card_ids.len() {
        let valid = med.selected_discard_indices.iter().enumerate().all(|(k, &idx)| {
            player.discard.get(idx) == med.selected_card_ids.get(k)
                && !med.selected_discard_indices[..k].contains(&idx)
        });
        if valid {
            return med.selected_discard_indices.clone();
        }
    }
    let mut indices = Vec::with_capacity(med.selected_card_ids.len());
    for card_id in &med.selected_card_ids {
        if let Some((idx, _)) = player
            .discard
            .iter()
            .enumerate()
            .find(|(i, c)| *c == card_id && !indices.contains(i))
        {
            indices.push(idx);
        }
    }
    indices
}

/// Meditation: set pending meditation state.
pub(super) fn apply_meditation(
    state: &mut GameState,
    player_idx: usize,
    powered: bool,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let player = &mut state.players[player_idx];
    if player.discard.is_empty() {
        // Compendium S4: playable with an empty discard pile; still grants +2 hand limit.
        player.meditation_hand_limit_bonus =
            player.meditation_hand_limit_bonus.saturating_add(2);
        return ResolveResult::Applied;
    }

    let version = if powered {
        EffectMode::Powered
    } else {
        EffectMode::Basic
    };

    if powered {
        // Powered (Trance): player chooses min(2, discard_len) cards from discard.
        if player.discard.len() <= 2 {
            let selected_card_ids = player.discard.clone();
            let selected_discard_indices = (0..player.discard.len()).collect();
            player.pending.active = Some(ActivePending::Meditation(PendingMeditation {
                version,
                phase: MeditationPhase::PlaceCards,
                selected_card_ids,
                selected_discard_indices,
            }));
        } else {
            player.pending.active = Some(ActivePending::Meditation(PendingMeditation {
                version,
                phase: MeditationPhase::SelectCards,
                selected_card_ids: Vec::new(),
                selected_discard_indices: Vec::new(),
            }));
        }
    } else if player.discard.len() <= 2 {
        // Basic with 1 or 2 discards: all cards are picked deterministically (no RNG).
        let selected_card_ids = player.discard.clone();
        let selected_discard_indices = (0..player.discard.len()).collect();
        player.pending.active = Some(ActivePending::Meditation(PendingMeditation {
            version,
            phase: MeditationPhase::PlaceCards,
            selected_card_ids,
            selected_discard_indices,
        }));
    } else {
        // Basic with >2 discards: randomly pick 2 distinct cards from discard.
        let mut selected = Vec::with_capacity(2);
        for _ in 0..2 {
            let remaining = player.discard.len() - selected.len();
            if remaining == 0 {
                break;
            }
            let idx = match state.rng.random_index(remaining) {
                Some(i) => i,
                None => break,
            };
            let mut count = 0;
            for (i, _card_id) in player.discard.iter().enumerate() {
                if !selected.contains(&i) {
                    if count == idx {
                        selected.push(i);
                        break;
                    }
                    count += 1;
                }
            }
        }

        if !selected.is_empty() {
            if let Some(stack) = undo.as_mut() {
                stack.set_checkpoint();
            }
        }

        let player = &mut state.players[player_idx];
        let selected_card_ids: Vec<CardId> = selected
            .iter()
            .map(|&i| player.discard[i].clone())
            .collect();

        player.pending.active = Some(ActivePending::Meditation(PendingMeditation {
            version,
            phase: MeditationPhase::PlaceCards,
            selected_card_ids,
            selected_discard_indices: selected,
        }));
    }

    ResolveResult::PendingSet
}

pub(crate) fn apply_resolve_meditation(
    state: &mut GameState,
    player_idx: usize,
    selection_index: usize,
    place_on_top: Option<bool>,
) -> Result<(), ResolveChoiceError> {
    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::Meditation(m)) => m,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ResolveChoiceError::InternalError(
                "ResolveMeditation: no active Meditation pending".to_string(),
            ));
        }
    };

    match pending.phase {
        MeditationPhase::SelectCards => {
            if place_on_top.is_some() {
                state.players[player_idx].pending.active =
                    Some(ActivePending::Meditation(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveMeditation: place_on_top must be None during SelectCards".to_string(),
                ));
            }
            let player = &state.players[player_idx];
            if selection_index >= player.discard.len() {
                state.players[player_idx].pending.active =
                    Some(ActivePending::Meditation(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveMeditation: discard index out of range".to_string(),
                ));
            }
            let mut selected_indices = resolve_meditation_discard_indices(player, &pending);
            if selected_indices.contains(&selection_index) {
                state.players[player_idx].pending.active =
                    Some(ActivePending::Meditation(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveMeditation: discard index already selected".to_string(),
                ));
            }
            let card_id = player.discard[selection_index].clone();
            let mut new_pending = pending;
            selected_indices.push(selection_index);
            new_pending.selected_discard_indices = selected_indices;
            new_pending.selected_card_ids.push(card_id);

            let target_selections = 2.min(player.discard.len());
            if new_pending.selected_card_ids.len() >= target_selections {
                new_pending.phase = MeditationPhase::PlaceCards;
            }
            state.players[player_idx].pending.active =
                Some(ActivePending::Meditation(new_pending));
        }
        MeditationPhase::PlaceCards => {
            let Some(on_top) = place_on_top else {
                state.players[player_idx].pending.active =
                    Some(ActivePending::Meditation(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveMeditation: place_on_top required during PlaceCards".to_string(),
                ));
            };
            if selection_index >= pending.selected_card_ids.len() {
                state.players[player_idx].pending.active =
                    Some(ActivePending::Meditation(pending));
                return Err(ResolveChoiceError::InternalError(
                    "ResolveMeditation: placement selection_index out of range".to_string(),
                ));
            }

            let mut discard_indices =
                resolve_meditation_discard_indices(&state.players[player_idx], &pending);
            let mut new_pending = pending;
            let first = new_pending.selected_card_ids.remove(selection_index);
            let mut ordered = Vec::with_capacity(1 + new_pending.selected_card_ids.len());
            ordered.push(first);
            ordered.append(&mut new_pending.selected_card_ids);

            // Remove selected cards from discard.
            let player = &mut state.players[player_idx];
            if discard_indices.len() == ordered.len() {
                discard_indices.sort_unstable_by(|a, b| b.cmp(a));
                for idx in discard_indices {
                    player.discard.remove(idx);
                }
            } else {
                for card_id in &ordered {
                    if let Some(pos) = player.discard.iter().position(|c| c == card_id) {
                        player.discard.remove(pos);
                    }
                }
            }

            // Place all selected cards together on top or bottom of deck.
            // `ordered[0]` is placed closer to the top (drawn first among placed cards).
            if on_top {
                for card_id in ordered.into_iter().rev() {
                    player.put_on_deck_top(card_id);
                }
            } else {
                for card_id in ordered {
                    player.put_on_deck_bottom(card_id);
                }
            }

            player.meditation_hand_limit_bonus =
                player.meditation_hand_limit_bonus.saturating_add(2);
        }
    }

    Ok(())
}

pub(crate) fn apply_meditation_done_selecting(
    state: &mut GameState,
    player_idx: usize,
) -> Result<(), ResolveChoiceError> {
    let pending = match state.players[player_idx].pending.active.take() {
        Some(ActivePending::Meditation(m)) => m,
        other => {
            state.players[player_idx].pending.active = other;
            return Err(ResolveChoiceError::InternalError(
                "MeditationDoneSelecting: no active Meditation pending".to_string(),
            ));
        }
    };

    let target_selections = 2.min(state.players[player_idx].discard.len());
    if pending.phase != MeditationPhase::SelectCards
        || pending.selected_card_ids.len() < target_selections
    {
        state.players[player_idx].pending.active = Some(ActivePending::Meditation(pending));
        return Err(ResolveChoiceError::InternalError(
            "MeditationDoneSelecting: selection is not complete".to_string(),
        ));
    }

    // Transition to PlaceCards phase
    let mut new_pending = pending;
    new_pending.phase = MeditationPhase::PlaceCards;
    state.players[player_idx].pending.active = Some(ActivePending::Meditation(new_pending));

    Ok(())
}

pub(crate) fn enumerate_meditation_choices(
    med: &PendingMeditation,
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    match med.phase {
        MeditationPhase::SelectCards => {
            // Powered (Trance): choose min(2, discard_len) cards from discard (including wounds).
            let target_selections = 2.min(player.discard.len());
            if med.selected_card_ids.len() < target_selections {
                let selected_indices = resolve_meditation_discard_indices(player, med);
                for i in 0..player.discard.len() {
                    if !selected_indices.contains(&i) {
                        actions.push(LegalAction::ResolveMeditation {
                            selection_index: i,
                            place_on_top: None,
                        });
                    }
                }
            } else if !med.selected_card_ids.is_empty() {
                // Recovery path for legacy 3-card saves restored in SelectCards with >= 2 selections.
                actions.push(LegalAction::MeditationDoneSelecting);
            }
        }
        MeditationPhase::PlaceCards => {
            // Place all selected cards together on top or bottom of deck, choosing order.
            if !med.selected_card_ids.is_empty() {
                let order_count = if med.selected_card_ids.len() == 2
                    && med.selected_card_ids[0] != med.selected_card_ids[1]
                {
                    2
                } else {
                    1
                };
                for idx in 0..order_count {
                    actions.push(LegalAction::ResolveMeditation {
                        selection_index: idx,
                        place_on_top: Some(true),
                    });
                }
                for idx in 0..order_count {
                    actions.push(LegalAction::ResolveMeditation {
                        selection_index: idx,
                        place_on_top: Some(false),
                    });
                }
            }
        }
    }
}
