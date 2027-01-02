//! Pending state types — consolidated from 20+ separate Option fields in TS.
//!
//! Design: `ActivePending` is the single blocking resolution the player must address.
//! `DeferredPending` entries accumulate and get promoted when conditions are met.
//! `PendingQueue` owns both.

use arrayvec::ArrayVec;
use serde::{Deserialize, Serialize};

use crate::effect::{CardEndTurnEffect, CardEffect};
use crate::enums::*;
use crate::hex::HexCoord;
use crate::ids::*;
use crate::legal_action::ManaSourceInfo;
use crate::state::ElementalValues;

// =============================================================================
// Max capacities (derived from replay data + safety margin)
// =============================================================================

/// Max units a player can control.
pub const MAX_UNITS: usize = 8;
/// Max deferred entries at once.
pub const MAX_DEFERRED: usize = 8;
/// Maximum Artifact selection, including the extra card returned to the deck.
pub const MAX_ARTIFACT_CHOICES: usize = 4;
/// Max cards in a selection set.
pub const MAX_CARD_SELECTION: usize = 16;
/// Max level-up entries pending at once.
pub const MAX_PENDING_LEVEL_UPS: usize = 5;
/// Max deep mine colors.
pub const MAX_DEEP_MINE_COLORS: usize = 4;
/// Max distinct basic-color Source dice eligible for Source Opening settlement.
pub const MAX_SOURCE_OPENING_DIE_OPTIONS: usize = 4;
/// Max drawn skills for level-up reward.
pub const MAX_DRAWN_SKILLS: usize = 2;
/// Max offer cards for book of wisdom / training.
pub const MAX_OFFER_CARDS: usize = 8;
/// Max attack defeat fame trackers.
pub const MAX_ATTACK_DEFEAT_FAME: usize = 4;
/// Max unit maintenance entries.
pub const MAX_UNIT_MAINTENANCE: usize = 8;
/// Max items in a subset selection.
/// NOTE: kept as a named constant for documentation; no longer used as an ArrayVec bound
/// because wound counts can exceed any fixed cap.
pub const MAX_SUBSET_ITEMS: usize = 8;

// =============================================================================
// Sub-types used by pending variants
// =============================================================================

/// A specific mana source the player can choose to spend for Regenerate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegenerateManaSource {
    /// A mana token the player owns.
    Token(ManaColor),
    /// A crystal (basic colors only).
    Crystal(BasicManaColor),
    /// A source die from the shared pool.
    SourceDie(ManaColor),
}

/// Template describing the effects of a SelectCombatEnemy ability (unit or card).
///
/// All SelectCombatEnemy abilities are expressible as a combination of
/// scalar/bool fields. No dynamic modifier lists needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectEnemyTemplate {
    // Filters — which enemies are eligible targets
    pub exclude_fortified: bool,
    pub exclude_arcane_immune: bool,
    pub exclude_summoners: bool,
    pub exclude_resistance: Option<ResistanceElement>,
    // Effects on target
    pub skip_attack: bool,
    pub armor_change: i32,      // 0 = no change
    pub armor_minimum: u32,
    /// Different armor change when enemy is fortified (tremor powered).
    pub fortified_armor_change: Option<i32>,
    pub attack_change: i32,     // 0 = no change
    pub attack_minimum: u32,
    /// When true and `attack_change != 0`, reduce only a single chosen attack
    /// on multi-attack enemies via `ChoiceResolution::EnemyAttackIndex`.
    #[serde(default)]
    pub single_attack_only: bool,
    pub nullify_fortified: bool,
    pub remove_resistances: bool,
    /// Remove only fire resistance (chill basic).
    pub remove_fire_resistance: bool,
    pub defeat_if_blocked: bool,
    /// Outright defeat the targeted enemy (whirlwind powered).
    pub defeat: bool,
    /// Nullify all attack abilities: Swift, Brutal, Poison, Paralyze,
    /// Vampiric, Assassination, Cumbersome (chilling_stare basic).
    pub nullify_all_attack_abilities: bool,
    // Damage redirect (Taunt) — redirects damage from activating unit
    pub damage_redirect_from_unit: bool,
    // Bundled ranged attack (Sorcerers) — 0 = none
    pub bundled_ranged_attack: u32,
    /// Armor change is per resistance (resistance_break: -1 per resistance).
    pub armor_per_resistance: bool,
}

impl Default for SelectEnemyTemplate {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectEnemyTemplate {
    pub const fn new() -> Self {
        Self {
            exclude_fortified: false,
            exclude_arcane_immune: false,
            exclude_summoners: false,
            exclude_resistance: None,
            skip_attack: false,
            armor_change: 0,
            armor_minimum: 0,
            fortified_armor_change: None,
            attack_change: 0,
            attack_minimum: 0,
            single_attack_only: false,
            nullify_fortified: false,
            remove_resistances: false,
            remove_fire_resistance: false,
            defeat_if_blocked: false,
            defeat: false,
            nullify_all_attack_abilities: false,
            damage_redirect_from_unit: false,
            bundled_ranged_attack: 0,
            armor_per_resistance: false,
        }
    }
}

/// Mana scaling tier for Altem Mages ColdFire ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AltemMagesManaScaling {
    Free,
    Blue,
    Red,
    Both,
}

/// Option for a unit ability choice (MoveOrInfluence, AttackOrBlockWoundSelf, Altem Mages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UnitAbilityChoiceOption {
    GainMove { value: u32 },
    GainInfluence { value: u32 },
    GainAttack { value: u32, element: Element },
    GainBlock { value: u32, element: Element },
    GainManaToken { color: BasicManaColor },
    GainColdFireAttack { value: u32, mana_cost: AltemMagesManaScaling },
    GainColdFireBlock { value: u32, mana_cost: AltemMagesManaScaling },
    TransformAttacksToColdFire,
    AddSiegeToAllAttacks,
    /// Peek at a face-down enemy on the map (Scouts).
    ScoutPeekHex { coord: crate::hex::HexCoord, enemy_index: usize, fame_bonus: u32 },
    /// Peek at the top of an enemy draw pile (Scouts).
    ScoutPeekPile { color: EnemyColor, fame_bonus: u32 },
}

/// An effect waiting to be resolved after a pending choice completes.
/// Mirror of mk-engine's `QueuedEffect` but owned by mk-types for persistence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContinuationEntry {
    pub effect: CardEffect,
    pub source_card_id: Option<CardId>,
}

/// Option for Invocation skill: discard a card to gain a mana token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvocationOption {
    pub card_id: CardId,
    pub is_wound: bool,
    pub mana_color: ManaColor,
}

/// Source type for Polarization conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolarizationSourceType {
    Token,
    Crystal,
    Die,
}

/// Option for Polarization skill: convert one mana to opposite color.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolarizationOption {
    pub source_type: PolarizationSourceType,
    pub source_color: ManaColor,
    pub target_color: ManaColor,
    pub cannot_power_spells: bool,
    #[serde(default)]
    pub is_immediate_spend: bool,
    pub token_index: Option<usize>,
    pub die_id: Option<SourceDieId>,
}

/// Option for Know Your Prey: what to strip from the target enemy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KnowYourPreyApplyOption {
    NullifyAbility { ability: EnemyAbilityType },
    RemoveResistance { element: ResistanceElement },
    ConvertElement {
        from: Element,
        to: Element,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attack_index: Option<usize>,
    },
}

impl std::fmt::Display for KnowYourPreyApplyOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NullifyAbility { ability } => write!(f, "Nullify {ability:?}"),
            Self::RemoveResistance { element } => write!(f, "Remove {element:?} resistance"),
            Self::ConvertElement {
                from,
                to,
                attack_index,
            } => {
                write!(f, "Convert {from:?} → {to:?}")?;
                if let Some(index) = attack_index {
                    write!(f, " (attack {})", index + 1)?;
                }
                Ok(())
            }
        }
    }
}

/// Option for Shapeshift skill: a basic action card eligible for type conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapeshiftCardOption {
    pub hand_index: usize,
    pub card_id: CardId,
}

/// Which action a Peaceful Moment conversion option maps to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PeacefulMomentOption {
    /// Stop converting — keep remaining influence.
    Done,
    /// Remove 1 wound from hand (costs 2 influence = 1 healing point).
    HealWound,
    /// Refresh a spent unit (costs level × 2 influence). Powered only.
    RefreshUnit { unit_index: usize },
    /// Heal a wounded unit (costs level × 2 influence = level healing points).
    HealUnit { unit_index: usize },
}

/// An eligible spell-offer cast option for Magic Talent basic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MagicTalentSpellEntry {
    pub offer_index: usize,
    pub spell_id: CardId,
    pub spell_color: BasicManaColor,
    pub mode: EffectMode,
}

/// Discriminator for multi-attack enemy index selection (`Curse`, `Nature's Vengeance`, `Wolf's Howl`,
/// or single-attack `SelectCombatEnemy` templates such as `Swift Reflexes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnemyAttackIndexTarget {
    Curse,
    NaturesVengeance { is_return: bool },
    WolfsHowl,
    /// Single-attack `SelectCombatEnemy` reduction; `card_id` / `unit_instance_id` live on `PendingChoice`.
    SelectEnemyAttackReduction {
        amount: i32,
        minimum: u32,
        unit_index: Option<u32>,
    },
}

/// A legal destination hex and movement cost for Goldyx's Flight skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlightOption {
    pub coord: HexCoord,
    pub move_cost: u32,
}

/// How a pending choice should be resolved beyond just enqueueing the chosen effect.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ChoiceResolution {
    /// Standard: just enqueue the chosen effect.
    Standard,
    /// Borrowed skill choice (via Circlet of Proficiency): behaves like Standard
    /// without triggering flip side-effects on an owned copy of the skill.
    BorrowedSkill,
    /// Crystallize: consume a matching mana token before gaining the crystal.
    CrystallizeConsume,
    /// Discard or throw away a card before enqueueing the then_effect.
    /// `eligible_indices` are the hand indices eligible for removal.
    DiscardThenContinue {
        eligible_indices: Vec<usize>,
        #[serde(default)]
        destination: HandCardDestination,
    },
    /// ManaDrawPowered step 1: choose which Source die to take (depleted dice included).
    /// One entry per distinguishable die (same color and depletion are interchangeable).
    ManaDrawDieSelect {
        die_ids: Vec<SourceDieId>,
        die_colors: Vec<ManaColor>,
        tokens_per_die: u32,
    },
    /// ManaDrawPowered step 2: mark the die as taken, set it to the chosen color,
    /// then gain `tokens_per_die` tokens of that color.
    ManaDrawTakeDie {
        die_id: SourceDieId,
        tokens_per_die: u32,
    },
    /// CardBoost: move the selected card from hand to play_area.
    /// `eligible_hand_indices` are the hand indices of eligible cards.
    BoostTarget { eligible_hand_indices: Vec<usize> },
    /// ReadyUnit: ready the unit at the selected index.
    /// `eligible_unit_indices` are the player's unit array indices of spent units.
    ReadyUnitTarget { eligible_unit_indices: Vec<usize> },
    /// HealUnit: heal the unit at the selected index.
    /// `eligible_unit_indices` are the player's unit array indices of wounded units.
    HealUnitTarget { eligible_unit_indices: Vec<usize> },
    /// PureMagic: consume a mana token of the color at `token_colors[choice_index]`.
    PureMagicConsume { token_colors: Vec<ManaColor> },
    /// Universal Power: pay one mana of the chosen color (basic, or Black at night for
    /// +3 only), then push modifiers.
    UniversalPowerMana { available_colors: Vec<ManaColor> },
    /// Secret Ways: choosing option 1 consumes 1 Blue mana and applies lake modifiers.
    SecretWaysLake,
    /// Goldyx Flight: select a 1-hex (cost 0) or 2-hex (cost 2) safe destination.
    FlightDestination { options: Vec<FlightOption> },
    /// Regenerate: consume 1 mana from the chosen source, remove wound, conditionally draw.
    RegenerateMana {
        sources: Vec<RegenerateManaSource>,
        bonus_color: BasicManaColor,
    },
    /// Dueling: target enemy for dueling modifier.
    DuelingTarget {
        eligible_enemy_ids: Vec<String>,
    },
    /// Invocation: discard a card to gain a mana token.
    InvocationDiscard {
        options: Vec<InvocationOption>,
    },
    /// Polarization: convert one mana to opposite color.
    PolarizationConvert {
        options: Vec<PolarizationOption>,
    },
    /// Curse step 1: select target enemy.
    CurseTarget {
        eligible_enemy_ids: Vec<String>,
    },
    /// Curse step 2: choose Attack -1 or Armor -1.
    CurseMode {
        enemy_instance_id: String,
        has_arcane_immunity: bool,
        has_multi_attack: bool,
    },
    /// Curse, Nature's Vengeance, or Wolf's Howl: choose which attack index to reduce on a multi-attack enemy.
    EnemyAttackIndex {
        enemy_instance_id: String,
        target: EnemyAttackIndexTarget,
    },
    /// Forked Lightning: iterative target selection (up to 3).
    ForkedLightningTarget {
        remaining: u32,
        already_targeted: Vec<String>,
    },
    /// Know Your Prey step 1: select target enemy.
    KnowYourPreyTarget {
        eligible_enemy_ids: Vec<String>,
    },
    /// Know Your Prey step 2: choose attribute to strip.
    KnowYourPreyOption {
        enemy_instance_id: String,
        options: Vec<KnowYourPreyApplyOption>,
    },
    /// Puppet Master mode selection when both keeping a defeated enemy and expending a kept token are legal.
    /// Option 0 = keep a defeated enemy, Option 1 = expend a kept token.
    PuppetMasterMode,
    /// Puppet Master keep step: select which non-summoned defeated enemy from this turn to keep.
    PuppetMasterKeepSelect {
        token_indices: Vec<usize>,
    },
    /// Puppet Master expend step 1: select which kept token to expend.
    PuppetMasterSelectToken {
        token_indices: Vec<usize>,
    },
    /// Puppet Master expend step 2: choose a phase-legal mode (Attack or Block) with the selected token.
    PuppetMasterUseMode {
        token_index: usize,
        allow_attack: bool,
        allow_block: bool,
        attack_elements: ElementalValues,
        block_value: u32,
        block_element: Element,
    },
    /// Shapeshift step 1: select which basic action card to transform.
    ShapeshiftCardSelect {
        options: Vec<ShapeshiftCardOption>,
    },
    /// Shapeshift step 2: choose a target type that changes `basic_effect` or `powered_effect`
    /// via `shapeshift_target_types(card_id)` (1–3 options depending on the card).
    ShapeshiftTypeSelect {
        card_id: CardId,
        hand_index: usize,
    },
    /// Ritual of Pain: discard 0, 1, or 2 wounds from hand.
    RitualOfPainDiscard {
        max_wounds: usize,
    },
    /// Nature's Vengeance: select target enemy for attack reduction + cumbersome.
    NaturesVengeanceTarget {
        eligible_enemy_ids: Vec<String>,
        is_return: bool,
    },
    /// Howl of the Pack (Wolf's Howl) return step 1: select enemy for Armor -1 (min 1).
    WolfsHowlArmorTarget {
        eligible_enemy_ids: Vec<String>,
    },
    /// Howl of the Pack (Wolf's Howl) return step 2: select enemy for Attack -1 (min 0).
    WolfsHowlAttackTarget {
        eligible_enemy_ids: Vec<String>,
    },
    /// Mana Overload: choose which non-Gold mana color to gain.
    ManaOverloadColorSelect,
    /// Mana Overload: choose which resolved numerical effect receives +4.
    ManaOverloadBonusSelect {
        marked_color: ManaColor,
        targets: Vec<ManaOverloadTarget>,
    },
    /// Source Opening: choose which source die to reroll (or skip).
    SourceOpeningDieSelect {
        die_ids: Vec<SourceDieId>,
    },
    /// Master of Chaos Gold position: choose from all 5 effects.
    MasterOfChaosGoldChoice,
    /// DiscardForCrystal: discard a non-wound card from hand for a crystal of its color.
    /// Index 0 = skip (if optional), subsequent indices = hand card selections.
    DiscardForCrystalSelect {
        eligible_card_ids: Vec<CardId>,
        optional: bool,
        #[serde(default)]
        consume_savage_harvesting: bool,
    },
    /// Energy Flow: ready (+ optionally heal) the unit at the selected index.
    EnergyFlowTarget {
        eligible_unit_indices: Vec<usize>,
        heal: bool,
    },
    /// Energy Flow / Energy Steal: optionally spend one ready rival unit (level <= max_level).
    /// Index 0 = Skip this rival; indices 1..=N correspond to `eligible_unit_indices[index - 1]`.
    EnergyFlowSpendRivalUnit {
        rival_player_id: PlayerId,
        eligible_unit_indices: Vec<usize>,
        remaining_rival_ids: Vec<PlayerId>,
        max_level: u8,
    },
    /// Mana Bolt: consume a token and apply the corresponding attack.
    ManaBoltTokenSelect {
        /// (token_color, combat_type, element, attack_value) per option.
        token_options: Vec<(ManaColor, CombatType, AttackElement, u32)>,
    },
    /// Sacrifice (Offering powered): choose a crystal pair combo.
    /// (color_a, color_b, combat_type, element, attack_per_pair, pair_count)
    SacrificePairSelect {
        pair_options: Vec<(BasicManaColor, BasicManaColor, CombatType, AttackElement, u32, u32)>,
    },
    /// Mana Claim step 1: select which unclaimed die to claim.
    ManaClaimDieSelect {
        with_curse: bool,
        die_ids: Vec<SourceDieId>,
        die_colors: Vec<BasicManaColor>,
    },
    /// Mana Claim step 2: choose burst (3 tokens) or sustained (1 token/turn).
    ManaClaimModeSelect {
        die_id: SourceDieId,
        color: BasicManaColor,
        with_curse: bool,
    },
    /// Select a complete payment for a card that has more than one valid option.
    ManaSourceSelect {
        #[serde(rename = "sources")]
        payments: Vec<CardManaPayment>,
        #[serde(rename = "powered_effect")]
        effect: CardEffect,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        basic: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_color: Option<BasicManaColor>,
    },

    // === Advanced Action ChoiceResolutions ===

    /// Song of Wind: lake payment option (consume blue mana + apply lake cost 0).
    SongOfWindLake,
    /// Force of Nature: select unit to apply Physical resistance modifier.
    SelectUnitModifier {
        eligible_unit_indices: Vec<usize>,
    },
    /// Power of Crystals basic: gain crystal of chosen unowned color.
    PowerOfCrystalsGainColor {
        eligible_colors: Vec<BasicManaColor>,
    },
    /// Crystal Mastery basic: gain crystal of chosen owned-below-cap color.
    CrystalMasteryGainColor {
        eligible_colors: Vec<BasicManaColor>,
    },
    /// Mana Storm basic: select die to gain crystal of its color + reroll.
    ManaStormDieSelect {
        die_ids: Vec<SourceDieId>,
        die_colors: Vec<BasicManaColor>,
    },
    /// Spell Forge: gain crystal from chosen spell's color.
    SpellForgeCrystal {
        /// (offer_index, spell_color) for each option.
        spell_entries: Vec<(usize, BasicManaColor)>,
        is_second: bool,
        /// Whether selecting the first spell should offer a second spell choice.
        #[serde(default)]
        allow_second_choice: bool,
        first_spell_index: Option<usize>,
    },
    /// Peaceful Moment: conversion loop choice (heal wound, heal unit, refresh, done).
    /// `option_map` maps each choice index to the concrete action.
    PeacefulMomentConversion {
        influence_remaining: u32,
        allow_refresh: bool,
        refreshed: bool,
        option_map: Vec<PeacefulMomentOption>,
    },
    /// Blood of Ancients basic: pay mana → filter AAs by color.
    /// Each option index maps to a (mana_source, mana_color) pair.
    BloodBasicManaSelect {
        mana_options: Vec<(ManaSourceInfo, BasicManaColor)>,
    },
    /// Blood of Ancients basic: select AA from offer (filtered by color).
    BloodBasicAaSelect {
        color: BasicManaColor,
    },
    /// Blood of Ancients powered: choose wound destination (hand or discard).
    BloodPoweredWoundSelect,
    /// Blood of Ancients powered: select AA from offer to use its powered effect.
    BloodPoweredAaSelect,
    /// Dodge and Weave: select an eligible enemy attack (PvE) or opponent attack
    /// contribution (PvP) to reduce by 2. Powered mode uses `remaining = 2` sequential
    /// picks so the same attack can be picked twice for -4 while still above 0.
    DodgeAndWeaveAttackTarget {
        targets: Vec<(String, usize)>,
        remaining: u8,
    },
    /// Magic Talent basic step 1: select colored hand card to discard.
    MagicTalentDiscardSelect {
        /// Hand indices of colored cards with at least one castable matching-color offer spell.
        eligible_hand_indices: Vec<usize>,
    },
    /// Magic Talent basic step 2: select matching-color offer spell and mode to cast.
    MagicTalentSpellSelect {
        spell_entries: Vec<MagicTalentSpellEntry>,
    },
    /// Magic Talent powered: select (mana_color, spell) combination to gain spell.
    MagicTalentGainSelect {
        /// (offer_index, spell_id, mana_color) for each option.
        gain_entries: Vec<(usize, CardId, BasicManaColor)>,
    },

    // === Spell ChoiceResolutions ===

    /// Mana Meltdown basic: caster chooses 1 crystal color lost by rivals (or Skip when optional).
    ManaMeltdownGainCrystal {
        lost_colors: Vec<BasicManaColor>,
        optional: bool,
    },
    /// Mana Meltdown powered (Mana Radiance): choose any basic mana color.
    ManaMeltdownColorSelect {
        available_colors: Vec<BasicManaColor>,
    },
    /// Mind Read / Mind Steal step 1: choose a basic mana color for crystal gain and rival targeting.
    MindReadColorSelect {
        eligible_colors: Vec<BasicManaColor>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        powered: bool,
    },
    /// Mind Read / Mind Steal step 2: rival chooses a matching-color Spell or Action card to discard.
    MindReadRivalDiscard {
        caster_idx: usize,
        color: BasicManaColor,
        powered: bool,
        eligible_hand_indices: Vec<usize>,
        remaining_rival_indices: Vec<usize>,
        discarded_action_cards: Vec<(usize, CardId)>,
        caster_source_card_id: Option<CardId>,
        caster_continuation: Vec<ContinuationEntry>,
    },
    /// Mind Steal step 3: caster optionally steals one discarded Action card permanently into hand.
    MindStealSelect {
        discarded_action_cards: Vec<(usize, CardId)>,
    },
    /// Call to Arms basic: choose unit from offer to borrow ability.
    CallToArmsUnitSelect {
        /// Indices into the unit offer.
        eligible_unit_indices: Vec<usize>,
    },
    /// Call to Arms basic step 2: choose which ability to use from the borrowed unit.
    CallToArmsAbilitySelect {
        /// The offered unit whose ability is borrowed.
        unit_id: UnitId,
        /// Indices into the unit's ability slots that can be used right now.
        ability_indices: Vec<usize>,
    },
    /// Free Recruit (Call to Arms powered): choose unit from offer to recruit for free.
    FreeRecruitTarget {
        /// Indices into the unit offer.
        eligible_unit_indices: Vec<usize>,
    },
    /// Free Recruit disband-first: choose an existing non-Bonds unit whose removal
    /// opens a command slot before recruiting from the offer.
    FreeRecruitDisband {
        /// Indices into `player.units` eligible to be disbanded.
        eligible_unit_indices: Vec<usize>,
    },
    /// Banner of Command (Basic): optionally assign the played card from `play_area`
    /// to a unit recruited this turn. The final option (`choice_index == eligible_unit_instance_ids.len()`) skips.
    BannerOfCommandAssign {
        /// Instance IDs of units recruited this turn eligible to receive Banner of Command.
        eligible_unit_instance_ids: Vec<UnitInstanceId>,
    },
    /// Wings of Night: iterative enemy targeting (skip attack for move cost).
    WingsOfNightTarget {
        eligible_enemy_ids: Vec<String>,
        targets_so_far: u32,
    },
    /// Banner of Fear (powered): iterative enemy targeting (skip up to `max_targets` attacks, 0 move cost).
    BannerOfFearTarget {
        eligible_enemy_ids: Vec<String>,
        targets_so_far: u32,
        max_targets: u32,
    },
    /// Possess Enemy: select enemy to possess.
    PossessEnemyTarget {
        eligible_enemy_ids: Vec<String>,
    },
    /// Ready Units Budget: iterative unit selection within level budget.
    ReadyUnitsBudgetSelect {
        eligible_unit_indices: Vec<usize>,
        remaining_levels: u32,
    },
    /// Ready Units for Influence: iterative unit selection paying `cost_per_level * level`
    /// Influence per unit. Index 0 is always "Done".
    ReadyUnitsForInfluenceSelect {
        eligible_unit_indices: Vec<usize>,
        max_level: u8,
        cost_per_level: u32,
    },

    // === Artifact ChoiceResolutions ===

    /// Mysterious Box: choose basic (0), powered (1), or skip (2).
    /// Sets `mysterious_box_state.used_as` accordingly.
    MysteriousBoxUse {
        revealed_artifact_id: CardId,
    },
    /// Mysterious Box: select which eligible unit receives the revealed unit-assigned Banner.
    MysteriousBoxBannerTarget {
        eligible_unit_instance_ids: Vec<UnitInstanceId>,
    },

    // === Faction Token ChoiceResolutions ===

    /// Orb of Twilight: choose which color die in the Source to flip (Black->Gold or Gold->Black).
    OrbOfTwilightColor {
        colors: Vec<ManaColor>,
    },
    /// Mystical Map: choose an eligible tile slot center coordinate to reveal at distance <= 3.
    MysticalMapSlot {
        slots: Vec<HexCoord>,
    },
    /// Tome of Relearning step 1: choose one of the player's own swappable skills.
    TomeOfRelearningGiveSkill {
        eligible_skill_ids: Vec<SkillId>,
    },
    /// Tome of Relearning step 2: choose a skill from the common skills offer to take.
    TomeOfRelearningTakeSkill {
        give_skill_id: SkillId,
        offer_skill_ids: Vec<SkillId>,
    },
    /// Maze/Labyrinth entry: choose 0 or 1 ready, unwounded unit to accompany you.
    MazeUnitSelect {
        hex_coord: HexCoord,
        site_type: SiteType,
        eligible_unit_indices: Vec<Option<usize>>,
    },
    /// PvP block special effect (Burning Shield destroy / Shield Bash armor reduction):
    /// choose which contributing opponent unit to affect.
    PvpBlockEffectTarget {
        kind: PvpBlockEffectTargetKind,
        eligible_unit_ids: Vec<UnitInstanceId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        candidate_unit_ids: Vec<UnitInstanceId>,
        #[serde(default)]
        remaining_burning_destroys: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        follow_up_shield_bash: Option<(u32, Vec<UnitInstanceId>)>,
    },
}

/// Which PvP successful-block special effect is choosing a contributing opponent unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PvpBlockEffectTargetKind {
    BurningShieldWound,
    ShieldBashArmor { excess: u32 },
}

/// Pending choice — when a card, skill, or unit ability requires player selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChoice {
    pub card_id: Option<CardId>,
    pub skill_id: Option<SkillId>,
    pub unit_instance_id: Option<UnitInstanceId>,
    /// The resolvable options the player can choose from.
    pub options: Vec<CardEffect>,
    /// Effects remaining in the queue after this choice resolves.
    pub continuation: Vec<ContinuationEntry>,
    pub movement_bonus_applied: bool,
    /// How to resolve this choice beyond just enqueueing the chosen effect.
    #[serde(default = "default_choice_resolution")]
    pub resolution: ChoiceResolution,
}

fn default_choice_resolution() -> ChoiceResolution {
    ChoiceResolution::Standard
}

/// Pending discard-for-bonus resolution (Stout Resolve).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingDiscardForBonus {
    pub source_card_id: CardId,
    /// The base effects the player can choose from (filtered to resolvable).
    pub choice_options: Vec<CardEffect>,
    pub bonus_per_card: u32,
    pub max_discards: u32,
    pub discard_filter: DiscardForBonusFilter,
}

// DiscardForBonusFilter lives in enums.rs (shared with effect.rs without circular deps).
pub use crate::enums::DiscardForBonusFilter;

/// Pending decompose resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingDecompose {
    pub source_card_id: CardId,
    pub mode: EffectMode,
}

/// A source used by card payment, including a Ring's unlimited supply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CardManaSource {
    Spend(ManaSourceInfo),
    Endless { endless: ManaColor },
}

impl CardManaSource {
    pub fn color(&self) -> ManaColor {
        match self {
            Self::Spend(source) => source.color,
            Self::Endless { endless } => *endless,
        }
    }

    fn description(&self) -> String {
        match self {
            Self::Spend(source) => format!("{:?} {:?}", source.color, source.source_type),
            Self::Endless { endless } => format!("{endless:?} mana from unlimited supply"),
        }
    }
}

/// A complete payment. A single ordinary source retains its serialized form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CardManaPayment {
    Single(CardManaSource),
    WithBlack {
        colored: CardManaSource,
        black: CardManaSource,
    },
}

impl CardManaPayment {
    pub fn colored_source(&self) -> &CardManaSource {
        match self {
            Self::Single(colored) | Self::WithBlack { colored, .. } => colored,
        }
    }

    /// Iterate all mana sources paid for this card play (`colored`, then optional `black`).
    pub fn sources(&self) -> impl Iterator<Item = &CardManaSource> {
        let black = match self {
            Self::Single(_) => None,
            Self::WithBlack { black, .. } => Some(black),
        };
        std::iter::once(self.colored_source()).chain(black)
    }

    pub fn describe(&self) -> String {
        let colored = self.colored_source().description();
        match self {
            Self::Single(_) => format!("Spend {colored}"),
            Self::WithBlack { black, .. } => format!("Spend {colored} and {}", black.description()),
        }
    }
}

/// Basic/powered mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectMode {
    Basic,
    Powered,
}

/// Pending maximal effect resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingMaximalEffect {
    pub source_card_id: CardId,
    pub multiplier: u32,
    pub effect_kind: EffectMode,
}

/// Pending Book of Wisdom resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingBookOfWisdom {
    pub source_card_id: CardId,
    pub mode: EffectMode,
    pub phase: BookOfWisdomPhase,
    pub thrown_card_color: Option<BasicManaColor>,
    pub available_offer_cards: ArrayVec<CardId, MAX_OFFER_CARDS>,
}

/// Book of Wisdom / Training phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookOfWisdomPhase {
    SelectCard,
    SelectFromOffer,
}

/// Pending Training resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingTraining {
    pub source_card_id: CardId,
    pub mode: EffectMode,
    pub phase: BookOfWisdomPhase,
    pub thrown_card_color: Option<BasicManaColor>,
    pub available_offer_cards: ArrayVec<CardId, MAX_OFFER_CARDS>,
}

/// Phase for Tome of All Spells pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TomeOfAllSpellsPhase {
    SelectCard,
    SelectSpell,
}

/// Pending Tome of All Spells resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingTomeOfAllSpells {
    pub source_card_id: CardId,
    pub mode: EffectMode,
    pub phase: TomeOfAllSpellsPhase,
    pub discarded_color: Option<BasicManaColor>,
    pub available_spells: Vec<CardId>,
}

/// Pending Circlet of Proficiency resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingCircletOfProficiency {
    pub mode: EffectMode,
    pub available_skills: Vec<SkillId>,
}

/// Pending artifact selection — draw N+1 artifacts, keep N.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingArtifactSelection {
    pub choices: ArrayVec<CardId, MAX_ARTIFACT_CHOICES>,
    /// How many artifacts to keep (default 1).
    #[serde(default = "default_keep_count")]
    pub keep_count: usize,
}

fn default_keep_count() -> usize {
    1
}

/// Phase of the level-up reward selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelUpRewardPhase {
    /// Step 1: Choose a skill from drawn pair or common pool.
    SelectSkill,
    /// Step 2: Choose an AA from the offer (only if skill was from drawn pair).
    SelectAdvancedAction,
}

/// Level-up reward for even levels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingLevelUpReward {
    pub level: u8,
    pub drawn_skills: ArrayVec<SkillId, MAX_DRAWN_SKILLS>,
    /// Current phase of the two-step selection.
    #[serde(default = "default_level_up_phase")]
    pub phase: LevelUpRewardPhase,
}

fn default_level_up_phase() -> LevelUpRewardPhase {
    LevelUpRewardPhase::SelectSkill
}

/// What kind of subset selection is in progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubsetSelectionKind {
    Rethink,
    MidnightMeditation,
    /// Mana Search tactic: reroll 1-2 source dice.
    ManaSearch {
        /// Actual die indices in state.source.dice that are rerollable.
        rerollable_die_indices: Vec<usize>,
    },
    /// Attack declaration: pick target enemies for a single attack type.
    AttackTargets {
        attack_type: CombatType,
        /// Actual CombatInstanceIds of eligible enemies.
        eligible_instance_ids: Vec<CombatInstanceId>,
    },
    /// Standard rest: optionally discard wounds from hand after discarding a non-wound card.
    RestWoundDiscard {
        /// Hand indices that contain wounds (pool indices map to these).
        wound_hand_indices: Vec<usize>,
    },
    /// Sword of Justice / Bow of Starsdawn basic: discard 0..N non-Wound hand cards
    /// for a single combined attack.
    DiscardCardsForAttack {
        /// Hand indices that are non-Wound cards (pool indices map to these).
        eligible_hand_indices: Vec<usize>,
        attack_per_card: u32,
        combat_type: CombatType,
        element: Element,
        source_card_id: Option<CardId>,
    },
}

/// Auto-regressive subset selection state: pick items one at a time, then confirm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubsetSelectionState {
    pub kind: SubsetSelectionKind,
    /// Total items to choose from (e.g. hand.len()).
    pub pool_size: usize,
    /// Maximum selections allowed (e.g. 3 for Rethink, 5 for MM).
    pub max_selections: usize,
    /// Minimum selections before confirm is allowed (0 = can confirm empty set).
    pub min_selections: usize,
    /// Indices selected so far, in order.
    pub selected: Vec<usize>,
}

/// Tactic decision type.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PendingTacticDecision {
    ManaSteal,
    Preparation { deck_snapshot: Vec<CardId> },
    SparingPower,
    LongNight { draw_limit: usize },
}

/// Pending terrain cost reduction choice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingTerrainCostReduction {
    pub mode: TerrainCostReductionMode,
    pub reduction: i32,
    pub minimum_cost: u32,
    pub source_card_id: Option<CardId>,
    /// Available hex coordinates for Hex mode.
    pub available_coordinates: Vec<crate::hex::HexCoord>,
    /// Available terrain types for Terrain mode.
    pub available_terrains: Vec<crate::enums::Terrain>,
}

/// Terrain cost reduction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainCostReductionMode {
    Hex,
    Terrain,
}

/// Unit maintenance entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitMaintenanceEntry {
    pub unit_instance_id: UnitInstanceId,
    pub unit_id: UnitId,
}

/// Attack defeat fame tracker.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttackDefeatFameTracker {
    pub source_card_id: Option<CardId>,
    pub attack_type: CombatType,
    pub element: AttackElement,
    pub amount: u32,
    pub remaining: u32,
    pub fame: u32,
    pub reputation_per_defeat: Option<i32>,
    pub fame_per_defeat: Option<u32>,
    pub armor_reduction_per_defeat: Option<u32>,
}

/// Pending meditation state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingMeditation {
    pub version: EffectMode,
    pub phase: MeditationPhase,
    pub selected_card_ids: Vec<CardId>,
    #[serde(default)]
    pub selected_discard_indices: Vec<usize>,
}

/// Meditation phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeditationPhase {
    SelectCards,
    PlaceCards,
}

/// Pending card lifecycle effect waiting for the player's decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingCardEndTurnEffect {
    pub source_card_id: CardId,
    pub effect: CardEndTurnEffect,
}

/// Site reward — what a player receives after conquering a site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SiteReward {
    Spell { count: u32 },
    Artifact { count: u32 },
    CrystalRoll { count: u32 },
    /// Player manually chooses `count` basic-color crystals (overflow converts to mana token).
    CrystalChoice { count: u32 },
    /// Fixed set of one crystal of each basic color (Red, Blue, Green, White),
    /// capped at 3 per color with no mana-token overflow or Fame fallback.
    AllBasicCrystals,
    AdvancedAction { count: u32 },
    Fame { amount: u32 },
    Unit,
    Compound { rewards: Vec<SiteReward> },
    /// Dungeon conquest: roll a mana die — gold/black → Spell, basic color → Artifact.
    DungeonRoll,
}

// =============================================================================
// ActivePending — the single blocking resolution
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingVolkareAttackChoice {
    pub can_flee: bool,
    pub token_already_flipped: bool,
}

impl PendingVolkareAttackChoice {
    pub fn decisions(&self) -> impl Iterator<Item = crate::legal_action::VolkareAttackDecision> {
        use crate::legal_action::VolkareAttackDecision::*;
        std::iter::once(FaceVolkareLimited)
            .chain((!self.token_already_flipped).then_some(FaceVolkareFullTurn))
            .chain(self.can_flee.then_some(Flee))
    }
}

/// Blocking pre-turn prompt for a revealed Ghostly Attack (`#505`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingGhostlyAttackChoice {
    pub token_ids: Vec<EnemyTokenId>,
    pub token_already_flipped: bool,
}

impl PendingGhostlyAttackChoice {
    pub fn decisions(&self) -> impl Iterator<Item = crate::legal_action::GhostlyAttackDecision> {
        use crate::legal_action::GhostlyAttackDecision::*;
        std::iter::once(LimitedCombat).chain((!self.token_already_flipped).then_some(FullTurn))
    }
}

/// Eligible basic-color Source die option for Source Opening end-of-turn settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceOpeningDieOption {
    pub die_id: SourceDieId,
    pub color: BasicManaColor,
}

/// The single blocking resolution the player must address right now.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActivePending {
    Choice(PendingChoice),
    DiscardForBonus(PendingDiscardForBonus),
    Decompose(PendingDecompose),
    MaximalEffect(PendingMaximalEffect),
    BookOfWisdom(PendingBookOfWisdom),
    Training(PendingTraining),
    TacticDecision(PendingTacticDecision),
    LevelUpReward(PendingLevelUpReward),
    DeepMineChoice {
        colors: ArrayVec<BasicManaColor, MAX_DEEP_MINE_COLORS>,
    },
    GladeWoundChoice,
    PityWoundChoice,
    BannerProtectionChoice,
    /// Source Opening end-of-turn die selection when 2+ distinct basic-color Source dice were spent.
    SourceOpeningDieChoice {
        owner_id: PlayerId,
        options: ArrayVec<SourceOpeningDieOption, MAX_SOURCE_OPENING_DIE_OPTIONS>,
    },
    SourceOpeningReroll {
        die_id: SourceDieId,
    },
    Meditation(PendingMeditation),
    VolkareAttack(PendingVolkareAttackChoice),
    GhostlyAttack(PendingGhostlyAttackChoice),
    PlunderDecision,
    UnitMaintenance(ArrayVec<UnitMaintenanceEntry, MAX_UNIT_MAINTENANCE>),
    TerrainCostReduction(PendingTerrainCostReduction),
    CardEndTurnEffect(PendingCardEndTurnEffect),
    /// Unit ability that requires player choice (MoveOrInfluence, AttackOrBlockWoundSelf, Altem Mages).
    UnitAbilityChoice {
        unit_instance_id: UnitInstanceId,
        options: Vec<UnitAbilityChoiceOption>,
        /// If true, wound the unit after choice is resolved (AttackOrBlockWoundSelf).
        wound_self: bool,
        /// Remaining sequential choices after this one (GainManaChoose).
        #[serde(default)]
        remaining_choices: u32,
    },
    /// Auto-regressive subset selection (Rethink, Midnight Meditation, etc.).
    SubsetSelection(SubsetSelectionState),
    /// Site reward choice — player selects a card from the offer.
    SiteRewardChoice {
        reward: SiteReward,
        reward_index: usize,
    },
    TomeOfAllSpells(PendingTomeOfAllSpells),
    CircletOfProficiency(PendingCircletOfProficiency),
    /// Draw N+1 artifacts, player picks N to keep.
    ArtifactSelection(PendingArtifactSelection),
    /// Unit ability that targets a combat enemy (cancel attack, weaken, freeze, etc.).
    SelectCombatEnemy {
        /// None for card-sourced, Some for unit-sourced.
        unit_instance_id: Option<UnitInstanceId>,
        /// Source card ID for card-sourced effects (preserves color restrictions in PvP).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_id: Option<CardId>,
        /// Mana color paid for unit-sourced abilities (preserves Red/Blue restrictions in PvP).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit_mana_cost: Option<BasicManaColor>,
        eligible_enemy_ids: Vec<String>,
        template: SelectEnemyTemplate,
        /// Remaining effect queue entries to replay after resolution.
        continuation: Vec<ContinuationEntry>,
    },
    /// Crystal roll came up gold — player chooses which color crystal to gain.
    CrystalRollColorChoice {
        remaining_rolls: u32,
    },
    /// Player chooses `remaining` crystals of any basic color (Maze/Labyrinth short path).
    CrystalChoice {
        remaining: u32,
    },
    /// Player is selecting additional adjacent rampaging enemy hexes to include in one combat.
    ChallengeRampagingSelection(PendingRampagingChallenge),
    /// Player is choosing which tied closest revealed hex a pursuing enemy moves into.
    PursuitMoveChoice(PendingPursuitMoveChoice),
    /// Lost Legion solo variant: optional middle-card removal before round-end offer refresh.
    ControlOverOffers {
        can_remove_middle_aa: bool,
        can_remove_middle_spell: bool,
    },
    /// Dungeon Lords: choose an eligible adjacent hex for a Secret Dungeon or Secret Tomb.
    SelectSecretSiteHex(PendingSecretSiteChoice),
    /// Shades of Tezla: pre-game Higher-Level Start drafting pool and budget.
    HigherLevelDraft(PendingHigherLevelDraft),
    /// Variant: end-of-Night Action Upgrades deck-building prompt (#492).
    ActionUpgrades(PendingActionUpgrades),
    /// Hidden Valley: optional non-adjacent free tile explores earned by defeating rampaging Elementalists.
    FreeExplore {
        remaining: u32,
    },
    /// Drafting at the Start: pre-game pick-and-pass AA draft step.
    InitialAaDraft,
    /// Drafting at the Start: end-of-Day-round choice of which drafted AA to shuffle into deck.
    DraftedAaDeckInsert,
}

/// Sub-phase for the Action Upgrades end-of-Night choice (#492).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ActionUpgradesPhase {
    SelectNewAa,
    SelectThrowAwayCard,
}

/// Active player prompt state for Action Upgrades (#492).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingActionUpgrades {
    pub phase: ActionUpgradesPhase,
    /// Sorted lexicographically by CardId so deck draw order is never leaked.
    pub throwable_cards: Vec<CardId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_aa_index: Option<usize>,
}

/// Active pre-game drafting state for the Shades of Tezla "Starting at a Higher Level" variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingHigherLevelDraft {
    pub starting_level: u32,
    pub influence_remaining: u32,
    pub free_aas_remaining: u32,
    pub drawn_aas: Vec<CardId>,
    pub drawn_units: Vec<UnitId>,
    pub drawn_spells: Vec<CardId>,
    pub drawn_artifacts: Vec<CardId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purchased_cards: Vec<CardId>,
}

/// Queued Village/Monastery trigger waiting to place a Secret Dungeon or Secret Tomb.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSecretSiteTrigger {
    pub source_coord: HexCoord,
    pub source_site: SiteType,
    pub placed_site_type: SiteType,
}

/// Pending player choice selecting an adjacent hex for a Secret Dungeon Entrance or Secret Tomb.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingSecretSiteChoice {
    pub source_coord: HexCoord,
    pub source_site: SiteType,
    pub placed_site_type: SiteType,
    pub candidates: Vec<HexCoord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued_triggers: Vec<PendingSecretSiteTrigger>,
    #[serde(default)]
    pub setup_round_robin: bool,
}

/// Pending tie-break hex choice for a pursuing enemy token's end-of-movement step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPursuitMoveChoice {
    pub pursuer_id: u64,
    pub enemy_id: EnemyId,
    pub from: crate::hex::HexCoord,
    pub candidate_hexes: Vec<crate::hex::HexCoord>,
    pub remaining_pursuer_ids: Vec<u64>,
    #[serde(default)]
    pub resume_end_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_action: Option<Box<crate::legal_action::LegalAction>>,
}

/// How a multi-hex rampaging challenge selection was triggered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RampagingChallengeOrigin {
    /// Player initiated `ChallengeRampaging` voluntarily from their current hex.
    Voluntary,
    /// Move provoked rampaging enemies and additional adjacent rampaging hexes exist.
    Provocation,
    /// Move entered an unconquered fortified site (or other-player Keep/Mage Tower) and
    /// additional adjacent rampaging hexes exist.
    Assault {
        assault_origin: crate::hex::HexCoord,
        target: crate::hex::HexCoord,
        city_color: Option<BasicManaColor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secondary_city_color: Option<BasicManaColor>,
        #[serde(alias = "is_other_player_keep")]
        is_other_player_fortified_site: bool,
    },
    /// Move entered General Volkare's space and additional adjacent rampaging hexes exist.
    /// Volkare's army remains unrevealed and his mana die stays unrolled until confirmed.
    VolkareAssault {
        assault_origin: crate::hex::HexCoord,
        target: crate::hex::HexCoord,
    },
}

/// Pending state for selecting additional adjacent rampaging enemy hexes into a single combat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRampagingChallenge {
    /// Rampaging hexes already locked into this combat (initial challenge or provoked hexes).
    pub selected_hexes: Vec<crate::hex::HexCoord>,
    /// Remaining adjacent rampaging hexes that may still be added, sorted by `(q, r)`.
    pub available_hexes: Vec<crate::hex::HexCoord>,
    /// Combat context determining how combat is constructed on confirmation.
    pub origin: RampagingChallengeOrigin,
}

impl ActivePending {
    /// Whether this pending belongs to a deferred turn-start tactic choice
    /// (`Rethink`, `Mana Steal`, or `Preparation`) that waits until the owner's turn begins.
    pub fn is_turn_start_tactic(&self) -> bool {
        matches!(
            self,
            Self::TacticDecision(_)
                | Self::SubsetSelection(SubsetSelectionState {
                    kind: SubsetSelectionKind::Rethink,
                    ..
                })
        )
    }
}

// =============================================================================
// DeferredPending — entries that accumulate alongside active resolution
// =============================================================================

/// Deferred entries that coexist and get promoted when conditions are met.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum DeferredPending {
    /// A scenario's compound reward can contain arbitrarily many choices.
    Rewards(std::collections::VecDeque<SiteReward>),
    LevelUps(ArrayVec<u8, MAX_PENDING_LEVEL_UPS>),
    LevelUpRewards(Vec<PendingLevelUpReward>),
    AttackDefeatFame(ArrayVec<AttackDefeatFameTracker, MAX_ATTACK_DEFEAT_FAME>),
    /// Hidden Valley: deferred free non-adjacent tile explores queued until after site rewards.
    FreeExplores(u32),
    /// Krang Savage Harvesting: deferred until `ChallengeRampagingSelection` finishes.
    SavageHarvesting,
}

// =============================================================================
// PendingQueue — owns both active and deferred state
// =============================================================================

/// A resolved numerical card effect eligible for Mana Overload's +4 bonus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ManaOverloadTarget {
    Move,
    Influence,
    Attack {
        combat_type: CombatType,
        element: Element,
    },
    Block {
        element: Element,
    },
}

/// Active Mana Overload bonus tracking scoped to a single paid card resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingManaOverload {
    pub marked_color: ManaColor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_card_id: Option<CardId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<ManaOverloadTarget>,
    /// Outer continuation entries delayed until the overloaded card finishes resolving.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outer_continuation: Vec<ContinuationEntry>,
}

/// Consolidated pending state replacing 20+ separate Option fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingQueue {
    pub active: Option<ActivePending>,
    pub deferred: ArrayVec<DeferredPending, MAX_DEFERRED>,
    /// Effects waiting for the current custom pending to finish.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub continuation: Vec<ContinuationEntry>,
    /// Whether a `MovementCardBonus` modifier (e.g. Tirelessness) has already
    /// been applied during the card play parked on a custom pending.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub movement_bonus_applied: bool,
    /// Deferred turn-start tactic pending (`Rethink`, `ManaSteal`, `Preparation`)
    /// temporarily stashed while an out-of-turn choice resolves and restored once
    /// `active` clears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stashed_turn_start_pending: Option<Box<ActivePending>>,
    /// In-flight Mana Overload trigger waiting for the current card's resolved leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_overload: Option<PendingManaOverload>,
}

impl PendingQueue {
    pub fn new() -> Self {
        Self {
            active: None,
            deferred: ArrayVec::new(),
            continuation: Vec::new(),
            movement_bonus_applied: false,
            stashed_turn_start_pending: None,
            mana_overload: None,
        }
    }

    pub fn has_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn has_deferred(&self) -> bool {
        !self.deferred.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_none()
            && self.deferred.is_empty()
            && self.stashed_turn_start_pending.is_none()
    }

    /// Move any deferred turn-start tactic pending from `active` into `stashed_turn_start_pending`
    /// while an interrupting encounter or choice uses `active`.
    pub fn stash_turn_start_pending(&mut self) {
        if self.stashed_turn_start_pending.is_none()
            && self
                .active
                .as_ref()
                .is_some_and(ActivePending::is_turn_start_tactic)
        {
            self.stashed_turn_start_pending = self.active.take().map(Box::new);
        }
    }

    /// Restore any stashed turn-start tactic pending once `active` is empty.
    pub fn restore_stashed_turn_start_pending(&mut self) {
        if self.active.is_none() {
            if let Some(stashed) = self.stashed_turn_start_pending.take() {
                self.active = Some(*stashed);
            }
        }
    }
}

impl Default for PendingQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_queue_starts_empty() {
        let q = PendingQueue::new();
        assert!(q.is_empty());
        assert!(!q.has_active());
        assert!(!q.has_deferred());
    }

    #[test]
    fn pending_queue_with_active() {
        let mut q = PendingQueue::new();
        q.active = Some(ActivePending::GladeWoundChoice);
        assert!(q.has_active());
        assert!(!q.is_empty());
    }

    #[test]
    fn pending_queue_default() {
        let q = PendingQueue::default();
        assert!(q.is_empty());
    }

    #[test]
    fn pending_queue_deserializes_without_continuation() {
        let q: PendingQueue = serde_json::from_str(r#"{"active":null,"deferred":[]}"#).unwrap();
        assert!(q.continuation.is_empty());
        assert!(!q.movement_bonus_applied);
    }

    #[test]
    fn pending_queue_skips_false_movement_bonus_applied_and_round_trips_true() {
        let default_json = serde_json::to_value(PendingQueue::new()).unwrap();
        assert!(default_json.get("movement_bonus_applied").is_none());

        let mut flagged = PendingQueue::new();
        flagged.movement_bonus_applied = true;
        let flagged_json = serde_json::to_value(&flagged).unwrap();
        assert_eq!(flagged_json.get("movement_bonus_applied"), Some(&serde_json::Value::Bool(true)));
        let restored: PendingQueue = serde_json::from_value(flagged_json).unwrap();
        assert!(restored.movement_bonus_applied);
    }

    #[test]
    fn deferred_pending_all_variants_serialize_and_round_trip() {
        let variants = vec![
            DeferredPending::Rewards(std::collections::VecDeque::from([SiteReward::Spell {
                count: 1,
            }])),
            DeferredPending::LevelUps(ArrayVec::from_iter([2, 3])),
            DeferredPending::LevelUpRewards(vec![PendingLevelUpReward {
                level: 2,
                drawn_skills: [SkillId::from("s1"), SkillId::from("s2")].into(),
                phase: default_level_up_phase(),
            }]),
            DeferredPending::AttackDefeatFame(ArrayVec::from_iter([AttackDefeatFameTracker {
                source_card_id: None,
                attack_type: CombatType::Melee,
                element: AttackElement::Physical,
                amount: 1,
                remaining: 1,
                fame: 1,
                reputation_per_defeat: None,
                fame_per_defeat: None,
                armor_reduction_per_defeat: None,
            }])),
            DeferredPending::FreeExplores(2),
            DeferredPending::SavageHarvesting,
        ];

        for variant in &variants {
            let bytes = serde_json::to_vec(variant)
                .unwrap_or_else(|err| panic!("failed to serialize {variant:?}: {err}"));
            let round_tripped: DeferredPending = serde_json::from_slice(&bytes)
                .unwrap_or_else(|err| panic!("failed to deserialize {variant:?}: {err}"));
            assert_eq!(
                std::mem::discriminant(variant),
                std::mem::discriminant(&round_tripped)
            );
        }
    }
}
