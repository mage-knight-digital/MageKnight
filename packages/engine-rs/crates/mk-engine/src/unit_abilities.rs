//! Shared unit ability execution for recruited units and Call to Arms.

use mk_types::enums::*;
use mk_types::ids::UnitInstanceId;
use mk_types::pending::ActivePending;
use mk_types::state::*;

use crate::action_result::ApplyError;
use crate::combat::{add_to_elemental, apply_attack_with_modifiers};
use crate::select_enemy::{
    apply_select_enemy_effects, compute_unit_combat_bonuses, record_unit_attack_or_block,
    select_enemy_eligible_ids,
};
use crate::skills::skills_complex;
use crate::undo::UndoStack;
use crate::unit_eligibility::ready_unit_target_indices;
use crate::{combat_resolution, mana};

/// Consume one mana of `color` for a unit ability activation.
pub(crate) fn consume_mana_for_unit(
    state: &mut GameState,
    player_idx: usize,
    color: BasicManaColor,
) -> Result<ManaColor, ApplyError> {
    mana::consume_mana_cost(state, player_idx, ManaColor::from(color)).ok_or_else(|| {
        ApplyError::InternalError(format!("ActivateUnit: cannot afford mana cost {:?}", color))
    })
}

/// Consume black mana (token or usable Source die) for Altem Mages attack modifier.
fn consume_black_mana(state: &mut GameState, player_idx: usize) -> Result<(), ApplyError> {
    mana::consume_mana_cost(state, player_idx, ManaColor::Black)
        .map(|_| ())
        .ok_or_else(|| {
            ApplyError::InternalError("AltemMagesAttackModifier: no black mana available".into())
        })
}

/// The unit whose ability is being used.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnitAbilityActor<'a> {
    /// Instance id recorded on pendings and modifiers the ability creates.
    pub instance_id: &'a UnitInstanceId,
    /// Index into the player's units, or `None` for a unit that stays in the
    /// Unit Offer (Call to Arms) and so has no army slot.
    pub unit_idx: Option<usize>,
    pub unit_id: &'a str,
}

/// Apply a unit attack (base `value` + `unit_attack_bonus` + one-shot `LeadershipBonus`),
/// respecting attack modifiers and recording Banner of Glory unit participation.
pub(crate) fn apply_unit_attack(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
    value: u32,
    unit_attack_bonus: i32,
    combat_type: CombatType,
    element: Element,
) {
    let leadership_bonus = match combat_type {
        CombatType::Melee => crate::modifiers::consume_leadership_bonus(
            state,
            player_idx,
            mk_types::modifier::LeadershipBonusType::Attack,
        ),
        CombatType::Ranged => crate::modifiers::consume_leadership_bonus(
            state,
            player_idx,
            mk_types::modifier::LeadershipBonusType::RangedAttack,
        ),
        CombatType::Siege => 0,
    };
    let pvp_atk_mod = state.players[player_idx]
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .and_then(|unit_idx| {
            combat_resolution::pvp_unit_attack_modifier(state, player_idx, unit_idx)
        });
    let mut boosted = value as i32 + unit_attack_bonus + leadership_bonus;
    if let Some((delta, floor)) = pvp_atk_mod {
        boosted = (boosted + delta).max(floor as i32);
    } else {
        boosted = boosted.max(0);
    }
    let boosted = boosted as u32;
    if let Some(options) =
        crate::effect_queue::bow_transformation_options(state, player_idx, boosted, combat_type, element)
    {
        record_unit_attack_or_block(state, player_idx, unit_instance_id);
        state.players[player_idx].pending.active =
            Some(ActivePending::Choice(mk_types::pending::PendingChoice {
                card_id: None,
                skill_id: None,
                unit_instance_id: Some(unit_instance_id.clone()),
                options,
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: mk_types::pending::ChoiceResolution::Standard,
            }));
        return;
    }
    let pre_acc = state.players[player_idx].combat_accumulator.attack;
    apply_attack_with_modifiers(state, player_idx, boosted, combat_type, element);
    let post_acc = state.players[player_idx].combat_accumulator.attack;
    let delta = combat_resolution::attack_accumulator_delta(&pre_acc, &post_acc);
    record_unit_attack_or_block(state, player_idx, unit_instance_id);
    crate::pvp::record_pvp_unit_attack_delta(state, unit_instance_id, delta);
}

/// Apply a unit block (base `value` + `unit_block_bonus` + one-shot `LeadershipBonus`),
/// recording Banner of Glory unit participation.
pub(crate) fn apply_unit_block(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
    value: u32,
    unit_block_bonus: i32,
    element: Element,
) {
    let leadership_bonus = crate::modifiers::consume_leadership_bonus(
        state,
        player_idx,
        mk_types::modifier::LeadershipBonusType::Block,
    );
    let boosted = (value as i32 + unit_block_bonus + leadership_bonus).max(0) as u32;
    let acc = &mut state.players[player_idx].combat_accumulator;
    acc.block += boosted;
    add_to_elemental(&mut acc.block_elements, element, boosted);
    record_unit_attack_or_block(state, player_idx, unit_instance_id);
    crate::pvp::record_pvp_blocking_unit(state, unit_instance_id);
}

/// Apply the canonical primary stat effect of a unit ability before any
/// ability-specific modifiers, reputation adjustments, or pending choices.
fn apply_unit_stat_effect(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
    stat_effect: mk_data::units::UnitAbilityStatEffect,
    unit_attack_bonus: i32,
    unit_block_bonus: i32,
    undo_stack: Option<&mut UndoStack>,
) {
    use mk_data::units::UnitAbilityStatEffect;
    match stat_effect {
        UnitAbilityStatEffect::Attack {
            value,
            combat_type,
            element,
        } => {
            apply_unit_attack(
                state,
                player_idx,
                unit_instance_id,
                value,
                unit_attack_bonus,
                combat_type,
                element,
            );
        }
        UnitAbilityStatEffect::Block { value, element } => {
            apply_unit_block(
                state,
                player_idx,
                unit_instance_id,
                value,
                unit_block_bonus,
                element,
            );
        }
        UnitAbilityStatEffect::Move { value } => {
            state.players[player_idx].move_points += value;
        }
        UnitAbilityStatEffect::Influence { value } => {
            state.players[player_idx].influence_points += value;
        }
        UnitAbilityStatEffect::Heal { value } => {
            if crate::unit_eligibility::has_allowed_wounded_unit(state, player_idx) {
                state.players[player_idx].healing_points += value;
            } else {
                let healed = crate::effect_queue::remove_wounds_from_hand(
                    &mut state.players[player_idx],
                    value,
                    true,
                );
                crate::effect_queue::apply_golden_grail_fame(state, player_idx, healed);
                crate::effect_queue::apply_golden_grail_draw_on_heal_direct(
                    state,
                    player_idx,
                    healed,
                    undo_stack,
                );
            }
        }
        UnitAbilityStatEffect::OptimisticAttack { .. } | UnitAbilityStatEffect::None => {}
    }
}

/// Pay for and apply one unit ability, without validating or spending the unit.
///
/// `apply_activate_unit` validates usability via `unit_ability_usable_with_own_mana`
/// and spends the recruited unit afterward; Call to Arms filters borrowable abilities
/// via `borrowable_ability_indices` when building the choice, relies on slot bounds
/// plus this function's mana/phase checks at execution, and leaves the offered unit
/// in place. Abilities that pause for a choice install their pending and return.
pub(crate) fn execute_unit_ability(
    state: &mut GameState,
    player_idx: usize,
    actor: UnitAbilityActor<'_>,
    slot: &mk_data::units::UnitAbilitySlot,
    mut undo_stack: Option<&mut UndoStack>,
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

    // Apply any matching persistent unit mana_token bonus (Magic Familiars) without consuming the token.
    let mana_token_color = actor
        .unit_idx
        .and_then(|idx| state.players[player_idx].units.get(idx))
        .and_then(|u| u.mana_token.as_ref())
        .map(|t| t.color);
    let effective_ability = slot.effective_ability(mana_token_color);

    // Apply primary stat effect first; ability-specific side effects follow.
    apply_unit_stat_effect(
        state,
        player_idx,
        unit_instance_id,
        effective_ability.stat_effect(),
        unit_attack_bonus,
        unit_block_bonus,
        undo_stack.as_deref_mut(),
    );

    // Apply ability-specific side effects (exhaustive over all UnitAbility variants).
    use mk_data::units::UnitAbility;
    match effective_ability {
        UnitAbility::Attack { .. }
        | UnitAbility::Block { .. }
        | UnitAbility::RangedAttack { .. }
        | UnitAbility::SiegeAttack { .. }
        | UnitAbility::Move { .. }
        | UnitAbility::Influence { .. }
        | UnitAbility::Heal { .. } => {}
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
        UnitAbility::AttackWithRepCost { rep_change, .. }
        | UnitAbility::InfluenceWithRepCost { rep_change, .. } => {
            crate::effect_queue::change_reputation(
                &mut state.players[player_idx],
                i32::from(rep_change),
            );
        }
        UnitAbility::InfluenceWithInteractionRep { rep_change, .. } => {
            if state.players[player_idx]
                .flags
                .contains(PlayerFlags::IS_INTERACTING)
            {
                crate::effect_queue::change_reputation(
                    &mut state.players[player_idx],
                    i32::from(rep_change),
                );
            }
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
            let option = match crate::pvp::combat_phase_for_state(state) {
                Some(CombatPhase::Attack) => UnitAbilityChoiceOption::GainAttack { value, element },
                Some(CombatPhase::RangedSiege)
                    if crate::combat::has_add_siege_to_attacks(state, player_idx) =>
                {
                    UnitAbilityChoiceOption::GainAttack { value, element }
                }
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
            let mut eligible =
                ready_unit_target_indices(&state.players[player_idx].units, max_level);
            eligible.retain(|&i| {
                crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                    state,
                    player_idx,
                    state.players[player_idx].units[i].instance_id.as_str(),
                )
            });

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
                    use mk_types::effect::CardEffect;
                    use mk_types::pending::ActivePending;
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
                state,
                player_idx,
                unit_instance_id,
                slot.mana_cost,
                template,
                undo_stack,
            )?;
        }
        UnitAbility::CoordinatedFire {
            unit_attack_bonus: coordinated_bonus,
            ..
        } => {
            // Add UnitAttackBonus modifier for other units (ranged attack + Banner of Glory
            // tracking were already applied by `apply_unit_stat_effect`).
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
        UnitAbility::MoveWithTerrainReduction {
            terrain_reductions, ..
        } => {
            // Push terrain cost reduction modifiers (base move already applied).
            use mk_types::modifier::{
                ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, TerrainOrAll,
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
        UnitAbility::MoveWithExtendedExplore { .. } => {
            // Push ExtendedExplore rule override modifier for the rest of the turn (base move already applied).
            use mk_types::modifier::{
                ModifierDuration, ModifierEffect, ModifierScope, ModifierSource, RuleOverride,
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
                ModifierEffect::RuleOverride {
                    rule: RuleOverride::ExtendedExplore,
                },
            );
        }
        UnitAbility::GainManaChoose { count } => {
            use mk_types::pending::UnitAbilityChoiceOption;
            let options = vec![
                UnitAbilityChoiceOption::GainManaToken {
                    color: BasicManaColor::Red,
                },
                UnitAbilityChoiceOption::GainManaToken {
                    color: BasicManaColor::Blue,
                },
                UnitAbilityChoiceOption::GainManaToken {
                    color: BasicManaColor::Green,
                },
                UnitAbilityChoiceOption::GainManaToken {
                    color: BasicManaColor::White,
                },
            ];
            state.players[player_idx].pending.active =
                Some(ActivePending::UnitAbilityChoice {
                    unit_instance_id: unit_instance_id.clone(),
                    options,
                    wound_self: false,
                    remaining_choices: count.saturating_sub(1),
                });
        }
        UnitAbility::AltemMagesColdFire {
            base,
            blue_value,
            red_value,
            both_value,
        } => {
            use mk_types::pending::{AltemMagesManaScaling, UnitAbilityChoiceOption};

            let immediate_only = state.players[player_idx].has_immediate_spend_mana();
            let imm_blue =
                mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Blue);
            let imm_red =
                mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Red);

            let can_blue = if immediate_only {
                imm_blue
            } else {
                mana::can_afford_basic_mana(state, player_idx, BasicManaColor::Blue)
            };
            let can_red = if immediate_only {
                imm_red
            } else {
                mana::can_afford_basic_mana(state, player_idx, BasicManaColor::Red)
            };
            let can_both = (!immediate_only || imm_blue || imm_red)
                && mana::can_afford_mana_costs(
                    state,
                    player_idx,
                    &[ManaColor::Blue, ManaColor::Red],
                );

            let mut options = Vec::new();
            if !immediate_only {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack {
                    value: base,
                    mana_cost: AltemMagesManaScaling::Free,
                });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock {
                    value: base,
                    mana_cost: AltemMagesManaScaling::Free,
                });
            }
            if can_blue {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack {
                    value: blue_value,
                    mana_cost: AltemMagesManaScaling::Blue,
                });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock {
                    value: blue_value,
                    mana_cost: AltemMagesManaScaling::Blue,
                });
            }
            if can_red {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack {
                    value: red_value,
                    mana_cost: AltemMagesManaScaling::Red,
                });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock {
                    value: red_value,
                    mana_cost: AltemMagesManaScaling::Red,
                });
            }
            if can_both {
                options.push(UnitAbilityChoiceOption::GainColdFireAttack {
                    value: both_value,
                    mana_cost: AltemMagesManaScaling::Both,
                });
                options.push(UnitAbilityChoiceOption::GainColdFireBlock {
                    value: both_value,
                    mana_cost: AltemMagesManaScaling::Both,
                });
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
        UnitAbility::ScoutPeek {
            distance,
            fame_bonus,
        } => {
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
        skills_complex::mark_dueling_unit_involvement(state, player_idx, None);
    }

    Ok(())
}

/// Activate a SelectCombatEnemy ability: filter eligible enemies (or PvP units), auto-resolve or create pending.
fn apply_select_combat_enemy_activation(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
    unit_mana_cost: Option<BasicManaColor>,
    template: mk_types::pending::SelectEnemyTemplate,
    undo_stack: Option<&mut UndoStack>,
) -> Result<(), ApplyError> {
    if state.pvp_combat.is_some() {
        let eligible_ids = crate::pvp::pvp_select_enemy_eligible_ids(
            state,
            player_idx,
            &template,
            None,
            unit_mana_cost,
        );
        match eligible_ids.len() {
            0 => {}
            1 => {
                let uid_opt = Some(unit_instance_id.clone());
                crate::pvp::apply_pvp_select_enemy_effects(
                    state,
                    player_idx,
                    &uid_opt,
                    None,
                    unit_mana_cost,
                    &eligible_ids[0],
                    &template,
                )?;
            }
            _ => {
                state.players[player_idx].pending.active =
                    Some(ActivePending::SelectCombatEnemy {
                        unit_instance_id: Some(unit_instance_id.clone()),
                        card_id: None,
                        unit_mana_cost,
                        eligible_enemy_ids: eligible_ids,
                        template,
                        continuation: Vec::new(),
                    });
            }
        }
        return Ok(());
    }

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
            apply_select_enemy_effects(
                state,
                player_idx,
                &uid_opt,
                &eligible_ids[0],
                &template,
                undo_stack,
            )?;
        }
        _ => {
            // Multiple eligible — create pending
            state.players[player_idx].pending.active =
                Some(ActivePending::SelectCombatEnemy {
                    unit_instance_id: Some(unit_instance_id.clone()),
                    card_id: None,
                    unit_mana_cost,
                    eligible_enemy_ids: eligible_ids,
                    template,
                    continuation: Vec::new(),
                });
        }
    }

    Ok(())
}

/// Whether a hex enemy token can be peeked by Scout (face-down real token, not substitute placeholder).
pub(crate) fn is_scout_peekable_hex_enemy(enemy: &HexEnemy) -> bool {
    !enemy.is_revealed
        && enemy.token_id.as_str() != mk_data::enemy_piles::SUBSTITUTE_BROWN_TOKEN_ID
}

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
            if is_scout_peekable_hex_enemy(hex_enemy) {
                options.push(UnitAbilityChoiceOption::ScoutPeekHex {
                    coord: hex_state.coord,
                    enemy_index,
                    fame_bonus,
                });
            }
        }
    }

    // 2. Non-empty enemy draw piles
    for &color in &[
        EnemyColor::Green,
        EnemyColor::Gray,
        EnemyColor::Brown,
        EnemyColor::Violet,
        EnemyColor::White,
        EnemyColor::Red,
    ] {
        if !mk_data::enemy_piles::get_draw_pile(&state.enemy_tokens, color).is_empty() {
            options.push(UnitAbilityChoiceOption::ScoutPeekPile { color, fame_bonus });
        }
    }

    options
}
