//! Shared, read-only queries for hand cards and card offers.

use mk_data::cards::CardDefinition;
use mk_types::effect::CardEffect;
use mk_types::enums::{BasicManaColor, DeedCardType};
use mk_types::ids::CardId;
use mk_types::state::GameState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColoredHandCardScope {
    /// Basic and Advanced Action cards only (Book of Wisdom, Tome of All Spells).
    ActionCards,
    /// Any card with a basic mana color (Basic Action, Advanced Action, or Spell —
    /// Magic Talent basic).
    AllColored,
}

impl ColoredHandCardScope {
    /// Resolve the primary basic mana color of `card_id` under this scope.
    pub(crate) fn card_color(self, card_id: &CardId) -> Option<BasicManaColor> {
        self.card_colors(card_id).first().copied()
    }

    /// Resolve all basic mana colors of `card_id` under this scope (1 for single-color,
    /// 2 for Ultimate Edition dual-color AAs, empty for wounds/artifacts).
    pub(crate) fn card_colors(
        self,
        card_id: &CardId,
    ) -> arrayvec::ArrayVec<BasicManaColor, 2> {
        match self {
            Self::ActionCards => mk_data::cards::action_card_colors(card_id.as_str()),
            Self::AllColored => mk_data::cards::card_colors(card_id.as_str()),
        }
    }
}

/// Return hand indices that satisfy a card-specific eligibility rule.
pub(crate) fn eligible_hand_card_indices(
    hand: &[CardId],
    is_eligible: impl Fn(&CardId) -> bool,
) -> Vec<usize> {
    hand.iter()
        .enumerate()
        .filter(|(_, card_id)| is_eligible(card_id))
        .map(|(index, _)| index)
        .collect()
}

/// Return hand indices for basic and advanced action cards.
pub(crate) fn eligible_action_hand_indices(hand: &[CardId]) -> Vec<usize> {
    eligible_hand_card_indices(hand, is_action_card)
}

/// Check whether a card ID refers to a basic or advanced action card.
pub(crate) fn is_action_card(card_id: &CardId) -> bool {
    mk_data::cards::get_card(card_id.as_str()).is_some_and(|definition| {
        matches!(
            definition.card_type,
            DeedCardType::BasicAction | DeedCardType::AdvancedAction
        )
    })
}

/// Check whether `card_id` is an Action card with any printed color in `attacks_by_color`.
pub(crate) fn is_eligible_discard_for_attack_card(
    card_id: &CardId,
    attacks_by_color: &[(BasicManaColor, CardEffect)],
) -> bool {
    is_action_card(card_id)
        && mk_data::cards::action_card_colors(card_id.as_str())
            .into_iter()
            .any(|color| {
                attacks_by_color
                    .iter()
                    .any(|(attack_color, _)| *attack_color == color)
            })
}

/// Check whether `hand` contains an Action card matching `attacks_by_color`,
/// optionally excluding `excluded_hand_index`.
pub(crate) fn has_eligible_discard_for_attack_card(
    hand: &[CardId],
    excluded_hand_index: Option<usize>,
    attacks_by_color: &[(BasicManaColor, CardEffect)],
) -> bool {
    hand.iter().enumerate().any(|(idx, card_id)| {
        excluded_hand_index != Some(idx)
            && is_eligible_discard_for_attack_card(card_id, attacks_by_color)
    })
}

/// Check whether a card ID refers to a Spell, Basic Action, or Advanced Action
/// matching `color` (including either color of a dual-color AA). Excludes colored
/// Artifacts (e.g. Ring artifacts).
pub(crate) fn is_spell_or_action_of_color(card_id: &CardId, color: BasicManaColor) -> bool {
    mk_data::cards::card_has_color(card_id.as_str(), color)
}

/// Check whether `source_card_id` qualifies as a standalone single Action card for
/// *Fire Gem*, *Ice Shard*, and *Ghostly Elixir*.
///
/// Excludes `None` (sideways cards, units, skills), Spells, Artifacts, Wounds,
/// `Concentration`/`Will Focus` combos, and `Maximal Effect` combos (which leave `Maximal Effect`
/// on top of `play_area` while executing the removed target card).
pub(crate) fn is_eligible_single_action_card_source(
    state: &GameState,
    player_idx: usize,
    source_card_id: Option<&CardId>,
) -> bool {
    let Some(card_id) = source_card_id else {
        return false;
    };
    if !is_action_card(card_id)
        || card_id.as_str() == mk_data::cards::CARD_CONCENTRATION
        || card_id.as_str() == mk_data::cards::CARD_GOLDYX_WILL_FOCUS
        || card_id.as_str() == mk_data::cards::CARD_MAXIMAL_EFFECT
    {
        return false;
    }
    if state.players[player_idx]
        .flags
        .contains(mk_types::state::PlayerFlags::CARD_BOOST_COMBO_ACTIVE)
    {
        return false;
    }
    if state.players[player_idx]
        .play_area
        .last()
        .is_some_and(|c| c.as_str() == mk_data::cards::CARD_MAXIMAL_EFFECT)
    {
        return false;
    }
    true
}

/// Pair eligible hand indices with effects derived from their corresponding cards.
pub(crate) fn hand_card_effect_choices(
    hand: &[CardId],
    is_eligible: impl Fn(&CardId) -> bool,
    effect_for_card: impl Fn(&CardId) -> CardEffect,
) -> (Vec<usize>, Vec<CardEffect>) {
    let eligible_indices = eligible_hand_card_indices(hand, is_eligible);
    let options = eligible_indices
        .iter()
        .map(|index| effect_for_card(&hand[*index]))
        .collect();
    (eligible_indices, options)
}

/// Collect offer cards with their original indices and resolved basic mana colors.
pub(crate) fn colored_card_offer_entries(
    offer: &[CardId],
    color_for_card: impl Fn(&str) -> Option<BasicManaColor>,
) -> Vec<(usize, CardId, BasicManaColor)> {
    offer
        .iter()
        .enumerate()
        .filter_map(|(index, card_id)| {
            let color = color_for_card(card_id.as_str())?;
            Some((index, card_id.clone(), color))
        })
        .collect()
}

/// Collect `(hand_index, color)` for hand cards matching `scope`, excluding any
/// entry matching `excluded_card_id` or `excluded_hand_index`.
pub(crate) fn eligible_colored_hand_cards(
    hand: &[CardId],
    excluded_card_id: Option<&str>,
    excluded_hand_index: Option<usize>,
    scope: ColoredHandCardScope,
) -> Vec<(usize, BasicManaColor)> {
    hand.iter()
        .enumerate()
        .filter_map(|(index, card_id)| {
            if excluded_hand_index == Some(index)
                || excluded_card_id.is_some_and(|id| card_id.as_str() == id)
            {
                return None;
            }
            Some((index, scope.card_color(card_id)?))
        })
        .collect()
}

/// Collect offer cards matching any color in `colors`, preserving offer index order
/// and returning each matching offer slot at most once.
pub(crate) fn offer_entries_matching_any_color(
    offer: &[CardId],
    colors: &[BasicManaColor],
) -> Vec<(usize, CardId)> {
    offer
        .iter()
        .enumerate()
        .filter(|(_, card_id)| {
            colors
                .iter()
                .any(|&color| mk_data::cards::card_has_color(card_id.as_str(), color))
        })
        .map(|(index, card_id)| (index, card_id.clone()))
        .collect()
}

/// Collect offer cards matching `color`, preserving offer index order.
pub(crate) fn offer_entries_matching_color(
    offer: &[CardId],
    color: BasicManaColor,
) -> Vec<(usize, CardId)> {
    offer_entries_matching_any_color(offer, &[color])
}

/// Return hand indices of colored cards matching `scope` (excluding optional
/// `excluded_card_id` and `excluded_hand_index`) whose color (either color for
/// dual-color AAs) matches at least one spell in `state.offers.spells` satisfying
/// `spell_matches`.
pub(crate) fn hand_indices_matching_offer_spells(
    state: &GameState,
    player_idx: usize,
    scope: ColoredHandCardScope,
    excluded_card_id: Option<&str>,
    excluded_hand_index: Option<usize>,
    mut spell_matches: impl FnMut(&CardId, &CardDefinition) -> bool,
) -> Vec<usize> {
    let mut color_has_matching_spell = [None; 4];
    let color_slot = |color: BasicManaColor| match color {
        BasicManaColor::Red => 0,
        BasicManaColor::Blue => 1,
        BasicManaColor::Green => 2,
        BasicManaColor::White => 3,
    };
    let offer_spells =
        colored_card_offer_entries(&state.offers.spells, mk_data::cards::get_spell_color);

    state.players[player_idx]
        .hand
        .iter()
        .enumerate()
        .filter_map(|(index, card_id)| {
            if excluded_hand_index == Some(index)
                || excluded_card_id.is_some_and(|id| card_id.as_str() == id)
            {
                return None;
            }
            let colors = scope.card_colors(card_id);
            let has_match = colors.into_iter().any(|color| {
                let slot = color_slot(color);
                *color_has_matching_spell[slot].get_or_insert_with(|| {
                    offer_spells.iter().any(|(_, spell_id, spell_color)| {
                        *spell_color == color
                            && mk_data::cards::get_spell_card(spell_id.as_str())
                                .is_some_and(|spell_def| spell_matches(spell_id, &spell_def))
                    })
                })
            });
            has_match.then_some(index)
        })
        .collect()
}

