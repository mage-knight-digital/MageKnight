//! Card effect types — discriminated union for all card/skill/unit effects.
//!
//! In the TS codebase, effects are a large union of ~100+ types. For Phase 1,
//! we define the effect type enum (discriminants) and a placeholder `CardEffect`
//! that will be fleshed out as we implement effect resolution in mk-engine.

use serde::{Deserialize, Serialize};

use crate::enums::*;
use crate::ids::SkillId;
use crate::modifier::{ModifierDuration, ModifierEffect, ModifierScope};

// =============================================================================
// Effect Type Discriminants
// =============================================================================

/// All card effect type discriminants matching TS `EFFECT_*` constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectType {
    // === Core effects ===
    GainMove,
    GainInfluence,
    GainAttack,
    GainBlock,
    GainHealing,
    GainMana,
    DrawCards,
    ApplyModifier,
    Noop,

    // === Compound/structural ===
    Compound,
    Choice,
    Conditional,
    Scaling,

    // === Rewards ===
    ChangeReputation,
    GainFame,
    GainCrystal,
    ConvertManaToCrystal,
    CrystallizeColor,

    // === Card manipulation ===
    CardBoost,
    ResolveBoostTarget,

    // === Unit effects ===
    ReadyUnit,
    ResolveReadyUnitTarget,
    ReadyAllUnits,
    ReadyUnitsForInfluence,
    ResolveReadyUnitForInfluence,
    ReadyUnitsBudget,
    ResolveReadyUnitBudget,
    HealUnit,
    HealAllUnits,
    WoundActivatingUnit,

    // === Mana draw ===
    ManaDrawPowered,
    ManaDrawPickDie,
    ManaDrawSetColor,

    // === Costs ===
    TakeWound,
    DiscardCard,
    DiscardWounds,
    DiscardCost,
    DiscardForAttack,
    DiscardCardsForAttack,
    DiscardForBonus,
    DiscardForCrystal,
    PayMana,

    // === Combat targeting ===
    SelectCombatEnemy,
    ResolveCombatEnemyTarget,

    // === Skill effects ===
    RevealTiles,
    PlaceSkillInCenter,
    GrantWoundImmunity,
    PolarizeMana,
    InvocationResolve,

    // === Krang Curse ===
    KrangCurse,
    ResolveKrangCurseTarget,
    ResolveKrangCurseAttackIndex,
    ApplyKrangCurseAttack,
    ApplyKrangCurseArmor,

    // === Fame tracking ===
    FamePerEnemyDefeated,
    TrackAttackDefeatFame,
    AttackWithDefeatBonus,

    // === Recruitment ===
    ApplyRecruitDiscount,
    ApplyRecruitmentBonus,
    ApplyInteractionBonus,
    FreeRecruit,
    ResolveFreeRecruitTarget,

    // === Energy Flow ===
    EnergyFlow,
    ResolveEnergyFlowTarget,

    // === Cure/Disease ===
    Cure,
    Disease,

    // === Scout ===
    ScoutPeek,

    // === Altem Mages ===
    AltemMagesColdFire,

    // === Pure Magic / Mana Bolt ===
    PureMagic,
    ManaBolt,

    // === Mana manipulation spells ===
    ManaMeltdown,
    ResolveManaRadianceColor,
    ManaRadiance,
    ResolveManaRadianceColor2,
    ManaClaim,
    ResolveManaClaimDie,
    ResolveManaClaimMode,
    ManaCurse,

    // === Sacrifice ===
    Sacrifice,
    ResolveSacrifice,

    // === Call to Arms ===
    CallToArms,
    ResolveCallToArmsUnit,
    ResolveCallToArmsAbility,

    // === Mind Read/Steal ===
    MindRead,
    ResolveMindReadColor,
    MindSteal,
    ResolveMindStealColor,
    ResolveMindStealSelection,

    // === Decompose / Training / Book of Wisdom ===
    Decompose,
    Training,
    BookOfWisdom,
    MaximalEffect,

    // === Magic Talent ===
    MagicTalentBasic,
    ResolveMagicTalentSpell,
    MagicTalentPowered,
    ResolveMagicTalentGain,
    ResolveMagicTalentSpellMana,

    // === Banner effects ===
    ActivateBannerProtection,
    ApplyLearningDiscount,

    // === Crystal effects ===
    CrystalMasteryBasic,
    CrystalMasteryPowered,
    PowerOfCrystalsBasic,
    PowerOfCrystalsPowered,

    // === Possess/Charm ===
    PossessEnemy,
    ResolvePossessEnemy,

    // === Mana Storm ===
    ManaStormBasic,
    ManaStormSelectDie,
    ManaStormPowered,

    // === Source Opening ===
    SourceOpeningReroll,
    SourceOpeningSelectDie,

    // === Horn of Wrath ===
    RollDieForWound,

    // === Endless Gem Pouch ===
    RollForCrystals,

    // === Shapeshift ===
    ShapeshiftResolve,
    GainAttackBowResolved,

    // === Blood of Ancients ===
    BloodOfAncientsBasic,
    ResolveBloodBasicSelectAa,
    ResolveBloodBasicGainAa,
    BloodOfAncientsPowered,
    ResolveBloodPoweredWound,
    ResolveBloodPoweredUseAa,

    // === Hand Limit ===
    HandLimitBonus,

    // === Tome of All Spells ===
    TomeOfAllSpells,
    ResolveTomeSpell,

    // === Circlet of Proficiency ===
    CircletOfProficiencyBasic,
    ResolveCircletBasicSkill,
    CircletOfProficiencyPowered,
    ResolveCircletPoweredSkill,

    // === Mysterious Box ===
    MysteriousBox,
    ResolveMysteriousBoxUse,

    // === Wings of Night ===
    WingsOfNight,
    ResolveWingsOfNightTarget,

    // === Know Your Prey ===
    KnowYourPreySelectEnemy,
    KnowYourPreySelectOption,
    KnowYourPreyApply,

    // === Peaceful Moment ===
    PeacefulMomentAction,
    PeacefulMomentConvert,
    PeacefulMomentHeal,
    PeacefulMomentRefresh,

    // === Select Unit for Modifier ===
    SelectUnitForModifier,
    ResolveUnitModifierTarget,

    // === Spell Forge ===
    SpellForgeBasic,
    SpellForgePowered,
    ResolveSpellForgeCrystal,

    // === Rush of Adrenaline ===
    RushOfAdrenaline,

    // === Dodge and Weave ===
    DodgeAndWeave,

    // === Puppet Master ===
    PuppetMasterKeep,
    PuppetMasterExpend,

    // === Resolve Mana Meltdown ===
    ResolveManaMeltdownChoice,

    // === Shield Bash ===
    ShieldBash,

    // === Druidic Staff ===
    DruidicStaffBasic,
    DruidicStaffPowered,
    ResolveDruidicStaffDiscard,

    // === PvP Phase Skip ===
    SkipBlockAndDamage,
}

// =============================================================================
// Condition Types (for ConditionalEffect)
// =============================================================================

/// Conditions evaluated at effect resolution time.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectCondition {
    InPhase { phases: Vec<CombatPhase> },
    TimeOfDay { time: TimeOfDay },
    OnTerrain { terrain: Vec<Terrain> },
    InCombat,
    BlockedSuccessfully,
    EnemyDefeatedThisCombat,
    ManaUsedThisTurn { color: Option<ManaColor> },
    HasWoundsInHand,
    NoUnitRecruitedThisTurn,
    LowestFame,
    IsNightOrUnderground,
    InInteraction,
    AtFortifiedSite,
    AtMagicalGlade,
    InPvpCombat,
}

// =============================================================================
// Scaling Factors (for ScalingEffect)
// =============================================================================

/// Unit filter for scaling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitFilter {
    pub wounded: Option<bool>,
    pub max_level: Option<u8>,
    pub state: Option<UnitState>,
}

/// What a scaling effect counts to determine its bonus.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScalingFactor {
    PerEnemy,
    PerWoundInHand,
    PerWoundThisCombat,
    PerUnit { filter: Option<UnitFilter> },
    PerCrystalColor,
    PerCompleteCrystalSet,
    PerEmptyCommandToken,
    PerWoundTotal,
    PerEnemyBlocked,
    PerOpponentAttackMana,
}

// =============================================================================
// CardEffect — the full effect union (shell for Phase 1)
// =============================================================================

/// A card effect. In Phase 1 this is a thin shell; full variant data
/// will be added as we implement effect resolution in mk-engine.
///
/// For now, the most common effect shapes are represented. Complex effects
/// that reference other effects (Compound, Choice, Conditional, Scaling)
/// use `Box<[CardEffect]>` for the sub-effects.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CardEffect {
    // === Core value effects ===
    GainMove {
        amount: u32,
    },
    GainInfluence {
        amount: u32,
    },
    GainAttack {
        amount: u32,
        #[serde(rename = "combatType")]
        combat_type: CombatType,
        element: Element,
    },
    GainBlock {
        amount: u32,
        element: Element,
    },
    GainHealing {
        amount: u32,
    },
    GainMana {
        color: ManaColor,
        amount: u32,
    },
    DrawCards {
        count: u32,
    },
    GainFame {
        amount: u32,
    },
    ChangeReputation {
        amount: i32,
    },
    GainCrystal {
        color: Option<BasicManaColor>,
    },
    TakeWound,
    ThrowAwayWoundFromDiscard,
    Noop,
    /// Schedule an effect to run during the player's end-turn processing.
    ScheduleEndTurn {
        effect: CardEndTurnEffect,
    },

    // === Multi-step / cost effects ===
    ConvertManaToCrystal,
    CardBoost {
        bonus: u32,
    },
    ManaDrawPowered {
        dice_count: u32,
        tokens_per_die: u32,
    },
    DiscardCost {
        count: u32,
        filter_wounds: bool,
        /// When true, only wound cards are eligible (inverts filter_wounds).
        #[serde(default)]
        wounds_only: bool,
        then_effect: Box<CardEffect>,
    },
    ApplyModifier {
        effect: ModifierEffect,
        duration: ModifierDuration,
        scope: ModifierScope,
    },
    HandLimitBonus {
        bonus: u32,
    },
    ReadyUnit {
        max_level: u8,
    },
    HealUnit {
        max_level: u8,
    },
    AttackWithDefeatBonus {
        amount: u32,
        #[serde(rename = "combatType")]
        combat_type: CombatType,
        element: Element,
        reputation_per_defeat: i32,
        fame_per_defeat: u32,
        armor_reduction_per_defeat: u32,
    },
    DiscardForBonus {
        choice_options: Vec<CardEffect>,
        bonus_per_card: u32,
        max_discards: u32,
        discard_filter: DiscardForBonusFilter,
    },
    /// Decompose: discard an action card, gain crystals based on card color.
    /// Basic: gain 2 crystals of matching color. Powered: gain 1 of each non-matching.
    Decompose {
        mode: crate::pending::EffectMode,
    },
    /// Training: discard a non-wound action card, gain an AA of matching color from offer.
    /// Basic: gained AA goes to discard. Powered: gained AA goes to hand.
    Training {
        mode: crate::pending::EffectMode,
    },
    /// Maximal Effect: choose a non-wound action card, multiply its basic/powered effect.
    /// Basic: multiply by 3. Powered: multiply by 2 (uses powered effect).
    MaximalEffect {
        mode: crate::pending::EffectMode,
    },
    /// Discard or throw away an action card for a color-based attack.
    /// `attacks_by_color` maps each card color to the attack effect.
    DiscardForAttack {
        attacks_by_color: Vec<(BasicManaColor, CardEffect)>,
        #[serde(default)]
        destination: HandCardDestination,
    },
    /// Discard any number (0..N) of non-Wound cards for a single combined attack.
    DiscardCardsForAttack {
        attack_per_card: u32,
        combat_type: CombatType,
        element: Element,
    },
    /// Pure Magic: pay a mana token, gain an effect based on its color.
    /// Green→Move, White→Influence, Blue→Block, Red→Attack.
    PureMagic {
        amount: u32,
    },

    // === Structural effects ===
    Compound {
        effects: Vec<CardEffect>,
    },
    Choice {
        options: Vec<CardEffect>,
    },
    Conditional {
        condition: EffectCondition,
        then_effect: Box<CardEffect>,
        else_effect: Option<Box<CardEffect>>,
    },
    Scaling {
        factor: ScalingFactor,
        base_effect: Box<CardEffect>,
        /// Per-count bonus added (default 1).
        bonus_per_count: Option<u32>,
        /// Cap the scaled result at this value.
        maximum: Option<u32>,
    },

    /// Select a combat enemy and apply template effects.
    /// Used by cards like ice_shield, chill, tremor, expose, whirlwind.
    SelectCombatEnemy {
        template: crate::pending::SelectEnemyTemplate,
    },

    /// Cure: Heal `amount`, draw 1 card per Wound healed from hand this turn, and ready each Unit healed this turn.
    Cure {
        amount: u32,
    },
    /// Disease: set armor to 1 for all fully-blocked enemies in combat.
    Disease,

    /// Energy Flow / Energy Steal: ready a spent unit (any level); if you do, optionally spend
    /// one ready unit in each other active player's unit area (level <= II, or <= III when `heal`
    /// is true). When `heal` is true, also heal one wound on the readied unit if wounded.
    EnergyFlow {
        heal: bool,
    },
    /// Mana Bolt: pay 1 mana token → attack based on color.
    /// Blue=Melee Ice base, Red=Melee ColdFire base-1, White=Ranged Ice base-2, Green=Siege Ice base-3.
    ManaBolt {
        base_value: u32,
    },
    /// Discard a non-wound card from hand → gain crystal of card's color.
    DiscardForCrystal {
        optional: bool,
    },
    /// Sacrifice (Offering powered): choose crystal pair combo → convert to tokens + attack per pair.
    Sacrifice,
    /// Mana Claim: select unclaimed basic-color die, choose burst (3 tokens) or sustained (1/turn).
    ManaClaim {
        with_curse: bool,
    },

    // === Advanced Action effects ===

    /// Force of Nature basic: select a unit, grant it a modifier.
    SelectUnitForModifier {
        modifier: ModifierEffect,
        duration: ModifierDuration,
    },
    /// Song of Wind powered: Move 2 + terrain reductions + optional blue mana for lake cost 0.
    /// `move_boost` applies a flat `CardBoost` bonus (Concentration `+2`, Will Focus `+3`).
    SongOfWindPowered {
        #[serde(default, skip_serializing_if = "crate::state::is_zero_u32")]
        move_boost: u32,
    },
    /// Rush of Adrenaline: retroactive wound draw + modifier for future wounds.
    RushOfAdrenaline {
        mode: crate::pending::EffectMode,
    },
    /// Dodge and Weave: reduce one enemy attack by 2 (basic) or 4 / two attacks by 2 (powered),
    /// and gain conditional Melee Attack 1 (basic) or 2 (powered) in the Attack phase if no
    /// wounds were added to hand in previous combat phases.
    DodgeAndWeave {
        mode: crate::pending::EffectMode,
    },
    /// Power of Crystals basic: gain crystal of a color you do not own yet.
    PowerOfCrystalsBasic,
    /// Power of Crystals powered: independent base + per-set choices of Move/Heal/Draw.
    /// `move_boost` applies a flat `CardBoost` bonus (Concentration `+2`, Will Focus `+3`)
    /// to the base Move option only.
    PowerOfCrystalsPowered {
        #[serde(default, skip_serializing_if = "crate::state::is_zero_u32")]
        move_boost: u32,
    },
    /// Crystal Mastery basic: gain crystal of a color you already own (below cap).
    CrystalMasteryBasic,
    /// Crystal Mastery powered: set flag for end-of-turn crystal return.
    CrystalMasteryPowered,
    /// Mana Storm basic: select basic-color source die → gain crystal + reroll.
    ManaStormBasic,
    /// Mana Storm powered: reroll all dice + push rule overrides.
    ManaStormPowered,
    /// Spell Forge basic: choose spell from offer → gain crystal of its color.
    SpellForgeBasic,
    /// Spell Forge powered: choose 2 spells from offer → gain crystal of each color.
    SpellForgePowered,
    /// Magic Talent basic: discard colored card → play matching spell from offer (pay mana).
    MagicTalentBasic,
    /// Magic Talent powered: pay mana → gain matching spell from offer to discard.
    MagicTalentPowered,
    /// Blood of Ancients basic: wound → pay mana → gain matching AA from offer.
    BloodOfAncientsBasic,
    /// Blood of Ancients powered: wound → select any AA → use its powered effect free.
    BloodOfAncientsPowered,
    /// Peaceful Moment action mode: gain influence + enter conversion loop.
    PeacefulMomentAction {
        influence: u32,
        allow_refresh: bool,
    },
    /// Peaceful Moment conversion loop (internal effect generated during resolution).
    PeacefulMomentConvert {
        influence_remaining: u32,
        allow_refresh: bool,
        refreshed: bool,
    },

    // === Spell effects (new) ===

    /// Mana Meltdown (basic: rivals lose 1 random crystal or take a Wound; caster may gain 1 lost)
    /// / Mana Radiance (powered: choose basic color; all active players take wounds per crystal, then caster gains 2).
    ManaMeltdown { powered: bool },
    /// Mind Read: basic/powered (solo: choose color → gain crystal).
    MindRead { powered: bool },
    /// Call to Arms: basic (borrow unit ability from offer).
    CallToArms,
    /// Free Recruit: recruit any unit from offer for free (Call to Arms powered).
    FreeRecruit,
    /// Wings of Night: iterative enemy targeting (skip attack, scaling move cost).
    WingsOfNight,
    /// Banner of Fear (powered): iterative enemy targeting (skip up to 3 attacks, 0 move cost).
    BannerOfFearPowered,
    /// Possess Enemy: target enemy → skip attack + gain melee attack equal to enemy's attack.
    PossessEnemy,
    /// Meditation: basic (random 2 cards from discard) / powered (choose 2 from discard).
    Meditation { powered: bool },
    /// Ready Units Budget: iteratively ready spent units up to total_levels.
    ReadyUnitsBudget { total_levels: u32 },
    /// Ready Units for Influence: iteratively ready spent units up to `max_level`
    /// by paying `cost_per_level * unit.level` Influence each. Always offers "Done".
    ReadyUnitsForInfluence {
        max_level: u8,
        cost_per_level: u32,
    },
    /// Grant wound immunity: next wound from enemy is ignored (Mist Form powered).
    GrantWoundImmunity,

    // === Artifact effects ===

    /// Ready all owned units (regardless of level).
    ReadyAllUnits,
    /// Heal all owned units completely.
    HealAllUnits,
    /// Activate Banner of Protection — flag for end-turn wound removal.
    ActivateBannerProtection,
    /// Apply FamePerEnemyDefeated tracking modifier (Sword of Justice).
    FamePerEnemyDefeated {
        amount: u32,
        /// If true, summoned enemies don't count.
        exclude_summoned: bool,
    },
    /// Roll N dice; for each black/red result, take a wound (Horn of Wrath basic & powered).
    RollDieForWound {
        die_count: u32,
    },
    /// Roll N dice; gain crystal matching each die color (Endless Gem Pouch basic).
    /// Black → fame +1 instead of crystal.
    RollForCrystals {
        die_count: u32,
    },
    /// Book of Wisdom: discard action card → gain same-color AA (basic) or spell+crystal (powered).
    BookOfWisdom {
        mode: crate::pending::EffectMode,
    },
    /// Tome of All Spells: discard card → use matching-color spell from offer.
    TomeOfAllSpells {
        mode: crate::pending::EffectMode,
    },
    /// Circlet of Proficiency basic: use non-interactive skill from offer (one-time).
    CircletOfProficiencyBasic,
    /// Circlet of Proficiency basic: resolve one borrowed execution of a skill.
    ResolveCircletBasicSkill {
        skill_id: SkillId,
    },
    /// Circlet of Proficiency powered: acquire skill permanently.
    CircletOfProficiencyPowered,
    /// Mysterious Box: reveal top artifact, use as that artifact's basic effect.
    MysteriousBox,
    /// Druidic Staff basic: discard card → effect based on card color.
    DruidicStaffBasic,
    /// Druidic Staff white effect: move 0, 1, or 2 revealed spaces to a safe space at 0 move cost.
    DruidicStaffMove,
    /// Druidic Staff powered: choose two of the four color options.
    DruidicStaffPowered,

    /// BowAttackTransformation resolved: apply the chosen attack (doubled or converted).
    GainAttackBowResolved {
        amount: u32,
        #[serde(rename = "combatType")]
        combat_type: CombatType,
        element: Element,
    },

    /// Select a revealed hex on the map to reduce its move cost for the turn.
    SelectHexForCostReduction {
        reduction: i32,
        minimum_cost: u32,
    },
    /// Select a passable terrain type to reduce its move cost for the turn.
    SelectTerrainForCostReduction {
        reduction: i32,
        minimum_cost: u32,
    },

    /// PvP phase-skip effect: cancel the current attack (skip Block and Damage phases).
    SkipBlockAndDamage,

    /// Block equal to the unmodified move cost of the player's current space
    /// (5 on Mountain, 2 on Lake; Fire Block by day, Ice Block by night), plus any `CardBoost` bonus.
    TerrainBasedBlock {
        #[serde(default)]
        bonus: u32,
    },

    /// Catch-all for effect types not yet fully modeled.
    /// Stores the effect type discriminant for routing.
    Other {
        effect_type: EffectType,
    },
}

/// A card effect that runs during end-turn processing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CardEndTurnEffect {
    /// Optionally discard an eligible card from hand to return the source card from play to hand.
    OfferDiscardReclaim { allow_wounds: bool },
    /// Optionally move the source card from play to the deck.
    OfferDeckPlacement {
        destination: CardDeckPosition,
        /// Preserve card rules that require an existing deck before placement.
        requires_non_empty_deck: bool,
    },
}

/// Position at which an end-turn effect places a card in the deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardDeckPosition {
    Top,
    Bottom,
}

/// A scheduled card effect waiting for its timing point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledCardEffect {
    pub source_card_id: crate::ids::CardId,
    pub effect: CardEndTurnEffect,
}

impl CardEffect {
    /// Short human-readable description of this effect for event narration.
    ///
    /// Returns `None` for complex effects that don't have a concise description.
    pub fn describe(&self) -> Option<String> {
        match self {
            CardEffect::GainMove { amount } => Some(format!("Move {amount}")),
            CardEffect::GainInfluence { amount } => Some(format!("Influence {amount}")),
            CardEffect::GainAttack { amount, element, combat_type } => {
                let combat = match combat_type {
                    CombatType::Melee => "",
                    CombatType::Ranged => "Ranged ",
                    CombatType::Siege => "Siege ",
                };
                let elem = match element {
                    Element::Physical => "",
                    Element::Fire => " Fire",
                    Element::Ice => " Ice",
                    Element::ColdFire => " ColdFire",
                };
                Some(format!("{combat}Attack {amount}{elem}"))
            }
            CardEffect::GainBlock { amount, element } => {
                let elem = match element {
                    Element::Physical => "",
                    Element::Fire => " Fire",
                    Element::Ice => " Ice",
                    Element::ColdFire => " ColdFire",
                };
                Some(format!("Block {amount}{elem}"))
            }
            CardEffect::GainHealing { amount } => Some(format!("Healing {amount}")),
            CardEffect::GainMana { color, amount } => {
                let color_name = match color {
                    ManaColor::White => "White",
                    ManaColor::Red => "Red",
                    ManaColor::Blue => "Blue",
                    ManaColor::Green => "Green",
                    ManaColor::Gold => "Gold",
                    ManaColor::Black => "Black",
                };
                Some(format!("{color_name} Mana {amount}"))
            }
            CardEffect::DrawCards { count } => Some(format!("Draw {count}")),
            CardEffect::GainFame { amount } => Some(format!("Fame {amount}")),
            CardEffect::ChangeReputation { amount } => {
                if *amount >= 0 { Some(format!("Reputation +{amount}")) }
                else { Some(format!("Reputation {amount}")) }
            }
            CardEffect::GainCrystal { color } => {
                match color {
                    Some(c) => Some(format!("{:?} Crystal", c)),
                    None => Some("Crystal (any color)".to_string()),
                }
            }
            CardEffect::TakeWound => Some("Take wound".to_string()),
            CardEffect::ThrowAwayWoundFromDiscard => {
                Some("Throw away a Wound from discard".to_string())
            }
            CardEffect::ReadyUnit { .. } => Some("Ready unit".to_string()),
            CardEffect::HealUnit { .. } => Some("Heal unit".to_string()),
            CardEffect::Cure { amount } => {
                if *amount == 1 { Some("Cure 1 wound".to_string()) }
                else { Some(format!("Cure up to {amount} wounds")) }
            }
            CardEffect::CardBoost { bonus } => Some(format!("Card +{bonus}")),
            CardEffect::HandLimitBonus { bonus } => Some(format!("Hand Limit +{bonus}")),
            CardEffect::ConvertManaToCrystal => Some("Crystallize mana".to_string()),
            CardEffect::Training { .. } => Some("Train unit".to_string()),
            CardEffect::Decompose { .. } => Some("Decompose card".to_string()),
            CardEffect::EnergyFlow { heal } => {
                if *heal { Some("Ready & heal unit".to_string()) }
                else { Some("Ready unit".to_string()) }
            }
            CardEffect::PureMagic { amount } => Some(format!("Pure Magic ({amount})")),
            CardEffect::ManaDrawPowered { dice_count, tokens_per_die } => {
                let die_word = if *dice_count == 1 { "die" } else { "dice" };
                let token_word = if *tokens_per_die == 1 { "token" } else { "tokens" };
                Some(format!(
                    "Mana Draw ({dice_count} {die_word}, {tokens_per_die} {token_word} each)"
                ))
            }
            CardEffect::DiscardCost {
                wounds_only,
                then_effect,
                ..
            } => {
                let prefix = if *wounds_only {
                    "Discard Wound"
                } else {
                    "Discard card"
                };
                Some(match then_effect.describe() {
                    Some(d) => format!("{prefix} → {d}"),
                    None => prefix.to_string(),
                })
            }
            CardEffect::DiscardForBonus { .. } => Some("Discard cards for bonus".to_string()),
            CardEffect::MaximalEffect { .. } => Some("Maximal Effect".to_string()),
            CardEffect::DiscardForAttack { destination, .. } => Some(
                match destination {
                    HandCardDestination::Discard => "Discard card for attack",
                    HandCardDestination::Removed => "Throw away card for attack",
                }
                .to_string(),
            ),
            CardEffect::DiscardCardsForAttack { .. } => Some("Discard cards for attack".to_string()),
            CardEffect::SelectCombatEnemy { template } => {
                let mut parts = Vec::new();
                if template.skip_attack {
                    parts.push("Skip enemy attack".to_string());
                }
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
                    let fortified = match template.fortified_armor_change {
                        Some(fortified) => format!("/{fortified} if fortified"),
                        None => String::new(),
                    };
                    let mut qualifiers = vec![format!("min {}", template.armor_minimum)];
                    if template.exclude_arcane_immune {
                        qualifiers.push("not Arcane Immune".to_string());
                    }
                    parts.push(format!(
                        "Enemy Armor {}{fortified}{per_res} ({})",
                        template.armor_change,
                        qualifiers.join(", ")
                    ));
                }
                if parts.is_empty() {
                    Some("Target enemy".to_string())
                } else {
                    Some(parts.join(", "))
                }
            }
            CardEffect::SkipBlockAndDamage => {
                Some("Cancel attack (skip Block and Damage)".to_string())
            }
            CardEffect::ManaBolt { base_value } => Some(format!("Mana Bolt (base {base_value})")),
            CardEffect::ManaClaim { with_curse } => Some(if *with_curse {
                "Mana Claim + Curse".to_string()
            } else {
                "Mana Claim".to_string()
            }),
            CardEffect::SelectUnitForModifier { .. } => Some("Enhance unit".to_string()),
            CardEffect::SongOfWindPowered { move_boost } => {
                Some(format!("Move {}, terrain reductions", 2 + move_boost))
            }
            CardEffect::RushOfAdrenaline { .. } => Some("Rush of Adrenaline".to_string()),
            CardEffect::DodgeAndWeave { .. } => Some("Dodge and Weave".to_string()),
            CardEffect::PowerOfCrystalsBasic => Some("Gain crystal".to_string()),
            CardEffect::PowerOfCrystalsPowered { .. } => Some("Crystal set bonus".to_string()),
            CardEffect::CrystalMasteryBasic => Some("Gain owned crystal".to_string()),
            CardEffect::CrystalMasteryPowered => Some("Return spent crystals".to_string()),
            CardEffect::ManaStormBasic
            | CardEffect::ManaStormPowered
            | CardEffect::SpellForgeBasic
            | CardEffect::SpellForgePowered
            | CardEffect::MagicTalentBasic
            | CardEffect::MagicTalentPowered
            | CardEffect::BloodOfAncientsBasic
            | CardEffect::BloodOfAncientsPowered
            | CardEffect::PeacefulMomentAction { .. }
            | CardEffect::CallToArms
            | CardEffect::FreeRecruit
            | CardEffect::BookOfWisdom { .. }
            | CardEffect::TomeOfAllSpells { .. } => None,
            CardEffect::ManaMeltdown { powered } => Some(if *powered {
                "Mana Radiance".to_string()
            } else {
                "Mana Meltdown".to_string()
            }),
            CardEffect::MindRead { .. } => Some("Gain crystal".to_string()),
            CardEffect::WingsOfNight => Some("Skip enemy attacks".to_string()),
            CardEffect::BannerOfFearPowered => {
                Some("Up to 3 enemies do not attack this combat".to_string())
            }
            CardEffect::PossessEnemy => Some("Possess enemy".to_string()),
            CardEffect::Meditation { .. } => Some("Reclaim 2 cards from discard".to_string()),
            CardEffect::GrantWoundImmunity => Some("Wound immunity".to_string()),
            CardEffect::ReadyAllUnits => Some("Ready all units".to_string()),
            CardEffect::HealAllUnits => Some("Heal all units".to_string()),
            CardEffect::ActivateBannerProtection => Some("Banner of Protection".to_string()),
            CardEffect::FamePerEnemyDefeated { amount, .. } => {
                Some(format!("+{amount} Fame per defeat"))
            }
            CardEffect::RollDieForWound { die_count } => {
                let die_word = if *die_count == 1 { "die" } else { "dice" };
                Some(format!("Roll {die_count} {die_word} for wounds"))
            }
            CardEffect::CircletOfProficiencyBasic => Some("Use offer skill".to_string()),
            CardEffect::ResolveCircletBasicSkill { skill_id } => {
                Some(format!("Use {}", skill_id.as_str()))
            }
            CardEffect::CircletOfProficiencyPowered => Some("Gain offer skill".to_string()),
            CardEffect::MysteriousBox => Some("Mysterious Box".to_string()),
            CardEffect::DruidicStaffBasic => Some("Druidic Staff".to_string()),
            CardEffect::DruidicStaffMove => {
                Some("Move up to 2 revealed spaces (safe space)".to_string())
            }
            CardEffect::DruidicStaffPowered => Some("Druidic Staff (choose two)".to_string()),
            CardEffect::GainAttackBowResolved { amount, element, combat_type } => {
                let combat = match combat_type {
                    CombatType::Melee => "",
                    CombatType::Ranged => "Ranged ",
                    CombatType::Siege => "Siege ",
                };
                let elem = match element {
                    Element::Physical => "",
                    Element::Fire => " Fire",
                    Element::Ice => " Ice",
                    Element::ColdFire => " ColdFire",
                };
                Some(format!("{combat}Attack {amount}{elem}"))
            }
            CardEffect::ScheduleEndTurn { effect } => Some(match effect {
                CardEndTurnEffect::OfferDiscardReclaim { .. } => "Discard a hand card to reclaim this card at end of turn".to_string(),
                CardEndTurnEffect::OfferDeckPlacement { .. } => "Place card on deck at end of turn".to_string(),
            }),
            CardEffect::Disease => Some("Disease (set armor to 1)".to_string()),
            CardEffect::DiscardForCrystal { .. } => Some("Discard for crystal".to_string()),
            CardEffect::Sacrifice => Some("Sacrifice crystals".to_string()),
            CardEffect::AttackWithDefeatBonus { amount, element, combat_type, .. } => {
                let combat = match combat_type {
                    CombatType::Melee => "",
                    CombatType::Ranged => "Ranged ",
                    CombatType::Siege => "Siege ",
                };
                let elem = match element {
                    Element::Physical => "",
                    Element::Fire => " Fire",
                    Element::Ice => " Ice",
                    Element::ColdFire => " ColdFire",
                };
                Some(format!("{combat}Attack {amount}{elem} (with bonus)"))
            }
            CardEffect::ReadyUnitsBudget { total_levels } => {
                Some(format!("Ready units (up to {total_levels} levels)"))
            }
            CardEffect::ReadyUnitsForInfluence {
                max_level,
                cost_per_level,
            } => Some(format!(
                "Ready units (up to level {max_level}, {cost_per_level} Influence/level)"
            )),
            CardEffect::RollForCrystals { .. } => Some("Roll for crystals".to_string()),
            CardEffect::ApplyModifier { effect, .. } => effect.describe(),
            CardEffect::Noop => None,
            CardEffect::Compound { effects } => {
                let descs: Vec<String> = effects
                    .iter()
                    .filter_map(|child| {
                        let text = child.describe()?;
                        if matches!(child, CardEffect::Choice { options } if options.len() > 1) {
                            Some(format!("({text})"))
                        } else {
                            Some(text)
                        }
                    })
                    .collect();
                if descs.is_empty() { None } else { Some(descs.join(", ")) }
            }
            CardEffect::Choice { options } => {
                let descs: Vec<String> = options.iter().filter_map(|e| e.describe()).collect();
                if descs.is_empty() { None } else { Some(descs.join(" OR ")) }
            }
            CardEffect::Conditional {
                condition,
                then_effect,
                else_effect,
            } => {
                let then_desc = then_effect.describe()?;
                let else_desc = else_effect.as_deref().and_then(CardEffect::describe);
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
                                Some(alt) => format!(
                                    "{alt} (Ranged/Siege phase) or {then_desc} (Attack phase)"
                                ),
                                None => format!("{then_desc} (Attack phase)"),
                            })
                        } else {
                            Some(then_desc)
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
                    _ => Some(then_desc),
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
                    ScalingFactor::PerCrystalColor => "crystal color",
                    ScalingFactor::PerUnit { filter } => match filter {
                        Some(UnitFilter {
                            wounded: Some(false),
                            state: Some(UnitState::Ready),
                            ..
                        }) => "Ready unwounded unit",
                        _ => "unit",
                    },
                    _ => return base_effect.describe(),
                };
                Some(match maximum {
                    Some(max) => format!("{stat} {per} per {factor_desc} (max {max})"),
                    None => format!("{stat} {per} per {factor_desc}"),
                })
            }
            CardEffect::SelectHexForCostReduction {
                reduction,
                minimum_cost,
            } => Some(format!(
                "Reduce 1 hex move cost by {} (min {minimum_cost})",
                -*reduction
            )),
            CardEffect::SelectTerrainForCostReduction {
                reduction,
                minimum_cost,
            } => Some(format!(
                "Reduce 1 terrain move cost by {} (min {minimum_cost})",
                -*reduction
            )),
            CardEffect::TerrainBasedBlock { bonus } => Some(if *bonus == 0 {
                "Block (terrain cost)".to_string()
            } else {
                format!("Block (terrain cost + {bonus})")
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_effect_compound() {
        let effect = CardEffect::Compound {
            effects: vec![
                CardEffect::GainMove { amount: 2 },
                CardEffect::GainInfluence { amount: 3 },
            ],
        };
        match effect {
            CardEffect::Compound { effects } => assert_eq!(effects.len(), 2),
            _ => panic!("Expected Compound"),
        }
    }

    #[test]
    fn card_effect_conditional() {
        let effect = CardEffect::Conditional {
            condition: EffectCondition::InCombat,
            then_effect: Box::new(CardEffect::GainAttack {
                amount: 3,
                combat_type: CombatType::Melee,
                element: Element::Physical,
            }),
            else_effect: Some(Box::new(CardEffect::GainMove { amount: 2 })),
        };
        match effect {
            CardEffect::Conditional { condition, .. } => {
                assert!(matches!(condition, EffectCondition::InCombat));
            }
            _ => panic!("Expected Conditional"),
        }
    }

    #[test]
    fn effect_type_count() {
        // Smoke test: ensure the enum has many variants (TS has 100+)
        let _types = [
            EffectType::GainMove,
            EffectType::PuppetMasterExpend,
            EffectType::RushOfAdrenaline,
        ];
    }

    #[test]
    fn describe_consolidates_compound_conditional_scaling_enemy_and_discard() {
        let compound = CardEffect::Compound {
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
        };
        assert_eq!(
            compound.describe().as_deref(),
            Some("Red Crystal, (Red Mana 1 OR Black Mana 1)")
        );

        let conditional = CardEffect::Conditional {
            condition: EffectCondition::IsNightOrUnderground,
            then_effect: Box::new(CardEffect::GainMove { amount: 2 }),
            else_effect: Some(Box::new(CardEffect::GainMove { amount: 1 })),
        };
        assert_eq!(
            conditional.describe().as_deref(),
            Some("Move 1 (Day) or Move 2 (Night/Underground)")
        );

        let scaling = CardEffect::Scaling {
            factor: ScalingFactor::PerUnit {
                filter: Some(UnitFilter {
                    wounded: Some(false),
                    state: Some(UnitState::Ready),
                    max_level: None,
                }),
            },
            base_effect: Box::new(CardEffect::GainMove { amount: 0 }),
            bonus_per_count: Some(1),
            maximum: Some(3),
        };
        assert_eq!(
            scaling.describe().as_deref(),
            Some("Move 1 per Ready unwounded unit (max 3)")
        );

        let enemy_debuff = CardEffect::SelectCombatEnemy {
            template: crate::pending::SelectEnemyTemplate {
                armor_change: -1,
                armor_per_resistance: true,
                armor_minimum: 1,
                exclude_arcane_immune: true,
                ..crate::pending::SelectEnemyTemplate::new()
            },
        };
        assert_eq!(
            enemy_debuff.describe().as_deref(),
            Some("Enemy Armor -1 per resistance (min 1, not Arcane Immune)")
        );
        assert_eq!(
            CardEffect::SelectCombatEnemy {
                template: crate::pending::SelectEnemyTemplate {
                    armor_change: -3,
                    armor_minimum: 1,
                    fortified_armor_change: Some(-6),
                    ..crate::pending::SelectEnemyTemplate::new()
                },
            }
            .describe()
            .as_deref(),
            Some("Enemy Armor -3/-6 if fortified (min 1)")
        );
        assert_eq!(
            CardEffect::SelectCombatEnemy {
                template: crate::pending::SelectEnemyTemplate {
                    exclude_arcane_immune: true,
                    skip_attack: true,
                    armor_change: -4,
                    armor_minimum: 1,
                    ..crate::pending::SelectEnemyTemplate::new()
                },
            }
            .describe()
            .as_deref(),
            Some("Skip enemy attack, Enemy Armor -4 (min 1, not Arcane Immune)")
        );
        assert_eq!(
            CardEffect::SelectCombatEnemy {
                template: crate::pending::SelectEnemyTemplate {
                    skip_attack: true,
                    ..crate::pending::SelectEnemyTemplate::new()
                },
            }
            .describe()
            .as_deref(),
            Some("Skip enemy attack")
        );
        assert_eq!(
            CardEffect::SelectCombatEnemy {
                template: crate::pending::SelectEnemyTemplate::new(),
            }
            .describe()
            .as_deref(),
            Some("Target enemy")
        );

        let discard_wound = CardEffect::DiscardCost {
            count: 1,
            filter_wounds: false,
            wounds_only: true,
            then_effect: Box::new(CardEffect::DrawCards { count: 1 }),
        };
        assert_eq!(
            discard_wound.describe().as_deref(),
            Some("Discard Wound → Draw 1")
        );

        let discard_card_noop = CardEffect::DiscardCost {
            count: 1,
            filter_wounds: true,
            wounds_only: false,
            then_effect: Box::new(CardEffect::Noop),
        };
        assert_eq!(
            discard_card_noop.describe().as_deref(),
            Some("Discard card")
        );
    }

    #[test]
    fn song_of_wind_powered_describe_and_serde_wire_compat() {
        let base = CardEffect::SongOfWindPowered { move_boost: 0 };
        let conc = CardEffect::SongOfWindPowered { move_boost: 2 };
        let wf = CardEffect::SongOfWindPowered { move_boost: 3 };

        assert_eq!(base.describe().as_deref(), Some("Move 2, terrain reductions"));
        assert_eq!(conc.describe().as_deref(), Some("Move 4, terrain reductions"));
        assert_eq!(wf.describe().as_deref(), Some("Move 5, terrain reductions"));

        let base_json = serde_json::to_value(&base).unwrap();
        assert_eq!(base_json, serde_json::json!({ "type": "song_of_wind_powered" }));

        let legacy_roundtrip: CardEffect =
            serde_json::from_value(serde_json::json!({ "type": "song_of_wind_powered" })).unwrap();
        assert!(matches!(
            legacy_roundtrip,
            CardEffect::SongOfWindPowered { move_boost: 0 }
        ));

        let boosted_json = serde_json::to_value(&conc).unwrap();
        assert_eq!(
            boosted_json,
            serde_json::json!({ "type": "song_of_wind_powered", "move_boost": 2 })
        );
        let boosted_roundtrip: CardEffect = serde_json::from_value(boosted_json).unwrap();
        assert!(matches!(
            boosted_roundtrip,
            CardEffect::SongOfWindPowered { move_boost: 2 }
        ));
    }
}
