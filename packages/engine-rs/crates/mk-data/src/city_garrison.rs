//! City garrison composition tables.
//!
//! Maps city color + level to enemy colors drawn as defenders when a city is assaulted.
//! Ported from TS `cityGarrison.ts`.

use mk_types::enums::{BasicManaColor, EnemyColor};

use EnemyColor::*;

/// Minimum valid standard city level.
pub const MIN_CITY_LEVEL: u32 = 1;
/// Maximum valid standard city level (`get_scaled_city_garrison` splits levels above `11`).
pub const MAX_CITY_LEVEL: u32 = 11;
/// Minimum valid combined Megapolis level.
pub const MIN_MEGAPOLIS_LEVEL: u32 = 2;
/// Maximum valid combined Megapolis level.
pub const MAX_MEGAPOLIS_LEVEL: u32 = 24;

/// Returns whether `level` is a valid standard city level (`1..=11`).
pub const fn is_valid_city_level(level: u32) -> bool {
    level >= MIN_CITY_LEVEL && level <= MAX_CITY_LEVEL
}

/// Returns whether `level` is a valid combined Megapolis level (`2..=24`).
pub const fn is_valid_megapolis_level(level: u32) -> bool {
    level >= MIN_MEGAPOLIS_LEVEL && level <= MAX_MEGAPOLIS_LEVEL
}

/// Get the garrison composition for a city by color and level (1-11).
///
/// Returns the list of enemy colors to draw from their respective piles.
/// Panics if level is outside 1..=11. External callers must use
/// [`get_scaled_city_garrison`], which handles levels above `11`.
fn get_city_garrison(city_color: BasicManaColor, level: u32) -> &'static [EnemyColor] {
    assert!(
        is_valid_city_level(level),
        "Invalid city level: {level} (valid: {MIN_CITY_LEVEL}-{MAX_CITY_LEVEL})"
    );
    match city_color {
        BasicManaColor::Blue => match level {
            1 => &[Gray, Violet],
            2 => &[Violet, Violet],
            3 => &[Violet, White],
            4 => &[Gray, Violet, White],
            5 => &[Violet, Violet, White],
            6 => &[Violet, White, White],
            7 => &[Gray, Violet, Violet, White],
            8 => &[Violet, Violet, White, White],
            9 => &[Violet, White, White, White],
            10 => &[Gray, Violet, Violet, White, White],
            11 => &[Violet, Violet, White, White, White],
            _ => unreachable!("validated city level range {MIN_CITY_LEVEL}..={MAX_CITY_LEVEL}"),
        },
        BasicManaColor::Green => match level {
            1 => &[Gray, Brown],
            2 => &[Brown, Brown],
            3 => &[Gray, Gray, Brown],
            4 => &[Gray, Brown, White],
            5 => &[Brown, Brown, White],
            6 => &[Gray, Gray, Brown, White],
            7 => &[Gray, Brown, Brown, White],
            8 => &[Brown, Brown, White, White],
            9 => &[Gray, Brown, Brown, Brown, White],
            10 => &[Gray, Brown, Brown, White, White],
            11 => &[Brown, Brown, White, White, White],
            _ => unreachable!("validated city level range {MIN_CITY_LEVEL}..={MAX_CITY_LEVEL}"),
        },
        BasicManaColor::Red => match level {
            1 => &[White],
            2 => &[Brown, Violet],
            3 => &[Brown, White],
            4 => &[Brown, Violet, Violet],
            5 => &[Brown, Violet, White],
            6 => &[Brown, Brown, Violet, Violet],
            7 => &[Brown, Violet, Violet, White],
            8 => &[Brown, Violet, White, White],
            9 => &[Brown, Brown, Violet, Violet, White],
            10 => &[Brown, Brown, Violet, White, White],
            11 => &[Brown, Violet, White, White, White],
            _ => unreachable!("validated city level range {MIN_CITY_LEVEL}..={MAX_CITY_LEVEL}"),
        },
        BasicManaColor::White => match level {
            1 => &[White],
            2 => &[Gray, White],
            3 => &[White, White],
            4 => &[Gray, Gray, White],
            5 => &[Gray, White, White],
            6 => &[Gray, Gray, Gray, White],
            7 => &[Gray, Gray, White, White],
            8 => &[Gray, White, White, White],
            9 => &[Gray, Gray, Gray, White, White],
            10 => &[Gray, Gray, White, White, White],
            11 => &[Gray, White, White, White, White],
            _ => unreachable!("validated city level range {MIN_CITY_LEVEL}..={MAX_CITY_LEVEL}"),
        },
    }
}

/// Get the garrison composition for any city level (`>= 1`).
///
/// Levels `1..=11` delegate directly to [`get_city_garrison`]. Levels above `11`
/// (e.g., Volkare's Return levels `12, 14, 16, 18, 22` and Megapolis levels up to `24`)
/// split deterministically into `ceil(level / 2)` and `floor(level / 2)` lookups summing to `level`.
pub fn get_scaled_city_garrison(city_color: BasicManaColor, level: u32) -> Vec<EnemyColor> {
    if is_valid_city_level(level) {
        return get_city_garrison(city_color, level).to_vec();
    }
    assert!(
        level >= MIN_CITY_LEVEL,
        "Invalid city level: {level} (must be >= {MIN_CITY_LEVEL})"
    );
    let upper = level.div_ceil(2);
    let lower = level / 2;
    let mut garrison = get_scaled_city_garrison(city_color, upper);
    garrison.extend(get_scaled_city_garrison(city_color, lower));
    garrison
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blue_city_level_1_garrison() {
        let garrison = get_city_garrison(BasicManaColor::Blue, 1);
        assert_eq!(garrison, &[EnemyColor::Gray, EnemyColor::Violet]);
    }

    #[test]
    fn red_city_level_1_garrison() {
        let garrison = get_city_garrison(BasicManaColor::Red, 1);
        assert_eq!(garrison, &[EnemyColor::White]);
    }

    #[test]
    fn green_city_level_11_garrison() {
        let garrison = get_city_garrison(BasicManaColor::Green, 11);
        assert_eq!(
            garrison,
            &[
                EnemyColor::Brown,
                EnemyColor::Brown,
                EnemyColor::White,
                EnemyColor::White,
                EnemyColor::White,
            ]
        );
    }

    #[test]
    fn white_city_level_6_garrison() {
        let garrison = get_city_garrison(BasicManaColor::White, 6);
        assert_eq!(
            garrison,
            &[
                EnemyColor::Gray,
                EnemyColor::Gray,
                EnemyColor::Gray,
                EnemyColor::White,
            ]
        );
    }

    #[test]
    fn valid_city_level_bounds() {
        assert!(!is_valid_city_level(0));
        assert!(is_valid_city_level(MIN_CITY_LEVEL));
        assert!(is_valid_city_level(MAX_CITY_LEVEL));
        assert!(!is_valid_city_level(MAX_CITY_LEVEL + 1));
        assert!(!is_valid_megapolis_level(1));
        assert!(is_valid_megapolis_level(MIN_MEGAPOLIS_LEVEL));
        assert!(is_valid_megapolis_level(MAX_MEGAPOLIS_LEVEL));
        assert!(!is_valid_megapolis_level(MAX_MEGAPOLIS_LEVEL + 1));
    }

    #[test]
    fn scaled_city_garrison_delegates_and_splits_above_11() {
        for color in [
            BasicManaColor::Blue,
            BasicManaColor::Green,
            BasicManaColor::Red,
            BasicManaColor::White,
        ] {
            for level in MIN_CITY_LEVEL..=MAX_CITY_LEVEL {
                assert_eq!(
                    get_scaled_city_garrison(color, level),
                    get_city_garrison(color, level)
                );
            }
            let mut expected_12 = get_city_garrison(color, 6).to_vec();
            expected_12.extend_from_slice(get_city_garrison(color, 6));
            assert_eq!(get_scaled_city_garrison(color, 12), expected_12);
        }
    }
}
