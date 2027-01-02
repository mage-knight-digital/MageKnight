//! Skill activation enumeration.
//!
//! Produces `UseSkill` legal actions for skills the player can currently activate.

use mk_data::skills::{
    get_skill, SkillUsageType, SKILL_ARYTHEA_INVOCATION, SKILL_ARYTHEA_MOTIVATION,
    SKILL_BRAEVALAR_REGENERATE, SKILL_GOLDYX_MOTIVATION, SKILL_KRANG_REGENERATE,
    SKILL_NOROWAS_MOTIVATION, SKILL_TOVAK_I_FEEL_NO_PAIN, SKILL_TOVAK_MOTIVATION,
    SKILL_WOLFHAWK_MOTIVATION,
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

        // Shared contextual eligibility (phase, per-player motivation lockout,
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

    // Turn-scoped borrowed Arythea Invocation charge granted by Circlet of Proficiency (basic).
    if crate::skills::activation::has_borrowed_invocation_charge(state, player_idx) {
        let inv_id = mk_types::ids::SkillId::from(SKILL_ARYTHEA_INVOCATION);
        let already_emitted = actions
            .iter()
            .any(|a| matches!(a, LegalAction::UseSkill { skill_id } if *skill_id == inv_id));
        if !already_emitted {
            if let Some(def) = get_skill(SKILL_ARYTHEA_INVOCATION) {
                if crate::skills::activation::is_skill_usable_in_context(
                    state, player_idx, &inv_id, &def, None,
                ) {
                    actions.push(LegalAction::UseSkill { skill_id: inv_id });
                }
            }
        }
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

/// Enumerate available skill activations matching `predicate`.
pub(super) fn enumerate_skills_matching(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
    predicate: impl Fn(&str) -> bool,
) {
    let mut all_skills = Vec::new();
    enumerate_skill_activations(state, player_idx, &mut all_skills);
    for action in all_skills {
        if let LegalAction::UseSkill { ref skill_id } = action {
            if predicate(skill_id.as_str()) {
                actions.push(action);
            }
        }
    }
}

/// Enumerate available Motivation skill activations (usable before turn / in PvP Defender Attendance).
pub(super) fn enumerate_motivation_skills(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    enumerate_skills_matching(state, player_idx, actions, mk_data::skills::is_motivation_skill);
}

/// Enumerate only card-drawing skills available to the player.
/// Used when `all_wounds_blocks_turn` is true — these are the only skills that
/// can provide a playable card to satisfy the minimum turn requirement.
pub(super) fn enumerate_card_drawing_skills(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    enumerate_skills_matching(state, player_idx, actions, |id| {
        CARD_DRAWING_SKILLS.contains(&id)
    });
}

/// Enumerate `FlipSkillBack` actions for flipped skills whose flip-back trigger
/// is currently available.
pub(super) fn enumerate_skill_flip_backs(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    for skill_id in &state.players[player_idx].skill_flip_state.flipped_skills {
        if crate::skills::activation::can_flip_skill_back(state, player_idx, skill_id) {
            let action = LegalAction::FlipSkillBack {
                skill_id: skill_id.clone(),
            };
            if !actions.contains(&action) {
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
    use mk_data::skills::{
        SKILL_ARYTHEA_BURNING_POWER, SKILL_ARYTHEA_DARK_NEGOTIATION, SKILL_ARYTHEA_DARK_PATHS,
        SKILL_ARYTHEA_HOT_SWORDSMANSHIP, SKILL_BRAEVALAR_BEGUILE, SKILL_BRAEVALAR_THUNDERSTORM,
        SKILL_GOLDYX_GLITTERING_FORTUNE, SKILL_KRANG_BATTLE_HARDENED,
        SKILL_NOROWAS_BRIGHT_NEGOTIATION, SKILL_NOROWAS_LEADERSHIP, SKILL_TOVAK_SHIELD_MASTERY,
        SKILL_WOLFHAWK_ON_HER_OWN,
    };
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
        let state = test_state_with_skill(SKILL_ARYTHEA_DARK_PATHS);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_PATHS)),
            "Should enumerate arythea_dark_paths"
        );
    }

    #[test]
    fn cooldown_blocks_reuse() {
        let mut state = test_state_with_skill(SKILL_ARYTHEA_DARK_PATHS);
        state.players[0]
            .skill_cooldowns
            .used_this_turn
            .push(SkillId::from(SKILL_ARYTHEA_DARK_PATHS));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_PATHS)),
            "Should not enumerate used skill"
        );
    }

    #[test]
    fn combat_phase_gating() {
        // arythea_hot_swordsmanship requires MeleeAttackOnly
        let mut state = test_state_with_skill(SKILL_ARYTHEA_HOT_SWORDSMANSHIP);
        // Not in combat → should not enumerate
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_HOT_SWORDSMANSHIP)),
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
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_HOT_SWORDSMANSHIP)),
            "Should enumerate MeleeAttackOnly in Attack phase"
        );
    }

    #[test]
    fn flipped_blocks_activation() {
        let mut state = test_state_with_skill(SKILL_ARYTHEA_DARK_PATHS);
        state.players[0]
            .skill_flip_state
            .flipped_skills
            .push(SkillId::from(SKILL_ARYTHEA_DARK_PATHS));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_PATHS)),
            "Flipped skills should be blocked"
        );
    }

    #[test]
    fn motivation_per_player_lockout() {
        let mut state = test_state_with_skill(SKILL_ARYTHEA_MOTIVATION);
        // Same player already used another Motivation skill on this turn / before their next turn.
        state.players[0]
            .skill_cooldowns
            .used_this_round
            .push(SkillId::from(SKILL_TOVAK_MOTIVATION));
        state.players[0]
            .skill_cooldowns
            .active_until_next_turn
            .push(SkillId::from(SKILL_TOVAK_MOTIVATION));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_MOTIVATION)),
            "Motivation should be blocked while this player's Motivation lockout is active"
        );

        // Once the turn-scoped lockout expires, this player's second unused Motivation becomes usable.
        state.players[0]
            .skill_cooldowns
            .active_until_next_turn
            .clear();
        actions.clear();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_MOTIVATION)),
            "Unused second Motivation should be enumerated after turn-scoped lockout clears"
        );
    }

    #[test]
    fn shapeshift_enumerated_outside_combat_only_with_eligible_card() {
        let mut state = test_state_with_skill(mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT);
        state.players[0].hand = vec![mk_types::ids::CardId::from(mk_data::cards::CARD_PROMISE)];
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT)),
            "Shapeshift requires an eligible Basic Action card in hand"
        );

        state.players[0].hand = vec![mk_types::ids::CardId::from(mk_data::cards::CARD_RAGE)];
        actions.clear();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == mk_data::skills::SKILL_BRAEVALAR_SHAPESHIFT)),
            "Shapeshift should be usable outside combat when holding Rage"
        );
    }

    #[test]
    fn no_combat_skill_blocked_in_combat() {
        let mut state = test_state_with_skill(SKILL_ARYTHEA_DARK_NEGOTIATION);
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_DARK_NEGOTIATION)),
            "NoCombat skills should be blocked in combat"
        );
    }

    #[test]
    fn ranged_siege_or_attack_phases() {
        let mut state = test_state_with_skill(SKILL_ARYTHEA_BURNING_POWER);

        // Block phase → not allowed
        state.combat = Some(Box::new(CombatState {
            phase: CombatPhase::Block,
            ..CombatState::default()
        }));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_BURNING_POWER)),
            "RangedSiegeOrAttack should not be available in Block phase"
        );

        // RangedSiege phase → allowed
        state.combat.as_mut().unwrap().phase = CombatPhase::RangedSiege;
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_ARYTHEA_BURNING_POWER)),
            "RangedSiegeOrAttack should be available in RangedSiege phase"
        );
    }

    // === Tier 2+3 skill enumeration tests ===

    #[test]
    fn shield_mastery_only_in_block_phase() {
        let mut state = test_state_with_skill(SKILL_TOVAK_SHIELD_MASTERY);

        // Outside combat → not available
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_SHIELD_MASTERY)),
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
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_SHIELD_MASTERY)),
            "BlockOnly skill should be available in Block phase"
        );

        // Attack phase → not available
        state.combat.as_mut().unwrap().phase = CombatPhase::Attack;
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_TOVAK_SHIELD_MASTERY)),
            "BlockOnly skill should not be available in Attack phase"
        );
    }

    #[test]
    fn battle_hardened_combat_only() {
        let mut state = test_state_with_skill(SKILL_KRANG_BATTLE_HARDENED);

        // Outside combat → not available
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_HARDENED)),
            "CombatOnly skill should not be available outside combat"
        );

        // In combat → available
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_KRANG_BATTLE_HARDENED)),
            "CombatOnly skill should be available in combat"
        );
    }

    #[test]
    fn leadership_combat_only() {
        let mut state = test_state_with_skill(SKILL_NOROWAS_LEADERSHIP);

        // Outside combat → not available (combat-only)
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_LEADERSHIP)),
        );

        // In combat → available
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_NOROWAS_LEADERSHIP)),
        );
    }

    #[test]
    fn influence_only_skill_suppressed_when_not_interacting() {
        let state = test_state_with_skill(SKILL_WOLFHAWK_ON_HER_OWN);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_ON_HER_OWN)),
            "Influence-only skill should be suppressed when not interacting"
        );
    }

    #[test]
    fn influence_only_skill_available_when_interacting() {
        let mut state = test_state_with_skill(SKILL_WOLFHAWK_ON_HER_OWN);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_ON_HER_OWN)),
            "Influence-only skill should be available when interacting"
        );
    }

    #[test]
    fn influence_only_skill_suppressed_after_rest_even_if_interacting_flag_stuck() {
        let mut state = test_state_with_skill(SKILL_WOLFHAWK_ON_HER_OWN);
        state.players[0].flags.insert(PlayerFlags::IS_INTERACTING);
        state.players[0]
            .flags
            .insert(PlayerFlags::HAS_RESTED_THIS_TURN);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            !actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_WOLFHAWK_ON_HER_OWN)),
            "Influence-only skill should stay suppressed after resting"
        );
    }

    #[test]
    fn all_influence_only_skills_suppressed_when_not_interacting() {
        let influence_skills = [
            SKILL_ARYTHEA_DARK_NEGOTIATION,
            SKILL_GOLDYX_GLITTERING_FORTUNE,
            SKILL_NOROWAS_BRIGHT_NEGOTIATION,
            SKILL_WOLFHAWK_ON_HER_OWN,
            SKILL_BRAEVALAR_BEGUILE,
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
            SKILL_TOVAK_I_FEEL_NO_PAIN,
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
        let state = test_state_with_skill(SKILL_BRAEVALAR_THUNDERSTORM);
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_THUNDERSTORM)),
            "No-restriction skill should be available outside combat"
        );

        // Also in combat
        let mut state = test_state_with_skill(SKILL_BRAEVALAR_THUNDERSTORM);
        state.combat = Some(Box::new(CombatState::default()));
        let mut actions = Vec::new();
        enumerate_skill_activations(&state, 0, &mut actions);
        assert!(
            actions.iter().any(|a| matches!(a, LegalAction::UseSkill { skill_id } if skill_id.as_str() == SKILL_BRAEVALAR_THUNDERSTORM)),
            "No-restriction skill should be available in combat"
        );
    }
}
