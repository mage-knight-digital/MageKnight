//! Unit recruitment, activation, ability resolution, and combat enemy selection.

use metrics::counter;
use mk_data::cards::{CARD_MYSTERIOUS_BOX, CARD_WOUND};
use mk_data::units::UNIT_ALTEM_MAGES;
use mk_types::enums::*;
use mk_types::pending::ActivePending;
use mk_types::state::*;

use mk_types::modifier::ModifierEffect;

use crate::{combat_resolution, commerce, mana};
use crate::unit_eligibility::ready_unit_target_indices;
use crate::undo::UndoStack;

use super::{ApplyError, ApplyResult};
use crate::select_enemy::{
    apply_select_enemy_effects, compute_unit_combat_bonuses, record_unit_attack_or_block,
    select_enemy_eligible_ids,
};
use crate::skills::skills_complex;


// =============================================================================
// Unit recruitment
// =============================================================================

pub(super) fn apply_recruit_unit(
    state: &mut GameState,
    player_idx: usize,
    unit_id: &mk_types::ids::UnitId,
    offer_index: usize,
    influence_cost: u32,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_recruit_unit(
        state,
        player_idx,
        unit_id,
        offer_index,
        influence_cost,
    )
    .map_err(ApplyError::InternalError)?;

    // Reversible: save snapshot only after full validation succeeds
    undo_stack.save(state);

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    let player = &mut state.players[player_idx];
    player.influence_points -= plan.influence_cost;

    let instance_id =
        mk_types::ids::UnitInstanceId::from(format!("unit_{}", state.next_instance_counter));
    state.next_instance_counter += 1;

    let unit = PlayerUnit {
        instance_id,
        unit_id: unit_id.clone(),
        level: plan.level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token: None,
    };

    let inst_id = unit.instance_id.clone();

    // Push unit — ArrayVec panics if over capacity, but validation already checked command_slots.
    state.players[player_idx].units.push(unit);
    counter!("mk_unit_recruited", "unit" => unit_id.as_str().to_string()).increment(1);

    // Bonds of Loyalty: track the bonds unit if this fills the extra slot
    if state.players[player_idx].bonds_of_loyalty_unit_instance_id.is_none()
        && commerce::has_bonds_of_loyalty(&state.players[player_idx])
    {
        let normal_slots = mk_data::levels::get_level_stats(
            state.players[player_idx].level,
        )
        .command_slots as usize;
        if state.players[player_idx].units.len() > normal_slots {
            state.players[player_idx].bonds_of_loyalty_unit_instance_id = Some(inst_id);
        }
    }

    state.players[player_idx]
        .units_recruited_this_interaction
        .push(unit_id.clone());
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN);
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    state.offers.units.remove(plan.offer_index);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


pub(super) fn consume_mana_for_unit(
    state: &mut GameState,
    player_idx: usize,
    color: BasicManaColor,
) -> Result<ManaColor, ApplyError> {
    mana::consume_mana_cost(state, player_idx, ManaColor::from(color)).ok_or_else(|| {
        ApplyError::InternalError(format!("ActivateUnit: cannot afford mana cost {:?}", color))
    })
}

/// Consume black mana (token or usable Source die) for Altem Mages attack modifier.
fn consume_black_mana(
    state: &mut GameState,
    player_idx: usize,
) -> Result<(), ApplyError> {
    mana::consume_mana_cost(state, player_idx, ManaColor::Black)
        .map(|_| ())
        .ok_or_else(|| {
            ApplyError::InternalError(
                "AltemMagesAttackModifier: no black mana available".into(),
            )
        })
}

pub(super) fn apply_activate_unit(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
    ability_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    // Find the unit
    let unit_idx = state.players[player_idx]
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "ActivateUnit: unit '{}' not found",
                unit_instance_id.as_str()
            ))
        })?;

    let (unit_id, unit_state, unit_wounded) = {
        let unit = &state.players[player_idx].units[unit_idx];
        (unit.unit_id.clone(), unit.state, unit.wounded)
    };
    if unit_state != UnitState::Ready || unit_wounded {
        return Err(ApplyError::InternalError(format!(
            "ActivateUnit: unit '{}' is not ready and unwounded",
            unit_instance_id.as_str()
        )));
    }

    let unit_def = mk_data::units::get_unit(unit_id.as_str()).ok_or_else(|| {
        ApplyError::InternalError(format!("ActivateUnit: unknown unit def '{}'", unit_id.as_str()))
    })?;

    if ability_index >= unit_def.abilities.len() {
        return Err(ApplyError::InternalError(format!(
            "ActivateUnit: ability_index {} out of range (unit '{}' has {} abilities)",
            ability_index,
            unit_id.as_str(),
            unit_def.abilities.len()
        )));
    }

    let slot = &unit_def.abilities[ability_index];
    if matches!(slot.ability, mk_data::units::UnitAbility::Other { .. }) {
        return Err(ApplyError::InternalError(
            "ActivateUnit: Other abilities not executable".into(),
        ));
    }

    if let Some(ref combat) = state.combat {
        crate::legal_actions::units::unit_combat_gate(state, player_idx, combat, unit_id.as_str())
            .map_err(|reason| ApplyError::InternalError(format!("ActivateUnit: {reason}")))?;
    }
    if !crate::legal_actions::units::unit_ability_usable_with_own_mana(state, player_idx, slot) {
        return Err(ApplyError::InternalError(format!(
            "ActivateUnit: ability {} on '{}' is not usable now",
            ability_index,
            unit_id.as_str()
        )));
    }

    undo_stack.save(state);

    execute_unit_ability(
        state,
        player_idx,
        UnitAbilityActor {
            instance_id: unit_instance_id,
            unit_idx: Some(unit_idx),
            unit_id: unit_id.as_str(),
        },
        slot,
        Some(undo_stack),
    )?;

    // Mark unit spent
    state.players[player_idx].units[unit_idx].state = UnitState::Spent;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// The unit whose ability is being used.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnitAbilityActor<'a> {
    /// Instance id recorded on pendings and modifiers the ability creates.
    pub instance_id: &'a mk_types::ids::UnitInstanceId,
    /// Index into the player's units, or `None` for a unit that stays in the
    /// Unit Offer (Call to Arms) and so has no army slot.
    pub unit_idx: Option<usize>,
    pub unit_id: &'a str,
}

/// Pay for and apply one unit ability, without validating or spending the unit.
///
/// Callers check the ability is usable first (`unit_ability_usable_now`,
/// directly or via `unit_ability_usable_with_own_mana`) and handle the unit's
/// own state: `apply_activate_unit` spends a recruited unit,
/// while Call to Arms leaves the offered unit where it is. Abilities that
/// pause for a choice install their pending and return.
pub(crate) fn execute_unit_ability(
    state: &mut GameState,
    player_idx: usize,
    actor: UnitAbilityActor<'_>,
    slot: &mk_data::units::UnitAbilitySlot,
    undo_stack: Option<&mut UndoStack>,
) -> Result<(), ApplyError> {
    let unit_instance_id = actor.instance_id;
    // Modifier sources only record which unit created them. A borrowed unit has
    // no army slot, so it falls back to index 0 like `apply_select_enemy_effects`.
    let source_unit_index = actor.unit_idx.unwrap_or(0) as u32;

    // Consume mana if needed
    if let Some(color) = slot.mana_cost {
        let consumed_color = consume_mana_for_unit(state, player_idx, color)?;
        // Mana Enhancement trigger on mana-powered unit activation
        crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed_color);
    }

    // Compute UnitCombatBonus, UnitAttackBonus, and UnitBlockBonus from active modifiers
    let (unit_attack_bonus, unit_block_bonus) =
        compute_unit_combat_bonuses(state, player_idx, actor.unit_idx, unit_instance_id);

    // Apply the ability effect
    use mk_data::units::UnitAbility;
    match slot.ability {
        UnitAbility::Attack { value, element } => {
            let boosted = (value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Melee, element);
            record_unit_attack_or_block(state, player_idx, unit_instance_id);
        }
        UnitAbility::Block { value, element } => {
            let boosted = (value as i32 + unit_block_bonus).max(0) as u32;
            let acc = &mut state.players[player_idx].combat_accumulator;
            acc.block += boosted;
            add_to_elemental(&mut acc.block_elements, element, boosted);
            record_unit_attack_or_block(state, player_idx, unit_instance_id);
        }
        UnitAbility::RangedAttack { value, element } => {
            let boosted = (value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Ranged, element);
            record_unit_attack_or_block(state, player_idx, unit_instance_id);
        }
        UnitAbility::SiegeAttack { value, element } => {
            let boosted = (value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Siege, element);
            record_unit_attack_or_block(state, player_idx, unit_instance_id);
        }
        UnitAbility::Move { value } => {
            state.players[player_idx].move_points += value;
        }
        UnitAbility::Influence { value } => {
            state.players[player_idx].influence_points += value;
        }
        UnitAbility::Heal { value } => {
            let player = &mut state.players[player_idx];
            let wound_count = player
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count() as u32;
            let to_heal = value.min(wound_count);
            let mut healed = 0u32;
            player.hand.retain(|c| {
                if healed < to_heal && c.as_str() == CARD_WOUND {
                    healed += 1;
                    false
                } else {
                    true
                }
            });
            player.healing_points += value.saturating_sub(to_heal);
            player.wounds_healed_from_hand_this_turn += healed;

            // Hook: Golden Grail powered — draw 1 card per wound healed from hand this turn
            if healed > 0
                && crate::effect_queue::has_golden_grail_draw_on_heal(
                    &state.active_modifiers,
                    &state.players[player_idx].id,
                )
            {
                let player = &mut state.players[player_idx];
                let draw_count = (healed as usize).min(player.deck.len());
                let drawn: Vec<mk_types::ids::CardId> = player.deck.drain(..draw_count).collect();
                player.hand.extend(drawn);
                if draw_count > 0 {
                    if let Some(undo) = undo_stack {
                        undo.set_checkpoint();
                    }
                }
            }
        }
        UnitAbility::GainMana { color } => {
            state.players[player_idx].pure_mana.push(ManaToken {
                color: ManaColor::from(color),
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
        }
        UnitAbility::GainCrystal { color } => {
            mana::gain_crystal(&mut state.players[player_idx], color);
        }
        UnitAbility::GainManaAndCrystal { color } => {
            state.players[player_idx].pure_mana.push(ManaToken {
                color: ManaColor::from(color),
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            mana::gain_crystal(&mut state.players[player_idx], color);
        }
        UnitAbility::AttackWithRepCost { value, element, rep_change } => {
            let boosted = (value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Melee, element);
            let new_rep = (state.players[player_idx].reputation as i16 + rep_change as i16)
                .clamp(-7, 7) as i8;
            state.players[player_idx].reputation = new_rep;
            record_unit_attack_or_block(state, player_idx, unit_instance_id);
        }
        UnitAbility::InfluenceWithRepCost { value, rep_change } => {
            state.players[player_idx].influence_points += value;
            let new_rep = (state.players[player_idx].reputation as i16 + rep_change as i16)
                .clamp(-7, 7) as i8;
            state.players[player_idx].reputation = new_rep;
        }
        UnitAbility::MoveOrInfluence { value } => {
            use mk_types::pending::{ActivePending, UnitAbilityChoiceOption};
            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options: vec![
                        UnitAbilityChoiceOption::GainMove { value },
                        UnitAbilityChoiceOption::GainInfluence { value },
                    ],
                    wound_self: false,
                    remaining_choices: 0,
                });
        }
        UnitAbility::AttackOrBlockWoundSelf { value, element } => {
            use mk_types::pending::{ActivePending, UnitAbilityChoiceOption};
            let option = match state.combat.as_ref().map(|c| c.phase) {
                Some(CombatPhase::Attack) => UnitAbilityChoiceOption::GainAttack { value, element },
                Some(CombatPhase::Block) => UnitAbilityChoiceOption::GainBlock { value, element },
                other => {
                    return Err(ApplyError::InternalError(format!(
                        "ActivateUnit: AttackOrBlockWoundSelf not usable in phase {:?}",
                        other
                    )));
                }
            };
            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options: vec![option],
                    wound_self: true,
                    remaining_choices: 0,
                });
        }
        UnitAbility::ReadyUnit { max_level } => {
            let eligible = ready_unit_target_indices(&state.players[player_idx].units, max_level);

            match eligible.len() {
                0 => {
                    // No eligible units — should not reach here due to enumeration guard
                }
                1 => {
                    // Auto-ready the single eligible unit
                    let target_idx = eligible[0];
                    state.players[player_idx].units[target_idx].state = UnitState::Ready;
                }
                _ => {
                    use mk_types::pending::ActivePending;
                    use mk_types::effect::CardEffect;
                    use mk_types::pending::{ChoiceResolution, PendingChoice};
                    // Multiple eligible — present choice via existing ReadyUnitTarget mechanism
                    let options: Vec<CardEffect> =
                        eligible.iter().map(|_| CardEffect::Noop).collect();
                    state.players[player_idx].pending.active =
                        Some(ActivePending::Choice(PendingChoice {
                            card_id: None,
                            skill_id: None,
                            unit_instance_id: Some(unit_instance_id.clone()),
                            options,
                            continuation: vec![],
                            movement_bonus_applied: false,
                            resolution: ChoiceResolution::ReadyUnitTarget {
                                eligible_unit_indices: eligible,
                            },
                        }));
                }
            }
        }
        UnitAbility::SelectCombatEnemy(template) => {
            apply_select_combat_enemy_activation(
                state, player_idx, unit_instance_id, template,
            )?;
        }
        UnitAbility::CoordinatedFire { ranged_value, element, unit_attack_bonus: coordinated_bonus } => {
            // Add ranged attack to accumulator (respects modifiers)
            let boosted = (ranged_value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Ranged, element);

            // Add UnitAttackBonus modifier for other units
            use mk_types::modifier::{
                ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            };
            let player_id = state.players[player_idx].id.clone();
            crate::modifiers::push_modifier(
                state,
                player_idx,
                "mod",
                ModifierSource::Unit {
                    unit_index: source_unit_index,
                    player_id,
                },
                ModifierDuration::Combat,
                ModifierScope::AllUnits,
                ModifierEffect::UnitAttackBonus {
                    amount: coordinated_bonus,
                    exclude_unit_instance_id: Some(unit_instance_id.clone()),
                },
            );
            record_unit_attack_or_block(state, player_idx, unit_instance_id);
        }
        UnitAbility::GrantAllResistances => {
            use mk_types::modifier::{
                ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
            };
            let player_id = state.players[player_idx].id.clone();
            crate::modifiers::push_modifier(
                state,
                player_idx,
                "mod",
                ModifierSource::Unit {
                    unit_index: source_unit_index,
                    player_id,
                },
                ModifierDuration::Turn,
                ModifierScope::AllUnits,
                ModifierEffect::GrantResistances {
                    resistances: vec![
                        ResistanceElement::Physical,
                        ResistanceElement::Fire,
                        ResistanceElement::Ice,
                    ],
                },
            );
        }
        UnitAbility::MoveWithTerrainReduction { move_value, terrain_reductions } => {
            state.players[player_idx].move_points += move_value;
            // Push terrain cost reduction modifiers
            use mk_types::modifier::{
                ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
                TerrainOrAll,
            };
            let player_id = state.players[player_idx].id.clone();
            for &(terrain, amount, minimum) in terrain_reductions {
                crate::modifiers::push_modifier(
                    state,
                    player_idx,
                    "mod",
                    ModifierSource::Unit {
                        unit_index: source_unit_index,
                        player_id: player_id.clone(),
                    },
                    ModifierDuration::Turn,
                    ModifierScope::SelfScope,
                    ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(terrain),
                        amount,
                        minimum,
                        replace_cost: None,
                        coordinate: None,
                    },
                );
            }
        }
        UnitAbility::MoveWithExtendedExplore { move_value } => {
            state.players[player_idx].move_points += move_value;
            // Push ExtendedExplore rule override modifier for the rest of the turn
            use mk_types::modifier::{
                ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
                RuleOverride,
            };
            let player_id = state.players[player_idx].id.clone();
            crate::modifiers::push_modifier(
                state,
                player_idx,
                "mod",
                ModifierSource::Unit {
                    unit_index: source_unit_index,
                    player_id,
                },
                ModifierDuration::Turn,
                ModifierScope::SelfScope,
                ModifierEffect::RuleOverride { rule: RuleOverride::ExtendedExplore },
            );
        }
        UnitAbility::GainManaChoose { count } => {
            use mk_types::pending::UnitAbilityChoiceOption;
            let options = vec![
                UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::Red },
                UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::Blue },
                UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::Green },
                UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::White },
            ];
            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options,
                    wound_self: false,
                    remaining_choices: count.saturating_sub(1),
                });
        }
        UnitAbility::AltemMagesColdFire { base, blue_value, red_value, both_value } => {
            use mk_types::pending::{UnitAbilityChoiceOption, AltemMagesManaScaling};

            let can_blue = mana::can_afford_basic_mana(state, player_idx, BasicManaColor::Blue);
            let can_red = mana::can_afford_basic_mana(state, player_idx, BasicManaColor::Red);
            let can_both = can_blue
                && can_red
                && mana::can_afford_mana_costs(
                    state,
                    player_idx,
                    &[ManaColor::Blue, ManaColor::Red],
                );

            let mut options = vec![
                UnitAbilityChoiceOption::GainColdFireAttack { value: base, mana_cost: AltemMagesManaScaling::Free },
                UnitAbilityChoiceOption::GainColdFireBlock { value: base, mana_cost: AltemMagesManaScaling::Free },
            ];
            if can_blue {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack { value: blue_value, mana_cost: AltemMagesManaScaling::Blue });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock { value: blue_value, mana_cost: AltemMagesManaScaling::Blue });
            }
            if can_red {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack { value: red_value, mana_cost: AltemMagesManaScaling::Red });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock { value: red_value, mana_cost: AltemMagesManaScaling::Red });
            }
            if can_both {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack { value: both_value, mana_cost: AltemMagesManaScaling::Both });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock { value: both_value, mana_cost: AltemMagesManaScaling::Both });
            }

            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options,
                    wound_self: false,
                    remaining_choices: 0,
                });
        }
        UnitAbility::AltemMagesAttackModifier => {
            use mk_types::pending::UnitAbilityChoiceOption;
            // Consume black mana first
            consume_black_mana(state, player_idx)?;

            let options = vec![
                UnitAbilityChoiceOption::TransformAttacksToColdFire,
                UnitAbilityChoiceOption::AddSiegeToAllAttacks,
            ];
            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options,
                    wound_self: false,
                    remaining_choices: 0,
                });
        }
        UnitAbility::ScoutPeek { distance, fame_bonus } => {
            let options = collect_scout_peek_targets(state, player_idx, distance, fame_bonus);
            if options.is_empty() {
                return Err(ApplyError::InternalError(
                    "ActivateUnit: ScoutPeek has no valid targets".into(),
                ));
            }
            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options,
                    wound_self: false,
                    remaining_choices: 0,
                });
        }
        UnitAbility::Other { .. } => {
            return Err(ApplyError::InternalError(
                "ActivateUnit: Other abilities not executable".into(),
            ));
        }
    }

    // Consume Heroes assault payment credit and mark Dueling unit involvement
    if let Some(ref mut combat) = state.combat {
        if combat_resolution::unit_requires_heroes_assault_payment(combat, actor.unit_id) {
            combat.paid_heroes_assault_influence = false;
        }
        skills_complex::mark_dueling_unit_involvement(state, player_idx);
    }

    Ok(())
}


/// Resolve a UnitAbilityChoice pending.
pub(super) fn apply_resolve_unit_ability_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    is_cross_player_action: bool,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let result = resolve_unit_ability_choice_option(
        state,
        player_idx,
        choice_index,
        is_cross_player_action,
        undo_stack,
    )?;
    // A borrowed (Call to Arms) ability parks the casting card's remaining
    // effects behind its choice; resume them once no choice is left.
    crate::effect_queue::continuation::resume_custom_pending(state, player_idx, Some(undo_stack));
    Ok(result)
}

fn resolve_unit_ability_choice_option(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    is_cross_player_action: bool,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    // Validate before saving undo or taking the pending so rejected choices leave both intact.
    let combat_phase = state.combat.as_ref().map(|c| c.phase);
    let chosen = match state.players[player_idx].pending.active.as_ref() {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => {
            let option = *options.get(choice_index).ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UnitAbilityChoice: invalid choice_index {} (options len {})",
                    choice_index,
                    options.len()
                ))
            })?;
            if !crate::legal_actions::units::unit_ability_choice_option_allowed(
                &option,
                combat_phase,
            ) {
                return Err(ApplyError::InternalError(format!(
                    "UnitAbilityChoice: option {:?} is not allowed in combat phase {:?}",
                    option, combat_phase
                )));
            }
            option
        }
        Some(_) => {
            return Err(ApplyError::InternalError(
                "Expected UnitAbilityChoice pending".into(),
            ));
        }
        None => {
            return Err(ApplyError::InternalError("No active pending".into()));
        }
    };

    super::choices::record_choice_undo(state, is_cross_player_action, undo_stack);

    let Some(ActivePending::UnitAbilityChoice {
        unit_instance_id,
        wound_self,
        remaining_choices,
        ..
    }) = state.players[player_idx].pending.active.take()
    else {
        unreachable!("ActivePending::UnitAbilityChoice validated above");
    };

    let unit_idx = state.players[player_idx]
        .units
        .iter()
        .position(|u| u.instance_id == unit_instance_id);
    let (unit_attack_bonus, unit_block_bonus) =
        compute_unit_combat_bonuses(state, player_idx, unit_idx, &unit_instance_id);

    // Apply the chosen option
    use mk_types::pending::UnitAbilityChoiceOption;
    match chosen {
        UnitAbilityChoiceOption::GainMove { value } => {
            state.players[player_idx].move_points += value;
        }
        UnitAbilityChoiceOption::GainInfluence { value } => {
            state.players[player_idx].influence_points += value;
        }
        UnitAbilityChoiceOption::GainAttack { value, element } => {
            let boosted = (value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Melee, element);
            record_unit_attack_or_block(state, player_idx, &unit_instance_id);
        }
        UnitAbilityChoiceOption::GainBlock { value, element } => {
            let boosted = (value as i32 + unit_block_bonus).max(0) as u32;
            let acc = &mut state.players[player_idx].combat_accumulator;
            acc.block += boosted;
            add_to_elemental(&mut acc.block_elements, element, boosted);
            record_unit_attack_or_block(state, player_idx, &unit_instance_id);
        }
        UnitAbilityChoiceOption::GainManaToken { color } => {
            state.players[player_idx].pure_mana.push(ManaToken {
                color: ManaColor::from(color),
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            });
            // If more choices remain, create another mana choice pending
            if remaining_choices > 0 {
                state.players[player_idx].pending.active =
                    Some(ActivePending::UnitAbilityChoice {
                        unit_instance_id,
                        options: vec![
                            UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::Red },
                            UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::Blue },
                            UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::Green },
                            UnitAbilityChoiceOption::GainManaToken { color: BasicManaColor::White },
                        ],
                        wound_self: false,
                        remaining_choices: remaining_choices - 1,
                    });
                return Ok(ApplyResult {
                    needs_reenumeration: true,
                    game_ended: false,
                    events: Vec::new(),
                });
            }
        }
        UnitAbilityChoiceOption::GainColdFireAttack { value, mana_cost } => {
            consume_altem_mana(state, player_idx, mana_cost)?;
            let boosted = (value as i32 + unit_attack_bonus).max(0) as u32;
            apply_attack_with_modifiers(state, player_idx, boosted, CombatType::Melee, Element::ColdFire);
            record_unit_attack_or_block(state, player_idx, &unit_instance_id);
        }
        UnitAbilityChoiceOption::GainColdFireBlock { value, mana_cost } => {
            consume_altem_mana(state, player_idx, mana_cost)?;
            let boosted = (value as i32 + unit_block_bonus).max(0) as u32;
            let acc = &mut state.players[player_idx].combat_accumulator;
            acc.block += boosted;
            add_to_elemental(&mut acc.block_elements, Element::ColdFire, boosted);
            record_unit_attack_or_block(state, player_idx, &unit_instance_id);
        }
        UnitAbilityChoiceOption::TransformAttacksToColdFire => {
            push_combat_modifier(state, player_idx, ModifierEffect::TransformAttacksColdFire);
        }
        UnitAbilityChoiceOption::AddSiegeToAllAttacks => {
            push_combat_modifier(state, player_idx, ModifierEffect::AddSiegeToAttacks);
        }
        UnitAbilityChoiceOption::ScoutPeekHex { coord, enemy_index, fame_bonus } => {
            let res = resolve_scout_peek_hex(
                state,
                player_idx,
                coord,
                enemy_index,
                fame_bonus,
                &unit_instance_id,
            )?;
            undo_stack.set_checkpoint();
            return Ok(res);
        }
        UnitAbilityChoiceOption::ScoutPeekPile { color, fame_bonus } => {
            let res = resolve_scout_peek_pile(
                state,
                player_idx,
                color,
                fame_bonus,
                &unit_instance_id,
            )?;
            undo_stack.set_checkpoint();
            return Ok(res);
        }
    }

    // Wound the unit if needed (AttackOrBlockWoundSelf)
    if wound_self {
        if let Some(unit) = state.players[player_idx]
            .units
            .iter_mut()
            .find(|u| u.instance_id == unit_instance_id)
        {
            unit.wounded = true;
        }
    }

    // No event here — the ChoiceResolved event emitted by the ResolveChoice
    // handler in mod.rs carries the description of the chosen option.
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

// =============================================================================
// SelectCombatEnemy activation + resolution
// =============================================================================

/// Activate a SelectCombatEnemy ability: filter eligible enemies, auto-resolve or create pending.
pub(super) fn apply_select_combat_enemy_activation(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
    template: mk_types::pending::SelectEnemyTemplate,
) -> Result<(), ApplyError> {
    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?;

    let eligible_ids = select_enemy_eligible_ids(state, player_idx, combat, &template);

    match eligible_ids.len() {
        0 => {
            // Usability requires a target, so this only happens if the
            // combat changed between enumeration and activation.
        }
        1 => {
            // Auto-resolve with the single eligible enemy
            let uid_opt = Some(unit_instance_id.clone());
            apply_select_enemy_effects(state, player_idx, &uid_opt, &eligible_ids[0], &template)?;
        }
        _ => {
            // Multiple eligible — create pending
            state.players[player_idx].pending.active =
                Some(ActivePending::SelectCombatEnemy {
                    unit_instance_id: Some(unit_instance_id.clone()),
                    eligible_enemy_ids: eligible_ids,
                    template,
                    continuation: Vec::new(),
                });
        }
    }

    Ok(())
}


/// Resolve a SelectCombatEnemy pending choice.
pub(super) fn apply_resolve_select_enemy(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    is_cross_player_action: bool,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    match state.players[player_idx].pending.active.as_ref() {
        Some(ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        }) => {
            if choice_index >= eligible_enemy_ids.len() {
                return Err(ApplyError::InternalError(format!(
                    "SelectCombatEnemy: invalid choice_index {} (eligible len {})",
                    choice_index,
                    eligible_enemy_ids.len()
                )));
            }
        }
        Some(_) => {
            return Err(ApplyError::InternalError(
                "Expected SelectCombatEnemy pending".into(),
            ));
        }
        None => {
            return Err(ApplyError::InternalError("No active pending".into()));
        }
    }

    super::choices::record_choice_undo(state, is_cross_player_action, undo_stack);

    let Some(ActivePending::SelectCombatEnemy {
        unit_instance_id,
        eligible_enemy_ids,
        template,
        continuation,
    }) = state.players[player_idx].pending.active.take()
    else {
        unreachable!("ActivePending::SelectCombatEnemy validated above");
    };

    let enemy_id = &eligible_enemy_ids[choice_index];
    apply_select_enemy_effects(state, player_idx, &unit_instance_id, enemy_id, &template)?;

    let attribution = unit_instance_id
        .map(crate::effect_queue::continuation::PendingChoiceAttribution::unit)
        .unwrap_or_else(crate::effect_queue::continuation::PendingChoiceAttribution::none);
    crate::effect_queue::continuation::run_continuation(
        state, player_idx, continuation, attribution, Some(undo_stack),
    );

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Consume mana for Altem Mages ColdFire ability based on the scaling tier.
fn consume_altem_mana(
    state: &mut GameState,
    player_idx: usize,
    scaling: mk_types::pending::AltemMagesManaScaling,
) -> Result<(), ApplyError> {
    use mk_types::pending::AltemMagesManaScaling;
    match scaling {
        AltemMagesManaScaling::Free => Ok(()),
        AltemMagesManaScaling::Blue => {
            consume_mana_for_unit(state, player_idx, BasicManaColor::Blue)?;
            Ok(())
        }
        AltemMagesManaScaling::Red => {
            consume_mana_for_unit(state, player_idx, BasicManaColor::Red)?;
            Ok(())
        }
        AltemMagesManaScaling::Both => {
            mana::consume_mana_costs(state, player_idx, &[ManaColor::Blue, ManaColor::Red])
                .map(|_| ())
                .ok_or_else(|| {
                    ApplyError::InternalError(
                        "AltemMagesColdFire: cannot afford both Blue and Red mana".into(),
                    )
                })
        }
    }
}

/// Push a Combat-duration modifier for the current player (Altem Mages abilities).
fn push_combat_modifier(
    state: &mut GameState,
    player_idx: usize,
    effect: mk_types::modifier::ModifierEffect,
) {
    use mk_types::modifier::{ModifierDuration, ModifierScope, ModifierSource};
    let player_id = state.players[player_idx].id.clone();
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "mod",
        ModifierSource::Card {
            card_id: mk_types::ids::CardId::from(UNIT_ALTEM_MAGES),
            player_id,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        effect,
    );
}

/// Apply attack to accumulator, respecting TransformAttacksColdFire and AddSiegeToAttacks modifiers.
pub(crate) fn apply_attack_with_modifiers(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
) {
    use mk_types::modifier::ModifierEffect;
    let player_id = &state.players[player_idx].id;

    let has_coldfire_transform = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| matches!(&m.effect, ModifierEffect::TransformAttacksColdFire));
    let has_siege_add = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| matches!(&m.effect, ModifierEffect::AddSiegeToAttacks));

    let effective_element = if has_coldfire_transform { Element::ColdFire } else { element };

    let acc = &mut state.players[player_idx].combat_accumulator.attack;
    match combat_type {
        CombatType::Melee => {
            acc.normal += amount;
            add_to_elemental(&mut acc.normal_elements, effective_element, amount);
        }
        CombatType::Ranged => {
            acc.ranged += amount;
            add_to_elemental(&mut acc.ranged_elements, effective_element, amount);
        }
        CombatType::Siege => {
            acc.siege += amount;
            add_to_elemental(&mut acc.siege_elements, effective_element, amount);
        }
    }

    // AddSiegeToAttacks: also add same amount to siege pool
    if has_siege_add {
        let acc = &mut state.players[player_idx].combat_accumulator.attack;
        acc.siege += amount;
        add_to_elemental(&mut acc.siege_elements, effective_element, amount);
    }
}

/// Helper to add elemental damage values.
pub(super) fn add_to_elemental(ev: &mut ElementalValues, element: Element, amount: u32) {
    match element {
        Element::Physical => ev.physical += amount,
        Element::Fire => ev.fire += amount,
        Element::Ice => ev.ice += amount,
        Element::ColdFire => ev.cold_fire += amount,
    }
}

// =============================================================================
// Scout Peek helpers
// =============================================================================

/// Collect all valid ScoutPeek targets for the given player within distance.
fn collect_scout_peek_targets(
    state: &GameState,
    player_idx: usize,
    distance: u32,
    fame_bonus: u32,
) -> Vec<mk_types::pending::UnitAbilityChoiceOption> {
    use mk_types::pending::UnitAbilityChoiceOption;

    let player_pos = match state.players[player_idx].position {
        Some(p) => p,
        None => return Vec::new(),
    };

    let mut options = Vec::new();

    // 1. Face-down enemies on map hexes within distance
    for hex_state in state.map.hexes.values() {
        if player_pos.distance(hex_state.coord) > distance {
            continue;
        }
        for (enemy_index, hex_enemy) in hex_state.enemies.iter().enumerate() {
            if !hex_enemy.is_revealed {
                options.push(UnitAbilityChoiceOption::ScoutPeekHex {
                    coord: hex_state.coord,
                    enemy_index,
                    fame_bonus,
                });
            }
        }
    }

    // 2. Non-empty enemy draw piles
    use mk_types::enums::EnemyColor;
    for &color in &[
        EnemyColor::Green, EnemyColor::Gray, EnemyColor::Brown,
        EnemyColor::Violet, EnemyColor::White, EnemyColor::Red,
    ] {
        if !mk_data::enemy_piles::get_draw_pile(&state.enemy_tokens, color).is_empty() {
            options.push(UnitAbilityChoiceOption::ScoutPeekPile { color, fame_bonus });
        }
    }

    options
}

/// Resolve ScoutPeekHex: peek at face-down enemy on map, push ScoutFameBonus modifier.
fn resolve_scout_peek_hex(
    state: &mut GameState,
    player_idx: usize,
    coord: mk_types::hex::HexCoord,
    enemy_index: usize,
    fame_bonus: u32,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    let hex_state = state.map.hexes.get(&coord.key())
        .ok_or_else(|| ApplyError::InternalError("ScoutPeekHex: invalid hex".into()))?;

    let hex_enemy = hex_state.enemies.get(enemy_index)
        .ok_or_else(|| ApplyError::InternalError("ScoutPeekHex: invalid enemy index".into()))?;

    let enemy_id = mk_data::enemy_piles::enemy_id_from_token(&hex_enemy.token_id);

    // Do NOT reveal the token on the map — private peek only
    push_scout_fame_bonus_modifier(state, player_idx, unit_instance_id, vec![enemy_id], fame_bonus);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Resolve ScoutPeekPile: peek at top of enemy draw pile, push ScoutFameBonus modifier.
fn resolve_scout_peek_pile(
    state: &mut GameState,
    player_idx: usize,
    color: mk_types::enums::EnemyColor,
    fame_bonus: u32,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    let draw_pile = mk_data::enemy_piles::get_draw_pile(&state.enemy_tokens, color);

    let token_id = draw_pile.first()
        .ok_or_else(|| ApplyError::InternalError("ScoutPeekPile: empty draw pile".into()))?;

    let enemy_id = mk_data::enemy_piles::enemy_id_from_token(token_id);

    push_scout_fame_bonus_modifier(state, player_idx, unit_instance_id, vec![enemy_id], fame_bonus);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Push a ScoutFameBonus modifier onto active_modifiers.
fn push_scout_fame_bonus_modifier(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
    revealed_enemy_ids: Vec<String>,
    fame_bonus: u32,
) {
    use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};

    let player_id = state.players[player_idx].id.clone();

    // Find unit index from instance_id
    let unit_idx = state.players[player_idx].units.iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .unwrap_or(0);

    crate::modifiers::push_modifier(
        state,
        player_idx,
        "mod",
        ModifierSource::Unit {
            unit_index: unit_idx as u32,
            player_id,
        },
        ModifierDuration::Turn,
        ModifierScope::SelfScope,
        ModifierEffect::ScoutFameBonus {
            revealed_enemy_ids,
            fame: fame_bonus,
        },
    );
}

/// Detach every banner attached to `unit_instance_id` and return physical banner
/// cards to `player.discard`. Temporary Mysterious Box attachments leave the
/// physical `mysterious_box` card in `play_area` for end-of-turn cleanup.
pub(super) fn detach_banners_for_unit(
    player: &mut PlayerState,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) {
    let mut i = 0;
    while i < player.attached_banners.len() {
        if player.attached_banners[i].unit_instance_id == *unit_instance_id {
            let removed = player.attached_banners.remove(i);
            if removed.banner_id.as_str() != CARD_MYSTERIOUS_BOX {
                player.discard.push(removed.banner_id);
            }
        } else {
            i += 1;
        }
    }
}

/// Remove a destroyed or disbanded unit and reconcile unit-bound state
/// (Bonds of Loyalty, attached banners returned to discard, and `OneUnit`
/// modifier indices).
pub(super) fn remove_player_unit(state: &mut GameState, player_idx: usize, unit_idx: usize) {
    let owner_id = {
        let player = &mut state.players[player_idx];
        let removed = player.units.remove(unit_idx);
        if player
            .bonds_of_loyalty_unit_instance_id
            .as_ref()
            .is_some_and(|id| id == &removed.instance_id)
        {
            player.bonds_of_loyalty_unit_instance_id = None;
        }
        detach_banners_for_unit(player, &removed.instance_id);
        player.id.clone()
    };
    crate::modifiers::reindex_unit_modifiers_on_destroy(
        &mut state.active_modifiers,
        &owner_id,
        unit_idx,
    );
}

