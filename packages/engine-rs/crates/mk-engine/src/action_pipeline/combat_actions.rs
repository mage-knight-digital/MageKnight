//! Combat handlers: block, attack, damage assignment, burning shield, auto-damage.

use std::collections::BTreeMap;

use mk_data::cards::{CARD_BURNING_SHIELD, CARD_SHIELD_BASH, CARD_WOUND};
use mk_data::enemies::{attack_count, get_enemy};
use mk_data::enemy_piles::enemy_id_from_token;
use mk_data::pile_helpers::TokenPileStore;
use mk_types::enums::*;
use mk_types::events::GameEvent;
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, EnemyTokenId, PlayerId};
use mk_types::rng::RngState;
use mk_types::state::*;

use crate::combat_resolution;
use crate::undo::UndoStack;

use super::{ApplyError, ApplyResult};
use super::combat_end;
use super::sites;
use crate::skills::skills_complex;


// Rest functions delegated to turn_flow module

fn combat_ref<'a>(state: &'a GameState, context: &str) -> Result<&'a CombatState, ApplyError> {
    state
        .combat
        .as_deref()
        .ok_or_else(|| ApplyError::InternalError(format!("{context}: not in combat")))
}

fn combat_mut<'a>(
    state: &'a mut GameState,
    context: &str,
) -> Result<&'a mut CombatState, ApplyError> {
    state
        .combat
        .as_deref_mut()
        .ok_or_else(|| ApplyError::InternalError(format!("{context}: not in combat")))
}

fn clear_cold_toughness_block_modifiers(state: &mut GameState, player_id: &PlayerId) {
    state.active_modifiers.retain(|m| {
        !(matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::ColdToughnessBlock { .. }
        ) && crate::modifiers::modifier_applies_to_player(m, player_id))
    });
}

pub(super) fn apply_declare_block(
    state: &mut GameState,
    player_idx: usize,
    enemy_instance_id: &CombatInstanceId,
    attack_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let player_id = state.players[player_idx].id.clone();

    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("DeclareBlock with no combat".into()))?;
    let (enemy_idx, enemy) = combat
        .enemies
        .iter()
        .enumerate()
        .find(|(_, enemy)| enemy.instance_id == *enemy_instance_id)
        .ok_or_else(|| ApplyError::InternalError("DeclareBlock: enemy not found".into()))?;
    let enemy_id = enemy.enemy_id.clone();
    let def = combat_resolution::enemy_definition(enemy)
        .ok_or_else(|| ApplyError::InternalError("DeclareBlock: unknown enemy".into()))?;
    if attack_index >= attack_count(def)
        || attack_index >= enemy.attacks_blocked.len()
        || !combat_resolution::can_attack_player(
            combat,
            enemy,
            &player_id,
            &state.active_modifiers,
        )
        || combat_resolution::attack_is_prevented(enemy, attack_index)
    {
        return Err(ApplyError::InternalError(
            "DeclareBlock: ineligible attack".into(),
        ));
    }
    let attack = combat_resolution::effective_enemy_attack(
        combat,
        enemy,
        def,
        attack_index,
        &state.active_modifiers,
        &player_id,
    );
    let effective_block = combat_resolution::effective_block_elements_for_enemy(
        &state.players[player_idx].combat_accumulator.block_elements,
        def,
        &state.active_modifiers,
        &player_id,
    );
    let block_result = combat_resolution::evaluate_block(
        &effective_block,
        attack.damage,
        attack.element,
        attack.is_swift,
    );

    if block_result.success {
        {
            let combat = combat_mut(state, "DeclareBlock")?;
            let enemy = combat
                .enemies
                .get_mut(enemy_idx)
                .ok_or_else(|| ApplyError::InternalError("DeclareBlock: enemy out of bounds".into()))?;
            let blocked_slot = enemy.attacks_blocked.get_mut(attack_index).ok_or_else(|| {
                ApplyError::InternalError("DeclareBlock: attack_index out of bounds".into())
            })?;
            *blocked_slot = true;
            enemy.is_blocked = enemy.attacks_blocked.iter().all(|&blocked| blocked);
            sync_summoner_blocked_status(combat);
        }

        apply_burning_shield_on_block(state, player_idx, enemy_instance_id, undo_stack)?;
        let excess = block_result.effective_block.saturating_sub(attack.damage);
        apply_shield_bash_on_block(state, player_idx, enemy_instance_id, excess);
    }

    let enemy_fully_blocked = state
        .combat
        .as_ref()
        .is_some_and(|c| c.enemies[enemy_idx].is_blocked);

    // Block is consumed (all accumulated block used for this declaration)
    let player = &mut state.players[player_idx];
    player.combat_accumulator.block = 0;
    player.combat_accumulator.block_elements = ElementalValues::default();
    player.combat_accumulator.assigned_block = 0;
    player.combat_accumulator.assigned_block_elements = ElementalValues::default();
    clear_cold_toughness_block_modifiers(state, &player_id);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::BlockDeclared {
            player_id,
            enemy_id,
            attack_index,
            block_used: block_result.effective_block,
            required_block: block_result.required,
            success: block_result.success,
            enemy_fully_blocked,
        }],
    })
}


const EXPLODING_SHIELD_DEFEAT_PREFIX: &str = "exploding_shield_defeat";

/// Apply Burning Shield / Exploding Shield effects after a successful block.
///
/// - Attack mode: adds fire attack to the player's combat accumulator.
/// - Destroy mode (Exploding Shield): destroys the blocked enemy ONLY once ALL of
///   its attacks are blocked (`enemy.is_blocked`), unless immune (Volkare, Fire
///   Resistance, or Arcane Immunity). When used on an earlier attack of a
///   multi-attack enemy (`!enemy.is_blocked`), records a per-enemy
///   `ModifierEffect::DefeatIfBlocked` marker so subsequent blocks (or zeroed
///   attacks resolved at `EndCombatPhase`) trigger destruction once every attack
///   is blocked.
///
/// The `BurningShieldActive` modifier is consumed (removed) on any successful block,
/// regardless of mode outcome.
pub(super) fn apply_burning_shield_on_block(
    state: &mut GameState,
    player_idx: usize,
    blocked_enemy_id: &CombatInstanceId,
    undo_stack: &mut UndoStack,
) -> Result<(), ApplyError> {
    use mk_types::modifier::{
        BurningShieldMode, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    let pid = state.players[player_idx].id.clone();

    let mut destroy_eligible_now = false;
    let mut should_arm_pending_destroy = false;

    if let Some(idx) = state.active_modifiers.iter().position(|m| {
        crate::modifiers::modifier_applies_to_player(m, &pid)
            && matches!(&m.effect, ModifierEffect::BurningShieldActive { .. })
    }) {
        let (mode, attack_value) = match &state.active_modifiers[idx].effect {
            ModifierEffect::BurningShieldActive {
                mode, attack_value, ..
            } => (*mode, *attack_value),
            _ => unreachable!("matched BurningShieldActive above"),
        };
        // Consumed on ANY successful block, regardless of outcome
        state.active_modifiers.remove(idx);

        match mode {
            BurningShieldMode::Attack => {
                // Fire attack added to accumulator for Attack phase
                let acc = &mut state.players[player_idx].combat_accumulator;
                acc.attack.normal += attack_value;
                acc.attack.normal_elements.fire += attack_value;
            }
            BurningShieldMode::Destroy => {
                let (is_eligible, is_fully_blocked) = {
                    let active_modifiers = &state.active_modifiers;
                    let combat = state.combat.as_deref().ok_or_else(|| {
                        ApplyError::InternalError("BurningShield: not in combat".into())
                    })?;
                    let enemy = combat
                        .enemies
                        .iter()
                        .find(|e| e.instance_id == *blocked_enemy_id)
                        .ok_or_else(|| {
                            ApplyError::InternalError(format!(
                                "BurningShield: unknown enemy {}",
                                blocked_enemy_id.as_str()
                            ))
                        })?;
                    if enemy.is_volkare() || enemy.is_defeated {
                        (false, enemy.is_blocked)
                    } else {
                        let def = combat_resolution::enemy_definition(enemy).ok_or_else(|| {
                            ApplyError::InternalError(format!(
                                "BurningShield: unknown enemy definition {}",
                                enemy.enemy_id.as_str()
                            ))
                        })?;

                        // Destroy fails if fire-resistant or arcane immune
                        let has_fire_resist = combat_resolution::enemy_has_resistance(
                            active_modifiers,
                            enemy,
                            ResistanceElement::Fire,
                            Some(&pid),
                        );
                        let has_arcane_immune = def
                            .abilities
                            .contains(&EnemyAbilityType::ArcaneImmunity);

                        (!has_fire_resist && !has_arcane_immune, enemy.is_blocked)
                    }
                };

                if is_eligible {
                    if is_fully_blocked {
                        destroy_eligible_now = true;
                    } else {
                        should_arm_pending_destroy = true;
                    }
                }
            }
        }
    }

    if should_arm_pending_destroy {
        let already_armed = state.active_modifiers.iter().any(|m| {
            m.id.as_str().starts_with(EXPLODING_SHIELD_DEFEAT_PREFIX)
                && matches!(&m.effect, ModifierEffect::DefeatIfBlocked)
                && crate::modifiers::modifier_applies_to_enemy(
                    m,
                    blocked_enemy_id.as_str(),
                    Some(&pid),
                )
        });
        if !already_armed {
            crate::modifiers::push_modifier(
                state,
                player_idx,
                EXPLODING_SHIELD_DEFEAT_PREFIX,
                ModifierSource::Card {
                    card_id: CardId::from(CARD_BURNING_SHIELD),
                    player_id: pid.clone(),
                },
                ModifierDuration::Combat,
                ModifierScope::OneEnemy {
                    enemy_id: blocked_enemy_id.as_str().to_string(),
                },
                ModifierEffect::DefeatIfBlocked,
            );
        }
    }

    // Check if the blocked enemy is now fully blocked and should be destroyed by either
    // an Exploding Shield used on this final block OR one armed on an earlier attack.
    let enemy_ready_to_destroy = state.combat.as_deref().and_then(|combat| {
        combat
            .enemies
            .iter()
            .position(|e| e.instance_id == *blocked_enemy_id)
            .filter(|&idx| {
                let enemy = &combat.enemies[idx];
                enemy.is_blocked && !enemy.is_defeated && !enemy.is_volkare()
            })
    });

    if let Some(enemy_idx) = enemy_ready_to_destroy {
        let mut had_pending_exploding_shield = false;
        state.active_modifiers.retain(|m| {
            let is_pending_for_enemy = m.id.as_str().starts_with(EXPLODING_SHIELD_DEFEAT_PREFIX)
                && matches!(&m.effect, ModifierEffect::DefeatIfBlocked)
                && crate::modifiers::modifier_applies_to_enemy(
                    m,
                    blocked_enemy_id.as_str(),
                    Some(&pid),
                );
            if is_pending_for_enemy {
                had_pending_exploding_shield = true;
            }
            !is_pending_for_enemy
        });

        if destroy_eligible_now || had_pending_exploding_shield {
            let settlement =
                crate::combat::settle_defeated_enemies(state, player_idx, &[enemy_idx])?;
            crate::combat::maybe_checkpoint_faction_draw(
                Some(undo_stack),
                settlement.faction_tokens_drawn,
            );
        }
    }

    Ok(())
}


/// Apply Shield Bash armor reduction after a successful block.
///
/// When the ShieldBashArmorReduction modifier is active:
/// 1. Calculate undoubled effective block vs undoubled required attack
/// 2. Excess = effective_block - required. If 0 → skip.
/// 3. Push EnemyStat(Armor) modifier: -(excess) with minimum 1, scoped to this enemy.
///
/// The modifier is NOT consumed — it stays active for all blocks in combat.
///
/// Immune enemies (no armor reduction applied):
/// - Ice Resistant (FAQ S7: blue card = ice element)
/// - Summoned (Q6)
/// - Arcane Immune (FAQ S5)
fn apply_shield_bash_on_block(
    state: &mut GameState,
    player_idx: usize,
    blocked_enemy_id: &CombatInstanceId,
    excess: u32,
) {
    use mk_types::modifier::{
        EnemyStat as ModEnemyStat, ModifierDuration, ModifierEffect, ModifierScope, ModifierSource,
    };

    let pid = state.players[player_idx].id.clone();

    // 1. Find ShieldBashArmorReduction modifier for this player. If none → return.
    let has_shield_bash = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(&pid),
    )
    .any(|m| matches!(&m.effect, ModifierEffect::ShieldBashArmorReduction));
    if !has_shield_bash {
        return;
    }

    // 2. Look up the blocked enemy and its definition
    let Some(combat) = state.combat.as_deref() else {
        return;
    };
    let enemy = match combat
        .enemies
        .iter()
        .find(|e| e.instance_id == *blocked_enemy_id)
    {
        Some(e) => e,
        None => return,
    };

    if enemy.is_volkare() {
        return;
    }

    let def = match combat_resolution::enemy_definition(enemy) {
        Some(d) => d,
        None => return,
    };

    // Ice Resistant enemies are immune (FAQ S7: blue card = ice element)
    if combat_resolution::enemy_has_resistance(
        &state.active_modifiers,
        enemy,
        ResistanceElement::Ice,
        Some(&pid),
    ) {
        return;
    }

    // Summoned enemies are immune (Q6)
    if enemy.summoned_by_instance_id.is_some() {
        return;
    }

    // Arcane Immune enemies are immune (FAQ S5)
    if def.abilities.contains(&EnemyAbilityType::ArcaneImmunity) {
        return;
    }

    if excess == 0 {
        return;
    }

    crate::modifiers::push_modifier(
        state,
        player_idx,
        "shield_bash_armor",
        ModifierSource::Card {
            card_id: CardId::from(CARD_SHIELD_BASH),
            player_id: pid,
        },
        ModifierDuration::Combat,
        ModifierScope::OneEnemy {
            enemy_id: blocked_enemy_id.as_str().to_string(),
        },
        ModifierEffect::EnemyStat {
            stat: ModEnemyStat::Armor,
            amount: -(excess as i32),
            minimum: 1,
            attack_index: None,
            per_resistance: false,
            fortified_amount: None,
            exclude_resistance: None,
        },
    );
}


/// Resolve a declared attack: read declared targets/type, clear them, delegate to inner.
pub(super) fn apply_resolve_attack(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    if state.pvp_combat.is_some() {
        return crate::pvp::apply_pvp_resolve_attack(state, player_idx);
    }
    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("ResolveAttack with no combat".into()))?;
    let (Some(target_ids), Some(attack_type)) = (
        combat.declared_attack_targets.as_ref(),
        combat.declared_attack_type,
    ) else {
        return Err(ApplyError::InternalError(
            "ResolveAttack: no declared attack".into(),
        ));
    };
    let targets = target_ids.clone();
    let evaluation = combat_resolution::evaluate_attack(
        state,
        &state.players[player_idx],
        &targets,
        attack_type,
    )
    .ok_or_else(|| ApplyError::InternalError("ResolveAttack: invalid targets".into()))?;

    let combat = combat_mut(state, "ResolveAttack")?;
    combat.declared_attack_targets = None;
    combat.declared_attack_type = None;

    // Defend triggers on declaration and persists even if the defender dies (FAQ S28/S29).
    for assignment in evaluation.defend {
        combat.used_defend.insert(
            assignment.defender.to_string(),
            assignment.target.to_string(),
        );
        combat
            .defend_bonuses
            .insert(assignment.target.to_string(), assignment.bonus);
    }
    let result = evaluation.result;
    let target_indices = evaluation.target_indices;
    let leader_outcomes = evaluation.leader_outcomes;
    let enemy_ids = target_indices
        .iter()
        .map(|&index| combat.enemies[index].enemy_id.clone())
        .collect();

    let phase = combat_ref(state, "ResolveAttack")?.phase;
    let in_ranged_siege = phase == CombatPhase::RangedSiege;
    let in_attack = phase == CombatPhase::Attack;
    let siege_only = evaluation.siege_only;

    // A reduced Faction Leader is still fighting, so the attack did not defeat every target.
    let defeated_all_targets =
        result.success && leader_outcomes.iter().all(|outcome| outcome.defeats_leader);

    // Phase 3: Apply mutations on success
    let mut total_fame_gained = 0u32;
    let mut non_summoned_defeats = 0u32;
    if result.success {
        // A leader only counts as defeated once its level 1 is marked; until then it
        // keeps fighting at its frozen level.
        let defeated_indices: Vec<usize> = target_indices
            .iter()
            .copied()
            .filter(|&index| {
                leader_outcomes
                    .iter()
                    .all(|outcome| outcome.enemy_index != index || outcome.defeats_leader)
            })
            .collect();
        let settlement =
            crate::combat::settle_defeated_enemies(state, player_idx, &defeated_indices)?;
        crate::combat::maybe_checkpoint_faction_draw(
            Some(undo_stack),
            settlement.faction_tokens_drawn,
        );
        non_summoned_defeats = settlement.non_summoned_count;
        total_fame_gained = settlement.total_fame_gained;
        total_fame_gained += mark_faction_leader_levels(state, player_idx, &leader_outcomes)?;

        // Hook: SoulHarvesterCrystalTracking — award crystals per defeated enemy (suppressed in Ghostly Attacks)
        if combat_ref(state, "ResolveAttack")?.combat_context != CombatContext::GhostlyAttack {
            resolve_soul_harvester_crystals(state, player_idx, &settlement.defeated_summoned_flags);
        }
    }

    let player_id = state.players[player_idx].id.clone();

    // Mark used attack as assigned (consumed whether success or failure).
    // In RangedSiege and Attack phases, consume per pool while preserving any
    // Possess-restricted amounts excluded from the declared targets.
    let (excluded_normal, excluded_siege) =
        crate::modifiers::possess_excluded_elements(&state.active_modifiers, &player_id, &targets);
    let accumulator = &mut state.players[player_idx].combat_accumulator;
    if in_ranged_siege || in_attack {
        let remaining = combat_resolution::unspent_attack(accumulator);
        if in_attack {
            let normal_avail =
                combat_resolution::subtract_elements(&remaining.normal_elements, &excluded_normal);
            accumulator.assigned_attack.normal_elements = combat_resolution::add_elements(
                &accumulator.assigned_attack.normal_elements,
                &normal_avail,
            );
        }
        let siege_avail =
            combat_resolution::subtract_elements(&remaining.siege_elements, &excluded_siege);
        accumulator.assigned_attack.siege_elements = combat_resolution::add_elements(
            &accumulator.assigned_attack.siege_elements,
            &siege_avail,
        );
        accumulator.assigned_attack.ranged_elements = combat_resolution::add_elements(
            &accumulator.assigned_attack.ranged_elements,
            &remaining.ranged_elements,
        );
    } else {
        let assigned = match attack_type {
            CombatType::Melee => &mut accumulator.assigned_attack.normal_elements,
            CombatType::Ranged => &mut accumulator.assigned_attack.ranged_elements,
            CombatType::Siege => &mut accumulator.assigned_attack.siege_elements,
        };
        *assigned = combat_resolution::add_elements(assigned, &evaluation.spent_attack);
    }

    crate::modifiers::consume_possess_attack_restrictions(
        &mut state.active_modifiers,
        &player_id,
        &targets,
        in_ranged_siege,
        attack_type,
    );

    // Consume per-enemy attack bonuses for resolved targets
    if let Some(combat) = state.combat.as_mut() {
        for target_id in &targets {
            combat.per_enemy_attack.remove(target_id.as_str());
        }
    }

    // Hook: AttackDefeatFame — drain matching trackers (even on failure or 0 defeats)
    // and apply Chivalry Rep/Fame bonuses + Explosive Bolt Armor -1 prompts.
    resolve_attack_defeat_bonuses(
        state,
        player_idx,
        AttackDefeatContext {
            in_ranged_siege,
            attack_type,
            siege_only,
            non_summoned_defeats,
        },
        &mut total_fame_gained,
        undo_stack,
    )?;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::AttackResolved {
            player_id,
            attack_type,
            enemy_ids,
            effective_attack: result.effective_attack,
            total_armor: result.total_armor,
            defeated: defeated_all_targets,
            fame_gained: total_fame_gained,
        }],
    })
}


/// Record the attacker's Shield tokens on each reduced Faction Leader, pay the printed
/// Fame per marked level, and lock the leader against a second attack by this player
/// this phase. The level marker itself only moves in `combat_end`. Returns the Fame paid.
fn mark_faction_leader_levels(
    state: &mut GameState,
    player_idx: usize,
    outcomes: &[combat_resolution::FactionLeaderAttackOutcome],
) -> Result<u32, ApplyError> {
    let player_id = state.players[player_idx].id.clone();
    let mut fame = 0;
    for outcome in outcomes {
        let (instance_id, origin) = {
            let enemy = &combat_ref(state, "ResolveAttack")?.enemies[outcome.enemy_index];
            (enemy.instance_id.clone(), enemy.origin.clone())
        };
        let CombatEnemyOrigin::FactionLeader { level, hex_coord, .. } = origin else {
            return Err(ApplyError::InternalError(
                "ResolveAttack: leader outcome for a non-leader".into(),
            ));
        };
        // Scenario setup creates the marker; synthetic fixtures get one from the entry.
        let leader = state
            .faction_leaders
            .entry(outcome.faction)
            .or_insert_with(|| FactionLeaderState {
                faction: outcome.faction,
                initial_level: level,
                current_level: level,
                marked_levels: BTreeMap::new(),
                position: hex_coord,
                defeated: false,
            });
        for &marked in &outcome.marked_levels {
            leader.marked_levels.insert(marked, player_id.clone());
        }
        let gained = crate::fame::award_fame(state, player_idx, outcome.fame_gained);
        let combat = combat_mut(state, "ResolveAttack")?;
        combat.fame_gained += gained;
        combat
            .faction_leader_attacked_in_phase
            .insert((instance_id, player_id.clone()));
        fame += gained;
    }
    Ok(fame)
}

pub(super) fn apply_spend_move_on_cumbersome(
    state: &mut GameState,
    player_idx: usize,
    enemy_instance_id: &CombatInstanceId,
) -> Result<ApplyResult, ApplyError> {
    let player = &state.players[player_idx];
    if player.move_points == 0 {
        return Err(ApplyError::InternalError(
            "SpendMoveOnCumbersome: no move points".into(),
        ));
    }
    let combat = state
        .combat
        .as_ref()
        .filter(|combat| combat.phase == CombatPhase::Block)
        .ok_or_else(|| ApplyError::InternalError("SpendMoveOnCumbersome: outside Block".into()))?;
    let target = combat
        .enemies
        .iter()
        .find(|enemy| {
            enemy.instance_id == *enemy_instance_id
                && combat_resolution::can_attack_player(
                    combat,
                    enemy,
                    &player.id,
                    &state.active_modifiers,
                )
        })
        .and_then(|enemy| {
            combat_resolution::next_cumbersome_attack(
                combat,
                enemy,
                &state.active_modifiers,
                &player.id,
            )
        })
        .ok_or_else(|| {
            ApplyError::InternalError("SpendMoveOnCumbersome: no reducible attack".into())
        })?;

    state.players[player_idx].move_points -= 1;
    let combat = combat_mut(state, "SpendMoveOnCumbersome")?;
    *combat
        .cumbersome_attack_reductions
        .entry(enemy_instance_id.to_string())
        .or_default()
        .entry(target)
        .or_default() += 1;

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}


/// Returns `(draw_color, count)` if `def` has `Summon` or `SummonGreen` abilities
/// (either top-level or per-attack, e.g. Dragon Summoner's 2× Brown Summon).
fn enemy_summon_spec(def: &mk_data::enemies::EnemyDefinition) -> Option<(EnemyColor, usize)> {
    let is_summon = combat_resolution::has_ability(def, EnemyAbilityType::Summon);
    let is_summon_green = combat_resolution::has_ability(def, EnemyAbilityType::SummonGreen);

    if is_summon || is_summon_green {
        let color = if is_summon_green {
            EnemyColor::Green
        } else {
            EnemyColor::Brown
        };
        let count = def
            .attacks
            .map(|attacks| {
                attacks
                    .iter()
                    .filter(|a| {
                        matches!(
                            a.ability,
                            Some(EnemyAbilityType::Summon | EnemyAbilityType::SummonGreen)
                        )
                    })
                    .count()
            })
            .filter(|&n| n > 0)
            .unwrap_or(1);
        return Some((color, count));
    }

    if let Some(attacks) = def.attacks {
        let per_attack_summons: Vec<_> = attacks
            .iter()
            .filter(|a| {
                matches!(
                    a.ability,
                    Some(EnemyAbilityType::Summon | EnemyAbilityType::SummonGreen)
                )
            })
            .collect();
        if !per_attack_summons.is_empty() {
            let color = if per_attack_summons
                .iter()
                .any(|a| a.ability == Some(EnemyAbilityType::SummonGreen))
            {
                EnemyColor::Green
            } else {
                EnemyColor::Brown
            };
            return Some((color, per_attack_summons.len()));
        }
    }

    None
}

struct SummonDraw {
    color: EnemyColor,
    faction: Option<Faction>,
    count: usize,
}

struct SummonedEnemy {
    instance_id: String,
    enemy_id: String,
    token_id: EnemyTokenId,
    color: EnemyColor,
    num_attacks: usize,
    summoner_instance_id: String,
}

struct SummonResolution {
    summoned_enemies: Vec<SummonedEnemy>,
    intermediate_tokens_to_discard: Vec<(EnemyTokenId, EnemyColor)>,
    drew_any_token: bool,
    next_id: usize,
}

impl SummonResolution {
    /// Draw `draw.count` tokens for a summoner linked to `root_summoner_instance_id`,
    /// recursively resolving any drawn token that is itself a summoner. Intermediate
    /// summoned summoners are held aside until all Block-phase summons finish so they
    /// cannot be reshuffled back into the same draw wave.
    ///
    /// Returns `true` iff at least one replacement token was drawn for this summoner.
    fn resolve_draws(
        &mut self,
        enemy_tokens: &mut EnemyTokenPiles,
        rng: &mut RngState,
        root_summoner_instance_id: &str,
        draw: SummonDraw,
    ) -> bool {
        let mut any_drawn = false;

        for _ in 0..draw.count {
            let token = match draw.faction {
                Some(faction) => mk_data::enemy_piles::draw_faction_enemy_or_substitute(
                    enemy_tokens,
                    draw.color,
                    faction,
                    rng,
                )
                .map(|drawn| drawn.token_id),
                None => enemy_tokens.draw_token(draw.color, rng),
            };

            let Some(token_id) = token else {
                continue;
            };
            self.drew_any_token = true;

            let enemy_id_str = enemy_id_from_token(&token_id);
            let Some(summoned_def) = get_enemy(&enemy_id_str) else {
                continue;
            };

            any_drawn = true;

            // Chain if the drawn token is itself a summoner (e.g. Shrouded Necromancers,
            // Orc Summoners, or Dragon Summoner). Substitute draws keep scenario allegiance.
            // If the downstream pile is empty (`resolve_draws` returns false), the unreplaced
            // summoned summoner intentionally falls through as a 0-attack leaf `SummonedEnemy`
            // so the root summoner remains hidden during Block/AssignDamage and the drawn
            // token is returned to discard before Attack.
            if let Some((chained_color, chained_count)) = enemy_summon_spec(summoned_def) {
                let chained_draw = SummonDraw {
                    color: chained_color,
                    faction: summoned_def.faction.or(draw.faction),
                    count: chained_count,
                };
                if self.resolve_draws(enemy_tokens, rng, root_summoner_instance_id, chained_draw) {
                    self.intermediate_tokens_to_discard
                        .push((token_id, summoned_def.color));
                    continue;
                }
            }

            let num_attacks = attack_count(summoned_def);
            let instance_id = format!("summoned_{}_{}", self.next_id, enemy_id_str);
            self.next_id += 1;

            self.summoned_enemies.push(SummonedEnemy {
                instance_id,
                enemy_id: enemy_id_str,
                token_id,
                color: summoned_def.color,
                num_attacks,
                summoner_instance_id: root_summoner_instance_id.to_string(),
            });
        }

        any_drawn
    }
}

/// Resolve summon abilities at the start of the Block phase.
///
/// For each undefeated enemy with Summon, SummonGreen, or Faction Leader summons:
/// - Draw from the matching pile (recursively chaining if a drawn token is itself a summoner)
/// - Create CombatEnemy with `summoned_by_instance_id` linking to the original root summoner
/// - Mark the root summoner as hidden (doesn't deal damage during Block/AssignDamage)
/// - Return any replaced intermediate summoned summoner tokens to their discard piles
///
/// For enemies with per-attack Summon (like Dragon Summoner), each Summon attack
/// triggers a separate draw.
/// Returns `Ok(true)` iff at least one draw pulled a token from `state.enemy_tokens`
/// (revealing hidden information / potentially reshuffling the discard pile via RNG).
pub(super) fn resolve_summons(state: &mut GameState, player_idx: usize) -> Result<bool, ApplyError> {
    let player_id = &state.players[player_idx].id;
    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("resolve_summons: no combat".into()))?;

    // Collect summon requests before mutating
    struct SummonRequest {
        summoner_idx: usize,
        summoner_instance_id: String,
        draw: SummonDraw,
    }

    let mut requests: Vec<SummonRequest> = Vec::new();

    for (idx, enemy) in combat.enemies.iter().enumerate() {
        if !combat_resolution::can_attack_player(combat, enemy, player_id, &state.active_modifiers) {
            continue;
        }

        let def = match combat_resolution::enemy_definition(enemy) {
            Some(d) => d,
            None => continue,
        };

        // Faction Leader levels with printed summons (e.g. Dark Crusader 4/7/10): one
        // summoned enemy per listed color, read from the frozen origin level.
        if let CombatEnemyOrigin::FactionLeader { level, .. } = &enemy.origin {
            if let Some(stats) = mk_data::faction_leaders::get_faction_leader_level_stats(
                enemy.enemy_id.as_str(),
                *level,
            ) {
                for &color in stats.summons {
                    requests.push(SummonRequest {
                        summoner_idx: idx,
                        summoner_instance_id: enemy.instance_id.as_str().to_string(),
                        draw: SummonDraw {
                            color,
                            faction: def.faction,
                            count: 1,
                        },
                    });
                }
                if !stats.summons.is_empty() {
                    continue;
                }
            }
        }

        if let Some((color, count)) = enemy_summon_spec(def) {
            requests.push(SummonRequest {
                summoner_idx: idx,
                summoner_instance_id: enemy.instance_id.as_str().to_string(),
                draw: SummonDraw {
                    color,
                    faction: def.faction,
                    count,
                },
            });
        }
    }

    if requests.is_empty() {
        return Ok(false);
    }

    // Process summon requests — draw from piles (needs &mut state for rng + enemy_tokens)
    let mut resolution = SummonResolution {
        summoned_enemies: Vec::new(),
        intermediate_tokens_to_discard: Vec::new(),
        drew_any_token: false,
        next_id: combat_ref(state, "ResolveSummons")?.enemies.len(),
    };
    let mut summoner_indices_to_hide: Vec<usize> = Vec::new();

    for request in requests {
        if resolution.resolve_draws(
            &mut state.enemy_tokens,
            &mut state.rng,
            &request.summoner_instance_id,
            request.draw,
        ) {
            summoner_indices_to_hide.push(request.summoner_idx);
        }
    }

    // Discard replaced intermediate summoned summoner tokens once all draws finish.
    for (token_id, color) in &resolution.intermediate_tokens_to_discard {
        state.enemy_tokens.discard_token(*color, token_id);
    }

    // Apply mutations to combat state
    let acting_player_id = state.players[player_idx].id.as_str().to_string();
    let combat = combat_mut(state, "ResolveSummons")?;

    for summoned in resolution.summoned_enemies {
        let summoned_id = summoned.instance_id.clone();
        combat.enemies.push(crate::combat::build_combat_enemy(
            CombatInstanceId::from(summoned.instance_id),
            EnemyId::from(summoned.enemy_id),
            summoned.num_attacks,
            false,
            Some(CombatInstanceId::from(summoned.summoner_instance_id)),
            CombatEnemyOrigin::Summoned {
                token_id: summoned.token_id,
                color: summoned.color,
            },
        ));
        if let Some(assignments) = combat.enemy_assignments.as_mut() {
            assignments
                .entry(acting_player_id.clone())
                .or_default()
                .push(summoned_id);
        }
    }

    for &idx in &summoner_indices_to_hide {
        combat.enemies[idx].is_summoner_hidden = true;
    }

    Ok(resolution.drew_any_token)
}


pub(super) fn apply_end_combat_phase(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    if state.pvp_combat.is_some() {
        return crate::pvp::apply_pvp_end_combat_phase(state, player_idx);
    }
    let player_id = state.players[player_idx].id.clone();
    let mut phase_events: Vec<GameEvent> = Vec::new();

    let phase = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("EndCombatPhase with no combat".into()))?
        .phase;

    match phase {
        CombatPhase::RangedSiege => {
            // Clear any active attack declaration (player chose to end phase, abandoning the attack)
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
                combat.declared_attack_targets = None;
                combat.declared_attack_type = None;
            }
            // Check whether any ranged/siege attack occurred in this phase
            let no_ranged_siege_attack = {
                let c = combat_ref(state, "EndCombatPhase")?;
                let assigned = &state.players[player_idx].combat_accumulator.assigned_attack;
                let r = &assigned.ranged_elements;
                let s = &assigned.siege_elements;
                c.phase_defeats == 0
                    && r.physical == 0
                    && r.fire == 0
                    && r.ice == 0
                    && r.cold_fire == 0
                    && s.physical == 0
                    && s.fire == 0
                    && s.ice == 0
                    && s.cold_fire == 0
            };
            if no_ranged_siege_attack {
                phase_events.push(GameEvent::CombatPhaseEnded {
                    player_id: player_id.clone(),
                    phase: CombatPhase::RangedSiege,
                    summary: Some("Skipped Ranged/Siege".to_string()),
                });
            }

            // Clear all attack pools — rules: "You may not save Attack points for later use"
            let accumulator = &mut state.players[player_idx].combat_accumulator;
            accumulator.attack = AccumulatedAttack::default();
            accumulator.assigned_attack = AccumulatedAttack::default();
            crate::combat::clear_attack_defeat_trackers(&mut state.players[player_idx]);

            // Clear ranged/siege per-enemy bonuses (Forked Lightning, Sorcerers).
            // Rules: attack points don't carry across phases.
            combat_mut(state, "EndCombatPhase")?.per_enemy_attack.clear();

            // Hook: BowPhaseFameTracking — award fame for enemies defeated in Ranged/Siege and expire.
            settle_and_expire_bow_phase_fame(state, player_idx)?;

            // Early combat collapse: once `CombatState::is_won()` holds (all enemies
            // defeated in standard combat, or Volkare Ranged/Siege troop wipeout with no
            // surviving rampagers), end combat right away (irreversible checkpoint);
            // in Volkare combat with surviving rampagers, cancel Volkare's attack and
            // proceed to Block for the rampagers.
            if combat_ref(state, "EndCombatPhase")?.is_won() {
                undo_stack.set_checkpoint();
                return finish_combat_phase(state, player_idx);
            }
            if combat_ref(state, "EndCombatPhase")
                .is_ok_and(|c| c.is_volkare_combat() && c.all_volkare_troops_defeated())
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
                for enemy in &mut combat.enemies {
                    if enemy.is_volkare() {
                        enemy.attacks_cancelled.fill(true);
                    }
                }
            }

            let combat = combat_mut(state, "EndCombatPhase")?;
            combat.phase = CombatPhase::Block;
            combat.faction_leader_attacked_in_phase.clear();

            // Resolve summons at the start of Block phase; checkpoint only if a hidden token was drawn.
            if resolve_summons(state, player_idx)? {
                undo_stack.set_checkpoint();
            }

            if let Some(event) =
                advance_interactive_combat_reveal(state, player_idx, CombatPhase::Block)
            {
                undo_stack.set_checkpoint();
                phase_events.push(event);
            }

            phase_events.push(GameEvent::CombatPhaseChanged {
                phase: CombatPhase::Block,
                summary: None,
            });
        }
        CombatPhase::Block => {
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
                combat.declared_attack_targets = None;
                combat.declared_attack_type = None;
            }
            record_zeroed_attacks_as_blocked(state, &player_id)?;

            // Check whether player skipped blocking (unblocked attacks exist and nothing was blocked)
            let (any_attack_blocked, any_unblocked_attack) = {
                let c = combat_ref(state, "EndCombatPhase")?;
                let mut blocked = false;
                let mut unblocked = false;
                for enemy in &c.enemies {
                    if !combat_resolution::can_attack_player(
                        c, enemy, &player_id, &state.active_modifiers,
                    ) {
                        continue;
                    }
                    let def = combat_resolution::enemy_definition(enemy);
                    for (i, &is_blocked) in enemy.attacks_blocked.iter().enumerate() {
                        if enemy.attacks_cancelled.get(i).copied().unwrap_or(false) {
                            continue;
                        }
                        if is_blocked {
                            blocked = true;
                        } else if def.is_none_or(|def| {
                            combat_resolution::effective_enemy_attack(
                                c, enemy, def, i, &state.active_modifiers, &player_id,
                            ).damage > 0
                        }) {
                            unblocked = true;
                        }
                    }
                }
                (blocked, unblocked)
            };
            if any_unblocked_attack && !any_attack_blocked {
                phase_events.push(GameEvent::CombatPhaseEnded {
                    player_id: player_id.clone(),
                    phase: CombatPhase::Block,
                    summary: Some("Skipped Block".to_string()),
                });
            }

            // Check DefeatIfBlocked: enemies with the modifier whose ALL attacks are blocked → defeated
            let defeat_indices: Vec<usize> = {
                let combat = combat_ref(state, "EndCombatPhase")?;
                let mut indices = Vec::new();
                for (idx, enemy) in combat.enemies.iter().enumerate() {
                    if enemy.is_defeated
                        || enemy.is_volkare()
                        || !combat_resolution::player_faces_enemy(
                            combat,
                            player_id.as_str(),
                            enemy,
                        )
                    {
                        continue;
                    }
                    if !combat_resolution::has_defeat_if_blocked_for_player(
                        &state.active_modifiers,
                        enemy.instance_id.as_str(),
                        Some(&player_id),
                    ) {
                        continue;
                    }
                    if !enemy.attacks_blocked.is_empty()
                        && enemy.attacks_blocked.iter().all(|&blocked| blocked)
                    {
                        indices.push(idx);
                    }
                }
                indices
            };
            if !defeat_indices.is_empty() {
                let settlement = crate::combat::settle_defeated_enemies(state, player_idx, &defeat_indices)?;
                crate::combat::maybe_checkpoint_faction_draw(
                    Some(undo_stack),
                    settlement.faction_tokens_drawn,
                );
            }

            // Settle and expire BowPhaseFameTracking and reset per-phase defeats before
            // either early collapse or entering AssignDamage.
            settle_and_expire_bow_phase_fame(state, player_idx)?;

            // Early combat collapse: if all enemies are already defeated (e.g. via
            // BurningShieldMode::Destroy, SelectCombatEnemy defeat, or DefeatIfBlocked
            // above), or Volkare's attack is blocked/cancelled/zeroed with no living
            // non-Volkare enemies, end combat directly instead of stepping through empty
            // AssignDamage and Attack phases.
            if combat_ref(state, "EndCombatPhase")?.is_won() {
                undo_stack.set_checkpoint();
                return finish_combat_phase(state, player_idx);
            }

            // Clear block accumulator
            let accumulator = &mut state.players[player_idx].combat_accumulator;
            accumulator.block = 0;
            accumulator.block_elements = ElementalValues::default();
            accumulator.swift_block_elements = ElementalValues::default();
            accumulator.assigned_block = 0;
            accumulator.assigned_block_elements = ElementalValues::default();
            clear_cold_toughness_block_modifiers(state, &player_id);

            // Set all_damage_blocked_this_phase for conditional effects (e.g. BlockedSuccessfully)
            let all_blocked = {
                let combat = combat_ref(state, "EndCombatPhase")?;
                combat
                    .enemies
                    .iter()
                    .filter(|enemy| {
                        let volkare_cancelled = enemy.is_volkare()
                            && enemy.attacks_cancelled.iter().all(|&c| c);
                        !enemy.is_defeated
                            && !enemy.is_summoner_hidden
                            && !volkare_cancelled
                            && combat_resolution::player_faces_enemy(
                                combat,
                                player_id.as_str(),
                                enemy,
                            )
                    })
                    .all(|enemy| enemy.is_blocked)
            };
            combat_mut(state, "EndCombatPhase")?.all_damage_blocked_this_phase = all_blocked;

            // Enter interactive AssignDamage if any unassigned attack has an eligible
            // unit option, an unpaid payable Thugs unit exists, or enemy order can
            // affect hero wounds/hand state. Otherwise, auto-assign remaining damage.
            let needs_interactive_assign_damage = {
                let combat = combat_ref(state, "EndCombatPhase")?;
                let player = &state.players[player_idx];
                let has_unit_damage_option = combat_resolution::unassigned_attacks(
                    combat,
                    &player_id,
                    &state.active_modifiers,
                )
                .any(|(enemy_idx, _, attack)| {
                    !combat_resolution::damage_assignment_options(
                        combat,
                        player,
                        &combat.enemies[enemy_idx],
                        &attack,
                        &state.active_modifiers,
                    )
                    .eligible_unit_ids
                    .is_empty()
                }) || combat_resolution::has_payable_thugs_for_pending_damage(state, player_idx);
                has_unit_damage_option
                    || combat_resolution::selectable_unassigned_attacks(
                        combat,
                        player,
                        &state.active_modifiers,
                    )
                    .len()
                        > 1
            };

            if needs_interactive_assign_damage {
                combat_mut(state, "EndCombatPhase")?.phase = CombatPhase::AssignDamage;
                phase_events.push(GameEvent::CombatPhaseChanged {
                    phase: CombatPhase::AssignDamage,
                    summary: None,
                });
            } else {
                // Auto-assign all damage (no unit choices remain)
                let auto_damage_events = apply_auto_damage(state, player_idx, Some(undo_stack))?;
                combat_mut(state, "EndCombatPhase")?.phase = CombatPhase::AssignDamage;
                let summary = if auto_damage_events.is_empty() {
                    Some("No unblocked damage".to_string())
                } else {
                    None
                };
                phase_events.push(GameEvent::CombatPhaseChanged {
                    phase: CombatPhase::AssignDamage,
                    summary,
                });
                phase_events.extend(auto_damage_events);
            }
        }
        CombatPhase::AssignDamage => {
            {
                let combat = combat_ref(state, "EndCombatPhase")?;
                if combat_resolution::unassigned_attacks(
                    combat,
                    &player_id,
                    &state.active_modifiers,
                )
                .next()
                .is_some()
                {
                    return Err(ApplyError::InternalError(
                        "EndCombatPhase: unassigned enemy damage remains".into(),
                    ));
                }
            }
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
                combat.declared_attack_targets = None;
                combat.declared_attack_type = None;
            }
            // Paralyze non-wound hand discard already executes immediately inside
            // `apply_assign_damage_to_hero` (official FAQ / #1643) so cards drawn by
            // Rush of Adrenaline afterward are not wiped out on phase transition.

            // Settle and expire BowPhaseFameTracking and reset per-phase defeats before
            // either early collapse/Ghostly exit or entering Attack.
            settle_and_expire_bow_phase_fame(state, player_idx)?;

            // Early combat collapse: skip empty Attack phase once combat is won (after
            // applying any Paralyze hand discard above). Ghostly Attacks also end directly
            // after AssignDamage with no Attack phase (#505).
            let should_end_after_damage = {
                let combat = combat_ref(state, "EndCombatPhase")?;
                combat.is_won() || combat.combat_context == CombatContext::GhostlyAttack
            };
            if should_end_after_damage {
                undo_stack.set_checkpoint();
                return finish_combat_phase(state, player_idx);
            }

            // Possess: grant deferred Attack-phase attacks before summon cleanup removes
            // undefeated summoned enemies (defeated enemies are still forfeited).
            crate::effect_queue::apply_pending_possess_attacks(state);

            // Remove undefeated summoned enemies (they don't persist to Attack phase)
            // and return all summon tokens (defeated or undefeated) to their color discard pile.
            let mut discarded_summons = Vec::new();
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
                sync_summoner_blocked_status(combat);
                combat.enemies.retain_mut(|e| {
                    if e.is_summoned() {
                        if let CombatEnemyOrigin::Summoned {
                            ref token_id,
                            color,
                        } = e.origin
                        {
                            discarded_summons.push((token_id.clone(), color));
                            e.origin = CombatEnemyOrigin::SummonedReturned;
                        }
                        e.is_defeated
                    } else {
                        true
                    }
                });

                // Unhide summoners
                for enemy in &mut combat.enemies {
                    if combat.enemy_assignments.as_ref().is_none_or(|map| {
                        map.get(player_id.as_str())
                            .is_some_and(|ids| ids.iter().any(|id| id == enemy.instance_id.as_str()))
                    }) {
                        enemy.is_summoner_hidden = false;
                    }
                }

                combat.phase = CombatPhase::Attack;
                combat.faction_leader_attacked_in_phase.clear();
            }

            for (token_id, color) in &discarded_summons {
                state.enemy_tokens.discard_token(*color, token_id);
            }

            // Dueling: grant Attack 1 Physical at Block→Attack transition
            skills_complex::apply_dueling_attack_bonus(state, player_idx);
            // Dodge and Weave: grant deferred Physical Melee Attack if no pre-attack wounds
            crate::effect_queue::apply_dodge_and_weave_attack_bonus(state, player_idx);

            if let Some(event) =
                advance_interactive_combat_reveal(state, player_idx, CombatPhase::Attack)
            {
                undo_stack.set_checkpoint();
                phase_events.push(event);
            }

            phase_events.push(GameEvent::CombatPhaseChanged {
                phase: CombatPhase::Attack,
                summary: None,
            });
        }
        CombatPhase::Attack => {
            settle_and_expire_bow_phase_fame(state, player_idx)?;
            // Combat completion is unconditionally irreversible (classified as Checkpoint
            // by undo_policy: conquest rewards, RNG rolls, token reconciliation, scenario end).
            return finish_combat_phase(state, player_idx);
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: phase_events,
    })
}

/// Award `BowPhaseFameTracking` bonus Fame for non-summoned enemies defeated during
/// the current combat phase (unless in a Ghostly Attack), reset `phase_defeats`,
/// and expire that player's `BowPhaseFameTracking` modifiers at phase exit.
fn settle_and_expire_bow_phase_fame(
    state: &mut GameState,
    player_idx: usize,
) -> Result<(), ApplyError> {
    let player_id = state.players[player_idx].id.clone();
    let (phase_defeats, is_ghostly_attack) = {
        let combat = combat_mut(state, "EndCombatPhase")?;
        let defeats = combat.phase_defeats;
        combat.phase_defeats = 0;
        (defeats, combat.combat_context == CombatContext::GhostlyAttack)
    };
    if phase_defeats > 0 && !is_ghostly_attack {
        let bonus_fame: u32 = crate::modifiers::modifiers_for(
            &state.active_modifiers,
            crate::modifiers::ModifierTarget::Player(&player_id),
        )
        .filter_map(|m| match &m.effect {
            mk_types::modifier::ModifierEffect::BowPhaseFameTracking { fame_per_enemy } => {
                Some(fame_per_enemy * phase_defeats)
            }
            _ => None,
        })
        .sum();
        if bonus_fame > 0 {
            let gained = crate::fame::award_fame(state, player_idx, bonus_fame);
            combat_mut(state, "EndCombatPhase")?.fame_gained += gained;
        }
    }
    state.active_modifiers.retain(|m| {
        !(matches!(
            m.effect,
            mk_types::modifier::ModifierEffect::BowPhaseFameTracking { .. }
        ) && crate::modifiers::modifier_applies_to(
            m,
            crate::modifiers::ModifierTarget::Player(&player_id),
        ))
    });
    Ok(())
}


fn finish_combat_phase(state: &mut GameState, player_idx: usize) -> Result<ApplyResult, ApplyError> {
    if let Some(result) = combat_end::end_combat(state, player_idx) {
        return super::end_turn_result_to_apply(Ok(result), state);
    }
    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Interactive Combat (`#488`): overseer secretly chooses one of the 6 spare mana die colors.
pub(super) fn apply_select_interactive_combat_color(
    state: &mut GameState,
    player_idx: usize,
    color: ManaColor,
) -> Result<ApplyResult, ApplyError> {
    let actor_id = state.players[player_idx].id.clone();
    let fighting_player_id = crate::legal_actions::turn_owner_player_id(state)
        .cloned()
        .ok_or_else(|| {
            ApplyError::InternalError(
                "SelectInteractiveCombatColor: no fighting player".into(),
            )
        })?;
    let combat = combat_mut(state, "SelectInteractiveCombatColor")?;
    let ic = combat.interactive_combat.as_mut().ok_or_else(|| {
        ApplyError::InternalError(
            "SelectInteractiveCombatColor: no interactive combat state".into(),
        )
    })?;
    if ic.reveal_status != InteractiveCombatRevealStatus::AwaitingSelection {
        return Err(ApplyError::InternalError(
            "SelectInteractiveCombatColor: die already selected".into(),
        ));
    }
    if actor_id != ic.overseer_id {
        return Err(ApplyError::InternalError(
            "SelectInteractiveCombatColor: caller is not the overseer".into(),
        ));
    }
    ic.selected_color = Some(color);
    let revealed_color = if color == ManaColor::White {
        ic.reveal_status = InteractiveCombatRevealStatus::Revealed;
        Some(color)
    } else {
        ic.reveal_status = InteractiveCombatRevealStatus::RuledOutWhite;
        None
    };

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![
            GameEvent::InteractiveCombatDieSelected {
                overseer_id: actor_id,
                fighting_player_id: fighting_player_id.clone(),
            },
            GameEvent::InteractiveCombatDieRevealed {
                fighting_player_id,
                phase: CombatPhase::RangedSiege,
                revealed_color,
            },
        ],
    })
}

/// Interactive Combat (`#488`): advance the hidden die reveal state at `Block` or `Attack` start.
///
/// When `reveal_status` flips to `Revealed`, also settles any deferred `+1` Fame for an already
/// defeated target enemy. Callers must call `undo_stack.set_checkpoint()` whenever this returns
/// `Some(event)`.
pub(super) fn advance_interactive_combat_reveal(
    state: &mut GameState,
    player_idx: usize,
    new_phase: CombatPhase,
) -> Option<GameEvent> {
    let fighting_player_id = state.players[player_idx].id.clone();
    let (revealed_color, became_revealed) = {
        let ic = state.combat.as_deref_mut()?.interactive_combat.as_mut()?;
        match new_phase {
            CombatPhase::Block if ic.reveal_status == InteractiveCombatRevealStatus::RuledOutWhite => {
                if ic.selected_color == Some(ManaColor::Red) {
                    ic.reveal_status = InteractiveCombatRevealStatus::Revealed;
                    (Some(ManaColor::Red), true)
                } else {
                    ic.reveal_status = InteractiveCombatRevealStatus::RuledOutRed;
                    (None, false)
                }
            }
            CombatPhase::Attack if ic.reveal_status != InteractiveCombatRevealStatus::Revealed => {
                ic.reveal_status = InteractiveCombatRevealStatus::Revealed;
                (ic.selected_color, true)
            }
            _ => return None,
        }
    };
    if became_revealed {
        crate::combat::settle_interactive_combat_bonus_fame(state, player_idx);
    }
    Some(GameEvent::InteractiveCombatDieRevealed {
        fighting_player_id,
        phase: new_phase,
        revealed_color,
    })
}

/// Zeroing an attack during Block is a successful block, including for Elusive.
fn record_zeroed_attacks_as_blocked(
    state: &mut GameState,
    player_id: &PlayerId,
) -> Result<(), ApplyError> {
    let newly_blocked = {
        let combat = combat_ref(state, "RecordZeroedAttacks")?;
        let mut newly_blocked = Vec::new();
        for (enemy_index, enemy) in combat.enemies.iter().enumerate() {
            if !combat_resolution::can_attack_player(
                combat,
                enemy,
                player_id,
                &state.active_modifiers,
            ) {
                continue;
            }
            let Some(def) = combat_resolution::enemy_definition(enemy) else {
                continue;
            };
            for attack_index in 0..attack_count(def) {
                if !combat_resolution::attack_is_prevented(enemy, attack_index)
                    && combat_resolution::effective_enemy_attack(
                        combat,
                        enemy,
                        def,
                        attack_index,
                        &state.active_modifiers,
                        player_id,
                    )
                    .reduced_to_zero
                {
                    newly_blocked.push((enemy_index, attack_index));
                }
            }
        }
        newly_blocked
    };

    let combat = combat_mut(state, "RecordZeroedAttacks")?;
    for (enemy_index, attack_index) in newly_blocked {
        let enemy = &mut combat.enemies[enemy_index];
        enemy.attacks_blocked[attack_index] = true;
    }
    for enemy in &mut combat.enemies {
        enemy.is_blocked = !enemy.attacks_blocked.is_empty()
            && enemy.attacks_blocked.iter().all(|&blocked| blocked);
    }
    sync_summoner_blocked_status(combat);
    Ok(())
}

/// Propagate full summon-block completion onto each parent Summoner.
///
/// A Summoner counts as blocked (`is_blocked = true`) iff it has at least one
/// attacking summoned monster in combat and every attacking summoned monster
/// linked to it via `summoned_by_instance_id` is blocked (official Compendium
/// FAQ S4 & S6). Unreplaced 0-attack summoner leaves from an exhausted
/// downstream pile have no attack to block and do not count on their own.
fn sync_summoner_blocked_status(combat: &mut CombatState) {
    let mut summoner_all_blocked: BTreeMap<CombatInstanceId, bool> = BTreeMap::new();
    for enemy in &combat.enemies {
        let Some(ref summoner_id) = enemy.summoned_by_instance_id else {
            continue;
        };
        if combat_resolution::enemy_definition(enemy).is_some_and(combat_resolution::is_summoner) {
            continue;
        }
        if let Some(all_blocked) = summoner_all_blocked.get_mut(summoner_id) {
            *all_blocked &= enemy.is_blocked;
        } else {
            summoner_all_blocked.insert(summoner_id.clone(), enemy.is_blocked);
        }
    }

    if summoner_all_blocked.is_empty() {
        return;
    }

    for enemy in &mut combat.enemies {
        if let Some(&all_blocked) = summoner_all_blocked.get(&enemy.instance_id) {
            enemy.is_blocked = all_blocked;
        }
    }
}

/// Keep the declaration usable after an effect defeats one of its targets.
pub(super) fn prune_defeated_attack_targets(combat: &mut CombatState) {
    if let Some(targets) = &mut combat.declared_attack_targets {
        targets.retain(|id| {
            combat
                .enemies
                .iter()
                .any(|enemy| enemy.instance_id == *id && !enemy.is_defeated)
        });
        if targets.is_empty() {
            combat.declared_attack_targets = None;
            combat.declared_attack_type = None;
        }
    }
}

/// Auto-process damage from unblocked enemy attacks during Block→AssignDamage transition.
///
/// Sequentially assigns each remaining unblocked attack through the shared
/// damage assignment handlers, honoring any active Taunt redirect target
/// before falling back to the hero.
pub(crate) fn apply_auto_damage(
    state: &mut GameState,
    player_idx: usize,
    mut undo: Option<&mut UndoStack>,
) -> Result<Vec<GameEvent>, ApplyError> {
    if state.combat.is_none() {
        return Err(ApplyError::InternalError(
            "apply_auto_damage: no combat".into(),
        ));
    }

    let mut damage_events = Vec::new();
    loop {
        let next_target = {
            let combat = combat_ref(state, "AutoDamage")?;
            let player = &state.players[player_idx];
            combat_resolution::locked_unassigned_attack(
                combat,
                &player.id,
                &state.active_modifiers,
            )
            .or_else(|| {
                combat_resolution::unassigned_attacks(
                    combat,
                    &player.id,
                    &state.active_modifiers,
                )
                .next()
            })
            .map(|(enemy_idx, attack_index, attack)| {
                let options = combat_resolution::damage_assignment_options(
                    combat,
                    player,
                    &combat.enemies[enemy_idx],
                    &attack,
                    &state.active_modifiers,
                );
                (enemy_idx, attack_index, options.forced_unit_id)
            })
        };

        let Some((enemy_idx, attack_index, forced_unit_id)) = next_target else {
            break;
        };

        let result = if let Some(unit_id) = forced_unit_id {
            apply_assign_damage_to_unit(state, player_idx, enemy_idx, attack_index, &unit_id)?
        } else {
            apply_assign_damage_to_hero(
                state,
                player_idx,
                enemy_idx,
                attack_index,
                undo.as_deref_mut(),
            )?
        };
        damage_events.extend(result.events);
    }

    // Paralyze non-wound discard already executed immediately inside
    // `apply_assign_damage_to_hero` (before any Rush of Adrenaline draws);
    // clear the flag so auto-damage matches prior post-phase state.
    if combat_ref(state, "AutoDamage")?.has_paralyze_damage_to_hero {
        combat_mut(state, "AutoDamage")?.has_paralyze_damage_to_hero = false;
    }

    Ok(damage_events)
}


pub(crate) fn discard_non_wounds_from_hand(player: &mut PlayerState) {
    let non_wounds: Vec<_> = player
        .hand
        .iter()
        .filter(|card| card.as_str() != CARD_WOUND)
        .cloned()
        .collect();
    player
        .hand
        .retain(|card| card.as_str() == CARD_WOUND);
    player.discard.extend(non_wounds);
}

fn validate_damage_assignment_target<'a>(
    state: &'a GameState,
    player_idx: usize,
    enemy_index: usize,
    attack_index: usize,
    action_name: &str,
) -> Result<
    (
        &'a CombatState,
        &'a CombatEnemy,
        combat_resolution::EffectiveEnemyAttack,
        combat_resolution::DamageAssignmentOptions,
    ),
    ApplyError,
> {
    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError(format!("{action_name}: no combat")))?;

    let enemy = combat.enemies.get(enemy_index).ok_or_else(|| {
        ApplyError::InternalError(format!(
            "{action_name}: enemy_index {enemy_index} out of range"
        ))
    })?;

    let def = combat_resolution::enemy_definition(enemy).ok_or_else(|| {
        ApplyError::InternalError(format!(
            "{action_name}: unknown enemy '{}'",
            enemy.enemy_id.as_str()
        ))
    })?;

    let player = &state.players[player_idx];
    let player_id = &player.id;
    if !combat_resolution::player_faces_enemy(combat, player_id.as_str(), enemy) {
        return Err(ApplyError::InternalError(
            "Damage assignment: enemy belongs to a different player".into(),
        ));
    }
    if !combat_resolution::can_attack_player(combat, enemy, player_id, &state.active_modifiers)
        || !combat_resolution::attack_awaits_assignment(enemy, attack_index)
    {
        return Err(ApplyError::InternalError(format!(
            "{action_name}: enemy attack is not pending damage assignment"
        )));
    }
    if let Some((locked_enemy, locked_attack, _)) = combat_resolution::locked_unassigned_attack(
        combat,
        player_id,
        &state.active_modifiers,
    ) {
        if (locked_enemy, locked_attack) != (enemy_index, attack_index) {
            return Err(ApplyError::InternalError(format!(
                "{action_name}: must finish assigning damage to enemy {locked_enemy} attack {locked_attack} first"
            )));
        }
    }

    let attack = combat_resolution::effective_enemy_attack(
        combat,
        enemy,
        def,
        attack_index,
        &state.active_modifiers,
        player_id,
    );
    if attack.remaining_damage() == 0 {
        return Err(ApplyError::InternalError(format!(
            "{action_name}: enemy attack has no remaining damage"
        )));
    }
    let options = combat_resolution::damage_assignment_options(
        combat,
        player,
        enemy,
        &attack,
        &state.active_modifiers,
    );
    Ok((combat, enemy, attack, options))
}

/// Assign a specific enemy attack's damage to the hero.
pub(super) fn apply_assign_damage_to_hero(
    state: &mut GameState,
    player_idx: usize,
    enemy_index: usize,
    attack_index: usize,
    undo: Option<&mut UndoStack>,
) -> Result<ApplyResult, ApplyError> {
    let (enemy_id, attack) = {
        let (_combat, enemy, attack, options) = validate_damage_assignment_target(
            state,
            player_idx,
            enemy_index,
            attack_index,
            "AssignDamageToHero",
        )?;
        if !options.hero_allowed {
            return Err(ApplyError::InternalError(
                "AssignDamageToHero: damage is redirected to a unit".into(),
            ));
        }
        (enemy.enemy_id.clone(), attack)
    };

    let is_turn_player = crate::legal_actions::is_active_player(state, player_idx);
    let is_poison = attack.is_poison;
    let is_paralyze = attack.is_paralyze;
    let resolution = {
        let combat = combat_ref(state, "AssignDamageToHero")?;
        let player = &state.players[player_idx];
        let prior_wounds_to_hand = combat.wounds_to_hand_for_player(&player.id);
        combat_resolution::evaluate_hero_damage(
            &attack,
            player,
            prior_wounds_to_hand,
            &state.active_modifiers,
        )
    };

    if let Some(mod_id) = resolution.consumed_damage_reduction_id {
        state.active_modifiers.retain(|m| m.id != mod_id);
    }
    if let Some(mod_id) = resolution.consumed_ignore_next_wound_id {
        state.active_modifiers.retain(|m| m.id != mod_id);
    }

    // Apply wounds to hero
    let player = &mut state.players[player_idx];
    if resolution.wound_immunity_consumed {
        player.flags.remove(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    }
    crate::effect_queue::add_wounds_to_hand(player, resolution.hand_wounds);
    for _ in 0..resolution.discard_wounds {
        player
            .discard
            .push(CardId::from(CARD_WOUND));
    }

    player.wounds_received_this_turn.hand += resolution.hand_wounds;
    player.wounds_received_this_turn.discard += resolution.discard_wounds;
    let was_knocked_out = player.flags.contains(PlayerFlags::KNOCKED_OUT);
    let newly_knocked_out = resolution.knocked_out && !was_knocked_out;
    if resolution.knocked_out {
        player.flags.insert(PlayerFlags::KNOCKED_OUT);
    }
    let paralyze_triggered = is_paralyze && resolution.hand_wounds > 0;
    // Per Mage Knight FAQ (#1643), both newly-triggered Knockout and Paralyze hand wounds
    // discard non-wounds immediately — before Rush of Adrenaline draws cards. Subsequent
    // attacks while already knocked out must NOT re-discard cards drawn after Knockout.
    if newly_knocked_out || paralyze_triggered {
        discard_non_wounds_from_hand(player);
    }

    // Update combat state
    let player_id = state.players[player_idx].id.clone();
    let combat = combat_mut(state, "AssignDamageToHero")?;
    combat.wounds_this_combat += resolution.total_wounds;
    if resolution.hand_wounds > 0 {
        combat.wounds_added_to_hand_this_combat = true;
        *combat
            .wounds_to_hand_by_player
            .entry(player_id.clone())
            .or_insert(0) += resolution.hand_wounds;
    }

    record_vampiric_growth(
        combat,
        enemy_index,
        attack.vampiric_growth(resolution.hand_wounds),
    );

    // Mark attack as assigned and recompute enemy-level completion
    combat.enemies[enemy_index].attacks_damage_assigned[attack_index] = true;
    recompute_enemy_damage_assigned(&mut combat.enemies[enemy_index]);

    if paralyze_triggered && (is_turn_player || combat.enemy_assignments.is_none()) {
        combat.has_paralyze_damage_to_hero = true;
    }

    if resolution.hand_wounds > 0 {
        crate::effect_queue::process_rush_of_adrenaline_on_wound(
            state,
            player_idx,
            resolution.hand_wounds,
            undo,
        );
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::DamageAssigned {
            player_id,
            enemy_id,
            attack_index,
            damage: resolution.effective_damage,
            target_unit_id: None,
            wounds: resolution.total_wounds,
            unit_destroyed: false,
            poison: is_poison && resolution.hand_wounds > 0,
            paralyze: paralyze_triggered,
        }],
    })
}

fn recompute_enemy_damage_assigned(enemy: &mut CombatEnemy) {
    enemy.damage_assigned = (0..enemy.attacks_damage_assigned.len()).all(|idx| {
        combat_resolution::attack_is_prevented(enemy, idx) || enemy.attacks_damage_assigned[idx]
    });
}

fn record_vampiric_growth(combat: &mut CombatState, enemy_index: usize, growth: u32) {
    if growth > 0 {
        let enemy = &combat.enemies[enemy_index];
        *combat
            .vampiric_armor_bonus
            .entry(enemy.instance_id.to_string())
            .or_default() += growth;
    }
}

/// Assign a specific enemy attack's damage to a unit.
pub(super) fn apply_assign_damage_to_unit(
    state: &mut GameState,
    player_idx: usize,
    enemy_index: usize,
    attack_index: usize,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> Result<ApplyResult, ApplyError> {
    let (enemy_id, enemy_instance_id, attack) = {
        let (combat, enemy, attack, options) = validate_damage_assignment_target(
            state,
            player_idx,
            enemy_index,
            attack_index,
            "AssignDamageToUnit",
        )?;
        if !options.eligible_unit_ids.contains(unit_instance_id) {
            let player = &state.players[player_idx];
            let unpaid_thugs = player.units.iter().any(|u| {
                u.instance_id == *unit_instance_id
                    && mk_data::units::requires_damage_influence_payment(u.unit_id.as_str())
                    && combat_resolution::unit_is_healthy_for_damage(u)
                    && !combat.has_paid_thugs_damage_influence(&player.id, &u.instance_id)
            });
            let message = if options.forced_unit_id.is_some() {
                "AssignDamageToUnit: damage is redirected to another unit"
            } else if combat_resolution::units_cannot_absorb_damage(
                &state.active_modifiers,
                &player.id,
            ) {
                "AssignDamageToUnit: units cannot absorb damage"
            } else if !combat_resolution::is_unit_allowed_in_combat(
                combat,
                player,
                unit_instance_id.as_str(),
            ) {
                "AssignDamageToUnit: units are not allowed in this combat"
            } else if unpaid_thugs {
                "AssignDamageToUnit: Thugs require 2 influence payment before absorbing damage"
            } else if !attack.allows_unit_assignment(combat, enemy, unit_instance_id) {
                "AssignDamageToUnit: Assassination requires hero assignment"
            } else {
                "AssignDamageToUnit: unit is not eligible to absorb damage"
            };
            return Err(ApplyError::InternalError(message.into()));
        }
        (enemy.enemy_id.clone(), enemy.instance_id.clone(), attack)
    };
    let is_paralyze = attack.is_paralyze;

    // Find the unit
    let unit_idx = state.players[player_idx]
        .units
        .iter()
        .position(|u| u.instance_id == *unit_instance_id)
        .ok_or_else(|| {
            ApplyError::InternalError(format!(
                "AssignDamageToUnit: unit '{}' not found",
                unit_instance_id.as_str()
            ))
        })?;

    let unit_id = state.players[player_idx].units[unit_idx].unit_id.clone();
    let unit_def = mk_data::units::get_unit(unit_id.as_str()).ok_or_else(|| {
        ApplyError::InternalError(format!(
            "AssignDamageToUnit: unknown unit def '{}'",
            unit_id.as_str()
        ))
    })?;

    let outcome = combat_resolution::evaluate_unit_damage(
        &attack,
        &state.players[player_idx],
        unit_idx,
        unit_def,
        &state.active_modifiers,
    );

    if outcome.fortitude_negated {
        sites::try_negate_wound_with_fortitude(state, player_idx, unit_instance_id);
    }
    if outcome.unit_destroyed {
        super::units::remove_player_unit(state, player_idx, unit_idx);
    } else if outcome.unit_wounded {
        let target_unit = &mut state.players[player_idx].units[unit_idx];
        if outcome.unit_poisoned {
            target_unit.apply_poison_wound();
        } else {
            target_unit.wounded = true;
        }
    }
    if outcome.sets_used_resistance {
        state.players[player_idx].units[unit_idx].used_resistance_this_combat = true;
    }

    // Record absorbed damage and mark attack complete only when no carryover remains
    let combat = combat_mut(state, "AssignDamageToUnit")?;
    let unit_took_wound = outcome.took_wound();
    record_vampiric_growth(
        combat,
        enemy_index,
        attack.vampiric_growth(u32::from(unit_took_wound)),
    );
    if outcome.damage_absorbed > 0 {
        *combat
            .attack_damage_absorbed
            .entry(enemy_instance_id.as_str().to_string())
            .or_default()
            .entry(attack_index)
            .or_insert(0) += outcome.damage_absorbed;
    }
    if outcome.remaining_damage == 0 {
        combat.enemies[enemy_index].attacks_damage_assigned[attack_index] = true;
    }
    recompute_enemy_damage_assigned(&mut combat.enemies[enemy_index]);

    crate::skills::skills_complex::mark_dueling_unit_involvement(
        state,
        player_idx,
        Some(enemy_instance_id.as_str()),
    );

    let player_id = state.players[player_idx].id.clone();
    let wounds = if unit_took_wound {
        if outcome.unit_poisoned {
            2
        } else {
            1
        }
    } else {
        0
    };

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::DamageAssigned {
            player_id,
            enemy_id,
            attack_index,
            damage: outcome.damage_absorbed,
            target_unit_id: Some(unit_id),
            wounds,
            unit_destroyed: outcome.unit_destroyed,
            poison: outcome.unit_poisoned,
            paralyze: is_paralyze && outcome.unit_destroyed,
        }],
    })
}


// =============================================================================
// Combat modifier hook helpers
// =============================================================================

struct AttackDefeatContext {
    in_ranged_siege: bool,
    attack_type: CombatType,
    siege_only: bool,
    non_summoned_defeats: u32,
}

/// Drain matching `DeferredPending::AttackDefeatFame` trackers for a resolved attack
/// and apply *Chivalry* Reputation/Fame bonuses (suppressed in Ghostly Attacks) and
/// *Explosive Bolt* Armor -1 target selections (applied even in Ghostly Attacks).
fn resolve_attack_defeat_bonuses(
    state: &mut GameState,
    player_idx: usize,
    ctx: AttackDefeatContext,
    total_fame_gained: &mut u32,
    undo_stack: &mut UndoStack,
) -> Result<(), ApplyError> {
    let AttackDefeatContext {
        in_ranged_siege,
        attack_type,
        siege_only,
        non_summoned_defeats,
    } = ctx;
    let has_add_siege = crate::combat::has_add_siege_to_attacks(state, player_idx);
    let mut total_rep = 0i32;
    let mut total_fame = 0u32;
    let mut armor_reduction_sources: Vec<Option<mk_types::ids::CardId>> = Vec::new();

    for deferred in state.players[player_idx].pending.deferred.iter_mut() {
        let mk_types::pending::DeferredPending::AttackDefeatFame(trackers) = deferred else {
            continue;
        };
        let mut kept = arrayvec::ArrayVec::new();
        for tracker in trackers.drain(..) {
            let matches_attack = if in_ranged_siege {
                matches!(tracker.attack_type, CombatType::Ranged | CombatType::Siege)
                    || (tracker.attack_type == CombatType::Melee && has_add_siege)
            } else {
                tracker.attack_type == attack_type
                    || (attack_type == CombatType::Siege
                        && tracker.attack_type != CombatType::Siege
                        && has_add_siege)
            };
            if !matches_attack {
                kept.push(tracker);
                continue;
            }
            let contributed = if in_ranged_siege && siege_only {
                tracker.attack_type == CombatType::Siege || has_add_siege
            } else {
                true
            };
            if contributed && non_summoned_defeats > 0 {
                if let Some(rep) = tracker.reputation_per_defeat {
                    total_rep = total_rep.saturating_add(rep.saturating_mul(non_summoned_defeats as i32));
                }
                if let Some(fame) = tracker.fame_per_defeat {
                    total_fame = total_fame.saturating_add(fame.saturating_mul(non_summoned_defeats));
                }
                if let Some(reductions) = tracker.armor_reduction_per_defeat {
                    let count = reductions.saturating_mul(non_summoned_defeats) as usize;
                    for _ in 0..count {
                        armor_reduction_sources.push(tracker.source_card_id.clone());
                    }
                }
            }
        }
        *trackers = kept;
    }
    state.players[player_idx].pending.deferred.retain(|d| {
        !matches!(d, mk_types::pending::DeferredPending::AttackDefeatFame(t) if t.is_empty())
    });

    if non_summoned_defeats == 0 {
        return Ok(());
    }

    let is_ghostly_attack =
        combat_ref(state, "ResolveAttack")?.combat_context == CombatContext::GhostlyAttack;
    if !is_ghostly_attack {
        if total_rep != 0 {
            crate::effect_queue::change_reputation(&mut state.players[player_idx], total_rep);
        }
        if total_fame > 0 {
            let gained = crate::fame::award_fame(state, player_idx, total_fame);
            combat_mut(state, "ResolveAttack")?.fame_gained += gained;
            *total_fame_gained += gained;
        }
    }

    if !armor_reduction_sources.is_empty() {
        let template = mk_types::pending::SelectEnemyTemplate {
            exclude_arcane_immune: true,
            exclude_resistance: Some(ResistanceElement::Fire),
            armor_change: -1,
            armor_minimum: 1,
            ..mk_types::pending::SelectEnemyTemplate::new()
        };
        let mut queue = crate::effect_queue::EffectQueue::new();
        for source_card_id in armor_reduction_sources {
            queue.push(
                mk_types::effect::CardEffect::SelectCombatEnemy { template },
                source_card_id,
            );
        }
        queue.drain_with_undo(state, player_idx, Some(undo_stack));
    }

    Ok(())
}

/// Award crystals from SoulHarvesterCrystalTracking modifiers on enemy defeat.
///
/// Auto-selects crystal color based on first available non-max color.
/// Decrements the tracker limit.
pub(super) fn resolve_soul_harvester_crystals(
    state: &mut GameState,
    player_idx: usize,
    defeated_summoned_flags: &[bool],
) {
    use mk_types::modifier::ModifierEffect;

    let player_id = state.players[player_idx].id.clone();

    // Find the SoulHarvesterCrystalTracking modifier index
    let mod_idx = state.active_modifiers.iter().position(|m| {
        crate::modifiers::modifier_applies_to_player(m, &player_id)
            && matches!(&m.effect, ModifierEffect::SoulHarvesterCrystalTracking { .. })
    });

    let Some(idx) = mod_idx else { return };

    let (limit, _track_by_attack) = match &state.active_modifiers[idx].effect {
        ModifierEffect::SoulHarvesterCrystalTracking { limit, track_by_attack } => (*limit, *track_by_attack),
        _ => return,
    };

    if limit == 0 {
        return;
    }

    // Count eligible defeats (non-summoned only)
    let eligible = defeated_summoned_flags.iter().filter(|&&s| !s).count() as u32;
    let to_award = eligible.min(limit);

    if to_award == 0 {
        return;
    }

    // Auto-select crystal colors (cycle through basic colors)
    let colors = [BasicManaColor::Red, BasicManaColor::Blue, BasicManaColor::Green, BasicManaColor::White];
    for _ in 0..to_award {
        // Pick the first color that isn't at max
        let player = &state.players[player_idx];
        let crystal_color = colors.iter().find(|&&c| {
            let count = match c {
                BasicManaColor::Red => player.crystals.red,
                BasicManaColor::Blue => player.crystals.blue,
                BasicManaColor::Green => player.crystals.green,
                BasicManaColor::White => player.crystals.white,
            };
            count < 3
        }).copied();
        if let Some(color) = crystal_color {
            crate::mana::gain_crystal(&mut state.players[player_idx], color);
        }
    }

    // Decrement limit on the modifier
    let new_limit = limit.saturating_sub(to_award);
    if let ModifierEffect::SoulHarvesterCrystalTracking { ref mut limit, .. } = state.active_modifiers[idx].effect {
        *limit = new_limit;
    }
}

