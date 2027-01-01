//! Modifier system types — skills, cards, and units can modify game rules
//! and values for various durations.

use serde::{Deserialize, Serialize};

use crate::enums::*;
use crate::hex::HexCoord;
use crate::ids::*;
use crate::state::ElementalValues;

// =============================================================================
// Duration
// =============================================================================

/// How long a modifier lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModifierDuration {
    Turn,
    Combat,
    Round,
    UntilNextTurn,
    Permanent,
}

// =============================================================================
// Scope
// =============================================================================

fn default_physical() -> Element {
    Element::Physical
}

fn default_ice() -> Element {
    Element::Ice
}

/// What a modifier applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModifierScope {
    #[serde(rename = "self")]
    SelfScope,
    OneEnemy {
        enemy_id: String,
    },
    AllEnemies,
    OneUnit {
        unit_index: u32,
    },
    AllUnits,
    OtherPlayers,
    AllPlayers,
}

// =============================================================================
// Source
// =============================================================================

/// What created a modifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModifierSource {
    Skill {
        skill_id: SkillId,
        player_id: PlayerId,
    },
    Card {
        card_id: CardId,
        player_id: PlayerId,
    },
    Unit {
        unit_index: u32,
        player_id: PlayerId,
    },
    Site {
        site_type: String,
    },
    Tactic {
        tactic_id: TacticId,
        player_id: PlayerId,
    },
    FactionToken {
        token_id: FactionTokenId,
        player_id: PlayerId,
    },
}

// =============================================================================
// Modifier Effect Variants
// =============================================================================

/// Combat value type for CombatValueModifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CombatValueType {
    Attack,
    Block,
    Ranged,
    Siege,
}

/// Enemy stat type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnemyStat {
    Armor,
    Attack,
}

/// Rule override identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleOverride {
    IgnoreFortification,
    IgnoreReputation,
    IgnoreRampagingProvoke,
    WoundsPlayableSideways,
    GoldAsBlack,
    BlackAsGold,
    BlackAsAnyColor,
    GoldAsAnyColor,
    TerrainDayNightSwap,
    SourceBlocked,
    ExtraSourceDie,
    MoveCardsInCombat,
    InfluenceCardsInCombat,
    ExtendedExplore,
    UnitsCannotAbsorbDamage,
    SpaceBendingAdjacency,
    TimeBendingActive,
    NoExploration,
    AllowGoldAtNight,
    AllowBlackAtDay,
    GarrisonRevealDistance2,
    CannotRecruit,
    IgnoreWallCost,
}

/// Shapeshift target type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeshiftTarget {
    Move,
    Attack,
    Block,
}

/// Leadership bonus type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeadershipBonusType {
    Block,
    Attack,
    RangedAttack,
}

/// Sideways value condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidewaysCondition {
    NoManaUsed,
    WithManaMatchingColor,
    NotInteracting,
}

/// Union of all modifier effects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModifierEffect {
    TerrainCost {
        terrain: TerrainOrAll,
        amount: i32,
        minimum: u32,
        replace_cost: Option<u32>,
        /// When set, applies only to this specific hex coordinate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        coordinate: Option<HexCoord>,
    },
    TerrainSafe {
        terrain: TerrainOrAll,
    },
    SidewaysValue {
        new_value: u32,
        for_wounds: bool,
        condition: Option<SidewaysCondition>,
        mana_color: Option<BasicManaColor>,
        /// Empty = all card types match. Non-empty = only listed types match.
        #[serde(default)]
        for_card_types: Vec<DeedCardType>,
        /// Internal per-activation group ID so paired modifiers from one skill
        /// activation are consumed together without touching other activations.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activation_group: Option<u32>,
    },
    MovementCardBonus {
        amount: i32,
        remaining: Option<u32>,
    },
    CombatValue {
        value_type: CombatValueType,
        element: Option<Element>,
        amount: i32,
    },
    EnemyStat {
        stat: EnemyStat,
        amount: i32,
        minimum: u32,
        attack_index: Option<u32>,
        per_resistance: bool,
        fortified_amount: Option<i32>,
        /// When set, enemies with this resistance are excluded from this modifier.
        #[serde(default)]
        exclude_resistance: Option<ResistanceElement>,
    },
    RuleOverride {
        rule: RuleOverride,
    },
    AbilityNullifier {
        ability: Option<EnemyAbilityType>,
        ignore_arcane_immunity: bool,
    },
    EnemySkipAttack,
    RemoveResistances,
    RemovePhysicalResistance,
    RemoveFireResistance,
    RemoveIceResistance,
    EndlessMana {
        colors: Vec<ManaColor>,
    },
    TerrainProhibition {
        prohibited_terrains: Vec<Terrain>,
    },
    GrantResistances {
        resistances: Vec<ResistanceElement>,
    },
    DoublePhysicalAttacks,
    ColdToughnessBlock {
        #[serde(default = "default_ice")]
        element: Element,
    },
    RecruitDiscount {
        discount: u32,
        reputation_change: i32,
    },
    MoveToAttackConversion {
        cost_per_point: u32,
        attack_type: CombatValueType,
    },
    InfluenceToBlockConversion {
        cost_per_point: u32,
        element: Option<Element>,
    },
    ScoutFameBonus {
        token_id: EnemyTokenId,
        fame: u32,
    },
    UnitAttackBonus {
        amount: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exclude_unit_instance_id: Option<UnitInstanceId>,
    },
    DiseaseArmor {
        set_to: u32,
    },
    CureActive,
    TransformAttacksColdFire,
    AddSiegeToAttacks,
    BurningShieldActive {
        mode: BurningShieldMode,
        block_value: u32,
        attack_value: u32,
    },
    RecruitmentBonus {
        reputation_per_recruit: i32,
        fame_per_recruit: u32,
    },
    InteractionBonus {
        fame: u32,
        reputation: i32,
    },
    /// Extra Turn-scoped borrowed Arythea Invocation use granted by Circlet of Proficiency (basic).
    BorrowedInvocationCharge,
    ManaClaimSustained {
        color: BasicManaColor,
        claimed_die_id: SourceDieId,
    },
    ManaCurse {
        color: BasicManaColor,
        claimed_die_id: SourceDieId,
        wounded_player_ids_this_turn: Vec<PlayerId>,
    },
    DefeatIfBlocked,
    UnitCombatBonus {
        attack_bonus: i32,
        block_bonus: i32,
    },
    LeadershipBonus {
        bonus_type: LeadershipBonusType,
        amount: i32,
    },
    UnitArmorBonus {
        amount: i32,
    },
    UnitBlockBonus {
        amount: i32,
    },
    BannerGloryFameTracking {
        unit_instance_ids_awarded: Vec<UnitInstanceId>,
    },
    PossessAttackRestriction {
        possessed_enemy_id: String,
        #[serde(default)]
        attack_amount: u32,
        #[serde(default = "default_physical")]
        element: Element,
        /// Per-element restricted attack totals (takes precedence over legacy
        /// `(attack_amount, element)` when `Some`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elements: Option<ElementalValues>,
        #[serde(default)]
        also_siege: bool,
    },
    PossessPendingAttack {
        possessed_enemy_id: String,
        #[serde(default)]
        attack_amount: u32,
        #[serde(default = "default_physical")]
        element: Element,
        /// Per-element deferred attack totals (takes precedence over legacy
        /// `(attack_amount, element)` when `Some`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elements: Option<ElementalValues>,
        #[serde(default)]
        mana_overload_bonus: u32,
    },
    AttackBlockCardBonus {
        attack_bonus: i32,
        block_bonus: i32,
        ranged_siege_attack_bonus: Option<i32>,
    },
    HeroDamageReduction {
        amount: i32,
        elements: Vec<Element>,
    },
    ExploreCostReduction {
        amount: i32,
    },
    GoldenGrailFameTracking {
        remaining_healing_points: u32,
    },
    GoldenGrailDrawOnHeal,
    LearningDiscount {
        cost: u32,
        destination: LearningDestination,
    },
    ShapeshiftActive {
        target_card_id: CardId,
        target_type: ShapeshiftTarget,
        choice_index: Option<u32>,
        combat_type: Option<CombatType>,
        element: Option<Element>,
    },
    GrantEnemyAbility {
        ability: EnemyAbilityType,
    },
    BowPhaseFameTracking {
        fame_per_enemy: u32,
    },
    FamePerEnemyDefeated {
        fame_per_enemy: u32,
        exclude_summoned: bool,
    },
    BowAttackTransformation,
    SoulHarvesterCrystalTracking {
        limit: u32,
        track_by_attack: bool,
    },
    ShieldBashArmorReduction,
    ConvertAttackElement {
        from_element: Element,
        to_element: Element,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attack_index: Option<usize>,
    },
    DodgeAndWeaveAttackBonus {
        amount: i32,
    },
    DuelingTarget {
        enemy_instance_id: String,
        attack_applied: bool,
        unit_involved: bool,
    },
    MountainLoreHandLimit {
        hills_bonus: u32,
        mountain_bonus: u32,
    },
    RushOfAdrenalineActive {
        mode: RushOfAdrenalineMode,
        remaining_draws: u32,
        thrown_first_wound: bool,
    },
    /// Fire Gem / Ice Shard: add an element to the next attack or block from a single Action card.
    SingleCardElement {
        element: Element,
    },
    /// Ghostly Elixir: convert the next melee attack from a single Action card into a Ranged attack.
    SingleCardRanged,
    /// Vial of Toxin: next single source of physical attack gains +3/+2/+1 (lost if no longer physical).
    PhysicalAttackSourceBonus {
        melee_bonus: u32,
        ranged_bonus: u32,
        siege_bonus: u32,
    },
    /// Cloak of Shielding: ignore the next single wound and its riders (bypasses ArcaneImmunity).
    IgnoreNextWound,
    /// Vampiric Chalice: discard up to min(enemies_defeated, 4) wounds from hand when combat ends.
    VampiricChalicePending,
    /// Krang Savage Harvesting: after each hex move this turn, may discard a non-wound
    /// card for a crystal of its color (or any basic color for an Artifact).
    /// `remaining: Some(1)` for Basic (once per turn), `None` for Powered (every space).
    SavageHarvesting {
        remaining: Option<u32>,
    },
}

/// Burning Shield mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BurningShieldMode {
    Attack,
    Destroy,
}

/// Learning discount destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LearningDestination {
    Hand,
    Discard,
}

/// Rush of Adrenaline mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RushOfAdrenalineMode {
    Basic,
    Powered,
}

/// Terrain or "all" sentinel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TerrainOrAll {
    Specific(Terrain),
    #[serde(rename = "all")]
    All,
}

impl ModifierEffect {
    /// Short human-readable description of this modifier effect, if one is defined.
    pub fn describe(&self) -> Option<String> {
        match self {
            ModifierEffect::LeadershipBonus { bonus_type, amount } => {
                let label = match bonus_type {
                    LeadershipBonusType::Block => "Block",
                    LeadershipBonusType::Attack => "Attack",
                    LeadershipBonusType::RangedAttack => "Ranged Attack",
                };
                Some(format!("Units {label} +{amount}"))
            }
            ModifierEffect::RuleOverride { rule } => {
                use RuleOverride as RO;
                Some(match rule {
                    RO::IgnoreReputation => "Ignore reputation".to_string(),
                    RO::IgnoreFortification => "Ignore fortification".to_string(),
                    RO::IgnoreRampagingProvoke => "Ignore provocation".to_string(),
                    RO::WoundsPlayableSideways => "Wounds playable sideways".to_string(),
                    RO::GoldAsBlack => "Gold mana as Black".to_string(),
                    RO::BlackAsGold => "Black mana as Gold".to_string(),
                    RO::BlackAsAnyColor => "Black mana as any color".to_string(),
                    RO::GoldAsAnyColor => "Gold mana as any color".to_string(),
                    RO::MoveCardsInCombat => "Play Move cards in combat".to_string(),
                    RO::InfluenceCardsInCombat => "Play Influence cards in combat".to_string(),
                    RO::ExtendedExplore => "Extended exploration".to_string(),
                    RO::NoExploration => "No exploration".to_string(),
                    RO::AllowGoldAtNight => "Use Gold mana at night".to_string(),
                    RO::AllowBlackAtDay => "Use Black mana during day".to_string(),
                    RO::GarrisonRevealDistance2 => {
                        "Moving reveals newly in-range garrisons at distance 2".to_string()
                    }
                    RO::CannotRecruit => "Cannot recruit units for Influence".to_string(),
                    RO::IgnoreWallCost => "Ignore wall move cost".to_string(),
                    RO::UnitsCannotAbsorbDamage => "Units cannot absorb damage".to_string(),
                    _ => format!("{rule:?}"),
                })
            }
            ModifierEffect::MoveToAttackConversion {
                cost_per_point,
                attack_type,
            } => {
                let label = match attack_type {
                    CombatValueType::Attack => "Attack",
                    CombatValueType::Ranged => "Ranged Attack",
                    CombatValueType::Siege => "Siege Attack",
                    CombatValueType::Block => "Block",
                };
                Some(format!("Convert Move to {label} ({cost_per_point}:1)"))
            }
            ModifierEffect::InfluenceToBlockConversion {
                cost_per_point,
                element,
            } => {
                let elem = match element {
                    Some(Element::Fire) => " Fire",
                    Some(Element::Ice) => " Ice",
                    Some(Element::ColdFire) => " ColdFire",
                    _ => "",
                };
                Some(format!(
                    "Convert Influence to{elem} Block ({cost_per_point}:1)"
                ))
            }
            ModifierEffect::CombatValue {
                value_type,
                element,
                amount,
            } => {
                let label = match value_type {
                    CombatValueType::Attack => "Attack",
                    CombatValueType::Block => "Block",
                    CombatValueType::Ranged => "Ranged Attack",
                    CombatValueType::Siege => "Siege Attack",
                };
                let elem = match element {
                    Some(Element::Fire) => " Fire",
                    Some(Element::Ice) => " Ice",
                    Some(Element::ColdFire) => " ColdFire",
                    _ => "",
                };
                if *amount >= 0 {
                    Some(format!("{label} +{amount}{elem}"))
                } else {
                    Some(format!("{label} {amount}{elem}"))
                }
            }
            ModifierEffect::MovementCardBonus { amount, .. } => {
                if *amount >= 0 {
                    Some(format!("Move cards +{amount}"))
                } else {
                    Some(format!("Move cards {amount}"))
                }
            }
            ModifierEffect::SidewaysValue { new_value, .. } => {
                Some(format!("Sideways value {new_value}"))
            }
            ModifierEffect::AbilityNullifier { ability, .. } => match ability {
                Some(a) => Some(format!("Nullify {a:?}")),
                None => Some("Nullify enemy ability".to_string()),
            },
            ModifierEffect::EnemySkipAttack => Some("Skip enemy attack".to_string()),
            ModifierEffect::RemoveResistances => Some("Remove resistances".to_string()),
            ModifierEffect::DefeatIfBlocked => Some("Defeat if fully blocked".to_string()),
            ModifierEffect::AddSiegeToAttacks => Some("Attacks gain Siege".to_string()),
            ModifierEffect::TransformAttacksColdFire => {
                Some("Attacks become ColdFire".to_string())
            }
            ModifierEffect::RecruitDiscount {
                discount,
                reputation_change,
            } => {
                if *reputation_change != 0 {
                    Some(format!(
                        "Recruit discount -{discount} ({reputation_change:+} Rep)"
                    ))
                } else {
                    Some(format!("Recruit discount -{discount}"))
                }
            }
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit,
                fame_per_recruit,
            } => {
                let mut parts = Vec::new();
                if *reputation_per_recruit != 0 {
                    parts.push(format!("{reputation_per_recruit:+} Rep"));
                }
                if *fame_per_recruit != 0 {
                    parts.push(format!("+{fame_per_recruit} Fame"));
                }
                (!parts.is_empty()).then(|| format!("{} per recruit", parts.join(", ")))
            }
            ModifierEffect::UnitCombatBonus {
                attack_bonus,
                block_bonus,
            } => Some(format!(
                "Units {attack_bonus:+} Attack/{block_bonus:+} Block"
            )),
            ModifierEffect::UnitArmorBonus { amount } => Some(format!("Units {amount:+} Armor")),
            ModifierEffect::BannerGloryFameTracking { .. } => {
                Some("+1 Fame per Unit that attacks or blocks".to_string())
            }
            ModifierEffect::HeroDamageReduction { amount, elements } => {
                let elems: Vec<&str> = elements.iter().map(|e| e.label()).collect();
                Some(format!(
                    "Reduce next matching {} hit assigned to hero by {amount}",
                    elems.join("/")
                ))
            }
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                replace_cost: Some(cost),
                coordinate: None,
                ..
            } => Some(format!("All terrain cost {cost}")),
            ModifierEffect::TerrainProhibition {
                prohibited_terrains,
            } => {
                if prohibited_terrains.is_empty() {
                    None
                } else {
                    let names: Vec<&str> = prohibited_terrains.iter().map(|t| t.label()).collect();
                    Some(format!("Prohibit {}", names.join("/")))
                }
            }
            ModifierEffect::AttackBlockCardBonus {
                attack_bonus,
                block_bonus,
                ranged_siege_attack_bonus,
            } => {
                let mut parts = Vec::new();
                if let Some(rs) = ranged_siege_attack_bonus.filter(|&v| v != 0) {
                    parts.push(format!("Next Attack card {rs:+}"));
                }
                if *attack_bonus != 0 {
                    parts.push(format!("Next Attack card {attack_bonus:+}"));
                }
                if *block_bonus != 0 {
                    parts.push(format!("Block card {block_bonus:+}"));
                }
                (!parts.is_empty()).then(|| parts.join(" / "))
            }
            ModifierEffect::ExploreCostReduction { amount } => {
                Some(format!("Explore cost -{amount}"))
            }
            ModifierEffect::SingleCardElement { element } => {
                Some(format!("Add {} to next Action card attack/block", element.label()))
            }
            ModifierEffect::SingleCardRanged => {
                Some("Next Action card melee attack becomes Ranged".to_string())
            }
            ModifierEffect::PhysicalAttackSourceBonus {
                melee_bonus,
                ranged_bonus,
                siege_bonus,
            } => Some(format!(
                "Next physical attack +{melee_bonus}/+{ranged_bonus} ranged/+{siege_bonus} siege"
            )),
            ModifierEffect::IgnoreNextWound => Some("Ignore next 1 wound".to_string()),
            ModifierEffect::VampiricChalicePending => {
                Some("After combat, discard up to 4 wounds from hand".to_string())
            }
            ModifierEffect::SavageHarvesting {
                remaining: Some(1),
            } => Some("Once this turn on move: discard a card for a crystal".to_string()),
            ModifierEffect::SavageHarvesting {
                remaining: Some(n),
            } => Some(format!(
                "{n}x this turn on move: discard a card for a crystal"
            )),
            ModifierEffect::SavageHarvesting { remaining: None } => {
                Some("On each move this turn: discard a card for a crystal".to_string())
            }
            ModifierEffect::ColdToughnessBlock { element } => Some(format!(
                "+1 {} Block per enemy ability, resistance, or attack color",
                element.label()
            )),
            ModifierEffect::LearningDiscount { cost, destination } => {
                let dest = match destination {
                    LearningDestination::Hand => "hand",
                    LearningDestination::Discard => "discard pile",
                };
                Some(format!(
                    "Pay {cost} Influence to gain an Advanced Action to {dest}"
                ))
            }
            _ => None,
        }
    }
}

// =============================================================================
// ActiveModifier — lives in game state
// =============================================================================

/// A modifier that is currently active in the game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveModifier {
    pub id: ModifierId,
    pub source: ModifierSource,
    pub duration: ModifierDuration,
    pub scope: ModifierScope,
    pub effect: ModifierEffect,
    pub created_at_round: u32,
    pub created_by_player_id: PlayerId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_duration_variants() {
        let durations = [
            ModifierDuration::Turn,
            ModifierDuration::Combat,
            ModifierDuration::Round,
            ModifierDuration::UntilNextTurn,
            ModifierDuration::Permanent,
        ];
        assert_eq!(durations.len(), 5);
    }

    #[test]
    fn rule_override_variants() {
        // Ensure we have all 23 rule overrides
        let rules = [
            RuleOverride::IgnoreFortification,
            RuleOverride::IgnoreReputation,
            RuleOverride::IgnoreRampagingProvoke,
            RuleOverride::WoundsPlayableSideways,
            RuleOverride::GoldAsBlack,
            RuleOverride::BlackAsGold,
            RuleOverride::BlackAsAnyColor,
            RuleOverride::GoldAsAnyColor,
            RuleOverride::TerrainDayNightSwap,
            RuleOverride::SourceBlocked,
            RuleOverride::ExtraSourceDie,
            RuleOverride::MoveCardsInCombat,
            RuleOverride::InfluenceCardsInCombat,
            RuleOverride::ExtendedExplore,
            RuleOverride::UnitsCannotAbsorbDamage,
            RuleOverride::SpaceBendingAdjacency,
            RuleOverride::TimeBendingActive,
            RuleOverride::NoExploration,
            RuleOverride::AllowGoldAtNight,
            RuleOverride::AllowBlackAtDay,
            RuleOverride::GarrisonRevealDistance2,
            RuleOverride::CannotRecruit,
            RuleOverride::IgnoreWallCost,
        ];
        assert_eq!(rules.len(), 23);
    }

    #[test]
    fn terrain_cost_coordinate_serde_roundtrip() {
        let without_coord = ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::Specific(Terrain::Forest),
            amount: -1,
            minimum: 2,
            replace_cost: None,
            coordinate: None,
        };
        let json = serde_json::to_string(&without_coord).unwrap();
        assert!(
            !json.contains("coordinate"),
            "coordinate: None should be omitted from serialized JSON: {json}"
        );
        let decoded: ModifierEffect = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            decoded,
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Forest),
                amount: -1,
                minimum: 2,
                replace_cost: None,
                coordinate: None,
            }
        ));

        let target = HexCoord::new(2, -1);
        let with_coord = ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::All,
            amount: -2,
            minimum: 2,
            replace_cost: None,
            coordinate: Some(target),
        };
        let json_coord = serde_json::to_string(&with_coord).unwrap();
        let decoded_coord: ModifierEffect = serde_json::from_str(&json_coord).unwrap();
        assert!(matches!(
            decoded_coord,
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: -2,
                minimum: 2,
                replace_cost: None,
                coordinate: Some(c),
            } if c == target
        ));
    }

    #[test]
    fn modifier_describe_covers_skill_and_rule_variants() {
        assert_eq!(
            ModifierEffect::HeroDamageReduction {
                amount: 2,
                elements: vec![Element::Fire, Element::Ice],
            }
            .describe()
            .as_deref(),
            Some("Reduce next matching Fire/Ice hit assigned to hero by 2")
        );
        assert_eq!(
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::All,
                amount: 0,
                minimum: 0,
                replace_cost: Some(0),
                coordinate: None,
            }
            .describe()
            .as_deref(),
            Some("All terrain cost 0")
        );
        assert_eq!(
            ModifierEffect::TerrainProhibition {
                prohibited_terrains: vec![Terrain::Hills, Terrain::Mountain],
            }
            .describe()
            .as_deref(),
            Some("Prohibit Hills/Mountain")
        );
        assert!(ModifierEffect::TerrainProhibition {
            prohibited_terrains: Vec::new(),
        }
        .describe()
        .is_none());
        assert!(ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::Specific(Terrain::Swamp),
            amount: 0,
            minimum: 0,
            replace_cost: Some(1),
            coordinate: None,
        }
        .describe()
        .is_none());
        assert!(ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::All,
            amount: 0,
            minimum: 0,
            replace_cost: Some(1),
            coordinate: Some(HexCoord::new(0, 0)),
        }
        .describe()
        .is_none());
        assert_eq!(
            ModifierEffect::ExploreCostReduction { amount: 1 }
                .describe()
                .as_deref(),
            Some("Explore cost -1")
        );
        assert_eq!(
            ModifierEffect::RuleOverride {
                rule: RuleOverride::GarrisonRevealDistance2,
            }
            .describe()
            .as_deref(),
            Some("Moving reveals newly in-range garrisons at distance 2")
        );
        assert_eq!(
            ModifierEffect::RuleOverride {
                rule: RuleOverride::CannotRecruit,
            }
            .describe()
            .as_deref(),
            Some("Cannot recruit units for Influence")
        );
        assert_eq!(
            ModifierEffect::AttackBlockCardBonus {
                attack_bonus: 0,
                block_bonus: 0,
                ranged_siege_attack_bonus: Some(1),
            }
            .describe()
            .as_deref(),
            Some("Next Attack card +1")
        );
        assert_eq!(
            ModifierEffect::AttackBlockCardBonus {
                attack_bonus: 2,
                block_bonus: 0,
                ranged_siege_attack_bonus: None,
            }
            .describe()
            .as_deref(),
            Some("Next Attack card +2")
        );
        assert_eq!(
            ModifierEffect::AttackBlockCardBonus {
                attack_bonus: 1,
                block_bonus: 2,
                ranged_siege_attack_bonus: None,
            }
            .describe()
            .as_deref(),
            Some("Next Attack card +1 / Block card +2")
        );
        assert!(ModifierEffect::AttackBlockCardBonus {
            attack_bonus: 0,
            block_bonus: 0,
            ranged_siege_attack_bonus: None,
        }
        .describe()
        .is_none());
        assert_eq!(
            ModifierEffect::ColdToughnessBlock {
                element: Element::Ice,
            }
            .describe()
            .as_deref(),
            Some("+1 Ice Block per enemy ability, resistance, or attack color")
        );
        assert_eq!(
            ModifierEffect::ColdToughnessBlock {
                element: Element::ColdFire,
            }
            .describe()
            .as_deref(),
            Some("+1 ColdFire Block per enemy ability, resistance, or attack color")
        );
        let legacy: ModifierEffect =
            serde_json::from_str(r#"{"type":"cold_toughness_block"}"#).unwrap();
        assert_eq!(
            legacy,
            ModifierEffect::ColdToughnessBlock {
                element: Element::Ice,
            }
        );
        assert_eq!(
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 1,
                fame_per_recruit: 0,
            }
            .describe()
            .as_deref(),
            Some("+1 Rep per recruit")
        );
        assert_eq!(
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 1,
                fame_per_recruit: 1,
            }
            .describe()
            .as_deref(),
            Some("+1 Rep, +1 Fame per recruit")
        );
        assert_eq!(
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 0,
                fame_per_recruit: 2,
            }
            .describe()
            .as_deref(),
            Some("+2 Fame per recruit")
        );
        assert_eq!(
            ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: -1,
                fame_per_recruit: 0,
            }
            .describe()
            .as_deref(),
            Some("-1 Rep per recruit")
        );
        assert!(ModifierEffect::RecruitmentBonus {
            reputation_per_recruit: 0,
            fame_per_recruit: 0,
        }
        .describe()
        .is_none());
    }
}
