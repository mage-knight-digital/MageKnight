//! Magic Talent's basic spell casting and powered spell acquisition.
//!
//! ## Rule Interpretations & Scope (#1315)
//!
//! - **Spells as discards (basic):** Allowed. Card text says "Discard a card of any
//!   color" and Q&A ruling Magic Talent S3 excludes Artifacts specifically because
//!   they have no color. Any card in hand with a `BasicManaColor` (Basic Action,
//!   Advanced Action, or Spell) is eligible to discard; colorless Artifacts and
//!   Wounds are excluded. Self-exclusion uses the played card's hand index rather
//!   than its card ID.
//! - **Powered (strong) spell effects (basic):** Allowed when playable and
//!   affordable. Card text says "play one Spell card of the same color in the
//!   Spells offer this turn as if it were in your hand", so both `EffectMode::Basic`
//!   (spell color) and `EffectMode::Powered` (spell color + Black, gated by Night /
//!   Dungeon / Tomb / `AllowBlackAtDay` and `cannot_power_spells`) are offered via
//!   the shared `card_payment` pipeline.
//! - **Timing ("this turn"):** Deferred. Casting currently resolves immediately
//!   when Magic Talent is played rather than keeping a rest-of-turn permission
//!   window open.

use super::choice_resolution::ResolveChoiceError;
use super::conditions::is_resolvable;
use super::utils::{
    colored_card_offer_entries, hand_indices_matching_offer_spells, replenish_spell_offer,
    resolve_eligible_noop_choice, ColoredHandCardScope,
};
use super::ResolveResult;
use crate::card_payment;
use crate::card_play::{resolve_paid_card_with_continuation, CardPlayResult, PaidCardCast};
use crate::mana::{self, ManaPaymentSource};
use crate::undo::UndoStack;
use mk_data::cards::{CardCategory, CardDefinition, CARD_SPACE_BENDING};
use mk_types::effect::CardEffect;
use mk_types::enums::{BasicManaColor, CombatPhase, ManaColor};
use mk_types::ids::CardId;
use mk_types::pending::{
    ActivePending, CardManaPayment, ChoiceResolution, ContinuationEntry,
    EffectMode, MagicTalentSpellEntry, PendingChoice,
};
use mk_types::state::{GameState, PlayerFlags};

/// Check context/phase/mode gates for casting an offer spell in `mode`
/// (Time Bending gate plus Combat/Healing rules per O5/S5), independent of
/// effect resolvability and mana payment.
pub(super) fn is_offer_spell_mode_allowed(
    state: &GameState,
    player_idx: usize,
    spell_def: &CardDefinition,
    mode: EffectMode,
) -> bool {
    if mode == EffectMode::Powered
        && spell_def.id == CARD_SPACE_BENDING
        && crate::cooperative_assault::is_time_bending_blocked(state, player_idx)
    {
        return false;
    }

    let effect = card_payment::card_mode_effect(spell_def, mode);
    let categories = match mode {
        EffectMode::Basic => spell_def.basic_categories,
        EffectMode::Powered => spell_def.powered_categories,
    };

    // Magic Talent S5 / Basic Action Cards O5:
    // No Combat spell outside Combat, no Healing spell during Combat, and
    // enforce ordinary combat-phase restrictions (e.g., Tornado only in Attack).
    if let Some(phase) = crate::pvp::combat_phase_for_state(state) {
        if phase == CombatPhase::AssignDamage
            || categories.contains(&CardCategory::Healing)
            || crate::legal_actions::cards::is_combat_effect_dominated(
                state,
                player_idx,
                phase,
                effect,
            )
        {
            return false;
        }
    } else if categories.contains(&CardCategory::Combat) {
        return false;
    }

    true
}

/// Check whether an offer spell can be legally cast in `mode` right now
/// (Combat/Healing rules per O5/S5, Time Bending gate, effect resolvability,
/// and spell mana affordability per S1/A10/S12/S4).
fn is_offer_spell_castable(
    state: &GameState,
    player_idx: usize,
    spell_def: &CardDefinition,
    mode: EffectMode,
) -> bool {
    is_offer_spell_mode_allowed(state, player_idx, spell_def, mode)
        && is_resolvable(state, player_idx, card_payment::card_mode_effect(spell_def, mode))
        && card_payment::can_pay(state, player_idx, spell_def, mode, None)
}

/// Collect castable offer spells (basic and/or powered) matching any color in `colors`.
fn eligible_offer_spells_for_colors(
    state: &GameState,
    player_idx: usize,
    colors: &[BasicManaColor],
) -> Vec<MagicTalentSpellEntry> {
    let mut entries = Vec::new();
    for (offer_index, spell_id, spell_color) in
        colored_card_offer_entries(&state.offers.spells, mk_data::cards::get_spell_color)
    {
        if !colors.contains(&spell_color) {
            continue;
        }
        let Some(spell_def) = mk_data::cards::get_spell_card(spell_id.as_str()) else {
            continue;
        };
        for mode in [EffectMode::Basic, EffectMode::Powered] {
            if is_offer_spell_castable(state, player_idx, &spell_def, mode) {
                entries.push(MagicTalentSpellEntry {
                    offer_index,
                    spell_id: spell_id.clone(),
                    spell_color,
                    mode,
                });
            }
        }
    }
    entries
}

/// Collect hand indices of colored cards (excluding `excluded_hand_index`) whose
/// color matches at least one castable spell in the Spells offer.
fn eligible_discard_hand_indices(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
) -> Vec<usize> {
    hand_indices_matching_offer_spells(
        state,
        player_idx,
        ColoredHandCardScope::AllColored,
        None,
        excluded_hand_index,
        |_, spell_def| {
            [EffectMode::Basic, EffectMode::Powered]
                .into_iter()
                .any(|mode| is_offer_spell_castable(state, player_idx, spell_def, mode))
        },
    )
}

fn discard_hand_card(state: &mut GameState, player_idx: usize, hand_index: usize) {
    let player = &mut state.players[player_idx];
    let discarded = player.hand.remove(hand_index);
    player.discard.push(discarded);
    player.flags.insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
}

struct ValidatedSpellCast {
    spell_id: CardId,
    spell_def: CardDefinition,
    mode: EffectMode,
    payments: Vec<CardManaPayment>,
}

fn cast_offer_spell(
    state: &mut GameState,
    player_idx: usize,
    cast: ValidatedSpellCast,
    continuation: Vec<ContinuationEntry>,
    undo: Option<&mut UndoStack>,
) -> CardPlayResult {
    let ValidatedSpellCast {
        spell_id,
        spell_def,
        mode,
        payments,
    } = cast;
    let effect = card_payment::card_mode_effect(&spell_def, mode).clone();

    if payments.len() > 1 {
        let options = vec![CardEffect::Noop; payments.len()];
        state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(spell_id),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation,
            movement_bonus_applied: false,
            resolution: ChoiceResolution::ManaSourceSelect {
                payments,
                effect,
                basic: mode == EffectMode::Basic,
                target_color: None,
            },
        }));
        return CardPlayResult::PendingChoice;
    }

    resolve_paid_card_with_continuation(
        state,
        player_idx,
        PaidCardCast {
            card_id: spell_id,
            mode,
            effect,
            payment: payments.first(),
            target_color: None,
        },
        continuation,
        undo,
    )
}

fn validated_spell_cast(
    state: &GameState,
    player_idx: usize,
    entry: &MagicTalentSpellEntry,
) -> Option<ValidatedSpellCast> {
    let offer_has_spell = state
        .offers
        .spells
        .get(entry.offer_index)
        .is_some_and(|id| *id == entry.spell_id)
        || state.offers.spells.contains(&entry.spell_id);
    if !offer_has_spell {
        return None;
    }
    let spell_def = mk_data::cards::get_spell_card(entry.spell_id.as_str())?;
    if !is_offer_spell_castable(state, player_idx, &spell_def, entry.mode) {
        return None;
    }
    let cost = card_payment::cost(&spell_def, entry.mode, None)?;
    let payments: Vec<_> =
        card_payment::payments_for_card(state, player_idx, &spell_def, entry.mode, cost).collect();
    if payments.is_empty() {
        return None;
    }
    Some(ValidatedSpellCast {
        spell_id: entry.spell_id.clone(),
        spell_def,
        mode: entry.mode,
        payments,
    })
}

pub(super) fn apply_magic_talent_basic(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let eligible_discards = eligible_discard_hand_indices(state, player_idx, None);
    match eligible_discards.len() {
        0 => ResolveResult::Skipped,
        1 => {
            let hand_index = eligible_discards[0];
            let card_colors = ColoredHandCardScope::AllColored
                .card_colors(&state.players[player_idx].hand[hand_index]);
            if card_colors.is_empty() {
                return ResolveResult::Skipped;
            }
            let spell_entries = eligible_offer_spells_for_colors(state, player_idx, &card_colors);
            if spell_entries.is_empty() {
                return ResolveResult::Skipped;
            }
            discard_hand_card(state, player_idx, hand_index);
            resolve_spell_entries_from_queue(state, player_idx, spell_entries, undo)
        }
        _ => ResolveResult::NeedsChoiceWith(
            vec![CardEffect::Noop; eligible_discards.len()],
            ChoiceResolution::MagicTalentDiscardSelect {
                eligible_hand_indices: eligible_discards,
            },
        ),
    }
}

fn resolve_spell_entries_from_queue(
    state: &mut GameState,
    player_idx: usize,
    spell_entries: Vec<MagicTalentSpellEntry>,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    resolve_eligible_noop_choice(
        spell_entries,
        |entry| {
            let Some(cast) = validated_spell_cast(state, player_idx, &entry) else {
                return ResolveResult::Skipped;
            };
            match cast_offer_spell(state, player_idx, cast, Vec::new(), undo.as_deref_mut()) {
                CardPlayResult::Complete => ResolveResult::Applied,
                CardPlayResult::PendingChoice => ResolveResult::PendingSet,
            }
        },
        |spell_entries| ChoiceResolution::MagicTalentSpellSelect { spell_entries },
    )
}

pub(super) fn apply_magic_talent_powered(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let gain_entries: Vec<(usize, CardId, BasicManaColor)> =
        colored_card_offer_entries(&state.offers.spells, mk_data::cards::get_spell_color)
            .into_iter()
            .filter(|(_, _, spell_color)| {
                mana::can_afford_for_current_mode(
                    state,
                    player_idx,
                    ManaColor::from(*spell_color),
                )
            })
            .collect();

    resolve_eligible_noop_choice(
        gain_entries,
        |(offer_idx, spell_id, mana_color)| {
            let Some(payment) =
                mana::select_mana_payment(state, player_idx, ManaColor::from(mana_color))
            else {
                return ResolveResult::Skipped;
            };
            match gain_spell_with_payment(
                state,
                player_idx,
                offer_idx,
                spell_id,
                payment,
                mana_color,
                undo.as_deref_mut(),
            ) {
                Some(consumed_color) => ResolveResult::AppliedWithManaSpent(consumed_color),
                None => ResolveResult::Applied,
            }
        },
        |gain_entries| ChoiceResolution::MagicTalentGainSelect { gain_entries },
    )
}

pub(super) fn is_basic_resolvable(
    state: &GameState,
    player_idx: usize,
    excluded_hand_index: Option<usize>,
) -> bool {
    !eligible_discard_hand_indices(state, player_idx, excluded_hand_index).is_empty()
}

pub(super) fn is_powered_resolvable(state: &GameState, player_idx: usize) -> bool {
    colored_card_offer_entries(&state.offers.spells, mk_data::cards::get_spell_color)
        .iter()
        .any(|(_, _, color)| mana::can_afford_basic_mana(state, player_idx, *color))
}

/// Whether Magic Talent powered can spend the player's `Immediate` mana token on an offered spell.
pub(super) fn can_powered_consume_immediate_mana(state: &GameState, player_idx: usize) -> bool {
    colored_card_offer_entries(&state.offers.spells, mk_data::cards::get_spell_color)
        .iter()
        .any(|(_, _, color)| {
            mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::from(*color))
        })
}

/// Whether Magic Talent powered can still afford a spell-matching second mana
/// after spending `payment` to power Magic Talent itself.
pub(crate) fn is_powered_resolvable_after_payment(
    state: &GameState,
    player_idx: usize,
    payment: &CardManaPayment,
) -> bool {
    colored_card_offer_entries(&state.offers.spells, mk_data::cards::get_spell_color)
        .iter()
        .any(|(_, _, color)| {
            super::conditions::can_afford_mana_cost_after_payment(
                state,
                player_idx,
                ManaColor::from(*color),
                payment,
            )
        })
}

/// Resolve a pending Magic Talent choice (discard selection, offer spell
/// selection, or powered spell gain selection).
pub(super) fn resolve_choice(
    state: &mut GameState,
    player_idx: usize,
    choice_index: usize,
    choice: PendingChoice,
    mut undo: Option<&mut UndoStack>,
) -> Result<(), ResolveChoiceError> {
    let source_card_id = choice.card_id.clone();
    match &choice.resolution {
        ChoiceResolution::MagicTalentDiscardSelect {
            eligible_hand_indices,
        } => {
            let Some(&hand_index) = eligible_hand_indices.get(choice_index) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            let card_colors = state.players[player_idx]
                .hand
                .get(hand_index)
                .map(|card_id| ColoredHandCardScope::AllColored.card_colors(card_id))
                .unwrap_or_default();
            if card_colors.is_empty() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Magic Talent discard target is no longer a colored card".into(),
                ));
            }
            let spell_entries = eligible_offer_spells_for_colors(state, player_idx, &card_colors);
            if spell_entries.is_empty() {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "No castable spell matches the discarded card color".into(),
                ));
            }

            // Transaction validated: mutate hand/discard and proceed to spell selection/cast.
            discard_hand_card(state, player_idx, hand_index);
            if spell_entries.len() == 1 {
                let entry = spell_entries.into_iter().next().expect("checked len == 1");
                let Some(cast) = validated_spell_cast(state, player_idx, &entry) else {
                    // Unreachable right after `eligible_offer_spells_for_color`, but resume safely.
                    super::continuation::run_continuation(
                        state,
                        player_idx,
                        choice.continuation,
                        super::continuation::PendingChoiceAttribution::optional_card(
                            source_card_id,
                        ),
                        undo,
                    );
                    return Ok(());
                };
                cast_offer_spell(state, player_idx, cast, choice.continuation, undo);
                return Ok(());
            }

            let options = vec![CardEffect::Noop; spell_entries.len()];
            state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
                card_id: source_card_id,
                skill_id: None,
                unit_instance_id: None,
                options,
                continuation: choice.continuation,
                movement_bonus_applied: false,
                resolution: ChoiceResolution::MagicTalentSpellSelect { spell_entries },
            }));
            Ok(())
        }
        ChoiceResolution::MagicTalentSpellSelect { spell_entries } => {
            let Some(entry) = spell_entries.get(choice_index).cloned() else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            let Some(cast) = validated_spell_cast(state, player_idx, &entry) else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Magic Talent spell is no longer castable or payable".into(),
                ));
            };
            cast_offer_spell(state, player_idx, cast, choice.continuation, undo);
            Ok(())
        }
        ChoiceResolution::MagicTalentGainSelect { gain_entries } => {
            let Some((offer_index, spell_id, mana_color)) = gain_entries.get(choice_index).cloned()
            else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InvalidChoiceIndex);
            };
            let offer_matches = state
                .offers
                .spells
                .get(offer_index)
                .is_some_and(|id| *id == spell_id);
            let payment = offer_matches
                .then(|| mana::select_mana_payment(state, player_idx, ManaColor::from(mana_color)))
                .flatten();
            let Some(payment) = payment else {
                state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
                return Err(ResolveChoiceError::InternalError(
                    "Magic Talent gain offer or mana payment is no longer available".into(),
                ));
            };

            if let Some(consumed_color) = gain_spell_with_payment(
                state,
                player_idx,
                offer_index,
                spell_id,
                payment,
                mana_color,
                undo.as_deref_mut(),
            ) {
                crate::card_play::check_mana_enhancement_trigger(
                    state,
                    player_idx,
                    consumed_color,
                );
            }
            super::continuation::run_continuation(
                state,
                player_idx,
                choice.continuation,
                super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
                undo,
            );
            Ok(())
        }
        _ => {
            state.players[player_idx].pending.active = Some(ActivePending::Choice(choice));
            Err(ResolveChoiceError::InternalError(
                "unexpected Magic Talent choice".into(),
            ))
        }
    }
}

fn gain_spell_with_payment(
    state: &mut GameState,
    player_idx: usize,
    offer_index: usize,
    spell_id: CardId,
    payment: ManaPaymentSource,
    mana_color: BasicManaColor,
    undo: Option<&mut UndoStack>,
) -> Option<ManaColor> {
    let Ok(consumed) = mana::consume_mana_payment_plan_for_costs(
        state,
        player_idx,
        &[payment],
        &[ManaColor::from(mana_color)],
    ) else {
        return None;
    };
    if offer_index < state.offers.spells.len() {
        state.offers.spells.remove(offer_index);
        if replenish_spell_offer(state) {
            if let Some(stack) = undo {
                stack.set_checkpoint();
            }
        }
    }
    state.players[player_idx].discard.push(spell_id);
    consumed.into_iter().next()
}
