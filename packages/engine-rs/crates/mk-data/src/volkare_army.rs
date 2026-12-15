//! General Volkare Clix Base army composition tables and high-level scaling (Lost Legion).
//!
//! Mirrors `city_garrison.rs` with static level tables for dial levels `4..=15` and
//! deterministic balanced partitioning for scaled levels above `15`.

use mk_types::enums::EnemyColor;

/// Minimum Volkare Clix Base level (Volkare is never lower than level 4).
pub const VOLKARE_MIN_LEVEL: u32 = 4;

/// Maximum single-dial Clix Base level before balanced scaling applies.
pub const VOLKARE_DIAL_MAX_LEVEL: u32 = 15;

/// Enemy token counts by color for a Volkare army.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct VolkareArmyCounts {
    pub white: u32,
    pub gray: u32,
    pub red: u32,
    pub green: u32,
}

impl VolkareArmyCounts {
    const fn new(white: u32, gray: u32, red: u32, green: u32) -> Self {
        Self {
            white,
            gray,
            red,
            green,
        }
    }

    const fn add(self, other: Self) -> Self {
        Self {
            white: self.white + other.white,
            gray: self.gray + other.gray,
            red: self.red + other.red,
            green: self.green + other.green,
        }
    }

    const fn scale(self, factor: u32) -> Self {
        Self {
            white: self.white * factor,
            gray: self.gray * factor,
            red: self.red * factor,
            green: self.green * factor,
        }
    }

    /// Total number of enemy tokens across all four colors.
    pub const fn total(&self) -> u32 {
        self.white + self.gray + self.red + self.green
    }

    /// Color counts in canonical deterministic draw order: White, Gray, Red, Green.
    pub const fn by_color(&self) -> [(EnemyColor, u32); 4] {
        [
            (EnemyColor::White, self.white),
            (EnemyColor::Gray, self.gray),
            (EnemyColor::Red, self.red),
            (EnemyColor::Green, self.green),
        ]
    }

    /// Expand counts into a flat color list in canonical draw order: White, Gray, Red, Green.
    pub fn to_colors(&self) -> Vec<EnemyColor> {
        let mut colors = Vec::with_capacity(self.total() as usize);
        for (color, count) in self.by_color() {
            colors.extend(std::iter::repeat_n(color, count as usize));
        }
        colors
    }
}

/// Get the physical Clix Base army counts for a dial level (`4..=15`).
///
/// Panics if `dial_level` is outside `VOLKARE_MIN_LEVEL..=VOLKARE_DIAL_MAX_LEVEL`.
pub fn get_volkare_dial_counts(dial_level: u32) -> VolkareArmyCounts {
    match dial_level {
        4 => VolkareArmyCounts::new(0, 1, 1, 2),
        5 => VolkareArmyCounts::new(1, 0, 1, 2),
        6 => VolkareArmyCounts::new(1, 0, 1, 3),
        7 => VolkareArmyCounts::new(1, 0, 2, 2),
        8 => VolkareArmyCounts::new(1, 1, 2, 2),
        9 => VolkareArmyCounts::new(1, 1, 2, 3),
        10 => VolkareArmyCounts::new(1, 1, 2, 5),
        11 => VolkareArmyCounts::new(2, 0, 2, 5),
        12 => VolkareArmyCounts::new(2, 0, 2, 6),
        13 => VolkareArmyCounts::new(2, 0, 2, 7),
        14 => VolkareArmyCounts::new(2, 0, 3, 6),
        15 => VolkareArmyCounts::new(2, 1, 3, 6),
        _ => panic!(
            "Invalid Volkare dial level: {dial_level} (valid: {VOLKARE_MIN_LEVEL}..={VOLKARE_DIAL_MAX_LEVEL})"
        ),
    }
}

/// Get Volkare's army counts for any valid level (`>= 4`).
///
/// Levels `4..=15` return the physical Clix Base row directly. Levels above `15` are
/// partitioned deterministically into `k = ceil(level / 15)` balanced dial parts in
/// `8..=15`, summing `rem` parts of `base + 1` and `k - rem` parts of `base`.
///
/// Panics if `level < VOLKARE_MIN_LEVEL`.
pub fn get_volkare_army_counts(level: u32) -> VolkareArmyCounts {
    assert!(
        level >= VOLKARE_MIN_LEVEL,
        "Invalid Volkare army level: {level} (minimum: {VOLKARE_MIN_LEVEL})"
    );
    if level <= VOLKARE_DIAL_MAX_LEVEL {
        return get_volkare_dial_counts(level);
    }

    let parts = level.div_ceil(VOLKARE_DIAL_MAX_LEVEL);
    let base = level / parts;
    let rem = level % parts;
    let base_counts = get_volkare_dial_counts(base).scale(parts - rem);
    if rem == 0 {
        base_counts
    } else {
        base_counts.add(get_volkare_dial_counts(base + 1).scale(rem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dial_table_matches_physical_clix_base_for_levels_4_to_15() {
        let expected = [
            (4, VolkareArmyCounts::new(0, 1, 1, 2), 4),
            (5, VolkareArmyCounts::new(1, 0, 1, 2), 4),
            (6, VolkareArmyCounts::new(1, 0, 1, 3), 5),
            (7, VolkareArmyCounts::new(1, 0, 2, 2), 5),
            (8, VolkareArmyCounts::new(1, 1, 2, 2), 6),
            (9, VolkareArmyCounts::new(1, 1, 2, 3), 7),
            (10, VolkareArmyCounts::new(1, 1, 2, 5), 9),
            (11, VolkareArmyCounts::new(2, 0, 2, 5), 9),
            (12, VolkareArmyCounts::new(2, 0, 2, 6), 10),
            (13, VolkareArmyCounts::new(2, 0, 2, 7), 11),
            (14, VolkareArmyCounts::new(2, 0, 3, 6), 11),
            (15, VolkareArmyCounts::new(2, 1, 3, 6), 12),
        ];

        for (level, counts, total) in expected {
            assert_eq!(get_volkare_dial_counts(level), counts, "dial({level})");
            assert_eq!(get_volkare_army_counts(level), counts, "army({level})");
            assert_eq!(counts.total(), total, "total({level})");
        }
    }

    #[test]
    fn scaled_levels_above_15_use_deterministic_balanced_partition() {
        assert_eq!(
            get_volkare_army_counts(16),
            VolkareArmyCounts::new(2, 2, 4, 4)
        );
        assert_eq!(
            get_volkare_army_counts(17),
            VolkareArmyCounts::new(2, 2, 4, 5)
        );
        assert_eq!(
            get_volkare_army_counts(30),
            VolkareArmyCounts::new(4, 2, 6, 12)
        );
        assert_eq!(
            get_volkare_army_counts(31),
            VolkareArmyCounts::new(4, 2, 6, 15)
        );
        assert_eq!(
            get_volkare_army_counts(36),
            VolkareArmyCounts::new(6, 0, 6, 18)
        );
        assert_eq!(
            get_volkare_army_counts(48),
            VolkareArmyCounts::new(8, 0, 8, 24)
        );
        assert_eq!(
            get_volkare_army_counts(50),
            VolkareArmyCounts::new(8, 0, 8, 26)
        );

        // Every level in 4..=50 resolves cleanly and matches total == to_colors().len().
        for level in VOLKARE_MIN_LEVEL..=50 {
            let counts = get_volkare_army_counts(level);
            assert!(counts.total() >= 4, "level {level} must have at least 4 tokens");
            assert_eq!(counts.to_colors().len(), counts.total() as usize);
        }
    }

    #[test]
    fn to_colors_expands_in_canonical_white_gray_red_green_order() {
        let counts = get_volkare_dial_counts(8);
        assert_eq!(
            counts.to_colors(),
            vec![
                EnemyColor::White,
                EnemyColor::Gray,
                EnemyColor::Red,
                EnemyColor::Red,
                EnemyColor::Green,
                EnemyColor::Green,
            ]
        );
    }

    #[test]
    #[should_panic(expected = "Invalid Volkare dial level: 3")]
    fn dial_level_below_min_panics() {
        get_volkare_dial_counts(3);
    }

    #[test]
    #[should_panic(expected = "Invalid Volkare dial level: 16")]
    fn dial_level_above_max_panics() {
        get_volkare_dial_counts(16);
    }

    #[test]
    #[should_panic(expected = "Invalid Volkare army level: 3")]
    fn army_level_below_min_panics() {
        get_volkare_army_counts(3);
    }
}
