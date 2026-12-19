//! Static enemy definitions for all base game, Lost Legion, and Shades of Tezla faction enemies.
//!
//! Each enemy is a `&'static EnemyDefinition` returned by `get_enemy(id)`.
//! Uses compile-time constants for zero-allocation lookups.

use mk_types::enums::{EnemyAbilityType, EnemyColor, Element, Faction, ResistanceElement};

// =============================================================================
// Types
// =============================================================================

/// A single attack instance for enemies with multiple attacks.
#[derive(Debug, Clone, Copy)]
pub struct EnemyAttack {
    pub damage: u32,
    pub element: Element,
    pub ability: Option<EnemyAbilityType>,
}

/// Complete static enemy definition.
#[derive(Debug)]
pub struct EnemyDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub color: EnemyColor,
    pub attack: u32,
    pub attack_element: Element,
    pub armor: u32,
    pub fame: u32,
    pub resistances: &'static [ResistanceElement],
    pub abilities: &'static [EnemyAbilityType],
    /// Multi-attack: overrides single attack/attack_element when present.
    pub attacks: Option<&'static [EnemyAttack]>,
    pub reputation_penalty: Option<u32>,
    pub reputation_bonus: Option<u32>,
    /// Higher armor for Elusive enemies.
    pub armor_elusive: Option<u32>,
    /// Defend bonus value.
    pub defend: Option<u32>,
    /// Number of physical tokens in the enemy bag (typically 2).
    pub copies: u32,
    /// Optional Shades of Tezla faction association.
    pub faction: Option<Faction>,
}

// =============================================================================
// GREEN enemies (20) — Marauding Orcs
// =============================================================================

static DIGGERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_DIGGERS, name: "Diggers", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 3, fame: 2,
    resistances: &[], abilities: &[EnemyAbilityType::Fortified],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static PROWLERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_PROWLERS, name: "Prowlers", color: EnemyColor::Green,
    attack: 4, attack_element: Element::Physical, armor: 3, fame: 2,
    resistances: &[], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static CURSED_HAGS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CURSED_HAGS, name: "Cursed Hags", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 5, fame: 3,
    resistances: &[], abilities: &[EnemyAbilityType::Poison],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static WOLF_RIDERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_WOLF_RIDERS, name: "Wolf Riders", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 4, fame: 3,
    resistances: &[], abilities: &[EnemyAbilityType::Swift],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static IRONCLADS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_IRONCLADS, name: "Ironclads", color: EnemyColor::Green,
    attack: 4, attack_element: Element::Physical, armor: 3, fame: 4,
    resistances: &[ResistanceElement::Physical], abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ORC_SUMMONERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ORC_SUMMONERS, name: "Orc Summoners", color: EnemyColor::Green,
    attack: 0, attack_element: Element::Physical, armor: 4, fame: 4,
    resistances: &[], abilities: &[EnemyAbilityType::Summon],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static CENTAUR_OUTRIDERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CENTAUR_OUTRIDERS, name: "Centaur Outriders", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 5, fame: 2,
    resistances: &[], abilities: &[EnemyAbilityType::Swift],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static ORC_SKIRMISHERS_ATTACKS: [EnemyAttack; 2] = [
    EnemyAttack { damage: 1, element: Element::Physical, ability: None },
    EnemyAttack { damage: 1, element: Element::Physical, ability: None },
];

static ORC_SKIRMISHERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ORC_SKIRMISHERS, name: "Orc Skirmishers", color: EnemyColor::Green,
    attack: 0, attack_element: Element::Physical, armor: 4, fame: 2,
    resistances: &[], abilities: &[],
    attacks: Some(&ORC_SKIRMISHERS_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ORC_WAR_BEASTS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ORC_WAR_BEASTS, name: "Orc War Beasts", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 5, fame: 3,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Unfortified, EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ORC_STONETHROWERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ORC_STONETHROWERS, name: "Orc Stonethrowers", color: EnemyColor::Green,
    attack: 7, attack_element: Element::Physical, armor: 2, fame: 4,
    resistances: &[ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::Fortified, EnemyAbilityType::Cumbersome],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ORC_TRACKER: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ORC_TRACKER, name: "Orc Tracker", color: EnemyColor::Green,
    attack: 4, attack_element: Element::Physical, armor: 3, fame: 3,
    resistances: &[],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::Assassination],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(6), defend: None, copies: 2, faction: None,
};

static SKELETAL_WARRIORS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SKELETAL_WARRIORS, name: "Skeletal Warriors", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 4, fame: 1,
    resistances: &[ResistanceElement::Fire], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static SHROUDED_NECROMANCERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SHROUDED_NECROMANCERS, name: "Shrouded Necromancers", color: EnemyColor::Green,
    attack: 0, attack_element: Element::Physical, armor: 5, fame: 3,
    resistances: &[],
    abilities: &[EnemyAbilityType::Fortified, EnemyAbilityType::SummonGreen],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static CORRUPTED_PRIESTS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CORRUPTED_PRIESTS, name: "Corrupted Priests", color: EnemyColor::Green,
    attack: 4, attack_element: Element::ColdFire, armor: 5, fame: 3,
    resistances: &[], abilities: &[EnemyAbilityType::Defend],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: Some(1), copies: 2, faction: Some(Faction::DarkCrusaders),
};

static GIBBERING_GHOULS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_GIBBERING_GHOULS, name: "Gibbering Ghouls", color: EnemyColor::Green,
    attack: 4, attack_element: Element::Physical, armor: 4, fame: 2,
    resistances: &[], abilities: &[EnemyAbilityType::Vampiric],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static ELEMENTAL_PRIESTS_ATTACKS: [EnemyAttack; 2] = [
    EnemyAttack { damage: 3, element: Element::Fire, ability: None },
    EnemyAttack { damage: 3, element: Element::Ice, ability: None },
];

static ELEMENTAL_PRIESTS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ELEMENTAL_PRIESTS, name: "Elemental Priests", color: EnemyColor::Green,
    attack: 0, attack_element: Element::Physical, armor: 4, fame: 3,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Ice], abilities: &[],
    attacks: Some(&ELEMENTAL_PRIESTS_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static ELVEN_PROTECTORS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ELVEN_PROTECTORS, name: "Elven Protectors", color: EnemyColor::Green,
    attack: 3, attack_element: Element::Physical, armor: 4, fame: 2,
    resistances: &[ResistanceElement::Fire], abilities: &[EnemyAbilityType::Defend],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: Some(2), copies: 2, faction: Some(Faction::Elementalist),
};

static CLOUD_GRIFFONS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CLOUD_GRIFFONS, name: "Cloud Griffons", color: EnemyColor::Green,
    attack: 4, attack_element: Element::Physical, armor: 4, fame: 3,
    resistances: &[],
    abilities: &[EnemyAbilityType::Unfortified, EnemyAbilityType::Swift, EnemyAbilityType::Elusive],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(8), defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static CRYSTAL_SPRITES_ATTACKS: [EnemyAttack; 2] = [
    EnemyAttack { damage: 1, element: Element::Ice, ability: None },
    EnemyAttack { damage: 1, element: Element::Ice, ability: None },
];

static CRYSTAL_SPRITES: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CRYSTAL_SPRITES, name: "Crystal Sprites", color: EnemyColor::Green,
    attack: 0, attack_element: Element::Physical, armor: 1, fame: 1,
    resistances: &[ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::Defend],
    attacks: Some(&CRYSTAL_SPRITES_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(2), defend: Some(1), copies: 2, faction: Some(Faction::Elementalist),
};

static ZOMBIE_HORDE_ATTACKS: [EnemyAttack; 3] = [
    EnemyAttack { damage: 1, element: Element::Physical, ability: None },
    EnemyAttack { damage: 1, element: Element::Physical, ability: None },
    EnemyAttack { damage: 1, element: Element::Physical, ability: None },
];

static ZOMBIE_HORDE: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ZOMBIE_HORDE, name: "Zombie Horde", color: EnemyColor::Green,
    attack: 0, attack_element: Element::Physical, armor: 5, fame: 2,
    resistances: &[ResistanceElement::Ice], abilities: &[EnemyAbilityType::Cumbersome],
    attacks: Some(&ZOMBIE_HORDE_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

// =============================================================================
// GRAY enemies (7) — Keep Garrison
// =============================================================================

static CROSSBOWMEN: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CROSSBOWMEN, name: "Crossbowmen", color: EnemyColor::Gray,
    attack: 4, attack_element: Element::Physical, armor: 4, fame: 3,
    resistances: &[], abilities: &[EnemyAbilityType::Swift],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 3, faction: None,
};

static GUARDSMEN: EnemyDefinition = EnemyDefinition {
    id: ENEMY_GUARDSMEN, name: "Guardsmen", color: EnemyColor::Gray,
    attack: 3, attack_element: Element::Physical, armor: 7, fame: 3,
    resistances: &[], abilities: &[EnemyAbilityType::Fortified],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 3, faction: None,
};

static SWORDSMEN: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SWORDSMEN, name: "Swordsmen", color: EnemyColor::Gray,
    attack: 6, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static GOLEMS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_GOLEMS, name: "Golems", color: EnemyColor::Gray,
    attack: 2, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[ResistanceElement::Physical], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static HEROES_ATTACKS: [EnemyAttack; 2] = [
    EnemyAttack { damage: 5, element: Element::Physical, ability: None },
    EnemyAttack { damage: 3, element: Element::Physical, ability: None },
];

static HEROES_ENEMY: EnemyDefinition = EnemyDefinition {
    id: ENEMY_HEROES, name: "Heroes", color: EnemyColor::Gray,
    attack: 5, attack_element: Element::Physical, armor: 4, fame: 5,
    resistances: &[], abilities: &[EnemyAbilityType::Fortified],
    attacks: Some(&HEROES_ATTACKS),
    reputation_penalty: Some(1), reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 1, faction: None,
};

static THUGS_GRAY: EnemyDefinition = EnemyDefinition {
    id: ENEMY_THUGS_GRAY, name: "Thugs", color: EnemyColor::Gray,
    attack: 3, attack_element: Element::Physical, armor: 5, fame: 2,
    resistances: &[], abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: Some(1),
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static SHOCKTROOPS_GRAY: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SHOCKTROOPS_GRAY, name: "Shocktroops", color: EnemyColor::Gray,
    attack: 5, attack_element: Element::Physical, armor: 3, fame: 3,
    resistances: &[],
    abilities: &[EnemyAbilityType::Unfortified, EnemyAbilityType::Elusive],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(6), defend: None, copies: 2, faction: None,
};

// =============================================================================
// BROWN enemies (16) — Dungeon Monsters
// =============================================================================

static AIR_ELEMENTAL: EnemyDefinition = EnemyDefinition {
    id: ENEMY_AIR_ELEMENTAL, name: "Air Elemental", color: EnemyColor::Brown,
    attack: 3, attack_element: Element::ColdFire, armor: 4, fame: 4,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Swift, EnemyAbilityType::Elusive],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(8), defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static MINOTAUR: EnemyDefinition = EnemyDefinition {
    id: ENEMY_MINOTAUR, name: "Minotaur", color: EnemyColor::Brown,
    attack: 5, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[], abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static GARGOYLE: EnemyDefinition = EnemyDefinition {
    id: ENEMY_GARGOYLE, name: "Gargoyle", color: EnemyColor::Brown,
    attack: 5, attack_element: Element::Physical, armor: 4, fame: 4,
    resistances: &[ResistanceElement::Physical], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static MEDUSA: EnemyDefinition = EnemyDefinition {
    id: ENEMY_MEDUSA, name: "Medusa", color: EnemyColor::Brown,
    attack: 6, attack_element: Element::Physical, armor: 4, fame: 5,
    resistances: &[], abilities: &[EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static CRYPT_WORM: EnemyDefinition = EnemyDefinition {
    id: ENEMY_CRYPT_WORM, name: "Crypt Worm", color: EnemyColor::Brown,
    attack: 6, attack_element: Element::Physical, armor: 6, fame: 5,
    resistances: &[], abilities: &[EnemyAbilityType::Fortified],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static WEREWOLF: EnemyDefinition = EnemyDefinition {
    id: ENEMY_WEREWOLF, name: "Werewolf", color: EnemyColor::Brown,
    attack: 7, attack_element: Element::Physical, armor: 5, fame: 5,
    resistances: &[], abilities: &[EnemyAbilityType::Swift],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static SHADOW: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SHADOW, name: "Shadow", color: EnemyColor::Brown,
    attack: 4, attack_element: Element::ColdFire, armor: 4, fame: 4,
    resistances: &[],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::ArcaneImmunity],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(8), defend: None, copies: 2, faction: None,
};

static FIRE_ELEMENTAL: EnemyDefinition = EnemyDefinition {
    id: ENEMY_FIRE_ELEMENTAL, name: "Fire Elemental", color: EnemyColor::Brown,
    attack: 7, attack_element: Element::Physical, armor: 6, fame: 4,
    resistances: &[ResistanceElement::Fire], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static EARTH_ELEMENTAL: EnemyDefinition = EnemyDefinition {
    id: ENEMY_EARTH_ELEMENTAL, name: "Earth Elemental", color: EnemyColor::Brown,
    attack: 4, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::Fortified, EnemyAbilityType::Cumbersome, EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static MUMMY: EnemyDefinition = EnemyDefinition {
    id: ENEMY_MUMMY, name: "Mummy", color: EnemyColor::Brown,
    attack: 4, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[ResistanceElement::Ice, ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::Poison],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static HYDRA_ATTACKS: [EnemyAttack; 3] = [
    EnemyAttack { damage: 2, element: Element::Physical, ability: None },
    EnemyAttack { damage: 2, element: Element::Physical, ability: None },
    EnemyAttack { damage: 2, element: Element::Physical, ability: None },
];

static HYDRA: EnemyDefinition = EnemyDefinition {
    id: ENEMY_HYDRA, name: "Hydra", color: EnemyColor::Brown,
    attack: 0, attack_element: Element::Physical, armor: 6, fame: 5,
    resistances: &[ResistanceElement::Ice], abilities: &[],
    attacks: Some(&HYDRA_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static MANTICORE: EnemyDefinition = EnemyDefinition {
    id: ENEMY_MANTICORE, name: "Manticore", color: EnemyColor::Brown,
    attack: 4, attack_element: Element::Physical, armor: 6, fame: 5,
    resistances: &[ResistanceElement::Fire],
    abilities: &[EnemyAbilityType::Swift, EnemyAbilityType::Assassination, EnemyAbilityType::Poison],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static WATER_ELEMENTAL: EnemyDefinition = EnemyDefinition {
    id: ENEMY_WATER_ELEMENTAL, name: "Water Elemental", color: EnemyColor::Brown,
    attack: 6, attack_element: Element::Physical, armor: 7, fame: 4,
    resistances: &[ResistanceElement::Ice], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static VAMPIRE: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VAMPIRE, name: "Vampire", color: EnemyColor::Brown,
    attack: 5, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::Vampiric],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(10), defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static BLOOD_DEMON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_BLOOD_DEMON, name: "Blood Demon", color: EnemyColor::Brown,
    attack: 6, attack_element: Element::Physical, armor: 6, fame: 5,
    resistances: &[ResistanceElement::Fire],
    abilities: &[EnemyAbilityType::Brutal, EnemyAbilityType::Assassination, EnemyAbilityType::ArcaneImmunity],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static PAIN_WRAITH: EnemyDefinition = EnemyDefinition {
    id: ENEMY_PAIN_WRAITH, name: "Pain Wraith", color: EnemyColor::Brown,
    attack: 4, attack_element: Element::Physical, armor: 4, fame: 3,
    resistances: &[],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(8), defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

// =============================================================================
// VIOLET enemies (8) — Mage Tower Defenders
// =============================================================================

static MONKS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_MONKS, name: "Monks", color: EnemyColor::Violet,
    attack: 5, attack_element: Element::Physical, armor: 5, fame: 4,
    resistances: &[], abilities: &[EnemyAbilityType::Poison],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ILLUSIONISTS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ILLUSIONISTS, name: "Illusionists", color: EnemyColor::Violet,
    attack: 0, attack_element: Element::Physical, armor: 3, fame: 4,
    resistances: &[ResistanceElement::Physical], abilities: &[EnemyAbilityType::Summon],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ICE_MAGES: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ICE_MAGES, name: "Ice Mages", color: EnemyColor::Violet,
    attack: 5, attack_element: Element::Ice, armor: 6, fame: 5,
    resistances: &[ResistanceElement::Ice], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static FIRE_MAGES: EnemyDefinition = EnemyDefinition {
    id: ENEMY_FIRE_MAGES, name: "Fire Mages", color: EnemyColor::Violet,
    attack: 6, attack_element: Element::Fire, armor: 5, fame: 5,
    resistances: &[ResistanceElement::Fire], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ICE_GOLEMS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ICE_GOLEMS, name: "Ice Golems", color: EnemyColor::Violet,
    attack: 2, attack_element: Element::Ice, armor: 4, fame: 5,
    resistances: &[ResistanceElement::Ice, ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 1, faction: None,
};

static FIRE_GOLEMS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_FIRE_GOLEMS, name: "Fire Golems", color: EnemyColor::Violet,
    attack: 3, attack_element: Element::Fire, armor: 4, fame: 5,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 1, faction: None,
};

static SORCERERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SORCERERS, name: "Sorcerers", color: EnemyColor::Violet,
    attack: 6, attack_element: Element::Physical, armor: 6, fame: 5,
    resistances: &[],
    abilities: &[EnemyAbilityType::Assassination, EnemyAbilityType::Poison, EnemyAbilityType::ArcaneImmunity],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static MAGIC_FAMILIARS_ATTACKS: [EnemyAttack; 2] = [
    EnemyAttack { damage: 3, element: Element::Physical, ability: None },
    EnemyAttack { damage: 3, element: Element::Physical, ability: None },
];

static MAGIC_FAMILIARS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_MAGIC_FAMILIARS, name: "Magic Familiars", color: EnemyColor::Violet,
    attack: 0, attack_element: Element::Physical, armor: 7, fame: 5,
    resistances: &[],
    abilities: &[EnemyAbilityType::Unfortified, EnemyAbilityType::Brutal],
    attacks: Some(&MAGIC_FAMILIARS_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

// =============================================================================
// WHITE enemies (10) — City Garrison
// =============================================================================

static THUGS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_THUGS, name: "Thugs", color: EnemyColor::White,
    attack: 6, attack_element: Element::Physical, armor: 5, fame: 5,
    resistances: &[], abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static SHOCKTROOPS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SHOCKTROOPS, name: "Shocktroops", color: EnemyColor::White,
    attack: 5, attack_element: Element::Physical, armor: 5, fame: 5,
    resistances: &[], abilities: &[EnemyAbilityType::Swift, EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static FREEZERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_FREEZERS, name: "Freezers", color: EnemyColor::White,
    attack: 3, attack_element: Element::Ice, armor: 7, fame: 7,
    resistances: &[ResistanceElement::Fire],
    abilities: &[EnemyAbilityType::Paralyze, EnemyAbilityType::Swift],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 3, faction: None,
};

static GUNNERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_GUNNERS, name: "Gunners", color: EnemyColor::White,
    attack: 6, attack_element: Element::Fire, armor: 6, fame: 7,
    resistances: &[ResistanceElement::Ice], abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 3, faction: None,
};

static FIRE_CATAPULT: EnemyDefinition = EnemyDefinition {
    id: ENEMY_FIRE_CATAPULT, name: "Fire Catapult", color: EnemyColor::White,
    attack: 8, attack_element: Element::Fire, armor: 7, fame: 7,
    resistances: &[],
    abilities: &[EnemyAbilityType::Fortified, EnemyAbilityType::Cumbersome],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 1, faction: None,
};

static ICE_CATAPULT: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ICE_CATAPULT, name: "Ice Catapult", color: EnemyColor::White,
    attack: 9, attack_element: Element::Ice, armor: 6, fame: 7,
    resistances: &[],
    abilities: &[EnemyAbilityType::Fortified, EnemyAbilityType::Cumbersome],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 1, faction: None,
};

static ALTEM_GUARDSMEN: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ALTEM_GUARDSMEN, name: "Altem Guardsmen", color: EnemyColor::White,
    attack: 5, attack_element: Element::Physical, armor: 7, fame: 8,
    resistances: &[ResistanceElement::Physical, ResistanceElement::Fire, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Fortified],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ALTEM_MAGES: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ALTEM_MAGES, name: "Altem Mages", color: EnemyColor::White,
    attack: 4, attack_element: Element::ColdFire, armor: 8, fame: 8,
    resistances: &[ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::Brutal, EnemyAbilityType::Poison],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static DELPHANA_MASTERS: EnemyDefinition = EnemyDefinition {
    id: ENEMY_DELPHANA_MASTERS, name: "Delphana Masters", color: EnemyColor::White,
    attack: 5, attack_element: Element::ColdFire, armor: 8, fame: 9,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Assassination, EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static GRIM_LEGIONNARIES: EnemyDefinition = EnemyDefinition {
    id: ENEMY_GRIM_LEGIONNARIES, name: "Grim Legionnaries", color: EnemyColor::White,
    attack: 11, attack_element: Element::Physical, armor: 10, fame: 8,
    resistances: &[],
    abilities: &[EnemyAbilityType::Unfortified, EnemyAbilityType::ArcaneImmunity],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

// =============================================================================
// RED enemies (11) — Draconum
// =============================================================================

static SWAMP_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SWAMP_DRAGON, name: "Swamp Dragon", color: EnemyColor::Red,
    attack: 5, attack_element: Element::Physical, armor: 9, fame: 7,
    resistances: &[], abilities: &[EnemyAbilityType::Swift, EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static FIRE_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_FIRE_DRAGON, name: "Fire Dragon", color: EnemyColor::Red,
    attack: 9, attack_element: Element::Fire, armor: 7, fame: 8,
    resistances: &[ResistanceElement::Physical, ResistanceElement::Fire],
    abilities: &[],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static ICE_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_ICE_DRAGON, name: "Ice Dragon", color: EnemyColor::Red,
    attack: 6, attack_element: Element::Ice, armor: 7, fame: 8,
    resistances: &[ResistanceElement::Physical, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static HIGH_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_HIGH_DRAGON, name: "High Dragon", color: EnemyColor::Red,
    attack: 6, attack_element: Element::ColdFire, armor: 9, fame: 9,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static DEATH_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_DEATH_DRAGON, name: "Death Dragon", color: EnemyColor::Red,
    attack: 7, attack_element: Element::Physical, armor: 9, fame: 6,
    resistances: &[],
    abilities: &[EnemyAbilityType::Assassination, EnemyAbilityType::Paralyze],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static LAVA_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_LAVA_DRAGON, name: "Lava Dragon", color: EnemyColor::Red,
    attack: 6, attack_element: Element::Fire, armor: 8, fame: 8,
    resistances: &[ResistanceElement::Fire],
    abilities: &[EnemyAbilityType::Fortified, EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static SAVAGE_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_SAVAGE_DRAGON, name: "Savage Dragon", color: EnemyColor::Red,
    attack: 5, attack_element: Element::Physical, armor: 7, fame: 6,
    resistances: &[ResistanceElement::Physical], abilities: &[EnemyAbilityType::Brutal],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static DRAGON_SUMMONER_ATTACKS: [EnemyAttack; 2] = [
    EnemyAttack { damage: 0, element: Element::Physical, ability: Some(EnemyAbilityType::Summon) },
    EnemyAttack { damage: 0, element: Element::Physical, ability: Some(EnemyAbilityType::Summon) },
];

static DRAGON_SUMMONER: EnemyDefinition = EnemyDefinition {
    id: ENEMY_DRAGON_SUMMONER, name: "Dragon Summoner", color: EnemyColor::Red,
    attack: 0, attack_element: Element::Physical, armor: 8, fame: 9,
    resistances: &[ResistanceElement::Physical],
    abilities: &[EnemyAbilityType::ArcaneImmunity],
    attacks: Some(&DRAGON_SUMMONER_ATTACKS),
    reputation_penalty: None, reputation_bonus: None,
    armor_elusive: None, defend: None, copies: 2, faction: None,
};

static LIGHTNING_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_LIGHTNING_DRAGON, name: "Lightning Dragon", color: EnemyColor::Red,
    attack: 6, attack_element: Element::ColdFire, armor: 7, fame: 7,
    resistances: &[ResistanceElement::Fire, ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Elusive],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(14), defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

static VAMPIRE_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_VAMPIRE_DRAGON, name: "Vampire Dragon", color: EnemyColor::Red,
    attack: 8, attack_element: Element::Physical, armor: 8, fame: 7,
    resistances: &[],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::Vampiric],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(16), defend: None, copies: 2, faction: Some(Faction::DarkCrusaders),
};

static STORM_DRAGON: EnemyDefinition = EnemyDefinition {
    id: ENEMY_STORM_DRAGON, name: "Storm Dragon", color: EnemyColor::Red,
    attack: 4, attack_element: Element::Ice, armor: 7, fame: 7,
    resistances: &[ResistanceElement::Ice],
    abilities: &[EnemyAbilityType::Elusive, EnemyAbilityType::Swift],
    attacks: None, reputation_penalty: None, reputation_bonus: None,
    armor_elusive: Some(14), defend: None, copies: 2, faction: Some(Faction::Elementalist),
};

// =============================================================================
// Shared Enemy ID Constants & Lookup Table
// =============================================================================

/// Defines canonical `pub const ENEMY_*` wire IDs, per-color canonical ID slices,
/// and `get_enemy` from a single table so each wire string is declared once.
macro_rules! define_enemy_ids {
    (
        $(
            $(#[$slice_meta:meta])*
            $slice_const:ident => [
                $($const_name:ident => ($id:literal, $def:ident)),* $(,)?
            ]
        ),* $(,)?
    ) => {
        $(
            $(pub const $const_name: &str = $id;)*

            $(#[$slice_meta])*
            pub const $slice_const: &[&str] = &[$($const_name),*];
        )*

        /// Look up an enemy definition by ID. Returns `None` for unknown IDs.
        pub fn get_enemy(id: &str) -> Option<&'static EnemyDefinition> {
            match id {
                $(
                    $($const_name => Some(&$def),)*
                )*
                _ => None,
            }
        }
    };
}

define_enemy_ids!(
    /// All 20 Green (Marauding Orcs) enemy IDs in canonical order.
    GREEN_ENEMY_IDS => [
        ENEMY_DIGGERS => ("diggers", DIGGERS),
        ENEMY_PROWLERS => ("prowlers", PROWLERS),
        ENEMY_CURSED_HAGS => ("cursed_hags", CURSED_HAGS),
        ENEMY_WOLF_RIDERS => ("wolf_riders", WOLF_RIDERS),
        ENEMY_IRONCLADS => ("ironclads", IRONCLADS),
        ENEMY_ORC_SUMMONERS => ("orc_summoners", ORC_SUMMONERS),
        ENEMY_CENTAUR_OUTRIDERS => ("centaur_outriders", CENTAUR_OUTRIDERS),
        ENEMY_ORC_SKIRMISHERS => ("orc_skirmishers", ORC_SKIRMISHERS),
        ENEMY_ORC_WAR_BEASTS => ("orc_war_beasts", ORC_WAR_BEASTS),
        ENEMY_ORC_STONETHROWERS => ("orc_stonethrowers", ORC_STONETHROWERS),
        ENEMY_ORC_TRACKER => ("orc_tracker", ORC_TRACKER),
        ENEMY_SKELETAL_WARRIORS => ("skeletal_warriors", SKELETAL_WARRIORS),
        ENEMY_SHROUDED_NECROMANCERS => ("shrouded_necromancers", SHROUDED_NECROMANCERS),
        ENEMY_CORRUPTED_PRIESTS => ("corrupted_priests", CORRUPTED_PRIESTS),
        ENEMY_GIBBERING_GHOULS => ("gibbering_ghouls", GIBBERING_GHOULS),
        ENEMY_ELEMENTAL_PRIESTS => ("elemental_priests", ELEMENTAL_PRIESTS),
        ENEMY_ELVEN_PROTECTORS => ("elven_protectors", ELVEN_PROTECTORS),
        ENEMY_CLOUD_GRIFFONS => ("cloud_griffons", CLOUD_GRIFFONS),
        ENEMY_CRYSTAL_SPRITES => ("crystal_sprites", CRYSTAL_SPRITES),
        ENEMY_ZOMBIE_HORDE => ("zombie_horde", ZOMBIE_HORDE),
    ],
    /// All 7 Gray (Keep Garrison) enemy IDs in canonical order.
    GRAY_ENEMY_IDS => [
        ENEMY_CROSSBOWMEN => ("crossbowmen", CROSSBOWMEN),
        ENEMY_GUARDSMEN => ("guardsmen", GUARDSMEN),
        ENEMY_SWORDSMEN => ("swordsmen", SWORDSMEN),
        ENEMY_GOLEMS => ("golems", GOLEMS),
        ENEMY_HEROES => ("heroes", HEROES_ENEMY),
        ENEMY_THUGS_GRAY => ("thugs_gray", THUGS_GRAY),
        ENEMY_SHOCKTROOPS_GRAY => ("shocktroops_gray", SHOCKTROOPS_GRAY),
    ],
    /// All 16 Brown (Dungeon Monsters) enemy IDs in canonical order.
    BROWN_ENEMY_IDS => [
        ENEMY_AIR_ELEMENTAL => ("air_elemental", AIR_ELEMENTAL),
        ENEMY_MINOTAUR => ("minotaur", MINOTAUR),
        ENEMY_GARGOYLE => ("gargoyle", GARGOYLE),
        ENEMY_MEDUSA => ("medusa", MEDUSA),
        ENEMY_CRYPT_WORM => ("crypt_worm", CRYPT_WORM),
        ENEMY_WEREWOLF => ("werewolf", WEREWOLF),
        ENEMY_SHADOW => ("shadow", SHADOW),
        ENEMY_FIRE_ELEMENTAL => ("fire_elemental", FIRE_ELEMENTAL),
        ENEMY_EARTH_ELEMENTAL => ("earth_elemental", EARTH_ELEMENTAL),
        ENEMY_MUMMY => ("mummy", MUMMY),
        ENEMY_HYDRA => ("hydra", HYDRA),
        ENEMY_MANTICORE => ("manticore", MANTICORE),
        ENEMY_WATER_ELEMENTAL => ("water_elemental", WATER_ELEMENTAL),
        ENEMY_VAMPIRE => ("vampire", VAMPIRE),
        ENEMY_BLOOD_DEMON => ("blood_demon", BLOOD_DEMON),
        ENEMY_PAIN_WRAITH => ("pain_wraith", PAIN_WRAITH),
    ],
    /// All 8 Violet (Mage Tower Defenders) enemy IDs in canonical order.
    VIOLET_ENEMY_IDS => [
        ENEMY_MONKS => ("monks", MONKS),
        ENEMY_ILLUSIONISTS => ("illusionists", ILLUSIONISTS),
        ENEMY_ICE_MAGES => ("ice_mages", ICE_MAGES),
        ENEMY_FIRE_MAGES => ("fire_mages", FIRE_MAGES),
        ENEMY_ICE_GOLEMS => ("ice_golems", ICE_GOLEMS),
        ENEMY_FIRE_GOLEMS => ("fire_golems", FIRE_GOLEMS),
        ENEMY_SORCERERS => ("sorcerers", SORCERERS),
        ENEMY_MAGIC_FAMILIARS => ("magic_familiars", MAGIC_FAMILIARS),
    ],
    /// All 10 White (City Garrison) enemy IDs in canonical order.
    WHITE_ENEMY_IDS => [
        ENEMY_THUGS => ("thugs", THUGS),
        ENEMY_SHOCKTROOPS => ("shocktroops", SHOCKTROOPS),
        ENEMY_FREEZERS => ("freezers", FREEZERS),
        ENEMY_GUNNERS => ("gunners", GUNNERS),
        ENEMY_FIRE_CATAPULT => ("fire_catapult", FIRE_CATAPULT),
        ENEMY_ICE_CATAPULT => ("ice_catapult", ICE_CATAPULT),
        ENEMY_ALTEM_GUARDSMEN => ("altem_guardsmen", ALTEM_GUARDSMEN),
        ENEMY_ALTEM_MAGES => ("altem_mages", ALTEM_MAGES),
        ENEMY_DELPHANA_MASTERS => ("delphana_masters", DELPHANA_MASTERS),
        ENEMY_GRIM_LEGIONNARIES => ("grim_legionnaries", GRIM_LEGIONNARIES),
    ],
    /// All 11 Red (Draconum) enemy IDs in canonical order.
    RED_ENEMY_IDS => [
        ENEMY_SWAMP_DRAGON => ("swamp_dragon", SWAMP_DRAGON),
        ENEMY_FIRE_DRAGON => ("fire_dragon", FIRE_DRAGON),
        ENEMY_ICE_DRAGON => ("ice_dragon", ICE_DRAGON),
        ENEMY_HIGH_DRAGON => ("high_dragon", HIGH_DRAGON),
        ENEMY_DEATH_DRAGON => ("death_dragon", DEATH_DRAGON),
        ENEMY_LAVA_DRAGON => ("lava_dragon", LAVA_DRAGON),
        ENEMY_SAVAGE_DRAGON => ("savage_dragon", SAVAGE_DRAGON),
        ENEMY_DRAGON_SUMMONER => ("dragon_summoner", DRAGON_SUMMONER),
        ENEMY_LIGHTNING_DRAGON => ("lightning_dragon", LIGHTNING_DRAGON),
        ENEMY_VAMPIRE_DRAGON => ("vampire_dragon", VAMPIRE_DRAGON),
        ENEMY_STORM_DRAGON => ("storm_dragon", STORM_DRAGON),
    ],
);

/// All 72 enemy IDs across every `EnemyColor`.
pub fn all_enemy_ids() -> Vec<&'static str> {
    mk_types::enums::ALL_ENEMY_COLORS
        .into_iter()
        .flat_map(|color| all_enemy_ids_for_color(color).iter().copied())
        .collect()
}

/// All enemy IDs for a given color.
pub fn all_enemy_ids_for_color(color: EnemyColor) -> &'static [&'static str] {
    match color {
        EnemyColor::Green => GREEN_ENEMY_IDS,
        EnemyColor::Gray => GRAY_ENEMY_IDS,
        EnemyColor::Brown => BROWN_ENEMY_IDS,
        EnemyColor::Violet => VIOLET_ENEMY_IDS,
        EnemyColor::White => WHITE_ENEMY_IDS,
        EnemyColor::Red => RED_ENEMY_IDS,
    }
}

/// Enemy IDs for a given color filtered by optional faction (`None` = non-faction enemies).
pub fn enemy_ids_for_color_and_faction(
    color: EnemyColor,
    faction: Option<Faction>,
) -> Vec<&'static str> {
    all_enemy_ids_for_color(color)
        .iter()
        .copied()
        .filter(|&id| get_enemy(id).and_then(|d| d.faction) == faction)
        .collect()
}

/// Number of attacks for an enemy. If multi-attack, returns attacks.len(); otherwise 1.
pub fn attack_count(def: &EnemyDefinition) -> usize {
    match def.attacks {
        Some(attacks) => attacks.len(),
        None => 1,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_enemy_diggers() {
        let e = get_enemy(ENEMY_DIGGERS).unwrap();
        assert_eq!(e.id, ENEMY_DIGGERS);
        assert_eq!(e.name, "Diggers");
        assert_eq!(e.color, EnemyColor::Green);
        assert_eq!(e.attack, 3);
        assert_eq!(e.armor, 3);
        assert_eq!(e.fame, 2);
        assert!(e.abilities.contains(&EnemyAbilityType::Fortified));
    }

    #[test]
    fn get_enemy_nonexistent_returns_none() {
        assert!(get_enemy("nonexistent").is_none());
    }

    #[test]
    fn green_enemies_count() {
        let ids = all_enemy_ids_for_color(EnemyColor::Green);
        assert_eq!(ids.len(), 20);
    }

    #[test]
    fn gray_enemies_count() {
        let ids = all_enemy_ids_for_color(EnemyColor::Gray);
        assert_eq!(ids.len(), 7);
    }

    #[test]
    fn brown_enemies_count() {
        let ids = all_enemy_ids_for_color(EnemyColor::Brown);
        assert_eq!(ids.len(), 16);
    }

    #[test]
    fn violet_enemies_count() {
        let ids = all_enemy_ids_for_color(EnemyColor::Violet);
        assert_eq!(ids.len(), 8);
    }

    #[test]
    fn white_enemies_count() {
        let ids = all_enemy_ids_for_color(EnemyColor::White);
        assert_eq!(ids.len(), 10);
    }

    #[test]
    fn red_enemies_count() {
        let ids = all_enemy_ids_for_color(EnemyColor::Red);
        assert_eq!(ids.len(), 11);
    }

    #[test]
    fn total_enemy_count() {
        let total: usize = [
            EnemyColor::Green, EnemyColor::Gray, EnemyColor::Brown,
            EnemyColor::Violet, EnemyColor::White, EnemyColor::Red,
        ].iter().map(|c| all_enemy_ids_for_color(*c).len()).sum();
        assert_eq!(total, 72);
    }

    #[test]
    fn all_ids_resolve() {
        for color in [
            EnemyColor::Green, EnemyColor::Gray, EnemyColor::Brown,
            EnemyColor::Violet, EnemyColor::White, EnemyColor::Red,
        ] {
            for &id in all_enemy_ids_for_color(color) {
                let def = get_enemy(id).unwrap_or_else(|| panic!("Missing enemy: {}", id));
                assert_eq!(def.id, id);
                assert_eq!(def.color, color);
            }
        }
    }

    #[test]
    fn multi_attack_enemy_orc_skirmishers() {
        let e = get_enemy(ENEMY_ORC_SKIRMISHERS).unwrap();
        let attacks = e.attacks.unwrap();
        assert_eq!(attacks.len(), 2);
        assert_eq!(attacks[0].damage, 1);
        assert_eq!(attacks[1].damage, 1);
    }

    #[test]
    fn multi_attack_enemy_heroes() {
        let e = get_enemy(ENEMY_HEROES).unwrap();
        let attacks = e.attacks.unwrap();
        assert_eq!(attacks.len(), 2);
        assert_eq!(attacks[0].damage, 5);
        assert_eq!(attacks[1].damage, 3);
        assert_eq!(e.reputation_penalty, Some(1));
    }

    #[test]
    fn elusive_enemy_orc_tracker() {
        let e = get_enemy(ENEMY_ORC_TRACKER).unwrap();
        assert_eq!(e.armor, 3);
        assert_eq!(e.armor_elusive, Some(6));
        assert!(e.abilities.contains(&EnemyAbilityType::Elusive));
    }

    #[test]
    fn elusive_enemy_cloud_griffons() {
        let e = get_enemy(ENEMY_CLOUD_GRIFFONS).unwrap();
        assert_eq!(e.armor, 4);
        assert_eq!(e.armor_elusive, Some(8));
        assert!(e.abilities.contains(&EnemyAbilityType::Elusive));
    }

    #[test]
    fn dragon_summoner_has_summon_attacks() {
        let e = get_enemy(ENEMY_DRAGON_SUMMONER).unwrap();
        let attacks = e.attacks.unwrap();
        assert_eq!(attacks.len(), 2);
        assert_eq!(attacks[0].ability, Some(EnemyAbilityType::Summon));
        assert_eq!(attacks[1].ability, Some(EnemyAbilityType::Summon));
    }

    #[test]
    fn defend_enemy_corrupted_priests() {
        let e = get_enemy(ENEMY_CORRUPTED_PRIESTS).unwrap();
        assert_eq!(e.defend, Some(1));
        assert_eq!(e.attack_element, Element::ColdFire);
    }

    #[test]
    fn attack_count_single() {
        let e = get_enemy(ENEMY_DIGGERS).unwrap();
        assert_eq!(attack_count(e), 1);
    }

    #[test]
    fn attack_count_multi() {
        let e = get_enemy(ENEMY_HYDRA).unwrap();
        assert_eq!(attack_count(e), 3);
    }

    #[test]
    fn strongest_enemy_grim_legionnaries() {
        let e = get_enemy(ENEMY_GRIM_LEGIONNARIES).unwrap();
        assert_eq!(e.attack, 11);
        assert_eq!(e.armor, 10);
        assert_eq!(e.fame, 8);
    }

    #[test]
    fn exported_enemy_id_constants_resolve_and_match_wire_strings() {
        let cases: &[(&str, &str, EnemyColor)] = &[
            // Green (20)
            (ENEMY_DIGGERS, "diggers", EnemyColor::Green),
            (ENEMY_PROWLERS, "prowlers", EnemyColor::Green),
            (ENEMY_CURSED_HAGS, "cursed_hags", EnemyColor::Green),
            (ENEMY_WOLF_RIDERS, "wolf_riders", EnemyColor::Green),
            (ENEMY_IRONCLADS, "ironclads", EnemyColor::Green),
            (ENEMY_ORC_SUMMONERS, "orc_summoners", EnemyColor::Green),
            (ENEMY_CENTAUR_OUTRIDERS, "centaur_outriders", EnemyColor::Green),
            (ENEMY_ORC_SKIRMISHERS, "orc_skirmishers", EnemyColor::Green),
            (ENEMY_ORC_WAR_BEASTS, "orc_war_beasts", EnemyColor::Green),
            (ENEMY_ORC_STONETHROWERS, "orc_stonethrowers", EnemyColor::Green),
            (ENEMY_ORC_TRACKER, "orc_tracker", EnemyColor::Green),
            (ENEMY_SKELETAL_WARRIORS, "skeletal_warriors", EnemyColor::Green),
            (ENEMY_SHROUDED_NECROMANCERS, "shrouded_necromancers", EnemyColor::Green),
            (ENEMY_CORRUPTED_PRIESTS, "corrupted_priests", EnemyColor::Green),
            (ENEMY_GIBBERING_GHOULS, "gibbering_ghouls", EnemyColor::Green),
            (ENEMY_ELEMENTAL_PRIESTS, "elemental_priests", EnemyColor::Green),
            (ENEMY_ELVEN_PROTECTORS, "elven_protectors", EnemyColor::Green),
            (ENEMY_CLOUD_GRIFFONS, "cloud_griffons", EnemyColor::Green),
            (ENEMY_CRYSTAL_SPRITES, "crystal_sprites", EnemyColor::Green),
            (ENEMY_ZOMBIE_HORDE, "zombie_horde", EnemyColor::Green),
            // Gray (7)
            (ENEMY_CROSSBOWMEN, "crossbowmen", EnemyColor::Gray),
            (ENEMY_GUARDSMEN, "guardsmen", EnemyColor::Gray),
            (ENEMY_SWORDSMEN, "swordsmen", EnemyColor::Gray),
            (ENEMY_GOLEMS, "golems", EnemyColor::Gray),
            (ENEMY_HEROES, "heroes", EnemyColor::Gray),
            (ENEMY_THUGS_GRAY, "thugs_gray", EnemyColor::Gray),
            (ENEMY_SHOCKTROOPS_GRAY, "shocktroops_gray", EnemyColor::Gray),
            // Brown (16)
            (ENEMY_AIR_ELEMENTAL, "air_elemental", EnemyColor::Brown),
            (ENEMY_MINOTAUR, "minotaur", EnemyColor::Brown),
            (ENEMY_GARGOYLE, "gargoyle", EnemyColor::Brown),
            (ENEMY_MEDUSA, "medusa", EnemyColor::Brown),
            (ENEMY_CRYPT_WORM, "crypt_worm", EnemyColor::Brown),
            (ENEMY_WEREWOLF, "werewolf", EnemyColor::Brown),
            (ENEMY_SHADOW, "shadow", EnemyColor::Brown),
            (ENEMY_FIRE_ELEMENTAL, "fire_elemental", EnemyColor::Brown),
            (ENEMY_EARTH_ELEMENTAL, "earth_elemental", EnemyColor::Brown),
            (ENEMY_MUMMY, "mummy", EnemyColor::Brown),
            (ENEMY_HYDRA, "hydra", EnemyColor::Brown),
            (ENEMY_MANTICORE, "manticore", EnemyColor::Brown),
            (ENEMY_WATER_ELEMENTAL, "water_elemental", EnemyColor::Brown),
            (ENEMY_VAMPIRE, "vampire", EnemyColor::Brown),
            (ENEMY_BLOOD_DEMON, "blood_demon", EnemyColor::Brown),
            (ENEMY_PAIN_WRAITH, "pain_wraith", EnemyColor::Brown),
            // Violet (8)
            (ENEMY_MONKS, "monks", EnemyColor::Violet),
            (ENEMY_ILLUSIONISTS, "illusionists", EnemyColor::Violet),
            (ENEMY_ICE_MAGES, "ice_mages", EnemyColor::Violet),
            (ENEMY_FIRE_MAGES, "fire_mages", EnemyColor::Violet),
            (ENEMY_ICE_GOLEMS, "ice_golems", EnemyColor::Violet),
            (ENEMY_FIRE_GOLEMS, "fire_golems", EnemyColor::Violet),
            (ENEMY_SORCERERS, "sorcerers", EnemyColor::Violet),
            (ENEMY_MAGIC_FAMILIARS, "magic_familiars", EnemyColor::Violet),
            // White (10)
            (ENEMY_THUGS, "thugs", EnemyColor::White),
            (ENEMY_SHOCKTROOPS, "shocktroops", EnemyColor::White),
            (ENEMY_FREEZERS, "freezers", EnemyColor::White),
            (ENEMY_GUNNERS, "gunners", EnemyColor::White),
            (ENEMY_FIRE_CATAPULT, "fire_catapult", EnemyColor::White),
            (ENEMY_ICE_CATAPULT, "ice_catapult", EnemyColor::White),
            (ENEMY_ALTEM_GUARDSMEN, "altem_guardsmen", EnemyColor::White),
            (ENEMY_ALTEM_MAGES, "altem_mages", EnemyColor::White),
            (ENEMY_DELPHANA_MASTERS, "delphana_masters", EnemyColor::White),
            (ENEMY_GRIM_LEGIONNARIES, "grim_legionnaries", EnemyColor::White),
            // Red (11)
            (ENEMY_SWAMP_DRAGON, "swamp_dragon", EnemyColor::Red),
            (ENEMY_FIRE_DRAGON, "fire_dragon", EnemyColor::Red),
            (ENEMY_ICE_DRAGON, "ice_dragon", EnemyColor::Red),
            (ENEMY_HIGH_DRAGON, "high_dragon", EnemyColor::Red),
            (ENEMY_DEATH_DRAGON, "death_dragon", EnemyColor::Red),
            (ENEMY_LAVA_DRAGON, "lava_dragon", EnemyColor::Red),
            (ENEMY_SAVAGE_DRAGON, "savage_dragon", EnemyColor::Red),
            (ENEMY_DRAGON_SUMMONER, "dragon_summoner", EnemyColor::Red),
            (ENEMY_LIGHTNING_DRAGON, "lightning_dragon", EnemyColor::Red),
            (ENEMY_VAMPIRE_DRAGON, "vampire_dragon", EnemyColor::Red),
            (ENEMY_STORM_DRAGON, "storm_dragon", EnemyColor::Red),
        ];
        let all_ids: Vec<&str> = [
            EnemyColor::Green,
            EnemyColor::Gray,
            EnemyColor::Brown,
            EnemyColor::Violet,
            EnemyColor::White,
            EnemyColor::Red,
        ]
        .into_iter()
        .flat_map(|color| all_enemy_ids_for_color(color).iter().copied())
        .collect();
        assert_eq!(cases.len(), 72);
        assert_eq!(
            all_ids.len(),
            cases.len(),
            "pinned wire-string table must cover every exported enemy"
        );
        for (idx, &(constant, expected_wire, expected_color)) in cases.iter().enumerate() {
            assert_eq!(constant, expected_wire);
            assert_eq!(
                all_ids[idx], expected_wire,
                "canonical enemy slice order drifted at index {idx}"
            );
            let def = get_enemy(constant)
                .unwrap_or_else(|| panic!("exported enemy constant '{constant}' did not resolve"));
            assert_eq!(def.id, expected_wire);
            assert_eq!(def.color, expected_color);
        }
    }

    #[test]
    fn shades_of_tezla_faction_tagging_counts_and_ids() {
        let elementalist_expected = [
            ENEMY_CENTAUR_OUTRIDERS,
            ENEMY_ELVEN_PROTECTORS,
            ENEMY_CLOUD_GRIFFONS,
            ENEMY_CRYSTAL_SPRITES,
            ENEMY_ELEMENTAL_PRIESTS,
            ENEMY_AIR_ELEMENTAL,
            ENEMY_FIRE_ELEMENTAL,
            ENEMY_EARTH_ELEMENTAL,
            ENEMY_WATER_ELEMENTAL,
            ENEMY_SAVAGE_DRAGON,
            ENEMY_LIGHTNING_DRAGON,
            ENEMY_STORM_DRAGON,
        ];
        let dark_crusaders_expected = [
            ENEMY_SKELETAL_WARRIORS,
            ENEMY_SHROUDED_NECROMANCERS,
            ENEMY_CORRUPTED_PRIESTS,
            ENEMY_GIBBERING_GHOULS,
            ENEMY_ZOMBIE_HORDE,
            ENEMY_VAMPIRE,
            ENEMY_BLOOD_DEMON,
            ENEMY_PAIN_WRAITH,
            ENEMY_DEATH_DRAGON,
            ENEMY_VAMPIRE_DRAGON,
        ];

        for &id in &elementalist_expected {
            assert_eq!(
                get_enemy(id).unwrap().faction,
                Some(Faction::Elementalist),
                "{id} should be Elementalist"
            );
        }
        for &id in &dark_crusaders_expected {
            assert_eq!(
                get_enemy(id).unwrap().faction,
                Some(Faction::DarkCrusaders),
                "{id} should be DarkCrusaders"
            );
        }

        let mut elem_count = 0usize;
        let mut dc_count = 0usize;
        let mut none_count = 0usize;
        for color in [
            EnemyColor::Green,
            EnemyColor::Gray,
            EnemyColor::Brown,
            EnemyColor::Violet,
            EnemyColor::White,
            EnemyColor::Red,
        ] {
            for &id in all_enemy_ids_for_color(color) {
                match get_enemy(id).unwrap().faction {
                    Some(Faction::Elementalist) => elem_count += 1,
                    Some(Faction::DarkCrusaders) => dc_count += 1,
                    None => none_count += 1,
                }
            }
        }
        assert_eq!(elem_count, 12);
        assert_eq!(dc_count, 10);
        assert_eq!(none_count, 50);
    }

    #[test]
    fn enemy_ids_for_color_and_faction_partitions_every_color() {
        assert_eq!(enemy_ids_for_color_and_faction(EnemyColor::Green, Some(Faction::Elementalist)).len(), 5);
        assert_eq!(enemy_ids_for_color_and_faction(EnemyColor::Brown, Some(Faction::Elementalist)).len(), 4);
        assert_eq!(enemy_ids_for_color_and_faction(EnemyColor::Red, Some(Faction::Elementalist)).len(), 3);
        assert_eq!(enemy_ids_for_color_and_faction(EnemyColor::Green, Some(Faction::DarkCrusaders)).len(), 5);
        assert_eq!(enemy_ids_for_color_and_faction(EnemyColor::Brown, Some(Faction::DarkCrusaders)).len(), 3);
        assert_eq!(enemy_ids_for_color_and_faction(EnemyColor::Red, Some(Faction::DarkCrusaders)).len(), 2);

        for color in [
            EnemyColor::Green,
            EnemyColor::Gray,
            EnemyColor::Brown,
            EnemyColor::Violet,
            EnemyColor::White,
            EnemyColor::Red,
        ] {
            let elem = enemy_ids_for_color_and_faction(color, Some(Faction::Elementalist));
            let dc = enemy_ids_for_color_and_faction(color, Some(Faction::DarkCrusaders));
            let none = enemy_ids_for_color_and_faction(color, None);
            assert_eq!(
                elem.len() + dc.len() + none.len(),
                all_enemy_ids_for_color(color).len()
            );
            if matches!(color, EnemyColor::Gray | EnemyColor::Violet | EnemyColor::White) {
                assert!(elem.is_empty());
                assert!(dc.is_empty());
            }
        }
    }

    #[test]
    fn all_enemy_ids_covers_unique_resolvable_enemies() {
        let ids = all_enemy_ids();
        assert_eq!(ids.len(), 72);
        let unique: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate ID in all_enemy_ids()");
        for id in ids {
            assert!(get_enemy(id).is_some(), "all_enemy_ids() entry '{id}' failed get_enemy()");
        }
    }
}
