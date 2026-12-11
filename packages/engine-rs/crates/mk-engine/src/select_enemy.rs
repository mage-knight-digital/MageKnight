//! Apply enemy-selection templates for units and card effects.

use crate::action_result::ApplyError;
use crate::combat_resolution;
use mk_data::enemies::get_enemy;
use mk_types::enums::{CombatType, EnemyAbilityType};
use mk_types::modifier::ModifierEffect;
use mk_types::pending::SelectEnemyTemplate;
use mk_types::state::{CombatEnemy, CombatState, GameState};

const SELECT_COMBAT_ENEMY: &str = "select_combat_enemy";
const MODIFIER_ID: &str = "mod";

/// Instance ids of the enemies a `SelectCombatEnemy` template can target:
/// undefeated, visible enemies the player faces that pass the template's
/// filters (fortification judged with active modifiers).
///
/// The one eligibility rule for card effects and unit abilities. Unit-ability
/// usability uses it too, so an ability is offered only when activating it
/// would have a target.
pub(crate) fn select_enemy_eligible_ids(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    template: &SelectEnemyTemplate,
) -> Vec<String> {
    select_enemy_targets(state, player_idx, combat, template)
        .map(|enemy| enemy.instance_id.as_str().to_string())
        .collect()
}

/// Whether a `SelectCombatEnemy` template has at least one target.
pub(crate) fn select_enemy_has_target(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    template: &SelectEnemyTemplate,
) -> bool {
    select_enemy_targets(state, player_idx, combat, template)
        .next()
        .is_some()
}

fn select_enemy_targets<'a>(
    state: &'a GameState,
    player_idx: usize,
    combat: &'a CombatState,
    template: &'a SelectEnemyTemplate,
) -> impl Iterator<Item = &'a CombatEnemy> + 'a {
    let player_id = &state.players[player_idx].id;
    combat.enemies.iter().filter(move |enemy| {
        if enemy.is_defeated
            || enemy.is_summoner_hidden
            || !combat_resolution::player_faces_enemy(combat, player_id.as_str(), enemy)
        {
            return false;
        }
        let Some(def) = get_enemy(enemy.enemy_id.as_str()) else {
            return false;
        };
        if template.exclude_fortified
            && !combat_resolution::enemy_fortification(
                combat,
                enemy,
                def,
                &state.active_modifiers,
                Some(player_id),
            )
            .allows(CombatType::Ranged)
        {
            return false;
        }
        if template.exclude_arcane_immune
            && combat_resolution::has_ability(def, EnemyAbilityType::ArcaneImmunity)
        {
            return false;
        }
        if template.exclude_summoners
            && (combat_resolution::has_ability(def, EnemyAbilityType::Summon)
                || combat_resolution::has_ability(def, EnemyAbilityType::SummonGreen))
        {
            return false;
        }
        template
            .exclude_resistance
            .is_none_or(|resist| {
                !combat_resolution::enemy_has_resistance(
                    &state.active_modifiers,
                    &enemy.instance_id,
                    &enemy.enemy_id,
                    resist,
                    Some(player_id),
                )
            })
    })
}

/// Public wrapper for applying select-enemy effects.
pub fn apply_select_enemy_effects_pub(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &Option<mk_types::ids::UnitInstanceId>,
    enemy_instance_id: &str,
    template: &mk_types::pending::SelectEnemyTemplate,
) -> Result<(), ApplyError> {
    apply_select_enemy_effects(
        state,
        player_idx,
        unit_instance_id,
        enemy_instance_id,
        template,
    )
}

/// Apply the template effects to a chosen enemy.
pub(crate) fn apply_select_enemy_effects(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &Option<mk_types::ids::UnitInstanceId>,
    enemy_instance_id: &str,
    template: &mk_types::pending::SelectEnemyTemplate,
) -> Result<(), ApplyError> {
    use mk_types::modifier::{
        EnemyStat as ModEnemyStat, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    let player_id = state.players[player_idx].id.clone();

    // Determine source: unit or card
    let source = if let Some(uid) = unit_instance_id {
        let unit_idx = state.players[player_idx]
            .units
            .iter()
            .position(|u| u.instance_id == *uid)
            .unwrap_or(0) as u32;
        ModifierSource::Unit {
            unit_index: unit_idx,
            player_id: player_id.clone(),
        }
    } else {
        ModifierSource::Card {
            card_id: mk_types::ids::CardId::from(SELECT_COMBAT_ENEMY),
            player_id: player_id.clone(),
        }
    };

    // Check if target has ArcaneImmunity
    let has_ai = {
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?;
        combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == enemy_instance_id)
            .and_then(|e| get_enemy(e.enemy_id.as_str()))
            .is_some_and(|def| {
                combat_resolution::has_ability(def, EnemyAbilityType::ArcaneImmunity)
            })
    };

    // Check if target is fortified (for fortified_armor_change)
    let is_fortified = {
        let combat = state
            .combat
            .as_deref()
            .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?;
        combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == enemy_instance_id)
            .is_some_and(|enemy| {
                get_enemy(enemy.enemy_id.as_str()).is_some_and(|def| {
                    !combat_resolution::enemy_fortification(
                        combat,
                        enemy,
                        def,
                        &state.active_modifiers,
                        Some(&state.players[player_idx].id),
                    )
                    .allows(CombatType::Ranged)
                })
            })
    };

    let bundled_unit_attack_bonus = if template.bundled_ranged_attack > 0 {
        unit_instance_id
            .as_ref()
            .map(|uid| {
                let unit_idx = state.players[player_idx]
                    .units
                    .iter()
                    .position(|u| u.instance_id == *uid);
                compute_unit_combat_bonuses(state, player_idx, unit_idx, uid).0
            })
            .unwrap_or(0)
    } else {
        0
    };

    let push_modifier = |state: &mut GameState, effect: ModifierEffect| {
        crate::modifiers::push_modifier(
            state,
            player_idx,
            MODIFIER_ID,
            source.clone(),
            ModifierDuration::Combat,
            ModifierScope::OneEnemy {
                enemy_id: enemy_instance_id.to_string(),
            },
            effect,
        );
    };

    // skip_attack — blocked by ArcaneImmunity
    if template.skip_attack && !has_ai {
        push_modifier(state, ModifierEffect::EnemySkipAttack);
    }

    // armor_change — blocked by ArcaneImmunity
    let effective_armor_change = if template.armor_per_resistance {
        // resistance_break: multiply armor_change by number of resistances
        let num_resistances = {
            let combat = state
                .combat
                .as_deref()
                .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?;
            combat
                .enemies
                .iter()
                .find(|e| e.instance_id.as_str() == enemy_instance_id)
                .and_then(|e| get_enemy(e.enemy_id.as_str()))
                .map_or(0, |def| def.resistances.len() as i32)
        };
        template.armor_change * num_resistances
    } else {
        template.armor_change
    };
    if effective_armor_change != 0 && !has_ai {
        // Use fortified_armor_change when enemy is fortified and template specifies it
        let effective_amount = if is_fortified {
            template
                .fortified_armor_change
                .unwrap_or(effective_armor_change)
        } else {
            effective_armor_change
        };
        push_modifier(
            state,
            ModifierEffect::EnemyStat {
                stat: ModEnemyStat::Armor,
                amount: effective_amount,
                minimum: template.armor_minimum,
                attack_index: None,
                per_resistance: template.armor_per_resistance,
                fortified_amount: template.fortified_armor_change,
                exclude_resistance: None,
            },
        );
    }

    // attack_change — NOT blocked by ArcaneImmunity (FAQ S1)
    if template.attack_change != 0 {
        push_modifier(
            state,
            ModifierEffect::EnemyStat {
                stat: ModEnemyStat::Attack,
                amount: template.attack_change,
                minimum: template.attack_minimum,
                attack_index: None,
                per_resistance: false,
                fortified_amount: None,
                exclude_resistance: None,
            },
        );
    }

    // nullify_fortified — blocked by ArcaneImmunity
    if template.nullify_fortified && !has_ai {
        push_modifier(
            state,
            ModifierEffect::AbilityNullifier {
                ability: Some(EnemyAbilityType::Fortified),
                ignore_arcane_immunity: false,
            },
        );
    }

    // remove_resistances — blocked by ArcaneImmunity
    if template.remove_resistances && !has_ai {
        push_modifier(state, ModifierEffect::RemoveResistances);
    }

    // defeat_if_blocked — blocked by ArcaneImmunity
    if template.defeat_if_blocked && !has_ai {
        push_modifier(state, ModifierEffect::DefeatIfBlocked);
    }

    // damage_redirect — NOT blocked by ArcaneImmunity (defensive effect)
    if template.damage_redirect_from_unit {
        if let Some(uid) = unit_instance_id {
            let combat = state.combat.as_mut().ok_or_else(|| {
                ApplyError::InternalError("SelectCombatEnemy: no combat for redirect".into())
            })?;
            combat
                .damage_redirects
                .insert(enemy_instance_id.to_string(), uid.as_str().to_string());
        }
    }

    // bundled_ranged_attack — NOT blocked by ArcaneImmunity (always resolves)
    // Attack is bound to the specific targeted enemy.
    if template.bundled_ranged_attack > 0 {
        let boosted =
            (template.bundled_ranged_attack as i32 + bundled_unit_attack_bonus).max(0) as u32;
        let combat = state.combat.as_mut().ok_or_else(|| {
            ApplyError::InternalError("SelectCombatEnemy: no combat for bundled ranged".into())
        })?;
        let entry = combat
            .per_enemy_attack
            .entry(enemy_instance_id.to_string())
            .or_default();
        entry.ranged += boosted;
        entry.ranged_elements.physical += boosted;
        if let Some(uid) = unit_instance_id {
            record_unit_attack_or_block(state, player_idx, uid);
        }
    }

    // remove_fire_resistance — blocked by ArcaneImmunity
    if template.remove_fire_resistance && !has_ai {
        push_modifier(state, ModifierEffect::RemoveFireResistance);
    }

    // defeat — NOT blocked by ArcaneImmunity (physical destruction)
    if template.defeat {
        // Mark enemy as defeated and grant fame
        let (fame_gain, rep_bonus) = {
            let combat = state
                .combat
                .as_deref()
                .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?;
            if let Some(enemy) = combat
                .enemies
                .iter()
                .find(|e| e.instance_id.as_str() == enemy_instance_id)
            {
                if !enemy.is_summoned() && !enemy.is_defeated {
                    if let Some(def) = get_enemy(enemy.enemy_id.as_str()) {
                        (def.fame, def.reputation_bonus.map(|b| b as i8).unwrap_or(0))
                    } else {
                        (0, 0)
                    }
                } else {
                    (0, 0)
                }
            } else {
                (0, 0)
            }
        };

        if let Some(combat) = state.combat.as_mut() {
            if let Some(enemy) = combat
                .enemies
                .iter_mut()
                .find(|e| e.instance_id.as_str() == enemy_instance_id)
            {
                enemy.is_defeated = true;
            }
            combat.fame_gained += fame_gain;
        }

        state.players[player_idx].fame += fame_gain;
        if rep_bonus != 0 {
            state.players[player_idx].reputation =
                (state.players[player_idx].reputation + rep_bonus).clamp(-7, 7);
        }
    }

    // nullify_all_attack_abilities — bypasses ArcaneImmunity (ignore_arcane_immunity: true)
    if template.nullify_all_attack_abilities {
        use mk_types::enums::EnemyAbilityType as EAT;
        for ability in &[
            EAT::Swift,
            EAT::Brutal,
            EAT::Poison,
            EAT::Paralyze,
            EAT::Vampiric,
            EAT::Assassination,
            EAT::Cumbersome,
        ] {
            push_modifier(
                state,
                ModifierEffect::AbilityNullifier {
                    ability: Some(*ability),
                    ignore_arcane_immunity: true,
                },
            );
        }
    }

    Ok(())
}

/// Compute `(attack_bonus, block_bonus)` from active modifiers and attached Banner of Glory
/// applicable to `unit_instance_id`.
pub(crate) fn compute_unit_combat_bonuses(
    state: &GameState,
    player_idx: usize,
    unit_idx: Option<usize>,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> (i32, i32) {
    let player = &state.players[player_idx];
    let (atk, blk) = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Unit {
            owner_id: &player.id,
            unit_index: unit_idx,
        },
    )
    .fold((0i32, 0i32), |(atk, blk), m| match &m.effect {
        ModifierEffect::UnitCombatBonus {
            attack_bonus,
            block_bonus,
        } => (atk + *attack_bonus, blk + *block_bonus),
        ModifierEffect::UnitAttackBonus {
            amount,
            exclude_unit_instance_id,
        } => {
            if exclude_unit_instance_id.as_ref() == Some(unit_instance_id) {
                (atk, blk)
            } else {
                (atk + *amount, blk)
            }
        }
        ModifierEffect::UnitBlockBonus { amount } => (atk, blk + *amount),
        _ => (atk, blk),
    });
    let banner_glory_bonus =
        combat_resolution::attached_banner_of_glory_count(player, unit_instance_id) as i32;
    (atk + banner_glory_bonus, blk + banner_glory_bonus)
}

fn award_banner_glory_fame(state: &mut GameState, player_idx: usize, amount: u32) {
    if amount > 0 {
        state.players[player_idx].fame += amount;
        if let Some(ref mut combat) = state.combat {
            combat.fame_gained += amount;
        }
    }
}

/// Record that `unit_instance_id` made an attack or block this turn and award any
/// Banner of Glory Fame (basic attached + powered `BannerGloryFameTracking`).
pub(crate) fn record_unit_attack_or_block(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) {
    let player = &mut state.players[player_idx];
    if !player
        .units_attacked_or_blocked_this_turn
        .contains(unit_instance_id)
    {
        player
            .units_attacked_or_blocked_this_turn
            .push(unit_instance_id.clone());
    }

    let player_id = player.id.clone();
    let attached_fame = combat_resolution::attached_banner_of_glory_count(player, unit_instance_id);

    let mut powered_fame = 0u32;
    for m in &mut state.active_modifiers {
        if !crate::modifiers::modifier_applies_to_player(m, &player_id) {
            continue;
        }
        if let ModifierEffect::BannerGloryFameTracking {
            ref mut unit_instance_ids_awarded,
        } = m.effect
        {
            if !unit_instance_ids_awarded.contains(unit_instance_id) {
                unit_instance_ids_awarded.push(unit_instance_id.clone());
                unit_instance_ids_awarded.sort();
                powered_fame += 1;
            }
        }
    }

    award_banner_glory_fame(state, player_idx, attached_fame + powered_fame);
}

/// Retroactively credit units that already attacked or blocked earlier this turn when
/// a `BannerGloryFameTracking` modifier is applied.
pub(crate) fn seed_banner_glory_fame_tracking(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_ids_awarded: &mut Vec<mk_types::ids::UnitInstanceId>,
) {
    let mut retroactive_fame = 0u32;
    for uid in &state.players[player_idx].units_attacked_or_blocked_this_turn {
        if !unit_instance_ids_awarded.contains(uid) {
            unit_instance_ids_awarded.push(uid.clone());
            retroactive_fame += 1;
        }
    }
    if retroactive_fame > 0 {
        unit_instance_ids_awarded.sort();
        award_banner_glory_fame(state, player_idx, retroactive_fame);
    }
}
