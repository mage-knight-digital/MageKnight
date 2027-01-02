//! Unit recruitment and activation enumeration.
//!
//! Enumerates `RecruitUnit` actions at inhabited sites and
//! `ActivateUnit` actions for ready units.

use mk_data::cards::CARD_WOUND;
use mk_data::units::{get_unit, is_combat_ability, is_noncombat_ability, UnitAbility};
use mk_types::enums::{CombatPhase, CombatType, ManaColor, UnitState};
use mk_types::legal_action::LegalAction;
use mk_types::modifier::RuleOverride;
use mk_types::pending::UnitAbilityChoiceOption;
use mk_types::state::{CombatState, GameState, PlayerFlags};

use crate::commerce;
use crate::select_enemy::select_enemy_has_target;
use crate::unit_eligibility::{has_allowed_ready_unit_target, has_allowed_wounded_unit};

/// Enumerate actions to spend accumulated healing points on hand wounds or wounded units.
///
/// Allowed at any point during a turn outside combat (including while Resting).
/// Cost is 1 HP per hero Wound and `unit.level` HP (1-4) per unit wound.
pub(super) fn enumerate_healing_pool_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    if crate::pvp::is_in_any_combat(state) {
        return;
    }

    let player = &state.players[player_idx];
    if player.healing_points == 0 {
        return;
    }

    if player.hand.iter().any(|c| c.as_str() == CARD_WOUND) {
        actions.push(LegalAction::SpendHealingOnHero);
    }

    for unit in &player.units {
        if unit.wounded && player.healing_points >= unit.level as u32 {
            actions.push(LegalAction::SpendHealingOnUnit {
                unit_instance_id: unit.instance_id.clone(),
            });
        }
    }
}

pub(super) fn enumerate_unit_actions(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    // Guard: not in combat, not resting, not sharing a non-exempt hex
    if commerce::non_reputation_interaction_block(state, player_idx, true).is_some() {
        return;
    }

    // Guard: X-space (rep -7) blocks all inhabited site interaction including recruitment
    if commerce::is_blocked_by_x_space_reputation(state, player_idx) {
        return;
    }

    // Guard: On Her Own (+3 Influence mode) blocks recruiting units for Influence this turn
    if crate::modifiers::is_rule_active(state, player_idx, RuleOverride::CannotRecruit) {
        return;
    }

    // Guard: must be interacting with a site
    if !player.flags.contains(PlayerFlags::IS_INTERACTING) {
        return;
    }

    // Guard: player must be on a hex with an accessible recruitment site
    // (or at/adjacent to a conquered Volkare's Camp, #499).
    let pos = match player.position {
        Some(p) => p,
        None => return,
    };
    let hex_state = match state.map.hexes.get(&pos.key()) {
        Some(h) => h,
        None => return,
    };
    let camp_adjacent = crate::volkare::conquered_volkare_camp_at_or_adjacent(state, pos).is_some();
    let site = hex_state.site.as_ref();
    let recruit_site = site
        .filter(|s| commerce::site_accessible_for_recruitment_at(state, pos, s, &player.id))
        .and_then(|s| commerce::site_type_to_recruit_site(s.site_type));

    if recruit_site.is_none() && !camp_adjacent {
        return;
    }

    let city_color = if commerce::has_white_city_access(state, pos) {
        Some(mk_types::enums::BasicManaColor::White)
    } else {
        site.and_then(|s| s.city_color)
    };

    // Command limit check (normal slots + Bonds of Loyalty slot + unattached play_area Banner of Command)
    let slots = commerce::recruit_slot_availability_with_play_area_banner(player);
    if !slots.has_normal_slot && !slots.has_bonds_slot {
        return;
    }

    // Effective influence accounts for blanket reputation bonus + city/camp shield tokens
    let effective_influence = commerce::compute_effective_influence(state, player_idx);

    // Enumerate per unit in offer
    for (offer_idx, unit_id) in state.offers.units.iter().enumerate() {
        let unit = match get_unit(unit_id.as_str()) {
            Some(u) => u,
            None => continue,
        };

        // Check unit is available at this site or via conquered Volkare's Camp
        if !commerce::unit_available_at_camp_or_site(
            unit,
            recruit_site,
            city_color,
            state
                .scenario_config
                .cross_recruit_keep_village_and_tower_monastery,
            camp_adjacent,
        ) {
            continue;
        }

        // Heroes/Thugs exclusion
        if commerce::violates_hero_thug_exclusion(
            unit_id.as_str(),
            &player.units_recruited_this_interaction,
        ) {
            continue;
        }

        // Deterministic order: normal slot (false) first, then Bonds of Loyalty slot (true).
        for use_bonds_of_loyalty in [false, true] {
            let slot_open = if use_bonds_of_loyalty {
                slots.has_bonds_slot
            } else {
                slots.has_normal_slot
            };
            if !slot_open {
                continue;
            }

            let cost_options = commerce::compute_camp_or_site_recruit_cost_options(
                state,
                player_idx,
                site,
                recruit_site,
                unit,
                effective_influence,
                use_bonds_of_loyalty,
            );

            for option in cost_options {
                // Check player can afford (using effective influence which includes blanket bonus)
                if effective_influence < option.influence_cost {
                    continue;
                }

                if unit.requires_mana_to_recruit() {
                    for color in mk_types::enums::ALL_BASIC_MANA_COLORS {
                        if crate::mana::can_afford_for_current_mode(
                            state,
                            player_idx,
                            ManaColor::from(color),
                        ) {
                            actions.push(LegalAction::RecruitUnit {
                                unit_id: unit_id.clone(),
                                offer_index: offer_idx,
                                influence_cost: option.influence_cost,
                                use_bonds_of_loyalty,
                                discount_reputation_penalty: option.reputation_penalty,
                                mana_color: Some(color),
                            });
                        }
                    }
                } else {
                    actions.push(LegalAction::RecruitUnit {
                        unit_id: unit_id.clone(),
                        offer_index: offer_idx,
                        influence_cost: option.influence_cost,
                        use_bonds_of_loyalty,
                        discount_reputation_penalty: option.reputation_penalty,
                        mana_color: None,
                    });
                }
            }
        }
    }
}

// =============================================================================
// Unit activation enumeration
// =============================================================================

/// Check if a combat ability is allowed in the current combat phase.
///
/// At fortified sites, ranged attacks are blocked during RangedSiege — only
/// siege attacks work against fortifications. Ranged is still allowed in Attack phase.
pub(crate) fn phase_allows_ability(ability: &UnitAbility, phase: CombatPhase, is_fortified: bool) -> bool {
    match ability {
        UnitAbility::Attack { .. } | UnitAbility::AttackWithRepCost { .. } => {
            phase == CombatPhase::Attack
        }
        UnitAbility::Block { .. } => phase == CombatPhase::Block,
        UnitAbility::RangedAttack { .. } => {
            if is_fortified && phase == CombatPhase::RangedSiege {
                return false;
            }
            phase == CombatPhase::RangedSiege || phase == CombatPhase::Attack
        }
        UnitAbility::SiegeAttack { .. } => {
            phase == CombatPhase::RangedSiege || phase == CombatPhase::Attack
        }
        UnitAbility::AttackOrBlockWoundSelf { .. } => {
            // Grants Attack in Attack phase or Block in Block phase
            phase == CombatPhase::Attack || phase == CombatPhase::Block
        }
        UnitAbility::SelectCombatEnemy(_) => {
            // Can target enemies in any combat phase
            true
        }
        UnitAbility::CoordinatedFire { .. } => {
            // Ranged Attack + unit attack bonus: usable in RangedSiege and Attack phases
            // (not blocked by fortification in RangedSiege since the +1 bonus also applies to Siege attacks).
            matches!(phase, CombatPhase::RangedSiege | CombatPhase::Attack)
        }
        UnitAbility::AltemMagesColdFire { .. } => {
            // ColdFire melee Attack (Attack phase) or ColdFire Block (Block phase).
            // RangedSiege is allowed only when AddSiegeToAttacks is active (checked by callers).
            matches!(phase, CombatPhase::Attack | CombatPhase::Block)
        }
        UnitAbility::AltemMagesAttackModifier => {
            // Modifier applies to future attacks — all combat phases
            matches!(phase, CombatPhase::RangedSiege | CombatPhase::Block | CombatPhase::Attack)
        }
        _ => false, // Non-combat abilities never allowed in combat
    }
}

/// Whether a unit combat ability produces a melee attack that `AddSiegeToAttacks`
/// promotes to a Siege attack usable during `CombatPhase::RangedSiege`.
fn is_melee_unit_attack_ability(ability: &UnitAbility) -> bool {
    matches!(
        ability,
        UnitAbility::Attack { .. }
            | UnitAbility::AttackWithRepCost { .. }
            | UnitAbility::AttackOrBlockWoundSelf { .. }
            | UnitAbility::AltemMagesColdFire { .. }
    )
}

/// Whether a `UnitAbilityChoiceOption` is legal in the current combat phase.
///
/// Shared between `legal_actions::pending` enumeration and
/// `action_pipeline::units` resolution so both agree on phase-gated options.
pub(crate) fn unit_ability_choice_option_allowed(
    option: &UnitAbilityChoiceOption,
    combat_phase: Option<CombatPhase>,
    allow_ranged_siege_melee: bool,
) -> bool {
    match option {
        UnitAbilityChoiceOption::GainAttack { .. }
        | UnitAbilityChoiceOption::GainColdFireAttack { .. } => {
            combat_phase == Some(CombatPhase::Attack)
                || (allow_ranged_siege_melee && combat_phase == Some(CombatPhase::RangedSiege))
        }
        UnitAbilityChoiceOption::GainBlock { .. }
        | UnitAbilityChoiceOption::GainColdFireBlock { .. } => {
            combat_phase == Some(CombatPhase::Block)
        }
        _ => true,
    }
}

/// Check whether a unit ability slot is playable right now in the given combat state.
///
/// Enforces combat-ability classification, phase/fortification gating, an
/// eligible target for enemy-targeting abilities, and mana affordability.
/// Shared between `enumerate_unit_activations`, Heroes assault payment eligibility, and
/// `apply_activate_unit`.
pub(crate) fn ability_is_playable_in_combat(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    slot: &mk_data::units::UnitAbilitySlot,
) -> bool {
    ability_is_playable_in_combat_with(state, player_idx, combat, slot, |color| {
        crate::mana::can_afford_mana_cost(state, player_idx, color)
    })
}

/// Whether `attack_type` is blocked by fortification in PvE `CombatPhase::RangedSiege`.
///
/// Reuses `eligible_attack_targets` (backed by `combat_resolution::enemy_fortification`) so
/// unit Ranged abilities and resolved Bow choices stay in parity with `is_wall_fortified`,
/// `RuleOverride::IgnoreFortification`, `Unfortified` enemies, provoked rampagers, `Expose`,
/// and declared targets.
pub(super) fn attack_type_blocked_in_rangedsiege(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    attack_type: CombatType,
) -> bool {
    if combat.phase != CombatPhase::RangedSiege {
        return false;
    }
    let player_id = &state.players[player_idx].id;
    let eligible = super::combat::eligible_attack_targets(
        combat,
        attack_type,
        &state.active_modifiers,
        Some(player_id.as_str()),
    );
    if let Some(declared) = combat
        .declared_attack_targets
        .as_deref()
        .filter(|targets| !targets.is_empty())
    {
        return !declared.iter().all(|target| eligible.contains(target));
    }
    eligible.is_empty()
}

/// Whether `UnitAbility::RangedAttack` is blocked by fortification in `CombatPhase::RangedSiege`.
fn ranged_attack_blocked_by_fortification(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
) -> bool {
    let effective_type = if crate::combat::has_ranged_to_siege_modifier(state, player_idx) {
        CombatType::Siege
    } else {
        CombatType::Ranged
    };
    attack_type_blocked_in_rangedsiege(state, player_idx, combat, effective_type)
}

/// `ability_is_playable_in_combat` with a caller-supplied mana affordability check.
fn ability_is_playable_in_combat_with(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    slot: &mk_data::units::UnitAbilitySlot,
    can_afford: impl Fn(ManaColor) -> bool,
) -> bool {
    if matches!(slot.ability, UnitAbility::Other { .. }) || !is_combat_ability(&slot.ability) {
        return false;
    }
    let ranged_blocked = ranged_attack_blocked_by_fortification(state, player_idx, combat);
    let melee_as_siege = combat.phase == CombatPhase::RangedSiege
        && crate::combat::has_add_siege_to_attacks(state, player_idx)
        && is_melee_unit_attack_ability(&slot.ability);
    if !melee_as_siege && !phase_allows_ability(&slot.ability, combat.phase, ranged_blocked) {
        return false;
    }
    if let UnitAbility::SelectCombatEnemy(template) = &slot.ability {
        if !select_enemy_has_target(state, player_idx, combat, template) {
            return false;
        }
    }
    if matches!(slot.ability, UnitAbility::AltemMagesAttackModifier)
        && !can_afford(ManaColor::Black)
    {
        return false;
    }
    slot.mana_cost
        .is_none_or(|color| can_afford(ManaColor::from(color)))
}

/// Combat-wide conditions for activating any unit in `combat`, independent of
/// Heroes assault payment: the player must be active, the unit must be allowed
/// (Dungeon/Tomb/burning monastery blocks non-Bonds units), and the phase must
/// not be Assign Damage.
pub(crate) fn unit_combat_base_gate(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    unit_instance_id: Option<&str>,
) -> Result<(), &'static str> {
    if !super::is_active_player(state, player_idx) {
        return Err("not active player in combat");
    }
    let allowed = match unit_instance_id {
        Some(id) => crate::combat_resolution::is_unit_allowed_in_combat(
            combat,
            &state.players[player_idx],
            id,
        ),
        None => {
            combat.units_allowed
                && combat.allowed_unit_instance_id.is_none()
                && combat.combat_context != mk_types::enums::CombatContext::MazeOrLabyrinth
        }
    };
    if !allowed {
        return Err("units are not allowed in this combat");
    }
    if combat.phase == CombatPhase::AssignDamage {
        return Err("cannot activate unit during AssignDamage phase");
    }
    Ok(())
}

/// Combat-wide conditions for using any ability of `unit_id` in `combat`:
/// [`unit_combat_base_gate`] plus the Heroes 2-Influence assault payment check.
/// Shared by enumeration, `apply_activate_unit`, and Call to Arms so a new
/// restriction applies to all of them.
pub(crate) fn unit_combat_gate(
    state: &GameState,
    player_idx: usize,
    combat: &CombatState,
    unit_id: &str,
    unit_instance_id: Option<&str>,
) -> Result<(), &'static str> {
    unit_combat_base_gate(state, player_idx, combat, unit_instance_id)?;
    if crate::combat_resolution::unit_requires_heroes_assault_payment(combat, unit_id)
        && !combat.paid_heroes_assault_influence
    {
        return Err("Heroes require 2 influence payment during assault");
    }
    Ok(())
}

/// Combat-wide conditions for activating any unit in active PvP combat:
/// the player must be the current PvP actor, not in `DefenderAttendance`,
/// and not in `AssignDamage`.
pub(crate) fn unit_pvp_combat_gate(
    state: &GameState,
    player_idx: usize,
    pvp: &mk_types::state::PvpCombatState,
) -> Result<(), &'static str> {
    if !crate::pvp::is_pvp_active_player(state, player_idx) {
        return Err("not active player in PvP combat");
    }
    if pvp.phase == mk_types::enums::PvpCombatPhase::DefenderAttendance {
        return Err("cannot activate unit during DefenderAttendance");
    }
    if pvp.sub_phase == mk_types::enums::PvpSubPhase::AssignDamage {
        return Err("cannot activate unit during AssignDamage phase");
    }
    Ok(())
}

fn ability_is_playable_in_pvp_combat_with(
    state: &GameState,
    player_idx: usize,
    pvp: &mk_types::state::PvpCombatState,
    slot: &mk_data::units::UnitAbilitySlot,
    can_afford: impl Fn(ManaColor) -> bool,
) -> bool {
    if matches!(slot.ability, UnitAbility::Other { .. }) || !is_combat_ability(&slot.ability) {
        return false;
    }
    let Some(combat_phase) = crate::pvp::pvp_phase_as_combat_phase(pvp) else {
        return false;
    };
    let ranged_blocked = crate::pvp::is_pvp_ranged_blocked(state, player_idx);
    let melee_as_siege = crate::pvp::pvp_ranged_siege_allows_melee_unit_attack(state, player_idx)
        && is_melee_unit_attack_ability(&slot.ability);
    if !melee_as_siege && !phase_allows_ability(&slot.ability, combat_phase, ranged_blocked) {
        return false;
    }
    if let UnitAbility::SelectCombatEnemy(template) = &slot.ability {
        if !crate::pvp::pvp_select_enemy_has_target(
            state,
            player_idx,
            template,
            None,
            slot.mana_cost,
        ) {
            return false;
        }
    }
    if matches!(slot.ability, UnitAbility::AltemMagesAttackModifier)
        && !can_afford(ManaColor::Black)
    {
        return false;
    }
    slot.mana_cost
        .is_none_or(|color| can_afford(ManaColor::from(color)))
}

/// Whether a unit ability slot can be used right now, ignoring the unit's own
/// readiness and the combat's `units_allowed` / Heroes assault gates.
///
/// In combat this is `ability_is_playable_in_combat`; outside combat only
/// non-combat abilities that have a target (wounds to heal, a unit to ready,
/// a token to peek at) and whose mana can be paid are usable. `can_afford`
/// decides whether one mana of a color can be paid.
pub(crate) fn unit_ability_usable_now(
    state: &GameState,
    player_idx: usize,
    slot: &mk_data::units::UnitAbilitySlot,
    can_afford: impl Fn(ManaColor) -> bool,
) -> bool {
    if let Some(combat) = state.combat.as_deref() {
        return ability_is_playable_in_combat_with(state, player_idx, combat, slot, can_afford);
    }
    if let Some(pvp) = state.pvp_combat.as_deref() {
        return ability_is_playable_in_pvp_combat_with(state, player_idx, pvp, slot, can_afford);
    }
    let player = &state.players[player_idx];
    if matches!(slot.ability, UnitAbility::Other { .. }) || !is_noncombat_ability(&slot.ability) {
        return false;
    }
    let has_target = match slot.ability {
        UnitAbility::Heal { .. } => {
            player.hand.iter().any(|c| c.as_str() == CARD_WOUND)
                || has_allowed_wounded_unit(state, player_idx)
        }
        UnitAbility::ReadyUnit { max_level } => {
            has_allowed_ready_unit_target(state, player_idx, max_level)
        }
        UnitAbility::ScoutPeek { distance, .. } => {
            has_scout_peek_targets(state, player_idx, distance)
        }
        _ => true,
    };
    if !has_target {
        return false;
    }
    if matches!(slot.ability, UnitAbility::AltemMagesAttackModifier)
        && !can_afford(ManaColor::Black)
    {
        return false;
    }
    slot.mana_cost
        .is_none_or(|color| can_afford(ManaColor::from(color)))
}

/// Whether `slot` can consume an active `ManaTokenSource::Immediate` token right now.
pub(crate) fn unit_ability_consumes_immediate_mana(
    state: &GameState,
    player_idx: usize,
    slot: &mk_data::units::UnitAbilitySlot,
) -> bool {
    if let Some(color) = slot.mana_cost {
        return crate::mana::can_pay_color_using_immediate_mana(
            state,
            player_idx,
            ManaColor::from(color),
        );
    }
    match slot.ability {
        UnitAbility::AltemMagesAttackModifier => {
            crate::mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Black)
        }
        UnitAbility::AltemMagesColdFire { .. } => {
            crate::mana::can_pay_color_using_immediate_mana(state, player_idx, ManaColor::Blue)
                || crate::mana::can_pay_color_using_immediate_mana(
                    state,
                    player_idx,
                    ManaColor::Red,
                )
        }
        _ => false,
    }
}

/// `unit_ability_usable_now` paid from the player's current mana. Used by
/// both enumeration and `apply_activate_unit`, so they agree on what a
/// recruited unit can do.
pub(crate) fn unit_ability_usable_with_own_mana(
    state: &GameState,
    player_idx: usize,
    slot: &mk_data::units::UnitAbilitySlot,
) -> bool {
    unit_ability_usable_now(state, player_idx, slot, |color| {
        crate::mana::can_afford_mana_cost(state, player_idx, color)
    })
}

/// Enumerate `ActivateUnit` actions for all ready, unwounded units.
///
/// Works for both combat (attack/block/ranged/siege abilities) and normal
/// turn (move/influence/heal abilities). Checks mana affordability and
/// phase gating.
pub(super) fn enumerate_unit_activations(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];
    let combat = state.combat.as_deref();

    for unit in &player.units {
        // Skip spent or wounded units
        if unit.state != UnitState::Ready || unit.wounded {
            continue;
        }
        if !crate::unit_eligibility::is_unit_allowed_by_maze_restriction(
            state,
            player_idx,
            unit.instance_id.as_str(),
        ) {
            continue;
        }

        if let Some(combat) = combat {
            if unit_combat_gate(
                state,
                player_idx,
                combat,
                unit.unit_id.as_str(),
                Some(unit.instance_id.as_str()),
            )
            .is_err()
            {
                continue;
            }
        } else if let Some(pvp) = state.pvp_combat.as_deref() {
            if unit_pvp_combat_gate(state, player_idx, pvp).is_err() {
                continue;
            }
        }

        let unit_def = match get_unit(unit.unit_id.as_str()) {
            Some(d) => d,
            None => continue,
        };

        for (idx, slot) in unit_def.abilities.iter().enumerate() {
            if !unit_ability_usable_with_own_mana(state, player_idx, slot) {
                continue;
            }

            actions.push(LegalAction::ActivateUnit {
                unit_instance_id: unit.instance_id.clone(),
                ability_index: idx,
            });
        }
    }
}

/// Check if any valid ScoutPeek targets exist (face-down enemies in range or non-empty draw piles).
fn has_scout_peek_targets(state: &GameState, player_idx: usize, distance: u32) -> bool {
    use mk_types::enums::EnemyColor;

    let player_pos = match state.players[player_idx].position {
        Some(p) => p,
        None => return false,
    };

    // Check face-down enemies on map within distance
    for hex_state in state.map.hexes.values() {
        if player_pos.distance(hex_state.coord) > distance {
            continue;
        }
        if hex_state
            .enemies
            .iter()
            .any(crate::unit_abilities::is_scout_peekable_hex_enemy)
        {
            return true;
        }
    }

    // Check non-empty enemy draw piles
    for &color in &[
        EnemyColor::Green, EnemyColor::Gray, EnemyColor::Brown,
        EnemyColor::Violet, EnemyColor::White, EnemyColor::Red,
    ] {
        if !mk_data::enemy_piles::get_draw_pile(&state.enemy_tokens, color).is_empty() {
            return true;
        }
    }

    false
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::units::{
        UNIT_ALTEM_MAGES, UNIT_FORESTERS, UNIT_HERO_BLUE, UNIT_HERO_RED, UNIT_PEASANTS, UNIT_THUGS,
        UNIT_UTEM_SWORDSMEN,
    };
    use crate::mana::can_afford_basic_mana as can_afford_mana;
    use crate::commerce::{
        refugee_camp_cost_modifier, reputation_cost_modifier, violates_hero_thug_exclusion,
    };
    use mk_types::enums::BasicManaColor;
    use mk_types::ids::UnitId;

    // --- reputation_cost_modifier ---

    #[test]
    fn rep_mod_zero() {
        assert_eq!(reputation_cost_modifier(0), 0);
    }

    #[test]
    fn rep_mod_negative() {
        assert_eq!(reputation_cost_modifier(-1), 0);
        assert_eq!(reputation_cost_modifier(-2), 1);
        assert_eq!(reputation_cost_modifier(-3), 1);
        assert_eq!(reputation_cost_modifier(-4), 2);
        assert_eq!(reputation_cost_modifier(-5), 3);
        assert_eq!(reputation_cost_modifier(-6), 5);
        assert_eq!(reputation_cost_modifier(-7), 5);
    }

    #[test]
    fn rep_mod_positive() {
        assert_eq!(reputation_cost_modifier(1), 0);
        assert_eq!(reputation_cost_modifier(2), -1);
        assert_eq!(reputation_cost_modifier(3), -1);
        assert_eq!(reputation_cost_modifier(4), -2);
        assert_eq!(reputation_cost_modifier(5), -2);
        assert_eq!(reputation_cost_modifier(6), -3);
        assert_eq!(reputation_cost_modifier(7), -5);
    }

    // --- refugee_camp_cost_modifier ---

    #[test]
    fn camp_mod_village_unit() {
        let u = get_unit(UNIT_PEASANTS).unwrap();
        assert_eq!(refugee_camp_cost_modifier(u), 0);
    }

    #[test]
    fn camp_mod_keep_unit() {
        let u = get_unit(UNIT_UTEM_SWORDSMEN).unwrap();
        assert_eq!(refugee_camp_cost_modifier(u), 1);
    }

    #[test]
    fn camp_mod_city_unit() {
        let u = get_unit(UNIT_ALTEM_MAGES).unwrap();
        assert_eq!(refugee_camp_cost_modifier(u), 3);
    }

    // --- hero/thug exclusion ---

    #[test]
    fn hero_blocked_by_thugs() {
        let recruited = vec![UnitId::from(UNIT_THUGS)];
        assert!(violates_hero_thug_exclusion(UNIT_HERO_BLUE, &recruited));
    }

    #[test]
    fn thugs_blocked_by_hero() {
        let recruited = vec![UnitId::from(UNIT_HERO_RED)];
        assert!(violates_hero_thug_exclusion(UNIT_THUGS, &recruited));
    }

    #[test]
    fn no_exclusion_normal() {
        let recruited = vec![UnitId::from(UNIT_PEASANTS)];
        assert!(!violates_hero_thug_exclusion(UNIT_FORESTERS, &recruited));
    }

    // --- can_afford_mana ---

    fn test_state() -> GameState {
        let mut state = crate::setup::create_solo_game(42, mk_types::enums::Hero::Tovak);
        state.players[0].pure_mana.clear();
        state.players[0].crystals = Default::default();
        state.source.dice.clear();
        state
    }

    #[test]
    fn afford_mana_matching_token() {
        let mut state = test_state();
        state.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: ManaColor::Red,
            source: mk_types::state::ManaTokenSource::Die,
            cannot_power_spells: false,
        });
        assert!(can_afford_mana(&state, 0, BasicManaColor::Red));
        assert!(!can_afford_mana(&state, 0, BasicManaColor::Blue));
    }

    #[test]
    fn afford_mana_gold_token() {
        let mut state = test_state();
        state.players[0].pure_mana.push(mk_types::state::ManaToken {
            color: ManaColor::Gold,
            source: mk_types::state::ManaTokenSource::Die,
            cannot_power_spells: false,
        });
        assert!(can_afford_mana(&state, 0, BasicManaColor::Red));
        assert!(can_afford_mana(&state, 0, BasicManaColor::Blue));
    }

    #[test]
    fn afford_mana_crystal() {
        let mut state = test_state();
        state.players[0].crystals.blue = 1;
        assert!(can_afford_mana(&state, 0, BasicManaColor::Blue));
        assert!(!can_afford_mana(&state, 0, BasicManaColor::Red));
    }

    // --- phase_allows_ability ---

    #[test]
    fn phase_attack_only_in_attack() {
        let atk = UnitAbility::Attack { value: 3, element: mk_types::enums::Element::Physical };
        assert!(phase_allows_ability(&atk, CombatPhase::Attack, false));
        assert!(!phase_allows_ability(&atk, CombatPhase::Block, false));
        assert!(!phase_allows_ability(&atk, CombatPhase::RangedSiege, false));
    }

    #[test]
    fn phase_block_only_in_block() {
        let blk = UnitAbility::Block { value: 3, element: mk_types::enums::Element::Physical };
        assert!(phase_allows_ability(&blk, CombatPhase::Block, false));
        assert!(!phase_allows_ability(&blk, CombatPhase::Attack, false));
        assert!(!phase_allows_ability(&blk, CombatPhase::RangedSiege, false));
    }

    #[test]
    fn phase_ranged_in_rangedsiege_and_attack() {
        let rng = UnitAbility::RangedAttack { value: 2, element: mk_types::enums::Element::Fire };
        assert!(phase_allows_ability(&rng, CombatPhase::RangedSiege, false));
        assert!(phase_allows_ability(&rng, CombatPhase::Attack, false));
        assert!(!phase_allows_ability(&rng, CombatPhase::Block, false));
    }

    #[test]
    fn phase_siege_in_rangedsiege_and_attack() {
        let siege = UnitAbility::SiegeAttack { value: 4, element: mk_types::enums::Element::Physical };
        assert!(phase_allows_ability(&siege, CombatPhase::RangedSiege, false));
        assert!(phase_allows_ability(&siege, CombatPhase::Attack, false));
        assert!(!phase_allows_ability(&siege, CombatPhase::Block, false));
    }

    // --- fortification restriction ---

    #[test]
    fn ranged_blocked_at_fortified_in_rangedsiege() {
        let rng = UnitAbility::RangedAttack { value: 2, element: mk_types::enums::Element::Fire };
        assert!(!phase_allows_ability(&rng, CombatPhase::RangedSiege, true),
            "ranged blocked at fortified site in RangedSiege");
        // Still allowed in Attack phase even at fortified
        assert!(phase_allows_ability(&rng, CombatPhase::Attack, true));
    }

    #[test]
    fn siege_allowed_at_fortified_in_rangedsiege() {
        let siege = UnitAbility::SiegeAttack { value: 4, element: mk_types::enums::Element::Physical };
        assert!(phase_allows_ability(&siege, CombatPhase::RangedSiege, true),
            "siege should work at fortified site");
        assert!(phase_allows_ability(&siege, CombatPhase::Attack, true));
    }

    #[test]
    fn phase_coordinated_fire_in_rangedsiege_and_attack() {
        let cf = UnitAbility::CoordinatedFire {
            ranged_value: 1,
            element: mk_types::enums::Element::Physical,
            unit_attack_bonus: 1,
        };
        assert!(phase_allows_ability(&cf, CombatPhase::RangedSiege, false));
        assert!(phase_allows_ability(&cf, CombatPhase::RangedSiege, true));
        assert!(phase_allows_ability(&cf, CombatPhase::Attack, false));
        assert!(phase_allows_ability(&cf, CombatPhase::Attack, true));
        assert!(!phase_allows_ability(&cf, CombatPhase::Block, false));
    }

    #[test]
    fn phase_altem_mages_coldfire_in_attack_and_block_only() {
        let cf = UnitAbility::AltemMagesColdFire {
            base: 5,
            blue_value: 7,
            red_value: 7,
            both_value: 9,
        };
        assert!(phase_allows_ability(&cf, CombatPhase::Attack, false));
        assert!(phase_allows_ability(&cf, CombatPhase::Block, false));
        assert!(!phase_allows_ability(&cf, CombatPhase::RangedSiege, false));
        assert!(!phase_allows_ability(&cf, CombatPhase::AssignDamage, false));
    }

    #[test]
    fn choice_option_coldfire_attack_and_block_phase_gated() {
        use mk_types::pending::AltemMagesManaScaling;
        let atk = UnitAbilityChoiceOption::GainColdFireAttack {
            value: 5,
            mana_cost: AltemMagesManaScaling::Free,
        };
        let blk = UnitAbilityChoiceOption::GainColdFireBlock {
            value: 5,
            mana_cost: AltemMagesManaScaling::Free,
        };

        assert!(unit_ability_choice_option_allowed(&atk, Some(CombatPhase::Attack), false));
        assert!(!unit_ability_choice_option_allowed(&atk, Some(CombatPhase::Block), false));
        assert!(!unit_ability_choice_option_allowed(&atk, Some(CombatPhase::RangedSiege), false));
        assert!(unit_ability_choice_option_allowed(&atk, Some(CombatPhase::RangedSiege), true));

        assert!(unit_ability_choice_option_allowed(&blk, Some(CombatPhase::Block), false));
        assert!(!unit_ability_choice_option_allowed(&blk, Some(CombatPhase::Attack), false));
        assert!(!unit_ability_choice_option_allowed(&blk, Some(CombatPhase::RangedSiege), false));
        assert!(!unit_ability_choice_option_allowed(&blk, Some(CombatPhase::RangedSiege), true));
    }
}
