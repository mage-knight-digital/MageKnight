//! Shared utility functions for the effect queue module.

use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, SourceDieId, UnitId};
use mk_types::modifier::RuleOverride;
use mk_types::pending::{
    ChoiceResolution, ContinuationEntry,
};
use mk_types::state::*;

use crate::undo::UndoStack;

pub(crate) use super::card_queries::{
    colored_card_offer_entries, eligible_action_hand_indices, eligible_colored_hand_cards,
    eligible_hand_card_indices, hand_card_effect_choices, is_action_card, ColoredHandCardScope,
};

use super::{
    ResolveResult, MAX_CRYSTALS_PER_COLOR, WOUND_CARD_ID,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HandCardDestination {
    Discard,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CrystalGainEligibility {
    AnyBelowMaximum,
    ExistingBelowMaximum,
}

/// Return crystal colors eligible for a card that gains one crystal.
pub(crate) fn eligible_crystal_gain_colors(
    crystals: &Crystals,
    eligibility: CrystalGainEligibility,
) -> Vec<BasicManaColor> {
    [BasicManaColor::Red, BasicManaColor::Blue, BasicManaColor::Green, BasicManaColor::White]
        .into_iter()
        .filter(|&color| {
            let count = crystal_count(crystals, color);
            count < MAX_CRYSTALS_PER_COLOR
                && (eligibility == CrystalGainEligibility::AnyBelowMaximum || count > 0)
        })
        .collect()
}

pub(super) fn eligible_unit_offer_indices(
    unit_offer: &[UnitId],
    is_eligible: impl Fn(&mk_data::units::UnitDefinition) -> bool,
) -> Vec<usize> {
    unit_offer
        .iter()
        .enumerate()
        .filter_map(|(index, unit_id)| {
            mk_data::units::get_unit(unit_id.as_str())
                .filter(|unit| is_eligible(unit))
                .map(|_| index)
        })
        .collect()
}

/// Return offered units eligible for Free Recruit when the player has a command slot.
pub(crate) fn free_recruit_unit_indices(
    unit_offer: &[UnitId],
    has_command_slot: bool,
) -> Vec<usize> {
    if !has_command_slot {
        return Vec::new();
    }

    eligible_unit_offer_indices(unit_offer, |unit| !unit.restricted_from_free_recruit)
}

/// Return untaken, undepleted basic-color source dice with their mana colors.
pub(crate) fn available_basic_source_dice(state: &GameState) -> Vec<(SourceDieId, BasicManaColor)> {
    state.source.dice.iter()
        .filter(|die| crate::mana::is_in_source(state, die) && !die.is_depleted)
        .filter_map(|die| {
            let color = to_basic_mana_color(die.color)?;
            Some((die.id.clone(), color))
        })
        .collect()
}

/// Skip when there are no eligible targets, auto-resolve one, or present a no-op choice for many.
pub(crate) fn resolve_eligible_noop_choice<T>(
    eligible: Vec<T>,
    resolve_single: impl FnOnce(T) -> ResolveResult,
    resolution_for_many: impl FnOnce(Vec<T>) -> ChoiceResolution,
) -> ResolveResult {
    let options = vec![CardEffect::Noop; eligible.len()];
    resolve_choice_options(
        eligible,
        options,
        |target, _| resolve_single(target),
        resolution_for_many,
    )
}

/// Resolve aligned choice data and effects: skip none, auto-resolve one, or prompt for many.
pub(crate) fn resolve_choice_options<T>(
    choice_data: Vec<T>,
    options: Vec<CardEffect>,
    resolve_single: impl FnOnce(T, CardEffect) -> ResolveResult,
    resolution_for_many: impl FnOnce(Vec<T>) -> ChoiceResolution,
) -> ResolveResult {
    debug_assert_eq!(choice_data.len(), options.len());
    match choice_data.len() {
        0 => ResolveResult::Skipped,
        1 => {
            let choice = choice_data
                .into_iter()
                .next()
                .expect("one choice option has one corresponding item");
            let effect = options
                .into_iter()
                .next()
                .expect("one choice item has one corresponding effect");
            resolve_single(choice, effect)
        }
        _ => ResolveResult::NeedsChoiceWith(options, resolution_for_many(choice_data)),
    }
}

pub(crate) fn select_colored_hand_card(
    player: &mut PlayerState,
    hand_index: usize,
    excluded_card_id: &str,
    scope: ColoredHandCardScope,
    destination: HandCardDestination,
) -> Option<(CardId, BasicManaColor)> {
    let (_, color) = eligible_colored_hand_cards(&player.hand, excluded_card_id, scope)
        .into_iter()
        .find(|(index, _)| *index == hand_index)?;
    let card_id = player.hand.remove(hand_index);
    match destination {
        HandCardDestination::Discard => player.discard.push(card_id.clone()),
        HandCardDestination::Removed => player.removed_cards.push(card_id.clone()),
    }
    Some((card_id, color))
}

pub(super) fn discard_eligible_cards(
    state: &mut GameState,
    player_idx: usize,
    discard_count: usize,
    filter: DiscardForBonusFilter,
) {
    let player = &mut state.players[player_idx];
    let initial_hand_size = player.hand.len();
    let mut remaining = discard_count;

    match filter {
        DiscardForBonusFilter::WoundOnly => {
            // Discard wounds only
            let mut i = 0;
            while i < player.hand.len() && remaining > 0 {
                if player.hand[i].as_str() == WOUND_CARD_ID {
                    let discarded = player.hand.remove(i);
                    player.discard.push(discarded);
                    remaining -= 1;
                } else {
                    i += 1;
                }
            }
        }
        DiscardForBonusFilter::AnyMaxOneWound => {
            // Discard any cards (up to 1 wound). Prefer non-wounds first.
            // First pass: discard non-wound cards
            let mut i = 0;
            while i < player.hand.len() && remaining > 0 {
                if player.hand[i].as_str() != WOUND_CARD_ID {
                    let discarded = player.hand.remove(i);
                    player.discard.push(discarded);
                    remaining -= 1;
                } else {
                    i += 1;
                }
            }
            // Second pass: discard one wound if still needed
            if remaining > 0 {
                if let Some(wound_idx) = player
                    .hand
                    .iter()
                    .position(|c| c.as_str() == WOUND_CARD_ID)
                {
                    let discarded = player.hand.remove(wound_idx);
                    player.discard.push(discarded);
                }
            }
        }
    }

    if player.hand.len() < initial_hand_size {
        player
            .flags
            .insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
    }
}

pub(super) fn draw_one_card(player: &mut PlayerState) -> bool {
    if let Some(card_id) = player.draw_top() {
        player.hand.push(card_id);
        true
    } else {
        false
    }
}

/// Consume a mana source (token, crystal, or die).
pub(super) fn consume_mana_source(
    state: &mut GameState,
    player_idx: usize,
    source: &mk_types::legal_action::ManaSourceInfo,
) {
    let player = &mut state.players[player_idx];
    match source.source_type {
        ManaSourceType::Token => {
            if let Some(idx) = player.pure_mana.iter().position(|t| t.color == source.color) {
                player.pure_mana.remove(idx);
            }
        }
        ManaSourceType::Crystal => {
            if let Some(basic) = to_basic_mana_color(source.color) {
                decrement_crystal(&mut player.crystals, basic);
                increment_crystal(&mut player.spent_crystals_this_turn, basic);
            }
        }
        ManaSourceType::Die => {
            if let Some(die_id) = &source.die_id {
                crate::mana::spend_source_die(state, player_idx, die_id, false);
            }
        }
    }
}

enum LakeManaPayment {
    Token { index: usize, color: ManaColor },
    Die { id: SourceDieId, color: ManaColor },
    BlueCrystal,
}

fn find_preferred_token(tokens: &[ManaToken], color: ManaColor) -> Option<usize> {
    tokens
        .iter()
        .position(|token| token.color == color && token.cannot_power_spells)
        .or_else(|| tokens.iter().position(|token| token.color == color))
}

fn find_preferred_die(
    state: &GameState,
    player_idx: usize,
    remaining_dice: usize,
    color: ManaColor,
) -> Option<SourceDieId> {
    let is_eligible = |die: &&SourceDie| {
        die.color == color
            && crate::card_play::is_die_available_with_overrides(die, state, player_idx)
    };
    crate::mana::spendable_source_dice(state, player_idx, remaining_dice)
        .filter(is_eligible)
        .find(|die| crate::mana::is_in_source(state, die))
        .or_else(|| {
            crate::mana::spendable_source_dice(state, player_idx, remaining_dice).find(is_eligible)
        })
        .map(|die| die.id.clone())
}

fn select_blue_lake_mana(state: &GameState, player_idx: usize) -> Option<LakeManaPayment> {
    let player = &state.players[player_idx];
    let night = state.time_of_day == TimeOfDay::Night
        || state
            .combat
            .as_ref()
            .is_some_and(|combat| combat.night_mana_rules);
    let allow_gold = !night
        || crate::card_play::is_rule_active(state, player_idx, RuleOverride::AllowGoldAtNight);

    if let Some(index) = find_preferred_token(&player.pure_mana, ManaColor::Blue) {
        return Some(LakeManaPayment::Token {
            index,
            color: ManaColor::Blue,
        });
    }
    if allow_gold {
        if let Some(index) = find_preferred_token(&player.pure_mana, ManaColor::Gold) {
            return Some(LakeManaPayment::Token {
                index,
                color: ManaColor::Gold,
            });
        }
    }

    let remaining_dice = crate::mana::source_dice_remaining(state, player_idx, false);
    if let Some(id) = find_preferred_die(state, player_idx, remaining_dice, ManaColor::Blue) {
        return Some(LakeManaPayment::Die {
            id,
            color: ManaColor::Blue,
        });
    }
    if allow_gold {
        if let Some(id) = find_preferred_die(state, player_idx, remaining_dice, ManaColor::Gold) {
            return Some(LakeManaPayment::Die {
                id,
                color: ManaColor::Gold,
            });
        }
    }

    if player.crystals.blue > 0 {
        return Some(LakeManaPayment::BlueCrystal);
    }

    None
}

/// Whether the player can pay the optional Blue mana cost for lake movement
/// (`SongOfWindLake` / `SecretWaysLake`), including wild Gold mana when allowed.
pub(crate) fn can_pay_blue_lake_mana(state: &GameState, player_idx: usize) -> bool {
    select_blue_lake_mana(state, player_idx).is_some()
}

/// Pay the optional Blue mana cost for lake movement (`token -> source die -> crystal`),
/// returning the consumed `ManaColor` (`Blue` or `Gold`) when successful.
pub(super) fn consume_blue_lake_mana(state: &mut GameState, player_idx: usize) -> Option<ManaColor> {
    match select_blue_lake_mana(state, player_idx)? {
        LakeManaPayment::Token { index, color } => {
            state.players[player_idx].pure_mana.remove(index);
            Some(color)
        }
        LakeManaPayment::Die { id, color } => {
            crate::mana::spend_source_die(state, player_idx, id.as_str(), false).then_some(color)
        }
        LakeManaPayment::BlueCrystal => {
            let player = &mut state.players[player_idx];
            player.crystals.blue -= 1;
            player.spent_crystals_this_turn.blue += 1;
            Some(ManaColor::Blue)
        }
    }
}

pub(super) fn increment_crystal(c: &mut Crystals, color: BasicManaColor) {
    let slot = match color {
        BasicManaColor::Red => &mut c.red,
        BasicManaColor::Blue => &mut c.blue,
        BasicManaColor::Green => &mut c.green,
        BasicManaColor::White => &mut c.white,
    };
    *slot += 1;
}

/// Replenish the spell offer from the deck. Returns true if a new spell was revealed.
pub fn replenish_spell_offer(state: &mut GameState) -> bool {
    if let Some(card_id) = state.decks.spell_deck.pop() {
        state.offers.spells.push(card_id);
        true
    } else {
        false
    }
}

pub(crate) fn gain_crystal_color(state: &mut GameState, player_idx: usize, color: BasicManaColor) {
    let crystals = &mut state.players[player_idx].crystals;
    let slot = match color {
        BasicManaColor::Red => &mut crystals.red,
        BasicManaColor::Blue => &mut crystals.blue,
        BasicManaColor::Green => &mut crystals.green,
        BasicManaColor::White => &mut crystals.white,
    };
    if *slot < MAX_CRYSTALS_PER_COLOR {
        *slot += 1;
    } else {
        // Overflow: gain mana token instead
        let mana_color = ManaColor::from(color);
        state.players[player_idx].pure_mana.push(ManaToken {
            color: mana_color,
            source: ManaTokenSource::Crystal,
            cannot_power_spells: false,
        });
    }
}

/// Helper: convert ManaColor to BasicManaColor if it's a basic color.
pub(super) fn to_basic_mana_color(color: ManaColor) -> Option<BasicManaColor> {
    match color {
        ManaColor::Red => Some(BasicManaColor::Red),
        ManaColor::Blue => Some(BasicManaColor::Blue),
        ManaColor::Green => Some(BasicManaColor::Green),
        ManaColor::White => Some(BasicManaColor::White),
        _ => None, // Gold and Black are not crystallizable
    }
}

/// Add amount to the appropriate element field of ElementalValues.
pub(super) fn add_to_elemental(values: &mut ElementalValues, element: Element, amount: u32) {
    match element {
        Element::Physical => values.physical += amount,
        Element::Fire => values.fire += amount,
        Element::Ice => values.ice += amount,
        Element::ColdFire => values.cold_fire += amount,
    }
}

/// Collect unique basic token colors in `player.pure_mana`, plus whether a Gold token is present.
pub(super) fn basic_tokens(player: &PlayerState) -> (Vec<BasicManaColor>, bool) {
    let mut colors = Vec::new();
    let mut gold = false;
    for token in &player.pure_mana {
        if token.color == ManaColor::Gold {
            gold = true;
        } else if let Some(color) = to_basic_mana_color(token.color) {
            if !colors.contains(&color) {
                colors.push(color);
            }
        }
    }
    (colors, gold)
}

/// Return true if a combat enemy is active, visible, and not Arcane Immune.
pub(super) fn is_spell_targetable_enemy(enemy: &CombatEnemy) -> bool {
    !enemy.is_defeated
        && !enemy.is_summoner_hidden
        && !is_enemy_arcane_immune_by_id(enemy.enemy_id.as_str())
}

pub(super) fn is_enemy_arcane_immune_by_id(enemy_id: &str) -> bool {
    mk_data::enemies::get_enemy(enemy_id)
        .map(|d| d.abilities.contains(&EnemyAbilityType::ArcaneImmunity))
        .unwrap_or(false)
}

/// Wrapper for gain_crystal_color (no return value, for use in ChoiceResolution handlers).
pub(super) fn apply_gain_crystal_color(state: &mut GameState, player_idx: usize, color: BasicManaColor) {
    gain_crystal_color(state, player_idx, color);
}

/// Resume continuation after a ChoiceResolution is fully handled.
pub(super) fn resume_continuation(
    state: &mut GameState,
    player_idx: usize,
    source_card_id: Option<CardId>,
    continuation: Vec<ContinuationEntry>,
    undo: Option<&mut UndoStack>,
) {
    if continuation.is_empty() {
        return;
    }
    super::continuation::run_continuation(
        state,
        player_idx,
        continuation,
        super::continuation::PendingChoiceAttribution::optional_card(source_card_id),
        undo,
    );
}

/// Create a scaled copy of an effect with bonus added to its amount.
pub(super) fn scale_effect(effect: &CardEffect, bonus: u32) -> CardEffect {
    match effect {
        CardEffect::GainMove { amount } => CardEffect::GainMove {
            amount: amount + bonus,
        },
        CardEffect::GainInfluence { amount } => CardEffect::GainInfluence {
            amount: amount + bonus,
        },
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        } => CardEffect::GainAttack {
            amount: amount + bonus,
            combat_type: *combat_type,
            element: *element,
        },
        CardEffect::GainBlock { amount, element } => CardEffect::GainBlock {
            amount: amount + bonus,
            element: *element,
        },
        CardEffect::GainHealing { amount } => CardEffect::GainHealing {
            amount: amount + bonus,
        },
        CardEffect::GainMana { color, amount } => CardEffect::GainMana {
            color: *color,
            amount: amount + bonus,
        },
        CardEffect::DrawCards { count } => CardEffect::DrawCards {
            count: count + bonus,
        },
        CardEffect::GainFame { amount } => CardEffect::GainFame {
            amount: amount + bonus,
        },
        CardEffect::ChangeReputation { amount } => CardEffect::ChangeReputation {
            amount: amount + bonus as i32,
        },
        CardEffect::AttackWithDefeatBonus {
            amount,
            combat_type,
            element,
            reputation_per_defeat,
            fame_per_defeat,
            armor_reduction_per_defeat,
        } => CardEffect::AttackWithDefeatBonus {
            amount: amount + bonus,
            combat_type: *combat_type,
            element: *element,
            reputation_per_defeat: *reputation_per_defeat,
            fame_per_defeat: *fame_per_defeat,
            armor_reduction_per_defeat: *armor_reduction_per_defeat,
        },
        // Recursive structural handling
        CardEffect::Compound { effects } => CardEffect::Compound {
            effects: effects.iter().map(|e| scale_effect(e, bonus)).collect(),
        },
        CardEffect::Choice { options } => CardEffect::Choice {
            options: options.iter().map(|o| scale_effect(o, bonus)).collect(),
        },
        CardEffect::Conditional {
            condition,
            then_effect,
            else_effect,
        } => CardEffect::Conditional {
            condition: condition.clone(),
            then_effect: Box::new(scale_effect(then_effect, bonus)),
            else_effect: else_effect
                .as_ref()
                .map(|e| Box::new(scale_effect(e, bonus))),
        },
        CardEffect::Scaling {
            factor,
            base_effect,
            bonus_per_count,
            maximum,
        } => CardEffect::Scaling {
            factor: factor.clone(),
            base_effect: Box::new(scale_effect(base_effect, bonus)),
            bonus_per_count: *bonus_per_count,
            maximum: *maximum,
        },
        // For effects without a simple "amount", return unchanged.
        other => other.clone(),
    }
}

/// Replenish the advanced action offer from the deck after one is taken.
/// Returns true if a new card was revealed from the deck.
pub fn replenish_aa_offer(state: &mut GameState) -> bool {
    if !state.decks.advanced_action_deck.is_empty() {
        let new_card = state.decks.advanced_action_deck.remove(0);
        state.offers.advanced_actions.insert(0, new_card);
        true
    } else {
        false
    }
}

pub(super) fn crystal_count(c: &Crystals, color: BasicManaColor) -> u8 {
    match color {
        BasicManaColor::Red => c.red,
        BasicManaColor::Blue => c.blue,
        BasicManaColor::Green => c.green,
        BasicManaColor::White => c.white,
    }
}

pub(super) fn decrement_crystal(c: &mut Crystals, color: BasicManaColor) {
    let slot = match color {
        BasicManaColor::Red => &mut c.red,
        BasicManaColor::Blue => &mut c.blue,
        BasicManaColor::Green => &mut c.green,
        BasicManaColor::White => &mut c.white,
    };
    *slot = slot.saturating_sub(1);
}
