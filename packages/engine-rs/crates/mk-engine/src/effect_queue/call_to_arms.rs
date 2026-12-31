//! Call to Arms basic: use one ability of a unit in the Unit Offer as if it were
//! one of your recruits (Q&A Compendium, Call to Arms).
//!
//! Any ability can be borrowed, paying its mana cost (S15), through the same
//! execution path as activating a recruited unit. The offered unit stays in the
//! offer and is never spent. Exclusions: Magic Familiars (S8,
//! `restricted_from_free_recruit`), Delphana Masters (S9), and anywhere units
//! can't be used, such as a Dungeon/Tomb (S2). Heroes assault 2-Influence
//! payment (`PayHeroesAssaultInfluence`) also applies to borrowed Heroes units
//! via `validate_pay_heroes_assault_influence`, keeping unpaid offered Heroes
//! blocked until paid and consuming the credit on activation.
//!
//! Deferred: the borrowed ability resolves when the spell does, rather than
//! staying available for later in the turn (S1). Damage redirected onto the
//! borrowed unit (Shocktroops' Taunt, Q4/S5) and its self-wound persisting in
//! the offer (Utem Swordsmen, Q6) need offer units to hold wounds, so Taunt
//! isn't offered and the self-wound has no lasting effect.

use super::choice_resolution::ResolveChoiceError;
use super::magic_talent::is_offer_spell_mode_allowed;
use super::tome_of_all_spells::is_tome_offer_spell_allowed;
use super::utils::{
    eligible_unit_offer_indices, hand_indices_matching_offer_spells, resume_continuation,
    ColoredHandCardScope,
};
use super::ResolveResult;
use crate::card_payment;
use crate::legal_actions::units::{
    unit_ability_consumes_immediate_mana, unit_ability_usable_now, unit_combat_base_gate,
    unit_combat_gate,
};
use crate::undo::UndoStack;
use crate::unit_abilities::{execute_unit_ability, UnitAbilityActor};
use mk_data::cards::{CardDefinition, PoweredBy, CARD_MAGIC_TALENT, CARD_TOME_OF_ALL_SPELLS};
use mk_data::units::{
    requires_assault_influence_payment, UnitAbility, UnitDefinition, UNIT_DELPHANA_MASTERS,
};
use mk_types::effect::CardEffect;
use mk_types::enums::ManaColor;
use mk_types::ids::{CardId, UnitId, UnitInstanceId};
use mk_types::pending::{
    ActivePending, ChoiceResolution, ContinuationEntry, EffectMode, PendingChoice,
};
use mk_types::state::GameState;

/// Prefix of the instance id minted for each borrowed activation. A borrowed
/// unit has no army slot, but pendings and modifiers it creates (such as
/// Coordinated Fire's "every other unit" bonus) still need its own identity.
const CALL_TO_ARMS_UNIT_INSTANCE_PREFIX: &str = "call_to_arms_unit";

/// Whether `slot` of an offered unit can be borrowed right now.
///
/// When `require_heroes_paid` is `false`, the Heroes assault 2-Influence gate
/// is omitted (while still enforcing [`unit_combat_base_gate`] and all
/// phase/fortification/mana checks) so assault-payment validation can test
/// whether an offered Heroes unit would become borrowable once paid.
fn ability_is_borrowable(
    state: &GameState,
    player_idx: usize,
    unit: &UnitDefinition,
    slot: &mk_data::units::UnitAbilitySlot,
    can_afford: &dyn Fn(ManaColor) -> bool,
    require_heroes_paid: bool,
    require_immediate_mana: bool,
) -> bool {
    if let UnitAbility::SelectCombatEnemy(template) = slot.ability {
        if template.damage_redirect_from_unit {
            return false;
        }
    }
    if require_immediate_mana && !unit_ability_consumes_immediate_mana(state, player_idx, slot) {
        return false;
    }
    if state.players[player_idx].maze_entry.is_some() {
        return false;
    }
    if let Some(combat) = state.combat.as_deref() {
        let gate = if require_heroes_paid {
            unit_combat_gate(state, player_idx, combat, unit.id, None)
        } else {
            unit_combat_base_gate(state, player_idx, combat, None)
        };
        if gate.is_err() {
            return false;
        }
    } else if let Some(pvp) = state.pvp_combat.as_deref() {
        if crate::legal_actions::units::unit_pvp_combat_gate(state, player_idx, pvp).is_err() {
            return false;
        }
    }
    unit_ability_usable_now(state, player_idx, slot, can_afford)
}

/// Ability slots of `unit` that can be borrowed right now.
fn borrowable_ability_indices<'a>(
    state: &'a GameState,
    player_idx: usize,
    unit: &'a UnitDefinition,
    can_afford: &'a dyn Fn(ManaColor) -> bool,
    require_heroes_paid: bool,
    require_immediate_mana: bool,
) -> impl Iterator<Item = usize> + 'a {
    let unit_eligible = !unit.restricted_from_free_recruit && unit.id != UNIT_DELPHANA_MASTERS;
    unit.abilities
        .iter()
        .enumerate()
        .filter(move |(_, slot)| {
            unit_eligible
                && ability_is_borrowable(
                    state,
                    player_idx,
                    unit,
                    slot,
                    can_afford,
                    require_heroes_paid,
                    require_immediate_mana,
                )
        })
        .map(|(index, _)| index)
}

#[derive(Clone, Copy)]
enum CallToArmsUnitFilter {
    /// Normal Call to Arms resolution: any borrowable offered unit, enforcing the
    /// Heroes assault payment gate.
    AllBorrowable,
    /// Pre-payment check: only offered Heroes units, omitting the assault payment
    /// gate while still enforcing `unit_combat_base_gate` and phase/mana rules.
    OfferedHeroesIgnoringPayment,
}

/// Offered units with at least one borrowable ability under `filter`.
fn call_to_arms_unit_indices(
    state: &GameState,
    player_idx: usize,
    can_afford: &dyn Fn(ManaColor) -> bool,
    filter: CallToArmsUnitFilter,
    require_immediate_mana: bool,
) -> Vec<usize> {
    let (heroes_only, require_heroes_paid) = match filter {
        CallToArmsUnitFilter::AllBorrowable => (false, true),
        CallToArmsUnitFilter::OfferedHeroesIgnoringPayment => (true, false),
    };
    eligible_unit_offer_indices(&state.offers.units, |unit| {
        (!heroes_only || requires_assault_influence_payment(unit.id))
            && borrowable_ability_indices(
                state,
                player_idx,
                unit,
                can_afford,
                require_heroes_paid,
                require_immediate_mana,
            )
            .next()
            .is_some()
    })
}

fn can_pay_and_borrow_heroes(
    state: &GameState,
    player_idx: usize,
    card_def: &CardDefinition,
    mode: EffectMode,
) -> bool {
    let filter = CallToArmsUnitFilter::OfferedHeroesIgnoringPayment;
    let can_afford_for_cost = |cost: card_payment::CardManaCost| match cost {
        card_payment::CardManaCost::Free => !call_to_arms_unit_indices(
            state,
            player_idx,
            &can_afford_now(state, player_idx),
            filter,
            false,
        )
        .is_empty(),
        cost => card_payment::payments(state, player_idx, cost).any(
            |payment| {
                !call_to_arms_unit_indices(
                    state,
                    player_idx,
                    &|color| {
                        super::conditions::can_afford_mana_cost_after_payment(
                            state, player_idx, color, &payment,
                        )
                    },
                    filter,
                    false,
                )
                .is_empty()
            },
        ),
    };
    if mode == EffectMode::Powered
        && matches!(card_def.powered_by, PoweredBy::AnyBasic | PoweredBy::Either(..))
    {
        card_def.powered_by.allowed_colors().any(|color| {
            card_payment::cost(card_def, mode, Some(color)).is_some_and(can_afford_for_cost)
        })
    } else {
        card_payment::cost(card_def, mode, None).is_some_and(can_afford_for_cost)
    }
}

/// Whether `player_idx` can currently cast `CallToArms` (directly from hand,
/// via `MagicTalent` basic, or via `TomeOfAllSpells` basic) to borrow an
/// offered Heroes unit once `paid_heroes_assault_influence` is set.
pub(crate) fn can_borrow_heroes_after_assault_payment(
    state: &GameState,
    player_idx: usize,
) -> bool {
    let Some(combat) = state.combat.as_deref() else {
        return false;
    };
    if unit_combat_base_gate(state, player_idx, combat, None).is_err() {
        return false;
    }
    if call_to_arms_unit_indices(
        state,
        player_idx,
        &can_afford_now(state, player_idx),
        CallToArmsUnitFilter::OfferedHeroesIgnoringPayment,
        false,
    )
    .is_empty()
    {
        return false;
    }

    let hand = &state.players[player_idx].hand;

    // 1. Direct Call to Arms cast from hand (basic or powered).
    let has_direct_cast = hand.iter().any(|card_id| {
        let Some(card_def) = mk_data::cards::get_card(card_id.as_str()) else {
            return false;
        };
        [EffectMode::Basic, EffectMode::Powered].into_iter().any(|mode| {
            matches!(card_payment::card_mode_effect(&card_def, mode), CardEffect::CallToArms)
                && can_pay_and_borrow_heroes(state, player_idx, &card_def, mode)
        })
    });
    if has_direct_cast {
        return true;
    }

    // 2. Magic Talent basic from hand: reuse shared hand/offer-spell matching and
    // Magic Talent's mode-eligibility rules, checking post-cast Heroes borrowability
    // without requiring prior assault payment.
    let has_magic_talent_cast = hand
        .iter()
        .enumerate()
        .filter(|(_, card_id)| card_id.as_str() == CARD_MAGIC_TALENT)
        .any(|(mt_idx, _)| {
            !hand_indices_matching_offer_spells(
                state,
                player_idx,
                ColoredHandCardScope::AllColored,
                None,
                Some(mt_idx),
                |_, spell_def| {
                    [EffectMode::Basic, EffectMode::Powered].into_iter().any(|mode| {
                        is_offer_spell_mode_allowed(state, player_idx, spell_def, mode)
                            && matches!(
                                card_payment::card_mode_effect(spell_def, mode),
                                CardEffect::CallToArms
                            )
                            && can_pay_and_borrow_heroes(state, player_idx, spell_def, mode)
                    })
                },
            )
            .is_empty()
        });
    if has_magic_talent_cast {
        return true;
    }

    // 3. Tome of All Spells basic from hand: reuse shared hand/offer-spell matching
    // and Tome's offer-allowance rules (spell casts for free; current-mana Heroes
    // borrowability was already verified above).
    hand.iter()
        .enumerate()
        .filter(|(_, card_id)| card_id.as_str() == CARD_TOME_OF_ALL_SPELLS)
        .any(|(tome_idx, _)| {
            !hand_indices_matching_offer_spells(
                state,
                player_idx,
                ColoredHandCardScope::ActionCards,
                Some(CARD_TOME_OF_ALL_SPELLS),
                Some(tome_idx),
                |spell_id, spell_def| {
                    is_tome_offer_spell_allowed(state, player_idx, EffectMode::Basic, spell_id)
                        && matches!(
                            card_payment::card_mode_effect(spell_def, EffectMode::Basic),
                            CardEffect::CallToArms
                        )
                },
            )
            .is_empty()
        })
}

fn can_afford_now(state: &GameState, player_idx: usize) -> impl Fn(ManaColor) -> bool + '_ {
    move |color| crate::mana::can_afford_mana_cost(state, player_idx, color)
}

/// Call to Arms basic: choose an offered unit to borrow an ability from.
pub(super) fn apply_call_to_arms(state: &mut GameState, player_idx: usize) -> ResolveResult {
    let require_immediate = state.players[player_idx].has_immediate_spend_mana();
    let eligible_indices = call_to_arms_unit_indices(
        state,
        player_idx,
        &can_afford_now(state, player_idx),
        CallToArmsUnitFilter::AllBorrowable,
        require_immediate,
    );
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
            let require_immediate = state.players[player_idx].has_immediate_spend_mana();
            let ability_indices: Vec<usize> = borrowable_ability_indices(
                state,
                player_idx,
                unit,
                &can_afford_now(state, player_idx),
                true,
                require_immediate,
            )
            .collect();
            match ability_indices.as_slice() {
                [] => Err(ResolveChoiceError::InternalError(format!(
                    "Call to Arms: offered unit '{}' has no borrowable ability",
                    unit_id.as_str()
                ))),
                [ability_index] => use_borrowed_ability(
                    state,
                    player_idx,
                    unit,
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
            let unit = offered_unit(&unit_id)?;
            use_borrowed_ability(
                state,
                player_idx,
                unit,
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
    unit: &'static UnitDefinition,
    ability_index: usize,
    source_card_id: Option<CardId>,
    continuation: Vec<ContinuationEntry>,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let slot = unit
        .abilities
        .get(ability_index)
        .ok_or(ResolveChoiceError::InvalidChoiceIndex)?;

    let instance_id = UnitInstanceId::from(format!(
        "{CALL_TO_ARMS_UNIT_INSTANCE_PREFIX}_{}",
        state.next_instance_counter
    ));
    state.next_instance_counter += 1;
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
    // effects behind that choice.
    if state.players[player_idx].pending.has_active() {
        super::continuation::park_continuation(&mut state.players[player_idx].pending, continuation);
    } else {
        resume_continuation(state, player_idx, source_card_id, continuation, undo);
    }
    Ok(())
}

pub(super) fn is_resolvable(state: &GameState, player_idx: usize) -> bool {
    !call_to_arms_unit_indices(
        state,
        player_idx,
        &can_afford_now(state, player_idx),
        CallToArmsUnitFilter::AllBorrowable,
        false,
    )
    .is_empty()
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
    !call_to_arms_unit_indices(
        state,
        player_idx,
        &can_afford,
        CallToArmsUnitFilter::AllBorrowable,
        false,
    )
    .is_empty()
}

/// Whether an offered unit has a borrowable ability that consumes the player's
/// remaining `Immediate` mana token after `payment` pays Call to Arms's cast cost.
pub(super) fn can_consume_immediate_mana_after_payment(
    state: &GameState,
    player_idx: usize,
    payment: &mk_types::pending::CardManaPayment,
) -> bool {
    let can_afford = |color| {
        super::conditions::can_afford_mana_cost_after_payment(state, player_idx, color, payment)
    };
    !call_to_arms_unit_indices(
        state,
        player_idx,
        &can_afford,
        CallToArmsUnitFilter::AllBorrowable,
        true,
    )
    .is_empty()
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
