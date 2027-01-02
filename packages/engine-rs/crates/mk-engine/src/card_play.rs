//! Card play commands — PLAY_CARD (basic/powered) and PLAY_CARD_SIDEWAYS.
//!
//! Matches TS `playCardCommand.ts` and `playCardSidewaysCommand.ts`.

use mk_data::cards::{get_card, PoweredBy, CARD_BANNER_OF_COMMAND, CARD_WOUND};
#[cfg(test)]
use mk_data::skills::SKILL_ARYTHEA_POWER_OF_PAIN;
use mk_data::skills::SKILL_KRANG_MANA_ENHANCEMENT;
use mk_types::legal_action::ManaSourceInfo;
use mk_types::enums::*;
use mk_types::modifier::{
    ModifierEffect, ModifierSource, RuleOverride,
    SidewaysCondition,
};
use mk_types::effect::CardEffect;
use mk_types::ids::{CardId, PlayerId};
use mk_types::pending::{
    ActivePending, CardManaPayment, ChoiceResolution, ContinuationEntry, EffectMode, PendingChoice,
};
use mk_types::state::*;

use crate::card_payment::{self, CardManaCost};
use crate::effect_queue::{continuation, QueuedEffect};
use crate::undo::UndoStack;

// =============================================================================
// Error types
// =============================================================================

/// Errors from card play validation/execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardPlayError {
    CardNotInHand,
    InvalidHandIndex,
    CardNotFound,
    NoBasicEffect,
    NotPowerable,
    ManaSourceRequired,
    InvalidManaSource,
    NotInCombat,
    SidewaysNotAllowed,
}

// =============================================================================
// Card play result
// =============================================================================

/// Result of playing a card.
#[derive(Debug)]
pub enum CardPlayResult {
    /// Effect resolved completely (no pending choice).
    Complete,
    /// Effect paused — player.pending.active is now set with a choice.
    /// Caller should check state.players[idx].pending.has_active().
    PendingChoice,
}

// =============================================================================
// Play card (basic or powered)
// =============================================================================

/// Play a card from hand (basic or powered).
/// For pipeline dynamic-checkpoint integration, use [`play_card_with_undo`].
pub fn play_card(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    powered: bool,
    override_mana_color: Option<BasicManaColor>,
) -> Result<CardPlayResult, CardPlayError> {
    play_card_with_undo(state, player_idx, hand_index, powered, override_mana_color, None)
}

pub(crate) fn play_card_with_undo(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    powered: bool,
    override_mana_color: Option<BasicManaColor>,
    undo: Option<&mut UndoStack>,
) -> Result<CardPlayResult, CardPlayError> {
    let player = &state.players[player_idx];

    // Validate hand index
    if hand_index >= player.hand.len() {
        return Err(CardPlayError::InvalidHandIndex);
    }

    let card_id = player.hand[hand_index].clone();

    // Look up card definition
    let card_def = get_card(card_id.as_str()).ok_or(CardPlayError::CardNotFound)?;

    let mode = if powered { EffectMode::Powered } else { EffectMode::Basic };
    if mode == EffectMode::Basic
        && matches!(card_payment::card_mode_effect(&card_def, mode), CardEffect::Noop)
    {
        return Err(CardPlayError::NoBasicEffect);
    }
    if powered
        && card_id.as_str() == mk_data::cards::CARD_SPACE_BENDING
        && crate::cooperative_assault::is_time_bending_blocked(state, player_idx)
    {
        return Err(CardPlayError::NotPowerable);
    }
    let cost = card_payment::cost(&card_def, mode, override_mana_color)
        .ok_or(CardPlayError::NotPowerable)?;
    let payments = match cost {
        CardManaCost::Free => Vec::new(),
        cost => {
            let payments: Vec<_> = card_payment::payments_for_card_from_hand(
                state,
                player_idx,
                &card_def,
                mode,
                cost,
                Some(hand_index),
            )
            .collect();
            if payments.is_empty() {
                return Err(CardPlayError::ManaSourceRequired);
            }
            payments
        }
    };
    let effect = card_payment::card_mode_effect(&card_def, mode).clone();

    let is_mysterious_box = matches!(effect, CardEffect::MysteriousBox);

    let player = &mut state.players[player_idx];
    player.flags.remove(PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
    player.hand.remove(hand_index);
    player.play_area.push(card_id.clone());
    // WHY: Defer card-play accounting for Mysterious Box until `ChoiceResolution::MysteriousBoxUse`
    // so `apply_mysterious_box` snapshots the true pre-play flag and returning the Box unused
    // does not satisfy Rulebook §5a / UE FAQ S4's one-card minimum turn requirement.
    if !is_mysterious_box {
        player.flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        player.cards_played_this_turn = player.cards_played_this_turn.saturating_add(1);
    }

    let target_color = match (mode, card_def.powered_by) {
        (EffectMode::Powered, PoweredBy::AnyBasic | PoweredBy::Either(..)) => override_mana_color,
        _ => None,
    };

    if payments.len() > 1 {
        let options = vec![CardEffect::Noop; payments.len()];
        player.pending.active = Some(ActivePending::Choice(PendingChoice {
            card_id: Some(card_id),
            skill_id: None,
            unit_instance_id: None,
            options,
            continuation: vec![],
            movement_bonus_applied: false,
            resolution: ChoiceResolution::ManaSourceSelect {
                payments,
                effect,
                basic: !powered,
                target_color,
            },
        }));
        return Ok(CardPlayResult::PendingChoice);
    }

    Ok(resolve_paid_card_with_continuation(
        state,
        player_idx,
        PaidCardCast {
            card_id,
            mode,
            effect,
            payment: payments.first(),
            target_color,
        },
        Vec::new(),
        undo,
    ))
}

/// Descriptor for resolving a paid card play (from hand or via Magic Talent).
pub(crate) struct PaidCardCast<'a> {
    pub card_id: CardId,
    pub mode: EffectMode,
    pub effect: CardEffect,
    pub payment: Option<&'a CardManaPayment>,
    /// Target basic color selected for `PoweredBy::AnyBasic` / `PoweredBy::Either`
    /// cards so Gold-as-wild payments trigger the substituted color's `ManaCurse`.
    pub target_color: Option<BasicManaColor>,
}

/// Finish a cast after a complete payment has been validated, preserving any
/// outer continuation entries behind the cast card's effect.
pub(crate) fn resolve_paid_card_with_continuation(
    state: &mut GameState,
    player_idx: usize,
    cast: PaidCardCast<'_>,
    continuation: Vec<ContinuationEntry>,
    mut undo: Option<&mut UndoStack>,
) -> CardPlayResult {
    let PaidCardCast {
        card_id,
        mode,
        effect,
        payment,
        target_color,
    } = cast;
    let definition = (payment.is_some() || mode == EffectMode::Powered)
        .then(|| get_card(card_id.as_str()))
        .flatten();
    if let Some(payment) = payment {
        let effective_target_color = target_color.or_else(|| {
            definition.as_ref().and_then(|card| match card.powered_by {
                PoweredBy::Single(color) => Some(color),
                _ => None,
            })
        });
        card_payment::spend(
            state,
            player_idx,
            payment,
            effective_target_color,
            undo.as_deref_mut(),
        );
    }

    let effect = crate::skills::skills_complex::consume_shapeshift_for_card(
        state,
        player_idx,
        card_id.as_str(),
        effect,
    );
    let overload_color = payment.and_then(|p| {
        crate::skills::skills_interactive::find_matching_mana_overload_color(
            state, player_idx, p,
        )
    });
    let inner_continuation = if let Some(marked_color) = overload_color {
        if state.players[player_idx].pending.mana_overload.is_none() {
            state.players[player_idx].pending.mana_overload =
                Some(mk_types::pending::PendingManaOverload {
                    marked_color,
                    source_card_id: Some(card_id.clone()),
                    targets: Vec::new(),
                    outer_continuation: continuation,
                });
            Vec::new()
        } else {
            continuation
        }
    } else {
        continuation
    };
    let (outcome, nested_mana_spent) = continuation::run_effect_deferring_mana_enhancement(
        state,
        player_idx,
        QueuedEffect {
            effect,
            source_card_id: Some(card_id.clone()),
        },
        inner_continuation,
        continuation::PendingChoiceAttribution::card(card_id.clone()),
        undo,
    );

    if mode == EffectMode::Powered
        && definition.is_some_and(|card| card.destroy_on_powered)
    {
        let player = &mut state.players[player_idx];
        if let Some(pos) = player.play_area.iter().position(|played| *played == card_id) {
            let removed = player.play_area.remove(pos);
            player.removed_cards.push(removed);
        }
    }

    if let Some(payment) = payment {
        let colored = payment.colored_source().color();
        check_mana_enhancement_trigger(state, player_idx, colored);
    }
    for nested_color in nested_mana_spent {
        check_mana_enhancement_trigger(state, player_idx, nested_color);
    }

    if mode == EffectMode::Basic
        && card_id.as_str() == CARD_BANNER_OF_COMMAND
        && matches!(outcome, continuation::ContinuationOutcome::Complete)
        && state.players[player_idx].pending.active.is_none()
        && crate::action_pipeline::maybe_offer_banner_of_command_assignment(
            state,
            player_idx,
            Vec::new(),
            None,
            None,
        )
    {
        return CardPlayResult::PendingChoice;
    }

    match outcome {
        continuation::ContinuationOutcome::Complete => CardPlayResult::Complete,
        continuation::ContinuationOutcome::ChoiceInstalled
        | continuation::ContinuationOutcome::CustomPending => CardPlayResult::PendingChoice,
    }
}

/// Consume a specific mana source identified by `ManaSourceInfo`.
pub(crate) fn consume_specific_mana_source_with(
    state: &mut GameState,
    player_idx: usize,
    source: &ManaSourceInfo,
    token_matches: impl Fn(&ManaToken) -> bool,
) -> ManaColor {
    match source.source_type {
        ManaSourceType::Token => {
            let player = &mut state.players[player_idx];
            if let Some(idx) = crate::mana::find_preferred_token_index(
                &player.pure_mana,
                source.color,
                |_, token| token_matches(token),
            ) {
                player.pure_mana.remove(idx);
            }
            source.color
        }
        ManaSourceType::Crystal => {
            if let Some(basic) = to_basic_mana_color(source.color) {
                let player = &mut state.players[player_idx];
                let crystal = match basic {
                    BasicManaColor::Red => &mut player.crystals.red,
                    BasicManaColor::Blue => &mut player.crystals.blue,
                    BasicManaColor::Green => &mut player.crystals.green,
                    BasicManaColor::White => &mut player.crystals.white,
                };
                if *crystal > 0 {
                    *crystal -= 1;
                    match basic {
                        BasicManaColor::Red => player.spent_crystals_this_turn.red += 1,
                        BasicManaColor::Blue => player.spent_crystals_this_turn.blue += 1,
                        BasicManaColor::Green => player.spent_crystals_this_turn.green += 1,
                        BasicManaColor::White => player.spent_crystals_this_turn.white += 1,
                    }
                }
            }
            source.color
        }
        ManaSourceType::Die => {
            if let Some(die_id) = &source.die_id {
                crate::mana::spend_source_die(state, player_idx, die_id);
            }
            source.color
        }
    }
}

// =============================================================================
// Sideways value resolution
// =============================================================================

/// Check if a die should be treated as available despite being "depleted" by time of day,
/// because an AllowGoldAtNight or AllowBlackAtDay rule override is active.
pub(crate) fn is_die_available_with_overrides(
    die: &SourceDie,
    state: &GameState,
    player_idx: usize,
) -> bool {
    if !die.is_depleted {
        return true;
    }
    match die.color {
        ManaColor::Gold => is_rule_active(state, player_idx, RuleOverride::AllowGoldAtNight),
        ManaColor::Black => is_rule_active(state, player_idx, RuleOverride::AllowBlackAtDay),
        _ => false,
    }
}

pub use crate::modifiers::is_rule_active;

struct SidewaysSelection {
    value: u32,
    winning_modifier_id: Option<mk_types::ids::ModifierId>,
    winning_group: Option<u32>,
    winning_source: Option<ModifierSource>,
}

/// Whether `player` is currently in an interaction (site interaction or Peaceful Moment
/// influence accumulation window) and not resting/rested.
pub(crate) fn is_player_interacting(player: &PlayerState) -> bool {
    (player.flags.contains(PlayerFlags::IS_INTERACTING)
        && !player.flags.contains(PlayerFlags::IS_RESTING)
        && !player.flags.contains(PlayerFlags::HAS_RESTED_THIS_TURN))
        || player.flags.contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING)
}

fn resolve_effective_sideways_value(
    state: &GameState,
    player_idx: usize,
    is_wound: bool,
    card_type: DeedCardType,
    card_powered_by: mk_data::cards::PoweredBy,
) -> SidewaysSelection {
    let base_value: u32 = if is_wound { 0 } else { 1 };
    let player = &state.players[player_idx];
    let player_id = &player.id;
    let used_mana = player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE);
    let is_interacting = is_player_interacting(player);
    let mut best = SidewaysSelection {
        value: base_value,
        winning_modifier_id: None,
        winning_group: None,
        winning_source: None,
    };
    let mut best_group_size = usize::MAX;

    for m in crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    ) {
        if let ModifierEffect::SidewaysValue {
            new_value,
            for_wounds,
            condition,
            mana_color,
            ref for_card_types,
            activation_group,
        } = m.effect
        {
            if is_wound && !for_wounds {
                continue;
            }
            if !is_wound && for_wounds {
                continue;
            }
            if !for_card_types.is_empty() && !for_card_types.contains(&card_type) {
                continue;
            }
            match condition {
                Some(SidewaysCondition::NoManaUsed) if used_mana => continue,
                Some(SidewaysCondition::WithManaMatchingColor)
                    if !mana_color.is_some_and(|mc| card_powered_by.matches_color(mc)) =>
                {
                    continue;
                }
                Some(SidewaysCondition::NotInteracting) if is_interacting => continue,
                _ => {}
            }
            // On equal winning value (e.g. Circlet Universal Power Black [3] vs Red [3, 4(Red)]),
            // prefer the smaller/less-specialized group so higher-potential activations remain intact.
            let group_size = match activation_group {
                Some(group) => crate::modifiers::modifiers_for(
                    &state.active_modifiers,
                    crate::modifiers::ModifierTarget::Player(player_id),
                )
                .filter(|other| {
                    matches!(
                        other.effect,
                        ModifierEffect::SidewaysValue {
                            activation_group: Some(g),
                            ..
                        } if g == group
                    )
                })
                .count(),
                None => 1,
            };
            if new_value > best.value
                || (best.winning_modifier_id.is_some()
                    && new_value == best.value
                    && group_size < best_group_size)
            {
                best = SidewaysSelection {
                    value: new_value,
                    winning_modifier_id: Some(m.id.clone()),
                    winning_group: activation_group,
                    winning_source: Some(m.source.clone()),
                };
                best_group_size = group_size;
            }
        }
    }
    best
}

/// Compute the effective sideways value for a card using its full `PoweredBy` definition.
///
/// Preferred over [`get_effective_sideways_value`] so dual-color cards (`PoweredBy::Either`)
/// match `SidewaysCondition::WithManaMatchingColor` for either printed color.
pub fn get_effective_sideways_value_for_powered_by(
    state: &GameState,
    player_idx: usize,
    is_wound: bool,
    card_type: DeedCardType,
    card_powered_by: mk_data::cards::PoweredBy,
) -> u32 {
    resolve_effective_sideways_value(state, player_idx, is_wound, card_type, card_powered_by).value
}

/// Compute the effective sideways value for a card, considering active modifiers.
///
/// Base value: 0 for wounds, `card_def.sideways_value` for others.
/// Modifiers can increase the value via `ModifierEffect::SidewaysValue`.
pub fn get_effective_sideways_value(
    state: &GameState,
    player_idx: usize,
    is_wound: bool,
    card_type: DeedCardType,
    card_powered_by: Option<BasicManaColor>,
) -> u32 {
    let powered_by = card_powered_by.map_or(
        mk_data::cards::PoweredBy::None,
        mk_data::cards::PoweredBy::Single,
    );
    get_effective_sideways_value_for_powered_by(state, player_idx, is_wound, card_type, powered_by)
}

// =============================================================================
// Play card sideways
// =============================================================================

/// Play a card sideways from hand for 1 move/influence/attack/block.
///
/// Steps:
/// 1. Validate card is in hand at the given index
/// 2. Move card from hand to play area
/// 3. Apply sideways resource (move/influence/attack/block points)
pub fn play_card_sideways(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    sideways_as: SidewaysAs,
) -> Result<(), CardPlayError> {
    play_card_sideways_with_value(state, player_idx, hand_index, sideways_as).map(|_| ())
}

/// Play a card sideways and return the total resource value granted (including one-shot bonuses).
pub(crate) fn play_card_sideways_with_value(
    state: &mut GameState,
    player_idx: usize,
    hand_index: usize,
    sideways_as: SidewaysAs,
) -> Result<u32, CardPlayError> {
    let player = &state.players[player_idx];

    // Validate hand index
    if hand_index >= player.hand.len() {
        return Err(CardPlayError::InvalidHandIndex);
    }
    if !crate::pvp::is_pvp_sideways_allowed(state, sideways_as) {
        return Err(CardPlayError::SidewaysNotAllowed);
    }

    let card_id = player.hand[hand_index].clone();

    // Look up card definition for sideways value
    let card_def = get_card(card_id.as_str()).ok_or(CardPlayError::CardNotFound)?;
    let is_wound = card_id.as_str() == CARD_WOUND;
    let selection = resolve_effective_sideways_value(
        state,
        player_idx,
        is_wound,
        card_def.card_type,
        card_def.powered_by,
    );
    let value = selection.value;

    // Move card from hand to play area
    let player = &mut state.players[player_idx];
    player.flags.remove(PlayerFlags::CARD_BOOST_COMBO_ACTIVE);
    player.hand.remove(hand_index);
    player.play_area.push(card_id);
    player
        .flags
        .insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
    player.cards_played_this_turn = player.cards_played_this_turn.saturating_add(1);

    // Consume bonus modifiers for sideways plays (Ambush/Deadly Aim, Path Finding, etc.)
    let bonus = consume_sideways_bonus(state, player_idx, sideways_as);
    let total_value = value + bonus;

    // Apply sideways effect
    apply_sideways_effect(state, player_idx, sideways_as, total_value);

    // Consume only the winning sideways-skill activation (e.g. Power of Pain, Ritual of Pain,
    // I Don't Give a Damn, Who Needs Magic, Universal Power, Wolf's Howl), leaving any
    // non-SidewaysValue turn rules (such as SourceBlocked) and other activations intact.
    consume_winning_sideways_activation(state, player_idx, is_wound, selection);

    Ok(total_value)
}

fn consume_winning_sideways_activation(
    state: &mut GameState,
    player_idx: usize,
    is_wound: bool,
    selection: SidewaysSelection,
) {
    let Some(winning_id) = selection.winning_modifier_id else {
        return;
    };
    let player_id = state.players[player_idx].id.clone();
    let mut removed_wound_rule = !is_wound;
    state.active_modifiers.retain(|m| {
        if !crate::modifiers::modifier_applies_to_player(m, &player_id) {
            return true;
        }
        match &m.effect {
            ModifierEffect::SidewaysValue {
                activation_group, ..
            } => {
                if let Some(group) = selection.winning_group {
                    *activation_group != Some(group)
                } else {
                    m.id != winning_id
                }
            }
            ModifierEffect::RuleOverride {
                rule: RuleOverride::WoundsPlayableSideways,
            } if !removed_wound_rule && selection.winning_source.as_ref() == Some(&m.source) => {
                removed_wound_rule = true;
                false
            }
            _ => true,
        }
    });
}

/// Consume the first modifier applying to `player_id` whose effect yields a
/// positive bonus via `extract`, removing that modifier and returning the bonus.
fn consume_first_player_bonus<F>(
    state: &mut GameState,
    player_id: &PlayerId,
    extract: F,
) -> u32
where
    F: Fn(&ModifierEffect) -> Option<u32>,
{
    let mut found = None;
    for (idx, modifier) in state.active_modifiers.iter().enumerate() {
        if crate::modifiers::modifier_applies_to_player(modifier, player_id) {
            if let Some(bonus) = extract(&modifier.effect) {
                found = Some((idx, bonus));
                break;
            }
        }
    }
    let Some((idx, bonus)) = found else {
        return 0;
    };
    state.active_modifiers.remove(idx);
    bonus
}

/// Consume one matching `AttackBlockCardBonus` modifier for an Attack card
/// (normal, powered, or sideways) according to the current combat phase.
///
/// Uses `ranged_siege_attack_bonus` in `RangedSiege` (falling back to
/// `attack_bonus` when `None`, e.g., Ambush) and `attack_bonus` in `Attack`.
/// Modifiers whose phase-applicable bonus is `<= 0` are skipped without being
/// consumed.
pub(crate) fn consume_attack_card_bonus(state: &mut GameState, player_idx: usize) -> u32 {
    let pid = state.players[player_idx].id.clone();
    let combat_phase = crate::pvp::combat_phase_for_state(state);
    consume_first_player_bonus(state, &pid, |effect| {
        let ModifierEffect::AttackBlockCardBonus {
            attack_bonus,
            ranged_siege_attack_bonus,
            ..
        } = effect
        else {
            return None;
        };
        let bonus = match combat_phase {
            Some(CombatPhase::RangedSiege) => ranged_siege_attack_bonus.unwrap_or(*attack_bonus),
            Some(CombatPhase::Attack) => *attack_bonus,
            _ => 0,
        };
        (bonus > 0).then_some(bonus as u32)
    })
}

/// Sum all positive `MovementCardBonus` modifiers applying to `player_idx` for a
/// Move-providing card (normal, powered, choice, discard-for-bonus, or sideways).
///
/// Finite charges (`remaining: Some(n)` with `n > 0`) are decremented and removed
/// when reaching zero; unlimited turn modifiers (`remaining: None`) persist.
/// Modifiers with `amount <= 0` or `remaining: Some(0)` are left untouched.
pub(crate) fn consume_movement_card_bonus(state: &mut GameState, player_idx: usize) -> u32 {
    let pid = state.players[player_idx].id.clone();
    let mut total = 0u32;
    state.active_modifiers.retain_mut(|modifier| {
        if !crate::modifiers::modifier_applies_to_player(modifier, &pid) {
            return true;
        }
        let ModifierEffect::MovementCardBonus { amount, remaining } = &mut modifier.effect else {
            return true;
        };
        if *amount <= 0 {
            return true;
        }
        match remaining {
            None => {
                total = total.saturating_add(*amount as u32);
                true
            }
            Some(0) => true,
            Some(n) => {
                total = total.saturating_add(*amount as u32);
                if *n == 1 {
                    false
                } else {
                    *n -= 1;
                    true
                }
            }
        }
    });
    total
}

/// Consume bonus modifiers for sideways plays.
///
/// - `AttackBlockCardBonus` (from Ambush, Deadly Aim): consumed on sideways Attack or Block
/// - `MovementCardBonus` (from Tirelessness, Path Finding, etc.): applied on sideways Move
///
/// Returns the bonus amount to add to the sideways value.
fn consume_sideways_bonus(
    state: &mut GameState,
    player_idx: usize,
    sideways_as: SidewaysAs,
) -> u32 {
    let pid = state.players[player_idx].id.clone();

    match sideways_as {
        SidewaysAs::Attack => consume_attack_card_bonus(state, player_idx),
        SidewaysAs::Block => consume_first_player_bonus(state, &pid, |effect| {
            let ModifierEffect::AttackBlockCardBonus { block_bonus, .. } = effect else {
                return None;
            };
            (*block_bonus > 0).then_some(*block_bonus as u32)
        }),
        SidewaysAs::Move => consume_movement_card_bonus(state, player_idx),
        SidewaysAs::Influence => 0, // no bonus modifiers for influence
    }
}

/// Apply the sideways resource gain to the player.
fn apply_sideways_effect(
    state: &mut GameState,
    player_idx: usize,
    sideways_as: SidewaysAs,
    value: u32,
) {
    match sideways_as {
        SidewaysAs::Move => {
            state.players[player_idx].move_points += value;
        }
        SidewaysAs::Influence => {
            state.players[player_idx].influence_points += value;
        }
        SidewaysAs::Attack => {
            // Sideways attack: physical melee, but modifiers may transform it
            crate::combat::apply_attack_with_modifiers(
                state, player_idx, value, CombatType::Melee, Element::Physical,
            );
        }
        SidewaysAs::Block => {
            // Sideways block is always physical
            state.players[player_idx].combat_accumulator.block += value;
            state.players[player_idx].combat_accumulator.block_elements.physical += value;
        }
    }
}

// =============================================================================
// Mana trigger hooks
// =============================================================================

/// Convert a ManaColor to BasicManaColor (None for Gold/Black).
pub(crate) fn to_basic_mana_color(color: ManaColor) -> Option<BasicManaColor> {
    match color {
        ManaColor::Red => Some(BasicManaColor::Red),
        ManaColor::Blue => Some(BasicManaColor::Blue),
        ManaColor::Green => Some(BasicManaColor::Green),
        ManaColor::White => Some(BasicManaColor::White),
        _ => None,
    }
}

/// Check and trigger Mana Enhancement after a powered card play.
/// If Krang has the skill and spent basic mana, gain a crystal of that color.
pub(crate) fn check_mana_enhancement_trigger(
    state: &mut GameState,
    player_idx: usize,
    consumed_color: ManaColor,
) {
    use mk_types::ids::SkillId;

    // Must be basic color
    let basic_color = match to_basic_mana_color(consumed_color) {
        Some(c) => c,
        None => return,
    };
    let skill_id = SkillId::from(SKILL_KRANG_MANA_ENHANCEMENT);
    let player = &state.players[player_idx];
    // Must have the skill
    if !player.skills.iter().any(|s| s.as_str() == SKILL_KRANG_MANA_ENHANCEMENT) {
        return;
    }
    // Must not be used this round
    if player.skill_cooldowns.used_this_round.iter().any(|s| s.as_str() == SKILL_KRANG_MANA_ENHANCEMENT) {
        return;
    }
    // Must not be flipped
    if player.skill_flip_state.flipped_skills.iter().any(|s| s.as_str() == SKILL_KRANG_MANA_ENHANCEMENT) {
        return;
    }

    // Gain crystal of consumed color
    crate::effect_queue::gain_crystal_color(state, player_idx, basic_color);
    // Mark used this round
    state.players[player_idx].skill_cooldowns.used_this_round.push(skill_id.clone());
    // Flip and place in explicit interactive skill center
    crate::skills::skills_interactive::place_skill_in_center(
        state,
        player_idx,
        &skill_id,
        InteractiveSkillPayload::ManaEnhancement {
            marked_color: basic_color,
        },
    );
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::{
        CARD_AMBUSH, CARD_AMULET_OF_DARKNESS, CARD_AMULET_OF_THE_SUN, CARD_BURNING_SHIELD,
        CARD_CONCENTRATION, CARD_CRYSTALLIZE, CARD_FIREBALL, CARD_FROST_BRIDGE,
        CARD_GOLDYX_CRYSTAL_JOY, CARD_GOLDYX_WILL_FOCUS, CARD_ICE_SHIELD, CARD_IMPROVISATION,
        CARD_IN_NEED, CARD_KRANG_RUTHLESS_COERCION, CARD_MANA_DRAW, CARD_MARCH,
        CARD_MAXIMAL_EFFECT, CARD_MIST_FORM, CARD_MYSTERIOUS_BOX, CARD_PATH_FINDING,
        CARD_PEACEFUL_MOMENT, CARD_PROMISE, CARD_PURE_MAGIC, CARD_RAGE, CARD_REFRESHING_WALK,
        CARD_RESTORATION, CARD_RITUAL_ATTACK, CARD_RUBY_RING, CARD_STAMINA, CARD_STOUT_RESOLVE,
        CARD_SWIFTNESS, CARD_THREATEN, CARD_TRANQUILITY, CARD_WOLFHAWK_SWIFT_REFLEXES,
        CARD_WOLFHAWK_TIRELESSNESS, CARD_WOUND,
    };
    use mk_data::enemies::{
        ENEMY_CRYSTAL_SPRITES, ENEMY_HYDRA, ENEMY_ORC_STONETHROWERS, ENEMY_ORC_WAR_BEASTS,
        ENEMY_PROWLERS, ENEMY_SHADOW,
    };
    use mk_types::ids::CardId;

    /// Helper to create a game state with one player holding specific cards.
    /// Source dice are cleared so powered tests use only explicit tokens/crystals.
    fn setup_game(hand: Vec<&str>) -> GameState {
        use crate::setup::create_solo_game;

        let mut state = create_solo_game(42, Hero::Arythea);
        // Replace hand with specified cards
        state.players[0].hand = hand.into_iter().map(CardId::from).collect();
        // Clear source dice so tests control mana sources explicitly
        state.source.dice.clear();
        state
    }

    /// Give the player a mana token of the specified color.
    fn give_mana(state: &mut GameState, color: ManaColor) {
        state.players[0].pure_mana.push(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }

    fn give_strong_spell_mana(state: &mut GameState, color: ManaColor) {
        state.time_of_day = TimeOfDay::Night;
        give_mana(state, color);
        give_mana(state, ManaColor::Black);
    }

    #[test]
    fn crystal_joy_basic_play_schedules_reclaim_from_card_definition() {
        let mut state = setup_game(vec![CARD_GOLDYX_CRYSTAL_JOY]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();

        assert!(matches!(result, CardPlayResult::Complete));
        assert!(matches!(
            state.players[0].scheduled_card_effects.as_slice(),
            [mk_types::effect::ScheduledCardEffect {
                source_card_id,
                effect: mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim {
                    allow_wounds: false
                }
            }] if source_card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY
        ));
    }

    #[test]
    fn crystal_joy_powered_play_schedules_wound_eligible_reclaim_after_choice() {
        use crate::effect_queue::resolve_pending_choice;

        let mut state = setup_game(vec![CARD_GOLDYX_CRYSTAL_JOY]);
        give_mana(&mut state, ManaColor::Blue);
        let result = play_card(
            &mut state,
            0,
            0,
            true,
            Some(mk_types::enums::BasicManaColor::Blue),
        )
        .unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));
        assert!(state.players[0].scheduled_card_effects.is_empty());

        resolve_pending_choice(&mut state, 0, 0).unwrap();

        assert!(matches!(
            state.players[0].scheduled_card_effects.as_slice(),
            [mk_types::effect::ScheduledCardEffect {
                source_card_id,
                effect: mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim {
                    allow_wounds: true
                }
            }] if source_card_id.as_str() == CARD_GOLDYX_CRYSTAL_JOY
        ));
    }

    #[test]
    fn play_march_basic_gains_2_move() {
        let mut state = setup_game(vec![CARD_MARCH, CARD_RAGE]);
        assert_eq!(state.players[0].move_points, 0);

        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));

        assert_eq!(state.players[0].move_points, 2);
        assert_eq!(state.players[0].hand.len(), 1); // rage remains
        assert_eq!(state.players[0].play_area.len(), 1);
        assert_eq!(state.players[0].play_area[0].as_str(), CARD_MARCH);
    }

    #[test]
    fn play_march_powered_gains_4_move() {
        let mut state = setup_game(vec![CARD_MARCH]);
        give_mana(&mut state, ManaColor::Green); // march powered by green

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));

        assert_eq!(state.players[0].move_points, 4);
        assert!(state.players[0].pure_mana.is_empty()); // mana consumed
    }

    #[test]
    fn play_promise_basic_gains_2_influence() {
        let mut state = setup_game(vec![CARD_PROMISE]);

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
    }

    #[test]
    fn play_threaten_basic_gains_2_influence() {
        let mut state = setup_game(vec![CARD_THREATEN]);

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].influence_points, 2);
    }

    #[test]
    fn play_threaten_powered_gains_5_influence_minus_1_rep() {
        let mut state = setup_game(vec![CARD_THREATEN]);
        give_mana(&mut state, ManaColor::Red); // threaten powered by red

        play_card(&mut state, 0, 0, true, None).unwrap();
        assert_eq!(state.players[0].influence_points, 5);
        assert_eq!(state.players[0].reputation, -1);
    }

    #[test]
    fn play_rage_basic_returns_choice() {
        let mut state = setup_game(vec![CARD_RAGE]);
        // Rage basic is a choice (attack or block), but no combat
        // so attack isn't resolvable. Only block might be if in combat.
        // Actually: both attack and block require combat.
        // With no combat, neither is resolvable, so the choice may be skipped.

        // Without combat: GainAttack and GainBlock are only resolvable in combat.
        // The choice should skip (0 resolvable options).
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        // No combat = no options resolvable = skip
        assert!(matches!(result, CardPlayResult::Complete));
    }

    #[test]
    fn play_tranquility_basic_returns_choice() {
        let mut state = setup_game(vec![CARD_TRANQUILITY]);
        // Tranquility basic: choice of heal 1 or draw 1
        // Heal requires wounds in hand or wounded units (false here)
        // Draw requires cards in deck (true)
        // So 1 option resolvable → auto-resolve draw
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // Should have drawn 1 card
        assert_eq!(state.players[0].hand.len(), 1); // was 0 after play, drew 1
    }

    #[test]
    fn play_sideways_as_move() {
        let mut state = setup_game(vec![CARD_RAGE, CARD_MARCH]);
        assert_eq!(state.players[0].move_points, 0);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();

        assert_eq!(state.players[0].move_points, 1);
        assert_eq!(state.players[0].hand.len(), 1); // march remains
        assert_eq!(state.players[0].play_area[0].as_str(), CARD_RAGE);
    }

    #[test]
    fn play_sideways_as_influence() {
        let mut state = setup_game(vec![CARD_MARCH]);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Influence).unwrap();
        assert_eq!(state.players[0].influence_points, 1);
    }

    #[test]
    fn play_sideways_as_attack_adds_physical_melee() {
        let mut state = setup_game(vec![CARD_MARCH]);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Attack).unwrap();
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 1);
        assert_eq!(
            state.players[0]
                .combat_accumulator
                .attack
                .normal_elements
                .physical,
            1
        );
    }

    #[test]
    fn play_sideways_as_block_adds_physical() {
        let mut state = setup_game(vec![CARD_MARCH]);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Block).unwrap();
        assert_eq!(state.players[0].combat_accumulator.block, 1);
        assert_eq!(
            state.players[0].combat_accumulator.block_elements.physical,
            1
        );
    }

    #[test]
    fn invalid_hand_index_returns_error() {
        let mut state = setup_game(vec![CARD_MARCH]);

        let result = play_card(&mut state, 0, 5, false, None);
        assert_eq!(result.unwrap_err(), CardPlayError::InvalidHandIndex);
    }

    #[test]
    fn unknown_card_returns_error() {
        let mut state = setup_game(vec![]);
        state.players[0].hand.push(CardId::from("nonexistent_card"));

        let result = play_card(&mut state, 0, 0, false, None);
        assert_eq!(result.unwrap_err(), CardPlayError::CardNotFound);
    }

    #[test]
    fn card_moves_to_play_area() {
        let mut state = setup_game(vec![CARD_MARCH, CARD_STAMINA, CARD_RAGE]);

        play_card(&mut state, 0, 1, false, None).unwrap(); // play stamina (index 1)

        assert_eq!(state.players[0].hand.len(), 2);
        assert_eq!(state.players[0].hand[0].as_str(), CARD_MARCH);
        assert_eq!(state.players[0].hand[1].as_str(), CARD_RAGE);
        assert_eq!(state.players[0].play_area.len(), 1);
        assert_eq!(state.players[0].play_area[0].as_str(), CARD_STAMINA);
    }

    #[test]
    fn played_card_from_hand_flag_set() {
        let mut state = setup_game(vec![CARD_MARCH]);
        assert!(!state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));

        play_card(&mut state, 0, 0, false, None).unwrap();

        assert!(state.players[0]
            .flags
            .contains(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN));
    }

    #[test]
    fn multiple_cards_can_be_played() {
        let mut state = setup_game(vec![CARD_MARCH, CARD_STAMINA, CARD_PROMISE]);

        play_card(&mut state, 0, 0, false, None).unwrap(); // play march
        play_card(&mut state, 0, 0, false, None).unwrap(); // play stamina (now at index 0)
        play_card(&mut state, 0, 0, false, None).unwrap(); // play promise (now at index 0)

        assert_eq!(state.players[0].hand.len(), 0);
        assert_eq!(state.players[0].play_area.len(), 3);
        assert_eq!(state.players[0].move_points, 4); // march(2) + stamina(2)
        assert_eq!(state.players[0].influence_points, 2); // promise(2)
    }

    #[test]
    fn concentration_basic_sets_pending_choice() {
        let mut state = setup_game(vec![CARD_CONCENTRATION]);

        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        // Concentration basic: choice of blue/white/red mana
        // All 3 options are always resolvable (GainMana is always OK)
        // So it should set pending choice with 3 options
        assert!(matches!(result, CardPlayResult::PendingChoice));
        assert!(state.players[0].pending.has_active());
        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            assert_eq!(choice.options.len(), 3);
        } else {
            panic!("Expected ActivePending::Choice");
        }
    }

    #[test]
    fn krang_ruthless_coercion_powered_compound() {
        let def = mk_data::cards::get_card(CARD_KRANG_RUTHLESS_COERCION).unwrap();
        assert_eq!(def.powered_categories, &[mk_data::cards::CardCategory::Influence]);

        let mut state = setup_game(vec![CARD_KRANG_RUTHLESS_COERCION]);
        give_mana(&mut state, ManaColor::Red); // krang_ruthless_coercion powered by red

        play_card(&mut state, 0, 0, true, None).unwrap();
        assert_eq!(state.players[0].influence_points, 6);
        assert_eq!(state.players[0].reputation, -1);
    }

    #[test]
    fn sideways_wound_has_zero_value() {
        let mut state = setup_game(vec![CARD_WOUND]);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        assert_eq!(state.players[0].move_points, 0); // wound sideways value = 0
    }

    // ---- P0 starting-deck card integration tests ----

    #[test]
    fn concentration_resolve_choice_gains_mana() {
        use crate::effect_queue::resolve_pending_choice;

        let mut state = setup_game(vec![CARD_CONCENTRATION]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));

        // Resolve: pick blue mana (index 0)
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(
            state.players[0].pure_mana[0].color,
            mk_types::enums::ManaColor::Blue
        );
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn concentration_powered_card_boost_no_targets_skips() {
        // Only "concentration" in hand — after playing it, hand is empty → boost skips
        let mut state = setup_game(vec![CARD_CONCENTRATION]);
        give_mana(&mut state, ManaColor::Green); // concentration powered by green
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert!(state.players[0].pure_mana.is_empty()); // mana consumed
    }

    #[test]
    fn concentration_powered_card_boost_with_target() {
        // "concentration" + "march" in hand — plays concentration powered,
        // CardBoost auto-selects march (only eligible), resolves march powered +2
        let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_MARCH]);
        give_mana(&mut state, ManaColor::Green);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // march powered_effect = GainMove{4}, boosted by 2 → GainMove{6}
        assert_eq!(state.players[0].move_points, 6);
        // Both cards in play area
        assert_eq!(state.players[0].play_area.len(), 2);
        assert!(state.players[0].hand.is_empty());
    }

    #[test]
    fn concentration_powered_card_boost_chains_to_pending_choice_in_combat() {
        use crate::effect_queue::resolve_pending_choice;
        use mk_types::effect::CardEffect;

        let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_WOLFHAWK_SWIFT_REFLEXES]);
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            ..CombatState::default()
        }));
        give_mana(&mut state, ManaColor::Green); // concentration powered by green

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));
        assert_eq!(state.players[0].play_area.len(), 2);
        assert!(state.players[0].hand.is_empty());

        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            assert_eq!(choice.options.len(), 2);
            let mut saw_attack = false;
            let mut saw_reduce_attack = false;
            for opt in &choice.options {
                match opt {
                    CardEffect::GainAttack {
                        amount,
                        combat_type,
                        ..
                    } => {
                        saw_attack = true;
                        assert_eq!(*combat_type, CombatType::Ranged);
                        assert_eq!(*amount, 5); // Swift Reflexes powered 3 + Concentration bonus 2
                    }
                    CardEffect::SelectCombatEnemy { template } => {
                        saw_reduce_attack = true;
                        assert_eq!(template.attack_change, -2); // unboosted by Concentration
                        assert_eq!(template.attack_minimum, 0);
                        assert!(template.single_attack_only);
                    }
                    other => panic!("Unexpected boosted swift reflexes option: {:?}", other),
                }
            }
            assert!(saw_attack && saw_reduce_attack);
        } else {
            panic!("Expected pending choice from boosted Swift Reflexes in combat");
        }

        // Resolve attack option and verify boosted value is applied.
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
        assert!(!state.players[0].pending.has_active());
    }

    #[test]
    fn swift_reflexes_basic_and_powered_outside_combat_grant_move() {
        let mut basic_state = setup_game(vec![CARD_WOLFHAWK_SWIFT_REFLEXES]);
        let basic_result = play_card(&mut basic_state, 0, 0, false, None).unwrap();
        assert!(matches!(basic_result, CardPlayResult::Complete));
        assert_eq!(basic_state.players[0].move_points, 2);
        assert!(!basic_state.players[0].pending.has_active());

        let mut powered_state = setup_game(vec![CARD_WOLFHAWK_SWIFT_REFLEXES]);
        give_mana(&mut powered_state, ManaColor::White);
        let powered_result = play_card(&mut powered_state, 0, 0, true, None).unwrap();
        assert!(matches!(powered_result, CardPlayResult::Complete));
        assert_eq!(powered_state.players[0].move_points, 4);
        assert!(!powered_state.players[0].pending.has_active());
    }

    fn make_test_combat_enemy(instance_id: &str, enemy_id: &str) -> CombatEnemy {
        CombatEnemy {
            instance_id: mk_types::ids::CombatInstanceId::from(instance_id),
            enemy_id: EnemyId::from(enemy_id),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: true,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![],
            attacks_damage_assigned: vec![],
            attacks_cancelled: vec![],
            origin: mk_types::state::CombatEnemyOrigin::default(),
        }
    }

    fn hydra_attack_damages(state: &GameState, instance_id: &str) -> [u32; 3] {
        let combat = state.combat.as_deref().unwrap();
        let enemy = combat
            .enemies
            .iter()
            .find(|e| e.instance_id.as_str() == instance_id)
            .unwrap();
        let def = mk_data::enemies::get_enemy(enemy.enemy_id.as_str()).unwrap();
        let player_id = &state.players[0].id;
        [0, 1, 2].map(|idx| {
            crate::combat_resolution::effective_enemy_attack(
                combat,
                enemy,
                def,
                idx,
                &state.active_modifiers,
                player_id,
            )
            .damage
        })
    }

    #[test]
    fn swift_reflexes_ranged_siege_single_hydra_reduces_only_selected_attack() {
        use crate::effect_queue::resolve_pending_choice;
        use mk_types::pending::{ChoiceResolution, EnemyAttackIndexTarget};

        for (powered, expected_mid) in [(false, 1u32), (true, 0u32)] {
            let mut state = setup_game(vec![CARD_WOLFHAWK_SWIFT_REFLEXES]);
            if powered {
                give_mana(&mut state, ManaColor::White);
            }
            state.combat = Some(Box::new(CombatState {
                phase: CombatPhase::RangedSiege,
                enemies: vec![make_test_combat_enemy("hydra_0", ENEMY_HYDRA)],
                ..CombatState::default()
            }));

            let res = play_card(&mut state, 0, 0, powered, None).unwrap();
            assert!(matches!(res, CardPlayResult::PendingChoice));

            // In RangedSiege, Move is filtered out, leaving [Ranged Attack, ReduceAttack].
            match state.players[0].pending.active.as_ref() {
                Some(ActivePending::Choice(choice)) => assert_eq!(choice.options.len(), 2),
                other => panic!("Expected 2-option combat choice, got {other:?}"),
            }

            // Pick ReduceAttack (index 1); single Hydra auto-selects and opens EnemyAttackIndex(0..3).
            resolve_pending_choice(&mut state, 0, 1).unwrap();
            match state.players[0].pending.active.as_ref() {
                Some(ActivePending::Choice(choice)) => {
                    assert_eq!(choice.options.len(), 3);
                    assert_eq!(choice.card_id.as_ref().map(|c| c.as_str()), Some(CARD_WOLFHAWK_SWIFT_REFLEXES));
                    assert!(matches!(
                        choice.resolution,
                        ChoiceResolution::EnemyAttackIndex {
                            ref enemy_instance_id,
                            target: EnemyAttackIndexTarget::SelectEnemyAttackReduction {
                                amount,
                                minimum: 0,
                                unit_index: None,
                            },
                        } if enemy_instance_id == "hydra_0"
                            && amount == if powered { -2 } else { -1 }
                    ));
                }
                other => panic!("Expected EnemyAttackIndex choice, got {other:?}"),
            }

            // Choose attack #1; attacks #0 and #2 remain at full Hydra damage (2).
            resolve_pending_choice(&mut state, 0, 1).unwrap();
            assert!(!state.players[0].pending.has_active());
            assert_eq!(hydra_attack_damages(&state, "hydra_0"), [2, expected_mid, 2]);
        }
    }

    #[test]
    fn swift_reflexes_two_enemies_prompts_enemy_then_attack_index() {
        use crate::effect_queue::resolve_pending_choice;
        use mk_types::pending::{ChoiceResolution, EnemyAttackIndexTarget};

        let mut state = setup_game(vec![CARD_WOLFHAWK_SWIFT_REFLEXES]);
        state.round_phase = RoundPhase::PlayerTurns;
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies: vec![
                make_test_combat_enemy("hydra_0", ENEMY_HYDRA),
                make_test_combat_enemy("prowlers_0", ENEMY_PROWLERS),
            ],
            ..CombatState::default()
        }));

        play_card(&mut state, 0, 0, false, None).unwrap();
        // Pick ReduceAttack (index 1).
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        match state.players[0].pending.active.as_ref() {
            Some(ActivePending::SelectCombatEnemy {
                eligible_enemy_ids, ..
            }) => {
                assert_eq!(eligible_enemy_ids, &vec!["hydra_0".to_string(), "prowlers_0".to_string()]);
            }
            other => panic!("Expected SelectCombatEnemy pending, got {other:?}"),
        }

        // Pick Hydra (index 0) -> opens EnemyAttackIndex.
        let mut undo = crate::undo::UndoStack::new();
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();
        match state.players[0].pending.active.as_ref() {
            Some(ActivePending::Choice(choice)) => {
                assert_eq!(choice.options.len(), 3);
                assert!(matches!(
                    choice.resolution,
                    ChoiceResolution::EnemyAttackIndex {
                        ref enemy_instance_id,
                        target: EnemyAttackIndexTarget::SelectEnemyAttackReduction {
                            amount: -1,
                            minimum: 0,
                            unit_index: None,
                        },
                    } if enemy_instance_id == "hydra_0"
                ));
            }
            other => panic!("Expected EnemyAttackIndex choice after selecting Hydra, got {other:?}"),
        }

        // Resolve final card-attributed EnemyAttackIndex via checked pipeline.
        let epoch = state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut state,
            &mut undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveChoice { choice_index: 2 },
            epoch,
        )
        .unwrap();
        assert!(!state.players[0].pending.has_active());
        assert_eq!(hydra_attack_damages(&state, "hydra_0"), [2, 2, 1]);
    }

    #[test]
    fn swift_reflexes_bypasses_arcane_immunity_and_clamps_damage_to_zero() {
        use crate::effect_queue::resolve_pending_choice;

        let mut state = setup_game(vec![
            CARD_WOLFHAWK_SWIFT_REFLEXES,
            CARD_WOLFHAWK_SWIFT_REFLEXES,
        ]);
        give_mana(&mut state, ManaColor::White);
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies: vec![make_test_combat_enemy("shadow_0", ENEMY_SHADOW)],
            ..CombatState::default()
        }));

        // Shadow has ArcaneImmunity and 4 ColdFire attack. Powered -2 -> 2.
        play_card(&mut state, 0, 0, true, None).unwrap();
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        let combat = state.combat.as_deref().unwrap();
        let def = mk_data::enemies::get_enemy(ENEMY_SHADOW).unwrap();
        let atk = crate::combat_resolution::effective_enemy_attack(
            combat,
            &combat.enemies[0],
            def,
            0,
            &state.active_modifiers,
            &state.players[0].id,
        );
        assert_eq!(atk.damage, 2);

        // Clamp check: reducing Hydra's 2-damage attack by 2 then 1 stays 0.
        let mut clamp_state = setup_game(vec![
            CARD_WOLFHAWK_SWIFT_REFLEXES,
            CARD_WOLFHAWK_SWIFT_REFLEXES,
        ]);
        give_mana(&mut clamp_state, ManaColor::White);
        clamp_state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies: vec![make_test_combat_enemy("hydra_0", ENEMY_HYDRA)],
            ..CombatState::default()
        }));
        play_card(&mut clamp_state, 0, 0, true, None).unwrap();
        resolve_pending_choice(&mut clamp_state, 0, 1).unwrap();
        resolve_pending_choice(&mut clamp_state, 0, 1).unwrap();
        assert_eq!(hydra_attack_damages(&clamp_state, "hydra_0"), [2, 0, 2]);
        play_card(&mut clamp_state, 0, 0, false, None).unwrap();
        resolve_pending_choice(&mut clamp_state, 0, 1).unwrap();
        resolve_pending_choice(&mut clamp_state, 0, 1).unwrap();
        assert_eq!(hydra_attack_damages(&clamp_state, "hydra_0"), [2, 0, 2]);
    }

    #[test]
    fn swift_reflexes_attack_index_preserves_compound_and_maximal_effect_continuations() {
        use crate::effect_queue::{resolve_pending_choice, EffectQueue};
        use mk_types::effect::CardEffect;
        use mk_types::pending::SelectEnemyTemplate;

        // 1. Compound: SelectCombatEnemy(single_attack_only) followed by GainAttack(Ranged, 4).
        let mut state = setup_game(vec![]);
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies: vec![make_test_combat_enemy("hydra_0", ENEMY_HYDRA)],
            ..CombatState::default()
        }));
        let mut queue = EffectQueue::new();
        queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::SelectCombatEnemy {
                        template: SelectEnemyTemplate {
                            attack_change: -1,
                            attack_minimum: 0,
                            single_attack_only: true,
                            ..SelectEnemyTemplate::new()
                        },
                    },
                    CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Ranged,
                        element: Element::Physical,
                    },
                ],
            },
            Some(CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES)),
        );
        let drain = queue.drain(&mut state, 0);
        assert!(matches!(drain, crate::effect_queue::DrainResult::PendingSet));
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert_eq!(hydra_attack_damages(&state, "hydra_0"), [2, 1, 2]);
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 4);

        // 2. MaximalEffect repeating Swift Reflexes twice in RangedSiege vs Hydra.
        let mut max_state = setup_game(vec![CARD_MAXIMAL_EFFECT, CARD_WOLFHAWK_SWIFT_REFLEXES]);
        let mut max_undo = crate::undo::UndoStack::new();
        max_state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies: vec![make_test_combat_enemy("hydra_0", ENEMY_HYDRA)],
            ..CombatState::default()
        }));
        let res = play_card(&mut max_state, 0, 0, false, None).unwrap();
        assert!(matches!(res, CardPlayResult::PendingChoice));
        assert!(matches!(
            max_state.players[0].pending.active,
            Some(ActivePending::MaximalEffect(_))
        ));
        let epoch = max_state.action_epoch;
        crate::action_pipeline::apply_legal_action(
            &mut max_state,
            &mut max_undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveMaximalEffect { hand_index: 0 },
            epoch,
        )
        .unwrap();
        // First copy: choose ReduceAttack (1), then attack #0 (0).
        resolve_pending_choice(&mut max_state, 0, 1).unwrap();
        resolve_pending_choice(&mut max_state, 0, 0).unwrap();
        assert_eq!(hydra_attack_damages(&max_state, "hydra_0"), [1, 2, 2]);
        // Second copy must still be queued and run after the first EnemyAttackIndex resolves!
        assert!(max_state.players[0].pending.has_active());
        resolve_pending_choice(&mut max_state, 0, 1).unwrap();
        resolve_pending_choice(&mut max_state, 0, 2).unwrap();
        assert_eq!(hydra_attack_damages(&max_state, "hydra_0"), [1, 2, 1]);
        // Third copy (basic Maximal Effect repeats 3x) must also remain queued!
        assert!(max_state.players[0].pending.has_active());
        resolve_pending_choice(&mut max_state, 0, 1).unwrap();
        resolve_pending_choice(&mut max_state, 0, 1).unwrap();
        assert!(!max_state.players[0].pending.has_active());
        assert_eq!(hydra_attack_damages(&max_state, "hydra_0"), [1, 1, 1]);

        // 3. Two-enemy Compound (Hydra + Prowlers): continuation must survive
        // SelectCombatEnemy -> EnemyAttackIndex via action_pipeline/units.rs park_continuation.
        let mut two_state = setup_game(vec![]);
        two_state.round_phase = RoundPhase::PlayerTurns;
        let mut two_undo = crate::undo::UndoStack::new();
        two_state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies: vec![
                make_test_combat_enemy("hydra_0", ENEMY_HYDRA),
                make_test_combat_enemy("prowlers_0", ENEMY_PROWLERS),
            ],
            ..CombatState::default()
        }));
        let mut two_queue = EffectQueue::new();
        two_queue.push(
            CardEffect::Compound {
                effects: vec![
                    CardEffect::SelectCombatEnemy {
                        template: SelectEnemyTemplate {
                            attack_change: -1,
                            attack_minimum: 0,
                            single_attack_only: true,
                            ..SelectEnemyTemplate::new()
                        },
                    },
                    CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Ranged,
                        element: Element::Physical,
                    },
                ],
            },
            Some(CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES)),
        );
        let two_drain = two_queue.drain(&mut two_state, 0);
        assert!(matches!(two_drain, crate::effect_queue::DrainResult::PendingSet));
        assert!(matches!(
            two_state.players[0].pending.active,
            Some(ActivePending::SelectCombatEnemy { .. })
        ));
        // Pick Hydra (index 0); Ranged 4 must remain parked behind EnemyAttackIndex.
        let epoch = two_state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut two_state,
            &mut two_undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveChoice { choice_index: 0 },
            epoch,
        )
        .unwrap();
        assert_eq!(two_state.players[0].combat_accumulator.attack.ranged, 0);
        // Pick attack #1 (index 1); now both the reduction AND Ranged 4 resolve exactly once.
        let epoch = two_state.action_epoch;
        crate::action_pipeline::apply_checked_action(
            &mut two_state,
            &mut two_undo,
            0,
            &mk_types::legal_action::LegalAction::ResolveChoice { choice_index: 1 },
            epoch,
        )
        .unwrap();
        assert!(!two_state.players[0].pending.has_active());
        assert_eq!(hydra_attack_damages(&two_state, "hydra_0"), [2, 1, 2]);
        assert_eq!(two_state.players[0].combat_accumulator.attack.ranged, 4);
    }

    #[test]
    fn swift_reflexes_pvp_reduces_without_attack_index_prompt() {
        use crate::effect_queue::resolve_pending_choice;
        use crate::setup::create_two_player_game;
        use mk_types::enums::{PvpDefenderAttendance, UnitState};
        use mk_types::ids::{PlayerId, UnitId, UnitInstanceId};
        use mk_types::state::{PlayerUnit, PvpCombatState};

        let mut state = create_two_player_game(42, Hero::Wolfhawk, Hero::Tovak);
        state.source.dice.clear();
        let p0 = state.players[0].id.clone();
        let p1 = state.players[1].id.clone();
        state.players[0].hand = vec![CardId::from(CARD_WOLFHAWK_SWIFT_REFLEXES)];
        let opp_unit_id = UnitInstanceId::from("p1_unit_0");
        state.players[1].units.push(PlayerUnit {
            instance_id: opp_unit_id.clone(),
            unit_id: UnitId::from(mk_data::units::UNIT_PEASANTS),
            level: 1,
            state: UnitState::Ready,
            wounded: false,
            poisoned: false,
            used_resistance_this_combat: false,
            used_ability_indices: vec![],
            mana_token: None,
        });
        state.pvp_combat = Some(Box::new(PvpCombatState {
            aggressor_id: p0.clone(),
            aggressor_idx: 0,
            defender_id: p1,
            defender_idx: 1,
            combat_hex_coord: mk_types::hex::HexCoord::new(0, 0),
            aggressor_origin: None,
            is_at_fortified_site: false,
            phase: PvpCombatPhase::Melee,
            sub_phase: PvpSubPhase::Block,
            current_attacker_id: Some(PlayerId::from(state.players[1].id.as_str())),
            defender_attendance: Some(PvpDefenderAttendance::Full),
            consecutive_passes: 0,
            pre_attendance_plunder_checked: true,
            pending_attack: None,
            swiftness_removed: false,
            current_attack_unit_ids: vec![opp_unit_id.clone()],
            current_attack_unit_pools: Default::default(),
            current_block_unit_ids: vec![],
            current_attack_mana_spent: 0,
            last_block_reduced_to_zero_by: None,
            blocked_units_by_player: Default::default(),
            blocked_enemy_counts_by_player: Default::default(),
            possessed_attacks: Default::default(),
            deferred_melee_attacks: Default::default(),
            wounds_to_hand_by_player: Default::default(),
            non_enemy_wounds_to_hand_pre_attack: Default::default(),
        }));
        play_card(&mut state, 0, 0, false, None).unwrap();
        // In Block phase, pick ReduceAttack (index 1); PvP unit has 1 attack so no EnemyAttackIndex prompt.
        resolve_pending_choice(&mut state, 0, 1).unwrap();
        assert!(!state.players[0].pending.has_active());
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            mk_types::modifier::ModifierEffect::EnemyStat {
                stat: mk_types::modifier::EnemyStat::Attack,
                amount: -1,
                attack_index: None,
                ..
            }
        )));
    }

    #[test]
    fn concentration_powered_threaten_keeps_reputation_penalty_and_boosts_influence() {
        let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_THREATEN]);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0].reputation = 0;
        give_mana(&mut state, ManaColor::Green);

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // Threaten powered: Influence 5 (+2 boost = 7) and Reputation -1 (unchanged, NOT +1).
        assert_eq!(state.players[0].influence_points, 7);
        assert_eq!(state.players[0].reputation, -1);
    }

    #[test]
    fn concentration_powered_tranquility_does_not_boost_heal_or_draw() {
        use mk_types::effect::CardEffect;

        let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_TRANQUILITY, CARD_WOUND]);
        state.players[0].deck = vec![CardId::from(CARD_MARCH), CardId::from(CARD_STAMINA)];
        give_mana(&mut state, ManaColor::Green);

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));

        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert_eq!(choice.options.len(), 2);
                assert!(
                    matches!(choice.options[0], CardEffect::GainHealing { amount: 2 }),
                    "expected GainHealing {{ amount: 2 }}, got {:?}",
                    choice.options[0]
                );
                assert!(
                    matches!(choice.options[1], CardEffect::DrawCards { count: 2 }),
                    "expected DrawCards {{ count: 2 }}, got {:?}",
                    choice.options[1]
                );
            }
            other => panic!("Expected Tranquility choice pending, got {:?}", other),
        }
    }

    #[test]
    fn concentration_powered_improvisation_boosts_through_discard_cost() {
        use crate::effect_queue::resolve_pending_choice;
        use mk_types::effect::CardEffect;

        let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_IMPROVISATION, CARD_MARCH]);
        give_mana(&mut state, ManaColor::Green);

        // Concentration powered → BoostTarget choice between Improvisation (0) and March (1).
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));

        // Pick Improvisation (index 0): only March remains in hand, so DiscardCost auto-discards
        // March and opens Improvisation's boosted choice (Move/Inf/Atk/Blk 7).
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert!(
                    choice
                        .options
                        .iter()
                        .any(|opt| matches!(opt, CardEffect::GainMove { amount: 7 })),
                    "expected boosted Move 7 option, got {:?}",
                    choice.options
                );
                assert!(
                    choice
                        .options
                        .iter()
                        .any(|opt| matches!(opt, CardEffect::GainInfluence { amount: 7 })),
                    "expected boosted Influence 7 option, got {:?}",
                    choice.options
                );
            }
            other => panic!("Expected Improvisation choice pending, got {:?}", other),
        }

        // Pick Move option (index 0) → Move 7.
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].move_points, 7);
    }

    #[test]
    fn concentration_powered_boosts_discard_for_bonus_discard_for_attack_pure_magic_and_scaling() {
        use crate::effect_queue::resolve_pending_choice;
        use mk_types::effect::CardEffect;

        // 1. Stout Resolve (DiscardForBonus): base Move 3 + boost 2 = 5 (0 discards -> Move 5).
        {
            let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_STOUT_RESOLVE]);
            give_mana(&mut state, ManaColor::Green);
            let result = play_card(&mut state, 0, 0, true, None).unwrap();
            assert!(matches!(result, CardPlayResult::PendingChoice));
            match &state.players[0].pending.active {
                Some(ActivePending::DiscardForBonus(dfb)) => {
                    assert!(
                        matches!(dfb.choice_options[0], CardEffect::GainMove { amount: 5 }),
                        "expected Stout Resolve Move 5, got {:?}",
                        dfb.choice_options[0]
                    );
                }
                other => panic!("Expected DiscardForBonus pending, got {:?}", other),
            }
        }

        // 2. Ritual Attack (DiscardForAttack): Red Fire Attack 6 + boost 2 = 8.
        {
            let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_RITUAL_ATTACK, CARD_RAGE]);
            state.combat = Some(Box::new(CombatState {
                phase: CombatPhase::Attack,
                ..CombatState::default()
            }));
            give_mana(&mut state, ManaColor::Green);
            play_card(&mut state, 0, 0, true, None).unwrap();
            // Pick Ritual Attack (index 0); Rage (Red) is auto-thrown-away -> Fire Attack 8.
            resolve_pending_choice(&mut state, 0, 0).unwrap();
            assert_eq!(state.players[0].combat_accumulator.attack.normal, 8);
            assert_eq!(
                state.players[0].combat_accumulator.attack.normal_elements.fire,
                8
            );
            assert_eq!(
                state.players[0].removed_cards,
                vec![CardId::from(CARD_RAGE)]
            );
            assert!(state.players[0].discard.is_empty());
            assert!(!state.players[0]
                .flags
                .contains(PlayerFlags::DISCARDED_CARD_THIS_TURN));
        }

        // 3. Pure Magic: powered 7 + boost 2 = 9 (pay Green -> Move 9).
        {
            let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_PURE_MAGIC]);
            give_mana(&mut state, ManaColor::Green); // powers Concentration
            give_mana(&mut state, ManaColor::Green); // pays Pure Magic
            let result = play_card(&mut state, 0, 0, true, None).unwrap();
            assert!(matches!(result, CardPlayResult::Complete));
            assert_eq!(state.players[0].move_points, 9);
        }

        // 4. In Need (Scaling): base Influence 5 + boost 2 = 7, plus 2 per wound (1 wound -> 9).
        {
            let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_IN_NEED, CARD_WOUND]);
            state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
            give_mana(&mut state, ManaColor::Green);
            let result = play_card(&mut state, 0, 0, true, None).unwrap();
            assert!(matches!(result, CardPlayResult::Complete));
            assert_eq!(state.players[0].influence_points, 9);
        }

        // 5. Peaceful Moment (Compound of GainInfluence + PeacefulMomentAction):
        //    Influence 6 + boost 2 = 8, opening conversion window for a level-4 spent unit (cost 8).
        {
            let mut state = setup_game(vec![CARD_CONCENTRATION, CARD_PEACEFUL_MOMENT]);
            state.players[0].units.push(PlayerUnit {
                instance_id: mk_types::ids::UnitInstanceId::from("u_altem"),
                unit_id: mk_types::ids::UnitId::from(mk_data::units::UNIT_ALTEM_GUARDIANS),
                level: 4,
                state: UnitState::Spent,
                wounded: false,
                poisoned: false,
                used_resistance_this_combat: false,
                used_ability_indices: Vec::new(),
                mana_token: None,
            });
            give_mana(&mut state, ManaColor::Green);
            let result = play_card(&mut state, 0, 0, true, None).unwrap();
            assert!(matches!(result, CardPlayResult::Complete));
            assert_eq!(state.players[0].influence_points, 8);
            assert!(state.players[0]
                .flags
                .contains(PlayerFlags::IS_PEACEFUL_MOMENT_HEALING));
        }
    }

    #[test]
    fn goldyx_will_focus_powered_boosts_action_card_by_three() {
        let mut state = setup_game(vec![CARD_GOLDYX_WILL_FOCUS, CARD_MARCH]);
        state.players[0].hero = Hero::Goldyx;
        give_mana(&mut state, ManaColor::Green);

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // March powered = Move 4, Will Focus bonus = +3 -> Move 7.
        assert_eq!(state.players[0].move_points, 7);
        assert_eq!(state.players[0].play_area.len(), 2);
        assert!(state.players[0].hand.is_empty());
    }

    #[test]
    fn goldyx_will_focus_basic_offers_three_mana_tokens_and_green_crystal() {
        use crate::effect_queue::resolve_pending_choice;
        use mk_types::effect::CardEffect;

        let mut state = setup_game(vec![CARD_GOLDYX_WILL_FOCUS]);
        state.players[0].hero = Hero::Goldyx;

        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));

        let green_crystal_idx = match &state.players[0].pending.active {
            Some(ActivePending::Choice(choice)) => {
                assert_eq!(choice.options.len(), 4);
                choice
                    .options
                    .iter()
                    .position(|opt| {
                        matches!(
                            opt,
                            CardEffect::GainCrystal {
                                color: Some(BasicManaColor::Green)
                            }
                        )
                    })
                    .expect("Will Focus basic must offer a green crystal option")
            }
            other => panic!("Expected Will Focus basic Choice, got {:?}", other),
        };

        resolve_pending_choice(&mut state, 0, green_crystal_idx).unwrap();
        assert_eq!(state.players[0].crystals.green, 1);
    }

    #[test]
    fn crystallize_basic_no_mana_skips() {
        let mut state = setup_game(vec![CARD_CRYSTALLIZE]);
        // No mana tokens → ConvertManaToCrystal skips
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
    }

    #[test]
    fn crystallize_basic_with_mana_crystallizes() {
        let mut state = setup_game(vec![CARD_CRYSTALLIZE]);
        state.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: mk_types::enums::ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].crystals.red, 1);
        assert!(state.players[0].pure_mana.is_empty());
    }

    #[test]
    fn crystallize_powered_offers_crystal_choice() {
        use crate::effect_queue::resolve_pending_choice;

        let mut state = setup_game(vec![CARD_CRYSTALLIZE]);
        give_mana(&mut state, ManaColor::Blue); // crystallize powered by blue
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        // Powered crystallize: choice of 4 crystal colors
        assert!(matches!(result, CardPlayResult::PendingChoice));

        // Resolve: pick green (index 2)
        resolve_pending_choice(&mut state, 0, 2).unwrap();
        assert_eq!(state.players[0].crystals.green, 1);
    }

    #[test]
    fn mana_draw_basic_adds_rule_modifier() {
        let mut state = setup_game(vec![CARD_MANA_DRAW]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.active_modifiers.len(), 1);
    }

    #[test]
    fn mana_draw_powered_offers_color_choice() {
        use crate::effect_queue::resolve_pending_choice;

        let mut state = setup_game(vec![CARD_MANA_DRAW]);
        // mana_draw powered effect needs source dice to take from
        state.source.dice = vec![mk_types::state::SourceDie {
            id: mk_types::ids::SourceDieId::from("die_0"),
            color: ManaColor::Green,
            is_depleted: false,
            taken_by_player_id: None,
        }];
        give_mana(&mut state, ManaColor::White); // mana_draw powered by white
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));

        // Resolve: pick red (index 0) — should gain 2 red mana tokens
        resolve_pending_choice(&mut state, 0, 0).unwrap();
        assert_eq!(state.players[0].pure_mana.len(), 2);
        assert_eq!(
            state.players[0].pure_mana[0].color,
            mk_types::enums::ManaColor::Red
        );
    }

    #[test]
    fn improvisation_basic_discard_and_choice() {
        let mut state = setup_game(vec![CARD_IMPROVISATION, CARD_MARCH]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        // Improvisation: discard 1 non-wound, then choice of move/influence/attack/block
        // Only march left in hand → discard it → then present choice
        // Attack and block require combat → 2 of 4 options filtered
        // Move and influence both resolvable → pending choice
        assert!(matches!(result, CardPlayResult::PendingChoice));
        assert_eq!(state.players[0].hand.len(), 0); // march discarded + improvisation played
        assert_eq!(state.players[0].discard.len(), 1); // march discarded
    }

    #[test]
    fn improvisation_in_combat_filters_move_and_influence() {
        use mk_types::effect::CardEffect;
        // In combat, improvisation's choice should filter out Move and Influence.
        // Attack (melee) and Block remain as valid options → PendingChoice.
        let mut state = setup_game(vec![CARD_IMPROVISATION, CARD_MARCH]);
        state.combat = Some(Box::new(CombatState::default()));
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;

        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice),
            "Should present choice between attack and block");

        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            let has_move = choice.options.iter().any(|o| matches!(o, CardEffect::GainMove { .. }));
            let has_influence = choice.options.iter().any(|o| matches!(o, CardEffect::GainInfluence { .. }));
            let has_attack = choice.options.iter().any(|o| matches!(o, CardEffect::GainAttack { .. }));
            let has_block = choice.options.iter().any(|o| matches!(o, CardEffect::GainBlock { .. }));
            assert!(!has_move, "Move should be filtered out in combat");
            assert!(!has_influence, "Influence should be filtered out in combat");
            assert!(has_attack, "Melee attack should be available");
            assert!(has_block, "Block should be available");
            assert_eq!(choice.options.len(), 2, "Only attack and block should remain");
        } else {
            panic!("Expected ActivePending::Choice");
        }
    }

    #[test]
    fn improvisation_in_block_phase_allows_move_with_cumbersome() {
        use mk_types::effect::CardEffect;
        // In Block phase with a cumbersome enemy, move should be available
        // (can be spent as block against cumbersome). Influence still filtered.
        let mut state = setup_game(vec![CARD_IMPROVISATION, CARD_MARCH]);
        let mut combat = CombatState::default();
        combat.phase = CombatPhase::Block;
        combat.enemies.push(mk_types::state::CombatEnemy {
            enemy_id: mk_types::ids::EnemyId::from(ENEMY_ORC_STONETHROWERS),
            instance_id: "enemy_0".into(),
            is_blocked: false,
            is_defeated: false,
            damage_assigned: false,
            is_required_for_conquest: false,
            summoned_by_instance_id: None,
            is_summoner_hidden: false,
            attacks_blocked: vec![false],
            attacks_damage_assigned: vec![false],
            attacks_cancelled: vec![false],
            origin: mk_types::state::CombatEnemyOrigin::default(),
        });
        state.combat = Some(Box::new(combat));

        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));

        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            let has_move = choice.options.iter().any(|o| matches!(o, CardEffect::GainMove { .. }));
            let has_block = choice.options.iter().any(|o| matches!(o, CardEffect::GainBlock { .. }));
            let has_attack = choice.options.iter().any(|o| matches!(o, CardEffect::GainAttack { .. }));
            let has_influence = choice.options.iter().any(|o| matches!(o, CardEffect::GainInfluence { .. }));
            assert!(has_block, "Block should be available");
            assert!(has_move, "Move should be available with cumbersome enemy");
            assert!(has_attack, "Attack should be available");
            assert!(!has_influence, "Influence should be filtered out in combat");
            assert_eq!(choice.options.len(), 3, "Move, attack, and block should remain");
        } else {
            panic!("Expected ActivePending::Choice");
        }
    }

    #[test]
    fn improvisation_no_non_wound_cards_skips() {
        let mut state = setup_game(vec![CARD_IMPROVISATION]);
        // After improvisation is played from hand, hand is empty → can't discard
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete)); // skipped
    }

    // ---- Mana payment tests ----

    #[test]
    fn powered_without_mana_returns_error() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.source.dice.clear(); // No source dice available
        let result = play_card(&mut state, 0, 0, true, None);
        assert_eq!(result.unwrap_err(), CardPlayError::ManaSourceRequired);
        // Card should still be in hand (not moved to play area)
        assert_eq!(state.players[0].hand.len(), 1);
        assert!(state.players[0].play_area.is_empty());
    }

    #[test]
    fn powered_with_gold_mana_succeeds() {
        let mut state = setup_game(vec![CARD_MARCH]);
        give_mana(&mut state, ManaColor::Gold); // gold is wild
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 4);
        assert!(state.players[0].pure_mana.is_empty());
    }

    #[test]
    fn powered_with_crystal_payment() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.players[0].crystals.green = 2; // march powered by green
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 4);
        assert_eq!(state.players[0].crystals.green, 1); // one spent
        assert_eq!(state.players[0].spent_crystals_this_turn.green, 1);
    }

    #[test]
    fn powered_with_multiple_sources_creates_pending_choice() {
        let mut state = setup_game(vec![CARD_MARCH]);
        give_mana(&mut state, ManaColor::Green);
        state.players[0].crystals.green = 2;
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        // Two sources available (token + crystal) → pending choice
        assert!(matches!(result, CardPlayResult::PendingChoice));
        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            assert_eq!(choice.options.len(), 2); // token + crystal
            assert!(matches!(
                choice.resolution,
                mk_types::pending::ChoiceResolution::ManaSourceSelect { .. }
            ));
        } else {
            panic!("Expected pending ManaSourceSelect choice");
        }
    }

    #[test]
    fn powered_wrong_color_mana_fails() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.source.dice.clear(); // No source dice available
        give_mana(&mut state, ManaColor::Red); // march needs green, not red
        let result = play_card(&mut state, 0, 0, true, None);
        assert_eq!(result.unwrap_err(), CardPlayError::ManaSourceRequired);
    }

    // ---- get_effective_sideways_value tests ----

    #[test]
    fn get_effective_sideways_value_base_returns_1() {
        let state = setup_game(vec![CARD_MARCH]);
        let val = get_effective_sideways_value(&state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green));
        assert_eq!(val, 1);
    }

    #[test]
    fn get_effective_sideways_value_wound_returns_0() {
        let state = setup_game(vec![CARD_WOUND]);
        let val = get_effective_sideways_value(&state, 0, true, DeedCardType::Wound, None);
        assert_eq!(val, 0);
    }

    #[test]
    fn get_effective_sideways_value_with_modifier() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_1"),
            source: ModifierSource::Skill { skill_id: mk_types::ids::SkillId::from("test"), player_id: pid.clone() },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 2, for_wounds: false, condition: None, mana_color: None, for_card_types: vec![], activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let val = get_effective_sideways_value(&state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green));
        assert_eq!(val, 2);
    }

    #[test]
    fn get_effective_sideways_value_wound_with_for_wounds() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_WOUND]);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_1"),
            source: ModifierSource::Skill { skill_id: mk_types::ids::SkillId::from("test"), player_id: pid.clone() },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 2, for_wounds: true, condition: None, mana_color: None, for_card_types: vec![], activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let val = get_effective_sideways_value(&state, 0, true, DeedCardType::Wound, None);
        assert_eq!(val, 2);
    }

    #[test]
    fn get_effective_sideways_value_card_type_filter() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        // Modifier only for AA/Spell/Artifact
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_1"),
            source: ModifierSource::Skill { skill_id: mk_types::ids::SkillId::from("test"), player_id: pid.clone() },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 3, for_wounds: false, condition: None, mana_color: None,
                for_card_types: vec![DeedCardType::AdvancedAction, DeedCardType::Spell, DeedCardType::Artifact],
                activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        // BasicAction: doesn't match filter, stays at base 1
        let val = get_effective_sideways_value(&state, 0, false, DeedCardType::BasicAction, Some(BasicManaColor::Green));
        assert_eq!(val, 1);
        // AdvancedAction: matches filter, gets 3
        let val = get_effective_sideways_value(&state, 0, false, DeedCardType::AdvancedAction, Some(BasicManaColor::Red));
        assert_eq!(val, 3);
    }

    #[test]
    fn get_effective_sideways_value_no_mana_condition() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("test_1"),
            source: ModifierSource::Skill { skill_id: mk_types::ids::SkillId::from("test"), player_id: pid.clone() },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::SidewaysValue {
                new_value: 3, for_wounds: false, condition: Some(SidewaysCondition::NoManaUsed), mana_color: None, for_card_types: vec![], activation_group: None,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        // No mana used: value = 3
        let val = get_effective_sideways_value(&state, 0, false, DeedCardType::BasicAction, None);
        assert_eq!(val, 3);
        // After mana used: value = 1 (base)
        state.players[0].flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
        let val = get_effective_sideways_value(&state, 0, false, DeedCardType::BasicAction, None);
        assert_eq!(val, 1);
    }

    #[test]
    fn power_of_pain_wound_sideways_enhanced() {
        use crate::action_pipeline;
        let mut state = setup_game(vec![CARD_WOUND]);
        let skill_id = mk_types::ids::SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN);
        state.players[0].skills.push(skill_id.clone());
        // Activate skill
        action_pipeline::apply_power_of_pain_pub(&mut state, 0, &skill_id);
        // Wound sideways value should now be 2
        let val = get_effective_sideways_value(&state, 0, true, DeedCardType::Wound, None);
        assert_eq!(val, 2);
        assert!(is_rule_active(&state, 0, RuleOverride::WoundsPlayableSideways));
    }

    #[test]
    fn power_of_pain_consumed_after_wound_play() {
        use crate::action_pipeline;
        let mut state = setup_game(vec![CARD_WOUND]);
        let skill_id = mk_types::ids::SkillId::from(SKILL_ARYTHEA_POWER_OF_PAIN);
        state.players[0].skills.push(skill_id.clone());
        // Activate skill
        action_pipeline::apply_power_of_pain_pub(&mut state, 0, &skill_id);
        assert_eq!(state.active_modifiers.len(), 2); // RuleOverride + SidewaysValue
        // Play wound sideways
        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        assert_eq!(state.players[0].move_points, 2); // wound sideways = 2
        // Modifiers consumed (one-shot)
        assert_eq!(state.active_modifiers.len(), 0);
    }

    // ====================================================================
    // Card integration tests — edge cases from TS audit
    // ====================================================================

    use mk_types::hex::HexCoord;
    use mk_types::ids::EnemyId;
    use mk_types::modifier::TerrainOrAll;

    /// Place the player on a hex with the specified terrain.
    fn place_player_on_terrain(state: &mut GameState, terrain: Terrain) {
        let coord = HexCoord { q: 5, r: 5 };
        state.map.hexes.insert(
            coord.key(),
            HexState {
                coord,
                terrain,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );
        state.players[0].position = Some(coord);
    }

    /// Set up combat state with specified real enemy IDs.
    fn setup_combat_with_enemies(state: &mut GameState, enemy_ids: &[&str]) {
        let enemies: Vec<CombatEnemy> = enemy_ids
            .iter()
            .enumerate()
            .map(|(i, id)| CombatEnemy {
                instance_id: format!("enemy_{}", i).into(),
                enemy_id: EnemyId::from(*id),
                is_blocked: false,
                is_defeated: false,
                damage_assigned: false,
                is_required_for_conquest: false,
                summoned_by_instance_id: None,
                is_summoner_hidden: false,
                attacks_blocked: vec![false],
                attacks_damage_assigned: vec![false],
                attacks_cancelled: vec![false],
                origin: CombatEnemyOrigin::default(),
            })
            .collect();
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            enemies,
            ..CombatState::default()
        }));
    }

    // ---- A. Conditional effect tests ----

    #[test]
    fn refreshing_walk_basic_outside_combat_heals() {
        // InCombat=false → else branch: Compound(Move 2, Heal 1)
        let mut state = setup_game(vec![CARD_REFRESHING_WALK, CARD_WOUND]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 2);
        // Heal 1 removes the wound from hand
        assert_eq!(
            state.players[0]
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count(),
            0
        );
    }

    #[test]
    fn refreshing_walk_basic_in_combat_no_heal() {
        // InCombat=true → then branch: GainMove 2 only
        let mut state = setup_game(vec![CARD_REFRESHING_WALK, CARD_WOUND]);
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::RangedSiege,
            ..CombatState::default()
        }));
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 2);
        // Wound stays in hand — no healing in the combat branch
        assert_eq!(state.players[0].hand.len(), 1);
        assert_eq!(state.players[0].hand[0].as_str(), CARD_WOUND);
    }

    #[test]
    fn restoration_powered_on_forest_heals_5() {
        // OnTerrain{Forest} → then: Heal 5
        let mut state = setup_game(vec![CARD_RESTORATION]);
        give_strong_spell_mana(&mut state, ManaColor::Green);
        // Add 5 wounds to hand
        for _ in 0..5 {
            state.players[0].hand.push(CardId::from(CARD_WOUND));
        }
        place_player_on_terrain(&mut state, Terrain::Forest);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // All 5 wounds healed
        assert_eq!(
            state.players[0]
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count(),
            0
        );
    }

    #[test]
    fn restoration_powered_off_forest_heals_3() {
        // OnTerrain{Forest} condition false → else: Heal 3
        let mut state = setup_game(vec![CARD_RESTORATION]);
        give_strong_spell_mana(&mut state, ManaColor::Green);
        // Add 5 wounds to hand
        for _ in 0..5 {
            state.players[0].hand.push(CardId::from(CARD_WOUND));
        }
        place_player_on_terrain(&mut state, Terrain::Plains);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // Only 3 wounds healed, 2 remain
        assert_eq!(
            state.players[0]
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count(),
            2
        );
    }

    // ---- B. Combat card effect tests ----

    #[test]
    fn fireball_basic_fire_ranged_5_in_combat() {
        let mut state = setup_game(vec![CARD_FIREBALL]);
        give_mana(&mut state, ManaColor::Red); // fireball is red spell
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 5);
        assert_eq!(
            state.players[0]
                .combat_accumulator
                .attack
                .ranged_elements
                .fire,
            5
        );
    }

    #[test]
    fn fireball_powered_wound_and_siege_fire_8() {
        let mut state = setup_game(vec![CARD_FIREBALL]);
        give_strong_spell_mana(&mut state, ManaColor::Red);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // Compound: TakeWound + Siege Fire 8
        assert_eq!(state.players[0].combat_accumulator.attack.siege, 8);
        assert_eq!(
            state.players[0]
                .combat_accumulator
                .attack
                .siege_elements
                .fire,
            8
        );
        // TakeWound added a wound
        assert!(state.players[0]
            .hand
            .iter()
            .any(|c| c.as_str() == CARD_WOUND));
    }

    #[test]
    fn fireball_basic_skips_without_combat() {
        // Ranged attack is only resolvable in combat → skips
        let mut state = setup_game(vec![CARD_FIREBALL]);
        give_mana(&mut state, ManaColor::Red);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // No combat → attack was skipped, no effect
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 0);
    }

    #[test]
    fn rage_basic_in_combat_presents_choice() {
        // Rage basic: Choice(Attack 2 melee, Block 2) — both resolvable in Attack phase
        let mut state = setup_game(vec![CARD_RAGE]);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::PendingChoice));
        if let Some(ActivePending::Choice(ref choice)) = state.players[0].pending.active {
            assert_eq!(choice.options.len(), 2);
        } else {
            panic!("Expected ActivePending::Choice");
        }
    }

    #[test]
    fn rage_powered_in_combat_attack_4() {
        // Rage powered: GainAttack 4 melee (no choice)
        let mut state = setup_game(vec![CARD_RAGE]);
        give_mana(&mut state, ManaColor::Red);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    }

    #[test]
    fn swiftness_powered_ranged_attack_3() {
        // Swiftness basic = Move 2, powered = Ranged Attack 3 (completely different!)
        let mut state = setup_game(vec![CARD_SWIFTNESS]);
        give_mana(&mut state, ManaColor::White);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.attack.ranged, 3);
        assert_eq!(state.players[0].move_points, 0); // NOT move, it's attack
    }

    #[test]
    fn ice_shield_basic_ice_block_3() {
        let mut state = setup_game(vec![CARD_ICE_SHIELD]);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.block, 3);
        assert_eq!(
            state.players[0].combat_accumulator.block_elements.ice, 3
        );
    }

    #[test]
    fn ice_shield_powered_block_plus_select_enemy() {
        // Powered: Compound(Ice Block 3, SelectCombatEnemy{armor -3, min 1, exclude ice})
        let mut state = setup_game(vec![CARD_ICE_SHIELD]);
        give_mana(&mut state, ManaColor::Blue);
        // prowlers: no ice resistance → eligible
        // crystal_sprites: ice resistance → excluded
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS, ENEMY_CRYSTAL_SPRITES]);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        // Ice block 3 applied
        assert_eq!(state.players[0].combat_accumulator.block, 3);
        assert_eq!(
            state.players[0].combat_accumulator.block_elements.ice, 3
        );
        // SelectCombatEnemy: crystal_sprites excluded (ice resistant), prowlers only
        // Single eligible → auto-resolved
        assert!(matches!(result, CardPlayResult::Complete));
        // Armor modifier should have been applied to prowlers
        let has_armor_mod = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Armor,
                    ..
                }
            )
        });
        assert!(has_armor_mod, "Armor modifier should be applied to prowlers");
    }

    #[test]
    fn ice_shield_powered_all_ice_resistant_skips_targeting() {
        // If all enemies have ice resistance, SelectCombatEnemy fizzles
        let mut state = setup_game(vec![CARD_ICE_SHIELD]);
        give_mana(&mut state, ManaColor::Blue);
        setup_combat_with_enemies(&mut state, &[ENEMY_CRYSTAL_SPRITES, ENEMY_ORC_WAR_BEASTS]);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.block, 3); // block still applied
        // No armor modifier — all targets were excluded
        let has_armor_mod = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::EnemyStat {
                    stat: mk_types::modifier::EnemyStat::Armor,
                    ..
                }
            )
        });
        assert!(!has_armor_mod, "No armor modifier when all enemies ice-resistant");
    }

    // ---- C. Modifier application tests ----

    #[test]
    fn ambush_basic_move_2_plus_modifier() {
        let mut state = setup_game(vec![CARD_AMBUSH]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 2);
        // AttackBlockCardBonus modifier was created
        let has_bonus = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::AttackBlockCardBonus {
                    attack_bonus: 1,
                    block_bonus: 2,
                    ..
                }
            )
        });
        assert!(has_bonus, "Ambush basic should apply AttackBlockCardBonus(1, 2)");
    }

    #[test]
    fn ambush_powered_move_4_plus_enhanced_modifier() {
        let mut state = setup_game(vec![CARD_AMBUSH]);
        give_mana(&mut state, ManaColor::Green);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 4);
        let has_bonus = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::AttackBlockCardBonus {
                    attack_bonus: 2,
                    block_bonus: 4,
                    ..
                }
            )
        });
        assert!(has_bonus, "Ambush powered should apply AttackBlockCardBonus(2, 4)");
    }

    #[test]
    fn burning_shield_basic_fire_block_4_plus_modifier() {
        // Burning Shield: Compound(Fire Block 4, ApplyModifier BurningShieldActive{Attack})
        let mut state = setup_game(vec![CARD_BURNING_SHIELD]);
        give_mana(&mut state, ManaColor::Red); // spell cost
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.block, 4);
        assert_eq!(
            state.players[0].combat_accumulator.block_elements.fire, 4
        );
        // BurningShieldActive modifier was applied
        let has_bs = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::BurningShieldActive {
                    mode: mk_types::modifier::BurningShieldMode::Attack,
                    block_value: 4,
                    attack_value: 4,
                }
            )
        });
        assert!(has_bs, "Burning Shield basic should apply BurningShieldActive(Attack)");
    }

    #[test]
    fn burning_shield_powered_destroy_mode_modifier() {
        let mut state = setup_game(vec![CARD_BURNING_SHIELD]);
        give_strong_spell_mana(&mut state, ManaColor::Red);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].combat_accumulator.block, 4);
        let has_bs = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::BurningShieldActive {
                    mode: mk_types::modifier::BurningShieldMode::Destroy,
                    ..
                }
            )
        });
        assert!(has_bs, "Burning Shield powered should apply BurningShieldActive(Destroy)");
    }

    // ---- D. Terrain modifier card tests ----

    #[test]
    fn frost_bridge_basic_swamp_cost_modifier() {
        let mut state = setup_game(vec![CARD_FROST_BRIDGE]);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 2);
        // Swamp TerrainCost modifier with replace_cost=1
        let has_swamp = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Swamp),
                    replace_cost: Some(1),
                    ..
                }
            )
        });
        assert!(has_swamp, "Frost Bridge basic should apply swamp cost modifier");
        // No lake modifier in basic
        let has_lake = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Lake),
                    ..
                }
            )
        });
        assert!(!has_lake, "Frost Bridge basic should NOT apply lake modifier");
    }

    #[test]
    fn frost_bridge_powered_lake_and_swamp_modifiers() {
        let mut state = setup_game(vec![CARD_FROST_BRIDGE]);
        give_mana(&mut state, ManaColor::Blue);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 4);
        let has_lake = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Lake),
                    replace_cost: Some(1),
                    ..
                }
            )
        });
        let has_swamp = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Swamp),
                    replace_cost: Some(1),
                    ..
                }
            )
        });
        assert!(has_lake, "Frost Bridge powered should apply lake modifier");
        assert!(has_swamp, "Frost Bridge powered should apply swamp modifier");
    }

    #[test]
    fn mist_form_basic_all_terrain_modifier() {
        let mut state = setup_game(vec![CARD_MIST_FORM]);
        give_mana(&mut state, ManaColor::Blue); // spell cost
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].move_points, 4);
        let has_all = state.active_modifiers.iter().any(|m| {
            matches!(
                &m.effect,
                ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::All,
                    replace_cost: Some(2),
                    ..
                }
            )
        });
        assert!(has_all, "Mist Form basic should apply all-terrain replace cost 2");
        let has_prohibition = state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::TerrainProhibition { .. })
        });
        assert!(has_prohibition, "Mist Form basic should prohibit hills/mountains");
    }

    #[test]
    fn mist_form_powered_resistances_and_wound_immunity() {
        let mut state = setup_game(vec![CARD_MIST_FORM]);
        give_strong_spell_mana(&mut state, ManaColor::Blue);
        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // Powered Mist Form grants resistances + wound immunity, no move
        assert_eq!(state.players[0].move_points, 0);
        let has_resist = state.active_modifiers.iter().any(|m| {
            matches!(&m.effect, ModifierEffect::GrantResistances { .. })
        });
        assert!(has_resist, "Mist Form powered should grant resistances to units");
        assert!(
            state.players[0].flags.contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE),
            "Mist Form powered should grant wound immunity"
        );
    }

    // ---- E. Crystallize edge cases ----

    #[test]
    fn crystallize_multiple_same_color_auto_resolves() {
        // 3 green tokens → single color available → auto-resolves (no choice)
        let mut state = setup_game(vec![CARD_CRYSTALLIZE]);
        for _ in 0..3 {
            give_mana(&mut state, ManaColor::Green);
        }
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        assert_eq!(state.players[0].crystals.green, 1);
        assert_eq!(state.players[0].pure_mana.len(), 2); // one consumed
    }

    #[test]
    fn crystallize_only_black_mana_skips() {
        // Black mana is not crystallizable → ConvertManaToCrystal skips
        let mut state = setup_game(vec![CARD_CRYSTALLIZE]);
        give_mana(&mut state, ManaColor::Black);
        let result = play_card(&mut state, 0, 0, false, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));
        // No crystal gained, black token still present
        assert_eq!(state.players[0].crystals.red, 0);
        assert_eq!(state.players[0].crystals.blue, 0);
        assert_eq!(state.players[0].crystals.green, 0);
        assert_eq!(state.players[0].crystals.white, 0);
        assert_eq!(state.players[0].pure_mana.len(), 1);
    }

    // ---- F. Terrain movement integration after card play ----

    #[test]
    fn frost_bridge_powered_makes_lake_passable() {
        use crate::movement::evaluate_move_entry;

        let mut state = setup_game(vec![CARD_FROST_BRIDGE]);
        give_mana(&mut state, ManaColor::Blue);
        play_card(&mut state, 0, 0, true, None).unwrap();

        // Set up a lake hex adjacent to player
        let lake_coord = HexCoord { q: 6, r: 5 };
        state.map.hexes.insert(
            lake_coord.key(),
            HexState {
                coord: lake_coord,
                terrain: Terrain::Lake,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let result = evaluate_move_entry(&state, 0, lake_coord);
        assert!(
            result.cost.is_some(),
            "Lake should be passable with Frost Bridge powered"
        );
        assert_eq!(result.cost.unwrap(), 1);
    }

    #[test]
    fn frost_bridge_basic_lake_still_impassable() {
        use crate::movement::evaluate_move_entry;

        let mut state = setup_game(vec![CARD_FROST_BRIDGE]);
        play_card(&mut state, 0, 0, false, None).unwrap(); // basic only

        let lake_coord = HexCoord { q: 6, r: 5 };
        state.map.hexes.insert(
            lake_coord.key(),
            HexState {
                coord: lake_coord,
                terrain: Terrain::Lake,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let result = evaluate_move_entry(&state, 0, lake_coord);
        assert!(
            result.cost.is_none(),
            "Lake should still be impassable with Frost Bridge basic"
        );
    }

    #[test]
    fn mist_form_basic_reduces_forest_to_2() {
        use crate::movement::evaluate_move_entry;

        let mut state = setup_game(vec![CARD_MIST_FORM]);
        give_mana(&mut state, ManaColor::Blue);
        play_card(&mut state, 0, 0, false, None).unwrap();

        let forest_coord = HexCoord { q: 6, r: 5 };
        state.map.hexes.insert(
            forest_coord.key(),
            HexState {
                coord: forest_coord,
                terrain: Terrain::Forest,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let result = evaluate_move_entry(&state, 0, forest_coord);
        assert!(result.cost.is_some());
        assert_eq!(result.cost.unwrap(), 2, "Forest should cost 2 with Mist Form");
    }

    #[test]
    fn mist_form_makes_lake_passable() {
        use crate::movement::evaluate_move_entry;

        let mut state = setup_game(vec![CARD_MIST_FORM]);
        give_mana(&mut state, ManaColor::Blue);
        play_card(&mut state, 0, 0, false, None).unwrap();

        let lake_coord = HexCoord { q: 6, r: 5 };
        state.map.hexes.insert(
            lake_coord.key(),
            HexState {
                coord: lake_coord,
                terrain: Terrain::Lake,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let result = evaluate_move_entry(&state, 0, lake_coord);
        assert!(
            result.cost.is_some(),
            "Lake should be passable with Mist Form"
        );
        assert_eq!(result.cost.unwrap(), 2);
    }

    #[test]
    fn mist_form_prohibits_mountain() {
        use crate::movement::evaluate_move_entry;

        let mut state = setup_game(vec![CARD_MIST_FORM]);
        give_mana(&mut state, ManaColor::Blue);
        play_card(&mut state, 0, 0, false, None).unwrap();

        let mtn_coord = HexCoord { q: 6, r: 5 };
        state.map.hexes.insert(
            mtn_coord.key(),
            HexState {
                coord: mtn_coord,
                terrain: Terrain::Mountain,
                tile_id: TileId::Countryside1,
                site: None,
                rampaging_enemies: Default::default(),
                enemies: Default::default(),
                ruins_token: None,
                shield_tokens: Vec::new(),
            },
        );

        let result = evaluate_move_entry(&state, 0, mtn_coord);
        assert!(
            result.cost.is_none(),
            "Mountain should be impassable with Mist Form (prohibited terrain)"
        );
    }

    // ---- E. Sideways bonus consumption tests ----

    fn push_attack_block_bonus(
        state: &mut GameState,
        player_idx: usize,
        attack_bonus: i32,
        block_bonus: i32,
        ranged_siege_attack_bonus: Option<i32>,
    ) {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let pid = state.players[player_idx].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("attack_block_bonus_mod"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_AMBUSH),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::AttackBlockCardBonus {
                attack_bonus,
                block_bonus,
                ranged_siege_attack_bonus,
            },
            created_at_round: state.round,
            created_by_player_id: pid,
        });
    }

    fn push_movement_bonus(
        state: &mut GameState,
        player_idx: usize,
        amount: i32,
        remaining: Option<u32>,
    ) {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let pid = state.players[player_idx].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("movement_bonus_mod"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_PATH_FINDING),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::MovementCardBonus { amount, remaining },
            created_at_round: state.round,
            created_by_player_id: pid,
        });
    }

    #[test]
    fn sideways_attack_consumes_attack_block_bonus() {
        let mut state = setup_game(vec![CARD_MARCH]);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        push_attack_block_bonus(&mut state, 0, 1, 2, None);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Attack).unwrap();

        // Base sideways value 1 + attack_bonus 1 = 2 physical attack
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 2);
        assert_eq!(state.players[0].combat_accumulator.attack.normal_elements.physical, 2);
        // Modifier consumed
        assert!(!state.active_modifiers.iter().any(|m|
            matches!(&m.effect, ModifierEffect::AttackBlockCardBonus { .. })
        ));
    }

    #[test]
    fn sideways_block_consumes_attack_block_bonus() {
        let mut state = setup_game(vec![CARD_MARCH]);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        push_attack_block_bonus(&mut state, 0, 1, 2, None);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Block).unwrap();

        // Base sideways value 1 + block_bonus 2 = 3 physical block
        assert_eq!(state.players[0].combat_accumulator.block, 3);
        assert_eq!(state.players[0].combat_accumulator.block_elements.physical, 3);
        // Modifier consumed
        assert!(!state.active_modifiers.iter().any(|m|
            matches!(&m.effect, ModifierEffect::AttackBlockCardBonus { .. })
        ));
    }

    #[test]
    fn sideways_move_does_not_consume_attack_block_bonus() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.round_phase = RoundPhase::PlayerTurns;
        push_attack_block_bonus(&mut state, 0, 1, 2, None);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();

        // Base sideways value 1 (no movement bonus active)
        assert_eq!(state.players[0].move_points, 1);
        // AttackBlockCardBonus NOT consumed (only for attack/block)
        assert!(state.active_modifiers.iter().any(|m|
            matches!(&m.effect, ModifierEffect::AttackBlockCardBonus { .. })
        ));
    }

    #[test]
    fn sideways_attack_uses_ranged_siege_bonus_in_ranged_phase() {
        let mut state = setup_game(vec![CARD_MARCH]);
        setup_combat_with_enemies(&mut state, &[ENEMY_PROWLERS]);
        // ranged_siege_attack_bonus=3 vs normal attack_bonus=1
        push_attack_block_bonus(&mut state, 0, 1, 2, Some(3));

        // Combat is in RangedSiege phase by default from setup_combat_with_enemies
        assert_eq!(state.combat.as_ref().unwrap().phase, CombatPhase::RangedSiege);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Attack).unwrap();

        // Base 1 + ranged_siege_attack_bonus 3 = 4
        assert_eq!(state.players[0].combat_accumulator.attack.normal, 4);
    }

    #[test]
    fn sideways_move_consumes_movement_bonus() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.round_phase = RoundPhase::PlayerTurns;
        push_movement_bonus(&mut state, 0, 2, Some(1));

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();

        // Base 1 + movement_bonus 2 = 3
        assert_eq!(state.players[0].move_points, 3);
        // Finite one-shot modifier consumed
        assert!(!state.active_modifiers.iter().any(|m|
            matches!(&m.effect, ModifierEffect::MovementCardBonus { .. })
        ));
    }

    #[test]
    fn sideways_move_preserves_unlimited_movement_bonus() {
        let mut state = setup_game(vec![CARD_MARCH, CARD_STAMINA]);
        state.round_phase = RoundPhase::PlayerTurns;
        push_movement_bonus(&mut state, 0, 2, None);

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        assert_eq!(state.players[0].move_points, 3);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::MovementCardBonus {
                amount: 2,
                remaining: None,
            }
        )));

        play_card_sideways(&mut state, 0, 0, SidewaysAs::Move).unwrap();
        assert_eq!(state.players[0].move_points, 6);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::MovementCardBonus {
                amount: 2,
                remaining: None,
            }
        )));
    }

    #[test]
    fn movement_bonus_stacks_and_decrements_finite_remaining() {
        let mut state = setup_game(vec![CARD_MARCH, CARD_STAMINA, CARD_SWIFTNESS]);
        state.round_phase = RoundPhase::PlayerTurns;
        push_movement_bonus(&mut state, 0, 1, Some(2));
        push_movement_bonus(&mut state, 0, 2, None);

        // 1st Move: 2 + (1 + 2) = 5; finite modifier decrements 2 -> 1.
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 5);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::MovementCardBonus {
                amount: 1,
                remaining: Some(1),
            }
        )));

        // 2nd Move: 2 + (1 + 2) = 5 (total 10); finite modifier removed.
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 10);
        assert!(!state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::MovementCardBonus {
                remaining: Some(_),
                ..
            }
        )));

        // 3rd Move: 2 + 2 = 4 (total 14); unlimited modifier persists.
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 14);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::MovementCardBonus {
                amount: 2,
                remaining: None,
            }
        )));
    }

    #[test]
    fn movement_bonus_ignores_zero_amount_zero_remaining_and_other_player() {
        use mk_types::ids::ModifierId;
        use mk_types::modifier::*;

        let mut state = setup_game(vec![CARD_MARCH]);
        state.round_phase = RoundPhase::PlayerTurns;
        push_movement_bonus(&mut state, 0, 0, Some(1));
        push_movement_bonus(&mut state, 0, 3, Some(0));
        let other_pid = mk_types::ids::PlayerId::from("other_player");
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("other_player_move_bonus"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_WOLFHAWK_TIRELESSNESS),
                player_id: other_pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::MovementCardBonus {
                amount: 5,
                remaining: Some(1),
            },
            created_at_round: state.round,
            created_by_player_id: other_pid,
        });

        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 2);
        assert_eq!(
            state
                .active_modifiers
                .iter()
                .filter(|m| matches!(&m.effect, ModifierEffect::MovementCardBonus { .. }))
                .count(),
            3
        );
    }

    #[test]
    fn gain_move_skips_bonus_when_zero_or_no_source_card() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.round_phase = RoundPhase::PlayerTurns;
        push_movement_bonus(&mut state, 0, 1, Some(1));

        let mut queue = crate::effect_queue::EffectQueue::new();
        queue.push(
            CardEffect::GainMove { amount: 0 },
            Some(CardId::from(CARD_MARCH)),
        );
        queue.push(CardEffect::GainMove { amount: 2 }, None);
        queue.drain_with_undo(&mut state, 0, None);

        assert_eq!(state.players[0].move_points, 2);
        assert!(state.active_modifiers.iter().any(|m| matches!(
            &m.effect,
            ModifierEffect::MovementCardBonus {
                amount: 1,
                remaining: Some(1),
            }
        )));
    }

    // =========================================================================
    // Step 4: AllowGoldAtNight / AllowBlackAtDay mana override tests
    // =========================================================================

    #[test]
    fn non_depleted_die_always_available() {
        let state = setup_game(vec![CARD_MARCH]);
        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("die_1"),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        };
        assert!(is_die_available_with_overrides(&die, &state, 0));
    }

    #[test]
    fn depleted_gold_die_unavailable_without_override() {
        let state = setup_game(vec![CARD_MARCH]);
        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("die_1"),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        };
        assert!(!is_die_available_with_overrides(&die, &state, 0));
    }

    #[test]
    fn depleted_gold_die_available_with_allow_gold_at_night() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("rule_1"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_AMULET_OF_THE_SUN),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowGoldAtNight,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("die_1"),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        };
        assert!(is_die_available_with_overrides(&die, &state, 0));
    }

    #[test]
    fn depleted_black_die_available_with_allow_black_at_day() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("rule_1"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_AMULET_OF_DARKNESS),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowBlackAtDay,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("die_1"),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        };
        assert!(is_die_available_with_overrides(&die, &state, 0));
    }

    #[test]
    fn depleted_red_die_never_available_with_override() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;
        let mut state = setup_game(vec![CARD_MARCH]);
        let pid = state.players[0].id.clone();
        // AllowGoldAtNight doesn't help a Red die
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("rule_1"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_AMULET_OF_THE_SUN),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowGoldAtNight,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });
        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("die_1"),
            color: ManaColor::Red,
            is_depleted: true,
            taken_by_player_id: None,
        };
        assert!(!is_die_available_with_overrides(&die, &state, 0));
    }

    // =========================================================================
    // Cross-system: destroy_on_powered timing
    // =========================================================================

    #[test]
    fn destroy_on_powered_removes_from_play_area() {
        let mut state = setup_game(vec![CARD_RUBY_RING]);
        // ruby_ring is free-powered (no mana required)

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));

        // Card should NOT be in play area (destroyed)
        assert!(
            !state.players[0].play_area.iter().any(|c| c.as_str() == CARD_RUBY_RING),
            "Destroyed artifact should not be in play_area"
        );
        // Card should be in removed_cards
        assert!(
            state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_RUBY_RING),
            "Destroyed artifact should be in removed_cards"
        );
    }

    #[test]
    fn destroy_on_powered_modifier_persists_after_destruction() {
        use mk_types::modifier::ModifierEffect;

        let mut state = setup_game(vec![CARD_RUBY_RING]);
        // ruby_ring is free-powered (no mana required)

        play_card(&mut state, 0, 0, true, None).unwrap();

        // ruby_ring powered creates EndlessMana modifier (Turn duration)
        // Even though the card is destroyed, the modifier should persist
        assert!(
            state.active_modifiers.iter().any(|m|
                matches!(&m.effect, ModifierEffect::EndlessMana { .. })
            ),
            "EndlessMana modifier should persist after card destruction"
        );
        // Card is in removed_cards
        assert!(
            state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_RUBY_RING),
            "Card should be destroyed"
        );
    }

    #[test]
    fn mysterious_box_powered_destroy_then_end_turn_cleanup() {
        use mk_types::state::MysteriousBoxState;
        use mk_types::state::MysteriousBoxUsage;

        let mut state = setup_game(vec![CARD_MYSTERIOUS_BOX]);
        // Set up mysterious box state as Powered (simulates the usage tracking)
        state.players[0].mysterious_box_state = Some(MysteriousBoxState {
            revealed_artifact_id: CardId::from(CARD_RUBY_RING),
            used_as: MysteriousBoxUsage::Powered,
            played_card_from_hand_before_play: true,
        });
        // Card is in play_area (as it would be after being played)
        state.players[0].play_area.push(CardId::from(CARD_MYSTERIOUS_BOX));

        // Mark card played to satisfy end_turn minimum requirement
        state.players[0].flags.insert(PlayerFlags::PLAYED_CARD_FROM_HAND_THIS_TURN);
        // Add deck for draw
        state.players[0].deck = (0..5).map(|i| CardId::from(format!("c{}", i))).collect();

        // End turn — apply_mysterious_box_cleanup should handle Powered:
        // move mysterious_box from play_area to removed_cards
        let result = crate::end_turn::end_turn(&mut state, 0);
        assert!(result.is_ok(), "End turn should not panic");

        // mysterious_box_state should be cleared
        assert!(state.players[0].mysterious_box_state.is_none());
        // Card should be in removed_cards
        assert!(
            state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Mysterious box should be in removed_cards after powered end-turn cleanup"
        );
        // Not in play_area
        assert!(
            !state.players[0].play_area.iter().any(|c| c.as_str() == CARD_MYSTERIOUS_BOX),
            "Mysterious box should not be in play_area"
        );
    }

    // =========================================================================
    // Cross-system: Amulet mana override (night/day rules)
    // =========================================================================

    #[test]
    fn allow_gold_at_night_makes_gold_die_available() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = setup_game(vec![CARD_MARCH]);
        state.time_of_day = TimeOfDay::Night;
        let pid = state.players[0].id.clone();

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("sun_amulet"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_AMULET_OF_THE_SUN),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowGoldAtNight,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("gold_die"),
            color: ManaColor::Gold,
            is_depleted: true, // depleted at night
            taken_by_player_id: None,
        };
        assert!(
            is_die_available_with_overrides(&die, &state, 0),
            "Gold die should be available at night with AllowGoldAtNight"
        );
    }

    #[test]
    fn allow_black_at_day_makes_black_die_available() {
        use mk_types::modifier::*;
        use mk_types::ids::ModifierId;

        let mut state = setup_game(vec![CARD_MARCH]);
        state.time_of_day = TimeOfDay::Day;
        let pid = state.players[0].id.clone();

        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from("dark_amulet"),
            source: ModifierSource::Card {
                card_id: CardId::from(CARD_AMULET_OF_DARKNESS),
                player_id: pid.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowBlackAtDay,
            },
            created_at_round: 1,
            created_by_player_id: pid,
        });

        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("black_die"),
            color: ManaColor::Black,
            is_depleted: true, // depleted at day
            taken_by_player_id: None,
        };
        assert!(
            is_die_available_with_overrides(&die, &state, 0),
            "Black die should be available at day with AllowBlackAtDay"
        );
    }

    #[test]
    fn no_override_gold_die_stays_depleted_at_night() {
        let mut state = setup_game(vec![CARD_MARCH]);
        state.time_of_day = TimeOfDay::Night;
        // No override active

        let die = SourceDie {
            id: mk_types::ids::SourceDieId::from("gold_die"),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        };
        assert!(
            !is_die_available_with_overrides(&die, &state, 0),
            "Gold die should stay depleted at night without override"
        );
    }

    // =========================================================================
    // Free-powered artifacts (no mana required)
    // =========================================================================

    #[test]
    fn tirelessness_basic_buffs_only_next_move_card() {
        let mut state = setup_game(vec![CARD_WOLFHAWK_TIRELESSNESS, CARD_MARCH, CARD_STAMINA]);
        state.round_phase = RoundPhase::PlayerTurns;

        // Tirelessness Basic: Move 2, next Move-providing card gets +1 this turn.
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 2);

        // March Basic: 2 + 1 bonus = 3 (total 5).
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 5);

        // Stamina Basic: bonus already consumed -> +2 (total 7).
        play_card(&mut state, 0, 0, false, None).unwrap();
        assert_eq!(state.players[0].move_points, 7);
    }

    #[test]
    fn artifact_free_powered_play_without_mana() {
        let mut state = setup_game(vec![CARD_RUBY_RING]);
        // No mana available at all — dice cleared in setup_game, no tokens given

        let result = play_card(&mut state, 0, 0, true, None).unwrap();
        assert!(matches!(result, CardPlayResult::Complete));

        // Card destroyed (moved to removed_cards)
        assert!(
            state.players[0].removed_cards.iter().any(|c| c.as_str() == CARD_RUBY_RING),
            "Free-powered artifact should be destroyed"
        );
        assert!(
            !state.players[0].play_area.iter().any(|c| c.as_str() == CARD_RUBY_RING),
            "Free-powered artifact should not remain in play area"
        );
    }

    #[test]
    fn artifact_free_powered_play_does_not_consume_mana() {
        let mut state = setup_game(vec![CARD_RUBY_RING]);
        give_mana(&mut state, ManaColor::Red);
        let initial_mana_count = state.players[0].pure_mana.len();

        play_card(&mut state, 0, 0, true, None).unwrap();

        // Mana should NOT be consumed
        assert_eq!(
            state.players[0].pure_mana.len(),
            initial_mana_count,
            "Free-powered play should not consume mana"
        );
    }
}
