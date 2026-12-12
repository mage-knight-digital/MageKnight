//! Hero skill definitions — 10 skills per hero, 70 total.
//!
//! Each skill has a `SkillDefinition` with usage type, phase restriction, and
//! an optional `CardEffect`. Skills with `effect: None` are not yet implemented
//! and will be skipped by the enumeration logic.

use mk_types::effect::{CardEffect, EffectCondition, ScalingFactor, UnitFilter};
use mk_types::enums::{
    BasicManaColor, CombatPhase, CombatType, Element, Hero, ManaColor, Terrain, TimeOfDay,
    UnitState,
};
use mk_types::modifier::{
    CombatValueType, LeadershipBonusType, ModifierDuration, ModifierEffect, ModifierScope,
    RuleOverride, TerrainOrAll,
};

// =============================================================================
// Shared Skill ID Constants & Per-Hero Skill Lists
// =============================================================================

/// Defines canonical `pub const SKILL_*` wire IDs and the per-hero canonical
/// skill-ID slice from a single table so each wire string is declared once.
macro_rules! define_hero_skills {
    ($arr_name:ident => [
        $($const_name:ident => $id:literal),* $(,)?
    ]) => {
        $(pub const $const_name: &str = $id;)*
        const $arr_name: &[&str] = &[$($const_name),*];
    };
}

define_hero_skills!(ARYTHEA_SKILLS => [
    SKILL_ARYTHEA_DARK_PATHS => "arythea_dark_paths",
    SKILL_ARYTHEA_BURNING_POWER => "arythea_burning_power",
    SKILL_ARYTHEA_HOT_SWORDSMANSHIP => "arythea_hot_swordsmanship",
    SKILL_ARYTHEA_DARK_NEGOTIATION => "arythea_dark_negotiation",
    SKILL_ARYTHEA_DARK_FIRE_MAGIC => "arythea_dark_fire_magic",
    SKILL_ARYTHEA_POWER_OF_PAIN => "arythea_power_of_pain",
    SKILL_ARYTHEA_INVOCATION => "arythea_invocation",
    SKILL_ARYTHEA_POLARIZATION => "arythea_polarization",
    SKILL_ARYTHEA_MOTIVATION => "arythea_motivation",
    SKILL_ARYTHEA_RITUAL_OF_PAIN => "arythea_ritual_of_pain",
]);

define_hero_skills!(TOVAK_SKILLS => [
    SKILL_TOVAK_DOUBLE_TIME => "tovak_double_time",
    SKILL_TOVAK_NIGHT_SHARPSHOOTING => "tovak_night_sharpshooting",
    SKILL_TOVAK_COLD_SWORDSMANSHIP => "tovak_cold_swordsmanship",
    SKILL_TOVAK_SHIELD_MASTERY => "tovak_shield_mastery",
    SKILL_TOVAK_RESISTANCE_BREAK => "tovak_resistance_break",
    SKILL_TOVAK_I_FEEL_NO_PAIN => "tovak_i_feel_no_pain",
    SKILL_TOVAK_I_DONT_GIVE_A_DAMN => "tovak_i_dont_give_a_damn",
    SKILL_TOVAK_WHO_NEEDS_MAGIC => "tovak_who_needs_magic",
    SKILL_TOVAK_MOTIVATION => "tovak_motivation",
    SKILL_TOVAK_MANA_OVERLOAD => "tovak_mana_overload",
]);

define_hero_skills!(GOLDYX_SKILLS => [
    SKILL_GOLDYX_FREEZING_POWER => "goldyx_freezing_power",
    SKILL_GOLDYX_POTION_MAKING => "goldyx_potion_making",
    SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT => "goldyx_white_crystal_craft",
    SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT => "goldyx_green_crystal_craft",
    SKILL_GOLDYX_RED_CRYSTAL_CRAFT => "goldyx_red_crystal_craft",
    SKILL_GOLDYX_GLITTERING_FORTUNE => "goldyx_glittering_fortune",
    SKILL_GOLDYX_FLIGHT => "goldyx_flight",
    SKILL_GOLDYX_UNIVERSAL_POWER => "goldyx_universal_power",
    SKILL_GOLDYX_MOTIVATION => "goldyx_motivation",
    SKILL_GOLDYX_SOURCE_OPENING => "goldyx_source_opening",
]);

define_hero_skills!(NOROWAS_SKILLS => [
    SKILL_NOROWAS_FORWARD_MARCH => "norowas_forward_march",
    SKILL_NOROWAS_DAY_SHARPSHOOTING => "norowas_day_sharpshooting",
    SKILL_NOROWAS_INSPIRATION => "norowas_inspiration",
    SKILL_NOROWAS_BRIGHT_NEGOTIATION => "norowas_bright_negotiation",
    SKILL_NOROWAS_LEAVES_IN_THE_WIND => "norowas_leaves_in_the_wind",
    SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS => "norowas_whispers_in_the_treetops",
    SKILL_NOROWAS_LEADERSHIP => "norowas_leadership",
    SKILL_NOROWAS_BONDS_OF_LOYALTY => "norowas_bonds_of_loyalty",
    SKILL_NOROWAS_MOTIVATION => "norowas_motivation",
    SKILL_NOROWAS_PRAYER_OF_WEATHER => "norowas_prayer_of_weather",
]);

define_hero_skills!(WOLFHAWK_SKILLS => [
    SKILL_WOLFHAWK_REFRESHING_BATH => "wolfhawk_refreshing_bath",
    SKILL_WOLFHAWK_REFRESHING_BREEZE => "wolfhawk_refreshing_breeze",
    SKILL_WOLFHAWK_HAWK_EYES => "wolfhawk_hawk_eyes",
    SKILL_WOLFHAWK_ON_HER_OWN => "wolfhawk_on_her_own",
    SKILL_WOLFHAWK_DEADLY_AIM => "wolfhawk_deadly_aim",
    SKILL_WOLFHAWK_KNOW_YOUR_PREY => "wolfhawk_know_your_prey",
    SKILL_WOLFHAWK_TAUNT => "wolfhawk_taunt",
    SKILL_WOLFHAWK_DUELING => "wolfhawk_dueling",
    SKILL_WOLFHAWK_MOTIVATION => "wolfhawk_motivation",
    SKILL_WOLFHAWK_WOLFS_HOWL => "wolfhawk_wolfs_howl",
]);

define_hero_skills!(KRANG_SKILLS => [
    SKILL_KRANG_SPIRIT_GUIDES => "krang_spirit_guides",
    SKILL_KRANG_BATTLE_HARDENED => "krang_battle_hardened",
    SKILL_KRANG_BATTLE_FRENZY => "krang_battle_frenzy",
    SKILL_KRANG_SHAMANIC_RITUAL => "krang_shamanic_ritual",
    SKILL_KRANG_REGENERATE => "krang_regenerate",
    SKILL_KRANG_ARCANE_DISGUISE => "krang_arcane_disguise",
    SKILL_KRANG_PUPPET_MASTER => "krang_puppet_master",
    SKILL_KRANG_MASTER_OF_CHAOS => "krang_master_of_chaos",
    SKILL_KRANG_CURSE => "krang_curse",
    SKILL_KRANG_MANA_ENHANCEMENT => "krang_mana_enhancement",
]);

define_hero_skills!(BRAEVALAR_SKILLS => [
    SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE => "braevalar_elemental_resistance",
    SKILL_BRAEVALAR_FERAL_ALLIES => "braevalar_feral_allies",
    SKILL_BRAEVALAR_THUNDERSTORM => "braevalar_thunderstorm",
    SKILL_BRAEVALAR_LIGHTNING_STORM => "braevalar_lightning_storm",
    SKILL_BRAEVALAR_BEGUILE => "braevalar_beguile",
    SKILL_BRAEVALAR_FORKED_LIGHTNING => "braevalar_forked_lightning",
    SKILL_BRAEVALAR_SHAPESHIFT => "braevalar_shapeshift",
    SKILL_BRAEVALAR_SECRET_WAYS => "braevalar_secret_ways",
    SKILL_BRAEVALAR_REGENERATE => "braevalar_regenerate",
    SKILL_BRAEVALAR_NATURES_VENGEANCE => "braevalar_natures_vengeance",
]);

// =============================================================================
// Skill definition types
// =============================================================================

/// Stat reductions applied by Krang's Curse skill (shared across engine, UI labels, and RL encoding).
pub const CURSE_ATTACK_REDUCTION: u32 = 1;
pub const CURSE_ARMOR_REDUCTION: u32 = 1;

/// Attack modifiers applied by Braevalar's Nature's Vengeance skill (shared across engine and narration).
pub const NATURES_VENGEANCE_ATTACK_REDUCTION: u32 = 1;
pub const NATURES_VENGEANCE_CENTER_ATTACK_BONUS: u32 = 1;

/// How often a skill can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillUsageType {
    /// Can be used once per turn. Cooldown resets at turn end.
    OncePerTurn,
    /// Can be used once per round. Cooldown resets at round end.
    OncePerRound,
    /// Passive — always active, not manually activated.
    Passive,
    /// Interactive — placed in center of table, special resolution.
    Interactive,
}

/// When a skill can be activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillPhaseRestriction {
    /// Normal turn + any combat phase.
    None,
    /// Any combat phase only.
    CombatOnly,
    /// Attack phase only (melee attack).
    MeleeAttackOnly,
    /// RangedSiege or Attack phase.
    RangedSiegeOrAttack,
    /// Block phase only.
    BlockOnly,
    /// Only outside combat.
    NoCombat,
}

/// Full skill definition.
#[derive(Debug, Clone)]
pub struct SkillDefinition {
    pub id: &'static str,
    pub usage_type: SkillUsageType,
    pub phase_restriction: SkillPhaseRestriction,
    pub is_motivation: bool,
    /// The effect to execute. None = not yet implemented (skipped by enumeration).
    pub effect: Option<CardEffect>,
}

// =============================================================================
// Public API
// =============================================================================

/// Get the 10 skill IDs for a hero.
pub fn get_hero_skill_ids(hero: Hero) -> &'static [&'static str] {
    match hero {
        Hero::Arythea => ARYTHEA_SKILLS,
        Hero::Tovak => TOVAK_SKILLS,
        Hero::Goldyx => GOLDYX_SKILLS,
        Hero::Norowas => NOROWAS_SKILLS,
        Hero::Wolfhawk => WOLFHAWK_SKILLS,
        Hero::Krang => KRANG_SKILLS,
        Hero::Braevalar => BRAEVALAR_SKILLS,
    }
}

/// Check if a skill ID is a motivation skill.
pub fn is_motivation_skill(id: &str) -> bool {
    get_skill(id).is_some_and(|s| s.is_motivation)
}

/// Check if a skill ID is an interactive skill (placed in the center of the table).
///
/// Solo scenarios remove these from the player's Skill deck.
pub fn is_interactive_skill(id: &str) -> bool {
    get_skill(id).is_some_and(|s| s.usage_type == SkillUsageType::Interactive)
}

/// Get passive modifiers for a skill (always-on while skill is owned).
/// Returns empty vec for skills without passive effects.
/// These are pushed as Permanent modifiers when the skill is acquired.
pub fn get_passive_modifiers(skill_id: &str) -> Vec<ModifierEffect> {
    match skill_id {
        SKILL_BRAEVALAR_SECRET_WAYS => vec![
            // Mountains always cost exactly 5 move points
            ModifierEffect::TerrainCost {
                terrain: TerrainOrAll::Specific(Terrain::Mountain),
                amount: 0,
                minimum: 0,
                replace_cost: Some(5),
                coordinate: None,
            },
            // Mountains are safe spaces
            ModifierEffect::TerrainSafe {
                terrain: TerrainOrAll::Specific(Terrain::Mountain),
            },
        ],
        SKILL_BRAEVALAR_FERAL_ALLIES => vec![
            // Explore cost reduced by 1
            ModifierEffect::ExploreCostReduction { amount: 1 },
        ],
        SKILL_NOROWAS_BONDS_OF_LOYALTY => vec![
            // -5 influence discount on next recruited unit
            ModifierEffect::RecruitDiscount { discount: 5, reputation_change: 0 },
        ],
        _ => vec![],
    }
}

/// Look up a skill definition by ID.
pub fn get_skill(id: &str) -> Option<SkillDefinition> {
    match id {
        // =====================================================================
        // Arythea
        // =====================================================================
        SKILL_ARYTHEA_DARK_PATHS => Some(SkillDefinition {
            id: SKILL_ARYTHEA_DARK_PATHS,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::IsNightOrUnderground,
                then_effect: Box::new(CardEffect::GainMove { amount: 2 }),
                else_effect: Some(Box::new(CardEffect::GainMove { amount: 1 })),
            }),
        }),
        SKILL_ARYTHEA_BURNING_POWER => Some(SkillDefinition {
            id: SKILL_ARYTHEA_BURNING_POWER,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::RangedSiegeOrAttack,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 1,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    },
                    CardEffect::GainAttack {
                        amount: 1,
                        combat_type: CombatType::Siege,
                        element: Element::Fire,
                    },
                ],
            }),
        }),
        SKILL_ARYTHEA_HOT_SWORDSMANSHIP => Some(SkillDefinition {
            id: SKILL_ARYTHEA_HOT_SWORDSMANSHIP,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::MeleeAttackOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Fire,
                    },
                ],
            }),
        }),
        SKILL_ARYTHEA_DARK_NEGOTIATION => Some(SkillDefinition {
            id: SKILL_ARYTHEA_DARK_NEGOTIATION,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::IsNightOrUnderground,
                then_effect: Box::new(CardEffect::GainInfluence { amount: 3 }),
                else_effect: Some(Box::new(CardEffect::GainInfluence { amount: 2 })),
            }),
        }),
        SKILL_ARYTHEA_DARK_FIRE_MAGIC => Some(SkillDefinition {
            id: SKILL_ARYTHEA_DARK_FIRE_MAGIC,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Red),
                    },
                    CardEffect::Choice {
                        options: vec![
                            CardEffect::GainMana {
                                color: ManaColor::Red,
                                amount: 1,
                            },
                            CardEffect::GainMana {
                                color: ManaColor::Black,
                                amount: 1,
                            },
                        ],
                    },
                ],
            }),
        }),
        SKILL_ARYTHEA_POWER_OF_PAIN => Some(SkillDefinition {
            id: SKILL_ARYTHEA_POWER_OF_PAIN,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Noop),
        }),
        SKILL_ARYTHEA_INVOCATION => Some(SkillDefinition {
            id: SKILL_ARYTHEA_INVOCATION,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_ARYTHEA_POLARIZATION => Some(SkillDefinition {
            id: SKILL_ARYTHEA_POLARIZATION,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_ARYTHEA_MOTIVATION => Some(SkillDefinition {
            id: SKILL_ARYTHEA_MOTIVATION,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: true,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::DrawCards { count: 2 },
                    CardEffect::Conditional {
                        condition: EffectCondition::LowestFame,
                        then_effect: Box::new(CardEffect::GainMana {
                            color: ManaColor::Red,
                            amount: 1,
                        }),
                        else_effect: Some(Box::new(CardEffect::Noop)),
                    },
                ],
            }),
        }),
        SKILL_ARYTHEA_RITUAL_OF_PAIN => Some(SkillDefinition {
            id: SKILL_ARYTHEA_RITUAL_OF_PAIN,
            usage_type: SkillUsageType::Interactive,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),

        // =====================================================================
        // Tovak
        // =====================================================================
        SKILL_TOVAK_DOUBLE_TIME => Some(SkillDefinition {
            id: SKILL_TOVAK_DOUBLE_TIME,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::TimeOfDay {
                    time: mk_types::enums::TimeOfDay::Day,
                },
                then_effect: Box::new(CardEffect::GainMove { amount: 2 }),
                else_effect: Some(Box::new(CardEffect::GainMove { amount: 1 })),
            }),
        }),
        SKILL_TOVAK_NIGHT_SHARPSHOOTING => Some(SkillDefinition {
            id: SKILL_TOVAK_NIGHT_SHARPSHOOTING,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::RangedSiegeOrAttack,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::IsNightOrUnderground,
                then_effect: Box::new(CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                }),
                else_effect: Some(Box::new(CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                })),
            }),
        }),
        SKILL_TOVAK_COLD_SWORDSMANSHIP => Some(SkillDefinition {
            id: SKILL_TOVAK_COLD_SWORDSMANSHIP,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::MeleeAttackOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Ice,
                    },
                ],
            }),
        }),
        SKILL_TOVAK_SHIELD_MASTERY => Some(SkillDefinition {
            id: SKILL_TOVAK_SHIELD_MASTERY,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::BlockOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainBlock { amount: 3, element: Element::Physical },
                    CardEffect::GainBlock { amount: 2, element: Element::Fire },
                    CardEffect::GainBlock { amount: 2, element: Element::Ice },
                ],
            }),
        }),
        // Resistance Break: target enemy armor -1 per resistance (min 1), not vs Arcane Immune
        SKILL_TOVAK_RESISTANCE_BREAK => Some(SkillDefinition {
            id: SKILL_TOVAK_RESISTANCE_BREAK,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::SelectCombatEnemy {
                template: mk_types::pending::SelectEnemyTemplate {
                    exclude_arcane_immune: true,
                    armor_change: -1,
                    armor_minimum: 1,
                    armor_per_resistance: true,
                    ..mk_types::pending::SelectEnemyTemplate::new()
                },
            }),
        }),
        SKILL_TOVAK_I_FEEL_NO_PAIN => Some(SkillDefinition {
            id: SKILL_TOVAK_I_FEEL_NO_PAIN,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::DiscardCost {
                count: 1,
                filter_wounds: false,
                wounds_only: true,
                then_effect: Box::new(CardEffect::DrawCards { count: 1 }),
            }),
        }),
        SKILL_TOVAK_I_DONT_GIVE_A_DAMN => Some(SkillDefinition {
            id: SKILL_TOVAK_I_DONT_GIVE_A_DAMN,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop),
        }),
        SKILL_TOVAK_WHO_NEEDS_MAGIC => Some(SkillDefinition {
            id: SKILL_TOVAK_WHO_NEEDS_MAGIC,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop),
        }),
        SKILL_TOVAK_MOTIVATION => Some(SkillDefinition {
            id: SKILL_TOVAK_MOTIVATION,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: true,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::DrawCards { count: 2 },
                    CardEffect::Conditional {
                        condition: EffectCondition::LowestFame,
                        then_effect: Box::new(CardEffect::GainMana {
                            color: ManaColor::Blue,
                            amount: 1,
                        }),
                        else_effect: Some(Box::new(CardEffect::Noop)),
                    },
                ],
            }),
        }),
        SKILL_TOVAK_MANA_OVERLOAD => Some(SkillDefinition {
            id: SKILL_TOVAK_MANA_OVERLOAD,
            usage_type: SkillUsageType::Interactive,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),

        // =====================================================================
        // Goldyx
        // =====================================================================
        SKILL_GOLDYX_FREEZING_POWER => Some(SkillDefinition {
            id: SKILL_GOLDYX_FREEZING_POWER,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::RangedSiegeOrAttack,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 1,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    },
                    CardEffect::GainAttack {
                        amount: 1,
                        combat_type: CombatType::Siege,
                        element: Element::Ice,
                    },
                ],
            }),
        }),
        SKILL_GOLDYX_POTION_MAKING => Some(SkillDefinition {
            id: SKILL_GOLDYX_POTION_MAKING,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::GainHealing { amount: 2 }),
        }),
        SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT => Some(SkillDefinition {
            id: SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Blue),
                    },
                    CardEffect::GainMana {
                        color: ManaColor::White,
                        amount: 1,
                    },
                ],
            }),
        }),
        SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT => Some(SkillDefinition {
            id: SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Blue),
                    },
                    CardEffect::GainMana {
                        color: ManaColor::Green,
                        amount: 1,
                    },
                ],
            }),
        }),
        SKILL_GOLDYX_RED_CRYSTAL_CRAFT => Some(SkillDefinition {
            id: SKILL_GOLDYX_RED_CRYSTAL_CRAFT,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Blue),
                    },
                    CardEffect::GainMana {
                        color: ManaColor::Red,
                        amount: 1,
                    },
                ],
            }),
        }),
        SKILL_GOLDYX_GLITTERING_FORTUNE => Some(SkillDefinition {
            id: SKILL_GOLDYX_GLITTERING_FORTUNE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Scaling {
                factor: ScalingFactor::PerCrystalColor,
                base_effect: Box::new(CardEffect::GainInfluence { amount: 0 }),
                bonus_per_count: None,
                maximum: None,
            }),
        }),
        // Flight: Choice A = free adjacent move (all terrain 0), Choice B = 2 move (all terrain 1).
        // Both options ignore rampaging provocation.
        SKILL_GOLDYX_FLIGHT => Some(SkillDefinition {
            id: SKILL_GOLDYX_FLIGHT,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::Compound {
                        effects: vec![
                            CardEffect::ApplyModifier {
                                effect: ModifierEffect::TerrainCost {
                                    terrain: TerrainOrAll::All,
                                    amount: 0,
                                    minimum: 0,
                                    replace_cost: Some(0),
                                    coordinate: None,
                                },
                                duration: ModifierDuration::Turn,
                                scope: ModifierScope::SelfScope,
                            },
                            CardEffect::ApplyModifier {
                                effect: ModifierEffect::RuleOverride {
                                    rule: RuleOverride::IgnoreRampagingProvoke,
                                },
                                duration: ModifierDuration::Turn,
                                scope: ModifierScope::SelfScope,
                            },
                            CardEffect::GainMove { amount: 1 },
                        ],
                    },
                    CardEffect::Compound {
                        effects: vec![
                            CardEffect::ApplyModifier {
                                effect: ModifierEffect::TerrainCost {
                                    terrain: TerrainOrAll::All,
                                    amount: 0,
                                    minimum: 0,
                                    replace_cost: Some(1),
                                    coordinate: None,
                                },
                                duration: ModifierDuration::Turn,
                                scope: ModifierScope::SelfScope,
                            },
                            CardEffect::ApplyModifier {
                                effect: ModifierEffect::RuleOverride {
                                    rule: RuleOverride::IgnoreRampagingProvoke,
                                },
                                duration: ModifierDuration::Turn,
                                scope: ModifierScope::SelfScope,
                            },
                            CardEffect::GainMove { amount: 2 },
                        ],
                    },
                ],
            }),
        }),
        SKILL_GOLDYX_UNIVERSAL_POWER => Some(SkillDefinition {
            id: SKILL_GOLDYX_UNIVERSAL_POWER,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop),
        }),
        SKILL_GOLDYX_MOTIVATION => Some(SkillDefinition {
            id: SKILL_GOLDYX_MOTIVATION,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: true,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::DrawCards { count: 2 },
                    CardEffect::Conditional {
                        condition: EffectCondition::LowestFame,
                        then_effect: Box::new(CardEffect::GainMana {
                            color: ManaColor::Green,
                            amount: 1,
                        }),
                        else_effect: Some(Box::new(CardEffect::Noop)),
                    },
                ],
            }),
        }),
        SKILL_GOLDYX_SOURCE_OPENING => Some(SkillDefinition {
            id: SKILL_GOLDYX_SOURCE_OPENING,
            usage_type: SkillUsageType::Interactive,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),

        // =====================================================================
        // Norowas
        // =====================================================================
        SKILL_NOROWAS_FORWARD_MARCH => Some(SkillDefinition {
            id: SKILL_NOROWAS_FORWARD_MARCH,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Scaling {
                factor: ScalingFactor::PerUnit {
                    filter: Some(UnitFilter {
                        wounded: Some(false),
                        max_level: None,
                        state: Some(UnitState::Ready),
                    }),
                },
                base_effect: Box::new(CardEffect::GainMove { amount: 0 }),
                bonus_per_count: None,
                maximum: Some(3),
            }),
        }),
        SKILL_NOROWAS_DAY_SHARPSHOOTING => Some(SkillDefinition {
            id: SKILL_NOROWAS_DAY_SHARPSHOOTING,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::RangedSiegeOrAttack,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::IsNightOrUnderground,
                then_effect: Box::new(CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                }),
                else_effect: Some(Box::new(CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                })),
            }),
        }),
        // Inspiration: Choice of Ready unit (any level) or Heal wounded unit
        SKILL_NOROWAS_INSPIRATION => Some(SkillDefinition {
            id: SKILL_NOROWAS_INSPIRATION,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::ReadyUnit { max_level: 4 },
                    CardEffect::HealUnit { max_level: 4 },
                ],
            }),
        }),
        SKILL_NOROWAS_BRIGHT_NEGOTIATION => Some(SkillDefinition {
            id: SKILL_NOROWAS_BRIGHT_NEGOTIATION,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::IsNightOrUnderground,
                then_effect: Box::new(CardEffect::GainInfluence { amount: 2 }),
                else_effect: Some(Box::new(CardEffect::GainInfluence { amount: 3 })),
            }),
        }),
        SKILL_NOROWAS_LEAVES_IN_THE_WIND => Some(SkillDefinition {
            id: SKILL_NOROWAS_LEAVES_IN_THE_WIND,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Green),
                    },
                    CardEffect::GainMana {
                        color: ManaColor::White,
                        amount: 1,
                    },
                ],
            }),
        }),
        SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS => Some(SkillDefinition {
            id: SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::White),
                    },
                    CardEffect::GainMana {
                        color: ManaColor::Green,
                        amount: 1,
                    },
                ],
            }),
        }),
        // Leadership: Turn-duration LeadershipBonus modifier (+3 Block, +2 Attack, or +1 Ranged Attack)
        SKILL_NOROWAS_LEADERSHIP => Some(SkillDefinition {
            id: SKILL_NOROWAS_LEADERSHIP,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::LeadershipBonus {
                            bonus_type: LeadershipBonusType::Block,
                            amount: 3,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::SelfScope,
                    },
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::LeadershipBonus {
                            bonus_type: LeadershipBonusType::Attack,
                            amount: 2,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::SelfScope,
                    },
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::LeadershipBonus {
                            bonus_type: LeadershipBonusType::RangedAttack,
                            amount: 1,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::SelfScope,
                    },
                ],
            }),
        }),
        SKILL_NOROWAS_BONDS_OF_LOYALTY => Some(SkillDefinition {
            id: SKILL_NOROWAS_BONDS_OF_LOYALTY,
            usage_type: SkillUsageType::Passive,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Passive — handled via get_passive_modifiers + command slot logic
        }),
        SKILL_NOROWAS_MOTIVATION => Some(SkillDefinition {
            id: SKILL_NOROWAS_MOTIVATION,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: true,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::DrawCards { count: 2 },
                    CardEffect::Conditional {
                        condition: EffectCondition::LowestFame,
                        then_effect: Box::new(CardEffect::GainMana {
                            color: ManaColor::White,
                            amount: 1,
                        }),
                        else_effect: Some(Box::new(CardEffect::Noop)),
                    },
                ],
            }),
        }),
        SKILL_NOROWAS_PRAYER_OF_WEATHER => Some(SkillDefinition {
            id: SKILL_NOROWAS_PRAYER_OF_WEATHER,
            usage_type: SkillUsageType::Interactive,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),

        // =====================================================================
        // Wolfhawk
        // =====================================================================
        SKILL_WOLFHAWK_REFRESHING_BATH => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_REFRESHING_BATH,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Blue),
                    },
                ],
            }),
        }),
        SKILL_WOLFHAWK_REFRESHING_BREEZE => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_REFRESHING_BREEZE,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainHealing { amount: 1 },
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::White),
                    },
                ],
            }),
        }),
        // Hawk Eyes: Move 1, night: explore cost -1 (turn), day: reveal garrisons at distance 2 (turn)
        SKILL_WOLFHAWK_HAWK_EYES => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_HAWK_EYES,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 1 },
                    CardEffect::Conditional {
                        condition: EffectCondition::IsNightOrUnderground,
                        then_effect: Box::new(CardEffect::ApplyModifier {
                            effect: ModifierEffect::ExploreCostReduction { amount: 1 },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        }),
                        else_effect: Some(Box::new(CardEffect::ApplyModifier {
                            effect: ModifierEffect::RuleOverride {
                                rule: RuleOverride::GarrisonRevealDistance2,
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        })),
                    },
                ],
            }),
        }),
        SKILL_WOLFHAWK_ON_HER_OWN => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_ON_HER_OWN,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::NoUnitRecruitedThisTurn,
                then_effect: Box::new(CardEffect::GainInfluence { amount: 3 }),
                else_effect: Some(Box::new(CardEffect::GainInfluence { amount: 1 })),
            }),
        }),
        // Deadly Aim: Ranged/Siege phase → Ranged Attack 1, Attack phase → Attack 2
        SKILL_WOLFHAWK_DEADLY_AIM => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_DEADLY_AIM,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::RangedSiegeOrAttack,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::InPhase {
                    phases: vec![CombatPhase::Attack],
                },
                then_effect: Box::new(CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                }),
                else_effect: Some(Box::new(CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                })),
            }),
        }),
        SKILL_WOLFHAWK_KNOW_YOUR_PREY => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_KNOW_YOUR_PREY,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        // Taunt: Choice A: reduce enemy attack by 1. Choice B: increase enemy attack by 2, reduce armor by 2 (min 1).
        SKILL_WOLFHAWK_TAUNT => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_TAUNT,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::BlockOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::SelectCombatEnemy {
                        template: mk_types::pending::SelectEnemyTemplate {
                            attack_change: -1,
                            attack_minimum: 0,
                            ..mk_types::pending::SelectEnemyTemplate::new()
                        },
                    },
                    CardEffect::SelectCombatEnemy {
                        template: mk_types::pending::SelectEnemyTemplate {
                            attack_change: 2,
                            attack_minimum: 0,
                            armor_change: -2,
                            armor_minimum: 1,
                            ..mk_types::pending::SelectEnemyTemplate::new()
                        },
                    },
                ],
            }),
        }),
        // Dueling: Block phase only. Block 1 + target enemy → deferred Attack 1 at Attack phase.
        // +1 fame if target defeated without unit involvement.
        SKILL_WOLFHAWK_DUELING => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_DUELING,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::BlockOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_WOLFHAWK_MOTIVATION => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_MOTIVATION,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: true,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::DrawCards { count: 2 },
                    CardEffect::Conditional {
                        condition: EffectCondition::LowestFame,
                        then_effect: Box::new(CardEffect::GainFame { amount: 1 }),
                        else_effect: Some(Box::new(CardEffect::Noop)),
                    },
                ],
            }),
        }),
        SKILL_WOLFHAWK_WOLFS_HOWL => Some(SkillDefinition {
            id: SKILL_WOLFHAWK_WOLFS_HOWL,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),

        // =====================================================================
        // Krang
        // =====================================================================
        SKILL_KRANG_SPIRIT_GUIDES => Some(SkillDefinition {
            id: SKILL_KRANG_SPIRIT_GUIDES,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 1 },
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::CombatValue {
                            value_type: CombatValueType::Block,
                            element: None,
                            amount: 1,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::SelfScope,
                    },
                ],
            }),
        }),
        // Battle Hardened: -2 Physical damage OR -1 Fire/Ice/ColdFire damage
        SKILL_KRANG_BATTLE_HARDENED => Some(SkillDefinition {
            id: SKILL_KRANG_BATTLE_HARDENED,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::HeroDamageReduction {
                            amount: 2,
                            elements: vec![Element::Physical],
                        },
                        duration: ModifierDuration::Combat,
                        scope: ModifierScope::SelfScope,
                    },
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::HeroDamageReduction {
                            amount: 1,
                            elements: vec![Element::Fire, Element::Ice, Element::ColdFire],
                        },
                        duration: ModifierDuration::Combat,
                        scope: ModifierScope::SelfScope,
                    },
                ],
            }),
        }),
        // Battle Frenzy: Attack 2 OR Attack 4 (flips face-down)
        // Flip side-effect handled in apply_resolve_choice when skill_id == SKILL_KRANG_BATTLE_FRENZY && choice_index == 1
        SKILL_KRANG_BATTLE_FRENZY => Some(SkillDefinition {
            id: SKILL_KRANG_BATTLE_FRENZY,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                ],
            }),
        }),
        SKILL_KRANG_SHAMANIC_RITUAL => Some(SkillDefinition {
            id: SKILL_KRANG_SHAMANIC_RITUAL,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
                    CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                    CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                    CardEffect::GainMana { color: ManaColor::White, amount: 1 },
                    CardEffect::GainMana { color: ManaColor::Gold, amount: 1 },
                    CardEffect::GainMana { color: ManaColor::Black, amount: 1 },
                ],
            }),
        }),
        // Regenerate: pay 1 mana of any color, remove 1 wound from hand,
        // draw 1 card if mana color is Red (bonus) or player has strictly lowest fame.
        SKILL_KRANG_REGENERATE => Some(SkillDefinition {
            id: SKILL_KRANG_REGENERATE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_KRANG_ARCANE_DISGUISE => Some(SkillDefinition {
            id: SKILL_KRANG_ARCANE_DISGUISE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainInfluence { amount: 2 },
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::RuleOverride {
                            rule: RuleOverride::IgnoreReputation,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::SelfScope,
                    },
                ],
            }),
        }),
        SKILL_KRANG_PUPPET_MASTER => Some(SkillDefinition {
            id: SKILL_KRANG_PUPPET_MASTER,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_KRANG_MASTER_OF_CHAOS => Some(SkillDefinition {
            id: SKILL_KRANG_MASTER_OF_CHAOS,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_KRANG_CURSE => Some(SkillDefinition {
            id: SKILL_KRANG_CURSE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_KRANG_MANA_ENHANCEMENT => Some(stub(SKILL_KRANG_MANA_ENHANCEMENT, SkillUsageType::Interactive, SkillPhaseRestriction::NoCombat)),

        // =====================================================================
        // Braevalar
        // =====================================================================
        // Elemental Resistance: -2 Fire/Ice damage OR -1 Physical/ColdFire damage
        SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::HeroDamageReduction {
                            amount: 2,
                            elements: vec![Element::Fire, Element::Ice],
                        },
                        duration: ModifierDuration::Combat,
                        scope: ModifierScope::SelfScope,
                    },
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::HeroDamageReduction {
                            amount: 1,
                            elements: vec![Element::Physical, Element::ColdFire],
                        },
                        duration: ModifierDuration::Combat,
                        scope: ModifierScope::SelfScope,
                    },
                ],
            }),
        }),
        // Feral Allies: passive explore cost -1, active: Attack 1 or enemy attack -1
        // Note: exclude_arcane_immune is false — FAQ S2 says AI enemies CAN be targeted
        SKILL_BRAEVALAR_FERAL_ALLIES => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_FERAL_ALLIES,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 1,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::SelectCombatEnemy {
                        template: mk_types::pending::SelectEnemyTemplate {
                            attack_change: -1,
                            attack_minimum: 0,
                            ..mk_types::pending::SelectEnemyTemplate::new()
                        },
                    },
                ],
            }),
        }),
        // Thunderstorm: gain (Green OR Blue) AND (Green OR White) mana tokens
        SKILL_BRAEVALAR_THUNDERSTORM => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_THUNDERSTORM,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::Choice {
                        options: vec![
                            CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                            CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                        ],
                    },
                    CardEffect::Choice {
                        options: vec![
                            CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                            CardEffect::GainMana { color: ManaColor::White, amount: 1 },
                        ],
                    },
                ],
            }),
        }),
        // Lightning Storm: gain (Blue OR Green) AND (Blue OR Red) mana tokens
        SKILL_BRAEVALAR_LIGHTNING_STORM => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_LIGHTNING_STORM,
            usage_type: SkillUsageType::OncePerRound,
            phase_restriction: SkillPhaseRestriction::None,
            is_motivation: false,
            effect: Some(CardEffect::Compound {
                effects: vec![
                    CardEffect::Choice {
                        options: vec![
                            CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                            CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                        ],
                    },
                    CardEffect::Choice {
                        options: vec![
                            CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                            CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
                        ],
                    },
                ],
            }),
        }),
        // Beguile: Influence 4 at Magical Glade, 2 at fortified sites, 3 elsewhere
        SKILL_BRAEVALAR_BEGUILE => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_BEGUILE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Conditional {
                condition: EffectCondition::AtMagicalGlade,
                then_effect: Box::new(CardEffect::GainInfluence { amount: 4 }),
                else_effect: Some(Box::new(CardEffect::Conditional {
                    condition: EffectCondition::AtFortifiedSite,
                    then_effect: Box::new(CardEffect::GainInfluence { amount: 2 }),
                    else_effect: Some(Box::new(CardEffect::GainInfluence { amount: 3 })),
                })),
            }),
        }),
        SKILL_BRAEVALAR_FORKED_LIGHTNING => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_FORKED_LIGHTNING,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_BRAEVALAR_SHAPESHIFT => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_SHAPESHIFT,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        // Secret Ways: passive mountain cost 5 + safe, active: Move 1 + optional blue mana for lake access
        SKILL_BRAEVALAR_SECRET_WAYS => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_SECRET_WAYS,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        // Regenerate: pay 1 mana of any color, remove 1 wound from hand,
        // draw 1 card if mana color is Green (bonus) or player has strictly lowest fame.
        SKILL_BRAEVALAR_REGENERATE => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_REGENERATE,
            usage_type: SkillUsageType::OncePerTurn,
            phase_restriction: SkillPhaseRestriction::NoCombat,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),
        SKILL_BRAEVALAR_NATURES_VENGEANCE => Some(SkillDefinition {
            id: SKILL_BRAEVALAR_NATURES_VENGEANCE,
            usage_type: SkillUsageType::Interactive,
            phase_restriction: SkillPhaseRestriction::CombatOnly,
            is_motivation: false,
            effect: Some(CardEffect::Noop), // Custom handler
        }),

        _ => None,
    }
}

/// Human-readable description of what a skill does in the current engine.
/// Uses manual descriptions only for custom-handler (`CardEffect::Noop`) and
/// passive/stub skills, and derives data-driven skill descriptions directly from
/// `SkillDefinition::effect` and `get_passive_modifiers()`.
pub fn get_skill_description(id: &str) -> Option<String> {
    if id == SKILL_KRANG_CURSE {
        return Some(format!(
            "Enemy Attack -{CURSE_ATTACK_REDUCTION} (min 0), or Armor -{CURSE_ARMOR_REDUCTION} (min 1, not Arcane Immune)"
        ));
    }
    if id == SKILL_BRAEVALAR_NATURES_VENGEANCE {
        return Some(format!(
            "Enemy Attack -{NATURES_VENGEANCE_ATTACK_REDUCTION} and Cumbersome; place in center (+{NATURES_VENGEANCE_CENTER_ATTACK_BONUS} enemy Attack to others)"
        ));
    }

    // Manual descriptions strictly for custom-handler (`Noop`) and passive/stub skills.
    let manual: Option<&str> = match id {
        SKILL_ARYTHEA_POWER_OF_PAIN => Some("Wounds playable sideways as 2"),
        SKILL_ARYTHEA_INVOCATION => {
            Some("Discard a card for White/Green mana, or throw away a Wound for Red/Black mana")
        }
        SKILL_ARYTHEA_POLARIZATION => {
            Some("Convert 1 mana to opposite color (Day: Black to basic, no Spells; Night: Gold to Black)")
        }
        SKILL_ARYTHEA_RITUAL_OF_PAIN => {
            Some("Throw away up to 2 Wounds; place in center (returner plays Wounds sideways as 3)")
        }
        SKILL_TOVAK_I_DONT_GIVE_A_DAMN => {
            Some("Play cards sideways as 2 (or 3 for Advanced Actions, Spells, Artifacts)")
        }
        SKILL_TOVAK_WHO_NEEDS_MAGIC => {
            Some("Play cards sideways as 2 (or 3 without using Source dice)")
        }
        SKILL_TOVAK_MANA_OVERLOAD => {
            Some("Gain 1 non-Gold mana; place in center (+4 to next matching powered card)")
        }
        SKILL_GOLDYX_UNIVERSAL_POWER => {
            Some("Spend 1 mana: play cards sideways as 3 (4 if card matches color)")
        }
        SKILL_GOLDYX_SOURCE_OPENING => {
            Some("Optionally reroll a Source die; place in center (returner gets +1 Source die)")
        }
        SKILL_NOROWAS_BONDS_OF_LOYALTY => {
            Some("Extra command slot and -5 Influence unit recruit discount (passive)")
        }
        SKILL_NOROWAS_PRAYER_OF_WEATHER => {
            Some("Terrain costs -2 (min 1) this turn; place in center (returner gets -1)")
        }
        SKILL_WOLFHAWK_KNOW_YOUR_PREY => {
            Some("Remove an enemy ability, resistance, or elemental attack property")
        }
        SKILL_WOLFHAWK_DUELING => {
            Some("Block 1; +1 Attack vs target enemy (+1 Fame if defeated without units)")
        }
        SKILL_WOLFHAWK_WOLFS_HOWL => Some("Play cards sideways as 4 + empty command slots"),
        SKILL_KRANG_REGENERATE => {
            Some("Pay 1 mana to cure a Wound (draw 1 if Red/Gold mana or strictly lowest Fame in multiplayer)")
        }
        SKILL_KRANG_PUPPET_MASTER => Some("Use a defeated enemy as Attack or Block"),
        SKILL_KRANG_MASTER_OF_CHAOS => {
            Some("Rotate chaos shield clockwise for a color-based effect")
        }
        SKILL_KRANG_MANA_ENHANCEMENT => {
            Some("When spending basic mana, gain that crystal; place in center (returner gains 1 mana)")
        }
        SKILL_BRAEVALAR_FORKED_LIGHTNING => {
            Some("Ranged ColdFire Attack 1 against up to 3 different enemies")
        }
        SKILL_BRAEVALAR_SHAPESHIFT => {
            Some("Select a Basic Action card's target type (transformation not yet implemented)")
        }
        SKILL_BRAEVALAR_SECRET_WAYS => {
            Some("Move 1; pay Blue mana for Lakes at cost 2 (passive: Mountains cost 5, safe)")
        }
        SKILL_BRAEVALAR_REGENERATE => {
            Some("Pay 1 mana to cure a Wound (draw 1 if Green/Gold mana or strictly lowest Fame in multiplayer)")
        }
        _ => None,
    };
    if let Some(desc) = manual {
        return Some(desc.to_string());
    }

    let mut desc = get_skill(id)
        .and_then(|def| def.effect)
        .and_then(|effect| describe_skill_effect(&effect))?;

    // Battle Frenzy's face-down flip on option 1 is applied in engine choice resolution.
    if id == SKILL_KRANG_BATTLE_FRENZY {
        desc.push_str(" (flips face-down)");
    }

    let passives: Vec<String> = get_passive_modifiers(id)
        .iter()
        .filter_map(describe_skill_modifier)
        .collect();
    if !passives.is_empty() {
        desc.push_str(" (passive: ");
        desc.push_str(&passives.join(", "));
        desc.push(')');
    }

    Some(desc)
}

fn describe_skill_modifier(effect: &ModifierEffect) -> Option<String> {
    match effect {
        ModifierEffect::HeroDamageReduction { amount, elements } => {
            let elems: Vec<&str> = elements
                .iter()
                .map(|e| match e {
                    Element::Physical => "Physical",
                    Element::Fire => "Fire",
                    Element::Ice => "Ice",
                    Element::ColdFire => "ColdFire",
                })
                .collect();
            Some(format!("Reduce {} damage by {amount}", elems.join("/")))
        }
        ModifierEffect::TerrainCost {
            terrain: TerrainOrAll::All,
            replace_cost: Some(cost),
            ..
        } => Some(format!("All terrain cost {cost}")),
        ModifierEffect::ExploreCostReduction { amount } => Some(format!("Explore cost -{amount}")),
        ModifierEffect::RuleOverride {
            rule: RuleOverride::GarrisonRevealDistance2,
        } => Some("Reveal garrisons at distance 2".to_string()),
        _ => None,
    }
}

/// Derive a complete skill-event description from a data-driven `CardEffect`,
/// delegating simple leaves to `CardEffect::describe()` without altering
/// `mk_types::effect::CardEffect::describe()`.
fn describe_skill_effect(effect: &CardEffect) -> Option<String> {
    match effect {
        CardEffect::Compound { effects } => {
            let parts: Vec<String> = effects
                .iter()
                .filter_map(|child| {
                    let text = describe_skill_effect(child)?;
                    if matches!(child, CardEffect::Choice { options } if options.len() > 1) {
                        Some(format!("({text})"))
                    } else {
                        Some(text)
                    }
                })
                .collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join(", "))
            }
        }
        CardEffect::Choice { options } => {
            let parts: Vec<String> = options.iter().filter_map(describe_skill_effect).collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join(" OR "))
            }
        }
        CardEffect::Conditional {
            condition,
            then_effect,
            else_effect,
        } => {
            let then_desc = describe_skill_effect(then_effect)?;
            let else_desc = else_effect.as_deref().and_then(describe_skill_effect);
            match condition {
                EffectCondition::IsNightOrUnderground => Some(match else_desc {
                    Some(day) => format!("{day} (Day) or {then_desc} (Night/Underground)"),
                    None => format!("{then_desc} (Night/Underground)"),
                }),
                EffectCondition::TimeOfDay { time } => {
                    let (primary, other) = match time {
                        TimeOfDay::Day => ("Day", "Night"),
                        TimeOfDay::Night => ("Night", "Day"),
                    };
                    Some(match else_desc {
                        Some(alt) => format!("{then_desc} ({primary}) or {alt} ({other})"),
                        None => format!("{then_desc} ({primary})"),
                    })
                }
                EffectCondition::LowestFame => Some(format!("{then_desc} if lowest Fame")),
                EffectCondition::NoUnitRecruitedThisTurn => Some(match else_desc {
                    Some(alt) => format!("{then_desc} (if no unit recruited this turn) or {alt}"),
                    None => format!("{then_desc} (if no unit recruited this turn)"),
                }),
                EffectCondition::InPhase { phases } => {
                    if phases.as_slice() == [CombatPhase::Attack] {
                        Some(match else_desc {
                            Some(alt) => {
                                format!("{alt} (Ranged/Siege phase) or {then_desc} (Attack phase)")
                            }
                            None => format!("{then_desc} (Attack phase)"),
                        })
                    } else {
                        effect.describe()
                    }
                }
                EffectCondition::AtMagicalGlade => Some(match else_desc {
                    Some(alt) => format!("{then_desc} (Magical Glade) or {alt}"),
                    None => format!("{then_desc} (Magical Glade)"),
                }),
                EffectCondition::AtFortifiedSite => Some(match else_desc {
                    Some(alt) => format!("{then_desc} (fortified site) or {alt}"),
                    None => format!("{then_desc} (fortified site)"),
                }),
                _ => effect.describe(),
            }
        }
        CardEffect::Scaling {
            factor,
            base_effect,
            bonus_per_count,
            maximum,
        } => {
            let per = bonus_per_count.unwrap_or(1);
            let stat = match base_effect.as_ref() {
                CardEffect::GainMove { .. } => "Move",
                CardEffect::GainInfluence { .. } => "Influence",
                _ => return base_effect.describe(),
            };
            let factor_desc = match factor {
                ScalingFactor::PerCrystalColor => "crystal color".to_string(),
                ScalingFactor::PerUnit { filter } => match filter {
                    Some(UnitFilter {
                        wounded: Some(false),
                        state: Some(UnitState::Ready),
                        ..
                    }) => "Ready unwounded unit".to_string(),
                    _ => "unit".to_string(),
                },
                _ => return base_effect.describe(),
            };
            Some(match maximum {
                Some(max) => format!("{stat} {per} per {factor_desc} (max {max})"),
                None => format!("{stat} {per} per {factor_desc}"),
            })
        }
        CardEffect::SelectCombatEnemy { template } => {
            let mut parts = Vec::new();
            if template.attack_change != 0 {
                let sign = if template.attack_change > 0 { "+" } else { "" };
                parts.push(format!("Enemy Attack {sign}{}", template.attack_change));
            }
            if template.armor_change != 0 {
                let per_res = if template.armor_per_resistance {
                    " per resistance"
                } else {
                    ""
                };
                let mut qualifiers = vec![format!("min {}", template.armor_minimum)];
                if template.exclude_arcane_immune {
                    qualifiers.push("not Arcane Immune".to_string());
                }
                parts.push(format!(
                    "Enemy Armor {}{per_res} ({})",
                    template.armor_change,
                    qualifiers.join(", ")
                ));
            }
            if parts.is_empty() {
                effect.describe()
            } else {
                Some(parts.join(", "))
            }
        }
        CardEffect::DiscardCost {
            wounds_only: true,
            then_effect,
            ..
        } => describe_skill_effect(then_effect).map(|d| format!("Discard Wound → {d}")),
        CardEffect::ApplyModifier {
            effect: mod_effect,
            duration,
            ..
        } => {
            if let ModifierEffect::LeadershipBonus { bonus_type, amount } = mod_effect {
                let label = match bonus_type {
                    LeadershipBonusType::Block => "Block",
                    LeadershipBonusType::Attack => "Attack",
                    LeadershipBonusType::RangedAttack => "Ranged Attack",
                };
                let dur = match duration {
                    ModifierDuration::Turn => " this turn",
                    _ => "",
                };
                return Some(format!("Units {label} +{amount}{dur}"));
            }
            describe_skill_modifier(mod_effect).or_else(|| effect.describe())
        }
        _ => effect.describe(),
    }
}

/// Helper to create a stub skill definition (effect not yet implemented).
fn stub(id: &'static str, usage_type: SkillUsageType, phase_restriction: SkillPhaseRestriction) -> SkillDefinition {
    SkillDefinition {
        id,
        usage_type,
        phase_restriction,
        is_motivation: false,
        effect: None,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interactive_skill_counts_per_hero() {
        // Every hero except Wolfhawk (a loner with no interactive skill) has 1 interactive skill.
        for (hero, expected) in [
            (Hero::Arythea, 1),
            (Hero::Tovak, 1),
            (Hero::Goldyx, 1),
            (Hero::Norowas, 1),
            (Hero::Wolfhawk, 0),
            (Hero::Krang, 1),
            (Hero::Braevalar, 1),
        ] {
            let count = get_hero_skill_ids(hero)
                .iter()
                .filter(|id| is_interactive_skill(id))
                .count();
            assert_eq!(count, expected, "{hero:?} interactive skill count mismatch");
        }
    }

    #[test]
    fn arythea_has_10_skills() {
        let skills = get_hero_skill_ids(Hero::Arythea);
        assert_eq!(skills.len(), 10);
        let mut seen = std::collections::HashSet::new();
        for s in skills {
            assert!(seen.insert(s), "Duplicate skill: {}", s);
        }
    }

    #[test]
    fn all_heroes_have_10_unique_skills() {
        let heroes = [
            Hero::Arythea,
            Hero::Tovak,
            Hero::Goldyx,
            Hero::Norowas,
            Hero::Wolfhawk,
            Hero::Krang,
            Hero::Braevalar,
        ];
        for hero in heroes {
            let skills = get_hero_skill_ids(hero);
            assert_eq!(skills.len(), 10, "{:?} should have 10 skills", hero);
            let mut seen = std::collections::HashSet::new();
            for s in skills {
                assert!(seen.insert(s), "{:?} has duplicate skill: {}", hero, s);
            }
        }
    }

    #[test]
    fn all_70_skills_in_registry() {
        let heroes = [
            Hero::Arythea,
            Hero::Tovak,
            Hero::Goldyx,
            Hero::Norowas,
            Hero::Wolfhawk,
            Hero::Krang,
            Hero::Braevalar,
        ];
        for hero in heroes {
            for id in get_hero_skill_ids(hero) {
                assert!(
                    get_skill(id).is_some(),
                    "Skill {} not found in registry",
                    id
                );
            }
        }
    }

    #[test]
    fn implemented_skills_have_effects() {
        let implemented = [
            // Tier 1 (original 30)
            SKILL_ARYTHEA_DARK_PATHS,
            SKILL_ARYTHEA_BURNING_POWER,
            SKILL_ARYTHEA_HOT_SWORDSMANSHIP,
            SKILL_ARYTHEA_DARK_NEGOTIATION,
            SKILL_ARYTHEA_DARK_FIRE_MAGIC,
            SKILL_ARYTHEA_MOTIVATION,
            SKILL_TOVAK_DOUBLE_TIME,
            SKILL_TOVAK_COLD_SWORDSMANSHIP,
            SKILL_TOVAK_NIGHT_SHARPSHOOTING,
            SKILL_TOVAK_MOTIVATION,
            SKILL_GOLDYX_FREEZING_POWER,
            SKILL_GOLDYX_POTION_MAKING,
            SKILL_GOLDYX_GLITTERING_FORTUNE,
            SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT,
            SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT,
            SKILL_GOLDYX_RED_CRYSTAL_CRAFT,
            SKILL_GOLDYX_MOTIVATION,
            SKILL_NOROWAS_BRIGHT_NEGOTIATION,
            SKILL_NOROWAS_DAY_SHARPSHOOTING,
            SKILL_NOROWAS_FORWARD_MARCH,
            SKILL_NOROWAS_LEAVES_IN_THE_WIND,
            SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS,
            SKILL_NOROWAS_MOTIVATION,
            SKILL_WOLFHAWK_REFRESHING_BATH,
            SKILL_WOLFHAWK_REFRESHING_BREEZE,
            SKILL_WOLFHAWK_ON_HER_OWN,
            SKILL_WOLFHAWK_MOTIVATION,
            SKILL_KRANG_SHAMANIC_RITUAL,
            SKILL_KRANG_SPIRIT_GUIDES,
            SKILL_KRANG_ARCANE_DISGUISE,
            // Tier 2 (pure data — existing CardEffect variants)
            SKILL_TOVAK_SHIELD_MASTERY,
            SKILL_TOVAK_I_FEEL_NO_PAIN,
            SKILL_GOLDYX_FLIGHT,
            SKILL_WOLFHAWK_DEADLY_AIM,
            SKILL_BRAEVALAR_THUNDERSTORM,
            SKILL_BRAEVALAR_LIGHTNING_STORM,
            SKILL_BRAEVALAR_BEGUILE,
            // Tier 3 (existing modifier types)
            SKILL_KRANG_BATTLE_HARDENED,
            SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE,
            SKILL_NOROWAS_LEADERSHIP,
            // Tier 3b (SelectCombatEnemy + misc)
            SKILL_TOVAK_RESISTANCE_BREAK,
            SKILL_WOLFHAWK_TAUNT,
            SKILL_WOLFHAWK_HAWK_EYES,
            SKILL_NOROWAS_INSPIRATION,
            SKILL_KRANG_BATTLE_FRENZY,
            // Tier 4 (custom handlers)
            SKILL_BRAEVALAR_FERAL_ALLIES,
            SKILL_BRAEVALAR_SECRET_WAYS,
            SKILL_KRANG_REGENERATE,
            SKILL_BRAEVALAR_REGENERATE,
            SKILL_WOLFHAWK_DUELING,
            // Tier A+B (custom handlers)
            SKILL_ARYTHEA_INVOCATION,
            SKILL_ARYTHEA_POLARIZATION,
            SKILL_NOROWAS_BONDS_OF_LOYALTY,
            SKILL_WOLFHAWK_KNOW_YOUR_PREY,
            SKILL_KRANG_CURSE,
            SKILL_BRAEVALAR_FORKED_LIGHTNING,
            // Batch 1 non-interactive
            SKILL_WOLFHAWK_WOLFS_HOWL,
            SKILL_KRANG_PUPPET_MASTER,
            SKILL_BRAEVALAR_SHAPESHIFT,
            // Batch 2 interactive
            SKILL_NOROWAS_PRAYER_OF_WEATHER,
            SKILL_ARYTHEA_RITUAL_OF_PAIN,
            SKILL_BRAEVALAR_NATURES_VENGEANCE,
            // Batch 3 — final 4
            SKILL_TOVAK_MANA_OVERLOAD,
            SKILL_GOLDYX_SOURCE_OPENING,
            SKILL_KRANG_MASTER_OF_CHAOS,
        ];
        for id in implemented {
            let skill = get_skill(id).unwrap_or_else(|| panic!("Missing: {}", id));
            assert!(
                skill.effect.is_some(),
                "Implemented skill {} should have an effect",
                id
            );
        }
    }

    #[test]
    fn motivations_are_once_per_round() {
        let motivations = [
            SKILL_ARYTHEA_MOTIVATION,
            SKILL_TOVAK_MOTIVATION,
            SKILL_GOLDYX_MOTIVATION,
            SKILL_NOROWAS_MOTIVATION,
            SKILL_WOLFHAWK_MOTIVATION,
        ];
        for id in motivations {
            let skill = get_skill(id).unwrap();
            assert!(skill.is_motivation, "{} should be a motivation", id);
            assert_eq!(
                skill.usage_type,
                SkillUsageType::OncePerRound,
                "{} should be OncePerRound",
                id
            );
            assert_eq!(
                skill.phase_restriction,
                SkillPhaseRestriction::NoCombat,
                "{} should be NoCombat",
                id
            );
        }
    }

    #[test]
    fn combat_skills_have_combat_restriction() {
        let combat_skills = [
            SKILL_ARYTHEA_BURNING_POWER,
            SKILL_ARYTHEA_HOT_SWORDSMANSHIP,
            SKILL_TOVAK_COLD_SWORDSMANSHIP,
            SKILL_TOVAK_NIGHT_SHARPSHOOTING,
            SKILL_GOLDYX_FREEZING_POWER,
            SKILL_NOROWAS_DAY_SHARPSHOOTING,
        ];
        for id in combat_skills {
            let skill = get_skill(id).unwrap();
            assert!(
                matches!(
                    skill.phase_restriction,
                    SkillPhaseRestriction::MeleeAttackOnly
                        | SkillPhaseRestriction::RangedSiegeOrAttack
                        | SkillPhaseRestriction::CombatOnly
                        | SkillPhaseRestriction::BlockOnly
                ),
                "{} should have a combat phase restriction, got {:?}",
                id,
                skill.phase_restriction
            );
        }
    }

    #[test]
    fn is_motivation_skill_works() {
        assert!(is_motivation_skill(SKILL_ARYTHEA_MOTIVATION));
        assert!(is_motivation_skill(SKILL_TOVAK_MOTIVATION));
        assert!(!is_motivation_skill(SKILL_ARYTHEA_DARK_PATHS));
        assert!(!is_motivation_skill("nonexistent_skill"));
    }

    #[test]
    fn passive_modifiers_correct() {
        // Secret Ways has 2 passive modifiers
        let passives = get_passive_modifiers(SKILL_BRAEVALAR_SECRET_WAYS);
        assert_eq!(passives.len(), 2, "Secret Ways should have 2 passive modifiers");

        // Feral Allies has 1 passive modifier
        let passives = get_passive_modifiers(SKILL_BRAEVALAR_FERAL_ALLIES);
        assert_eq!(passives.len(), 1, "Feral Allies should have 1 passive modifier");

        // Bonds of Loyalty has 1 passive modifier
        let passives = get_passive_modifiers(SKILL_NOROWAS_BONDS_OF_LOYALTY);
        assert_eq!(passives.len(), 1, "Bonds of Loyalty should have 1 passive modifier");

        // Non-passive skill has 0
        let passives = get_passive_modifiers(SKILL_ARYTHEA_DARK_PATHS);
        assert!(passives.is_empty());
    }

    #[test]
    fn stub_skills_have_no_effect() {
        // krang_mana_enhancement is passive-triggered, never UseSkill'd
        let stubs = [
            SKILL_KRANG_MANA_ENHANCEMENT,
        ];
        for id in stubs {
            let skill = get_skill(id).unwrap();
            assert!(
                skill.effect.is_none(),
                "Stub skill {} should have no effect",
                id
            );
        }
    }

    #[test]
    fn exported_skill_id_constants_resolve_and_match_wire_strings() {
        let cases: &[(&str, &str)] = &[
            // Arythea (10)
            (SKILL_ARYTHEA_DARK_PATHS, "arythea_dark_paths"),
            (SKILL_ARYTHEA_BURNING_POWER, "arythea_burning_power"),
            (SKILL_ARYTHEA_HOT_SWORDSMANSHIP, "arythea_hot_swordsmanship"),
            (SKILL_ARYTHEA_DARK_NEGOTIATION, "arythea_dark_negotiation"),
            (SKILL_ARYTHEA_DARK_FIRE_MAGIC, "arythea_dark_fire_magic"),
            (SKILL_ARYTHEA_POWER_OF_PAIN, "arythea_power_of_pain"),
            (SKILL_ARYTHEA_INVOCATION, "arythea_invocation"),
            (SKILL_ARYTHEA_POLARIZATION, "arythea_polarization"),
            (SKILL_ARYTHEA_MOTIVATION, "arythea_motivation"),
            (SKILL_ARYTHEA_RITUAL_OF_PAIN, "arythea_ritual_of_pain"),
            // Tovak (10)
            (SKILL_TOVAK_DOUBLE_TIME, "tovak_double_time"),
            (SKILL_TOVAK_NIGHT_SHARPSHOOTING, "tovak_night_sharpshooting"),
            (SKILL_TOVAK_COLD_SWORDSMANSHIP, "tovak_cold_swordsmanship"),
            (SKILL_TOVAK_SHIELD_MASTERY, "tovak_shield_mastery"),
            (SKILL_TOVAK_RESISTANCE_BREAK, "tovak_resistance_break"),
            (SKILL_TOVAK_I_FEEL_NO_PAIN, "tovak_i_feel_no_pain"),
            (SKILL_TOVAK_I_DONT_GIVE_A_DAMN, "tovak_i_dont_give_a_damn"),
            (SKILL_TOVAK_WHO_NEEDS_MAGIC, "tovak_who_needs_magic"),
            (SKILL_TOVAK_MOTIVATION, "tovak_motivation"),
            (SKILL_TOVAK_MANA_OVERLOAD, "tovak_mana_overload"),
            // Goldyx (10)
            (SKILL_GOLDYX_FREEZING_POWER, "goldyx_freezing_power"),
            (SKILL_GOLDYX_POTION_MAKING, "goldyx_potion_making"),
            (SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT, "goldyx_white_crystal_craft"),
            (SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT, "goldyx_green_crystal_craft"),
            (SKILL_GOLDYX_RED_CRYSTAL_CRAFT, "goldyx_red_crystal_craft"),
            (SKILL_GOLDYX_GLITTERING_FORTUNE, "goldyx_glittering_fortune"),
            (SKILL_GOLDYX_FLIGHT, "goldyx_flight"),
            (SKILL_GOLDYX_UNIVERSAL_POWER, "goldyx_universal_power"),
            (SKILL_GOLDYX_MOTIVATION, "goldyx_motivation"),
            (SKILL_GOLDYX_SOURCE_OPENING, "goldyx_source_opening"),
            // Norowas (10)
            (SKILL_NOROWAS_FORWARD_MARCH, "norowas_forward_march"),
            (SKILL_NOROWAS_DAY_SHARPSHOOTING, "norowas_day_sharpshooting"),
            (SKILL_NOROWAS_INSPIRATION, "norowas_inspiration"),
            (SKILL_NOROWAS_BRIGHT_NEGOTIATION, "norowas_bright_negotiation"),
            (SKILL_NOROWAS_LEAVES_IN_THE_WIND, "norowas_leaves_in_the_wind"),
            (SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS, "norowas_whispers_in_the_treetops"),
            (SKILL_NOROWAS_LEADERSHIP, "norowas_leadership"),
            (SKILL_NOROWAS_BONDS_OF_LOYALTY, "norowas_bonds_of_loyalty"),
            (SKILL_NOROWAS_MOTIVATION, "norowas_motivation"),
            (SKILL_NOROWAS_PRAYER_OF_WEATHER, "norowas_prayer_of_weather"),
            // Wolfhawk (10)
            (SKILL_WOLFHAWK_REFRESHING_BATH, "wolfhawk_refreshing_bath"),
            (SKILL_WOLFHAWK_REFRESHING_BREEZE, "wolfhawk_refreshing_breeze"),
            (SKILL_WOLFHAWK_HAWK_EYES, "wolfhawk_hawk_eyes"),
            (SKILL_WOLFHAWK_ON_HER_OWN, "wolfhawk_on_her_own"),
            (SKILL_WOLFHAWK_DEADLY_AIM, "wolfhawk_deadly_aim"),
            (SKILL_WOLFHAWK_KNOW_YOUR_PREY, "wolfhawk_know_your_prey"),
            (SKILL_WOLFHAWK_TAUNT, "wolfhawk_taunt"),
            (SKILL_WOLFHAWK_DUELING, "wolfhawk_dueling"),
            (SKILL_WOLFHAWK_MOTIVATION, "wolfhawk_motivation"),
            (SKILL_WOLFHAWK_WOLFS_HOWL, "wolfhawk_wolfs_howl"),
            // Krang (10)
            (SKILL_KRANG_SPIRIT_GUIDES, "krang_spirit_guides"),
            (SKILL_KRANG_BATTLE_HARDENED, "krang_battle_hardened"),
            (SKILL_KRANG_BATTLE_FRENZY, "krang_battle_frenzy"),
            (SKILL_KRANG_SHAMANIC_RITUAL, "krang_shamanic_ritual"),
            (SKILL_KRANG_REGENERATE, "krang_regenerate"),
            (SKILL_KRANG_ARCANE_DISGUISE, "krang_arcane_disguise"),
            (SKILL_KRANG_PUPPET_MASTER, "krang_puppet_master"),
            (SKILL_KRANG_MASTER_OF_CHAOS, "krang_master_of_chaos"),
            (SKILL_KRANG_CURSE, "krang_curse"),
            (SKILL_KRANG_MANA_ENHANCEMENT, "krang_mana_enhancement"),
            // Braevalar (10)
            (SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, "braevalar_elemental_resistance"),
            (SKILL_BRAEVALAR_FERAL_ALLIES, "braevalar_feral_allies"),
            (SKILL_BRAEVALAR_THUNDERSTORM, "braevalar_thunderstorm"),
            (SKILL_BRAEVALAR_LIGHTNING_STORM, "braevalar_lightning_storm"),
            (SKILL_BRAEVALAR_BEGUILE, "braevalar_beguile"),
            (SKILL_BRAEVALAR_FORKED_LIGHTNING, "braevalar_forked_lightning"),
            (SKILL_BRAEVALAR_SHAPESHIFT, "braevalar_shapeshift"),
            (SKILL_BRAEVALAR_SECRET_WAYS, "braevalar_secret_ways"),
            (SKILL_BRAEVALAR_REGENERATE, "braevalar_regenerate"),
            (SKILL_BRAEVALAR_NATURES_VENGEANCE, "braevalar_natures_vengeance"),
        ];
        let all_hero_skills: Vec<&str> = crate::heroes::ALL_HEROES
            .iter()
            .flat_map(|&hero| get_hero_skill_ids(hero).iter().copied())
            .collect();
        assert_eq!(cases.len(), 70);
        assert_eq!(
            all_hero_skills.len(),
            cases.len(),
            "pinned wire-string table must cover every hero skill"
        );
        for (idx, &(constant, expected_wire)) in cases.iter().enumerate() {
            assert_eq!(constant, expected_wire);
            assert_eq!(
                all_hero_skills[idx], expected_wire,
                "canonical hero skill slice order drifted at index {idx}"
            );
            let def = get_skill(constant)
                .unwrap_or_else(|| panic!("exported skill constant '{constant}' did not resolve"));
            assert_eq!(def.id, expected_wire);
        }
    }

    #[test]
    fn all_70_skills_have_exact_non_broken_descriptions() {
        let expected: &[(&str, &str)] = &[
            // Arythea (10)
            (SKILL_ARYTHEA_DARK_PATHS, "Move 1 (Day) or Move 2 (Night/Underground)"),
            (SKILL_ARYTHEA_BURNING_POWER, "Siege Attack 1 OR Siege Attack 1 Fire"),
            (SKILL_ARYTHEA_HOT_SWORDSMANSHIP, "Attack 2 OR Attack 2 Fire"),
            (SKILL_ARYTHEA_DARK_NEGOTIATION, "Influence 2 (Day) or Influence 3 (Night/Underground)"),
            (SKILL_ARYTHEA_DARK_FIRE_MAGIC, "Red Crystal, (Red Mana 1 OR Black Mana 1)"),
            (SKILL_ARYTHEA_POWER_OF_PAIN, "Wounds playable sideways as 2"),
            (SKILL_ARYTHEA_INVOCATION, "Discard a card for White/Green mana, or throw away a Wound for Red/Black mana"),
            (SKILL_ARYTHEA_POLARIZATION, "Convert 1 mana to opposite color (Day: Black to basic, no Spells; Night: Gold to Black)"),
            (SKILL_ARYTHEA_MOTIVATION, "Draw 2, Red Mana 1 if lowest Fame"),
            (SKILL_ARYTHEA_RITUAL_OF_PAIN, "Throw away up to 2 Wounds; place in center (returner plays Wounds sideways as 3)"),
            // Tovak (10)
            (SKILL_TOVAK_DOUBLE_TIME, "Move 2 (Day) or Move 1 (Night)"),
            (SKILL_TOVAK_NIGHT_SHARPSHOOTING, "Ranged Attack 1 (Day) or Ranged Attack 2 (Night/Underground)"),
            (SKILL_TOVAK_COLD_SWORDSMANSHIP, "Attack 2 OR Attack 2 Ice"),
            (SKILL_TOVAK_SHIELD_MASTERY, "Block 3 OR Block 2 Fire OR Block 2 Ice"),
            (SKILL_TOVAK_RESISTANCE_BREAK, "Enemy Armor -1 per resistance (min 1, not Arcane Immune)"),
            (SKILL_TOVAK_I_FEEL_NO_PAIN, "Discard Wound → Draw 1"),
            (SKILL_TOVAK_I_DONT_GIVE_A_DAMN, "Play cards sideways as 2 (or 3 for Advanced Actions, Spells, Artifacts)"),
            (SKILL_TOVAK_WHO_NEEDS_MAGIC, "Play cards sideways as 2 (or 3 without using Source dice)"),
            (SKILL_TOVAK_MOTIVATION, "Draw 2, Blue Mana 1 if lowest Fame"),
            (SKILL_TOVAK_MANA_OVERLOAD, "Gain 1 non-Gold mana; place in center (+4 to next matching powered card)"),
            // Goldyx (10)
            (SKILL_GOLDYX_FREEZING_POWER, "Siege Attack 1 OR Siege Attack 1 Ice"),
            (SKILL_GOLDYX_POTION_MAKING, "Healing 2"),
            (SKILL_GOLDYX_WHITE_CRYSTAL_CRAFT, "Blue Crystal, White Mana 1"),
            (SKILL_GOLDYX_GREEN_CRYSTAL_CRAFT, "Blue Crystal, Green Mana 1"),
            (SKILL_GOLDYX_RED_CRYSTAL_CRAFT, "Blue Crystal, Red Mana 1"),
            (SKILL_GOLDYX_GLITTERING_FORTUNE, "Influence 1 per crystal color"),
            (SKILL_GOLDYX_FLIGHT, "All terrain cost 0, Ignore provocation, Move 1 OR All terrain cost 1, Ignore provocation, Move 2"),
            (SKILL_GOLDYX_UNIVERSAL_POWER, "Spend 1 mana: play cards sideways as 3 (4 if card matches color)"),
            (SKILL_GOLDYX_MOTIVATION, "Draw 2, Green Mana 1 if lowest Fame"),
            (SKILL_GOLDYX_SOURCE_OPENING, "Optionally reroll a Source die; place in center (returner gets +1 Source die)"),
            // Norowas (10)
            (SKILL_NOROWAS_FORWARD_MARCH, "Move 1 per Ready unwounded unit (max 3)"),
            (SKILL_NOROWAS_DAY_SHARPSHOOTING, "Ranged Attack 2 (Day) or Ranged Attack 1 (Night/Underground)"),
            (SKILL_NOROWAS_INSPIRATION, "Ready unit OR Heal unit"),
            (SKILL_NOROWAS_BRIGHT_NEGOTIATION, "Influence 3 (Day) or Influence 2 (Night/Underground)"),
            (SKILL_NOROWAS_LEAVES_IN_THE_WIND, "Green Crystal, White Mana 1"),
            (SKILL_NOROWAS_WHISPERS_IN_THE_TREETOPS, "White Crystal, Green Mana 1"),
            (SKILL_NOROWAS_LEADERSHIP, "Units Block +3 this turn OR Units Attack +2 this turn OR Units Ranged Attack +1 this turn"),
            (SKILL_NOROWAS_BONDS_OF_LOYALTY, "Extra command slot and -5 Influence unit recruit discount (passive)"),
            (SKILL_NOROWAS_MOTIVATION, "Draw 2, White Mana 1 if lowest Fame"),
            (SKILL_NOROWAS_PRAYER_OF_WEATHER, "Terrain costs -2 (min 1) this turn; place in center (returner gets -1)"),
            // Wolfhawk (10)
            (SKILL_WOLFHAWK_REFRESHING_BATH, "Healing 1, Blue Crystal"),
            (SKILL_WOLFHAWK_REFRESHING_BREEZE, "Healing 1, White Crystal"),
            (SKILL_WOLFHAWK_HAWK_EYES, "Move 1, Reveal garrisons at distance 2 (Day) or Explore cost -1 (Night/Underground)"),
            (SKILL_WOLFHAWK_ON_HER_OWN, "Influence 3 (if no unit recruited this turn) or Influence 1"),
            (SKILL_WOLFHAWK_DEADLY_AIM, "Ranged Attack 1 (Ranged/Siege phase) or Attack 2 (Attack phase)"),
            (SKILL_WOLFHAWK_KNOW_YOUR_PREY, "Remove an enemy ability, resistance, or elemental attack property"),
            (SKILL_WOLFHAWK_TAUNT, "Enemy Attack -1 OR Enemy Attack +2, Enemy Armor -2 (min 1)"),
            (SKILL_WOLFHAWK_DUELING, "Block 1; +1 Attack vs target enemy (+1 Fame if defeated without units)"),
            (SKILL_WOLFHAWK_MOTIVATION, "Draw 2, Fame 1 if lowest Fame"),
            (SKILL_WOLFHAWK_WOLFS_HOWL, "Play cards sideways as 4 + empty command slots"),
            // Krang (10)
            (SKILL_KRANG_SPIRIT_GUIDES, "Move 1, Block +1"),
            (SKILL_KRANG_BATTLE_HARDENED, "Reduce Physical damage by 2 OR Reduce Fire/Ice/ColdFire damage by 1"),
            (SKILL_KRANG_BATTLE_FRENZY, "Attack 2 OR Attack 4 (flips face-down)"),
            (SKILL_KRANG_SHAMANIC_RITUAL, "Red Mana 1 OR Blue Mana 1 OR Green Mana 1 OR White Mana 1 OR Gold Mana 1 OR Black Mana 1"),
            (SKILL_KRANG_REGENERATE, "Pay 1 mana to cure a Wound (draw 1 if Red/Gold mana or strictly lowest Fame in multiplayer)"),
            (SKILL_KRANG_ARCANE_DISGUISE, "Influence 2 OR Ignore reputation"),
            (SKILL_KRANG_PUPPET_MASTER, "Use a defeated enemy as Attack or Block"),
            (SKILL_KRANG_MASTER_OF_CHAOS, "Rotate chaos shield clockwise for a color-based effect"),
            (SKILL_KRANG_CURSE, "Enemy Attack -1 (min 0), or Armor -1 (min 1, not Arcane Immune)"),
            (SKILL_KRANG_MANA_ENHANCEMENT, "When spending basic mana, gain that crystal; place in center (returner gains 1 mana)"),
            // Braevalar (10)
            (SKILL_BRAEVALAR_ELEMENTAL_RESISTANCE, "Reduce Fire/Ice damage by 2 OR Reduce Physical/ColdFire damage by 1"),
            (SKILL_BRAEVALAR_FERAL_ALLIES, "Attack 1 OR Enemy Attack -1 (passive: Explore cost -1)"),
            (SKILL_BRAEVALAR_THUNDERSTORM, "(Green Mana 1 OR Blue Mana 1), (Green Mana 1 OR White Mana 1)"),
            (SKILL_BRAEVALAR_LIGHTNING_STORM, "(Blue Mana 1 OR Green Mana 1), (Blue Mana 1 OR Red Mana 1)"),
            (SKILL_BRAEVALAR_BEGUILE, "Influence 4 (Magical Glade) or Influence 2 (fortified site) or Influence 3"),
            (SKILL_BRAEVALAR_FORKED_LIGHTNING, "Ranged ColdFire Attack 1 against up to 3 different enemies"),
            (SKILL_BRAEVALAR_SHAPESHIFT, "Select a Basic Action card's target type (transformation not yet implemented)"),
            (SKILL_BRAEVALAR_SECRET_WAYS, "Move 1; pay Blue mana for Lakes at cost 2 (passive: Mountains cost 5, safe)"),
            (SKILL_BRAEVALAR_REGENERATE, "Pay 1 mana to cure a Wound (draw 1 if Green/Gold mana or strictly lowest Fame in multiplayer)"),
            (SKILL_BRAEVALAR_NATURES_VENGEANCE, "Enemy Attack -1 and Cumbersome; place in center (+1 enemy Attack to others)"),
        ];

        let all_hero_skills: Vec<&str> = crate::heroes::ALL_HEROES
            .iter()
            .flat_map(|&hero| get_hero_skill_ids(hero).iter().copied())
            .collect();
        assert_eq!(all_hero_skills.len(), 70);
        assert_eq!(expected.len(), all_hero_skills.len());

        for (idx, &(id, expected_desc)) in expected.iter().enumerate() {
            assert_eq!(
                all_hero_skills[idx], id,
                "canonical hero skill order drifted at index {idx}"
            );
            let actual = get_skill_description(id)
                .unwrap_or_else(|| panic!("get_skill_description({id}) returned None"));
            assert_eq!(
                actual, expected_desc,
                "get_skill_description({id}) mismatch"
            );
            for broken in ["Move 0", "Influence 0", "Target enemy"] {
                assert!(
                    !actual.contains(broken),
                    "get_skill_description({id}) contained broken fallback '{broken}': {actual}"
                );
            }
        }
        assert!(get_skill_description("nonexistent_skill").is_none());
    }
}
