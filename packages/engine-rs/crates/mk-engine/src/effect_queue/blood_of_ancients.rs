//! Blood of Ancients' wound, mana and advanced-action choice workflow.
//!
//! The legacy pending representations, choice order, source attribution and
//! automatic-selection behavior are compatibility boundaries.
use super::choice_resolution::ResolveChoiceError;
use super::utils::{colored_card_offer_entries, replenish_aa_offer};
use super::{QueuedEffect, ResolveResult};
use crate::undo::UndoStack;
use mk_data::cards::CARD_WOUND;
use mk_types::effect::CardEffect;
use mk_types::enums::{BasicManaColor, ManaColor, ALL_BASIC_MANA_COLORS};
use mk_types::legal_action::ManaSourceInfo;
use mk_types::ids::CardId;
use mk_types::pending::{ActivePending, ChoiceResolution, ContinuationEntry, PendingChoice};
use mk_types::state::GameState;

/// Every (payment source, AA color) the basic effect can use: each distinct way to pay
/// a basic color that has a matching card in the Advanced Action offer. Tokens,
/// crystals and usable Source dice all pay, and Gold stands in for a basic color
/// when allowed (Mana A10/S4/S12).
fn basic_mana_options(
    state: &GameState,
    player_idx: usize,
) -> Vec<(ManaSourceInfo, BasicManaColor)> {
    let offer_colors = advanced_action_offer_colors(state);
    let immediate_only = state.players[player_idx].has_immediate_spend_mana();
    let mut options = Vec::new();
    for color in ALL_BASIC_MANA_COLORS {
        if !offer_colors.contains(&color) {
            continue;
        }
        if immediate_only
            && !crate::mana::can_pay_color_using_immediate_mana(
                state,
                player_idx,
                ManaColor::from(color),
            )
        {
            continue;
        }
        for source in crate::mana::mana_payment_options(state, player_idx, ManaColor::from(color)) {
            if immediate_only
                && !matches!(
                    source,
                    crate::mana::ManaPaymentSource::Token { index, .. }
                        if state.players[player_idx]
                            .pure_mana
                            .get(index)
                            .is_some_and(mk_types::state::ManaToken::is_immediate_spend)
                )
            {
                continue;
            }
            let entry = (source.to_source_info(), color);
            if !options.contains(&entry) {
                options.push(entry);
            }
        }
    }
    options
}

fn advanced_action_offer_colors(state: &GameState) -> Vec<BasicManaColor> {
    colored_card_offer_entries(
        &state.offers.advanced_actions,
        mk_data::cards::get_card_color,
    )
    .into_iter()
    .map(|(_, _, color)| color)
    .collect()
}

/// The basic effect needs a payable mana whose color matches an offered Advanced Action.
pub(super) fn is_basic_resolvable(state: &GameState, player_idx: usize) -> bool {
    advanced_action_offer_colors(state).into_iter().any(|color| {
        crate::mana::can_afford_for_current_mode(state, player_idx, ManaColor::from(color))
    })
}

/// Pay `source` as one mana of `color`, validating it is still spendable.
fn pay_basic_mana(
    state: &mut GameState,
    player_idx: usize,
    source: &ManaSourceInfo,
    color: BasicManaColor,
) -> bool {
    crate::mana::validate_mana_sources_for_costs(
        state,
        player_idx,
        &[ManaColor::from(color)],
        std::slice::from_ref(source),
    )
    .and_then(|plan| {
        crate::mana::consume_mana_payment_plan_for_costs(
            state,
            player_idx,
            &plan,
            &[ManaColor::from(color)],
        )
    })
    .is_ok()
}

pub(super) fn apply_blood_of_ancients_basic(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    // Take wound to hand
    super::add_wounds_to_hand(&mut state.players[player_idx], 1);
    state.players[player_idx].wounds_received_this_turn.hand += 1;
    super::record_non_enemy_combat_hand_wound(state, player_idx);
    super::advanced_actions::process_rush_of_adrenaline_on_wound(
        state,
        player_idx,
        1,
        undo.as_deref_mut(),
    );

    let advanced_action_entries = colored_card_offer_entries(
        &state.offers.advanced_actions,
        mk_data::cards::get_card_color,
    );
    let mana_options = basic_mana_options(state, player_idx);

    if mana_options.is_empty() {
        return ResolveResult::Applied; // Wound taken but no AAs available
    }

    if mana_options.len() == 1 {
        // Auto-select the single mana option
        let (ref mana_source, aa_color) = mana_options[0];
        if !pay_basic_mana(state, player_idx, mana_source, aa_color) {
            return ResolveResult::Applied;
        }
        // Find matching AAs
        let matching: Vec<(usize, CardId)> = advanced_action_entries
            .iter()
            .filter(|(_, _, offer_color)| *offer_color == aa_color)
            .map(|(offer_index, card_id, _)| (*offer_index, card_id.clone()))
            .collect();
        if matching.len() == 1 {
            let (offer_idx, aa_id) = &matching[0];
            let aa_id = aa_id.clone();
            state.offers.advanced_actions.remove(*offer_idx);
            if replenish_aa_offer(state) {
                if let Some(stack) = undo.as_mut() {
                    stack.set_checkpoint();
                }
            }
            state.players[player_idx].hand.push(aa_id);
        } else if matching.len() > 1 {
            let options: Vec<CardEffect> = matching.iter().map(|_| CardEffect::Noop).collect();
            return ResolveResult::NeedsChoiceWith(
                options,
                ChoiceResolution::BloodBasicAaSelect { color: aa_color },
            );
        }
        return ResolveResult::Applied;
    }

    let options: Vec<CardEffect> = mana_options.iter().map(|_| CardEffect::Noop).collect();
    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::BloodBasicManaSelect { mana_options },
    )
}

pub(super) fn apply_blood_of_ancients_powered(
    state: &mut GameState,
    _player_idx: usize,
) -> ResolveResult {
    // Check if any AAs in offer
    if state.offers.advanced_actions.is_empty() {
        return ResolveResult::Skipped;
    }

    // Present wound destination choice: hand or discard
    let options = vec![
        CardEffect::Noop, // wound to hand
        CardEffect::Noop, // wound to discard
    ];
    ResolveResult::NeedsChoiceWith(options, ChoiceResolution::BloodPoweredWoundSelect)
}

/// Resume a legacy Blood of Ancients choice without changing its saved shape.
pub(super) fn resolve_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let chosen_effect = choice.options[choice_index].clone();
    let source_card_id = choice.card_id.clone();
    let resolution = choice.resolution.clone();
    match &resolution {
        ChoiceResolution::BloodBasicManaSelect { mana_options } => {
            if choice_index < mana_options.len() {
                let (ref mana_source, aa_color) = mana_options[choice_index];
                if !pay_basic_mana(state, player_idx, mana_source, aa_color) {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "Blood of Ancients mana source is no longer available".into(),
                    ));
                }
                // Find matching AAs in offer
                let matching_aas: Vec<(usize, mk_types::ids::CardId)> = colored_card_offer_entries(
                    &state.offers.advanced_actions,
                    mk_data::cards::get_card_color,
                )
                .into_iter()
                .filter(|(_, _, color)| *color == aa_color)
                .map(|(index, card_id, _)| (index, card_id))
                .collect();
                if matching_aas.len() == 1 {
                    // Auto-gain the single matching AA
                    let (offer_idx, aa_id) = &matching_aas[0];
                    let aa_id = aa_id.clone();
                    state.offers.advanced_actions.remove(*offer_idx);
                    if replenish_aa_offer(state) {
                        if let Some(stack) = undo.as_deref_mut() {
                            stack.set_checkpoint();
                        }
                    }
                    state.players[player_idx].hand.push(aa_id);
                } else if matching_aas.len() > 1 {
                    let options: Vec<CardEffect> =
                        matching_aas.iter().map(|_| CardEffect::Noop).collect();
                    let continuation: Vec<ContinuationEntry> =
                        choice.continuation.into_iter().collect();
                    state.players[player_idx].pending.active =
                        Some(ActivePending::Choice(PendingChoice {
                            card_id: source_card_id,
                            skill_id: None,
                            unit_instance_id: None,
                            options,
                            continuation,
                            movement_bonus_applied: false,
                            resolution: ChoiceResolution::BloodBasicAaSelect { color: aa_color },
                        }));
                    return Ok(());
                }
                // Continue with any continuation
                super::continuation::run_continuation(
                    state,
                    player_idx,
                    choice.continuation,
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                    undo,
                );
                return Ok(());
            }
        }
        ChoiceResolution::BloodBasicAaSelect { color } => {
            // Select AA from offer by color
            let matching_aas: Vec<(usize, mk_types::ids::CardId)> = colored_card_offer_entries(
                &state.offers.advanced_actions,
                mk_data::cards::get_card_color,
            )
            .into_iter()
            .filter(|(_, _, offer_color)| *offer_color == *color)
            .map(|(index, card_id, _)| (index, card_id))
            .collect();
            if choice_index < matching_aas.len() {
                let (offer_idx, aa_id) = &matching_aas[choice_index];
                let aa_id = aa_id.clone();
                state.offers.advanced_actions.remove(*offer_idx);
                if replenish_aa_offer(state) {
                    if let Some(stack) = undo.as_deref_mut() {
                        stack.set_checkpoint();
                    }
                }
                state.players[player_idx].hand.push(aa_id);
            }
            // Continue with any continuation
            super::continuation::run_continuation(
                state,
                player_idx,
                choice.continuation,
                super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                undo,
            );
            return Ok(());
        }
        ChoiceResolution::BloodPoweredWoundSelect => {
            // Choice 0 = wound to hand, choice 1 = wound to discard
            if choice_index == 0 {
                super::add_wounds_to_hand(&mut state.players[player_idx], 1);
                state.players[player_idx].wounds_received_this_turn.hand += 1;
                super::record_non_enemy_combat_hand_wound(state, player_idx);
                super::advanced_actions::process_rush_of_adrenaline_on_wound(
                    state,
                    player_idx,
                    1,
                    undo.as_deref_mut(),
                );
            } else {
                let player = &mut state.players[player_idx];
                player.discard.push(CardId::from(CARD_WOUND));
                player.wounds_received_this_turn.discard += 1;
            }
            // Now present all AAs in offer
            let aa_count = state.offers.advanced_actions.len();
            if aa_count > 0 {
                let options: Vec<CardEffect> = (0..aa_count).map(|_| CardEffect::Noop).collect();
                let continuation: Vec<ContinuationEntry> =
                    choice.continuation.into_iter().collect();
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: source_card_id,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation,
                        movement_bonus_applied: false,
                        resolution: ChoiceResolution::BloodPoweredAaSelect,
                    }));
                return Ok(());
            }
        }
        ChoiceResolution::BloodPoweredAaSelect => {
            // Select AA from offer — resolve its powered effect for free
            let aa_list: Vec<mk_types::ids::CardId> = state.offers.advanced_actions.clone();
            if choice_index < aa_list.len() {
                let aa_id = &aa_list[choice_index];
                // Get the AA's powered effect
                if let Some(card_def) = mk_data::cards::get_card(aa_id.as_str()) {
                    let powered_effect = card_def.powered_effect;
                    // Resolve the powered effect through the queue (AA stays in offer)
                    super::continuation::run_effect(
                        state,
                        player_idx,
                        QueuedEffect {
                            effect: powered_effect,
                            source_card_id: Some(aa_id.clone()),
                        },
                        choice.continuation,
                        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                        undo,
                    );
                    return Ok(());
                }
            }
        }
        _ => {
            return Err(ResolveChoiceError::InternalError(
                "unexpected Blood of Ancients choice".to_string(),
            ))
        }
    }
    // Build a new queue with the chosen option + continuation
    super::continuation::run_effect(
        state,
        player_idx,
        QueuedEffect { effect: chosen_effect, source_card_id: source_card_id.clone() },
        choice.continuation,
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
        undo,
    );
    Ok(())
}

/// Descriptions use the same current offer and indices as the legacy pipeline.
pub(super) fn is_powered_resolvable(state: &GameState) -> bool {
    !state.offers.advanced_actions.is_empty()
}
