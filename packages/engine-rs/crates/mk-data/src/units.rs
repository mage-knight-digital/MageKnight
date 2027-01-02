//! Static unit definitions for all base game units.
//!
//! Each unit is a `&'static UnitDefinition` returned by `get_unit(id)`.
//! Uses compile-time constants for zero-allocation lookups.

use mk_types::enums::{
    BasicManaColor, CombatType, Element, ManaColor, RecruitSite, ResistanceElement, Terrain,
};
use mk_types::pending::SelectEnemyTemplate;

// =============================================================================
// Ability types
// =============================================================================

/// A unit ability that can be activated.
///
/// Complex abilities (cancel attack, coordinated fire, etc.) are represented
/// as `Other` and not yet activatable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitAbility {
    Attack { value: u32, element: Element },
    Block { value: u32, element: Element },
    RangedAttack { value: u32, element: Element },
    SiegeAttack { value: u32, element: Element },
    Move { value: u32 },
    Influence { value: u32 },
    Heal { value: u32 },
    /// Gain a mana token of the specified color (e.g., Herbalist green mana).
    GainMana { color: BasicManaColor },
    /// Gain a crystal of the specified color (e.g., Illusionists white crystal).
    GainCrystal { color: BasicManaColor },
    /// Gain both a mana token and a crystal (e.g., Fire/Ice Mages).
    GainManaAndCrystal { color: BasicManaColor },
    /// Attack with a reputation cost (Thugs).
    AttackWithRepCost { value: u32, element: Element, rep_change: i8 },
    /// Influence with a reputation cost (Thugs).
    InfluenceWithRepCost { value: u32, rep_change: i8 },
    /// Influence with a reputation change when used during site interaction (Heroes).
    InfluenceWithInteractionRep { value: u32, rep_change: i8 },
    /// Choose: gain move or influence (Magic Familiars). Creates pending choice.
    MoveOrInfluence { value: u32 },
    /// Attack (in Attack phase) or Block (in Block phase), then wound self (Utem Swordsmen). Creates pending choice.
    AttackOrBlockWoundSelf { value: u32, element: Element },
    /// Ready a spent unit at or below max_level (Herbalist).
    ReadyUnit { max_level: u8 },
    /// Grant Physical/Fire/Ice resistances to all units for the turn (Altem Guardians).
    GrantAllResistances,
    /// Select a combat enemy and apply template effects (cancel, weaken, freeze, etc.).
    SelectCombatEnemy(SelectEnemyTemplate),
    /// Ranged attack + unit attack bonus modifier (Shocktroops coordinated fire).
    CoordinatedFire { ranged_value: u32, element: Element, unit_attack_bonus: i32 },
    /// Move + terrain cost reductions (Foresters).
    MoveWithTerrainReduction {
        move_value: u32,
        /// (terrain, cost_change, minimum_cost) — cost_change is negative for reductions.
        terrain_reductions: &'static [(Terrain, i32, u32)],
    },
    /// Gain N mana tokens with sequential color choices (Altem Mages ability 1).
    GainManaChoose { count: u32 },
    /// ColdFire Attack/Block with optional mana scaling (Altem Mages ability 2).
    AltemMagesColdFire { base: u32, blue_value: u32, red_value: u32, both_value: u32 },
    /// Choose: transform attacks to ColdFire or add Siege. Costs black mana (handled in handler).
    AltemMagesAttackModifier,
    /// Peek at a face-down token within distance or top of enemy draw pile.
    /// If that enemy is defeated this turn, gain bonus fame (Scouts).
    ScoutPeek { distance: u32, fame_bonus: u32 },
    /// Move + allow exploring tiles at distance 2 instead of 1 (Scouts).
    MoveWithExtendedExplore { move_value: u32 },
    /// Complex ability not yet modeled.
    Other { description: &'static str },
}

/// Canonical primary stat effect produced by a [`UnitAbility`].
///
/// Exhaustive over all `UnitAbility` variants so adding a new ability forces
/// explicit classification in one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitAbilityStatEffect {
    Attack {
        value: u32,
        combat_type: CombatType,
        element: Element,
    },
    Block {
        value: u32,
        element: Element,
    },
    Move { value: u32 },
    Influence { value: u32 },
    Heal { value: u32 },
    /// Choice or mana-scaled combat ability with an optimistic upper-bound attack
    /// for combat search pruning, not a fixed unconditional headline stat.
    OptimisticAttack { max_value: u32 },
    /// Utility, choice, or unmodeled ability with no primary stat effect.
    None,
}

impl UnitAbilityStatEffect {
    /// Optimistic upper-bound attack value for combat search pruning.
    pub fn max_attack(self) -> u32 {
        match self {
            Self::Attack { value, .. } => value,
            Self::OptimisticAttack { max_value } => max_value,
            Self::Block { .. }
            | Self::Move { .. }
            | Self::Influence { .. }
            | Self::Heal { .. }
            | Self::None => 0,
        }
    }
}

impl UnitAbility {
    /// Canonical primary stat effect produced by this ability.
    pub fn stat_effect(&self) -> UnitAbilityStatEffect {
        match *self {
            Self::Attack { value, element }
            | Self::AttackWithRepCost { value, element, .. } => UnitAbilityStatEffect::Attack {
                value,
                combat_type: CombatType::Melee,
                element,
            },
            Self::RangedAttack { value, element } => UnitAbilityStatEffect::Attack {
                value,
                combat_type: CombatType::Ranged,
                element,
            },
            Self::CoordinatedFire {
                ranged_value,
                element,
                ..
            } => UnitAbilityStatEffect::Attack {
                value: ranged_value,
                combat_type: CombatType::Ranged,
                element,
            },
            Self::SiegeAttack { value, element } => UnitAbilityStatEffect::Attack {
                value,
                combat_type: CombatType::Siege,
                element,
            },
            Self::Block { value, element } => UnitAbilityStatEffect::Block { value, element },
            Self::Move { value }
            | Self::MoveWithTerrainReduction {
                move_value: value, ..
            }
            | Self::MoveWithExtendedExplore { move_value: value } => {
                UnitAbilityStatEffect::Move { value }
            }
            Self::Influence { value }
            | Self::InfluenceWithRepCost { value, .. }
            | Self::InfluenceWithInteractionRep { value, .. } => {
                UnitAbilityStatEffect::Influence { value }
            }
            Self::Heal { value } => UnitAbilityStatEffect::Heal { value },
            Self::AttackOrBlockWoundSelf { value, .. } => {
                UnitAbilityStatEffect::OptimisticAttack { max_value: value }
            }
            Self::AltemMagesColdFire {
                base,
                blue_value,
                red_value,
                both_value,
            } => UnitAbilityStatEffect::OptimisticAttack {
                max_value: base.max(blue_value).max(red_value).max(both_value),
            },
            Self::SelectCombatEnemy(t) => {
                if t.bundled_ranged_attack > 0 {
                    UnitAbilityStatEffect::OptimisticAttack {
                        max_value: t.bundled_ranged_attack,
                    }
                } else {
                    UnitAbilityStatEffect::None
                }
            }
            Self::GainMana { .. }
            | Self::GainCrystal { .. }
            | Self::GainManaAndCrystal { .. }
            | Self::MoveOrInfluence { .. }
            | Self::ReadyUnit { .. }
            | Self::GrantAllResistances
            | Self::GainManaChoose { .. }
            | Self::AltemMagesAttackModifier
            | Self::ScoutPeek { .. }
            | Self::Other { .. } => UnitAbilityStatEffect::None,
        }
    }

    /// Human-readable description for event logging (e.g. "Attack 3 Fire", "Move 2").
    ///
    /// Kept as a single total exhaustive match rather than delegating through
    /// `UnitAbilityStatEffect`, because custom labels (`CoordinatedFire`) and
    /// stat suffixes would otherwise need a partial `Option`-returning base
    /// formatter with a runtime panic guard or a duplicate stat enum;
    /// `all_31_units_ability_descriptions_are_pinned` pins every unit slot.
    pub fn describe(&self) -> String {
        fn color(c: &BasicManaColor) -> &str {
            match c {
                BasicManaColor::White => "White",
                BasicManaColor::Blue => "Blue",
                BasicManaColor::Red => "Red",
                BasicManaColor::Green => "Green",
            }
        }
        match self {
            Self::Attack { value, element } => format!("Attack {} {}", value, element.label()),
            Self::Block { value, element } => format!("Block {} {}", value, element.label()),
            Self::RangedAttack { value, element } => format!("Ranged Attack {} {}", value, element.label()),
            Self::SiegeAttack { value, element } => format!("Siege Attack {} {}", value, element.label()),
            Self::Move { value } => format!("Move {}", value),
            Self::Influence { value } => format!("Influence {}", value),
            Self::Heal { value } => format!("Heal {}", value),
            Self::GainMana { color: c } => format!("Gain {} Mana", color(c)),
            Self::GainCrystal { color: c } => format!("Gain {} Crystal", color(c)),
            Self::GainManaAndCrystal { color: c } => format!("Gain {} Mana + Crystal", color(c)),
            Self::AttackWithRepCost { value, element, rep_change } => {
                format!("Attack {} {} (Rep {})", value, element.label(), rep_change)
            }
            Self::InfluenceWithRepCost { value, rep_change } => {
                format!("Influence {} (Rep {})", value, rep_change)
            }
            Self::InfluenceWithInteractionRep { value, rep_change } => {
                format!("Influence {} (Rep {:+} in interaction)", value, rep_change)
            }
            Self::MoveOrInfluence { value } => format!("Move or Influence {}", value),
            Self::AttackOrBlockWoundSelf { value, element } => {
                format!("Attack/Block {} {} (wound self)", value, element.label())
            }
            Self::ReadyUnit { max_level } => format!("Ready Unit (level ≤{})", max_level),
            Self::GrantAllResistances => "Grant All Resistances".into(),
            Self::SelectCombatEnemy(_) => "Select Combat Enemy".into(),
            Self::CoordinatedFire { ranged_value, element, .. } => {
                format!("Coordinated Fire {} {}", ranged_value, element.label())
            }
            Self::MoveWithTerrainReduction { move_value, .. } => {
                format!("Move {} + Terrain Reduction", move_value)
            }
            Self::GainManaChoose { count } => format!("Choose {} Mana", count),
            Self::AltemMagesColdFire { base, .. } => format!("ColdFire Attack/Block {}", base),
            Self::AltemMagesAttackModifier => "Attack Modifier (ColdFire/Siege)".into(),
            Self::ScoutPeek { distance, fame_bonus } => {
                format!("Scout (range {}, +{} fame)", distance, fame_bonus)
            }
            Self::MoveWithExtendedExplore { move_value } => {
                format!("Move {} + Extended Explore", move_value)
            }
            Self::Other { description } => description.to_string(),
        }
    }
}

/// Bonus applied to a unit ability when the unit holds a matching `mana_token`
/// (Magic Familiars: +2 Attack Red, +3 Block Blue, +2 Move/Influence White, +1 Heal Green).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitManaTokenBonus {
    pub color: BasicManaColor,
    pub amount: u32,
}

/// An ability slot on a unit — the ability itself plus optional mana cost and token bonus.
#[derive(Debug, Clone, Copy)]
pub struct UnitAbilitySlot {
    pub ability: UnitAbility,
    pub mana_cost: Option<BasicManaColor>,
    pub token_bonus: Option<UnitManaTokenBonus>,
}

impl UnitAbilitySlot {
    const fn free(ability: UnitAbility) -> Self {
        Self { ability, mana_cost: None, token_bonus: None }
    }
    const fn costed(ability: UnitAbility, color: BasicManaColor) -> Self {
        Self { ability, mana_cost: Some(color), token_bonus: None }
    }
    const fn with_token_bonus(ability: UnitAbility, color: BasicManaColor, amount: u32) -> Self {
        Self {
            ability,
            mana_cost: None,
            token_bonus: Some(UnitManaTokenBonus { color, amount }),
        }
    }

    /// Extra ability value granted when `mana_token_color` matches `self.token_bonus`.
    pub fn token_bonus_for(&self, mana_token_color: Option<ManaColor>) -> u32 {
        match (self.token_bonus, mana_token_color) {
            (Some(bonus), Some(color)) if color == ManaColor::from(bonus.color) => bonus.amount,
            _ => 0,
        }
    }

    /// Effective [`UnitAbility`] with any matching `mana_token_color` bonus applied.
    pub fn effective_ability(&self, mana_token_color: Option<ManaColor>) -> UnitAbility {
        let bonus = self.token_bonus_for(mana_token_color);
        if bonus == 0 {
            return self.ability;
        }
        match self.ability {
            UnitAbility::Attack { value, element } => UnitAbility::Attack {
                value: value + bonus,
                element,
            },
            UnitAbility::Block { value, element } => UnitAbility::Block {
                value: value + bonus,
                element,
            },
            UnitAbility::RangedAttack { value, element } => UnitAbility::RangedAttack {
                value: value + bonus,
                element,
            },
            UnitAbility::SiegeAttack { value, element } => UnitAbility::SiegeAttack {
                value: value + bonus,
                element,
            },
            UnitAbility::Move { value } => UnitAbility::Move {
                value: value + bonus,
            },
            UnitAbility::Influence { value } => UnitAbility::Influence {
                value: value + bonus,
            },
            UnitAbility::Heal { value } => UnitAbility::Heal {
                value: value + bonus,
            },
            UnitAbility::MoveOrInfluence { value } => UnitAbility::MoveOrInfluence {
                value: value + bonus,
            },
            other => other,
        }
    }
}

// =============================================================================
// Types
// =============================================================================

/// Complete static unit definition.
#[derive(Debug)]
pub struct UnitDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub level: u8,
    pub influence_cost: u32,
    pub armor: u32,
    pub resistances: &'static [ResistanceElement],
    pub recruit_sites: &'static [RecruitSite],
    pub copies: u32,
    /// Thugs: reputation modifier is reversed.
    pub reversed_reputation: bool,
    /// Magic Familiars: cannot be recruited for free.
    pub restricted_from_free_recruit: bool,
    /// Magic Familiars: recruiting requires paying 1 basic mana placed as a persistent token.
    pub requires_mana_to_recruit: bool,
    /// Hero units (hero_blue, hero_red, hero_green, hero_white).
    pub is_hero: bool,
    /// Unit abilities (activatable slots).
    pub abilities: &'static [UnitAbilitySlot],
}

impl UnitDefinition {
    /// Whether recruiting this unit requires paying 1 basic mana (placed as a
    /// persistent token on the unit card — Magic Familiars).
    pub const fn requires_mana_to_recruit(&self) -> bool {
        self.requires_mana_to_recruit
    }
}

// =============================================================================
// Ability constants — helpers for conciseness
// =============================================================================

const fn atk(value: u32, element: Element) -> UnitAbility { UnitAbility::Attack { value, element } }
const fn blk(value: u32, element: Element) -> UnitAbility { UnitAbility::Block { value, element } }
const fn rng(value: u32, element: Element) -> UnitAbility { UnitAbility::RangedAttack { value, element } }
const fn siege(value: u32, element: Element) -> UnitAbility { UnitAbility::SiegeAttack { value, element } }
const fn mov(value: u32) -> UnitAbility { UnitAbility::Move { value } }
const fn inf(value: u32) -> UnitAbility { UnitAbility::Influence { value } }
const fn inf_interaction_rep(value: u32, rep_change: i8) -> UnitAbility {
    UnitAbility::InfluenceWithInteractionRep { value, rep_change }
}
const fn heal(value: u32) -> UnitAbility { UnitAbility::Heal { value } }


const P: Element = Element::Physical;
const F: Element = Element::Fire;
const I: Element = Element::Ice;
const CF: Element = Element::ColdFire;

const RP: ResistanceElement = ResistanceElement::Physical;
const RF: ResistanceElement = ResistanceElement::Fire;
const RI: ResistanceElement = ResistanceElement::Ice;

// =============================================================================
// SelectCombatEnemy templates (10 const values)
// =============================================================================

/// Illusionists: cancel attack (white mana). Excludes fortified + arcane immune.
const CANCEL_ATTACK_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: true,
    exclude_arcane_immune: true,
    exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: true,
    armor_change: 0, armor_minimum: 0,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    fortified_armor_change: None,
    nullify_fortified: false, remove_resistances: false, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Shocktroops: weaken (armor -1 min 1, attack -1 min 0).
const WEAKEN_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: false,
    armor_change: -1, armor_minimum: 1,
    attack_change: -1, attack_minimum: 0,
    single_attack_only: false,
    fortified_armor_change: None,
    nullify_fortified: false, remove_resistances: false, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Shocktroops: taunt (attack -3 min 0, damage redirect).
const TAUNT_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: false,
    armor_change: 0, armor_minimum: 0,
    attack_change: -3, attack_minimum: 0,
    single_attack_only: false,
    nullify_fortified: false, remove_resistances: false,
    fortified_armor_change: None,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    remove_fire_resistance: false,
    damage_redirect_from_unit: true, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Sorcerers: strip fortification + ranged 3 (white mana).
const STRIP_FORT_RANGED_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: false,
    armor_change: 0, armor_minimum: 0, fortified_armor_change: None,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    nullify_fortified: true, remove_resistances: false, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 3,
    armor_per_resistance: false,
};

/// Sorcerers: strip resistances + ranged 3 (green mana).
const STRIP_RESIST_RANGED_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: false,
    armor_change: 0, armor_minimum: 0, fortified_armor_change: None,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    nullify_fortified: false, remove_resistances: true, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 3,
    armor_per_resistance: false,
};

/// Amotep Freezers: freeze (skip attack + armor -3 min 1, blue mana).
/// Excludes ice-resistant enemies.
const FREEZE_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: Some(ResistanceElement::Ice),
    skip_attack: true,
    armor_change: -3, armor_minimum: 1,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    fortified_armor_change: None,
    nullify_fortified: false, remove_resistances: false, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Delphana Masters: cancel (blue mana). Excludes arcane immune + ice resistant.
const DELPHANA_CANCEL_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: true, exclude_summoners: false,
    exclude_resistance: Some(ResistanceElement::Ice),
    skip_attack: true,
    armor_change: 0, armor_minimum: 0,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    fortified_armor_change: None,
    nullify_fortified: false, remove_resistances: false, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Delphana Masters: destroy if blocked (red mana). Excludes arcane immune + fire resistant.
const DESTROY_IF_BLOCKED_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: true, exclude_summoners: false,
    exclude_resistance: Some(ResistanceElement::Fire),
    skip_attack: false,
    armor_change: 0, armor_minimum: 0,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    nullify_fortified: false, remove_resistances: false,
    fortified_armor_change: None,
    defeat_if_blocked: true, defeat: false, nullify_all_attack_abilities: false,
    remove_fire_resistance: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Delphana Masters: armor -5 (green mana).
const ARMOR_MINUS_5_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: false,
    armor_change: -5, armor_minimum: 1,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    fortified_armor_change: None,
    nullify_fortified: false, remove_resistances: false, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

/// Delphana Masters: strip defenses (white mana). Nullify fortified + remove resistances.
const STRIP_DEFENSES_TEMPLATE: SelectEnemyTemplate = SelectEnemyTemplate {
    exclude_fortified: false, exclude_arcane_immune: false, exclude_summoners: false,
    exclude_resistance: None,
    skip_attack: false,
    armor_change: 0, armor_minimum: 0,
    attack_change: 0, attack_minimum: 0,
    single_attack_only: false,
    fortified_armor_change: None,
    nullify_fortified: true, remove_resistances: true, remove_fire_resistance: false,
    defeat_if_blocked: false, defeat: false, nullify_all_attack_abilities: false,
    damage_redirect_from_unit: false, bundled_ranged_attack: 0,
    armor_per_resistance: false,
};

// =============================================================================
// Regular units (Level 1-2) — 15 entries
// =============================================================================

static PEASANTS: UnitDefinition = UnitDefinition {
    id: UNIT_PEASANTS, name: "Peasants", level: 1, influence_cost: 4, armor: 3, resistances: &[],
    recruit_sites: &[RecruitSite::Village],
    copies: 3, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(2, P)),
        UnitAbilitySlot::free(blk(2, P)),
        UnitAbilitySlot::free(inf(2)),
        UnitAbilitySlot::free(mov(2)),
    ],
};

static FORESTERS: UnitDefinition = UnitDefinition {
    id: UNIT_FORESTERS, name: "Foresters", level: 1, influence_cost: 5, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Village],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::free(UnitAbility::MoveWithTerrainReduction {
            move_value: 2,
            terrain_reductions: &[
                (Terrain::Forest, -1, 0),
                (Terrain::Hills, -1, 0),
                (Terrain::Swamp, -1, 0),
            ],
        }),
    ],
};

static HERBALIST: UnitDefinition = UnitDefinition {
    id: UNIT_HERBALIST, name: "Herbalist", level: 1, influence_cost: 3, armor: 2, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Monastery],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::costed(heal(2), BasicManaColor::Green),
        UnitAbilitySlot::free(UnitAbility::ReadyUnit { max_level: 2 }),
        UnitAbilitySlot::free(UnitAbility::GainMana { color: BasicManaColor::Green }),
    ],
};

static SCOUTS: UnitDefinition = UnitDefinition {
    id: UNIT_SCOUTS, name: "Scouts", level: 1, influence_cost: 4, armor: 2, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep, RecruitSite::MageTower, RecruitSite::Monastery, RecruitSite::City],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(siege(1, P)),
        UnitAbilitySlot::free(UnitAbility::ScoutPeek { distance: 3, fame_bonus: 1 }),
        UnitAbilitySlot::free(UnitAbility::MoveWithExtendedExplore { move_value: 2 }),
    ],
};

static THUGS: UnitDefinition = UnitDefinition {
    id: UNIT_THUGS, name: "Thugs", level: 1, influence_cost: 5, armor: 5, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep],
    copies: 2, reversed_reputation: true, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::free(UnitAbility::AttackWithRepCost { value: 3, element: P, rep_change: -1 }),
        UnitAbilitySlot::free(UnitAbility::InfluenceWithRepCost { value: 4, rep_change: -1 }),
    ],
};

static UTEM_CROSSBOWMEN: UnitDefinition = UnitDefinition {
    id: UNIT_UTEM_CROSSBOWMEN, name: "Utem Crossbowmen", level: 2, influence_cost: 6, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, P)),
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::free(rng(2, P)),
    ],
};

static UTEM_GUARDSMEN: UnitDefinition = UnitDefinition {
    id: UNIT_UTEM_GUARDSMEN, name: "Utem Guardsmen", level: 2, influence_cost: 5, armor: 5, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(2, P)),
        UnitAbilitySlot::free(blk(4, P)),
    ],
};

static UTEM_SWORDSMEN: UnitDefinition = UnitDefinition {
    id: UNIT_UTEM_SWORDSMEN, name: "Utem Swordsmen", level: 2, influence_cost: 6, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Keep],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, P)),
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::free(UnitAbility::AttackOrBlockWoundSelf { value: 6, element: P }),
    ],
};

static GUARDIAN_GOLEMS: UnitDefinition = UnitDefinition {
    id: UNIT_GUARDIAN_GOLEMS, name: "Guardian Golems", level: 2, influence_cost: 7, armor: 3, resistances: &[RP],
    recruit_sites: &[RecruitSite::MageTower, RecruitSite::Keep],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(2, P)),
        UnitAbilitySlot::free(blk(2, P)),
        UnitAbilitySlot::costed(blk(4, F), BasicManaColor::Red),
        UnitAbilitySlot::costed(blk(4, I), BasicManaColor::Blue),
    ],
};

static ILLUSIONISTS: UnitDefinition = UnitDefinition {
    id: UNIT_ILLUSIONISTS, name: "Illusionists", level: 2, influence_cost: 7, armor: 2, resistances: &[RP],
    recruit_sites: &[RecruitSite::MageTower, RecruitSite::Monastery],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(inf(4)),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(CANCEL_ATTACK_TEMPLATE), BasicManaColor::White),
        UnitAbilitySlot::free(UnitAbility::GainCrystal { color: BasicManaColor::White }),
    ],
};

static SHOCKTROOPS: UnitDefinition = UnitDefinition {
    id: UNIT_SHOCKTROOPS, name: "Shocktroops", level: 2, influence_cost: 6, armor: 3, resistances: &[],
    recruit_sites: &[RecruitSite::Keep],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(UnitAbility::CoordinatedFire { ranged_value: 1, element: P, unit_attack_bonus: 1 }),
        UnitAbilitySlot::free(UnitAbility::SelectCombatEnemy(WEAKEN_TEMPLATE)),
        UnitAbilitySlot::free(UnitAbility::SelectCombatEnemy(TAUNT_TEMPLATE)),
    ],
};

static RED_CAPE_MONKS: UnitDefinition = UnitDefinition {
    id: UNIT_RED_CAPE_MONKS, name: "Red Cape Monks", level: 2, influence_cost: 7, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Monastery],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, P)),
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::costed(atk(4, F), BasicManaColor::Red),
        UnitAbilitySlot::costed(blk(4, F), BasicManaColor::Red),
    ],
};

static NORTHERN_MONKS: UnitDefinition = UnitDefinition {
    id: UNIT_NORTHERN_MONKS, name: "Northern Monks", level: 2, influence_cost: 7, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Monastery],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, P)),
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::costed(atk(4, I), BasicManaColor::Blue),
        UnitAbilitySlot::costed(blk(4, I), BasicManaColor::Blue),
    ],
};

static SAVAGE_MONKS: UnitDefinition = UnitDefinition {
    id: UNIT_SAVAGE_MONKS, name: "Savage Monks", level: 2, influence_cost: 7, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Monastery],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, P)),
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::costed(siege(4, P), BasicManaColor::Green),
    ],
};

static MAGIC_FAMILIARS: UnitDefinition = UnitDefinition {
    id: UNIT_MAGIC_FAMILIARS, name: "Magic Familiars", level: 2, influence_cost: 6, armor: 5, resistances: &[],
    recruit_sites: &[RecruitSite::Monastery, RecruitSite::MageTower, RecruitSite::MagicalGlade],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: true, requires_mana_to_recruit: true, is_hero: false,
    abilities: &[
        UnitAbilitySlot::with_token_bonus(atk(3, P), BasicManaColor::Red, 2),
        UnitAbilitySlot::with_token_bonus(blk(4, P), BasicManaColor::Blue, 3),
        UnitAbilitySlot::with_token_bonus(UnitAbility::MoveOrInfluence { value: 3 }, BasicManaColor::White, 2),
        UnitAbilitySlot::with_token_bonus(heal(2), BasicManaColor::Green, 1),
    ],
};

// =============================================================================
// Elite units (Level 3-4) — 16 entries
// =============================================================================

static FIRE_MAGES: UnitDefinition = UnitDefinition {
    id: UNIT_FIRE_MAGES, name: "Fire Mages", level: 3, influence_cost: 9, armor: 4, resistances: &[RF],
    recruit_sites: &[RecruitSite::MageTower, RecruitSite::Monastery],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(rng(3, F)),
        UnitAbilitySlot::costed(atk(6, F), BasicManaColor::Red),
        UnitAbilitySlot::costed(blk(6, F), BasicManaColor::Red),
        UnitAbilitySlot::free(UnitAbility::GainManaAndCrystal { color: BasicManaColor::Red }),
    ],
};

static ICE_MAGES: UnitDefinition = UnitDefinition {
    id: UNIT_ICE_MAGES, name: "Ice Mages", level: 3, influence_cost: 9, armor: 4, resistances: &[RI],
    recruit_sites: &[RecruitSite::MageTower, RecruitSite::Monastery],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(4, I)),
        UnitAbilitySlot::free(blk(4, I)),
        UnitAbilitySlot::costed(siege(4, I), BasicManaColor::Blue),
        UnitAbilitySlot::free(UnitAbility::GainManaAndCrystal { color: BasicManaColor::Blue }),
    ],
};

static FIRE_GOLEMS: UnitDefinition = UnitDefinition {
    id: UNIT_FIRE_GOLEMS, name: "Fire Golems", level: 3, influence_cost: 8, armor: 4, resistances: &[RP, RF],
    recruit_sites: &[RecruitSite::Keep, RecruitSite::MageTower],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, P)),
        UnitAbilitySlot::free(blk(3, P)),
        UnitAbilitySlot::costed(rng(4, F), BasicManaColor::Red),
    ],
};

static ICE_GOLEMS: UnitDefinition = UnitDefinition {
    id: UNIT_ICE_GOLEMS, name: "Ice Golems", level: 3, influence_cost: 8, armor: 4, resistances: &[RP, RI],
    recruit_sites: &[RecruitSite::Keep, RecruitSite::MageTower],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(3, I)),
        UnitAbilitySlot::free(blk(3, I)),
        UnitAbilitySlot::costed(atk(6, I), BasicManaColor::Blue),
    ],
};

static SORCERERS: UnitDefinition = UnitDefinition {
    id: UNIT_SORCERERS, name: "Sorcerers", level: 3, influence_cost: 9, armor: 4, resistances: &[RF, RI],
    recruit_sites: &[RecruitSite::MageTower, RecruitSite::Monastery],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(rng(3, P)),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(STRIP_FORT_RANGED_TEMPLATE), BasicManaColor::White),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(STRIP_RESIST_RANGED_TEMPLATE), BasicManaColor::Green),
    ],
};

static CATAPULTS: UnitDefinition = UnitDefinition {
    id: UNIT_CATAPULTS, name: "Catapults", level: 3, influence_cost: 9, armor: 4, resistances: &[],
    recruit_sites: &[RecruitSite::Keep, RecruitSite::City],
    copies: 3, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(siege(3, P)),
        UnitAbilitySlot::costed(siege(5, F), BasicManaColor::Red),
        UnitAbilitySlot::costed(siege(5, I), BasicManaColor::Blue),
    ],
};

static AMOTEP_GUNNERS: UnitDefinition = UnitDefinition {
    id: UNIT_AMOTEP_GUNNERS, name: "Amotep Gunners", level: 3, influence_cost: 8, armor: 6, resistances: &[],
    recruit_sites: &[RecruitSite::Keep, RecruitSite::City],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::costed(rng(6, F), BasicManaColor::Red),
    ],
};

static AMOTEP_FREEZERS: UnitDefinition = UnitDefinition {
    id: UNIT_AMOTEP_FREEZERS, name: "Amotep Freezers", level: 3, influence_cost: 8, armor: 6, resistances: &[],
    recruit_sites: &[RecruitSite::Keep, RecruitSite::City],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(FREEZE_TEMPLATE), BasicManaColor::Blue),
    ],
};

static HEROES: UnitDefinition = UnitDefinition {
    id: UNIT_HEROES, name: "Heroes", level: 3, influence_cost: 9, armor: 5, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep, RecruitSite::City],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::free(inf_interaction_rep(5, 1)),
    ],
};

static HERO_BLUE: UnitDefinition = UnitDefinition {
    id: UNIT_HERO_BLUE, name: "Hero (Blue)", level: 3, influence_cost: 9, armor: 4, resistances: &[RI],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep, RecruitSite::City],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: true,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::free(inf_interaction_rep(5, 1)),
        UnitAbilitySlot::costed(blk(8, CF), BasicManaColor::Blue),
    ],
};

static HERO_RED: UnitDefinition = UnitDefinition {
    id: UNIT_HERO_RED, name: "Hero (Red)", level: 3, influence_cost: 9, armor: 4, resistances: &[RF],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep, RecruitSite::City],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: true,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::free(inf_interaction_rep(5, 1)),
        UnitAbilitySlot::costed(atk(6, CF), BasicManaColor::Red),
    ],
};

static HERO_GREEN: UnitDefinition = UnitDefinition {
    id: UNIT_HERO_GREEN, name: "Hero (Green)", level: 3, influence_cost: 9, armor: 3, resistances: &[RP],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep, RecruitSite::City],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: true,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::free(inf_interaction_rep(5, 1)),
        UnitAbilitySlot::costed(heal(4), BasicManaColor::Green),
    ],
};

static HERO_WHITE: UnitDefinition = UnitDefinition {
    id: UNIT_HERO_WHITE, name: "Hero (White)", level: 3, influence_cost: 9, armor: 6, resistances: &[],
    recruit_sites: &[RecruitSite::Village, RecruitSite::Keep, RecruitSite::City],
    copies: 1, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: true,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(5, P)),
        UnitAbilitySlot::free(inf_interaction_rep(5, 1)),
        UnitAbilitySlot::costed(rng(7, P), BasicManaColor::White),
    ],
};

static ALTEM_MAGES: UnitDefinition = UnitDefinition {
    id: UNIT_ALTEM_MAGES, name: "Altem Mages", level: 4, influence_cost: 12, armor: 5, resistances: &[RF, RI],
    recruit_sites: &[RecruitSite::City],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(UnitAbility::GainManaChoose { count: 2 }),
        UnitAbilitySlot::free(UnitAbility::AltemMagesColdFire {
            base: 5, blue_value: 7, red_value: 7, both_value: 9,
        }),
        UnitAbilitySlot::free(UnitAbility::AltemMagesAttackModifier),
    ],
};

static ALTEM_GUARDIANS: UnitDefinition = UnitDefinition {
    id: UNIT_ALTEM_GUARDIANS, name: "Altem Guardians", level: 4, influence_cost: 11, armor: 7, resistances: &[],
    recruit_sites: &[RecruitSite::City],
    copies: 3, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::free(atk(5, P)),
        UnitAbilitySlot::free(blk(8, P)),
        UnitAbilitySlot::free(UnitAbility::GrantAllResistances),
    ],
};

static DELPHANA_MASTERS: UnitDefinition = UnitDefinition {
    id: UNIT_DELPHANA_MASTERS, name: "Delphana Masters", level: 4, influence_cost: 13, armor: 3, resistances: &[RP, RF, RI],
    recruit_sites: &[RecruitSite::City],
    copies: 2, reversed_reputation: false, restricted_from_free_recruit: false, requires_mana_to_recruit: false, is_hero: false,
    abilities: &[
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(DELPHANA_CANCEL_TEMPLATE), BasicManaColor::Blue),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(DESTROY_IF_BLOCKED_TEMPLATE), BasicManaColor::Red),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(ARMOR_MINUS_5_TEMPLATE), BasicManaColor::Green),
        UnitAbilitySlot::costed(UnitAbility::SelectCombatEnemy(STRIP_DEFENSES_TEMPLATE), BasicManaColor::White),
    ],
};

// =============================================================================
// Shared Unit ID Constants & Registry
// =============================================================================

/// Defines canonical `pub const UNIT_*` wire IDs, `ALL_UNITS`, and the regular/elite
/// canonical ID slices from a single table so each wire string is declared once.
macro_rules! define_unit_ids {
    (
        regular: [$($reg_const:ident => ($reg_id:literal, $reg_def:ident)),* $(,)?],
        elite: [$($el_const:ident => ($el_id:literal, $el_def:ident)),* $(,)?] $(,)?
    ) => {
        $(pub const $reg_const: &str = $reg_id;)*
        $(pub const $el_const: &str = $el_id;)*

        /// All unit definitions indexed by ID.
        static ALL_UNITS: &[&UnitDefinition] = &[
            $(&$reg_def,)*
            $(&$el_def,)*
        ];

        /// All 15 regular unit IDs (level 1-2) in canonical order.
        pub const REGULAR_UNIT_IDS: &[&str] = &[$($reg_const),*];

        /// All 16 elite unit IDs (level 3-4) in canonical order.
        pub const ELITE_UNIT_IDS: &[&str] = &[$($el_const),*];
    };
}

define_unit_ids!(
    regular: [
        UNIT_PEASANTS => ("peasants", PEASANTS),
        UNIT_FORESTERS => ("foresters", FORESTERS),
        UNIT_HERBALIST => ("herbalist", HERBALIST),
        UNIT_SCOUTS => ("scouts", SCOUTS),
        UNIT_THUGS => ("thugs", THUGS),
        UNIT_UTEM_CROSSBOWMEN => ("utem_crossbowmen", UTEM_CROSSBOWMEN),
        UNIT_UTEM_GUARDSMEN => ("utem_guardsmen", UTEM_GUARDSMEN),
        UNIT_UTEM_SWORDSMEN => ("utem_swordsmen", UTEM_SWORDSMEN),
        UNIT_GUARDIAN_GOLEMS => ("guardian_golems", GUARDIAN_GOLEMS),
        UNIT_ILLUSIONISTS => ("illusionists", ILLUSIONISTS),
        UNIT_SHOCKTROOPS => ("shocktroops", SHOCKTROOPS),
        UNIT_RED_CAPE_MONKS => ("red_cape_monks", RED_CAPE_MONKS),
        UNIT_NORTHERN_MONKS => ("northern_monks", NORTHERN_MONKS),
        UNIT_SAVAGE_MONKS => ("savage_monks", SAVAGE_MONKS),
        UNIT_MAGIC_FAMILIARS => ("magic_familiars", MAGIC_FAMILIARS),
    ],
    elite: [
        UNIT_FIRE_MAGES => ("fire_mages", FIRE_MAGES),
        UNIT_ICE_MAGES => ("ice_mages", ICE_MAGES),
        UNIT_FIRE_GOLEMS => ("fire_golems", FIRE_GOLEMS),
        UNIT_ICE_GOLEMS => ("ice_golems", ICE_GOLEMS),
        UNIT_SORCERERS => ("sorcerers", SORCERERS),
        UNIT_CATAPULTS => ("catapults", CATAPULTS),
        UNIT_AMOTEP_GUNNERS => ("amotep_gunners", AMOTEP_GUNNERS),
        UNIT_AMOTEP_FREEZERS => ("amotep_freezers", AMOTEP_FREEZERS),
        UNIT_HEROES => ("heroes", HEROES),
        UNIT_HERO_BLUE => ("hero_blue", HERO_BLUE),
        UNIT_HERO_RED => ("hero_red", HERO_RED),
        UNIT_HERO_GREEN => ("hero_green", HERO_GREEN),
        UNIT_HERO_WHITE => ("hero_white", HERO_WHITE),
        UNIT_ALTEM_MAGES => ("altem_mages", ALTEM_MAGES),
        UNIT_ALTEM_GUARDIANS => ("altem_guardians", ALTEM_GUARDIANS),
        UNIT_DELPHANA_MASTERS => ("delphana_masters", DELPHANA_MASTERS),
    ]
);

/// Look up a unit by ID.
pub fn get_unit(id: &str) -> Option<&'static UnitDefinition> {
    ALL_UNITS.iter().find(|u| u.id == id).copied()
}

/// All 31 unit IDs (regular followed by elite).
pub fn all_unit_ids() -> Vec<&'static str> {
    REGULAR_UNIT_IDS
        .iter()
        .chain(ELITE_UNIT_IDS.iter())
        .copied()
        .collect()
}

/// All regular unit IDs (level 1-2).
pub fn all_regular_unit_ids() -> &'static [&'static str] {
    REGULAR_UNIT_IDS
}

/// All elite unit IDs (level 3-4).
pub fn all_elite_unit_ids() -> &'static [&'static str] {
    ELITE_UNIT_IDS
}

/// Influence cost required to activate any Heroes unit during an assault or PvP attack.
pub const HEROES_ASSAULT_INFLUENCE_COST: u32 = 2;
/// Influence cost required to assign combat damage to a Thugs unit.
pub const THUGS_DAMAGE_INFLUENCE_COST: u32 = 2;

/// Check if a unit ID is an elite unit (level 3-4).
pub fn is_elite_unit(id: &str) -> bool {
    all_elite_unit_ids().contains(&id)
}

/// Check if a unit ID is a hero unit.
pub fn is_hero_unit(id: &str) -> bool {
    get_unit(id).is_some_and(|u| u.is_hero)
}

/// Check if a unit requires the 2-Influence payment to activate during an assault.
///
/// Covers all four colored Heroes units (`hero_blue`, `hero_red`, `hero_green`, `hero_white`)
/// as well as the legacy generic `"heroes"` unit definition.
pub fn requires_assault_influence_payment(id: &str) -> bool {
    is_hero_unit(id) || id == UNIT_HEROES
}

/// Check if a unit requires the 2-Influence payment before combat damage can be assigned to it.
pub fn requires_damage_influence_payment(id: &str) -> bool {
    id == UNIT_THUGS
}

/// Check if a unit ability is a combat ability (usable during combat).
pub fn is_combat_ability(ability: &UnitAbility) -> bool {
    matches!(
        ability,
        UnitAbility::Attack { .. }
            | UnitAbility::Block { .. }
            | UnitAbility::RangedAttack { .. }
            | UnitAbility::SiegeAttack { .. }
            | UnitAbility::AttackWithRepCost { .. }
            | UnitAbility::AttackOrBlockWoundSelf { .. }
            | UnitAbility::SelectCombatEnemy(_)
            | UnitAbility::CoordinatedFire { .. }
            | UnitAbility::AltemMagesColdFire { .. }
            | UnitAbility::AltemMagesAttackModifier
    )
}

/// Check if a unit ability is a non-combat ability (usable outside combat).
pub fn is_noncombat_ability(ability: &UnitAbility) -> bool {
    matches!(
        ability,
        UnitAbility::Move { .. }
            | UnitAbility::Influence { .. }
            | UnitAbility::Heal { .. }
            | UnitAbility::GainMana { .. }
            | UnitAbility::GainCrystal { .. }
            | UnitAbility::GainManaAndCrystal { .. }
            | UnitAbility::InfluenceWithRepCost { .. }
            | UnitAbility::InfluenceWithInteractionRep { .. }
            | UnitAbility::MoveOrInfluence { .. }
            | UnitAbility::ReadyUnit { .. }
            | UnitAbility::GrantAllResistances
            | UnitAbility::MoveWithTerrainReduction { .. }
            | UnitAbility::GainManaChoose { .. }
            | UnitAbility::ScoutPeek { .. }
            | UnitAbility::MoveWithExtendedExplore { .. }
    )
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_unit_known() {
        let u = get_unit(UNIT_PEASANTS).unwrap();
        assert_eq!(u.name, "Peasants");
        assert_eq!(u.level, 1);
        assert_eq!(u.influence_cost, 4);
        assert_eq!(u.armor, 3);
        assert_eq!(u.copies, 3);
    }

    #[test]
    fn fire_mages_printed_armor_is_4() {
        let u = get_unit(UNIT_FIRE_MAGES).unwrap();
        assert_eq!(u.level, 3);
        assert_eq!(u.influence_cost, 9);
        assert_eq!(u.armor, 4);
        assert_eq!(u.copies, 2);
    }

    #[test]
    fn get_unit_unknown() {
        assert!(get_unit("nonexistent").is_none());
    }

    #[test]
    fn all_regular_count() {
        assert_eq!(all_regular_unit_ids().len(), 15);
    }

    #[test]
    fn all_elite_count() {
        assert_eq!(all_elite_unit_ids().len(), 16);
    }

    #[test]
    fn all_regular_resolve() {
        for id in all_regular_unit_ids() {
            assert!(get_unit(id).is_some(), "Regular unit '{}' not found", id);
            let u = get_unit(id).unwrap();
            assert!(u.level <= 2, "Regular unit '{}' has level {}", id, u.level);
        }
    }

    #[test]
    fn all_elite_resolve() {
        for id in all_elite_unit_ids() {
            assert!(get_unit(id).is_some(), "Elite unit '{}' not found", id);
            let u = get_unit(id).unwrap();
            assert!(u.level >= 3, "Elite unit '{}' has level {}", id, u.level);
        }
    }

    #[test]
    fn is_hero_checks() {
        assert!(is_hero_unit(UNIT_HERO_BLUE));
        assert!(is_hero_unit(UNIT_HERO_RED));
        assert!(is_hero_unit(UNIT_HERO_GREEN));
        assert!(is_hero_unit(UNIT_HERO_WHITE));
        assert!(!is_hero_unit(UNIT_HEROES)); // generic Heroes unit is NOT a hero
        assert!(!is_hero_unit(UNIT_PEASANTS));
        assert!(!is_hero_unit(UNIT_THUGS));
    }

    #[test]
    fn assault_and_damage_payment_helpers() {
        assert!(requires_assault_influence_payment(UNIT_HERO_BLUE));
        assert!(requires_assault_influence_payment(UNIT_HERO_RED));
        assert!(requires_assault_influence_payment(UNIT_HERO_GREEN));
        assert!(requires_assault_influence_payment(UNIT_HERO_WHITE));
        assert!(requires_assault_influence_payment(UNIT_HEROES));
        assert!(!requires_assault_influence_payment(UNIT_THUGS));
        assert!(!requires_assault_influence_payment(UNIT_PEASANTS));

        assert!(requires_damage_influence_payment(UNIT_THUGS));
        assert!(!requires_damage_influence_payment(UNIT_HERO_BLUE));
        assert!(!requires_damage_influence_payment(UNIT_PEASANTS));
    }

    #[test]
    fn thugs_have_reversed_reputation() {
        let u = get_unit(UNIT_THUGS).unwrap();
        assert!(u.reversed_reputation);
    }

    #[test]
    fn magic_familiars_restricted() {
        let u = get_unit(UNIT_MAGIC_FAMILIARS).unwrap();
        assert!(u.restricted_from_free_recruit);
    }

    #[test]
    fn total_unit_count() {
        assert_eq!(
            all_regular_unit_ids().len() + all_elite_unit_ids().len(),
            31,
            "Should have 31 total units"
        );
    }

    #[test]
    fn no_duplicate_ids() {
        let mut all_ids: Vec<&str> = Vec::new();
        all_ids.extend_from_slice(all_regular_unit_ids());
        all_ids.extend_from_slice(all_elite_unit_ids());
        let original_len = all_ids.len();
        all_ids.sort();
        all_ids.dedup();
        assert_eq!(all_ids.len(), original_len, "Duplicate unit IDs found");
    }

    // --- Ability tests ---

    #[test]
    fn peasants_have_four_abilities() {
        let u = get_unit(UNIT_PEASANTS).unwrap();
        assert_eq!(u.abilities.len(), 4);
        assert!(matches!(u.abilities[0].ability, UnitAbility::Attack { value: 2, element: Element::Physical }));
        assert!(matches!(u.abilities[1].ability, UnitAbility::Block { value: 2, element: Element::Physical }));
        assert!(matches!(u.abilities[2].ability, UnitAbility::Influence { value: 2 }));
        assert!(matches!(u.abilities[3].ability, UnitAbility::Move { value: 2 }));
        // All free (no mana cost)
        assert!(u.abilities.iter().all(|a| a.mana_cost.is_none()));
    }

    #[test]
    fn guardian_golems_mana_costed_abilities() {
        let u = get_unit(UNIT_GUARDIAN_GOLEMS).unwrap();
        assert_eq!(u.abilities.len(), 4);
        assert!(u.abilities[0].mana_cost.is_none()); // Attack 2 free
        assert!(u.abilities[1].mana_cost.is_none()); // Block 2 free
        assert_eq!(u.abilities[2].mana_cost, Some(BasicManaColor::Red)); // Block 4 Fire (red)
        assert_eq!(u.abilities[3].mana_cost, Some(BasicManaColor::Blue)); // Block 4 Ice (blue)
    }

    #[test]
    fn catapults_all_siege() {
        let u = get_unit(UNIT_CATAPULTS).unwrap();
        assert_eq!(u.abilities.len(), 3);
        for slot in u.abilities {
            assert!(matches!(slot.ability, UnitAbility::SiegeAttack { .. }));
        }
        assert!(u.abilities[0].mana_cost.is_none());
        assert_eq!(u.abilities[1].mana_cost, Some(BasicManaColor::Red));
        assert_eq!(u.abilities[2].mana_cost, Some(BasicManaColor::Blue));
    }

    #[test]
    fn hero_white_ranged_ability() {
        let u = get_unit(UNIT_HERO_WHITE).unwrap();
        assert_eq!(u.abilities.len(), 4);
        let slot = &u.abilities[3];
        assert!(matches!(slot.ability, UnitAbility::RangedAttack { value: 7, element: Element::Physical }));
        assert_eq!(slot.mana_cost, Some(BasicManaColor::White));
    }

    #[test]
    fn all_units_have_abilities() {
        for id in all_regular_unit_ids().iter().chain(all_elite_unit_ids().iter()) {
            let u = get_unit(id).unwrap();
            assert!(!u.abilities.is_empty(), "Unit '{}' has no abilities", id);
        }
    }

    #[test]
    fn shocktroops_abilities() {
        let u = get_unit(UNIT_SHOCKTROOPS).unwrap();
        assert_eq!(u.abilities.len(), 3);
        assert!(matches!(u.abilities[0].ability, UnitAbility::CoordinatedFire { .. }));
        assert!(matches!(u.abilities[1].ability, UnitAbility::SelectCombatEnemy(_)));
        assert!(matches!(u.abilities[2].ability, UnitAbility::SelectCombatEnemy(_)));
    }

    #[test]
    fn combat_noncombat_classification() {
        assert!(is_combat_ability(&UnitAbility::Attack { value: 3, element: Element::Physical }));
        assert!(is_combat_ability(&UnitAbility::Block { value: 3, element: Element::Physical }));
        assert!(is_combat_ability(&UnitAbility::RangedAttack { value: 2, element: Element::Fire }));
        assert!(is_combat_ability(&UnitAbility::SiegeAttack { value: 1, element: Element::Physical }));
        assert!(is_combat_ability(&UnitAbility::AttackWithRepCost { value: 3, element: Element::Physical, rep_change: -1 }));
        assert!(is_combat_ability(&UnitAbility::AttackOrBlockWoundSelf { value: 6, element: Element::Physical }));
        assert!(!is_combat_ability(&UnitAbility::Move { value: 2 }));
        assert!(!is_combat_ability(&UnitAbility::Influence { value: 2 }));
        assert!(!is_combat_ability(&UnitAbility::Heal { value: 2 }));
        assert!(!is_combat_ability(&UnitAbility::GainMana { color: BasicManaColor::Green }));

        assert!(is_noncombat_ability(&UnitAbility::Move { value: 2 }));
        assert!(is_noncombat_ability(&UnitAbility::Influence { value: 2 }));
        assert!(is_noncombat_ability(&UnitAbility::Heal { value: 2 }));
        assert!(is_noncombat_ability(&UnitAbility::GainMana { color: BasicManaColor::Green }));
        assert!(is_noncombat_ability(&UnitAbility::GainCrystal { color: BasicManaColor::White }));
        assert!(is_noncombat_ability(&UnitAbility::GainManaAndCrystal { color: BasicManaColor::Red }));
        assert!(is_noncombat_ability(&UnitAbility::InfluenceWithRepCost { value: 4, rep_change: -1 }));
        assert!(is_noncombat_ability(&UnitAbility::InfluenceWithInteractionRep { value: 5, rep_change: 1 }));
        assert!(!is_combat_ability(&UnitAbility::InfluenceWithInteractionRep { value: 5, rep_change: 1 }));
        assert!(is_noncombat_ability(&UnitAbility::MoveOrInfluence { value: 3 }));
        assert!(is_noncombat_ability(&UnitAbility::ReadyUnit { max_level: 2 }));
        assert!(is_noncombat_ability(&UnitAbility::GrantAllResistances));
        assert!(!is_noncombat_ability(&UnitAbility::Attack { value: 3, element: Element::Physical }));

        // New combat abilities
        assert!(is_combat_ability(&UnitAbility::SelectCombatEnemy(SelectEnemyTemplate::new())));
        assert!(is_combat_ability(&UnitAbility::CoordinatedFire { ranged_value: 1, element: Element::Physical, unit_attack_bonus: 1 }));
        assert!(!is_noncombat_ability(&UnitAbility::SelectCombatEnemy(SelectEnemyTemplate::new())));
        assert!(!is_noncombat_ability(&UnitAbility::CoordinatedFire { ranged_value: 1, element: Element::Physical, unit_attack_bonus: 1 }));
    }

    #[test]
    fn exported_unit_id_constants_resolve_and_match_wire_strings() {
        let cases: &[(&str, &str)] = &[
            // Regular (15)
            (UNIT_PEASANTS, "peasants"),
            (UNIT_FORESTERS, "foresters"),
            (UNIT_HERBALIST, "herbalist"),
            (UNIT_SCOUTS, "scouts"),
            (UNIT_THUGS, "thugs"),
            (UNIT_UTEM_CROSSBOWMEN, "utem_crossbowmen"),
            (UNIT_UTEM_GUARDSMEN, "utem_guardsmen"),
            (UNIT_UTEM_SWORDSMEN, "utem_swordsmen"),
            (UNIT_GUARDIAN_GOLEMS, "guardian_golems"),
            (UNIT_ILLUSIONISTS, "illusionists"),
            (UNIT_SHOCKTROOPS, "shocktroops"),
            (UNIT_RED_CAPE_MONKS, "red_cape_monks"),
            (UNIT_NORTHERN_MONKS, "northern_monks"),
            (UNIT_SAVAGE_MONKS, "savage_monks"),
            (UNIT_MAGIC_FAMILIARS, "magic_familiars"),
            // Elite (16)
            (UNIT_FIRE_MAGES, "fire_mages"),
            (UNIT_ICE_MAGES, "ice_mages"),
            (UNIT_FIRE_GOLEMS, "fire_golems"),
            (UNIT_ICE_GOLEMS, "ice_golems"),
            (UNIT_SORCERERS, "sorcerers"),
            (UNIT_CATAPULTS, "catapults"),
            (UNIT_AMOTEP_GUNNERS, "amotep_gunners"),
            (UNIT_AMOTEP_FREEZERS, "amotep_freezers"),
            (UNIT_HEROES, "heroes"),
            (UNIT_HERO_BLUE, "hero_blue"),
            (UNIT_HERO_RED, "hero_red"),
            (UNIT_HERO_GREEN, "hero_green"),
            (UNIT_HERO_WHITE, "hero_white"),
            (UNIT_ALTEM_MAGES, "altem_mages"),
            (UNIT_ALTEM_GUARDIANS, "altem_guardians"),
            (UNIT_DELPHANA_MASTERS, "delphana_masters"),
        ];
        let all_ids: Vec<&str> = REGULAR_UNIT_IDS
            .iter()
            .chain(ELITE_UNIT_IDS.iter())
            .copied()
            .collect();
        assert_eq!(cases.len(), 31);
        assert_eq!(
            all_ids.len(),
            cases.len(),
            "pinned wire-string table must cover every exported unit"
        );
        for (idx, &(constant, expected_wire)) in cases.iter().enumerate() {
            assert_eq!(constant, expected_wire);
            assert_eq!(
                all_ids[idx], expected_wire,
                "canonical unit slice order drifted at index {idx}"
            );
            let def = get_unit(constant)
                .unwrap_or_else(|| panic!("exported unit constant '{constant}' did not resolve"));
            assert_eq!(def.id, expected_wire);
        }
    }

    #[test]
    fn printed_unit_resistances_match_card_scans() {
        let expected: &[(&str, &[ResistanceElement])] = &[
            (UNIT_GUARDIAN_GOLEMS, &[ResistanceElement::Physical]),
            (UNIT_ILLUSIONISTS, &[ResistanceElement::Physical]),
            (UNIT_HERO_GREEN, &[ResistanceElement::Physical]),
            (UNIT_FIRE_MAGES, &[ResistanceElement::Fire]),
            (UNIT_HERO_RED, &[ResistanceElement::Fire]),
            (UNIT_ICE_MAGES, &[ResistanceElement::Ice]),
            (UNIT_HERO_BLUE, &[ResistanceElement::Ice]),
            (UNIT_FIRE_GOLEMS, &[ResistanceElement::Physical, ResistanceElement::Fire]),
            (UNIT_ICE_GOLEMS, &[ResistanceElement::Physical, ResistanceElement::Ice]),
            (UNIT_ALTEM_MAGES, &[ResistanceElement::Fire, ResistanceElement::Ice]),
            (UNIT_SORCERERS, &[ResistanceElement::Fire, ResistanceElement::Ice]),
            (
                UNIT_DELPHANA_MASTERS,
                &[ResistanceElement::Physical, ResistanceElement::Fire, ResistanceElement::Ice],
            ),
        ];
        assert_eq!(expected.len(), 12);

        let mut resistant_count = 0usize;
        for &id in REGULAR_UNIT_IDS.iter().chain(ELITE_UNIT_IDS.iter()) {
            let def = get_unit(id).unwrap();
            let expected_res = expected
                .iter()
                .find(|&&(uid, _)| uid == id)
                .map(|&(_, r)| r)
                .unwrap_or(&[]);
            assert_eq!(
                def.resistances, expected_res,
                "printed resistances mismatch for unit '{id}'"
            );
            if !def.resistances.is_empty() {
                resistant_count += 1;
            }
        }
        assert_eq!(resistant_count, 12, "exactly 12 units should have printed resistances");
    }

    #[test]
    fn all_31_units_ability_descriptions_are_pinned() {
        let expected: &[(&str, &[&str])] = &[
            // Regular (15)
            (
                UNIT_PEASANTS,
                &["Attack 2 Physical", "Block 2 Physical", "Influence 2", "Move 2"],
            ),
            (UNIT_FORESTERS, &["Block 3 Physical", "Move 2 + Terrain Reduction"]),
            (
                UNIT_HERBALIST,
                &["Heal 2", "Ready Unit (level ≤2)", "Gain Green Mana"],
            ),
            (
                UNIT_SCOUTS,
                &[
                    "Siege Attack 1 Physical",
                    "Scout (range 3, +1 fame)",
                    "Move 2 + Extended Explore",
                ],
            ),
            (
                UNIT_THUGS,
                &[
                    "Block 3 Physical",
                    "Attack 3 Physical (Rep -1)",
                    "Influence 4 (Rep -1)",
                ],
            ),
            (
                UNIT_UTEM_CROSSBOWMEN,
                &["Attack 3 Physical", "Block 3 Physical", "Ranged Attack 2 Physical"],
            ),
            (UNIT_UTEM_GUARDSMEN, &["Attack 2 Physical", "Block 4 Physical"]),
            (
                UNIT_UTEM_SWORDSMEN,
                &[
                    "Attack 3 Physical",
                    "Block 3 Physical",
                    "Attack/Block 6 Physical (wound self)",
                ],
            ),
            (
                UNIT_GUARDIAN_GOLEMS,
                &[
                    "Attack 2 Physical",
                    "Block 2 Physical",
                    "Block 4 Fire",
                    "Block 4 Ice",
                ],
            ),
            (
                UNIT_ILLUSIONISTS,
                &["Influence 4", "Select Combat Enemy", "Gain White Crystal"],
            ),
            (
                UNIT_SHOCKTROOPS,
                &[
                    "Coordinated Fire 1 Physical",
                    "Select Combat Enemy",
                    "Select Combat Enemy",
                ],
            ),
            (
                UNIT_RED_CAPE_MONKS,
                &[
                    "Attack 3 Physical",
                    "Block 3 Physical",
                    "Attack 4 Fire",
                    "Block 4 Fire",
                ],
            ),
            (
                UNIT_NORTHERN_MONKS,
                &[
                    "Attack 3 Physical",
                    "Block 3 Physical",
                    "Attack 4 Ice",
                    "Block 4 Ice",
                ],
            ),
            (
                UNIT_SAVAGE_MONKS,
                &["Attack 3 Physical", "Block 3 Physical", "Siege Attack 4 Physical"],
            ),
            (
                UNIT_MAGIC_FAMILIARS,
                &[
                    "Attack 3 Physical",
                    "Block 4 Physical",
                    "Move or Influence 3",
                    "Heal 2",
                ],
            ),
            // Elite (16)
            (
                UNIT_FIRE_MAGES,
                &[
                    "Ranged Attack 3 Fire",
                    "Attack 6 Fire",
                    "Block 6 Fire",
                    "Gain Red Mana + Crystal",
                ],
            ),
            (
                UNIT_ICE_MAGES,
                &[
                    "Attack 4 Ice",
                    "Block 4 Ice",
                    "Siege Attack 4 Ice",
                    "Gain Blue Mana + Crystal",
                ],
            ),
            (
                UNIT_FIRE_GOLEMS,
                &["Attack 3 Physical", "Block 3 Physical", "Ranged Attack 4 Fire"],
            ),
            (
                UNIT_ICE_GOLEMS,
                &["Attack 3 Ice", "Block 3 Ice", "Attack 6 Ice"],
            ),
            (
                UNIT_SORCERERS,
                &[
                    "Ranged Attack 3 Physical",
                    "Select Combat Enemy",
                    "Select Combat Enemy",
                ],
            ),
            (
                UNIT_CATAPULTS,
                &[
                    "Siege Attack 3 Physical",
                    "Siege Attack 5 Fire",
                    "Siege Attack 5 Ice",
                ],
            ),
            (
                UNIT_AMOTEP_GUNNERS,
                &["Attack 5 Physical", "Block 5 Physical", "Ranged Attack 6 Fire"],
            ),
            (
                UNIT_AMOTEP_FREEZERS,
                &["Attack 5 Physical", "Block 5 Physical", "Select Combat Enemy"],
            ),
            (
                UNIT_HEROES,
                &[
                    "Attack 5 Physical",
                    "Block 5 Physical",
                    "Influence 5 (Rep +1 in interaction)",
                ],
            ),
            (
                UNIT_HERO_BLUE,
                &[
                    "Attack 5 Physical",
                    "Block 5 Physical",
                    "Influence 5 (Rep +1 in interaction)",
                    "Block 8 ColdFire",
                ],
            ),
            (
                UNIT_HERO_RED,
                &[
                    "Attack 5 Physical",
                    "Block 5 Physical",
                    "Influence 5 (Rep +1 in interaction)",
                    "Attack 6 ColdFire",
                ],
            ),
            (
                UNIT_HERO_GREEN,
                &[
                    "Attack 5 Physical",
                    "Block 5 Physical",
                    "Influence 5 (Rep +1 in interaction)",
                    "Heal 4",
                ],
            ),
            (
                UNIT_HERO_WHITE,
                &[
                    "Attack 5 Physical",
                    "Block 5 Physical",
                    "Influence 5 (Rep +1 in interaction)",
                    "Ranged Attack 7 Physical",
                ],
            ),
            (
                UNIT_ALTEM_MAGES,
                &[
                    "Choose 2 Mana",
                    "ColdFire Attack/Block 5",
                    "Attack Modifier (ColdFire/Siege)",
                ],
            ),
            (
                UNIT_ALTEM_GUARDIANS,
                &["Attack 5 Physical", "Block 8 Physical", "Grant All Resistances"],
            ),
            (
                UNIT_DELPHANA_MASTERS,
                &[
                    "Select Combat Enemy",
                    "Select Combat Enemy",
                    "Select Combat Enemy",
                    "Select Combat Enemy",
                ],
            ),
        ];
        let all_ids: Vec<&str> = REGULAR_UNIT_IDS
            .iter()
            .chain(ELITE_UNIT_IDS.iter())
            .copied()
            .collect();
        assert_eq!(expected.len(), all_ids.len());
        for (idx, &(unit_id, expected_descs)) in expected.iter().enumerate() {
            assert_eq!(all_ids[idx], unit_id);
            let unit = get_unit(unit_id).unwrap();
            let actual: Vec<String> = unit.abilities.iter().map(|s| s.ability.describe()).collect();
            assert_eq!(actual, expected_descs, "ability descriptions drifted for '{unit_id}'");
        }
        assert_eq!(
            UnitAbility::Other {
                description: "Custom"
            }
            .describe(),
            "Custom"
        );
    }

    #[test]
    fn stat_effect_and_max_attack_classify_fixed_optimistic_and_utility_abilities() {
        // OptimisticAttack abilities: non-zero max_attack for combat_search pruning
        let sorcerers = get_unit(UNIT_SORCERERS).unwrap();
        assert_eq!(
            sorcerers.abilities[0].ability.stat_effect(),
            UnitAbilityStatEffect::Attack {
                value: 3,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            }
        );
        assert_eq!(sorcerers.abilities[0].ability.stat_effect().max_attack(), 3);
        for slot_idx in [1, 2] {
            let eff = sorcerers.abilities[slot_idx].ability.stat_effect();
            assert_eq!(eff, UnitAbilityStatEffect::OptimisticAttack { max_value: 3 });
            assert_eq!(eff.max_attack(), 3);
        }

        let swordsmen = get_unit(UNIT_UTEM_SWORDSMEN).unwrap();
        let wound_eff = swordsmen.abilities[2].ability.stat_effect();
        assert_eq!(wound_eff, UnitAbilityStatEffect::OptimisticAttack { max_value: 6 });
        assert_eq!(wound_eff.max_attack(), 6);

        let altem_mages = get_unit(UNIT_ALTEM_MAGES).unwrap();
        assert_eq!(altem_mages.abilities[0].ability.stat_effect(), UnitAbilityStatEffect::None);
        let cf_eff = altem_mages.abilities[1].ability.stat_effect();
        assert_eq!(cf_eff, UnitAbilityStatEffect::OptimisticAttack { max_value: 9 });
        assert_eq!(cf_eff.max_attack(), 9);
        assert_eq!(altem_mages.abilities[2].ability.stat_effect(), UnitAbilityStatEffect::None);

        // CoordinatedFire: Ranged Attack 1 stat effect, custom describe() label
        let shocktroops = get_unit(UNIT_SHOCKTROOPS).unwrap();
        let cf_fire = shocktroops.abilities[0].ability.stat_effect();
        assert_eq!(
            cf_fire,
            UnitAbilityStatEffect::Attack {
                value: 1,
                combat_type: CombatType::Ranged,
                element: Element::Physical,
            }
        );
        assert_eq!(cf_fire.max_attack(), 1);
        assert_eq!(shocktroops.abilities[0].ability.describe(), "Coordinated Fire 1 Physical");
        // SelectCombatEnemy without bundled ranged attack -> None
        assert_eq!(shocktroops.abilities[1].ability.stat_effect(), UnitAbilityStatEffect::None);
        assert_eq!(shocktroops.abilities[1].ability.stat_effect().max_attack(), 0);

        // Stat-prefixed Move / AttackWithRepCost / InfluenceWithRepCost
        let foresters = get_unit(UNIT_FORESTERS).unwrap();
        assert_eq!(
            foresters.abilities[1].ability.stat_effect(),
            UnitAbilityStatEffect::Move { value: 2 }
        );
        let scouts = get_unit(UNIT_SCOUTS).unwrap();
        assert_eq!(
            scouts.abilities[0].ability.stat_effect(),
            UnitAbilityStatEffect::Attack {
                value: 1,
                combat_type: CombatType::Siege,
                element: Element::Physical,
            }
        );
        assert_eq!(scouts.abilities[1].ability.stat_effect(), UnitAbilityStatEffect::None);
        assert_eq!(
            scouts.abilities[2].ability.stat_effect(),
            UnitAbilityStatEffect::Move { value: 2 }
        );
        let thugs = get_unit(UNIT_THUGS).unwrap();
        assert_eq!(
            thugs.abilities[1].ability.stat_effect(),
            UnitAbilityStatEffect::Attack {
                value: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            }
        );
        assert_eq!(
            thugs.abilities[2].ability.stat_effect(),
            UnitAbilityStatEffect::Influence { value: 4 }
        );

        // Non-attack stats return max_attack() == 0
        let herbalist = get_unit(UNIT_HERBALIST).unwrap();
        assert_eq!(
            herbalist.abilities[0].ability.stat_effect(),
            UnitAbilityStatEffect::Heal { value: 2 }
        );
        assert_eq!(herbalist.abilities[0].ability.stat_effect().max_attack(), 0);
        assert_eq!(
            UnitAbility::Other {
                description: "Unmodeled"
            }
            .stat_effect(),
            UnitAbilityStatEffect::None
        );
    }

    #[test]
    fn all_unit_ids_covers_unique_resolvable_units() {
        let ids = all_unit_ids();
        assert_eq!(ids.len(), 31);
        let unique: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate ID in all_unit_ids()");
        for id in ids {
            assert!(get_unit(id).is_some(), "all_unit_ids() entry '{id}' failed get_unit()");
        }
    }
}
