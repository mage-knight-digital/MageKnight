//! Hero definitions — starting decks, expansion gating, and per-hero card replacements.
//!
//! Matches `packages/core/src/types/hero.ts`.

use std::fmt;

use mk_types::enums::{BasicManaColor, Hero};
use mk_types::ids::CardId;
use mk_types::scoring::ExpansionId;

// Shared basic action card IDs.
const CARD_RAGE: &str = "rage";
const CARD_DETERMINATION: &str = "determination";
const CARD_SWIFTNESS: &str = "swiftness";
const CARD_MARCH: &str = "march";
const CARD_STAMINA: &str = "stamina";
const CARD_TRANQUILITY: &str = "tranquility";
const CARD_PROMISE: &str = "promise";
const CARD_THREATEN: &str = "threaten";
const CARD_CRYSTALLIZE: &str = "crystallize";
const CARD_MANA_DRAW: &str = "mana_draw";
const CARD_CONCENTRATION: &str = "concentration";
const CARD_IMPROVISATION: &str = "improvisation";

// Hero-specific basic action card IDs.
const CARD_ARYTHEA_BATTLE_VERSATILITY: &str = "arythea_battle_versatility";
const CARD_ARYTHEA_MANA_PULL: &str = "arythea_mana_pull";
const CARD_TOVAK_COLD_TOUGHNESS: &str = "tovak_cold_toughness";
const CARD_TOVAK_INSTINCT: &str = "tovak_instinct";
const CARD_GOLDYX_WILL_FOCUS: &str = "goldyx_will_focus";
const CARD_GOLDYX_CRYSTAL_JOY: &str = "goldyx_crystal_joy";
const CARD_NOROWAS_NOBLE_MANNERS: &str = "norowas_noble_manners";
const CARD_NOROWAS_REJUVENATE: &str = "norowas_rejuvenate";
const CARD_WOLFHAWK_SWIFT_REFLEXES: &str = "wolfhawk_swift_reflexes";
const CARD_WOLFHAWK_TIRELESSNESS: &str = "wolfhawk_tirelessness";
const CARD_AXE_THROW: &str = "axe_throw";
const CARD_KRANG_SAVAGE_HARVESTING: &str = "krang_savage_harvesting";
const CARD_KRANG_RUTHLESS_COERCION: &str = "krang_ruthless_coercion";
const CARD_KRANG_BATTLE_RAGE: &str = "krang_battle_rage";
const CARD_BRAEVALAR_ONE_WITH_THE_LAND: &str = "braevalar_one_with_the_land";
use crate::cards::BRAEVALAR_DRUIDIC_PATHS_CARD_ID as CARD_BRAEVALAR_DRUIDIC_PATHS;

/// Base game heroes (always available).
pub const BASE_HEROES: [Hero; 4] = [
    Hero::Arythea,
    Hero::Tovak,
    Hero::Goldyx,
    Hero::Norowas,
];

/// All heroes (base + expansions) in canonical order.
pub const ALL_HEROES: [Hero; 7] = [
    Hero::Arythea,
    Hero::Tovak,
    Hero::Goldyx,
    Hero::Norowas,
    Hero::Wolfhawk,
    Hero::Krang,
    Hero::Braevalar,
];

/// All known expansions in canonical order.
pub const ALL_EXPANSIONS: [ExpansionId; 3] = [
    ExpansionId::LostLegion,
    ExpansionId::Krang,
    ExpansionId::ShadesOfTezla,
];

/// Standard 16-card starting deck (before hero-specific replacements).
pub const STANDARD_DECK: &[&str] = &[
    // Combat (3)
    CARD_RAGE,
    CARD_RAGE,
    CARD_DETERMINATION,
    // Movement (6)
    CARD_SWIFTNESS,
    CARD_SWIFTNESS,
    CARD_MARCH,
    CARD_MARCH,
    CARD_STAMINA,
    CARD_STAMINA,
    // Influence (3)
    CARD_TRANQUILITY,
    CARD_PROMISE,
    CARD_THREATEN,
    // Mana/Special (4)
    CARD_CRYSTALLIZE,
    CARD_MANA_DRAW,
    CARD_CONCENTRATION,
    CARD_IMPROVISATION,
];

/// Card replacement: replace first occurrence of `from` with `to`.
struct Replacement {
    from: &'static str,
    to: &'static str,
    /// If `Some(exp)`, this replacement only applies when `exp` is enabled.
    expansion: Option<ExpansionId>,
}

/// Error returned when a selected hero requires an expansion that is not enabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroSelectionError {
    ExpansionNotEnabled {
        hero: Hero,
        required_expansion: ExpansionId,
    },
}

impl fmt::Display for HeroSelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeroSelectionError::ExpansionNotEnabled {
                hero,
                required_expansion,
            } => write!(
                f,
                "Hero {:?} requires expansion {:?} to be enabled.",
                hero, required_expansion
            ),
        }
    }
}

impl std::error::Error for HeroSelectionError {}

/// Return the expansion required to play `hero`, or `None` for base-game heroes.
pub const fn hero_expansion(hero: Hero) -> Option<ExpansionId> {
    match hero {
        Hero::Arythea | Hero::Tovak | Hero::Goldyx | Hero::Norowas => None,
        Hero::Wolfhawk => Some(ExpansionId::LostLegion),
        Hero::Krang => Some(ExpansionId::Krang),
        Hero::Braevalar => Some(ExpansionId::ShadesOfTezla),
    }
}

/// Return `true` if `hero` is playable given `enabled_expansions`.
pub fn is_hero_available(hero: Hero, enabled_expansions: &[ExpansionId]) -> bool {
    match hero_expansion(hero) {
        None => true,
        Some(required) => enabled_expansions.contains(&required),
    }
}

/// Return all heroes available given `enabled_expansions`, preserving `ALL_HEROES` order.
pub fn available_heroes(enabled_expansions: &[ExpansionId]) -> Vec<Hero> {
    ALL_HEROES
        .iter()
        .copied()
        .filter(|&hero| is_hero_available(hero, enabled_expansions))
        .collect()
}

/// Validate that `hero` is playable given `enabled_expansions`.
pub fn validate_hero_available(
    hero: Hero,
    enabled_expansions: &[ExpansionId],
) -> Result<(), HeroSelectionError> {
    match hero_expansion(hero) {
        Some(required_expansion) if !enabled_expansions.contains(&required_expansion) => {
            Err(HeroSelectionError::ExpansionNotEnabled {
                hero,
                required_expansion,
            })
        }
        _ => Ok(()),
    }
}

/// Validate that all `heroes` are playable given `enabled_expansions`.
pub fn validate_heroes_available(
    heroes: &[Hero],
    enabled_expansions: &[ExpansionId],
) -> Result<(), HeroSelectionError> {
    for &hero in heroes {
        validate_hero_available(hero, enabled_expansions)?;
    }
    Ok(())
}

/// Get hero-specific card replacements.
fn hero_replacements(hero: Hero) -> &'static [Replacement] {
    match hero {
        Hero::Arythea => &[
            Replacement {
                from: CARD_RAGE,
                to: CARD_ARYTHEA_BATTLE_VERSATILITY,
                expansion: None,
            },
            Replacement {
                from: CARD_MANA_DRAW,
                to: CARD_ARYTHEA_MANA_PULL,
                expansion: Some(ExpansionId::LostLegion),
            },
        ],
        Hero::Tovak => &[
            Replacement {
                from: CARD_DETERMINATION,
                to: CARD_TOVAK_COLD_TOUGHNESS,
                expansion: None,
            },
            Replacement {
                from: CARD_IMPROVISATION,
                to: CARD_TOVAK_INSTINCT,
                expansion: Some(ExpansionId::LostLegion),
            },
        ],
        Hero::Goldyx => &[
            Replacement {
                from: CARD_CONCENTRATION,
                to: CARD_GOLDYX_WILL_FOCUS,
                expansion: None,
            },
            Replacement {
                from: CARD_CRYSTALLIZE,
                to: CARD_GOLDYX_CRYSTAL_JOY,
                expansion: Some(ExpansionId::LostLegion),
            },
        ],
        Hero::Norowas => &[
            Replacement {
                from: CARD_PROMISE,
                to: CARD_NOROWAS_NOBLE_MANNERS,
                expansion: None,
            },
            Replacement {
                from: CARD_TRANQUILITY,
                to: CARD_NOROWAS_REJUVENATE,
                expansion: Some(ExpansionId::LostLegion),
            },
        ],
        Hero::Wolfhawk => &[
            Replacement {
                from: CARD_SWIFTNESS,
                to: CARD_WOLFHAWK_SWIFT_REFLEXES,
                expansion: None,
            },
            Replacement {
                from: CARD_STAMINA,
                to: CARD_WOLFHAWK_TIRELESSNESS,
                expansion: None,
            },
            Replacement {
                from: CARD_CONCENTRATION,
                to: CARD_AXE_THROW,
                expansion: None,
            },
        ],
        Hero::Krang => &[
            Replacement {
                from: CARD_MARCH,
                to: CARD_KRANG_SAVAGE_HARVESTING,
                expansion: None,
            },
            Replacement {
                from: CARD_THREATEN,
                to: CARD_KRANG_RUTHLESS_COERCION,
                expansion: None,
            },
            Replacement {
                from: CARD_RAGE,
                to: CARD_KRANG_BATTLE_RAGE,
                expansion: None,
            },
        ],
        Hero::Braevalar => &[
            Replacement {
                from: CARD_MARCH,
                to: CARD_BRAEVALAR_ONE_WITH_THE_LAND,
                expansion: None,
            },
            Replacement {
                from: CARD_STAMINA,
                to: CARD_BRAEVALAR_DRUIDIC_PATHS,
                expansion: None,
            },
        ],
    }
}

/// Build the starting deck for a hero with the given enabled expansions (16 cards, unshuffled).
pub fn build_starting_deck_for_expansions(
    hero: Hero,
    enabled_expansions: &[ExpansionId],
) -> Vec<CardId> {
    let mut deck: Vec<CardId> = STANDARD_DECK.iter().map(|&s| CardId::from(s)).collect();

    for replacement in hero_replacements(hero) {
        if replacement
            .expansion
            .is_some_and(|exp| !enabled_expansions.contains(&exp))
        {
            continue;
        }
        if let Some(pos) = deck.iter().position(|c| c.as_str() == replacement.from) {
            deck[pos] = CardId::from(replacement.to);
        }
    }

    deck
}

/// Build the base-game starting deck for a hero with no expansions enabled (16 cards, unshuffled).
pub fn build_starting_deck(hero: Hero) -> Vec<CardId> {
    build_starting_deck_for_expansions(hero, &[])
}

/// Get the 3 starting crystal colors for a hero (for dummy player).
///
/// Returns a BTreeMap of crystal counts per basic mana color.
pub fn hero_starting_crystals(hero: Hero) -> std::collections::BTreeMap<BasicManaColor, u32> {
    use std::collections::BTreeMap;
    let colors: [BasicManaColor; 3] = match hero {
        Hero::Arythea => [BasicManaColor::Red, BasicManaColor::Red, BasicManaColor::White],
        Hero::Tovak => [BasicManaColor::Blue, BasicManaColor::Red, BasicManaColor::White],
        Hero::Goldyx => [BasicManaColor::Blue, BasicManaColor::Blue, BasicManaColor::White],
        Hero::Norowas => [BasicManaColor::Green, BasicManaColor::Green, BasicManaColor::White],
        Hero::Wolfhawk => [BasicManaColor::Green, BasicManaColor::White, BasicManaColor::White],
        Hero::Krang => [BasicManaColor::Red, BasicManaColor::Green, BasicManaColor::White],
        Hero::Braevalar => [BasicManaColor::Green, BasicManaColor::Blue, BasicManaColor::White],
    };
    let mut map = BTreeMap::new();
    for c in &colors {
        *map.entry(*c).or_insert(0) += 1;
    }
    map
}

/// Starting hand size.
pub const STARTING_HAND_SIZE: usize = 5;

/// Level 1 stats.
pub const LEVEL_1_ARMOR: u32 = 2;
pub const LEVEL_1_HAND_LIMIT: u32 = 5;
pub const LEVEL_1_COMMAND_TOKENS: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    fn has_card(deck: &[CardId], card_id: &str) -> bool {
        deck.iter().any(|c| c.as_str() == card_id)
    }

    #[test]
    fn standard_deck_has_16_cards() {
        assert_eq!(STANDARD_DECK.len(), 16);
    }

    #[test]
    fn arythea_base_deck_replaces_one_rage_and_keeps_mana_draw() {
        let deck = build_starting_deck(Hero::Arythea);
        assert_eq!(deck.len(), 16);
        let rage_count = deck.iter().filter(|c| c.as_str() == CARD_RAGE).count();
        assert_eq!(rage_count, 1);
        assert!(has_card(&deck, CARD_ARYTHEA_BATTLE_VERSATILITY));
        assert!(has_card(&deck, CARD_MANA_DRAW));
        assert!(!has_card(&deck, CARD_ARYTHEA_MANA_PULL));
    }

    #[test]
    fn base_heroes_keep_standard_cards_without_lost_legion() {
        let cases = [
            (Hero::Arythea, CARD_ARYTHEA_BATTLE_VERSATILITY, CARD_MANA_DRAW, CARD_ARYTHEA_MANA_PULL),
            (Hero::Tovak, CARD_TOVAK_COLD_TOUGHNESS, CARD_IMPROVISATION, CARD_TOVAK_INSTINCT),
            (Hero::Goldyx, CARD_GOLDYX_WILL_FOCUS, CARD_CRYSTALLIZE, CARD_GOLDYX_CRYSTAL_JOY),
            (Hero::Norowas, CARD_NOROWAS_NOBLE_MANNERS, CARD_TRANQUILITY, CARD_NOROWAS_REJUVENATE),
        ];
        for (hero, base_unique, kept_standard, lost_legion_card) in cases {
            let deck = build_starting_deck_for_expansions(hero, &[]);
            assert_eq!(deck.len(), 16);
            assert!(has_card(&deck, base_unique), "{hero:?} missing {base_unique}");
            assert!(has_card(&deck, kept_standard), "{hero:?} should keep {kept_standard}");
            assert!(!has_card(&deck, lost_legion_card), "{hero:?} should not have {lost_legion_card}");
        }
    }

    #[test]
    fn base_heroes_receive_second_replacement_with_lost_legion() {
        let cases = [
            (Hero::Arythea, CARD_ARYTHEA_BATTLE_VERSATILITY, CARD_MANA_DRAW, CARD_ARYTHEA_MANA_PULL),
            (Hero::Tovak, CARD_TOVAK_COLD_TOUGHNESS, CARD_IMPROVISATION, CARD_TOVAK_INSTINCT),
            (Hero::Goldyx, CARD_GOLDYX_WILL_FOCUS, CARD_CRYSTALLIZE, CARD_GOLDYX_CRYSTAL_JOY),
            (Hero::Norowas, CARD_NOROWAS_NOBLE_MANNERS, CARD_TRANQUILITY, CARD_NOROWAS_REJUVENATE),
        ];
        let expansions = [ExpansionId::LostLegion];
        for (hero, base_unique, replaced_standard, lost_legion_card) in cases {
            let deck = build_starting_deck_for_expansions(hero, &expansions);
            assert_eq!(deck.len(), 16);
            assert!(has_card(&deck, base_unique), "{hero:?} missing {base_unique}");
            assert!(has_card(&deck, lost_legion_card), "{hero:?} missing {lost_legion_card}");
            assert!(!has_card(&deck, replaced_standard), "{hero:?} should replace {replaced_standard}");
        }
    }

    #[test]
    fn base_heroes_do_not_receive_lost_legion_cards_for_other_expansions() {
        for exp in [ExpansionId::Krang, ExpansionId::ShadesOfTezla] {
            let deck = build_starting_deck_for_expansions(Hero::Arythea, &[exp]);
            assert!(has_card(&deck, CARD_MANA_DRAW));
            assert!(!has_card(&deck, CARD_ARYTHEA_MANA_PULL));
        }
    }

    #[test]
    fn krang_deck_replaces_three_cards() {
        let deck = build_starting_deck(Hero::Krang);
        assert_eq!(deck.len(), 16);
        let rage_count = deck.iter().filter(|c| c.as_str() == CARD_RAGE).count();
        assert_eq!(rage_count, 1);
        assert!(has_card(&deck, CARD_KRANG_BATTLE_RAGE));
        assert!(has_card(&deck, CARD_KRANG_SAVAGE_HARVESTING));
        assert!(has_card(&deck, CARD_KRANG_RUTHLESS_COERCION));
    }

    #[test]
    fn wolfhawk_deck_has_axe_throw() {
        let deck = build_starting_deck_for_expansions(Hero::Wolfhawk, &[ExpansionId::LostLegion]);
        assert_eq!(deck.len(), 16);
        assert!(has_card(&deck, CARD_WOLFHAWK_SWIFT_REFLEXES));
        assert!(has_card(&deck, CARD_WOLFHAWK_TIRELESSNESS));
        assert!(has_card(&deck, CARD_AXE_THROW));
        assert!(!has_card(&deck, CARD_CONCENTRATION));
    }

    #[test]
    fn all_heroes_have_16_cards() {
        for hero in ALL_HEROES {
            assert_eq!(build_starting_deck_for_expansions(hero, &[]).len(), 16);
            assert_eq!(
                build_starting_deck_for_expansions(hero, &ALL_EXPANSIONS).len(),
                16
            );
        }
    }

    #[test]
    fn available_heroes_filters_by_enabled_expansions() {
        assert_eq!(available_heroes(&[]), BASE_HEROES.to_vec());
        assert_eq!(
            available_heroes(&[ExpansionId::LostLegion]),
            vec![
                Hero::Arythea,
                Hero::Tovak,
                Hero::Goldyx,
                Hero::Norowas,
                Hero::Wolfhawk,
            ]
        );
        assert_eq!(
            available_heroes(&[ExpansionId::Krang]),
            vec![
                Hero::Arythea,
                Hero::Tovak,
                Hero::Goldyx,
                Hero::Norowas,
                Hero::Krang,
            ]
        );
        assert_eq!(
            available_heroes(&[ExpansionId::ShadesOfTezla]),
            vec![
                Hero::Arythea,
                Hero::Tovak,
                Hero::Goldyx,
                Hero::Norowas,
                Hero::Braevalar,
            ]
        );
        assert_eq!(available_heroes(&ALL_EXPANSIONS), ALL_HEROES.to_vec());
    }

    #[test]
    fn validate_hero_available_checks_required_expansion() {
        for hero in BASE_HEROES {
            assert_eq!(validate_hero_available(hero, &[]), Ok(()));
        }

        assert_eq!(
            validate_hero_available(Hero::Wolfhawk, &[]),
            Err(HeroSelectionError::ExpansionNotEnabled {
                hero: Hero::Wolfhawk,
                required_expansion: ExpansionId::LostLegion,
            })
        );
        assert_eq!(
            validate_hero_available(Hero::Krang, &[ExpansionId::LostLegion]),
            Err(HeroSelectionError::ExpansionNotEnabled {
                hero: Hero::Krang,
                required_expansion: ExpansionId::Krang,
            })
        );
        assert_eq!(
            validate_hero_available(Hero::Braevalar, &[ExpansionId::LostLegion]),
            Err(HeroSelectionError::ExpansionNotEnabled {
                hero: Hero::Braevalar,
                required_expansion: ExpansionId::ShadesOfTezla,
            })
        );

        assert_eq!(
            validate_hero_available(Hero::Wolfhawk, &[ExpansionId::LostLegion]),
            Ok(())
        );
        assert_eq!(
            validate_hero_available(Hero::Krang, &[ExpansionId::Krang]),
            Ok(())
        );
        assert_eq!(
            validate_hero_available(Hero::Braevalar, &[ExpansionId::ShadesOfTezla]),
            Ok(())
        );

        assert!(validate_heroes_available(
            &[Hero::Arythea, Hero::Wolfhawk],
            &[]
        )
        .is_err());
        assert_eq!(
            validate_heroes_available(
                &[Hero::Arythea, Hero::Wolfhawk],
                &[ExpansionId::LostLegion]
            ),
            Ok(())
        );
    }
}
