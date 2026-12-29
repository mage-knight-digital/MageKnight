//! Shared headline stat-value extraction for cards and unit abilities.
//!
//! Used by both v1 `action_encoder` and v2 `static_stats` so card/unit static
//! value extraction never drifts between encoders.

use mk_types::effect::CardEffect;
use mk_types::enums::{CombatType, Element};

/// Summary values extracted from a `CardEffect` tree or `UnitAbility` for encoding.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeadlineValues {
    pub move_val: u32,
    pub attack_val: u32,
    pub block_val: u32,
    pub influence_val: u32,
    pub heal_val: u32,
    pub draw_val: u32,
    /// Non-channel headline values (`GainFame`, `CardBoost`, `PureMagic`) that feed
    /// only `SLOT_AMOUNT`, never `SLOT_ATTACK_VALUE`, `SLOT_MOVE_VALUE`, or `heal_val`.
    pub other_val: u32,
    pub combat_type: Option<CombatType>,
    pub element: Option<Element>,
}

/// Headline values of a unit ability's stat effect (none for utility or choice abilities).
pub(crate) fn unit_ability_headline_values(ability: &mk_data::units::UnitAbility) -> HeadlineValues {
    use mk_data::units::UnitAbilityStatEffect;
    match ability.stat_effect() {
        UnitAbilityStatEffect::Attack {
            value,
            combat_type,
            element,
        } => HeadlineValues {
            attack_val: value,
            combat_type: Some(combat_type),
            element: Some(element),
            ..HeadlineValues::default()
        },
        UnitAbilityStatEffect::Block { value, element } => HeadlineValues {
            block_val: value,
            element: Some(element),
            ..HeadlineValues::default()
        },
        UnitAbilityStatEffect::Move { value } => HeadlineValues {
            move_val: value,
            ..HeadlineValues::default()
        },
        UnitAbilityStatEffect::Influence { value } => HeadlineValues {
            influence_val: value,
            ..HeadlineValues::default()
        },
        UnitAbilityStatEffect::Heal { value } => HeadlineValues {
            heal_val: value,
            ..HeadlineValues::default()
        },
        UnitAbilityStatEffect::OptimisticAttack { .. } | UnitAbilityStatEffect::None => {
            HeadlineValues::default()
        }
    }
}

/// Recursively extract headline values from a `CardEffect` tree.
pub(crate) fn extract_headline_values(effect: &CardEffect) -> HeadlineValues {
    let mut h = HeadlineValues::default();
    match effect {
        CardEffect::GainMove { amount } => h.move_val = *amount,
        CardEffect::GainAttack {
            amount,
            combat_type,
            element,
        } => {
            h.attack_val = *amount;
            h.combat_type = Some(*combat_type);
            h.element = Some(*element);
        }
        CardEffect::AttackWithDefeatBonus {
            amount,
            combat_type,
            element,
            ..
        } => {
            h.attack_val = *amount;
            h.combat_type = Some(*combat_type);
            h.element = Some(*element);
        }
        CardEffect::GainBlock { amount, element } => {
            h.block_val = *amount;
            h.element = Some(*element);
        }
        CardEffect::GainInfluence { amount } => h.influence_val = *amount,
        CardEffect::GainHealing { amount } => h.heal_val = *amount,
        CardEffect::DrawCards { count } => h.draw_val = *count,
        CardEffect::GainFame { amount } => h.other_val = *amount,
        CardEffect::Cure { amount } => h.heal_val = *amount,
        CardEffect::CardBoost { bonus } => h.other_val = *bonus,
        CardEffect::PureMagic { amount } => h.other_val = *amount,
        CardEffect::Compound { effects } => {
            for sub in effects {
                let sub_h = extract_headline_values(sub);
                h.move_val += sub_h.move_val;
                h.attack_val += sub_h.attack_val;
                h.block_val += sub_h.block_val;
                h.influence_val += sub_h.influence_val;
                h.heal_val += sub_h.heal_val;
                h.draw_val += sub_h.draw_val;
                h.other_val += sub_h.other_val;
                if h.combat_type.is_none() {
                    h.combat_type = sub_h.combat_type;
                }
                if h.element.is_none() {
                    h.element = sub_h.element;
                }
            }
        }
        CardEffect::Choice { options } => {
            for opt in options {
                let opt_h = extract_headline_values(opt);
                h.move_val = h.move_val.max(opt_h.move_val);
                h.attack_val = h.attack_val.max(opt_h.attack_val);
                h.block_val = h.block_val.max(opt_h.block_val);
                h.influence_val = h.influence_val.max(opt_h.influence_val);
                h.heal_val = h.heal_val.max(opt_h.heal_val);
                h.draw_val = h.draw_val.max(opt_h.draw_val);
                h.other_val = h.other_val.max(opt_h.other_val);
                if h.combat_type.is_none() {
                    h.combat_type = opt_h.combat_type;
                }
                if h.element.is_none() {
                    h.element = opt_h.element;
                }
            }
        }
        CardEffect::Conditional { then_effect, .. } => {
            h = extract_headline_values(then_effect);
        }
        CardEffect::Scaling { base_effect, .. } => {
            h = extract_headline_values(base_effect);
        }
        _ => {} // Complex/interactive effects → zeros
    }
    h
}
