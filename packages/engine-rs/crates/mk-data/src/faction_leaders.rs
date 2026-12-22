//! Shades of Tezla leader dials. The outer rim is read at scenario setup,
//! while the combat profile is read at the level where combat started.

use crate::enemies::{EnemyAttack, EnemyDefinition};
use mk_types::enums::{Element, EnemyAbilityType, EnemyColor, Faction, ResistanceElement};

pub const ENEMY_ELEMENTALIST_LEADER: &str = "elementalist_leader";
pub const ENEMY_DARK_CRUSADER_LEADER: &str = "dark_crusader_leader";
pub const ALL_FACTION_LEADER_IDS: &[&str] =
    &[ENEMY_ELEMENTALIST_LEADER, ENEMY_DARK_CRUSADER_LEADER];
pub use mk_types::state::MAX_FACTION_LEADER_LEVEL as MAX_LEVEL;
pub const FAME_PER_LEVEL: u32 = 3;

#[derive(Debug)]
pub struct AccompanyingEnemies {
    pub green: u8,
    pub brown: u8,
    pub red: u8,
}

#[derive(Debug)]
pub struct FactionLeaderLevelStats {
    pub level: u8,
    /// Fame here is per level reduced. Settlement is separate from token defeats.
    pub enemy_def: EnemyDefinition,
    /// Printed sequence including single attacks, before the combat scalar conversion.
    pub attacks: &'static [EnemyAttack],
    /// Each color replaces one printed attack with a faction draw at Block.
    pub summons: &'static [EnemyColor],
    pub accompanying: AccompanyingEnemies,
}

#[derive(Debug)]
pub struct FactionLeaderDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub faction: Faction,
    pub levels: [FactionLeaderLevelStats; MAX_LEVEL as usize],
}

// Store a single attack in the scalar fields, as in the token catalog. An
// empty attack slice means the leader only summons, with no personal attack.
macro_rules! leader {
    ($id:ident, $name:literal, $faction:ident; $(
        $level:literal, $armor:literal $(/ $elusive:literal)?,
        [$($element:ident $damage:literal),*], [$($resist:ident),*], [$($ability:ident),*],
        [$($summon:ident),*], [$green:literal, $brown:literal, $red:literal];
    )+) => {
        FactionLeaderDefinition {
            id: $id,
            name: $name,
            faction: Faction::$faction,
            levels: [$({
                let printed: &'static [EnemyAttack] = &[$(EnemyAttack {
                    damage: $damage,
                    element: Element::$element,
                    ability: None,
                }),*];
                let (attack, attack_element, attacks) = match printed {
                    [one] => (one.damage, one.element, None),
                    _ => (0, Element::Physical, Some(printed)),
                };
                FactionLeaderLevelStats {
                    level: $level,
                    enemy_def: EnemyDefinition {
                        id: $id,
                        name: $name,
                        faction: Some(Faction::$faction),
                        // Like Volkare, leaders have no physical pile or copies.
                        color: EnemyColor::Red,
                        copies: 0,
                        armor: $armor,
                        armor_elusive: [$($elusive)?].first().copied(),
                        attack,
                        attack_element,
                        attacks,
                        fame: FAME_PER_LEVEL,
                        resistances: &[$(ResistanceElement::$resist),*],
                        abilities: &[EnemyAbilityType::ArcaneImmunity, $(EnemyAbilityType::$ability),*],
                        reputation_penalty: None,
                        reputation_bonus: None,
                        defend: None,
                    },
                    attacks: printed,
                    summons: &[$(EnemyColor::$summon),*],
                    accompanying: AccompanyingEnemies { green: $green, brown: $brown, red: $red },
                }
            }),+],
        }
    };
}

// Dial transcription in #529. Columns are level, armor/elusive armor, attacks,
// resistances, extra abilities, summons, and outer rim (green, brown, red).
pub static ELEMENTALIST_LEADER: FactionLeaderDefinition = leader! {
    ENEMY_ELEMENTALIST_LEADER, "Elementalist", Elementalist;
     1, 3/6, [Ice 2, Fire 2, ColdFire 2], [Fire], [Elusive], [], [2, 0, 0];
     2, 5,   [Ice 4], [Ice], [Paralyze], [], [1, 1, 0];
     3, 4,   [ColdFire 4], [Fire, Ice], [Brutal], [], [2, 1, 0];
     4, 4,   [Fire 4, Fire 4], [Fire], [], [], [2, 0, 1];
     5, 3/6, [Ice 3, Fire 3, ColdFire 3], [], [Elusive], [], [1, 1, 1];
     6, 4,   [Fire 5, Fire 5], [Fire], [], [], [2, 1, 1];
     7, 4,   [ColdFire 6], [Fire, Ice], [Brutal], [], [3, 1, 1];
     8, 5,   [Ice 7], [Ice], [Paralyze], [], [2, 2, 1];
     9, 3/6, [Ice 4, Fire 4, ColdFire 4], [], [Elusive, Swift], [], [2, 1, 2];
    10, 5,   [Ice 8], [Ice], [Paralyze], [], [3, 1, 2];
    11, 4,   [ColdFire 8], [Fire, Ice], [Brutal], [], [2, 2, 2];
    12, 4,   [Fire 8, Fire 8], [Fire], [], [], [3, 2, 2];
};

pub static DARK_CRUSADER_LEADER: FactionLeaderDefinition = leader! {
    ENEMY_DARK_CRUSADER_LEADER, "Dark Crusader", DarkCrusaders;
     1, 5, [Physical 5], [Physical], [Brutal, Vampiric], [], [0, 1, 0];
     2, 4, [Physical 6], [Physical], [Vampiric], [], [0, 0, 1];
     3, 3, [Physical 8], [Physical], [Vampiric], [], [1, 0, 1];
     4, 4, [], [], [], [Green, Green], [0, 1, 1];
     5, 4, [Physical 6], [], [Poison], [], [1, 1, 1];
     6, 4, [Physical 6], [], [Assassination, Paralyze], [], [2, 1, 1];
     7, 4, [], [], [], [Brown, Brown], [1, 2, 1];
     8, 4, [Physical 8], [], [Poison], [], [1, 1, 2];
     9, 4, [Physical 8], [], [Assassination, Paralyze], [], [2, 1, 2];
    10, 4, [], [], [], [Red, Red], [1, 2, 2];
    11, 4, [Physical 10], [], [Poison], [], [2, 2, 2];
    12, 4, [Physical 10], [], [Assassination, Paralyze], [], [3, 2, 2];
};

pub const fn get_faction_leader_by_faction(faction: Faction) -> &'static FactionLeaderDefinition {
    match faction {
        Faction::Elementalist => &ELEMENTALIST_LEADER,
        Faction::DarkCrusaders => &DARK_CRUSADER_LEADER,
    }
}

pub const fn leader_id_for_faction(faction: Faction) -> &'static str {
    get_faction_leader_by_faction(faction).id
}

pub fn get_faction_leader(id: &str) -> Option<&'static FactionLeaderDefinition> {
    match id {
        ENEMY_ELEMENTALIST_LEADER => Some(&ELEMENTALIST_LEADER),
        ENEMY_DARK_CRUSADER_LEADER => Some(&DARK_CRUSADER_LEADER),
        _ => None,
    }
}

pub fn get_faction_leader_level_stats(
    id: &str,
    level: u8,
) -> Option<&'static FactionLeaderLevelStats> {
    get_faction_leader(id)?
        .levels
        .get(usize::from(level.checked_sub(1)?))
}

pub fn get_faction_leader_enemy_def(id: &str, level: u8) -> Option<&'static EnemyDefinition> {
    Some(&get_faction_leader_level_stats(id, level)?.enemy_def)
}
