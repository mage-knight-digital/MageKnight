//! Public-only narration and attribution for broadcast choice events.
//!
//! Do not fall back to owner-facing labels or debug formatting here. A new
//! choice resolution must be explicitly classified before it can compile.

use mk_types::effect::CardEffect;
use mk_types::enums::{HandCardDestination, ManaColor};
use mk_types::ids::{CardId, SkillId};
use mk_types::modifier::{ModifierEffect, RuleOverride};
use mk_types::pending::{ActivePending, ChoiceResolution, UnitAbilityChoiceOption};
use mk_types::state::{GameState, PlayerState};

/// Only identities already visible in a client snapshot may be attributed.
/// Hidden historical sources are omitted because the state has no public-history ledger.
pub(crate) fn public_card_source(state: &GameState, card: Option<&CardId>) -> Option<CardId> {
    card.filter(|id| {
        state
            .players
            .iter()
            .any(|player| player.play_area.contains(id))
            || state.offers.advanced_actions.contains(id)
            || state.offers.spells.contains(id)
    })
    .cloned()
}

pub(crate) fn public_skill_source(state: &GameState, skill: Option<&SkillId>) -> Option<SkillId> {
    skill
        .filter(|id| {
            state.offers.common_skills.contains(id)
                || state
                    .players
                    .iter()
                    .any(|player| player.skills.contains(id))
        })
        .cloned()
}

/// Describe only effects whose existing description is known to contain public data.
/// Unknown effects and modifiers intentionally return no description.
pub(crate) fn public_effect_description(effect: &CardEffect) -> Option<String> {
    match effect {
        CardEffect::GainMove { .. }
        | CardEffect::GainInfluence { .. }
        | CardEffect::GainAttack { .. }
        | CardEffect::GainBlock { .. }
        | CardEffect::GainHealing { .. }
        | CardEffect::GainMana { .. }
        | CardEffect::DrawCards { .. }
        | CardEffect::GainFame { .. }
        | CardEffect::ChangeReputation { .. }
        | CardEffect::GainCrystal { .. }
        | CardEffect::TakeWound
        | CardEffect::ReadyUnit { .. }
        | CardEffect::HealUnit { .. }
        | CardEffect::Cure { .. }
        | CardEffect::CardBoost { .. }
        | CardEffect::HandLimitBonus { .. }
        | CardEffect::ConvertManaToCrystal
        | CardEffect::Training { .. }
        | CardEffect::Decompose { .. }
        | CardEffect::EnergyFlow { .. }
        | CardEffect::PureMagic { .. }
        | CardEffect::ManaDrawPowered { .. }
        | CardEffect::DiscardForBonus { .. }
        | CardEffect::MaximalEffect { .. }
        | CardEffect::DiscardForAttack { .. }
        | CardEffect::DiscardCardsForAttack { .. }
        | CardEffect::ManaBolt { .. }
        | CardEffect::ManaClaim { .. }
        | CardEffect::SelectUnitForModifier { .. }
        | CardEffect::SongOfWindPowered { .. }
        | CardEffect::RushOfAdrenaline { .. }
        | CardEffect::DodgeAndWeave { .. }
        | CardEffect::PowerOfCrystalsBasic
        | CardEffect::PowerOfCrystalsPowered { .. }
        | CardEffect::CrystalMasteryBasic
        | CardEffect::CrystalMasteryPowered
        | CardEffect::ManaMeltdown { .. }
        | CardEffect::MindRead { .. }
        | CardEffect::WingsOfNight
        | CardEffect::BannerOfFearPowered
        | CardEffect::PossessEnemy
        | CardEffect::Meditation { .. }
        | CardEffect::GrantWoundImmunity
        | CardEffect::ReadyAllUnits
        | CardEffect::HealAllUnits
        | CardEffect::ActivateBannerProtection
        | CardEffect::FamePerEnemyDefeated { .. }
        | CardEffect::RollDieForWound { .. }
        | CardEffect::CircletOfProficiencyBasic
        | CardEffect::CircletOfProficiencyPowered
        | CardEffect::GainAttackBowResolved { .. }
        | CardEffect::ScheduleEndTurn { .. }
        | CardEffect::Disease
        | CardEffect::DiscardForCrystal { .. }
        | CardEffect::Sacrifice
        | CardEffect::AttackWithDefeatBonus { .. }
        | CardEffect::ReadyUnitsBudget { .. }
        | CardEffect::ReadyUnitsForInfluence { .. }
        | CardEffect::RollForCrystals { .. }
        | CardEffect::DruidicStaffMove
        | CardEffect::SelectHexForCostReduction { .. }
        | CardEffect::SelectTerrainForCostReduction { .. } => effect.describe(),
        CardEffect::SelectCombatEnemy { .. } => Some("Target enemy".to_string()),
        CardEffect::ApplyModifier {
            effect: modifier, ..
        } => match modifier {
            ModifierEffect::RuleOverride { rule } => match rule {
                RuleOverride::IgnoreFortification
                | RuleOverride::IgnoreReputation
                | RuleOverride::IgnoreRampagingProvoke
                | RuleOverride::WoundsPlayableSideways
                | RuleOverride::GoldAsBlack
                | RuleOverride::BlackAsGold
                | RuleOverride::BlackAsAnyColor
                | RuleOverride::GoldAsAnyColor
                | RuleOverride::TerrainDayNightSwap
                | RuleOverride::SourceBlocked
                | RuleOverride::ExtraSourceDie
                | RuleOverride::MoveCardsInCombat
                | RuleOverride::InfluenceCardsInCombat
                | RuleOverride::ExtendedExplore
                | RuleOverride::UnitsCannotAbsorbDamage
                | RuleOverride::SpaceBendingAdjacency
                | RuleOverride::TimeBendingActive
                | RuleOverride::NoExploration
                | RuleOverride::AllowGoldAtNight
                | RuleOverride::AllowBlackAtDay
                | RuleOverride::GarrisonRevealDistance2
                | RuleOverride::CannotRecruit
                | RuleOverride::IgnoreWallCost => effect.describe(),
            },
            ModifierEffect::LeadershipBonus { .. }
            | ModifierEffect::MoveToAttackConversion { .. }
            | ModifierEffect::InfluenceToBlockConversion { .. }
            | ModifierEffect::CombatValue { .. }
            | ModifierEffect::MovementCardBonus { .. }
            | ModifierEffect::SidewaysValue { .. }
            | ModifierEffect::AbilityNullifier { .. }
            | ModifierEffect::EnemySkipAttack
            | ModifierEffect::RemoveResistances
            | ModifierEffect::DefeatIfBlocked
            | ModifierEffect::AddSiegeToAttacks
            | ModifierEffect::TransformAttacksColdFire
            | ModifierEffect::ColdToughnessBlock { .. }
            | ModifierEffect::RecruitDiscount { .. }
            | ModifierEffect::RecruitmentBonus { .. }
            | ModifierEffect::UnitCombatBonus { .. }
            | ModifierEffect::UnitArmorBonus { .. }
            | ModifierEffect::BannerGloryFameTracking { .. }
            | ModifierEffect::SavageHarvesting { .. } => effect.describe(),
            _ => None,
        },
        CardEffect::DiscardCost { then_effect, .. } => {
            Some(match public_effect_description(then_effect) {
                Some(description) => format!("Discard card → {description}"),
                None => "Discard card".to_string(),
            })
        }
        CardEffect::Compound { effects } | CardEffect::Choice { options: effects } => {
            let descriptions: Vec<_> = effects
                .iter()
                .filter_map(public_effect_description)
                .collect();
            if descriptions.is_empty() {
                None
            } else {
                Some(
                    descriptions.join(if matches!(effect, CardEffect::Choice { .. }) {
                        " OR "
                    } else {
                        ", "
                    }),
                )
            }
        }
        CardEffect::Conditional { then_effect, .. } => public_effect_description(then_effect),
        CardEffect::Scaling { base_effect, .. } => public_effect_description(base_effect),
        CardEffect::TerrainBasedBlock { .. } => effect.describe(),
        _ => None,
    }
}

/// Format an indexed choice for a room-wide event, with no owner-label fallback.
pub(crate) fn public_choice_description(
    pending: &ActivePending,
    player: &PlayerState,
    state: &GameState,
    player_idx: usize,
    index: usize,
) -> Option<String> {
    match pending {
        ActivePending::Choice(choice) => {
            let effect = choice.options.get(index)?;
            let safe_effect = || public_effect_description(effect);
            match &choice.resolution {
                ChoiceResolution::MysteriousBoxUse {
                    revealed_artifact_id,
                } => Some(match index {
                    0 if crate::action_pipeline::is_unit_assigned_banner_artifact(
                        revealed_artifact_id.as_str(),
                    ) =>
                    {
                        "Attach revealed artifact as banner → Gain 1 Fame".to_string()
                    }
                    0 | 1 => {
                        let mode = if index == 0 { "basic" } else { "powered" };
                        let label = format!("Use artifact ({mode})");
                        match safe_effect() {
                            Some(effect) => format!("{label} → {effect}"),
                            None => label,
                        }
                    }
                    _ => "Skip revealed artifact".to_string(),
                }),
                ChoiceResolution::DiscardThenContinue { destination, .. } => {
                    let fallback = match destination {
                        HandCardDestination::Discard => "Discard a card",
                        HandCardDestination::Removed => "Throw away a card",
                    };
                    Some(safe_effect().unwrap_or_else(|| fallback.to_string()))
                }
                ChoiceResolution::MagicTalentDiscardSelect { .. } => {
                    Some("Discard a card".to_string())
                }
                ChoiceResolution::InvocationDiscard { options } => options
                    .get(index)
                    .map(|option| format!("Discard a card for {:?} mana", option.mana_color)),
                ChoiceResolution::DiscardForCrystalSelect { optional, .. } => Some(
                    if *optional && index == 0 {
                        "Skip"
                    } else {
                        "Discard a card for a crystal"
                    }
                    .to_string(),
                ),
                ChoiceResolution::OrbOfTwilightColor { colors } => {
                    colors.get(index).map(|color| match color {
                        ManaColor::Black => "Change Black die to Gold".to_string(),
                        ManaColor::Gold => "Change Gold die to Black".to_string(),
                        other => format!("Flip {other:?} die"),
                    })
                }
                ChoiceResolution::MysticalMapSlot { slots } => slots
                    .get(index)
                    .map(|coord| format!("Reveal tile at ({}, {})", coord.q, coord.r)),
                ChoiceResolution::TomeOfRelearningGiveSkill { eligible_skill_ids } => {
                    eligible_skill_ids
                        .get(index)
                        .map(|id| format!("Swap out {}", id.as_str()))
                }
                ChoiceResolution::TomeOfRelearningTakeSkill { offer_skill_ids, .. } => {
                    offer_skill_ids
                        .get(index)
                        .map(|id| format!("Take {}", id.as_str()))
                }
                ChoiceResolution::MazeUnitSelect {
                    eligible_unit_indices,
                    ..
                } => eligible_unit_indices.get(index).map(|unit_idx_opt| match unit_idx_opt {
                    None => "Enter alone (no unit)".to_string(),
                    Some(unit_idx) => state.players[player_idx]
                        .units
                        .get(*unit_idx)
                        .and_then(|u| mk_data::units::get_unit(u.unit_id.as_str()))
                        .map(|def| def.name.to_string())
                        .unwrap_or_else(|| "Bring unit".to_string()),
                }),
                // Both Shapeshift steps target an unplayed card still private in hand.
                ChoiceResolution::ShapeshiftCardSelect { .. } => {
                    Some("Select a card to transform".to_string())
                }
                ChoiceResolution::ShapeshiftTypeSelect { .. } => {
                    Some("Transform card type".to_string())
                }
                ChoiceResolution::BoostTarget { .. } => Some("Boost a card".to_string()),
                // The borrowed unit sits face up in the Unit Offer, so its ability is public.
                ChoiceResolution::CallToArmsAbilitySelect {
                    unit_id,
                    ability_indices,
                } => ability_indices.get(index).and_then(|&ability_index| {
                    crate::effect_queue::describe_call_to_arms_ability(unit_id, ability_index)
                }),
                ChoiceResolution::Standard
                | ChoiceResolution::BorrowedSkill
                | ChoiceResolution::CrystallizeConsume
                | ChoiceResolution::ManaDrawTakeDie { .. }
                | ChoiceResolution::ManaOverloadColorSelect
                | ChoiceResolution::ManaOverloadBonusSelect { .. }
                | ChoiceResolution::MasterOfChaosGoldChoice => {
                    Some(safe_effect().unwrap_or_else(|| "Choose an option".to_string()))
                }
                ChoiceResolution::PureMagicConsume { .. } => {
                    let payment = crate::choice_description::describe_choice_resolution(
                        &choice.resolution,
                        index,
                        state,
                        player_idx,
                    )?;
                    Some(match safe_effect() {
                        Some(effect) => format!("{payment} → {effect}"),
                        None => payment,
                    })
                }
                // These variants describe public mana, units, offers, combat, or visible card play.
                // Call the specialized formatter directly; never its owner/debug fallback.
                ChoiceResolution::ReadyUnitTarget { .. }
                | ChoiceResolution::HealUnitTarget { .. }
                | ChoiceResolution::UniversalPowerMana { .. }
                | ChoiceResolution::SecretWaysLake
                | ChoiceResolution::FlightDestination { .. }
                | ChoiceResolution::RegenerateMana { .. }
                | ChoiceResolution::DuelingTarget { .. }
                | ChoiceResolution::PolarizationConvert { .. }
                | ChoiceResolution::CurseTarget { .. }
                | ChoiceResolution::CurseMode { .. }
                | ChoiceResolution::EnemyAttackIndex { .. }
                | ChoiceResolution::ForkedLightningTarget { .. }
                | ChoiceResolution::KnowYourPreyTarget { .. }
                | ChoiceResolution::KnowYourPreyOption { .. }
                | ChoiceResolution::PuppetMasterMode
                | ChoiceResolution::PuppetMasterKeepSelect { .. }
                | ChoiceResolution::PuppetMasterSelectToken { .. }
                | ChoiceResolution::PuppetMasterUseMode { .. }
                | ChoiceResolution::RitualOfPainDiscard { .. }
                | ChoiceResolution::NaturesVengeanceTarget { .. }
                | ChoiceResolution::WolfsHowlArmorTarget { .. }
                | ChoiceResolution::WolfsHowlAttackTarget { .. }
                | ChoiceResolution::SourceOpeningDieSelect { .. }
                | ChoiceResolution::EnergyFlowTarget { .. }
                | ChoiceResolution::EnergyFlowSpendRivalUnit { .. }
                | ChoiceResolution::ManaBoltTokenSelect { .. }
                | ChoiceResolution::SacrificePairSelect { .. }
                | ChoiceResolution::ManaClaimDieSelect { .. }
                | ChoiceResolution::ManaDrawDieSelect { .. }
                | ChoiceResolution::ManaClaimModeSelect { .. }
                | ChoiceResolution::ManaSourceSelect { .. }
                | ChoiceResolution::SongOfWindLake
                | ChoiceResolution::SelectUnitModifier { .. }
                | ChoiceResolution::PowerOfCrystalsGainColor { .. }
                | ChoiceResolution::CrystalMasteryGainColor { .. }
                | ChoiceResolution::ManaStormDieSelect { .. }
                | ChoiceResolution::SpellForgeCrystal { .. }
                | ChoiceResolution::PeacefulMomentConversion { .. }
                | ChoiceResolution::BloodBasicManaSelect { .. }
                | ChoiceResolution::BloodBasicAaSelect { .. }
                | ChoiceResolution::BloodPoweredWoundSelect
                | ChoiceResolution::BloodPoweredAaSelect
                | ChoiceResolution::DodgeAndWeaveAttackTarget { .. }
                | ChoiceResolution::MagicTalentSpellSelect { .. }
                | ChoiceResolution::MagicTalentGainSelect { .. }
                | ChoiceResolution::ManaMeltdownGainCrystal { .. }
                | ChoiceResolution::ManaMeltdownColorSelect { .. }
                | ChoiceResolution::MindReadColorSelect { .. }
                | ChoiceResolution::MindReadRivalDiscard { .. }
                | ChoiceResolution::MindStealSelect { .. }
                | ChoiceResolution::CallToArmsUnitSelect { .. }
                | ChoiceResolution::FreeRecruitTarget { .. }
                | ChoiceResolution::FreeRecruitDisband { .. }
                | ChoiceResolution::BannerOfCommandAssign { .. }
                | ChoiceResolution::MysteriousBoxBannerTarget { .. }
                | ChoiceResolution::WingsOfNightTarget { .. }
                | ChoiceResolution::BannerOfFearTarget { .. }
                | ChoiceResolution::PossessEnemyTarget { .. }
                | ChoiceResolution::ReadyUnitsBudgetSelect { .. }
                | ChoiceResolution::ReadyUnitsForInfluenceSelect { .. }
                | ChoiceResolution::PvpBlockEffectTarget { .. } => {
                    crate::choice_description::describe_choice_resolution(
                        &choice.resolution,
                        index,
                        state,
                        player_idx,
                    )
                    .or_else(safe_effect)
                    .or_else(|| Some("Choose an option".to_string()))
                }
            }
        }
        ActivePending::UnitAbilityChoice { options, .. } => {
            let option = options.get(index)?;
            // Explicitly classify each unit option before publishing its label.
            match option {
                UnitAbilityChoiceOption::ScoutPeekHex { .. } => Some("Scout an enemy".to_string()),
                UnitAbilityChoiceOption::ScoutPeekPile { .. } => {
                    Some("Scout a draw pile".to_string())
                }
                UnitAbilityChoiceOption::GainMove { .. }
                | UnitAbilityChoiceOption::GainInfluence { .. }
                | UnitAbilityChoiceOption::GainAttack { .. }
                | UnitAbilityChoiceOption::GainBlock { .. }
                | UnitAbilityChoiceOption::GainManaToken { .. }
                | UnitAbilityChoiceOption::GainColdFireAttack { .. }
                | UnitAbilityChoiceOption::GainColdFireBlock { .. }
                | UnitAbilityChoiceOption::TransformAttacksToColdFire
                | UnitAbilityChoiceOption::AddSiegeToAllAttacks => {
                    Some(crate::choice_description::describe_unit_choice(option))
                }
            }
        }
        ActivePending::SelectCombatEnemy { .. }
        | ActivePending::DeepMineChoice { .. }
        | ActivePending::SourceOpeningDieChoice { .. } => {
            crate::choice_description::describe_choice_option(pending, player, state, index)
        }
        // No other pending variant resolves with ResolveChoice.
        ActivePending::DiscardForBonus(_)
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
        | ActivePending::VolkareAttack(_)
        | ActivePending::GhostlyAttack(_)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::create_two_player_game;
    use mk_types::{
        enums::{EnemyColor, Hero},
        ids::UnitInstanceId,
    };
    const SCOUT_UNIT: &str = "scouts_1";

    #[test]
    fn scout_pile_choice_keeps_target_private_in_public_event() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let pending = ActivePending::UnitAbilityChoice {
            unit_instance_id: UnitInstanceId::from(SCOUT_UNIT),
            options: vec![UnitAbilityChoiceOption::ScoutPeekPile {
                color: EnemyColor::Green,
                fame_bonus: 0,
            }],
            wound_self: false,
            remaining_choices: 0,
        };
        assert_eq!(
            crate::choice_description::describe_choice_option(
                &pending,
                &state.players[0],
                &state,
                0
            )
            .as_deref(),
            Some("Scout Green draw pile")
        );
        assert_eq!(
            public_choice_description(&pending, &state.players[0], &state, 0, 0).as_deref(),
            Some("Scout a draw pile")
        );
    }

    #[test]
    fn scout_hex_choice_keeps_target_private_in_public_event() {
        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let pending = ActivePending::UnitAbilityChoice {
            unit_instance_id: UnitInstanceId::from(SCOUT_UNIT),
            options: vec![UnitAbilityChoiceOption::ScoutPeekHex {
                coord: mk_types::hex::HexCoord::new(1, -2),
                enemy_index: 1,
                fame_bonus: 0,
            }],
            wound_self: false,
            remaining_choices: 0,
        };
        assert_eq!(
            crate::choice_description::describe_choice_option(
                &pending,
                &state.players[0],
                &state,
                0
            )
            .as_deref(),
            Some("Scout enemy 2 at (1, -2)")
        );
        assert_eq!(
            public_choice_description(&pending, &state.players[0], &state, 0, 0).as_deref(),
            Some("Scout an enemy")
        );
    }

    #[test]
    fn select_combat_enemy_keeps_static_public_description() {
        let effect = CardEffect::SelectCombatEnemy {
            template: mk_types::pending::SelectEnemyTemplate {
                armor_change: -3,
                armor_minimum: 1,
                fortified_armor_change: Some(-6),
                ..mk_types::pending::SelectEnemyTemplate::new()
            },
        };
        assert_eq!(
            effect.describe().as_deref(),
            Some("Enemy Armor -3/-6 if fortified (min 1)")
        );
        assert_eq!(
            public_effect_description(&effect).as_deref(),
            Some("Target enemy")
        );
    }

    #[test]
    fn call_to_arms_ability_select_returns_label_or_none_without_generic_fallback() {
        use mk_data::units::UNIT_GUARDIAN_GOLEMS;
        use mk_types::{ids::UnitId, pending::PendingChoice};

        const UNKNOWN_UNIT: &str = "unknown_unit_id";

        let state = create_two_player_game(42, Hero::Arythea, Hero::Tovak);
        let make_pending = |unit_id: &str, ability_indices: Vec<usize>, option_count: usize| {
            ActivePending::Choice(PendingChoice {
                card_id: None,
                skill_id: None,
                unit_instance_id: None,
                options: vec![CardEffect::Noop; option_count],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::CallToArmsAbilitySelect {
                    unit_id: UnitId::from(unit_id),
                    ability_indices,
                },
            })
        };

        let valid = make_pending(UNIT_GUARDIAN_GOLEMS, vec![0, 2], 2);
        assert_eq!(
            public_choice_description(&valid, &state.players[0], &state, 0, 0).as_deref(),
            Some("Attack 2 Physical")
        );
        assert_eq!(
            public_choice_description(&valid, &state.players[0], &state, 0, 1).as_deref(),
            Some("Block 4 Fire (Red mana)")
        );

        // `options` has an entry at index 0/1 so `choice.options.get(index)?` does not mask
        // invalid `ability_indices` entries or unknown unit IDs.
        let invalid_slot = make_pending(UNIT_GUARDIAN_GOLEMS, vec![99], 1);
        assert_eq!(
            public_choice_description(&invalid_slot, &state.players[0], &state, 0, 0),
            None
        );

        let short_indices = make_pending(UNIT_GUARDIAN_GOLEMS, vec![0], 2);
        assert_eq!(
            public_choice_description(&short_indices, &state.players[0], &state, 0, 1),
            None
        );

        let unknown_unit = make_pending(UNKNOWN_UNIT, vec![0], 1);
        assert_eq!(
            public_choice_description(&unknown_unit, &state.players[0], &state, 0, 0),
            None
        );
    }

    #[test]
    fn recruitment_bonus_has_public_effect_description() {
        use mk_types::modifier::{ModifierDuration, ModifierScope};

        let basic = CardEffect::ApplyModifier {
            effect: ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 1,
                fame_per_recruit: 0,
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        };
        let powered = CardEffect::ApplyModifier {
            effect: ModifierEffect::RecruitmentBonus {
                reputation_per_recruit: 1,
                fame_per_recruit: 1,
            },
            duration: ModifierDuration::Turn,
            scope: ModifierScope::SelfScope,
        };
        assert_eq!(
            public_effect_description(&basic).as_deref(),
            Some("+1 Rep per recruit")
        );
        assert_eq!(
            public_effect_description(&powered).as_deref(),
            Some("+1 Rep, +1 Fame per recruit")
        );
    }

    #[test]
    fn shapeshift_type_select_redacts_card_and_target_in_public_event() {
        use mk_data::cards::{
            CARD_DETERMINATION, CARD_MARCH, CARD_RAGE, CARD_STAMINA, CARD_SWIFTNESS,
        };
        use mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT;
        use mk_types::pending::PendingChoice;

        let state = create_two_player_game(42, Hero::Braevalar, Hero::Tovak);
        let cases = [
            (CARD_SWIFTNESS, ["2 Attack", "2 Block"]),
            (CARD_MARCH, ["Attack", "Block"]),
            (CARD_STAMINA, ["Attack", "Block"]),
            (CARD_DETERMINATION, ["Move", "5 Attack"]),
            (CARD_RAGE, ["Move", "4 Block"]),
        ];

        for (card_id, expected_owner_labels) in cases {
            let pending = ActivePending::Choice(PendingChoice {
                card_id: None,
                skill_id: Some(SkillId::from(SKILL_BRAEVALAR_SHAPESHIFT)),
                unit_instance_id: None,
                options: vec![CardEffect::Noop; expected_owner_labels.len()],
                continuation: Vec::new(),
                movement_bonus_applied: false,
                resolution: ChoiceResolution::ShapeshiftTypeSelect {
                    card_id: CardId::from(card_id),
                    hand_index: 0,
                },
            });

            for (index, expected_owner) in expected_owner_labels.iter().enumerate() {
                assert_eq!(
                    crate::choice_description::describe_choice_option(
                        &pending,
                        &state.players[0],
                        &state,
                        index,
                    )
                    .as_deref(),
                    Some(*expected_owner),
                    "owner-facing label must remain intact for {card_id} option {index}"
                );
                assert_eq!(
                    public_choice_description(&pending, &state.players[0], &state, 0, index)
                        .as_deref(),
                    Some("Transform card type"),
                    "public description must stay invariant for {card_id} option {index}"
                );
            }

            assert_eq!(
                public_choice_description(
                    &pending,
                    &state.players[0],
                    &state,
                    0,
                    expected_owner_labels.len(),
                ),
                None,
                "out-of-bounds option index must return None for {card_id}"
            );
        }
    }
}
