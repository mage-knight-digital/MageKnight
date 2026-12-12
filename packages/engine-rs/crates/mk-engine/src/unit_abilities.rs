//! Shared unit ability execution for recruited units and Call to Arms.

use mk_data::cards::CARD_WOUND;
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
        UnitAbility::AttackWithRepCost {
            value,
            element,
            rep_change,
        } => {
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
                template,
                undo_stack,
            )?;
        }
        UnitAbility::CoordinatedFire {
            ranged_value,
            element,
            unit_attack_bonus: coordinated_bonus,
        } => {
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
        UnitAbility::MoveWithTerrainReduction {
            move_value,
            terrain_reductions,
        } => {
            state.players[player_idx].move_points += move_value;
            // Push terrain cost reduction modifiers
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
        UnitAbility::MoveWithExtendedExplore { move_value } => {
            state.players[player_idx].move_points += move_value;
            // Push ExtendedExplore rule override modifier for the rest of the turn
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
                UnitAbilityChoiceOption::GainColdFireAttack {
                    value: base,
                    mana_cost: AltemMagesManaScaling::Free,
                },
                UnitAbilityChoiceOption::GainColdFireBlock {
                    value: base,
                    mana_cost: AltemMagesManaScaling::Free,
                },
            ];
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
        skills_complex::mark_dueling_unit_involvement(state, player_idx);
    }

    Ok(())
}

/// Activate a SelectCombatEnemy ability: filter eligible enemies, auto-resolve or create pending.
fn apply_select_combat_enemy_activation(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &UnitInstanceId,
    template: mk_types::pending::SelectEnemyTemplate,
    undo_stack: Option<&mut UndoStack>,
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
