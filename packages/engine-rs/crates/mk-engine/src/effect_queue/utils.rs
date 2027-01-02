//! Shared utility functions for the effect queue module.

use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::ids::{CardId, SourceDieId, UnitId};
use mk_types::pending::{
    ChoiceResolution, ContinuationEntry,
};
use mk_types::state::*;

use crate::mana::crystal_count;
use crate::undo::UndoStack;

pub(crate) use super::card_queries::{
    colored_card_offer_entries, eligible_action_hand_indices, eligible_colored_hand_cards,
    eligible_hand_card_indices, hand_card_effect_choices, hand_indices_matching_offer_spells,
    has_eligible_discard_for_attack_card, is_action_card, is_eligible_discard_for_attack_card,
    offer_entries_matching_any_color, offer_entries_matching_color, ColoredHandCardScope,
};

use super::{
    ResolveResult, MAX_CRYSTALS_PER_COLOR,
};

pub(crate) use mk_types::enums::HandCardDestination;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CrystalGainEligibility {
    ExistingBelowMaximum,
    NotOwned,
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
            match eligibility {
                CrystalGainEligibility::ExistingBelowMaximum => {
                    count > 0 && count < MAX_CRYSTALS_PER_COLOR
                }
                CrystalGainEligibility::NotOwned => count == 0,
            }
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

    eligible_unit_offer_indices(unit_offer, |unit| {
        !unit.restricted_from_free_recruit && unit.id != mk_data::units::UNIT_DELPHANA_MASTERS
    })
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

/// Remove the card at `hand_idx` from `player.hand` and place it in `destination`.
/// Discarding sets `PlayerFlags::DISCARDED_CARD_THIS_TURN`; throwing away does not.
pub(crate) fn move_hand_card_to_destination(
    player: &mut PlayerState,
    hand_idx: usize,
    destination: HandCardDestination,
) {
    let card_id = player.hand.remove(hand_idx);
    match destination {
        HandCardDestination::Discard => {
            player.discard.push(card_id);
            player.flags.insert(PlayerFlags::DISCARDED_CARD_THIS_TURN);
        }
        HandCardDestination::Removed => {
            player.removed_cards.push(card_id);
        }
    }
}

pub(crate) fn select_colored_hand_card(
    player: &mut PlayerState,
    hand_index: usize,
    excluded_card_id: &str,
    scope: ColoredHandCardScope,
    destination: HandCardDestination,
) -> Option<(CardId, BasicManaColor)> {
    let (_, color) = eligible_colored_hand_cards(&player.hand, Some(excluded_card_id), None, scope)
        .into_iter()
        .find(|(index, _)| *index == hand_index)?;
    let card_id = player.hand.remove(hand_index);
    match destination {
        HandCardDestination::Discard => player.discard.push(card_id.clone()),
        HandCardDestination::Removed => player.removed_cards.push(card_id.clone()),
    }
    Some((card_id, color))
}

pub(super) fn draw_one_card(player: &mut PlayerState) -> bool {
    if let Some(card_id) = player.draw_top() {
        player.hand.push(card_id);
        true
    } else {
        false
    }
}

/// Whether the player can pay the optional Blue mana cost for lake movement
/// (`SongOfWindLake` / `SecretWaysLake`), including wild Gold mana when allowed.
pub(crate) fn can_pay_blue_lake_mana(state: &GameState, player_idx: usize) -> bool {
    crate::mana::can_afford_mana_cost(state, player_idx, ManaColor::Blue)
}

/// Pay the optional Blue mana cost for lake movement (`token -> source die -> crystal`),
/// returning the consumed `ManaColor` (`Blue` or `Gold`) when successful.
pub(crate) fn consume_blue_lake_mana(state: &mut GameState, player_idx: usize) -> Option<ManaColor> {
    crate::mana::consume_mana_cost(state, player_idx, ManaColor::Blue)
}

/// Replenish the spell offer from the deck. Returns true if a new spell was revealed.
pub fn replenish_spell_offer(state: &mut GameState) -> bool {
    mk_data::offers::replenish_offer_top(&mut state.offers.spells, &mut state.decks.spell_deck)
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

/// Return true if a combat enemy is active, visible, not Volkare, and not Arcane Immune.
pub(super) fn is_spell_targetable_enemy(enemy: &CombatEnemy) -> bool {
    !enemy.is_defeated
        && !enemy.is_summoner_hidden
        && !enemy.is_volkare()
        && !crate::combat_resolution::enemy_definition(enemy)
            .is_some_and(|d| d.abilities.contains(&EnemyAbilityType::ArcaneImmunity))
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
    if continuation.is_empty() && state.players[player_idx].pending.mana_overload.is_none() {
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
        CardEffect::TerrainBasedBlock { bonus: existing } => CardEffect::TerrainBasedBlock {
            bonus: existing + bonus,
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

/// Apply a `CardBoost` bonus (Concentration `+2`, Will Focus `+3`) to a target Action card's
/// powered effect.
///
/// Unlike [`scale_effect`] (used by `CardEffect::Scaling` and `DiscardForBonus`), `CardBoost`
/// adds `bonus` **only** to Move, Influence, Block, and Attack values; other effects
/// (`GainHealing`, `GainMana`, `DrawCards`, `GainFame`, `ChangeReputation`, `GainCrystal`,
/// modifiers, etc.) pass through unchanged.
pub(super) fn boost_card_effect(effect: &CardEffect, bonus: u32) -> CardEffect {
    match effect {
        // Direct Move / Influence / Block / Attack effects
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
        CardEffect::TerrainBasedBlock { bonus: existing } => CardEffect::TerrainBasedBlock {
            bonus: existing + bonus,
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
        CardEffect::GainAttackBowResolved {
            amount,
            combat_type,
            element,
        } => CardEffect::GainAttackBowResolved {
            amount: amount + bonus,
            combat_type: *combat_type,
            element: *element,
        },
        CardEffect::PureMagic { amount } => CardEffect::PureMagic {
            amount: amount + bonus,
        },
        CardEffect::PeacefulMomentAction {
            influence,
            allow_refresh,
        } => CardEffect::PeacefulMomentAction {
            influence: influence + bonus,
            allow_refresh: *allow_refresh,
        },
        CardEffect::SongOfWindPowered { move_boost } => CardEffect::SongOfWindPowered {
            move_boost: move_boost + bonus,
        },
        CardEffect::PowerOfCrystalsPowered { move_boost } => CardEffect::PowerOfCrystalsPowered {
            move_boost: move_boost + bonus,
        },

        // Structural recursion
        CardEffect::Compound { effects } => CardEffect::Compound {
            effects: effects.iter().map(|e| boost_card_effect(e, bonus)).collect(),
        },
        CardEffect::Choice { options } => CardEffect::Choice {
            options: options.iter().map(|o| boost_card_effect(o, bonus)).collect(),
        },
        CardEffect::Conditional {
            condition,
            then_effect,
            else_effect,
        } => CardEffect::Conditional {
            condition: condition.clone(),
            then_effect: Box::new(boost_card_effect(then_effect, bonus)),
            else_effect: else_effect
                .as_ref()
                .map(|e| Box::new(boost_card_effect(e, bonus))),
        },
        CardEffect::Scaling {
            factor,
            base_effect,
            bonus_per_count,
            maximum,
        } => CardEffect::Scaling {
            factor: factor.clone(),
            base_effect: Box::new(boost_card_effect(base_effect, bonus)),
            bonus_per_count: *bonus_per_count,
            maximum: *maximum,
        },
        CardEffect::DiscardCost {
            count,
            filter_wounds,
            wounds_only,
            then_effect,
        } => CardEffect::DiscardCost {
            count: *count,
            filter_wounds: *filter_wounds,
            wounds_only: *wounds_only,
            then_effect: Box::new(boost_card_effect(then_effect, bonus)),
        },
        CardEffect::DiscardForBonus {
            choice_options,
            bonus_per_card,
            max_discards,
            discard_filter,
        } => CardEffect::DiscardForBonus {
            choice_options: choice_options
                .iter()
                .map(|o| boost_card_effect(o, bonus))
                .collect(),
            bonus_per_card: *bonus_per_card,
            max_discards: *max_discards,
            discard_filter: *discard_filter,
        },
        CardEffect::DiscardForAttack {
            attacks_by_color,
            destination,
        } => CardEffect::DiscardForAttack {
            attacks_by_color: attacks_by_color
                .iter()
                .map(|(color, attack)| (*color, boost_card_effect(attack, bonus)))
                .collect(),
            destination: *destination,
        },

        // Non-qualifying effects (Heal, Mana, Draw, Fame, Reputation, Crystal, modifiers, etc.)
        // pass through unchanged per Concentration / Will Focus rules.
        other => other.clone(),
    }
}

/// Replenish the advanced action offer from the deck after one is taken.
/// Returns true if a new card was revealed from the deck.
pub fn replenish_aa_offer(state: &mut GameState) -> bool {
    mk_data::offers::replenish_offer_top(
        &mut state.offers.advanced_actions,
        &mut state.decks.advanced_action_deck,
    )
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
