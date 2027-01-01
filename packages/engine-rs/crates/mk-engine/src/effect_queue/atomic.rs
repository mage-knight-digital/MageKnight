//! Atomic effect handlers — simple state mutations.

use mk_data::cards::{CARD_SPACE_BENDING, CARD_WOUND};
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::CardId;
use mk_types::modifier::*;
use mk_types::state::*;

use crate::undo::UndoStack;
use crate::unit_eligibility::{heal_unit_target_indices, ready_unit_target_indices};

use mk_types::pending::{ChoiceResolution, ManaOverloadTarget};

use super::{ResolveResult, MAX_REPUTATION, MIN_REPUTATION};
use super::utils::*;

// =============================================================================
// Spell effect stubs (hero basic action cards — to be fully implemented)
// =============================================================================

// =============================================================================
// Atomic effect handlers
// =============================================================================

fn record_mana_overload_target(
    state: &mut GameState,
    player_idx: usize,
    target: ManaOverloadTarget,
) {
    if let Some(mo) = state.players[player_idx].pending.mana_overload.as_mut() {
        if !mo.targets.contains(&target) {
            mo.targets.push(target);
        }
    }
}

pub(super) fn apply_card_bonused_attack(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
    source_card_id: Option<&CardId>,
) -> Element {
    let bonus = if source_card_id.is_some() {
        crate::card_play::consume_attack_card_bonus(state, player_idx)
    } else {
        0
    };
    let total_amount = amount + bonus;
    let effective_element = crate::combat::apply_attack_with_modifiers(
        state,
        player_idx,
        total_amount,
        combat_type,
        element,
    );
    if total_amount > 0 {
        record_mana_overload_target(
            state,
            player_idx,
            ManaOverloadTarget::Attack {
                combat_type,
                element: effective_element,
            },
        );
    }
    effective_element
}

fn add_block_to_accumulator(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    element: Element,
) {
    let acc = &mut state.players[player_idx].combat_accumulator;
    acc.block += amount;
    crate::combat::add_to_elemental(&mut acc.block_elements, element, amount);
}

/// Apply Mana Overload's +4 bonus to a single resolved target without re-recording
/// or re-entering `BowAttackTransformation`.
pub(super) fn apply_mana_overload_target(
    state: &mut GameState,
    player_idx: usize,
    target: ManaOverloadTarget,
) {
    let bonus = crate::skills::skills_interactive::MANA_OVERLOAD_BONUS;
    match target {
        ManaOverloadTarget::Move => {
            state.players[player_idx].move_points += bonus;
        }
        ManaOverloadTarget::Influence => {
            state.players[player_idx].influence_points += bonus;
        }
        ManaOverloadTarget::Attack {
            combat_type,
            element,
        } => {
            if crate::pvp::is_in_any_combat(state) {
                crate::combat::apply_attack_with_modifiers(
                    state,
                    player_idx,
                    bonus,
                    combat_type,
                    element,
                );
            }
        }
        ManaOverloadTarget::Block { element } => {
            if crate::pvp::is_in_any_combat(state) {
                add_block_to_accumulator(state, player_idx, bonus, element);
            }
        }
    }
}

pub(super) fn apply_gain_move(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    source_card_id: Option<&CardId>,
    movement_bonus_applied: &mut bool,
) -> ResolveResult {
    let bonus = if amount > 0 && source_card_id.is_some() && !*movement_bonus_applied {
        let applied = crate::card_play::consume_movement_card_bonus(state, player_idx);
        if applied > 0 {
            *movement_bonus_applied = true;
        }
        applied
    } else {
        0
    };
    let total = amount + bonus;
    state.players[player_idx].move_points += total;
    if total > 0 {
        record_mana_overload_target(state, player_idx, ManaOverloadTarget::Move);
    }
    ResolveResult::Applied
}

pub(super) fn apply_gain_influence(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
) -> ResolveResult {
    state.players[player_idx].influence_points += amount;
    if amount > 0 {
        record_mana_overload_target(state, player_idx, ManaOverloadTarget::Influence);
    }
    ResolveResult::Applied
}

/// Preview the combined element from all active `SingleCardElement` modifiers
/// (*Fire Gem* / *Ice Shard*) for `player_idx` without consuming them.
fn peek_single_card_elements(
    state: &GameState,
    player_idx: usize,
    base_element: Element,
    source_card_id: Option<&CardId>,
) -> Element {
    if !super::card_queries::is_eligible_single_action_card_source(state, player_idx, source_card_id)
    {
        return base_element;
    }
    let player_id = &state.players[player_idx].id;
    crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .fold(base_element, |effective, m| match m.effect {
        ModifierEffect::SingleCardElement { element } => {
            crate::combat::combine_elements(effective, element)
        }
        _ => effective,
    })
}

/// Consume all active `SingleCardElement` modifiers (*Fire Gem* / *Ice Shard*) for
/// `player_idx` and combine them into `base_element`.
fn consume_single_card_elements(
    state: &mut GameState,
    player_idx: usize,
    base_element: Element,
    source_card_id: Option<&CardId>,
) -> Element {
    if !super::card_queries::is_eligible_single_action_card_source(state, player_idx, source_card_id)
    {
        return base_element;
    }
    let effective = peek_single_card_elements(state, player_idx, base_element, source_card_id);
    let player_id = state.players[player_idx].id.clone();
    state.active_modifiers.retain(|m| {
        !(crate::modifiers::modifier_applies_to_player(m, &player_id)
            && matches!(m.effect, ModifierEffect::SingleCardElement { .. }))
    });
    effective
}

/// Consume `SingleCardRanged` (*Ghostly Elixir*) when a single Action card emits a Melee attack.
fn consume_single_card_ranged(
    state: &mut GameState,
    player_idx: usize,
    combat_type: CombatType,
    source_card_id: Option<&CardId>,
) -> CombatType {
    if combat_type != CombatType::Melee
        || !super::card_queries::is_eligible_single_action_card_source(
            state,
            player_idx,
            source_card_id,
        )
    {
        return combat_type;
    }
    let player_id = state.players[player_idx].id.clone();
    if let Some(pos) = state.active_modifiers.iter().position(|m| {
        crate::modifiers::modifier_applies_to_player(m, &player_id)
            && matches!(m.effect, ModifierEffect::SingleCardRanged)
    }) {
        state.active_modifiers.remove(pos);
        CombatType::Ranged
    } else {
        combat_type
    }
}

/// Outcome of applying a `GainAttack` effect, preserving the effective combat type
/// and element after single-card modifiers (`SingleCardRanged`, `SingleCardElement`).
pub(super) struct GainAttackOutcome {
    pub result: ResolveResult,
    pub effective_combat_type: CombatType,
    pub effective_element: Element,
}

pub(super) fn apply_gain_attack(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    apply_gain_attack_with_outcome(state, player_idx, amount, combat_type, element, source_card_id)
        .result
}

/// Build Bow of Starsdawn (powered) transformation options when active in
/// `RangedSiege` or `Attack` (covering PvP `RangedSiege` and `Melee`).
///
/// - Ranged `amount` -> `[Ranged(amount * 2), Siege(amount)]`
/// - Siege `amount` -> `[Siege(amount), Ranged(amount * 2)]`
pub(crate) fn bow_transformation_options(
    state: &GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
) -> Option<Vec<CardEffect>> {
    if !matches!(combat_type, CombatType::Ranged | CombatType::Siege)
        || !matches!(
            crate::pvp::combat_phase_for_state(state),
            Some(CombatPhase::RangedSiege | CombatPhase::Attack)
        )
    {
        return None;
    }
    let player_id = &state.players[player_idx].id;
    let has_bow = crate::modifiers::modifiers_for(
        &state.active_modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| matches!(&m.effect, ModifierEffect::BowAttackTransformation));
    if !has_bow {
        return None;
    }
    let (opt0, opt1) = match combat_type {
        CombatType::Ranged => (
            CardEffect::GainAttackBowResolved {
                amount: amount * 2,
                combat_type: CombatType::Ranged,
                element,
            },
            CardEffect::GainAttackBowResolved {
                amount,
                combat_type: CombatType::Siege,
                element,
            },
        ),
        CombatType::Siege => (
            CardEffect::GainAttackBowResolved {
                amount,
                combat_type: CombatType::Siege,
                element,
            },
            CardEffect::GainAttackBowResolved {
                amount: amount * 2,
                combat_type: CombatType::Ranged,
                element,
            },
        ),
        _ => unreachable!(),
    };
    Some(vec![opt0, opt1])
}

pub(super) fn apply_gain_attack_with_outcome(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
    source_card_id: Option<&CardId>,
) -> GainAttackOutcome {
    // Attack only applies in combat
    if !crate::pvp::is_in_any_combat(state) {
        return GainAttackOutcome {
            result: ResolveResult::Skipped,
            effective_combat_type: combat_type,
            effective_element: element,
        };
    }

    let combat_type = consume_single_card_ranged(state, player_idx, combat_type, source_card_id);
    let element = consume_single_card_elements(state, player_idx, element, source_card_id);

    if let Some(options) =
        bow_transformation_options(state, player_idx, amount, combat_type, element)
    {
        let player_id = &state.players[player_idx].id;
        let effective_element = if crate::combat::has_transform_attacks_cold_fire(state, player_id)
        {
            Element::ColdFire
        } else {
            element
        };
        return GainAttackOutcome {
            result: ResolveResult::NeedsChoice(options),
            effective_combat_type: combat_type,
            effective_element,
        };
    }

    let effective_element =
        apply_card_bonused_attack(state, player_idx, amount, combat_type, element, source_card_id);
    GainAttackOutcome {
        result: ResolveResult::Applied,
        effective_combat_type: combat_type,
        effective_element,
    }
}

/// Apply a resolved bow attack transformation choice — writes directly to accumulator
/// without re-checking BowAttackTransformation (prevents re-entry).
pub(super) fn apply_gain_attack_bow_resolved(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    combat_type: CombatType,
    element: Element,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    if !crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }

    let effective_element =
        apply_card_bonused_attack(state, player_idx, amount, combat_type, element, source_card_id);
    // Keep any AttackDefeatFameTracker registered before the Bow choice in sync with
    // the chosen pool (Ranged 2x vs Siege 1x) and effective element.
    update_bow_resolved_defeat_tracker(
        &mut state.players[player_idx],
        source_card_id,
        amount,
        combat_type,
        effective_element,
    );
    ResolveResult::Applied
}

fn update_bow_resolved_defeat_tracker(
    player: &mut PlayerState,
    source_card_id: Option<&CardId>,
    amount: u32,
    combat_type: CombatType,
    effective_element: Element,
) {
    for deferred in player.pending.deferred.iter_mut().rev() {
        if let mk_types::pending::DeferredPending::AttackDefeatFame(trackers) = deferred {
            if let Some(tracker) = trackers.iter_mut().rev().find(|t| {
                t.source_card_id.as_ref() == source_card_id
                    && matches!(t.attack_type, CombatType::Ranged | CombatType::Siege)
                    && (t.amount == amount || t.amount.saturating_mul(2) == amount)
            }) {
                tracker.attack_type = combat_type;
                tracker.amount = amount;
                tracker.remaining = amount;
                tracker.element = AttackElement::from(effective_element);
                return;
            }
        }
    }
}

pub(super) fn apply_gain_block(
    state: &mut GameState,
    player_idx: usize,
    amount: u32,
    element: Element,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    // Block only applies in combat
    if !crate::pvp::is_in_any_combat(state) {
        return ResolveResult::Skipped;
    }

    let element = consume_single_card_elements(state, player_idx, element, source_card_id);
    add_block_to_accumulator(state, player_idx, amount, element);
    if amount > 0 {
        record_mana_overload_target(state, player_idx, ManaOverloadTarget::Block { element });
    }
    ResolveResult::Applied
}

/// Remove up to `max_count` wound cards from `hand` and return the count removed.
pub(super) fn remove_hand_wounds(hand: &mut Vec<CardId>, max_count: u32) -> u32 {
    let mut removed = 0u32;
    hand.retain(|c| {
        if removed < max_count && c.as_str() == CARD_WOUND {
            removed += 1;
            false
        } else {
            true
        }
    });
    removed
}

/// Remove up to `amount` wounds from `player.hand`, record them in
/// `wounds_healed_from_hand_this_turn`, optionally convert unused healing into
/// `healing_points`, and return the number of wounds removed.
pub(crate) fn remove_wounds_from_hand(
    player: &mut PlayerState,
    amount: u32,
    add_overflow_to_healing_points: bool,
) -> u32 {
    let healed = remove_hand_wounds(&mut player.hand, amount);
    if add_overflow_to_healing_points {
        player.healing_points += amount.saturating_sub(healed);
    }
    player.wounds_healed_from_hand_this_turn += healed;
    healed
}

/// Draw 1 card per healed wound for direct (non-effect-queue) healing paths when
/// powered Golden Grail (`GoldenGrailDrawOnHeal`) is active.
pub(crate) fn apply_golden_grail_draw_on_heal_direct(
    state: &mut GameState,
    player_idx: usize,
    healed: u32,
    mut undo_stack: Option<&mut UndoStack>,
) {
    if healed > 0
        && has_golden_grail_draw_on_heal(&state.active_modifiers, &state.players[player_idx].id)
    {
        apply_draw_cards(state, player_idx, healed, &mut undo_stack);
    }
}

pub(super) fn apply_gain_healing(state: &mut GameState, player_idx: usize, amount: u32) -> ResolveResult {
    // When an allowed wounded unit exists, bank Healing points so the player can
    // allocate freely between hero Wounds and wounded Units (or pool across sources).
    if crate::unit_eligibility::has_allowed_wounded_unit(state, player_idx) {
        state.players[player_idx].healing_points += amount;
        return ResolveResult::Applied;
    }

    let healed = remove_wounds_from_hand(&mut state.players[player_idx], amount, true);

    // Hook: Golden Grail modifiers
    if healed > 0 {
        // GoldenGrailFameTracking: +1 fame per wound healed (up to remaining limit)
        apply_golden_grail_fame(state, player_idx, healed);

        // GoldenGrailDrawOnHeal: draw 1 card per wound healed
        if has_golden_grail_draw_on_heal(&state.active_modifiers, &state.players[player_idx].id) {
            return ResolveResult::Decomposed(vec![CardEffect::DrawCards { count: healed }]);
        }
    }

    ResolveResult::Applied
}

/// Consume GoldenGrailFameTracking modifiers applicable to `player_id` and return total fame awarded.
fn consume_golden_grail_fame(
    modifiers: &mut Vec<ActiveModifier>,
    player_id: &mk_types::ids::PlayerId,
    healed: u32,
) -> u32 {
    if healed == 0 {
        return 0;
    }
    let mut remaining_healed = healed;
    let mut total_fame = 0;
    while remaining_healed > 0 {
        let mod_idx = modifiers.iter().position(|m| {
            crate::modifiers::modifier_applies_to_player(m, player_id)
                && matches!(&m.effect, ModifierEffect::GoldenGrailFameTracking { .. })
        });
        let Some(idx) = mod_idx else { break };
        let remaining = match &modifiers[idx].effect {
            ModifierEffect::GoldenGrailFameTracking {
                remaining_healing_points,
            } => *remaining_healing_points,
            _ => break,
        };
        let fame_awarded = remaining_healed.min(remaining);
        let new_remaining = remaining - fame_awarded;
        total_fame += fame_awarded;
        remaining_healed -= fame_awarded;
        if new_remaining == 0 {
            modifiers.remove(idx);
        } else if let ModifierEffect::GoldenGrailFameTracking {
            ref mut remaining_healing_points,
        } = modifiers[idx].effect
        {
            *remaining_healing_points = new_remaining;
        }
    }
    total_fame
}

/// Consume active `GoldenGrailFameTracking` modifiers for `player_idx` and award Fame.
pub(crate) fn apply_golden_grail_fame(state: &mut GameState, player_idx: usize, amount: u32) {
    if amount == 0 {
        return;
    }
    let player_id = state.players[player_idx].id.clone();
    let fame_bonus = consume_golden_grail_fame(&mut state.active_modifiers, &player_id, amount);
    if fame_bonus > 0 {
        crate::fame::award_fame(state, player_idx, fame_bonus);
    }
}

/// Check if GoldenGrailDrawOnHeal modifier is active for the given player.
fn has_golden_grail_draw_on_heal(
    modifiers: &[ActiveModifier],
    player_id: &mk_types::ids::PlayerId,
) -> bool {
    crate::modifiers::modifiers_for(
        modifiers,
        crate::modifiers::ModifierTarget::Player(player_id),
    )
    .any(|m| matches!(&m.effect, ModifierEffect::GoldenGrailDrawOnHeal))
}

pub(super) fn apply_gain_mana(
    state: &mut GameState,
    player_idx: usize,
    color: ManaColor,
    amount: u32,
) -> ResolveResult {
    let player = &mut state.players[player_idx];
    for _ in 0..amount {
        player.pure_mana.push(ManaToken {
            color,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
    }
    ResolveResult::Applied
}

pub(super) fn apply_draw_cards(
    state: &mut GameState,
    player_idx: usize,
    count: u32,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    let player = &mut state.players[player_idx];
    let actual_draw = (count as usize).min(player.deck.len());
    let drawn: Vec<CardId> = player.deck.drain(..actual_draw).collect();
    player.hand.extend(drawn);
    if actual_draw > 0 {
        if let Some(stack) = undo.as_mut() {
            stack.set_checkpoint();
        }
    }
    ResolveResult::Applied
}

pub(super) fn apply_gain_crystal(
    state: &mut GameState,
    player_idx: usize,
    color: Option<BasicManaColor>,
) -> ResolveResult {
    match color {
        Some(c) => {
            gain_crystal_color(state, player_idx, c);
            ResolveResult::Applied
        }
        None => {
            // Player must choose which crystal color to gain.
            // Build choice options: one per basic color.
            let options: Vec<CardEffect> = [
                BasicManaColor::Red,
                BasicManaColor::Blue,
                BasicManaColor::Green,
                BasicManaColor::White,
            ]
            .iter()
            .map(|&c| CardEffect::GainCrystal { color: Some(c) })
            .collect();
            ResolveResult::NeedsChoice(options)
        }
    }
}


pub(crate) fn change_reputation(player: &mut PlayerState, amount: i32) {
    player.reputation = i32::from(player.reputation)
        .saturating_add(amount)
        .clamp(i32::from(MIN_REPUTATION), i32::from(MAX_REPUTATION)) as i8;
}

/// Place wounds after the caller resolves any applicable prevention.
pub(crate) fn add_wounds_to_hand(player: &mut PlayerState, count: u32) {
    player.hand.extend(
        std::iter::repeat_with(|| CardId::from(CARD_WOUND)).take(count as usize),
    );
}

/// Apply `count` non-enemy spell wounds directly to `player_idx`'s hand.
///
/// - Never consumes or is blocked by Veil of Mist (`WOUND_IMMUNITY_ACTIVE`).
/// - When `respect_cloak` is true and the player is a participant in active combat
///   (`combat` or `pvp_combat`), each active Cloak of Shielding (`IgnoreNextWound`)
///   absorbs 1 wound.
/// - Increments `wounds_received_this_turn.hand` and decrements `wound_pile_count`.
/// - Updates combat/PvP `wounds_to_hand_by_player` (and `combat.wounds_this_combat`)
///   and checks Knockout (discarding non-wounds from hand and checkpointing undo on
///   newly triggered Knockout when combat wounds reach printed hand limit).
/// - Triggers `RushOfAdrenalineActive` for the wounds actually added to hand.
///
/// Returns the number of wounds actually added to hand.
pub(crate) fn apply_non_enemy_spell_wound(
    state: &mut GameState,
    player_idx: usize,
    count: u32,
    respect_cloak: bool,
    mut undo: Option<&mut UndoStack>,
) -> u32 {
    if count == 0 {
        return 0;
    }
    let player_id = state.players[player_idx].id.clone();
    let is_turn_owner = crate::legal_actions::turn_owner_player_id(state) == Some(&player_id);
    let in_pve_combat = state.combat.as_deref().is_some_and(|combat| {
        if !combat.cooperative_participants.is_empty() {
            combat.cooperative_participants.contains(&player_id)
        } else {
            is_turn_owner
        }
    });
    let in_pvp_combat = state
        .pvp_combat
        .as_deref()
        .is_some_and(|pvp| pvp.aggressor_idx == player_idx || pvp.defender_idx == player_idx);

    let applied = if respect_cloak && (in_pve_combat || in_pvp_combat) {
        let mut taken = 0u32;
        for _ in 0..count {
            if let Some(mod_id) = crate::combat_resolution::find_ignore_next_wound_modifier(
                &state.active_modifiers,
                &player_id,
            ) {
                state.active_modifiers.retain(|m| m.id != mod_id);
            } else {
                taken += 1;
            }
        }
        taken
    } else {
        count
    };

    if applied == 0 {
        return 0;
    }

    add_wounds_to_hand(&mut state.players[player_idx], applied);
    state.players[player_idx].wounds_received_this_turn.hand += applied;
    super::record_non_enemy_combat_hand_wound(state, player_idx);
    if let Some(ref mut pile) = state.wound_pile_count {
        *pile = pile.saturating_sub(applied);
    }

    let wounds_to_hand = if in_pve_combat {
        state.combat.as_deref_mut().map(|combat| {
            if is_turn_owner {
                combat.wounds_this_combat += applied;
            }
            combat.wounds_added_to_hand_this_combat = true;
            let entry = combat
                .wounds_to_hand_by_player
                .entry(player_id.clone())
                .or_insert(0);
            *entry += applied;
            *entry
        })
    } else if in_pvp_combat {
        state.pvp_combat.as_deref_mut().map(|pvp| {
            let entry = pvp
                .wounds_to_hand_by_player
                .entry(player_id.clone())
                .or_insert(0);
            *entry += applied;
            *entry
        })
    } else {
        None
    };

    if let Some(total) = wounds_to_hand {
        let player = &mut state.players[player_idx];
        if crate::combat_resolution::is_knockout_triggered(
            total,
            crate::combat_resolution::printed_hand_limit(player),
        ) {
            let was_knocked_out = player.flags.contains(PlayerFlags::KNOCKED_OUT);
            player.flags.insert(PlayerFlags::KNOCKED_OUT);
            if !was_knocked_out {
                crate::action_pipeline::discard_non_wounds_from_hand(player);
                if let Some(stack) = undo.as_deref_mut() {
                    stack.set_checkpoint();
                }
            }
        }
    }

    super::advanced_actions::process_rush_of_adrenaline_on_wound(
        state,
        player_idx,
        applied,
        undo,
    );
    applied
}

pub(super) fn apply_take_wound(
    state: &mut GameState,
    player_idx: usize,
    undo: &mut Option<&mut UndoStack>,
) -> ResolveResult {
    // Check for wound immunity (Mist Form powered)
    if state.players[player_idx]
        .flags
        .contains(PlayerFlags::WOUND_IMMUNITY_ACTIVE)
    {
        state.players[player_idx]
            .flags
            .remove(PlayerFlags::WOUND_IMMUNITY_ACTIVE);
        return ResolveResult::Applied; // Wound blocked
    }
    // Check for Cloak of Shielding (ignores strictly 1 wound)
    let player_id = &state.players[player_idx].id;
    if let Some(mod_id) =
        crate::combat_resolution::find_ignore_next_wound_modifier(&state.active_modifiers, player_id)
    {
        state.active_modifiers.retain(|m| m.id != mod_id);
        return ResolveResult::Applied;
    }
    add_wounds_to_hand(&mut state.players[player_idx], 1);
    state.players[player_idx].wounds_received_this_turn.hand += 1;
    super::record_non_enemy_combat_hand_wound(state, player_idx);
    super::advanced_actions::process_rush_of_adrenaline_on_wound(
        state,
        player_idx,
        1,
        undo.as_deref_mut(),
    );
    ResolveResult::Applied
}

pub(super) fn apply_throw_away_wound_from_discard(
    state: &mut GameState,
    player_idx: usize,
) -> ResolveResult {
    let player = &mut state.players[player_idx];
    if let Some(pos) = player.discard.iter().position(|c| c.as_str() == CARD_WOUND) {
        let wound = player.discard.remove(pos);
        player.removed_cards.push(wound);
        ResolveResult::Applied
    } else {
        ResolveResult::Skipped
    }
}


/// Apply any modifier effect (rule overrides, terrain costs, combat bonuses, etc.).
pub(super) fn apply_modifier(
    state: &mut GameState,
    player_idx: usize,
    effect: &ModifierEffect,
    duration: &ModifierDuration,
    scope: &ModifierScope,
    source_card_id: Option<&CardId>,
) -> ResolveResult {
    if matches!(effect, ModifierEffect::ColdToughnessBlock { .. })
        && !crate::pvp::is_in_any_combat(state)
    {
        return ResolveResult::Skipped;
    }
    let mut effect = effect.clone();
    if let ModifierEffect::ColdToughnessBlock { ref mut element } = effect {
        *element = peek_single_card_elements(state, player_idx, *element, source_card_id);
    }
    let player_id = state.players[player_idx].id.clone();
    // In PvP combat, prefer explicit `source_card_id` so Red/Blue color restrictions stay
    // faithful under Tome of All Spells / Magic Talent / Maximal Effect / Blood of Ancients.
    // Outside PvP, preserve the legacy `play_area.last()` attribution expected by PvE baselines.
    let play_area_top = || state.players[player_idx].play_area.last().cloned();
    let source_card_id = if matches!(
        effect,
        ModifierEffect::RuleOverride {
            rule: RuleOverride::TimeBendingActive
        }
    ) {
        // Time Bending sets aside the casting card rather than the borrowed spell ID.
        // Non-Space-Bending explicit sources (e.g. destroyed Tome of All Spells) take
        // precedence so we do not misattribute to an earlier play-area card; otherwise
        // prefer play_area.last() so Magic Talent (including ManaSourceSelect and PvP)
        // attributes to the card played from hand.
        match source_card_id {
            Some(id) if id.as_str() != CARD_SPACE_BENDING => Some(id.clone()),
            other => play_area_top().or_else(|| other.cloned()),
        }
    } else if state.pvp_combat.is_some() {
        source_card_id.cloned().or_else(play_area_top)
    } else {
        play_area_top()
    }
    .unwrap_or_else(|| CardId::from(super::UNKNOWN_SOURCE_CARD_ID));
    if matches!(scope, ModifierScope::SelfScope | ModifierScope::AllPlayers) {
        if let ModifierEffect::BannerGloryFameTracking {
            ref mut unit_instance_ids_awarded,
        } = effect
        {
            crate::select_enemy::seed_banner_glory_fame_tracking(
                state,
                player_idx,
                unit_instance_ids_awarded,
            );
        }
    }
    crate::modifiers::push_modifier(
        state,
        player_idx,
        "mod",
        ModifierSource::Card {
            card_id: source_card_id,
            player_id,
        },
        *duration,
        scope.clone(),
        effect,
    );
    ResolveResult::Applied
}

// =============================================================================
// Unit effect handlers
// =============================================================================

/// Ready a spent unit at or below the given level.
/// 0 eligible → skip. 1 eligible → auto-ready. N eligible → NeedsChoice.
///
/// The choice options are `GainHealing { amount: 0 }` as a sentinel — the actual
/// side effect (readying the unit) is done via `ReadyUnitTarget` resolution.
/// To avoid a new ChoiceResolution variant, we use a simpler approach:
/// each option is a `Noop` that carries metadata via the `ReadyUnitTarget` resolution.
///
/// Actually, to keep it simple and self-contained, we resolve inline:
/// - Build choice options as `CardEffect::Noop` (one per eligible unit)
/// - Use `ChoiceResolution::ReadyUnitTarget { eligible_unit_indices }` to track which
///   unit to ready when the player picks an option.
pub(super) fn apply_ready_unit(state: &mut GameState, player_idx: usize, max_level: u8) -> ResolveResult {
    let player = &state.players[player_idx];

    // Find spent units at or below max_level
    let mut eligible = ready_unit_target_indices(&player.units, max_level);
    eligible.retain(|&i| {
        crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
            state,
            player_idx,
            player.units[i].instance_id.as_str(),
        )
    });

    resolve_eligible_noop_choice(
        eligible,
        |unit_idx| {
            // Auto-ready the single eligible unit
            state.players[player_idx].units[unit_idx].state = UnitState::Ready;
            ResolveResult::Applied
        },
        |eligible_unit_indices| {
            // Present choice: one Noop per eligible unit
            // Resolution side-effect readies the selected unit
            ChoiceResolution::ReadyUnitTarget {
                eligible_unit_indices,
            }
        },
    )
}

pub(super) fn apply_heal_unit(state: &mut GameState, player_idx: usize, max_level: u8) -> ResolveResult {
    let player = &state.players[player_idx];

    // Find wounded units at or below max_level
    let mut eligible = heal_unit_target_indices(&player.units, max_level);
    eligible.retain(|&i| {
        crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
            state,
            player_idx,
            player.units[i].instance_id.as_str(),
        )
    });

    resolve_eligible_noop_choice(
        eligible,
        |unit_idx| {
            let player = &mut state.players[player_idx];
            if player.units[unit_idx].heal_one_wound() {
                let iid = player.units[unit_idx].instance_id.clone();
                if !player.units_healed_this_turn.contains(&iid) {
                    player.units_healed_this_turn.push(iid);
                }
            }
            ResolveResult::Applied
        },
        |eligible_unit_indices| ChoiceResolution::HealUnitTarget {
            eligible_unit_indices,
        },
    )
}
