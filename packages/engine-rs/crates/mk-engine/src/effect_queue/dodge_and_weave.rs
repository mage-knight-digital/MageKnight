//! *Dodge and Weave* effect resolution, eligibility, and pre-attack wound tracking.

use mk_data::cards::CARD_DODGE_AND_WEAVE;
use mk_data::enemies::attack_count;
use mk_types::effect::CardEffect;
use mk_types::enums::{CombatPhase, CombatType, Element, PvpCombatPhase, PvpSubPhase};
use mk_types::ids::{CardId, PlayerId, UnitInstanceId};
use mk_types::modifier::{ModifierDuration, ModifierEffect, ModifierScope, ModifierSource};
use mk_types::pending::{ActivePending, ChoiceResolution, EffectMode, PendingChoice};
use mk_types::state::GameState;

use super::choice_resolution::ResolveChoiceError;
use super::ResolveResult;
use crate::combat_resolution;
use crate::undo::UndoStack;

pub(crate) const DODGE_AND_WEAVE_ATTACK_REDUCTION: i32 = 2;
const DODGE_AND_WEAVE_BASIC_ATTACK_BONUS: i32 = 1;
const DODGE_AND_WEAVE_POWERED_ATTACK_BONUS: i32 = 2;

/// Whether `player_id` added any wound (enemy or non-enemy) to hand before Attack phase
/// in the currently active PvE or PvP combat.
pub(crate) fn took_hand_wound_before_attack(state: &GameState, player_id: &PlayerId) -> bool {
    if let Some(combat) = state.combat.as_deref() {
        combat.took_hand_wound_before_attack(player_id)
    } else if let Some(pvp) = state.pvp_combat.as_deref() {
        pvp.took_hand_wound_before_attack(player_id)
    } else {
        false
    }
}

/// Record that `player_idx` actually added a non-enemy wound to hand during a pre-Attack
/// combat phase (PvE `RangedSiege | Block | AssignDamage` or PvP before their Melee Attack).
///
/// Tracked in `non_enemy_wounds_to_hand_pre_attack` rather than `wounds_to_hand_by_player`
/// so self-inflicted card wounds suppress *Dodge and Weave* without triggering Knockout.
pub(crate) fn record_non_enemy_combat_hand_wound(state: &mut GameState, player_idx: usize) {
    let player_id = state.players[player_idx].id.clone();
    let is_turn_owner = crate::legal_actions::turn_owner_player_id(state) == Some(&player_id);

    if let Some(combat) = state.combat.as_deref_mut() {
        let is_participant = if !combat.cooperative_participants.is_empty() {
            combat.cooperative_participants.contains(&player_id)
        } else {
            is_turn_owner
        };
        if is_participant
            && matches!(
                combat.phase,
                CombatPhase::RangedSiege | CombatPhase::Block | CombatPhase::AssignDamage
            )
        {
            combat.non_enemy_wounds_to_hand_pre_attack.insert(player_id);
        }
        return;
    }

    if let Some(pvp) = state.pvp_combat.as_deref_mut() {
        let is_participant = pvp.aggressor_idx == player_idx || pvp.defender_idx == player_idx;
        let is_own_melee_attack = pvp.phase == PvpCombatPhase::Melee
            && pvp.sub_phase == PvpSubPhase::Attack
            && pvp.current_attacker_id.as_ref() == Some(&player_id);
        if is_participant && !is_own_melee_attack {
            pvp.non_enemy_wounds_to_hand_pre_attack.insert(player_id);
        }
    }
}

/// Returns true if *Dodge and Weave* is currently in the Attack phase (PvE `Attack` or
/// PvP `Melee` + `Attack`).
fn is_in_attack_phase(state: &GameState) -> bool {
    if let Some(combat) = state.combat.as_deref() {
        return combat.phase == CombatPhase::Attack;
    }
    state
        .pvp_combat
        .as_deref()
        .is_some_and(|pvp| pvp.phase == PvpCombatPhase::Melee && pvp.sub_phase == PvpSubPhase::Attack)
}

/// Eligible `(target_id, attack_index)` pairs for *Dodge and Weave* attack reduction.
///
/// - PvE (`RangedSiege | Block`): undefeated, visible, non-Volkare, non-summoner enemies
///   faced by `player_idx` without `EnemySkipAttack`, for each unprevented attack whose
///   effective damage is still `> 0`. Bypasses `ArcaneImmunity` (FAQ S1).
/// - PvP (`Block` as blocker): unprevented unit contributions with remaining damage `> 0`,
///   plus `PVP_HERO_ATTACK_TARGET` if the opponent hero's unprevented attack portion is `> 0`.
pub(crate) fn dodge_and_weave_eligible_attacks(
    state: &GameState,
    player_idx: usize,
) -> Vec<(String, usize)> {
    let player_id = &state.players[player_idx].id;

    if let Some(combat) = state.combat.as_deref() {
        if !matches!(combat.phase, CombatPhase::RangedSiege | CombatPhase::Block) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for enemy in &combat.enemies {
            if !combat_resolution::is_targetable_by_player_effects(enemy)
                || !combat_resolution::can_attack_player(
                    combat,
                    enemy,
                    player_id,
                    &state.active_modifiers,
                )
            {
                continue;
            }
            let Some(def) = combat_resolution::enemy_definition(enemy) else {
                continue;
            };
            if combat_resolution::is_summoner(def) {
                continue;
            }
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
                    .damage
                        > 0
                {
                    out.push((enemy.instance_id.to_string(), attack_index));
                }
            }
        }
        return out;
    }

    if let Some(pvp) = state.pvp_combat.as_deref() {
        if pvp.phase == PvpCombatPhase::DefenderAttendance || pvp.sub_phase != PvpSubPhase::Block {
            return Vec::new();
        }
        let (_, blocker_idx) = crate::pvp::pvp_attacker_and_blocker_idx(pvp);
        if player_idx != blocker_idx {
            return Vec::new();
        }
        let Some(pending) = pvp.pending_attack.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut unit_total = 0u32;
        for contrib in &pending.contributions {
            if !contrib.prevented {
                let total = contrib.elements.total();
                unit_total = unit_total.saturating_add(total);
                if total > 0 {
                    out.push((contrib.unit_instance_id.as_str().to_string(), 0));
                }
            }
        }
        if pending.total_attack.saturating_sub(unit_total) > 0 {
            out.push((crate::pvp::PVP_HERO_ATTACK_TARGET.to_string(), 0));
        }
        return out;
    }

    Vec::new()
}

/// Gate 2 resolvability check for `CardEffect::DodgeAndWeave`.
pub(crate) fn is_resolvable(state: &GameState, player_idx: usize) -> bool {
    let player_id = &state.players[player_idx].id;

    if let Some(combat) = state.combat.as_deref() {
        return match combat.phase {
            CombatPhase::RangedSiege | CombatPhase::Block => {
                !took_hand_wound_before_attack(state, player_id)
                    || !dodge_and_weave_eligible_attacks(state, player_idx).is_empty()
            }
            CombatPhase::Attack => !took_hand_wound_before_attack(state, player_id),
            CombatPhase::AssignDamage => false,
        };
    }

    if let Some(pvp) = state.pvp_combat.as_deref() {
        if pvp.phase == PvpCombatPhase::DefenderAttendance {
            return false;
        }
        return match pvp.sub_phase {
            PvpSubPhase::Attack if pvp.phase == PvpCombatPhase::Melee => {
                !took_hand_wound_before_attack(state, player_id)
            }
            PvpSubPhase::Attack | PvpSubPhase::Block => {
                !took_hand_wound_before_attack(state, player_id)
                    || !dodge_and_weave_eligible_attacks(state, player_idx).is_empty()
            }
            PvpSubPhase::AssignDamage => false,
        };
    }

    false
}

fn apply_single_reduction(
    state: &mut GameState,
    player_idx: usize,
    target_id: &str,
    attack_index: usize,
) {
    if state.pvp_combat.is_some() {
        if target_id == crate::pvp::PVP_HERO_ATTACK_TARGET {
            crate::pvp::adjust_pvp_hero_pending_attack(
                state,
                -DODGE_AND_WEAVE_ATTACK_REDUCTION,
                0,
            );
        } else {
            crate::pvp::adjust_pvp_unit_pending_attack(
                state,
                &UnitInstanceId::from(target_id),
                -DODGE_AND_WEAVE_ATTACK_REDUCTION,
                0,
            );
        }
    } else {
        let player_id = state.players[player_idx].id.clone();
        crate::select_enemy::push_single_attack_reduction_modifier(
            state,
            player_idx,
            target_id,
            ModifierSource::Card {
                card_id: CardId::from(CARD_DODGE_AND_WEAVE),
                player_id,
            },
            -DODGE_AND_WEAVE_ATTACK_REDUCTION,
            0,
            attack_index,
        );
    }
}

fn resolve_reduction_step(
    state: &mut GameState,
    player_idx: usize,
    mut remaining: u8,
) -> ResolveResult {
    while remaining > 0 {
        let targets = dodge_and_weave_eligible_attacks(state, player_idx);
        match targets.len() {
            0 => return ResolveResult::Applied,
            1 => {
                let (target_id, attack_index) = &targets[0];
                apply_single_reduction(state, player_idx, target_id, *attack_index);
                remaining -= 1;
            }
            _ => {
                let options = vec![CardEffect::Noop; targets.len()];
                return ResolveResult::NeedsChoiceWith(
                    options,
                    ChoiceResolution::DodgeAndWeaveAttackTarget { targets, remaining },
                );
            }
        }
    }
    ResolveResult::Applied
}

pub(super) fn apply_dodge_and_weave(
    state: &mut GameState,
    player_idx: usize,
    mode: EffectMode,
) -> ResolveResult {
    let (bonus, picks) = match mode {
        EffectMode::Basic => (DODGE_AND_WEAVE_BASIC_ATTACK_BONUS, 1u8),
        EffectMode::Powered => (DODGE_AND_WEAVE_POWERED_ATTACK_BONUS, 2u8),
    };
    let player_id = state.players[player_idx].id.clone();

    if is_in_attack_phase(state) {
        if !took_hand_wound_before_attack(state, &player_id) {
            super::atomic::apply_card_bonused_attack(
                state,
                player_idx,
                bonus as u32,
                CombatType::Melee,
                Element::Physical,
                Some(&CardId::from(CARD_DODGE_AND_WEAVE)),
            );
            return ResolveResult::Applied;
        }
        return ResolveResult::Skipped;
    }

    if state.combat.is_none() && state.pvp_combat.is_none() {
        return ResolveResult::Skipped;
    }

    crate::modifiers::push_modifier(
        state,
        player_idx,
        "dodge_and_weave_bonus",
        ModifierSource::Card {
            card_id: CardId::from(CARD_DODGE_AND_WEAVE),
            player_id,
        },
        ModifierDuration::Combat,
        ModifierScope::SelfScope,
        ModifierEffect::DodgeAndWeaveAttackBonus { amount: bonus },
    );

    resolve_reduction_step(state, player_idx, picks)
}

pub(super) fn resolve_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let ChoiceResolution::DodgeAndWeaveAttackTarget { targets, remaining } = &choice.resolution
    else {
        return Err(ResolveChoiceError::InternalError(
            "DodgeAndWeave: unexpected choice resolution".into(),
        ));
    };
    let Some((target_id, attack_index)) = targets.get(choice_index) else {
        state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
        return Err(ResolveChoiceError::InvalidChoiceIndex);
    };
    apply_single_reduction(state, player_idx, target_id, *attack_index);

    let mut next_remaining = remaining.saturating_sub(1);
    while next_remaining > 0 {
        let next_targets = dodge_and_weave_eligible_attacks(state, player_idx);
        match next_targets.len() {
            0 => break,
            1 => {
                let (next_id, next_idx) = &next_targets[0];
                apply_single_reduction(state, player_idx, next_id, *next_idx);
                next_remaining -= 1;
            }
            _ => {
                let options = vec![CardEffect::Noop; next_targets.len()];
                state.players[player_idx].pending.active =
                    Some(ActivePending::Choice(PendingChoice {
                        card_id: choice.card_id,
                        skill_id: None,
                        unit_instance_id: None,
                        options,
                        continuation: choice.continuation,
                        movement_bonus_applied: choice.movement_bonus_applied,
                        resolution: ChoiceResolution::DodgeAndWeaveAttackTarget {
                            targets: next_targets,
                            remaining: next_remaining,
                        },
                    }));
                return Ok(());
            }
        }
    }

    super::continuation::run_continuation(
        state,
        player_idx,
        choice.continuation,
        super::continuation::PendingChoiceAttribution::optional_card(choice.card_id),
        undo,
    );
    Ok(())
}

/// Consume all active `DodgeAndWeaveAttackBonus` modifiers for `player_idx` at the
/// `AssignDamage -> Attack` transition (PvE) or PvP Melee start, granting Physical Melee
/// Attack iff no wounds were added to hand during previous combat phases.
pub(crate) fn apply_dodge_and_weave_attack_bonus(state: &mut GameState, player_idx: usize) {
    let player_id = state.players[player_idx].id.clone();
    let mut total_bonus = 0i32;
    state.active_modifiers.retain(|m| {
        if crate::modifiers::modifier_applies_to_player(m, &player_id) {
            if let ModifierEffect::DodgeAndWeaveAttackBonus { amount } = m.effect {
                total_bonus = total_bonus.saturating_add(amount);
                return false;
            }
        }
        true
    });
    if total_bonus > 0 && !took_hand_wound_before_attack(state, &player_id) {
        crate::combat::apply_attack_with_modifiers(
            state,
            player_idx,
            total_bonus as u32,
            CombatType::Melee,
            Element::Physical,
        );
    }
}
