//! All enum types for Mage Knight.
//!
//! Each enum uses `#[serde(rename_all = "snake_case")]` to match the
//! TypeScript string constants exactly.

use serde::{Deserialize, Serialize};

// =============================================================================
// Mana Colors
// =============================================================================

/// Basic mana colors (can be crystals).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum BasicManaColor {
    Red,
    Blue,
    Green,
    White,
}

/// Special mana colors (gold/black — cannot be crystals).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialManaColor {
    Gold,
    Black,
}

/// All mana colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ManaColor {
    Red,
    Blue,
    Green,
    White,
    Gold,
    Black,
}

impl ManaColor {
    pub fn is_basic(self) -> bool {
        matches!(self, Self::Red | Self::Blue | Self::Green | Self::White)
    }

    pub fn to_basic(self) -> Option<BasicManaColor> {
        match self {
            Self::Red => Some(BasicManaColor::Red),
            Self::Blue => Some(BasicManaColor::Blue),
            Self::Green => Some(BasicManaColor::Green),
            Self::White => Some(BasicManaColor::White),
            _ => None,
        }
    }

    /// Roll a single 6-sided mana die uniformly across [`ALL_MANA_COLORS`].
    pub fn roll(rng: &mut crate::rng::RngState) -> Self {
        let index = (rng.next_f64() * ALL_MANA_COLORS.len() as f64) as usize;
        ALL_MANA_COLORS[index]
    }
}

impl From<BasicManaColor> for ManaColor {
    fn from(c: BasicManaColor) -> Self {
        match c {
            BasicManaColor::Red => Self::Red,
            BasicManaColor::Blue => Self::Blue,
            BasicManaColor::Green => Self::Green,
            BasicManaColor::White => Self::White,
        }
    }
}

impl From<SpecialManaColor> for ManaColor {
    fn from(c: SpecialManaColor) -> Self {
        match c {
            SpecialManaColor::Gold => Self::Gold,
            SpecialManaColor::Black => Self::Black,
        }
    }
}

/// All basic mana colors as a const array.
pub const ALL_BASIC_MANA_COLORS: [BasicManaColor; 4] = [
    BasicManaColor::Red,
    BasicManaColor::Blue,
    BasicManaColor::Green,
    BasicManaColor::White,
];

/// All mana colors as a const array.
pub const ALL_MANA_COLORS: [ManaColor; 6] = [
    ManaColor::Red,
    ManaColor::Blue,
    ManaColor::Green,
    ManaColor::White,
    ManaColor::Gold,
    ManaColor::Black,
];

// =============================================================================
// Elements
// =============================================================================

/// Attack/block element types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Physical,
    Fire,
    Ice,
    ColdFire,
}

impl Element {
    /// Canonical human-readable label for event and choice descriptions.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Fire => "Fire",
            Self::Ice => "Ice",
            Self::ColdFire => "ColdFire",
        }
    }
}

// =============================================================================
// Terrain
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Terrain {
    Plains,
    Hills,
    Forest,
    Wasteland,
    Desert,
    Swamp,
    Lake,
    Mountain,
    Ocean,
}

pub const ALL_TERRAINS: [Terrain; 9] = [
    Terrain::Plains,
    Terrain::Hills,
    Terrain::Forest,
    Terrain::Wasteland,
    Terrain::Desert,
    Terrain::Swamp,
    Terrain::Lake,
    Terrain::Mountain,
    Terrain::Ocean,
];

impl Terrain {
    /// Canonical `snake_case` wire/vocabulary identifier matching `serde` serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plains => "plains",
            Self::Hills => "hills",
            Self::Forest => "forest",
            Self::Wasteland => "wasteland",
            Self::Desert => "desert",
            Self::Swamp => "swamp",
            Self::Lake => "lake",
            Self::Mountain => "mountain",
            Self::Ocean => "ocean",
        }
    }

    /// Base movement cost during the day. `None` means impassable.
    pub fn day_cost(self) -> Option<u8> {
        match self {
            Self::Plains => Some(2),
            Self::Hills => Some(3),
            Self::Forest => Some(3),
            Self::Wasteland => Some(4),
            Self::Desert => Some(5),
            Self::Swamp => Some(5),
            Self::Lake | Self::Mountain | Self::Ocean => None,
        }
    }

    /// Base movement cost at night. `None` means impassable.
    pub fn night_cost(self) -> Option<u8> {
        match self {
            Self::Plains => Some(2),
            Self::Hills => Some(3),
            Self::Forest => Some(5),
            Self::Wasteland => Some(4),
            Self::Desert => Some(3),
            Self::Swamp => Some(5),
            Self::Lake | Self::Mountain | Self::Ocean => None,
        }
    }

    /// Display label for this terrain type.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Plains => "Plains",
            Self::Hills => "Hills",
            Self::Forest => "Forest",
            Self::Wasteland => "Wasteland",
            Self::Desert => "Desert",
            Self::Swamp => "Swamp",
            Self::Lake => "Lake",
            Self::Mountain => "Mountain",
            Self::Ocean => "Ocean",
        }
    }
}

// =============================================================================
// Game Phase
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum GamePhase {
    Setup,
    Round,
    End,
}

// =============================================================================
// Time of Day
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TimeOfDay {
    Day,
    Night,
}

/// Maximum number of entries allowed in a custom repeating Day/Night pattern.
pub const MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN: usize = 16;

fn default_true() -> bool {
    true
}

/// Controls which `TimeOfDay` applies to each round of a scenario.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum DayNightSequence {
    #[default]
    Standard,
    AllDay,
    AllNight,
    NightArrival {
        #[serde(default = "default_true", rename = "rerollInitialMana")]
        reroll_initial_mana: bool,
    },
    DarknessIsComing,
    Custom {
        pattern: Vec<TimeOfDay>,
    },
}

impl DayNightSequence {
    /// Returns `true` for the default alternating Day/Night sequence.
    pub fn is_standard(&self) -> bool {
        matches!(self, Self::Standard)
    }

    /// Returns `Some(self.clone())` when non-standard, or `None` for `Standard`.
    pub fn as_non_standard(&self) -> Option<Self> {
        (!self.is_standard()).then(|| self.clone())
    }

    /// Returns `true` when Round 1 setup must reroll Gold and Black Source dice
    /// until all starting dice show basic colors (Night Arrival variant rule).
    pub fn rerolls_initial_special_mana(&self) -> bool {
        matches!(
            self,
            Self::NightArrival {
                reroll_initial_mana: true
            }
        )
    }

    /// Reject empty custom patterns or patterns longer than `MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN`.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Standard
            | Self::AllDay
            | Self::AllNight
            | Self::NightArrival { .. }
            | Self::DarknessIsComing => Ok(()),
            Self::Custom { pattern } => {
                if pattern.is_empty() {
                    Err("Custom Day/Night sequence pattern must not be empty.".to_string())
                } else if pattern.len() > MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN {
                    Err(format!(
                        "Custom Day/Night sequence pattern exceeds maximum length of {MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN}."
                    ))
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Resolve the `TimeOfDay` for a 1-based round number.
    pub fn time_of_day_for_round(&self, round: u32) -> TimeOfDay {
        match self {
            Self::Standard => {
                if round % 2 == 1 {
                    TimeOfDay::Day
                } else {
                    TimeOfDay::Night
                }
            }
            Self::AllDay => TimeOfDay::Day,
            Self::AllNight => TimeOfDay::Night,
            Self::NightArrival { .. } => {
                if round % 2 == 1 {
                    TimeOfDay::Night
                } else {
                    TimeOfDay::Day
                }
            }
            Self::DarknessIsComing => TimeOfDay::Day,
            Self::Custom { pattern } => {
                if pattern.is_empty() {
                    TimeOfDay::Day
                } else {
                    pattern[(round.saturating_sub(1) as usize) % pattern.len()]
                }
            }
        }
    }
}

// =============================================================================
// Round Phase
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RoundPhase {
    TacticsSelection,
    TacticRemoval,
    PlayerTurns,
}

// =============================================================================
// Combat Phase
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CombatPhase {
    RangedSiege,
    Block,
    AssignDamage,
    Attack,
}

// =============================================================================
// Combat Type (attack method)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CombatType {
    Melee,
    Ranged,
    Siege,
}

// =============================================================================
// Maze / Labyrinth Path
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MazePath {
    Short,
    Medium,
    Long,
}

impl MazePath {
    pub const ALL: [Self; 3] = [Self::Short, Self::Medium, Self::Long];

    pub const fn move_cost(self) -> u32 {
        match self {
            Self::Short => 2,
            Self::Medium => 4,
            Self::Long => 6,
        }
    }
}

// =============================================================================
// Combat Context
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatContext {
    Standard,
    BurnMonastery,
    CooperativeAssault,
    AncientRuins,
    #[serde(alias = "other_player_keep")]
    OtherPlayerFortifiedSite,
    Volkare,
    MazeOrLabyrinth,
    Pursuit,
    LiberateLocation,
    /// Druid Nights Incantation combat (2x Fame, tokens return to discard, crystal rolls at turn end).
    Incantation,
    DestroyedCity,
    /// Hunting Stragglers pursuit combat at or adjacent to a conquered Volkare's Camp.
    VolkarePursuit,
    /// Slowing Down the Leader: Ghostly Attacks catch-up variant combat (`#505`).
    GhostlyAttack,
}

/// Target enemy token selection for Hunting Stragglers at a conquered Volkare's Camp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PursuitTarget {
    Green,
    Red,
    Both,
}

// =============================================================================
// Card Color
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardColor {
    Red,
    Blue,
    Green,
    White,
    Wound,
    Colorless,
}

impl CardColor {
    /// Convert to BasicManaColor if not Wound or Colorless.
    pub fn to_basic_mana_color(self) -> Option<BasicManaColor> {
        match self {
            Self::Red => Some(BasicManaColor::Red),
            Self::Blue => Some(BasicManaColor::Blue),
            Self::Green => Some(BasicManaColor::Green),
            Self::White => Some(BasicManaColor::White),
            Self::Wound | Self::Colorless => None,
        }
    }
}

/// Basic card colors (excludes Wound).
pub type BasicCardColor = BasicManaColor; // Same variants, same serialization

// =============================================================================
// Deed Card Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeedCardType {
    BasicAction,
    AdvancedAction,
    Spell,
    Artifact,
    Wound,
}

// =============================================================================
// Hero
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Hero {
    Arythea,
    Tovak,
    Goldyx,
    Norowas,
    Wolfhawk,
    Krang,
    Braevalar,
}

// =============================================================================
// Faction (Shades of Tezla)
// =============================================================================

/// Shades of Tezla enemy factions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Faction {
    Elementalist,
    DarkCrusaders,
}

/// All Shades of Tezla factions in canonical order.
pub const ALL_FACTIONS: [Faction; 2] = [Faction::Elementalist, Faction::DarkCrusaders];

impl Faction {
    /// Map a rolled mana die color to a Shades of Tezla faction per the rulebook:
    /// Gold, Green, White -> Elementalist; Black, Red, Blue -> DarkCrusaders.
    pub const fn from_mana_die(color: ManaColor) -> Self {
        match color {
            ManaColor::Gold | ManaColor::Green | ManaColor::White => Self::Elementalist,
            ManaColor::Black | ManaColor::Red | ManaColor::Blue => Self::DarkCrusaders,
        }
    }
}

// =============================================================================
// Enemy Color
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum EnemyColor {
    Green,
    Red,
    Brown,
    Violet,
    Gray,
    White,
}

pub const ALL_ENEMY_COLORS: [EnemyColor; 6] = [
    EnemyColor::Green,
    EnemyColor::Red,
    EnemyColor::Brown,
    EnemyColor::Violet,
    EnemyColor::Gray,
    EnemyColor::White,
];

// =============================================================================
// Enemy Ability Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum EnemyAbilityType {
    Fortified,
    Unfortified,
    Swift,
    Brutal,
    Poison,
    Paralyze,
    Summon,
    SummonGreen,
    Cumbersome,
    Vampiric,
    ColdFireAttack,
    IceAttack,
    FireAttack,
    Elusive,
    ArcaneImmunity,
    Assassination,
    Defend,
    Ambush,
    Pursuit,
}

/// Resistance element (subset of Element — no ColdFire).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ResistanceElement {
    Physical,
    Fire,
    Ice,
}

/// Enemy ability (discriminated union).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EnemyAbility {
    Fortified,
    Unfortified,
    Swift,
    Brutal,
    Poison,
    Paralyze,
    Summon { pool: EnemyColor },
    SummonGreen { pool: EnemyColor },
    Cumbersome,
    Vampiric,
    Elusive,
    ArcaneImmunity,
    Assassination,
    Defend,
    Pursuit,
    Resistance { element: ResistanceElement },
}

// =============================================================================
// Site Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SiteType {
    Village,
    Monastery,
    MagicalGlade,
    Keep,
    MageTower,
    AncientRuins,
    Dungeon,
    Tomb,
    MonsterDen,
    SpawningGrounds,
    Mine,
    DeepMine,
    Portal,
    City,
    Maze,
    Labyrinth,
    RefugeeCamp,
    VolkaresCamp,
    HiddenValley,
    Necropolis,
    Graveyard,
}

// =============================================================================
// Overlay Tile Type (Shades of Tezla)
// =============================================================================

/// Single-hex location overlay tiles placed on top of revealed map hexes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum OverlayTileType {
    HiddenValley,
    Necropolis,
    Graveyard,
}

pub const ALL_SITE_TYPES: [SiteType; 21] = [
    SiteType::Village,
    SiteType::Monastery,
    SiteType::MagicalGlade,
    SiteType::Keep,
    SiteType::MageTower,
    SiteType::AncientRuins,
    SiteType::Dungeon,
    SiteType::Tomb,
    SiteType::MonsterDen,
    SiteType::SpawningGrounds,
    SiteType::Mine,
    SiteType::DeepMine,
    SiteType::Portal,
    SiteType::City,
    SiteType::Maze,
    SiteType::Labyrinth,
    SiteType::RefugeeCamp,
    SiteType::VolkaresCamp,
    SiteType::HiddenValley,
    SiteType::Necropolis,
    SiteType::Graveyard,
];

impl SiteType {
    /// Canonical `snake_case` wire/vocabulary identifier matching `serde` serialization.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Village => "village",
            Self::Monastery => "monastery",
            Self::MagicalGlade => "magical_glade",
            Self::Keep => "keep",
            Self::MageTower => "mage_tower",
            Self::AncientRuins => "ancient_ruins",
            Self::Dungeon => "dungeon",
            Self::Tomb => "tomb",
            Self::MonsterDen => "monster_den",
            Self::SpawningGrounds => "spawning_grounds",
            Self::Mine => "mine",
            Self::DeepMine => "deep_mine",
            Self::Portal => "portal",
            Self::City => "city",
            Self::Maze => "maze",
            Self::Labyrinth => "labyrinth",
            Self::RefugeeCamp => "refugee_camp",
            Self::VolkaresCamp => "volkares_camp",
            Self::HiddenValley => "hidden_valley",
            Self::Necropolis => "necropolis",
            Self::Graveyard => "graveyard",
        }
    }
}

// =============================================================================
// City Color / Mine Color
// =============================================================================

/// City colors (for city sites).
pub type CityColor = BasicManaColor;

/// Mine colors (crystal colors produced by mines).
pub type MineColor = BasicManaColor;

// =============================================================================
// Tile Identifiers
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub enum TileId {
    // Starting tiles
    #[serde(rename = "starting_a")]
    StartingA,
    #[serde(rename = "starting_b")]
    StartingB,
    // Countryside (green back) — Base game
    #[serde(rename = "countryside_1")]
    Countryside1,
    #[serde(rename = "countryside_2")]
    Countryside2,
    #[serde(rename = "countryside_3")]
    Countryside3,
    #[serde(rename = "countryside_4")]
    Countryside4,
    #[serde(rename = "countryside_5")]
    Countryside5,
    #[serde(rename = "countryside_6")]
    Countryside6,
    #[serde(rename = "countryside_7")]
    Countryside7,
    #[serde(rename = "countryside_8")]
    Countryside8,
    #[serde(rename = "countryside_9")]
    Countryside9,
    #[serde(rename = "countryside_10")]
    Countryside10,
    #[serde(rename = "countryside_11")]
    Countryside11,
    // Countryside — Lost Legion
    #[serde(rename = "countryside_12")]
    Countryside12,
    #[serde(rename = "countryside_13")]
    Countryside13,
    #[serde(rename = "countryside_14")]
    Countryside14,
    // Core (brown back) — Non-city
    #[serde(rename = "core_1")]
    Core1,
    #[serde(rename = "core_2")]
    Core2,
    #[serde(rename = "core_3")]
    Core3,
    #[serde(rename = "core_4")]
    Core4,
    // Core — City tiles
    #[serde(rename = "core_5_green_city")]
    Core5GreenCity,
    #[serde(rename = "core_6_blue_city")]
    Core6BlueCity,
    #[serde(rename = "core_7_white_city")]
    Core7WhiteCity,
    #[serde(rename = "core_8_red_city")]
    Core8RedCity,
    // Core — Lost Legion
    #[serde(rename = "core_9")]
    Core9,
    #[serde(rename = "core_10")]
    Core10,
    #[serde(rename = "core_volkare")]
    CoreVolkare,
}

// =============================================================================
// Rampaging Enemy Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RampagingEnemyType {
    OrcMarauder,
    Draconum,
}

// =============================================================================
// Unit State (activation)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UnitState {
    Ready,
    Spent,
}

// =============================================================================
// Rest Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestType {
    Standard,
    SlowRecovery,
}

// =============================================================================
// Sideways Play Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SidewaysAs {
    Move,
    Influence,
    Attack,
    Block,
}

// =============================================================================
// Attack Type / Attack Element (for incremental combat assignment)
// =============================================================================

/// Attack type for incremental assignment (same values as CombatType).
pub type AttackType = CombatType;

/// Attack element for incremental assignment.
/// Note: uses `coldFire` (camelCase) to match TS serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttackElement {
    #[serde(rename = "physical")]
    Physical,
    #[serde(rename = "fire")]
    Fire,
    #[serde(rename = "ice")]
    Ice,
    #[serde(rename = "coldFire")]
    ColdFire,
}

impl From<AttackElement> for Element {
    fn from(ae: AttackElement) -> Self {
        match ae {
            AttackElement::Physical => Element::Physical,
            AttackElement::Fire => Element::Fire,
            AttackElement::Ice => Element::Ice,
            AttackElement::ColdFire => Element::ColdFire,
        }
    }
}

impl From<Element> for AttackElement {
    fn from(e: Element) -> Self {
        match e {
            Element::Physical => AttackElement::Physical,
            Element::Fire => AttackElement::Fire,
            Element::Ice => AttackElement::Ice,
            Element::ColdFire => AttackElement::ColdFire,
        }
    }
}

// =============================================================================
// Move-to-Attack Conversion Type
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveToAttackConversionType {
    Melee,
    Ranged,
}

// =============================================================================
// Glade Wound Choice
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum GladeWoundChoice {
    Hand,
    Discard,
    Skip,
}

// =============================================================================
// Faction Token Discard Bonus
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FactionTokenDiscardBonus {
    Fame,
    Influence,
}

// =============================================================================
// Cooperative Response
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CooperativeResponse {
    Accept,
    Decline,
}

// =============================================================================
// Mana Source Type (for ManaSourceInfo)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ManaSourceType {
    Die,
    Token,
    Crystal,
}

// =============================================================================
// Recruitment Source
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecruitmentSource {
    Normal,
    Artifact,
    Spell,
}

// =============================================================================
// Recruit Site
// =============================================================================

/// Sites where units can be recruited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecruitSite {
    Village,
    Keep,
    MageTower,
    Monastery,
    City,
    Camp,
    MagicalGlade,
}

// =============================================================================
// Dummy Tactic Order (solo mode)
// =============================================================================

/// When the dummy selects its tactic relative to human players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DummyTacticOrder {
    AfterHumans,
    BeforeHumans,
    None,
}

// =============================================================================
// Map Shape
// =============================================================================

/// Map shape for scenario layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MapShape {
    Wedge,
    Open,
    Open3,
    Open4,
    Open5,
    Predefined,
}

/// Which tile deck supplies a slot in a `MapShape::Predefined` layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredefinedTileTier {
    Countryside,
    Core,
}

// =============================================================================
// Scenario End Trigger
// =============================================================================

/// Independent combat difficulty level for Volkare's Return (#506) and Blitz (#507).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareCombatLevel {
    Daring,
    #[default]
    Heroic,
    Legendary,
}

/// Independent race difficulty level for Volkare's Return (#506) and Blitz (#507).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareRaceLevel {
    #[default]
    Fair,
    Tight,
    Thrilling,
}

/// What triggers the end of the scenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioEndTrigger {
    CityRevealed,
    CityConquered,
    RoundLimit,
    TilesRevealedAndMinesLiberated,
    /// Druid Nights: ends after every player takes one extra turn once all complete the final
    /// Night's Incantation, or at the end of the final round.
    DruidNights,
    PortalReturn,
    AllDungeonsConqueredAndMapRevealed,
    /// Volkare's Return (#506) / Blitz (#507): ends when Volkare's army is destroyed.
    VolkareDefeated,
    FactionLeadersDefeated,
    GraveyardsSealedAndLeaderDefeated,
}

/// Scenario-specific faction tile placement and reveal rules (Shades of Tezla).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactionTileRules {
    #[default]
    None,
    LifeAndDeath,
    RealmOfTheDead,
    HiddenValley,
}

impl FactionTileRules {
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

// =============================================================================
// Tactic Removal Mode
// =============================================================================

/// How tactics are removed between rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TacticRemovalMode {
    None,
    AllUsed,
    VoteOne,
    RemoveOne,
    RemoveTwo,
}

// =============================================================================
// Rampage! Side-Quest Variant
// =============================================================================

/// Optional Rampage! / More Rampage! side-quest variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RampageVariant {
    #[default]
    None,
    Rampage,
    MoreRampage,
}

impl RampageVariant {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

// =============================================================================
// Discard for Bonus Filter
// =============================================================================

/// Filter for which cards can be discarded in a discard-for-bonus effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscardForBonusFilter {
    WoundOnly,
    AnyMaxOneWound,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enemy_ability_ambush_serde_round_trip() {
        let json = serde_json::to_string(&EnemyAbilityType::Ambush).unwrap();
        assert_eq!(json, "\"ambush\"");
        let parsed: EnemyAbilityType = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, EnemyAbilityType::Ambush);
    }

    #[test]
    fn day_night_sequence_time_of_day_for_round() {
        assert_eq!(
            (1..=4)
                .map(|r| DayNightSequence::Standard.time_of_day_for_round(r))
                .collect::<Vec<_>>(),
            vec![
                TimeOfDay::Day,
                TimeOfDay::Night,
                TimeOfDay::Day,
                TimeOfDay::Night,
            ]
        );
        assert_eq!(
            (1..=4)
                .map(|r| DayNightSequence::AllDay.time_of_day_for_round(r))
                .collect::<Vec<_>>(),
            vec![TimeOfDay::Day; 4]
        );
        assert_eq!(
            (1..=4)
                .map(|r| DayNightSequence::AllNight.time_of_day_for_round(r))
                .collect::<Vec<_>>(),
            vec![TimeOfDay::Night; 4]
        );
        for reroll_initial_mana in [true, false] {
            assert_eq!(
                (1..=4)
                    .map(|r| DayNightSequence::NightArrival {
                        reroll_initial_mana,
                    }
                    .time_of_day_for_round(r))
                    .collect::<Vec<_>>(),
                vec![
                    TimeOfDay::Night,
                    TimeOfDay::Day,
                    TimeOfDay::Night,
                    TimeOfDay::Day,
                ]
            );
        }
        assert_eq!(
            (1..=4)
                .map(|r| DayNightSequence::DarknessIsComing.time_of_day_for_round(r))
                .collect::<Vec<_>>(),
            vec![TimeOfDay::Day; 4]
        );

        let custom = DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day, TimeOfDay::Day, TimeOfDay::Night],
        };
        assert_eq!(
            (1..=6)
                .map(|r| custom.time_of_day_for_round(r))
                .collect::<Vec<_>>(),
            vec![
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
                TimeOfDay::Day,
                TimeOfDay::Day,
                TimeOfDay::Night,
            ]
        );

        // Unvalidated empty pattern falls back safely to Day.
        let empty = DayNightSequence::Custom { pattern: vec![] };
        assert_eq!(empty.time_of_day_for_round(1), TimeOfDay::Day);
    }

    #[test]
    fn day_night_sequence_validation_and_serde() {
        assert!(DayNightSequence::Standard.validate().is_ok());
        assert_eq!(DayNightSequence::Standard.as_non_standard(), None);
        assert!(DayNightSequence::AllDay.validate().is_ok());
        assert_eq!(
            DayNightSequence::AllNight.as_non_standard(),
            Some(DayNightSequence::AllNight)
        );
        assert!(DayNightSequence::AllNight.validate().is_ok());
        assert!(DayNightSequence::NightArrival {
            reroll_initial_mana: true,
        }
        .validate()
        .is_ok());
        assert!(DayNightSequence::NightArrival {
            reroll_initial_mana: false,
        }
        .validate()
        .is_ok());
        assert_eq!(
            DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            }
            .as_non_standard(),
            Some(DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            })
        );
        assert!(DayNightSequence::NightArrival {
            reroll_initial_mana: true,
        }
        .rerolls_initial_special_mana());
        assert!(!DayNightSequence::NightArrival {
            reroll_initial_mana: false,
        }
        .rerolls_initial_special_mana());
        assert!(!DayNightSequence::Standard.rerolls_initial_special_mana());
        assert!(!DayNightSequence::AllDay.rerolls_initial_special_mana());
        assert!(!DayNightSequence::AllNight.rerolls_initial_special_mana());
        assert!(DayNightSequence::DarknessIsComing.validate().is_ok());
        assert_eq!(
            DayNightSequence::DarknessIsComing.as_non_standard(),
            Some(DayNightSequence::DarknessIsComing)
        );
        assert!(!DayNightSequence::DarknessIsComing.rerolls_initial_special_mana());
        assert!(!DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Night],
        }
        .rerolls_initial_special_mana());
        assert!(DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Night],
        }
        .validate()
        .is_ok());
        assert!(DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day; MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN],
        }
        .validate()
        .is_ok());

        assert!(DayNightSequence::Custom { pattern: vec![] }
            .validate()
            .is_err());
        let overlong_err = DayNightSequence::Custom {
            pattern: vec![TimeOfDay::Day; MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN + 1],
        }
        .validate()
        .unwrap_err();
        assert!(overlong_err.contains(&MAX_CUSTOM_DAY_NIGHT_PATTERN_LEN.to_string()));

        for (seq, expected_json) in [
            (DayNightSequence::Standard, r#"{"mode":"standard"}"#),
            (DayNightSequence::AllDay, r#"{"mode":"all_day"}"#),
            (DayNightSequence::AllNight, r#"{"mode":"all_night"}"#),
            (
                DayNightSequence::NightArrival {
                    reroll_initial_mana: true,
                },
                r#"{"mode":"night_arrival","rerollInitialMana":true}"#,
            ),
            (
                DayNightSequence::NightArrival {
                    reroll_initial_mana: false,
                },
                r#"{"mode":"night_arrival","rerollInitialMana":false}"#,
            ),
            (
                DayNightSequence::DarknessIsComing,
                r#"{"mode":"darkness_is_coming"}"#,
            ),
            (
                DayNightSequence::Custom {
                    pattern: vec![TimeOfDay::Day, TimeOfDay::Night],
                },
                r#"{"mode":"custom","pattern":["day","night"]}"#,
            ),
        ] {
            let encoded = serde_json::to_string(&seq).unwrap();
            assert_eq!(encoded, expected_json);
            let decoded: DayNightSequence = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, seq);
        }

        // Omitting rerollInitialMana defaults to true.
        let defaulted: DayNightSequence =
            serde_json::from_str(r#"{"mode":"night_arrival"}"#).unwrap();
        assert_eq!(
            defaulted,
            DayNightSequence::NightArrival {
                reroll_initial_mana: true,
            }
        );
    }

    #[test]
    fn faction_from_mana_die_maps_all_six_colors() {
        assert_eq!(Faction::from_mana_die(ManaColor::Gold), Faction::Elementalist);
        assert_eq!(Faction::from_mana_die(ManaColor::Green), Faction::Elementalist);
        assert_eq!(Faction::from_mana_die(ManaColor::White), Faction::Elementalist);
        assert_eq!(Faction::from_mana_die(ManaColor::Black), Faction::DarkCrusaders);
        assert_eq!(Faction::from_mana_die(ManaColor::Red), Faction::DarkCrusaders);
        assert_eq!(Faction::from_mana_die(ManaColor::Blue), Faction::DarkCrusaders);
    }

    #[test]
    fn mana_color_roll_covers_all_colors_and_is_deterministic() {
        let mut rng_a = crate::rng::RngState::new(123);
        let mut rng_b = crate::rng::RngState::new(123);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let a = ManaColor::roll(&mut rng_a);
            let b = ManaColor::roll(&mut rng_b);
            assert_eq!(a, b);
            seen.insert(a);
        }
        assert_eq!(seen.len(), ALL_MANA_COLORS.len());
    }

    #[test]
    fn all_terrains_unique_and_match_serde() {
        let mut seen = std::collections::BTreeSet::new();
        for terrain in ALL_TERRAINS {
            let serialized = serde_json::to_string(&terrain).unwrap();
            assert_eq!(serialized, format!("\"{}\"", terrain.as_str()));
            assert!(
                seen.insert(terrain.as_str()),
                "duplicate terrain in ALL_TERRAINS: {}",
                terrain.as_str()
            );
        }
        assert_eq!(seen.len(), ALL_TERRAINS.len());
    }

    #[test]
    fn all_site_types_unique_and_match_serde() {
        let mut seen = std::collections::BTreeSet::new();
        for site_type in ALL_SITE_TYPES {
            let serialized = serde_json::to_string(&site_type).unwrap();
            assert_eq!(serialized, format!("\"{}\"", site_type.as_str()));
            assert!(
                seen.insert(site_type.as_str()),
                "duplicate site type in ALL_SITE_TYPES: {}",
                site_type.as_str()
            );
        }
        assert_eq!(seen.len(), ALL_SITE_TYPES.len());
    }

    #[test]
    fn all_enemy_colors_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for color in ALL_ENEMY_COLORS {
            let serialized = serde_json::to_string(&color).unwrap();
            assert!(
                seen.insert(serialized.clone()),
                "duplicate enemy color in ALL_ENEMY_COLORS: {serialized}"
            );
        }
        assert_eq!(seen.len(), ALL_ENEMY_COLORS.len());
    }
}

/// Controls inclusion of Volkare's Camp in the tile deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum VolkareCampTileMode {
    #[default]
    Excluded,
    RequiredInCoreDeck,
    CityReplacementGuaranteed,
    CityReplacementFinalChallenge,
    CityReplacementRandom,
}

impl VolkareCampTileMode {
    pub fn is_excluded(&self) -> bool {
        *self == Self::Excluded
    }

    pub const fn is_city_replacement(self) -> bool {
        matches!(
            self,
            Self::CityReplacementGuaranteed
                | Self::CityReplacementFinalChallenge
                | Self::CityReplacementRandom
        )
    }
}

// =============================================================================
// PvP Combat Enums (#452, #453)
// =============================================================================

/// Top-level phase of Player vs. Player combat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PvpCombatPhase {
    DefenderAttendance,
    RangedSiege,
    Melee,
}

/// Alternating turn sub-phase inside PvP Ranged/Siege and Melee phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PvpSubPhase {
    Attack,
    Block,
    AssignDamage,
}

/// Defender's chosen level of attendance in PvP combat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PvpDefenderAttendance {
    Full,
    Partial,
}

/// Blocker zone from which an Artifact can be stolen during PvP Melee `AssignDamage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PvpArtifactLocation {
    Discard,
    PlayArea,
    WoundedUnit,
}

/// How a PvP combat ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PvpCombatOutcome {
    VictoryByRetreat,
    Draw,
}

/// Team assignment for 4-player 2v2 Team Game mode (`#445`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Team {
    TeamA,
    TeamB,
}

/// Magical Seals competitive catch-up variant (Lost Legion, `#503`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MagicalSealsVariant {
    Mild,
    Heavy,
}

/// Slowing Down the Leader: Envy and Pity variant (Lost Legion, `#504`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum EnvyAndPityVariant {
    Normal,
    Intense,
}

impl Team {
    /// Return the opposing team.
    pub const fn opponent(self) -> Self {
        match self {
            Self::TeamA => Self::TeamB,
            Self::TeamB => Self::TeamA,
        }
    }
}

/// Reasons PvP combat initiation or entering an owner-occupied Keep/Tower is disallowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PvpBlockReason {
    PvpDisabledByScenario,
    AlliedTarget,
    EndOfRoundAnnounced,
    EndGameTriggered,
    ForbiddenSiteType(SiteType),
    DefenderTokenFlipped,
    NotOnSameHex,
    SelfTarget,
    AggressorAlreadyActed,
    CombatAlreadyActive,
    MissingPosition,
    TargetEliminated,
}

impl std::fmt::Display for PvpBlockReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PvpDisabledByScenario => write!(f, "PvP is disabled in this scenario"),
            Self::AlliedTarget => write!(f, "Cannot initiate PvP against an allied teammate"),
            Self::EndOfRoundAnnounced => write!(f, "End of Round has already been announced"),
            Self::EndGameTriggered => write!(f, "End game condition has been triggered"),
            Self::ForbiddenSiteType(site_type) => {
                write!(f, "PvP is not allowed at {site_type:?}")
            }
            Self::DefenderTokenFlipped => {
                write!(f, "Defender's Round Order token is flipped face-down")
            }
            Self::NotOnSameHex => write!(f, "Players are not on the same hex"),
            Self::SelfTarget => write!(f, "Cannot initiate PvP against yourself"),
            Self::AggressorAlreadyActed => {
                write!(f, "Aggressor cannot initiate PvP in the current state")
            }
            Self::CombatAlreadyActive => write!(f, "Another combat or assault is already active"),
            Self::MissingPosition => write!(f, "Player position is missing"),
            Self::TargetEliminated => write!(f, "Target player is eliminated"),
        }
    }
}

/// Where a hand card goes when consumed by an effect (discard pile vs. permanently removed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandCardDestination {
    #[default]
    Discard,
    Removed,
}
