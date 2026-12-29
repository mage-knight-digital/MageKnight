//! Offer deck setup and replenishment for advanced actions and spells.
//!
//! Manages the card offers (face-up display) and draw decks for AAs and spells.
//! Convention: index 0 = newest (top), last index = oldest (removed at round refresh).

use crate::cards::{
    ADVANCED_ACTION_IDS, CARD_ENERGY_FLOW, CARD_MANA_CLAIM, CARD_MANA_MELTDOWN, CARD_MIND_READ,
    SPELL_IDS,
};
use mk_types::ids::CardId;
use mk_types::rng::RngState;

/// Number of cards in the advanced action offer.
pub const AA_OFFER_SIZE: usize = 3;

/// Number of cards in the spell offer.
pub const SPELL_OFFER_SIZE: usize = 3;

/// All 44 advanced action card IDs in deterministic order.
pub fn all_advanced_action_ids() -> Vec<&'static str> {
    ADVANCED_ACTION_IDS.to_vec()
}

/// All 24 spell card IDs in deterministic order.
pub fn all_spell_ids() -> Vec<&'static str> {
    SPELL_IDS.to_vec()
}

/// Shuffle the AA pool, draw initial offer of 3.
/// Returns `(deck, offer)` where deck has remaining cards and offer has 3.
pub fn create_aa_deck_and_offer(rng: &mut RngState) -> (Vec<CardId>, Vec<CardId>) {
    let mut pool: Vec<CardId> = all_advanced_action_ids()
        .into_iter()
        .map(CardId::from)
        .collect();
    rng.shuffle(&mut pool);

    let offer: Vec<CardId> = pool.drain(..AA_OFFER_SIZE).collect();
    (pool, offer)
}

/// Shuffle the spell pool, draw initial offer of 3.
/// Returns `(deck, offer)` where deck has remaining cards and offer has 3.
pub fn create_spell_deck_and_offer(rng: &mut RngState) -> (Vec<CardId>, Vec<CardId>) {
    create_spell_deck_and_offer_excluding(rng, &[])
}

/// The four competitive Spells (109-112) whose powered effects target other
/// players. Solo scenarios remove them from the Spell deck.
pub const COMPETITIVE_SPELL_IDS: [&str; 4] = [
    CARD_MANA_MELTDOWN,
    CARD_MANA_CLAIM,
    CARD_ENERGY_FLOW,
    CARD_MIND_READ,
];

/// Like [`create_spell_deck_and_offer`], but removes `excluded` spell IDs from
/// the pool before shuffling.
pub fn create_spell_deck_and_offer_excluding(
    rng: &mut RngState,
    excluded: &[&str],
) -> (Vec<CardId>, Vec<CardId>) {
    let mut pool: Vec<CardId> = all_spell_ids()
        .into_iter()
        .filter(|id| !excluded.contains(id))
        .map(CardId::from)
        .collect();
    rng.shuffle(&mut pool);

    let offer: Vec<CardId> = pool.drain(..SPELL_OFFER_SIZE).collect();
    (pool, offer)
}

/// Draw the top card from `deck` (index 0) and insert it at the top slot of
/// `offer` (index 0), shifting remaining offer cards down.
/// Returns `true` iff a card was drawn from `deck` (`docs/rules/rulebook.md:326`).
pub fn replenish_offer_top(offer: &mut Vec<CardId>, deck: &mut Vec<CardId>) -> bool {
    if deck.is_empty() {
        return false;
    }
    let new_card = deck.remove(0);
    offer.insert(0, new_card);
    true
}

/// Remove the card at `offer_index` from `offer` and replenish from the top of
/// `deck` into slot 0 (`docs/rules/rulebook.md:326,867`).
/// Returns `None` without mutating `offer` or `deck` if `offer_index` is out of bounds.
/// Otherwise returns `Some((removed_card, replenished))`.
pub fn take_from_offer_at(
    offer: &mut Vec<CardId>,
    deck: &mut Vec<CardId>,
    offer_index: usize,
) -> Option<(CardId, bool)> {
    if offer_index >= offer.len() {
        return None;
    }
    let removed = offer.remove(offer_index);
    let replenished = replenish_offer_top(offer, deck);
    Some((removed, replenished))
}

/// Remove a card from `offer` by ID and replenish from the top of `deck` into
/// slot 0 (`docs/rules/rulebook.md:326,867`).
/// Returns `None` without mutating `offer` or `deck` if the card is not in `offer`.
/// Otherwise returns `Some((removed_card, replenished))`.
pub fn take_from_offer(
    offer: &mut Vec<CardId>,
    deck: &mut Vec<CardId>,
    card_id: &str,
) -> Option<(CardId, bool)> {
    let pos = offer.iter().position(|c| c.as_str() == card_id)?;
    take_from_offer_at(offer, deck, pos)
}

/// End-of-round offer refresh with optional middle-card removal and replenish-to-size.
///
/// Convention: `offer[0]` is newest (top), `offer[len - 1]` is oldest (bottom).
/// When `remove_bottom` is `true`, the bottom-most card is pushed to the bottom of `deck`.
/// When `remove_middle` is `true`, the middle card is also pushed to the bottom of `deck`
/// (only if the offer had a middle card — `offer.len() >= target_size` when removing bottom
/// here, or `offer.len() >= 2` when the caller already popped bottom externally, e.g. via
/// `process_dummy_offer_gains`). Then cards are drawn from the top of `deck` to `offer[0]`
/// until `offer.len() >= target_size` or `deck` is empty.
pub fn refresh_offer_slots(
    offer: &mut Vec<CardId>,
    deck: &mut Vec<CardId>,
    target_size: usize,
    remove_bottom: bool,
    remove_middle: bool,
) {
    let can_remove_middle = remove_middle
        && if remove_bottom {
            offer.len() >= target_size
        } else {
            offer.len() >= 2
        };

    if remove_bottom {
        if let Some(oldest) = offer.pop() {
            deck.push(oldest);
        }
    }

    if can_remove_middle {
        if let Some(middle) = offer.pop() {
            deck.push(middle);
        }
    }

    while offer.len() < target_size && replenish_offer_top(offer, deck) {}
}

/// End-of-round offer refresh: remove the oldest card (last index),
/// push it to the bottom of the deck, then draw a new card from the
/// top of the deck to the top of the offer (index 0).
///
/// If the offer is empty or deck is empty, this is a partial no-op.
pub fn refresh_offer(offer: &mut Vec<CardId>, deck: &mut Vec<CardId>) {
    let target_size = offer.len().max(1);
    refresh_offer_slots(offer, deck, target_size, true, false);
}

/// Draw the top card from the AA deck into the monastery offer.
/// Returns the drawn CardId, or None if the deck is empty.
pub fn draw_monastery_aa(
    monastery_offer: &mut Vec<CardId>,
    aa_deck: &mut Vec<CardId>,
) -> Option<CardId> {
    if aa_deck.is_empty() {
        return None;
    }
    let card = aa_deck.remove(0);
    monastery_offer.push(card.clone());
    Some(card)
}

/// Remove a card from the monastery offer by ID.
/// Unlike the main offer, monastery AAs are NOT replenished.
pub fn take_from_monastery_offer(monastery_offer: &mut Vec<CardId>, card_id: &str) {
    if let Some(pos) = monastery_offer.iter().position(|c| c.as_str() == card_id) {
        monastery_offer.remove(pos);
    }
}

/// End-of-round Advanced Action + Monastery offer refresh enforcing the rulebook
/// AA deck shortage hierarchy (`docs/rules/rulebook.md`):
///
/// 1. Return old `monastery_offer` cards to the bottom of `aa_deck` FIRST.
/// 2. Refresh/top up the main `aa_offer` to [`AA_OFFER_SIZE`] (partial refill if short).
/// 3. Deal up to `unburned_monastery_count` new monastery AAs from the remaining deck
///    (giving 0 if the deck is exhausted after filling the main AA offer).
pub fn refresh_aa_offer_prioritizing_shortage(
    aa_offer: &mut Vec<CardId>,
    monastery_offer: &mut Vec<CardId>,
    aa_deck: &mut Vec<CardId>,
    unburned_monastery_count: usize,
    remove_bottom: bool,
    remove_middle: bool,
) {
    let old_monastery_aas = std::mem::take(monastery_offer);
    aa_deck.extend(old_monastery_aas);

    refresh_offer_slots(aa_offer, aa_deck, AA_OFFER_SIZE, remove_bottom, remove_middle);

    for _ in 0..unburned_monastery_count {
        if draw_monastery_aa(monastery_offer, aa_deck).is_none() {
            break;
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_aa_ids_has_44_entries() {
        let ids = all_advanced_action_ids();
        assert_eq!(ids.len(), 44, "Expected 44 advanced action IDs, got {}", ids.len());
        // No duplicates
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 44, "Duplicate AA IDs found");
    }

    #[test]
    fn all_spell_ids_has_24_entries() {
        let ids = all_spell_ids();
        assert_eq!(ids.len(), 24, "Expected 24 spell IDs, got {}", ids.len());
        // No duplicates
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 24, "Duplicate spell IDs found");
    }

    #[test]
    fn create_aa_deck_and_offer_sizes() {
        let mut rng = RngState::new(42);
        let (deck, offer) = create_aa_deck_and_offer(&mut rng);
        assert_eq!(offer.len(), AA_OFFER_SIZE);
        assert_eq!(deck.len(), 44 - AA_OFFER_SIZE);
        assert_eq!(deck.len() + offer.len(), 44);
    }

    #[test]
    fn refresh_aa_offer_shortage_fills_main_before_monastery() {
        let mut aa_offer = vec![CardId::from(crate::cards::CARD_AGILITY)];
        let mut monastery_offer = vec![CardId::from(crate::cards::CARD_DIPLOMACY)];
        let mut aa_deck = Vec::new();

        refresh_aa_offer_prioritizing_shortage(
            &mut aa_offer,
            &mut monastery_offer,
            &mut aa_deck,
            1,
            true,
            false,
        );

        assert_eq!(aa_offer.len(), 2);
        assert!(aa_offer.contains(&CardId::from(crate::cards::CARD_AGILITY)));
        assert!(aa_offer.contains(&CardId::from(crate::cards::CARD_DIPLOMACY)));
        assert!(monastery_offer.is_empty());
        assert!(aa_deck.is_empty());
    }

    #[test]
    fn refresh_aa_offer_shortage_starves_monastery_when_exact_fill() {
        let mut aa_offer = vec![
            CardId::from(crate::cards::CARD_AGILITY),
            CardId::from(crate::cards::CARD_DIPLOMACY),
        ];
        let mut monastery_offer = vec![CardId::from(crate::cards::CARD_IN_NEED)];
        let mut aa_deck = Vec::new();

        refresh_aa_offer_prioritizing_shortage(
            &mut aa_offer,
            &mut monastery_offer,
            &mut aa_deck,
            2,
            true,
            false,
        );

        assert_eq!(aa_offer.len(), AA_OFFER_SIZE);
        assert!(monastery_offer.is_empty());
        assert!(aa_deck.is_empty());
    }

    #[test]
    fn refresh_aa_offer_shortage_deals_monastery_from_remainder_only() {
        let mut aa_offer = vec![
            CardId::from(crate::cards::CARD_AGILITY),
            CardId::from(crate::cards::CARD_DIPLOMACY),
        ];
        let mut monastery_offer = vec![CardId::from(crate::cards::CARD_IN_NEED)];
        let mut aa_deck = vec![CardId::from(crate::cards::CARD_INTIMIDATE)];

        refresh_aa_offer_prioritizing_shortage(
            &mut aa_offer,
            &mut monastery_offer,
            &mut aa_deck,
            2,
            true,
            false,
        );

        assert_eq!(aa_offer.len(), AA_OFFER_SIZE);
        assert_eq!(monastery_offer.len(), 1);
        assert!(aa_deck.is_empty());
    }

    #[test]
    fn create_spell_deck_and_offer_sizes() {
        let mut rng = RngState::new(42);
        let (deck, offer) = create_spell_deck_and_offer(&mut rng);
        assert_eq!(offer.len(), SPELL_OFFER_SIZE);
        assert_eq!(deck.len(), 24 - SPELL_OFFER_SIZE);
        assert_eq!(deck.len() + offer.len(), 24);
    }

    #[test]
    fn competitive_spells_are_real_spells() {
        let all = all_spell_ids();
        for id in COMPETITIVE_SPELL_IDS {
            assert!(all.contains(&id), "{id} should be a spell");
        }
    }

    #[test]
    fn spell_deck_excluding_competitive_spells() {
        let mut rng = RngState::new(42);
        let (deck, offer) = create_spell_deck_and_offer_excluding(&mut rng, &COMPETITIVE_SPELL_IDS);
        assert_eq!(offer.len(), SPELL_OFFER_SIZE);
        assert_eq!(deck.len() + offer.len(), 24 - COMPETITIVE_SPELL_IDS.len());
        for card in deck.iter().chain(offer.iter()) {
            assert!(
                !COMPETITIVE_SPELL_IDS.contains(&card.as_str()),
                "competitive spell {} should be removed",
                card.as_str()
            );
        }
    }

    #[test]
    fn spell_deck_excluding_nothing_matches_default() {
        let mut rng1 = RngState::new(7);
        let mut rng2 = RngState::new(7);
        let default = create_spell_deck_and_offer(&mut rng1);
        let excluding = create_spell_deck_and_offer_excluding(&mut rng2, &[]);
        assert_eq!(default, excluding);
    }

    #[test]
    fn create_aa_deterministic() {
        let mut rng1 = RngState::new(99);
        let (deck1, offer1) = create_aa_deck_and_offer(&mut rng1);
        let mut rng2 = RngState::new(99);
        let (deck2, offer2) = create_aa_deck_and_offer(&mut rng2);
        assert_eq!(offer1, offer2);
        assert_eq!(deck1, deck2);
    }

    #[test]
    fn take_from_offer_at_replenishes_top_slot_for_every_position() {
        use crate::cards::{
            CARD_AGILITY, CARD_BLOOD_RAGE, CARD_DIPLOMACY, CARD_IN_NEED, CARD_INTIMIDATE,
        };
        let cases = [
            (0, CARD_AGILITY, [CARD_BLOOD_RAGE, CARD_DIPLOMACY, CARD_IN_NEED]),
            (1, CARD_DIPLOMACY, [CARD_BLOOD_RAGE, CARD_AGILITY, CARD_IN_NEED]),
            (2, CARD_IN_NEED, [CARD_BLOOD_RAGE, CARD_AGILITY, CARD_DIPLOMACY]),
        ];

        for (index, expected_removed, expected_offer) in cases {
            let mut offer = vec![
                CardId::from(CARD_AGILITY),
                CardId::from(CARD_DIPLOMACY),
                CardId::from(CARD_IN_NEED),
            ];
            let mut deck = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];

            let result = take_from_offer_at(&mut offer, &mut deck, index);

            assert_eq!(result, Some((CardId::from(expected_removed), true)));
            assert_eq!(offer, expected_offer.map(CardId::from));
            assert_eq!(deck, vec![CardId::from(CARD_INTIMIDATE)]);
        }
    }

    #[test]
    fn take_from_offer_by_id_replenishes_top_slot_for_every_position() {
        use crate::cards::{
            CARD_AGILITY, CARD_BLOOD_RAGE, CARD_DIPLOMACY, CARD_IN_NEED, CARD_INTIMIDATE,
        };
        let cases = [
            (CARD_AGILITY, [CARD_BLOOD_RAGE, CARD_DIPLOMACY, CARD_IN_NEED]),
            (CARD_DIPLOMACY, [CARD_BLOOD_RAGE, CARD_AGILITY, CARD_IN_NEED]),
            (CARD_IN_NEED, [CARD_BLOOD_RAGE, CARD_AGILITY, CARD_DIPLOMACY]),
        ];

        for (target, expected_offer) in cases {
            let mut offer = vec![
                CardId::from(CARD_AGILITY),
                CardId::from(CARD_DIPLOMACY),
                CardId::from(CARD_IN_NEED),
            ];
            let mut deck = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];

            let result = take_from_offer(&mut offer, &mut deck, target);

            assert_eq!(result, Some((CardId::from(target), true)));
            assert_eq!(offer, expected_offer.map(CardId::from));
            assert_eq!(deck, vec![CardId::from(CARD_INTIMIDATE)]);
        }
    }

    #[test]
    fn take_from_offer_empty_deck_shrinks_and_reports_unreplenished() {
        use crate::cards::{CARD_AGILITY, CARD_DIPLOMACY};
        let mut offer_by_index = vec![CardId::from(CARD_AGILITY), CardId::from(CARD_DIPLOMACY)];
        let mut deck_by_index: Vec<CardId> = vec![];
        assert_eq!(
            take_from_offer_at(&mut offer_by_index, &mut deck_by_index, 0),
            Some((CardId::from(CARD_AGILITY), false))
        );
        assert_eq!(offer_by_index, vec![CardId::from(CARD_DIPLOMACY)]);
        assert!(deck_by_index.is_empty());

        let mut offer_by_id = vec![CardId::from(CARD_AGILITY), CardId::from(CARD_DIPLOMACY)];
        let mut deck_by_id: Vec<CardId> = vec![];
        assert_eq!(
            take_from_offer(&mut offer_by_id, &mut deck_by_id, CARD_AGILITY),
            Some((CardId::from(CARD_AGILITY), false))
        );
        assert_eq!(offer_by_id, vec![CardId::from(CARD_DIPLOMACY)]);
        assert!(deck_by_id.is_empty());
    }

    #[test]
    fn take_from_offer_oob_or_absent_returns_none_without_mutation() {
        use crate::cards::{
            CARD_AGILITY, CARD_BLOOD_RAGE, CARD_DIPLOMACY, CARD_FIREBALL, CARD_IN_NEED,
        };
        let initial_offer = vec![
            CardId::from(CARD_AGILITY),
            CardId::from(CARD_DIPLOMACY),
            CardId::from(CARD_IN_NEED),
        ];
        let initial_deck = vec![CardId::from(CARD_BLOOD_RAGE)];

        let mut offer = initial_offer.clone();
        let mut deck = initial_deck.clone();
        assert_eq!(take_from_offer_at(&mut offer, &mut deck, 3), None);
        assert_eq!(offer, initial_offer);
        assert_eq!(deck, initial_deck);

        assert_eq!(take_from_offer(&mut offer, &mut deck, CARD_FIREBALL), None);
        assert_eq!(offer, initial_offer);
        assert_eq!(deck, initial_deck);
    }

    #[test]
    fn replenish_offer_top_draws_deck_top_to_offer_top_or_returns_false() {
        use crate::cards::{CARD_AGILITY, CARD_BLOOD_RAGE, CARD_DIPLOMACY, CARD_INTIMIDATE};
        let mut offer = vec![CardId::from(CARD_AGILITY), CardId::from(CARD_DIPLOMACY)];
        let mut deck = vec![CardId::from(CARD_BLOOD_RAGE), CardId::from(CARD_INTIMIDATE)];

        assert!(replenish_offer_top(&mut offer, &mut deck));
        assert_eq!(
            offer,
            vec![
                CardId::from(CARD_BLOOD_RAGE),
                CardId::from(CARD_AGILITY),
                CardId::from(CARD_DIPLOMACY),
            ]
        );
        assert_eq!(deck, vec![CardId::from(CARD_INTIMIDATE)]);

        let mut empty_deck: Vec<CardId> = vec![];
        let offer_before = offer.clone();
        assert!(!replenish_offer_top(&mut offer, &mut empty_deck));
        assert_eq!(offer, offer_before);
        assert!(empty_deck.is_empty());
    }

    #[test]
    fn refresh_offer_cycles_oldest() {
        let mut offer = vec![
            CardId::from("newest"),
            CardId::from("middle"),
            CardId::from("oldest"),
        ];
        let mut deck = vec![
            CardId::from("d1"),
            CardId::from("d2"),
        ];

        refresh_offer(&mut offer, &mut deck);

        // "oldest" moved to deck bottom, "d1" drawn to offer top
        assert_eq!(offer.len(), 3);
        assert_eq!(offer[0].as_str(), "d1");
        assert_eq!(offer[1].as_str(), "newest");
        assert_eq!(offer[2].as_str(), "middle");
        assert_eq!(deck.len(), 2);
        assert_eq!(deck[0].as_str(), "d2");
        assert_eq!(deck[1].as_str(), "oldest");
    }

    #[test]
    fn refresh_offer_empty_deck() {
        let mut offer = vec![
            CardId::from("a"),
            CardId::from("b"),
        ];
        let mut deck: Vec<CardId> = vec![];

        refresh_offer(&mut offer, &mut deck);

        // "b" popped from offer → pushed to deck (deck = ["b"]),
        // then "b" drawn from deck top → inserted at offer[0].
        // Result: offer = ["b", "a"], deck = []
        assert_eq!(offer.len(), 2);
        assert_eq!(offer[0].as_str(), "b");
        assert_eq!(offer[1].as_str(), "a");
        assert!(deck.is_empty());
    }

    #[test]
    fn all_aa_ids_resolve_via_get_card() {
        for id in all_advanced_action_ids() {
            assert!(
                crate::cards::get_card(id).is_some(),
                "AA '{}' not found in get_card()",
                id
            );
        }
    }

    #[test]
    fn all_spell_ids_resolve_via_get_card() {
        for id in all_spell_ids() {
            assert!(
                crate::cards::get_card(id).is_some(),
                "Spell '{}' not found in get_card()",
                id
            );
        }
    }

    #[test]
    fn draw_monastery_aa_from_deck() {
        use crate::cards::{CARD_BLOOD_RAGE, CARD_ICE_BOLT};
        let mut monastery_offer: Vec<CardId> = vec![];
        let mut aa_deck = vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_ICE_BOLT),
        ];

        let drawn = draw_monastery_aa(&mut monastery_offer, &mut aa_deck);
        assert_eq!(drawn, Some(CardId::from(CARD_BLOOD_RAGE)));
        assert_eq!(monastery_offer.len(), 1);
        assert_eq!(monastery_offer[0].as_str(), CARD_BLOOD_RAGE);
        assert_eq!(aa_deck.len(), 1);
    }

    #[test]
    fn draw_monastery_aa_empty_deck() {
        let mut monastery_offer: Vec<CardId> = vec![];
        let mut aa_deck: Vec<CardId> = vec![];

        let drawn = draw_monastery_aa(&mut monastery_offer, &mut aa_deck);
        assert_eq!(drawn, None);
        assert!(monastery_offer.is_empty());
    }

    #[test]
    fn take_from_monastery_offer_no_replenish() {
        use crate::cards::{CARD_BLOOD_RAGE, CARD_ICE_BOLT};
        let mut monastery_offer = vec![
            CardId::from(CARD_BLOOD_RAGE),
            CardId::from(CARD_ICE_BOLT),
        ];

        take_from_monastery_offer(&mut monastery_offer, CARD_BLOOD_RAGE);
        assert_eq!(monastery_offer.len(), 1);
        assert_eq!(monastery_offer[0].as_str(), CARD_ICE_BOLT);
    }

    #[test]
    fn take_from_monastery_offer_nonexistent_noop() {
        use crate::cards::CARD_BLOOD_RAGE;
        let mut monastery_offer = vec![CardId::from(CARD_BLOOD_RAGE)];

        take_from_monastery_offer(&mut monastery_offer, "nonexistent");
        assert_eq!(monastery_offer.len(), 1);
    }

    #[test]
    fn refresh_offer_slots_removes_bottom_and_middle_and_replenishes() {
        let mut offer = vec![CardId::from("A"), CardId::from("B"), CardId::from("C")];
        let mut deck = vec![CardId::from("D"), CardId::from("E"), CardId::from("F")];

        refresh_offer_slots(&mut offer, &mut deck, AA_OFFER_SIZE, true, true);

        assert_eq!(
            offer,
            vec![CardId::from("E"), CardId::from("D"), CardId::from("A")]
        );
        assert_eq!(
            deck,
            vec![CardId::from("F"), CardId::from("C"), CardId::from("B")]
        );
    }

    #[test]
    fn refresh_offer_slots_bottom_already_removed_removes_middle_and_replenishes() {
        // Simulates offer [A, B, C] after process_dummy_offer_gains popped C.
        let mut offer = vec![CardId::from("A"), CardId::from("B")];
        let mut deck = vec![CardId::from("D"), CardId::from("E")];

        refresh_offer_slots(&mut offer, &mut deck, AA_OFFER_SIZE, false, true);

        assert_eq!(
            offer,
            vec![CardId::from("E"), CardId::from("D"), CardId::from("A")]
        );
        assert_eq!(deck, vec![CardId::from("B")]);
    }

    #[test]
    fn refresh_offer_slots_partial_offer_skips_middle_removal() {
        let mut offer = vec![CardId::from("A"), CardId::from("B")];
        let mut deck = vec![CardId::from("D"), CardId::from("E")];

        refresh_offer_slots(&mut offer, &mut deck, AA_OFFER_SIZE, true, true);

        assert_eq!(
            offer,
            vec![CardId::from("E"), CardId::from("D"), CardId::from("A")]
        );
        assert_eq!(deck, vec![CardId::from("B")]);
    }
}
