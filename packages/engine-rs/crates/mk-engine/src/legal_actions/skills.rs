//! Skill activation enumeration.
//!
//! Produces `UseSkill` legal actions for skills the player can currently activate.

use mk_data::skills::{
    get_skill, SkillUsageType, SKILL_ARYTHEA_MOTIVATION, SKILL_BRAEVALAR_REGENERATE,
    SKILL_GOLDYX_MOTIVATION, SKILL_KRANG_REGENERATE, SKILL_NOROWAS_MOTIVATION,
    SKILL_TOVAK_I_FEEL_NO_PAIN, SKILL_TOVAK_MOTIVATION, SKILL_WOLFHAWK_MOTIVATION,
};
use mk_types::legal_action::LegalAction;
use mk_types::state::GameState;

/// Enumerate all skill activations available to the player.
pub(super) fn enumerate_skill_activations(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player = &state.players[player_idx];

    for skill_id in &player.skills {
        let Some(def) = get_skill(skill_id.as_str()) else {
            continue;
        };

        // Skip unimplemented skills
        if def.effect.is_none() {
            continue;
        }

        // Skip passive skills (not manually activated)
        match def.usage_type {
            SkillUsageType::Passive => continue,
            SkillUsageType::Interactive => {
                // Interactive skills can be activated (cooldown: once per round)
                if player.skill_cooldowns.used_this_round.contains(skill_id) {
                    continue;
                }
            }
            SkillUsageType::OncePerTurn | SkillUsageType::OncePerRound => {}
        }

        // Skip flipped skills
        if player
            .skill_flip_state
            .flipped_skills
            .contains(skill_id)
        {
            continue;
        }

        // Check cooldowns
        match def.usage_type {
            SkillUsageType::OncePerTurn
                if player.skill_cooldowns.used_this_turn.contains(skill_id) =>
            {
                continue;
            }
            SkillUsageType::OncePerRound
                if player.skill_cooldowns.used_this_round.contains(skill_id) =>
            {
                continue;
            }
            _ => {}
        }

        // Shared contextual eligibility (phase, motivation cross-cooldown,
        // sideways exclusivity, preconditions, and interaction gating).
        if !crate::skills::activation::is_skill_usable_in_context(
            state, player_idx, skill_id, &def, None,
        ) {
            continue;
        }

        actions.push(LegalAction::UseSkill {
            skill_id: skill_id.clone(),
        });
    }
}

/// Skills whose effects can draw cards — these can escape slow recovery
/// by drawing non-wound cards into hand.
/// - 5 hero motivation skills each draw 2 cards
/// - tovak_i_feel_no_pain discards a wound then draws 1
/// - krang/braevalar_regenerate consume mana, remove wound, conditionally draw
const CARD_DRAWING_SKILLS: &[&str] = &[
    SKILL_ARYTHEA_MOTIVATION,
    SKILL_TOVAK_MOTIVATION,
    SKILL_GOLDYX_MOTIVATION,
    SKILL_NOROWAS_MOTIVATION,
    SKILL_WOLFHAWK_MOTIVATION,
    SKILL_TOVAK_I_FEEL_NO_PAIN,
    SKILL_KRANG_REGENERATE,
    SKILL_BRAEVALAR_REGENERATE,
];

/// Enumerate only card-drawing skills available to the player.
/// Used when must_slow_recover is true — these are the only skills that
/// can provide a playable card to satisfy the minimum turn requirement.
pub(super) fn enumerate_card_drawing_skills(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    // Reuse full skill enumeration, then filter to card-drawing skills only.
    let mut all_skills = Vec::new();
    enumerate_skill_activations(state, player_idx, &mut all_skills);
    for action in all_skills {
        if let LegalAction::UseSkill { ref skill_id } = action {
            if CARD_DRAWING_SKILLS.contains(&skill_id.as_str()) {
                actions.push(action);
            }
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use mk_types::enums::*;
    use mk_types::ids::SkillId;
    use mk_types::state::*;

    fn test_state_with_skill(skill_id: &str) -> GameState {
        let mut state = crate::setup::create_solo_game(42, Hero::Arythea);
        state.round_phase = RoundPhase::PlayerTurns;
        state.phase = GamePhase::Round;
        state.players[0]
            .skills
            .push(SkillId::from(skill_id));
        state
    }

    #[test]
    fn owned_skill_enumerated() {
        let state = test_state_with_skill("arythea_dark_paths");
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_dark_paths")),
            "Should enumerate arythea_dark_paths"
        );
    }

    #[test]
    fn cooldown_blocks_reuse() {
        let mut state = test_state_with_skill("arythea_dark_paths");
        state.players[0]
            .skill_cooldowns
            .used_this_turn
            .push(SkillId::from("arythea_dark_paths"));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_dark_paths")),
            "Should not enumerate used skill"
        );
    }

    #[test]
    fn combat_phase_gating() {
        // arythea_hot_swordsmanship requires MeleeAttackOnly
        let mut state = test_state_with_skill("arythea_hot_swordsmanship");
        // Not in combat → should not enumerate
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_hot_swordsmanship")),
            "Should not enumerate MeleeAttackOnly outside combat"
        );

        // In combat Attack phase → should enumerate
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Attack,
            ..CombatState::default()
        }));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_hot_swordsmanship")),
            "Should enumerate MeleeAttackOnly in Attack phase"
        );
    }

    #[test]
    fn flipped_blocks_activation() {
        let mut state = test_state_with_skill("arythea_dark_paths");
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .push(SkillId::from("arythea_dark_paths"));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_dark_paths")),
            "Flipped skills should be blocked"
        );
    }

    #[test]
    fn motivation_cross_cooldown() {
        let mut state = test_state_with_skill("arythea_motivation");
        // Another player already used a motivation this round
        state.players[0]
            .skill_cooldowns
            .used_this_round
            .push(SkillId::from("tovak_motivation"));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_motivation")),
            "Motivation should be blocked when another motivation was used this round"
        );
    }

    #[test]
    fn unimplemented_skill_skipped() {
        let state = test_state_with_skill(mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT);
        // braevalar_shapeshift has effect: None (still a stub)
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT)),
            "Unimplemented skills should be skipped"
        );
    }

    #[test]
    fn no_combat_skill_blocked_in_combat() {
        let mut state = test_state_with_skill("arythea_dark_negotiation");
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_dark_negotiation")),
            "NoCombat skills should be blocked in combat"
        );
    }

    #[test]
    fn ranged_siege_or_attack_phases() {
        let mut state = test_state_with_skill("arythea_burning_power");

        // Block phase → not allowed
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            ..CombatState::default()
        }));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_burning_power")),
            "RangedSiegeOrAttack should not be available in Block phase"
        );

        // RangedSiege phase → allowed
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "arythea_burning_power")),
            "RangedSiegeOrAttack should be available in RangedSiege phase"
        );
    }

    // === Tier 2+3 skill enumeration tests ===

    #[test]
    fn shield_mastery_only_in_block_phase() {
        let mut state = test_state_with_skill("tovak_shield_mastery");

        // Outside combat → not available
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "tovak_shield_mastery")),
            "BlockOnly skill should not be available outside combat"
        );

        // Block phase → available
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            ..CombatState::default()
        }));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "tovak_shield_mastery")),
            "BlockOnly skill should be available in Block phase"
        );

        // Attack phase → not available
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "tovak_shield_mastery")),
            "BlockOnly skill should not be available in Attack phase"
        );
    }

    #[test]
    fn battle_hardened_combat_only() {
        let mut state = test_state_with_skill("krang_battle_hardened");

        // Outside combat → not available
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "krang_battle_hardened")),
            "CombatOnly skill should not be available outside combat"
        );

        // In combat → available
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "krang_battle_hardened")),
            "CombatOnly skill should be available in combat"
        );
    }

    #[test]
    fn leadership_combat_only() {
        let mut state = test_state_with_skill("norowas_leadership");

        // Outside combat → not available (combat-only)
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "norowas_leadership")),
        );

        // In combat → available
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "norowas_leadership")),
        );
    }

    #[test]
    fn influence_only_skill_suppressed_when_not_interacting() {
        let state = test_state_with_skill("wolfhawk_on_her_own");
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "wolfhawk_on_her_own")),
            "Influence-only skill should be suppressed when not interacting"
        );
    }

    #[test]
    fn influence_only_skill_available_when_interacting() {
        let mut state = test_state_with_skill("wolfhawk_on_her_own");
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "wolfhawk_on_her_own")),
            "Influence-only skill should be available when interacting"
        );
    }

    #[test]
    fn influence_only_skill_suppressed_after_rest_even_if_interacting_flag_stuck() {
        let mut state = test_state_with_skill("wolfhawk_on_her_own");
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_RESTED_THIS_TURN);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "wolfhawk_on_her_own")),
            "Influence-only skill should stay suppressed after resting"
        );
    }

    #[test]
    fn all_influence_only_skills_suppressed_when_not_interacting() {
        let influence_skills = [
            "arythea_dark_negotiation",
            "goldyx_glittering_fortune",
            "norowas_bright_negotiation",
            "wolfhawk_on_her_own",
            "braevalar_beguile",
        ];
        for id in influence_skills {
            let state = test_state_with_skill(id);
            let mut actions = Vec::new();
            enumerate_skill_activations(&state, 0, &mut actions);
            assert!(
                !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == id)),
                "{} should be suppressed when not interacting",
                id
            );
        }
    }

    #[test]
    fn tier2_skills_enumerable_outside_combat() {
        // These Tier 2 NoCombat skills should all be enumerable during normal turn
        // Note: braevalar_beguile is influence-only, so it's correctly suppressed
        // when not interacting (tested separately).
        let no_combat_skills = [
            "tovak_i_feel_no_pain",
        ];
        for id in no_combat_skills {
            let state = test_state_with_skill(id);
            let mut actions = Vec::new();
            enumerate_skill_activations(&state, 0, &mut actions);
            assert!(
                actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == id)),
                "{} should be enumerable during normal turn",
                id
            );
        }
    }

    #[test]
    fn tier2_no_restriction_skills_available_everywhere() {
        // goldyx_flight is OncePerRound+NoCombat, braevalar_thunderstorm is OncePerRound+None
        let state = test_state_with_skill("braevalar_thunderstorm");
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "braevalar_thunderstorm")),
            "No-restriction skill should be available outside combat"
        );

        // Also in combat
        let mut state = test_state_with_skill("braevalar_thunderstorm");
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == "braevalar_thunderstorm")),
            "No-restriction skill should be available in combat"
        );
    }
}
