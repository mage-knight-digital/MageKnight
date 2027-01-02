//! Blood of Ancients' wound, mana and advanced-action choice workflow.
//!
//! The legacy pending representations, choice order, source attribution and
//! automatic-selection behavior are compatibility boundaries.
use super::choice_resolution::ResolveChoiceError;
use super::utils::{offer_entries_matching_color, replenish_aa_offer};
use super::{QueuedEffect, ResolveResult};
use crate::undo::UndoStack;
use mk_data::cards::{CARD_BLOOD_OF_ANCIENTS, CARD_WOUND};
use mk_types::effect::CardEffect;
use mk_types::enums::{BasicManaColor, CombatPhase, ManaColor, ALL_BASIC_MANA_COLORS};
use mk_types::legal_action::ManaSourceInfo;
use mk_types::ids::CardId;
use mk_types::pending::{
    ActivePending, CardManaPayment, ChoiceResolution, ContinuationEntry, PendingChoice,
};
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
    let mut colors = Vec::new();
    for card_id in &state.offers.advanced_actions {
        for color in mk_data::cards::action_card_colors(card_id.as_str()) {
            if !colors.contains(&color) {
                colors.push(color);
            }
        }
    }
    colors
}

/// The basic effect needs a payable mana whose color matches an offered Advanced Action.
pub(super) fn is_basic_resolvable(state: &GameState, player_idx: usize) -> bool {
    advanced_action_offer_colors(state).into_iter().any(|color| {
        crate::mana::can_afford_for_current_mode(state, player_idx, ManaColor::from(color))
    })
}

/// Pay `source` as one mana of `color`, validating it is still spendable,
/// and return the actual color consumed.
fn pay_basic_mana(
    state: &mut GameState,
    player_idx: usize,
    source: &ManaSourceInfo,
    color: BasicManaColor,
) -> Option<ManaColor> {
    let plan = crate::mana::validate_mana_sources_for_costs(
        state,
        player_idx,
        &[ManaColor::from(color)],
        std::slice::from_ref(source),
    )
    .ok()?;
    crate::mana::consume_mana_payment_plan_for_costs(
        state,
        player_idx,
        &plan,
        &[ManaColor::from(color)],
    )
    .ok()?
    .into_iter()
    .next()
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

    let mana_options = basic_mana_options(state, player_idx);

    if mana_options.is_empty() {
        return ResolveResult::Applied; // Wound taken but no AAs available
    }

    if mana_options.len() == 1 {
        // Auto-select the single mana option
        let (ref mana_source, aa_color) = mana_options[0];
        let Some(consumed_color) = pay_basic_mana(state, player_idx, mana_source, aa_color) else {
            return ResolveResult::Applied;
        };
        crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
        // Find matching AAs (dual-color AAs match either printed color)
        let matching = offer_entries_matching_color(&state.offers.advanced_actions, aa_color);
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
    player_idx: usize,
) -> ResolveResult {
    // Check if any offer AA has an eligible powered effect in the current context
    if !is_powered_resolvable(state, player_idx, None) {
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
                let Some(consumed_color) = pay_basic_mana(state, player_idx, mana_source, aa_color)
                else {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "Blood of Ancients mana source is no longer available".into(),
                    ));
                };
                crate::card_play::check_mana_enhancement_trigger(
                    state,
                    player_idx,
                    consumed_color,
                );
                // Find matching AAs in offer (dual-color AAs match either printed color)
                let matching_aas =
                    offer_entries_matching_color(&state.offers.advanced_actions, aa_color);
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
            // Select AA from offer by color (dual-color AAs match either printed color)
            let matching_aas =
                offer_entries_matching_color(&state.offers.advanced_actions, *color);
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
            // Present BloodPoweredAaSelect while keeping offer indices aligned for
            // sparse option filtering, descriptions, and feature pointers.
            let aa_count = state.offers.advanced_actions.len();
            if (0..aa_count).any(|idx| is_powered_offer_index_eligible(state, player_idx, idx)) {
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
            super::continuation::run_continuation(
                state,
                player_idx,
                choice.continuation,
                super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                undo,
            );
            return Ok(());
        }
        ChoiceResolution::BloodPoweredAaSelect => {
            // Select AA from offer — validate eligibility before resolving its powered effect.
            let Some(aa_id) = state.offers.advanced_actions.get(choice_index).cloned() else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            if !is_powered_offer_aa_eligible_with_payment(state, player_idx, &aa_id, None, None) {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Blood of Ancients powered AA is not allowed in current phase".into(),
                ));
            }
            let Some(card_def) = mk_data::cards::get_card(aa_id.as_str()) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Blood of Ancients powered AA card definition not found".into(),
                ));
            };
            // Resolve the powered effect through the queue (AA stays in offer)
            super::continuation::run_effect(
                state,
                player_idx,
                QueuedEffect {
                    effect: card_def.powered_effect,
                    source_card_id: Some(aa_id),
                },
                choice.continuation,
                super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                undo,
            );
            return Ok(());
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

/// Whether `aa_id` from the AA offer can be legally used via Blood of Ancients Powered.
///
/// Outside combat, preserves the legacy offer-selection contract (all offer AAs except
/// Blood of Ancients itself to guard against self-recursion). During combat, enforces
/// `CombatPlayabilityContext` domination/prohibition rules (including healing bans and
/// `CardCategory::Combat` Choice handling), effect resolvability, and optional
/// post-payment resource preservation.
fn is_powered_offer_aa_eligible_with_payment(
    state: &GameState,
    player_idx: usize,
    aa_id: &CardId,
    excluded_hand_index: Option<usize>,
    payment: Option<&CardManaPayment>,
) -> bool {
    if aa_id.as_str() == CARD_BLOOD_OF_ANCIENTS {
        return false;
    }
    if mk_data::cards::get_card(aa_id.as_str()).is_none() {
        return false;
    }
    let Some(phase) = crate::pvp::combat_phase_for_state(state) else {
        return true;
    };
    if phase == CombatPhase::AssignDamage {
        return false;
    }
    is_card_powered_effect_combat_eligible(
        state,
        player_idx,
        phase,
        aa_id,
        excluded_hand_index,
        payment,
        true,
    )
}

fn is_card_powered_effect_combat_eligible(
    state: &GameState,
    player_idx: usize,
    phase: CombatPhase,
    card_id: &CardId,
    excluded_hand_index: Option<usize>,
    payment: Option<&CardManaPayment>,
    allow_nested_maximal: bool,
) -> bool {
    if card_id.as_str() == CARD_BLOOD_OF_ANCIENTS {
        return false;
    }
    let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) else {
        return false;
    };
    let combat_ctx = crate::legal_actions::cards::CombatPlayabilityContext::from_state(
        state,
        player_idx,
        phase,
    )
    .for_card(&card_def, card_id);
    if combat_ctx.is_card_effect_dominated(
        &card_def.powered_effect,
        card_def.powered_categories,
    ) {
        return false;
    }
    let resolvable = match &card_def.powered_effect {
        // `conditions::is_resolvable_with_context` hardcodes `>= 2` assuming the card
        // itself is still in hand; an offer AA played via Blood of Ancients only needs
        // an eligible action card in hand other than `excluded_hand_index` (and `None`
        // once Blood of Ancients has left hand).
        CardEffect::Training { .. } => {
            super::eligible_action_hand_indices(&state.players[player_idx].hand)
                .into_iter()
                .any(|idx| excluded_hand_index != Some(idx))
        }
        CardEffect::MaximalEffect { .. } => {
            allow_nested_maximal
                && super::eligible_action_hand_indices(&state.players[player_idx].hand)
                    .into_iter()
                    .any(|idx| {
                        if excluded_hand_index == Some(idx) {
                            return false;
                        }
                        let hand = &state.players[player_idx].hand;
                        let hand_card = &hand[idx];
                        let Some(hand_def) = mk_data::cards::get_card(hand_card.as_str()) else {
                            return false;
                        };
                        let remaining_hand: Vec<CardId> = hand
                            .iter()
                            .enumerate()
                            .filter_map(|(i, id)| {
                                (excluded_hand_index != Some(i) && i != idx).then_some(id.clone())
                            })
                            .collect();
                        crate::legal_actions::cards::discard_costs_payable_with_hand(
                            &hand_def.powered_effect,
                            &remaining_hand,
                        ) && is_card_powered_effect_combat_eligible(
                            state,
                            player_idx,
                            phase,
                            hand_card,
                            excluded_hand_index,
                            payment,
                            false,
                        )
                    })
        }
        effect => super::conditions::is_resolvable_with_context(
            state,
            player_idx,
            effect,
            excluded_hand_index,
            Some(card_id.as_str()),
        ),
    };
    if !resolvable {
        return false;
    }
    payment.is_none_or(|p| {
        super::conditions::payment_preserves_effect_resources(
            state,
            player_idx,
            &card_def.powered_effect,
            p,
        )
    })
}

/// Whether `state.offers.advanced_actions[offer_index]` is selectable in `BloodPoweredAaSelect`.
pub(crate) fn is_powered_offer_index_eligible(
    state: &GameState,
    player_idx: usize,
    offer_index: usize,
) -> bool {
    state
        .offers
        .advanced_actions
        .get(offer_index)
        .is_some_and(|aa_id| {
            is_powered_offer_aa_eligible_with_payment(state, player_idx, aa_id, None, None)
        })
}

/// Playability gate for Blood of Ancients Powered: at least one offer AA must be eligible.
pub(super) fn is_powered_resolvable(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
) -> bool {
    state.offers.advanced_actions.iter().any(|aa_id| {
        is_powered_offer_aa_eligible_with_payment(
            state,
            player_idx,
            aa_id,
            excluded_hand_index,
            None,
        )
    })
}

/// Whether spending `payment` to power Blood of Ancients still leaves at least one eligible
/// offer AA whose post-payment resources remain payable.
pub(super) fn is_powered_resolvable_after_payment(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
    payment: &CardManaPayment,
) -> bool {
    state.offers.advanced_actions.iter().any(|aa_id| {
        is_powered_offer_aa_eligible_with_payment(
            state,
            player_idx,
            aa_id,
            excluded_hand_index,
            Some(payment),
        )
    })
}
