//! Tome of All Spells' artifact effect and saved selection workflow.
//! Selected spells use the shared queue runtime so their choices can pause and resume.

use super::{eligible_colored_hand_cards, ColoredHandCardScope, ResolveChoiceError, ResolveResult};
use crate::undo::UndoStack;
use mk_data::cards::{CardDefinition, CARD_SPACE_BENDING, CARD_TOME_OF_ALL_SPELLS};
use mk_types::enums::BasicManaColor;
use mk_types::ids::CardId;
use mk_types::legal_action::LegalAction;
use mk_types::pending::{ActivePending, EffectMode, PendingTomeOfAllSpells};
use mk_types::state::GameState;

fn eligible_discard_cards(hand: &[CardId]) -> Vec<(usize, BasicManaColor)> {
    eligible_colored_hand_cards(
        hand,
        CARD_TOME_OF_ALL_SPELLS,
        ColoredHandCardScope::ActionCards,
    )
}

/// Matching-color offer spells allowed for Tome of All Spells in `mode`.
fn eligible_offer_spells_for_color(
    state: &GameState,
    player_idx: usize,
    mode: EffectMode,
    card_color: BasicManaColor,
) -> Vec<CardId> {
    super::utils::colored_card_offer_entries(
        &state.offers.spells,
        mk_data::cards::get_spell_color,
    )
    .into_iter()
    .filter(|(_, card_id, color)| {
        *color == card_color && is_tome_offer_spell_allowed(state, player_idx, mode, card_id)
    })
    .map(|(_, card_id, _)| card_id)
    .collect()
}

pub(super) fn apply_tome_of_all_spells(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    use mk_types::pending::{PendingTomeOfAllSpells, TomeOfAllSpellsPhase};

    // Eligible: any colored (non-wound, non-self) card in hand
    let has_eligible = !eligible_discard_cards(&state.players[player_idx].hand).is_empty();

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
            // Discard the selected card from hand, determine its color
            let Some((_, card_color)) = super::select_colored_hand_card(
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

            // Find matching-color spells in offer (excluding blocked Time Bending casts)
            let available_spells =
                eligible_offer_spells_for_color(state, player_idx, pending.mode, card_color);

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

            // Look up the spell and resolve its effect through the queue
            let spell_def = mk_data::cards::get_spell_card(spell_id.as_str());
            if let Some(def) = spell_def {
                let effect = match pending.mode {
                    mk_types::pending::EffectMode::Basic => def.basic_effect.clone(),
                    mk_types::pending::EffectMode::Powered => def.powered_effect.clone(),
                };
                // Resolve the spell's effect through the effect queue
                // The spell stays in the offer (not consumed)
                super::continuation::run_effect(
                    state,
                    player_idx,
                    super::QueuedEffect { effect, source_card_id: Some(spell_id.clone()) },
                    Vec::new(),
                    super::continuation::PendingChoiceAttribution::card(spell_id.clone()),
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
    let player = &state.players[player_idx];
    match tome.phase {
        TomeOfAllSpellsPhase::SelectCard => {
            for (idx, _) in eligible_discard_cards(&player.hand) {
                actions.push(LegalAction::ResolveTomeOfAllSpells {
                    selection_index: idx,
                });
            }
        }
        TomeOfAllSpellsPhase::SelectSpell => {
            for i in 0..tome.available_spells.len() {
                actions.push(LegalAction::ResolveTomeOfAllSpells { selection_index: i });
            }
        }
    }
}

fn is_tome_offer_spell_allowed(
    state: &GameState,
    player_idx: usize,
    mode: EffectMode,
    spell_id: &CardId,
) -> bool {
    !(mode == EffectMode::Powered
        && spell_id.as_str() == CARD_SPACE_BENDING
        && crate::cooperative_assault::is_time_bending_blocked(state, player_idx))
}

pub(super) fn is_resolvable(state: &GameState, player_idx: usize, mode: EffectMode) -> bool {
    state
        .offers
        .spells
        .iter()
        .any(|spell_id| is_tome_offer_spell_allowed(state, player_idx, mode, spell_id))
        && !eligible_discard_cards(&state.players[player_idx].hand).is_empty()
}

/// Whether Tome of All Spells in `mode` has an eligible hand discard whose
/// color matches an allowed offer spell satisfying `predicate`.
pub(super) fn can_cast_matching_offer_spell(
    state: &GameState,
    player_idx: usize,
    mode: EffectMode,
    mut predicate: impl FnMut(&CardDefinition) -> bool,
) -> bool {
    eligible_discard_cards(&state.players[player_idx].hand)
        .into_iter()
        .any(|(_, card_color)| {
            eligible_offer_spells_for_color(state, player_idx, mode, card_color)
                .into_iter()
                .any(|spell_id| {
                    mk_data::cards::get_spell_card(spell_id.as_str())
                        .is_some_and(|spell_def| predicate(&spell_def))
                })
        })
}
