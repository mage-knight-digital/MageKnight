//! Unit offer deck setup and management.
//!
//! Manages the unit offer (face-up display) and draw decks.
//! Separate regular/elite decks with alternation when Core tiles are revealed.

use mk_types::ids::UnitId;
use mk_types::rng::RngState;

use mk_types::enums::RecruitSite;

use crate::units::{all_elite_unit_ids, all_regular_unit_ids, get_unit, is_elite_unit};

fn is_village_recruitable(id: &str) -> bool {
    get_unit(id).is_some_and(|u| u.recruit_sites.contains(&RecruitSite::Village))
}

/// Options controlling unit deck construction during game setup.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnitDeckOptions {
    pub elite_units_enabled: bool,
    pub guarantee_village_unit: bool,
    /// Exclude level 4 (city-only) units from the Elite deck (e.g. Conquer and Hold).
    pub remove_level_4_units: bool,
    /// Exclude elites whose only recruitment site is a city (Lost Relic).
    pub remove_city_only_units: bool,
    pub extra_unit_offer_slots: u32,
}

impl From<&mk_types::state::ScenarioConfig> for UnitDeckOptions {
    fn from(config: &mk_types::state::ScenarioConfig) -> Self {
        Self {
            elite_units_enabled: config.elite_units_enabled,
            guarantee_village_unit: config.guarantee_village_unit_in_offer,
            remove_level_4_units: config.remove_level_4_units,
            remove_city_only_units: config.destroyed_cities,
            extra_unit_offer_slots: config.extra_unit_offer_slots,
        }
    }
}

pub fn unit_offer_size(player_count: usize, extra_slots: u32) -> usize {
    player_count + 2 + extra_slots as usize
}

/// Create the unit decks (regular + elite) and initial offer.
///
/// Pool: `copies` instances of each unit type, shuffled.
/// Initial offer: drawn from regular deck only (no Core tiles at game start).
/// If `guarantee_village_unit` is true and the drawn offer contains no village-recruitable
/// unit, the first such unit in the remaining deck is swapped into offer[0].
/// Returns `(regular_deck, elite_deck, offer)`.
pub fn create_unit_deck_and_offer(
    rng: &mut RngState,
    player_count: usize,
    elite_units_enabled: bool,
    guarantee_village_unit: bool,
) -> (Vec<UnitId>, Vec<UnitId>, Vec<UnitId>) {
    create_unit_deck_and_offer_with_options(
        rng,
        player_count,
        UnitDeckOptions {
            elite_units_enabled,
            guarantee_village_unit,
            ..Default::default()
        },
    )
}

/// Create the unit decks (regular + elite) and initial offer using explicit `UnitDeckOptions`.
pub fn create_unit_deck_and_offer_with_options(
    rng: &mut RngState,
    player_count: usize,
    options: UnitDeckOptions,
) -> (Vec<UnitId>, Vec<UnitId>, Vec<UnitId>) {
    // Build regular pool
    let mut regular_pool: Vec<UnitId> = Vec::new();
    for &id in all_regular_unit_ids() {
        let copies = get_unit(id).map(|u| u.copies).unwrap_or(1);
        for _ in 0..copies {
            regular_pool.push(UnitId::from(id));
        }
    }
    rng.shuffle(&mut regular_pool);

    // Build elite pool (only if enabled)
    let mut elite_pool: Vec<UnitId> = Vec::new();
    if options.elite_units_enabled {
        for &id in all_elite_unit_ids() {
            let def = get_unit(id);
            if def.is_some_and(|unit| {
                (options.remove_level_4_units && unit.level >= 4)
                    || (options.remove_city_only_units && unit.recruit_sites == [RecruitSite::City])
            }) {
                continue;
            }
            let copies = def.map(|u| u.copies).unwrap_or(1);
            for _ in 0..copies {
                elite_pool.push(UnitId::from(id));
            }
        }
        rng.shuffle(&mut elite_pool);
    }

    // Initial offer from regular deck only
    let offer_size = unit_offer_size(player_count, options.extra_unit_offer_slots).min(regular_pool.len());
    let mut offer: Vec<UnitId> = regular_pool.drain(..offer_size).collect();

    // Guarantee at least one village-recruitable unit in the offer
    if options.guarantee_village_unit && !offer.iter().any(|u| is_village_recruitable(u.as_str())) {
        if let Some(pos) = regular_pool.iter().position(|u| is_village_recruitable(u.as_str())) {
            let village_unit = regular_pool.remove(pos);
            let displaced = std::mem::replace(&mut offer[0], village_unit);
            regular_pool.insert(0, displaced);
        }
    }

    (regular_pool, elite_pool, offer)
}

/// Remove a unit from the offer by ID.
/// Returns true if found and removed, false otherwise.
/// No replenishment — the offer shrinks by one.
pub fn take_from_unit_offer(offer: &mut Vec<UnitId>, unit_id: &str) -> bool {
    if let Some(pos) = offer.iter().position(|u| u.as_str() == unit_id) {
        offer.remove(pos);
        true
    } else {
        false
    }
}

/// End-of-round offer refresh with separate regular/elite decks.
///
/// Returns old offer units to correct deck (elite→elite_deck, regular→regular_deck).
/// If `core_tile_revealed && elite_units_enabled`: alternate Elite, Regular, Elite, Regular...
/// Otherwise: regular only. Falls back to other deck if preferred is empty.
pub fn refresh_unit_offer(
    offer: &mut Vec<UnitId>,
    regular_deck: &mut Vec<UnitId>,
    elite_deck: &mut Vec<UnitId>,
    count: usize,
    core_tile_revealed: bool,
    elite_units_enabled: bool,
) {
    // Return old offer to correct deck (bottom)
    while let Some(old) = offer.pop() {
        if is_elite_unit(old.as_str()) {
            elite_deck.push(old);
        } else {
            regular_deck.push(old);
        }
    }

    // Draw new offer
    let use_alternation = core_tile_revealed && elite_units_enabled;
    let mut drawn = 0;
    let mut next_is_elite = use_alternation; // Start with Elite if alternating

    while drawn < count {
        if use_alternation {
            if next_is_elite {
                if !elite_deck.is_empty() {
                    offer.push(elite_deck.remove(0));
                } else if !regular_deck.is_empty() {
                    offer.push(regular_deck.remove(0));
                } else {
                    break;
                }
            } else if !regular_deck.is_empty() {
                offer.push(regular_deck.remove(0));
            } else if !elite_deck.is_empty() {
                offer.push(elite_deck.remove(0));
            } else {
                break;
            }
            next_is_elite = !next_is_elite;
        } else {
            // Regular only
            if !regular_deck.is_empty() {
                offer.push(regular_deck.remove(0));
            } else {
                break;
            }
        }
        drawn += 1;
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{
        UNIT_FIRE_MAGES, UNIT_FORESTERS, UNIT_HERBALIST, UNIT_ICE_MAGES, UNIT_PEASANTS,
        UNIT_SCOUTS, UNIT_THUGS,
    };
    use mk_types::rng::RngState;

    #[test]
    fn create_unit_deck_offer_sizes() {
        let mut rng = RngState::new(42);
        let (deck, elite_deck, offer) = create_unit_deck_and_offer(&mut rng, 1, false, false);
        // Solo: offer = 1 + 2 = 3
        assert_eq!(offer.len(), 3);
        // Elite deck empty when disabled
        assert!(elite_deck.is_empty());
        // Total copies across 15 regular units
        let total_copies: u32 = all_regular_unit_ids()
            .iter()
            .map(|id| get_unit(id).unwrap().copies)
            .sum();
        assert_eq!(deck.len() + offer.len(), total_copies as usize);
    }

    #[test]
    fn create_with_elite_enabled() {
        let mut rng = RngState::new(42);
        let (regular_deck, elite_deck, offer) = create_unit_deck_and_offer(&mut rng, 1, true, false);
        // Offer still drawn from regular only
        assert_eq!(offer.len(), 3);
        for unit in &offer {
            assert!(!is_elite_unit(unit.as_str()), "Initial offer should be regular-only");
        }
        // Elite deck populated
        let elite_copies: u32 = all_elite_unit_ids()
            .iter()
            .map(|id| get_unit(id).unwrap().copies)
            .sum();
        assert_eq!(elite_deck.len(), elite_copies as usize);
        // Regular deck = total regular - offer
        let regular_copies: u32 = all_regular_unit_ids()
            .iter()
            .map(|id| get_unit(id).unwrap().copies)
            .sum();
        assert_eq!(regular_deck.len() + offer.len(), regular_copies as usize);
    }

    #[test]
    fn create_deterministic() {
        let mut rng1 = RngState::new(99);
        let (deck1, elite1, offer1) = create_unit_deck_and_offer(&mut rng1, 1, true, false);
        let mut rng2 = RngState::new(99);
        let (deck2, elite2, offer2) = create_unit_deck_and_offer(&mut rng2, 1, true, false);
        assert_eq!(offer1, offer2);
        assert_eq!(deck1, deck2);
        assert_eq!(elite1, elite2);
    }

    #[test]
    fn take_removes_from_offer() {
        let mut offer = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_THUGS),
        ];
        assert!(take_from_unit_offer(&mut offer, UNIT_FORESTERS));
        assert_eq!(offer.len(), 2);
        assert_eq!(offer[0].as_str(), UNIT_PEASANTS);
        assert_eq!(offer[1].as_str(), UNIT_THUGS);
    }

    #[test]
    fn take_nonexistent_returns_false() {
        let mut offer = vec![UnitId::from(UNIT_PEASANTS)];
        assert!(!take_from_unit_offer(&mut offer, "nonexistent"));
        assert_eq!(offer.len(), 1);
    }

    #[test]
    fn refresh_regular_only() {
        let mut offer = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FORESTERS),
        ];
        let mut regular_deck = vec![
            UnitId::from(UNIT_THUGS),
            UnitId::from(UNIT_SCOUTS),
            UnitId::from(UNIT_HERBALIST),
        ];
        let mut elite_deck = Vec::new();

        refresh_unit_offer(&mut offer, &mut regular_deck, &mut elite_deck, 3, false, false);

        // Old offer returned to regular deck bottom, new 3 drawn from top
        assert_eq!(offer.len(), 3);
        assert_eq!(offer[0].as_str(), UNIT_THUGS);
        assert_eq!(offer[1].as_str(), UNIT_SCOUTS);
        assert_eq!(offer[2].as_str(), UNIT_HERBALIST);
        // Deck should have old offer cards
        assert_eq!(regular_deck.len(), 2);
    }

    #[test]
    fn refresh_alternation_elite_regular() {
        let mut offer = vec![UnitId::from(UNIT_PEASANTS)];
        let mut regular_deck = vec![
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_THUGS),
        ];
        let mut elite_deck = vec![
            UnitId::from(UNIT_FIRE_MAGES),
            UnitId::from(UNIT_ICE_MAGES),
        ];

        refresh_unit_offer(&mut offer, &mut regular_deck, &mut elite_deck, 4, true, true);

        // Should alternate: E, R, E, R
        assert_eq!(offer.len(), 4);
        assert_eq!(offer[0].as_str(), UNIT_FIRE_MAGES);  // Elite
        assert_eq!(offer[1].as_str(), UNIT_FORESTERS);    // Regular
        assert_eq!(offer[2].as_str(), UNIT_ICE_MAGES);    // Elite
        assert_eq!(offer[3].as_str(), UNIT_THUGS);        // Regular
    }

    #[test]
    fn refresh_alternation_fallback_when_elite_empty() {
        let mut offer = Vec::new();
        let mut regular_deck = vec![
            UnitId::from(UNIT_PEASANTS),
            UnitId::from(UNIT_FORESTERS),
            UnitId::from(UNIT_THUGS),
        ];
        let mut elite_deck = vec![
            UnitId::from(UNIT_FIRE_MAGES),
        ];

        // Request 4 with alternation: E, R, (no elite → R fallback), R
        refresh_unit_offer(&mut offer, &mut regular_deck, &mut elite_deck, 4, true, true);

        assert_eq!(offer.len(), 4);
        assert_eq!(offer[0].as_str(), UNIT_FIRE_MAGES);  // Elite
        assert_eq!(offer[1].as_str(), UNIT_PEASANTS);    // Regular
        assert_eq!(offer[2].as_str(), UNIT_FORESTERS);    // Regular (fallback — no elite left)
        assert_eq!(offer[3].as_str(), UNIT_THUGS);        // Regular
    }

    #[test]
    fn refresh_returns_elite_to_correct_deck() {
        let mut offer = vec![
            UnitId::from(UNIT_PEASANTS),    // regular
            UnitId::from(UNIT_FIRE_MAGES),  // elite
        ];
        let mut regular_deck = vec![UnitId::from(UNIT_THUGS)];
        let mut elite_deck = vec![UnitId::from(UNIT_ICE_MAGES)];

        refresh_unit_offer(&mut offer, &mut regular_deck, &mut elite_deck, 2, true, true);

        // Old regular returned to regular deck, old elite to elite deck
        // After return: regular=[thugs, peasants], elite=[ice_mages, fire_mages]
        // Draw alternation E,R: ice_mages, thugs
        assert_eq!(offer.len(), 2);
        assert_eq!(offer[0].as_str(), UNIT_ICE_MAGES);  // Elite
        assert_eq!(offer[1].as_str(), UNIT_THUGS);       // Regular
        // Check decks got returns
        assert!(regular_deck.iter().any(|u| u.as_str() == UNIT_PEASANTS));
        assert!(elite_deck.iter().any(|u| u.as_str() == UNIT_FIRE_MAGES));
    }

    #[test]
    fn guarantee_village_unit_always_present_across_seeds() {
        // With guarantee_village_unit=true, every seed must produce an offer
        // containing at least one village-recruitable unit.
        for seed in 0u32..200 {
            let mut rng = RngState::new(seed);
            let (_, _, offer) = create_unit_deck_and_offer(&mut rng, 1, false, true);
            assert!(
                offer.iter().any(|u| is_village_recruitable(u.as_str())),
                "seed {seed}: offer contained no village-recruitable unit: {:?}",
                offer.iter().map(|u| u.as_str()).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn guarantee_false_can_produce_no_village_unit_in_offer() {
        // Without the guarantee, some seeds produce offers with zero village units.
        // Confirm at least one such seed exists in our range (sanity check).
        let found_non_village_offer = (0u32..500).any(|seed| {
            let mut rng = RngState::new(seed);
            let (_, _, offer) = create_unit_deck_and_offer(&mut rng, 1, false, false);
            !offer.iter().any(|u| is_village_recruitable(u.as_str()))
        });
        assert!(
            found_non_village_offer,
            "expected at least one seed to produce an all-non-village offer when flag=false"
        );
    }

    #[test]
    fn guarantee_preserves_total_card_count() {
        // Swapping must not create or destroy cards.
        for seed in 0u32..50 {
            let mut rng_a = RngState::new(seed);
            let (deck_a, elite_a, offer_a) = create_unit_deck_and_offer(&mut rng_a, 1, false, true);
            let mut rng_b = RngState::new(seed);
            let (deck_b, elite_b, offer_b) = create_unit_deck_and_offer(&mut rng_b, 1, false, false);
            assert_eq!(
                deck_a.len() + offer_a.len() + elite_a.len(),
                deck_b.len() + offer_b.len() + elite_b.len(),
                "seed {seed}: card count changed after guarantee swap"
            );
        }
    }
}
