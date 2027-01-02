//! Card definitions — basic action cards and advanced action cards with their effects.
//!
//! Each card has a basic effect (free play) and powered effect (costs 1 mana).
//! All non-Wound cards (basic actions, advanced actions, spells, artifacts) have sideways_value = 1.

use mk_types::effect::{
    CardDeckPosition, CardEffect, CardEndTurnEffect, EffectCondition, ScalingFactor,
};
use mk_types::enums::{
    BasicManaColor, CardColor, CombatType, DeedCardType, DiscardForBonusFilter, Element,
    EnemyAbilityType, HandCardDestination, ManaColor, ResistanceElement, Terrain,
};

use mk_types::pending::{EffectMode, SelectEnemyTemplate};
use mk_types::modifier::{
    BurningShieldMode, CombatValueType, EnemyStat as ModEnemyStat, LearningDestination,
    ModifierDuration, ModifierEffect, ModifierScope, RuleOverride, TerrainOrAll,
};

// =============================================================================
// Shared Card ID Constants & Lookup Table Macro
// =============================================================================

/// Defines canonical `pub const CARD_*` wire IDs, a canonical slice of those IDs,
/// and the corresponding `get_*_card` lookup function from a single table so each
/// wire string is declared once in production code.
macro_rules! define_card_group {
    (
        $(#[$lookup_meta:meta])*
        $lookup_vis:vis fn $lookup_fn:ident,
        $(#[$ids_meta:meta])*
        $ids_vis:vis const $ids_const:ident,
        [
            $($const_name:ident => ($id:literal, $builder:ident)),* $(,)?
        ]
    ) => {
        $(pub const $const_name: &str = $id;)*

        $(#[$ids_meta])*
        $ids_vis const $ids_const: &[&str] = &[$($const_name),*];

        $(#[$lookup_meta])*
        $lookup_vis fn $lookup_fn(id: &str) -> Option<CardDefinition> {
            match id {
                $($const_name => Some($builder()),)*
                _ => None,
            }
        }
    };
}

/// All 6 banner artifact card IDs that can be assigned to units.
pub const BANNER_CARD_IDS: [&str; 6] = [
    CARD_BANNER_OF_COMMAND,
    CARD_BANNER_OF_COURAGE,
    CARD_BANNER_OF_FORTITUDE,
    CARD_BANNER_OF_PROTECTION,
    CARD_BANNER_OF_FEAR,
    CARD_BANNER_OF_GLORY,
];

/// Functional category of a card effect (what the card icon represents on the physical card).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardCategory {
    Movement,
    Combat,
    Influence,
    Healing,
    Special,
    /// Playing this card consumes the player's action for the turn.
    Action,
    /// Banner artifact — attached to a unit.
    Banner,
}

/// How a card can be powered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoweredBy {
    /// Cannot be powered (wounds).
    None,
    /// Powered by a single specific mana color (most cards).
    Single(BasicManaColor),
    /// Powered by either of two specific mana colors (UE dual-color advanced actions).
    Either(BasicManaColor, BasicManaColor),
    /// Powered by any basic mana color (Crystal Joy).
    AnyBasic,
    /// Powered effect exists but costs no mana (artifact ultimates).
    Free,
}

impl PoweredBy {
    /// Return the single mana color if this is `Single`, else `None`.
    pub fn primary_color(&self) -> Option<BasicManaColor> {
        match self {
            PoweredBy::Single(c) => Some(*c),
            _ => None,
        }
    }

    /// Return whether `color` explicitly matches this card's printed powering color(s).
    ///
    /// Returns `false` for `AnyBasic`, `Free`, and `None`.
    pub fn matches_color(self, color: BasicManaColor) -> bool {
        match self {
            PoweredBy::Single(c) => c == color,
            PoweredBy::Either(c1, c2) => c1 == color || c2 == color,
            PoweredBy::AnyBasic | PoweredBy::Free | PoweredBy::None => false,
        }
    }

    /// Iterate over basic mana colors allowed to power this card (empty for `Free`/`None`).
    pub fn allowed_colors(self) -> impl Iterator<Item = BasicManaColor> {
        let colors = match self {
            PoweredBy::None | PoweredBy::Free => [None, None, None, None],
            PoweredBy::Single(c) => [Some(c), None, None, None],
            PoweredBy::Either(c1, c2) => {
                if c1 == c2 {
                    [Some(c1), None, None, None]
                } else {
                    [Some(c1), Some(c2), None, None]
                }
            }
            PoweredBy::AnyBasic => {
                let [a, b, c, d] = mk_types::enums::ALL_BASIC_MANA_COLORS;
                [Some(a), Some(b), Some(c), Some(d)]
            }
        };
        colors.into_iter().flatten()
    }
}

/// Static card definition.
pub struct CardDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub color: CardColor,
    pub card_type: DeedCardType,
    pub powered_by: PoweredBy,
    pub basic_effect: CardEffect,
    pub powered_effect: CardEffect,
    pub sideways_value: u32,
    /// When true, artifact is destroyed (moved to removed_cards) after powered play.
    pub destroy_on_powered: bool,
    /// Functional categories for the basic effect (e.g., Movement, Combat).
    pub basic_categories: &'static [CardCategory],
    /// Functional categories for the powered effect.
    pub powered_categories: &'static [CardCategory],
}

/// All 122 deed card IDs (basic actions including wound, hero cards, advanced actions, spells, and artifacts).
pub fn all_card_ids() -> Vec<&'static str> {
    BASIC_ACTION_IDS
        .iter()
        .chain(HERO_CARD_IDS.iter())
        .chain(ADVANCED_ACTION_IDS.iter())
        .chain(SPELL_IDS.iter())
        .chain(ARTIFACT_IDS.iter())
        .copied()
        .collect()
}

/// Look up any card by ID (basic action, hero-specific, advanced action, spell, or artifact).
pub fn get_card(id: &str) -> Option<CardDefinition> {
    get_basic_action_card(id)
        .or_else(|| get_hero_card(id))
        .or_else(|| get_advanced_action_card(id))
        .or_else(|| get_spell_card(id))
        .or_else(|| get_artifact_card(id))
}

/// Get the primary basic mana color of an action card (basic or advanced, NOT spells).
/// Returns `None` for wounds, spells, or unknown cards.
///
/// For the 4 Ultimate Edition dual-color Advanced Actions (`PoweredBy::Either`), this returns
/// only the primary `CardDefinition.color`. Prefer [`action_card_colors`] or [`card_has_color`]
/// for matching logic so both printed colors are respected.
pub fn get_card_color(id: &str) -> Option<BasicManaColor> {
    get_basic_action_card(id)
        .or_else(|| get_hero_card(id))
        .or_else(|| get_advanced_action_card(id))
        .and_then(|c| c.color.to_basic_mana_color())
}

fn push_unique_basic_color(
    colors: &mut arrayvec::ArrayVec<BasicManaColor, 2>,
    color: BasicManaColor,
) {
    if !colors.contains(&color) {
        let _ = colors.try_push(color);
    }
}

fn definition_colors(def: &CardDefinition) -> arrayvec::ArrayVec<BasicManaColor, 2> {
    let mut colors = arrayvec::ArrayVec::new();
    if matches!(
        def.card_type,
        DeedCardType::BasicAction | DeedCardType::AdvancedAction | DeedCardType::Spell
    ) {
        if let Some(primary) = def.color.to_basic_mana_color() {
            push_unique_basic_color(&mut colors, primary);
        }
        if let PoweredBy::Either(c1, c2) = def.powered_by {
            push_unique_basic_color(&mut colors, c1);
            push_unique_basic_color(&mut colors, c2);
        }
    }
    colors
}

/// All basic mana colors of an action or spell card (primary color first).
///
/// Returns 0 colors for wounds, artifacts (including colored Rings), and unknown IDs;
/// 1 color for single-color cards; and 2 colors for the 4 Ultimate Edition dual-color AAs.
pub fn card_colors(id: &str) -> arrayvec::ArrayVec<BasicManaColor, 2> {
    get_card(id).map_or_else(arrayvec::ArrayVec::new, |def| definition_colors(&def))
}

/// All basic mana colors of a Basic or Advanced Action card (including hero-specific actions).
///
/// Returns empty for wounds, spells, artifacts, and unknown IDs.
pub fn action_card_colors(id: &str) -> arrayvec::ArrayVec<BasicManaColor, 2> {
    get_basic_action_card(id)
        .or_else(|| get_hero_card(id))
        .or_else(|| get_advanced_action_card(id))
        .map_or_else(arrayvec::ArrayVec::new, |def| definition_colors(&def))
}

/// Whether `id` is an action or spell card that counts as `color` (including either printed
/// color of the 4 Ultimate Edition dual-color Advanced Actions).
pub fn card_has_color(id: &str, color: BasicManaColor) -> bool {
    card_colors(id).contains(&color)
}

/// Get the basic mana color of a spell card.
/// Returns `None` for non-spell cards.
pub fn get_spell_color(id: &str) -> Option<BasicManaColor> {
    get_spell_card(id).and_then(|c| c.color.to_basic_mana_color())
}

/// Normalized bitmask of upper-left card type icons for a Basic or Advanced Action card.
///
/// Takes the union of `basic_categories` and `powered_categories`, mapping
/// `CardCategory::Action` to `CardCategory::Special` (matching `state_encoder`).
/// Returns `0` for unknown cards, Wounds, Spells, or Artifacts.
pub fn action_card_category_mask(id: &str) -> u8 {
    let Some(def) = get_card(id) else {
        return 0;
    };
    if !matches!(
        def.card_type,
        DeedCardType::BasicAction | DeedCardType::AdvancedAction
    ) {
        return 0;
    }
    let mut mask = 0u8;
    for &cat in def.basic_categories.iter().chain(def.powered_categories.iter()) {
        mask |= match cat {
            CardCategory::Movement => 1 << 0,
            CardCategory::Combat => 1 << 1,
            CardCategory::Influence => 1 << 2,
            CardCategory::Healing => 1 << 3,
            CardCategory::Special | CardCategory::Action => 1 << 4,
            CardCategory::Banner => 0,
        };
    }
    mask
}

/// Whether `new_aa_id` can replace `old_card_id` under the Action Upgrades variant (#492):
/// `new_aa_id` must be an Advanced Action, `old_card_id` must be a Basic or Advanced Action,
/// and they must share either the same color or at least one normalized card type icon.
pub fn action_cards_match_for_upgrade(new_aa_id: &str, old_card_id: &str) -> bool {
    let (Some(new_def), Some(old_def)) = (get_card(new_aa_id), get_card(old_card_id)) else {
        return false;
    };
    if new_def.card_type != DeedCardType::AdvancedAction
        || !matches!(
            old_def.card_type,
            DeedCardType::BasicAction | DeedCardType::AdvancedAction
        )
    {
        return false;
    }
    let new_colors = action_card_colors(new_aa_id);
    let old_colors = action_card_colors(old_card_id);
    if new_colors.iter().any(|color| old_colors.contains(color)) {
        return true;
    }
    (action_card_category_mask(new_aa_id) & action_card_category_mask(old_card_id)) != 0
}

define_card_group!(
    /// Look up a basic action card by ID.
    pub fn get_basic_action_card,
    /// All 13 basic action card IDs (12 standard + wound).
    pub const BASIC_ACTION_IDS,
    [
        CARD_MARCH => ("march", march),
        CARD_STAMINA => ("stamina", stamina),
        CARD_SWIFTNESS => ("swiftness", swiftness),
        CARD_RAGE => ("rage", rage),
        CARD_DETERMINATION => ("determination", determination),
        CARD_TRANQUILITY => ("tranquility", tranquility),
        CARD_PROMISE => ("promise", promise),
        CARD_THREATEN => ("threaten", threaten),
        CARD_CRYSTALLIZE => ("crystallize", crystallize),
        CARD_MANA_DRAW => ("mana_draw", mana_draw),
        CARD_CONCENTRATION => ("concentration", concentration),
        CARD_IMPROVISATION => ("improvisation", improvisation),
        CARD_WOUND => ("wound", wound),
    ]
);

define_card_group!(
    /// Look up a hero-specific basic action card by ID.
    fn get_hero_card,
    /// All 16 hero-specific basic action card IDs (14 official + 2 inert legacy Ymirgh cards kept for CARD_VOCAB stability).
    pub const HERO_CARD_IDS,
    [
        CARD_ARYTHEA_BATTLE_VERSATILITY => ("arythea_battle_versatility", arythea_battle_versatility),
        CARD_TOVAK_COLD_TOUGHNESS => ("tovak_cold_toughness", tovak_cold_toughness),
        CARD_GOLDYX_WILL_FOCUS => ("goldyx_will_focus", goldyx_will_focus),
        CARD_NOROWAS_NOBLE_MANNERS => ("norowas_noble_manners", norowas_noble_manners),
        CARD_WOLFHAWK_SWIFT_REFLEXES => ("wolfhawk_swift_reflexes", wolfhawk_swift_reflexes),
        CARD_WOLFHAWK_TIRELESSNESS => ("wolfhawk_tirelessness", wolfhawk_tirelessness),
        CARD_KRANG_SAVAGE_HARVESTING => ("krang_savage_harvesting", krang_savage_harvesting),
        CARD_KRANG_RUTHLESS_COERCION => ("krang_ruthless_coercion", krang_ruthless_coercion),
        // WHY: Unofficial Ymirgh fan card excluded from Krang's starting deck, kept inert in HERO_CARD_IDS so CARD_VOCAB (v30) indices do not shift and invalidate existing v6/v30 RL checkpoints.
        CARD_KRANG_BATTLE_RAGE => ("krang_battle_rage", krang_battle_rage),
        CARD_BRAEVALAR_ONE_WITH_THE_LAND => ("braevalar_one_with_the_land", braevalar_one_with_the_land),
        CARD_BRAEVALAR_DRUIDIC_PATHS => ("braevalar_druidic_paths", braevalar_druidic_paths),
        CARD_TOVAK_INSTINCT => ("tovak_instinct", tovak_instinct),
        CARD_GOLDYX_CRYSTAL_JOY => ("goldyx_crystal_joy", goldyx_crystal_joy),
        CARD_NOROWAS_REJUVENATE => ("norowas_rejuvenate", norowas_rejuvenate),
        // WHY: Unofficial Ymirgh fan card excluded from Wolfhawk's starting deck, kept inert in HERO_CARD_IDS so CARD_VOCAB (v30) indices do not shift and invalidate existing v6/v30 RL checkpoints.
        CARD_AXE_THROW => ("axe_throw", axe_throw),
        CARD_ARYTHEA_MANA_PULL => ("arythea_mana_pull", arythea_mana_pull),
    ]
);

// =============================================================================
// Standard basic action cards (12 cards)
// =============================================================================

fn march() -> CardDefinition {
    CardDefinition {
        id: CARD_MARCH,
        name: "March",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::GainMove { amount: 2 },
        powered_effect: CardEffect::GainMove { amount: 4 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn stamina() -> CardDefinition {
    CardDefinition {
        id: CARD_STAMINA,
        name: "Stamina",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::GainMove { amount: 2 },
        powered_effect: CardEffect::GainMove { amount: 4 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn swiftness() -> CardDefinition {
    CardDefinition {
        id: CARD_SWIFTNESS,
        name: "Swiftness",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::GainMove { amount: 2 },
        powered_effect: CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Ranged,
            element: Element::Physical,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Combat],
    }
}

fn rage() -> CardDefinition {
    CardDefinition {
        id: CARD_RAGE,
        name: "Rage",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
        },
        powered_effect: CardEffect::GainAttack {
            amount: 4,
            combat_type: CombatType::Melee,
            element: Element::Physical,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn determination() -> CardDefinition {
    CardDefinition {
        id: CARD_DETERMINATION,
        name: "Determination",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
        },
        powered_effect: CardEffect::GainBlock {
            amount: 5,
            element: Element::Physical,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn tranquility() -> CardDefinition {
    CardDefinition {
        id: CARD_TRANQUILITY,
        name: "Tranquility",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainHealing { amount: 1 },
                CardEffect::DrawCards { count: 1 },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainHealing { amount: 2 },
                CardEffect::DrawCards { count: 2 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Healing],
    }
}

fn promise() -> CardDefinition {
    CardDefinition {
        id: CARD_PROMISE,
        name: "Promise",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::GainInfluence { amount: 2 },
        powered_effect: CardEffect::GainInfluence { amount: 4 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

fn threaten() -> CardDefinition {
    CardDefinition {
        id: CARD_THREATEN,
        name: "Threaten",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::GainInfluence { amount: 2 },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 5 },
                CardEffect::ChangeReputation { amount: -1 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

fn crystallize() -> CardDefinition {
    CardDefinition {
        id: CARD_CRYSTALLIZE,
        name: "Crystallize",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::ConvertManaToCrystal,
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Red),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Blue),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Green),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::White),
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn mana_draw() -> CardDefinition {
    CardDefinition {
        id: CARD_MANA_DRAW,
        name: "Mana Draw",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::ApplyModifier {
            effect: ModifierEffect::RuleOverride {
                rule: RuleOverride::ExtraSourceDie,
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        },
        powered_effect: CardEffect::ManaDrawPowered {
            dice_count: 1,
            tokens_per_die: 2,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn concentration() -> CardDefinition {
    CardDefinition {
        id: CARD_CONCENTRATION,
        name: "Concentration",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMana {
                    color: ManaColor::Blue,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::White,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::Red,
                    amount: 1,
                },
            ],
        },
        powered_effect: CardEffect::CardBoost { bonus: 2 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn improvisation() -> CardDefinition {
    CardDefinition {
        id: CARD_IMPROVISATION,
        name: "Improvisation",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::DiscardCost {
            count: 1,
            filter_wounds: true,
            wounds_only: false,
            then_effect: Box::new(CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 3 },
                    CardEffect::GainInfluence { amount: 3 },
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::GainBlock {
                        amount: 3,
                        element: Element::Physical,
                    },
                ],
            }),
        },
        powered_effect: CardEffect::DiscardCost {
            count: 1,
            filter_wounds: true,
            wounds_only: false,
            then_effect: Box::new(CardEffect::Choice {
                options: vec![
                    CardEffect::GainMove { amount: 5 },
                    CardEffect::GainInfluence { amount: 5 },
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                    CardEffect::GainBlock {
                        amount: 5,
                        element: Element::Physical,
                    },
                ],
            }),
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
    }
}

fn wound() -> CardDefinition {
    CardDefinition {
        id: CARD_WOUND,
        name: "Wound",
        color: CardColor::Wound,
        card_type: DeedCardType::Wound,
        powered_by: PoweredBy::None,
        basic_effect: CardEffect::Noop,
        powered_effect: CardEffect::Noop,
        sideways_value: 0,
        destroy_on_powered: false,
        basic_categories: &[],
        powered_categories: &[],
    }
}

// =============================================================================
// Hero-specific basic action cards
// =============================================================================

fn arythea_battle_versatility() -> CardDefinition {
    CardDefinition {
        id: CARD_ARYTHEA_BATTLE_VERSATILITY,
        name: "Battle Versatility",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
                CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 4,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 4,
                    element: Element::Physical,
                },
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Melee,
                    element: Element::Fire,
                },
                CardEffect::GainBlock {
                    amount: 3,
                    element: Element::Fire,
                },
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn tovak_cold_toughness() -> CardDefinition {
    CardDefinition {
        id: CARD_TOVAK_COLD_TOUGHNESS,
        name: "Cold Toughness",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 3,
                    element: Element::Ice,
                },
            ],
        },
        // PvP: Ice Block 5 + 1 per opponent mana spent during their attack.
        // PvE: Ice Block 5 + 1 per ability/resistance/attack color on the blocked enemy token.
        powered_effect: CardEffect::Conditional {
            condition: EffectCondition::InPvpCombat,
            then_effect: Box::new(CardEffect::Scaling {
                factor: ScalingFactor::PerOpponentAttackMana,
                base_effect: Box::new(CardEffect::GainBlock {
                    amount: 5,
                    element: Element::Ice,
                }),
                bonus_per_count: Some(1),
                maximum: None,
            }),
            else_effect: Some(Box::new(CardEffect::Compound {
                effects: vec![
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::ColdToughnessBlock {
                            element: Element::Ice,
                        },
                        duration: ModifierDuration::Combat,
                        scope: ModifierScope::SelfScope,
                    },
                    CardEffect::GainBlock {
                        amount: 5,
                        element: Element::Ice,
                    },
                ],
            })),
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn goldyx_will_focus() -> CardDefinition {
    CardDefinition {
        id: CARD_GOLDYX_WILL_FOCUS,
        name: "Will Focus",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMana {
                    color: ManaColor::Blue,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::White,
                    amount: 1,
                },
                CardEffect::GainMana {
                    color: ManaColor::Red,
                    amount: 1,
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Green),
                },
            ],
        },
        powered_effect: CardEffect::CardBoost { bonus: 3 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn norowas_noble_manners() -> CardDefinition {
    CardDefinition {
        id: CARD_NOROWAS_NOBLE_MANNERS,
        name: "Noble Manners",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::Conditional {
                    condition: EffectCondition::InInteraction,
                    then_effect: Box::new(CardEffect::GainFame { amount: 1 }),
                    else_effect: None,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 4 },
                CardEffect::Conditional {
                    condition: EffectCondition::InInteraction,
                    then_effect: Box::new(CardEffect::Compound {
                        effects: vec![
                            CardEffect::GainFame { amount: 1 },
                            CardEffect::ChangeReputation { amount: 1 },
                        ],
                    }),
                    else_effect: None,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

fn wolfhawk_swift_reflexes() -> CardDefinition {
    CardDefinition {
        id: CARD_WOLFHAWK_SWIFT_REFLEXES,
        name: "Swift Reflexes",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        attack_change: -1,
                        attack_minimum: 0,
                        single_attack_only: true,
                        ..SelectEnemyTemplate::new()
                    },
                },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        attack_change: -2,
                        attack_minimum: 0,
                        single_attack_only: true,
                        ..SelectEnemyTemplate::new()
                    },
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Combat],
    }
}

fn wolfhawk_tirelessness() -> CardDefinition {
    CardDefinition {
        id: CARD_WOLFHAWK_TIRELESSNESS,
        name: "Tirelessness",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MovementCardBonus {
                        amount: 1,
                        remaining: Some(1),
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MovementCardBonus {
                        amount: 1,
                        remaining: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn krang_savage_harvesting() -> CardDefinition {
    CardDefinition {
        id: CARD_KRANG_SAVAGE_HARVESTING,
        name: "Savage Harvesting",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::SavageHarvesting { remaining: Some(1) },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::SavageHarvesting { remaining: None },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Special],
        powered_categories: &[CardCategory::Movement, CardCategory::Special],
    }
}

fn krang_ruthless_coercion() -> CardDefinition {
    CardDefinition {
        id: CARD_KRANG_RUTHLESS_COERCION,
        name: "Ruthless Coercion",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RecruitDiscount {
                        discount: 2,
                        reputation_change: -1,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 6 },
                CardEffect::ChangeReputation { amount: -1 },
                CardEffect::ReadyUnitsForInfluence {
                    max_level: 2,
                    cost_per_level: 2,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

fn krang_battle_rage() -> CardDefinition {
    CardDefinition {
        id: CARD_KRANG_BATTLE_RAGE,
        name: "Battle Rage",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainAttack {
                    amount: 5,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::TakeWound,
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn braevalar_one_with_the_land() -> CardDefinition {
    CardDefinition {
        id: CARD_BRAEVALAR_ONE_WITH_THE_LAND,
        name: "One With The Land",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainHealing { amount: 1 },
                CardEffect::GainBlock { amount: 2, element: Element::Physical },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::GainHealing { amount: 2 },
                CardEffect::TerrainBasedBlock { bonus: 0 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Healing, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Healing, CardCategory::Combat],
    }
}

fn braevalar_druidic_paths() -> CardDefinition {
    CardDefinition {
        id: CARD_BRAEVALAR_DRUIDIC_PATHS,
        name: "Druidic Paths",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::SelectHexForCostReduction {
                    reduction: -1,
                    minimum_cost: 2,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::SelectTerrainForCostReduction {
                    reduction: -1,
                    minimum_cost: 2,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn tovak_instinct() -> CardDefinition {
    CardDefinition {
        id: CARD_TOVAK_INSTINCT,
        name: "Instinct",
        color: CardColor::Red,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::GainInfluence { amount: 4 },
                CardEffect::GainAttack {
                    amount: 4,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 4,
                    element: Element::Physical,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
    }
}

fn goldyx_crystal_joy() -> CardDefinition {
    CardDefinition {
        id: CARD_GOLDYX_CRYSTAL_JOY,
        name: "Crystal Joy",
        color: CardColor::Blue,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ConvertManaToCrystal,
                CardEffect::ScheduleEndTurn {
                    effect: CardEndTurnEffect::OfferDiscardReclaim { allow_wounds: false },
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::Choice {
                    options: vec![
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Red),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Blue),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Green),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::White),
                },
            ],
                },
                CardEffect::ScheduleEndTurn {
                    effect: CardEndTurnEffect::OfferDiscardReclaim { allow_wounds: true },
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn norowas_rejuvenate() -> CardDefinition {
    CardDefinition {
        id: CARD_NOROWAS_REJUVENATE,
        name: "Rejuvenate",
        color: CardColor::Green,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainHealing { amount: 1 },
                CardEffect::DrawCards { count: 1 },
                CardEffect::GainMana {
                    color: ManaColor::Green,
                    amount: 1,
                },
                CardEffect::ReadyUnit { max_level: 2 },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainHealing { amount: 2 },
                CardEffect::DrawCards { count: 2 },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Green),
                },
                CardEffect::ReadyUnit { max_level: 3 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Healing],
    }
}

fn axe_throw() -> CardDefinition {
    CardDefinition {
        id: CARD_AXE_THROW,
        name: "Axe Throw",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainAttack {
                    amount: 1,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
            ],
        },
        powered_effect: CardEffect::AttackWithDefeatBonus {
            amount: 3,
            combat_type: CombatType::Ranged,
            element: Element::Physical,
            reputation_per_defeat: 0,
            fame_per_defeat: 1,
            armor_reduction_per_defeat: 0,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn arythea_mana_pull() -> CardDefinition {
    CardDefinition {
        id: CARD_ARYTHEA_MANA_PULL,
        name: "Mana Pull",
        color: CardColor::White,
        card_type: DeedCardType::BasicAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::ExtraSourceDie,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::BlackAsAnyColor,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::ManaDrawPowered {
            dice_count: 2,
            tokens_per_die: 1,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

// =============================================================================
// Advanced action cards
// =============================================================================

define_card_group!(
    /// Look up an advanced action card by ID.
    pub fn get_advanced_action_card,
    /// All 44 advanced action card IDs in canonical offer-deck shuffle order.
    pub const ADVANCED_ACTION_IDS,
    [
        // Red (10)
        CARD_BLOOD_RAGE => ("blood_rage", blood_rage),
        CARD_INTIMIDATE => ("intimidate", intimidate),
        CARD_BLOOD_RITUAL => ("blood_ritual", blood_ritual),
        CARD_COUNTERATTACK => ("counterattack", counterattack),
        CARD_FIRE_BOLT => ("fire_bolt", fire_bolt),
        CARD_INTO_THE_HEAT => ("into_the_heat", into_the_heat),
        CARD_DECOMPOSE => ("decompose", decompose),
        CARD_RITUAL_ATTACK => ("ritual_attack", ritual_attack),
        CARD_MAXIMAL_EFFECT => ("maximal_effect", maximal_effect),
        CARD_BLOOD_OF_ANCIENTS => ("blood_of_ancients", blood_of_ancients),
        // Blue (10)
        CARD_ICE_BOLT => ("ice_bolt", ice_bolt),
        CARD_STEADY_TEMPO => ("steady_tempo", steady_tempo),
        CARD_FROST_BRIDGE => ("frost_bridge", frost_bridge),
        CARD_ICE_SHIELD => ("ice_shield", ice_shield),
        CARD_TEMPORAL_PORTAL => ("temporal_portal", temporal_portal),
        CARD_PURE_MAGIC => ("pure_magic", pure_magic),
        CARD_SHIELD_BASH => ("shield_bash", shield_bash),
        CARD_CRYSTAL_MASTERY => ("crystal_mastery", crystal_mastery),
        CARD_MAGIC_TALENT => ("magic_talent", magic_talent),
        CARD_SPELL_FORGE => ("spell_forge", spell_forge),
        // Green (11)
        CARD_REFRESHING_WALK => ("refreshing_walk", refreshing_walk),
        CARD_IN_NEED => ("in_need", in_need),
        CARD_CRUSHING_BOLT => ("crushing_bolt", crushing_bolt),
        CARD_AMBUSH => ("ambush", ambush),
        CARD_PATH_FINDING => ("path_finding", path_finding),
        CARD_MOUNTAIN_LORE => ("mountain_lore", mountain_lore),
        CARD_FORCE_OF_NATURE => ("force_of_nature", force_of_nature),
        CARD_REGENERATION => ("regeneration", regeneration),
        CARD_STOUT_RESOLVE => ("stout_resolve", stout_resolve),
        CARD_TRAINING => ("training", training),
        CARD_POWER_OF_CRYSTALS => ("power_of_crystals", power_of_crystals),
        // White (10)
        CARD_SWIFT_BOLT => ("swift_bolt", swift_bolt),
        CARD_AGILITY => ("agility", agility),
        CARD_DIPLOMACY => ("diplomacy", diplomacy),
        CARD_SONG_OF_WIND => ("song_of_wind", song_of_wind),
        CARD_HEROIC_TALE => ("heroic_tale", heroic_tale),
        CARD_LEARNING => ("learning", learning),
        CARD_CHIVALRY => ("chivalry", chivalry),
        CARD_MANA_STORM => ("mana_storm", mana_storm),
        CARD_PEACEFUL_MOMENT => ("peaceful_moment", peaceful_moment),
        CARD_DODGE_AND_WEAVE => ("dodge_and_weave", dodge_and_weave),
        // Dual (3)
        CARD_EXPLOSIVE_BOLT => ("explosive_bolt", explosive_bolt),
        CARD_RUSH_OF_ADRENALINE => ("rush_of_adrenaline", rush_of_adrenaline),
        CARD_CHILLING_STARE => ("chilling_stare", chilling_stare),
    ]
);

/// Helper: Choice of any mana color (red, blue, green, white, gold, black).
fn gain_mana_any_color() -> CardEffect {
    CardEffect::Choice {
        options: vec![
            CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
            CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
            CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
            CardEffect::GainMana { color: ManaColor::White, amount: 1 },
            CardEffect::GainMana { color: ManaColor::Gold, amount: 1 },
            CardEffect::GainMana { color: ManaColor::Black, amount: 1 },
        ],
    }
}

// --- Red Advanced Actions ---

fn blood_rage() -> CardDefinition {
    CardDefinition {
        id: CARD_BLOOD_RAGE,
        name: "Blood Rage",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::TakeWound,
                        CardEffect::GainAttack {
                            amount: 5,
                            combat_type: CombatType::Melee,
                            element: Element::Physical,
                        },
                    ],
                },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 4,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::TakeWound,
                        CardEffect::GainAttack {
                            amount: 9,
                            combat_type: CombatType::Melee,
                            element: Element::Physical,
                        },
                    ],
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn intimidate() -> CardDefinition {
    CardDefinition {
        id: CARD_INTIMIDATE,
        name: "Intimidate",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::Choice {
                    options: vec![
                        CardEffect::GainInfluence { amount: 4 },
                        CardEffect::GainAttack {
                            amount: 3,
                            combat_type: CombatType::Melee,
                            element: Element::Physical,
                        },
                    ],
                },
                CardEffect::ChangeReputation { amount: -1 },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::Choice {
                    options: vec![
                        CardEffect::GainInfluence { amount: 8 },
                        CardEffect::GainAttack {
                            amount: 7,
                            combat_type: CombatType::Melee,
                            element: Element::Physical,
                        },
                    ],
                },
                CardEffect::ChangeReputation { amount: -2 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Influence, CardCategory::Combat],
    }
}

fn blood_ritual() -> CardDefinition {
    CardDefinition {
        id: CARD_BLOOD_RITUAL,
        name: "Blood Ritual",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::TakeWound,
                CardEffect::GainCrystal { color: Some(BasicManaColor::Red) },
                gain_mana_any_color(),
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::TakeWound,
                gain_mana_any_color(),
                gain_mana_any_color(),
                gain_mana_any_color(),
                CardEffect::Choice {
                    options: vec![
                        CardEffect::ConvertManaToCrystal,
                        CardEffect::Noop,
                    ],
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn counterattack() -> CardDefinition {
    CardDefinition {
        id: CARD_COUNTERATTACK,
        name: "Counterattack",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Scaling {
            factor: ScalingFactor::PerEnemyBlocked,
            base_effect: Box::new(CardEffect::GainAttack {
                amount: 2,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            }),
            bonus_per_count: Some(2),
            maximum: None,
        },
        powered_effect: CardEffect::Scaling {
            factor: ScalingFactor::PerEnemyBlocked,
            base_effect: Box::new(CardEffect::GainAttack {
                amount: 4,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            }),
            bonus_per_count: Some(3),
            maximum: None,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn fire_bolt() -> CardDefinition {
    CardDefinition {
        id: CARD_FIRE_BOLT,
        name: "Fire Bolt",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::GainCrystal { color: Some(BasicManaColor::Red) },
        powered_effect: CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Ranged,
            element: Element::Fire,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Combat],
    }
}

fn into_the_heat() -> CardDefinition {
    CardDefinition {
        id: CARD_INTO_THE_HEAT,
        name: "Into the Heat",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::UnitCombatBonus {
                        attack_bonus: 2,
                        block_bonus: 2,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::AllUnits,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::UnitsCannotAbsorbDamage,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::UnitCombatBonus {
                        attack_bonus: 3,
                        block_bonus: 3,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::AllUnits,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::UnitsCannotAbsorbDamage,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- Blue Advanced Actions ---

fn ice_bolt() -> CardDefinition {
    CardDefinition {
        id: CARD_ICE_BOLT,
        name: "Ice Bolt",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::GainCrystal { color: Some(BasicManaColor::Blue) },
        powered_effect: CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Ranged,
            element: Element::Ice,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Combat],
    }
}

fn steady_tempo() -> CardDefinition {
    CardDefinition {
        id: CARD_STEADY_TEMPO,
        name: "Steady Tempo",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ScheduleEndTurn {
                    effect: CardEndTurnEffect::OfferDeckPlacement {
                        destination: CardDeckPosition::Bottom,
                        requires_non_empty_deck: true,
                    },
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ScheduleEndTurn {
                    effect: CardEndTurnEffect::OfferDeckPlacement {
                        destination: CardDeckPosition::Top,
                        requires_non_empty_deck: false,
                    },
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn frost_bridge() -> CardDefinition {
    CardDefinition {
        id: CARD_FROST_BRIDGE,
        name: "Frost Bridge",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Swamp),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(1),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Lake),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(1),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Swamp),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(1),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

// --- Green Advanced Actions ---

fn refreshing_walk() -> CardDefinition {
    CardDefinition {
        id: CARD_REFRESHING_WALK,
        name: "Refreshing Walk",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Conditional {
            condition: EffectCondition::InCombat,
            then_effect: Box::new(CardEffect::GainMove { amount: 2 }),
            else_effect: Some(Box::new(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 2 },
                    CardEffect::GainHealing { amount: 1 },
                ],
            })),
        },
        powered_effect: CardEffect::Conditional {
            condition: EffectCondition::InCombat,
            then_effect: Box::new(CardEffect::GainMove { amount: 4 }),
            else_effect: Some(Box::new(CardEffect::Compound {
                effects: vec![
                    CardEffect::GainMove { amount: 4 },
                    CardEffect::GainHealing { amount: 2 },
                ],
            })),
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Healing],
        powered_categories: &[CardCategory::Movement, CardCategory::Healing],
    }
}

fn in_need() -> CardDefinition {
    CardDefinition {
        id: CARD_IN_NEED,
        name: "In Need",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Scaling {
            factor: ScalingFactor::PerWoundTotal,
            base_effect: Box::new(CardEffect::GainInfluence { amount: 3 }),
            bonus_per_count: Some(1),
            maximum: None,
        },
        powered_effect: CardEffect::Scaling {
            factor: ScalingFactor::PerWoundTotal,
            base_effect: Box::new(CardEffect::GainInfluence { amount: 5 }),
            bonus_per_count: Some(2),
            maximum: None,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

fn crushing_bolt() -> CardDefinition {
    CardDefinition {
        id: CARD_CRUSHING_BOLT,
        name: "Crushing Bolt",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::GainCrystal { color: Some(BasicManaColor::Green) },
        powered_effect: CardEffect::GainAttack {
            amount: 3,
            combat_type: CombatType::Siege,
            element: Element::Physical,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Combat],
    }
}

fn ambush() -> CardDefinition {
    CardDefinition {
        id: CARD_AMBUSH,
        name: "Ambush",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::AttackBlockCardBonus {
                        attack_bonus: 1,
                        block_bonus: 2,
                        ranged_siege_attack_bonus: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::AttackBlockCardBonus {
                        attack_bonus: 2,
                        block_bonus: 4,
                        ranged_siege_attack_bonus: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn path_finding() -> CardDefinition {
    CardDefinition {
        id: CARD_PATH_FINDING,
        name: "Path Finding",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::All,
                        amount: -1,
                        minimum: 2,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Plains),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Hills),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Forest),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Wasteland),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Desert),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Swamp),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

fn mountain_lore() -> CardDefinition {
    CardDefinition {
        id: CARD_MOUNTAIN_LORE,
        name: "Mountain Lore",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 3 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MountainLoreHandLimit {
                        hills_bonus: 1,
                        mountain_bonus: 0,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 5 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Mountain),
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(5),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainSafe {
                        terrain: TerrainOrAll::Specific(Terrain::Mountain),
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MountainLoreHandLimit {
                        hills_bonus: 1,
                        mountain_bonus: 2,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

/// Regeneration: Heal 1 + Ready unit (level ≤ 2) / Heal 2 + Ready unit (level ≤ 3)
fn regeneration() -> CardDefinition {
    CardDefinition {
        id: CARD_REGENERATION,
        name: "Regeneration",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainHealing { amount: 1 },
                CardEffect::ReadyUnit { max_level: 2 },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainHealing { amount: 2 },
                CardEffect::ReadyUnit { max_level: 3 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Healing],
    }
}

/// Force of Nature: Grant unit Physical resistance / Choice(Siege 3, Block 6)
fn force_of_nature() -> CardDefinition {
    CardDefinition {
        id: CARD_FORCE_OF_NATURE,
        name: "Force of Nature",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        // Basic: Select unit, grant Physical resistance
        basic_effect: CardEffect::SelectUnitForModifier {
            modifier: ModifierEffect::GrantResistances {
                resistances: vec![ResistanceElement::Physical],
            },
            duration: ModifierDuration::Combat,
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 6,
                    element: Element::Physical,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- White Advanced Actions ---

fn swift_bolt() -> CardDefinition {
    CardDefinition {
        id: CARD_SWIFT_BOLT,
        name: "Swift Bolt",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::GainCrystal { color: Some(BasicManaColor::White) },
        powered_effect: CardEffect::GainAttack {
            amount: 4,
            combat_type: CombatType::Ranged,
            element: Element::Physical,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Combat],
    }
}

fn agility() -> CardDefinition {
    CardDefinition {
        id: CARD_AGILITY,
        name: "Agility",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MoveToAttackConversion {
                        cost_per_point: 1,
                        attack_type: CombatValueType::Attack,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::MoveCardsInCombat,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MoveToAttackConversion {
                        cost_per_point: 1,
                        attack_type: CombatValueType::Attack,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::MoveToAttackConversion {
                        cost_per_point: 2,
                        attack_type: CombatValueType::Ranged,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::MoveCardsInCombat,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Combat],
    }
}

fn diplomacy() -> CardDefinition {
    CardDefinition {
        id: CARD_DIPLOMACY,
        name: "Diplomacy",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::InfluenceToBlockConversion {
                        cost_per_point: 1,
                        element: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::InfluenceCardsInCombat,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 4 },
                CardEffect::Choice {
                    options: vec![
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::InfluenceToBlockConversion {
                                cost_per_point: 1,
                                element: Some(Element::Ice),
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::InfluenceToBlockConversion {
                                cost_per_point: 1,
                                element: Some(Element::Fire),
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                    ],
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::InfluenceCardsInCombat,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Influence, CardCategory::Combat],
    }
}

// --- Red/White Dual Advanced Actions ---

/// Explosive Bolt: Take wound + gain 2 crystals / Ranged 3 with armor reduction on defeat
fn explosive_bolt() -> CardDefinition {
    CardDefinition {
        id: CARD_EXPLOSIVE_BOLT,
        name: "Explosive Bolt",
        color: CardColor::Red, // dual Red/White
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Either(BasicManaColor::White, BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::TakeWound,
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::White),
                },
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Red),
                },
            ],
        },
        // Powered: Ranged 3. For each enemy defeated, another enemy gets Armor -1.
        powered_effect: CardEffect::AttackWithDefeatBonus {
            amount: 3,
            combat_type: CombatType::Ranged,
            element: Element::Physical,
            reputation_per_defeat: 0,
            fame_per_defeat: 0,
            armor_reduction_per_defeat: 1,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- Blue Advanced Actions (continued) ---

/// Ice Shield: Block 3 ice / Block 3 ice + reduce enemy armor by 3
fn ice_shield() -> CardDefinition {
    CardDefinition {
        id: CARD_ICE_SHIELD,
        name: "Ice Shield",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::GainBlock {
            amount: 3,
            element: Element::Ice,
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainBlock {
                    amount: 3,
                    element: Element::Ice,
                },
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        exclude_resistance: Some(ResistanceElement::Ice),
                        armor_change: -3,
                        armor_minimum: 1,
                        ..SelectEnemyTemplate::new()
                    },
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Temporal Portal: Move 1, all terrain costs 1, no rampaging provoke, +1 hand limit /
///   Choice(Move 2 + same + HL 1, Move 1 + same + HL 2)
fn temporal_portal() -> CardDefinition {
    CardDefinition {
        id: CARD_TEMPORAL_PORTAL,
        name: "Temporal Portal",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 1 },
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
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreWallCost,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::HandLimitBonus { bonus: 1 },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::GainMove { amount: 2 },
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
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::RuleOverride {
                                rule: RuleOverride::IgnoreWallCost,
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                        CardEffect::HandLimitBonus { bonus: 1 },
                    ],
                },
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::GainMove { amount: 1 },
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
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::RuleOverride {
                                rule: RuleOverride::IgnoreWallCost,
                            },
                            duration: ModifierDuration::Turn,
                            scope: ModifierScope::SelfScope,
                        },
                        CardEffect::HandLimitBonus { bonus: 2 },
                    ],
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Action],
        powered_categories: &[CardCategory::Action],
    }
}

// --- White Advanced Actions (continued) ---

/// Song of Wind: Move 2 + reduce plains/desert/wasteland costs /
///   Move 2 + deeper reductions + optional mana pay for lake traversal
fn song_of_wind() -> CardDefinition {
    CardDefinition {
        id: CARD_SONG_OF_WIND,
        name: "Song of Wind",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Plains),
                        amount: -1,
                        minimum: 0,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Desert),
                        amount: -1,
                        minimum: 0,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::Specific(Terrain::Wasteland),
                        amount: -1,
                        minimum: 0,
                        replace_cost: None,
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        // Powered: Same but -2 reductions + optional blue mana pay for lake cost 0
        powered_effect: CardEffect::SongOfWindPowered { move_boost: 0 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

/// Heroic Tale: Influence 3 + rep per recruit / Influence 6 + rep+fame per recruit
fn heroic_tale() -> CardDefinition {
    CardDefinition {
        id: CARD_HEROIC_TALE,
        name: "Heroic Tale",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 3 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RecruitmentBonus {
                        reputation_per_recruit: 1,
                        fame_per_recruit: 0,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 6 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RecruitmentBonus {
                        reputation_per_recruit: 1,
                        fame_per_recruit: 1,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

/// Learning: Influence 2 + recruit AA at cost 6 to discard / Influence 4 + recruit AA at cost 9 to hand
fn learning() -> CardDefinition {
    CardDefinition {
        id: CARD_LEARNING,
        name: "Learning",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::LearningDiscount {
                        cost: 6,
                        destination: LearningDestination::Discard,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::LearningDiscount {
                        cost: 9,
                        destination: LearningDestination::Hand,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence, CardCategory::Special],
        powered_categories: &[CardCategory::Influence, CardCategory::Special],
    }
}

/// Chivalry: Attack 3 or Attack 2 + rep +1/defeat / Attack 6 or Attack 4 + rep +1 + fame +1/defeat
fn stout_resolve() -> CardDefinition {
    CardDefinition {
        id: CARD_STOUT_RESOLVE,
        name: "Stout Resolve",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        // Basic: DiscardForBonus(Move2/Inf2/Atk2/Blk2, bonus=1, max=1, WoundOnly)
        basic_effect: CardEffect::DiscardForBonus {
            choice_options: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainInfluence { amount: 2 },
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 2,
                    element: Element::Physical,
                },
            ],
            bonus_per_card: 1,
            max_discards: 1,
            discard_filter: DiscardForBonusFilter::WoundOnly,
        },
        // Powered: DiscardForBonus(Move3/Inf3/Atk3/Blk3, bonus=2, max=u32::MAX, AnyMaxOneWound)
        powered_effect: CardEffect::DiscardForBonus {
            choice_options: vec![
                CardEffect::GainMove { amount: 3 },
                CardEffect::GainInfluence { amount: 3 },
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::GainBlock {
                    amount: 3,
                    element: Element::Physical,
                },
            ],
            bonus_per_card: 2,
            max_discards: u32::MAX, // Infinity — unlimited discards
            discard_filter: DiscardForBonusFilter::AnyMaxOneWound,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
    }
}

// --- Blue Advanced Actions (continued) ---

fn shield_bash() -> CardDefinition {
    CardDefinition {
        id: CARD_SHIELD_BASH,
        name: "Shield Bash",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        // Basic: Block 3 (Physical). countsTwiceAgainstSwift handled in combat resolution.
        basic_effect: CardEffect::GainBlock {
            amount: 3,
            element: Element::Physical,
        },
        // Powered: Block 5 + on successful block, excess block reduces enemy armor (min 1)
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainBlock {
                    amount: 5,
                    element: Element::Physical,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::ShieldBashArmorReduction,
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- Blue Advanced Actions (continued) ---

/// Pure Magic: pay a mana token, gain effect based on color.
/// Basic: value 4. Powered: value 7.
fn pure_magic() -> CardDefinition {
    CardDefinition {
        id: CARD_PURE_MAGIC,
        name: "Pure Magic",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::PureMagic { amount: 4 },
        powered_effect: CardEffect::PureMagic { amount: 7 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Movement, CardCategory::Influence, CardCategory::Combat],
    }
}

// --- Red Advanced Actions (continued) ---

/// Decompose: discard action card → gain crystals based on card color.
/// Basic: gain 2 crystals of matching color. Powered: gain 1 crystal of each non-matching.
fn decompose() -> CardDefinition {
    CardDefinition {
        id: CARD_DECOMPOSE,
        name: "Decompose",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Decompose {
            mode: EffectMode::Basic,
        },
        powered_effect: CardEffect::Decompose {
            mode: EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Ritual Attack: throw away another action card → color-based attack.
/// Basic: Red→Attack 5, Blue→Ice 3, White→Ranged 3, Green→Siege 2.
/// Powered: Red→Fire 6, Blue→ColdFire 4, White→Ranged Fire 4, Green→Siege Fire 3.
fn ritual_attack() -> CardDefinition {
    CardDefinition {
        id: CARD_RITUAL_ATTACK,
        name: "Ritual Attack",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::DiscardForAttack {
            attacks_by_color: vec![
                (
                    BasicManaColor::Red,
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Melee,
                        element: Element::Physical,
                    },
                ),
                (
                    BasicManaColor::Blue,
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Melee,
                        element: Element::Ice,
                    },
                ),
                (
                    BasicManaColor::White,
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Ranged,
                        element: Element::Physical,
                    },
                ),
                (
                    BasicManaColor::Green,
                    CardEffect::GainAttack {
                        amount: 2,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    },
                ),
            ],
            destination: HandCardDestination::Removed,
        },
        powered_effect: CardEffect::DiscardForAttack {
            attacks_by_color: vec![
                (
                    BasicManaColor::Red,
                    CardEffect::GainAttack {
                        amount: 6,
                        combat_type: CombatType::Melee,
                        element: Element::Fire,
                    },
                ),
                (
                    BasicManaColor::Blue,
                    CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Melee,
                        element: Element::ColdFire,
                    },
                ),
                (
                    BasicManaColor::White,
                    CardEffect::GainAttack {
                        amount: 4,
                        combat_type: CombatType::Ranged,
                        element: Element::Fire,
                    },
                ),
                (
                    BasicManaColor::Green,
                    CardEffect::GainAttack {
                        amount: 3,
                        combat_type: CombatType::Siege,
                        element: Element::Fire,
                    },
                ),
            ],
            destination: HandCardDestination::Removed,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- White Advanced Actions ---

fn chivalry() -> CardDefinition {
    CardDefinition {
        id: CARD_CHIVALRY,
        name: "Chivalry",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        // Basic: Choice(Attack 3, AttackWithDefeatBonus(2, rep+1/defeat))
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::AttackWithDefeatBonus {
                    amount: 2,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                    reputation_per_defeat: 1,
                    fame_per_defeat: 0,
                    armor_reduction_per_defeat: 0,
                },
            ],
        },
        // Powered: Choice(Attack 6, AttackWithDefeatBonus(4, rep+1/defeat, fame+1/defeat))
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 6,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::AttackWithDefeatBonus {
                    amount: 4,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                    reputation_per_defeat: 1,
                    fame_per_defeat: 1,
                    armor_reduction_per_defeat: 0,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// =============================================================================
// Missing Advanced Actions (12 new)
// =============================================================================

/// Maximal Effect: Choose basic effect of any card in hand, play at double value.
fn maximal_effect() -> CardDefinition {
    CardDefinition {
        id: CARD_MAXIMAL_EFFECT,
        name: "Maximal Effect",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::MaximalEffect {
            mode: EffectMode::Basic,
        },
        powered_effect: CardEffect::MaximalEffect {
            mode: EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Blood of Ancients: Basic: select AA from offer, play basic for free.
/// Powered: take wound, select AA from offer, play powered for free.
fn blood_of_ancients() -> CardDefinition {
    CardDefinition {
        id: CARD_BLOOD_OF_ANCIENTS,
        name: "Blood of Ancients",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::BloodOfAncientsBasic,
        powered_effect: CardEffect::BloodOfAncientsPowered,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Crystal Mastery: Basic: convert crystal to 2 mana tokens of that color.
/// Powered: activate crystal mastery powered flag (crystals not consumed when used).
fn crystal_mastery() -> CardDefinition {
    CardDefinition {
        id: CARD_CRYSTAL_MASTERY,
        name: "Crystal Mastery",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::CrystalMasteryBasic,
        powered_effect: CardEffect::CrystalMasteryPowered,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Magic Talent: Basic: discard a colored card to cast a same-color spell from the offer
/// (paying its normal mana; the spell remains in the offer).
/// Powered: pay a mana of any color to gain a spell of that color from the offer to discard.
fn magic_talent() -> CardDefinition {
    CardDefinition {
        id: CARD_MAGIC_TALENT,
        name: "Magic Talent",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::MagicTalentBasic,
        powered_effect: CardEffect::MagicTalentPowered,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Spell Forge: Basic: gain spell from offer to discard.
/// Powered: gain spell from offer to hand + gain crystal of spell color.
fn spell_forge() -> CardDefinition {
    CardDefinition {
        id: CARD_SPELL_FORGE,
        name: "Spell Forge",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::SpellForgeBasic,
        powered_effect: CardEffect::SpellForgePowered,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Training: Gain AA from offer to discard (cost 0).
fn training() -> CardDefinition {
    CardDefinition {
        id: CARD_TRAINING,
        name: "Training",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Training {
            mode: EffectMode::Basic,
        },
        powered_effect: CardEffect::Training {
            mode: EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Power of Crystals: Basic: gain a crystal of a color you do not have yet.
/// Powered: outside combat, choose Move 4, Heal 2, or Draw 2; then for each complete set of all 4 crystal colors in Inventory, independently choose Move 2, Heal 1, or Draw 1.
fn power_of_crystals() -> CardDefinition {
    CardDefinition {
        id: CARD_POWER_OF_CRYSTALS,
        name: "Power of Crystals",
        color: CardColor::Green,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Either(BasicManaColor::Green, BasicManaColor::Blue),
        basic_effect: CardEffect::PowerOfCrystalsBasic,
        powered_effect: CardEffect::PowerOfCrystalsPowered { move_boost: 0 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement, CardCategory::Healing, CardCategory::Special],
        powered_categories: &[CardCategory::Movement, CardCategory::Healing, CardCategory::Special],
    }
}

/// Mana Storm: Basic: select a basic die from the Source, gain a crystal of its color, and reroll it.
/// Powered: reroll all in-Source dice, grant 3 extra Source dice, and let Black/Gold Source dice count as any basic color this turn.
fn mana_storm() -> CardDefinition {
    CardDefinition {
        id: CARD_MANA_STORM,
        name: "Mana Storm",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::ManaStormBasic,
        powered_effect: CardEffect::ManaStormPowered,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Peaceful Moment: Multiple non-combat utility options (convert mana, heal, refresh).
fn peaceful_moment() -> CardDefinition {
    CardDefinition {
        id: CARD_PEACEFUL_MOMENT,
        name: "Peaceful Moment",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 3 },
                CardEffect::PeacefulMomentAction {
                    influence: 3,
                    allow_refresh: false,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 6 },
                CardEffect::PeacefulMomentAction {
                    influence: 6,
                    allow_refresh: true,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence, CardCategory::Action],
        powered_categories: &[CardCategory::Influence, CardCategory::Action],
    }
}

/// Dodge and Weave (295/377): reduce one enemy attack by 2 (powered: one by 4 or two by 2);
/// gain Attack 1 (powered: 2) in the Attack phase if no Wounds were added to hand in previous combat phases.
fn dodge_and_weave() -> CardDefinition {
    CardDefinition {
        id: CARD_DODGE_AND_WEAVE,
        name: "Dodge and Weave",
        color: CardColor::White,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::DodgeAndWeave {
            mode: EffectMode::Basic,
        },
        powered_effect: CardEffect::DodgeAndWeave {
            mode: EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Rush of Adrenaline (UE267/377): Red/Green dual-color card.
/// Basic: For each of the first three Wounds you take to your hand this turn, draw a card.
/// Powered: After taking the first Wound to your hand this turn, throw it away and draw a card.
/// For each of the next three Wounds you take, draw a card.
fn rush_of_adrenaline() -> CardDefinition {
    CardDefinition {
        id: CARD_RUSH_OF_ADRENALINE,
        name: "Rush of Adrenaline",
        color: CardColor::Red,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Either(BasicManaColor::Red, BasicManaColor::Green),
        basic_effect: CardEffect::RushOfAdrenaline {
            mode: EffectMode::Basic,
        },
        powered_effect: CardEffect::RushOfAdrenaline {
            mode: EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Chilling Stare: Dual Blue card. Select enemy, reduce armor / paralyze.
fn chilling_stare() -> CardDefinition {
    CardDefinition {
        id: CARD_CHILLING_STARE,
        name: "Chilling Stare",
        color: CardColor::Blue,
        card_type: DeedCardType::AdvancedAction,
        powered_by: PoweredBy::Either(BasicManaColor::Blue, BasicManaColor::White),
        // Basic: Influence 3 OR select non-ice-resistant enemy → nullify all attack abilities
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainInfluence { amount: 3 },
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        exclude_resistance: Some(ResistanceElement::Ice),
                        nullify_all_attack_abilities: true,
                        ..SelectEnemyTemplate::new()
                    },
                },
            ],
        },
        // Powered: Influence 5 OR select non-AI non-ice-resistant enemy → skip attack
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainInfluence { amount: 5 },
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        exclude_arcane_immune: true,
                        exclude_resistance: Some(ResistanceElement::Ice),
                        skip_attack: true,
                        ..SelectEnemyTemplate::new()
                    },
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence, CardCategory::Combat],
        powered_categories: &[CardCategory::Influence, CardCategory::Combat],
    }
}

// =============================================================================
// Spell cards (24)
// =============================================================================

define_card_group!(
    /// Look up a spell card by ID.
    pub fn get_spell_card,
    /// All 24 spell card IDs in canonical offer-deck shuffle order (6 per color:
    /// Red, Blue, Green, White). Preserve index order so seeded offer-deck shuffles
    /// stay deterministic across replays and baseline fixtures.
    pub const SPELL_IDS,
    [
        // Red (6; CARD_TREMOR is Green, kept in place for canonical shuffle order)
        CARD_FIREBALL => ("fireball", fireball),
        CARD_FLAME_WALL => ("flame_wall", flame_wall),
        CARD_TREMOR => ("tremor", tremor), // Green
        CARD_MANA_MELTDOWN => ("mana_meltdown", mana_meltdown),
        CARD_DEMOLISH => ("demolish", demolish),
        CARD_BURNING_SHIELD => ("burning_shield", burning_shield),
        CARD_OFFERING => ("offering", offering),
        // Blue (6)
        CARD_SNOWSTORM => ("snowstorm", snowstorm),
        CARD_CHILL => ("chill", chill),
        CARD_MIST_FORM => ("mist_form", mist_form),
        CARD_MANA_CLAIM => ("mana_claim", mana_claim),
        CARD_SPACE_BENDING => ("space_bending", space_bending),
        CARD_MANA_BOLT => ("mana_bolt", mana_bolt),
        // Green (6 total: Restoration, Energy Flow, Underground Travel, Meditation, Tremor, Cure)
        CARD_RESTORATION => ("restoration", restoration),
        CARD_ENERGY_FLOW => ("energy_flow", energy_flow),
        CARD_UNDERGROUND_TRAVEL => ("underground_travel", underground_travel),
        CARD_MEDITATION => ("meditation", meditation),
        // White (6; CARD_CURE is Green, kept in place for canonical shuffle order)
        CARD_WHIRLWIND => ("whirlwind", whirlwind),
        CARD_EXPOSE => ("expose", expose),
        CARD_CURE => ("cure", cure), // Green
        CARD_CALL_TO_ARMS => ("call_to_arms", call_to_arms),
        CARD_MIND_READ => ("mind_read", mind_read),
        CARD_WINGS_OF_WIND => ("wings_of_wind", wings_of_wind),
        CARD_CHARM => ("charm", charm),
    ]
);

// --- Red Spells ---

/// Fireball: Ranged Fire 5 / Compound(TakeWound, Siege Fire 8)
fn fireball() -> CardDefinition {
    CardDefinition {
        id: CARD_FIREBALL,
        name: "Fireball",
        color: CardColor::Red,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::GainAttack {
            amount: 5,
            combat_type: CombatType::Ranged,
            element: Element::Fire,
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::TakeWound,
                CardEffect::GainAttack {
                    amount: 8,
                    combat_type: CombatType::Siege,
                    element: Element::Fire,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Flame Wall: Choice(Fire Attack 5, Fire Block 7) /
/// Scaling(PerEnemy, +2 each, Choice(Fire Attack 5, Fire Block 7))
fn flame_wall() -> CardDefinition {
    CardDefinition {
        id: CARD_FLAME_WALL,
        name: "Flame Wall",
        color: CardColor::Red,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainAttack {
                    amount: 5,
                    combat_type: CombatType::Melee,
                    element: Element::Fire,
                },
                CardEffect::GainBlock {
                    amount: 7,
                    element: Element::Fire,
                },
            ],
        },
        powered_effect: CardEffect::Scaling {
            factor: ScalingFactor::PerEnemy,
            base_effect: Box::new(CardEffect::Choice {
                options: vec![
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Melee,
                        element: Element::Fire,
                    },
                    CardEffect::GainBlock {
                        amount: 7,
                        element: Element::Fire,
                    },
                ],
            }),
            bonus_per_count: Some(2),
            maximum: None,
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Mana Meltdown: Each other active player loses 1 random crystal (or takes a Wound if none);
/// caster may gain 1 crystal lost this way.
/// Powered (Mana Radiance): Choose a basic color; every active player (including caster)
/// takes 1 Wound per crystal of that color they own, then caster gains 2 crystals of that color.
fn mana_meltdown() -> CardDefinition {
    CardDefinition {
        id: CARD_MANA_MELTDOWN,
        name: "Mana Meltdown",
        color: CardColor::Red,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::ManaMeltdown { powered: false },
        powered_effect: CardEffect::ManaMeltdown { powered: true },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Demolish: Ignore fortification + armor -1 to all non-fire-resistant enemies.
/// Powered (Disintegrate): Defeat one non-fire-resistant enemy + armor -1 to rest.
fn demolish() -> CardDefinition {
    CardDefinition {
        id: CARD_DEMOLISH,
        name: "Demolish",
        color: CardColor::Red,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreFortification,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::EnemyStat {
                        stat: ModEnemyStat::Armor,
                        amount: -1,
                        minimum: 1,
                        attack_index: None,
                        per_resistance: false,
                        fortified_amount: None,
                        exclude_resistance: Some(ResistanceElement::Fire),
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::AllEnemies,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        defeat: true,
                        exclude_arcane_immune: true,
                        exclude_resistance: Some(ResistanceElement::Fire),
                        ..SelectEnemyTemplate::new()
                    },
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::EnemyStat {
                        stat: ModEnemyStat::Armor,
                        amount: -1,
                        minimum: 1,
                        attack_index: None,
                        per_resistance: false,
                        fortified_amount: None,
                        exclude_resistance: Some(ResistanceElement::Fire),
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::AllEnemies,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Burning Shield: Fire block + conditional fire attack
fn burning_shield() -> CardDefinition {
    CardDefinition {
        id: CARD_BURNING_SHIELD,
        name: "Burning Shield",
        color: CardColor::Red,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainBlock {
                    amount: 4,
                    element: Element::Fire,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::BurningShieldActive {
                        mode: BurningShieldMode::Attack,
                        block_value: 4,
                        attack_value: 4,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainBlock {
                    amount: 4,
                    element: Element::Fire,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::BurningShieldActive {
                        mode: BurningShieldMode::Destroy,
                        block_value: 4,
                        attack_value: 0,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Offering basic: Gain 1 Red crystal + optionally discard up to 3 non-wound cards for crystals.
/// Offering powered (Sacrifice): Choose crystal pair combo → convert to tokens + attack.
fn offering() -> CardDefinition {
    CardDefinition {
        id: CARD_OFFERING,
        name: "Offering",
        color: CardColor::Red,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Red),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainCrystal {
                    color: Some(BasicManaColor::Red),
                },
                CardEffect::DiscardForCrystal { optional: true },
                CardEffect::DiscardForCrystal { optional: true },
                CardEffect::DiscardForCrystal { optional: true },
            ],
        },
        powered_effect: CardEffect::Sacrifice,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- Blue Spells ---

/// Snowstorm: Ranged Ice 5 / Compound(TakeWound, Siege Ice 8)
fn snowstorm() -> CardDefinition {
    CardDefinition {
        id: CARD_SNOWSTORM,
        name: "Snowstorm",
        color: CardColor::Blue,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::GainAttack {
            amount: 5,
            combat_type: CombatType::Ranged,
            element: Element::Ice,
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::TakeWound,
                CardEffect::GainAttack {
                    amount: 8,
                    combat_type: CombatType::Siege,
                    element: Element::Ice,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Chill: Freeze target enemy
fn chill() -> CardDefinition {
    CardDefinition {
        id: CARD_CHILL,
        name: "Chill",
        color: CardColor::Blue,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        // Basic: select non-AI non-ice-resistant enemy → skip attack + remove fire resistance
        basic_effect: CardEffect::SelectCombatEnemy {
            template: SelectEnemyTemplate {
                exclude_arcane_immune: true,
                exclude_resistance: Some(ResistanceElement::Ice),
                skip_attack: true,
                remove_fire_resistance: true,
                ..SelectEnemyTemplate::new()
            },
        },
        // Powered: select non-AI non-ice-resistant enemy → skip attack + −4 armor (min 1)
        powered_effect: CardEffect::SelectCombatEnemy {
            template: SelectEnemyTemplate {
                exclude_arcane_immune: true,
                exclude_resistance: Some(ResistanceElement::Ice),
                skip_attack: true,
                armor_change: -4,
                armor_minimum: 1,
                ..SelectEnemyTemplate::new()
            },
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Mist Form: Move 4 + all terrain costs 2 + no hills/mountains.
/// Powered (Veil of Mist): Grant resistances to all units + wound immunity.
fn mist_form() -> CardDefinition {
    CardDefinition {
        id: CARD_MIST_FORM,
        name: "Mist Form",
        color: CardColor::Blue,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 4 },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainCost {
                        terrain: TerrainOrAll::All,
                        amount: 0,
                        minimum: 0,
                        replace_cost: Some(2),
                        coordinate: None,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::TerrainProhibition {
                        prohibited_terrains: vec![Terrain::Hills, Terrain::Mountain],
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::GrantResistances {
                        resistances: vec![
                            ResistanceElement::Physical,
                            ResistanceElement::Fire,
                            ResistanceElement::Ice,
                        ],
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::AllUnits,
                },
                CardEffect::GrantWoundImmunity,
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Mana Claim basic: Claim a die from the source (burst: 3 tokens, or sustained: 1 token/turn from next turn).
/// Mana Claim powered (Mana Curse): Same + curse other players who spend that color on their turn (1 wound/turn).
fn mana_claim() -> CardDefinition {
    CardDefinition {
        id: CARD_MANA_CLAIM,
        name: "Mana Claim",
        color: CardColor::Blue,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::ManaClaim { with_curse: false },
        powered_effect: CardEffect::ManaClaim { with_curse: true },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Space Bending: Long-distance movement
fn space_bending() -> CardDefinition {
    CardDefinition {
        id: CARD_SPACE_BENDING,
        name: "Space Bending",
        color: CardColor::Blue,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::SpaceBendingAdjacency,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::ExtendedExplore,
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
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::TimeBendingActive,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::Noop,
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Special],
    }
}

/// Mana Bolt basic: Pay 1 mana token → color-based ice attack (base 8).
/// Mana Bolt powered (Mana Thunderbolt): Same with base 11.
fn mana_bolt() -> CardDefinition {
    CardDefinition {
        id: CARD_MANA_BOLT,
        name: "Mana Bolt",
        color: CardColor::Blue,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Blue),
        basic_effect: CardEffect::ManaBolt { base_value: 8 },
        powered_effect: CardEffect::ManaBolt { base_value: 11 },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- Green Spells ---

/// Restoration: Conditional heal (5 forest/3 otherwise).
/// Powered (Rebirth): Conditional heal + ReadyUnitsBudget (5 forest/3 otherwise).
fn restoration() -> CardDefinition {
    CardDefinition {
        id: CARD_RESTORATION,
        name: "Restoration",
        color: CardColor::Green,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Conditional {
            condition: EffectCondition::OnTerrain {
                terrain: vec![Terrain::Forest],
            },
            then_effect: Box::new(CardEffect::GainHealing { amount: 5 }),
            else_effect: Some(Box::new(CardEffect::GainHealing { amount: 3 })),
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::Conditional {
                    condition: EffectCondition::OnTerrain {
                        terrain: vec![Terrain::Forest],
                    },
                    then_effect: Box::new(CardEffect::GainHealing { amount: 5 }),
                    else_effect: Some(Box::new(CardEffect::GainHealing { amount: 3 })),
                },
                CardEffect::Conditional {
                    condition: EffectCondition::OnTerrain {
                        terrain: vec![Terrain::Forest],
                    },
                    then_effect: Box::new(CardEffect::ReadyUnitsBudget { total_levels: 5 }),
                    else_effect: Some(Box::new(CardEffect::ReadyUnitsBudget {
                        total_levels: 3,
                    })),
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Healing],
    }
}

/// Energy Flow: Ready a unit; if you do, you may spend one unit (level <= II) per other active player.
/// Powered (Energy Steal): Also heal that unit; rival unit limit is level <= III.
fn energy_flow() -> CardDefinition {
    CardDefinition {
        id: CARD_ENERGY_FLOW,
        name: "Energy Flow",
        color: CardColor::Green,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::EnergyFlow { heal: false },
        powered_effect: CardEffect::EnergyFlow { heal: true },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Healing],
    }
}

/// Underground Travel: Move 3 + swamp/lake cost 1 / all terrain cost 1
fn underground_travel() -> CardDefinition {
    CardDefinition {
        id: CARD_UNDERGROUND_TRAVEL,
        name: "Underground Travel",
        color: CardColor::Green,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 3 },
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
                    effect: ModifierEffect::TerrainProhibition {
                        prohibited_terrains: vec![Terrain::Swamp, Terrain::Lake],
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
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreWallCost,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 3 },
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
                    effect: ModifierEffect::TerrainProhibition {
                        prohibited_terrains: vec![Terrain::Swamp, Terrain::Lake],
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
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreWallCost,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RuleOverride {
                        rule: RuleOverride::IgnoreFortification,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Movement],
    }
}

/// Meditation: Random cards from discard to deck top.
/// Powered (Trance): Choose cards from discard to deck top.
fn meditation() -> CardDefinition {
    CardDefinition {
        id: CARD_MEDITATION,
        name: "Meditation",
        color: CardColor::Green,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        basic_effect: CardEffect::Meditation { powered: false },
        powered_effect: CardEffect::Meditation { powered: true },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Tremor: Armor reduction (complex targeting)
fn tremor() -> CardDefinition {
    CardDefinition {
        id: CARD_TREMOR,
        name: "Tremor",
        color: CardColor::Green,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        // Basic: one enemy −3 armor (min 1) OR all enemies −2 armor (min 1)
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        armor_change: -3,
                        armor_minimum: 1,
                        ..SelectEnemyTemplate::new()
                    },
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::EnemyStat {
                        stat: ModEnemyStat::Armor,
                        amount: -2,
                        minimum: 1,
                        attack_index: None,
                        per_resistance: false,
                        fortified_amount: None,
                        exclude_resistance: None,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::AllEnemies,
                },
            ],
        },
        // Powered: one enemy −3/−6 armor (min 1) OR all enemies −2/−4 armor (min 1)
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        armor_change: -3,
                        armor_minimum: 1,
                        fortified_armor_change: Some(-6),
                        ..SelectEnemyTemplate::new()
                    },
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::EnemyStat {
                        stat: ModEnemyStat::Armor,
                        amount: -2,
                        minimum: 1,
                        attack_index: None,
                        per_resistance: false,
                        fortified_amount: Some(-4),
                        exclude_resistance: None,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::AllEnemies,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Cure: Heal 2, draw a card per Wound healed from hand this turn, and ready each Unit healed this turn.
fn cure() -> CardDefinition {
    CardDefinition {
        id: CARD_CURE,
        name: "Cure",
        color: CardColor::Green,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::Green),
        // Basic (Cure): Heal 2 + draw per hand wound healed this turn + ready each unit healed this turn
        basic_effect: CardEffect::Cure { amount: 2 },
        // Powered (Disease): set armor to 1 for all fully-blocked enemies
        powered_effect: CardEffect::Disease,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- White Spells ---

/// Whirlwind: Target enemy doesn't attack this combat
fn whirlwind() -> CardDefinition {
    CardDefinition {
        id: CARD_WHIRLWIND,
        name: "Whirlwind",
        color: CardColor::White,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        // Basic: select enemy → skip its attack
        basic_effect: CardEffect::SelectCombatEnemy {
            template: SelectEnemyTemplate {
                skip_attack: true,
                ..SelectEnemyTemplate::new()
            },
        },
        // Powered: select enemy → defeat it outright
        powered_effect: CardEffect::SelectCombatEnemy {
            template: SelectEnemyTemplate {
                defeat: true,
                ..SelectEnemyTemplate::new()
            },
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Expose: Enemies lose fortification and resistances
fn expose() -> CardDefinition {
    CardDefinition {
        id: CARD_EXPOSE,
        name: "Expose",
        color: CardColor::White,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        // Basic: select one enemy → nullify fortification + remove resistances, then Ranged 2
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::SelectCombatEnemy {
                    template: SelectEnemyTemplate {
                        nullify_fortified: true,
                        remove_resistances: true,
                        ..SelectEnemyTemplate::new()
                    },
                },
                CardEffect::GainAttack {
                    amount: 2,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
            ],
        },
        // Powered: ALL enemies lose fortification OR resistances, then Ranged 3
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::Choice {
                    options: vec![
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::AbilityNullifier {
                                ability: Some(EnemyAbilityType::Fortified),
                                ignore_arcane_immunity: false,
                            },
                            duration: ModifierDuration::Combat,
                            scope: ModifierScope::AllEnemies,
                        },
                        CardEffect::ApplyModifier {
                            effect: ModifierEffect::RemoveResistances,
                            duration: ModifierDuration::Combat,
                            scope: ModifierScope::AllEnemies,
                        },
                    ],
                },
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Call to Arms: Borrow unit ability / Powered: Free recruit from offer.
fn call_to_arms() -> CardDefinition {
    CardDefinition {
        id: CARD_CALL_TO_ARMS,
        name: "Call to Arms",
        color: CardColor::White,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::CallToArms,
        powered_effect: CardEffect::FreeRecruit,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Mind Read / Mind Steal: choose color and gain crystal (or overflow mana token);
/// each other player discards a matching-color Spell/Action or reveals their hand.
/// Powered (Mind Steal): caster may permanently steal one discarded Action card into hand.
fn mind_read() -> CardDefinition {
    CardDefinition {
        id: CARD_MIND_READ,
        name: "Mind Read",
        color: CardColor::White,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::MindRead { powered: false },
        powered_effect: CardEffect::MindRead { powered: true },
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

/// Flight option helper: Move N + all terrain costs 1 + no provoke + no exploration.
fn flight_option(move_amount: u32) -> CardEffect {
    CardEffect::Compound {
        effects: vec![
            CardEffect::GainMove { amount: move_amount },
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
            CardEffect::ApplyModifier {
                effect: ModifierEffect::RuleOverride {
                    rule: RuleOverride::NoExploration,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
            CardEffect::ApplyModifier {
                effect: ModifierEffect::RuleOverride {
                    rule: RuleOverride::IgnoreWallCost,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
        ],
    }
}

/// Wings of Wind: Flight (choose 1-5 move) / Wings of Night (custom)
fn wings_of_wind() -> CardDefinition {
    CardDefinition {
        id: CARD_WINGS_OF_WIND,
        name: "Wings of Wind",
        color: CardColor::White,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Choice {
            options: vec![
                flight_option(1),
                flight_option(2),
                flight_option(3),
                flight_option(4),
                flight_option(5),
            ],
        },
        powered_effect: CardEffect::WingsOfNight,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Movement],
        powered_categories: &[CardCategory::Combat],
    }
}

/// Charm: Influence 4 + interaction bonus / Powered: Possess Enemy
fn charm() -> CardDefinition {
    CardDefinition {
        id: CARD_CHARM,
        name: "Charm",
        color: CardColor::White,
        card_type: DeedCardType::Spell,
        powered_by: PoweredBy::Single(BasicManaColor::White),
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 4 },
                CardEffect::Conditional {
                    condition: EffectCondition::InInteraction,
                    then_effect: Box::new(CardEffect::Choice {
                        options: vec![
                            CardEffect::GainCrystal {
                                color: Some(BasicManaColor::Red),
                            },
                            CardEffect::GainCrystal {
                                color: Some(BasicManaColor::Blue),
                            },
                            CardEffect::GainCrystal {
                                color: Some(BasicManaColor::Green),
                            },
                            CardEffect::GainCrystal {
                                color: Some(BasicManaColor::White),
                            },
                            CardEffect::ApplyModifier {
                                effect: ModifierEffect::RecruitDiscount {
                                    discount: 3,
                                    reputation_change: 0,
                                },
                                duration: ModifierDuration::Turn,
                                scope: ModifierScope::SelfScope,
                            },
                        ],
                    }),
                    else_effect: None,
                },
            ],
        },
        powered_effect: CardEffect::PossessEnemy,
        sideways_value: 1,
        destroy_on_powered: false,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Combat],
    }
}

// =============================================================================
// Artifact cards (25)
// =============================================================================

define_card_group!(
    /// Look up an artifact card by ID.
    pub fn get_artifact_card,
    /// All 25 artifact card IDs in canonical order.
    pub const ARTIFACT_IDS,
    [
        // Rings (4)
        CARD_RUBY_RING => ("ruby_ring", ruby_ring),
        CARD_SAPPHIRE_RING => ("sapphire_ring", sapphire_ring),
        CARD_DIAMOND_RING => ("diamond_ring", diamond_ring),
        CARD_EMERALD_RING => ("emerald_ring", emerald_ring),
        // Utility (1)
        CARD_ENDLESS_BAG_OF_GOLD => ("endless_bag_of_gold", endless_bag_of_gold),
        // Banners (6)
        CARD_BANNER_OF_COMMAND => ("banner_of_command", banner_of_command),
        CARD_BANNER_OF_COURAGE => ("banner_of_courage", banner_of_courage),
        CARD_BANNER_OF_FORTITUDE => ("banner_of_fortitude", banner_of_fortitude),
        CARD_BANNER_OF_PROTECTION => ("banner_of_protection", banner_of_protection),
        CARD_BANNER_OF_FEAR => ("banner_of_fear", banner_of_fear),
        CARD_BANNER_OF_GLORY => ("banner_of_glory", banner_of_glory),
        // Weapons (5)
        CARD_SWORD_OF_JUSTICE => ("sword_of_justice", sword_of_justice),
        CARD_HORN_OF_WRATH => ("horn_of_wrath", horn_of_wrath),
        CARD_BOW_OF_STARSDAWN => ("bow_of_starsdawn", bow_of_starsdawn),
        CARD_SOUL_HARVESTER => ("soul_harvester", soul_harvester),
        CARD_SHIELD_OF_THE_FALLEN_KINGS => ("shield_of_the_fallen_kings", shield_of_the_fallen_kings),
        // Amulets + Utility (4)
        CARD_AMULET_OF_THE_SUN => ("amulet_of_the_sun", amulet_of_the_sun),
        CARD_AMULET_OF_DARKNESS => ("amulet_of_darkness", amulet_of_darkness),
        CARD_GOLDEN_GRAIL => ("golden_grail", golden_grail),
        CARD_ENDLESS_GEM_POUCH => ("endless_gem_pouch", endless_gem_pouch),
        // Complex (5)
        CARD_BOOK_OF_WISDOM => ("book_of_wisdom", book_of_wisdom),
        CARD_TOME_OF_ALL_SPELLS => ("tome_of_all_spells", tome_of_all_spells),
        CARD_CIRCLET_OF_PROFICIENCY => ("circlet_of_proficiency", circlet_of_proficiency),
        CARD_DRUIDIC_STAFF => ("druidic_staff", druidic_staff),
        CARD_MYSTERIOUS_BOX => ("mysterious_box", mysterious_box),
    ]
);

// --- Rings ---

fn ruby_ring() -> CardDefinition {
    CardDefinition {
        id: CARD_RUBY_RING,
        name: "Ruby Ring",
        color: CardColor::Red,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
                CardEffect::GainCrystal { color: Some(BasicManaColor::Red) },
                CardEffect::GainFame { amount: 1 },
            ],
        },
        powered_effect: CardEffect::ApplyModifier {
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Red, ManaColor::Black],
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn sapphire_ring() -> CardDefinition {
    CardDefinition {
        id: CARD_SAPPHIRE_RING,
        name: "Sapphire Ring",
        color: CardColor::Blue,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                CardEffect::GainCrystal { color: Some(BasicManaColor::Blue) },
                CardEffect::GainFame { amount: 1 },
            ],
        },
        powered_effect: CardEffect::ApplyModifier {
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Blue, ManaColor::Black],
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn diamond_ring() -> CardDefinition {
    CardDefinition {
        id: CARD_DIAMOND_RING,
        name: "Diamond Ring",
        color: CardColor::White,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::White, amount: 1 },
                CardEffect::GainCrystal { color: Some(BasicManaColor::White) },
                CardEffect::GainFame { amount: 1 },
            ],
        },
        powered_effect: CardEffect::ApplyModifier {
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::White, ManaColor::Black],
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn emerald_ring() -> CardDefinition {
    CardDefinition {
        id: CARD_EMERALD_RING,
        name: "Emerald Ring",
        color: CardColor::Green,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                CardEffect::GainCrystal { color: Some(BasicManaColor::Green) },
                CardEffect::GainFame { amount: 1 },
            ],
        },
        powered_effect: CardEffect::ApplyModifier {
            effect: ModifierEffect::EndlessMana {
                colors: vec![ManaColor::Green, ManaColor::Black],
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

// --- Utility ---

fn endless_bag_of_gold() -> CardDefinition {
    CardDefinition {
        id: CARD_ENDLESS_BAG_OF_GOLD,
        name: "Endless Bag of Gold",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 4 },
                CardEffect::GainFame { amount: 2 },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainInfluence { amount: 9 },
                CardEffect::GainFame { amount: 3 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Influence],
        powered_categories: &[CardCategory::Influence],
    }
}

// --- Banners ---

fn banner_of_command() -> CardDefinition {
    CardDefinition {
        id: CARD_BANNER_OF_COMMAND,
        name: "Banner of Command",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::GainInfluence { amount: 4 },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainFame { amount: 2 },
                CardEffect::FreeRecruit,
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Banner, CardCategory::Influence],
        powered_categories: &[CardCategory::Banner, CardCategory::Influence],
    }
}

fn banner_of_courage() -> CardDefinition {
    CardDefinition {
        id: CARD_BANNER_OF_COURAGE,
        name: "Banner of Courage",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Noop, // Assign to unit (passive bonus)
        powered_effect: CardEffect::ReadyAllUnits,
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Banner, CardCategory::Healing],
        powered_categories: &[CardCategory::Banner, CardCategory::Healing],
    }
}

fn banner_of_fortitude() -> CardDefinition {
    CardDefinition {
        id: CARD_BANNER_OF_FORTITUDE,
        name: "Banner of Fortitude",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Noop, // Assign to unit (passive bonus)
        powered_effect: CardEffect::HealAllUnits,
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Banner, CardCategory::Healing],
        powered_categories: &[CardCategory::Banner, CardCategory::Healing],
    }
}

fn banner_of_protection() -> CardDefinition {
    CardDefinition {
        id: CARD_BANNER_OF_PROTECTION,
        name: "Banner of Protection",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Noop, // Assign to unit (passive bonus)
        powered_effect: CardEffect::ActivateBannerProtection,
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Banner, CardCategory::Combat],
        powered_categories: &[CardCategory::Banner, CardCategory::Combat],
    }
}

fn banner_of_fear() -> CardDefinition {
    CardDefinition {
        id: CARD_BANNER_OF_FEAR,
        name: "Banner of Fear",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Noop, // Assign to unit (passive bonus)
        powered_effect: CardEffect::BannerOfFearPowered,
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Banner, CardCategory::Combat],
        powered_categories: &[CardCategory::Banner, CardCategory::Combat],
    }
}

fn banner_of_glory() -> CardDefinition {
    CardDefinition {
        id: CARD_BANNER_OF_GLORY,
        name: "Banner of Glory",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Noop, // Assign to unit (passive bonus)
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::UnitCombatBonus {
                        attack_bonus: 1,
                        block_bonus: 1,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::AllUnits,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::UnitArmorBonus { amount: 1 },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::AllUnits,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::BannerGloryFameTracking {
                        unit_instance_ids_awarded: Vec::new(),
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Banner, CardCategory::Combat],
        powered_categories: &[CardCategory::Banner, CardCategory::Combat],
    }
}

// --- Weapons ---

fn sword_of_justice() -> CardDefinition {
    CardDefinition {
        id: CARD_SWORD_OF_JUSTICE,
        name: "Sword of Justice",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::DiscardCardsForAttack {
                    attack_per_card: 3,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::FamePerEnemyDefeated {
                    amount: 1,
                    exclude_summoned: true,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::DoublePhysicalAttacks,
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::RemovePhysicalResistance,
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::AllEnemies,
                },
                CardEffect::FamePerEnemyDefeated {
                    amount: 1,
                    exclude_summoned: true,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn horn_of_wrath() -> CardDefinition {
    CardDefinition {
        id: CARD_HORN_OF_WRATH,
        name: "Horn of Wrath",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainAttack {
                    amount: 5,
                    combat_type: CombatType::Siege,
                    element: Element::Physical,
                },
                CardEffect::RollDieForWound { die_count: 1 },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: (0u32..=5)
                .map(|extra| {
                    let attack = CardEffect::GainAttack {
                        amount: 5 + extra,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    };
                    if extra == 0 {
                        attack
                    } else {
                        CardEffect::Compound {
                            effects: vec![
                                attack,
                                CardEffect::RollDieForWound { die_count: extra },
                            ],
                        }
                    }
                })
                .collect(),
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn bow_of_starsdawn() -> CardDefinition {
    CardDefinition {
        id: CARD_BOW_OF_STARSDAWN,
        name: "Bow of Starsdawn",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::DiscardCardsForAttack {
                    attack_per_card: 2,
                    combat_type: CombatType::Ranged,
                    element: Element::Physical,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::BowPhaseFameTracking {
                        fame_per_enemy: 1,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::ApplyModifier {
            effect: ModifierEffect::BowAttackTransformation,
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn soul_harvester() -> CardDefinition {
    CardDefinition {
        id: CARD_SOUL_HARVESTER,
        name: "Soul Harvester",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainAttack {
                    amount: 3,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::SoulHarvesterCrystalTracking {
                        limit: 1,
                        track_by_attack: false,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainAttack {
                    amount: 8,
                    combat_type: CombatType::Melee,
                    element: Element::Physical,
                },
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::SoulHarvesterCrystalTracking {
                        limit: 99,
                        track_by_attack: false,
                    },
                    duration: ModifierDuration::Combat,
                    scope: ModifierScope::SelfScope,
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

fn shield_of_the_fallen_kings() -> CardDefinition {
    CardDefinition {
        id: CARD_SHIELD_OF_THE_FALLEN_KINGS,
        name: "Shield of the Fallen Kings",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainBlock { amount: 6, element: Element::Physical },
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::GainBlock { amount: 4, element: Element::Physical },
                        CardEffect::GainBlock { amount: 4, element: Element::Physical },
                    ],
                },
            ],
        },
        powered_effect: CardEffect::Choice {
            options: vec![
                CardEffect::GainBlock { amount: 8, element: Element::ColdFire },
                CardEffect::Compound {
                    effects: vec![
                        CardEffect::GainBlock { amount: 4, element: Element::ColdFire },
                        CardEffect::GainBlock { amount: 4, element: Element::ColdFire },
                        CardEffect::GainBlock { amount: 4, element: Element::ColdFire },
                    ],
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Combat],
        powered_categories: &[CardCategory::Combat],
    }
}

// --- Amulets + Utility ---

fn amulet_of_the_sun() -> CardDefinition {
    let sun_bonus = CardEffect::Compound {
        effects: vec![
            CardEffect::ApplyModifier {
                effect: ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Forest),
                    amount: 0,
                    minimum: 0,
                    replace_cost: Some(3),
                    coordinate: None,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
            CardEffect::ApplyModifier {
                effect: ModifierEffect::RuleOverride {
                    rule: RuleOverride::AllowGoldAtNight,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
        ],
    };
    CardDefinition {
        id: CARD_AMULET_OF_THE_SUN,
        name: "Amulet of the Sun",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::Gold, amount: 1 },
                sun_bonus.clone(),
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::Gold, amount: 3 },
                sun_bonus,
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn amulet_of_darkness() -> CardDefinition {
    let darkness_bonus = CardEffect::Compound {
        effects: vec![
            CardEffect::ApplyModifier {
                effect: ModifierEffect::TerrainCost {
                    terrain: TerrainOrAll::Specific(Terrain::Desert),
                    amount: 0,
                    minimum: 0,
                    replace_cost: Some(3),
                    coordinate: None,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
            CardEffect::ApplyModifier {
                effect: ModifierEffect::RuleOverride {
                    rule: RuleOverride::AllowBlackAtDay,
                },
                duration: ModifierDuration::Turn,
                scope: ModifierScope::SelfScope,
            },
        ],
    };
    CardDefinition {
        id: CARD_AMULET_OF_DARKNESS,
        name: "Amulet of Darkness",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                gain_mana_any_color(),
                darkness_bonus.clone(),
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                gain_mana_any_color(),
                gain_mana_any_color(),
                gain_mana_any_color(),
                darkness_bonus,
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn golden_grail() -> CardDefinition {
    CardDefinition {
        id: CARD_GOLDEN_GRAIL,
        name: "Golden Grail",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::GoldenGrailFameTracking {
                        remaining_healing_points: 2,
                    },
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::GainHealing { amount: 2 },
            ],
        },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::ApplyModifier {
                    effect: ModifierEffect::GoldenGrailDrawOnHeal,
                    duration: ModifierDuration::Turn,
                    scope: ModifierScope::SelfScope,
                },
                CardEffect::GainHealing { amount: 6 },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Healing],
        powered_categories: &[CardCategory::Healing],
    }
}

fn endless_gem_pouch() -> CardDefinition {
    CardDefinition {
        id: CARD_ENDLESS_GEM_POUCH,
        name: "Endless Gem Pouch",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::RollForCrystals { die_count: 2 },
        powered_effect: CardEffect::Compound {
            effects: vec![
                CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
                CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                CardEffect::GainMana { color: ManaColor::Green, amount: 1 },
                CardEffect::GainMana { color: ManaColor::White, amount: 1 },
                CardEffect::Conditional {
                    condition: EffectCondition::IsNightOrUnderground,
                    then_effect: Box::new(CardEffect::GainMana { color: ManaColor::Black, amount: 1 }),
                    else_effect: Some(Box::new(CardEffect::GainMana { color: ManaColor::Gold, amount: 1 })),
                },
            ],
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

// --- Complex Artifacts ---

fn book_of_wisdom() -> CardDefinition {
    CardDefinition {
        id: CARD_BOOK_OF_WISDOM,
        name: "Book of Wisdom",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::BookOfWisdom {
            mode: mk_types::pending::EffectMode::Basic,
        },
        powered_effect: CardEffect::BookOfWisdom {
            mode: mk_types::pending::EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn tome_of_all_spells() -> CardDefinition {
    CardDefinition {
        id: CARD_TOME_OF_ALL_SPELLS,
        name: "Tome of All Spells",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::TomeOfAllSpells {
            mode: mk_types::pending::EffectMode::Basic,
        },
        powered_effect: CardEffect::TomeOfAllSpells {
            mode: mk_types::pending::EffectMode::Powered,
        },
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn circlet_of_proficiency() -> CardDefinition {
    CardDefinition {
        id: CARD_CIRCLET_OF_PROFICIENCY,
        name: "Circlet of Proficiency",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::CircletOfProficiencyBasic,
        powered_effect: CardEffect::CircletOfProficiencyPowered,
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

fn druidic_staff() -> CardDefinition {
    CardDefinition {
        id: CARD_DRUIDIC_STAFF,
        name: "Druidic Staff",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::Free,
        basic_effect: CardEffect::DruidicStaffBasic,
        powered_effect: CardEffect::DruidicStaffPowered,
        sideways_value: 1,
        destroy_on_powered: true,
        basic_categories: &[CardCategory::Movement, CardCategory::Special, CardCategory::Healing],
        powered_categories: &[CardCategory::Movement, CardCategory::Special, CardCategory::Healing],
    }
}

fn mysterious_box() -> CardDefinition {
    CardDefinition {
        id: CARD_MYSTERIOUS_BOX,
        name: "Mysterious Box",
        color: CardColor::Colorless,
        card_type: DeedCardType::Artifact,
        powered_by: PoweredBy::None,
        basic_effect: CardEffect::MysteriousBox,
        powered_effect: CardEffect::MysteriousBox, // Single-effect artifact (no basic/powered split)
        sideways_value: 1,
        destroy_on_powered: false, // Mysterious Box is NOT destroyed
        basic_categories: &[CardCategory::Special],
        powered_categories: &[CardCategory::Special],
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_basic_cards_lookup() {
        let ids = [
            CARD_MARCH,
            CARD_STAMINA,
            CARD_SWIFTNESS,
            CARD_RAGE,
            CARD_DETERMINATION,
            CARD_TRANQUILITY,
            CARD_PROMISE,
            CARD_THREATEN,
            CARD_CRYSTALLIZE,
            CARD_MANA_DRAW,
            CARD_CONCENTRATION,
            CARD_IMPROVISATION,
            CARD_WOUND,
        ];
        for id in ids {
            assert!(
                get_basic_action_card(id).is_some(),
                "Missing basic card: {}",
                id
            );
        }
    }

    #[test]
    fn all_hero_cards_lookup() {
        let ids = [
            CARD_ARYTHEA_BATTLE_VERSATILITY,
            CARD_TOVAK_COLD_TOUGHNESS,
            CARD_GOLDYX_WILL_FOCUS,
            CARD_NOROWAS_NOBLE_MANNERS,
            CARD_WOLFHAWK_SWIFT_REFLEXES,
            CARD_WOLFHAWK_TIRELESSNESS,
            CARD_KRANG_SAVAGE_HARVESTING,
            CARD_KRANG_RUTHLESS_COERCION,
            CARD_KRANG_BATTLE_RAGE,
            CARD_BRAEVALAR_ONE_WITH_THE_LAND,
            CARD_BRAEVALAR_DRUIDIC_PATHS,
        ];
        for id in ids {
            assert!(get_card(id).is_some(), "Missing hero card: {}", id);
        }
    }

    #[test]
    fn goldyx_will_focus_matches_official_basic_and_powered_effects() {
        let card = get_card(CARD_GOLDYX_WILL_FOCUS).unwrap();
        assert_eq!(card.id, CARD_GOLDYX_WILL_FOCUS);
        assert_eq!(card.color, CardColor::Green);
        assert_eq!(card.card_type, DeedCardType::BasicAction);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Green));
        assert!(matches!(
            &card.basic_effect,
            CardEffect::Choice { options }
                if matches!(
                    options.as_slice(),
                    [
                        CardEffect::GainMana { color: ManaColor::Blue, amount: 1 },
                        CardEffect::GainMana { color: ManaColor::White, amount: 1 },
                        CardEffect::GainMana { color: ManaColor::Red, amount: 1 },
                        CardEffect::GainCrystal { color: Some(BasicManaColor::Green) },
                    ]
                )
        ));
        assert!(matches!(
            card.powered_effect,
            CardEffect::CardBoost { bonus: 3 }
        ));
    }

    #[test]
    fn braevalar_druidic_paths_uses_parameterized_cost_reduction_effects() {
        let card = get_card(CARD_BRAEVALAR_DRUIDIC_PATHS).unwrap();
        assert_eq!(card.id, CARD_BRAEVALAR_DRUIDIC_PATHS);
        assert_eq!(card.color, CardColor::Blue);
        assert_eq!(card.card_type, DeedCardType::BasicAction);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Blue));
        assert_eq!(card.sideways_value, 1);
        assert!(!card.destroy_on_powered);
        assert_eq!(card.basic_categories, &[CardCategory::Movement]);
        assert_eq!(card.powered_categories, &[CardCategory::Movement]);
        assert!(matches!(
            &card.basic_effect,
            CardEffect::Compound { effects }
                if matches!(
                    effects.as_slice(),
                    [
                        CardEffect::GainMove { amount: 2 },
                        CardEffect::SelectHexForCostReduction {
                            reduction: -1,
                            minimum_cost: 2,
                        },
                    ]
                )
        ));
        assert!(matches!(
            &card.powered_effect,
            CardEffect::Compound { effects }
                if matches!(
                    effects.as_slice(),
                    [
                        CardEffect::GainMove { amount: 4 },
                        CardEffect::SelectTerrainForCostReduction {
                            reduction: -1,
                            minimum_cost: 2,
                        },
                    ]
                )
        ));
    }

    #[test]
    fn march_basic_is_gain_move_2() {
        let card = get_card(CARD_MARCH).unwrap();
        assert!(matches!(
            card.basic_effect,
            CardEffect::GainMove { amount: 2 }
        ));
        assert!(matches!(
            card.powered_effect,
            CardEffect::GainMove { amount: 4 }
        ));
        assert_eq!(card.sideways_value, 1);
    }

    #[test]
    fn rage_basic_is_choice() {
        let card = get_card(CARD_RAGE).unwrap();
        assert!(matches!(card.basic_effect, CardEffect::Choice { .. }));
        assert!(matches!(
            card.powered_effect,
            CardEffect::GainAttack { amount: 4, .. }
        ));
    }

    #[test]
    fn threaten_powered_is_compound() {
        let card = get_card(CARD_THREATEN).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(
                    effects[0],
                    CardEffect::GainInfluence { amount: 5 }
                ));
                assert!(matches!(
                    effects[1],
                    CardEffect::ChangeReputation { amount: -1 }
                ));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn wound_has_noop_effects() {
        let card = get_card(CARD_WOUND).unwrap();
        assert!(matches!(card.basic_effect, CardEffect::Noop));
        assert_eq!(card.sideways_value, 0);
    }

    #[test]
    fn unknown_card_returns_none() {
        assert!(get_card("nonexistent").is_none());
    }

    // =========================================================================
    // Advanced action card tests
    // =========================================================================

    #[test]
    fn all_44_advanced_action_cards_lookup() {
        let ids = crate::offers::all_advanced_action_ids();
        assert_eq!(ids.len(), 44);
        for id in ids {
            let card = get_card(id);
            assert!(card.is_some(), "Missing advanced action card: {}", id);
            let card = card.unwrap();
            assert_eq!(card.card_type, DeedCardType::AdvancedAction, "Card '{}' is not AA", id);
            assert_eq!(card.sideways_value, 1, "Card '{}' sideways_value != 1", id);
        }
    }

    #[test]
    fn all_24_spell_cards_lookup() {
        let ids = crate::offers::all_spell_ids();
        assert_eq!(ids.len(), 24);
        for id in ids {
            let card = get_card(id);
            assert!(card.is_some(), "Missing spell card: {}", id);
            let card = card.unwrap();
            assert_eq!(card.card_type, DeedCardType::Spell, "Card '{}' is not Spell", id);
            assert_eq!(card.sideways_value, 1, "Spell '{}' sideways_value != 1", id);
            assert!(matches!(card.powered_by, PoweredBy::Single(_)), "Spell '{}' has no powered_by", id);
        }
    }

    #[test]
    fn blood_rage_effects() {
        let card = get_card(CARD_BLOOD_RAGE).unwrap();
        assert_eq!(card.color, CardColor::Red);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Red));
        // Basic: Choice(Attack 2, Compound(TakeWound, Attack 5))
        match &card.basic_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(options[0], CardEffect::GainAttack { amount: 2, .. }));
                match &options[1] {
                    CardEffect::Compound { effects } => {
                        assert_eq!(effects.len(), 2);
                        assert!(matches!(effects[0], CardEffect::TakeWound));
                        assert!(matches!(effects[1], CardEffect::GainAttack { amount: 5, .. }));
                    }
                    _ => panic!("Expected Compound"),
                }
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn intimidate_effects() {
        let card = get_card(CARD_INTIMIDATE).unwrap();
        assert_eq!(card.color, CardColor::Red);
        // Basic: Compound(Choice(Influence 4, Attack 3), ChangeRep -1)
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::Choice { .. }));
                assert!(matches!(effects[1], CardEffect::ChangeReputation { amount: -1 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn blood_ritual_basic_has_take_wound_and_crystal() {
        let card = get_card(CARD_BLOOD_RITUAL).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3);
                assert!(matches!(effects[0], CardEffect::TakeWound));
                assert!(matches!(effects[1], CardEffect::GainCrystal { color: Some(BasicManaColor::Red) }));
                // 3rd is gain_mana_any_color (6-option choice)
                match &effects[2] {
                    CardEffect::Choice { options } => assert_eq!(options.len(), 6),
                    _ => panic!("Expected Choice for mana"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn blood_ritual_powered_has_three_mana_choices() {
        let card = get_card(CARD_BLOOD_RITUAL).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 5); // TakeWound + 3 mana choices + crystallize choice
                assert!(matches!(effects[0], CardEffect::TakeWound));
                for (i, effect) in effects.iter().enumerate().take(4).skip(1) {
                    match effect {
                        CardEffect::Choice { options } => assert_eq!(options.len(), 6),
                        _ => panic!("Expected Choice for mana at index {}", i),
                    }
                }
                // Last is Choice(ConvertManaToCrystal, Noop)
                match &effects[4] {
                    CardEffect::Choice { options } => {
                        assert_eq!(options.len(), 2);
                        assert!(matches!(options[0], CardEffect::ConvertManaToCrystal));
                        assert!(matches!(options[1], CardEffect::Noop));
                    }
                    _ => panic!("Expected crystallize choice"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn counterattack_is_scaling() {
        let card = get_card(CARD_COUNTERATTACK).unwrap();
        match &card.basic_effect {
            CardEffect::Scaling { factor, base_effect, bonus_per_count, .. } => {
                assert!(matches!(factor, ScalingFactor::PerEnemyBlocked));
                assert!(matches!(**base_effect, CardEffect::GainAttack { amount: 2, .. }));
                assert_eq!(*bonus_per_count, Some(2));
            }
            _ => panic!("Expected Scaling"),
        }
        match &card.powered_effect {
            CardEffect::Scaling { factor, base_effect, bonus_per_count, .. } => {
                assert!(matches!(factor, ScalingFactor::PerEnemyBlocked));
                assert!(matches!(**base_effect, CardEffect::GainAttack { amount: 4, .. }));
                assert_eq!(*bonus_per_count, Some(3));
            }
            _ => panic!("Expected Scaling"),
        }
    }

    #[test]
    fn flame_wave_is_scaling_per_enemy_wrapping_choice() {
        let card = get_card(CARD_FLAME_WALL).unwrap();
        match &card.basic_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    options[0],
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Melee,
                        element: Element::Fire,
                    }
                ));
                assert!(matches!(
                    options[1],
                    CardEffect::GainBlock {
                        amount: 7,
                        element: Element::Fire,
                    }
                ));
            }
            _ => panic!("Expected basic Flame Wall Choice"),
        }
        match &card.powered_effect {
            CardEffect::Scaling {
                factor,
                base_effect,
                bonus_per_count,
                maximum,
            } => {
                assert!(matches!(factor, ScalingFactor::PerEnemy));
                assert_eq!(*bonus_per_count, Some(2));
                assert_eq!(*maximum, None);
                match base_effect.as_ref() {
                    CardEffect::Choice { options } => {
                        assert_eq!(options.len(), 2);
                        assert!(matches!(
                            options[0],
                            CardEffect::GainAttack {
                                amount: 5,
                                combat_type: CombatType::Melee,
                                element: Element::Fire,
                            }
                        ));
                        assert!(matches!(
                            options[1],
                            CardEffect::GainBlock {
                                amount: 7,
                                element: Element::Fire,
                            }
                        ));
                    }
                    _ => panic!("Expected Choice inside Scaling for Flame Wave"),
                }
            }
            _ => panic!("Expected Scaling for powered Flame Wave"),
        }
    }

    #[test]
    fn bolt_cards_basic_crystal_powered_attack() {
        let bolts = [
            (CARD_FIRE_BOLT, BasicManaColor::Red, CombatType::Ranged, Element::Fire, 3),
            (CARD_ICE_BOLT, BasicManaColor::Blue, CombatType::Ranged, Element::Ice, 3),
            (CARD_CRUSHING_BOLT, BasicManaColor::Green, CombatType::Siege, Element::Physical, 3),
            (CARD_SWIFT_BOLT, BasicManaColor::White, CombatType::Ranged, Element::Physical, 4),
        ];
        for (id, color, ct, elem, amt) in bolts {
            let card = get_card(id).unwrap();
            assert!(matches!(card.basic_effect, CardEffect::GainCrystal { color: Some(c) } if c == color),
                "{} basic should be GainCrystal", id);
            match &card.powered_effect {
                CardEffect::GainAttack { amount, combat_type, element } => {
                    assert_eq!(*amount, amt, "{} powered amount", id);
                    assert_eq!(*combat_type, ct, "{} powered combat_type", id);
                    assert_eq!(*element, elem, "{} powered element", id);
                }
                _ => panic!("{} powered should be GainAttack", id),
            }
        }
    }

    #[test]
    fn refreshing_walk_is_conditional() {
        let card = get_card(CARD_REFRESHING_WALK).unwrap();
        assert_eq!(card.color, CardColor::Green);
        match &card.basic_effect {
            CardEffect::Conditional { condition, then_effect, else_effect } => {
                assert!(matches!(condition, EffectCondition::InCombat));
                assert!(matches!(**then_effect, CardEffect::GainMove { amount: 2 }));
                let else_eff = else_effect.as_ref().unwrap();
                match else_eff.as_ref() {
                    CardEffect::Compound { effects } => {
                        assert_eq!(effects.len(), 2);
                        assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
                        assert!(matches!(effects[1], CardEffect::GainHealing { amount: 1 }));
                    }
                    _ => panic!("Expected Compound in else branch"),
                }
            }
            _ => panic!("Expected Conditional"),
        }
    }

    #[test]
    fn in_need_is_scaling() {
        let card = get_card(CARD_IN_NEED).unwrap();
        assert_eq!(card.color, CardColor::Green);
        match &card.basic_effect {
            CardEffect::Scaling { factor, base_effect, bonus_per_count, .. } => {
                assert!(matches!(factor, ScalingFactor::PerWoundTotal));
                assert!(matches!(**base_effect, CardEffect::GainInfluence { amount: 3 }));
                assert_eq!(*bonus_per_count, Some(1));
            }
            _ => panic!("Expected Scaling"),
        }
    }

    #[test]
    fn steady_tempo_declares_move_and_end_turn_deck_placement() {
        let card = get_card(CARD_STEADY_TEMPO).unwrap();
        assert_eq!(card.color, CardColor::Blue);
        for (effect, move_amount, destination, requires_non_empty_deck) in [
            (&card.basic_effect, 2, CardDeckPosition::Bottom, true),
            (&card.powered_effect, 4, CardDeckPosition::Top, false),
        ] {
            let CardEffect::Compound { effects } = effect else {
                panic!("Expected a compound card effect")
            };
            assert_eq!(effects.len(), 2);
            assert!(matches!(effects[0], CardEffect::GainMove { amount } if amount == move_amount));
            assert!(matches!(
                effects[1],
                CardEffect::ScheduleEndTurn {
                    effect: CardEndTurnEffect::OfferDeckPlacement {
                        destination: actual_destination,
                        requires_non_empty_deck: actual_requirement,
                    }
                } if actual_destination == destination
                    && actual_requirement == requires_non_empty_deck
            ));
        }
    }

    // =========================================================================
    // Modifier-based advanced action card tests
    // =========================================================================

    #[test]
    fn into_the_heat_has_unit_combat_bonus_and_rule() {
        let card = get_card(CARD_INTO_THE_HEAT).unwrap();
        assert_eq!(card.color, CardColor::Red);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                // First: UnitCombatBonus +2/+2 scoped to AllUnits
                match &effects[0] {
                    CardEffect::ApplyModifier { effect, duration, scope } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::UnitCombatBonus {
                                attack_bonus: 2,
                                block_bonus: 2
                            }
                        ));
                        assert_eq!(*duration, ModifierDuration::Combat);
                        assert!(matches!(scope, ModifierScope::AllUnits));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
                // Second: RuleOverride UnitsCannotAbsorbDamage for the rest of the turn
                match &effects[1] {
                    CardEffect::ApplyModifier {
                        effect,
                        duration,
                        scope,
                    } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::RuleOverride {
                                rule: RuleOverride::UnitsCannotAbsorbDamage
                            }
                        ));
                        assert_eq!(*duration, ModifierDuration::Turn);
                        assert!(matches!(scope, ModifierScope::SelfScope));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                match &effects[0] {
                    CardEffect::ApplyModifier {
                        effect,
                        duration,
                        scope,
                    } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::UnitCombatBonus {
                                attack_bonus: 3,
                                block_bonus: 3
                            }
                        ));
                        assert_eq!(*duration, ModifierDuration::Combat);
                        assert!(matches!(scope, ModifierScope::AllUnits));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
                match &effects[1] {
                    CardEffect::ApplyModifier {
                        effect,
                        duration,
                        scope,
                    } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::RuleOverride {
                                rule: RuleOverride::UnitsCannotAbsorbDamage
                            }
                        ));
                        assert_eq!(*duration, ModifierDuration::Turn);
                        assert!(matches!(scope, ModifierScope::SelfScope));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn frost_bridge_has_terrain_cost_modifiers() {
        let card = get_card(CARD_FROST_BRIDGE).unwrap();
        assert_eq!(card.color, CardColor::Blue);
        // Basic: Move 2 + swamp costs 1
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::TerrainCost {
                                terrain: TerrainOrAll::Specific(Terrain::Swamp),
                                replace_cost: Some(1),
                                ..
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
        // Powered: Move 4 + lake costs 1 + swamp costs 1
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 4 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn ambush_has_attack_block_card_bonus() {
        let card = get_card(CARD_AMBUSH).unwrap();
        assert_eq!(card.color, CardColor::Green);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::AttackBlockCardBonus {
                                attack_bonus: 1,
                                block_bonus: 2,
                                ..
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn agility_has_move_to_attack_conversion() {
        let card = get_card(CARD_AGILITY).unwrap();
        assert_eq!(card.color, CardColor::White);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3); // Move + MoveToAttack + MoveCardsInCombat
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
            }
            _ => panic!("Expected Compound"),
        }
        // Powered has 4 effects (Move + 2 conversions + rule)
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 4);
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn diplomacy_basic_has_influence_to_block() {
        let card = get_card(CARD_DIPLOMACY).unwrap();
        assert_eq!(card.color, CardColor::White);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3); // Influence + conversion + rule
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 2 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn diplomacy_powered_has_element_choice() {
        let card = get_card(CARD_DIPLOMACY).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3); // Influence + Choice(ice/fire) + rule
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 4 }));
                // Second is a Choice between ice and fire conversions
                assert!(matches!(effects[1], CardEffect::Choice { .. }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn path_finding_basic_has_terrain_reduction() {
        let card = get_card(CARD_PATH_FINDING).unwrap();
        assert_eq!(card.color, CardColor::Green);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::TerrainCost {
                                terrain: TerrainOrAll::All,
                                amount: -1,
                                minimum: 2,
                                ..
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn path_finding_powered_has_six_terrain_replacements() {
        let card = get_card(CARD_PATH_FINDING).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                // Move 4 + 6 terrain cost modifiers
                assert_eq!(effects.len(), 7);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 4 }));
                for eff in &effects[1..] {
                    assert!(matches!(eff, CardEffect::ApplyModifier { .. }));
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn mountain_lore_basic_has_hand_limit_bonus() {
        let card = get_card(CARD_MOUNTAIN_LORE).unwrap();
        assert_eq!(card.color, CardColor::Green);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 3 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::MountainLoreHandLimit {
                                hills_bonus: 1,
                                mountain_bonus: 0
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn mountain_lore_powered_has_terrain_safe_and_cost() {
        let card = get_card(CARD_MOUNTAIN_LORE).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                // Move 5 + TerrainCost(mountain) + TerrainSafe(mountain) + HandLimit
                assert_eq!(effects.len(), 4);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 5 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    // =========================================================================
    // Batch 2: HandLimitBonus + modifier-producing + partial cards
    // =========================================================================

    #[test]
    fn explosive_bolt_basic_is_wound_plus_crystals() {
        let card = get_card(CARD_EXPLOSIVE_BOLT).unwrap();
        assert_eq!(card.card_type, DeedCardType::AdvancedAction);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3);
                assert!(matches!(effects[0], CardEffect::TakeWound));
                assert!(matches!(
                    effects[1],
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::White)
                    }
                ));
                assert!(matches!(
                    effects[2],
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Red)
                    }
                ));
            }
            _ => panic!("Expected Compound"),
        }
        // Powered: Ranged Attack 3 with armor reduction per defeat
        match &card.powered_effect {
            CardEffect::AttackWithDefeatBonus {
                amount,
                combat_type,
                element,
                armor_reduction_per_defeat,
                ..
            } => {
                assert_eq!(*amount, 3);
                assert_eq!(*combat_type, CombatType::Ranged);
                assert_eq!(*element, Element::Physical);
                assert_eq!(*armor_reduction_per_defeat, 1);
            }
            _ => panic!("Expected AttackWithDefeatBonus"),
        }
    }

    #[test]
    fn ice_shield_basic_is_ice_block() {
        let card = get_card(CARD_ICE_SHIELD).unwrap();
        assert_eq!(card.color, CardColor::Blue);
        match &card.basic_effect {
            CardEffect::GainBlock { amount, element } => {
                assert_eq!(*amount, 3);
                assert_eq!(*element, Element::Ice);
            }
            _ => panic!("Expected GainBlock"),
        }
        // Powered: Block 3 Ice + SelectCombatEnemy (armor -3, min 1, exclude ice resistant)
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(&effects[0], CardEffect::GainBlock { amount: 3, element: Element::Ice }));
                assert!(matches!(&effects[1], CardEffect::SelectCombatEnemy { .. }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn temporal_portal_basic_has_terrain_and_hand_limit() {
        let card = get_card(CARD_TEMPORAL_PORTAL).unwrap();
        assert_eq!(card.color, CardColor::Blue);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 5);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 1 }));
                // TerrainCost all = 1
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::TerrainCost {
                                terrain: TerrainOrAll::All,
                                replace_cost: Some(1),
                                ..
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier for terrain"),
                }
                // RuleOverride: IgnoreRampagingProvoke
                match &effects[2] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::RuleOverride {
                                rule: RuleOverride::IgnoreRampagingProvoke
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier for rule"),
                }
                // RuleOverride: IgnoreWallCost
                match &effects[3] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::RuleOverride {
                                rule: RuleOverride::IgnoreWallCost
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier for wall bypass"),
                }
                // HandLimitBonus
                assert!(matches!(effects[4], CardEffect::HandLimitBonus { bonus: 1 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn temporal_portal_powered_is_choice_of_two_compounds() {
        let card = get_card(CARD_TEMPORAL_PORTAL).unwrap();
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                // First option: Move 2 + modifiers + HL 1
                match &options[0] {
                    CardEffect::Compound { effects } => {
                        assert_eq!(effects.len(), 5);
                        assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
                        assert!(matches!(effects[4], CardEffect::HandLimitBonus { bonus: 1 }));
                    }
                    _ => panic!("Expected Compound in option 0"),
                }
                // Second option: Move 1 + modifiers + HL 2
                match &options[1] {
                    CardEffect::Compound { effects } => {
                        assert_eq!(effects.len(), 5);
                        assert!(matches!(effects[0], CardEffect::GainMove { amount: 1 }));
                        assert!(matches!(effects[4], CardEffect::HandLimitBonus { bonus: 2 }));
                    }
                    _ => panic!("Expected Compound in option 1"),
                }
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn song_of_wind_basic_has_terrain_reductions() {
        let card = get_card(CARD_SONG_OF_WIND).unwrap();
        assert_eq!(card.color, CardColor::White);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 4);
                assert!(matches!(effects[0], CardEffect::GainMove { amount: 2 }));
                // 3 terrain cost modifiers for plains/desert/wasteland
                for (i, eff) in effects.iter().enumerate().take(4).skip(1) {
                    match eff {
                        CardEffect::ApplyModifier { effect, .. } => {
                            assert!(matches!(
                                effect,
                                ModifierEffect::TerrainCost { amount: -1, .. }
                            ));
                        }
                        _ => panic!("Expected ApplyModifier at index {}", i),
                    }
                }
            }
            _ => panic!("Expected Compound"),
        }
        // Powered: SongOfWindPowered (custom handler)
        assert!(matches!(
            card.powered_effect,
            CardEffect::SongOfWindPowered { move_boost: 0 }
        ));
    }

    #[test]
    fn heroic_tale_basic_has_recruitment_bonus() {
        let card = get_card(CARD_HEROIC_TALE).unwrap();
        assert_eq!(card.color, CardColor::White);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 3 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, duration, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::RecruitmentBonus {
                                reputation_per_recruit: 1,
                                fame_per_recruit: 0
                            }
                        ));
                        assert_eq!(*duration, ModifierDuration::Turn);
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn heroic_tale_powered_has_fame_per_recruit() {
        let card = get_card(CARD_HEROIC_TALE).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 6 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::RecruitmentBonus {
                                reputation_per_recruit: 1,
                                fame_per_recruit: 1
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn learning_basic_has_learning_discount_to_discard() {
        let card = get_card(CARD_LEARNING).unwrap();
        assert_eq!(card.color, CardColor::White);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 2 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::LearningDiscount {
                                cost: 6,
                                destination: LearningDestination::Discard
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn learning_powered_has_learning_discount_to_hand() {
        let card = get_card(CARD_LEARNING).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 4 }));
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::LearningDiscount {
                                cost: 9,
                                destination: LearningDestination::Hand
                            }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn regeneration_basic_has_heal_and_ready_unit() {
        let card = get_card(CARD_REGENERATION).unwrap();
        assert_eq!(card.color, CardColor::Green);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainHealing { amount: 1 }));
                assert!(matches!(effects[1], CardEffect::ReadyUnit { max_level: 2 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn regeneration_powered_has_heal_and_ready_unit_level3() {
        let card = get_card(CARD_REGENERATION).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainHealing { amount: 2 }));
                assert!(matches!(effects[1], CardEffect::ReadyUnit { max_level: 3 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn force_of_nature_powered_is_choice() {
        let card = get_card(CARD_FORCE_OF_NATURE).unwrap();
        assert_eq!(card.color, CardColor::Green);
        // Basic: SelectUnitForModifier (grant Physical resistance)
        assert!(matches!(card.basic_effect, CardEffect::SelectUnitForModifier { .. }));
        // Powered: Choice(Siege 3, Block 6)
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                match &options[0] {
                    CardEffect::GainAttack {
                        amount,
                        combat_type,
                        ..
                    } => {
                        assert_eq!(*amount, 3);
                        assert_eq!(*combat_type, CombatType::Siege);
                    }
                    _ => panic!("Expected GainAttack"),
                }
                assert!(matches!(
                    options[1],
                    CardEffect::GainBlock {
                        amount: 6,
                        element: Element::Physical
                    }
                ));
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn all_new_batch2_and_3_cards_exist() {
        let cards = [
            CARD_EXPLOSIVE_BOLT,
            CARD_ICE_SHIELD,
            CARD_TEMPORAL_PORTAL,
            CARD_SONG_OF_WIND,
            CARD_HEROIC_TALE,
            CARD_LEARNING,
            CARD_FORCE_OF_NATURE,
            CARD_REGENERATION,
            CARD_CHIVALRY,
            CARD_STOUT_RESOLVE,
            CARD_SHIELD_BASH,
        ];
        for id in cards {
            assert!(
                get_card(id).is_some(),
                "Card '{}' should be defined",
                id
            );
            let card = get_card(id).unwrap();
            assert_eq!(card.card_type, DeedCardType::AdvancedAction);
            assert_eq!(card.sideways_value, 1);
        }
    }

    #[test]
    fn chivalry_basic_is_choice_attack_or_defeat_bonus() {
        let card = get_card(CARD_CHIVALRY).unwrap();
        assert_eq!(card.color, CardColor::White);
        match &card.basic_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                // Option 1: Attack 3 melee
                match &options[0] {
                    CardEffect::GainAttack {
                        amount,
                        combat_type,
                        ..
                    } => {
                        assert_eq!(*amount, 3);
                        assert_eq!(*combat_type, CombatType::Melee);
                    }
                    _ => panic!("Expected GainAttack"),
                }
                // Option 2: AttackWithDefeatBonus(2, rep+1)
                match &options[1] {
                    CardEffect::AttackWithDefeatBonus {
                        amount,
                        combat_type,
                        reputation_per_defeat,
                        fame_per_defeat,
                        ..
                    } => {
                        assert_eq!(*amount, 2);
                        assert_eq!(*combat_type, CombatType::Melee);
                        assert_eq!(*reputation_per_defeat, 1);
                        assert_eq!(*fame_per_defeat, 0);
                    }
                    _ => panic!("Expected AttackWithDefeatBonus"),
                }
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn chivalry_powered_has_fame_per_defeat() {
        let card = get_card(CARD_CHIVALRY).unwrap();
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                // Option 1: Attack 6
                assert!(matches!(
                    &options[0],
                    CardEffect::GainAttack { amount: 6, .. }
                ));
                // Option 2: AttackWithDefeatBonus(4, rep+1, fame+1)
                match &options[1] {
                    CardEffect::AttackWithDefeatBonus {
                        amount,
                        reputation_per_defeat,
                        fame_per_defeat,
                        ..
                    } => {
                        assert_eq!(*amount, 4);
                        assert_eq!(*reputation_per_defeat, 1);
                        assert_eq!(*fame_per_defeat, 1);
                    }
                    _ => panic!("Expected AttackWithDefeatBonus"),
                }
            }
            _ => panic!("Expected Choice"),
        }
    }

    // =========================================================================
    // Batch 6: DiscardForBonus cards
    // =========================================================================

    #[test]
    fn stout_resolve_basic_is_discard_for_bonus_wound_only() {
        let card = get_card(CARD_STOUT_RESOLVE).unwrap();
        assert_eq!(card.color, CardColor::Green);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Green));
        match &card.basic_effect {
            CardEffect::DiscardForBonus {
                choice_options,
                bonus_per_card,
                max_discards,
                discard_filter,
            } => {
                assert_eq!(choice_options.len(), 4);
                assert!(matches!(choice_options[0], CardEffect::GainMove { amount: 2 }));
                assert!(matches!(choice_options[1], CardEffect::GainInfluence { amount: 2 }));
                assert!(matches!(
                    choice_options[2],
                    CardEffect::GainAttack { amount: 2, combat_type: CombatType::Melee, .. }
                ));
                assert!(matches!(
                    choice_options[3],
                    CardEffect::GainBlock { amount: 2, element: Element::Physical }
                ));
                assert_eq!(*bonus_per_card, 1);
                assert_eq!(*max_discards, 1);
                assert_eq!(*discard_filter, DiscardForBonusFilter::WoundOnly);
            }
            _ => panic!("Expected DiscardForBonus"),
        }
    }

    #[test]
    fn stout_resolve_powered_is_discard_for_bonus_any() {
        let card = get_card(CARD_STOUT_RESOLVE).unwrap();
        match &card.powered_effect {
            CardEffect::DiscardForBonus {
                choice_options,
                bonus_per_card,
                max_discards,
                discard_filter,
            } => {
                assert_eq!(choice_options.len(), 4);
                assert!(matches!(choice_options[0], CardEffect::GainMove { amount: 3 }));
                assert!(matches!(choice_options[1], CardEffect::GainInfluence { amount: 3 }));
                assert!(matches!(
                    choice_options[2],
                    CardEffect::GainAttack { amount: 3, combat_type: CombatType::Melee, .. }
                ));
                assert!(matches!(
                    choice_options[3],
                    CardEffect::GainBlock { amount: 3, element: Element::Physical }
                ));
                assert_eq!(*bonus_per_card, 2);
                assert_eq!(*max_discards, u32::MAX);
                assert_eq!(*discard_filter, DiscardForBonusFilter::AnyMaxOneWound);
            }
            _ => panic!("Expected DiscardForBonus"),
        }
    }

    #[test]
    fn shield_bash_basic_is_block() {
        let card = get_card(CARD_SHIELD_BASH).unwrap();
        assert_eq!(card.color, CardColor::Blue);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Blue));
        match &card.basic_effect {
            CardEffect::GainBlock { amount, element } => {
                assert_eq!(*amount, 3);
                assert_eq!(*element, Element::Physical);
            }
            _ => panic!("Expected GainBlock"),
        }
        // Powered: Block 5 + ShieldBashArmorReduction modifier
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(&effects[0], CardEffect::GainBlock { amount: 5, element: Element::Physical }));
                assert!(matches!(&effects[1], CardEffect::ApplyModifier {
                    effect: ModifierEffect::ShieldBashArmorReduction, ..
                }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    // =========================================================================
    // Batch 7: Decompose, Ritual Attack, Pure Magic
    // =========================================================================

    #[test]
    fn decompose_basic_is_decompose_basic_mode() {
        let card = get_card(CARD_DECOMPOSE).unwrap();
        assert_eq!(card.color, CardColor::Red);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Red));
        match &card.basic_effect {
            CardEffect::Decompose { mode } => {
                assert_eq!(*mode, EffectMode::Basic);
            }
            _ => panic!("Expected Decompose"),
        }
    }

    #[test]
    fn decompose_powered_is_decompose_powered_mode() {
        let card = get_card(CARD_DECOMPOSE).unwrap();
        match &card.powered_effect {
            CardEffect::Decompose { mode } => {
                assert_eq!(*mode, EffectMode::Powered);
            }
            _ => panic!("Expected Decompose"),
        }
    }

    #[test]
    fn ritual_attack_basic_has_four_color_attacks() {
        let card = get_card(CARD_RITUAL_ATTACK).unwrap();
        assert_eq!(card.color, CardColor::Red);
        match &card.basic_effect {
            CardEffect::DiscardForAttack {
                attacks_by_color,
                destination,
            } => {
                assert_eq!(*destination, HandCardDestination::Removed);
                assert_eq!(attacks_by_color.len(), 4);
                // Red → Attack 5 Melee Physical
                let (c, eff) = &attacks_by_color[0];
                assert_eq!(*c, BasicManaColor::Red);
                assert!(matches!(eff, CardEffect::GainAttack { amount: 5, .. }));
                // Blue → Attack 3 Melee Ice
                let (c, eff) = &attacks_by_color[1];
                assert_eq!(*c, BasicManaColor::Blue);
                assert!(matches!(eff, CardEffect::GainAttack { amount: 3, element: Element::Ice, .. }));
            }
            _ => panic!("Expected DiscardForAttack"),
        }
    }

    #[test]
    fn ritual_attack_powered_has_fire_attacks() {
        let card = get_card(CARD_RITUAL_ATTACK).unwrap();
        match &card.powered_effect {
            CardEffect::DiscardForAttack {
                attacks_by_color,
                destination,
            } => {
                assert_eq!(*destination, HandCardDestination::Removed);
                assert_eq!(attacks_by_color.len(), 4);
                // Red → Fire Attack 6
                let (_, eff) = &attacks_by_color[0];
                assert!(matches!(eff, CardEffect::GainAttack { amount: 6, element: Element::Fire, .. }));
                // Blue → ColdFire Attack 4
                let (_, eff) = &attacks_by_color[1];
                assert!(matches!(eff, CardEffect::GainAttack { amount: 4, element: Element::ColdFire, .. }));
            }
            _ => panic!("Expected DiscardForAttack"),
        }
    }

    #[test]
    fn pure_magic_basic_is_amount_4() {
        let card = get_card(CARD_PURE_MAGIC).unwrap();
        assert_eq!(card.color, CardColor::Blue);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Blue));
        match &card.basic_effect {
            CardEffect::PureMagic { amount } => {
                assert_eq!(*amount, 4);
            }
            _ => panic!("Expected PureMagic"),
        }
    }

    #[test]
    fn pure_magic_powered_is_amount_7() {
        let card = get_card(CARD_PURE_MAGIC).unwrap();
        match &card.powered_effect {
            CardEffect::PureMagic { amount } => {
                assert_eq!(*amount, 7);
            }
            _ => panic!("Expected PureMagic"),
        }
    }

    // =========================================================================
    // Lost Legion hero-specific basic action cards
    // =========================================================================

    #[test]
    fn tovak_instinct_card_definition() {
        let card = get_card(CARD_TOVAK_INSTINCT).unwrap();
        assert_eq!(card.id, CARD_TOVAK_INSTINCT);
        assert_eq!(card.color, CardColor::Red);
        assert_eq!(card.card_type, DeedCardType::BasicAction);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Red));
        assert_eq!(card.sideways_value, 1);
        match &card.basic_effect {
            CardEffect::Choice { options } => assert_eq!(options.len(), 4),
            _ => panic!("Expected Choice with 4 options"),
        }
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 4);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 4 }));
            }
            _ => panic!("Expected Choice with 4 options"),
        }
    }

    #[test]
    fn goldyx_crystal_joy_card_definition() {
        let card = get_card(CARD_GOLDYX_CRYSTAL_JOY).unwrap();
        assert_eq!(card.id, CARD_GOLDYX_CRYSTAL_JOY);
        assert_eq!(card.color, CardColor::Blue);
        assert_eq!(card.card_type, DeedCardType::BasicAction);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Blue));
        assert_eq!(card.sideways_value, 1);
        assert!(matches!(
            card.basic_effect,
            CardEffect::Compound { ref effects }
                if matches!(effects.as_slice(), [
                    CardEffect::ConvertManaToCrystal,
                    CardEffect::ScheduleEndTurn {
                        effect: CardEndTurnEffect::OfferDiscardReclaim { allow_wounds: false }
                    }
                ])
        ));
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::Choice { ref options } if options.len() == 4));
                assert!(matches!(
                    effects[1],
                    CardEffect::ScheduleEndTurn {
                        effect: CardEndTurnEffect::OfferDiscardReclaim { allow_wounds: true }
                    }
                ));
            }
            _ => panic!("Expected compound powered effect with reclaim scheduling"),
        }
    }

    #[test]
    fn norowas_rejuvenate_card_definition() {
        let card = get_card(CARD_NOROWAS_REJUVENATE).unwrap();
        assert_eq!(card.id, CARD_NOROWAS_REJUVENATE);
        assert_eq!(card.color, CardColor::Green);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::Green));
        assert_eq!(card.sideways_value, 1);
        match &card.basic_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 4);
                assert!(matches!(options[0], CardEffect::GainHealing { amount: 1 }));
                assert!(matches!(options[3], CardEffect::ReadyUnit { max_level: 2 }));
            }
            _ => panic!("Expected Choice with 4 options"),
        }
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 4);
                assert!(matches!(options[0], CardEffect::GainHealing { amount: 2 }));
                assert!(matches!(options[3], CardEffect::ReadyUnit { max_level: 3 }));
            }
            _ => panic!("Expected Choice with 4 options"),
        }
    }

    #[test]
    fn axe_throw_card_definition() {
        let card = get_card(CARD_AXE_THROW).unwrap();
        assert_eq!(card.id, CARD_AXE_THROW);
        assert_eq!(card.color, CardColor::White);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::White));
        assert_eq!(card.sideways_value, 1);
        match &card.basic_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(options[0], CardEffect::GainMove { amount: 2 }));
            }
            _ => panic!("Expected Choice with 2 options"),
        }
        match &card.powered_effect {
            CardEffect::AttackWithDefeatBonus {
                amount,
                combat_type,
                element,
                fame_per_defeat,
                ..
            } => {
                assert_eq!(*amount, 3);
                assert_eq!(*combat_type, CombatType::Ranged);
                assert_eq!(*element, Element::Physical);
                assert_eq!(*fame_per_defeat, 1);
            }
            _ => panic!("Expected AttackWithDefeatBonus"),
        }
    }

    #[test]
    fn arythea_mana_pull_card_definition() {
        let card = get_card(CARD_ARYTHEA_MANA_PULL).unwrap();
        assert_eq!(card.id, CARD_ARYTHEA_MANA_PULL);
        assert_eq!(card.color, CardColor::White);
        assert_eq!(card.powered_by, PoweredBy::Single(BasicManaColor::White));
        assert_eq!(card.sideways_value, 1);
        // Basic: Compound(ExtraSourceDie, BlackAsAnyColor)
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
            }
            _ => panic!("Expected Compound with 2 modifiers"),
        }
        // Powered: ManaDrawPowered { dice_count: 2, tokens_per_die: 1 }
        match &card.powered_effect {
            CardEffect::ManaDrawPowered {
                dice_count,
                tokens_per_die,
            } => {
                assert_eq!(*dice_count, 2);
                assert_eq!(*tokens_per_die, 1);
            }
            _ => panic!("Expected ManaDrawPowered"),
        }
    }

    // =========================================================================
    // Artifact card tests
    // =========================================================================

    #[test]
    fn all_artifact_cards_lookup() {
        for id in ARTIFACT_IDS {
            assert!(
                get_artifact_card(id).is_some(),
                "Missing artifact card: {}",
                id
            );
            // Also via get_card
            assert!(
                get_card(id).is_some(),
                "Artifact not in get_card: {}",
                id
            );
        }
    }

    #[test]
    fn artifact_count_is_25() {
        assert_eq!(ARTIFACT_IDS.len(), 25);
    }

    #[test]
    fn all_artifacts_have_sideways_value_1() {
        for id in ARTIFACT_IDS {
            let card = get_card(id).unwrap();
            assert_eq!(
                card.sideways_value, 1,
                "Artifact '{}' sideways_value != 1",
                id
            );
        }
    }

    #[test]
    fn all_artifacts_have_correct_card_type() {
        for id in ARTIFACT_IDS {
            let card = get_artifact_card(id).unwrap();
            assert_eq!(
                card.card_type,
                DeedCardType::Artifact,
                "Card {} should be Artifact type",
                id
            );
        }
    }

    #[test]
    fn all_artifacts_except_mysterious_box_destroy_on_powered() {
        for id in ARTIFACT_IDS {
            let card = get_artifact_card(id).unwrap();
            if id == &CARD_MYSTERIOUS_BOX {
                assert!(
                    !card.destroy_on_powered,
                    "Mysterious Box should NOT destroy on powered"
                );
            } else {
                assert!(
                    card.destroy_on_powered,
                    "Card {} should destroy on powered",
                    id
                );
            }
        }
    }

    #[test]
    fn ruby_ring_basic_gives_mana_crystal_fame() {
        let card = get_artifact_card(CARD_RUBY_RING).unwrap();
        assert_eq!(card.color, CardColor::Red);
        assert_eq!(card.powered_by, PoweredBy::Free);
        assert_eq!(card.sideways_value, 1);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3);
                assert!(matches!(
                    effects[0],
                    CardEffect::GainMana {
                        color: ManaColor::Red,
                        amount: 1
                    }
                ));
                assert!(matches!(
                    effects[1],
                    CardEffect::GainCrystal {
                        color: Some(BasicManaColor::Red)
                    }
                ));
                assert!(matches!(effects[2], CardEffect::GainFame { amount: 1 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn ruby_ring_powered_gives_endless_mana() {
        let card = get_artifact_card(CARD_RUBY_RING).unwrap();
        match &card.powered_effect {
            CardEffect::ApplyModifier { effect, duration, .. } => {
                assert!(matches!(duration, ModifierDuration::Turn));
                match effect {
                    ModifierEffect::EndlessMana { colors } => {
                        assert_eq!(colors.len(), 2);
                        assert!(colors.contains(&ManaColor::Red));
                        assert!(colors.contains(&ManaColor::Black));
                    }
                    _ => panic!("Expected EndlessMana"),
                }
            }
            _ => panic!("Expected ApplyModifier"),
        }
    }

    #[test]
    fn rings_have_sideways_value_1() {
        for id in &[CARD_RUBY_RING, CARD_SAPPHIRE_RING, CARD_DIAMOND_RING, CARD_EMERALD_RING] {
            let card = get_artifact_card(id).unwrap();
            assert_eq!(card.sideways_value, 1, "Ring {} should have sideways_value 1", id);
        }
    }

    #[test]
    fn endless_bag_of_gold_basic_influence_and_fame() {
        let card = get_artifact_card(CARD_ENDLESS_BAG_OF_GOLD).unwrap();
        assert_eq!(card.color, CardColor::Colorless);
        assert_eq!(card.sideways_value, 1);
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 4 }));
                assert!(matches!(effects[1], CardEffect::GainFame { amount: 2 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn endless_bag_of_gold_powered_influence_and_fame() {
        let card = get_artifact_card(CARD_ENDLESS_BAG_OF_GOLD).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainInfluence { amount: 9 }));
                assert!(matches!(effects[1], CardEffect::GainFame { amount: 3 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn banner_of_courage_powered_readies_all_units() {
        let card = get_artifact_card(CARD_BANNER_OF_COURAGE).unwrap();
        assert!(matches!(card.powered_effect, CardEffect::ReadyAllUnits));
    }

    #[test]
    fn banner_of_fortitude_powered_heals_all_units() {
        let card = get_artifact_card(CARD_BANNER_OF_FORTITUDE).unwrap();
        assert!(matches!(card.powered_effect, CardEffect::HealAllUnits));
    }

    #[test]
    fn banner_of_protection_powered_activates() {
        let card = get_artifact_card(CARD_BANNER_OF_PROTECTION).unwrap();
        assert!(matches!(card.powered_effect, CardEffect::ActivateBannerProtection));
        assert_eq!(card.sideways_value, 1);
    }

    #[test]
    fn banner_of_fear_powered_skip_attack() {
        let card = get_artifact_card(CARD_BANNER_OF_FEAR).unwrap();
        assert!(matches!(card.powered_effect, CardEffect::BannerOfFearPowered));
    }

    #[test]
    fn horn_of_wrath_basic_siege_with_wound_risk() {
        let card = get_artifact_card(CARD_HORN_OF_WRATH).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                match &effects[0] {
                    CardEffect::GainAttack { amount, combat_type, .. } => {
                        assert_eq!(*amount, 5);
                        assert_eq!(*combat_type, CombatType::Siege);
                    }
                    _ => panic!("Expected GainAttack"),
                }
                assert!(matches!(effects[1], CardEffect::RollDieForWound { die_count: 1 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn horn_of_wrath_powered_six_option_siege_choice() {
        let card = get_artifact_card(CARD_HORN_OF_WRATH).unwrap();
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 6);
                assert!(matches!(
                    options[0],
                    CardEffect::GainAttack {
                        amount: 5,
                        combat_type: CombatType::Siege,
                        element: Element::Physical,
                    }
                ));
                for extra in 1u32..=5 {
                    match &options[extra as usize] {
                        CardEffect::Compound { effects } => {
                            assert_eq!(effects.len(), 2);
                            assert!(matches!(
                                effects[0],
                                CardEffect::GainAttack {
                                    amount,
                                    combat_type: CombatType::Siege,
                                    element: Element::Physical,
                                } if amount == 5 + extra
                            ));
                            assert!(matches!(
                                effects[1],
                                CardEffect::RollDieForWound { die_count } if die_count == extra
                            ));
                        }
                        other => panic!("Expected Compound for +{extra}, got {other:?}"),
                    }
                }
            }
            other => panic!("Expected 6-option Choice, got {other:?}"),
        }
    }

    #[test]
    fn shield_of_fallen_kings_basic_block_options() {
        let card = get_artifact_card(CARD_SHIELD_OF_THE_FALLEN_KINGS).unwrap();
        match &card.basic_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    options[0],
                    CardEffect::GainBlock { amount: 6, element: Element::Physical }
                ));
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn shield_of_fallen_kings_powered_coldfire_block() {
        let card = get_artifact_card(CARD_SHIELD_OF_THE_FALLEN_KINGS).unwrap();
        match &card.powered_effect {
            CardEffect::Choice { options } => {
                assert_eq!(options.len(), 2);
                assert!(matches!(
                    options[0],
                    CardEffect::GainBlock { amount: 8, element: Element::ColdFire }
                ));
            }
            _ => panic!("Expected Choice"),
        }
    }

    #[test]
    fn amulet_of_the_sun_basic_gold_mana() {
        let card = get_artifact_card(CARD_AMULET_OF_THE_SUN).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert!(matches!(
                    effects[0],
                    CardEffect::GainMana { color: ManaColor::Gold, amount: 1 }
                ));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn endless_gem_pouch_basic_rolls_dice() {
        let card = get_artifact_card(CARD_ENDLESS_GEM_POUCH).unwrap();
        assert!(matches!(
            card.basic_effect,
            CardEffect::RollForCrystals { die_count: 2 }
        ));
    }

    #[test]
    fn book_of_wisdom_uses_book_effect() {
        let card = get_artifact_card(CARD_BOOK_OF_WISDOM).unwrap();
        assert!(matches!(
            card.basic_effect,
            CardEffect::BookOfWisdom { mode: mk_types::pending::EffectMode::Basic }
        ));
        assert!(matches!(
            card.powered_effect,
            CardEffect::BookOfWisdom { mode: mk_types::pending::EffectMode::Powered }
        ));
    }

    #[test]
    fn mysterious_box_single_effect_artifact() {
        let card = get_artifact_card(CARD_MYSTERIOUS_BOX).unwrap();
        assert!(!card.destroy_on_powered);
        assert!(matches!(card.powered_by, PoweredBy::None));
        assert!(matches!(card.basic_effect, CardEffect::MysteriousBox));
        assert!(matches!(card.powered_effect, CardEffect::MysteriousBox));
    }

    #[test]
    fn druidic_staff_basic_and_powered() {
        let card = get_artifact_card(CARD_DRUIDIC_STAFF).unwrap();
        assert!(matches!(card.basic_effect, CardEffect::DruidicStaffBasic));
        assert!(matches!(card.powered_effect, CardEffect::DruidicStaffPowered));
    }

    #[test]
    fn soul_harvester_basic_melee_with_tracking() {
        let card = get_artifact_card(CARD_SOUL_HARVESTER).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                match &effects[0] {
                    CardEffect::GainAttack { amount, combat_type, .. } => {
                        assert_eq!(*amount, 3);
                        assert_eq!(*combat_type, CombatType::Melee);
                    }
                    _ => panic!("Expected GainAttack"),
                }
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::SoulHarvesterCrystalTracking { limit: 1, .. }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn soul_harvester_powered_melee_8_unlimited_tracking() {
        let card = get_artifact_card(CARD_SOUL_HARVESTER).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                match &effects[0] {
                    CardEffect::GainAttack { amount, .. } => assert_eq!(*amount, 8),
                    _ => panic!("Expected GainAttack"),
                }
                match &effects[1] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::SoulHarvesterCrystalTracking { limit: 99, .. }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn golden_grail_basic_fame_tracking_and_healing() {
        let card = get_artifact_card(CARD_GOLDEN_GRAIL).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                match &effects[0] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(
                            effect,
                            ModifierEffect::GoldenGrailFameTracking { remaining_healing_points: 2 }
                        ));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
                assert!(matches!(effects[1], CardEffect::GainHealing { amount: 2 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn golden_grail_powered_draw_on_heal_and_healing_6() {
        let card = get_artifact_card(CARD_GOLDEN_GRAIL).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                match &effects[0] {
                    CardEffect::ApplyModifier { effect, .. } => {
                        assert!(matches!(effect, ModifierEffect::GoldenGrailDrawOnHeal));
                    }
                    _ => panic!("Expected ApplyModifier"),
                }
                assert!(matches!(effects[1], CardEffect::GainHealing { amount: 6 }));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn banner_of_command_powered_fame_and_free_recruit() {
        let card = get_artifact_card(CARD_BANNER_OF_COMMAND).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                assert!(matches!(effects[0], CardEffect::GainFame { amount: 2 }));
                assert!(matches!(effects[1], CardEffect::FreeRecruit));
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn banner_of_glory_has_printed_powered_modifiers() {
        use mk_types::modifier::*;
        let card = get_artifact_card(CARD_BANNER_OF_GLORY).unwrap();
        assert!(matches!(card.basic_effect, CardEffect::Noop));
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 3);
                assert!(matches!(
                    &effects[0],
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::UnitCombatBonus {
                            attack_bonus: 1,
                            block_bonus: 1,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::AllUnits,
                    }
                ));
                assert!(matches!(
                    &effects[1],
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::UnitArmorBonus { amount: 1 },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::AllUnits,
                    }
                ));
                assert!(matches!(
                    &effects[2],
                    CardEffect::ApplyModifier {
                        effect: ModifierEffect::BannerGloryFameTracking {
                            unit_instance_ids_awarded,
                        },
                        duration: ModifierDuration::Turn,
                        scope: ModifierScope::SelfScope,
                    } if unit_instance_ids_awarded.is_empty()
                ));
                assert!(
                    !effects
                        .iter()
                        .any(|e| matches!(e, CardEffect::FamePerEnemyDefeated { .. })),
                    "Banner of Glory must not use FamePerEnemyDefeated"
                );
                let description = card
                    .powered_effect
                    .describe()
                    .expect("Banner of Glory powered effect should have an activity-feed description");
                assert_eq!(
                    description,
                    "Units +1 Attack/+1 Block, Units +1 Armor, +1 Fame per Unit that attacks or blocks"
                );
            }
            _ => panic!("Expected Compound"),
        }
    }

    // =========================================================================
    // Step 3: Amulet card definition tests
    // =========================================================================

    #[test]
    fn amulet_of_the_sun_basic_has_forest_terrain_and_gold_override() {
        use mk_types::modifier::*;
        let card = get_artifact_card(CARD_AMULET_OF_THE_SUN).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                // First: Gold mana
                assert!(matches!(
                    effects[0],
                    CardEffect::GainMana {
                        color: ManaColor::Gold,
                        amount: 1
                    }
                ));
                // Second: Compound of terrain + rule override
                match &effects[1] {
                    CardEffect::Compound { effects: inner } => {
                        assert_eq!(inner.len(), 2);
                        match &inner[0] {
                            CardEffect::ApplyModifier { effect, .. } => {
                                assert!(matches!(
                                    effect,
                                    ModifierEffect::TerrainCost {
                                        terrain: TerrainOrAll::Specific(Terrain::Forest),
                                        replace_cost: Some(3),
                                        ..
                                    }
                                ));
                            }
                            other => panic!("Expected ApplyModifier(TerrainCost), got {:?}", other),
                        }
                        match &inner[1] {
                            CardEffect::ApplyModifier { effect, .. } => {
                                assert!(matches!(
                                    effect,
                                    ModifierEffect::RuleOverride {
                                        rule: RuleOverride::AllowGoldAtNight
                                    }
                                ));
                            }
                            other => panic!(
                                "Expected ApplyModifier(RuleOverride), got {:?}",
                                other
                            ),
                        }
                    }
                    other => panic!("Expected inner Compound, got {:?}", other),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn amulet_of_the_sun_powered_has_3_gold_mana() {
        let card = get_artifact_card(CARD_AMULET_OF_THE_SUN).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                assert!(effects.len() >= 2);
                assert!(matches!(
                    effects[0],
                    CardEffect::GainMana {
                        color: ManaColor::Gold,
                        amount: 3
                    }
                ));
            }
            _ => panic!("Expected Compound"),
        }
        assert!(card.destroy_on_powered);
    }

    #[test]
    fn amulet_of_darkness_basic_has_desert_terrain_and_black_override() {
        use mk_types::modifier::*;
        let card = get_artifact_card(CARD_AMULET_OF_DARKNESS).unwrap();
        match &card.basic_effect {
            CardEffect::Compound { effects } => {
                assert_eq!(effects.len(), 2);
                // Second: Compound of terrain + rule override
                match &effects[1] {
                    CardEffect::Compound { effects: inner } => {
                        assert_eq!(inner.len(), 2);
                        match &inner[0] {
                            CardEffect::ApplyModifier { effect, .. } => {
                                assert!(matches!(
                                    effect,
                                    ModifierEffect::TerrainCost {
                                        terrain: TerrainOrAll::Specific(Terrain::Desert),
                                        replace_cost: Some(3),
                                        ..
                                    }
                                ));
                            }
                            other => panic!("Expected ApplyModifier(TerrainCost), got {:?}", other),
                        }
                        match &inner[1] {
                            CardEffect::ApplyModifier { effect, .. } => {
                                assert!(matches!(
                                    effect,
                                    ModifierEffect::RuleOverride {
                                        rule: RuleOverride::AllowBlackAtDay
                                    }
                                ));
                            }
                            other => panic!(
                                "Expected ApplyModifier(RuleOverride), got {:?}",
                                other
                            ),
                        }
                    }
                    other => panic!("Expected inner Compound, got {:?}", other),
                }
            }
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn amulet_of_darkness_powered_has_3_any_color_mana() {
        let card = get_artifact_card(CARD_AMULET_OF_DARKNESS).unwrap();
        match &card.powered_effect {
            CardEffect::Compound { effects } => {
                // 3 × any_color + darkness_bonus
                assert_eq!(effects.len(), 4);
            }
            _ => panic!("Expected Compound"),
        }
        assert!(card.destroy_on_powered);
    }

    #[test]
    fn exported_card_id_constants_resolve_and_match_wire_strings() {
        let basic_cases: &[(&str, &str)] = &[
            (CARD_MARCH, "march"),
            (CARD_STAMINA, "stamina"),
            (CARD_SWIFTNESS, "swiftness"),
            (CARD_RAGE, "rage"),
            (CARD_DETERMINATION, "determination"),
            (CARD_TRANQUILITY, "tranquility"),
            (CARD_PROMISE, "promise"),
            (CARD_THREATEN, "threaten"),
            (CARD_CRYSTALLIZE, "crystallize"),
            (CARD_MANA_DRAW, "mana_draw"),
            (CARD_CONCENTRATION, "concentration"),
            (CARD_IMPROVISATION, "improvisation"),
            (CARD_WOUND, "wound"),
        ];
        let hero_cases: &[(&str, &str)] = &[
            (CARD_ARYTHEA_BATTLE_VERSATILITY, "arythea_battle_versatility"),
            (CARD_TOVAK_COLD_TOUGHNESS, "tovak_cold_toughness"),
            (CARD_GOLDYX_WILL_FOCUS, "goldyx_will_focus"),
            (CARD_NOROWAS_NOBLE_MANNERS, "norowas_noble_manners"),
            (CARD_WOLFHAWK_SWIFT_REFLEXES, "wolfhawk_swift_reflexes"),
            (CARD_WOLFHAWK_TIRELESSNESS, "wolfhawk_tirelessness"),
            (CARD_KRANG_SAVAGE_HARVESTING, "krang_savage_harvesting"),
            (CARD_KRANG_RUTHLESS_COERCION, "krang_ruthless_coercion"),
            (CARD_KRANG_BATTLE_RAGE, "krang_battle_rage"),
            (CARD_BRAEVALAR_ONE_WITH_THE_LAND, "braevalar_one_with_the_land"),
            (CARD_BRAEVALAR_DRUIDIC_PATHS, "braevalar_druidic_paths"),
            (CARD_TOVAK_INSTINCT, "tovak_instinct"),
            (CARD_GOLDYX_CRYSTAL_JOY, "goldyx_crystal_joy"),
            (CARD_NOROWAS_REJUVENATE, "norowas_rejuvenate"),
            (CARD_AXE_THROW, "axe_throw"),
            (CARD_ARYTHEA_MANA_PULL, "arythea_mana_pull"),
        ];
        let aa_cases: &[(&str, &str)] = &[
            (CARD_BLOOD_RAGE, "blood_rage"),
            (CARD_INTIMIDATE, "intimidate"),
            (CARD_BLOOD_RITUAL, "blood_ritual"),
            (CARD_COUNTERATTACK, "counterattack"),
            (CARD_FIRE_BOLT, "fire_bolt"),
            (CARD_INTO_THE_HEAT, "into_the_heat"),
            (CARD_DECOMPOSE, "decompose"),
            (CARD_RITUAL_ATTACK, "ritual_attack"),
            (CARD_MAXIMAL_EFFECT, "maximal_effect"),
            (CARD_BLOOD_OF_ANCIENTS, "blood_of_ancients"),
            (CARD_ICE_BOLT, "ice_bolt"),
            (CARD_STEADY_TEMPO, "steady_tempo"),
            (CARD_FROST_BRIDGE, "frost_bridge"),
            (CARD_ICE_SHIELD, "ice_shield"),
            (CARD_TEMPORAL_PORTAL, "temporal_portal"),
            (CARD_PURE_MAGIC, "pure_magic"),
            (CARD_SHIELD_BASH, "shield_bash"),
            (CARD_CRYSTAL_MASTERY, "crystal_mastery"),
            (CARD_MAGIC_TALENT, "magic_talent"),
            (CARD_SPELL_FORGE, "spell_forge"),
            (CARD_REFRESHING_WALK, "refreshing_walk"),
            (CARD_IN_NEED, "in_need"),
            (CARD_CRUSHING_BOLT, "crushing_bolt"),
            (CARD_AMBUSH, "ambush"),
            (CARD_PATH_FINDING, "path_finding"),
            (CARD_MOUNTAIN_LORE, "mountain_lore"),
            (CARD_FORCE_OF_NATURE, "force_of_nature"),
            (CARD_REGENERATION, "regeneration"),
            (CARD_STOUT_RESOLVE, "stout_resolve"),
            (CARD_TRAINING, "training"),
            (CARD_POWER_OF_CRYSTALS, "power_of_crystals"),
            (CARD_SWIFT_BOLT, "swift_bolt"),
            (CARD_AGILITY, "agility"),
            (CARD_DIPLOMACY, "diplomacy"),
            (CARD_SONG_OF_WIND, "song_of_wind"),
            (CARD_HEROIC_TALE, "heroic_tale"),
            (CARD_LEARNING, "learning"),
            (CARD_CHIVALRY, "chivalry"),
            (CARD_MANA_STORM, "mana_storm"),
            (CARD_PEACEFUL_MOMENT, "peaceful_moment"),
            (CARD_DODGE_AND_WEAVE, "dodge_and_weave"),
            (CARD_EXPLOSIVE_BOLT, "explosive_bolt"),
            (CARD_RUSH_OF_ADRENALINE, "rush_of_adrenaline"),
            (CARD_CHILLING_STARE, "chilling_stare"),
        ];
        let spell_cases: &[(&str, &str)] = &[
            (CARD_FIREBALL, "fireball"),
            (CARD_FLAME_WALL, "flame_wall"),
            (CARD_TREMOR, "tremor"),
            (CARD_MANA_MELTDOWN, "mana_meltdown"),
            (CARD_DEMOLISH, "demolish"),
            (CARD_BURNING_SHIELD, "burning_shield"),
            (CARD_OFFERING, "offering"),
            (CARD_SNOWSTORM, "snowstorm"),
            (CARD_CHILL, "chill"),
            (CARD_MIST_FORM, "mist_form"),
            (CARD_MANA_CLAIM, "mana_claim"),
            (CARD_SPACE_BENDING, "space_bending"),
            (CARD_MANA_BOLT, "mana_bolt"),
            (CARD_RESTORATION, "restoration"),
            (CARD_ENERGY_FLOW, "energy_flow"),
            (CARD_UNDERGROUND_TRAVEL, "underground_travel"),
            (CARD_MEDITATION, "meditation"),
            (CARD_WHIRLWIND, "whirlwind"),
            (CARD_EXPOSE, "expose"),
            (CARD_CURE, "cure"),
            (CARD_CALL_TO_ARMS, "call_to_arms"),
            (CARD_MIND_READ, "mind_read"),
            (CARD_WINGS_OF_WIND, "wings_of_wind"),
            (CARD_CHARM, "charm"),
        ];
        let artifact_cases: &[(&str, &str)] = &[
            (CARD_RUBY_RING, "ruby_ring"),
            (CARD_SAPPHIRE_RING, "sapphire_ring"),
            (CARD_DIAMOND_RING, "diamond_ring"),
            (CARD_EMERALD_RING, "emerald_ring"),
            (CARD_ENDLESS_BAG_OF_GOLD, "endless_bag_of_gold"),
            (CARD_BANNER_OF_COMMAND, "banner_of_command"),
            (CARD_BANNER_OF_COURAGE, "banner_of_courage"),
            (CARD_BANNER_OF_FORTITUDE, "banner_of_fortitude"),
            (CARD_BANNER_OF_PROTECTION, "banner_of_protection"),
            (CARD_BANNER_OF_FEAR, "banner_of_fear"),
            (CARD_BANNER_OF_GLORY, "banner_of_glory"),
            (CARD_SWORD_OF_JUSTICE, "sword_of_justice"),
            (CARD_HORN_OF_WRATH, "horn_of_wrath"),
            (CARD_BOW_OF_STARSDAWN, "bow_of_starsdawn"),
            (CARD_SOUL_HARVESTER, "soul_harvester"),
            (CARD_SHIELD_OF_THE_FALLEN_KINGS, "shield_of_the_fallen_kings"),
            (CARD_AMULET_OF_THE_SUN, "amulet_of_the_sun"),
            (CARD_AMULET_OF_DARKNESS, "amulet_of_darkness"),
            (CARD_GOLDEN_GRAIL, "golden_grail"),
            (CARD_ENDLESS_GEM_POUCH, "endless_gem_pouch"),
            (CARD_BOOK_OF_WISDOM, "book_of_wisdom"),
            (CARD_TOME_OF_ALL_SPELLS, "tome_of_all_spells"),
            (CARD_CIRCLET_OF_PROFICIENCY, "circlet_of_proficiency"),
            (CARD_DRUIDIC_STAFF, "druidic_staff"),
            (CARD_MYSTERIOUS_BOX, "mysterious_box"),
        ];

        let groups: &[(&str, &[&str], fn(&str) -> Option<CardDefinition>, &[(&str, &str)])] = &[
            ("basic", BASIC_ACTION_IDS, get_basic_action_card, basic_cases),
            ("hero", HERO_CARD_IDS, get_hero_card, hero_cases),
            ("advanced_action", ADVANCED_ACTION_IDS, get_advanced_action_card, aa_cases),
            ("spell", SPELL_IDS, get_spell_card, spell_cases),
            ("artifact", ARTIFACT_IDS, get_artifact_card, artifact_cases),
        ];

        let mut total = 0;
        for &(group_name, slice, lookup, cases) in groups {
            assert_eq!(
                slice.len(),
                cases.len(),
                "{group_name} slice length drifted"
            );
            for (idx, &(constant, expected_wire)) in cases.iter().enumerate() {
                assert_eq!(constant, expected_wire);
                assert_eq!(
                    slice[idx], expected_wire,
                    "{group_name} canonical slice order drifted at index {idx}"
                );
                let group_def = lookup(constant).unwrap_or_else(|| {
                    panic!("{group_name} constant '{constant}' did not resolve via group lookup")
                });
                assert_eq!(group_def.id, expected_wire);
                let def = get_card(constant).unwrap_or_else(|| {
                    panic!("exported card constant '{constant}' did not resolve via get_card")
                });
                assert_eq!(def.id, expected_wire);
            }
            total += cases.len();
        }
        assert_eq!(total, 122);

        // Hero-specific basic actions must not leak into standard basic action lookup
        // (Shapeshift uses get_card() + DeedCardType::BasicAction so hero-specific Basic Actions are eligible).
        for &(constant, _) in hero_cases {
            assert!(
                get_basic_action_card(constant).is_none(),
                "hero card '{constant}' must not resolve via get_basic_action_card"
            );
        }

        assert_eq!(BANNER_CARD_IDS.len(), 6);
        for &banner_id in &BANNER_CARD_IDS {
            let def = get_artifact_card(banner_id).expect("banner constant must resolve as artifact");
            assert!(def.basic_categories.contains(&CardCategory::Banner));
        }
    }

    #[test]
    fn all_card_ids_covers_unique_resolvable_deed_cards() {
        let ids = all_card_ids();
        assert_eq!(ids.len(), 122);
        let unique: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "duplicate ID in all_card_ids()");
        for id in ids {
            assert!(get_card(id).is_some(), "all_card_ids() entry '{id}' failed get_card()");
        }
    }

    #[test]
    fn action_cards_match_for_upgrade_color_dual_category_special_and_exclusions() {
        // Same color matches even if categories differ (e.g. both Red or both Green).
        assert!(action_cards_match_for_upgrade(CARD_INTIMIDATE, CARD_RAGE));
        assert!(action_cards_match_for_upgrade(CARD_IN_NEED, CARD_MARCH));
        // Dual-category union: Swiftness (White, [Movement] / [Combat]) matches both
        // Path Finding (Green, Movement) via basic_categories and Blood Rage (Red, Combat) via powered_categories.
        assert!(action_cards_match_for_upgrade(CARD_PATH_FINDING, CARD_SWIFTNESS));
        assert!(action_cards_match_for_upgrade(CARD_BLOOD_RAGE, CARD_SWIFTNESS));
        // Cross-color category match: Diplomacy (White, Influence) matches Promise (White) and Threaten (Red, Influence).
        assert!(action_cards_match_for_upgrade(CARD_DIPLOMACY, CARD_THREATEN));
        // Non-matching color and category (e.g. Red Combat vs Green Movement).
        assert!(!action_cards_match_for_upgrade(CARD_BLOOD_RAGE, CARD_MARCH));
        // Action -> Special normalization: Temporal Portal (Blue, Action) matches Mana Draw (White, Special).
        assert!(action_cards_match_for_upgrade(CARD_TEMPORAL_PORTAL, CARD_MANA_DRAW));
        // Wounds, Spells, Artifacts, and non-AA targets are excluded.
        assert!(!action_cards_match_for_upgrade(CARD_DIPLOMACY, CARD_WOUND));
        assert!(!action_cards_match_for_upgrade(CARD_DIPLOMACY, CARD_FIREBALL));
        assert!(!action_cards_match_for_upgrade(CARD_DIPLOMACY, CARD_AMULET_OF_THE_SUN));
        assert!(!action_cards_match_for_upgrade(CARD_MARCH, CARD_RAGE));
        assert!(!action_cards_match_for_upgrade(CARD_FIREBALL, CARD_RAGE));
        assert_eq!(action_card_category_mask(CARD_WOUND), 0);
        assert_eq!(action_card_category_mask(CARD_FIREBALL), 0);
    }

    #[test]
    fn spell_colors_are_six_per_color_with_tremor_and_cure_green() {
        let tremor = get_spell_card(CARD_TREMOR).expect("tremor spell must exist");
        assert_eq!(tremor.color, CardColor::Green);
        assert_eq!(tremor.powered_by, PoweredBy::Single(BasicManaColor::Green));

        let cure = get_spell_card(CARD_CURE).expect("cure spell must exist");
        assert_eq!(cure.color, CardColor::Green);
        assert_eq!(cure.powered_by, PoweredBy::Single(BasicManaColor::Green));

        let mut counts = [0usize; 4]; // R, B, G, W
        for &id in SPELL_IDS {
            let def = get_spell_card(id).expect("spell id must resolve");
            let idx = match def.color {
                CardColor::Red => 0,
                CardColor::Blue => 1,
                CardColor::Green => 2,
                CardColor::White => 3,
                other => panic!("unexpected spell color {other:?} for {id}"),
            };
            let expected_mana = match def.color {
                CardColor::Red => BasicManaColor::Red,
                CardColor::Blue => BasicManaColor::Blue,
                CardColor::Green => BasicManaColor::Green,
                CardColor::White => BasicManaColor::White,
                _ => unreachable!(),
            };
            assert_eq!(
                def.powered_by,
                PoweredBy::Single(expected_mana),
                "spell {id} powered_by must match its color"
            );
            counts[idx] += 1;
        }
        assert_eq!(counts, [6, 6, 6, 6], "each color must have exactly 6 spells");
    }

    #[test]
    fn ue_dual_color_cards_have_distinct_either_colors_and_helper_contract() {
        let expected = [
            (CARD_POWER_OF_CRYSTALS, BasicManaColor::Green, BasicManaColor::Blue),
            (CARD_EXPLOSIVE_BOLT, BasicManaColor::White, BasicManaColor::Red),
            (CARD_RUSH_OF_ADRENALINE, BasicManaColor::Red, BasicManaColor::Green),
            (CARD_CHILLING_STARE, BasicManaColor::Blue, BasicManaColor::White),
        ];
        for (id, c1, c2) in expected {
            let def = get_card(id).expect("UE card must resolve");
            assert_eq!(def.powered_by, PoweredBy::Either(c1, c2), "{id}");
            assert_eq!(def.powered_by.primary_color(), None, "{id}");
            assert!(def.powered_by.matches_color(c1), "{id} matches {c1:?}");
            assert!(def.powered_by.matches_color(c2), "{id} matches {c2:?}");
            let allowed: Vec<_> = def.powered_by.allowed_colors().collect();
            assert_eq!(allowed, vec![c1, c2], "{id} allowed_colors");
            for color in mk_types::enums::ALL_BASIC_MANA_COLORS {
                assert_eq!(
                    def.powered_by.matches_color(color),
                    color == c1 || color == c2,
                    "{id} matches_color({color:?})"
                );
            }
        }
        for id in all_card_ids() {
            let def = get_card(id).expect("card must resolve");
            if let PoweredBy::Either(c1, c2) = def.powered_by {
                assert_ne!(c1, c2, "{id} must have two distinct colors");
            }
        }
    }
}
