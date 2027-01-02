//! Resolution of pending choices and related public APIs.

use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::modifier::*;
use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};
use mk_types::state::*;

use crate::undo::UndoStack;

use super::QueuedEffect;
use super::spells::{
    execute_free_recruit, execute_possess_enemy,
    execute_sacrifice_pair, resolve_mana_radiance,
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

fn try_install_energy_flow_rival_choice(
    state: &mut GameState,
    player_idx: usize,
    choice: PendingChoice,
    remaining_rival_ids: &[mk_types::ids::PlayerId],
    max_level: u8,
) -> Option<PendingChoice> {
    let Some((options, next_resolution)) =
        super::spells::next_energy_flow_rival_choice(state, remaining_rival_ids, max_level)
    else {
        return Some(choice);
    };
    state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: choice.card_id,
        skill_id: choice.skill_id,
        unit_instance_id: choice.unit_instance_id,
        options,
        continuation: choice.continuation,
        movement_bonus_applied: choice.movement_bonus_applied,
        resolution: next_resolution,
    }));
    None
}

pub(super) fn restore_choice_interrupted_turn_start_pending(state: &mut GameState, player_idx: usize) {
    // Encounter-wide stashes (Volkare attack, sequential coop assault, and coop Step 8)
    // keep their own stash across multiple actions and restore only when control returns.
    if !crate::cooperative_assault::is_turn_start_pending_deferred(state, player_idx) {
        state.players[player_idx]
            .pending
            .restore_stashed_turn_start_pending();
    }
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

    let mut choice = match pending {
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
    let mut source_card_id = choice.card_id.clone();
    let resolution = choice.resolution.clone();

    // Apply resolution-specific side-effects before enqueueing the chosen effect
    match &resolution {
        ChoiceResolution::Standard | ChoiceResolution::BorrowedSkill => {}
        ChoiceResolution::CrystallizeConsume => {
            if let CardEffect::GainCrystal { color: Some(color) } = &chosen_effect {
                let Some(consumed_color) =
                    super::multi_step::consume_crystallize_source(state, player_idx, *color)
                else {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "Crystallize mana is no longer available".into(),
                    ));
                };
                crate::card_play::check_mana_enhancement_trigger(
                    state,
                    player_idx,
                    consumed_color,
                );
            }
        }
        ChoiceResolution::DiscardThenContinue {
            eligible_indices,
            destination,
        } => {
            if choice_index < eligible_indices.len() {
                let hand_idx = eligible_indices[choice_index];
                let player = &mut state.players[player_idx];
                if hand_idx < player.hand.len() {
                    move_hand_card_to_destination(player, hand_idx, *destination);
                }
            }
        }
        ChoiceResolution::ManaDrawDieSelect {
            die_ids,
            tokens_per_die,
            ..
        } => {
            let die_id = die_ids.get(choice_index).filter(|die_id| {
                state.source.dice.iter().any(|die| {
                    die.id == **die_id
                        && crate::mana::is_in_source(state, die)
                        && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
                })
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
                let Some(index) = state.source.dice.iter().position(|die| {
                    die.id == *die_id
                        && crate::mana::is_in_source(state, die)
                        && !crate::mana::is_gold_die_reroll_or_reset_blocked(state, die)
                }) else {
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
            if let Some(&hand_idx) = eligible_hand_indices.get(choice_index) {
                if let Some(boosted_card_id) =
                    super::multi_step::move_boost_target_to_play_area(state, player_idx, hand_idx)
                {
                    source_card_id = Some(boosted_card_id);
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
            let Some(consumed_color) = token_colors
                .get(choice_index)
                .and_then(|&color| crate::mana::consume_mana_cost(state, player_idx, color))
            else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Pure Magic mana is no longer available".into(),
                ));
            };
            crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
        }
        ChoiceResolution::ManaOverloadBonusSelect {
            marked_color,
            targets,
        } => {
            let Some(&target) = targets.get(choice_index) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            if crate::skills::skills_interactive::consume_mana_overload_for_player(
                state,
                player_idx,
                *marked_color,
            ) {
                super::atomic::apply_mana_overload_target(state, player_idx, target);
            }
            super::continuation::run_continuation(
                state,
                player_idx,
                choice.continuation,
                super::continuation::PendingChoiceAttribution::none()
                    .with_movement_bonus_applied(choice.movement_bonus_applied),
                undo,
            );
            return Ok(());
        }
        ChoiceResolution::UniversalPowerMana { .. }
        | ChoiceResolution::RegenerateMana { .. }
        | ChoiceResolution::DuelingTarget { .. }
        | ChoiceResolution::InvocationDiscard { .. }
        | ChoiceResolution::PolarizationConvert { .. }
        | ChoiceResolution::CurseTarget { .. }
        | ChoiceResolution::CurseMode { .. }
        | ChoiceResolution::EnemyAttackIndex { .. }
        | ChoiceResolution::ForkedLightningTarget { .. }
        | ChoiceResolution::KnowYourPreyTarget { .. }
        | ChoiceResolution::KnowYourPreyOption { .. }
        | ChoiceResolution::PuppetMasterMode
        | ChoiceResolution::PuppetMasterKeepSelect { .. }
        | ChoiceResolution::PuppetMasterSelectToken { .. }
        | ChoiceResolution::PuppetMasterUseMode { .. }
        | ChoiceResolution::ShapeshiftCardSelect { .. }
        | ChoiceResolution::ShapeshiftTypeSelect { .. }
        | ChoiceResolution::RitualOfPainDiscard { .. }
        | ChoiceResolution::NaturesVengeanceTarget { .. }
        | ChoiceResolution::WolfsHowlArmorTarget { .. }
        | ChoiceResolution::WolfsHowlAttackTarget { .. }
        | ChoiceResolution::ManaOverloadColorSelect
        | ChoiceResolution::SourceOpeningDieSelect { .. }
        | ChoiceResolution::SecretWaysLake
        | ChoiceResolution::FlightDestination { .. }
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
                next_choice.movement_bonus_applied |= choice.movement_bonus_applied;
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
            consume_savage_harvesting,
        } => {
            // If optional and choice_index == 0, this is "skip"
            let card_offset = if *optional { 1 } else { 0 };
            if *optional && choice_index == 0 {
                // Skip — no discard, do not consume Savage Harvesting charge
            } else {
                let card_idx = choice_index - card_offset;
                if card_idx < eligible_card_ids.len() {
                    let cid = eligible_card_ids[card_idx].clone();
                    let mut discarded = false;
                    let player = &mut state.players[player_idx];
                    if let Some(idx) = player.hand.iter().position(|c| *c == cid) {
                        let removed = player.hand.remove(idx);
                        player.discard.push(removed);
                        player
                            .flags
                            .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
                        discarded = true;
                    }
                    if discarded && *consume_savage_harvesting {
                        super::spells::consume_one_savage_harvesting(state, player_idx);
                    }
                    if let Some(def) = mk_data::cards::get_card(cid.as_str()) {
                        let colors = super::spells::discard_crystal_colors(&def);
                        match colors.as_slice() {
                            [only] => {
                                crate::mana::gain_crystal(&mut state.players[player_idx], *only);
                            }
                            _ => {
                                // Empty (Artifact/Ring/colorless) -> 4-color choice; dual-color -> 2-color choice.
                                let options = if colors.is_empty() {
                                    super::spells::four_color_crystal_options()
                                } else {
                                    super::spells::crystal_choice_options(&colors)
                                };
                                state.players[player_idx].pending.active =
                                    Some(ActivePending::Choice(PendingChoice {
                                        card_id: source_card_id,
                                        skill_id: None,
                                        unit_instance_id: None,
                                        options,
                                        continuation: choice.continuation.into_iter().collect(),
                                        movement_bonus_applied: choice.movement_bonus_applied,
                                        resolution: ChoiceResolution::Standard,
                                    }));
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
        ChoiceResolution::EnergyFlowTarget {
            ref eligible_unit_indices,
            heal,
        } => {
            if choice_index >= eligible_unit_indices.len() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            }
            let unit_idx = eligible_unit_indices[choice_index];
            let heal = *heal;
            let max_level = super::spells::energy_flow_rival_max_level(heal);
            super::spells::ready_caster_unit_for_energy_flow(state, player_idx, unit_idx, heal);
            let rivals = super::spells::energy_flow_rival_order(state, player_idx);
            match try_install_energy_flow_rival_choice(state, player_idx, choice, &rivals, max_level)
            {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
            }
        }
        ChoiceResolution::EnergyFlowSpendRivalUnit {
            rival_player_id,
            eligible_unit_indices,
            remaining_rival_ids,
            max_level,
        } => {
            if choice_index > eligible_unit_indices.len() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            }
            if choice_index > 0 {
                let rival_unit_idx = eligible_unit_indices[choice_index - 1];
                if let Some(rival) = state
                    .players
                    .iter_mut()
                    .find(|p| p.id == *rival_player_id)
                {
                    if let Some(unit) = rival.units.get_mut(rival_unit_idx) {
                        unit.state = UnitState::Spent;
                    }
                }
            }
            match try_install_energy_flow_rival_choice(
                state,
                player_idx,
                choice,
                remaining_rival_ids,
                *max_level,
            ) {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
            }
        }
        ChoiceResolution::ManaBoltTokenSelect { ref token_options } => {
            let Some(consumed_color) = token_options.get(choice_index).and_then(|&(color, _, _, _)| {
                crate::mana::consume_mana_cost(state, player_idx, color)
            }) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Mana Bolt mana is no longer available".into(),
                ));
            };
            crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
            // The chosen_effect (GainAttack) will be enqueued by the standard path below
        }
        ChoiceResolution::SacrificePairSelect { ref pair_options } => {
            if choice_index < pair_options.len() {
                let (a, b, _ct, _elem, _atk, count) = pair_options[choice_index];
                execute_sacrifice_pair(state, player_idx, a, b, count);
                // The chosen_effect (GainAttack) will be enqueued by the standard path below
            }
        }
        ChoiceResolution::ManaClaimDieSelect { .. }
        | ChoiceResolution::ManaClaimModeSelect { .. } => {
            match super::mana_claim::resolve_choice(
                state,
                player_idx,
                choice_index,
                choice,
                undo.as_deref_mut(),
            )? {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
            }
        }
        ChoiceResolution::ManaSourceSelect {
            payments,
            effect,
            basic,
            target_color,
        } => {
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
                        target_color: *target_color,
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
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id)
                        .with_movement_bonus_applied(choice.movement_bonus_applied),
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
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id)
                        .with_movement_bonus_applied(choice.movement_bonus_applied),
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
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id)
                        .with_movement_bonus_applied(choice.movement_bonus_applied),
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
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id)
                        .with_movement_bonus_applied(choice.movement_bonus_applied),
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
                    super::continuation::PendingChoiceAttribution::optional_card(source_card_id)
                        .with_movement_bonus_applied(choice.movement_bonus_applied),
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
        ChoiceResolution::DodgeAndWeaveAttackTarget { .. } => {
            return super::dodge_and_weave::resolve_choice(state, player_idx, choice_index, choice, undo);
        }
        ChoiceResolution::MagicTalentDiscardSelect { .. }
        | ChoiceResolution::MagicTalentSpellSelect { .. }
        | ChoiceResolution::MagicTalentGainSelect { .. } => {
            return super::magic_talent::resolve_choice(state, player_idx, choice_index, choice, undo);
        }

        // === Spell ChoiceResolutions ===

        ChoiceResolution::ManaMeltdownGainCrystal {
            lost_colors,
            optional,
        } => {
            if let Some(&color) = lost_colors.get(choice_index) {
                apply_gain_crystal_color(state, player_idx, color);
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
            if *optional && choice_index == lost_colors.len() {
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::ManaMeltdownColorSelect { available_colors } => {
            if choice_index < available_colors.len() {
                let color = available_colors[choice_index];
                resolve_mana_radiance(state, player_idx, color, undo.as_deref_mut());
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::MindReadColorSelect {
            eligible_colors,
            powered,
        } => {
            return super::spells::resolve_mind_read_color_choice(
                state,
                player_idx,
                choice_index,
                eligible_colors,
                *powered,
                choice,
                undo,
            );
        }
        ChoiceResolution::MindReadRivalDiscard { .. } => {
            return super::spells::resolve_mind_read_rival_discard_choice(
                state,
                player_idx,
                choice_index,
                choice,
                undo,
            );
        }
        ChoiceResolution::MindStealSelect {
            discarded_action_cards,
        } => {
            return super::spells::resolve_mind_steal_select_choice(
                state,
                player_idx,
                choice_index,
                discarded_action_cards,
                choice,
                undo,
            );
        }
        ChoiceResolution::CallToArmsUnitSelect { .. }
        | ChoiceResolution::CallToArmsAbilitySelect { .. } => {
            return super::call_to_arms::resolve_choice(state, player_idx, choice_index, choice, undo);
        }
        ChoiceResolution::FreeRecruitDisband {
            eligible_unit_indices,
        } => {
            if choice_index >= eligible_unit_indices.len() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            }
            let unit_idx = eligible_unit_indices[choice_index];
            if !crate::commerce::disbandable_unit_indices_for_free_recruit(
                &state.players[player_idx],
            )
            .contains(&unit_idx)
            {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "FreeRecruitDisband: unit is no longer eligible to disband".into(),
                ));
            }
            crate::action_pipeline::remove_player_unit(state, player_idx, unit_idx);
            let eligible_offer_indices = free_recruit_unit_indices(&state.offers.units, true);
            match eligible_offer_indices.len() {
                0 => {
                    resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                }
                1 => {
                    execute_free_recruit(state, player_idx, eligible_offer_indices[0]);
                    resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                }
                _ => {
                    let options = vec![CardEffect::Noop; eligible_offer_indices.len()];
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(
                        PendingChoice {
                            card_id: choice.card_id,
                            skill_id: choice.skill_id,
                            unit_instance_id: choice.unit_instance_id,
                            options,
                            continuation: choice.continuation,
                            movement_bonus_applied: choice.movement_bonus_applied,
                            resolution: ChoiceResolution::FreeRecruitTarget {
                                eligible_unit_indices: eligible_offer_indices,
                            },
                        },
                    ));
                }
            }
            return Ok(());
        }
        ChoiceResolution::FreeRecruitTarget { eligible_unit_indices } => {
            if choice_index < eligible_unit_indices.len() {
                let offer_idx = eligible_unit_indices[choice_index];
                execute_free_recruit(state, player_idx, offer_idx);
                resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                return Ok(());
            }
        }
        ChoiceResolution::BannerOfCommandAssign {
            eligible_unit_instance_ids,
        } => {
            if choice_index < eligible_unit_instance_ids.len() {
                let target_id = &eligible_unit_instance_ids[choice_index];
                if !crate::action_pipeline::attach_banner_of_command_from_play_area(
                    &mut state.players[player_idx],
                    target_id,
                ) {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "BannerOfCommandAssign: failed to attach Banner of Command from play_area"
                            .into(),
                    ));
                }
            }
            resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
            return Ok(());
        }
        ChoiceResolution::WingsOfNightTarget { .. } => {
            match super::spells::resolve_wings_of_night_choice(
                state,
                player_idx,
                choice_index,
                choice,
                undo.as_deref_mut(),
            )? {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
            }
        }
        ChoiceResolution::BannerOfFearTarget { .. } => {
            match super::spells::resolve_banner_of_fear_choice(
                state,
                player_idx,
                choice_index,
                choice,
                undo.as_deref_mut(),
            )? {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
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
        ChoiceResolution::ReadyUnitsBudgetSelect { .. } => {
            match super::spells::resolve_ready_units_budget_choice(
                state,
                player_idx,
                choice_index,
                choice,
                undo.as_deref_mut(),
            )? {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
            }
        }
        ChoiceResolution::ReadyUnitsForInfluenceSelect { .. } => {
            match super::spells::resolve_ready_units_for_influence_choice(
                state,
                player_idx,
                choice_index,
                choice,
                undo.as_deref_mut(),
            )? {
                None => return Ok(()),
                Some(unhandled) => choice = unhandled,
            }
        }
        ChoiceResolution::MysteriousBoxUse {
            revealed_artifact_id,
        } => {
            // 3 options: 0 = basic (or attach unit-assigned banner), 1 = powered, 2 = skip
            let (used_as, deferred_banner_targets) = if choice_index == 0
                && crate::action_pipeline::is_unit_assigned_banner_artifact(
                    revealed_artifact_id.as_str(),
                ) {
                let eligible_unit_ids = crate::action_pipeline::mysterious_box_banner_eligible_units(
                    state,
                    player_idx,
                    revealed_artifact_id.as_str(),
                );
                if eligible_unit_ids.is_empty() {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InvalidChoiceIndex);
                }
                if state.players[player_idx].mysterious_box_state.is_none() {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "MysteriousBoxBanner: no mysterious_box_state active".into(),
                    ));
                }
                if eligible_unit_ids.len() == 1 {
                    if let Err(msg) = crate::action_pipeline::attach_mysterious_box_as_banner(
                        state,
                        player_idx,
                        &eligible_unit_ids[0],
                    ) {
                        state.players[player_idx].pending.active =
                            Some(ActivePending::Choice(choice));
                        return Err(ResolveChoiceError::InternalError(msg));
                    }
                    (MysteriousBoxUsage::Banner, None)
                } else {
                    (MysteriousBoxUsage::Banner, Some(eligible_unit_ids))
                }
            } else {
                let usage = match choice_index {
                    0 => MysteriousBoxUsage::Basic,
                    1 => MysteriousBoxUsage::Powered,
                    _ => MysteriousBoxUsage::Unused,
                };
                (usage, None)
            };

            if let Some(ref mut box_state) = state.players[player_idx].mysterious_box_state {
                box_state.used_as = used_as;
            }

            if !matches!(used_as, MysteriousBoxUsage::Unused) {
                // Rulebook §5a / UE FAQ S4: Mysterious Box only satisfies the one-card
                // minimum turn requirement when actually used (Basic/Powered/Banner), not when
                // returned unused (`card_play.rs` defers this accounting until here).
                let player = &mut state.players[player_idx];
                player
                    .flags
                    .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
                player.cards_played_this_turn = player.cards_played_this_turn.saturating_add(1);
            }

            if let Some(eligible_unit_ids) = deferred_banner_targets {
                let mut continuation =
                    Vec::with_capacity(choice.continuation.len().saturating_add(1));
                continuation.push(mk_types::pending::ContinuationEntry {
                    effect: CardEffect::GainFame { amount: 1 },
                    source_card_id: source_card_id.clone(),
                });
                continuation.extend(choice.continuation);

                let options = vec![CardEffect::Noop; eligible_unit_ids.len()];
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: choice.card_id,
                        skill_id: choice.skill_id,
                        unit_instance_id: choice.unit_instance_id,
                        options,
                        continuation,
                        movement_bonus_applied: choice.movement_bonus_applied,
                        resolution: ChoiceResolution::MysteriousBoxBannerTarget {
                            eligible_unit_instance_ids: eligible_unit_ids,
                        },
                    }));
                return Ok(());
            }
            // For basic/powered/1-unit banner, fall through to normal queue drain which handles
            // the Compound { [effect, GainFame(1)] }.
        }
        ChoiceResolution::MysteriousBoxBannerTarget {
            eligible_unit_instance_ids,
        } => {
            let Some(target_id) = eligible_unit_instance_ids.get(choice_index).cloned() else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            if let Err(msg) =
                crate::action_pipeline::attach_mysterious_box_as_banner(state, player_idx, &target_id)
            {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(msg));
            }
            resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
            restore_choice_interrupted_turn_start_pending(state, player_idx);
            return Ok(());
        }
        ChoiceResolution::OrbOfTwilightColor { colors } => {
            if let Some(&color) = colors.get(choice_index) {
                if !crate::faction_tokens::flip_source_die_for_orb(state, color) {
                    state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                    return Err(ResolveChoiceError::InternalError(
                        "Orb of Twilight: matching Source die is no longer available".into(),
                    ));
                }
            }
            return Ok(());
        }
        ChoiceResolution::MysticalMapSlot { slots } => {
            let Some(&target_center) = slots.get(choice_index) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            if let Err(err) = crate::movement::execute_explore_with_params(
                state,
                player_idx,
                target_center,
                None,
                crate::faction_tokens::MYSTICAL_MAP_DISTANCE,
                0,
            ) {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(format!(
                    "Mystical Map reveal failed: {err:?}"
                )));
            }
            if let Some(stack) = undo.as_mut() {
                stack.set_checkpoint();
            }
            return Ok(());
        }
        ChoiceResolution::TomeOfRelearningGiveSkill { eligible_skill_ids } => {
            let Some(give_skill_id) = eligible_skill_ids.get(choice_index).cloned() else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            let offer_skill_ids = state.offers.common_skills.clone();
            if offer_skill_ids.is_empty() {
                return Ok(());
            }
            if offer_skill_ids.len() == 1 {
                crate::faction_tokens::execute_tome_of_relearning_swap(
                    state,
                    player_idx,
                    &give_skill_id,
                    &offer_skill_ids[0],
                    undo.as_deref_mut(),
                );
                return Ok(());
            }
            let options = vec![CardEffect::Noop; offer_skill_ids.len()];
            state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id: None,
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::TomeOfRelearningTakeSkill {
                    give_skill_id,
                    offer_skill_ids,
                },
            }));
            return Ok(());
        }
        ChoiceResolution::TomeOfRelearningTakeSkill {
            give_skill_id,
            offer_skill_ids,
        } => {
            let Some(take_skill_id) = offer_skill_ids.get(choice_index).cloned() else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            crate::faction_tokens::execute_tome_of_relearning_swap(
                state,
                player_idx,
                give_skill_id,
                &take_skill_id,
                undo.as_deref_mut(),
            );
            return Ok(());
        }
        ChoiceResolution::MazeUnitSelect {
            hex_coord,
            site_type,
            eligible_unit_indices,
        } => {
            let Some(&unit_idx_opt) = eligible_unit_indices.get(choice_index) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            let chosen_unit_instance_id = unit_idx_opt.and_then(|idx| {
                state.players[player_idx]
                    .units
                    .get(idx)
                    .map(|u| u.instance_id.clone())
            });
            let baseline_move_points = state.players[player_idx].move_points;
            state.players[player_idx].maze_entry = Some(MazeEntryState {
                hex_coord: *hex_coord,
                site_type: *site_type,
                chosen_unit_instance_id,
                baseline_move_points,
            });
            return Ok(());
        }
        ChoiceResolution::PvpBlockEffectTarget {
            kind,
            eligible_unit_ids,
            candidate_unit_ids,
            remaining_burning_destroys,
            follow_up_shield_bash,
        } => {
            if choice_index >= eligible_unit_ids.len() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            }
            let kind = *kind;
            let eligible = eligible_unit_ids.clone();
            let candidates = candidate_unit_ids.clone();
            let remaining_burning_destroys = *remaining_burning_destroys;
            let follow_up = follow_up_shield_bash.clone();
            crate::pvp::resolve_pvp_block_effect_target(
                state,
                player_idx,
                crate::pvp::PvpBlockEffectTargetArgs {
                    kind,
                    eligible_unit_ids: &eligible,
                    candidate_unit_ids: &candidates,
                    remaining_burning_destroys,
                    follow_up_shield_bash: follow_up,
                },
                choice_index,
            )
            .map_err(ResolveChoiceError::InternalError)?;
            return Ok(());
        }
    }

    let movement_bonus_applied = choice.movement_bonus_applied;
    let attribution = if let Some(card_id) = source_card_id.clone() {
        super::continuation::PendingChoiceAttribution::card(card_id)
    } else if let Some(skill_id) = choice.skill_id.clone() {
        super::continuation::PendingChoiceAttribution::skill(skill_id)
    } else if let Some(unit_id) = choice.unit_instance_id.clone() {
        super::continuation::PendingChoiceAttribution::unit(unit_id)
    } else {
        super::continuation::PendingChoiceAttribution::none()
    }
    .with_movement_bonus_applied(movement_bonus_applied);

    // For a unit-originated Bow transformation choice, execute GainAttackBowResolved
    // before any parked continuation so PvP unit delta attribution records only the
    // unit's post-Bow attack contribution.
    if source_card_id.is_none()
        && choice.skill_id.is_none()
        && matches!(chosen_effect, CardEffect::GainAttackBowResolved { .. })
    {
        if let Some(uid) = choice.unit_instance_id {
            let pre_acc = state.players[player_idx].combat_accumulator.attack;
            super::continuation::run_effect(
                state,
                player_idx,
                QueuedEffect {
                    effect: chosen_effect,
                    source_card_id,
                },
                Vec::new(),
                attribution,
                undo.as_deref_mut(),
            );
            let post_acc = state.players[player_idx].combat_accumulator.attack;
            let delta = crate::combat_resolution::attack_accumulator_delta(&pre_acc, &post_acc);
            crate::pvp::record_pvp_unit_attack_delta(state, &uid, delta);
            if !choice.continuation.is_empty() {
                super::continuation::run_continuation(
                    state,
                    player_idx,
                    choice.continuation,
                    super::continuation::PendingChoiceAttribution::none()
                        .with_movement_bonus_applied(movement_bonus_applied),
                    undo,
                );
            }
            restore_choice_interrupted_turn_start_pending(state, player_idx);
            return Ok(());
        }
    }

    // Build a new queue with the chosen option + continuation
    super::continuation::run_effect(
        state,
        player_idx,
        QueuedEffect { effect: chosen_effect, source_card_id },
        choice.continuation,
        attribution,
        undo,
    );
    restore_choice_interrupted_turn_start_pending(state, player_idx);
    Ok(())
}
