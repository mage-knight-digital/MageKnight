//! Shared, index-preserving descriptions of pending choices.

use mk_types::enums::{
    AttackElement, BasicManaColor, CombatType, Element, HandCardDestination, Hero, ManaColor,
};
use mk_types::hex::HexCoord;
use mk_types::ids::{CardId, EnemyId, SkillId, UnitId};
use mk_types::legal_action::{GhostlyAttackDecision, VolkareAttackDecision};
use mk_types::modifier::ShapeshiftTarget;
use mk_types::pending::{
    ActivePending, CardManaPayment, ChoiceResolution, EffectMode, KnowYourPreyApplyOption,
    PeacefulMomentOption, PolarizationSourceType, RegenerateManaSource, UnitAbilityChoiceOption,
};
use mk_types::state::{ElementalValues, GameState, PlayerState};

/// Typed unit-targeting action for a choice option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceUnitAction {
    Ready,
    Heal,
    Select,
    Disband,
    AssignBanner,
    AssignBannerOfCommand,
    ReadyWithBudget { remaining_levels: u32 },
    ReadyForInfluence { cost: u32 },
    OfferSelect,
    SpendRival { rival_hero: Hero, wounded: bool },
}

/// Typed enemy-targeting action for a choice option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceEnemyAction {
    Target,
    Curse,
    Possess,
    ReduceArmor,
    ReduceAttack,
}

/// Mode chosen for a Mysterious Box revealed artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MysteriousBoxOptionMode {
    Basic,
    Powered,
    Skip,
}

/// Typed card-targeting kind for a choice option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceCardTargetKind {
    Boost,
    DiscardThenContinue {
        destination: HandCardDestination,
    },
    ShapeshiftTransform,
    DiscardForCrystal,
    InvocationDiscard {
        is_wound: bool,
        mana_color: ManaColor,
    },
    BloodBasicAa,
    BloodPoweredAa,
    MagicTalentDiscard {
        color: BasicManaColor,
    },
    MagicTalentSpell {
        color: BasicManaColor,
        mode: EffectMode,
    },
    MagicTalentGain {
        color: BasicManaColor,
    },
    MysteriousBox {
        mode: MysteriousBoxOptionMode,
    },
    MindReadDiscard,
    MindSteal,
}

/// Typed mana/crystal color selection kind for a choice option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceManaColorKind {
    GainCrystal,
    ManaRadianceColor,
    SpendBasicMana,
    ManaStormDie(BasicManaColor),
    ManaClaimDie,
    ManaDrawDie,
    ManaClaimMode {
        is_burst: bool,
    },
    SpellForgeCrystal(BasicManaColor),
    PureMagicConsume,
    ManaBoltToken {
        combat_type: CombatType,
        element: AttackElement,
        amount: u32,
    },
    SacrificePair {
        color_b: BasicManaColor,
        combat_type: CombatType,
        element: AttackElement,
        amount_per_pair: u32,
        pair_count: u32,
    },
    RegenerateSource(RegenerateManaSource),
    ManaSourcePayment(CardManaPayment),
    Polarization {
        source_type: PolarizationSourceType,
        target_color: ManaColor,
        cannot_power_spells: bool,
    },
    /// The exact source paid for an Advanced Action of the option's color.
    BloodBasicMana(mk_types::legal_action::ManaSourceInfo),
    PayBlueForLake,
    RerollSourceDie,
    OrbOfTwilightFlip,
}

/// Typed skill-targeting action for a choice option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceSkillAction {
    SwapOut,
    Take,
}

/// Typed semantics of a single `ChoiceResolution` option at `choice_index`.
///
/// Shared between human-readable descriptions (`describe_choice_resolution`)
/// and RL feature extraction (`mk-features::action_encoder`) so target IDs,
/// `Done`/`Skip` offsets, mana colors, and option ordering stay in lockstep.
#[derive(Debug, Clone)]
pub enum ChoiceResolutionOptionSemantics {
    /// Sentinel option that ends an iterative choice loop (e.g., ReadyUnitsBudget,
    /// WingsOfNight, ForkedLightning, PeacefulMoment).
    Done,
    /// Sentinel option that declines an optional choice (e.g., DiscardForCrystal,
    /// SourceOpening, SecretWays/SongOfWind lake payment).
    Skip,
    /// Targets a player-owned or offered unit.
    UnitTarget {
        unit_id: UnitId,
        action: ChoiceUnitAction,
    },
    /// Peaceful Moment unit refresh/heal option (unit may be looked up by index).
    PeacefulMomentUnit {
        unit_id: Option<UnitId>,
        is_heal: bool,
    },
    /// Peaceful Moment wound-healing option.
    PeacefulMomentHealWound,
    /// Targets a combat enemy.
    EnemyTarget {
        instance_id: String,
        enemy_id: Option<EnemyId>,
        action: ChoiceEnemyAction,
    },
    /// Targets a card (in hand, offer, or revealed by Mysterious Box).
    CardTarget {
        card_id: CardId,
        kind: ChoiceCardTargetKind,
    },
    /// Selects a mana color, crystal color, die color, or payment source.
    ManaColorOption {
        color: ManaColor,
        kind: ChoiceManaColorKind,
    },
    /// Ritual of Pain wound discard count (0 = skip).
    RitualOfPainDiscard {
        wound_count: usize,
    },
    /// Blood of Ancients powered wound destination.
    BloodPoweredWoundDestination {
        to_discard: bool,
    },
    /// Curse mode: Attack -1 (`reduce_attack = true`) or Armor -1 (`false`).
    CurseMode {
        reduce_attack: bool,
    },
    /// Multi-attack enemy target index (`Curse` or `Nature's Vengeance`).
    EnemyAttackIndex {
        enemy_id: Option<EnemyId>,
        attack_index: usize,
        damage: Option<u32>,
        element: Option<Element>,
    },
    /// *Dodge and Weave* enemy attack (or PvP hero/unit contribution) target.
    DodgeAndWeaveTarget {
        target_id: String,
        enemy_id: Option<EnemyId>,
        attack_index: usize,
        damage: Option<u32>,
        element: Option<Element>,
    },
    /// Puppet Master mode selection (Keep vs Expend).
    PuppetMasterMode {
        is_keep: bool,
    },
    /// Puppet Master defeated/kept enemy token selection.
    PuppetMasterToken {
        name: String,
        enemy_id: EnemyId,
        attack: u32,
        armor: u32,
        is_keep: bool,
    },
    /// Puppet Master attack/block use mode.
    PuppetMasterUseMode {
        is_attack: bool,
        elements: ElementalValues,
    },
    /// Shapeshift target type selection.
    ShapeshiftType {
        target: ShapeshiftTarget,
        /// Unique transformed amount when all qualifying modes agree; `None` for type-only labels.
        amount: Option<u32>,
        /// Max qualifying transformed amount for RL scalar encoding.
        max_amount: u32,
        element: Option<Element>,
    },
    /// Know Your Prey attribute-stripping option.
    KnowYourPrey(KnowYourPreyApplyOption),
    /// Call to Arms borrowed ability: a slot of a unit in the Unit Offer.
    CallToArmsAbility {
        unit_id: UnitId,
        ability_index: usize,
    },
    /// Goldyx Flight destination hex selection.
    FlightDestination {
        coord: HexCoord,
        dq: i32,
        dr: i32,
        move_cost: u32,
    },
    /// Mystical Map tile slot selection.
    MysticalMapSlot {
        coord: HexCoord,
        dq: i32,
        dr: i32,
    },
    /// Targets a skill (e.g. Tome of Relearning swap-out or take).
    SkillTarget {
        skill_id: SkillId,
        action: ChoiceSkillAction,
    },
    /// Choice whose semantics live solely in `PendingChoice::options[choice_index]`
    /// with no resolution-side target, offset, or color metadata.
    EffectDriven,
}

/// Typed semantics of an indexed `LegalAction::ResolveChoice` option across
/// all `ActivePending` variants that emit `ResolveChoice`.
#[derive(Debug, Clone)]
pub enum PendingChoiceOptionSemantics {
    ChoiceResolution(ChoiceResolutionOptionSemantics),
    DeepMineCrystal(BasicManaColor),
    SourceOpeningDie(BasicManaColor),
    UnitAbility {
        unit_id: Option<UnitId>,
        option: UnitAbilityChoiceOption,
    },
    CombatEnemy {
        instance_id: String,
        enemy_id: Option<EnemyId>,
    },
}

/// An option retains its original action index when other options are filtered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOptionDescription {
    pub choice_index: usize,
    /// The corresponding action identity, independent of current legality.
    pub action: Option<mk_types::legal_action::LegalAction>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDescription {
    pub label: String,
    pub options: Vec<ChoiceOptionDescription>,
    /// Legacy tactic metadata carried in the client options array, not action choices.
    pub transport_payload: Vec<String>,
}

/// Describe pending state without changing legal-action enumeration or visibility.
pub fn describe_pending(
    active: &ActivePending,
    player: &PlayerState,
    state: &GameState,
) -> PendingDescription {
    let labels = pending_options(active, player, state);
    let (labels, transport_payload) = if matches!(active, ActivePending::TacticDecision(_)) {
        (Vec::new(), labels)
    } else {
        (labels, Vec::new())
    };
    PendingDescription {
        label: pending_label(active).to_string(),
        transport_payload,
        options: labels
            .into_iter()
            .enumerate()
            .map(|(choice_index, label)| ChoiceOptionDescription {
                choice_index,
                action: crate::choice_identity::option_action_identity(
                    active,
                    player,
                    choice_index,
                ),
                label,
            })
            .collect(),
    }
}

/// Describe one ResolveChoice action by its original index.
pub fn describe_choice_option(
    active: &ActivePending,
    player: &PlayerState,
    state: &GameState,
    index: usize,
) -> Option<String> {
    match active {
        ActivePending::Choice(choice) => {
            let effect = choice.options.get(index)?;
            let player_idx = state
                .players
                .iter()
                .position(|candidate| candidate.id == player.id);
            let label = player_idx
                .and_then(|idx| describe_choice_resolution(&choice.resolution, index, state, idx))
                .or_else(|| effect.describe())
                .unwrap_or_else(|| effect_summary(effect));
            if matches!(
                choice.resolution,
                ChoiceResolution::PureMagicConsume { .. }
                    | ChoiceResolution::DiscardThenContinue { .. }
            ) {
                Some(effect.describe().map_or(label.clone(), |description| {
                    format!("{} → {}", label, description)
                }))
            } else {
                Some(label)
            }
        }
        ActivePending::UnitAbilityChoice { options, .. } => {
            options.get(index).map(describe_unit_choice)
        }
        ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        } => eligible_enemy_ids
            .get(index)
            .map(|id| format!("Target {}", enemy_name_from_instance(id, state))),
        ActivePending::DeepMineChoice { colors } => colors
            .get(index)
            .map(|color| format!("{:?} crystal", color)),
        ActivePending::SourceOpeningDieChoice { options, .. } => options
            .get(index)
            .map(|option| format!("{:?} Source die", option.color)),
        // All other pending kinds use different legal action types.
        _ => None,
    }
}

pub const TOME_OF_ALL_SPELLS_LABEL: &str = "Tome of All Spells";
pub const CIRCLET_OF_PROFICIENCY_LABEL: &str = "Circlet of Proficiency";

/// Heading appropriate for a client viewer: owner gets phase/mode detail while
/// opponents get base titles for Tome and Circlet.
pub fn pending_label_for_viewer(active: &ActivePending, is_self: bool) -> std::borrow::Cow<'static, str> {
    if is_self {
        return pending_label(active);
    }
    match active {
        ActivePending::TomeOfAllSpells(_) => std::borrow::Cow::Borrowed(TOME_OF_ALL_SPELLS_LABEL),
        ActivePending::CircletOfProficiency(_) => {
            std::borrow::Cow::Borrowed(CIRCLET_OF_PROFICIENCY_LABEL)
        }
        _ => pending_label(active),
    }
}

/// A short heading that does not require formatting individual options.
pub fn pending_label(active: &ActivePending) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    match active {
        ActivePending::Choice(choice) => match choice.resolution {
            ChoiceResolution::DiscardThenContinue { destination, .. } => match destination {
                HandCardDestination::Discard => Cow::Borrowed("Choose a card to discard"),
                HandCardDestination::Removed => Cow::Borrowed("Choose a card to throw away"),
            },
            ChoiceResolution::MagicTalentDiscardSelect { .. } => {
                Cow::Borrowed("Choose a card to discard")
            }
            ChoiceResolution::MindReadRivalDiscard { color, .. } => Cow::Owned(format!(
                "Mind Read: Discard a {:?} Spell or Action card",
                color
            )),
            ChoiceResolution::MindStealSelect { .. } => {
                Cow::Borrowed("Mind Steal: Steal a discarded Action card")
            }
            ChoiceResolution::OrbOfTwilightColor { .. } => {
                Cow::Borrowed("Orb of Twilight: Choose a die to flip")
            }
            ChoiceResolution::MysticalMapSlot { .. } => {
                Cow::Borrowed("Mystical Map: Choose a tile to reveal")
            }
            ChoiceResolution::TomeOfRelearningGiveSkill { .. } => {
                Cow::Borrowed("Tome of Relearning: Choose a skill to swap out")
            }
            ChoiceResolution::TomeOfRelearningTakeSkill { .. } => {
                Cow::Borrowed("Tome of Relearning: Choose a skill to take")
            }
            _ => Cow::Borrowed("Choose an option"),
        },
        ActivePending::DiscardForBonus(_) => Cow::Borrowed("Discard for bonus"),
        ActivePending::Decompose(_) => Cow::Borrowed("Decompose a card"),
        ActivePending::MaximalEffect(_) => Cow::Borrowed("Maximal effect choice"),
        ActivePending::BookOfWisdom(bow) => Cow::Borrowed(match bow.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => {
                "Book of Wisdom: Choose a card to throw away"
            }
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => match bow.mode {
                mk_types::pending::EffectMode::Basic => "Book of Wisdom: Choose an Advanced Action",
                mk_types::pending::EffectMode::Powered => "Book of Wisdom: Choose a Spell",
            },
        }),
        ActivePending::Training(t) => Cow::Borrowed(match t.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => {
                "Training: Choose a card to throw away"
            }
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => match t.mode {
                mk_types::pending::EffectMode::Basic => {
                    "Training: Choose an Advanced Action (to discard)"
                }
                mk_types::pending::EffectMode::Powered => {
                    "Training: Choose an Advanced Action (to hand)"
                }
            },
        }),
        ActivePending::TacticDecision(_) => Cow::Borrowed("Tactic decision"),
        ActivePending::LevelUpReward(_) => Cow::Borrowed("Level-up reward"),
        ActivePending::DeepMineChoice { .. } => Cow::Borrowed("Deep mine crystal"),
        ActivePending::GladeWoundChoice => Cow::Borrowed("Glade wound location"),
        ActivePending::PityWoundChoice => Cow::Borrowed("Envy & Pity: remove a Wound"),
        ActivePending::BannerProtectionChoice => Cow::Borrowed("Banner of Protection"),
        ActivePending::SourceOpeningDieChoice { .. } => {
            Cow::Borrowed("Source Opening: choose extra die")
        }
        ActivePending::SourceOpeningReroll { .. } => Cow::Borrowed("Source opening reroll"),
        ActivePending::Meditation(_) => Cow::Borrowed("Meditation"),
        ActivePending::PlunderDecision => Cow::Borrowed("Plunder decision"),
        ActivePending::FreeExplore { remaining } => {
            if *remaining == 1 {
                Cow::Borrowed("Free explore — place a tile anywhere or skip")
            } else {
                Cow::Owned(format!(
                    "Free explore ({remaining} remaining) — place a tile anywhere or skip"
                ))
            }
        }
        ActivePending::VolkareAttack(_) => Cow::Borrowed("Volkare attacks"),
        ActivePending::GhostlyAttack(_) => Cow::Borrowed("Ghostly Attack"),
        ActivePending::UnitMaintenance(_) => Cow::Borrowed("Unit maintenance"),
        ActivePending::TerrainCostReduction(_) => Cow::Borrowed("Terrain cost reduction"),
        ActivePending::CardEndTurnEffect(pending) => Cow::Borrowed(match pending.effect {
            mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. } => {
                "Crystal joy reclaim"
            }
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { .. } => {
                "Card end-turn effect"
            }
        }),
        ActivePending::UnitAbilityChoice { .. } => Cow::Borrowed("Unit ability choice"),
        ActivePending::SubsetSelection(ss) => Cow::Borrowed(match &ss.kind {
            mk_types::pending::SubsetSelectionKind::ManaSearch { .. } => "Select dice to reroll",
            mk_types::pending::SubsetSelectionKind::AttackTargets { .. } => "Select attack targets",
            mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. } => {
                "Select wounds to discard"
            }
            mk_types::pending::SubsetSelectionKind::DiscardCardsForAttack { .. } => {
                "Select cards to discard for attack"
            }
            mk_types::pending::SubsetSelectionKind::Rethink
            | mk_types::pending::SubsetSelectionKind::MidnightMeditation => "Select cards",
        }),
        ActivePending::SelectCombatEnemy { .. } => Cow::Borrowed("Select combat enemy"),
        ActivePending::SiteRewardChoice { reward, .. } => Cow::Borrowed(match reward {
            mk_types::pending::SiteReward::Spell { .. } => "Select a spell from the offer",
            mk_types::pending::SiteReward::AdvancedAction { .. } => {
                "Select an advanced action from the offer"
            }
            mk_types::pending::SiteReward::Unit => "Select a unit reward",
            mk_types::pending::SiteReward::Artifact { .. }
            | mk_types::pending::SiteReward::CrystalRoll { .. }
            | mk_types::pending::SiteReward::CrystalChoice { .. }
            | mk_types::pending::SiteReward::AllBasicCrystals
            | mk_types::pending::SiteReward::Fame { .. }
            | mk_types::pending::SiteReward::Compound { .. }
            | mk_types::pending::SiteReward::DungeonRoll => "Select reward",
        }),
        ActivePending::TomeOfAllSpells(tome) => Cow::Borrowed(match tome.phase {
            mk_types::pending::TomeOfAllSpellsPhase::SelectCard => {
                "Tome of All Spells: Choose a card to discard"
            }
            mk_types::pending::TomeOfAllSpellsPhase::SelectSpell => match tome.mode {
                EffectMode::Basic => "Tome of All Spells: Choose a Spell (basic)",
                EffectMode::Powered => "Tome of All Spells: Choose a Spell (powered)",
            },
        }),
        ActivePending::CircletOfProficiency(circlet) => Cow::Borrowed(match circlet.mode {
            EffectMode::Basic => "Circlet of Proficiency: Choose a skill to use",
            EffectMode::Powered => "Circlet of Proficiency: Choose a skill to gain",
        }),
        ActivePending::ArtifactSelection(sel) => {
            if sel.keep_count <= 1 {
                Cow::Borrowed("Select artifact to keep")
            } else {
                Cow::Owned(format!("Select {} artifacts to keep", sel.keep_count))
            }
        }
        ActivePending::CrystalRollColorChoice { .. } => Cow::Borrowed("Choose crystal color"),
        ActivePending::CrystalChoice { remaining } => {
            Cow::Owned(format!("Choose crystal color ({remaining} remaining)"))
        }
        ActivePending::ChallengeRampagingSelection(pending) => Cow::Borrowed(match pending.origin {
            mk_types::pending::RampagingChallengeOrigin::Assault { .. }
            | mk_types::pending::RampagingChallengeOrigin::VolkareAssault { .. } => {
                "Challenge rampaging enemies adjacent to assault"
            }
            mk_types::pending::RampagingChallengeOrigin::Voluntary
            | mk_types::pending::RampagingChallengeOrigin::Provocation => {
                "Select additional rampaging enemies"
            }
        }),
        ActivePending::PursuitMoveChoice(pending) => Cow::Owned(format!(
            "Choose hex for pursuing {} to move into",
            mk_data::enemies::get_enemy(pending.enemy_id.as_str())
                .map(|d| d.name)
                .unwrap_or(pending.enemy_id.as_str())
        )),
        ActivePending::ControlOverOffers { .. } => Cow::Borrowed("Control Over the Offers"),
        ActivePending::SelectSecretSiteHex(pending) => match pending.placed_site_type {
            mk_types::enums::SiteType::Dungeon => {
                Cow::Borrowed("Choose a hex for the Secret Dungeon Entrance")
            }
            mk_types::enums::SiteType::Tomb => Cow::Borrowed("Choose a hex for the Secret Tomb"),
            _ => Cow::Borrowed("Choose a hex for the secret site"),
        },
        ActivePending::HigherLevelDraft(draft) => Cow::Owned(format!(
            "Higher-Level Start Draft (Level {})",
            draft.starting_level
        )),
        ActivePending::ActionUpgrades(pending) => match pending.phase {
            mk_types::pending::ActionUpgradesPhase::SelectNewAa => {
                Cow::Borrowed("Action Upgrades: pick an Advanced Action or skip")
            }
            mk_types::pending::ActionUpgradesPhase::SelectThrowAwayCard => {
                Cow::Borrowed("Action Upgrades: choose an Action card to throw away")
            }
        },
        ActivePending::InitialAaDraft => Cow::Borrowed("Draft an Advanced Action"),
        ActivePending::DraftedAaDeckInsert => {
            Cow::Borrowed("Choose a drafted Advanced Action to shuffle into your deck")
        }
    }
}

pub fn volkare_attack_label(decision: VolkareAttackDecision) -> &'static str {
    match decision {
        VolkareAttackDecision::FaceVolkareLimited => "Face Volkare (Limited)",
        VolkareAttackDecision::FaceVolkareFullTurn => "Face Volkare (Full Turn)",
        VolkareAttackDecision::Flee => "Flee",
    }
}

pub fn ghostly_attack_label(decision: GhostlyAttackDecision) -> &'static str {
    match decision {
        GhostlyAttackDecision::FullTurn => "Attend Fully (Full Turn)",
        GhostlyAttackDecision::LimitedCombat => "Limited Combat",
    }
}

fn pending_options(active: &ActivePending, player: &PlayerState, state: &GameState) -> Vec<String> {
    match active {
        ActivePending::VolkareAttack(choice) => choice
            .decisions()
            .map(|decision| volkare_attack_label(decision).to_owned())
            .collect(),
        ActivePending::GhostlyAttack(choice) => choice
            .decisions()
            .map(|decision| ghostly_attack_label(decision).to_owned())
            .collect(),
        ActivePending::Choice(choice) => (0..choice.options.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::UnitAbilityChoice { options, .. } => (0..options.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        } => (0..eligible_enemy_ids.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::DeepMineChoice { colors } => (0..colors.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::SourceOpeningDieChoice { options, .. } => (0..options.len())
            .map(|index| {
                describe_choice_option(active, player, state, index)
                    .unwrap_or_else(|| format!("Choose option {}", index + 1))
            })
            .collect(),
        ActivePending::TacticDecision(mk_types::pending::PendingTacticDecision::SparingPower) => {
            vec![player.tactic_state.sparing_power_stored.len().to_string()]
        }
        ActivePending::TacticDecision(mk_types::pending::PendingTacticDecision::LongNight {
            draw_limit,
        }) => {
            vec![draw_limit.to_string()]
        }
        ActivePending::BannerProtectionChoice => {
            let wounds = player.wounds_received_this_turn;
            let total = wounds.hand + wounds.discard;
            vec![
                format!(
                    "Remove all {} wound{} (destroy Banner of Protection)",
                    total,
                    if total == 1 { "" } else { "s" }
                ),
                "Keep wounds (keep Banner of Protection)".to_string(),
            ]
        }
        ActivePending::ControlOverOffers {
            can_remove_middle_aa,
            can_remove_middle_spell,
        } => {
            let mut opts = vec!["Bottom cards only".to_string()];
            if *can_remove_middle_aa {
                opts.push("Also remove middle Advanced Action".to_string());
            }
            if *can_remove_middle_spell {
                opts.push("Also remove middle Spell".to_string());
            }
            if *can_remove_middle_aa && *can_remove_middle_spell {
                opts.push("Also remove middle from both offers".to_string());
            }
            opts
        }
        ActivePending::SelectSecretSiteHex(pending) => pending
            .candidates
            .iter()
            .map(|c| format!("({}, {})", c.q, c.r))
            .collect(),
        ActivePending::Training(t) => match t.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => player
                .hand
                .iter()
                .map(|cid| format!("Throw away {}", card_display_name(cid)))
                .collect(),
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => t
                .available_offer_cards
                .iter()
                .map(|cid| format!("Gain {}", card_display_name(cid)))
                .collect(),
        },
        ActivePending::BookOfWisdom(bow) => match bow.phase {
            mk_types::pending::BookOfWisdomPhase::SelectCard => player
                .hand
                .iter()
                .map(|cid| format!("Throw away {}", card_display_name(cid)))
                .collect(),
            mk_types::pending::BookOfWisdomPhase::SelectFromOffer => bow
                .available_offer_cards
                .iter()
                .map(|cid| format!("Gain {}", card_display_name(cid)))
                .collect(),
        },
        ActivePending::SubsetSelection(ss) => match &ss.kind {
            mk_types::pending::SubsetSelectionKind::ManaSearch {
                rerollable_die_indices,
            } => rerollable_die_indices
                .iter()
                .map(|&die_idx| {
                    state
                        .source
                        .dice
                        .get(die_idx)
                        .map(|die| {
                            if die.is_depleted {
                                format!("{:?} die (depleted)", die.color)
                            } else {
                                format!("{:?} die", die.color)
                            }
                        })
                        .unwrap_or_else(|| format!("Die {}", die_idx + 1))
                })
                .collect(),
            mk_types::pending::SubsetSelectionKind::Rethink
            | mk_types::pending::SubsetSelectionKind::MidnightMeditation
            | mk_types::pending::SubsetSelectionKind::AttackTargets { .. }
            | mk_types::pending::SubsetSelectionKind::RestWoundDiscard { .. }
            | mk_types::pending::SubsetSelectionKind::DiscardCardsForAttack { .. } => Vec::new(),
        },
        ActivePending::TomeOfAllSpells(tome) => match tome.phase {
            mk_types::pending::TomeOfAllSpellsPhase::SelectCard => player
                .hand
                .iter()
                .map(|cid| format!("Discard {}", card_display_name(cid)))
                .collect(),
            mk_types::pending::TomeOfAllSpellsPhase::SelectSpell => tome
                .available_spells
                .iter()
                .map(|cid| format!("Cast {}", card_display_name(cid)))
                .collect(),
        },
        ActivePending::CircletOfProficiency(circlet) => {
            let verb = match circlet.mode {
                EffectMode::Basic => "Use",
                EffectMode::Powered => "Gain",
            };
            circlet
                .available_skills
                .iter()
                .map(|sid| format!("{verb} {}", skill_display_name(sid)))
                .collect()
        }
        ActivePending::DiscardForBonus(dfb) => {
            let suffix = match dfb.discard_filter {
                mk_types::enums::DiscardForBonusFilter::WoundOnly => {
                    format!("(+{} per wound)", dfb.bonus_per_card)
                }
                mk_types::enums::DiscardForBonusFilter::AnyMaxOneWound => {
                    format!("(+{} per card, max 1 wound)", dfb.bonus_per_card)
                }
            };
            dfb.choice_options
                .iter()
                .enumerate()
                .map(|(index, effect)| {
                    let base = effect
                        .describe()
                        .unwrap_or_else(|| format!("Effect {}", index + 1));
                    format!("{base} {suffix}")
                })
                .collect()
        }
        ActivePending::SourceOpeningReroll { die_id } => {
            let label = state
                .source
                .dice
                .iter()
                .find(|d| d.id == *die_id)
                .map(|die| format!("Reroll {:?} Source die", die.color))
                .unwrap_or_else(|| "Reroll Source die".to_string());
            vec![label]
        }
        ActivePending::CardEndTurnEffect(pending) => match pending.effect {
            mk_types::effect::CardEndTurnEffect::OfferDeckPlacement { destination, .. } => {
                let place_label = match destination {
                    mk_types::effect::CardDeckPosition::Top => "Place on top of deck",
                    mk_types::effect::CardDeckPosition::Bottom => "Place on bottom of deck",
                };
                vec![place_label.to_string(), "Discard normally".to_string()]
            }
            mk_types::effect::CardEndTurnEffect::OfferDiscardReclaim { .. } => Vec::new(),
        },
        // These pending kinds use other action identities and expose no indexed labels.
        ActivePending::Decompose(_)
        | ActivePending::MaximalEffect(_)
        | ActivePending::TacticDecision(
            mk_types::pending::PendingTacticDecision::ManaSteal
            | mk_types::pending::PendingTacticDecision::Preparation { .. },
        )
        | ActivePending::LevelUpReward(_)
        | ActivePending::GladeWoundChoice
        | ActivePending::PityWoundChoice
        | ActivePending::Meditation(_)
        | ActivePending::PlunderDecision
        | ActivePending::UnitMaintenance(_)
        | ActivePending::TerrainCostReduction(_)
        | ActivePending::SiteRewardChoice { .. }
        | ActivePending::ArtifactSelection(_)
        | ActivePending::CrystalRollColorChoice { .. }
        | ActivePending::CrystalChoice { .. }
        | ActivePending::ChallengeRampagingSelection(_)
        | ActivePending::PursuitMoveChoice(_)
        | ActivePending::HigherLevelDraft(_)
        | ActivePending::ActionUpgrades(_)
        | ActivePending::FreeExplore { .. }
        | ActivePending::InitialAaDraft
        | ActivePending::DraftedAaDeckInsert => Vec::new(),
    }
}

pub(crate) fn card_display_name(card_id: &CardId) -> String {
    mk_data::cards::get_card(card_id.as_str())
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| card_id.to_string())
}

fn skill_display_name(skill_id: &SkillId) -> String {
    skill_id
        .as_str()
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word = String::with_capacity(part.len());
                    word.extend(first.to_uppercase());
                    word.push_str(chars.as_str());
                    word
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn enemy_name_from_instance(instance_id: &str, state: &GameState) -> String {
    let enemy = state.combat.as_ref().and_then(|combat| {
        combat
            .enemies
            .iter()
            .find(|enemy| enemy.instance_id.as_str() == instance_id)
    });
    match enemy {
        Some(enemy) if enemy.is_summoner_hidden => "hidden enemy".to_string(),
        Some(enemy) => crate::combat_resolution::enemy_definition(enemy)
            .map(|definition| definition.name.to_string())
            .unwrap_or_else(|| instance_id.to_string()),
        None => state
            .players
            .iter()
            .flat_map(|p| p.units.iter())
            .find(|u| u.instance_id.as_str() == instance_id)
            .and_then(|u| mk_data::units::get_unit(u.unit_id.as_str()))
            .map(|def| def.name.to_string())
            .or_else(|| {
                state
                    .players
                    .iter()
                    .any(|p| p.id.as_str() == instance_id)
                    .then(|| "Opponent Attack".to_string())
            })
            .unwrap_or_else(|| instance_id.to_string()),
    }
}

fn effect_summary(effect: &mk_types::effect::CardEffect) -> String {
    use mk_types::effect::CardEffect;
    match effect {
        CardEffect::GainMove { amount } => format!("+{} Move", amount),
        CardEffect::GainInfluence { amount } => format!("+{} Influence", amount),
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        } => {
            let ct = match combat_type {
                CombatType::Melee => "",
                CombatType::Ranged => "Ranged ",
                CombatType::Siege => "Siege ",
            };
            format!("+{} {}Attack {:?}", amount, ct, element)
        }
        CardEffect::GainBlock { amount, element } => format!("+{} Block {:?}", amount, element),
        CardEffect::GainHealing { amount } => format!("+{} Heal", amount),
        CardEffect::GainMana { color, amount } => format!("Gain {} {:?} mana", amount, color),
        CardEffect::DrawCards { count } => format!("Draw {} cards", count),
        CardEffect::GainFame { amount } => format!("Gain {} fame", amount),
        CardEffect::ChangeReputation { amount } => format!("Rep {:+}", amount),
        CardEffect::GainCrystal { color } => match color {
            Some(c) => format!("Gain {:?} crystal", c),
            None => "Gain crystal".into(),
        },
        CardEffect::TakeWound => "Take wound".into(),
        CardEffect::ConvertManaToCrystal => "Crystallize".into(),
        CardEffect::Noop => "Nothing".into(),
        other => format!("{:?}", other),
    }
}

fn altem_mana_cost(cost: mk_types::pending::AltemMagesManaScaling) -> &'static str {
    use mk_types::pending::AltemMagesManaScaling;
    match cost {
        AltemMagesManaScaling::Free => "free",
        AltemMagesManaScaling::Blue => "spend Blue mana",
        AltemMagesManaScaling::Red => "spend Red mana",
        AltemMagesManaScaling::Both => "spend Blue and Red mana",
    }
}

pub(crate) fn describe_unit_choice(option: &mk_types::pending::UnitAbilityChoiceOption) -> String {
    use mk_types::pending::UnitAbilityChoiceOption;
    fn color(c: &BasicManaColor) -> &str {
        match c {
            BasicManaColor::White => "White",
            BasicManaColor::Blue => "Blue",
            BasicManaColor::Red => "Red",
            BasicManaColor::Green => "Green",
        }
    }
    match option {
        UnitAbilityChoiceOption::GainMove { value } => format!("Move {}", value),
        UnitAbilityChoiceOption::GainInfluence { value } => format!("Influence {}", value),
        UnitAbilityChoiceOption::GainAttack { value, element } => {
            format!("Attack {} {}", value, element.label())
        }
        UnitAbilityChoiceOption::GainBlock { value, element } => {
            format!("Block {} {}", value, element.label())
        }
        UnitAbilityChoiceOption::GainManaToken { color: c } => format!("Gain {} Mana", color(c)),
        UnitAbilityChoiceOption::GainColdFireAttack { value, mana_cost } => {
            format!(
                "ColdFire Attack {} ({})",
                value,
                altem_mana_cost(*mana_cost)
            )
        }
        UnitAbilityChoiceOption::GainColdFireBlock { value, mana_cost } => {
            format!("ColdFire Block {} ({})", value, altem_mana_cost(*mana_cost))
        }
        UnitAbilityChoiceOption::TransformAttacksToColdFire => {
            "Transform Attacks to ColdFire".into()
        }
        UnitAbilityChoiceOption::AddSiegeToAllAttacks => "Add Siege to All Attacks".into(),
        UnitAbilityChoiceOption::ScoutPeekHex {
            coord, enemy_index, ..
        } => {
            format!(
                "Scout enemy {} at ({}, {})",
                enemy_index + 1,
                coord.q,
                coord.r
            )
        }
        UnitAbilityChoiceOption::ScoutPeekPile { color, .. } => {
            format!("Scout {:?} draw pile", color)
        }
    }
}

fn lookup_visible_combat_enemy_id(instance_id: &str, state: &GameState) -> Option<EnemyId> {
    state.combat.as_ref().and_then(|combat| {
        combat
            .enemies
            .iter()
            .find(|enemy| enemy.instance_id.as_str() == instance_id)
            .filter(|enemy| !enemy.is_summoner_hidden)
            .map(|enemy| enemy.enemy_id.clone())
    })
}

/// Decode typed semantics for a `LegalAction::ResolveChoice` option across all
/// `ActivePending` variants.
pub fn describe_pending_choice_option_semantics(
    active: &ActivePending,
    state: &GameState,
    player_idx: usize,
    choice_index: usize,
) -> Option<PendingChoiceOptionSemantics> {
    let player = state.players.get(player_idx)?;
    match active {
        ActivePending::Choice(choice) => {
            if choice_index >= choice.options.len() {
                return None;
            }
            describe_choice_resolution_semantics(&choice.resolution, choice_index, state, player_idx)
                .map(PendingChoiceOptionSemantics::ChoiceResolution)
        }
        ActivePending::DeepMineChoice { colors } => colors
            .get(choice_index)
            .copied()
            .map(PendingChoiceOptionSemantics::DeepMineCrystal),
        ActivePending::SourceOpeningDieChoice { options, .. } => options
            .get(choice_index)
            .map(|option| PendingChoiceOptionSemantics::SourceOpeningDie(option.color)),
        ActivePending::UnitAbilityChoice {
            unit_instance_id,
            options,
            ..
        } => {
            let option = *options.get(choice_index)?;
            let unit_id = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
                .map(|u| u.unit_id.clone());
            Some(PendingChoiceOptionSemantics::UnitAbility { unit_id, option })
        }
        ActivePending::SelectCombatEnemy {
            eligible_enemy_ids, ..
        } => {
            let instance_id = eligible_enemy_ids.get(choice_index)?.clone();
            let enemy_id = lookup_visible_combat_enemy_id(&instance_id, state);
            Some(PendingChoiceOptionSemantics::CombatEnemy {
                instance_id,
                enemy_id,
            })
        }
        // All other pending variants use dedicated LegalAction variants, not ResolveChoice.
        ActivePending::VolkareAttack(_)
        | ActivePending::GhostlyAttack(_)
        | ActivePending::DiscardForBonus(_)
        | ActivePending::Decompose(_)
        | ActivePending::MaximalEffect(_)
        | ActivePending::BookOfWisdom(_)
        | ActivePending::Training(_)
        | ActivePending::TacticDecision(_)
        | ActivePending::LevelUpReward(_)
        | ActivePending::GladeWoundChoice
        | ActivePending::PityWoundChoice
        | ActivePending::BannerProtectionChoice
        | ActivePending::SourceOpeningReroll { .. }
        | ActivePending::Meditation(_)
        | ActivePending::PlunderDecision
        | ActivePending::UnitMaintenance(_)
        | ActivePending::TerrainCostReduction(_)
        | ActivePending::CardEndTurnEffect(_)
        | ActivePending::SubsetSelection(_)
        | ActivePending::SiteRewardChoice { .. }
        | ActivePending::TomeOfAllSpells(_)
        | ActivePending::CircletOfProficiency(_)
        | ActivePending::ArtifactSelection(_)
        | ActivePending::CrystalRollColorChoice { .. }
        | ActivePending::CrystalChoice { .. }
        | ActivePending::ChallengeRampagingSelection(_)
        | ActivePending::PursuitMoveChoice(_)
        | ActivePending::ControlOverOffers { .. }
        | ActivePending::SelectSecretSiteHex(_)
        | ActivePending::HigherLevelDraft(_)
        | ActivePending::ActionUpgrades(_)
        | ActivePending::FreeExplore { .. }
        | ActivePending::InitialAaDraft
        | ActivePending::DraftedAaDeckInsert => None,
    }
}

/// Decode typed semantics for one `ChoiceResolution` option at `choice_index`.
///
/// Matches every `ChoiceResolution` variant exhaustively so adding a new
/// variant requires explicitly classifying its target, offset, and color
/// semantics in one shared place.
pub fn describe_choice_resolution_semantics(
    resolution: &ChoiceResolution,
    choice_index: usize,
    state: &GameState,
    player_idx: usize,
) -> Option<ChoiceResolutionOptionSemantics> {
    use ChoiceResolutionOptionSemantics as Sem;
    let player = state.players.get(player_idx)?;
    match resolution {
        ChoiceResolution::BloodBasicManaSelect { mana_options } => {
            mana_options
                .get(choice_index)
                .map(|(source, color)| Sem::ManaColorOption {
                    color: ManaColor::from(*color),
                    kind: ChoiceManaColorKind::BloodBasicMana(source.clone()),
                })
        }
        ChoiceResolution::BloodBasicAaSelect { color } => state
            .offers
            .advanced_actions
            .iter()
            .filter(|card_id| mk_data::cards::card_has_color(card_id.as_str(), *color))
            .nth(choice_index)
            .map(|card_id| Sem::CardTarget {
                card_id: card_id.clone(),
                kind: ChoiceCardTargetKind::BloodBasicAa,
            }),
        ChoiceResolution::BloodPoweredWoundSelect => Some(Sem::BloodPoweredWoundDestination {
            to_discard: choice_index != 0,
        }),
        ChoiceResolution::BloodPoweredAaSelect => state
            .offers
            .advanced_actions
            .get(choice_index)
            .map(|card_id| Sem::CardTarget {
                card_id: card_id.clone(),
                kind: ChoiceCardTargetKind::BloodPoweredAa,
            }),
        ChoiceResolution::DodgeAndWeaveAttackTarget { targets, .. } => {
            targets.get(choice_index).map(|(target_id, attack_index)| {
                let (enemy_id, damage, element) = state
                    .combat
                    .as_deref()
                    .and_then(|combat| {
                        combat
                            .enemies
                            .iter()
                            .find(|e| e.instance_id.as_str() == target_id.as_str())
                            .map(|enemy| {
                                let enemy_id = (!enemy.is_summoner_hidden)
                                    .then(|| enemy.enemy_id.clone());
                                let (dmg, elem) = crate::combat_resolution::enemy_definition(enemy)
                                    .map(|def| {
                                        let eff = crate::combat_resolution::effective_enemy_attack(
                                            combat,
                                            enemy,
                                            def,
                                            *attack_index,
                                            &state.active_modifiers,
                                            &player.id,
                                        );
                                        (Some(eff.damage), Some(eff.element))
                                    })
                                    .unwrap_or((None, None));
                                (enemy_id, dmg, elem)
                            })
                    })
                    .unwrap_or((None, None, None));
                Sem::DodgeAndWeaveTarget {
                    target_id: target_id.clone(),
                    enemy_id,
                    attack_index: *attack_index,
                    damage,
                    element,
                }
            })
        }
        ChoiceResolution::PowerOfCrystalsGainColor { eligible_colors }
        | ChoiceResolution::CrystalMasteryGainColor { eligible_colors }
        | ChoiceResolution::MindReadColorSelect {
            eligible_colors, ..
        } => eligible_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color: ManaColor::from(color),
                kind: ChoiceManaColorKind::GainCrystal,
            }),
        ChoiceResolution::ManaMeltdownGainCrystal {
            lost_colors,
            optional,
        } => {
            if let Some(&color) = lost_colors.get(choice_index) {
                Some(Sem::ManaColorOption {
                    color: ManaColor::from(color),
                    kind: ChoiceManaColorKind::GainCrystal,
                })
            } else if *optional && choice_index == lost_colors.len() {
                Some(Sem::Skip)
            } else {
                None
            }
        }
        ChoiceResolution::ManaMeltdownColorSelect { available_colors } => available_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color: ManaColor::from(color),
                kind: ChoiceManaColorKind::ManaRadianceColor,
            }),
        ChoiceResolution::UniversalPowerMana { available_colors } => available_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color,
                kind: ChoiceManaColorKind::SpendBasicMana,
            }),
        ChoiceResolution::ManaStormDieSelect { die_colors, .. } => die_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color: ManaColor::from(color),
                kind: ChoiceManaColorKind::ManaStormDie(color),
            }),
        ChoiceResolution::ManaClaimDieSelect { die_colors, .. } => die_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color: ManaColor::from(color),
                kind: ChoiceManaColorKind::ManaClaimDie,
            }),
        ChoiceResolution::ManaDrawDieSelect { die_colors, .. } => die_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color,
                kind: ChoiceManaColorKind::ManaDrawDie,
            }),
        ChoiceResolution::SpellForgeCrystal { spell_entries, .. } => spell_entries
            .get(choice_index)
            .map(|&(_, color)| Sem::ManaColorOption {
                color: ManaColor::from(color),
                kind: ChoiceManaColorKind::SpellForgeCrystal(color),
            }),
        ChoiceResolution::ReadyUnitTarget {
            eligible_unit_indices,
        } => eligible_unit_indices
            .get(choice_index)
            .and_then(|&idx| player.units.get(idx))
            .map(|u| Sem::UnitTarget {
                unit_id: u.unit_id.clone(),
                action: ChoiceUnitAction::Ready,
            }),
        ChoiceResolution::HealUnitTarget {
            eligible_unit_indices,
        } => eligible_unit_indices
            .get(choice_index)
            .and_then(|&idx| player.units.get(idx))
            .map(|u| Sem::UnitTarget {
                unit_id: u.unit_id.clone(),
                action: ChoiceUnitAction::Heal,
            }),
        ChoiceResolution::EnergyFlowTarget {
            eligible_unit_indices,
            ..
        }
        | ChoiceResolution::SelectUnitModifier {
            eligible_unit_indices,
        } => eligible_unit_indices
            .get(choice_index)
            .and_then(|&idx| player.units.get(idx))
            .map(|u| Sem::UnitTarget {
                unit_id: u.unit_id.clone(),
                action: ChoiceUnitAction::Select,
            }),
        ChoiceResolution::EnergyFlowSpendRivalUnit {
            rival_player_id,
            eligible_unit_indices,
            ..
        } => {
            if choice_index == 0 {
                Some(Sem::Skip)
            } else {
                let rival = state.players.iter().find(|p| p.id == *rival_player_id)?;
                eligible_unit_indices
                    .get(choice_index - 1)
                    .and_then(|&idx| rival.units.get(idx))
                    .map(|u| Sem::UnitTarget {
                        unit_id: u.unit_id.clone(),
                        action: ChoiceUnitAction::SpendRival {
                            rival_hero: rival.hero,
                            wounded: u.wounded,
                        },
                    })
            }
        }
        ChoiceResolution::ReadyUnitsBudgetSelect {
            eligible_unit_indices,
            remaining_levels,
        } => {
            if choice_index == 0 {
                Some(Sem::Done)
            } else {
                eligible_unit_indices
                    .get(choice_index - 1)
                    .and_then(|&idx| player.units.get(idx))
                    .map(|u| Sem::UnitTarget {
                        unit_id: u.unit_id.clone(),
                        action: ChoiceUnitAction::ReadyWithBudget {
                            remaining_levels: *remaining_levels,
                        },
                    })
            }
        }
        ChoiceResolution::ReadyUnitsForInfluenceSelect {
            eligible_unit_indices,
            cost_per_level,
            ..
        } => {
            if choice_index == 0 {
                Some(Sem::Done)
            } else {
                eligible_unit_indices
                    .get(choice_index - 1)
                    .and_then(|&idx| player.units.get(idx))
                    .map(|u| Sem::UnitTarget {
                        unit_id: u.unit_id.clone(),
                        action: ChoiceUnitAction::ReadyForInfluence {
                            cost: (u.level as u32).saturating_mul(*cost_per_level),
                        },
                    })
            }
        }
        ChoiceResolution::FreeRecruitDisband {
            eligible_unit_indices,
        } => eligible_unit_indices
            .get(choice_index)
            .and_then(|&idx| player.units.get(idx))
            .map(|u| Sem::UnitTarget {
                unit_id: u.unit_id.clone(),
                action: ChoiceUnitAction::Disband,
            }),
        ChoiceResolution::BannerOfCommandAssign {
            eligible_unit_instance_ids,
        } => {
            if choice_index == eligible_unit_instance_ids.len() {
                Some(Sem::Skip)
            } else {
                eligible_unit_instance_ids
                    .get(choice_index)
                    .and_then(|iid| player.units.iter().find(|u| u.instance_id == *iid))
                    .map(|u| Sem::UnitTarget {
                        unit_id: u.unit_id.clone(),
                        action: ChoiceUnitAction::AssignBannerOfCommand,
                    })
            }
        }
        ChoiceResolution::CallToArmsUnitSelect {
            eligible_unit_indices,
        }
        | ChoiceResolution::FreeRecruitTarget {
            eligible_unit_indices,
        } => eligible_unit_indices
            .get(choice_index)
            .and_then(|&idx| state.offers.units.get(idx))
            .map(|unit_id| Sem::UnitTarget {
                unit_id: unit_id.clone(),
                action: ChoiceUnitAction::OfferSelect,
            }),
        ChoiceResolution::CallToArmsAbilitySelect {
            unit_id,
            ability_indices,
        } => ability_indices
            .get(choice_index)
            .map(|&ability_index| Sem::CallToArmsAbility {
                unit_id: unit_id.clone(),
                ability_index,
            }),
        ChoiceResolution::DuelingTarget { eligible_enemy_ids }
        | ChoiceResolution::KnowYourPreyTarget { eligible_enemy_ids }
        | ChoiceResolution::NaturesVengeanceTarget {
            eligible_enemy_ids, ..
        } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| Sem::EnemyTarget {
                instance_id: id.clone(),
                enemy_id: lookup_visible_combat_enemy_id(id, state),
                action: ChoiceEnemyAction::Target,
            }),
        ChoiceResolution::CurseTarget { eligible_enemy_ids } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| Sem::EnemyTarget {
                instance_id: id.clone(),
                enemy_id: lookup_visible_combat_enemy_id(id, state),
                action: ChoiceEnemyAction::Curse,
            }),
        ChoiceResolution::PossessEnemyTarget { eligible_enemy_ids } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| Sem::EnemyTarget {
                instance_id: id.clone(),
                enemy_id: lookup_visible_combat_enemy_id(id, state),
                action: ChoiceEnemyAction::Possess,
            }),
        ChoiceResolution::WolfsHowlArmorTarget { eligible_enemy_ids } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| Sem::EnemyTarget {
                instance_id: id.clone(),
                enemy_id: lookup_visible_combat_enemy_id(id, state),
                action: ChoiceEnemyAction::ReduceArmor,
            }),
        ChoiceResolution::WolfsHowlAttackTarget { eligible_enemy_ids } => eligible_enemy_ids
            .get(choice_index)
            .map(|id| Sem::EnemyTarget {
                instance_id: id.clone(),
                enemy_id: lookup_visible_combat_enemy_id(id, state),
                action: ChoiceEnemyAction::ReduceAttack,
            }),
        ChoiceResolution::ForkedLightningTarget {
            remaining,
            already_targeted,
        } => {
            let combat = state.combat.as_ref()?;
            let eligible: Vec<_> =
                crate::skills::skills_complex::forked_lightning_eligible_enemies(
                    combat,
                    player.id.as_str(),
                    already_targeted,
                )
                .collect();
            if *remaining < 3 && choice_index == eligible.len() {
                Some(Sem::Done)
            } else {
                eligible.get(choice_index).map(|e| Sem::EnemyTarget {
                    instance_id: e.instance_id.as_str().to_string(),
                    enemy_id: (!e.is_summoner_hidden).then(|| e.enemy_id.clone()),
                    action: ChoiceEnemyAction::Target,
                })
            }
        }
        ChoiceResolution::WingsOfNightTarget {
            eligible_enemy_ids,
            targets_so_far,
        }
        | ChoiceResolution::BannerOfFearTarget {
            eligible_enemy_ids,
            targets_so_far,
            ..
        } => {
            if *targets_so_far > 0 && choice_index == 0 {
                Some(Sem::Done)
            } else {
                let offset = if *targets_so_far > 0 { 1 } else { 0 };
                eligible_enemy_ids
                    .get(choice_index - offset)
                    .map(|id| Sem::EnemyTarget {
                        instance_id: id.clone(),
                        enemy_id: lookup_visible_combat_enemy_id(id, state),
                        action: ChoiceEnemyAction::Target,
                    })
            }
        }
        ChoiceResolution::BoostTarget {
            eligible_hand_indices,
        } => eligible_hand_indices
            .get(choice_index)
            .and_then(|&idx| player.hand.get(idx))
            .map(|card_id| Sem::CardTarget {
                card_id: card_id.clone(),
                kind: ChoiceCardTargetKind::Boost,
            }),
        ChoiceResolution::DiscardThenContinue {
            eligible_indices,
            destination,
        } => eligible_indices
            .get(choice_index)
            .and_then(|&idx| player.hand.get(idx))
            .map(|card_id| Sem::CardTarget {
                card_id: card_id.clone(),
                kind: ChoiceCardTargetKind::DiscardThenContinue {
                    destination: *destination,
                },
            }),
        ChoiceResolution::MindReadRivalDiscard {
            eligible_hand_indices,
            ..
        } => eligible_hand_indices
            .get(choice_index)
            .and_then(|&hand_idx| player.hand.get(hand_idx).cloned())
            .map(|card_id| Sem::CardTarget {
                card_id,
                kind: ChoiceCardTargetKind::MindReadDiscard,
            }),
        ChoiceResolution::MindStealSelect {
            discarded_action_cards,
        } => {
            if choice_index == 0 {
                Some(Sem::Skip)
            } else {
                discarded_action_cards
                    .get(choice_index - 1)
                    .map(|(_, card_id)| Sem::CardTarget {
                        card_id: card_id.clone(),
                        kind: ChoiceCardTargetKind::MindSteal,
                    })
            }
        }
        ChoiceResolution::ShapeshiftCardSelect { options } => {
            options.get(choice_index).map(|opt| Sem::CardTarget {
                card_id: opt.card_id.clone(),
                kind: ChoiceCardTargetKind::ShapeshiftTransform,
            })
        }
        ChoiceResolution::DiscardForCrystalSelect {
            eligible_card_ids,
            optional,
            ..
        } => {
            if *optional && choice_index == 0 {
                Some(Sem::Skip)
            } else {
                let offset = if *optional { 1 } else { 0 };
                eligible_card_ids
                    .get(choice_index - offset)
                    .map(|card_id| Sem::CardTarget {
                        card_id: card_id.clone(),
                        kind: ChoiceCardTargetKind::DiscardForCrystal,
                    })
            }
        }
        ChoiceResolution::InvocationDiscard { options } => {
            options.get(choice_index).map(|opt| Sem::CardTarget {
                card_id: opt.card_id.clone(),
                kind: ChoiceCardTargetKind::InvocationDiscard {
                    is_wound: opt.is_wound,
                    mana_color: opt.mana_color,
                },
            })
        }
        ChoiceResolution::MagicTalentDiscardSelect {
            eligible_hand_indices,
        } => {
            let hand_idx = *eligible_hand_indices.get(choice_index)?;
            let card_id = player.hand.get(hand_idx)?.clone();
            let colors = mk_data::cards::card_colors(card_id.as_str());
            let color = colors
                .iter()
                .copied()
                .find(|c| {
                    state.offers.spells.iter().any(|spell_id| {
                        mk_data::cards::get_spell_color(spell_id.as_str()) == Some(*c)
                    })
                })
                .or_else(|| colors.first().copied())?;
            Some(Sem::CardTarget {
                card_id,
                kind: ChoiceCardTargetKind::MagicTalentDiscard { color },
            })
        }
        ChoiceResolution::MagicTalentSpellSelect { spell_entries } => spell_entries
            .get(choice_index)
            .map(|entry| Sem::CardTarget {
                card_id: entry.spell_id.clone(),
                kind: ChoiceCardTargetKind::MagicTalentSpell {
                    color: entry.spell_color,
                    mode: entry.mode,
                },
            }),
        ChoiceResolution::MagicTalentGainSelect { gain_entries } => gain_entries
            .get(choice_index)
            .map(|(_, spell_id, color)| Sem::CardTarget {
                card_id: spell_id.clone(),
                kind: ChoiceCardTargetKind::MagicTalentGain { color: *color },
            }),
        ChoiceResolution::PureMagicConsume { token_colors } => token_colors
            .get(choice_index)
            .map(|&color| Sem::ManaColorOption {
                color,
                kind: ChoiceManaColorKind::PureMagicConsume,
            }),
        ChoiceResolution::ManaBoltTokenSelect { token_options } => token_options
            .get(choice_index)
            .map(|&(color, combat_type, element, amount)| Sem::ManaColorOption {
                color,
                kind: ChoiceManaColorKind::ManaBoltToken {
                    combat_type,
                    element,
                    amount,
                },
            }),
        ChoiceResolution::SacrificePairSelect { pair_options } => pair_options
            .get(choice_index)
            .map(|&(color_a, color_b, combat_type, element, amount_per_pair, pair_count)| {
                Sem::ManaColorOption {
                    color: ManaColor::from(color_a),
                    kind: ChoiceManaColorKind::SacrificePair {
                        color_b,
                        combat_type,
                        element,
                        amount_per_pair,
                        pair_count,
                    },
                }
            }),
        ChoiceResolution::RegenerateMana { sources, .. } => {
            sources.get(choice_index).map(|src| {
                let color = match src {
                    RegenerateManaSource::Token(c) | RegenerateManaSource::SourceDie(c) => *c,
                    RegenerateManaSource::Crystal(c) => ManaColor::from(*c),
                };
                Sem::ManaColorOption {
                    color,
                    kind: ChoiceManaColorKind::RegenerateSource(src.clone()),
                }
            })
        }
        ChoiceResolution::ManaSourceSelect { payments, .. } => payments
            .get(choice_index)
            .map(|payment| Sem::ManaColorOption {
                color: payment.colored_source().color(),
                kind: ChoiceManaColorKind::ManaSourcePayment(payment.clone()),
            }),
        ChoiceResolution::PolarizationConvert { options } => {
            options.get(choice_index).map(|opt| Sem::ManaColorOption {
                color: opt.source_color,
                kind: ChoiceManaColorKind::Polarization {
                    source_type: opt.source_type,
                    target_color: opt.target_color,
                    cannot_power_spells: opt.cannot_power_spells,
                },
            })
        }
        ChoiceResolution::ManaClaimModeSelect { color, .. } => Some(Sem::ManaColorOption {
            color: ManaColor::from(*color),
            kind: ChoiceManaColorKind::ManaClaimMode {
                is_burst: choice_index == 0,
            },
        }),
        ChoiceResolution::SecretWaysLake | ChoiceResolution::SongOfWindLake => {
            if choice_index == 0 {
                Some(Sem::Skip)
            } else {
                Some(Sem::ManaColorOption {
                    color: ManaColor::Blue,
                    kind: ChoiceManaColorKind::PayBlueForLake,
                })
            }
        }
        ChoiceResolution::FlightDestination { options } => {
            let pos = player.position.unwrap_or(HexCoord::new(0, 0));
            options.get(choice_index).map(|opt| Sem::FlightDestination {
                coord: opt.coord,
                dq: opt.coord.q - pos.q,
                dr: opt.coord.r - pos.r,
                move_cost: opt.move_cost,
            })
        }
        ChoiceResolution::RitualOfPainDiscard { .. } => Some(Sem::RitualOfPainDiscard {
            wound_count: choice_index,
        }),
        ChoiceResolution::CurseMode { .. } => Some(Sem::CurseMode {
            reduce_attack: choice_index == 0,
        }),
        ChoiceResolution::EnemyAttackIndex {
            enemy_instance_id, ..
        } => {
            let enemy_id = lookup_visible_combat_enemy_id(enemy_instance_id, state);
            let (damage, element) = state
                .combat
                .as_ref()
                .and_then(|combat| {
                    combat
                        .enemies
                        .iter()
                        .find(|e| e.instance_id.as_str() == enemy_instance_id.as_str())
                })
                .and_then(crate::combat_resolution::enemy_definition)
                .and_then(|def| def.attacks)
                .and_then(|attacks| attacks.get(choice_index))
                .map(|atk| (Some(atk.damage), Some(atk.element)))
                .unwrap_or((None, None));
            Some(Sem::EnemyAttackIndex {
                enemy_id,
                attack_index: choice_index,
                damage,
                element,
            })
        }
        ChoiceResolution::PuppetMasterMode => match choice_index {
            0 => Some(Sem::PuppetMasterMode { is_keep: true }),
            1 => Some(Sem::PuppetMasterMode { is_keep: false }),
            _ => None,
        },
        ChoiceResolution::PuppetMasterKeepSelect { token_indices } => token_indices
            .get(choice_index)
            .and_then(|&idx| player.keepable_enemy_tokens.get(idx))
            .map(|token| Sem::PuppetMasterToken {
                name: token.name.clone(),
                enemy_id: token.enemy_id.clone(),
                attack: crate::skills::skills_complex::compute_puppet_master_attacks(token).total(),
                armor: token.armor,
                is_keep: true,
            }),
        ChoiceResolution::PuppetMasterSelectToken { token_indices } => token_indices
            .get(choice_index)
            .and_then(|&idx| player.kept_enemy_tokens.get(idx))
            .map(|token| Sem::PuppetMasterToken {
                name: token.name.clone(),
                enemy_id: token.enemy_id.clone(),
                attack: crate::skills::skills_complex::compute_puppet_master_attacks(token).total(),
                armor: token.armor,
                is_keep: false,
            }),
        ChoiceResolution::PuppetMasterUseMode {
            allow_attack,
            allow_block,
            attack_elements,
            block_value,
            block_element,
            ..
        } => {
            let is_attack = crate::skills::skills_complex::puppet_master_use_mode_is_attack(
                *allow_attack,
                *allow_block,
                choice_index,
            )?;
            if is_attack {
                let elements =
                    if crate::combat::has_transform_attacks_cold_fire(state, &player.id) {
                        ElementalValues {
                            cold_fire: attack_elements.total(),
                            ..Default::default()
                        }
                    } else {
                        *attack_elements
                    };
                Some(Sem::PuppetMasterUseMode {
                    is_attack: true,
                    elements,
                })
            } else {
                let mut elements = ElementalValues::default();
                crate::combat::add_to_elemental(&mut elements, *block_element, *block_value);
                Some(Sem::PuppetMasterUseMode {
                    is_attack: false,
                    elements,
                })
            }
        }
        ChoiceResolution::ShapeshiftTypeSelect { card_id, .. } => {
            let target = *crate::skills::skills_complex::shapeshift_target_types(card_id.as_str())
                .get(choice_index)?;
            let (amount, max_amount, element) =
                crate::skills::skills_complex::shapeshift_target_summary(card_id.as_str(), target);
            Some(Sem::ShapeshiftType {
                target,
                amount,
                max_amount,
                element,
            })
        }
        ChoiceResolution::KnowYourPreyOption { options, .. } => {
            options.get(choice_index).cloned().map(Sem::KnowYourPrey)
        }
        ChoiceResolution::SourceOpeningDieSelect { die_ids } => {
            if choice_index == 0 {
                Some(Sem::Skip)
            } else {
                die_ids
                    .get(choice_index - 1)
                    .and_then(|die_id| {
                        state
                            .source
                            .dice
                            .iter()
                            .find(|d| d.id.as_str() == die_id.as_str())
                    })
                    .map(|die| Sem::ManaColorOption {
                        color: die.color,
                        kind: ChoiceManaColorKind::RerollSourceDie,
                    })
            }
        }
        ChoiceResolution::PeacefulMomentConversion { option_map, .. } => {
            option_map.get(choice_index).map(|opt| match opt {
                PeacefulMomentOption::Done => Sem::Done,
                PeacefulMomentOption::HealWound => Sem::PeacefulMomentHealWound,
                PeacefulMomentOption::RefreshUnit { unit_index } => Sem::PeacefulMomentUnit {
                    unit_id: player.units.get(*unit_index).map(|u| u.unit_id.clone()),
                    is_heal: false,
                },
                PeacefulMomentOption::HealUnit { unit_index } => Sem::PeacefulMomentUnit {
                    unit_id: player.units.get(*unit_index).map(|u| u.unit_id.clone()),
                    is_heal: true,
                },
            })
        }
        ChoiceResolution::MysteriousBoxUse {
            revealed_artifact_id,
        } => Some(Sem::CardTarget {
            card_id: revealed_artifact_id.clone(),
            kind: ChoiceCardTargetKind::MysteriousBox {
                mode: match choice_index {
                    0 => MysteriousBoxOptionMode::Basic,
                    1 => MysteriousBoxOptionMode::Powered,
                    _ => MysteriousBoxOptionMode::Skip,
                },
            },
        }),
        ChoiceResolution::MysteriousBoxBannerTarget {
            eligible_unit_instance_ids,
        } => eligible_unit_instance_ids
            .get(choice_index)
            .and_then(|iid| player.units.iter().find(|u| u.instance_id == *iid))
            .map(|u| Sem::UnitTarget {
                unit_id: u.unit_id.clone(),
                action: ChoiceUnitAction::AssignBanner,
            }),
        ChoiceResolution::PvpBlockEffectTarget {
            eligible_unit_ids, ..
        } => eligible_unit_ids
            .get(choice_index)
            .and_then(|uid| {
                state
                    .players
                    .iter()
                    .flat_map(|p| p.units.iter())
                    .find(|u| u.instance_id == *uid)
            })
            .map(|u| Sem::UnitTarget {
                unit_id: u.unit_id.clone(),
                action: ChoiceUnitAction::Select,
            }),
        ChoiceResolution::OrbOfTwilightColor { colors } => {
            colors.get(choice_index).copied().map(|color| Sem::ManaColorOption {
                color,
                kind: ChoiceManaColorKind::OrbOfTwilightFlip,
            })
        }
        ChoiceResolution::MysticalMapSlot { slots } => {
            let pos = player.position.unwrap_or(HexCoord::new(0, 0));
            slots.get(choice_index).copied().map(|coord| Sem::MysticalMapSlot {
                coord,
                dq: coord.q - pos.q,
                dr: coord.r - pos.r,
            })
        }
        ChoiceResolution::TomeOfRelearningGiveSkill { eligible_skill_ids } => eligible_skill_ids
            .get(choice_index)
            .cloned()
            .map(|skill_id| Sem::SkillTarget {
                skill_id,
                action: ChoiceSkillAction::SwapOut,
            }),
        ChoiceResolution::TomeOfRelearningTakeSkill { offer_skill_ids, .. } => offer_skill_ids
            .get(choice_index)
            .cloned()
            .map(|skill_id| Sem::SkillTarget {
                skill_id,
                action: ChoiceSkillAction::Take,
            }),
        ChoiceResolution::Standard
        | ChoiceResolution::BorrowedSkill
        | ChoiceResolution::CrystallizeConsume
        | ChoiceResolution::ManaDrawTakeDie { .. }
        | ChoiceResolution::ManaOverloadColorSelect
        | ChoiceResolution::ManaOverloadBonusSelect { .. }
        | ChoiceResolution::MasterOfChaosGoldChoice
        | ChoiceResolution::MazeUnitSelect { .. } => Some(Sem::EffectDriven),
    }
}

/// Describe specialized resolutions before falling back to their effect descriptions.
pub(crate) fn describe_choice_resolution(
    resolution: &mk_types::pending::ChoiceResolution,
    choice_index: usize,
    state: &GameState,
    player_idx: usize,
) -> Option<String> {
    use ChoiceResolutionOptionSemantics as Sem;
    let semantics =
        describe_choice_resolution_semantics(resolution, choice_index, state, player_idx)?;
    match semantics {
        Sem::Done => Some("Done".to_string()),
        Sem::Skip => Some("Skip".to_string()),
        Sem::UnitTarget { unit_id, action } => Some(match action {
            ChoiceUnitAction::Ready => format!("Ready {}", unit_id),
            ChoiceUnitAction::Heal => format!("Heal {}", unit_id),
            ChoiceUnitAction::Select | ChoiceUnitAction::OfferSelect => {
                format!("Select {}", unit_id)
            }
            ChoiceUnitAction::Disband => format!("Disband {}", unit_id),
            ChoiceUnitAction::AssignBanner => {
                format!("Attach banner to {}", unit_id)
            }
            ChoiceUnitAction::AssignBannerOfCommand => {
                format!("Assign Banner of Command to {}", unit_id)
            }
            ChoiceUnitAction::ReadyWithBudget { remaining_levels } => {
                format!("Ready {} (budget: {})", unit_id, remaining_levels)
            }
            ChoiceUnitAction::ReadyForInfluence { cost } => {
                format!("Ready {} ({cost} Influence)", unit_id)
            }
            ChoiceUnitAction::SpendRival {
                rival_hero,
                wounded,
            } => {
                if wounded {
                    format!("Spend {unit_id} ({rival_hero:?}) [wounded]")
                } else {
                    format!("Spend {unit_id} ({rival_hero:?})")
                }
            }
        }),
        Sem::PeacefulMomentUnit { unit_id, is_heal } => Some(if is_heal {
            unit_id
                .map(|id| format!("Heal {}", id))
                .unwrap_or_else(|| "Heal unit".to_string())
        } else {
            "Refresh unit".to_string()
        }),
        Sem::PeacefulMomentHealWound => Some("Heal wound".to_string()),
        Sem::EnemyTarget {
            instance_id,
            action,
            ..
        } => {
            let name = enemy_name_from_instance(&instance_id, state);
            Some(match action {
                ChoiceEnemyAction::Target => format!("Target {}", name),
                ChoiceEnemyAction::Curse => format!("Curse {}", name),
                ChoiceEnemyAction::Possess => format!("Possess {}", name),
                ChoiceEnemyAction::ReduceArmor => format!(
                    "Armor -{}: {}",
                    mk_data::skills::WOLFS_HOWL_ARMOR_REDUCTION,
                    name
                ),
                ChoiceEnemyAction::ReduceAttack => format!(
                    "Attack -{}: {}",
                    mk_data::skills::WOLFS_HOWL_ATTACK_REDUCTION,
                    name
                ),
            })
        }
        Sem::CardTarget { card_id, kind } => match kind {
            ChoiceCardTargetKind::Boost => Some(format!("Boost {}", card_id)),
            ChoiceCardTargetKind::DiscardThenContinue { destination } => {
                let verb = match destination {
                    HandCardDestination::Discard => "Discard",
                    HandCardDestination::Removed => "Throw away",
                };
                Some(format!("{verb} {}", card_display_name(&card_id)))
            }
            ChoiceCardTargetKind::ShapeshiftTransform => Some(format!("Transform {}", card_id)),
            ChoiceCardTargetKind::DiscardForCrystal => Some(format!("Discard {}", card_id)),
            ChoiceCardTargetKind::InvocationDiscard {
                is_wound: _,
                mana_color,
            } => Some(format!("Discard {} for {:?} mana", card_id, mana_color)),
            ChoiceCardTargetKind::BloodBasicAa => mk_data::cards::get_card(card_id.as_str())
                .map(|def| format!("Gain {}", def.name)),
            ChoiceCardTargetKind::BloodPoweredAa => mk_data::cards::get_card(card_id.as_str())
                .map(|def| format!("Use {}'s powered effect", def.name)),
            ChoiceCardTargetKind::MagicTalentDiscard { .. } => {
                Some(format!("Discard {}", card_display_name(&card_id)))
            }
            ChoiceCardTargetKind::MagicTalentSpell { mode, .. } => Some(match mode {
                EffectMode::Basic => format!("Cast {}", card_id),
                EffectMode::Powered => format!("Cast {} (powered)", card_id),
            }),
            ChoiceCardTargetKind::MagicTalentGain { color } => {
                Some(format!("Gain {} (spend {:?})", card_id, color))
            }
            ChoiceCardTargetKind::MysteriousBox { mode } => Some(match mode {
                MysteriousBoxOptionMode::Basic => {
                    if crate::action_pipeline::is_unit_assigned_banner_artifact(card_id.as_str()) {
                        format!("Attach {} as banner", card_id)
                    } else {
                        format!("Use {} (basic)", card_id)
                    }
                }
                MysteriousBoxOptionMode::Powered => format!("Use {} (powered)", card_id),
                MysteriousBoxOptionMode::Skip => format!("Skip {}", card_id),
            }),
            ChoiceCardTargetKind::MindReadDiscard => {
                Some(format!("Discard {}", card_display_name(&card_id)))
            }
            ChoiceCardTargetKind::MindSteal => {
                Some(format!("Steal {}", card_display_name(&card_id)))
            }
        },
        Sem::ManaColorOption { color, kind } => Some(match kind {
            ChoiceManaColorKind::GainCrystal => format!("Gain {:?} crystal", color),
            ChoiceManaColorKind::ManaRadianceColor => format!("Mana Radiance: {:?}", color),
            ChoiceManaColorKind::SpendBasicMana
            | ChoiceManaColorKind::PureMagicConsume => format!("Spend {:?} mana", color),
            ChoiceManaColorKind::BloodBasicMana(source) => format!(
                "Spend {:?} {:?} for {:?} Advanced Action",
                source.color, source.source_type, color
            ),
            ChoiceManaColorKind::ManaStormDie(basic) => {
                crate::effect_queue::describe_mana_storm_die(basic)
            }
            ChoiceManaColorKind::ManaClaimDie => format!("Claim {:?} die", color),
            ChoiceManaColorKind::ManaDrawDie => format!("Take {:?} die", color),
            ChoiceManaColorKind::ManaClaimMode { is_burst } => {
                if is_burst {
                    format!("Burst: gain 3 {:?} tokens", color)
                } else {
                    format!("Sustained: gain 1 {:?} token/turn (from next turn)", color)
                }
            }
            ChoiceManaColorKind::SpellForgeCrystal(basic) => {
                crate::effect_queue::describe_spell_forge_crystal(basic)
            }
            ChoiceManaColorKind::ManaBoltToken {
                combat_type,
                element,
                amount,
            } => format!(
                "Spend {:?} mana → {} {:?} {:?} Attack",
                color, amount, combat_type, element
            ),
            ChoiceManaColorKind::SacrificePair {
                color_b,
                combat_type,
                element,
                amount_per_pair,
                pair_count,
            } => format!(
                "Sacrifice {} {:?}+{:?} pair(s) → {} {:?} {:?} Attack",
                pair_count,
                color,
                color_b,
                amount_per_pair * pair_count,
                combat_type,
                element
            ),
            ChoiceManaColorKind::RegenerateSource(src) => match src {
                RegenerateManaSource::Token(c) => format!("Spend {:?} token", c),
                RegenerateManaSource::Crystal(c) => format!("Spend {:?} crystal", c),
                RegenerateManaSource::SourceDie(c) => format!("Take {:?} die", c),
            },
            ChoiceManaColorKind::ManaSourcePayment(payment) => payment.describe(),
            ChoiceManaColorKind::Polarization {
                source_type,
                target_color,
                cannot_power_spells,
            } => {
                if cannot_power_spells {
                    format!(
                        "{:?} {:?} → {:?} (cannot power Spells)",
                        source_type, color, target_color
                    )
                } else {
                    format!("{:?} {:?} → {:?}", source_type, color, target_color)
                }
            }
            ChoiceManaColorKind::PayBlueForLake => "Pay Blue mana for lake movement".to_string(),
            ChoiceManaColorKind::RerollSourceDie => format!("Reroll {:?} die", color),
            ChoiceManaColorKind::OrbOfTwilightFlip => match color {
                ManaColor::Black => "Change Black die to Gold".to_string(),
                ManaColor::Gold => "Change Gold die to Black".to_string(),
                other => format!("Flip {:?} die", other),
            },
        }),
        Sem::RitualOfPainDiscard { wound_count } => Some(if wound_count == 0 {
            "Skip".to_string()
        } else {
            format!("Throw away {} wound(s)", wound_count)
        }),
        Sem::BloodPoweredWoundDestination { to_discard } => Some(if to_discard {
            "Wound to discard".to_string()
        } else {
            "Wound to hand".to_string()
        }),
        Sem::CurseMode { reduce_attack } => Some(if reduce_attack {
            format!("Attack -{}", mk_data::skills::CURSE_ATTACK_REDUCTION)
        } else {
            format!("Armor -{}", mk_data::skills::CURSE_ARMOR_REDUCTION)
        }),
        Sem::EnemyAttackIndex { attack_index, .. } => {
            Some(format!("Target attack {}", attack_index + 1))
        }
        Sem::DodgeAndWeaveTarget {
            target_id,
            attack_index,
            ..
        } => {
            let reduction = crate::effect_queue::dodge_and_weave::DODGE_AND_WEAVE_ATTACK_REDUCTION;
            if state.pvp_combat.is_some() {
                if target_id == crate::pvp::PVP_HERO_ATTACK_TARGET {
                    Some(format!("Attack -{reduction}: Opponent Attack"))
                } else {
                    let name = state
                        .pvp_combat
                        .as_deref()
                        .and_then(|pvp| {
                            let (attacker_idx, _) = crate::pvp::pvp_attacker_and_blocker_idx(pvp);
                            state.players.get(attacker_idx)
                        })
                        .and_then(|attacker| {
                            attacker
                                .units
                                .iter()
                                .find(|u| u.instance_id.as_str() == target_id.as_str())
                        })
                        .and_then(|unit| mk_data::units::get_unit(unit.unit_id.as_str()))
                        .map(|def| def.name)
                        .unwrap_or(target_id.as_str());
                    Some(format!("Attack -{reduction}: {name}"))
                }
            } else {
                let name = enemy_name_from_instance(&target_id, state);
                let multi = state
                    .combat
                    .as_deref()
                    .and_then(|combat| {
                        combat
                            .enemies
                            .iter()
                            .find(|e| e.instance_id.as_str() == target_id.as_str())
                    })
                    .and_then(crate::combat_resolution::enemy_definition)
                    .is_some_and(|def| mk_data::enemies::attack_count(def) > 1);
                if multi {
                    Some(format!(
                        "Attack -{reduction}: {name} (attack {})",
                        attack_index + 1
                    ))
                } else {
                    Some(format!("Attack -{reduction}: {name}"))
                }
            }
        }
        Sem::PuppetMasterMode { is_keep } => Some(if is_keep {
            "Keep a defeated enemy token".to_string()
        } else {
            "Expend a kept enemy token".to_string()
        }),
        Sem::PuppetMasterToken { name, is_keep, .. } => Some(if is_keep {
            format!("Keep {} token", name)
        } else {
            format!("Use {} token", name)
        }),
        Sem::PuppetMasterUseMode {
            is_attack,
            elements,
        } => {
            let mut parts = Vec::new();
            for (element, amount) in [
                (Element::Physical, elements.physical),
                (Element::Fire, elements.fire),
                (Element::Ice, elements.ice),
                (Element::ColdFire, elements.cold_fire),
            ] {
                if amount > 0 {
                    parts.push(format!("{} {:?}", amount, element));
                }
            }
            let summary = if parts.is_empty() {
                format!("0 {:?}", Element::Physical)
            } else {
                parts.join(" + ")
            };
            Some(if is_attack {
                format!("{} Attack", summary)
            } else {
                format!("{} Block", summary)
            })
        }
        Sem::ShapeshiftType { target, amount, .. } => Some(match amount {
            Some(amount) => format!("{} {:?}", amount, target),
            None => format!("{:?}", target),
        }),
        Sem::KnowYourPrey(opt) => Some(opt.to_string()),
        Sem::CallToArmsAbility {
            unit_id,
            ability_index,
        } => crate::effect_queue::describe_call_to_arms_ability(&unit_id, ability_index),
        Sem::FlightDestination {
            coord, move_cost, ..
        } => Some(if move_cost == 0 {
            format!("Fly to {} (free)", coord)
        } else {
            format!("Fly to {} (Move {})", coord, move_cost)
        }),
        Sem::MysticalMapSlot { coord, .. } => {
            Some(format!("Reveal tile at ({}, {})", coord.q, coord.r))
        }
        Sem::SkillTarget { skill_id, action } => Some(match action {
            ChoiceSkillAction::SwapOut => format!("Swap out {}", skill_display_name(&skill_id)),
            ChoiceSkillAction::Take => format!("Take {}", skill_display_name(&skill_id)),
        }),
        Sem::EffectDriven => None,
    }
}

#[cfg(test)]
mod pvp_label_tests {
    use super::*;
    use mk_data::scenarios::{full_conquest_2p, SCENARIO_FULL_CONQUEST_2P};
    use mk_types::enums::Hero;

    #[test]
    fn enemy_name_from_instance_labels_player_id_as_opponent_attack() {
        let state = crate::setup::create_multiplayer_game(
            1,
            &[Hero::Tovak, Hero::Arythea],
            full_conquest_2p(),
            SCENARIO_FULL_CONQUEST_2P,
        );
        assert_eq!(enemy_name_from_instance("player_0", &state), "Opponent Attack");
    }
}

#[cfg(test)]
mod faction_token_choice_label_tests {
    use super::*;
    use mk_data::skills::{
        SKILL_ARYTHEA_BURNING_POWER, SKILL_ARYTHEA_DARK_PATHS, SKILL_TOVAK_DOUBLE_TIME,
        SKILL_TOVAK_SHIELD_MASTERY,
    };
    use mk_types::effect::CardEffect;
    use mk_types::enums::{Hero, ManaColor};
    use mk_types::hex::HexCoord;
    use mk_types::ids::SkillId;
    use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};

    fn test_state() -> GameState {
        crate::setup::create_solo_game(42, Hero::Arythea)
    }

    fn pending_noop_choice(count: usize, resolution: ChoiceResolution) -> ActivePending {
        ActivePending::Choice(PendingChoice {
            card_id: None,
            skill_id: None,
            unit_instance_id: None,
            options: vec![CardEffect::Noop; count],
            continuation: Vec::new(),
            movement_bonus_applied: false,
            resolution,
        })
    }

    #[test]
    fn orb_of_twilight_choice_options_have_descriptive_labels() {
        let state = test_state();
        let active = pending_noop_choice(
            2,
            ChoiceResolution::OrbOfTwilightColor {
                colors: vec![ManaColor::Black, ManaColor::Gold],
            },
        );
        let desc = describe_pending(&active, &state.players[0], &state);
        assert_eq!(desc.label, "Orb of Twilight: Choose a die to flip");
        let labels: Vec<&str> = desc.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["Change Black die to Gold", "Change Gold die to Black"]
        );
        assert_eq!(
            describe_choice_option(&active, &state.players[0], &state, 0).as_deref(),
            Some("Change Black die to Gold")
        );
        assert_eq!(
            describe_choice_option(&active, &state.players[0], &state, 1).as_deref(),
            Some("Change Gold die to Black")
        );
    }

    #[test]
    fn mystical_map_slot_choice_options_have_descriptive_labels() {
        let state = test_state();
        let active = pending_noop_choice(
            2,
            ChoiceResolution::MysticalMapSlot {
                slots: vec![HexCoord::new(2, -1), HexCoord::new(-1, 2)],
            },
        );
        let desc = describe_pending(&active, &state.players[0], &state);
        assert_eq!(desc.label, "Mystical Map: Choose a tile to reveal");
        let labels: Vec<&str> = desc.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["Reveal tile at (2, -1)", "Reveal tile at (-1, 2)"]
        );
    }

    #[test]
    fn tome_of_relearning_give_and_take_skill_options_have_descriptive_labels() {
        let state = test_state();
        let give_active = pending_noop_choice(
            2,
            ChoiceResolution::TomeOfRelearningGiveSkill {
                eligible_skill_ids: vec![
                    SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
                    SkillId::from(SKILL_ARYTHEA_BURNING_POWER),
                ],
            },
        );
        let give_desc = describe_pending(&give_active, &state.players[0], &state);
        assert_eq!(
            give_desc.label,
            "Tome of Relearning: Choose a skill to swap out"
        );
        let give_labels: Vec<&str> = give_desc.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            give_labels,
            vec![
                "Swap out Arythea Dark Paths",
                "Swap out Arythea Burning Power",
            ]
        );

        let take_active = pending_noop_choice(
            2,
            ChoiceResolution::TomeOfRelearningTakeSkill {
                give_skill_id: SkillId::from(SKILL_ARYTHEA_DARK_PATHS),
                offer_skill_ids: vec![
                    SkillId::from(SKILL_TOVAK_DOUBLE_TIME),
                    SkillId::from(SKILL_TOVAK_SHIELD_MASTERY),
                ],
            },
        );
        let take_desc = describe_pending(&take_active, &state.players[0], &state);
        assert_eq!(
            take_desc.label,
            "Tome of Relearning: Choose a skill to take"
        );
        let take_labels: Vec<&str> = take_desc.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            take_labels,
            vec!["Take Tovak Double Time", "Take Tovak Shield Mastery"]
        );
    }
}
