//! Site property definitions.
//!
//! Pure functions returning static site data — fortification, inhabitance,
//! adventure site status, enemy draws, and healing costs.

use mk_types::enums::{EnemyColor, MazePath, OverlayTileType, SiteType};
use mk_types::pending::SiteReward;

// =============================================================================
// Overlay tile IDs & properties (Shades of Tezla)
// =============================================================================

pub const OVERLAY_HIDDEN_VALLEY: &str = "hidden_valley";
pub const OVERLAY_NECROPOLIS: &str = "necropolis";
pub const OVERLAY_GRAVEYARD: &str = "graveyard";

/// Movement cost rule for a single-hex location overlay tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMoveCost {
    /// Replaces the covered hex's printed terrain cost regardless of day/night.
    Fixed(u32),
    /// Uses the covered hex's printed terrain cost and terrain modifiers.
    InheritTerrain,
}

/// Static properties for a single-hex location overlay tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayProperties {
    pub site_type: SiteType,
    pub move_cost: OverlayMoveCost,
}

/// Get the static properties for a location overlay tile type.
pub const fn get_overlay_properties(overlay_type: OverlayTileType) -> OverlayProperties {
    match overlay_type {
        OverlayTileType::HiddenValley => OverlayProperties {
            site_type: SiteType::HiddenValley,
            move_cost: OverlayMoveCost::Fixed(2),
        },
        OverlayTileType::Necropolis => OverlayProperties {
            site_type: SiteType::Necropolis,
            move_cost: OverlayMoveCost::Fixed(2),
        },
        OverlayTileType::Graveyard => OverlayProperties {
            site_type: SiteType::Graveyard,
            move_cost: OverlayMoveCost::InheritTerrain,
        },
    }
}

/// Return the effective `SiteType` represented by an overlay tile.
pub const fn overlay_site_type(overlay_type: OverlayTileType) -> SiteType {
    get_overlay_properties(overlay_type).site_type
}

/// Return the movement cost rule for an overlay tile.
pub const fn overlay_move_cost(overlay_type: OverlayTileType) -> OverlayMoveCost {
    get_overlay_properties(overlay_type).move_cost
}

// =============================================================================
// Commerce costs
// =============================================================================

/// Influence cost to buy a spell at a conquered Mage Tower.
pub const SPELL_PURCHASE_COST: u32 = 7;

/// Influence cost to learn an advanced action at a Monastery.
pub const MONASTERY_AA_PURCHASE_COST: u32 = 6;

/// Reputation penalty for burning a monastery.
pub const BURN_MONASTERY_REP_PENALTY: i32 = 3;

/// Lowest space on the Reputation track (the `X` space, which blocks site interaction).
pub const MIN_REPUTATION: i8 = -7;

/// Highest space on the Reputation track.
pub const MAX_REPUTATION: i8 = 7;

/// Reputation space that blocks inhabited-site and conquered-camp interaction.
pub const X_SPACE_REPUTATION: i8 = MIN_REPUTATION;

/// Reputation influence bonus table (asymmetric, per rulebook).
///
/// | Rep | Bonus |
/// |-----|-------|
/// | -7  | -5 (X)|
/// | -6  | -5    |
/// | -5  | -3    |
/// | -4  | -2    |
/// | -3  | -1    |
/// | -2  | -1    |
/// | -1  |  0    |
/// |  0  |  0    |
/// |  1  |  0    |
/// |  2  | +1    |
/// |  3  | +1    |
/// |  4  | +2    |
/// |  5  | +2    |
/// |  6  | +3    |
/// |  7  | +5    |
pub fn reputation_influence_bonus(reputation: i8) -> i32 {
    match reputation.clamp(MIN_REPUTATION, MAX_REPUTATION) {
        -7 => -5, // X space (blocked before reaching commerce)
        -6 => -5,
        -5 => -3,
        -4 => -2,
        -3 => -1,
        -2 => -1,
        -1..=1 => 0,
        2 => 1,
        3 => 1,
        4 => 2,
        5 => 2,
        6 => 3,
        7 => 5,
        _ => unreachable!(),
    }
}

/// Influence cost to buy an artifact at a conquered red city.
pub const CITY_ARTIFACT_PURCHASE_COST: u32 = 12;

/// Influence cost to buy an AA from the main offer at a conquered green city.
pub const CITY_AA_PURCHASE_COST: u32 = 6;

/// Influence cost to add an elite unit from the deck to the offer (white city).
pub const CITY_ELITE_UNIT_COST: u32 = 2;

/// Influence cost to add a regular (silver) unit from the deck to the offer
/// at or adjacent to a conquered Volkare's Camp (#499).
pub const VOLKARE_CAMP_REGULAR_UNIT_COST: u32 = 1;

/// Base movement cost to enter Volkare's Camp Day or Night (#499).
pub const VOLKARE_CAMP_MOVE_COST: u32 = 2;

// =============================================================================
// Conquest rewards
// =============================================================================

/// Get the reward for conquering a site, or None for sites that don't give rewards.
pub fn conquest_reward(site_type: SiteType) -> Option<SiteReward> {
    match site_type {
        SiteType::MageTower => Some(SiteReward::Spell { count: 1 }),
        SiteType::Tomb => Some(SiteReward::Compound {
            rewards: vec![
                SiteReward::Spell { count: 1 },
                SiteReward::Artifact { count: 1 },
            ],
        }),
        SiteType::MonsterDen => Some(SiteReward::CrystalRoll { count: 2 }),
        SiteType::SpawningGrounds => Some(SiteReward::Compound {
            rewards: vec![
                SiteReward::Artifact { count: 1 },
                SiteReward::CrystalRoll { count: 3 },
            ],
        }),
        SiteType::Dungeon => Some(SiteReward::DungeonRoll),
        _ => None,
    }
}

/// Get the path-specific reward for conquering a Maze or Labyrinth path.
///
/// - Maze: Short → 2 chosen crystals, Medium → 1 Spell, Long → 1 Artifact.
/// - Labyrinth: same base reward plus 1 Advanced Action on all three paths.
pub fn maze_labyrinth_reward(site_type: SiteType, path: MazePath) -> Option<SiteReward> {
    let base = match path {
        MazePath::Short => SiteReward::CrystalChoice { count: 2 },
        MazePath::Medium => SiteReward::Spell { count: 1 },
        MazePath::Long => SiteReward::Artifact { count: 1 },
    };
    match site_type {
        SiteType::Maze => Some(base),
        SiteType::Labyrinth => Some(SiteReward::Compound {
            rewards: vec![base, SiteReward::AdvancedAction { count: 1 }],
        }),
        _ => None,
    }
}

// =============================================================================
// Site properties
// =============================================================================

/// Static properties of a site type.
pub struct SiteProperties {
    pub fortified: bool,
    pub inhabited: bool,
    pub adventure_site: bool,
}

/// Get the static properties for a site type.
pub fn get_site_properties(site_type: SiteType) -> SiteProperties {
    match site_type {
        SiteType::Keep => SiteProperties {
            fortified: true,
            inhabited: true,
            adventure_site: false,
        },
        SiteType::MageTower => SiteProperties {
            fortified: true,
            inhabited: true,
            adventure_site: false,
        },
        SiteType::City => SiteProperties {
            fortified: true,
            inhabited: true,
            adventure_site: false,
        },
        SiteType::Village => SiteProperties {
            fortified: false,
            inhabited: true,
            adventure_site: false,
        },
        SiteType::Monastery => SiteProperties {
            fortified: false,
            inhabited: true,
            adventure_site: false,
        },
        SiteType::RefugeeCamp => SiteProperties {
            fortified: false,
            inhabited: true,
            adventure_site: false,
        },
        SiteType::Dungeon => SiteProperties {
            fortified: false,
            inhabited: false,
            adventure_site: true,
        },
        SiteType::Tomb => SiteProperties {
            fortified: false,
            inhabited: false,
            adventure_site: true,
        },
        SiteType::MonsterDen => SiteProperties {
            fortified: false,
            inhabited: false,
            adventure_site: true,
        },
        SiteType::SpawningGrounds => SiteProperties {
            fortified: false,
            inhabited: false,
            adventure_site: true,
        },
        SiteType::Maze | SiteType::Labyrinth => SiteProperties {
            fortified: false,
            inhabited: false,
            adventure_site: true,
        },
        SiteType::MagicalGlade | SiteType::Mine | SiteType::DeepMine | SiteType::Portal
        | SiteType::AncientRuins
        | SiteType::VolkaresCamp | SiteType::HiddenValley | SiteType::Necropolis
        | SiteType::Graveyard => SiteProperties {
            fortified: false,
            inhabited: false,
            adventure_site: false,
        },
    }
}

pub fn is_fortified(site_type: SiteType) -> bool {
    get_site_properties(site_type).fortified
}

pub fn is_adventure_site(site_type: SiteType) -> bool {
    get_site_properties(site_type).adventure_site
}

pub fn is_inhabited(site_type: SiteType) -> bool {
    get_site_properties(site_type).inhabited
}

/// Returns true for sites that behave as a Magical Glade (Magical Glade and Hidden Valley).
pub fn acts_as_magical_glade(site_type: SiteType) -> bool {
    matches!(site_type, SiteType::MagicalGlade | SiteType::HiddenValley)
}

pub const LIBERATION_REPUTATION_BONUS: i8 = 1;

pub fn is_dark_magic_site(site_type: SiteType) -> bool {
    matches!(site_type, SiteType::Graveyard | SiteType::Necropolis)
}

pub fn is_liberatable_site(site_type: SiteType) -> bool {
    acts_as_magical_glade(site_type) || is_dark_magic_site(site_type)
}

pub fn liberation_reward(site_type: SiteType) -> Option<SiteReward> {
    if acts_as_magical_glade(site_type) {
        Some(SiteReward::Artifact { count: 1 })
    } else if is_dark_magic_site(site_type) {
        Some(SiteReward::Spell { count: 1 })
    } else {
        None
    }
}

// =============================================================================
// Adventure site enemy draws
// =============================================================================

/// Enemy color and count drawn when entering an adventure site.
pub struct AdventureSiteEnemies {
    pub color: EnemyColor,
    pub count: u32,
}

/// Get the enemies drawn when entering an adventure site.
/// Returns `None` for non-adventure sites.
pub fn adventure_site_enemies(site_type: SiteType) -> Option<AdventureSiteEnemies> {
    match site_type {
        SiteType::Dungeon => Some(AdventureSiteEnemies {
            color: EnemyColor::Brown,
            count: 1,
        }),
        SiteType::Tomb => Some(AdventureSiteEnemies {
            color: EnemyColor::Red,
            count: 1,
        }),
        SiteType::MonsterDen => Some(AdventureSiteEnemies {
            color: EnemyColor::Brown,
            count: 1,
        }),
        SiteType::SpawningGrounds => Some(AdventureSiteEnemies {
            color: EnemyColor::Brown,
            count: 2,
        }),
        SiteType::Maze => Some(AdventureSiteEnemies {
            color: EnemyColor::Brown,
            count: 1,
        }),
        SiteType::Labyrinth => Some(AdventureSiteEnemies {
            color: EnemyColor::Red,
            count: 1,
        }),
        _ => None,
    }
}

// =============================================================================
// Healing costs
// =============================================================================

/// Influence cost per healing point at an inhabited site.
/// Returns `None` for sites that don't offer healing (only Village and Monastery do).
pub fn healing_cost(site_type: SiteType) -> Option<u32> {
    match site_type {
        SiteType::Village => Some(3),
        SiteType::Monastery => Some(2),
        _ => None,
    }
}

/// Whether this site type draws fresh enemies each entry (vs reusing hex enemies).
pub fn draws_fresh_enemies(site_type: SiteType) -> bool {
    matches!(
        site_type,
        SiteType::Dungeon | SiteType::Tomb | SiteType::Maze | SiteType::Labyrinth
    )
}

/// Whether defeated enemies on this site are replaced by newly drawn tokens when combat fails.
pub fn replaces_defeated_enemies_on_failure(site_type: SiteType) -> bool {
    matches!(site_type, SiteType::SpawningGrounds)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adventure_sites_identified() {
        assert!(is_adventure_site(SiteType::Dungeon));
        assert!(is_adventure_site(SiteType::Tomb));
        assert!(is_adventure_site(SiteType::MonsterDen));
        assert!(is_adventure_site(SiteType::SpawningGrounds));
        assert!(is_adventure_site(SiteType::Maze));
        assert!(is_adventure_site(SiteType::Labyrinth));
        assert!(!is_adventure_site(SiteType::Village));
        assert!(!is_adventure_site(SiteType::Keep));
        assert!(!is_adventure_site(SiteType::Mine));
    }

    #[test]
    fn fortified_sites_identified() {
        assert!(is_fortified(SiteType::Keep));
        assert!(is_fortified(SiteType::MageTower));
        assert!(is_fortified(SiteType::City));
        assert!(!is_fortified(SiteType::Village));
        assert!(!is_fortified(SiteType::Dungeon));
    }

    #[test]
    fn inhabited_sites_identified() {
        assert!(is_inhabited(SiteType::Village));
        assert!(is_inhabited(SiteType::Monastery));
        assert!(is_inhabited(SiteType::RefugeeCamp));
        assert!(is_inhabited(SiteType::Keep));
        assert!(is_inhabited(SiteType::MageTower));
        assert!(is_inhabited(SiteType::City));
        assert!(!is_inhabited(SiteType::Dungeon));
        assert!(!is_inhabited(SiteType::Mine));
    }

    #[test]
    fn adventure_site_enemy_configs() {
        let dungeon = adventure_site_enemies(SiteType::Dungeon).unwrap();
        assert_eq!(dungeon.color, EnemyColor::Brown);
        assert_eq!(dungeon.count, 1);

        let tomb = adventure_site_enemies(SiteType::Tomb).unwrap();
        assert_eq!(tomb.color, EnemyColor::Red);
        assert_eq!(tomb.count, 1);

        let sg = adventure_site_enemies(SiteType::SpawningGrounds).unwrap();
        assert_eq!(sg.color, EnemyColor::Brown);
        assert_eq!(sg.count, 2);

        let maze = adventure_site_enemies(SiteType::Maze).unwrap();
        assert_eq!(maze.color, EnemyColor::Brown);
        assert_eq!(maze.count, 1);

        let labyrinth = adventure_site_enemies(SiteType::Labyrinth).unwrap();
        assert_eq!(labyrinth.color, EnemyColor::Red);
        assert_eq!(labyrinth.count, 1);

        assert!(adventure_site_enemies(SiteType::Village).is_none());
    }

    #[test]
    fn healing_costs() {
        assert_eq!(healing_cost(SiteType::Village), Some(3));
        assert_eq!(healing_cost(SiteType::Monastery), Some(2));
        assert_eq!(healing_cost(SiteType::RefugeeCamp), None);
        assert_eq!(healing_cost(SiteType::Dungeon), None);
        assert_eq!(healing_cost(SiteType::Keep), None);
    }

    #[test]
    fn fresh_enemy_draws() {
        assert!(draws_fresh_enemies(SiteType::Dungeon));
        assert!(draws_fresh_enemies(SiteType::Tomb));
        assert!(draws_fresh_enemies(SiteType::Maze));
        assert!(draws_fresh_enemies(SiteType::Labyrinth));
        assert!(!draws_fresh_enemies(SiteType::MonsterDen));
        assert!(!draws_fresh_enemies(SiteType::SpawningGrounds));
    }

    #[test]
    fn maze_labyrinth_rewards_match_canonical_rules() {
        assert_eq!(
            maze_labyrinth_reward(SiteType::Maze, MazePath::Short),
            Some(SiteReward::CrystalChoice { count: 2 })
        );
        assert_eq!(
            maze_labyrinth_reward(SiteType::Maze, MazePath::Medium),
            Some(SiteReward::Spell { count: 1 })
        );
        assert_eq!(
            maze_labyrinth_reward(SiteType::Maze, MazePath::Long),
            Some(SiteReward::Artifact { count: 1 })
        );
        assert_eq!(
            maze_labyrinth_reward(SiteType::Labyrinth, MazePath::Short),
            Some(SiteReward::Compound {
                rewards: vec![
                    SiteReward::CrystalChoice { count: 2 },
                    SiteReward::AdvancedAction { count: 1 },
                ],
            })
        );
        assert_eq!(
            maze_labyrinth_reward(SiteType::Labyrinth, MazePath::Medium),
            Some(SiteReward::Compound {
                rewards: vec![
                    SiteReward::Spell { count: 1 },
                    SiteReward::AdvancedAction { count: 1 },
                ],
            })
        );
        assert_eq!(
            maze_labyrinth_reward(SiteType::Labyrinth, MazePath::Long),
            Some(SiteReward::Compound {
                rewards: vec![
                    SiteReward::Artifact { count: 1 },
                    SiteReward::AdvancedAction { count: 1 },
                ],
            })
        );
        assert!(maze_labyrinth_reward(SiteType::Dungeon, MazePath::Short).is_none());
        assert!(conquest_reward(SiteType::Maze).is_none());
        assert!(conquest_reward(SiteType::Labyrinth).is_none());
    }

    #[test]
    fn replacement_on_failure() {
        assert!(replaces_defeated_enemies_on_failure(SiteType::SpawningGrounds));
        assert!(!replaces_defeated_enemies_on_failure(SiteType::MonsterDen));
        assert!(!replaces_defeated_enemies_on_failure(SiteType::Dungeon));
        assert!(!replaces_defeated_enemies_on_failure(SiteType::Tomb));
        assert!(!replaces_defeated_enemies_on_failure(SiteType::AncientRuins));
    }

    #[test]
    fn conquest_rewards_per_site_type() {
        // MageTower → Spell(1)
        assert_eq!(
            conquest_reward(SiteType::MageTower),
            Some(SiteReward::Spell { count: 1 })
        );

        // Tomb → Compound(Spell(1), Artifact(1))
        match conquest_reward(SiteType::Tomb) {
            Some(SiteReward::Compound { rewards }) => {
                assert_eq!(rewards.len(), 2);
                assert_eq!(rewards[0], SiteReward::Spell { count: 1 });
                assert_eq!(rewards[1], SiteReward::Artifact { count: 1 });
            }
            other => panic!("Expected Compound for Tomb, got {:?}", other),
        }

        // MonsterDen → CrystalRoll(2)
        assert_eq!(
            conquest_reward(SiteType::MonsterDen),
            Some(SiteReward::CrystalRoll { count: 2 })
        );

        // SpawningGrounds → Compound(Artifact(1), CrystalRoll(3))
        match conquest_reward(SiteType::SpawningGrounds) {
            Some(SiteReward::Compound { rewards }) => {
                assert_eq!(rewards.len(), 2);
                assert_eq!(rewards[0], SiteReward::Artifact { count: 1 });
                assert_eq!(rewards[1], SiteReward::CrystalRoll { count: 3 });
            }
            other => panic!("Expected Compound for SpawningGrounds, got {:?}", other),
        }

        // Dungeon → DungeonRoll (die roll: gold/black→Spell, basic→Artifact)
        assert_eq!(
            conquest_reward(SiteType::Dungeon),
            Some(SiteReward::DungeonRoll)
        );

        // Sites that don't give conquest rewards
        assert!(conquest_reward(SiteType::Village).is_none());
        assert!(conquest_reward(SiteType::Keep).is_none());
        assert!(conquest_reward(SiteType::City).is_none());
        assert!(conquest_reward(SiteType::Monastery).is_none());
    }

    #[test]
    fn site_reward_serde_roundtrip() {
        use mk_types::pending::SiteReward;

        let rewards = vec![
            SiteReward::Spell { count: 1 },
            SiteReward::Artifact { count: 2 },
            SiteReward::CrystalRoll { count: 3 },
            SiteReward::CrystalChoice { count: 2 },
            SiteReward::AllBasicCrystals,
            SiteReward::Fame { amount: 5 },
            SiteReward::Unit,
            SiteReward::DungeonRoll,
            SiteReward::Compound {
                rewards: vec![
                    SiteReward::Spell { count: 1 },
                    SiteReward::AllBasicCrystals,
                ],
            },
        ];

        for reward in &rewards {
            let json = serde_json::to_string(reward).unwrap();
            let parsed: SiteReward = serde_json::from_str(&json).unwrap();
            assert_eq!(reward, &parsed);
        }
    }

    #[test]
    fn overlay_tile_properties_and_site_defaults() {
        let hv = get_overlay_properties(OverlayTileType::HiddenValley);
        assert_eq!(hv.site_type, SiteType::HiddenValley);
        assert_eq!(hv.move_cost, OverlayMoveCost::Fixed(2));
        assert_eq!(overlay_site_type(OverlayTileType::HiddenValley), SiteType::HiddenValley);
        assert_eq!(overlay_move_cost(OverlayTileType::HiddenValley), OverlayMoveCost::Fixed(2));

        let nec = get_overlay_properties(OverlayTileType::Necropolis);
        assert_eq!(nec.site_type, SiteType::Necropolis);
        assert_eq!(nec.move_cost, OverlayMoveCost::Fixed(2));
        assert_eq!(overlay_site_type(OverlayTileType::Necropolis), SiteType::Necropolis);
        assert_eq!(overlay_move_cost(OverlayTileType::Necropolis), OverlayMoveCost::Fixed(2));

        let gy = get_overlay_properties(OverlayTileType::Graveyard);
        assert_eq!(gy.site_type, SiteType::Graveyard);
        assert_eq!(gy.move_cost, OverlayMoveCost::InheritTerrain);
        assert_eq!(overlay_site_type(OverlayTileType::Graveyard), SiteType::Graveyard);
        assert_eq!(overlay_move_cost(OverlayTileType::Graveyard), OverlayMoveCost::InheritTerrain);

        for site_type in [
            SiteType::HiddenValley,
            SiteType::Necropolis,
            SiteType::Graveyard,
        ] {
            let props = get_site_properties(site_type);
            assert!(!props.fortified);
            assert!(!props.inhabited);
            assert!(!props.adventure_site);
        }

        assert_eq!(
            serde_json::to_string(&OverlayTileType::HiddenValley).unwrap(),
            format!("\"{OVERLAY_HIDDEN_VALLEY}\"")
        );
        assert_eq!(
            serde_json::to_string(&OverlayTileType::Necropolis).unwrap(),
            format!("\"{OVERLAY_NECROPOLIS}\"")
        );
        assert_eq!(
            serde_json::to_string(&OverlayTileType::Graveyard).unwrap(),
            format!("\"{OVERLAY_GRAVEYARD}\"")
        );
    }

    #[test]
    fn liberation_defaults_cover_only_glades_and_dark_magic_sites() {
        for site in [SiteType::MagicalGlade, SiteType::HiddenValley] {
            assert!(is_liberatable_site(site));
            assert_eq!(liberation_reward(site), Some(SiteReward::Artifact { count: 1 }));
        }
        for site in [SiteType::Graveyard, SiteType::Necropolis] {
            assert!(is_liberatable_site(site));
            assert_eq!(liberation_reward(site), Some(SiteReward::Spell { count: 1 }));
        }
        assert!(!is_liberatable_site(SiteType::Mine));
        assert_eq!(liberation_reward(SiteType::Mine), None);
    }

    #[test]
    fn acts_as_magical_glade_matches_glade_and_hidden_valley_only() {
        assert!(acts_as_magical_glade(SiteType::MagicalGlade));
        assert!(acts_as_magical_glade(SiteType::HiddenValley));

        for non_glade in [
            SiteType::Village,
            SiteType::Monastery,
            SiteType::Keep,
            SiteType::MageTower,
            SiteType::City,
            SiteType::AncientRuins,
            SiteType::Mine,
            SiteType::DeepMine,
            SiteType::Necropolis,
            SiteType::Graveyard,
        ] {
            assert!(
                !acts_as_magical_glade(non_glade),
                "expected {non_glade:?} not to act as a Magical Glade"
            );
        }
    }
}
