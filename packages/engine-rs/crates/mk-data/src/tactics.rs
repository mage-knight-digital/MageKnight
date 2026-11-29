//! Tactic ID constants — day and night tactic sets.
//!
//! Matches `packages/shared/src/tacticIds/`.

pub const TACTIC_PLANNING: &str = "planning";
pub const TACTIC_THE_RIGHT_MOMENT: &str = "the_right_moment";
pub const TACTIC_LONG_NIGHT: &str = "long_night";
pub const TACTIC_MANA_SEARCH: &str = "mana_search";
pub const TACTIC_MIDNIGHT_MEDITATION: &str = "midnight_meditation";
pub const TACTIC_SPARING_POWER: &str = "sparing_power";

/// Maximum number of cards moved from shuffled discard pile into the Deed deck by Long Night.
pub const LONG_NIGHT_DECK_REFILL_COUNT: usize = 3;

/// The 6 day tactics, in canonical order.
pub const DAY_TACTIC_IDS: [&str; 6] = [
    "early_bird",
    "rethink",
    "mana_steal",
    TACTIC_PLANNING,
    "great_start",
    TACTIC_THE_RIGHT_MOMENT,
];

/// The 6 night tactics, in canonical order.
pub const NIGHT_TACTIC_IDS: [&str; 6] = [
    "from_the_dusk",
    TACTIC_LONG_NIGHT,
    TACTIC_MANA_SEARCH,
    TACTIC_MIDNIGHT_MEDITATION,
    "preparation",
    TACTIC_SPARING_POWER,
];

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
        assert_eq!(DAY_TACTIC_IDS[0], "early_bird");
        assert_eq!(DAY_TACTIC_IDS[5], "the_right_moment");
    }

    #[test]
    fn night_has_6_tactics() {
        assert_eq!(NIGHT_TACTIC_IDS.len(), 6);
        assert_eq!(NIGHT_TACTIC_IDS[0], "from_the_dusk");
        assert_eq!(NIGHT_TACTIC_IDS[5], "sparing_power");
    }

    #[test]
    fn get_tactics_returns_correct_set() {
        let day = get_tactics_for_time(TimeOfDay::Day);
        assert_eq!(day[0], "early_bird");

        let night = get_tactics_for_time(TimeOfDay::Night);
        assert_eq!(night[0], "from_the_dusk");
    }

    #[test]
    fn tactic_turn_order_day() {
        assert_eq!(tactic_turn_order("early_bird"), Some(1));
        assert_eq!(tactic_turn_order("rethink"), Some(2));
        assert_eq!(tactic_turn_order("the_right_moment"), Some(6));
    }

    #[test]
    fn tactic_turn_order_night() {
        assert_eq!(tactic_turn_order("from_the_dusk"), Some(1));
        assert_eq!(tactic_turn_order("sparing_power"), Some(6));
    }

    #[test]
    fn tactic_turn_order_unknown() {
        assert_eq!(tactic_turn_order("invalid_tactic"), None);
    }
}
