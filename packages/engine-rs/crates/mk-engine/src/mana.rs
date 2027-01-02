//! Mana source operations — reroll, return dice, crystallize.
//!
//! Matches the mana management logic in:
//! - `packages/core/src/engine/mana/manaSource.ts`
//! - `packages/core/src/engine/commands/endTurn/diceManagement.ts`

use mk_data::skills::SKILL_GOLDYX_SOURCE_OPENING;
use mk_types::enums::*;
use mk_types::ids::SourceDieId;
use mk_types::legal_action::ManaSourceInfo;
use mk_types::modifier::{ModifierEffect, ModifierSource, RuleOverride};
use mk_types::rng::RngState;
use mk_types::state::*;

use crate::card_play::{is_die_available_with_overrides, to_basic_mana_color};
use crate::modifiers::{
    is_rule_active, modifier_applies_to_in_state, modifier_applies_to_player, ModifierTarget,
};

// =============================================================================
// Die operations
// =============================================================================

/// Whether a die color is depleted for a given time of day.
pub fn is_depleted_for_time(color: ManaColor, time_of_day: TimeOfDay) -> bool {
    match time_of_day {
        TimeOfDay::Day => color == ManaColor::Black,
        TimeOfDay::Night => color == ManaColor::Gold,
    }
}

/// A held die can still be stored in the Source array. Ownership and reservation
/// records determine whether an effect can take or reroll it from the Source.
pub(crate) fn is_in_source(state: &GameState, die: &SourceDie) -> bool {
    die.taken_by_player_id.is_none()
        && !state.players.iter().any(|player| {
            player.used_die_ids.contains(&die.id)
                || player.mana_draw_die_ids.contains(&die.id)
                || player
                    .tactic_state
                    .stored_mana_die
                    .as_ref()
                    .is_some_and(|stored| stored.die_id == die.id)
        })
        && !is_round_claim(state, &die.id)
}

/// Friendly Mana variant: during Day, a Gold die may not stand in for a basic
/// color while an unused, undepleted die of that color remains in the Source.
pub(crate) fn is_gold_die_blocked_for_color(
    state: &GameState,
    target_color: ManaColor,
    excluded_die_ids: &[SourceDieId],
) -> bool {
    state.scenario_config.friendly_mana
        && state.time_of_day == TimeOfDay::Day
        && target_color.is_basic()
        && state.source.dice.iter().any(|die| {
            die.color == target_color
                && !die.is_depleted
                && is_in_source(state, die)
                && !excluded_die_ids.contains(&die.id)
        })
}

/// Friendly Mana variant: during Day, a Gold die may not be rerolled or reset
/// while any non-gold die remains in the Source.
pub(crate) fn is_gold_die_reroll_or_reset_blocked(state: &GameState, die: &SourceDie) -> bool {
    state.scenario_config.friendly_mana
        && state.time_of_day == TimeOfDay::Day
        && die.color == ManaColor::Gold
        && state
            .source
            .dice
            .iter()
            .any(|other| is_in_source(state, other) && other.color != ManaColor::Gold)
}

/// Mana Search priority die: gold or depleted dice must be picked before other Source dice.
pub(crate) fn is_mana_search_priority_die(die: &SourceDie) -> bool {
    die.color == ManaColor::Gold || die.is_depleted
}

/// Whether `pool_index` within `rerollable_die_indices` is currently selectable for Mana Search,
/// enforcing that all unselected gold/depleted dice in the pool must be picked before any other die.
pub(crate) fn is_mana_search_pool_index_selectable(
    state: &GameState,
    rerollable_die_indices: &[usize],
    selected: &[usize],
    pool_index: usize,
) -> bool {
    let Some(&die_idx) = rerollable_die_indices.get(pool_index) else {
        return false;
    };
    let Some(die) = state.source.dice.get(die_idx) else {
        return false;
    };
    if is_mana_search_priority_die(die) {
        return true;
    }
    !rerollable_die_indices
        .iter()
        .enumerate()
        .any(|(other_pool_idx, &other_die_idx)| {
            !selected.contains(&other_pool_idx)
                && state
                    .source
                    .dice
                    .get(other_die_idx)
                    .is_some_and(is_mana_search_priority_die)
        })
}

/// Defense-in-depth validation on Mana Search confirmation: if any non-priority die was selected,
/// no priority (gold/depleted) die may remain unselected in the rerollable pool.
pub(crate) fn validate_mana_search_selection(
    state: &GameState,
    rerollable_die_indices: &[usize],
    selected: &[usize],
) -> bool {
    let selected_non_priority = selected.iter().any(|&pool_idx| {
        rerollable_die_indices
            .get(pool_idx)
            .and_then(|&die_idx| state.source.dice.get(die_idx))
            .is_some_and(|die| !is_mana_search_priority_die(die))
    });
    if !selected_non_priority {
        return true;
    }
    !rerollable_die_indices
        .iter()
        .enumerate()
        .any(|(pool_idx, &die_idx)| {
            !selected.contains(&pool_idx)
                && state
                    .source
                    .dice
                    .get(die_idx)
                    .is_some_and(is_mana_search_priority_die)
        })
}

fn is_round_claim(state: &GameState, die_id: &SourceDieId) -> bool {
    state.active_modifiers.iter().any(|modifier| {
        matches!(
            &modifier.effect,
            ModifierEffect::ManaClaimSustained { claimed_die_id, .. }
            | ModifierEffect::ManaCurse { claimed_die_id, .. } if claimed_die_id == die_id
        )
    })
}

/// Remaining shared Source dice budget, separating total slots from any-color normal slots.
/// Source Opening grants a basic-color-only slot, so Gold/Black require `normal_remaining > 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceDiceBudget {
    /// Total remaining shared Source dice slots (any-color + basic-only).
    pub total_remaining: usize,
    /// Remaining any-color shared Source dice slots (required for Gold / Black).
    pub normal_remaining: usize,
}

impl SourceDiceBudget {
    pub const ZERO: Self = Self {
        total_remaining: 0,
        normal_remaining: 0,
    };

    pub(crate) fn can_spend(self, color: ManaColor) -> bool {
        self.total_remaining > 0 && (color.is_basic() || self.normal_remaining > 0)
    }

    pub(crate) fn spend(self, color: ManaColor) -> Option<Self> {
        if !self.can_spend(color) {
            return None;
        }
        let total_remaining = self.total_remaining - 1;
        let normal_remaining = if color.is_basic() {
            self.normal_remaining.min(total_remaining)
        } else {
            (self.normal_remaining - 1).min(total_remaining)
        };
        Some(Self {
            total_remaining,
            normal_remaining,
        })
    }
}

/// Shared Source dice allowance split into `(normal_any_color, source_opening_basic_only)`.
/// Limited Combat sets base normal allowance to 0; otherwise 1 base + `ExtraSourceDie` modifiers.
fn source_dice_allowance_split(state: &GameState, player_idx: usize) -> (usize, usize) {
    let player = &state.players[player_idx];
    let mut normal_extra = 0usize;
    let mut source_opening_extra = 0usize;
    for modifier in &state.active_modifiers {
        if modifier_applies_to_player(modifier, &player.id)
            && matches!(
                modifier.effect,
                ModifierEffect::RuleOverride {
                    rule: RuleOverride::ExtraSourceDie
                }
            )
        {
            let is_source_opening = matches!(
                &modifier.source,
                ModifierSource::Skill { skill_id, .. }
                    if skill_id.as_str() == SKILL_GOLDYX_SOURCE_OPENING
            );
            if is_source_opening {
                source_opening_extra += 1;
            } else {
                normal_extra += 1;
            }
        }
    }
    let base = usize::from(
        !player
            .flags
            .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
            && !crate::pvp::is_pvp_partial_defender(state, player_idx),
    );
    (base + normal_extra, source_opening_extra)
}

/// Normal (any-color) shared Source dice allowance excluding Source Opening's basic-only slot.
pub(crate) fn normal_source_dice_allowance(state: &GameState, player_idx: usize) -> usize {
    source_dice_allowance_split(state, player_idx).0
}

/// Total shared Source dice a player may spend this turn (no base die in Limited Combat, otherwise one, plus
/// all `ExtraSourceDie` modifiers including Source Opening's basic-only allowance).
#[cfg(test)]
pub(crate) fn source_dice_allowance(state: &GameState, player_idx: usize) -> usize {
    let (normal, source_opening) = source_dice_allowance_split(state, player_idx);
    normal + source_opening
}

/// Remaining shared Source dice budget from the common pool. Mana Steal reserves its own die.
pub fn source_dice_budget(state: &GameState, player_idx: usize) -> SourceDiceBudget {
    if is_rule_active(state, player_idx, RuleOverride::SourceBlocked) {
        return SourceDiceBudget::ZERO;
    }

    let (normal_allowance, source_opening_allowance) =
        source_dice_allowance_split(state, player_idx);
    let total_allowance = normal_allowance + source_opening_allowance;

    let player = &state.players[player_idx];
    let (used_total, used_non_basic) = if player.used_die_ids.is_empty() {
        let flag_used = usize::from(player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE));
        (flag_used, flag_used)
    } else {
        let mut total = 0usize;
        let mut non_basic = 0usize;
        for (index, die_id) in player.used_die_ids.iter().enumerate() {
            if !is_stored_mana_steal(player, die_id.as_str())
                && !player.used_die_ids[..index].contains(die_id)
            {
                total += 1;
                let is_basic = state
                    .source
                    .dice
                    .iter()
                    .find(|d| d.id == *die_id)
                    .is_some_and(|d| d.color.is_basic());
                if !is_basic {
                    non_basic += 1;
                }
            }
        }
        (total, non_basic)
    };

    let total_remaining = total_allowance.saturating_sub(used_total);
    let normal_remaining = normal_allowance
        .saturating_sub(used_non_basic)
        .min(total_remaining);
    SourceDiceBudget {
        total_remaining,
        normal_remaining,
    }
}

/// Remaining spends from the common pool. Mana Steal reserves its own die.
#[cfg(test)]
pub(crate) fn source_dice_remaining(state: &GameState, player_idx: usize) -> usize {
    source_dice_budget(state, player_idx).total_remaining
}

pub(crate) fn is_stored_mana_steal(player: &PlayerState, die_id: &str) -> bool {
    player
        .tactic_state
        .stored_mana_die
        .as_ref()
        .is_some_and(|stored| stored.die_id.as_str() == die_id)
}

fn is_spendable_mana_steal(player: &PlayerState, die: &SourceDie) -> bool {
    !player.tactic_state.mana_steal_used_this_turn
        && die.taken_by_player_id.as_ref() == Some(&player.id)
        && is_stored_mana_steal(player, die.id.as_str())
        && !player.used_die_ids.contains(&die.id)
}

pub(crate) fn can_select_mana_steal_die(
    state: &GameState,
    player_idx: usize,
    die: &SourceDie,
) -> bool {
    !die.is_depleted
        && die.color.is_basic()
        && (is_in_source(state, die)
            || state
                .players
                .iter()
                .enumerate()
                .any(|(index, player)| index != player_idx && is_spendable_mana_steal(player, die)))
}

pub(crate) fn spendable_source_dice(
    state: &GameState,
    player_idx: usize,
    budget: SourceDiceBudget,
) -> impl Iterator<Item = &SourceDie> {
    let player = &state.players[player_idx];
    state.source.dice.iter().filter(move |die| {
        is_spendable_mana_steal(player, die)
            || (budget.can_spend(die.color) && is_in_source(state, die))
    })
}

pub(crate) fn spend_source_die(
    state: &mut GameState,
    player_idx: usize,
    die_id: &str,
) -> bool {
    let budget = source_dice_budget(state, player_idx);
    let Some(id) = spendable_source_dice(state, player_idx, budget)
        .find(|die| die.id.as_str() == die_id)
        .map(|die| die.id.clone())
    else {
        return false;
    };

    let player = &mut state.players[player_idx];
    if is_stored_mana_steal(player, die_id) {
        player.tactic_state.mana_steal_used_this_turn = true;
    } else {
        player.used_die_ids.push(id.clone());
        player.flags.insert(PlayerFlags::USED_MANA_FROM_SOURCE);
    }
    if let Some(die) = state.source.dice.iter_mut().find(|die| die.id == id) {
        die.taken_by_player_id = Some(player.id.clone());
    }
    true
}

/// Reroll a single die in the source. Sets new color, resets depletion, clears player.
pub fn reroll_die(
    source: &mut ManaSource,
    die_id: &SourceDieId,
    time_of_day: TimeOfDay,
    rng: &mut RngState,
) {
    if let Some(die) = source.dice.iter_mut().find(|d| d.id == *die_id) {
        die.color = ManaColor::roll(rng);
        die.is_depleted = is_depleted_for_time(die.color, time_of_day);
        die.taken_by_player_id = None;
    }
}

/// Return a die without rerolling (preserves its current color face).
/// Used for mana draw/pull dice which keep their chosen color.
pub fn return_die_without_reroll(
    source: &mut ManaSource,
    die_id: &SourceDieId,
    time_of_day: TimeOfDay,
) {
    if let Some(die) = source.dice.iter_mut().find(|d| d.id == *die_id) {
        die.is_depleted = is_depleted_for_time(die.color, time_of_day);
        die.taken_by_player_id = None;
    }
}

// =============================================================================
// End-of-turn dice return
// =============================================================================

/// Return all dice held by a player at end of turn.
///
/// - Dice in `used_die_ids` are rerolled (new random color).
/// - Dice in `mana_draw_die_ids` are returned without reroll (color preserved).
/// - Mana Claim dice stay reserved until the round resets the Source.
///
/// Matches TS `processDiceReturn()` in `diceManagement.ts`.
pub fn return_player_dice(state: &mut GameState, player_idx: usize) {
    let time_of_day = state.time_of_day;
    let player_id = state.players[player_idx].id.clone();

    let used_die_ids = state.players[player_idx].used_die_ids.clone();
    for (index, die_id) in used_die_ids.iter().enumerate() {
        if !used_die_ids[..index].contains(die_id)
            && !is_stored_mana_steal(&state.players[player_idx], die_id.as_str())
            && !state.players[player_idx].mana_draw_die_ids.contains(die_id)
            && can_return_die(state, die_id, &player_id)
        {
            reroll_die(&mut state.source, die_id, time_of_day, &mut state.rng);
        }
    }

    let draw_die_ids = state.players[player_idx].mana_draw_die_ids.clone();
    for die_id in &draw_die_ids {
        if can_return_die(state, die_id, &player_id) {
            return_die_without_reroll(&mut state.source, die_id, time_of_day);
        }
    }

    if state.players[player_idx]
        .tactic_state
        .mana_steal_used_this_turn
    {
        if let Some(stored) = state.players[player_idx]
            .tactic_state
            .stored_mana_die
            .take()
        {
            if can_return_die(state, &stored.die_id, &player_id) {
                reroll_die(
                    &mut state.source,
                    &stored.die_id,
                    time_of_day,
                    &mut state.rng,
                );
            }
        }
    }
}

/// Return the basic color of `die_id` if `player_idx` currently holds it in `used_die_ids`
/// as a returnable non-Mana-Steal, non-Mana-Draw basic Source die.
pub(crate) fn source_opening_die_basic_color(
    state: &GameState,
    player_idx: usize,
    die_id: &SourceDieId,
) -> Option<BasicManaColor> {
    let player = &state.players[player_idx];
    if !player.used_die_ids.contains(die_id)
        || is_stored_mana_steal(player, die_id.as_str())
        || player.mana_draw_die_ids.contains(die_id)
        || !can_return_die(state, die_id, &player.id)
    {
        return None;
    }
    state
        .source
        .dice
        .iter()
        .find(|die| die.id == *die_id)
        .and_then(|die| to_basic_mana_color(die.color))
}

/// Eligible basic-color Source dice held by `player_idx` for Source Opening settlement,
/// deduplicated by `BasicManaColor` in deterministic `used_die_ids` spend order.
///
/// WHY: Scans all of `used_die_ids` rather than slicing after `used_die_count_at_return`
/// so eligibility matches `source_dice_budget`'s order-independent basic-only allowance
/// (including `Mana Draw` / `Mana Pull` basic, while excluding `mana_draw_die_ids`).
pub(crate) fn eligible_source_opening_dice(
    state: &GameState,
    player_idx: usize,
) -> arrayvec::ArrayVec<
    mk_types::pending::SourceOpeningDieOption,
    { mk_types::pending::MAX_SOURCE_OPENING_DIE_OPTIONS },
> {
    let mut options = arrayvec::ArrayVec::new();
    for die_id in &state.players[player_idx].used_die_ids {
        let Some(color) = source_opening_die_basic_color(state, player_idx, die_id) else {
            continue;
        };
        if !options
            .iter()
            .any(|opt: &mk_types::pending::SourceOpeningDieOption| opt.color == color)
        {
            options.push(mk_types::pending::SourceOpeningDieOption {
                die_id: die_id.clone(),
                color,
            });
        }
    }
    options
}

/// Complete a Source Opening return before general end-turn dice cleanup.
pub(crate) fn return_source_opening_die(
    state: &mut GameState,
    player_idx: usize,
    die_id: &SourceDieId,
    reroll: bool,
) -> bool {
    let player = &state.players[player_idx];
    if !player.used_die_ids.contains(die_id) || !can_return_die(state, die_id, &player.id) {
        return false;
    }
    if reroll {
        reroll_die(&mut state.source, die_id, state.time_of_day, &mut state.rng);
    } else {
        return_die_without_reroll(&mut state.source, die_id, state.time_of_day);
    }
    state.players[player_idx]
        .used_die_ids
        .retain(|used| used != die_id);
    true
}

pub(crate) fn can_return_die(
    state: &GameState,
    die_id: &SourceDieId,
    player_id: &mk_types::ids::PlayerId,
) -> bool {
    !is_round_claim(state, die_id)
        && state.source.dice.iter().any(|die| {
            &die.id == die_id
                && die
                    .taken_by_player_id
                    .as_ref()
                    .is_none_or(|owner| owner == player_id)
        })
}

// =============================================================================
// Crystallize helpers
// =============================================================================

/// Maximum crystals per color.
pub const MAX_CRYSTALS_PER_COLOR: u8 = 3;

/// Gain a crystal of the given color. If at max (3), the excess overflows
/// into a mana token instead. Returns true if crystal was stored, false if overflowed.
pub fn gain_crystal(player: &mut PlayerState, color: BasicManaColor) -> bool {
    let current = match color {
        BasicManaColor::Red => &mut player.crystals.red,
        BasicManaColor::Blue => &mut player.crystals.blue,
        BasicManaColor::Green => &mut player.crystals.green,
        BasicManaColor::White => &mut player.crystals.white,
    };

    if *current < MAX_CRYSTALS_PER_COLOR {
        *current += 1;
        true
    } else {
        // Overflow: convert to mana token
        player.pure_mana.push(ManaToken {
            color: color.into(),
            source: ManaTokenSource::Crystal,
            cannot_power_spells: false,
        });
        false
    }
}

// =============================================================================
// Shared mana payment planning & execution
// =============================================================================

/// Whether Night mana rules currently apply for `player_idx`:
/// Night round, Dungeon/Tomb combat (`combat.night_mana_rules`), or occupying a
/// Necropolis or Graveyard hex.
pub(crate) fn is_night_mana_rules(state: &GameState, player_idx: usize) -> bool {
    state.time_of_day == TimeOfDay::Night
        || state
            .combat
            .as_ref()
            .is_some_and(|combat| combat.night_mana_rules)
        || crate::movement::player_site_type(state, player_idx)
            .is_some_and(mk_data::sites::is_dark_magic_site)
}

/// Whether Gold mana (token or Source die) may stand in for a basic mana color.
pub(crate) fn is_gold_mana_allowed(state: &GameState, player_idx: usize) -> bool {
    !is_night_mana_rules(state, player_idx)
        || is_rule_active(state, player_idx, RuleOverride::AllowGoldAtNight)
}

/// Whether Black mana (token or Source die) may be spent right now.
pub(crate) fn is_black_mana_allowed(state: &GameState, player_idx: usize) -> bool {
    is_night_mana_rules(state, player_idx)
        || is_rule_active(state, player_idx, RuleOverride::AllowBlackAtDay)
}

/// Whether `player_idx` currently has an active `ModifierEffect::EndlessMana`
/// supplying `color` (e.g. from a powered Ring artifact).
///
/// Callers must still enforce Day/Night mana legality (`is_mana_color_allowed` /
/// `is_black_mana_allowed`): Ring artifacts grant endless Black mana, not the
/// ability to spend Black mana during Day without an override.
pub(crate) fn has_endless_mana(state: &GameState, player_idx: usize, color: ManaColor) -> bool {
    let player_id = &state.players[player_idx].id;
    state.active_modifiers.iter().any(|modifier| {
        modifier_applies_to_player(modifier, player_id)
            && matches!(
                &modifier.effect,
                ModifierEffect::EndlessMana { colors } if colors.contains(&color)
            )
    })
}

/// Whether a Black Source die may substitute for any basic mana color.
pub(crate) fn is_black_die_wild(state: &GameState, player_idx: usize) -> bool {
    is_rule_active(state, player_idx, RuleOverride::BlackAsAnyColor)
}

/// Whether a Gold Source die may substitute for any basic mana color.
pub(crate) fn is_gold_die_wild(state: &GameState, player_idx: usize) -> bool {
    is_gold_mana_allowed(state, player_idx)
        || is_rule_active(state, player_idx, RuleOverride::GoldAsAnyColor)
}

/// Whether a Source die face is usable under current depletion, night rules
/// (Night round, Dungeon/Tomb combat, or Necropolis/Graveyard), and rule
/// overrides (`AllowGoldAtNight`, `AllowBlackAtDay`).
pub(crate) fn is_die_usable_for_payment(
    die: &SourceDie,
    state: &GameState,
    player_idx: usize,
) -> bool {
    if !is_mana_color_allowed(state, player_idx, die.color) {
        return false;
    }
    is_die_available_with_overrides(die, state, player_idx)
        || (die.color == ManaColor::Black
            && state.time_of_day == TimeOfDay::Day
            && is_night_mana_rules(state, player_idx))
}

/// Whether a Source die may pay one mana of `target_color` under current
/// depletion, day/night/dungeon/site rules, and rule overrides.
///
/// `BlackAsAnyColor` and `GoldAsAnyColor` apply strictly to Source dice paying
/// the 4 basic colors (never tokens, endless mana, or Black/Gold-specific costs).
pub(crate) fn is_die_usable_for_color(
    die: &SourceDie,
    state: &GameState,
    player_idx: usize,
    target_color: ManaColor,
) -> bool {
    match die.color {
        ManaColor::Red | ManaColor::Blue | ManaColor::Green | ManaColor::White => {
            die.color == target_color && !die.is_depleted
        }
        ManaColor::Gold => {
            if target_color.is_basic() {
                is_gold_die_wild(state, player_idx)
                    && (!die.is_depleted
                        || is_rule_active(state, player_idx, RuleOverride::AllowGoldAtNight)
                        || is_rule_active(state, player_idx, RuleOverride::GoldAsAnyColor))
            } else {
                target_color == ManaColor::Gold && is_die_usable_for_payment(die, state, player_idx)
            }
        }
        ManaColor::Black => {
            if target_color.is_basic() {
                is_black_die_wild(state, player_idx)
            } else {
                target_color == ManaColor::Black
                    && is_die_usable_for_payment(die, state, player_idx)
            }
        }
    }
}

/// Whether a Source die may pay any single-mana "any color" consumer
/// (e.g. Seal Graveyard, Regenerate, Gold Magical Seal).
pub(crate) fn is_die_usable_for_any_color(
    die: &SourceDie,
    state: &GameState,
    player_idx: usize,
) -> bool {
    is_die_usable_for_payment(die, state, player_idx)
        || (die.color == ManaColor::Black && is_black_die_wild(state, player_idx))
        || (die.color == ManaColor::Gold
            && is_rule_active(state, player_idx, RuleOverride::GoldAsAnyColor))
}

/// A concrete mana source selected to pay one unit of mana.
///
/// # Design decision (payment source selection for non-card costs)
///
/// Unit abilities (`ActivateUnit`), Altem Mages scaling/modifier, `BuySpell`,
/// `AltarTribute`, lake movement (`SongOfWindLake` / `SecretWaysLake`), and the
/// extra mana that Pure Magic, Mana Bolt, Crystallize and Universal Power charge
/// for their chosen color select payment sources automatically using a fixed,
/// deterministic priority order rather than adding a payment choice to
/// `LegalAction::ActivateUnit` / `BuySpell` or introducing a nested pending choice:
///
/// 1. Immediate-spend matching-color token (restricted `cannot_power_spells` tokens first)
/// 2. Immediate-spend Gold wild token (basic colors only, when Gold is allowed; restricted first)
/// 3. Matching-color endless mana (from a powered Ring artifact; consumes nothing)
/// 4. Matching-color non-immediate token (restricted `cannot_power_spells` tokens first)
/// 5. Gold wild non-immediate token (basic colors only, when Gold is allowed; restricted first)
/// 6. Matching-color shared Source die (in the common Source pool)
/// 7. Matching-color reserved Mana Steal die
/// 8. Gold wild shared Source die (basic colors only, when Gold is allowed or `GoldAsAnyColor`)
/// 9. Gold wild reserved Mana Steal die (basic colors only, when Gold is allowed or `GoldAsAnyColor`)
/// 10. Black wild shared Source die (basic colors only, when `BlackAsAnyColor` is active)
/// 11. Black wild reserved Mana Steal die (basic colors only, when `BlackAsAnyColor` is active)
/// 12. Matching-color crystal (permanent inventory preserved last)
///
/// Keeping payment automatic avoids changing `LegalAction` / WebSocket schemas,
/// preserves RL action encoding and trained checkpoints, and avoids multiplying
/// the combat-search branching factor while still clearing immediate-spend locks
/// and preferring ephemeral turn resources (endless mana, tokens, then free
/// Source dice) over permanent crystals.
///
/// For multi-mana costs (Altem Mages Blue+Red, Altars), [`plan_mana_payment`]
/// performs an exact search over these priority categories so a greedy pick on
/// an earlier slot (e.g. spending the sole free die on Blue when Blue has a
/// crystal and Red needs the die) never falsely rejects an affordable payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ManaPaymentSource {
    Endless(ManaColor),
    Token {
        index: usize,
        color: ManaColor,
    },
    Die {
        die_id: SourceDieId,
        color: ManaColor,
    },
    Crystal(BasicManaColor),
}

impl ManaPaymentSource {
    pub(crate) fn color(&self) -> ManaColor {
        match self {
            Self::Endless(color) | Self::Token { color, .. } | Self::Die { color, .. } => *color,
            Self::Crystal(basic) => ManaColor::from(*basic),
        }
    }

    pub(crate) fn to_source_info(&self) -> ManaSourceInfo {
        match self {
            Self::Endless(color) | Self::Token { color, .. } => ManaSourceInfo {
                source_type: ManaSourceType::Token,
                color: *color,
                die_id: None,
            },
            Self::Die { die_id, color } => ManaSourceInfo {
                source_type: ManaSourceType::Die,
                color: *color,
                die_id: Some(die_id.as_str().to_owned()),
            },
            Self::Crystal(basic) => ManaSourceInfo {
                source_type: ManaSourceType::Crystal,
                color: ManaColor::from(*basic),
                die_id: None,
            },
        }
    }
}

pub(crate) fn crystal_count(crystals: &Crystals, color: BasicManaColor) -> u8 {
    match color {
        BasicManaColor::Red => crystals.red,
        BasicManaColor::Blue => crystals.blue,
        BasicManaColor::Green => crystals.green,
        BasicManaColor::White => crystals.white,
    }
}

fn increment_crystal_count(crystals: &mut Crystals, color: BasicManaColor) {
    match color {
        BasicManaColor::Red => crystals.red += 1,
        BasicManaColor::Blue => crystals.blue += 1,
        BasicManaColor::Green => crystals.green += 1,
        BasicManaColor::White => crystals.white += 1,
    }
}

pub(crate) fn decrement_crystal_count(crystals: &mut Crystals, color: BasicManaColor) {
    match color {
        BasicManaColor::Red => crystals.red -= 1,
        BasicManaColor::Blue => crystals.blue -= 1,
        BasicManaColor::Green => crystals.green -= 1,
        BasicManaColor::White => crystals.white -= 1,
    }
}

/// Select the highest-priority token index of `color` matching `predicate`:
/// 1. `Immediate && cannot_power_spells`
/// 2. `Immediate`
/// 3. `cannot_power_spells`
/// 4. any remaining matching token
///
/// Shared across automatic payment planning, explicit card payment consumption,
/// and Regenerate so immediate-spend and restricted tokens are always spent first.
pub(crate) fn find_preferred_token_index(
    tokens: &[ManaToken],
    color: ManaColor,
    mut predicate: impl FnMut(usize, &ManaToken) -> bool,
) -> Option<usize> {
    let mut best: Option<(u8, usize)> = None;
    for (idx, token) in tokens.iter().enumerate() {
        if token.color != color || !predicate(idx, token) {
            continue;
        }
        let rank = match (token.is_immediate_spend(), token.cannot_power_spells) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        };
        if best.is_none_or(|(best_rank, _)| rank < best_rank) {
            best = Some((rank, idx));
            if rank == 0 {
                break;
            }
        }
    }
    best.map(|(_, idx)| idx)
}

fn find_unused_token(
    tokens: &[ManaToken],
    color: ManaColor,
    used_token_indices: &[usize],
) -> Option<usize> {
    find_preferred_token_index(tokens, color, |idx, _| !used_token_indices.contains(&idx))
}

fn find_unused_die<'a>(
    state: &'a GameState,
    player_idx: usize,
    die_color: ManaColor,
    target_color: ManaColor,
    shared_budget: SourceDiceBudget,
    in_source_only: bool,
    used_die_ids: &[SourceDieId],
) -> Option<&'a SourceDie> {
    spendable_source_dice(state, player_idx, shared_budget).find(|die| {
        die.color == die_color
            && is_in_source(state, die) == in_source_only
            && is_die_usable_for_color(die, state, player_idx, target_color)
            && !used_die_ids.contains(&die.id)
    })
}

struct PaymentSearchState {
    used_token_indices: Vec<usize>,
    used_die_ids: Vec<SourceDieId>,
    used_crystals: Crystals,
    shared_dice_budget: SourceDiceBudget,
    plan: Vec<ManaPaymentSource>,
}

impl PaymentSearchState {
    fn new(state: &GameState, player_idx: usize, capacity: usize) -> Self {
        Self {
            used_token_indices: Vec::with_capacity(capacity),
            used_die_ids: Vec::with_capacity(capacity),
            used_crystals: Crystals::default(),
            shared_dice_budget: source_dice_budget(state, player_idx),
            plan: Vec::with_capacity(capacity),
        }
    }

    /// Mark `spent` sources as already used, as if they had been paid first.
    fn exclude_spent(&mut self, state: &GameState, player_idx: usize, spent: &[&ManaSourceInfo]) {
        let player = &state.players[player_idx];
        for info in spent {
            match info.source_type {
                ManaSourceType::Token => {
                    if let Some(index) =
                        find_unused_token(&player.pure_mana, info.color, &self.used_token_indices)
                    {
                        self.used_token_indices.push(index);
                    }
                }
                ManaSourceType::Die => {
                    let Some(die_id) = info.die_id.as_deref() else {
                        continue;
                    };
                    if !is_stored_mana_steal(player, die_id) {
                        self.shared_dice_budget = self
                            .shared_dice_budget
                            .spend(info.color)
                            .unwrap_or(SourceDiceBudget::ZERO);
                    }
                    self.used_die_ids.push(SourceDieId::from(die_id));
                }
                ManaSourceType::Crystal => {
                    if let Some(basic) = to_basic_mana_color(info.color) {
                        increment_crystal_count(&mut self.used_crystals, basic);
                    }
                }
            }
        }
    }
}

/// One step of the automatic payment priority (see [`ManaPaymentSource`]).
#[derive(Clone, Copy)]
enum PaymentCategory {
    ImmediateMatchingToken,
    ImmediateGoldToken,
    Endless,
    MatchingToken,
    GoldToken,
    MatchingSharedDie,
    MatchingStolenDie,
    GoldSharedDie,
    GoldStolenDie,
    BlackSharedDie,
    BlackStolenDie,
    MatchingCrystal,
}

/// The single source of truth for automatic mana payment priority.
const PAYMENT_PRIORITY: [PaymentCategory; 12] = [
    PaymentCategory::ImmediateMatchingToken,
    PaymentCategory::ImmediateGoldToken,
    PaymentCategory::Endless,
    PaymentCategory::MatchingToken,
    PaymentCategory::GoldToken,
    PaymentCategory::MatchingSharedDie,
    PaymentCategory::MatchingStolenDie,
    PaymentCategory::GoldSharedDie,
    PaymentCategory::GoldStolenDie,
    PaymentCategory::BlackSharedDie,
    PaymentCategory::BlackStolenDie,
    PaymentCategory::MatchingCrystal,
];

enum BorrowedManaPayment<'a> {
    Endless(ManaColor),
    Token {
        index: usize,
        color: ManaColor,
    },
    Die {
        die_id: &'a SourceDieId,
        color: ManaColor,
    },
    Crystal(BasicManaColor),
}

impl BorrowedManaPayment<'_> {
    fn into_owned(self) -> ManaPaymentSource {
        match self {
            Self::Endless(color) => ManaPaymentSource::Endless(color),
            Self::Token { index, color } => ManaPaymentSource::Token { index, color },
            Self::Die { die_id, color } => ManaPaymentSource::Die {
                die_id: die_id.clone(),
                color,
            },
            Self::Crystal(basic) => ManaPaymentSource::Crystal(basic),
        }
    }
}

/// One representative unused source per priority category for paying `needed`,
/// highest priority first, paired with whether it spends the shared Source budget.
///
/// Lazy, so callers that only need the best source stop at the first match
/// without allocating. Within each category, unused resources of the same
/// color/pool are interchangeable, so one representative per category is complete.
fn payment_candidates<'a, 's>(
    state: &'a GameState,
    player_idx: usize,
    needed: ManaColor,
    allow_wild: bool,
    search: &'s PaymentSearchState,
) -> impl Iterator<Item = (BorrowedManaPayment<'a>, bool)> + use<'a, 's> {
    let player = &state.players[player_idx];
    let allow_gold_token_wild = allow_wild && needed.is_basic() && is_gold_mana_allowed(state, player_idx);
    let allow_gold_die_wild = allow_wild
        && needed.is_basic()
        && is_gold_die_wild(state, player_idx)
        && !is_gold_die_blocked_for_color(state, needed, &search.used_die_ids);
    let allow_black_die_wild =
        allow_wild && needed.is_basic() && is_black_die_wild(state, player_idx);
    let shared_budget = search.shared_dice_budget;

    let token = move |color: ManaColor, immediate: bool| {
        find_preferred_token_index(&player.pure_mana, color, |idx, t| {
            t.is_immediate_spend() == immediate && !search.used_token_indices.contains(&idx)
        })
        .map(|index| (BorrowedManaPayment::Token { index, color }, false))
    };
    let die = move |color: ManaColor, shared: bool| {
        if shared && !shared_budget.can_spend(color) {
            return None;
        }
        find_unused_die(
            state,
            player_idx,
            color,
            needed,
            shared_budget,
            shared,
            &search.used_die_ids,
        )
        .map(|die| {
            let payment = BorrowedManaPayment::Die {
                die_id: &die.id,
                color: die.color,
            };
            (payment, shared)
        })
    };

    PAYMENT_PRIORITY
        .into_iter()
        .filter_map(move |category| match category {
            PaymentCategory::ImmediateMatchingToken => token(needed, true),
            PaymentCategory::ImmediateGoldToken => allow_gold_token_wild
                .then(|| token(ManaColor::Gold, true))
                .flatten(),
            PaymentCategory::Endless => has_endless_mana(state, player_idx, needed)
                .then_some((BorrowedManaPayment::Endless(needed), false)),
            PaymentCategory::MatchingToken => token(needed, false),
            PaymentCategory::GoldToken => allow_gold_token_wild
                .then(|| token(ManaColor::Gold, false))
                .flatten(),
            PaymentCategory::MatchingSharedDie => die(needed, true),
            PaymentCategory::MatchingStolenDie => die(needed, false),
            PaymentCategory::GoldSharedDie => allow_gold_die_wild
                .then(|| die(ManaColor::Gold, true))
                .flatten(),
            PaymentCategory::GoldStolenDie => allow_gold_die_wild
                .then(|| die(ManaColor::Gold, false))
                .flatten(),
            PaymentCategory::BlackSharedDie => allow_black_die_wild
                .then(|| die(ManaColor::Black, true))
                .flatten(),
            PaymentCategory::BlackStolenDie => allow_black_die_wild
                .then(|| die(ManaColor::Black, false))
                .flatten(),
            PaymentCategory::MatchingCrystal => to_basic_mana_color(needed)
                .filter(|&basic| {
                    crystal_count(&player.crystals, basic)
                        > crystal_count(&search.used_crystals, basic)
                })
                .map(|basic| (BorrowedManaPayment::Crystal(basic), false)),
        })
}

/// Whether mana of `color` may be spent at all under current day/night rules
/// (Mana S3): no Gold under night rules and no Black by day, barring overrides.
pub(crate) fn is_mana_color_allowed(state: &GameState, player_idx: usize, color: ManaColor) -> bool {
    is_color_spendable(
        color,
        is_gold_mana_allowed(state, player_idx),
        is_black_mana_allowed(state, player_idx),
    )
}

/// Whether `color` can be paid right now using an active `ManaTokenSource::Immediate` token.
pub(crate) fn can_pay_color_using_immediate_mana(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> bool {
    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    let black_allowed = is_black_mana_allowed(state, player_idx);
    if !is_color_spendable(color, gold_allowed, black_allowed) {
        return false;
    }
    state.players[player_idx].pure_mana.iter().any(|token| {
        token.is_immediate_spend()
            && (token.color == color
                || (color.is_basic() && token.color == ManaColor::Gold && gold_allowed))
    })
}

/// Affordability check for single-mana consumers that must spend an active
/// `Immediate` token first when one is present, and otherwise use normal mana sources.
pub(crate) fn can_afford_for_current_mode(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> bool {
    if state.players[player_idx].has_immediate_spend_mana() {
        can_pay_color_using_immediate_mana(state, player_idx, color)
    } else {
        can_afford_mana_cost(state, player_idx, color)
    }
}

/// Source dice the player may spend right now: within the shared Source budget
/// (or a reserved Mana Steal die) and usable under depletion, night rules, and
/// `BlackAsAnyColor` / `GoldAsAnyColor` overrides.
pub(crate) fn usable_source_dice(
    state: &GameState,
    player_idx: usize,
) -> impl Iterator<Item = &SourceDie> {
    spendable_source_dice(state, player_idx, source_dice_budget(state, player_idx))
        .filter(move |die| is_die_usable_for_any_color(die, state, player_idx))
}

/// Deduplicated single-mana sources spendable right now (endless mana/tokens,
/// usable Source dice, then crystals), honoring night mana rules (e.g.
/// Graveyards disallow Gold and allow Black even during Day).
pub(crate) fn usable_single_mana_sources(
    state: &GameState,
    player_idx: usize,
) -> Vec<ManaSourceInfo> {
    let player = &state.players[player_idx];
    let mut sources: Vec<ManaSourceInfo> = Vec::new();
    let push_unique = |out: &mut Vec<ManaSourceInfo>, info: ManaSourceInfo| {
        if !out.contains(&info) {
            out.push(info);
        }
    };

    for color in [
        ManaColor::Red,
        ManaColor::Blue,
        ManaColor::Green,
        ManaColor::White,
        ManaColor::Gold,
        ManaColor::Black,
    ] {
        if is_mana_color_allowed(state, player_idx, color)
            && (has_endless_mana(state, player_idx, color)
                || player.pure_mana.iter().any(|token| token.color == color))
        {
            push_unique(
                &mut sources,
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color,
                    die_id: None,
                },
            );
        }
    }

    for die in usable_source_dice(state, player_idx) {
        push_unique(
            &mut sources,
            ManaSourceInfo {
                source_type: ManaSourceType::Die,
                color: die.color,
                die_id: Some(die.id.as_str().to_owned()),
            },
        );
    }

    for basic in [
        BasicManaColor::Red,
        BasicManaColor::Blue,
        BasicManaColor::Green,
        BasicManaColor::White,
    ] {
        if crystal_count(&player.crystals, basic) > 0 {
            push_unique(
                &mut sources,
                ManaSourceInfo {
                    source_type: ManaSourceType::Crystal,
                    color: ManaColor::from(basic),
                    die_id: None,
                },
            );
        }
    }

    sources
}

/// Spend a usable Source die showing exactly `color`.
pub(crate) fn spend_usable_die_face(
    state: &mut GameState,
    player_idx: usize,
    color: ManaColor,
) -> bool {
    let die = usable_source_dice(state, player_idx)
        .find(|die| die.color == color)
        .map(|die| die.id.clone());
    die.is_some_and(|id| spend_source_die(state, player_idx, id.as_str()))
}

fn is_color_spendable(color: ManaColor, gold_allowed: bool, black_allowed: bool) -> bool {
    match color {
        ManaColor::Black => black_allowed,
        ManaColor::Gold => gold_allowed,
        _ => true,
    }
}

fn search_mana_payment(
    state: &GameState,
    player_idx: usize,
    costs: &[ManaColor],
    gold_allowed: bool,
    black_allowed: bool,
    search: &mut PaymentSearchState,
) -> bool {
    let Some(&needed) = costs.first() else {
        return true;
    };
    let rest = &costs[1..];

    if !is_color_spendable(needed, gold_allowed, black_allowed) {
        return false;
    }

    let candidates: Vec<_> = payment_candidates(state, player_idx, needed, true, search)
        .map(|(candidate, uses_shared_die)| (candidate.into_owned(), uses_shared_die))
        .collect();
    for (candidate, uses_shared_die) in candidates {
        let prev_budget = search.shared_dice_budget;
        match &candidate {
            ManaPaymentSource::Endless(_) => {}
            ManaPaymentSource::Token { index, .. } => search.used_token_indices.push(*index),
            ManaPaymentSource::Die { die_id, color } => {
                search.used_die_ids.push(die_id.clone());
                if uses_shared_die {
                    let Some(next_budget) = search.shared_dice_budget.spend(*color) else {
                        search.used_die_ids.pop();
                        continue;
                    };
                    search.shared_dice_budget = next_budget;
                }
            }
            ManaPaymentSource::Crystal(basic) => {
                increment_crystal_count(&mut search.used_crystals, *basic);
            }
        }
        search.plan.push(candidate.clone());

        if search_mana_payment(state, player_idx, rest, gold_allowed, black_allowed, search) {
            return true;
        }

        search.plan.pop();
        search.shared_dice_budget = prev_budget;
        match &candidate {
            ManaPaymentSource::Endless(_) => {}
            ManaPaymentSource::Token { .. } => {
                search.used_token_indices.pop();
            }
            ManaPaymentSource::Die { .. } => {
                search.used_die_ids.pop();
            }
            ManaPaymentSource::Crystal(basic) => {
                decrement_crystal_count(&mut search.used_crystals, *basic);
            }
        }
    }

    false
}

/// Plan a complete, highest-priority mana payment for all `costs` simultaneously,
/// considering tokens, usable Source dice (free die, extra-die overrides, and
/// Mana Steal), and crystals under current day/night/Dungeon rules.
pub(crate) fn plan_mana_payment(
    state: &GameState,
    player_idx: usize,
    costs: &[ManaColor],
) -> Option<Vec<ManaPaymentSource>> {
    plan_mana_payment_after_sources(state, player_idx, costs, &[])
}

/// Like [`plan_mana_payment`], but treats `spent` sources as already paid, e.g.
/// the mana that powers a card whose effect then charges an extra mana.
fn plan_mana_payment_after_sources(
    state: &GameState,
    player_idx: usize,
    costs: &[ManaColor],
    spent: &[&ManaSourceInfo],
) -> Option<Vec<ManaPaymentSource>> {
    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    let black_allowed = is_black_mana_allowed(state, player_idx);
    let mut search = PaymentSearchState::new(state, player_idx, costs.len() + spent.len());
    search.exclude_spent(state, player_idx, spent);

    search_mana_payment(
        state,
        player_idx,
        costs,
        gold_allowed,
        black_allowed,
        &mut search,
    )
    .then_some(search.plan)
}

/// Distinct ways to pay one mana of `color` (one per priority category, highest
/// priority first), for effects that let the player pick the exact source.
pub(crate) fn mana_payment_options(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Vec<ManaPaymentSource> {
    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    if !is_color_spendable(color, gold_allowed, is_black_mana_allowed(state, player_idx)) {
        return Vec::new();
    }
    let search = PaymentSearchState::new(state, player_idx, 0);
    let options = payment_candidates(state, player_idx, color, true, &search)
        .map(|(source, _)| source.into_owned())
        .collect();
    options
}

/// Select the highest-priority mana source to pay a single `color`, short-circuiting
/// on the first eligible source with zero heap allocations.
fn select_borrowed_mana_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<BorrowedManaPayment<'_>> {
    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    if !is_color_spendable(color, gold_allowed, is_black_mana_allowed(state, player_idx)) {
        return None;
    }
    // Capacity 0: no heap allocation.
    let search = PaymentSearchState::new(state, player_idx, 0);
    let best = payment_candidates(state, player_idx, color, true, &search)
        .next()
        .map(|(payment, _)| payment);
    best
}

/// Select the highest-priority direct mana source matching `color` exactly
/// (no wild substitution for basic colors), honoring day/night rules and
/// allowing wild Black/Gold Source dice under `BlackAsAnyColor` / `GoldAsAnyColor`
/// to pay their own color slot (used by Gold Magical Seal).
fn select_borrowed_direct_mana_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<BorrowedManaPayment<'_>> {
    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    let black_allowed = is_black_mana_allowed(state, player_idx);
    if is_color_spendable(color, gold_allowed, black_allowed) {
        // Capacity 0: no heap allocation.
        let search = PaymentSearchState::new(state, player_idx, 0);
        return payment_candidates(state, player_idx, color, false, &search)
            .next()
            .map(|(payment, _)| payment);
    }
    let die_wild = match color {
        ManaColor::Black => is_black_die_wild(state, player_idx),
        ManaColor::Gold => is_rule_active(state, player_idx, RuleOverride::GoldAsAnyColor),
        _ => false,
    };
    if !die_wild {
        return None;
    }
    // Capacity 0: no heap allocation.
    let search = PaymentSearchState::new(state, player_idx, 0);
    let shared_budget = search.shared_dice_budget;
    let find_wild_die = |shared: bool| {
        if shared && !shared_budget.can_spend(color) {
            return None;
        }
        spendable_source_dice(state, player_idx, shared_budget)
            .find(|die| {
                die.color == color
                    && is_in_source(state, die) == shared
                    && is_die_usable_for_any_color(die, state, player_idx)
                    && !search.used_die_ids.contains(&die.id)
            })
            .map(|die| BorrowedManaPayment::Die {
                die_id: &die.id,
                color: die.color,
            })
    };
    find_wild_die(true).or_else(|| find_wild_die(false))
}

/// Select the highest-priority owned mana source to pay a single `color`.
pub(crate) fn select_mana_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<ManaPaymentSource> {
    select_borrowed_mana_payment(state, player_idx, color).map(BorrowedManaPayment::into_owned)
}

/// Select the highest-priority direct mana source matching `color` exactly
/// (no wild substitution for basic colors), honoring day/night rules and
/// allowing wild Black/Gold Source dice under `BlackAsAnyColor` / `GoldAsAnyColor`
/// to pay their own color slot (used by Gold Magical Seal).
pub(crate) fn select_direct_mana_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<ManaPaymentSource> {
    select_borrowed_direct_mana_payment(state, player_idx, color)
        .map(BorrowedManaPayment::into_owned)
}

/// Whether the player has a direct mana source matching `color` exactly (zero allocations).
pub(crate) fn has_direct_mana_source(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> bool {
    select_borrowed_direct_mana_payment(state, player_idx, color).is_some()
}

/// Check if a player can afford a single mana cost of `color` (zero heap allocations).
pub(crate) fn can_afford_mana_cost(state: &GameState, player_idx: usize, color: ManaColor) -> bool {
    select_borrowed_mana_payment(state, player_idx, color).is_some()
}

/// Check if a player can afford all `costs` simultaneously.
pub(crate) fn can_afford_mana_costs(
    state: &GameState,
    player_idx: usize,
    costs: &[ManaColor],
) -> bool {
    plan_mana_payment(state, player_idx, costs).is_some()
}

/// Check if a player can afford a basic mana color (tokens, usable Source dice, crystals).
pub(crate) fn can_afford_basic_mana(
    state: &GameState,
    player_idx: usize,
    color: BasicManaColor,
) -> bool {
    can_afford_mana_cost(state, player_idx, ManaColor::from(color))
}

/// Check if a player can still afford one mana of `color` after spending `spent`
/// (e.g. an effect's extra mana after paying the mana that powered or cast the card).
pub(crate) fn can_afford_mana_cost_after_sources(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
    spent: &[&ManaSourceInfo],
) -> bool {
    if spent.is_empty() {
        return can_afford_mana_cost(state, player_idx, color);
    }
    plan_mana_payment_after_sources(state, player_idx, &[color], spent).is_some()
}

/// Resolve the effective basic mana colors represented by a mana payment.
///
/// When `required_costs` is non-empty, Gold mana substituting for a basic cost
/// resolves to that required basic color (rulebook p. 285: Gold is identical
/// "for all purposes" to the basic color it replaces). When `required_costs` is
/// empty (untyped spends such as Seal Graveyard), only directly spent basic
/// colors match; untyped Gold and Black never match a basic-color curse.
fn effective_basic_colors(
    consumed_colors: &[ManaColor],
    required_costs: &[ManaColor],
) -> Vec<BasicManaColor> {
    let source = if required_costs.is_empty() {
        consumed_colors
    } else {
        required_costs
    };
    source.iter().filter_map(|c| c.to_basic()).collect()
}

/// Trigger active `ManaCurse` modifiers when `player_idx` spends mana whose
/// effective basic colors are `effective_colors` on their own turn.
///
/// Skipped during out-of-turn limited combat (Coop City Assault invitee /
/// Volkare limited defense) and Partial PvP defense. Normal turns, Time Bending
/// extra turns, and Full PvP / Full Volkare defenses do trigger. Each matching
/// curse triggers at most once per player turn; Cloak of Shielding
/// (`IgnoreNextWound`) absorbs the wound in combat while still consuming that
/// turn's curse trigger.
pub(crate) fn check_mana_curse_trigger(
    state: &mut GameState,
    player_idx: usize,
    effective_colors: &[BasicManaColor],
    undo: Option<&mut crate::undo::UndoStack>,
) -> u32 {
    if effective_colors.is_empty() {
        return 0;
    }
    let player = &state.players[player_idx];
    if player
        .flags
        .contains(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT)
        || crate::pvp::is_pvp_partial_defender(state, player_idx)
    {
        return 0;
    }

    let player_id = player.id.clone();
    let target = ModifierTarget::Player(&player_id);
    let matched_indices: Vec<usize> = state
        .active_modifiers
        .iter()
        .enumerate()
        .filter_map(|(idx, m)| {
            if !modifier_applies_to_in_state(state, m, target) {
                return None;
            }
            match &m.effect {
                ModifierEffect::ManaCurse {
                    color,
                    wounded_player_ids_this_turn,
                    ..
                } if effective_colors.contains(color)
                    && !wounded_player_ids_this_turn.contains(&player_id) =>
                {
                    Some(idx)
                }
                _ => None,
            }
        })
        .collect();

    if matched_indices.is_empty() {
        return 0;
    }

    let wounds = matched_indices.len() as u32;
    for idx in matched_indices {
        if let ModifierEffect::ManaCurse {
            wounded_player_ids_this_turn,
            ..
        } = &mut state.active_modifiers[idx].effect
        {
            wounded_player_ids_this_turn.push(player_id.clone());
        }
    }

    crate::effect_queue::apply_non_enemy_spell_wound(state, player_idx, wounds, true, undo)
}

/// Consume a pre-validated payment plan for `required_costs`, returning the
/// consumed colors in plan order and checking `ManaCurse` triggers using
/// Gold-as-wild effective basic color attribution.
pub(crate) fn consume_mana_payment_plan_for_costs(
    state: &mut GameState,
    player_idx: usize,
    plan: &[ManaPaymentSource],
    required_costs: &[ManaColor],
) -> Result<Vec<ManaColor>, String> {
    let consumed_colors: Vec<ManaColor> = plan.iter().map(ManaPaymentSource::color).collect();

    // Remove tokens in descending index order so removals never shift remaining indices.
    let mut token_indices: Vec<usize> = plan
        .iter()
        .filter_map(|src| match src {
            ManaPaymentSource::Token { index, .. } => Some(*index),
            _ => None,
        })
        .collect();
    token_indices.sort_unstable_by(|a, b| b.cmp(a));
    {
        let player = &mut state.players[player_idx];
        for index in token_indices {
            if index >= player.pure_mana.len() {
                return Err(format!("mana token index {index} out of bounds"));
            }
            player.pure_mana.remove(index);
        }
    }

    for src in plan {
        match src {
            ManaPaymentSource::Endless(_) | ManaPaymentSource::Token { .. } => {}
            ManaPaymentSource::Die { die_id, .. } => {
                if !spend_source_die(state, player_idx, die_id.as_str()) {
                    return Err(format!(
                        "source die '{}' is no longer spendable",
                        die_id.as_str()
                    ));
                }
            }
            ManaPaymentSource::Crystal(basic) => {
                let player = &mut state.players[player_idx];
                if crystal_count(&player.crystals, *basic) == 0 {
                    return Err(format!("insufficient {basic:?} crystal"));
                }
                decrement_crystal_count(&mut player.crystals, *basic);
                increment_crystal_count(&mut player.spent_crystals_this_turn, *basic);
            }
        }
    }

    crate::pvp::record_pvp_attack_mana_spent(state, player_idx, plan.len() as u32);
    let effective = effective_basic_colors(&consumed_colors, required_costs);
    check_mana_curse_trigger(state, player_idx, &effective, None);
    Ok(consumed_colors)
}

/// Consume a pre-validated payment plan with no required basic substitution color
/// (untyped spends such as Seal Graveyard), returning the consumed colors in plan order.
pub(crate) fn consume_mana_payment_plan(
    state: &mut GameState,
    player_idx: usize,
    plan: &[ManaPaymentSource],
) -> Result<Vec<ManaColor>, String> {
    consume_mana_payment_plan_for_costs(state, player_idx, plan, &[])
}

/// Consume one mana of `color` using the shared priority order, returning the
/// actual color spent (e.g. `ManaColor::Gold` if paid with Gold).
pub(crate) fn consume_mana_cost(
    state: &mut GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<ManaColor> {
    let source = select_mana_payment(state, player_idx, color)?;
    consume_mana_payment_plan_for_costs(state, player_idx, &[source], &[color])
        .ok()?
        .into_iter()
        .next()
}

/// Consume all `costs` simultaneously using the shared priority order.
pub(crate) fn consume_mana_costs(
    state: &mut GameState,
    player_idx: usize,
    costs: &[ManaColor],
) -> Option<Vec<ManaColor>> {
    let plan = plan_mana_payment(state, player_idx, costs)?;
    consume_mana_payment_plan_for_costs(state, player_idx, &plan, costs).ok()
}

fn validate_source_die(
    state: &GameState,
    player_idx: usize,
    source: &ManaSourceInfo,
    shared_budget: &mut SourceDiceBudget,
    used_die_ids: &mut Vec<SourceDieId>,
) -> Result<ManaPaymentSource, String> {
    let die_id = source
        .die_id
        .as_deref()
        .ok_or_else(|| "missing die_id for Source die payment".to_string())?;
    let die = spendable_source_dice(state, player_idx, *shared_budget)
        .find(|d| d.id.as_str() == die_id)
        .ok_or_else(|| format!("Source die '{die_id}' is not spendable"))?;
    if used_die_ids.contains(&die.id) {
        return Err(format!("Source die '{die_id}' specified more than once"));
    }
    if die.color != source.color {
        return Err(format!(
            "Source die '{die_id}' color {:?} does not match {:?}",
            die.color, source.color
        ));
    }
    if !is_die_usable_for_any_color(die, state, player_idx) {
        return Err(format!("Source die '{die_id}' is depleted"));
    }
    if is_in_source(state, die) {
        *shared_budget = shared_budget
            .spend(die.color)
            .ok_or_else(|| "shared Source die budget exceeded".to_string())?;
    }
    used_die_ids.push(die.id.clone());
    Ok(ManaPaymentSource::Die {
        die_id: die.id.clone(),
        color: die.color,
    })
}

/// Validate a single mana source for an "any color" cost (e.g. Seal Graveyard),
/// allowing wild Black/Gold Source dice under `BlackAsAnyColor` / `GoldAsAnyColor`
/// without falsely rejecting them via literal-color or Friendly Mana checks.
pub(crate) fn validate_any_color_mana_source(
    state: &GameState,
    player_idx: usize,
    source: &ManaSourceInfo,
) -> Result<Vec<ManaPaymentSource>, String> {
    let wild_override_die = source.source_type == ManaSourceType::Die
        && ((source.color == ManaColor::Gold
            && !is_gold_mana_allowed(state, player_idx)
            && is_rule_active(state, player_idx, RuleOverride::GoldAsAnyColor))
            || (source.color == ManaColor::Black
                && !is_black_mana_allowed(state, player_idx)
                && is_black_die_wild(state, player_idx)));
    if wild_override_die {
        let mut shared_budget = source_dice_budget(state, player_idx);
        let mut used_die_ids = Vec::with_capacity(1);
        return validate_source_die(
            state,
            player_idx,
            source,
            &mut shared_budget,
            &mut used_die_ids,
        )
        .map(|payment| vec![payment]);
    }
    validate_mana_sources_for_costs(
        state,
        player_idx,
        &[source.color],
        std::slice::from_ref(source),
    )
}

/// Validate that `sources` are distinct, currently spendable under day/night and
/// Source die budget rules, and cover `costs` (with Gold wild covering basic
/// colors when allowed or under `GoldAsAnyColor`, and Black Source dice covering
/// basic colors under `BlackAsAnyColor`). Returns a concrete plan for
/// [`consume_mana_payment_plan`].
pub(crate) fn validate_mana_sources_for_costs(
    state: &GameState,
    player_idx: usize,
    costs: &[ManaColor],
    sources: &[ManaSourceInfo],
) -> Result<Vec<ManaPaymentSource>, String> {
    if sources.len() != costs.len() {
        return Err(format!(
            "expected {} mana sources, got {}",
            costs.len(),
            sources.len()
        ));
    }

    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    let black_allowed = is_black_mana_allowed(state, player_idx);
    let gold_die_wild = is_gold_die_wild(state, player_idx);
    let black_die_wild = is_black_die_wild(state, player_idx);
    let player = &state.players[player_idx];

    let mut used_token_indices: Vec<usize> = Vec::with_capacity(sources.len());
    let mut used_die_ids: Vec<SourceDieId> = Vec::with_capacity(sources.len());
    let mut used_crystals = Crystals::default();
    let mut shared_budget = source_dice_budget(state, player_idx);
    let mut plan = Vec::with_capacity(sources.len());

    let mut provided = [0usize; 6];
    let mut gold_tokens_used = 0usize;
    let mut gold_dice_used = 0usize;
    let mut black_dice_used = 0usize;
    let color_slot = |c: ManaColor| match c {
        ManaColor::Red => 0,
        ManaColor::Blue => 1,
        ManaColor::Green => 2,
        ManaColor::White => 3,
        ManaColor::Gold => 4,
        ManaColor::Black => 5,
    };

    for source in sources {
        let is_wild_die = source.source_type == ManaSourceType::Die
            && ((source.color == ManaColor::Gold && gold_die_wild)
                || (source.color == ManaColor::Black && black_die_wild));
        if source.color == ManaColor::Gold && !gold_allowed && !is_wild_die {
            return Err("Gold mana cannot be used under current night mana rules".into());
        }
        if source.color == ManaColor::Black && !black_allowed && !is_wild_die {
            return Err("Black mana cannot be used during Day without an override".into());
        }

        match source.source_type {
            ManaSourceType::Token => {
                let payment = if let Some(index) = find_preferred_token_index(
                    &player.pure_mana,
                    source.color,
                    |idx, t| t.is_immediate_spend() && !used_token_indices.contains(&idx),
                ) {
                    used_token_indices.push(index);
                    ManaPaymentSource::Token {
                        index,
                        color: source.color,
                    }
                } else if has_endless_mana(state, player_idx, source.color) {
                    ManaPaymentSource::Endless(source.color)
                } else {
                    let index =
                        find_unused_token(&player.pure_mana, source.color, &used_token_indices)
                            .ok_or_else(|| format!("missing {:?} mana token", source.color))?;
                    used_token_indices.push(index);
                    ManaPaymentSource::Token {
                        index,
                        color: source.color,
                    }
                };
                if source.color == ManaColor::Gold {
                    gold_tokens_used += 1;
                }
                plan.push(payment);
            }
            ManaSourceType::Crystal => {
                let basic = to_basic_mana_color(source.color)
                    .ok_or_else(|| format!("{:?} is not a valid crystal color", source.color))?;
                if crystal_count(&player.crystals, basic) <= crystal_count(&used_crystals, basic) {
                    return Err(format!("insufficient {basic:?} crystal"));
                }
                increment_crystal_count(&mut used_crystals, basic);
                plan.push(ManaPaymentSource::Crystal(basic));
            }
            ManaSourceType::Die => {
                let payment = validate_source_die(
                    state,
                    player_idx,
                    source,
                    &mut shared_budget,
                    &mut used_die_ids,
                )?;
                if source.color == ManaColor::Gold {
                    gold_dice_used += 1;
                } else if source.color == ManaColor::Black {
                    black_dice_used += 1;
                }
                plan.push(payment);
            }
        }

        provided[color_slot(source.color)] += 1;
    }

    let mut required = [0usize; 6];
    for &cost in costs {
        if cost == ManaColor::Gold && !gold_allowed {
            return Err("Gold mana cost cannot be paid under current night mana rules".into());
        }
        if cost == ManaColor::Black && !black_allowed {
            return Err("Black mana cost cannot be paid during Day without an override".into());
        }
        required[color_slot(cost)] += 1;
    }

    // Black costs require exact Black sources; any surplus Black may only come
    // from Black Source dice under BlackAsAnyColor and may only cover basic costs.
    if provided[5] < required[5] {
        return Err("Black mana sources do not match required Black cost".into());
    }
    let black_wild_surplus = provided[5] - required[5];
    if black_wild_surplus > 0 && (!black_die_wild || black_wild_surplus > black_dice_used) {
        return Err("Black mana sources do not match required Black cost".into());
    }

    // Check basic color coverage and remaining wild budget.
    const BASIC_COLORS: [ManaColor; 4] = [
        ManaColor::Red,
        ManaColor::Blue,
        ManaColor::Green,
        ManaColor::White,
    ];
    let mut basic_shortfall = 0usize;
    let mut blocked_shortfall = 0usize;
    for (slot, &basic_color) in BASIC_COLORS.iter().enumerate() {
        if provided[slot] > required[slot] {
            return Err("provided mana color does not match required cost".into());
        }
        let shortfall = required[slot] - provided[slot];
        basic_shortfall += shortfall;
        if shortfall > 0 && is_gold_die_blocked_for_color(state, basic_color, &used_die_ids) {
            blocked_shortfall += shortfall;
        }
    }

    // Explicit Gold costs must be covered by Gold; wild Gold + wild Black dice
    // must exactly cover basic shortfalls.
    let gold_surplus = provided[4]
        .checked_sub(required[4])
        .ok_or_else(|| "provided Gold mana does not match required cost".to_string())?;
    if gold_surplus + black_wild_surplus != basic_shortfall {
        return Err("provided Gold mana does not match required cost".into());
    }

    if gold_dice_used > 0 && blocked_shortfall > gold_tokens_used + black_wild_surplus {
        return Err(
            "Friendly Mana: cannot use Gold die while an unused matching-color die is in the Source"
                .into(),
        );
    }

    Ok(plan)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::create_solo_game;
    use mk_types::enums::Hero;

    #[test]
    fn reroll_die_changes_color() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let die_id = state.source.dice[0].id.clone();
        let original_color = state.source.dice[0].color;

        // Reroll many times to verify it changes (probabilistic but very unlikely to fail)
        let mut changed = false;
        for _ in 0..100 {
            reroll_die(
                &mut state.source,
                &die_id,
                state.time_of_day,
                &mut state.rng,
            );
            if state.source.dice[0].color != original_color {
                changed = true;
                break;
            }
        }
        assert!(changed, "Die should change color after rerolling 100 times");
    }

    #[test]
    fn reroll_die_resets_taken_by() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let die_id = state.source.dice[0].id.clone();

        // Mark as taken
        state.source.dice[0].taken_by_player_id = Some(state.players[0].id.clone());

        reroll_die(
            &mut state.source,
            &die_id,
            state.time_of_day,
            &mut state.rng,
        );
        assert!(state.source.dice[0].taken_by_player_id.is_none());
    }

    #[test]
    fn return_die_without_reroll_preserves_color() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let die_id = state.source.dice[0].id.clone();
        let original_color = state.source.dice[0].color;

        state.source.dice[0].taken_by_player_id = Some(state.players[0].id.clone());

        return_die_without_reroll(&mut state.source, &die_id, state.time_of_day);
        assert_eq!(state.source.dice[0].color, original_color);
        assert!(state.source.dice[0].taken_by_player_id.is_none());
    }

    #[test]
    fn return_player_dice_rerolls_used() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let die_id = state.source.dice[0].id.clone();

        // Simulate taking a die
        state.source.dice[0].taken_by_player_id = Some(state.players[0].id.clone());
        state.players[0].used_die_ids.push(die_id);

        return_player_dice(&mut state, 0);

        // Die should be released
        assert!(state.source.dice[0].taken_by_player_id.is_none());
    }

    #[test]
    fn return_player_dice_preserves_mana_draw_color() {
        let mut state = create_solo_game(42, Hero::Arythea);
        let die_id = state.source.dice[1].id.clone();
        let original_color = state.source.dice[1].color;

        // Simulate mana draw
        state.source.dice[1].taken_by_player_id = Some(state.players[0].id.clone());
        state.players[0].mana_draw_die_ids.push(die_id);

        return_player_dice(&mut state, 0);

        // Color preserved, but player released
        assert_eq!(state.source.dice[1].color, original_color);
        assert!(state.source.dice[1].taken_by_player_id.is_none());
    }

    #[test]
    fn depletion_day_black_depleted() {
        assert!(is_depleted_for_time(ManaColor::Black, TimeOfDay::Day));
        assert!(!is_depleted_for_time(ManaColor::Gold, TimeOfDay::Day));
        assert!(!is_depleted_for_time(ManaColor::Red, TimeOfDay::Day));
    }

    #[test]
    fn depletion_night_gold_depleted() {
        assert!(is_depleted_for_time(ManaColor::Gold, TimeOfDay::Night));
        assert!(!is_depleted_for_time(ManaColor::Black, TimeOfDay::Night));
        assert!(!is_depleted_for_time(ManaColor::Red, TimeOfDay::Night));
    }

    #[test]
    fn gain_crystal_basic() {
        let mut state = create_solo_game(42, Hero::Arythea);

        assert!(gain_crystal(&mut state.players[0], BasicManaColor::Red));
        assert_eq!(state.players[0].crystals.red, 1);

        assert!(gain_crystal(&mut state.players[0], BasicManaColor::Red));
        assert_eq!(state.players[0].crystals.red, 2);

        assert!(gain_crystal(&mut state.players[0], BasicManaColor::Red));
        assert_eq!(state.players[0].crystals.red, 3);
    }

    #[test]
    fn gain_crystal_overflow_creates_token() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.players[0].crystals.blue = 3;

        assert!(!gain_crystal(&mut state.players[0], BasicManaColor::Blue));
        assert_eq!(state.players[0].crystals.blue, 3); // still 3
        assert_eq!(state.players[0].pure_mana.len(), 1);
        assert_eq!(state.players[0].pure_mana[0].color, ManaColor::Blue);
    }

    #[test]
    fn source_opening_budget_order_independent_for_multi_die_plans_and_limited_combat() {
        use mk_types::ids::{ModifierId, SkillId};
        use mk_types::modifier::{ActiveModifier, ModifierDuration, ModifierScope};

        const MOD_SOURCE_OPENING: &str = "test_source_opening";
        const DIE_BLUE: &str = "d_blue";
        const DIE_GOLD_1: &str = "d_gold_1";
        const DIE_GOLD_2: &str = "d_gold_2";

        let mut state = create_solo_game(42, Hero::Goldyx);
        state.time_of_day = TimeOfDay::Day;
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Crystals::default();

        let player_id = state.players[0].id.clone();
        state.active_modifiers.push(ActiveModifier {
            id: ModifierId::from(MOD_SOURCE_OPENING),
            source: ModifierSource::Skill {
                skill_id: SkillId::from(SKILL_GOLDYX_SOURCE_OPENING),
                player_id: player_id.clone(),
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::ExtraSourceDie,
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });

        // One basic Blue die + two Gold dice.
        state.source.dice = vec![
            SourceDie {
                id: SourceDieId::from(DIE_BLUE),
                color: ManaColor::Blue,
                is_depleted: false,
                taken_by_player_id: None,
            },
            SourceDie {
                id: SourceDieId::from(DIE_GOLD_1),
                color: ManaColor::Gold,
                is_depleted: false,
                taken_by_player_id: None,
            },
            SourceDie {
                id: SourceDieId::from(DIE_GOLD_2),
                color: ManaColor::Gold,
                is_depleted: false,
                taken_by_player_id: None,
            },
        ];

        assert_eq!(
            source_dice_budget(&state, 0),
            SourceDiceBudget {
                total_remaining: 2,
                normal_remaining: 1,
            }
        );

        // plan_mana_payment succeeds regardless of [Blue, Red] vs [Red, Blue] order.
        assert!(plan_mana_payment(&state, 0, &[ManaColor::Blue, ManaColor::Red]).is_some());
        assert!(plan_mana_payment(&state, 0, &[ManaColor::Red, ManaColor::Blue]).is_some());

        // validate_mana_sources_for_costs accepts [Blue, Gold] and [Gold, Blue], rejects [Gold, Gold].
        let blue_info = ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Blue,
            die_id: Some(DIE_BLUE.into()),
        };
        let gold_1_info = ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Gold,
            die_id: Some(DIE_GOLD_1.into()),
        };
        let gold_2_info = ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Gold,
            die_id: Some(DIE_GOLD_2.into()),
        };
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Blue, ManaColor::Red],
            &[blue_info.clone(), gold_1_info.clone()],
        )
        .is_ok());
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Blue],
            &[gold_1_info.clone(), blue_info],
        )
        .is_ok());
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Green],
            &[gold_1_info, gold_2_info],
        )
        .is_err());

        // Out-of-turn Limited Combat preserves base = 0 while keeping Source Opening basic-only slot.
        state.players[0]
            .flags
            .insert(PlayerFlags::IS_OUT_OF_TURN_LIMITED_COMBAT);
        assert_eq!(normal_source_dice_allowance(&state, 0), 0);
        assert_eq!(
            source_dice_budget(&state, 0),
            SourceDiceBudget {
                total_remaining: 1,
                normal_remaining: 0,
            }
        );
        assert!(can_afford_mana_cost(&state, 0, ManaColor::Blue));
        assert!(!can_afford_mana_cost(&state, 0, ManaColor::Red));
    }

    #[test]
    fn is_die_usable_for_payment_blocks_undepleted_gold_under_night_rules() {
        let mut state = crate::setup::create_solo_game(42, Hero::Tovak);
        state.time_of_day = TimeOfDay::Day;
        let necro = state
            .map
            .hexes
            .values()
            .find(|h| h.terrain == Terrain::Plains && h.site.is_none())
            .expect("empty plains hex")
            .coord;
        crate::movement::place_overlay_tile(&mut state, OverlayTileType::Necropolis, necro)
            .unwrap();
        state.players[0].position = Some(necro);

        let gold = SourceDie {
            id: SourceDieId::from("die_gold"),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        };
        let black = SourceDie {
            id: SourceDieId::from("die_black"),
            color: ManaColor::Black,
            is_depleted: true,
            taken_by_player_id: None,
        };

        assert!(is_night_mana_rules(&state, 0));
        assert!(!is_die_usable_for_payment(&gold, &state, 0));
        assert!(is_die_usable_for_payment(&black, &state, 0));

        // AllowGoldAtNight override restores Gold die usability in Necropolis during Day.
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("mod_gold_override"),
            source: ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_AMULET_OF_THE_SUN),
                player_id: state.players[0].id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::AllowGoldAtNight,
            },
            created_at_round: state.round,
            created_by_player_id: state.players[0].id.clone(),
        });
        assert!(is_die_usable_for_payment(&gold, &state, 0));
    }

    #[test]
    fn friendly_mana_gold_die_blocking_and_multi_cost_validation() {
        const DIE_RED_1: &str = "die_red_1";
        const DIE_RED_2: &str = "die_red_2";
        const DIE_GOLD_1: &str = "die_gold_1";
        const DIE_GOLD_2: &str = "die_gold_2";

        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        state.time_of_day = TimeOfDay::Day;
        state.scenario_config.friendly_mana = true;
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        state.source.dice = vec![
            SourceDie {
                id: SourceDieId::from(DIE_RED_1),
                color: ManaColor::Red,
                is_depleted: false,
                taken_by_player_id: None,
            },
            SourceDie {
                id: SourceDieId::from(DIE_GOLD_1),
                color: ManaColor::Gold,
                is_depleted: false,
                taken_by_player_id: None,
            },
        ];

        assert!(is_gold_die_blocked_for_color(&state, ManaColor::Red, &[]));
        assert!(!is_gold_die_blocked_for_color(&state, ManaColor::Blue, &[]));
        assert!(!is_gold_die_blocked_for_color(
            &state,
            ManaColor::Red,
            &[SourceDieId::from(DIE_RED_1)],
        ));
        assert!(is_gold_die_reroll_or_reset_blocked(&state, &state.source.dice[1]));
        assert!(!is_gold_die_reroll_or_reset_blocked(&state, &state.source.dice[0]));

        // With ExtraSourceDie: [Red_1, Gold_1] satisfies [Red, Red] because Red_1 is excluded.
        let player_id = state.players[0].id.clone();
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("mod_extra_die"),
            source: ModifierSource::Card {
                card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_RAGE),
                player_id: player_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::ExtraSourceDie,
            },
            created_at_round: state.round,
            created_by_player_id: player_id,
        });

        let red_1_info = ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Red,
            die_id: Some(DIE_RED_1.into()),
        };
        let gold_1_info = ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Gold,
            die_id: Some(DIE_GOLD_1.into()),
        };
        let red_token_info = ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Red,
            die_id: None,
        };
        let gold_token_info = ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Gold,
            die_id: None,
        };

        // plan_mana_payment for [Red, Red] spends Red_1 then Gold_1.
        let plan = plan_mana_payment(&state, 0, &[ManaColor::Red, ManaColor::Red])
            .expect("[Red, Red] must be payable using Red_1 + Gold_1");
        assert_eq!(
            plan,
            vec![
                ManaPaymentSource::Die {
                    die_id: SourceDieId::from(DIE_RED_1),
                    color: ManaColor::Red,
                },
                ManaPaymentSource::Die {
                    die_id: SourceDieId::from(DIE_GOLD_1),
                    color: ManaColor::Gold,
                },
            ]
        );
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Red],
            &[red_1_info.clone(), gold_1_info.clone()],
        )
        .is_ok());

        // [Red_token, Gold_1] for [Red, Red] fails while Red_1 stays unused in Source.
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Red,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Red],
            &[red_token_info, gold_1_info.clone()],
        )
        .is_err());

        // [Gold_token, Gold_1] for [Red, Blue] succeeds (Gold_token covers Red, Gold_1 covers Blue).
        state.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Blue],
            &[gold_token_info, gold_1_info.clone()],
        )
        .is_ok());

        // With a second unused Red die in Source, [Red_1, Gold_1] for [Red, Red] MUST fail.
        state.source.dice.push(SourceDie {
            id: SourceDieId::from(DIE_RED_2),
            color: ManaColor::Red,
            is_depleted: false,
            taken_by_player_id: None,
        });
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Red],
            &[red_1_info, gold_1_info.clone()],
        )
        .is_err());

        // Explicit [Gold, Red] with [Gold_1, Gold_2] fails because Red_1/Red_2 are unused in Source.
        state.source.dice.push(SourceDie {
            id: SourceDieId::from(DIE_GOLD_2),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        });
        let gold_2_info = ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color: ManaColor::Gold,
            die_id: Some(DIE_GOLD_2.into()),
        };
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Gold, ManaColor::Red],
            &[gold_1_info, gold_2_info],
        )
        .is_err());
    }

    #[test]
    fn wild_color_overrides_multi_cost_friendly_mana_and_isolation() {
        const DIE_RED_1: &str = "die_red_1";
        const DIE_GOLD_1: &str = "die_gold_1";
        const DIE_GOLD_2: &str = "die_gold_2";
        const DIE_BLACK_1: &str = "die_black_1";
        const DIE_BLACK_2: &str = "die_black_2";

        let die_info = |id: &str, color: ManaColor| ManaSourceInfo {
            source_type: ManaSourceType::Die,
            color,
            die_id: Some(id.into()),
        };
        let push_rule = |state: &mut GameState, id: &str, rule: RuleOverride| {
            let pid = state.players[0].id.clone();
            state.active_modifiers.push(mk_types::modifier::ActiveModifier {
                id: mk_types::ids::ModifierId::from(id),
                source: ModifierSource::Card {
                    card_id: mk_types::ids::CardId::from(mk_data::cards::CARD_MANA_STORM),
                    player_id: pid.clone(),
                },
                duration: mk_types::modifier::ModifierDuration::Turn,
                scope: mk_types::modifier::ModifierScope::SelfScope,
                effect: ModifierEffect::RuleOverride { rule },
                created_at_round: state.round,
                created_by_player_id: pid,
            });
        };

        // 1. Friendly Mana + Day + BlackAsAnyColor + GoldAsAnyColor + [Red_1, Gold_1, Black_1].
        let mut state = create_solo_game(42, Hero::Arythea);
        state.time_of_day = TimeOfDay::Day;
        state.scenario_config.friendly_mana = true;
        state.source.dice = vec![
            SourceDie { id: SourceDieId::from(DIE_RED_1), color: ManaColor::Red, is_depleted: false, taken_by_player_id: None },
            SourceDie { id: SourceDieId::from(DIE_GOLD_1), color: ManaColor::Gold, is_depleted: false, taken_by_player_id: None },
            SourceDie { id: SourceDieId::from(DIE_BLACK_1), color: ManaColor::Black, is_depleted: true, taken_by_player_id: None },
        ];
        push_rule(&mut state, "mod_black_wild", RuleOverride::BlackAsAnyColor);
        push_rule(&mut state, "mod_gold_wild", RuleOverride::GoldAsAnyColor);
        push_rule(&mut state, "mod_extra_1", RuleOverride::ExtraSourceDie);

        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red],
            &[die_info(DIE_GOLD_1, ManaColor::Gold)],
        )
        .is_err());
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red],
            &[die_info(DIE_BLACK_1, ManaColor::Black)],
        )
        .is_ok());
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Blue],
            &[die_info(DIE_BLACK_1, ManaColor::Black), die_info(DIE_GOLD_1, ManaColor::Gold)],
        )
        .is_ok());
        // Wild Black die cannot satisfy an explicit Gold cost during Day.
        assert!(validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Gold],
            &[die_info(DIE_BLACK_1, ManaColor::Black)],
        )
        .is_err());

        // 2. Night multi-cost [Red, Blue, Green, White] with 2 Gold + 2 Black Source dice.
        let mut night = create_solo_game(42, Hero::Arythea);
        night.time_of_day = TimeOfDay::Night;
        night.source.dice = vec![
            SourceDie { id: SourceDieId::from(DIE_GOLD_1), color: ManaColor::Gold, is_depleted: true, taken_by_player_id: None },
            SourceDie { id: SourceDieId::from(DIE_GOLD_2), color: ManaColor::Gold, is_depleted: true, taken_by_player_id: None },
            SourceDie { id: SourceDieId::from(DIE_BLACK_1), color: ManaColor::Black, is_depleted: false, taken_by_player_id: None },
            SourceDie { id: SourceDieId::from(DIE_BLACK_2), color: ManaColor::Black, is_depleted: false, taken_by_player_id: None },
        ];
        push_rule(&mut night, "mod_black_wild", RuleOverride::BlackAsAnyColor);
        push_rule(&mut night, "mod_gold_wild", RuleOverride::GoldAsAnyColor);
        for i in 0..3 {
            push_rule(&mut night, &format!("mod_extra_{i}"), RuleOverride::ExtraSourceDie);
        }
        assert!(validate_mana_sources_for_costs(
            &night,
            0,
            &[ManaColor::Red, ManaColor::Blue, ManaColor::Green, ManaColor::White],
            &[
                die_info(DIE_GOLD_1, ManaColor::Gold),
                die_info(DIE_GOLD_2, ManaColor::Gold),
                die_info(DIE_BLACK_1, ManaColor::Black),
                die_info(DIE_BLACK_2, ManaColor::Black),
            ],
        )
        .is_ok());

        // Token isolation at Night: Gold and Black tokens cannot pay basic costs.
        night.players[0].pure_mana = vec![
            ManaToken { color: ManaColor::Gold, source: ManaTokenSource::Effect, cannot_power_spells: false },
            ManaToken { color: ManaColor::Black, source: ManaTokenSource::Effect, cannot_power_spells: false },
        ];
        assert!(validate_mana_sources_for_costs(
            &night,
            0,
            &[ManaColor::Red],
            &[ManaSourceInfo { source_type: ManaSourceType::Token, color: ManaColor::Gold, die_id: None }],
        )
        .is_err());
        assert!(validate_mana_sources_for_costs(
            &night,
            0,
            &[ManaColor::Red],
            &[ManaSourceInfo { source_type: ManaSourceType::Token, color: ManaColor::Black, die_id: None }],
        )
        .is_err());

        // 3. Synthetically depleted Gold die during Day without GoldAsAnyColor stays rejected.
        let mut depleted_gold_day = create_solo_game(42, Hero::Arythea);
        depleted_gold_day.time_of_day = TimeOfDay::Day;
        depleted_gold_day.source.dice = vec![SourceDie {
            id: SourceDieId::from(DIE_GOLD_1),
            color: ManaColor::Gold,
            is_depleted: true,
            taken_by_player_id: None,
        }];
        assert!(usable_source_dice(&depleted_gold_day, 0).all(|d| d.id.as_str() != DIE_GOLD_1));
        assert!(validate_mana_sources_for_costs(
            &depleted_gold_day,
            0,
            &[ManaColor::Red],
            &[die_info(DIE_GOLD_1, ManaColor::Gold)],
        )
        .is_err());

        // 4. Day Dungeon night-mana-rules: Gold die allowed under GoldAsAnyColor, Gold token blocked.
        let mut dungeon = create_solo_game(42, Hero::Arythea);
        dungeon.time_of_day = TimeOfDay::Day;
        dungeon.combat = Some(Box::new(CombatState {
            night_mana_rules: true,
            ..CombatState::default()
        }));
        dungeon.players[0].pure_mana.push(ManaToken {
            color: ManaColor::Gold,
            source: ManaTokenSource::Effect,
            cannot_power_spells: false,
        });
        dungeon.source.dice = vec![SourceDie {
            id: SourceDieId::from(DIE_GOLD_1),
            color: ManaColor::Gold,
            is_depleted: false,
            taken_by_player_id: None,
        }];
        push_rule(&mut dungeon, "mod_gold_wild", RuleOverride::GoldAsAnyColor);
        assert!(is_night_mana_rules(&dungeon, 0));
        assert!(!is_gold_mana_allowed(&dungeon, 0));
        assert!(validate_mana_sources_for_costs(
            &dungeon,
            0,
            &[ManaColor::Green],
            &[ManaSourceInfo { source_type: ManaSourceType::Token, color: ManaColor::Gold, die_id: None }],
        )
        .is_err());
        assert!(validate_mana_sources_for_costs(
            &dungeon,
            0,
            &[ManaColor::Green],
            &[die_info(DIE_GOLD_1, ManaColor::Gold)],
        )
        .is_ok());
    }

    #[test]
    fn immediate_matching_and_gold_tokens_precede_endless_without_duplicate_candidates() {
        let mut state = create_solo_game(42, Hero::Arythea);
        state.time_of_day = TimeOfDay::Day;
        state.source.dice.clear();
        state.players[0].crystals = Crystals::default();
        let player_id = state.players[0].id.clone();
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("mod_endless_green"),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(mk_data::skills::SKILL_ARYTHEA_INVOCATION),
                player_id: player_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Green, ManaColor::Black],
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: true,
            },
            ManaToken {
                color: ManaColor::Gold,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Immediate,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Gold,
                source: ManaTokenSource::Immediate,
                cannot_power_spells: false,
            },
        ];

        let opts = mana_payment_options(&state, 0, ManaColor::Green);
        assert_eq!(
            opts,
            vec![
                ManaPaymentSource::Token {
                    index: 3,
                    color: ManaColor::Green,
                },
                ManaPaymentSource::Token {
                    index: 4,
                    color: ManaColor::Gold,
                },
                ManaPaymentSource::Endless(ManaColor::Green),
                ManaPaymentSource::Token {
                    index: 1,
                    color: ManaColor::Green,
                },
                ManaPaymentSource::Token {
                    index: 2,
                    color: ManaColor::Gold,
                },
            ],
            "Immediate tokens must precede Endless, fallback tokens must follow Endless, and no token index may repeat"
        );
        assert_eq!(
            select_mana_payment(&state, 0, ManaColor::Green),
            Some(ManaPaymentSource::Token {
                index: 3,
                color: ManaColor::Green,
            })
        );
        assert_eq!(
            select_direct_mana_payment(&state, 0, ManaColor::Green),
            Some(ManaPaymentSource::Token {
                index: 3,
                color: ManaColor::Green,
            })
        );

        // Removing Immediate Green leaves Immediate Gold ahead of Endless for wild payment,
        // while direct payment skips wild Gold and picks Endless.
        state.players[0].pure_mana.remove(3);
        assert_eq!(
            select_mana_payment(&state, 0, ManaColor::Green),
            Some(ManaPaymentSource::Token {
                index: 3,
                color: ManaColor::Gold,
            })
        );
        assert_eq!(
            select_direct_mana_payment(&state, 0, ManaColor::Green),
            Some(ManaPaymentSource::Endless(ManaColor::Green))
        );

        // At Night without AllowGoldAtNight, Immediate Gold is unusable and Endless wins.
        state.time_of_day = TimeOfDay::Night;
        assert_eq!(
            select_mana_payment(&state, 0, ManaColor::Green),
            Some(ManaPaymentSource::Endless(ManaColor::Green))
        );

        // Back to Day with no Immediate tokens at all: Endless stays ahead of normal and restricted tokens.
        state.time_of_day = TimeOfDay::Day;
        state.players[0].pure_mana.remove(3);
        assert_eq!(
            select_mana_payment(&state, 0, ManaColor::Green),
            Some(ManaPaymentSource::Endless(ManaColor::Green))
        );
        assert_eq!(
            mana_payment_options(&state, 0, ManaColor::Green),
            vec![
                ManaPaymentSource::Endless(ManaColor::Green),
                ManaPaymentSource::Token {
                    index: 1,
                    color: ManaColor::Green,
                },
                ManaPaymentSource::Token {
                    index: 2,
                    color: ManaColor::Gold,
                },
            ]
        );
    }

    #[test]
    fn validate_mana_sources_consumes_immediate_before_endless_and_tracks_gold_used() {
        const DIE_RED: &str = "die_red_source";
        const DIE_GOLD: &str = "die_gold_source";

        let mut state = create_solo_game(42, Hero::Arythea);
        state.time_of_day = TimeOfDay::Day;
        state.players[0].crystals = Crystals::default();
        let player_id = state.players[0].id.clone();
        state.active_modifiers.push(mk_types::modifier::ActiveModifier {
            id: mk_types::ids::ModifierId::from("mod_endless_green_gold"),
            source: ModifierSource::Skill {
                skill_id: mk_types::ids::SkillId::from(mk_data::skills::SKILL_ARYTHEA_INVOCATION),
                player_id: player_id.clone(),
            },
            duration: mk_types::modifier::ModifierDuration::Turn,
            scope: mk_types::modifier::ModifierScope::SelfScope,
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Green, ManaColor::Gold],
            },
            created_at_round: 1,
            created_by_player_id: player_id,
        });
        state.players[0].pure_mana = vec![
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Effect,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Green,
                source: ManaTokenSource::Immediate,
                cannot_power_spells: false,
            },
            ManaToken {
                color: ManaColor::Gold,
                source: ManaTokenSource::Immediate,
                cannot_power_spells: false,
            },
        ];

        // Duplicate-color [Green, Green] consumes the single Immediate Green first, then falls back to Endless.
        let green_token = ManaSourceInfo {
            source_type: ManaSourceType::Token,
            color: ManaColor::Green,
            die_id: None,
        };
        let plan = validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Green, ManaColor::Green],
            &[green_token.clone(), green_token],
        )
        .expect("duplicate-color payment should succeed");
        assert_eq!(
            plan,
            vec![
                ManaPaymentSource::Token {
                    index: 1,
                    color: ManaColor::Green,
                },
                ManaPaymentSource::Endless(ManaColor::Green),
            ]
        );

        // Friendly Mana: blocked Red shortfall of 1 must be offset by gold_tokens_used incremented
        // when Immediate Gold is chosen ahead of Endless Gold.
        state.scenario_config.friendly_mana = true;
        state.source.dice = vec![
            SourceDie {
                id: SourceDieId::from(DIE_RED),
                color: ManaColor::Red,
                is_depleted: false,
                taken_by_player_id: None,
            },
            SourceDie {
                id: SourceDieId::from(DIE_GOLD),
                color: ManaColor::Gold,
                is_depleted: false,
                taken_by_player_id: None,
            },
        ];
        let plan = validate_mana_sources_for_costs(
            &state,
            0,
            &[ManaColor::Red, ManaColor::Blue],
            &[
                ManaSourceInfo {
                    source_type: ManaSourceType::Token,
                    color: ManaColor::Gold,
                    die_id: None,
                },
                ManaSourceInfo {
                    source_type: ManaSourceType::Die,
                    color: ManaColor::Gold,
                    die_id: Some(DIE_GOLD.into()),
                },
            ],
        )
        .expect("Immediate Gold token must satisfy gold_tokens_used accounting for Friendly Mana");
        assert_eq!(
            plan,
            vec![
                ManaPaymentSource::Token {
                    index: 2,
                    color: ManaColor::Gold,
                },
                ManaPaymentSource::Die {
                    die_id: SourceDieId::from(DIE_GOLD),
                    color: ManaColor::Gold,
                },
            ]
        );
    }
}
