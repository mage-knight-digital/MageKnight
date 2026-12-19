//! Tactic ID constants — day and night tactic sets.
//!
//! Matches `packages/shared/src/tacticIds/`.

pub const TACTIC_EARLY_BIRD: &str = "early_bird";
pub const TACTIC_RETHINK: &str = "rethink";
pub const TACTIC_MANA_STEAL: &str = "mana_steal";
pub const TACTIC_PLANNING: &str = "planning";
pub const TACTIC_GREAT_START: &str = "great_start";
pub const TACTIC_THE_RIGHT_MOMENT: &str = "the_right_moment";

pub const TACTIC_FROM_THE_DUSK: &str = "from_the_dusk";
pub const TACTIC_LONG_NIGHT: &str = "long_night";
pub const TACTIC_MANA_SEARCH: &str = "mana_search";
pub const TACTIC_MIDNIGHT_MEDITATION: &str = "midnight_meditation";
pub const TACTIC_PREPARATION: &str = "preparation";
pub const TACTIC_SPARING_POWER: &str = "sparing_power";

/// Maximum number of cards moved from shuffled discard pile into the Deed deck by Long Night.
pub const LONG_NIGHT_DECK_REFILL_COUNT: usize = 3;

/// The 6 day tactics, in canonical order.
pub const DAY_TACTIC_IDS: [&str; 6] = [
    TACTIC_EARLY_BIRD,
    TACTIC_RETHINK,
    TACTIC_MANA_STEAL,
    TACTIC_PLANNING,
    TACTIC_GREAT_START,
    TACTIC_THE_RIGHT_MOMENT,
];

/// The 6 night tactics, in canonical order.
pub const NIGHT_TACTIC_IDS: [&str; 6] = [
    TACTIC_FROM_THE_DUSK,
    TACTIC_LONG_NIGHT,
    TACTIC_MANA_SEARCH,
    TACTIC_MIDNIGHT_MEDITATION,
    TACTIC_PREPARATION,
    TACTIC_SPARING_POWER,
];

/// All 12 tactic IDs (day tactics followed by night tactics).
pub fn all_tactic_ids() -> Vec<&'static str> {
    DAY_TACTIC_IDS
        .iter()
        .chain(NIGHT_TACTIC_IDS.iter())
        .copied()
        .collect()
}

/// Get tactic IDs for a given time of day.
pub fn get_tactics_for_time(time_of_day: mk_types::enums::TimeOfDay) -> &'static [&'static str; 6] {
    match time_of_day {
        mk_types::enums::TimeOfDay::Day => &DAY_TACTIC_IDS,
        mk_types::enums::TimeOfDay::Night => &NIGHT_TACTIC_IDS,
    }
}

/// Get the turn order number (1-6) for a tactic. Lower numbers go first.
/// Returns `None` if the tactic ID is not recognized.
pub fn tactic_turn_order(tactic_id: &str) -> Option<u8> {
    DAY_TACTIC_IDS
        .iter()
        .position(|&id| id == tactic_id)
        .or_else(|| NIGHT_TACTIC_IDS.iter().position(|&id| id == tactic_id))
        .map(|i| (i + 1) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_types::enums::TimeOfDay;

    #[test]
    fn day_has_6_tactics() {
        assert_eq!(DAY_TACTIC_IDS.len(), 6);
        assert_eq!(DAY_TACTIC_IDS[0], TACTIC_EARLY_BIRD);
        assert_eq!(DAY_TACTIC_IDS[5], TACTIC_THE_RIGHT_MOMENT);
    }

    #[test]
    fn night_has_6_tactics() {
        assert_eq!(NIGHT_TACTIC_IDS.len(), 6);
        assert_eq!(NIGHT_TACTIC_IDS[0], TACTIC_FROM_THE_DUSK);
        assert_eq!(NIGHT_TACTIC_IDS[5], TACTIC_SPARING_POWER);
    }

    #[test]
    fn get_tactics_returns_correct_set() {
        let day = get_tactics_for_time(TimeOfDay::Day);
        assert_eq!(day[0], TACTIC_EARLY_BIRD);

        let night = get_tactics_for_time(TimeOfDay::Night);
        assert_eq!(night[0], TACTIC_FROM_THE_DUSK);
    }

    #[test]
    fn tactic_turn_order_day() {
        assert_eq!(tactic_turn_order(TACTIC_EARLY_BIRD), Some(1));
        assert_eq!(tactic_turn_order(TACTIC_RETHINK), Some(2));
        assert_eq!(tactic_turn_order(TACTIC_THE_RIGHT_MOMENT), Some(6));
    }

    #[test]
    fn tactic_turn_order_night() {
        assert_eq!(tactic_turn_order(TACTIC_FROM_THE_DUSK), Some(1));
        assert_eq!(tactic_turn_order(TACTIC_SPARING_POWER), Some(6));
    }

    #[test]
    fn tactic_turn_order_unknown() {
        assert_eq!(tactic_turn_order("invalid_tactic"), None);
    }

    #[test]
    fn exported_tactic_id_constants_resolve_and_match_wire_strings() {
        let day_cases: &[(&str, &str, u8)] = &[
            (TACTIC_EARLY_BIRD, "early_bird", 1),
            (TACTIC_RETHINK, "rethink", 2),
            (TACTIC_MANA_STEAL, "mana_steal", 3),
            (TACTIC_PLANNING, "planning", 4),
            (TACTIC_GREAT_START, "great_start", 5),
            (TACTIC_THE_RIGHT_MOMENT, "the_right_moment", 6),
        ];
        let night_cases: &[(&str, &str, u8)] = &[
            (TACTIC_FROM_THE_DUSK, "from_the_dusk", 1),
            (TACTIC_LONG_NIGHT, "long_night", 2),
            (TACTIC_MANA_SEARCH, "mana_search", 3),
            (TACTIC_MIDNIGHT_MEDITATION, "midnight_meditation", 4),
            (TACTIC_PREPARATION, "preparation", 5),
            (TACTIC_SPARING_POWER, "sparing_power", 6),
        ];
        for (idx, &(constant, expected_wire, expected_order)) in day_cases.iter().enumerate() {
            assert_eq!(constant, expected_wire);
            assert_eq!(DAY_TACTIC_IDS[idx], expected_wire);
            assert_eq!(tactic_turn_order(constant), Some(expected_order));
        }
        for (idx, &(constant, expected_wire, expected_order)) in night_cases.iter().enumerate() {
            assert_eq!(constant, expected_wire);
            assert_eq!(NIGHT_TACTIC_IDS[idx], expected_wire);
            assert_eq!(tactic_turn_order(constant), Some(expected_order));
        }
    }

    #[test]
    fn all_tactic_ids_covers_unique_resolvable_tactics() {
        let ids = all_tactic_ids();
        assert_eq!(ids.len(), 12);
        let unique: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate ID in all_tactic_ids()");
        for id in ids {
            assert!(
                tactic_turn_order(id).is_some(),
                "all_tactic_ids() entry '{id}' failed tactic_turn_order()"
            );
        }
    }
}
