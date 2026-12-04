//! Combat-specific legal action enumeration: block and attack declarations.

use mk_data::enemies::{attack_count, get_enemy};
use mk_types::enums::*;
use mk_types::legal_action::LegalAction;
use mk_types::state::*;

use crate::combat_resolution::{
    self, attack_is_prevented, can_attack_player, effective_city_color_for_enemy, has_ability,
    player_faces_enemy,
};

// =============================================================================
// Block enumeration
// =============================================================================

/// Enumerate DeclareBlock actions for the Block phase.
///
/// For each unblocked, undefeated enemy attack: if accumulated block is sufficient
/// to block that attack, emit a DeclareBlock action.
pub(super) fn enumerate_block_declarations(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if combat.phase != CombatPhase::Block {
        return;
    }

    let player = &state.players[player_idx];
    let block_elements = &player.combat_accumulator.block_elements;

    // No block accumulated → nothing to declare
    if block_elements.total() == 0 {
        return;
    }

    for enemy in &combat.enemies {
        if !can_attack_player(combat, enemy, player.id.as_str(), &state.active_modifiers) {
            continue;
        }
        let Some(def) = get_enemy(enemy.enemy_id.as_str()) else {
            continue;
        };
        for attack_index in 0..attack_count(def) {
            if attack_is_prevented(enemy, attack_index) {
                continue;
            }
            let attack = combat_resolution::effective_enemy_attack(
                combat,
                enemy,
                def,
                attack_index,
                &state.active_modifiers,
            );
            let block = combat_resolution::evaluate_block(
                block_elements,
                attack.damage,
                attack.element,
                attack.is_swift,
            );
            if attack.damage > 0 && block.success {
                actions.push(LegalAction::DeclareBlock {
                    enemy_instance_id: enemy.instance_id.clone(),
                    attack_index,
                });
            }
        }
    }
}

// =============================================================================
// Block boost enumeration (Spirit Guides / CombatValue::Block modifiers)
// =============================================================================

/// Enumerate ApplyBlockBoost actions during Block phase.
///
/// When a player has a `CombatValue::Block` modifier with `element: None` and
/// accumulated block in at least one element, emit one action per non-zero element.
pub(super) fn enumerate_block_boost(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if combat.phase != CombatPhase::Block {
        return;
    }

    let player = &state.players[player_idx];

    // Check for a CombatValue::Block modifier with element: None
    let has_block_boost = state.active_modifiers.iter().any(|m| {
        m.created_by_player_id == player.id
            && matches!(
                &m.effect,
                mk_types::modifier::ModifierEffect::CombatValue {
                    value_type: mk_types::modifier::CombatValueType::Block,
                    element: None,
                    amount,
                } if *amount > 0
            )
    });

    if !has_block_boost {
        return;
    }

    let elems = &player.combat_accumulator.block_elements;
    if elems.physical > 0 {
        actions.push(LegalAction::ApplyBlockBoost {
            element: Element::Physical,
        });
    }
    if elems.fire > 0 {
        actions.push(LegalAction::ApplyBlockBoost {
            element: Element::Fire,
        });
    }
    if elems.ice > 0 {
        actions.push(LegalAction::ApplyBlockBoost {
            element: Element::Ice,
        });
    }
    if elems.cold_fire > 0 {
        actions.push(LegalAction::ApplyBlockBoost {
            element: Element::ColdFire,
        });
    }
}

// =============================================================================
// Cumbersome enumeration
// =============================================================================

/// Enumerate SpendMoveOnCumbersome actions during Block phase.
///
/// For each undefeated Cumbersome enemy with remaining reducible attack damage,
/// if the player has move points, emit a SpendMoveOnCumbersome action.
pub(super) fn enumerate_cumbersome_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if combat.phase != CombatPhase::Block {
        return;
    }

    let player = &state.players[player_idx];
    if player.move_points == 0 {
        return;
    }

    let player_id = player.id.as_str();

    for enemy in &combat.enemies {
        if enemy.is_defeated {
            continue;
        }

        // Filter by cooperative assault assignments
        if !crate::cooperative_assault::is_enemy_assigned_to_player(
            &combat.enemy_assignments,
            player_id,
            enemy.instance_id.as_str(),
        ) {
            continue;
        }

        let def = match get_enemy(enemy.enemy_id.as_str()) {
            Some(d) => d,
            None => continue,
        };

        let has_granted_cumbersome = state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, mk_types::modifier::ModifierEffect::GrantEnemyAbility { ability }
                if *ability == EnemyAbilityType::Cumbersome)
            && matches!(&m.scope, mk_types::modifier::ModifierScope::OneEnemy { enemy_id }
                if enemy_id == enemy.instance_id.as_str())
        });
        if !has_ability(def, EnemyAbilityType::Cumbersome) && !has_granted_cumbersome {
            continue;
        }

        // Calculate total reducible attack damage for this enemy
        let num_attacks = attack_count(def);
        let mut total_damage = 0u32;
        for attack_index in 0..num_attacks {
            // Skip already-blocked or cancelled attacks
            if enemy.attacks_blocked.get(attack_index).copied().unwrap_or(false) {
                continue;
            }
            if enemy.attacks_cancelled.get(attack_index).copied().unwrap_or(false) {
                continue;
            }
            let enemy_city_color = effective_city_color_for_enemy(combat, enemy);
            let (damage, _, _) = crate::combat_resolution::get_enemy_attack_info_with_city(def, attack_index, enemy_city_color);
            total_damage += damage;
        }

        let current_reduction = combat
            .cumbersome_reductions
            .get(enemy.instance_id.as_str())
            .copied()
            .unwrap_or(0);

        // Can still reduce if current reduction hasn't zeroed out all attacks
        if current_reduction < total_damage {
            actions.push(LegalAction::SpendMoveOnCumbersome {
                enemy_instance_id: enemy.instance_id.clone(),
            });
        }
    }
}

// =============================================================================
// Attack enumeration
// =============================================================================

/// Enumerate attack target selection actions for RangedSiege and Attack phases.
///
/// Emits one `SubsetSelect { index }` per eligible enemy target, allowing the player
/// to directly pick a target without a separate initiation step.
/// Only available when no attack declaration is active (`declared_attack_targets` is None)
/// and no active pending exists (the pending check is handled by the caller).
pub(super) fn enumerate_attack_declarations(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    // Only allow new declarations when no active declaration exists
    if combat.declared_attack_targets.is_some() {
        return;
    }

    let player_id = state.players[player_idx].id.as_str();
    let modifiers = &state.active_modifiers;

    let attack_type = match combat.phase {
        CombatPhase::RangedSiege => CombatType::Siege,
        CombatPhase::Attack => CombatType::Melee,
        _ => return,
    };

    let eligible = eligible_attack_targets(combat, attack_type, modifiers, Some(player_id));
    for i in 0..eligible.len() {
        actions.push(LegalAction::SubsetSelect { index: i });
    }
}

/// Enumerate ResolveAttack when a declaration is active and attack is sufficient.
pub(super) fn enumerate_resolve_attack(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    let (target_ids, attack_type) = match (
        &combat.declared_attack_targets,
        combat.declared_attack_type,
    ) {
        (Some(targets), Some(at)) => (targets, at),
        _ => return,
    };

    if is_declared_attack_sufficient(state, player_idx, target_ids, attack_type) {
        actions.push(LegalAction::ResolveAttack);
    }
}

/// Check if accumulated attack is sufficient to defeat the declared targets.
pub(crate) fn is_declared_attack_sufficient(
    state: &GameState,
    player_idx: usize,
    target_ids: &[mk_types::ids::CombatInstanceId],
    attack_type: CombatType,
) -> bool {
    combat_resolution::evaluate_attack(state, &state.players[player_idx], target_ids, attack_type)
        .is_some_and(|evaluation| evaluation.result.success)
}

/// Compute eligible enemy instance IDs for an attack type.
///
/// Filters by cooperative assault assignments when `player_id` is provided.
pub fn eligible_attack_targets(
    combat: &CombatState,
    attack_type: CombatType,
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: Option<&str>,
) -> Vec<mk_types::ids::CombatInstanceId> {
    let exclude_fortified = attack_type == CombatType::Ranged;
    combat
        .enemies
        .iter()
        .filter(|enemy| {
            if enemy.is_defeated {
                return false;
            }
            if player_id.is_some_and(|id| !player_faces_enemy(combat, id, enemy)) {
                return false;
            }
            let def = match get_enemy(enemy.enemy_id.as_str()) {
                Some(d) => d,
                None => return false,
            };
            !(exclude_fortified
                && crate::combat_resolution::is_effectively_fortified(
                    def,
                    enemy.instance_id.as_str(),
                    combat.is_at_fortified_site,
                    modifiers,
                ))
        })
        .map(|e| e.instance_id.clone())
        .collect()
}

// =============================================================================
// Damage assignment enumeration
// =============================================================================

/// Enumerate damage assignment actions for the AssignDamage phase.
///
/// Finds the first unassigned enemy attack and offers:
/// - AssignDamageToHero (always available)
/// - AssignDamageToUnit for each eligible unit (Ready or Spent, not destroyed)
///
/// Only enumerates for the FIRST unassigned attack (sequential assignment).
pub(super) fn enumerate_damage_assignments(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if combat.phase != CombatPhase::AssignDamage {
        return;
    }

    let player = &state.players[player_idx];
    let Some((enemy_index, attack_index, _, _)) =
        combat_resolution::unassigned_attacks(combat, player.id.as_str(), &state.active_modifiers)
            .next()
    else {
        return;
    };
    actions.push(LegalAction::AssignDamageToHero {
        enemy_index,
        attack_index,
    });

    if combat.units_allowed {
        for unit in &player.units {
            if matches!(unit.state, UnitState::Ready | UnitState::Spent) && !unit.wounded {
                actions.push(LegalAction::AssignDamageToUnit {
                    enemy_index,
                    attack_index,
                    unit_instance_id: unit.instance_id.clone(),
                });
            }
        }
    }
}

// =============================================================================
// Move-to-Attack / Influence-to-Block conversions (Agility / Diplomacy)
// =============================================================================

/// Enumerate ConvertMoveToAttack actions during combat.
///
/// Scans active modifiers for MoveToAttackConversion. For each modifier,
/// checks the correct phase (Attack for Melee, RangedSiege for Ranged)
/// and emits one action per valid conversion amount (1..=max).
pub(super) fn enumerate_conversion_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    let player = &state.players[player_idx];
    let player_id = &player.id;

    // Move-to-Attack conversions
    if player.move_points > 0 {
        for modifier in &state.active_modifiers {
            if modifier.created_by_player_id != *player_id {
                continue;
            }
            if let mk_types::modifier::ModifierEffect::MoveToAttackConversion {
                cost_per_point,
                attack_type,
            } = &modifier.effect
            {
                // Check correct combat phase
                let in_correct_phase = match attack_type {
                    mk_types::modifier::CombatValueType::Attack => {
                        combat.phase == CombatPhase::Attack
                    }
                    mk_types::modifier::CombatValueType::Ranged => {
                        combat.phase == CombatPhase::RangedSiege
                    }
                    _ => false,
                };
                if !in_correct_phase {
                    continue;
                }

                let max_points = player.move_points / cost_per_point;
                for amount in 1..=max_points {
                    actions.push(LegalAction::ConvertMoveToAttack {
                        move_points: amount * cost_per_point,
                        attack_type: *attack_type,
                    });
                }
            }
        }
    }

    // Influence-to-Block conversions
    if player.influence_points > 0 && combat.phase == CombatPhase::Block {
        for modifier in &state.active_modifiers {
            if modifier.created_by_player_id != *player_id {
                continue;
            }
            if let mk_types::modifier::ModifierEffect::InfluenceToBlockConversion {
                cost_per_point,
                element,
            } = &modifier.effect
            {
                let max_points = player.influence_points / cost_per_point;
                for amount in 1..=max_points {
                    actions.push(LegalAction::ConvertInfluenceToBlock {
                        influence_points: amount * cost_per_point,
                        element: *element,
                    });
                }
            }
        }
    }
}

// =============================================================================
// Heroes assault influence payment
// =============================================================================

/// Enumerate PayHeroesAssaultInfluence during fortified assault combat.
pub(super) fn enumerate_heroes_assault_payment(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if !combat.is_at_fortified_site || combat.assault_origin.is_none() {
        return;
    }
    if combat.paid_heroes_assault_influence {
        return;
    }

    let player = &state.players[player_idx];
    if player.influence_points < 2 {
        return;
    }

    let has_heroes = player.units.iter().any(|u| u.unit_id.as_str() == "heroes");
    if has_heroes {
        actions.push(LegalAction::PayHeroesAssaultInfluence);
    }
}

// =============================================================================
// Thugs damage influence payment
// =============================================================================

/// Enumerate PayThugsDamageInfluence during AssignDamage phase.
pub(super) fn enumerate_thugs_damage_payment(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if combat.phase != CombatPhase::AssignDamage {
        return;
    }

    let player = &state.players[player_idx];
    if player.influence_points < 2 {
        return;
    }

    for unit in &player.units {
        if unit.unit_id.as_str() != "thugs" {
            continue;
        }
        if unit.state != UnitState::Ready && unit.state != UnitState::Spent {
            continue;
        }
        let already_paid = combat
            .paid_thugs_damage_influence
            .get(unit.instance_id.as_str())
            .copied()
            .unwrap_or(false);
        if !already_paid {
            actions.push(LegalAction::PayThugsDamageInfluence {
                unit_instance_id: unit.instance_id.clone(),
            });
        }
    }
}

// =============================================================================
// Banner of Fear — cancel enemy attack in Block phase
// =============================================================================

/// Enumerate UseBannerFear actions during Block phase.
///
/// For each Ready unit with banner_of_fear attached (unused this round) ×
/// each non-defeated, non-cancelled enemy attack → emit UseBannerFear.
pub(super) fn enumerate_banner_fear(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let combat = match state.combat.as_ref() {
        Some(c) => c,
        None => return,
    };

    if combat.phase != CombatPhase::Block {
        return;
    }

    let player = &state.players[player_idx];
    let player_id = player.id.as_str();

    // Collect eligible units (Ready, banner_of_fear attached, unused this round)
    let eligible_units: Vec<_> = player
        .attached_banners
        .iter()
        .filter(|b| b.banner_id.as_str() == "banner_of_fear" && !b.is_used_this_round)
        .filter(|b| {
            player
                .units
                .iter()
                .any(|u| u.instance_id == b.unit_instance_id && u.state == UnitState::Ready)
        })
        .collect();

    if eligible_units.is_empty() {
        return;
    }

    for banner in &eligible_units {
        for enemy in &combat.enemies {
            if enemy.is_defeated {
                continue;
            }

            // Filter by cooperative assault assignments
            if !crate::cooperative_assault::is_enemy_assigned_to_player(
                &combat.enemy_assignments,
                player_id,
                enemy.instance_id.as_str(),
            ) {
                continue;
            }

            let def = match get_enemy(enemy.enemy_id.as_str()) {
                Some(d) => d,
                None => continue,
            };

            // Skip Arcane Immune enemies
            if has_ability(def, EnemyAbilityType::ArcaneImmunity) {
                continue;
            }

            let num_attacks = attack_count(def);
            for attack_index in 0..num_attacks {
                // Skip already-blocked or cancelled attacks
                if enemy
                    .attacks_blocked
                    .get(attack_index)
                    .copied()
                    .unwrap_or(false)
                {
                    continue;
                }
                if enemy
                    .attacks_cancelled
                    .get(attack_index)
                    .copied()
                    .unwrap_or(false)
                {
                    continue;
                }

                actions.push(LegalAction::UseBannerFear {
                    unit_instance_id: banner.unit_instance_id.clone(),
                    enemy_instance_id: enemy.instance_id.clone(),
                    attack_index,
                });
            }
        }
    }
}