//! Static attack profiles and definitions for General Volkare's personal attack (Lost Legion).
//!
//! Before Volkare combat begins, Volkare's dedicated 6-sided mana die determines
//! his attack strength, element, and any face-specific ability. All faces include
//! `Brutal`, `Assassination`, and `ArcaneImmunity` (enforced with stronger immunity
//! in `mk-engine` so no attack or special effect can target or alter Volkare).

use mk_types::enums::{Element, EnemyAbilityType, EnemyColor, ManaColor};

use crate::enemies::EnemyDefinition;

/// Canonical enemy ID for General Volkare's personal attack participant.
pub const ENEMY_VOLKARE: &str = "volkare";

/// General Volkare's personal attack stats for a specific mana die roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolkareAttackProfile {
    pub die_color: ManaColor,
    pub attack: u32,
    pub element: Element,
    pub abilities: &'static [EnemyAbilityType],
}

const VOLKARE_BASE_ABILITIES: &[EnemyAbilityType] = &[
    EnemyAbilityType::Brutal,
    EnemyAbilityType::Assassination,
    EnemyAbilityType::ArcaneImmunity,
];

const VOLKARE_GREEN_ABILITIES: &[EnemyAbilityType] = &[
    EnemyAbilityType::Brutal,
    EnemyAbilityType::Assassination,
    EnemyAbilityType::ArcaneImmunity,
    EnemyAbilityType::Poison,
];

const VOLKARE_WHITE_ABILITIES: &[EnemyAbilityType] = &[
    EnemyAbilityType::Brutal,
    EnemyAbilityType::Assassination,
    EnemyAbilityType::ArcaneImmunity,
    EnemyAbilityType::Swift,
];

const VOLKARE_BLACK_ABILITIES: &[EnemyAbilityType] = &[
    EnemyAbilityType::Brutal,
    EnemyAbilityType::Assassination,
    EnemyAbilityType::ArcaneImmunity,
    EnemyAbilityType::Paralyze,
];

static VOLKARE_DEF_RED: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VOLKARE,
    name: "General Volkare",
    color: EnemyColor::Red,
    attack: 3,
    attack_element: Element::Fire,
    armor: 0,
    fame: 0,
    resistances: &[],
    abilities: VOLKARE_BASE_ABILITIES,
    attacks: None,
    reputation_penalty: None,
    reputation_bonus: None,
    armor_elusive: None,
    defend: None,
    copies: 0,
    faction: None,
};

static VOLKARE_DEF_BLUE: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VOLKARE,
    name: "General Volkare",
    color: EnemyColor::Red,
    attack: 3,
    attack_element: Element::Ice,
    armor: 0,
    fame: 0,
    resistances: &[],
    abilities: VOLKARE_BASE_ABILITIES,
    attacks: None,
    reputation_penalty: None,
    reputation_bonus: None,
    armor_elusive: None,
    defend: None,
    copies: 0,
    faction: None,
};

static VOLKARE_DEF_GREEN: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VOLKARE,
    name: "General Volkare",
    color: EnemyColor::Red,
    attack: 4,
    attack_element: Element::Physical,
    armor: 0,
    fame: 0,
    resistances: &[],
    abilities: VOLKARE_GREEN_ABILITIES,
    attacks: None,
    reputation_penalty: None,
    reputation_bonus: None,
    armor_elusive: None,
    defend: None,
    copies: 0,
    faction: None,
};

static VOLKARE_DEF_WHITE: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VOLKARE,
    name: "General Volkare",
    color: EnemyColor::Red,
    attack: 3,
    attack_element: Element::Physical,
    armor: 0,
    fame: 0,
    resistances: &[],
    abilities: VOLKARE_WHITE_ABILITIES,
    attacks: None,
    reputation_penalty: None,
    reputation_bonus: None,
    armor_elusive: None,
    defend: None,
    copies: 0,
    faction: None,
};

static VOLKARE_DEF_BLACK: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VOLKARE,
    name: "General Volkare",
    color: EnemyColor::Red,
    attack: 3,
    attack_element: Element::Physical,
    armor: 0,
    fame: 0,
    resistances: &[],
    abilities: VOLKARE_BLACK_ABILITIES,
    attacks: None,
    reputation_penalty: None,
    reputation_bonus: None,
    armor_elusive: None,
    defend: None,
    copies: 0,
    faction: None,
};

static VOLKARE_DEF_GOLD: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VOLKARE,
    name: "General Volkare",
    color: EnemyColor::Red,
    attack: 3,
    attack_element: Element::ColdFire,
    armor: 0,
    fame: 0,
    resistances: &[],
    abilities: VOLKARE_BASE_ABILITIES,
    attacks: None,
    reputation_penalty: None,
    reputation_bonus: None,
    armor_elusive: None,
    defend: None,
    copies: 0,
    faction: None,
};

/// Return the compile-time static `EnemyDefinition` for General Volkare's personal attack
/// corresponding to `die_color`.
pub fn get_volkare_attack_def(die_color: ManaColor) -> &'static EnemyDefinition {
    match die_color {
        ManaColor::Red => &VOLKARE_DEF_RED,
        ManaColor::Blue => &VOLKARE_DEF_BLUE,
        ManaColor::Green => &VOLKARE_DEF_GREEN,
        ManaColor::White => &VOLKARE_DEF_WHITE,
        ManaColor::Black => &VOLKARE_DEF_BLACK,
        ManaColor::Gold => &VOLKARE_DEF_GOLD,
    }
}

/// Return General Volkare's verified physical-token personal attack profile for `die_color`.
pub fn get_volkare_attack(die_color: ManaColor) -> VolkareAttackProfile {
    let def = get_volkare_attack_def(die_color);
    VolkareAttackProfile {
        die_color,
        attack: def.attack,
        element: def.attack_element,
        abilities: def.abilities,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{attack_count, get_enemy};

    #[test]
    fn volkare_die_roll_determines_attack_element_strength_and_abilities() {
        let expected: [(ManaColor, u32, Element, &[EnemyAbilityType]); 6] = [
            (ManaColor::Red, 3, Element::Fire, VOLKARE_BASE_ABILITIES),
            (ManaColor::Blue, 3, Element::Ice, VOLKARE_BASE_ABILITIES),
            (ManaColor::Green, 4, Element::Physical, VOLKARE_GREEN_ABILITIES),
            (ManaColor::White, 3, Element::Physical, VOLKARE_WHITE_ABILITIES),
            (ManaColor::Black, 3, Element::Physical, VOLKARE_BLACK_ABILITIES),
            (ManaColor::Gold, 3, Element::ColdFire, VOLKARE_BASE_ABILITIES),
        ];

        for (die_color, attack, element, abilities) in expected {
            let profile = get_volkare_attack(die_color);
            assert_eq!(
                profile,
                VolkareAttackProfile {
                    die_color,
                    attack,
                    element,
                    abilities,
                }
            );

            let def = get_volkare_attack_def(die_color);
            assert_eq!(def.id, ENEMY_VOLKARE);
            assert_eq!(def.name, "General Volkare");
            assert_eq!(def.color, EnemyColor::Red);
            assert_eq!(def.attack, attack);
            assert_eq!(def.attack_element, element);
            assert_eq!(def.armor, 0);
            assert_eq!(def.fame, 0);
            assert!(def.resistances.is_empty());
            assert_eq!(def.abilities, abilities);
            assert_eq!(attack_count(def), 1);
            assert_eq!(def.copies, 0);
            assert!(def.abilities.contains(&EnemyAbilityType::Brutal));
            assert!(def.abilities.contains(&EnemyAbilityType::Assassination));
            assert!(def.abilities.contains(&EnemyAbilityType::ArcaneImmunity));
        }

        // Volkare is not a drawable bag enemy token.
        assert!(get_enemy(ENEMY_VOLKARE).is_none());
    }
}
