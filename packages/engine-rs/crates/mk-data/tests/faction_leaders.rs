use std::collections::BTreeMap;

use mk_data::{
    enemies::{get_enemy, ENEMY_DIGGERS},
    faction_leaders::*,
};
use mk_types::enums::{Element, EnemyAbilityType, EnemyColor, Faction, ResistanceElement};
use serde::Deserialize;

// Column order of the separately transcribed dial fixture from #529.
#[derive(Deserialize)]
struct DialRow {
    level: u8,
    armor: u32,
    elusive: Option<u32>,
    attacks: Vec<(Element, u32)>,
    resistances: Vec<ResistanceElement>,
    abilities: Vec<EnemyAbilityType>,
    summons: Vec<EnemyColor>,
    rim: [u8; 3],
}

#[test]
fn all_profiles_match_printed_dials() {
    let dials: BTreeMap<Faction, [DialRow; 12]> =
        serde_json::from_str(include_str!("fixtures/faction_leaders.json")).unwrap();
    assert_eq!(MAX_LEVEL, 12);
    for (faction, id, name) in [
        (
            Faction::Elementalist,
            ENEMY_ELEMENTALIST_LEADER,
            "Elementalist",
        ),
        (
            Faction::DarkCrusaders,
            ENEMY_DARK_CRUSADER_LEADER,
            "Dark Crusader",
        ),
    ] {
        let leader = get_faction_leader(id).unwrap();
        assert_eq!(leader_id_for_faction(faction), id);
        assert_eq!(leader.faction, faction);
        assert_eq!(leader.name, name);
        assert!(get_enemy(id).is_none());

        for (level, row) in (1..=12).zip(&dials[&faction]) {
            let profile = get_faction_leader_level_stats(id, level).unwrap();
            let def = &profile.enemy_def;
            assert_eq!(row.level, level);
            assert_eq!(profile.level, level);
            assert_eq!(def.id, id);
            assert_eq!(def.faction, Some(faction));
            assert_eq!(def.name, name);
            assert_eq!(def.copies, 0);
            assert_eq!(def.fame, 3);
            assert_eq!(def.armor, row.armor);
            assert_eq!(def.armor_elusive, row.elusive);
            assert_eq!(def.resistances, row.resistances);
            assert_eq!(def.abilities, row.abilities);
            assert_eq!(def.defend, None);
            assert_eq!(def.reputation_penalty, None);
            assert_eq!(def.reputation_bonus, None);

            assert_eq!(profile.attacks.len(), row.attacks.len());
            for (attack, expected) in profile.attacks.iter().zip(&row.attacks) {
                assert_eq!((attack.element, attack.damage), *expected);
            }
            if let [(element, damage)] = row.attacks.as_slice() {
                assert!(def.attacks.is_none());
                assert_eq!((def.attack_element, def.attack), (*element, *damage));
            } else {
                assert_eq!(def.attack, 0);
                let attacks = def.attacks.unwrap();
                assert_eq!(attacks.len(), row.attacks.len());
                for (attack, expected) in attacks.iter().zip(&row.attacks) {
                    assert_eq!((attack.element, attack.damage), *expected);
                    assert_eq!(attack.ability, None);
                }
            }
            assert_eq!(profile.summons, row.summons);
            let rim = &profile.accompanying;
            assert_eq!(
                [rim.green, rim.brown, rim.red],
                row.rim,
                "{id} level {level}"
            );
        }
    }
}

#[test]
fn lookup_rejects_non_leaders_and_invalid_levels() {
    assert!(get_faction_leader_enemy_def(ENEMY_DIGGERS, 1).is_none());
    for id in ALL_FACTION_LEADER_IDS {
        for invalid in [0, 13, u8::MAX] {
            assert!(get_faction_leader_level_stats(id, invalid).is_none());
        }
    }
}
