//! Unit recruitment, activation, ability resolution, and combat enemy selection.

use metrics::counter;
use mk_data::cards::{CARD_BANNER_OF_COMMAND, CARD_MYSTERIOUS_BOX};
use mk_data::units::UNIT_ALTEM_MAGES;
use mk_types::enums::*;
use mk_types::pending::ActivePending;
use mk_types::state::*;

use mk_types::modifier::ModifierEffect;

use crate::select_enemy::{apply_select_enemy_effects_with_card, compute_unit_combat_bonuses};
use crate::undo::UndoStack;
use crate::unit_abilities::{
    apply_unit_attack, apply_unit_block, consume_mana_for_unit, execute_unit_ability,
    UnitAbilityActor,
};
use crate::{commerce, mana};

use super::{ApplyError, ApplyResult};


// =============================================================================
// Unit recruitment
// =============================================================================

pub(super) fn apply_recruit_unit(
    state: &mut GameState,
    player_idx: usize,
    req: commerce::RecruitUnitRequest<'_>,
) -> Result<ApplyResult, ApplyError> {
    let plan = commerce::validate_recruit_unit(state, player_idx, req)
        .map_err(ApplyError::InternalError)?;
    let unit_id = req.unit_id;

    // Consume required recruit mana (Magic Familiars) before mutating influence/roster.
    if let Some(color) = plan.mana_token_color {
        let consumed = mana::consume_mana_cost(state, player_idx, ManaColor::from(color))
            .ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "RecruitUnit: cannot afford {:?} mana for '{}'",
                    color,
                    unit_id.as_str()
                ))
            })?;
        crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed);
    }

    // Apply blanket reputation + shield bonus (once per turn)
    commerce::apply_interaction_bonus_if_needed(state, player_idx);

    let player = &mut state.players[player_idx];
    player.influence_points -= plan.influence_cost;

    let instance_id =
        mk_types::ids::UnitInstanceId::from(format!("unit_{}", state.next_instance_counter));
    state.next_instance_counter += 1;

    let mana_token = plan.mana_token_color.map(|color| ManaToken {
        color: ManaColor::from(color),
        source: ManaTokenSource::Effect,
        cannot_power_spells: false,
    });

    let unit = PlayerUnit {
        instance_id,
        unit_id: unit_id.clone(),
        level: plan.level,
        state: UnitState::Ready,
        wounded: false,
        poisoned: false,
        used_resistance_this_combat: false,
        used_ability_indices: Vec::new(),
        mana_token,
    };

    let inst_id = unit.instance_id.clone();

    // Push unit — ArrayVec panics if over capacity, but validation already checked command_slots.
    state.players[player_idx].units.push(unit);
    counter!("mk_unit_recruited", "unit" => unit_id.as_str().to_string()).increment(1);

    // Bonds of Loyalty: bind only when the player recruited into the Bonds slot.
    if plan.use_bonds_of_loyalty {
        state.players[player_idx].bonds_of_loyalty_unit_instance_id = Some(inst_id.clone());
    }

    state.players[player_idx]
        .units_recruited_this_interaction
        .push(unit_id.clone());
    state.players[player_idx]
        .units_recruited_this_turn
        .push(inst_id.clone());
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN);
    state.players[player_idx]
        .flags
        .insert(PlayerFlags::HAS_TAKEN_ACTION_THIS_TURN);

    crate::volkare::remove_unit_offer_at(state, plan.offer_index);

    if let Some((mod_id, rep_change)) = plan.consumed_recruit_discount {
        if let Some(pos) = state.active_modifiers.iter().position(|m| m.id == mod_id) {
            state.active_modifiers.remove(pos);
        }
        if rep_change != 0 {
            crate::effect_queue::change_reputation(&mut state.players[player_idx], rep_change);
        }
    }

    // Banner of Command Basic played earlier this turn:
    // - If recruiting into the temporary slot above normal command slots, auto-bind it to the new unit
    //   so `normal_units_used <= normal_command_slots` always holds (preserving any open Bonds slot).
    // - Otherwise, if an unattached Banner of Command remains in `play_area`, offer optional assignment.
    if !plan.use_bonds_of_loyalty
        && commerce::normal_units_used(&state.players[player_idx])
            > commerce::normal_command_slots(&state.players[player_idx])
    {
        let attached =
            attach_banner_of_command_from_play_area(&mut state.players[player_idx], &inst_id);
        assert!(
            attached,
            "validated play_area Banner of Command must attach when recruiting above normal command slots"
        );
    } else if state.players[player_idx].pending.active.is_none()
        && commerce::has_unattached_banner_of_command_in_play_area(&state.players[player_idx])
    {
        maybe_offer_banner_of_command_assignment(state, player_idx, Vec::new(), None, None);
    }

    apply_recruitment_bonuses(state, player_idx);

    Ok(ApplyResult {
        needs_reenumeration: true,
        game_ended: false,
        events: Vec::new(),
    })
}

/// Apply all active `RecruitmentBonus` modifiers for `player_idx` after recruiting a unit.
///
/// Modifiers are NOT consumed ("for each Unit you recruit this turn") and stack additively
/// across all active modifiers applicable to the player. Reputation is clamped via
/// `change_reputation` and Fame respects Magical Seals via `award_fame`.
pub(crate) fn apply_recruitment_bonuses(state: &mut GameState, player_idx: usize) {
    let (total_rep, total_fame) = {
        let player_id = &state.players[player_idx].id;
        crate::modifiers::modifiers_for_in_state(
            state,
            crate::modifiers::ModifierTarget::Player(player_id),
        )
        .fold((0i32, 0u32), |(rep, fame), m| match &m.effect {
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit,
                fame_per_recruit,
            } => (
                rep.saturating_add(*reputation_per_recruit),
                fame.saturating_add(*fame_per_recruit),
            ),
            _ => (rep, fame),
        })
    };

    if total_rep != 0 {
        crate::effect_queue::change_reputation(&mut state.players[player_idx], total_rep);
    }
    if total_fame > 0 {
        crate::fame::award_fame(state, player_idx, total_fame);
    }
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

    if !crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
        state,
        player_idx,
        unit_instance_id.as_str(),
    ) {
        return Err(ApplyError::InternalError(
            "ActivateUnit: unit is not allowed during Maze/Labyrinth action".into(),
        ));
    }
    if let Some(ref combat) = state.combat {
        crate::legal_actions::units::unit_combat_gate(
            state,
            player_idx,
            combat,
            unit_id.as_str(),
            Some(unit_instance_id.as_str()),
        )
        .map_err(|reason| ApplyError::InternalError(format!("ActivateUnit: {reason}")))?;
    } else if let Some(pvp) = state.pvp_combat.as_deref() {
        crate::legal_actions::units::unit_pvp_combat_gate(state, player_idx, pvp)
            .map_err(|reason| ApplyError::InternalError(format!("ActivateUnit: {reason}")))?;
    }
    if !crate::legal_actions::units::unit_ability_usable_with_own_mana(state, player_idx, slot) {
        return Err(ApplyError::InternalError(format!(
            "ActivateUnit: ability {} on '{}' is not usable now",
            ability_index,
            unit_id.as_str()
        )));
    }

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

/// Resolve a UnitAbilityChoice pending.
pub(super) fn apply_resolve_unit_ability_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    let result = resolve_unit_ability_choice_option(
        state,
        player_idx,
        choice_index,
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
    undo_stack: &mut UndoStack,
) -> Result<ApplyResult, ApplyError> {
    // Validate before taking the pending so rejected choices leave it intact.
    let combat_phase = crate::pvp::combat_phase_for_state(state);
    let chosen = match state.players[player_idx].pending.active.as_ref() {
        Some(ActivePending::UnitAbilityChoice { options, .. }) => {
            let option = *options.get(choice_index).ok_or_else(|| {
                ApplyError::InternalError(format!(
                    "UnitAbilityChoice: invalid choice_index {} (options len {})",
                    choice_index,
                    options.len()
                ))
            })?;
            let allow_ranged_siege_melee = combat_phase == Some(CombatPhase::RangedSiege)
                && crate::combat::has_add_siege_to_attacks(state, player_idx);
            if !crate::legal_actions::units::unit_ability_choice_option_allowed(
                &option,
                combat_phase,
                allow_ranged_siege_melee,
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
            apply_unit_attack(
                state,
                player_idx,
                &unit_instance_id,
                value,
                unit_attack_bonus,
                CombatType::Melee,
                element,
            );
        }
        UnitAbilityChoiceOption::GainBlock { value, element } => {
            apply_unit_block(
                state,
                player_idx,
                &unit_instance_id,
                value,
                unit_block_bonus,
                element,
            );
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
            apply_unit_attack(
                state,
                player_idx,
                &unit_instance_id,
                value,
                unit_attack_bonus,
                CombatType::Melee,
                Element::ColdFire,
            );
        }
        UnitAbilityChoiceOption::GainColdFireBlock { value, mana_cost } => {
            consume_altem_mana(state, player_idx, mana_cost)?;
            apply_unit_block(
                state,
                player_idx,
                &unit_instance_id,
                value,
                unit_block_bonus,
                Element::ColdFire,
            );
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
// SelectCombatEnemy resolution
// =============================================================================

/// Resolve a SelectCombatEnemy pending choice.
pub(super) fn apply_resolve_select_enemy(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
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

    let Some(ActivePending::SelectCombatEnemy {
        unit_instance_id,
        card_id,
        unit_mana_cost,
        eligible_enemy_ids,
        template,
        continuation,
    }) = state.players[player_idx].pending.active.take()
    else {
        unreachable!("ActivePending::SelectCombatEnemy validated above");
    };

    let enemy_id = &eligible_enemy_ids[choice_index];
    if state.pvp_combat.is_some() {
        crate::pvp::apply_pvp_select_enemy_effects(
            state,
            player_idx,
            &unit_instance_id,
            card_id.as_ref(),
            unit_mana_cost,
            enemy_id,
            &template,
        )?;
    } else {
        apply_select_enemy_effects_with_card(
            state,
            player_idx,
            &unit_instance_id,
            card_id.as_ref(),
            enemy_id,
            &template,
            Some(undo_stack),
        )?;
    }

    if state.players[player_idx].pending.has_active() {
        crate::effect_queue::continuation::park_continuation(
            &mut state.players[player_idx].pending,
            continuation,
        );
    } else {
        let attribution = unit_instance_id
            .map(crate::effect_queue::continuation::PendingChoiceAttribution::unit)
            .unwrap_or_else(|| {
                crate::effect_queue::continuation::PendingChoiceAttribution::optional_card(card_id)
            });
        crate::effect_queue::continuation::run_continuation(
            state,
            player_idx,
            continuation,
            attribution,
            Some(undo_stack),
        );
    }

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
            let consumed = consume_mana_for_unit(state, player_idx, BasicManaColor::Blue)?;
            crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed);
            Ok(())
        }
        AltemMagesManaScaling::Red => {
            let consumed = consume_mana_for_unit(state, player_idx, BasicManaColor::Red)?;
            crate::card_play::check_mana_enhancement_trigger(state, player_idx, consumed);
            Ok(())
        }
        AltemMagesManaScaling::Both => {
            let consumed =
                mana::consume_mana_costs(state, player_idx, &[ManaColor::Blue, ManaColor::Red])
                    .ok_or_else(|| {
                        ApplyError::InternalError(
                            "AltemMagesColdFire: cannot afford both Blue and Red mana".into(),
                        )
                    })?;
            for color in consumed {
                crate::card_play::check_mana_enhancement_trigger(state, player_idx, color);
            }
            Ok(())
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

// =============================================================================
// Scout Peek helpers
// =============================================================================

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

    let token_id = hex_enemy.token_id.clone();

    // Do NOT reveal the token on the map — private peek only
    push_scout_fame_bonus_modifier(state, player_idx, unit_instance_id, token_id, fame_bonus);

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

    let token_id = draw_pile
        .first()
        .ok_or_else(|| ApplyError::InternalError("ScoutPeekPile: empty draw pile".into()))?
        .clone();

    push_scout_fame_bonus_modifier(state, player_idx, unit_instance_id, token_id, fame_bonus);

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
    token_id: mk_types::ids::EnemyTokenId,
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
            token_id,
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

/// Move an unattached `CARD_BANNER_OF_COMMAND` from `player.play_area` onto
/// `unit_instance_id` in `player.attached_banners` (detaching any existing banner
/// on that unit to discard). Returns `false` if unavailable or ineligible.
pub(crate) fn attach_banner_of_command_from_play_area(
    player: &mut PlayerState,
    unit_instance_id: &mk_types::ids::UnitInstanceId,
) -> bool {
    if !player.units.iter().any(|u| u.instance_id == *unit_instance_id) {
        return false;
    }
    if player.attached_banners.iter().any(|b| {
        b.banner_id.as_str() == CARD_BANNER_OF_COMMAND && b.unit_instance_id == *unit_instance_id
    }) {
        return false;
    }
    let replaces_existing = player
        .attached_banners
        .iter()
        .any(|b| b.unit_instance_id == *unit_instance_id);
    if !replaces_existing && player.attached_banners.is_full() {
        return false;
    }
    let Some(play_area_idx) = player
        .play_area
        .iter()
        .position(|c| c.as_str() == CARD_BANNER_OF_COMMAND)
    else {
        return false;
    };

    detach_banners_for_unit(player, unit_instance_id);
    let card = player.play_area.remove(play_area_idx);
    player.attached_banners.push(BannerAttachment {
        banner_id: card,
        unit_instance_id: unit_instance_id.clone(),
        is_used_this_round: false,
    });
    true
}

/// Units recruited this turn eligible to receive an unattached `CARD_BANNER_OF_COMMAND`
/// from `play_area`.
pub(crate) fn banner_of_command_play_area_eligible_units(
    state: &GameState,
    player_idx: usize,
) -> Vec<mk_types::ids::UnitInstanceId> {
    let player = &state.players[player_idx];
    if !commerce::has_unattached_banner_of_command_in_play_area(player) {
        return Vec::new();
    }
    let banners_full = player.attached_banners.is_full();
    player
        .units
        .iter()
        .filter(|unit| {
            commerce::can_assign_banner_of_command_to_unit(player, &unit.instance_id)
                && crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                    state,
                    player_idx,
                    unit.instance_id.as_str(),
                )
                && !player.attached_banners.iter().any(|b| {
                    b.banner_id.as_str() == CARD_BANNER_OF_COMMAND
                        && b.unit_instance_id == unit.instance_id
                })
                && (player
                    .attached_banners
                    .iter()
                    .any(|b| b.unit_instance_id == unit.instance_id)
                    || !banners_full)
        })
        .map(|unit| unit.instance_id.clone())
        .collect()
}

/// Install an optional `BannerOfCommandAssign` choice when `CARD_BANNER_OF_COMMAND`
/// is in `play_area` and at least one unit recruited this turn is eligible.
/// Returns `true` if a choice was installed.
pub(crate) fn maybe_offer_banner_of_command_assignment(
    state: &mut GameState,
    player_idx: usize,
    continuation: Vec<mk_types::pending::ContinuationEntry>,
    skill_id: Option<mk_types::ids::SkillId>,
    unit_instance_id: Option<mk_types::ids::UnitInstanceId>,
) -> bool {
    let eligible_unit_instance_ids = banner_of_command_play_area_eligible_units(state, player_idx);
    if eligible_unit_instance_ids.is_empty() {
        return false;
    }
    let options = vec![mk_types::effect::CardEffect::Noop; eligible_unit_instance_ids.len() + 1];
    state.players[player_idx].pending.active = Some(ActivePending::Choice(
        mk_types::pending::PendingChoice {
            card_id: Some(mk_types::ids::CardId::from(CARD_BANNER_OF_COMMAND)),
            skill_id,
            unit_instance_id,
            options,
            continuation,
            movement_bonus_applied: false,
            resolution: mk_types::pending::ChoiceResolution::BannerOfCommandAssign {
                eligible_unit_instance_ids,
            },
        },
    ));
    true
}

/// Remove a destroyed or disbanded unit and reconcile unit-bound state
/// (Bonds of Loyalty, attached banners returned to discard, `units_recruited_this_turn`,
/// and `OneUnit` modifier indices).
pub(crate) fn remove_player_unit(state: &mut GameState, player_idx: usize, unit_idx: usize) {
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
        player
            .units_recruited_this_turn
            .retain(|id| id != &removed.instance_id);
        detach_banners_for_unit(player, &removed.instance_id);
        player.id.clone()
    };
    crate::modifiers::reindex_unit_modifiers_on_destroy(
        &mut state.active_modifiers,
        &owner_id,
        unit_idx,
    );
}

