//! Skill execution and choice resolution.

use mk_types::effect::CardEffect;
use mk_types::ids::SkillId;
use mk_types::pending::{ActivePending, ChoiceResolution, EnemyAttackIndexTarget, PendingChoice};
use mk_types::state::GameState;

pub(crate) mod activation;
pub(crate) mod choices;
pub(crate) mod skills_complex;
pub(crate) mod skills_interactive;

/// Set a skill-attributed `PendingChoice` populated with `option_count` placeholder
/// `CardEffect::Noop` entries for choices whose semantics live in `ChoiceResolution`.
pub(crate) fn set_skill_placeholder_choice(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    option_count: usize,
    resolution: ChoiceResolution,
) {
    let pending = &mut state.players[player_idx].pending;
    if pending.stashed_turn_start_pending.is_none()
        && pending
            .active
            .as_ref()
            .is_some_and(crate::legal_actions::is_turn_start_tactic_pending)
    {
        pending.stashed_turn_start_pending = pending.active.take().map(Box::new);
    }
    pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: Some(skill_id.clone()),
        unit_instance_id: None,
        options: vec![CardEffect::Noop; option_count],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution,
    }));
}

/// Prompt for an attack index when `enemy_instance_id` has multiple attacks, or apply
/// the single-attack effect immediately otherwise.
pub(crate) fn resolve_enemy_attack_index_or_apply(
    state: &mut GameState,
    player_idx: usize,
    skill_id: &SkillId,
    enemy_instance_id: &str,
    target: EnemyAttackIndexTarget,
    apply_single_attack: impl FnOnce(&mut GameState),
) {
    let Some(combat) = state.combat.as_deref() else {
        return;
    };
    let Some(enemy) = combat
        .enemies
        .iter()
        .find(|e| e.instance_id.as_str() == enemy_instance_id)
    else {
        return;
    };
    let num_attacks = crate::combat_resolution::enemy_definition(enemy)
        .map(mk_data::enemies::attack_count)
        .unwrap_or(1);

    if num_attacks > 1 {
        set_skill_placeholder_choice(
            state,
            player_idx,
            skill_id,
            num_attacks,
            ChoiceResolution::EnemyAttackIndex {
                enemy_instance_id: enemy_instance_id.to_string(),
                target,
            },
        );
    } else {
        apply_single_attack(state);
    }
}
