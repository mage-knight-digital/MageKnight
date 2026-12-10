//! Resolution of pending choices and related public APIs.

use mk_data::cards::CARD_WINGS_OF_WIND;
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::CardId;
use mk_types::modifier::*;
use mk_types::pending::{
    ActivePending, ChoiceResolution,
    PendingChoice, EffectMode,
};
use mk_types::state::*;

use crate::undo::UndoStack;

use super::{QueuedEffect, ResolveResult};
use super::spells::{
    execute_free_recruit, execute_mana_claim_mode, execute_possess_enemy,
    execute_sacrifice_pair, resolve_mana_radiance,
    resolve_ready_units_budget_step,
    resolve_wings_of_night_step, setup_mana_claim_mode_choice,
};
use super::utils::*;

/// Error from resolving a pending choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveChoiceError {
    /// No pending choice active for this player.
    NoPendingChoice,
    /// Choice index out of bounds.
    InvalidChoiceIndex,
    /// Internal error during resolution.
    InternalError(String),
}

/// Resolve a pending choice by picking one of the available options.
///
/// The chosen option is pushed into a new effect queue along with any
/// continuation effects, then drained. If another choice emerges,
/// the pending state is updated again.
pub fn resolve_pending_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
) -> Result<(), ResolveChoiceError> {
    resolve_pending_choice_with_undo(state, player_idx, choice_index, None)
}

pub(crate) fn resolve_pending_choice_with_undo(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    // Extract the pending choice
    let pending = state.players[player_idx]
        .pending
        .active
        .take()
        .ok_or(ResolveChoiceError::NoPendingChoice)?;

    let choice = match pending {
        ActivePending::Choice(c) => c,
        other => {
            // Put it back — wrong pending type
            state.players[player_idx].pending.active = Some(other);
            return Err(ResolveChoiceError::NoPendingChoice);
        }
    };

    if choice_index >= choice.options.len() {
        // Put the choice back
        state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    let chosen_effect = choice.options[choice_index].clone();
    let source_card_id = choice.card_id.clone();
    let resolution = choice.resolution.clone();

    // Apply resolution-specific side-effects before enqueueing the chosen effect
    match &resolution {
        ChoiceResolution::Standard => {}
        ChoiceResolution::CrystallizeConsume => {
            if let CardEffect::GainCrystal { color: Some(color) } = &chosen_effect {
                if !super::multi_step::consume_crystallize_source(state, player_idx, *color) {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError("Crystallize mana is no longer available".into()));
                }
            }
        }
        ChoiceResolution::DiscardThenContinue { eligible_indices } => {
            // Discard the card at the eligible index corresponding to the choice
            if choice_index < eligible_indices.len() {
                let hand_idx = eligible_indices[choice_index];
                let player = &mut state.players[player_idx];
                if hand_idx < player.hand.len() {
                    let discarded = player.hand.remove(hand_idx);
                    player.discard.push(discarded);
                    player
                        .flags
                        .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
                }
            }
        }
        ChoiceResolution::ManaDrawDieSelect {
            die_ids,
            tokens_per_die,
            ..
        } => {
            let die_id = die_ids.get(choice_index).filter(|die_id| {
                state.source.dice.iter().any(|die| die.id == **die_id
                    && crate::mana::is_in_source(state, die))
            });
            let Some(die_id) = die_id else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError("Mana Draw die is no longer available".into()));
            };
            // Step 2 (color) keeps this choice's source attribution and continuation.
            let (options, resolution) =
                super::multi_step::mana_draw_color_choice(die_id.clone(), *tokens_per_die);
            let mut color_choice = choice;
            color_choice.options = options;
            color_choice.resolution = resolution;
            state.players[player_idx].pending.active = Some(ActivePending::Choice(color_choice));
            return Ok(());
        }
        ChoiceResolution::ManaDrawTakeDie { die_id, .. } => {
            // Take the die (depleted dice included, Mana Draw S7) and set its color. It returns
            // to the Source unrerolled at End of Turn via `mana_draw_die_ids` (S8).
            if let CardEffect::GainMana { color, .. } = &chosen_effect {
                let Some(index) = state.source.dice.iter().position(|die| die.id == *die_id
                    && crate::mana::is_in_source(state, die)) else {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError("Mana Draw die is no longer available".into()));
                };
                let time_of_day = state.time_of_day;
                let die = &mut state.source.dice[index];
                die.taken_by_player_id = Some(state.players[player_idx].id.clone());
                die.color = *color;
                die.is_depleted = crate::mana::is_depleted_for_time(*color, time_of_day);
                state.players[player_idx]
                    .mana_draw_die_ids
                    .push(die_id.clone());
            }
        }
        ChoiceResolution::BoostTarget {
            eligible_hand_indices,
        } => {
            // Move the selected card from hand to play_area
            if choice_index < eligible_hand_indices.len() {
                let hand_idx = eligible_hand_indices[choice_index];
                let player = &mut state.players[player_idx];
                if hand_idx < player.hand.len() {
                    let card = player.hand.remove(hand_idx);
                    player.play_area.push(card);
                }
            }
        }
        ChoiceResolution::ReadyUnitTarget {
            eligible_unit_indices,
        } => {
            // Ready the unit at the selected index
            if choice_index < eligible_unit_indices.len() {
                let unit_idx = eligible_unit_indices[choice_index];
                let player = &mut state.players[player_idx];
                if unit_idx < player.units.len() {
                    player.units[unit_idx].state = UnitState::Ready;
                }
            }
        }
        ChoiceResolution::HealUnitTarget {
            eligible_unit_indices,
        } => {
            // Heal one wound on the wounded unit at the selected index
            if choice_index < eligible_unit_indices.len() {
                let unit_idx = eligible_unit_indices[choice_index];
                let player = &mut state.players[player_idx];
                if unit_idx < player.units.len() && player.units[unit_idx].heal_one_wound() {
                    let iid = player.units[unit_idx].instance_id.clone();
                    if !player.units_healed_this_turn.contains(&iid) {
                        player.units_healed_this_turn.push(iid);
                    }
                }
            }
        }
        ChoiceResolution::PureMagicConsume { token_colors } => {
            let paid = token_colors
                .get(choice_index)
                .and_then(|&color| crate::mana::consume_mana_cost(state, player_idx, color));
            if paid.is_none() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Pure Magic mana is no longer available".into(),
                ));
            }
        }
        ChoiceResolution::UniversalPowerMana { .. }
        | ChoiceResolution::RegenerateMana { .. }
        | ChoiceResolution::DuelingTarget { .. }
        | ChoiceResolution::InvocationDiscard { .. }
        | ChoiceResolution::PolarizationConvert { .. }
        | ChoiceResolution::CurseTarget { .. }
        | ChoiceResolution::CurseMode { .. }
        | ChoiceResolution::CurseAttackIndex { .. }
        | ChoiceResolution::ForkedLightningTarget { .. }
        | ChoiceResolution::KnowYourPreyTarget { .. }
        | ChoiceResolution::KnowYourPreyOption { .. }
        | ChoiceResolution::PuppetMasterSelectToken { .. }
        | ChoiceResolution::PuppetMasterUseMode { .. }
        | ChoiceResolution::ShapeshiftCardSelect { .. }
        | ChoiceResolution::ShapeshiftTypeSelect { .. }
        | ChoiceResolution::RitualOfPainDiscard { .. }
        | ChoiceResolution::NaturesVengeanceTarget { .. }
        | ChoiceResolution::ManaOverloadColorSelect
        | ChoiceResolution::SourceOpeningDieSelect { .. }
        | ChoiceResolution::SecretWaysLake
        | ChoiceResolution::MasterOfChaosGoldChoice => {
            if let Err(message) = crate::skills::choices::resolve(state, player_idx, choice_index, &choice, &resolution, undo.as_deref_mut()) {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(message));
            }
            // Multi-step skill choices (e.g. CurseTarget -> CurseMode, ForkedLightningTarget)
            // install a follow-up choice directly; carry the remaining continuation forward
            // behind it instead of draining it early.
            if let Some(ActivePending::Choice(next_choice)) =
                &mut state.players[player_idx].pending.active
            {
                next_choice.continuation.extend(choice.continuation);
                return Ok(());
            }
        }
        ChoiceResolution::SongOfWindLake => {
            // Choice 1 = pay Blue mana for lake modifiers. Choice 0 = decline (Noop).
            if choice_index == 1 {
                let Some(consumed_color) = super::utils::consume_blue_lake_mana(state, player_idx)
                else {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "Lake payment is no longer available".into(),
                    ));
                };
                crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
            }
        }
        ChoiceResolution::DiscardForCrystalSelect {
            ref eligible_card_ids,
            optional,
        } => {
            // If optional and choice_index == 0, this is "skip"
            let card_offset = if *optional { 1 } else { 0 };
            if *optional && choice_index == 0 {
                // Skip — no discard, just continue
            } else {
                let card_idx = choice_index - card_offset;
                if card_idx < eligible_card_ids.len() {
                    let cid = eligible_card_ids[card_idx].clone();
                    let player = &mut state.players[player_idx];
                    if let Some(idx) = player.hand.iter().position(|c| *c == cid) {
                        let removed = player.hand.remove(idx);
                        player.discard.push(removed);
                        player
                            .flags
                            .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
                    }
                    if let Some(def) = mk_data::cards::get_card(cid.as_str()) {
                        if let Some(basic) = def.color.to_basic_mana_color() {
                            crate::mana::gain_crystal(&mut state.players[player_idx], basic);
                        } else {
                            // Colorless artifact — present 4-color crystal choice
                            let options = vec![
                                CardEffect::GainCrystal { color: Some(BasicManaColor::Red) },
                                CardEffect::GainCrystal { color: Some(BasicManaColor::Blue) },
                                CardEffect::GainCrystal { color: Some(BasicManaColor::Green) },
                                CardEffect::GainCrystal { color: Some(BasicManaColor::White) },
                            ];
                            state.players[player_idx].pending.active =
                                Some(ActivePending::Choice(PendingChoice {
                                    card_id: source_card_id,
                                    skill_id: None,
                                    unit_instance_id: None,
                                    options,
                                    continuation: choice.continuation.into_iter().collect(),
                                    movement_bonus_applied: false,
                                    resolution: ChoiceResolution::Standard,
                                }));
                            return Ok(());
                        }
                    }
                }
            }
        }
        ChoiceResolution::EnergyFlowTarget {
            ref eligible_unit_indices,
            heal,
        } => {
            if choice_index < eligible_unit_indices.len() {
                let unit_idx = eligible_unit_indices[choice_index];
                let player = &mut state.players[player_idx];
                if unit_idx < player.units.len() {
                    player.units[unit_idx].state = UnitState::Ready;
                    if *heal && player.units[unit_idx].heal_one_wound() {
                        let iid = player.units[unit_idx].instance_id.clone();
                        if !player.units_healed_this_turn.contains(&iid) {
                            player.units_healed_this_turn.push(iid);
                        }
                    }
                }
            }
        }
        ChoiceResolution::ManaBoltTokenSelect { ref token_options } => {
            let paid = token_options.get(choice_index).and_then(|&(color, _, _, _)| {
                crate::mana::consume_mana_cost(state, player_idx, color)
            });
            if paid.is_none() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Mana Bolt mana is no longer available".into(),
                ));
            }
            // The chosen_effect (GainAttack) will be enqueued by the standard path below
        }
        ChoiceResolution::SacrificePairSelect { ref pair_options } => {
            if choice_index < pair_options.len() {
                let (a, b, _ct, _elem, _atk, count) = pair_options[choice_index];
                execute_sacrifice_pair(state, player_idx, a, b, count);
                // The chosen_effect (GainAttack) will be enqueued by the standard path below
            }
        }
        ChoiceResolution::ManaClaimDieSelect {
            with_curse,
            ref die_ids,
            ref die_colors,
        } => {
            if choice_index < die_ids.len() {
                let die_id = die_ids[choice_index].clone();
                let color = die_colors[choice_index];
                // Set up step 2: burst vs sustained
                setup_mana_claim_mode_choice(
                    state, player_idx, die_id, color, *with_curse,
                    source_card_id, choice.continuation,
                );
                // Early return — we set up a new pending directly
                return Ok(());
            }
        }
        ChoiceResolution::ManaClaimModeSelect {
            ref die_id,
            color,
            with_curse,
        } => {
            let did = die_id.clone();
            let col = *color;
            let curse = *with_curse;
            if !execute_mana_claim_mode(state, player_idx, &did, col, curse, choice_index) {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError("Mana Claim die is no longer available".into()));
            }
            super::continuation::run_continuation(
                state,
                player_idx,
                choice.continuation,
                super::continuation::PendingChoiceAttribution::none(),
                undo,
            );
            return Ok(());
        }
        ChoiceResolution::ManaSourceSelect { payments, effect, basic } => {
            use mk_types::pending::EffectMode;

            let mode = if *basic { EffectMode::Basic } else { EffectMode::Powered };
            let payment = payments.get(choice_index);
            let valid = source_card_id
                .as_ref()
                .and_then(|id| mk_data::cards::get_card(id.as_str()))
                .zip(payment)
                .is_some_and(|(card, payment)| {
                    crate::card_payment::payment_is_available(state, player_idx, &card, mode, payment)
                });

            if let (Some(card_id), Some(payment), true) = (source_card_id, payment, valid) {
                crate::card_play::resolve_paid_card_with_continuation(
                    state,
                    player_idx,
                    crate::card_play::PaidCardCast {
                        card_id,
                        mode,
                        effect: effect.clone(),
                        payment: Some(payment),
                    },
                    choice.continuation,
                    undo,
                );
                return Ok(());
            }

            state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
            return Err(ResolveChoiceError::InternalError("Card mana payment is no longer available".into()));
        }
        ChoiceResolution::SelectUnitModifier { eligible_unit_indices } => {
            if choice_index < eligible_unit_indices.len() {
                let unit_idx = eligible_unit_indices[choice_index];
                // The modifier to apply is encoded in the chosen effect (Noop placeholder).
                // We need to extract it from the context — look at the source card's effect.
                // For now, the modifier was stored in the effect directly.
                // We handle it by looking at the source_card_id and applying the right modifier.
                // Force of Nature basic: GrantResistances { Physical }
                if let Some(ref card_id) = source_card_id {
                    let unit_count = state.players[player_idx].units.len();
                    if unit_idx < unit_count {
                        let player_id = state.players[player_idx].id.clone();
                        crate::modifiers::push_modifier(
                            state,
                            player_idx,
                            "select_unit_mod",
                            ModifierSource::Card {
                                card_id: card_id.clone(),
                                player_id,
                            },
                            ModifierDuration::Combat,
                            ModifierScope::OneUnit {
                                unit_index: unit_idx as u32,
                            },
                            ModifierEffect::GrantResistances {
                                resistances: vec![ResistanceElement::Physical],
                            },
                        );
                    }
                }
                // Don't enqueue the chosen Noop — we handled the effect directly.
                // Replay continuation.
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
        ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors } => {
            if choice_index < eligible_colors.len() {
                gain_crystal_color(state, player_idx, eligible_colors[choice_index]);
                // Don't enqueue the Noop — we handled the effect.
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
        ChoiceResolution::CrystalMasteryGainColor { eligible_colors } => {
            if choice_index < eligible_colors.len() {
                gain_crystal_color(state, player_idx, eligible_colors[choice_index]);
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
        ChoiceResolution::ManaStormDieSelect { die_ids, die_colors } => {
            if super::mana_storm::select_die(
                state,
                player_idx,
                choice_index,
                die_ids,
                die_colors,
                undo.as_deref_mut(),
            ) {
                // Don't enqueue Noop — we handled the effect.
                super::continuation::run_continuation(
                    state,
                    player_idx,
                    choice.continuation,
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                    undo,
                );
                return Ok(());
            }
            state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
            return Err(ResolveChoiceError::InternalError("Mana Storm die is no longer available".into()));
        }
        ChoiceResolution::SpellForgeCrystal { .. } => {
            return super::spell_forge::resolve_choice(state, player_idx, choice_index, choice, undo);
        }
        ChoiceResolution::PeacefulMomentConversion { influence_remaining, allow_refresh, refreshed, option_map } => {
            if let Some(convert_effect) = super::peaceful_moment::choose_conversion(
                state, player_idx, choice_index,
                super::peaceful_moment::ConversionState {
                    influence_remaining: *influence_remaining,
                    allow_refresh: *allow_refresh,
                    refreshed: *refreshed,
                },
                option_map,
            ) {
                super::continuation::run_effect(
                    state,
                    player_idx,
                    QueuedEffect { effect: convert_effect, source_card_id: source_card_id.clone() },
                    choice.continuation,
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                    undo,
                );
                return Ok(());
            }
        }
        ChoiceResolution::BloodBasicManaSelect { .. }
        | ChoiceResolution::BloodBasicAaSelect { .. }
        | ChoiceResolution::BloodPoweredWoundSelect
        | ChoiceResolution::BloodPoweredAaSelect => {
            return super::blood_of_ancients::resolve_choice(state, player_idx, choice_index, choice, undo);
        }
        ChoiceResolution::MagicTalentDiscardSelect { .. }
        | ChoiceResolution::MagicTalentSpellSelect { .. }
        | ChoiceResolution::MagicTalentGainSelect { .. } => {
            return super::magic_talent::resolve_choice(state, player_idx, choice_index, choice, undo);
        }

        // === Spell ChoiceResolutions ===

        ChoiceResolution::ManaMeltdownColorSelect { available_colors } => {
            if choice_index < available_colors.len() {
                let color = available_colors[choice_index];
                resolve_mana_radiance(state, player_idx, color);
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::MindReadColorSelect { eligible_colors } => {
            if let Some(&color) = eligible_colors.get(choice_index) {
                apply_gain_crystal_color(state, player_idx, color);
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::CallToArmsUnitSelect { .. }
        | ChoiceResolution::CallToArmsAbilitySelect { .. } => {
            return super::call_to_arms::resolve_choice(state, player_idx, choice_index, choice, undo);
        }
        ChoiceResolution::FreeRecruitTarget { eligible_unit_indices } => {
            if choice_index < eligible_unit_indices.len() {
                let offer_idx = eligible_unit_indices[choice_index];
                execute_free_recruit(state, player_idx, offer_idx, undo.as_deref_mut());
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids,
            targets_so_far,
        } => {
            let targets_so_far = *targets_so_far;
            // Check if "Done" was selected (index 0 when targets_so_far > 0)
            let done_offset = if targets_so_far > 0 { 1 } else { 0 };
            if targets_so_far > 0 && choice_index == 0 {
                // Done — stop targeting
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
            let enemy_idx = choice_index - done_offset;
            if enemy_idx < eligible_enemy_ids.len() {
                let enemy_id = &eligible_enemy_ids[enemy_idx];
                // Deduct move cost
                let move_cost = targets_so_far;
                if move_cost > 0 {
                    state.players[player_idx].move_points =
                        state.players[player_idx].move_points.saturating_sub(move_cost);
                }
                // Apply skip attack modifier
                let player_id = state.players[player_idx].id.clone();
                crate::modifiers::push_modifier(
                    state,
                    player_idx,
                    "wings_night",
                    ModifierSource::Card {
                        card_id: CardId::from(CARD_WINGS_OF_WIND),
                        player_id,
                    },
                    ModifierDuration::Combat,
                    ModifierScope::OneEnemy {
                        enemy_id: enemy_id.clone(),
                    },
                    ModifierEffect::EnemySkipAttack,
                );
                // Continue to next target
                let next_targets = targets_so_far + 1;
                match resolve_wings_of_night_step(state, player_idx, next_targets) {
                    ResolveResult::NeedsChoiceWith(options, resolution) => {
                        state.players[player_idx].pending.active =
                            Some(ActivePending::Choice(PendingChoice {
                                card_id: source_card_id,
                                skill_id: None,
                                unit_instance_id: None,
                                options,
                                continuation: choice.continuation,
                                movement_bonus_applied: false,
                                resolution,
                            }));
                    }
                    _ => {
                        resume_continuation(
                            state,
                            player_idx,
                            source_card_id,
                            choice.continuation,
                            undo,
                        );
                    }
                }
                return Ok(());
            }
        }
        ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids } => {
            if choice_index < eligible_enemy_ids.len() {
                let enemy_id = eligible_enemy_ids[choice_index].clone();
                execute_possess_enemy(state, player_idx, &enemy_id);
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::ReadyUnitsBudgetSelect {
            eligible_unit_indices,
            remaining_levels,
        } => {
            if choice_index == 0 {
                // "Done"
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
            let unit_idx_in_list = choice_index - 1;
            if unit_idx_in_list < eligible_unit_indices.len() {
                let unit_idx = eligible_unit_indices[unit_idx_in_list];
                let unit_level = state.players[player_idx].units[unit_idx].level as u32;
                state.players[player_idx].units[unit_idx].state = UnitState::Ready;
                let new_remaining = remaining_levels - unit_level;
                if new_remaining > 0 {
                    match resolve_ready_units_budget_step(state, player_idx, new_remaining) {
                        ResolveResult::NeedsChoiceWith(options, resolution) => {
                            state.players[player_idx].pending.active =
                                Some(ActivePending::Choice(PendingChoice {
                                    card_id: source_card_id,
                                    skill_id: None,
                                    unit_instance_id: None,
                                    options,
                                    continuation: choice.continuation,
                                    movement_bonus_applied: false,
                                    resolution,
                                }));
                        }
                        _ => {
                            resume_continuation(
                                state,
                                player_idx,
                                source_card_id,
                                choice.continuation,
                                undo,
                            );
                        }
                    }
                } else {
                    resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                }
                return Ok(());
            }
        }
        ChoiceResolution::MysteriousBoxUse { .. } => {
            // 3 options: 0 = basic, 1 = powered, 2 = skip
            let used_as = match choice_index {
                0 => MysteriousBoxUsage::Basic,
                1 => MysteriousBoxUsage::Powered,
                _ => MysteriousBoxUsage::Unused,
            };
            let is_skip = matches!(used_as, MysteriousBoxUsage::Unused);

            // Update mysterious_box_state
            if let Some(ref mut box_state) = state.players[player_idx].mysterious_box_state {
                box_state.used_as = used_as;
            }

            if is_skip {
                // Don't use: Noop chosen, no fame. Fall through to normal queue drain.
            }
            // For basic/powered, fall through to normal queue drain which handles
            // the Compound { [effect, GainFame(1)] }.
        }
    }

    let attribution = if let Some(card_id) = source_card_id.clone() {
        super::continuation::PendingChoiceAttribution::card(card_id)
    } else if let Some(skill_id) = choice.skill_id {
        super::continuation::PendingChoiceAttribution::skill(skill_id)
    } else if let Some(unit_id) = choice.unit_instance_id {
        super::continuation::PendingChoiceAttribution::unit(unit_id)
    } else {
        super::continuation::PendingChoiceAttribution::none()
    };

    // Build a new queue with the chosen option + continuation
    super::continuation::run_effect(
        state,
        player_idx,
        QueuedEffect { effect: chosen_effect, source_card_id },
        choice.continuation,
        attribution,
        undo,
    );
    Ok(())
}

// =============================================================================
// Resolve discard-for-bonus (public API for RESOLVE_DISCARD_FOR_BONUS action)
// =============================================================================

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
        state.players[player_idx].pending.active =
            Some(ActivePending::DiscardForBonus(dfb));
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
        QueuedEffect { effect: final_effect, source_card_id: source_card_id.clone() },
        Vec::new(),
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
        undo,
    );
    Ok(())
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
        state.players[player_idx].pending.active =
            Some(ActivePending::Decompose(decompose));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    }

    // Validate the card is an action card
    let card_id = &player.hand[hand_index];
    let card_def = mk_data::cards::get_card(card_id.as_str());
    let card_color = card_def.as_ref().and_then(|d| d.color.to_basic_mana_color());

    if !is_action_card(card_id) {
        state.players[player_idx].pending.active =
            Some(ActivePending::Decompose(decompose));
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
                effects.push(CardEffect::GainCrystal {
                    color: Some(color),
                });
                effects.push(CardEffect::GainCrystal {
                    color: Some(color),
                });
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
        effects.into_iter().map(|effect| QueuedEffect {
            effect, source_card_id: source_card_id.clone(),
        }).collect(),
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
        undo,
    );
    Ok(())
}
