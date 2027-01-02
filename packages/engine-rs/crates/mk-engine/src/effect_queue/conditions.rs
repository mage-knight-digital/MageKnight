//! Resolvability checks and condition/scaling evaluators.

use arrayvec::ArrayVec;
use mk_data::cards::CARD_WOUND;
use mk_types::effect::*;
use mk_types::enums::*;
use mk_types::legal_action::ManaSourceInfo;
use mk_types::pending::{CardManaPayment, CardManaSource};
use mk_types::state::*;
use super::utils::is_spell_targetable_enemy;

use crate::unit_eligibility::{
    has_allowed_heal_unit_target, has_allowed_ready_unit_target, has_allowed_spent_unit,
    has_allowed_wounded_unit,
};
use super::{
    eligible_action_hand_indices,
    eligible_crystal_gain_colors, eligible_hand_card_indices,
    free_recruit_unit_indices, has_eligible_discard_for_attack_card, CrystalGainEligibility,
};

// =============================================================================
// Resolvability check
// =============================================================================

/// Check if an effect can currently be resolved (used for Choice filtering and drain).
/// Assumes any played source card has already been removed from `player.hand`.
pub(crate) fn is_resolvable(state: &GameState, player_idx: usize, effect: &CardEffect) -> bool {
    is_resolvable_excluding_hand_index(state, player_idx, effect, None)
}

/// Check if an effect can currently be resolved while `excluded_hand_index` is still in
/// `player.hand` (used during legal-action enumeration before a played card leaves hand).
pub(crate) fn is_resolvable_excluding_hand_index(
    state: &GameState,
    player_idx: usize,
    effect: &CardEffect,
    excluded_hand_index: Option<usize>,
) -> bool {
    is_resolvable_with_context(state, player_idx, effect, excluded_hand_index, None)
}

/// Check if an effect can currently be resolved with optional `source_card_id`
/// (enforces Red/Blue resistance exclusions on PvP `SelectCombatEnemy` enumeration,
/// including both printed colors of UE dual-color AAs).
pub(crate) fn is_resolvable_with_context(
    state: &GameState,
    player_idx: usize,
    effect: &CardEffect,
    excluded_hand_index: Option<usize>,
    source_card_id: Option<&str>,
) -> bool {
    let player = &state.players[player_idx];

    match effect {
        // Always resolvable
        CardEffect::GainMove { .. }
        | CardEffect::GainInfluence { .. }
        | CardEffect::GainFame { .. }
        | CardEffect::ChangeReputation { .. }
        | CardEffect::GainMana { .. }
        | CardEffect::GainCrystal { .. }
        | CardEffect::TakeWound
        | CardEffect::Noop
        | CardEffect::SelectHexForCostReduction { .. }
        | CardEffect::SelectTerrainForCostReduction { .. } => true,
        CardEffect::ThrowAwayWoundFromDiscard => {
            player.discard.iter().any(|c| c.as_str() == CARD_WOUND)
        }

        // Only in combat
        CardEffect::GainAttack { .. }
        | CardEffect::GainBlock { .. }
        | CardEffect::ApplyModifier {
            effect: mk_types::modifier::ModifierEffect::ColdToughnessBlock { .. },
            ..
        }
        | CardEffect::AttackWithDefeatBonus { .. }
        | CardEffect::TerrainBasedBlock { .. } => {
            crate::pvp::is_in_any_combat(state)
        }
        CardEffect::ScheduleEndTurn { .. } => true,

        // Need wounds in hand (or an allowed wounded unit); healing is not usable during combat (MK rules).
        CardEffect::GainHealing { .. } => {
            !crate::pvp::is_in_any_combat(state)
                && (player.hand.iter().any(|c| c.as_str() == CARD_WOUND)
                    || has_allowed_wounded_unit(state, player_idx))
        }

        // Need cards in deck
        CardEffect::DrawCards { .. } => !player.deck.is_empty(),

        // Compound: at least one sub-effect resolvable
        CardEffect::Compound { effects } => effects.iter().any(|e| {
            is_resolvable_with_context(
                state,
                player_idx,
                e,
                excluded_hand_index,
                source_card_id,
            )
        }),

        // Choice: at least one option resolvable
        CardEffect::Choice { options } => options.iter().any(|o| {
            is_resolvable_with_context(
                state,
                player_idx,
                o,
                excluded_hand_index,
                source_card_id,
            )
        }),

        // Conditional: evaluate condition and check resolvability of the active branch
        CardEffect::Conditional {
            condition,
            then_effect,
            else_effect,
        } => {
            if evaluate_condition(state, player_idx, condition) {
                is_resolvable_with_context(
                    state,
                    player_idx,
                    then_effect,
                    excluded_hand_index,
                    source_card_id,
                )
            } else {
                else_effect.as_deref().is_some_and(|e| {
                    is_resolvable_with_context(
                        state,
                        player_idx,
                        e,
                        excluded_hand_index,
                        source_card_id,
                    )
                })
            }
        }

        // Scaling: resolvable if base effect is resolvable
        CardEffect::Scaling { base_effect, .. } => {
            is_resolvable_with_context(
                state,
                player_idx,
                base_effect,
                excluded_hand_index,
                source_card_id,
            )
        }

        // Crystallize: a token or usable Source die of a basic color, or Gold standing in
        // for one when allowed (Mana S5). No black crystal exists (Crystallize S1).
        CardEffect::ConvertManaToCrystal => super::multi_step::can_crystallize(state, player_idx),

        // ReadyUnit: only resolvable if there are spent units at or below max_level
        CardEffect::ReadyUnit { max_level } => {
            has_allowed_ready_unit_target(state, player_idx, *max_level)
        }

        // HealUnit: only resolvable if there are wounded units at or below max_level
        CardEffect::HealUnit { max_level } => {
            has_allowed_heal_unit_target(state, player_idx, *max_level)
        }

        // Mana Draw / Mana Pull powered: need a die still in the Source (depleted counts).
        CardEffect::ManaDrawPowered { .. } => {
            !super::multi_step::mana_draw_takeable_dice(state).is_empty()
        }

        // Multi-step effects: resolvable by default (will be filtered at resolve time)
        CardEffect::CardBoost { .. }
        | CardEffect::DiscardCost { .. }
        | CardEffect::ApplyModifier { .. }
        | CardEffect::HandLimitBonus { .. }
        | CardEffect::DiscardForBonus { .. }
        | CardEffect::Decompose { .. }
        | CardEffect::DiscardCardsForAttack { .. } => true,

        // DiscardForAttack: requires combat and at least one other matching Action card in hand.
        CardEffect::DiscardForAttack {
            attacks_by_color, ..
        } => {
            crate::pvp::is_in_any_combat(state)
                && has_eligible_discard_for_attack_card(
                    &player.hand,
                    excluded_hand_index,
                    attacks_by_color,
                )
        }

        // Pure Magic / Mana Bolt: the extra basic-color mana must be payable (Pure Magic S2,
        // Mana Bolt S1).
        CardEffect::PureMagic { .. } => super::multi_step::pure_magic_payable_colors(state, |color| {
            crate::mana::can_afford_mana_cost(state, player_idx, color)
        })
        .next()
        .is_some(),

        // Training/MaximalEffect: need at least one non-wound action card in hand
        // besides the source card itself (which will move to play area on resolution).
        // Require >= 2 eligible cards since the source card is one of them.
        CardEffect::Training { .. } | CardEffect::MaximalEffect { .. } => {
            let eligible_count = eligible_action_hand_indices(&player.hand).len();
            eligible_count >= 2
        }

        // SelectCombatEnemy: only in combat (with eligible PvP or PvE target)
        CardEffect::SelectCombatEnemy { template } => {
            if state.pvp_combat.is_some() {
                crate::pvp::pvp_select_enemy_has_target(
                    state,
                    player_idx,
                    template,
                    source_card_id,
                    None,
                )
            } else {
                state.combat.is_some()
            }
        }

        // Cure: Heal 2, draw a card per hand wound healed this turn, and ready each unit healed this turn.
        // Healing effects are not usable during combat (MK rules).
        CardEffect::Cure { .. } => {
            !crate::pvp::is_in_any_combat(state)
                && (player.hand.iter().any(|c| c.as_str() == CARD_WOUND)
                    || has_allowed_wounded_unit(state, player_idx)
                    || (player.wounds_healed_from_hand_this_turn > 0 && !player.deck.is_empty())
                    || player.units.iter().any(|u| {
                        u.state == UnitState::Spent
                            && player.units_healed_this_turn.contains(&u.instance_id)
                            && crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                                state,
                                player_idx,
                                u.instance_id.as_str(),
                            )
                    }))
        }

        // Disease: only in combat (sets armor for blocked enemies / opponent units)
        CardEffect::Disease => {
            if state.pvp_combat.is_some() {
                !crate::pvp::pvp_disease_eligible_unit_ids(state, player_idx).is_empty()
            } else {
                state.combat.is_some()
            }
        }

        // PvP phase-skip: only while blocking a pending PvP attack
        CardEffect::SkipBlockAndDamage => state.pvp_combat.as_deref().is_some_and(|pvp| {
            pvp.phase != PvpCombatPhase::DefenderAttendance
                && pvp.sub_phase == PvpSubPhase::Block
                && pvp.pending_attack.is_some()
        }),

        // Energy Flow: need at least one spent (and allowed) unit
        CardEffect::EnergyFlow { .. } => player.units.iter().any(|u| {
            u.state == UnitState::Spent
                && crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                    state,
                    player_idx,
                    u.instance_id.as_str(),
                )
        }),

        CardEffect::ManaBolt { .. } => super::spells::mana_bolt_payable_colors(state, |color| {
            crate::mana::can_afford_mana_cost(state, player_idx, color)
        })
        .next()
        .is_some(),

        CardEffect::DiscardForCrystal { optional } => {
            *optional
                || player
                    .hand
                    .iter()
                    .enumerate()
                    .any(|(idx, c)| excluded_hand_index != Some(idx) && c.as_str() != CARD_WOUND)
        }

        // Sacrifice: need crystal pairs
        CardEffect::Sacrifice => {
            let c = &player.crystals;
            let has_pair = |a: u8, b: u8| a > 0 && b > 0;
            has_pair(c.green, c.red)
                || has_pair(c.green, c.blue)
                || has_pair(c.white, c.red)
                || has_pair(c.white, c.blue)
        }

        // Mana Claim: need unclaimed basic-color dice
        CardEffect::ManaClaim { .. } => super::mana_claim::is_resolvable(state),

        // === Advanced Action effects ===
        CardEffect::SelectUnitForModifier { .. } => {
            // Resolvable if player has at least one allowed unit
            player.units.iter().any(|u| {
                crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                    state,
                    player_idx,
                    u.instance_id.as_str(),
                )
            })
        }
        CardEffect::SongOfWindPowered => true,
        CardEffect::RushOfAdrenaline { .. } => true,
        CardEffect::DodgeAndWeave { .. } => super::dodge_and_weave::is_resolvable(state, player_idx),
        CardEffect::PowerOfCrystalsBasic => {
            !eligible_crystal_gain_colors(
                &player.crystals,
                CrystalGainEligibility::NotOwned,
            )
            .is_empty()
        }
        CardEffect::PowerOfCrystalsPowered { .. } => !crate::pvp::is_in_any_combat(state),
        CardEffect::CrystalMasteryBasic => {
            !eligible_crystal_gain_colors(
                &player.crystals,
                CrystalGainEligibility::ExistingBelowMaximum,
            )
            .is_empty()
        }
        CardEffect::CrystalMasteryPowered => true,
        CardEffect::ManaStormBasic => super::mana_storm::is_basic_resolvable(state),
        CardEffect::ManaStormPowered => true,
        CardEffect::SpellForgeBasic | CardEffect::SpellForgePowered => {
            super::spell_forge::is_resolvable(state)
        }
        CardEffect::MagicTalentBasic => {
            super::magic_talent::is_basic_resolvable(state, player_idx, excluded_hand_index)
        }
        CardEffect::MagicTalentPowered => super::magic_talent::is_powered_resolvable(state, player_idx),
        CardEffect::BloodOfAncientsBasic => {
            super::blood_of_ancients::is_basic_resolvable(state, player_idx)
        }
        CardEffect::BloodOfAncientsPowered => {
            super::blood_of_ancients::is_powered_resolvable(state, player_idx, excluded_hand_index)
        }
        CardEffect::PeacefulMomentAction { .. } => !crate::pvp::is_in_any_combat(state),
        CardEffect::PeacefulMomentConvert { .. } => true,

        // === Spell effects (new) ===
        CardEffect::ManaMeltdown { powered } => {
            *powered || crate::end_turn::active_player_count(state) > 1
        }
        CardEffect::MindRead { .. } => true,
        CardEffect::CallToArms => super::call_to_arms::is_resolvable(state, player_idx),
        CardEffect::FreeRecruit => {
            let can_recruit = player.units.len() < crate::commerce::player_command_slots(player)
                || !crate::commerce::disbandable_unit_indices_for_free_recruit(player).is_empty();
            !free_recruit_unit_indices(&state.offers.units, can_recruit).is_empty()
        }
        CardEffect::WingsOfNight | CardEffect::BannerOfFearPowered => {
            !super::spells::skip_enemy_attack_eligible_enemies(state, player_idx).is_empty()
        }
        CardEffect::PossessEnemy => {
            if state.pvp_combat.is_some() {
                !crate::pvp::pvp_preventable_contributing_unit_ids(state, player_idx).is_empty()
            } else {
                state.combat.as_ref().is_some_and(|combat| {
                    combat.enemies.iter().any(|e| {
                        is_spell_targetable_enemy(e)
                            && crate::combat_resolution::player_faces_enemy(
                                combat,
                                player.id.as_str(),
                                e,
                            )
                    })
                })
            }
        }
        CardEffect::Meditation { .. } => true,
        CardEffect::ReadyUnitsBudget { .. } => {
            // Need at least one spent (and allowed) unit
            player.units.iter().any(|u| {
                u.state == UnitState::Spent
                    && crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
                        state,
                        player_idx,
                        u.instance_id.as_str(),
                    )
            })
        }
        CardEffect::ReadyUnitsForInfluence {
            max_level,
            cost_per_level,
        } => crate::unit_eligibility::has_eligible_spent_unit_for_influence(
            state,
            player_idx,
            *max_level,
            *cost_per_level,
        ),
        CardEffect::GrantWoundImmunity => true,

        // === Artifact effects ===
        CardEffect::ReadyAllUnits => {
            !crate::pvp::is_in_any_combat(state) && has_allowed_spent_unit(state, player_idx)
        }
        CardEffect::HealAllUnits => {
            !crate::pvp::is_in_any_combat(state) && has_allowed_wounded_unit(state, player_idx)
        }
        CardEffect::ActivateBannerProtection => true,
        CardEffect::FamePerEnemyDefeated { .. } => state.combat.is_some(),
        CardEffect::RollDieForWound { .. } => true,
        CardEffect::RollForCrystals { .. } => true,
        CardEffect::BookOfWisdom { .. } => super::book_of_wisdom::is_resolvable(state, player_idx),
        CardEffect::TomeOfAllSpells { mode } => {
            super::tome_of_all_spells::is_resolvable(state, player_idx, *mode)
        }
        CardEffect::CircletOfProficiencyBasic => {
            !super::artifacts::circlet_basic_available_skills(
                state,
                player_idx,
                excluded_hand_index,
            )
            .is_empty()
        }
        CardEffect::ResolveCircletBasicSkill { skill_id } => {
            crate::skills::activation::can_borrow_skill(
                state,
                player_idx,
                skill_id,
                excluded_hand_index,
            )
        }
        CardEffect::CircletOfProficiencyPowered => {
            !super::artifacts::circlet_powered_available_skills(state, player_idx).is_empty()
        }
        CardEffect::MysteriousBox => crate::setup::has_available_artifacts(&state.decks),
        CardEffect::DruidicStaffBasic => {
            !eligible_hand_card_indices(&player.hand, |card_id| {
                super::artifacts::is_druidic_staff_basic_card_eligible(state, player_idx, card_id)
            })
            .is_empty()
        }
        CardEffect::DruidicStaffMove => {
            super::artifacts::is_druidic_staff_move_allowed(state, player_idx)
        }
        CardEffect::DruidicStaffPowered => true, // Always has at least Blue + Red
        CardEffect::GainAttackBowResolved { .. } => crate::pvp::is_in_any_combat(state),

        // Unknown: default resolvable
        CardEffect::Other { .. } => true,
    }
}

/// Resource-preserving post-payment check for effects whose own resolution
/// consumes mana tokens, crystals, or Source dice that might otherwise be
/// exhausted by paying to play or boost the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostPaymentResourceCheck {
    None,
    MagicTalentPowered,
    PureMagic,
    ManaBolt,
    Sacrifice,
    ManaClaim,
    ManaDrawPowered,
    CallToArms,
    SongOfWindPowered,
    BloodOfAncientsPowered,
}

/// Classify whether `effect` requires a post-payment mana/crystal/die check.
pub(crate) fn post_payment_resource_check(effect: &CardEffect) -> PostPaymentResourceCheck {
    match effect {
        CardEffect::MagicTalentPowered => PostPaymentResourceCheck::MagicTalentPowered,
        CardEffect::PureMagic { .. } => PostPaymentResourceCheck::PureMagic,
        CardEffect::ManaBolt { .. } => PostPaymentResourceCheck::ManaBolt,
        CardEffect::Sacrifice => PostPaymentResourceCheck::Sacrifice,
        CardEffect::ManaClaim { .. } => PostPaymentResourceCheck::ManaClaim,
        CardEffect::ManaDrawPowered { .. } => PostPaymentResourceCheck::ManaDrawPowered,
        CardEffect::CallToArms => PostPaymentResourceCheck::CallToArms,
        CardEffect::SongOfWindPowered => PostPaymentResourceCheck::SongOfWindPowered,
        CardEffect::BloodOfAncientsPowered => PostPaymentResourceCheck::BloodOfAncientsPowered,
        _ => PostPaymentResourceCheck::None,
    }
}

fn payment_spend_sources(payment: &CardManaPayment) -> [Option<&ManaSourceInfo>; 2] {
    let colored = match payment.colored_source() {
        CardManaSource::Spend(info) => Some(info),
        CardManaSource::Endless { .. } => None,
    };
    let black = match payment {
        CardManaPayment::Single(_) => None,
        CardManaPayment::WithBlack { black, .. } => match black {
            CardManaSource::Spend(info) => Some(info),
            CardManaSource::Endless { .. } => None,
        },
    };
    [colored, black]
}

/// Whether one more mana of `color` is still affordable after spending `payment`
/// (the mana that powered or cast the card).
pub(crate) fn can_afford_mana_cost_after_payment(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
    payment: &CardManaPayment,
) -> bool {
    let spent: ArrayVec<&ManaSourceInfo, 2> =
        payment_spend_sources(payment).into_iter().flatten().collect();
    crate::mana::can_afford_mana_cost_after_sources(state, player_idx, color, &spent)
}

fn crystals_after_payment(crystals: &Crystals, payment: &CardManaPayment) -> Crystals {
    let mut remaining = *crystals;
    for info in payment_spend_sources(payment).into_iter().flatten() {
        if info.source_type == ManaSourceType::Crystal {
            match info.color {
                ManaColor::Red => remaining.red = remaining.red.saturating_sub(1),
                ManaColor::Blue => remaining.blue = remaining.blue.saturating_sub(1),
                ManaColor::Green => remaining.green = remaining.green.saturating_sub(1),
                ManaColor::White => remaining.white = remaining.white.saturating_sub(1),
                ManaColor::Gold | ManaColor::Black => {}
            }
        }
    }
    remaining
}

pub(super) fn payment_spends_die(payment: &CardManaPayment, die_id: &str) -> bool {
    payment_spend_sources(payment)
        .into_iter()
        .flatten()
        .any(|info| {
            info.source_type == ManaSourceType::Die && info.die_id.as_deref() == Some(die_id)
        })
}

impl PostPaymentResourceCheck {
    /// Whether spending `payment` still leaves the resources needed to resolve this effect.
    pub(crate) fn is_satisfied_after_payment(
        self,
        state: &GameState,
        player_idx: usize,
        payment: &CardManaPayment,
        excluded_hand_index: Option<usize>,
    ) -> bool {
        let player = &state.players[player_idx];
        match self {
            Self::None | Self::SongOfWindPowered => true,
            Self::MagicTalentPowered => {
                super::magic_talent::is_powered_resolvable_after_payment(state, player_idx, payment)
            }
            Self::PureMagic => super::multi_step::pure_magic_payable_colors(state, |color| {
                can_afford_mana_cost_after_payment(state, player_idx, color, payment)
            })
            .next()
            .is_some(),
            Self::ManaBolt => super::spells::mana_bolt_payable_colors(state, |color| {
                can_afford_mana_cost_after_payment(state, player_idx, color, payment)
            })
            .next()
            .is_some(),
            Self::Sacrifice => {
                let c = crystals_after_payment(&player.crystals, payment);
                let has_pair = |a: u8, b: u8| a > 0 && b > 0;
                has_pair(c.green, c.red)
                    || has_pair(c.green, c.blue)
                    || has_pair(c.white, c.red)
                    || has_pair(c.white, c.blue)
            }
            Self::ManaClaim => super::mana_claim::is_resolvable_after_payment(state, payment),
            // The die that pays to power the card can't also be the die it takes.
            Self::ManaDrawPowered => state.source.dice.iter().any(|d| {
                crate::mana::is_in_source(state, d) && !payment_spends_die(payment, d.id.as_str())
            }),
            Self::CallToArms => {
                super::call_to_arms::is_resolvable_after_payment(state, player_idx, payment)
            }
            Self::BloodOfAncientsPowered => {
                super::blood_of_ancients::is_powered_resolvable_after_payment(
                    state,
                    player_idx,
                    excluded_hand_index,
                    payment,
                )
            }
        }
    }

    /// Whether a mandatory post-payment mana consumer can spend the player's
    /// remaining `Immediate` mana token after `payment` pays the card's primary cost
    /// (called only when `payment` did not itself consume the `Immediate` token).
    pub(crate) fn can_consume_immediate_mana_after_payment(
        self,
        state: &GameState,
        player_idx: usize,
        payment: &CardManaPayment,
    ) -> bool {
        match self {
            Self::PureMagic => super::multi_step::pure_magic_payable_colors(state, |color| {
                crate::mana::can_pay_color_using_immediate_mana(state, player_idx, color)
            })
            .next()
            .is_some(),
            Self::ManaBolt => super::spells::mana_bolt_payable_colors(state, |color| {
                crate::mana::can_pay_color_using_immediate_mana(state, player_idx, color)
            })
            .next()
            .is_some(),
            Self::MagicTalentPowered => {
                super::magic_talent::can_powered_consume_immediate_mana(state, player_idx)
            }
            Self::CallToArms => super::call_to_arms::can_consume_immediate_mana_after_payment(
                state, player_idx, payment,
            ),
            Self::SongOfWindPowered => crate::mana::can_pay_color_using_immediate_mana(
                state,
                player_idx,
                ManaColor::Blue,
            ),
            Self::None
            | Self::Sacrifice
            | Self::ManaClaim
            | Self::ManaDrawPowered
            | Self::BloodOfAncientsPowered => false,
        }
    }
}

/// Whether a zero-mana card effect (`CardManaCost::Free`) directly consumes
/// an active `ManaTokenSource::Immediate` token (including `ConvertManaToCrystal`
/// inside a `Compound` such as Goldyx's Crystal Joy).
pub(crate) fn free_effect_consumes_immediate_mana(
    state: &GameState,
    player_idx: usize,
    effect: &CardEffect,
    source_hand_index: Option<usize>,
) -> bool {
    match effect {
        CardEffect::ConvertManaToCrystal => super::multi_step::can_crystallize(state, player_idx),
        CardEffect::PureMagic { .. } => super::multi_step::pure_magic_payable_colors(state, |color| {
            crate::mana::can_pay_color_using_immediate_mana(state, player_idx, color)
        })
        .next()
        .is_some(),
        CardEffect::BloodOfAncientsBasic => {
            super::blood_of_ancients::is_basic_resolvable(state, player_idx)
        }
        CardEffect::MagicTalentBasic => {
            super::magic_talent::is_basic_resolvable(state, player_idx, source_hand_index)
        }
        CardEffect::Compound { effects } => effects.iter().any(|sub| {
            free_effect_consumes_immediate_mana(state, player_idx, sub, source_hand_index)
        }),
        _ => false,
    }
}

/// Whether spending `payment` leaves `effect`'s required mana/crystal/die resources intact.
pub(crate) fn payment_preserves_effect_resources(
    state: &GameState,
    player_idx: usize,
    effect: &CardEffect,
    payment: &CardManaPayment,
) -> bool {
    post_payment_resource_check(effect).is_satisfied_after_payment(state, player_idx, payment, None)
}

// =============================================================================
// Condition evaluator
// =============================================================================

/// Evaluate a condition against the current game state for a player.
pub(crate) fn evaluate_condition(state: &GameState, player_idx: usize, condition: &EffectCondition) -> bool {
    let player = &state.players[player_idx];

    match condition {
        EffectCondition::TimeOfDay { time } => state.time_of_day == *time,

        EffectCondition::InCombat => crate::pvp::is_in_any_combat(state),

        EffectCondition::InPvpCombat => state.pvp_combat.is_some(),

        EffectCondition::InPhase { phases } => crate::pvp::combat_phase_for_state(state)
            .is_some_and(|p| phases.contains(&p)),

        EffectCondition::OnTerrain { terrain } => player.position.as_ref().is_some_and(|pos| {
            state
                .map
                .hexes
                .get(&pos.key())
                .is_some_and(|hex| terrain.contains(&hex.terrain))
        }),

        EffectCondition::BlockedSuccessfully => {
            if state.pvp_combat.is_some() {
                crate::pvp::pvp_blocked_successfully(state, player_idx)
            } else {
                state
                    .combat
                    .as_ref()
                    .is_some_and(|c| c.all_damage_blocked_this_phase)
            }
        }

        EffectCondition::EnemyDefeatedThisCombat => state.combat.as_ref().is_some_and(|c| {
            c.enemies.iter().any(|e| {
                e.is_defeated
                    && crate::combat_resolution::player_faces_enemy(c, player.id.as_str(), e)
            })
        }),

        EffectCondition::ManaUsedThisTurn { color } => match color {
            Some(c) => player.mana_used_this_turn.contains(c),
            None => !player.mana_used_this_turn.is_empty(),
        },

        EffectCondition::HasWoundsInHand => player.hand.iter().any(|c| c.as_str() == CARD_WOUND),

        EffectCondition::NoUnitRecruitedThisTurn => !player
            .flags
            .contains(PlayerFlags::HAS_RECRUITED_UNIT_THIS_TURN),

        EffectCondition::LowestFame => {
            crate::skills::skills_complex::has_strictly_lowest_fame(state, player_idx)
        }

        EffectCondition::IsNightOrUnderground => crate::mana::is_night_mana_rules(state, player_idx),

        EffectCondition::InInteraction => player.flags.contains(PlayerFlags::IS_INTERACTING),

        EffectCondition::AtFortifiedSite => {
            match crate::movement::player_site_type(state, player_idx) {
                Some(SiteType::Keep | SiteType::MageTower) => true,
                Some(SiteType::City) => !state.scenario_config.destroyed_cities,
                _ => false,
            }
        }

        EffectCondition::AtMagicalGlade => {
            crate::movement::player_site_type(state, player_idx)
                .is_some_and(mk_data::sites::acts_as_magical_glade)
                && !crate::liberation::player_location_unliberated(state, player_idx)
        }
    }
}

// =============================================================================
// Scaling evaluator
// =============================================================================

/// Evaluate a scaling factor and return the multiplier count.
pub(crate) fn evaluate_scaling(state: &GameState, player_idx: usize, factor: &ScalingFactor) -> u32 {
    let player = &state.players[player_idx];

    match factor {
        ScalingFactor::PerEnemy => {
            if state.pvp_combat.is_some() {
                crate::pvp::pvp_enemy_count(state, player_idx)
            } else {
                state
                    .combat
                    .as_ref()
                    .map(|c| {
                        c.enemies
                            .iter()
                            .filter(|e| {
                                !e.is_defeated
                                    && !e.is_volkare()
                                    && e.summoned_by_instance_id.is_none()
                                    && crate::combat_resolution::player_faces_enemy(
                                        c,
                                        player.id.as_str(),
                                        e,
                                    )
                            })
                            .count() as u32
                    })
                    .unwrap_or(0)
            }
        }

        ScalingFactor::PerOpponentAttackMana => state
            .pvp_combat
            .as_deref()
            .and_then(|p| p.pending_attack.as_ref())
            .map_or(0, |a| a.mana_spent),

        ScalingFactor::PerWoundInHand => player
            .hand
            .iter()
            .filter(|c| c.as_str() == CARD_WOUND)
            .count() as u32,

        ScalingFactor::PerWoundThisCombat => state
            .combat
            .as_ref()
            .map(|c| c.wounds_this_combat)
            .unwrap_or(0),

        ScalingFactor::PerUnit { filter } => count_units_with_filter(player, filter.as_ref()),

        ScalingFactor::PerCrystalColor => {
            let c = &player.crystals;
            let mut count = 0u32;
            if c.red > 0 {
                count += 1;
            }
            if c.blue > 0 {
                count += 1;
            }
            if c.green > 0 {
                count += 1;
            }
            if c.white > 0 {
                count += 1;
            }
            count
        }

        ScalingFactor::PerCompleteCrystalSet => {
            let c = &player.crystals;
            c.red.min(c.blue).min(c.green).min(c.white) as u32
        }

        ScalingFactor::PerEmptyCommandToken => {
            crate::commerce::player_command_slots(player).saturating_sub(player.units.len()) as u32
        }

        ScalingFactor::PerWoundTotal => {
            let in_hand = player
                .hand
                .iter()
                .filter(|c| c.as_str() == CARD_WOUND)
                .count() as u32;
            let wounded_units = player.units.iter().filter(|u| u.wounded).count() as u32;
            in_hand + wounded_units
        }

        ScalingFactor::PerEnemyBlocked => {
            if state.pvp_combat.is_some() {
                crate::pvp::pvp_blocked_enemy_count(state, player_idx)
            } else {
                state
                    .combat
                    .as_ref()
                    .map(|c| {
                        c.enemies
                            .iter()
                            .filter(|e| {
                                e.is_blocked
                                    && e.summoned_by_instance_id.is_none()
                                    && crate::combat_resolution::player_faces_enemy(
                                        c,
                                        player.id.as_str(),
                                        e,
                                    )
                            })
                            .count() as u32
                    })
                    .unwrap_or(0)
            }
        }
    }
}

fn count_units_with_filter(player: &PlayerState, filter: Option<&UnitFilter>) -> u32 {
    match filter {
        None => {
            // Default: count non-wounded units
            player.units.iter().filter(|u| !u.wounded).count() as u32
        }
        Some(f) => player
            .units
            .iter()
            .filter(|u| {
                if let Some(wounded) = f.wounded {
                    if u.wounded != wounded {
                        return false;
                    }
                }
                if let Some(required_state) = &f.state {
                    if u.state != *required_state {
                        return false;
                    }
                }
                true
            })
            .count() as u32,
    }
}
