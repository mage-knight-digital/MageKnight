//! Immediate-spend mana window filtering (Arythea's Invocation).
//!
//! While a player holds an active `ManaTokenSource::Immediate` token and has no
//! blocking `ActivePending`, only `Undo` and direct actions that immediately
//! consume (or polarize) that token are legal. Shared by `legal_actions`
//! enumeration, `action_pipeline` execution parity validation, and Invocation /
//! Polarization pre-filtering simulation.

use mk_data::cards::get_card;
use mk_data::skills::{
    SKILL_ARYTHEA_POLARIZATION, SKILL_BRAEVALAR_REGENERATE, SKILL_BRAEVALAR_SECRET_WAYS,
    SKILL_GOLDYX_UNIVERSAL_POWER, SKILL_KRANG_ARCANE_DISGUISE, SKILL_KRANG_REGENERATE,
};
use mk_data::units::get_unit;
use mk_types::enums::{ManaColor, ManaSourceType};
use mk_types::legal_action::LegalAction;
use mk_types::pending::EffectMode;
use mk_types::state::{GameState, PlayerFlags};

use crate::card_payment::{self, CardManaCost};

use super::units::unit_ability_consumes_immediate_mana;

/// Whether a direct `ManaSourceType::Token` of `color` consumes an active `Immediate`
/// token under current day/night rules.
fn token_source_matches_immediate(
    state: &GameState,
    player_idx: usize,
    color: ManaColor,
) -> bool {
    crate::mana::is_mana_color_allowed(state, player_idx, color)
        && state.players[player_idx]
            .pure_mana
            .iter()
            .any(|token| token.is_immediate_spend() && token.color == color)
}

/// Whether `action` is allowed while `player_idx` has `pending.active.is_none()`
/// and holds an active `ManaTokenSource::Immediate` token.
pub(crate) fn is_action_allowed_during_immediate_spend(
    state: &GameState,
    player_idx: usize,
    action: &LegalAction,
) -> bool {
    let player = &state.players[player_idx];
    match action {
        LegalAction::Undo => true,
        LegalAction::PlayCardPowered {
            hand_index,
            mana_color,
            ..
        } => {
            let Some(card_id) = player.hand.get(*hand_index) else {
                return false;
            };
            let Some(card_def) = get_card(card_id.as_str()) else {
                return false;
            };
            match card_payment::cost(&card_def, EffectMode::Powered, *mana_color) {
                None | Some(CardManaCost::Free) => false,
                Some(cost) => card_payment::payments_for_card_from_hand(
                    state,
                    player_idx,
                    &card_def,
                    EffectMode::Powered,
                    cost,
                    Some(*hand_index),
                )
                .next()
                .is_some(),
            }
        }
        LegalAction::PlayCardBasic { hand_index, .. } => {
            let Some(card_id) = player.hand.get(*hand_index) else {
                return false;
            };
            let Some(card_def) = get_card(card_id.as_str()) else {
                return false;
            };
            match card_payment::cost(&card_def, EffectMode::Basic, None) {
                None => false,
                Some(CardManaCost::Free) => {
                    crate::effect_queue::free_effect_consumes_immediate_mana(
                        state,
                        player_idx,
                        &card_def.basic_effect,
                        Some(*hand_index),
                    )
                }
                Some(cost) => card_payment::payments_for_card_from_hand(
                    state,
                    player_idx,
                    &card_def,
                    EffectMode::Basic,
                    cost,
                    Some(*hand_index),
                )
                .next()
                .is_some(),
            }
        }
        LegalAction::ActivateUnit {
            unit_instance_id,
            ability_index,
        } => {
            let Some(unit) = player
                .units
                .iter()
                .find(|u| u.instance_id == *unit_instance_id)
            else {
                return false;
            };
            let Some(unit_def) = get_unit(unit.unit_id.as_str()) else {
                return false;
            };
            let Some(slot) = unit_def.abilities.get(*ability_index) else {
                return false;
            };
            unit_ability_consumes_immediate_mana(state, player_idx, slot)
        }
        LegalAction::UseSkill { skill_id } => match skill_id.as_str() {
            SKILL_ARYTHEA_POLARIZATION => {
                crate::skills::skills_complex::has_polarization_options(state, player_idx)
            }
            SKILL_GOLDYX_UNIVERSAL_POWER => {
                crate::skills::activation::has_universal_power_mana(state, player_idx)
            }
            SKILL_KRANG_REGENERATE | SKILL_BRAEVALAR_REGENERATE => {
                player
                    .hand
                    .iter()
                    .any(|c| c.as_str() == mk_data::cards::CARD_WOUND)
                    && !crate::skills::skills_complex::regenerate_sources(state, player_idx)
                        .is_empty()
            }
            SKILL_BRAEVALAR_SECRET_WAYS => {
                crate::skills::skills_complex::can_secret_ways_spend_immediate_blue(
                    state, player_idx,
                )
            }
            _ => false,
        },
        LegalAction::FlipSkillBack { skill_id } => {
            skill_id.as_str() == SKILL_KRANG_ARCANE_DISGUISE
                && crate::mana::can_pay_color_using_immediate_mana(
                    state,
                    player_idx,
                    ManaColor::Green,
                )
        }
        LegalAction::BuySpell { mana_color, .. } => {
            crate::mana::can_pay_color_using_immediate_mana(
                state,
                player_idx,
                ManaColor::from(*mana_color),
            )
        }
        LegalAction::RecruitUnit {
            mana_color: Some(color),
            ..
        } => crate::mana::can_pay_color_using_immediate_mana(
            state,
            player_idx,
            ManaColor::from(*color),
        ),
        LegalAction::AltarTribute { mana_sources } => {
            // Unresolved end-of-movement Pursuit intercepts AltarTribute into combat
            // before paying mana, which could strand the Immediate token.
            let pursuit_would_intercept = !player
                .flags
                .contains(PlayerFlags::PURSUIT_RESOLVED_THIS_TURN)
                && crate::pursuit::has_pursuers_for_player(state, player_idx);
            !pursuit_would_intercept
                && mana_sources.iter().any(|src| {
                    src.source_type == ManaSourceType::Token
                        && token_source_matches_immediate(state, player_idx, src.color)
                })
        }
        LegalAction::SealGraveyard { mana_source } => {
            mana_source.source_type == ManaSourceType::Token
                && token_source_matches_immediate(state, player_idx, mana_source.color)
        }
        LegalAction::RemoveMagicalSeal { mana_color, .. } => {
            let is_gold_seal = state
                .magical_seals
                .first()
                .is_some_and(|seal| seal.color == ManaColor::Gold);
            if is_gold_seal {
                token_source_matches_immediate(state, player_idx, *mana_color)
            } else {
                crate::mana::can_pay_color_using_immediate_mana(state, player_idx, *mana_color)
            }
        }
        _ => false,
    }
}

/// Filter an enumerated action list down to immediate-spend consumers + `Undo`.
pub(super) fn retain_immediate_spend_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    actions.retain(|action| is_action_allowed_during_immediate_spend(state, player_idx, action));
}
