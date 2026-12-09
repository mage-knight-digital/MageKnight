//! Call to Arms basic: use one ability of a unit in the Unit Offer as if it were
//! one of your recruits (Q&A Compendium, Call to Arms).
//!
//! Any ability can be borrowed, paying its mana cost (S15), through the same
//! execution path as activating a recruited unit. The offered unit stays in the
//! offer and is never spent. Exclusions: Magic Familiars (S8,
//! `restricted_from_free_recruit`), Delphana Masters (S9), and anywhere units
//! can't be used, such as a Dungeon/Tomb (S2).
//!
//! Deferred: the borrowed ability resolves when the spell does, rather than
//! staying available for later in the turn (S1). Damage redirected onto the
//! borrowed unit (Shocktroops' Taunt, Q4/S5) and its self-wound persisting in
//! the offer (Utem Swordsmen, Q6) need offer units to hold wounds, so Taunt
//! isn't offered and the self-wound has no lasting effect.

use super::choice_resolution::ResolveChoiceError;
use super::utils::{eligible_unit_offer_indices, resume_continuation};
use super::ResolveResult;
use crate::action_pipeline::{execute_unit_ability, UnitAbilityActor};
use crate::legal_actions::units::unit_ability_usable_now;
use crate::undo::UndoStack;
use mk_data::units::{UnitAbility, UnitDefinition, DELPHANA_MASTERS_UNIT_ID};
use mk_types::effect::CardEffect;
use mk_types::enums::{CombatPhase, ManaColor};
use mk_types::ids::{CardId, UnitId, UnitInstanceId};
use mk_types::pending::{
    ActivePending, ChoiceResolution, ContinuationEntry, PendingChoice,
};
use mk_types::state::GameState;

/// Instance id recorded on pendings and modifiers created by a borrowed unit,
/// which has no army slot of its own.
pub(crate) const CALL_TO_ARMS_UNIT_INSTANCE_ID: &str = "call_to_arms_unit";

/// Whether `slot` of an offered unit can be borrowed right now.
fn ability_is_borrowable(
    state: &GameState,
    player_idx: usize,
    unit: &UnitDefinition,
    slot: &mk_data::units::UnitAbilitySlot,
    can_afford: &dyn Fn(ManaColor) -> bool,
) -> bool {
    if let UnitAbility::SelectCombatEnemy(template) = slot.ability {
        if template.damage_redirect_from_unit {
            return false;
        }
    }
    if let Some(combat) = state.combat.as_deref() {
        if !combat.units_allowed
            || combat.phase == CombatPhase::AssignDamage
            || !crate::legal_actions::is_active_player(state, player_idx)
            || (crate::combat_resolution::unit_requires_heroes_assault_payment(combat, unit.id)
                && !combat.paid_heroes_assault_influence)
        {
            return false;
        }
    }
    unit_ability_usable_now(state, player_idx, slot, can_afford)
}

/// Ability slots of `unit` that can be borrowed right now.
fn borrowable_ability_indices(
    state: &GameState,
    player_idx: usize,
    unit: &UnitDefinition,
    can_afford: &dyn Fn(ManaColor) -> bool,
) -> Vec<usize> {
    if unit.restricted_from_free_recruit || unit.id == DELPHANA_MASTERS_UNIT_ID {
        return Vec::new();
    }
    unit.abilities
        .iter()
        .enumerate()
        .filter(|(_, slot)| ability_is_borrowable(state, player_idx, unit, slot, can_afford))
        .map(|(index, _)| index)
        .collect()
}

/// Offered units with at least one ability that can be borrowed right now.
fn call_to_arms_unit_indices(
    state: &GameState,
    player_idx: usize,
    can_afford: &dyn Fn(ManaColor) -> bool,
) -> Vec<usize> {
    eligible_unit_offer_indices(&state.offers.units, |unit| {
        !borrowable_ability_indices(state, player_idx, unit, can_afford).is_empty()
    })
}

fn can_afford_now(state: &GameState, player_idx: usize) -> impl Fn(ManaColor) -> bool + '_ {
    move |color| crate::mana::can_afford_mana_cost(state, player_idx, color)
}

/// Call to Arms basic: choose an offered unit to borrow an ability from.
pub(super) fn apply_call_to_arms(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let eligible_indices =
        call_to_arms_unit_indices(state, player_idx, &can_afford_now(state, player_idx));
    if eligible_indices.is_empty() {
        return ResolveResult::Skipped;
    }
    let options = eligible_indices.iter().map(|_| CardEffect::Noop).collect();
    ResolveResult::NeedsChoiceWith(
        options,
        ChoiceResolution::CallToArmsUnitSelect {
            eligible_unit_indices: eligible_indices,
        },
    )
}

/// Resume a saved unit or ability choice.
pub(super) fn resolve_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let source_card_id = choice.card_id.clone();
    match choice.resolution {
        ChoiceResolution::CallToArmsUnitSelect {
            eligible_unit_indices,
        } => {
            let unit_id = eligible_unit_indices
                .get(choice_index)
                .and_then(|&offer_idx| state.offers.units.get(offer_idx))
                .cloned()
                .ok_or(ResolveChoiceError::InvalidChoiceIndex)?;
            let unit = offered_unit(&unit_id)?;
            let ability_indices =
                borrowable_ability_indices(state, player_idx, unit, &can_afford_now(state, player_idx));
            match ability_indices.as_slice() {
                [] => {
                    resume_continuation(state, player_idx, source_card_id, choice.continuation, undo);
                    Ok(())
                }
                [ability_index] => use_borrowed_ability(
                    state,
                    player_idx,
                    &unit_id,
                    *ability_index,
                    source_card_id,
                    choice.continuation,
                    undo,
                ),
                _ => {
                    state.players[player_idx].pending.active =
                        Some(ActivePending::Choice(PendingChoice {
                            card_id: source_card_id,
                            skill_id: None,
                            unit_instance_id: None,
                            options: ability_indices.iter().map(|_| CardEffect::Noop).collect(),
                            continuation: choice.continuation,
                            movement_bonus_applied: false,
                            resolution: ChoiceResolution::CallToArmsAbilitySelect {
                                unit_id,
                                ability_indices,
                            },
                        }));
                    Ok(())
                }
            }
        }
        ChoiceResolution::CallToArmsAbilitySelect {
            unit_id,
            ability_indices,
        } => {
            let ability_index = *ability_indices
                .get(choice_index)
                .ok_or(ResolveChoiceError::InvalidChoiceIndex)?;
            use_borrowed_ability(
                state,
                player_idx,
                &unit_id,
                ability_index,
                source_card_id,
                choice.continuation,
                undo,
            )
        }
        _ => Err(ResolveChoiceError::InternalError(
            "unexpected Call to Arms choice".to_string(),
        )),
    }
}

fn offered_unit(unit_id: &UnitId) -> Result<&'static UnitDefinition, ResolveChoiceError> {
    mk_data::units::get_unit(unit_id.as_str()).ok_or_else(|| {
        ResolveChoiceError::InternalError(format!("Call to Arms: unknown unit '{}'", unit_id.as_str()))
    })
}

/// Use one ability of the offered unit, then continue the casting card's effects.
fn use_borrowed_ability(
    state: &mut GameState,
    player_idx: usize,
    unit_id: &UnitId,
    ability_index: usize,
    source_card_id: Option<CardId>,
    continuation: Vec<ContinuationEntry>,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let unit = offered_unit(unit_id)?;
    let slot = unit
        .abilities
        .get(ability_index)
        .ok_or(ResolveChoiceError::InvalidChoiceIndex)?;
    if !ability_is_borrowable(state, player_idx, unit, slot, &can_afford_now(state, player_idx)) {
        return Err(ResolveChoiceError::InternalError(format!(
            "Call to Arms: ability {} of '{}' is not usable now",
            ability_index,
            unit_id.as_str()
        )));
    }

    let instance_id = UnitInstanceId::from(CALL_TO_ARMS_UNIT_INSTANCE_ID);
    execute_unit_ability(
        state,
        player_idx,
        UnitAbilityActor {
            instance_id: &instance_id,
            unit_idx: None,
            unit_id: unit.id,
        },
        slot,
        undo.as_deref_mut(),
    )
    .map_err(|err| ResolveChoiceError::InternalError(format!("Call to Arms: {err:?}")))?;

    // An ability that pauses for its own choice keeps the rest of the card's
    // effects behind that choice, as `EffectQueue::drain` does for `PendingSet`.
    if !state.players[player_idx].pending.has_active() {
        resume_continuation(state, player_idx, source_card_id, continuation, undo);
        return Ok(());
    }
    let pending = &mut state.players[player_idx].pending;
    match &mut pending.active {
        Some(ActivePending::Choice(choice)) => choice.continuation.extend(continuation),
        Some(ActivePending::SelectCombatEnemy {
            continuation: enemy_continuation,
            ..
        }) => enemy_continuation.extend(continuation),
        _ => {
            let mut parked = continuation;
            parked.append(&mut pending.continuation);
            pending.continuation = parked;
        }
    }
    Ok(())
}

pub(super) fn is_resolvable(state: &GameState, player_idx: usize) -> bool {
    !call_to_arms_unit_indices(state, player_idx, &can_afford_now(state, player_idx)).is_empty()
}

/// Whether an offered unit still has a usable ability after paying `payment`
/// to cast Call to Arms (S15: the borrowed ability's own mana must be paid too).
pub(super) fn is_resolvable_after_payment(
    state: &GameState,
    player_idx: usize,
    payment: &mk_types::pending::CardManaPayment,
) -> bool {
    let can_afford = |color| {
        super::conditions::can_afford_mana_cost_after_payment(state, player_idx, color, payment)
    };
    !call_to_arms_unit_indices(state, player_idx, &can_afford).is_empty()
}

/// Label for one borrowable ability, e.g. "Block 4 Fire (Red mana)".
pub(crate) fn describe_call_to_arms_ability(unit_id: &UnitId, ability_index: usize) -> Option<String> {
    let slot = mk_data::units::get_unit(unit_id.as_str())?.abilities.get(ability_index)?;
    let description = slot.ability.describe();
    Some(match slot.mana_cost {
        Some(color) => format!("{description} ({color:?} mana)"),
        None => description,
    })
}
