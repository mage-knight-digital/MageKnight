//! Mana source operations — reroll, return dice, crystallize.
//!
//! Matches the mana management logic in:
//! - `packages/core/src/engine/mana/manaSource.ts`
//! - `packages/core/src/engine/commands/endTurn/diceManagement.ts`

use mk_types::enums::*;
use mk_types::ids::SourceDieId;
use mk_types::legal_action::ManaSourceInfo;
use mk_types::modifier::{ModifierEffect, ModifierSource, RuleOverride};
use mk_types::rng::RngState;
use mk_types::state::*;

use crate::card_play::{is_die_available_with_overrides, to_basic_mana_color};
use crate::modifiers::{is_rule_active, modifier_applies_to_player};

const SOURCE_OPENING_SKILL_ID: &str = "goldyx_source_opening";

// =============================================================================
// Die operations
// =============================================================================

/// All 6 mana colors in dice-roll order.
const ALL_MANA_COLORS_ARRAY: [ManaColor; 6] = [
    ManaColor::Red,
    ManaColor::Blue,
    ManaColor::Green,
    ManaColor::White,
    ManaColor::Gold,
    ManaColor::Black,
];

/// Roll a single die: pick a random color from 6 options.
fn roll_die_color(rng: &mut RngState) -> ManaColor {
    let value = rng.next_f64();
    let index = (value * 6.0) as usize;
    ALL_MANA_COLORS_ARRAY[index]
}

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

fn is_round_claim(state: &GameState, die_id: &SourceDieId) -> bool {
    state.active_modifiers.iter().any(|modifier| {
        matches!(
            &modifier.effect,
            ModifierEffect::ManaClaimSustained { claimed_die_id, .. }
            | ModifierEffect::ManaCurse { claimed_die_id, .. } if claimed_die_id == die_id
        )
    })
}

/// Remaining spends from the common pool. Mana Steal reserves its own die.
pub(crate) fn source_dice_remaining(
    state: &GameState,
    player_idx: usize,
    include_source_opening: bool,
) -> usize {
    if is_rule_active(state, player_idx, RuleOverride::SourceBlocked) {
        return 0;
    }

    let player = &state.players[player_idx];
    let extra = state.active_modifiers.iter().filter(|modifier| {
        let is_source_opening = matches!(&modifier.source,
            ModifierSource::Skill { skill_id, .. } if skill_id.as_str() == SOURCE_OPENING_SKILL_ID);
        modifier_applies_to_player(modifier, &player.id)
            && matches!(modifier.effect, ModifierEffect::RuleOverride { rule: RuleOverride::ExtraSourceDie })
            // Source Opening still uses its existing spell allowance until its dedicated rules are implemented.
            && (include_source_opening || !is_source_opening)
    }).count();
    let used = if player.used_die_ids.is_empty() {
        usize::from(player.flags.contains(PlayerFlags::USED_MANA_FROM_SOURCE))
    } else {
        player
            .used_die_ids
            .iter()
            .enumerate()
            .filter(|(index, die_id)| {
                !is_stored_mana_steal(player, die_id.as_str())
                    && !player.used_die_ids[..*index].contains(die_id)
            })
            .count()
    };
    (1 + extra).saturating_sub(used)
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
    shared_remaining: usize,
) -> impl Iterator<Item = &SourceDie> {
    let player = &state.players[player_idx];
    state.source.dice.iter().filter(move |die| {
        is_spendable_mana_steal(player, die) || (shared_remaining > 0 && is_in_source(state, die))
    })
}

/// Source spends that require an exact, undepleted die face.
pub(crate) fn exact_source_dice(
    state: &GameState,
    player_idx: usize,
) -> impl Iterator<Item = &SourceDie> {
    spendable_source_dice(
        state,
        player_idx,
        source_dice_remaining(state, player_idx, false),
    )
    .filter(|die| !die.is_depleted)
}

pub(crate) fn spend_source_die(
    state: &mut GameState,
    player_idx: usize,
    die_id: &str,
    include_source_opening: bool,
) -> bool {
    let remaining = source_dice_remaining(state, player_idx, include_source_opening);
    let Some(id) = spendable_source_dice(state, player_idx, remaining)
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
        die.color = roll_die_color(rng);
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

fn can_return_die(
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

/// Whether Night mana rules currently apply (Night round or Dungeon/Tomb combat).
pub(crate) fn is_night_mana_rules(state: &GameState) -> bool {
    state.time_of_day == TimeOfDay::Night
        || state
            .combat
            .as_ref()
            .is_some_and(|combat| combat.night_mana_rules)
}

/// Whether Gold mana (token or Source die) may stand in for a basic mana color.
pub(crate) fn is_gold_mana_allowed(state: &GameState, player_idx: usize) -> bool {
    !is_night_mana_rules(state)
        || is_rule_active(state, player_idx, RuleOverride::AllowGoldAtNight)
}

/// Whether Black mana (token or Source die) may be spent right now.
pub(crate) fn is_black_mana_allowed(state: &GameState, player_idx: usize) -> bool {
    is_night_mana_rules(state)
        || is_rule_active(state, player_idx, RuleOverride::AllowBlackAtDay)
}

/// Whether a Source die face is usable under current depletion, Dungeon/Tomb
/// night rules, and rule overrides (`AllowGoldAtNight`, `AllowBlackAtDay`).
pub(crate) fn is_die_usable_for_payment(
    die: &SourceDie,
    state: &GameState,
    player_idx: usize,
) -> bool {
    if is_die_available_with_overrides(die, state, player_idx) {
        return true;
    }
    // During Day inside a Dungeon/Tomb, Black dice in the Source are marked
    // depleted by the Day clock, yet Night mana rules make Black dice usable.
    die.color == ManaColor::Black
        && state.time_of_day == TimeOfDay::Day
        && state
            .combat
            .as_ref()
            .is_some_and(|combat| combat.night_mana_rules)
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
/// 1. Matching-color token (restricted `cannot_power_spells` tokens first)
/// 2. Gold wild token (basic colors only, when Gold is allowed; restricted first)
/// 3. Matching-color shared Source die (in the common Source pool)
/// 4. Matching-color reserved Mana Steal die
/// 5. Gold wild shared Source die (basic colors only, when Gold is allowed)
/// 6. Gold wild reserved Mana Steal die (basic colors only, when Gold is allowed)
/// 7. Matching-color crystal (permanent inventory preserved last)
///
/// Keeping payment automatic avoids changing `LegalAction` / WebSocket schemas,
/// preserves RL action encoding and trained checkpoints, and avoids multiplying
/// the combat-search branching factor while still preferring ephemeral turn
/// resources (tokens, then free Source dice) over permanent crystals.
///
/// For multi-mana costs (Altem Mages Blue+Red, Altars), [`plan_mana_payment`]
/// performs an exact search over these priority categories so a greedy pick on
/// an earlier slot (e.g. spending the sole free die on Blue when Blue has a
/// crystal and Red needs the die) never falsely rejects an affordable payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ManaPaymentSource {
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
            Self::Token { color, .. } | Self::Die { color, .. } => *color,
            Self::Crystal(basic) => ManaColor::from(*basic),
        }
    }

    pub(crate) fn to_source_info(&self) -> ManaSourceInfo {
        match self {
            Self::Token { color, .. } => ManaSourceInfo {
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

fn crystal_count(crystals: &Crystals, color: BasicManaColor) -> u8 {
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

fn decrement_crystal_count(crystals: &mut Crystals, color: BasicManaColor) {
    match color {
        BasicManaColor::Red => crystals.red -= 1,
        BasicManaColor::Blue => crystals.blue -= 1,
        BasicManaColor::Green => crystals.green -= 1,
        BasicManaColor::White => crystals.white -= 1,
    }
}

fn find_unused_token(
    tokens: &[ManaToken],
    color: ManaColor,
    used_token_indices: &[usize],
) -> Option<usize> {
    tokens
        .iter()
        .enumerate()
        .find(|(idx, token)| {
            token.color == color && token.cannot_power_spells && !used_token_indices.contains(idx)
        })
        .or_else(|| {
            tokens
                .iter()
                .enumerate()
                .find(|(idx, token)| token.color == color && !used_token_indices.contains(idx))
        })
        .map(|(idx, _)| idx)
}

fn find_unused_die<'a>(
    state: &'a GameState,
    player_idx: usize,
    color: ManaColor,
    shared_remaining: usize,
    in_source_only: bool,
    used_die_ids: &[SourceDieId],
) -> Option<&'a SourceDie> {
    spendable_source_dice(state, player_idx, shared_remaining).find(|die| {
        die.color == color
            && is_in_source(state, die) == in_source_only
            && is_die_usable_for_payment(die, state, player_idx)
            && !used_die_ids.contains(&die.id)
    })
}

struct PaymentSearchState {
    used_token_indices: Vec<usize>,
    used_die_ids: Vec<SourceDieId>,
    used_crystals: Crystals,
    shared_dice_remaining: usize,
    plan: Vec<ManaPaymentSource>,
}

impl PaymentSearchState {
    fn new(state: &GameState, player_idx: usize, capacity: usize) -> Self {
        Self {
            used_token_indices: Vec::with_capacity(capacity),
            used_die_ids: Vec::with_capacity(capacity),
            used_crystals: Crystals::default(),
            shared_dice_remaining: source_dice_remaining(state, player_idx, false),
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
                        self.shared_dice_remaining = self.shared_dice_remaining.saturating_sub(1);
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

/// One representative unused source per priority category for paying `needed`,
/// highest priority first, paired with whether it spends the shared Source budget.
///
/// Within each category, unused resources of the same color/pool are
/// interchangeable, so one representative per category is complete.
fn payment_candidates(
    state: &GameState,
    player_idx: usize,
    needed: ManaColor,
    gold_allowed: bool,
    search: &PaymentSearchState,
) -> Vec<(ManaPaymentSource, bool)> {
    let player = &state.players[player_idx];
    let allow_gold_wild = needed.is_basic() && gold_allowed;

    let mut candidates: Vec<(ManaPaymentSource, bool)> = Vec::with_capacity(7);

    // 1. Matching-color token
    if let Some(index) = find_unused_token(&player.pure_mana, needed, &search.used_token_indices) {
        candidates.push((
            ManaPaymentSource::Token {
                index,
                color: needed,
            },
            false,
        ));
    }

    // 2. Gold wild token (for basic colors when Gold is allowed)
    if allow_gold_wild {
        if let Some(index) =
            find_unused_token(&player.pure_mana, ManaColor::Gold, &search.used_token_indices)
        {
            candidates.push((
                ManaPaymentSource::Token {
                    index,
                    color: ManaColor::Gold,
                },
                false,
            ));
        }
    }

    // 3. Matching-color shared Source die
    if search.shared_dice_remaining > 0 {
        if let Some(die) = find_unused_die(
            state,
            player_idx,
            needed,
            search.shared_dice_remaining,
            true,
            &search.used_die_ids,
        ) {
            candidates.push((
                ManaPaymentSource::Die {
                    die_id: die.id.clone(),
                    color: die.color,
                },
                true,
            ));
        }
    }

    // 4. Matching-color reserved Mana Steal die (does not use shared budget)
    if let Some(die) = find_unused_die(
        state,
        player_idx,
        needed,
        search.shared_dice_remaining,
        false,
        &search.used_die_ids,
    ) {
        candidates.push((
            ManaPaymentSource::Die {
                die_id: die.id.clone(),
                color: die.color,
            },
            false,
        ));
    }

    // 5. Gold wild shared Source die
    if allow_gold_wild && search.shared_dice_remaining > 0 {
        if let Some(die) = find_unused_die(
            state,
            player_idx,
            ManaColor::Gold,
            search.shared_dice_remaining,
            true,
            &search.used_die_ids,
        ) {
            candidates.push((
                ManaPaymentSource::Die {
                    die_id: die.id.clone(),
                    color: die.color,
                },
                true,
            ));
        }
    }

    // 6. Gold wild reserved Mana Steal die
    if allow_gold_wild {
        if let Some(die) = find_unused_die(
            state,
            player_idx,
            ManaColor::Gold,
            search.shared_dice_remaining,
            false,
            &search.used_die_ids,
        ) {
            candidates.push((
                ManaPaymentSource::Die {
                    die_id: die.id.clone(),
                    color: die.color,
                },
                false,
            ));
        }
    }

    // 7. Matching-color crystal
    if let Some(basic) = to_basic_mana_color(needed) {
        if crystal_count(&player.crystals, basic) > crystal_count(&search.used_crystals, basic) {
            candidates.push((ManaPaymentSource::Crystal(basic), false));
        }
    }

    candidates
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

/// Source dice the player may spend right now: within the shared Source budget
/// (or a reserved Mana Steal die) and usable under depletion and night rules.
pub(crate) fn usable_source_dice(
    state: &GameState,
    player_idx: usize,
) -> impl Iterator<Item = &SourceDie> {
    spendable_source_dice(state, player_idx, source_dice_remaining(state, player_idx, false))
        .filter(move |die| is_die_usable_for_payment(die, state, player_idx))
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
    die.is_some_and(|id| spend_source_die(state, player_idx, id.as_str(), false))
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

    let candidates = payment_candidates(state, player_idx, needed, gold_allowed, search);
    for (candidate, uses_shared_die) in candidates {
        match &candidate {
            ManaPaymentSource::Token { index, .. } => search.used_token_indices.push(*index),
            ManaPaymentSource::Die { die_id, .. } => {
                search.used_die_ids.push(die_id.clone());
                if uses_shared_die {
                    search.shared_dice_remaining -= 1;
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
        match &candidate {
            ManaPaymentSource::Token { .. } => {
                search.used_token_indices.pop();
            }
            ManaPaymentSource::Die { .. } => {
                search.used_die_ids.pop();
                if uses_shared_die {
                    search.shared_dice_remaining += 1;
                }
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
    payment_candidates(state, player_idx, color, gold_allowed, &search)
        .into_iter()
        .map(|(source, _)| source)
        .collect()
}

enum BorrowedManaPayment<'a> {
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
            Self::Token { index, color } => ManaPaymentSource::Token { index, color },
            Self::Die { die_id, color } => ManaPaymentSource::Die {
                die_id: die_id.clone(),
                color,
            },
            Self::Crystal(basic) => ManaPaymentSource::Crystal(basic),
        }
    }
}

/// Select the highest-priority mana source to pay a single `color`, short-circuiting
/// on the first eligible source with zero heap allocations.
fn select_borrowed_mana_payment<'a>(
    state: &'a GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<BorrowedManaPayment<'a>> {
    let gold_allowed = is_gold_mana_allowed(state, player_idx);
    if !is_color_spendable(color, gold_allowed, is_black_mana_allowed(state, player_idx)) {
        return None;
    }

    let player = &state.players[player_idx];
    let allow_gold_wild = color.is_basic() && gold_allowed;

    // 1. Matching-color token
    if let Some(index) = find_unused_token(&player.pure_mana, color, &[]) {
        return Some(BorrowedManaPayment::Token { index, color });
    }

    // 2. Gold wild token (basic colors only, when Gold is allowed)
    if allow_gold_wild {
        if let Some(index) = find_unused_token(&player.pure_mana, ManaColor::Gold, &[]) {
            return Some(BorrowedManaPayment::Token {
                index,
                color: ManaColor::Gold,
            });
        }
    }

    let shared_remaining = source_dice_remaining(state, player_idx, false);

    // 3. Matching-color shared Source die
    if shared_remaining > 0 {
        if let Some(die) = find_unused_die(state, player_idx, color, shared_remaining, true, &[]) {
            return Some(BorrowedManaPayment::Die {
                die_id: &die.id,
                color: die.color,
            });
        }
    }

    // 4. Matching-color reserved Mana Steal die
    if let Some(die) = find_unused_die(state, player_idx, color, shared_remaining, false, &[]) {
        return Some(BorrowedManaPayment::Die {
            die_id: &die.id,
            color: die.color,
        });
    }

    // 5. Gold wild shared Source die
    if allow_gold_wild && shared_remaining > 0 {
        if let Some(die) =
            find_unused_die(state, player_idx, ManaColor::Gold, shared_remaining, true, &[])
        {
            return Some(BorrowedManaPayment::Die {
                die_id: &die.id,
                color: die.color,
            });
        }
    }

    // 6. Gold wild reserved Mana Steal die
    if allow_gold_wild {
        if let Some(die) =
            find_unused_die(state, player_idx, ManaColor::Gold, shared_remaining, false, &[])
        {
            return Some(BorrowedManaPayment::Die {
                die_id: &die.id,
                color: die.color,
            });
        }
    }

    // 7. Matching-color crystal
    let basic = to_basic_mana_color(color)?;
    (crystal_count(&player.crystals, basic) > 0).then_some(BorrowedManaPayment::Crystal(basic))
}

/// Select the highest-priority owned mana source to pay a single `color`.
pub(crate) fn select_mana_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<ManaPaymentSource> {
    select_borrowed_mana_payment(state, player_idx, color).map(BorrowedManaPayment::into_owned)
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

/// Consume a pre-validated payment plan, returning the consumed colors in plan order.
pub(crate) fn consume_mana_payment_plan(
    state: &mut GameState,
    player_idx: usize,
    plan: &[ManaPaymentSource],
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
            ManaPaymentSource::Token { .. } => {}
            ManaPaymentSource::Die { die_id, .. } => {
                if !spend_source_die(state, player_idx, die_id.as_str(), false) {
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

    Ok(consumed_colors)
}

/// Consume one mana of `color` using the shared priority order, returning the
/// actual color spent (e.g. `ManaColor::Gold` if paid with Gold).
pub(crate) fn consume_mana_cost(
    state: &mut GameState,
    player_idx: usize,
    color: ManaColor,
) -> Option<ManaColor> {
    let source = select_mana_payment(state, player_idx, color)?;
    consume_mana_payment_plan(state, player_idx, &[source])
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
    consume_mana_payment_plan(state, player_idx, &plan).ok()
}

/// Validate that `sources` are distinct, currently spendable under day/night and
/// Source die budget rules, and cover `costs` (with Gold wild covering basic
/// colors when allowed). Returns a concrete plan for [`consume_mana_payment_plan`].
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
    let player = &state.players[player_idx];

    let mut used_token_indices: Vec<usize> = Vec::with_capacity(sources.len());
    let mut used_die_ids: Vec<SourceDieId> = Vec::with_capacity(sources.len());
    let mut used_crystals = Crystals::default();
    let mut shared_remaining = source_dice_remaining(state, player_idx, false);
    let mut plan = Vec::with_capacity(sources.len());

    let mut provided = [0usize; 6];
    let color_slot = |c: ManaColor| match c {
        ManaColor::Red => 0,
        ManaColor::Blue => 1,
        ManaColor::Green => 2,
        ManaColor::White => 3,
        ManaColor::Gold => 4,
        ManaColor::Black => 5,
    };

    for source in sources {
        if source.color == ManaColor::Gold && !gold_allowed {
            return Err("Gold mana cannot be used under current night mana rules".into());
        }
        if source.color == ManaColor::Black && !black_allowed {
            return Err("Black mana cannot be used during Day without an override".into());
        }

        match source.source_type {
            ManaSourceType::Token => {
                let index = find_unused_token(&player.pure_mana, source.color, &used_token_indices)
                    .ok_or_else(|| format!("missing {:?} mana token", source.color))?;
                used_token_indices.push(index);
                plan.push(ManaPaymentSource::Token {
                    index,
                    color: source.color,
                });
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
                let die_id = source
                    .die_id
                    .as_deref()
                    .ok_or_else(|| "missing die_id for Source die payment".to_string())?;
                let die = spendable_source_dice(state, player_idx, shared_remaining)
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
                if !is_die_usable_for_payment(die, state, player_idx) {
                    return Err(format!("Source die '{die_id}' is depleted"));
                }
                if is_in_source(state, die) {
                    if shared_remaining == 0 {
                        return Err("shared Source die budget exceeded".into());
                    }
                    shared_remaining -= 1;
                }
                used_die_ids.push(die.id.clone());
                plan.push(ManaPaymentSource::Die {
                    die_id: die.id.clone(),
                    color: die.color,
                });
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

    // Black costs require exact Black sources; Gold cannot substitute for Black.
    if provided[5] != required[5] {
        return Err("Black mana sources do not match required Black cost".into());
    }

    // Check basic color coverage and remaining Gold wild budget.
    let mut basic_shortfall = 0usize;
    for slot in 0..4 {
        if provided[slot] > required[slot] {
            return Err("provided mana color does not match required cost".into());
        }
        basic_shortfall += required[slot] - provided[slot];
    }

    // Explicit Gold costs plus basic shortfalls must equal provided Gold.
    if provided[4] != required[4] + basic_shortfall {
        return Err("provided Gold mana does not match required cost".into());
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
}
