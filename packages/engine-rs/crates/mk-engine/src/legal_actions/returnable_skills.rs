//! Returnable interactive skill enumeration.
//!
//! Reads unreturned placements directly from `GameState::interactive_skill_center`
//! and applies the uniform Cooperative Skills eligibility predicate:
//! - Multiplayer: any player other than the owner (subject to combat gating for
//!   Nature's Vengeance and the end-of-round final-turn gate).
//! - Solo: the owner on the next turn only (`state.turn_number == placement_turn + 1`).

use mk_types::legal_action::LegalAction;
use mk_types::state::GameState;

use crate::skills::skills_interactive::is_center_placement_returnable_by;

/// Enumerate `ReturnInteractiveSkill` actions for eligible placements in the center.
pub(crate) fn enumerate_returnable_skills(
    state: &GameState,
    player_idx: usize,
    actions: &mut Vec<LegalAction>,
) {
    let player_id = &state.players[player_idx].id;

    for placement in &state.interactive_skill_center {
        if !is_center_placement_returnable_by(state, placement, player_id) {
            continue;
        }
        let action = LegalAction::ReturnInteractiveSkill {
            skill_id: placement.skill_id.clone(),
        };
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
}
