//! Shared eligibility rules for effects and abilities that target player units.

use mk_types::enums::{CombatContext, UnitState};
use mk_types::state::{GameState, PlayerUnit};

/// Whether `unit_instance_id` may currently be targeted or used under an active
/// Maze/Labyrinth action restriction (both Move-spending sub-phase and combat).
pub(crate) fn is_unit_allowed_by_maze_restriction(
    state: &GameState,
    player_idx: usize,
    unit_instance_id: &str,
) -> bool {
    let player = &state.players[player_idx];
    if let Some(ref entry) = player.maze_entry {
        return entry
            .chosen_unit_instance_id
            .as_ref()
            .is_some_and(|id| id.as_str() == unit_instance_id);
    }
    if let Some(ref combat) = state.combat {
        if combat.allowed_unit_instance_id.is_some()
            || combat.combat_context == CombatContext::MazeOrLabyrinth
        {
            return combat.units_allowed
                && combat
                    .allowed_unit_instance_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == unit_instance_id);
        }
    }
    true
}

/// Return spent units at or below the level cap that a Ready Unit effect can target.
pub(crate) fn ready_unit_target_indices(units: &[PlayerUnit], max_level: u8) -> Vec<usize> {
    eligible_unit_indices(units, max_level, is_ready_unit_target)
}

/// Return wounded units at or below the level cap that a Heal Unit effect can target.
pub(crate) fn heal_unit_target_indices(units: &[PlayerUnit], max_level: u8) -> Vec<usize> {
    eligible_unit_indices(units, max_level, is_heal_unit_target)
}

/// Check whether a Ready Unit effect has a legal target.
pub(crate) fn has_ready_unit_target(units: &[PlayerUnit], max_level: u8) -> bool {
    has_eligible_unit(units, max_level, is_ready_unit_target)
}

/// Check whether a Heal Unit effect has a legal target.
pub(crate) fn has_heal_unit_target(units: &[PlayerUnit], max_level: u8) -> bool {
    has_eligible_unit(units, max_level, is_heal_unit_target)
}

/// Return spent units that Peaceful Moment can refresh with the available influence.
pub(crate) fn peaceful_moment_refresh_target_indices(
    units: &[PlayerUnit],
    influence: u32,
) -> Vec<usize> {
    units
        .iter()
        .enumerate()
        .filter(|(_, unit)| {
            unit.state == UnitState::Spent && (unit.level as u32 * 2) <= influence
        })
        .map(|(index, _)| index)
        .collect()
}

fn eligible_unit_indices(
    units: &[PlayerUnit],
    max_level: u8,
    is_eligible: impl Fn(&PlayerUnit) -> bool,
) -> Vec<usize> {
    units
        .iter()
        .enumerate()
        .filter(|(_, unit)| unit.level <= max_level && is_eligible(unit))
        .map(|(index, _)| index)
        .collect()
}

fn has_eligible_unit(
    units: &[PlayerUnit],
    max_level: u8,
    is_eligible: impl Fn(&PlayerUnit) -> bool,
) -> bool {
    units
        .iter()
        .any(|unit| unit.level <= max_level && is_eligible(unit))
}

fn is_ready_unit_target(unit: &PlayerUnit) -> bool {
    unit.state == UnitState::Spent
}

fn is_heal_unit_target(unit: &PlayerUnit) -> bool {
    unit.wounded
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_data::units::UNIT_PEASANTS;

    #[test]
    fn ready_unit_targets_require_spent_state_and_respect_level_cap() {
        let mut spent_in_cap = crate::make_unit("spent_in_cap", UNIT_PEASANTS, 1, false);
        spent_in_cap.state = UnitState::Spent;
        let ready_in_cap = crate::make_unit("ready_in_cap", UNIT_PEASANTS, 1, false);
        let mut spent_over_cap = crate::make_unit("spent_over_cap", UNIT_PEASANTS, 3, false);
        spent_over_cap.state = UnitState::Spent;
        let units = vec![spent_in_cap, ready_in_cap, spent_over_cap];

        assert_eq!(ready_unit_target_indices(&units, 1), vec![0]);
        assert!(has_ready_unit_target(&units, 1));
        assert!(!has_ready_unit_target(&units, 0));
    }

    #[test]
    fn heal_unit_targets_require_wounds_and_respect_level_cap() {
        let units = vec![
            crate::make_unit("wounded_in_cap", UNIT_PEASANTS, 1, true),
            crate::make_unit("healthy_in_cap", UNIT_PEASANTS, 1, false),
            crate::make_unit("wounded_over_cap", UNIT_PEASANTS, 3, true),
        ];

        assert_eq!(heal_unit_target_indices(&units, 1), vec![0]);
        assert!(has_heal_unit_target(&units, 1));
        assert!(!has_heal_unit_target(&units, 0));
    }
}
