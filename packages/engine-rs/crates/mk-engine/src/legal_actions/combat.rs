//! Combat-specific legal action enumeration: block and attack declarations.

use mk_data::cards::CARD_BANNER_OF_FEAR;
use mk_data::enemies::attack_count;
use mk_types::enums::*;
use mk_types::ids::CombatInstanceId;
use mk_types::legal_action::LegalAction;
use mk_types::state::*;

use crate::combat_resolution::{
    self, attack_is_prevented, can_attack_player, enemy_definition, has_ability,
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
    let has_cold_toughness = combat_resolution::cold_toughness_block_modifier_count(
        &state.active_modifiers,
        &player.id,
    ) > 0;

    // No block accumulated and no Cold Toughness bonus → nothing to declare
    if block_elements.total() == 0 && !has_cold_toughness {
        return;
    }

    for enemy in &combat.enemies {
        if !can_attack_player(combat, enemy, &player.id, &state.active_modifiers) {
            continue;
        }
        let Some(def) = enemy_definition(enemy) else {
            continue;
        };
        let effective_block = combat_resolution::effective_block_elements_for_enemy(
            block_elements,
            def,
            &state.active_modifiers,
            &player.id,
        );
        if effective_block.total() == 0 {
            continue;
        }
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
                &player.id,
            );
            let block = combat_resolution::evaluate_block(
                &effective_block,
                attack.damage,
                attack.element,
                attack.is_swift,
            );
            if (attack.damage > 0 || attack.reduced_to_zero) && block.success {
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
    let Some(phase) = crate::pvp::combat_phase_for_state(state) else {
        return;
    };

    if phase != CombatPhase::Block {
        return;
    }

    let player = &state.players[player_idx];

    // Check for a CombatValue::Block modifier with element: None
    let has_block_boost = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(&player.id),
    )
    .any(|m| {
        matches!(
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

    for enemy in &combat.enemies {
        if can_attack_player(combat, enemy, &player.id, &state.active_modifiers)
            && combat_resolution::next_cumbersome_attack(
                combat,
                enemy,
                &state.active_modifiers,
                &player.id,
            )
                .is_some()
        {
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
    let player_id_owned = player_id.map(mk_types::ids::PlayerId::from);
    combat_resolution::active_faced_enemies(combat, player_id)
        .filter(|(enemy, def)| {
            combat_resolution::is_targetable_by_player_effects(enemy)
                // A leader whose levels an earlier cooperative participant already marked.
                && !combat.exhausted_leader_ids.contains(&enemy.instance_id)
                // A leader takes one attack per player per phase.
                && !(enemy.is_faction_leader()
                    && player_id_owned.as_ref().is_some_and(|pid| {
                        combat.has_attacked_faction_leader_in_phase(&enemy.instance_id, pid)
                    }))
                && (combat.phase != CombatPhase::RangedSiege
                    || combat_resolution::enemy_fortification(
                        combat,
                        enemy,
                        def,
                        modifiers,
                        player_id_owned.as_ref(),
                    )
                    .allows(attack_type))
        })
        .map(|(e, _)| e.instance_id.clone())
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
    let Some((enemy_index, attack_index, attack)) =
        combat_resolution::unassigned_attacks(combat, &player.id, &state.active_modifiers)
            .next()
    else {
        return;
    };
    let options = combat_resolution::damage_assignment_options(
        combat,
        player,
        &combat.enemies[enemy_index],
        &attack,
    );
    if options.hero_allowed {
        actions.push(LegalAction::AssignDamageToHero {
            enemy_index,
            attack_index,
        });
    }

    for unit_instance_id in options.eligible_unit_ids {
        actions.push(LegalAction::AssignDamageToUnit {
            enemy_index,
            attack_index,
            unit_instance_id,
        });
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
    let Some(phase) = crate::pvp::combat_phase_for_state(state) else {
        return;
    };

    let pvp_ranged_blocked = crate::pvp::is_pvp_ranged_blocked(state, player_idx);

    let player = &state.players[player_idx];
    let player_id = &player.id;

    // Move-to-Attack conversions
    if player.move_points > 0 {
        let mut seen_attack_types = Vec::new();
        for modifier in crate::modifiers::modifiers_for(
            &state.active_modifiers,
            crate::modifiers::ModifierTarget::Player(player_id),
        ) {
            if let mk_types::modifier::ModifierEffect::MoveToAttackConversion {
                attack_type, ..
            } = &modifier.effect
            {
                if seen_attack_types.contains(attack_type) {
                    continue;
                }
                seen_attack_types.push(*attack_type);

                let in_correct_phase = match attack_type {
                    mk_types::modifier::CombatValueType::Attack => {
                        phase == CombatPhase::Attack
                    }
                    mk_types::modifier::CombatValueType::Ranged => {
                        phase == CombatPhase::RangedSiege && !pvp_ranged_blocked
                    }
                    _ => false,
                };
                if !in_correct_phase {
                    continue;
                }

                let Some(cost_per_point) = crate::modifiers::effective_move_to_attack_cost(
                    &state.active_modifiers,
                    player_id,
                    *attack_type,
                    None,
                ) else {
                    continue;
                };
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
    if player.influence_points > 0 && phase == CombatPhase::Block {
        let mut seen_elements = Vec::new();
        for modifier in crate::modifiers::modifiers_for(
            &state.active_modifiers,
            crate::modifiers::ModifierTarget::Player(player_id),
        ) {
            if let mk_types::modifier::ModifierEffect::InfluenceToBlockConversion {
                element, ..
            } = &modifier.effect
            {
                if seen_elements.contains(element) {
                    continue;
                }
                seen_elements.push(*element);

                let Some(cost_per_point) =
                    crate::modifiers::effective_influence_to_block_cost(
                        &state.active_modifiers,
                        player_id,
                        *element,
                        None,
                    )
                else {
                    continue;
                };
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

/// Enumerate PayHeroesAssaultInfluence during assault combat.
pub(super) fn enumerate_heroes_assault_payment(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if combat_resolution::validate_pay_heroes_assault_influence(state, player_idx).is_ok() {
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
    for unit in &state.players[player_idx].units {
        if combat_resolution::validate_pay_thugs_damage_influence(
            state,
            player_idx,
            &unit.instance_id,
        )
        .is_ok()
        {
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
    if state.pvp_combat.is_some() {
        let player = &state.players[player_idx];
        let contributing_ids = crate::pvp::pvp_preventable_contributing_unit_ids(state, player_idx);
        if contributing_ids.is_empty() {
            return;
        }
        for banner in player
            .attached_banners
            .iter()
            .filter(|b| b.banner_id.as_str() == CARD_BANNER_OF_FEAR && !b.is_used_this_round)
            .filter(|b| {
                player
                    .units
                    .iter()
                    .any(|u| u.instance_id == b.unit_instance_id && u.state == UnitState::Ready)
            })
        {
            for contrib_id in &contributing_ids {
                actions.push(LegalAction::UseBannerFear {
                    unit_instance_id: banner.unit_instance_id.clone(),
                    enemy_instance_id: CombatInstanceId::from(contrib_id.as_str()),
                    attack_index: 0,
                });
            }
        }
        return;
    }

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
        .filter(|b| b.banner_id.as_str() == CARD_BANNER_OF_FEAR && !b.is_used_this_round)
        .filter(|b| {
            combat_resolution::is_unit_allowed_in_combat(
                combat,
                player,
                b.unit_instance_id.as_str(),
            ) && player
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
            if enemy.is_defeated || !combat_resolution::is_targetable_by_player_effects(enemy) {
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

            let def = match enemy_definition(enemy) {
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
