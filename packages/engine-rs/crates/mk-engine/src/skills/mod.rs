//! Skill execution and choice resolution.

use mk_types::effect::CardEffect;
use mk_types::ids::SkillId;
use mk_types::pending::{ActivePending, ChoiceResolution, PendingChoice};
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
    state.players[player_idx].pending.active = Some(ActivePending::Choice(PendingChoice {
        card_id: None,
        skill_id: Some(skill_id.clone()),
        unit_instance_id: None,
        options: vec![CardEffect::Noop; option_count],
        continuation: vec![],
        movement_bonus_applied: false,
        resolution,
    }));
}
