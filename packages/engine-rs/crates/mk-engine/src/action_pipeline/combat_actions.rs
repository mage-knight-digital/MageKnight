//! Combat handlers: block, attack, damage assignment, burning shield, auto-damage.

use mk_data::cards::{CARD_SHIELD_BASH, CARD_WOUND};
use mk_data::enemies::{attack_count, get_enemy};
use mk_data::enemy_piles::{draw_enemy_token, enemy_id_from_token};
use mk_types::enums::*;
use mk_types::events::GameEvent;
use mk_types::ids::{CardId, CombatInstanceId, EnemyId, PlayerId};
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
    let def = get_enemy(enemy_id.as_str())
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
    let block_result = combat_resolution::evaluate_block(
        &state.players[player_idx].combat_accumulator.block_elements,
        attack.damage,
        attack.element,
        attack.is_swift,
    );

    undo_stack.save(state);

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
        }

        apply_burning_shield_on_block(state, player_idx, enemy_instance_id)?;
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


/// Apply Burning Shield / Exploding Shield effects after a successful block.
///
/// - Attack mode: adds fire attack to the player's combat accumulator
/// - Destroy mode: attempts to defeat the blocked enemy (blocked by fire resistance
///   or arcane immunity)
///
/// The modifier is consumed (removed) on any successful block, regardless of mode outcome.
pub(super) fn apply_burning_shield_on_block(
    state: &mut GameState,
    player_idx: usize,
    blocked_enemy_id: &CombatInstanceId,
) -> Result<(), ApplyError> {
    use mk_types::modifier::{BurningShieldMode, ModifierEffect};

    let pid = state.players[player_idx].id.clone();
    let shield_idx = state.active_modifiers.iter().position(|m| {
        crate::modifiers::modifier_applies_to_player(m, &pid)
            && matches!(&m.effect, ModifierEffect::BurningShieldActive { .. })
    });
    let Some(idx) = shield_idx else {
        return Ok(());
    };

    let (mode, attack_value) = match &state.active_modifiers[idx].effect {
        ModifierEffect::BurningShieldActive {
            mode, attack_value, ..
        } => (*mode, *attack_value),
        _ => return Ok(()),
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
            // Attempt to destroy the blocked enemy
            let fame_award = {
                let active_modifiers = &state.active_modifiers;
                let combat = state.combat.as_deref_mut().ok_or_else(|| {
                    ApplyError::InternalError("BurningShield: not in combat".into())
                })?;
                let enemy = combat
                    .enemies
                    .iter_mut()
                    .find(|e| e.instance_id == *blocked_enemy_id)
                    .ok_or_else(|| {
                        ApplyError::InternalError(format!(
                            "BurningShield: unknown enemy {}",
                            blocked_enemy_id.as_str()
                        ))
                    })?;
                let is_summoned = enemy.summoned_by_instance_id.is_some();
                let def = get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| {
                    ApplyError::InternalError(format!(
                        "BurningShield: unknown enemy definition {}",
                        enemy.enemy_id.as_str()
                    ))
                })?;

                // Destroy fails if fire-resistant or arcane immune
                let has_fire_resist = combat_resolution::enemy_has_resistance(
                    active_modifiers,
                    blocked_enemy_id,
                    &enemy.enemy_id,
                    ResistanceElement::Fire,
                    Some(&pid),
                );
                let has_arcane_immune = def
                    .abilities
                    .contains(&EnemyAbilityType::ArcaneImmunity);

                if !has_fire_resist && !has_arcane_immune {
                    enemy.is_defeated = true;
                    if !is_summoned {
                        combat.fame_gained += def.fame;
                        def.fame
                    } else {
                        0
                    }
                } else {
                    0
                }
            };
            if fame_award > 0 {
                state.players[player_idx].fame += fame_award;
            }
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

    let def = match get_enemy(enemy.enemy_id.as_str()) {
        Some(d) => d,
        None => return,
    };

    // Ice Resistant enemies are immune (FAQ S7: blue card = ice element)
    if combat_resolution::enemy_has_resistance(
        &state.active_modifiers,
        &enemy.instance_id,
        &enemy.enemy_id,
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

    undo_stack.save(state);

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
    let enemy_ids = target_indices
        .iter()
        .map(|&index| combat.enemies[index].enemy_id.clone())
        .collect();
    let target_count = target_indices.len();

    // Phase 3: Apply mutations on success
    let mut total_fame_gained = 0u32;
    if result.success {
        let (defeated_summoned_flags, defeated_enemy_ids, in_ranged_siege) = {
            let combat = combat_mut(state, "ResolveAttack")?;
            for &idx in &target_indices {
                combat.enemies[idx].is_defeated = true;
            }
            combat.fame_gained += result.fame_gained;

            let defeated_summoned_flags: Vec<bool> = target_indices
                .iter()
                .map(|&idx| combat.enemies[idx].summoned_by_instance_id.is_some())
                .collect();
            let defeated_enemy_ids: Vec<String> = target_indices
                .iter()
                .map(|&idx| combat.enemies[idx].enemy_id.as_str().to_string())
                .collect();
            (
                defeated_summoned_flags,
                defeated_enemy_ids,
                combat.phase == CombatPhase::RangedSiege,
            )
        };

        let player = &mut state.players[player_idx];
        player.fame += result.fame_gained;
        player.enemies_defeated_this_turn += target_count as u32;
        player.reputation = (player.reputation as i32 + result.reputation_delta).clamp(-7, 7) as i8;

        // Hook: FamePerEnemyDefeated bonus (Banner of Glory, Sword of Justice)
        let bonus_fame = count_fame_per_enemy_bonus(
            &state.active_modifiers,
            &state.players[player_idx].id,
            &defeated_summoned_flags,
        );
        // Hook: ScoutFameBonus — +fame if a peeked enemy was defeated
        let scout_bonus = count_scout_fame_bonus(
            &state.active_modifiers,
            &state.players[player_idx].id,
            &defeated_enemy_ids,
        );
        let extra_fame = bonus_fame + scout_bonus;
        if extra_fame > 0 {
            state.players[player_idx].fame += extra_fame;
        }
        if extra_fame > 0 || in_ranged_siege {
            let combat = combat_mut(state, "ResolveAttack")?;
            combat.fame_gained += extra_fame;
            if in_ranged_siege {
                combat.ranged_siege_defeats += target_count as u32;
            }
        }

        total_fame_gained = result.fame_gained + extra_fame;

        // Hook: SoulHarvesterCrystalTracking — award crystals per defeated enemy
        resolve_soul_harvester_crystals(state, player_idx, &defeated_summoned_flags);
    }

    // Mark used attack as assigned (consumed whether success or failure)
    // In RangedSiege phase, consume from both ranged and siege pools.
    let accumulator = &mut state.players[player_idx].combat_accumulator;
    if state
        .combat
        .as_ref()
        .is_some_and(|c| c.phase == CombatPhase::RangedSiege)
    {
        // Consume all available from both siege and ranged pools
        let siege_avail = combat_resolution::subtract_elements(
            &accumulator.attack.siege_elements,
            &accumulator.assigned_attack.siege_elements,
        );
        accumulator.assigned_attack.siege_elements = combat_resolution::add_elements(
            &accumulator.assigned_attack.siege_elements,
            &siege_avail,
        );

        let ranged_avail = combat_resolution::subtract_elements(
            &accumulator.attack.ranged_elements,
            &accumulator.assigned_attack.ranged_elements,
        );
        accumulator.assigned_attack.ranged_elements = combat_resolution::add_elements(
            &accumulator.assigned_attack.ranged_elements,
            &ranged_avail,
        );
    } else {
        let assigned = match attack_type {
            CombatType::Melee => &mut accumulator.assigned_attack.normal_elements,
            CombatType::Ranged => &mut accumulator.assigned_attack.ranged_elements,
            CombatType::Siege => &mut accumulator.assigned_attack.siege_elements,
        };
        *assigned = combat_resolution::add_elements(assigned, &evaluation.spent_attack);
    }

    // Consume per-enemy attack bonuses for resolved targets
    if let Some(combat) = state.combat.as_mut() {
        for target_id in &targets {
            combat.per_enemy_attack.remove(target_id.as_str());
        }
    }

    let player_id = state.players[player_idx].id.clone();

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: vec![GameEvent::AttackResolved {
            player_id,
            attack_type,
            enemy_ids,
            effective_attack: result.effective_attack,
            total_armor: result.total_armor,
            defeated: result.success,
            fame_gained: total_fame_gained,
        }],
    })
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


/// Resolve summon abilities at the start of the Block phase.
///
/// For each undefeated enemy with Summon or SummonGreen:
/// - Draw from Brown (Summon) or Green (SummonGreen) pile
/// - Create CombatEnemy with summoned_by_instance_id linking to summoner
/// - Mark summoner as hidden (doesn't deal damage during Block/AssignDamage)
///
/// For enemies with per-attack Summon (like Dragon Summoner), each Summon attack
/// triggers a separate draw.
/// Returns `Ok(true)` iff at least one call to `draw_enemy_token` drew a token
/// (revealing hidden information / potentially reshuffling the discard pile via RNG).
pub(super) fn resolve_summons(state: &mut GameState) -> Result<bool, ApplyError> {
    let combat = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("resolve_summons: no combat".into()))?;

    // Collect summon requests before mutating
    struct SummonRequest {
        summoner_idx: usize,
        summoner_instance_id: String,
        color: EnemyColor,
        count: usize,
    }

    let mut requests: Vec<SummonRequest> = Vec::new();

    for (idx, enemy) in combat.enemies.iter().enumerate() {
        if enemy.is_defeated {
            continue;
        }

        let def = match get_enemy(enemy.enemy_id.as_str()) {
            Some(d) => d,
            None => continue,
        };

        // Check for ability-level Summon/SummonGreen
        let is_summon = combat_resolution::has_ability(def, EnemyAbilityType::Summon);
        let is_summon_green = combat_resolution::has_ability(def, EnemyAbilityType::SummonGreen);

        if is_summon || is_summon_green {
            let color = if is_summon_green {
                EnemyColor::Green
            } else {
                EnemyColor::Brown
            };

            // Count: 1 summon per ability instance, unless multi-attack with per-attack Summon
            let mut count = 1;
            if let Some(attacks) = def.attacks {
                // Count per-attack Summon abilities
                let per_attack_summons = attacks
                    .iter()
                    .filter(|a| a.ability == Some(EnemyAbilityType::Summon))
                    .count();
                if per_attack_summons > 0 {
                    count = per_attack_summons;
                }
            }

            requests.push(SummonRequest {
                summoner_idx: idx,
                summoner_instance_id: enemy.instance_id.as_str().to_string(),
                color,
                count,
            });
            continue;
        }

        // Also check per-attack Summon for enemies that don't have ability-level Summon
        // (shouldn't happen in practice, but defensive)
        if let Some(attacks) = def.attacks {
            let per_attack_summons: Vec<_> = attacks
                .iter()
                .filter(|a| {
                    a.ability == Some(EnemyAbilityType::Summon)
                        || a.ability == Some(EnemyAbilityType::SummonGreen)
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

                requests.push(SummonRequest {
                    summoner_idx: idx,
                    summoner_instance_id: enemy.instance_id.as_str().to_string(),
                    color,
                    count: per_attack_summons.len(),
                });
            }
        }
    }

    if requests.is_empty() {
        return Ok(false);
    }

    // Process summon requests — draw from piles (needs &mut state for rng + enemy_tokens)
    struct SummonedEnemy {
        instance_id: String,
        enemy_id: String,
        token_id: mk_types::ids::EnemyTokenId,
        color: EnemyColor,
        num_attacks: usize,
        summoner_instance_id: String,
    }

    let mut summoned_enemies: Vec<SummonedEnemy> = Vec::new();
    let mut summoner_indices_to_hide: Vec<usize> = Vec::new();
    let mut drew_any_token = false;
    let mut next_id = combat_ref(state, "ResolveSummons")?.enemies.len();

    for request in &requests {
        let mut any_summoned = false;

        for _ in 0..request.count {
            let token =
                draw_enemy_token(&mut state.enemy_tokens, request.color, &mut state.rng);

            let token_id = match token {
                Some(t) => {
                    drew_any_token = true;
                    t
                }
                None => continue,
            };

            let enemy_id_str = enemy_id_from_token(&token_id);
            let summoned_def = match get_enemy(&enemy_id_str) {
                Some(d) => d,
                None => continue,
            };

            let num_attacks = attack_count(summoned_def);
            let instance_id = format!("summoned_{}_{}", next_id, enemy_id_str);
            next_id += 1;

            summoned_enemies.push(SummonedEnemy {
                instance_id,
                enemy_id: enemy_id_str,
                token_id,
                color: summoned_def.color,
                num_attacks,
                summoner_instance_id: request.summoner_instance_id.clone(),
            });

            any_summoned = true;
        }

        if any_summoned {
            summoner_indices_to_hide.push(request.summoner_idx);
        }
    }

    // Apply mutations to combat state
    let combat = combat_mut(state, "ResolveSummons")?;

    for summoned in summoned_enemies {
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
    }

    for &idx in &summoner_indices_to_hide {
        combat.enemies[idx].is_summoner_hidden = true;
    }

    Ok(drew_any_token)
}


pub(super) fn apply_end_combat_phase(
    state: &mut GameState,
    player_idx: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let player_id = state.players[player_idx].id.clone();
    let mut phase_events: Vec<GameEvent> = Vec::new();

    let phase = state
        .combat
        .as_ref()
        .ok_or_else(|| ApplyError::InternalError("EndCombatPhase with no combat".into()))?
        .phase;

    match phase {
        CombatPhase::RangedSiege => {
            undo_stack.save(state);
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
                c.ranged_siege_defeats == 0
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

            // Clear ranged/siege per-enemy bonuses (Forked Lightning, Sorcerers).
            // Rules: attack points don't carry across phases.
            let ranged_defeats = {
                let combat = combat_mut(state, "EndCombatPhase")?;
                combat.per_enemy_attack.clear();
                combat.ranged_siege_defeats
            };

            // Hook: BowPhaseFameTracking — award fame for enemies defeated in ranged/siege phase
            if ranged_defeats > 0 {
                let bonus_fame: u32 = crate::modifiers::modifiers_for(
                    &state.active_modifiers,
                    crate::modifiers::ModifierTarget::Player(&player_id),
                )
                .filter_map(|m| match &m.effect {
                    mk_types::modifier::ModifierEffect::BowPhaseFameTracking { fame_per_enemy } => {
                        Some(fame_per_enemy * ranged_defeats)
                    }
                    _ => None,
                })
                .sum();
                if bonus_fame > 0 {
                    state.players[player_idx].fame += bonus_fame;
                    combat_mut(state, "EndCombatPhase")?.fame_gained += bonus_fame;
                }
            }

            combat_mut(state, "EndCombatPhase")?.phase = CombatPhase::Block;

            // Resolve summons at the start of Block phase; checkpoint only if a hidden token was drawn.
            if resolve_summons(state)? {
                undo_stack.set_checkpoint();
            }

            phase_events.push(GameEvent::CombatPhaseChanged {
                phase: CombatPhase::Block,
                summary: None,
            });
        }
        CombatPhase::Block => {
            undo_stack.save(state);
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
                    let def = get_enemy(enemy.enemy_id.as_str());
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
            let fame_from_defeat_if_blocked = {
                let defeat_indices: Vec<usize> = {
                    let combat = combat_ref(state, "EndCombatPhase")?;
                    let mut indices = Vec::new();
                    for (idx, enemy) in combat.enemies.iter().enumerate() {
                        if enemy.is_defeated {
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

                // Award fame and mark defeated
                let mut total_fame = 0u32;
                if !defeat_indices.is_empty() {
                    let combat = combat_mut(state, "EndCombatPhase")?;
                    for idx in &defeat_indices {
                        let enemy = &mut combat.enemies[*idx];
                        let is_summoned = enemy.summoned_by_instance_id.is_some();
                        if let Some(def) = get_enemy(enemy.enemy_id.as_str()) {
                            if !is_summoned {
                                total_fame += def.fame;
                                combat.fame_gained += def.fame;
                            }
                        }
                        enemy.is_defeated = true;
                    }
                }
                total_fame
            };
            if fame_from_defeat_if_blocked > 0 {
                state.players[player_idx].fame += fame_from_defeat_if_blocked;
            }

            // Clear block accumulator
            let accumulator = &mut state.players[player_idx].combat_accumulator;
            accumulator.block = 0;
            accumulator.block_elements = ElementalValues::default();
            accumulator.swift_block_elements = ElementalValues::default();
            accumulator.assigned_block = 0;
            accumulator.assigned_block_elements = ElementalValues::default();

            // Set all_damage_blocked_this_phase for conditional effects (e.g. BlockedSuccessfully)
            let all_blocked = {
                let combat = combat_ref(state, "EndCombatPhase")?;
                combat
                    .enemies
                    .iter()
                    .filter(|enemy| {
                        !enemy.is_defeated
                            && !enemy.is_summoner_hidden
                            && combat_resolution::player_faces_enemy(combat, player_id.as_str(), enemy)
                    })
                    .all(|enemy| enemy.is_blocked)
            };
            combat_mut(state, "EndCombatPhase")?.all_damage_blocked_this_phase = all_blocked;

            // Check if any unassigned attack has an eligible unit damage option
            // (or an unpaid Thugs unit that the player can afford to pay for in AssignDamage).
            // If so, enter interactive AssignDamage phase.
            // Otherwise, auto-assign remaining damage (hero fallback).
            let has_unit_damage_option = {
                let combat = combat_ref(state, "EndCombatPhase")?;
                let player = &state.players[player_idx];
                combat_resolution::unassigned_attacks(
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
                    )
                    .eligible_unit_ids
                    .is_empty()
                }) || combat_resolution::has_payable_thugs_for_pending_damage(state, player_idx)
            };

            if has_unit_damage_option {
                combat_mut(state, "EndCombatPhase")?.phase = CombatPhase::AssignDamage;
                phase_events.push(GameEvent::CombatPhaseChanged {
                    phase: CombatPhase::AssignDamage,
                    summary: None,
                });
            } else {
                // Auto-assign all damage (no unit choices remain)
                let auto_damage_events = apply_auto_damage(state, player_idx)?;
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
            undo_stack.save(state);
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
                combat.declared_attack_targets = None;
                combat.declared_attack_type = None;
            }
            // Apply paralyze effect: if any unblocked Paralyze attack dealt wounds to hero,
            // discard all non-wound cards from hand
            if combat_ref(state, "EndCombatPhase")?.has_paralyze_damage_to_hero {
                discard_non_wounds_from_hand(&mut state.players[player_idx]);
            }

            // Remove undefeated summoned enemies (they don't persist to Attack phase)
            // and return all summon tokens (defeated or undefeated) to their color discard pile.
            let mut discarded_summons = Vec::new();
            {
                let combat = combat_mut(state, "EndCombatPhase")?;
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
                    enemy.is_summoner_hidden = false;
                }

                combat.phase = CombatPhase::Attack;
            }

            for (token_id, color) in &discarded_summons {
                mk_data::enemy_piles::discard_enemy_token(&mut state.enemy_tokens, token_id, *color);
            }

            // Dueling: grant Attack 1 Physical at Block→Attack transition
            skills_complex::apply_dueling_attack_bonus(state, player_idx);

            phase_events.push(GameEvent::CombatPhaseChanged {
                phase: CombatPhase::Attack,
                summary: None,
            });
        }
        CombatPhase::Attack => {
            // Combat completion is unconditionally irreversible (conquest rewards,
            // RNG rolls, token reconciliation, and scenario end).
            undo_stack.set_checkpoint();
            combat_end::end_combat(state, player_idx);
            return Ok(ApplyResult {
                needs_reenumeration: true,
                game_ended: false,
                events: Vec::new(),
            });
        }
    }

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: phase_events,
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
            let Some(def) = get_enemy(enemy.enemy_id.as_str()) else {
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
    Ok(())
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
            combat_resolution::unassigned_attacks(
                combat,
                &player.id,
                &state.active_modifiers,
            )
            .next()
            .map(|(enemy_idx, attack_index, attack)| {
                let options = combat_resolution::damage_assignment_options(
                    combat,
                    player,
                    &combat.enemies[enemy_idx],
                    &attack,
                );
                (enemy_idx, attack_index, options.forced_unit_id)
            })
        };

        let Some((enemy_idx, attack_index, forced_unit_id)) = next_target else {
            break;
        };

        let result = if let Some(unit_id) = forced_unit_id {
            apply_assign_damage_to_unit(state, player_idx, enemy_idx, attack_index, &unit_id, None)?
        } else {
            apply_assign_damage_to_hero(state, player_idx, enemy_idx, attack_index, None)?
        };
        damage_events.extend(result.events);
    }

    if combat_ref(state, "AutoDamage")?.has_paralyze_damage_to_hero {
        discard_non_wounds_from_hand(&mut state.players[player_idx]);
        combat_mut(state, "AutoDamage")?.has_paralyze_damage_to_hero = false;
    }

    Ok(damage_events)
}


fn discard_non_wounds_from_hand(player: &mut PlayerState) {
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

    let def = get_enemy(enemy.enemy_id.as_str()).ok_or_else(|| {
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
        || attack_index >= enemy.attacks_damage_assigned.len()
        || combat_resolution::attack_is_prevented(enemy, attack_index)
        || enemy.attacks_damage_assigned[attack_index]
    {
        return Err(ApplyError::InternalError(format!(
            "{action_name}: enemy attack is not pending damage assignment"
        )));
    }

    let attack = combat_resolution::effective_enemy_attack(
        combat,
        enemy,
        def,
        attack_index,
        &state.active_modifiers,
        player_id,
    );
    let options = combat_resolution::damage_assignment_options(combat, player, enemy, &attack);
    Ok((combat, enemy, attack, options))
}

/// Assign a specific enemy attack's damage to the hero.
pub(super) fn apply_assign_damage_to_hero(
    state: &mut GameState,
    player_idx: usize,
    enemy_index: usize,
    attack_index: usize,
    undo_stack: Option<&mut UndoStack>,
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

    if let Some(undo) = undo_stack {
        undo.save(state);
    }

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

    // Apply wounds to hero
    let player = &mut state.players[player_idx];
    if resolution.wound_immunity_consumed {
        player.flags.remove(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
    }
    for _ in 0..resolution.hand_wounds {
        player
            .hand
            .push(CardId::from(CARD_WOUND));
    }
    for _ in 0..resolution.discard_wounds {
        player
            .discard
            .push(CardId::from(CARD_WOUND));
    }

    player.wounds_received_this_turn.hand += resolution.hand_wounds;
    player.wounds_received_this_turn.discard += resolution.discard_wounds;
    if resolution.knocked_out {
        player.flags.insert(PlayerFlags::KNOCKED_OUT);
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

    // Mark attack as assigned
    combat.enemies[enemy_index].attacks_damage_assigned[attack_index] = true;
    combat.enemies[enemy_index].damage_assigned = true;

    let paralyze_triggered = is_paralyze && resolution.hand_wounds > 0;
    if paralyze_triggered {
        if is_turn_player || combat.enemy_assignments.is_none() {
            combat.has_paralyze_damage_to_hero = true;
        } else {
            // Invitees finish their own damage assignment without ending the proposer's phase.
            discard_non_wounds_from_hand(&mut state.players[player_idx]);
        }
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
    undo_stack: Option<&mut UndoStack>,
) -> Result<ApplyResult, ApplyError> {
    let (enemy_id, attack) = {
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
                    && matches!(u.state, UnitState::Ready | UnitState::Spent)
                    && !u.wounded
                    && !combat.has_paid_thugs_damage_influence(&player.id, &u.instance_id)
            });
            let message = if options.forced_unit_id.is_some() {
                "AssignDamageToUnit: damage is redirected to another unit"
            } else if !combat.units_allowed {
                "AssignDamageToUnit: units are not allowed in this combat"
            } else if unpaid_thugs {
                "AssignDamageToUnit: Thugs require 2 influence payment before absorbing damage"
            } else if !attack.allows_unit_assignment(combat, &enemy.instance_id, unit_instance_id)
            {
                "AssignDamageToUnit: Assassination requires hero assignment"
            } else {
                "AssignDamageToUnit: unit is not eligible to absorb damage"
            };
            return Err(ApplyError::InternalError(message.into()));
        }
        (enemy.enemy_id.clone(), attack)
    };
    let attack_element = attack.element;
    let is_poison = attack.is_poison;
    let is_paralyze = attack.is_paralyze;
    let effective_damage = attack.damage_to_target();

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

    if let Some(undo) = undo_stack {
        undo.save(state);
    }

    let unit = &state.players[player_idx].units[unit_idx];

    // Collect unit's resistances: granted by modifiers (AllUnits or OneUnit for this unit)
    let unit_resistances: Vec<ResistanceElement> = {
        let mut resistances = Vec::new();
        let player_id = &state.players[player_idx].id;
        for m in crate::modifiers::modifiers_for(
            &state.active_modifiers,
            crate::modifiers::ModifierTarget::Unit {
                owner_id: player_id,
                unit_index: Some(unit_idx),
            },
        ) {
            if let mk_types::modifier::ModifierEffect::GrantResistances {
                resistances: granted,
            } = &m.effect
            {
                for r in granted {
                    if !resistances.contains(r) {
                        resistances.push(*r);
                    }
                }
            }
        }
        resistances
    };

    let damage_result = combat_resolution::calculate_unit_damage(
        effective_damage,
        attack_element,
        is_poison,
        is_paralyze,
        unit_def.armor,
        unit.wounded,
        unit.used_resistance_this_combat,
        &unit_resistances,
    );

    // Apply result to unit (with Banner of Fortitude intercept)
    let mut actually_destroyed = false;
    let mut actually_wounded = false;
    let mut actually_poisoned = false;
    if damage_result.unit_destroyed {
        // Banner of Fortitude: "when the Unit is about to get wounded, flip this card
        // to ignore the wound and any additional effects from it" (including Paralyze).
        // Fortitude does NOT prevent destruction of an already-wounded unit.
        let negated = is_paralyze
            && !state.players[player_idx].units[unit_idx].wounded
            && sites::try_negate_wound_with_fortitude(state, player_idx, unit_instance_id);
        if !negated {
            state.players[player_idx].units.remove(unit_idx);
            // Keep OneUnit modifier indices aligned after removing a unit
            let destroyed_owner = state.players[player_idx].id.clone();
            crate::modifiers::reindex_unit_modifiers_on_destroy(
                &mut state.active_modifiers,
                &destroyed_owner,
                unit_idx,
            );
            actually_destroyed = true;
        } else if damage_result.resistance_used {
            state.players[player_idx].units[unit_idx].used_resistance_this_combat = true;
        }
    } else {
        if damage_result.unit_wounded {
            // Banner of Fortitude: negate the wound (and Poison if applicable)
            let negated =
                sites::try_negate_wound_with_fortitude(state, player_idx, unit_instance_id);
            if !negated {
                actually_wounded = true;
                actually_poisoned = damage_result.unit_poisoned;
                let target_unit = &mut state.players[player_idx].units[unit_idx];
                if damage_result.unit_poisoned {
                    target_unit.apply_poison_wound();
                } else {
                    target_unit.wounded = true;
                }
            }
        }
        if damage_result.resistance_used {
            state.players[player_idx].units[unit_idx].used_resistance_this_combat = true;
        }
    }

    // Mark attack as assigned
    let combat = combat_mut(state, "AssignDamageToUnit")?;
    let unit_took_wound = actually_wounded || actually_destroyed;
    record_vampiric_growth(
        combat,
        enemy_index,
        attack.vampiric_growth(u32::from(unit_took_wound)),
    );
    combat.enemies[enemy_index].attacks_damage_assigned[attack_index] = true;
    combat.enemies[enemy_index].damage_assigned = true;

    let player_id = state.players[player_idx].id.clone();
    let wounds = if unit_took_wound {
        if actually_poisoned {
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
            damage: effective_damage,
            target_unit_id: Some(unit_id),
            wounds,
            unit_destroyed: actually_destroyed,
            poison: actually_poisoned,
            paralyze: is_paralyze && actually_destroyed,
        }],
    })
}


// =============================================================================
// Combat modifier hook helpers
// =============================================================================

/// Count bonus fame from FamePerEnemyDefeated modifiers for defeated enemies.
pub(super) fn count_fame_per_enemy_bonus(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &PlayerId,
    defeated_summoned_flags: &[bool],
) -> u32 {
    use mk_types::modifier::ModifierEffect;

    let mut total_bonus = 0u32;
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::FamePerEnemyDefeated { fame_per_enemy, exclude_summoned } = &m.effect {
            let eligible_count = if *exclude_summoned {
                defeated_summoned_flags.iter().filter(|&&is_summoned| !is_summoned).count()
            } else {
                defeated_summoned_flags.len()
            };
            total_bonus += fame_per_enemy * eligible_count as u32;
        }
    }
    total_bonus
}


/// Count bonus fame from ScoutFameBonus modifiers when matching enemies are defeated.
fn count_scout_fame_bonus(
    modifiers: &[mk_types::modifier::ActiveModifier],
    player_id: &PlayerId,
    defeated_enemy_ids: &[String],
) -> u32 {
    use mk_types::modifier::ModifierEffect;

    let mut total = 0u32;
    for m in crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::ScoutFameBonus { revealed_enemy_ids, fame } = &m.effect {
            let any_match = defeated_enemy_ids.iter().any(|eid| revealed_enemy_ids.contains(eid));
            if any_match {
                total += fame;
            }
        }
    }
    total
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

