//! Shared static `mk-data` feature extractors for v2 entities (cards, units, skills).

use mk_data::cards::{get_card, CardCategory, PoweredBy};
use mk_data::skills::{get_skill, SkillPhaseRestriction, SkillUsageType};
use mk_data::units::get_unit;
use mk_types::enums::{
    BasicManaColor, CardColor, CombatType, DeedCardType, Element, RecruitSite, ResistanceElement,
};

use crate::headline::{extract_headline_values, unit_ability_headline_values, HeadlineValues};
use crate::types::scale;

/// Number of floats written by [`write_unit_static_stats`].
pub(crate) const UNIT_STATIC_DIM: usize = 31;

/// Number of floats written by [`write_skill_static_stats`].
pub(crate) const SKILL_STATIC_DIM: usize = 27;

/// Number of floats written by [`write_card_zone_stats`] (excluding `zone_param`).
pub(crate) const CARD_FULL_STATIC_DIM: usize = 59;

/// Number of floats written by [`write_card_compact_stats`] (union categories, with `card_type`).
pub(crate) const CARD_COMPACT_STATIC_DIM: usize = 53;

/// Number of floats written by [`write_offer_card_static_stats`] (union categories, no `card_type`).
pub(crate) const OFFER_CARD_STATIC_DIM: usize = 47;

pub(crate) fn write_element_one_hot(dst: &mut [f32], elem: Element) {
    debug_assert!(dst.len() >= 4);
    match elem {
        Element::Physical => dst[0] = 1.0,
        Element::Fire => dst[1] = 1.0,
        Element::Ice => dst[2] = 1.0,
        Element::ColdFire => dst[3] = 1.0,
    }
}

pub(crate) fn write_combat_type_one_hot(dst: &mut [f32], ct: CombatType) {
    debug_assert!(dst.len() >= 3);
    match ct {
        CombatType::Melee => dst[0] = 1.0,
        CombatType::Ranged => dst[1] = 1.0,
        CombatType::Siege => dst[2] = 1.0,
    }
}

pub(crate) fn write_headline(dst: &mut [f32], h: &HeadlineValues) {
    debug_assert!(dst.len() >= 14);
    dst[0] = scale(h.move_val as f32, 10.0);
    dst[1] = scale(h.attack_val as f32, 10.0);
    dst[2] = scale(h.block_val as f32, 10.0);
    dst[3] = scale(h.influence_val as f32, 10.0);
    dst[4] = scale(h.heal_val as f32, 10.0);
    dst[5] = scale(h.draw_val as f32, 5.0);
    dst[6] = scale(h.other_val as f32, 10.0);
    if let Some(ct) = h.combat_type {
        write_combat_type_one_hot(&mut dst[7..10], ct);
    }
    if let Some(elem) = h.element {
        write_element_one_hot(&mut dst[10..14], elem);
    }
}

fn write_card_type(dst: &mut [f32], card_type: DeedCardType) {
    debug_assert!(dst.len() >= 5);
    match card_type {
        DeedCardType::BasicAction => dst[0] = 1.0,
        DeedCardType::AdvancedAction => dst[1] = 1.0,
        DeedCardType::Spell => dst[2] = 1.0,
        DeedCardType::Artifact => dst[3] = 1.0,
        DeedCardType::Wound => dst[4] = 1.0,
    }
}

fn write_card_color(dst: &mut [f32], color: CardColor, powered_by: PoweredBy) {
    debug_assert!(dst.len() >= 6);
    let set_basic = |dst: &mut [f32], c: BasicManaColor| match c {
        BasicManaColor::Red => dst[0] = 1.0,
        BasicManaColor::Blue => dst[1] = 1.0,
        BasicManaColor::Green => dst[2] = 1.0,
        BasicManaColor::White => dst[3] = 1.0,
    };
    match color {
        CardColor::Red => dst[0] = 1.0,
        CardColor::Blue => dst[1] = 1.0,
        CardColor::Green => dst[2] = 1.0,
        CardColor::White => dst[3] = 1.0,
        CardColor::Wound => dst[4] = 1.0,
        CardColor::Colorless => dst[5] = 1.0,
    }
    // Multi-hot encoding for UE dual-color AAs preserves the 6-float slice and RL checkpoint compatibility.
    if let PoweredBy::Either(c1, c2) = powered_by {
        set_basic(dst, c1);
        set_basic(dst, c2);
    }
}

fn write_powered_by(dst: &mut [f32], powered_by: PoweredBy) {
    debug_assert!(dst.len() >= 6);
    let set_basic = |dst: &mut [f32], color: BasicManaColor| match color {
        BasicManaColor::Red => dst[0] = 1.0,
        BasicManaColor::Blue => dst[1] = 1.0,
        BasicManaColor::Green => dst[2] = 1.0,
        BasicManaColor::White => dst[3] = 1.0,
    };
    match powered_by {
        PoweredBy::None => {}
        PoweredBy::Single(color) => set_basic(dst, color),
        // Multi-hot encoding preserves the 6-float slice and RL checkpoint compatibility.
        PoweredBy::Either(c1, c2) => {
            set_basic(dst, c1);
            set_basic(dst, c2);
        }
        PoweredBy::AnyBasic => dst[4] = 1.0,
        PoweredBy::Free => dst[5] = 1.0,
    }
}

fn write_card_categories(dst: &mut [f32], categories: &[CardCategory]) {
    debug_assert!(dst.len() >= 6);
    for &cat in categories {
        match cat {
            CardCategory::Movement => dst[0] = 1.0,
            CardCategory::Combat => dst[1] = 1.0,
            CardCategory::Influence => dst[2] = 1.0,
            CardCategory::Healing => dst[3] = 1.0,
            CardCategory::Special | CardCategory::Action => dst[4] = 1.0,
            CardCategory::Banner => dst[5] = 1.0,
        }
    }
}

/// Write full card static stats (59 floats) for `HandCard`, `DeckCard`, and `DiscardCard`.
pub(crate) fn write_card_zone_stats(dst: &mut [f32], card_id: &str) {
    debug_assert!(dst.len() >= CARD_FULL_STATIC_DIM);
    let Some(def) = get_card(card_id) else {
        return;
    };
    write_card_type(&mut dst[0..5], def.card_type);
    write_card_color(&mut dst[5..11], def.color, def.powered_by);
    write_powered_by(&mut dst[11..17], def.powered_by);
    dst[17] = scale(def.sideways_value as f32, 5.0);
    dst[18] = f32::from(def.destroy_on_powered);
    write_card_categories(&mut dst[19..25], def.basic_categories);
    write_card_categories(&mut dst[25..31], def.powered_categories);
    write_headline(&mut dst[31..45], &extract_headline_values(&def.basic_effect));
    write_headline(&mut dst[45..59], &extract_headline_values(&def.powered_effect));
}

/// Write compact card static stats (53 floats, union categories) for `PlayAreaOrModifier`.
pub(crate) fn write_card_compact_stats(dst: &mut [f32], card_id: &str) {
    debug_assert!(dst.len() >= CARD_COMPACT_STATIC_DIM);
    let Some(def) = get_card(card_id) else {
        return;
    };
    write_card_type(&mut dst[0..5], def.card_type);
    write_card_color(&mut dst[5..11], def.color, def.powered_by);
    write_powered_by(&mut dst[11..17], def.powered_by);
    dst[17] = scale(def.sideways_value as f32, 5.0);
    dst[18] = f32::from(def.destroy_on_powered);
    write_card_categories(&mut dst[19..25], def.basic_categories);
    write_card_categories(&mut dst[19..25], def.powered_categories);
    write_headline(&mut dst[25..39], &extract_headline_values(&def.basic_effect));
    write_headline(&mut dst[39..53], &extract_headline_values(&def.powered_effect));
}

/// Write card static stats (47 floats, union categories, without `card_type`) for `Offer`.
pub(crate) fn write_offer_card_static_stats(dst: &mut [f32], card_id: &str) {
    debug_assert!(dst.len() >= OFFER_CARD_STATIC_DIM);
    let Some(def) = get_card(card_id) else {
        return;
    };
    write_card_color(&mut dst[0..6], def.color, def.powered_by);
    write_powered_by(&mut dst[6..12], def.powered_by);
    dst[12] = f32::from(def.destroy_on_powered);
    write_card_categories(&mut dst[13..19], def.basic_categories);
    write_card_categories(&mut dst[13..19], def.powered_categories);
    write_headline(&mut dst[19..33], &extract_headline_values(&def.basic_effect));
    write_headline(&mut dst[33..47], &extract_headline_values(&def.powered_effect));
}

/// Write static unit stats (31 floats) shared by `Unit` and `OfferKind::Unit`.
pub(crate) fn write_unit_static_stats(dst: &mut [f32], unit_id: &str) {
    debug_assert!(dst.len() >= UNIT_STATIC_DIM);
    let Some(def) = get_unit(unit_id) else {
        return;
    };
    dst[0] = scale(def.level as f32, 4.0);
    dst[1] = scale(def.influence_cost as f32, 15.0);
    dst[2] = scale(def.armor as f32, 10.0);

    for &res in def.resistances {
        match res {
            ResistanceElement::Physical => dst[3] = 1.0,
            ResistanceElement::Fire => dst[4] = 1.0,
            ResistanceElement::Ice => dst[5] = 1.0,
        }
    }

    for &site in def.recruit_sites {
        match site {
            RecruitSite::Village => dst[6] = 1.0,
            RecruitSite::Keep => dst[7] = 1.0,
            RecruitSite::MageTower => dst[8] = 1.0,
            RecruitSite::Monastery => dst[9] = 1.0,
            RecruitSite::City => dst[10] = 1.0,
            RecruitSite::Camp => dst[11] = 1.0,
            RecruitSite::MagicalGlade => dst[12] = 1.0,
        }
    }

    dst[13] = f32::from(def.is_hero);
    dst[14] = f32::from(def.reversed_reputation);
    dst[15] = f32::from(def.restricted_from_free_recruit);
    dst[16] = scale(def.abilities.len() as f32, 4.0);

    let mut max_move = 0u32;
    let mut max_melee = 0u32;
    let mut max_ranged = 0u32;
    let mut max_siege = 0u32;
    let mut max_block = 0u32;
    let mut max_inf = 0u32;
    let mut max_heal = 0u32;
    let mut has_mana_costed = false;
    let mut has_free = false;
    let mut has_special = false;

    for slot in def.abilities {
        if slot.mana_cost.is_some() {
            has_mana_costed = true;
        } else {
            has_free = true;
        }
        let h = unit_ability_headline_values(&slot.ability);
        max_move = max_move.max(h.move_val);
        max_block = max_block.max(h.block_val);
        max_inf = max_inf.max(h.influence_val);
        max_heal = max_heal.max(h.heal_val);
        if h.attack_val > 0 {
            match h.combat_type.unwrap_or(CombatType::Melee) {
                CombatType::Melee => max_melee = max_melee.max(h.attack_val),
                CombatType::Ranged => max_ranged = max_ranged.max(h.attack_val),
                CombatType::Siege => max_siege = max_siege.max(h.attack_val),
            }
        }
        if h.move_val == 0
            && h.attack_val == 0
            && h.block_val == 0
            && h.influence_val == 0
            && h.heal_val == 0
        {
            has_special = true;
        }
        if let Some(elem) = h.element {
            write_element_one_hot(&mut dst[24..28], elem);
        }
    }

    dst[17] = scale(max_move as f32, 10.0);
    dst[18] = scale(max_melee as f32, 10.0);
    dst[19] = scale(max_ranged as f32, 10.0);
    dst[20] = scale(max_siege as f32, 10.0);
    dst[21] = scale(max_block as f32, 10.0);
    dst[22] = scale(max_inf as f32, 10.0);
    dst[23] = scale(max_heal as f32, 10.0);
    // [24..28] filled by element mask above
    dst[28] = f32::from(has_mana_costed);
    dst[29] = f32::from(has_free);
    dst[30] = f32::from(has_special);
}

/// Write static skill stats (27 floats) shared by `Skill` and `OfferKind::CommonSkill`.
pub(crate) fn write_skill_static_stats(dst: &mut [f32], skill_id: &str) {
    debug_assert!(dst.len() >= SKILL_STATIC_DIM);
    let Some(def) = get_skill(skill_id) else {
        return;
    };
    match def.usage_type {
        SkillUsageType::OncePerTurn => dst[0] = 1.0,
        SkillUsageType::OncePerRound => dst[1] = 1.0,
        SkillUsageType::Passive => dst[2] = 1.0,
        SkillUsageType::Interactive => dst[3] = 1.0,
    }
    match def.phase_restriction {
        SkillPhaseRestriction::None => dst[4] = 1.0,
        SkillPhaseRestriction::CombatOnly => dst[5] = 1.0,
        SkillPhaseRestriction::MeleeAttackOnly => dst[6] = 1.0,
        SkillPhaseRestriction::RangedSiegeOrAttack => dst[7] = 1.0,
        SkillPhaseRestriction::BlockOnly => dst[8] = 1.0,
        SkillPhaseRestriction::NoCombat => dst[9] = 1.0,
        SkillPhaseRestriction::NotDuringInteraction => dst[10] = 1.0,
    }
    dst[11] = f32::from(def.is_motivation);
    dst[12] = f32::from(def.effect.is_some());
    if let Some(ref eff) = def.effect {
        write_headline(&mut dst[13..27], &extract_headline_values(eff));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::cards::ARTIFACT_IDS;

    #[test]
    fn artifact_sideways_slot_matches_rulebook_value_1() {
        let expected = scale(1.0, 5.0);
        for &id in ARTIFACT_IDS {
            let mut full = [0.0f32; CARD_FULL_STATIC_DIM];
            write_card_zone_stats(&mut full, id);
            assert_eq!(full[17], expected, "zone static sideways slot != 1/5 for {id}");

            let mut compact = [0.0f32; CARD_COMPACT_STATIC_DIM];
            write_card_compact_stats(&mut compact, id);
            assert_eq!(compact[17], expected, "compact static sideways slot != 1/5 for {id}");
        }
    }
}
