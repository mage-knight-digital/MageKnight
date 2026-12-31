//! Apply enemy-selection templates for units and card effects.

use crate::action_result::ApplyError;
use crate::combat_resolution;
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
    combat_resolution::active_faced_enemies(combat, Some(player_id.as_str())).filter_map(
        move |(enemy, def)| {
            if enemy.is_volkare() {
                return None;
            }
            // A Faction Leader loses levels only to attacks that mark its dial.
            if template.defeat && enemy.is_faction_leader() {
                return None;
            }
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
                return None;
            }
            if template.exclude_arcane_immune
                && combat_resolution::has_ability(def, EnemyAbilityType::ArcaneImmunity)
            {
                return None;
            }
            if template.exclude_summoners && combat_resolution::is_summoner(def) {
                return None;
            }
            template
                .exclude_resistance
                .is_none_or(|resist| {
                    !combat_resolution::enemy_has_resistance(
                        &state.active_modifiers,
                        enemy,
                        resist,
                        Some(player_id),
                    )
                })
                .then_some(enemy)
        },
    )
}

/// Public wrapper for applying select-enemy effects.
pub fn apply_select_enemy_effects_pub(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &Option<mk_types::ids::UnitInstanceId>,
    enemy_instance_id: &str,
    template: &mk_types::pending::SelectEnemyTemplate,
    undo_stack: Option<&mut crate::undo::UndoStack>,
) -> Result<(), ApplyError> {
    apply_select_enemy_effects(
        state,
        player_idx,
        unit_instance_id,
        enemy_instance_id,
        template,
        undo_stack,
    )
}

/// Apply the template effects to a chosen enemy.
pub(crate) fn apply_select_enemy_effects(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &Option<mk_types::ids::UnitInstanceId>,
    enemy_instance_id: &str,
    template: &mk_types::pending::SelectEnemyTemplate,
    undo_stack: Option<&mut crate::undo::UndoStack>,
) -> Result<(), ApplyError> {
    apply_select_enemy_effects_with_card(
        state,
        player_idx,
        unit_instance_id,
        None,
        enemy_instance_id,
        template,
        undo_stack,
    )
}

/// Apply the template effects to a chosen enemy, preserving `source_card_id` when invoked by a card.
pub(crate) fn apply_select_enemy_effects_with_card(
    state: &mut GameState,
    player_idx: usize,
    unit_instance_id: &Option<mk_types::ids::UnitInstanceId>,
    source_card_id: Option<&mk_types::ids::CardId>,
    enemy_instance_id: &str,
    template: &mk_types::pending::SelectEnemyTemplate,
    undo_stack: Option<&mut crate::undo::UndoStack>,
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
            card_id: source_card_id
                .cloned()
                .unwrap_or_else(|| mk_types::ids::CardId::from(SELECT_COMBAT_ENEMY)),
            player_id: player_id.clone(),
        }
    };

    // General Volkare is completely immune to all special effects (`SelectCombatEnemy`).
    {
        let combat = state
            .combat
            .as_ref()
            .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?;
        if combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == enemy_instance_id)
            .is_some_and(CombatEnemy::is_volkare)
        {
            return Ok(());
        }
    }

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
            .and_then(combat_resolution::enemy_definition)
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
                combat_resolution::enemy_definition(enemy).is_some_and(|def| {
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
                let unit_bonus = compute_unit_combat_bonuses(state, player_idx, unit_idx, uid).0;
                let leadership_bonus = crate::modifiers::consume_leadership_bonus(
                    state,
                    player_idx,
                    mk_types::modifier::LeadershipBonusType::RangedAttack,
                );
                unit_bonus + leadership_bonus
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
                .and_then(combat_resolution::enemy_definition)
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
        if template.single_attack_only {
            let num_attacks = state
                .combat
                .as_deref()
                .and_then(|c| {
                    c.enemies
                        .iter()
                        .find(|e| e.instance_id.as_str() == enemy_instance_id)
                })
                .and_then(combat_resolution::enemy_definition)
                .map(mk_data::enemies::attack_count)
                .unwrap_or(1);
            let unit_index = match &source {
                ModifierSource::Unit { unit_index, .. } => Some(*unit_index),
                _ => None,
            };
            if num_attacks > 1 {
                use crate::effect_queue::continuation::PendingChoiceSource;

                let choice_source = if let Some(uid) = unit_instance_id {
                    PendingChoiceSource::Unit(uid.clone())
                } else if let Some(cid) = source_card_id {
                    PendingChoiceSource::Card(cid.clone())
                } else {
                    PendingChoiceSource::None
                };
                crate::skills::set_enemy_attack_index_choice(
                    state,
                    player_idx,
                    choice_source,
                    enemy_instance_id,
                    num_attacks,
                    mk_types::pending::EnemyAttackIndexTarget::SelectEnemyAttackReduction {
                        amount: template.attack_change,
                        minimum: template.attack_minimum,
                        unit_index,
                    },
                );
            } else {
                push_single_attack_reduction_modifier(
                    state,
                    player_idx,
                    enemy_instance_id,
                    source.clone(),
                    template.attack_change,
                    template.attack_minimum,
                    0,
                );
            }
        } else {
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
        let enemy_idx = state
            .combat
            .as_deref()
            .ok_or_else(|| ApplyError::InternalError("SelectCombatEnemy: no combat".into()))?
            .enemies
            .iter()
            .position(|e| e.instance_id.as_str() == enemy_instance_id);
        if let Some(idx) = enemy_idx {
            if state.combat.as_deref().is_some_and(|c| c.enemies[idx].is_faction_leader()) {
                return Err(ApplyError::InternalError(
                    "SelectCombatEnemy: defeat effects cannot target a Faction Leader".into(),
                ));
            }
            let settlement = crate::combat::settle_defeated_enemies(state, player_idx, &[idx])?;
            crate::combat::maybe_checkpoint_faction_draw(
                undo_stack,
                settlement.faction_tokens_drawn,
            );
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

/// Build a `ModifierSource` for a `SelectCombatEnemy` effect.
pub(crate) fn select_enemy_modifier_source(
    player_id: mk_types::ids::PlayerId,
    card_id: Option<&mk_types::ids::CardId>,
    unit_index: Option<u32>,
) -> mk_types::modifier::ModifierSource {
    if let Some(unit_index) = unit_index {
        mk_types::modifier::ModifierSource::Unit {
            unit_index,
            player_id,
        }
    } else {
        mk_types::modifier::ModifierSource::Card {
            card_id: card_id
                .cloned()
                .unwrap_or_else(|| mk_types::ids::CardId::from(SELECT_COMBAT_ENEMY)),
            player_id,
        }
    }
}

/// Push a combat-duration attack modifier scoped to one attack index of `enemy_instance_id`.
pub(crate) fn push_single_attack_reduction_modifier(
    state: &mut GameState,
    player_idx: usize,
    enemy_instance_id: &str,
    source: mk_types::modifier::ModifierSource,
    amount: i32,
    minimum: u32,
    attack_index: usize,
) {
    use mk_types::modifier::{EnemyStat as ModEnemyStat, ModifierDuration, ModifierScope};

    crate::modifiers::push_modifier(
        state,
        player_idx,
        MODIFIER_ID,
        source,
        ModifierDuration::Combat,
        ModifierScope::OneEnemy {
            enemy_id: enemy_instance_id.to_string(),
        },
        ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Attack,
            amount,
            minimum,
            attack_index: Some(attack_index as u32),
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
    );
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
    if state
        .combat
        .as_ref()
        .is_some_and(|c| c.combat_context == mk_types::enums::CombatContext::GhostlyAttack)
    {
        return;
    }
    if amount > 0 {
        let gained = crate::fame::award_fame(state, player_idx, amount);
        if let Some(ref mut combat) = state.combat {
            combat.fame_gained += gained;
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
    // Ghostly Attacks grant zero rewards, so never record units for retroactive
    // Banner of Glory Fame or consume BannerGloryFameTracking eligibility.
    if state
        .combat
        .as_ref()
        .is_some_and(|c| c.combat_context == mk_types::enums::CombatContext::GhostlyAttack)
    {
        return;
    }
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
